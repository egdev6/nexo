//! Rust owns the fixed config path; no frontend filesystem capability is required.
//! A synthetic v0 is the same flat object without `version` (or with version 0).
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, Manager, State, WebviewWindow};

const VERSION: u64 = 4;
#[cfg(any(windows, test))]
const PRIVATE_SOURCES_KEY: &str = "privateSources";
const MAX_QUICK_ACTIONS_ENTRIES: usize = 64;
const MAX_QUICK_ACTIONS_ID_CHARS: usize = 128;
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub label: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NewsVisit {
    pub last_visit_at: String,
    pub seen_keys: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalApp {
    pub id: String,
    pub name: String,
    pub executable: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(
        default,
        deserialize_with = "local_protocol_id_from_config",
        skip_serializing_if = "Option::is_none"
    )]
    pub protocol_id: Option<String>,
}

pub(crate) fn valid_local_protocol_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn local_protocol_id_from_config<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    // A bad optional association must not hide an otherwise valid executable.
    Ok(Value::deserialize(deserializer)?
        .as_str()
        .filter(|id| valid_local_protocol_id(id))
        .map(str::to_owned))
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct QuickActionsApp {
    pub id: String,
    pub enabled: bool,
    pub disabled_actions: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub language: String,
    pub start_with_windows: bool,
    pub show_news_on_open: bool,
    #[serde(default)]
    pub hide_local_apps: bool,
    pub accent: String,
    pub compact: bool,
    pub opacity: u8,
    pub blur: u8,
    #[serde(default)]
    pub quick_actions_shortcut: String,
    #[serde(default = "default_quick_actions_mode")]
    pub quick_actions_mode: String,
    #[serde(default = "default_quick_actions_scale")]
    pub quick_actions_scale: u8,
    #[serde(default)]
    pub quick_actions_apps: Vec<QuickActionsApp>,
    pub first_run_complete: bool,
    pub sources: Vec<Source>,
    pub news_visit: Option<NewsVisit>,
    pub local_apps: Vec<LocalApp>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "es".into(),
            start_with_windows: false,
            show_news_on_open: true,
            hide_local_apps: false,
            accent: "#ff0036".into(),
            compact: false,
            opacity: 85,
            blur: 24,
            quick_actions_shortcut: String::new(),
            quick_actions_mode: default_quick_actions_mode(),
            quick_actions_scale: default_quick_actions_scale(),
            quick_actions_apps: Vec::new(),
            first_run_complete: false,
            news_visit: None,
            local_apps: Vec::new(),
            sources: vec![Source {
                id: "official".into(),
                label: "Catálogo oficial egdev".into(),
                kind: "official".into(),
                location: None,
            }],
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    pub language: Option<String>,
    pub start_with_windows: Option<bool>,
    pub show_news_on_open: Option<bool>,
    pub hide_local_apps: Option<bool>,
    pub accent: Option<String>,
    pub compact: Option<bool>,
    pub opacity: Option<i64>,
    pub blur: Option<i64>,
    #[serde(deserialize_with = "string_patch")]
    pub quick_actions_shortcut: Option<String>,
    #[serde(deserialize_with = "string_patch")]
    pub quick_actions_mode: Option<String>,
    pub quick_actions_scale: Option<f64>,
    #[serde(deserialize_with = "quick_actions_apps_patch")]
    pub quick_actions_apps: Option<Vec<QuickActionsApp>>,
    pub first_run_complete: Option<bool>,
    pub sources: Option<Vec<Source>>,
    pub news_visit: Option<NewsVisit>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileState {
    Missing,
    Ready,
    Corrupt,
    Unreadable,
    Future,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub settings: Settings,
    pub state: FileState,
}

#[derive(Clone)]
pub struct Store {
    path: PathBuf,
}

fn string_patch<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    Ok(match Value::deserialize(deserializer)? {
        Value::String(value) => Some(value),
        _ => None,
    })
}

fn default_quick_actions_mode() -> String {
    "press".into()
}

fn default_quick_actions_scale() -> u8 {
    100
}

fn sanitize_quick_actions_scale(raw: f64) -> u8 {
    (raw.clamp(75.0, 150.0) / 5.0).round() as u8 * 5
}

fn quick_actions_id(value: &Value) -> Option<&str> {
    let id = value.as_str()?;
    (!id.trim().is_empty() && id.chars().count() <= MAX_QUICK_ACTIONS_ID_CHARS).then_some(id)
}

