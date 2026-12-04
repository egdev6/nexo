# Private signed catalog sources — design (#120)
> Objective: specify private catalog v5 sources (HTTPS URL or local file) signed with minisign/ed25519, key pinned when added, so the maintainer's private apps (Cadencia, Criterio) appear in Nexo with news and actions. Install/update from private repos comes with the token (#123).
> Branch docs/private-sources (from origin/main). Delivery: one PR with docs/ spec (+ optional design/ artboard). Design-only: no product code.

## Specs

- S1 (user, roadmap decisions): "Mis apps privadas (recomendado)" = "Cadencia, Criterio y futuras apps no públicas: que Nexo las liste, instale, actualice y conozca sus acciones sin publicarlas en el catálogo oficial."
- S2 (user): "Un catálogo v5 propio (recomendado)" = "Un archivo con el mismo formato que el oficial (URL HTTPS o archivo local). Reutiliza parser, validación y UI del catálogo."
- S3 (user): "Firma de la fuente (recomendado)" = "El dueño firma el catálogo con una clave (como el updater de Tauri) y el usuario fija la clave pública al añadir la fuente. Detecta manipulación y cambios de dueño."
- S4 (user): "Más adelante (recomendado)" = token for private repos in a later issue (#123).
- S6 (user, phase 1): "Instalar opcional (recomendado)" = "En fuentes privadas los campos de instalación son opcionales: la app se lista, se detecta si está instalada y se abre, sin botón Instalar/Actualizar hasta el token (#123)."
- S7 (user): "Gana el oficial y avisa (recomendado)" = "El oficial (y luego la fuente añadida primero) gana; la entrada repetida se ignora y Ajustes lo muestra como aviso en esa fuente."
- S8 (user): "Sí, con fecha creciente (recomendado)" = "El catálogo privado lleva una fecha de generación firmada; Nexo rechaza uno más antiguo que el que ya tiene en caché."
- S9 (user): "El nativo los descarga (recomendado)" = "Se descargan y validan junto con la fuente y llegan a la UI como data URL, sin abrir la CSP."
- S5 (issue #120 acceptance): spec in docs/ (format, signature, key pinning and rotation, `sources` model); id-conflict precedence and source states (verified, offline, invalid signature, key changed); UI flow draft; open decisions listed for #121, #122, #123.

## Tasks

- T1 (S1-S5) Phase 1 exploration: requirements of the private apps + inventory of catalog/sources/signature code — parent + explorer — status: done (L2, L3)
- T2 (S3, S5, S6, S8, S9) Phase 2 security and format — writer mx9iqwlx-t-awcn/mx9kbtlx-u-xvqz — status: done
- T3 (S5, S7) Phase 3 UI and data model — same writer — status: done
- T4 (S5) Phase 4 spec in docs/, decisions listed, PR — parent — status: done (PR pending merge)

## Log

- L1 (user): "vamos alla" (next milestone), roadmap decisions S1-S4, "si" to publish nexo-roadmap-v1.14 and "si" to start #120. #120 in progress (egdev6, status:in-progress), branch docs/private-sources.
- L2: Explorer mx9iik09-s-amiu (read-only map): official URLs hard-coded in loader.ts:14,16 and install_feed.rs:13,15; single cache catalog-v4.json (catalog_cache.rs:10); native views read only that cache (apps.rs official_catalog()). config.rs Source{id,label,kind,location}; sanitize_sources drops non-"official" kinds; patch_with returns nexo.config.sourceSelectionRequired for new located sources (a dedicated add command was anticipated, not built); no Settings UI for sources. Signature: minisign-verify 0.3 via install_signature::verify_reader(key, sig, reader) (Tauri key/sig format, prehashed ED only, trusted comment not inspected → no rollback protection). Merge: quick_actions_apps merge_apps BTreeMap by bare id (catalog beats local); install_feed select(id) by bare id → same id in two sources would collide. Install path: nexo-catalog check_release_asset_url requires github.com/egdev6/<repo>/releases/download/... and parsing rejects the whole document otherwise; install needs updaterPublicKey; downloads allow only GitHub asset redirect hosts. CSP connect-src/img-src only egdev6.github.io; native HTTP client is https-only with no host allowlist → fetching/verifying private sources natively and serving over IPC avoids widening the CSP; remote images would still be blocked.
- L3: Parent proposed requirements R1-R5 (private source = catalog v5 at HTTPS URL or local file + catalog.json.sig, key pinned at add with short key id shown; native fetch + verify + per-source cache, served over IPC; apps appear in Catálogo/Mis apps/widget with news and actions, local apps link by protocol id; visible states verified/offline(cache)/invalid signature/key changed, the last two not used until reviewed; add/remove in Settings with a preview before trusting). Maintainer answered the four conflicts with S6-S9; requirements accepted.
- L4: Spec docs/private-sources.md written (710 lines) with decisions D1-D10; maintainer chose D1 "Lista aparte privateSources (recomendado)" (sibling array kept by older Nexo, config stays v4), D3 "Última copia válida + aviso (recomendado)" (failing documents ignored, last verified copy served with a warning until the condition clears), D6 "Pestaña nueva «Fuentes» (recomendado)", and trimming "Sí, a lo esencial (recomendado)". Final doc: 350 lines, 69 code citations checked in range; D2, D4, D5, D7-D10 left as "proposed, to confirm in review". New findings for #121: catalogBannerUrl hard-codes the official host (private ids would leak there), the widget drops data: icon URLs for catalog apps, verify_reader cannot tell another key from tampering (compare key ids first), write_catalog_cache is webview-callable (private caches must not use it), a missing official cache errors every native read path. docs/catalog.md links the new doc.
