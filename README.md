# SaveState

![SaveState: never lose a save again. Free, open-source save backup for Windows and Linux.](images/banner.png)

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![Latest Release](https://img.shields.io/github/v/release/Matteo842/SaveState)](https://github.com/Matteo842/SaveState/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Matteo842/SaveState/total.svg)](https://github.com/Matteo842/SaveState/releases)
[![Discord](https://img.shields.io/badge/Discord-Server-5865F2?logo=discord&logoColor=white)](https://discord.gg/6d7Qv4hAky)

A user-friendly GUI for **Windows** and **Linux** to back up and restore video game save files. Perfect for games without cloud saves, managing multiple save locations, or syncing progress across devices.

🖥️ **Looking for the Android/Mobile version?** Check out [SaveState for Android](https://github.com/Matteo842/SaveState-App)

> **Zero Configuration Required** — Download, run, and start backing up. No config files to edit, no setup wizard, no account needed. If a guide tells you to configure SaveState before using it, that guide is wrong.
>
> **No Admin Rights Needed** — This app does NOT require administrator privileges. If Windows asks you to run it as admin, **don't** — something is wrong.

**Add a game in one drag:** drop any launcher shortcut onto SaveState — it finds the save folder for you.

![Drag and Drop](images/drag_and_drop.gif)

## Features

- **One-click backup & restore** with compressed `.zip` archives and automatic rotation
- **Drag & drop** from Steam, Epic, GOG, Battle.net, Ubisoft, EA App, Playnite, Heroic, and more
- **Smart save detection** — Steam awareness, deep scan, and fuzzy matching when paths aren't obvious
- **Cloud sync** (optional) — Google Drive, WebDAV, FTP/FTPS, SMB/NAS, or Git
- **Deep emulator support** — RetroArch, Dolphin, ares, and many more with guided setup where it helps
- **Automatic backup** of a game when you close it, or at regular intervals
- **Themes** — dark, light, OLED black, or [your own](docs/themes.md)
- **Per-profile settings**, controller support, minimize to tray, portable mode, 9 languages, and Linux AppImage and Flatpak

## Supported Emulators

SaveState automatically detects save data locations for a wide range of emulators:

| | | | |
|-------------|-------------|-------------|-------------|
| **RetroArch** ★ | Ryujinx | Yuzu | Rpcs3 |
| **Dolphin** ★ | **ares** ★ | DuckStation | PPSSPP |
| Citra | Azahar | mGBA | Snes9x |
| DeSmuME | Cemu | Flycast | ShadPs4 |
| SameBoy | PCSX2 | Xenia | Eden (yuzu) |
| melonDS | Gopher64 | Citron | Vita3K |
| Mednafen/Mednaffe | ymir | **xemu** \* | KytyPS5 |
| Eglantine (Eden) | Lichii (Eden) | xbased | |

★ *Enhanced integration with guided setup*

---
\* Original Xbox (**xemu**) support uses a surgical QCOW2/FATX backup engine developed for this project. The research lab, method notes, and engine that made title-level extract/restore possible (including on HDDs where a game was never launched) are published separately as [**xemu_tools**](https://github.com/Matteo842/xemu_tools) by the same author ([Matteo842](https://github.com/Matteo842)).

---

## Install

**Windows (recommended)** — download `SaveState_vX.X.X_Win.zip` from [Releases](https://github.com/Matteo842/SaveState/releases/latest), extract, and run. No installer. Needs Windows 10 or 11 with [WebView2](https://developer.microsoft.com/microsoft-edge/webview2/), which almost every PC already has: SaveState tells you if it is missing.

Or via WinGet:

```powershell
winget install Matteo842.SaveState
```

**Linux** — download `SaveState_vX.X.X.AppImage` from [Releases](https://github.com/Matteo842/SaveState/releases/latest) (glibc 2.35 or newer: Ubuntu 22.04, Fedora 36, ...), then:

```bash
chmod +x SaveState*.AppImage
./SaveState*.AppImage
```

Or as a Flatpak: download `SaveState_vX.X.X.flatpak` from the same page, then:

```bash
flatpak install --user ./SaveState*.flatpak
```

The Flatpak version cannot see which programs are open, so the automatic backup "When the game is closed" does not work there: use "When save files change". It sees your home folder and the disks in `/media`, `/run/media` and `/mnt`; for another folder run `flatpak override --user --filesystem=/your/folder io.github.Matteo842.SaveState`.

**Coming from SaveState 3?** Replace the old program with the new one: your profiles, backups and settings are kept. See [what changes](docs/release-notes/4.0.0.md#coming-from-savestate-3).

**From source:** see [Building from Source](docs/Building-from-Source.md).

## Quick start

1. Launch the app — defaults work out of the box.
2. Drag a game shortcut onto the window (or use **Manage Steam** / **New Profile...**).
3. Select a profile → **Backup** / **Restore**.

Optional: Settings for backup folder, cloud sync, and per-profile limits. Right-click a profile for more options.

## Docs

More detail without bloating this page:

- [Usage](docs/Usage.md) — profiles, restore, launchers, UI screenshots
- [Cloud Sync](docs/Cloud-Sync.md) — providers and setup
- [How Save Search Works](docs/How-Save-Search-Works.md) — heuristics & flowchart
- [Themes](docs/themes.md) — make your own colors and share them
- [Building from Source](docs/Building-from-Source.md) — Rust, Node, commands

Feedback & ideas → [Issues](https://github.com/Matteo842/SaveState/issues). Code PRs are not accepted; see [CONTRIBUTING.md](CONTRIBUTING.md).

## 🔐 Code Signing & Security

This project is supported by the **SignPath Foundation** for free code signing.

[![Code Signing](https://img.shields.io/badge/Code%20Signing-SignPath-007ACC?style=flat-square&logo=e)](https://signpath.org)

The artifact is signed by **SignPath.io** using a certificate from the SignPath Foundation.

## Legal

* [Privacy Policy](https://matteo842.github.io/SaveState/docs/privacy.html)
* [Terms of Service](https://github.com/Matteo842/SaveState/blob/main/docs/TERMS.md)

## License

Distributed under the **GNU General Public License v3.0.** See the [`LICENSE`](https://www.gnu.org/licenses/gpl-3.0) file for more information.

---
[No time to fate, save your state!](https://www.youtube.com/@MrSujano)
