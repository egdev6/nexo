# Private signed catalog sources — design (#120)
> Objective: specify private catalog v5 sources (HTTPS URL or local file) signed with minisign/ed25519, key pinned when added, so the maintainer's private apps (Cadencia, Criterio) appear in Nexo with news and actions. Install/update from private repos comes with the token (#123).
> Branch docs/private-sources (from origin/main). Delivery: one PR with docs/ spec (+ optional design/ artboard). Design-only: no product code.

## Specs

- S1 (user, roadmap decisions): "Mis apps privadas (recomendado)" = "Cadencia, Criterio y futuras apps no públicas: que Nexo las liste, instale, actualice y conozca sus acciones sin publicarlas en el catálogo oficial."
- S2 (user): "Un catálogo v5 propio (recomendado)" = "Un archivo con el mismo formato que el oficial (URL HTTPS o archivo local). Reutiliza parser, validación y UI del catálogo."
- S3 (user): "Firma de la fuente (recomendado)" = "El dueño firma el catálogo con una clave (como el updater de Tauri) y el usuario fija la clave pública al añadir la fuente. Detecta manipulación y cambios de dueño."
- S4 (user): "Más adelante (recomendado)" = token for private repos in a later issue (#123).
- S5 (issue #120 acceptance): spec in docs/ (format, signature, key pinning and rotation, `sources` model); id-conflict precedence and source states (verified, offline, invalid signature, key changed); UI flow draft; open decisions listed for #121, #122, #123.

## Tasks

- T1 (S1-S5) Phase 1 exploration: requirements of the private apps + inventory of catalog/sources/signature code — parent + explorer — status: done (L2), requirements pending maintainer validation
- T2 (S3, S5) Phase 2 security and format — status: pending
- T3 (S5) Phase 3 UI and data model — status: pending
- T4 (S5) Phase 4 spec in docs/, decisions listed, PR — status: pending

## Log

- L1 (user): "vamos alla" (next milestone), roadmap decisions S1-S4, "si" to publish nexo-roadmap-v1.14 and "si" to start #120. #120 in progress (egdev6, status:in-progress), branch docs/private-sources.
- L2: Explorer mx9iik09-s-amiu (read-only map): official URLs hard-coded in loader.ts:14,16 and install_feed.rs:13,15; single cache catalog-v4.json (catalog_cache.rs:10); native views read only that cache (apps.rs official_catalog()). config.rs Source{id,label,kind,location}; sanitize_sources drops non-"official" kinds; patch_with returns nexo.config.sourceSelectionRequired for new located sources (a dedicated add command was anticipated, not built); no Settings UI for sources. Signature: minisign-verify 0.3 via install_signature::verify_reader(key, sig, reader) (Tauri key/sig format, prehashed ED only, trusted comment not inspected → no rollback protection). Merge: quick_actions_apps merge_apps BTreeMap by bare id (catalog beats local); install_feed select(id) by bare id → same id in two sources would collide. Install path: nexo-catalog check_release_asset_url requires github.com/egdev6/<repo>/releases/download/... and parsing rejects the whole document otherwise; install needs updaterPublicKey; downloads allow only GitHub asset redirect hosts. CSP connect-src/img-src only egdev6.github.io; native HTTP client is https-only with no host allowlist → fetching/verifying private sources natively and serving over IPC avoids widening the CSP; remote images would still be blocked.
