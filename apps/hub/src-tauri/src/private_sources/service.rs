//! The operations on private sources (docs/private-sources.md sections 2 to 7).
//!
//! Everything the webview can ask for ends here: native code does all the fetching, verifying,
//! parsing, caching and image validation, and the webview never supplies a path, a cache path or
//! raw catalog or signature bytes. Files and keys picked in a dialog and previews live here under
//! opaque tokens with a 10-minute lifetime, as for local apps.
//!
//! Two rules shape the order of writes. Adding writes the cache first and the entry second, and
//! removing deletes the entry first and the directory second, so a stop half way leaves a
//! directory without an entry, which is deleted at start, never an entry without a cache that
//! could not be told from a source that was never loaded.
use super::cache::Cache;
use super::entry::{self, Location, MAX_SOURCES, PrivateSource};
use super::fetch::{Fetched, SIGNATURE_BYTES, fetch};
use super::files::{ReadError, SourceFiles, checked_path, read_file};
use super::images::{self, Job};
use super::join::{Job as Task, join_all};
use super::key::PinnedKey;
use super::state::{Attempt, SourceState};
use super::verify::{self, Verified};
use crate::config::{ConfigLock, Store};
use crate::install_download::Network;
use nexo_catalog::{PrivateCatalogV5, project_private_catalog_v5};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(crate) const REFUSED: &str = "nexo.privateSource.refused";
pub(crate) const NOT_FOUND: &str = "nexo.privateSource.notFound";
pub(crate) const INVALID_LOCATION: &str = "nexo.privateSource.invalidLocation";
pub(crate) const INVALID_KEY: &str = "nexo.privateSource.invalidKey";
pub(crate) const INVALID_LABEL: &str = "nexo.privateSource.invalidLabel";
pub(crate) const DUPLICATE_LOCATION: &str = "nexo.privateSource.duplicateLocation";
pub(crate) const LIMIT_REACHED: &str = "nexo.privateSource.limitReached";
pub(crate) const EXPIRED: &str = "nexo.privateSource.expired";
pub(crate) const STORAGE_FAILED: &str = "nexo.privateSource.storageFailed";
pub(crate) const SAME_KEY: &str = "nexo.privateSource.sameKey";
pub(crate) const CHANGED: &str = "nexo.privateSource.changed";
pub(crate) const FILE_MISSING: &str = "nexo.privateSource.fileMissing";
pub(crate) const FILE_REFUSED: &str = "nexo.privateSource.fileRefused";

/// How long a picked file or a preview waits for the user, as for local apps.
pub(crate) const LIFETIME: Duration = Duration::from_secs(600);
/// Picked files and keys kept at once.
const MAX_PICKS: usize = 4;

/// The two clocks the operations read: the wall clock for dates and the monotonic one for the
/// lifetime of tokens. Tests set both.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Clock {
    pub unix: i64,
    pub instant: Instant,
}

impl Clock {
    pub(crate) fn now() -> Self {
        Self {
            unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64),
            instant: Instant::now(),
        }
    }
}

/// What an operation works with. Native code builds it from the app; tests build it from fakes.
pub(crate) struct Env<'a, N, F> {
    pub network: &'a N,
    pub files: &'a F,
    pub store: &'a Store,
    pub config_lock: &'a ConfigLock,
    pub cache: &'a Cache,
    pub runtime: &'a Runtime,
    /// The updater platform key of this machine, such as `windows-x86_64`.
    pub platform: &'a str,
    pub clock: Clock,
}

// ---- in-memory state ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Status {
    pub state: SourceState,
    /// When the latest check ended, as Unix seconds.
    pub checked_at: i64,
}

#[derive(Clone)]
enum Target {
    New {
        location: Location,
        key: PinnedKey,
    },
    Repin {
        /// The source as it was when the review began. The copy was fetched from its place with
        /// the new key, so it may only replace the copy of this very source: not of another that
        /// took its id meanwhile.
        source: PrivateSource,
        key: PinnedKey,
    },
}

#[derive(Clone)]
struct Pending {
    token: String,
    created: Instant,
    target: Target,
    verified: Verified,
}

#[derive(Clone)]
enum Picked {
    Catalog(Location),
    Key(PinnedKey),
}

