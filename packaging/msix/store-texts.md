# Texts for Partner Center

## Submission options > unvirtualizedResources (at most 500 characters)

SaveState backs up and restores game saves. The restored files belong to other programs, the games, which read the real %LOCALAPPDATA% and %APPDATA%. With virtualization a restored folder goes to our private LocalCache: the game finds nothing and the user loses the save (tested on Windows 10 22H2). Every game has its own folder, so ExcludedDirectories cannot list them. Registry: only the optional "Start with Windows" value in HKCU Run. No admin rights. Full test: see Notes for certification.

## Additional Testing Information > why unvirtualizedResources (in the notes)

SaveState is a backup and restore utility for video game saves. The files it restores belong to other programs: the games installed on the user's PC, which read their saves from the real %LOCALAPPDATA% and %APPDATA%. A restored save is useful only if the game can see it.

With the default file system virtualization, a folder that SaveState creates under AppData\Local or AppData\Roaming is redirected to the private LocalCache of the package. We tested this on Windows 10 22H2 (19045) with a minimal MSIX package that replaces a save folder the way SaveState does (extract next to the old folder, rename, delete the old folder):

- Without the capability: the app reports success, but the game finds no save folder at all in AppData\Local and AppData\Roaming. The old save has been deleted and the restored one is only in the LocalCache of the package. The user loses their save. The same happens on a new PC, where the save folder does not exist yet.
- With unvirtualizedResources and FileSystemWriteVirtualization disabled: the restored save is in the real folder and the game reads it.

So the capability is needed to prevent data loss in the main feature of the product.

ExcludedDirectories (Windows 11) is not enough: every game chooses its own folder, so the list cannot be known in advance, and Windows 10 ignores it.

RegistryWriteVirtualization is disabled for one value only: the optional "Start with Windows" setting, off by default, writes HKCU\Software\Microsoft\Windows\CurrentVersion\Run\SaveState. The user turns it on and off in the settings.

What stays after uninstalling: the user's own saves, in the folders of their games (they must stay), the backups in the folder the user chose, and the settings in %LOCALAPPDATA%\SaveState. SaveState writes to the folder of a game only when the user asks to restore. It never asks for administrator rights.

The project is open source: https://github.com/Matteo842/SaveState

## Submission options > runFullTrust (not asked for 4.0: already approved)

SaveState is a Win32 desktop program (Rust and WebView2). It needs full trust to find, read and restore the saves of the user's games, which are in many different folders (Documents, Saved Games, AppData, the folders of Steam and of the emulators).

## Additional Testing Information > Notes for certification

No account is needed. To try it: start SaveState, drag the shortcut or the folder of a game into the window (or make a new profile and choose any folder with a few files), press Backup, change a file in the folder, press Restore: the file goes back to how it was. Cloud Sync is optional.

This update replaces version 2.6.0. The app was rewritten in Rust. WebView2 is required (part of Windows 11 and of almost every Windows 10).

## Store listing > What's new in this version

SaveState 4.0: rewritten from zero, much faster and only about 13 MB to download.

• Opens much faster and finds the saves of your games much faster
• New look, with a pure black OLED theme and an editor to make and share your own themes
• New Cloud Sync window: each profile says if it is up to date, to upload or to download
• New settings, where every option explains itself
• Restore from a ZIP backup without a profile, also after losing your configuration
• Desktop backup shortcuts with the icon of the game
• Cloud passwords are kept by Windows Credential Manager
• Better support for many emulators and many fixes

Your profiles, notes, settings and backups are kept. If you use Google Drive, sign in once more.

## Properties > Privacy policy URL

https://github.com/Matteo842/SaveState/blob/main/docs/PRIVACY.md

(The old address, without `docs/`, answers 404.)
