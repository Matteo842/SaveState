# ss-cloud

**Cosa fa:** porta i backup di SaveState su un "cloud" e li riporta indietro.

- Un tratto comune, `StorageProvider` (`src/provider.rs`), per tutti i
  servizi: elenco delle cartelle e dei file, invio, download, cancellazione,
  spazio occupato e libero. Tutto bloccante: annullamento, avanzamento e
  limite di banda li gestisce l'esecutore, non il servizio.
- Servizi pronti: **WebDAV**, **FTP/FTPS**, **SMB** (cartella di rete:
  percorso UNC su Windows, `gio`/GVFS su Linux), **Git** (il `git` di
  sistema) e **Google Drive** (API Drive v3, accesso Google nel browser:
  vedi sotto) e **RomM** (dalla 4.1, server RomM 4.8.0 o più nuovo). Tutti
  con lo stesso tratto.
- Sul server la struttura è quella della 3.x: cartella radice
  `SaveState_Backups` (WebDAV, FTP, Git) o `SaveState Backups` (SMB e Google
  Drive), dentro una cartella per profilo con gli stessi nomi della 3.x.
  Un cloud già usato dalla 3.x si legge così com'è, e viceversa.
- RomM non ha cartelle libere: un salvataggio sta sempre sotto un gioco.
  Ogni cartella di backup è collegata all'ID di un gioco (`romm_links` in
  `cloud_settings.json`); quelle senza collegamento non si inviano, con
  codice `cloudNotLinked`. I nostri file hanno "emulatore" `savestate`: i
  salvataggi messi lì da altre app non si vedono e non si toccano. Se cambia
  il server i collegamenti si dimenticano, perché gli ID sono suoi. L'accesso
  è con un token ("Client API Tokens" in RomM, permessi `assets.read`,
  `assets.write` e `roms.read`), nel portachiavi come le password. Un gioco
  che non c'è si può creare: un file di testo nella cartella della console
  (permessi `platforms.read` e `roms.write`), che diventa un gioco quando
  RomM fa la scansione. La avviamo noi con `tasks.run` da RomM 5.4, se no
  l'utente. Provato solo con un RomM finto in locale.
- `cloud_settings.json` con le stesse chiavi della 3.x (`src/settings.rs`).
  **Nessuna password nel file né nel log**: le password vanno nel
  portachiavi del sistema (Gestione credenziali su Windows, Secret Service
  su Linux) tramite il tratto `SecretStore` (`src/secrets.rs`). Le password
  in chiaro lasciate dalla 3.x vengono spostate nel portachiavi e tolte dal
  file e dallo specchio `.savestate`; la copia `backup-v3/` le conserva per
  poter tornare alla 3.x.
- Sincronizzazione in due parti separate: un **pianificatore puro**
  (`src/sync/plan.rs`: cosa inviare, scaricare, cancellare, senza toccare
  niente) e un **esecutore** (`src/sync/execute.rs`) che fa il piano.
  Corretto il bug 22 della 3.x: con "Sincronizza tutti i profili" spento si
  sincronizzano solo i profili che hanno già una cartella nel cloud
  (`src/sync/select.rs`, scelta di Matteo).
- Collegamento di una cartella scaricata dal cloud a un profilo nuovo o
  esistente (`src/link.rs`, porting della 3.x).

Ogni scrittura sul server è atomica: il file va prima in `<file>.tmp` e poi
viene rinominato. Un invio interrotto non lascia un backup a metà. (RomM e
Google Drive registrano il file solo quando è arrivato tutto.)

**Stato:** fase 4, pezzi 1 e 2. Collegato a `ss-service` (`src/cloud.rs`) e
a `savestate-cli` (comando `cloud`). Manca la GUI (fase 5). Google Drive è
provato solo con un Google finto in locale: la prova con un account vero è
più sotto ("Prova a mano di Google Drive").

**Dipende da:** `ss-model`, `ss-store`, `ss-archive`, più le librerie
elencate sotto.

