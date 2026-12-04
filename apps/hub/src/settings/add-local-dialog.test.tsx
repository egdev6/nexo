// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createAccentTheme } from '@egdev/tokens/accent';
// @ts-ignore Vitest runs in Node; the browser tsconfig excludes Node types.
import { readFileSync } from 'node:fs';
import { LocaleProvider } from '../i18n/use-locale';
import { defaultSettings } from '../sample';
import { SettingsView } from './index';
import { mockImageLoading } from '../test-helpers/image-loading';

const bridge = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: bridge.invoke, isTauri: () => true }));

const settingsCss = readFileSync('src/settings/settings.css', 'utf8') as string;
const executable = { token: 'exe-token', path: 'C:\\Apps\\Paint.exe', suggestedName: 'Paint' };
const icon = { token: 'icon-token', preview: 'data:image/png;base64,aWNvbg==' };
type LocalCommandArgs = { token?: string; id?: string; name?: string; iconToken?: string; protocolId?: string };
let apps: { id: string; name: string; protocolId?: string }[];
let failures: Record<string, string>;
let cancelled: string | null;
let failedSources: Set<string>;
let images: HTMLImageElement[];

beforeEach(() => {
  vi.stubGlobal(
    'ResizeObserver',
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    },
  );
  failedSources = new Set();
  images = mockImageLoading(failedSources);
  apps = [];
  failures = {};
  cancelled = null;
  bridge.invoke.mockReset();
  bridge.invoke.mockImplementation(async (command: string, args?: LocalCommandArgs) => {
    if (failures[command]) throw failures[command];
    if (cancelled === command) {
      cancelled = null;
      return null;
    }
    if (command === 'local_apps_list')
      return apps.map((app) => ({
        id: `manual:${app.id}`,
        source: 'local',
        name: app.name,
        protocolId: app.protocolId,
        state: 'ready',
        origin: { kind: 'manual', id: app.id },
      }));
    if (command === 'local_app_pick_executable') return executable;
    if (command === 'local_app_pick_icon_file') return icon;
    if (command === 'local_app_cancel_selection') return;
    if (command === 'local_app_create') {
      if (args?.name === undefined) throw new Error('nexo.local.invalidName');
      const app = {
        id: 'manual-1',
        name: args.name,
        executable: executable.path,
        icon: args?.iconToken ? 'icon-1.png' : null,
        ...(args?.protocolId === undefined ? {} : { protocolId: args.protocolId }),
      };
      apps.push(app);
      return { app, duplicate: true };
    }
    if (command === 'local_app_update') {
      const index = apps.findIndex((app) => app.id === args?.id);
      const previous = apps[index];
      if (!previous) throw new Error('nexo.local.notFound');
      const app = { id: previous.id, name: args?.name ?? previous.name, protocolId: args?.protocolId };
      if (app.protocolId === undefined) delete app.protocolId;
      apps[index] = app;
      return { app, duplicate: false };
    }
    if (command === 'local_app_icon') return null;
    throw new Error(`Unexpected command ${command}`);
  });
});
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  vi.unstubAllGlobals();
});

async function openSettings(locale: 'es' | 'en' = 'es', accent = defaultSettings.accent) {
  render(
    <LocaleProvider locale={locale}>
      <SettingsView settings={{ ...defaultSettings, language: locale, accent }} onChange={vi.fn()} onClose={vi.fn()} />
    </LocaleProvider>,
  );
  const tab = screen.getByRole('tab', { name: locale === 'es' ? 'Apps locales' : 'Local apps' });
  fireEvent.mouseDown(tab, { button: 0 });
  fireEvent.click(tab);
  const trigger = screen.getByRole('button', { name: locale === 'es' ? 'Añadir app' : 'Add app' });
  await waitFor(() => expect((trigger as HTMLButtonElement).disabled).toBe(false));
  trigger.focus();
  return trigger;
}
async function openDialog(locale: 'es' | 'en' = 'es') {
  const trigger = await openSettings(locale);
  fireEvent.click(trigger);
  return { trigger, dialog: await screen.findByRole('dialog', { name: locale === 'es' ? 'Añadir app local' : 'Add local app' }) };
}
async function selectExecutable(dialog: HTMLElement) {
  fireEvent.click(within(dialog).getByRole('button', { name: 'Examinar…' }));
  await waitFor(() => expect((within(dialog).getByRole('textbox', { name: 'Ejecutable' }) as HTMLInputElement).value).toBe(executable.path));
}

