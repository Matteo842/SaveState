# 01 — Analisi del codice attuale (SaveState 3.4)

Fotografia del codice Python al commit `bff0cc0` (2026-12-06, versione 3.4).
I riferimenti `file:riga` valgono per quel commit.

## 1. Numeri

- 225 file nel repository, circa 70.000 righe di Python.
- File più grandi: `cloud_utils/cloud_panel.py` 5.205 righe,
  `SaveState_gui.py` 4.916, `gui/gui_handlers.py` 4.097,
  `save_path_finder_linux.py` 2.965, `core/core_logic.py` 2.776,
  `save_path_finder.py` 2.546, `gui_components/icon_extractor.py` 2.228.
- `MainWindow.__init__` da solo è lungo circa 1.170 righe
  (`SaveState_gui.py:349-1523`).
- `DropEventMixin.dropEvent` è lungo circa 1.165 righe
  (`gui_components/drop_event_logic.py:201-1366`).
- Dipendenze principali: PySide6, pywin32/winshell, pynput, vdf, nbtlib,
  thefuzz, vmu-tools, psutil, requests, notify-py, google-api-python-client.
- 8 lingue oltre all'inglese, 1.488 testi per lingua (`lang/*.json`).
- Test: 21 file in `tests/` (cartella ignorata da git) e 3 file `test_*.py`
  nella radice. Una suite esterna "fake games" sul Desktop e il controllo
  manuale con la cartella `Desktop\games`.

## 2. Inventario delle funzioni (cosa la 4.0 deve saper fare)

Questa è la lista di parità: ogni voce deve esistere nella 4.0 oppure essere
tolta di proposito, con una decisione scritta.

### Profili
- Profilo semplice con uno o più percorsi (`path` stringa vecchio formato,
  `paths` lista).
- Gruppi ("Matrioska"): un profilo `type: group` che contiene altri profili;
  i membri sono nascosti dalla lista; impostazioni del gruppo con priorità
  gruppo > profilo > globale (`core_logic.py:559`).
- Impostazioni per profilo (`use_profile_overrides` + `overrides`): numero
  massimo di backup, compressione, dimensione massima, controllo spazio libero.
- `backup_folder_name` stabile: rinominare un profilo non sposta i backup.
- Icone: estratte dall'eseguibile, da Steam grid, da file `.desktop`/AppImage,
  oppure scelte dall'utente; pulizia delle icone orfane.
- Preferiti (`favorites_status.json`), note del profilo (`profile_notes.json`),
  note del singolo backup (`backup_notes.json`), backup bloccato che la
  rotazione non cancella (`locked_backups.json`).
- Ricerca nella lista, ordinamento, selezione multipla, menu contestuale.
- Creazione scorciatoia sul desktop che lancia `SaveState.exe --backup "nome"`.
- Script per Playnite e per Heroic che fanno il backup alla chiusura del gioco.

### Backup e ripristino
- Zip con compressione `standard` (deflate 6), `maximum` (9), `stored`.
- Nome archivio `Backup_<cartella>_<AAAAMMGG_HHMMSS>.zip` dentro
  `<cartella backup>/<backup_folder_name>/`.
- `savestate/manifest.json` dentro lo zip (schema 1: profilo, percorsi,
  piattaforma, versione app).
- Rotazione: tiene gli ultimi N, il backup bloccato non conta.
- Controlli: percorsi esistenti, dimensione massima della sorgente, spazio
  libero minimo (2 GB), sorgente dentro la cartella backup (solo nella GUI).
- Ripristino con preflight e staging: estrae accanto alla destinazione, poi
  scambia le cartelle e torna indietro se qualcosa fallisce
  (`core_logic.py:1976-2200`). Questa parte è fatta bene e va portata così.
- Protezione Zip Slip, percorsi duplicati, destinazioni sovrapposte, archivio
  dentro la destinazione.
