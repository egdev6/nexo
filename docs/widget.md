# Quick-actions widget

The quick-actions widget is a secondary window of the hub, not a separate app. It opens next to the
mouse cursor and shows the apps the user has added in a ring, with the selected app's actions in a list
beside the ring. Designs: `design/nexo-widget/` (03 is the chosen direction, 04 configuration, 05 motion).
Implementation: #76. Protocol follow-up: #75.

## Interaction

### Invocation and dismissal

- **Shortcut**: a global shortcut the user records in **Settings › Widget**. There is no default; nothing
  is registered until the user records one. If another program owns the combination, Settings shows an
  error and keeps the saved value.
- **Modes** (Settings › Widget):
  - *Press to open*: the shortcut opens the widget at the cursor, or closes it if it is already open.
    The user chooses with the pointer or the keyboard.
  - *Hold and release*: holding the shortcut opens the widget. Releasing it runs the highlighted action,
    or closes the widget when no action is highlighted.
- **Closing**: Esc, a click outside, focus loss, running an action, or opening the widget settings.
- **Placement**: the widget is centered on the cursor and clamped to that monitor's work area,
  DPI-aware. Its size follows the scale setting.
- **Motion**: the center fades and scales in. The ring (guide circle and app tiles) follows after a short
  delay with a scale and a small rotation, then the panel fades in. Closing plays an exit animation
  before the window hides; the hub hides the window anyway after 250 ms. With reduced motion, there is
  no animation.

### Layout and states

- **Center**: the Nexo logo on a translucent disc with native desktop blur. An accent arc points at the
  selected app, and a gear button opens Settings › Widget.
- **Ring**: the enabled apps, in the order they were added, as square tiles with the app icon (or its
  initial) and a status dot.
- **Panel**: placed on the side with more room. It shows the app name and status, then its enabled
  actions numbered 1–9, then "Open <app> · Shift Enter". It has the same translucent, blurred fill
  as the center.

| State | Shown |
| --- | --- |
| No app enabled | "Empty widget" with a **Configure the widget** button (opens Settings › Widget). |
| App connected | Its live `menu` items minus the disabled ones. |
| App connected, no items | "This app offers no actions." |
| App closed | No actions; "Open the app to see its actions." and **Open <app>**. |
| Opening | "Opening <app>…" with progress until the app registers, then its actions. |
| No connection after 20 s | "Could not connect to <app>." with **Retry**. |
| Launch failed | "Could not open <app>." |
| Not responding | Warning status on the tile and in the panel header. |

### Keyboard

| Key | Effect |
| --- | --- |
| Left / Right | Previous / next app (wraps). |
| Up / Down | Previous / next action (wraps). |
| 1–9 | Run that action of the selected app. |
| Enter | Run the highlighted action; on a closed app, open it. |
| Shift+Enter | Open the selected app (`show`). |
| Esc | Close the widget. |

The ring and the list expose menu semantics (`menu` / `menuitem` and the active descendant), have a
visible focus state, and announce changes through a live region. Pointer selection uses the angle from
the center, with a dead zone near it.

## Personalization data model

Stored in the hub's `config.json` (version 4; additive fields with safe defaults):

```json
{
  "quickActionsShortcut": "Ctrl+Alt+Space",
  "quickActionsMode": "press",
  "quickActionsScale": 100,
  "quickActionsApps": [
    { "id": "antena", "enabled": true, "disabledActions": ["open-chat"] },
    { "id": "quorb", "enabled": false, "disabledActions": [] }
  ]
}
```

- `quickActionsShortcut`: a Tauri accelerator; `""` means none. At most 64 characters.
- `quickActionsMode`: `"press"` or `"hold"`; any other value is ignored.
- `quickActionsScale`: a percentage, clamped to 75–150 and rounded to steps of 5. 75 is the smallest
  scale that keeps the layout intact.
- `quickActionsApps`: the apps added to the widget, in display order. Apps that are absent are not
  shown. Actions are stored as **disabled** ids, so actions an app adds later appear enabled. Invalid
  entries are dropped: ids must be non-empty, unique and at most 128 characters, with at most 64 apps
  and at most 64 disabled ids per app.

**Apps included in Nexo** (what Settings › Widget lists): installed official catalog apps, local apps and
connected apps. A catalog app uses its protocol `app.id`. When adding a local app or opening its Rename
form in Settings › Local apps, you can enter its **Protocol ID** (1–128 characters, only lowercase
`[a-z0-9-]`). The widget then uses that ID even while the app is closed, merging the local entry with a
matching live connection. Launching the local entry still uses the saved executable. An installed catalog
app takes precedence if it shares the ID. Leave the field blank, or clear it and save, to use the local
app's own ID instead.

**Action sources**: Settings › Widget uses the live menu when connected. Otherwise it uses the installed
app's catalog v4 `actions`, if declared, then the last cached menu. An explicitly empty list is
authoritative. Catalog actions can be toggled before the app has ever connected; declared `icon` and
`group` values are exposed in the action data, but the widget does not render them yet. Local apps rely
on their live or cached menu.

**Menu cache**: `quick-actions-menus.json` in the app config directory stores the last menu seen for each
app (`{ version: 1, apps: { <id>: { name, items: [{ id, label }], seenAt } } }`). It is written only when
an app's menu changes, can be rebuilt at any time, and is ignored when unreadable. Only when no action
source is available does Settings prompt you to open the app once to see its actions.

### What the current protocol covers

| Need | Covered by protocol 1 | Needs #75 |
| --- | --- | --- |
| List an app's actions while it runs | `menu {items}` | — |
| Run an action | `action {item_id}` | — |
| Open or focus an app | `show` | — |
| Know an app's actions while it is closed | Hub uses catalog v4 declarations or the last cached `menu` | — |
| Run an action on a closed app | No; the widget opens the app first | Queue-and-deliver after register, or launch arguments |
| Action icons, groups or order hints | No | Optional item metadata |
| Action results (success, error) | No | An acknowledgement message |

## Open decisions for #75

1. **Running an action on a closed app**: should the hub launch the app and deliver the action once it
   registers (with a timeout), should the app accept it as a launch argument, or should it remain
   open-only?
2. **Action feedback**: whether the app acknowledges an `action` with a result the widget can show.
3. **Item metadata**: optional icon, group and suggested order for live menu items.
