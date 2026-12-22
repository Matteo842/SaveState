# 02 — Architettura della 4.0 in Rust

Obiettivo: un'app più piccola, più veloce e soprattutto più prevedibile della
3.x. Ogni operazione ha un solo percorso nel codice, ogni dato ha un solo
proprietario, ogni effetto sul disco è atomico o reversibile.

## 1. Regole di progetto

Queste regole valgono per tutto il codice della 4.0. Ogni revisione le
controlla.

1. **Il nucleo non conosce l'interfaccia.** Nessun crate sotto `crates/`
   dipende dalla GUI. La GUI chiama un'unica facciata (`AppService`) e riceve
   eventi. La stessa facciata la usa `savestate-cli`.
2. **Un'operazione, una funzione.** Backup e ripristino passano sempre da
   `engine::backup(profile, trigger)` e `engine::restore(...)`, qualunque sia il
   motivo (pulsante, Backup All, gruppo, scorciatoia, controller, auto-backup).
   Il `trigger` serve solo per il log e per le notifiche.
3. **Nessuno stato globale.** Percorsi, impostazioni, orologio e accesso alla
   rete arrivano da un `AppContext` passato esplicitamente. Nei test il
   contesto punta a una cartella temporanea: è impossibile toccare i
   salvataggi veri per sbaglio.
4. **Tipi al posto dei dizionari.** Un profilo PCSX2 è un `Pcsx2Memcard {
   card, save_dir }`, non un dict con chiavi che "se ci sono" cambiano il
   comportamento. Il compilatore obbliga a gestire ogni caso.
5. **Scritture atomiche.** JSON e zip si scrivono in un file temporaneo nella
   stessa cartella, `fsync`, poi `rename`. Il ripristino usa staging e rollback
   (portato dalla 3.x).
6. **Errori con tipo.** Ogni errore è una variante di un `enum` con i dati
   necessari; il testo per l'utente si costruisce nella GUI con `tr()`. Niente
   messaggi concatenati nel nucleo.
7. **Annullamento e avanzamento uniformi.** Ogni operazione lunga riceve un
   `CancelToken` e un `ProgressSink`. Nessuna variabile `_cancelled` sparsa.
8. **Segreti solo nel portachiavi del sistema.** Mai in JSON, mai nel log. Il
   log passa da un filtro che maschera i campi sensibili.
9. **Compatibilità dei dati.** La 4.0 legge ogni file della 3.x e conserva i
   campi che non conosce (round-trip senza perdite).
10. **Dati e regole separati dal codice.** Parole chiave degli emulatori,
    liste di publisher, estensioni, cartelle vietate e pesi del punteggio
    stanno in file di dati (`data/*.toml`) caricati e validati all'avvio, con
    test che li controllano.

## 2. Struttura del repository

Durante la migrazione il codice Rust vive in `rust/`; al passaggio diventa la
radice e il Python va in `legacy/` (o viene tolto, la storia git lo conserva).

