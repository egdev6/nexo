# Test fixtures

Everything here is **test data**. Nothing in this folder is a key, a secret or a catalog that
means anything outside the tests. No private key is stored anywhere in this repository.

## Upstream signature vectors

`tauri-test.pub`, `tauri-test.sig.txt`, `minisign-test.pub` and `minisign-legacy.sig.txt` are public
test vectors from `tauri-plugin-updater` 2.14.0 and `minisign-verify` 0.3.0. They cover the installer
signature verifier (`install_signature_tests.rs`) and the key-id derivation of private sources
(`A49EF4746FA6E6D7` and `E7620F1842B4E81F`, as the comments of those files say).

## `private-source/`: signed private catalogs

The documents and signatures the private-sources tests verify with the real `verify_reader`
(docs/private-sources.md sections 2 and 3).

| File | What it is |
| --- | --- |
| `key-a.pub`, `key-b.pub` | The public keys of two **throwaway** pairs, in the Tauri format (the one-line base64 that goes in `plugins.updater.pubkey`). Key A is the key a source pins; key B is the "rotated" key. |
| `catalog-1.json` | `generatedAt` 2026-12-01T09:30:00Z: `example-app` 1.0.0 and `second-app`. |
| `catalog-2.json` | 2026-12-02T10:00:00Z: a newer `example-app`, `second-app` and `third-app`. |
| `catalog-equal.json` | The same `generatedAt` as `catalog-1.json`, other content: a refresh with it is accepted. |
| `catalog-older.json` | 2026-11-30T08:00:00Z: earlier than `catalog-1.json`, so a rollback. |
| `catalog-invalid.json` | Validly signed by key A, but an app id breaks the private profile. |
| `*.json.sig` | The signature of each document by key A, as `tauri signer sign` writes it. |
| `catalog-1.keyb.sig`, `catalog-2.keyb.sig` | The same documents signed by key B. |

The tests read key ids from the public keys (and cross-check them against the id in each key's
comment), so regenerating everything changes no test.

### Regenerating

Edit a `catalog-*.json`, then, after `npm ci` in `apps/hub` (it provides the Tauri CLI):

```sh
apps/hub/src-tauri/tests/fixtures/private-source/regenerate.sh
```

The script generates two fresh key pairs with `tauri signer generate`, keeps the private keys in
shell variables only (protected by a throwaway password, never written to disk), signs the
documents with `tauri signer sign` and keeps only the public keys and the signatures. Commit the
documents, `.sig` files and `key-*.pub` together. The signatures cover the exact bytes of the
documents, so do not reformat them by hand; the tests normalize line endings the way a host would
serve them, so a checkout that converts them does not break verification.

## `images/`: real encoder output

Tiny pictures (16 by 12) made with ffmpeg 8.0.1 for `image_formats_tests.rs` and the private
source picture tests:

```sh
src="testsrc=size=16x12:rate=1"
ffmpeg -f lavfi -i "$src" -frames:v 1 sample.png
ffmpeg -f lavfi -i "$src" -frames:v 1 -c:v mjpeg -q:v 5 sample-baseline.jpg
ffmpeg -f lavfi -i "$src" -frames:v 1 -pix_fmt yuvj420p -c:v ljpeg sample-lossless.jpg
ffmpeg -f lavfi -i "$src" -frames:v 1 -c:v libwebp -quality 50 sample-lossy.webp
ffmpeg -f lavfi -i "$src" -frames:v 1 -c:v libwebp -lossless 1 sample-lossless.webp
ffmpeg -f lavfi -i "color=c=red@0.5:size=16x12:rate=1,format=rgba" -frames:v 1 -c:v libwebp -quality 50 sample-alpha.webp
ffmpeg -f lavfi -i "$src" -frames:v 2 -c:v libwebp_anim -loop 0 sample-animated.webp
```

`sample-lossless.jpg` (a lossless-mode JPEG) and `sample-animated.webp` exist to be refused.
