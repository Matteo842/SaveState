# ss-service

**Cosa fa:** è l'unica porta d'ingresso della GUI 4.0. La finestra
(`apps/savestate-gui`) chiama solo questo crate; questo crate chiama il
motore (`ss-engine`), la configurazione (`ss-store`) e gli zip
(`ss-archive`). Così la GUI non sa niente di file, percorsi o zip: chiede
"dammi le righe della Home" o "fai il backup di questi profili" e riceve
dati già pronti.

Nella 3.x la stessa cosa era sparsa tra `gui_handlers.py`, `core_logic.py`
e le finestre di dialogo.

**Stato:** passo 1 e 2 della GUI. Fatti: righe della Home (numero di
backup, ultima data, gruppi, preferiti, note), elenco dei backup di un
profilo, backup (uno, più profili, tutti), ripristino (un profilo, un
gruppo, più profili), anteprima del ripristino, blocco e cancellazione dei
backup, tema, annullamento, cartella dei backup e dei salvataggi.
Drop: cosa è stato trascinato (con `ss-sources`), ricerca dei salvataggi
(con `ss-detect`, percorsi accorciati come la 3.x e controllo "con
salvataggi") e nuovo profilo con il controllo del percorso.
Emulatori (con `ss-emulators`): elenco dei giochi di un emulatore
trascinato, con le righe di `ss_emulators::list` (una per gioco, con le
cartelle tra cui scegliere), e i profili dei giochi scelti. Per
gli emulatori che salvano accanto alle ROM (mGBA, SameBoy, Snes9x,
melonDS, ares, RetroArch): la domanda "dov'è la cartella delle ROM?"
(`DropView::RomFolder`), la lettura della cartella scelta
(`emulator_rom_folder`) e la cartella ricordata per ogni emulatore.
Modifica profilo (nome, percorso, impostazioni proprie) e impostazioni
(cartella dei backup, limiti, compressione, controllo dello spazio,
percorsi accorciati, lingua).
Fase 5, primo pezzo: icone dei giochi (automatiche e scelte, con cache),
note dei profili, dati per la finestra dei gruppi, icona del gioco sul
collegamento.
Fase 4 (per la CLI, pronti per la GUI della fase 5): cancellazione di
profili e gruppi, gruppi (crea, rinomina, membri, impostazioni), ripristino
di uno zip senza profilo, importazione della configurazione dallo specchio
`.savestate`, modalità portable, giochi Steam con lo stato Steam Cloud,
mondi di Minecraft, cartella di Steam (`steam_folder`, usata anche dalla
GUI).
Fase 5, quarto pezzo: account Steam (`steam_accounts`) e ricerca dei
salvataggi con l'account scelto, stato Steam Cloud un gioco alla volta con
annullamento, più giochi insieme (`analyze_games`, `create_profiles`:
file, librerie di Playnite e Heroic, Steam), computer finto della sandbox.
Fase 5, quinto pezzo: domande all'avvio e primo avvio, modalità portatile
dalla finestra, aggiornamenti in due passi, righe del log.

**Dipende da:** `ss-model`, `ss-store`, `ss-engine`, `ss-archive`,
`ss-sources`, `ss-detect`, `ss-emulators`, `ss-platform`, `ss-updater`,
`ss-log`, più `tracing` (le macro del log),
`jiff` (date locali), `serde`, `serde_json`, `thiserror`. `ureq` e
`rustls` (con *ring*) per lo store Steam: la stessa pila HTTPS di
`ss-cloud` e `ss-updater`, quindi nessun crate nuovo nell'albero. `sha2`
(già nel workspace) dà il nome ai file delle icone. Nei test:
`tempfile`. `flate2` legge la lista delle cartelle dei salvataggi, che
arriva compressa.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §7,
`docs/rust-rewrite/08-ui-ux.md`.

## Sicurezza durante lo sviluppo (sandbox)

Le prove si fanno solo su una **copia** della configurazione: una cartella
"sandbox" con dentro il file `SAVESTATE-SANDBOX.txt`. Senza una sandbox il
servizio lavora sulla configurazione dell'utente; che un programma di
sviluppo non ci arrivi lo garantisce la finestra (`src/place.rs` della GUI).

Con una sandbox, ogni posto dove il servizio scrive deve stare dentro
quella cartella: la configurazione, la cartella dei backup, i salvataggi
che un ripristino sostituisce (anche le memory card PCSX2), i backup che si
cancellano o si bloccano. Se un percorso è fuori, il servizio rifiuta
**prima** di scrivere anche un solo byte. Quindi una sandbox fatta male (un
percorso che punta ancora al gioco vero) non può fare danni.

La sandbox si crea con `make-sandbox` (vedi il README della GUI).

Anche le **ricerche** possono restare nella sandbox: se contiene una
cartella `pc/`, Steam, Minecraft, launcher, emulatori e salvataggi si
cercano solo lì, il registro non si legge e lo store Steam vero non viene
mai chiesto (`src/computer.rs`). Senza `pc/` si legge il computer vero, solo
in lettura.

## File

| File | Contenuto |
|---|---|
| `src/lib.rs` | cosa offre il crate, in breve |
| `src/service.rs` | `AppService`: i comandi che la GUI chiama, un lavoro alla volta |
| `src/views.rs` | i dati che la GUI riceve (righe, backup, resoconti), in JSON |
| `src/events.rs` | gli eventi mentre un backup o un ripristino lavora (inizio, avanzamento, fine) |
| `src/drop.rs` | il drop: cosa è stato trascinato; nuovo profilo (anche dal pulsante "Nuovo profilo", con il controllo del nome) |
| `src/emulators.rs` | emulatore trascinato: le righe di `ss_emulators::list` per la pagina, con il posto di ogni cartella (`PlaceView`); profili dei giochi scelti (3.x `_add_emulator_profiles`); cartella delle ROM scelta e ricordata (`emulator_rom_folder`) o dimenticata (`forget_rom_folder`); un gioco che ha già un profilo si riconosce dai percorsi, e i salvataggi nuovi (la seconda memory card) entrano in quel profilo (`joined`) |
| `src/edit.rs` | modifica profilo (anche il backup automatico) e impostazioni: i valori da mostrare e il salvataggio |
| `src/missing_saves.rs` | cosa è già stato detto delle cartelle sparite (`auto_backup_state.json`, vedi sotto) |
| `src/controller.rs` | le impostazioni del controller: supporto, azione di ogni pulsante, scorciatoie (stesse chiavi della 3.x) |
| `src/game_process.rs` | il programma del gioco e i programmi in esecuzione da proporre per "alla chiusura del gioco" (3.x `process_watch_utils.py`) |
| `src/detect.rs` | ricerca dei salvataggi (`ss-detect`), anche di un gioco Steam con il suo account; percorsi accorciati (3.x `shorten_save_path`) |
| `src/batch.rs` | più giochi insieme: analisi di quattro per volta, che si dividono le cartelle già lette (`ss_detect::Reads`), e salvataggio di tutti i profili in una scrittura (3.x `multi_profile_dialog.py`, `drop_event_logic.py`) |
| `src/computer.rs` | dove si cercano Steam, Minecraft, launcher ed emulatori: il computer vero o `pc/` della sandbox |
| `src/safety.rs` | prima di ogni modifica alla configurazione: la copia dei file 3.x; se la 3.x è aperta |
| `src/guard.rs` | `Sandbox`: rifiuta ogni scrittura fuori dalla cartella sandbox |
| `src/library.rs` | preferiti, note e blocchi nei file della 3.x (temporaneo, vedi sotto) |
| `src/error.rs` | gli errori: un codice fisso più i dettagli in inglese |
| `src/profiles.rs` | cancellazione di profili e gruppi; gruppi: crea, rinomina, membri, impostazioni (3.x `handle_delete_profile`, `create_group_profile`, `update_group_profile`) |
| `src/icons.rs` | da dove viene l'icona di un profilo, icona scelta dall'utente (`custom_icons`), cache (`icon_cache`), icone dei collegamenti (`shortcut_icons`) |
| `src/themes.rs` | la cartella dei temi dell'utente: elenco, lettura con i limiti, scrittura, cancellazione |
| `src/config_files.rs` | importazione della configurazione dallo specchio `.savestate` e modalità portable sì/no (3.x `handle_import_config_from_backup`, `save_settings`) |
| `src/startup.rs` | le domande prima della Home: primo avvio, modalità portatile senza file, file rotti, cartella dei backup che manca (3.x `main.py`, `backup_dir_validator.py`) |
| `src/update.rs` | aggiornamenti: controllo, scaricamento, installazione, versione saltata |
| `src/log.rs` | cosa si scrive nel log: configurazione all'avvio, inizio ed esito dei lavori, cloud, backup automatici, errori mostrati all'utente |
| `src/log_games.rs` | lo stesso per drop e ricerche: che cosa è stato trascinato, come è stato riconosciuto, dove si cerca, risultati e tempi |
| `src/installed.rs` | "Find Games" (4.1): i giochi senza profilo, dai launcher e dalla lista delle cartelle dei salvataggi |
| `src/save_list.rs` | la lista delle cartelle dei salvataggi: scaricata da GitHub (Ludusavi) solo quando lo chiede l'utente, tenuta in `save_folder_list.json` con solo quello che serve (4.1) |
| `src/steam.rs` | cartella di Steam, giochi installati, account, profilo che un gioco ha già, stato Steam Cloud con la cache `steam_cloud_cache.json`, mondi di Minecraft |
| `tests/real_configuration.rs` | senza sandbox, su un computer finto con i file della 3.x: copia al primo avvio, copia che non riesce, ritorno alla 3.x byte per byte, 3.x aperta, modalità portatile |
| `tests/service.rs` | il servizio su una cartella temporanea: righe, backup, ripristino, blocchi, cancellazione, sandbox |
| `tests/games.rs` | Steam (account, stato cloud), Minecraft, più giochi insieme, computer finto della sandbox, pagine di RetroArch e ares |
| `tests/themes.rs` | i temi dell'utente: nomi, collegamenti, file grandi, quanti, sandbox, modalità portatile |
| `tests/startup.rs` | le domande all'avvio e la modalità portatile, con dischi finti |
| `tests/update.rs` | aggiornamenti contro un GitHub finto |
| `tests/controller.rs` | impostazioni del controller, valori sconosciuti tenuti, profilo rinominato |
| `tests/icons.rs` | icone, note, finestra dei gruppi e collegamento su una sandbox |
| `tests/profiles.rs` | cancellazione, gruppi, zip senza profilo, importazione, portable, Steam Cloud (con uno store finto locale), Minecraft |

## Cartelle sparite (`auto_backup_state.json`)

File nuovo della 4.0 nella cartella della configurazione; la 3.x non lo
guarda. Contiene, per ogni profilo con una cartella dei salvataggi sparita,
il percorso, da quando manca e se è già stato detto. Serve solo a non
ripetere la notifica dopo un riavvio: si può cancellare. Sparisce da solo
quando non manca più niente; se è rovinato vale come vuoto. Lo usano sia la
finestra sia `savestate-cli auto-backup run`.

## xemu prima del ripristino

`restore_disk` dice alla finestra Ripristina quale disco usa un profilo xemu
e il suo stato (`ready`, `missing`, `xemuRunning`, `unusable`); per gli altri
profili non dice niente. xemu aperto si riconosce dall'elenco dei processi
(`xemu`, `xemu.exe`, `xemuw.exe`); nei test l'elenco è finto
(`with_process_list`).

## Messaggi e traduzioni

Il servizio non scrive testi per l'utente. Un errore arriva alla GUI come
codice fisso (`notEnoughSpace`, `lockedBackup`, `outsideSandbox`, ...) più i
percorsi (`details`) e le grandezze in byte (`sizes`); la GUI sceglie la frase
tradotta dal codice. Il messaggio inglese del motore (`message`) è solo per
il registro. Un codice nuovo vuole il suo testo nella GUI
(`common/errors.ts`): un test della pagina controlla che ci siano tutti.

## Cose temporanee

- **Preferiti, note e blocchi** stanno ancora nei file della 3.x
  (`favorites_status.json`, `profile_notes.json`, `backup_notes.json`,
  `locked_backups.json`), letti e scritti da `src/library.rs`. Il piano li
  sposta in un solo `library.json` gestito da `ss-store`; quando esiste,
  `library.rs` sparisce.
- **Ricerca dei salvataggi**: un errore della ricerca euristica ora si
  vede ("Path Search Error"); la 3.x lo nascondeva e scriveva solo
  "Internal error during result handling." in basso. I messaggi di
  avanzamento della ricerca non arrivano ancora alla barra di stato.
- **Sovrascrivere un profilo** (drop di un gioco con un nome già usato,
  risposta "Sì"): il profilo tiene id, cartella dei backup e impostazioni
  proprie, e cambia solo cartella dei salvataggi e gioco. Se il profilo
  salva già quella cartella, restano tutte le sue cartelle. La 3.x
  sostituiva tutto e perdeva le impostazioni proprie e l'auto-backup
  (test `differs_from_3x_overwrite_keeps_profile_settings`).
- **Cartella dei backup di un profilo nuovo**: mai quella di un altro
  profilo (anche con maiuscole diverse); se è occupata diventa "Nome (2)".
  Un profilo rinominato tiene la sua cartella: nella 3.x un profilo nuovo
  col vecchio nome finiva nella stessa, e la pulizia di uno cancellava i
  backup dell'altro (test
  `differs_from_3x_two_profiles_never_share_a_backup_folder`).