it.each([
  ['es', 'Ejecutable', ['Examinar…', 'Elegir icono…', 'Quitar', 'Cancelar', 'Añadir']],
  ['en', 'Executable', ['Browse…', 'Choose icon…', 'Remove', 'Cancel', 'Add']],
] as const)('uses the default dialog padding and wrapping actions in %s', async (locale, executableLabel, names) => {
  const { dialog } = await openDialog(locale);
  const input = within(dialog).getByRole('textbox', { name: executableLabel });
  const title = within(dialog).getByRole('heading');
  const header = title.closest('header')!;
  const description = document.getElementById(dialog.getAttribute('aria-describedby')!)!;
  expect(header.classList.contains('flex')).toBe(true);
  expect(header.classList.contains('flex-col')).toBe(true);
  expect(title.parentElement?.parentElement).toBe(header);
  expect(title.parentElement?.nextElementSibling).toBe(description);
  const body = input.closest('.eg-dialog__body');
  const stack = input.closest('.eg-stack');
  expect(body?.classList.contains('p-[var(--space-6)]')).toBe(true);
  expect(stack?.parentElement).toBe(body);
  expect(stack?.classList.contains('gap-5')).toBe(true);
  for (const name of names) {
    const button = within(dialog).getByRole('button', { name });
    expect(button.classList.contains('whitespace-normal')).toBe(true);
    expect(button.classList.contains('wrap-anywhere')).toBe(true);
    expect(button.classList.contains('min-h-12')).toBe(true);
  }
});

it.each([
  [
    'es',
    'Ejecutable',
    'Examinar…',
    'Solo archivos .exe en un disco local. Examinar abre el selector de archivos del sistema.',
    'No se encuentra el archivo seleccionado.',
    'Añadir',
  ],
  ['en', 'Executable', 'Browse…', 'Only .exe files on a local disk. Browse opens the system file picker.', 'The selected file could not be found.', 'Add'],
] as const)('aligns the executable and browse controls and preserves descriptions in %s', async (locale, label, browseName, hint, error, addName) => {
  const style = document.createElement('style');
  style.textContent = settingsCss;
  document.head.append(style);
  try {
    const { dialog } = await openDialog(locale);
    const input = within(dialog).getByRole('textbox', { name: label, description: hint }) as HTMLInputElement;
    const browse = within(dialog).getByRole('button', { name: browseName });
    const row = input.closest('.local-app-executable-row');
    expect(row).toBe(browse.parentElement);
    expect(input.parentElement?.parentElement).toBe(row);
    expect(getComputedStyle(row!).display).toBe('flex');
    expect(getComputedStyle(row!).alignItems).toBe('stretch');
    expect(input.style.alignSelf).toBe('stretch');
    expect(input.readOnly).toBe(true);
    expect(input.getAttribute('aria-required')).toBe('true');
    failures.local_app_pick_executable = 'nexo.local.missing';
    fireEvent.click(browse);
    expect(await within(dialog).findByRole('textbox', { name: label, description: error })).toBe(input);
    expect(input.getAttribute('aria-invalid')).toBe('true');
    expect((within(dialog).getByRole('button', { name: addName }) as HTMLButtonElement).disabled).toBe(true);
    expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_create', expect.anything());
    expect(apps).toEqual([]);
  } finally {
    style.remove();
  }
});

