use std::collections::BTreeMap;

use crate::{
    config::LocalApp,
    ipc::AppSnapshot,
    quick_actions_menus::{Action, MenuCache},
};
use serde::Serialize;
#[cfg(windows)]
use tauri::{AppHandle, Manager, WebviewWindow};

pub(crate) struct CatalogApp {
    pub id: String,
    pub name: String,
    pub launchable: bool,
    pub icon_url: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Source {
    Catalog,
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
    actions: Option<Vec<Action>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_at: Option<String>,
}

impl QuickActionsApp {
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
    // Official catalog IDs are protocol IDs. Manual apps use the saved launch ID,
    // not the table row's display ID. There is no name/path-to-protocol-ID mapping.
    // Catalog beats local for a shared ID; a live registration provides the current name and menu.
    let mut apps = BTreeMap::new();
    let local = local.into_iter().map(|app| {
        let icon_url = app.icon.as_ref().and_then(|_| local_icon(&app.id));
        (app.id, app.name, Source::Local, true, icon_url)
    });
    let catalog = catalog.into_iter().map(|app| {
        (
            app.id,
            app.name,
            Source::Catalog,
            app.launchable,
            app.icon_url,
        )
    });
    for (id, name, source, launchable, icon_url) in local.chain(catalog) {
        apps.insert(
            id.clone(),
            QuickActionsApp::new(id, name, source, launchable, icon_url),
        );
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
        app.actions = Some(entry.menu.iter().map(Action::from).collect());
    }
    for app in apps.values_mut().filter(|app| !app.connected) {
        if let Some(menu) = cache.apps.get(&app.id) {
            app.actions = Some(menu.items.clone());
            app.seen_at = Some(menu.seen_at.clone());
        }
    }
    apps.into_values().collect()
}

#[cfg(windows)]
async fn read_apps(app: AppHandle, with_local_icons: bool) -> Result<Vec<QuickActionsApp>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let hub = app.state::<crate::ipc::Hub>();
        let catalog = crate::apps::quick_actions_catalog(app.clone(), &hub);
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
#[tauri::command]
pub(crate) async fn launch_quick_actions_app(
    window: WebviewWindow,
    id: String,
) -> Result<(), String> {
    use crate::quick_actions::{LABEL, authorize};
    const NOT_LAUNCHABLE: &str = "nexo.quickActions.notLaunchable";
    const LAUNCH_FAILED: &str = "nexo.quickActions.launchFailed";

    authorize(LABEL, window.label())?;
    let app = window.app_handle().clone();
    let target = read_apps(app.clone(), false)
        .await
        .map_err(|_| LAUNCH_FAILED)?
        .into_iter()
        .find(|app| app.id == id && app.launchable)
        .ok_or(NOT_LAUNCHABLE)?;

    match target.source {
        Source::Catalog => {
            crate::apps::open_official_app(app.clone(), id, app.state(), app.state())
                .await
                .map(|_| ())
        }
        Source::Local => {
            // The original command still authorizes reads only via main and
            // revalidates the saved executable. The widget supplies an ID, never a path.
            let main = app.get_webview_window("main").ok_or(LAUNCH_FAILED)?;
            crate::local_apps::windows::local_app_open(app, main, id).await
        }
        Source::Connected => return Err(NOT_LAUNCHABLE.into()),
    }
    .map_err(|_| LAUNCH_FAILED.into())
}

#[cfg(test)]
#[path = "quick_actions_apps_tests.rs"]
mod tests;
