use super::*;
use crate::private_sources::effective::{EffectiveApp, Provider};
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
        private_source: None,
    }
}

const PRIVATE_ICON: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUg==";

/// An installed app a private source lists; its icon is the data URL of the cached picture.
fn private(id: &str, name: &str, launchable: bool, actions: Option<Value>) -> CatalogApp {
    CatalogApp {
        id: id.into(),
        name: name.into(),
        launchable,
        icon_url: Some(PRIVATE_ICON.into()),
        actions: actions.map(|actions| serde_json::from_value(actions).unwrap()),
        private_source: Some(PrivateOrigin {
            id: "private-1".into(),
            label: "Studio".into(),
        }),
    }
}

fn effective_app(provider: Provider, icon_url: Option<&str>) -> EffectiveApp {
    EffectiveApp {
        id: "criterio".into(),
        name: "Criterio".into(),
        detection: None,
        provider,
        icon_url: icon_url.map(str::to_owned),
        actions: Some(vec![nexo_catalog::CatalogAction {
            id: "queue".into(),
            label: "Queue".into(),
            icon: None,
            group: None,
        }]),
    }
}

fn studio() -> Provider {
    Provider::Source {
        id: "private-1".into(),
        label: "Studio".into(),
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

// ---- private apps (docs/private-sources.md sections 6 and 10) ---------------------------------

#[test]
fn a_private_app_joins_the_merge_with_its_source_its_actions_and_the_cached_icon() {
    let apps = merge_apps(
        vec![
            official("quorb", "Quorb", false, None),
            private(
                "criterio",
                "Criterio",
                true,
                Some(json!([
                    {"id": "queue", "label": "Queue", "icon": "list", "group": "Work"},
                    {"id": "pause", "label": "Pause"}
                ])),
            ),
        ],
        vec![],
        vec![],
        &MenuCache::default(),
        |_| None,
    );
    assert_eq!(
        serde_json::to_value(&apps).unwrap(),
        json!([
            {
                "id": "criterio", "name": "Criterio", "source": "private",
                "sourceId": "private-1", "sourceLabel": "Studio", "iconUrl": PRIVATE_ICON,
                "connected": false, "responsive": false, "launchable": true,
                "actions": [
                    {"id": "queue", "label": "Queue", "icon": "list", "group": "Work"},
                    {"id": "pause", "label": "Pause"}
                ]
            },
            {
                "id": "quorb", "name": "Quorb", "source": "catalog",
                "connected": false, "responsive": false, "launchable": false, "actions": null
            }
        ])
    );
}

#[test]
fn private_actions_follow_the_same_order_as_official_ones_live_then_declared_then_cache() {
    let cached = cache(json!({
        "criterio": {"name": "Old Criterio", "items": [{"id": "stale", "label": "Old"}], "seenAt": SEEN}
    }));
    // Declared actions beat the cache, even an empty list.
    for actions in [json!([{"id": "queue", "label": "Queue"}]), json!([])] {
        let apps = merge_apps(
            vec![private("criterio", "Criterio", true, Some(actions.clone()))],
            vec![],
            vec![],
            &cached,
            |_| None,
        );
        let row = serde_json::to_value(&apps[0]).unwrap();
        assert_eq!(row["actions"], actions);
        assert!(row.get("seenAt").is_none());
    }
    // A live menu beats the declaration and the cache, and the row stays private.
    let apps = merge_apps(
        vec![private(
            "criterio",
            "Criterio",
            true,
            Some(json!([{"id": "queue", "label": "Queue"}])),
        )],
        vec![],
        vec![connected(
            "criterio",
            "Criterio live",
            true,
            vec![action("play", "Play")],
        )],
        &cached,
        |_| None,
    );
    let row = serde_json::to_value(&apps[0]).unwrap();
    assert_eq!(row["source"], "private");
    assert_eq!(row["sourceLabel"], "Studio");
    assert_eq!(row["name"], "Criterio live");
    assert_eq!(row["connected"], true);
    assert_eq!(row["actions"], json!([{"id": "play", "label": "Play"}]));
    // With nothing declared, the cache answers, as for an official app.
    let apps = merge_apps(
        vec![private("criterio", "Criterio", true, None)],
        vec![],
        vec![],
        &cached,
        |_| None,
    );
    let row = serde_json::to_value(&apps[0]).unwrap();
    assert_eq!(row["actions"], json!([{"id": "stale", "label": "Old"}]));
    assert_eq!(row["seenAt"], SEEN);
}

#[test]
fn a_local_app_links_to_a_private_app_by_protocol_id_like_to_an_official_one() {
    let linked: LocalApp = serde_json::from_value(json!({
        "id": "manual-1", "name": "My Criterio", "executable": "C:\\Apps\\Criterio.exe",
        "protocolId": "criterio"
    }))
    .unwrap();
    // The private app is not installed, so only the local app is listed: it merges the live
    // connection and the cached menu by protocol id, and launches through its saved id.
    let cached = cache(json!({
        "criterio": {"name": "Last Criterio", "items": [{"id": "old", "label": "Old"}], "seenAt": SEEN}
    }));
    let apps = merge_apps(
        vec![],
        vec![linked.clone()],
        vec![connected(
            "criterio",
            "Criterio live",
            true,
            vec![action("play", "Play")],
        )],
        &cached,
        |_| None,
    );
    assert_eq!(
        serde_json::to_value(&apps).unwrap(),
        json!([{
            "id": "criterio", "name": "Criterio live", "source": "local",
            "connected": true, "responsive": true, "launchable": true,
            "actions": [{"id": "play", "label": "Play"}]
        }])
    );
    assert_eq!(apps[0].local_launch_id(), Some("manual-1"));
    // Once the private app is detected as installed, its catalog entry wins over the local one
    // with the same id, as an installed official entry does.
    let apps = merge_apps(
        vec![private(
            "criterio",
            "Criterio",
            true,
            Some(json!([{"id": "queue", "label": "Queue"}])),
        )],
        vec![linked],
        vec![],
        &cached,
        |_| panic!("the linked local app has no saved icon to look up"),
    );
    assert_eq!(apps.len(), 1);
    let row = serde_json::to_value(&apps[0]).unwrap();
    assert_eq!(row["source"], "private");
    assert_eq!(row["actions"], json!([{"id": "queue", "label": "Queue"}]));
    assert_eq!(apps[0].local_launch_id(), None);
}

#[test]
fn a_private_row_gets_its_icon_from_the_cached_picture_and_never_from_the_catalogs_address() {
    let address = "https://images.example.com/criterio/icon.png";
    // The picture is looked up by source, app and the address the catalog wrote.
    let row = CatalogApp::from_effective(
        effective_app(studio(), Some(address)),
        true,
        |source, app, url| {
            assert_eq!((source, app, url), ("private-1", "criterio", address));
            Some(PRIVATE_ICON.into())
        },
    );
    assert_eq!(row.icon_url.as_deref(), Some(PRIVATE_ICON));
    assert_eq!(
        row.private_source,
        Some(PrivateOrigin {
            id: "private-1".into(),
            label: "Studio".into()
        })
    );
    assert!(row.launchable);
    assert_eq!(row.actions.as_ref().map(Vec::len), Some(1));
    // Without a cached picture there is no icon, and the remote address is not a fallback: the
    // widget must never be handed a URL a private catalog chose.
    for icon_url in [Some(address), None] {
        let row =
            CatalogApp::from_effective(effective_app(studio(), icon_url), false, |_, _, _| None);
        assert_eq!(row.icon_url, None);
        assert!(!row.launchable);
    }
    // An official app keeps its https address and asks for no private picture.
    let official_address = "https://egdev6.github.io/nexo-catalog/icons/cadencia.png";
    let row = CatalogApp::from_effective(
        effective_app(Provider::Official, Some(official_address)),
        true,
        |_, _, _| panic!("an official app has no private picture"),
    );
    assert_eq!(row.icon_url.as_deref(), Some(official_address));
    assert_eq!(row.private_source, None);
}

#[test]
fn only_private_rows_carry_a_source_id_and_label() {
    let apps = merge_apps(
        vec![
            official("quorb", "Quorb", true, None),
            private("criterio", "Criterio", true, None),
        ],
        vec![local("manual-1", "Mine")],
        vec![connected("other", "Other", true, vec![])],
        &MenuCache::default(),
        |_| None,
    );
    for row in serde_json::to_value(&apps).unwrap().as_array().unwrap() {
        let private = row["id"] == "criterio";
        assert_eq!(row.get("sourceId").is_some(), private, "{row}");
        assert_eq!(row.get("sourceLabel").is_some(), private, "{row}");
        assert_eq!(row["source"] == "private", private, "{row}");
    }
}

/// The text of a source file with line endings normalized: a checkout on Windows may convert
/// them, and a structural test must not depend on that.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n")
}

#[test]
fn a_private_row_launches_through_the_same_command_as_an_official_one_and_icons_are_not_read_for_a_launch()
 {
    let source = normalized(include_str!("quick_actions_apps.rs"));
    let launch = source
        .split("async fn launch(app: AppHandle, target: QuickActionsApp)")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert!(launch.contains("Source::Catalog | Source::Private =>"));
    assert!(launch.contains("open_official_app"));
    // Reading the widget's apps for a launch asks for no pictures, as for local icons.
    assert!(source.contains("quick_actions_catalog(app.clone(), &hub, with_local_icons)"));
}
