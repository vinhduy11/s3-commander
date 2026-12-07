# Project structure

Cargo workspace at the root: `crates/core` (backend, no UI) and `crates/app` (the GPUI binary), plus `packaging/` (release scripts) and `docs/`. The Tauri shell and the React frontend were removed in 2.0.0 (history in `CHANGELOG.md`).

```
├── Cargo.toml            # workspace root: members, dev/release profiles
├── Cargo.lock
├── crates/core/          # s3-commander-core: all backend modules, no UI dependency
│   ├── tests/data/validation_cases.json # shared profile validation table, read by core and app tests
│   └── src/
│       ├── update_logic.rs  # update check rules: versions, GitHub release JSON, platform asset, state machine, launch gate, status line
│       ├── update_check.rs  # ReleaseSource trait (fake in tests), check_for_update, GithubSource over the SDK's HTTPS client
│       ├── app_state.rs  # AppState: vault, throttle, S3 client cache, transfer queue, keychain; plain methods (vault_status, create, unlock, lock, client_for, list_buckets, list_dir, local_list_dir, local_home, local_stat_paths, transfer_preview/start/cancel/retry/dismiss/list, items_delete, folder_create, item_rename)
│       ├── channel_sink.rs # ChannelSink: EventSink that sends JobEvent over a tokio unbounded channel to the UI
│       └── app_state_viewer.rs # AppState methods of the viewer and extras (phase 5a): local_text_open/save, s3_text_open/save, write_text_file, presign_preview, presign_urls, config_dir, about_info (framework version passed in), open_config_dir (the opener is a closure)
│   (app_state.rs also holds profile, settings, remember, unlock-wait and AWS import methods)
├── crates/app/           # s3-commander-app: GPUI binary (gpui =0.2.2, gpui-component =0.5.1)
│   ├── assets/tokens.css # reference design tokens that theme_tests checks the palette against
│   ├── assets/icons/     # SVG icons (16px grid, stroke, tinted by colour at draw time)
│   ├── examples/seed_demo.rs # screenshot helper: creates a sandbox vault with demo profiles
│   └── src/
│       ├── main.rs       # window, data dir (S3C_DATA_DIR override), sandbox dev autopilot
│       ├── app_shell.rs  # root view: launch unlock, master key -> profiles/browser, Lock, idle tick, job-event consumer
│       ├── theme.rs, theme_tests.rs # design tokens of assets/tokens.css (light and dark palettes, scales), applied to the gpui-component Theme; follows the OS appearance; tests: contrast >= 4.5:1, tokens match tokens.css
│       ├── icons.rs      # `Icon` enum + `Assets` source for crates/app/assets/icons/*.svg , file-type mapping
│       ├── ui.rs         # shared pieces: buttons (secondary/primary/danger/ghost), alert/notice/caution, field text, card/panel, brand mark, segmented control, input
│       ├── backend.rs    # tokio runtime; runs AppState calls off the UI thread
│       ├── master_key_view.rs, profiles_view.rs, profile_form_view.rs, settings_panel.rs # GPUI views (thin)
│       ├── profile_form_model.rs # form state and rules, validates with core profile_rules (shared validation_cases.json)
│       ├── unlock_wait.rs # wait text/countdown, create confirm check
│       ├── idle_timer.rs # pure auto-lock timer and labels
│       ├── event_batch.rs # coalesces progress events per job; `JobEventConsumer` is the hook the queue (`QueueEvents`) implements
│       ├── ops/          # file operations, logic and state without GPUI types (phase 4a); the views in `browser/` read the stores and call `OpsFlow`
│       │   ├── wiring.rs       # `Ops`: builds everything below around one `BrowseStore` (`actions()`, `job_consumer()`, `attach()`, `reset()`); `BrowserView` owns one (`BrowserView::with_ops` lets tests pass fakes)
│       │   ├── ops_flow.rs     # `OpsFlow`: F5/F6 preview, plan and conflict dialogs, job start, delete, new folder, rename, pattern dialog, `cancel_dialog`
│       │   ├── ops_store.rs    # `Dialog` (the one open dialog), `OpsState`, `OpsStore` (observable)
│       │   ├── ops_actions.rs  # `OpsActions`: the real `BrowserActions` (F2, F5 to F8, +, -); F3, F4 and F9 start the phase 5a flows (`NotYetAvailable` only when `with_flows` is not called, i.e. in `Ops::with_parts`)
│       │   ├── ops_api.rs      # `OpsApi` (preview, delete, new folder, rename, stat of dropped paths) and its `AppState` implementation
│       │   ├── drop_flow.rs    # `OpsFlow::handle_os_drop`: an OS file drop uploads through the F5 flow
│       │   ├── pattern_dialog.rs # live match count text and titles of the select/deselect pattern dialog
│       │   ├── panel_refresh.rs # `refresh_panel`: reload a panel keeping the cursor, or focus a name
│       │   ├── toast.rs        # `ToastStore`: latest message replaces the old, expires (3 s, 6 s for a failure)
│       │   ├── presign_logic.rs # expiry presets, custom value + unit parsing (1 s to 7 days), URL list text, dialog sentences (phase 5a)
│       │   ├── presign_flow.rs # `PresignFlow`: F9 options, folder count and confirm, result, copy, save as text file; Lock drops the URLs
│       │   ├── presign_store.rs # `PresignStore`: options/confirm/result dialog (its own store: `Debug` hides the signed URLs); busy and error dialogs stay `OpsStore` dialogs
│       │   ├── presign_api.rs  # `PresignApi` (preview, urls, write_text_file) and its `AppState` implementation
│       │   ├── clipboard.rs, save_chooser.rs # `Clipboard` and `SavePathChooser` traits (`Unavailable` stands in for `Ops::with_parts`); fakes for tests
│       │   ├── observable.rs, spawner.rs # change-notifying value shared by the small stores; `Spawner` (detached tasks) with a runtime and a test implementation
│       │   └── ops_test_support.rs, *_tests.rs # (tests only) wired fakes and the tests ported from the old frontend
│       ├── viewer/       # View (F3) and Edit (F4) logic and state without GPUI types (phase 5a); the phase 5b views draw `ViewerStore`
│       │   ├── text_kind.rs    # file kind from the name (text, json, csv), line ending, "(copy)" name, 5 MiB cap
│       │   ├── csv.rs          # RFC 4180 parse and serialize (untouched cells byte-identical), delimiter detection, cell/row/column edits
│       │   ├── json_tools.rs   # validate with line:col, Format, Minify on the token text
│       │   ├── viewer_store.rs # `ViewerStore`: the one open session (text, saved text, source, guard, error); Lock keeps unsaved edits only
│       │   ├── viewer_api.rs   # `ViewerApi` (local and server open/save) and its `AppState` implementation
│       │   ├── viewer_text.rs  # CRLF kept when the editor types LF, status line
│       │   ├── viewer_flow.rs  # `ViewerFlow`: open (F3, F4, Enter, menu), dirty guard, saves with changed-on-disk / changed-remotely handling, Save as copy
│       │   └── *_tests.rs      # (tests only) the tests ported from the old frontend
│       ├── about/        # About dialog logic and state (phase 5a): `about_logic.rs` (text, GPUI version), `about_flow.rs` (`AboutStore`, open, copy details, open folder), `about_api.rs` (`AboutApi`, `SystemFileManager`)
│       │   └── about_view.rs   # `AboutView` (phase 5b): the About dialog, `About` / `Quit` actions of the macOS app menu
│       ├── platform.rs   # phase 5b: `GpuiClipboard` (queue flushed by the views with `cx.write_to_clipboard`), `GpuiSavePathChooser` (requests served on the UI thread with `prompt_for_new_path`, `confirms_overwrite` true)
│       ├── queue/        # transfer queue logic and state without GPUI types (phase 4a)
│       │   ├── queue_logic.rs  # job rows, state/progress reducer, speed window, ETA, status line, buttons per state
│       │   ├── queue_store.rs  # `QueueStore`: jobs, expanded flag, per-job meta, refreshed marks, `transfers_active`
│       │   ├── queue_events.rs # `QueueEvents` (a `JobEventConsumer`): feeds the store, refreshes the right panels once when a job finishes, seeds from the backend
│       │   ├── queue_actions.rs # Cancel, Retry, Dismiss and Clear finished (a failed command is a toast; Dismiss removes the row anyway)
│       │   ├── job_row.rs      # `job_row`: what one queue row shows (percent, facts, buttons, failures)
│       │   ├── queue_api.rs    # `QueueApi` (start, cancel, retry, dismiss, list) and its `AppState` implementation
│       │   └── queue_fixtures.rs, *_tests.rs # (tests only)
│       ├── browse/       # dual-pane browser logic and state, no GPUI types (phase 3a); the phase 3b views hold a `BrowseStore`
│       │   ├── browse_store.rs # `BrowseStore`: cheap-clone handle (read, update, listener, tick, shutdown, persisted layout, profile and bucket helpers)
│       │   ├── browse_state.rs # `BrowseState` and all pure actions: set_listing, sort, cursor, selection, marks, pattern, profile switch, lock
│       │   ├── panel_state.rs  # `PanelState` of one panel and its row helpers
│       │   ├── panel_loader.rs # async loads on `BrowseStore`: open, reload, restore, load_more, load_all, enter, up; stale responses are dropped
│       │   ├── go_to_flow.rs   # `go_to_location` (path field), recents
│       │   ├── browse_api.rs, app_state_api.rs # `BrowseApi` trait (listings only) and its `AppState` implementation on the tokio runtime
│       │   ├── prefs_store.rs  # `PrefsStore` (one JSON file per key under the data dir) and an in-memory store for tests
│       │   ├── location_memory.rs, last_location.rs # remembered locations (versioned, validated, debounced) and the restore plans
│       │   ├── panel_split.rs, panel_columns.rs # split ratio and column widths, persisted through `PrefsStore`
│       │   ├── navigation.rs, local_path.rs, sort.rs, selection.rs, rubber_band.rs, parse_location.rs # pure rules
│       │   ├── reload_state.rs, reload_triggers.rs # what a reload keeps; Cmd/Ctrl+R and window-focus reload decisions
│       │   ├── ops_targets.rs, context_menu.rs # operation targets and presign selection; context menu items, rules, position clamp
│       │   ├── drag_drop_logic.rs, drop_locations.rs # drag threshold, drag set, `HitMap`/`HitTester`, `resolve_drop` (copy, move, refusals), auto-scroll step
│       │   ├── drag_drop.rs    # `DragController`: pointer-driven drag state machine (press, move, Esc, release -> `DropAction`), ghost `DragView`, highlights
│       │   ├── os_drop.rs      # OS drop position to panel/folder target, `group_by_parent`, hover cue
│       │   └── fake_api.rs, *_tests.rs # test support and the tests ported from the old frontend
│       ├── browser/      # dual-pane browser views (phase 3b), thin GPUI over `BrowseStore`
│       │   ├── browser_view.rs # `BrowserView`: state, keys, mouse (rows, rubber band, splitter, resizers, drag press/release), path edit, menus, store listeners (browse, dialog, queue, toast) and 250 ms tick, dev setup, `after_lock`/`attach_ops`
│       │   ├── panel_view.rs   # one panel: header (source selector, path field, reload), column heads and resizers, uniform_list rows, empty/error states, footer
│       │   ├── chrome_view.rs  # splitter, F-key bar, hint line, context menu, toast (reads `ops.toast`)
│       │   ├── dialog_spec.rs  # pure: `DialogCmd`, title, button rows, initial focus, Enter/Esc per dialog (the "all" buttons only while more conflicts follow), `dialog_key`
│       │   ├── dialog_view.rs  # scrim and box shell, focus trap (Tab/Shift+Tab, Esc, Enter), text fields (name, pattern with live count), every dialog body, `run_dialog_cmd`
│       │   ├── modal_kit.rs     # phase 5b: focus trap (`trap_tab`), `Handles`, dialog box, toggle and segmented controls with focus handles
│       │   ├── viewer_view.rs   # phase 5b: `ViewerView` (F3/F4): header, options row, editor (`InputState::code_editor`, read-only = disabled input), status line, the nested questions (unsaved, changed on disk, invalid JSON, copy name)
│       │   ├── csv_grid_view.rs # phase 5b: virtualised CSV grid (`uniform_list`), one cell input, Add/Delete row and column
│       │   ├── presign_view.rs  # phase 5b: presigned URL options, folder confirm and result dialogs
│       │   ├── viewer_view_tests.rs # headless tests of the viewer, grid, presign dialogs and Lock
│       │   ├── queue_view.rs   # queue panel above the F-key bar: status line, rows with progress bar, speed/ETA, Cancel/Retry/Dismiss, Clear finished, failure details
│       │   ├── drag_view.rs    # in-app drag from rows (press, move, release, Esc, Shift, auto-scroll loop), what is under the pointer, ghost, drop cues, OS file drop (`on_os_drop`) and its hover cue
│       │   ├── dev_ops.rs      # sandbox screenshot scripts `ops-delete`, `ops-conflicts`, `ops-queue`, `ops-drag`, `viewer-json`, `viewer-csv`, `viewer-dirty-guard`, `presign-result`
│       │   ├── popup.rs        # popup surface/item/chip widgets and the bounds tracker popups are placed from
│       │   ├── keymap.rs       # pure: key to `PanelCmd`, move targets, page size
│       │   ├── geometry.rs     # pure: resize keys and drag math, near-end rule, menu and recents navigation, menu size
│       │   ├── panel_text.rs   # pure: path, footer and source label texts
│       │   └── browser_ops.rs  # `BrowserActions` trait (phase 4/5 seam), `NotYetAvailable` stub, F-key table, key and menu-action to op maps
│       ├── test_support.rs # (tests only) headless GPUI rig: sandbox backend on a tempdir, `open` (a window rooted in gpui-component's `Root`), `press`/`tap`/`press_char`, `click`, `wait_until`
│       ├── master_key_view_tests.rs, profile_form_view_tests.rs, app_shell_tests.rs, browser/browser_view_tests.rs, browser/ops_view_tests.rs # headless interaction tests, child modules of the view they drive (ops_view_tests: dialogs, queue, toast, drag, on a tempdir with a fake trash)
│       ├── data_dir.rs   # app data folder resolution
│       └── status_text.rs # vault status line text
├── packaging/            # release scripts without a bundler
│   ├── macos/            # Info.plist.in, build_app.sh (.app), sign.sh, build_dmg.sh, notarize.sh
│   ├── windows/package.ps1 # zip of the release exe
│   ├── icons/            # icon.icns, icon.ico, icon.png generated from icon-source/app-icon.svg
│   └── icon-source/      # app-icon.svg: the vector source of the app icon (bucket with transfer arrows)
├── .github/workflows/    # ci.yml (tests on push and pull request), release.yml (tag v*: DMGs, Windows zip, GitHub Release)
├── docs/                 # claude/ (reference files), changelog/ (dated reports), implement/ (plans), architect/, artifact/, assets/
├── CHANGELOG.md, README.md, CLAUDE.md, LICENSE
```


