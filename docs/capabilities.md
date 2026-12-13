# Capability contract

[`capabilities.json`](../capabilities.json) at the repository root describes what Nexo exposes,
in the common EGDEV format `nexo.capabilities/v1`
([schema and adoption guide in egdev6/kede](https://github.com/egdev6/kede/blob/main/docs/adoption.md)).
A capability is identified by its `kind` and `id`.

| Kind | What it lists | Source in code |
| --- | --- | --- |
| `ipc_protocol` | The hub ↔ app protocol: version, named pipe, framing and limits | `nexo-protocol` constants |
| `ipc_message` | Every protocol message type, with its `direction` | `nexo_protocol::Message` |
| `ipc_app_capability` | What an app can declare in `register` | `nexo_protocol::Capability` |
| `catalog_schema` | Official catalog versions and the private catalog profile | `crates/nexo-catalog/*.schema.json` |
| `cli_command` | Commands of the `nexo-private-catalog` tool | its usage text |
| `tauri_command` | Hub actions the webview can invoke, with `platforms` and allowed `windows` | `generate_handler!` in `apps/hub/src-tauri/src/lib.rs` and the invoke gate |
| `scenario` | Capture screens, with `limits.mode` and the fixed browser `limits.viewport` | [`escenarios/manifest.json`](../escenarios/manifest.json) and the scenario module |

## Keeping it in sync

The Rust generator in `apps/hub/src-tauri/src/capabilities_contract_tests.rs` publishes the contract.
Code-derived capabilities get their `purpose` from `PURPOSES`; every screen in the capture manifest
gets one `scenario` entry with its screen ID and `uso` as the `purpose`.

- `cargo test -p nexo-hub capabilities_contract` fails when the file differs from what the code
  produces, or when a capability has no purpose (or a purpose has no capability).
- `NEXO_WRITE_CAPABILITIES=1 cargo test -p nexo-hub capabilities_contract` regenerates it. After
  adding or renaming a command, message or catalog version, add its purpose and regenerate. Also
  regenerate when the capture screens or their purposes change. Keep the manifest version in sync
  with `apps/hub/package.json`.
- `npm test` in `apps/hub` validates the file against the common schema with the Kede validator
  vendored in `apps/hub/scripts/vendor/kede`, and checks `version` against `apps/hub/package.json`.

`commit` is provenance: the Git `HEAD` the file was generated from, not the commit that contains
it. The check requires a Git SHA there but ignores its value.

Use the system's contract validator to check `capabilities.json` and `escenarios/manifest.json`.
This checks the JSON structure without running the capture flows.

## Capture scenarios

The [manifest](../escenarios/manifest.json) is a set of capture inputs, not a catalog of finished
images. A capture runner works from an exported Nexo revision. It runs the manifest's `instalar`
and `construir` argument lists there, then loads the named module relative to the manifest. `arrancar({ raiz, datos })` serves
`apps/hub/dist` at a dynamic loopback address and returns `{ base, parar }` for startup and teardown.

The runner invokes the exports under `secciones` in manifest order. They use a Chromium Playwright
context (`h.contexto(base, viewport)`) restricted to the local bundle, and the runner records each
`h.Rec.foto` with its screen ID, clip and named elements. The capture-only Tauri bridge serves
synthetic apps and in-memory settings; the real frontend renders and handles all interactions.
Windows global shortcuts, cursor-relative placement, native blur, app launches and action results
are not simulated.

| Screen ID | Section keys |
| --- | --- |
| `ajustes.widget-atajo-y-modo` | `atajo` |
| `ajustes.widget-apps` | `apps`, `apps-cerradas` |
| `ajustes.widget-tamano` | `tamano` |
| `widget.anillo-y-acciones` | `widget` |
| `widget.vacio` | `vacio` |

From `apps/hub`, run `npm test -- capture-scenarios.test.mjs` to check the published screen mapping,
startup hook and browser bridge without a desktop session.
