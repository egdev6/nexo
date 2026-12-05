use std::collections::BTreeMap;

use crate::{
    config::LocalApp,
    ipc::AppSnapshot,
    private_sources::effective::{EffectiveApp, Provider},
    quick_actions_menus::{Action, MenuCache},
};
use serde::Serialize;
#[cfg(windows)]
use tauri::{AppHandle, Manager, WebviewWindow};

/// The private source that lists an app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PrivateOrigin {
    pub id: String,
    pub label: String,
}

pub(crate) struct CatalogApp {
    pub id: String,
    pub name: String,
    pub launchable: bool,
    pub icon_url: Option<String>,
    pub actions: Option<Vec<nexo_catalog::CatalogAction>>,
    /// The private source that lists the app; `None` for an app of the official catalog.
    pub private_source: Option<PrivateOrigin>,
}

impl CatalogApp {
    #[cfg(test)]
    pub(crate) fn installed(app: nexo_catalog::CatalogApp, launchable: bool) -> Self {
        Self {
            id: app.id,
            name: app.name,
            launchable,
            icon_url: app.icon_url,
            actions: app.actions,
            private_source: None,
        }
    }

    /// An installed app of the effective catalog. An official app keeps the https address of its
    /// icon. A private app's icon is the data URL of its cached picture, looked up by source, app
    /// and the address the catalog wrote; when there is none the row has no icon, because the
    /// widget must never be handed an address a private catalog chose.
    pub(crate) fn from_effective(
        app: EffectiveApp,
        launchable: bool,
        private_icon: impl FnOnce(&str, &str, &str) -> Option<String>,
    ) -> Self {
        let (private_source, icon_url) = match app.provider {
            Provider::Official => (None, app.icon_url),
            Provider::Source { id, label } => {
                let icon = app
                    .icon_url
                    .as_deref()
                    .and_then(|url| private_icon(&id, &app.id, url));
                (Some(PrivateOrigin { id, label }), icon)
            }
        };
        Self {
            id: app.id,
            name: app.name,
            launchable,
            icon_url,
            actions: app.actions,
            private_source,
        }
    }
}

#[derive(Serialize)]
#[serde(untagged)]
enum QuickAction {
    Menu(Action),
    Catalog(nexo_catalog::CatalogAction),
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Catalog,
    Private,
    Local,
    Connected,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct QuickActionsApp {
    id: String,
    name: String,
    source: Source,
    connected: bool,
    responsive: bool,
    launchable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon_url: Option<String>,
    actions: Option<Vec<QuickAction>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_at: Option<String>,
    /// For a private app: the source that lists it, by the id Nexo generated and its label.
    #[serde(skip_serializing_if = "Option::is_none")]
    source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_label: Option<String>,
    #[serde(skip)]
    local_launch_id: Option<String>,
}

impl QuickActionsApp {
    fn local_launch_id(&self) -> Option<&str> {
        self.local_launch_id.as_deref()
    }

    fn new(
        id: String,
        name: String,
        source: Source,
        launchable: bool,
        icon_url: Option<String>,
    ) -> Self {
        Self {
            id,
            name,
            source,
            connected: false,
            responsive: false,
            launchable,
            icon_url,
            actions: None,
            seen_at: None,
            source_id: None,
            source_label: None,
            local_launch_id: None,
        }
    }
}

fn merge_apps(
    catalog: Vec<CatalogApp>,
    local: Vec<LocalApp>,
    connected: Vec<AppSnapshot>,
    cache: &MenuCache,
    local_icon: impl Fn(&str) -> Option<String>,
) -> Vec<QuickActionsApp> {
    // Manual apps keep the saved ID for launch and icon lookup even when the
    // widget uses an explicit protocol ID. An installed catalog entry, official or private, beats
    // local for a shared ID; the effective catalog already holds each ID once.
    let mut apps = BTreeMap::new();
    for app in local {
        let icon_url = app.icon.as_ref().and_then(|_| local_icon(&app.id));
        let id = app.protocol_id.unwrap_or_else(|| app.id.clone());
        let mut row = QuickActionsApp::new(id.clone(), app.name, Source::Local, true, icon_url);
        row.local_launch_id = Some(app.id);
        apps.insert(id, row);
    }
    for app in catalog {
        let source = if app.private_source.is_some() {
            Source::Private
        } else {
            Source::Catalog
        };
        let mut row = QuickActionsApp::new(
            app.id.clone(),
            app.name,
            source,
            app.launchable,
            app.icon_url,
        );
        if let Some(origin) = app.private_source {
            row.source_id = Some(origin.id);
            row.source_label = Some(origin.label);
        }
        row.actions = app
            .actions
            .map(|actions| actions.into_iter().map(QuickAction::Catalog).collect());
        apps.insert(app.id, row);
    }
    for entry in connected {
        let id = entry.app.id;
        let name = entry.app.name;
        let app = apps.entry(id.clone()).or_insert_with(|| {
            QuickActionsApp::new(id, name.clone(), Source::Connected, false, None)
        });
        app.name = name;
        app.connected = true;
        app.responsive = entry.responsive;
        app.actions = Some(
            entry
                .menu
                .iter()
                .map(Action::from)
                .map(QuickAction::Menu)
                .collect(),
        );
    }
    // An empty live or declared list is authoritative, not a cache miss.
    for app in apps.values_mut().filter(|app| app.actions.is_none()) {
        if let Some(menu) = cache.apps.get(&app.id) {
            app.actions = Some(menu.items.iter().cloned().map(QuickAction::Menu).collect());
            app.seen_at = Some(menu.seen_at.clone());
        }
    }
    apps.into_values().collect()
}

#[cfg(windows)]
async fn read_apps(app: AppHandle, with_local_icons: bool) -> Result<Vec<QuickActionsApp>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let hub = app.state::<crate::ipc::Hub>();
        let catalog = crate::apps::quick_actions_catalog(app.clone(), &hub, with_local_icons);
        let local = crate::quick_actions::saved_settings(&app).local_apps;
        let connected = hub.snapshot().apps;
        // The list uses only saved local IDs and the same main-window store guard
        // as the local icon command. Launches do not need any icon reads.
        let main = with_local_icons
            .then(|| app.get_webview_window("main"))
            .flatten();
        merge_apps(catalog, local, connected, &hub.cached_menus(), |id| {
            crate::local_apps::windows::saved_local_icon(&app, main.as_ref()?, id)
                .ok()
                .flatten()
        })
    })
    .await
    .map_err(|error| error.to_string())
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn quick_actions_apps(
    window: WebviewWindow,
) -> Result<Vec<QuickActionsApp>, String> {
    crate::quick_actions::authorize_invoke(window.label(), "quick_actions_apps")?;
    read_apps(window.app_handle().clone(), true).await
}

