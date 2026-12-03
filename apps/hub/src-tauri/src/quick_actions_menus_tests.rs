use super::*;
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

const FIRST: &str = "2024-02-29T12:34:56Z";
const LATER: &str = "2024-02-29T12:35:12Z";
static NEXT: AtomicU64 = AtomicU64::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nexo-quick-actions-menus-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn file(&self) -> PathBuf {
        self.0.join(FILE_NAME)
    }

    fn load(&self) -> MenuCache {
        MenuCache::load(&self.0)
    }

    fn report(&self, cache: &mut MenuCache, items: &[MenuItem], seen: &str) -> bool {
        let changed = cache.merge(&app(), items, || seen.into());
        if changed {
            cache.write(&self.0).unwrap();
        }
        changed
    }

    fn raw(&self) -> Value {
        serde_json::from_slice(&fs::read(self.file()).unwrap()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn app() -> AppInfo {
    AppInfo {
        id: "cadencia".into(),
        name: "Cadencia".into(),
        version: "1.0.0".into(),
    }
}

fn action(id: &str, label: &str) -> MenuItem {
    MenuItem {
        id: id.into(),
        label: label.into(),
        enabled: true,
        checked: None,
        icon: None,
        group: None,
    }
}

#[test]
fn quick_actions_cache_reads_v1_and_round_trips_the_wire_shape() {
    let f = Fixture::new();
    let raw = json!({
        "version": 1,
        "apps": {
            "cadencia": {
                "name": "Cadencia",
                "items": [{"id": "queue", "label": "Cola"}],
                "seenAt": FIRST
            },
            "quorb": {"name": "Quorb", "items": [], "seenAt": LATER}
        }
    });
    let encoded = raw.to_string();
    fs::write(f.file(), &encoded).unwrap();
    let cache = f.load();
    assert_eq!(
        serde_json::from_slice::<Value>(&cache.serialize().unwrap()).unwrap(),
        raw
    );
    assert_eq!(fs::read_to_string(f.file()).unwrap(), encoded);
}

#[test]
fn quick_actions_cache_ignores_invalid_or_unreadable_files_until_a_change() {
    let missing = Fixture::new();
    assert_eq!(missing.load(), MenuCache::default());
    assert!(!missing.file().exists());

    let unreadable = Fixture::new();
    fs::create_dir(unreadable.file()).unwrap();
    assert_eq!(unreadable.load(), MenuCache::default());
    assert!(unreadable.file().is_dir());

    for bytes in [
        &b"\xff"[..],
        &b"{broken"[..],
        &br#"{"version":1,"apps":{"cadencia":{"name":"Cadencia","items":[]}}}"#[..],
        &br#"{"version":2,"apps":{"quorb":{"name":"Quorb","items":[],"seenAt":"2024-02-29T12:34:56Z"}}}"#[..],
    ] {
        let f = Fixture::new();
        fs::write(f.file(), bytes).unwrap();
        let mut cache = f.load();
        assert_eq!(cache, MenuCache::default());
        assert_eq!(fs::read(f.file()).unwrap(), bytes);
        // An explicitly reported empty menu is known, unlike a missing menu.
        assert!(f.report(&mut cache, &[], FIRST));
        assert_eq!(
            f.raw(),
            json!({"version": 1, "apps": {
                "cadencia": {"name": "Cadencia", "items": [], "seenAt": FIRST}
            }})
        );
        assert_eq!(f.load(), cache);
        assert_eq!(fs::read_dir(&f.0).unwrap().count(), 1);
    }
}

#[test]
fn quick_actions_cache_records_only_changes_to_the_persisted_menu() {
    let f = Fixture::new();
    let mut cache = f.load();
    let items = [action("queue", "Cola"), action("drafts", "Borradores")];
    assert!(f.report(&mut cache, &items, FIRST));

    // The formatting change is our write counter even on filesystems with coarse mtimes.
    let before = f.raw().to_string();
    fs::write(f.file(), &before).unwrap();
    assert!(!f.report(&mut cache, &items, LATER));
    let mut transient = items.clone();
    transient[0].enabled = false;
    transient[1].checked = Some(true);
    assert!(!f.report(&mut cache, &transient, LATER));
    assert_eq!(fs::read_to_string(f.file()).unwrap(), before);
    assert_eq!(cache.apps["cadencia"].seen_at, FIRST);

    let changed = [action("drafts", "Borradores"), action("queue", "En cola")];
    assert!(f.report(&mut cache, &changed, LATER));
    assert_eq!(
        f.raw()["apps"]["cadencia"],
        json!({
            "name": "Cadencia",
            "items": [{"id": "drafts", "label": "Borradores"}, {"id": "queue", "label": "En cola"}],
            "seenAt": LATER
        })
    );

    assert!(f.report(&mut cache, &[], LATER));
    assert_eq!(f.raw()["apps"]["cadencia"]["items"], json!([]));
    assert_eq!(f.load(), cache);
    assert_eq!(fs::read_dir(&f.0).unwrap().count(), 1);
}

#[test]
fn quick_actions_cache_formats_seen_at_as_rfc3339_utc() {
    assert_eq!(rfc3339(UNIX_EPOCH), "1970-01-01T00:00:00Z");
    assert_eq!(
        rfc3339(UNIX_EPOCH + Duration::from_secs(1_709_210_096)),
        FIRST
    );
}
