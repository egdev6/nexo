# Signing tool and first private catalog (#122)
> Objective: a signing tool for private catalogs (validate with the private parser, stamp generatedAt, sign via the Tauri signer, re-verify, refuse non-advancing generatedAt) + docs; icons in egdev6/nexo-catalog; the maintainer's first private catalog (Cadencia, Criterio) as a local file source.
> Branch feat/private-catalog-signer. Plan: https://github.com/egdev6/nexo/issues/122#issuecomment-7435746619. Delivery: one Nexo PR (tool + docs) and egdev6/nexo-catalog icons PR. The private catalog and keys never enter any repo.

## Specs

- S1 (spec docs/private-sources.md §9 "#122"): "validates with the same private parser (one implementation, for example a small binary in `nexo-catalog`), stamps `generatedAt` as the current UTC time in whole seconds, signs through the Tauri signer (no new crypto), writes `catalog.json.sig`, verifies the pair again before publishing and refuses a `generatedAt` not later than the last published one. It holds no secret, so it may live in this public repository; the private catalog and keys do not (§8)."
- S2 (user): "Archivo local (recomendado)" = the private catalog lives in a local folder of the maintainer and is added as a file source.
- S3 (user): "Iconos en nexo-catalog" = Cadencia and Criterio icons in egdev6/nexo-catalog icons/<id>.png.
- S4 (evidence): Cadencia and Criterio are not installed with an installer on the maintainer's machine (no Uninstall entries in HKCU/HKLM) → no detection in the first catalog; they link to local apps by protocol id.

## Tasks

- T1 (S1) Signing tool + tests + docs — worker — status: in progress
- T2 (S3) Icons PR in egdev6/nexo-catalog — parent — status: done (PR open)
- T3 (S2, S4) Maintainer generates the key and signs the real local catalog — maintainer + parent — status: pending (after T1, T2)
- T4 End-to-end check in Nexo, close #122 — status: pending

## Log

- L1 (user): "si" to publish the #122 plan, start phases 1-2 and read icons from /home/egdev/proyectos/cadencia and /home/egdev/proyectos/criterio. Plan published (#122 comment), #122 in progress (egdev6), index row "en curso". Icons: Cadencia desktop/src-tauri/icons/client.png (256×256) downscaled to 128×128 with ffmpeg lanczos; Criterio desktop/src-tauri/icons/128x128.png as is.
