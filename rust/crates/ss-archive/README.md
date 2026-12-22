# ss-archive

**Cosa fa:** il formato dei backup.

- Crea gli zip: prima `Backup_..._.zip.tmp`, poi verifica, poi rinomina.
- Scrive e legge `savestate/manifest.json`.
- Elenca i backup di un profilo.
- Applica la rotazione, senza mai toccare il backup bloccato.
- Ripristina un backup: prima controlla tutto, poi estrae accanto ai
  salvataggi, poi scambia; se lo scambio fallisce rimette tutto com'era.

Gli zip restano leggibili dalla 3.x e la 4.0 ripristina quelli della 3.x
(provato con il Python vero, vedi sotto). Restano leggibili anche dall'app
Android.

**Stato:** fase 1 fatta per i profili normali (cartelle e file). I formati
degli emulatori arrivano nella fase 2.

**Dipende da:** `ss-model`, più `zip` (solo il metodo deflate, quello che usa
la 3.x, con il motore `zlib-rs` scritto in Rust), `sha2` (impronte SHA-256),
`jiff` (data e ora locali), `uuid` (nomi temporanei casuali), `serde_json`,
`thiserror`. Nei test: `tempfile`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.4.

## File

| File | Contenuto |
|---|---|
| `src/name.rs` | nome del backup (`Backup_<cartella>_<AAAAMMGG_HHMMSS>.zip`) e data letta dal nome |
| `src/layout.rs` | quali file entrano nello zip e con che nome |
| `src/manifest.rs` | `savestate/manifest.json`: lettura tollerante (schema 1 e 2) e scrittura (schema 2) |
| `src/writer.rs` | scrittura dello zip: `.tmp`, verifica, rinomina; file illeggibili; annullamento |
| `src/listing.rs` | elenco dei backup, rotazione, pulizia dei `.tmp` lasciati da un crash |
| `src/restore_plan.rs` | ripristino, prima parte: tutti i controlli e cosa va dove (non scrive niente) |
| `src/restore.rs` | ripristino, seconda parte: estrazione accanto ai salvataggi, scambio, annullamento |
| `src/layout_3x.rs` | dove la 3.x metteva un percorso nello zip, compreso il suo errore sulla prima lettera |
| `src/paths.rs` | confronto tra percorsi come fa il disco: pezzo per pezzo, su Windows senza maiuscole (usato anche da `ss-engine`) |
| `src/error.rs` | gli errori, ognuno con il percorso del file |
| `tests/writer.rs` | backup di cartelle e file, manifest, compressione, file illeggibili, annullamento |
| `tests/listing.rs` | elenco e rotazione |
| `tests/restore.rs` | ripristino: abbinamento, controlli, Zip Slip, zip rovinati, annullamento, link |
| `tests/parity_3x.rs` | confronto con la 3.x vera (vedi sotto) |

## Dentro lo zip

Come la 3.x:

- una cartella `X` → i suoi file sotto `X/...`, sottocartelle comprese;
- un file singolo → `<cartella che lo contiene>/<file>`;
- solo file: le cartelle vuote non entrano (la 3.x fa lo stesso);
- nomi con `/` e in UTF-8.

Il manifest va **per ultimo** (la 3.x lo mette per primo: l'ordine non conta
per chi legge). Niente altro sotto `savestate/`: la 3.x tratterebbe ogni altro
file lì dentro come un salvataggio e il ripristino fallirebbe.

## Manifest (schema 2)

Tutti i campi della 3.x (`schema`, `app_version`, `created_at`,
`profile_name`, `paths`, `multiple_paths`, `platform`), più:

| Campo | Cosa contiene |
|---|---|
| `app` | nome e versione del programma (`SaveState 4.0.0-alpha.0`) |
| `handler` | `generic` (gli emulatori arrivano nella fase 2) |
| `sources` | per ogni percorso: tipo (cartella o file) e nome nello zip |
| `files` | ogni file con dimensione e SHA-256 |
| `files_skipped` | file saltati perché illeggibili: vuoto, salvo che l'utente abbia scelto di continuare |

`created_at` ha il fuso orario (`2026-12-12T17:05:50+01:00`). La lettura
accetta anche lo schema 1 della 3.x, campi mancanti o di tipo sbagliato, e il
BOM. Il ripristino (prossimo pezzo) non leggerà un manifest più grande di
16 MiB (`MAX_MANIFEST_BYTES`).

## Scrittura

1. Elenca i file. Una sorgente che non esiste ferma il backup. Due sorgenti
   con lo stesso nome nello zip (`A/Saves` e `B/Saves`) fermano il backup.
2. Scrive `Backup_..._.zip.tmp` nella cartella del profilo.
3. Rilegge tutto lo zip: ogni file con dimensione, SHA-256 e CRC, più il
   manifest.