- **Rinominare un profilo** tiene stella, nota e backup bloccato (i tre
  file usano il nome del profilo). La 3.x spostava solo la stella
  (test `differs_from_3x_rename_keeps_note_and_lock`).
- **Modifica profilo con un percorso che non esiste più**: se il
  percorso non è stato cambiato si può salvare lo stesso (per esempio le
  impostazioni di un gioco disinstallato). La 3.x rifiutava ogni
  salvataggio (test `differs_from_3x_unchanged_missing_path_can_be_saved`).
- **"Dentro la cartella dei backup"** confronta cartelle intere: la 3.x
  confrontava l'inizio del testo, quindi `D:\Backups2` era "dentro"
  `D:\Backups` (test `differs_from_3x_inside_backup_compares_folder_names`).
- **Dimensione massima fuori elenco** (per esempio 200 MB, il valore
  iniziale): la GUI la mostra com'è. La 3.x mostrava 500 MB e al
  salvataggio scriveva 500.
- **Emulatori**: il nome del profilo è `<chiave> - <gioco>` (`yuzu -
  Super Mario Odyssey™ (Cartella Yuzu)`), con l'etichetta della cartella
  tradotta come la mostrava la 3.x; i campi `emulator`, `id`, `title_id`,
  `label` ed `emulator_executable` sono quelli della 3.x. Un nome già
  usato si salta (come la 3.x), tranne quando quel profilo ha i salvataggi
  di un'altra cartella dello stesso gioco: la cartella scelta non sarebbe in
  nessun backup, quindi ha un profilo suo con il nome `other_name` mandato
  dalla pagina (`Gioco (Cartella vecchia di ShadPS4)`; test
  `a_ps4_game_in_the_old_and_the_new_folder`). Tutti i 32 emulatori della 3.x sono
  portati; una chiave sconosciuta risponde `emulatorNotPorted`.
