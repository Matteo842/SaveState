# ss-platform

**Cosa fa:** le cose che dipendono dal sistema operativo. Non conosce i
profili né i backup: riceve nomi e percorsi da `ss-service` e scrive o legge
quello che il sistema si aspetta.

- **Programmi in esecuzione** (`src/process.rs`), per il backup automatico
  "quando il gioco si chiude":
  - tratto `ProcessList`: i nomi dei processi in esecuzione, in minuscolo e
    senza cartella (`Game.exe`, `C:\Games\Game.exe` e `/usr/bin/game`
    diventano `game.exe` e `game`), come la 3.x;
  - `SystemProcesses`: Windows tramite `sysinfo`; Linux leggendo `/proc`
    (nome del processo e primo argomento, così si trovano anche i giochi
    lanciati con Wine o Proton). Solo lettura: nessun processo viene chiuso;
  - `running_programs`: i programmi dell'utente con la loro memoria, per
    l'elenco nell'editor del profilo.
- **Tray** (`src/tray.rs`): dice se il desktop ha un tray. Windows sempre;
  Linux lo chiede a `org.kde.StatusNotifierWatcher` (`gdbus` o `busctl`).
- **Collegamenti di backup** (`src/shortcut.rs`): il collegamento sul
  desktop che lancia `SaveState --backup "<profilo>"`. Stessi nomi di file
  della 3.x (`Backup - <nome>.lnk`, `SaveState-Backup-<nome>.desktop`,
  stessa pulizia del nome, stesso nome di riserva `profilo_backup`), stessi
  argomenti, stessa cartella di lavoro e stessa descrizione.
  - Windows: il `.lnk` lo scrive la shell di Windows stessa (`IShellLinkW`,
    `src/lnk_windows.rs`), come faceva la 3.x tramite `WScript.Shell`.
  - Linux: il file `.desktop` con le stesse chiavi e lo stesso ordine della
    3.x, ma con i valori scritti come vuole la specifica freedesktop.
  - La cartella Desktop: Windows quella vera dell'utente (anche se spostata
    su `OneDrive`); Linux quella di `xdg-user-dirs` (`Scrivania`, `Desktop`...).
  - Un test rilegge il `.lnk` e il `.desktop` scritti con il lettore di
    `ss-sources` (quello del trascinamento) e controlla programma, argomenti,
    cartella e icona.
- **Script per Playnite e Heroic** (`src/scripts.rs`): la riga PowerShell da
  incollare in Playnite ("dopo la chiusura del gioco") e il file `.bat`/`.sh`
  per Heroic in `<cartella backup>/.savestate/scripts/`, con lo stesso testo
  e lo stesso nome di file della 3.x (`savestate_backup_<nome>.bat`/`.sh`).
