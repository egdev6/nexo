// @vitest-environment jsdom
import { act, fireEvent, screen, waitFor, within } from '@testing-library/react';
import type { Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { RegistryApp, RegistrySnapshot } from '../shell/registry';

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
const sessions = new Map<string, (event: { payload: unknown }) => void>();
let publish: ((snapshot: RegistrySnapshot) => void) | undefined;
let apps: RegistryApp[];

beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  native.isTauri.mockReturnValue(true);
  native.invoke.mockResolvedValue(null);
  sessions.clear();
  apps = [antena, recado, pizarra];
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

function opened(mode = 'press', accent = '#ff0036', language = 'es') {
  act(() => sessions.get('quick-actions-opened')?.({ payload: { mode, accent, language } }));
}

function release() {
  act(() => sessions.get('quick-actions-release')?.({ payload: {} }));
}

async function widget(mode?: 'press' | 'hold') {
  await boot();
  opened(mode);
}

const wheel = (name = 'Acciones rápidas de Nexo') => screen.getByRole('menu', { name });
const actions = (app = 'Antena') => within(screen.getByRole('menu', { name: `Acciones de ${app}` }));
const press = (key: string, shiftKey = false) => fireEvent.keyDown(window, { key, shiftKey });
function activation(app: RegistryApp, itemId: string) {
  const args = { id: app.app.id, generation: app.generation, menuRevision: app.menu_revision, itemId };
  return ['activate_connected_menu_item', args];
}

async function expectHiddenAfter(command?: unknown[]) {
  const expected = command ? [command, ['hide_quick_actions']] : [['hide_quick_actions']];
  await waitFor(() => expect(native.invoke.mock.calls).toEqual(expected));
  expect(screen.queryByRole('menu', { name: 'Acciones rápidas de Nexo' })).toBeNull();
}

it('boots the widget for the quick-actions label and shows registry apps, status and numbered actions', async () => {
  await widget();
  expect(screen.queryByText('Panel principal')).toBeNull();
  const tiles = within(wheel()).getAllByRole('menuitem');
  expect(tiles.map((tile) => tile.getAttribute('aria-label'))).toEqual(['Antena, Conectada', 'Recado, Conectada', 'Pizarra, No responde']);
  expect(screen.getByRole('img', { name: 'Nexo' })).toBeTruthy();
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
  expect(screen.getByText('Conectada')).toBeTruthy();
  const live = actions().getByRole('menuitem', { name: 'Iniciar directo' });
  expect(within(live).getByText('1').tagName).toBe('KBD');
  expect(actions().getByRole('menuitem', { name: 'Pausar alertas' }).getAttribute('aria-keyshortcuts')).toBe('2');
  const open = screen.getByRole('button', { name: 'Abrir Antena' });
  expect(open.textContent).toBe('Abrir Antena · Shift Enter');
  expect(open.getAttribute('aria-keyshortcuts')).toBe('Shift+Enter');
  expect(native.invoke).not.toHaveBeenCalled();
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
  expect(native.invoke).not.toHaveBeenCalled();
  press('1');
  await expectHiddenAfter(activation(recado, 'note'));
});

it('runs the highlighted enabled item on Enter, skipping disabled items', async () => {
  apps = [{ ...antena, menu: [{ ...antena.menu[0], enabled: false }, antena.menu[1]] }];
  await widget();
  press('Enter');
  press('1');
  fireEvent.click(actions().getByRole('menuitem', { name: 'Iniciar directo' }));
  expect(native.invoke).not.toHaveBeenCalled();
  press('ArrowDown');
  press('Enter');
  await expectHiddenAfter(activation(antena, 'alerts'));
});

it('maps 9 to the ninth row and ignores keys outside 1–9', async () => {
  const menu = Array.from({ length: 10 }, (_, index) => ({ id: `action-${index}`, label: `Acción ${index + 1}`, enabled: true }));
  apps = [{ ...antena, menu }];
  await widget();
  press('0');
  expect(native.invoke).not.toHaveBeenCalled();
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
  expect(native.invoke).not.toHaveBeenCalled();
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

it('shows the empty state when the registry has no apps', async () => {
  apps = [];
  await widget();
  expect(screen.getByRole('heading', { name: 'No hay apps conectadas' })).toBeTruthy();
  expect(screen.getByText('Abre una app de la familia egdev para ver aquí sus acciones.')).toBeTruthy();
  expect(screen.queryAllByRole('menuitem')).toHaveLength(0);
  press('ArrowLeft');
  press('ArrowDown');
  press('1');
  press('Enter', true);
  expect(native.invoke).not.toHaveBeenCalled();
  press('Escape');
  await expectHiddenAfter();
});

it('keeps apps without menu capability openable with Shift+Enter', async () => {
  apps = [{ ...antena, capabilities: ['show'] }];
  await widget();
  expect(screen.getByText('Esta app no ofrece acciones.')).toBeTruthy();
  expect(screen.queryByRole('menuitem', { name: 'Iniciar directo' })).toBeNull();
  press('Enter');
  expect(native.invoke).not.toHaveBeenCalled();
  press('Enter', true);
  await expectHiddenAfter(['show_connected_app', { id: 'antena', generation: 3 }]);
});

it('does not advertise or send Show without the capability', async () => {
  apps = [{ ...antena, capabilities: ['menu'], menu: [] }];
  await widget();
  expect(screen.getByText('Esta app no ofrece acciones.')).toBeTruthy();
  expect(screen.queryByRole('button', { name: 'Abrir Antena' })).toBeNull();
  press('Enter', true);
  expect(native.invoke).not.toHaveBeenCalled();
});

it('runs the highlighted row on hold release, only once', async () => {
  await widget('hold');
  fireEvent.pointerEnter(actions().getByRole('menuitem', { name: 'Pausar alertas' }));
  release();
  release();
  await expectHiddenAfter(activation(antena, 'alerts'));
});

it.each([false, true])('hides on hold release without a target (hovered then left: %s)', async (hovered) => {
  await widget('hold');
  if (hovered) {
    const row = actions().getByRole('menuitem', { name: 'Pausar alertas' });
    fireEvent.pointerEnter(row);
    fireEvent.pointerLeave(row);
  }
  release();
  await expectHiddenAfter();
});

it.each(['false', 'rejection'])('announces a failed action instead of hiding (%s)', async (failure) => {
  if (failure === 'false') native.invoke.mockResolvedValueOnce(false);
  else native.invoke.mockRejectedValueOnce('nexo.actionUnavailable');
  await widget();
  press('1');
  expect((await screen.findByRole('alert')).textContent).toBe('No se pudo enviar la acción. Puede que la app haya cambiado su menú.');
  expect(actions().getByRole('menuitem', { name: 'Iniciar directo' })).toBeTruthy();
  expect(native.invoke.mock.calls).toEqual([activation(antena, 'live')]);
});

it('uses the latest opening language and accent, resets selection and ignores release in press mode', async () => {
  await widget('hold');
  press('ArrowRight');
  press('ArrowDown');
  opened('press', '#3B82F6', 'en');
  expect(wheel('Nexo quick actions').closest<HTMLElement>('[lang="en"]')?.style.getPropertyValue('--hub-accent')).toBe('#3b82f6');
  expect(screen.getByRole('heading', { name: 'Antena' })).toBeTruthy();
  expect(screen.getByRole('menuitem', { name: 'Iniciar directo' }).hasAttribute('aria-current')).toBe(false);
  press('ArrowDown');
  release();
  expect(native.invoke).not.toHaveBeenCalled();
});

it('places the panel on the side with more screen work area on each opening', async () => {
  vi.spyOn(window.screen, 'availWidth', 'get').mockReturnValue(1920);
  vi.stubGlobal('screenX', 8);
  await widget();
  const side = () => screen.getByRole('menu', { name: 'Acciones de Antena' }).closest('[data-side]')?.getAttribute('data-side');
  expect(side()).toBe('right');
  vi.stubGlobal('screenX', 890);
  opened();
  expect(side()).toBe('left');
});

it('does not close a new opening when a previous activation finishes', async () => {
  let finish: (value: null) => void = () => {};
  const pending = new Promise<null>((resolve) => {
    finish = resolve;
  });
  native.invoke.mockReturnValueOnce(pending);
  await widget();
  press('1');
  opened();
  await act(async () => finish(null));
  expect(wheel()).toBeTruthy();
  expect(native.invoke.mock.calls).toEqual([activation(antena, 'live')]);
});

it('clears the highlighted action when its registry revision changes and ignores older snapshots', async () => {
  await widget('hold');
  press('ArrowDown');
  const updated = { ...antena, menu_revision: 5, menu: [{ id: 'live', label: 'Nuevo directo', enabled: true }] };
  act(() => publish?.({ revision: 3, apps: [updated] }));
  act(() => publish?.({ revision: 2, apps: [antena] }));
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
