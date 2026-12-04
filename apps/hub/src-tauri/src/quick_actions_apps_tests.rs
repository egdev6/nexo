use super::*;
use nexo_protocol::{AppInfo, Capability, MenuItem};
use serde_json::{Value, json};

const SEEN: &str = "2024-02-29T12:34:56Z";
const CATALOG_ICON: &str = "https://egdev6.github.io/nexo-catalog/icons/cadencia.png";
const LOCAL_ICON: &str = "data:image/png;base64,iVBORw0KGgo=";

fn official(id: &str, name: &str, launchable: bool, icon_url: Option<&str>) -> CatalogApp {
    CatalogApp {
        id: id.into(),
        name: name.into(),
        launchable,
        icon_url: icon_url.map(str::to_owned),
        actions: None,
    }
}

fn local(id: &str, name: &str) -> LocalApp {
    LocalApp {
        id: id.into(),
        name: name.into(),
        executable: "C:\\Apps\\Local.exe".into(),
        icon: None,
        protocol_id: None,
    }
}

fn connected(id: &str, name: &str, responsive: bool, menu: Vec<MenuItem>) -> AppSnapshot {
    AppSnapshot {
        app: AppInfo {
            id: id.into(),
            name: name.into(),
            version: "1.0.0".into(),
        },
        capabilities: vec![Capability::Menu],
        menu,
        unified: true,
        responsive,
        generation: 1,
        menu_revision: 1,
    }
}

fn action(id: &str, label: &str) -> MenuItem {
    MenuItem {
        id: id.into(),
        label: label.into(),
        enabled: false,
        checked: Some(false),
        icon: None,
        group: None,
    }
}

fn cache(apps: Value) -> MenuCache {
    serde_json::from_value(json!({"version": 1, "apps": apps})).unwrap()
}

fn declared(actions: Value) -> CatalogApp {
    let mut document: Value = serde_json::from_str(include_str!(
        "../../../../crates/nexo-catalog/fixtures/v5.json"
    ))
    .unwrap();
    document["apps"][0]["actions"] = actions;
    let catalog = nexo_catalog::parse_catalog_v5(&document.to_string()).unwrap();
    let projected = nexo_catalog::project_catalog_v5(&catalog, "windows-x86_64");
    CatalogApp::installed(projected.apps.into_iter().next().unwrap(), true)
}

#[test]
fn disconnected_catalog_actions_precede_cache_and_serialize_optional_metadata() {
    let cached = cache(json!({
        "example-app": {"name": "Old Example", "items": [{"id": "stale", "label": "Old"}], "seenAt": SEEN}
    }));
    for actions in [
        json!([
            {"id": "send", "label": "Send", "icon": "send", "group": "Queue"},
            {"id": "open", "label": "Open"}
        ]),
        json!([]),
    ] {
        let apps = merge_apps(
            vec![declared(actions.clone())],
            vec![],
            vec![],
            &cached,
            |_| None,
        );
        assert_eq!(
            serde_json::to_value(apps).unwrap(),
            json!([{
                "id": "example-app", "name": "Example App", "source": "catalog",
                "iconUrl": "https://example.com/icon.png",
                "connected": false, "responsive": false, "launchable": true,
                "actions": actions
            }])
        );
    }
    let apps = merge_apps(
        vec![declared(
            json!([{"id": "send", "label": "Send", "icon": "send", "group": "Queue"}]),
        )],
        vec![],
        vec![],
        &MenuCache::default(),
        |_| None,
    );
    let row = serde_json::to_value(&apps[0]).unwrap();
    assert_eq!(
        row["actions"],
        json!([{"id": "send", "label": "Send", "icon": "send", "group": "Queue"}])
    );
    assert!(row.get("seenAt").is_none());
}

#[test]
fn live_catalog_menu_precedes_declarations_and_cache_even_when_empty() {
    let cached = cache(json!({
        "example-app": {"name": "Old Example", "items": [{"id": "stale", "label": "Old"}], "seenAt": SEEN}
    }));
    for (menu, expected) in [
        (
            vec![action("play", "Play")],
            json!([{"id": "play", "label": "Play"}]),
        ),
        (vec![], json!([])),
    ] {
        let apps = merge_apps(
            vec![declared(json!([{"id": "send", "label": "Send"}]))],
            vec![],
            vec![connected("example-app", "Live Example", false, menu)],
            &cached,
            |_| None,
        );
        assert_eq!(
            serde_json::to_value(apps).unwrap(),
            json!([{
                "id": "example-app", "name": "Live Example", "source": "catalog",
                "iconUrl": "https://example.com/icon.png",
                "connected": true, "responsive": false, "launchable": true,
                "actions": expected
            }])
        );
    }
}

