# Rules

The global rules in `~/.claude/rule.md` apply. Rust file names are `snake_case.go`-style `snake_case.rs`.

## Code conventions

- Backend (`crates/core`) has no UI dependency; the app (`crates/app`) keeps views thin: pure rules and state live in modules without GPUI types (stores, flows, logic), views only draw them and call the flows, so the logic is tested without a window.
- Anything that can fail on the network or the OS sits behind a small trait with a fake for tests (`KeyStore`, `ReleaseSource`, `Clipboard`, `SavePathChooser`, `FileManager`, the S3 client through the SDK's test utilities). Tests never open a real connection.
- gpui and gpui-component are pinned exactly in `crates/app/Cargo.toml` (gpui 0.2.x changes between releases); a test keeps the About dialog's GPUI version equal to the pin.
- Headless interaction tests (`TestAppContext`, `simulate_keystrokes`) cover keys, focus and clicks; every control a test clicks has a `debug_selector` id.

## UI conventions

- Design direction: **Modern** (soft cool-grey surfaces, hairline borders, rounded corners, one indigo accent, crisp stroke icons, short transitions). File rows stay dense (22px), never cards.
- All colors, type sizes, spacing and radius come from `crates/app/src/theme.rs` (`color`, `scale`); no raw colors in views. The reference CSS tokens `crates/app/assets/tokens.css` are what `theme_tests.rs` checks the palette against (contrast >= 4.5:1 for every drawn text-on-fill pair). Light and dark follow the OS; there is no toggle.
- Icons are the SVG files in `crates/app/assets/icons/` (stroke, tinted at draw time) through the `Icon` enum. The app makes no runtime network request for UI assets; system fonts only.
- Modal dialogs: one open at a time, a scrim and a box, focus moves into the dialog and back to the active panel on close, Tab stays inside, Esc cancels, Enter confirms. While a dialog is open no panel key, F-key or reload acts behind it.
- Function keys act only when no dialog is open. Visual changes must not touch store logic or keyboard handling.
- Context menu items are a data list built by one function; `run` calls the same flow as the F-key, never duplicates operation logic.
- Drag and drop is pointer-driven (`browse/drag_controller`), not OS drag-and-drop, except files dropped in from the OS file manager.
- Selection: the marked set is the only selection; change marks only through the store actions.
- Panel reload goes through the panel loader, never a second loader; it keeps rows while loading and keeps cursor, marks and anchor by name.
- Settings popover: auto-lock choices, "Remember on this device", "Check for updates at launch" and the update status; it reads and writes through `AppState`.

## Updates and releases

- The update check is silent at launch (no toast, no dialog on failure) and visible on a manual check. Only `crates/core/src/update_check.rs` talks to the network for it; the app never downloads or installs a new version.
- The version lives in `crates/app/Cargo.toml` and `crates/core/Cargo.toml` and changes together; the identifier `dev.local.s3commander` never changes.
- Workflow actions use a pinned major tag (`@v4`, `@v2`); secrets only through `${{ secrets.* }}`, never echoed.