Backend modules in `crates/core/src/` (the full list; `app_state*.rs` and `channel_sink.rs` are described above):

```
│       ├── key_store.rs  # KeyStore trait (get, set, delete, is_available), SystemKeyStore (keyring crate: Apple Keychain, Secret Service), test-only MemoryKeyStore
│       ├── remember.rs   # remember on this device: enable, forget, launch-only unlock with the stored key, refresh after a master-key unlock, LaunchGate
│       ├── settings.rs   # app settings file (settings.json: auto-lock minutes): defaults, validation, atomic save
│       ├── unlock_throttle.rs # failed-unlock counter with exponential delay (1 s .. 5 min), persisted, injectable clock; unlock_guarded
│       ├── app_error.rs  # AppError: the one error type the UI sees (serialized as a message); ProfileSaveError with per-field errors
│       ├── profile_rules.rs # the one place that validates and normalizes a profile input (per-field errors)
│       ├── transfer_settings.rs # per-profile transfer settings: size parser, validation, effective_transfer_settings (AWS CLI defaults)
│       ├── aws_config.rs # read-only parser of ~/.aws/config (or AWS_CONFIG_FILE): profile names and non-secret settings only
│       ├── s3.rs         # aws-sdk-s3 client from a profile, list_buckets, list_dir, error mapping
│       ├── about.rs      # AboutInfo (versions, platform label, build) for the About dialog
│       ├── local.rs      # local_list_dir over std::fs
        │                     # (also local_stat_paths: folder/file, parent and name of OS-dropped paths)
│       ├── transfer_plan.rs  # pure transfer planner: key mapping, validation, conflicts, resolutions, summary, delete batches
│       ├── transfer_run.rs   # operation engine: expand, probe, resolve (prepare_plan), copy_item (move = copy + verify), one-shot run_transfer (rename); delete, new folder, rename
│       ├── transfer_job.rs   # pure job / item state machine (queued, running, done, failed, cancelling, cancelled), snapshots, progress events, job titles
│       ├── transfer_queue.rs # background job runner: 3 jobs at once, sequential items, EventSink, throttled progress, kept uploads for Retry, Cancel / Dismiss / Lock abort them
│       ├── text_doc.rs   # viewer text commands, local: UTF-8 / BOM / NUL detection, 5 MiB cap, atomic save keeping permissions, changed-on-disk stamp
│       ├── text_s3.rs    # viewer text commands, server: open (ETag, Content-Type, metadata), save with If-Match plus HEAD check, create-only for Save as copy
│       ├── s3_ops.rs     # object ops: list all, head, empty put, CopyObject / UploadPartCopy, DeleteObjects in batches
│       ├── part_plan.rs  # pure plan_parts(size, chunksize): part size raised to 5 MiB / 10,000 parts, 5 GiB part and 5 TiB object limits
│       ├── transfer_control.rs # ProgressSink (+ no-op), CancelToken, RetryPolicy, EngineError, run_bounded, TransferEnv (settings + sink + token + retry)
│       ├── multipart_upload.rs # upload_file (PutObject below the threshold, else parallel multipart with retry; a failure keeps the upload, a cancel aborts it), resume_upload (ListParts), abort_upload
│       ├── ranged_download.rs  # download_file: ranged GetObject into <name>.part (+ ETag/size sidecar, resume), then atomic rename
│       ├── presign.rs    # presigned GET URLs (local SigV4 computation): expiry bounds, content-disposition, folder expansion, batch
│       ├── text_file.rs  # write_text_file for the URL list chosen in the save dialog
│       ├── local_ops.rs  # local walk, copy tree, rename, New folder, Trash behind the TrashBin trait
│       └── vault.rs      # encrypted profile vault (Argon2id + XChaCha20-Poly1305), Argon2 parameters in the file header, in-place upgrade on unlock
```
```
