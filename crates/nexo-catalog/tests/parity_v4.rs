mod common;

use nexo_catalog::{CatalogError, parse_catalog_v4, project_catalog_v4};
use serde_json::{Value, json};

fn patched_document(case: &Value) -> Value {
    common::patched_document(include_str!("../fixtures/v4.json"), case)
}

#[test]
fn shared_v4_corpus_pins_validation_and_platform_projections() {
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/parity-v4.json")).unwrap();
    for case in corpus["cases"].as_array().unwrap() {
        let parsed = parse_catalog_v4(&patched_document(case).to_string());
        assert_eq!(
            parsed.is_ok(),
            case["valid"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
    let catalog = parse_catalog_v4(include_str!("../fixtures/v4.json")).unwrap();
    for (platform, expected) in corpus["projections"].as_object().unwrap() {
        assert_eq!(
            serde_json::to_value(project_catalog_v4(&catalog, platform)).unwrap(),
            *expected,
            "{platform}"
        );
    }
    assert!(project_catalog_v4(&catalog, "unsupported").apps.is_empty());
}

fn with_actions(actions: &Value) -> Value {
    let mut document: Value = serde_json::from_str(include_str!("../fixtures/v4.json")).unwrap();
    for app in document["apps"].as_array_mut().unwrap() {
        app["actions"] = actions.clone();
    }
    document
}

#[test]
fn v4_rejects_actions_exactly_like_nexo_0_3_0() {
    // Released clients parse v4 with deny_unknown_fields: `actions` may exist only in v5.
    let fixture: Value = serde_json::from_str(include_str!("../fixtures/actions-v4.json")).unwrap();
    for case in fixture["rejected"].as_array().unwrap() {
        let error = parse_catalog_v4(&with_actions(&case["actions"]).to_string()).unwrap_err();
        assert_eq!(error, CatalogError::Document, "{}", case["name"]);
        assert_eq!(
            error.to_string(),
            "malformed catalog or missing field",
            "{}",
            case["name"]
        );
    }
}

#[test]
fn v4_rejects_actions_on_a_single_app_and_even_when_empty() {
    for (app, actions) in [
        (0, json!([])),
        (1, json!([{"id": "pause", "label": "Pause"}])),
    ] {
        let mut document: Value =
            serde_json::from_str(include_str!("../fixtures/v4.json")).unwrap();
        document["apps"][app]["actions"] = actions;
        assert_eq!(
            parse_catalog_v4(&document.to_string()).unwrap_err(),
            CatalogError::Document,
            "app {app}"
        );
    }
}

#[test]
fn v4_projections_never_carry_actions() {
    let catalog = parse_catalog_v4(include_str!("../fixtures/v4.json")).unwrap();
    for platform in ["windows-x86_64", "darwin-aarch64"] {
        let projected = serde_json::to_value(project_catalog_v4(&catalog, platform)).unwrap();
        assert_eq!(projected["schemaVersion"], json!(4));
        for app in projected["apps"].as_array().unwrap() {
            assert!(app.get("actions").is_none(), "{platform}");
        }
    }
}

#[test]
fn v4_requires_valid_data_on_every_platform_even_when_not_projected() {
    let mut document: Value = serde_json::from_str(include_str!("../fixtures/v4.json")).unwrap();
    document["apps"][0]["platforms"]["darwin-aarch64"]["version"] = json!("invalid");
    assert!(parse_catalog_v4(&document.to_string()).is_err());
}

#[test]
fn v4_rejects_null_optional_fields_and_duplicate_news_but_accepts_integral_version_number() {
    let mut document: Value = serde_json::from_str(include_str!("../fixtures/v4.json")).unwrap();
    document["schemaVersion"] = json!(4.0);
    assert!(parse_catalog_v4(&document.to_string()).is_ok());
    document["apps"][0]["platforms"]["darwin-aarch64"]["updaterPublicKey"] = Value::Null;
    assert!(parse_catalog_v4(&document.to_string()).is_err());
    document["apps"][0]["platforms"]["darwin-aarch64"]
        .as_object_mut()
        .unwrap()
        .remove("updaterPublicKey");
    let news = document["apps"][0]["news"][0].clone();
    document["apps"][0]["news"]
        .as_array_mut()
        .unwrap()
        .push(news);
    assert!(parse_catalog_v4(&document.to_string()).is_err());
}

#[test]
fn leaves_the_nsis_installer_rule_to_native_selection() {
    let mut document: serde_json::Value =
        serde_json::from_str(include_str!("../fixtures/v4.json")).unwrap();
    document["apps"][0]["platforms"]["windows-x86_64"]["installerUrl"] =
        serde_json::json!("https://github.com/egdev6/example/releases/download/v1.2.3/example.msi");
    assert!(nexo_catalog::parse_catalog_v4(&document.to_string()).is_ok());
}