- Ripristino da uno zip qualsiasi (senza profilo) leggendo il manifest.
- Gestione backup: elenco, cancellazione, blocco, note, apertura cartella.
- Backup All, backup dei selezionati, backup di un gruppo, annullamento.
- Modalità silenziosa `--backup "profilo"` con notifica (usata da
  scorciatoie, Playnite, Heroic, auto-backup).

### Gestori speciali di salvataggi
- **PCSX2**: estrae una sola cartella di gioco dalla memory card `.ps2` (codice
  derivato da mymcplusplus, GPLv3) e la reinserisce al ripristino.
- **Ymir (Saturn)**: estrae un singolo salvataggio da `bup-int.bin` in un
  file `.bup` e lo reimporta.
- **xemu (Xbox)**: backup "chirurgico" di un Title ID dall'HDD QCOW2/FATX nel
  formato XBSV v7, con verifica e rimappatura dei cluster al ripristino.
- **DuckStation**: se il profilo punta a `duckstation/memcards`, salva solo la
  card `<nome profilo>.mcd`.

### Rilevamento dei salvataggi
- Drag & drop di: `.exe`, `.lnk` (Windows), `.url` (Steam e altri launcher),
  `.desktop` e eseguibili Linux, AppImage, cartelle (scansione degli
  eseguibili dentro), più file insieme, URL `steam://` trascinati dal client.
- Scorciatoie dei launcher "stub" (es. Anker) risolte all'eseguibile vero.
- Riconoscimento di 33 emulatori e di Playnite/Heroic, con avviso per
  emulatori e launcher noti ma non supportati.
- Scansione INI nella cartella del gioco (whitelist/blacklist configurabili,
  chiavi `SavePath`, `Dir_0`, commenti tipo "Game data is stored at").
- Euristica con punteggio: posizioni note (Documents, Saved Games, AppData,
  Steam userdata, Proton compatdata...), somiglianza del nome (fuzzy,
  abbreviazioni, numeri romani, acronimi), contenuto delle cartelle (estensioni
  e nomi tipici dei salvataggi), penalità per cartelle di altri giochi.
  Due motori separati: Windows (`save_path_finder.py`) e Linux
  (`save_path_finder_linux.py`), con scale di punteggio diverse.
- Gestione Steam: elenco giochi installati, utenti `userdata`, stato Steam
  Cloud per gioco (API store + cache), configurazione in blocco.
- Minecraft: mondi di Minecraft vanilla e Prism Launcher.
- Finestra di scelta del percorso con badge "contiene salvataggi" e percorsi
  accorciati; finestra multi-profilo con barra di avanzamento e annulla.

### Automatismi
- Auto-backup per profilo: `interval_changed`, `interval_fixed`,
  `process_close` (backup quando il processo del gioco si chiude), con
  controllo di "quiete" dei file prima di archiviare (`backup/backup_safety.py`).
- Caricamento cloud dopo l'auto-backup (opzione `sync_online`).
- Avvio con il sistema (`--minimized`, tray), riduzione a icona nel tray.
- Controllo aggiornamenti su GitHub, download e sostituzione dell'eseguibile.

### Cloud
- Provider: Google Drive (OAuth loopback), WebDAV, FTP/FTPS, SMB/NAS
  (UNC su Windows, `gio mount` su Linux), Git (CLI di sistema).
- Upload/download/cancellazione per profilo, sync all'avvio, sync periodico,
  limiti di spazio e di numero, limite di banda, collegamento di una cartella
  scaricata a un profilo esistente (`cloud_utils/profile_linking.py`).

### Interfaccia
- Tema chiaro/scuro (QSS, `common/themes.py` 1.201 righe), 9 lingue con
  selettore e bandiere disegnate a mano, notifiche personalizzate impilate,
  overlay "Drop Here", effetto drag globale (pynput, opzionale), console log,
  modalità sviluppatore.
- Supporto controller completo (XInput su Windows, SDL2 su Linux/Steam Deck):
  navigazione, badge sui pulsanti, scorciatoie personalizzabili per profilo.