- **Avvio con il sistema** (`src/autostart.rs`), con `--minimized`:
  - Windows: come la 3.x, valore `SaveState` nella chiave
    `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, testo
    `"<programma>" --minimized`;
  - Linux: `~/.config/autostart/SaveState.desktop`, stesso testo della 3.x;
  - dietro il tratto `Autostart` (e `RegistryValues` per il registro), così
    i test usano un registro finto in memoria (`MemoryRegistry`) e una
    cartella temporanea: **mai** il registro o la cartella autostart veri.
    L'unico test sul registro vero lo legge soltanto;
  - in Flatpak e Snap non è supportato (come la 3.x).
- **Un solo SaveState alla volta** (`src/instance.rs`): un canale locale
  (Windows: named pipe `\\.\pipe\SaveState-<id>`; Linux: socket nello
  spazio astratto, quindi nessun file da cancellare). Il nome dipende
  dall'utente e dalla cartella di configurazione, così una sandbox non
  disturba il SaveState vero. Il primo avvio ascolta; gli altri mandano un
  messaggio (una riga JSON) e ricevono `ok`. Solo lo stesso utente può
  parlare (Windows: niente client remoti; Linux: controllo dell'utente
  dall'altra parte del socket). Il canale si può lasciare
  (`InstanceServer::release`) prima di avviare il programma aggiornato.
- **La 3.x è aperta?** (`src/old_savestate.rs`): Windows, il nome della sua
  named pipe tra quelle aperte; Linux, il processo scritto in
  `savestate.lock`. Guarda soltanto: non la contatta e non la chiude.
- **File nascosto** (`write_hidden` in `src/fsx.rs`): il puntatore della
  modalità portatile su Windows ha l'attributo "nascosto", come nella 3.x.
- **Aprire una cartella** (`src/open.rs`): Windows con Esplora risorse;
  Linux come la 3.x (D-Bus `FileManager1`, poi `xdg-open`, `gio` e i file
  manager più comuni), pulendo prima l'ambiente dell'AppImage.
- **Icona per i collegamenti** (`src/icon.rs`): su Linux la copia
  `~/.local/share/icons/hicolor/256x256/apps/io.github.matteo842.savestate.png`
  (come `ensure_persistent_icon` della 3.x: resta anche se l'AppImage si
  sposta); su Windows l'icona dentro il programma.
- **Icona di un gioco** (`src/game_icon/`): letta da un programma `.exe` o
  `.dll`, un collegamento, un'immagine (PNG, JPG, BMP, ICO, WEBP, SVG),
  dalla cache di Steam o, su Linux, da file `.desktop`, `.AppImage` e temi
  di icone. Legge i formati direttamente, senza passare dalla shell di
  Windows. Non scrive niente: la cache è in `ss-service`. Per i
  collegamenti di backup la mette dentro un dischetto (`framed.rs`, il
  disegno è `icons/backup_shortcut_frame.svg`).
- **Notifiche native** (`src/notify.rs`): solo per Wayland, dove la finestra
  di notifica di SaveState non si può posizionare (`notify-send`, poi
  `gdbus`). Le usa la finestra (`savestate-gui/src/toast.rs`).

**Stato:** fase 5, pezzo 2. Usato da `ss-scheduler` (processi) e da
`ss-service` (`src/platform.rs`, `src/launch.rs`, `src/service.rs` per xemu
aperto), quindi da `savestate-cli`
(`shortcut`, `playnite-script`, `heroic-script`, `autostart`, `open-folder`,
`--backup`) e dal programma con la finestra (`--backup` e un solo avvio).

## Differenze volute dalla 3.x

Ogni differenza ha un test che si chiama `differs_from_3x_*`:

- icone: le icone piccole non vengono ingrandite; il programma si cerca
  anche nelle sottocartelle del gioco; si legge anche la cache nuova di
  Steam (`librarycache/<appid>/`); un `.desktop` conta solo se avvia
  davvero quel programma;
- processi: un percorso Windows si taglia alla cartella anche su Linux; un
  elenco che non si legge è un errore, non "non gira niente";
- nomi dei file dei collegamenti: anche i caratteri di controllo (tab,
  a capo) vengono tolti;
- un `"` nel nome del profilo viene protetto negli argomenti (la 3.x lo
  lasciava com'era: l'argomento finiva prima e il backup non partiva);
- `.desktop` del collegamento: `Exec=` scritto come dice la specifica (un
  programma con spazi va tra virgolette, `%` diventa `%%`, `$` e `` ` ``
  protetti) e il file finisce con un a capo;
- se `XDG_DESKTOP_DIR` dice una cartella, vince anche se esiste `~/Desktop`;
- Playnite: un `'` nel nome (`Baldur's Gate 3`) e `` ` `` / `$` nel percorso
  vengono protetti (nella 3.x lo script PowerShell si rompeva);
- Heroic `.bat`: `%` diventa `%%`; un nome non ASCII scrive il file in
  UTF-8 con `chcp 65001` (la 3.x scriveva cp1252 e `cmd.exe` leggeva un
  altro codice: il nome arrivava sbagliato);
- Heroic `.sh`: `$`, `` ` ``, `\` e `"` protetti (nella 3.x `$5` diventava
  vuoto);