4. Rinomina in `.zip`. Se nello stesso secondo esiste già un backup con lo
   stesso nome, si ferma: non lo sostituisce.

Se qualcosa va storto, o l'utente annulla, il `.tmp` si cancella e non resta
nessun `.zip`. Dopo un crash resta solo il `.tmp`: l'elenco e la rotazione lo
ignorano, `remove_stale_temporary_files` lo cancella quando è vecchio.

Un file che il gioco cancella durante il backup si segna come "sparito" e il
backup continua. Un collegamento a una cartella dentro una cartella di
salvataggio non si segue (come la 3.x). Un file sopra i 3 GiB usa il formato
Zip64.

## Elenco e rotazione

- Contano solo i file `Backup_*.zip` completi.
- L'ordine viene dalla data nel nome; se il nome non ha una data, dalla data
  del file.
- La rotazione cancella i più vecchi oltre il numero da tenere.
- Il backup bloccato (`locked_backups.json`) non conta e non si cancella mai.
- Il backup appena scritto non si cancella mai.

## Ripristino

In due passi, come la 3.x. `plan_restore` controlla e decide, senza scrivere
niente; `restore` esegue.

### Cosa va dove

Ogni percorso del backup va a un percorso del profilo:

1. stesso percorso di quando si è fatto il backup (stesso PC);
2. altrimenti stesso nome di cartella o di file (altro PC);
3. altrimenti stessa posizione nella lista del profilo, come fa la 3.x su un
   altro sistema. `mapping` lo dice, così la GUI può mostrare cosa va dove.

I percorsi del backup vengono dal manifest: `sources` negli zip 4.0, `paths`
negli zip 3.x (con i nomi calcolati come li calcolava la 3.x). Uno zip senza
manifest si abbina solo per nome, come nella 3.x. Se il backup e il profilo
hanno un numero diverso di percorsi e i nomi non coincidono, il ripristino
si rifiuta.

Un backup con **meno** percorsi del profilo va bene se ognuno trova il suo
per percorso o per nome (mai per posizione): quelli che il backup non ha
restano come sono. Serve quando una cartella è entrata dopo nel profilo, per
esempio la seconda memory card di un gioco DuckStation (test
`differs_from_3x_a_path_that_joined_the_profile_later_is_left_alone`; la 3.x
si rifiutava).

### Controlli, prima di toccare qualunque cosa

- Nomi pericolosi nello zip (Zip Slip): `..`, percorsi assoluti, lettere di
  unità, `\`, parti vuote. Su Windows anche `:` (scriverebbe un flusso
  nascosto), nomi come `CON` o `NUL`, `<>"|?*`, nomi che finiscono con un
  punto o uno spazio.
- Lo stesso nome due volte (su Windows anche solo con maiuscole diverse).
- Destinazioni: percorso completo, non la radice del disco, non ripetute, non
  una dentro l'altra, lo zip non dentro una di loro.
- Una cartella non sostituisce un file, né un file una cartella.
- Ogni file dello zip deve avere una destinazione, e una sola.

### Scambio

1. Ogni destinazione viene estratta accanto a sé, in
   `.savestate-pending-<casuale>`. I salvataggi attuali non si toccano. Ogni
   file viene controllato (dimensione, CRC e, per gli zip 4.0, SHA-256).
2. Solo quando tutto è estratto: la destinazione diventa
   `.savestate-previous-<casuale>` e la copia estratta prende il suo posto.
3. Se uno spostamento fallisce (di solito: il gioco tiene aperto un file), si
   annulla tutto e i vecchi salvataggi tornano al loro posto. Se anche questo
   non riesce, l'errore (`SwapNotUndone`) dice dove sono.
4. Alla fine i vecchi salvataggi si cancellano. Se uno non si cancella, il
   ripristino è riuscito lo stesso e il report lo elenca (`leftovers`).

Una cartella viene sostituita tutta: i file che non sono nel backup
spariscono, come nella 3.x. Un link o una junction resta: si sostituisce la
cartella a cui punta. I file ripristinati hanno la data di oggi, come nella
3.x.

## Differenze volute dalla 3.x

Ognuna ha un test con il nome che inizia per `differs_from_3x_`.

- **Nomi sotto la radice del disco.** Per una cartella subito sotto la radice
  (`D:\Saves`) o un file in una cartella sotto la radice (`D:\Gioco\save.dat`)
  la 3.x perde la prima lettera del nome nello zip (`aves/...`,
  `ame/save.dat`) e poi non riesce a ripristinare quel backup. Qui il nome
  resta intero.
- **File illeggibile.** Un file che non si apre (bloccato dal gioco, permessi)
  ferma il backup e l'errore elenca tutti i file illeggibili. La 3.x lo
  saltava in silenzio. L'utente può scegliere di continuare senza quei file:
  finiscono in `files_skipped`.
