# ss-sources

**Cosa fa:** da quello che l'utente trascina sulla finestra (o sceglie) a
"questo gioco, installato qui, con questo nome".

- Collegamenti Windows `.lnk`, letti direttamente dal file (senza la shell
  di Windows), compresi quelli "finti" di Anker che avviano il launcher.
- File `.url` dei launcher (Steam, Epic, GOG, altri launcher). Un `.url`
  che porta a un sito web viene rifiutato con un messaggio
  (`DropOutcome::NotALauncherLink`).
- Linux: file `.desktop`, programmi eseguibili, AppImage.
- Cartelle trascinate: l'elenco dei file che possono essere giochi.
- Steam: cartella di Steam (registro su Windows, cartelle note su Linux,
  Flatpak, Snap), librerie, giochi installati, utenti (`userdata`).
- Heroic: giochi installati di Epic (Legendary), GOG, Amazon (Nile) e
  aggiunti a mano, anche Heroic Flatpak e Snap.
- Playnite: i giochi del suo database (LiteDB 4, letto pagina per pagina).
  Se Playnite è aperto e blocca il file, lo dice con un errore preciso
  (`PlayniteError::Locked`).
- GOG, Epic, Ubisoft Connect, EA e Xbox (solo Windows, dalla 4.1): i
  giochi installati, senza DLC e senza programmi che non sono giochi.
- Tutti i launcher insieme (`installed.rs`): un gioco che sta in due
  launcher compare una volta, nel primo. Due giochi dello stesso launcher
  restano due anche con lo stesso nome o la stessa cartella.
- Il risultato di un trascinamento: un gioco da cercare
  (`DetectionRequest`), un elenco da rivedere, o il messaggio da mostrare.

**Stato:** fase 3. Confrontato con la 3.x sugli stessi file (vedi "Test").

**Dipende da:** `serde_json`, `ss-model`, `thiserror`, `flate2` (con il
motore `zlib-rs`, solo Rust: apre il `level.dat` gzip dei mondi Minecraft);
su Linux `rustix` (per sapere se un file è eseguibile). Nei test:
`tempfile`.

**Non fa:**
- non cerca la cartella dei salvataggi (è `ss-detect`);
- non riconosce gli emulatori: chiede a chi la usa, con il tratto
  `EmulatorProbe` (le regole vere saranno `ss-emulators`; per ora c'è
  `NoEmulators`);
- non legge il registro di Windows: riceve i valori già letti
  (`SteamRegistryKey`, `LauncherPlaces`), li legge `ss-platform`;
- non mostra finestre: restituisce cosa mostrare.

## File

| File | Contenuto |
|---|---|
| `src/drop.rs` | il trascinamento: decide cosa è stato trascinato e cosa fare |
| `src/left_out.rs` | che cosa è stato lasciato fuori e perché: un riassunto nel log, i dettagli a `DEBUG` |
| `src/own_shortcut.rs` | i collegamenti di backup di SaveState (3.x e 4.0), riconosciuti da `--backup` negli argomenti: non sono giochi |
| `src/lnk.rs` | lettore dei collegamenti `.lnk` (formato Microsoft MS-SHLLINK) |
| `src/anker.rs` | collegamenti di Anker: dal launcher al gioco vero |
| `src/url_file.rs` | lettore dei file `.url` (regole INI di Windows) |
| `src/desktop.rs` | lettore dei file `.desktop` (specifica freedesktop) |
| `src/launcher_url.rs` | link dei launcher: è Steam? quale AppID? |
| `src/launchers.rs` | il file trascinato è un launcher? Playnite e Heroic vengono letti |
| `src/steam.rs` | Steam: cartella, librerie, giochi, utenti |
| `src/steam_cloud.rs` | Steam Cloud: la risposta dello store (categoria 23) e la cache `steam_cloud_cache.json` della 3.x |
| `src/minecraft.rs` | Minecraft: cartelle `saves` del launcher ufficiale e delle istanze di Prism Launcher, nome del mondo dal `level.dat` (NBT) |
| `src/vdf.rs` | lettore del formato di testo di Steam (VDF / KeyValues) |
| `src/heroic.rs` | Heroic e i suoi quattro negozi |
| `src/playnite.rs` | Playnite e il suo database (BSON) |
| `src/litedb.rs` | lettore delle pagine di un file LiteDB 4 (il database di Playnite) |
| `src/stores.rs` | GOG, Epic, Ubisoft Connect, EA e Xbox: i giochi installati, come li scrive ogni negozio (4.1) |
| `src/save_list/` | la lista delle cartelle dei salvataggi (4.1): lettura del manifesto di Ludusavi (`manifest.rs`) e ricerca sul disco dei giochi che hanno lasciato salvataggi, anche senza launcher (`finder.rs`) |
| `src/installed.rs` | i giochi di tutti i launcher insieme, ognuno una volta sola (4.1) |
| `src/names.rs` | nomi dei profili (regole della 3.x) |
| `src/fsx.rs` | controlli sul disco (esiste, è una cartella, è eseguibile) |
| `src/py/` | percorsi Windows e Linux calcolati come la 3.x, per avere gli stessi testi |
| `src/fixture.rs` | costruisce le cartelle finte dei test di confronto |
| `tests/parity.rs` | confronto con la 3.x (vedi sotto) |
| `tests/linux.rs` | parti solo Linux (girano nella CI su Ubuntu) |

