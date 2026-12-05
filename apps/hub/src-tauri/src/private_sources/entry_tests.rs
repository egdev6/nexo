use super::*;
use serde_json::{Value, json};

const KEY_A: &str = include_str!("../../tests/fixtures/private-source/key-a.pub");
const KEY_B: &str = include_str!("../../tests/fixtures/private-source/key-b.pub");

fn key() -> PinnedKey {
    PinnedKey::parse(KEY_A).unwrap()
}

/// The same key as the two-line minisign file: a valid key, but not the stored canonical form.
fn raw_key_file() -> String {
    use base64::{Engine, engine::general_purpose::STANDARD};
    String::from_utf8(STANDARD.decode(KEY_A.trim()).unwrap()).unwrap()
}

fn entry(id: &str, url: &str) -> Value {
    json!({
        "id": id,
        "label": "Mine",
        "location": {"type": "url", "value": url},
        "publicKey": key().canonical(),
        "keyId": key().id().to_string(),
        "addedAt": "2026-12-01T09:30:00Z"
    })
}

// ---- labels ------------------------------------------------------------------------------------

#[test]
fn a_label_is_trimmed_text_of_one_to_sixty_characters_without_controls() {
    assert_eq!(valid_label("Mine").as_deref(), Some("Mine"));
    assert_eq!(valid_label("  Mine \t").as_deref(), Some("Mine"));
    assert_eq!(valid_label("Two  words").as_deref(), Some("Two  words"));
    assert_eq!(valid_label("á").as_deref(), Some("á"));
    let sixty = "🧪".repeat(60);
    assert_eq!(valid_label(&sixty).as_deref(), Some(sixty.as_str()));
    assert_eq!(valid_label(&"a".repeat(61)), None);
    assert_eq!(valid_label(&"🧪".repeat(61)), None);
    // Trimming happens before counting.
    assert_eq!(
        valid_label(&format!(" {} ", "a".repeat(60))).map(|l| l.len()),
        Some(60)
    );
    for bad in [
        "",
        " ",
        "\t\n",
        "a\nb",
        "a\tb",
        "a\u{0}b",
        "a\u{7f}b",
        "a\u{85}b",
        "a\u{200b}b",
        "a\u{202e}b",
        "a\u{2066}b",
        "\u{feff}a",
    ] {
        assert_eq!(valid_label(bad), None, "{bad:?}");
    }
}

// ---- locations ---------------------------------------------------------------------------------

#[test]
fn a_url_location_is_https_without_credentials_query_or_fragment_in_the_form_the_client_reports() {
    for (input, stored) in [
        (
            "https://example.com/nexo/catalog.json",
            "https://example.com/nexo/catalog.json",
        ),
        // The HTTP client reports the normalized URL and the fetch requires it to match exactly.
        (
            "https://Example.COM/Catalog.json",
            "https://example.com/Catalog.json",
        ),
        ("https://example.com", "https://example.com/"),
        ("https://example.com:443/a", "https://example.com/a"),
        ("https://example.com:8443/a", "https://example.com:8443/a"),
        (
            "https://example.com/a/./b/../c.json",
            "https://example.com/a/c.json",
        ),
        (
            "  https://example.com/a.json\n",
            "https://example.com/a.json",
        ),
    ] {
        let location = Location::url(input).unwrap();
        assert_eq!(location, Location::Url(stored.into()), "{input}");
        assert_eq!(location.value(), stored);
        // Normalizing again changes nothing.
        assert_eq!(Location::url(stored).unwrap(), location);
    }
    for bad in [
        "",
        "http://example.com/catalog.json",
        "example.com/catalog.json",
        "ftp://example.com/catalog.json",
        "file:///C:/catalog.json",
        "https://",
        "https://user:pass@example.com/catalog.json",
        "https://user@example.com/catalog.json",
        "https://example.com/catalog.json?token=1",
        "https://example.com/catalog.json?",
        "https://example.com/catalog.json#top",
        "https://example.com/%ZZ",
        "https://example.com/a b",
        "https://example.com/\u{7}",
        &format!("https://example.com/{}", "a".repeat(2029)),
    ] {
        assert_eq!(Location::url(bad), Err(LocationError), "{bad:?}");
    }
    let longest = format!("https://example.com/{}", "a".repeat(2028));
    assert!(Location::url(&longest).is_ok());
}

