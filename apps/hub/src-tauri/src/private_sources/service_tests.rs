use super::*;
use crate::install_download::{Network, NetworkError, Response};
use crate::private_sources::images::Kind;
use crate::private_sources::test_support::*;
use crate::private_sources::verify::SignatureProblem;
use serde_json::{Value, json};
use std::cell::Cell;
use std::path::PathBuf;

/// An hour after `generatedAt` of `doc_1`: 2026-12-01T10:30:00Z.
const T0: i64 = 1_796_117_400 + 3600;
const T0_TEXT: &str = "2026-12-01T10:30:00Z";
/// A change a test makes to what the host serves.
type Setup = Box<dyn Fn(&World)>;

const FILE: &str = "C:\\Catalogs\\catalog.json";
const KEY_FILE: &str = "C:\\Catalogs\\owner.pub";

struct World {
    scratch: Scratch,
    store: Store,
    lock: ConfigLock,
    cache: Cache,
    network: FakeNetwork,
    files: FakeFiles,
    runtime: Runtime,
    unix: Cell<i64>,
    ahead: Cell<Duration>,
    base: Instant,
}

impl World {
    fn new() -> Self {
        let scratch = Scratch::new();
        Self {
            store: Store::new(scratch.0.join("config").join("config.json")),
            cache: Cache::new(scratch.0.join("data").join("private-sources")),
            scratch,
            lock: ConfigLock::default(),
            network: FakeNetwork::new(),
            files: FakeFiles::new(),
            runtime: Runtime::default(),
            unix: Cell::new(T0),
            ahead: Cell::new(Duration::ZERO),
            base: Instant::now(),
        }
    }

    fn env(&self) -> Env<'_, FakeNetwork, FakeFiles> {
        self.env_official(&[])
    }

    /// The environment while the official catalog serves `official`.
    fn env_official<'a>(&'a self, official: &'a [String]) -> Env<'a, FakeNetwork, FakeFiles> {
        Env {
            network: &self.network,
            files: &self.files,
            store: &self.store,
            config_lock: &self.lock,
            cache: &self.cache,
            runtime: &self.runtime,
            platform: "windows-x86_64",
            official,
            clock: Clock {
                unix: self.unix.get(),
                instant: self.base + self.ahead.get(),
            },
        }
    }

    fn config_path(&self) -> PathBuf {
        self.scratch.0.join("config").join("config.json")
    }

    fn cache_root(&self) -> PathBuf {
        self.scratch.0.join("data").join("private-sources")
    }

    fn config(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.config_path()).unwrap()).unwrap()
    }

    fn write_config(&self, value: &Value) {
        std::fs::create_dir_all(self.config_path().parent().unwrap()).unwrap();
        std::fs::write(self.config_path(), value.to_string()).unwrap();
    }

    fn entries(&self) -> Vec<Value> {
        self.store.private_sources_raw().unwrap()
    }

    fn serve(&self, doc: &Doc) {
        self.network.serve_doc(URL, doc);
    }

    fn copy_text(&self, id: &str, key: &PinnedKey) -> Option<Vec<u8>> {
        self.cache
            .read(id, key)
            .map(|copy| copy.verified.text.into_bytes())
    }

    fn row(&self, id: &str) -> SourceRow {
        list(&self.env())
            .unwrap()
            .into_iter()
            .find(|row| row.id == id)
            .unwrap()
    }
}

fn request(url: &str, key: &PinnedKey) -> CheckRequest {
    CheckRequest {
        source_id: None,
        location: Some(LocationInput::Url { value: url.into() }),
        key: KeyInput::Text {
            value: key.canonical().into(),
        },
    }
}

fn review(id: &str, key: &PinnedKey) -> CheckRequest {
    CheckRequest {
        source_id: Some(id.into()),
        location: None,
        key: KeyInput::Text {
            value: key.canonical().into(),
        },
    }
}

fn preview(outcome: CheckOutcome) -> Preview {
    match outcome {
        CheckOutcome::Preview(preview) => preview,
        other => panic!("expected a preview, got {other:?}"),
    }
}

fn failed(outcome: CheckOutcome) -> SourceState {
    match outcome {
        CheckOutcome::Failed { state } => state,
        other => panic!("expected a failure, got {other:?}"),
    }
}

/// Check and confirm a URL source signed by key A; `doc_1` is served.
async fn add(world: &World, label: &str) -> SourceRow {
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    confirm(&world.env(), &shown.token, Some(label))
        .unwrap()
        .row
}

async fn refreshed(world: &World, id: &str) -> Refreshed {
    refresh(&world.env(), id).await.unwrap()
}

fn entry_of(label: &str) -> Value {
    json!({
        "id": "private-1",
        "label": label,
        "location": {"type": "url", "value": URL},
        "publicKey": key_a().canonical(),
        "keyId": key_a().id().to_string(),
        "addedAt": T0_TEXT
    })
}

// ---- adding: check, preview, confirm -----------------------------------------------------------

#[tokio::test]
async fn checking_a_url_source_previews_label_key_date_and_apps_and_stores_nothing() {
    let world = World::new();
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    assert_eq!(shown.location, json!({"type": "url", "value": URL}));
    assert_eq!(shown.key_id, key_a().id().to_string());
    assert_eq!(shown.public_key, key_a().canonical());
    assert_eq!(shown.generated_at, "2026-12-01T09:30:00Z");
    assert_eq!(shown.previous_key_id, None);
    assert_eq!((shown.source_id, shown.label), (None, None));
    assert_eq!(
        shown.apps,
        [
            PreviewApp {
                id: "example-app".into(),
                name: "Example App".into(),
                version: Some("1.0.0".into()),
                actions: 2,
                ignored: None
            },
            PreviewApp {
                id: "second-app".into(),
                name: "Second App".into(),
                version: Some("2.0.0".into()),
                actions: 0,
                ignored: None
            },
        ]
    );
    assert_eq!(shown.warnings, []);
    assert_eq!(shown.token.len(), 32);
    // Nothing is stored and no picture is requested: only the two files were fetched.
    assert!(!world.config_path().exists());
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    assert!(!world.scratch.0.join("data").exists());
    let mut requests = world.network.requests();
    requests.sort();
    assert_eq!(requests, [URL, SIGNATURE_URL]);
    assert_eq!(list(&world.env()).unwrap(), vec![]);
}

#[test]
fn a_preview_warns_about_missing_platform_entries_and_unused_install_fields() {
    let document = nexo_catalog::parse_private_catalog_v5(include_str!(
        "../../../../../crates/nexo-catalog/fixtures/private-v5.json"
    ))
    .unwrap();
    // Windows: the second app carries install fields that nothing reads in this phase.
    assert_eq!(
        warnings(&document, "windows-x86_64", &Ignored::new()),
        [Warning::InstallFieldsUnused {
            app_id: "with-install-fields".into()
        }]
    );
    // macOS: the first app has an entry without install fields, the second has none for this OS.
    assert_eq!(
        warnings(&document, "darwin-aarch64", &Ignored::new()),
        [Warning::NoEntryForThisOs {
            app_id: "with-install-fields".into()
        }]
    );
    assert_eq!(
        warnings(&document, "linux-x86_64", &Ignored::new()),
        [
            Warning::NoEntryForThisOs {
                app_id: "example-app".into()
            },
            Warning::NoEntryForThisOs {
                app_id: "with-install-fields".into()
            },
        ]
    );
    let apps = preview_apps(&document, "darwin-aarch64", &Ignored::new());
    assert_eq!(apps[0].version.as_deref(), Some("0.9.0"));
    assert_eq!(apps[1].version, None);
    assert_eq!(
        serde_json::to_value(Warning::NoEntryForThisOs { app_id: "x".into() }).unwrap(),
        json!({"kind": "noEntryForThisOs", "appId": "x"})
    );
}

#[tokio::test]
async fn a_preview_on_another_os_lists_every_app_and_warns_for_each_that_will_not_appear() {
    let world = World::new();
    world.serve(&doc_1());
    let mut env = world.env();
    env.platform = "darwin-aarch64";
    let shown = preview(check(&env, request(URL, &key_a())).await.unwrap());
    assert_eq!(shown.apps.len(), 2);
    assert!(shown.apps.iter().all(|app| app.version.is_none()));
    assert_eq!(
        shown.warnings,
        [
            Warning::NoEntryForThisOs {
                app_id: "example-app".into()
            },
            Warning::NoEntryForThisOs {
                app_id: "second-app".into()
            },
        ]
    );
}

#[tokio::test]
async fn confirming_stores_the_cache_and_the_entry_and_the_source_is_verified() {
    let world = World::new();
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    let done = confirm(&world.env(), &shown.token, Some("  My apps  ")).unwrap();
    // The entry is exactly the documented shape, with a trimmed label and the confirm time.
    assert_eq!(world.entries(), [entry_of("My apps")]);
    // The cache holds the verbatim catalog and signature.
    let copy = world.cache.read("private-1", &key_a()).unwrap();
    assert_eq!(copy.verified.text.as_bytes(), doc_1().catalog);
    assert_eq!(copy.verified.signature.as_bytes(), doc_1().signature);
    assert_eq!(copy.verified_at, T0_TEXT);
    // The row says so, and the pictures to fetch are named for the background task.
    let row = done.row;
    assert_eq!(row.id, "private-1");
    assert_eq!(row.label, "My apps");
    assert_eq!(row.state, SourceState::Verified);
    assert_eq!(row.key_id, key_a().id().to_string());
    assert_eq!(row.public_key, key_a().canonical());
    assert_eq!(row.added_at, T0_TEXT);
    assert_eq!(row.checked_at.as_deref(), Some(T0_TEXT));
    assert_eq!(
        row.copy,
        Some(CopyInfo {
            generated_at: "2026-12-01T09:30:00Z".into(),
            verified_at: T0_TEXT.into()
        })
    );
    assert_eq!(
        row.apps,
        [
            AppSummary {
                id: "example-app".into(),
                name: "Example App".into(),
                version: "1.0.0".into(),
                actions: 2,
                ignored: None
            },
            AppSummary {
                id: "second-app".into(),
                name: "Second App".into(),
                version: "2.0.0".into(),
                actions: 0,
                ignored: None
            },
        ]
    );
    let work = done.images.unwrap();
    assert_eq!(work.source.id, "private-1");
    assert_eq!(work.source.label, "My apps");
    assert_eq!(work.source.location, Location::Url(URL.into()));
    assert_eq!(work.jobs.len(), 3);
    assert_eq!(work.jobs[0].kind, Kind::Icon);
    // The settings document keeps its version and gained only the array.
    assert_eq!(world.config()["version"], 4);
    assert_eq!(
        world.config()["privateSources"],
        json!([entry_of("My apps")])
    );
}

#[tokio::test]
async fn a_label_is_required_and_a_bad_one_leaves_the_preview_usable() {
    let world = World::new();
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    for bad in [
        None,
        Some(""),
        Some("   "),
        Some("a\nb"),
        Some("\u{202e}evil"),
    ] {
        assert_eq!(
            confirm(&world.env(), &shown.token, bad).unwrap_err(),
            INVALID_LABEL,
            "{bad:?}"
        );
        assert!(!world.config_path().exists());
        assert!(!world.cache.source_dir("private-1").unwrap().exists());
    }
    let too_long = "a".repeat(61);
    assert_eq!(
        confirm(&world.env(), &shown.token, Some(&too_long)).unwrap_err(),
        INVALID_LABEL
    );
    // The same preview still works once the label is fixed.
    let sixty = "a".repeat(60);
    assert_eq!(
        confirm(&world.env(), &shown.token, Some(&sixty))
            .unwrap()
            .row
            .label,
        sixty
    );
}