- **Cartella delle ROM ricordata** (test
  `differs_from_3x_rom_folders_are_remembered_in_custom_paths`): quando la
  cartella scelta ha dei salvataggi, si scrive in `settings.json` nel posto
  della 3.x, `custom_paths` → `<chiave>_rom_dir` (`mgba_rom_dir`,
  `melonds_rom_dir`, ...; per SameBoy proprio il `sameboy_rom_dir` che la
  3.x leggeva). Le altre voci di `custom_paths` restano. Al trascinamento
  dopo la cartella si legge di nuovo senza chiedere, insieme ai giochi
  trovati dalle impostazioni dell'emulatore. La 3.x leggeva solo
  `sameboy_rom_dir`, come ultima scelta, e non lo scriveva mai; le altre
  cartelle scelte le dimenticava. Una cartella senza salvataggi non si
  ricorda: la domanda torna, con il percorso dove non si è trovato niente.
  `forget_rom_folder` toglie solo quella voce, non tocca nessun file, scrive
  nel log quale cartella è stata dimenticata e restituisce l'elenco che si
  vedrebbe al prossimo trascinamento (test
  `a_remembered_rom_folder_is_forgotten_and_nothing_else_changes`).
- **Cancellare un profilo** (come la 3.x): i backup restano; va via solo
  la cartella dei backup vuota; un gruppo rimasto senza membri va via
  anche lui; cancellare un gruppo non cancella i membri. Differenze, ognuna
  con il suo test `differs_from_3x_`: si controlla la cartella del profilo
  (`backup_folder_name`), non `<backup>/<nome>`; stella e nota del profilo
  cancellato spariscono con lui; un membro che non esiste è un errore (la
  3.x lo saltava in silenzio).
