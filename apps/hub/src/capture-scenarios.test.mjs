import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { runInThisContext } from 'node:vm';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { emit, listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { afterEach, expect, it, vi } from 'vitest';
import contract from '../../../capabilities.json';
import hub from '../package.json';

const manifestUrl = new URL('../../../escenarios/manifest.json', import.meta.url);
const screenViewports = {
  'ajustes.widget-apps': { width: 520, height: 2600 },
  'ajustes.widget-atajo-y-modo': { width: 520, height: 2600 },
  'ajustes.widget-tamano': { width: 520, height: 2600 },
  'widget.anillo-y-acciones': { width: 760, height: 520 },
  'widget.vacio': { width: 760, height: 520 },
};

async function readManifest() {
  expect(existsSync(manifestUrl), 'Nexo publishes the capture manifest at the Kede discovery path').toBe(true);
  return JSON.parse(await readFile(manifestUrl, 'utf8'));
}

async function load(url) {
  expect(existsSync(url), 'the capture module is published with Nexo').toBe(true);
  return import(/* @vite-ignore */ url.href);
}

function stubBrowserWindow() {
  // In Chromium, window and globalThis refer to the same object; isTauri() uses globalThis.
  vi.stubGlobal('window', globalThis);
  for (const key of ['isTauri', '__TAURI_INTERNALS__', '__TAURI_EVENT_PLUGIN_INTERNALS__', '__nexoCaptura']) {
    vi.stubGlobal(key, undefined);
  }
}

afterEach(() => vi.unstubAllGlobals());

it('publishes the six executable flows for the five existing catalogue screens', async () => {
  const manifest = await readManifest();
  expect(manifest.app).toBe('nexo');
  expect(manifest.version).toBe(hub.version);
  expect(Object.keys(manifest.pantallas).sort()).toEqual(Object.keys(screenViewports));
  expect(manifest.secciones).toEqual(['atajo', 'apps', 'apps-cerradas', 'tamano', 'widget', 'vacio']);

  const scenario = await load(new URL(manifest.escenarios, manifestUrl));
  expect(typeof scenario[manifest.arrancar]).toBe('function');
  expect(Object.keys(scenario.secciones)).toEqual(manifest.secciones);
  expect(Object.values(scenario.secciones).map((section) => typeof section)).toEqual(Array(6).fill('function'));
});

it('publishes the capture manifest without a remote schema dependency', async () => {
  expect((await readManifest()).$schema).toBeUndefined();
});

it('advertises each still screen once with its manifest purpose and browser viewport', async () => {
  const screens = contract.capabilities.filter(({ kind }) => kind === 'scenario');
  expect(screens.map(({ id }) => id).sort()).toEqual(Object.keys(screenViewports));
  const manifest = await readManifest();
  for (const { id, purpose, limits } of screens) {
    expect(purpose).toBe(manifest.pantallas[id].uso);
    expect(limits).toEqual({ mode: 'web', viewport: screenViewports[id] });
  }
});

it('serves the real bundle on loopback and stops it through the manifest startup hook', async () => {
  const { arrancar } = await load(new URL('./scenarios.mjs', manifestUrl));
  const raiz = await mkdtemp(join(tmpdir(), 'nexo-capture-'));
  try {
    await expect(arrancar({ raiz })).rejects.toThrow('Falta apps/hub/dist/index.html: la app de Nexo no se ha construido.');
    const dist = join(raiz, 'apps', 'hub', 'dist');
    await mkdir(dist, { recursive: true });
    await writeFile(join(dist, 'index.html'), '<main>Capture fixture</main>');
    await writeFile(join(dist, 'bundle.js'), 'export {}');
    const { base, parar } = await arrancar({ raiz });
    try {
      expect(new URL(base).hostname).toBe('127.0.0.1');
      const page = await fetch(base);
      expect(page.status).toBe(200);
      expect(page.headers.get('content-type')).toBe('text/html; charset=utf-8');
      expect(await page.text()).toBe('<main>Capture fixture</main>');
      const bundle = await fetch(`${base}/bundle.js`, { method: 'HEAD' });
      expect(bundle.status).toBe(200);
      expect(bundle.headers.get('content-type')).toBe('text/javascript; charset=utf-8');
      expect(await bundle.text()).toBe('');
      const rejected = await fetch(`${base}/bundle.js`, { method: 'POST', body: 'not written' });
      expect(rejected.status).toBe(405);
      expect(await rejected.text()).toBe('Método no permitido');
      expect(await readFile(join(dist, 'bundle.js'), 'utf8')).toBe('export {}');
    } finally {
      await parar();
    }
    await expect(fetch(base)).rejects.toThrow();
  } finally {
    await rm(raiz, { recursive: true, force: true });
  }
});

it('rejects paths outside the capture bundle without changing files', async () => {
  const { arrancar } = await load(new URL('./scenarios.mjs', manifestUrl));
  const raiz = await mkdtemp(join(tmpdir(), 'nexo-capture-'));
  const dist = join(raiz, 'apps', 'hub', 'dist');
  const index = join(dist, 'index.html');
  const outside = join(dist, '..', 'outside.txt');

  try {
    await mkdir(dist, { recursive: true });
    await writeFile(index, '<main>capture fixture</main>');
    await writeFile(outside, 'outside fixture');
    const { base, parar } = await arrancar({ raiz });
    try {
      const response = await fetch(`${base}/..%2foutside.txt`);
      expect(response.status).toBe(403);
      expect(await response.text()).toBe('Fuera del directorio servido');
      expect(await readFile(index, 'utf8')).toBe('<main>capture fixture</main>');
      expect(await readFile(outside, 'utf8')).toBe('outside fixture');
    } finally {
      await parar();
    }
  } finally {
    await rm(raiz, { recursive: true, force: true });
  }
});

it('lets the real Tauri API read and update only the capture window’s in-memory settings', async () => {
  const { instalarPuente } = await load(new URL('./tauri-bridge.mjs', manifestUrl));
  const { config } = await load(new URL('./fixtures.mjs', manifestUrl));
  stubBrowserWindow();
  const initial = config('main', { ahora: 0 });
  // Playwright evaluates the function in the page without access to its module scope.
  const installInPage = runInThisContext(`(${instalarPuente.toString()})`);
  installInPage(initial);

  expect(isTauri()).toBe(true);
  expect(getCurrentWindow().label).toBe('main');
  expect(await invoke('get_settings')).toEqual({ state: 'ready', settings: initial.ajustes });
  const patch = { quickActionsShortcut: 'Ctrl+Alt+Space', quickActionsMode: 'hold' };
  const saved = await invoke('save_settings', { patch });
  expect(saved).toEqual({ ...initial.ajustes, ...patch });
  saved.quickActionsMode = 'press';
  expect(initial.ajustes.quickActionsMode).toBe('press');
  expect(window.__nexoCaptura.ajustes()).toEqual({ ...initial.ajustes, ...patch });
  expect(await invoke('apply_quick_actions', { shortcut: patch.quickActionsShortcut, mode: patch.quickActionsMode })).toBeNull();
  expect(await invoke('quick_actions_apps')).toEqual(initial.apps);
  expect(await invoke('registry_snapshot')).toEqual(initial.registro);
  expect(await invoke('backdrop_available')).toBe(false);
  // The main window issues these queries when its catalogue starts, even without any configured sources.
  for (const command of ['private_source_list', 'private_catalog_apps', 'private_source_refresh']) {
    expect(await invoke(command)).toEqual([]);
  }
  expect(window.__nexoCaptura.noSimulados()).toEqual([]);

  await expect(invoke('run_quick_action', { id: 'demo' })).rejects.toThrow('Comando de Tauri no simulado en la captura: run_quick_action');
  expect(window.__nexoCaptura.noSimulados()).toEqual(['run_quick_action']);
  expect(window.__nexoCaptura.llamadas().at(-1)).toEqual({ comando: 'run_quick_action', argumentos: { id: 'demo' } });
  expect(window.__nexoCaptura.ajustes()).toEqual({ ...initial.ajustes, ...patch });

  installInPage(config('quick-actions', { ahora: 0 }));
  expect(getCurrentWindow().label).toBe('quick-actions');
  expect(await invoke('get_settings')).toEqual({ state: 'ready', settings: initial.ajustes });
  expect(window.__nexoCaptura.noSimulados()).toEqual([]);
});

it('delivers the native widget-open event and stops delivering it after unlisten', async () => {
  const { instalarPuente } = await load(new URL('./tauri-bridge.mjs', manifestUrl));
  const { config } = await load(new URL('./fixtures.mjs', manifestUrl));
  stubBrowserWindow();
  instalarPuente(config('quick-actions'));
  const event = 'quick-actions-opened';
  const handler = vi.fn();
  const stop = await listen(event, handler);
  expect(window.__nexoCaptura.escuchas()).toEqual([event]);
  expect(window.__nexoCaptura.emitir(event, { generation: 1 })).toBe(1);
  expect(handler).toHaveBeenCalledExactlyOnceWith({ event, id: expect.any(Number), payload: { generation: 1 } });
  stop();
  expect(window.__nexoCaptura.escuchas()).toEqual([]);
  expect(window.__nexoCaptura.emitir(event, { generation: 2 })).toBe(0);
  await emit(event, { generation: 3 });
  expect(handler).toHaveBeenCalledTimes(1);
  expect(window.__nexoCaptura.noSimulados()).toEqual([]);
});