## Google Drive

- **Stessa struttura della 3.x**: cartella `SaveState Backups` (con lo
  spazio), una cartella per profilo, stessi nomi dei file. La cartella
  radice si cerca per nome in tutto il Drive (anche se l'utente l'ha
  spostata), come fa la 3.x; se manca si crea in cima. Un file con lo stesso
  nome viene aggiornato al suo posto (stesso ID del file), come nella 3.x.
- **Stesso permesso e stesso client della 3.x**: permesso `drive.file`
  (SaveState vede solo i file che ha creato lui, niente altro del Drive) e
  lo stesso client OAuth del progetto Google di SaveState. Con `drive.file`
  Google lega i file al progetto: se cambiasse il progetto o il permesso,
  la 4.0 non vedrebbe più i backup creati dalla 3.x (e viceversa). Il client
  ID non è scritto nel codice: arriva dal segreto della CI, quindi la build
  della 4.0 deve usare **lo stesso segreto `CLIENT_SECRET_JSON`** della 3.x.
  Anche l'app Android vede gli stessi file solo se usa un client dello
  stesso progetto Google (da controllare quando si fa la prova a mano).
- **Accesso**: la 4.0 apre una porta su `127.0.0.1` (porta libera a caso),
  il browser di sistema mostra la pagina di Google, Google rimanda il
  browser a `http://127.0.0.1:<porta>/`. Con **PKCE** (S256) e controllo
  dello `state`. Se il browser non riesce a tornare (alcuni Linux), si
  incolla l'indirizzo finale, come nella 3.x. Il crate restituisce solo
  l'indirizzo da aprire (`google::login::GoogleLogin`); il browser lo apre
  chi chiama (la CLI con il crate `open`, poi la GUI).
- **Token**: solo il "refresh token" va nel portachiavi del sistema
  (voce `SaveState` / `google_drive:<client ID>`), mai in un file né nel
  log. Il token di accesso (dura un'ora) resta solo in memoria. Il file
  `google_drive_token.pickle` della 3.x **non viene mai letto**: alla prima
  apertura della 4.0 con Google Drive attivo lo stato dice "accesso
  necessario" e si rifà l'accesso una volta (decisione di Matteo del
  2026-12-12). "Esci" (`cloud logout`) toglie il token dal portachiavi ma
  **non** revoca il permesso presso Google: revocarlo farebbe smettere di
  funzionare anche la 3.x sullo stesso PC con lo stesso account.
- **Client ID nella build**: la variabile d'ambiente
  `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON` deve contenere il testo di
  `client_secret.json` (quello che la CI scrive dal segreto
  `CLIENT_SECRET_JSON`) mentre si compila: viene incorporato nel programma,
  come la 3.x incorpora il file. Senza la variabile (build di sviluppo)
  Google Drive dice chiaramente "questa build non ha il client ID di
  Google" (`cloudNoGoogleClient`); tutto il resto funziona. Il workflow di
  rilascio (`build-and-sign.yml`) passa la variabile alla compilazione.
- **Invio**: "resumable upload" di Google, a pezzi di 1-8 MB (circa 20 pezzi
  per file, regola della 3.x). Google crea il file solo quando arriva
  l'ultimo byte, quindi un invio interrotto non lascia mai un backup a metà
  (niente `.tmp` necessario). Se la connessione cade, si chiede a Google
  quanti byte ha e si riparte da lì.
- **Riprova**: 408, 429, 5xx e i 403 di "troppe richieste" vengono riprovati
  con attesa crescente (1, 2, 4... fino a 32 secondi, con un po' di caso, come
  consiglia Google), rispettando `Retry-After`. Un 401 prende un nuovo token
  di accesso una volta. Un accesso revocato dà "accesso necessario"
  (`cloudLoginNeeded`).
- Prima IPv4 e poi IPv6 nella connessione a Google, come la 3.x (su reti con
  IPv6 rotto la 3.x sembrava bloccata per minuti).
