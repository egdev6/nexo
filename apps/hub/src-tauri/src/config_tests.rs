use super::{FileState, Patch, Source, Store};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Fixture {
    dir: PathBuf,
    store: Store,
}
impl Fixture {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "nexo-settings-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&dir).unwrap();
        let store = Store::new(dir.join("config.json"));
        Self { dir, store }
    }
    fn path(&self) -> PathBuf {
        self.dir.join("config.json")
    }
    fn write(&self, text: &str) {
        std::fs::write(self.path(), text).unwrap();
    }
    fn raw(&self) -> String {
        std::fs::read_to_string(self.path()).unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn rejected_settings_and_recovery_return_stable_codes_without_writing() {
    let future = Fixture::new();
    let raw = r#"{"version":999,"language":"en"}"#;
    future.write(raw);
    assert_eq!(
        future.store.patch(Patch::default()).unwrap_err(),
        "nexo.config.save.future"
    );
    assert_eq!(
        future.store.recover().unwrap_err(),
        "nexo.config.recoveryNotAllowed"
    );
    assert_eq!(future.raw(), raw);

    let corrupt = Fixture::new();
    corrupt.write("{ broken");
    assert_eq!(
        corrupt.store.patch(Patch::default()).unwrap_err(),
        "nexo.config.save.corrupt"
    );
    assert_eq!(corrupt.raw(), "{ broken");

    let unreadable = Fixture::new();
    std::fs::create_dir(unreadable.path()).unwrap();
    assert_eq!(
        unreadable.store.patch(Patch::default()).unwrap_err(),
        "nexo.config.save.unreadable"
    );
    assert!(unreadable.path().is_dir());

    let missing = Fixture::new();
    assert_eq!(
        missing.store.recover().unwrap_err(),
        "nexo.config.recoveryNotAllowed"
    );
    assert!(!missing.path().exists());
}

#[test]
fn native_bootstrap_reads_the_saved_quick_actions_binding_without_writes() {
    let f = Fixture::new();
    assert_eq!(
        super::store_quick_actions(&f.store),
        (String::new(), "press".to_string())
    );
    assert!(!f.path().exists());
    f.write(r#"{"version":4,"quickActionsShortcut":"Ctrl+Alt+Space","quickActionsMode":"hold"}"#);
    let original = f.raw();
    assert_eq!(
        super::store_quick_actions(&f.store),
        ("Ctrl+Alt+Space".to_string(), "hold".to_string())
    );
    assert_eq!(f.raw(), original);
    f.write("{ broken");
    assert_eq!(
        super::store_quick_actions(&f.store),
        (String::new(), "press".to_string())
    );
}

#[test]
fn native_bootstrap_uses_the_same_validated_store_without_writes() {
    use crate::i18n::Locale;

    let f = Fixture::new();
    assert_eq!(super::store_locale(&f.store), Locale::Es);
    assert!(!f.path().exists());
    f.write(r#"{"version":1,"language":" EN ","firstRunComplete":true}"#);
    let original = f.raw();
    assert_eq!(super::store_locale(&f.store), Locale::En);
    assert_eq!(f.raw(), original);
    f.write(r#"{"version":999,"language":"en"}"#);
    let future = f.raw();
    assert_eq!(super::store_locale(&f.store), Locale::Es);
    assert_eq!(f.raw(), future);
    f.write("{ broken");
    assert_eq!(super::store_locale(&f.store), Locale::Es);
    assert_eq!(f.raw(), "{ broken");
    let unreadable = Fixture::new();
    std::fs::create_dir(unreadable.path()).unwrap();
    assert_eq!(super::store_locale(&unreadable.store), Locale::Es);
    assert!(unreadable.path().is_dir());
}

#[test]
fn missing_file_uses_first_run_defaults_without_writing() {
    let f = Fixture::new();
    let snapshot = f.store.read();
    assert_eq!(snapshot.state, FileState::Missing);
    assert_eq!(snapshot.settings.language, "es");
    assert!(!snapshot.settings.start_with_windows);
    assert!(snapshot.settings.show_news_on_open);
    assert!(!snapshot.settings.hide_local_apps);
    assert_eq!(snapshot.settings.accent, "#ff0036");
    assert!(!snapshot.settings.compact);
    assert_eq!(
        (snapshot.settings.opacity, snapshot.settings.blur),
        (85, 24)
    );
    assert!(!snapshot.settings.first_run_complete);
    assert_eq!(snapshot.settings.sources[0].id, "official");
    assert!(!f.path().exists());
}

#[test]
fn hide_local_apps_defaults_for_old_configs_without_rewriting_them() {
    use serde_json::json;

    for version in 0..=4 {
        let f = Fixture::new();
        let original =
            json!({"version": version, "language": "en", "futureField": {"keep": 42}}).to_string();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        let settings = serde_json::to_value(snapshot.settings).unwrap();
        assert_eq!(settings["hideLocalApps"], false);
        assert_eq!(settings["showNewsOnOpen"], true);
        assert_eq!(settings["language"], "en");
        assert_eq!(f.raw(), original);
    }
}

#[test]
fn hide_local_apps_ignores_invalid_config_types() {
    use serde_json::json;

    for invalid in [json!(null), json!("true"), json!(1), json!([]), json!({})] {
        let f = Fixture::new();
        let original = json!({"version": 4, "hideLocalApps": invalid, "compact": true}).to_string();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        let settings = serde_json::to_value(snapshot.settings).unwrap();
        assert_eq!(settings["hideLocalApps"], false);
        assert_eq!(settings["compact"], true);
        assert_eq!(f.raw(), original);
    }
}

#[test]
fn hide_local_apps_patch_round_trips_without_changing_other_data() {
    use serde_json::{Value, json};

    let f = Fixture::new();
    let document = json!({"version": 4, "showNewsOnOpen": false, "futureField": {"keep": 42},
        "localApps": [{"id":"one", "name":"Editor", "executable":"C:\\Editor.exe", "metadata":1}]});
    f.write(&document.to_string());
    for value in [true, false] {
        let patch = serde_json::from_value(json!({"hideLocalApps": value})).unwrap();
        let saved = serde_json::to_value(f.store.patch(patch).unwrap()).unwrap();
        assert_eq!(saved["hideLocalApps"], value);
        assert_eq!(saved["showNewsOnOpen"], false);
        let snapshot = Store::new(f.path()).read();
        assert_eq!(snapshot.state, FileState::Ready);
        assert_eq!(serde_json::to_value(snapshot.settings).unwrap(), saved);
        let raw: Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["version"], 4);
        assert_eq!(raw["futureField"], document["futureField"]);
        assert_eq!(raw["localApps"], document["localApps"]);
        assert_eq!(raw["hideLocalApps"], value);
    }
}

#[test]
fn quick_actions_default_to_no_shortcut_press_default_scale_and_no_apps_without_writing() {
    use serde_json::json;

    let missing = Fixture::new();
    let snapshot = missing.store.read();
    assert_eq!(snapshot.state, FileState::Missing);
    let settings = serde_json::to_value(snapshot.settings).unwrap();
    assert_eq!(settings["quickActionsShortcut"], "");
    assert_eq!(settings["quickActionsMode"], "press");
    assert_eq!(settings["quickActionsScale"], 100);
    assert_eq!(settings["quickActionsApps"], json!([]));
    assert!(!missing.path().exists());

    for version in 0..=4 {
        let f = Fixture::new();
        let original = json!({"version": version, "language": "en", "compact": true}).to_string();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        let settings = serde_json::to_value(snapshot.settings).unwrap();
        assert_eq!(settings["quickActionsShortcut"], "");
        assert_eq!(settings["quickActionsMode"], "press");
        assert_eq!(settings["quickActionsScale"], 100);
        assert_eq!(settings["quickActionsApps"], json!([]));
        assert_eq!(settings["language"], "en");
        assert_eq!(settings["compact"], true);
        assert_eq!(f.raw(), original);
    }
}

#[test]
fn widget_preferences_round_trip_and_clear_without_changing_other_fields() {
    use serde_json::{Value, json};

    let f = Fixture::new();
    let document = json!({
        "version": 4,
        "language": "en",
        "compact": true,
        "quickActionsShortcut": "Alt+F2",
        "quickActionsMode": "hold",
        "futureField": 42,
        "localApps": [{"id": "local:1", "name": "Editor", "executable": "C:\\Editor.exe", "metadata": 1}]
    });
    f.write(&document.to_string());
    let mut expected = serde_json::to_value(f.store.read().settings).unwrap();
    let apps = json!([
        {"id": "official", "enabled": true, "disabledActions": ["hide"]},
        {"id": "local:1", "enabled": false, "disabledActions": []}
    ]);
    for (scale, apps) in [(125, apps), (100, json!([]))] {
        let patch = serde_json::from_value(json!({
            "quickActionsScale": scale,
            "quickActionsApps": apps,
        }))
        .unwrap();
        expected["quickActionsScale"] = json!(scale);
        expected["quickActionsApps"] = apps;
        let saved = f.store.patch(patch).unwrap();
        assert_eq!(serde_json::to_value(&saved).unwrap(), expected);
        let reopened = Store::new(f.path()).read();
        assert_eq!(reopened.state, FileState::Ready);
        assert_eq!(reopened.settings, saved);
        let raw: Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["quickActionsScale"], scale);
        assert_eq!(raw["quickActionsApps"], expected["quickActionsApps"]);
        assert_eq!(raw["version"], 4);
        assert_eq!(raw["futureField"], document["futureField"]);
        assert_eq!(raw["localApps"], document["localApps"]);
    }
}

#[test]
fn widget_scale_clamps_and_rounds_on_load_and_save() {
    use serde_json::{Value, json};

    let f = Fixture::new();
    for (requested, expected) in [
        (-100.0, 75),
        (75.0, 75),
        (77.49, 75),
        (77.5, 80),
        (102.0, 100),
        (103.0, 105),
        (148.0, 150),
        (150.0, 150),
        (10_000.0, 150),
    ] {
        let original = json!({"version": 4, "quickActionsScale": requested}).to_string();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        assert_eq!(
            serde_json::to_value(snapshot.settings).unwrap()["quickActionsScale"],
            expected,
            "loaded {requested}"
        );
        assert_eq!(f.raw(), original);
        let patch = serde_json::from_value(json!({"quickActionsScale": requested})).unwrap();
        let saved = f.store.patch(patch).unwrap();
        assert_eq!(
            serde_json::to_value(&saved).unwrap()["quickActionsScale"],
            expected,
            "saved {requested}"
        );
        let raw: Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["quickActionsScale"], expected);
    }
}

#[test]
fn widget_apps_drop_invalid_and_duplicate_ids_and_keep_first_64_at_each_level() {
    use serde_json::{Value, json};

    let f = Fixture::new();
    let longest = "é".repeat(128);
    let oversized = "é".repeat(129);
    let mut disabled = vec![
        json!(null),
        json!(""),
        json!(oversized),
        json!(longest),
        json!(longest),
    ];
    disabled.extend((0..66).map(|i| json!(format!("action-{i}"))));
    let mut expected_disabled = vec![json!(longest)];
    expected_disabled.extend((0..63).map(|i| json!(format!("action-{i}"))));

    let mut apps = vec![
        json!(null),
        json!({"id": "", "enabled": true, "disabledActions": []}),
        json!({"id": oversized, "enabled": true, "disabledActions": []}),
        json!({"id": longest, "enabled": "true", "disabledActions": []}),
        json!({"id": "invalid-actions", "enabled": true, "disabledActions": {}}),
        json!({"id": longest, "enabled": true, "disabledActions": disabled}),
        json!({"id": longest, "enabled": false, "disabledActions": []}),
    ];
    let app = |i| json!({"id": format!("app-{i}"), "enabled": false, "disabledActions": []});
    apps.extend((0..66).map(app));
    let mut expected =
        vec![json!({"id": longest, "enabled": true, "disabledActions": expected_disabled})];
    expected.extend((0..63).map(app));
    let expected = json!(expected);

    let original = json!({"version": 4, "quickActionsApps": apps}).to_string();
    f.write(&original);
    let snapshot = f.store.read();
    assert_eq!(snapshot.state, FileState::Ready);
    assert_eq!(
        serde_json::to_value(snapshot.settings).unwrap()["quickActionsApps"],
        expected
    );
    assert_eq!(f.raw(), original);

    let patch = serde_json::from_value(json!({"quickActionsApps": apps})).unwrap();
    let saved = f.store.patch(patch).unwrap();
    assert_eq!(
        serde_json::to_value(&saved).unwrap()["quickActionsApps"],
        expected
    );
    assert_eq!(Store::new(f.path()).read().settings, saved);
    assert_eq!(
        serde_json::from_str::<Value>(&f.raw()).unwrap()["quickActionsApps"],
        expected
    );
}

#[test]
fn widget_patch_rejects_unknown_fields_before_saving() {
    let f = Fixture::new();
    let original = r#"{"version":4,"language":"en","quickActionsScale":125}"#;
    f.write(original);
    let reply = serde_json::from_str::<Patch>(r#"{"quickActionsApps":[],"quickActionsOrder":[]}"#);
    assert!(
        reply
            .err()
            .expect("patch must reject unknown keys")
            .to_string()
            .starts_with("unknown field `quickActionsOrder`")
    );
    assert_eq!(f.raw(), original);
}

#[test]
fn quick_actions_round_trip_normalize_and_clear_without_changing_other_fields() {
    use serde_json::{Value, json};

    let f = Fixture::new();
    let document = json!({"version": 4, "language": "en", "compact": true, "unknown": 42});
    f.write(&document.to_string());
    let mut expected = serde_json::to_value(f.store.read().settings).unwrap();
    let limit = "é".repeat(64);
    for (patch, shortcut, mode) in [
        (
            json!({"quickActionsShortcut": " Ctrl+Alt+Space  ", "quickActionsMode": "hold"}),
            "Ctrl+Alt+Space",
            "hold",
        ),
        (
            json!({"quickActionsShortcut": format!(" {limit} ")}),
            limit.as_str(),
            "hold",
        ),
        (json!({"quickActionsShortcut": ""}), "", "hold"),
        (json!({"quickActionsMode": "press"}), "", "press"),
    ] {
        expected["quickActionsShortcut"] = json!(shortcut);
        expected["quickActionsMode"] = json!(mode);
        let saved = f
            .store
            .patch(serde_json::from_value(patch).unwrap())
            .unwrap();
        assert_eq!(serde_json::to_value(&saved).unwrap(), expected);
        let snapshot = Store::new(f.path()).read();
        assert_eq!(snapshot.state, FileState::Ready);
        assert_eq!(snapshot.settings, saved);
        let raw: Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["version"], 4);
        assert_eq!(raw["unknown"], document["unknown"]);
    }
}

#[test]
fn quick_actions_ignore_invalid_values_without_overwriting_a_saved_choice() {
    use serde_json::json;

    let f = Fixture::new();
    let oversized = "A".repeat(65);
    for invalid in [
        json!({"version": 4, "quickActionsShortcut": oversized, "quickActionsMode": "toggle", "compact": true}),
        json!({"version": 4, "quickActionsShortcut": 123, "quickActionsMode": false, "compact": true}),
    ] {
        let original = invalid.to_string();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        let settings = serde_json::to_value(snapshot.settings).unwrap();
        assert_eq!(settings["quickActionsShortcut"], "");
        assert_eq!(settings["quickActionsMode"], "press");
        assert_eq!(settings["compact"], true);
        assert_eq!(f.raw(), original);
    }

    let configured = f
        .store
        .patch(
            serde_json::from_value(json!({
                "quickActionsShortcut": "Alt+F2", "quickActionsMode": "hold"
            }))
            .unwrap(),
        )
        .unwrap();
    let original = f.raw();
    for invalid in [
        json!({"quickActionsShortcut": oversized, "quickActionsMode": "toggle"}),
        json!({"quickActionsShortcut": false, "quickActionsMode": ["press"]}),
        json!({"quickActionsMode": " HOLD "}),
    ] {
        let patch = serde_json::from_value(invalid).unwrap();
        assert_eq!(f.store.patch(patch).unwrap(), configured);
        assert_eq!(f.raw(), original);
        assert_eq!(f.store.read().settings, configured);
    }
    assert!(
        serde_json::from_value::<Patch>(json!({"quickActionsShortcutTypo": "Alt+F2"})).is_err()
    );

    let saved = f
        .store
        .patch(Patch {
            compact: Some(false),
            ..Default::default()
        })
        .unwrap();
    let mut expected = serde_json::to_value(configured).unwrap();
    expected["compact"] = json!(false);
    assert_eq!(serde_json::to_value(saved).unwrap(), expected);
    assert_eq!(
        serde_json::to_value(f.store.read().settings).unwrap(),
        expected
    );
}

#[test]
fn patches_round_trip_onboarding_appearance_news_and_ordered_sources() {
    let f = Fixture::new();
    let sources = vec![
        Source {
            id: "official".into(),
            label: "Catálogo oficial egdev".into(),
            kind: "official".into(),
            location: None,
        },
        Source {
            id: "other".into(),
            label: "Other official".into(),
            kind: "official".into(),
            location: None,
        },
    ];
    f.write(&serde_json::json!({"version": 2, "sources": sources}).to_string());
    let saved = f
        .store
        .patch(Patch {
            language: Some("en".into()),
            start_with_windows: Some(true),
            show_news_on_open: Some(false),
            accent: Some("#123456".into()),
            compact: Some(true),
            opacity: Some(0),
            blur: Some(40),
            first_run_complete: Some(true),
            sources: Some(sources.clone()),
            ..Default::default()
        })
        .unwrap();
    let reloaded = Store::new(f.path()).read();
    assert_eq!(reloaded.state, FileState::Ready);
    assert_eq!(reloaded.settings, saved);
    assert_eq!(saved.sources, sources);
    assert!(saved.first_run_complete);
    assert_eq!(
        (saved.language.as_str(), saved.opacity, saved.blur),
        ("en", 0, 40)
    );
    assert!(!saved.show_news_on_open);
}

#[test]
fn invalid_fields_are_tolerated_and_clamped_independently() {
    let f = Fixture::new();
    f.write(r##"{"version":1,"language":5,"showNewsOnOpen":false,"accent":"0F0","compact":true,"opacity":999,"blur":-10,"startWithWindows":"bad"}"##);
    let s = f.store.read();
    assert_eq!(s.state, FileState::Ready);
    assert_eq!(s.settings.language, "es");
    assert!(!s.settings.show_news_on_open);
    assert_eq!(s.settings.accent, "#00ff00");
    assert!(s.settings.compact);
    assert_eq!((s.settings.opacity, s.settings.blur), (100, 0));
    assert!(!s.settings.start_with_windows);
}

#[test]
fn partial_patches_preserve_unrelated_values_and_unknown_fields() {
    let f = Fixture::new();
    f.write(r##"{"version":1,"language":"en","compact":true,"futureField":{"kept":42}}"##);
    f.store
        .patch(Patch {
            opacity: Some(3),
            ..Default::default()
        })
        .unwrap();
    f.store
        .patch(Patch {
            blur: Some(12),
            ..Default::default()
        })
        .unwrap();
    let s = f.store.read().settings;
    assert_eq!(
        (s.language.as_str(), s.compact, s.opacity, s.blur),
        ("en", true, 3, 12)
    );
    assert!(f.raw().contains("futureField"));
    assert!(f.raw().contains("42"));
}

#[test]
fn unrelated_patch_preserves_future_metadata_inside_source_descriptors() {
    let f = Fixture::new();
    f.write(r#"{"version":1,"sources":[{"id":"official","label":"Catálogo oficial egdev","kind":"official","metadata":{"keep":42}}]}"#);
    f.store
        .patch(Patch {
            compact: Some(true),
            ..Default::default()
        })
        .unwrap();
    assert!(f.raw().contains("metadata"));
    assert!(f.raw().contains("42"));
    assert!(f.store.read().settings.compact);
}

#[test]
fn corrupt_file_is_protected_until_explicit_backed_up_recovery() {
    let f = Fixture::new();
    f.write("{ broken");
    assert_eq!(f.store.read().state, FileState::Corrupt);
    assert!(
        f.store
            .patch(Patch {
                compact: Some(true),
                ..Default::default()
            })
            .is_err()
    );
    assert_eq!(f.raw(), "{ broken");
    let recovered = f.store.recover().unwrap();
    assert_eq!(recovered.language, "es");
    assert_eq!(
        std::fs::read_to_string(f.dir.join("config.json.bak")).unwrap(),
        "{ broken"
    );
    assert_eq!(f.store.read().state, FileState::Ready);
}

#[test]
fn failed_backup_does_not_overwrite_corrupt_original() {
    let f = Fixture::new();
    f.write("{ broken");
    std::fs::write(f.dir.join("config.json.bak"), "existing backup").unwrap();
    assert!(f.store.recover().is_err());
    assert_eq!(f.raw(), "{ broken");
    assert_eq!(
        std::fs::read_to_string(f.dir.join("config.json.bak")).unwrap(),
        "existing backup"
    );
}

#[cfg(unix)]
#[test]
fn failed_write_keeps_the_original_file_unchanged() {
    use std::os::unix::fs::PermissionsExt;

    struct Restore(PathBuf, std::fs::Permissions);
    impl Drop for Restore {
        fn drop(&mut self) {
            std::fs::set_permissions(&self.0, self.1.clone()).unwrap();
        }
    }

    let f = Fixture::new();
    let raw = r#"{"version":1,"language":"en","compact":true}"#;
    f.write(raw);
    let permissions = std::fs::metadata(&f.dir).unwrap().permissions();
    let restore = Restore(f.dir.clone(), permissions);
    std::fs::set_permissions(&f.dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    let result = f.store.patch(Patch {
        compact: Some(false),
        ..Default::default()
    });
    drop(restore);
    assert!(result.is_err());
    assert_eq!(f.raw(), raw);
    assert!(f.store.read().settings.compact);
}

#[test]
fn future_version_stays_read_only_and_unchanged() {
    let f = Fixture::new();
    let raw = r#"{"version":999,"language":"en"}"#;
    f.write(raw);
    assert_eq!(f.store.read().state, FileState::Future);
    assert!(
        f.store
            .patch(Patch {
                language: Some("es".into()),
                ..Default::default()
            })
            .is_err()
    );
    assert!(f.store.recover().is_err());
    assert_eq!(f.raw(), raw);
}

#[test]
fn unreadable_path_is_not_treated_as_missing_or_overwritten() {
    let f = Fixture::new();
    std::fs::create_dir(f.path()).unwrap();
    assert_eq!(f.store.read().state, FileState::Unreadable);
    assert!(f.store.patch(Patch::default()).is_err());
    assert!(f.path().is_dir());
}

#[test]
fn synthetic_v0_migrates_on_save_without_losing_valid_values() {
    let f = Fixture::new();
    f.write(r#"{"version":0,"language":"en","compact":true,"unknown":12}"#);
    assert_eq!(f.store.read().settings.language, "en");
    let s = f
        .store
        .patch(Patch {
            opacity: Some(42),
            ..Default::default()
        })
        .unwrap();
    assert!(s.compact);
    assert_eq!(s.opacity, 42);
    assert!(f.raw().contains("\"version\": 4"));
    assert!(f.raw().contains("unknown"));
}

#[test]
fn v1_migrates_without_a_news_visit_and_preserves_existing_settings() {
    let f = Fixture::new();
    f.write(r##"{"version":1,"language":"en","showNewsOnOpen":false,"accent":"#123456","compact":true,"firstRunComplete":true,"unknown":42,"newsVisit":{"lastVisitAt":"2026-05-31T12:00:00Z","seenKeys":["a:old"]}}"##);
    let initial = f.store.read();
    assert_eq!(initial.state, FileState::Ready);
    let json = serde_json::to_value(&initial.settings).unwrap();
    assert!(json["newsVisit"].is_null());
    let saved = f.store.patch(Patch::default()).unwrap();
    assert_eq!(saved.language, "en");
    assert!(!saved.show_news_on_open);
    assert_eq!(saved.accent, "#123456");
    assert!(serde_json::to_value(&saved).unwrap()["newsVisit"].is_null());
    assert!(saved.compact && saved.first_run_complete);
    assert!(f.raw().contains("\"version\": 4"));
    assert!(f.raw().contains("unknown"));
}

#[test]
fn news_visit_round_trips_and_partial_settings_patches_preserve_it() {
    let f = Fixture::new();
    let patch: Patch = serde_json::from_value(serde_json::json!({"newsVisit": {
        "lastVisitAt": "2026-05-31T12:00:00Z", "seenKeys": ["a:one", "n:one:release"]
    }}))
    .unwrap();
    f.store.patch(patch).unwrap();
    f.store
        .patch(Patch {
            compact: Some(true),
            ..Default::default()
        })
        .unwrap();
    let reloaded = Store::new(f.path()).read();
    assert_eq!(reloaded.state, FileState::Ready);
    let json = serde_json::to_value(reloaded.settings).unwrap();
    assert_eq!(
        json["newsVisit"],
        serde_json::json!({
            "lastVisitAt": "2026-05-31T12:00:00Z", "seenKeys": ["a:one", "n:one:release"]
        })
    );
    assert_eq!(json["compact"], true);
}

#[test]
fn legacy_versions_migrate_to_v4_preserving_official_source_and_trusted_visit() {
    use serde_json::json;

    for version in 0..=2 {
        let f = Fixture::new();
        let visit = json!({"lastVisitAt":"2026-05-31T12:00:00Z","seenKeys":["a:one"]});
        let document = json!({
            "version": version, "language": "en", "compact": true,
            "newsVisit": visit, "unknown": {"keep": 42},
            "sources": [
                {"id":"official", "label":"Official", "kind":"official", "metadata":{"keep":1}},
                {"id":"local-1", "label":"Work", "kind":"local", "location":"C:\\work.json", "metadata":{"keep":2}}
            ]
        });
        f.write(&document.to_string());
        let initial = serde_json::to_value(f.store.read().settings).unwrap();
        assert_eq!(
            initial["newsVisit"],
            if version == 2 {
                visit.clone()
            } else {
                json!(null)
            }
        );
        let saved = f
            .store
            .patch(Patch {
                opacity: Some(42),
                ..Default::default()
            })
            .unwrap();
        let reloaded = serde_json::to_value(f.store.read().settings).unwrap();
        assert_eq!(reloaded, serde_json::to_value(saved).unwrap());
        assert_eq!(reloaded["language"], "en");
        assert_eq!(reloaded["compact"], true);
        assert_eq!(reloaded["opacity"], 42);
        assert_eq!(
            reloaded["newsVisit"],
            if version == 2 { visit } else { json!(null) }
        );
        assert_eq!(reloaded["localApps"], json!([]));
        assert!(reloaded.get("localBindings").is_none());
        let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["version"], 4);
        assert_eq!(raw["unknown"]["keep"], 42);
        assert_eq!(raw["sources"].as_array().unwrap().len(), 1);
        assert_eq!(raw["sources"][0]["metadata"]["keep"], 1);
        assert_eq!(raw["sources"][0]["id"], "official");
        assert!(raw.get("localBindings").is_none());
    }
}

#[test]
fn unrelated_patches_preserve_v3_manual_entries_but_drop_catalog_data() {
    use serde_json::json;

    let f = Fixture::new();
    let document = json!({
        "version": 3, "language": "en",
        "sources": [
            {"id":"official", "label":"Official", "kind":"official"},
            {"id":"local-1", "label":"Work", "kind":"local", "location":"C:\\work.json"},
            {"id":"local-2", "label":"Personal", "kind":"local", "location":"C:\\personal.json"}
        ],
        "localApps": [
            {"id":"manual-1", "name":"Private", "executable":"C:\\private.exe", "icon":"C:\\icon.png"},
            {"id":"manual-2", "name":"Private", "executable":"C:\\private.exe", "icon":null}
        ],
        "localBindings": [
            {"sourceId":"local-1", "appId":"same-id", "executable":"C:\\work.exe"},
            {"sourceId":"local-2", "appId":"same-id", "executable":"C:\\personal.exe"}
        ]
    });
    f.write(&document.to_string());
    assert_eq!(f.store.read().state, FileState::Ready);
    let initial = serde_json::to_value(f.store.read().settings).unwrap();
    assert_eq!(initial["localApps"], document["localApps"]);
    assert_eq!(initial["sources"].as_array().unwrap().len(), 1);
    assert!(initial.get("localBindings").is_none());
    f.store
        .patch(Patch {
            compact: Some(true),
            ..Default::default()
        })
        .unwrap();
    let reloaded = serde_json::to_value(f.store.read().settings).unwrap();
    assert_eq!(reloaded["localApps"], document["localApps"]);
    assert!(reloaded.get("localBindings").is_none());
    assert_eq!(reloaded["sources"].as_array().unwrap().len(), 1);
    assert_eq!(reloaded["compact"], true);
    let persisted: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert!(persisted.get("localBindings").is_none());
}

#[test]
fn unrelated_patch_preserves_local_record_metadata_and_rejected_entries() {
    use serde_json::json;

    let f = Fixture::new();
    let document = json!({"version":3,
        "localApps":[
            {"id":"manual-1", "name":"Private", "executable":"C:\\private.exe", "metadata":{"keep":1}},
            {"id":"invalid", "name":"", "executable":"C:\\bad.exe", "metadata":{"keep":2}}
        ],
        "localBindings":[
            {"sourceId":"local-1", "appId":"app", "executable":"C:\\app.exe", "metadata":{"keep":3}},
            {"sourceId":"local-1", "appId":"", "executable":"C:\\bad.exe", "metadata":{"keep":4}}
        ]
    });
    f.write(&document.to_string());
    let initial = serde_json::to_value(f.store.read().settings).unwrap();
    assert_eq!(initial["localApps"].as_array().unwrap().len(), 1);
    assert!(initial.get("localBindings").is_none());
    f.store
        .patch(Patch {
            compact: Some(true),
            ..Default::default()
        })
        .unwrap();
    let persisted: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert_eq!(persisted["localApps"], document["localApps"]);
    assert!(persisted.get("localBindings").is_none());
}

#[test]
fn local_protocol_id_survives_a_settings_round_trip_without_changing_legacy_rows() {
    use serde_json::json;

    let f = Fixture::new();
    let old = json!({"id":"manual-1", "name":"Old", "executable":"C:\\old.exe", "icon":null});
    let linked = json!({
        "id":"manual-2", "name":"Linked", "executable":"C:\\linked.exe", "icon":null,
        "protocolId":"linked-app"
    });
    let local = json!([old, linked]);
    f.write(&json!({"version":3, "localApps":local}).to_string());
    let before = f.raw();
    let initial = f.store.read();
    assert_eq!(initial.state, FileState::Ready);
    assert_eq!(
        serde_json::to_value(initial.settings).unwrap()["localApps"],
        local
    );
    assert_eq!(f.raw(), before);

    let patched = f
        .store
        .patch(Patch {
            compact: Some(true),
            ..Patch::default()
        })
        .unwrap();
    assert!(patched.compact);
    assert_eq!(serde_json::to_value(patched).unwrap()["localApps"], local);
    let reloaded = f.store.read().settings;
    assert!(reloaded.compact);
    assert_eq!(serde_json::to_value(reloaded).unwrap()["localApps"], local);
}

#[test]
fn malformed_optional_protocol_ids_do_not_drop_legacy_launch_records() {
    use serde_json::json;

    let f = Fixture::new();
    for invalid_id in [
        json!(""),
        json!("Wrong_id"),
        json!("a".repeat(129)),
        json!(true),
    ] {
        let row = json!({"id":"manual-1", "name":"Old", "executable":"C:\\old.exe", "icon":null});
        let mut malformed = row.clone();
        malformed["protocolId"] = invalid_id;
        f.write(&json!({"version":4, "localApps":[malformed]}).to_string());
        let before = f.raw();
        assert_eq!(
            serde_json::to_value(f.store.read().settings).unwrap()["localApps"],
            json!([row])
        );
        assert_eq!(f.raw(), before);
    }
}

#[test]
fn generic_settings_patch_rejects_local_executable_associations() {
    use serde_json::json;

    for patch in [
        json!({"localApps":[{"id":"injected", "name":"Injected", "executable":"C:\\injected.exe"}]}),
        json!({"localBindings":[{"sourceId":"local", "appId":"app", "executable":"C:\\injected.exe"}]}),
    ] {
        assert!(serde_json::from_value::<Patch>(patch).is_err());
    }
}

#[test]
fn legacy_unknown_local_fields_never_become_authorized_records() {
    use serde_json::json;

    for version in 0..=2 {
        let f = Fixture::new();
        f.write(&json!({"version": version, "language": "en", "unknown": 42,
            "localApps": [{"id":"injected", "name":"Injected", "executable":"C:\\injected.exe"}],
            "localBindings": [{"sourceId":"local", "appId":"app", "executable":"C:\\injected.exe"}]
        }).to_string());
        assert!(f.store.read().settings.local_apps.is_empty());
        let saved = f.store.patch(Patch::default()).unwrap();
        assert!(saved.local_apps.is_empty());
        let reloaded = f.store.read().settings;
        assert!(reloaded.local_apps.is_empty());
        let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["version"], 4);
        assert_eq!(raw["unknown"], 42);
        assert!(raw.get("localBindings").is_none());
    }
}

#[test]
fn generic_patches_reject_local_sources_and_new_or_changed_locations_without_writing() {
    let f = Fixture::new();
    f.write(r#"{"version":3,"language":"en","compact":false,"sources":[{"id":"official","label":"Official","kind":"official","metadata":{"keep":1}},{"id":"local","label":"Work","kind":"local","location":"C:\\work.json","metadata":{"keep":2}}]}"#);
    let original = f.raw();
    let official = Source {
        id: "official".into(),
        label: "Official".into(),
        kind: "official".into(),
        location: None,
    };
    let local = Source {
        id: "local".into(),
        label: "Work".into(),
        kind: "local".into(),
        location: Some("C:\\work.json".into()),
    };
    let mut added_local = local.clone();
    added_local.id = "injected".into();
    let mut disguised_official = official.clone();
    disguised_official.kind = "local".into();
    let mut changed_official = official.clone();
    changed_official.location = Some("C:\\injected.json".into());
    let mut disguised_local = local.clone();
    disguised_local.kind = "official".into();
    for rejected in [
        vec![official.clone(), local],
        vec![official.clone(), added_local],
        vec![disguised_official],
        vec![changed_official],
        vec![official.clone(), disguised_local],
    ] {
        let result = f.store.patch(Patch {
            compact: Some(true),
            sources: Some(rejected),
            ..Default::default()
        });
        assert_eq!(result.unwrap_err(), "nexo.config.sourceSelectionRequired");
        assert_eq!(f.raw(), original);
        assert!(!f.store.read().settings.compact);
    }
    let saved = f
        .store
        .patch(Patch {
            compact: Some(true),
            sources: Some(vec![official.clone()]),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(saved.sources, vec![official]);
    assert!(saved.compact);
    let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert_eq!(raw["sources"].as_array().unwrap().len(), 1);
    assert_eq!(raw["sources"][0]["metadata"]["keep"], 1);
}

#[test]
fn malformed_news_visit_is_tolerated_without_resetting_other_fields() {
    let f = Fixture::new();
    f.write(r#"{"version":2,"language":"en","newsVisit":{"lastVisitAt":5,"seenKeys":["a:one"]}}"#);
    let snapshot = f.store.read();
    assert_eq!(snapshot.state, FileState::Ready);
    let json = serde_json::to_value(snapshot.settings).unwrap();
    assert_eq!(json["language"], "en");
    assert!(json["newsVisit"].is_null());
}

#[test]
fn v3_migration_removes_only_local_sources_and_bindings_on_save() {
    use serde_json::{Value, json};

    for (with_sources, bindings) in [
        (
            true,
            Some(json!([{"sourceId":"work","appId":"app","executable":"C:\\Apps\\app.exe"}])),
        ),
        (true, Some(json!({"malformed": true}))),
        (true, None),
        (
            false,
            Some(json!([{"sourceId":"work","appId":"app","executable":"C:\\Apps\\app.exe"}])),
        ),
        (false, Some(json!(null))),
        (false, None),
    ] {
        let f = Fixture::new();
        let official =
            json!({"id":"official","label":"Official","kind":"official","metadata":{"keep":1}});
        let mut document = json!({
            "version":3, "language":"en", "startWithWindows":true,
            "showNewsOnOpen":false, "accent":"#123456", "compact":true,
            "opacity":72, "blur":12, "firstRunComplete":true,
            "sources":[official.clone()],
            "newsVisit":{"lastVisitAt":"2026-05-31T12:00:00Z","seenKeys":["a:one"]},
            "localApps":[
                {"id":"manual-1","name":"Editor","executable":"C:\\Apps\\editor.exe","icon":null,"metadata":{"keep":2}},
                {"id":"invalid","name":"","executable":"C:\\Apps\\bad.exe","metadata":{"keep":3}}
            ],
            "unknown":{"keep":[1,2,3]}
        });
        if with_sources {
            let sources = document["sources"].as_array_mut().unwrap();
            sources.push(
                json!({"id":"work","label":"Work","kind":"local","location":"C:\\work.json"}),
            );
            // Malformed legacy descriptors must not prevent other settings loading.
            sources.push(json!({"kind":"local","location":{"unexpected":true}}));
        }
        if let Some(bindings) = bindings {
            document["localBindings"] = bindings;
        }
        let original = serde_json::to_string_pretty(&document).unwrap();
        f.write(&original);
        let snapshot = f.store.read();
        assert_eq!(snapshot.state, FileState::Ready);
        assert_eq!(snapshot.settings.sources.len(), 1);
        assert_eq!(snapshot.settings.sources[0].kind, "official");
        assert_eq!(snapshot.settings.local_apps.len(), 1);
        assert_eq!(
            serde_json::to_value(&snapshot.settings).unwrap(),
            json!({
                "language":"en", "startWithWindows":true, "showNewsOnOpen":false,
                "hideLocalApps":false, "accent":"#123456", "compact":true, "opacity":72, "blur":12,
                "quickActionsShortcut":"", "quickActionsMode":"press", "firstRunComplete":true,
                "quickActionsScale":100, "quickActionsApps":[],
                "sources":[{"id":"official","label":"Official","kind":"official"}],
                "newsVisit":{"lastVisitAt":"2026-05-31T12:00:00Z","seenKeys":["a:one"]},
                "localApps":[{"id":"manual-1","name":"Editor","executable":"C:\\Apps\\editor.exe","icon":null}]
            })
        );
        assert_eq!(f.raw(), original, "reading remains non-mutating");

        f.store.patch(Patch::default()).unwrap();
        let mut expected = document;
        expected["version"] = json!(4);
        expected["hideLocalApps"] = json!(false);
        expected["quickActionsShortcut"] = json!("");
        expected["quickActionsMode"] = json!("press");
        expected["quickActionsScale"] = json!(100);
        expected["quickActionsApps"] = json!([]);
        expected["sources"] = json!([official]);
        expected.as_object_mut().unwrap().remove("localBindings");
        assert_eq!(f.raw(), serde_json::to_string_pretty(&expected).unwrap());
        let saved: Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(saved, expected);
        assert_eq!(f.store.read().state, FileState::Ready);
    }
}

#[test]
fn v4_discards_leftover_legacy_data_without_mutating_on_read() {
    use serde_json::json;

    let f = Fixture::new();
    let original = json!({"version":4,"language":"en","unknown":42,
        "sources":[
            {"id":"official","label":"Legacy local","kind":"local","location":42},
            {"id":"official","label":"Official","kind":"official","metadata":{"keep":1}}
        ],
        "localBindings":"malformed",
        "localApps":[{"id":"manual","name":"App","executable":"C:\\App.exe"}]
    })
    .to_string();
    f.write(&original);
    let snapshot = f.store.read();
    assert_eq!(snapshot.state, FileState::Ready);
    assert_eq!(snapshot.settings.sources.len(), 1);
    assert_eq!(snapshot.settings.sources[0].label, "Official");
    assert_eq!(snapshot.settings.local_apps.len(), 1);
    assert_eq!(f.raw(), original);
    f.store.patch(Patch::default()).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert_eq!(raw["version"], 4);
    assert_eq!(raw["sources"].as_array().unwrap().len(), 1);
    assert_eq!(raw["sources"][0]["metadata"]["keep"], 1);
    assert!(raw.get("localBindings").is_none());
    assert_eq!(raw["unknown"], 42);
}

#[test]
fn migration_leaves_malformed_and_future_documents_unchanged() {
    for (original, state, error) in [
        ("{ broken", FileState::Corrupt, "nexo.config.save.corrupt"),
        ("[]", FileState::Corrupt, "nexo.config.save.corrupt"),
        (
            r#"{"version":"3","localBindings":[]}"#,
            FileState::Corrupt,
            "nexo.config.save.corrupt",
        ),
        (
            r#"{"version":5,"localBindings":[]}"#,
            FileState::Future,
            "nexo.config.save.future",
        ),
    ] {
        let f = Fixture::new();
        f.write(original);
        assert_eq!(f.store.read().state, state);
        assert_eq!(f.store.patch(Patch::default()).unwrap_err(), error);
        assert_eq!(f.raw(), original);
    }
}

#[test]
fn vp_generic_patch_cannot_set_locations_and_keeps_v2_bytes() {
    use serde_json::json;
    let f = Fixture::new();
    f.write(r#"{"version":2,"newsVisit":{"lastVisitAt":"2026-01-01T00:00:00Z","seenKeys":["a"]}}"#);
    let before = f.raw();
    for p in [
        json!({"sources":[{"id":"official","label":"O","kind":"official","location":"https://evil.example"}]}),
        json!({"sources":[{"id":"official","label":"O","kind":"official"},{"id":"n","label":"N","kind":"local","location":"C:\\x.json"}]}),
    ] {
        assert_eq!(
            f.store.patch(serde_json::from_value(p).unwrap()),
            Err("nexo.config.sourceSelectionRequired".into())
        );
        assert_eq!(f.raw(), before);
    }
    assert!(serde_json::from_value::<Patch>(json!({"localApps":[]})).is_err());
    let saved = f.store.patch(Patch::default()).unwrap();
    assert_eq!(saved.news_visit.unwrap().seen_keys, vec!["a".to_string()]);
}

// ---- privateSources (docs/private-sources.md section 5) ---------------------------------------

/// What a newer Nexo, or this one, might have stored: valid entries, an entry this version
/// ignores, one with fields it does not know, and one that is not even an object.
fn private_sources_document() -> serde_json::Value {
    serde_json::json!({
        "version": 4,
        "language": "en",
        "unknown": 42,
        "sources": [{"id": "official", "label": "Official", "kind": "official", "metadata": {"keep": 1}}],
        "localApps": [{"id": "manual-1", "name": "App", "executable": "C:\\App.exe", "note": "kept"}],
        "privateSources": [
            {"id": "private-1", "label": "Mine", "location": {"type": "url", "value": "https://example.com/catalog.json"},
             "publicKey": "key", "keyId": "A49EF4746FA6E6D7", "addedAt": "2026-12-01T09:30:00Z", "futureField": {"a": [1, 2]}},
            {"id": "private-2", "label": "Newer kind", "location": {"type": "s3", "value": "bucket"}},
            "not even an object",
            7
        ]
    })
}

#[test]
fn private_sources_is_not_a_setting_and_a_settings_patch_cannot_carry_it() {
    use serde_json::json;
    for field in [
        json!({"privateSources": []}),
        json!({"privateSources": [{"id": "private-1"}]}),
        json!({"private_sources": []}),
    ] {
        assert!(
            serde_json::from_value::<Patch>(field.clone()).is_err(),
            "{field}"
        );
    }
    let f = Fixture::new();
    f.write(&private_sources_document().to_string());
    let settings = serde_json::to_value(f.store.read().settings).unwrap();
    assert!(settings.get("privateSources").is_none());
    assert!(settings.get("private_sources").is_none());
}

#[test]
fn settings_patches_preserve_the_raw_private_sources_array_byte_for_byte() {
    use serde_json::json;
    let original = private_sources_document();
    let patches = [
        json!({}),
        json!({"language": "es"}),
        json!({"compact": true, "opacity": 50, "blur": 10}),
        json!({"hideLocalApps": true, "quickActionsMode": "hold", "quickActionsScale": 125}),
        json!({"firstRunComplete": true}),
        json!({"sources": [{"id": "official", "label": "Renamed", "kind": "official"}]}),
        json!({"newsVisit": {"lastVisitAt": "2026-12-01T00:00:00Z", "seenKeys": ["a"]}}),
        json!({"quickActionsApps": [{"id": "app", "enabled": true, "disabledActions": []}]}),
    ];
    for patch in patches {
        let f = Fixture::new();
        f.write(&original.to_string());
        f.store
            .patch(serde_json::from_value(patch.clone()).unwrap())
            .unwrap();
        let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
        assert_eq!(raw["privateSources"], original["privateSources"], "{patch}");
        assert_eq!(raw["version"], 4, "config stays at version 4: {patch}");
        assert_eq!(raw["unknown"], 42, "{patch}");
    }
}

#[test]
fn a_rejected_sources_patch_leaves_the_private_sources_untouched() {
    use serde_json::json;
    let f = Fixture::new();
    f.write(&private_sources_document().to_string());
    let before = f.raw();
    // `sources` only ever holds the official entry; the private ones are not reachable through it.
    let patch = json!({"sources": [
        {"id": "private-1", "label": "Mine", "kind": "private", "location": "https://evil.example/catalog.json"}
    ]});
    let saved = f.store.patch(serde_json::from_value(patch).unwrap());
    assert_eq!(saved, Err("nexo.config.sourceSelectionRequired".into()));
    assert_eq!(f.raw(), before);
}

#[test]
fn private_sources_raw_reads_the_array_as_stored_and_never_writes() {
    use serde_json::json;
    let f = Fixture::new();
    assert_eq!(f.store.private_sources_raw(), Ok(vec![]));
    assert!(!f.path().exists());
    for (document, expected) in [
        (json!({"version": 4}), json!([])),
        (json!({"version": 4, "privateSources": []}), json!([])),
        (json!({"version": 4, "privateSources": "oops"}), json!([])),
        (json!({"version": 4, "privateSources": {"a": 1}}), json!([])),
        (
            private_sources_document(),
            private_sources_document()["privateSources"].clone(),
        ),
    ] {
        f.write(&document.to_string());
        let before = f.raw();
        assert_eq!(
            serde_json::Value::Array(f.store.private_sources_raw().unwrap()),
            expected,
            "{document}"
        );
        assert_eq!(f.raw(), before);
    }
    for (text, code) in [
        ("{ broken", "nexo.config.save.corrupt"),
        (
            r#"{"version":5,"privateSources":[]}"#,
            "nexo.config.save.future",
        ),
    ] {
        f.write(text);
        assert_eq!(f.store.private_sources_raw(), Err(code.into()));
        assert_eq!(f.raw(), text);
    }
}

#[test]
fn mutating_private_sources_changes_only_that_array_and_keeps_config_at_version_4() {
    use serde_json::json;
    let original = private_sources_document();
    let f = Fixture::new();
    f.write(&original.to_string());
    let added = json!({"id": "private-3", "label": "Third"});
    let count = f
        .store
        .mutate_private_sources(|entries| {
            entries.push(added.clone());
            Ok(entries.len())
        })
        .unwrap();
    assert_eq!(count, 5);
    // As for every save, known settings are filled in; what matters is that the array grew by
    // exactly the new entry and that nothing else the file held was touched.
    let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    let mut expected = original["privateSources"].clone();
    expected.as_array_mut().unwrap().push(added);
    assert_eq!(raw["privateSources"], expected);
    for key in ["unknown", "localApps", "sources", "language"] {
        assert_eq!(raw[key], original[key], "{key}");
    }
    assert_eq!(raw["version"], 4);

    // Removing keeps every other entry, including the ones this version ignores.
    f.store
        .mutate_private_sources(|entries| {
            entries.retain(|entry| entry.get("id").and_then(|id| id.as_str()) != Some("private-1"));
            Ok(())
        })
        .unwrap();
    let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert_eq!(raw["privateSources"].as_array().unwrap().len(), 4);
    assert_eq!(raw["privateSources"][0]["id"], "private-2");
    assert_eq!(raw["localApps"], original["localApps"]);
    assert_eq!(raw["sources"], original["sources"]);
    assert_eq!(raw["version"], 4);
}

#[test]
fn mutating_creates_the_array_and_a_failed_change_writes_nothing() {
    use serde_json::json;
    let f = Fixture::new();
    f.store
        .mutate_private_sources(|entries| {
            entries.push(json!({"id": "private-1"}));
            Ok(())
        })
        .unwrap();
    let raw: serde_json::Value = serde_json::from_str(&f.raw()).unwrap();
    assert_eq!(raw["privateSources"], json!([{"id": "private-1"}]));
    assert_eq!(raw["version"], 4);

    let before = f.raw();
    assert_eq!(
        f.store.mutate_private_sources::<()>(|entries| {
            entries.clear();
            Err("nexo.privateSource.refused".into())
        }),
        Err("nexo.privateSource.refused".into())
    );
    assert_eq!(f.raw(), before);

    // An array this version does not understand is never overwritten.
    f.write(r#"{"version":4,"privateSources":"oops"}"#);
    let before = f.raw();
    assert_eq!(
        f.store.mutate_private_sources(|_| Ok(())),
        Err("nexo.privateSource.refused".into())
    );
    assert_eq!(f.raw(), before);

    for (text, code) in [
        ("{ broken", "nexo.config.save.corrupt"),
        (r#"{"version":5}"#, "nexo.config.save.future"),
    ] {
        f.write(text);
        assert_eq!(f.store.mutate_private_sources(|_| Ok(())), Err(code.into()));
        assert_eq!(f.raw(), text);
    }
}
