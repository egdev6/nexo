// Capture flows for the built Nexo hub. The browser sees the real frontend and
// the capture-only bridge supplies the native settings, applications and events.
import { stat } from 'node:fs/promises';
import path from 'node:path';
import { instalarPuente } from './tauri-bridge.mjs';
import { appsMuestra, config } from './fixtures.mjs';
import { servirDirectorio } from './static-server.mjs';
import { encuadrar as elegirMarcos } from './crop-frames.mjs';

export async function arrancar({ raiz }) {
  const dist = path.join(raiz, 'apps', 'hub', 'dist');
  const index = await stat(path.join(dist, 'index.html')).catch(() => undefined);
  if (!index?.isFile()) throw new Error('Falta apps/hub/dist/index.html: la app de Nexo no se ha construido.');
  return servirDirectorio(dist);
}

// Settings are shot in a 520 px wide window: the real one is 600 px, but there a card is 560 px wide and the harness
// cannot cut it into legible vertical crops (≤ 500 px wide at ≥ 1.9×) without shredding every row. At 520 px the app's
// own layout gives cards of 480 px that fit whole. The window is tall so nothing scrolls and a clip never leaves it.
const ANCHO = 520;
const AJUSTES = { width: ANCHO, height: 2600 };
// The widget window as `tauri.conf.json` declares it (760 × 520); the ring is centred in it and the panel sits to its right.
const WIDGET = { width: 760, height: 520 };
// The part of the widget window that holds the ring (tiles included) and the tallest panel, plus a margin: no dead area.
const CLIP_WIDGET = { x: 232, y: 88, width: 528, height: 344 };
const MARGEN = 8;

const PANEL_ATAJO = 'role=region[name="Atajo y modo"]';
const PANEL_ESCALA = 'role=region[name="Escala"]';
const PANEL_APPS = 'role=region[name="Apps del widget"]';
const ATAJO = `${PANEL_ATAJO} >> role=button[name="Atajo"]`;
const MODO = `${PANEL_ATAJO} >> role=radiogroup[name="Modo"]`;
const GRABADOR = [ATAJO, `${PANEL_ATAJO} >> role=button[name="Quitar"]`, `${PANEL_ATAJO} >> kbd`,
  `${PANEL_ATAJO} >> text=/^Pulsa la combinación/`, `${PANEL_ATAJO} >> text="Sin atajo"`];
const VISTA_PREVIA = `${PANEL_ESCALA} >> .settings__widget-preview`;
const TAMANO = 'role=slider[name="Tamaño del widget"]';
const CONTADOR = `${PANEL_APPS} >> [role=status]`;
const fila = app => `${PANEL_APPS} >> li:has([aria-label="Mostrar ${app} en el widget"])`;
const interruptor = app => `role=switch[name="Mostrar ${app} en el widget"]`;
const interruptorAccion = accion => `role=switch[name="Mostrar «${accion}» en el widget"]`;
const PANEL_WIDGET = '.quick-actions-panel';
const PISTA_ANILLO = '.quick-actions-track';
const ficha = app => `.quick-actions-tile:has([aria-label^="${app}"])`;
const TESELAS = '.quick-actions-tile';
const NUCLEO = '.quick-actions-core';
const GRUPO_ESCALA = `${PANEL_ESCALA} >> .settings__widget-scale`; // the control and its preview, side by side
const CUERPO_APPS = [`${PANEL_APPS} >> text="Activa una app para elegir sus acciones. Las acciones nuevas se activan por defecto."`,
  `${PANEL_APPS} >> ul.settings__widget-apps`];

