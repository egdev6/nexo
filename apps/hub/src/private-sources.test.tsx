// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from './App';
import { defaultSettings } from './sample';
import { mockImageLoading } from './test-helpers/image-loading';
import fixture from '../../../crates/nexo-catalog/fixtures/v5.json';

const bridge = vi.hoisted(() => ({
  invoke: vi.fn(),
  fetch: vi.fn(),
  events: new Map<string, (event: { payload: unknown }) => void>(),
}));
vi.mock('@tauri-apps/api/core', () => ({ isTauri: () => true, invoke: bridge.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    bridge.events.set(name, handler);
    return () => {
      if (bridge.events.get(name) === handler) bridge.events.delete(name);
    };
  }),
}));
vi.mock('./shell/registry', () => ({ subscribeRegistry: vi.fn().mockResolvedValue(() => {}), exitHubOnly: vi.fn() }));
vi.mock('./window', () => ({ backdropAvailable: vi.fn().mockResolvedValue(false), hideFlyout: vi.fn().mockResolvedValue(undefined) }));

const now = '2026-05-31T12:00:00Z';
const generatedAt = '2026-05-31T11:00:00Z';
const keyId = 'A49E3C1F77D2E6D7';
const newId = '46FAA4FBB5054100';
const oldKey = `untrusted comment: this isn't the key id\n${btoa(`Ed\xd7\xe6\xd2\x77\x1f\x3c\x9e\xa4${'a'.repeat(32)}`)}`;
const newKey = fixture.apps[0].platforms['windows-x86_64'].updaterPublicKey!;
const location = { type: 'url', value: 'https://studio.example/catalog.json' };
const png = 'data:image/png;base64,iVBORw0KGgo=';
const webp = 'data:image/webp;base64,UklGRg==';
const verified = { kind: 'verified' };
const keyChanged = { kind: 'keyChanged', foundKeyId: newId };
const privateApp = {
  id: 'notes',
  name: 'Notas de estudio',
  tagline: 'Notas privadas',
  description: 'Una app privada',
  tags: [],
  integrationLevel: 'full',
  version: '2.0.0',
  releasedAt: generatedAt,
  featured: false,
  news: [{ id: 'release', title: 'Novedad de Notas', text: 'Nuevas notas', publishedAt: generatedAt, kind: 'new' }],
  actions: [{ id: 'new', label: 'Nueva nota' }],
  hasIcon: true,
  hasArt: true,
};
const summary = { id: 'notes', name: privateApp.name, version: '2.0.0', actions: 1, ignored: null };
const duplicate = { id: 'example-app', name: 'Una app duplicada', version: '3.0.0', actions: 0, ignored: { kind: 'official' } };
const warnings = [{ kind: 'duplicateId', appId: duplicate.id, winner: duplicate.ignored }];
const preview = {
  status: 'preview',
  token: 'preview-token',
  location,
  keyId,
  publicKey: btoa(oldKey),
  previousKeyId: null,
  sourceId: null,
  label: null,
  generatedAt,
  apps: [summary, duplicate],
  warnings,
};
const row = {
  id: 'private-1',
  label: 'Estudio',
  location,
  keyId,
  publicKey: preview.publicKey,
  addedAt: generatedAt,
  checkedAt: generatedAt,
  copy: { generatedAt, verifiedAt: generatedAt },
  state: verified,
  apps: preview.apps,
  warnings,
};
const local = {
  id: 'local:1',
  source: 'local',
  name: 'Notas local',
  state: 'ready',
  origin: { kind: 'manual', id: '1' },
  protocolId: privateApp.id,
  duplicateOf: privateApp.id,
};

let rows: (typeof row)[];
let sources: { sourceId: string; label: string; state: typeof verified; apps: (typeof privateApp)[] }[];
let settings: typeof defaultSettings & { firstRunComplete: boolean };
let installations: { id: string; state: string; canOpen: boolean; runningState?: string; version: string | null }[];
let cache: string | null;
let catalog: string;
let localRows: (typeof local)[];
let pictures: Record<string, string>;
const check = vi.fn();
const picker = vi.fn();
const copy = vi.fn();
const onRefresh = vi.fn();

