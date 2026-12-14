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
Non c'è nessuna cache. I bug di 3.x trovati durante il porting non sono
corretti: sono elencati in [detect-notes.md](detect-notes.md), insieme ai
pochi casi in cui 4.0 può ancora differire e alla chiamata che la GUI deve
usare.

Il crate legge il disco ma non scrive mai.

## Come si controlla che sia uguale a 3.x

`cargo xtask parity-detect` esegue il vero codice 3.x (Python) su cartelle
finte e salva cosa trova in `rust/tests/parity/detect/`. I test Rust
ricostruiscono le stesse cartelle, eseguono 4.0 e confrontano percorsi,
punteggi, ordine e punti di annullamento. Ogni differenza fa fallire il
test.

| Fixture (`rust/tests/fixtures/detect/`) | Risultato 3.x (`rust/tests/parity/detect/`) | Dove gira |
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

Da `rust/`:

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
grandi. I risultati restano in `rust/target/detect/real/`.

**Suite "fake games"** (120 giochi finti, tutti dentro una sandbox, mai nel
tuo profilo vero). Da `rust/`:

```powershell
python "$env:USERPROFILE\Desktop\fake games\fake_games.py" install --sandbox target\detect\fake-games --offline --seed 4242
```

```powershell
cargo xtask parity-detect --fake-games target\detect\fake-games
```

Ogni gioco segue il percorso di `fake_games.py test`: collegamento, cartella
di installazione, nome del profilo, poi `guess_save_path`. 3.x e 4.0 ricevono
le stesse cartelle utente della sandbox. Il report è
`rust/target/detect/real/fake-games-report.txt`.

**Cartella `Desktop\games`** (sola lettura). Da `rust/`:

```powershell
cargo xtask parity-detect --real-folder "$env:USERPROFILE\Desktop\games"
```

Il flusso di trascinamento di 3.x (lo stesso di `parity-sources
--real-folder`) dice quali dati 3.x passa alla ricerca per ogni elemento.
Su quei dati girano il vero `DetectionWorkerThread` di 3.x e
`ini_scan::detect` di 4.0. Le cartelle utente sono un profilo vuoto nella
sandbox. La cartella Steam non viene passata, quindi la ricerca non legge mai
`userdata`. La cartella `games` viene confrontata byte per byte prima e dopo.
Il report è `rust/target/detect/real/games-report.txt`.

Se c'è anche una sola differenza, il comando finisce con errore.