#[tokio::test]
async fn a_preview_is_confirmed_once_within_ten_minutes_and_a_newer_check_replaces_it() {
    let world = World::new();
    world.serve(&doc_1());
    let first = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    // A wrong token never confirms anything.
    assert_eq!(
        confirm(&world.env(), "0".repeat(32).as_str(), Some("x")).unwrap_err(),
        EXPIRED
    );
    assert_eq!(confirm(&world.env(), "", Some("x")).unwrap_err(), EXPIRED);
    // A newer preview replaces it: the old token stops working.
    let second = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    assert_ne!(first.token, second.token);
    assert_eq!(
        confirm(&world.env(), &first.token, Some("x")).unwrap_err(),
        EXPIRED
    );
    // The token works once.
    confirm(&world.env(), &second.token, Some("Mine")).unwrap();
    assert_eq!(
        confirm(&world.env(), &second.token, Some("Again")).unwrap_err(),
        EXPIRED
    );
    assert_eq!(world.entries().len(), 1);

    // Ten minutes is the limit.
    let other = World::new();
    other.serve(&doc_1());
    let shown = preview(check(&other.env(), request(URL, &key_a())).await.unwrap());
    other.ahead.set(Duration::from_secs(599));
    assert!(confirm(&other.env(), &shown.token, Some("Mine")).is_ok());
    let late = World::new();
    late.serve(&doc_1());
    let shown = preview(check(&late.env(), request(URL, &key_a())).await.unwrap());
    late.ahead.set(Duration::from_secs(600));
    assert_eq!(
        confirm(&late.env(), &shown.token, Some("Mine")).unwrap_err(),
        EXPIRED
    );
    assert!(!late.config_path().exists());
}

#[tokio::test]
async fn confirming_one_preview_from_several_threads_at_once_adds_one_source() {
    let world = World::new();
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    let env = world.env();
    let results: Vec<Result<Refreshed, String>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|_| scope.spawn(|| confirm(&env, &shown.token, Some("Mine"))))
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect()
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    // The others find the preview already used: a clean "expired", not a second source.
    for error in results.iter().filter_map(|result| result.as_ref().err()) {
        assert_eq!(error, EXPIRED);
    }
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert!(world.cache.read("private-1", &key_a()).is_some());
}

#[tokio::test]
async fn a_check_that_fails_reports_the_state_it_found_and_stores_nothing() {
    let cases: Vec<(&str, Setup, SourceState)> = vec![
        (
            "no connection",
            Box::new(|w| w.network.serve(URL, Reply::Network)),
            SourceState::Unreachable,
        ),
        (
            "an error status",
            Box::new(|w| w.network.serve(URL, Reply::Status)),
            SourceState::Unreachable,
        ),
        (
            "no signature file",
            Box::new(|w| w.network.serve(SIGNATURE_URL, Reply::Status)),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Missing,
            },
        ),
        (
            "a tampered catalog",
            Box::new(|w| {
                let mut tampered = doc_1();
                tampered.catalog.push(b' ');
                w.network.serve_doc(URL, &tampered);
            }),
            SourceState::InvalidSignature {
                problem: SignatureProblem::Mismatch,
            },
        ),
        (
            "another key",
            Box::new(|w| w.network.serve_doc(URL, &doc_1_key_b())),
            SourceState::KeyChanged {
                found_key_id: key_b().id().to_string(),
            },
        ),
        (
            "a profile violation",
            Box::new(|w| w.network.serve_doc(URL, &doc_invalid())),
            SourceState::InvalidCatalog {
                error: "invalid id".into(),
            },
        ),
    ];
    for (name, change, expected) in cases {
        let world = World::new();
        world.serve(&doc_1());
        change(&world);
        let outcome = check(&world.env(), request(URL, &key_a())).await.unwrap();
        assert_eq!(failed(outcome), expected, "{name}");
        assert!(!world.config_path().exists(), "{name}");
        assert!(!world.scratch.0.join("data").exists(), "{name}");
        assert_eq!(world.runtime.status("private-1"), None, "{name}");
    }
}

#[tokio::test]
async fn a_first_load_accepts_any_generated_at_but_not_one_far_in_the_future() {
    // An old catalog is fine when nothing is cached: there is nothing for it to be older than.
    let world = World::new();
    world.network.serve_doc(URL, &doc_older());
    assert_eq!(
        preview(check(&world.env(), request(URL, &key_a())).await.unwrap()).generated_at,
        "2026-11-30T08:00:00Z"
    );
    // More than 24 hours ahead of the clock is an invalid catalog, even the first time.
    let early = World::new();
    early.serve(&doc_1());
    early.unix.set(1_796_117_400 - 86_400 - 1);
    assert_eq!(
        failed(check(&early.env(), request(URL, &key_a())).await.unwrap()),
        SourceState::InvalidCatalog {
            error: "generatedAt is more than 24 hours in the future".into()
        }
    );
    early.unix.set(1_796_117_400 - 86_400);
    assert!(matches!(
        check(&early.env(), request(URL, &key_a())).await.unwrap(),
        CheckOutcome::Preview(_)
    ));
}

#[tokio::test]
async fn a_location_already_added_is_refused_at_check_and_again_at_confirm() {
    let world = World::new();
    add(&world, "Mine").await;
    // The same place, written differently, is the same place.
    for same in [
        URL,
        "https://PRIVATE.example.com/nexo/catalog.json",
        "https://private.example.com:443/nexo/catalog.json",
    ] {
        assert_eq!(
            check(&world.env(), request(same, &key_a()))
                .await
                .unwrap_err(),
            DUPLICATE_LOCATION,
            "{same}"
        );
    }
    // Added behind the preview's back: confirm checks again, writes no cache and changes nothing.
    let other = World::new();
    other.serve(&doc_1());
    let shown = preview(check(&other.env(), request(URL, &key_a())).await.unwrap());
    other.write_config(&json!({"version": 4, "privateSources": [entry_of("Taken first")]}));
    assert_eq!(
        confirm(&other.env(), &shown.token, Some("Second")).unwrap_err(),
        DUPLICATE_LOCATION
    );
    assert_eq!(other.entries(), [entry_of("Taken first")]);
    assert!(!other.cache.source_dir("private-2").unwrap().exists());
}

#[tokio::test]
async fn a_ninth_source_is_refused_at_check_and_at_confirm() {
    let world = World::new();
    let entries: Vec<Value> = (1..=8)
        .map(|n| {
            let mut entry = entry_of(&format!("Source {n}"));
            entry["id"] = json!(format!("private-{n}"));
            entry["location"]["value"] = json!(format!("https://example.com/{n}.json"));
            entry
        })
        .collect();
    world.write_config(&json!({"version": 4, "privateSources": entries}));
    world.serve(&doc_1());
    assert_eq!(
        check(&world.env(), request(URL, &key_a()))
            .await
            .unwrap_err(),
        LIMIT_REACHED
    );

    let racing = World::new();
    racing.serve(&doc_1());
    let shown = preview(check(&racing.env(), request(URL, &key_a())).await.unwrap());
    racing.write_config(&json!({"version": 4, "privateSources": entries}));
    assert_eq!(
        confirm(&racing.env(), &shown.token, Some("Ninth")).unwrap_err(),
        LIMIT_REACHED
    );
    assert_eq!(racing.entries().len(), 8);
}

#[tokio::test]
async fn ids_are_generated_as_the_lowest_unused_number() {
    let world = World::new();
    let mut ids = vec![];
    for (n, label) in ["One", "Two", "Three"].iter().enumerate() {
        let url = format!("https://example.com/{n}/catalog.json");
        world.network.serve_doc(&url, &doc_1());
        let shown = preview(check(&world.env(), request(&url, &key_a())).await.unwrap());
        ids.push(
            confirm(&world.env(), &shown.token, Some(label))
                .unwrap()
                .row
                .id,
        );
    }
    assert_eq!(ids, ["private-1", "private-2", "private-3"]);
    remove(&world.env(), "private-2").unwrap();
    let url = "https://example.com/new/catalog.json";
    world.network.serve_doc(url, &doc_1());
    let shown = preview(check(&world.env(), request(url, &key_a())).await.unwrap());
    assert_eq!(
        confirm(&world.env(), &shown.token, Some("Four"))
            .unwrap()
            .row
            .id,
        "private-2"
    );
    // The array keeps the order added: precedence is array order.
    let labels: Vec<String> = list(&world.env())
        .unwrap()
        .into_iter()
        .map(|row| row.label)
        .collect();
    assert_eq!(labels, ["One", "Three", "Four"]);
}

#[tokio::test]
async fn a_failure_between_the_cache_and_the_entry_leaves_nothing_behind() {
    // The entry cannot be written (the array is something this version does not understand):
    // the cache that was written first is removed again.
    let world = World::new();
    world.serve(&doc_1());
    let shown = preview(check(&world.env(), request(URL, &key_a())).await.unwrap());
    world.write_config(&json!({"version": 4, "privateSources": "oops"}));
    assert_eq!(
        confirm(&world.env(), &shown.token, Some("Mine")).unwrap_err(),
        REFUSED
    );
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    assert_eq!(world.config()["privateSources"], "oops");
    assert_eq!(world.runtime.status("private-1"), None);

    // The cache cannot be written: the entry is never written.
    let blocked = World::new();
    blocked.serve(&doc_1());
    let shown = preview(check(&blocked.env(), request(URL, &key_a())).await.unwrap());
    std::fs::create_dir_all(blocked.scratch.0.join("data").join("private-sources")).unwrap();
    std::fs::write(
        blocked
            .scratch
            .0
            .join("data")
            .join("private-sources")
            .join("private-1"),
        b"in the way",
    )
    .unwrap();
    assert_eq!(
        confirm(&blocked.env(), &shown.token, Some("Mine")).unwrap_err(),
        STORAGE_FAILED
    );
    assert!(!blocked.config_path().exists());
    // The preview is still valid and works once the obstacle is gone.
    std::fs::remove_file(
        blocked
            .scratch
            .0
            .join("data")
            .join("private-sources")
            .join("private-1"),
    )
    .unwrap();
    assert!(confirm(&blocked.env(), &shown.token, Some("Mine")).is_ok());
}

// ---- files and keys picked in a dialog ---------------------------------------------------------

fn key_file_text() -> Vec<u8> {
    format!("{}\n", key_a().canonical()).into_bytes()
}

#[tokio::test]
async fn a_file_source_is_picked_checked_and_added_through_the_path_policy() {
    let world = World::new();
    world.files.add_pair(FILE, &doc_1());
    world.files.add_file(KEY_FILE, &key_file_text());
    let catalog = pick_catalog(&world.env(), FILE).unwrap();
    assert_eq!(catalog.name, "catalog.json");
    assert_eq!(catalog.key_id, None);
    let key = pick_key(&world.env(), KEY_FILE).unwrap();
    assert_eq!(key.name, "owner.pub");
    assert_eq!(key.key_id, Some(key_a().id().to_string()));
    assert_ne!(catalog.token, key.token);
    // The webview never learns a path.
    assert!(!format!("{catalog:?}{key:?}").contains("Catalogs"));

    let request = CheckRequest {
        source_id: None,
        location: Some(LocationInput::File {
            token: catalog.token,
        }),
        key: KeyInput::File { token: key.token },
    };
    let shown = preview(check(&world.env(), request).await.unwrap());
    assert_eq!(shown.location, json!({"type": "file", "value": FILE}));
    assert_eq!(shown.key_id, key_a().id().to_string());
    let done = confirm(&world.env(), &shown.token, Some("Local")).unwrap();
    assert_eq!(done.row.location, json!({"type": "file", "value": FILE}));
    assert_eq!(
        world.entries()[0]["location"],
        json!({"type": "file", "value": FILE})
    );
    // The network was never used, and later refreshes read the files again.
    assert!(world.network.requests().is_empty());
    world.files.add_pair(FILE, &doc_2());
    assert_eq!(
        refreshed(&world, "private-1")
            .await
            .row
            .copy
            .unwrap()
            .generated_at,
        "2026-12-02T10:00:00Z"
    );
}

#[tokio::test]
async fn a_file_source_is_checked_against_the_disk_at_every_read() {
    let world = World::new();
    world.files.add_pair(FILE, &doc_1());
    let token = pick_catalog(&world.env(), FILE).unwrap().token;
    let request = CheckRequest {
        source_id: None,
        location: Some(LocationInput::File { token }),
        key: KeyInput::Text {
            value: key_a().canonical().into(),
        },
    };
    let shown = preview(check(&world.env(), request).await.unwrap());
    confirm(&world.env(), &shown.token, Some("Local")).unwrap();
    // The file is replaced by a link afterwards: the policy applies on the next read.
    world.files.set(FILE, Node::Reparse);
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Offline
    );
    world.files.set(FILE, Node::File(doc_1().catalog));
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
}