struct Pick {
    token: String,
    created: Instant,
    what: Picked,
}

#[derive(Default)]
struct Memory {
    status: HashMap<String, Status>,
    preview: Option<Pending>,
    picks: Vec<Pick>,
    /// The newest picture work scheduled for each source: older work for it is out of date.
    images: HashMap<String, u64>,
    next_images: u64,
}

/// What lives in memory between calls: the latest result of each source's check, the one preview
/// waiting to be confirmed and the files picked in a dialog. A lock serializes the short
/// sections that decide what is stored; no section holds it across a wait.
#[derive(Default)]
pub(crate) struct Runtime {
    commit: Mutex<()>,
    memory: Mutex<Memory>,
}

impl Runtime {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn commit(&self) -> MutexGuard<'_, ()> {
        self.commit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn status(&self, id: &str) -> Option<Status> {
        self.memory().status.get(id).cloned()
    }

    fn set_status(&self, id: &str, state: SourceState, checked_at: i64) {
        self.memory()
            .status
            .insert(id.to_owned(), Status { state, checked_at });
    }

    fn forget(&self, id: &str) {
        let mut memory = self.memory();
        memory.status.remove(id);
        memory.images.remove(id);
    }

    /// Schedule picture work for a source: any older work for it is out of date from now on.
    /// Called under the commit lock, in the same step that replaces the copy the work is planned
    /// from.
    fn schedule_images(&self, id: &str) -> u64 {
        let mut memory = self.memory();
        memory.next_images += 1;
        let generation = memory.next_images;
        memory.images.insert(id.to_owned(), generation);
        generation
    }

    fn is_newest_images(&self, id: &str, generation: u64) -> bool {
        self.memory().images.get(id) == Some(&generation)
    }

    fn put_preview(&self, pending: Pending) {
        self.memory().preview = Some(pending);
    }

    /// The preview for `token`, if it is still fresh. An expired one is dropped.
    fn preview(&self, token: &str, now: Instant) -> Option<Pending> {
        let mut memory = self.memory();
        let current = memory.preview.as_ref()?;
        if now.saturating_duration_since(current.created) >= LIFETIME {
            memory.preview = None;
            return None;
        }
        (current.token == token).then(|| current.clone())
    }

    fn drop_preview(&self, token: &str) {
        let mut memory = self.memory();
        if memory.preview.as_ref().is_some_and(|p| p.token == token) {
            memory.preview = None;
        }
    }

    fn add_pick(&self, token: String, what: Picked, now: Instant) {
        let mut memory = self.memory();
        memory
            .picks
            .retain(|pick| now.saturating_duration_since(pick.created) < LIFETIME);
        memory.picks.push(Pick {
            token,
            created: now,
            what,
        });
        let excess = memory.picks.len().saturating_sub(MAX_PICKS);
        memory.picks.drain(..excess);
    }

    fn pick(&self, token: &str, now: Instant) -> Option<Picked> {
        self.memory()
            .picks
            .iter()
            .find(|pick| {
                pick.token == token && now.saturating_duration_since(pick.created) < LIFETIME
            })
            .map(|pick| pick.what.clone())
    }
}

fn new_token() -> Result<String, String> {
    crate::local_apps::selection_tokens::random_token().map_err(|_| REFUSED.to_owned())
}

