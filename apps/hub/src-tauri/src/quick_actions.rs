use crate::{config, position::WorkArea};
use std::{sync::Mutex, time::Duration};
use tauri::{
    App, AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow,
    WebviewWindowBuilder, ipc::Invoke, plugin::TauriPlugin, utils::config::WindowConfig,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

pub(crate) const LABEL: &str = "quick-actions";
const INVALID: &str = "nexo.quickActions.invalid";
const TAKEN: &str = "nexo.quickActions.taken";
const UNAUTHORIZED: &str = "Ventana no autorizada";
const MAX_SHORTCUT_CHARS: usize = 64;
// Longer than the full reversed exit animation (ring 260 ms after a 140 ms overlap, about 400 ms).
const CLOSE_TIMEOUT: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Press,
    Hold,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Binding {
    shortcut: Shortcut,
    mode: Mode,
}

impl Binding {
    fn parse(shortcut: &str, mode: &str) -> Result<Option<Self>, &'static str> {
        let mode = match mode {
            "press" => Mode::Press,
            "hold" => Mode::Hold,
            _ => return Err(INVALID),
        };
        if shortcut.is_empty() {
            return Ok(None);
        }
        if shortcut.chars().take(MAX_SHORTCUT_CHARS + 1).count() > MAX_SHORTCUT_CHARS {
            return Err(INVALID);
        }
        let shortcut = shortcut.parse().map_err(|_| INVALID)?;
        Ok(Some(Self { shortcut, mode }))
    }

    fn gesture(self, shortcut: Shortcut, state: ShortcutState, visible: bool) -> Option<Gesture> {
        if self.shortcut != shortcut {
            return None;
        }
        match (self.mode, state, visible) {
            (mode, ShortcutState::Pressed, false) => Some(Gesture::Open(mode)),
            (Mode::Press, ShortcutState::Pressed, true) => Some(Gesture::Hide),
            (Mode::Hold, ShortcutState::Released, true) => Some(Gesture::Release),
            _ => None,
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
enum Gesture {
    Open(Mode),
    Hide,
    Release,
}

#[derive(Default)]
pub(crate) struct Registration(Mutex<Option<Binding>>);

#[derive(Default)]
pub(crate) struct CloseState(Mutex<CloseFlow>);

#[derive(Default)]
enum WidgetPhase {
    #[default]
    Hidden,
    Open,
    Closing {
        settings: bool,
    },
}

#[derive(Default)]
struct CloseFlow {
    generation: u64,
    phase: WidgetPhase,
    #[cfg(any(windows, test))]
    keep_action_visible: bool,
}

impl CloseFlow {
    fn opened(&mut self) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.phase = WidgetPhase::Open;
        #[cfg(any(windows, test))]
        {
            self.keep_action_visible = false;
        }
        self.generation
    }

    #[cfg(any(windows, test))]
    fn allows_clip(&self, generation: u64) -> bool {
        generation == self.generation && matches!(self.phase, WidgetPhase::Open)
    }

    #[cfg(any(windows, test))]
    fn begin_action_feedback(&mut self, generation: u64) -> bool {
        if !self.allows_clip(generation) {
            return false;
        }
        self.keep_action_visible = true;
        true
    }

    #[cfg(any(windows, test))]
    fn skip_action_blur(&mut self) -> bool {
        // A launched app or its action can take focus before reporting back.
        // Spare that blur once; explicit dismissal and subsequent blurs still close.
        matches!(self.phase, WidgetPhase::Open) && std::mem::take(&mut self.keep_action_visible)
    }

    fn request<E>(
        &mut self,
        generation: u64,
        settings: bool,
        emit: impl FnOnce(u64) -> Result<(), E>,
        schedule: impl FnOnce(u64, Duration),
    ) -> Result<(), E> {
        if generation != self.generation {
            return Ok(());
        }
        match &mut self.phase {
            WidgetPhase::Open => {
                self.phase = WidgetPhase::Closing { settings };
                // Even if event delivery fails, the watchdog owns the same close.
                schedule(generation, CLOSE_TIMEOUT);
                emit(generation)
            }
            WidgetPhase::Closing { settings: queued } => {
                *queued |= settings;
                Ok(())
            }
            WidgetPhase::Hidden => Ok(()),
        }
    }

    // Only the close acknowledgement or its watchdog can hide this opening.
    fn finish<E>(
        &mut self,
        generation: u64,
        hide: impl FnOnce() -> Result<(), E>,
    ) -> Result<Option<bool>, E> {
        let WidgetPhase::Closing { settings } = self.phase else {
            return Ok(None);
        };
        if generation != self.generation {
            return Ok(None);
        }
        hide()?;
        self.phase = WidgetPhase::Hidden;
        Ok(Some(settings))
    }
}

fn replace(
    active: &mut Option<Binding>,
    next: Option<Binding>,
    register: impl FnOnce(Shortcut) -> Result<(), &'static str>,
    mut unregister: impl FnMut(Shortcut) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    let previous_key = active.map(|binding| binding.shortcut);
    let next_key = next.map(|binding| binding.shortcut);
    if previous_key != next_key {
        // Keep the old binding live if another program already owns the new one.
        if let Some(shortcut) = next_key {
            register(shortcut)?;
        }
        if let Some(shortcut) = previous_key
            && let Err(error) = unregister(shortcut)
        {
            if let Some(shortcut) = next_key {
                unregister(shortcut)?;
            }
            return Err(error);
        }
    }
    *active = next;
    Ok(())
}

pub(crate) fn authorize(expected: &str, label: &str) -> Result<(), &'static str> {
    (label == expected).then_some(()).ok_or(UNAUTHORIZED)
}

fn allows_invoke(label: &str, command: &str) -> bool {
    match command {
        "quick_actions_apps" => matches!(label, "main" | LABEL),
        "set_surface_clip" => crate::window_clip::may_create_layer(label, false),
        "launch_quick_actions_app"
        | "run_quick_action"
        | "open_quick_actions_settings"
        | "request_close_quick_actions"
        | "hide_quick_actions" => label == LABEL,
        _ => {
            label != LABEL
                || matches!(
                    command,
                    "registry_snapshot"
                        | "activate_connected_menu_item"
                        | "show_connected_app"
                        | "backdrop_available"
                )
        }
    }
}

pub(crate) fn authorize_invoke(label: &str, command: &str) -> Result<(), &'static str> {
    allows_invoke(label, command)
        .then_some(())
        .ok_or(UNAUTHORIZED)
}

