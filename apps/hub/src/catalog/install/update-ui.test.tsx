// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import App, { FlyoutPanel } from '../../App';
import { parseCatalog, type Catalog } from '../format';
import { availableUpdate } from '../update';
import { defaultSettings } from '../../sample';
import type { HubApp, Language } from '../../model';
import type { InstallProgress, UpdateResult } from './index';

const native = vi.hoisted(() => ({
  update: vi.fn(),
  install: vi.fn(),
  cancel: vi.fn(),
  answerForceClose: vi.fn(),
  listen: vi.fn(),
  invoke: vi.fn(),
  load: vi.fn(),
  receive: undefined as undefined | ((progress: InstallProgress) => void),
  publish: undefined as undefined | ((value: unknown) => void),
  locale: 'es' as Language,
}));
vi.mock('./index', () => ({
  updateApp: native.update,
  installApp: native.install,
  cancelInstall: native.cancel,
  answerForceClose: native.answerForceClose,
  onInstallProgress: native.listen,
}));
vi.mock('../loader', async (original) => ({ ...(await original<typeof import('../loader')>()), loadCatalog: native.load }));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: native.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn().mockResolvedValue(() => {}) }));
vi.mock('../../settings/use-settings', () => ({
  useSettings: () => ({
    settings: { ...defaultSettings, language: native.locale, firstRunComplete: true, showNewsOnOpen: false, sources: [] },
    fileState: 'ready',
    languageDraft: null,
    autostart: {},
    recordVisit: vi.fn(),
    getVisit: () => null,
  }),
}));
vi.mock('../../news/use-flyout', () => ({ useFlyoutVisibility: () => ({ visibility: null, lastShow: null, error: null }) }));
vi.mock('../../shell/registry', () => ({
  subscribeRegistry: vi.fn(async (publish: (value: unknown) => void) => {
    native.publish = publish;
    return () => {};
  }),
  exitHubOnly: vi.fn(),
}));
vi.mock('../../window', () => ({ backdropAvailable: vi.fn().mockResolvedValue(false), hideFlyout: vi.fn() }));
vi.mock('../../local-apps/view', () => ({ LocalAppsView: () => null }));

const key = btoa(`untrusted comment: key\n${btoa('Ed' + '\x00'.repeat(40))}\n`);
const catalog = (version = '2.0.0'): Catalog => ({
  ...parseCatalog({
    schemaVersion: 3,
    apps: [
      {
        id: 'antena',
        name: 'Antena',
        tagline: 'Test',
        description: 'Test',
        tags: [],
        iconUrl: 'https://example.com/icon.png',
        installerUrl: 'https://github.com/egdev6/antena/releases/download/v2/setup.exe',
        latestJsonUrl: 'https://github.com/egdev6/antena/releases/download/v2/latest.json',
        updaterPublicKey: key,
        integrationLevel: 'full',
        releasedAt: '2025-01-01T00:00:00Z',
        featured: false,
        version,
        news: [
          { id: 'newer', title: 'New notes', text: '<b>Plain text</b>', publishedAt: '2025-01-01T10:00:00+01:00', kind: 'update' },
          { id: 'older', title: 'Old notes', text: 'Old', publishedAt: '2025-01-01T08:30:00Z', kind: 'update' },
        ],
      },
    ],
  }),
  schemaVersion: 4,
});
const unkeyedCatalog = (schemaVersion: 1 | 2 | 3 | 4 | 5 = 4, version = '2.0.0'): Catalog => {
  const result = catalog(version);
  delete result.apps[0].updaterPublicKey;
  return { ...result, schemaVersion };
};
const installed = (version: string | undefined = '1.0.0'): Exclude<HubApp, { source: 'private' }> => ({
  id: 'antena',
  name: 'Antena',
  description: 'Test',
  installed: true,
  running: false,
  source: 'official',
  statusKnown: true,
  installationState: 'installed',
  integration: 'complete',
  version,
  canOpen: true,
});
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
};
const button = () => screen.queryByRole('button', { name: /Actualizar a v|Update to v/ });
const expand = (name = 'Antena') => {
  const card = screen.getByText(name).closest('.app-card') as HTMLElement;
  const trigger = Array.from(card.querySelectorAll('button')).find((item) => item.hasAttribute('aria-expanded'))!;
  if (trigger.getAttribute('aria-expanded') === 'false') fireEvent.click(trigger);
};
const show = async (
  app = installed(),
  state: { status: 'ready' | 'offline' | 'loading'; catalog: Catalog; stale?: boolean } = { status: 'ready', catalog: catalog() },
) => {
  const refresh = vi.fn();
  const view = render(<FlyoutPanel apps={[app]} news={[]} catalogState={state} onAppsRefresh={refresh} />);
  await act(async () => {});
  expand(app.name);
  return { ...view, refresh };
};

