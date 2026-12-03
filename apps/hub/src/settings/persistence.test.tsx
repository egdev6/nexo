// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeAll, beforeEach, expect, it, vi } from 'vitest';
import { listen } from '@tauri-apps/api/event';
import HubApp from '../App';
import type { QuickActionsApp, QuickActionsAppSetting } from '../model';
import { sampleApps, sampleNews } from '../sample';
import { type RegistrySnapshot, subscribeRegistry } from '../shell/registry';

// Settings tests use explicit fixtures; the native App otherwise loads the official catalog.
const App = () => <HubApp apps={sampleApps} news={sampleNews} />;

const bridge = vi.hoisted(() => ({ invoke: vi.fn(), tauri: true, onQuit: null as null | ((event?: { payload: string }) => Promise<void>) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: bridge.invoke, isTauri: () => bridge.tauri }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ hide: vi.fn().mockResolvedValue(undefined) }) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, callback: (event?: { payload: string }) => Promise<void>) => {
    if (name !== 'quit-requested') return () => {};
    bridge.onQuit = callback;
    return () => {
      bridge.onQuit = null;
    };
  }),
}));
vi.mock('../shell/registry', () => ({ subscribeRegistry: vi.fn().mockResolvedValue(() => {}), exitHubOnly: vi.fn() }));

const official = { id: 'official', label: 'Catálogo oficial egdev', kind: 'official' };
const initial = {
  language: 'es',
  startWithWindows: false,
  showNewsOnOpen: true,
  accent: '#ff0036',
  compact: false,
  opacity: 85,
  blur: 24,
  firstRunComplete: false,
  quickActionsShortcut: '',
  quickActionsMode: 'press',
  quickActionsScale: 100,
  quickActionsApps: [] as QuickActionsAppSetting[],
  sources: [official],
};
const connectedApp: QuickActionsApp = {
  id: 'antena',
  name: 'Antena',
  source: 'catalog',
  connected: true,
  responsive: true,
  launchable: true,
  actions: [
    { id: 'chat', label: 'Abrir chat' },
    { id: 'alerts', label: 'Pausar alertas' },
  ],
};
let listedApps: QuickActionsApp[];
let listFailed: boolean;
let stored: typeof initial;
let enabled: boolean;
let failSave: boolean;
let failRead: boolean;
let mismatch: boolean;
let load: Promise<unknown> | null;
let state: string;
let visible: boolean;

beforeAll(() =>
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  ),
);
beforeEach(() => {
  stored = structuredClone(initial);
  enabled = false;
  failSave = false;
  failRead = false;
  mismatch = false;
  load = null;
  state = 'missing';
  visible = false;
  listedApps = [];
  listFailed = false;
  bridge.onQuit = null;
  bridge.invoke.mockReset();
  bridge.invoke.mockImplementation(async (command: string, args?: { patch?: Partial<typeof initial> }) => {
    if (command === 'get_settings') return load ?? { settings: stored, state };
    if (command === 'local_apps_list') return [];
    if (command === 'quick_actions_apps') {
      if (listFailed) throw new Error('no disponible');
      return listedApps;
    }
    if (command === 'get_flyout_state') return { visible, sequence: visible ? 1 : 0, cycle: visible ? 1 : 0, at: Date.now() };
    if (command === 'save_settings') {
      if (failSave) throw new Error('disco lleno');
      stored = { ...stored, ...args?.patch };
      return stored;
    }
    if (command === 'recover_settings') {
      state = 'ready';
      stored = structuredClone(initial);
      return stored;
    }
    if (command === 'plugin:autostart|is_enabled') {
      if (failRead) throw new Error('sistema no disponible');
      return enabled;
    }
    if (command === 'plugin:autostart|enable') {
      if (!mismatch) enabled = true;
      return;
    }
    if (command === 'plugin:autostart|disable') {
      if (!mismatch) enabled = false;
      return;
    }
    if (command === 'backdrop_available') return false;
    if (command === 'apply_saved_language' || command === 'apply_quick_actions') return;
    if (command === 'quit_after_settings' || command === 'hub_only_exit') return;
    throw new Error(`unexpected command: ${command}`);
  });
});
afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function tab(name: string) {
  const element = screen.getByRole('tab', { name });
  fireEvent.mouseDown(element, { button: 0 });
  fireEvent.click(element);
}
async function openSettings() {
  const close = screen.queryByRole('button', { name: 'Cerrar novedades' });
  if (close) fireEvent.click(close);
  fireEvent.click(await screen.findByRole('button', { name: 'Ajustes' }));
}

