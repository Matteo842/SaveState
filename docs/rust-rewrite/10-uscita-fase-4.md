# 10 — Uscita dalla fase 4 (2026-12-21)

Controllo di uscita della fase 4 (`03-piano-migrazione.md` §2, Fase 4,
"Uscita"): la CLI fa tutto quello che la 3.x fa senza la GUI; i test dei
provider contro server locali sono verdi in CI.

"Senza la GUI" qui vuol dire: ogni funzione della 3.x che non è una
finestra. Nella 3.x senza finestra si può fare solo `--backup "<profilo>"`;
la 4.0 da riga di comando fa molto di più (tabella sotto). Le funzioni che
nella 3.x esistono solo dentro una finestra (drop, editor, dialoghi) sono
"solo GUI (fase 5)": il loro motore è già nei crate, la schermata arriva
nella fase 5.

Ogni comando è stato lanciato una volta su una sandbox temporanea
(`rust/target/phase4-exit/sbx`, poi cancellata): configurazione e backup
finti, server FTP locale su `127.0.0.1`, cartella locale per SMB,
repository Git locale. Niente AppData, Desktop, registro, cloud o GitHub
veri. `update` è provato solo dai suoi test contro un GitHub finto (una
build normale chiamerebbe il GitHub vero).

## 1. Funzioni della 3.x e comando della 4.0

