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

- T0 (S2, S4, S8) Artboard design/nexo-sources/ (Settings › Fuentes: list, add + preview, states) — design worker — status: in progress
- T1 (S1, S4, S6, S7) PR 1: nexo-catalog private parser/projection/schema/fixtures; native bounded fetch, key-id check + verify_reader, freshness, per-source cache, state machine, images, Store methods + commands over privateSources — worker — status: in progress
- T2 (S2, S3, S5, S7) PR 2: effective catalog merge + precedence, open/detection for private apps, webview source 'private', banners/icons, news, widget, Sources tab — status: pending (after T0 approval and T1)
- T3 (S1-S7) Docs, manual check with a sample signed source, close — parent — status: pending

## Log

- L1 (user): "mergeada" (#124, #120 closed); plan approval "Sí, publícalo y arranca (recomendado)" and S8. Plan published as #121 revision comment; #121 assigned to egdev6, status:in-progress; index row "en curso"; no overlapping PRs. Branch feat/private-sources-core from origin/main 0410a61.