it('hydrates before onboarding or news can act', async () => {
  let resolve!: (value: unknown) => void;
  load = new Promise((done) => {
    resolve = done;
  });
  render(<App />);
  expect(bridge.invoke).toHaveBeenCalledWith('get_settings');
  expect(screen.queryByRole('button', { name: 'Continuar' })).toBeNull();
  expect(screen.queryByRole('dialog')).toBeNull();
  resolve({ settings: stored, state: 'missing' });
  expect(await screen.findByRole('button', { name: 'Continuar' })).toBeTruthy();
});

const applyCalls = () => bridge.invoke.mock.calls.filter(([command]) => command === 'apply_quick_actions');
const saveCalls = () => bridge.invoke.mock.calls.filter(([command]) => command === 'save_settings');
const listCalls = () => bridge.invoke.mock.calls.filter(([command]) => command === 'quick_actions_apps');

async function openWidgetSettings() {
  stored = { ...stored, firstRunComplete: true, showNewsOnOpen: false };
  render(<App />);
  await openSettings();
  expect(listCalls()).toEqual([]);
  tab('Widget');
}

it('previews the saved scale, patches 5-point steps, and does not go past either limit', async () => {
  await openWidgetSettings();
  const slider = screen.getByRole('slider', { name: 'Tamaño del widget' });
  const preview = screen.getByRole('img', { name: 'Vista previa del tamaño del widget' });
  expect(slider.getAttribute('aria-valuemin')).toBe('75');
  expect(slider.getAttribute('aria-valuemax')).toBe('150');
  expect(slider.getAttribute('aria-valuetext')).toBe('100 %');
  expect(preview.style.transform).toBe('scale(1)');

  const scales: number[] = [];
  for (const [key, scale, changed] of [
    ['ArrowRight', 105, true],
    ['Home', 75, true],
    ['ArrowLeft', 75, false],
    ['End', 150, true],
    ['ArrowRight', 150, false],
  ] as const) {
    fireEvent.keyDown(slider, { key });
    expect(slider.getAttribute('aria-valuetext')).toBe(`${scale} %`);
    expect(preview.style.transform).toBe(`scale(${scale / 100})`);
    if (changed) scales.push(scale);
    await act(async () => fireEvent.blur(window));
    expect(saveCalls()).toEqual(scales.map((quickActionsScale) => ['save_settings', { patch: { quickActionsScale } }]));
    expect(stored.quickActionsScale).toBe(scale);
  }
  expect(applyCalls()).toEqual([['apply_quick_actions', { shortcut: '', mode: 'press' }]]);
});

