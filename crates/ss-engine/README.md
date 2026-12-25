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

**Stato:** fase 1 fatta con il gestore Generic (cartelle e file normali).
Fase 2: gestore della memory card PS2 fatto (`src/pcsx2.rs`, card in
`ss-ps2mc`) e gestore del disco xemu fatto (`src/xemu.rs`, disco in
`ss-xemu`) e gestore della RAM di backup Saturn di Ymir fatto
(`src/ymir.rs`, formato in `ss-saturn-bup`).

**Dipende da:** `ss-model`, `ss-store`, `ss-archive`, `ss-ps2mc`, `ss-xemu`, `ss-saturn-bup`, più `fs4`
(spazio libero sul disco), `jiff` (data e ora locali), `zip` e `sha2`
(lettura dei backup PCSX2), `serde_json`, `thiserror`. Nei test: `tempfile`,
`flate2` (apre i dischi xemu di prova).

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §4.

## File

| File | Contenuto |
|---|---|
| `src/context.rs` | `AppContext`: impostazioni, profili, backup bloccati, orologio e disco |
| `src/select.rs` | dai profili scelti ai profili con salvataggi (un gruppo vale per i suoi membri) |
| `src/handler.rs` | quale gestore usa un profilo (Generic, memory card PCSX2, disco xemu o RAM di backup Saturn) |
| `src/pcsx2.rs` | gestore della memory card PCSX2: backup e ripristino di una sola cartella di salvataggio |
| `src/xemu.rs` | gestore del disco xemu: backup e ripristino di un solo gioco (Title ID) |
| `src/ymir.rs` | gestore di Ymir: backup e ripristino di un solo salvataggio della RAM di backup Saturn |
| `src/checks.rs` | controlli comuni: cartella dei backup, spazio libero, percorsi mancanti |
| `src/backup.rs` | piano del backup, esecuzione, rotazione |
| `src/restore.rs` | elenco dei backup di un profilo, piano del ripristino, esecuzione |
| `src/loose.rs` | ripristino di uno zip senza profilo, dai percorsi del suo manifest |
| `src/error.rs` | gli errori, con i dati per costruire il messaggio (niente testo per l'utente) |
| `tests/backup.rs` | controlli, gruppi, rotazione, backup bloccati, annullamento, avanzamento |
| `tests/restore.rs` | ripristino di un profilo e di un gruppo, elenco, controlli |
| `tests/loose.rs` | ripristino di uno zip senza profilo e i suoi rifiuti |
| `tests/context.rs` | lettura di `locked_backups.json` accanto alle impostazioni |
| `tests/pcsx2.rs` | memory card PCSX2: ogni punto di partenza, zip della 3.x, card piena o rovinata |
| `tests/xemu.rs` | disco xemu: ogni punto di partenza, zip della 3.x, gioco sbagliato, disco in sola lettura, ripristino fallito |
| `tests/ymir.rs` | Ymir: ogni punto di partenza, zip della 3.x e della 4.0 nei due sensi, salvataggio sbagliato, RAM piena o rovinata |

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

1. **gestore**: Generic, o quello dell'emulatore (PCSX2, xemu, Ymir);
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
- **Uno zip senza profilo** (`plan_loose_restore`, fase 4): torna nei
  percorsi scritti nel suo `savestate/manifest.json` (3.x
  `_handle_standalone_zip_restore`), con gli stessi controlli (niente dentro
  la cartella dei backup). Rifiutato, con il motivo in
  `LooseArchiveError`, se manca il manifest o non ha percorsi, se viene da un
  altro sistema o ha percorsi relativi (test
  `differs_from_3x_a_zip_from_another_system_is_refused`: la 3.x scriveva un
  percorso Windows su Linux come cartella con un nome strano), o se è il
  backup di un emulatore (test
  `differs_from_3x_an_emulator_backup_needs_its_profile`: serve il gestore
  del profilo, la 3.x lo ripristinava come cartelle normali).

## Disco xemu

- **Backup:** lo zip contiene `xemu_save.bin` (formato XBSV) e
  `xemu_save.json`, come la 3.x: la 3.x ripristina i backup della 4.0 e il
  contrario. Il disco viene solo letto.
- **Ripristino:** scrive nel disco solo il gioco del profilo, poi rilegge
  tutto; se qualcosa va storto il disco torna com'era (il lavoro lo fa
  `ss-xemu`). Un backup di un altro gioco viene rifiutato.
