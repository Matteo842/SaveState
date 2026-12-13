# 06 — Strategia di test

Principio: **la 4.0 è pronta quando i test dimostrano che fa tutto quello che
fa la 3.x, uguale o meglio e mai peggio, non quando "sembra funzionare"**. Il
Python è un metro di confronto, non un modello da copiare (regola in
`03-piano-migrazione.md` §1). Ogni differenza è scritta nel test con il
motivo. Unica eccezione: il rilevamento (`save_path_finder.py`,
`save_path_finder_linux.py`, scansione INI), portato 1 a 1 e confrontato con
la 3.x a tolleranza zero; il finder Linux in CI su Ubuntu con la suite fake
games.

## 1. Livelli

| Livello | Cosa prova | Strumenti | Dove gira |
|---|---|---|---|
| Unità | una funzione o un tipo | `cargo nextest`, `proptest`, `insta` | CI, ogni push |
| Differenziale (Python oracolo) | dove Rust e 3.x danno risultati diversi sugli stessi dati, e se la 4.0 è uguale o migliore | `xtask parity-*`, Python 3.x installato | CI (fixture) e locale (dati reali) |
| Compatibilità formati | zip e JSON passano tra 3.x, 4.0 e Android | fixture + Python | CI |
| Integrazione | crate insieme su un filesystem finto | `tempfile`, `assert_fs`, `assert_cmd` | CI |
| Provider cloud | ogni provider rispetta lo stesso contratto | server locali, `wiremock` | CI Linux |
| Fuzzing | i parser binari non vanno in panic né scrivono fuori | `cargo-fuzz` | settimanale in CI e locale |
| GUI | schermate, testi tagliati, flussi principali | test del frontend, WebDriver, screenshot | CI |
| Pacchetto | l'eseguibile firmato parte e fa un backup | smoke test | CI di release |
| Manuale | dati e giochi veri di Matteo | cartella `Desktop\games`, suite fake games | prima di ogni beta |

## 2. Il Python come oracolo

`rust/xtask` contiene comandi che lanciano la 3.x in modalità senza GUI e
salvano il risultato in JSON; i test Rust confrontano le loro uscite con quei
file.

- `parity-export-config`: dato un set di JSON 3.x → profili caricati,
  impostazioni effettive per ogni profilo, cartella di configurazione scelta.
- `parity-export-detect`: dato un elenco di input (scorciatoie, nomi, cartelle
  di installazione) → lista `(percorso, punteggio, has_saves)` di
  `DetectionWorkerThread.run` (INI + euristica), nello stesso ordine.
- `parity-export-emulators`: dato un albero di fixture per emulatore → profili
  trovati.
- `parity-export-archive`: zip creati dalla 3.x per ogni tipo di profilo.
- `parity-export-fuzzy`: tabelle di coppie di stringhe con i punteggi
  `thefuzz` (`ratio`, `partial_ratio`, `token_sort_ratio`, `token_set_ratio`).

Regole:
- I file prodotti vanno in `rust/tests/parity/` e sono versionati: un cambio
  di comportamento si vede nel diff.
