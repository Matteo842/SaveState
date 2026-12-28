# ss-detect: note per Matteo

Il crate copia 1:1 la ricerca dei salvataggi di 3.x. Qui trovi:

1. i bug di 3.x trovati durante il porting e cosa fa 4.0;
2. i casi in cui 4.0 può ancora dare un risultato diverso da 3.x, con il motivo;
3. la chiamata che la sessione GUI deve fare al posto del segnaposto
   `detect_save_paths`.

## 1. Bug di 3.x trovati durante il porting

**Decisione di Matteo, 2026-12-20: a, b, d, e, f sono corretti in 4.0.** Il
punto c era già deterministico in 4.0. Con la g, aggiunta il 2026-12-28, sono
le uniche differenze volute dalla
ricerca di 3.x. Ognuna ha un test `differs_from_3x_*` che spiega il motivo, e
i test di parità le dichiarano (vedi "Come i test di parità trattano le
correzioni" in fondo a questa sezione). Tutto il resto resta identico a 3.x.

**a. INI: i valori `[DEFAULT]` passano da un file all'altro**
(`gui/gui_utils.py`, `DetectionWorkerThread.run`). Lo stesso
`ConfigParser` legge tutti gli INI, uno dopo l'altro, e ogni volta chiama
`parser.clear()`. In Python `clear()` cancella le sezioni ma non
`[DEFAULT]` (`RawConfigParser.popitem` lo salta). Così un `SavePath` messo in
`[DEFAULT]` da un file vale anche per i file letti dopo. Vale anche quando
quel file poi non si legge per un errore. Il test `persist` della fixture
`ini.json` lo dimostra.

*Corretto in 4.0:* ogni file INI viene letto con un parser nuovo e vuoto. Il
`[DEFAULT]` di un file vale solo per quel file. Nella fixture `ini.json` la
cartella `persist` non viene più trovata (casi `emu_game`, `emu_game_steam`,
`blacklisted_whitelist`). Test: `differs_from_3x_default_section_stays_in_its_file`
(`ini_scan.rs`).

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

*Corretto in 4.0:* nei due punti che poi chiamano `int()` (`_version_tokens`
e la scelta delle cartelle `compatdata`) conta come numero solo quello che
`int()` accetta: le cifre decimali (`isdecimal()` di Python). `❶` diventa una
parola normale: la ricerca non si blocca più e la ricerca Proton per i giochi
non Steam non viene più saltata. Gli altri controlli `isdigit()` restano come
in 3.x, perché lì non c'è nessun `int()`. Nella fixture `linux.json`
cambiano `ninja_raises`, `folder_raises` (prima errore, ora un risultato) e
`ninja_plain` (ora trova anche la cartella nel prefisso Proton `123`). Test:
`differs_from_3x_odd_digits_are_words` e
`differs_from_3x_odd_digit_compatdata_folder_is_skipped` (`linux.rs`).

**c. Linux: ordine casuale tra nomi uguali a parte le maiuscole**
(`_search_xdg_locations`). I nomi da provare stanno in un `set` e vengono
ordinati per `(-len, casefold)`. Due nomi come `DOOM` e `doom` hanno la stessa
chiave, quindi restano nell'ordine del `set`, che in Python cambia a ogni
avvio. Conta solo se sul disco esistono tutte e due le cartelle. In 4.0
decide il nome stesso, così l'ordine è sempre uguale.

*In 4.0:* già deterministico, nessun cambiamento (decisione del 2026-12-20).

**d. Linux: `™` non viene mai tolto** (`clean_for_comparison`,
`_tokenize_name`). Il codice prima applica NFKC, che trasforma `™` in `TM`,
e solo dopo cerca `™` da togliere, che ormai non c'è più. Così
`clean_for_comparison("Celeste™")` dà `celestetm` e i token del nome sono
`Celeste` e `TM`. Le abbreviazioni invece partono dal nome originale e
contengono solo `Celeste`, quindi la cartella `Celeste` viene trovata lo
stesso (caso `celeste_play` della fixture `linux.json`).

*Corretto in 4.0:* `™`, `®` e `©` vengono tolti prima di NFKC (`®` e `©`
NFKC non li cambia, quindi per loro il risultato è lo stesso di prima).
`Celeste™` dà `celeste` e il solo token `Celeste`, come le abbreviazioni, che
non cambiano. Per 4.0 un nome con `™` vale come lo stesso nome senza `™`: il
test di parità dei nomi lo controlla su `Ｃｅｌｅｓｔｅ™` contro `Ｃｅｌｅｓｔｅ`
(aggiunto alla fixture). Il caso `celeste_play` non cambia. Test:
`differs_from_3x_trademark_is_removed` (`linux.rs`).

**e. Linux: controllo della cartella backup con il percorso in minuscolo**
(`_get_penalties`). Il controllo "è dentro GameSaveBackups?" usa
`path.lower()`. Su Linux maiuscole e minuscole contano, quindi con una home
come `/home/Mario` non scatta mai. Oggi l'effetto è nullo, perché
`_add_guess` scarta già quella cartella.

*Corretto in 4.0:* su Linux il percorso viene confrontato così com'è, con le
maiuscole. Con la home `/home/Mario` la penalità scatta per
`/home/Mario/GameSaveBackups/...`. Il motore Windows non cambia (lì le
maiuscole non contano). Nessuna fixture cambia, perché `_add_guess` scarta
già quelle cartelle. Test: `differs_from_3x_backup_check_keeps_case`
(`linux.rs`).

**f. INI: `MultilineContinuationError` di Python 3.13.** Una chiave senza
valore seguita da una riga rientrata fa fallire tutto il file (test
`reads_like_python` di `configparser.rs`).

*Corretto in 4.0:* viene saltata solo la riga rientrata; la chiave resta
senza valore e il resto del file si legge normalmente. Test:
`differs_from_3x_continuation_after_option_without_value` (`configparser.rs`)
e `differs_from_3x_file_with_continuation_after_option_without_value`
(`ini_scan.rs`).

**g. Windows: salvataggi dentro una cartella `Users`**
(`_deep_check_save_content`). Trovato da Matteo il 2026-12-28 con "Professor
Layton and the New World of Steam". Il gioco salva in
`Remote\Users\<id>\Slot0.sav` e tiene le impostazioni in
`Users\<id>\UserSettings0.sav`. Il controllo approfondito delle tre cartelle
migliori sbagliava due volte:

- saltava ogni cartella di nome `Users`, che è tra i nomi vietati per via di
  `C:\Users`. Così non vedeva i salvataggi né in `Remote` né nella cartella
  del gioco;
- contava `UserSettings0.sav` come un salvataggio. Così `Users` prendeva da
  sola gli 800 punti e finiva prima.

*Corretto in 4.0 (decisione di Matteo, 2026-12-28), solo in quel controllo:*

- entra nelle cartelle `Users` e non le conta come livello, perché dentro
  c'è solo una cartella per ogni account;
- un file di salvataggio con `settings` nel nome non conta, se un'altra delle
  tre cartelle ha salvataggi veri. Se nessuna li ha, conta come in 3.x.

La lista dei nomi vietati e tutti i punteggi restano uguali. Test:
`differs_from_3x_saves_below_a_users_folder` e
`settings_count_when_no_folder_has_real_saves` (`windows.rs`).

### Come i test di parità trattano le correzioni

I file in `tests/parity/detect/` restano il risultato del vero 3.x:
`cargo xtask parity-detect` non cambia. Le differenze sono dichiarate così:

- `ini.json` (fixture): i casi toccati da a hanno `differs_from_3x` con la
  cartella che 3.x trovava solo per il bug; il test si aspetta il risultato
  di 3.x senza quella cartella, anche in ogni punto di annullamento;
- `linux.json` (fixture), casi: quelli toccati da b hanno `differs_from_3x`
  con il risultato atteso da 4.0;
- nomi Linux: dove 3.x dava errore per `❶` (b) 4.0 deve dare un valore; per
  un nome con `™` (d) 4.0 deve dare quello che 3.x dà sullo stesso nome
  senza `™`.

Un caso marcato `differs_from_3x` in cui 3.x e 4.0 risultano uguali fa
fallire il test: così l'elenco delle eccezioni resta esatto.

## 2. Dove 4.0 può ancora differire da 3.x

Oltre ai bug corretti del §1 restano pochi casi rari. Le fixture non li
coprono perché dipendono dal sistema.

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
  (`xtask/python/gen_detect_tables.py`).

- **Variabili d'ambiente**: la ricerca legge l'ambiente del processo (per
  esempio `%SystemDrive%` dentro un INI). Nei confronti con 3.x Rust usa
  esattamente l'ambiente che ha usato Python: con un ambiente diverso
  anche il risultato cambia, ma questo vale anche per 3.x.

## 3. Chiamata per la sessione GUI (`detect_save_paths`)

Il segnaposto è in `crates/ss-service/src/drop.rs`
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