#[test]
fn a_file_that_breaks_the_policy_is_refused_when_it_is_picked() {
    let world = World::new();
    world.files.add_pair("D:\\Catalogs\\catalog.json", &doc_1());
    world.files.add_file(FILE, b"x");
    world.files.set(FILE, Node::Reparse);
    for (path, code) in [
        ("D:\\Catalogs\\catalog.json", FILE_REFUSED),
        (FILE, FILE_REFUSED),
        ("C:\\Catalogs\\missing.json", FILE_MISSING),
        ("relative.json", INVALID_LOCATION),
        ("\\\\server\\share\\catalog.json", INVALID_LOCATION),
        ("C:\\..\\catalog.json", INVALID_LOCATION),
    ] {
        assert_eq!(
            pick_catalog(&world.env(), path).unwrap_err(),
            code,
            "{path}"
        );
    }
}

#[test]
fn a_key_file_must_be_a_key_within_the_size_limit_and_readable() {
    let world = World::new();
    world.files.add_file("C:\\Keys\\good.pub", &key_file_text());
    // The two-line form of a minisign file is a key too.
    let raw = String::from_utf8(base64_decode(key_a().canonical())).unwrap();
    world.files.add_file("C:\\Keys\\raw.pub", raw.as_bytes());
    world.files.add_file("C:\\Keys\\not-a-key.pub", b"hello");
    world
        .files
        .add_file("C:\\Keys\\binary.pub", &[0xff, 0xfe, 0x00]);
    world
        .files
        .add_file("C:\\Keys\\huge.pub", &vec![b'A'; 17 * 1024]);
    assert!(pick_key(&world.env(), "C:\\Keys\\good.pub").is_ok());
    assert_eq!(
        pick_key(&world.env(), "C:\\Keys\\raw.pub").unwrap().key_id,
        Some(key_a().id().to_string())
    );
    for (path, code) in [
        ("C:\\Keys\\not-a-key.pub", INVALID_KEY),
        ("C:\\Keys\\binary.pub", INVALID_KEY),
        ("C:\\Keys\\huge.pub", INVALID_KEY),
        ("C:\\Keys\\missing.pub", FILE_MISSING),
        ("D:\\Keys\\good.pub", FILE_REFUSED),
        ("keys.pub", INVALID_LOCATION),
    ] {
        assert_eq!(pick_key(&world.env(), path).unwrap_err(), code, "{path}");
    }
}

fn base64_decode(text: &str) -> Vec<u8> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    STANDARD.decode(text).unwrap()
}

#[tokio::test]
async fn picked_files_are_tokens_of_the_right_kind_that_expire() {
    let world = World::new();
    world.files.add_pair(FILE, &doc_1());
    world.files.add_file(KEY_FILE, &key_file_text());
    let catalog = pick_catalog(&world.env(), FILE).unwrap().token;
    let key = pick_key(&world.env(), KEY_FILE).unwrap().token;
    let url = |value: &str| LocationInput::Url {
        value: value.into(),
    };
    let text = KeyInput::Text {
        value: key_a().canonical().into(),
    };
    let attempt = |location: Option<LocationInput>, key: KeyInput| CheckRequest {
        source_id: None,
        location,
        key,
    };
    let cases = vec![
        // A key token is not a location and a catalog token is not a key.
        attempt(
            Some(LocationInput::File { token: key.clone() }),
            KeyInput::Text {
                value: key_a().canonical().into(),
            },
        ),
        attempt(
            Some(url(URL)),
            KeyInput::File {
                token: catalog.clone(),
            },
        ),
        // Unknown tokens.
        attempt(
            Some(LocationInput::File {
                token: "nope".into(),
            }),
            KeyInput::Text {
                value: key_a().canonical().into(),
            },
        ),
        attempt(
            Some(url(URL)),
            KeyInput::File {
                token: "nope".into(),
            },
        ),
    ];
    for case in cases {
        assert_eq!(check(&world.env(), case).await.unwrap_err(), EXPIRED);
    }
    // Bad text is a different error from a bad token.
    assert_eq!(
        check(
            &world.env(),
            attempt(Some(url("http://example.com/c.json")), text)
        )
        .await
        .unwrap_err(),
        INVALID_LOCATION
    );
    assert_eq!(
        check(
            &world.env(),
            attempt(
                Some(url(URL)),
                KeyInput::Text {
                    value: "not a key".into()
                }
            )
        )
        .await
        .unwrap_err(),
        INVALID_KEY
    );
    // After ten minutes both tokens are gone.
    world.ahead.set(Duration::from_secs(600));
    assert_eq!(
        check(
            &world.env(),
            attempt(
                Some(LocationInput::File { token: catalog }),
                KeyInput::File { token: key }
            )
        )
        .await
        .unwrap_err(),
        EXPIRED
    );
}

#[tokio::test]
async fn a_request_names_a_new_location_or_an_existing_source_never_both_or_neither() {
    let world = World::new();
    add(&world, "Mine").await;
    let key = || KeyInput::Text {
        value: key_b().canonical().into(),
    };
    for bad in [
        CheckRequest {
            source_id: None,
            location: None,
            key: key(),
        },
        CheckRequest {
            source_id: Some("private-1".into()),
            location: Some(LocationInput::Url {
                value: "https://example.com/c.json".into(),
            }),
            key: key(),
        },
    ] {
        assert_eq!(check(&world.env(), bad).await.unwrap_err(), REFUSED);
    }
}

#[test]
fn requests_from_the_webview_reject_unknown_fields_and_kinds() {
    let ok: CheckRequest = serde_json::from_value(json!({
        "location": {"type": "url", "value": "https://example.com/c.json"},
        "key": {"type": "text", "value": "k"}
    }))
    .unwrap();
    assert!(ok.source_id.is_none());
    let review: CheckRequest = serde_json::from_value(
        json!({"sourceId": "private-1", "key": {"type": "file", "token": "t"}}),
    )
    .unwrap();
    assert_eq!(review.source_id.as_deref(), Some("private-1"));
    for bad in [
        json!({"key": {"type": "text", "value": "k"}, "path": "C:\\x.json"}),
        json!({"key": {"type": "text", "value": "k"}, "cachePath": "C:\\x"}),
        json!({"key": {"type": "text", "value": "k"}, "catalog": "{}", "signature": "x"}),
        json!({"key": {"type": "path", "value": "C:\\k.pub"}}),
        json!({"location": {"type": "path", "value": "C:\\c.json"}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"type": "file", "path": "C:\\c.json"}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"type": "file", "token": "t", "path": "C:\\c.json"}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"type": "url"}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"type": "url", "value": 1}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"value": "https://example.com"}, "key": {"type": "text", "value": "k"}}),
        json!({"location": {"type": "url", "value": "x"}}),
        json!({}),
    ] {
        assert!(
            serde_json::from_value::<CheckRequest>(bad.clone()).is_err(),
            "{bad}"
        );
    }
}

// ---- refreshing: the states of section 7 -------------------------------------------------------

#[tokio::test]
async fn a_newer_catalog_replaces_the_copy_and_asks_for_its_pictures() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2());
    world.unix.set(T0 + 7200);
    let done = refreshed(&world, "private-1").await;
    assert_eq!(done.row.state, SourceState::Verified);
    assert_eq!(done.row.copy.unwrap().generated_at, "2026-12-02T10:00:00Z");
    assert_eq!(done.row.apps.len(), 3);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_2().catalog
    );
    let work = done.images.unwrap();
    assert_eq!(work.jobs.len(), 4);
    assert_eq!(
        done.row.checked_at.as_deref(),
        nexo_catalog::format_generated_at(T0 + 7200).as_deref()
    );
    // The pinned key and the label are untouched.
    assert_eq!(world.entries(), [entry_of("Mine")]);
}

#[tokio::test]
async fn a_catalog_with_the_same_instant_is_accepted_so_a_refresh_is_idempotent() {
    let world = World::new();
    add(&world, "Mine").await;
    // The very same pair again.
    let again = refreshed(&world, "private-1").await;
    assert_eq!(again.row.state, SourceState::Verified);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    // Other content with the same generatedAt replaces it.
    world.serve(&doc_equal());
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_equal().catalog
    );
}

#[tokio::test]
async fn an_older_catalog_is_ignored_the_copy_keeps_serving_and_a_newer_one_heals_it() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_older());
    let rolled_back = refreshed(&world, "private-1").await;
    assert_eq!(
        rolled_back.row.state,
        SourceState::OlderRejected {
            received: "2026-11-30T08:00:00Z".into(),
            current: "2026-12-01T09:30:00Z".into()
        }
    );
    assert!(rolled_back.images.is_none());
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert_eq!(rolled_back.row.apps.len(), 2);
    assert_eq!(
        rolled_back.row.copy.unwrap().generated_at,
        "2026-12-01T09:30:00Z"
    );
    // The host catches up.
    world.serve(&doc_2());
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
    // And the new copy is now the reference: the first catalog is older than it.
    world.serve(&doc_1());
    assert!(matches!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::OlderRejected { .. }
    ));
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_2().catalog
    );
}

#[tokio::test]
async fn a_tampered_catalog_is_an_invalid_signature_and_the_copy_keeps_serving() {
    let world = World::new();
    add(&world, "Mine").await;
    let mut tampered = doc_2();
    tampered.catalog.push(b'\n');
    world.network.serve_doc(URL, &tampered);
    let done = refreshed(&world, "private-1").await;
    assert_eq!(
        done.row.state,
        SourceState::InvalidSignature {
            problem: SignatureProblem::Mismatch
        }
    );
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert_eq!(done.row.apps.len(), 2);
    assert!(done.images.is_none());
}

#[tokio::test]
async fn another_key_is_key_changed_the_new_key_is_never_adopted_and_nothing_is_parsed() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2_key_b());
    let done = refreshed(&world, "private-1").await;
    assert_eq!(
        done.row.state,
        SourceState::KeyChanged {
            found_key_id: key_b().id().to_string()
        }
    );
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    // Nexo never adopts a key on its own.
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert_eq!(done.row.key_id, key_a().id().to_string());
    // Not even garbage signed by that key is parsed: it is still just "another key".
    world
        .network
        .serve(URL, Reply::Ok(b"not json at all".to_vec()));
    world
        .network
        .serve(SIGNATURE_URL, Reply::Ok(doc_2_key_b().signature));
    assert!(matches!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::KeyChanged { .. }
    ));
}

#[tokio::test]
async fn a_signed_catalog_that_breaks_the_profile_is_an_invalid_catalog_and_the_copy_serves() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_invalid());
    let done = refreshed(&world, "private-1").await;
    assert_eq!(
        done.row.state,
        SourceState::InvalidCatalog {
            error: "invalid id".into()
        }
    );
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert_eq!(done.row.apps.len(), 2);
}

#[tokio::test]
async fn nothing_to_read_is_offline_with_a_copy_and_unreachable_without_one() {
    let world = World::new();
    add(&world, "Mine").await;
    world.network.serve(URL, Reply::Network);
    let offline = refreshed(&world, "private-1").await;
    assert_eq!(offline.row.state, SourceState::Offline);
    // It writes nothing and the copy keeps serving.
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert_eq!(offline.row.apps.len(), 2);
    assert!(offline.images.is_none());
    for failing in [
        Reply::Status,
        Reply::Redirect,
        Reply::WrongUrl,
        Reply::Chunks {
            chunks: vec![vec![1]],
            length: Some(9),
        },
    ] {
        world.network.serve(URL, failing);
        assert_eq!(
            refreshed(&world, "private-1").await.row.state,
            SourceState::Offline
        );
    }
    // A signature request with no answer says nothing about the document either.
    world.serve(&doc_2());
    world.network.serve(SIGNATURE_URL, Reply::Network);
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Offline
    );
    // Without a verified copy there is nothing to show.
    std::fs::remove_file(
        world
            .cache
            .source_dir("private-1")
            .unwrap()
            .join("cache.json"),
    )
    .unwrap();
    world.network.serve(URL, Reply::Network);
    let unreachable = refreshed(&world, "private-1").await;
    assert_eq!(unreachable.row.state, SourceState::Unreachable);
    assert_eq!(unreachable.row.apps, []);
    assert_eq!(unreachable.row.copy, None);
    // Back online, it loads as a first load.
    world.serve(&doc_1());
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
}

#[tokio::test]
async fn a_missing_or_malformed_signature_heals_when_the_pair_is_complete() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2());
    for (reply, problem) in [
        (Reply::Status, SignatureProblem::Missing),
        (Reply::Redirect, SignatureProblem::Missing),
        (Reply::Ok(b"".to_vec()), SignatureProblem::Malformed),
        (Reply::Ok(b"!!!".to_vec()), SignatureProblem::Malformed),
        (Reply::Ok(vec![b'A'; 20 * 1024]), SignatureProblem::Missing),
    ] {
        world.network.serve(SIGNATURE_URL, reply);
        let done = refreshed(&world, "private-1").await;
        assert_eq!(
            done.row.state,
            SourceState::InvalidSignature { problem },
            "{problem:?}"
        );
        assert_eq!(
            world.copy_text("private-1", &key_a()).unwrap(),
            doc_1().catalog
        );
    }
    // A pair caught mid-publish heals at the next check.
    world.serve(&doc_2());
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
}

