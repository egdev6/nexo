# Sign and publish your private catalog

Use a draft folder outside any repository, separate from the folder Nexo reads. Install the hub's
locked npm dependencies first: the tool uses the Tauri CLI in `apps/hub/node_modules`, not a global signer.
The examples use Bash and Cargo's default target directory. On native Windows the binary is
`target/debug/nexo-private-catalog.exe`; the CLI uses Node to launch the same hub-local Tauri signer.

## 1. Generate a key once

From the repository root:

```bash
keydir="$HOME/.tauri/nexo-private"
draft="$HOME/nexo-private/draft"
published="$HOME/nexo-private/published"
mkdir -p "$keydir" "$draft" "$published"
(cd apps/hub && npx tauri signer generate --write-keys "$keydir/catalog.key")
```

Choose a password when prompted. Keep `catalog.key` and its password outside every repository and out of
shell history and CI logs. Back them up in a password manager or another protected store. The companion
`.pub` file (`catalog.key.pub`) is public: share it and the key id from `verify` by a channel independent
of the catalog host. Never give Nexo the private key.

## 2. Check, sign and verify the draft

Create `catalog.json` in the draft folder using the [schema v5 private profile](private-sources.md#1-format-and-private-profile-s2-s4-s6).
Supply a top-level `generatedAt` string in UTC with whole seconds, for example `2000-01-01T00:00:00Z`
as a draft placeholder. Set the app and action ids to the ones your apps register over the local protocol.
Leave install/update fields and private repository URLs out (see [hosting](private-sources.md#8-hosting)).

```bash
cargo build --locked -p nexo-catalog --bin nexo-private-catalog
tool="$PWD/target/debug/nexo-private-catalog"
catalog="$draft/catalog.json"
"$tool" check "$catalog"
```

`check` reports the number of apps and actions and lists their ids. When it passes, sign using the
private key's path and password in the signer's environment only:

```bash
read -r -s -p 'Signing key password: ' signing_password
printf '\n'
TAURI_SIGNING_PRIVATE_KEY_PATH="$keydir/catalog.key" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$signing_password" \
  "$tool" sign "$catalog"
unset signing_password
```

A secret manager can supply `TAURI_SIGNING_PRIVATE_KEY` (key text) instead of
`TAURI_SIGNING_PRIVATE_KEY_PATH`. Set only one; neither the private key nor its password is a command-line
argument. The binary never reads or prints the secret; it is inherited by the Tauri signer. Signer output
is suppressed to keep errors from exposing key material. If signing fails, check the installed hub CLI,
the key environment variable and the password.

`sign` replaces just the top-level timestamp's JSON value with the current UTC time at whole-second
precision. The rest of the catalog, including indentation and line endings, stays byte-for-byte the
same. It validates the stamped draft and writes `catalog.json.sig` next to it. Do not edit the stamped
JSON or change its formatting after signing.

**Always verify the signed draft before copying or uploading it.** Use the public key you intend to pin:

```bash
"$tool" verify "$catalog" "$keydir/catalog.key.pub"
```

`verify` also accepts pasted Tauri public-key text in place of the `.pub` path. It checks the key id
and prehashed signature against the exact catalog bytes, then checks the private profile and rejects
dates more than 24 hours ahead. A successful command exits 0; a failed check exits 1, and invalid CLI
usage exits 2. Run `nexo-private-catalog --help` for command syntax.

## 3. Publish and pin the source

After `verify` succeeds, copy **both** `catalog.json` and `catalog.json.sig` to the same folder on a
fixed local disk that Nexo can read, without links or a network share. Sign only in the draft folder;
writing the two files is not a single atomic operation. For HTTPS hosting, upload the same verified
pair, side by side, with no redirects. A signature gives integrity, not confidentiality.

In **Nexo › Ajustes › Fuentes › Añadir fuente privada**, choose **Archivo local**, browse to the
published `catalog.json`, and use **Cargar archivo .pub…** to pin the public key. Choose
**Comprobar fuente**, compare the full key and key id with the ones obtained out of band, review the
apps and actions, and confirm **Añadir fuente**.

## 4. Update or rotate the key

After each successful publication, save the published JSON verbatim next to your draft as
`catalog.json.previous` (append `.previous` to the draft's name). This is your trusted reference for the
next signing. Alternatively, pass the previous published catalog or its exact `generatedAt`:

```bash
# Pass the same signing environment as above.
"$tool" sign "$catalog" --last "$published/catalog.json"
# Or, using the exact timestamp from a trusted copy of the last publication:
"$tool" sign "$catalog" --last 2026-12-01T09:30:00Z
```

`--last` overrides the sibling reference. The tool reads the timestamp from the JSON, never from a
`.sig` file, and does not authenticate the supplied reference: use only your verified publication
copy or its timestamp. With neither reference nor an existing signature, this is a first signing.
If a signature is already present and the reference is missing, supply the last published value
before proceeding. The new timestamp must be strictly later; if the same second is still current,
wait for the next second. If your clock is behind, correct it before trying again.

For a regular update, edit the draft, run `check`, `sign` and `verify` again, replace the published pair,
and then save the new publication reference. Nexo loads the new copy on refresh; use
**Comprobar de nuevo** to refresh explicitly.

To rotate keys, generate a different pair outside the repo, share the new public key and id **out
of band**, and repeat the signing and verification steps with the new key and a strictly later
timestamp. After publishing the new pair, Nexo shows that the key changed and keeps the previous
verified copy. In **Ajustes › Fuentes**, open **Revisar la clave nueva**, load the new `.pub`,
compare the full key and id with the out-of-band copy, check the preview and confirm
**Reemplazar clave**. Nexo never re-pins automatically.