function emitProgress(phase: InstallProgress['phase']) {
  const receive = native.receive;
  if (!receive) throw new Error('Install progress listener was not registered');
  act(() => receive({ id: 'antena', phase }));
}

async function startClosingUpdate() {
  const run = deferred<UpdateResult>();
  native.update.mockReturnValueOnce(run.promise);
  const view = await show();
  fireEvent.click(screen.getByRole('button', { name: /Actualizar a v|Update to v/ }));
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
  emitProgress('closing');
  return { ...view, run };
}

const appStillRunning = 'La app sigue abierta o no se pudo confirmar su cierre. Ciérrala y reintenta.';

beforeEach(() => {
  native.locale = 'es';
  native.receive = undefined;
  native.publish = undefined;
  native.update.mockReset();
  native.install.mockReset();
  native.cancel.mockReset();
  native.answerForceClose.mockReset();
  native.answerForceClose.mockResolvedValue({ status: 'answered' });
  native.listen.mockReset();
  native.invoke.mockReset();
  native.load.mockReset();
  native.invoke.mockResolvedValue(null);
  native.load.mockResolvedValue({ status: 'ready', catalog: catalog() });
  native.cancel.mockResolvedValue('cancelled');
  native.listen.mockImplementation(async (receive: (progress: InstallProgress) => void) => {
    native.receive = receive;
    return () => {};
  });
});
afterEach(cleanup);

