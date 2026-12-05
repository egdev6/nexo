// @vitest-environment jsdom
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import type { Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Language, QuickActionsApp, QuickActionsAppSetting, QuickActionsMode } from '../model';
import type { RegistryApp, RegistrySnapshot } from '../shell/registry';
import { mockImageLoading } from '../test-helpers/image-loading';

const native = vi.hoisted(() => ({
  roots: [] as Root[],
  invoke: vi.fn(),
  listen: vi.fn(),
  subscribeRegistry: vi.fn(),
  isTauri: vi.fn(),
  getCurrentWindow: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: native.invoke, isTauri: native.isTauri }));
vi.mock('@tauri-apps/api/event', () => ({ listen: native.listen }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: native.getCurrentWindow }));
vi.mock('../shell/registry', () => ({ subscribeRegistry: native.subscribeRegistry }));
vi.mock('../App', () => ({ default: () => <main>Panel principal</main> }));
vi.mock('react-dom/client', async (load) => {
  const actual = await load<typeof import('react-dom/client')>();
  return {
    ...actual,
    createRoot: (...args: Parameters<typeof actual.createRoot>) => {
      const root = actual.createRoot(...args);
      native.roots.push(root);
      return root;
    },
  };
});

const antena: RegistryApp = {
  app: { id: 'antena', name: 'Antena', version: '1' },
  capabilities: ['menu', 'show'],
  generation: 3,
  menu_revision: 4,
  menu: [
    { id: 'live', label: 'Iniciar directo', enabled: true },
    { id: 'alerts', label: 'Pausar alertas', enabled: true },
  ],
  unified: true,
  responsive: true,
};
const recado: RegistryApp = {
  ...antena,
  app: { id: 'recado', name: 'Recado', version: '2' },
  generation: 6,
  menu_revision: 8,
  menu: [
    { id: 'note', label: 'Nota rápida', enabled: true },
    { id: 'idea', label: 'Nueva idea', enabled: true },
  ],
};
const pizarra: RegistryApp = { ...antena, app: { id: 'pizarra', name: 'Pizarra', version: '1' }, responsive: false };
const cadencia: QuickActionsApp = {
  id: 'cadencia',
  name: 'Cadencia',
  source: 'catalog',
  connected: false,
  responsive: false,
  launchable: true,
  actions: [{ id: 'cached', label: 'Acción recordada' }],
};
const connectedCadencia: RegistryApp = {
  ...antena,
  app: { id: 'cadencia', name: 'Cadencia', version: '1' },
  generation: 9,
  menu_revision: 2,
  menu: [
    { id: 'calendar', label: 'Ver calendario', enabled: true },
    { id: 'draft', label: 'Nuevo borrador', enabled: true },
  ],
};
const include = ({ app, menu, responsive }: RegistryApp): QuickActionsApp => ({
  id: app.id,
  name: app.name,
  source: 'connected',
  connected: true,
  responsive,
  launchable: false,
  actions: menu.map(({ id, label }) => ({ id, label })),
});
const catalogIcon = 'https://egdev6.github.io/nexo-catalog/icons/antena.png';
const pngIcon = 'data:image/png;base64,iVBORw0KGgo=';
const icoIcon = 'data:image/x-icon;base64,AAABAA==';
const setting = (id: string, disabledActions: string[] = [], enabled = true): QuickActionsAppSetting => ({ id, enabled, disabledActions });
const sessions = new Map<string, (event: { payload: unknown }) => void>();
let publish: ((snapshot: RegistrySnapshot) => void) | undefined;
let apps: RegistryApp[];
let available: QuickActionsApp[] | undefined;
let generation: number;
let reducedMotion: boolean;
let reducedTransparency: boolean;
let nativeBackdrop: boolean;
let backdropApplied: boolean;
let pendingBackdrop: Promise<boolean> | undefined;

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  generation = 0;
  reducedMotion = true;
  reducedTransparency = false;
  nativeBackdrop = false;
  backdropApplied = true;
  pendingBackdrop = undefined;
  vi.stubGlobal('matchMedia', (media: string) => ({
    media,
    matches: (media === '(prefers-reduced-motion: reduce)' && reducedMotion) || (media === '(prefers-reduced-transparency: reduce)' && reducedTransparency),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }));
  native.isTauri.mockReturnValue(true);
  native.invoke.mockImplementation(async (command: string, args?: { generation?: number; id?: string; itemId?: string; requestId?: string }) => {
    if (command === 'quick_actions_apps') return available ?? apps.map(include);
    if (command === 'backdrop_available') return nativeBackdrop;
    if (command === 'set_surface_clip') return pendingBackdrop ?? backdropApplied;
    if (command === 'run_quick_action' && args?.generation !== undefined) {
      const { id, itemId, requestId } = args;
      const expectsResult = apps.find(({ app }) => app.id === id)?.capabilities.includes('action_result') ?? false;
      queueMicrotask(() => sessions.get('quick-actions-delivered')?.({ payload: { id, itemId, requestId, expectsResult } }));
    }
    if (command === 'request_close_quick_actions' || command === 'open_quick_actions_settings') {
      sessions.get('quick-actions-closing')?.({ payload: { generation: args?.generation ?? generation } });
    }
    return null;
  });
  sessions.clear();
  apps = [antena, recado, pizarra];
  available = undefined;
  publish = undefined;
  native.subscribeRegistry.mockImplementation(async (callback: typeof publish) => {
    publish = callback;
    publish?.({ revision: 1, apps });
    return () => {
      if (publish === callback) publish = undefined;
    };
  });
  native.listen.mockImplementation(async (name: string, handler: (event: { payload: unknown }) => void) => {
    sessions.set(name, handler);
    return () => {
      if (sessions.get(name) === handler) sessions.delete(name);
    };
  });
});

