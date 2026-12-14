# ss-ps2mc

**Cosa fa:** legge e scrive le memory card PS2 di PCSX2 (i file `.ps2`).
Solo quello che serve a SaveState:

- **elenco** dei salvataggi sulla card, con il titolo del gioco preso da
  `icon.sys` (lo stesso nome che mostra la 3.x);
- **export** di una cartella di salvataggio: i suoi file, per il backup;
- **sostituzione** di una cartella di salvataggio: cancella la vecchia e
  scrive quella del backup, per il ripristino.

Lavora sulla card intera in memoria e non tocca il disco: chi lo usa
(`ss-engine`) legge il file `.ps2` e alla fine lo riscrive in un colpo solo.
Così un ripristino fallito non lascia mai una card scritta a metà.

**Scritto da zero** partendo dal formato della card (superblocco, tabella
FAT e FAT indiretta, voci delle cartelle, codici di correzione ECC sulle
pagine da 528 byte, date in ora giapponese). Non è una traduzione di mymc+:
il codice della 3.x serve solo come "oracolo" nei test, per controllare che
il risultato sia identico.

**Stato:** fase 2, fatto.

**Dipende da:** `encoding_rs` (tabella dei caratteri giapponesi Shift-JIS),
`unicode-normalization` (lettere a larghezza piena → normali, come la 3.x),
`thiserror`. Nei test: `zip`, `sha2`, `serde_json`.

## File

| File | Contenuto |
|---|---|
| `src/superblock.rs` | prima pagina della card: dimensioni, dove stanno FAT e cartelle; rifiuta valori assurdi |
| `src/ecc.rs` | codici di correzione (3 byte ogni 128 byte di dati) |
| `src/tod.rs` | date della card (ora giapponese, UTC+9) |
| `src/entry.rs` | una voce di cartella (512 byte: tipo, dimensione, date, nome) |
| `src/card.rs` | la card: pagine, cluster, FAT, catene, creare e cancellare voci, scrivere file |
| `src/folder.rs` | le tre operazioni per SaveState: elenco, export, sostituzione |
| `src/icon_sys.rs` | titolo del gioco da `icon.sys` |
| `src/shift_jis.rs` | decodifica Shift-JIS identica a quella di Python |
| `src/error.rs` | gli errori |
| `tests/parity_3x.rs` | confronto con la 3.x vera (vedi sotto) |
| `tests/robustness.rs` | card rovinate: nessun crash, nessun blocco |
| `fuzz/` | test a caso per ore (cargo-fuzz, serve Rust nightly) |

## Confronto con la 3.x

`cargo xtask parity-ps2mc` fa girare il codice della 3.x (mymc+) in una
cartella sandbox e crea 6 card finte con salvataggi inventati: normale,
frammentata, senza ECC, con sottocartelle, piena, vuota. Le card stanno in
`rust/tests/fixtures/ps2mc/`, i risultati della 3.x in
`rust/tests/parity/ps2mc/`. Nessuna card vera di Matteo viene usata.

I test controllano che:

- l'elenco dei salvataggi e i nomi siano uguali (anche titoli giapponesi,
  titoli rovinati, titoli tagliati a metà carattere);
- l'export dia gli stessi file, byte per byte;
- dopo 8 ripristini diversi la card sia **identica byte per byte** a quella
  scritta dalla 3.x (stessi cluster, stesse date, stessi codici ECC);
- tutti i 65.536 casi di due byte Shift-JIS diano gli stessi caratteri di
  Python.

## Differenze volute dalla 3.x

Ognuna ha un test con il nome che inizia per `differs_from_3x_`.

- **Sottocartelle nel backup.** La 3.x sbaglia il percorso delle
  sottocartelle di un salvataggio e non ne salva il contenuto. Qui si salvano.
- **Ripristino sopra un salvataggio con sottocartelle.** La 3.x si ferma con
  un errore a metà cancellazione e lascia la card così. Qui funziona.
- **Card piena.** La 3.x scrive quello che ci sta, tronca l'ultimo file e
  dice "ripristino riuscito". Qui il ripristino viene rifiutato e la card
  resta com'era.

## Card rovinate

Catene FAT che girano in tondo, cluster usati due volte, lunghezze enormi,
cartelle che contengono se stesse, superblocchi assurdi: ogni operazione
finisce con un errore, mai con un crash o un blocco. Un salvataggio rovinato
compare comunque nell'elenco (senza titolo); è l'export a dare l'errore.

## Comandi

```powershell
cd rust
cargo test -p ss-ps2mc
cargo clippy -p ss-ps2mc --all-targets -- -D warnings
cargo xtask parity-ps2mc
```

Fuzz (solo con Rust nightly e `cargo install cargo-fuzz`):

```powershell
cd rust/crates/ss-ps2mc/fuzz
cargo +nightly fuzz run patched_card
```
