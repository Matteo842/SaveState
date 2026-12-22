# 04 — Librerie, emulatori, launcher, cloud

Le versioni esatte dei crate si fissano in fase 0 (`Cargo.lock` nel repo,
`cargo-deny` controlla licenze e vulnerabilità). Licenza dell'app: GPLv3, quindi
vanno bene crate MIT, Apache-2.0, BSD, Zlib, MPL-2.0, LGPL, GPL.

## 1. Crate per area

| Area | Crate | Sostituisce (Python) | Note |
|---|---|---|---|
| Errori | `thiserror` (librerie), `anyhow` (app) | eccezioni generiche | errori con tipo nei crate |
| Serializzazione | `serde`, `serde_json`, `toml` | `json` | `#[serde(flatten)]` per conservare i campi sconosciuti |
| INI dei giochi | `configparser` (imita il configparser di Python) o `rust-ini` | `configparser` | serve tolleranza: commenti `#`/`;`, valori senza `=` |
| Codifiche | `encoding_rs` | prova utf-8 → cp1252 → latin-1 | stesso ordine di oggi |
| XML | `quick-xml` | `xml.etree` | Cemu `meta.xml`, xbased |
| VDF Steam | `keyvalues-parser`, `steamlocate` | `vdf` | `libraryfolders.vdf`, `appmanifest_*.acf`, `loginusers.vdf` |
| Windows | `windows` (COM `IShellLinkW`, `SHGetKnownFolderPath`), `winreg` | `pywin32`, `winshell`, `winreg` | cartelle note: Documents (anche reindirizzata su OneDrive), Saved Games, LocalLow |
| Lettura `.lnk` | `lnk` oppure COM `IShellLinkW::GetPath` | `winshell` | COM è più affidabile con variabili d'ambiente e scorciatoie MSI |
| Linux desktop | `freedesktop-desktop-entry`, `zbus` | parser a mano, `dbus-send` | `.desktop`, FileManager1, attivazione |
| Percorsi | `directories`, `dunce`, `path-clean` | `os.path` | `dunce` toglie il prefisso `\\?\` |
| Scansione cartelle | `walkdir`, `rayon` | `os.walk` | parallelismo con limite |
| Somiglianza nomi | `rapidfuzz` + funzioni nostre per `partial_ratio`/`token_*` | `thefuzz` | **punteggi identici a thefuzz**: li usano `save_path_finder.py` e `save_path_finder_linux.py`, che si portano 1 a 1; vettori di test generati dal Python |
| Regex | `regex` | `re` | |
| Zip | `zip` (backend deflate `flate2`/`zlib-rs`) | `zipfile` | livelli 6/9/stored come oggi, orari DOS in ora locale |
| Hash | `sha2`, `md-5`, `crc32fast` | `hashlib` | MD5 per confronto con Google Drive |
| Date | `jiff` (o `chrono`) | `datetime` | nome archivio in ora locale `AAAAMMGG_HHMMSS` |
| Async e rete | `tokio`, `reqwest` (rustls), `url` | `requests`, `httplib2` | |
| OAuth | `oauth2` | `google-auth-oauthlib` | loopback su 127.0.0.1 come oggi, PKCE |
| FTP/FTPS | `suppaftp` | `ftplib` | modalità passiva, TLS esplicito |
| WebDAV | client piccolo nostro su `reqwest` + `quick-xml` + `digest_auth` | `requests` | PROPFIND/PUT/GET/DELETE/MKCOL |
| SMB | percorsi UNC (`std::fs`) + `WNetAddConnection2W` su Windows; `gio mount` su Linux | idem | come la 3.x; crate SMB puro in futuro |
| Git | CLI `git` di sistema | idem | come la 3.x |
| Portachiavi | `keyring` | (assente) | Credential Manager / Secret Service |
| Processi | `sysinfo` | `psutil` | uso GPU per PID su Windows via PDH (`windows`) come oggi |
| Osservatore file | `notify` + `notify-debouncer-full` | polling mtime | per "a modifica" e per il controllo quiete |
| Controller | `rusty-xinput` su Windows, `gilrs` su Linux (crate `ss-controller`) | XInput via `ctypes`, SDL2 | `gilrs` su Windows legge solo con la finestra davanti, o guarda ogni 10 ms senza potersi fermare (`ss-controller/README.md`); Steam Deck tramite Steam Input |
| Icone | `pelite` (risorse PE), `ico`, `image` | `icoextract`, Pillow | |
| Lock tra processi | `fs4` | (assente) | GUI e `--backup` sulla stessa cartella profilo |
| Notifiche | finestra Tauri personalizzata (vedi `02-architettura-rust.md` §7.4); ripiego nativo con `tauri-plugin-notification`, nella CLI `tauri-winrt-notification` (Windows) e `notify-rust` (Linux) | Qt, `notify-py` | ripiego nativo su Wayland; su Windows i toast nativi di un'app non installata richiedono un AppUserModelID registrato (scorciatoia nel menu Start) |
| Avvio con il sistema | `tauri-plugin-autostart` o `auto-launch` | `autostart_utils.py` | chiave Run / `~/.config/autostart` |
| Istanza singola | `tauri-plugin-single-instance` | QSharedMemory + socket + lock | |
| Updater | `minisign-verify`, `self-replace` | `update_manager.py` | distribuzione zip portabile, quindi updater nostro |
| Log | `tracing`, `tracing-subscriber`, `tracing-appender` | `logging` | file a rotazione |
| CLI | `clap` | `argparse` | |
| NBT Minecraft | `fastnbt` + `flate2` | `nbtlib` | nome mondo da `level.dat` |
| YAML (manifest Ludusavi) | parser YAML mantenuto, da scegliere in fase 0 | `yaml` (suite fake games) | `serde_yaml` è deprecato |
| Dati incorporati | `zstd` + `include_bytes!` | `.pkl` con XOR | vedi §5 |
| Test | `tempfile`, `assert_fs`, `assert_cmd`, `insta`, `proptest`, `wiremock`, `cargo-nextest`, `cargo-llvm-cov`, `cargo-fuzz` | `pytest` | vedi `06-strategia-test.md` |

## 2. Emulatori

Ordine di riconoscimento e parola chiave identici a
`emulator_utils/emulator_manager.py` (Lichii ed Eglantine prima di Eden; il
percorso deve **iniziare** con la parola chiave). Difficoltà del port:
S piccola, M media, L grande, XL molto grande.

Decisioni di Matteo (2026-12-13):
- Gli emulatori si portano **una sessione per emulatore**, dopo la memory card
  PS2 e xemu.
- **melonDS non si porta: si riprogetta da zero.** È il codice peggiore della
  3.x e blocca il PC per diversi secondi durante la ricerca. La 4.0 non deve
  riprodurre il suo comportamento; prima di scriverlo si decide con Matteo
  come deve funzionare.

| Chiave | Nome | Cosa legge l'adattatore | Gestore speciale | Diff. |
|---|---|---|---|---|
| `rpcs3` | RPCS3 | `dev_hdd0/home/<utente>/savedata`, titoli da `PARAM.SFO` | — | S |
| `yuzu`, `citron` | Yuzu, Citron | `nand/user/save/<utente>/<titleid>`, NAND personalizzata in config, `control.nacp`, mappa titoli Switch | — | M |
| `eden`, `lichii`, `eglantine` | Eden e fork | come Yuzu, cartelle dati proprie con ritorno a Yuzu | — | M |
| `ppsspp` | PPSSPP | `memstick/PSP/SAVEDATA`, `PARAM.SFO` | — | S |
| `citra`, `azahar` | Citra, Azahar | `sdmc/Nintendo 3DS/...`, mappa titoli 3DS | — | S |
| `ryujinx` | Ryujinx | `bis/user/save`, metadati `imkvdb`, mappa titoli, `portable.ini` | — | M |
| `dolphin` | Dolphin | cartella User (Documents, registro, portable), GCI GameCube, dati Wii, `banner.bin`, savestate collegati | — | M |
| `duckstation` | DuckStation | cartella `memcards`, una card per gioco | DuckStationCard | S |
| `mgba` | mGBA | cartella salvataggi da config o accanto alle ROM | — | S |
| `snes9x` | Snes9x | cartelle Saves, `.srm` | — | S |
| `desmume` | DeSmuME | cartella Battery | — | S |
| `melonds` | melonDS | config, cartelle ROM probabili, `.sav` accanto alla ROM, ricerca asincrona; **da riprogettare, non da portare** (blocca il PC per secondi) | — (chiede cartella ROM) | M |
| `cemu` | Cemu | `mlc01/usr/save/...`, nomi da `meta.xml`/`title.txt` | — | S |
| `flycast` | Flycast | cartella dati, dump VMU con titoli (port di vmu-tools) | — | M |
| `shadps4` | shadPS4 | `savedata/<utente>/<CUSA>`, mappa titoli PS4 | — | S |
| `sameboy` | SameBoy | preferenze con percorsi ROM, `.sav` | — (chiede cartella) | M |
| `xenia` | Xenia | `content/<profilo>/<titleid>`, mappa titoli 360 | — | S |
| `pcsx2` | PCSX2 | memory card `.ps2` lette con ps2mc per elencare i giochi | Pcsx2Memcard | L |
| `gopher64` | Gopher64 | cartella salvataggi N64 | — | S |
| `vita3k` | Vita3K | `ux0/user/00/savedata`, `param.sfo` Vita | — | S |
| `mednafen`, `mednaffe` | Mednafen | `mednafen.cfg` → `filesys.path_sav` | — | S |
| `ymir` | Ymir | `bup-int.bin`/`bup-ext*`, elenco salvataggi Saturn | YmirBup | M |
| `ares` | ares | `settings.bml` → cartella Saves, scelta del sistema | — (due passi) | M |
| `retroarch` | RetroArch | `retroarch.cfg`, elenco core, sottocartelle per core | — (due passi) | M |
| `xemu` | xemu | `xemu.toml` → HDD QCOW2, titoli su FATX | XemuTitle | XL |
| `xbased` | xbased | cartella dati, opzione HDD, UDATA, nomi titoli | — | M |
| `kyty` | KytyPS5 | savedata, `param.json`/`param.bin`, cartelle giochi da ini | — | M |

Più l'elenco degli emulatori **noti ma non supportati** (avviso all'utente),
da copiare in `data/emulators.toml`.

Contratto unico per gli adattatori (oggi i tipi di ritorno sono diversi):

```rust
pub trait EmulatorAdapter {
    fn key(&self) -> EmulatorKey;
    fn display_name(&self) -> &str;
    fn find(&self, exe: Option<&Path>, ctx: &AppContext) -> Result<EmulatorScan>;
}
pub enum EmulatorScan {
    Profiles(Vec<EmulatorProfile>),           // nome, percorsi, EmulatorSave, icona
    NeedsInput(InputRequest),                 // core RetroArch, sistema ares, cartella ROM...
    NotConfigured { hint: HintKey },          // es. cartella salvataggi ares non impostata
}
```

## 3. Launcher e altre sorgenti

| Sorgente | Cosa fa | Note per il port |
|---|---|---|
| Steam | percorso Steam (registro / `~/.steam`), librerie, giochi installati, utenti e `userdata`, stato Steam Cloud (API store con cache) | richieste di rete solo su azione dell'utente |
| Heroic | librerie sideload, Legendary (Epic), GOG, Nile (Amazon); Flatpak e nativo | JSON, semplice |
| Playnite | database LiteDB (parser BSON a mano), avviso se il database è bloccato | portare il parser esistente con le sue fixture |
| Minecraft | mondi vanilla e istanze Prism Launcher | `fastnbt` |
| Scorciatoie stub (Anker) | risale all'eseguibile vero dalla libreria del launcher | `common/shortcut_utils.py:151` |
| Launcher non supportati | GOG Galaxy, Epic, Ubisoft, EA, Amazon, Rockstar, Battle.net, Lutris, itch, IndieGala | avviso; in futuro sorgenti vere (issue #71) |

## 4. Provider cloud

La struttura remota resta identica, compresi i nomi diversi della cartella
principale (da non "sistemare", altrimenti la 4.0 non vede i backup della 3.x):

| Provider | Cartella principale | Accesso | Implementazione Rust | Server di test in CI |
|---|---|---|---|---|
| Google Drive | `SaveState Backups` | OAuth loopback, token nel portachiavi | `reqwest` + API Drive v3 (list, upload resumable, download, delete, about) | `wiremock` + test manuale con account di prova |
| WebDAV | `SaveState_Backups` | utente/password (basic o digest), verifica SSL opzionale | client nostro | `rclone serve webdav` o server Rust leggero |
| FTP/FTPS | `SaveState_Backups` | utente/password, passivo, TLS | `suppaftp` | `unftp` o container pure-ftpd |
| SMB/NAS | `SaveState Backups` | utente corrente o credenziali | UNC / `gio mount` | container Samba sul runner Linux |
| Git | `SaveState_Backups` | credenziali di git | CLI `git` | repository bare locale |

- Il client OAuth Google resta lo stesso progetto Google (stesso client ID,
  stessa verifica del dominio in `docs/google199856043abfffd4.html`); il
  segreto arriva dalla CI come oggi (`CLIENT_SECRET_JSON`) e viene incorporato
  in compilazione.
- Limite di banda, limite di spazio e di numero dei backup nel cloud:
  stessi parametri di `cloud_settings.json`.
- Candidato futuro: RomM come provider (issue #68), facile con il trait unico.

## 5. Dati incorporati

- Mappe titoli (`citra_titles_map.pkl` 3.512 voci, `switch_game_map.pkl`
  24.742, `ps4_game_map.pkl` 2.915, `xenia_title_map.pkl` 2.722): sono
  dizionari pickle con valori XOR (`emulator_utils/obfuscation_utils.py`).
  Uno script `xtask convert-title-maps` li decodifica una volta, li salva come
  TSV ordinato in `rust/data/titles/` (leggibile e confrontabile nei diff) e la
  build li comprime con zstd dentro il binario. Test: ogni chiave della 3.x dà
  lo stesso titolo nella 4.0.
- Liste di `config.py` (publisher, estensioni, nomi file, cartelle vietate,
  blacklist processi, pesi) → `rust/data/*.toml` con test di validità. Le
  definizioni doppie di oggi vanno risolte scegliendo quella effettivamente
  usata dalla 3.x (per `SIMILARITY_IGNORE_WORDS` è la seconda, `config.py:816`).
- Manifest Ludusavi: i dati vengono da PCGamingWiki (licenza CC BY-NC-SA).
  Scaricarlo su richiesta come fa Ludusavi, non incorporarlo nel binario, e
  citarne la fonte. Da verificare la compatibilità della licenza prima di
  usarlo.