afterEach(() => {
  act(() => {
    for (const root of native.roots.splice(0)) root.unmount();
  });
  document.getElementById('root')?.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

async function boot(label = 'quick-actions') {
  native.getCurrentWindow.mockReturnValue({ label });
  const root = document.createElement('div');
  root.id = 'root';
  document.body.append(root);
  await act(async () => {
    await import('../main');
  });
}

interface OpeningPayload {
  mode: QuickActionsMode;
  accent: string;
  language: Language;
  scale: number;
  opacity: number;
  blur: number;
  apps: QuickActionsAppSetting[];
}

async function opened(overrides: Partial<OpeningPayload> = {}) {
  const payload = {
    generation: ++generation,
    mode: 'press',
    accent: '#ff0036',
    language: 'es',
    scale: 100,
    opacity: 85,
    blur: 24,
    apps: apps.map(({ app }) => setting(app.id)),
    ...overrides,
  };
  await act(async () => sessions.get('quick-actions-opened')?.({ payload }));
}

function closing(id = generation) {
  act(() => sessions.get('quick-actions-closing')?.({ payload: { generation: id } }));
}

function animationEnd(node: Element, name: string) {
  // React uses the WebKit event in jsdom when AnimationEvent is unavailable.
  const type = !('AnimationEvent' in window) && 'WebkitAnimation' in document.documentElement.style ? 'webkitAnimationEnd' : 'animationend';
  fireEvent(node, Object.assign(new Event(type, { bubbles: true }), { animationName: name }));
}

function scene() {
  const element = screen.getByRole('img', { name: 'Nexo' }).closest<HTMLElement>('.quick-actions');
  if (!element) throw new Error('The Nexo logo is not inside the quick-actions widget.');
  return element;
}

function release() {
  act(() => sessions.get('quick-actions-release')?.({ payload: {} }));
}

async function widget(overrides?: Partial<OpeningPayload>) {
  await boot();
  await opened(overrides);
}

const wheel = (name = 'Acciones rápidas de Nexo') => screen.getByRole('menu', { name });
const actions = (app = 'Antena') => within(screen.getByRole('menu', { name: `Acciones de ${app}` }));
const tileLabels = () =>
  within(wheel())
    .getAllByRole('menuitem')
    .map((tile) => tile.getAttribute('aria-label'));
const press = (key: string, shiftKey = false) => fireEvent.keyDown(window, { key, shiftKey });
const invocations = () => native.invoke.mock.calls.filter(([command]) => command !== 'backdrop_available');
const commands = () => invocations().filter(([command]) => command !== 'quick_actions_apps');
const closeRequest = () => ['request_close_quick_actions', { generation }];
const hide = () => ['hide_quick_actions', { generation }];
const launchCadencia = ['launch_quick_actions_app', { id: 'cadencia' }];
const queuedRequest = (sequence = 1) => ({ id: 'cadencia', itemId: 'cached', requestId: `${generation}:${sequence}` });

function actionEvent(name: string, payload: object) {
  act(() => sessions.get(name)?.({ payload }));
}

function activation(app: RegistryApp, itemId: string, opening = generation) {
  const args = { id: app.app.id, generation: app.generation, menuRevision: app.menu_revision, itemId, requestId: `${opening}:1` };
  return ['run_quick_action', args];
}

async function expectHiddenAfter(command?: unknown[]) {
  const expected = [...(command ? [command] : []), closeRequest(), hide()];
  await waitFor(() => expect(commands()).toEqual(expected));
  expect(screen.queryByRole('menu', { name: 'Acciones rápidas de Nexo' })).toBeNull();
}

async function closedWidget(withActions = true) {
  available = [withActions ? cadencia : { ...cadencia, actions: null }];
  await widget({ apps: [setting('cadencia', ['draft']), setting('recado')] });
}

it('boots the widget for the quick-actions label and shows registry apps, status and numbered actions', async () => {
  await widget();
  expect(screen.queryByText('Panel principal')).toBeNull();
  expect(tileLabels()).toEqual(['Antena, Conectada', 'Recado, Conectada', 'Pizarra, No responde']);
  expect(screen.getByRole('img', { name: 'Nexo' })).toBeTruthy();
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
  expect(screen.getByText('Conectada')).toBeTruthy();
  const live = actions().getByRole('menuitem', { name: 'Iniciar directo' });
  expect(within(live).getByText('1').tagName).toBe('KBD');
  expect(actions().getByRole('menuitem', { name: 'Pausar alertas' }).getAttribute('aria-keyshortcuts')).toBe('2');
  const open = screen.getByRole('button', { name: 'Abrir Antena' });
  expect(open.textContent).toBe('Abrir Antena · Shift Enter');
  expect(open.getAttribute('aria-keyshortcuts')).toBe('Shift+Enter');
  expect(invocations()).toEqual([['quick_actions_apps']]);
});

it('uses named icon controls with decorative SVG monograms for app tiles at the minimum scale', async () => {
  await widget({ scale: 75 });
  const tile = within(wheel()).getByRole('menuitem', { name: 'Antena, Conectada' });
  expect(tile.tagName).toBe('BUTTON');
  expect(tile.getAttribute('aria-label')).toBe('Antena, Conectada');
  expect(tile.querySelector('svg[aria-hidden="true"] text')?.textContent).toBe('A');
  expect(tile.querySelector('image')).toBeNull();
  expect(tile.parentElement?.hasAttribute('data-selected')).toBe(true);
  press('ArrowRight');
  const next = within(wheel()).getByRole('menuitem', { name: 'Recado, Conectada' });
  expect(next.querySelector('svg[aria-hidden="true"] text')?.textContent).toBe('R');
  expect(next.parentElement?.hasAttribute('data-selected')).toBe(true);
  expect(tile.parentElement?.hasAttribute('data-selected')).toBe(false);
  expect(wheel().getAttribute('aria-activedescendant')).toBe(next.id);
  expect(commands()).toEqual([]);
});

it.each([
  ['catalog', catalogIcon],
  ['local', pngIcon],
  ['local', icoIcon],
  ['private', pngIcon],
  ['private', 'data:image/jpeg;base64,/9j/'],
  ['private', 'data:image/webp;base64,UklGRg=='],
] as const)('uses the %s icon in the decorative tile and selected header (%s)', async (source, iconUrl) => {
  mockImageLoading();
  const app = { ...include(antena), source, iconUrl };
  available = [app];
  await widget();
  const tile = within(wheel()).getByRole('menuitem', { name: 'Antena, Conectada', current: true });
  const icon = tile.querySelector('svg[aria-hidden="true"]');
  expect(icon?.querySelector('image')?.getAttribute('href')).toBe(iconUrl);
  expect(icon?.querySelector('text')).toBeNull();
  await waitFor(() => {
    const headerImage = scene().querySelector('.quick-actions-panel img');
    expect(headerImage?.getAttribute('src')).toBe(iconUrl);
    expect(headerImage?.getAttribute('alt')).toBe('');
  });
  expect(commands()).toEqual([]);
});

it.each(['data:image/svg+xml;base64,PHN2Zy8+', 'data:image/png;base64,not+base64!'])(
  'uses the monogram instead of an invalid local icon (%s)',
  async (iconUrl) => {
    mockImageLoading();
    const invalid = { ...include(antena), source: 'local' as const, iconUrl };
    const valid = { ...include(recado), source: 'local' as const, iconUrl: pngIcon };
    available = [invalid, valid];
    await widget();
    const tile = within(wheel()).getByRole('menuitem', { name: 'Antena, Conectada' });
    expect(tile.querySelector('image')).toBeNull();
    expect(tile.querySelector('svg[aria-hidden="true"] text')?.textContent).toBe('A');
    expect(scene().querySelector('.quick-actions-panel img')).toBeNull();
    const otherTile = within(wheel()).getByRole('menuitem', { name: 'Recado, Conectada' });
    expect(otherTile.querySelector('image')?.getAttribute('href')).toBe(pngIcon);
    expect(commands()).toEqual([]);
  },
);

it('restores the SVG monogram when the tile image fails to load', async () => {
  mockImageLoading(new Set([catalogIcon]));
  const app = { ...include(antena), source: 'catalog' as const, iconUrl: catalogIcon };
  available = [app];
  await widget();
  const tile = within(wheel()).getByRole('menuitem', { name: 'Antena, Conectada', current: true });
  const image = tile.querySelector('image');
  expect(image?.getAttribute('href')).toBe(catalogIcon);
  if (!image) throw new Error('Missing app image');
  fireEvent.error(image);
  expect(tile.querySelector('image')).toBeNull();
  expect(tile.querySelector('svg[aria-hidden="true"] text')?.textContent).toBe('A');
  expect(scene().querySelector('.quick-actions-panel img')).toBeNull();
  expect(commands()).toEqual([]);
});

it('draws the accent beam and both bordered guide circles', async () => {
  await widget();
  expect(document.querySelector('.quick-actions-track')?.getAttribute('aria-hidden')).toBe('true');
  expect(document.querySelector('.quick-actions-beam-tip')).not.toBeNull();
  const beamBase = document.querySelector('.quick-actions-beam-base');
  expect(beamBase?.tagName).toBe('circle');
  expect(beamBase?.getAttribute('r')).toBe('45');
  expect(beamBase?.getAttribute('stroke-width')).toBe('1');
});

it('does not render a glow around the ring', async () => {
  await widget();
  expect(document.querySelector('.quick-actions-halo')).toBeNull();
  expect(wheel()).toBeTruthy();
});

it('enters with separate core and delayed ring groups, ending entry only when the ring arrives', async () => {
  reducedMotion = false;
  await widget();
  const node = scene();
  const core = node.querySelector('.quick-actions-core-content');
  const ring = node.querySelector('.quick-actions-ring');
  expect(node.dataset.motion).toBe('entering');
  expect(core?.contains(screen.getByRole('img', { name: 'Nexo' }))).toBe(true);
  expect(core?.contains(screen.getByRole('button', { name: 'Ajustes del widget' }))).toBe(true);
  expect(core?.querySelector('.quick-actions-beam')).not.toBeNull();
  expect(ring?.contains(wheel())).toBe(true);
  expect(ring?.querySelector('.quick-actions-track')).not.toBeNull();
  if (!core || !ring) throw new Error('Missing an entry animation group.');
  animationEnd(core, 'quick-actions-core-enter');
  animationEnd(node, 'quick-actions-enter');
  expect(node.dataset.motion).toBe('entering');
  animationEnd(ring, 'quick-actions-ring-enter');
  expect(node.dataset.motion).toBe('open');
  expect(commands()).toEqual([]);
});

it('plays an exit after a native close request and acknowledges only when the widget animation ends', async () => {
  reducedMotion = false;
  await widget();
  const node = scene();
  const ring = node.querySelector('.quick-actions-ring');
  if (!ring) throw new Error('Missing the entry animation group.');
  animationEnd(ring, 'quick-actions-ring-enter');
  expect(node.dataset.motion).toBe('open');
  fireEvent.blur(window);
  expect(scene()).toBe(node);
  closing();
  closing();
  expect(node.dataset.motion).toBe('closing');
  expect(commands()).toEqual([]);
  animationEnd(wheel(), 'quick-actions-exit');
  animationEnd(node, 'quick-actions-enter');
  expect(node.dataset.motion).toBe('closing');
  expect(commands()).toEqual([]);
  animationEnd(node, 'quick-actions-exit');
  expect(commands()).toEqual([hide()]);
  expect(screen.queryByRole('img', { name: 'Nexo' })).toBeNull();
});

it('skips both animations with reduced motion and immediately acknowledges the close', async () => {
  await widget();
  expect(scene().dataset.motion).toBe('open');
  closing();
  expect(commands()).toEqual([hide()]);
  expect(screen.queryByRole('img', { name: 'Nexo' })).toBeNull();
});

it('restarts entry on a new opening and ignores an earlier exit and close completion', async () => {
  reducedMotion = false;
  await widget();
  const previous = generation;
  closing();
  const exited = scene();
  expect(exited.dataset.motion).toBe('closing');
  await opened();
  expect(scene()).not.toBe(exited);
  expect(scene().dataset.motion).toBe('entering');
  animationEnd(exited, 'quick-actions-exit');
  closing(previous);
  act(() => sessions.get('quick-actions-closed')?.({ payload: { generation: previous } }));
  expect(scene().dataset.motion).toBe('entering');
  expect(commands()).toEqual([]);
});

it('clears a timed-out close even if the exit animation never completes', async () => {
  reducedMotion = false;
  await widget();
  closing();
  expect(scene().dataset.motion).toBe('closing');
  act(() => sessions.get('quick-actions-closed')?.({ payload: { generation } }));
  expect(screen.queryByRole('img', { name: 'Nexo' })).toBeNull();
  expect(commands()).toEqual([]);
  await opened();
  expect(scene().dataset.motion).toBe('entering');
});

function mockBackdropRects() {
  return vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const scale = Number(this.closest<HTMLElement>('.quick-actions')?.style.getPropertyValue('--qa-scale') || 1);
    if (this.matches('.quick-actions-core')) return new DOMRect(336 * scale, 216 * scale, 88 * scale, 88 * scale);
    if (this.matches('.quick-actions-panel')) {
      const height = this.querySelector('h2')?.textContent === 'Recado' ? 120 : 160;
      this.style.borderTopLeftRadius = '16px';
      return new DOMRect((this.dataset.side === 'left' ? 60 : 500) * scale, ((520 - height) / 2) * scale, 200 * scale, height * scale);
    }
    return new DOMRect(0, 0, 760 * scale, 520 * scale);
  });
}