#[cfg(windows)]
const NOT_LAUNCHABLE: &str = "nexo.quickActions.notLaunchable";
#[cfg(windows)]
const LAUNCH_FAILED: &str = "nexo.quickActions.launchFailed";

#[cfg(windows)]
async fn launch_target(app: &AppHandle, id: &str) -> Result<QuickActionsApp, String> {
    read_apps(app.clone(), false)
        .await
        .map_err(|_| LAUNCH_FAILED)?
        .into_iter()
        .find(|app| app.id == id && app.launchable)
        .ok_or_else(|| NOT_LAUNCHABLE.into())
}

#[cfg(windows)]
async fn launch(app: AppHandle, target: QuickActionsApp) -> Result<(), String> {
    match target.source {
        // A private app opens through the same command: it resolves the executable from the
        // app's own registry detection hint, whichever source lists it.
        Source::Catalog | Source::Private => {
            crate::apps::open_official_app(app.clone(), target.id, app.state(), app.state())
                .await
                .map(|_| ())
        }
        Source::Local => {
            // The original command still authorizes reads only via main and
            // revalidates the saved executable. The widget supplies an ID, never a path.
            let main = app.get_webview_window("main").ok_or(LAUNCH_FAILED)?;
            let local_id = target.local_launch_id().ok_or(NOT_LAUNCHABLE)?;
            crate::local_apps::windows::local_app_open(app, main, local_id.to_owned()).await
        }
        Source::Connected => return Err(NOT_LAUNCHABLE.into()),
    }
    .map_err(|_| LAUNCH_FAILED.into())
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn launch_quick_actions_app(
    window: WebviewWindow,
    id: String,
) -> Result<(), String> {
    crate::quick_actions::authorize_invoke(window.label(), "launch_quick_actions_app")?;
    let app = window.app_handle().clone();
    let target = launch_target(&app, &id).await?;
    launch(app, target).await
}

#[cfg(windows)]
#[tauri::command]
pub(crate) async fn run_quick_action(
    window: WebviewWindow,
    id: String,
    item_id: String,
    request_id: String,
    generation: Option<u64>,
    menu_revision: Option<u64>,
) -> Result<(), String> {
    use crate::{ipc::Hub, quick_actions_pending::WidgetAction};

    crate::quick_actions::authorize_invoke(window.label(), "run_quick_action")?;
    let requested_at = tokio::time::Instant::now();
    let app = window.app_handle().clone();
    if !crate::quick_actions::begin_action_feedback(&app, &request_id) {
        return Err("nexo.quickActions.unavailable".into());
    }
    let hub = app.state::<Hub>().inner().clone();
    let action = WidgetAction {
        id,
        item_id,
        request_id,
    };
    if hub.send_quick_action(&action, generation.zip(menu_revision))? {
        return Ok(());
    }

    let target = launch_target(&app, &action.id).await?;
    if hub.defer_quick_action(action.clone(), requested_at)? && launch(app, target).await.is_err() {
        hub.quick_action_launch_failed(&action);
    }
    Ok(())
}

#[cfg(test)]
#[path = "quick_actions_apps_tests.rs"]
mod tests;
