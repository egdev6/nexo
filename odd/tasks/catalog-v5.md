# Catalog v5 for widget actions and a longer result window (#77 follow-up to #75)
> Objective: publish catalog-declared widget actions without breaking installed Nexo 0.3.0, and wait long enough for app action results on cold start.
> Branch feat/catalog-v5 (from origin/main 98ed29d). Delivery: one Nexo PR; then the catalog repo publishes v5/catalog.json (separate repo, separate consent). Runner: scripts/check.sh --windows.

## Specs

- S1 (user): "Endpoint v5 nuevo (recomendado)" = "schemaVersion 5 = v4 + actions en v5/catalog.json; el próximo Nexo lee v5 (y v4 como respaldo). v4 queda intacto para 0.3.0. Cambio en Nexo + en el repo del catálogo."
- S2 (user): "Subir a 30 s (recomendado)" = "Cubre el arranque en frío; el widget muestra «ejecutando…» mientras tanto y el resultado al llegar."
- S3 (evidence): Nexo v0.3.0 parses catalog v4 with `deny_unknown_fields` (crates/nexo-catalog/src/lib.rs) and the same key check in apps/hub/src/catalog/format.ts, so `actions` must never appear in the published v4 endpoint; docs/catalog.md: "Do not replace a versioned endpoint".
- S4 (Antena session, for the catalog repo later): Antena catalog actions (idle labels): [{"id":"open","label":"Abrir el panel","icon":"open","group":"Ventanas"},{"id":"prompter","label":"Abrir el prompter","icon":"note","group":"Ventanas"},{"id":"dock","label":"Abrir el dock","icon":"open","group":"Ventanas"},{"id":"browser","label":"Abrir en el navegador","icon":"open","group":"Ventanas"},{"id":"stream","label":"Iniciar directo","icon":"play","group":"Directo"},{"id":"record","label":"Iniciar grabación","icon":"record","group":"Directo"}]

## Tasks

- T1 (S1, S3) Catalog v5 schema/parsers (Rust + TS): v5 = v4 + `actions`; v4 parser back to the exact v0.3.0 contract (rejects `actions`); hub loads v5 endpoint, falls back to v4 when v5 is missing (404) or unreadable; cache keeps working; docs/catalog.md — worker — status: pending
- T2 (S2) Result window 30 s + widget "running…" state while awaiting a result — same worker — status: pending
- T3 (S4) Catalog repo: add v5/catalog.json with Antena actions (v4 untouched) — parent, after consent — status: pending

## Log

- L1: Antena session (egdev6/antena#398) asked to declare its actions in catalog v4 and asked Nexo's action_result timeout (10 s; its cold worst case ~25 s). Parent found S3 (adding actions to v4 would break Nexo 0.3.0). Maintainer decisions S1, S2; local apps: "Sí, opción A + traspaso" (handoffs sent to the Cadencia and Criterio sessions).
