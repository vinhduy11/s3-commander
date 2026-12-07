# Commands

Rust only (Cargo workspace: `crates/core`, `crates/app`). Run from the repo root. On macOS set `export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` first (GPUI compiles Metal shaders; `xcrun --find metal` must resolve).

- `cargo run -p s3-commander-app` — run the desktop app (debug build).
- `cargo test --workspace` — all tests.
- `cargo test -p s3-commander-core` — backend tests, including `AppState` transfer, delete, new folder and rename on tempdirs (the Trash is a fake; no network).
- `cargo test -p s3-commander-app` — GPUI app tests, including the headless interaction tests (gpui `test-support` is a dev-dependency of `crates/app` only; windows are simulated, nothing opens on screen; the browser tests list the sandbox tempdirs, the unlock tests list the home folder read-only).
- `cargo test <name>` — a single test.
- `cargo check --release --workspace` — release check.
- `cargo build --release -p s3-commander-app` — the release binary `target/release/s3-commander-app`. Bundle, DMG and the Windows zip: `docs/claude/deployment.md`.
- `cargo test -p s3-commander-core -- --ignored real_keychain` — manual check against the real OS keychain of the machine running it (never run by `cargo test` or CI).

GPUI app screenshot runs (debug build, sandbox only): `S3C_DATA_DIR=<tempdir> S3C_DEV_MASTER_KEY=<key> S3C_DEV_VIEW=<view> S3C_DEV_DIRS='<left>;<right>' target/debug/s3-commander-app`, with `<view>` one of `profiles`, `form`, `settings`, `browser`, `browser-marks`, `browser-menu`, `browser-path`, `browser-source`, `ops-delete`, `ops-conflicts`, `ops-queue`, `ops-drag`, `viewer-json`, `viewer-csv`, `viewer-dirty-guard`, `presign-result`, `about` (`viewer-*` writes `config.json` and `orders.csv` into the left sandbox folder first; `S3C_DEV_THEME=dark` pins the theme; the `ops-*` views only draw: the delete confirm is shown, never confirmed). `examples/seed_demo.rs` creates the vault. Screenshots need an unlocked display. A release build ignores all `S3C_*` variables.

To start a release build without touching the real vault, point the home folder somewhere empty (macOS and Linux data folders come from `HOME`): `HOME=<empty dir> target/release/s3-commander-app`.

No lint is configured yet. Tests are fully mocked or local (tempdirs); none connects to a real S3 endpoint or GitHub, and local delete tests use a fake Trash, never the real one.
