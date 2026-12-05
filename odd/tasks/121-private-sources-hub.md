# Private signed catalog sources in the hub (#121)
> Objective: implement docs/private-sources.md in the hub: add/verify/remove private catalog v5 sources (HTTPS URL or local file + minisign signature, pinned key) and show their apps, news and actions; open only, no install/update (#123).
> Branches: feat/private-sources-core (PR 1: crate + native), then PR 2 (effective catalog + webview + Sources tab). Plan: https://github.com/egdev6/nexo/issues/121#issuecomment-7426798609. Runner: cargo test/clippy/fmt, Vitest, biome, ds:doctor, scripts/check.sh --windows; real WebView2 check (ADR 0001 rule 6).

## Specs

- S1 (spec): docs/private-sources.md §1–§8 and §9 "#121: hub" are the source of truth; proposed values D2, D4, D5, D7–D10 apply as written there unless the maintainer changes them.
- S2 (published plan, acceptance): "Una fuente privada firmada (archivo o URL HTTPS) se añade desde Ajustes › Fuentes: muestra una vista previa con la etiqueta, el id de la clave y las apps antes de confirmar, y queda guardada en `privateSources`."
- S3: "Sus apps aparecen en Catálogo, Mis apps y el widget con sus novedades y acciones. Se pueden abrir, pero no instalar ni actualizar."
- S4: "Firma inválida, clave cambiada, catálogo inválido o documento anterior: el documento nuevo se ignora, sigue la última copia verificada y la fuente muestra un aviso hasta que la condición desaparece."
- S5: "Un id repetido con el catálogo oficial u otra fuente se ignora y se avisa en la fuente que pierde."
- S6: "El parser oficial acepta exactamente lo mismo que antes, y la CSP y `config.json` versión 4 no cambian. Un Nexo anterior conserva `privateSources`."
- S7: "Quitar la fuente borra su caché y sus apps; las apps locales vinculadas no se ven afectadas."
- S8 (user): "Canvas primero (recomendado)" = "Un artboard de Ajustes › Fuentes con añadir, vista previa y estados; lo apruebas antes de la PR 2. No bloquea la PR 1."

## Tasks

- T0 (S2, S4, S8) Artboard design/nexo-sources/ (Settings › Fuentes: list, add + preview, states) — design worker mx9lmopw-v-bo4l — status: done, awaiting maintainer approval (canvas nexo-sources)
- T1 (S1, S4, S6, S7) PR 1: nexo-catalog private parser/projection/schema/fixtures; native bounded fetch, key-id check + verify_reader, freshness, per-source cache, state machine, images, Store methods + commands over privateSources — worker mx9lmopz-w-1z72 — commits af31df7, 53e1207, e795751 — status: done; verified (independent, no blockers), fixes a44ca25, check.sh --windows green; delivered as one PR with a commit guide
- T2 (S2, S3, S5, S7) PR 2: effective catalog merge + precedence, open/detection for private apps, webview source 'private', banners/icons, news, widget, Sources tab — status: pending (after T0 approval and T1)
- T3 (S1-S7) Docs, manual check with a sample signed source, close — parent — status: pending

## Log

- L1 (user): "mergeada" (#124, #120 closed); plan approval "Sí, publícalo y arranca (recomendado)" and S8. Plan published as #121 revision comment; #121 assigned to egdev6, status:in-progress; index row "en curso"; no overlapping PRs. Branch feat/private-sources-core from origin/main 0410a61.
- L2 (design): design/nexo-sources/01-ajustes-fuentes.html (Ajustes › Fuentes: lista, añadir con vista previa, estados, revisar clave, quitar), 14 scenarios, 91/91 flow checks, AA contrast, six tabs fit in 600 px in Chromium (25 px spare ES; DS Tabs scroll if not). Open design questions: Revisar as dialog vs expanding row; indeterminate "Comprobando"; empty label suggestion; key id format; "2 apps" vs "1 de 2"; raw vs translated technical error.
- L3 (PR 1 core): nexo-catalog private profile (parse_private_catalog_v5, private schema, 100-case parity fixture, official_acceptance over 2,701 docs × 4 entry points proving unchanged official acceptance); image_formats shared (PNG differential 7,412 inputs/4,812 data URLs 0 diffs) + JPEG/WebP header validation; native private_sources/* (fetch read_bounded, key id before verify_reader, freshness, per-source cache re-verified on read, 8-state machine incl. neverLoaded, images, privateSources Store methods, main-window commands private_source_pick_file/_check/_confirm/_list/_refresh/_remove + private_app_image, event private-sources-changed). No new dependency. hub lib 561 tests (412 before), catalog 45 (34 before). Spec corrections recorded in docs §10 (normalized locations, key paste formats, .sig whitespace, neverLoaded, cache skips future guard, check failures as results, images only for served platform, recover drops privateSources). Windows-only code not compiled by the worker. Size: ~13k authored lines (about two thirds tests/fixtures) → delivery shape to decide.
- L4: Independent verify mx9o4nel-x-56m9 (risk items 1, 2): no blockers; S1, S4, S6, S7 met; official parser proven unchanged (golden passes on origin/main, fails when an official rule is relaxed). Should-fix: refresh commit matched id+key only (remove + re-add same id/key at another location got the old document); picture folder race on remove/re-add; picture budget kept downloading past 16 MiB. Worker mx9obrp8-y-un36 fixed all (plus the same class in key-review confirm), added probes C (image noise/truncation, fixed seed), E (location policy, Windows device names now rejected), F (picture URL policy) as regression tests; RED observed for D, repin, picture race, budget/cap; hub lib 586 tests. Commit a44ca25. check.sh --windows green. Maintainer: "Una PR con guía por commits".