beforeEach(() => {
  vi.spyOn(Date, 'now').mockReturnValue(Date.parse(now));
  mockImageLoading();
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  vi.stubGlobal('fetch', bridge.fetch);
  vi.stubGlobal('navigator', Object.create(navigator, { clipboard: { value: { writeText: copy } } }));
  bridge.events.clear();
  bridge.invoke.mockReset();
  bridge.fetch.mockReset();
  check.mockReset().mockResolvedValue(preview);
  picker.mockReset().mockResolvedValue(null);
  copy.mockReset().mockResolvedValue(undefined);
  onRefresh.mockReset().mockImplementation(() => rows);
  rows = [];
  sources = [];
  localRows = [];
  installations = [];
  pictures = {};
  cache = null;
  settings = { ...defaultSettings, firstRunComplete: true, showNewsOnOpen: false };
  const doc = structuredClone(fixture);
  doc.apps[0].platforms['windows-x86_64'].releasedAt = generatedAt;
  doc.apps[0].news[0].publishedAt = '2026-05-31T10:00:00Z';
  catalog = JSON.stringify(doc);
  bridge.fetch.mockImplementation(async (url: string) => ({ ok: true, redirected: false, url, text: async () => catalog }));
  bridge.invoke.mockImplementation(async (cmd: string, args?: Record<string, string>) => {
    switch (cmd) {
      case 'get_settings':
        return { state: 'ready', settings };
      case 'get_flyout_state':
        return { visible: false, sequence: 0, cycle: 0, at: now };
      case 'plugin:autostart|is_enabled':
        return false;
      case 'platform_key':
        return 'windows-x86_64';
      case 'read_catalog_v4_cache':
        return cache;
      case 'write_catalog_cache':
        cache = args?.input ?? null;
        return null;
      case 'private_catalog_apps':
        return sources;
      case 'private_source_list':
        return rows;
      case 'private_source_refresh':
        return onRefresh(args?.id);
      case 'private_source_check':
        return check(args);
      case 'private_source_pick_file':
        return picker(args?.kind);
      case 'private_source_confirm': {
        const saved = rows.length ? { ...row, keyId: newId, publicKey: newKey } : { ...row, label: args?.label ?? '' };
        rows = [saved];
        return saved;
      }
      case 'private_source_remove':
        rows = rows.filter(({ id }) => id !== args?.id);
        sources = sources.filter(({ sourceId }) => sourceId !== args?.id);
        return null;
      case 'private_app_image':
        return pictures[`${args?.appId}:${args?.kind}`] ?? null;
      case 'installed_apps':
        return installations;
      case 'local_apps_list':
        return localRows;
      case 'open_official_app':
        return 'Solicitud de apertura enviada';
      default:
        return null;
    }
  });
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function clickTab(name: string) {
  const tab = screen.getByRole('tab', { name });
  fireEvent.mouseDown(tab, { button: 0 });
  fireEvent.click(tab);
}
function emit(name: string, payload: unknown = null) {
  act(() => bridge.events.get(name)?.({ payload }));
}
function calls(name: string) {
  return bridge.invoke.mock.calls.filter(([cmd]) => cmd === name);
}
function mutations() {
  return bridge.invoke.mock.calls.filter(([cmd]) => cmd === 'private_source_confirm' || cmd === 'private_source_remove');
}
function serve(apps = [privateApp], state = verified, sourceId = row.id, label = row.label) {
  sources = [...sources.filter((source) => source.sourceId !== sourceId), { sourceId, label, apps, state }];
}
async function start() {
  const tree = render(<App />);
  await screen.findByRole('heading', { name: settings.language === 'en' ? 'Installed' : 'Instaladas' });
  return tree;
}
async function openSettings() {
  await start();
  fireEvent.click(screen.getByRole('button', { name: settings.language === 'en' ? 'Settings' : 'Ajustes' }));
  clickTab(settings.language === 'en' ? 'Sources' : 'Fuentes');
  return screen.getByRole('tabpanel');
}
function fill(dialog: HTMLElement) {
  fireEvent.change(within(dialog).getByLabelText('Dirección del catálogo'), { target: { value: location.value } });
  fireEvent.change(within(dialog).getByLabelText('Clave pública'), { target: { value: oldKey } });
}
async function add() {
  await openSettings();
  fireEvent.click(screen.getByRole('button', { name: 'Añadir fuente privada' }));
  return screen.getByRole('dialog', { name: 'Añadir fuente privada' });
}
function submitCheck(dialog: HTMLElement) {
  fireEvent.click(within(dialog).getByRole('button', { name: 'Comprobar fuente' }));
}

it('loads private catalog and rows at startup, on native changes, and after the official load writes precedence', async () => {
  let finish!: () => void;
  bridge.fetch.mockImplementationOnce(
    (url: string) => new Promise((resolve) => (finish = () => resolve({ ok: true, redirected: false, url, text: async () => catalog }))),
  );
  serve();
  rows = [row];
  const app = await start();
  await waitFor(() => expect(calls('private_source_list').length).toBeGreaterThan(0));
  expect(calls('private_catalog_apps').length).toBeGreaterThan(0);
  expect(calls('private_source_refresh')).toHaveLength(1);
  expect(cache).toBeNull();
  clickTab('Catálogo');
  const card = await screen.findByRole('article', { name: privateApp.name });
  expect(within(card).getByText('Fuente: Estudio')).toBeTruthy();
  expect(card.querySelector('img')).toBeNull();
  expect(within(card).queryByRole('button', { name: /Instalar/ })).toBeNull();
  pictures['notes:art'] = webp;
  const listBefore = calls('private_source_list').length;
  const appsBefore = calls('private_catalog_apps').length;
  emit('private-sources-changed');
  await waitFor(() => expect(card.querySelector('img')?.getAttribute('src')).toBe(webp));
  expect(calls('private_app_image')).toContainEqual(['private_app_image', { appId: 'notes', kind: 'art' }]);
  expect(calls('private_source_list')).toHaveLength(listBefore + 1);
  expect(calls('private_catalog_apps')).toHaveLength(appsBefore + 1);
  serve([]); // Native applies the new precedence after the official catalog load.
  await act(async () => finish());
  expect(cache).toBe(catalog);
  await waitFor(() => expect(screen.queryByRole('article', { name: privateApp.name })).toBeNull());
  expect(calls('private_source_list')).toHaveLength(listBefore + 2);
  expect(calls('private_catalog_apps')).toHaveLength(appsBefore + 2);
  app.unmount();
  expect(bridge.events.has('private-sources-changed')).toBe(false);
});

it('opens a detected private app even without an official catalog, without offering install, update or close', async () => {
  bridge.fetch.mockRejectedValue(new Error('offline'));
  serve([privateApp, { ...privateApp, id: 'sound', name: 'Sonido', hasIcon: false, hasArt: false }]);
  installations = [
    { id: 'notes', state: 'installed', runningState: 'running', version: '1.0.0', canOpen: true },
    { id: 'sound', state: 'notInstalled', version: null, canOpen: false },
  ];
  localRows = [local];
  pictures['notes:icon'] = png;
  await start();
  const openButton = await screen.findByRole('button', { name: 'Abrir Notas de estudio' });
  expect((openButton as HTMLButtonElement).disabled).toBe(false);
  expect(screen.queryByRole('button', { name: /Cerrar Notas de estudio|Actualizar a v/ })).toBeNull();
  expect(screen.queryByText(/\(muestra\)/)).toBeNull();
  const localRow = screen.getByRole('button', { name: /^Notas local/, expanded: false });
  fireEvent.click(localRow);
  expect(screen.getByText('Posible duplicado de Notas de estudio')).toBeTruthy();
  clickTab('Catálogo');
  const card = screen.getByRole('article', { name: privateApp.name });
  const unavailable = screen.getByRole('article', { name: 'Sonido' });
  await waitFor(() => expect(card.querySelector('img')?.getAttribute('src')).toBe(png));
  expect(unavailable.querySelector('img')).toBeNull();
  expect((within(unavailable).getByRole('button', { name: 'Abrir Sonido' }) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.queryByRole('button', { name: /Instalar|Actualizar a v|Cerrar Notas/ })).toBeNull();
  fireEvent.click(within(card).getByRole('button', { name: 'Abrir Notas de estudio' }));
  expect(calls('open_official_app')).toEqual([['open_official_app', { id: 'notes' }]]);
  expect(calls('install_app')).toHaveLength(0);
  expect(calls('update_app')).toHaveLength(0);
  expect(calls('close_official_app')).toHaveLength(0);
});

it('merges news, attributes the private slide and never sends its id to the official banner host', async () => {
  settings = { ...settings, showNewsOnOpen: true };
  serve();
  serve([{ ...privateApp, id: 'uncertain', name: 'Sin conexión', featured: true }], { kind: 'offline' }, 'private-2', 'Otra fuente');
  await start();
  await waitFor(() => expect(cache).toBe(catalog));
  await waitFor(() => expect(bridge.events.has('flyout-visibility')).toBe(true));
  emit('flyout-visibility', { visible: true, sequence: 1, cycle: 1, at: now });
  const news = await screen.findByRole('dialog', { name: 'Novedades' });
  expect(within(news).getByRole('heading', { name: 'Novedad de Notas' })).toBeTruthy();
  expect(within(news).getByText('Fuente: Estudio')).toBeTruthy();
  expect(within(news).getAllByText('Novedad de Notas')).toHaveLength(1);
  expect(within(news).getByText('Example release')).toBeTruthy();
  expect(news.querySelector('[src*="/banners/notes.webp"], [src*="/banners/uncertain.webp"]')).toBeNull();
  pictures['notes:art'] = webp;
  emit('private-sources-changed');
  await waitFor(() => expect(news.querySelector(`img[src="${webp}"]`)).toBeTruthy());
  fireEvent.click(within(news).getByRole('button', { name: 'Ver en el catálogo: Novedad de Notas' }));
  expect(await screen.findByRole('article', { name: privateApp.name })).toBeTruthy();
  expect(screen.queryByText('Esta aplicación ya no está disponible en el catálogo.')).toBeNull();
});

it('opens Settings › Sources from the catalog notice only for states needing attention', async () => {
  rows = [row, { ...row, id: 'private-2', label: 'Viaje', state: { kind: 'offline' } }];
  await start();
  clickTab('Catálogo');
  expect(screen.queryByRole('button', { name: 'Revisar fuentes' })).toBeNull();
  rows = rows.map((entry) => ({ ...entry, state: keyChanged }));
  emit('private-sources-changed');
  const open = await screen.findByRole('button', { name: 'Revisar fuentes' });
  fireEvent.click(open);
  expect(screen.getByRole('tab', { name: 'Fuentes', selected: true })).toBeTruthy();
});

describe('Settings › Sources', () => {
  it('previews URL, label, key, date, apps, action counts and duplicates before persisting, then checks all', async () => {
    const dialog = await add();
    fill(dialog);
    expect(within(dialog).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    submitCheck(dialog);
    const review = await screen.findByRole('dialog', { name: 'Revisa la fuente antes de añadirla' });
    expect(check).toHaveBeenCalledExactlyOnceWith({ request: { location, key: { type: 'text', value: oldKey } } });
    const label = within(review).getByRole('textbox', { name: 'Etiqueta' }) as HTMLInputElement;
    expect(label.value).toBe('studio.example');
    expect(within(review).getByText(location.value)).toBeTruthy();
    expect(review.querySelector(`time[datetime="${generatedAt}"]`)).toBeTruthy();
    expect(within(review).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    fireEvent.click(within(review).getByRole('button', { name: 'Copiar id de clave' }));
    expect(copy).toHaveBeenCalledExactlyOnceWith(keyId);
    fireEvent.click(within(review).getByRole('button', { name: 'Mostrar clave completa' }));
    expect((within(review).getByRole('textbox', { name: 'Clave completa' }) as HTMLTextAreaElement).value).toBe(preview.publicKey);
    expect(within(review).getByText(privateApp.name)).toBeTruthy();
    expect(within(review).getByText('1 acción')).toBeTruthy();
    expect(within(review).getByText('1 de 2 apps')).toBeTruthy();
    expect(within(review).getByText('example-app ya está en el catálogo oficial y se ignora en esta fuente.')).toBeTruthy();
    expect(mutations()).toEqual([]);
    expect(calls('private_app_image')).toHaveLength(0);
    fireEvent.change(label, { target: { value: ' Estudio ' } });
    fireEvent.click(within(review).getByRole('button', { name: 'Añadir fuente' }));
    expect(mutations()).toEqual([['private_source_confirm', { token: preview.token, label: 'Estudio' }]]);
    const sources = await screen.findByRole('list', { name: 'Fuentes de catálogo' });
    const [official, privateRow] = within(sources).getAllByRole('listitem');
    expect(within(official).getByText('Catálogo oficial')).toBeTruthy();
    expect(within(official).queryByRole('button')).toBeNull();
    expect(within(privateRow).getByText('Verificada')).toBeTruthy();
    expect(within(privateRow).getByText('1 de 2 apps')).toBeTruthy();
    expect(within(privateRow).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    const refreshes = calls('private_source_refresh').length;
    fireEvent.click(screen.getByRole('button', { name: 'Comprobar todas' }));
    await waitFor(() => expect(calls('private_source_refresh')).toHaveLength(refreshes + 1));
    expect(calls('private_source_refresh').at(-1)).toEqual(['private_source_refresh']);
  });

  it('uses only opaque picker tokens for local catalogs and public keys', async () => {
    picker.mockImplementation(async (kind: string) =>
      kind === 'catalog' ? { token: 'catalog-file', name: 'studio.json', keyId: null } : { token: 'public-key', name: 'studio.pub', keyId },
    );
    check.mockResolvedValue({ ...preview, location: { type: 'file', value: 'C:\\Catalogs\\studio.json' } });
    const dialog = await add();
    fireEvent.click(within(dialog).getByRole('radio', { name: 'Archivo local' }));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Examinar…' }));
    await waitFor(() => expect((within(dialog).getByLabelText('Archivo del catálogo') as HTMLInputElement).value).toBe('studio.json'));
    fireEvent.click(within(dialog).getByRole('button', { name: 'Cargar archivo .pub…' }));
    expect(await within(dialog).findByText('studio.pub')).toBeTruthy();
    expect(within(dialog).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    submitCheck(dialog);
    const review = await screen.findByRole('dialog', { name: 'Revisa la fuente antes de añadirla' });
    expect((within(review).getByRole('textbox', { name: 'Etiqueta' }) as HTMLInputElement).value).toBe('studio.json');
    expect(check).toHaveBeenCalledExactlyOnceWith({
      request: { location: { type: 'file', token: 'catalog-file' }, key: { type: 'file', token: 'public-key' } },
    });
    expect(mutations()).toEqual([]);
  });

  it('cancels the indeterminate check, retains fields and ignores the late result without saving', async () => {
    let resolve!: (result: typeof preview) => void;
    check.mockImplementationOnce(() => new Promise((done) => (resolve = done)));
    const dialog = await add();
    fill(dialog);
    submitCheck(dialog);
    const checking = await screen.findByRole('dialog', { name: 'Comprobando la fuente…' });
    fireEvent.click(within(checking).getByRole('button', { name: 'Cancelar comprobación' }));
    const form = screen.getByRole('dialog', { name: 'Añadir fuente privada' });
    expect((within(form).getByLabelText('Dirección del catálogo') as HTMLInputElement).value).toBe(location.value);
    await act(async () => resolve(preview));
    expect(screen.queryByRole('dialog', { name: 'Revisa la fuente antes de añadirla' })).toBeNull();
    expect(mutations()).toEqual([]);
    submitCheck(form);
    expect(await screen.findByRole('dialog', { name: 'Revisa la fuente antes de añadirla' })).toBeTruthy();
  });

  it.each([
    [{ kind: 'unreachable' }, 'No se pudo acceder a la fuente.'],
    [{ kind: 'offline' }, 'No se pudo acceder a la fuente. Se mantiene la última copia verificada.'],
    [keyChanged, 'La firma usa una clave distinta de la indicada.'],
    [{ kind: 'invalidSignature', problem: 'missing' }, 'No se encontró el archivo de firma (.sig).'],
    [{ kind: 'invalidSignature', problem: 'malformed' }, 'El archivo de firma no tiene un formato válido.'],
    [{ kind: 'invalidSignature', problem: 'legacy' }, 'El archivo de firma usa un formato antiguo no compatible.'],
    [{ kind: 'invalidSignature', problem: 'mismatch' }, 'La firma no coincide con la clave indicada.'],
    [{ kind: 'invalidCatalog', error: 'invalid id' }, 'El catálogo contiene un identificador no válido.'],
    [{ kind: 'olderRejected', current: '2026-05-31T10:00:00Z', received: '2026-05-30T10:00:00Z' }, 'Se rechazó un catálogo anterior al que está en uso.'],
  ])('translates check outcome %j and does not persist it', async (state, message) => {
    check.mockResolvedValue({ status: 'failed', state });
    const dialog = await add();
    fill(dialog);
    submitCheck(dialog);
    const error = await within(dialog).findByRole('alert');
    expect(error.textContent).toContain(message);
    if (state.kind === 'keyChanged') {
      expect(error.textContent).toContain('A49E 3C1F 77D2 E6D7');
      expect(error.textContent).toContain('46FA A4FB B505 4100');
    }
    expect(error.textContent).not.toContain('invalid id');
    expect(screen.queryByRole('dialog', { name: 'Revisa la fuente antes de añadirla' })).toBeNull();
    expect(mutations()).toEqual([]);
  });

  it.each([
    ['nexo.privateSource.refused', 'Nexo no pudo realizar esta operación.'],
    ['nexo.privateSource.notFound', 'La fuente ya no está en la lista.'],
    ['nexo.privateSource.invalidLocation', 'Indica una dirección HTTPS sin credenciales, parámetros ni fragmento.'],
    ['nexo.privateSource.invalidKey', 'La clave no tiene un formato de clave pública de Tauri (minisign) válido.'],
    ['nexo.privateSource.invalidLabel', 'Escribe una etiqueta de 1 a 60 caracteres.'],
    ['nexo.privateSource.duplicateLocation', 'Ya hay una fuente con esta ubicación.'],
    ['nexo.privateSource.limitReached', 'No se pueden añadir más fuentes privadas.'],
    ['nexo.privateSource.expired', 'La selección o la vista previa ha caducado. Vuelve a comprobar la fuente.'],
    ['nexo.privateSource.storageFailed', 'No se pudo guardar la fuente ni su copia verificada.'],
    ['nexo.privateSource.sameKey', 'Indica una clave distinta de la guardada.'],
    ['nexo.privateSource.changed', 'La fuente cambió durante la comprobación. Vuelve a comprobarla.'],
    ['nexo.privateSource.fileMissing', 'No se encuentra el archivo seleccionado.'],
    ['nexo.privateSource.fileRefused', 'No se puede leer ese archivo. Elige un archivo de un disco local.'],
    ['nexo.privateSource.dialogFailed', 'No se pudo abrir el selector de archivos.'],
    ['private diagnostic', 'No se pudo completar la operación con la fuente.'],
  ])('translates bridge failure %s without persisting it', async (code, message) => {
    check.mockRejectedValue(code);
    const dialog = await add();
    fill(dialog);
    submitCheck(dialog);
    expect((await within(dialog).findByRole('alert')).textContent).toBe(message);
    expect(mutations()).toEqual([]);
  });

  it('reviews a changed key in a dialog and re-pins only when the replacement preview is confirmed', async () => {
    rows = [{ ...row, state: keyChanged }];
    check.mockResolvedValue({ ...preview, sourceId: row.id, label: row.label, keyId: newId, previousKeyId: keyId, publicKey: newKey });
    await openSettings();
    fireEvent.click(await screen.findByRole('button', { name: 'Revisar Estudio' }));
    const review = screen.getByRole('dialog', { name: 'Revisar la clave de «Estudio»' });
    expect(within(review).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    expect(within(review).getByText('46FA A4FB B505 4100')).toBeTruthy();
    fireEvent.change(within(review).getByLabelText('Clave pública nueva'), { target: { value: newKey } });
    fireEvent.click(within(review).getByRole('button', { name: 'Comprobar con la clave nueva' }));
    const replacement = await screen.findByRole('dialog', { name: 'Reemplazar la clave de «Estudio»' });
    expect(check).toHaveBeenCalledExactlyOnceWith({ request: { sourceId: row.id, key: { type: 'text', value: newKey } } });
    expect(within(replacement).getByText('A49E 3C1F 77D2 E6D7')).toBeTruthy();
    expect(within(replacement).getByText('46FA A4FB B505 4100')).toBeTruthy();
    expect(mutations()).toEqual([]);
    fireEvent.click(within(replacement).getByRole('button', { name: 'Reemplazar clave' }));
    expect(mutations()).toEqual([['private_source_confirm', { token: preview.token }]]);
    expect(await screen.findByText('Verificada')).toBeTruthy();
    expect(screen.queryByText('Clave cambiada')).toBeNull();
  });

  it('focuses Cancel in the remove alert, then removes only the source and its apps', async () => {
    rows = [row];
    serve();
    localRows = [local];
    await openSettings();
    const remove = await screen.findByRole('button', { name: 'Quitar Estudio' });
    fireEvent.click(remove);
    const alert = screen.getByRole('alertdialog', { name: '¿Quitar «Estudio»?' });
    const cancel = within(alert).getByRole('button', { name: 'Cancelar' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    fireEvent.click(cancel);
    expect(mutations()).toEqual([]);
    fireEvent.click(remove);
    fireEvent.click(within(screen.getByRole('alertdialog')).getByRole('button', { name: 'Quitar fuente' }));
    expect(mutations()).toEqual([['private_source_remove', { id: row.id }]]);
    expect(await screen.findByText('Aún no hay fuentes privadas')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Volver' }));
    expect(await screen.findByText('Notas local')).toBeTruthy();
    clickTab('Catálogo');
    expect(screen.queryByRole('article', { name: privateApp.name })).toBeNull();
    expect(calls('local_app_remove')).toHaveLength(0);
  });

  it('adds Sources after Local apps and localizes the official read-only row in English', async () => {
    settings = { ...settings, language: 'en' };
    await openSettings();
    expect(screen.getAllByRole('tab').map((tab) => tab.textContent)).toEqual(['General', 'Appearance', 'Widget', 'Local apps', 'Sources', 'About']);
    expect(screen.getByText('Official catalog')).toBeTruthy();
    expect(screen.getByText('Included with Nexo · read-only')).toBeTruthy();
  });
});
