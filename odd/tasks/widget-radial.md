# Radial quick-actions widget (minimal cut of #76)
> Objective: implement design/nexo-widget/03-anillo-y-lista.html in the hub: a radial widget at the mouse cursor, opened by a user-configured global shortcut, listing connected apps and their protocol `menu` items, which run through the existing `action`.
> Branch: feat/widget-radial (from origin/main). Issue: #76 (taken; #74 still open for the design artifacts). Delivery: single PR. Runner: Vitest + biome (apps/hub), cargo fmt/clippy/test, native Windows check `scripts/check.sh --windows`, manual Windows check by the maintainer.

## Specs

- S1 (handoff): "Implement the design artboard design/nexo-widget/03-anillo-y-lista.html"; "Implement it in the project's real stack. Use the artboard as the visual spec: map its parts to the project's existing components and styles, and do not copy the artboard HTML verbatim."; "Take colors, typography, spacing, radius and shadows from design/system.md, the project's token source."
- S2 (user, scope choice): "Corte mínimo ahora (recomendado)" = "Ventana radial + atajo global, con las apps conectadas y sus acciones `menu` reales vía `action` (sin tocar el protocolo). Sin personalización persistida todavía."
- S3 (user, shortcut behavior): "lo haría configurable por el usuario" — the user chooses the mode in Settings: press to open (open at cursor, choose by click or keyboard, Esc / click outside closes) or hold and release (hold the shortcut, point, release over an action to run it).
- S4 (user, default key): "Configurable, sin valor por defecto" — no shortcut is registered until the user records one in Settings.
- S5 (artboard 03 + comment 3oz7p9rb): ring of apps around the cursor with a status dot; a transparent center with the Nexo logo and an accent-colored beam that points to the selected app; the selected app's actions in a glass list beside the ring (side with more room), with header (app + status), numbered rows and a footer "Abrir <app> · Shift Enter"; app highlight and beam use the user's accent (existing `accent` setting). Keyboard: Left/Right choose app, Up/Down choose action, 1-9 run directly, Enter runs, Shift+Enter opens the app, Esc closes.

### Assumptions (parent)
- A1: Only apps connected over the hub IPC appear (registry snapshot); apps with no `menu` capability/items show "Esta app no ofrece acciones" and can still be opened if they have `show`. Unresponsive apps show the warning state. Closed apps are out of this cut (needs #75).
- A2: Center customization (initials/image) and per-app visibility/order are personalization → out of this cut (S2); the center always shows the Nexo logo.
- A3: The DS has no radial layout nor shortcut recorder: compose DS parts (Kbd, Button, StatusDot, RadioGroup, Field, Panel…) with tokens; open consumer requests for `RadialMenu` and `ShortcutRecorder` at close.

## Contracts (shared by T2-T4)
- Settings (config.rs + model.ts): `quickActionsShortcut: string` (Tauri accelerator such as `Ctrl+Alt+Space`; `""` = none, default `""`, max 64 chars), `quickActionsMode: "press" | "hold"` (default `"press"`; invalid values ignored).
- Native command `apply_quick_actions(shortcut: String, mode: String) -> Result<(), String>` (main window only): unregisters the previous shortcut and registers the new one (empty = none). Errors: `nexo.quickActions.invalid`, `nexo.quickActions.taken`. Native also registers the saved shortcut at startup.
- Window label `quick-actions`: transparent, undecorated, always on top, skip taskbar, not resizable; shown centered on the cursor (clamped to the cursor's monitor work area), focused, hidden on focus loss/Esc/after running an action.
- Events to `quick-actions`: `nexo-registry` (same payload/flow as main), `quick-actions-opened` `{ mode: "press" | "hold", accent: string, language: "es" | "en" }`, `quick-actions-release` `{}` (hold mode, shortcut released: run the highlighted action, else close).
- Commands callable from `quick-actions`: `registry_snapshot`, `activate_connected_menu_item(id, generation, menuRevision, itemId)`, `show_connected_app(id, generation)` if it exists (else add), `hide_quick_actions`.
- i18n keys (parent scaffold): `settings.quickActions*`, `settings.shortcut*`, `settings.mode*`, `quickActions.*`, `native.quickActions*`.

## Tasks

- T1 (S1) Feature document, i18n/model scaffold, design artifacts — parent — status: in progress
- T2 (S3, S4) Settings: config fields + tests; Settings section "Acciones rápidas" with shortcut recorder (record / clear) and mode RadioGroup; calls `apply_quick_actions` on load and on change and shows its error — worker C — status: pending
- T3 (S3-S5) Native: tauri-plugin-global-shortcut, `quick-actions` window, cursor positioning, press/hold, events, capabilities, commands, startup registration — worker A — status: pending
- T4 (S1, S5) Widget UI in React: `src/quick-actions/**`, main.tsx branch by window label, ring/beam/list, keyboard, states, tests — worker B — status: pending
- T5 (S1-S5) Seam check, docs (protocol.md action source, README), native Windows check, PR — parent — status: pending

## Log

- L1 (user handoff, verbatim): "Implement the design artboard design/nexo-widget/03-anillo-y-lista.html … Implement it in the project's real stack. Use the artboard as the visual spec: map its parts to the project's existing components and styles, and do not copy the artboard HTML verbatim. Take colors, typography, spacing, radius and shadows from design/system.md, the project's token source. … This design is not linked to an ODD feature document: size it under the project's ODD rules as usual. This handoff itself commits nothing."
- L2 (user answers): scope "Corte mínimo ahora (recomendado)"; shortcut "lo haría configurable por el usuario"; default "Configurable, sin valor por defecto". #76 taken (egdev6, status:in-progress); branch feat/widget-radial.
- L3: Exploration (gentle-ai-explore mx7l2f7y-1-fvy5): registry event emitted only to `main` (runtime::start); many commands and `config::store()` reject non-main labels; `activate_connected_menu_item` exists (apps.rs, Windows) without label check; no global-shortcut or cursor API yet; single capability `main.json`; main.tsx renders App unconditionally.
