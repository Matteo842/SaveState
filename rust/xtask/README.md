# xtask

**Cosa fa:** attività di sviluppo del workspace Rust. Non finisce mai
nell'app: serve solo a chi lavora alla 4.0. Si lancia dalla cartella `rust/`
con `cargo xtask <attività>` (l'alias è in `rust/.cargo/config.toml`).

## `cargo xtask parity-export`

Fa girare il **Python 3.x vero** sulle fixture di
`rust/tests/fixtures/config-v3/` e sui casi di
`rust/tests/fixtures/archive/cases.json`, e salva quello che calcola in
`rust/tests/parity/`. I test Rust (`crates/ss-model/tests/parity_3x.rs`,
`crates/ss-archive/tests/parity_3x.rs`) leggono quei file e controllano che
Rust dia gli stessi risultati. I test non
lanciano Python: per questo funzionano anche in CI.

Cosa salva oggi:

- `config/<caso>.json`: impostazioni lette da `load_settings`, profili letti da
  `load_profiles`, e per ogni profilo cartella di backup, visibilità nella
  lista, membri del gruppo e impostazioni effettive, calcolati dalle funzioni
  della 3.x;
- `sanitize.json`: `sanitize_foldername` su 323 nomi (23 scelti a mano, 300
  casuali con seme fisso);
- `archive/<caso>.json`: per ogni albero di salvataggi inventato, prima Rust
  (`ss-archive`) fa il backup nella sandbox; poi la 3.x fa il suo backup con
  `perform_backup`, legge i due zip (`validate_backup_zip`, `testzip`) e li
  ripristina tutti e due con `perform_restore`, ogni volta dopo aver cambiato
  un file e aggiunto un file estraneo. Salva i file di ogni zip e l'albero
  dopo ogni ripristino;
- `archive/<caso>.zip`: lo zip fatto dalla 3.x, per i test di ripristino in
  Rust. Per averlo uguale a ogni export, lo script fissa l'orologio di
  `core_logic` (`datetime.now()`) e le date dei file, e nel manifest
  sostituisce il percorso della sandbox con `<SANDBOX>`.

### Sicurezza (sandbox)

- Ogni caso gira in una cartella sua: `rust/target/parity-sandbox/<caso>/`,
  cancellata alla fine (`--keep-sandbox` per guardarla).
- `LOCALAPPDATA`, `APPDATA`, `TEMP`, `HOME`, `USERPROFILE` e le cartelle XDG
  puntano dentro la sandbox.
- I salvataggi dei casi d'archivio sono inventati e stanno in
  `<sandbox>/saves`; lo script controlla che ogni percorso da salvare o
  ripristinare sia lì dentro.
- Lo script Python (`python/parity_export.py`) imposta
  `config.BACKUP_BASE_DIR` e `settings_manager._RUNTIME_CONFIG_DIR_OVERRIDE`
  **prima** di importare `core_logic`, poi controlla che file dei profili,
  cartella di configurazione, AppData, cartella temporanea, home e cartella dei
  backup stiano tutti nella sandbox. Se uno è fuori si ferma prima di leggere
  o scrivere qualunque cosa.
- `backup_base_dir` delle impostazioni viene spostato nella sandbox (la 3.x
  crea quella cartella quando legge le impostazioni).
- La pulizia delle icone orfane di `load_profiles` è sostituita da una
  funzione vuota: non può cancellare niente.
- I pacchetti Python (PySide6, thefuzz, ...) si leggono dalla cartella utente
  vera (`site-packages` in `%APPDATA%`), solo in lettura.

### Requisiti

Python 3.x con i pacchetti di `requirements.txt` della 3.x (lo stesso Python
con cui si avvia SaveState dal codice). Opzione `--python <eseguibile>` per
sceglierne un altro.

### Quando rilanciarlo

Quando cambiano le fixture o il codice Python della 3.x. I file in
`rust/tests/parity/` vanno nel repository: un cambio di comportamento della
3.x si vede nel diff.

## `cargo xtask parity-platform`

Fa girare il codice 3.x dei collegamenti, degli script Playnite/Heroic e
dell'avvio con il sistema (`common/shortcut_utils.py`,
`common/autostart_utils.py`) su percorsi del programma e nomi di profilo
fissi, e salva il testo che scrive in `rust/tests/parity/platform/platform.json`.
Lo legge `crates/ss-platform/tests/parity_3x.rs`: ogni caso deve essere
uguale, tranne quelli in `DIFFERS` (differenze volute, ognuna con il suo test
`differs_from_3x_*`).

La 3.x gira come programma pacchettizzato; Python gira su Windows, quindi i
casi Linux (`.sh`, `.desktop`) sono simulati (`platform.system()` sostituito,
fine riga LF). Scrive solo nella sandbox `rust/target/platform-sandbox/`
(cancellata alla fine, `--keep-sandbox` per tenerla) e nel file JSON: mai il
Desktop, il registro o la cartella autostart veri. Stesse opzioni di
`parity-export`.

## `cargo xtask parity-updater`

Fa girare due funzioni pure dell'updater 3.x (`managers/update_manager.py`):
`_compare_tags` su ogni coppia di una lista fissa di tag (quelli usati da
SaveState, gli esempi del codice, pre-release, testo rotto) e
`_pick_release_asset` per Windows e Linux su liste fisse di file. Salva le
risposte in `rust/tests/parity/updater/updater.json`, che legge
`crates/ss-updater/tests/parity_3x.rs`: stesso ordine per ogni coppia, tranne
quelle con una pre-release (differenza voluta, test `differs_from_3x_*`).

Nessuna richiesta di rete e nessun download: solo le due funzioni, nella
sandbox `rust/target/updater-sandbox/` (cancellata alla fine,
`--keep-sandbox` per tenerla). Stesse opzioni di `parity-export`.
