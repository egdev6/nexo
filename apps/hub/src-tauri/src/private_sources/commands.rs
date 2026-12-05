//! The Tauri commands of private sources (docs/private-sources.md section 5).
//!
//! All of them are for the main window only: custom commands sit outside Tauri capabilities,
//! the quick-actions widget is denied anything not on its list, and each command still checks
//! the window label itself, as `config::store` does. They all get what they work with from
//! [`Context::new`], which checks the label first, so no command can skip it.
//!
//! The webview never supplies a path, a cache path or raw catalog or signature bytes: it names
//! sources by the ids it was given and files by the tokens a dialog produced. Native code does
//! the fetching, verifying, parsing, caching and image validation, and tells the main window
//! with `private-sources-changed` when something it shows may have changed.
use super::cache::Cache;
use super::effective;
use super::images;
use super::service::{
    self, CheckOutcome, CheckRequest, Clock, Env, ImageWork, PickedFile, REFUSED, Runtime,
    SourceCatalog, SourceRow,
};
use super::system::{SystemFiles, pick_path};
use crate::config::{ConfigLock, Store};
use crate::install_http::HttpTransport;
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

/// Sent to the main window when a refresh, a confirm, a removal or a picture download ended.
pub(crate) const CHANGED_EVENT: &str = "private-sources-changed";
const DIALOG_FAILED: &str = "nexo.privateSource.dialogFailed";

/// What the dialog is for.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum PickKind {
    Catalog,
    Key,
}

/// The state of the module, managed by the app: one HTTPS client and what lives in memory.
pub(crate) struct PrivateSources {
    transport: Arc<HttpTransport>,
    runtime: Arc<Runtime>,
}

impl PrivateSources {
    pub(crate) fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            transport: Arc::new(HttpTransport::new()?),
            runtime: Arc::new(Runtime::default()),
        })
    }
}

/// Only the main window may use these commands.
pub(crate) fn authorize(label: &str) -> Result<(), String> {
    (label == "main")
        .then_some(())
        .ok_or_else(|| REFUSED.to_owned())
}

/// What one command works with, owned so it can move into a blocking task.
struct Context {
    store: Store,
    root: PathBuf,
    cache: Cache,
    transport: Arc<HttpTransport>,
    runtime: Arc<Runtime>,
    files: SystemFiles,
    platform: String,
    /// The ids the official catalog serves here, for the precedence rule; none when its cache is
    /// missing or unusable.
    official: Vec<String>,
}

impl Context {
    /// The only way to get at private sources: it checks the window first.
    fn new(
        app: &AppHandle,
        window: &WebviewWindow,
        state: &State<'_, PrivateSources>,
    ) -> Result<Self, String> {
        authorize(window.label())?;
        let data = app.path().app_data_dir().map_err(|_| REFUSED.to_owned())?;
        let root = data.join("private-sources");
        let platform = crate::platform::platform_key().unwrap_or_default();
        Ok(Self {
            store: crate::config::store(app, window)?,
            cache: Cache::new(root.clone()),
            root,
            transport: state.transport.clone(),
            runtime: state.runtime.clone(),
            files: SystemFiles,
            official: effective::official_ids(&data, &platform),
            platform,
        })
    }

    fn env<'a>(&'a self, lock: &'a ConfigLock) -> Env<'a, HttpTransport, SystemFiles> {
        Env {
            network: &*self.transport,
            files: &self.files,
            store: &self.store,
            config_lock: lock,
            cache: &self.cache,
            runtime: &self.runtime,
            platform: &self.platform,
            official: &self.official,
            clock: Clock::now(),
        }
    }
}

fn notify(app: &AppHandle) {
    if let Err(error) = app.emit_to("main", CHANGED_EVENT, ()) {
        eprintln!("could not tell the main window that private sources changed: {error}");
    }
}

/// Download the pictures of the sources whose copy was replaced, in the background, and tell the
/// main window when they are in. A source that was removed, replaced or checked again meanwhile
/// gets nothing from the work planned before: see [`service::sync_images`].
fn start_images(app: &AppHandle, context: &Context, work: Vec<ImageWork>) {
    if work.is_empty() {
        return;
    }
    let (transport, cache, store, runtime, app) = (
        context.transport.clone(),
        Cache::new(context.root.clone()),
        context.store.clone(),
        context.runtime.clone(),
        app.clone(),
    );
    tauri::async_runtime::spawn(async move {
        for work in &work {
            service::sync_images(&*transport, &cache, &runtime, &store, work).await;
        }
        notify(&app);
    });
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job)
        .await
        .map_err(|_| REFUSED.to_owned())?
}

/// Delete the cache directories of sources that no entry owns. Called once at start.
pub(crate) fn cleanup_at_start(app: &AppHandle) {
    let Ok(root) = app
        .path()
        .app_data_dir()
        .map(|dir| dir.join("private-sources"))
    else {
        return;
    };
    let Ok(directory) = app.path().app_config_dir() else {
        return;
    };
    let Some(state) = app.try_state::<PrivateSources>() else {
        return;
    };
    let store = Store::new(directory.join("config.json"));
    let cache = Cache::new(root);
    let lock = app.state::<ConfigLock>();
    let env = Env {
        network: &*state.transport,
        files: &SystemFiles,
        store: &store,
        config_lock: &lock,
        cache: &cache,
        runtime: &state.runtime,
        platform: "",
        official: &[],
        clock: Clock::now(),
    };
    if let Err(error) = service::cleanup_orphans(&env) {
        eprintln!("could not clean up private source caches: {error}");
    }
}

