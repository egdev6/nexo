use super::*;
use crate::quick_actions::{LABEL, authorize_invoke};

/// Every command of this module, by the name the webview invokes.
const COMMANDS: [&str; 8] = [
    "private_source_pick_file",
    "private_source_check",
    "private_source_confirm",
    "private_source_list",
    "private_source_refresh",
    "private_source_remove",
    "private_app_image",
    "private_catalog_apps",
];

#[test]
fn only_the_main_window_is_authorized() {
    assert_eq!(authorize("main"), Ok(()));
    for label in [
        LABEL,
        "quick-actions",
        "other",
        "",
        "Main",
        "main ",
        "main\0",
        "widget",
    ] {
        assert_eq!(authorize(label), Err(REFUSED.to_owned()), "{label:?}");
    }
    assert_eq!(REFUSED, "nexo.privateSource.refused");
}

#[test]
fn the_widget_window_is_denied_every_command_before_it_runs() {
    for command in COMMANDS {
        assert!(authorize_invoke(LABEL, command).is_err(), "{command}");
        assert!(authorize_invoke("main", command).is_ok(), "{command}");
    }
}

/// A Rust source read with `include_str!`, with CRLF turned into LF: a Windows checkout with
/// `core.autocrlf` (as on the CI runner) has CRLF line endings, which these text checks must not see.
fn source(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// The source of the commands, split at each `#[tauri::command]`.
fn command_bodies() -> Vec<String> {
    source(include_str!("commands.rs"))
        .split("#[tauri::command]")
        .skip(1)
        .map(|segment| segment.split("#[cfg(test)]").next().unwrap().to_owned())
        .collect()
}

#[test]
fn every_command_reaches_private_sources_only_through_the_context_that_checks_the_window() {
    let bodies = command_bodies();
    assert_eq!(bodies.len(), COMMANDS.len());
    for (body, name) in bodies.iter().zip(COMMANDS) {
        assert!(
            body.contains(&format!("fn {name}(")),
            "{name} is out of order or renamed"
        );
        // The first thing a command does is build its context, which authorizes.
        let first_statement = body.split("{\n").nth(1).unwrap().trim_start();
        assert!(
            first_statement.starts_with("let context = Context::new(&app, &window, &state)?;"),
            "{name} does not begin by authorizing"
        );
    }
    // And the context authorizes before it touches anything.
    let source = source(include_str!("commands.rs"));
    let constructor = source
        .split("fn new(\n        app: &AppHandle,")
        .nth(1)
        .unwrap();
    assert!(constructor.contains("authorize(window.label())?;"));
    assert!(
        constructor.find("authorize(window.label())?;").unwrap()
            < constructor.find("app_data_dir").unwrap()
    );
}

#[test]
fn the_webview_sends_ids_tokens_and_text_but_never_a_path_a_cache_location_or_bytes() {
    // The parameters a command may declare. A path, a cache location or raw catalog or signature
    // bytes are none of them, so a new command that asks for one fails here.
    const ALLOWED: [&str; 10] = [
        "app: AppHandle",
        "window: WebviewWindow",
        "state: State<'_, PrivateSources>",
        "kind: PickKind",
        "request: CheckRequest",
        "token: String",
        "label: Option<String>",
        "id: Option<String>",
        "app_id: String",
        "kind: images::Kind",
    ];
    for body in command_bodies() {
        let signature = body
            .split(") -> ")
            .next()
            .unwrap()
            .split_once("(\n")
            .unwrap()
            .1;
        for parameter in signature
            .lines()
            .map(|line| line.trim().trim_end_matches(','))
        {
            assert!(
                ALLOWED.contains(&parameter) || parameter == "id: String",
                "unexpected parameter `{parameter}`"
            );
        }
    }
    assert_eq!(
        serde_json::from_str::<images::Kind>("\"icon\"").unwrap(),
        images::Kind::Icon
    );
    assert_eq!(
        serde_json::from_str::<images::Kind>("\"art\"").unwrap(),
        images::Kind::Art
    );
    for bad in ["\"Icon\"", "\"banner\"", "\"\"", "0", "null"] {
        assert!(serde_json::from_str::<images::Kind>(bad).is_err(), "{bad}");
    }
    assert_eq!(
        serde_json::from_str::<PickKind>("\"catalog\"").unwrap(),
        PickKind::Catalog
    );
    assert_eq!(
        serde_json::from_str::<PickKind>("\"key\"").unwrap(),
        PickKind::Key
    );
    for bad in ["\"path\"", "\"Catalog\"", "\"\"", "1", "null"] {
        assert!(serde_json::from_str::<PickKind>(bad).is_err(), "{bad}");
    }
}

#[test]
fn every_command_is_registered_in_the_windows_handler_and_none_is_exposed_to_the_widget() {
    let lib = source(include_str!("../lib.rs"));
    for command in COMMANDS {
        let registered = format!("private_sources::commands::{command}");
        assert_eq!(lib.matches(&registered).count(), 1, "{command}");
    }
    // The state the commands read is managed by the app.
    assert!(lib.contains("private_sources::commands::PrivateSources::new()"));
    // Nothing for the widget: it is not in its capability file either.
    let widget = include_str!("../../capabilities/quick-actions.json");
    assert!(!widget.contains("private_source"));
    let main = include_str!("../../capabilities/main.json");
    assert!(!main.contains("private_source"));
}

#[test]
fn the_content_security_policy_is_unchanged() {
    // Pictures reach the webview as data URLs, which `img-src` already allows, and the webview
    // never requests a private source's URLs: private sources need no new origin (section 4).
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    assert_eq!(
        config["app"]["security"]["csp"],
        "default-src 'self'; style-src 'self'; img-src 'self' data: https://egdev6.github.io; \
         connect-src ipc: http://ipc.localhost https://egdev6.github.io"
    );
}

#[test]
fn the_background_task_cannot_reach_the_picture_sync_without_its_guard() {
    // `images::sync` needs a guard. The only caller outside tests is `service::sync_images`, which
    // supplies the one that checks the source is still stored as planned and that the work is the
    // newest: the commands go through it and never call the sync themselves.
    let commands = source(include_str!("commands.rs"));
    let commands = commands.split("#[cfg(test)]").next().unwrap();
    assert!(!commands.contains("images::sync("));
    assert!(commands.contains("service::sync_images("));
    let service = source(include_str!("service.rs"));
    let service = service.split("#[cfg(test)]").next().unwrap();
    assert_eq!(service.matches("images::sync(").count(), 1);
    for other in ["cache.rs", "verify.rs", "fetch.rs", "entry.rs", "state.rs"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/private_sources")
            .join(other);
        let text = std::fs::read_to_string(path).unwrap();
        assert!(!text.contains("images::sync("), "{other}");
    }
}

#[test]
fn the_change_event_is_the_documented_one() {
    assert_eq!(CHANGED_EVENT, "private-sources-changed");
}

#[cfg(not(windows))]
#[test]
fn without_the_windows_dialog_and_disk_file_sources_are_refused_and_the_dialog_fails() {
    use crate::private_sources::files::{ReadError, SourceFiles};
    use crate::private_sources::system::pick_path;
    assert_eq!(
        pick_path(0, PickKind::Catalog),
        Err("nexo.privateSource.dialogFailed".to_owned())
    );
    assert_eq!(SystemFiles.read("C:\\a.json", 10), Err(ReadError::Refused));
}

#[test]
fn the_private_catalog_command_only_reads_through_the_service_and_never_writes_or_fetches() {
    // Normalized: a checkout on Windows may convert line endings.
    let source = include_str!("commands.rs").replace("\r\n", "\n");
    let body = command_bodies()
        .into_iter()
        .find(|body| body.contains("fn private_catalog_apps("))
        .unwrap()
        .replace("\r\n", "\n");
    assert!(body.contains("service::catalog_apps("));
    for effect in [
        "service::refresh",
        "service::confirm",
        "service::remove",
        "service::check",
        "start_images",
        "notify(",
        "pick_path",
    ] {
        assert!(!body.contains(effect), "a read must not use `{effect}`");
    }
    // It answers with the projection and nothing else: no row, no path, no raw bytes.
    assert!(body.contains("-> Result<Vec<SourceCatalog>, String>"));
    assert!(source.contains("SourceCatalog,"));
}

#[test]
fn the_main_window_reads_the_private_catalog_and_the_widget_cannot() {
    // The invoke guard denies the widget before the command runs...
    assert!(authorize_invoke("main", "private_catalog_apps").is_ok());
    assert!(authorize_invoke(LABEL, "private_catalog_apps").is_err());
    // ...and the command still checks the window label itself, so no other window reads it.
    assert_eq!(authorize("main"), Ok(()));
    for label in [LABEL, "quick-actions", "other", ""] {
        assert_eq!(authorize(label), Err(REFUSED.to_owned()), "{label:?}");
    }
}