```
rust/
  Cargo.toml                 workspace
  crates/
    ss-model/                tipi: Profile, Group, Settings, CloudSettings, Manifest, schema e migrazioni
    ss-store/                lettura/scrittura configurazione: AppData o portable, specchio .savestate,
                             scrittura atomica, preferiti/note/lock in un unico store
    ss-archive/              formato backup: crea zip (tmp+rename), manifest, verifica, elenco, rotazione,
                             preflight e staging del ripristino, protezione Zip Slip
    ss-engine/               orchestrazione: BackupJob/RestoreJob, impostazioni effettive, controlli
                             (spazio, ricorsione, dimensione), scelta del SaveHandler
    ss-handlers/             SaveHandler specializzati: Generic, Pcsx2Memcard, YmirBup, XemuTitle,
                             DuckStationCard (ognuno con backup, restore, dimensione, descrizione)
    ss-formats/              parser binari puri, senza I/O di sistema: ps2mc, qcow2+fatx+xbsv, saturn bup,
                             param.sfo, nacp, imkvdb, banner GC/Wii, VMU, LiteDB/BSON
    ss-detect/               ricerca salvataggi: scansione INI, manifest Ludusavi (opzionale), euristiche,
                             punteggio unico per Windows e Linux con "fornitori di posizioni" per OS
    ss-sources/              da input a gioco: .lnk, .url, .desktop, AppImage, cartelle, steam://,
                             Steam (librerie, userdata, Steam Cloud), Heroic, Playnite, Minecraft/Prism
    ss-emulators/            trait EmulatorAdapter + registro + un modulo per emulatore
    ss-cloud/                trait StorageProvider + gdrive, webdav, ftp, smb, git; pianificatore di sync
                             (funzione pura); segreti nel portachiavi
    ss-scheduler/            auto-backup (intervallo, a modifica, a chiusura processo), controllo quiete,
                             osservatore file, sync cloud periodico
    ss-platform/             integrazione OS: crea scorciatoie, avvio con il sistema, elenco processi,
                             apri cartella, notifiche native, istanza singola, estrazione icone
    ss-i18n/                 tr()/trn() che leggono gli stessi lang/*.json della 3.x
    ss-updater/              controllo release GitHub, download, verifica firma, sostituzione
    ss-service/              AppService: facciata unica usata da GUI e CLI, bus di eventi
  apps/
    savestate-cli/           comandi: backup, restore, list, detect, doctor, migrate, export-json
    savestate-gui/           shell grafica (Tauri 2, vedi §7): solo viste, chiama ss-service
  data/                      liste e pesi (publisher, estensioni, cartelle vietate, emulatori, launcher)
  xtask/                     attività di sviluppo: i18n-check, conversione mappe titoli, harness di parità
  tests/fixtures/            alberi di cartelle finti, memory card, bup-int.bin, qcow2 piccoli, JSON 3.x
```

Perché tanti crate: ognuno si compila e si testa da solo, i confini sono
controllati dal compilatore (un crate non può usare ciò che non dichiara), e
`ss-formats`, `ss-archive`, `ss-model` e `ss-cloud` si possono esportare
all'app Android con UniFFI senza portarsi dietro il resto.

Dipendenze consentite (le frecce vanno solo verso il basso):

```
apps/savestate-gui   apps/savestate-cli
          \              /
           ss-service
     /    |     |      \        \
ss-scheduler ss-engine ss-detect ss-cloud ss-updater
      \       |      \     |
       \  ss-handlers ss-sources ss-emulators
        \     |      /     |
       ss-archive  ss-formats  ss-platform
             \      |      /
           ss-store  ss-i18n
                \    /
               ss-model
```

## 3. Modello dati

### 3.1 Profilo

```rust
pub struct Profile {
    pub id: ProfileId,               // nuovo: UUID stabile (i nomi cambiano)
    pub name: String,                // nome visibile, unico
    pub backup_folder: FolderName,   // = backup_folder_name della 3.x, mai cambiato dopo la creazione
    pub kind: ProfileKind,
    pub overrides: Option<BackupOverrides>, // None = usa le globali (use_profile_overrides=false)
    pub auto_backup: AutoBackupConfig,
    pub icon: Option<IconRef>,
    pub source: Option<GameSource>,  // da dove viene: Steam appid, eseguibile, emulatore, launcher
    pub extra: serde_json::Map<String, Value>, // campi sconosciuti, riscritti uguali
}

pub enum ProfileKind {
    Files { paths: Vec<PathBuf> },
    Group { members: Vec<ProfileId>, settings: Option<GroupOverrides> },
    Emulator(EmulatorSave),
}

pub enum EmulatorSave {
    Pcsx2Memcard { card: PathBuf, save_dir: String },
    YmirBup { backup_ram: PathBuf, save_id: String },
    XemuTitle { hdd: PathBuf, title_id: TitleId },
    DuckStationCard { memcards_dir: PathBuf, card: String },
    Plain { emulator: EmulatorKey, paths: Vec<PathBuf> }, // tutti gli altri
}
```