it('shows the strictly newer v4 catalog version and latest news as plain text, reevaluating detection and catalog changes', async () => {
  const { rerender, refresh } = await show();
  expect(button()?.textContent).toBe('Actualizar a v2.0.0');
  expect(screen.getByText('New notes')).toBeTruthy();
  expect(screen.getByText('<b>Plain text</b>').querySelector('b')).toBeNull();
  expect(screen.queryByText('Old notes')).toBeNull();
  rerender(<FlyoutPanel apps={[installed('2.0.0')]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(button()).toBeNull();
  rerender(<FlyoutPanel apps={[installed('2.0.0')]} news={[]} catalogState={{ status: 'ready', catalog: catalog('3.0.0') }} onAppsRefresh={refresh} />);
  expect(button()?.textContent).toBe('Actualizar a v3.0.0');
  expect(native.update).not.toHaveBeenCalled();
});

it('implements strict SemVer precedence including prerelease, metadata, numeric bounds and invalid installed versions', async () => {
  const { rerender, refresh } = await show();
  const cases: [string, string, boolean][] = [
    ['1.0.0-alpha', '1.0.0-alpha.1', true],
    ['1.0.0-alpha.1', '1.0.0-alpha.beta', true],
    ['1.0.0-alpha.beta', '1.0.0-beta', true],
    ['1.0.0-beta.2', '1.0.0-beta.11', true],
    ['1.0.0-rc.1', '1.0.0', true],
    ['1.0.0', '1.0.0-rc.1', false],
    ['1.0.0+one', '1.0.0+two', false],
    ['2.0.0', '1.99.99', false],
    ['1.0.0-999999999999999999999', '1.0.0-1000000000000000000000', true],
    ['18446744073709551615.0.0', '18446744073709551615.0.1', true],
    ['18446744073709551616.0.0', '2.0.0', false],
    ['1.0', '2.0.0', false],
    ['v1.0.0', '2.0.0', false],
    ['01.0.0', '2.0.0', false],
    ['1.0.0-01', '2.0.0', false],
    ['1.0.0\n', '2.0.0', false],
  ];
  for (const [current, target, expected] of cases) {
    rerender(<FlyoutPanel apps={[installed(current)]} news={[]} catalogState={{ status: 'ready', catalog: catalog(target) }} onAppsRefresh={refresh} />);
    expect(!!button(), `${current} -> ${target}`).toBe(expected);
  }
  expect(native.update).not.toHaveBeenCalled();
});

it('requires a known official installation and labels stale availability without allowing an update', async () => {
  const { rerender, refresh } = await show();
  const check = (app: HubApp, state: { status: 'ready' | 'offline' | 'loading'; catalog: Catalog; stale?: boolean }) =>
    rerender(<FlyoutPanel apps={[app]} news={[]} catalogState={state} onAppsRefresh={refresh} />);
  check({ ...installed(), statusKnown: false, installationState: 'unknown' }, { status: 'ready', catalog: catalog() });
  expect(button()).toBeNull();
  check({ ...installed(), source: 'local' }, { status: 'ready', catalog: catalog() });
  expect(button()).toBeNull();
  check({ ...installed(), version: undefined }, { status: 'ready', catalog: catalog() });
  expect(button()).toBeNull();
  check(installed(), { status: 'offline', catalog: catalog(), stale: true });
  expect((button() as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText('Catálogo desactualizado; actualízalo antes de actualizar la app.')).toBeTruthy();
  fireEvent.click(button()!);
  expect(native.update).not.toHaveBeenCalled();
  native.locale = 'en';
  check(installed(), { status: 'offline', catalog: catalog(), stale: true });
  expect(button()?.textContent).toBe('Update to v2.0.0');
  expect(screen.getByText('Outdated catalog; refresh it before updating the app.')).toBeTruthy();
});

it('distinguishes a verifiable update from newer unkeyed or legacy entries', () => {
  expect(availableUpdate(installed(), catalog())).toMatchObject({ status: 'available', version: '2.0.0' });
  for (const version of [1, 2, 3, 4] as const) {
    expect(availableUpdate(installed(), unkeyedCatalog(version))).toMatchObject({ status: 'unverifiable', version: '2.0.0' });
  }
  expect(availableUpdate(installed(), { ...catalog(), schemaVersion: 2 })).toMatchObject({ status: 'unverifiable', version: '2.0.0' });
});

it('offers a verifiable update from a v5 projection and keeps its unkeyed entries unverifiable', () => {
  expect(availableUpdate(installed(), { ...catalog(), schemaVersion: 5 })).toMatchObject({ status: 'available', version: '2.0.0' });
  expect(availableUpdate(installed(), unkeyedCatalog(5))).toMatchObject({ status: 'unverifiable', version: '2.0.0' });
  expect(availableUpdate(installed('2.0.0'), { ...catalog(), schemaVersion: 5 })).toBeUndefined();
});

it.each([1, 2, 3, 4, 5] as const)('explains an unkeyed v%i version without offering an update in both languages', async (schemaVersion) => {
  const fixture = unkeyedCatalog(schemaVersion);
  const { rerender, refresh } = await show(installed(), { status: 'ready', catalog: fixture });
  expect(button()).toBeNull();
  expect(screen.getByText('Esta versión no se puede actualizar desde Nexo: falta la clave de verificación en el catálogo.')).toBeTruthy();
  expect(screen.getByText('New notes')).toBeTruthy();
  expect(screen.getByText('1.0.0')).toBeTruthy();
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: fixture }} onAppsRefresh={refresh} />);
  expect(button()).toBeNull();
  expect(screen.getByText('This version cannot be updated from Nexo: the verification key is missing from the catalog.')).toBeTruthy();
  expect(native.update).not.toHaveBeenCalled();
  expect(native.install).not.toHaveBeenCalled();
  expect(refresh).not.toHaveBeenCalled();
});

