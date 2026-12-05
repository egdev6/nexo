import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { Language, QuickActionsApp, QuickActionsAppSetting, QuickActionsMode } from '../model';
import { privateImageUrl } from '../catalog/private-sources';
import { type RegistryApp, type RegistryItem, type RegistrySnapshot, subscribeRegistry } from '../shell/registry';

interface Opened {
  mode: QuickActionsMode;
  accent: string;
  language: Language;
  scale: number;
  blur: number;
  opacity: number;
  generation: number;
  apps: QuickActionsAppSetting[];
}

export interface WidgetApp {
  id: string;
  name: string;
  iconUrl?: string;
  connection: RegistryApp | undefined;
  launchable: boolean;
  actions: (NonNullable<QuickActionsApp['actions']>[number] & Pick<RegistryItem, 'enabled'>)[];
}

interface ActionRequest {
  id: string;
  itemId: string;
  requestId: string;
}

type ResultEvent = Omit<ActionRequest, 'requestId'> & { requestId?: string; ok: boolean; message?: string };
export type ActionState = ActionRequest &
  (
    | { phase: 'opening' | 'connectFailed' | 'launchFailed' }
    | { phase: 'sending' | 'confirming'; timer: number }
    | { phase: 'result'; ok: boolean; message?: string }
  );

type LaunchFailure = 'connectFailed' | 'launchFailed';
export type LaunchPhase = 'opening' | LaunchFailure;
type LaunchState = { phase: 'opening'; timer: number } | { phase: LaunchFailure };
type Side = 'left' | 'right';
type Motion = 'entering' | 'open' | 'closing';
type CloseCommand = 'request_close_quick_actions' | 'open_quick_actions_settings';

interface WidgetState {
  registry: RegistrySnapshot;
  opening: (Opened & { side: Side }) | null;
  catalog: QuickActionsApp[] | null;
  apps: WidgetApp[];
  appId: string | null;
  launches: ReadonlyMap<string, LaunchState>;
  action: ActionState | null;
  highlight: { index: number; pointer: boolean } | null;
  phase: 'ready' | 'pending' | 'failed';
  motion: Motion;
  closeRequested: boolean;
}

const initial: WidgetState = {
  registry: { revision: -1, apps: [] },
  opening: null,
  catalog: null,
  apps: [],
  appId: null,
  launches: new Map(),
  action: null,
  highlight: null,
  phase: 'ready',
  motion: 'open',
  closeRequested: false,
};
const turn = 2 * Math.PI;
const connectionTimeout = 20_000;
/** How long the hub waits for the app to write a delivered action to its connection. */
const deliveryTimeout = 10_000;
/** Matches the hub's result window (`RESULT_WINDOW` in `quick_actions_pending.rs`): a cold start can take this long. */
const resultTimeout = 30_000;

export const actionElementId = (index: number) => `quick-actions-item-${index}`;
export const angleOf = (index: number, count: number) => -Math.PI / 2 + (index * turn) / count;
export const canShow = (app: RegistryApp) => app.responsive && app.capabilities.includes('show');
export const canRun = (app: WidgetApp) => app.connection?.responsive ?? app.launchable;
export const actionBusy = (action: ActionState | null) => action?.phase === 'opening' || action?.phase === 'sending' || action?.phase === 'confirming';
const selectedApp = (state: WidgetState) => state.apps.find(({ id }) => id === state.appId);
const isClosing = (state: WidgetState) => state.closeRequested || state.motion === 'closing';
const inputLocked = (state: WidgetState) => isClosing(state) || state.phase === 'pending' || actionBusy(state.action);

function matchesRequest(state: WidgetState, event: ResultEvent | ActionRequest) {
  const { action } = state;
  return !isClosing(state) && action && actionBusy(action) && action.id === event.id && action.itemId === event.itemId && action.requestId === event.requestId;
}