- La migrazione dalla 3.x costruisce `EmulatorSave` dai campi che oggi
  vengono indovinati: `emulator == "PCSX2"` + `save_dir`, `emulator == "ymir"`
  + `saturn_save_id`, `emulator == "xemu"` + `title_id`/`id` + `hdd_path`, e
  per DuckStation il prefisso `DuckStation - ` del nome (solo una volta, alla
  migrazione; poi il nome non conta più).
- Gli alias `path`/`paths`, `title_id`/`id`, `steam_appid`/`appid` si leggono
  tutti e si scrive una forma sola.
- `member_of_group` sparisce: l'appartenenza si ricava da `Group.members`. Un
  profilo può stare in un solo gruppo (regola attuale, controllata alla
  validazione).

### 3.2 File di configurazione

| File 3.x | Nella 4.0 |
|---|---|
| `settings.json` | stesso file, `schema_version: 2`, campi sconosciuti conservati |
| `game_save_profiles.json` | stesso file e stesso involucro `{__metadata__, profiles}`, `version: 2` |
| `cloud_settings.json` | stesso file **senza password** (spostate nel portachiavi alla prima apertura) |
| `favorites_status.json`, `locked_backups.json`, `profile_notes.json`, `backup_notes.json` | letti alla migrazione e uniti in `library.json` (stato per profilo e per backup) |
| `.savestate_portable.json` | stesso puntatore |
| `google_drive_token.pickle` | non leggibile da Rust: nuovo accesso una volta (vedi piano §5) |

Prima della prima scrittura la 4.0 copia tutti i file 3.x in
`<config>/backup-v3/` con data e ora. Così si torna alla 3.x senza perdite.

### 3.3 Dove sta la configurazione (portable)

Una sola funzione, `ConfigLocation::resolve(&Env)`, con questi casi in ordine,
scritti e testati come tabella:

1. Argomento `--config-dir` (test e casi speciali).
2. Puntatore `.savestate_portable.json` accanto all'eseguibile (o accanto al
   file AppImage, variabile `APPIMAGE`) → `<backup>/.savestate`.
3. `settings.json` in AppData con `portable_config_only = true` → segue il
   puntatore.
4. AppData (`%LOCALAPPDATA%\SaveState`, `$XDG_DATA_HOME/SaveState`).

Il caso "`<BACKUP_BASE_DIR di default>/.savestate`" della 3.x va mantenuto solo
come lettura per la migrazione. Lo specchio in `<backup>/.savestate` lo scrive
un solo componente (`ss-store::Mirror`), con rotazione, solo dopo una scrittura
riuscita del file principale, e mai partendo da un file principale illeggibile.
Lo specchio non contiene segreti.

### 3.4 Formato dei backup (compatibile)

- Stesso percorso e nome: `<backup>/<backup_folder>/Backup_<backup_folder>_<AAAAMMGG_HHMMSS>.zip`.
- Stessa struttura interna: per una cartella `X` i file stanno sotto `X/...`;
  per un file singolo sotto `<cartella genitore>/<file>`; i gestori speciali
  come oggi (`<id>.bup`, `xemu_save.bin` + `xemu_save.json`, card `.mcd` alla
  radice per DuckStation).
- `savestate/manifest.json` con `schema: 2`: aggiunge `app: "SaveState 4.x"`,
  `handler` (generic, pcsx2, ymir, xemu, duckstation), elenco file con
  dimensione e SHA-256, `files_skipped` (deve essere vuoto per un backup
  riuscito). Lettore tollerante: accetta anche lo schema 1 e zip senza manifest.