function backdropModes() {
  return ['.quick-actions-core', '.quick-actions-panel'].map((selector) => scene().querySelector<HTMLElement>(selector)?.dataset.backdrop);
}

it('requests the fixed clip during entry, keeping the fills transparent until the native tint is acknowledged', async () => {
  nativeBackdrop = true;
  reducedMotion = false;
  vi.spyOn(window.screen, 'availWidth', 'get').mockReturnValue(1920);
  vi.stubGlobal('screenX', 8);
  mockBackdropRects();
  let acknowledge: (applied: boolean) => void = () => {};
  pendingBackdrop = new Promise((resolve) => {
    acknowledge = resolve;
  });
  await widget({ opacity: 63, blur: 21 });
  expect(scene().dataset.motion).toBe('entering');
  expect(backdropModes()).toEqual(['pending', 'pending']);
  expect(commands()[0]).toEqual([
    'set_surface_clip',
    {
      clip: { width: 760, height: 520, x: 336, y: 216, contentWidth: 88, contentHeight: 88, panel: { x: 500, y: 180, width: 200, height: 160, radius: 16 } },
      opacity: 63,
      blur: 21,
      generation,
    },
  ]);
  await act(async () => acknowledge(true));
  expect(scene().dataset.motion).toBe('entering');
  expect(backdropModes()).toEqual(['native', 'native']);
  expect(scene().style.getPropertyValue('--qa-opacity')).toBe('63%');
});