// Try crops in order. Settings cards provide context around small controls, while the
// recorder and mode crops focus on the controls. Keep the entire ring, including the
// selected tile and its glow; centre standalone switches under the capture pointer.
const margenes = [{ x: 36, y: 28 }, { x: 28, y: 20 }, { x: 20, y: 14 }, { x: 14, y: 10 }];
const ANILLO = [PISTA_ANILLO, TESELAS, `${TESELAS} >> role=menuitem`, NUCLEO];
const primerPlano = (de, margen) => ({ de, margen, ajustar: 'contenido', legible: true });
const ENCUADRES = {
  atajo: [primerPlano([`${PANEL_ATAJO} >> text="Atajo"`, ...GRABADOR], { x: 10, y: 8 }),
    primerPlano(GRABADOR, { x: 12, y: 9 }), primerPlano(GRABADOR, { x: 8, y: 6 })],
  modo: [12, 9, 7].map(y => primerPlano(MODO, { x: 10, y })),
  control: [{ de: GRUPO_ESCALA }, { de: PANEL_ESCALA }],
  lista: [{ de: PANEL_APPS }, { de: CUERPO_APPS }],
  filaNotas: [{ de: PANEL_APPS }, { de: CUERPO_APPS }],
  filaTareas: [{ de: [fila('Tareas demo'), interruptor('Tareas demo')], margen: { x: 12, y: 4 }, margenMinimo: 4 }],
  interruptorApp: app => margenes.map(margen => ({ de: interruptor(app), margen, centrado: true })),
  interruptorAccion: accion => margenes.map(margen => ({ de: interruptorAccion(accion), margen, centrado: true })),
  anillo: [10, 8, 16, 24].map(margen => ({ de: ANILLO, margen, margenMinimo: 8 })),
};
const marcosWidget = (page, clip, elementos) => encuadrar(page, clip, { ...elementos, anillo: ENCUADRES.anillo }, { clase: 'emision' });

// Opens one Tauri window of the app: `main` is the hub, `quick-actions` the widget (same bundle, other window label).
async function abrirVentana(ctx, S, ventana, viewport, opciones) {
  const page = await ctx.newPage();
  await page.setViewportSize(viewport);
  const errores = [];
  page.on('pageerror', e => errores.push(e.message));
  await page.addInitScript(instalarPuente, config(ventana, opciones));
  await page.goto(S.base + '/');
  return { page, errores };
}

// Screen-reader text with a zero paint area can have a wide text range even though no
// pixels are visible. Leave it out of capture geometry without relying on UI-library markup.
async function encuadrar(page, clip, elementos, opciones) {
  await page.evaluate(() => {
    for (const el of document.querySelectorAll('body *')) {
      if (!(el instanceof HTMLElement)) continue;
      const style = getComputedStyle(el);
      if (style.position !== 'absolute' && style.position !== 'fixed') continue;
      if (style.clip === 'rect(0px, 0px, 0px, 0px)' || style.clipPath === 'inset(50%)') el.style.display = 'none';
    }
  });
  return elegirMarcos(page, clip, elementos, opciones);
}

// Settings › Widget, as a user gets there: gear button, then the «Widget» tab.
async function abrirAjustesWidget(ctx, S, h) {
  const ventana = await abrirVentana(ctx, S, 'main', AJUSTES);
  const { page } = ventana;
  await page.getByRole('button', { name: 'Ajustes' }).click();
  await page.getByRole('tab', { name: 'Widget' }).click();
  await page.waitForSelector(PANEL_ATAJO);
  await page.evaluate(async () => { await document.fonts.ready; });
  await h.sleep(600);
  return ventana;
}

// The widget window as the native side opens it: it announces itself with `quick-actions-opened`, carrying the saved settings.
async function abrirWidget(page, h, primeraApp) {
  await page.waitForFunction(() => window.__nexoCaptura.escuchas().includes('quick-actions-opened'));
  await page.evaluate(() => {
    const a = window.__nexoCaptura.ajustes();
    window.__nexoCaptura.emitir('quick-actions-opened', { generation: 1, mode: a.quickActionsMode, accent: a.accent, language: a.language,
      scale: a.quickActionsScale, blur: a.blur, opacity: a.opacity, apps: a.quickActionsApps });
  });
  await page.waitForSelector('.quick-actions[data-motion="open"]', { timeout: 10000 });
  await page.waitForSelector(primeraApp ? `[role=menu][aria-label="Acciones de ${primeraApp}"]` : 'role=button[name="Configurar el widget"]');
  await page.evaluate(async () => { await document.fonts.ready; });
  await h.sleep(600);
}