// Capabilities gate core/plugin IPC but not the hub's custom commands.
pub(crate) fn restrict_invokes(
    handle: impl Fn(Invoke) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    move |invoke| {
        if let Err(error) = authorize_invoke(
            invoke.message.webview_ref().window_ref().label(),
            invoke.message.command(),
        ) {
            invoke.resolver.reject(error);
            return true;
        }
        handle(invoke)
    }
}

fn registration_error(error: impl std::fmt::Display) -> &'static str {
    eprintln!("could not change Nexo quick-action registration: {error}");
    TAKEN
}

/// Apply the saved binding on the UI thread, after the plugin and widget are initialized.
pub fn register_saved(app: &AppHandle, shortcut: &str, mode: &str) -> Result<(), String> {
    let next = Binding::parse(shortcut, mode)?;
    let state = app.state::<Registration>();
    let mut active = state.0.lock().map_err(registration_error)?;
    let shortcuts = app.global_shortcut();
    replace(
        &mut active,
        next,
        |key| shortcuts.register(key).map_err(registration_error),
        |key| shortcuts.unregister(key).map_err(registration_error),
    )?;
    Ok(())
}

#[tauri::command]
pub(crate) async fn apply_quick_actions(
    window: WebviewWindow,
    shortcut: String,
    mode: String,
) -> Result<(), String> {
    authorize("main", window.label())?;
    let app = window.app_handle().clone();
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    window
        .run_on_main_thread(move || {
            let _ = tx.try_send(register_saved(&app, &shortcut, &mode));
        })
        .map_err(registration_error)?;
    rx.recv().await.ok_or(TAKEN.to_owned())?
}

