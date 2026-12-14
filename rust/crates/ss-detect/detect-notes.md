# ss-detect: note per Matteo

Il crate copia 1:1 la ricerca dei salvataggi di 3.x. Qui trovi:

1. i bug di 3.x trovati durante il porting, lasciati come sono;
2. i casi in cui 4.0 può ancora dare un risultato diverso da 3.x, con il motivo;
3. la chiamata che la sessione GUI deve fare al posto del segnaposto
   `detect_save_paths`.

## 1. Bug di 3.x trovati e NON corretti

Ognuno va deciso da te. Finché non decidi, 4.0 si comporta come 3.x.

**a. INI: i valori `[DEFAULT]` passano da un file all'altro**
(`gui/gui_utils.py`, `DetectionWorkerThread.run`). Lo stesso
`ConfigParser` legge tutti gli INI, uno dopo l'altro, e ogni volta chiama
`parser.clear()`. In Python `clear()` cancella le sezioni ma non
`[DEFAULT]` (`RawConfigParser.popitem` lo salta). Così un `SavePath` messo in
`[DEFAULT]` da un file vale anche per i file letti dopo. Vale anche quando
quel file poi non si legge per un errore. Il test `persist` della fixture
`ini.json` lo dimostra.

**b. Linux: una cifra "strana" nel nome di una cartella blocca la ricerca**
(`save_path_finder_linux.py`, `_version_tokens`). Il codice controlla il
nome con `token.isdigit()` e poi chiama `int(token)`. Alcuni caratteri
passano `isdigit()` ma `int()` li rifiuta (`❶`, le cifre etiopi):

- se il carattere è nel nome del gioco, oppure in una cartella che la
  ricerca guarda fuori dai blocchi `try/except Exception`, tutta la ricerca
  finisce con `ValueError`. L'utente vede "Error during heuristic search";
