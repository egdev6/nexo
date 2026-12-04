use super::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use tauri_plugin_global_shortcut::ShortcutState::{Pressed, Released};

fn binding(shortcut: &str, mode: Mode) -> Binding {
    Binding {
        shortcut: shortcut.parse().unwrap(),
        mode,
    }
}

#[test]
fn centers_in_physical_pixels_on_the_cursor_monitor() {
    let area = WorkArea {
        x: -1920,
        y: 40,
        width: 1920,
        height: 1040,
    };
    assert_eq!(
        widget_bounds(
            &area,
            PhysicalPosition::new(-960.0, 620.0),
            LogicalSize::new(760.0, 520.0),
            1.5,
            100,
        ),
        (
            PhysicalPosition::new(-1530, 230),
            PhysicalSize::new(1140, 780)
        )
    );
}

#[test]
fn clamps_to_the_work_area_not_the_full_monitor() {
    let area = WorkArea {
        x: -1920,
        y: 40,
        width: 1920,
        height: 1040,
    };
    let size = LogicalSize::new(760.0, 520.0);
    for (cursor, expected) in [
        ((-1920.0, 10.0), (-1920, 40)),
        ((-1.0, 1079.0), (-760, 560)),
    ] {
        assert_eq!(
            widget_bounds(
                &area,
                PhysicalPosition::new(cursor.0, cursor.1),
                size,
                1.0,
                100,
            ),
            (
                PhysicalPosition::new(expected.0, expected.1),
                PhysicalSize::new(760, 520)
            )
        );
    }
}

#[test]
fn fits_small_work_areas_and_falls_back_to_unit_scale() {
    let area = WorkArea {
        x: 100,
        y: -50,
        width: 600,
        height: 400,
    };
    let size = LogicalSize::new(760.0, 520.0);
    let cursor = PhysicalPosition::new(500.0, 260.0);
    assert_eq!(
        widget_bounds(&area, cursor, size, 2.0, 100),
        (PhysicalPosition::new(100, -50), PhysicalSize::new(600, 400))
    );
    let area = WorkArea {
        width: 900,
        height: 700,
        ..area
    };
    assert_eq!(
        widget_bounds(&area, cursor, size, f64::NAN, 100),
        (PhysicalPosition::new(120, 0), PhysicalSize::new(760, 520))
    );
}

#[test]
fn quick_actions_geometry_combines_widget_scale_and_monitor_dpi_before_positioning() {
    let area = WorkArea {
        x: -1920,
        y: 40,
        width: 1920,
        height: 1040,
    };
    let size = LogicalSize::new(760.0, 520.0);
    assert_eq!(
        widget_bounds(&area, PhysicalPosition::new(-960.0, 620.0), size, 1.5, 75),
        (
            PhysicalPosition::new(-1388, 328),
            PhysicalSize::new(855, 585)
        )
    );
    assert_eq!(
        widget_bounds(&area, PhysicalPosition::new(-1.0, 1079.0), size, 1.25, 150),
        (
            PhysicalPosition::new(-1425, 105),
            PhysicalSize::new(1425, 975)
        )
    );
}

#[test]
fn quick_actions_opened_serializes_saved_preferences_and_preserves_order() {
    let settings = config::Settings {
        accent: "#123456".into(),
        language: "en".into(),
        opacity: 63,
        blur: 17,
        quick_actions_scale: 85,
        quick_actions_apps: vec![
            config::QuickActionsApp {
                id: "quorb".into(),
                enabled: true,
                disabled_actions: vec!["capture".into()],
            },
            config::QuickActionsApp {
                id: "cadencia".into(),
                enabled: false,
                disabled_actions: vec![],
            },
        ],
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(Opened::new(Mode::Hold, settings, 7)).unwrap(),
        serde_json::json!({
            "mode": "hold", "accent": "#123456", "language": "en", "scale": 85,
            "opacity": 63, "blur": 17, "generation": 7,
            "apps": [
                {"id": "quorb", "enabled": true, "disabledActions": ["capture"]},
                {"id": "cadencia", "enabled": false, "disabledActions": []}
            ]
        })
    );
}

#[test]
fn parses_tauri_accelerators_and_treats_the_empty_setting_as_unbound() {
    assert_eq!(Binding::parse("", "press"), Ok(None));
    let expected = binding("Ctrl+Alt+Space", Mode::Hold);
    assert_eq!(Binding::parse("Ctrl+Alt+Space", "hold"), Ok(Some(expected)));
    let max = format!("Ctrl+Alt+{}Space", " ".repeat(50));
    assert_eq!(max.len(), 64);
    assert_eq!(Binding::parse(&max, "hold"), Ok(Some(expected)));
    assert_eq!(
        Binding::parse(&format!("{max} "), "hold"),
        Err("nexo.quickActions.invalid")
    );
}

