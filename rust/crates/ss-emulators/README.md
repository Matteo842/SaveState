# ss-emulators

**Cosa fa:** gli emulatori. Dice se un file trascinato è un emulatore (e
quale), trova dove l'emulatore tiene i suoi dati e fa l'elenco dei giochi
con la cartella dei salvataggi di ognuno.

- **Riconoscimento di tutti i 32 emulatori della 3.x** e dei 56 "noti ma
  non supportati" (suyu, sudachi, Ryubing, ...): stesse parole chiave,
  stesso ordine, stesse regole della 3.x (`emulator_manager.py`). Sono
  scelte di Matteo e restano identiche: Lichii ed Eglantine prima di Eden,
  Azahar controllato per primo, `launcher.exe` di KytyPS5 solo con
  `kyty_emulator.exe` accanto.
- **Giochi e salvataggi: per ora solo la famiglia yuzu**: yuzu, Citron,
  Eden, Eglantine, Lichii. Per gli altri emulatori la risposta è
  `EmulatorScan::NotPorted` (arrivano una sessione per emulatore).
- Nomi dei giochi Switch dal database dei titoli (24.742 titoli, convertiti
  dalla 3.x) o dal file `control.nacp`.

**Stato:** fase 3. Confrontato con la 3.x su 15 situazioni inventate (vedi
"Test"). Usato dalla GUI tramite `ss-service` (`src/emulators.rs`).

**Dipende da:** `ss-sources` (il tratto `EmulatorProbe`, `Environ`/`Os`,
il lettore dei `.lnk`), `ss-model` (`EmulatorSave`), `serde_json` (solo per
le fixture). Nei test: `tempfile`.

**Non fa:** non crea profili e non mostra finestre (lo fa la GUI con
`ss-service`); non legge il registro di Windows.

## Come è fatto: una cassetta degli attrezzi + un file per famiglia

Regola di Matteo: quello che tutti gli emulatori ripetono si scrive **una
volta sola** in `src/toolbox/`; ogni emulatore dice solo cosa ha di
speciale. Una famiglia di fork sta in **un solo file** e le differenze tra
i fork sono dati (elenchi di cartelle, nomi), non codice copiato.

| File | Contenuto |
|---|---|
| `src/lib.rs` | tipi comuni: `EmuContext` (sistema e variabili), `EmulatorAdapter` (il contratto di ogni emulatore), `EmulatorScan`, `EmulatorGame` |
| `src/registry.rs` | i 32 emulatori della 3.x in ordine, i 56 non supportati, le due regole di riconoscimento della 3.x |
| `src/probe.rs` | `Emulators`: implementa `EmulatorProbe` di `ss-sources` e `find_profiles` |
| `src/yuzu.rs` | yuzu e tutti i fork: la tabella `MEMBERS` (cartelle di ognuno) e la ricerca |
| `src/toolbox/places.rs` | dove stanno i dati: cartella portatile, `%APPDATA%`, cartelle XDG, Flatpak, macOS |
| `src/toolbox/qt_ini.rs` | file di configurazione Qt (`qt-config.ini`) letti come li scrive Qt |
| `src/toolbox/saves.rs` | elenco delle cartelle di salvataggio (ordinate, id controllati) |
| `src/toolbox/titles.rs` | database dei titoli incorporato nel programma |
| `src/toolbox/nacp.rs` | `control.nacp` di Switch: il nome del gioco |
| `src/toolbox/names.rs` | pulizia dei nomi |
| `src/fixture.rs` | costruisce le cartelle finte dei test di confronto |
| `data/titles/switch.tsv` | titoli Switch: `ID<TAB>nome`, ordinati (generato, non toccare a mano) |
| `tests/parity.rs` | confronto con la 3.x |
| `tests/drop.rs` | un `eden.exe` trascinato, dal `handle_drop` vero fino ai giochi |

Per aggiungere un emulatore: un file `src/<famiglia>.rs` con i suoi dati
(nomi delle cartelle, schema delle cartelle di salvataggio) che usa la
cassetta degli attrezzi, poi `adapter: Some(...)` nella sua riga di
`EMULATORS`. Se serve un attrezzo nuovo (cartella `%LOCALAPPDATA%`,
`Documenti`, un altro formato di configurazione), va in `src/toolbox/`.

### Dove cerca la famiglia yuzu

Per ogni emulatore della famiglia, in ordine (ogni posto che esiste):

1. cartella portatile accanto all'eseguibile: `nand` lì accanto, in
   `user/` (lo schema portatile vero di yuzu) o in `Release/user/` (Citron);
2. le cartelle standard dei suoi nomi, la propria per prima:

   | Emulatore | Cartelle | Senza "(… Folder)" nel nome |
   |---|---|---|
   | yuzu | yuzu, citron | — |
   | Citron | citron, yuzu | — |
   | Eden | eden, yuzu | eden |
   | Eglantine | eglantine, eden, yuzu | eglantine |
   | Lichii | lichii, eglantine, eden, yuzu | lichii, eglantine |

   Windows `%APPDATA%\<nome>`; Linux `$XDG_DATA_HOME/<nome>`,
   `$XDG_CONFIG_HOME/<nome>` e per yuzu anche Flatpak
   (`~/.var/app/org.yuzu_emu.yuzu/data|config/yuzu`); macOS
   `~/Library/Application Support/<nome>`;
