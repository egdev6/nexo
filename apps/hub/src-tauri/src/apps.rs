use crate::private_sources::effective::Effective;
use nexo_catalog::Catalog;

#[cfg(windows)]
pub(crate) mod windows;

mod running;

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn close_connected_app(
    app: tauri::AppHandle,
    id: String,
    hub: tauri::State<'_, crate::ipc::Hub>,
) -> Result<(), String> {
    let locale = crate::config::bootstrap_locale(&app);
    let hub = hub.inner().clone();
    let entry = hub
        .snapshot()
        .apps
        .into_iter()
        .find(|entry| entry.app.id == id)
        .filter(|entry| {
            entry.responsive
                && entry
                    .capabilities
                    .contains(&nexo_protocol::Capability::Quit)
        })
        .ok_or_else(|| crate::i18n::text(locale, "appCloseUnavailable").to_string())?;
    match crate::runtime::reason(hub.quit_responsive(&id, entry.generation).await) {
        Some(crate::ipc::NoticeOutcome::Refused { reason }) => {
            Err(reason.unwrap_or_else(|| crate::i18n::text(locale, "refused").to_owned()))
        }
        Some(crate::ipc::NoticeOutcome::Timeout) => {
            Err(crate::i18n::text(locale, "timeout").into())
        }
        Some(crate::ipc::NoticeOutcome::Unavailable) => {
            Err(crate::i18n::text(locale, "unavailable").into())
        }
        Some(crate::ipc::NoticeOutcome::Disconnected) => {
            Err(crate::i18n::text(locale, "disconnected").into())
        }
        None => Ok(()),
    }
}

/// Runs one item of the menu a connected app reported. The hub rechecks the
/// connection generation, the menu revision, the menu capability and that the item
/// is enabled before sending the protocol `action` message.
#[cfg(windows)]
#[tauri::command]
pub(crate) fn activate_connected_menu_item(
    app: tauri::AppHandle,
    id: String,
    generation: u64,
    menu_revision: u64,
    item_id: String,
    hub: tauri::State<'_, crate::ipc::Hub>,
) -> Result<(), String> {
    if hub.action(&id, generation, menu_revision, &item_id) {
        Ok(())
    } else {
        let locale = crate::config::bootstrap_locale(&app);
        Err(crate::i18n::text(locale, "unavailable").into())
    }
}

#[cfg(windows)]
#[tauri::command]
pub(crate) fn show_connected_app(
    window: tauri::WebviewWindow,
    id: String,
    generation: u64,
    hub: tauri::State<'_, crate::ipc::Hub>,
) -> Result<(), String> {
    use tauri::Manager;
    crate::quick_actions::authorize(crate::quick_actions::LABEL, window.label())?;
    if hub.show_responsive(&id, generation) {
        Ok(())
    } else {
        let locale = crate::config::bootstrap_locale(window.app_handle());
        Err(crate::i18n::text(locale, "unavailable").into())
    }
}

/// One app as the read-only paths match it against the registry: its id, its name and the
/// detection hint of its Windows entry. The official `CatalogApp` and the private apps both
/// narrow to this, so detection, open and the duplicate check do not care which source lists an
/// app.
#[derive(Clone, Copy)]
struct Listed<'a> {
    id: &'a str,
    name: &'a str,
    hint: Option<&'a nexo_catalog::WindowsDetection>,
}

/// The apps the read-only paths work over. The official [`Catalog`] is one, and it is what the
/// install and update path keeps using; the [`Effective`] catalog, official plus private
/// sources, is the other (docs/private-sources.md section 6).
trait Listing {
    fn listed(&self) -> Vec<Listed<'_>>;
}

impl Listing for Catalog {
    fn listed(&self) -> Vec<Listed<'_>> {
        self.apps
            .iter()
            .map(|app| Listed {
                id: &app.id,
                name: &app.name,
                hint: app.detection.as_ref().map(|detection| &detection.windows),
            })
            .collect()
    }
}

impl Listing for Effective {
    fn listed(&self) -> Vec<Listed<'_>> {
        self.apps
            .iter()
            .map(|app| Listed {
                id: &app.id,
                name: &app.name,
                hint: app.detection.as_ref().map(|detection| &detection.windows),
            })
            .collect()
    }
}

/// Project the cached wire document for one platform. The cache holds the last valid load,
/// which is a v5 document (with widget actions) or the v4 fallback; no platform hides every app.
#[cfg(any(windows, test))]
fn project_cached_catalog(text: &str, platform: Option<&str>) -> Result<Catalog, String> {
    let document = nexo_catalog::parse_catalog_document(text).map_err(|error| error.to_string())?;
    Ok(document.project(platform.unwrap_or("")))
}

#[cfg(windows)]
fn official_catalog(app: tauri::AppHandle) -> Result<Catalog, String> {
    let text = crate::catalog_cache::read_catalog_v4_cache(app)?
        .ok_or_else(|| "nexo.appNoCatalog".to_string())?;
    project_cached_catalog(&text, crate::platform::platform_key().as_deref())
}