#[test]
fn rejects_bad_accelerators_and_modes() {
    for shortcut in [
        " ",
        "Ctrl+Alt+",
        "Ctrl+Shift",
        "Ctrl+InvalidKey",
        "Space+Alt",
    ] {
        assert_eq!(
            Binding::parse(shortcut, "press"),
            Err("nexo.quickActions.invalid")
        );
    }
    assert_eq!(
        Binding::parse("Ctrl+Alt+Space", "toggle"),
        Err("nexo.quickActions.invalid")
    );
}

#[test]
fn commands_are_scoped_to_the_window_that_uses_them() {
    assert_eq!(authorize("main", "main"), Ok(()));
    assert_eq!(authorize("main", LABEL), Err("Ventana no autorizada"));
    assert_eq!(authorize("main", "other"), Err("Ventana no autorizada"));
    assert_eq!(authorize(LABEL, LABEL), Ok(()));
    assert_eq!(authorize(LABEL, "main"), Err("Ventana no autorizada"));
    for command in [
        "registry_snapshot",
        "activate_connected_menu_item",
        "show_connected_app",
        "backdrop_available",
        "hide_quick_actions",
    ] {
        assert!(allows_invoke(LABEL, command), "{command}");
    }
    for command in [
        "apply_quick_actions",
        "save_settings",
        "close_connected_app",
    ] {
        assert!(!allows_invoke(LABEL, command), "{command}");
        assert!(allows_invoke("main", command), "{command}");
    }
}

#[test]
fn quick_actions_new_commands_are_restricted_to_the_contract_labels() {
    let cases = [
        ("quick_actions_apps", true, true),
        ("set_surface_clip", true, true),
        ("request_close_quick_actions", false, true),
        ("hide_quick_actions", false, true),
        ("launch_quick_actions_app", false, true),
        ("run_quick_action", false, true),
        ("open_quick_actions_settings", false, true),
    ];
    for (command, main, widget) in cases {
        for (label, allowed) in [("main", main), (LABEL, widget), ("other", false)] {
            assert_eq!(allows_invoke(label, command), allowed, "{label}: {command}");
        }
    }
}

#[test]
fn action_feedback_survives_the_apps_focus_change_once_and_only_in_its_opening() {
    let mut flow = CloseFlow::default();
    let previous = flow.opened();
    let generation = flow.opened();
    assert!(!flow.begin_action_feedback(previous));
    assert!(!flow.skip_action_blur());
    assert!(flow.begin_action_feedback(generation));
    assert!(flow.skip_action_blur());
    assert!(!flow.skip_action_blur());

    assert!(flow.begin_action_feedback(generation));
    let next = flow.opened();
    assert_ne!(generation, next);
    assert!(!flow.skip_action_blur());
}

#[test]
fn press_toggles_and_hold_releases_only_a_visible_widget_for_the_active_binding() {
    let press = binding("Ctrl+Alt+Space", Mode::Press);
    let hold = Binding {
        mode: Mode::Hold,
        ..press
    };
    assert_eq!(
        press.gesture(press.shortcut, Pressed, false),
        Some(Gesture::Open(Mode::Press))
    );
    assert_eq!(
        press.gesture(press.shortcut, Pressed, true),
        Some(Gesture::Hide)
    );
    assert_eq!(press.gesture(press.shortcut, Released, true), None);
    assert_eq!(
        hold.gesture(hold.shortcut, Pressed, false),
        Some(Gesture::Open(Mode::Hold))
    );
    assert_eq!(hold.gesture(hold.shortcut, Pressed, true), None);
    assert_eq!(
        hold.gesture(hold.shortcut, Released, true),
        Some(Gesture::Release)
    );
    assert_eq!(hold.gesture(hold.shortcut, Released, false), None);
    let obsolete = binding("Ctrl+Alt+K", Mode::Hold);
    assert_eq!(hold.gesture(obsolete.shortcut, Released, true), None);
}

#[derive(Default)]
struct Registrar {
    live: HashSet<Shortcut>,
    calls: Vec<(&'static str, Shortcut)>,
    taken: Option<Shortcut>,
    cannot_remove: Option<Shortcut>,
}

impl Registrar {
    fn register(&mut self, shortcut: Shortcut) -> Result<(), &'static str> {
        self.calls.push(("register", shortcut));
        if self.taken == Some(shortcut) || !self.live.insert(shortcut) {
            return Err("nexo.quickActions.taken");
        }
        Ok(())
    }