- Limite di banda, avanzamento e annullamento: come gli altri servizi
  (li applica l'esecutore).

## Differenze volute dalla 3.x

Ogni differenza ha un test che si chiama `differs_from_3x_*`. Le principali:

- password nel portachiavi, mai nel JSON;
- FTPS controlla il certificato del server (nuova chiave `ftp_verify_ssl`,
  scelta di Matteo: una configurazione nuova controlla, un file 3.x senza la
  chiave parte senza controllo come prima);
- "Sincronizza tutti i profili" spento sincronizza solo i profili che hanno
  già una cartella nel cloud (bug 22: nella 3.x non cambiava niente; scelta
  di Matteo);
- WebDAV sceglie l'autenticazione (Basic o Digest) da quello che chiede il
  server;
- un invio fallito non fa partire la rotazione; un download rovinato non
  sostituisce il file locale; i backup bloccati restano nel cloud;
- la rotazione segue la data scritta nel nome del backup, non la data del
  file sul server;
- Git: un `pull` fallito ferma l'operazione, un `push` fallito viene
  segnalato, `origin` viene aggiunto anche se il remoto è impostato dopo.
- Google Drive: token nel portachiavi invece del file `pickle`; accesso con
  PKCE; se l'utente toglie la spunta al permesso Drive nella pagina di
  Google l'accesso fallisce subito con un messaggio chiaro (la 3.x falliva
  dopo); gli elenchi leggono tutte le pagine (la 3.x solo la prima: oltre
  100 backup o 100 profili il resto spariva); cartelle con lo stesso nome
  (due dispositivi che le creano insieme) si leggono come una sola; invio e
  download riprendono da dove si erano fermati; il download è controllato
  con l'MD5 di Google; i 403 "troppe richieste" vengono riprovati; un
  account senza limite di spazio non ha totale (la 3.x diceva 0 liberi).

## Come provarlo

```powershell
cd rust
$env:CARGO_TARGET_DIR = "target/ss-cloud"
cargo test -p ss-cloud
```

I test avviano server WebDAV e FTP/FTPS veri, ma solo dentro il processo
del test, su `127.0.0.1` e su una porta a caso (crate `ss-cloud-testkit`).
Per Google Drive c'è un **Google finto** (`ss-cloud-testkit`, `gdrive.rs`):
pagina di accesso, scambio del codice con controllo PKCE, rinnovo del
token, elenchi a pagine, invio a pezzi, download con `Range`, quota; i test
gli fanno anche cadere la connessione a metà, rispondere 401/429/5xx o
mandare un file rovinato. Non serve nessun account e nessun server esterno. I test di Git usano un
repository "remoto" in una cartella temporanea; servono `git` installato.

Test che partono solo se si imposta una variabile:

- `SS_CLOUD_TEST_GVFS_SHARE` (solo Linux): percorso `smb://server/condivisione`
  di una condivisione Samba di prova già montabile con `gio`. Senza la
  variabile il test viene saltato.

Confronto con la 3.x (serve Python con le dipendenze della 3.x):

```powershell
cargo xtask cloud-parity
```