## Differenze volute dalla 3.x

Regola: i formati dei file si leggono come li scrive il programma che li
crea (Steam, Windows, Heroic, Playnite), non come li leggevano le
librerie Python della 3.x. Ogni differenza ha un test (`differs_from_3x_*`
nei moduli, o una riga di `KNOWN_DIFFERENCES` in `tests/parity.rs` con il
motivo e la risposta esatta della 4.0).

- **File di Steam (VDF):** la 3.x usava la libreria Python `vdf`, che legge
  riga per riga. La 4.0 legge parola per parola come Steam: una chiave e il
  suo valore possono stare su due righe, `//` è un commento solo se le
  barre sono due, se una chiave è ripetuta vale la prima.
- **Giochi Steam:** un gioco in aggiornamento (`StateFlags` 1030) ora c'è;
  un file `appmanifest_*.ACF` in maiuscolo ora si legge; un manifest rotto
  salta solo se stesso (nella 3.x faceva sparire il resto della libreria);
  un valore strano nel registro non blocca più la ricerca di Steam; i
  percorsi di rete `\\server\...` delle librerie non vengono più rovinati.
- **File `.url`:** la 3.x usava `configparser` di Python. Ora valgono le
  regole di Windows: i link Epic (con `%`) si leggono, una riga strana o
  una chiave ripetuta non rendono illeggibile il file, `[internetshortcut]`
  in minuscolo va bene, i file UTF-8 (anche con BOM) si leggono bene.
- **`.url` di un sito web:** solo i link dei launcher (Steam, Epic, GOG,
  altri launcher noti) creano un profilo. Un link a un sito web viene
  rifiutato con il messaggio "Not A Launcher Link" (la 3.x cercava i
  salvataggi accanto al file). Decisione di Matteo, 2026-12-14. Trascinato
  insieme ad altri file, viene saltato.
- **Collegamenti `.lnk`:** si leggono senza la shell di Windows. Funzionano
  anche i collegamenti con l'estensione `.LNK` in maiuscolo, quelli che
  hanno il percorso solo nella parte "LinkInfo", quelli con lettere non
  europee nel percorso; le variabili come `%GAMES%` nella cartella di
  lavoro vengono espanse come fa Windows. Un collegamento creato sul
  Desktop (percorso salvato come "Questo PC > Desktop > ...") usa il
  percorso della parte "LinkInfo".
- **File `.desktop`:** un solo lettore, secondo la specifica, per il file
  trascinato da solo e insieme ad altri (la 3.x ne aveva due che potevano
  dare risultati diversi). Le virgolette in `Exec=` vengono capite, la
  cartella del gioco è `Path=` in tutti e due i casi.
- **Heroic:** un gioco scritto male viene saltato da solo (nella 3.x
  spariva tutta la libreria); un file con BOM si legge; non serve più che
  l'eseguibile sia scritto bene se la cartella è giusta.
- **Playnite:** il database (LiteDB 4) si legge pagina per pagina, come lo
  scrive Playnite. Un gioco con una scheda lunga, che LiteDB spezza su più
  pagine, ora si trova (la 3.x lo perdeva: sul database vero di Matteo
  trovava 22 giochi, la 4.0 ne trova 50, compresi tutti i 22); un gioco
  cancellato, i cui byte restano nello spazio libero di una pagina, non
  compare più. Un file che non è LiteDB 4 si cerca come faceva la 3.x
  (campo `Name`), ma il documento si legge con le regole BSON: due giochi
  vicini ora si trovano tutti e due, un documento rotto viene saltato
  (nella 3.x poteva bloccare il programma).
