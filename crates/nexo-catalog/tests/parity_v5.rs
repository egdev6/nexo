mod common;

use common::patched_document;
use nexo_catalog::{
    CatalogDocument, CatalogError, parse_catalog_document, parse_catalog_v4, parse_catalog_v5,
    project_catalog_v5,
};
use serde_json::{Value, json};

const V4: &str = include_str!("../fixtures/v4.json");
const V5: &str = include_str!("../fixtures/v5.json");

#[test]
fn shared_v5_corpus_pins_validation_and_platform_projections() {
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/parity-v5.json")).unwrap();
    for case in corpus["cases"].as_array().unwrap() {
        let parsed = parse_catalog_v5(&patched_document(V5, case).to_string());
        assert_eq!(
            parsed.is_ok(),
            case["valid"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
    let catalog = parse_catalog_v5(V5).unwrap();
    for (platform, expected) in corpus["projections"].as_object().unwrap() {
        assert_eq!(
            serde_json::to_value(project_catalog_v5(&catalog, platform)).unwrap(),
            *expected,
            "{platform}"
        );
    }
    assert!(project_catalog_v5(&catalog, "unsupported").apps.is_empty());
}

#[test]
fn every_v4_corpus_case_has_the_same_outcome_on_v5() {
    // v5 is v4 plus actions, so the platform, URL, key, detection and news rules carry over.
    let corpus: Value = serde_json::from_str(include_str!("../fixtures/parity-v4.json")).unwrap();
    for case in corpus["cases"].as_array().unwrap() {
        let parsed = parse_catalog_v5(&patched_document(V5, case).to_string());
        assert_eq!(
            parsed.is_ok(),
            case["valid"].as_bool().unwrap(),
            "{}",
            case["name"]
        );
    }
}

fn with_actions(actions: &Value) -> Value {
    let mut document: Value = serde_json::from_str(V5).unwrap();
    // Both apps may reuse the same item IDs, since the ID scope is the app.
    for app in document["apps"].as_array_mut().unwrap() {
        app["actions"] = actions.clone();
    }
    document
}

fn assert_actions_round_trip(actions: &Value) {
    let document = with_actions(actions);
    let parsed = parse_catalog_v5(&document.to_string()).unwrap();
    assert_eq!(serde_json::to_value(&parsed).unwrap(), document);
    for (platform, count) in [("windows-x86_64", 2), ("darwin-aarch64", 1)] {
        let projected = serde_json::to_value(project_catalog_v5(&parsed, platform)).unwrap();
        let apps = projected["apps"].as_array().unwrap();
        assert_eq!(apps.len(), count);
        for app in apps {
            assert_eq!(app["actions"], *actions);
        }
    }
}

fn actions_at_limits() -> Value {
    Value::Array(
        (0..20)
            .map(|n| {
                json!({
                    "id": format!("action-{n}"),
                    "label": "🧪".repeat(60),
                    "group": "🧪".repeat(40),
                    "icon": "🧪".repeat(32),
                })
            })
            .collect(),
    )
}

#[test]
fn shared_v5_actions_accept_metadata_and_empty_lists() {
    let fixture: Value = serde_json::from_str(include_str!("../fixtures/actions-v5.json")).unwrap();
    assert_actions_round_trip(&fixture["valid"]);
    assert_actions_round_trip(&json!([]));
}

#[test]
fn shared_v5_actions_reject_invalid_lists() {
    let fixture: Value = serde_json::from_str(include_str!("../fixtures/actions-v5.json")).unwrap();
    for case in fixture["invalid"].as_array().unwrap() {
        let error = parse_catalog_v5(&with_actions(&case["actions"]).to_string()).unwrap_err();
        assert_eq!(
            error.to_string(),
            case["error"]
                .as_str()
                .unwrap_or("malformed catalog or missing field"),
            "{}",
            case["name"]
        );
    }
}

#[test]
fn v5_accepts_twenty_actions_at_the_unicode_length_limits() {
    assert_actions_round_trip(&actions_at_limits());
}

#[test]
fn v5_rejects_twenty_one_actions() {
    let mut actions = actions_at_limits();
    actions
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "extra", "label": "Extra"}));
    let error = parse_catalog_v5(&with_actions(&actions).to_string()).unwrap_err();
    assert_eq!(error.to_string(), "too many catalog actions");
}

