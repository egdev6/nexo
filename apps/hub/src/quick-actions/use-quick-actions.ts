import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import { activateConnectedMenuItem } from '../apps';
import type { Language } from '../model';
import { type RegistryApp, type RegistrySnapshot, subscribeRegistry } from '../shell/registry';

interface Opened {
  mode: 'press' | 'hold';
  accent: string;
  language: Language;
}

type Side = 'left' | 'right';
interface WidgetState {
  registry: RegistrySnapshot;
  opening: (Opened & { side: Side }) | null;
  appId: string | null;
  highlight: { index: number; pointer: boolean } | null;
  phase: 'ready' | 'pending' | 'failed';
}

const initial: WidgetState = { registry: { revision: -1, apps: [] }, opening: null, appId: null, highlight: null, phase: 'ready' };
const turn = 2 * Math.PI;

export const angleOf = (index: number, count: number) => -Math.PI / 2 + (index * turn) / count;
export const actionsOf = (app: RegistryApp) => (app.capabilities.includes('menu') ? app.menu : []);
export const canShow = (app: RegistryApp) => app.responsive && app.capabilities.includes('show');
const selectedApp = (state: WidgetState) => state.registry.apps.find(({ app }) => app.id === state.appId);

function panelSide(): Side {
  // Use browser coordinates so the widget only needs Tauri's event permissions.
  const left = (window.screen as Screen & { availLeft?: number }).availLeft ?? 0;
  const right = left + window.screen.availWidth;
  const center = window.screenX + window.innerWidth / 2;
  return center <= right && center - left > right - center ? 'left' : 'right';
}

