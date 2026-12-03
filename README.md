# DeskTiles

Native desktop widgets for Windows. Arrange clocks, a Lagos date tile, Now Playing, and system gauges in a resizable manager, then leave the tiles on your desktop.

[Download the Windows beta][releases] · [Report a bug][issues] · [Contribute](CONTRIBUTING.md) · [Security](SECURITY.md)

![DeskTiles design preview showing Lagos and Toronto clocks alongside circular CPU, RAM, and disk gauges](docs/images/widget-preview.png)

*Illustration of the clock and System tiles using sample readings.*

## Get started

1. Download **DeskTiles-Windows-x64-Setup.exe** from a [GitHub release][releases] that includes it.
2. Run setup. It installs for your Windows account and adds **DeskTiles** to Start and Installed Apps.
3. In DeskTiles, choose **Settings → Check for updates** to install newer releases signed with the project's update key.

The original Beta 1 ZIP is portable and cannot install updates itself. [Installer and update signing guide](docs/installing-and-signing.md)

## Features

| Widget or control | What it does |
| --- | --- |
| World clocks | Two configurable city clocks with hour and minute displays. Defaults are Lagos and Toronto. |
| Lagos date | Local date and weekday for Lagos. |
| Now Playing | Artwork, track details, and supported playback controls from the current Windows media session. Enable it in **Desktop**. |
| System | Circular gauges for CPU, physical memory, and system disk usage. |
| Layout | Unlock to drag widgets or select one and use the arrow keys. Hold Shift to move farther, or use **Undo move** to restore the last position. Visibility, positions, and clock cities are saved. |
| Appearance | Light and dark themes and a 0–100% background opacity slider. Only the glass background fades; text and artwork stay fully opaque. |
| Updates | Discover newer releases and open the release page for portable builds. In-app installation requires signed update assets and a build that includes the verification key. |

**Close** hides the manager and leaves the widgets running. **Exit DeskTiles** closes the app and widgets. To reopen the manager, launch DeskTiles again or choose **Open DeskTiles** from a widget’s context menu.

## Stack

| Layer | Technology |
| --- | --- |
| Desktop manager and widgets | [Rust](https://www.rust-lang.org/), [Win32](https://learn.microsoft.com/en-us/windows/win32/), GDI and DWM |
| Windows bindings | [windows-rs](https://github.com/microsoft/windows-rs) and `windows-sys` |
| Media and time | Windows Global System Media Transport Controls, `chrono`, and `chrono-tz` |
| Setup and updates | [NSIS](https://nsis.sourceforge.io/), Authenticode, and [Minisign](https://jedisct1.github.io/minisign/) |
| Build and distribution | GitHub Actions and GitHub Releases |
| Design prototypes | Standalone HTML, CSS, and JavaScript |

The current app is native Win32. [Architecture and Windows shell research](RESEARCH.md)

## Build from source

On Windows x64, install stable Rust, the MSVC C++ Build Tools, and a Windows SDK. From the repository root:

```powershell
cargo build --locked --release
.\target\release\desktiles.exe
```

See [contributing](CONTRIBUTING.md) for checks and the Windows test checklist. See [installing and signing](docs/installing-and-signing.md) for the installer and updater workflow.

<details>
<summary>Layout preview and browser prototypes</summary>

![DeskTiles layout illustration with five desktop widgets and time zone controls](docs/images/layout-preview.png)

*Illustration of the Layout page.*

Serve the repository root with a local static server to try [the early manager prototype](index.html) and [desktop simulation](desktop.html). Media controls and Show Desktop are simulated in these pages.

</details>

## Beta status

Hands-on Windows validation is still needed for mixed-DPI dragging, Show Desktop, Explorer restart recovery, and live media controls. Background blur and MCP write controls remain pending. Update signatures verify downloads inside DeskTiles; they do not grant Windows publisher trust.

## License

The source is publicly visible. The project has not yet selected an open-source license.

[releases]: https://github.com/abuAbdur-rahman/win-widget/releases
[issues]: https://github.com/abuAbdur-rahman/win-widget/issues

## Add widgets and connect a local AI client

In **Desktop → Add widget**, choose a clock city or **System resources**. DeskTiles saves up to three added widgets alongside the original five. Toggle their visibility in the Desktop list, move them from Layout, or remove one from the Add widget menu to free its slot.

DeskTiles includes an optional, read-only MCP server for local clients. It uses Python 3 and standard input/output. Add this entry to your client’s MCP configuration and replace the script path with the absolute path in your checkout.

```json
{
  "mcpServers": {
    "desktiles": {
      "command": "python",
      "args": ["C:/path/to/win-widget/scripts/desktiles-mcp.py"]
    }
  }
}
```

The `list_widgets` tool reads saved widget types, time zones, and visibility. It works with DeskTiles closed and starts only when your MCP client launches it.