// ---- what the webview receives -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PickedFile {
    pub token: String,
    /// The file name, never its path.
    pub name: String,
    /// For a key file: the id of the key it holds.
    pub key_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSummary {
    pub id: String,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CopyInfo {
    /// The `generatedAt` of the copy in use.
    pub generated_at: String,
    /// When that copy was accepted.
    pub verified_at: String,
}

/// A source with its state, as Settings lists it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SourceRow {
    pub id: String,
    pub label: String,
    /// `{ "type": "url" | "file", "value": … }`.
    pub location: Value,
    pub key_id: String,
    /// The full key, for **Show full key**.
    pub public_key: String,
    pub added_at: String,
    pub state: SourceState,
    /// When the latest check in this run ended; `None` before the first one.
    pub checked_at: Option<String>,
    /// The verified copy that serves, whatever the state; `None` when there is none.
    pub copy: Option<CopyInfo>,
    /// The apps that copy serves on this platform.
    pub apps: Vec<AppSummary>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PreviewApp {
    pub id: String,
    pub name: String,
    /// The version for this platform, or `None` when the app has no entry for it.
    pub version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Warning {
    /// The app has no entry for this OS, so it will not appear.
    NoEntryForThisOs { app_id: String },
    /// The app carries install fields; nothing reads them in this phase.
    InstallFieldsUnused { app_id: String },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preview {
    pub token: String,
    pub location: Value,
    pub key_id: String,
    pub public_key: String,
    /// For a key review: the id of the key pinned now.
    pub previous_key_id: Option<String>,
    /// For a key review: the source being reviewed, and its label.
    pub source_id: Option<String>,
    pub label: Option<String>,
    pub generated_at: String,
    pub apps: Vec<PreviewApp>,
    pub warnings: Vec<Warning>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum CheckOutcome {
    /// Everything verified: show it and wait for the user. Nothing is stored.
    Preview(Preview),
    /// What the check found, to show as the error; `state` is one of the failing states.
    Failed { state: SourceState },
}

/// The pictures to fetch after a copy was accepted, for the source as it was stored then.
///
/// It runs in the background and may outlive that source, so it carries what it was planned for
/// and which scheduling it is; see [`sync_images`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImageWork {
    pub source: PrivateSource,
    pub jobs: Vec<Job>,
    /// Newer work for the same source replaces this one.
    generation: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Refreshed {
    pub row: SourceRow,
    /// Present when the copy was replaced: the pictures to sync, in the background.
    pub images: Option<ImageWork>,
}

// ---- what the webview sends --------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum LocationInput {
    /// A web address typed or pasted.
    Url { value: String },
    /// A catalog file picked in the dialog.
    File { token: String },
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum KeyInput {
    /// A key typed or pasted.
    Text { value: String },
    /// A `.pub` file picked in the dialog.
    File { token: String },
}

/// Either a new source (`location`) or an existing one whose key is being reviewed
/// (`source_id`): never both.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct CheckRequest {
    pub source_id: Option<String>,
    pub location: Option<LocationInput>,
    pub key: KeyInput,
}

// ---- helpers -----------------------------------------------------------------------------------

fn timestamp<N, F>(env: &Env<'_, N, F>) -> Result<String, String> {
    nexo_catalog::format_generated_at(env.clock.unix).ok_or_else(|| REFUSED.to_owned())
}

fn find_source<N, F>(env: &Env<'_, N, F>, id: &str) -> Result<PrivateSource, String> {
    entry::sources(&env.store.private_sources_raw()?)
        .into_iter()
        .find(|source| source.id == id)
        .ok_or_else(|| NOT_FOUND.to_owned())
}

fn file_name(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_owned()
}

fn read_error(error: ReadError) -> String {
    match error {
        ReadError::Missing => FILE_MISSING,
        _ => FILE_REFUSED,
    }
    .to_owned()
}

fn apps_served(document: &PrivateCatalogV5, platform: &str) -> Vec<AppSummary> {
    project_private_catalog_v5(document, platform)
        .apps
        .into_iter()
        .map(|app| AppSummary {
            id: app.id,
            name: app.name,
            version: app.version,
        })
        .collect()
}

fn warnings(document: &PrivateCatalogV5, platform: &str) -> Vec<Warning> {
    let mut found = Vec::new();
    for app in &document.apps {
        match app.platforms.get(platform) {
            None => found.push(Warning::NoEntryForThisOs {
                app_id: app.id.clone(),
            }),
            Some(entry)
                if entry.installer_url.is_some()
                    || entry.latest_json_url.is_some()
                    || entry.updater_public_key.is_some() =>
            {
                found.push(Warning::InstallFieldsUnused {
                    app_id: app.id.clone(),
                });
            }
            Some(_) => {}
        }
    }
    found
}

fn preview_apps(document: &PrivateCatalogV5, platform: &str) -> Vec<PreviewApp> {
    document
        .apps
        .iter()
        .map(|app| PreviewApp {
            id: app.id.clone(),
            name: app.name.clone(),
            version: app
                .platforms
                .get(platform)
                .map(|entry| entry.version.clone()),
        })
        .collect()
}

fn image_work<N, F>(env: &Env<'_, N, F>, source: &PrivateSource, verified: &Verified) -> ImageWork {
    ImageWork {
        source: source.clone(),
        jobs: images::plan(&project_private_catalog_v5(
            &verified.document,
            env.platform,
        )),
        generation: env.runtime.schedule_images(&source.id),
    }
}

/// Fetch a location and judge what arrived against a key: steps 1 to 4 of section 2 and the
/// future guard. Freshness is judged against the cache where the result is committed.
async fn judge<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
    location: &Location,
    key: &PinnedKey,
) -> Result<Verified, Attempt> {
    match fetch(env.network, env.files, location).await {
        Fetched::Unreadable => Err(Attempt::Unreadable),
        Fetched::Pair { catalog, signature } => {
            verify::verify(key, catalog, signature.as_deref(), env.clock.unix)
                .map_err(Attempt::Rejected)
        }
    }
}

fn row<N, F>(env: &Env<'_, N, F>, source: &PrivateSource) -> SourceRow {
    let copy = env.cache.read(&source.id, &source.key);
    let recorded = env.runtime.status(&source.id);
    // A recorded "verified" with no copy behind it (the cache was lost) is not verified.
    let state = match &recorded {
        Some(status) if !(status.state == SourceState::Verified && copy.is_none()) => {
            status.state.clone()
        }
        _ => SourceState::initial(copy.is_some()),
    };
    SourceRow {
        id: source.id.clone(),
        label: source.label.clone(),
        location: source.location.to_value(),
        key_id: source.key.id().to_string(),
        public_key: source.key.canonical().to_owned(),
        added_at: source.added_at.clone(),
        state,
        checked_at: recorded
            .and_then(|status| nexo_catalog::format_generated_at(status.checked_at)),
        apps: copy
            .as_ref()
            .map(|copy| apps_served(&copy.verified.document, env.platform))
            .unwrap_or_default(),
        copy: copy.map(|copy| CopyInfo {
            generated_at: copy.verified.document.generated_at,
            verified_at: copy.verified_at,
        }),
    }
}

// ---- picking files -----------------------------------------------------------------------------

/// Register a catalog file chosen in the dialog: it must pass the local-file policy now (and is
/// checked again at every read). The webview gets a token and the file name, never the path.
pub(crate) fn pick_catalog<N, F: SourceFiles>(
    env: &Env<'_, N, F>,
    path: &str,
) -> Result<PickedFile, String> {
    let location = Location::file(path).map_err(|_| INVALID_LOCATION.to_owned())?;
    checked_path(env.files, location.value()).map_err(read_error)?;
    let token = new_token()?;
    env.runtime.add_pick(
        token.clone(),
        Picked::Catalog(location.clone()),
        env.clock.instant,
    );
    Ok(PickedFile {
        token,
        name: file_name(location.value()),
        key_id: None,
    })
}

/// Register a `.pub` file chosen in the dialog: read through the same policy, parsed, and kept
/// as a key under a token. The key id is returned so it can be shown at once.
pub(crate) fn pick_key<N, F: SourceFiles>(
    env: &Env<'_, N, F>,
    path: &str,
) -> Result<PickedFile, String> {
    let location = Location::file(path).map_err(|_| INVALID_LOCATION.to_owned())?;
    let bytes = read_file(env.files, &location, SIGNATURE_BYTES).map_err(|error| match error {
        ReadError::TooLarge => INVALID_KEY.to_owned(),
        other => read_error(other),
    })?;
    let text = String::from_utf8(bytes).map_err(|_| INVALID_KEY.to_owned())?;
    let key = PinnedKey::parse(&text).map_err(|_| INVALID_KEY.to_owned())?;
    let token = new_token()?;
    let key_id = key.id().to_string();
    env.runtime
        .add_pick(token.clone(), Picked::Key(key), env.clock.instant);
    Ok(PickedFile {
        token,
        name: file_name(location.value()),
        key_id: Some(key_id),
    })
}

fn resolve_key<N, F>(env: &Env<'_, N, F>, input: KeyInput) -> Result<PinnedKey, String> {
    match input {
        KeyInput::Text { value } => PinnedKey::parse(&value).map_err(|_| INVALID_KEY.to_owned()),
        KeyInput::File { token } => match env.runtime.pick(&token, env.clock.instant) {
            Some(Picked::Key(key)) => Ok(key),
            _ => Err(EXPIRED.to_owned()),
        },
    }
}

fn resolve_location<N, F>(env: &Env<'_, N, F>, input: LocationInput) -> Result<Location, String> {
    match input {
        LocationInput::Url { value } => {
            Location::url(&value).map_err(|_| INVALID_LOCATION.to_owned())
        }
        LocationInput::File { token } => match env.runtime.pick(&token, env.clock.instant) {
            Some(Picked::Catalog(location)) => Ok(location),
            _ => Err(EXPIRED.to_owned()),
        },
    }
}

// ---- check -------------------------------------------------------------------------------------

/// Fetch, verify and parse for a location and a key, or for an existing source and a new key.
/// Nothing is stored and no picture is requested: the result waits, under a token, for
/// [`confirm`]. A new preview replaces the previous one.
pub(crate) async fn check<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
    request: CheckRequest,
) -> Result<CheckOutcome, String> {
    let key = resolve_key(env, request.key)?;
    match (request.source_id, request.location) {
        (None, Some(location)) => check_new(env, resolve_location(env, location)?, key).await,
        (Some(id), None) => check_repin(env, &id, key).await,
        _ => Err(REFUSED.to_owned()),
    }
}

async fn check_new<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
    location: Location,
    key: PinnedKey,
) -> Result<CheckOutcome, String> {
    let existing = entry::sources(&env.store.private_sources_raw()?);
    if existing
        .iter()
        .any(|source| source.location.same(&location))
    {
        return Err(DUPLICATE_LOCATION.to_owned());
    }
    if existing.len() >= MAX_SOURCES {
        return Err(LIMIT_REACHED.to_owned());
    }
    // A first load accepts any valid `generatedAt`: there is no copy to be older than.
    let verified = match judge(env, &location, &key).await {
        Ok(verified) => verified,
        Err(attempt) => {
            return Ok(CheckOutcome::Failed {
                state: SourceState::after(false, attempt),
            });
        }
    };
    let token = new_token()?;
    let preview = Preview {
        token: token.clone(),
        location: location.to_value(),
        key_id: key.id().to_string(),
        public_key: key.canonical().to_owned(),
        previous_key_id: None,
        source_id: None,
        label: None,
        generated_at: verified.document.generated_at.clone(),
        apps: preview_apps(&verified.document, env.platform),
        warnings: warnings(&verified.document, env.platform),
    };
    env.runtime.put_preview(Pending {
        token,
        created: env.clock.instant,
        target: Target::New { location, key },
        verified,
    });
    Ok(CheckOutcome::Preview(preview))
}