#[test]
fn a_signature_sits_next_to_its_catalog_with_dot_sig_added() {
    assert_eq!(
        Location::url("https://example.com/nexo/catalog.json")
            .unwrap()
            .signature(),
        Location::Url("https://example.com/nexo/catalog.json.sig".into())
    );
    assert_eq!(
        Location::file("C:\\Catalogs\\catalog.json")
            .unwrap()
            .signature(),
        Location::File("C:\\Catalogs\\catalog.json.sig".into())
    );
    assert_eq!(
        Location::url("https://example.com")
            .unwrap()
            .signature()
            .value(),
        "https://example.com/.sig"
    );
}

#[test]
fn a_file_location_is_an_absolute_fixed_drive_path_without_traversal_or_odd_names() {
    for (input, stored) in [
        ("C:\\Catalogs\\catalog.json", "C:\\Catalogs\\catalog.json"),
        ("c:/Catalogs/catalog.json", "c:\\Catalogs\\catalog.json"),
        ("D:\\a b\\ünï.json", "D:\\a b\\ünï.json"),
        ("C:\\catalog", "C:\\catalog"),
    ] {
        assert_eq!(
            Location::file(input).unwrap(),
            Location::File(stored.into()),
            "{input}"
        );
    }
    for bad in [
        "",
        "catalog.json",
        "\\catalog.json",
        "Catalogs\\catalog.json",
        "C:",
        "C:\\",
        "C:catalog.json",
        "1:\\catalog.json",
        "\\\\server\\share\\catalog.json",
        "//server/share/catalog.json",
        "\\\\?\\C:\\catalog.json",
        "C:\\Catalogs\\..\\catalog.json",
        "C:\\Catalogs\\.\\catalog.json",
        "C:\\Catalogs\\\\catalog.json",
        "C:\\Catalogs\\",
        "C:\\Catalogs\\catalog.json ",
        "C:\\Catalogs\\catalog.json.",
        "C:\\Catalogs \\catalog.json",
        "C:\\Cat<alogs\\catalog.json",
        "C:\\Catalogs\\cat:alog.json",
        "C:\\Catalogs\\cat*.json",
        "C:\\Catalogs\\ca?.json",
        "C:\\Catalogs\\ca\"t.json",
        "C:\\Catalogs\\ca|t.json",
        "C:\\Catalogs\\ca\nt.json",
        "https://example.com/catalog.json",
        &format!("C:\\{}", "a".repeat(2050)),
    ] {
        assert_eq!(Location::file(bad), Err(LocationError), "{bad:?}");
    }
}

#[test]
fn locations_are_compared_the_way_the_system_would() {
    let url = |text: &str| Location::url(text).unwrap();
    let file = |text: &str| Location::file(text).unwrap();
    assert!(url("https://example.com/a.json").same(&url("https://EXAMPLE.com:443/a.json")));
    assert!(url("https://example.com").same(&url("https://example.com/")));
    assert!(!url("https://example.com/a.json").same(&url("https://example.com/A.json")));
    assert!(!url("https://example.com/a.json").same(&url("https://example.org/a.json")));
    assert!(file("C:\\Catalogs\\a.json").same(&file("c:/catalogs/A.JSON")));
    assert!(!file("C:\\Catalogs\\a.json").same(&file("C:\\Catalogs\\b.json")));
    assert!(!file("C:\\a.json").same(&url("https://example.com/a.json")));
}

