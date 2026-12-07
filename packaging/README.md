# Releasing the desktop app

Pushing a tag such as `v0.2.0` runs `.github/workflows/release.yml`. It builds
the Windows installer (MSI) with `cargo-packager`, signs it for the updater,
writes `latest.json` and publishes all three on a GitHub release. Installed
copies of the app read `latest.json` from the latest release, and offer the
new version in the status bar.

## One-time setup

The updater only installs files signed with the key below.

1. Install the tool: `cargo install cargo-packager --locked`.
2. Generate the key pair, **outside** the repository, and choose a password you
   keep in a password manager:

   ```
   cargo packager signer generate --path C:\Users\<you>\.eninotes-keys\updater.key
   ```

3. Store the private key and its password as repository secrets:

   ```powershell
   Get-Content <key path> -Raw | gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY --repo Enekoiza/eninotes
   gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD --repo Enekoiza/eninotes
   ```

4. Put the contents of `updater.key.pub` in `PUBLIC_KEY` in
   `crates/eninotes-desktop/src/update.rs`.

Keep a backup of `updater.key` and its password. If they are lost, installed
copies cannot update to a version signed with a new key: they have to be
reinstalled.

## Publishing a version

1. Raise `version` in the workspace `Cargo.toml` and merge it into `main`.
2. Tag and push it: `git tag v0.2.0 && git push origin v0.2.0`. The tag must
   equal the app version, or the workflow stops.
3. When the workflow ends, the release has `eninotes-desktop_<version>_x64_es-ES.msi`,
   its `.sig` and `latest.json`.

## Notes

- The MSI installs for all users (WiX template of `cargo-packager`), so
  installing and updating ask Windows for administrator approval.
- The installer is not code-signed with a certificate: Windows SmartScreen may
  warn on the first run. The signature above is only for the updater.
- Uninstalling leaves the notes in `%LOCALAPPDATA%\Eninotes` untouched.
- To try the package locally, without signing: `cargo packager --release`.
