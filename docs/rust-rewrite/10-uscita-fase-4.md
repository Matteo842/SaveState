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
| Ripristino da uno zip qualsiasi senza profilo (dal manifest) | `restore --archive <zip>` (anteprima, `--yes`) | fatto (dopo il controllo): zip di un altro sistema o di un emulatore rifiutati, con il motivo |
| Elenco dei backup | `list <profilo>` (`[locked]` sul bloccato) | fatto |
| Blocco di un backup | `lock <profilo> <zip>`, `unlock <profilo>` | fatto ora |
| Cancellazione di backup | `delete-backup <profilo> <zip>... --yes` | fatto ora |
| Note di profilo e di backup, preferiti | solo GUI (fase 5): servono solo alla lista della Home; `ss-service` le legge già | giustificato |
| Gestori speciali: PCSX2, xemu, Ymir, DuckStation | `backup` / `restore` scelgono il gestore dal profilo | fatto |
| Emulatori (32): giochi e profili | `detect <emulatore>` (giochi trovati), `--add` crea i profili come la finestra propone; la scelta gioco per gioco resta nella GUI (fase 5) | fatto (dopo il controllo) |
| Rilevamento dei salvataggi (drop, euristica, INI) | `detect <cartella\|programma\|collegamento>` (`--steam-dir`, `--add`): lo stesso giro del drop della GUI | fatto (dopo il controllo) |
| Sorgenti e launcher (`.lnk`, `.url`, `.desktop`, Steam, Heroic, Playnite) | solo GUI (fase 5): sono il drop; motore in `ss-sources` | giustificato |
| Steam: giochi installati, utenti | `steam-games` (giochi); utenti solo GUI (fase 5), motore in `ss-sources` | fatto (dopo il controllo) |
| Steam: stato Steam Cloud per gioco | `steam-cloud <app id>...`, `steam-games --cloud\|--refresh` (stessa cache `steam_cloud_cache.json`) | fatto (dopo il controllo) |
| Minecraft (mondi vanilla e Prism) | `minecraft` | fatto (dopo il controllo) |
| Nuovo profilo, modifica, eliminazione, gruppi | `new-profile`, `delete-profile`, `group create\|rename\|members\|settings\|delete`; la modifica di un profilo resta nella GUI (fase 5), `ss-service` la fa già | fatto (dopo il controllo) |
| Impostazioni (cartella backup, limiti, compressione) | solo GUI (fase 5): nella 3.x solo dal pannello; `ss-service` `update_settings` c'è | giustificato |
| Modalità portable: lettura (puntatore, `portable_config_only`) | ogni comando; `doctor` dice quale cartella e perché | fatto |
| Modalità portable: cambio (spostare i file) | `portable on\|off --yes` (`--exe` per la cartella del puntatore) | fatto (dopo il controllo); la casella nelle Impostazioni nella fase 5 |
| Specchio `.savestate` (scrittura, snapshot) | a ogni salvataggio della configurazione | fatto |
| Importa la configurazione dallo specchio | `import-config --yes` | fatto (dopo il controllo); il pulsante nella fase 5 |
| Export | `export-json` (stessi nomi della 3.x, per il confronto) | fatto |
| Cloud WebDAV, FTP/FTPS, SMB, Git | `cloud configure <provider>`, `status`, `list`, `upload`, `download`, `sync`, `delete --yes`, `link` | fatto (provato a mano: FTP, SMB come cartella locale, Git) |
| Cloud Google Drive | `cloud configure google-drive`, `cloud logout` (senza client nella build: niente da dimenticare, non è un errore) | fatto; la build deve avere il client (`SAVESTATE_GOOGLE_CLIENT_SECRET_JSON`), prova con account vero ancora da fare |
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

Chiuso dopo il controllo (sessione "lacune della CLI"; tolto anche `winreg` dal `Cargo.toml` della GUI). **Fase 4 chiusa il 2026-12-21** (`03-piano-migrazione.md` §7):

- `list`, `backup`, `restore`, `export-json`, `doctor` passano da
  `ss-service` e accettano `--sandbox` come tutti gli altri comandi.
  Stessi testi; unica differenza: in `backup` le righe `SKIPPED` arrivano
  dopo "Backing up ..." (il servizio annuncia il lavoro prima del
  resoconto).
