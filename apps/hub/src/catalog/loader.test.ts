import { describe, expect, it, vi } from 'vitest';
import parityV4 from '../../../../crates/nexo-catalog/fixtures/parity-v4.json';
import parityV5 from '../../../../crates/nexo-catalog/fixtures/parity-v5.json';
import v4 from '../../../../crates/nexo-catalog/fixtures/v4.json';
import v5 from '../../../../crates/nexo-catalog/fixtures/v5.json';
import { loadCatalog, OFFICIAL_CATALOG_URL, OFFICIAL_CATALOG_V4_URL, type CatalogFetcher } from './loader';

const endpoint = 'https://catalog.example.com/v5/catalog.json';
const fallback = 'https://catalog.example.com/v4/catalog.json';
const validV5 = JSON.stringify(v5);
const validV4 = JSON.stringify(v4);
const emptyV5 = JSON.stringify({ schemaVersion: 5, apps: [] });
const emptyV4 = JSON.stringify({ schemaVersion: 4, apps: [] });
const platform = 'windows-x86_64';
function cache(initial: string | null = null) {
  let stored = initial;
  return {
    read: vi.fn(async () => stored),
    write: vi.fn(async (text: string) => {
      stored = text;
    }),
    value: () => stored,
  };
}
function fetchResponse(text: string, options: { ok?: boolean; url?: string; redirected?: boolean } = {}): CatalogFetcher {
  return vi.fn(async () => ({ ok: options.ok ?? true, url: options.url ?? endpoint, redirected: options.redirected ?? false, text: async () => text }));
}
type Reply = { text?: string; ok?: boolean; url?: string; redirected?: boolean; reject?: boolean; unreadable?: boolean };
/** Answers by URL, so each endpoint can behave differently; an unlisted URL fails the test. */
function route(replies: Record<string, Reply>) {
  return vi.fn<CatalogFetcher>(async (url) => {
    const reply = replies[url];
    if (!reply) throw new Error(`unexpected request to ${url}`);
    if (reply.reject) throw new Error('offline');
    return {
      ok: reply.ok ?? true,
      url: reply.url ?? url,
      redirected: reply.redirected ?? false,
      text: async () => {
        if (reply.unreadable) throw new Error('body unreadable');
        return reply.text ?? '';
      },
    };
  });
}
const requested = (fetcher: { mock: { calls: unknown[][] } }) => fetcher.mock.calls.map(([url]) => url);
const load = (store: ReturnType<typeof cache>, fetcher: CatalogFetcher, key: string | null = platform) =>
  loadCatalog(endpoint, store, fetcher, key, undefined, fallback);
const offline: CatalogFetcher = async () => {
  throw new Error('offline');
};