#[test]
fn a_location_round_trips_through_its_config_form() {
    for location in [
        Location::url("https://example.com/a.json").unwrap(),
        Location::file("C:\\Catalogs\\a.json").unwrap(),
    ] {
        let value = location.to_value();
        assert_eq!(Location::from_value(&value), Some(location));
    }
    assert_eq!(
        Location::url("https://example.com/a.json")
            .unwrap()
            .to_value(),
        json!({"type": "url", "value": "https://example.com/a.json"})
    );
    assert_eq!(
        Location::file("C:\\a.json").unwrap().to_value(),
        json!({"type": "file", "value": "C:\\a.json"})
    );
    for bad in [
        json!(null),
        json!("https://example.com/a.json"),
        json!({}),
        json!({"type": "url"}),
        json!({"value": "https://example.com/a.json"}),
        json!({"type": "s3", "value": "bucket"}),
        json!({"type": "url", "value": 3}),
        json!({"type": "url", "value": "http://example.com/a.json"}),
        json!({"type": "url", "value": "https://example.com/a.json?x=1"}),
        json!({"type": "file", "value": "relative.json"}),
        json!({"type": "URL", "value": "https://example.com/a.json"}),
    ] {
        assert_eq!(Location::from_value(&bad), None, "{bad}");
    }
}

// ---- entries -----------------------------------------------------------------------------------

#[test]
fn an_entry_round_trips_and_its_key_id_is_derived_never_trusted() {
    let source = PrivateSource {
        id: "private-1".into(),
        label: "Mine".into(),
        location: Location::url("https://example.com/a.json").unwrap(),
        key: key(),
        added_at: "2026-12-01T09:30:00Z".into(),
    };
    let value = source.to_value();
    assert_eq!(
        value,
        json!({
            "id": "private-1",
            "label": "Mine",
            "location": {"type": "url", "value": "https://example.com/a.json"},
            "publicKey": key().canonical(),
            "keyId": key().id().to_string(),
            "addedAt": "2026-12-01T09:30:00Z"
        })
    );
    assert_eq!(PrivateSource::from_value(&value), Some(source.clone()));
    // A stored keyId that disagrees with the key, or is missing, changes nothing.
    for stored in [json!("0000000000000000"), json!(7), Value::Null] {
        let mut changed = value.clone();
        changed["keyId"] = stored;
        assert_eq!(PrivateSource::from_value(&changed), Some(source.clone()));
    }
    let mut without = value.clone();
    without.as_object_mut().unwrap().remove("keyId");
    assert_eq!(PrivateSource::from_value(&without), Some(source.clone()));
    // Fields this version does not know are ignored on read.
    let mut extra = value.clone();
    extra["futureField"] = json!({"a": 1});
    assert_eq!(PrivateSource::from_value(&extra), Some(source));
}

