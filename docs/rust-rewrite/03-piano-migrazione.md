# 03 — Piano di migrazione

## 1. Strategia

**Nucleo prima, interfaccia per ultima, Python come riferimento fino alla fine.**

- La 3.x resta in produzione. Nessun utente passa alla 4.0 finché la 4.0 non
  fa tutto quello che serve.
- **I bug elencati in `01-analisi-codice-attuale.md` §5 non si correggono
  nella 3.x** (decisione di Matteo, 2026-12-12): la 4.0 li evita per
  costruzione. Ognuno ha un test in `06-strategia-test.md` ed è una differenza
  voluta rispetto al Python, scritta nel test.
- Ogni pezzo Rust nasce con il suo comando in `savestate-cli` e con un test
  differenziale contro il Python (vedi `06-strategia-test.md`): stessi input,
  si confrontano le uscite in JSON.
- **Si riscrive meglio, non uguale** (decisione di Matteo, 2026-12-13). Il
  confronto con il Python serve a misurare, non è l'obiettivo:
  - i formati esterni (VDF/ACF di Steam, `.lnk`, `.url`, `.desktop`, BSON di
    Playnite, JSON di Heroic) si leggono come li scrivono davvero Steam,
    Windows e i launcher, senza copiare le stranezze delle librerie Python;
  - ogni differenza trovata dal confronto si guarda: se la 3.x sbaglia o fa
    male, la 4.0 fa meglio e il test `differs_from_3x_*` dice perché; se la
    3.x fa bene, la 4.0 fa uguale;
  - restano uguali le scelte volute di Matteo (cosa vede l'utente, l'ordine,
    le regole aggiunte per giochi, launcher o emulatori precisi) e i formati
    dei dati che devono restare compatibili (zip, manifest, memory card,
    qcow2, JSON di configurazione);
  - se non è chiaro se una cosa è una scelta voluta o un caso, si chiede a
    Matteo citando il codice 3.x;
  - i risultati non peggiorano mai: stessi giochi trovati e salvataggi uguali
    o migliori su fixture, fake games e `Desktop\games`.
- **Unica eccezione: il rilevamento dei salvataggi si porta 1 a 1** (Matteo,
  2026-12-13): `save_path_finder.py`, `save_path_finder_linux.py` e la
  scansione INI di `DetectionWorkerThread`. Ogni regola, lista, soglia,
  punteggio e ordine resta identico, senza nessuna sbavatura: è il frutto di
  anni di regolazioni e anche una modifica minuscola rompe molti giochi. Il
  confronto con la 3.x qui è a tolleranza zero (stessi percorsi, stessi
  punteggi, stesso ordine) e una differenza è sempre un errore del port, mai
  un miglioramento.
  - **Niente cache** nel rilevamento: è la "miglioria" proposta più spesso ed
    è quella che rompe di più.
  - Il finder Linux è debole, ma provarlo a mano costa a Matteo giorni (VM,
    ultima release, ogni gioco finto). Per ora si porta 1 a 1; si migliorerà
    solo dopo la 4.0 e solo con il controllo automatico in CI su Ubuntu (suite
    fake games, 3.x contro 4.0), così Matteo non deve rifare le prove nella VM.
- Lavoro su `main`, un pezzo alla volta, ogni pezzo rivisto da Matteo prima del
  commit. Ogni modifica Rust arriva con: cosa fa in italiano, risultato dei
  test, eventuali differenze dal Python.

### Perché non una riscrittura "tutto insieme"
La 3.x ha due anni e mezzo di casi limite (portable, Proton, Eden e fork,
nomi di giochi strani). Una riscrittura completa senza confronto continuo
perderebbe metà di quei casi senza accorgersene. Il confronto con il Python è
il modo per non perderli.

### Perché non PyO3 (Rust dentro l'app Python)
Si potrebbe sostituire un modulo alla volta dentro la 3.x tramite un modulo
Python scritto in Rust. Non conviene: va mantenuto un ponte in più, complica la
build Nuitka, e alla fine l'interfaccia va comunque riscritta. Il confronto via
CLI dà la stessa sicurezza senza toccare la 3.x.

## 2. Fasi

Le durate sono stime con lavoro part-time (Matteo è impegnato anche su altri
progetti) e la scrittura del codice fatta da Claude. Contano l'ordine e i
criteri di uscita, non le date.

### Fase 0 — Fondamenta e prototipo GUI (1–2 settimane)
- Workspace Cargo in `rust/`, `rustfmt`, `clippy` con regole severe,
  `cargo-deny` (licenze compatibili con GPLv3, crate vulnerabili),
  `.gitignore` per `rust/target/`.
- CI: job `rust-check` (build + test + clippy su Windows e Ubuntu 22.04) che
  gira su ogni push, separato dal workflow di release della 3.x.
- Prototipo GUI Tauri 2 + React (buttato via dopo): una finestra che riceve un
  drop e stampa cosa è arrivato. Dove si prova: Windows 10 sul PC di Matteo;
  Linux in una macchina virtuale Hyper-V (Ubuntu 22.04 e 24.04, sessioni X11 e
  Wayland) e in CI; Windows 11 e Steam Deck tramite tester nella beta
  (fase 6). Casi da provare:
  - `.lnk` di un gioco, `.lnk` a una cartella, `.url` di Steam, `.url` di Epic;
  - gioco trascinato direttamente dalla libreria Steam;
  - cartella con dentro eseguibili; 20 file insieme;
  - `.desktop` e AppImage su Linux; collegamento Heroic.
  Più: icona nel tray, notifica, secondo avvio che porta in primo piano,
  controller, AppImage che parte su una distro pulita.
- Misure di partenza (vedi `07-tauri-e-velocita.md` §4): avvio e peso della
  3.4 e del prototipo, salvati nel registro in fondo.
- Stesso prototipo minimo in Slint se Tauri non passa uno dei casi.
- Prova di firma: una build di prova del prototipo passa da SignPath (vedi
  `05-build-firma-rilascio.md`). Chiedere a SignPath Foundation se serve
  aggiornare la configurazione del progetto.
- **Uscita**: GUI scelta con una tabella dei casi provati; firma provata.

### Fase 1 — Modello, configurazione, formato backup (3–4 settimane)
- `ss-model`: tipi, lettura di tutti i formati 3.x, migrazione a `EmulatorSave`,
  conservazione dei campi sconosciuti.
- `ss-store`: `ConfigLocation::resolve`, portable, specchio, scrittura atomica,
  copia di sicurezza `backup-v3/`.
- `ss-archive`: zip compatibili, manifest schema 2, verifica, elenco,
  rotazione con lock, preflight e staging del ripristino portati dalla 3.x.
- `ss-engine` + `SaveHandler` Generic: backup e ripristino di profili normali e
  gruppi, impostazioni effettive, controlli unificati.
- `savestate-cli`: `backup`, `restore`, `list`, `export-json`, `doctor`.
- **Uscita**: la CLI Rust fa backup e ripristino di tutti i profili normali di
  una copia della configurazione reale di Matteo, in sandbox; gli zip Rust si
  ripristinano con la 3.x e viceversa; tutti i test della fase verdi.

### In parallelo alla fase 1 — Revisione UI/UX
- Sessione separata, prototipi cliccabili nel browser (React con dati finti),
  nessun motore necessario. Cosa rivedere: `07-tauri-e-velocita.md` §5.
- **Uscita**: documento `08-ui-ux.md` con le schermate decise, pronto per la
  fase 5.

### Fase 2 — Gestori speciali e parser binari (3–5 settimane)
- `ss-formats`: ps2mc **scritto da zero in Rust** (decisione di Matteo):
  mymc+ e il codice di PCSX2 servono solo come riferimento del formato
  (superblock, FAT a due livelli, ECC, voci di cartella) e come oracolo nei
  test; saturn bup,
  qcow2 + fatx + xbsv (port di `xemu_lab`), param.sfo, nacp, imkvdb, banner,
  VMU, LiteDB/BSON.
- `ss-handlers`: Pcsx2Memcard, YmirBup, XemuTitle, DuckStationCard.
- Fuzzing dei parser.
- **Uscita**: per ogni gestore, backup Rust → ripristino Python e viceversa
  danno file identici byte per byte (memory card, bup-int.bin, qcow2).

### Fase 3 — Sorgenti, emulatori, rilevamento (5–8 settimane, la più lunga)
- `ss-sources`: `.lnk`, `.url`, `.desktop`, AppImage, cartelle, `steam://`,
  Steam (librerie, giochi, userdata, Steam Cloud), Heroic, Playnite, Minecraft.
- `ss-emulators`: una sessione per emulatore. Restano le scelte volute
  (ordine di riconoscimento, parole chiave); il codice si riprogetta dove la
  3.x è debole (melonDS da zero).
- `ss-detect`: `save_path_finder.py`, `save_path_finder_linux.py` e la
  scansione INI portati **1 a 1**, identici in tutto, senza cache (vedi §1).
  I due motori restano due, come nella 3.x.
- Confronto con la 3.x: per ogni scorciatoia della cartella `Desktop\games`,
  per ogni gioco della suite "fake games" e per ogni fixture emulatore.
  Per il rilevamento stessa lista di percorsi, stessi punteggi, stesso ordine;
  il finder Linux si confronta in CI su Ubuntu. Per gli emulatori il
  salvataggio giusto deve esserci e non stare più in basso; ogni differenza si
  guarda e si approva. Opzione manifest Ludusavi.
- **Uscita**: parità al 100% del rilevamento (Windows e Linux); nessun gioco
  che la 3.x trova e la 4.0 no; ogni altra differenza spiegata e approvata.

### Fase 4 — Automatismi, cloud, integrazione OS (4–6 settimane)
- `ss-scheduler`: auto-backup nei tre modi, controllo quiete, osservatore file,
  sync periodico e all'avvio.
- `ss-cloud`: i cinque provider con la stessa struttura remota della 3.x,
  pianificatore di sync puro, segreti nel portachiavi, OAuth Google loopback.
- `ss-platform`: scorciatoie `--backup`, script Playnite/Heroic, avvio con il
  sistema, processi, apri cartella, notifiche, istanza singola, icone.
