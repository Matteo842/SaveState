# savestate-cli

**Cosa fa:** il programma a riga di comando di SaveState. Lo usano i test, la
diagnostica e gli utenti esperti. Ogni comando passa da `ss-service`, come
la GUI: stessi controlli, stessa rotazione, stesso ripristino, stessa
sandbox. Non
viene distribuito da solo: l'eseguibile finale `SaveState.exe` conterrà gli
stessi comandi sotto `SaveState.exe cli ...`.

**Stato:** fase 1: `list`, `backup`, `restore`, `export-json`, `doctor`.
Fase 4: `lock`, `unlock`, `delete-backup`, `cloud ...`, `auto-backup ...`,
`--backup`, `shortcut`, `playnite-script`, `heroic-script`, `autostart`,
`open-folder`, `update ...`, `detect`, `new-profile`, `delete-profile`,
`group ...`, `restore --archive` senza profilo, `import-config`, `portable`,
`games`, `steam-games`, `steam-cloud`, `minecraft` (l'elenco completo con `--help`;
cosa fa la CLI rispetto alla 3.x: `docs/rust-rewrite/10-uscita-fase-4.md`).
`migrate` non serve: la 4.0 legge e scrive i file della 3.x così come sono.

**Dipende da:** `ss-service`, `ss-model`, `ss-store`, `ss-archive`,
`ss-engine`, `ss-sources` (il tipo del "drop" di `detect`), più `jiff` (date)
e `serde_json`. Nei test: `tempfile` e `flate2` (il `level.dat` gzip del
mondo Minecraft di prova). Gli argomenti si leggono senza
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
| `restore --archive <zip>` | uno zip senza profilo (per esempio di un profilo cancellato): **mostra** dove tornerebbe, cioè nelle cartelle scritte nel suo manifest; con `--yes` lo ripristina |
| `lock <profilo> <zip>` | blocca quel backup: la rotazione non lo cancella mai (uno per profilo, come la 3.x) |
| `unlock <profilo>` | il profilo non ha più un backup bloccato |
| `delete-backup <profilo> <zip>...` | **mostra** quali backup verrebbero cancellati; con `--yes` li cancella (quello bloccato resta) |
| `export-json` | quello che la 4.0 ha letto dalla configurazione, in JSON |
| `doctor` | versione, cartelle in uso, stato dei file, spazio libero, avanzi di un crash |
| `detect <cartella\|programma\|collegamento>` | come trascinarlo sulla finestra: il gioco e le cartelle dei salvataggi trovate (la migliore per prima), oppure l'emulatore e i suoi giochi, con tutte le cartelle di ognuno; non cambia niente |
| `detect ... --add` | crea anche il profilo (o i profili dell'emulatore) che la finestra proporrebbe per primo |
| `new-profile <nome> <cartella>` | crea un profilo con quella cartella dei salvataggi |
| `delete-profile <profilo>` | **mostra** cosa verrebbe cancellato; con `--yes` cancella il profilo o il gruppo. I backup restano sempre; la cartella dei backup va via solo se è vuota; i membri di un gruppo tornano profili normali |
| `group create <nome> <profilo>...` | crea un gruppo (`--set max_backups=3` ecc. per le sue impostazioni) |
| `group rename <gruppo> <nome>` | rinomina un gruppo |
| `group members <gruppo> <profilo>...` | la nuova lista completa dei membri |
| `group settings <gruppo> --set chiave=valore...` | impostazioni del gruppo: `max_backups`, `compression` (`standard`, `maximum`, `stored`), `max_source_size_mb` (`-1` = senza limite); `--off` le spegne |
| `group delete <gruppo>` | come `delete-profile <gruppo>` |
| `import-config` | **mostra** cosa farebbe; con `--yes` prende la configurazione da `<cartella backup>/.savestate` (i file sostituiti restano come `.bak-<data>`) |
| `portable on\|off` | **mostra** cosa farebbe; con `--yes` sposta la configurazione in `<cartella backup>/.savestate` (con il puntatore accanto al programma, o accanto a `--exe`) o di nuovo nella cartella per utente |
| `games` | i giochi installati di tutti i launcher (Steam, GOG, Epic, Ubisoft, EA, Xbox, Heroic, Playnite), ognuno una volta sola, con il profilo che hanno già; `--saves` cerca anche i salvataggi di quelli senza profilo. Non cambia niente |
| `steam-games` | i giochi Steam installati, con lo stato Steam Cloud già noto; `--cloud` chiede allo store Steam quelli che non conosce, `--refresh` li richiede tutti; `--steam-dir` per un'altra cartella di Steam |
| `steam-cloud <app id>...` | lo stato Steam Cloud di quei giochi (chiede allo store solo quelli non noti; `--refresh` tutti) |
| `minecraft` | i mondi di Minecraft: launcher ufficiale e istanze di Prism Launcher |

Opzioni:

- `--config-dir <cartella>`: usa questa cartella di configurazione. Senza,
  la cartella si cerca come farà la GUI (puntatore portable, poi AppData).
- `--sandbox <cartella>` (con ogni comando): rifiuta le scritture fuori da
  questa cartella; la configurazione deve stare dentro. Serve per i test.
- `--skip-missing` (con `backup`): continua senza i percorsi che non esistono.
- `--skip-unreadable` (con `backup`): continua senza i file che non si aprono.
- `--` prima di un nome di profilo che comincia con `-`.
- I percorsi (`--config-dir`, `--sandbox`, `--archive`, `--folder`, `--exe`,
  `--save-path`, gli zip di `lock` e `delete-backup`) possono essere
  relativi: valgono dalla cartella in cui si lancia il comando.

Codici di uscita: `0` tutto fatto, `1` qualcosa è fallito o è stato saltato,
`2` comando scritto male (con una riga che spiega l'errore e il consiglio
`savestate-cli --help`, non tutto l'aiuto).

## Sicurezza

- `restore`, `delete-profile`, `import-config` e `portable` senza `--yes`, e
  `detect` senza `--add`, non cambiano niente: mostrano solo cosa farebbero.
- Lo store Steam viene interpellato solo da `steam-cloud` e da `steam-games
  --cloud/--refresh`, cioè quando lo chiede l'utente; i test usano solo la
  cache.
- `list`, `export-json`, `doctor` e `restore` senza `--yes` non scrivono
  niente, tranne le righe del log (un test lo controlla confrontando tutti
  gli altri file prima e dopo).
- Ogni comando lascia nel log che cosa è stato chiesto, che cosa ha fatto e
  come è finito, insieme alle righe della finestra.
- Un nome di profilo sbagliato in `backup` ferma tutto prima di cominciare.
- `doctor` non stampa segreti: del cloud dice il servizio e se è
  configurato, degli errori mostra le righe del log, già ripulite.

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
- il servizio cloud scelto e se è configurato (mai password o token);
- gli ultimi errori scritti nel log (`<configurazione>/logs/savestate.log`);
- avanzi di un crash: cartelle `.savestate-pending-...` e
  `.savestate-previous-...` accanto ai salvataggi, file `.zip.tmp` nelle
  cartelle dei backup.

## File

| File | Contenuto |
|---|---|
| `src/main.rs` | testo di aiuto, scelta del comando, codici di uscita |
| `src/args.rs` | lettura degli argomenti |
| `src/config.rs` | ricerca di un profilo per nome (per `list`) |
| `src/list.rs` | `list` |
| `src/backup.rs` | `backup` |
| `src/restore.rs` | `restore` |
| `src/export.rs` | `export-json` |
| `src/doctor.rs` | `doctor` |
| `src/manage.rs` | `lock`, `unlock`, `delete-backup` (tramite `ss-service`) |
| `src/profiles.rs` | `detect`, `new-profile`, `delete-profile`, `group ...`, `import-config`, `portable`, `games`, `steam-games`, `steam-cloud`, `minecraft` |
| `src/text.rs` | dimensioni (`1.5 MB`), date, motivi dei profili saltati |
| `tests/cli.rs` | avvia il programma vero in una cartella temporanea e controlla cosa stampa e cosa cambia sul disco |
| `tests/manage.rs` | `lock`, `unlock`, `delete-backup` su una sandbox temporanea |
| `tests/profiles.rs` | i comandi di `src/profiles.rs`, lo zip senza profilo e `--sandbox` con `list`/`backup`/`restore`; tutte le cartelle per utente, Steam e Minecraft sono finte, dentro la sandbox |

## Prova

Dalla cartella principale:

```powershell
cargo run -p savestate-cli -- --help
```

```powershell
cargo test -p savestate-cli
```

Tutti i test passano `--config-dir` dentro una cartella temporanea e
spostano lì anche `LOCALAPPDATA` e `HOME`: non possono vedere né cambiare la
configurazione vera.