- **Launcher:** `witcher3.exe` non viene più scambiato per il launcher
  itch.io, né `ACOrigins.exe` per Origin: il nome del launcher deve essere
  il nome del file o la sua prima parola, non un pezzo qualsiasi.
- **Anker:** un valore strano in `library.json` non rende più
  "illeggibile" il collegamento.
- **Collegamenti di SaveState:** un collegamento con `--backup` negli
  argomenti (fatto dalla 3.x o dalla 4.0) non è un gioco: da solo è
  rifiutato, in una cartella o tra altri file viene saltato. La 3.x lo
  cercava come un gioco.
- **File sparito:** un file trascinato che nel frattempo è stato cancellato
  dà "Path Error" invece di un errore interno.

## Scelte della 3.x che restano

Queste sono decisioni di prodotto, non difetti, e restano uguali:

- un `.exe` trascinato da solo su Windows viene rifiutato ("File Type Not
  Supported"), come una cartella con un solo `.exe` dentro;
- un `.url` di un launcher che non è Steam avvia la ricerca dei
  salvataggi;
- i nomi dei profili si puliscono come nella 3.x ("Play Celeste® Launcher"
  diventa "Celeste");
- liste nere: programmi Steam che non sono giochi (runtime, server
  dedicati), voci di Playnite che non sono giochi (Discord, Wikipedia...);
- l'ordine dei giochi: Steam nell'ordine delle librerie, Heroic per negozio
  (aggiunti a mano, Epic, GOG, Amazon), un nome ripetuto compare una volta.

## Steam Cloud e Minecraft (fase 4)

- **Steam Cloud**: stessa domanda allo store e stessa cache della 3.x
  (`steam_cloud_utils.py`). Una risposta mancata non si scrive come "no
  per sempre": resta sconosciuta e si richiede (test
  `differs_from_3x_a_failed_answer_is_asked_again`).
- **Minecraft**: il nome del mondo si legge dal `level.dat` come lo scrive
  Minecraft (NBT big-endian, gzip o no, testo in "UTF-8 modificato" di
  Java), con un lettore piccolo che si ferma su file strani invece di
  leggere all'infinito; la 3.x usava `nbtlib`. Per Prism si leggono
  `prismlauncher.cfg` (`InstanceDir`) e il nome dell'istanza da
  `instance.cfg` (test
  `differs_from_3x_prism_instances_use_their_name_and_folder_setting`).

## Limiti

- Xbox: solo i giochi nella cartella dell'app Xbox (`XboxGames`), non
  quelli vecchi in `WindowsApps`, che Windows non lascia leggere.
- Epic, Ubisoft e EA: scritti sul formato noto dei loro file e provati con
  dati inventati, non ancora su un PC con quei giochi installati.
- Le ROM elencate da Playnite, tutte nella stessa cartella, non sono
  giochi installati: le trovano gli emulatori.

- Playnite: si leggono i file LiteDB 4 (Playnite 10). Un formato diverso
  (per esempio un futuro LiteDB 5) si cerca come faceva la 3.x, e un gioco
  più lungo di 8 KB lì non si trova.
- File `.url` con lettere fuori dalla code page di Windows: Windows scrive
  il link anche in UTF-7 nella sezione `[InternetShortcut.W]`; la 4.0, come
  la 3.x, legge solo `[InternetShortcut]`.
- I test solo Linux (`.desktop`, eseguibili) girano nella CI su Ubuntu, non
  su Windows.

## Test

```
cd rust
set CARGO_TARGET_DIR=target/sources
cargo test -p ss-sources
```

- `tests/parity.rs` costruisce 7 "mondi" finti (`tests/fixtures/sources/cases.json`)
  e confronta la 4.0 con le risposte della 3.x salvate in
  `tests/parity/sources/*.json`. Le differenze volute sono in
  `KNOWN_DIFFERENCES`: se una smette di essere diversa, o non viene più
  controllata, il test fallisce.
- Per rigenerare le risposte della 3.x (serve Python con le librerie della
  3.x; lavora solo nella cartella `target/sources-sandbox`):

```
cargo run -p xtask -- parity-sources
```

- Confronto sui collegamenti veri di una cartella (solo lettura: la
  cartella viene controllata prima e dopo, ogni scrittura fuori da
  `target/sources-real/sandbox` viene bloccata; usa lo Steam, Heroic e
  Playnite veri del PC). Il risultato va in `target/sources-real/report.txt`
  e non si mette mai nel repository:

```
cargo run -p xtask -- parity-sources --real-folder "%USERPROFILE%\Desktop\games"
```
