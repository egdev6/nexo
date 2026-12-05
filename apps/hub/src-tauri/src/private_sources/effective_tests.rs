use super::*;
use crate::private_sources::entry::Location;
use crate::private_sources::test_support::{Doc, Scratch, doc_1, doc_2, key_a, key_b};
use crate::private_sources::verify;
use nexo_catalog::WindowsDetection;
use serde_json::json;

const AT: &str = "2026-12-05T10:00:00Z";
const PLATFORM: &str = "windows-x86_64";
/// An official v5 document: `example-app` and `windows-only`.
const OFFICIAL_V5: &str = include_str!("../../../../../crates/nexo-catalog/fixtures/v5.json");

fn official() -> Catalog {
    nexo_catalog::parse_catalog_document(OFFICIAL_V5)
        .unwrap()
        .project(PLATFORM)
}

fn source(number: u32, label: &str) -> PrivateSource {
    PrivateSource {
        id: format!("private-{number}"),
        label: label.into(),
        location: Location::url(&format!(
            "https://private.example.com/{number}/catalog.json"
        ))
        .unwrap(),
        key: key_a(),
        added_at: AT.into(),
    }
}

fn cache() -> (Scratch, Cache) {
    let scratch = Scratch::new();
    let cache = Cache::new(scratch.0.join("private-sources"));
    (scratch, cache)
}

/// Cache a document signed by key A as the verified copy of a source.
fn write(cache: &Cache, id: &str, doc: &Doc) {
    let verified = verify::verify(
        &key_a(),
        doc.catalog.clone(),
        Some(&doc.signature),
        i64::MAX / 2,
    )
    .unwrap();
    cache.write(id, &verified, AT).unwrap();
}

fn candidate<'a>(id: &'a str, label: &'a str, apps: &[&'a str]) -> Candidate<'a> {
    Candidate {
        id,
        label,
        apps: apps.to_vec(),
    }
}

fn studio() -> Provider {
    Provider::Source {
        id: "private-1".into(),
        label: "Studio".into(),
    }
}

fn tests() -> Provider {
    Provider::Source {
        id: "private-2".into(),
        label: "Tests".into(),
    }
}

fn ids(layer: &Layer) -> Vec<&str> {
    layer
        .apps
        .iter()
        .map(|resolved| resolved.app.id.as_str())
        .collect()
}

fn served_ids(layer: &Layer) -> Vec<&str> {
    layer.served().map(|app| app.id.as_str()).collect()
}

fn listed(effective: &Effective) -> Vec<(&str, &Provider)> {
    effective
        .apps
        .iter()
        .map(|entry| (entry.id.as_str(), &entry.provider))
        .collect()
}

// ---- the precedence rule -----------------------------------------------------------------------

#[test]
fn the_official_catalog_wins_then_the_earliest_source_and_a_duplicate_is_ignored_whole() {
    let official = vec!["cadencia".to_owned(), "quorb".to_owned()];
    let sources = [
        candidate("private-1", "Studio", &["cadencia", "criterio"]),
        candidate("private-2", "Tests", &["criterio", "banco", "quorb"]),
        candidate("private-3", "Third", &["banco", "criterio", "own"]),
    ];
    assert_eq!(
        resolve(&official, &sources),
        vec![
            vec![Some(Provider::Official), None],
            vec![Some(studio()), None, Some(Provider::Official)],
            vec![Some(tests()), Some(studio()), None],
        ]
    );
}

#[test]
fn an_id_is_compared_exactly_and_nothing_resolves_to_nothing() {
    let official = vec!["cadencia".to_owned()];
    let sources = [candidate(
        "private-1",
        "Studio",
        &[
            "cadencia-2",
            "cadenci",
            "Cadencia",
            " cadencia",
            "cadencia ",
        ],
    )];
    assert_eq!(
        resolve(&official, &sources),
        vec![vec![None, None, None, None, None]]
    );
    assert_eq!(resolve(&[], &[]), Vec::<Vec<Option<Provider>>>::new());
    assert_eq!(
        resolve(&official, &[candidate("private-1", "Studio", &[])]),
        vec![Vec::<Option<Provider>>::new()]
    );
}

#[test]
fn the_rule_follows_the_data_and_is_never_stored() {
    let sources = [candidate("private-1", "Studio", &["cadencia", "criterio"])];
    // The official catalog does not list it yet: the private app serves.
    assert_eq!(resolve(&[], &sources), vec![vec![None, None]]);
    // The official catalog adds the id: the private entry starts losing...
    let official = vec!["cadencia".to_owned()];
    assert_eq!(
        resolve(&official, &sources),
        vec![vec![Some(Provider::Official), None]]
    );
    // ...and it returns when the official catalog drops it.
    assert_eq!(resolve(&[], &sources), vec![vec![None, None]]);
}

#[test]
fn a_provider_serializes_as_the_ui_reads_it() {
    assert_eq!(
        serde_json::to_value(Provider::Official).unwrap(),
        json!({"kind": "official"})
    );
    assert_eq!(
        serde_json::to_value(studio()).unwrap(),
        json!({"kind": "source", "id": "private-1", "label": "Studio"})
    );
}