describe('v5 catalog loader', () => {
  it('fetches once, caches raw v5 and returns the selected platform projection with its actions', async () => {
    const store = cache();
    const fetcher = fetchResponse(validV5);
    const result = await loadCatalog(endpoint, store, fetcher, platform);
    expect(result).toEqual({ status: 'ready', catalog: parityV5.projections[platform] });
    expect(result.catalog?.apps[0].actions).toEqual(v5.apps[0].actions);
    expect(fetcher).toHaveBeenCalledExactlyOnceWith(
      endpoint,
      expect.objectContaining({ redirect: 'error', cache: 'no-cache', signal: expect.any(AbortSignal) }),
    );
    expect(store.write).toHaveBeenCalledExactlyOnceWith(validV5);
    expect(store.value()).toBe(validV5);
    expect((await loadCatalog(endpoint, store, fetchResponse(emptyV5), platform)).status).toBe('empty');
    expect(store.value()).toBe(emptyV5);
  });
  it('projects the cache when offline without changing it, whether it holds v5 or the v4 fallback', async () => {
    for (const [text, projections] of [
      [validV5, parityV5.projections],
      [validV4, parityV4.projections],
    ] as const) {
      const store = cache(text);
      expect(await loadCatalog(endpoint, store, offline, 'darwin-aarch64')).toEqual({
        status: 'offline',
        stale: true,
        catalog: projections['darwin-aarch64'],
        reason: undefined,
      });
      expect(store.write).not.toHaveBeenCalled();
      expect(store.value()).toBe(text);
    }
  });
  it('returns an empty catalog for a null platform while caching the raw document', async () => {
    const store = cache();
    expect(await loadCatalog(endpoint, store, fetchResponse(validV5), null)).toEqual({ status: 'empty', catalog: { schemaVersion: 5, apps: [] } });
    expect(store.value()).toBe(validV5);
  });
  it('rejects old and invalid responses without replacing the valid cache', async () => {
    const store = cache(validV5);
    const invalid = structuredClone(v5);
    invalid.apps[0].platforms['darwin-aarch64']!.version = '1.2';
    const invalidActions = structuredClone(v5);
    // This Windows-only app is not projected, but its duplicate action IDs still invalidate the feed.
    Object.assign(invalidActions.apps[1], {
      actions: [
        { id: 'pause', label: 'Pause' },
        { id: 'pause', label: 'Pause timer' },
      ],
    });
    for (const text of [
      '{',
      JSON.stringify(invalid),
      JSON.stringify(invalidActions),
      validV4,
      ...[1, 2, 3, 4, 6].map((schemaVersion) => JSON.stringify({ schemaVersion, apps: [] })),
    ]) {
      const result = await loadCatalog(endpoint, store, fetchResponse(text), 'darwin-aarch64');
      expect(result).toEqual({ status: 'error', stale: true, reason: 'response', catalog: parityV5.projections['darwin-aarch64'] });
      expect(store.write).not.toHaveBeenCalled();
      expect(store.value()).toBe(validV5);
    }
  });
  it('never treats corrupt, old or action-bearing v4 caches as valid', async () => {
    const v4WithActions = JSON.stringify({ ...v4, apps: v4.apps.map((app) => ({ ...app, actions: [] })) });
    for (const text of ['{broken', v4WithActions, ...[1, 2, 3, 6].map((schemaVersion) => JSON.stringify({ schemaVersion, apps: [] }))]) {
      const store = cache(text);
      expect(await loadCatalog(endpoint, store, offline, platform)).toEqual({ status: 'offline', catalog: undefined, stale: false, reason: undefined });
      expect(store.write).not.toHaveBeenCalled();
      expect(store.value()).toBe(text);
    }
  });
  it('rejects non-HTTPS endpoints, HTTP errors and redirects without replacing the cache', async () => {
    const store = cache(validV5);
    const fetcher = fetchResponse(emptyV5);
    expect(await loadCatalog('http://example.com/catalog.json', store, fetcher, platform)).toMatchObject({
      status: 'error',
      reason: 'unconfigured',
      stale: true,
    });
    expect(fetcher).not.toHaveBeenCalled();
    for (const options of [
      { ok: false },
      { redirected: true },
      { url: 'http://example.com/catalog.json' },
      { url: 'https://other.example.com/catalog.json' },
    ]) {
      expect(await loadCatalog(endpoint, store, fetchResponse(emptyV5, options), platform)).toMatchObject({
        status: 'error',
        reason: 'response',
        stale: true,
        catalog: parityV5.projections[platform],
      });
      expect(store.write).not.toHaveBeenCalled();
      expect(store.value()).toBe(validV5);
    }
  });
  it('recovers on retry and reports a cache write failure', async () => {
    const store = cache();
    expect((await loadCatalog(undefined, store, fetchResponse(validV5), platform)).status).toBe('error');
    expect((await loadCatalog(endpoint, store, offline, platform)).status).toBe('offline');
    expect((await loadCatalog(endpoint, store, fetchResponse(validV5), platform)).status).toBe('ready');
    store.write.mockRejectedValueOnce(new Error('disk'));
    expect(await loadCatalog(endpoint, store, fetchResponse(emptyV5), platform)).toEqual({
      status: 'error',
      reason: 'cache',
      catalog: { schemaVersion: 5, apps: [] },
    });
    expect(store.value()).toBe(validV5);
  });
  it('does not let an older overlapping response overwrite the newer valid cache', async () => {
    const store = cache(validV5);
    let resolveFirst!: (response: Awaited<ReturnType<CatalogFetcher>>) => void;
    const firstFetcher: CatalogFetcher = () =>
      new Promise((resolve) => {
        resolveFirst = resolve;
      });
    const first = loadCatalog(endpoint, store, firstFetcher, platform);
    await vi.waitFor(() => expect(resolveFirst).toBeTypeOf('function'));
    expect((await loadCatalog(endpoint, store, fetchResponse(emptyV5), platform)).status).toBe('empty');
    resolveFirst({ ok: true, url: endpoint, redirected: false, text: async () => validV5 });
    await first;
    expect(store.value()).toBe(emptyV5);
  });
  it('serializes overlapping writes that have already started', async () => {
    let finishFirst!: () => void;
    let stored: string | null = null;
    let calls = 0;
    const store = {
      read: async () => stored,
      write: async (text: string) => {
        if (++calls === 1)
          await new Promise<void>((resolve) => {
            finishFirst = resolve;
          });
        stored = text;
      },
    };
    const first = loadCatalog(endpoint, store, fetchResponse(validV5), platform);
    await vi.waitFor(() => expect(finishFirst).toBeTypeOf('function'));
    const second = loadCatalog(endpoint, store, fetchResponse(emptyV5), platform);
    finishFirst();
    await Promise.all([first, second]);
    expect(stored).toBe(emptyV5);
  });
  it('bounds a fetcher that never resolves and signals its abort', async () => {
    vi.useFakeTimers();
    try {
      let signal: AbortSignal | undefined;
      const fetcher: CatalogFetcher = async (_url, options) => {
        signal = options.signal;
        return new Promise(() => {});
      };
      const pending = loadCatalog(endpoint, cache(), fetcher, platform, 100);
      await vi.advanceTimersByTimeAsync(100);
      expect((await pending).status).toBe('offline');
      expect(signal?.aborted).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('v5 first, v4 fallback', () => {
  it('prefers a valid v5 response and never asks for v4', async () => {
    const store = cache();
    const fetcher = route({ [endpoint]: { text: validV5 }, [fallback]: { text: validV4 } });
    expect(await load(store, fetcher)).toEqual({ status: 'ready', catalog: parityV5.projections[platform] });
    expect(requested(fetcher)).toEqual([endpoint]);
    expect(store.value()).toBe(validV5);
  });
  it('falls back to the frozen v4 endpoint when v5 is missing (HTTP 404)', async () => {
    const store = cache();
    const fetcher = route({ [endpoint]: { ok: false, text: 'Not Found' }, [fallback]: { text: validV4 } });
    expect(await load(store, fetcher)).toEqual({ status: 'ready', catalog: parityV4.projections[platform] });
    expect(requested(fetcher)).toEqual([endpoint, fallback]);
    for (const [, options] of fetcher.mock.calls) expect(options).toMatchObject({ redirect: 'error', cache: 'no-cache', signal: expect.any(AbortSignal) });
    // The last valid load is what stays cached, so the v4 document replaces the empty cache.
    expect(store.write).toHaveBeenCalledExactlyOnceWith(validV4);
    expect(store.value()).toBe(validV4);
  });
  it('falls back when the v5 response is unusable, and caches the v4 document', async () => {
    const invalidVersion = structuredClone(v5) as unknown as { apps: { platforms: Record<string, { version: string }> }[] };
    invalidVersion.apps[0].platforms['darwin-aarch64'].version = '1.2';
    const duplicateActions = structuredClone(v5);
    Object.assign(duplicateActions.apps[0], {
      actions: [
        { id: 'pause', label: 'Pause' },
        { id: 'pause', label: 'Pause timer' },
      ],
    });
    const unusable: [string, Reply][] = [
      ['malformed JSON', { text: '{' }],
      ['a v4 document at the v5 endpoint', { text: validV4 }],
      ['a future schema version', { text: JSON.stringify({ schemaVersion: 6, apps: [] }) }],
      ['an invalid platform entry', { text: JSON.stringify(invalidVersion) }],
      ['duplicate action IDs', { text: JSON.stringify(duplicateActions) }],
      ['a redirect', { text: validV5, redirected: true }],
      ['a response from another URL', { text: validV5, url: 'https://other.example.com/v5/catalog.json' }],
      ['a server error', { ok: false, text: validV5 }],
    ];
    for (const [name, reply] of unusable) {
      const store = cache(validV5);
      const fetcher = route({ [endpoint]: reply, [fallback]: { text: validV4 } });
      expect(await load(store, fetcher), name).toEqual({ status: 'ready', catalog: parityV4.projections[platform] });
      expect(requested(fetcher), name).toEqual([endpoint, fallback]);
      expect(store.value(), name).toBe(validV4);
    }
  });
  it('does not ask for v4 when v5 never answered or its body could not be read, and keeps the valid cache', async () => {
    for (const reply of [{ reject: true }, { unreadable: true }]) {
      const store = cache(validV5);
      const fetcher = route({ [endpoint]: reply, [fallback]: { text: validV4 } });
      expect(await load(store, fetcher)).toEqual({ status: 'offline', stale: true, catalog: parityV5.projections[platform], reason: undefined });
      expect(requested(fetcher)).toEqual([endpoint]);
      expect(store.write).not.toHaveBeenCalled();
      expect(store.value()).toBe(validV5);
    }
  });
  it('keeps the valid cache when both endpoints fail, reporting the v4 attempt', async () => {
    const cases: [string, Reply, string, string | undefined][] = [
      ['v4 invalid', { text: '{' }, 'error', 'response'],
      ['v4 missing', { ok: false }, 'error', 'response'],
      ['v4 offline', { reject: true }, 'offline', undefined],
      // The v4 endpoint must serve v4: a v5 document there is rejected.
      ['v5 document at the v4 endpoint', { text: validV5 }, 'error', 'response'],
    ];
    for (const [name, v4Reply, status, reason] of cases) {
      const store = cache(validV5);
      const fetcher = route({ [endpoint]: { ok: false }, [fallback]: v4Reply });
      expect(await load(store, fetcher), name).toEqual({ status, stale: true, reason, catalog: parityV5.projections[platform] });
      expect(requested(fetcher), name).toEqual([endpoint, fallback]);
      expect(store.write, name).not.toHaveBeenCalled();
      expect(store.value(), name).toBe(validV5);
    }
  });
  it('starts at v5 again on the next load, so a restored v5 replaces the v4 cache', async () => {
    const store = cache();
    const fetcher = route({ [endpoint]: { ok: false }, [fallback]: { text: validV4 } });
    await load(store, fetcher);
    expect(store.value()).toBe(validV4);
    const restored = route({ [endpoint]: { text: validV5 }, [fallback]: { text: validV4 } });
    expect(await load(store, restored)).toEqual({ status: 'ready', catalog: parityV5.projections[platform] });
    expect(requested(restored)).toEqual([endpoint]);
    expect(store.value()).toBe(validV5);
  });
  it('reports an empty v4 fallback and a cache write failure like any other load', async () => {
    const store = cache(validV5);
    const fetcher = route({ [endpoint]: { ok: false }, [fallback]: { text: emptyV4 } });
    store.write.mockRejectedValueOnce(new Error('disk'));
    expect(await load(store, fetcher)).toEqual({ status: 'error', reason: 'cache', catalog: { schemaVersion: 4, apps: [] } });
    expect(store.value()).toBe(validV5);
    expect((await load(store, route({ [endpoint]: { ok: false }, [fallback]: { text: emptyV4 } }))).status).toBe('empty');
  });
  it('shares one timeout and one abort signal between both requests', async () => {
    vi.useFakeTimers();
    try {
      const signals: AbortSignal[] = [];
      const fetcher: CatalogFetcher = async (url, options) => {
        signals.push(options.signal);
        if (url === endpoint) return { ok: false, url, redirected: false, text: async () => '' };
        return new Promise(() => {});
      };
      const pending = loadCatalog(endpoint, cache(validV5), fetcher, platform, 100, fallback);
      await vi.advanceTimersByTimeAsync(99);
      expect(signals).toHaveLength(2);
      expect(signals[1].aborted).toBe(false);
      await vi.advanceTimersByTimeAsync(1);
      expect(await pending).toMatchObject({ status: 'offline', stale: true });
      expect(signals.every((signal) => signal === signals[0] && signal.aborted)).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
  it('does not configure a fallback for endpoints other than the official v5 one', async () => {
    const store = cache();
    const fetcher = route({ [endpoint]: { ok: false } });
    expect(await loadCatalog(endpoint, store, fetcher, platform)).toEqual({ status: 'error', stale: false, reason: 'response', catalog: undefined });
    expect(requested(fetcher)).toEqual([endpoint]);
  });
  it('rejects a non-HTTPS fallback without requesting it', async () => {
    const fetcher = route({ [endpoint]: { ok: false } });
    const result = await loadCatalog(endpoint, cache(), fetcher, platform, undefined, 'http://example.com/v4/catalog.json');
    expect(result).toMatchObject({ status: 'error', reason: 'response' });
    expect(requested(fetcher)).toEqual([endpoint]);
  });
  it('falls back from the official v5 endpoint to the official v4 endpoint by default', async () => {
    const officialV5 = 'https://egdev6.github.io/nexo-catalog/v5/catalog.json';
    const officialV4 = 'https://egdev6.github.io/nexo-catalog/v4/catalog.json';
    expect(OFFICIAL_CATALOG_URL).toBe(officialV5);
    expect(OFFICIAL_CATALOG_V4_URL).toBe(officialV4);
    const fetcher = route({ [officialV5]: { ok: false }, [officialV4]: { text: validV4 } });
    expect(await loadCatalog(OFFICIAL_CATALOG_URL, cache(), fetcher, platform)).toEqual({ status: 'ready', catalog: parityV4.projections[platform] });
    expect(requested(fetcher)).toEqual([officialV5, officialV4]);
  });
});
