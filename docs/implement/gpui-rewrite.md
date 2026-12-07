# GPUI rewrite (replace Tauri + React)

Goal: full feature parity with the Tauri app, UI in GPUI (`gpui` + `gpui-component`), backend reused.
Branch: `feat/gpui-rewrite`, cut from `main`.

Status (2026-12-07): phases 1 to 6 are implemented; the Tauri and React stack is removed and the version is 2.0.0. Open items: the CI and release workflows have not run on GitHub; the Windows build and the signing and notarization steps are unverified; there is no Linux build and no Windows exe icon.

## Prerequisite

Full Xcode installed and selected (`xcrun --find metal` must resolve). GPUI compiles Metal shaders on macOS.

## Reuse vs rewrite

- Reuse unchanged: `vault`, `s3`, `s3_ops`, `transfer_*`, `multipart_upload`, `ranged_download`, `presign`, `text_doc`, `text_s3`, `text_file`, `local*`, `remember`, `key_store`, `settings`, `unlock_throttle`, `profile_rules`, `transfer_settings`, `aws_config`, `about`, `app_error`.
- Drop: `lib.rs` Tauri glue, `tauri-plugin-*`, `src/` (React), Vite, npm, `tauri.conf.json`, `capabilities/`.
- Port from TypeScript to Rust (pure logic, with its tests): selection, sort, `parse_location`, `local_path`, panel split and column rules, drag-drop rules, context menu items, `queue_logic`, `reload_state`, `csv`, `json_tools`, `text_kind`, `presign_logic`, `idle_timer`, `validate_profile` (shared `validation_cases.json`).

## Phases (one sub-agent each, TDD, independent review on `git diff main...HEAD`)

1. **Workspace.** Split into `crates/core` (backend modules, no UI) and `crates/app` (GPUI). Window opens, vault state wired, EventSink replaced by a channel into the UI.
2. **Security and profiles.** Master-key screen with unlock wait, profiles list and form (per-field errors, Import from AWS CLI), auto-lock, Remember on this device, launch unlock.
3. **Browser.** Dual pane with virtual list, sortable and resizable columns, splitter, path field with recents, selection (range, toggle, pattern, rubber band), context menu, reload triggers, last location.
4. **Operations.** F5/F6/F7/F8 plan, conflicts and delete dialogs, new folder, rename, transfer queue panel, in-app drag-drop, OS file drop.
5. **Viewer and extras.** F3/F4 text viewer and editor (gpui-component editor), JSON tools, CSV grid with cell edit, presign dialogs, About.
6. **Release (done).** Update check against GitHub Releases instead of the Tauri updater (no self-replacing install), shell scripts in `packaging/` for the macOS app, DMG, signing and notarization, a Windows zip, new `ci.yml` and `release.yml`; `src/`, `src-tauri/`, Vite and npm deleted; README, CHANGELOG and `docs/claude/*` rewritten.

## Acceptance

Each phase: `cargo test` green, pure-logic tests ported 1:1 from the vitest suite, the app launched and the phase's screens checked by hand. Phase 6 ends with no Tauri or Node dependency left.

## Risks

- No ready code editor with CodeMirror's feature set; gpui-component's editor must cover view, edit, JSON validation.
- OS file drop and native dialogs differ per platform; verify on macOS and Windows.
- `gpui` 0.2.x API still changes between releases; pin exact versions.