- **xemu aperto:** xemu tiene il disco aperto e lo riscrive, quindi il
  ripristino viene rifiutato (`XemuError::Running`), anche se xemu si apre
  tra la conferma e la scrittura. Chi usa il crate dice quali programmi
  girano (tratto `Programs` in `src/context.rs`; `ss-service` usa l'elenco
  dei processi). Se l'elenco non si legge, il ripristino non si blocca. Un
  xemu con l'eseguibile rinominato non si riconosce.
- **Backup con xemu aperto:** si fa (test
  `differs_from_3x_a_running_xemu_does_not_stop_the_backup`; la 3.x
  rifiutava). Il disco viene solo letto. Se xemu sta scrivendo proprio in
  quel momento, il backup può contenere un salvataggio a metà: il prossimo
  lo corregge.
- **Prima del ripristino:** `xemu_disk` dice quale disco usa un profilo e
  se si può usare adesso (c'è, xemu è chiuso, si può scrivere, contiene la
  partizione dei salvataggi). Non scrive niente. `plan_restore` fa lo
  stesso controllo.
- **Dimensione massima:** si misura quello che finisce nello zip (il file
  XBSV), non il disco intero. La 3.x per xemu saltava questo controllo.

## RAM di backup Saturn (Ymir)

- **Backup:** lo zip contiene `<salvataggio>.bup` (formato "Vmem", quello
  che esporta Ymir), come la 3.x: stessi byte del file della 3.x. La 3.x
  ripristina i backup della 4.0 e il contrario (provato con la 3.x vera da
  `cargo xtask parity-bup`). Il file `bup-int.bin` viene solo letto.
- **Ripristino:** il salvataggio viene scritto nella RAM in memoria,
  riletto e controllato (gli altri salvataggi e ogni byte fuori dai suoi
  blocchi uguali a prima), poi il file nuovo sostituisce il vecchio in un
  colpo solo. Se manca spazio, o la RAM ha salvataggi rovinati, il
  ripristino viene rifiutato prima di chiedere e il file non cambia.
- **Backup di un altro salvataggio:** rifiutato (la 3.x importava il primo
  `.bup` dello zip, qualunque fosse).
- **Zip con il file intero** (profilo salvato come file normali): si prende
  solo il salvataggio del profilo, gli altri restano come sono adesso.
- **Ymir aperto:** Ymir tiene il file aperto e lo scrive mentre si gioca;
  va chiuso prima del ripristino. La 3.x non lo controlla; su Windows la
  sostituzione finale fallisce e il file resta com'era.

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
- **Due backup nello stesso secondo.** Il nome ha la data al secondo
  (`Backup_<cartella>_<AAAAMMGG_HHMMSS>.zip`): la 3.x scriveva il secondo
  zip sopra il primo. Qui il nome passa al primo secondo libero (fino a 60
  secondi dopo), così restano tutti e due e il formato del nome non cambia.
- **`locked_backups.json` rovinato.** La 3.x lo leggeva come "nessun backup
  bloccato" e la rotazione poteva cancellare il backup bloccato. Qui la
  rotazione non parte finché il file non si legge di nuovo.
- **Memory card PCSX2, una sola cartella da ogni punto di partenza.** Nella
  3.x solo il pulsante Backup salvava la cartella del gioco; Backup All,
  gruppi, scorciatoie, controller e auto-backup copiavano la card intera, e
  il ripristino di gruppo saltava questi profili. Qui tutti salvano e
  ripristinano solo la cartella del profilo.
- **Zip della 3.x con la card intera.** Ripristinati in un profilo PCSX2,
  la 3.x falliva (o metteva il file `.ps2` dentro la cartella del gioco).
  Qui si prende la cartella del profilo dalla card dentro lo zip; gli altri
  salvataggi sulla card restano come sono adesso.
- **Card piena.** Il ripristino viene provato in memoria prima di chiedere:
  se il salvataggio non ci sta, il profilo si ferma e la card non cambia (la
  3.x scriveva un file troncato e diceva "riuscito").
- **Ymir, salvataggio di un altro gioco nello zip.** La 3.x lo importava
  nella RAM del profilo; qui il ripristino viene rifiutato. Le differenze
  del formato (la 3.x che scrive sopra gli altri salvataggi, i commenti
  giapponesi, le RAM "interleaved") sono in `ss-saturn-bup`.

## Comandi

```powershell
cd rust
cargo test -p ss-engine
cargo clippy -p ss-engine --all-targets -- -D warnings
```
