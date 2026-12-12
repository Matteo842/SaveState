# ss-engine

**Cosa fa:** backup e ripristino. Qualunque sia il motivo (pulsante, Backup
All, gruppo, scorciatoia sul desktop, controller, auto-backup, riga di
comando) si passa sempre dalle stesse funzioni, quindi i controlli sono gli
stessi ovunque. Nella 3.x ogni punto di partenza aveva la sua copia dei
controlli, e non erano uguali.

Il lavoro è diviso in due passi:

1. **piano**: controlla tutto e non scrive niente. La GUI può mostrarlo
   (dimensioni, profili saltati e perché) prima di partire;
2. **esecuzione**: scrive gli zip, poi la rotazione.

Il ripristino funziona allo stesso modo: prima il piano con tutti i
controlli, poi l'esecuzione.

**Stato:** fase 1 fatta con il gestore Generic (cartelle e file normali). I
gestori degli emulatori (memory card PS2, RAM di backup Saturn, disco xemu)
arrivano nella fase 2: per ora quei profili vengono saltati con il motivo.

**Dipende da:** `ss-model`, `ss-store`, `ss-archive`, più `fs4` (spazio
libero sul disco), `jiff` (data e ora locali), `thiserror`. Nei test:
`tempfile`, `serde_json`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §4.

## File

| File | Contenuto |
|---|---|
| `src/context.rs` | `AppContext`: impostazioni, profili, backup bloccati, orologio e disco |
| `src/select.rs` | dai profili scelti ai profili con salvataggi (un gruppo vale per i suoi membri) |
| `src/handler.rs` | quale gestore usa un profilo (per ora solo Generic) |
| `src/checks.rs` | controlli comuni: cartella dei backup, spazio libero, percorsi mancanti |
| `src/backup.rs` | piano del backup, esecuzione, rotazione |
| `src/restore.rs` | elenco dei backup di un profilo, piano del ripristino, esecuzione |
| `src/error.rs` | gli errori, con i dati per costruire il messaggio (niente testo per l'utente) |
| `tests/backup.rs` | controlli, gruppi, rotazione, backup bloccati, annullamento, avanzamento |
| `tests/restore.rs` | ripristino di un profilo e di un gruppo, elenco, controlli |
| `tests/context.rs` | lettura di `locked_backups.json` accanto alle impostazioni |

## Il contesto

`AppContext` contiene tutto quello che il motore legge: impostazioni,
profili, backup bloccati (`locked_backups.json` della 3.x), l'orologio e lo
spazio libero sui dischi. Il programma vero usa l'orologio e i dischi del
computer; i test usano una cartella temporanea, un orologio fisso e un disco
finto. Così nessun test tocca i salvataggi o le cartelle vere.

## Backup

Si può chiedere il backup di uno o più profili insieme. Un gruppo vale per i
suoi membri, ognuno con le sue impostazioni (quelle del gruppo vincono se
attive, come nella 3.x). Un profilo scelto due volte (anche attraverso il suo
gruppo) si salva una volta sola.

Controlli per ogni profilo, in quest'ordine:

1. **gestore**: i profili degli emulatori speciali aspettano la fase 2;
2. **percorsi mancanti**: tutti elencati, non solo il primo;
3. **cartella dei backup**: nessun percorso dentro la cartella dei backup, e
   la cartella dei backup dentro nessun percorso;
4. **file illeggibili** trovati già nel piano (cartelle senza permessi);
5. **dimensione massima** (`max_source_size_mb` × 1024 × 1024, come la 3.x);
6. **spazio libero**, se il controllo è attivo: servono la dimensione dei
   salvataggi più 2 GB di margine (`MIN_FREE_SPACE_GB` della 3.x). Se la
   cartella del profilo non esiste ancora si misura la cartella più vicina
   che esiste.

Un profilo che non passa un controllo finisce tra i **saltati** con il
motivo; gli altri si salvano lo stesso, come fa la 3.x con Backup All.

Durante l'esecuzione:

- un backup che fallisce non ferma gli altri;
- **Annulla** ferma tutto: il backup in corso non lascia file e quelli dopo
  non partono;
- la rotazione parte solo dopo che lo zip è scritto e verificato, quindi un
  backup fallito o annullato non cancella mai un backup vecchio;
- il backup bloccato del profilo non si cancella mai;
- dopo il backup si cancellano i `.zip.tmp` lasciati da un crash (più vecchi
  di un'ora);
- l'avanzamento è quello di tutto il piano, non del singolo profilo.

## Ripristino

- **Elenco**: i backup di un profilo, dal più recente, con il segno su quello
  bloccato.
- **Un profilo da uno zip**: le destinazioni sono i percorsi del profilo. Ai
  controlli di `ss-archive` se ne aggiunge uno: nessuna destinazione dentro
  la cartella dei backup e nessuna che la contenga, perché sostituire quella
  cartella cancellerebbe i backup. Se lo zip è stato fatto da un profilo con
  un altro nome arriva un avviso (come nella 3.x).
- **Gruppo**: per ogni membro scelto si ripristina il suo backup più
  recente, come fa la 3.x dopo la scelta dei membri. Un membro senza backup
  viene saltato con il motivo.

## Differenze volute dalla 3.x

Ognuna ha un test con il nome che inizia per `differs_from_3x_`.

- **Stessi controlli per tutti.** Nella 3.x il controllo "sorgente dentro la
  cartella dei backup" c'era solo nel pulsante Backup, e lo spazio libero
  era diverso tra pulsante (2 GB) e backup silenzioso (dimensione + 2 GB).
  Qui tutti passano dallo stesso piano, con dimensione + 2 GB.
- **Confronto per pezzi del percorso.** La 3.x confrontava il testo:
  `D:\Backup2\...` risultava dentro `D:\Backup`. Qui no.
- **Cartella dei backup dentro un percorso salvato.** Un profilo che punta a
  `D:\` con i backup in `D:\Backup` metterebbe i backup dentro i backup. La
  3.x non lo controllava; qui il profilo viene saltato.
- **Percorso mancante.** Il pulsante Backup della 3.x toglieva in silenzio i
  percorsi che non esistono e salvava il resto; quel backup parziale poi
  contava nella rotazione e poteva spingere fuori uno completo. Qui il
  profilo si ferma ed elenca i percorsi mancanti; l'utente può scegliere di
  continuare senza (opzione `MissingPaths::Skip`).
- **`locked_backups.json` rovinato.** La 3.x lo leggeva come "nessun backup
  bloccato" e la rotazione poteva cancellare il backup bloccato. Qui la
  rotazione non parte finché il file non si legge di nuovo.

## Comandi

```powershell
cd rust
cargo test -p ss-engine
cargo clippy -p ss-engine --all-targets -- -D warnings
```