it('labels stale unkeyed updates and explains the missing key in both languages', async () => {
  const fixture = unkeyedCatalog();
  const { rerender, refresh } = await show(installed(), { status: 'offline', catalog: fixture, stale: true });
  expect(button()).toBeNull();
  expect(
    screen.getByText(
      'Catálogo desactualizado; actualízalo antes de actualizar la app. Esta versión no se puede actualizar desde Nexo: falta la clave de verificación en el catálogo.',
    ),
  ).toBeTruthy();
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'offline', catalog: fixture, stale: true }} onAppsRefresh={refresh} />);
  expect(button()).toBeNull();
  expect(
    screen.getByText(
      'Outdated catalog; refresh it before updating the app. This version cannot be updated from Nexo: the verification key is missing from the catalog.',
    ),
  ).toBeTruthy();
  expect(native.update).not.toHaveBeenCalled();
  expect(refresh).not.toHaveBeenCalled();
});

it('does not show unkeyed updates for equal or older catalog versions', async () => {
  const { rerender, refresh } = await show();
  for (const schemaVersion of [1, 2, 3, 4] as const)
    for (const version of ['2.0.0', '2.1.0']) {
      const fixture = unkeyedCatalog(schemaVersion);
      expect(availableUpdate(installed(version), fixture)).toBeUndefined();
      rerender(<FlyoutPanel apps={[installed(version)]} news={[]} catalogState={{ status: 'ready', catalog: fixture }} onAppsRefresh={refresh} />);
      expect(button()).toBeNull();
      expect(screen.queryByText(/Esta versión no se puede actualizar/)).toBeNull();
      expect(screen.queryByText('New notes')).toBeNull();
    }
  expect(native.update).not.toHaveBeenCalled();
  expect(refresh).not.toHaveBeenCalled();
});

it('keeps an earlier update error while hiding a now-unkeyed action', async () => {
  native.update.mockResolvedValueOnce({ status: 'feedFailed' });
  const { rerender, refresh } = await show();
  expect((button() as HTMLButtonElement).disabled).toBe(false);
  fireEvent.click(button()!);
  expect(await screen.findByRole('alert')).toBeTruthy();
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: unkeyedCatalog() }} onAppsRefresh={refresh} />);
  expect(button()).toBeNull();
  expect(screen.getByText('Esta versión no se puede actualizar desde Nexo: falta la clave de verificación en el catálogo.')).toBeTruthy();
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
  expect(refresh).not.toHaveBeenCalled();
});

it('explains unkeyed updates without an action on connected official rows', async () => {
  const { refresh } = await show(installed(), { status: 'ready', catalog: unkeyedCatalog(2) });
  act(() =>
    native.publish!({
      revision: 1,
      apps: [
        {
          app: { id: 'antena', name: 'Antena', version: '99.0.0' },
          capabilities: ['show', 'quit'],
          unified: true,
          responsive: true,
          generation: 1,
          menu_revision: 0,
          menu: [],
        },
      ],
    }),
  );
  expand();
  expect(button()).toBeNull();
  expect(screen.getByText('Esta versión no se puede actualizar desde Nexo: falta la clave de verificación en el catálogo.')).toBeTruthy();
  expect(native.update).not.toHaveBeenCalled();
  expect(refresh).not.toHaveBeenCalled();
});