it('also tints the empty configuration popup after its rounded clip is acknowledged', async () => {
  nativeBackdrop = true;
  vi.spyOn(window.screen, 'availWidth', 'get').mockReturnValue(1920);
  vi.stubGlobal('screenX', 8);
  mockBackdropRects();
  await widget({ apps: [], opacity: 63 });
  expect(screen.getByRole('button', { name: 'Configurar el widget' })).toBeTruthy();
  expect(commands().at(-1)).toEqual([
    'set_surface_clip',
    {
      clip: { width: 760, height: 520, x: 336, y: 216, contentWidth: 88, contentHeight: 88, panel: { x: 500, y: 180, width: 200, height: 160, radius: 16 } },
      opacity: 63,
      blur: 24,
      generation,
    },
  ]);
  expect(backdropModes()).toEqual(['native', 'native']);
});

it('keeps opaque fills when reduced transparency disables the native clip', async () => {
  nativeBackdrop = true;
  reducedTransparency = true;
  backdropApplied = false;
  await widget({ opacity: 63 });
  expect(commands().at(-1)).toEqual(['set_surface_clip', { clip: null, opacity: 63, blur: 24, generation }]);
  expect(backdropModes()).toEqual(['opaque', 'opaque']);
});

it('clips desktop blur to the circle and rounded panel as selection, side, widget scale and DPI change', async () => {
  nativeBackdrop = true;
  vi.stubGlobal('devicePixelRatio', 1.25);
  vi.spyOn(window.screen, 'availWidth', 'get').mockReturnValue(1920);
  vi.stubGlobal('screenX', 8);
  mockBackdropRects();
  const clips = () => commands().filter(([command]) => command === 'set_surface_clip');
  const request = (width: number, height: number, x: number, y: number, size: number, panel: object) => [
    'set_surface_clip',
    { clip: { width, height, x, y, contentWidth: size, contentHeight: size, panel }, opacity: 63, blur: 17, generation },
  ];
  await widget({ opacity: 63, blur: 17 });
  expect(clips().at(-1)).toEqual(request(950, 650, 420, 270, 110, { x: 625, y: 225, width: 250, height: 200, radius: 20 }));
  expect(backdropModes()).toEqual(['native', 'native']);
  expect(scene().style.getPropertyValue('--qa-opacity')).toBe('63%');

  await act(async () => press('ArrowRight'));
  expect(clips().at(-1)).toEqual(request(950, 650, 420, 270, 110, { x: 625, y: 250, width: 250, height: 150, radius: 20 }));
  expect(screen.getByRole('heading', { name: 'Recado' })).toBeTruthy();

  vi.stubGlobal('screenX', 890);
  await opened({ scale: 75, opacity: 63, blur: 17 });
  expect(clips().at(-1)).toEqual(request(713, 488, 315, 203, 82, { x: 57, y: 169, width: 186, height: 149, radius: 15 }));
  vi.stubGlobal('devicePixelRatio', 1.5);
  await act(async () => fireEvent.resize(window));
  expect(clips().at(-1)).toEqual(request(855, 585, 378, 243, 99, { x: 68, y: 203, width: 224, height: 179, radius: 18 }));
  expect(backdropModes()).toEqual(['native', 'native']);
});

it('paints opaque fallback surfaces without submitting clips on an unsupported platform', async () => {
  await widget({ opacity: 63, blur: 17 });
  expect(native.invoke).toHaveBeenCalledWith('backdrop_available');
  expect(backdropModes()).toEqual(['opaque', 'opaque']);
  expect(commands()).toEqual([]);
});

