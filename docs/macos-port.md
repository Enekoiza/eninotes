# macOS port

Status: planned, nothing implemented yet.

## Goal

A macOS build of `eninotes-desktop`, for personal use for now, with the Claude (MCP) integration from day one.

## Decisions

- Personal use only. The Apple Developer account is already paid for, so signing and notarising cost nothing extra.
- A physical Mac is available for manual checks.
- MCP is included in the first version.
- Secrets use the normal macOS Keychain. The user accepts the one-time "Always Allow" prompt when `eninotes-mcp` first reads the key stored by `eninotes-desktop`.

## Discarded

- A PWA or web client as an alternative: signing is no longer a blocker, and it would lose the global hotkey and the offline-first client.
- A shared Keychain access group to avoid the prompt: it needs entitlements and a provisioning profile, which is too heavy for personal use.

## What already works on macOS

- UI (`slint`, `rfd`).
- `core`, `store` (sqlx + SQLite), `proto`, `server`: plain Rust.
- `global-hotkey` supports macOS.
- The MCP screen only copies the config JSON or the `claude mcp add` command to the clipboard, so there is no Claude Desktop config path to port.

## What has to change

| Area | Today | Needed |
|---|---|---|
| Credentials (`eninotes-sync`, `eninotes-desktop/src/sync.rs`) | `keyring` is under `[target.'cfg(windows)'.dependencies]`; `WindowsCredentials` and `WindowsMcpKeys` live in a `cfg(windows)` module (`eninotes-sync/src/lib.rs`); `type Credentials` and `credentials()` in `sync.rs` pick `MemoryCredentials` elsewhere, so the session is not remembered | Make the dependency and the module cross-platform (keyring 4.2.0 already brings the Keychain store on macOS) and drop the `cfg(windows)` in `sync.rs` |
| MCP key (`eninotes-mcp/src/main.rs`) | `connection()` returns an error outside Windows | Read the key from the Keychain |
| `offer_mcp` (`eninotes-desktop/src/main.rs`) | Disabled outside Windows (including the `WindowsMcpKeys` import), expects `eninotes-mcp.exe` | Enable it, binary name without `.exe` |
| Data directory | `%LOCALAPPDATA%\Eninotes` | `~/Library/Application Support/Eninotes` |
| Quick capture hotkey | `Ctrl+Shift+Alt+N` | A `Cmd`-based combination |
| Windows-only text | `strings.rs` names `Ctrl` shortcuts and the "Administrador de credenciales de Windows"; `eninotes-mcp/src/main.rs` mentions the Credential Manager | Per-OS wording (`Cmd`, Keychain) |
| `claude mcp add` command (`slint_ui/mcp.rs`) | Wraps the path in `"…"`; `desktop_config()` already escapes `\` and `"` for JSON, where spaces need nothing | `/Applications/Eninotes.app/Contents/MacOS/eninotes-mcp` has no spaces; check on the Mac that the copied command still works if the app is installed in a folder with spaces |
| Packaging | `cargo-packager`, `formats = ["wix"]` only, `icons = ["assets/icon.ico"]` only | Make `formats` per-OS: keep `wix` on Windows, use `app` and `dmg` on macOS. Add a macOS icon (`assets/icon.icns` or PNGs) to `icons`. Sign with Developer ID Application, notarise in CI |
| Updates | `latest.json` built by `packaging/make-latest-json.ps1` (PowerShell) in a `windows-latest`-only release job, only `windows-x86_64` with `format = 'wix'` | A `macos-aarch64` (or `macos-x86_64`) entry with `format: "app"`, pointing to the updater-signed `.app.tar.gz` and its `.sig` (the updater cannot use the `.dmg`). The key is `{target}-{arch}` with target `macos`, not the cargo-packager-updater README's `darwin-*` example; a wrong key gives `TargetNotFound`, which is only logged. A final release job merges the Windows and macOS entries into one `latest.json` |
| Restart after update (`update.rs`) | On Windows the process ends once the MSI starts; on macOS `install` only swaps the bundle and returns `Ok(())`, so the old binary keeps running and the state stays `Installing` | After `update.install` succeeds on macOS, spawn a detached `sh -c 'while kill -0 <pid> 2>/dev/null; do sleep 0.2; done; open -n "<app>"'` with the current PID, then request a normal close with a close request through the Slint window (not `std::process::exit`), so `App::close` still sends the queued changes, which can take up to `CLOSE_WAIT` (3 s); a fixed `sleep` is only a fallback and must be longer than that. Otherwise the new instance starts while the old one is still running, cannot register the hotkey (it is registered exclusively, so it gets `AlreadyRegistered` and shows the hotkey warning) and both open the same SQLite database |

## Phases

1. **CI build.** A `macos-latest` GitHub Actions job running `cargo build` and `cargo test`. It shows what really fails.
2. **Run on the Mac.** `cargo run` without packaging. Check the hotkey, the window and the Keychain.
3. **Code port.** The changes in the table above, except packaging and updates.
4. **Signed `.dmg` and `.app.tar.gz`.** `eninotes-mcp` goes inside the same `.app` and is signed with the same identity. The `.dmg` is for the first install. The `.app.tar.gz`, signed with the updater key, is what the auto-updater downloads. Certificates and the app-specific password live in GitHub secrets.
5. **Auto-update.** Last, because it is the most delicate part. Includes the relaunch after install and the job that merges both platforms into one `latest.json`.

## Risks and things to verify on the Mac

- **Hotkey permission.** `global-hotkey` registers non-media keys with Carbon `RegisterEventHotKey`, which needs no Accessibility permission (only media keys use an event tap). Check on the Mac that the `Cmd` combination works without any prompt.
- **Keychain prompt.** It should not reappear after updates as long as both binaries are signed with the same Developer ID. This is an assumption, not yet verified.
- **Headless launch.** If Claude Code starts `eninotes-mcp` in the background, the Keychain prompt may not be shown and the read may fail.
- **Clear error.** If access is denied, `eninotes-mcp` should say so explicitly (for example, "Keychain access denied: open Eninotes and choose Always Allow") instead of a generic "no key" error.
- **Unsigned helper.** If `eninotes-mcp` is not signed inside the bundle, Gatekeeper will block it when Claude launches it.
- **Updater.** `cargo-packager-updater` has its own signature, separate from Apple's. It only accepts `app`, `appimage`, `nsis` and `wix` as formats, so the macOS entry must point to the `.app.tar.gz`, never to the `.dmg`. A broken `latest.json` entry would fail silently.

- **Cmd+Q.** The default macOS menu ends the process inside the Slint event loop, so `App::close` does not run: queued changes are not sent and up to 1 s of typing (the autosave interval) can be lost. Closing the window is fine. Fixing it needs a custom `MenuBar` or an exit hook, and has to be tried by hand on a Mac.

## Open question

Apple Silicon or Intel? It decides between building for the Mac's own chip or a universal (`aarch64` + `x86_64`) binary. For personal use the Mac's own chip is enough.

## Security notes

The MCP key and the sync credentials are secrets. On macOS they must go in the Keychain, never in `MemoryCredentials` or a plain file. Server secrets still come from Vault.