#[test]
fn a_source_placed_after_the_others_loses_to_them_and_to_the_official_catalog() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let before = read(&cache, PLATFORM, &[], vec![source(1, "Studio")]);
    let official = vec!["third-app".to_owned()];
    assert_eq!(
        owners_after(&official, &before, &["example-app", "third-app", "new-app"]),
        vec![Some(studio()), Some(Provider::Official), None]
    );
    // Placed first it loses only to the official catalog.
    assert_eq!(
        owners_after(&official, &[], &["example-app", "third-app"]),
        vec![None, Some(Provider::Official)]
    );
    assert_eq!(owners_after(&[], &[], &[]), Vec::<Option<Provider>>::new());
}

// ---- layers: the rule over the verified copies -------------------------------------------------

#[test]
fn layers_apply_the_rule_over_the_verified_copies_in_the_order_added() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    write(&cache, "private-2", &doc_2());
    let official = vec!["example-app".to_owned()];
    let layers = read(
        &cache,
        PLATFORM,
        &official,
        vec![source(1, "Studio"), source(2, "Tests")],
    );
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0].source.id, "private-1");
    assert_eq!(layers[1].source.id, "private-2");
    // Every app of the copy is listed, in the document's order, with the verdict beside it.
    assert_eq!(ids(&layers[0]), ["example-app", "second-app"]);
    assert_eq!(
        layers[0]
            .apps
            .iter()
            .map(|resolved| resolved.ignored.clone())
            .collect::<Vec<_>>(),
        [Some(Provider::Official), None]
    );
    assert_eq!(ids(&layers[1]), ["example-app", "second-app", "third-app"]);
    assert_eq!(
        layers[1]
            .apps
            .iter()
            .map(|resolved| resolved.ignored.clone())
            .collect::<Vec<_>>(),
        [Some(Provider::Official), Some(studio()), None]
    );
    // An ignored app is not served at all.
    assert_eq!(served_ids(&layers[0]), ["second-app"]);
    assert_eq!(served_ids(&layers[1]), ["third-app"]);
    // The verified copy that serves comes with the layer.
    assert_eq!(layers[0].copy.as_ref().unwrap().verified_at, AT);
    assert_eq!(
        layers[1]
            .copy
            .as_ref()
            .unwrap()
            .verified
            .document
            .generated_at,
        "2026-12-02T10:00:00Z"
    );
}

#[test]
fn a_source_without_a_verified_copy_serves_nothing_and_claims_no_id() {
    let (_scratch, cache) = cache();
    // private-1 was never loaded; private-2's copy was signed by another key than the one pinned.
    write(&cache, "private-2", &doc_1());
    write(&cache, "private-3", &doc_1());
    let mut pinned_to_b = source(2, "Rotated");
    pinned_to_b.key = key_b();
    let layers = read(
        &cache,
        PLATFORM,
        &[],
        vec![source(1, "Never loaded"), pinned_to_b, source(3, "Loaded")],
    );
    for lost in &layers[..2] {
        assert!(lost.copy.is_none());
        assert!(lost.apps.is_empty());
        assert_eq!(served_ids(lost), Vec::<&str>::new());
    }
    // Neither claimed anything, so the third source serves both of its apps.
    assert_eq!(served_ids(&layers[2]), ["example-app", "second-app"]);
}

#[test]
fn only_the_apps_with_an_entry_for_this_platform_are_listed() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let layers = read(&cache, "darwin-aarch64", &[], vec![source(1, "Studio")]);
    assert!(layers[0].copy.is_some());
    assert!(layers[0].apps.is_empty());
}

// ---- the effective list ------------------------------------------------------------------------

#[test]
fn the_effective_list_has_the_official_apps_first_then_what_each_source_serves_once_each() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    write(&cache, "private-2", &doc_2());
    let effective = Effective::build(
        Ok(official()),
        &cache,
        PLATFORM,
        vec![source(1, "Studio"), source(2, "Tests")],
    );
    assert_eq!(
        listed(&effective),
        [
            ("example-app", &Provider::Official),
            ("windows-only", &Provider::Official),
            ("second-app", &studio()),
            ("third-app", &tests()),
        ]
    );
    // Each id occurs once, so the commands keep their bare-id signatures.
    let mut seen: Vec<&str> = effective.apps.iter().map(|e| e.id.as_str()).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), effective.apps.len());
}

