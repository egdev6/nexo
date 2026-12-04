use super::*;
use crate::install_download::{Body, NetworkError, Response, ResponseKind};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{collections::VecDeque, sync::Mutex};

const URL: &str = "https://github.com/egdev6/example/releases/download/v1/example_x64-setup.exe";
const OTHER_URL: &str =
    "https://github.com/egdev6/example/releases/download/v2/example_x64-setup.exe";
const KEY: &str = include_str!("../tests/fixtures/tauri-test.pub");
const OTHER_KEY: &str = include_str!("../tests/fixtures/minisign-test.pub");

fn legacy_catalog_value() -> Value {
    let mut value: Value = serde_json::from_str(include_str!(
        "../../../../crates/nexo-catalog/fixtures/minimal.json"
    ))
    .unwrap();
    value["schemaVersion"] = json!(3);
    value["apps"][0]["installerUrl"] = json!(URL);
    value["apps"][0]["latestJsonUrl"] =
        json!("https://github.com/egdev6/example/releases/download/v1/latest.json");
    value["apps"][0]["updaterPublicKey"] = json!(STANDARD.encode(KEY));
    value["apps"][0]["version"] = json!("1.0.0");
    value["apps"][0]["detection"] = json!({"windows": {
        "displayName": "Minimal", "publisher": "Example", "executableRelativePath": "Minimal.exe"
    }});
    value
}

fn catalog_value() -> Value {
    let mut value = legacy_catalog_value();
    value["schemaVersion"] = json!(4);
    let app = value["apps"][0].as_object_mut().unwrap();
    let mut entry = serde_json::Map::new();
    for field in [
        "installerUrl",
        "latestJsonUrl",
        "version",
        "releasedAt",
        "updaterPublicKey",
    ] {
        entry.insert(field.into(), app.remove(field).unwrap());
    }
    entry.insert(
        "detection".into(),
        app.remove("detection").unwrap()["windows"].clone(),
    );
    app.insert("platforms".into(), json!({"windows-x86_64": entry}));
    value
}

fn v5_catalog_value() -> Value {
    let mut value = catalog_value();
    value["schemaVersion"] = json!(5);
    value["apps"][0]["actions"] = json!([{"id": "pause", "label": "Pause", "icon": "pause"}]);
    value
}

fn fresh(value: &Value) -> FreshCatalog {
    let document = nexo_catalog::parse_catalog_v4(&value.to_string()).unwrap();
    FreshCatalog {
        catalog: nexo_catalog::project_catalog_v4(&document, "windows-x86_64"),
    }
}

fn test_feed(network: FakeNetwork) -> NativeFeed<FakeNetwork> {
    NativeFeed::for_platform(network, Some("windows-x86_64"))
}

enum Reply {
    Ok {
        length: Option<u64>,
        chunks: Vec<Vec<u8>>,
    },
    Redirect,
    WrongUrl,
    Failed,
    Network,
    PendingConnection,
    PendingBody,
}

fn body(bytes: &[u8]) -> Reply {
    Reply::Ok {
        length: Some(bytes.len() as u64),
        chunks: vec![bytes.to_vec()],
    }
}

struct FakeBody {
    chunks: VecDeque<Vec<u8>>,
    pending: bool,
}

impl Body for FakeBody {
    async fn next(&mut self) -> Result<Option<Vec<u8>>, NetworkError> {
        if self.pending {
            return std::future::pending().await;
        }
        Ok(self.chunks.pop_front())
    }
}

struct FakeNetwork {
    replies: Mutex<VecDeque<Reply>>,
    requests: Mutex<Vec<String>>,
}

