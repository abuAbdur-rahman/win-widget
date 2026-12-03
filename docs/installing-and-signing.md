# Installing and signing DeskTiles

## Portable release

Older GitHub releases publish an unsigned Windows x64 portable ZIP containing `desktiles.exe`. Extract it to a permanent folder and launch it there. To add a Start menu entry for that copy, use **Settings → Start menu → Create shortcut** (called **Create Start menu shortcut** in older builds). To undo that shortcut, remove **DeskTiles (Portable)** from your Start menu Programs folder.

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

## Build and publish an in-app update

A DeskTiles setup installs for the current Windows user, creates Start and uninstall entries, and leaves widget settings in place. For GitHub updates, the installed app needs the Minisign public key embedded in it. The matching private key signs each setup. The key does not expire and does not change Windows publisher trust.

On Windows, have stable Rust, MSVC Build Tools and the Windows SDK installed, with `makensis.exe` and `minisign.exe` on `PATH`. Generate a Minisign key pair once, outside the repository, and back up the private key securely:

```powershell
minisign -G -p <public-key-file> -s <private-key-file>
```

From a clean checkout of the release tag, build setup and its update signature with the project’s existing key pair:

```powershell
.\scripts\Build-SignedRelease.ps1 -UpdatePublicKey <public-key-file> -UpdatePrivateKey <private-key-file>
```

The script embeds the public key, builds the Windows setup, signs it, and verifies the signature. Install this setup once to enable in-app updates. Beta 1's original portable download cannot be enrolled in place.

For each new release, bump the DeskTiles package version in `Cargo.toml`, update `Cargo.lock`, and build with the same key pair. Publish **both** `DeskTiles-Windows-x64-Setup.exe` and `DeskTiles-Windows-x64-Setup.exe.minisig` from `target/signed/v<version>` on the matching `v<version>` GitHub release. Do not upload the private key. A prerelease is offered only to a copy that is already on a prerelease version.

With the matching source tag pushed and GitHub CLI authenticated, publish a prerelease like this (use your actual version and omit `--prerelease` for a stable release):

```powershell
$version = '1.0.0-beta.3'
$setup = "target/signed/v$version/DeskTiles-Windows-x64-Setup.exe"
gh release create "v$version" --repo abuAbdur-rahman/win-widget --verify-tag --prerelease --generate-notes $setup "$setup.minisig"
```

Verify the upgrade on Windows: from an older keyed installation choose **Settings → Check for updates → Install update**. DeskTiles must verify the installer, reopen at the new version from the same installed path, and preserve widget settings. Check the version in Windows Installed Apps as well.

### Optional Windows publisher signing

If you also need Windows to recognize a publicly trusted publisher, supply the code-signing certificate thumbprint and an RFC 3161 timestamp server. This mode also requires `signtool.exe` on `PATH`:

```powershell
.\scripts\Build-SignedRelease.ps1 -CertificateThumbprint <thumbprint> -TimestampUrl <RFC3161-URL> -UpdatePublicKey <public-key-file> -UpdatePrivateKey <private-key-file>
```

The optional mode signs and timestamps the app and setup before creating the same Minisign update signature. Authenticode is separate from the in-app update check. Windows can still warn about or block a file; do not disable protection to install it.