it('restores opaque fallback surfaces when the native clip can no longer be applied', async () => {
  nativeBackdrop = true;
  mockBackdropRects();
  await widget();
  expect(backdropModes()).toEqual(['native', 'native']);
  backdropApplied = false;
  await act(async () => fireEvent.resize(window));
  expect(backdropModes()).toEqual(['opaque', 'opaque']);
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
});

it('orders included, enabled apps by settings and runs only live actions not disabled in settings', async () => {
  apps = [...apps, { ...antena, app: { ...antena.app, id: 'missing', name: 'No incluida' } }];
  available = [include(antena), include(pizarra), { ...include(recado), actions: [{ id: 'stale', label: 'Menú desactualizado' }] }, cadencia];
  await widget({ apps: [setting('recado', ['note']), setting('antena'), setting('pizarra', [], false), setting('missing')] });
  expect(tileLabels()).toEqual(['Recado, Conectada', 'Antena, Conectada']);
  expect(screen.getByRole('heading', { name: 'Recado' })).toBeTruthy();
  const rows = actions('Recado').getAllByRole('menuitem');
  expect(rows.map((row) => row.getAttribute('aria-label'))).toEqual(['Nueva idea']);
  expect(rows[0].getAttribute('aria-keyshortcuts')).toBe('1');
  press('2');
  expect(commands()).toEqual([]);
  press('1');
  await expectHiddenAfter(activation(recado, 'idea'));
});

it('wraps app and action navigation and runs a number shortcut for the chosen app', async () => {
  await widget();
  press('ArrowLeft');
  expect(screen.getByRole('heading', { name: 'Pizarra' })).toBeTruthy();
  expect(screen.getByText('No responde')).toBeTruthy();
  expect(actions('Pizarra').getByRole('menuitem', { name: 'Iniciar directo' }).getAttribute('aria-disabled')).toBe('true');
  press('1');
  press('ArrowRight');
  press('ArrowRight');
  expect(screen.getByRole('heading', { name: 'Recado' })).toBeTruthy();
  press('ArrowDown');
  expect(actions('Recado').getByRole('menuitem', { name: 'Nota rápida' }).getAttribute('aria-current')).toBe('true');
  press('ArrowUp');
  expect(actions('Recado').getByRole('menuitem', { name: 'Nueva idea' }).getAttribute('aria-current')).toBe('true');
  expect(screen.getByRole('status').textContent).toBe('Nueva idea');
  expect(commands()).toEqual([]);
  press('1');
  await expectHiddenAfter(activation(recado, 'note'));
});

it('runs the highlighted enabled item on Enter, skipping disabled items', async () => {
  apps = [{ ...antena, menu: [{ ...antena.menu[0], enabled: false }, antena.menu[1]] }];
  await widget();
  press('Enter');
  press('1');
  fireEvent.click(actions().getByRole('menuitem', { name: 'Iniciar directo' }));
  expect(commands()).toEqual([]);
  press('ArrowDown');
  press('Enter');
  await expectHiddenAfter(activation(antena, 'alerts'));
});

it('maps 9 to the ninth row and ignores keys outside 1–9', async () => {
  const menu = Array.from({ length: 10 }, (_, index) => ({ id: `action-${index}`, label: `Acción ${index + 1}`, enabled: true }));
  apps = [{ ...antena, menu }];
  await widget();
  press('0');
  expect(commands()).toEqual([]);
  expect(actions().getByRole('menuitem', { name: 'Acción 10' }).hasAttribute('aria-keyshortcuts')).toBe(false);
  press('9');
  await expectHiddenAfter(activation(antena, 'action-8'));
});

it('aims outside the center dead zone and runs a clicked row', async () => {
  apps = [antena, recado];
  await widget();
  const clientX = window.innerWidth / 2;
  const centerY = window.innerHeight / 2;
  fireEvent.pointerMove(wheel(), { clientX, clientY: centerY + 1 });
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
  fireEvent.pointerMove(wheel(), { clientX, clientY: centerY + 100 });
  const note = actions('Recado').getByRole('menuitem', { name: 'Nota rápida' });
  fireEvent.pointerEnter(note);
  expect(note.getAttribute('aria-current')).toBe('true');
  expect(commands()).toEqual([]);
  fireEvent.click(note);
  await expectHiddenAfter(activation(recado, 'note'));
});

it.each(['Escape', 'outside click'])('hides without running a selected item on %s', async (gesture) => {
  await widget();
  press('ArrowDown');
  if (gesture === 'Escape') press('Escape');
  else fireEvent.click(wheel());
  await expectHiddenAfter();
});

it.each(['tile', 'button', 'Enter'])('opens a closed app with %s and shows filtered live actions when it connects', async (gesture) => {
  await closedWidget(false);
  expect(tileLabels()).toEqual(['Cadencia, Cerrada']);
  expect(screen.getByRole('heading', { name: 'Cadencia' })).toBeTruthy();
  expect(screen.getByText('Cerrada')).toBeTruthy();
  expect(screen.getByText('Abre la app para ver sus acciones.')).toBeTruthy();
  expect(screen.queryByRole('menu', { name: 'Acciones de Cadencia' })).toBeNull();
  expect(screen.queryByText('Acción recordada')).toBeNull();
  press('1');
  expect(commands()).toEqual([]);
  if (gesture === 'Enter') press('Enter');
  else if (gesture === 'tile') fireEvent.click(within(wheel()).getByRole('menuitem', { name: 'Cadencia, Cerrada' }));
  else fireEvent.click(screen.getByRole('button', { name: 'Abrir Cadencia' }));
  expect(commands()).toEqual([launchCadencia]);
  expect(screen.getByText('Abriendo Cadencia…')).toBeTruthy();
  expect(screen.getByText('Las acciones aparecen cuando la app se conecta.')).toBeTruthy();
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' }).hasAttribute('aria-valuenow')).toBe(false);
  expect(screen.queryByRole('button', { name: 'Abrir Cadencia' })).toBeNull();
  expect(screen.queryByRole('menu', { name: 'Acciones de Cadencia' })).toBeNull();
  press('Enter');
  expect(commands()).toEqual([launchCadencia]);
  available = [include(recado), { ...cadencia, connected: true, responsive: true }];
  await act(async () => publish?.({ revision: 2, apps: [recado, connectedCadencia] }));
  expect(invocations()).toEqual([['quick_actions_apps'], launchCadencia, ['quick_actions_apps']]);
  expect(tileLabels()).toEqual(['Cadencia, Conectada', 'Recado, Conectada']);
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.queryByText('Las acciones aparecen cuando la app se conecta.')).toBeNull();
  expect(
    actions('Cadencia')
      .getAllByRole('menuitem')
      .map((row) => row.getAttribute('aria-label')),
  ).toEqual(['Ver calendario']);
  press('1');
  await waitFor(() => expect(commands()).toEqual([launchCadencia, activation(connectedCadencia, 'calendar'), closeRequest(), hide()]));
  expect(screen.queryByRole('menu', { name: 'Acciones rápidas de Nexo' })).toBeNull();
});

