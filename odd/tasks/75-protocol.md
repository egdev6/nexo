# Widget actions in the protocol and plugin (#75)
> Objective: run widget actions on closed apps, confirm results, declare catalog actions, add icon/group metadata and protocol ids for local apps — additive, no PROTOCOL_VERSION bump.
> Repos: egdev6/tauri-plugin-nexo (branch feat/action-results, release v0.2.0) and egdev6/nexo (branch feat/widget-protocol). Plan published: https://github.com/egdev6/nexo/issues/75#issuecomment-7393854358 (draft odd/drafts/75-protocol-odd-v1.md). Delivery: two PRs. Runner: cargo fmt/clippy/test in the plugin; scripts/check.sh --windows in Nexo; manual Windows check.

## Specs

- S1 (user): "Abrir y entregar al registrar (recomendado)" = "El hub lanza la app, guarda la acción y la envía cuando la app se registra con esa acción disponible (límite ~20 s). Sin cambios en cómo arrancan las apps."
- S2 (user): "En el catálogo (recomendado)" = "La entrada del catálogo v4 lista acciones `{id, label}` opcionales; el hub las muestra aunque la app nunca se haya abierto. Para apps locales sigue la caché."
- S3 (user): "Sí, con mensaje nuevo (recomendado)" = "Capacidad `action_result`: la app responde `{item_id, ok, message?}` y el widget muestra éxito o error. Las apps que no la declaren siguen igual."
- S4 (user, extras): "Ícono y grupo por acción" = "Campos opcionales en los ítems de `menu` para mostrar ícono y agrupar acciones en el widget."; "Id de protocolo en apps locales" = "Al añadir una app local, poder indicar con qué id se registra, para unir su baldosa y su conexión."
- S5 (published plan): additive capabilities/fields only, no PROTOCOL_VERSION bump; a v0.1.x app works with the new hub and vice versa (docs/protocol.md §7: unknown fields and capabilities are ignored).

## Contracts
- Protocol (nexo-protocol, both docs/protocol.md copies):
  - Capability `action_result` (app declares it in `register.capabilities`). Message app→hub: `{"v":1,"type":"action_result","item_id":"<id>","ok":true|false,"message":"<optional, ≤200 chars>"}`, sent once per received `action`. The hub ignores results for items it did not send or that are older than its pending window.
  - Menu item optional fields: `icon` (string id from a small documented set, or omitted) and `group` (string label ≤40 chars); unknown values ignored.
  - Deferred delivery (hub-side rule, documented): when the user runs an action on a closed app, the hub launches it and sends `action` after it receives `register` and a `menu` that contains the item enabled, within 20 s; otherwise the pending action is dropped and never sent later. At most one pending action per app (a newer one replaces it).
- Catalog v4: optional `actions: [{ id, label, icon?, group? }]` per app (≤20, unique ids, label ≤60); validated in Rust `nexo_catalog` and the TS parser; schema + fixtures.

## Tasks

- T1 (S3-S5) Protocol + plugin in tauri-plugin-nexo: types, serialization, compatibility tests, plugin API (respond with action_result, set icon/group), docs/protocol.md, README; version 0.2.0 prepared (tag after merge, maintainer) — worker mx8421ad-i-h4qg — plugin commit 49314b7 — status: done (pending push/PR/tag)
- T2 (S2, S4) Catalog `actions` field in crates/nexo-catalog (schema, Rust, TS parser in apps/hub, fixtures, docs/catalog.md) — worker mx841evt-h-m9xq — commit af51938 — status: done
- T3 (S1-S5) Hub: adopt nexo-protocol v0.2.0 (after T1 tag), pending-action queue with 20 s window and single delivery, action_result reception, catalog actions for disconnected apps (catalog over cache), local app protocol id — status: blocked (waiting for v0.2.0)
- T4 (S1, S3, S4) Widget: closed-app run flow with delivery and result, icons and groups; docs/widget.md + docs/protocol.md; manual Windows check; Nexo PR — status: blocked (after T3)

## Log

- L1 (user): "sigue por 75". Decisions (ask_user_question): S1-S4 verbatim above. Approval to publish the ODD and start: "si". Published https://github.com/egdev6/nexo/issues/75#issuecomment-7393854358; #75 assigned to egdev6, status:in-progress; no overlapping PRs in either repo. Consent: work in /home/egdev/proyectos/tauri-plugin-nexo authorized for this session ("Sí, autorizado"; push, PR and tag asked separately). Branches: plugin feat/action-results (from origin/main 81663e6), nexo feat/widget-protocol (from origin/main 733e0a3).
- L2: T1 (plugin, 49314b7 on feat/action-results): capability `action_result`, `ActionResponder::respond(ok, Option<String>)` via `Options::menu_with_results`, `MenuItemWithMetadata` + `MenuIcon` (+ `Other` for unknown icons) via `Options::menu_with_metadata` / `Handle::replace_menu_with_metadata`; old `MenuItem`/`menu`/`replace_menu` intact; crates at 0.2.0, PROTOCOL_VERSION 1. Hub must answer `registered.action_result: true` only to apps that advertise it (otherwise apps send no results), match results by connection + item_id, ignore late ones. RED 6 wire tests + API → GREEN; Linux 116, native Windows 122. T2 (catalog, af51938): `actions?: [{id,label,icon?,group?}]`, ≤20, unique ids, limits 60/40/32 code points; invalid actions reject the whole feed (existing policy; the last valid cache stays); Rust/TS parity. RED 5 Rust + 3 TS → GREEN; nexo-catalog 23, vitest 705.