#[tokio::test]
async fn a_catalog_too_far_in_the_future_is_ignored_while_the_copy_serves() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2());
    // doc_2 is 2026-12-02T10:00:00Z; the clock says it is more than a day before that.
    world.unix.set(1_796_205_600 - 86_400 - 1);
    let done = refreshed(&world, "private-1").await;
    assert_eq!(
        done.row.state,
        SourceState::InvalidCatalog {
            error: "generatedAt is more than 24 hours in the future".into()
        }
    );
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    // A clock set back does not make the cached copy unusable.
    assert_eq!(done.row.apps.len(), 2);
    world.unix.set(1_796_205_600 - 86_400);
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
}

#[tokio::test]
async fn every_state_depends_only_on_the_latest_check_and_the_copy_is_never_lost() {
    enum Serve {
        Doc(Doc),
        Down,
        MissingSignature,
    }
    // Each step: what the host serves, the state it must end in, and which copy must serve.
    let steps: Vec<(Serve, Option<&str>, &str)> = vec![
        (Serve::Doc(doc_2()), Some("verified"), "2"),
        (Serve::Down, Some("offline"), "2"),
        (Serve::Doc(doc_1()), Some("olderRejected"), "2"),
        (Serve::Doc(doc_invalid()), Some("invalidCatalog"), "2"),
        (Serve::MissingSignature, Some("invalidSignature"), "2"),
        (Serve::Doc(doc_2_key_b()), Some("keyChanged"), "2"),
        (Serve::Down, Some("offline"), "2"),
        (Serve::Doc(doc_equal()), Some("olderRejected"), "2"),
        (Serve::MissingSignature, Some("invalidSignature"), "2"),
        (Serve::Doc(doc_2()), Some("verified"), "2"),
        (Serve::Doc(doc_2()), Some("verified"), "2"),
    ];
    let world = World::new();
    add(&world, "Mine").await;
    world.unix.set(T0 + 86_400 * 2);
    let mut previous = "verified".to_owned();
    for (index, (serve, expected, copy)) in steps.into_iter().enumerate() {
        match &serve {
            Serve::Doc(doc) => world.serve(doc),
            Serve::Down => world.network.serve(URL, Reply::Network),
            Serve::MissingSignature => {
                world.serve(&doc_2());
                world.network.serve(SIGNATURE_URL, Reply::Status);
            }
        }
        let done = refreshed(&world, "private-1").await;
        let state = serde_json::to_value(&done.row.state).unwrap()["kind"]
            .as_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            Some(state.as_str()),
            expected,
            "step {index} after {previous}"
        );
        // The copy that serves is the last one that was accepted, byte for byte.
        let served = match copy {
            "2" => doc_2().catalog,
            _ => doc_1().catalog,
        };
        assert_eq!(
            world.copy_text("private-1", &key_a()).unwrap(),
            served,
            "step {index}"
        );
        assert_eq!(done.row.apps.len(), 3, "step {index}");
        // Only a check that verifies asks for pictures.
        assert_eq!(done.images.is_some(), state == "verified", "step {index}");
        previous = state;
    }
}

#[tokio::test]
async fn a_cache_write_error_is_reported_and_changes_neither_state_nor_copy() {
    let world = World::new();
    add(&world, "Mine").await;
    let before = world.runtime.status("private-1").unwrap();
    // The cache file is replaced by a directory: the copy cannot be replaced.
    let path = world
        .cache
        .source_dir("private-1")
        .unwrap()
        .join("cache.json");
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    world.serve(&doc_2());
    assert_eq!(
        refresh(&world.env(), "private-1").await.unwrap_err(),
        STORAGE_FAILED
    );
    assert_eq!(world.runtime.status("private-1"), Some(before));
    let leftovers: Vec<_> = std::fs::read_dir(world.cache.source_dir("private-1").unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(leftovers, ["cache.json"]);
}

#[tokio::test]
async fn refreshing_all_sources_checks_each_one_alone() {
    let world = World::new();
    let urls = [
        "https://one.example.com/catalog.json",
        "https://two.example.com/catalog.json",
        "https://three.example.com/catalog.json",
    ];
    for (n, url) in urls.iter().enumerate() {
        world.network.serve_doc(url, &doc_1());
        let shown = preview(check(&world.env(), request(url, &key_a())).await.unwrap());
        confirm(&world.env(), &shown.token, Some(&format!("Source {n}"))).unwrap();
    }
    // An official catalog cache sits next to the private ones and must never change.
    let official = world.scratch.0.join("data").join("catalog-v4.json");
    std::fs::write(&official, b"official bytes").unwrap();
    world.network.serve_doc(urls[0], &doc_2());
    world.network.serve(urls[1], Reply::Network);
    world.network.serve_doc(urls[2], &doc_2_key_b());
    world.unix.set(T0 + 86_400 * 2);
    let work = refresh_all(&world.env()).await.unwrap();
    // Only the source whose copy was replaced asks for pictures.
    assert_eq!(
        work.iter()
            .map(|work| work.source.id.as_str())
            .collect::<Vec<_>>(),
        ["private-1"]
    );
    let rows = list(&world.env()).unwrap();
    let kinds: Vec<String> = rows
        .iter()
        .map(|row| {
            serde_json::to_value(&row.state).unwrap()["kind"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(kinds, ["verified", "offline", "keyChanged"]);
    assert_eq!(rows[0].apps.len(), 3);
    assert_eq!(rows[1].apps.len(), 2);
    assert_eq!(rows[2].apps.len(), 2);
    assert_eq!(std::fs::read(&official).unwrap(), b"official bytes");
    // The three adds asked for six files and the refresh of all three asked for six more.
    assert_eq!(world.network.requests().len(), 3 * 2 + 3 * 2);
}

/// A network that runs one action when the first request arrives.
struct Hooked<'a> {
    inner: &'a FakeNetwork,
    hook: std::sync::Mutex<Option<Box<dyn FnOnce() + Send + 'a>>>,
}

impl Network for Hooked<'_> {
    type Body = FakeBody;
    async fn get(&self, url: &str) -> Result<Response<Self::Body>, NetworkError> {
        let hook = self.hook.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        self.inner.get(url).await
    }
}

#[tokio::test]
async fn a_refresh_that_loses_a_race_with_remove_does_not_bring_the_source_back() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2());
    let clock = world.env().clock;
    let (store, lock, cache, runtime, files, network) = (
        &world.store,
        &world.lock,
        &world.cache,
        &world.runtime,
        &world.files,
        &world.network,
    );
    // The source is removed while its files are being fetched.
    let hooked = Hooked {
        inner: network,
        hook: std::sync::Mutex::new(Some(Box::new(move || {
            let env = Env {
                network,
                files,
                store,
                config_lock: lock,
                cache,
                runtime,
                platform: "windows-x86_64",
                official: &[],
                clock,
            };
            remove(&env, "private-1").unwrap();
        }))),
    };
    let env = Env {
        network: &hooked,
        files,
        store,
        config_lock: lock,
        cache,
        runtime,
        platform: "windows-x86_64",
        official: &[],
        clock,
    };
    assert_eq!(refresh(&env, "private-1").await.unwrap_err(), NOT_FOUND);
    // Nothing was written for the source that was removed meanwhile.
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    assert_eq!(world.entries(), Vec::<Value>::new());
    assert_eq!(world.runtime.status("private-1"), None);
}

#[tokio::test]
async fn refreshing_a_source_that_does_not_exist_is_not_found() {
    let world = World::new();
    for id in ["private-1", "private-0", "../private-1", "", "x"] {
        assert_eq!(
            refresh(&world.env(), id).await.unwrap_err(),
            NOT_FOUND,
            "{id:?}"
        );
    }
    assert!(!world.config_path().exists());
}

// ---- reviewing a new key -----------------------------------------------------------------------

#[tokio::test]
async fn reviewing_a_new_key_replaces_the_key_and_the_copy_together_on_confirm() {
    let world = World::new();
    add(&world, "Mine").await;
    // The owner rotated the key and re-signed a later catalog: the source shows "key changed".
    world.serve(&doc_2_key_b());
    world.unix.set(T0 + 86_400 * 2);
    assert!(matches!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::KeyChanged { .. }
    ));

    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    // The preview shows both key ids, the source and its catalog.
    assert_eq!(shown.key_id, key_b().id().to_string());
    assert_eq!(shown.previous_key_id, Some(key_a().id().to_string()));
    assert_eq!(shown.source_id.as_deref(), Some("private-1"));
    assert_eq!(shown.label.as_deref(), Some("Mine"));
    assert_eq!(shown.generated_at, "2026-12-02T10:00:00Z");
    // Reviewing stores nothing and leaves the source with its warning.
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert!(matches!(
        world.row("private-1").state,
        SourceState::KeyChanged { .. }
    ));

    let done = confirm(&world.env(), &shown.token, None).unwrap();
    assert_eq!(done.row.state, SourceState::Verified);
    assert_eq!(done.row.key_id, key_b().id().to_string());
    assert_eq!(done.row.public_key, key_b().canonical());
    assert_eq!(done.row.label, "Mine");
    assert_eq!(done.row.added_at, T0_TEXT);
    assert_eq!(done.row.copy.unwrap().generated_at, "2026-12-02T10:00:00Z");
    assert!(done.images.is_some());
    // Key and copy changed together; the rest of the entry did not.
    let mut expected = entry_of("Mine");
    expected["publicKey"] = json!(key_b().canonical());
    expected["keyId"] = json!(key_b().id().to_string());
    assert_eq!(world.entries(), [expected]);
    assert_eq!(
        world.copy_text("private-1", &key_b()).unwrap(),
        doc_2().catalog
    );
    assert!(world.cache.read("private-1", &key_a()).is_none());
    // And from now on the new key is the one that verifies.
    assert_eq!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::Verified
    );
    world.serve(&doc_2());
    assert!(matches!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::KeyChanged { .. }
    ));
}

#[tokio::test]
async fn a_review_keeps_the_fields_the_entry_has_that_this_version_does_not_know() {
    let world = World::new();
    add(&world, "Mine").await;
    let mut raw = world.config();
    raw["privateSources"][0]["futureField"] = json!({"a": [1, 2]});
    world.write_config(&raw);
    world.serve(&doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    confirm(&world.env(), &shown.token, None).unwrap();
    assert_eq!(world.entries()[0]["futureField"], json!({"a": [1, 2]}));
}

#[tokio::test]
async fn a_review_that_fails_or_is_cancelled_changes_nothing() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2_key_b());
    // Cancelled: a preview that is never confirmed (or is replaced) stores nothing.
    let abandoned = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    let replaced = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    assert_eq!(
        confirm(&world.env(), &abandoned.token, None).unwrap_err(),
        EXPIRED
    );
    drop(replaced);
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    // Any failure of the check itself: the source and its state are left exactly as they were.
    let before = world.row("private-1");
    let cases: Vec<(&str, Setup, &str)> = vec![
        (
            "offline",
            Box::new(|w| w.network.serve(URL, Reply::Network)),
            "offline",
        ),
        (
            "signed by neither",
            Box::new(|w| w.network.serve_doc(URL, &doc_2())),
            "keyChanged",
        ),
        (
            "not signed",
            Box::new(|w| w.network.serve(SIGNATURE_URL, Reply::Status)),
            "invalidSignature",
        ),
    ];
    for (name, change, kind) in cases {
        world.serve(&doc_2_key_b());
        change(&world);
        let state = failed(
            check(&world.env(), review("private-1", &key_b()))
                .await
                .unwrap(),
        );
        assert_eq!(
            serde_json::to_value(&state).unwrap()["kind"],
            kind,
            "{name}"
        );
        assert_eq!(world.row("private-1"), before, "{name}");
        assert_eq!(world.entries(), [entry_of("Mine")], "{name}");
    }
}