fn sanitize_quick_actions_apps(raw: &[Value]) -> Vec<QuickActionsApp> {
    let mut ids = HashSet::new();
    raw.iter()
        .filter_map(|value| {
            let id = quick_actions_id(value.get("id")?)?;
            let enabled = value.get("enabled")?.as_bool()?;
            let actions = value.get("disabledActions")?.as_array()?;
            if !ids.insert(id) {
                return None;
            }
            let mut action_ids = HashSet::new();
            Some(QuickActionsApp {
                id: id.into(),
                enabled,
                disabled_actions: actions
                    .iter()
                    .filter_map(quick_actions_id)
                    .filter(|id| action_ids.insert(*id))
                    .take(MAX_QUICK_ACTIONS_ENTRIES)
                    .map(str::to_owned)
                    .collect(),
            })
        })
        .take(MAX_QUICK_ACTIONS_ENTRIES)
        .collect()
}

fn quick_actions_apps_patch<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<QuickActionsApp>>, D::Error> {
    Option::<Vec<Value>>::deserialize(deserializer)
        .map(|apps| apps.as_deref().map(sanitize_quick_actions_apps))
}

fn sanitize_shortcut(raw: &str) -> Option<String> {
    let shortcut = raw.trim();
    (shortcut.chars().count() <= 64).then(|| shortcut.to_owned())
}

fn sanitize_quick_actions_mode(raw: &str) -> Option<String> {
    matches!(raw, "press" | "hold").then(|| raw.to_owned())
}

fn normalize_hex(raw: &str) -> Option<String> {
    let hex = raw.trim().trim_start_matches('#');
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        3 => Some(format!(
            "#{}",
            hex.chars()
                .flat_map(|c| [c, c])
                .collect::<String>()
                .to_ascii_lowercase()
        )),
        6 => Some(format!("#{}", hex.to_ascii_lowercase())),
        _ => None,
    }
}

fn sanitize_sources(raw: &Value, fallback: Vec<Source>) -> Vec<Source> {
    let Some(values) = raw.as_array() else {
        return fallback;
    };
    let mut result = Vec::new();
    for value in values {
        let Ok(source) = serde_json::from_value::<Source>(value.clone()) else {
            continue;
        };
        if source.id.trim().is_empty()
            || source.label.trim().is_empty()
            || source.kind != "official"
            || result.iter().any(|old: &Source| old.id == source.id)
        {
            continue;
        }
        result.push(source);
    }
    result
}

fn sanitize_local_apps(raw: &Value) -> Vec<LocalApp> {
    let mut result = Vec::new();
    for value in raw.as_array().into_iter().flatten() {
        let Ok(app) = serde_json::from_value::<LocalApp>(value.clone()) else {
            continue;
        };
        if app.id.trim().is_empty()
            || app.name.trim().is_empty()
            || app.executable.trim().is_empty()
            || result.iter().any(|old: &LocalApp| old.id == app.id)
        {
            continue;
        }
        result.push(app);
    }
    result
}