it('appends a newly enabled app and toggles existing entries without losing action preferences', async () => {
  const recado = { id: 'recado', enabled: false, disabledActions: ['idea'] };
  const antena = { id: 'antena', enabled: true, disabledActions: [] };
  stored.quickActionsApps = [recado];
  listedApps = [connectedApp, { ...connectedApp, id: 'recado', name: 'Recado', source: 'local', actions: [{ id: 'idea', label: 'Nueva idea' }] }];
  await openWidgetSettings();
  const apps = within(screen.getByRole('region', { name: 'Apps del widget' }));
  const antenaSwitch = await apps.findByRole('switch', { name: 'Mostrar Antena en el widget' });
  const recadoSwitch = apps.getByRole('switch', { name: 'Mostrar Recado en el widget' });
  expect(listCalls()).toEqual([['quick_actions_apps']]);
  expect(apps.getByRole('status').textContent).toBe('0 de 2 activadas');
  expect(apps.getByText('Catálogo · Conectada')).toBeTruthy();
  expect(apps.getByText('App local · Conectada')).toBeTruthy();
  expect(antenaSwitch.getAttribute('aria-checked')).toBe('false');
  expect(recadoSwitch.getAttribute('aria-checked')).toBe('false');
  expect(apps.queryByRole('button', { name: /Menú comunicado/ })).toBeNull();
  expect(apps.queryByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' })).toBeNull();
  expect(saveCalls()).toEqual([]);

  const payloads: ['save_settings', { patch: { quickActionsApps: readonly QuickActionsAppSetting[] } }][] = [];
  for (const [control, enabled, count, entries] of [
    [antenaSwitch, true, '1 de 2 activadas', [recado, antena]],
    [recadoSwitch, true, '2 de 2 activadas', [{ ...recado, enabled: true }, antena]],
    [recadoSwitch, false, '1 de 2 activadas', [recado, antena]],
  ] as const) {
    fireEvent.click(control);
    payloads.push(['save_settings', { patch: { quickActionsApps: entries } }]);
    await waitFor(() => expect(saveCalls()).toEqual(payloads));
    expect(stored.quickActionsApps).toEqual(entries);
    expect(control.getAttribute('aria-checked')).toBe(String(enabled));
    expect(apps.getByRole('status').textContent).toBe(count);
  }
  expect(apps.getByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' }).getAttribute('aria-checked')).toBe('true');
  expect(apps.queryByRole('switch', { name: 'Mostrar «Nueva idea» en el widget' })).toBeNull();
});

it('only adds and removes the selected action id from an enabled app’s disabled actions', async () => {
  const other = { id: 'other', enabled: false, disabledActions: ['keep'] };
  const antena = { id: 'antena', enabled: true, disabledActions: ['old-action'] };
  stored.quickActionsApps = [antena, other];
  listedApps = [connectedApp];
  await openWidgetSettings();
  const disclosure = await screen.findByRole('button', { name: 'Menú comunicado por la app · Antena' });
  expect(disclosure.getAttribute('aria-expanded')).toBe('true');
  fireEvent.click(disclosure);
  expect(disclosure.getAttribute('aria-expanded')).toBe('false');
  expect(screen.queryByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' })).toBeNull();
  fireEvent.click(disclosure);
  const action = screen.getByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' });
  const alerts = screen.getByRole('switch', { name: 'Mostrar «Pausar alertas» en el widget' });
  expect(action.getAttribute('aria-checked')).toBe('true');
  expect(alerts.getAttribute('aria-checked')).toBe('true');
  expect(saveCalls()).toEqual([]);

  fireEvent.click(action);
  const disabled = [{ ...antena, disabledActions: ['old-action', 'chat'] }, other];
  await waitFor(() => expect(saveCalls()).toEqual([['save_settings', { patch: { quickActionsApps: disabled } }]]));
  expect(stored.quickActionsApps).toEqual(disabled);
  expect(action.getAttribute('aria-checked')).toBe('false');
  expect(alerts.getAttribute('aria-checked')).toBe('true');

  fireEvent.click(action);
  await waitFor(() => expect(saveCalls()).toHaveLength(2));
  expect(saveCalls()[1]).toEqual(['save_settings', { patch: { quickActionsApps: [antena, other] } }]);
  expect(stored.quickActionsApps).toEqual([antena, other]);
  expect(action.getAttribute('aria-checked')).toBe('true');
  expect(alerts.getAttribute('aria-checked')).toBe('true');
});

it('toggles a declared catalog action without waiting for the app to connect', async () => {
  const actions = [{ id: 'queue', label: 'Abrir cola', icon: 'list', group: 'Publicaciones' }];
  listedApps = [{ ...connectedApp, connected: false, responsive: false, actions }];
  const entry = { id: 'antena', enabled: true, disabledActions: [] };
  stored.quickActionsApps = [entry];
  await openWidgetSettings();
  const action = await screen.findByRole('switch', { name: 'Mostrar «Abrir cola» en el widget' });
  expect(action.getAttribute('aria-checked')).toBe('true');
  expect(screen.queryByText('Abre la app una vez para ver sus acciones.')).toBeNull();
  expect(listCalls()).toEqual([['quick_actions_apps']]);
  expect(saveCalls()).toEqual([]);

  fireEvent.click(action);
  const disabled = [{ ...entry, disabledActions: ['queue'] }];
  await waitFor(() => expect(saveCalls()).toEqual([['save_settings', { patch: { quickActionsApps: disabled } }]]));
  expect(action.getAttribute('aria-checked')).toBe('false');
  expect(stored.quickActionsApps).toEqual(disabled);

  fireEvent.click(action);
  await waitFor(() =>
    expect(saveCalls()).toEqual([
      ['save_settings', { patch: { quickActionsApps: disabled } }],
      ['save_settings', { patch: { quickActionsApps: [entry] } }],
    ]),
  );
  expect(action.getAttribute('aria-checked')).toBe('true');
  expect(stored.quickActionsApps).toEqual([entry]);
});

it('shows unknown, empty and last-seen action states with the source and connection state', async () => {
  vi.spyOn(Date, 'now').mockReturnValue(Date.parse('2026-07-18T12:00:00Z'));
  listedApps = [
    { ...connectedApp, id: 'unknown', name: 'Encuadre', connected: false, responsive: false, actions: null },
    { ...connectedApp, id: 'empty', name: 'Recado', source: 'local', responsive: false, actions: [] },
    { ...connectedApp, name: 'Cadencia', source: 'connected', connected: false, responsive: false, seenAt: '2026-07-16T12:00:00Z' },
  ];
  stored.quickActionsApps = listedApps.map(({ id }) => ({ id, enabled: true, disabledActions: [] }));
  await openWidgetSettings();
  expect(await screen.findByText('Abre la app una vez para ver sus acciones.')).toBeTruthy();
  expect(screen.getByText('Esta app no ofrece acciones.')).toBeTruthy();
  expect(screen.getByText('Última vez vista: hace 2 días')).toBeTruthy();
  expect(screen.getByText('Catálogo · Sin abrir')).toBeTruthy();
  expect(screen.getByText('App local · No responde')).toBeTruthy();
  expect(screen.getByText('Detectada · Cerrada')).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' }).getAttribute('aria-checked')).toBe('true');
  expect(saveCalls()).toEqual([]);
});

it.each([false, true])('shows the empty or error state for the native app list (error: %s)', async (failed) => {
  listFailed = failed;
  await openWidgetSettings();
  const apps = within(screen.getByRole('region', { name: 'Apps del widget' }));
  if (failed) {
    expect((await apps.findByRole('alert')).textContent).toBe('No se pudo cargar la lista de apps.');
    expect(apps.queryByText(/Todavía no hay apps en Nexo/)).toBeNull();
  } else {
    expect(await apps.findByText('Todavía no hay apps en Nexo. Instala una del catálogo o añade una app local.')).toBeTruthy();
    expect(apps.getByRole('status').textContent).toBe('0 de 0 activadas');
    expect(apps.queryByRole('alert')).toBeNull();
  }
  expect(apps.queryByRole('switch')).toBeNull();
  expect(listCalls()).toEqual([['quick_actions_apps']]);
  expect(saveCalls()).toEqual([]);
});

it('reloads live actions when the registry revision changes while Widget is open', async () => {
  let publish!: (snapshot: RegistrySnapshot) => void;
  vi.mocked(subscribeRegistry).mockImplementationOnce(async (onSnapshot) => {
    publish = onSnapshot;
    return () => {};
  });
  listedApps = [{ ...connectedApp, connected: false, actions: null }];
  stored.quickActionsApps = [{ id: 'antena', enabled: true, disabledActions: ['chat'] }];
  await openWidgetSettings();
  expect(await screen.findByText('Abre la app una vez para ver sus acciones.')).toBeTruthy();
  expect(listCalls()).toEqual([['quick_actions_apps']]);

  listedApps = [connectedApp];
  act(() => publish({ apps: [], revision: 1 }));
  const action = await screen.findByRole('switch', { name: 'Mostrar «Abrir chat» en el widget' });
  expect(action.getAttribute('aria-checked')).toBe('false');
  expect(screen.queryByText('Abre la app una vez para ver sus acciones.')).toBeNull();
  expect(listCalls()).toEqual([['quick_actions_apps'], ['quick_actions_apps']]);
  expect(saveCalls()).toEqual([]);
});

it('opens Widget on the native open-settings event, even from another Settings tab', async () => {
  stored.firstRunComplete = true;
  visible = true;
  render(<App />);
  expect(await screen.findByRole('dialog', { name: 'Novedades' })).toBeTruthy();
  expect(screen.queryByRole('tab', { name: 'Widget' })).toBeNull();
  const onOpen = vi.mocked(listen).mock.calls.find(([name]) => name === 'open-settings')?.[1];
  if (!onOpen) throw new Error('open-settings listener was not registered');
  const openWidget = () => act(() => onOpen({ event: 'open-settings', id: 1, payload: { tab: 'widget' } }));

  openWidget();
  expect(await screen.findByRole('tabpanel', { name: 'Widget' })).toBeTruthy();
  expect(screen.queryByRole('dialog', { name: 'Novedades' })).toBeNull();
  expect(screen.getByRole('tab', { name: 'Widget' }).getAttribute('aria-selected')).toBe('true');
  tab('Apariencia');
  expect(screen.getByRole('tabpanel', { name: 'Apariencia' })).toBeTruthy();
  openWidget();
  expect(screen.getByRole('tabpanel', { name: 'Widget' })).toBeTruthy();
  expect(listCalls()).toEqual([['quick_actions_apps'], ['quick_actions_apps']]);

  fireEvent.click(screen.getByRole('button', { name: 'Volver' }));
  await openSettings();
  expect(screen.getByRole('tabpanel', { name: 'General' })).toBeTruthy();
});

it.each([
  ['', 'press'],
  ['Alt+F2', 'hold'],
])('applies the loaded quick-actions settings (%s, %s) before opening settings', async (shortcut, mode) => {
  stored = { ...stored, firstRunComplete: true, quickActionsShortcut: shortcut, quickActionsMode: mode };
  render(<App />);
  expect(await screen.findByText('Instaladas')).toBeTruthy();
  await waitFor(() => expect(applyCalls()).toEqual([['apply_quick_actions', { shortcut, mode }]]));
  expect(saveCalls()).toEqual([]);
});

it('saves and applies just the changed shortcut or mode, and preserves them on other changes', async () => {
  stored = { ...stored, firstRunComplete: true, showNewsOnOpen: false };
  render(<App />);
  await openSettings();
  tab('Widget');
  let panel = screen.getByRole('region', { name: 'Atajo y modo' });
  const group = within(panel).getByRole('radiogroup', { name: 'Modo' });
  expect(within(panel).getByText('El atajo abre el widget; eliges con clic o teclado.')).toBeTruthy();
  expect(within(panel).getByText('Mantén el atajo, apunta a una acción y suelta para ejecutarla.')).toBeTruthy();
  expect(within(group).getByRole('radio', { name: 'Pulsar para abrir' }).getAttribute('aria-checked')).toBe('true');
  const record = within(panel).getByRole('button', { name: 'Atajo' });
  fireEvent.click(record);
  fireEvent.keyDown(record, { key: 'F2', code: 'F2', altKey: true });
  await waitFor(() => expect(applyCalls()).toHaveLength(2));
  expect(applyCalls()[1]).toEqual(['apply_quick_actions', { shortcut: 'Alt+F2', mode: 'press' }]);
  expect(saveCalls()[0]).toEqual(['save_settings', { patch: { quickActionsShortcut: 'Alt+F2' } }]);
  expect(stored.quickActionsShortcut).toBe('Alt+F2');
  expect(stored.quickActionsMode).toBe('press');

  const hold = within(group).getByRole('radio', { name: 'Mantener y soltar' });
  fireEvent.click(hold);
  await waitFor(() => expect(applyCalls()).toHaveLength(3));
  expect(applyCalls()[2]).toEqual(['apply_quick_actions', { shortcut: 'Alt+F2', mode: 'hold' }]);
  expect(saveCalls()[1]).toEqual(['save_settings', { patch: { quickActionsMode: 'hold' } }]);
  expect(stored.quickActionsMode).toBe('hold');
  expect(hold.getAttribute('aria-checked')).toBe('true');

  tab('General');
  fireEvent.click(screen.getByRole('switch', { name: 'Mostrar novedades al abrir' }));
  await waitFor(() => expect(stored.showNewsOnOpen).toBe(true));
  expect(saveCalls()[2]).toEqual(['save_settings', { patch: { showNewsOnOpen: true } }]);
  expect(applyCalls()).toHaveLength(3);
  expect(stored.quickActionsShortcut).toBe('Alt+F2');
  expect(stored.quickActionsMode).toBe('hold');

  tab('Widget');
  panel = screen.getByRole('region', { name: 'Atajo y modo' });
  fireEvent.click(within(panel).getByRole('button', { name: 'Quitar' }));
  await waitFor(() => expect(applyCalls()).toHaveLength(4));
  expect(applyCalls()[3]).toEqual(['apply_quick_actions', { shortcut: '', mode: 'hold' }]);
  expect(saveCalls()[3]).toEqual(['save_settings', { patch: { quickActionsShortcut: '' } }]);
  expect(stored.quickActionsShortcut).toBe('');
  expect(stored.quickActionsMode).toBe('hold');
  expect(within(panel).getByText('Sin atajo')).toBeTruthy();
});

it('rejects a captured key with no Tauri equivalent without saving or reapplying the shortcut', async () => {
  stored.quickActionsShortcut = 'Alt+F2';
  await openWidgetSettings();
  const panel = within(screen.getByRole('region', { name: 'Atajo y modo' }));
  const record = panel.getByRole('button', { name: 'Atajo' });
  fireEvent.click(record);
  fireEvent.keyDown(record, { key: 'BrightnessUp', code: 'BrightnessUp', ctrlKey: true });
  await act(async () => fireEvent.blur(window));
  expect(record.getAttribute('aria-invalid')).toBe('true');
  expect(panel.getByText('Ese atajo no es válido. Usa un modificador y una tecla.')).toBeTruthy();
  expect(panel.getByText('F2').tagName).toBe('KBD');
  expect(saveCalls()).toEqual([]);
  expect(applyCalls()).toEqual([['apply_quick_actions', { shortcut: 'Alt+F2', mode: 'press' }]]);
  expect(stored.quickActionsShortcut).toBe('Alt+F2');
});

it.each([
  ['nexo.quickActions.invalid', 'Ese atajo no es válido. Usa un modificador y una tecla.'],
  ['nexo.quickActions.taken', 'Ese atajo ya lo usa otra aplicación. Elige otro.'],
])('shows %s on the labelled record control without reverting the saved shortcut', async (code, message) => {
  stored = { ...stored, firstRunComplete: true, showNewsOnOpen: false, quickActionsShortcut: 'Ctrl+Alt+Space' };
  const normalInvoke = bridge.invoke.getMockImplementation();
  if (!normalInvoke) throw new Error('Missing native mock');
  bridge.invoke.mockImplementation(async (command: string, args?: { shortcut?: string }) => {
    if (command === 'apply_quick_actions' && args?.shortcut) throw code;
    return normalInvoke(command, args);
  });
  render(<App />);
  await openSettings();
  tab('Widget');
  const panel = within(screen.getByRole('region', { name: 'Atajo y modo' }));
  const findInvalidRecord = () => panel.findByRole('button', { name: 'Atajo', description: (description) => description.includes(message) });
  const record = await findInvalidRecord();
  expect(panel.getByLabelText('Atajo')).toBe(record);
  expect(record.getAttribute('aria-invalid')).toBe('true');
  expect(panel.getByText(message).textContent).toBe(message);
  expect(stored.quickActionsShortcut).toBe('Ctrl+Alt+Space');

  fireEvent.click(record);
  fireEvent.keyDown(record, { key: 'F2', code: 'F2', altKey: true });
  await waitFor(() => expect(applyCalls()).toHaveLength(2));
  expect(await findInvalidRecord()).toBe(record);
  expect(record.getAttribute('aria-invalid')).toBe('true');
  expect(stored.quickActionsShortcut).toBe('Alt+F2');
  expect(panel.getByText('F2').tagName).toBe('KBD');
  expect(saveCalls()).toEqual([['save_settings', { patch: { quickActionsShortcut: 'Alt+F2' } }]]);

  fireEvent.click(panel.getByRole('button', { name: 'Quitar' }));
  await waitFor(() => expect(panel.queryByText(message)).toBeNull());
  expect(record.hasAttribute('aria-invalid')).toBe(false);
  await waitFor(() => expect(applyCalls()).toHaveLength(3));
  expect(applyCalls()[2]).toEqual(['apply_quick_actions', { shortcut: '', mode: 'press' }]);
  expect(stored.quickActionsShortcut).toBe('');
  expect(panel.getByText('Sin atajo')).toBeTruthy();
});

it('completes onboarding only after the language and flag are saved, with retry on failure', async () => {
  failSave = true;
  render(<App />);
  fireEvent.click(await screen.findByRole('radio', { name: 'English' }));
  fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toMatch(/disco lleno/i);
  expect(alert.classList.contains('eg-notice')).toBe(true);
  expect(alert.getAttribute('lang')).toBe('en');
  expect(within(alert).getByRole('button', { name: 'Retry' })).toBeTruthy();
  expect(screen.queryByText('Instaladas')).toBeNull();
  expect(stored.firstRunComplete).toBe(false);
  failSave = false;
  fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  expect(await screen.findByText('Installed')).toBeTruthy();
  expect(stored.language).toBe('en');
  expect(stored.firstRunComplete).toBe(true);
});

it('restores appearance, skips onboarding and preserves configured sources', async () => {
  stored = {
    ...stored,
    firstRunComplete: true,
    showNewsOnOpen: false,
    accent: '#3b82f6',
    compact: true,
    opacity: 0,
    blur: 40,
    sources: [official, { id: 'local-1', label: 'Trabajo', kind: 'local' }],
  };
  render(<App />);
  expect(await screen.findByText('Instaladas')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Continuar' })).toBeNull();
  expect(screen.queryByRole('dialog')).toBeNull();
  const main = screen.getByRole('main');
  expect(main.style.getPropertyValue('--hub-accent')).toBe('#3b82f6');
  expect(main.style.getPropertyValue('--hub-density')).toBe('0.8');
  expect(main.style.getPropertyValue('--hub-opacity')).toBe('0');
  expect(main.style.getPropertyValue('--hub-blur')).toBe('40px');
  await openSettings();
  tab('Apps locales');
  await waitFor(() => expect(screen.getByRole('button', { name: 'Añadir app' }).hasAttribute('disabled')).toBe(false));
  expect(screen.queryByText('Catálogo oficial egdev')).toBeNull();
  expect(screen.queryByText('Trabajo')).toBeNull();
  expect(stored.sources).toEqual([official, { id: 'local-1', label: 'Trabajo', kind: 'local' }]);
});

it('persists the popup opt-out and shares it with settings after a restart', async () => {
  stored.firstRunComplete = true;
  visible = true;
  const { unmount } = render(<App />);
  const dialog = await screen.findByRole('dialog', { name: 'Novedades' });
  fireEvent.click(within(dialog).getByRole('checkbox', { name: 'No mostrar al abrir' }));
  await waitFor(() => expect(stored.showNewsOnOpen).toBe(false));
  unmount();
  render(<App />);
  expect(await screen.findByText('Instaladas')).toBeTruthy();
  expect(screen.queryByRole('dialog')).toBeNull();
  await openSettings();
  expect(screen.getByRole('switch', { name: 'Mostrar novedades al abrir' }).getAttribute('aria-checked')).toBe('false');
});

it('reports an unreadable configuration and requires explicit recovery', async () => {
  state = 'corrupt';
  render(<App />);
  expect((await screen.findByRole('alert')).textContent).toMatch(/ajustes/i);
  expect(bridge.invoke).not.toHaveBeenCalledWith('save_settings', expect.anything());
  fireEvent.click(screen.getByRole('button', { name: /recuperar/i }));
  expect(await screen.findByRole('button', { name: 'Continuar' })).toBeTruthy();
  expect(bridge.invoke).toHaveBeenCalledWith('recover_settings');
});

it('confirms autostart from OS readback before persisting', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  render(<App />);
  await openSettings();
  const toggle = await screen.findByRole('switch', { name: 'Iniciar con Windows' });
  await waitFor(() => expect(toggle.hasAttribute('disabled')).toBe(false));
  fireEvent.click(toggle);
  await waitFor(() => expect(stored.startWithWindows).toBe(true));
  expect(enabled).toBe(true);
  expect(bridge.invoke).toHaveBeenCalledWith('plugin:autostart|enable');
  expect(bridge.invoke.mock.calls.filter(([command]) => command === 'plugin:autostart|is_enabled').length).toBeGreaterThanOrEqual(2);
});

it('disables autostart and confirms the OS state before saving', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  stored.startWithWindows = true;
  enabled = true;
  render(<App />);
  await openSettings();
  const toggle = screen.getByRole('switch', { name: 'Iniciar con Windows' });
  await waitFor(() => expect(toggle.getAttribute('aria-checked')).toBe('true'));
  fireEvent.click(toggle);
  await waitFor(() => expect(stored.startWithWindows).toBe(false));
  expect(enabled).toBe(false);
  expect(bridge.invoke).toHaveBeenCalledWith('plugin:autostart|disable');
  expect(bridge.invoke.mock.calls.filter(([command]) => command === 'plugin:autostart|is_enabled').length).toBeGreaterThanOrEqual(2);
});

it('leaves autostart unknown when OS readback fails', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  const normalInvoke = bridge.invoke.getMockImplementation()!;
  let reads = 0;
  bridge.invoke.mockImplementation(async (command: string, args?: { patch?: Partial<typeof initial> }) => {
    if (command === 'plugin:autostart|is_enabled' && ++reads > 1) throw new Error('lectura fallida');
    return normalInvoke(command, args);
  });
  render(<App />);
  await openSettings();
  const toggle = screen.getByRole('switch', { name: 'Iniciar con Windows' });
  await waitFor(() => expect(toggle.hasAttribute('disabled')).toBe(false));
  fireEvent.click(toggle);
  expect((await screen.findByRole('alert')).textContent).toMatch(/lectura fallida/i);
  expect(toggle.hasAttribute('disabled')).toBe(true);
  expect(stored.startWithWindows).toBe(false);
});

it('serializes rapid independent changes without restoring a stale snapshot', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  let release!: () => void;
  const gate = new Promise<void>((resolve) => {
    release = resolve;
  });
  const normalInvoke = bridge.invoke.getMockImplementation()!;
  let firstSave = true;
  bridge.invoke.mockImplementation(async (command: string, args?: { patch?: Partial<typeof initial> }) => {
    if (command === 'save_settings' && firstSave) {
      firstSave = false;
      await gate;
    }
    return normalInvoke(command, args);
  });
  render(<App />);
  await openSettings();
  fireEvent.click(screen.getByRole('radio', { name: 'English' }));
  await waitFor(() => expect(firstSave).toBe(false));
  fireEvent.click(screen.getByRole('switch', { name: 'Mostrar novedades al abrir' }));
  release();
  await waitFor(() => expect(stored).toMatchObject({ language: 'en', showNewsOnOpen: true }));
  expect(screen.getByRole('radio', { name: 'English' }).getAttribute('aria-checked')).toBe('true');
});

