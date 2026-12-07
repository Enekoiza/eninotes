# Releasing the desktop app

Pushing a tag such as `v0.2.0` runs `.github/workflows/release.yml`. It builds
the Windows installer (MSI) with `cargo-packager`, signs it for the updater,
writes `latest.json` and publishes all three on a GitHub release. Installed
copies of the app read `latest.json` from the latest release, and offer the
new version in the status bar.

The installer holds two programs: the app and `eninotes-mcp.exe`, the MCP
server that Claude launches. The "Integración con Claude" screen gives the
configuration that points at the installed copy.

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

   Then move them into the `release` environment, see Hardening the signing
   key.

4. Put the contents of `updater.key.pub` in `PUBLIC_KEY` in
   `crates/eninotes-desktop/src/update.rs`.

Keep a backup of `updater.key` and its password. If they are lost, installed
copies cannot update to a version signed with a new key: they have to be
reinstalled.

## Hardening the signing key

These settings live on GitHub and cannot be kept in the repository.

1. Settings → Environments → `release` (create it if missing). Under
   Deployment branches and tags choose "Selected branches and tags" → Add rule →
   Ref type Tag, pattern `v*`. Optionally add yourself as a required reviewer.
2. Move the secrets into the environment and remove them from the repository:

   ```powershell
   Get-Content <key path> -Raw | gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY --env release --repo Enekoiza/eninotes
   gh secret set CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD --env release --repo Enekoiza/eninotes
   gh secret delete CARGO_PACKAGER_SIGN_PRIVATE_KEY --repo Enekoiza/eninotes
   gh secret delete CARGO_PACKAGER_SIGN_PRIVATE_KEY_PASSWORD --repo Enekoiza/eninotes
   ```

3. Settings → Rules → Rulesets → New tag ruleset "release tags": enforcement
   Active, target "Include by pattern" `v*`. Rules: Restrict creations,
   Restrict updates, Restrict deletions. Bypass list: Repository admin.
4. `release.yml` runs the job in the `release` environment
   (`environment: release`). The workflow also refuses tags that are not on
   `main` or that are not `vX.Y.Z`.

## Publishing a version

1. Raise `version` in the workspace `Cargo.toml` and merge it into `main`.
2. Tag and push it: `git tag v0.2.0 && git push origin v0.2.0`. The tag must
   equal the app version, or the workflow stops. Only plain `vX.Y.Z` tags are
   released; prerelease tags such as `v0.3.0-rc.1` stop the workflow.
3. When the workflow ends, the release has `eninotes-desktop_<version>_x64_es-ES.msi`,
   its `.sig` and `latest.json`.

## Notes

- The MSI installs for all users (WiX template of `cargo-packager`), so
  installing and updating ask Windows for administrator approval.
- The installer is not code-signed with a certificate: Windows SmartScreen may
  warn on the first run. The signature above is only for the updater.
- Uninstalling leaves the notes in `%LOCALAPPDATA%\Eninotes` untouched.
- To try the package locally, without signing: `cargo packager --release`.
- Debug builds (`cargo run`) never look for updates.
- Claude keeps `eninotes-mcp.exe` running while it is open: close Claude before
  installing an update.
