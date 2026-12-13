//! Generates and checks the published capability contract (`capabilities.json` at the repository
//! root, format `nexo.capabilities/v1` of the common EGDEV schema in egdev6/kede).
//!
//! IPC message types come from `nexo_protocol::Message`, catalog versions from the catalog JSON
//! Schemas, hub actions from `generate_handler!` in `lib.rs`, private catalog tool commands from
//! its usage text, and capture screens from `escenarios/manifest.json`. Screen purposes come from
//! the manifest; for code-derived capabilities, [`PURPOSES`] must match the generated ids exactly.
//!
//! Regenerate the file with `NEXO_WRITE_CAPABILITIES=1 cargo test -p nexo-hub capabilities_contract`.
//! `commit` is provenance (the HEAD the file was generated from), so the check ignores its value
//! and only requires a Git SHA.

use std::collections::BTreeSet;

use nexo_protocol::{
    AppInfo, Capability, DEFAULT_HEARTBEAT_INTERVAL_MS, HEARTBEAT_INTERVAL_RANGE_MS,
    MAX_ACTION_RESULT_MESSAGE_CHARS, MAX_LINE_BYTES, MAX_MENU_GROUP_CHARS, MAX_MENU_ITEMS,
    MISSED_HEARTBEATS_LIMIT, Message, PROTOCOL_VERSION, QUIT_TIMEOUT_MS, QuitReason, RejectCode,
    VersionRange,
};
use serde_json::{Value, json};

const CONTRACT_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../capabilities.json");
const WRITE_ENV: &str = "NEXO_WRITE_CAPABILITIES";