const caja = async (page, selector) => {
  const box = await page.locator(selector).first().boundingBox();
  if (!box) throw new Error(`sin caja para ${selector}`);
  return box;
};
// A clip as wide as the window, from the top of one element to the bottom of another (with a margin); `alto` fixes the
// height so the before/after images of a flow have identical dimensions.
const franja = async (page, desde, hasta, alto) => {
  const a = await caja(page, desde), b = await caja(page, hasta);
  const y = Math.max(0, Math.floor(a.y) - MARGEN);
  return { x: 0, y, width: ANCHO, height: alto ?? Math.ceil(b.y + b.height) + MARGEN - y };
};
// Every element has to sit inside the fixed clip of its flow, with a margin: a state that outgrows it is an error here,
// not a silently cut capture.
async function dentro(page, h, clip, selectores) {
  for (const selector of selectores) {
    const b = await caja(page, selector);
    h.assert.ok(b.x - MARGEN / 2 >= clip.x && b.y - MARGEN / 2 >= clip.y && b.x + b.width + MARGEN / 2 <= clip.x + clip.width && b.y + b.height + MARGEN / 2 <= clip.y + clip.height,
      `«${selector}» no cabe en el recorte ${JSON.stringify(clip)}: ${JSON.stringify(b)}`);
  }
}
const quietarRaton = page => page.mouse.move(0, 0);
const sinFoco = page => page.evaluate(() => document.activeElement?.blur());
// What the app persisted through its own `save_settings` call (the bridge keeps it in memory).
const esperarAjuste = (page, clave, valor) => page.waitForFunction(([k, v]) => JSON.stringify(window.__nexoCaptura.ajustes()[k]) === JSON.stringify(v),
  [clave, valor], { timeout: 5000 });

// The bridge answered everything the app asked, and the page threw nothing.
async function comprobar(page, h, errores) {
  h.assert.deepEqual(await page.evaluate(() => window.__nexoCaptura.noSimulados()), [], 'la app ha llamado a comandos de Tauri que el puente no simula');
  h.assert.deepEqual(errores, [], 'errores no capturados en la página');
}

