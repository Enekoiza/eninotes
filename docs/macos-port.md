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

- UI (`eframe`/egui, `egui_commonmark`, `rfd`).
- `core`, `store` (sqlx + SQLite), `proto`, `server`: plain Rust.
- `global-hotkey` supports macOS.
- The MCP screen only copies the config JSON or the `claude mcp add` command to the clipboard, so there is no Claude Desktop config path to port.

## What has to change

| Area | Today | Needed |
|---|---|---|
| Credentials (`eninotes-sync`) | `keyring` only under `cfg(windows)`; elsewhere `MemoryCredentials`, so the session is not remembered | Use `keyring` on every platform (Keychain on macOS) |
| MCP key (`eninotes-mcp/src/main.rs`) | `connection()` returns an error outside Windows | Read the key from the Keychain |
| `offer_mcp` (`eninotes-desktop/src/main.rs`) | Disabled outside Windows, expects `eninotes-mcp.exe` | Enable it, binary name without `.exe` |
| Data directory | `%LOCALAPPDATA%\Eninotes` | `~/Library/Application Support/Eninotes` |
| Quick capture hotkey | `Ctrl+Shift+Alt+N` | A `Cmd`-based combination |
| `desktop_config()` | Escapes `\` | Check that paths with spaces inside `Eninotes.app/Contents/MacOS/` are quoted correctly (add a test) |
| Packaging | `cargo-packager`, `formats = ["wix"]` only | Make `formats` per-OS: keep `wix` on Windows, use `app` and `dmg` on macOS. Sign with Developer ID Application, notarise in CI |
| Updates | `latest.json` built by `packaging/make-latest-json.ps1` (PowerShell), only `windows-x86_64` with `format = 'wix'` | A macOS entry in `latest.json` with `format: "app"`, pointing to the updater-signed `.app.tar.gz` and its `.sig` (the updater cannot use the `.dmg`); make the script cross-platform |

## Phases

1. **CI build.** A `macos-latest` GitHub Actions job running `cargo build` and `cargo test`. It shows what really fails.
2. **Run on the Mac.** `cargo run` without packaging. Check the hotkey, the window and the Keychain.
3. **Code port.** The changes in the table above, except packaging and updates.
4. **Signed `.dmg` and `.app.tar.gz`.** `eninotes-mcp` goes inside the same `.app` and is signed with the same identity. The `.dmg` is for the first install. The `.app.tar.gz`, signed with the updater key, is what the auto-updater downloads. Certificates and the app-specific password live in GitHub secrets.
5. **Auto-update.** Last, because it is the most delicate part.

## Risks and things to verify on the Mac

- **Accessibility permission.** macOS asks for it for global hotkeys. Without it the quick capture fails silently. Add an in-app notice that detects it and guides the user.
- **Keychain prompt.** It should not reappear after updates as long as both binaries are signed with the same Developer ID. This is an assumption, not yet verified.
- **Headless launch.** If Claude Code starts `eninotes-mcp` in the background, the Keychain prompt may not be shown and the read may fail.
- **Clear error.** If access is denied, `eninotes-mcp` should say so explicitly (for example, "Keychain access denied: open Eninotes and choose Always Allow") instead of a generic "no key" error.
- **Unsigned helper.** If `eninotes-mcp` is not signed inside the bundle, Gatekeeper will block it when Claude launches it.
- **Updater.** `cargo-packager-updater` has its own signature, separate from Apple's. It only accepts `app`, `appimage`, `nsis` and `wix` as formats, so the macOS entry must point to the `.app.tar.gz`, never to the `.dmg`. A broken `latest.json` entry would fail silently.

## Open question

Apple Silicon or Intel? It decides between building for the Mac's own chip or a universal (`aarch64` + `x86_64`) binary. For personal use the Mac's own chip is enough.

## Security notes

The MCP key and the sync credentials are secrets. On macOS they must go in the Keychain, never in `MemoryCredentials` or a plain file. Server secrets still come from Vault.