impl FakeNetwork {
    fn new(replies: Vec<Reply>) -> Self {
        Self {
            replies: Mutex::new(replies.into()),
            requests: Mutex::new(vec![]),
        }
    }
    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

impl Network for FakeNetwork {
    type Body = FakeBody;
    async fn get(&self, url: &str) -> Result<Response<Self::Body>, NetworkError> {
        self.requests.lock().unwrap().push(url.into());
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected request");
        let mut effective_url = url.to_owned();
        let kind = match reply {
            Reply::Ok { length, chunks } => ResponseKind::Ok {
                length,
                body: FakeBody {
                    chunks: chunks.into(),
                    pending: false,
                },
            },
            Reply::Redirect => ResponseKind::Redirect("https://evil.example/catalog.json".into()),
            Reply::WrongUrl => {
                effective_url = "https://evil.example/catalog.json".into();
                ResponseKind::Failed
            }
            Reply::Failed => ResponseKind::Failed,
            Reply::Network => return Err(NetworkError),
            Reply::PendingConnection => return std::future::pending().await,
            Reply::PendingBody => ResponseKind::Ok {
                length: None,
                body: FakeBody {
                    chunks: VecDeque::new(),
                    pending: true,
                },
            },
        };
        Ok(Response {
            effective_url,
            kind,
        })
    }
}

#[tokio::test]
async fn fetches_the_official_v5_feed_first_and_keeps_its_actions() {
    let text = v5_catalog_value().to_string();
    let feed = test_feed(FakeNetwork::new(vec![body(text.as_bytes())]));
    let catalog = feed.fetch().await.unwrap();
    let selected = catalog.select("minimal").unwrap();
    assert_eq!(selected.app().installer_url, URL);
    assert_eq!(
        selected.app().updater_public_key.as_deref(),
        Some(STANDARD.encode(KEY).as_str())
    );
    assert_eq!(
        serde_json::to_value(&selected.app().actions).unwrap(),
        json!([{"id": "pause", "label": "Pause", "icon": "pause"}])
    );
    assert_eq!(feed.network.requests(), [OFFICIAL_V5_FEED]);
}

#[tokio::test]
async fn falls_back_to_the_frozen_v4_feed_when_v5_is_missing() {
    // The HTTP adapter reports any non-success status, such as a 404, as `Failed`.
    let text = catalog_value().to_string();
    let feed = test_feed(FakeNetwork::new(vec![Reply::Failed, body(text.as_bytes())]));
    let catalog = feed.fetch().await.unwrap();
    let selected = catalog.select("minimal").unwrap();
    assert_eq!(selected.app().installer_url, URL);
    assert_eq!(selected.app().actions, None);
    assert_eq!(
        feed.network.requests(),
        [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
    );
}

#[tokio::test]
async fn falls_back_to_v4_when_the_v5_response_is_unusable() {
    let v4 = catalog_value().to_string();
    let mut duplicate_actions = v5_catalog_value();
    duplicate_actions["apps"][0]["actions"] =
        json!([{"id": "a", "label": "A"}, {"id": "a", "label": "B"}]);
    let mut future = v5_catalog_value();
    future["schemaVersion"] = json!(6);
    let mut invalid_url = v5_catalog_value();
    invalid_url["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] =
        json!("https://github.com.evil/egdev6/example/releases/download/v1/a.exe");
    let unusable = [
        ("redirect", Reply::Redirect),
        ("wrong effective URL", Reply::WrongUrl),
        ("failed status", Reply::Failed),
        ("malformed JSON", body(b"{")),
        ("invalid UTF-8", body(&[0xff])),
        ("a v4 document at the v5 URL", body(v4.as_bytes())),
        (
            "duplicate action ids",
            body(duplicate_actions.to_string().as_bytes()),
        ),
        ("future schema version", body(future.to_string().as_bytes())),
        (
            "policy-invalid URL",
            body(invalid_url.to_string().as_bytes()),
        ),
        (
            "oversized",
            Reply::Ok {
                length: Some(FEED_LIMIT + 1),
                chunks: vec![],
            },
        ),
        (
            "truncated",
            Reply::Ok {
                length: Some(2),
                chunks: vec![b"x".to_vec()],
            },
        ),
    ];
    for (name, reply) in unusable {
        let feed = test_feed(FakeNetwork::new(vec![reply, body(v4.as_bytes())]));
        let catalog = feed.fetch().await.expect(name);
        let selected = catalog.select("minimal").expect(name);
        assert_eq!(selected.app().actions, None, "{name}");
        assert_eq!(
            feed.network.requests(),
            [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED],
            "{name}"
        );
    }
}

#[tokio::test]
async fn the_next_fetch_starts_at_v5_again_after_a_fallback() {
    let v4 = catalog_value().to_string();
    let v5 = v5_catalog_value().to_string();
    let feed = test_feed(FakeNetwork::new(vec![
        Reply::Failed,
        body(v4.as_bytes()),
        body(v5.as_bytes()),
    ]));
    assert_eq!(
        feed.fetch()
            .await
            .unwrap()
            .select("minimal")
            .unwrap()
            .app()
            .actions,
        None
    );
    assert!(
        feed.fetch()
            .await
            .unwrap()
            .select("minimal")
            .unwrap()
            .app()
            .actions
            .is_some()
    );
    assert_eq!(
        feed.network.requests(),
        [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED, OFFICIAL_V5_FEED]
    );
}

#[tokio::test]
async fn the_v4_attempt_decides_the_error_when_both_feeds_fail() {
    let v5 = v5_catalog_value().to_string();
    let cases = [
        (
            "both failed",
            vec![Reply::Failed, Reply::Failed],
            FeedError::InvalidResponse,
        ),
        (
            "v4 unreachable",
            vec![Reply::Failed, Reply::Network],
            FeedError::Network,
        ),
        (
            "v4 malformed",
            vec![Reply::Failed, body(b"{")],
            FeedError::InvalidCatalog,
        ),
        (
            "a v5 document at the v4 URL",
            vec![Reply::Failed, body(v5.as_bytes())],
            FeedError::InvalidCatalog,
        ),
    ];
    for (name, replies, expected) in cases {
        let feed = test_feed(FakeNetwork::new(replies));
        assert_eq!(feed.fetch().await.unwrap_err(), expected, "{name}");
        assert_eq!(
            feed.network.requests(),
            [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED],
            "{name}"
        );
    }
}

#[tokio::test]
async fn does_not_try_v4_when_v5_never_answered() {
    let feed = test_feed(FakeNetwork::new(vec![Reply::Network]));
    assert_eq!(feed.fetch().await.unwrap_err(), FeedError::Network);
    assert_eq!(feed.network.requests(), [OFFICIAL_V5_FEED]);
}

#[tokio::test]
async fn each_fetch_is_fresh_and_failure_never_falls_back_to_previous_data() {
    let text = v5_catalog_value().to_string();
    let feed = test_feed(FakeNetwork::new(vec![
        body(text.as_bytes()),
        Reply::Network,
    ]));
    assert_eq!(
        feed.fetch()
            .await
            .unwrap()
            .select("minimal")
            .unwrap()
            .app()
            .id,
        "minimal"
    );
    assert_eq!(feed.fetch().await.unwrap_err(), FeedError::Network);
    assert_eq!(
        feed.network.requests(),
        [OFFICIAL_V5_FEED, OFFICIAL_V5_FEED]
    );
}

#[tokio::test]
async fn rejects_redirects_changed_effective_urls_and_failed_responses() {
    let replies: [fn() -> Reply; 3] = [|| Reply::Redirect, || Reply::WrongUrl, || Reply::Failed];
    for reply in replies {
        let feed = test_feed(FakeNetwork::new(vec![reply(), reply()]));
        assert_eq!(feed.fetch().await.unwrap_err(), FeedError::InvalidResponse);
        assert_eq!(
            feed.network.requests(),
            [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
        );
    }
}

#[tokio::test]
async fn rejects_old_malformed_or_policy_invalid_catalogs() {
    let valid = catalog_value();
    let mut documents = vec![b"{".to_vec(), vec![0xff]];
    for version in [1, 2, 3] {
        documents.push(
            json!({"schemaVersion": version, "apps": []})
                .to_string()
                .into_bytes(),
        );
    }
    let mut invalid_url = valid.clone();
    invalid_url["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] =
        json!("https://github.com.evil/egdev6/example/releases/download/v1/a.exe");
    documents.push(invalid_url.to_string().into_bytes());
    let mut invalid_key = valid;
    invalid_key["apps"][0]["platforms"]["windows-x86_64"]["updaterPublicKey"] = json!("not-a-key");
    documents.push(invalid_key.to_string().into_bytes());
    let mut v5_invalid_url = v5_catalog_value();
    v5_invalid_url["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] =
        json!("https://github.com.evil/egdev6/example/releases/download/v1/a.exe");
    documents.push(v5_invalid_url.to_string().into_bytes());
    let mut v5_invalid_actions = v5_catalog_value();
    v5_invalid_actions["apps"][0]["actions"] = json!([{"id": "a"}]);
    documents.push(v5_invalid_actions.to_string().into_bytes());
    // A v4 document may not carry actions, so Nexo 0.3.0 and this client agree on it.
    let mut v4_with_actions = catalog_value();
    v4_with_actions["apps"][0]["actions"] = json!([]);
    documents.push(v4_with_actions.to_string().into_bytes());
    for document in documents {
        // Both feeds serve the same bytes, so the fallback is attempted and rejected too.
        let feed = test_feed(FakeNetwork::new(vec![body(&document), body(&document)]));
        assert_eq!(feed.fetch().await.unwrap_err(), FeedError::InvalidCatalog);
        assert_eq!(
            feed.network.requests(),
            [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
        );
    }
}

#[tokio::test]
async fn native_feed_rejects_a_valid_v3_document() {
    let text = legacy_catalog_value().to_string();
    let feed = test_feed(FakeNetwork::new(vec![
        body(text.as_bytes()),
        body(text.as_bytes()),
    ]));
    assert_eq!(feed.fetch().await.unwrap_err(), FeedError::InvalidCatalog);
    assert_eq!(
        feed.network.requests(),
        [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
    );
}

#[tokio::test]
async fn fetch_projects_the_requested_platform_and_hides_every_app_when_unknown() {
    let text = include_str!("../../../../crates/nexo-catalog/fixtures/v5.json");
    for (platform, expected_ids) in [
        (Some("windows-x86_64"), vec!["example-app", "windows-only"]),
        (Some("darwin-aarch64"), vec!["example-app"]),
        (Some("linux-x86_64"), vec![]),
        (None, vec![]),
    ] {
        let feed =
            NativeFeed::for_platform(FakeNetwork::new(vec![body(text.as_bytes())]), platform);
        let catalog = feed.fetch().await.unwrap();
        assert_eq!(
            catalog
                .catalog()
                .apps
                .iter()
                .map(|app| app.id.as_str())
                .collect::<Vec<_>>(),
            expected_ids
        );
        if platform != Some("windows-x86_64") {
            assert_eq!(
                catalog.select("windows-only"),
                Err(SelectionError::NotOfficial)
            );
        }
    }
    let feed = NativeFeed::new(FakeNetwork::new(vec![body(text.as_bytes())]));
    let actual = feed.fetch().await.unwrap();
    let document = nexo_catalog::parse_catalog_v5(text).unwrap();
    assert_eq!(
        actual.catalog(),
        &nexo_catalog::project_catalog_v5(
            &document,
            crate::platform::platform_key().as_deref().unwrap_or("")
        )
    );
}

#[tokio::test]
async fn the_v4_fallback_projects_the_platform_without_actions() {
    let v4 = include_str!("../../../../crates/nexo-catalog/fixtures/v4.json");
    let feed = NativeFeed::for_platform(
        FakeNetwork::new(vec![Reply::Failed, body(v4.as_bytes())]),
        Some("windows-x86_64"),
    );
    let catalog = feed.fetch().await.unwrap();
    assert_eq!(
        catalog
            .catalog()
            .apps
            .iter()
            .map(|app| app.id.as_str())
            .collect::<Vec<_>>(),
        ["example-app", "windows-only"]
    );
    assert!(
        catalog
            .catalog()
            .apps
            .iter()
            .all(|app| app.actions.is_none())
    );
}

#[tokio::test]
async fn bounds_feed_bytes_and_rejects_length_mismatches_on_both_feeds() {
    type Case = (fn() -> Reply, FeedError);
    let cases: [Case; 4] = [
        (
            || Reply::Ok {
                length: Some(FEED_LIMIT + 1),
                chunks: vec![],
            },
            FeedError::TooLarge,
        ),
        (
            || Reply::Ok {
                length: None,
                chunks: vec![vec![b'x'; FEED_LIMIT as usize], vec![b'x']],
            },
            FeedError::TooLarge,
        ),
        (
            || Reply::Ok {
                length: Some(2),
                chunks: vec![b"x".to_vec()],
            },
            FeedError::LengthMismatch,
        ),
        (
            || Reply::Ok {
                length: Some(1),
                chunks: vec![b"xx".to_vec()],
            },
            FeedError::LengthMismatch,
        ),
    ];
    for (reply, expected) in cases {
        // An oversized or truncated v5 response is unusable, so v4 is tried, with the same limits.
        let feed = test_feed(FakeNetwork::new(vec![reply(), reply()]));
        assert_eq!(feed.fetch().await.unwrap_err(), expected);
        assert_eq!(
            feed.network.requests(),
            [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
        );
    }
}

#[tokio::test(start_paused = true)]
async fn bounds_both_connection_and_stream_time_and_does_not_try_v4_after_a_timeout() {
    for reply in [Reply::PendingConnection, Reply::PendingBody] {
        let feed = test_feed(FakeNetwork::new(vec![reply]));
        assert_eq!(feed.fetch().await.unwrap_err(), FeedError::Timeout);
        assert_eq!(feed.network.requests(), [OFFICIAL_V5_FEED]);
    }
}

#[tokio::test(start_paused = true)]
async fn one_time_budget_covers_the_v4_fallback_too() {
    // v5 fails at once and v4 stalls: the whole fetch still ends at the single feed timeout.
    let feed = test_feed(FakeNetwork::new(vec![Reply::Failed, Reply::PendingBody]));
    let started = tokio::time::Instant::now();
    assert_eq!(feed.fetch().await.unwrap_err(), FeedError::Timeout);
    let elapsed = started.elapsed();
    assert!(
        elapsed >= FEED_TIMEOUT && elapsed < FEED_TIMEOUT + Duration::from_secs(1),
        "{elapsed:?}"
    );
    assert_eq!(
        feed.network.requests(),
        [OFFICIAL_V5_FEED, OFFICIAL_V4_FEED]
    );
}

#[test]
fn selecting_requires_an_official_id_and_a_public_key() {
    let mut value = catalog_value();
    let catalog = fresh(&value);
    assert_eq!(catalog.select("unknown"), Err(SelectionError::NotOfficial));
    assert_eq!(catalog.select("minimal").unwrap().app().id, "minimal");
    value["apps"][0]["platforms"]["windows-x86_64"]
        .as_object_mut()
        .unwrap()
        .remove("updaterPublicKey");
    assert_eq!(
        fresh(&value).select("minimal"),
        Err(SelectionError::MissingKey)
    );
}

#[test]
fn keyed_selection_refuses_assets_without_the_x64_nsis_suffix() {
    for asset in [
        "setup.exe",
        "example_x64-setup.msi",
        "example_arm64-setup.exe",
        "example_x64-setup.EXE",
        "example_x64-setup.exe.txt",
    ] {
        let mut value = catalog_value();
        value["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] = json!(format!(
            "https://github.com/egdev6/example/releases/download/v1/{asset}"
        ));
        assert_eq!(
            fresh(&value).select("minimal"),
            Err(SelectionError::UnsupportedInstaller),
            "{asset}"
        );
    }
}

#[test]
fn revalidation_rejects_removal_or_change_of_release_key_and_detection_identity() {
    let original = catalog_value();
    let selection = fresh(&original).select("minimal").unwrap();
    assert_eq!(selection.revalidate(&fresh(&original)).unwrap(), selection);
    let mut cases = vec![];
    let mut removed = original.clone();
    removed["apps"] = json!([]);
    cases.push(removed);
    let mut missing_key = original.clone();
    missing_key["apps"][0]["platforms"]["windows-x86_64"]
        .as_object_mut()
        .unwrap()
        .remove("updaterPublicKey");
    cases.push(missing_key);
    for (field, new_value) in [
        ("id", json!("other")),
        ("installerUrl", json!(OTHER_URL)),
        ("updaterPublicKey", json!(STANDARD.encode(OTHER_KEY))),
        ("version", json!("2.0.0")),
        (
            "detection",
            json!({"displayName": "Other", "publisher": "Example", "executableRelativePath": "Minimal.exe"}),
        ),
    ] {
        let mut changed = original.clone();
        if field == "id" {
            changed["apps"][0][field] = new_value;
        } else {
            changed["apps"][0]["platforms"]["windows-x86_64"][field] = new_value;
        }
        cases.push(changed);
    }
    for changed in cases {
        assert_eq!(
            selection.revalidate(&fresh(&changed)),
            Err(SelectionError::Changed)
        );
    }
    let mut editorial_change = original;
    editorial_change["apps"][0]["tagline"] = json!("New tagline");
    assert!(selection.revalidate(&fresh(&editorial_change)).is_ok());
}