/// The official catalog plus the apps the private sources serve, for the read-only paths: it
/// never fails. A missing or unreadable official cache counts as an empty official catalog and an
/// unreadable configuration as no sources, so a private app does not vanish because the official
/// catalog has not loaded and the official apps do not depend on private sources
/// (docs/private-sources.md section 6).
#[cfg(windows)]
fn effective_catalog(app: &tauri::AppHandle) -> Effective {
    use crate::private_sources::{cache::Cache, effective};
    use tauri::Manager;
    let official = official_catalog(app.clone());
    let platform = crate::platform::platform_key().unwrap_or_default();
    let (cache, sources) = match (app.path().app_config_dir(), app.path().app_data_dir()) {
        (Ok(config), Ok(data)) => (
            Cache::new(data.join("private-sources")),
            effective::stored(&crate::config::Store::new(config.join("config.json"))),
        ),
        _ => (Cache::new(std::path::PathBuf::new()), Vec::new()),
    };
    Effective::build(official, &cache, &platform, sources)
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn open_official_app(
    app: tauri::AppHandle,
    id: String,
    hub: tauri::State<'_, crate::ipc::Hub>,
    service: tauri::State<'_, crate::install_service::NativeService>,
) -> Result<String, String> {
    let locale = crate::config::bootstrap_locale(&app);
    let open = service
        .begin_open(&id)
        .ok_or_else(|| crate::i18n::text(locale, "unavailable").to_string())?;
    let catalog = effective_catalog(&app);
    if !catalog.apps.iter().any(|app| app.id == id) {
        return Err(crate::i18n::text(locale, "appNotOfficial").into());
    }
    let hub = hub.inner().clone();
    if let Some(entry) = hub
        .snapshot()
        .apps
        .into_iter()
        .find(|entry| entry.app.id == id)
    {
        if !entry.responsive || !hub.show_responsive(&id, entry.generation) {
            return Err(crate::i18n::text(locale, "appUnresponsiveShow").into());
        }
        return Ok(crate::i18n::text(locale, "appShowRequested").into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Retain the fence even if the command waiter is dropped before launch finishes.
        let _open = open;
        open_official(
            &catalog,
            &windows::CurrentUserRegistry,
            &windows::SystemLauncher { hub: &hub, id: &id },
            &id,
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| crate::i18n::app_message(locale, &error))?;
    Ok(crate::i18n::text(locale, "appLaunchRequested").into())
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn installed_apps(
    app: tauri::AppHandle,
    hub: tauri::State<'_, crate::ipc::Hub>,
) -> Result<Vec<Observation>, String> {
    let locale = crate::config::bootstrap_locale(&app);
    let catalog = effective_catalog(&app);
    let hub = hub.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let connected = hub
            .snapshot()
            .apps
            .into_iter()
            .map(|entry| entry.app.id)
            .collect();
        inspect(
            &catalog,
            &windows::CurrentUserRegistry,
            &windows::SystemLauncher { hub: &hub, id: "" },
            &crate::update_close::SystemProcessProbe,
            &connected,
        )
        .into_iter()
        .map(|mut observation| {
            observation.reason = crate::i18n::app_message(locale, &observation.reason);
            observation.open_reason = observation
                .open_reason
                .map(|reason| crate::i18n::app_message(locale, &reason));
            observation
        })
        .collect()
    })
    .await
    .map_err(|error| error.to_string())
}

/// The installed apps of the effective catalog for the widget. `with_icons` asks for the cached
/// pictures of private apps as data URLs; a launch does not need them.
#[cfg(windows)]
pub(crate) fn quick_actions_catalog(
    app: tauri::AppHandle,
    hub: &crate::ipc::Hub,
    with_icons: bool,
) -> Vec<crate::quick_actions_apps::CatalogApp> {
    use crate::private_sources::{cache::Cache, images};
    use tauri::Manager;
    let catalog = effective_catalog(&app);
    let pictures = app
        .path()
        .app_data_dir()
        .ok()
        .map(|data| Cache::new(data.join("private-sources")));
    let connected = hub
        .snapshot()
        .apps
        .into_iter()
        .map(|entry| entry.app.id)
        .collect();
    let observations = inspect(
        &catalog,
        &windows::CurrentUserRegistry,
        &windows::SystemLauncher { hub, id: "" },
        &crate::update_close::SystemProcessProbe,
        &connected,
    );
    catalog
        .apps
        .into_iter()
        .zip(observations)
        .filter(|(_, observed)| observed.state == InstallState::Installed)
        .map(|(app, observed)| {
            crate::quick_actions_apps::CatalogApp::from_effective(
                app,
                observed.can_open,
                |source, app_id, url| {
                    if !with_icons {
                        return None;
                    }
                    images::data_url(
                        pictures.as_ref()?,
                        source,
                        &images::Job {
                            app_id: app_id.to_owned(),
                            kind: images::Kind::Icon,
                            url: url.to_owned(),
                        },
                    )
                },
            )
        })
        .collect()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OfficialCloseResult {
    status: &'static str,
    message: String,
}

fn close_result(
    locale: crate::i18n::Locale,
    name: &str,
    outcome: running::CloseOutcome,
) -> OfficialCloseResult {
    let (status, key) = match outcome {
        running::CloseOutcome::Closed => ("closed", "appCloseSucceeded"),
        running::CloseOutcome::StillRunning => ("stillRunning", "appCloseStillRunning"),
    };
    OfficialCloseResult {
        status,
        message: crate::i18n::text(locale, key).replace("{name}", name),
    }
}

/// The executable whose windows to close and the app's name.
///
/// Closing acts on running processes, so it works on the official catalog only: a private app
/// is not found here, and S3 asks only that private apps can be opened (docs/private-sources.md
/// section 10). A connected app can still quit through the protocol, which goes by connection and
/// not by catalog.
fn close_target(
    catalog: &Catalog,
    id: &str,
    registry: &impl Registry,
    launcher: &impl Launcher,
) -> Result<(std::path::PathBuf, String), &'static str> {
    let app = catalog
        .apps
        .iter()
        .find(|entry| entry.id == id)
        .ok_or("nexo.appNotOfficial")?;
    match update_detection(catalog, app, registry, launcher) {
        crate::install_service::UpdateDetection::Installed { executable, .. } => {
            Ok((executable, app.name.clone()))
        }
        _ => Err("nexo.appNoUnique"),
    }
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn close_official_app(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    id: String,
    hub: tauri::State<'_, crate::ipc::Hub>,
    service: tauri::State<'_, crate::install_service::NativeService>,
) -> Result<OfficialCloseResult, String> {
    let locale = crate::config::bootstrap_locale(&app);
    if window.label() != "main" {
        return Err(crate::i18n::text(locale, "appCloseUnavailable").into());
    }
    let _claim = service
        .begin_open(&id)
        .ok_or_else(|| crate::i18n::text(locale, "appCloseUnavailable").to_string())?;
    let catalog =
        official_catalog(app).map_err(|error| crate::i18n::app_message(locale, &error))?;
    let hub = hub.inner().clone();
    let resolving_hub = hub.clone();
    let resolving_id = id.clone();
    let (executable, name) = tauri::async_runtime::spawn_blocking(move || {
        close_target(
            &catalog,
            &resolving_id,
            &windows::CurrentUserRegistry,
            &windows::SystemLauncher {
                hub: &resolving_hub,
                id: &resolving_id,
            },
        )
    })
    .await
    .map_err(|error| error.to_string())?
    .map_err(|error| crate::i18n::app_message(locale, error))?;
    let closer = windows::SystemWindowCloser { hub: &hub, id: &id };
    let outcome = running::close_windows(
        &executable,
        &crate::update_close::SystemProcessProbe,
        &closer,
        std::time::Duration::from_secs(5),
    )
    .await
    .map_err(|_| crate::i18n::text(locale, "appCloseUnavailable").to_owned())?;
    Ok(close_result(locale, &name, outcome))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    physical_key: String,
    display_name: Option<String>,
    publisher: Option<String>,
    version: Option<String>,
    install_location: Option<String>,
    display_icon: Option<String>,
}

trait Registry {
    fn scan(&self) -> Result<Vec<Entry>, String>;
    fn equal(&self, left: &str, right: &str) -> bool;
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
enum InstallState {
    Installed,
    NotInstalled,
    Unknown,
}

trait Launcher {
    fn resolve(&self, location: &str, relative: &str) -> Result<std::path::PathBuf, String>;
    fn launch(
        &self,
        executable: &std::path::Path,
        location: &str,
        relative: &str,
    ) -> Result<(), String>;
}

/// Open an app of any source the read-only paths list. The name stays from when only the official
/// catalog could be opened; the executable still comes only from the app's registry detection
/// hint.
fn open_official(
    catalog: &impl Listing,
    registry: &impl Registry,
    launcher: &impl Launcher,
    id: &str,
) -> Result<(), String> {
    let apps = catalog.listed();
    let app = apps
        .iter()
        .find(|app| app.id == id)
        .ok_or("nexo.appNotOfficial")?;
    let hint = app.hint.ok_or("nexo.appNoDetection")?;
    let entry = matched_apps(catalog, registry)
        .into_iter()
        .find(|(observation, _)| observation.id == id)
        .and_then(|(_, entry)| entry)
        .ok_or("nexo.appNoUnique")?;
    let location = identity(entry.install_location.as_deref()).ok_or("nexo.appLocationMissing")?;
    let executable = launcher.resolve(location, &hint.executable_relative_path)?;
    launcher.launch(&executable, location, &hint.executable_relative_path)
}

#[derive(Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Observation {
    id: String,
    state: InstallState,
    running_state: running::RunningState,
    reason: String,
    version: Option<String>,
    can_open: bool,
    open_reason: Option<String>,
}

fn identity(value: Option<&str>) -> Option<&str> {
    let value = value?.trim();
    (!value.is_empty() && !value.chars().any(char::is_control)).then_some(value)
}

fn same(registry: &impl Registry, left: &str, right: &str) -> bool {
    registry.equal(left.trim(), right.trim())
}

#[cfg(test)]
fn observe(catalog: &impl Listing, registry: &impl Registry) -> Vec<Observation> {
    matched_apps(catalog, registry)
        .into_iter()
        .map(|(observation, _)| observation)
        .collect()
}

fn official_duplicates(
    catalog: &impl Listing,
    registry: &impl Registry,
    launcher: &impl Launcher,
) -> Vec<crate::local_apps::projection::OfficialCandidate> {
    catalog
        .listed()
        .iter()
        .zip(matched_apps(catalog, registry))
        .map(|(app, (_, matched))| {
            let executable = matched.and_then(|entry| {
                let location = identity(entry.install_location.as_deref())?;
                let relative = &app.hint?.executable_relative_path;
                launcher
                    .resolve(location, relative)
                    .ok()?
                    .to_str()
                    .map(str::to_owned)
            });
            crate::local_apps::projection::OfficialCandidate {
                id: app.id.to_owned(),
                name: app.name.to_owned(),
                executable,
            }
        })
        .collect()
}

#[cfg(windows)]
pub(crate) fn duplicate_candidates(
    app: tauri::AppHandle,
    hub: &crate::ipc::Hub,
) -> Vec<crate::local_apps::projection::OfficialCandidate> {
    official_duplicates(
        &effective_catalog(&app),
        &windows::CurrentUserRegistry,
        &windows::SystemLauncher { hub, id: "" },
    )
}

fn inspect(
    catalog: &impl Listing,
    registry: &impl Registry,
    launcher: &impl Launcher,
    probe: &impl crate::update_close::ProcessProbe,
    connected: &std::collections::HashSet<String>,
) -> Vec<Observation> {
    let apps = catalog.listed();
    matched_apps(catalog, registry)
        .into_iter()
        .map(|(mut observation, entry)| {
            let mut executable = None;
            if let Some(entry) = entry {
                let result = identity(entry.install_location.as_deref())
                    .ok_or_else(|| "nexo.appLocationMissing".to_string())
                    .and_then(|location| {
                        let hint = apps
                            .iter()
                            .find(|app| app.id == observation.id)
                            .and_then(|app| app.hint)
                            .expect("matched app with a hint");
                        launcher.resolve(location, &hint.executable_relative_path)
                    });
                match result {
                    Ok(path) => {
                        observation.can_open = true;
                        observation.open_reason = None;
                        executable = Some(path);
                    }
                    Err(reason) => observation.open_reason = Some(reason),
                }
            }
            observation.running_state = running::running_state(
                connected.contains(&observation.id),
                executable.as_deref(),
                probe,
            );
            observation
        })
        .collect()
}

fn matched_apps(
    catalog: &impl Listing,
    registry: &impl Registry,
) -> Vec<(Observation, Option<Entry>)> {
    let scanned = registry.scan();
    let apps = catalog.listed();
    apps.iter()
        .map(|app| {
            let unknown = |reason: &str| {
                (
                    Observation {
                        id: app.id.to_owned(),
                        state: InstallState::Unknown,
                        running_state: running::RunningState::Unknown,
                        reason: reason.into(),
                        version: None,
                        can_open: false,
                        open_reason: Some(reason.into()),
                    },
                    None,
                )
            };
            let Some(hint) = app.hint else {
                return unknown("nexo.appNoHint");
            };
            let Ok(entries) = &scanned else {
                return unknown("nexo.appScanFailed");
            };
            let mut matches: Vec<&Entry> = Vec::new();
            let mut incomplete = false;
            for entry in entries {
                let name = identity(entry.display_name.as_deref());
                let publisher = identity(entry.publisher.as_deref());
                if name.is_none() && publisher.is_none() {
                    continue;
                }
                if name.is_some_and(|name| !same(registry, name, &hint.display_name))
                    || publisher
                        .is_some_and(|publisher| !same(registry, publisher, &hint.publisher))
                {
                    continue;
                }
                if name.is_none() || publisher.is_none() {
                    incomplete = true;
                    continue;
                }
                if let Some(previous) = matches
                    .iter()
                    .find(|previous| same(registry, &previous.physical_key, &entry.physical_key))
                {
                    if **previous != *entry {
                        incomplete = true;
                    }
                } else {
                    matches.push(entry);
                }
            }
            if incomplete || matches.len() > 1 {
                return unknown("nexo.appAmbiguous");
            }
            let Some(entry) = matches.first() else {
                return (
                    Observation {
                        id: app.id.to_owned(),
                        state: InstallState::NotInstalled,
                        running_state: running::RunningState::Unknown,
                        reason: "nexo.appNoMatches".into(),
                        version: None,
                        can_open: false,
                        open_reason: Some("nexo.appNotInstalled".into()),
                    },
                    None,
                );
            };
            if apps.iter().filter(|other| other.id != app.id).any(|other| {
                other.hint.is_some_and(|other_hint| {
                    same(registry, &other_hint.display_name, &hint.display_name)
                        && same(registry, &other_hint.publisher, &hint.publisher)
                })
            }) {
                return unknown("nexo.appSharedMatch");
            }
            (
                Observation {
                    id: app.id.to_owned(),
                    state: InstallState::Installed,
                    running_state: running::RunningState::Unknown,
                    reason: "nexo.appInstalled".into(),
                    version: identity(entry.version.as_deref()).map(str::to_owned),
                    can_open: false,
                    open_reason: None,
                },
                Some((*entry).clone()),
            )
        })
        .collect()
}

// Keep the entire freshly fetched catalog: #6 treats a match shared by two official
// entries as unknown. A selected app detached from that catalog must not authorize install.
fn install_detection(
    catalog: &Catalog,
    app: &nexo_catalog::CatalogApp,
    registry: &impl Registry,
) -> crate::install_service::Detection {
    use crate::install_service::Detection;
    if !catalog.apps.iter().any(|candidate| candidate == app) {
        return Detection::Unknown;
    }
    match matched_apps(catalog, registry)
        .into_iter()
        .find(|(observation, _)| observation.id == app.id)
        .map(|(observation, _)| observation)
    {
        Some(observation) => match observation.state {
            InstallState::Installed => Detection::Installed {
                version: observation.version,
            },
            InstallState::NotInstalled => Detection::NotInstalled,
            InstallState::Unknown => Detection::Unknown,
        },
        None => Detection::Unknown,
    }
}

#[cfg(windows)]
pub(crate) fn detect_catalog_app(
    catalog: &Catalog,
    app: &nexo_catalog::CatalogApp,
) -> crate::install_service::Detection {
    install_detection(catalog, app, &windows::CurrentUserRegistry)
}

fn update_detection(
    catalog: &Catalog,
    app: &nexo_catalog::CatalogApp,
    registry: &impl Registry,
    launcher: &impl Launcher,
) -> crate::install_service::UpdateDetection {
    use crate::install_service::UpdateDetection;
    if !catalog.apps.iter().any(|candidate| candidate == app) {
        return UpdateDetection::Unknown;
    }
    let Some((observation, entry)) = matched_apps(catalog, registry)
        .into_iter()
        .find(|(observation, _)| observation.id == app.id)
    else {
        return UpdateDetection::Unknown;
    };
    match observation.state {
        InstallState::NotInstalled => UpdateDetection::NotInstalled,
        InstallState::Unknown => UpdateDetection::Unknown,
        InstallState::Installed => {
            let executable = entry.and_then(|entry| {
                let location = identity(entry.install_location.as_deref())?;
                let relative = &app.detection.as_ref()?.windows.executable_relative_path;
                launcher.resolve(location, relative).ok()
            });
            match executable {
                Some(executable) => UpdateDetection::Installed {
                    version: observation.version,
                    executable,
                },
                None => UpdateDetection::Unknown,
            }
        }
    }
}

#[cfg(windows)]
pub(crate) fn detect_catalog_update(
    catalog: &Catalog,
    app: &nexo_catalog::CatalogApp,
    hub: &crate::ipc::Hub,
) -> crate::install_service::UpdateDetection {
    update_detection(
        catalog,
        app,
        &windows::CurrentUserRegistry,
        &windows::SystemLauncher { hub, id: &app.id },
    )
}

#[cfg(windows)]
impl crate::update_close::PluginQuit for crate::ipc::Hub {
    async fn quit(&self, id: &str) -> crate::update_close::QuitAnswer {
        use crate::update_close::QuitAnswer;
        let Some(entry) = self
            .snapshot()
            .apps
            .into_iter()
            .find(|entry| entry.app.id == id)
        else {
            return QuitAnswer::NotConnected;
        };
        if !entry.responsive
            || !entry
                .capabilities
                .contains(&nexo_protocol::Capability::Quit)
        {
            return QuitAnswer::Timeout;
        }
        match self.quit_responsive(id, entry.generation).await {
            crate::ipc::QuitOutcome::Accepted => QuitAnswer::Accepted,
            crate::ipc::QuitOutcome::Refused(_) => QuitAnswer::Refused,
            crate::ipc::QuitOutcome::Timeout
            | crate::ipc::QuitOutcome::Unavailable
            | crate::ipc::QuitOutcome::Disconnected => QuitAnswer::Timeout,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::cell::Cell;

    struct FakeRegistry {
        entries: Result<Vec<Entry>, String>,
        scans: Cell<usize>,
    }
    impl Registry for FakeRegistry {
        fn scan(&self) -> Result<Vec<Entry>, String> {
            self.scans.set(self.scans.get() + 1);
            self.entries.clone()
        }
        fn equal(&self, left: &str, right: &str) -> bool {
            left.eq_ignore_ascii_case(right)
        }
    }
    fn catalog() -> Catalog {
        let mut value: Value = serde_json::from_str(include_str!(
            "../../../../crates/nexo-catalog/fixtures/full.json"
        ))
        .unwrap();
        value["schemaVersion"] = json!(2);
        value["apps"][0]["detection"] = json!({"windows": {"displayName": "Example App", "publisher": "Example Publisher", "executableRelativePath": "bin\\Example.exe"}});
        nexo_catalog::parse_catalog(&value.to_string()).unwrap()
    }
    fn entry(key: &str) -> Entry {
        Entry {
            physical_key: key.into(),
            display_name: Some(" Example App ".into()),
            publisher: Some("example publisher".into()),
            version: Some(" 1.4.7 ".into()),
            install_location: Some("C:\\Apps\\Example".into()),
            display_icon: Some("C:\\Apps\\Example\\Example.exe,0".into()),
        }
    }
    fn fake(entries: Result<Vec<Entry>, String>) -> FakeRegistry {
        FakeRegistry {
            entries,
            scans: Cell::new(0),
        }
    }

    #[test]
    fn install_detection_uses_the_complete_current_catalog_and_registry_version() {
        use crate::install_service::Detection;
        let mut catalog = catalog();
        let app = catalog.apps[0].clone();
        let registry = fake(Ok(vec![entry("physical-a")]));
        assert_eq!(
            install_detection(&catalog, &app, &registry),
            Detection::Installed {
                version: Some("1.4.7".into())
            }
        );
        let mut second = app.clone();
        second.id = "another-app".into();
        catalog.apps.push(second);
        assert_eq!(
            install_detection(&catalog, &app, &registry),
            Detection::Unknown
        );
        catalog.apps[0].detection = None;
        assert_eq!(
            install_detection(&catalog, &app, &registry),
            Detection::Unknown
        );
        assert_eq!(
            install_detection(&catalog, &catalog.apps[0], &registry),
            Detection::Unknown
        );
    }

    #[test]
    fn exact_trimmed_identity_deduplicates_the_same_physical_entry_and_reports_installed_version() {
        let registry = fake(Ok(vec![entry("physical-a"), entry("physical-a")]));
        let observations = observe(&catalog(), &registry);
        assert_eq!(registry.scans.get(), 1);
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0].state, InstallState::Installed);
        assert_eq!(observations[0].version.as_deref(), Some("1.4.7"));
    }

    #[test]
    fn complete_scan_without_exact_name_and_publisher_is_absent() {
        let mut unrelated = entry("physical-a");
        unrelated.publisher = Some("different".into());
        let result = observe(&catalog(), &fake(Ok(vec![unrelated])));
        assert_eq!(result[0].state, InstallState::NotInstalled);
        assert_eq!(result[0].version, None);
    }

    #[test]
    fn entries_without_either_identity_do_not_obscure_matches_or_absence() {
        let mut unrelated = entry("unrelated");
        unrelated.display_name = None;
        unrelated.publisher = None;
        let registry = fake(Ok(vec![unrelated.clone(), entry("physical-a")]));
        let installed = observe(&catalog(), &registry);
        assert_eq!(registry.scans.get(), 1);
        assert_eq!(installed[0].state, InstallState::Installed);
        assert_eq!(installed[0].version.as_deref(), Some("1.4.7"));

        let absent = observe(&catalog(), &fake(Ok(vec![unrelated])));
        assert_eq!(absent[0].state, InstallState::NotInstalled);
        assert_eq!(absent[0].version, None);
    }

    #[test]
    fn unreadable_scan_missing_hint_missing_candidate_identity_or_multiple_matches_are_unknown() {
        let mut missing = entry("physical-a");
        missing.publisher = None;
        for entries in [
            Err("denied".into()),
            Ok(vec![missing]),
            Ok(vec![entry("physical-a"), entry("physical-b")]),
        ] {
            let result = observe(&catalog(), &fake(entries));
            assert_eq!(result[0].state, InstallState::Unknown);
            assert!(!result[0].reason.is_empty());
            assert_eq!(result[0].version, None);
        }
        let mut no_hint = catalog();
        no_hint.apps[0].detection = None;
        assert_eq!(
            observe(&no_hint, &fake(Ok(vec![])))[0].state,
            InstallState::Unknown
        );
    }

    #[test]
    fn one_entry_matching_multiple_official_ids_is_unknown_for_both() {
        let mut value = serde_json::to_value(catalog()).unwrap();
        let mut second = value["apps"][0].clone();
        second["id"] = json!("another-app");
        value["apps"].as_array_mut().unwrap().push(second);
        let catalog = nexo_catalog::parse_catalog(&value.to_string()).unwrap();
        let result = observe(&catalog, &fake(Ok(vec![entry("physical-a")])));
        assert_eq!(result.len(), 2);
        assert!(
            result
                .iter()
                .all(|item| item.state == InstallState::Unknown && item.version.is_none())
        );
    }

    #[derive(Default)]
    struct FakeLauncher {
        resolved: std::cell::RefCell<Vec<(String, String)>>,
        launched: std::cell::RefCell<Vec<std::path::PathBuf>>,
        fail_resolution: Cell<bool>,
        fail_launch: Cell<bool>,
    }
    impl Launcher for FakeLauncher {
        fn resolve(&self, location: &str, relative: &str) -> Result<std::path::PathBuf, String> {
            self.resolved
                .borrow_mut()
                .push((location.into(), relative.into()));
            if self.fail_resolution.get() {
                return Err("unsafe path".into());
            }
            Ok(std::path::PathBuf::from("resolved-example.exe"))
        }
        fn launch(
            &self,
            executable: &std::path::Path,
            _location: &str,
            _relative: &str,
        ) -> Result<(), String> {
            if self.fail_launch.get() {
                return Err("spawn failed".into());
            }
            self.launched.borrow_mut().push(executable.to_path_buf());
            Ok(())
        }
    }

    #[test]
    fn update_detection_requires_the_unique_registry_match_and_a_resolved_executable() {
        use crate::install_service::UpdateDetection;
        let catalog = catalog();
        let app = &catalog.apps[0];
        let launcher = FakeLauncher::default();
        assert_eq!(
            update_detection(&catalog, app, &fake(Ok(vec![entry("a")])), &launcher),
            UpdateDetection::Installed {
                version: Some("1.4.7".into()),
                executable: "resolved-example.exe".into()
            }
        );
        assert_eq!(
            update_detection(&catalog, app, &fake(Ok(vec![])), &launcher),
            UpdateDetection::NotInstalled
        );
        assert_eq!(
            update_detection(
                &catalog,
                app,
                &fake(Ok(vec![entry("a"), entry("b")])),
                &launcher
            ),
            UpdateDetection::Unknown
        );
        launcher.fail_resolution.set(true);
        assert_eq!(
            update_detection(&catalog, app, &fake(Ok(vec![entry("a")])), &launcher),
            UpdateDetection::Unknown
        );
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn duplicate_candidates_use_cached_official_names_and_only_unique_resolved_executables() {
        let launcher = FakeLauncher::default();
        let registry = fake(Ok(vec![entry("physical-a")]));
        let candidates = official_duplicates(&catalog(), &registry, &launcher);
        assert_eq!(
            candidates,
            vec![crate::local_apps::projection::OfficialCandidate {
                id: "example-app".into(),
                name: "Example App".into(),
                executable: Some("resolved-example.exe".into()),
            }]
        );
        assert_eq!(registry.scans.get(), 1);
        assert!(launcher.launched.borrow().is_empty());
        launcher.fail_resolution.set(true);
        let candidates = official_duplicates(&catalog(), &registry, &launcher);
        assert_eq!(candidates[0].executable, None);
        assert_eq!(candidates[0].name, "Example App");
        let absent = official_duplicates(&catalog(), &fake(Ok(vec![])), &launcher);
        assert_eq!(absent[0].executable, None);
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn scan_exposes_open_availability_only_after_path_resolution() {
        let launcher = FakeLauncher::default();
        let registry = fake(Ok(vec![entry("physical-a")]));
        let result = inspect(
            &catalog(),
            &registry,
            &launcher,
            &crate::update_close::SystemProcessProbe,
            &std::collections::HashSet::new(),
        );
        assert!(result[0].can_open);
        assert!(result[0].open_reason.is_none());
        assert!(launcher.launched.borrow().is_empty());
        launcher.fail_resolution.set(true);
        let result = inspect(
            &catalog(),
            &registry,
            &launcher,
            &crate::update_close::SystemProcessProbe,
            &std::collections::HashSet::new(),
        );
        assert!(!result[0].can_open);
        assert_eq!(result[0].open_reason.as_deref(), Some("unsafe path"));
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn close_result_localizes_success_and_the_tray_notice() {
        use crate::i18n::Locale;
        for (locale, outcome, status, message) in [
            (
                Locale::Es,
                running::CloseOutcome::Closed,
                "closed",
                "Quorb se ha cerrado.",
            ),
            (
                Locale::En,
                running::CloseOutcome::Closed,
                "closed",
                "Quorb has closed.",
            ),
            (
                Locale::Es,
                running::CloseOutcome::StillRunning,
                "stillRunning",
                "Quorb sigue abierta: puede que se haya ocultado en la bandeja. Ciérrala desde la propia app.",
            ),
            (
                Locale::En,
                running::CloseOutcome::StillRunning,
                "stillRunning",
                "Quorb is still open: it may have been hidden in the tray. Close it from within the app.",
            ),
        ] {
            let result = serde_json::to_value(close_result(locale, "Quorb", outcome)).unwrap();
            assert_eq!(result["status"], status);
            assert_eq!(result["message"], message);
        }
    }

    #[test]
    fn installation_observations_serialize_process_evidence_and_connected_priority() {
        use crate::update_close::{ProbeError, ProcessProbe};
        use std::path::Path;
        struct Probe {
            answer: Result<bool, ProbeError>,
            calls: Cell<usize>,
        }
        impl ProcessProbe for Probe {
            fn is_running(&self, _: &Path) -> Result<bool, ProbeError> {
                self.calls.set(self.calls.get() + 1);
                self.answer
            }
        }
        for (answer, expected) in [
            (Ok(true), "running"),
            (Ok(false), "notRunning"),
            (Err(ProbeError::Failed), "unknown"),
        ] {
            let probe = Probe {
                answer,
                calls: Cell::new(0),
            };
            let observations = inspect(
                &catalog(),
                &fake(Ok(vec![entry("a")])),
                &FakeLauncher::default(),
                &probe,
                &std::collections::HashSet::new(),
            );
            assert_eq!(
                serde_json::to_value(&observations[0]).unwrap()["runningState"],
                expected
            );
            assert_eq!(probe.calls.get(), 1);
        }
        let probe = Probe {
            answer: Ok(false),
            calls: Cell::new(0),
        };
        let connected = ["example-app".to_string()].into_iter().collect();
        let observations = inspect(
            &catalog(),
            &fake(Ok(vec![entry("a")])),
            &FakeLauncher::default(),
            &probe,
            &connected,
        );
        assert_eq!(
            serde_json::to_value(&observations[0]).unwrap()["runningState"],
            "connected"
        );
        assert_eq!(probe.calls.get(), 0);
        let mut missing = entry("a");
        missing.install_location = None;
        let observations = inspect(
            &catalog(),
            &fake(Ok(vec![missing])),
            &FakeLauncher::default(),
            &probe,
            &std::collections::HashSet::new(),
        );
        assert_eq!(
            serde_json::to_value(&observations[0]).unwrap()["runningState"],
            "unknown"
        );
        assert_eq!(probe.calls.get(), 0);
    }

    #[test]
    fn open_uses_only_a_fresh_unique_official_match_and_the_catalog_relative_hint() {
        let registry = fake(Ok(vec![entry("physical-a")]));
        let launcher = FakeLauncher::default();
        assert!(open_official(&catalog(), &registry, &launcher, "example-app").is_ok());
        assert_eq!(registry.scans.get(), 1);
        assert_eq!(
            *launcher.resolved.borrow(),
            [("C:\\Apps\\Example".into(), "bin\\Example.exe".into())]
        );
        assert_eq!(
            *launcher.launched.borrow(),
            [std::path::PathBuf::from("resolved-example.exe")]
        );
        assert!(open_official(&catalog(), &registry, &launcher, "not-official").is_err());
        assert_eq!(launcher.launched.borrow().len(), 1);
    }

    #[test]
    fn open_rejects_ambiguous_missing_or_unsafe_installations_and_surfaces_spawn_errors() {
        for entries in [
            Err("denied".into()),
            Ok(vec![]),
            Ok(vec![entry("a"), entry("b")]),
        ] {
            let launcher = FakeLauncher::default();
            assert!(open_official(&catalog(), &fake(entries), &launcher, "example-app").is_err());
            assert!(launcher.resolved.borrow().is_empty());
            assert!(launcher.launched.borrow().is_empty());
        }
        let mut no_location = entry("a");
        no_location.install_location = None;
        let launcher = FakeLauncher::default();
        assert!(
            open_official(
                &catalog(),
                &fake(Ok(vec![no_location])),
                &launcher,
                "example-app"
            )
            .is_err()
        );
        assert!(launcher.resolved.borrow().is_empty());
        assert!(launcher.launched.borrow().is_empty());
        launcher.fail_resolution.set(true);
        assert!(
            open_official(
                &catalog(),
                &fake(Ok(vec![entry("a")])),
                &launcher,
                "example-app"
            )
            .is_err()
        );
        assert!(launcher.launched.borrow().is_empty());
        launcher.fail_resolution.set(false);
        launcher.fail_launch.set(true);
        assert_eq!(
            open_official(
                &catalog(),
                &fake(Ok(vec![entry("a")])),
                &launcher,
                "example-app"
            ),
            Err("spawn failed".into())
        );
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn apps_without_a_platform_entry_cannot_be_matched_opened_or_detected() {
        let document = nexo_catalog::parse_catalog_v4(include_str!(
            "../../../../crates/nexo-catalog/fixtures/v4.json"
        ))
        .unwrap();
        let darwin = nexo_catalog::project_catalog_v4(&document, "darwin-aarch64");
        let windows = nexo_catalog::project_catalog_v4(&document, "windows-x86_64");
        let hidden = windows
            .apps
            .iter()
            .find(|app| app.id == "windows-only")
            .unwrap();
        let registry = fake(Ok(vec![entry("physical-a")]));
        let launcher = FakeLauncher::default();
        assert!(
            observe(&darwin, &registry)
                .iter()
                .all(|item| item.id != hidden.id)
        );
        assert!(
            official_duplicates(&darwin, &registry, &launcher)
                .iter()
                .all(|item| item.id != hidden.id)
        );
        assert_eq!(
            open_official(&darwin, &registry, &launcher, &hidden.id),
            Err("nexo.appNotOfficial".into())
        );
        assert_eq!(
            install_detection(&darwin, hidden, &registry),
            crate::install_service::Detection::Unknown
        );
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn official_open_still_refuses_a_local_executable_path_as_an_id() {
        let registry = fake(Ok(vec![entry("physical-a")]));
        let launcher = FakeLauncher::default();
        assert_eq!(
            open_official(&catalog(), &registry, &launcher, "C:\\Apps\\App.exe"),
            Err("nexo.appNotOfficial".into())
        );
        assert_eq!(registry.scans.get(), 0);
        assert!(launcher.resolved.borrow().is_empty());
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn the_cached_catalog_projects_v5_actions_and_v4_without_them() {
        let v4 = include_str!("../../../../crates/nexo-catalog/fixtures/v4.json");
        let v5 = include_str!("../../../../crates/nexo-catalog/fixtures/v5.json");
        let windows = project_cached_catalog(v5, Some("windows-x86_64")).unwrap();
        assert_eq!(windows.schema_version, 5);
        let example = windows
            .apps
            .iter()
            .find(|app| app.id == "example-app")
            .unwrap();
        assert_eq!(
            serde_json::to_value(&example.actions).unwrap(),
            json!([
                {"id": "new-capture", "label": "New capture", "icon": "camera", "group": "Capture"},
                {"id": "pause", "label": "Pause"}
            ])
        );
        assert!(
            windows
                .apps
                .iter()
                .find(|app| app.id == "windows-only")
                .unwrap()
                .actions
                .is_none()
        );
        // Apps without an entry for the platform stay hidden, and so does an unknown platform.
        let darwin = project_cached_catalog(v5, Some("darwin-aarch64")).unwrap();
        assert_eq!(darwin.apps.len(), 1);
        assert!(project_cached_catalog(v5, None).unwrap().apps.is_empty());

        let cached_v4 = project_cached_catalog(v4, Some("windows-x86_64")).unwrap();
        assert_eq!(cached_v4.schema_version, 4);
        assert!(cached_v4.apps.iter().all(|app| app.actions.is_none()));
    }

    #[test]
    fn the_cached_catalog_is_rejected_unless_it_is_a_valid_v4_or_v5_document() {
        let mut v4_with_actions: Value = serde_json::from_str(include_str!(
            "../../../../crates/nexo-catalog/fixtures/v4.json"
        ))
        .unwrap();
        v4_with_actions["apps"][0]["actions"] = json!([]);
        for text in [
            "{",
            r#"{"schemaVersion":3,"apps":[]}"#,
            r#"{"schemaVersion":6,"apps":[]}"#,
            &v4_with_actions.to_string(),
        ] {
            assert!(
                project_cached_catalog(text, Some("windows-x86_64")).is_err(),
                "{text}"
            );
        }
    }

    #[test]
    fn installed_does_not_require_location_or_version_and_never_uses_catalog_version() {
        let mut item = entry("physical-a");
        item.install_location = None;
        item.version = None;
        let result = observe(&catalog(), &fake(Ok(vec![item])));
        assert_eq!(result[0].state, InstallState::Installed);
        assert_eq!(result[0].version, None);
    }

    // ---- the effective catalog on the read-only paths (docs/private-sources.md section 6) ----

    use crate::private_sources::cache::Cache;
    use crate::private_sources::effective::{Effective, EffectiveApp, Provider};
    use nexo_catalog::{Detection, WindowsDetection};

    fn private_app(
        id: &str,
        name: &str,
        display_name: &str,
        publisher: &str,
        executable: &str,
    ) -> EffectiveApp {
        EffectiveApp {
            id: id.into(),
            name: name.into(),
            detection: Some(Detection {
                windows: WindowsDetection {
                    display_name: display_name.into(),
                    publisher: publisher.into(),
                    executable_relative_path: executable.into(),
                },
            }),
            provider: Provider::Source {
                id: "private-1".into(),
                label: "Studio".into(),
            },
            icon_url: None,
            actions: None,
        }
    }

    fn private_install(key: &str) -> Entry {
        Entry {
            physical_key: key.into(),
            display_name: Some("Private App".into()),
            publisher: Some("Private Publisher".into()),
            version: Some("2.0.1".into()),
            install_location: Some("C:\\Apps\\Private".into()),
            display_icon: None,
        }
    }

    /// The official `example-app` of `catalog()` followed by the given private apps.
    fn effective_with(private: Vec<EffectiveApp>) -> Effective {
        let mut effective = Effective::build(
            Ok(catalog()),
            &Cache::new(std::path::PathBuf::from("unused")),
            "windows-x86_64",
            vec![],
        );
        effective.apps.extend(private);
        effective
    }

    fn studio_app() -> EffectiveApp {
        private_app(
            "private-app",
            "Private App",
            "Private App",
            "Private Publisher",
            "Private.exe",
        )
    }

    #[test]
    fn a_private_app_is_detected_and_can_be_opened_through_the_effective_catalog() {
        let effective = effective_with(vec![studio_app()]);
        let registry = fake(Ok(vec![private_install("physical-p")]));
        let launcher = FakeLauncher::default();
        let observed = inspect(
            &effective,
            &registry,
            &launcher,
            &crate::update_close::SystemProcessProbe,
            &std::collections::HashSet::new(),
        );
        assert_eq!(registry.scans.get(), 1);
        assert_eq!(
            observed
                .iter()
                .map(|item| (item.id.as_str(), &item.state))
                .collect::<Vec<_>>(),
            [
                ("example-app", &InstallState::NotInstalled),
                ("private-app", &InstallState::Installed)
            ]
        );
        // The installed version is the registry's, never the catalog's.
        assert_eq!(observed[1].version.as_deref(), Some("2.0.1"));
        assert!(observed[1].can_open);
        assert!(observed[1].open_reason.is_none());
        assert!(!observed[0].can_open);

        // Opening resolves the executable through the app's own hint and launches only it.
        assert!(open_official(&effective, &registry, &launcher, "private-app").is_ok());
        assert_eq!(
            launcher.resolved.borrow().last(),
            Some(&("C:\\Apps\\Private".to_owned(), "Private.exe".to_owned()))
        );
        assert_eq!(
            *launcher.launched.borrow(),
            [std::path::PathBuf::from("resolved-example.exe")]
        );
    }

    #[test]
    fn a_private_app_that_is_not_installed_or_has_no_hint_or_is_unknown_is_not_opened() {
        let mut hintless = studio_app();
        hintless.id = "hintless-app".into();
        hintless.detection = None;
        let effective = effective_with(vec![studio_app(), hintless]);
        let launcher = FakeLauncher::default();
        // Not installed.
        assert_eq!(
            open_official(&effective, &fake(Ok(vec![])), &launcher, "private-app"),
            Err("nexo.appNoUnique".into())
        );
        // No detection information: nothing to resolve.
        assert_eq!(
            open_official(
                &effective,
                &fake(Ok(vec![private_install("p")])),
                &launcher,
                "hintless-app"
            ),
            Err("nexo.appNoDetection".into())
        );
        // An id no source lists, or a path posing as one.
        for id in ["ghost-app", "C:\\Apps\\Private\\Private.exe", ""] {
            assert_eq!(
                open_official(
                    &effective,
                    &fake(Ok(vec![private_install("p")])),
                    &launcher,
                    id
                ),
                Err("nexo.appNotOfficial".into()),
                "{id:?}"
            );
        }
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn detection_over_the_merged_list_keeps_the_shared_match_rule() {
        // One installation that two ids claim is unknown for both, whichever sources list them.
        let twin = private_app(
            "twin-app",
            "Twin",
            "Example App",
            "Example Publisher",
            "Twin.exe",
        );
        let effective = effective_with(vec![twin]);
        let observed = observe(&effective, &fake(Ok(vec![entry("physical-a")])));
        assert_eq!(observed.len(), 2);
        assert!(observed.iter().all(|item| {
            item.state == InstallState::Unknown && item.reason == "nexo.appSharedMatch"
        }));
        // The official catalog alone still sees its own app as installed.
        assert_eq!(
            observe(&catalog(), &fake(Ok(vec![entry("physical-a")])))[0].state,
            InstallState::Installed
        );
    }

    #[test]
    fn duplicate_candidates_include_the_private_apps_with_their_resolved_executables() {
        let effective = effective_with(vec![studio_app()]);
        let launcher = FakeLauncher::default();
        let registry = fake(Ok(vec![private_install("physical-p")]));
        assert_eq!(
            official_duplicates(&effective, &registry, &launcher),
            vec![
                crate::local_apps::projection::OfficialCandidate {
                    id: "example-app".into(),
                    name: "Example App".into(),
                    executable: None,
                },
                crate::local_apps::projection::OfficialCandidate {
                    id: "private-app".into(),
                    name: "Private App".into(),
                    executable: Some("resolved-example.exe".into()),
                },
            ]
        );
        assert_eq!(registry.scans.get(), 1);
        assert!(launcher.launched.borrow().is_empty());
    }

    #[test]
    fn closing_stays_official_only_so_a_private_app_opens_but_is_never_closed() {
        let effective = effective_with(vec![studio_app()]);
        let registry = fake(Ok(vec![entry("physical-a"), private_install("physical-p")]));
        let launcher = FakeLauncher::default();
        // The same installation opens through the effective catalog...
        assert!(open_official(&effective, &registry, &launcher, "private-app").is_ok());
        // ...but closing resolves against the official catalog, which does not list it.
        assert_eq!(
            close_target(&catalog(), "private-app", &registry, &launcher),
            Err("nexo.appNotOfficial")
        );
        // An official app still resolves to its executable and its name.
        assert_eq!(
            close_target(&catalog(), "example-app", &registry, &launcher),
            Ok((
                std::path::PathBuf::from("resolved-example.exe"),
                "Example App".to_owned()
            ))
        );
        assert_eq!(
            close_target(&catalog(), "example-app", &fake(Ok(vec![])), &launcher),
            Err("nexo.appNoUnique")
        );
        assert_eq!(
            close_target(
                &catalog(),
                "example-app",
                &fake(Err("denied".into())),
                &launcher
            ),
            Err("nexo.appNoUnique")
        );
    }

    #[test]
    fn the_effective_catalog_without_private_sources_behaves_exactly_like_the_official_one() {
        // The same official apps through both paths must give the same answers for every
        // registry situation the official detection tells apart.
        let mut no_hint = catalog();
        no_hint.apps[0].detection = None;
        let mut twins = serde_json::to_value(catalog()).unwrap();
        let mut second = twins["apps"][0].clone();
        second["id"] = json!("another-app");
        twins["apps"].as_array_mut().unwrap().push(second);
        let twins = nexo_catalog::parse_catalog(&twins.to_string()).unwrap();
        let mut unnamed = entry("unnamed");
        unnamed.display_name = None;
        unnamed.publisher = None;
        let mut no_location = entry("a");
        no_location.install_location = None;
        let scans: [(&str, Result<Vec<Entry>, String>); 7] = [
            ("installed", Ok(vec![entry("a")])),
            ("the same entry twice", Ok(vec![entry("a"), entry("a")])),
            ("absent", Ok(vec![])),
            ("two installations", Ok(vec![entry("a"), entry("b")])),
            ("unreadable", Err("denied".into())),
            ("without identity", Ok(vec![unnamed])),
            ("without a location", Ok(vec![no_location])),
        ];
        let connected: std::collections::HashSet<String> = ["example-app", "another-app"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        for (case, official) in [
            ("one app", catalog()),
            ("no hint", no_hint),
            ("two apps with one hint", twins),
        ] {
            let effective = Effective::build(
                Ok(official.clone()),
                &Cache::new(std::path::PathBuf::from("unused")),
                "windows-x86_64",
                vec![],
            );
            for (scan, entries) in &scans {
                let label = format!("{case} / {scan}");
                let (left, right) = (fake(entries.clone()), fake(entries.clone()));
                assert_eq!(
                    observe(&official, &left),
                    observe(&effective, &right),
                    "{label}"
                );
                let (lone, rone) = (FakeLauncher::default(), FakeLauncher::default());
                assert_eq!(
                    official_duplicates(&official, &left, &lone),
                    official_duplicates(&effective, &right, &rone),
                    "{label}"
                );
                assert_eq!(
                    inspect(
                        &official,
                        &left,
                        &lone,
                        &crate::update_close::SystemProcessProbe,
                        &connected
                    ),
                    inspect(
                        &effective,
                        &right,
                        &rone,
                        &crate::update_close::SystemProcessProbe,
                        &connected
                    ),
                    "{label}"
                );
                let ids: Vec<&str> = official
                    .apps
                    .iter()
                    .map(|app| app.id.as_str())
                    .chain(["ghost-app", ""])
                    .collect();
                for id in ids {
                    let (lopen, ropen) = (FakeLauncher::default(), FakeLauncher::default());
                    assert_eq!(
                        open_official(&official, &left, &lopen, id),
                        open_official(&effective, &right, &ropen, id),
                        "{label} / {id:?}"
                    );
                    assert_eq!(lopen.resolved.borrow().len(), ropen.resolved.borrow().len());
                    assert_eq!(
                        *lopen.launched.borrow(),
                        *ropen.launched.borrow(),
                        "{label}"
                    );
                }
            }
        }
    }

    /// The text of a source file with line endings normalized: a checkout on Windows may convert
    /// them, and a structural test must not depend on that.
    fn normalized(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    /// The body of the item that starts with `signature`, up to the closing brace in column 0.
    fn body_of(source: &str, signature: &str) -> String {
        let start = source
            .find(signature)
            .unwrap_or_else(|| panic!("no `{signature}`"));
        let rest = &source[start..];
        let end = rest.find("\n}\n").expect("the item ends");
        rest[..end].to_owned()
    }

    #[test]
    fn the_windows_commands_read_the_catalog_the_design_assigns_them() {
        let source = normalized(include_str!("apps.rs"));
        // Read-only paths merge the private sources; a missing official cache is an empty one.
        for signature in [
            "pub(crate) async fn open_official_app(",
            "pub(crate) async fn installed_apps(",
            "pub(crate) fn quick_actions_catalog(",
            "pub(crate) fn duplicate_candidates(",
        ] {
            let body = body_of(&source, signature);
            assert!(body.contains("effective_catalog("), "{signature}");
            assert!(!body.contains("official_catalog("), "{signature}");
            assert!(!body.contains("appNoCatalog"), "{signature}");
        }
        // Closing acts on running processes and stays official-only (section 10).
        let close = body_of(&source, "pub(crate) async fn close_official_app(");
        assert!(close.contains("official_catalog("));
        assert!(!close.contains("effective_catalog("));
        // The install and update detection take the official catalog type, never the merged list.
        for signature in [
            "pub(crate) fn detect_catalog_app(",
            "pub(crate) fn detect_catalog_update(",
            "fn install_detection(",
            "fn update_detection(",
        ] {
            let signature_text = body_of(&source, signature);
            assert!(signature_text.contains("catalog: &Catalog"), "{signature}");
            assert!(!signature_text.contains("Effective"), "{signature}");
        }
    }
}