| Funzione 3.x | 4.0 | Stato |
|---|---|---|
| Backup di un profilo, di più profili | `backup <profilo>...` | fatto |
| Backup All | `backup --all` (`--skip-missing`, `--skip-unreadable`) | fatto |
| Backup di un gruppo | `backup <gruppo>` (fa i membri) | fatto |
| Rotazione (ultimi N, il bloccato non conta) | dopo ogni `backup`; impostazioni gruppo > profilo > globali | fatto |
| Due backup nello stesso secondo | il secondo prende il secondo libero dopo (la 3.x sovrascriveva il primo) | fatto ora |
| Ripristino (anteprima, staging, ritorno indietro) | `restore <profilo>` (anteprima), `--yes`, `--archive <zip>` | fatto |
| Ripristino di un gruppo | `restore <gruppo> --yes` | fatto |
| Ripristino da uno zip qualsiasi senza profilo (dal manifest) | — | gap: il motore non lo fa ancora (fase 5, con il dialogo) |
| Elenco dei backup | `list <profilo>` (`[locked]` sul bloccato) | fatto |
| Blocco di un backup | `lock <profilo> <zip>`, `unlock <profilo>` | fatto ora |
| Cancellazione di backup | `delete-backup <profilo> <zip>... --yes` | fatto ora |
| Note di profilo e di backup, preferiti | solo GUI (fase 5): servono solo alla lista della Home; `ss-service` le legge già | giustificato |
| Gestori speciali: PCSX2, xemu, Ymir, DuckStation | `backup` / `restore` scelgono il gestore dal profilo | fatto |
| Emulatori (32): giochi e profili | solo GUI (fase 5): nella 3.x si creano solo trascinando l'emulatore; motore in `ss-emulators` / `ss-service` | giustificato |
| Rilevamento dei salvataggi (drop, euristica, INI) | solo GUI (fase 5): nella 3.x solo dal drop; motore in `ss-detect` / `ss-service` (parità 120/120 e 80/80) | giustificato, `detect` da CLI rimandato (§3) |
| Sorgenti e launcher (`.lnk`, `.url`, `.desktop`, Steam, Heroic, Playnite) | solo GUI (fase 5): sono il drop; motore in `ss-sources` | giustificato |
| Steam: giochi installati, utenti | solo GUI (fase 5), motore in `ss-sources` | giustificato |
| Steam: stato Steam Cloud per gioco | — | gap fase 5: `common/steam_cloud_utils.py` non portato |
| Minecraft (mondi vanilla e Prism) | — | gap fase 5: `common/minecraft_utils.py` non portato |
| Nuovo profilo, modifica, eliminazione, gruppi | solo GUI (fase 5): `ss-service` ha nuovo profilo e modifica; eliminazione e gruppi arrivano con la fase 5 | giustificato |
| Impostazioni (cartella backup, limiti, compressione) | solo GUI (fase 5): nella 3.x solo dal pannello; `ss-service` `update_settings` c'è | giustificato |
| Modalità portable: lettura (puntatore, `portable_config_only`) | ogni comando; `doctor` dice quale cartella e perché | fatto |
| Modalità portable: cambio (spostare i file) | — | gap fase 5 (casella nelle Impostazioni) |
| Specchio `.savestate` (scrittura, snapshot) | a ogni salvataggio della configurazione | fatto |
| Importa la configurazione dallo specchio | — | gap fase 5: pulsante della 3.x (`handle_import_config_from_backup`) |
| Export | `export-json` (stessi nomi della 3.x, per il confronto) | fatto |
| Cloud WebDAV, FTP/FTPS, SMB, Git | `cloud configure <provider>`, `status`, `list`, `upload`, `download`, `sync`, `delete --yes`, `link` | fatto (provato a mano: FTP, SMB come cartella locale, Git) |
| Cloud Google Drive | `cloud configure google-drive`, `cloud logout` | fatto; la build deve avere il client (`SAVESTATE_GOOGLE_CLIENT_SECRET_JSON`), prova con account vero ancora da fare |
| Limiti di spazio, numero, banda; collegamento di una cartella | `cloud configure --set <chiave>=<valore>`, `cloud link` | fatto |
| Auto-backup `interval_changed`, `interval_fixed`, `process_close` | `auto-backup run`, `auto-backup status [--json]` | fatto |
| Invio al cloud dopo l'auto-backup, sync all'avvio e periodico | `auto-backup run` | fatto |
| Modalità silenziosa `--backup "<profilo>"` | `--backup <profilo>` (nome esatto, poi il nome pulito della 3.x; codice 0/1) | fatto |
| Scorciatoia sul desktop | `shortcut <profilo>` (`--folder`, `--exe`) | fatto |
| Script Playnite e Heroic | `playnite-script`, `heroic-script` | fatto |
| Avvio con il sistema | `autostart status\|on\|off` | fatto |
| Apri cartella (backup, salvataggi) | `open-folder [<profilo>] [--saves] [--print]` | fatto |
| Istanza singola | `--backup` manda il risultato al SaveState aperto (`ss-platform`) | fatto; la finestra la usa nella fase 5 |
| Aggiornamenti | `update check [--json]`, `update install [--yes]` | fatto (firma minisign; chiave vera nella fase 6/7) |
| Diagnostica | `doctor` | fatto; mancano provider cloud e ultimi errori (02 §8), arrivano con il log (fase 5) |
| Migrazione dalla 3.x | automatica: stessi file, copia in `backup-v3/` prima della prima modifica, password nel portachiavi | fatto; nessun comando `migrate` serve |
| Tema, lingua, notifiche, controller, overlay, console log | solo GUI (fase 5) | giustificato |
| Effetto drag globale (pynput), `tools/game_saver_cli.py`, `.spec`, macOS | tagliati (§4) | tagliato |
| Flatpak | dopo la 4.0 (§4) | rinviato |

## 2. Trovato e sistemato in questo controllo

- **Due backup nello stesso secondo** (`ss-engine`): il secondo falliva con
  "a backup with this name already exists". La 3.x scriveva il secondo zip
  sopra il primo (`core_logic.py:1742`, `zipfile.ZipFile(archive_path,
  'w')`). Ora il nome passa al primo secondo libero (fino a 60 s dopo);
  formato del nome invariato. Test
  `differs_from_3x_backups_in_the_same_second_are_all_kept` e
  `a_backup_being_written_holds_its_second`.
