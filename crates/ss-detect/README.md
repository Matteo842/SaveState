# ss-detect

Trova le cartelle dei salvataggi di un gioco. È la copia 1:1 della ricerca
di SaveState 3.x:

| 3.x | 4.0 |
|---|---|
| `save_path_finder.py` (Windows) | `src/windows.rs` |
| `save_path_finder_linux.py` (Linux) | `src/linux.rs` |
| scansione INI di `DetectionWorkerThread.run()` (`gui/gui_utils.py`) | `src/ini_scan.rs` |

Questa è l'unica parte di 4.0 che non migliora niente. Regole, liste,
soglie, punteggi e ordine sono gli stessi di 3.x, frutto di anni di prove su
giochi veri. Se 4.0 dà un risultato diverso da 3.x, è un errore di porting.

Cambia solo come si legge il disco (`src/reads.rs`). Le regole chiedono
migliaia di volte "esiste una cartella con questo nome?" negli stessi posti:
la risposta è già nell'elenco della cartella che la conterrebbe. Una ricerca
tiene quindi gli elenchi letti (`Reads`) e li butta quando finisce: quella
dopo rilegge il disco, e una cartella nuova si vede subito. Più giochi della
stessa ricerca usano gli stessi elenchi, anche da più thread. Dove l'elenco non
basta a essere sicuri (collegamenti e junction, nomi che differiscono solo
per le maiuscole, lettere non ASCII, nomi che Windows legge a modo suo) si
chiede al disco come prima. Su ogni unità un solo gioco per volta legge la
propria cartella: un disco meccanico con quattro letture diverse va più piano
che con una.

Unica eccezione: cinque bug di 3.x trovati durante il porting sono corretti
in 4.0 (decisione di Matteo del 2026-12-20, lettere a, b, d, e, f). Sono
elencati in [detect-notes.md](detect-notes.md) §1, con la correzione g del
2026-12-28 (salvataggi dentro una cartella `Users`), insieme ai pochi casi in
cui 4.0 può ancora differire e alla chiamata che la GUI deve usare. Ogni
correzione ha un test `differs_from_3x_*`.

Il crate legge il disco ma non scrive mai. Nel log lascia ogni fase della
ricerca e, a `DEBUG`, ogni cartella candidata con il motivo per cui è stata
presa o scartata. Le righe di log non cambiano nessun risultato.

## Come si controlla che sia uguale a 3.x

I casi qui sotto girano due volte: da soli, e tutti dentro una sola ricerca
con gli elenchi in comune. `tests/shared_reads.rs` confronta dieci giochi
finti cercati uno per uno, in fila, al contrario e a quattro per volta:
stesse cartelle, stessi punteggi, stesso ordine.

`cargo xtask parity-detect` esegue il vero codice 3.x (Python) su cartelle
finte e salva cosa trova in `tests/parity/detect/`. I test Rust
ricostruiscono le stesse cartelle, eseguono 4.0 e confrontano percorsi,
punteggi, ordine e punti di annullamento. Ogni differenza fa fallire il
test, tranne quelle dei bug corretti: le fixture e i test le dichiarano una
per una (vedi [detect-notes.md](detect-notes.md) §1).

| Fixture (`tests/fixtures/detect/`) | Risultato 3.x (`tests/parity/detect/`) | Dove gira |
|---|---|---|
| `windows.json` | `windows.json` | Windows |
| `ini.json` | `ini.json` | Windows |
| `linux.json`, solo i nomi | `linux-names.json` | ovunque |
| `linux.json`, i casi | `linux.json` | Linux (anche in CI) |

Le cartelle dei casi Linux stanno in `/tmp/ss-detect-parity`, sempre lo
stesso posto. Il motivo: 3.x toglie punti ai percorsi lunghi e profondi,
quindi la cartella di partenza deve essere uguale per 3.x e per 4.0.

### Perché Linux usa le fixture e non la suite "fake games"

La suite `fake games` (`Desktop\fake games\fake_games.py`) sta fuori dal
repository, quindi la CI non la vede. Per Linux la CI usa le fixture di
`linux.json`, che sono nel repository e danno sempre lo stesso risultato. In
quei nomi nessuna coppia di cartelle vicine differisce solo per le
maiuscole, quindi l'ordine in cui il disco elenca i file non cambia il
risultato. Ad ogni push la CI Ubuntu fa due controlli:

1. rigenera `linux.json` con il vero 3.x (Python 3.13, thefuzz 0.22.1,
   rapidfuzz 3.13.0) e verifica che il file non cambi;
2. esegue i test Rust, che confrontano 4.0 con quel file.

## Comandi

Dalla cartella principale:

```powershell
cargo test -p ss-detect
```

```powershell
cargo xtask parity-detect
```

Su Windows `parity-detect` rigenera `windows.json`, `ini.json` e
`linux-names.json`. Su Linux rigenera `linux-names.json` e `linux.json`.
Con `--mode <windows|ini|linux-names|linux>` rigenera solo quello che
scegli.

## Controlli locali su Windows (non vanno nel repository)

Oltre alle fixture, su Windows 4.0 si confronta con 3.x su due insiemi più
grandi. I risultati restano in `target/detect/real/`.

**Suite "fake games"** (120 giochi finti, tutti dentro una sandbox, mai nel
tuo profilo vero). Dalla cartella principale:

```powershell
python "$env:USERPROFILE\Desktop\fake games\fake_games.py" install --sandbox target\detect\fake-games --offline --seed 4242
```

```powershell
cargo xtask parity-detect --fake-games target\detect\fake-games
```

Ogni gioco segue il percorso di `fake_games.py test`: collegamento, cartella
di installazione, nome del profilo, poi `guess_save_path`. 3.x e 4.0 ricevono
le stesse cartelle utente della sandbox. Il report è
`target/detect/real/fake-games-report.txt`.

**Cartella `Desktop\games`** (sola lettura). Dalla cartella principale:

```powershell
cargo xtask parity-detect --real-folder "$env:USERPROFILE\Desktop\games"
```

Il flusso di trascinamento di 3.x (lo stesso di `parity-sources
--real-folder`) dice quali dati 3.x passa alla ricerca per ogni elemento.
Su quei dati girano il vero `DetectionWorkerThread` di 3.x e
`ini_scan::detect` di 4.0. Le cartelle utente sono un profilo vuoto nella
sandbox. La cartella Steam non viene passata, quindi la ricerca non legge mai
`userdata`. La cartella `games` viene confrontata byte per byte prima e dopo.
Il report è `target/detect/real/games-report.txt`.

Se c'è anche una sola differenza, il comando finisce con errore. Qui le
differenze dei bug corretti non sono dichiarate: nel report di
`Desktop\games` una differenza può venire dalle correzioni a o f (file INI
con `[DEFAULT]` o con una riga rientrata dopo una chiave senza valore).
Va guardata caso per caso.