/// Hand-written purpose of each capability, by `kind` and `id`.
#[rustfmt::skip]
const PURPOSES: &[(&str, &str, &str)] = &[
    // IPC protocol
    ("ipc_protocol", "nexo-ipc", "Local protocol between the Nexo hub and apps built with tauri-plugin-nexo: one named pipe per Windows user, newline-delimited JSON messages."),
    ("ipc_message", "hello", "Opens a connection and offers the protocol versions the app supports."),
    ("ipc_message", "register", "Identifies the app (catalog id, name, version) and declares its app capabilities."),
    ("ipc_message", "menu", "Replaces the actions the app shows in the hub's tray menu and widget."),
    ("ipc_message", "action_result", "Reports whether a menu action the hub triggered succeeded."),
    ("ipc_message", "heartbeat", "Liveness ping from the app at the interval the hub set."),
    ("ipc_message", "quit_result", "Accepts or refuses a quit request, with an optional reason."),
    ("ipc_message", "bye", "Announces a clean exit before the app closes the connection."),
    ("ipc_message", "welcome", "Accepts hello with the negotiated version, the unify state and the heartbeat interval."),
    ("ipc_message", "registered", "Accepts register and says whether action results are acknowledged."),
    ("ipc_message", "reject", "Refuses hello or register with a reason code; the app stays standalone."),
    ("ipc_message", "unified", "Tells the app to hide or show its own tray icon."),
    ("ipc_message", "show", "Asks the app to show its main window."),
    ("ipc_message", "action", "Triggers one of the app's menu actions."),
    ("ipc_message", "quit", "Asks the app to quit, by user request or before an update."),
    ("ipc_message", "heartbeat_ack", "Answers a heartbeat."),
    ("ipc_app_capability", "show", "The app can show its window when the hub sends show."),
    ("ipc_app_capability", "quit", "The app can be asked to quit and answers with quit_result."),
    ("ipc_app_capability", "menu", "The app publishes menu actions the hub can trigger."),
    ("ipc_app_capability", "action_result", "The app reports the outcome of each triggered action."),
    // Catalog
    ("catalog_schema", "catalog.v1", "Official catalog version 1, still accepted and normalized by the hub."),
    ("catalog_schema", "catalog.v2", "Official catalog version 2, still accepted and normalized by the hub."),
    ("catalog_schema", "catalog.v3", "Official catalog version 3, still accepted and normalized by the hub."),
    ("catalog_schema", "catalog.v4", "Official catalog version 4: apps, releases, signed installers and updater keys."),
    ("catalog_schema", "catalog.v5", "Official catalog version 5: version 4 plus optional app-scoped actions."),
    ("catalog_schema", "private_catalog.v5", "Private catalog profile of version 5, signed and served by a user-added private source."),
    ("cli_command", "nexo-private-catalog.check", "Validates a private catalog and lists its app and action ids."),
    ("cli_command", "nexo-private-catalog.sign", "Stamps generatedAt and signs a private catalog with the Tauri signer."),
    ("cli_command", "nexo-private-catalog.verify", "Checks a private catalog signature against a public key before publishing."),
    // Hub actions (Tauri commands)
    ("tauri_command", "app_version", "Returns the hub's version."),
    ("tauri_command", "self_update_check", "Checks whether a newer hub release is available."),
    ("tauri_command", "self_update_install", "Downloads and installs the newer hub release."),
    ("tauri_command", "backdrop_available", "Says whether the window backdrop effect is available."),
    ("tauri_command", "set_surface_clip", "Sets the clickable region of a hub surface."),
    ("tauri_command", "flyout_painted", "Signals that the flyout finished painting so it can be shown."),
    ("tauri_command", "flyout_motion_finished", "Signals that the flyout open or close animation finished."),
    ("tauri_command", "get_flyout_motion", "Returns the flyout's current animation."),
    ("tauri_command", "get_flyout_state", "Returns whether the flyout is open and where."),
    ("tauri_command", "hide_flyout", "Hides the flyout."),
    ("tauri_command", "platform_key", "Returns the platform key used to pick installers from the catalog."),
    ("tauri_command", "read_catalog_v4_cache", "Reads the cached official catalog."),
    ("tauri_command", "write_catalog_cache", "Caches the official catalog."),
    ("tauri_command", "get_settings", "Reads the hub settings."),
    ("tauri_command", "save_settings", "Saves the hub settings."),
    ("tauri_command", "recover_settings", "Resets unreadable settings to their defaults."),
    ("tauri_command", "quit_after_settings", "Quits the hub when settings cannot be recovered."),
    ("tauri_command", "apply_saved_language", "Applies the saved interface language."),
    ("tauri_command", "registry_snapshot", "Lists the apps connected over IPC and their menus."),
    ("tauri_command", "apply_quick_actions", "Applies the quick actions widget settings."),
    ("tauri_command", "request_close_quick_actions", "Asks to close the quick actions widget."),
    ("tauri_command", "hide_quick_actions", "Hides the quick actions widget."),
    ("tauri_command", "open_quick_actions_settings", "Opens the quick actions settings from the widget."),
    ("tauri_command", "quick_actions_apps", "Lists the apps and actions shown in the quick actions widget."),
    ("tauri_command", "launch_quick_actions_app", "Launches an app from the quick actions widget."),
    ("tauri_command", "run_quick_action", "Runs an app action from the quick actions widget."),
    ("tauri_command", "show_connected_app", "Shows the window of a connected app."),
    ("tauri_command", "installed_apps", "Detects which catalog apps are installed and their versions."),
    ("tauri_command", "open_official_app", "Launches an installed catalog app."),
    ("tauri_command", "close_official_app", "Closes a running catalog app."),
    ("tauri_command", "close_connected_app", "Asks a connected app to quit."),
    ("tauri_command", "activate_connected_menu_item", "Triggers a menu action of a connected app."),
    ("tauri_command", "open_external", "Opens an allowed external link in the default browser."),
    ("tauri_command", "install_app", "Installs a catalog app from its signed installer."),
    ("tauri_command", "update_app", "Updates an installed catalog app."),
    ("tauri_command", "cancel_install", "Cancels a running install or update."),
    ("tauri_command", "answer_force_close", "Answers whether to force-close an app that blocks its update."),
    ("tauri_command", "local_apps_list", "Lists the local apps the user added."),
    ("tauri_command", "local_app_pick_executable", "Opens a file picker for a local app's executable."),
    ("tauri_command", "local_app_pick_icon_file", "Opens a file picker for a local app's icon."),
    ("tauri_command", "local_app_cancel_selection", "Cancels a pending local app file selection."),
    ("tauri_command", "local_app_create", "Adds a local app."),
    ("tauri_command", "local_app_update", "Edits a local app."),
    ("tauri_command", "local_app_remove", "Removes a local app."),
    ("tauri_command", "local_app_repair", "Points a local app with a missing executable at a new one."),
    ("tauri_command", "local_app_pick_icon", "Sets a local app's icon from the picked file."),
    ("tauri_command", "local_app_icon", "Returns a local app's icon."),
    ("tauri_command", "local_app_open", "Launches a local app."),
    ("tauri_command", "private_source_pick_file", "Opens a file picker for a private source's public key."),
    ("tauri_command", "private_source_check", "Fetches and verifies a private source without storing it."),
    ("tauri_command", "private_source_confirm", "Stores a checked private source or its new key."),
    ("tauri_command", "private_source_list", "Lists the private sources."),
    ("tauri_command", "private_source_refresh", "Fetches a private source's catalog again."),
    ("tauri_command", "private_source_remove", "Removes a private source."),
    ("tauri_command", "private_app_image", "Returns a validated picture of a private catalog app."),
    ("tauri_command", "private_catalog_apps", "Lists the apps of all private sources."),
    ("tauri_command", "hub_only_exit", "Quits the hub while leaving connected apps running."),
];