it('requires a working progress subscription before starting an update', async () => {
  native.listen.mockRejectedValueOnce(new Error('private diagnostic'));
  await show();
  expect((button() as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText('No se puede seguir el progreso de actualización. Reintenta la conexión.')).toBeTruthy();
  fireEvent.click(screen.getByRole('button', { name: 'Reintentar' }));
  await waitFor(() => expect((button() as HTMLButtonElement).disabled).toBe(false));
  expect(native.update).not.toHaveBeenCalled();
});

it('tracks update progress, fences open, supports cancellation before launch and refreshes on confirmed success', async () => {
  const run = deferred<{ status: 'updated'; version: string }>();
  native.update.mockReturnValueOnce(run.promise);
  native.cancel.mockResolvedValueOnce('tooLate');
  const { rerender, refresh } = await show();
  const start = button()!;
  fireEvent.click(start);
  fireEvent.click(start);
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
  expect(screen.getByText('Consultando catálogo…')).toBeTruthy();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect((screen.getByRole('button', { name: 'Abrir Antena' }) as HTMLButtonElement).disabled).toBe(true);
  emitProgress('awaitingApproval');
  expect(screen.getByText('Esperando confirmación…')).toBeTruthy();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  act(() => native.receive!({ id: 'antena', phase: 'downloading', received: 50, total: 100 }));
  expect(screen.getByRole('progressbar', { name: 'Descarga de Antena' }).getAttribute('aria-valuenow')).toBe('50');
  expect(screen.queryByRole('alertdialog')).toBeNull();
  act(() => native.receive!({ id: 'antena', phase: 'verifying' }));
  expect(screen.getByText('Verificando…')).toBeTruthy();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  act(() => native.receive!({ id: 'antena', phase: 'closing' }));
  expect(screen.getByText('Cerrando app…')).toBeTruthy();
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByText('Closing app…')).toBeTruthy();
  native.locale = 'es';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  fireEvent.click(screen.getByRole('button', { name: 'Cancelar Antena' }));
  await waitFor(() => expect(native.cancel).toHaveBeenCalledExactlyOnceWith('antena'));
  act(() => native.receive!({ id: 'antena', phase: 'installing' }));
  expect(screen.queryByRole('button', { name: 'Cancelar Antena' })).toBeNull();
  act(() => native.receive!({ id: 'antena', phase: 'detecting' }));
  expect(screen.getByText('Comprobando instalación…')).toBeTruthy();
  await act(async () => run.resolve({ status: 'updated', version: '2.0.0' }));
  expect(refresh).toHaveBeenCalledOnce();
  rerender(<FlyoutPanel apps={[installed('2.0.0')]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByText('2.0.0')).toBeTruthy();
  expect(screen.getByText('Actualizada a v2.0.0.')).toBeTruthy();
  expect(button()).toBeNull();
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed('2.0.0')]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByText('Updated to v2.0.0.')).toBeTruthy();
});