- `ss-updater`: release GitHub, firma minisign.
- **Uscita**: la CLI fa tutto quello che fa la 3.x senza GUI; test dei provider
  contro server locali verdi in CI.

### Fase 5 — Interfaccia (6–8 settimane)
- `ss-service` completo (comandi + eventi).
- Schermate: lista profili (ricerca, preferiti, icone, gruppi, menu), editor
  profilo (override, auto-backup, icona), drop e scelta percorsi, multi-profilo,
  ripristino, gestione backup (note, lock), Steam, emulatori con passi extra,
  impostazioni, cloud, controller, log, aggiornamenti, primo avvio.
- Traduzioni: stessi `lang/*.json`; i testi nuovi seguono il flusso attuale.
- Controllo automatico dei testi tagliati (screenshot per lingua).
- **Uscita**: Matteo usa la 4.0 come app principale per due settimane.

### Fase 6 — Beta, passaggio, rilascio (2–4 settimane)
- Beta pubblica affiancata alla 3.x (asset separati nella release, stessa
  pagina GitHub), con migrazione automatica e copia `backup-v3/`.
- Updater 3.x: l'ultima 3.x avvisa della 4.0 ma **non** la installa da sola
  la prima volta (cambia formato della configurazione).
- Rilascio 4.0 su GitHub, WinGet, AppImage. Flatpak dopo il rilascio
  (issue #70).
- Il Python va in `legacy/` o viene tolto; `rust/` diventa la radice.

Totale indicativo: 6–9 mesi part-time.

## 3. Come iniziare (primi passi concreti)

Quando Matteo dà il via, nella prima sessione:

1. Creare `rust/` con il workspace e i crate vuoti `ss-model`, `ss-store`,
   `ss-archive`, `ss-engine`, `savestate-cli`.
2. Aggiungere `rust/target/` a `.gitignore` e il job `rust-check` alla CI.
3. Raccogliere le fixture di configurazione: copie anonimizzate dei JSON 3.x
   (formato vecchio `nome → percorso`, `path` e `paths`, gruppi, override,
   auto-backup, emulatori, portable) in `rust/tests/fixtures/config-v3/`.
4. Scrivere `ss-model` con i test di lettura e round-trip di quelle fixture.
5. Scrivere lo script `xtask parity-export`: lancia il Python e salva in JSON
   ciò che Rust deve riprodurre (profili caricati, impostazioni effettive,
   elenchi backup). È la base di tutti i test differenziali.

Prima di ogni sessione successiva: leggere questo piano e il registro
avanzamento in fondo a questo file, aggiornarlo alla fine.

## 4. Tagli e rinvii (decisi il 2026-12-12)

| Funzione | Decisione | Motivo |
|---|---|---|
| Effetto drag globale con pynput | non portato | opzionale, disattivo di default, richiede hook globale del mouse (sospetto per gli antivirus) |
| Pila di notifiche personalizzate | **portata** | Matteo la tiene; nuova implementazione in `02-architettura-rust.md` §7.4 |
| `tools/game_saver_cli.py` | non portato | sostituito da `savestate-cli` |
| File `.spec` PyInstaller, `SaveStateTools.pyw` | non portati | la build è Nuitka oggi e Cargo domani |
| Supporto macOS | fuori dalla 4.0 | oggi solo percorsi abbozzati; Rust lo renderebbe possibile in futuro |
| Flatpak | dopo la 4.0 | dentro Flatpak non si vedono i processi dei giochi; l'auto-backup alla chiusura va ripensato |
| Installer Velopack | no | resta lo zip portatile: SignPath e WinGet invariati |

## 5. Passaggio dei dati dalla 3.x

- Alla prima apertura la 4.0 trova i file 3.x, li copia in `backup-v3/`, li
  converte, sposta le password FTP/WebDAV nel portachiavi e le toglie dal JSON
  (anche dallo specchio).
- Token Google Drive: Rust non può leggere il pickle. Deciso: alla prima
  apertura la 4.0 chiede un nuovo accesso Google, una volta sola. Nessuna
  modifica alla 3.x.
- Scorciatoie `--backup "nome"`: stesso nome eseguibile e stessi argomenti, la
  4.0 le accetta così come sono (anche i nomi "sanificati" come oggi).
- Script Playnite/Heroic già installati: stessi argomenti, continuano a
  funzionare se l'eseguibile resta nello stesso posto.
- Ritorno alla 3.x: copiare indietro `backup-v3/`. Gli zip creati dalla 4.0
  restano leggibili dalla 3.x.

## 6. Rischi principali

| Rischio | Effetto | Come ridurlo |
|---|---|---|
| Regressioni nel rilevamento | giochi che non trovano più i salvataggi | parità con Python su `Desktop\games` e fake games prima di ogni cambiamento |
| Drop `steam://` non supportato dal framework | funzione principale rotta | prototipo fase 0 su tutte le piattaforme prima di scegliere |
| WebKitGTK su Linux | finestra bianca o lenta su alcune GPU | prova su più distro, Flatpak, variabile `WEBKIT_DISABLE_DMABUF_RENDERER` nell'AppImage, piano B Slint |
| Matteo non legge Rust | modifiche non verificabili da lui | pezzi piccoli, spiegazione in italiano, test differenziali come prova, README per crate |
| SignPath non accetta la nuova build | niente firma | prova di firma in fase 0, contatto con SignPath prima del rilascio |
| ps2mc o port di xemu_lab sbagliati | memory card o HDD rovinati | confronto byte per byte con Python, fuzzing, lavoro solo su copie |
| Due codebase da mantenere per mesi | correzioni da fare due volte | ogni fix 3.x aggiunge un caso di test che anche Rust deve passare |
| Licenze | crate incompatibili con GPLv3 | `cargo-deny` in CI |

## 7. Registro avanzamento

Aggiornare a fine sessione: data, cosa è stato fatto, cosa resta, decisioni.

| Data | Fase | Fatto | Note |
|---|---|---|---|
| 2026-12-12 | — | Analisi del codice 3.4 e stesura di questi documenti | Nessun codice Rust ancora |
| 2026-12-12 | — | Decisioni di Matteo: Tauri 2 + React, zip portatile, commenti in inglese + README italiani, bug 3.x corretti solo nella 4.0, ps2mc scritto da zero, revisione UI/UX in parallelo alla fase 1, tagli in §4, nuovo accesso Google, Flatpak dopo la 4.0 | Prove manuali solo su Windows 10; Linux in VM |
| 2026-12-12 | 0 | Workspace `rust/` (crate vuoti `ss-model`, `ss-store`, `ss-archive`, `ss-engine`, `savestate-cli` con `--version`/`--help` e 3 test), `rustfmt`, `clippy` pedantic con `-D warnings`, `cargo-deny` (licenze compatibili con GPLv3), job CI `rust-check.yml` (Windows + Ubuntu 22.04, separato dal workflow 3.x). Prototipo `rust/spikes/dnd-tauri` (Tauri 2.13 + React 19): tutti i casi di drop su Windows 10 passati, tray, istanza singola, notifica personalizzata. Misure di avvio e peso contro la 3.4. Risultati in §7.1 | Codice non ancora committato (revisione di Matteo). Restano della fase 0: prove Linux in VM (X11/Wayland, `.desktop`, AppImage, Heroic), controller, firma di prova SignPath, avvio a freddo |
| 2026-12-12 | 1 | Fixture sintetiche `rust/tests/fixtures/config-v3/` (14 file: formato piatto, v1, gruppi validi e rotti, override, auto-backup, emulatori, voci non valide, campi sconosciuti, impostazioni, puntatore portable). `ss-model`: tipi `Profile`/`SaveSource`/`EmulatorSave`/`Group`/`Settings`, lettura di tutti i formati 3.x, scrittura v2 (`profile_id`, membri per id), campi sconosciuti conservati, voci illeggibili conservate, impostazioni effettive; 42 test | Codice non committato (revisione di Matteo). Scoperte: nella 3.4 la regola DuckStation sul nome non scatta mai (tutti passano una lista) e i profili Ymir creati dal drop puntano alla cartella, quindi il backup selettivo Ymir non scatta (da verificare in fase 2). Prossimo pezzo: `xtask parity-export` |
| 2026-12-12 | 1 | `xtask parity-export` (`cargo xtask parity-export`): lancia il Python 3.4 in una sandbox per caso (`rust/target/parity-sandbox/`, cartelle utente deviate, controlli dentro lo script prima di toccare qualcosa) e salva in `rust/tests/parity/` impostazioni, profili caricati, cartelle di backup, visibilità, membri dei gruppi, impostazioni effettive e 323 casi di `sanitize_foldername`. Test differenziali `ss-model/tests/parity_3x.rs` verdi; le differenze volute sono elencate nel test (`KNOWN_DIFFERENCES`) | Codice non committato. Uscita rigenerata due volte: identica. Prossimo pezzo: `ss-store` |
| 2026-12-12 | 1 | `ss-store`: `ConfigLocation::resolve` (tabella di 19 casi: `--config-dir`, puntatore stringa/oggetto/rotto, `APPIMAGE`, AppData con portable acceso/spento/rotto, cartella `.savestate` della 3.x solo in lettura), `ConfigStore` con lock tra processi (`config.lock`), rilettura sotto lock, copia dei file 3.x in `backup-v3/<data_ora>/` prima di sostituire un file 3.x, scrittura atomica con nuovi tentativi, specchio `.savestate` dagli stessi byte (mai sopra uno specchio esistente se il principale era assente o rotto all'avvio, mai `cloud_settings.json`), copie `.corrupt-`, file troppo nuovi o illeggibili mai sovrascritti; 39 test | Codice non committato. Differenze volute dalla 3.x elencate nel README del crate (puntatore prima di AppData, BOM accettato, portable senza `settings.json` non è primo avvio). Rinviati alla GUI: `library.json` e cambio di modalità AppData ↔ portable. Prossimo pezzo: `ss-archive` |
| 2026-12-12 | 1 | `ss-archive`, prima metà: nomi `Backup_<cartella>_<data_ora>.zip`, struttura dello zip come la 3.x, manifest schema 2 (`app`, `handler`, `sources`, `files` con SHA-256, `files_skipped`; lettura tollerante anche dello schema 1), scrittura `.zip.tmp` → verifica di ogni file (dimensione, SHA-256, CRC) → rinomina, file illeggibili che fermano il backup (o saltati se l'utente lo sceglie), annullamento, elenco e rotazione (ordine dal nome, backup bloccato e backup appena scritto mai cancellati), pulizia dei `.tmp` lasciati da un crash; 36 test. `xtask parity-export` esteso con 5 casi d'archivio inventati (`rust/tests/fixtures/archive/cases.json`): la 3.4 vera ripristina gli zip Rust esattamente come i propri | Codice non committato. Scoperte nella 3.4: una cartella subito sotto la radice del disco (o un file in una cartella sotto la radice) perde la prima lettera nello zip e il backup non si ripristina; un profilo con una cartella più un file non si ripristina mai. Limite noto: con qualche centinaio di file il manifest 4.0 supera i 64 KiB che la 3.x accetta per ripristinare su un altro sistema operativo. Prossimo pezzo: ripristino in `ss-archive` |
| 2026-12-12 | 1 | `ss-archive`, ripristino: `plan_restore` controlla tutto senza scrivere (nomi pericolosi/Zip Slip, nomi doppi, destinazioni ripetute, sovrapposte, radice del disco, zip dentro la destinazione, cartella al posto di file e viceversa, ogni file con una sola destinazione) e abbina il backup al profilo per percorso, poi per nome, poi per posizione (manifest `sources` 4.0, `paths` 3.x con i nomi calcolati come la 3.x, nome per gli zip senza manifest); `restore` estrae accanto ai salvataggi in `.savestate-pending-`, controlla dimensione, CRC e SHA-256, scambia con `.savestate-previous-` e annulla tutto se uno scambio fallisce; link e junction restano. `parity-export` salva anche gli zip della 3.x (orologio e date fissati, `<SANDBOX>` nel manifest): Rust li ripristina tutti e 5; 67 test in `ss-archive` | Codice non committato. In più rispetto alla 3.x: si ripristinano i profili cartella più file e gli zip 3.x con la prima lettera tagliata; una cartella vuota nel backup lascia la sua destinazione com'è; su Windows si rifiutano nomi con `:` o `CON`. Prove manuali solo su Windows 10 (link: junction; Linux nella CI). Prossimo pezzo: `ss-engine` con il gestore Generic |
| 2026-12-12 | 1 | `ss-engine` con il gestore Generic: `AppContext` (impostazioni, profili, backup bloccati, orologio e disco sostituibili nei test), `plan_backup` uguale per tutti i punti di partenza (gruppi espansi nei membri, profili doppi contati una volta, controlli: gestore, percorsi mancanti tutti elencati, cartella dei backup per pezzi di percorso in tutte e due le direzioni, file illeggibili, dimensione massima, spazio libero = dimensione + 2 GB con `fs4`), `run_backup` (un errore non ferma gli altri, Annulla sì, rotazione solo dopo la verifica, avanzamento su tutto il piano, pulizia dei `.tmp`), ripristino di un profilo e dell'ultimo backup dei membri di un gruppo, elenco con il backup bloccato. `ss-store` legge `locked_backups.json` (rovinato = rotazione ferma, non "niente bloccato"). Confronto tra percorsi spostato in `ss-archive/src/paths.rs`; 26 test in `ss-engine`, 188 nel workspace | Codice non committato. Un percorso mancante ferma il profilo (la 3.x lo toglieva in silenzio), con opzione per continuare senza. I profili PCSX2/Ymir/xemu vengono saltati fino alla fase 2. `cargo deny`: nuovo avviso di versioni doppie di `windows-sys` (da `fs4`), non un errore. Prossimo pezzo: comandi della CLI |
| 2026-12-12 | 1 | `savestate-cli`: `list` (profili con numero e data dell'ultimo backup, gruppi con i membri; `list <profilo>` = backup dal più recente con `[locked]`), `backup <profili>` / `backup --all` con `--skip-missing` e `--skip-unreadable`, `restore` (ultimo backup o `--archive`; senza `--yes` mostra solo cosa cambierebbe; un gruppo ripristina l'ultimo backup di ogni membro), `export-json` (impostazioni e profili con gli stessi nomi dell'uscita 3.x di `parity-export`, più gestore, cartella scelta, avvisi, backup bloccati), `doctor` (versione, cartella e motivo, stato dei file, spazio libero, avanzi di un crash: `.savestate-pending-`/`-previous-` e `.zip.tmp`). Codici di uscita 0/1/2. Argomenti letti senza librerie; 16 test (12 avviano il programma vero in una sandbox con `--config-dir` e `LOCALAPPDATA`/`HOME` deviati); 201 test nel workspace | Codice non committato. Un test controlla che `list`, `export-json`, `doctor` e `restore` senza `--yes` non cambino nessun file. Manca per chiudere la fase 1: prova sulla copia in sandbox della configurazione vera di Matteo (backup e ripristino di tutti i profili normali) e controllo che la 3.x ripristini gli zip fatti dalla CLI su quei dati |
| 2026-12-12 | 1 | **Criterio di uscita della fase 1 provato** su una copia in sandbox (`rust/target/phase1-sandbox/`, mai su git) della configurazione vera di Matteo: 31 profili con salvataggi + 1 gruppo, 30 con il gestore Generic, 33 percorsi, 3006 file, 1,6 GB. Percorsi e cartella dei backup riscritti dentro la sandbox, originali solo letti (file di configurazione veri controllati identici alla fine). `backup --all`: 29 zip; saltati 1 profilo con cartella vuota (nessun file, voluto: la 3.x scriverebbe uno zip con il solo manifest) e 1 profilo xemu (fase 2). Dopo aver danneggiato le copie: `restore --yes` di Rust riporta tutti i 29 profili identici (SHA-256 di ogni file); la 3.4 ripristina i 29 zip Rust identici; Rust ripristina i 29 zip fatti dalla 3.4 sulle stesse copie identici (lo zip 3.x con il solo manifest viene rifiutato) | Le cartelle vuote dentro le cartelle ripristinate (36) spariscono, con la 3.x come con Rust: gli zip contengono solo file. In 8 profili la 3.4 usa il suo ripiego "per nome dei file" sugli zip Rust, con lo stesso risultato. Il backup con la build di debug ha impiegato 285 s per 1,6 GB (velocità della build di rilascio da misurare). Fase 1 chiusa su Windows; Linux solo in CI |
| 2026-12-12 | — | Revisione UI/UX della 3.4 (`08-ui-ux.md`): 142 screenshot in `ui-3.4/` (tema scuro e chiaro, lista vuota, primo avvio, tedesco e russo), fatti con la 3.4 vera in una sandbox con dati inventati; misure, colori, font e icone letti dal codice e misurati sulla finestra; testi tagliati in DE/RU; note per React. Decisioni di Matteo in `08-ui-ux.md` §20: Home identica, dialoghi dentro la finestra, posizione e dimensione ricordate, barra del titolo e menu seguono il tema chiaro, icone di sistema rifatte come SVG nostri, si allarga solo dove il testo si taglia, log scuro nel tema scuro, `Ctrl+F` per la ricerca, rosso dei titoli invariato | Nessun file Python o `rust/` toccato. Sandbox cancellata. Trovati nella 3.4: log bianco nel tema scuro (il codice lo voleva `#2D2D2D`), colonna AppID di Steam troppo stretta per gli ID di 7 cifre, intestazioni russe tagliate nel pannello Cloud e in Steam. Da fare nella fase 5: prototipo con questi valori, prova Steam Deck col controller, font sostitutivo su Linux |
| 2026-12-13 | 2 | `ss-ps2mc` scritto da zero dal formato della card (superblocco, FAT e FAT indiretta, voci di cartella, ECC sulle pagine da 528 byte, date in ora giapponese, titolo da `icon.sys` con Shift-JIS identico a Python): elenco, export e sostituzione di una cartella di salvataggio, card intera in memoria. `xtask parity-ps2mc` fa girare mymc+ della 3.x in una sandbox: 6 card finte e 10 ripristini in `rust/tests/fixtures/ps2mc/`, risultati in `rust/tests/parity/ps2mc/`. Gli 8 ripristini che la 3.x fa bene danno una card **identica byte per byte**; elenco, nomi ed export uguali; tutta la tabella Shift-JIS uguale. 40 test in `ss-ps2mc` (anche card rovinate: catene circolari, lunghezze enormi, cartelle in cerchio) e 3 target di fuzz in `crates/ss-ps2mc/fuzz/`. `ss-engine`: gestore `Pcsx2Memcard` (`src/pcsx2.rs`) usato da tutti i punti di partenza; zip `<save_dir>/...` come la 3.x, manifest `handler: pcsx2` + `save_dir`; ripristino con scrittura atomica della card, prima provato in memoria (spazio, nomi). `ProfileRestore.plan` diventa `RestoreJob` (`destinations()`), `run_restore` restituisce `RestoreFailure`; `ArchiveWriter::add_bytes`/`entries` in `ss-archive`; 10 test in `ss-engine/tests/pcsx2.rs` | Codice non committato. Differenze volute dalla 3.x, ognuna con il suo test: backup di una sola cartella anche da Backup All, gruppi, scorciatoie, controller e auto-backup; il ripristino di gruppo include i profili PCSX2; uno zip 3.x della card intera ripristina solo la cartella del profilo (la 3.x la iniettava come file); sottocartelle salvate e ripristinate; card piena rifiutata prima di scrivere (la 3.x troncava e diceva "riuscito"). Compilato e provato in una copia del workspace (`rust/target/ps2mc-ws/`) perché `crates/ss-sources` (altra sessione) bloccava il workspace; `Cargo.lock` vero da aggiornare quando il workspace si carica. Fuzz solo compilato (manca Rust nightly). Da fare: prova su una copia della card vera di Matteo; `ss-service` va adattato a `destinations()` e a `ProfileError::Card` |
| 2026-12-13 | 2 | `ss-xemu`: porting della `xemu_lab` 3.x solo con le parti usate da SaveState: QCOW2 v2/v3 (lettura, scrittura, nuovi cluster in fondo, refcount da 8 bit in su (sotto gli 8 bit solo lettura, come la 3.x), cluster compressi e "zero", bit dirty, punto di ripristino), FATX (partizioni Xbox, catene con difesa dai giri infiniti), elenco dei giochi, backup XBSV 7 + sidecar, ripristino same-guest o remap con controllo dello spazio, annullamento e verifica. `xtask parity-xemu` fa girare la `xemu_lab` 3.x in una sandbox: 19 dischi finti in `rust/tests/fixtures/xemu/`, risultati in `rust/tests/parity/xemu/`. Elenchi, file, 13 backup e 30 ripristini (anche quelli che falliscono) **identici byte per byte** alla 3.x. 70 test in `ss-xemu` (anche dischi e backup rovinati) e 4 target di fuzz in `crates/ss-xemu/fuzz/`. `ss-engine`: gestore `XemuTitle` (`src/xemu.rs`) per tutti i punti di partenza; zip `xemu_save.bin` + `xemu_save.json` come la 3.x, manifest `handler: xemu` con i campi 3.x; ripristino solo del gioco del profilo, gioco sbagliato rifiutato; `RestoreJob::Xemu`, `ProfileError::Xemu`, `RestoreFailure::Xemu`; 11 test in `ss-engine/tests/xemu.rs` | Codice non committato. Controllo "xemu aperto" finto finché non c'è `ss-platform`. Differenze: nel `.json` `bin_file` vale `xemu_save.bin` (la 3.x scriveva un nome temporaneo); il limite di dimensione si applica al file XBSV (la 3.x lo saltava). Difetti 3.x tenuti uguali: cluster compressi illeggibili per elenco e backup; ripristino fallito su un disco con `UDATA` che finisce prima del posto del gioco; dopo un ripristino fallito il file può crescere un po'. Compilato in una copia del workspace (`rust/target/xemu/ws/`) perché `crates/ss-sources` bloccava il workspace; `cargo xtask parity-xemu` vero provato una volta (dischi rigenerati identici). Una riga aggiunta in `ss-service/src/error.rs` per `ProfileError::Xemu`. Fuzz solo compilato (manca Rust nightly). Prova sul disco vero di Matteo (copia in sola lettura nella sandbox, originale controllato con hash prima e dopo, copia cancellata): 4 giochi, 43 voci e 26 file, 4 backup e 10 ripristini **identici byte per byte** alla 3.x; ripristinare un gioco sul suo disco lascia il file identico. 3 ripristini su dischi diversi falliscono come nella 3.x (limite `UDATA` qui sopra): da correggere nella 4.0 con un test `differs_from_3x_` se serve ripristinare su un disco nuovo |
| 2026-12-13 | 5 (anticipo) | GUI, passi 1 e 2: nuova app `rust/apps/savestate-gui` (Tauri 2.13 + React 19 + TypeScript, Vite, pnpm) e nuovo crate `rust/crates/ss-service`, l'unica porta della GUI verso motore, configurazione e zip. Home uguale alla 3.4 (finestra 720×600, barra del titolo nostra, tabella profili, Azioni, Generale, Cloud Sync, log, tema scuro e chiaro, titoli `#A10808`), misurata sugli screenshot di `ui-3.4/` entro 1–2 px; icone SVG; nomi dei file React come nella 3.x; traduzioni da `lang/*.json` con `tr()` (i18next). Funzionano: elenco profili (backup, ultima data, gruppi, preferiti, note), Backup (uno, selezionati, tutti, annulla), Ripristino (profilo, gruppo, più profili, zip di un profilo), Gestisci backup (elenco, blocco, cancellazione), Apri cartella backup, notifiche di fine backup; il resto è visibile ma disattivato con il suggerimento "Not Implemented". La colonna "Info backup" si allarga col testo più lungo come in Qt (in italiano e tedesco non copre più il nome). Sicurezza: la GUI parte solo con `--config-dir` dentro una sandbox (`SAVESTATE-SANDBOX.txt`) e `ss-service` rifiuta ogni scrittura fuori; `make-sandbox --demo` / `--from-real` (copia in sola lettura della configurazione 3.x, percorsi riscritti, ultimi 3 backup, niente `cloud_settings.json`). Test: 15 in `ss-service`, 3 in `savestate-gui`, 8 `vitest`; `pnpm check` (typecheck, oxlint, vitest) e job CI `frontend` + librerie Tauri su Ubuntu in `rust-check.yml` | Codice non committato. Provato da Matteo sulla copia della sua configurazione (`rust/target/gui-sandbox/`, 32 profili, 576 MB): Backup All (29 zip) e un ripristino, tutto dentro la sandbox. Avvio a caldo della build di rilascio: mediana 0,60 s (6 avvii; 0,51 s misurati dentro il programma), uguale al prototipo: l'obiettivo di 300 ms non è raggiunto, il costo è la creazione di WebView2. Compilato in una copia del workspace (`rust/target/gui-ws/`) perché `crates/ss-sources` bloccava il workspace; `pnpm sandbox` funzionerà quando il workspace si carica. Da fare: preferiti, note e blocchi sono ancora nei file 3.x (scritti da `ss-service`, vanno in `library.json` di `ss-store`); icone dei giochi; ripristino di uno zip senza profilo (manca nel motore); `tools/i18n_check.py` legge solo il Python, quindi per ora la 4.0 usa solo testi che la 3.x ha già |
| 2026-12-13 | 2 | `ss-xemu`, corretto un limite della 3.x nel ripristino same-guest: la voce del gioco in `UDATA` andava nello stesso punto del disco da cui veniva il backup. Su un altro disco quel punto poteva essere dopo la fine di `UDATA` (gioco invisibile, ripristino annullato: casi di confronto `empty` ed `empty-failure`, 3 ripristini sul disco vero), in `TDATA` o accanto alla voce vecchia dello stesso gioco (la 3.x diceva "fatto": sul disco vero 5345000f finiva in `TDATA` e i dati nuovi di 4d530064 restavano irraggiungibili). Ora la voce va al posto della voce del gioco se c'è, altrimenti al suo posto del backup se è libero e la cartella lo raggiunge, altrimenti al primo posto libero, e il segno di fine cartella si sposta avanti; senza `UDATA` il ripristino si ferma prima di scrivere. 4 test `differs_from_3x_*` (3 in `tests/restore.rs`, 1 in `tests/parity_3x.rs`, con ripristini successivi sul disco corretto); gli altri 28 ripristini di confronto restano identici byte per byte alla 3.x | Codice non committato. `empty-failure` (errore finto all'ultimo controllo) lascia lo stesso file della 3.x. Riprovato il 2026-12-14 su una nuova copia in sola lettura del disco vero (originale controllato con hash prima e dopo, copia cancellata): tutti e 10 i ripristini riescono, il gioco è in `UDATA` con i file uguali al disco vero e il resto del disco non cambia; i 4 che la 3.x faceva bene sono ancora identici byte per byte; elenco, file e backup ancora uguali alla 3.x. Compilato nella copia del workspace `rust/target/xemu/ws/` |
| 2026-12-14 | 3 | `ss-sources`: dal trascinamento al gioco. Lettori propri dei formati, scritti come li scrivono i programmi: `.lnk` (MS-SHLLINK, senza la shell; anche `.LNK`, solo LinkInfo, lettere non europee, `%VARIABILI%` nella cartella di lavoro, collegamenti salvati come "Questo PC > Desktop"), stub Anker, `.url` (regole INI di Windows: link Epic con `%`, BOM, sezione in minuscolo; solo i link dei launcher creano un profilo, un sito web dà "Not A Launcher Link"), `.desktop` (specifica freedesktop, un solo lettore per drop singolo e multiplo), VDF/ACF di Steam (KeyValues per parole), JSON di Heroic (tollerante per voce), database Playnite letto pagina per pagina come file LiteDB 4 (`src/litedb.rs`: anche i giochi spezzati su più pagine, non i giochi cancellati; altri file cercati per campo `Name` con le regole BSON; database bloccato = errore `Locked`). Steam: registro (valori passati da chi chiama), Linux/Flatpak/Snap, librerie, `StateFlags` come bit, utenti. Heroic: Legendary, GOG, Nile, sideload, Flatpak/Snap. Cartelle trascinate, nomi dei profili, launcher riconosciuti; emulatori tramite il tratto `EmulatorProbe` (stub `NoEmulators`). `xtask parity-sources` fa girare il `dropEvent` vero della 3.x in una sandbox (finestre e thread sostituiti da registratori): 7 mondi finti in `rust/tests/fixtures/sources/`, 49 drop, risultati in `rust/tests/parity/sources/`; con `--real-folder <cartella>` confronta i collegamenti veri di una cartella in sola lettura (cartella controllata prima e dopo, scritture fuori dalla sandbox bloccate, risultato solo in `rust/target/sources-real/`). 67 test nel crate, 8 di confronto, 7 in `tests/linux.rs` (4 solo Unix, girano nella CI) | Codice non committato. Regola nuova applicata: la parità è uno strumento di misura. 33 differenze volute in `KNOWN_DIFFERENCES` di `tests/parity.rs` (ognuna con motivo e risposta 4.0) più i test `differs_from_3x_*`; elenco in italiano nel README del crate. Restano uguali le scelte di prodotto (`.exe` da solo rifiutato su Windows, pulizia dei nomi, liste nere, ordine); cambiata su decisione di Matteo: un `.url` di un sito web non crea più un profilo. Prova in sola lettura su `Desktop\games` di Matteo (116 drop, cartella uguale prima e dopo, 0 scritture bloccate): 32 risposte diverse dalla 3.x, tutte miglioramenti — The Binding of Isaac (Steam `StateFlags` 516, aggiornamento in pausa) ora trovato, anche nel drop di tutti i file; Playnite 50 giochi invece di 22 (tutti i 22 della 3.x ci sono) e 28 analisi in più per i giochi nuovi. Il collegamento `Phantom Hollow.lnk` (salvato come "Questo PC > Desktop") dava un percorso sbagliato nella prima versione, corretto prima della prova finale. Da fare: testo GUI per "Not A Launcher Link"; collegamento a `ss-detect`, `ss-emulators`, `ss-platform` |
| 2026-12-14 | 3 | `ss-detect`: ricerca dei salvataggi copiata 1:1 dalla 3.x, l'unico pezzo a tolleranza zero (nessuna cache, nessun `differs_from_3x_*`). `src/windows.rs` = `save_path_finder.py`, `src/linux.rs` = `save_path_finder_linux.py` (due motori separati), `src/ini_scan.rs` = scansione INI di `DetectionWorkerThread.run()` con lo stesso annullamento della 3.x (`cancellation_requested`, `is_running`, `cancellation_manager` controllati negli stessi punti). Punteggi thefuzz rifatti con lo stesso preprocessing (`src/fuzz.rs`), `configparser`, `ntpath`/`posixpath` (anche `realpath`), `fnmatch`, NFKC/casefold/`int()` di Python con tabelle generate dal Python della 3.x (`gen_detect_tables.py`). `xtask parity-detect` fa girare il codice 3.x vero in una sandbox su fixture sintetiche (`rust/tests/fixtures/detect/`: `windows.json`, `ini.json`, `linux.json` con 33 casi Linux e i punti di annullamento): tutti identici. Prove locali in sola lettura: suite fake games in sandbox (`rust/target/detect/fake-games`, seed 4242) **120 giochi su 120 identici**; `Desktop\games` di Matteo **80 ricerche su 80 identiche** (stessi dati del drop 3.x, profilo utente vuoto nella sandbox, Steam `userdata` mai letto, cartella uguale prima e dopo). CI Ubuntu: rigenera `linux.json` col 3.x vero e controlla che non cambi, poi i test Rust | Codice non committato. Bug 3.x trovati e lasciati uguali, da decidere: in `rust/crates/ss-detect/detect-notes.md` (`[DEFAULT]` degli INI che passa da un file all'altro, `int('❶')` che blocca la ricerca Linux, ordine casuale dei nomi XDG, `™` mai tolto su Linux, controllo backup con `lower()`, `MultilineContinuationError`). Nelle note c'è anche la chiamata esatta che la sessione GUI deve mettere al posto di `detect_save_paths` in `ss-service/src/drop.rs`. Linux provato in WSL (Arch) oltre che in CI |
| 2026-12-14 | 5 (anticipo) | GUI, passi 3–6. Drop (`DragDropHandler.tsx`, `ProfileCreationManager.tsx`): overlay "Drop Here", messaggi della 3.x, gestore "ibrido" HTML5 + percorsi da WebView2 (`src/webview2_files.rs`), cosa è stato trascinato con `ss-sources`, ricerca dei salvataggi con `ss-detect` (un percorso da confermare, più percorsi da scegliere, o a mano), nuovo profilo con il controllo del percorso. Pulsante "Nuovo profilo" (`NewProfileDialog`). Modifica profilo (clic destro > "Edit Profile", al posto della lista come la 3.4): nome, percorso (bordo rosso/arancione), impostazioni proprie del profilo; icona e backup automatico visibili ma "Not Implemented". Menu del clic destro con le voci della 3.4 (solo "Edit Profile" attiva). Impostazioni (ingranaggio): cartella dei backup (con "Create Directory?"), dimensione massima, numero di backup, compressione, controllo dello spazio, percorsi accorciati, scelta della lingua con le bandiere (`LanguageSelector.tsx`); portatile, aggiornamenti, trascinamento globale, tray, avvio con Windows, icone dei giochi visibili ma "Not Implemented". `ss-service`: `drop.rs`, `detect.rs`, `edit.rs` (`profile_for_edit`, `update_profile`, `settings_for_edit`, `update_settings`, `set_language`) | Codice non committato (revisione di Matteo). Differenze volute dalla 3.x, ognuna con il suo test: sovrascrivere un profilo col drop tiene id, cartella e impostazioni; rinominare tiene stella, nota e backup bloccato (la 3.x perdeva nota e blocco); un percorso invariato che non esiste più si può salvare; "dentro la cartella dei backup" confronta cartelle intere (la 3.x il testo: `D:\Backups2` era "dentro" `D:\Backups`); una dimensione massima fuori elenco (200 MB iniziali) resta com'è (la 3.x la cambiava in 500 MB). Nessun testo nuovo da tradurre: tutti già nei `lang/*.json`. Scoperto: un file di profili 3.x (senza `profile_id`) riceve id nuovi a ogni rilettura, quindi dopo il primo salvataggio la GUI ritrova il profilo per nome. Rifiniture rimandate nella lista del README della GUI |
| 2026-12-14 | 1 (correzione) | Id dei profili stabili per i file 3.x. Un `game_save_profiles.json` della 3.x non ha `profile_id`: `ss-model` dava a ogni lettura un id casuale nuovo, quindi la GUI perdeva il profilo tra due letture finché il file non era riscritto in v2. Ora l'id è fatto dal nome (`ProfileId::from_name`, UUID v5): stesso file, stessi id, e la prima scrittura v2 salva proprio quell'id; un id fatto dal nome non prende mai un `profile_id` già salvato nel file (si prova `nome` + 1, 2, ...). `read_profiles` non riceve più un generatore di id. Tolto in `ss-service` (`update_profile`) il ripiego che cercava il profilo per nome; il test di rinomina ora controlla che l'id resti uguale. Compromessi spiegati nel README di `ss-model`. Test nuovi in `ss-model` (stessi id a ogni lettura su tutte le fixture, id salvato non rubato, valore fissato) | Codice non committato. Nuova dipendenza `sha1_smol` (BSD-3-Clause, tramite la funzione `v5` di `uuid`). Resta nella GUI (`MainWindow.tsx`, `editDone`) un commento ormai superato e la riselezione per nome dopo il salvataggio: funziona, ma ora potrebbe usare l'id |
| 2026-12-14 | 3 | `ss-emulators`, primo pezzo: crate nuovo con la **cassetta degli attrezzi comune** (`src/toolbox/`: cartelle dei dati portatili/AppData/XDG/Flatpak/macOS, file `qt-config.ini` letti come li scrive Qt, elenco delle cartelle di salvataggio, database dei titoli, `control.nacp`, pulizia dei nomi) e la **famiglia yuzu in un solo file** (`src/yuzu.rs`: yuzu, Citron, Eden, Eglantine, Lichii; le differenze tra i fork sono una tabella). Riconoscimento di tutti i 32 emulatori e dei 56 non supportati identico alla 3.x (ordine e parole chiave), `EmulatorProbe` di `ss-sources` implementato (`Emulators`), `find_profiles` dà i giochi o `NotPorted`. `cargo xtask convert-title-maps`: `switch_game_map.pkl` → `crates/ss-emulators/data/titles/switch.tsv` (24.742 titoli, ognuno ricontrollato). `cargo xtask parity-emulators`: 3.x vera su 15 mondi inventati in sandbox (`rust/tests/fixtures/emulators/yuzu/`, risultati in `rust/tests/parity/emulators/yuzu/`): riconoscimento uguale su 21 percorsi, nessun salvataggio della 3.x perso; differenze approvate nei test `differs_from_3x_*` (yuzu e Citron vedono anche la cartella dell'altro, yuzu portatile `user/nand`, NAND spostata con lettere accentate, Linux `~/.local/share` e Flatpak `data/`, `$XDG_DATA_HOME`, nomi su due righe, `control.nacp` letto nel punto giusto, etichetta del portatile). 40 test | Codice non committato. Non collegato alla GUI: la chiamata da fare in `ss-service` è nel README del crate. Il `.tsv` (1,1 MB) è nel programma senza compressione (zstd rinviato a quando arrivano le altre mappe). Prossimi emulatori: una famiglia per sessione |
| 2026-12-14 | 5 (anticipo) | GUI, passo 7: emulatori nel drop. `ss-service` usa `ss_emulators::Emulators` al posto di `NoEmulators` (`identify_drop`; `identify_drop_with` per i test) e il nuovo `src/emulators.rs`: giochi raggruppati per title id e ordinati per nome, cartelle dalla più recente (3.x `_group_profiles`/`_folder_choices`), `create_emulator_profiles` (nome `<chiave> - <gioco>`, campi 3.x `emulator`/`id`/`title_id`/`label`/`emulator_executable`, nomi esistenti saltati). Pagina: `dialogs/EmulatorSelectionDialog.tsx` (3.x `EmulatorGameSelectionDialog`: due pagine, Seleziona tutti, "Più recente"), messaggi "Nessun profilo di gioco trovato" e, per gli emulatori non portati, "Emulatore riconosciuto" + "Non implementato". Nessun testo nuovo da tradurre. Provato: test `ss-service` con yuzu finto (elenco, profili, backup, ripristino), vitest dei testi, anteprima nel browser (tema scuro e chiaro) | Il drop vero sulla finestra non l'ho potuto fare (il trascinamento simulato non parte su Windows): da provare a mano con `rust/target/gui-sandbox/emulators/`. Etichetta della cartella nel nome del profilo tradotta come la 3.x ("Cartella Yuzu"). Il README di `ss-emulators` dice ancora "non usato dalla GUI" (crate non toccato) |
| 2026-12-14 | 3 | `ss-emulators`: **shadPS4** (PS4, `src/shadps4.rs`) e **KytyPS5** (PS5, `src/kyty.rs`) con la cassetta degli attrezzi (nuovi: `saves::is_sony_title_id`, `qt_ini::get_list` per le liste Qt, `titles::ps4`). Formati letti come li scrivono i programmi veri: shadPS4 `user` portatile o `%APPDATA%\shadPS4`/XDG, schema fino a v0.20 `savedata/<utente>/<CUSA>` (`config.toml` `[GUI] saveDataPath`) e da v0.21 `home/<utente>/savedata/<CUSA>` (`config.json` `General.home_dir`); Kyty `_SaveData`, `Kyty.ini` (`[Launcher] game_dirs`, stringhe Qt), `param.json` (BOM, ordine lingue del launcher), `param.bin` (struttura da 1328 byte). Mappa PS4 convertita da `cargo xtask convert-title-maps` (2.915 titoli, `data/titles/ps4.tsv`). `cargo xtask parity-emulators` esteso: 7 mondi shadPS4 e 5 Kyty, salvataggi della 3.x sempre trovati; differenze con test `differs_from_3x_*` (AppData/Linux/schema nuovo/cartelle spostate di shadPS4, due utenti PS4, homebrew, `Kyty.ini` accanto al launcher, `title_id` sempre presente). GUI: nessun cambio di codice (il registro li segna come supportati), giro completo provato in `ss-service/tests/service.rs` (elenco, profilo, backup, ripristino); cartelle finte in `rust/target/gui-sandbox/emulators/`. Non committato. |
| 2026-12-14 | 3 | `ss-emulators`: **PPSSPP** (PSP, `src/ppsspp.rs`), **RPCS3** (PS3, `src/rpcs3.rs`) e **Vita3K** (PS Vita, `src/vita3k.rs`). Cassetta degli attrezzi: `toolbox/sfo.rs` (`PARAM.SFO` letto come lo scrivono le console, ogni versione, offset controllati), `toolbox/yaml.rs` (valori YAML di yaml-cpp), `saves::folders_by_title_id`. Percorsi veri: PPSSPP `installed.txt`/`memstick`/Documenti; RPCS3 cartella dell'eseguibile, `config/vfs.yml` `/dev_hdd0/`, tutti gli utenti; Vita3K `pref-path` di `config.yml`, `portable/fs`, `%APPDATA%\Vita3K\Vita3K`. Un gioco PSP/PS3 con più cartelle = un profilo con tutte le cartelle: `EmulatorGame::extra_folders`, in `ss-service` `EmulatorGameView.extra_paths` (aggiunta minima approvata dal coordinatore) e `extraPaths?` in `ui/src/api/types.ts`. Parità: 16 mondi nuovi (`tests/fixtures/emulators/{ppsspp,rpcs3,vita3k}`), differenze con test `differs_from_3x_*` (memstick portatile mai letto dalla 3.x, nomi di cartella PSP liberi, `installed.txt`, tutti gli slot e utenti RPCS3, `vfs.yml`, Vita3K `portable/fs`, `pref-path`, homebrew). Test del giro completo in `ss-service` (elenco, profilo, backup, ripristino di tutte le cartelle). Cartelle finte in `rust/target/gui-sandbox/emulators/{ppsspp,rpcs3,vita3k}` | Non committato. Nessun `.pkl` da convertire (PSP/PS3/Vita non hanno mappe titoli nella 3.x) |
| 2026-12-19 | 3 | `ss-emulators`: **Ryujinx** (Switch, `src/ryujinx.rs`) e **famiglia Citra** (Citra, Azahar: 3DS, `src/citra.rs`, tabella `MEMBERS`). Ryujinx come `AppDataManager.cs`: cartella `portable` accanto all'exe, exe con `bis` (3.x), `%APPDATA%`/`~/.config`/Flatpak di Ryujinx e Ryubing; gioco di ogni salvataggio dall'indice `imkvdb.arc` (letto come LibHac lo scrive), salvataggi di più utenti di un gioco = un profilo, nome da `metadata.json` poi database Switch. Citra/Azahar come `file_util.cpp`: `user` portatile, cartelle Azahar/Lime3DS/Citra (la propria per prima, le altre con etichetta "… Folder"), XDG `<nome>-emu` e Flatpak, scheda SD da `qt-config.ini` (`use_custom_storage`, `sdmc_directory`); i dati extra (`extdata/00000000/<id unico>`) nello stesso profilo del salvataggio (scelta di Matteo). `cargo xtask convert-title-maps` esteso: `citra_titles_map.pkl` → `data/titles/3ds.tsv` (3.512 titoli). Parità: 22 mondi nuovi (`tests/fixtures/emulators/{ryujinx,citra}`), salvataggi della 3.x sempre trovati, differenze nei test `differs_from_3x_*`; tool fixture `imkvdb`. GUI: tutti e tre nel registro, giro completo in `ss-service` (elenco, profilo, backup, ripristino); test "non portato" ora su Dolphin. Cartelle finte in `rust/target/gui-sandbox/emulators/{ryujinx,azahar,citra,appdata/Citra}`. Nessun cambio al codice di `ss-service` né alla GUI | Committato (ce3b2b5); `extdata` aggiunto dopo, non committato |
| 2026-12-19 | 3 | `ss-emulators`: **Dolphin** (GameCube/Wii, `src/dolphin.rs`) e **Cemu** (Wii U, `src/cemu.rs`). Cassetta degli attrezzi: `toolbox/ini.rs` (INI come li scrive Dolphin `IniFile`), `toolbox/xml.rs` (piccoli XML: pugixml, `meta.xml`), `toolbox/win_registry.rs` (valori del registro passati nel contesto; letti davvero solo da `EmuContext::from_process` e solo con `APPDATA` vero, mai nei test né nella sandbox). Dolphin come `UICommon.cpp`: `User` accanto all'exe, registro `UserConfigPath`, `%APPDATA%\Dolphin Emulator`, Documenti veri, Linux `$DOLPHIN_EMU_USERPATH`/XDG/Flatpak/`~/.dolphin-emu`, cartelle unite come nella 3.x; `Dolphin.ini` `NANDRootPath`, `GCIFolderAPath/BPath` (regione come `GetGCIFolderPath`); file `.gci` di un gioco = un profilo (unità della 3.x), codice letto dal file, nome come lo scrive `GenerateFilename`; banner GameCube (`BNR1/2`, offset veri) e Wii (`WIBN`); savestate nel profilo (3.x). Cemu come `CemuApp.cpp`: `portable`, `settings.xml` accanto all'exe (Cemu vecchi) o in `AppData`/XDG (`<mlc_path>`), `mlc01`, Flatpak, Wine; tutti gli account e `common` di `user/` in un profilo (3.x solo il primo); nomi da `meta.xml` poi `title_list_cache.xml`. Nessun `.pkl` da convertire. Parità: 15 mondi nuovi (`tests/fixtures/emulators/{dolphin,cemu}`), salvataggi della 3.x sempre trovati, differenze nei test `differs_from_3x_*`; oracolo con `winreg` finto solo durante Dolphin. GUI: nel registro, giro completo in `ss-service` (elenco, profilo, backup, ripristino); test "non portato" ora su DuckStation. Cartelle finte in `rust/target/gui-sandbox/emulators/{dolphin,cemu,appdata/Dolphin Emulator,appdata/Cemu,home}`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. Domande per Matteo: memory card intere `.raw` e salvataggi Wii scaricati (`00010001`) non salvati, come nella 3.x |
| 2026-12-19 | 3 | `ss-emulators`: **mGBA** (GBA/GB, `src/mgba.rs`), **SameBoy** (GB/GBC, `src/sameboy.rs`), **Snes9x** (SNES, `src/snes9x.rs`). Cassetta degli attrezzi: `toolbox/rom_saves.rs` (un file per gioco col nome della ROM), `saves.rs` (file per estensione, ricerca nelle sottocartelle con limite, raggruppamento per nome), `names.rs` (`sanitize_profile_display_name` e regola nomi SameBoy della 3.x, identiche), `ini.rs` (chiavi prima della prima sezione, `;`), `places.rs` (dischi Windows dal contesto). Cartelle dalle impostazioni vere: mGBA `portable.ini`, `config.ini` `savegamePath`/`lastDirectory`, ROM recenti di `qt.ini`; SameBoy `prefs.bin` (cartella boot ROM) + cartelle della 3.x (solo esistenza, sottocartelle max 3 livelli / 2000); Snes9x `snes9x.conf` (`Dir:SRAM`, GTK `SRAMDirectory`/`LastDirectory`). Registro: tutti e tre `Some`. 16 mondi nuovi in `parity-emulators` (harness: per SameBoy cartelle fuori dal mondo = mancanti, impostazioni SaveState vuote), 7 test `differs_from_3x_*`; `ss-service`: `latest_save_time` dà l'ora di un salvataggio che è un file (prima niente: anche per i `.gci` di Dolphin) + test giro completo dei tre. Sandbox GUI: `rust/target/gui-sandbox/emulators/{mgba,sameboy,snes9x}`. | Non salvati come nella 3.x: savestate mGBA/Snes9x. Tolti: i "profili" ROM di SameBoy senza salvataggi (copiavano il gioco). Da fare con la GUI: la domanda "cartella delle ROM" della 3.x quando non trova niente (mGBA, Snes9x; `sameboy_rom_dir` delle impostazioni 3.x non c'è). Niente commit |
| 2026-12-19 | 3 | `ss-emulators`: **PCSX2** (PS2, `src/pcsx2.rs`), **xemu** (Xbox, `src/xemu.rs`) e **DuckStation** (PS1, `src/duckstation.rs`). PCSX2 come `EmuFolders`: `portable.ini`/`portable.txt`, Documenti veri, `~/.config/PCSX2`, Flatpak; `inis/PCSX2.ini` `[Folders] MemoryCards` e card degli slot (`PCSX2_ui.ini` di PCSX2 1.6), `memcards` sempre guardata; ogni cartella di ogni card `.ps2` = un gioco (nome dall'`icon.sys` con `ss-ps2mc`, etichetta = file della card), profilo `Pcsx2Memcard`. xemu: `xemu.toml` (accanto all'exe, `%APPDATA%\xemu\xemu`, XDG, Flatpak, `~/.config` della 3.x) `[sys.files] hdd_path`, titoli di `UDATA` con `ss-xemu`, profilo `XemuTitle`. DuckStation: la 3.x copia i file `.mcd` interi, quindi profilo normale (nessun gestore nuovo); `portable.txt`/`settings.ini`, `%LOCALAPPDATA%`, Documenti, Linux, `settings.ini` `[MemoryCards] Directory`/`Card1Path`/`Card2Path`. La regola della 3.4 sul nome DuckStation (cartella `memcards`) resta non usata: il drop crea profili che puntano al file. Cassetta: `toolbox/toml.rs` (spostato da shadPS4). Contratto: `EmulatorAdapter::save` + `profile_save` (che `EmulatorSave` crea un gioco); `ss-service` lo usa in `create_emulator_profiles` (unica modifica al codice, più `ss-xemu` nei dev-dependencies). Parità: 18 mondi nuovi (`tests/fixtures/emulators/{pcsx2,xemu,duckstation}`, card e dischi copiati dalle fixture sintetiche), `tests/parity_cards.rs` (15 test); salvataggi della 3.x sempre trovati, xemu identico. Giro completo in `ss-service` per tutti e tre (backup e ripristino col gestore vero). Test "non portato" ora su Flycast. Cartelle finte in `rust/target/gui-sandbox/emulators/{pcsx2,xemu,duckstation,home/Documents/DuckStation}` | Non committato. Da dire a Matteo: nella 3.x il profilo PCSX2 del drop aveva `emulator: "pcsx2"` e il backup selettivo scatta solo con `'PCSX2'` (`gui/gui_handlers.py` riga 1597): la 3.x copiava la card intera; la 4.0 salva solo la cartella del gioco (indicazione del coordinatore, da confermare). Nomi Xbox: solo 6 titoli (3.x uguale) |
| 2026-12-19 | 3 | `ss-emulators`: **Xenia** e **Xenia Canary** (Xbox 360, `src/xenia.rs`, una famiglia: differenze come dati in `VARIANTS`). Come `xenia_main.cc`: cartella dati = quella dell'exe con `portable.txt` (Canary su Windows sempre portatile), altrimenti `Documenti\Xenia` / `$XDG_DATA_HOME/Xenia`; `xenia.config.toml` / `xenia-canary.config.toml` `[Storage] content_root` (Canary anche `storage_root`); posti della 3.x (`content` accanto all'exe, `%APPDATA%\Xenia`, `~/.config/xenia`) ancora guardati. Canary `content/<XUID>/<title id>/00000001`, Xenia `content/<title id>/00000001`; un gioco = `00000001` (tutti i salvataggi) + `Headers` (Canary non vede un salvataggio senza il suo `.header`; la 3.x non li salvava). Profilo Xbox (`FFFE07D1/00010000`) e `0000000000000000` saltati come nella 3.x; DLC e aggiornamenti non più elencati. Titoli: `xenia_title_map.pkl` in `data/titles/xbox360.tsv` (2.722, `convert-title-maps`), poi il nome nel file `.header`. Parità: 8 mondi (`tests/fixtures/emulators/xenia`), `tests/parity_xenia.rs` (8 test), salvataggi della 3.x sempre coperti. Giro completo in `ss-service` (salvataggi + `Headers`, backup e ripristino). Cartelle finte in `rust/target/gui-sandbox/emulators/xenia/`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. Per Matteo: il profilo Xbox (gamertag, obiettivi) resta escluso come nella 3.x; due profili Xbox con lo stesso gioco hanno come etichetta il codice del profilo |
| 2026-12-19 | 3 | `ss-emulators`: **gopher64** (Nintendo 64, `src/gopher64.rs`). Come gopher64 (`ui.rs` `get_dirs`, `ui/storage.rs` `init`): cartella dati = `portable_data/data` accanto all'exe con `portable.txt`, altrimenti `%APPDATA%\gopher64` / `$XDG_DATA_HOME/gopher64` (Flatpak `io.github.gopher64.gopher64`) / macOS `Application Support`; `~/.config/gopher64/saves` della 3.x ancora guardata. Salvataggi `saves/<nome ROM>-<SHA-256>.{eep,sra,fla,mpk,img,romsave}`: un gioco = tutti i file dello stesso nome (cassetta: `rom_saves`), nome = la parte prima di `-<codice>` (la 3.x tagliava al primo `-`), due versioni con lo stesso nome distinte dall'inizio del codice; altri file della cartella non elencati. Parità: 8 mondi (`tests/fixtures/emulators/gopher64`), `tests/parity_gopher64.rs` (8 test), salvataggi della 3.x sempre coperti. Giro completo in `ss-service` (`.eep` + `.mpk`, backup e ripristino). Cartelle finte in `rust/target/gui-sandbox/emulators/gopher64/`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. Per Matteo: savestate (`states`) non salvati come nella 3.x; nomi in maiuscolo come nella ROM |
| 2026-12-19 | 3 | `ss-emulators`: **Mednafen** e la sua finestra **Mednaffe** (molte console: PS1, Saturn, PC Engine, GB/GBA, NES, SNES, ..., `src/mednafen.rs`, una famiglia: `MEDNAFEN`/`MEDNAFFE`). Come Mednafen 1.32.1 (`GetBaseDirectory`, `LoadSettings`, `MDFN_MakeFName`): cartella base = `MEDNAFEN_HOME`, altrimenti `$HOME/.mednafen` (anche Windows con `HOME`), altrimenti la cartella di `mednafen.exe` (guardata sempre, come la 3.x); `mednafen.cfg` (`mednafen-09x.cfg` solo se manca o è 0.8.x), righe `nome valore` lette come Mednafen; `filesys.path_sav` (relativa alla base, vuota = la base) e i file di override `<sistema>.cfg` e `pgconfig/*.cfg`. Salvataggi `<ROM>.<MD5>.<tipo>` (o senza codice): un gioco = tutti i file dello stesso nome (memory card `.0.mcr`/`.1.mcr`, Saturn `.bkr`/`.bcr`/`.smpc`, ...), nome = nome della ROM pulito come la 3.x, nomi uguali distinti col nome intero della ROM o l'inizio del codice; solo i tipi che Mednafen scrive. Mednaffe come `src/medprocess.c`/`src/mainwindow.c`: `mednafen.exe` accanto a sé, poi `[GUI] MedBaseDir` di `mednaffe.conf` (GKeyFile, solo Windows); Linux = Mednafen. Parità: 13 mondi (`tests/fixtures/emulators/mednafen`), `tests/parity_mednafen.rs` (12 test), salvataggi della 3.x sempre coperti. Giro completo in `ss-service` (due memory card; Mednaffe con `mednaffe.conf`; backup e ripristino). Cartelle finte in `rust/target/gui-sandbox/emulators/mednafen/`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. Savestate e copie automatiche (`b`) non salvati come nella 3.x |
| 2026-12-20 | 3 | `ss-emulators`: **DeSmuME** (Nintendo DS, `src/desmume.rs`). Come DeSmuME (`path.cpp`, `mc.cpp`, `winutil.cpp`, Cocoa `cocoa_file.mm`): Windows `desmume.ini` accanto all'exe (UTF-16, `[PathSettings] Battery`, predefinito `.\Battery`, relativo all'exe); Linux GTK/CLI `$XDG_CONFIG_HOME/desmume` (i `.dsv` direttamente lì), Flatpak `org.desmume.DeSmuME`; macOS `Application Support/DeSmuME/<versione>/Battery`; cartelle della 3.x ancora guardate. Un gioco = `<ROM>.dsv` (cassetta: `rom_saves`), nome pulito come mGBA/Snes9x (la 3.x aveva una regola sua), due ROM con lo stesso nome pulito tengono il nome intero; `.dsv.bak`, `.sav` di no$gba e savestate non salvati. Nessuna scelta "accanto alla ROM" in DeSmuME (solo Mac 0.9.7: non seguito, cartelle delle ROM mai guardate). Fixture: `text_utf16` in `fixture.rs`. Parità: 9 mondi (`tests/fixtures/emulators/desmume`), `tests/parity_desmume.rs` (7 test), salvataggi della 3.x sempre coperti. Giro completo in `ss-service` (Battery predefinita; `desmume.ini` solo Windows; backup e ripristino). Cartelle finte in `rust/target/gui-sandbox/emulators/desmume/`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. Nomi diversi dalla 3.x per ROM con più parentesi o `_` |
| 2026-12-20 | 3 | `ss-emulators`: **xbased** (Xbox, `src/xbased.rs`). Come xbased (`config.c` `cfg_data_dir`/`cfg_global_path`, `dash_memory.c`, `win_main.c`): il disco è una cartella, salvataggi in `<hdd>/Partition1/UDATA/<title id>`; cartella dati = quella dell'exe (Windows; Linux solo con `portable.txt`), altrimenti `%APPDATA%\xbased` / `~/.local/share/xbased`; `hdd=` di `xbased.ini` (o del file di `XBASED_CONFIG`), relativo = rispetto alla cartella dell'exe (da dove parte xbased), poi alla cartella dati come la 3.x; vale la prima cartella dati con `UDATA`. Un gioco = la cartella `UDATA/<title id>` intera (file normali, gestore `Generic`). Nomi: `TitleName` di `TitleMeta.xbx` (UTF-16), poi la tabella di `ss-xemu`, poi `Unknown (<ID>)`; stesso nome = title id dopo il nome. Parità: 12 mondi (`tests/fixtures/emulators/xbased`), `tests/parity_xbased.rs` (8 test), salvataggi della 3.x sempre coperti tranne un vecchio disco accanto all'AppImage senza `portable.txt` (xbased non lo usa). Giro completo in `ss-service` (cartella del titolo; `hdd=` relativo; backup e ripristino). Cartelle finte in `rust/target/gui-sandbox/emulators/xbased/`. Nessun cambio al codice di `ss-service` né alla GUI | Non committato. `TDATA` e savestate non salvati come nella 3.x |
| 2026-12-20 | 3 | `ss-emulators`: **ares** (molte console, `src/ares.rs`; lettore BML in `src/toolbox/bml.rs`). Come ares (`desktop-ui.cpp` `locate`, `settings.cpp`, `mia/pak/pak.cpp` `saveLocation`, nomi di `mia/medium` e `mia/system`): `settings.bml` = il primo tra cartella dell'exe, `%LOCALAPPDATA%\ares` / `~/.local/share/ares` (Flatpak `dev.ares.ares`) / macOS `Application Support/ares`, poi `%APPDATA%\ares` e `~/.config/ares` della 3.x; BML letto come nall (file rovinato = ignorato); `Paths/Saves` unito al nome del sistema come fa ares. Salvataggi `<Saves><sistema>/<ROM>.<tipo>`, 45 cartelle di sistema con gli spazi, tipi che ares scrive (`.ram` `.eeprom` `.flash` `.rtc` `.pak` `.card` `.bram` `.disk` ...) più quelli della 3.x; un gioco = tutti i file della stessa ROM; nome = ROM pulita come la 3.x (il nome dei profili 3.x, senza sistema), doppioni col nome intero poi il sistema; id della 3.x. **Senza cartella dei salvataggi** (accanto alle ROM): nuovo `EmulatorScan::SavesNextToRoms`, cartelle delle ROM mai guardate; `ss-service` lo passa come messaggio `emulatorSavesNextToRoms` e la GUI mostra il messaggio della 3.x (testi già tradotti). Passo "scegli il sistema" della 3.x tolto: tutti i giochi in una lista. Parità: 14 mondi (`tests/fixtures/emulators/ares`, Python registra anche il `None` della 3.x), `tests/parity_ares.rs` (10 test), salvataggi della 3.x sempre coperti tranne file in cima alla cartella, cartelle che ares non crea (`GameBoy`) e `settings.bml` rovinato. Giro completo in `ss-service` (`.ram` + `.rtc`, backup e ripristino; messaggio senza cartella). Cartelle finte in `rust/target/gui-sandbox/emulators/ares/` | Non committato. Savestate e `.dip` non salvati; cartella scelta ma non ancora creata = "nessun gioco" (3.x: "percorso non configurato") |
| 2026-12-20 | 3 | `ss-emulators`: **RetroArch** (tutti i core, `src/retroarch.rs`). Come RetroArch (`master` `b94500d`: `configuration.c` `open_default_config_file`/`config_load_file`, `config_file.c`, `file_path.c` `fill_pathname_expand_special`, `runloop.c` `runloop_path_set_redirect`, `save.c`, `frontend_*_get_env`): `retroarch.cfg` = il primo tra cartella dell'exe e `%APPDATA%\retroarch.cfg` (Windows), `$XDG_CONFIG_HOME/retroarch` / `~/.config/retroarch` / `~/.retroarch.cfg` / Flatpak `org.libretro.RetroArch` / Snap (Linux; Steam accanto all'exe), `Application Support/RetroArch/config` (macOS), poi i posti della 3.x; righe `chiave = "valore"` lette come RetroArch (prima riga vince, `\"` dei file vecchi); `:` = cartella dell'exe, `~` = `HOME`; `default`/vuota/cartella che non esiste = `saves`, `states`, `system` predefinite. Cartelle per core (`sort_savefiles_enable`), per cartella del gioco (`sort_savefiles_by_content_enable`), entrambe, o nessuna (etichetta `RetroArch`). Un gioco = tutti i file della stessa ROM nella cartella del core: `.srm`, `.rtc`, file del core (`_1.mcd`, `.1.mcr`, `.A1.bin`) e i savestate (`.state*`, `.auto`, `.png`) come nella 3.x; cartelle del core (`PSP`, `User`) = una voce intera; memory card PS2 (cartelle salvataggi e `system/pcsx2/memcards` di LRPS2) = un gioco per cartella della card (gestore `Pcsx2Memcard`); VMU condivise Flycast in `system/dc`. Niente finestra "scegli il core": tutti i giochi in una lista, stesso gioco in più core = una riga con scelta del core (il più recente prima). Nome del profilo come la 3.x `<core> - <gioco>` (nuovo `EmulatorAdapter::profile_prefix`, usato da `ss-service`), nome del gioco = ROM senza l'elenco delle lingue (3.x). **`savefiles_in_content_dir`** ("Save File: Write to Content Directory"): `SavesNextToRoms`, cartelle delle ROM mai guardate; la GUI mostra un messaggio RetroArch nuovo (tradotto in tutte le lingue). Parità: 15 mondi (`tests/fixtures/emulators/retroarch`, il Python apre ogni core come la finestra 3.x), `tests/parity_retroarch.rs` (10 test), salvataggi della 3.x sempre coperti tranne quelli di cartelle che RetroArch non usa. Giro completo in `ss-service` (stesso gioco in due core, `.srm` + `.rtc` + savestate, backup e ripristino; messaggio accanto ai giochi). Cartelle finte in `rust/target/gui-sandbox/emulators/retroarch/` | Non committato. File `#include` di `retroarch.cfg` non seguiti; VMU Flycast come file interi (nomi dei giochi dentro la VMU non letti); build UWP/Microsoft Store non cercata |

