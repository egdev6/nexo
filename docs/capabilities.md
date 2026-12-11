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

## Keeping it in sync

The file is generated from code. Only the `purpose` texts are written by hand, in `PURPOSES` in
`apps/hub/src-tauri/src/capabilities_contract_tests.rs`.

- `cargo test -p nexo-hub capabilities_contract` fails when the file differs from what the code
  produces, or when a capability has no purpose (or a purpose has no capability).
- `NEXO_WRITE_CAPABILITIES=1 cargo test -p nexo-hub capabilities_contract` regenerates it. After
  adding or renaming a command, message or catalog version, add its purpose and regenerate.
- `npm test` in `apps/hub` validates the file against the common schema with the Kede validator
  vendored in `apps/hub/scripts/vendor/kede`, and checks `version` against `apps/hub/package.json`.

`commit` is provenance: the Git `HEAD` the file was generated from, not the commit that contains
it. The check requires a Git SHA there but ignores its value.

To validate by hand with a Kede checkout next to this repository:

```sh
node ../kede/bin/kede-capabilities.mjs validate capabilities.json
```