it('reconciles an external autostart change and allows retry after a failed read', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  stored.startWithWindows = true;
  failRead = true;
  render(<App />);
  await openSettings();
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toMatch(/inicio/i);
  expect(alert.classList.contains('eg-notice')).toBe(true);
  expect(within(alert).getByRole('button', { name: /Reintentar inicio automático/i })).toBeTruthy();
  expect(screen.getByRole('switch', { name: 'Iniciar con Windows' }).hasAttribute('disabled')).toBe(true);
  failRead = false;
  fireEvent.click(screen.getByRole('button', { name: /Reintentar inicio automático/i }));
  await waitFor(() => expect(stored.startWithWindows).toBe(false));
  enabled = true;
  fireEvent.focus(window);
  await waitFor(() => expect(stored.startWithWindows).toBe(true));
  expect(screen.getByRole('switch', { name: 'Iniciar con Windows' }).getAttribute('aria-checked')).toBe('true');
});

it('does not quit or lose the pending edit when its save fails', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  render(<App />);
  await openSettings();
  failSave = true;
  fireEvent.click(screen.getByRole('radio', { name: 'English' }));
  await waitFor(() => expect(bridge.onQuit).not.toBeNull());
  await act(async () => {
    await bridge.onQuit?.();
  });
  expect(bridge.invoke).not.toHaveBeenCalledWith('quit_after_settings');
  expect(stored.language).toBe('es');
  expect((await screen.findByRole('alert')).textContent).toMatch(/no se pudieron guardar/i);
  failSave = false;
  fireEvent.click(screen.getByRole('button', { name: 'Reintentar' }));
  await waitFor(() => expect(stored.language).toBe('en'));
  await act(async () => {
    await bridge.onQuit?.();
  });
  expect(bridge.invoke).toHaveBeenCalledWith('quit_after_settings');
});

