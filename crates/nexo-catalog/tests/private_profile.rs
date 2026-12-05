//! The private profile of schema v5: what a user-added, signed catalog may contain.
//!
//! It is v5 plus a required `generatedAt`, with the install fields optional and checked by the
//! private rules instead of the egdev6 release-URL rule. The official parsers do not change:
//! `official_acceptance.rs` pins them.
mod common;

use common::patched_document;
use nexo_catalog::{
    CatalogError, check_private_url, check_updater_key, format_generated_at,
    parse_catalog_document, parse_catalog_v4, parse_catalog_v5, parse_generated_at,
    parse_private_catalog_v5, project_private_catalog_v5,
};
use serde_json::{Value, json};
use std::collections::BTreeSet;

const PRIVATE: &str = include_str!("../fixtures/private-v5.json");
const CORPUS: &str = include_str!("../fixtures/parity-private-v5.json");
const SCHEMA: &str = include_str!("../private-catalog.schema.json");
const OFFICIAL_V4: &str = include_str!("../fixtures/v4.json");
const OFFICIAL_V5: &str = include_str!("../fixtures/v5.json");
const OFFICIAL_FLAT: &str = include_str!("../fixtures/full.json");

fn corpus() -> Value {
    serde_json::from_str(CORPUS).unwrap()
}

#[test]
fn the_corpus_pins_what_the_private_profile_accepts_and_the_error_it_reports() {
    let corpus = corpus();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(cases.len() >= 90, "the corpus shrank to {}", cases.len());
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let document = patched_document(PRIVATE, case).to_string();
        let parsed = parse_private_catalog_v5(&document);
        if case["valid"].as_bool().unwrap() {
            assert!(parsed.is_ok(), "{name}: {parsed:?}");
        } else {
            assert_eq!(
                format!("{:?}", parsed.expect_err(name)),
                case["error"].as_str().unwrap(),
                "{name}"
            );
        }
    }
}

#[test]
fn neither_profile_passes_for_the_other() {
    // The official wire format has no generatedAt and requires the install fields.
    assert!(parse_catalog_v5(PRIVATE).is_err());
    assert!(parse_catalog_document(PRIVATE).is_err());
    assert_eq!(
        parse_private_catalog_v5(OFFICIAL_V5).unwrap_err(),
        CatalogError::Document
    );
    for case in corpus()["cases"].as_array().unwrap() {
        let document = patched_document(PRIVATE, case).to_string();
        assert!(
            parse_catalog_v5(&document).is_err(),
            "the official parser accepted {}",
            case["name"]
        );
        assert!(
            parse_catalog_document(&document).is_err(),
            "{}",
            case["name"]
        );
    }
    // Another schema version is reported as such, not as a malformed document.
    assert_eq!(
        parse_private_catalog_v5(OFFICIAL_V4).unwrap_err(),
        CatalogError::SchemaVersion
    );
    assert!(parse_private_catalog_v5(OFFICIAL_FLAT).is_err());
    assert!(parse_catalog_v4(PRIVATE).is_err());
    for input in ["{", "[]", "{}", r#"{"schemaVersion":5,"apps":[]}"#] {
        assert_eq!(
            parse_private_catalog_v5(input).unwrap_err(),
            CatalogError::Document,
            "{input}"
        );
    }
}