### 7.1 Risultati del prototipo di fase 0 (Windows 10, 2026-12-12)

Prototipo: `rust/spikes/dnd-tauri` (codice da buttare, istruzioni nel suo
`README.md`). Due finestre: **A** con il gestore di drop nativo di Tauri,
**B** con il gestore nativo spento (`dragDropEnabled: false`): la pagina legge
il drop HTML5 e chiede a WebView2 i percorsi veri dei file con
`postMessageWithAdditionalObjects`. Prove fatte da Matteo sul suo PC; dati
grezzi in `rust/spikes/dnd-tauri/drop-results.jsonl` (non nel repository).

| Caso | A · nativo Tauri | B · HTML5 | B · percorsi da WebView2 |
|---|---|---|---|
| `.lnk` di un gioco (`ACShadows.exe.lnk`) | percorso del `.lnk` | solo nome e dimensione del file | percorso del `.lnk` |
| `.lnk` a una cartella (`GitHub.lnk` → `D:\GitHub`) | percorso del `.lnk` | solo nome e dimensione | percorso del `.lnk` |
| `.url` di Steam (`Among Us.url`) | percorso del `.url` | `text/uri-list` = `steam://rungameid/945360` + il file | percorso del `.url` |
| `.url` di Epic (`Rocket League®.url`) | percorso del `.url` (con `®` corretto) | `text/uri-list` = `com.epicgames.launcher://apps/…?action=launch&silent=true` + il file | percorso del `.url` (con `®` corretto) |
| Gioco trascinato dalla libreria Steam | non provabile | non provabile | non provabile |
| Cartella (`Desktop\games`) | percorso della cartella | voce cartella (`isDirectory: true`), senza percorso | percorso della cartella |
| 20 file insieme | 20 percorsi | 20 file | 20 percorsi, stessi di A |