it('shows one Spanish force-close dialog and resumes the same update after confirmation', async () => {
  const answer = deferred<{ status: 'answered' }>();
  native.answerForceClose.mockReturnValueOnce(answer.promise);
  const { run, refresh, rerender } = await startClosingUpdate();
  expect(screen.queryByRole('alertdialog')).toBeNull();

  emitProgress('awaitingForceClose');
  const dialog = screen.getByRole('alertdialog', {
    name: 'Antena sigue abierta',
    description: 'No se pudo cerrar sola. ¿Forzar el cierre e instalar la actualización? Se perderán los cambios sin guardar.',
  });
  expect(screen.getAllByRole('alertdialog')).toHaveLength(1);
  expect(screen.getByText('Esperando confirmación para forzar el cierre…')).toBeTruthy();
  expect(within(dialog).getByRole('button', { name: 'Cancelar' })).toBeTruthy();
  fireEvent.click(within(dialog).getByRole('button', { name: 'Forzar cierre e instalar' }));

  expect(native.answerForceClose).toHaveBeenCalledExactlyOnceWith('antena', true);
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(screen.getByText('Cerrando app…')).toBeTruthy();
  expect(refresh).not.toHaveBeenCalled();
  emitProgress('awaitingForceClose');
  expect(screen.queryByRole('alertdialog')).toBeNull();
  emitProgress('closing');
  expect(screen.getByText('Cerrando app…')).toBeTruthy();
  emitProgress('installing');
  expect(screen.getByText('Instalando…')).toBeTruthy();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(screen.queryByRole('button', { name: 'Cancelar Antena' })).toBeNull();
  emitProgress('detecting');
  expect(screen.getByText('Comprobando instalación…')).toBeTruthy();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  await act(async () => run.resolve({ status: 'updated', version: '2.0.0' }));

  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
  expect(native.cancel).not.toHaveBeenCalled();
  expect(refresh).toHaveBeenCalledOnce();
  rerender(<FlyoutPanel apps={[installed('2.0.0')]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByText('2.0.0')).toBeTruthy();
  expect(screen.getByText('Actualizada a v2.0.0.')).toBeTruthy();
  expect(button()).toBeNull();
  await act(async () => answer.resolve({ status: 'answered' }));
});

it.each(['Cancel', 'Escape'] as const)('declines force close with %s without closing the flyout', async (method) => {
  const { run, refresh } = await startClosingUpdate();
  emitProgress('awaitingForceClose');
  const dialog = screen.getByRole('alertdialog');
  if (method === 'Cancel') fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  else fireEvent.keyDown(dialog, { key: 'Escape', code: 'Escape' });

  expect(native.answerForceClose).toHaveBeenCalledExactlyOnceWith('antena', false);
  expect(native.invoke).not.toHaveBeenCalledWith('hide_flyout');
  expect(native.cancel).not.toHaveBeenCalled();
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
  await act(async () => run.resolve({ status: 'appStillRunning' }));
  expect(screen.getByRole('alert').textContent).toBe(appStillRunning);
  expect(button()?.textContent).toBe('Actualizar a v2.0.0');
  expect(refresh).not.toHaveBeenCalled();
});

it('localizes the force-close decision and waiting status in English', async () => {
  const { run, refresh, rerender } = await startClosingUpdate();
  emitProgress('awaitingForceClose');
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);

  const dialog = screen.getByRole('alertdialog', {
    name: 'Antena is still running',
    description: 'It could not close on its own. Force it to close and install the update? Unsaved changes will be lost.',
  });
  expect(within(dialog).getByRole('button', { name: 'Force close and install' })).toBeTruthy();
  expect(within(dialog).getByRole('button', { name: 'Cancel' })).toBeTruthy();
  expect(screen.getByText('Waiting to confirm force close…')).toBeTruthy();
  expect(native.answerForceClose).not.toHaveBeenCalled();
  await act(async () => run.resolve({ status: 'cancelled' }));
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(native.answerForceClose).not.toHaveBeenCalled();
});

it.each(['notWaiting', 'rejected'] as const)('still uses the native update outcome when the answer is %s', async (result) => {
  if (result === 'notWaiting') native.answerForceClose.mockResolvedValueOnce({ status: result });
  else native.answerForceClose.mockRejectedValueOnce(new Error('answer was not delivered'));

  const { run, refresh } = await startClosingUpdate();
  emitProgress('awaitingForceClose');
  const dialog = screen.getByRole('alertdialog');
  await act(async () => {
    fireEvent.click(within(dialog).getByRole('button', { name: 'Forzar cierre e instalar' }));
  });
  expect(native.answerForceClose).toHaveBeenCalledExactlyOnceWith('antena', true);
  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.getByText('Cerrando app…')).toBeTruthy();
  await act(async () => run.resolve({ status: 'appStillRunning' }));

  expect(screen.getByRole('alert').textContent).toBe(appStillRunning);
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
  expect(refresh).not.toHaveBeenCalled();
});

it('cancels the waiting update when the force-close answer cannot be delivered', async () => {
  native.answerForceClose.mockRejectedValueOnce(new Error('answer was not delivered'));
  await startClosingUpdate();
  emitProgress('awaitingForceClose');
  await act(async () => {
    fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Forzar cierre e instalar' }));
  });
  await waitFor(() => expect(native.cancel).toHaveBeenCalledExactlyOnceWith('antena'));
});

it('keeps a delivered force-close answer without cancelling the update', async () => {
  await startClosingUpdate();
  emitProgress('awaitingForceClose');
  await act(async () => {
    fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Forzar cierre e instalar' }));
  });
  expect(native.answerForceClose).toHaveBeenCalledExactlyOnceWith('antena', true);
  expect(native.cancel).not.toHaveBeenCalled();
});