3. la cartella NAND scelta nelle impostazioni dell'emulatore
   (`qt-config.ini`, `[Data Storage] nand_directory`).

Ogni cartella NAND si guarda una volta sola. I salvataggi sono in
`nand/user/save/0000000000000000/<utente>/<title id>`.

## Cosa chiama la GUI

In `ss-service` (`src/drop.rs`, `identify_drop`), al posto di
`&NoEmulators`:

```rust
let emulators = ss_emulators::Emulators::from_process();
let ctx = DropContext { emulators: &emulators, /* resto uguale */ };
```

Quando `handle_drop` risponde `DropOutcome::Emulator { key, target, .. }`:

```rust
match emulators.find_profiles(&key, &target) {
    ss_emulators::EmulatorScan::Games(games) => { /* elenco da mostrare */ }
    ss_emulators::EmulatorScan::NotPorted => { /* messaggio "notPorted" di oggi */ }
}
```

Per ogni `EmulatorGame`: `display_name()` (nome come nella 3.x),
`game_name` (senza etichetta), `folder_label` (`Yuzu Folder`, ...),
`title_id`, `save_folder`; `to_save()` dà l'`EmulatorSave` del nuovo
profilo. La finestra di scelta fa come la 3.x
(`dialogs/emulator_selection_dialog.py`): stesso `title_id` con etichetta
= un solo gioco con più cartelle, giochi in ordine di nome, cartelle dalla
più recente ("Latest"). L'etichetta va tradotta: le chiavi `Yuzu Folder` e
`Citron Folder` esistono già nei file di lingua della 3.x (per Eden,
Eglantine e Lichii la 3.x la mostrava in inglese).

## Differenze volute dalla 3.x

Regola per gli emulatori: il salvataggio giusto deve esserci sempre; ogni
altra differenza ha un test `differs_from_3x_*` con il motivo.

- **yuzu e Citron guardano anche la cartella l'uno dell'altro**, come la
  famiglia Eden ha sempre fatto. La 3.x guardava solo la prima cartella
  trovata, e per yuzu provava prima quella di Citron: con tutti e due
  installati i salvataggi di yuzu non si vedevano mai.
- **yuzu portatile:** lo schema vero è `user/nand` accanto all'eseguibile.
  La 3.x vedeva `user` ma cercava `nand` nel posto sbagliato e non trovava
  niente (e non guardava più `%APPDATA%`). Ora trova tutti e due.
- **NAND spostata dalle impostazioni:** ora vale per tutta la famiglia
  (prima solo per Eden e fork) e il file si legge come lo scrive Qt: una
  cartella con lettere accentate (`Mattèo`) scritta da Qt 5 come
  `Matt\xe8o` ora si trova.
- **Linux:** i salvataggi di yuzu sono in `~/.local/share/yuzu`, le
  impostazioni in `~/.config/yuzu`. La 3.x si fermava alla prima cartella
  esistente (quella delle impostazioni) e non trovava niente; idem per
  Flatpak (`data/` invece di `config/`). Ora si segue `$XDG_DATA_HOME` e le
  impostazioni si leggono dove l'emulatore le scrive.
- **Nomi:** un nome del database su due righe diventa una riga sola (26
  titoli); il `control.nacp` si legge nel punto giusto (la 3.x leggeva
  all'indirizzo sbagliato e mostrava sempre `Game (<id>)`).
- **Portatile in una cartella senza "yuzu"/"citron" nel nome:** la 3.x non
  metteva l'etichetta; ora è sempre "Yuzu Folder" / "Citron Folder".
- **Ordine dell'elenco:** cartelle ordinate per nome (la 3.x usava l'ordine
  del disco). Chi lo vede è la finestra di scelta, che riordina comunque.

## Database dei titoli

`cargo xtask convert-title-maps` legge `emulator_utils/switch_game_map.pkl`
della 3.x (decodificato con lo stesso codice Python della 3.x) e scrive
`data/titles/switch.tsv`, poi lo rilegge e controlla che ogni titolo della
3.x dia lo stesso nome. Va rilanciato solo se il `.pkl` cambia. Il file
(1,1 MB) è dentro il programma così com'è; i documenti prevedevano anche
una compressione zstd, rinviata a quando ci saranno le altre mappe (Citra,
PS4, Xenia).

## Test

```powershell
cd rust
$env:CARGO_TARGET_DIR="target/emulators"; cargo test -p ss-emulators
```

Il confronto con la 3.x (serve il Python della 3.x):

```powershell
cd rust
cargo xtask parity-emulators
```

Costruisce i 15 "mondi" di `rust/tests/fixtures/emulators/yuzu/cases.json`
(yuzu in AppData, portatile, Citron `Release/user`, Eden + yuzu, Eglantine
con NAND spostata, Lichii portatile, Linux nativo, Flatpak, XDG, nomi,
riconoscimento di 21 percorsi e collegamenti `.lnk`) in
`rust/target/emulators-sandbox/`, ci fa girare la 3.x vera e salva i
risultati in `rust/tests/parity/emulators/yuzu/`. Mai sulle cartelle vere
di Matteo.