it('times out at 20 seconds and retry launches the same app again', async () => {
  await closedWidget(false);
  vi.useFakeTimers();
  fireEvent.click(screen.getByRole('button', { name: 'Abrir Cadencia' }));
  act(() => vi.advanceTimersByTime(19_999));
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(commands()).toEqual([launchCadencia]);
  act(() => vi.advanceTimersByTime(1));
  expect(screen.getByRole('alert').textContent).toBe('No se pudo conectar con Cadencia.');
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.queryByRole('menu', { name: 'Acciones de Cadencia' })).toBeNull();
  expect(commands()).toEqual([launchCadencia]);
  fireEvent.click(screen.getByRole('button', { name: 'Reintentar' }));
  expect(commands()).toEqual([launchCadencia, launchCadencia]);
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
  press('Escape');
  expect(commands()).toEqual([launchCadencia, launchCadencia, closeRequest(), hide()]);
  expect(screen.queryByRole('menu', { name: 'Acciones rápidas de Nexo' })).toBeNull();
});

it('reports a launch error without displaying actions or hiding the widget', async () => {
  await closedWidget(false);
  native.invoke.mockRejectedValueOnce('nexo.quickActions.launchFailed');
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: 'Abrir Cadencia' }));
  });
  expect(screen.getByRole('alert').textContent).toBe('No se pudo abrir Cadencia.');
  expect(screen.getByRole('button', { name: 'Abrir Cadencia' })).toBeTruthy();
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.queryByRole('menu', { name: 'Acciones de Cadencia' })).toBeNull();
  expect(commands()).toEqual([launchCadencia]);
});

it.each([
  [true, 'Acción completada.', 'Calendario actualizado'],
  [false, 'No se pudo completar la acción.', 'El calendario está ocupado'],
] as const)('shows a queued action result (%s) without re-sending on connection', async (ok, title, message) => {
  await closedWidget();
  fireEvent.click(actions('Cadencia').getByRole('menuitem', { name: 'Acción recordada' }));
  const request = queuedRequest();
  expect(commands()).toEqual([['run_quick_action', request]]);
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  const connected = { ...connectedCadencia, capabilities: ['menu', 'action_result'] };
  await act(async () => publish?.({ revision: 2, apps: [connected] }));
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  expect(commands()).toEqual([['run_quick_action', request]]);
  actionEvent('quick-actions-delivered', { ...request, expectsResult: true });
  expect(screen.getByRole('progressbar', { name: 'Ejecutando…' })).toBeTruthy();
  expect(screen.queryByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeNull();
  actionEvent('quick-actions-result', { ...request, requestId: 'earlier-request', ok: false, message: 'Resultado anterior' });
  expect(screen.getByRole('progressbar', { name: 'Ejecutando…' })).toBeTruthy();
  expect(screen.queryByText('Resultado anterior')).toBeNull();
  actionEvent('quick-actions-result', { ...request, ok, message });
  expect(screen.getByText(title)).toBeTruthy();
  expect(screen.getByText(message)).toBeTruthy();
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(commands()).toEqual([['run_quick_action', request]]);
});

const withResults: RegistryApp = { ...antena, capabilities: ['menu', 'show', 'action_result'] };
const liveRequest = () => ({ id: 'antena', itemId: 'live', requestId: `${generation}:1` });

it.each([
  ['es', 'Ejecutando…', 'Acción completada.', 'Acciones de Antena'],
  ['en', 'Running…', 'Action completed.', 'Antena actions'],
] as const)('shows %s "running" while an app that reports results works, then its result', async (language, running, done, list) => {
  apps = [withResults];
  await widget({ language });
  press('1');
  expect(await screen.findByRole('progressbar', { name: running })).toBeTruthy();
  expect(screen.getByText(running)).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
  // The list is locked while the app works, and the widget stays open.
  expect(
    within(screen.getByRole('menu', { name: list }))
      .getByRole('menuitem', { name: 'Iniciar directo' })
      .hasAttribute('disabled'),
  ).toBe(true);
  actionEvent('quick-actions-result', { ...liveRequest(), ok: true, message: 'Directo iniciado' });
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(screen.getByText(done)).toBeTruthy();
  expect(screen.getByText('Directo iniciado')).toBeTruthy();
  expect(commands()).toEqual([activation(withResults, 'live')]);
});

it('waits 30 seconds for a result, then closes without reporting an error', async () => {
  apps = [withResults];
  await widget();
  vi.useFakeTimers();
  press('1');
  await act(async () => {});
  expect(screen.getByRole('progressbar', { name: 'Ejecutando…' })).toBeTruthy();
  // The former 10 s window is no longer the limit.
  act(() => vi.advanceTimersByTime(10_000));
  expect(screen.getByRole('progressbar', { name: 'Ejecutando…' })).toBeTruthy();
  act(() => vi.advanceTimersByTime(19_999));
  expect(screen.getByRole('progressbar', { name: 'Ejecutando…' })).toBeTruthy();
  expect(commands()).toEqual([activation(withResults, 'live')]);
  act(() => vi.advanceTimersByTime(1));
  // The action was delivered, so a missing result is not an error: the widget just leaves.
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.queryByText('No se recibió el resultado de la acción.')).toBeNull();
  expect(commands()).toEqual([activation(withResults, 'live'), closeRequest(), hide()]);
  expect(screen.queryByRole('menu', { name: 'Acciones rápidas de Nexo' })).toBeNull();
});