async fn check_repin<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
    id: &str,
    key: PinnedKey,
) -> Result<CheckOutcome, String> {
    let source = find_source(env, id)?;
    if key == source.key {
        return Err(SAME_KEY.to_owned());
    }
    let current = env.cache.read(&source.id, &source.key);
    let has_copy = current.is_some();
    let verified = match judge(env, &source.location, &key).await {
        Ok(verified) => verified,
        Err(attempt) => {
            return Ok(CheckOutcome::Failed {
                state: SourceState::after(has_copy, attempt),
            });
        }
    };
    // A re-pin follows the same freshness rule as any later load.
    if let Err(rejection) = verify::check_fresh(
        &verified,
        current.as_ref().map(|copy| copy.verified.generated_at),
    ) {
        return Ok(CheckOutcome::Failed {
            state: SourceState::after(true, Attempt::Rejected(rejection)),
        });
    }
    let token = new_token()?;
    let preview = Preview {
        token: token.clone(),
        location: source.location.to_value(),
        key_id: key.id().to_string(),
        public_key: key.canonical().to_owned(),
        previous_key_id: Some(source.key.id().to_string()),
        source_id: Some(source.id.clone()),
        label: Some(source.label.clone()),
        generated_at: verified.document.generated_at.clone(),
        apps: preview_apps(&verified.document, env.platform),
        warnings: warnings(&verified.document, env.platform),
    };
    env.runtime.put_preview(Pending {
        token,
        created: env.clock.instant,
        target: Target::Repin { source, key },
        verified,
    });
    Ok(CheckOutcome::Preview(preview))
}