it('honors an operation cancellation racing the transition to force-close confirmation', async () => {
  const { run, refresh } = await startClosingUpdate();
  const cancel = screen.getByRole('button', { name: 'Cancelar Antena' });

  act(() => {
    emitProgress('awaitingForceClose');
    fireEvent.click(cancel);
  });
  expect(screen.getByRole('alertdialog')).toBeTruthy();
  expect(native.cancel).toHaveBeenCalledExactlyOnceWith('antena');
  await act(async () => run.resolve({ status: 'cancelled' }));

  expect(screen.queryByRole('alertdialog')).toBeNull();
  expect(screen.queryByRole('alert')).toBeNull();
  expect(native.answerForceClose).not.toHaveBeenCalled();
  expect(button()?.textContent).toBe('Actualizar a v2.0.0');
  expect(refresh).not.toHaveBeenCalled();
});

it('keeps tracking during an unknown detection and returns to idle after cancellation', async () => {
  const run = deferred<{ status: 'cancelled' }>();
  native.update.mockReturnValueOnce(run.promise);
  const { rerender, refresh } = await show();
  fireEvent.click(button()!);
  rerender(
    <FlyoutPanel
      apps={[{ ...installed(), statusKnown: false, installationState: 'unknown' }]}
      news={[]}
      catalogState={{ status: 'ready', catalog: catalog() }}
      onAppsRefresh={refresh}
    />,
  );
  act(() => native.receive!({ id: 'antena', phase: 'downloading', received: 7 }));
  expect(screen.queryByRole('button', { name: 'Abrir Antena' })).toBeNull();
  expect(screen.getByRole('progressbar').hasAttribute('aria-valuenow')).toBe(false);
  fireEvent.click(screen.getByRole('button', { name: 'Cancelar Antena' }));
  await waitFor(() => expect(native.cancel).toHaveBeenCalledExactlyOnceWith('antena'));
  await act(async () => run.resolve({ status: 'cancelled' }));
  expect(screen.queryByRole('alert')).toBeNull();
  expect(screen.queryByText('Descargando…')).toBeNull();
  expect(refresh).not.toHaveBeenCalled();
});

it('keeps a late cleanup warning alongside an update timeout', async () => {
  const run = deferred<{ status: 'timeout' }>();
  native.update.mockReturnValueOnce(run.promise);
  await show();
  fireEvent.click(button()!);
  act(() => native.receive!({ id: 'antena', phase: 'installing' }));
  await act(async () => run.resolve({ status: 'timeout' }));
  act(() => native.receive!({ id: 'antena', phase: 'installing', cleanupFailed: true }));
  expect(screen.getAllByRole('alert').map((item) => item.textContent)).toEqual([
    'El instalador tardó demasiado y puede seguir ejecutándose. Comprueba su estado antes de reintentar.',
    'No se pudieron limpiar los archivos temporales de instalación.',
  ]);
});

it('explains manual close failures in both languages and retries the update by id', async () => {
  native.update.mockResolvedValueOnce({ status: 'appStillRunning' }).mockResolvedValueOnce({ status: 'cancelled' });
  const { rerender, refresh } = await show();
  fireEvent.click(button()!);
  expect((await screen.findByRole('alert')).textContent).toBe(appStillRunning);
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByRole('alert').textContent).toBe('The app is still running or its exit could not be confirmed. Close it and retry.');
  fireEvent.click(screen.getByRole('button', { name: 'Update to v2.0.0' }));
  await waitFor(() => expect(native.update).toHaveBeenCalledTimes(2));
  expect(native.update).toHaveBeenLastCalledWith('antena');
  expect(screen.queryByRole('alert')).toBeNull();
});

