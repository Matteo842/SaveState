# 05 — Build, firma, rilascio

## 1. Com'è oggi (`.github/workflows/build-and-sign.yml`)

1. `build-windows` (windows-latest): Python 3.13, Nuitka `--onefile` con
   metadati (company "SaveState[OSS]", product "SaveState", descrizione,
   versione, copyright, trademark), segreto Google incorporato
   (`CLIENT_SECRET_JSON`), upload dell'exe come artifact, firma con
   `signpath/github-action-submit-signing-request@v1` (progetto `SaveState`,
   policy `release-signing`, artifact configuration `zip-with-exe`), zip con
   `SaveState.exe` + `LICENSE` + `README.md`.
2. `build-linux` (ubuntu-22.04 per glibc 2.35): Nuitka `--standalone` dentro
   un AppImage, tarball `.tar.xz` e AppImage separato.
3. `create-release`: release in bozza con note generate.
4. Alla pubblicazione: `scan-virustotal` (badge nelle note) e `submit-winget`
   (komac, `Matteo842.SaveState`, URL dello zip Windows).

Problema principale: Nuitka onefile estrae `main.dll` in
`%TEMP%\SaveState` a ogni avvio; Defender la segnala (issue #44, #49) e
l'eccezione dell'utente si perde quando cambia la cartella. Con Rust
l'eseguibile è uno solo e non estrae niente.

## 2. Com'è con Rust

### 2.1 Un solo eseguibile
`SaveState.exe` contiene GUI e modalità riga di comando:
- senza argomenti → GUI;
- `--backup "profilo"` e `--minimized` → come oggi (scorciatoie, Playnite,
  Heroic, avvio con il sistema continuano a funzionare);
- `SaveState.exe cli <comando>` → comandi di `savestate-cli` (diagnostica,
  test, utenti esperti). Con il sottosistema Windows "GUI" il programma si
  aggancia alla console del terminale che lo ha lanciato
  (`AttachConsole(ATTACH_PARENT_PROCESS)`), così l'output si vede.

Motivo: un solo file PE da firmare, quindi la configurazione SignPath
`zip-with-exe` e il manifest WinGet restano validi così come sono.

Per sviluppo e CI esiste anche il binario separato `savestate-cli`, che non
viene distribuito.

### 2.2 Metadati dell'eseguibile
Le stesse informazioni di versione di oggi, inserite con `embed-resource` o
`tauri-winres` da `build.rs`: CompanyName `SaveState[OSS]`, ProductName
`SaveState`, FileDescription, FileVersion/ProductVersion numerici, copyright
GPL-3.0, trademark, icona `icon.ico`. Servono a SignPath, a SmartScreen e agli
antivirus: non cambiarli senza motivo.

### 2.3 Workflow nuovo (sostituisce quello Nuitka al passaggio)
```
rust-check (ogni push):  fmt, clippy -D warnings, nextest, cargo-deny, su windows-latest + ubuntu-22.04
release (workflow_dispatch con versione):
  build-windows   cargo build --release --locked → SaveState.exe
                  verifica che la versione in Cargo.toml = input
                  upload artifact → SignPath (stesse impostazioni di oggi) → zip
                  minisign dello zip (chiave in secrets.MINISIGN_KEY)
  build-linux     ubuntu-22.04 → AppImage (bundler Tauri o linuxdeploy) + tar.xz, minisign
  smoke-test      exe firmato: --version, cli doctor, backup/restore in sandbox; AppImage idem sotto xvfb
  create-release  bozza con SHA256SUMS e firme .minisig
on release published: scan-virustotal, submit-winget (invariati)
```
- `rust-toolchain.toml` fissa la versione del compilatore.
- Cache con `Swatinem/rust-cache`.
- Il segreto Google si incorpora in compilazione (`include_str!` di un file
  scritto dalla CI, oppure variabile d'ambiente letta da `build.rs`); mai nel
  repository (`cloud_utils/client_secret.json.example` resta come esempio).

## 3. SignPath

Cosa sappiamo dal workflow attuale: progetto `SaveState`, policy
`release-signing`, artifact configuration `zip-with-exe`, segreti
`SIGNPATH_API_TOKEN` e `SIGNPATH_ORGANIZATION_ID`, firma da GitHub Actions con
runner ospitati da GitHub (SignPath Foundation verifica l'origine della build).

Passi per la 4.0:
1. **Fase 0**: firmare una build di prova (il prototipo) dallo stesso
   repository con la stessa action, per verificare che la configurazione
   accetti un exe Rust.
2. Scrivere a SignPath Foundation prima della prima release 4.0: cambia il
   sistema di build (Nuitka → Cargo) ma non il repository, il nome, la licenza
   né il formato dell'artifact. Chiedere se serve aggiornare i dati del
   progetto.
3. Restare nello **stesso repository**: la verifica dell'origine è legata a
   esso. Un repository nuovo richiederebbe una nuova richiesta.
4. Non aggiungere altri file PE (DLL, secondo exe) senza aggiornare
   l'artifact configuration.
5. La sezione "Code Signing & Security" del README resta (è la policy di firma
   richiesta dal programma OSS).

## 4. WinGet e VirusTotal

- Lo zip mantiene nome (`SaveState_v<versione>_Win.zip`) e contenuto
  (`SaveState.exe`, `LICENSE`, `README.md` alla radice): `komac update` funziona
  senza modifiche al manifest.
- Il job VirusTotal estrae `SaveState.exe` dallo zip: invariato.
- Ci si aspetta un numero di rilevamenti molto più basso: niente estrazione in
  `%TEMP%`, niente runtime Python impacchettato.

## 5. Linux

- AppImage costruito su Ubuntu 22.04 (stesso motivo glibc di oggi).
- Se la GUI è Tauri, l'AppImage contiene WebKitGTK: provarlo su Mint, Fedora,
  Arch, Steam Deck (modalità desktop) già nel prototipo; impostare
  `WEBKIT_DISABLE_DMABUF_RENDERER=1` se serve per alcune GPU.
- **Flatpak** (issue #70): file `.desktop` e icona esistono già
  (`packaging/io.github.Matteo842.SaveState.desktop`,
  `io.github.Matteo842.SaveState.png`). Permessi necessari:
  `--filesystem=home` (i salvataggi sono ovunque), accesso a
  `~/.var/app` (emulatori Flatpak), `org.freedesktop.Notifications`,
  `org.freedesktop.secrets` (portachiavi). Limite noto: dentro Flatpak non si
  vedono i processi dell'host, quindi l'auto-backup "alla chiusura del gioco"
  non funziona senza `flatpak-spawn --host` (che Flathub di solito non
  accetta). Va scritto nella pagina dell'app.
- Il pacchetto Flathub vive in un repository separato sotto l'organizzazione
  Flathub; si prepara dopo la 4.0.

## 6. Updater

- Formato distribuito: zip portabile su Windows, AppImage su Linux. Il plugin
  updater di Tauri gestisce installer MSI/NSIS e AppImage, non lo zip
  portabile, quindi l'updater è nostro (`ss-updater`):
  1. legge l'ultima release da GitHub (solo se l'utente lo ha permesso);
  2. confronta la versione (stessa logica di `_compare_tags`, con test);
  3. scarica lo zip e il `.minisig`, verifica la firma con la chiave pubblica
     incorporata, su Windows controlla anche la firma Authenticode;
  4. sostituisce l'eseguibile con `self-replace` e riavvia.
- AppImage: stessa verifica, poi sostituzione del file `$APPIMAGE`.
- Flatpak e WinGet: l'updater interno si spegne e rimanda al gestore di
  pacchetti (come fa oggi `detect_install_type`).
- Velopack (usato da Anker Launcher) è stato valutato e scartato il
  2026-12-12: richiede un installer in AppData e più file da firmare con
  SignPath, e cambierebbe il manifest WinGet. Lo zip portatile resta.
- Dalla 3.x alla 4.0: la 3.x **non** si aggiorna da sola alla 4.0; mostra un
  avviso con il link. Il primo passaggio cambia la configurazione e deve essere
  una scelta dell'utente.

## 7. Firme e chiavi da preparare

| Cosa | Dove | Quando |
|---|---|---|
| Coppia di chiavi minisign | privata in `secrets.MINISIGN_KEY`, pubblica nel codice | fase 4 |
| Segreti SignPath | già presenti | — |
| `CLIENT_SECRET_JSON` | già presente | — |
| `WINGET_TOKEN`, `VIRUSTOTAL_API_KEY`, `MY_RELEASE_TOKEN` | già presenti | — |

## 8. Come si pubblica (dal 2026-12-25)

Il workflow è `.github/workflows/build-and-sign.yml`. Stesso file, stessi
nomi dei pacchetti e stesse impostazioni di SignPath della 3.x.

### Una volta sola: la chiave degli aggiornamenti

I comandi sono in `crates/ss-updater/README.md`. Servono due segreti,
`MINISIGN_KEY` e `MINISIGN_PASSWORD`, e una **variabile** (non segreta),
`MINISIGN_PUBLIC_KEY`, con la seconda riga del file `.pub`. Senza, il
workflow si ferma nei primi secondi: una versione senza la chiave pubblica
non potrebbe mai aggiornarsi da sola.

### Ogni volta

1. Versione nuova in tre file: `Cargo.toml` (`[workspace.package]`),
   `apps/savestate-gui/tauri.conf.json`, `apps/savestate-gui/package.json`.
   Solo numeri, `4.0.1`: le lettere della 3.x (`2.6b`) non sono ammesse da Cargo.
2. Note in `docs/release-notes/<versione>.md`. Se manca il file, GitHub fa
   l'elenco dei commit.
3. Prova: Actions, "Run workflow", versione, spunta **test_build**. Compila e
   avvia i due programmi; non firma con le chiavi vere e non pubblica.
4. Rilascio: la stessa cosa senza spunte. Alla fine c'è una **bozza**.
5. Si prova lo zip della bozza, poi si pubblica a mano. Partono VirusTotal e
   WinGet.

### Che cosa controlla da solo

Versione uguale nei tre file, tag nuovo, chiavi presenti, client Google
valido, proprietà dell'exe, firma Authenticode valida, finestra che si apre
su Windows e su Linux con una configurazione vuota, ogni `.minisig`
verificato con la chiave pubblica che è dentro il programma.

### Dalla 3.x alla 4.0

La 3.4 pubblicata **propone e installa la 4.0 da sola** se l'utente accetta:
il suo updater prende qualunque release stabile più nuova con uno zip
`*_Win.zip`. Al primo avvio la 4.0 copia le impostazioni in `backup-v3/` e lo
dice. Chi usa la 3.x dal codice (`python main.py`) riceverebbe i sorgenti
della 4.0 sopra i suoi: deve passare al programma pubblicato.