export const secciones = {
  async atajo(S, h) {
    const ctx = await h.contexto(S.base, AJUSTES);
    try {
      const { page, errores } = await abrirAjustesWidget(ctx, S, h);
      const rec = new h.Rec(page, 'atajo');
      const pantalla = 'ajustes.widget-atajo-y-modo';
      await quietarRaton(page);
      // From the section tabs (so «Widget» is seen selected) down to the end of the «Atajo y modo» card.
      const clip = await franja(page, 'role=tablist', PANEL_ATAJO);
      await rec.foto('atajo-1-sin-atajo', { clip, pantalla, accion: 'Abrir Ajustes › Widget', resultado: 'Atajo y modo muestra «Sin atajo» y el modo «Pulsar para abrir» elegido, cada uno con su pista',
        elementos: await encuadrar(page, clip, { atajo: ENCUADRES.atajo, modo: ENCUADRES.modo }), recortes: ['atajo', 'modo'] });
      await page.getByRole('button', { name: 'Atajo' }).click();
      await quietarRaton(page);
      await h.sleep(300);
      await rec.foto('atajo-2-grabando', { clip, pantalla, accion: 'Pulsar el botón del atajo para grabarlo', resultado: 'El grabador espera la combinación: «Pulsa la combinación…»',
        elementos: await encuadrar(page, clip, { atajo: ENCUADRES.atajo }), recortes: ['atajo'] });
      await page.keyboard.press('Control+Alt+Space');
      // The app saved the shortcut and asked the native side to register it (here nothing is registered: see no_cubierto).
      await esperarAjuste(page, 'quickActionsShortcut', 'Ctrl+Alt+Space');
      await h.sleep(500);
      await rec.foto('atajo-3-capturado', { clip, pantalla, accion: 'Pulsar la combinación Ctrl + Alt + Espacio', resultado: 'El atajo queda grabado: teclas «Ctrl», «Alt» y «Space» y el botón «Quitar»',
        elementos: await encuadrar(page, clip, { atajo: ENCUADRES.atajo, quitar: 'role=button[name="Quitar"]', modo: ENCUADRES.modo }),
        recortes: ['atajo', 'modo'] });
      await page.getByRole('radio', { name: 'Mantener y soltar' }).click();
      await esperarAjuste(page, 'quickActionsMode', 'hold');
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(400);
      await rec.foto('atajo-4-modo-mantener', { clip, pantalla, accion: 'Elegir el modo «Mantener y soltar»', resultado: '«Mantener y soltar» queda marcado; las pistas de los dos modos siguen visibles',
        elementos: await encuadrar(page, clip, { modo: ENCUADRES.modo }), recortes: ['modo'] });
      const aplicadas = (await page.evaluate(() => window.__nexoCaptura.llamadas())).filter(c => c.comando === 'apply_quick_actions').map(c => c.argumentos);
      h.assert.deepEqual(aplicadas.at(-1), { shortcut: 'Ctrl+Alt+Space', mode: 'hold' }, 'la app no ha pedido registrar el atajo grabado');
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },

  async apps(S, h) {
    const ctx = await h.contexto(S.base, AJUSTES);
    try {
      const { page, errores } = await abrirAjustesWidget(ctx, S, h);
      const rec = new h.Rec(page, 'apps');
      const pantalla = 'ajustes.widget-apps';
      await quietarRaton(page);
      // Tall enough for the state with «Notas demo» open (the first state leaves some card background below its list).
      const clip = await franja(page, PANEL_APPS, PANEL_APPS, 456);
      await rec.foto('apps-1-sin-activar', { clip, pantalla, accion: 'Bajar a «Apps del widget» en Ajustes › Widget', resultado: 'La lista de apps tiene todos los interruptores apagados: «0 de 4 activadas»',
        elementos: await encuadrar(page, clip, { lista: ENCUADRES.lista, contador: CONTADOR, interruptorNotas: ENCUADRES.interruptorApp('Notas demo') }), recortes: ['lista'] });
      await page.getByRole('switch', { name: 'Mostrar Notas demo en el widget' }).click();
      await page.waitForSelector(interruptorAccion('Nueva idea'));
      await esperarAjuste(page, 'quickActionsApps', [{ id: 'notas-demo', enabled: true, disabledActions: [] }]);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(700);
      await dentro(page, h, clip, [PANEL_APPS]);
      await rec.foto('apps-2-app-activada', { clip, pantalla, accion: 'Activar el interruptor de «Notas demo»', resultado: 'Aparece su menú con un interruptor por acción, todas activadas: «1 de 4 activadas»',
        elementos: await encuadrar(page, clip, { contador: CONTADOR, filaNotas: ENCUADRES.filaNotas, interruptorNuevaIdea: ENCUADRES.interruptorAccion('Nueva idea') }), recortes: ['filaNotas'] });
      await page.getByRole('switch', { name: 'Mostrar «Nueva idea» en el widget' }).click();
      await esperarAjuste(page, 'quickActionsApps', [{ id: 'notas-demo', enabled: true, disabledActions: ['nueva-idea'] }]);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(500);
      await rec.foto('apps-3-accion-desactivada', { clip, pantalla, accion: 'Apagar el interruptor de la acción «Nueva idea»', resultado: '«Nueva idea» queda fuera del widget; las otras acciones de «Notas demo» siguen activadas',
        elementos: await encuadrar(page, clip, { filaNotas: ENCUADRES.filaNotas, interruptorNuevaIdea: ENCUADRES.interruptorAccion('Nueva idea') }), recortes: ['filaNotas'] });
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },

  // The same card with the other two states an app can be in: closed with a remembered menu, and never opened.
  async 'apps-cerradas'(S, h) {
    const ctx = await h.contexto(S.base, AJUSTES);
    try {
      const { page, errores } = await abrirAjustesWidget(ctx, S, h);
      const rec = new h.Rec(page, 'apps-cerradas');
      const pantalla = 'ajustes.widget-apps';
      await quietarRaton(page);
      // Tall enough for the state with «Tareas demo» and «Diario demo» open.
      const clip = await franja(page, PANEL_APPS, PANEL_APPS, 548);
      await page.getByRole('switch', { name: 'Mostrar Tareas demo en el widget' }).click();
      await page.waitForSelector(interruptorAccion('Añadir tarea'));
      await esperarAjuste(page, 'quickActionsApps', [{ id: 'tareas-demo', enabled: true, disabledActions: [] }]);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(700);
      await dentro(page, h, clip, [PANEL_APPS]);
      await rec.foto('apps-4-app-cerrada', { clip, pantalla, accion: 'Activar el interruptor de «Tareas demo» (app cerrada)', resultado: 'Su menú recordado aparece con «Última vez vista: hace 2 días» y un interruptor por acción',
        elementos: await encuadrar(page, clip, { contador: CONTADOR, filaTareas: ENCUADRES.filaTareas, interruptorTareas: ENCUADRES.interruptorApp('Tareas demo') }), recortes: ['filaTareas'] });
      await page.getByRole('switch', { name: 'Mostrar Diario demo en el widget' }).click();
      await page.waitForSelector('text=Abre la app una vez para ver sus acciones.');
      await esperarAjuste(page, 'quickActionsApps', [{ id: 'tareas-demo', enabled: true, disabledActions: [] }, { id: 'diario-demo', enabled: true, disabledActions: [] }]);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(700);
      await dentro(page, h, clip, [PANEL_APPS]);
      await rec.foto('apps-5-app-sin-abrir', { clip, pantalla, accion: 'Activar el interruptor de «Diario demo» (app sin abrir)', resultado: 'Sin menú conocido: «Abre la app una vez para ver sus acciones.»',
        elementos: await encuadrar(page, clip, { contador: CONTADOR, filaDiario: fila('Diario demo'), interruptorDiario: ENCUADRES.interruptorApp('Diario demo') }), recortes: ['filaDiario'] });
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },

  async tamano(S, h) {
    const ctx = await h.contexto(S.base, AJUSTES);
    try {
      const { page, errores } = await abrirAjustesWidget(ctx, S, h);
      const rec = new h.Rec(page, 'tamano');
      const pantalla = 'ajustes.widget-tamano';
      await quietarRaton(page);
      const clip = await franja(page, PANEL_ESCALA, PANEL_ESCALA);
      // Drag the slider thumb past either end of the app's scale group.
      const arrastrar = async fin => {
        const pista = await caja(page, GRUPO_ESCALA), mango = await caja(page, TAMANO);
        const y = mango.y + mango.height / 2;
        await page.mouse.move(mango.x + mango.width / 2, y);
        await page.mouse.down();
        await page.mouse.move(fin === 'max' ? pista.x + pista.width + 30 : pista.x - 30, y, { steps: 8 });
        await page.mouse.up();
      };
      await rec.foto('tamano-1-100', { clip, pantalla, accion: 'Bajar a «Escala» en Ajustes › Widget', resultado: 'El control «Tamaño del widget» marca 100 % entre los extremos 75 % y 150 %, con la vista previa del anillo',
        elementos: await encuadrar(page, clip, { control: ENCUADRES.control, vistaPrevia: VISTA_PREVIA }), recortes: ['control'] });
      await arrastrar('max');
      await esperarAjuste(page, 'quickActionsScale', 150);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(400);
      await rec.foto('tamano-2-150', { clip, pantalla, accion: 'Arrastrar el control «Tamaño del widget» hasta el máximo', resultado: 'Marca «150 %» y la vista previa del anillo crece',
        elementos: await encuadrar(page, clip, { control: ENCUADRES.control, vistaPrevia: VISTA_PREVIA }) });
      await arrastrar('min');
      await esperarAjuste(page, 'quickActionsScale', 75);
      await sinFoco(page);
      await quietarRaton(page);
      await h.sleep(400);
      await rec.foto('tamano-3-75', { clip, pantalla, accion: 'Arrastrar el control «Tamaño del widget» hasta el mínimo', resultado: 'Marca «75 %» y la vista previa del anillo se encoge',
        elementos: await encuadrar(page, clip, { control: ENCUADRES.control, vistaPrevia: VISTA_PREVIA }) });
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },

  // The widget window with the four sample apps enabled (a user who already added them in Settings).
  async widget(S, h) {
    const ctx = await h.contexto(S.base, WIDGET);
    try {
      const apps = appsMuestra().map(({ id }) => ({ id, enabled: true, disabledActions: [] }));
      const { page, errores } = await abrirVentana(ctx, S, 'quick-actions', WIDGET, { ajustes: { quickActionsApps: apps } });
      const rec = new h.Rec(page, 'widget');
      const pantalla = 'widget.anillo-y-acciones';
      const clip = CLIP_WIDGET;
      await abrirWidget(page, h, 'Notas demo');
      const todas = ['Notas demo', 'Tareas demo', 'Reloj demo', 'Diario demo'].map(ficha);
      // «Notas demo» has the tallest panel: if it, the ring and every tile fit, so do the other states.
      await dentro(page, h, clip, [PISTA_ANILLO, PANEL_WIDGET, ...todas]);
      await page.mouse.move(2, 2);
      await rec.foto('widget-1-anillo', { clip, pantalla, accion: 'Pulsar el atajo del widget', resultado: 'El anillo muestra las apps activadas y el panel las acciones de «Notas demo» (conectada), agrupadas, con las teclas 1 a 3 y «Abrir Notas demo»',
        elementos: await marcosWidget(page, clip, { panel: PANEL_WIDGET, appNotas: ficha('Notas demo') }) });
      // Pointing at an action highlights it (in «Mantener y soltar» it runs when the shortcut is released).
      await page.getByRole('menuitem', { name: 'Nota rápida' }).hover();
      await h.sleep(400);
      await rec.foto('widget-2-accion-resaltada', { clip, pantalla, accion: 'Apuntar a la acción «Nota rápida»', resultado: 'La acción se resalta; en el modo «Mantener y soltar» se ejecutaría al soltar el atajo',
        elementos: await marcosWidget(page, clip, { panel: PANEL_WIDGET, accionNotaRapida: 'role=menuitem[name="Nota rápida"]' }) });
      await page.mouse.move(2, 2);
      await page.locator(ficha('Tareas demo')).click();
      await page.waitForSelector('[role=menu][aria-label="Acciones de Tareas demo"]');
      await page.mouse.move(2, 2);
      await h.sleep(500);
      await dentro(page, h, clip, [PANEL_WIDGET]);
      await rec.foto('widget-3-app-cerrada', { clip, pantalla, accion: 'Elegir la app «Tareas demo» en el anillo', resultado: 'Estado «Cerrada»: acciones recordadas y el botón «Abrir Tareas demo»',
        elementos: await marcosWidget(page, clip, { panel: PANEL_WIDGET, appTareas: ficha('Tareas demo') }) });
      // «Diario demo» has no known actions: choosing it with the keyboard only selects it (clicking would launch the app).
      await page.keyboard.press('ArrowRight');
      await page.keyboard.press('ArrowRight');
      await page.waitForSelector('text=Abre la app para ver sus acciones.');
      await h.sleep(500);
      await dentro(page, h, clip, [PANEL_WIDGET]);
      await rec.foto('widget-4-sin-acciones', { clip, pantalla, accion: 'Elegir la app «Diario demo» en el anillo con el teclado', resultado: '«Abre la app para ver sus acciones.» y el botón «Abrir Diario demo»',
        elementos: await marcosWidget(page, clip, { panel: PANEL_WIDGET, appDiario: ficha('Diario demo') }) });
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },

  async vacio(S, h) {
    const ctx = await h.contexto(S.base, WIDGET);
    try {
      const { page, errores } = await abrirVentana(ctx, S, 'quick-actions', WIDGET);
      const rec = new h.Rec(page, 'vacio');
      await abrirWidget(page, h, null);
      await dentro(page, h, CLIP_WIDGET, [PISTA_ANILLO, PANEL_WIDGET]);
      await page.mouse.move(2, 2);
      await rec.foto('vacio-1-widget-vacio', { clip: CLIP_WIDGET, pantalla: 'widget.vacio', accion: 'Pulsar el atajo del widget sin ninguna app activada', resultado: '«Widget vacío»: «Añade apps para acceder a sus acciones desde el anillo.» y el botón «Configurar el widget»',
        elementos: await marcosWidget(page, CLIP_WIDGET, { panel: PANEL_WIDGET, configurar: 'role=button[name="Configurar el widget"]' }) });
      await comprobar(page, h, errores);
    } finally {
      await ctx.close();
    }
  },
};