    fn unregister(&mut self, shortcut: Shortcut) -> Result<(), &'static str> {
        self.calls.push(("unregister", shortcut));
        if self.cannot_remove == Some(shortcut) || !self.live.remove(&shortcut) {
            return Err("nexo.quickActions.taken");
        }
        Ok(())
    }
}

fn apply(
    registrar: &RefCell<Registrar>,
    current: &mut Option<Binding>,
    next: Option<Binding>,
) -> Result<(), &'static str> {
    replace(
        current,
        next,
        |shortcut| registrar.borrow_mut().register(shortcut),
        |shortcut| registrar.borrow_mut().unregister(shortcut),
    )
}

#[test]
fn registers_only_the_selected_shortcut_and_can_rebind_or_clear_it() {
    let registrar = RefCell::new(Registrar::default());
    let mut current = None;
    let first = binding("Ctrl+Alt+Space", Mode::Press);
    let second = binding("Ctrl+Alt+K", Mode::Hold);

    assert_eq!(apply(&registrar, &mut current, None), Ok(()));
    assert!(registrar.borrow().calls.is_empty());
    assert_eq!(apply(&registrar, &mut current, Some(first)), Ok(()));
    assert_eq!(registrar.borrow().live, HashSet::from([first.shortcut]));

    let hold = Binding {
        mode: Mode::Hold,
        ..first
    };
    assert_eq!(apply(&registrar, &mut current, Some(hold)), Ok(()));
    assert_eq!(current, Some(hold));
    assert_eq!(registrar.borrow().calls, [("register", first.shortcut)]);

    assert_eq!(apply(&registrar, &mut current, Some(second)), Ok(()));
    assert_eq!(current, Some(second));
    assert_eq!(registrar.borrow().live, HashSet::from([second.shortcut]));
    assert_eq!(apply(&registrar, &mut current, None), Ok(()));
    assert_eq!(current, None);
    assert!(registrar.borrow().live.is_empty());
    assert_eq!(
        registrar.borrow().calls,
        [
            ("register", first.shortcut),
            ("register", second.shortcut),
            ("unregister", first.shortcut),
            ("unregister", second.shortcut)
        ]
    );
}

#[test]
fn leaves_the_active_binding_in_place_when_the_replacement_is_taken() {
    let first = binding("Ctrl+Alt+Space", Mode::Press);
    let second = binding("Ctrl+Alt+K", Mode::Hold);
    let registrar = RefCell::new(Registrar {
        live: HashSet::from([first.shortcut]),
        taken: Some(second.shortcut),
        ..Registrar::default()
    });
    let mut current = Some(first);

    assert_eq!(
        apply(&registrar, &mut current, Some(second)),
        Err("nexo.quickActions.taken")
    );
    assert_eq!(current, Some(first));
    assert_eq!(registrar.borrow().live, HashSet::from([first.shortcut]));
    assert_eq!(registrar.borrow().calls, [("register", second.shortcut)]);
}

#[test]
fn rolls_back_the_new_registration_if_removing_the_old_one_fails() {
    let first = binding("Ctrl+Alt+Space", Mode::Press);
    let second = binding("Ctrl+Alt+K", Mode::Hold);
    let registrar = RefCell::new(Registrar {
        live: HashSet::from([first.shortcut]),
        cannot_remove: Some(first.shortcut),
        ..Registrar::default()
    });
    let mut current = Some(first);

    assert_eq!(
        apply(&registrar, &mut current, Some(second)),
        Err("nexo.quickActions.taken")
    );
    assert_eq!(current, Some(first));
    assert_eq!(registrar.borrow().live, HashSet::from([first.shortcut]));
    assert_eq!(
        registrar.borrow().calls,
        [
            ("register", second.shortcut),
            ("unregister", first.shortcut),
            ("unregister", second.shortcut)
        ]
    );
}

#[test]
fn close_request_emits_once_and_waits_for_a_matching_acknowledgement() {
    let mut flow = CloseFlow::default();
    let generation = flow.opened();
    let events = RefCell::new(Vec::new());
    let emit = |id| {
        assert_eq!(id, generation);
        events.borrow_mut().push("closing");
        Ok::<_, &str>(())
    };
    let schedule = |id, delay| {
        assert_eq!(id, generation);
        assert_eq!(delay, Duration::from_millis(600));
        events.borrow_mut().push("watchdog");
    };
    let hide = || {
        events.borrow_mut().push("hide");
        Ok::<_, &str>(())
    };

    assert!(flow.allows_clip(generation));
    assert_eq!(flow.finish(generation, hide), Ok(None));
    assert_eq!(flow.request(generation, false, emit, schedule), Ok(()));
    assert_eq!(flow.request(generation, false, emit, schedule), Ok(()));
    assert!(!flow.allows_clip(generation));
    assert_eq!(flow.finish(generation - 1, hide), Ok(None));
    assert_eq!(*events.borrow(), ["watchdog", "closing"]);
    assert_eq!(flow.finish(generation, hide), Ok(Some(false)));
    assert_eq!(flow.finish(generation, hide), Ok(None));
    assert_eq!(*events.borrow(), ["watchdog", "closing", "hide"]);
}

