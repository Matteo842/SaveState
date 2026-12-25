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
| `src/changes.rs` | che cosa cambia in un salvataggio, prima e dopo: le righe del log |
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
3. Se il file da sostituire è ancora in formato 3.x, controlla che ci sia la
   copia dei file 3.x (sotto). Se manca la fa; se non riesce, il salvataggio
   si ferma.
4. Scrittura atomica.
5. Specchio nella cartella dei backup, con gli stessi byte. In modalità
   portable non serve: la configurazione è già lì.

### La copia dei file 3.x (`backup-v3/`)

`ConfigStore::safety_copy` la fa al primo avvio della finestra, prima di
qualunque scrittura; `ss-service` la controlla prima di ogni modifica.

- **Cosa copia:** `settings.json`, `game_save_profiles.json` (anche i
  gruppi), `favorites_status.json`, `cloud_settings.json`,
  `locked_backups.json`, `profile_notes.json`, `backup_notes.json`,
  `steam_cloud_cache.json` e la cartella `custom_icons/`. Non copia
  `google_drive_token.pickle`: la 4.0 non lo tocca mai, quindi resta al suo
  posto.
- **Quando serve:** finché impostazioni o profili sono in formato 3.x, o
  `cloud_settings.json` contiene password (la 4.0 le toglie da sola).
- **Una volta sola:** se una copia ha già quei file, uguali, non se ne fa
  un'altra. Una copia non viene mai sovrascritta: se la 3.x viene usata di
  nuovo, la copia nuova ha la sua cartella.
- **Intera o niente:** si riempie una cartella `.partial`, ogni file viene
  scritto sul disco e riletto, poi la cartella prende il suo nome.
- Può contenere le password in chiaro della 3.x: resta nella cartella di
  configurazione, con gli stessi permessi, e nel log va solo il percorso.
- `<data_ora>.told`, accanto alla copia: l'utente sa già dov'è.

Lo specchio contiene solo `settings.json` e `game_save_profiles.json`: mai
password. Se all'avvio il file principale mancava o era rotto e uno specchio
esiste già, lo specchio non viene toccato per tutta la sessione, perché
potrebbe essere l'unica copia buona.

**Nel log:** ogni salvataggio confronta il prima e il dopo e scrive una riga
per ogni valore cambiato (`Setting max_backups: 3 -> 5`). Sta qui, e non in
chi chiama, così nessuna modifica può passare senza lasciare traccia.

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

Dalla cartella principale:

| Comando | Cosa fa |
|---|---|
| `cargo test -p ss-store` | tutti i test del crate |
| `cargo test -p ss-store --test location` | solo la tabella di `resolve` |
