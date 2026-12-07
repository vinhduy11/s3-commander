## S3 Commander {{VERSION}}

- Rewritten in Rust with GPUI: no webview, no Node, one small native binary.
- Same vault, settings and remembered locations as 1.x, same features, new in-app update check that links to the release.
- macOS builds for Apple Silicon and Intel (DMG), Windows (zip, untested on a real machine).

**Upgrading from 1.x:** download the file for your system below and replace the old app once by hand. The 1.x in-app updater cannot reach 2.0 (it expects a signed manifest this release does not publish). Your vault and settings are read as before. On macOS the Keychain may ask once to allow access if you use "Remember on this device", because the app's code signature changed.

`SHA256SUMS.txt` lists the SHA-256 of every file. The full list of changes is in CHANGELOG.md.