it('carries the complete lightened DS accent into the body-portalled add dialog and still closes', async () => {
  const trigger = await openSettings('es', '#123456');
  fireEvent.click(trigger);
  const dialog = await screen.findByRole('dialog', { name: 'Añadir app local' });
  expect(dialog.closest('.eg-dialog-backdrop')?.parentElement).toBe(document.body);
  expect(dialog.hasAttribute('data-custom-accent')).toBe(true);
  expect(dialog.style.getPropertyValue('--hub-accent')).toBe('#123456');
  for (const [name, value] of Object.entries(createAccentTheme('#123456').variables)) expect(dialog.style.getPropertyValue(name), name).toBe(value);
  expect(dialog.style.getPropertyValue('--color-action-primary-solid-bg')).not.toBe('#123456');
  expect(dialog.style.getPropertyValue('--color-action-primary-solid-fg')).toBe('var(--color-primitive-black)');
  fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Añadir app local' })).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(trigger));
});

it('themes the body-portalled removal confirmation and keeps cancellation non-destructive', async () => {
  apps = [{ id: 'manual-1', name: 'Paint' }];
  await openSettings('es', '#123456');
  const trigger = await screen.findByRole('button', { name: 'Eliminar Paint' });
  fireEvent.click(trigger);
  const dialog = await screen.findByRole('alertdialog', { name: 'Confirmar eliminación de Paint' });
  expect(dialog.closest('.eg-alert-dialog-backdrop')?.parentElement).toBe(document.body);
  expect(dialog.querySelector('.eg-alert-dialog__body')).toBeNull();
  expect(dialog.hasAttribute('data-custom-accent')).toBe(true);
  expect(dialog.style.getPropertyValue('--hub-accent')).toBe('#123456');
  for (const [name, value] of Object.entries(createAccentTheme('#123456').variables)) expect(dialog.style.getPropertyValue(name), name).toBe(value);
  fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(trigger));
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint' }]);
  expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_remove', expect.anything());
});

it('updates and resets the DS theme while either body-portalled dialog is open', async () => {
  apps = [{ id: 'manual-1', name: 'Paint' }];
  const view = (accent: string) => (
    <LocaleProvider locale="es">
      <SettingsView settings={{ ...defaultSettings, accent }} onChange={vi.fn()} onClose={vi.fn()} />
    </LocaleProvider>
  );
  const { rerender } = render(view('#ff0036'));
  const tab = screen.getByRole('tab', { name: 'Apps locales' });
  fireEvent.mouseDown(tab, { button: 0 });
  fireEvent.click(tab);
  const trigger = screen.getByRole('button', { name: 'Añadir app' });
  await waitFor(() => expect((trigger as HTMLButtonElement).disabled).toBe(false));
  const expectTheme = (dialog: HTMLElement, accent: string, custom: boolean) => {
    const theme = createAccentTheme(accent);
    expect(dialog.hasAttribute('data-custom-accent')).toBe(custom);
    expect(dialog.style.getPropertyValue('--hub-accent')).toBe(theme.normalizedAccent);
    for (const [name, value] of Object.entries(theme.variables)) expect(dialog.style.getPropertyValue(name), name).toBe(value);
  };
  fireEvent.click(trigger);
  let dialog = await screen.findByRole('dialog', { name: 'Añadir app local' });
  expectTheme(dialog, '#ff0036', false);
  rerender(view('#123456'));
  expectTheme(dialog, '#123456', true);
  rerender(view('invalid'));
  expectTheme(dialog, '#ff0036', false);
  fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
  fireEvent.click(screen.getByRole('button', { name: 'Eliminar Paint' }));
  dialog = await screen.findByRole('alertdialog', { name: 'Confirmar eliminación de Paint' });
  expectTheme(dialog, '#ff0036', false);
  rerender(view('#123456'));
  expectTheme(dialog, '#123456', true);
  rerender(view('#ff0036'));
  expectTheme(dialog, '#ff0036', false);
  fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint' }]);
  expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_remove', expect.anything());
});

