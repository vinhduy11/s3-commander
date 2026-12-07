<p align="center">
  <img src="packaging/icon-source/app-icon.svg" alt="S3 Commander" height="96">
</p>

<p align="center">
  <b>S3 Commander</b> — a Total Commander-style dual-pane file manager for MinIO and any S3-compatible server.
</p>

<p align="center">
  <a href="https://github.com/vinhduy11/s3-commander/releases/latest"><b>Download</b></a>
  &nbsp;·&nbsp;
  <a href="#features">Features</a>
  &nbsp;·&nbsp;
  <a href="#keyboard">Keyboard</a>
  &nbsp;·&nbsp;
  <a href="#build-and-run">Build and run</a>
  &nbsp;·&nbsp;
  <a href="#security">Security</a>
</p>

> **macOS first.** The builds are not code signed or notarized unless the maintainer's signing secrets are set for a release, so macOS may block the first launch:
> right-click the app, choose Open, confirm (or `xattr -dr com.apple.quarantine "/Applications/S3 Commander.app"`).
> **The Windows zip is untested** (nobody has run it on a real machine yet; it is not code signed, so SmartScreen warns on the first launch: More info, Run anyway). There is no Linux build. Please test and [open an issue](https://github.com/vinhduy11/s3-commander/issues) when something breaks.

<p align="center">
  <img src="docs/assets/dual-pane.png" alt="Dual-pane window: a bucket on the left, a local folder on the right, function-key bar below" width="900">
</p>

<p align="center">
  <img src="docs/assets/dual-pane-dark.png" alt="The same window in the dark theme" width="445">
  &nbsp;
  <img src="docs/assets/view-file.png" alt="F3 View of an object in a dialog" width="445">
</p>

<p align="center">
  <sub>Screenshots of the <a href="docs/artifact/2026-11-26-s3-commander-demo.html">interactive UI demo</a> (sample data, light and dark theme, F3 View).</sub>
</p>

S3 Commander is a native desktop app written in Rust with [GPUI](https://www.gpui.rs) (the UI toolkit of the Zed editor) and gpui-component: one process, no webview, no Node. Put a local folder on one side and a
bucket on the other, then copy, move and delete with the function keys like in Total Commander. It talks to a custom
endpoint per profile (MinIO and other S3-compatible servers), not only AWS.

## Features

- **Dual pane**: two independent panels, each a Local folder or a bucket of the active profile. Sortable Name, Ext,
  Size and Date columns, virtualised lists, a draggable splitter and resizable columns.
- **File operations**: F5 Copy, F6 Move, F7 New folder, F8 Delete, F2 Rename between Local and server panels, with a
  per-item conflict dialog. Drag and drop between panels, drop files from Finder or Explorer to upload, and a right-click menu.
- **Big transfers**: multipart upload (parts in parallel with retry, resume of a partly uploaded object) and ranged
  downloads through a `.part` file, up to the 5 TiB object limit. Jobs run in a queue with progress, speed, ETA,
  Cancel and Retry.
- **View and edit** (F3, F4): text, JSON (validate, format, minify) and CSV (a grid with in-place cell edit) in gpui-component's code editor, saved safely: local saves are atomic, server saves refuse to overwrite an object changed meanwhile.
- **Presigned URLs**: copy or save a time-limited link for the marked objects (1 second to 7 days).
- **Go to path**: an editable path field with `~`, `s3://bucket/prefix` and `file://` syntax and recent locations;
  the last folder of each panel is remembered.
- **Light and dark theme** that follows the OS.
- **Selection**: range, toggle, invert, rubber band, and Select by pattern (`+` / `-`).
- **Profiles**: many profiles with a switcher, test connection, duplicate, and import of the non-secret settings
  from `~/.aws/config`.
- **Updates**: a quiet check of the GitHub Releases once per launch (can be turned off in Settings); an update is a Download button that opens the new DMG or zip in the browser. The app does not replace itself.

## Security

- Profile secrets live in an **encrypted vault** (Argon2id + XChaCha20-Poly1305) opened with a master key. The
  master key is never stored in plain text, and secret keys never go back to the UI.
- **Auto-lock** after idle, and a growing delay after failed unlocks.
- **Remember on this device** is opt-in and keeps only the derived vault key in the OS keychain, used at launch.
- Presigned URLs, secrets and credentials are never logged. The AWS CLI import never reads `~/.aws/credentials`.

Details and honest limits: [`docs/claude/safety.md`](docs/claude/safety.md).

## Keyboard

| Key | Action |
| --- | --- |
| F2 / F3 / F4 | Rename / View / Edit |
| F5 / F6 | Copy / Move to the other panel |
| F7 / F8 | New folder / Delete |
| Cmd or Ctrl+L | Go to path |
| Cmd or Ctrl+R | Reload the panel |
| Cmd or Ctrl+A, `*`, `+`, `-` | Mark all, invert, select / deselect by pattern |
| Space, Insert | Toggle the mark and move down |

## Upgrading from 1.x

Download the DMG (macOS) or zip (Windows) from the [latest release](https://github.com/vinhduy11/s3-commander/releases/latest) and replace the old app once by hand: the 1.x in-app updater cannot reach 2.0 (it expects a signed manifest that 2.0 does not publish). Your vault, settings and remembered locations are read as before. On macOS the Keychain may ask once to allow access if you use "Remember on this device", because the app's code signature changed. From 2.0 on, Settings shows when a newer release exists and opens its download in the browser.

## Build and run

Requirements: a Rust toolchain (stable, edition 2024). On macOS the full Xcode (not only the command line tools) must be installed and selected, because GPUI compiles Metal shaders: `export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` and `xcrun --find metal` must resolve.

```bash
cargo run -p s3-commander-app          # run the app (debug build)
cargo test --workspace                 # core and app tests (mocked SDK, tempdirs, headless windows, no network)
cargo build --release -p s3-commander-app   # target/release/s3-commander-app
# macOS .app and DMG (unsigned, ad-hoc): see docs/claude/deployment.md
app=$(packaging/macos/build_app.sh target/release/s3-commander-app dist)
packaging/macos/sign.sh "$app" && packaging/macos/build_dmg.sh "$app" dist/S3-Commander.dmg
```

## Releases

Push a tag `vX.Y.Z` that matches the version in `crates/app/Cargo.toml`. GitHub Actions builds a DMG for macOS Apple Silicon and Intel and a zip for Windows, signs and notarizes the macOS builds when the Apple secrets exist, and publishes the GitHub Release. Steps, secrets and signing: [`docs/claude/deployment.md`](docs/claude/deployment.md). What changed in each version: [`CHANGELOG.md`](CHANGELOG.md).

## Project structure

```
├── Cargo.toml, Cargo.lock    # workspace: crates/core and crates/app; release profile (LTO, stripped)
├── crates/core/              # s3-commander-core: backend, no UI (vault, S3 client, transfers, AppState, update check)
│   ├── src/                  # one module per concern; the full list is in docs/claude/structure.md
│   └── tests/data/           # validation_cases.json: shared profile validation table
├── crates/app/               # s3-commander-app: the GPUI binary
│   ├── assets/               # icons/*.svg and tokens.css (reference design tokens)
│   ├── examples/seed_demo.rs # creates a sandbox vault for screenshots
│   └── src/
│       ├── main.rs, app_shell.rs     # window, data folder, root view (unlock, Lock, idle timer)
│       ├── master_key_view.rs, profiles_view.rs, profile_form_view.rs, settings_panel.rs # security and profile screens, settings and update status
│       ├── browse/, browser/         # dual-pane browser: logic and state, GPUI views
│       ├── ops/, queue/              # file operations, dialogs, transfer queue
│       ├── viewer/, about/           # text, JSON, CSV viewer and editor, About dialog
│       └── theme.rs, ui.rs, icons.rs, platform.rs # tokens, shared widgets, icons, clipboard and save dialog
├── packaging/                # macos/ (Info.plist.in, app, sign, dmg, notarize scripts), windows/package.ps1, icons/, icon-source/
├── .github/workflows/        # ci.yml (tests), release.yml (tag v*: DMGs, zip, GitHub Release)
├── docs/                     # claude/ (reference files), changelog/ (dated reports), implement/ (plans), artifact/, assets/
└── CHANGELOG.md, LICENSE, CLAUDE.md
```

The app's own files live in `dev.local.s3commander` under the OS data folder (vault, settings, remembered locations); a debug build can use `S3C_DATA_DIR=<folder>` for a sandbox instead. The per-file layout is in [`docs/claude/structure.md`](docs/claude/structure.md).

## Design notes

The design lives in [`docs/claude/`](docs/claude/): [architecture](docs/claude/architect.md),
[rules](docs/claude/rule.md), [safety](docs/claude/safety.md), [commands](docs/claude/commands.md) and
[deployment](docs/claude/deployment.md), [project structure](docs/claude/structure.md). An interactive UI demo is in [`docs/artifact/`](docs/artifact/).

## License

[MIT](LICENSE).

<sub>Not affiliated with MinIO, Inc. or Amazon Web Services. MinIO and Amazon S3 are trademarks of their owners.</sub>