Fa caricare lo stesso profilo dai servizi WebDAV, FTP e Google Drive della
3.x e della 4.0 verso server locali (per Drive due Google finti) e confronta
i file sul server (per Drive anche l'MD5); poi ognuna delle due versioni
elenca quello che ha caricato l'altra. Per Drive la 3.x usa il suo
`GoogleDriveManager` vero con `googleapiclient` e il documento dell'API che
la libreria ha già con sé, puntato al Google finto: nessun account, nessun
token, e ogni connessione verso un indirizzo non locale viene rifiutata.
Lavora solo in `target/cloud-parity/`, che cancella alla fine.

### Prova a mano di Google Drive (account Google di prova)

Da fare una volta, con un account Google **di prova** (non quello
personale) e il `client_secret.json` del progetto Google di SaveState
(quello della CI). Non usa `--sandbox` perché il token deve restare tra un
comando e l'altro: va nel Gestore credenziali di Windows come
`SaveState` / `google_drive:...` e il punto 7 lo toglie. Tutto il resto sta
in una cartella temporanea. Da PowerShell, nella cartella `rust`:

1. Compilare con il client:
   `$env:SAVESTATE_GOOGLE_CLIENT_SECRET_JSON = Get-Content <percorso>\client_secret.json -Raw`
   poi `cargo build -p savestate-cli`.
2. Preparare la cartella di prova (profilo `Demo` con un salvataggio):
   ```powershell
   $t = "$env:TEMP\ss-gdrive-test"; $cli = "target\debug\savestate-cli.exe"
   New-Item -ItemType Directory -Force "$t\config", "$t\saves\Demo" | Out-Null
   Set-Content "$t\saves\Demo\slot1.sav" "demo save"
   @{backup_base_dir="$t\backups"; check_free_space_enabled=$false} | ConvertTo-Json | Set-Content "$t\config\settings.json"
   @{__metadata__=@{version=1}; profiles=@{Demo=@{paths=@("$t\saves\Demo")}}} | ConvertTo-Json -Depth 5 | Set-Content "$t\config\game_save_profiles.json"
   ```
3. `& $cli --config-dir "$t\config" cloud configure google-drive`: si apre
   il browser, entrare con l'account di prova e consentire. Il comando
   finisce con "Signed in" e `Google Drive: signed in`.
4. `& $cli --config-dir "$t\config" backup Demo`, poi
   `& $cli --config-dir "$t\config" cloud upload`. Su drive.google.com
   (account di prova) deve esserci `SaveState Backups\Demo\Backup_Demo_....zip`.
5. `Remove-Item -Recurse "$t\backups\Demo"`, poi
   `& $cli --config-dir "$t\config" cloud download`: lo zip torna in
   `$t\backups\Demo`.
6. Facoltativo: aprire la 3.x collegata allo **stesso account**: deve
   vedere il profilo `Demo` caricato dalla 4.0 (prova che client e permesso
   sono gli stessi). Se c'è l'app Android, lo stesso.
7. `& $cli --config-dir "$t\config" cloud logout` (toglie il token dal
   Gestore credenziali), poi `Remove-Item -Recurse $t`.

## Perché queste librerie

| Libreria | Perché |
|---|---|
| `keyring-core` + `windows-native-keyring-store` / `zbus-secret-service-keyring-store` | Portachiavi del sistema. La nuova versione di `keyring` separa il nucleo dai "negozi" di ogni sistema: prendiamo solo quelli che servono. Su Linux parla con Secret Service via D-Bus in puro Rust (niente `libdbus`) |
| `ureq` | Client HTTP piccolo e bloccante, giusto per WebDAV. Non porta con sé un runtime asincrono come `reqwest` |
| `rustls` (provider `ring`) | TLS in puro Rust: niente OpenSSL da installare. `ring` al posto di `aws-lc-rs` perché quest'ultimo vuole CMake e NASM per compilare |
| `rustls-platform-verifier` | Controlla i certificati con l'archivio del sistema (Windows, Linux), come fa il browser |
| `suppaftp` | Client FTP/FTPS bloccante, con TLS tramite lo stesso `rustls` |
| `quick-xml` | Legge le risposte XML di WebDAV (`PROPFIND`) |
| `percent-encoding` | Nomi di file e cartelle negli indirizzi WebDAV |
| `md-5`, `sha2`, `base64` | Autenticazione Digest (RFC 7616) e Basic di WebDAV |
| `fs4` | Spazio libero di una cartella di rete (SMB) |
| `getrandom` | Numeri casuali del sistema per lo `state` e il verificatore PKCE dell'accesso Google. Puro Rust, già presente nel progetto tramite altre librerie |
| `jiff`, `serde`, `serde_json`, `thiserror`, `zip` | Già usati dal resto del progetto |

Solo nei test (`ss-cloud-testkit`, mai distribuito):

| Libreria | Perché |
|---|---|
| `dav-server` + `hyper` | Server WebDAV vero su una cartella temporanea |
| `libunftp` + `unftp-sbe-fs` | Server FTP/FTPS vero su una cartella temporanea |
| `rcgen` | Certificato autofirmato per le prove FTPS |
| `serde_json`, `md-5`, `sha2`, `percent-encoding` | Google finto: risposte JSON, MD5 dei file, controllo PKCE, indirizzi. Tutte già usate dal progetto. Il server del Google finto è scritto con la sola libreria standard (`std::net`) |
| `tokio`, `async-trait` | Servono a quei due server |

Per Google Drive non serve nessuna libreria nuova per HTTP e JSON: usa lo
stesso `ureq` con `rustls` di WebDAV (non `reqwest` come diceva il piano:
`reqwest` porterebbe un runtime asincrono intero per poche chiamate) e
`serde_json`. Il piano diceva anche `oauth2`: l'accesso di Google sono due
richieste e una piccola pagina locale, scritte qui per non avere un'altra
libreria grande. La preferenza IPv4 usa l'interfaccia `unversioned` di
`ureq` (il "resolver"): se una versione nuova di `ureq` la cambia, va
sistemata solo `src/google.rs`.

In `savestate-cli` c'è anche `rpassword`: legge la password dal terminale
senza mostrarla. E `open` (già nel progetto tramite Tauri): apre la pagina
di accesso Google nel browser di sistema. Le password non passano mai come argomento del comando
(resterebbero nella cronologia): si scrivono quando il programma le chiede
o arrivano da `--password-stdin`.

## File

| File | Contenuto |
|---|---|
| `src/provider.rs` | tratto `StorageProvider`, cartelle e file remoti, spazio |
| `src/factory.rs` | `provider_config` (impostazioni + password dal portachiavi) e `open_provider` |
| `src/kind.rs`, `src/names.rs` | tipi di servizio e nomi delle cartelle radice |
| `src/settings.rs` | lettura e scrittura di `cloud_settings.json`, spostamento delle password 3.x |
| `src/secrets.rs` | `SecretStore`: portachiavi vero e versione in memoria per i test |
| `src/transfer.rs` | esecuzione con annullamento, avanzamento e limite di banda |
| `src/sync/` | `plan.rs` pianificatore, `select.rs` scelta delle cartelle, `execute.rs` esecutore |
| `src/link.rs` | collegamento di una cartella del cloud a un profilo |
| `src/providers/webdav.rs`, `digest.rs` | WebDAV con Basic e Digest |
| `src/providers/gdrive.rs` | Google Drive: elenchi, invio a pezzi con ripresa, download con ripresa, quota |
| `src/google.rs`, `src/google/login.rs` | client OAuth incorporato, rinnovo del token, riprova; accesso nel browser con PKCE e indirizzo incollato |
| `src/providers/romm.rs` | RomM: salvataggi dei giochi collegati, invio con un modulo `multipart` |
| `src/providers/romm/games.rs` | la ricerca di un gioco nella libreria di RomM: cosa chiedere e in che ordine mostrarlo |
| `src/providers/romm/new_game.rs` | un gioco nuovo in RomM: il file segnaposto (`Nome.dummy`), la scansione, il gioco che compare |
| `src/providers/ftp.rs` | FTP e FTPS (passivo, attivo, IPv6) |
| `src/providers/smb.rs`, `folder.rs` | SMB: UNC su Windows, GVFS su Linux; cartella locale comune |
| `src/providers/git.rs`, `process.rs` | Git tramite il programma `git`, con tempi massimi |
| `src/providers/tls.rs` | scelta del controllo dei certificati |
| `src/providers/memory.rs` | servizio finto in memoria per i test del pianificatore |