it('opens before the native picker, with a read-only path and add disabled until both fields are valid', async () => {
  const { dialog } = await openDialog();
  const path = within(dialog).getByRole('textbox', { name: 'Ejecutable' }) as HTMLInputElement;
  const name = within(dialog).getByRole('textbox', { name: 'Nombre' }) as HTMLInputElement;
  const add = within(dialog).getByRole('button', { name: 'Añadir' }) as HTMLButtonElement;
  expect(path.readOnly).toBe(true);
  expect(path.value).toBe('');
  expect(name.value).toBe('');
  expect(add.disabled).toBe(true);
  expect(within(dialog).getByRole('button', { name: 'Elegir icono…' })).toBeTruthy();
  expect(within(dialog).getByRole('button', { name: 'Quitar' })).toBeTruthy();
  expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_pick_executable');
  fireEvent.change(name, { target: { value: 'My app' } });
  expect(add.disabled).toBe(true);
  await selectExecutable(dialog);
  expect(name.value).toBe('Paint');
  expect(add.disabled).toBe(false);
  fireEvent.change(name, { target: { value: '   ' } });
  expect(add.disabled).toBe(true);
  expect(apps).toEqual([]);
});

it.each([
  ['nexo.local.missing', 'No se encuentra el archivo seleccionado.'],
  ['nexo.local.notExecutable', 'Selecciona un archivo ejecutable válido.'],
  ['nexo.local.refused', 'No se puede usar esta ruta o los datos han cambiado; vuelve a intentar.'],
])('shows %s inline and never creates an app', async (code, message) => {
  failures.local_app_pick_executable = code;
  const { dialog } = await openDialog();
  fireEvent.click(within(dialog).getByRole('button', { name: 'Examinar…' }));
  expect(await within(dialog).findByText(message)).toBeTruthy();
  expect(within(dialog).getByRole('textbox', { name: 'Ejecutable' }).getAttribute('aria-invalid')).toBe('true');
  expect((within(dialog).getByRole('button', { name: 'Añadir' }) as HTMLButtonElement).disabled).toBe(true);
  expect(apps).toEqual([]);
  expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_create', expect.anything());
});

it.each([
  ['nexo.local.missing', 'No se encuentra el archivo seleccionado.'],
  ['nexo.local.notExecutable', 'Selecciona un archivo ejecutable válido.'],
  ['nexo.local.refused', 'No se puede usar esta ruta o los datos han cambiado; vuelve a intentar.'],
])('shows create-time executable revalidation %s on the executable field', async (code, message) => {
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  failures.local_app_create = code;
  fireEvent.click(within(dialog).getByRole('button', { name: 'Añadir' }));
  expect(await within(dialog).findByText(message)).toBeTruthy();
  expect(within(dialog).getByRole('textbox', { name: 'Ejecutable' }).getAttribute('aria-invalid')).toBe('true');
  expect((within(dialog).getByRole('button', { name: 'Añadir' }) as HTMLButtonElement).disabled).toBe(true);
  expect(apps).toEqual([]);
});

it('prefills and edits the name, previews and removes a selected icon, and creates with tokens rather than paths', async () => {
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  fireEvent.change(within(dialog).getByRole('textbox', { name: 'Nombre' }), { target: { value: 'My Paint' } });
  fireEvent.click(within(dialog).getByRole('button', { name: 'Elegir icono…' }));
  const preview = within(dialog).getByRole('img', { name: /vista previa/i });
  expect(preview.classList.contains('eg-app-icon')).toBe(true);
  await waitFor(() => expect(preview.querySelector('img')?.getAttribute('src')).toBe(icon.preview));
  expect(preview.querySelector('img')?.getAttribute('alt')).toBe('');
  fireEvent.click(within(dialog).getByRole('button', { name: 'Quitar' }));
  expect(within(dialog).getByRole('img', { name: /vista previa/i }).textContent).toContain('M');
  fireEvent.click(within(dialog).getByRole('button', { name: 'Elegir icono…' }));
  await waitFor(() =>
    expect(
      within(dialog)
        .getByRole('img', { name: /vista previa/i })
        .querySelector('img'),
    ).toBeTruthy(),
  );
  fireEvent.click(within(dialog).getByRole('button', { name: 'Añadir' }));
  await waitFor(() => expect(bridge.invoke).toHaveBeenCalledWith('local_app_create', { token: executable.token, name: 'My Paint', iconToken: icon.token }));
  expect(await screen.findByText('My Paint')).toBeTruthy();
  expect(screen.getByText('Puede existir otra app con el mismo nombre o ejecutable.')).toBeTruthy();
  expect(apps).toHaveLength(1);
});