fn settings_from(map: &Map<String, Value>) -> Settings {
    let mut settings = Settings::default();
    if let Some(s) = map.get("language").and_then(Value::as_str) {
        let normalized = s.trim().to_ascii_lowercase();
        if matches!(normalized.as_str(), "es" | "en") {
            settings.language = normalized;
        }
    }
    if let Some(v) = map.get("startWithWindows").and_then(Value::as_bool) {
        settings.start_with_windows = v;
    }
    if let Some(v) = map.get("showNewsOnOpen").and_then(Value::as_bool) {
        settings.show_news_on_open = v;
    }
    if let Some(v) = map.get("hideLocalApps").and_then(Value::as_bool) {
        settings.hide_local_apps = v;
    }
    if let Some(v) = map
        .get("accent")
        .and_then(Value::as_str)
        .and_then(normalize_hex)
    {
        settings.accent = v;
    }
    if let Some(v) = map.get("compact").and_then(Value::as_bool) {
        settings.compact = v;
    }
    if let Some(v) = map.get("firstRunComplete").and_then(Value::as_bool) {
        settings.first_run_complete = v;
    }
    if let Some(v) = map
        .get("opacity")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
    {
        settings.opacity = v.clamp(0.0, 100.0).round() as u8;
    }
    if let Some(v) = map
        .get("blur")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
    {
        settings.blur = v.clamp(0.0, 40.0).round() as u8;
    }
    if let Some(v) = map.get("sources") {
        settings.sources = sanitize_sources(v, settings.sources);
    }
    // Additive widget preferences have defaults; no migration is needed.
    if let Some(v) = map
        .get("quickActionsShortcut")
        .and_then(Value::as_str)
        .and_then(sanitize_shortcut)
    {
        settings.quick_actions_shortcut = v;
    }
    if let Some(v) = map
        .get("quickActionsMode")
        .and_then(Value::as_str)
        .and_then(sanitize_quick_actions_mode)
    {
        settings.quick_actions_mode = v;
    }
    if let Some(v) = map.get("quickActionsScale").and_then(Value::as_f64) {
        settings.quick_actions_scale = sanitize_quick_actions_scale(v);
    }
    if let Some(v) = map.get("quickActionsApps").and_then(Value::as_array) {
        settings.quick_actions_apps = sanitize_quick_actions_apps(v);
    }
    let version = map.get("version").and_then(Value::as_u64).unwrap_or(0);
    if version >= 2 {
        settings.news_visit = map
            .get("newsVisit")
            .and_then(|value| serde_json::from_value(value.clone()).ok());
    }
    if version >= 3
        && let Some(value) = map.get("localApps")
    {
        settings.local_apps = sanitize_local_apps(value);
    }
    settings
}

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    fn document(&self) -> Result<Map<String, Value>, FileState> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error)
                if error.kind() == std::io::ErrorKind::NotFound
                    && fs::symlink_metadata(&self.path).is_err() =>
            {
                return Err(FileState::Missing);
            }
            Err(_) => return Err(FileState::Unreadable),
        };
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| FileState::Corrupt)?;
        let map = value.as_object().cloned().ok_or(FileState::Corrupt)?;
        let version = match map.get("version") {
            None => 0,
            Some(v) => v.as_u64().ok_or(FileState::Corrupt)?,
        };
        if version > VERSION {
            return Err(FileState::Future);
        }
        Ok(map)
    }

    pub fn read(&self) -> Snapshot {
        match self.document() {
            Ok(map) => Snapshot {
                settings: settings_from(&map),
                state: FileState::Ready,
            },
            Err(state) => Snapshot {
                settings: Settings::default(),
                state,
            },
        }
    }

    pub fn patch(&self, patch: Patch) -> Result<Settings, String> {
        self.patch_with(patch, |_, _| Ok(()))
            .map(|(settings, ())| settings)
    }

    fn patch_with<T>(
        &self,
        mut patch: Patch,
        change_local: impl FnOnce(&mut Map<String, Value>, &Settings) -> Result<T, String>,
    ) -> Result<(Settings, T), String> {
        let mut map = match self.document() {
            Ok(map) => map,
            Err(FileState::Missing) => Map::new(),
            Err(state) => return Err(save_state_error(state)),
        };
        if let Some(sources) = patch.sources.as_ref() {
            let previous = settings_from(&map).sources;
            let invalid_change = sources.iter().any(|source| {
                source.kind == "local"
                    || match previous.iter().find(|old| old.id == source.id) {
                        Some(old) => old.kind != source.kind || old.location != source.location,
                        None => source.location.is_some(),
                    }
            });
            if invalid_change {
                return Err("nexo.config.sourceSelectionRequired".into());
            }
        }
        let version = map.get("version").and_then(Value::as_u64).unwrap_or(0);
        // Neither a pre-v2 visit marker nor pre-v3 local records were owned by
        // Nexo. Never promote similarly named unknown fields into trusted data.
        if version < 2 {
            map.remove("newsVisit");
        }
        if version < 3 {
            map.remove("localApps");
        }
        // Local catalog bindings no longer belong to any settings version.
        map.remove("localBindings");
        // Source descriptors belong to #9 as well: preserve unrecognized per-source
        // metadata when a known descriptor survives a settings patch.
        let old_sources = map
            .get("sources")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        macro_rules! change {
            ($field:ident, $key:literal) => {
                if let Some(value) = patch.$field {
                    map.insert($key.into(), json!(value));
                }
            };
        }
        change!(language, "language");
        change!(start_with_windows, "startWithWindows");
        change!(show_news_on_open, "showNewsOnOpen");
        change!(hide_local_apps, "hideLocalApps");
        change!(accent, "accent");
        change!(compact, "compact");
        change!(opacity, "opacity");
        change!(blur, "blur");
        // Invalid shortcut edits must not overwrite previously saved values.
        patch.quick_actions_shortcut = patch
            .quick_actions_shortcut
            .as_deref()
            .and_then(sanitize_shortcut);
        patch.quick_actions_mode = patch
            .quick_actions_mode
            .as_deref()
            .and_then(sanitize_quick_actions_mode);
        change!(quick_actions_shortcut, "quickActionsShortcut");
        change!(quick_actions_mode, "quickActionsMode");
        change!(quick_actions_scale, "quickActionsScale");
        change!(quick_actions_apps, "quickActionsApps");
        change!(first_run_complete, "firstRunComplete");
        change!(sources, "sources");
        change!(news_visit, "newsVisit");
        map.insert("version".into(), json!(VERSION));
        let settings = settings_from(&map);
        let known = serde_json::to_value(&settings).map_err(|e| e.to_string())?;
        for (key, value) in known.as_object().expect("settings is an object") {
            // Generic settings patches cannot edit manual apps. Keep their
            // original representation, including unknown and rejected entries.
            if key == "localApps" && map.contains_key(key) {
                continue;
            }
            if key == "sources" {
                let merged = value
                    .as_array()
                    .expect("sources is an array")
                    .iter()
                    .map(|source| {
                        let fields = source.as_object().expect("source is an object");
                        let id = fields.get("id");
                        let mut entry = old_sources
                            .iter()
                            .find_map(|old| {
                                let old = old.as_object()?;
                                (old.get("id") == id && old.get("kind") == fields.get("kind"))
                                    .then(|| old.clone())
                            })
                            .unwrap_or_default();
                        for known_key in ["id", "label", "kind", "location"] {
                            entry.remove(known_key);
                        }
                        entry.extend(fields.clone());
                        Value::Object(entry)
                    })
                    .collect();
                map.insert(key.clone(), Value::Array(merged));
            } else {
                map.insert(key.clone(), value.clone());
            }
        }
        map.insert("version".into(), json!(VERSION));
        let result = change_local(&mut map, &settings)?;
        let settings = settings_from(&map);
        self.write_document(&map)?;
        Ok((settings, result))
    }

    #[cfg(any(windows, test))]
    pub(crate) fn mutate_local_apps<T>(
        &self,
        change: impl FnOnce(&mut Vec<Value>, &Settings) -> Result<T, String>,
    ) -> Result<T, String> {
        self.patch_with(Patch::default(), |map, settings| {
            let entries = map
                .entry("localApps")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or("nexo.local.refused")?;
            change(entries, settings)
        })
        .map(|(_, result)| result)
    }

    /// The raw `privateSources` array exactly as stored (docs/private-sources.md section 5).
    ///
    /// It is a sibling of `sources`, not a field of [`Settings`]: no generic save can read or
    /// change it, `Patch` rejects it as an unknown field and `patch_with` re-inserts only the
    /// keys of `Settings`. A missing file, key or a value that is not an array reads as empty; a
    /// corrupt, unreadable or newer file is an error, as for local apps. Nothing is written.
    #[cfg(any(windows, test))]
    pub(crate) fn private_sources_raw(&self) -> Result<Vec<Value>, String> {
        match self.document() {
            Ok(map) => Ok(map
                .get(PRIVATE_SOURCES_KEY)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()),
            Err(FileState::Missing) => Ok(Vec::new()),
            Err(state) => Err(save_state_error(state)),
        }
    }

    /// Change the raw `privateSources` array in the same read-modify-write as every config edit.
    ///
    /// The version stays 4 and every other key is kept as stored, so an older Nexo, which does not
    /// know the key, keeps it through its own saves. An array this version does not understand is
    /// refused rather than overwritten, and an `Err` from `change` writes nothing.
    #[cfg(any(windows, test))]
    pub(crate) fn mutate_private_sources<T>(
        &self,
        change: impl FnOnce(&mut Vec<Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.patch_with(Patch::default(), |map, _| {
            let entries = map
                .entry(PRIVATE_SOURCES_KEY)
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .ok_or("nexo.privateSource.refused")?;
            change(entries)
        })
        .map(|(_, result)| result)
    }

    #[cfg(any(windows, test))]
    pub(crate) fn local_settings(&self) -> Result<Settings, String> {
        match self.document() {
            Ok(map) => Ok(settings_from(&map)),
            Err(FileState::Missing) => Ok(Settings::default()),
            Err(state) => Err(save_state_error(state)),
        }
    }

    fn write_document(&self, map: &Map<String, Value>) -> Result<(), String> {
        let parent = self.path.parent().ok_or("Ruta de ajustes inválida")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        let temp = parent.join(format!(
            ".config.json.{}.{}.tmp",
            std::process::id(),
            TEMP_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let result = (|| -> Result<(), String> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|e| e.to_string())?;
            let bytes = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
            file.write_all(&bytes)
                .and_then(|()| file.sync_all())
                .map_err(|e| e.to_string())?;
            drop(file);
            fs::rename(&temp, &self.path).map_err(|e| e.to_string())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }

    pub fn recover(&self) -> Result<Settings, String> {
        match self.document() {
            Err(FileState::Corrupt | FileState::Unreadable) => {}
            _ => return Err("nexo.config.recoveryNotAllowed".into()),
        }
        let original = fs::read(&self.path).map_err(|e| e.to_string())?;
        let backup = self.path.with_file_name("config.json.bak");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(backup)
            .map_err(|e| e.to_string())?;
        file.write_all(&original)
            .and_then(|()| file.sync_all())
            .map_err(|e| e.to_string())?;
        drop(file);
        let settings = Settings::default();
        let mut map = serde_json::to_value(&settings)
            .map_err(|e| e.to_string())?
            .as_object()
            .cloned()
            .ok_or("Ajustes inválidos")?;
        map.insert("version".into(), json!(VERSION));
        self.write_document(&map)?;
        Ok(settings)
    }
}

fn save_state_error(state: FileState) -> String {
    match state {
        FileState::Corrupt => "nexo.config.save.corrupt",
        FileState::Unreadable => "nexo.config.save.unreadable",
        FileState::Future => "nexo.config.save.future",
        FileState::Missing | FileState::Ready => unreachable!(),
    }
    .into()
}

#[derive(Default)]
pub struct ConfigLock(Mutex<()>);

#[cfg(any(windows, test))]
impl ConfigLock {
    pub(crate) fn with_store<T>(
        &self,
        store: &Store,
        action: impl FnOnce(&Store) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = self.0.lock().map_err(|error| error.to_string())?;
        action(store)
    }
}

#[cfg(windows)]
pub(crate) fn with_locked_store<T>(
    app: &AppHandle,
    window: &WebviewWindow,
    action: impl FnOnce(&Store) -> Result<T, String>,
) -> Result<T, String> {
    app.state::<ConfigLock>()
        .with_store(&store(app, window)?, action)
}

pub(crate) fn store_locale(store: &Store) -> crate::i18n::Locale {
    crate::i18n::Locale::from_language(&store.read().settings.language)
}

/// Saved quick-actions binding as (shortcut, mode); defaults when unreadable.
pub(crate) fn store_quick_actions(store: &Store) -> (String, String) {
    let settings = store.read().settings;
    (settings.quick_actions_shortcut, settings.quick_actions_mode)
}

pub(crate) fn bootstrap_quick_actions(app: &AppHandle) -> (String, String) {
    let lock = app.state::<ConfigLock>();
    let Ok(_guard) = lock.0.lock() else {
        return (String::new(), "press".into());
    };
    let Ok(directory) = app.path().app_config_dir() else {
        return (String::new(), "press".into());
    };
    store_quick_actions(&Store::new(directory.join("config.json")))
}

pub(crate) fn bootstrap_locale(app: &AppHandle) -> crate::i18n::Locale {
    let lock = app.state::<ConfigLock>();
    let Ok(_guard) = lock.0.lock() else {
        return crate::i18n::Locale::Es;
    };
    let Ok(directory) = app.path().app_config_dir() else {
        return crate::i18n::Locale::Es;
    };
    store_locale(&Store::new(directory.join("config.json")))
}

pub(crate) fn store(app: &AppHandle, window: &WebviewWindow) -> Result<Store, String> {
    if window.label() != "main" {
        return Err("Ventana no autorizada".into());
    }
    Ok(Store::new(
        app.path()
            .app_config_dir()
            .map_err(|e| e.to_string())?
            .join("config.json"),
    ))
}

#[tauri::command]
pub fn get_settings(
    app: AppHandle,
    window: WebviewWindow,
    lock: State<'_, ConfigLock>,
) -> Result<Snapshot, String> {
    let _guard = lock.0.lock().map_err(|e| e.to_string())?;
    Ok(store(&app, &window)?.read())
}

#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    window: WebviewWindow,
    lock: State<'_, ConfigLock>,
    patch: Patch,
) -> Result<Settings, String> {
    let _guard = lock.0.lock().map_err(|e| e.to_string())?;
    store(&app, &window)?.patch(patch)
}

#[tauri::command]
pub fn recover_settings(
    app: AppHandle,
    window: WebviewWindow,
    lock: State<'_, ConfigLock>,
) -> Result<Settings, String> {
    let _guard = lock.0.lock().map_err(|e| e.to_string())?;
    store(&app, &window)?.recover()
}

#[tauri::command]
pub fn quit_after_settings(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Ventana no autorizada".into());
    }
    // Windows must still coordinate the connected applications before exit.
    #[cfg(windows)]
    crate::runtime::handle_menu(&app, "quit");
    #[cfg(not(windows))]
    app.exit(0);
    Ok(())
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
