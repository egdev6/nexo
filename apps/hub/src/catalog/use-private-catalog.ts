import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import { listPrivateCatalog, listSources, readPrivateImage, refreshSources, type PrivateCatalogSource, type SourceRow } from './private-sources';

const event = 'private-sources-changed';
const emptySources: PrivateCatalogSource[] = [];
const emptyRows: SourceRow[] = [];

type ImageKey = `${string}:${string}:${'icon' | 'art'}`;
export type PrivateImages = ReadonlyMap<ImageKey, string>;
export const imageKey = (sourceId: string, appId: string, kind: 'icon' | 'art'): ImageKey => `${sourceId}:${appId}:${kind}`;

async function loadImages(sources: PrivateCatalogSource[], current: () => boolean): Promise<PrivateImages> {
  const jobs = sources.flatMap(({ sourceId, apps }) =>
    apps.flatMap((app) => [
      ...(app.hasIcon ? [{ sourceId, appId: app.id, kind: 'icon' as const }] : []),
      ...(app.hasArt ? [{ sourceId, appId: app.id, kind: 'art' as const }] : []),
    ]),
  );
  const results = new Map<ImageKey, string>();
  let next = 0;
  async function worker() {
    while (current() && next < jobs.length) {
      const { sourceId, appId, kind } = jobs[next++];
      const url = await readPrivateImage(appId, kind).catch(() => undefined);
      if (url) results.set(imageKey(sourceId, appId, kind), url);
    }
  }
  await Promise.all(Array.from({ length: Math.min(4, jobs.length) }, worker));
  return results;
}

export interface PrivateSourcesView {
  rows: SourceRow[] | null;
  listFailed: boolean;
  reload: () => void;
  refresh: (id?: string) => Promise<void>;
}

/** Native owns precedence and the cache. Stale IPC responses never overwrite a later reload. */
export function usePrivateCatalog(enabled: boolean) {
  const [catalog, setCatalog] = useState<{ sources: PrivateCatalogSource[]; pending: boolean; failed: boolean }>({
    sources: emptySources,
    pending: true,
    failed: false,
  });
  const [rows, setRows] = useState<SourceRow[] | null>(null);
  const [listFailed, setListFailed] = useState(false);
  const [images, setImages] = useState<PrivateImages>(() => new Map());
  const generation = useRef(0);
  const changes = useRef(0);
  const mounted = useRef(false);
  const inFlight = useRef(new Map<string | undefined, Promise<void>>());

  const reload = useCallback(() => {
    if (!mounted.current) return;
    const id = ++generation.current;
    const current = () => id === generation.current;
    setCatalog((previous) => ({ ...previous, pending: true }));
    void listSources().then(
      (next) => {
        if (!current()) return;
        setRows(next ?? emptyRows);
        setListFailed(false);
      },
      () => {
        if (current()) setListFailed(true);
      },
    );
    void listPrivateCatalog().then(
      (next) => {
        if (!current()) return;
        const sources = next ?? emptySources;
        setCatalog({ sources, pending: false, failed: false });
        void loadImages(sources, current).then((nextImages) => {
          if (current()) setImages(nextImages);
        });
      },
      () => {
        if (current()) setCatalog((previous) => ({ ...previous, pending: false, failed: true }));
      },
    );
  }, []);

  const refresh = useCallback(
    (id?: string) => {
      const previous = inFlight.current.get(id) ?? inFlight.current.get(undefined);
      if (previous) return previous;
      const before = changes.current;
      const request = refreshSources(id)
        .then(() => {
          // Native normally notifies us; also refresh if the event did not reach this webview.
          if (before === changes.current) reload();
        })
        .finally(() => inFlight.current.delete(id));
      inFlight.current.set(id, request);
      return request;
    },
    [reload],
  );

  useEffect(() => {
    if (!enabled) return;
    mounted.current = true;
    let active = true;
    let unlisten: (() => void) | undefined;
    void listen(event, () => {
      if (!active) return;
      changes.current++;
      reload();
    }).then(
      (stop) => {
        if (active) unlisten = stop;
        else stop();
      },
      () => {
        // A failed subscription does not prevent startup, retries or manual refresh.
      },
    );
    reload();
    return () => {
      active = false;
      mounted.current = false;
      generation.current++;
      unlisten?.();
    };
  }, [enabled, reload]);

  return { ...catalog, images, rows, listFailed, reload, refresh };
}