// ---- confirm -----------------------------------------------------------------------------------

/// Turn the previewed result into a stored source, or replace a source's key and cached copy
/// together. `label` is required for a new source and ignored for a key review. On any failure
/// nothing is left changed and the preview stays valid until it expires.
pub(crate) fn confirm<N, F>(
    env: &Env<'_, N, F>,
    token: &str,
    label: Option<&str>,
) -> Result<Refreshed, String> {
    // The token is checked inside the lock, so of two confirms of one preview at the same moment
    // the second finds it already used.
    let _commit = env.runtime.commit();
    let pending = env
        .runtime
        .preview(token, env.clock.instant)
        .ok_or_else(|| EXPIRED.to_owned())?;
    let now = timestamp(env)?;
    let source = match pending.target.clone() {
        Target::New { location, key } => {
            let label = label
                .and_then(entry::valid_label)
                .ok_or_else(|| INVALID_LABEL.to_owned())?;
            env.config_lock.with_store(env.store, |store| {
                add_source(env, store, &pending.verified, location, key, label, &now)
            })?
        }
        Target::Repin {
            source: reviewed,
            key,
        } => env.config_lock.with_store(env.store, |store| {
            replace_key(env, store, &pending.verified, &reviewed, key, &now)
        })?,
    };
    env.runtime.drop_preview(token);
    env.runtime
        .set_status(&source.id, SourceState::Verified, env.clock.unix);
    Ok(Refreshed {
        images: Some(image_work(env, &source, &pending.verified)),
        row: row(env, &source),
    })
}