/// One sample of every message with its direction. The `match` has no wildcard arm, so a new
/// message type in `nexo-protocol` breaks the build here until it is added to the contract.
fn messages() -> Vec<(&'static str, Message)> {
    let range = VersionRange { min: 1, max: 1 };
    let samples = vec![
        Message::Hello { protocol: range },
        Message::Register {
            app: AppInfo {
                id: "app".into(),
                name: "App".into(),
                version: "1.0.0".into(),
            },
            capabilities: Vec::new(),
        },
        Message::Menu { items: Vec::new() },
        Message::ActionResult {
            item_id: "item".into(),
            ok: true,
            message: None,
        },
        Message::Heartbeat { seq: 0 },
        Message::QuitResult {
            id: 0,
            accepted: true,
            reason: None,
        },
        Message::Bye,
        Message::Welcome {
            protocol: 1,
            unified: true,
            heartbeat_interval_ms: DEFAULT_HEARTBEAT_INTERVAL_MS,
        },
        Message::Registered {
            action_result: false,
        },
        Message::Reject {
            code: RejectCode::InvalidMessage,
            hub_protocol: None,
        },
        Message::Unified { value: true },
        Message::Show,
        Message::Action {
            item_id: "item".into(),
        },
        Message::Quit {
            id: 0,
            reason: QuitReason::User,
        },
        Message::HeartbeatAck { seq: 0 },
    ];
    samples
        .into_iter()
        .map(|message| {
            let direction = match message {
                Message::Hello { .. }
                | Message::Register { .. }
                | Message::Menu { .. }
                | Message::ActionResult { .. }
                | Message::Heartbeat { .. }
                | Message::QuitResult { .. }
                | Message::Bye => "app_to_hub",
                Message::Welcome { .. }
                | Message::Registered { .. }
                | Message::Reject { .. }
                | Message::Unified { .. }
                | Message::Show
                | Message::Action { .. }
                | Message::Quit { .. }
                | Message::HeartbeatAck { .. } => "hub_to_app",
            };
            (direction, message)
        })
        .collect()
}