- **Icone** (test `differs_from_3x_*`): un programma senza icona non ferma
  la ricerca; l'icona scelta si copia solo al salvataggio; la cache si
  rinnova quando il gioco cambia e sta nella cartella di configurazione,
  non tra i backup. Il collegamento di backup ha l'icona del gioco dentro un
  dischetto (senza icona del gioco, quella di SaveState). Un `profile_notes.json` rotto non viene sovrascritto.
- **Importare dallo specchio**: tutti i file si leggono prima di scriverne
  uno (un file rotto ferma tutto); le impostazioni importate tengono il
  segno "portable" del posto in cui vanno. **Portable**: sposta anche le
  note dei profili e dei backup; un file già presente con un contenuto
  diverso resta come `.bak-<data>`. I file nella cartella per utente
  restano: SaveState non li cancella e non lo propone (la 3.x lo proponeva).
  Il puntatore accanto al programma è nascosto su Windows. Se in modalità
  portatile si cambia la cartella dei backup, la configurazione la segue e
  il puntatore viene riscritto. Da una cartella che era portatile tornano
  anche note e blocchi, ma solo dove non ce ne sono già.
- **Domande all'avvio** (`src/startup.rs`, test `differs_from_3x_*` in
  `tests/startup.rs`): una cartella dei backup che manca non viene mai creata
  senza chiedere (la 3.x, con il disco staccato, ne faceva una vuota); negli
  altri dischi si cerca il percorso intero, non solo la cartella in cima; i
  file rotti si dicono (la 3.x partiva come se fossero vuoti); una
  configurazione portatile rimasta senza puntatore si può riprendere. Se
  l'utente non vuole la configurazione trovata nella cartella dei backup, ne
  resta una copia `.bak-<data>`: i salvataggi dopo la sostituiscono. Un file che non si riesce a leggere, o scritto da una versione più nuova, non
  viene mai sovrascritto.