- **Auto-backup e nome al secondo** (`ss-scheduler`): la regola "un file
  più nuovo del backup" confrontava l'ora del file (con i decimi) con l'ora
  del nome (al secondo intero). Un salvataggio scritto nello stesso secondo
  del backup sembrava più nuovo e faceva un secondo backup uguale (prima
  falliva sul nome già usato). Ora si confrontano secondi interi; un
  cambiamento più tardi nello stesso secondo lo vede l'impronta dei file.
  Test `a_save_from_the_second_of_the_backup_is_not_newer`. (La 3.x
  confrontava con l'ora del file zip, `core_logic.py:737`.)
- **Percorsi relativi con `--sandbox`** (CLI): `--config-dir config
  --sandbox .` veniva rifiutato ("outside the sandbox"), perché la sandbox
  accetta solo percorsi assoluti. Ora la CLI rende assoluti tutti i
  percorsi dati (anche `--save-path` di `cloud link`, che finiva relativo
  nel profilo). Test `path_options_become_absolute` e
  `relative_folders_work_with_the_sandbox`.
- **Comandi di `ss-service` mancanti nella CLI**: `lock`, `unlock`,
  `delete-backup` (anteprima senza `--yes`). Test in `tests/manage.rs`.
- **Messaggio "no profile with id"** quando si dava un nome (`--backup
  Nope`): ora "no profile "Nope"".
- **"1 backups"** in `cloud list`: ora "backup(s)" come in `list`.

## 3. Rimasto aperto (non costruito qui)

Ognuno sotto una giornata, ma è lavoro della fase 5.

- `list`, `backup`, `restore`, `export-json`, `doctor` della CLI chiamano
  `ss-engine` direttamente, non `ss-service`: quindi non accettano
  `--sandbox`. Spostarli su `ss-service` (mezza giornata).
- `detect <cartella|exe>` e nuovo profilo da CLI (02 lo prevede): il
  servizio c'è, ma la cartella di Steam la legge solo la GUI
  (`apps/savestate-gui/src/drop_payload.rs` `steam_path`); va spostata in
  `ss-platform` / `ss-service`.
- Ripristino da uno zip sfuso (motore).
- Steam Cloud per gioco, Minecraft, import dallo specchio, cambio della
  modalità portable, eliminazione profili e gruppi.
- Piccole cose: a ogni errore d'uso si stampa tutto l'aiuto (un test lo
  vuole, scelta della fase 1); il commit Git del sync elenca anche i profili
  senza file; `cloud logout` su una build senza client Google dà errore.

## 4. CI

`.github/workflows/rust-check.yml` esegue `cargo test --workspace --locked`
e clippy su `windows-latest` e `ubuntu-22.04`; i membri del workspace sono
`crates/*`, quindi `ss-cloud`, `ss-cloud-testkit`, `ss-scheduler`,
`ss-platform` e `ss-updater` sono già dentro. I server WebDAV, FTP/FTPS e
il Google finto girano dentro il processo dei test, il GitHub finto su
`127.0.0.1`: nessun servizio esterno. Saltati di proposito (con messaggio):
il test Samba con `gio` (serve una sessione D-Bus,
`SS_CLOUD_TEST_GVFS_SHARE`) e il caso positivo di Authenticode (serve un
exe firmato, `SS_UPDATER_SIGNED_EXE`). Workflow non cambiato.

**Ma la CI su `main` è rossa dal 2026-12-14** (`gh run list`, ultima prova
"Add ss-scheduler", 2026-12-20). Cause trovate:

| Causa | Dove | Stato |
|---|---|---|
| clippy su Linux: `clone_into` | `ss-cloud/src/providers/smb.rs` | già sistemato nei commit non ancora inviati |
| clippy su Linux: `AppID` senza apici in un commento | `ss-detect/src/linux.rs:3305` | sistemato ora |
| test fermo al vecchio default (`check_updates` spento) | `ss-service/tests/service.rs:684` | sistemato ora (default acceso, scelta di Matteo) |
| due backup nello stesso secondo nel test dell'auto-backup | `ss-service/tests/auto_backup.rs` | sistemato ora (`ss-scheduler`: il confronto con il nome del backup è al secondo intero) |
| **circa 70 test di `ss-emulators` falliscono su Linux** (anche in CI dal 2026-12-20): simulano Windows (`Os::Windows`) ma scrivono percorsi `/tmp/...` nelle impostazioni finte, che con le regole di Windows non sono assoluti e vengono ignorati | `crates/ss-emulators/src/*.rs` (test `windows(...)`) e `crates/ss-emulators/tests/*` | **aperto**: problema dei test, non del programma; lavoro delle sessioni degli emulatori |
| una volta su Windows: `a_wrong_password_is_an_auth_error` (WebDAV) | `ss-cloud/src/providers/webdav/tests.rs:145` | da tenere d'occhio: in locale passa sempre |

In WSL (utente root) falliscono anche i test dei file illeggibili di
`ss-archive` e `ss-engine`: `chmod 000` non ferma root. In CI (utente
normale) passano.

"Test dei provider verdi in CI" vale solo quando i test di `ss-emulators`
passano su Linux: fino ad allora la CI resta rossa per quelli.

## 5. Da fare dopo (dalle note dei pezzi 1-5)

### Fase 5 — interfaccia
- Pannello cloud: provider, accesso e uscita da Google Drive.
- Risultato di `--backup`: finestra di notifica, notifica nativa su
  Wayland (`ss_platform::notify::send_native`), anche senza SaveState aperto;
  la pagina ascolta `shortcut-backup-finished`.
- Icona nell'area di notifica e `--minimized`.
- Casella "Avvia con il sistema"; collegamento, script e apri cartella dalla
  GUI con `ss-platform` (non `tauri-plugin-opener`).
- Descrizione del collegamento tradotta (`tr()`); testi delle pagine di
  accesso Google tradotti.
- Icona del gioco nei collegamenti (3.x `icon_extractor.py`).
- File di log: la GUI di rilascio non ha console.
- Auto-backup nella finestra: stesso `ServiceHost` e `auto_backup.lock`,
  eventi `SchedulerEvent` e `StatusView`; lista nera dei processi
  (`AUTO_BACKUP_PROCESS_BLACKLIST_*`).
- Finestra aggiornamenti, controllo all'avvio, "salta questa versione";
  `confirm_started()` subito in `main` e `finish_update` in background
  (senza, un aggiornamento con riavvio torna sempre indietro). Il primo
  avvio chiede il controllo aggiornamenti (spento di default).
- I punti del §3 qui sopra.

### Fase 6/7 — rilascio
- Chiave minisign vera, segreti `MINISIGN_KEY` e `MINISIGN_PASSWORD`, firma
  `.minisig` nel workflow, `SAVESTATE_MINISIGN_PUBLIC_KEY` in compilazione.
- `SAVESTATE_GOOGLE_CLIENT_SECRET_JSON` dal segreto `CLIENT_SECRET_JSON`
  nella build 4.0 (citarlo anche in `05-build-firma-rilascio.md`).
- Prova a mano di Google Drive con un account di prova (passi nel README di
  `ss-cloud`; decide Matteo).
- App Android: controllare che usi lo stesso progetto Google (`drive.file`).
- 3.x e 4.0 aperte insieme fanno entrambe l'auto-backup (la 3.x non conosce
  `auto_backup.lock`).