/// App capabilities; `Capability` is an open enum, so the known values are listed here and
/// checked against their wire names.
fn app_capabilities() -> Vec<String> {
    [
        Capability::Show,
        Capability::Quit,
        Capability::Menu,
        Capability::ActionResult,
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

/// A text file read at compile time, with CRLF turned into LF (Windows checkouts).
fn source(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Hub commands from the `generate_handler!` lists in `lib.rs`: `(name, on Windows, elsewhere)`.
fn tauri_commands() -> Vec<(String, bool, bool)> {
    let lib = source(include_str!("lib.rs"));
    let mut windows = BTreeSet::new();
    let mut other = BTreeSet::new();
    let mut rest = lib.as_str();
    while let Some(start) = rest.find("tauri::generate_handler![") {
        let before = &rest[..start];
        let list = &rest[start + "tauri::generate_handler![".len()..];
        let end = list.find(']').expect("generate_handler! list is closed");
        let target = if before
            .rfind("#[cfg(not(windows))]")
            .is_some_and(|at| before.rfind("#[cfg(windows)]").is_none_or(|w| at > w))
        {
            &mut other
        } else {
            &mut windows
        };
        for path in list[..end].split(',') {
            let path = path.trim();
            if !path.is_empty() {
                target.insert(path.rsplit("::").next().unwrap().to_owned());
            }
        }
        rest = &list[end..];
    }
    assert!(
        !windows.is_empty() && !other.is_empty(),
        "both handler lists are found"
    );
    windows
        .union(&other)
        .map(|name| (name.clone(), windows.contains(name), other.contains(name)))
        .collect()
}

/// Commands of the private catalog tool, from its usage text.
fn cli_commands() -> Vec<String> {
    source(include_str!(
        "../../../../crates/nexo-catalog/src/bin/nexo-private-catalog/main.rs"
    ))
    .lines()
    .filter_map(|line| line.trim().strip_prefix("nexo-private-catalog "))
    .map(|rest| rest.split_whitespace().next().unwrap().to_owned())
    .collect()
}

fn schema_versions() -> (Vec<u64>, u64) {
    let official: Value = serde_json::from_str(include_str!(
        "../../../../crates/nexo-catalog/catalog.schema.json"
    ))
    .unwrap();
    let private: Value = serde_json::from_str(include_str!(
        "../../../../crates/nexo-catalog/private-catalog.schema.json"
    ))
    .unwrap();
    let versions = official["properties"]["schemaVersion"]["enum"]
        .as_array()
        .expect("official schemaVersion enum")
        .iter()
        .map(|v| v.as_u64().unwrap())
        .collect();
    let private_version = private["properties"]["schemaVersion"]["const"]
        .as_u64()
        .expect("private schemaVersion const");
    (versions, private_version)
}

fn hub_version() -> String {
    let package: Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
    package["version"].as_str().unwrap().to_owned()
}

/// The capabilities derived from code, without purposes: `(kind, id, extra fields)`.
fn derived() -> Vec<(&'static str, String, Value)> {
    let mut out = vec![(
        "ipc_protocol",
        "nexo-ipc".to_owned(),
        json!({
            "props": {
                "version": PROTOCOL_VERSION,
                "transport": "windows_named_pipe",
                "pipe": nexo_protocol::pipe_name("<user-sid>"),
                "framing": "ndjson",
                "documentation": "docs/protocol.md",
            },
            "limits": {
                "maxLineBytes": MAX_LINE_BYTES,
                "defaultHeartbeatIntervalMs": DEFAULT_HEARTBEAT_INTERVAL_MS,
                "heartbeatIntervalMs": [HEARTBEAT_INTERVAL_RANGE_MS.start(), HEARTBEAT_INTERVAL_RANGE_MS.end()],
                "missedHeartbeatsLimit": MISSED_HEARTBEATS_LIMIT,
                "quitTimeoutMs": QUIT_TIMEOUT_MS,
                "maxMenuItems": MAX_MENU_ITEMS,
                "maxMenuGroupChars": MAX_MENU_GROUP_CHARS,
                "maxActionResultMessageChars": MAX_ACTION_RESULT_MESSAGE_CHARS,
            },
        }),
    )];
    for (direction, message) in messages() {
        let wire = serde_json::to_value(&message).unwrap();
        let id = wire["type"].as_str().unwrap().to_owned();
        out.push((
            "ipc_message",
            id,
            json!({ "props": { "direction": direction } }),
        ));
    }
    for capability in app_capabilities() {
        out.push(("ipc_app_capability", capability, json!({})));
    }
    let (versions, private_version) = schema_versions();
    for version in versions {
        out.push((
            "catalog_schema",
            format!("catalog.v{version}"),
            json!({ "props": { "schemaVersion": version, "schema": "crates/nexo-catalog/catalog.schema.json" } }),
        ));
    }
    out.push((
        "catalog_schema",
        format!("private_catalog.v{private_version}"),
        json!({ "props": { "schemaVersion": private_version, "schema": "crates/nexo-catalog/private-catalog.schema.json" } }),
    ));
    for command in cli_commands() {
        out.push((
            "cli_command",
            format!("nexo-private-catalog.{command}"),
            json!({}),
        ));
    }
    for (name, on_windows, elsewhere) in tauri_commands() {
        let mut platforms = Vec::new();
        if on_windows {
            platforms.push("windows");
        }
        if elsewhere {
            platforms.push("other");
        }
        let windows: Vec<&str> = ["main", crate::quick_actions::LABEL]
            .into_iter()
            .filter(|label| crate::quick_actions::authorize_invoke(label, &name).is_ok())
            .collect();
        out.push((
            "tauri_command",
            name,
            json!({ "props": { "platforms": platforms, "windows": windows } }),
        ));
    }
    out
}

fn capability_entry(kind: &str, id: &str, purpose: &str, extra: Value) -> Value {
    let mut entry = json!({ "id": id, "kind": kind, "purpose": purpose, "status": "stable" });
    if let Value::Object(fields) = extra {
        entry.as_object_mut().unwrap().extend(fields);
    }
    entry
}

fn capture_scenarios(version: &str) -> Vec<Value> {
    let manifest: Value =
        serde_json::from_str(include_str!("../../../../escenarios/manifest.json"))
            .expect("capture manifest is JSON");
    assert_eq!(
        manifest["version"].as_str(),
        Some(version),
        "capture manifest version must match the hub version"
    );
    let mut screens: Vec<_> = manifest["pantallas"]
        .as_object()
        .expect("capture manifest has screens")
        .iter()
        .collect();
    screens.sort_unstable_by(|(left, _), (right, _)| left.cmp(right));
    screens
        .into_iter()
        .map(|(id, screen)| {
            let purpose = screen["uso"].as_str().expect("capture screen has a purpose");
            // Fixed browser viewports used in escenarios/scenarios.mjs (not the cropped size).
            let (width, height) = match id.split_once('.') {
                Some(("ajustes", _)) => (520, 2600),
                Some(("widget", _)) => (760, 520),
                _ => panic!("unknown capture viewport for {id}"),
            };
            capability_entry(
                "scenario",
                id,
                purpose,
                json!({ "limits": { "mode": "web", "viewport": { "width": width, "height": height } } }),
            )
        })
        .collect()
}

/// The full contract, with `commit` supplied by the caller.
fn generate(commit: &str) -> Value {
    let derived = derived();
    let derived_keys: BTreeSet<(&str, &str)> =
        derived.iter().map(|(k, id, _)| (*k, id.as_str())).collect();
    let purpose_keys: BTreeSet<(&str, &str)> =
        PURPOSES.iter().map(|(k, id, _)| (*k, *id)).collect();
    let missing: Vec<_> = derived_keys.difference(&purpose_keys).collect();
    let stale: Vec<_> = purpose_keys.difference(&derived_keys).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "PURPOSES out of sync with code; missing purpose: {missing:?}; no longer in code: {stale:?}"
    );
    assert_eq!(
        PURPOSES.len(),
        purpose_keys.len(),
        "duplicate PURPOSES entry"
    );
    let version = hub_version();
    let capabilities: Vec<Value> = derived
        .into_iter()
        .map(|(kind, id, extra)| {
            let purpose = PURPOSES
                .iter()
                .find(|(k, i, _)| *k == kind && *i == id)
                .map(|(_, _, p)| *p)
                .unwrap();
            capability_entry(kind, &id, purpose, extra)
        })
        .chain(capture_scenarios(&version))
        .collect();
    json!({
        "$schema": "https://raw.githubusercontent.com/egdev6/kede/main/schema/capabilities.v1.schema.json",
        "format": "nexo.capabilities/v1",
        "app": "Nexo",
        "version": version,
        "commit": commit,
        "capabilities": capabilities,
    })
}

fn is_commit(value: &str) -> bool {
    (7..=40).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn head_commit() -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "--verify", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()?;
    let sha = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && is_commit(&sha)).then_some(sha)
}

fn committed() -> Option<Value> {
    let text = std::fs::read_to_string(CONTRACT_PATH).ok()?;
    serde_json::from_str(&text).ok()
}

#[test]
fn capabilities_contract_matches_code() {
    let committed = committed();
    let committed_commit = committed
        .as_ref()
        .and_then(|c| c["commit"].as_str())
        .map(str::to_owned);
    if std::env::var_os(WRITE_ENV).is_some() {
        let commit = head_commit()
            .or(committed_commit)
            .expect("a Git checkout or an existing contract supplies the commit");
        let text = serde_json::to_string_pretty(&generate(&commit)).unwrap() + "\n";
        std::fs::write(CONTRACT_PATH, text).expect("capabilities.json is writable");
        return;
    }
    let committed = committed.unwrap_or_else(|| {
        panic!("capabilities.json is missing or not JSON; run {WRITE_ENV}=1 cargo test -p nexo-hub capabilities_contract")
    });
    let commit = committed_commit.expect("capabilities.json has a string commit");
    assert!(
        is_commit(&commit),
        "commit must be a Git SHA (7 to 40 hex digits): {commit}"
    );
    assert!(
        generate(&commit) == committed,
        "capabilities.json is out of date; run {WRITE_ENV}=1 cargo test -p nexo-hub capabilities_contract"
    );
}

#[test]
fn every_message_type_and_app_capability_is_a_known_wire_name() {
    for (_, message) in messages() {
        let line = nexo_protocol::encode(PROTOCOL_VERSION, &message).unwrap();
        assert!(
            nexo_protocol::decode(line.trim_end(), PROTOCOL_VERSION).is_ok(),
            "{line}"
        );
    }
    let types: BTreeSet<String> = messages()
        .iter()
        .map(|(_, m)| {
            serde_json::to_value(m).unwrap()["type"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(types.len(), 15, "one sample per message type");
    for capability in app_capabilities() {
        assert!(
            !matches!(Capability::from(capability.clone()), Capability::Other(_)),
            "{capability}"
        );
    }
}

#[test]
fn handler_lists_are_parsed_by_platform() {
    let commands = tauri_commands();
    let find = |name: &str| commands.iter().find(|(n, _, _)| n == name).cloned();
    assert_eq!(
        find("installed_apps"),
        Some(("installed_apps".into(), true, true))
    );
    assert_eq!(
        find("local_app_open"),
        Some(("local_app_open".into(), true, false))
    );
    assert_eq!(cli_commands(), ["check", "sign", "verify"]);
}