#[tokio::test]
async fn a_review_of_an_older_catalog_or_with_the_same_key_or_for_a_missing_source_is_refused() {
    let world = World::new();
    add(&world, "Mine").await;
    // The copy in use becomes the second catalog.
    world.serve(&doc_2());
    world.unix.set(T0 + 86_400 * 2);
    refreshed(&world, "private-1").await;
    // A re-pin follows the same freshness rule: key B's first catalog is older than that copy.
    world.serve(&doc_1_key_b());
    assert_eq!(
        failed(
            check(&world.env(), review("private-1", &key_b()))
                .await
                .unwrap()
        ),
        SourceState::OlderRejected {
            received: "2026-12-01T09:30:00Z".into(),
            current: "2026-12-02T10:00:00Z".into()
        }
    );
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_2().catalog
    );
    // The same key is not a new key, and a source that does not exist cannot be reviewed.
    assert_eq!(
        check(&world.env(), review("private-1", &key_a()))
            .await
            .unwrap_err(),
        SAME_KEY
    );
    assert_eq!(
        check(&world.env(), review("private-9", &key_b()))
            .await
            .unwrap_err(),
        NOT_FOUND
    );
    assert_eq!(
        check(&world.env(), review("../x", &key_b()))
            .await
            .unwrap_err(),
        NOT_FOUND
    );
}

#[tokio::test]
async fn a_review_confirm_fails_cleanly_when_the_source_changed_in_the_meantime() {
    // Removed meanwhile.
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    remove(&world.env(), "private-1").unwrap();
    assert_eq!(
        confirm(&world.env(), &shown.token, None).unwrap_err(),
        NOT_FOUND
    );
    assert!(!world.cache.source_dir("private-1").unwrap().exists());

    // Re-pinned to another key meanwhile: the user decided about a different situation.
    let moved = World::new();
    add(&moved, "Mine").await;
    moved.serve(&doc_2_key_b());
    let shown = preview(
        check(&moved.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    let mut raw = moved.config();
    raw["privateSources"][0]["publicKey"] = json!(key_b().canonical());
    moved.write_config(&raw);
    assert_eq!(
        confirm(&moved.env(), &shown.token, None).unwrap_err(),
        CHANGED
    );

    // A newer copy arrived meanwhile that makes the reviewed one older.
    let stale = World::new();
    add(&stale, "Mine").await;
    stale.serve(&doc_1_key_b());
    let shown = preview(
        check(&stale.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    stale.serve(&doc_2());
    stale.unix.set(T0 + 86_400 * 2);
    refreshed(&stale, "private-1").await;
    assert_eq!(
        confirm(&stale.env(), &shown.token, None).unwrap_err(),
        CHANGED
    );
    assert_eq!(
        stale.copy_text("private-1", &key_a()).unwrap(),
        doc_2().catalog
    );
}

/// The config directory stops being writable after the review: the copy is written first and the
/// entry fails, so the previous copy must be put back exactly.
#[cfg(unix)]
#[tokio::test]
async fn a_review_whose_entry_cannot_be_written_puts_the_previous_copy_back() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    let cache_file = world
        .cache
        .source_dir("private-1")
        .unwrap()
        .join("cache.json");
    let before = std::fs::read(&cache_file).unwrap();
    let config_dir = world.config_path().parent().unwrap().to_owned();
    let mode = |bits| std::fs::Permissions::from_mode(bits);
    std::fs::set_permissions(&config_dir, mode(0o555)).unwrap();
    // A process that may write anyway (root) cannot show this failure.
    let probe = config_dir.join(".probe");
    if std::fs::File::create(&probe).is_ok() {
        let _ = std::fs::remove_file(&probe);
        std::fs::set_permissions(&config_dir, mode(0o755)).unwrap();
        return;
    }
    let result = confirm(&world.env(), &shown.token, None);
    std::fs::set_permissions(&config_dir, mode(0o755)).unwrap();
    assert!(result.is_err());
    assert_eq!(std::fs::read(&cache_file).unwrap(), before);
    assert_eq!(world.entries(), [entry_of("Mine")]);
    assert!(world.cache.read("private-1", &key_a()).is_some());
    assert!(matches!(
        world.row("private-1").state,
        SourceState::Verified
    ));
    // The preview survives a failed confirm and works once writing is possible again.
    assert!(confirm(&world.env(), &shown.token, None).is_ok());
    assert!(world.cache.read("private-1", &key_b()).is_some());
}

// ---- removing, listing and starting ------------------------------------------------------------

#[tokio::test]
async fn removing_a_source_deletes_the_entry_then_the_cache_and_leaves_everything_else() {
    let world = World::new();
    world.write_config(&json!({
        "version": 4,
        "language": "en",
        "unknown": 42,
        "sources": [{"id": "official", "label": "Official", "kind": "official", "metadata": {"keep": 1}}],
        "localApps": [{"id": "manual-1", "name": "Linked", "executable": "C:\\App.exe", "protocolId": "example-app"}],
        "privateSources": [
            {"id": "private-9", "label": "A newer kind", "location": {"type": "s3", "value": "bucket"}},
            "junk"
        ]
    }));
    let first = add(&world, "Mine").await;
    assert_eq!(first.id, "private-1");
    let other = "https://other.example.com/catalog.json";
    world.network.serve_doc(other, &doc_2());
    let shown = preview(check(&world.env(), request(other, &key_a())).await.unwrap());
    let second = confirm(&world.env(), &shown.token, Some("Other"))
        .unwrap()
        .row;
    // Pictures live in the source's directory too.
    let images = world.cache.images_dir("private-1").unwrap();
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("a.png"), b"x").unwrap();

    remove(&world.env(), "private-1").unwrap();
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    assert_eq!(world.runtime.status("private-1"), None);
    let rows = list(&world.env()).unwrap();
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        [second.id.as_str()]
    );
    // The other source keeps serving; local apps, official sources and entries this version does
    // not understand are exactly as they were.
    assert!(world.cache.read("private-2", &key_a()).is_some());
    let config = world.config();
    assert_eq!(config["localApps"][0]["protocolId"], "example-app");
    assert_eq!(config["sources"][0]["metadata"]["keep"], 1);
    assert_eq!(config["unknown"], 42);
    assert_eq!(config["privateSources"][0]["id"], "private-9");
    assert_eq!(config["privateSources"][1], "junk");
    assert_eq!(config["privateSources"].as_array().unwrap().len(), 3);
    // Removing it again, or something that never existed, is not found.
    assert_eq!(remove(&world.env(), "private-1").unwrap_err(), NOT_FOUND);
    assert_eq!(remove(&world.env(), "private-9").unwrap_err(), NOT_FOUND);
    assert_eq!(remove(&world.env(), "../private-2").unwrap_err(), NOT_FOUND);
    assert!(world.cache.read("private-2", &key_a()).is_some());
}

#[tokio::test]
async fn a_remove_whose_entry_cannot_be_written_deletes_nothing() {
    let world = World::new();
    add(&world, "Mine").await;
    // A config this version refuses to write.
    std::fs::write(world.config_path(), r#"{"version":5,"privateSources":[]}"#).unwrap();
    assert_eq!(
        remove(&world.env(), "private-1").unwrap_err(),
        "nexo.config.save.future"
    );
    assert!(
        world
            .cache
            .source_dir("private-1")
            .unwrap()
            .join("cache.json")
            .exists()
    );
    assert!(world.runtime.status("private-1").is_some());
}

#[tokio::test]
async fn directories_without_an_entry_are_deleted_at_start_and_the_others_are_kept() {
    let world = World::new();
    add(&world, "Mine").await;
    world.write_config(&{
        let mut config = world.config();
        // An entry this version ignores still owns its directory.
        config["privateSources"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "private-5", "label": 3}));
        config
    });
    for orphan in ["private-2", "private-7"] {
        std::fs::create_dir_all(world.cache.source_dir(orphan).unwrap().join("images")).unwrap();
    }
    std::fs::create_dir_all(world.cache.source_dir("private-5").unwrap()).unwrap();
    std::fs::create_dir_all(world.cache_root().join("notes")).unwrap();
    assert_eq!(cleanup_orphans(&world.env()), Ok(2));
    for kept in ["private-1", "private-5", "notes"] {
        assert!(world.cache_root().join(kept).exists(), "{kept}");
    }
    for gone in ["private-2", "private-7"] {
        assert!(!world.cache_root().join(gone).exists(), "{gone}");
    }
    assert_eq!(cleanup_orphans(&world.env()), Ok(0));
    // With no private sources at all, every directory of ours is an orphan.
    let empty = World::new();
    std::fs::create_dir_all(empty.cache.source_dir("private-1").unwrap()).unwrap();
    assert_eq!(cleanup_orphans(&empty.env()), Ok(1));
    // An unreadable config deletes nothing: it could be hiding the entries.
    let broken = World::new();
    std::fs::create_dir_all(broken.cache.source_dir("private-1").unwrap()).unwrap();
    broken.write_config(&json!({"version": 5}));
    assert!(cleanup_orphans(&broken.env()).is_err());
    assert!(broken.cache.source_dir("private-1").unwrap().exists());
}

#[tokio::test]
async fn the_list_shows_state_copy_and_apps_in_the_order_added_and_ignores_invalid_entries() {
    let world = World::new();
    assert_eq!(list(&world.env()).unwrap(), vec![]);
    add(&world, "First").await;
    let second_url = "https://other.example.com/catalog.json";
    world.network.serve_doc(second_url, &doc_2());
    let shown = preview(
        check(&world.env(), request(second_url, &key_a()))
            .await
            .unwrap(),
    );
    confirm(&world.env(), &shown.token, Some("Second")).unwrap();
    let mut config = world.config();
    config["privateSources"]
        .as_array_mut()
        .unwrap()
        .insert(1, json!({"id": "private-3", "label": ""}));
    world.write_config(&config);
    let rows = list(&world.env()).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        ["First", "Second"]
    );
    assert_eq!(rows[1].apps.len(), 3);
    assert_eq!(rows[0].location, json!({"type": "url", "value": URL}));
    let json = serde_json::to_value(&rows[0]).unwrap();
    for field in [
        "id",
        "label",
        "location",
        "keyId",
        "publicKey",
        "addedAt",
        "state",
        "checkedAt",
        "copy",
        "apps",
    ] {
        assert!(json.get(field).is_some(), "{field}");
    }
    assert_eq!(json["state"], json!({"kind": "verified"}));
    assert_eq!(
        json["copy"],
        json!({"generatedAt": "2026-12-01T09:30:00Z", "verifiedAt": T0_TEXT})
    );
    // The signature and the catalog bytes never leave native code.
    for field in ["catalog", "signature", "path", "cachePath"] {
        assert!(json.get(field).is_none(), "{field}");
    }
}

#[tokio::test]
async fn after_a_restart_a_source_is_judged_by_its_copy_until_something_checks_it() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_invalid());
    refreshed(&world, "private-1").await;
    assert!(matches!(
        world.runtime.status("private-1").unwrap().state,
        SourceState::InvalidCatalog { .. }
    ));
    // A new process has no memory of the warning: the copy is verified, so the source is, until
    // the next check; with no copy it was never loaded.
    let restarted = Runtime::default();
    let env = Env {
        runtime: &restarted,
        ..world.env()
    };
    let rows = list(&env).unwrap();
    assert_eq!(rows[0].state, SourceState::Verified);
    assert_eq!(rows[0].checked_at, None);
    std::fs::remove_file(
        world
            .cache
            .source_dir("private-1")
            .unwrap()
            .join("cache.json"),
    )
    .unwrap();
    let rows = list(&env).unwrap();
    assert_eq!(rows[0].state, SourceState::NeverLoaded);
    assert_eq!(rows[0].apps, []);
    // A recorded "verified" whose copy was lost is not verified either.
    world
        .runtime
        .set_status("private-1", SourceState::Verified, T0);
    assert_eq!(world.row("private-1").state, SourceState::NeverLoaded);
}

