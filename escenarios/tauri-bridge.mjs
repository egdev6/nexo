// Tauri 2 substitute for the capture page. Playwright serialises this function, so it
// must not reference anything outside its body. The real bundle still draws and drives the UI.
export function instalarPuente({ ventana, ajustes, apps, registro }) {
  const copia = valor => valor === undefined ? undefined : JSON.parse(JSON.stringify(valor));
  const llamadas = [];
  const noSimulados = [];
  const callbacks = new Map();
  const escuchas = new Map();
  let siguiente = 1;
  let guardados = copia(ajustes);

  const manejadores = {
    get_settings: () => ({ settings: copia(guardados), state: 'ready' }),
    save_settings: ({ patch }) => {
      guardados = { ...guardados, ...copia(patch) };
      return copia(guardados);
    },
    apply_saved_language: () => null,
    // The browser neither registers global shortcuts nor applies the native backdrop.
    apply_quick_actions: () => null,
    quick_actions_apps: () => copia(apps),
    registry_snapshot: () => copia(registro),
    backdrop_available: () => false,
    get_flyout_state: () => ({ visible: true, sequence: 1, cycle: 1, at: new Date().toISOString() }),
    get_flyout_motion: () => ({ phase: 'open', generation: 1, sequence: 1 }),
    'plugin:autostart|is_enabled': () => guardados.startWithWindows,
    platform_key: () => null,
    read_catalog_v4_cache: () => null,
    write_catalog_cache: () => null,
    app_version: () => null,
    self_update_check: () => null,
    local_apps_list: () => [],
    private_source_list: () => [],
    private_catalog_apps: () => [],
    private_source_refresh: () => [],
  };

  function quitar(evento, id) {
    const ids = escuchas.get(evento);
    if (!ids) return;
    ids.delete(id);
    if (!ids.size) escuchas.delete(evento);
  }

  function emitir(evento, payload) {
    const ids = [...(escuchas.get(evento) ?? [])];
    for (const id of ids) internals.runCallback(id, { event: evento, id, payload: copia(payload) });
    return ids.length;
  }

  const internals = {
    metadata: {
      currentWindow: { label: ventana },
      currentWebview: { windowLabel: ventana, label: ventana },
    },
    callbacks,
    transformCallback(callback, once = false) {
      const id = siguiente++;
      callbacks.set(id, datos => {
        if (once) callbacks.delete(id);
        return callback?.(datos);
      });
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    runCallback(id, datos) {
      callbacks.get(id)?.(datos);
    },
    convertFileSrc(ruta, protocolo = 'asset') {
      return `${protocolo}://localhost/${encodeURIComponent(ruta)}`;
    },
    async invoke(comando, argumentos) {
      llamadas.push({ comando, argumentos: copia(argumentos) });
      if (comando === 'plugin:event|listen') {
        // The Tauri JS API uses the callback ID to unlisten.
        const { event, handler } = argumentos;
        if (!escuchas.has(event)) escuchas.set(event, new Set());
        escuchas.get(event).add(handler);
        return handler;
      }
      if (comando === 'plugin:event|unlisten') {
        quitar(argumentos.event, argumentos.eventId);
        return null;
      }
      if (comando === 'plugin:event|emit') {
        emitir(argumentos.event, argumentos.payload);
        return null;
      }
      if (Object.hasOwn(manejadores, comando)) return manejadores[comando](argumentos ?? {});
      noSimulados.push(comando);
      throw new Error(`Comando de Tauri no simulado en la captura: ${comando}`);
    },
  };

  window.isTauri = true;
  window.__TAURI_INTERNALS__ = internals;
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(evento, id) {
      quitar(evento, id);
      callbacks.delete(id);
    },
  };
  window.__nexoCaptura = {
    emitir,
    escuchas: () => [...escuchas.keys()],
    llamadas: () => copia(llamadas),
    noSimulados: () => [...noSimulados],
    ajustes: () => copia(guardados),
  };
}
