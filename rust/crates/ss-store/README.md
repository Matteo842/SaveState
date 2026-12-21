# ss-store

**Cosa fa:** trova, legge e scrive la configurazione di SaveState
(`settings.json` e `game_save_profiles.json`).

- Decide dove sta la configurazione: `--config-dir`, cartella portable
  indicata dal puntatore accanto al programma, oppure AppData.
- Scrive i file in modo atomico.
- Prima della prima modifica copia i file 3.x in `backup-v3/`.
- Scrive lo specchio `.savestate` nella cartella dei backup.
- Legge `locked_backups.json` della 3.x (il backup bloccato di ogni
  profilo). Se il file c'è ma non si legge lo dice, invece di fare finta che
  non ci sia niente di bloccato: così la rotazione non cancella per errore il
  backup bloccato.

La lettura del JSON e i tipi dei dati sono in `ss-model`: questo crate si
occupa solo di file e cartelle.

**Stato:** fase 1, configurazione fatta. Preferiti, note e lock (un unico
`library.json`) e cambio di modalità AppData ↔ portable arrivano con la GUI.

**Dipende da:** `ss-model`, più `jiff` (data e ora locali per i nomi dei
file), `serde_json`, `uuid`, `thiserror`. Nei test: `tempfile`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.2 e §3.3.

## File

| File | Contenuto |
|---|---|
| `src/env.rs` | `Env`: cartella del programma, `APPIMAGE`, AppData, cartella dei backup proposta (stessa regola della 3.x: `D:` se c'è) |
| `src/location.rs` | `ConfigLocation::resolve`: l'unico posto che decide dove sta la configurazione |
| `src/store.rs` | `ConfigStore`: lettura dei due file, salvataggio con lock, copia 3.x, scrittura atomica, specchio |
| `src/atomic.rs` | scrittura atomica: file temporaneo nella stessa cartella, `fsync`, rinomina, nuovi tentativi se un altro programma tiene il file |
| `src/mirror.rs` | specchio `.savestate` con le copie datate (`mirror_rotation_keep`) |
| `src/backup_v3.rs` | copia dei file 3.x in `backup-v3/<data_ora>/` |
| `src/stamp.rs` | data e ora nei formati dei nomi (`20261212_170550`) |
| `src/locked.rs` | lettura di `locked_backups.json` (solo lettura: scriverlo arriva con la GUI) |
| `tests/location.rs` | tabella dei casi di `ConfigLocation::resolve` |
| `tests/store.rs` | lettura, salvataggio, specchio, due scrittori insieme |

## Dove sta la configurazione

I casi, in ordine:

1. `--config-dir` (test e casi speciali).
2. Puntatore `.savestate_portable.json` accanto al programma (su Linux accanto
   al file `.AppImage`) → `<cartella backup>/.savestate`.
3. Nessun puntatore valido, `settings.json` in AppData assente o con
   "portable" acceso, e `<cartella backup proposta>/.savestate/settings.json`
   con "portable" acceso → quella cartella, **solo in lettura**.
4. AppData (`%LOCALAPPDATA%\SaveState`, `$XDG_DATA_HOME/SaveState`).

`resolve` legge e basta: non crea cartelle. Quello che trova di strano (puntatore
rotto, "portable" acceso in AppData ma senza puntatore) lo mette in `notes`,
per `doctor` e per il log. `portable_pointer_path` dice dove sta il
puntatore (accanto al programma, o all'AppImage): lo usa `savestate-cli
portable` per scriverlo o cancellarlo.

## Salvataggio

Ogni modifica passa da `update_settings` o `update_profiles`, sempre in questo
ordine:

1. Lock sul file `config.lock`. Un secondo SaveState (GUI, CLI, scorciatoia)
   aspetta fino a 10 secondi.
2. Rilegge il file dal disco e applica la modifica a quello che c'è: se un
   altro SaveState ha salvato nel frattempo, la sua modifica non si perde.
   Gli id dei profili sono gli stessi a ogni lettura, anche in un file 3.x
   (vedi il README di `ss-model`), quindi la modifica trova il profilo per id.
3. Se il file da sostituire è ancora in formato 3.x, copia tutti i file 3.x
   (impostazioni, profili, preferiti, cloud, lock, note) in
   `backup-v3/<data_ora>/`. Se la copia fallisce, il salvataggio si ferma.
4. Scrittura atomica.
5. Specchio nella cartella dei backup, con gli stessi byte. In modalità
   portable non serve: la configurazione è già lì.

Lo specchio contiene solo `settings.json` e `game_save_profiles.json`: mai
password. Se all'avvio il file principale mancava o era rotto e uno specchio
esiste già, lo specchio non viene toccato per tutta la sessione, perché
potrebbe essere l'unica copia buona.

## File che non si leggono

| Caso | Cosa succede |
|---|---|
| file assente | impostazioni predefinite; è il primo avvio solo in AppData (o `--config-dir`) |
| JSON rotto | copia accanto come `<nome>.corrupt-<data_ora del file>` (una sola per versione rotta), impostazioni predefinite, il prossimo salvataggio lo sostituisce |
| scritto da una SaveState più nuova | letto così com'è, salvataggio rifiutato |
| non leggibile (permessi, disco) | salvataggio rifiutato |

## Differenze volute dalla 3.x

Ognuna ha un test con il nome che inizia per `differs_from_3x_`, tranne
`saved_at` (controllato in `src/stamp.rs`).

- `settings.json` rotto non è un primo avvio (bug 11): niente procedura
  iniziale che lo sovrascrive.
- Il puntatore accanto al programma vince anche se AppData dice "portable
  spento". La 3.x in quel caso usava AppData.
- La cartella `<backup proposta>/.savestate` si usa solo se AppData manca o
  dice "portable", e solo in lettura. La 3.x la usava anche con AppData
  "portable spento", e ci scriveva.
- Un puntatore con un percorso relativo vale rispetto alla cartella del
  puntatore. La 3.x lo prendeva rispetto alla cartella corrente, che cambia a
  seconda di come si avvia il programma.
- Un file che inizia con il BOM (vecchio Blocco note) si legge. La 3.x lo
  considerava rotto.
- In modalità portable un `settings.json` assente non è un primo avvio: di
  solito il disco dei backup non è ancora collegato. La 3.x aspettava 15
  secondi e poi partiva la procedura iniziale.
- Lo specchio si scrive solo dopo il file principale, dagli stessi byte, e
  senza `cloud_settings.json`. La 3.x lo copiava anche all'avvio con
  `shutil.copy2`, anche da un file principale rotto.
- `saved_at` ha il fuso orario (`2026-12-12T17:05:50+01:00`). La 3.x non lo
  rileggeva mai.

## Comandi

Da `rust/`:

| Comando | Cosa fa |
|---|---|
| `cargo test -p ss-store` | tutti i test del crate |
| `cargo test -p ss-store --test location` | solo la tabella di `resolve` |