- Modalità portable: configurazione dentro `<cartella backup>/.savestate`,
  puntatore nascosto accanto all'eseguibile.
- Specchio della configurazione in `<cartella backup>/.savestate` con
  rotazione degli snapshot e ripristino da lì.
- Istanza singola: un secondo avvio porta in primo piano il primo.

## 3. Mappa dei moduli

```
main.py                  avvio, istanza singola (QSharedMemory + QLocalServer + lock file Linux), --backup
config.py                costanti (liste publisher, estensioni, cartelle vietate, punteggi), percorsi default
SaveState_gui.py         MainWindow: UI, tray, controller, overlay, menu contestuale, editor profilo
gui/gui_handlers.py      handler di tutti i pulsanti: backup, restore, settings, steam, gruppi, editor
gui/gui_utils.py         WorkerThread, DetectionWorkerThread (contiene la scansione INI!), notifiche, apri cartella
gui_components/          drag&drop, finestre di dialogo, icone, preferiti, note, lock, temi, lingua
dialogs/                 finestre: settings, restore, manage backups, steam, gruppi, emulatori, xemu
core/core_logic.py       profili, gruppi, backup, restore, rotazione, manifest, mirror JSON
core/settings_manager.py settings.json, portable mode, migrazioni, specchio
core/safe_json.py        scrittura JSON atomica
backup/                  backup silenzioso, auto-backup, controllo quiete, validazione cartella backup
save_path_finder*.py     euristiche di ricerca (Windows e Linux separati)
emulator_utils/          33 adattatori emulatore + mymc (PS2) + xemu_lab (QCOW2/FATX)
launcher_utils/          Playnite (parser BSON/LiteDB), Heroic
cloud_utils/             provider, pannello cloud (contiene la logica di sync), impostazioni cloud
common/                  steam, minecraft, scorciatoie, autostart, processi, i18n, temi, utilità
managers/                controller, updater
tools/                   CLI vecchia, SaveStateTools.pyw (packaging PyInstaller), i18n_check, banner
```

Dipendenze che vanno nella direzione sbagliata (il nucleo importa la GUI):
`core_logic.py` importa `gui_components.lock_backup_manager` (`:960`),
`gui_components.icon_extractor` (`:870`, `:927`),
`gui_components.backup_notes_manager` (`:2513`),
`gui_components.favorites_manager` (`:2616`);
`backup_runner.py` importa `gui.gui_utils.NotificationPopup`;
`auto_backup_manager.py` usa `QTimer` e `WorkerThread`.
Nella 4.0 il nucleo non conosce l'interfaccia.

## 4. Flussi principali (come funzionano oggi)

### 4.1 Drag & drop (il flusso più intricato)

Il codice è sparso su cinque file:

1. `SaveState_gui.py:1666-1800` — `dragEnterEvent`/`dropEvent` della finestra:
   overlay, prepara `winshell`/`pythoncom`, delega al gestore.
2. `gui_components/drag_drop_handler.py` — `DragDropHandler` (eredita
   `DropEventMixin`): dettagli Steam (`_get_steam_game_details`), scansione
   cartelle per eseguibili (`_scan_directory_for_executables`), analisi
   multi-profilo con un thread per file (`_handle_profile_analysis`),
   riconoscimento emulatori/launcher, drop di URL Steam.
3. `gui_components/drop_event_logic.py` — `DropEventMixin.dropEvent`
   (1.165 righe), nell'ordine:
   - cerca un URL Steam nel testo, negli URL o dentro un file `.url`;
     se c'è ed è un drop singolo → `handle_steam_url_drop`;
   - raccoglie i file: cartella → scansione eseguibili; `.lnk` a cartella →
     scansione; più file → filtro;
   - drop singolo: emulatore non supportato → avviso; launcher non supportato →
     avviso; launcher supportato → elenco giochi di Playnite/Heroic → finestra
     multi-profilo; emulatore supportato → flussi speciali scritti in linea
     (SameBoy, ares in due passi, melonDS/mGBA/Snes9x con richiesta della
     cartella ROM, RetroArch in due passi: core poi giochi) → finestra di
     selezione; altrimenti risolve `.lnk`/`.url`/`.desktop`, ricava nome e
     cartella di installazione e avvia `DetectionWorkerThread`;
   - più file → `MultiProfileDialog` e un `DetectionWorkerThread` per file.