/// Cache first, then the entry. If the entry cannot be written the cache is removed again.
fn add_source<N, F>(
    env: &Env<'_, N, F>,
    store: &Store,
    verified: &Verified,
    location: Location,
    key: PinnedKey,
    label: String,
    now: &str,
) -> Result<PrivateSource, String> {
    let raw = store.private_sources_raw()?;
    let existing = entry::sources(&raw);
    if existing
        .iter()
        .any(|source| source.location.same(&location))
    {
        return Err(DUPLICATE_LOCATION.to_owned());
    }
    if existing.len() >= MAX_SOURCES {
        return Err(LIMIT_REACHED.to_owned());
    }
    let source = PrivateSource {
        id: entry::next_id(&raw),
        label,
        location,
        key,
        added_at: now.to_owned(),
    };
    // Whatever an unfinished source left under this id is not this source's.
    env.cache
        .remove(&source.id)
        .map_err(|_| STORAGE_FAILED.to_owned())?;
    env.cache
        .write(&source.id, verified, now)
        .map_err(|_| STORAGE_FAILED.to_owned())?;
    let stored = store.mutate_private_sources(|entries| {
        entries.push(source.to_value());
        Ok(())
    });
    if let Err(error) = stored {
        let _ = env.cache.remove(&source.id);
        return Err(error);
    }
    Ok(source)
}

/// Replace the pinned key and the cached copy together: the copy first, then the entry, and the
/// previous copy is put back if the entry cannot be written. Unknown fields of the entry stay.
fn replace_key<N, F>(
    env: &Env<'_, N, F>,
    store: &Store,
    verified: &Verified,
    reviewed: &PrivateSource,
    key: PinnedKey,
    now: &str,
) -> Result<PrivateSource, String> {
    let id = reviewed.id.as_str();
    let source = entry::sources(&store.private_sources_raw()?)
        .into_iter()
        .find(|source| source.id == id)
        .ok_or_else(|| NOT_FOUND.to_owned())?;
    // What was reviewed is what is stored: the same source (id, key and place), not another that
    // took its id meanwhile, and the copy still passes the freshness rule. Otherwise the user
    // decided on something that no longer holds.
    let current = env.cache.read(id, &source.key);
    if !source.same_origin(reviewed)
        || verify::check_fresh(
            verified,
            current.as_ref().map(|copy| copy.verified.generated_at),
        )
        .is_err()
    {
        return Err(CHANGED.to_owned());
    }
    env.cache
        .write(id, verified, now)
        .map_err(|_| STORAGE_FAILED.to_owned())?;
    let stored = store.mutate_private_sources(|entries| {
        let entry = entries
            .iter_mut()
            .find(|entry| {
                entry.get("id").and_then(Value::as_str) == Some(id)
                    && PrivateSource::from_value(entry)
                        .is_some_and(|stored| stored.same_origin(reviewed))
            })
            .and_then(Value::as_object_mut)
            .ok_or_else(|| NOT_FOUND.to_owned())?;
        entry.insert("publicKey".into(), json!(key.canonical()));
        entry.insert("keyId".into(), json!(key.id().to_string()));
        Ok(())
    });
    if let Err(error) = stored {
        // Without a previous copy, the new one reads as none under the old key: nothing to undo.
        if let Some(copy) = current {
            let _ = env.cache.write(id, &copy.verified, &copy.verified_at);
        }
        return Err(error);
    }
    Ok(PrivateSource { key, ..source })
}