- Scrittura: `Backup_..._.zip.tmp` → verifica (rilegge l'indice e i CRC) →
  rename. La rotazione considera solo zip completi e mai quello bloccato.
- Un file illeggibile durante il backup fa fallire il backup (oggi viene
  saltato in silenzio), salvo che l'utente abbia scelto di continuare.

## 4. Il motore di backup

```
AppService::backup(profile_id, trigger)
  └ engine::plan_backup(ctx, profile)        // funzione pura: legge, non scrive
       • risolve il gruppo → lista di profili membri
       • impostazioni effettive: gruppo > profilo > globali
       • sceglie il SaveHandler dal tipo (match sul ProfileKind)
       • controlli: percorsi esistenti, sorgente fuori dalla cartella backup
         (confronto per componenti del percorso, non per stringa), dimensione
         massima, spazio libero = stima + margine, xemu/ymir chiusi
       → BackupPlan { jobs, warnings } oppure PlanError
  └ engine::run_backup(plan, cancel, progress)
       • per ogni job: handler.backup() → zip temporaneo → verifica → rename
       • rotazione
       • evento BackupFinished { profile, archive, kept, deleted, trigger }
  └ ss-scheduler ascolta BackupFinished per l'eventuale upload cloud
```

La GUI mostra il `BackupPlan` (avvisi compresi) prima di eseguire quando serve
una conferma; la CLI e l'auto-backup eseguono direttamente. Così le regole sono
le stesse ovunque e sono testabili senza interfaccia.

```rust
pub trait SaveHandler {
    fn describe(&self) -> HandlerInfo;
    fn source_size(&self, ctx: &AppContext) -> Result<u64>;
    fn preflight(&self, ctx: &AppContext) -> Result<Vec<Warning>>; // es. "chiudi xemu"
    fn backup(&self, ctx: &AppContext, out: &mut ArchiveWriter, cancel: &CancelToken) -> Result<()>;
    fn restore(&self, ctx: &AppContext, archive: &ArchiveReader, cancel: &CancelToken) -> Result<RestoreReport>;
}
```

## 5. La pipeline di rilevamento (drag & drop ridisegnato)

Il drop diventa dati, non eventi GUI. La GUI raccoglie quello che il sistema
le dà (percorsi, testo, URL) e lo passa al nucleo:

```
DropPayload { files: Vec<PathBuf>, uris: Vec<String>, text: Option<String> }
   │
   ▼ 1. ss-sources::resolve(payload) → Vec<GameInput>
        .lnk → destinazione + argomenti + icona (+ stub launcher Anker)
        .url → steam://rungameid/<id> o URL di altri launcher
        .desktop / AppImage / eseguibile Linux
        cartella → eseguibili candidati dentro
        steam:// testuale → appid
   │
   ▼ 2. identify(input) → Identified
        Steam(appid) | Emulator(key, exe) | Launcher(Playnite|Heroic) |
        Minecraft | Game{ name, install_dir, exe } | Unsupported{ kind, name }
   │
   ▼ 3. locate(identified) → Vec<Candidate{ path, score, evidence, has_saves }>
        Emulator → adattatore → elenco giochi/salvataggi (eventuale passo extra:
                   scegli core RetroArch, sistema ares, cartella ROM melonDS...)
        Launcher → elenco giochi → per ogni gioco torna al passo 3
        Game/Steam → INI → manifest Ludusavi (se attivo) → euristiche → punteggio
   │
   ▼ GUI: finestra di scelta (singolo) o lista multi-profilo (più giochi)
```

- I passi extra degli emulatori (RetroArch: core → giochi; ares: sistema →
  gioco; melonDS/mGBA/Snes9x: cartella ROM) diventano un tipo
  `NeedsInput { question, options }` che la GUI mostra e poi richiama il nucleo
  con la risposta. Niente più flussi scritti dentro `dropEvent`.
- Ogni candidato porta la sua `evidence` (perché ha quel punteggio): la GUI può
  mostrarla in modalità sviluppatore e i test di parità la confrontano.
- Un solo motore di punteggio per Windows e Linux. Cambiano solo i "fornitori
  di posizioni" (Documents/Saved Games/AppData/LocalLow su Windows; XDG,
  Proton `compatdata`, Wine, Flatpak, Snap su Linux). Per arrivarci senza
  regressioni il piano porta prima i due motori così come sono e li unisce solo
  dopo, con i test di parità verdi (vedi piano, fase 3).
- Il lavoro gira su un pool di thread (rayon) con annullamento; più giochi in
  parallelo con un limite (oggi un thread Qt per file).
