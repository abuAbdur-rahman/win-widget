# Contributing to DeskTiles

Use a GitHub issue to discuss bugs and feature ideas. Include your DeskTiles version, Windows build, and reproduction steps. Use the [security policy](SECURITY.md) for security reports.

## Development

Use Windows x64 with stable Rust, MSVC Build Tools, and a Windows SDK for native development.

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release
```

GitHub Actions checks the Windows build and compiles the NSIS installer. Checkout automation under `.vscode` is prohibited by repository policy. Keep editor settings outside tracked source.

Delete the feature branch after its pull request merges. On GitHub, use **Delete branch** if automatic deletion is disabled.

## Testing a widget change

- Verify visibility, layout lock, and drag positioning in the manager and on the desktop. Relaunch to confirm that the position persists.
- Check that the Start menu shortcut opens the expected copy.
- Try Win+D, the taskbar Show Desktop button, and the touchpad gesture. Restore a covered app and check that the widgets stay underneath it.
- Check mixed-DPI dragging, Explorer restart recovery, and sleep and resume when applicable.
- For Now Playing, report the player tested and whether its artwork, play/pause, previous, and next worked.

Include the tests you ran and the checks that still need Windows hardware in the pull request.