- se il carattere è in una cartella di `compatdata`, salta tutta la ricerca
  Proton per i giochi non Steam (`int(item[1])` nell'ordinamento).

Casi `ninja_raises` e `ninja_plain` della fixture `linux.json`.

**c. Linux: ordine casuale tra nomi uguali a parte le maiuscole**
(`_search_xdg_locations`). I nomi da provare stanno in un `set` e vengono
ordinati per `(-len, casefold)`. Due nomi come `DOOM` e `doom` hanno la stessa
chiave, quindi restano nell'ordine del `set`, che in Python cambia a ogni
avvio. Conta solo se sul disco esistono tutte e due le cartelle. In 4.0
decide il nome stesso, così l'ordine è sempre uguale.

**d. Linux: `™` non viene mai tolto** (`clean_for_comparison`,
`_tokenize_name`). Il codice prima applica NFKC, che trasforma `™` in `TM`,
e solo dopo cerca `™` da togliere, che ormai non c'è più. Così
`clean_for_comparison("Celeste™")` dà `celestetm` e i token del nome sono
`Celeste` e `TM`. Le abbreviazioni invece partono dal nome originale e
contengono solo `Celeste`, quindi la cartella `Celeste` viene trovata lo
stesso (caso `celeste_play` della fixture `linux.json`).

**e. Linux: controllo della cartella backup con il percorso in minuscolo**
(`_get_penalties`). Il controllo "è dentro GameSaveBackups?" usa
`path.lower()`. Su Linux maiuscole e minuscole contano, quindi con una home
come `/home/Mario` non scatta mai. Oggi l'effetto è nullo, perché
`_add_guess` scarta già quella cartella.

**f. INI: `MultilineContinuationError` di Python 3.13.** Una chiave senza
valore seguita da una riga rientrata fa fallire tutto il file (test
`reads_like_python` di `configparser.rs`). 4.0 fa lo stesso.

## 2. Dove 4.0 può ancora differire da 3.x

Sono casi rari. Le fixture non li coprono perché dipendono dal sistema.

- **Junction di Windows** (`mklink /J`): `os.walk` di Python ci entra, Rust
  no, perché per Rust una junction è un link. Serve una junction dentro una
  cartella che la ricerca esplora.
- **Nomi Windows con punto o spazio finale**: Python passa da
  `GetFullPathNameW`, che li toglie. 4.0 rifà questa regola solo per i casi
  comuni.
- **`ntpath.normcase`**: Python usa `LCMapStringEx`, 4.0 il minuscolo
  Unicode semplice. Le due regole differiscono solo per pochi caratteri
  rari.
- **Percorsi oltre 260 caratteri su Windows**: Python 3.x a volte non riesce
  a leggerli, Rust sì.
- **Linux senza `HOME`**: Python prende la home da `pwd`, 4.0 lascia `~`.
  Nella pratica `HOME` c'è sempre.
- **Nomi di file Linux non UTF-8**: Python li tiene (surrogateescape), 4.0
  li converte con `to_string_lossy`.
- **NFKC**: la normalizzazione viene dal crate `unicode-normalization`
  (Unicode 18), Python 3.13 usa Unicode 15.1. 4.0 lascia intatti i caratteri
  che Python 3.13 non conosce, quindi il risultato è identico. Il resto delle
  tabelle (maiuscole, cifre, casefold) è generato dallo stesso Python di 3.x
  (`rust/xtask/python/gen_detect_tables.py`).

- **Variabili d'ambiente**: la ricerca legge l'ambiente del processo (per
  esempio `%SystemDrive%` dentro un INI). Nei confronti con 3.x Rust usa
  esattamente l'ambiente che ha usato Python: con un ambiente diverso
  anche il risultato cambia, ma questo vale anche per 3.x.

## 3. Chiamata per la sessione GUI (`detect_save_paths`)

Il segnaposto è in `rust/crates/ss-service/src/drop.rs`
(`AppService::detect_save_paths`). Fa quello che faceva
`DetectionWorkerThread`: la scansione INI con dentro la ricerca euristica
del sistema in uso.

```rust
use std::sync::atomic::AtomicBool;
use ss_detect::{DetectEnv, SteamGame, ini_scan};

let request = ini_scan::Request {
    game_install_dir: game.install_dir.clone(),
    profile_name_suggestion: game.profile_name.clone(),
    ini_whitelist: settings.ini_whitelist.clone(), // current_settings["ini_whitelist"]
    ini_blacklist: settings.ini_blacklist.clone(), // current_settings["ini_blacklist"]
    // 3.x: installed_steam_games_dict only for Steam links, else None (= empty)
    installed_steam_games: if game.with_steam_games { steam_games } else { Vec::new() },
    steam_app_id: game.steam_app_id.clone(),
};
let env = DetectEnv {
    environ: ss_sources::py::Environ::from_process(),
    // 3.x common.steam_utils.get_steam_install_path() (registry on Windows)
    steam_install_path,
};
let engine = if cfg!(windows) { ini_scan::Engine::Windows } else { ini_scan::Engine::Linux };
let cancel = AtomicBool::new(false); // the "Cancel" button sets it
let outcome = ini_scan::detect(
    &request,
    &env,
    engine,
    ini_scan::Control {
        cancellation_requested: false,
        is_running: &|| true,
        manager: Some(&cancel),
    },
    &mut |progress| { /* send ini_scan::Progress to the page */ },
);
```

Il risultato va mostrato come in 3.x:

- `Outcome::Finished { status: Status::Found, path_data, .. }`: i percorsi
  sono già ordinati per punteggio. `has_saves` vale `None` per un percorso
  che viene da un INI.
- `Status::NotFound`: la finestra per scegliere la cartella a mano.
- `message: Some(Message::HeuristicError(text))`: il testo da tradurre è
  "Error during heuristic search: {0}".
- `Message::Interrupted`: "Search interrupted by user.".
- `Outcome::NotStarted`: non arriva mai se `cancellation_requested` è
  `false`.

La ricerca legge il disco per secondi, quindi va lanciata in un thread,
come faceva 3.x. Non scrive mai niente.
