# savestate-cli

**Cosa fa:** il programma a riga di comando di SaveState. Lo usano i test, la
diagnostica e gli utenti esperti. Passa dallo stesso motore (`ss-engine`)
della futura GUI: stessi controlli, stessa rotazione, stesso ripristino. Non
viene distribuito da solo: l'eseguibile finale `SaveState.exe` conterrà gli
stessi comandi sotto `SaveState.exe cli ...`.

**Stato:** fase 1: `list`, `backup`, `restore`, `export-json`, `doctor`.
Fase 4: `lock`, `unlock`, `delete-backup`, `cloud ...`, `auto-backup ...`,
`--backup`, `shortcut`, `playnite-script`, `heroic-script`, `autostart`,
`open-folder`, `update ...` (l'elenco completo con `--help`; cosa fa la CLI
rispetto alla 3.x: `docs/rust-rewrite/10-uscita-fase-4.md`). `detect` non
c'è ancora (vedi lo stesso documento); `migrate` non serve: la 4.0 legge e
scrive i file della 3.x così come sono.

**Dipende da:** `ss-model`, `ss-store`, `ss-archive`, `ss-engine`, più `jiff`
(date) e `serde_json`. Nei test: `tempfile`. Gli argomenti si leggono senza
librerie esterne (`src/args.rs`).

**Riferimenti:** `docs/rust-rewrite/05-build-firma-rilascio.md` §2.1,
`docs/rust-rewrite/02-architettura-rust.md` §8.

## Comandi

| Comando | Cosa fa |
|---|---|
| `list` | i profili, con il numero di backup e la data dell'ultimo; i gruppi con i membri sotto |
| `list <profilo>` | i backup di un profilo, dal più recente, con `[locked]` su quello bloccato |
| `backup <profilo>...` | backup dei profili indicati (un gruppo fa il backup dei suoi membri) |
| `backup --all` | backup di tutti i profili (come Backup All) |
| `restore <profilo>` | **mostra** cosa verrebbe ripristinato dall'ultimo backup (di ogni membro, per un gruppo) |
| `restore <profilo> --yes` | ripristina davvero |
| `restore <profilo> --archive <zip> --yes` | ripristina uno zip scelto |
| `lock <profilo> <zip>` | blocca quel backup: la rotazione non lo cancella mai (uno per profilo, come la 3.x) |
| `unlock <profilo>` | il profilo non ha più un backup bloccato |
| `delete-backup <profilo> <zip>...` | **mostra** quali backup verrebbero cancellati; con `--yes` li cancella (quello bloccato resta) |
| `export-json` | quello che la 4.0 ha letto dalla configurazione, in JSON |
| `doctor` | versione, cartelle in uso, stato dei file, spazio libero, avanzi di un crash |

Opzioni:

- `--config-dir <cartella>`: usa questa cartella di configurazione. Senza,
  la cartella si cerca come farà la GUI (puntatore portable, poi AppData).
- `--skip-missing` (con `backup`): continua senza i percorsi che non esistono.
- `--skip-unreadable` (con `backup`): continua senza i file che non si aprono.
- `--` prima di un nome di profilo che comincia con `-`.
- I percorsi (`--config-dir`, `--sandbox`, `--archive`, `--folder`, `--exe`,
  `--save-path`, gli zip di `lock` e `delete-backup`) possono essere
  relativi: valgono dalla cartella in cui si lancia il comando.

Codici di uscita: `0` tutto fatto, `1` qualcosa è fallito o è stato saltato,
`2` comando scritto male.

## Sicurezza

- `restore` senza `--yes` non cambia niente: mostra solo quali cartelle
  verrebbero sostituite.
- `list`, `export-json`, `doctor` e `restore` senza `--yes` non scrivono
  niente (un test lo controlla confrontando tutti i file prima e dopo).
- Un nome di profilo sbagliato in `backup` ferma tutto prima di cominciare.
- `doctor` non stampa segreti (nella fase 1 non ce ne sono ancora).

## export-json

Le parti `settings` e `profiles` hanno gli stessi nomi dell'uscita della 3.x
in `cargo xtask parity-export` (`backup_folder_name`, `visible`,
`group_members`, `effective`, ...). Così si possono confrontare la 3.x e la
4.0 sugli stessi file. In più ci sono `handler` (quale gestore userà il
profilo), la cartella di configurazione scelta, i profili non usabili, gli
avvisi letti e i backup bloccati.

## doctor

Stampa:

- versione, sistema e cartella di configurazione, con il motivo della scelta;
- stato di `settings.json` e `game_save_profiles.json` (letto, mancante,
  rotto con la copia `.corrupt-`, troppo nuovo); gli avvisi uno per uno, i
  passi di migrazione previsti solo contati;
- `locked_backups.json`: quanti backup bloccati, o se non si legge;
- cartella dei backup e spazio libero;
- quanti profili, gruppi, profili non usabili e profili che aspettano un
  gestore di emulatore;
- avanzi di un crash: cartelle `.savestate-pending-...` e
  `.savestate-previous-...` accanto ai salvataggi, file `.zip.tmp` nelle
  cartelle dei backup.

## File

| File | Contenuto |
|---|---|
| `src/main.rs` | testo di aiuto, scelta del comando, codici di uscita |
| `src/args.rs` | lettura degli argomenti |
| `src/config.rs` | apertura della configurazione, ricerca di un profilo per nome |
| `src/list.rs` | `list` |
| `src/backup.rs` | `backup` |
| `src/restore.rs` | `restore` |
| `src/export.rs` | `export-json` |
| `src/doctor.rs` | `doctor` |
| `src/manage.rs` | `lock`, `unlock`, `delete-backup` (tramite `ss-service`) |
| `src/text.rs` | dimensioni (`1.5 MB`), date, motivi dei profili saltati |
| `tests/cli.rs` | avvia il programma vero in una cartella temporanea e controlla cosa stampa e cosa cambia sul disco |
| `tests/manage.rs` | `lock`, `unlock`, `delete-backup` su una sandbox temporanea |

## Prova

Dalla cartella `rust/`:

```powershell
cargo run -p savestate-cli -- --help
```

```powershell
cargo test -p savestate-cli
```

Tutti i test passano `--config-dir` dentro una cartella temporanea e
spostano lì anche `LOCALAPPDATA` e `HOME`: non possono vedere né cambiare la
configurazione vera.