function appIconUrl({ source, iconUrl }: QuickActionsApp) {
  if (typeof iconUrl !== 'string') return undefined;
  if (source === 'local') {
    // Match the native PNG/ICO data URL allowlist used by the local-app views.
    return /^data:image\/(?:png|x-icon);base64,[A-Za-z0-9+/]+={0,2}$/.test(iconUrl) ? iconUrl : undefined;
  }
  if (source === 'private') return privateImageUrl(iconUrl);
  return source === 'catalog' && iconUrl.startsWith('https://') ? iconUrl : undefined;
}

function reconcileApps(state: WidgetState, registry = state.registry, catalog = state.catalog): WidgetState {
  const included = new Map(catalog?.map((app) => [app.id, app]));
  const connected = new Map(registry.apps.map((app) => [app.app.id, app]));
  const apps = (state.opening?.apps ?? []).flatMap(({ id, enabled, disabledActions }) => {
    const listed = included.get(id);
    if (!enabled || !listed) return [];
    const connection = connected.get(id);
    const menu = connection
      ? connection.capabilities.includes('menu')
        ? connection.menu
        : []
      : (listed.actions ?? []).map((action) => ({ ...action, enabled: true }));
    const actions = menu.filter(({ id: itemId }) => !disabledActions.includes(itemId));
    return [{ id, name: connection?.app.name ?? listed.name, iconUrl: appIconUrl(listed), connection, launchable: listed.launchable, actions }];
  });
  const previous = selectedApp(state);
  const app = apps.find(({ id }) => id === state.appId) ?? apps[0];
  const highlight =
    state.highlight &&
    app &&
    canRun(app) &&
    previous?.id === app.id &&
    previous.connection?.generation === app.connection?.generation &&
    previous.connection?.menu_revision === app.connection?.menu_revision &&
    app.actions[state.highlight.index]?.enabled &&
    app.actions[state.highlight.index]?.id === previous.actions[state.highlight.index]?.id
      ? state.highlight
      : null;
  return { ...state, registry, catalog, apps, appId: app?.id ?? null, highlight };
}

function stopLaunch(launch: LaunchState | undefined) {
  if (launch?.phase === 'opening') window.clearTimeout(launch.timer);
}

function stopTimers(state: WidgetState) {
  for (const launch of state.launches.values()) stopLaunch(launch);
  stopActionTimer(state.action);
}

