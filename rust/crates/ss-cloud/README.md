# ss-cloud

**Cosa fa:** porta i backup di SaveState su un "cloud" e li riporta indietro.

- Un tratto comune, `StorageProvider` (`src/provider.rs`), per tutti i
  servizi: elenco delle cartelle e dei file, invio, download, cancellazione,
  spazio occupato e libero. Tutto bloccante: annullamento, avanzamento e
  limite di banda li gestisce l'esecutore, non il servizio.
- Servizi pronti: **WebDAV**, **FTP/FTPS**, **SMB** (cartella di rete:
  percorso UNC su Windows, `gio`/GVFS su Linux) e **Git** (il `git` di
  sistema). Google Drive arriva nel pezzo 2 e userà lo stesso tratto.
- Sul server la struttura è quella della 3.x: cartella radice
  `SaveState_Backups` (WebDAV, FTP, Git) o `SaveState Backups` (SMB e Google
  Drive), dentro una cartella per profilo con gli stessi nomi della 3.x.
  Un cloud già usato dalla 3.x si legge così com'è, e viceversa.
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
viene rinominato. Un invio interrotto non lascia un backup a metà.

**Stato:** fase 4, pezzo 1. Collegato a `ss-service` (`src/cloud.rs`) e a
`savestate-cli` (comando `cloud`). Mancano Google Drive (pezzo 2) e la GUI.

**Dipende da:** `ss-model`, `ss-store`, `ss-archive`, più le librerie
elencate sotto.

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

## Come provarlo

```powershell
cd rust
$env:CARGO_TARGET_DIR = "target/ss-cloud"
cargo test -p ss-cloud
```

I test avviano server WebDAV e FTP/FTPS veri, ma solo dentro il processo
del test, su `127.0.0.1` e su una porta a caso (crate `ss-cloud-testkit`).
Non serve nessun account e nessun server esterno. I test di Git usano un
repository "remoto" in una cartella temporanea; servono `git` installato.

Test che partono solo se si imposta una variabile:

- `SS_CLOUD_TEST_GVFS_SHARE` (solo Linux): percorso `smb://server/condivisione`
  di una condivisione Samba di prova già montabile con `gio`. Senza la
  variabile il test viene saltato.

Confronto con la 3.x (serve Python con le dipendenze della 3.x):

```powershell
cargo xtask cloud-parity
```

Fa caricare lo stesso profilo dai servizi WebDAV e FTP della 3.x e della 4.0
verso server locali e confronta i file sul server. Lavora solo in
`rust/target/cloud-parity/`, che cancella alla fine, e rifiuta indirizzi che
non siano locali.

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
| `jiff`, `serde`, `serde_json`, `thiserror`, `zip` | Già usati dal resto del progetto |

Solo nei test (`ss-cloud-testkit`, mai distribuito):

| Libreria | Perché |
|---|---|
| `dav-server` + `hyper` | Server WebDAV vero su una cartella temporanea |
| `libunftp` + `unftp-sbe-fs` | Server FTP/FTPS vero su una cartella temporanea |
| `rcgen` | Certificato autofirmato per le prove FTPS |
| `tokio`, `async-trait` | Servono a quei due server |

In `savestate-cli` c'è anche `rpassword`: legge la password dal terminale
senza mostrarla. Le password non passano mai come argomento del comando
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
| `src/providers/ftp.rs` | FTP e FTPS (passivo, attivo, IPv6) |
| `src/providers/smb.rs`, `folder.rs` | SMB: UNC su Windows, GVFS su Linux; cartella locale comune |
| `src/providers/git.rs`, `process.rs` | Git tramite il programma `git`, con tempi massimi |
| `src/providers/tls.rs` | scelta del controllo dei certificati |
| `src/providers/memory.rs` | servizio finto in memoria per i test del pianificatore |