it('keeps a result that arrives just inside the window and never closes afterwards', async () => {
  apps = [withResults];
  await widget();
  vi.useFakeTimers();
  press('1');
  await act(async () => {});
  act(() => vi.advanceTimersByTime(29_999));
  actionEvent('quick-actions-result', { ...liveRequest(), ok: false, message: 'Nada que pausar' });
  expect(screen.getByText('No se pudo completar la acción.')).toBeTruthy();
  expect(screen.getByText('Nada que pausar')).toBeTruthy();
  act(() => vi.advanceTimersByTime(60_000));
  expect(screen.getByText('Nada que pausar')).toBeTruthy();
  expect(commands()).toEqual([activation(withResults, 'live')]);
});

it('does not close a running action twice or on a result that belongs to an earlier opening', async () => {
  apps = [withResults];
  await widget();
  vi.useFakeTimers();
  press('1');
  await act(async () => {});
  const previous = generation;
  await act(async () => {
    await opened();
  });
  act(() => vi.advanceTimersByTime(60_000));
  // The earlier opening's timer was cleared with it: no close request for the new one.
  expect(commands().filter(([command]) => command === 'request_close_quick_actions')).toEqual([]);
  actionEvent('quick-actions-result', { id: 'antena', itemId: 'live', requestId: `${previous}:1`, ok: true });
  expect(screen.queryByText('Acción completada.')).toBeNull();
  expect(screen.getByRole('menu', { name: 'Acciones de Antena' })).toBeTruthy();
});

it('closes right after delivery without a running state for an app that does not report results', async () => {
  await widget();
  press('1');
  await expectHiddenAfter(activation(antena, 'live'));
  expect(screen.queryByRole('progressbar')).toBeNull();
});

it('still gives up on an action that is never delivered after 10 seconds, whatever the result window', async () => {
  apps = [withResults];
  await widget();
  const base = native.invoke.getMockImplementation() as (command: string, args?: unknown) => Promise<unknown>;
  native.invoke.mockImplementation(async (command: string, args?: unknown) => (command === 'run_quick_action' ? null : base(command, args)));
  vi.useFakeTimers();
  press('1');
  await act(async () => {});
  act(() => vi.advanceTimersByTime(9_999));
  expect(screen.queryByRole('alert')).toBeNull();
  act(() => vi.advanceTimersByTime(1));
  expect(screen.getByRole('alert').textContent).toBe('No se pudo enviar la acción. Puede que la app haya cambiado su menú.');
  expect(screen.queryByRole('progressbar')).toBeNull();
  expect(commands()).toEqual([activation(withResults, 'live')]);
});

it('closes a legacy queued action after delivery, not merely after registration', async () => {
  await closedWidget();
  press('1');
  const command = ['run_quick_action', queuedRequest()];
  expect(commands()).toEqual([command]);
  await act(async () => publish?.({ revision: 2, apps: [connectedCadencia] }));
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  expect(commands()).toEqual([command]);
  actionEvent('quick-actions-delivered', { ...queuedRequest(), expectsResult: false });
  await expectHiddenAfter(command);
});

it('retries the same queued action after native expiry, even if the app registered without that item', async () => {
  await closedWidget();
  press('1');
  const first = queuedRequest();
  expect(commands()).toEqual([['run_quick_action', first]]);
  await act(async () => publish?.({ revision: 2, apps: [connectedCadencia] }));
  actionEvent('quick-actions-pending-expired', first);
  expect(screen.getByRole('alert').textContent).toBe('No se pudo conectar con Cadencia.');
  expect(screen.queryByRole('progressbar')).toBeNull();
  await act(async () => publish?.({ revision: 3, apps: [] }));
  fireEvent.click(screen.getByRole('button', { name: 'Reintentar' }));
  expect(commands()).toEqual([
    ['run_quick_action', first],
    ['run_quick_action', queuedRequest(2)],
  ]);
  expect(screen.getByRole('progressbar', { name: 'Abriendo Cadencia…' })).toBeTruthy();
  expect(screen.queryByRole('alert')).toBeNull();
  actionEvent('quick-actions-pending-expired', first);
  expect(screen.queryByRole('alert')).toBeNull();
});

it.each(['live', 'catalog'] as const)('renders %s action metadata without changing row order or numbering', async (source) => {
  const rows = [
    { id: 'one', label: 'Reproducir', enabled: true, icon: 'play', group: 'Control' },
    { id: 'two', label: 'Guardar idea', enabled: true, icon: 'idea', group: 'Notas' },
    { id: 'three', label: 'Detener', enabled: true, icon: 'future', group: 'Control' },
  ];
  apps = source === 'live' ? [{ ...antena, menu: rows }] : [];
  available = source === 'catalog' ? [{ ...cadencia, actions: rows }] : undefined;
  const id = source === 'live' ? 'antena' : 'cadencia';
  await widget({ apps: [setting(id)] });
  const panel = actions(source === 'live' ? 'Antena' : 'Cadencia');
  expect(panel.getAllByRole('heading').map((heading) => heading.textContent)).toEqual(['Control', 'Notas', 'Control']);
  const buttons = panel.getAllByRole('menuitem');
  expect(buttons.map((row) => row.getAttribute('aria-label'))).toEqual(['Reproducir', 'Guardar idea', 'Detener']);
  expect(buttons.map((row) => row.getAttribute('aria-keyshortcuts'))).toEqual(['1', '2', '3']);
  expect(buttons.map((row) => !!row.querySelector('svg[aria-hidden="true"]'))).toEqual([true, true, false]);
  press('ArrowDown');
  press('ArrowDown');
  expect(buttons[1].getAttribute('aria-current')).toBe('true');
  expect(commands()).toEqual([]);
});