fn on_ui(
    window: WebviewWindow,
    operation: impl FnOnce(&WebviewWindow) -> tauri::Result<()> + Send + 'static,
) -> Result<(), String> {
    authorize(LABEL, window.label())?;
    let target = window.clone();
    window
        .run_on_main_thread(move || {
            if let Err(error) = operation(&target) {
                eprintln!("could not close Nexo quick actions: {error}");
            }
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn request_close_quick_actions(
    window: WebviewWindow,
    generation: u64,
) -> Result<(), String> {
    on_ui(window, move |window| {
        request_close(window, Some(generation), false)
    })
}

#[tauri::command]
pub(crate) fn hide_quick_actions(window: WebviewWindow, generation: u64) -> Result<(), String> {
    on_ui(window, move |window| finish_close(window, generation))
}

#[tauri::command]
pub(crate) fn open_quick_actions_settings(
    window: WebviewWindow,
    generation: u64,
) -> Result<(), String> {
    on_ui(window, move |window| {
        request_close(window, Some(generation), true)
    })
}

#[derive(Clone, serde::Serialize)]
struct Cycle {
    generation: u64,
}

pub(crate) fn request_close(
    window: &WebviewWindow,
    generation: Option<u64>,
    settings: bool,
) -> tauri::Result<()> {
    let state = window.app_handle().state::<CloseState>();
    let Ok(mut flow) = state.0.try_lock() else {
        return Ok(());
    };
    let generation = generation.unwrap_or(flow.generation);
    flow.request(
        generation,
        settings,
        |generation| {
            // The desktop visual does not move with CSS; keep it off during exit.
            #[cfg(windows)]
            crate::windows_backdrop::hide(crate::window_clip::Target::QuickActions);
            window.emit_to(LABEL, "quick-actions-closing", Cycle { generation })
        },
        |generation, delay| schedule_close_timeout(window, generation, delay),
    )
}

#[cfg(windows)]
pub(crate) fn allows_surface_clip(app: &AppHandle, generation: u64) -> bool {
    app.state::<CloseState>()
        .0
        .try_lock()
        .is_ok_and(|flow| flow.allows_clip(generation))
}

#[cfg(windows)]
pub(crate) fn begin_action_feedback(app: &AppHandle, request_id: &str) -> bool {
    let Some(generation) = request_id
        .split_once(':')
        .and_then(|(generation, _)| generation.parse().ok())
    else {
        return false;
    };
    app.state::<CloseState>()
        .0
        .lock()
        .is_ok_and(|mut flow| flow.begin_action_feedback(generation))
}

#[cfg(windows)]
pub(crate) fn skip_action_blur(app: &AppHandle) -> bool {
    app.state::<CloseState>()
        .0
        .try_lock()
        .is_ok_and(|mut flow| flow.skip_action_blur())
}

fn schedule_close_timeout(window: &WebviewWindow, generation: u64, delay: Duration) {
    let window = window.clone();
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let target = window.clone();
        if let Err(error) = window.run_on_main_thread(move || {
            if let Err(error) = finish_close(&target, generation) {
                eprintln!("could not hide Nexo quick actions after close timeout: {error}");
            }
        }) {
            eprintln!("could not schedule Nexo quick-action close timeout: {error}");
        }
    });
}

fn finish_close(window: &WebviewWindow, generation: u64) -> tauri::Result<()> {
    let settings = {
        let state = window.app_handle().state::<CloseState>();
        let Ok(mut flow) = state.0.try_lock() else {
            return Ok(());
        };
        flow.finish(generation, || window.hide())?
    };
    if let Some(settings) = settings {
        let closed = emit_closed(window, generation);
        if settings {
            let app = window.app_handle();
            crate::show_flyout(app)?;
            app.emit_to(
                "main",
                "open-settings",
                serde_json::json!({"tab": "widget"}),
            )?;
        }
        closed?;
    }
    Ok(())
}

fn emit_closed(window: &WebviewWindow, generation: u64) -> tauri::Result<()> {
    window.emit_to(LABEL, "quick-actions-closed", Cycle { generation })
}

pub(crate) fn plugin() -> TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            let target = app.clone();
            let shortcut = *shortcut;
            // Windows dispatches release events from a worker. Perform both
            // gestures on the UI thread with the current registration.
            if let Err(error) = app.run_on_main_thread(move || {
                if let Err(error) = handle_shortcut(&target, shortcut, event) {
                    eprintln!("could not handle Nexo quick-action shortcut: {error}");
                }
            }) {
                eprintln!("could not schedule Nexo quick-action shortcut: {error}");
            }
        })
        .build()
}

fn handle_shortcut(app: &AppHandle, shortcut: Shortcut, event: ShortcutEvent) -> tauri::Result<()> {
    let state = app.state::<Registration>();
    let active = state.0.lock().ok().and_then(|binding| *binding);
    let (Some(active), Some(window)) = (active, app.get_webview_window(LABEL)) else {
        return Ok(());
    };

    match active.gesture(shortcut, event.state, window.is_visible()?) {
        Some(Gesture::Open(mode)) => open(app, &window, mode),
        Some(Gesture::Hide) => request_close(&window, None, false),
        Some(Gesture::Release) => {
            app.emit_to(LABEL, "quick-actions-release", serde_json::json!({}))
        }
        None => Ok(()),
    }
}