// ---- refresh -----------------------------------------------------------------------------------

/// Check one source and apply the result: a document that passes replaces the cached copy;
/// anything else is ignored, the last verified copy keeps serving and the state carries the
/// warning until a later check verifies.
pub(crate) async fn refresh<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
    id: &str,
) -> Result<Refreshed, String> {
    let source = find_source(env, id)?;
    let judged = judge(env, &source.location, &source.key).await;
    commit_refresh(env, &source, judged)
}

fn commit_refresh<N, F>(
    env: &Env<'_, N, F>,
    source: &PrivateSource,
    judged: Result<Verified, Attempt>,
) -> Result<Refreshed, String> {
    let _commit = env.runtime.commit();
    // The source may have been removed, had its key replaced or been replaced by another that took
    // its id while the files were in flight: only the source that was checked, in the place it
    // was fetched from, may receive what was fetched for it.
    let current = entry::sources(&env.store.private_sources_raw()?)
        .into_iter()
        .find(|stored| stored.same_origin(source))
        .ok_or_else(|| NOT_FOUND.to_owned())?;
    let copy = env.cache.read(&current.id, &current.key);
    let has_copy = copy.is_some();
    let mut accepted = None;
    let attempt = match judged {
        Err(attempt) => attempt,
        Ok(verified) => match verify::check_fresh(
            &verified,
            copy.as_ref().map(|copy| copy.verified.generated_at),
        ) {
            Err(rejection) => Attempt::Rejected(rejection),
            Ok(()) => {
                env.cache
                    .write(&current.id, &verified, &timestamp(env)?)
                    .map_err(|_| STORAGE_FAILED.to_owned())?;
                accepted = Some(verified);
                Attempt::Accepted
            }
        },
    };
    env.runtime.set_status(
        &current.id,
        SourceState::after(has_copy, attempt),
        env.clock.unix,
    );
    Ok(Refreshed {
        images: accepted
            .as_ref()
            .map(|verified| image_work(env, &current, verified)),
        row: row(env, &current),
    })
}

/// Check every source at once. A source that fails does not delay or affect another: each ends
/// in its own state. Returns the pictures to sync for the sources whose copy was replaced.
pub(crate) async fn refresh_all<N: Network, F: SourceFiles>(
    env: &Env<'_, N, F>,
) -> Result<Vec<ImageWork>, String> {
    let ids: Vec<String> = entry::sources(&env.store.private_sources_raw()?)
        .into_iter()
        .map(|source| source.id)
        .collect();
    let jobs: Vec<Task<'_, Result<Refreshed, String>>> = ids
        .iter()
        .map(|id| Box::pin(refresh(env, id)) as Task<'_, _>)
        .collect();
    Ok(join_all(jobs)
        .await
        .into_iter()
        .filter_map(|result| result.ok()?.images)
        .collect())
}

// ---- pictures ----------------------------------------------------------------------------------

/// What lets the picture sync act only while its work is the newest for a source that is still
/// stored as it was planned: it takes the commit lock for each guarded step, so a confirm, a
/// refresh that replaces the copy and a removal wait for the step and then see its result, and
/// checks both the stored entry and the scheduling.
struct Current<'a> {
    runtime: &'a Runtime,
    store: &'a Store,
    work: &'a ImageWork,
}