#[tokio::test]
async fn one_sources_failure_never_touches_another_or_the_official_catalog() {
    let world = World::new();
    add(&world, "First").await;
    let second_url = "https://other.example.com/catalog.json";
    world.network.serve_doc(second_url, &doc_2());
    let shown = preview(
        check(&world.env(), request(second_url, &key_a()))
            .await
            .unwrap(),
    );
    confirm(&world.env(), &shown.token, Some("Second")).unwrap();
    let official = world.scratch.0.join("data").join("catalog-v4.json");
    std::fs::write(&official, b"official").unwrap();
    let second_before = world.row("private-2");
    world.network.serve(URL, Reply::Network);
    refreshed(&world, "private-1").await;
    assert_eq!(world.row("private-1").state, SourceState::Offline);
    assert_eq!(world.row("private-2"), second_before);
    remove(&world.env(), "private-1").unwrap();
    // The second source's own state, copy and key are untouched. Only what the precedence rule
    // derives follows the data: the apps it lost to the removed source are its own now.
    let after = world.row("private-2");
    assert_eq!(
        after,
        SourceRow {
            apps: second_before
                .apps
                .iter()
                .map(|app| AppSummary {
                    ignored: None,
                    ..app.clone()
                })
                .collect(),
            warnings: vec![],
            ..second_before.clone()
        }
    );
    assert_eq!(std::fs::read(&official).unwrap(), b"official");
}

// ---- pictures ----------------------------------------------------------------------------------

const PNG: &[u8] = include_bytes!("../../tests/fixtures/images/sample.png");
const JPEG: &[u8] = include_bytes!("../../tests/fixtures/images/sample-baseline.jpg");
const WEBP: &[u8] = include_bytes!("../../tests/fixtures/images/sample-lossy.webp");
const ICON_URL: &str = "https://images.example.com/example-app/icon.png";
const ART_URL: &str = "https://images.example.com/example-app/art.webp";
const SECOND_ICON_URL: &str = "https://images.example.com/second-app/icon.jpg";
const THIRD_ART_URL: &str = "https://images.example.com/third-app/art.png";
const OTHER_URL: &str = "https://other.example.com/catalog.json";

fn data(bytes: &[u8], mime: &str) -> String {
    crate::image_formats::data_url(bytes, mime)
}

fn serve_pictures(world: &World, icon: &[u8]) {
    world.network.serve(ICON_URL, Reply::Ok(icon.to_vec()));
    world.network.serve(ART_URL, Reply::Ok(WEBP.to_vec()));
    world
        .network
        .serve(SECOND_ICON_URL, Reply::Ok(JPEG.to_vec()));
    world.network.serve(THIRD_ART_URL, Reply::Ok(PNG.to_vec()));
}

async fn sync_pictures(world: &World, work: ImageWork) {
    sync_images(
        &world.network,
        &world.cache,
        &world.runtime,
        &world.store,
        &work,
    )
    .await;
}

/// Add a source from `url`, serving `doc`, and return what confirm asked to be fetched.
async fn add_from(world: &World, url: &str, doc: &Doc, label: &str) -> ImageWork {
    world.network.serve_doc(url, doc);
    let shown = preview(check(&world.env(), request(url, &key_a())).await.unwrap());
    confirm(&world.env(), &shown.token, Some(label))
        .unwrap()
        .images
        .unwrap()
}

fn picture(world: &World, app: &str, kind: images::Kind) -> Option<String> {
    app_image(&world.env(), app, kind)
}

#[tokio::test]
async fn a_source_serves_the_pictures_of_its_copy_as_data_urls_once_they_are_synced() {
    use images::Kind::{Art, Icon};
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    // Nothing is fetched until the work is run, and nothing is served until it is.
    assert_eq!(picture(&world, "example-app", Icon), None);
    serve_pictures(&world, PNG);
    sync_pictures(&world, work).await;
    assert_eq!(
        picture(&world, "example-app", Icon),
        Some(data(PNG, "image/png"))
    );
    assert_eq!(
        picture(&world, "example-app", Art),
        Some(data(WEBP, "image/webp"))
    );
    assert_eq!(
        picture(&world, "second-app", Icon),
        Some(data(JPEG, "image/jpeg"))
    );
    // An app with no art, an app the source does not serve, and a made-up id have none.
    assert_eq!(picture(&world, "second-app", Art), None);
    assert_eq!(picture(&world, "third-app", Art), None);
    assert_eq!(picture(&world, "nope", Icon), None);
    assert_eq!(picture(&world, "", Icon), None);
    assert_eq!(picture(&world, "../example-app", Icon), None);
    // On a platform the copy has no entry for, it serves no app and so no picture.
    let mut other_os = world.env();
    other_os.platform = "darwin-aarch64";
    assert_eq!(app_image(&other_os, "example-app", Icon), None);
}

#[tokio::test]
async fn the_first_source_that_serves_an_app_owns_its_pictures_with_no_fallback() {
    use images::Kind::{Art, Icon};
    let world = World::new();
    // Both sources serve `example-app` under the same picture URLs; they cache their own copies.
    world.network.serve_doc(URL, &doc_1());
    let first = add_from(&world, URL, &doc_1(), "First").await;
    serve_pictures(&world, PNG);
    sync_pictures(&world, first).await;
    let second = add_from(&world, OTHER_URL, &doc_2(), "Second").await;
    serve_pictures(&world, JPEG);
    sync_pictures(&world, second).await;
    // The array order is the precedence: the first source's picture wins.
    assert_eq!(
        picture(&world, "example-app", Icon),
        Some(data(PNG, "image/png"))
    );
    // An app only the second source serves is served from the second.
    assert_eq!(
        picture(&world, "third-app", Art),
        Some(data(PNG, "image/png"))
    );
    // Removing the first hands the app to the second. The second never fetched the pictures of
    // the apps the rule ignored then (section 4), so its own picture arrives with its next
    // refresh, which plans them.
    remove(&world.env(), "private-1").unwrap();
    assert_eq!(picture(&world, "example-app", Icon), None);
    let again = refreshed(&world, "private-2").await.images.unwrap();
    serve_pictures(&world, JPEG);
    sync_pictures(&world, again).await;
    assert_eq!(
        picture(&world, "example-app", Icon),
        Some(data(JPEG, "image/jpeg"))
    );

    // The first source to serve an app owns it even when it has no picture of its own: the later
    // entry is ignored whole, never merged.
    let bare = World::new();
    add_from(&bare, URL, &doc_1(), "First, never synced").await;
    let synced = add_from(&bare, OTHER_URL, &doc_2(), "Second").await;
    serve_pictures(&bare, JPEG);
    sync_pictures(&bare, synced).await;
    assert_eq!(picture(&bare, "example-app", Icon), None);
    assert_eq!(picture(&bare, "example-app", Art), None);
    assert_eq!(
        picture(&bare, "third-app", Art),
        Some(data(PNG, "image/png"))
    );
}

#[tokio::test]
async fn a_source_that_fails_a_check_keeps_serving_the_pictures_of_its_last_verified_copy() {
    use images::Kind::Icon;
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    sync_pictures(&world, work).await;
    for failing in [Reply::Network, Reply::Status] {
        world.network.serve(URL, failing);
        let row = refreshed(&world, "private-1").await.row;
        assert_eq!(row.state, SourceState::Offline);
        assert_eq!(
            picture(&world, "example-app", Icon),
            Some(data(PNG, "image/png"))
        );
    }
    world.serve(&doc_invalid());
    assert!(matches!(
        refreshed(&world, "private-1").await.row.state,
        SourceState::InvalidCatalog { .. }
    ));
    assert_eq!(
        picture(&world, "example-app", Icon),
        Some(data(PNG, "image/png"))
    );
}

#[tokio::test]
async fn a_replaced_copy_asks_for_the_pictures_it_needs_and_a_rejected_one_asks_for_none() {
    let world = World::new();
    let first = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    sync_pictures(&world, first).await;
    // A newer catalog adds an app: only its picture is new work for the sync.
    world.serve(&doc_2());
    let done = refreshed(&world, "private-1").await;
    let work = done.images.unwrap();
    world.network.clear_requests();
    let results = sync_images(
        &world.network,
        &world.cache,
        &world.runtime,
        &world.store,
        &work,
    )
    .await;
    assert_eq!(world.network.requests(), [THIRD_ART_URL]);
    assert_eq!(results.len(), 4);
    // A rejected catalog asks for nothing at all.
    world.serve(&doc_older());
    assert!(refreshed(&world, "private-1").await.images.is_none());
}

#[tokio::test]
async fn removing_a_source_takes_its_pictures_with_it() {
    use images::Kind::Icon;
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    sync_pictures(&world, work.clone()).await;
    assert!(picture(&world, "example-app", Icon).is_some());
    let images_dir = world.cache.images_dir("private-1").unwrap();
    assert!(images_dir.exists());
    remove(&world.env(), "private-1").unwrap();
    assert!(!images_dir.exists());
    assert_eq!(picture(&world, "example-app", Icon), None);
    // Work planned before the removal that is still running afterwards stores nothing and gets no
    // folder back.
    world.network.clear_requests();
    let late = sync_images(
        &world.network,
        &world.cache,
        &world.runtime,
        &world.store,
        &work,
    )
    .await;
    assert_eq!(late.len(), work.jobs.len());
    assert!(
        late.iter()
            .all(|(_, outcome)| *outcome == images::Outcome::Superseded)
    );
    assert!(world.network.requests().is_empty());
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
}

// ---- background work against a source that changed meanwhile -----------------------------------

const OTHER_LOCATION: &str = "https://other.example.com/nexo/catalog.json";

/// The parts of a [`World`] that a hook, which runs while a network request is pending, may use:
/// references to what is `Sync`, so the hook is `Send`.
#[derive(Clone, Copy)]
struct Parts<'a> {
    store: &'a Store,
    lock: &'a ConfigLock,
    cache: &'a Cache,
    runtime: &'a Runtime,
    files: &'a FakeFiles,
    network: &'a FakeNetwork,
    clock: Clock,
}

impl<'a> Parts<'a> {
    fn env_over<N: Network>(&self, network: &'a N) -> Env<'a, N, FakeFiles> {
        Env {
            network,
            files: self.files,
            store: self.store,
            config_lock: self.lock,
            cache: self.cache,
            runtime: self.runtime,
            platform: "windows-x86_64",
            official: &[],
            clock: self.clock,
        }
    }

    fn env(&self) -> Env<'a, FakeNetwork, FakeFiles> {
        self.env_over(self.network)
    }
}

impl World {
    fn parts(&self) -> Parts<'_> {
        Parts {
            store: &self.store,
            lock: &self.lock,
            cache: &self.cache,
            runtime: &self.runtime,
            files: &self.files,
            network: &self.network,
            clock: self.env().clock,
        }
    }
}

/// What is left when the source `private-1` is removed and another one takes its id: the same
/// key, another place and a copy of its own.
fn replace_with_another_source(parts: Parts<'_>) {
    remove(&parts.env(), "private-1").unwrap();
    let doc = doc_1();
    let verified =
        crate::private_sources::verify::verify(&key_a(), doc.catalog, Some(&doc.signature), T0)
            .unwrap();
    parts.cache.write("private-1", &verified, T0_TEXT).unwrap();
    let mut other = entry_of("Other");
    other["location"]["value"] = json!(OTHER_LOCATION);
    parts
        .store
        .mutate_private_sources(|entries| {
            entries.push(other);
            Ok(())
        })
        .unwrap();
}

#[tokio::test]
async fn refresh_racing_remove_and_readd_does_not_write_another_location() {
    let world = World::new();
    add(&world, "Mine").await;
    // The place the source was added from now serves a newer catalog ...
    world.serve(&doc_2());
    let parts = world.parts();
    let hooked = Hooked {
        inner: parts.network,
        hook: std::sync::Mutex::new(Some(Box::new(move || replace_with_another_source(parts)))),
    };
    let env = parts.env_over(&hooked);
    // ... but by the time it arrives the source is another one, so the result is nobody's.
    assert_eq!(refresh(&env, "private-1").await.unwrap_err(), NOT_FOUND);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert_eq!(world.entries()[0]["location"]["value"], OTHER_LOCATION);
    assert_eq!(world.runtime.status("private-1"), None);
}

#[tokio::test]
async fn a_key_review_is_not_confirmed_for_a_source_replaced_at_another_location() {
    let world = World::new();
    add(&world, "Mine").await;
    world.serve(&doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    // Before the user confirms, the source is removed and another takes its id and its key.
    replace_with_another_source(world.parts());
    let entries = world.entries();
    assert_eq!(
        confirm(&world.env(), &shown.token, None).unwrap_err(),
        CHANGED
    );
    // Nothing fetched from the reviewed place reached the other source.
    assert_eq!(world.entries(), entries);
    assert_eq!(
        world.copy_text("private-1", &key_a()).unwrap(),
        doc_1().catalog
    );
    assert!(world.cache.read("private-1", &key_b()).is_none());
}

/// Run the pictures of `work` as the background task does.
async fn run_images<N: Network>(
    world: &World,
    network: &N,
    work: &ImageWork,
) -> Vec<(Job, images::Outcome)> {
    sync_images(network, &world.cache, &world.runtime, &world.store, work).await
}

fn image_files(world: &World, id: &str) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(world.cache.images_dir(id).unwrap()) {
        Ok(listing) => listing
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => vec![],
    };
    names.sort();
    names
}

