# Deployment

Everything here is generic (no real identities, values or hosts). The workflows were written locally and **have not run on GitHub**: the macOS `.app` and DMG scripts were run on this Mac (ad-hoc signed); signing, notarization, the Windows build and the release upload are **unverified** until a tag is pushed.

## Packaging without a bundler

`packaging/` holds small scripts instead of a bundler (`cargo-packager` was evaluated: it covers dmg, nsis and appimage from one TOML, but it is one more tool to pin, its macOS notarization and DMG layout still need our own steps, and the macOS side is about 40 lines of shell that can be run and checked locally; the scripts are the smaller maintenance burden).

- `packaging/macos/build_app.sh <binary> <out dir>`: `S3 Commander.app` with `Info.plist` from `Info.plist.in` (bundle id `dev.local.s3commander`, version read from `crates/app/Cargo.toml`) and `packaging/icons/icon.icns`.
- `packaging/macos/sign.sh <app> [identity]`: ad-hoc (`-`, default) or a Developer ID identity with the hardened runtime and a timestamp; then `codesign --verify --deep --strict`.
- `packaging/macos/build_dmg.sh <app> <dmg>`: compressed DMG with the app and an Applications shortcut (`hdiutil`).
- `packaging/macos/notarize.sh <dmg>`: `notarytool submit --wait` then `stapler staple`; reads `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` from the environment.
- `packaging/windows/package.ps1 -Exe <exe> -Zip <zip>`: zip with `S3 Commander.exe` (portable, no installer). Release builds on Windows are a GUI-subsystem exe (no console window).
- `packaging/icons/` (`icon.icns`, `icon.ico`, `icon.png`) and `packaging/icon-source/app-icon.svg` (the source). The `.icns` and `.ico` are generated from the SVG and committed.

Local macOS build (unsigned, ad-hoc):

```bash
export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer   # full Xcode: GPUI compiles Metal shaders
cargo build --release -p s3-commander-app
app=$(packaging/macos/build_app.sh target/release/s3-commander-app dist)
packaging/macos/sign.sh "$app"
packaging/macos/build_dmg.sh "$app" dist/S3-Commander-<version>-macos-arm64.dmg
```

`dist/` is ignored by git. Asset names matter: the in-app update check picks the file for the running platform by the parts `macos-arm64`, `macos-x64`, `windows-x64` in the asset name (`crates/core/src/update_logic.rs`, `platform_tag`).

## Code signing and notarization (unverified)

