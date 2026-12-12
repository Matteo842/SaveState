# ss-archive

**Cosa fa:** il formato dei backup.

- Crea gli zip: prima `Backup_..._.zip.tmp`, poi verifica, poi rinomina.
- Scrive e legge `savestate/manifest.json`.
- Elenca i backup di un profilo.
- Applica la rotazione, senza mai toccare il backup bloccato.

Gli zip restano leggibili dalla 3.x (provato con il Python vero, vedi sotto) e
dall'app Android.

**Stato:** fase 1, prima metà fatta: scrittura, manifest, elenco, rotazione.
Il ripristino (controlli prima di toccare i salvataggi, cartella temporanea,
annullamento se qualcosa va storto, percorsi pericolosi nello zip) è il
prossimo pezzo.

**Dipende da:** `ss-model`, più `zip` (solo il metodo deflate, quello che usa
la 3.x, con il motore `zlib-rs` scritto in Rust), `sha2` (impronte SHA-256),
`jiff` (data e ora locali), `serde_json`, `thiserror`. Nei test: `tempfile`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.4.

## File

| File | Contenuto |
|---|---|
| `src/name.rs` | nome del backup (`Backup_<cartella>_<AAAAMMGG_HHMMSS>.zip`) e data letta dal nome |
| `src/layout.rs` | quali file entrano nello zip e con che nome |
| `src/manifest.rs` | `savestate/manifest.json`: lettura tollerante (schema 1 e 2) e scrittura (schema 2) |
| `src/writer.rs` | scrittura dello zip: `.tmp`, verifica, rinomina; file illeggibili; annullamento |
| `src/listing.rs` | elenco dei backup, rotazione, pulizia dei `.tmp` lasciati da un crash |
| `src/error.rs` | gli errori, ognuno con il percorso del file |
| `tests/writer.rs` | backup di cartelle e file, manifest, compressione, file illeggibili, annullamento |
| `tests/listing.rs` | elenco e rotazione |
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

## Confronto con la 3.x

`cargo xtask parity-export` fa cinque casi con alberi di salvataggi inventati
(`rust/tests/fixtures/archive/cases.json`): una cartella, due cartelle, un
file, due file, una cartella più un file. Per ogni caso:

1. Rust fa il backup;
2. la 3.x fa il suo backup dello stesso albero;
3. la 3.x ripristina il proprio zip e quello Rust, ogni volta dopo aver
   "rovinato" i salvataggi (un file cambiato, un file estraneo aggiunto).

`tests/parity_3x.rs` controlla che:

- gli zip Rust abbiano gli stessi file della 3.x (nome, dimensione, CRC,
  metodo);
- la 3.x legga lo zip Rust e il suo manifest;
- la 3.x ripristini lo zip Rust esattamente come il proprio, con tutti i file
  tornati com'erano.

Il caso "una cartella più un file" fallisce nella 3.x anche con i suoi zip:
cerca le cartelle per nome e i file per nome del file, mai le due cose
insieme. Il ripristino della 4.0 lo risolverà.

## Limiti noti

- La 3.x usa i `paths` del manifest per ripristinare su un altro sistema
  operativo, dove le cartelle hanno un altro nome, ma solo se il manifest è
  sotto i 64 KiB. Il manifest 4.0 contiene l'elenco dei file: con qualche
  centinaio di file supera quel limite. Uno zip 4.0 così, ripristinato con la
  3.x su un sistema dove i nomi delle cartelle cambiano, dà errore (non
  cancella niente). Sullo stesso PC non cambia nulla.
- Le cartelle vuote non tornano con il ripristino della 3.x: lo zip non le
  contiene, e la 3.x sostituisce la cartella intera.

## Comandi

Da `rust/`:

| Comando | Cosa fa |
|---|---|
| `cargo test -p ss-archive` | tutti i test del crate |
| `cargo test -p ss-archive --test parity_3x` | solo il confronto con la 3.x |
| `cargo xtask parity-export` | rifà i risultati della 3.x (serve Python, vedi `rust/xtask/README.md`) |