#[test]
fn timeout_hides_even_without_a_renderer_and_cannot_hide_a_later_opening() {
    let mut flow = CloseFlow::default();
    let first = flow.opened();
    let timer = Cell::new(None);
    let hides = Cell::new(0);
    let hide = || {
        hides.set(hides.get() + 1);
        Ok::<_, &str>(())
    };
    assert_eq!(
        flow.request(
            first,
            true,
            |_| Err("renderer unavailable"),
            |id, delay| timer.set(Some((id, delay))),
        ),
        Err("renderer unavailable")
    );
    let (timeout_generation, delay) = timer.get().unwrap();
    assert_eq!(delay, Duration::from_millis(600));
    assert_eq!(hides.get(), 0);
    // The real watchdog calls exactly the same completion path as the renderer.
    assert_eq!(flow.finish(timeout_generation, hide), Ok(Some(true)));
    assert_eq!(hides.get(), 1);
    let second = flow.opened();
    assert_ne!(second, first);
    assert!(!flow.allows_clip(first));
    assert!(flow.allows_clip(second));
    assert_eq!(
        flow.request(
            first,
            false,
            |_| panic!("stale request emitted"),
            |_, _| panic!("stale watchdog")
        ),
        Ok::<_, &str>(())
    );
    assert_eq!(flow.finish(timeout_generation, hide), Ok(None));
    assert_eq!(hides.get(), 1);
}

#[test]
fn only_the_widget_requests_close_on_focus_loss() {
    use tauri::WindowEvent::Focused;

    for (label, event, hidden) in [
        (LABEL, Focused(false), true),
        (LABEL, Focused(true), false),
        ("main", Focused(false), false),
        ("other", Focused(false), false),
    ] {
        let called = Cell::new(false);
        assert_eq!(
            crate::handle_window_event(
                label,
                &event,
                || panic!("focus change must not prevent a close"),
                || {
                    called.set(true);
                    Ok::<_, ()>(())
                },
            ),
            Ok(())
        );
        assert_eq!(called.get(), hidden, "{label}");
    }
}

#[test]
fn closing_the_widget_requests_exit_without_destroying_it() {
    let operations = RefCell::new(Vec::new());
    assert_eq!(
        crate::handle_close_request(
            LABEL,
            || operations.borrow_mut().push("prevent"),
            || {
                operations.borrow_mut().push("request close");
                Ok::<_, ()>(())
            }
        ),
        Ok(())
    );
    assert_eq!(*operations.borrow(), ["prevent", "request close"]);
}

#[test]
fn accepts_every_accelerator_the_settings_recorder_can_produce() {
    for shortcut in [
        "Ctrl+Alt+Space",
        "Ctrl+Shift+A",
        "Alt+1",
        "Ctrl+Numpad0",
        "Ctrl+NumpadAdd",
        "Ctrl+NumpadEnter",
        "Ctrl+NumpadDecimal",
        "Ctrl+NumpadDivide",
        "Ctrl+NumpadMultiply",
        "Ctrl+NumpadSubtract",
        "Ctrl+NumpadEqual",
        "Ctrl+Backquote",
        "Ctrl+Backslash",
        "Ctrl+BracketLeft",
        "Ctrl+BracketRight",
        "Ctrl+Comma",
        "Ctrl+Equal",
        "Ctrl+Minus",
        "Ctrl+Period",
        "Ctrl+Quote",
        "Ctrl+Semicolon",
        "Ctrl+Slash",
        "Ctrl+ArrowDown",
        "Ctrl+ArrowLeft",
        "Ctrl+ArrowRight",
        "Ctrl+ArrowUp",
        "Ctrl+Backspace",
        "Ctrl+Delete",
        "Ctrl+End",
        "Ctrl+Enter",
        "Ctrl+Home",
        "Ctrl+Insert",
        "Ctrl+PageDown",
        "Ctrl+PageUp",
        "Ctrl+Pause",
        "Ctrl+PrintScreen",
        "Ctrl+Tab",
        "Ctrl+F1",
        "Ctrl+F24",
        "Super+K",
        "Ctrl+Alt+Shift+Super+Z",
        "Shift+9",
    ] {
        assert!(
            matches!(Binding::parse(shortcut, "press"), Ok(Some(_))),
            "{shortcut}"
        );
    }
}