- **Aggiornamenti** (`src/update.rs`): in una sandbox si controlla solo il
  GitHub finto scritto in `update-test.json`, e solo in un programma
  compilato con `local-test-server`; altrimenti `notWithSandbox`.
- **Errori nel log**: ogni errore che arriva all'utente passa da
  `ServiceError::view`, che lo scrive anche nel log. Gli sbagli di chi usa il
  programma (nome vuoto, percorso che non esiste) sono righe `INFO`, gli
  altri `ERROR`.
- **Azioni nel log**: ogni comando che fa partire qualcosa lascia le sue
  righe (regole nel README di `ss-log`). `tests/log.rs` ripete una sessione
  intera e controlla le righe e che nessun segreto passi: un comando nuovo si
  aggiunge lì.
- **Controller** (`src/controller.rs`, test `differs_from_3x_*` in
  `tests/controller.rs`): un pulsante senza azione resta senza azione (la
  3.x gli ridava quella di partenza); rinominare un profilo aggiorna le
  scorciatoie che lo usano (nella 3.x smettevano di funzionare). I valori
  che non si conoscono restano nel file.
- **Backup automatico nell'editor**: "alla chiusura del gioco" senza un
  programma viene rifiutato (`noGameProcess`; la 3.x lo salvava e non
  partiva mai). I programmi di sistema si nascondono per nome intero (la
  3.x anche per un pezzo del nome). L'invio online è possibile se le
  impostazioni del cloud sono complete, senza provare a collegarsi.
- **Rilettura dei file cambiati**: avviene con il lucchetto dell'archivio
  preso, così la finestra e i backup automatici non si cancellano le
  modifiche a vicenda.
- **Prova del cloud**: un server che non risponde ferma la prova dopo 15
  secondi, non dopo un minuto; Git non ha questo limite (test
  `differs_from_3x_a_test_does_not_wait_a_minute_for_a_silent_server`).
- **Steam Cloud**: una domanda fallita resta "sconosciuta" e si richiede la
  volta dopo (la 3.x la scriveva come `null` per sempre); una risposta
  HTTP 429 ferma le domande.
- **Più giochi insieme** (test `differs_from_3x_*` in `src/batch.rs` e
  `tests/games.rs`): un gioco senza cartella trovata non diventa mai un
  profilo (la 3.x poteva salvare il testo "(No path found)"); un profilo di
  un gioco Steam cambia solo se chi chiama lo dice (`replaces`) e tiene id,
  backup e impostazioni; un nome fatto solo di parole che la pulizia toglie
  ("Launcher") resta com'è. File e librerie: un nome già usato prende " (2)",
  come la 3.x. La cartella di un gioco di una libreria non viene salvata
  come `game_executable`.
- **Minecraft (Prism)**: si legge il nome dell'istanza e la cartella delle
  istanze dalle impostazioni di Prism (la 3.x usava il nome della
  cartella e la cartella fissa `instances`).

## Comandi

Dalla cartella principale:

```powershell
cargo test -p ss-service
cargo clippy -p ss-service --all-targets -- -D warnings
```