/// Open the native dialog for a catalog file or a `.pub` file. The webview gets a token and the
/// file name, never the path; `None` means the user cancelled.
#[tauri::command]
pub(crate) async fn private_source_pick_file(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    kind: PickKind,
) -> Result<Option<PickedFile>, String> {
    let context = Context::new(&app, &window, &state)?;
    #[cfg(windows)]
    let owner = window.hwnd().map_err(|_| DIALOG_FAILED.to_owned())?.0 as isize;
    #[cfg(not(windows))]
    let owner = 0_isize;
    blocking(move || {
        // Never hold a lock while the dialog is open.
        let Some(path) = pick_path(owner, kind)? else {
            return Ok(None);
        };
        let lock = app.state::<ConfigLock>();
        let env = context.env(&lock);
        match kind {
            PickKind::Catalog => service::pick_catalog(&env, &path),
            PickKind::Key => service::pick_key(&env, &path),
        }
        .map(Some)
    })
    .await
}

/// Fetch, verify and parse a location and key (or an existing source and a new key); store
/// nothing and return what to show, with a token for [`private_source_confirm`].
#[tauri::command]
pub(crate) async fn private_source_check(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    request: CheckRequest,
) -> Result<CheckOutcome, String> {
    let context = Context::new(&app, &window, &state)?;
    let lock = app.state::<ConfigLock>();
    let env = context.env(&lock);
    service::check(&env, request).await
}

/// Turn the previewed check into a stored source (with its label) or a key replacement, and
/// start the picture downloads in the background.
#[tauri::command]
pub(crate) async fn private_source_confirm(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    token: String,
    label: Option<String>,
) -> Result<SourceRow, String> {
    let context = Context::new(&app, &window, &state)?;
    let handle = app.clone();
    let (context, done) = blocking(move || {
        let lock = handle.state::<ConfigLock>();
        let done = service::confirm(&context.env(&lock), &token, label.as_deref())?;
        Ok((context, done))
    })
    .await?;
    start_images(&app, &context, done.images.into_iter().collect());
    notify(&app);
    Ok(done.row)
}

/// Every source with its state.
#[tauri::command]
pub(crate) async fn private_source_list(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
) -> Result<Vec<SourceRow>, String> {
    let context = Context::new(&app, &window, &state)?;
    blocking(move || {
        let lock = app.state::<ConfigLock>();
        service::list(&context.env(&lock))
    })
    .await
}

/// Check one source, or all of them at once when no id is given; each ends in its own state.
/// Returns every source as it is afterwards.
#[tauri::command]
pub(crate) async fn private_source_refresh(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    id: Option<String>,
) -> Result<Vec<SourceRow>, String> {
    let context = Context::new(&app, &window, &state)?;
    let lock = app.state::<ConfigLock>();
    let work = {
        let env = context.env(&lock);
        match id {
            Some(id) => service::refresh(&env, &id)
                .await?
                .images
                .into_iter()
                .collect(),
            None => service::refresh_all(&env).await?,
        }
    };
    start_images(&app, &context, work);
    notify(&app);
    let handle = app.clone();
    blocking(move || {
        let lock = handle.state::<ConfigLock>();
        service::list(&context.env(&lock))
    })
    .await
}

/// Remove a source: its entry first, then its cache and pictures. Local apps linked to its apps
/// keep working.
#[tauri::command]
pub(crate) async fn private_source_remove(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    id: String,
) -> Result<(), String> {
    let context = Context::new(&app, &window, &state)?;
    let handle = app.clone();
    blocking(move || {
        let lock = handle.state::<ConfigLock>();
        service::remove(&context.env(&lock), &id)
    })
    .await?;
    notify(&app);
    Ok(())
}

/// One validated picture of an app, as a data URL, or `null` when there is none: the first
/// source, in the order added, that serves the app owns its pictures.
#[tauri::command]
pub(crate) async fn private_app_image(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
    app_id: String,
    kind: images::Kind,
) -> Result<Option<String>, String> {
    let context = Context::new(&app, &window, &state)?;
    blocking(move || {
        let lock = app.state::<ConfigLock>();
        Ok(service::app_image(&context.env(&lock), &app_id, kind))
    })
    .await
}

/// The apps the private sources serve, per source with its state, projected for the catalog view,
/// "My apps", the news and the widget settings. Only what the precedence rule does not ignore is
/// listed, in the order the sources were added, and nothing is fetched or changed: the webview
/// asks again when `private-sources-changed` arrives and when the official catalog has loaded,
/// because the official ids decide the precedence.
#[tauri::command]
pub(crate) async fn private_catalog_apps(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, PrivateSources>,
) -> Result<Vec<SourceCatalog>, String> {
    let context = Context::new(&app, &window, &state)?;
    blocking(move || {
        let lock = app.state::<ConfigLock>();
        service::catalog_apps(&context.env(&lock))
    })
    .await
}

#[cfg(test)]
#[path = "commands_tests.rs"]
mod tests;