#[tokio::test]
async fn pictures_arriving_after_a_source_was_replaced_under_its_id_stay_out_of_the_new_folder() {
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    let parts = world.parts();
    let hooked = Hooked {
        inner: parts.network,
        hook: std::sync::Mutex::new(Some(Box::new(move || {
            // While the first picture is on its way the source is removed and another takes its
            // id. The new source's folder exists because its own pictures have begun.
            replace_with_another_source(parts);
            std::fs::create_dir_all(parts.cache.images_dir("private-1").unwrap()).unwrap();
        }))),
    };
    run_images(&world, &hooked, &work).await;
    assert_eq!(image_files(&world, "private-1"), Vec::<String>::new());
}

#[tokio::test]
async fn pictures_arriving_after_a_source_was_removed_leave_no_folder_behind() {
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    let parts = world.parts();
    let hooked = Hooked {
        inner: parts.network,
        hook: std::sync::Mutex::new(Some(Box::new(move || {
            remove(&parts.env(), "private-1").unwrap();
        }))),
    };
    run_images(&world, &hooked, &work).await;
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    assert_eq!(world.entries(), Vec::<Value>::new());
}

// ---- picture work is superseded by newer work, removal and replacement ---------------------------

fn all_superseded(results: &[(Job, images::Outcome)]) -> bool {
    !results.is_empty()
        && results
            .iter()
            .all(|(_, outcome)| *outcome == images::Outcome::Superseded)
}

fn all_stored(results: &[(Job, images::Outcome)]) -> bool {
    !results.is_empty()
        && results
            .iter()
            .all(|(_, outcome)| *outcome == images::Outcome::Stored)
}

#[tokio::test]
async fn newer_work_for_a_source_replaces_older_work_so_the_older_never_prunes() {
    let world = World::new();
    let first = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    // The catalog changes before the first work ran: refreshing schedules newer work for it.
    world.serve(&doc_2());
    let second = refreshed(&world, "private-1").await.images.unwrap();
    // The newer work runs first and stores everything the new catalog needs ...
    sync_pictures(&world, second).await;
    let stored = image_files(&world, "private-1");
    assert_eq!(stored.len(), 4);
    // ... and the older one, arriving late, has nothing to say about a source that moved on: it
    // asks for nothing and does not prune what the newer one stored.
    world.network.clear_requests();
    let late = run_images(&world, &world.network, &first).await;
    assert!(all_superseded(&late));
    assert!(world.network.requests().is_empty());
    assert_eq!(image_files(&world, "private-1"), stored);
}

#[tokio::test]
async fn work_planned_before_a_removal_is_stale_even_if_the_same_place_is_added_again() {
    let world = World::new();
    let old = add_from(&world, URL, &doc_1(), "Mine").await;
    remove(&world.env(), "private-1").unwrap();
    // The same place with the same key takes the same id: nothing about the source differs.
    let new = add_from(&world, URL, &doc_1(), "Mine again").await;
    assert_eq!(new.source.id, old.source.id);
    assert!(new.source.same_origin(&old.source));
    serve_pictures(&world, PNG);
    // Yet the new add scheduled its own work, so the older work is out of date.
    assert!(all_superseded(
        &run_images(&world, &world.network, &old).await
    ));
    assert_eq!(image_files(&world, "private-1"), Vec::<String>::new());
    assert!(all_stored(&run_images(&world, &world.network, &new).await));
    assert_eq!(image_files(&world, "private-1").len(), 3);
}

#[tokio::test]
async fn work_is_stale_when_the_stored_entry_changed_behind_the_runtimes_back() {
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    // Nothing went through the runtime, so the work is still the newest scheduled, but the entry
    // on disk is no longer the source it was planned for.
    let mut config = world.config();
    config["privateSources"][0]["location"]["value"] = json!(OTHER_LOCATION);
    world.write_config(&config);
    world.network.clear_requests();
    let results = run_images(&world, &world.network, &work).await;
    assert!(all_superseded(&results));
    assert!(world.network.requests().is_empty());
    assert_eq!(image_files(&world, "private-1"), Vec::<String>::new());
    // Only the label changing does not make the work stale: it says nothing about the copy.
    let mut config = world.config();
    config["privateSources"][0]["location"]["value"] = json!(URL);
    config["privateSources"][0]["label"] = json!("Renamed");
    world.write_config(&config);
    assert!(all_stored(&run_images(&world, &world.network, &work).await));
}

#[tokio::test]
async fn work_for_a_source_whose_configuration_cannot_be_read_is_stale() {
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    serve_pictures(&world, PNG);
    // A document from a newer Nexo cannot be read as this version's: say nothing about the source.
    world.write_config(&json!({"version": 5}));
    world.network.clear_requests();
    let results = run_images(&world, &world.network, &work).await;
    assert!(all_superseded(&results));
    assert!(world.network.requests().is_empty());
    assert_eq!(image_files(&world, "private-1"), Vec::<String>::new());
}