it('flushes pending settings before a tray-requested hub-only exit', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  render(<App />);
  await openSettings();
  failSave = true;
  fireEvent.click(screen.getByRole('radio', { name: 'English' }));
  await waitFor(() => expect(bridge.onQuit).not.toBeNull());
  await act(async () => {
    await bridge.onQuit?.({ payload: 'hub-only' });
  });
  expect(bridge.invoke).not.toHaveBeenCalledWith('hub_only_exit');
  expect(bridge.invoke).not.toHaveBeenCalledWith('quit_after_settings');
  expect(stored.language).toBe('es');
  failSave = false;
  await act(async () => {
    await bridge.onQuit?.({ payload: 'hub-only' });
  });
  expect(stored.language).toBe('en');
  expect(bridge.invoke).toHaveBeenCalledWith('hub_only_exit');
});

it.each([
  ['es', 'Ajustes', 'English', 'No se puede cambiar la fuente del catálogo de esta manera.'],
  ['en', 'Settings', 'Español', 'The catalog source cannot be changed this way.'],
])('localizes a rejected source change in %s without saving', async (language, settingsLabel, choice, message) => {
  stored.language = language;
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  const normalInvoke = bridge.invoke.getMockImplementation()!;
  bridge.invoke.mockImplementation(async (command: string, args?: { patch?: Partial<typeof initial> }) => {
    if (command === 'save_settings') throw 'nexo.config.sourceSelectionRequired';
    return normalInvoke(command, args);
  });
  render(<App />);
  fireEvent.click(await screen.findByRole('button', { name: settingsLabel }));
  fireEvent.click(screen.getByRole('radio', { name: choice }));
  expect((await screen.findByRole('alert')).textContent).toContain(message);
  expect(stored.language).toBe(language);
});

it('shows a retryable autostart error instead of confirming a mismatch', async () => {
  stored.firstRunComplete = true;
  stored.showNewsOnOpen = false;
  mismatch = true;
  render(<App />);
  await openSettings();
  const toggle = await screen.findByRole('switch', { name: 'Iniciar con Windows' });
  await waitFor(() => expect(toggle.hasAttribute('disabled')).toBe(false));
  fireEvent.click(toggle);
  expect((await screen.findByRole('alert')).textContent).toMatch(/inicio|sistema/i);
  expect(stored.startWithWindows).toBe(false);
  expect(toggle.getAttribute('aria-checked')).toBe('false');
  expect(screen.getByRole('button', { name: /reintentar/i })).toBeTruthy();
});