#[test]
fn an_entry_that_fails_validation_is_ignored_and_never_repaired() {
    let good = entry("private-1", "https://example.com/a.json");
    assert!(PrivateSource::from_value(&good).is_some());
    let mutate = |change: &dyn Fn(&mut Value)| {
        let mut value = good.clone();
        change(&mut value);
        value
    };
    let mut cases: Vec<(String, Value)> = vec![
        ("not an object".into(), json!("private-1")),
        ("null".into(), Value::Null),
        ("a number".into(), json!(7)),
        ("an array".into(), json!([good.clone()])),
    ];
    for id in [
        "private-0",
        "private-01",
        "private-",
        "private-x",
        "Private-1",
        "other-1",
        "private-1 ",
        "private--1",
        "private-1.5",
        "private-4294967296",
        "private-1234567890",
        "",
        "1",
    ] {
        cases.push((format!("id {id:?}"), mutate(&|v| v["id"] = json!(id))));
    }
    for label in ["", " ", " padded", "padded ", "a\nb"] {
        cases.push((
            format!("label {label:?}"),
            mutate(&|v| v["label"] = json!(label)),
        ));
    }
    cases.push((
        "label too long".into(),
        mutate(&|v| v["label"] = json!("a".repeat(61))),
    ));
    cases.push((
        "label not a string".into(),
        mutate(&|v| v["label"] = json!(1)),
    ));
    for (name, location) in [
        (
            "http",
            json!({"type": "url", "value": "http://example.com/a.json"}),
        ),
        (
            "query",
            json!({"type": "url", "value": "https://example.com/a.json?token=1"}),
        ),
        ("relative file", json!({"type": "file", "value": "a.json"})),
        ("unknown type", json!({"type": "s3", "value": "x"})),
        ("string", json!("https://example.com/a.json")),
    ] {
        cases.push((
            format!("location {name}"),
            mutate(&|v| v["location"] = location.clone()),
        ));
    }
    for (name, public_key) in [
        ("garbage", json!("not a key")),
        ("the raw two-line text", json!(raw_key_file())),
        (
            "another key's shape with spaces",
            json!(format!(" {}", KEY_B.trim())),
        ),
        ("a number", json!(1)),
    ] {
        cases.push((
            format!("publicKey {name}"),
            mutate(&|v| v["publicKey"] = public_key.clone()),
        ));
    }
    for added in [
        json!("yesterday"),
        json!("2026-12-01"),
        json!("2026-12-01T09:30:00.5Z"),
        json!(1),
    ] {
        cases.push((
            format!("addedAt {added}"),
            mutate(&|v| v["addedAt"] = added.clone()),
        ));
    }
    for field in ["id", "label", "location", "publicKey", "addedAt"] {
        cases.push((
            format!("missing {field}"),
            mutate(&|v| {
                v.as_object_mut().unwrap().remove(field);
            }),
        ));
    }
    for (name, value) in &cases {
        assert_eq!(PrivateSource::from_value(value), None, "{name}");
        assert_eq!(sources(std::slice::from_ref(value)), vec![], "{name}");
    }
    // An ignored entry does not hide its valid neighbours.
    let raw: Vec<Value> = vec![
        entry("private-1", "https://example.com/a.json"),
        json!("junk"),
        entry("private-0", "https://example.com/b.json"),
        entry("private-2", "https://example.com/c.json"),
    ];
    let ids: Vec<String> = sources(&raw).into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["private-1", "private-2"]);
}

#[test]
fn the_first_of_two_entries_with_the_same_id_or_location_wins_and_there_are_at_most_eight() {
    let raw = vec![
        entry("private-1", "https://example.com/a.json"),
        entry("private-1", "https://example.com/b.json"),
        entry("private-2", "https://EXAMPLE.com/a.json"),
        entry("private-3", "https://example.com/c.json"),
    ];
    let ids: Vec<String> = sources(&raw).into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["private-1", "private-3"]);

    let many: Vec<Value> = (1..=12)
        .map(|n| {
            entry(
                &format!("private-{n}"),
                &format!("https://example.com/{n}.json"),
            )
        })
        .collect();
    let ids: Vec<String> = sources(&many).into_iter().map(|s| s.id).collect();
    assert_eq!(ids.len(), MAX_SOURCES);
    assert_eq!(ids.first().unwrap(), "private-1");
    assert_eq!(ids.last().unwrap(), "private-8");
}

#[test]
fn the_next_id_is_the_lowest_unused_positive_integer_among_every_stored_id() {
    assert_eq!(next_id(&[]), "private-1");
    let raw = |ids: &[&str]| -> Vec<Value> { ids.iter().map(|id| json!({"id": id})).collect() };
    assert_eq!(next_id(&raw(&["private-1"])), "private-2");
    assert_eq!(next_id(&raw(&["private-2", "private-1"])), "private-3");
    assert_eq!(next_id(&raw(&["private-2", "private-3"])), "private-1");
    assert_eq!(next_id(&raw(&["private-1", "private-3"])), "private-2");
    // Entries this version ignores still own their id: it names a cache directory.
    assert_eq!(next_id(&raw(&["private-1", "private-2"])), "private-3");
    assert_eq!(
        next_id(&[
            json!("junk"),
            json!({"id": 5}),
            json!({"id": "private-0"}),
            json!({"id": "other-1"})
        ]),
        "private-1"
    );
    assert_eq!(
        next_id(&[
            json!({"id": "private-1"}),
            json!(null),
            json!({"id": "private-2", "label": 7})
        ]),
        "private-3"
    );
}