1. Enroll in the Apple Developer Program and create a "Developer ID Application" certificate; export it as a `.p12` with a password.
2. Repository secrets, names only (values are never in a tracked file or a log): `APPLE_CERTIFICATE` (base64 of the `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (an app-specific password), `APPLE_TEAM_ID`. These are the names the old workflow already listed.
3. `packaging/ci/check_signing.sh` runs in the first and the last job of `release.yml` and fails when any of the six is empty, unless a manual run sets the `allow_unsigned` input (default false; a tag push cannot set it). A set `APPLE_CERTIFICATE` with an empty `APPLE_SIGNING_IDENTITY` also fails the build job, and `sign.sh` refuses an empty identity.
4. Signing order: a temporary keychain is created and filled; the `.app` is signed (hardened runtime), zipped, notarized and stapled; the DMG is built from the stapled app, signed, notarized, stapled and `stapler validate`d. An `if: always()` step deletes the temporary keychain and restores the search list. `security import` only accepts the certificate password as the `-P` argument, so it is briefly visible to processes of the ephemeral runner (masked in the log); this cannot be avoided. `notarize.sh` stores a temporary notarytool keychain profile with the password read from stdin (no `--password` argument); that stdin form, like the whole signing path, is **unverified** on a real account. Set `NOTARY_PROFILE` to use a profile that already exists.
5. Check: `codesign --verify --deep --strict --verbose=2 <app>`, `spctl --assess --type execute --verbose <app>`, `xcrun stapler validate <dmg>`.

A signed, stable app identity also makes the macOS Keychain prompt for "Remember on this device" appear less often (see `safety.md`).

## Unsigned builds on other Macs

An unsigned (or not notarized) build downloaded from the internet is quarantined and Gatekeeper warns that the app is damaged or from an unidentified developer. Workarounds for trusted recipients: right-click the app, Open, confirm; or `xattr -dr com.apple.quarantine "/Applications/S3 Commander.app"`. Not a fix for distribution; sign and notarize for that.

## Windows

- Artifact: `S3-Commander-<version>-windows-x64.zip` with one exe, built on `windows-latest`. **Unverified: nobody has run the Windows build on a real machine.** The old `.msi` and NSIS installers are gone (an installer needs NSIS or WiX on the runner and could not be checked here). The exe has no embedded icon yet (needs a resource step in a `build.rs`).
- Not code signed: SmartScreen shows "Windows protected your PC" on the first launch (More info, Run anyway).
- Local paths: the app accepts `C:\...`, `C:/...` and `file:///C:/...`; the home directory comes from `HOME` or `USERPROFILE`. Known limits: no drive list (type `D:\` in the path field to switch drive), no UNC (`\\server\share`) paths.
- "Remember on this device" uses Windows Credential Manager through the `keyring` crate. **Unverified.**

## Linux

There is no Linux release. GPUI on Linux needs wayland, xkbcommon, vulkan and x11 system libraries and nobody has run the app there, so CI tests only the backend crate (`s3-commander-core`) on Ubuntu. The `keyring` crate talks to the Secret Service over zbus (pure Rust, no `libdbus` needed); without a provider "Remember on this device" shows "Not available on this system".

## CI

`.github/workflows/ci.yml` runs on every push to `main` and on pull requests: `versions` (the app and core crate versions are equal), `core` (`cargo test --locked -p s3-commander-core` on macOS, Ubuntu, Windows) and `app` (`cargo test --locked -p s3-commander-app` and `cargo check --locked --release -p s3-commander-app` on macOS and Windows). No secrets. The app tests are headless (gpui `test-support`, simulated windows); whether the macOS and Windows runners compile GPUI as this Mac does is **unverified**.

## Release (GitHub Actions)

1. Bump the version in `crates/app/Cargo.toml` and `crates/core/Cargo.toml` (then `cargo check` to refresh `Cargo.lock`). CI fails when they differ.
2. Move the `[Unreleased]` entries of `CHANGELOG.md` under the new version heading, adjust `.github/release_body.md` (three bullets, the upgrade note; `{{VERSION}}` is replaced) and commit.
3. Tag and push: `git tag vX.Y.Z && git push origin vX.Y.Z`. The identifier `dev.local.s3commander` never changes (it names the keychain item and the app data folder).
4. `.github/workflows/release.yml` (tags `v*`, and manual runs on the default branch only) checks that the tag equals the `crates/app/Cargo.toml` version and that the signing secrets exist, builds natively on macOS Apple Silicon (`macos-latest`), macOS Intel (`macos-15-intel`) and Windows (`windows-latest`), uploads each file as a workflow artifact, and a last `publish` job (`contents: write`, everything else `contents: read`) creates a **draft** release `vX.Y.Z` with the DMGs, the zip, `SHA256SUMS.txt` and the body from `.github/release_body.md`. A manual run makes a draft pre-release.
5. **Publish by hand:** open the repository's Releases page, open the draft, check the files (download one DMG, open it, compare its SHA-256 with `SHA256SUMS.txt`, see that Gatekeeper accepts it), edit the notes if needed and press Publish release (clear "pre-release" for a normal release). Until then the in-app update check does not see it (`releases/latest` ignores drafts).
6. A re-run of the workflow refreshes the files of a draft (`--clobber`). If the release is already published the run fails and changes nothing; delete or edit the release by hand.

Third-party actions are pinned by commit SHA (comment: the tag resolved on 2026-12-08); the Rust toolchain is pinned (`1.94.0`); there is no build cache in the release workflow. To update a pin: `gh api repos/<owner>/<repo>/commits/<tag> --jq .sha`. `ci.yml` (no secrets) still uses the `Swatinem/rust-cache` and `dtolnay/rust-toolchain` actions, also pinned by SHA.

Secrets used: `GITHUB_TOKEN` (provided by GitHub) and the `APPLE_*` names above. The old `TAURI_SIGNING_PRIVATE_KEY(_PASSWORD)` secrets are no longer used and can be deleted from the repository settings; keep an offline copy of the private key only if you may ever need to sign for the 1.x updater again.

## In-app update check

The app asks the GitHub Releases API of this repository for the latest release (`https://api.github.com/repos/<owner>/<repo>/releases/latest`, the repository is `REPO_URL` in `crates/app/src/about/about_logic.rs`), compares the version with the running one and offers Download (the file for this platform, else the release page) and Release notes, opened in the browser. No file is downloaded, verified or installed by the app; the user replaces the app by hand. Data sent: that one GET (and the user agent `s3-commander-update-check`), at most once per launch a few seconds after unlock, only in release builds and only when "Check for updates at launch" is on (a manual check is always possible in Settings). Links in the answer that do not start with this repository's URL plus a slash (page and asset alike; another repository, a lookalike host or `http://` fail) are ignored. A redirect answer is not followed: it is a quiet error (the repository would have to be renamed, which needs a new app release). A pre-release current version compares equal to its final.

Installs of 1.x (Tauri) cannot update themselves into 2.0.0: they look for a signed `latest.json` that the new release does not publish, so 1.x users replace the app by hand once.