Cosa ne esce:

- **Tauri passa tutti i casi su Windows.** Il gestore nativo (A) basta per
  ogni caso con file: `.lnk` e `.url` arrivano come percorso del collegamento
  (non risolto: la risoluzione la fa `ss-sources`, come oggi). L'URL
  `steam://` o Epic si legge dal contenuto del file `.url`, come fa già la
  3.x (`gui_components/drop_event_logic.py`).
- **Il gestore ibrido (B) dà tutto quello che dà A più il testo**: i percorsi
  da WebView2 sono identici a quelli di A (anche cartelle, 20 file e
  caratteri come `®`), e in più arrivano i link trascinati come testo (per
  esempio un link `steam://` da un browser), che A non può ricevere. Per i
  `.url` WebView2 espone anche l'URL contenuto come `text/uri-list`.
- **Trascinare un gioco dalla libreria Steam non è possibile**: il client Steam
  non lascia uscire il gioco dalla sua finestra, e la 3.x non ha questa
  funzione (Matteo). Il caso va tolto dai requisiti (`02-architettura-rust.md`
  §7.1 punto 1 parla di "testo `steam://` dal client Steam").
- Con 20 file l'ordine cambia tra A e B (Esplora file mette per primo
  l'elemento afferrato): la 4.0 non deve dipendere dall'ordine del drop.