#[test]
fn an_entry_carries_what_the_read_only_paths_use_and_no_install_fields() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    let effective = Effective::build(Ok(official()), &cache, PLATFORM, vec![source(1, "Studio")]);
    let official_app = &effective.apps[0];
    assert_eq!(official_app.name, "Example App");
    assert_eq!(
        official_app.detection,
        Some(Detection {
            windows: WindowsDetection {
                display_name: "Example App".into(),
                publisher: "Example".into(),
                executable_relative_path: "example.exe".into()
            }
        })
    );
    assert_eq!(
        official_app.icon_url.as_deref(),
        Some("https://example.com/icon.png")
    );
    assert_eq!(official_app.actions.as_ref().unwrap().len(), 2);
    let second = effective
        .apps
        .iter()
        .find(|entry| entry.id == "second-app")
        .unwrap();
    assert_eq!(second.name, "Second App");
    assert_eq!(second.provider, studio());
    assert_eq!(
        second.detection,
        Some(Detection {
            windows: WindowsDetection {
                display_name: "Second App".into(),
                publisher: "Example Publisher".into(),
                executable_relative_path: "second-app.exe".into()
            }
        })
    );
    assert_eq!(
        second.icon_url.as_deref(),
        Some("https://images.example.com/second-app/icon.jpg")
    );
    assert_eq!(second.actions, None);
}

#[test]
fn a_missing_or_unreadable_official_cache_counts_as_an_empty_official_catalog() {
    let (_scratch, cache) = cache();
    write(&cache, "private-1", &doc_1());
    write(&cache, "private-2", &doc_2());
    for reason in ["nexo.appNoCatalog", "Access is denied. (os error 5)"] {
        let effective = Effective::build(
            Err(reason.into()),
            &cache,
            PLATFORM,
            vec![source(1, "Studio"), source(2, "Tests")],
        );
        // The private apps do not vanish, and nothing is ignored for an id nobody else lists.
        assert_eq!(
            listed(&effective),
            [
                ("example-app", &studio()),
                ("second-app", &studio()),
                ("third-app", &tests()),
            ],
            "{reason}"
        );
    }
    // With no private app either, there is simply nothing, not an error.
    assert_eq!(
        Effective::build(Err("nexo.appNoCatalog".into()), &cache, PLATFORM, vec![]),
        Effective::default()
    );
}

// ---- where the inputs come from ----------------------------------------------------------------

#[test]
fn stored_reads_the_valid_sources_in_order_and_an_unreadable_configuration_counts_as_none() {
    let scratch = Scratch::new();
    let path = scratch.0.join("config.json");
    let store = Store::new(path.clone());
    // No file yet.
    assert!(stored(&store).is_empty());
    let first = source(1, "Studio");
    let second = source(2, "Tests");
    let document = json!({
        "version": 4,
        "privateSources": [second.to_value(), {"id": "private-9", "label": "broken"}, first.to_value()]
    });
    std::fs::write(&path, document.to_string()).unwrap();
    let found = stored(&store);
    assert_eq!(
        found.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["private-2", "private-1"]
    );
    // A corrupt configuration is not an error here: no sources, and the official catalog is
    // untouched.
    std::fs::write(&path, "{").unwrap();
    assert!(stored(&store).is_empty());
}

#[test]
fn official_ids_are_those_the_cache_serves_on_this_platform_and_none_when_it_is_unusable() {
    let scratch = Scratch::new();
    let directory = scratch.0.clone();
    // Missing.
    assert!(official_ids(&directory, PLATFORM).is_empty());
    std::fs::write(directory.join("catalog-v4.json"), OFFICIAL_V5).unwrap();
    assert_eq!(
        official_ids(&directory, PLATFORM),
        ["example-app", "windows-only"]
    );
    // An app without an entry for the platform is not provided there.
    assert_eq!(official_ids(&directory, "darwin-aarch64"), ["example-app"]);
    assert!(official_ids(&directory, "").is_empty());
    // Corrupt, or not a valid catalog.
    for text in ["{", "{\"schemaVersion\":3,\"apps\":[]}", ""] {
        std::fs::write(directory.join("catalog-v4.json"), text).unwrap();
        assert!(official_ids(&directory, PLATFORM).is_empty(), "{text:?}");
    }
}

// ---- install and update stay official-only -----------------------------------------------------

/// The text of a source file with line endings normalized: a checkout on Windows may convert
/// them, and a structural test must not depend on that.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[test]
fn the_install_and_update_path_never_reads_private_sources_or_the_effective_catalog() {
    for (name, text) in [
        ("install_feed.rs", include_str!("../install_feed.rs")),
        ("install_service.rs", include_str!("../install_service.rs")),
        (
            "install_download.rs",
            include_str!("../install_download.rs"),
        ),
        (
            "install_workspace.rs",
            include_str!("../install_workspace.rs"),
        ),
        (
            "install_launcher.rs",
            include_str!("../install_launcher.rs"),
        ),
        (
            "install_approval.rs",
            include_str!("../install_approval.rs"),
        ),
        (
            "install_signature.rs",
            include_str!("../install_signature.rs"),
        ),
        ("update_close.rs", include_str!("../update_close.rs")),
    ] {
        let text = normalized(text);
        for forbidden in [
            "private_sources",
            "Effective",
            "effective_catalog",
            "private_catalog_apps",
        ] {
            assert!(
                !text.contains(forbidden),
                "{name} reaches for `{forbidden}`: install and update stay official-only"
            );
        }
    }
    // The installer's catalog comes only from the two official feeds.
    let feed = normalized(include_str!("../install_feed.rs"));
    assert!(feed.contains("pub struct FreshCatalog"));
}
