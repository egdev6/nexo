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
- **Closing**: Esc, a click outside, focus loss, opening the widget settings, or delivery of an
  action that does not report a result. The widget shows results instead of closing automatically
  for apps that report them. A widget action can survive the first focus loss so the app opening or
  focusing its own window does not hide feedback. Esc and the shortcut still dismiss it.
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
- **Panel**: placed on the side with more room. It shows the app name, status, actions and a separate
  Open button where available. Action icons appear where the design system has an equivalent; unknown
  icons are omitted. Groups appear as headings without reordering actions or restarting the 1–9
  shortcuts. The panel has the same translucent, blurred fill as the center.

| State | Shown |
| --- | --- |
| No app enabled | "Empty widget" with a **Configure the widget** button (opens Settings › Widget). |
| App connected | Its live `menu` items minus the disabled ones. |
| App connected, no items | "This app offers no actions." |
| App closed | Catalog or cached actions, if known, and **Open <app>** when launchable. Choosing an action both opens the app and queues the action. |
| Opening | "Opening <app>…" until the app registers and offers the selected item enabled. The hub delivers it once, without another selection. |
| Not delivered after 20 s | "Could not connect to <app>." with **Retry**. This includes apps that register but do not offer the selected item before the deadline. The expired request is never delivered; retry is a new request for the same item. |
| Launch failed | "Could not open <app>." |
| Action delivered | With `action_result`, the widget shows "Running…" while it waits for the app's success or error, then displays the result and its message when provided. The wait lasts up to 30 s, which covers an app that was just launched; if no result arrives by then, the widget closes without an error because the action was delivered. Without the capability it closes right after delivery. |
| Not responding | Warning status on the tile and in the panel header. |

### Keyboard

| Key | Effect |
| --- | --- |
| Left / Right | Previous / next app (wraps). |
| Up / Down | Previous / next action (wraps). |
| 1–9 | Run that action of the selected app. |
| Enter | Run the highlighted action, retry an expired request, or open a closed app if no action is selected. |
| Shift+Enter | Open the selected app (`show` when connected) without running an action. |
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

**Action sources**: Settings › Widget and the widget use the live menu when connected. Otherwise they
use the installed app's catalog `actions`, if declared (only in the v5 feed, see [catalog.md](catalog.md)), then the last cached menu. An explicitly empty
list is authoritative. Catalog actions can be toggled and run before the app has ever connected. The
widget renders `icon` and `group` from live or catalog actions. Local apps rely on their live or cached menu.

**Menu cache**: `quick-actions-menus.json` in the app config directory stores the last menu seen for each
app (`{ version: 1, apps: { <id>: { name, items: [{ id, label }], seenAt } } }`). It is written only when
an app's menu changes, can be rebuilt at any time, and is ignored when unreadable. Only when no action
source is available does Settings prompt you to open the app once to see its actions.

### Protocol integration

The hub owns deferred delivery and keeps only the latest pending action for each app. It sends the
same `action {item_id}` frame as for a live action, using the existing app launch path. Watchers in the
widget display delivery, expiry and result events; they never send a second action when the app connects.
See [protocol version 1](protocol.md#4-messages) for capability negotiation and item metadata.
