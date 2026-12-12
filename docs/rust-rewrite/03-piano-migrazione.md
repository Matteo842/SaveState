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
- Si porta prima il comportamento così com'è (anche le stranezze del
  punteggio), poi si migliora, con un commit separato e una nota del perché.
  Così ogni differenza tra 3.x e 4.0 è voluta e documentata.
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
- `ss-emulators`: i 33 adattatori (ordine e regole di riconoscimento identici).
- `ss-detect`: scansione INI e i **due** motori di punteggio portati uguali.
- Harness di parità: per ogni scorciatoia della cartella `Desktop\games`, per
  ogni gioco della suite "fake games" e per ogni fixture emulatore, Python e
  Rust devono dare la stessa lista di percorsi, nello stesso ordine.
- Solo dopo la parità: unificazione dei due motori in uno, un cambiamento alla
  volta con il report delle differenze; opzione manifest Ludusavi.
- **Uscita**: report di parità al 100% (o ogni differenza spiegata e approvata).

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