- avvio con il sistema: un valore `SaveState` che lancia un altro programma
  non conta come "attivo"; se è disattivato da Gestione attività
  (`StartupApproved`) neanche; su Linux una voce spenta dal desktop
  (`Hidden=true`, `X-GNOME-Autostart-enabled=false`) neanche; `\` nel
  percorso scritto due volte come vuole la specifica;
- (in `ss-service`) un secondo avvio con `--minimized` non mostra la
  finestra; `--backup` e lo script Heroic vogliono che la cartella dei
  backup esista (la 3.x la creava ovunque, anche su un disco staccato).

Un test di confronto con la 3.x vera (`tests/parity_3x.rs`) legge il testo
scritto dalla 3.x (`cargo xtask parity-platform`, in
`tests/parity/platform/platform.json`) e controlla che 4.0 scriva lo
stesso testo per ogni caso, tranne quelli elencati in `DIFFERS` (le
differenze qui sopra).

## Come provarlo

```powershell
cd rust
$env:CARGO_TARGET_DIR = "target/ss-platform"
cargo test -p ss-platform
```

Tutti i test scrivono in cartelle temporanee. Nessun test scrive sul
Desktop, nel menu Start, nella cartella autostart, nelle cartelle di
Playnite/Heroic o nel registro veri.

## Perché queste librerie

| Libreria | Perché |
|---|---|
| `sysinfo` (solo Windows, MIT) | Elenco dei processi di Windows senza codice `unsafe` nostro. Su Linux `/proc` si legge con la libreria standard |
| `interprocess` (0BSD o Apache-2.0; porta con sé `widestring`, `recvmsg`, `doctest-file`, licenze 0BSD/MIT/Apache-2.0) | Il canale "un solo SaveState": named pipe su Windows e socket locale su Linux con la stessa interfaccia, in Rust puro. Al posto di `tauri-plugin-single-instance` (vedi sotto) |
| `sha2` (già nel workspace) | Il nome del canale: un'impronta di utente e cartella di configurazione |
| `windows` (solo Windows, MIT/Apache-2.0, già usata dal programma con la finestra) | Scrivere il `.lnk` con la shell di Windows (`IShellLinkW`). È l'unico codice `unsafe` del crate, in `src/lnk_windows.rs`: le chiamate COM sono `unsafe` per definizione; gira in un thread suo, apre e chiude COM lì, e ogni puntatore resta dentro la funzione |
| `winreg` (solo Windows, MIT) | Leggere e scrivere il valore `Run` del registro senza `unsafe` nostro |
| `dirs` (solo Windows, MIT/Apache-2.0) | La cartella Desktop vera dell'utente (anche spostata o su `OneDrive`) |
| `rustix` con `process` (solo Linux, già nel workspace) | L'utente corrente (`geteuid`) per il nome del canale e il controllo dell'altro capo |
| `image` (MIT/Apache-2.0, solo BMP, ICO, JPEG, PNG, WebP) | Leggere e ridimensionare le icone, scrivere PNG e ICO. Tutto Rust |
| `resvg` (MIT/Apache-2.0, senza testo e senza immagini esterne) | Disegnare le icone SVG alla misura giusta (temi Linux e icone scelte dall'utente). Tutto Rust |
| `ss-sources` | Leggere i collegamenti (`.lnk`, `.desktop`) quando si cerca l'icona; nei test rilegge quelli scritti |

**Perché non `tauri-plugin-single-instance`:** passa solo gli argomenti di
un secondo avvio della finestra. Il processo di `--backup` invece non apre
finestre e deve mandare il **risultato** del backup al SaveState aperto
(fase 5: la notifica). Inoltre su Linux il plugin usa D-Bus (`zbus`). Un
solo meccanismo per tutto e per tutti e due i sistemi: il canale qui. Il
plugin è stato tolto dal programma con la finestra.

## File

| File | Contenuto |
|---|---|
| `src/process.rs` | tratto `ProcessList`, `SystemProcesses`, lettura di `/proc`, nomi |
| `src/shortcut.rs` | nome del file, testo `.desktop`, `create_backup_shortcut`, cartella Desktop |
| `src/lnk_windows.rs` | scrittura del `.lnk` con la shell di Windows (unico `unsafe`) |
| `src/scripts.rs` | riga Playnite, script Heroic |
| `src/autostart.rs` | tratto `Autostart`, chiave `Run`, file autostart di Linux, registro finto |
| `src/instance.rs` | un solo SaveState: canale, messaggi, risposta `ok` |
| `src/open.rs` | aprire una cartella nel file manager |
| `src/icon.rs` | icona persistente per i collegamenti |
| `src/game_icon/` | icona di un gioco: `pe.rs` (programmi Windows), `raster.rs` (immagini e SVG), `framed.rs` (icona dei collegamenti di backup), `linux.rs` (temi, AppImage), `steam.rs` |
| `src/notify.rs` | notifiche native (solo Wayland) |
| `src/tray.rs` | il desktop ha un tray? |
| `src/exe.rs` | `--backup`, `--minimized`, quale programma lanciare |
| `src/system.rs` | nome e versione del sistema, per la prima riga del log |
| `src/quote.rs` | come si proteggono i testi per Windows, `cmd.exe`, PowerShell, `sh`, `.desktop` |
| `src/fsx.rs` | scrittura sicura di un file (temporaneo e poi rinomina) |
| `src/launchers.rs` | lettura (solo lettura) dal registro di Windows di dove GOG, Ubisoft, EA, Epic e Playnite tengono i giochi, e i dischi per quelli Xbox (4.1) |
| `src/steam.rs` | lettura (solo lettura) di `SteamPath` e `InstallPath` dal registro di Windows, per trovare Steam (prima la faceva la GUI) |
| `tests/parity_3x.rs` | confronto con il testo scritto dalla 3.x |