#[test]
fn v5_rejects_overlong_action_strings() {
    for (field, limit) in [("label", 60), ("group", 40), ("icon", 32)] {
        let mut actions = actions_at_limits();
        actions[0][field] = json!("🧪".repeat(limit + 1));
        let error = parse_catalog_v5(&with_actions(&actions).to_string()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "catalog action text exceeds its length limit",
            "{field}"
        );
    }
}

#[test]
fn v5_requires_valid_data_on_every_platform_even_when_not_projected() {
    let mut document: Value = serde_json::from_str(V5).unwrap();
    document["apps"][0]["platforms"]["darwin-aarch64"]["version"] = json!("invalid");
    assert!(parse_catalog_v5(&document.to_string()).is_err());
}

#[test]
fn v5_invalid_actions_on_an_unprojected_app_still_reject_the_whole_document() {
    let mut document: Value = serde_json::from_str(V5).unwrap();
    // The Windows-only app is not part of the darwin projection.
    document["apps"][1]["actions"] =
        json!([{"id": "pause", "label": "Pause"}, {"id": "pause", "label": "Again"}]);
    assert_eq!(
        parse_catalog_v5(&document.to_string()).unwrap_err(),
        CatalogError::DuplicateActionId
    );
}

#[test]
fn v5_accepts_an_integral_version_number_and_rejects_other_versions() {
    let mut document: Value = serde_json::from_str(V5).unwrap();
    document["schemaVersion"] = json!(5.0);
    assert!(parse_catalog_v5(&document.to_string()).is_ok());
    for version in [json!(1), json!(2), json!(3), json!(4), json!(6), json!(5.5)] {
        document["schemaVersion"] = version.clone();
        assert_eq!(
            parse_catalog_v5(&document.to_string()).unwrap_err(),
            CatalogError::SchemaVersion,
            "{version}"
        );
    }
}

#[test]
fn each_wire_parser_reads_only_its_own_schema_version() {
    assert_eq!(
        parse_catalog_v5(V4).unwrap_err(),
        CatalogError::SchemaVersion
    );
    assert_eq!(
        parse_catalog_v4(V5).unwrap_err(),
        CatalogError::SchemaVersion
    );
}

#[test]
fn the_document_parser_dispatches_on_the_schema_version_and_keeps_each_contract() {
    let v4 = parse_catalog_document(V4).unwrap();
    assert!(matches!(v4, CatalogDocument::V4(_)));
    assert_eq!(
        v4.project("windows-x86_64"),
        nexo_catalog::project_catalog_v4(&parse_catalog_v4(V4).unwrap(), "windows-x86_64")
    );
    let v5 = parse_catalog_document(V5).unwrap();
    assert!(matches!(v5, CatalogDocument::V5(_)));
    assert_eq!(
        v5.project("windows-x86_64"),
        project_catalog_v5(&parse_catalog_v5(V5).unwrap(), "windows-x86_64")
    );
    assert!(v5.project("unsupported").apps.is_empty());

    // The v4 contract stays closed to actions even through the dispatching parser.
    let mut document: Value = serde_json::from_str(V4).unwrap();
    document["apps"][0]["actions"] = json!([]);
    assert_eq!(
        parse_catalog_document(&document.to_string()).unwrap_err(),
        CatalogError::Document
    );
    document["schemaVersion"] = json!(5.0);
    assert!(parse_catalog_document(&document.to_string()).is_ok());
}

#[test]
fn the_document_parser_rejects_every_other_version_and_malformed_input() {
    for version in [json!(1), json!(2), json!(3), json!(6), json!(4.5)] {
        assert_eq!(
            parse_catalog_document(&json!({"schemaVersion": version, "apps": []}).to_string())
                .unwrap_err(),
            CatalogError::SchemaVersion,
            "{version}"
        );
    }
    for input in [
        "{",
        "{}",
        "[]",
        r#"{"schemaVersion":"5","apps":[]}"#,
        r#"{"schemaVersion":5}"#,
    ] {
        assert_eq!(
            parse_catalog_document(input).unwrap_err(),
            CatalogError::Document,
            "{input}"
        );
    }
}
