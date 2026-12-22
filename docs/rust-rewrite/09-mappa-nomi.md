# 09 — Dove è finito cosa: mappa dei nomi dalla 3.x alla 4.0

Per ritrovare nella 4.0 quello che nella 3.x stava in `config.py`,
`core_logic.py`, `SaveState_gui.py` e negli altri file.

Come orientarsi:
- Ogni cartella in `rust/crates/` (un "crate") ha un `README.md` in italiano
  che spiega cosa fa, file per file. Si parte sempre da lì.
- L'interfaccia (`rust/apps/savestate-gui/ui/src/`) è scritta in React e i
  file hanno i nomi della 3.x: `MainWindow.tsx` è `SaveState_gui.py`,
  `SettingsDialog.tsx` è `dialogs/settings_dialog.py`, e così via.
- I file di traduzione `lang/*.json` non cambiano.
- Regola della 4.0: il motore non sa niente dell'interfaccia. Nella 3.x
  `core_logic.py` importava pezzi della GUI; nella 4.0 la GUI chiama il motore
  e mai il contrario.

Nota sulla struttura (2026-12-13): rispetto a `02-architettura-rust.md`, la
memory card PS2 e xemu hanno un crate ciascuno (`ss-ps2mc`, `ss-xemu`) invece
di stare dentro `ss-formats`, così si possono scrivere in parallelo. I gestori
speciali (PCSX2, xemu, …) stanno in `ss-engine`, ognuno nel suo file.

## File principali

| 3.x | 4.0 |
|---|---|
| `main.py` | avvio, istanza singola e `--backup`: `rust/apps/savestate-gui/src-tauri/`; riga di comando: `rust/apps/savestate-cli/` |
| `config.py` | costanti: `ss-model`; liste lunghe (publisher, estensioni, cartelle vietate, punteggi): file `data/*.toml` |
| `SaveState_gui.py` | `rust/apps/savestate-gui/ui/src/MainWindow.tsx` |
| `core/core_logic.py` | profili e gruppi: `ss-model`; zip, manifest, rotazione, ripristino: `ss-archive`; "fai il backup di questo profilo" (uguale per pulsante, Backup All, gruppo, scorciatoia, auto-backup): `ss-engine` |
| `core/settings_manager.py` | contenuto di `settings.json`: `ss-model`; dove stanno i file, portable, specchio, migrazioni: `ss-store` |
| `core/safe_json.py` | `ss-store` (scrittura atomica) |
| `gui/gui_handlers.py` | i comandi che la GUI chiama: `ss-service`; il resto dentro i componenti React |
| `gui/gui_utils.py` | thread di lavoro: task in `ss-service`; scansione INI: `ss-detect`; notifiche: finestra toast in `savestate-gui` |

## Cartelle

| 3.x | 4.0 |
|---|---|
| `backup/backup_runner.py` | `ss-engine` + `savestate-cli` |
| `backup/auto_backup_manager.py`, `backup_safety.py` | `ss-scheduler` |
| `backup/backup_dir_validator.py` | `ss-engine` (controlli prima del backup) |
| `save_path_finder.py`, `save_path_finder_linux.py` | `ss-detect` (prima uguali alla 3.x, poi un solo motore) |
| `gui_components/drop_event_logic.py`, `drag_drop_handler.py` | cosa è stato trascinato (`.lnk`, `.url`, cartelle, Steam, launcher): `ss-sources`; dove sono i salvataggi: `ss-detect`; overlay e finestre: componenti React |
| `gui_components/` (resto) | componenti React con lo stesso nome: `ProfileListManager`, `MultiProfileDialog`, `SavePathSelectionDialog`, `EmptyState`, `UpdateIndicator`…; preferiti, note e lock: dati in `ss-store`, interfaccia in React |
| `gui_components/svg_icons.py` | icone SVG nel frontend, stessi disegni |
| `gui_components/theme_manager.py`, `common/themes.py` | variabili CSS (tema chiaro e scuro) |
| `dialogs/` | `rust/apps/savestate-gui/ui/src/dialogs/`, stessi nomi |
| `emulator_utils/<emulatore>` | `ss-emulators`, un file per emulatore |
| `emulator_utils/pcsx2_mymc/` | `ss-ps2mc` (scritto da zero, solo quello che serve a SaveState) |
| `emulator_utils/xemu_lab/` | `ss-xemu` |
| `launcher_utils/` | `ss-sources` (Playnite, Heroic) |
| `cloud_utils/*_provider.py`, `google_drive_manager.py` | `ss-cloud` |
| `cloud_utils/cloud_panel.py` | logica di sync: `ss-cloud`; pannello: `CloudPanel.tsx` |
| `common/steam_utils.py`, `steam_cloud_utils.py`, `shortcut_utils.py`, `minecraft_utils.py`, `launcher_urls.py` | `ss-sources` |
| `common/autostart_utils.py`, `process_watch_utils.py` | `ss-platform` |
| `common/i18n.py` | `ss-i18n` (motore e CLI) + `i18next` (interfaccia) |
| `managers/controller_manager.py` | `ss-controller` (lettura) e `ui/src/controller/` nella GUI (gestore del focus in React) |
| `managers/update_manager.py` | `ss-updater` |
| `tools/i18n_check.py` | `cargo xtask i18n-check` |
| `tools/game_saver_cli.py` | `savestate-cli` |

## Crate nuovi senza un file 3.x preciso

| Crate | Cosa fa |
|---|---|
| `ss-service` | lo strato tra GUI e motore: comandi e avvisi (avanzamento, backup finito) |
| `xtask` | attrezzi per lo sviluppo: fa girare la 3.x come termine di confronto (`cargo xtask parity-export`) |