#[tokio::test]
async fn work_planned_for_the_old_key_is_stale_after_a_key_review() {
    let world = World::new();
    let old = add_from(&world, URL, &doc_1(), "Mine").await;
    world.serve(&doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    let new = confirm(&world.env(), &shown.token, None)
        .unwrap()
        .images
        .unwrap();
    serve_pictures(&world, PNG);
    assert!(all_superseded(
        &run_images(&world, &world.network, &old).await
    ));
    let stored = run_images(&world, &world.network, &new).await;
    assert_eq!(stored.len(), 4);
    assert!(all_stored(&stored));
}

#[tokio::test]
async fn a_guarded_step_holds_off_a_removal_until_it_is_done() {
    use images::Guard as _;
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Mine").await;
    let guard = Current {
        runtime: &world.runtime,
        store: &world.store,
        work: &work,
    };
    let parts = world.parts();
    let (removal, during) = std::thread::scope(|scope| {
        let mut removal = None;
        let during = guard.while_current(|| {
            // The removal starts while the step holds the source: it has to wait for it.
            removal = Some(scope.spawn(|| remove(&parts.env(), "private-1")));
            std::thread::sleep(Duration::from_millis(100));
            (
                world.entries().len(),
                world.cache.source_dir("private-1").unwrap().exists(),
            )
        });
        (removal.unwrap().join().unwrap(), during)
    });
    assert_eq!(during, Some((1, true)));
    removal.unwrap();
    assert_eq!(world.entries(), Vec::<Value>::new());
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
}

// ---- the effective catalog: precedence on rows, previews and pictures (section 6) --------------

fn official_ids(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

fn studio() -> Provider {
    Provider::Source {
        id: "private-1".into(),
        label: "Studio".into(),
    }
}

fn duplicate(app_id: &str, winner: Provider) -> Warning {
    Warning::DuplicateId {
        app_id: app_id.into(),
        winner,
    }
}

/// Each app of a row with who owns its id when it is ignored.
fn ignored_of(row: &SourceRow) -> Vec<(&str, Option<&Provider>)> {
    row.apps
        .iter()
        .map(|app| (app.id.as_str(), app.ignored.as_ref()))
        .collect()
}

/// Add a second source from `OTHER_URL`, which serves `doc_2` (example-app, second-app and
/// third-app), under the label `Tests`.
async fn add_tests_source(world: &World) {
    world.network.serve_doc(OTHER_URL, &doc_2());
    let shown = preview(
        check(&world.env(), request(OTHER_URL, &key_a()))
            .await
            .unwrap(),
    );
    confirm(&world.env(), &shown.token, Some("Tests")).unwrap();
}

#[tokio::test]
async fn a_row_marks_the_apps_the_official_catalog_provides_and_warns_on_the_losing_source() {
    let world = World::new();
    add(&world, "Studio").await;
    let official = official_ids(&["example-app"]);
    let rows = list(&world.env_official(&official)).unwrap();
    let row = &rows[0];
    assert_eq!(
        ignored_of(row),
        [
            ("example-app", Some(&Provider::Official)),
            ("second-app", None)
        ]
    );
    assert_eq!(row.warnings, [duplicate("example-app", Provider::Official)]);
    // "1 de 2": two apps in the catalog, one of them used.
    assert_eq!(row.apps.len(), 2);
    assert_eq!(
        row.apps.iter().filter(|app| app.ignored.is_none()).count(),
        1
    );
    // The state of the source is not touched by an ignored app.
    assert_eq!(row.state, SourceState::Verified);
    // What the UI reads.
    assert_eq!(
        serde_json::to_value(&row.apps).unwrap(),
        json!([
            {"id": "example-app", "name": "Example App", "version": "1.0.0", "actions": 2,
             "ignored": {"kind": "official"}},
            {"id": "second-app", "name": "Second App", "version": "2.0.0", "actions": 0,
             "ignored": null}
        ])
    );
    assert_eq!(
        serde_json::to_value(&row.warnings).unwrap(),
        json!([{"kind": "duplicateId", "appId": "example-app", "winner": {"kind": "official"}}])
    );
    // Without a duplicate there is no warning.
    assert_eq!(world.row("private-1").warnings, []);
}

#[tokio::test]
async fn a_later_source_loses_to_the_earlier_one_and_its_warning_names_the_winner() {
    let world = World::new();
    add(&world, "Studio").await;
    add_tests_source(&world).await;
    let rows = list(&world.env()).unwrap();
    // The first source added keeps everything it lists.
    assert_eq!(
        ignored_of(&rows[0]),
        [("example-app", None), ("second-app", None)]
    );
    assert_eq!(rows[0].warnings, []);
    // The second serves only what the first does not list, and says who owns the rest.
    assert_eq!(
        ignored_of(&rows[1]),
        [
            ("example-app", Some(&studio())),
            ("second-app", Some(&studio())),
            ("third-app", None)
        ]
    );
    assert_eq!(
        rows[1].warnings,
        [
            duplicate("example-app", studio()),
            duplicate("second-app", studio())
        ]
    );
    assert_eq!(
        serde_json::to_value(&rows[1].warnings[0]).unwrap(),
        json!({"kind": "duplicateId", "appId": "example-app",
               "winner": {"kind": "source", "id": "private-1", "label": "Studio"}})
    );
    // The official catalog outranks both.
    let official = official_ids(&["second-app"]);
    let rows = list(&world.env_official(&official)).unwrap();
    assert_eq!(
        ignored_of(&rows[1]),
        [
            ("example-app", Some(&studio())),
            ("second-app", Some(&Provider::Official)),
            ("third-app", None)
        ]
    );
}

#[tokio::test]
async fn the_rule_is_evaluated_at_every_listing_and_never_stored() {
    let world = World::new();
    add(&world, "Studio").await;
    let config = world.config();
    let copy = world.copy_text("private-1", &key_a()).unwrap();
    for (official, ignored) in [
        (official_ids(&[]), 0),
        (official_ids(&["example-app", "second-app"]), 2),
        (official_ids(&[]), 0),
        (official_ids(&["second-app"]), 1),
    ] {
        let rows = list(&world.env_official(&official)).unwrap();
        assert_eq!(
            rows[0]
                .apps
                .iter()
                .filter(|app| app.ignored.is_some())
                .count(),
            ignored,
            "{official:?}"
        );
        assert_eq!(rows[0].warnings.len(), ignored, "{official:?}");
    }
    // Nothing about it reached the configuration or the cached copy.
    assert_eq!(world.config(), config);
    assert_eq!(world.copy_text("private-1", &key_a()).unwrap(), copy);
}

#[tokio::test]
async fn a_row_returned_by_confirm_and_refresh_carries_the_rule_too() {
    let world = World::new();
    world.serve(&doc_1());
    let official = official_ids(&["example-app"]);
    let shown = preview(
        check(&world.env_official(&official), request(URL, &key_a()))
            .await
            .unwrap(),
    );
    let done = confirm(&world.env_official(&official), &shown.token, Some("Studio")).unwrap();
    assert_eq!(
        ignored_of(&done.row),
        [
            ("example-app", Some(&Provider::Official)),
            ("second-app", None)
        ]
    );
    let again = refresh(&world.env_official(&official), "private-1")
        .await
        .unwrap();
    assert_eq!(ignored_of(&again.row), ignored_of(&done.row));
    assert_eq!(
        again.row.warnings,
        [duplicate("example-app", Provider::Official)]
    );
}

#[tokio::test]
async fn a_preview_names_the_winner_of_every_id_the_new_source_repeats_and_stores_nothing() {
    let world = World::new();
    add(&world, "Studio").await;
    world.network.serve_doc(OTHER_URL, &doc_2());
    let official = official_ids(&["example-app"]);
    let config = world.config();
    world.network.clear_requests();
    let shown = preview(
        check(&world.env_official(&official), request(OTHER_URL, &key_a()))
            .await
            .unwrap(),
    );
    // A new source goes last, so it loses to the official catalog and to every source before it.
    assert_eq!(
        shown
            .apps
            .iter()
            .map(|app| (app.id.as_str(), app.ignored.clone(), app.actions))
            .collect::<Vec<_>>(),
        [
            ("example-app", Some(Provider::Official), 2),
            ("second-app", Some(studio()), 0),
            ("third-app", None, 0)
        ]
    );
    assert_eq!(
        shown.warnings,
        [
            duplicate("example-app", Provider::Official),
            duplicate("second-app", studio())
        ]
    );
    // It only fetched the two files and stored nothing.
    assert_eq!(world.config(), config);
    assert_eq!(world.entries().len(), 1);
    let mut requests = world.network.requests();
    requests.sort();
    assert_eq!(
        requests,
        [OTHER_URL, &format!("{OTHER_URL}.sig")] as [&str; 2]
    );
    // Without the official ids the new source still loses to Studio on the two ids they share.
    let clean = preview(
        check(&world.env(), request(OTHER_URL, &key_a()))
            .await
            .unwrap(),
    );
    assert_eq!(
        clean.warnings,
        [
            duplicate("example-app", studio()),
            duplicate("second-app", studio())
        ]
    );
}

#[tokio::test]
async fn a_key_review_judges_the_new_copy_at_the_sources_own_place() {
    let world = World::new();
    add(&world, "Studio").await;
    add_tests_source(&world).await;
    // The second source's copy, signed by the rotated key, judged after Studio.
    world.network.serve_doc(OTHER_URL, &doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-2", &key_b()))
            .await
            .unwrap(),
    );
    assert_eq!(
        shown
            .apps
            .iter()
            .map(|app| (app.id.as_str(), app.ignored.clone()))
            .collect::<Vec<_>>(),
        [
            ("example-app", Some(studio())),
            ("second-app", Some(studio())),
            ("third-app", None)
        ]
    );
    assert_eq!(
        shown.warnings,
        [
            duplicate("example-app", studio()),
            duplicate("second-app", studio())
        ]
    );
    // The first source is first: whatever the second lists, it loses nothing.
    world.network.serve_doc(URL, &doc_2_key_b());
    let shown = preview(
        check(&world.env(), review("private-1", &key_b()))
            .await
            .unwrap(),
    );
    assert!(shown.apps.iter().all(|app| app.ignored.is_none()));
    assert_eq!(shown.warnings, []);
}

#[tokio::test]
async fn no_picture_is_planned_for_an_app_the_rule_ignores_and_it_returns_with_the_app() {
    use images::Kind::{Art, Icon};
    let world = World::new();
    world.serve(&doc_1());
    let official = official_ids(&["example-app"]);
    let shown = preview(
        check(&world.env_official(&official), request(URL, &key_a()))
            .await
            .unwrap(),
    );
    let work = confirm(&world.env_official(&official), &shown.token, Some("Studio"))
        .unwrap()
        .images
        .unwrap();
    // Only the app that is used asks for its picture: no request goes to the host an ignored app
    // names.
    assert_eq!(
        work.jobs
            .iter()
            .map(|job| (job.app_id.as_str(), job.kind))
            .collect::<Vec<_>>(),
        [("second-app", Icon)]
    );
    serve_pictures(&world, PNG);
    world.network.clear_requests();
    sync_pictures(&world, work).await;
    assert_eq!(world.network.requests(), [SECOND_ICON_URL]);
    // When the official catalog drops the id, the next refresh plans the app's pictures.
    let back = refresh(&world.env(), "private-1")
        .await
        .unwrap()
        .images
        .unwrap();
    assert_eq!(
        back.jobs
            .iter()
            .map(|job| (job.app_id.as_str(), job.kind))
            .collect::<Vec<_>>(),
        [
            ("example-app", Icon),
            ("example-app", Art),
            ("second-app", Icon)
        ]
    );
}

#[tokio::test]
async fn a_picture_is_never_served_for_an_id_the_official_catalog_provides() {
    use images::Kind::{Art, Icon};
    let world = World::new();
    let work = add_from(&world, URL, &doc_1(), "Studio").await;
    serve_pictures(&world, PNG);
    sync_pictures(&world, work).await;
    assert_eq!(
        picture(&world, "example-app", Icon),
        Some(data(PNG, "image/png"))
    );
    // The official catalog now provides the id: the private entry is ignored whole, pictures
    // included, though its files are still cached.
    let official = official_ids(&["example-app"]);
    let env = world.env_official(&official);
    assert_eq!(app_image(&env, "example-app", Icon), None);
    assert_eq!(app_image(&env, "example-app", Art), None);
    assert_eq!(
        app_image(&env, "second-app", Icon),
        Some(data(JPEG, "image/jpeg"))
    );
}

// ---- the private apps, for the webview ---------------------------------------------------------

fn second_app_json() -> Value {
    json!({
        "id": "second-app", "name": "Second App", "tagline": "Another private app",
        "description": "Second App is a fictional private app used only by tests.",
        "tags": ["Test"], "integrationLevel": "full", "version": "2.0.0",
        "releasedAt": "2026-11-20T08:00:00Z", "featured": false,
        "news": [], "actions": [], "hasIcon": true, "hasArt": false
    })
}

fn example_app_json() -> Value {
    json!({
        "id": "example-app", "name": "Example App", "tagline": "A private app",
        "description": "Example App is a fictional private app used only by tests.",
        "tags": ["Test"], "integrationLevel": "full", "version": "1.0.0",
        "releasedAt": "2026-11-20T08:00:00Z", "featured": false,
        "news": [{"id": "release", "title": "Example release", "text": "A fictional release.",
                  "publishedAt": "2026-11-20T08:00:00Z", "kind": "new"}],
        "actions": [{"id": "new-capture", "label": "New capture", "icon": "camera"},
                    {"id": "pause", "label": "Pause"}],
        "hasIcon": true, "hasArt": true
    })
}

#[tokio::test]
async fn the_private_apps_are_listed_per_source_with_its_state_in_the_shape_the_webview_reads() {
    let world = World::new();
    assert_eq!(catalog_apps(&world.env()).unwrap(), vec![]);
    add(&world, "Studio").await;
    assert_eq!(
        serde_json::to_value(catalog_apps(&world.env()).unwrap()).unwrap(),
        json!([{
            "sourceId": "private-1",
            "label": "Studio",
            "state": {"kind": "verified"},
            "apps": [example_app_json(), second_app_json()]
        }])
    );
}

#[tokio::test]
async fn the_private_apps_leave_out_what_the_precedence_rule_ignores() {
    let world = World::new();
    add(&world, "Studio").await;
    add_tests_source(&world).await;
    let sources = catalog_apps(&world.env()).unwrap();
    assert_eq!(
        sources
            .iter()
            .map(|source| {
                (
                    source.source_id.as_str(),
                    source
                        .apps
                        .iter()
                        .map(|app| app.id.as_str())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>(),
        [
            ("private-1", vec!["example-app", "second-app"]),
            ("private-2", vec!["third-app"])
        ]
    );
    // And the official catalog takes precedence over both.
    let official = official_ids(&["example-app", "third-app"]);
    let sources = catalog_apps(&world.env_official(&official)).unwrap();
    assert_eq!(
        sources
            .iter()
            .map(|source| source
                .apps
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        [vec!["second-app"], Vec::<&str>::new()]
    );
    // A source that serves nothing is still listed: the catalog view needs its state.
    assert_eq!(sources[1].label, "Tests");
    assert_eq!(sources[1].state, SourceState::Verified);
}

#[tokio::test]
async fn a_source_with_no_copy_has_no_apps_and_a_failing_one_keeps_serving_its_copy() {
    let world = World::new();
    add(&world, "Studio").await;
    // A signature by another key: the document is ignored and the copy keeps serving, with the
    // warning in the state.
    world.serve(&doc_1_key_b());
    refreshed(&world, "private-1").await;
    let sources = catalog_apps(&world.env()).unwrap();
    assert!(matches!(sources[0].state, SourceState::KeyChanged { .. }));
    assert_eq!(sources[0].apps.len(), 2);
    // The copy is lost: never loaded, so no apps.
    std::fs::remove_file(
        world
            .cache
            .source_dir("private-1")
            .unwrap()
            .join("cache.json"),
    )
    .unwrap();
    let sources = catalog_apps(&world.env()).unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].apps, vec![]);
    assert_eq!(sources[0].label, "Studio");
}

#[test]
fn an_app_is_projected_for_the_webview_without_install_fields_or_picture_addresses() {
    let document = nexo_catalog::parse_private_catalog_v5(include_str!(
        "../../../../../crates/nexo-catalog/fixtures/private-v5.json"
    ))
    .unwrap();
    let views: Vec<Value> = project_private_catalog_v5(&document, "windows-x86_64")
        .apps
        .iter()
        .map(|app| serde_json::to_value(app_view(app)).unwrap())
        .collect();
    assert_eq!(
        views[0],
        json!({
            "id": "example-app", "name": "Example App", "tagline": "A private app",
            "description": "Listed, detected and opened by Nexo.",
            "tags": ["Example", "Private"], "integrationLevel": "full", "version": "1.0.0",
            "releasedAt": "2026-11-20T08:00:00Z", "featured": true,
            "links": {"youtube": "https://youtube.com/@example"},
            "news": [{"id": "release", "title": "Example release",
                      "text": "A fictional release announcement.",
                      "publishedAt": "2026-11-20T08:00:00Z", "kind": "new"}],
            "actions": [{"id": "new-capture", "label": "New capture", "icon": "camera",
                         "group": "Capture"},
                        {"id": "pause", "label": "Pause"}],
            "hasIcon": true, "hasArt": true
        })
    );
    assert_eq!(
        views[1],
        json!({
            "id": "with-install-fields", "name": "Install Fields",
            "tagline": "Carries install fields nothing reads yet",
            "description": "The install fields are checked but not consumed in this phase.",
            "tags": [], "integrationLevel": "update", "version": "1.2.3",
            "releasedAt": "2026-11-25T08:00:00Z", "featured": false,
            "news": [], "actions": [], "hasIcon": true, "hasArt": false
        })
    );
    // No install field, detection hint or picture address ever reaches the webview.
    let text = serde_json::to_string(&views).unwrap();
    for forbidden in [
        "installerUrl",
        "latestJsonUrl",
        "updaterPublicKey",
        "downloads.example.com",
        "iconUrl",
        "artUrl",
        "example.com/nexo",
        "detection",
        "displayName",
        "executableRelativePath",
    ] {
        assert!(!text.contains(forbidden), "{forbidden}");
    }
}

#[tokio::test]
async fn removing_a_source_takes_its_apps_out_of_what_the_webview_reads_and_spares_linked_local_apps()
 {
    let world = World::new();
    add(&world, "Studio").await;
    // A local app linked by protocol id to one of the source's apps, in the same configuration.
    let mut config = world.config();
    config["localApps"] = json!([{
        "id": "manual-1", "name": "My Second", "executable": "C:\\Apps\\Second.exe",
        "protocolId": "second-app"
    }]);
    world.write_config(&config);
    assert_eq!(catalog_apps(&world.env()).unwrap().len(), 1);
    remove(&world.env(), "private-1").unwrap();
    // The source and its apps are gone from the private catalog and from the effective one.
    assert_eq!(catalog_apps(&world.env()).unwrap(), vec![]);
    let effective = effective::Effective::build(
        Err("nexo.appNoCatalog".into()),
        &world.cache,
        "windows-x86_64",
        effective::stored(&world.store),
    );
    assert!(effective.apps.is_empty());
    assert!(!world.cache.source_dir("private-1").unwrap().exists());
    // The linked local app is exactly as it was.
    assert_eq!(world.config()["localApps"], config["localApps"]);
    assert_eq!(world.config()["version"], 4);
}
