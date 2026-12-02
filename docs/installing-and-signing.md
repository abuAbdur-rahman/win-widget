# Installing and signing DeskTiles

## Portable release

GitHub currently publishes an unsigned Windows x64 portable ZIP containing `desktiles.exe`. Extract it to a permanent folder and launch it there. To add a Start menu entry for that copy, use **Settings → Create Start menu shortcut**. To undo that shortcut, remove **DeskTiles (Portable)** from your Start menu Programs folder.

To compare an EXE with its release build, calculate its hash and compare it with the **DeskTiles SHA256** value in the matching GitHub Actions release build log:

```powershell
Get-FileHash .\desktiles.exe -Algorithm SHA256
```

For [Beta 1](https://github.com/abuAbdur-rahman/win-widget/releases/tag/v1.0.0-beta.1), the verified EXE hash is `BDBD3A2578B7DC072759EFDCD35CB0068507BA3FA764508C2415430CAAD86002`. This checks that your file matches the published build.

## Build a test installer on Windows

Use a clean checkout of the release tag or `main`. Install stable Rust, MSVC Build Tools with a Windows SDK, and NSIS. From the repository root:

```powershell
cargo build --locked --release
& "${env:ProgramFiles(x86)}\NSIS\makensis.exe" .\installer\DeskTiles.nsi
```

Use the path to your `makensis.exe` if NSIS is installed elsewhere. The result is `installer\DeskTiles-Windows-x64-Setup.exe`. On successful setup, the app installs under `%LOCALAPPDATA%\Programs\DeskTiles`, creates a **DeskTiles** Start menu entry, and preserves widget settings. The unsigned local test setup can still be scanned by Defender. Keep Defender enabled and leave any flagged file blocked while it is investigated.

A [self-signed code-signing certificate](https://learn.microsoft.com/en-us/powershell/module/pki/new-selfsignedcertificate) can be used to test an Authenticode signature with your own certificate. Public Windows publisher trust requires a suitable publicly trusted signing certificate or service. Tauri’s [updater signature](https://v2.tauri.app/plugin/updater/) verifies authenticity inside the app using an embedded key. DeskTiles uses the same principle with Minisign.

## Publish a signed installer and update

On a Windows signing machine with the Windows SDK, NSIS, Minisign, and the project’s code-signing certificate, run:

```powershell
.\scripts\Build-SignedRelease.ps1 -CertificateThumbprint <thumbprint> -TimestampUrl <RFC3161-URL> -UpdatePublicKey <public-key-file> -UpdatePrivateKey <private-key-file>
```

The script embeds the Minisign public key, signs and timestamps the app before packaging, then signs and verifies the installer. It signs the final installer with Minisign and verifies that signature. Release files go under `target/signed/v<version>`. Attach the setup EXE and its `.minisig` file to the matching release after validation. Keep private keys outside the repository.

Users need to install an initial copy built with the verification key. Verify upgrades by installing a newer signed build from **Settings → Check for updates**. Portable-only releases can be discovered through the same button and downloaded from GitHub.
