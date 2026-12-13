// Synthetic, Spanish-language capture data. No installed apps or accounts are read.
const DIA = 86_400_000;

export const AJUSTES = {
  language: 'es',
  startWithWindows: false,
  showNewsOnOpen: true,
  hideLocalApps: false,
  accent: '#ff0036',
  compact: false,
  opacity: 85,
  blur: 24,
  quickActionsShortcut: '',
  quickActionsMode: 'press',
  quickActionsScale: 100,
  quickActionsApps: [],
  firstRunComplete: true,
  sources: [{ id: 'official', label: 'Catálogo oficial egdev', kind: 'official' }],
  newsVisit: null,
  localApps: [],
};

// What `quick_actions_apps` answers: installed catalog apps, local apps and connected apps, each in a state the list can
// show. `ahora` only places «Última vez vista» (the cached menu of a closed app) two days back.
export const appsMuestra = (ahora = Date.now()) => [
  // Connected right now: the live menu is the source of its actions.
  { id: 'notas-demo', name: 'Notas demo', source: 'catalog', connected: true, responsive: true, launchable: true,
    actions: [
      { id: 'nota-rapida', label: 'Nota rápida', icon: 'note', group: 'Crear' },
      { id: 'nueva-idea', label: 'Nueva idea', icon: 'idea', group: 'Crear' },
      { id: 'abrir-cuaderno', label: 'Abrir cuaderno', icon: 'open', group: 'Cuaderno' },
    ] },
  // A local app that is closed: the last menu it reported, kept in the cache.
  { id: 'tareas-demo', name: 'Tareas demo', source: 'local', connected: false, responsive: false, launchable: true,
    actions: [
      { id: 'anadir-tarea', label: 'Añadir tarea' },
      { id: 'ver-pendientes', label: 'Ver pendientes' },
      { id: 'marcar-hecha', label: 'Marcar como hecha' },
    ],
    seenAt: new Date(ahora - 2 * DIA - 3_600_000).toISOString() },
  // A catalog app that is closed but declares its actions (catalog v5), so they can be toggled before it ever connects.
  { id: 'reloj-demo', name: 'Reloj demo', source: 'catalog', connected: false, responsive: false, launchable: true,
    actions: [
      { id: 'iniciar-temporizador', label: 'Iniciar temporizador', icon: 'play' },
      { id: 'pausar-temporizador', label: 'Pausar temporizador', icon: 'pause' },
    ] },
  // A catalog app that was never opened and declares nothing: its actions are unknown.
  { id: 'diario-demo', name: 'Diario demo', source: 'catalog', connected: false, responsive: false, launchable: true, actions: null },
];

// What `registry_snapshot` answers: the apps connected to the hub with the menu they report. Only «Notas demo» is.
export const REGISTRO = {
  revision: 1,
  apps: [
    { app: { id: 'notas-demo', name: 'Notas demo', version: '1.0.0' }, capabilities: ['menu', 'show'], unified: true, responsive: true,
      generation: 1, menu_revision: 1,
      menu: [
        { id: 'nota-rapida', label: 'Nota rápida', icon: 'note', group: 'Crear', enabled: true },
        { id: 'nueva-idea', label: 'Nueva idea', icon: 'idea', group: 'Crear', enabled: true },
        { id: 'abrir-cuaderno', label: 'Abrir cuaderno', icon: 'open', group: 'Cuaderno', enabled: true },
      ] },
  ],
};

// Configuration of the bridge for one Tauri window: `main` is the hub, `quick-actions` the widget (same bundle).
export const config = (ventana, { ajustes = {}, ahora = Date.now() } = {}) => ({
  ventana,
  ajustes: { ...structuredClone(AJUSTES), ...structuredClone(ajustes) },
  apps: appsMuestra(ahora),
  registro: structuredClone(REGISTRO),
});