function stopActionTimer(action: ActionState | null) {
  if (action && 'timer' in action) window.clearTimeout(action.timer);
}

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
  const sequence = useRef(0);
  const stage = useRef<HTMLDivElement>(null);
  const wheel = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const commit = useCallback((next: WidgetState) => {
    current.current = next;
    setView(next);
  }, []);

  const clearOpening = useCallback(() => {
    const state = current.current;
    if (!state.opening) return;
    stopTimers(state);
    commit({ ...initial, registry: state.registry });
  }, [commit]);

  const dismiss = useCallback(
    (command: CloseCommand = 'request_close_quick_actions') => {
      const state = current.current;
      if (!state.opening || isClosing(state)) return;
      commit({ ...state, closeRequested: true });
      void invoke(command, { generation: state.opening.generation }).catch((error) => {
        const latest = current.current;
        if (latest.opening === state.opening && latest.motion !== 'closing') commit({ ...latest, closeRequested: false });
        console.error('No se pudo solicitar el cierre del widget de Nexo.', error);
      });
    },
    [commit],
  );

  const finishMotion = useCallback(
    (generation: number, motion: Exclude<Motion, 'open'>) => {
      const state = current.current;
      if (state.opening?.generation !== generation || state.motion !== motion) return;
      if (motion === 'entering') {
        commit({ ...state, motion: 'open' });
      } else {
        clearOpening();
        void invoke('hide_quick_actions', { generation }).catch((error) => console.error('No se pudo ocultar el widget de Nexo.', error));
      }
    },
    [clearOpening, commit],
  );

  const execute = useCallback(
    async (command: () => Promise<boolean | null>) => {
      const state = current.current;
      if (!state.opening || inputLocked(state)) return;
      commit({ ...state, phase: 'pending', action: null });
      let accepted: boolean | null;
      try {
        accepted = await command();
      } catch {
        accepted = false;
      }
      if (current.current.opening !== state.opening || isClosing(current.current)) return;
      if (accepted === false) commit({ ...current.current, phase: 'failed' });
      else dismiss();
    },
    [commit, dismiss],
  );

  const requestAction = useCallback(
    (app: WidgetApp, itemId: string) => {
      const state = current.current;
      if (!state.opening || inputLocked(state) || selectedApp(state) !== app || !canRun(app) || state.launches.get(app.id)?.phase === 'opening') return;
      const { connection } = app;
      const request = { id: app.id, itemId, requestId: `${state.opening.generation}:${++sequence.current}` };
      const fail = (error?: unknown) => {
        const latest = current.current;
        if (latest.action !== attempt || isClosing(latest)) return;
        stopActionTimer(attempt);
        if (!connection && error !== 'nexo.quickActions.unavailable') {
          commit({ ...latest, action: { ...request, phase: 'launchFailed' } });
        } else {
          commit({ ...latest, action: null, phase: 'failed' });
        }
      };
      const attempt: ActionState = connection
        ? { ...request, phase: 'sending', timer: window.setTimeout(fail, deliveryTimeout) }
        : { ...request, phase: 'opening' };
      commit({ ...state, action: attempt, phase: 'ready', highlight: null });
      void invoke<boolean | null>('run_quick_action', {
        ...request,
        ...(connection && { generation: connection.generation, menuRevision: connection.menu_revision }),
      }).then((accepted) => {
        if (accepted === false) fail();
      }, fail);
    },
    [commit],
  );

  const run = useCallback(
    (app: WidgetApp, index: number) => {
      const item = app.actions[index];
      if (item?.enabled) requestAction(app, item.id);
    },
    [requestAction],
  );

  const retryAction = useCallback(
    (app: WidgetApp) => {
      const { action } = current.current;
      if (action?.phase === 'connectFailed' && action.id === app.id) requestAction(app, action.itemId);
    },
    [requestAction],
  );

  const show = useCallback(
    (app: WidgetApp) => {
      const { connection } = app;
      if (selectedApp(current.current) !== app || !connection || !canShow(connection)) return;
      void execute(() => invoke<boolean | null>('show_connected_app', { id: app.id, generation: connection.generation }));
    },
    [execute],
  );

  const launch = useCallback(
    (app: WidgetApp) => {
      const state = current.current;
      const { id } = app;
      if (
        !state.opening ||
        inputLocked(state) ||
        selectedApp(state) !== app ||
        app.connection ||
        !app.launchable ||
        state.launches.get(id)?.phase === 'opening'
      )
        return;
      const fail = (phase: LaunchFailure) => {
        const latest = current.current;
        if (latest.launches.get(id) !== attempt) return;
        stopLaunch(attempt);
        commit({ ...latest, launches: new Map(latest.launches).set(id, { phase }) });
      };
      const attempt: LaunchState = { phase: 'opening', timer: window.setTimeout(() => fail('connectFailed'), connectionTimeout) };
      commit({ ...state, action: null, highlight: null, launches: new Map(state.launches).set(id, attempt) });
      wheel.current?.focus({ preventScroll: true });
      void invoke('launch_quick_actions_app', { id }).catch(() => fail('launchFailed'));
    },
    [commit],
  );

  function openSettings() {
    dismiss('open_quick_actions_settings');
  }

  const selectApp = useCallback(
    (id: string) => {
      const state = current.current;
      if (!state.opening || inputLocked(state) || state.appId === id || !state.apps.some((app) => app.id === id)) return;
      commit({ ...state, appId: id, highlight: null });
    },
    [commit],
  );

  function aim(clientX: number, clientY: number) {
    const { apps } = current.current;
    if (!apps.length) return;
    const x = clientX - window.innerWidth / 2;
    const y = clientY - window.innerHeight / 2;
    const distance = Math.hypot(x, y);
    const span = Math.min(window.innerWidth, window.innerHeight);
    if (distance < span * 0.06 || distance > span * 0.31) return;
    const angle = Math.atan2(y, x) + Math.PI / 2;
    const index = ((Math.round((angle * apps.length) / turn) % apps.length) + apps.length) % apps.length;
    selectApp(apps[index].id);
  }

  function hover(app: WidgetApp, index: number, entering: boolean) {
    const state = current.current;
    if (!state.opening || inputLocked(state) || selectedApp(state) !== app) return;
    if (entering && canRun(app) && app.actions[index]?.enabled) {
      commit({ ...state, highlight: { index, pointer: true } });
    } else if (state.highlight?.pointer && state.highlight.index === index) {
      commit({ ...state, highlight: null });
    }
  }

  useEffect(() => {
    if (!isTauri()) return;
    const reducedMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)');
    let mounted = true;
    let lastCatalogRequest = 0;
    const stops: (() => void)[] = [];
    const watch = (pending: Promise<() => void>) => {
      void pending.then(
        (stop) => (mounted ? stops.push(stop) : stop()),
        (error) => {
          if (mounted) console.error(error);
        },
      );
    };

    async function refreshApps() {
      const { opening, motion } = current.current;
      if (!opening || motion === 'closing') return;
      const request = ++lastCatalogRequest;
      let catalog: QuickActionsApp[] | undefined;
      try {
        catalog = await invoke<QuickActionsApp[]>('quick_actions_apps');
      } catch (error) {
        if (mounted && current.current.opening === opening && request === lastCatalogRequest) {
          console.error('No se pudo consultar la lista de apps del widget de Nexo.', error);
        }
      }
      const state = current.current;
      if (!mounted || state.opening !== opening || state.motion === 'closing' || request !== lastCatalogRequest) return;
      commit(reconcileApps(state, state.registry, catalog ?? state.catalog ?? []));
    }

    watch(
      listen<Opened>('quick-actions-opened', ({ payload }) => {
        if (!mounted) return;
        const state = current.current;
        stopTimers(state);
        commit({
          ...initial,
          registry: state.registry,
          opening: { ...payload, side: panelSide() },
          motion: reducedMotion?.matches ? 'open' : 'entering',
        });
        void refreshApps();
      }),
    );
    watch(
      listen<{ generation: number }>('quick-actions-closing', ({ payload: { generation } }) => {
        const state = current.current;
        if (!mounted || state.opening?.generation !== generation || state.motion === 'closing') return;
        stopTimers(state);
        commit({ ...state, motion: 'closing' });
        if (reducedMotion?.matches) finishMotion(generation, 'closing');
      }),
    );
    watch(
      listen<{ generation: number }>('quick-actions-closed', ({ payload: { generation } }) => {
        if (mounted && current.current.opening?.generation === generation) clearOpening();
      }),
    );
    watch(
      listen('quick-actions-release', () => {
        const state = current.current;
        if (!mounted || state.opening?.mode !== 'hold' || inputLocked(state)) return;
        const app = selectedApp(state);
        if (app && state.highlight) run(app, state.highlight.index);
        else dismiss();
      }),
    );
    watch(
      listen<ActionRequest & { expectsResult: boolean }>('quick-actions-delivered', ({ payload }) => {
        const state = current.current;
        if (!mounted || !matchesRequest(state, payload)) return;
        stopActionTimer(state.action);
        if (!payload.expectsResult) {
          dismiss();
          return;
        }
        const timer = window.setTimeout(() => {
          // The action was delivered, so no result is not an error: leave as for an app without results.
          if (matchesRequest(current.current, payload)) dismiss();
        }, resultTimeout);
        commit({ ...state, action: { ...payload, phase: 'confirming', timer } });
      }),
    );
    watch(
      listen<ResultEvent>('quick-actions-result', ({ payload }) => {
        const state = current.current;
        if (!mounted || !payload.requestId || !matchesRequest(state, payload)) return;
        stopActionTimer(state.action);
        commit({ ...state, action: { ...payload, requestId: payload.requestId, phase: 'result' } });
      }),
    );
    for (const [name, phase] of [
      ['quick-actions-pending-expired', 'connectFailed'],
      ['quick-actions-launch-failed', 'launchFailed'],
    ] as const) {
      watch(
        listen<ActionRequest>(name, ({ payload }) => {
          const state = current.current;
          if (mounted && state.action?.phase === 'opening' && matchesRequest(state, payload)) {
            commit({ ...state, action: { ...payload, phase } });
          }
        }),
      );
    }
    watch(
      subscribeRegistry((registry) => {
        const state = current.current;
        if (!mounted || registry.revision < state.registry.revision) return;
        if (state.motion === 'closing') {
          commit({ ...state, registry });
          return;
        }
        const launches = new Map(state.launches);
        for (const { app } of registry.apps) {
          stopLaunch(launches.get(app.id));
          launches.delete(app.id);
        }
        commit(reconcileApps({ ...state, launches }, registry));
        void refreshApps();
      }),
    );

    function onKeyDown(event: KeyboardEvent) {
      const state = current.current;
      if (!state.opening || isClosing(state) || event.defaultPrevented) return;
      const { key } = event;
      if (key === 'Escape') {
        event.preventDefault();
        dismiss();
        return;
      }
      if (event.ctrlKey || event.altKey || event.metaKey || inputLocked(state)) return;
      const { apps } = state;
      const app = selectedApp(state);
      if (!app) return;

      if (key === 'ArrowLeft' || key === 'ArrowRight') {
        event.preventDefault();
        const index = (apps.indexOf(app) + (key === 'ArrowRight' ? 1 : -1) + apps.length) % apps.length;
        selectApp(apps[index].id);
        wheel.current?.focus({ preventScroll: true });
      } else if (key === 'ArrowUp' || key === 'ArrowDown') {
        event.preventDefault();
        if (!canRun(app) || state.launches.get(app.id)?.phase === 'opening') return;
        const indices = app.actions.flatMap((item, index) => (item.enabled ? [index] : []));
        if (!indices.length) return;
        const at = state.highlight ? indices.indexOf(state.highlight.index) : -1;
        const index = indices[at < 0 ? 0 : (at + (key === 'ArrowDown' ? 1 : -1) + indices.length) % indices.length];
        commit({ ...state, highlight: { index, pointer: false } });
        list.current?.focus({ preventScroll: true });
        list.current?.querySelector(`#${actionElementId(index)}`)?.scrollIntoView?.({ block: 'nearest' });
      } else if (key === 'Enter' || /^[1-9]$/.test(key)) {
        event.preventDefault();
        if (event.repeat) return;
        if (key !== 'Enter') run(app, Number(key) - 1);
        else if (event.shiftKey && app.connection) show(app);
        else if (state.action?.phase === 'connectFailed' && state.action.id === app.id) retryAction(app);
        else if (state.highlight && !event.shiftKey) run(app, state.highlight.index);
        else if (!app.connection) launch(app);
      }
    }

    function onClick(event: MouseEvent) {
      if (event.target === stage.current || event.target === wheel.current) dismiss();
    }

    function onMotionPreference({ matches }: MediaQueryListEvent) {
      const { opening, motion } = current.current;
      if (matches && opening && motion !== 'open') finishMotion(opening.generation, motion);
    }

    window.addEventListener('keydown', onKeyDown);
    window.addEventListener('click', onClick);
    reducedMotion?.addEventListener('change', onMotionPreference);
    return () => {
      mounted = false;
      stopTimers(current.current);
      current.current = { ...initial, registry: current.current.registry };
      for (const stop of stops) stop();
      window.removeEventListener('keydown', onKeyDown);
      window.removeEventListener('click', onClick);
      reducedMotion?.removeEventListener('change', onMotionPreference);
    };
  }, [clearOpening, commit, dismiss, finishMotion, launch, retryAction, run, selectApp, show]);

  return { view, app: selectedApp(view), stage, wheel, list, aim, selectApp, hover, run, show, launch, retryAction, openSettings, finishMotion };
}