- Il Python va sempre eseguito in sandbox: `LOCALAPPDATA`/`XDG_DATA_HOME`
  temporanei, `config.BACKUP_BASE_DIR` e
  `settings_manager._RUNTIME_CONFIG_DIR_OVERRIDE` impostati **prima** di
  importare `core_logic` (il percorso di `profiles.json` è fissato
  all'import), con controllo che tutti i percorsi stiano nella sandbox.
- Le differenze di maiuscole nei percorsi dovute alle abbreviazioni da `set`
  non sono regressioni (già osservato nel controllo `Desktop\games`): il
  confronto le normalizza.

## 3. Test per crate

### ss-model
- Lettura di ogni variante 3.x: formato vecchio `nome → stringa`, `path`,
  `paths`, gruppi, membri, override con `use_profile_overrides` acceso e
  spento, `auto_backup` con i tre modi, campi emulatore (PCSX2, Ymir, xemu con
  `title_id` e con `id`, DuckStation dal prefisso del nome), `steam_appid`/`appid`.
- Round-trip: leggi → scrivi → rileggi dà lo stesso valore; i campi sconosciuti
  restano.
- Validazione: un profilo in due gruppi, gruppo vuoto, gruppo dentro gruppo,
  nomi duplicati → errore con tipo.
- Impostazioni effettive: tabella di casi gruppo > profilo > globali,
  confrontata con `get_effective_profile_settings` della 3.x.
- `settings.json` rotto → copia `.corrupt-…` e avviso, **non** primo avvio.

### ss-store
- `ConfigLocation::resolve`: una riga di tabella per ogni combinazione di
  AppData presente/assente, `portable_config_only`, puntatore presente/rotto,
  `APPIMAGE`, cartella default con `.savestate`.
- Scrittura atomica: crash simulato tra scrittura e rename lascia il file
  vecchio integro; `PermissionError` momentaneo (antivirus) → ritenta.
- Specchio: scritto solo dopo il principale; mai da un principale illeggibile;
  rotazione snapshot; nessun segreto nello specchio.
- Migrazione 3.x: copia in `backup-v3/`, password spostate nel portachiavi
  (portachiavi finto nei test) e tolte dal JSON e dallo specchio.
- Lock tra processi: due scrittori contemporanei non perdono dati.

### ss-archive
- Nome e struttura degli zip identici alla 3.x per: una cartella, più
  cartelle, un file, più file, nomi Unicode, percorsi lunghi Windows.
- Uno zip creato dalla 3.x si ripristina con Rust e viceversa (fixture in
  entrambe le direzioni).
- Manifest schema 1 e 2 letti; zip senza manifest letti.
- Crash durante la creazione: resta solo `.tmp`, che la rotazione ignora e la
  pulizia rimuove; il backup precedente non viene cancellato.
- File illeggibile durante il backup → backup fallito con l'elenco dei file.
- Rotazione: N mantenuti, il bloccato escluso dal conteggio e mai cancellato,
  ordine per data, zip estranei nella cartella ignorati.
- Ripristino (portare tutti i casi di `_preflight_generic_restore`): Zip Slip
  (`../`, percorsi assoluti, lettere di unità, backslash), membri duplicati,
  destinazioni sovrapposte, archivio dentro la destinazione, radice del disco
  come destinazione, file al posto di cartella e viceversa, strategia per nome
  file, mappa da manifest su un altro sistema operativo.
- Staging e rollback: errore durante l'estrazione → salvataggi attuali
  intatti; errore durante lo scambio → stato precedente ripristinato; link
  simbolici e junction: si ripristina nel bersaglio, il link resta.
- `proptest`: nomi di cartella casuali per `sanitize_foldername` (stesso
  risultato della 3.x su un campione generato dal Python).

### ss-engine e ss-handlers
- Un test per ogni modo di avviare un backup (pulsante, Backup All,
  selezionati, gruppo, `--backup`, controller, auto-backup) che verifica che
  passino tutti dallo stesso piano con gli stessi controlli. Questo test
  avrebbe trovato il bug PCSX2 della 3.x.
- Controlli: sorgente dentro la cartella backup (per componenti, compreso il
  caso `D:\Backup` / `D:\Backup2`), percorsi mancanti, dimensione massima,
  spazio libero con disco finto.
- PCSX2: estrazione e reinserimento di una cartella di gioco in una memory
  card di prova; la card risultante è identica byte per byte a quella
  prodotta dalla 3.x; le altre cartelle della card non cambiano.
- Ymir: estrazione/import su `bup-int.bin` di prova, confronto con la 3.x.
- xemu: backup e ripristino su un QCOW2 piccolo di prova (anche con
  rimappatura dei cluster), verifica attiva, rifiuto se xemu è aperto
  (processo finto), confronto con la 3.x e con `xemu_tools`.
- DuckStation: solo la card scelta finisce nello zip; rinominare il profilo non
  cambia niente.
- Annullamento a metà: nessun file parziale, nessuna rotazione.

### ss-formats
- Per ogni parser: fixture reali piccole (memory card PS2 formattata con un
  salvataggio, `bup-int.bin`, `PARAM.SFO` PSP/PS3/Vita, `control.nacp`,
  `imkvdb`, `banner.bin` GC e Wii, dump VMU, database LiteDB di Playnite,
  `level.dat`) con l'uscita attesa generata dal Python.
- Fuzzing: nessun panic, nessuna lettura fuori dai limiti, tempo limitato su
  input enormi o ciclici (catene di cluster FAT circolari).

### ss-sources
- `.lnk`: destinazione, argomenti, cartella di lavoro, icona; scorciatoie con
  variabili d'ambiente; stub Anker; `.lnk` a cartella.
- `.url`: Steam (`steam://rungameid/<id>`), Epic, GOG, file malformati.
- `.desktop`: `Exec` con argomenti e quote, `Icon`, `Path`; AppImage.
- Cartelle: scelta degli eseguibili candidati identica a
  `_scan_directory_for_executables`.
- Steam: librerie multiple, `appmanifest` con caratteri strani, più utenti in
  `userdata`, giochi in blacklist, Steam su Linux nativo/Flatpak/Snap.
- Heroic: Legendary, GOG, Nile, sideload; nativo e Flatpak.
- Playnite: database bloccato → errore con tipo.

### ss-emulators
- Per ogni adattatore un albero di fixture con le cartelle e i file che legge
  (generato da uno script, non copiato da un PC vero) e l'uscita attesa dal
  Python.
- Riconoscimento: tutti i casi del test 3.x sui falsi positivi
  (`Little Nightmares`, `Softwares`, `Garden of Eden`, `Sweden`), ordine
  Lichii/Eglantine/Eden, Kyty, emulatori noti non supportati.
- `NeedsInput`: RetroArch (core poi giochi), ares (sistema poi gioco),
  melonDS/mGBA/Snes9x (cartella ROM), SameBoy.

### ss-detect
- Parità su tre insiemi:
  1. fixture sintetiche versionate (alberi di cartelle con salvataggi finti
     per Windows e Linux, compresi Proton `compatdata`, Wine, Flatpak, Snap,
     `LocalLow`, Documents su OneDrive, Steam `userdata`);
  2. la suite "fake games" (manifest Ludusavi + nomi Steam) eseguita in
     sandbox;
  3. la cartella `Desktop\games` di Matteo (solo in locale, risultati
     confrontati con la 3.x come nella routine attuale).
- I test di regressione già scritti per la 3.x (`test_save_path_finder_*`,
  `test_linux_save_path_finder_regression`, `test_numbered_save_path_alias`,
  `test_windows_steam_userdata_regression`) diventano casi Rust.
- Scansione INI: chiavi standard, `[DEFAULT]`, percorsi relativi alla cartella
  del gioco, commenti tipo `### Game data is stored at`, file in cp1252.
- Somiglianza dei nomi usata dai due finder: punteggi identici a
  `thefuzz` (`ratio`, `partial_ratio`, `token_sort_ratio`, `token_set_ratio`),
  tabelle generate dal Python, tolleranza zero.
- Annullamento: la ricerca si ferma entro un tempo massimo.
- Prestazioni: tempo per gioco su un albero grande (soglia in CI per accorgersi
  dei peggioramenti).

### ss-cloud
- Pianificatore di sync (funzione pura): tabella di casi locale/remoto
  (solo locale, solo remoto, entrambi uguali, remoto più nuovo, locale più
  nuovo, stesso nome con hash diverso, limite di numero, limite di spazio).
- Contratto provider: la stessa suite (connetti, lista, carica, scarica,
  cancella, annulla a metà, file da 0 byte, nome Unicode, file grande con
  avanzamento) contro: WebDAV locale, FTP locale (anche FTPS), Samba in
  container, repository git bare, Google Drive finto con `wiremock`
  (compresi errori 429/5xx con ritentativi e token scaduto).
- Struttura remota identica alla 3.x: una cartella caricata dalla 3.x è vista
  dalla 4.0 e viceversa (nomi `SaveState Backups` e `SaveState_Backups`).
- Segreti: nessuna password nel log (test che cattura il log e cerca la
  password), nessuna password nei JSON.
- Collegamento cartella scaricata → profilo (porting dei test
  `test_cloud_profile_linking.py`).

### ss-scheduler
- Orologio finto (`tokio::time::pause`): intervallo fisso salta i duplicati,
  "a modifica" controlla solo allo scadere, cooldown tranne che per la
  chiusura del processo, un backup alla volta.
- Chiusura processo: elenco processi finto che passa da presente ad assente.
- Controllo quiete: file che cambiano → backup rimandato e poi saltato;
  file stabili → backup.
- Upload dopo l'auto-backup solo se il provider è configurato e la rete c'è.

### ss-platform e ss-updater
- Scorciatoie: la scorciatoia creata contiene esattamente
  `SaveState.exe --backup "<nome>"` (Windows) / `Exec=` corretto (Linux).
- Script Playnite e Heroic: testo generato uguale alla 3.x.
- Avvio con il sistema: acceso/spento, comando con `--minimized`.
- Updater: confronto versioni (tabella dalla 3.x, compresi tag tipo `2.4B`),
  firma valida/non valida/assente, asset sbagliato, download interrotto.

### ss-i18n
- Porting di `tools/i18n_check.py`: ogni testo `tr()` del codice Rust e del
  frontend esiste in tutti i `lang/*.json`, segnaposto `{0}` coerenti.

### GUI
- Test dei componenti React con `vitest` e Testing Library, con backend finto
  (i comandi `invoke` restituiscono dati di prova).
- Flussi end-to-end via WebDriver (`tauri-driver`) su Windows e Linux: primo
  avvio, crea profilo, drop finto, backup, ripristino, impostazioni, cloud con
  provider finto.
- Testi tagliati: screenshot di ogni schermata in ogni lingua, segnalazione
  dei testi che escono dal loro spazio (sostituisce l'audit manuale fatto per
  le traduzioni della 3.x). Regola: si accorcia il testo, non si allarga il
  pulsante.
- Navigazione completa con il controller finto.

### Pacchetto (CI di release)
- L'exe firmato: `--version`, `cli doctor`, backup e ripristino di un
  profilo in sandbox, `--backup` da scorciatoia.
- L'AppImage su Ubuntu 22.04 e 24.04 in container con xvfb.
- Controllo che lo zip abbia il contenuto atteso da WinGet.

## 4. Regole per i test

- Nessun test tocca le cartelle vere dell'utente: tutto passa
  dall'`AppContext` con radice temporanea. Un test di guardia fallisce se un
  percorso esce dalla radice.
- I test che richiedono rete vera o account veri (Google Drive live) sono
  marcati `#[ignore]` e si lanciano a mano.
- Ogni bug corretto nella 3.x durante la migrazione aggiunge un test che anche
  la 4.0 deve passare.
- Copertura: obiettivo 85% su `ss-archive`, `ss-engine`, `ss-handlers`,
  `ss-formats`, `ss-store`; misurata con `cargo-llvm-cov`, senza inseguire il
  numero sugli altri crate.

## 5. Prima di ogni beta (manuale)

1. Copia della configurazione reale di Matteo in una sandbox → la 4.0 la
   migra; profili, gruppi, preferiti, note e lock corrispondono.
2. Drop della cartella `Desktop\games` → risultati uguali alla 3.x (salvo
   differenze approvate).
3. Suite fake games in sandbox.
4. Backup e ripristino di un gioco per tipo: normale, gruppo, PCSX2, Ymir,
   xemu, DuckStation, RetroArch, Yuzu/Eden, Dolphin.
5. Cloud: un provider per tipo verso cartelle di prova.
6. Windows 10 sul PC di Matteo; Linux X11 e Wayland nella VM Hyper-V;
   Windows 11 e Steam Deck tramite tester della beta.
7. VirusTotal sulla build firmata.