4. `gui/gui_utils.py:45-445` — `DetectionWorkerThread.run`: scansione INI,
   poi `core_logic.guess_save_path` (che sceglie il motore Windows o Linux
   all'import, `core_logic.py:19-24`), unisce, ordina per punteggio.
5. `gui_components/profile_creation_manager.py:695` e
   `drag_drop_handler.py:695` — `on_detection_finished`: finestra di scelta
   del percorso, conferma, creazione del profilo, icona.

Nella 4.0 questo diventa una pipeline in tre stadi nel nucleo
(risolvi l'input → identifica → localizza i salvataggi), vedi architettura §5.

### 4.2 Backup

Sette punti diversi avviano un backup, ognuno con i suoi controlli:

| Punto | File | Controlli fatti |
|---|---|---|
| Pulsante Backup (un profilo) | `gui/gui_handlers.py:1532` | percorsi mancanti scartati, sorgente dentro la cartella backup bloccata, spazio libero ≥ 2 GB, **PCSX2 selettivo** |
| Backup dei selezionati | `gui/gui_handlers.py:1299` (chiamata a `:1408`) | propri |
| Backup All | `gui/gui_handlers.py:1026` (chiamata a `:1159`) | propri |
| Gruppo / silenzioso / scorciatoia | `backup/backup_runner.py:268`, `:381` | spazio libero ≥ dimensione sorgente + 2 GB, nessun controllo ricorsione |
| Auto-backup | `backup/auto_backup_manager.py:76` | controllo quiete, poi `run_silent_backup` |
| PCSX2 | `emulator_utils/pcsx2_manager.py:298` | estrae in temp, poi `perform_backup` |
| CLI vecchia | `tools/game_saver_cli.py:392` | quasi nessuno |

`core_logic.perform_backup` (`:1687`) poi decide da solo i casi xemu, Ymir e
DuckStation guardando il dizionario del profilo.

### 4.3 Configurazione

Tre fonti possibili per la cartella di configurazione
(`core/settings_manager.py:204`): override in memoria, `settings.json` in
AppData con `portable_config_only`, puntatore `.savestate_portable.json`
accanto all'eseguibile, e come ultima risorsa
`<BACKUP_BASE_DIR di default>/.savestate`. Ogni salvataggio copia i JSON in
`<cartella backup>/.savestate` (specchio) e, in base alla modalità, li migra
tra AppData e cartella portable. I file coinvolti sono 6:
`settings.json`, `game_save_profiles.json`, `favorites_status.json`,
`cloud_settings.json`, `locked_backups.json`, più note profilo/backup.

## 5. Bug e debito tecnico trovati

Ordinati per gravità. "Rust" indica come la 4.0 lo evita. Questi bug non si
correggono nella 3.x: la 4.0 li evita per costruzione e ognuno ha il suo test
(decisione del 2026-12-12).

### Sicurezza
1. **Password FTP scritta in chiaro nel log**:
   `cloud_utils/cloud_panel.py:2402` fa
   `logging.info(f"FTP configuration saved: {config}")` con `ftp_password`
   dentro. Il log è visibile nella console dell'app e viene incollato nelle
   issue. (WebDAV invece la maschera, `:2510`.)
2. **Password FTP e WebDAV salvate in chiaro** in `cloud_settings.json`
   (`cloud_settings_manager.py:131`) e copiate nello specchio
   `<cartella backup>/.savestate/cloud_settings.json` (`:150`), che può
   stare su OneDrive o su un NAS. I commenti "Will be handled securely" in
   `ftp_config_dialog.py:306` e `webdav_config_dialog.py:351` non sono veri.
   SMB invece tiene la password solo in memoria.
   Rust: portachiavi del sistema (`keyring`), mai segreti in JSON o nel log.
3. **L'updater non verifica l'archivio scaricato** (nessun hash né firma in
   `managers/update_manager.py`): scarica lo zip della release e sostituisce
   l'eseguibile. Rust: firma minisign verificata prima di installare.
4. **Token Google Drive salvato con `pickle`**
   (`cloud_utils/google_drive_manager.py:198`, `:261`): caricare un pickle
   modificato esegue codice. Anche le mappe titoli `.pkl` sono pickle.
   Rust: token nel portachiavi, dati in formati senza codice eseguibile.

### Correttezza dei backup
5. **Backup selettivo PCSX2 solo dal pulsante singolo**
   (`gui_handlers.py:1597`). Backup All, selezionati, gruppi, scorciatoie,
   auto-backup e controller passano da `perform_backup` e salvano l'intera
   memory card. Il ripristino PCSX2 selettivo invece c'è anche nel ripristino
   multiplo (`:1875`, `:2047`), quindi backup e ripristino possono non
   corrispondere.
6. **Lo zip viene scritto direttamente con il nome finale**
   (`core_logic.py:1796`). Se il PC si spegne a metà resta uno zip troncato
   che la rotazione conta come buono e che può far cancellare un backup
   vecchio sano. Rust: scrittura in `.tmp`, verifica, poi rinomina.
7. **File saltati in silenzio**: se un file non si può leggere durante il
   backup, `_add_directory_to_zip` lo scrive solo nel log
   (`core_logic.py:1630-1633`) e il backup risulta riuscito.
8. **Regole diverse tra GUI e backup silenzioso**: il controllo "sorgente
   dentro la cartella backup" c'è nel backup singolo (`gui_handlers.py:1689`),
   in Backup All (`:1143`) e nell'editor (`:3086`), ma non nel backup dei
   selezionati né in quello silenzioso; in più confronta stringhe con
   `startswith`, quindi con cartella backup `D:\Backup` un salvataggio in
   `D:\Backup2\Gioco` viene bloccato come se fosse dentro.
   Lo spazio libero richiesto è 2 GB nella GUI ma "dimensione sorgente + 2 GB"
   nel silenzioso (`backup_runner.py:532`); la GUI scarta i percorsi mancanti e
   continua, `perform_backup` invece fallisce se ne manca uno.
9. **DuckStation dipende dal nome del profilo**: salva solo la card se il
   nome è `DuckStation - <card>` (`core_logic.py:1142`). Rinominare il profilo
   cambia cosa viene salvato.
10. `list_available_backups`: se `getmtime` fallisce, `backup_datetime` resta
    non definito o con il valore del file precedente (`core_logic.py:1870-1876`).

### Configurazione
11. `load_settings` tratta un `settings.json` rotto come primo avvio
    (`settings_manager.py:470-475`): parte la procedura iniziale e il file viene
    sovrascritto. Per i profili invece esiste la copia `.corrupt-…`.
12. Percorso dei profili fissato all'import (`core_logic.py:36-50`): per
    questo `main.py:672` deve fare `importlib.reload` e i test devono
    manipolare variabili globali prima dell'import.
13. `main.py:676`: il ramo di riserva usa `backup_runner`, che in modalità GUI
    non è importato → `NameError` se il primo tentativo fallisce.
14. `check_updates_on_startup` è `True` di default ma il commento dice
    "Disabled by default to respect no internet unless user asks"
    (`settings_manager.py:364-366`). Da decidere e documentare.
15. Specchi e migrazioni scritti in 4 moduli diversi, alcuni con
    `shutil.copy2` non atomico; `cloud_settings.json`, preferiti, lock e note
    non usano ancora `write_json_safely`.
16. Ogni `save_profiles` rilegge `settings.json` (`core_logic.py:907`).

### Struttura
17. Due motori di ricerca separati con punteggi diversi (Windows e Linux).
18. `config.py` definisce due volte `COMMON_SAVE_FILENAMES` (`:457`, `:786`),
    `SIMILARITY_IGNORE_WORDS` (`:672`, `:816`, la seconda vince e la lista lunga
    non viene mai usata) e tutto il blocco `SCORE_LINUX_*` (`:704`, `:829`);
    il motore Linux poi usa costanti proprie (`save_path_finder_linux.py:158`).
19. La scansione INI vive dentro un `QThread` della GUI (`gui_utils.py:70-420`).
20. La logica di sync cloud (periodica, all'avvio, dopo l'auto-backup) vive
    nel pannello GUI (`cloud_panel.py:4426-5100`).
21. `GoogleDriveManager` non eredita `StorageProvider`; il pannello lo tratta a
    parte in 35 punti.
22. `sync_all_profiles` non ha effetto: i due rami dell'`if` sono identici
    (`cloud_panel.py:4746-4749`).
23. Classe fantasma `DragDropHandler` in fondo a `drop_event_logic.py:1552`;
    flussi ares/RetroArch/SameBoy duplicati dentro `dropEvent`.
24. Campi del profilo con alias: `path`/`paths`, `title_id`/`id`,
    `steam_appid`/`appid`; tipi di ritorno diversi tra gli adattatori emulatore
    (dict, lista, `None` per "chiedi all'utente").
25. Istanza singola con tre meccanismi insieme (memoria condivisa Qt, socket
    locale, lock file Linux) e pulizia di file temporanei di Qt (`main.py:71-180`).
26. Le notifiche impilate si coordinano tra processi tramite file
    (`gui_utils.py:770-890`).
27. Codice morto o vecchio: 4 file `.spec` di PyInstaller e
    `tools/SaveStateTools.pyw` (la CI usa Nuitka), `tools/game_saver_cli.py`
    (richiede `colorama`, non in `requirements.txt`), commento "application is
    now English-only" in `main.py:641`.

### Già sistemati nella 3.x (da non perdere)
Dal registro dell'audit di novembre 2026: falsi positivi emulatori
(`_path_starts_with_keyword`), import Playnite/Heroic che non salvava,
scrittura JSON atomica, annullamento del drop multiplo, lampeggio
dell'overlay. I test locali relativi (`tests/test_*.py`) diventano casi di test
della 4.0.

## 6. Cosa funziona bene e va portato quasi uguale

- Ripristino con preflight, staging e rollback (`core_logic.py:1976-2200`).
- Controllo di quiete prima dell'auto-backup (`backup/backup_safety.py`).
- `backup_folder_name` stabile e manifest dentro lo zip.
- Sistema di traduzione con chiave inglese (`common/i18n.py`): semplice e
  stabile, i JSON si riusano così come sono.
- Motore xemu chirurgico (con il suo laboratorio pubblicato in `xemu_tools`).
- Ordine dei controlli emulatore (Lichii/Eglantine prima di Eden) e il
  controllo "il percorso inizia con la parola chiave".

## 7. Segnali dalle issue

- #44, #49: falsi positivi antivirus del binario Nuitka onefile.
- #21: avvio Linux rotto da memoria condivisa e socket rimasti.
- #70: Flatpak richiesto.
- #71: rilevamento automatico di tutti i giochi del PC (suggerito il manifest
  di Ludusavi).
- #68: RomM come provider di sync.
- #60, #20, #22, #23, #24: la modalità portable ha richiesto molti giri.

Ludusavi (Rust, licenza MIT) è il concorrente diretto più vicino e fa già
molte di queste cose con iced; conviene studiarne le scelte, senza copiarne
l'aspetto.
