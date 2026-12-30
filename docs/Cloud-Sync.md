# Cloud Sync

Optional sync of your backups across devices. Nothing is uploaded unless you configure a provider.

## Providers

| Provider | Description |
|----------|-------------|
| **Google Drive** | Full OAuth2 integration with your Google account |
| **WebDAV** | Any WebDAV server (Nextcloud, ownCloud, etc.) |
| **FTP/FTPS** | Traditional FTP with optional TLS/SSL encryption |
| **SMB/Network Folder** | Windows network shares and NAS devices |
| **Git** | Local Git repository with optional push/pull to GitHub, GitLab, etc. |
| **RomM** (from 4.1) | Your own [RomM](https://romm.app) server, 4.8.0 or newer: each backup is a save of a game in your library |

## What you get

- **Upload, download, and sync** backups to the cloud
- **Smart Sync Status** — synced, local-only, or needs attention
- **Configurable auto-sync** with bandwidth limits and storage quotas
- Dedicated setup dialogs for each provider

![Cloud Settings](../images/cloud_settings.png)

## RomM

1. In RomM, create a token under **Client API Tokens** with the permissions `assets.read`, `assets.write` and `roms.read`.
2. In SaveState, open **Cloud Sync**, choose **RomM**, press **Configure...** and enter the address and the token.
3. In the list, press **Link to a game...** next to a profile and choose its game. SaveState also asks for it at the first upload.

A game takes the backups of one profile. Profiles without a game stay on your PC: PC games that are not in your RomM library can be skipped, or added with **+**.

### A game that is not in RomM

Press **+** next to the search, check the name, choose the console and press **Create and link**. SaveState puts a small text file (`Name.dummy`) in the folder of that console in your RomM library: the game itself is not uploaded. RomM adds the game when it scans the folder, and SaveState links it as soon as it appears. If you delete that game from RomM, its backups go with it.

The token needs more permissions for this:

| Permission | For |
| --- | --- |
| `platforms.read`, `roms.write` | adding the file (RomM gives `roms.write` to editors and administrators) |
| `platforms.write` | only when your library has no Windows console yet: SaveState creates it for PC games |
| `tasks.run` | optional, administrators only, RomM 5.4 or newer: SaveState starts the scan. Without it, start the scan of that console in RomM |

Saves that other apps put on the same game are never shown, replaced or deleted. The links are kept on each computer: on a second PC, link the profile to the same game to find its backups.

Open **Cloud Sync** from the main window after install — configuration is optional and never required to use local backups.
