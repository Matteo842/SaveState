# ss-saturn-bup

**Cosa fa:** legge e scrive la RAM di backup del Sega Saturn, i file di
Ymir: `bup-int.bin` (la memoria interna della console, 32 KiB) e le
cartucce `bup-ext-*.bin` (da 4, 8, 16 e 32 Mbit). Solo quello che serve a
SaveState:

- **elenco** dei salvataggi nella RAM (nome, commento, dimensione);
- **export** di un salvataggio in un file `.bup` (formato "Vmem", quello
  che esporta Ymir e che la 3.x mette nei backup);
- **import** di un `.bup` (o `.ymbup`, il formato di Ymir) nella RAM,
  sostituendo il salvataggio con lo stesso nome, per il ripristino.

Lavora sulla RAM intera in memoria e non tocca il disco: chi lo usa
(`ss-engine`) legge il file e alla fine lo riscrive in un colpo solo. Prima
di tenere il risultato di un import lo rilegge e controlla: gli altri
salvataggi e ogni byte fuori dai blocchi del salvataggio devono essere
uguali a prima, e il salvataggio deve rileggersi uguale a quello scritto.
Se qualcosa non torna, errore e RAM invariata.

**Scritto dal formato**, come lo scrivono il BIOS del Saturn e Ymir
(`libs/ymir-core/src/ymir/sys/backup_ram.cpp`, letto dal sorgente vero):
blocco 0 con "BackUpRam Format" ripetuto, blocco 1 vuoto, poi i
salvataggi. Il primo blocco di un salvataggio ha nome, lingua, commento,
data e dimensione, poi l'elenco degli altri blocchi e i dati. Blocchi da 64
byte nella memoria interna, da 512 o 1024 nelle cartucce. Il codice della
3.x serve solo come "oracolo" nei test.

**Stato:** fase 2, fatto. Gestore `YmirBup` in `ss-engine`. Il
riconoscimento di Ymir (dove sono i file) arriva con `ss-emulators`.

**Dipende da:** `ss-ps2mc` (solo per la decodifica Shift-JIS identica a
Python, la stessa dei nomi della 3.x), `thiserror`. Nei test: `zip`,
`sha2`, `serde_json`.

## File

| File | Contenuto |
|---|---|
| `src/ram.rs` | la RAM: dimensioni, formato, salvataggi, elenco dei blocchi, export, import con controllo |
| `src/file.rs` | un salvataggio come file: `.bup` (lettura e scrittura) e `.ymbup` (solo lettura) |
| `src/header.rs` | nome, commento, lingua e data; il nome come lo legge la 3.x |
| `src/error.rs` | gli errori |
| `tests/parity_3x.rs` | confronto con la 3.x vera (vedi sotto) |
| `tests/robustness.rs` | RAM rovinate o piene: nessun crash, nessun salvataggio sovrascritto |
| `fuzz/` | test a caso per ore (cargo-fuzz, serve Rust nightly) |

## Confronto con la 3.x

`cargo xtask parity-bup` fa girare il codice della 3.x
(`emulator_utils/ymir_manager.py`) in una cartella sandbox su 10 RAM finte
con salvataggi inventati: memoria interna normale, frammentata, con
commenti giapponesi, piena, vuota, "interleaved", cartuccia da 4 e da 32
Mbit, una con due salvataggi che si incrociano, una con salvataggi da un
blocco. Le RAM stanno in `rust/tests/fixtures/saturn-bup/`, i risultati
della 3.x in `rust/tests/parity/saturn-bup/`. Nessun file vero di Matteo
viene usato.

I test controllano che:

- l'elenco dei salvataggi sia uguale (nomi, commenti, dimensioni);
- i file `.bup` siano **identici byte per byte** a quelli della 3.x (17
  salvataggi);
- negli import dove la 3.x lavora bene la RAM risultante sia **identica
  byte per byte** a quella della 3.x;
- la 3.x ripristini un backup fatto dalla 4.0 e la 4.0 uno fatto dalla 3.x
  (test in `ss-engine`).

## Differenze volute dalla 3.x

Ognuna ha un test con il nome che inizia per `differs_from_3x_`.

- **Import sopra gli altri salvataggi (il più grave).** La 3.x considera
  libero ogni blocco senza il segno "in uso", ma quel segno c'è solo sul
  primo blocco di ogni salvataggio. Quindi scrive il salvataggio
  ripristinato sopra i dati degli altri giochi e dice "ripristino
  riuscito". Succede quasi sempre: in tutti i casi di prova con altri
  salvataggi da più di un blocco la 3.x ne ha rovinato almeno uno. Qui si usano solo i blocchi che
  nessun salvataggio elenca.
- **RAM piena.** Per lo stesso motivo la 3.x "trova" posto anche quando non
  c'è, e scrive sopra un altro salvataggio. Qui: errore, RAM invariata.
- **`.bup` tagliato.** La 3.x importa i dati che ci sono. Qui viene
  rifiutato.
- **Commenti giapponesi.** La 3.x non riesce a fare il backup di un
  salvataggio con il commento in kana o kanji (errore di codifica). Qui si
  copiano i byte come sono.
- **Spazi in fondo a nome e commento.** La 3.x li toglie nel `.bup` e
  rimette spazi al posto degli zeri nel ripristino. Qui i byte restano come
  sono; nel ripristino il nome resta quello già nella RAM (il gioco cerca
  il suo salvataggio con quei byte).
- **RAM "interleaved"** (doppia, con `FF` a byte alterni: Ymir le legge).
  Per la 3.x sono "di dimensione sconosciuta": niente elenco, niente
  ripristino. Qui funzionano e restano interleaved.
- **Salvataggi incrociati** (due che usano lo stesso blocco). La 3.x li
  legge tutti e due (uno con i dati dell'altro) e ci scrive dentro. Qui
  vengono messi da parte come rovinati e la RAM non viene scritta.
- **Salvataggio senza nome.** La 3.x lo salta nell'elenco, ma i suoi
  blocchi sono occupati; qui compare (come in Ymir).

## RAM rovinate

Elenchi di blocchi fuori misura, che puntano al blocco 0 o 1, che ripetono
un blocco, troppo corti per i dati, dimensioni enormi: il salvataggio va
tra i "rovinati" (`damaged`), non si può esportare, e nessun import viene
scritto in quella RAM. Gli altri salvataggi si possono ancora esportare.
Una RAM non formattata (Ymir la formatterebbe all'avvio) viene rifiutata.

## Comandi

```powershell
cd rust
cargo test -p ss-saturn-bup
cargo clippy -p ss-saturn-bup --all-targets -- -D warnings
cargo xtask parity-bup
```

Fuzz (solo con Rust nightly e `cargo install cargo-fuzz`):

```powershell
cd rust/crates/ss-saturn-bup/fuzz
cargo +nightly fuzz run patched_image
```
