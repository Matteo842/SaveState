# ss-model

**Cosa fa:** i tipi dei dati di SaveState (profilo, gruppo, impostazioni) e la
lettura di tutti i formati della 3.x di `game_save_profiles.json` e
`settings.json`. Non tocca mai il disco: trasforma testo JSON in valori con
tipo e viceversa. Trovare, leggere e scrivere i file è compito di `ss-store`.

**Stato:** fase 1, profili e impostazioni fatti. Il manifest dei backup arriva
con `ss-archive`.

**Dipende da:** nessun altro crate di SaveState (solo `serde_json`, `uuid`,
`thiserror`).

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.

## File

| File | Contenuto |
|---|---|
| `src/profile.rs` | i tipi: `Profile`, `ProfileKind` (salvataggi o gruppo), `SaveSource` (file o emulatore), `EmulatorSave`, `Overrides`, `AutoBackup`, `Group`, `ProfileSet` |
| `src/profiles_file/` | lettura (`read.rs`), regole dei gruppi (`groups.rs`) e scrittura (`write.rs`) di `game_save_profiles.json` |
| `src/settings.rs` | `settings.json`: campi del backup con tipo, il resto conservato così com'è |
| `src/effective.rs` | impostazioni effettive: gruppo > profilo > globali |
| `src/sanitize.rs` | nome della cartella dei backup, uguale a `sanitize_foldername` della 3.x |
| `src/ids.rs` | `ProfileId` (UUID), `FolderName`, `EmulatorKey`, `TitleId` |
| `src/json.rs` | piccoli aiuti per leggere il JSON con la stessa tolleranza del Python |
| `tests/config_v3.rs` | test sulle fixture in `rust/tests/fixtures/config-v3/` |
| `tests/parity_3x.rs` | test differenziali: stessi risultati del Python 3.x (file in `rust/tests/parity/`), con l'elenco delle differenze volute |

## Formati letti e scritti

- **Letti:** formato piatto più vecchio (`nome → percorso`), v1 della 3.x
  (`{"__metadata__": {"version": 1}, "profiles": {...}}`), v2 della 4.0.
- **Scritto:** solo v2. Stesso involucro della 3.x con `version: 2`; ogni
  profilo ha un `profile_id` (UUID); i gruppi elencano i membri per id in
  `members` invece che per nome in `profiles`; `member_of_group` non si
  scrive più (l'appartenenza si ricava dal gruppo). Si scrive solo `paths`
  (lista), mai `path`.
- I campi che la 4.0 non usa ancora (icone, eseguibile del gioco, `id` e
  `name` degli emulatori, campi futuri) restano identici, a ogni livello:
  profilo, `overrides`, `auto_backup`, `settings` del gruppo, `__metadata__`
  e radice del file.
- Le voci che non si possono usare restano nel file così come sono e vengono
  segnalate (`unreadable`).

## Come sceglie il tipo di salvataggio (stesse regole della 3.x)

| Profilo 3.x | Tipo 4.0 |
|---|---|
| nessun `emulator` | `Files { paths }` |
| `emulator == "PCSX2"` + `save_dir` + lista `paths` | `Pcsx2Memcard { card = primo percorso, save_dir }` |
| `emulator` "ymir" (maiuscole libere) + `saturn_save_id` + un file `bup-int.bin` o `bup-ext*` tra i percorsi | `YmirBup` |
| `emulator` "xemu" + `title_id` (o `id`) di 8 caratteri | `XemuTitle { hdd = hdd_path o il primo .qcow2, title_id }` |
| ogni altro emulatore | `Plain { emulator, paths }` (backup come file normali) |

## Differenze volute dalla 3.x (ognuna ha un test `differs_from_3x_*`)

- Le voci del formato vecchio si leggono anche se la cartella non esiste: il
  controllo si fa al backup. La 3.x le scartava e le perdeva al salvataggio.
- Le voci illeggibili restano nel file; la 3.x le perdeva al salvataggio.
- Valori non validi in `paths` (numeri, testo vuoto, radice del disco) si
  tolgono con un avviso; la 3.x li teneva e il backup silenzioso andava in
  errore.
- Il nome del profilo non conta per DuckStation: nella 3.4 la regola del
  prefisso `DuckStation - ` non scatta mai, perché tutti i punti che avviano
  un backup passano una lista di percorsi.
- Un profilo il cui `member_of_group` nomina un gruppo che non lo elenca
  resta visibile nella lista (la 3.x lo nascondeva).
- `settings.json` rotto è un errore, non un primo avvio (bug 11).
- `check_free_space_enabled` del profilo vale per ogni tipo di backup (nella
  3.x solo per il pulsante Backup singolo).

## Avvisi alla lettura (`ProfileIssue`)

Ogni avviso dice cosa è stato fatto: cartella di backup assegnata, cartella
non sicura (`..`) sostituita, percorsi non validi tolti, membri di gruppo
mancanti o che sono gruppi, profilo in più gruppi (resta in quello del suo
`member_of_group`), gruppo vuoto, profili che condividono la stessa cartella
di backup (confronto senza maiuscole, come Windows), voce illeggibile.

## Comandi

Da `rust/`:

| Comando | Cosa fa |
|---|---|
| `cargo test -p ss-model` | tutti i test del crate |
| `cargo clippy -p ss-model --all-targets -- -D warnings` | controllo di qualità |