- **Trovato un blocco**: un comando Tauri *sincrono* che crea una finestra
  (la notifica) blocca su Windows tutti i comandi successivi della pagina. Le
  finestre si creano solo da comandi `async` o da un task in background. Regola
  da tenere nella fase 5.
- Altro provato e funzionante: icona nel tray (clic sinistro mostra, clic
  destro apre il menu), la X nasconde nel tray, seconda istanza con
  `--backup "Hollow Knight"` che esce subito e passa gli argomenti alla prima
  (finestre in primo piano + notifica), notifica personalizzata senza bordi e
  trasparente nell'angolo, più notifiche impilate. Non verificato: che la
  notifica non rubi il focus a un gioco a schermo intero.
- Scelta tra A e B: decidere dopo la prova Linux in VM (lì B dipende da
  WebKitGTK). Su Windows B funziona completamente.

Misure (stesso PC, avvio a caldo; script `measure-startup.ps1` del prototipo,
tempo dal lancio alla prima finestra visibile):

| Misura | 3.4 (release GitHub) | Prototipo Tauri | Obiettivo 4.0 |
|---|---|---|---|
| Eseguibile | 326 MB (`SaveState.exe`) | 9,25 MB | — |
| Download Windows (zip) | 95,5 MB | 2,9 MB | meno di 20 MB |
| Avvio a caldo fino alla finestra | mediana 4,3 s (3,8–5,4 s, 7 avvii) | mediana 0,59 s (0,56–0,70 s, 6 avvii) | meno di 300 ms |
| Avvio a freddo dopo il riavvio | non misurato | non misurato | meno di 1 s |

- La 3.4 è stata avviata in una cartella di prova (`LOCALAPPDATA` e `TEMP`
  deviati in `rust/target/measure-3.4/`, configurazione vuota): la
  configurazione vera di Matteo non è stata toccata. Con molti profili la 3.4
  sarebbe più lenta.
- Dove va il tempo del prototipo (misura interna dalla creazione del
  processo): `setup` di Tauri a 40–100 ms, **creazione della prima WebView2
  380–420 ms**, caricamento della pagina 40 ms, prima finestra pronta a
  540–600 ms, seconda a 600–700 ms. Il costo è quasi tutto WebView2, non il
  nostro codice. L'obiettivo di 300 ms non è ancora raggiunto: da studiare
  nella fase 5 (una sola finestra, mostrare la finestra con il colore di
  sfondo prima che la pagina sia pronta, opzioni dell'ambiente WebView2).
- Attenzione per chi misura: il plugin di istanza singola crea una finestra
  di servizio (titolo che finisce con `-siw`) che Windows considera
  "visibile"; lo script cerca quindi la finestra per titolo.