#[test]
fn local_alias_merges_by_protocol_id_and_uses_the_saved_id_for_launch_and_icon() {
    let manual: LocalApp = serde_json::from_value(json!({
        "id": "manual-1", "name": "My Paint", "executable": "C:\\Apps\\Paint.exe",
        "icon": "icon-1.png", "protocolId": "paint-app"
    }))
    .unwrap();
    let cached = cache(json!({
        "paint-app": {"name": "Last Paint", "items": [{"id": "old", "label": "Old"}], "seenAt": SEEN}
    }));
    let online = merge_apps(
        vec![],
        vec![manual.clone()],
        vec![
            connected(
                "paint-app",
                "Paint Live",
                true,
                vec![action("draw", "Draw")],
            ),
            connected("unrelated", "My Paint", true, vec![]),
        ],
        &cached,
        |id| {
            assert_eq!(id, "manual-1");
            Some(LOCAL_ICON.into())
        },
    );
    assert_eq!(
        serde_json::to_value(&online).unwrap(),
        json!([
            {
                "id": "paint-app", "name": "Paint Live", "source": "local", "iconUrl": LOCAL_ICON,
                "connected": true, "responsive": true, "launchable": true,
                "actions": [{"id": "draw", "label": "Draw"}]
            },
            {
                "id": "unrelated", "name": "My Paint", "source": "connected",
                "connected": true, "responsive": true, "launchable": false, "actions": []
            }
        ])
    );
    assert_eq!(online[0].local_launch_id(), Some("manual-1"));

    let offline = merge_apps(vec![], vec![manual], vec![], &cached, |_| None);
    assert_eq!(
        serde_json::to_value(&offline).unwrap(),
        json!([{
            "id": "paint-app", "name": "My Paint", "source": "local",
            "connected": false, "responsive": false, "launchable": true,
            "actions": [{"id": "old", "label": "Old"}], "seenAt": SEEN
        }])
    );
    assert_eq!(offline[0].local_launch_id(), Some("manual-1"));
}

#[test]
fn quick_actions_apps_unions_sources_and_distinguishes_cached_empty_and_never_seen() {
    let cached = cache(json!({
        "cadencia": {"name": "Old Cadencia", "items": [{"id": "queue", "label": "Cola"}], "seenAt": SEEN},
        "manual-1": {"name": "Old local", "items": [], "seenAt": SEEN},
        "orphan": {"name": "No longer included", "items": [], "seenAt": SEEN}
    }));
    let mut manual = local("manual-1", "My app");
    manual.icon = Some("icon-1.png".into());
    let apps = merge_apps(
        vec![
            official("quorb", "Quorb", false, None),
            official("cadencia", "Cadencia", true, Some(CATALOG_ICON)),
        ],
        vec![manual],
        vec![connected("other", "Other app", true, vec![])],
        &cached,
        |id| {
            assert_eq!(id, "manual-1");
            Some(LOCAL_ICON.into())
        },
    );
    assert_eq!(
        serde_json::to_value(apps).unwrap(),
        json!([
            {
                "id": "cadencia", "name": "Cadencia", "source": "catalog", "iconUrl": CATALOG_ICON,
                "connected": false, "responsive": false, "launchable": true,
                "actions": [{"id": "queue", "label": "Cola"}], "seenAt": SEEN
            },
            {
                "id": "manual-1", "name": "My app", "source": "local", "iconUrl": LOCAL_ICON,
                "connected": false, "responsive": false, "launchable": true,
                "actions": [], "seenAt": SEEN
            },
            {
                "id": "other", "name": "Other app", "source": "connected",
                "connected": true, "responsive": true, "launchable": false, "actions": []
            },
            {
                "id": "quorb", "name": "Quorb", "source": "catalog",
                "connected": false, "responsive": false, "launchable": false, "actions": null
            }
        ])
    );
}

#[test]
fn quick_actions_apps_prefers_catalog_to_local_and_live_menus_to_any_cache() {
    let cached = cache(json!({
        "cadencia": {"name": "Old name", "items": [{"id": "old", "label": "Old"}], "seenAt": SEEN},
        "manual-1": {"name": "Old local", "items": [{"id": "old", "label": "Old"}], "seenAt": SEEN}
    }));
    let apps = merge_apps(
        vec![official("cadencia", "Cadencia", true, Some(CATALOG_ICON))],
        vec![local("cadencia", "Local alias"), local("manual-1", "Local")],
        vec![
            connected(
                "cadencia",
                "Cadencia live",
                false,
                vec![action("current", "Live")],
            ),
            connected("manual-1", "Local live", true, vec![]),
        ],
        &cached,
        |_| panic!("Apps without a saved icon should not trigger a lookup"),
    );
    assert_eq!(
        serde_json::to_value(apps).unwrap(),
        json!([
            {
                "id": "cadencia", "name": "Cadencia live", "source": "catalog", "iconUrl": CATALOG_ICON,
                "connected": true, "responsive": false, "launchable": true,
                "actions": [{"id": "current", "label": "Live"}]
            },
            {
                "id": "manual-1", "name": "Local live", "source": "local",
                "connected": true, "responsive": true, "launchable": true, "actions": []
            }
        ])
    );
}