impl images::Guard for Current<'_> {
    fn while_current<T>(&self, action: impl FnOnce() -> T) -> Option<T> {
        let _commit = self.runtime.commit();
        // A configuration that cannot be read says nothing about the source: treat it as changed.
        let stored = entry::sources(&self.store.private_sources_raw().ok()?);
        let current = self
            .runtime
            .is_newest_images(&self.work.source.id, self.work.generation)
            && stored
                .iter()
                .any(|source| source.same_origin(&self.work.source));
        current.then(action)
    }
}

/// Bring the pictures of a source in line with `work`, in the background of a confirm or a
/// refresh. Nothing is written, made or deleted unless the source is still stored as the work was
/// planned for it (same id, key and place) and no newer work for it was scheduled: a removed
/// source gets no folder back, a source added under its id never receives the pictures of the one
/// before, and an older sync never prunes what a newer one stored.
pub(crate) async fn sync_images<N: Network>(
    network: &N,
    cache: &Cache,
    runtime: &Runtime,
    store: &Store,
    work: &ImageWork,
) -> Vec<(Job, images::Outcome)> {
    images::sync(
        network,
        cache,
        &work.source.id,
        &work.jobs,
        &Current {
            runtime,
            store,
            work,
        },
    )
    .await
}

/// One picture of an app as a data URL, or `None`.
///
/// The pictures belong to the first source, in the order added, whose verified copy serves the
/// app on this platform: a later source with the same id is ignored whole (section 6), so there
/// is no fallback to its pictures when the first has none. How the official catalog ranks against
/// private sources is the effective catalog's business, not this function's.
pub(crate) fn app_image<N, F>(
    env: &Env<'_, N, F>,
    app_id: &str,
    kind: images::Kind,
) -> Option<String> {
    for source in entry::sources(&env.store.private_sources_raw().ok()?) {
        let Some(copy) = env.cache.read(&source.id, &source.key) else {
            continue;
        };
        let served = project_private_catalog_v5(&copy.verified.document, env.platform);
        let Some(app) = served.apps.into_iter().find(|app| app.id == app_id) else {
            continue;
        };
        let url = match kind {
            images::Kind::Icon => app.icon_url,
            images::Kind::Art => app.art_url,
        }?;
        return images::data_url(
            env.cache,
            &source.id,
            &Job {
                app_id: app_id.to_owned(),
                kind,
                url,
            },
        );
    }
    None
}

// ---- remove, list, start -----------------------------------------------------------------------

/// Remove a source: the entry first, then its directory (cache and pictures). Local apps linked
/// to one of its apps by protocol id are not touched.
pub(crate) fn remove<N, F>(env: &Env<'_, N, F>, id: &str) -> Result<(), String> {
    let _commit = env.runtime.commit();
    env.config_lock.with_store(env.store, |store| {
        let source = entry::sources(&store.private_sources_raw()?)
            .into_iter()
            .find(|source| source.id == id)
            .ok_or_else(|| NOT_FOUND.to_owned())?;
        store.mutate_private_sources(|entries| {
            entries.retain(|entry| {
                entry.get("id").and_then(Value::as_str) != Some(source.id.as_str())
            });
            Ok(())
        })
    })?;
    env.runtime.forget(id);
    // The source is gone from the config; a directory that cannot be deleted now is deleted at
    // the next start, like a removed local app's icon.
    if let Err(error) = env.cache.remove(id) {
        eprintln!("could not delete the cache of a removed private source: {error}");
    }
    Ok(())
}

/// Every valid source with its state, in the order added.
pub(crate) fn list<N, F>(env: &Env<'_, N, F>) -> Result<Vec<SourceRow>, String> {
    Ok(entry::sources(&env.store.private_sources_raw()?)
        .iter()
        .map(|source| row(env, source))
        .collect())
}

/// Delete the cache directories no entry owns. Entries this version ignores still own theirs.
pub(crate) fn cleanup_orphans<N, F>(env: &Env<'_, N, F>) -> Result<usize, String> {
    let _commit = env.runtime.commit();
    let owned: HashSet<String> = env
        .store
        .private_sources_raw()?
        .iter()
        .filter_map(|entry| entry.get("id")?.as_str().map(str::to_owned))
        .collect();
    env.cache.remove_orphans(&owned)
}

#[cfg(test)]
#[path = "service_tests.rs"]
mod tests;
