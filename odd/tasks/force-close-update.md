# Force-close a running app to finish its update

Managed-app updates already ask the app to quit over IPC; when it refuses or does not exit, the update fails with `appStillRunning`.
This feature lets the user confirm a forced close inside Nexo so the same update continues without a new download.

## Specs

- S1. User request: "cuando descargamos una nueva versión de una app, podríamos forzar su cierre con un poppup de confirmación y poder instalar seguido?"
- S2. Decision (user): the force-close confirmation is a "Modal dentro de Nexo" (DS `AlertDialog`), not a native Windows dialog.
- S3. Decision (user): the initial update confirmation warns that the app will be closed, e.g. "¿Descargar y actualizar X 1.0 → 1.1 desde host? Se cerrará X para instalar."
- S4. When the polite close (`close_for_update`) does not end in `Closed`, the update keeps the verified installer, reports a new progress phase awaiting the force-close decision, and waits for the user's answer.
- S5. Accept: Nexo terminates exactly the processes whose image path matches the app executable, confirms the app is no longer running, then continues the existing revalidation and installer launch. If termination cannot be confirmed, the result is `appStillRunning` and the installer is cleaned up.
- S6. Decline, or cancel while waiting: the update ends as today (`appStillRunning` for decline, `cancelled` for cancel) and the installer is cleaned up. Nothing is killed.
- S7. The modal warns that unsaved changes in the app may be lost; its texts exist in es and en.

## Tasks

- T1 (S4-S6) Backend: force-close phase, decision wait, `answer_force_close` command, exact-PID termination, Rust tests. Route: inline. Commit: a73ec52.
- T2 (S2, S7) Frontend: phase handling, DS `AlertDialog`, answer wiring, es/en texts, tests. Route: inline. Commit: d7d3acf.
- T3 (S3) Initial update confirmation text warns about the close, with its tests. Route: inline. Commit: d7d3acf.
- T4 Verification (Risk item 1: killing a process can lose unsaved user data). Route: gentle-ai-verify. Commit: the fix commit that adds L8 (after a73ec52).

## Log

- L1. User: "un ajuste, cuando descargamos una nueva versión de una app, podríamos forzar su cierre con un poppup de confirmación y poder instalar seguido?"
- L2. Exploration: the close is graceful only (IPC quit, 5s); any other outcome returns `AppStillRunning` and deletes the installer (`install_service.rs` transaction, Closing phase). There is no kill anywhere.
- L3. User decisions: confirmation popup = "Modal dentro de Nexo"; initial warning = "Sí (Recomendado)".
- L4. T1 backend contract (implemented, Linux tests green; Windows clippy/tests pending):
  - New progress phase `awaitingForceClose`, emitted after `closing` when the polite close fails. After an accepted answer the backend emits `closing` again, then `installing`/`detecting` as before.
  - New Windows-only Tauri command `answer_force_close` with args `{ id: string, accept: boolean }`, returning `{ status: 'answered' | 'notWaiting' }`. Only the `main` window may answer.
  - Decline → the pending `update_app` resolves `{ status: 'appStillRunning' }`. Cancel (`cancel_install`) while waiting → `{ status: 'cancelled' }`. Accepted but the exit is not confirmed → `{ status: 'appStillRunning' }`.
- L5. T3 implemented: update.confirm body es "¿Descargar y actualizar {app}: {currentVersion} → {version} desde {host}? Se cerrará {app} para instalar." / en "Download and update {app}: {currentVersion} → {version} from {host}? {app} will be closed to install it."
- L6. T2 implemented by gentle-ai-worker: one `ForceCloseDialog` in FlyoutPanel (`catalog/install/force-close-dialog.tsx`), `answerForceClose` in `use-installs.ts`, and es/en `install.forceClose.*` plus `install.phase.awaitingForceClose`; frontend 610/610 passing. First Windows run (before the T3 text edits): clippy passed, 336 tests passed.
- L7. Final Windows run: clippy --workspace --all-targets -D warnings passed, cargo test --workspace passed (336 lib tests), cargo fmt --check passed.
- L8. T4 gentle-ai-verify: S1-S7 met, no blockers. Advisory fixed: an undelivered force-close answer now cancels the waiting update (use-installs.ts), with tests; three of the verifier's probes added as Rust regression tests. Frontend 612/612, Rust lib 328/328 (Linux).
