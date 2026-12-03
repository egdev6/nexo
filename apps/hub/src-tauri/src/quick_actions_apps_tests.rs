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
    }
}

fn local(id: &str, name: &str) -> LocalApp {
    LocalApp {
        id: id.into(),
        name: name.into(),
        executable: "C:\\Apps\\Local.exe".into(),
        icon: None,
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
    }
}

fn cache(apps: Value) -> MenuCache {
    serde_json::from_value(json!({"version": 1, "apps": apps})).unwrap()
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
