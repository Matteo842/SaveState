# ss-xemu

**Cosa fa:** i salvataggi di xemu (Xbox originale).

- Legge il disco di xemu (`xbox_hdd.qcow2`, formato QCOW2) e il file
  system FATX che c'è dentro.
- Elenca i giochi che hanno salvataggi (cartelle `E:\UDATA\<title id>`).
- Fa il backup di un solo gioco in un file `xemu_save.bin` (formato XBSV
  7) più `xemu_save.json`, come la 3.x.
- Rimette quel backup nel disco: scrive solo i pezzi del gioco, poi
  rilegge tutto per controllare. Se qualcosa va storto rimette il disco
  com'era prima.

È il porting della 3.x `emulator_utils/xemu_lab` (che viene dal progetto
`xemu_tools`), solo con le parti che SaveState usa davvero. Niente
esperimenti di laboratorio.

**Stato:** fase 2. Uguale alla 3.x byte per byte sulle immagini di prova
(vedi sotto).

**Dipende da:** `flate2` (per i cluster compressi del QCOW2, con il motore
`zlib-rs` scritto in Rust), `sha2`, `jiff`, `serde_json`, `thiserror`. Nei
test: `tempfile`.

**Non fa:** non controlla se xemu è aperto (lo fa chi la chiama: per ora
`ss-engine` ha un controllo finto, quello vero arriva con `ss-platform`).
Non legge `xemu.toml` (fase 3). Non tocca niente oltre al file del disco che
riceve.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md`
(`EmulatorSave::XemuTitle`), `docs/rust-rewrite/04-librerie-emulatori-cloud.md`
(riga xemu), il repo `xemu_tools` (CHAPTER2-4).

## File

| File | Contenuto |
|---|---|
| `src/qcow2.rs` | il disco QCOW2: lettura, scrittura, nuovi cluster in fondo al file, refcount, bit "dirty", punto di ripristino |
| `src/inflate.rs` | apre i cluster compressi del QCOW2 (deflate, come la 3.x) |
| `src/fatx.rs` | il file system FATX: partizioni Xbox, FAT, cartelle, catene di cluster (con difesa dai giri infiniti) |
| `src/titles.rs` | elenco dei giochi; il nome dal `TitleMeta.xbx` del disco (letto anche da xbased di `ss-emulators`), poi dalla piccola tabella |
| `src/xbsv.rs` | il formato del backup `.bin` (XBSV 6 e 7) e il file `.json` accanto |
| `src/backup.rs` | backup di un gioco |
| `src/remap.rs` | quando i cluster del backup sono già usati da altro: sposta il gioco su cluster liberi |
| `src/restore.rs` | ripristino con controllo dello spazio, annullamento e verifica |
| `src/host.rs` | il file su cui si scrive (vero file o memoria, per i test) |
| `src/error.rs` | gli errori, con gli stessi messaggi della 3.x |
| `tests/` | test (vedi sotto) |
| `fuzz/` | fuzzing di QCOW2 e FATX (vedi sotto) |

## Come lavora il ripristino

1. **Piano**, senza scrivere: se i cluster del backup sono liberi (o già
   del gioco) li rimette uguali ("same-guest"); altrimenti sposta il gioco
   su cluster liberi e riscrive FAT e cartelle ("remap"). La voce del gioco
   in `UDATA` va dove la cartella la mostra: al posto del gioco se c'è già,
   altrimenti al suo posto del backup se è libero, altrimenti al primo
   posto libero (vedi "Differenze volute").
2. **Spazio:** se il file del disco deve crescere, controlla che sul disco
   del PC ci sia posto (stima + 16 cluster di margine).
3. **Annullamento pronto:** legge i byte che sta per cambiare e fotografa
   le tabelle del QCOW2.
4. **Scrittura**, con il bit "dirty" acceso durante le modifiche.
5. **Verifica:** rilegge ogni byte scritto, controlla che il gioco si veda
   e che gli altri giochi ci siano ancora.
6. Se un passo fallisce: rimette tabelle e byte vecchi, e lo dice
   nell'errore.

## Uguale alla 3.x anche nei difetti

Questi comportamenti della 3.x sono rimasti come sono (vanno sistemati, se
serve, solo nella 4.0 con un test `differs_from_3x_*`):

- se il primo cluster della partizione E è compresso, il ripristino si
  ferma con un errore (la 3.x non riesce ad aprire la FATX);
- l'annullamento a volte deve creare cluster nuovi (pieni di zeri): dopo
  un ripristino fallito il file del disco può essere un po' più grande,
  ma il contenuto è quello di prima.
- un cluster QCOW2 compresso si legge solo per il ripristino: se sono
  compressi i dati di un gioco (o le cartelle della FATX), l'elenco e il
  backup si fermano con l'errore della 3.x ("compressed: read not
  supported"). xemu non comprime da solo: succede solo con dischi
  convertiti a mano con `qemu-img -c`.

## Differenze volute

- **Il nome del gioco viene dal disco.** Quando salva, ogni gioco Xbox
  scrive il suo nome in `UDATA\<title id>\TitleMeta.xbx` (`TitleName=`,
  UTF-16). La 3.x conosceva solo i 6 titoli della sua tabella, gli altri
  erano `Unknown (4d530064)`. Ordine: disco, tabella, `Unknown`. Si leggono
  al massimo 4 KB del file, in sola lettura. Se il file manca, è rovinato o
  dà un nome assurdo (caratteri di controllo, più di 100 lettere), vale il
  passo dopo: il gioco resta sempre nell'elenco. Test:
  `differs_from_3x_the_name_is_read_from_the_disk`,
  `a_damaged_name_file_never_loses_the_game` in `tests/fatx.rs`. Il nome
  nel file `.json` accanto al backup resta quello della tabella, come la
  3.x. Provato solo su dischi inventati, mai su un disco vero.
- Nel `.json` il campo `bin_file` vale `xemu_save.bin` (la 3.x ci scriveva
  il nome di un file temporaneo).
- **Ripristino su un altro disco (per esempio un disco nuovo).** La 3.x
  scriveva la voce del gioco in `UDATA` nello stesso punto del disco da
  cui veniva il backup. Su un altro disco quel punto può essere:
  - dopo la fine di `UDATA` (disco nuovo, `UDATA` vuota o più corta): il
    gioco non si vedeva, il ripristino falliva con "not visible in FATX
    after restore" e il disco tornava com'era;
  - in un'altra cartella (per esempio `TDATA`): la 3.x diceva "fatto", ma
    il gioco finiva nel posto sbagliato;
  - accanto alla voce vecchia dello stesso gioco: la 3.x diceva "fatto", ma
    si vedeva ancora il salvataggio vecchio.

  La 4.0 mette la voce dove `UDATA` la mostra: al posto della voce vecchia
  del gioco, oppure al primo posto libero, e sposta avanti il segno di fine
  cartella. Se il posto del backup è già quello giusto non cambia niente:
  stessi byte della 3.x. Se sul disco manca `UDATA`, la 4.0 si ferma prima
  di scrivere ("UDATA missing on target: restore impossible"). Test:
  `differs_from_3x_*` in `tests/restore.rs` e `tests/parity_3x.rs`.

## Test

| File | Cosa controlla |
|---|---|
| `tests/parity_3x.rs` | **uguale alla 3.x**: su 19 dischi di prova, elenco dei giochi, ogni file, 13 backup e 28 dei 30 ripristini (anche quelli che falliscono) danno gli stessi byte e gli stessi errori della 3.x; i 2 casi sul disco `empty` sono la differenza voluta sul posto in `UDATA` |
| `tests/qcow2.rs` | QCOW2: versioni 2 e 3, cluster compressi e "zero", nuovi cluster e tabelle L2, crescita della tabella dei refcount, bit "dirty", punto di ripristino |
| `tests/fatx.rs` | FATX: cartelle, catene (anche circolari), voci cancellate, cluster liberi, scelta tra same-guest e remap, inizio di un file, nomi dei giochi dal disco |
| `tests/restore.rs` | backup e ripristino su dischi costruiti dal test: same-guest, remap, spazio, verifica, annullamento, backup XBSV 6, posto della voce del gioco in `UDATA` |
| `tests/robustness.rs` | dischi e backup rovinati: nessun crash, nessun giro infinito (catene FAT circolari, cartella che contiene sé stessa, intestazioni e tabelle sbagliate, byte a caso) |

I dischi di prova sono in `rust/tests/fixtures/xemu/` (`.qcow2.gz`, piccoli e
inventati: mai il disco vero di xemu). Li costruisce, insieme ai risultati
della 3.x in `rust/tests/parity/xemu/`, lo script
`rust/xtask/python/parity_xemu.py`, che fa girare la `xemu_lab` della 3.x
in una cartella sandbox:

```powershell
cd rust
cargo xtask parity-xemu
```

## Fuzzing

`fuzz/` prova milioni di dischi e backup rovinati a caso: QCOW2
(`qcow2_image`), un disco vero con byte cambiati (`patched_disk`), FATX
(`fatx_volume`), file XBSV (`xbsv_bytes`). Serve Rust nightly e
`cargo-fuzz`:

```powershell
cd rust\crates\ss-xemu\fuzz
cargo +nightly fuzz run patched_disk -- -max_total_time=600
```

Gli stessi controlli, in piccolo, girano con i test normali
(`tests/robustness.rs`).

## Comandi

```powershell
cd rust
cargo test -p ss-xemu
cargo clippy -p ss-xemu --all-targets -- -D warnings
```