- **Backup vuoto.** Se non c'è nessun file da salvare non si crea lo zip. La
  3.x scriveva uno zip con il solo manifest, che poi contava nella rotazione.
- **Ordine dalla data nel nome.** La 3.x ordinava per data del file: dopo una
  copia o un download dal cloud la rotazione poteva cancellare il backup più
  recente.
- **Almeno un backup.** Con "backup da tenere" a 0 la 3.x cancellava tutto,
  anche il backup appena fatto. Qui se ne tiene sempre almeno uno.
- **File più vecchi del 1980.** Lo zip non sa scrivere date prima del 1980:
  il file entra con la data 1/1/1980. La 3.x lo saltava in silenzio dentro
  una cartella, e falliva se era un file singolo.
- **Cartella più file.** Un profilo con una cartella e un file si ripristina.
  La 3.x cercava le cartelle per nome e i file per nome del file, mai le due
  cose insieme: non ripristinava quei backup, nemmeno i suoi.
- **Zip con la prima lettera tagliata.** I backup della 3.x con il nome
  tagliato (`aves/...`) si ripristinano: il nome giusto si ricava dal
  manifest. La 3.x non riusciva.
- **Cartella vuota nel backup.** Se il backup non ha niente per una
  destinazione (era una cartella vuota), quella destinazione resta com'è e
  le altre si ripristinano. La 3.x rifiutava tutto il ripristino.
- **Controllo dei file.** Per gli zip 4.0 ogni file estratto deve avere la
  SHA-256 scritta nel manifest. La 3.x non aveva un elenco da controllare.
- **Nomi che Windows cambierebbe.** Su Windows uno zip con `:` o `CON` nei
  nomi si rifiuta. La 3.x scriveva `salva:1` come flusso nascosto di
  `salva`, cioè perdeva il file.

## Confronto con la 3.x

`cargo xtask parity-export` fa cinque casi con alberi di salvataggi inventati
(`rust/tests/fixtures/archive/cases.json`): una cartella, due cartelle, un
file, due file, una cartella più un file. Per ogni caso:

1. Rust fa il backup;
2. la 3.x fa il suo backup dello stesso albero;
3. la 3.x ripristina il proprio zip e quello Rust, ogni volta dopo aver
   "rovinato" i salvataggi (un file cambiato, un file estraneo aggiunto);
4. lo zip della 3.x viene salvato accanto ai risultati
   (`rust/tests/parity/archive/<caso>.zip`). Per averlo uguale a ogni export,
   l'orologio e le date dei file sono fissati, e nel manifest il percorso
   della sandbox diventa `<SANDBOX>`.

`tests/parity_3x.rs` controlla che:

- gli zip Rust abbiano gli stessi file della 3.x (nome, dimensione, CRC,
  metodo);
- la 3.x legga lo zip Rust e il suo manifest;
- la 3.x ripristini lo zip Rust esattamente come il proprio, con tutti i file
  tornati com'erano;
- Rust ripristini lo zip della 3.x, sui salvataggi "rovinati", con tutti i
  file tornati com'erano.

Il caso "una cartella più un file" fallisce nella 3.x anche con i suoi zip;
Rust lo ripristina.

## Limiti noti

- La 3.x usa i `paths` del manifest per ripristinare su un altro sistema
  operativo, dove le cartelle hanno un altro nome, ma solo se il manifest è
  sotto i 64 KiB. Il manifest 4.0 contiene l'elenco dei file: con qualche
  centinaio di file supera quel limite. Uno zip 4.0 così, ripristinato con la
  3.x su un sistema dove i nomi delle cartelle cambiano, dà errore (non
  cancella niente). Sullo stesso PC non cambia nulla.
- Le cartelle vuote non tornano con il ripristino (della 3.x e della 4.0):
  lo zip non le contiene, e la cartella viene sostituita intera.
- Se il profilo ha cambiato numero di percorsi dopo il backup e i nomi non
  coincidono, il ripristino si rifiuta (come nella 3.x). Percorsi aggiunti
  dopo non contano (vedi "Cosa va dove").
- Una `.savestate-pending-` o `.savestate-previous-` lasciata da un PC spento
  a metà ripristino non si cancella da sola (come nella 3.x): `doctor` dovrà
  segnalarla.
- Lo spazio libero prima del ripristino non si controlla qui: lo farà
  `ss-engine` con `RestorePlan::bytes`.

## Comandi

Da `rust/`:

| Comando | Cosa fa |
|---|---|
| `cargo test -p ss-archive` | tutti i test del crate |
| `cargo test -p ss-archive --test restore` | solo il ripristino |
| `cargo test -p ss-archive --test parity_3x` | solo il confronto con la 3.x |
| `cargo xtask parity-export` | rifà i risultati della 3.x (serve Python, vedi `rust/xtask/README.md`) |