it.each(['Configurar el widget', 'Ajustes del widget'])('opens widget settings from %s with no apps enabled', async (button) => {
  await widget({ apps: [] });
  expect(screen.getByRole('heading', { name: 'Widget vacío' })).toBeTruthy();
  expect(screen.getByText('Añade apps para acceder a sus acciones desde el anillo.')).toBeTruthy();
  expect(screen.getByRole('img', { name: 'Nexo' })).toBeTruthy();
  expect(screen.queryAllByRole('menuitem')).toHaveLength(0);
  press('ArrowLeft');
  press('ArrowDown');
  press('1');
  press('Enter', true);
  expect(commands()).toEqual([]);
  await act(async () => {
    fireEvent.click(screen.getByRole('button', { name: button }));
  });
  expect(commands()).toEqual([['open_quick_actions_settings', { generation }], hide()]);
  expect(screen.queryByRole('heading', { name: 'Widget vacío' })).toBeNull();
});

it('sets the widget layout scale at both supported bounds', async () => {
  await widget({ scale: 75 });
  const scale = () => wheel().closest<HTMLElement>('[lang="es"]')?.style.getPropertyValue('--qa-scale');
  expect(scale()).toBe('0.75');
  expect(screen.getByRole('button', { name: 'Ajustes del widget' })).toBeTruthy();
  expect(actions().getByRole('menuitem', { name: 'Pausar alertas' })).toBeTruthy();
  await opened({ scale: 150 });
  expect(scale()).toBe('1.5');
});

it('keeps apps without menu capability openable with Shift+Enter', async () => {
  apps = [{ ...antena, capabilities: ['show'] }];
  await widget();
  expect(screen.getByText('Esta app no ofrece acciones.')).toBeTruthy();
  expect(screen.queryByRole('menuitem', { name: 'Iniciar directo' })).toBeNull();
  press('Enter');
  expect(commands()).toEqual([]);
  press('Enter', true);
  await expectHiddenAfter(['show_connected_app', { id: 'antena', generation: 3 }]);
});

it('does not advertise or send Show without the capability', async () => {
  apps = [{ ...antena, capabilities: ['menu'], menu: [] }];
  await widget();
  expect(screen.getByText('Esta app no ofrece acciones.')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Abrir Antena' })).toBeNull();
  press('Enter', true);
  expect(commands()).toEqual([]);
});

it('runs the highlighted row on hold release, only once', async () => {
  await widget({ mode: 'hold' });
  fireEvent.pointerEnter(actions().getByRole('menuitem', { name: 'Pausar alertas' }));
  release();
  release();
  await expectHiddenAfter(activation(antena, 'alerts'));
});

it.each([false, true])('hides on hold release without a target (hovered then left: %s)', async (hovered) => {
  await widget({ mode: 'hold' });
  if (hovered) {
    const row = actions().getByRole('menuitem', { name: 'Pausar alertas' });
    fireEvent.pointerEnter(row);
    fireEvent.pointerLeave(row);
  }
  release();
  await expectHiddenAfter();
});

it.each(['false', 'rejection'])('announces a failed action instead of hiding (%s)', async (failure) => {
  await widget();
  if (failure === 'false') native.invoke.mockResolvedValueOnce(false);
  else native.invoke.mockRejectedValueOnce('nexo.actionUnavailable');
  press('1');
  expect((await screen.findByRole('alert')).textContent).toBe('No se pudo enviar la acción. Puede que la app haya cambiado su menú.');
  expect(actions().getByRole('menuitem', { name: 'Iniciar directo' })).toBeTruthy();
  expect(commands()).toEqual([activation(antena, 'live')]);
});

it('uses the latest opening language and accent, resets selection and ignores release in press mode', async () => {
  await widget({ mode: 'hold' });
  press('ArrowRight');
  press('ArrowDown');
  await opened({ mode: 'press', accent: '#3B82F6', language: 'en' });
  expect(wheel('Nexo quick actions').closest<HTMLElement>('[lang="en"]')?.style.getPropertyValue('--hub-accent')).toBe('#3b82f6');
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'Iniciar directo' }).hasAttribute('aria-current')).toBe(false);
  press('ArrowDown');
  release();
  expect(commands()).toEqual([]);
});

it('places the panel on the side with more screen work area on each opening', async () => {
  vi.spyOn(window.screen, 'availWidth', 'get').mockReturnValue(1920);
  vi.stubGlobal('screenX', 8);
  await widget();
  const side = () => screen.getByRole('menu', { name: 'Acciones de Antena' }).closest('[data-side]')?.getAttribute('data-side');
  expect(side()).toBe('right');
  vi.stubGlobal('screenX', 890);
  await opened();
  expect(side()).toBe('left');
});

it('does not close a new opening when a previous activation finishes', async () => {
  let finish: (value: null) => void = () => {};
  const pending = new Promise<null>((resolve) => {
    finish = resolve;
  });
  await widget();
  const previous = generation;
  native.invoke.mockReturnValueOnce(pending);
  press('1');
  await opened();
  await act(async () => finish(null));
  actionEvent('quick-actions-delivered', { id: 'antena', itemId: 'live', requestId: `${previous}:1`, expectsResult: false });
  expect(wheel()).toBeTruthy();
  expect(commands()).toEqual([activation(antena, 'live', previous)]);
});

it('clears the highlighted action when its registry revision changes and ignores older snapshots', async () => {
  await widget({ mode: 'hold' });
  press('ArrowDown');
  const updated = { ...antena, menu_revision: 5, menu: [{ id: 'live', label: 'Nuevo directo', enabled: true }] };
  await act(async () => publish?.({ revision: 3, apps: [updated] }));
  await act(async () => publish?.({ revision: 2, apps: [antena] }));
  expect(actions().getByRole('menuitem', { name: 'Nuevo directo' }).hasAttribute('aria-current')).toBe(false);
  expect(actions().queryByRole('menuitem', { name: 'Iniciar directo' })).toBeNull();
  release();
  await expectHiddenAfter();
});

it.each(['main', 'browser'])('preserves the hub App for %s', async (label) => {
  if (label === 'browser') native.isTauri.mockReturnValue(false);
  await boot(label === 'browser' ? 'quick-actions' : label);
  expect(screen.getByRole('main').textContent).toBe('Panel principal');
  expect(native.listen).not.toHaveBeenCalled();
  expect(native.subscribeRegistry).not.toHaveBeenCalled();
  if (label === 'browser') expect(native.getCurrentWindow).not.toHaveBeenCalled();
});