### Più avanti (idee, non urgenti)
- Cloud: credenziali SMB su Windows (`WNetAddConnection2W`); test Samba in
  CI; server WebDAV HTTPS di prova; `WebDAV` in `doc-valid-idents` di
  `clippy.toml`; Git: commit non inviati visti solo tramite
  `origin/<branch>`; ureq `SystemPlus` usa solo i certificati dati; TLS
  post-quantum (`aws-lc-rs`); collegamento profilo per percorsi del
  manifest; `CloudError::NotAvailable` non più usato.
- Google Drive: salvare un refresh token nuovo se Google lo ruota; elenco
  delle cartelle con una sola richiesta; sessione di invio scaduta
  (404/410) da ricominciare.
- Auto-backup: impronte dei file solo in memoria (salvarle); prova della
  sospensione su un Linux vero; disco di rete montato con `subst` non
  provato.
- Sistema: `.desktop` con `%%` tra virgolette (`ss-sources`); IDList con
  PIDL della cartella utente; GNOME `metadata::trusted` per il collegamento;
  "Avvia con il sistema" non toglie il "disattivato" di Gestione attività;
  nome della pipe con il SID.
- Aggiornamenti: fissare il certificato SignPath in Authenticode; comando
  `update rollback`; la CLI non chiama `finish_update` (il `.old` resta
  finché la GUI pulisce).