it('shows the uppercase initial when the selected preview image fails', async () => {
  failedSources.add(icon.preview);
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  fireEvent.change(within(dialog).getByRole('textbox', { name: 'Nombre' }), { target: { value: ' editor' } });
  fireEvent.click(within(dialog).getByRole('button', { name: 'Elegir icono…' }));
  const preview = within(dialog).getByRole('img', { name: /vista previa/i });
  await waitFor(() => expect(images.some((image) => image.getAttribute('src') === icon.preview)).toBe(true));
  expect(preview.classList.contains('eg-app-icon')).toBe(true);
  expect(preview.textContent).toBe('E');
  expect(preview.querySelector('img')).toBeNull();
  expect(apps).toEqual([]);
});

it('keeps the selected icon and app unchanged on native picker cancellation or invalid icon', async () => {
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  cancelled = 'local_app_pick_icon_file';
  fireEvent.click(within(dialog).getByRole('button', { name: 'Elegir icono…' }));
  await waitFor(() => expect(bridge.invoke).toHaveBeenCalledWith('local_app_pick_icon_file'));
  failures.local_app_pick_icon_file = 'nexo.local.invalidIcon';
  fireEvent.click(within(dialog).getByRole('button', { name: 'Elegir icono…' }));
  const alert = await within(dialog).findByRole('alert');
  expect(alert.textContent).toBe('El icono seleccionado no es válido.');
  expect(alert.classList.contains('eg-notice')).toBe(true);
  expect(alert.dataset.size).toBe('sm');
  expect(within(dialog).getByRole('img', { name: /vista previa/i }).textContent).toContain('P');
  expect(apps).toEqual([]);
});

it('adds a protocol ID through the create command and preserves the selection after invalid input', async () => {
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  const input = within(dialog).getByRole('textbox', { name: 'ID de protocolo (opcional)' }) as HTMLInputElement;
  const add = within(dialog).getByRole('button', { name: 'Añadir' }) as HTMLButtonElement;
  expect(input.required).toBe(false);
  expect(input.value).toBe('');

  failures.local_app_create = 'nexo.local.invalidProtocolId';
  fireEvent.change(input, { target: { value: 'Paint' } });
  fireEvent.click(add);
  expect((await within(dialog).findByRole('alert')).textContent).toBe(
    'El ID de protocolo debe tener entre 1 y 128 caracteres y solo puede contener letras minúsculas (a–z), números y guiones.',
  );
  expect(bridge.invoke).toHaveBeenLastCalledWith('local_app_create', { token: executable.token, name: 'Paint', protocolId: 'Paint' });
  expect(apps).toEqual([]);
  expect(add.disabled).toBe(false);
  expect(input.value).toBe('Paint');

  delete failures.local_app_create;
  fireEvent.change(input, { target: { value: 'paint-app' } });
  fireEvent.click(add);
  await screen.findByText('Paint');
  expect(screen.queryByRole('dialog')).toBeNull();
  expect(bridge.invoke).toHaveBeenCalledWith('local_app_create', { token: executable.token, name: 'Paint', protocolId: 'paint-app' });
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint', executable: executable.path, icon: null, protocolId: 'paint-app' }]);
  expect(bridge.invoke.mock.calls.filter(([command]) => command === 'local_app_pick_executable')).toEqual([['local_app_pick_executable']]);
  expect(bridge.invoke).not.toHaveBeenCalledWith('save_settings', expect.anything());
});

