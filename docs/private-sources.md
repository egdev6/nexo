# Private signed catalog sources

> Status: **implemented in the hub** (issue #121; real WebView2 verification pending). See §10 for the implementation
> notes and wire contract. The official catalog ([catalog.md](catalog.md)) does not change.
> Implementation: #121 (hub), #122 (signing tool, first private catalog), #123 (token for private repositories).

A *private source* is a catalog the user adds on purpose, from an HTTPS URL or a local file, so that apps that
cannot go in the official catalog (the maintainer's own, such as Cadencia and Criterio) appear in Nexo with their
news and actions. It is a schema v5 document signed by its owner with a minisign key in the Tauri format; the user
pins the public key when adding the source. Trust comes from that key, never from the host. This phase lists the
apps, detects whether they are installed, opens them, shows their news and gives the widget their actions; it does
not install or update them (#123). Out of scope: confidentiality, revocation lists, several keys per source.

`S1` to `S9` are the requirements of #120 (`odd/tasks/120-private-sources.md`). Code references are relative to
`apps/hub/src-tauri/src/` (`native/`), `apps/hub/src/` (`web/`) and `crates/nexo-catalog/` (`crate/`) at commit
`6e3b925` (Nexo 0.4.1). What could not be verified is marked *(not verified)* and listed at the end.

## 1. Format and private profile (S2, S4, S6)

A private source serves `catalog.json` and, next to it, `catalog.json.sig` (§2). `catalog.json` is a schema v5
document with a *private profile*; the official v5 contract is not relaxed, because private documents use their own
parser. The example is fictional and has no install fields, the recommended shape for this phase.

```json
{
  "schemaVersion": 5,
  "generatedAt": "2026-12-01T09:30:00Z",
  "apps": [{
    "id": "example-app", "name": "Example App", "tagline": "A private app", "tags": [],
    "description": "Listed, detected and opened by Nexo.", "integrationLevel": "full",
    "iconUrl": "https://example.com/nexo/example-app.png", "featured": false, "news": [],
    "actions": [{ "id": "new-capture", "label": "New capture" }],
    "platforms": { "windows-x86_64": { "version": "1.0.0", "releasedAt": "2026-11-20T08:00:00Z",
      "detection": { "displayName": "Example App", "publisher": "Example Publisher",
                     "executableRelativePath": "example-app.exe" } } }
  }]
}
```

| Part | Official v5 | Private profile |
| --- | --- | --- |
| Top level | `schemaVersion`, `apps` | Also a required `generatedAt` (§3) |
| `installerUrl`, `latestJsonUrl`, `updaterPublicKey` | The two URLs are required and must be egdev6 GitHub release assets (`crate/src/lib.rs:441-484`, applied at `:641-642`); the key is optional with a strict shape (`:486-513`) | All optional, checked as below |
| App `id` | `[a-z0-9-]+` (`crate/src/lib.rs:403-408`) | Same, at most 128 characters so a local app can link to it (`native/config.rs:15,50`) |

Everything else is identical and runs through the same helpers. `detection` lets an app be recognized as installed and
opened without install fields, so a Windows entry should carry one ([catalog.md](catalog.md) explains the matching).

**Install fields.** Nothing consumes them in this phase and the egdev6 release-URL rule does not apply: private
artifacts are not egdev6 releases and may need a token (#123). When present, the two URLs get the existing `check_url`
(HTTPS, no credentials, controls or bad escapes, `crate/src/lib.rs:410-439`), no query or fragment and at most 2048 bytes
(D4), and the key keeps its shape check; host, owner and asset name are left to #123, so catalogs published now stay
valid. Install and update stay off by
construction: the installer's catalog comes only from the two official feeds (`native/install_feed.rs:13,15,66-72,183-199`)
and the UI offers Install and Update only for `source === 'official'` apps (`web/catalog/index.tsx:88,161`,
`web/catalog/install/use-installs.ts:122`).

**Parsing.** `nexo-catalog` gets `parse_private_catalog_v5` with its own wire types; the official parsers do not change
(`crate/src/lib.rs:803-867`). `CatalogV5` rejects unknown fields (`crate/src/lib.rs:128-129`), so a private document
fails the official parser on `generatedAt` and an official one has none. Neither passes for the other, and a private
document never enters the official cache: `write_cache` validates with `parse_catalog_document`
(`native/catalog_cache.rs:23-24`).

**Limits** reuse the installer's: 2 MiB for `catalog.json` (`native/install_feed.rs:16`), 16 KiB for the `.sig` and the
key (`native/install_download.rs:9`), 8 s per fetch with no redirects and the final URL equal to the requested one
(`native/install_feed.rs:18,152-157`, `native/install_http.rs:21`). Labels of 1 to 60 characters and at most 8 sources
are proposals (D5).

## 2. Signature and key pinning (S3)

The signature is `catalog.json.sig`, a sibling of the catalog (its URL plus `.sig`, or the same folder and file name
plus `.sig`), as the Tauri signer writes it: base64 of a minisign signature, prehashed (`ED`) only; legacy (`Ed`) is
rejected (`native/install_signature.rs:18,58-61`). The key is a Tauri updater public key (`plugins.updater.pubkey`,
`apps/hub/src-tauri/tauri.conf.json:52`) with the same shape check as `updaterPublicKey`. Verification reuses the
function that already verifies installers, with no new crypto and no new dependency:
`install_signature::verify_reader(Some(pinned_key), signature, &mut Cursor::new(catalog_bytes))`
(`native/install_signature.rs:25-29`).

| Step | Check | Failure ends in state (§7) |
| --- | --- | --- |
| 1 | Fetch both files within the limits | No usable response: *Offline* or *Unreachable*; answered but no `.sig`: *Invalid signature* |
| 2 | The key id in the signature equals the pinned key's id | *Key changed* |
| 3 | `verify_reader` succeeds | *Invalid signature* |
| 4 | Parse the same bytes with the private profile | *Invalid catalog* |
| 5 | Freshness (§3) | *Older catalog rejected* or *Invalid catalog* |
| 6 | Replace the cached copy atomically (§5) | A write error is reported; the previous copy stays |

Nothing is parsed before step 3 succeeds, the verified buffer is then parsed and cached verbatim, and a missing
signature is never a reason to accept the document. Step 2 exists because `verify_reader` reports another key's
signature and a tampered document identically (`native/install_signature_tests.rs:51-61`) and `minisign-verify` 0.3.0
exposes no key id (`src/lib.rs:221-284`). Comparing the 8 id bytes of the two decoded records is not crypto and leaves
`install_signature.rs` and the installer's error mapping untouched (`native/install_service.rs:720-726`).

**Pinning.** The user pastes the key or loads a `.pub` file chosen in a native dialog; the webview only gets an opaque
token, as for local apps (`native/local_apps/selection_tokens.rs:1-9`), never a path. Nexo stores the canonical key
string and shows its key id for confirmation: the 8-byte id of the key record as 16 upper-case hex digits in the order
minisign prints them (`A49EF4746FA6E6D7` for `apps/hub/src-tauri/tests/fixtures/tauri-test.pub`), never read from the
untrusted comment. An id is a label, not a fingerprint (minisign ids are random *(format property, not verified here)*), so the
preview also offers the full key text and trust rests on how the user got the key out of band (D9).

**Rotation.** The owner generates a new pair, publishes the new public key and id *out of band* (never next to the
catalog on the same host: whoever controls the host could swap both) and re-signs the current catalog with a later
`generatedAt`. A Nexo still pinned to the old key shows *Key changed* (§7) and neither parses nor uses the new document.
**Review new key** fetches and verifies with a key the user supplies and shows the preview with both key ids;
confirming replaces the pinned key and the cached copy together, and cancelling or any failure changes nothing. Nexo
never adopts a key on its own. There is no revocation list: if a key leaks, the owner says so out of band and users
remove the source or re-pin. Not covered: a leaked key, and an indefinite replay of the current catalog (no expiry in v1).
A signed catalog can still list a bad app, but this phase only lists, detects and opens it, and opening runs only an
executable resolved through the app's registry detection hint, as for official apps (`native/apps.rs:328-352`).

## 3. Freshness (S8)

`generatedAt` is a required top-level field of the private profile, inside the signed bytes and written by the signing
tool (#122). It is UTC with whole seconds, `YYYY-MM-DDTHH:MM:SSZ`, a subset of what `check_date` accepts
(`crate/src/lib.rs:515-552`) so that ordering is unambiguous. It lives in the document, not in the minisign trusted
comment (D2): the comment is authenticated too (`minisign-verify` 0.3.0 `src/lib.rs:334-346`), but `verify_reader`
returns `()` (`native/install_signature.rs:25-29`), so reading it would change the installer's verifier.

1. **First load** (no valid cached copy: never loaded, cache lost, or source removed and added again) accepts any valid
   `generatedAt`; adding a source needs a verified load that the user reviewed.
2. **Later loads** accept a `generatedAt` equal to or later than the cached copy's (equal, so a refresh is
   idempotent); an earlier one is *Older catalog rejected*. A re-pin follows the same rule.
3. **Future guard.** More than 24 hours ahead of the local clock is an invalid catalog; otherwise one mistaken
   far-future date would make every later catalog look old.
4. **Reference.** The `generatedAt` of the cached copy, re-verified when read; there is no separate counter. A lost
   cache means a first load, a limit accepted because whoever can delete the cache can already edit the pinned key. If
   the reference is wrong, remove the source and add it again (D10).

## 4. Images (S9)

After a document is verified and accepted (a rejected one, or the add preview, triggers no request), native code
downloads the `iconUrl` and `artUrl` of every app not ignored as a duplicate (§6), validates them and serves each as a
data URL on demand (`private_app_image`), the pattern of `local_app_icon` (`web/local-apps/index.ts:94`).

| Aspect | Rule |
| --- | --- |
| Transport | The hub's HTTPS client: HTTPS only, no redirects (`native/install_http.rs:20-21`), no credentials; 8 s per image, at most 4 at once; the URL names a DNS host, not an IP literal or `localhost` (D4, D5) |
| Type | From the first bytes, never `Content-Type`: PNG (chunk walk as `valid_png`, `native/local_apps/icons.rs:97`), JPEG, WebP. SVG and anything else is rejected: it can carry script and external references |
| Size | Icon: 512 KiB and 512 by 512 px, as local icons (`native/local_apps/icons.rs:7,145`). Art: 1 MiB and 2048 by 2048 px. 16 MiB per source (D5). Dimensions come from the header; nothing is decoded |
| Cache | Per source and app (§5), removed with the source; downloaded again only if the URL changed or the file is missing. One bad image never fails the source: the app shows its initial (`web/catalog/index.tsx:36-38`) |
| CSP | Unchanged: `img-src` already allows `data:` and the webview never fetches these URLs (`apps/hub/src-tauri/tauri.conf.json:47`) |

Catalog cards and news slides share an artwork renderer (`web/catalog/artwork.tsx`). Its official banner URL
(`https://egdev6.github.io/nexo-catalog/banners/<id>.webp`) is never built for a private ID. A private entry uses
only its validated art or icon data URL and falls back to its initial. The widget accepts native private icon
data URLs in addition to the existing official HTTPS and local PNG/ICO formats.

## 5. Data model and commands

**`privateSources` in `config.json` (D1).** Private sources are entries of a new top-level array next to `sources`; the
array implies the kind, so entries carry none. Config stays at version 4 and `sources` still holds only the official
entry, so `Source`, `sanitize_sources` (which drops any other `kind`, `native/config.rs:260-281`) and the webview's
`CatalogSource` are untouched. An entry that fails validation on load is ignored, not repaired.

| Field | Rule |
| --- | --- |
| `id` | Generated by Nexo, `private-` plus the lowest unused positive integer; never from the user or the network, because it names the cache directory |
| `label` | The user's text, trimmed, 1 to 60 characters, shown as plain text |
| `location` | `{ "type": "url", "value": … }`: HTTPS, no credentials, query or fragment, at most 2048 bytes; or `{ "type": "file", "value": … }`: an absolute path chosen in the native dialog, under the local-file policy (D8). Unique across sources |
| `publicKey`, `keyId` | The canonical key (§2), validated again on load; `keyId` is derived from it for display and recomputed, never trusted |
| `addedAt` | RFC 3339 UTC set on confirm; informational, because precedence is array order (§6) |

- **No generic save can touch it.** It is not a field of `Settings`, `Patch` rejects unknown fields
  (`native/config.rs:131-132`) and `patch_with` re-inserts only the keys of `Settings` (`native/config.rs:501-535`). Only
  dedicated `Store` methods read and write the raw array, built on `patch_with` like `mutate_local_apps`
  (`native/config.rs:543-557`); the `sourceSelectionRequired` guard (`native/config.rs:437-448`) keeps protecting `sources`.
- **Older Nexo keeps it.** An unknown top-level key survives a save (`native/config_tests.rs:1132`; `config.rs` is
  identical in the v0.4.0 tag and has the same loop in v0.3.0, read but not tested) and the version stays 4, because
  raising it would make older versions refuse to save (`native/config.rs:403`). They just do not show the sources.

**Cache.** Each source has `private-sources/<id>/cache.json` and an `images/` directory under the app data directory;
the official `catalog-v4.json` is untouched (`native/catalog_cache.rs:10`). `cache.json` holds the verbatim catalog, its
signature and `verifiedAt`, replaced as one atomic rename like the official file (`native/catalog_cache.rs:23-48`) and
verified again against the pinned key on every read; a copy that does not verify counts as never loaded. Adding writes
the cache first, removing deletes the entry first, and directories without an entry are deleted at start.

**Commands** (names are proposals). All are main-window only: custom commands sit outside Tauri capabilities
(`native/quick_actions.rs:224`), unlisted ones are denied to the widget window (`native/quick_actions.rs:196-216`), and
each checks the window label as `config::store` does (`native/config.rs:690-693`). Previews and file selections live
natively under opaque tokens with a 10-minute lifetime, as for local apps (`native/local_apps/selection_tokens.rs:9`).

| Command | Effect |
| --- | --- |
| `private_source_pick_file` | Native dialog for a catalog file or a `.pub` file; returns a token and the file name |
| `private_source_check` | Fetches, verifies, parses and evaluates precedence for a location and key (or an existing source, to re-pin); stores nothing; returns a preview token |
| `private_source_confirm` | Turns a preview and a label into a stored source or a key replacement (cache first, then entry) and starts the image downloads |
| `private_source_list`, `_refresh`, `_remove` | Rows with state and warnings; check one or all sources; delete the entry and its directory |
| `private_catalog_apps`, `private_app_image` | The effective private apps, deduplicated (§6) and projected; one validated image as a data URL |

The webview never supplies a path, a cache path, a new source id or raw catalog or signature bytes; native code does all
fetching, verification, parsing, caching and image validation, and emits `private-sources-changed` on changes.

## 6. Identity and precedence (S7)

An app's identity is its bare `id`, the protocol app id, which the product already keys on (widget merge
`native/quick_actions_apps.rs:92-121`, installer `select(id)` `native/install_feed.rs:66-72`, a local app's Protocol ID).

- **Order and winner.** The official catalog first, then `privateSources` in array order, which is the order added.
  The first occurrence of an id wins; the later entry is ignored whole (no merged fields, news, actions or images) and
  reported as a warning on the **losing** source ("*id* is ignored: already provided by *Official catalog* or
  *label*"), in the add preview and in the source's row. It is evaluated at every load and never stored, so it follows
  the data: a private entry starts losing when the official catalog adds its id and returns when it drops it.
- **Native lookups stay unambiguous** because read-only paths (detection, open, close, duplicate candidates, the
  widget's catalog list) read one **effective catalog**, official plus private and deduplicated by these rules, instead
  of only the official cache through `official_catalog()` (`native/apps.rs:93-98`, called from `:102,147,184,239,412`).
  Each id occurs once, so the commands keep their bare-id signatures, and detection over the merged list keeps the
  shared-match rule (`native/apps.rs:541-556`). Install and update do not use it: `FreshCatalog` stays official-only,
  #123 will select by source id and app id, and a bare id keeps meaning official.
- **Local apps** link to a private app by Protocol ID exactly as to an official one: connection and cached menu merge
  by id, and an installed catalog entry wins over a local one with the same id (`native/quick_actions_apps.rs:99-121`).

## 7. States and Settings flows (S5)

**States (D3, decided).** A document that fails any check is **ignored** and the **last verified copy keeps serving**,
with a warning on the source until it is resolved; only **Remove** deletes the copy. In every state except *Verified*
the apps come from it (none for *Unreachable*: there is no copy). A source's state never affects the official catalog
or another source. The first failing check of §2 decides it:

| State | When | Settings shows on the source | Nexo does |
| --- | --- | --- | --- |
| **Verified** | All checks pass | "Signature verified" and the catalog date | Replaces the cached copy atomically; fetches missing images |
| **Offline** | `catalog.json` cannot be read (network, timeout, HTTP error, redirect, over the limit, file missing) or the `.sig` request gets no answer, and a verified copy exists | "Can't reach the source. Showing the copy from *date*" | Writes nothing; retries at the next refresh |
| **Unreachable** | The same, with no verified copy (after cache loss; adding needs a verified load) | "Can't load this source yet"; no apps | Writes nothing; same retries |
| **Key changed** | Both files arrived, but the key id in the signature differs from the pinned one | "Signed with a different key", both ids | Discards the new bytes unparsed; never adopts the key; offers **Review new key** |
| **Invalid signature** | Both files arrived with the pinned key id and verification fails, or the `.sig` is missing, malformed or legacy | "The signature doesn't match the pinned key; the new catalog was ignored" | Discards the new bytes unparsed; a pair caught mid-publish heals at the next check |
| **Invalid catalog** | The signature is valid but the document breaks the private profile, or `generatedAt` is over 24 h ahead | "The signed catalog has errors" and the first error | Discards it; the owner fixes and re-signs |
| **Older catalog rejected** | Signature and document valid, but `generatedAt` is earlier than the cached copy's | "Older catalog (*date*) than the one in use (*date*) ignored" | Discards it; heals when the host catches up |

The warning stays while the condition lasts: it clears when a later check verifies the source, or when the user resolves
it with **Review new key** or **Remove**. "Until reviewed" means that; there is no dismiss action. The catalog view
shows one notice, opening Settings › Sources, when a source is *Key changed*, *Invalid signature*, *Invalid catalog* or
*Unreachable*; *Offline* and *Older catalog rejected* appear only in Settings. Sources refresh at the official
catalog's moments (view start, **Retry**, flyout open more than 5 minutes after the last success,
`web/App.tsx:670-675,1238,1290-1296`) and on **Check again**, in parallel and never delaying the official load; there is
no timer. Only *Verified* private sources feed the automatic Novedades popup. The official feed keeps its existing
stale-copy behavior.

**Where in Settings (D6, decided).** The **Sources** tab (*Fuentes*) is after Local apps and before About. The tab
lists the official catalog as a read-only first row, then the private sources. Rows show the date and state, the
key ID in four groups of four uppercase hexadecimal digits, the last check, and counts such as “1 of 2 apps”
when a duplicate is ignored. The design system's Tabs can scroll horizontally when six labels do not fit.

**Add** (**Add private source**):

1. *Where and which key?* A web address (HTTPS, no credentials, query or fragment) or a file chosen in a native dialog
   with its `.sig` next to it, plus the public key, pasted or from a `.pub` file; the key id shows as soon as it parses,
   to compare with what the owner published.
2. **Check source.** Native fetches both files, verifies, parses and evaluates precedence, with progress and cancel (at
   most 8 s); nothing is stored. Errors are specific, such as another key (both ids shown) or the first catalog error.
3. *Preview*, with no images yet: an editable label suggested from the URL host or file name, the location, the key
   ID (copy without spaces; **Show full key**), the catalog date, apps (name, ID, version, action count), and warnings
   (duplicates with the winner named, no entry for this OS, install fields present but unused). **Add source** saves
   the cache and entry, and downloads images in the background. **Cancel** stores nothing.

**Review and remove.** **Review** opens a dialog with the location, key ID and full key, date, last check, warnings
and apps. **Check again** retries a source, and **Check all** is available in the tab. For *Key changed*, **Review**
compares the pinned and reported key IDs, then checks the key supplied by the user against the existing location.
**Replace key** swaps the key and cache together after previewing; it never adopts a key automatically. **Remove**
asks for confirmation with **Cancel** focused first. The source's catalog entries leave Catalog, Mis apps and
the widget; widget choices stay stored and apps installed on this PC or linked by Protocol ID are not removed.

## 8. Hosting

The signature gives integrity, not confidentiality: anyone who can fetch the files can read them. The same signed pair
works in both options, so the file tested locally is the file uploaded.

- **Unlisted HTTPS URL** for the real catalog: every PC picks up changes at its next refresh. Both files in one folder,
  served directly (no redirects). **Local file** to author and test the pair, or for one machine: both files in one
  folder on a fixed disk (D8); images still need HTTPS URLs (D7).
- Never put credentials, tokens or signed query strings in a URL: they are stored in `config.json`, shown in Settings and
  end up in logs, so Nexo rejects them in locations.
- In this phase leave `installerUrl`, `latestJsonUrl`, `updaterPublicKey` and `links.github` out: nothing reads them and
  anyone with the URL could read private repository URLs. Publish both files together, keep the secret key out of
  repositories and CI logs, protect it with a password and publish the public key and id out of band.

## 9. Decisions and hand-offs

**Decided in the review of #120:** **D1**, a sibling `privateSources` array (§5); **D3**, ignore a failing document and
keep serving the last verified copy with a warning (§7); **D6**, a Sources tab, its fit in 600 px checked in #121 (§7).

**Proposed, to confirm in review:**

| # | Proposal | Alternative, and why confirm |
| --- | --- | --- |
| D2 | `generatedAt` in the signed document, UTC with whole seconds (§3) | The trusted comment: authenticated, but `verify_reader` does not expose it |
| D4 | No query or fragment in install URLs; URLs up to 2048 bytes; image URLs name a DNS host (a name that resolves to a private address is not stopped); `generatedAt` at most 24 h ahead | Other bounds. Tightening later would invalidate published catalogs; relaxing is free |
| D5 | The numeric limits of §1 and §4 | Estimates until real catalogs exist |
| D7 | Keep "at least one of `iconUrl` and `artUrl`" | Make both optional (the app shows its initial); with the rule, even a file source needs one public HTTPS image per app |
| D8 | File sources follow the local-file policy: fixed disk, no links, no UNC (`native/local_apps/icons.rs:23-24`) | Allow network shares |
| D9 | Confirm the key by minisign id plus full key text (§2) | Add a fingerprint derived from the key bytes (a hash crate as a direct dependency; `sha2` is already in `Cargo.lock`) |
| D10 | *Invalid catalog* as a seventh state; a wrong freshness reference is fixed by remove and add | An "accept this older version" action: a security override that needs its own design |

### #121: hub

- **Core**: the `nexo-catalog` private parser, projection, schema and fixtures, splitting `validate_app`
  (`crate/src/lib.rs:635-705`) without changing what the official parser accepts and with every official test unchanged
  (`check_updater_key` and `check_date` are private today, `crate/src/lib.rs:486,515`). In native code, platform-neutral
  except the file dialog (`native/lib.rs:801`): a bounded fetch factored out of `NativeFeed::download`
  (`native/install_feed.rs:146-182`), key-id comparison and `verify_reader`, freshness, the cache, one refresh per
  source, the state machine of §7, images (extract the PNG and data-URL helpers private to `local_apps`,
  `native/local_apps/icons.rs:97,305-331`, and add JPEG and WebP) and the `Store` methods over `privateSources`.
- **Effective catalog** (§6): replace the `official_catalog()` callers on read-only paths and pass the merged list to
  `inspect` and `matched_apps`. Decide how private apps enter detection and open; recommended: a narrow input (`id`,
  `name`, `detection`, `version`) that leaves the official `CatalogApp` (`crate/src/lib.rs:44-45`) and the install path
  untouched. A missing or unreadable official cache must count as an empty official catalog there, not as an error
  (`nexo.appNoCatalog`, `native/apps.rs:94-97`), or private apps would vanish whenever it has not loaded.
- **Webview**: `HubApp.source` gains `private` plus the source id and label (`web/model.ts:25`,
  `web/catalog/mapping.ts:27`). Review the ten `source === 'official'` checks (`web/App.tsx:108,130,177,430,545`,
  `web/catalog/index.tsx:23,86,88,161`, `web/catalog/install/use-installs.ts:122`): Open also applies to private apps,
  Install, Update and install state stay official-only, and Close is not required by S6 (decide). Also the §4 banner and
  icon changes, `selectOfficialNews` over the merged catalog (`web/news/selection.ts:34-35`) and the Sources tab (es, en).
- **Checks and docs**: follow `AGENTS.md`; verify in the real WebView2 (ADR 0001, rule 6), including the six-tab bar;
  update `docs/catalog.md` and `docs/troubleshooting.md`. The test matrix is #121's, written from §2 to §7 (including
  older-Nexo config preservation and an unchanged CSP).

### #122: signing tool and first private catalog

[Sign and publish your private catalog](private-catalog.md) with the `nexo-private-catalog` CLI.

- **Tool**: validates with the same private parser (one implementation, for example a small binary in `nexo-catalog`),
  stamps `generatedAt` as the current UTC time in whole seconds, signs through the Tauri signer (no new crypto), writes
  `catalog.json.sig`, verifies the pair again before publishing and refuses a `generatedAt` not later than the last
  published one. It holds no secret, so it may live in this public repository; the private catalog and keys do not (§8).
- **First catalog**, ids `cadencia` and `criterio`, each equal to the app id the app sends when it registers with the
  hub ([protocol.md](protocol.md)). Per app: the required fields of §1, one public HTTPS image (D7), the exact protocol
  menu item ids as `actions` (up to 20) and, for `windows-x86_64`, `version`, `releasedAt` and `detection` with the
  exact installer `DisplayName`, `Publisher` and executable path, confirmed from the real installers as
  [catalog.md](catalog.md) requires. No install fields and no `links.github` (§8). Smoke-test the pair as a file source
  and as a URL source with a build that includes #121; the real catalog never enters this repository.

### #123: token for private repositories

- **Storage**: the operating system's credential store, per source; never in `config.json`, URLs or logs. Sent only to
  the source's own host and to asset-redirect hosts, which need an allow-list like `native/install_download.rs:172`.
- **Install fields on**: select by source id and app id and fetch a `FreshCatalog` per source; replace the egdev6
  release-asset rule with a per-source URL policy at selection time, checking install prerequisites (key present, asset
  name) there and not in the schema. Update detection from `latestJsonUrl` uses the token and the Tauri updater
  manifest format; installer verification (`verify_reader`, the `.sig` at `<installerUrl>.sig`) stays as it is.
- **Trust and UX**: the source key authenticates every `updaterPublicKey` it lists, so it becomes the install root of
  trust for that source; revisit rotation and revocation then. The token is entered and revoked in Settings › Sources,
  with 401 and 403 as a new source state. How private release assets are downloaded was not investigated.

## 10. Implementation notes: #121 (PR 1: crate and native; PR 2: the effective catalog)

### PR 1: crate and native

**Covers** S1 (the format, key pinning, signature and freshness checks of §1 to §3, on the native side), S4 (the state
machine of §7), S6 (the official parsers accept exactly what they did, config stays at version 4, `privateSources` is
preserved) and S7 (removing deletes the entry, then the cache, and touches no local app). **Not in PR 1:** the
effective catalog and the id-precedence warnings (S5), `private_catalog_apps`, open and detection of private apps (the
native half of PR 2, below), the webview and the Sources tab (the webview half of PR 2), and install and update (#123).

| Part | Where |
| --- | --- |
| Private profile, projection, `generatedAt` helpers, shape checks | `crates/nexo-catalog/src/lib.rs` (`parse_private_catalog_v5`, `project_private_catalog_v5`, `parse_generated_at`, `format_generated_at`, `check_private_url`, `check_updater_key`) |
| Schema and fixtures | `private-catalog.schema.json`, `fixtures/private-v5.json`, `fixtures/parity-private-v5.json` (100 cases, each with the error it must report) |
| Proof that the official parsers did not change | `tests/official_acceptance.rs` and `fixtures/official-acceptance.json`: the outcome of 2,701 documents on each official entry point, generated by the validator as it was before `validate_app` was split |
| Bounded fetch | `install_feed::read_bounded`, shared with `NativeFeed::download`; `private_sources/fetch.rs` |
| Key, signature id, verification, freshness | `private_sources/key.rs`, `verify.rs` |
| Cache, states, pictures | `private_sources/cache.rs`, `state.rs`, `images.rs`, with `image_formats.rs` shared with local icons |
| Config entries | `private_sources/entry.rs`; `Store::private_sources_raw` and `Store::mutate_private_sources` in `config.rs` |
| Operations and commands | `private_sources/service.rs`, `commands.rs` |

**Commands** (main window only; names as in §5). Errors are stable codes, `nexo.privateSource.*` or the
`nexo.config.save.*` of the config store.

| Command | Arguments | Result |
| --- | --- | --- |
| `private_source_pick_file` | `kind`: `"catalog"` or `"key"` | `{ token, name, keyId }` (`keyId` for a key), or `null` if cancelled |
| `private_source_check` | `{ location: { type: "url", value } or { type: "file", token }, key: { type: "text", value } or { type: "file", token } }`, or `{ sourceId, key }` to review a key | `{ status: "preview", token, location, keyId, publicKey, previousKeyId, sourceId, label, generatedAt, apps: [{ id, name, version }], warnings }` or `{ status: "failed", state }` |
| `private_source_confirm` | `token`, `label` (new sources only) | the source's row |
| `private_source_list` | none | rows |
| `private_source_refresh` | `id`, or none for every source at once | rows, as they are afterwards |
| `private_source_remove` | `id` | nothing |
| `private_app_image` | `appId`, `kind`: `"icon"` or `"art"` | a data URL, or `null` |

A row is `{ id, label, location, keyId, publicKey, addedAt, state, checkedAt, copy: { generatedAt, verifiedAt } | null,
apps: [{ id, name, version }] }`; `copy` and `apps` come from the verified copy that serves, in every state. A state is
`{ kind }` with `neverLoaded`, `verified`, `offline`, `unreachable`, `keyChanged` (`foundKeyId`), `invalidSignature`
(`problem`: `missing`, `malformed`, `legacy` or `mismatch`), `invalidCatalog` (`error`) or `olderRejected` (`received`,
`current`). Warnings are `{ kind: "noEntryForThisOs" | "installFieldsUnused", appId }`. After a refresh, a confirm or a
removal, and when pictures finish, native code emits `private-sources-changed` to the main window. Codes: `refused`,
`notFound`, `invalidLocation`, `invalidKey`, `invalidLabel`, `duplicateLocation`, `limitReached`, `expired`,
`storageFailed`, `sameKey`, `changed`, `fileMissing`, `fileRefused`, `dialogFailed`.

**Where this differs from, or settles, the text above**

- **A location is stored normalized.** The fetch requires the final URL to equal the requested one and the HTTP client
  reports the normalized form (`https://example.com` comes back as `https://example.com/`), so a location written
  otherwise would always fail. Locations are compared in that form. Picture URLs are requested in it too, and cached
  under the text the catalog wrote.
- **A key is accepted in either form:** the Tauri one-line base64 (`plugins.updater.pubkey`, what `tauri signer generate`
  prints) or the two lines of a minisign `.pub` file; the canonical text stored is the Tauri form.
- **A `.sig` is read without surrounding whitespace.** The Tauri signer writes none, but `verify_reader` refuses a
  trailing line break, so one is not part of the base64. The catalog bytes are never trimmed.
- **An eighth state, `neverLoaded`,** is what a source with no verified copy shows before any check in this run;
  *Unreachable* stays the result of a check that read nothing and had no copy. After a restart a source with a copy shows
  *Verified* with no `checkedAt` until the first check, because the copy is re-verified when read.
- **A cached copy is re-verified without the clock.** §3 says the reference is re-verified when read; the signature and
  the private profile are, but not the 24-hour future guard, so a clock set back does not make a copy unusable.
- **One 8 second budget covers both files of a URL source,** fetched together: a signature request with no answer within
  it is an *Offline* result, like any other missing answer. A signature that was answered with nothing usable (404,
  redirect, over 16 KiB, a link or a directory for a file source) is an *Invalid signature*.
- **Failures of a check are results, not command errors:** `private_source_check` returns `{ status: "failed", state }`
  so the webview can show the specific cause (both key ids for *Key changed*, the first catalog error), and a failed or
  cancelled check stores nothing and changes no source's state.
- **Pictures are fetched for the apps the copy serves on this platform,** not for every app of the document, since an
  app with no entry for this OS is not shown (PR 2 also leaves out the apps the precedence rule ignores), and for at
  most 128 pictures per source: each app's icon, then its art,
  so the first 64 apps get both. A signed catalog can list as many apps as fit in 2 MiB and each picture is a request
  from this PC to a host the catalog names; an app past the cap shows its initial, as one whose picture failed does. A
  source that already holds 16 MiB asks for nothing more, now or on any later pass. They are synced in the background
  after a confirm and after a refresh that replaced the copy, so a source that failed any check triggers no request.
  File names in `images/` are derived from hashes, never from the app id or the URL: ids such as `con` are reserved
  device names on Windows.
- **Work only ever applies to the source it was started for.** A refresh, a key review and a picture sync all wait for
  the network, and meanwhile the source can be removed, or removed and another added under the same id (the lowest
  unused number is reused). What they fetched is committed only if the stored entry is still the same source: same id,
  same key and same place (`PrivateSource::same_origin`; the label and the date added do not count). Otherwise a
  refresh fails with `notFound` and a key review confirm with `changed`, and nothing is written. A picture sync goes
  through a guard that is taken with the commit lock for every step that changes the source's folder (making it,
  storing a window of pictures, cleaning up) and that also requires that no newer picture work was scheduled for the
  source. So a removed source gets no folder back, a source added under the same id never receives the pictures of the
  one before, and an older sync never deletes what a newer one stored; a sync that found itself stale stops and does
  not clean up.
- **File sources need the Windows file system and dialog;** the policy (fixed disk, no links, no UNC) is implemented
  over the same file-system trait as local apps and tested with fakes, and every other platform refuses file sources.
  A path is also refused when any component is a name Windows reserves for a device (`con`, `nul`, `com1`, `lpt1`, with
  or without an extension such as `con.json`), because opening it would read the device and not a file. The commands
  are registered in the Windows handler list only, like the local-app commands.
- **`private_app_image` serves the pictures of the first source, in the order added, whose verified copy serves the app
  on this platform.** A later source with the same id is ignored whole (§6), so there is no fallback to its pictures
  when the first has none. How the official catalog ranks against private sources was left to the effective catalog; PR 2
  settles it below: the official catalog ranks first, and an id it provides has no private picture.
- **A generic save cannot touch `privateSources`, but corrupt-config recovery rewrites the document.**
  `Store::recover` writes a fresh document and keeps the old one as `config.json.bak`, as it does for `localApps`; the
  cache directories of the sources it dropped are deleted at the next start, and the sources are added again.
- **Not covered, as in the design:** a name that resolves to a private address is not stopped for pictures (D4), and the
  id is a label, not a fingerprint (D9).

### PR 2, native half: the effective catalog

**Covers** S3 (private apps are detected, opened and listed for the widget with their news and actions, and are never
installed or updated), S5 (an id another provider already has is ignored whole and the losing source says so) and S7
(removing a source takes its apps out of everything below and leaves linked local apps alone). The webview half
consumes the contract at the end of this part; no webview code changed here.

| Part | Where |
| --- | --- |
| Precedence, layers and the effective list | `private_sources/effective.rs` (`resolve`, `owners_after`, `read`, `Effective::build`, `official_ids`, `stored`) |
| Read-only paths over it | `apps.rs`: `Listing` (implemented by the official `Catalog` and by `Effective`), `effective_catalog`, `open_official_app`, `installed_apps`, `duplicate_candidates`, `quick_actions_catalog` |
| Widget rows | `quick_actions_apps.rs` (`CatalogApp::from_effective`, `Source::Private`) |
| Rows, previews, pictures, `private_catalog_apps` | `private_sources/service.rs`, `private_sources/commands.rs` |

**Decisions**

- **Narrow input.** A private app enters detection and open as an `EffectiveApp`: id, name, detection hint, provider,
  the address of its icon and its declared actions. It has no install field, and the official `CatalogApp`,
  `FreshCatalog` and every install and update function are untouched: `install_detection`, `update_detection`,
  `detect_catalog_app` and `detect_catalog_update` still take the official `Catalog`, and a test keeps the install and
  update files from naming private sources. The catalog's version is not part of the input because no read-only path
  compares it; `private_catalog_apps` carries it for display. `matched_apps`, `inspect`, `open_official` and
  `official_duplicates` work over a `Listing`, so the official catalog alone and the effective one go through the same
  code, and a test shows the effective catalog with no private source answers exactly as the official one does.
- **A missing or unreadable official cache is an empty official catalog** on the read-only paths, not
  `nexo.appNoCatalog`, and an unreadable configuration is no sources: private apps do not vanish because the official
  catalog has not loaded, and the official apps never depend on a private source. An id that no provider lists is
  `nexo.appNotOfficial` when opened, with or without the cache.
- **Detection over the merged list keeps the shared-match rule:** a private app whose hint equals an official app's, or
  another private app's, makes the installation unknown for both, as two official apps would. A private catalog cannot
  use this to open an official app's files.
- **Open** applies to every app of the effective catalog: the executable is resolved through the app's registry
  detection hint. In the widget, an app that is not detected is reached through a local app linked by protocol id, as
  for official apps (an installed catalog entry wins over a local one with the same id).
  `open_official_app` keeps its name and signature for the webview.
- **Close stays official-only.** S3 asks only that private apps can be opened. Closing acts on running processes
  resolved from a hint, which is a new capability for a catalog the user added, so `close_official_app` keeps reading
  the official catalog (`close_target` takes the official `Catalog`) and answers `nexo.appNotOfficial` for a private
  id. A connected app can still quit through the protocol (`close_connected_app`), which goes by connection and not by
  catalog. Closing private apps later means passing the effective catalog to `close_target`.
- **Install and update stay official-only:** `install_app` and `update_app` select from the official fresh catalog, so a
  private id is `notAvailable` before anything is detected, approved or downloaded. #123 will select by source.
- **Pictures follow the rule (§4).** A copy that was just accepted plans pictures only for the apps it serves, so no
  request goes to the host an ignored app names, and `private_app_image` returns `null` for an id the official catalog
  provides. An app that stops being ignored (the official catalog drops its id, or the source that owned it is removed)
  gets its pictures at its source's next refresh, which plans them again.
- **The widget gets private icons in its rows.** The widget cannot call `private_*` commands, so a private row's
  `iconUrl` is the data URL of the cached icon (never the address the catalog wrote), and absent when there is none.
  Reading the widget's list for a launch asks for no pictures.
- **A key review is judged at its source's own place:** after the sources before it, not after all of them.
- **`nexo.appNotOfficial` is still the native identifier.** The webview half updates the shared text to say “the
  catalog” rather than “the official catalog”.

**Contract for the webview.** Field names are camelCase and optional fields are `null` unless noted. Nothing here
carries a path, an install field, a picture address or raw bytes.

```ts
// Who provides an app.
type Provider = { kind: 'official' } | { kind: 'source'; id: string; label: string };

type SourceWarning =
  | { kind: 'noEntryForThisOs'; appId: string }
  | { kind: 'installFieldsUnused'; appId: string }
  | { kind: 'duplicateId'; appId: string; winner: Provider }; // the app is ignored whole

// private_source_list, private_source_refresh, private_source_confirm: the row of PR 1 and
interface SourceApp { id: string; name: string; version: string; actions: number; ignored: Provider | null }
//   apps: SourceApp[]            every app the copy lists for this OS, in the document's order
//   warnings: SourceWarning[]    for the copy in use: duplicates, no entry for this OS, unused install fields
// "1 de 2" = apps.filter((a) => a.ignored === null).length of apps.length. A source with no copy has neither.

// private_source_check, `status: 'preview'`: PR 1's preview, with the rule applied as if the source were
// last (a new source) or at its own place (a key review)
interface PreviewApp { id: string; name: string; version: string | null; actions: number; ignored: Provider | null }
//   apps: PreviewApp[]           `ignored` is always null for an app with no entry for this OS (version: null)
//   warnings: SourceWarning[]

// private_catalog_apps(): one entry per source, in the order added, even a source with no apps
interface PrivateCatalogSource {
  sourceId: string;
  label: string;
  state: SourceState;            // as in the rows
  apps: PrivateCatalogApp[];     // only the apps this source serves: those the rule does not ignore
}
interface PrivateCatalogApp {
  id: string; name: string; tagline: string; description: string; tags: string[];
  integrationLevel: 'full' | 'update' | 'launch';
  version: string;               // the catalog's version for this OS
  releasedAt: string; featured: boolean;
  links?: { github?: string; youtube?: string };      // omitted when there are none
  news: { id: string; title: string; text: string; publishedAt: string; kind: 'new' | 'featured' | 'update' }[];
  actions: { id: string; label: string; icon?: string; group?: string }[];   // [] when none are declared
  hasIcon: boolean; hasArt: boolean;   // the catalog declares one: ask private_app_image(appId, 'icon' | 'art')
}

// quick_actions_apps, for the widget: a row of a detected private app
//   source: 'catalog' | 'private' | 'local' | 'connected'
//   sourceId?: string; sourceLabel?: string      only on 'private' rows
//   iconUrl?: string                             'private' rows: data:image/(png|jpeg|webp);base64,… or absent
```

- **Authorization:** `private_catalog_apps` is main-window only like every private command: the widget is denied by the
  invoke guard and the command checks the window label itself. It reads and changes nothing.
- **When to ask again:** on `private-sources-changed` (a refresh, a confirm, a removal and the end of a picture sync emit
  it, as before; no new event) and after every load of the official catalog, because the official ids decide the rule
  and a private entry starts losing when the official catalog adds its id. Pictures that are not stored yet answer
  `null` from `private_app_image`: show the app's initial and ask again on the event. After a removal the remaining
  sources' newly served apps have no pictures until a refresh, which `private_source_refresh` starts.
- **Rendering:** names, taglines, descriptions, news, labels and action text come from a catalog the user chose to trust:
  render them as plain text, and open `links` only through `open_external`.
- **What the rest of the webview reads:** `installed_apps` observes private apps by id like official ones (`state`,
  `runningState`, `version`, `canOpen`, `openReason`). Open applies to a private app; Install, Update, install state and
  Close stay for `source === 'official'` apps. News of a source that is not *Verified* must not feed the automatic
  popup (§7). `local_apps_list` can now answer `duplicateOf` with a private app's id; the Local apps view looks the name
  up in the catalog list it is given and falls back to the id, so pass the private apps there too.

### PR 2, webview half

`web/catalog/use-private-catalog.ts` reads private apps and rows independently of the official web load and
again on native changes and after each official load. `web/catalog/mapping.ts` marks private apps with their
source ID and label; only the official projection participates in install and update. The widget consumes the
private data URL from its own native list, without access to the private-source commands. `web/settings/sources.tsx`
uses those commands to preview, save, check, re-pin and remove sources; a cancelled check discards its result
without confirming a token. The Spanish and English flows use the design system's Dialog and AlertDialog.

## Verification notes

Read and cited at commit `6e3b925`; nothing was built, run or tested when this was written, and only `docs/` changed.
Verified in #121 PR 1 (Tauri CLI 2.12.4): `tauri signer generate` prints the public key in the one-line Tauri format;
`tauri signer sign` writes `<file>.sig` as the base64 of a minisign signature file made in the prehashed (`ED`) mode, with
the trusted comment `timestamp:<unix>` and `file:<name>`; that signature verifies with `install_signature::verify_reader`;
and the key id read from the key record, as sixteen hex digits of the little-endian number, equals the id printed in the
comment of every key file used (`apps/hub/src-tauri/tests/fixtures/README.md` says how the fixtures were made). Not
verified: the `.pub` file name the CLI's `--write-keys` writes (#122 pins the commands); that minisign key ids are random
(§2). A Chromium check of the built hub with Barlow loaded showed all six Settings tabs without horizontal overflow
in Spanish and English at 600 px, and at 583 px to allow for a 17 px scrollbar. The native Windows dialogs,
clipboard behavior and layout in the actual WebView2 flyout still need the maintainer's check.