#[test]
fn a_document_that_only_fails_the_private_install_rules_is_not_an_official_failure() {
    // The egdev6 release-URL rule is the only thing the official profile adds for these URLs:
    // a non-egdev6 installer URL is invalid officially and accepted privately.
    let mut document: Value = serde_json::from_str(PRIVATE).unwrap();
    let entry = &mut document["apps"][1]["platforms"]["windows-x86_64"];
    entry["installerUrl"] = json!("https://downloads.example.com/x_x64-setup.exe");
    assert!(parse_private_catalog_v5(&document.to_string()).is_ok());
    let mut official: Value = serde_json::from_str(OFFICIAL_V5).unwrap();
    official["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] =
        json!("https://downloads.example.com/x_x64-setup.exe");
    assert_eq!(
        parse_catalog_v5(&official.to_string()).unwrap_err(),
        CatalogError::BadUrl
    );
}

#[test]
fn the_projection_flattens_one_platform_and_leaves_missing_install_fields_out() {
    let catalog = parse_private_catalog_v5(PRIVATE).unwrap();
    assert_eq!(catalog.schema_version, 5);
    assert_eq!(catalog.generated_at, "2026-12-01T09:30:00Z");

    let windows =
        serde_json::to_value(project_private_catalog_v5(&catalog, "windows-x86_64")).unwrap();
    assert_eq!(
        windows,
        json!({
            "schemaVersion": 5,
            "generatedAt": "2026-12-01T09:30:00Z",
            "apps": [
                {
                    "id": "example-app",
                    "name": "Example App",
                    "tagline": "A private app",
                    "description": "Listed, detected and opened by Nexo.",
                    "tags": ["Example", "Private"],
                    "iconUrl": "https://example.com/nexo/example-app.png",
                    "artUrl": "https://example.com/nexo/example-app-art.webp",
                    "integrationLevel": "full",
                    "releasedAt": "2026-11-20T08:00:00Z",
                    "featured": true,
                    "version": "1.0.0",
                    "links": {"youtube": "https://youtube.com/@example"},
                    "detection": {"windows": {
                        "displayName": "Example App",
                        "publisher": "Example Publisher",
                        "executableRelativePath": "example-app.exe"
                    }},
                    "news": [{
                        "id": "release",
                        "title": "Example release",
                        "text": "A fictional release announcement.",
                        "publishedAt": "2026-11-20T08:00:00Z",
                        "kind": "new"
                    }],
                    "actions": [
                        {"id": "new-capture", "label": "New capture", "icon": "camera", "group": "Capture"},
                        {"id": "pause", "label": "Pause"}
                    ]
                },
                {
                    "id": "with-install-fields",
                    "name": "Install Fields",
                    "tagline": "Carries install fields nothing reads yet",
                    "description": "The install fields are checked but not consumed in this phase.",
                    "tags": [],
                    "iconUrl": "https://example.com/nexo/install-fields.png",
                    "installerUrl": "https://downloads.example.com/private/install-fields_1.2.3_x64-setup.exe",
                    "latestJsonUrl": "https://downloads.example.com/private/latest.json",
                    "updaterPublicKey": "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ2RkFBNEZCQjUwNTQxMDAKUldRQVFRVzErNlQ2UnJmZTl1MVpMWk9sUE82Skx0ZFRDZHFoNDRjTWlwU0NNYkJ2UzhwT1Z4YWQK",
                    "integrationLevel": "update",
                    "releasedAt": "2026-11-25T08:00:00Z",
                    "featured": false,
                    "version": "1.2.3",
                    "detection": {"windows": {
                        "displayName": "Install Fields",
                        "publisher": "Example Publisher",
                        "executableRelativePath": "bin/install-fields.exe"
                    }},
                    "news": []
                }
            ]
        })
    );

    // The macOS entry has no detection and an older version; the Windows-only app is not listed.
    let darwin =
        serde_json::to_value(project_private_catalog_v5(&catalog, "darwin-aarch64")).unwrap();
    let apps = darwin["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["id"], "example-app");
    assert_eq!(apps[0]["version"], "0.9.0");
    assert_eq!(apps[0]["releasedAt"], "2026-11-01T00:00:00Z");
    assert!(apps[0].get("detection").is_none());
    assert!(apps[0].get("installerUrl").is_none());

    let none = project_private_catalog_v5(&catalog, "unsupported");
    assert!(none.apps.is_empty());
    assert_eq!(none.generated_at, "2026-12-01T09:30:00Z");
}

#[test]
fn the_wire_document_round_trips_without_losing_or_adding_fields() {
    let catalog = parse_private_catalog_v5(PRIVATE).unwrap();
    let wire: Value = serde_json::from_str(PRIVATE).unwrap();
    assert_eq!(serde_json::to_value(&catalog).unwrap(), wire);
}

#[test]
fn generated_at_is_utc_with_whole_seconds_and_orders_chronologically() {
    for (text, unix) in [
        ("2026-12-01T09:30:00Z", 1_796_117_400),
        ("2024-02-29T23:59:59Z", 1_709_251_199),
        ("1970-01-01T00:00:00Z", 0),
        ("9999-12-31T23:59:59Z", 253_402_300_799),
        ("1969-12-31T23:59:59Z", -1),
        ("0000-01-01T00:00:00Z", -62_167_219_200),
    ] {
        assert_eq!(parse_generated_at(text), Ok(unix), "{text}");
        assert_eq!(format_generated_at(unix).as_deref(), Some(text), "{unix}");
    }
    for bad in [
        "",
        "2026-12-01",
        "2026-12-01T09:30:00",
        "2026-12-01T09:30:00z",
        "2026-12-01t09:30:00Z",
        "2026-12-01T09:30:00.0Z",
        "2026-12-01T09:30:00+00:00",
        "2026-12-01T09:30:00-00:00",
        "2026-12-01T09:30:60Z",
        "2026-02-30T09:30:00Z",
        "2026-13-01T09:30:00Z",
        "2026-12-01T24:00:00Z",
        "2026-12-01T09:30:00Z ",
        "+2026-12-01T09:30:00Z",
        "２０２６-12-01T09:30:00Z",
    ] {
        assert_eq!(
            parse_generated_at(bad),
            Err(CatalogError::BadGeneratedAt),
            "{bad:?}"
        );
    }
    // Fixed width, so the text order is the time order.
    let earlier = parse_generated_at("2026-12-01T09:30:00Z").unwrap();
    let later = parse_generated_at("2026-12-01T09:30:01Z").unwrap();
    assert!(earlier < later);
    assert!("2026-12-01T09:30:00Z" < "2026-12-01T09:30:01Z");
    // A value outside the four-digit profile has no text form.
    assert_eq!(format_generated_at(253_402_300_800), None);
    assert_eq!(format_generated_at(-62_167_219_201), None);
    assert_eq!(format_generated_at(i64::MAX), None);
    assert_eq!(format_generated_at(i64::MIN), None);

    let catalog = parse_private_catalog_v5(PRIVATE).unwrap();
    assert_eq!(catalog.generated_at_unix(), Ok(1_796_117_400));
}

#[test]
fn the_updater_key_shape_check_is_available_to_native_code() {
    let official: Value = serde_json::from_str(OFFICIAL_V5).unwrap();
    let key = official["apps"][0]["platforms"]["windows-x86_64"]["updaterPublicKey"]
        .as_str()
        .unwrap();
    assert_eq!(check_updater_key(key), Ok(()));
    for bad in [
        "",
        " ",
        "not-a-key",
        "dGVzdA==",
        &format!("{key}\n"),
        &key[..key.len() - 4],
    ] {
        assert_eq!(
            check_updater_key(bad),
            Err(CatalogError::BadPublicKey),
            "{bad:?}"
        );
    }
}

#[test]
fn private_urls_are_https_without_credentials_query_or_fragment_and_bounded() {
    for good in [
        "https://example.com/catalog.json",
        "https://example.com:8443/a/b/catalog.json",
        "https://example.com",
        &format!("https://example.com/{}", "a".repeat(2028)),
    ] {
        assert_eq!(check_private_url(good), Ok(()), "{good}");
    }
    for bad in [
        "",
        "http://example.com/catalog.json",
        "example.com/catalog.json",
        "https://",
        "https://user:pass@example.com/catalog.json",
        "https://@example.com/catalog.json",
        "https://example.com/catalog.json?token=1",
        "https://example.com/catalog.json?",
        "https://example.com/catalog.json#top",
        "https://example.com/catalog.json#",
        "https://example.com/%ZZ",
        "https://example.com/a b",
        "https://example.com/\u{7}",
        "https://example.com\\x",
        &format!("https://example.com/{}", "a".repeat(2029)),
    ] {
        assert_eq!(check_private_url(bad), Err(CatalogError::BadUrl), "{bad:?}");
    }
}

fn keys(value: &Value) -> BTreeSet<String> {
    value.as_object().unwrap().keys().cloned().collect()
}

fn declared(schema: &Value, name: &str) -> BTreeSet<String> {
    let definition = if name.is_empty() {
        schema
    } else {
        &schema["$defs"][name]
    };
    keys(&definition["properties"])
}

#[test]
fn the_schema_file_declares_what_the_parser_accepts() {
    // No JSON Schema validator is a dependency, so pin the structure the parser's own output
    // has: every serialized field is declared, nothing else is, and the required lists exist.
    let schema: Value = serde_json::from_str(SCHEMA).unwrap();
    assert_eq!(schema["additionalProperties"], json!(false));
    assert_eq!(
        schema["required"],
        json!(["schemaVersion", "generatedAt", "apps"])
    );
    assert_eq!(schema["properties"]["schemaVersion"], json!({"const": 5}));

    let wire: Value = serde_json::from_str(PRIVATE).unwrap();
    assert_eq!(declared(&schema, ""), keys(&wire));

    let app = &wire["apps"][0];
    assert_eq!(declared(&schema, "app"), keys(app));
    assert_eq!(schema["$defs"]["app"]["additionalProperties"], json!(false));
    let required: BTreeSet<_> = schema["$defs"]["app"]["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|name| name.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        required,
        [
            "id",
            "name",
            "tagline",
            "description",
            "tags",
            "integrationLevel",
            "featured",
            "news",
            "platforms"
        ]
        .map(String::from)
        .into_iter()
        .collect()
    );

    let entry = &wire["apps"][1]["platforms"]["windows-x86_64"];
    assert_eq!(declared(&schema, "platformEntry"), keys(entry));
    assert_eq!(
        schema["$defs"]["platformEntry"]["required"],
        json!(["version", "releasedAt"])
    );
    assert_eq!(
        schema["$defs"]["platformEntry"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        declared(&schema, "windowsDetection"),
        keys(&entry["detection"])
    );
    assert_eq!(declared(&schema, "action"), keys(&app["actions"][0]));
    assert_eq!(declared(&schema, "news"), keys(&app["news"][0]));
    assert_eq!(
        declared(&schema, "links"),
        ["github", "youtube"]
            .map(String::from)
            .into_iter()
            .collect()
    );
}