- Il rilevamento automatico di tutti i giochi installati (issue #71) diventa
  facile: si enumerano gli input da Steam/Heroic/Playnite/Epic/GOG e si passa
  ognuno dalla stessa pipeline.

## 6. Cloud

```rust
pub trait StorageProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    async fn connect(&self, secrets: &SecretStore) -> Result<()>;
    async fn list(&self) -> Result<Vec<RemoteFolder>>;          // cartelle profilo + file zip con dimensione/data/hash
    async fn upload(&self, folder: &FolderName, file: &Path, p: &dyn Progress, c: &CancelToken) -> Result<RemoteFile>;
    async fn download(&self, folder: &FolderName, file: &RemoteFile, dest: &Path, p: &dyn Progress, c: &CancelToken) -> Result<()>;
    async fn delete(&self, folder: &FolderName, file: Option<&RemoteFile>) -> Result<()>;
    async fn quota(&self) -> Result<Option<Quota>>;
}
```

- Google Drive implementa lo stesso trait degli altri (oggi no).
- `ss-cloud::sync::plan(local, remote, policy) -> SyncPlan` è una funzione
  pura: confronta gli elenchi e decide cosa caricare, scaricare, cancellare.
  Si testa con tabelle di casi senza rete. L'esecuzione del piano è separata.
- Il pannello cloud della GUI mostra stato e piani; non contiene logica.
- Il sync periodico, quello all'avvio e quello dopo l'auto-backup vivono in
  `ss-scheduler`, non nella GUI.
- Struttura remota identica alla 3.x (`SaveState_Backups/<cartella>/<zip>` o
  equivalente per provider), così 3.x, 4.0 e Android condividono lo stesso
  cloud.

## 7. Interfaccia grafica

### 7.1 Requisiti che decidono la scelta
1. Drop dal sistema di: file `.lnk`, `.url`, `.desktop`, eseguibili, cartelle,
   più file insieme, **e testo/URL `steam://`** (link trascinati come testo,
   come gestisce oggi la 3.x). Dalla libreria del client Steam non si può
   trascinare un gioco fuori dalla finestra: caso tolto dopo il prototipo
   della fase 0 (`03-piano-migrazione.md` §7.1).
2. Icona nel tray, avvio nascosto, notifiche (anche dal processo `--backup`).
3. Istanza singola che porta in primo piano la finestra.
4. Temi chiaro/scuro, animazioni (overlay, notifiche), aspetto curato.
5. Navigazione completa con controller (Steam Deck in modalità gioco).
6. Windows 10/11 e Linux (X11 e Wayland), AppImage; Flatpak dopo la 4.0.
7. Codice dell'interfaccia leggibile da chi non programma in Rust.

### 7.2 Candidati

| | Tauri 2 (webview) | Slint 1.x (nativo) | Qt/QML via cxx-qt |
|---|---|---|---|
| Drop file con percorso | sì (gestore nativo) | in arrivo: supporto file nel ramo winit 0.31, non ancora in una release stabile (dicembre 2026) | sì |
| Drop di testo/URL `steam://` | sì, con gestore HTML5 (`dragDropEnabled: false`) e su Windows i percorsi via WebView2 `postMessageWithAdditionalObjects` | no con winit: serve un drop target nativo scritto a mano | sì |
| Tray, notifiche, istanza singola, autostart, updater firmato | plugin ufficiali | tray dalla 1.17; il resto con crate separati | sì (Qt) |
| Aspetto e animazioni | massima libertà (CSS) | buono | buono (QML) |
| Linux | WebKitGTK: problemi noti con alcune GPU/Wayland, meglio in Flatpak | ottimo | ottimo |
| Peso | ~10 MB + WebView2 di sistema su Windows | ~10 MB | ~60 MB di DLL Qt |
| Lingua della UI | TypeScript + HTML/CSS | linguaggio `.slint` | QML |
| Rischio build | basso | basso | alto (Qt nella CI, ponte C++) |

### 7.3 Scelta
**Tauri 2 + React**, scelto da Matteo il 2026-12-12. È lo stesso stack di
Anker Launcher (analisi in `07-tauri-e-velocita.md`). Il prototipo della fase 0
deve comunque dimostrare il drop prima di scrivere le schermate. Motivi: copre con
plugin ufficiali tray, notifiche, istanza singola, autostart e updater con
firma; dà la libertà grafica per un'interfaccia migliore della 3.x; i JSON di
traduzione si usano direttamente nel frontend; l'interfaccia si può provare nel
browser con un backend finto, quindi Matteo vede le modifiche prima di
compilare. Il drop di `steam://` richiede il gestore ibrido descritto sopra: è
la prima cosa che il prototipo deve dimostrare su Windows e su Linux.

**Piano B: Slint**, se il prototipo Tauri fallisce su Linux (WebKitGTK) o sul
drop, e se nel frattempo il drop di file esterni è uscito in una release
stabile. Il drop di testo `steam://` andrebbe comunque scritto a mano
(IDropTarget su Windows).

**Qt via cxx-qt** resta l'ultima scelta: è quella con meno rischio sul drop ma
con il costo di build più alto e senza i vantaggi di peso del binario.

Qualunque sia la scelta, la GUI è sottile: chiama `ss-service`, quindi
cambiarla in futuro non tocca il nucleo.

### 7.4 Organizzazione del frontend (se Tauri)
- `apps/savestate-gui/src-tauri/`: comandi Tauri sottili che chiamano
  `ss-service` e inoltrano gli eventi.
- `apps/savestate-gui/ui/`: React + TypeScript (build Vite), primitive Radix UI
  per menu, select e finestre modali, icone `lucide-react`, componenti per
  schermata: Lista profili, Editor profilo, Impostazioni, Cloud, Gestione
  backup, Ripristino, Steam, Gruppi, Controller, Log.
- Traduzioni: `i18next` legge direttamente i `lang/*.json` attuali (chiave =
  testo inglese, con separatori di chiave disattivati); `tr()` del frontend è
  un wrapper sottile, così il flusso i18n resta quello di oggi.
- Temi con variabili CSS: i colori dei QSS attuali diventano token.
- Navigazione controller: un "focus manager" unico che riceve gli eventi del
  controller dal backend (crate `ss-controller`) e muove il focus; sostituisce le
  ~40 funzioni `_ctrl_*` di `MainWindow`.
- Notifiche: **restano personalizzate** (decisione di Matteo), con lo stesso
  contenuto della 3.x (icona del gioco, stato del cloud, conteggio dei backup
  mantenuti). Una piccola finestra Tauri senza bordi, trasparente e sempre in
  primo piano nell'angolo dello schermo; la pila la gestisce l'istanza
  principale. Il processo `--backup` manda la notifica all'istanza già aperta
  tramite il canale di istanza singola; se non ce n'è una, apre la sua finestra
  di notifica e aspetta che si chiuda. Niente più coordinamento tramite file.
  Su Wayland un'app non può mettere una finestra nell'angolo che vuole: lì si
  usano le notifiche native freedesktop.

## 8. Logging e diagnostica
- `tracing` con file di log a rotazione in `<config>/logs/` (oggi il log è
  solo in console e nella finestra) e vista log nella GUI.
- Filtro che maschera password, token, URL con credenziali.
- `savestate-cli doctor`: stampa versione, cartelle in uso, modalità portable,
  provider configurati (senza segreti), ultimi errori. Da allegare alle issue.

## 9. Sicurezza in sintesi
- Segreti nel portachiavi (`keyring`): Windows Credential Manager, Secret
  Service su Linux; se manca (alcune sessioni Linux minimali) chiedere ogni
  volta, non salvare in chiaro.
- Updater: verifica firma minisign dell'archivio con chiave pubblica nel
  binario; su Windows anche controllo della firma Authenticode di SignPath.
- Nessuna deserializzazione di formati eseguibili (`pickle`).
- Zip Slip, link simbolici e junction gestiti nel lettore di archivi (come la
  3.x, più test di fuzzing).
- Nessuna richiesta di rete senza azione o opzione esplicita dell'utente.