it('prefills, edits, and clears a stored protocol ID through the update command', async () => {
  apps = [{ id: 'manual-1', name: 'Paint', protocolId: 'old-id' }];
  await openSettings('en');
  const label = 'Protocol ID (optional)';
  const edit = async () => {
    fireEvent.click(await screen.findByRole('button', { name: 'Rename Paint' }));
    return screen.getByRole('textbox', { name: label }) as HTMLInputElement;
  };

  let input = await edit();
  expect(input.value).toBe('old-id');
  failures.local_app_update = 'nexo.local.invalidProtocolId';
  fireEvent.change(input, { target: { value: 'bad_id' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save name of Paint' }));
  expect((await screen.findByRole('alert')).textContent).toBe(
    'The protocol ID must be 1–128 characters and contain only lowercase letters (a–z), digits, or hyphens.',
  );
  expect(bridge.invoke).toHaveBeenLastCalledWith('local_app_update', { id: 'manual-1', name: 'Paint', protocolId: 'bad_id' });
  expect(input.value).toBe('bad_id');
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint', protocolId: 'old-id' }]);

  delete failures.local_app_update;
  fireEvent.change(input, { target: { value: 'new-id' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save name of Paint' }));
  await waitFor(() => expect(screen.queryByRole('textbox', { name: label })).toBeNull());
  expect(screen.queryByRole('alert')).toBeNull();
  expect(bridge.invoke).toHaveBeenCalledWith('local_app_update', { id: 'manual-1', name: 'Paint', protocolId: 'new-id' });
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint', protocolId: 'new-id' }]);

  input = await edit();
  expect(input.value).toBe('new-id');
  fireEvent.change(input, { target: { value: '' } });
  fireEvent.click(screen.getByRole('button', { name: 'Save name of Paint' }));
  await waitFor(() => expect(screen.queryByRole('textbox', { name: label })).toBeNull());
  expect(bridge.invoke).toHaveBeenCalledWith('local_app_update', { id: 'manual-1', name: 'Paint' });
  expect(apps).toEqual([{ id: 'manual-1', name: 'Paint' }]);
  expect((await edit()).value).toBe('');
  expect(bridge.invoke).not.toHaveBeenCalledWith('save_settings', expect.anything());
});

it('shows save failures as compact alerts without creating an app', async () => {
  const { dialog } = await openDialog();
  await selectExecutable(dialog);
  failures.local_app_create = 'nexo.local.invalidName';
  fireEvent.click(within(dialog).getByRole('button', { name: 'Añadir' }));
  const alert = await within(dialog).findByRole('alert');
  expect(alert.textContent).toBe('Introduce un nombre válido.');
  expect(alert.classList.contains('eg-notice')).toBe(true);
  expect(alert.dataset.size).toBe('sm');
  expect(apps).toEqual([]);
});

it('shows failed selection cleanup as a compact alert', async () => {
  const { dialog } = await openDialog();
  failures.local_app_cancel_selection = 'nexo.local.refused';
  fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toBe('No se puede usar esta ruta o los datos han cambiado; vuelve a intentar.');
  expect(alert.classList.contains('eg-notice')).toBe(true);
  expect(alert.dataset.size).toBe('sm');
  expect(apps).toEqual([]);
});

it.each(['cancel', 'escape', 'close'] as const)('closes with %s, revokes the selection, restores focus and changes nothing', async (method) => {
  const { dialog, trigger } = await openDialog();
  await selectExecutable(dialog);
  fireEvent.change(within(dialog).getByRole('textbox', { name: 'Nombre' }), { target: { value: 'Unsaved' } });
  if (method === 'cancel') fireEvent.click(within(dialog).getByRole('button', { name: 'Cancelar' }));
  if (method === 'close') fireEvent.click(within(dialog).getByRole('button', { name: 'Cerrar diálogo' }));
  if (method === 'escape') fireEvent.keyDown(document, { key: 'Escape', code: 'Escape' });
  await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Añadir app local' })).toBeNull());
  await waitFor(() => expect(document.activeElement).toBe(trigger));
  expect(bridge.invoke).toHaveBeenCalledWith('local_app_cancel_selection');
  expect(bridge.invoke).not.toHaveBeenCalledWith('local_app_create', expect.anything());
  expect(apps).toEqual([]);
});

it('traps focus and provides English dialog labels', async () => {
  const { dialog, trigger } = await openDialog('en');
  expect(within(dialog).getByRole('textbox', { name: 'Executable' })).toBeTruthy();
  expect(within(dialog).getByRole('textbox', { name: 'Name' })).toBeTruthy();
  trigger.focus();
  await waitFor(() => expect(dialog.contains(document.activeElement)).toBe(true));
  fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  await waitFor(() => expect(document.activeElement).toBe(trigger));
});