fn window_config(app: &AppHandle) -> tauri::Result<&WindowConfig> {
    app.config()
        .app
        .windows
        .iter()
        .find(|window| window.label == LABEL)
        .ok_or(tauri::Error::WindowNotFound)
}

pub(crate) fn build_window(app: &App) -> tauri::Result<()> {
    let builder = WebviewWindowBuilder::from_config(app, window_config(app.handle())?)?;
    #[cfg(windows)]
    let builder = builder.no_redirection_bitmap(true);
    let _window = builder.build()?;
    #[cfg(windows)]
    crate::configure_dwm_window(&_window);
    Ok(())
}

#[derive(Clone, serde::Serialize)]
struct Opened {
    mode: Mode,
    accent: String,
    language: String,
    scale: u8,
    opacity: u8,
    blur: u8,
    generation: u64,
    apps: Vec<config::QuickActionsApp>,
}

impl Opened {
    fn new(mode: Mode, settings: config::Settings, generation: u64) -> Self {
        Self {
            mode,
            accent: settings.accent,
            language: settings.language,
            scale: settings.quick_actions_scale,
            opacity: settings.opacity,
            blur: settings.blur,
            generation,
            apps: settings.quick_actions_apps,
        }
    }
}

pub(crate) fn saved_settings(app: &AppHandle) -> config::Settings {
    app.get_webview_window("main")
        .and_then(|main| config::get_settings(app.clone(), main, app.state()).ok())
        .map(|snapshot| snapshot.settings)
        .unwrap_or_default()
}

fn open(app: &AppHandle, window: &WebviewWindow, mode: Mode) -> tauri::Result<()> {
    let cursor = app.cursor_position()?;
    let Some(monitor) = app.monitor_from_point(cursor.x, cursor.y)? else {
        return Ok(());
    };
    let work = monitor.work_area();
    let config = window_config(app)?;
    let settings = saved_settings(app);
    let (position, size) = widget_bounds(
        &WorkArea {
            x: work.position.x,
            y: work.position.y,
            width: work.size.width,
            height: work.size.height,
        },
        cursor,
        LogicalSize::new(config.width, config.height),
        monitor.scale_factor(),
        settings.quick_actions_scale,
    );
    // Move first so the destination monitor's DPI transition happens before
    // applying the final physical size. Windows can adjust the origin on a DPI change.
    window.set_position(position)?;
    window.set_size(size)?;
    if window.outer_position()? != position {
        window.set_position(position)?;
    }

    let state = app.state::<CloseState>();
    let generation = state
        .0
        .lock()
        .map_err(|error| std::io::Error::other(error.to_string()))?
        .opened();
    // Reset the renderer before revealing the new opening.
    let result = app
        .emit_to(
            LABEL,
            "quick-actions-opened",
            Opened::new(mode, settings, generation),
        )
        .and_then(|()| window.show())
        .and_then(|()| window.set_focus());
    if result.is_err() {
        if let Ok(mut flow) = state.0.try_lock() {
            flow.phase = WidgetPhase::Hidden;
        }
        let _ = window.hide();
        let _ = emit_closed(window, generation);
    }
    result
}

fn widget_bounds(
    area: &WorkArea,
    cursor: PhysicalPosition<f64>,
    size: LogicalSize<f64>,
    monitor_scale: f64,
    percent: u8,
) -> (PhysicalPosition<i32>, PhysicalSize<u32>) {
    let dpi = if monitor_scale.is_finite() && monitor_scale > 0.0 {
        monitor_scale
    } else {
        1.0
    };
    let scale = dpi * (f64::from(percent) / 100.0);
    let width = ((size.width * scale).round() as u32).max(1).min(area.width);
    let height = ((size.height * scale).round() as u32)
        .max(1)
        .min(area.height);
    let center = |pointer: f64, start: i32, available: u32, length: u32| {
        let origin = pointer - f64::from(length) / 2.0;
        let end = f64::from(start) + f64::from(available - length);
        origin.round().clamp(f64::from(start), end) as i32
    };
    (
        PhysicalPosition::new(
            center(cursor.x, area.x, area.width, width),
            center(cursor.y, area.y, area.height, height),
        ),
        PhysicalSize::new(width, height),
    )
}

#[cfg(test)]
#[path = "quick_actions_tests.rs"]
mod tests;