it.each([
  ['upToDate', '3.0.0', 'La app ya está actualizada: v3.0.0.', 'The app is already up to date: v3.0.0.'],
  [
    'versionMismatch',
    '1.5.0',
    'No se pudo confirmar la versión esperada. Versión detectada: v1.5.0.',
    'Could not confirm the expected version. Detected version: v1.5.0.',
  ],
  [
    'notDetected',
    undefined,
    'No se pudo confirmar la instalación. Actualiza las apps antes de reintentar.',
    'Could not confirm installation. Refresh apps before retrying.',
  ],
  [
    'detectionUnknown',
    undefined,
    'No se pudo comprobar la instalación. Actualiza las apps antes de reintentar.',
    'Could not check installation. Refresh apps before retrying.',
  ],
  [
    'signatureInvalid',
    undefined,
    'No se pudo verificar la firma del instalador. No se ha ejecutado.',
    'The installer signature could not be verified. It was not run.',
  ],
] as const)('reports %s accurately rather than claiming an update', async (status, version, message, english) => {
  native.update.mockResolvedValueOnce(version ? { status, version } : { status });
  const { refresh, rerender } = await show();
  fireEvent.click(button()!);
  expect(await screen.findByText(message)).toBeTruthy();
  expect(screen.queryByText(/Actualizada a/)).toBeNull();
  expect(refresh).toHaveBeenCalledTimes(status === 'signatureInvalid' ? 0 : 1);
  native.locale = 'en';
  rerender(<FlyoutPanel apps={[installed()]} news={[]} catalogState={{ status: 'ready', catalog: catalog() }} onAppsRefresh={refresh} />);
  expect(screen.getByText(english)).toBeTruthy();
  expect(screen.queryByText(/Updated to/)).toBeNull();
});

it('shows and tracks updates on connected official rows using installed, not reported, versions', async () => {
  const run = deferred<{ status: 'cancelled' }>();
  native.update.mockReturnValueOnce(run.promise);
  await show();
  act(() =>
    native.publish!({
      revision: 1,
      apps: [
        {
          app: { id: 'antena', name: 'Antena', version: '99.0.0' },
          capabilities: ['show', 'quit'],
          unified: true,
          responsive: true,
          generation: 1,
          menu_revision: 0,
          menu: [],
        },
      ],
    }),
  );
  expand();
  expect(screen.getByText('Versión comunicada: 99.0.0 · Bandeja unificada')).toBeTruthy();
  expect(button()?.textContent).toBe('Actualizar a v2.0.0');
  fireEvent.click(button()!);
  expect((screen.getByRole('button', { name: 'Abrir Antena' }) as HTMLButtonElement).disabled).toBe(true);
  act(() => native.receive!({ id: 'antena', phase: 'closing' }));
  expect(screen.getByText('Cerrando app…')).toBeTruthy();
  await act(async () => run.resolve({ status: 'cancelled' }));
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
});

it('keeps an unconfirmed update visible when the refreshed scan finds no installation', async () => {
  let scans = 0;
  native.invoke.mockImplementation(async (command: string) =>
    command === 'installed_apps'
      ? [{ id: 'antena', state: ++scans === 1 ? 'installed' : 'notInstalled', version: scans === 1 ? '1.0.0' : null, reason: '', canOpen: true }]
      : null,
  );
  native.update.mockResolvedValueOnce({ status: 'notDetected' });
  render(<App news={[]} />);
  await waitFor(() => expect(button()).toBeTruthy());
  fireEvent.click(button()!);
  await waitFor(() => expect(scans).toBe(2));
  expect(await screen.findByText('No hay aplicaciones instaladas.')).toBeTruthy();
  expect(screen.getByRole('alert').textContent).toBe('No se pudo confirmar la instalación. Actualiza las apps antes de reintentar.');
  expect(button()).toBeNull();
});

it('uses the real detection refresh after an update, rather than the catalog or IPC version', async () => {
  let scans = 0;
  native.invoke.mockImplementation(async (command: string) =>
    command === 'installed_apps' ? [{ id: 'antena', state: 'installed', version: ++scans === 1 ? '1.0.0' : '2.0.0', reason: '', canOpen: true }] : null,
  );
  native.update.mockResolvedValueOnce({ status: 'updated', version: '2.0.0' });
  render(<App news={[]} />);
  await waitFor(() => expect(button()).toBeTruthy());
  fireEvent.click(button()!);
  await waitFor(() => expect(scans).toBe(2));
  expand();
  expect(await screen.findByText('2.0.0')).toBeTruthy();
  expect(native.update).toHaveBeenCalledExactlyOnceWith('antena');
});