- `detect` e `new-profile` da CLI; la cartella di Steam si legge in
  `ss-platform` (registro, solo lettura) e `ss-service` (`steam_folder`),
  usata anche dalla GUI.
- Ripristino da uno zip sfuso (`ss-engine` `plan_loose_restore`,
  `restore --archive <zip>`).
- Steam Cloud per gioco, Minecraft, import dallo specchio, cambio della
  modalità portable, eliminazione di profili e gruppi, gruppi.
- Piccole cose: un errore d'uso stampa la riga dell'errore e il consiglio
  `savestate-cli --help`, non più tutto l'aiuto (non era una scelta di
  Matteo, solo il primo modo della fase 1); il commit Git del sync elenca
  solo le cartelle con file mandati o cancellati; `cloud logout` su una
  build senza client Google non dà errore.

Resta:

- Il puntatore portable non viene nascosto su Windows (la 3.x lo
  nascondeva): serve una chiamata di sistema in `ss-platform`.
- `detect` da CLI non fa la scelta gioco per gioco di un emulatore né
  chiede la cartella delle ROM: `--add` prende quello che la finestra
  propone per primo.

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
| **67 test di `ss-emulators` falliscono su Linux** (anche in CI dal 2026-12-20): simulano Windows (`Os::Windows`) ma scrivono percorsi `/tmp/...` nelle impostazioni finte, che con le regole di Windows non sono assoluti e vengono ignorati | `crates/ss-emulators/src/*.rs` (test `windows(...)`) e `crates/ss-emulators/tests/*` | sistemato ora (sotto): problema dei test, non del programma |
| una volta su Windows: `a_wrong_password_is_an_auth_error` (WebDAV) | `ss-cloud-testkit/src/lib.rs` (server di prova) | sistemato ora (sotto) |

In WSL (utente root) falliscono anche i test dei file illeggibili di
`ss-archive` e `ss-engine`: `chmod 000` non ferma root. In CI (utente
normale) passano.

**`ss-emulators` su Linux.** Su Linux una cartella temporanea non ha la
lettera del disco, e nel programma non c'è un livello che porti `C:\` su
una cartella di prova: le regole di Windows non possono girare lì con un
percorso nelle impostazioni. Quindi:
- i mondi di `rust/tests/fixtures/emulators/*/cases.json` che hanno un
  percorso nelle impostazioni (o nel registro) sono segnati
  `"windows_host_only": true` (43 su 224, scelti confrontando i risultati
  4.0 di ogni mondo su Windows e su Linux) e fuori da Windows si saltano
  (`fixture::skipped_on_this_host`, con un messaggio); 19 test di parità
  che usano solo quei mondi e 30 test unitari sono `ignore` fuori da
  Windows, con il motivo scritto. Su Windows (anche in CI) girano tutti
  come prima, controlli invariati;
- la copertura Linux delle stesse impostazioni: 16 test nuovi con le
  regole di Linux, che girano su tutti e due i sistemi. Dove la cartella
  è la stessa su ogni sistema (accanto all'eseguibile) sono gli stessi
  controlli del test Windows (DuckStation, PCSX2 ×2, xbased, RPCS3,
  Xenia, Ymir, Citra); altrove la cartella Linux (shadPS4, Vita3K,
  RetroArch, Mednafen, Flycast, xemu). Le altre famiglie avevano già un
  test o un mondo Linux con un percorso nelle impostazioni; `installed.txt`
  di PPSSPP, `desmume.ini` e `mednaffe.conf` esistono solo su Windows.

**WebDAV.** Il server di prova rispondeva 401 senza leggere il corpo della
richiesta: la connessione si chiudeva con dati non letti, Windows mandava
un reset e a volte il reset arrivava prima del 401 (`os error 10053` /
`10054`: errore di connessione invece di accesso negato). Ora il server
legge il corpo prima di rifiutare, come i server veri. Prova sotto carico
(8 processi in parallelo): prima 9 errori di questo test e 6 di
`differs_from_3x_auth_follows_the_server_challenge` su 320 corse, dopo 0
su 560.

Restano: con 64 test in parallelo su Windows, `delete_folder` di
`layout_and_operations_on_a_real_server` può rispondere 207 o 500 (file
appena cancellato ancora aperto); mai visto in CI, non toccato.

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
  (senza, un aggiornamento con riavvio torna sempre indietro). Il
  controllo all'avvio è acceso di default (scelta di Matteo, 2026-12-21).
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
