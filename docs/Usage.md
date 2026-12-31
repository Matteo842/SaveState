# Usage

> **First launch?** The app works immediately with sensible defaults. You can optionally customize settings, but it's not required.

1. **Launch** `SaveState.exe` (or the AppImage).
2. **Configure Settings (Optional):** Click the Settings button to customize the Base Backup Path (defaults to a `GameSaveBackups` folder). You can also adjust max backups, compression, etc. — defaults work fine for most users.
3. **Add Profiles:**
   * **Drag & Drop (Recommended):** Drag any game shortcut (`.lnk`, `.url`, `.desktop`) from your Desktop or launcher onto the main window. SaveState will detect the game and automatically search for its save location.
   * **Multi Profile:** Drop a folder containing multiple games onto the main window. You can review, filter, and add all detected profiles at once.
   * **Find Games** (from 4.1): Lists the games on this computer that have no profile yet: installed with Steam, GOG, Epic, Ubisoft Connect, EA, Xbox, Heroic or Playnite, or found by the saves they left. Each launcher has its own category, with the number of games you ticked next to its name. Tick the ones you want, in one or more categories, and click **Add profiles**. To recognize the games that are not in any launcher, SaveState asks to download once the list of save folders of [Ludusavi](https://github.com/mtkennerly/ludusavi-manifest) (made with the data of [PCGamingWiki](https://www.pcgamingwiki.com)); you can update it in the settings, section **Find Games**.
   * **Steam:** Click **Find Games**, then the category **Steam** to see all your installed Steam games, also the ones that already have a profile, with their Steam Cloud status. Click **Already has a profile** or **(No path found)** to choose the save folder of that game yourself.
   * **Minecraft:** Click **New Profile...** and select **"Select from Minecraft World..."** to choose a world directly. A profile will be created using the world name and folder path.
   * **Manual Entry (Fallback):** If automatic detection fails, click **New Profile...**, enter a name, and provide the full path to the game's save folder manually.
4. **Manage Profiles:**
   * Select a profile in the list.
   * Click **Backup** to back it up.
   * Click **Restore** to restore from a previous backup.
   * Click **Manage Backups** to view and delete specific backup archives for that profile.
   * **Right-click** on a profile to access the context menu: edit profile settings, upload its backups to the cloud (once a cloud service is set up) or create a desktop shortcut for quick backups (see below).
   * To delete a profile, select it and click the **trash icon** that appears on the right (this does not delete existing backup files).
5. **Other Actions:**
   * Use **Open Backup Folder** to quickly open the base backup location in your file manager.
   * Double-click a profile to **open** the **save path** in your file manager.
   * Toggle the **Log Console** visibility using the terminal icon button.
   * Toggle the **Theme** using the sun/moon icon button.

## Desktop shortcuts & silent backup

Right-click a profile and choose the option to create a **desktop shortcut**. Double-clicking that shortcut runs a backup for that profile without opening the main window.

Those shortcuts use a silent backup mode under the hood. You can invoke the same thing yourself from a terminal, Task Scheduler, or a script:

```text
SaveState.exe --backup "Profile Name"
```

Use the exact profile name as it appears in SaveState. On Linux use the AppImage in the same way. The process exits when the backup finishes (no GUI).

## Supported Launchers

SaveState works with any launcher via drag & drop of shortcuts. Extra integration exists for:

| Launcher | Notes |
|----------|--------|
| **Playnite** | Open-source library manager that unifies all your games |
| **Heroic Games Launcher** | Open-source launcher for Epic, GOG, and Amazon Games |
| **Steam** | **Find Games**, category **Steam**, for installed games |

Also works with Epic Games, GOG Galaxy, Battle.net, Ubisoft Connect, EA App, and more — drop the game shortcut onto SaveState.

## UI reference

![Main GUI](../images/gui.png)

![Application Settings](../images/settings.png)