export function useQuickActions() {
  const [view, setView] = useState(initial);
  // Native release can follow pointer input before React has committed a render.
  const current = useRef(initial);
  const stage = useRef<HTMLDivElement>(null);
  const wheel = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const commit = useCallback((next: WidgetState) => {
    current.current = next;
    setView(next);
  }, []);

  const clearOpening = useCallback(() => {
    if (current.current.opening) commit({ ...current.current, opening: null });
  }, [commit]);

  const dismiss = useCallback(() => {
    if (!current.current.opening) return;
    clearOpening();
    void invoke('hide_quick_actions').catch((error) => console.error('No se pudo ocultar el widget de Nexo.', error));
  }, [clearOpening]);

  const execute = useCallback(
    async (command: () => Promise<boolean | null>) => {
      const state = current.current;
      if (!state.opening || state.phase === 'pending') return;
      commit({ ...state, phase: 'pending' });
      let accepted: boolean | null;
      try {
        accepted = await command();
      } catch {
        accepted = false;
      }
      if (current.current.opening !== state.opening) return;
      if (accepted === false) commit({ ...current.current, phase: 'failed' });
      else dismiss();
    },
    [commit, dismiss],
  );

  const run = useCallback(
    (app: RegistryApp, index: number) => {
      const item = actionsOf(app)[index];
      if (selectedApp(current.current) !== app || !app.responsive || !item?.enabled) return;
      void execute(() => activateConnectedMenuItem(app.app.id, app.generation, app.menu_revision, item.id));
    },
    [execute],
  );

  const show = useCallback(
    (app: RegistryApp) => {
      if (selectedApp(current.current) !== app || !canShow(app)) return;
      void execute(() => invoke<boolean | null>('show_connected_app', { id: app.app.id, generation: app.generation }));
    },
    [execute],
  );

  const selectApp = useCallback(
    (id: string) => {
      const state = current.current;
      if (!state.opening || state.phase === 'pending' || state.appId === id || !state.registry.apps.some(({ app }) => app.id === id)) return;
      commit({ ...state, appId: id, highlight: null });
    },
    [commit],
  );

  function aim(clientX: number, clientY: number) {
    const { apps } = current.current.registry;
    if (!apps.length) return;
    const x = clientX - window.innerWidth / 2;
    const y = clientY - window.innerHeight / 2;
    const distance = Math.hypot(x, y);
    const span = Math.min(window.innerWidth, window.innerHeight);
    if (distance < span * 0.06 || distance > span * 0.31) return;
    const angle = Math.atan2(y, x) + Math.PI / 2;
    const index = ((Math.round((angle * apps.length) / turn) % apps.length) + apps.length) % apps.length;
    selectApp(apps[index].app.id);
  }

  function hover(app: RegistryApp, index: number, entering: boolean) {
    const state = current.current;
    if (!state.opening || state.phase === 'pending' || selectedApp(state) !== app) return;
    if (entering && app.responsive && actionsOf(app)[index]?.enabled) {
      commit({ ...state, highlight: { index, pointer: true } });
    } else if (state.highlight?.pointer && state.highlight.index === index) {
      commit({ ...state, highlight: null });
    }
  }

  useEffect(() => {
    if (!isTauri()) return;
    let mounted = true;
    const stops: (() => void)[] = [];
    const watch = (pending: Promise<() => void>) => {
      void pending.then(
        (stop) => (mounted ? stops.push(stop) : stop()),
        (error) => {
          if (mounted) console.error(error);
        },
      );
    };
    watch(
      listen<Opened>('quick-actions-opened', ({ payload }) => {
        if (!mounted) return;
        const state = current.current;
        commit({
          ...state,
          opening: { ...payload, side: panelSide() },
          appId: state.registry.apps[0]?.app.id ?? null,
          highlight: null,
          phase: 'ready',
        });
      }),
    );
    watch(
      listen('quick-actions-release', () => {
        const state = current.current;
        if (!mounted || state.opening?.mode !== 'hold' || state.phase === 'pending') return;
        const app = selectedApp(state);
        if (app && state.highlight) run(app, state.highlight.index);
        else dismiss();
      }),
    );
    watch(
      subscribeRegistry((registry) => {
        const state = current.current;
        if (!mounted || registry.revision < state.registry.revision) return;
        const previous = selectedApp(state);
        const app = registry.apps.find(({ app }) => app.id === state.appId) ?? registry.apps[0];
        const highlight =
          app?.responsive &&
          app.app.id === previous?.app.id &&
          app.generation === previous.generation &&
          app.menu_revision === previous.menu_revision &&
          state.highlight &&
          actionsOf(app)[state.highlight.index]?.enabled
            ? state.highlight
            : null;
        commit({ ...state, registry, appId: app?.app.id ?? null, highlight });
      }),
    );

    function onKeyDown(event: KeyboardEvent) {
      const state = current.current;
      if (!state.opening || event.defaultPrevented) return;
      const { key } = event;
      if (key === 'Escape') {
        event.preventDefault();
        dismiss();
        return;
      }
      if (event.ctrlKey || event.altKey || event.metaKey || state.phase === 'pending') return;
      const { apps } = state.registry;
      const app = selectedApp(state);
      if (!app) return;

      if (key === 'ArrowLeft' || key === 'ArrowRight') {
        event.preventDefault();
        const index = (apps.indexOf(app) + (key === 'ArrowRight' ? 1 : -1) + apps.length) % apps.length;
        selectApp(apps[index].app.id);
        wheel.current?.focus({ preventScroll: true });
      } else if (key === 'ArrowUp' || key === 'ArrowDown') {
        event.preventDefault();
        if (!app.responsive) return;
        const indices = actionsOf(app).flatMap((item, index) => (item.enabled ? [index] : []));
        if (!indices.length) return;
        const at = state.highlight ? indices.indexOf(state.highlight.index) : -1;
        const index = indices[at < 0 ? 0 : (at + (key === 'ArrowDown' ? 1 : -1) + indices.length) % indices.length];
        commit({ ...state, highlight: { index, pointer: false } });
        list.current?.focus({ preventScroll: true });
        list.current?.children[index]?.scrollIntoView?.({ block: 'nearest' });
      } else if (key === 'Enter' || /^[1-9]$/.test(key)) {
        event.preventDefault();
        if (event.repeat) return;
        if (key !== 'Enter') run(app, Number(key) - 1);
        else if (event.shiftKey) show(app);
        else if (state.highlight) run(app, state.highlight.index);
      }
    }

    function onClick(event: MouseEvent) {
      if (event.target === stage.current || event.target === wheel.current) dismiss();
    }

    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('click', onClick);
    // Native owns focus-loss hiding; drop the webview selection as well.
    window.addEventListener('blur', clearOpening);
    return () => {
      mounted = false;
      current.current = { ...current.current, opening: null };
      for (const stop of stops) stop();
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('click', onClick);
      window.removeEventListener('blur', clearOpening);
    };
  }, [clearOpening, commit, dismiss, run, selectApp, show]);

  return { view, app: selectedApp(view), stage, wheel, list, aim, selectApp, hover, run, show };
}
