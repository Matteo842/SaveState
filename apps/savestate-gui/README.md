# savestate-gui

**Cosa fa:** la finestra di SaveState 4.0. È fatta di due parti:

- **Rust** (`src/`, Tauri 2): apre la finestra e le notifiche, e passa ogni
  richiesta della pagina a `ss-service`. Non sa niente di backup.
- **La pagina** (`ui/`, React + TypeScript): disegna la Home e le finestre
  di dialogo. Non tocca mai file o cartelle: chiede tutto a Rust.

I nomi dei file della pagina seguono quelli della 3.x
(`MainWindow.tsx` = `main_window.py`, `ProfileListManager.tsx` =
`profile_list_manager.py`, ...), così si trova subito il pezzo
corrispondente.

**Stato:** passi 1–7 e primi cinque pezzi della fase 5 (menu del profilo,
backup automatico, cloud, Steam e più giochi insieme, aggiornamenti con
primo avvio e log).

- La Home è uguale alla 3.4: misure, barra del titolo, tabella dei
  profili, Azioni, Generale, Cloud Sync, pulsante del log, tema scuro e
  chiaro, titoli rossi `#A10808`.
- Funzionano: elenco profili (numero di backup, ultima data, gruppi,
  preferiti, note), Backup (uno, selezionati, tutti, annullamento),
  Ripristino (profilo, gruppo, più profili, anche da uno zip di un
  profilo), Gestisci backup (elenco, blocco, cancellazione), Apri cartella
  backup, doppio clic che apre la cartella dei salvataggi, ricerca
  (si scrive e il campo compare, oppure Ctrl+F; Esc o testo vuoto lo
  chiudono), notifiche di fine backup.
- Drop (passo 3): trascinare un collegamento, un `.url` di un launcher o
  una cartella sulla finestra. Overlay "Drop Here", messaggi della 3.x,
  per un gioco la ricerca dei salvataggi (`ss-detect`): un percorso da
  confermare, più percorsi da scegliere, o il percorso a mano; poi il
  nuovo profilo. I punteggi accanto ai percorsi si vedono solo in modalità
  sviluppatore, come nella 3.x.
- Più giochi insieme, "Gestisci profili": una pagina al posto della Home,
  come Cloud e Impostazioni, per più file trascinati, per la libreria di Playnite o Heroic (trascinando il
  programma) e per più giochi Steam. Una riga bassa per gioco con il
  cestino, ricerca scrivendo, barra di avanzamento; "Avvia analisi" cerca i salvataggi di quattro giochi alla volta e
  i risultati arrivano uno per uno; "Aggiungi N profili" li salva tutti in
  una scrittura. "Annulla" ferma la ricerca e non crea niente. Un gioco
  senza cartella resta nell'elenco come "(Nessun percorso trovato)" e non
  diventa mai un profilo. Un triangolo segna i giochi finiti nella stessa
  cartella, o uno dentro la cartella dell'altro; al passaggio del mouse dice
  quali. Avvisa soltanto, non blocca niente. Un nome già usato diventa "Nome (2)". Durante
  l'analisi il resto del programma può lavorare (per esempio un backup
  automatico).
- Gestisci Steam: i giochi installati con casella, nome, icona Steam Cloud
  e AppID, ricerca, aggiorna, "[PROFILO ESISTENTE]". L'elenco si vede
  subito; lo stato Steam Cloud arriva dopo, un gioco alla volta, e si ferma
  chiudendo. Doppio clic o un gioco solo: ricerca, scelta della cartella,
  profilo. Più giochi: "Gestisci profili". Con più account Steam la
  finestra chiede quale usare (il più recente è già scelto) e cerca nella
  sua cartella `userdata`.
- Un gioco Steam che ha già un profilo si può riconfigurare: cambia solo la
  cartella dei salvataggi; id, backup, impostazioni, nota e stella restano.
  La finestra mostra la cartella usata adesso, e per più giochi chiede una
  volta sola prima di cambiarla.
- Emulatori (passo 7): trascinare uno dei 32 emulatori della 3.x (il
  programma o il suo collegamento) apre "Seleziona gioco ..." come la
  3.4: elenco dei giochi e "Seleziona tutti", senza altre domande. Solo per
  yuzu, Citron, Eden, Eglantine e Lichii, come nella 3.4, un gioco salvato
  in più cartelle ha una seconda pagina con la cartella da usare (la più
  recente è scelta, "Più recente"). Ogni gioco scelto diventa
  il profilo `<emulatore> - <gioco>`; un gioco che ha già un profilo per
  quella cartella viene saltato, un'altra cartella dello stesso gioco ne ha
  uno suo. Nessun gioco:
  il messaggio della 3.x "Nessun profilo di gioco trovato". RetroArch e
  ares hanno due pagine, come la 3.4: prima il core o la console, poi i
  suoi giochi, con Avanti e Indietro. I nomi dei profili non cambiano.
- Cartella delle ROM: mGBA, SameBoy, Snes9x, melonDS, ares e RetroArch
  possono salvare accanto alle ROM. Se non si trova niente, la finestra
  chiede "<emulatore> - Cartella ROM" (con il consiglio per ares e
  RetroArch su come scegliere una cartella dei salvataggi), poi il
  selettore di cartelle. La cartella si legge fuori dalla finestra (2
  livelli di sottocartelle al massimo, vedi `ss-emulators`); se ha dei
  salvataggi si ricorda e al trascinamento dopo non si chiede più. Niente
  trovato: la domanda torna col percorso. Nell'elenco dei giochi
  "Cambia cartella ROM..." ne sceglie un'altra.
- Nuovo profilo (passo 4): nome, poi percorso dei salvataggi, come la
  3.x (`NewProfileDialog`). "Seleziona da mondo Minecraft..." elenca i
  mondi del launcher ufficiale e delle istanze di Prism: il mondo dà nome e
  percorso al profilo.
- Modifica profilo (passo 5): clic destro su un profilo, "Modifica
  profilo". Al posto della lista, come la 3.x: nome, percorso dei
  salvataggi (bordo rosso se è dentro la cartella dei backup, arancione se
  non esiste), impostazioni proprie del profilo (numero di backup,
  compressione, dimensione massima, controllo dello spazio), backup
  automatico e icona.
- Backup automatico (riquadro in "Modifica profilo"): alla chiusura del
  gioco, quando i file cambiano o a intervalli fissi. "Processo" è un campo
  di testo con un elenco: per primo, in verde, il programma trovato dal
  profilo, poi i programmi in esecuzione ("Aggiorna" li rilegge). La
  casella della sincronizzazione online dice perché non si può attivare e
  propone i 15 minuti minimi. Si salva con le chiavi della 3.x.
- I backup automatici partono dopo che la lista si vede
  (`src/background.rs`, stesso `ServiceHost` e stesso `auto_backup.lock`
  della CLI) e si fermano all'uscita. Profili e impostazioni salvati
  valgono subito. Se li fa già un altro SaveState (per esempio
  `savestate-cli auto-backup run`), la finestra funziona lo stesso, lo dice
  nella barra in basso e riprova ogni 30 secondi. Un lavoro dell'utente e
  uno automatico non girano mai insieme. Dopo un backup automatico la lista
  si aggiorna.
- Notifiche come la 3.4: backup automatico (con la riga del cloud), esito
  di `--backup` dal collegamento sul desktop, anche se SaveState è chiuso.
  Al massimo 3 sullo schermo, le altre aspettano. Non prendono mai il
  focus. Col mouse sopra il tempo si ferma. Su Wayland le mostra il
  desktop.
- Tray: icona con "Mostra SaveState" ed "Esci", clic sinistro per aprire.
  Con "Riduci a icona alla chiusura" la X nasconde la finestra; con un
  backup automatico attivo lo fa sempre. `--minimized` parte nascosto. Un
  secondo avvio mostra la finestra (con `--minimized` no). Se il desktop
  Linux non ha un tray, la X chiude il programma e `--minimized` parte
  ridotto a icona nella barra: la finestra resta sempre raggiungibile.
- Menu del clic destro completo, nelle tre versioni della 3.4 (profilo,
  gruppo, più profili): nota, crea gruppo, modifica gruppo, separa,
  collegamento sul desktop, script Playnite e Heroic. "Carica sul cloud"
  si vede solo quando il cloud è collegato, come nella 3.x; durante un
  trasferimento resta grigio.
- Cestino sulle righe selezionate: cancella tutta la selezione dopo la
  conferma. I backup restano sempre.
- Note: anteprima col mouse sopra l'icona, clic per modificare (clic fuori
  = salva, Esc = annulla).
- Icone dei giochi: la lista si vede subito e le icone arrivano dopo, dal
  protocollo `icon` (`src/icon_protocol.rs`). "Cambia icona..." accetta
  un'immagine, un programma o un collegamento; la scelta si salva solo con
  "Salva". Si spengono dalle impostazioni. L'icona del gioco va anche sul
  collegamento sul desktop.
- In una sandbox il collegamento finisce in `<sandbox>/Desktop`, mai sul
  Desktop vero, e il doppio clic non fa un backup: un programma di sviluppo
  parte solo con `--config-dir`.
- Impostazioni (passo 6): l'ingranaggio apre "Impostazioni applicazione"
  al posto della lista. Si salvano: cartella dei backup (se manca, chiede
  se crearla), dimensione massima, numero di backup, compressione,
  controllo dello spazio, percorsi accorciati, icone dei giochi, "Riduci a
  icona alla chiusura" e "Avvia con Windows". L'ultima è la voce vera del
  sistema, letta e scritta da `ss-platform`; in una sandbox si vede ma non
  si cambia. La bandiera apre la scelta della lingua (vale dal prossimo
  avvio). "Cerca aggiornamenti" controlla subito. L'effetto di trascinamento
  si vede ma è disattivato.
- Modalità portatile (nelle impostazioni): dopo una conferma sposta
  configurazione e profili in `<cartella backup>/.savestate`, o li riporta
  sul computer, e riavvia SaveState. I file vecchi restano come copia.
  Con `--config-dir` fuori da una sandbox non si può usare.
- Aggiornamenti: il pallino accanto al titolo (disponibile, in
  scaricamento, pronto, errore) apre "Aggiornamento di SaveState" con le
  note, l'avanzamento, Annulla, "Salta questa versione" e "Vedi su GitHub".
  Il controllo automatico parte dopo che la finestra è pronta e tace se non
  c'è rete. "Installa e riavvia" si rifiuta, dicendolo, durante un backup, un
  ripristino o un trasferimento. Se la versione nuova non parte, torna
  quella di prima. Snap e WinGet mostrano il loro
  comando, il Flatpak dice di scaricare il file nuovo.
- Primo avvio: cartella dei backup, lingua e impostazioni; se nella cartella
  c'è già una configurazione propone di riprenderla. Una configurazione della
  3.x non è un primo avvio.
- Domande prima della Home: modalità portatile con il disco non pronto
  (Riprova, Riconfigura, Esci), cartella dei backup che manca, file di
  configurazione danneggiati. Quando il disco torna, la domanda si chiude da
  sola. Con `--minimized` e una domanda aperta la finestra si mostra.
- Log: il pulsante in basso a destra apre "Log console"; premuto per 1,5
  secondi accende la modalità sviluppatore (righe `DEBUG` e punteggi). I
  file sono in `<configurazione>/logs/`, senza password né token (vedi
  `ss-log`); il pulsante con la cartella nella barra del pannello li apre.
  La pagina scrive nel log le finestre aperte e chiuse, i messaggi con la
  risposta data, le notifiche e i tempi dell'avvio.
- Cloud: "Sync cloud" apre il pannello al posto di tutta l'area sotto la
  barra del titolo. Google Drive, cartella di rete, FTP, WebDAV, Git e RomM:
  collega e scollega, elenco con uno stato in parole per ogni profilo
  (quando si può dire: `08-ui-ux.md` §9), ordine per colonna, ricerca
  scrivendo; carica, scarica ed elimina (con conferma) si vedono solo con
  qualcosa di selezionato. Il
  pannello si vede subito e i dati di rete arrivano dopo; un server lento o
  spento non blocca la finestra e il collegamento si può annullare. Un
  trasferimento continua anche se si chiude il pannello, e nella Home la
  riga mostra una barra.
- Finestre di configurazione dei quattro servizi, con "Prova connessione"
  e il motivo dell'errore. Le password vanno solo nel portachiavi del
  sistema: la pagina sa solo che ce n'è una salvata. In una sandbox
  restano in memoria e si perdono alla chiusura.
- Google Drive: accesso nel browser, annullamento, campo per incollare
  l'indirizzo, uscita. Le pagine finali del browser sono tradotte. Una
  copia di SaveState compilata senza il client Google lo dice nel pannello.
- Impostazioni cloud (l'ingranaggio, blu quando il pannello è aperto):
  tutti i campi della 3.4. Valgono subito anche per i backup automatici.
- Dopo uno scaricamento, una cartella senza profilo si collega o diventa un
  profilo nuovo ("Configura il backup scaricato"). Doppio clic su una riga
  "da configurare" per riaprire la scelta.
- Controller (pezzo 6): i profili, le loro azioni, ogni finestra e ogni
  pannello si usano senza mouse. L'icona del
  controller nella barra del titolo apre il pannello: interruttore, stato
  del collegamento, un'azione per ogni pulsante, fino a 3 scorciatoie da 1 a
  3 pulsanti per un profilo, anche con SaveState nel tray. Vedi "Come
  funziona il controller".

**Riferimenti:** `docs/rust-rewrite/08-ui-ux.md` (Home e decisioni §20),
`docs/rust-rewrite/07-tauri-e-velocita.md`,
`docs/rust-rewrite/02-architettura-rust.md` §7.

## Sicurezza

Quale configurazione si apre lo decide `src/place.rs`:

| Programma | `--config-dir` dentro una sandbox | tutto il resto |
|---|---|---|
| di sviluppo (`pnpm sandbox`, `pnpm sandbox:build`, i test) | la sandbox | la finestra mostra un errore e non legge niente |
| pubblicato (`pnpm tauri build`) | la sandbox | la configurazione dell'utente: puntatore della modalità portatile, `--config-dir`, poi `%LOCALAPPDATA%\SaveState` |

Una sandbox è una copia con dentro il file `SAVESTATE-SANDBOX.txt`: lì,
in ogni versione, `ss-service` rifiuta qualunque scrittura fuori dalla sua
cartella. Le nostre prove non possono quindi toccare la configurazione, i
salvataggi e i backup veri.

**Attenzione:** un programma compilato senza `--debug` e avviato con un
doppio clic apre i profili veri e può fare backup automatici. Per provarlo
durante lo sviluppo serve `--config-dir <sandbox>/config`.

Per compilare il programma pubblicato (il risultato è
`target/gui-profile-menu/release/SaveState.exe`):

```powershell
pnpm tauri build --no-bundle -- --locked --target-dir ../../target/gui-profile-menu --bin savestate-gui
```

Google Drive c'è solo se durante la compilazione la variabile
`SAVESTATE_GOOGLE_CLIENT_SECRET_JSON` contiene il client di Google.

### Il primo avvio su una configurazione della 3.x

1. Prima di qualunque scrittura i file della 3.x vengono copiati in
   `backup-v3/<data_ora>/`, nella cartella di configurazione (vedi il README
   di `ss-store`). Se la copia non riesce, la finestra dice "Copia di
   sicurezza non riuscita" e offre solo Riprova ed Esci.
2. Un messaggio, una volta sola, dice dov'è la copia e di non usare la 3.x
   insieme alla 4.0.
3. Se la 3.x è aperta, il messaggio lo dice a ogni avvio. Si aggiorna da
   solo quando la si chiude; "Continua comunque" va avanti.

Backup automatici, sincronizzazione e controllo degli aggiornamenti partono
solo dopo queste risposte. Con `--minimized` la finestra si mostra lo stesso
se c'è una domanda.

Per provarlo in una sandbox: il file `savestate-3x-running.txt` nella
sandbox fa finta che la 3.x sia aperta. Nel browser:
`?start=old`, `old-running`, `old-open`, `copy-failed`.

### Tornare alla 3.x

Chiudere la 4.0 (anche dall'icona vicino all'orologio) e copiare il
contenuto di `backup-v3/<data_ora>/` nella cartella di configurazione,
sostituendo i file. Tornano byte per byte quelli di prima (test
`real_configuration.rs` di `ss-service`). Di solito la copia è una sola; ce
n'è un'altra ogni volta che la 3.x ha riscritto i file dopo la 4.0, quindi
si sceglie per data.

Senza tornare indietro, la 3.x apre i file della 4.0 così (provato con i
moduli veri della 3.x): i profili ci sono tutti, i **gruppi** no e i loro
profili compaiono sciolti; mancano le password FTP e WebDAV. Al primo
salvataggio la 3.x riscrive i file e i gruppi si perdono anche per la 4.0.

### La sandbox

La sandbox si crea con `make-sandbox` (`src/bin/make-sandbox.rs`):

- `--demo`: i profili della foto della 3.4, con salvataggi finti piccoli e
  backup veri. Non legge niente di vero. In `games/` ci sono programmi
  finti con un'icona, in `pictures/` file per provare "Cambia icona...",
  in `pc/` il computer finto (sotto).
- `--from-real`: copia la configurazione vera della 3.x **leggendola
  soltanto**. I percorsi dei salvataggi vengono riscritti verso
  `saves/` nella sandbox; la cartella dei backup diventa `backups/` nella
  sandbox; si copiano gli ultimi 3 backup di ogni profilo (più quelli
  bloccati), al massimo 2 GB, saltando i file oltre 200 MB.
  `cloud_settings.json` non viene copiato. Senza `--write` stampa solo cosa
  copierebbe. Non crea `pc/`.
- `--computer`: aggiunge soltanto `pc/` a una sandbox che c'è già.

### Il computer finto (`pc/`)

Steam, Minecraft, launcher ed emulatori si cercano nel computer, non nella
configurazione. Se la sandbox ha una cartella `pc/`, la finestra cerca
**solo** lì: niente cartelle vere, niente registro di Windows, niente store
Steam vero. Dentro ci sono `Steam` (10 giochi, 2 account), `Users/Player`
(con `AppData`: Minecraft, Prism, Playnite con 256 giochi, Heroic vuoto),
`RetroArch`, `ares`, `Playnite`, `Heroic` e `Games` (4 giochi, uno senza
salvataggi). Tutti file finti e piccoli.

**Attenzione:** una sandbox senza `pc/` (per esempio una `--from-real`)
legge Steam, Minecraft e librerie veri, senza mai scriverci, e chiede lo
stato Steam Cloud allo store vero. Per non farlo si aggiunge `pc/`; per
tornare indietro si cancella quella cartella.

```powershell
pnpm sandbox:create --computer
```

Lo stato Steam Cloud, con `pc/`, arriva solo dallo store finto di
`cloud-servers` (sotto), che scrive l'indirizzo in `steam-test.json`. Senza,
le icone restano sconosciute.

## Come si avvia

Una volta sola, dalla cartella `apps/savestate-gui`:

```powershell
pnpm install
```

Crea la sandbox (prima la prova, poi davvero):

```powershell
pnpm sandbox:create --from-real
```

```powershell
pnpm sandbox:create --from-real --write
```

Avvia la finestra sulla sandbox (`target/gui-sandbox`):

```powershell
pnpm sandbox
```

### Provare il cloud senza account

Dalla cartella principale, in un altro terminale, prima di aprire la finestra:

```powershell
cargo run -p ss-cloud-testkit --bin cloud-servers -- target/gui-sandbox
```

Avvia su questo computer server finti (WebDAV, WebDAV lento, WebDAV che non
risponde, FTP, FTPS, una cartella di rete, un RomM e un Google finti) e scrive gli
indirizzi. Nome utente e password sono sempre `test`, per RomM c'è il token. Con il file
`google-test.json`, che scrive nella sandbox e toglie con Invio, la finestra
usa il Google finto. Fuori da una sandbox quel file non viene mai letto, e
sono accettati solo indirizzi `127.0.0.1`. Con le stesse regole avvia anche
uno store Steam finto (`steam-test.json`): risponde in poco più di mezzo
secondo per gioco, e metà dei giochi ha il cloud.

### Provare gli aggiornamenti senza GitHub

In una sandbox la finestra non chiede mai niente a GitHub vero. Con la
finestra di `pnpm sandbox` si provano il controllo, le note e "Salta questa
versione": non può installare, perché l'aggiornamento sostituisce il programma
in uso e una build di sviluppo si rifiuta. In un altro terminale, dalla
cartella `apps/savestate-gui`:

```powershell
pnpm sandbox:updates --broken
```

Pubblica una versione finta, scrive `update-test.json` nella sandbox e lo
toglie con Invio. Per provare anche scaricamento, installazione e riavvio
serve un programma completo, copiato nella sandbox:

```powershell
pnpm sandbox:build
```

```powershell
pnpm sandbox:updates --install ../../target/gui/debug/SaveState.exe
```

```powershell
& "../../target/gui-sandbox/app/SaveState.exe" --config-dir ../../target/gui-sandbox/config
```

`--broken` pubblica una versione che non parte (deve tornare quella di
prima), `--slow` rallenta lo scaricamento. La firma è fatta con le chiavi di
prova pubbliche. Una build di rilascio con `local-test-server` non compila.

Con `pnpm sandbox` "riavvia" chiude soltanto (la pagina viene dal server di
sviluppo): si rilancia a mano.

### Provare il controller senza averlo

Solo nelle versioni di sviluppo e solo in una sandbox: se all'avvio c'è
`<sandbox>/fake-controller.txt`, il controller è quel file. Prima di avviare
la finestra:

```powershell
pnpm sandbox:press plug
```

Poi, con la finestra davanti, da un altro terminale (il numero iniziale
sono i millisecondi per tornare sulla finestra):

```powershell
pnpm sandbox:press 3000 Down*3 A
```

`LB+Y` sono due pulsanti insieme, `hold:LT A release` tiene LT, `unplug` e
`plug` scollegano e ricollegano. L'elenco è all'inizio di
`tools/controller-press.mjs`. Per tornare a un controller vero si cancella
il file e si riavvia.

## Controlli

Dalla cartella `apps/savestate-gui`:

```powershell
pnpm check
```

(`typecheck` + `lint` con oxlint + test con `vitest`.) Dalla cartella
principale:

```powershell
cargo test -p savestate-gui
```

```powershell
cargo clippy -p savestate-gui --all-targets -- -D warnings
```

L'anteprima nel browser (`pnpm dev`, poi `http://localhost:1421`) usa un
servizio finto (`ui/src/api/mock.ts`) con i profili della foto della 3.4:
serve per controllare la grafica senza Rust. `?theme=light` (o `oled`) e
`?lang=it` cambiano tema e lingua. Per il backup automatico: `?notify` (una notifica
per tipo), `?tray=off`, `?auto=other` o `failed`,
`?autostart=sandbox`, `unsupported`, `taskmanager` o `copy` (vedi l'inizio
di `mock.ts`). Per il primo avvio e le domande: `?start=first`,
`first-found`, `portable`, `broken`, `folder`, ...; per gli aggiornamenti
`?update=available`, `downloaded`, `failed`, `flatpak`, `busy`, ...; `?log`
riempie il log (l'elenco è all'inizio di `mockSetup.ts`). Un backup automatico attivato e salvato ne fa partire uno finto
dopo 4 secondi. Per il cloud: `?cloud=ready` (collegato), `saved` (servizi
già configurati), `error`, `password` (rifiutata), `slow`, `nogoogle`,
`nobrowser`, `full` (limite di spazio) e `damaged` (file delle impostazioni
rovinato); senza, il primo collegamento a Google apre l'accesso. Per i
giochi: `?steam=none`, `empty`, `one` (un account) o `many` (600 giochi),
`?minecraft=none`; i file trascinati contano per il nome: più file insieme,
`playnite` (600 giochi), `heroic` (vuota), `retroarch`, `ares`, `shadps4`,
`xenia`, `azahar`, `sameboy`, un nome con `roms` (l'emulatore ha una cartella
delle ROM ricordata), più file `Twin ...` (stessa cartella) o `Nested ...`
(uno dentro l'altro), un nome con
`backup` (un collegamento di SaveState), `nogames` (emulatore senza giochi) o
`slow` (ricerca lunga, per provare Annulla). `?fail=tooBig` (o un altro
codice) fa fallire i backup. Per il
controller: `?pad=on` (collegato, con due scorciatoie) o `off`; dalla console
`pad.press("Down", 3)`, `pad.hold("LT")`, `pad.release()`, `pad.unplug()`,
`pad.shortcut(0, true)` (dal tray).

I testi tagliati si cercano con uno strumento, senza avviare altro (serve
Chrome o Edge):

```powershell
pnpm cut-texts
```

Apre ogni pannello e finestra in inglese e nelle 8 lingue e segnala i testi
tagliati, che escono dal loro spazio o che finiscono sotto un pulsante (circa
un minuto per tema). `--theme light` prova solo il tema chiaro, `--lang it,de` e
`--only settings,playnite` riducono la prova, `--shots <cartella>` salva le
foto. Una finestra nuova va aggiunta in `tools/cut-texts-scenes.mjs`.

## File

| File | Contenuto |
|---|---|
| `src/main.rs` | avvio: un'istanza sola, apertura del servizio, finestra nascosta finché la pagina è disegnata |
| `src/args.rs` | riga di comando (`--config-dir`, `--exit-when-ready`) |
| `src/commands.rs` | i comandi che la pagina chiama; il lavoro lungo va su un altro thread |
| `src/drop_payload.rs` | dal drop della pagina al formato di `ss-sources`; cartella di Steam dal registro |
| `src/webview2_missing.rs` | Windows senza WebView2: messaggio con la pagina di Microsoft, invece di chiudersi in silenzio |
| `src/webview2_files.rs` | Windows: i percorsi veri dei file trascinati, chiesti a WebView2 (gestore "ibrido" della fase 0) |
| `src/icon_protocol.rs` | le icone dei giochi per la pagina (`http://icon.localhost/<id>?size=..`) |
| `src/theme.rs` | il colore della finestra prima che la pagina sia disegnata, dagli stessi file dei temi; i comandi dei temi dell'utente |
| `src/toast.rs` | le notifiche in basso a destra: contenuto, posto, coda (3.x `NotificationPopup`) |
| `src/background.rs` | i backup automatici mentre la finestra è aperta o nel tray |
| `src/cloud.rs` | i comandi del cloud: collegamento, trasferimenti, accesso a Google nel browser |
| `src/games.rs` | i comandi di Steam, Minecraft e più giochi insieme; le ricerche lunghe con il loro annullamento |
| `src/updates.rs` | aggiornamenti: controllo silenzioso, scaricamento, installazione |
| `src/startup.rs` | le domande prima della Home, riavvio, righe del log per il pannello |
| `src/handover.rs` | lasciare il posto a un altro SaveState (dopo un aggiornamento o un riavvio) e riprenderlo se non parte |
| `src/place.rs` | quale configurazione si può aprire (sandbox o quella vera) e dove stanno i dati della pagina |
| `src/controller.rs` | il controller: thread di lettura, "la finestra è davanti", eventi per la pagina, quello finto della sandbox |
| `src/milestones.rs` | i tempi dell'avvio e il motivo della chiusura, nel log |
| `src/tray.rs` | icona e menu del tray |
| `src/window_state.rs` | la finestra si riapre dove era stata chiusa |
| `src/bin/make-sandbox.rs` | crea la sandbox (`--demo`, `--from-real`, `--computer`) |
| `src/bin/make-sandbox/computer.rs` | il computer finto `pc/` |
| `src/bin/update-server.rs` | il GitHub finto per provare gli aggiornamenti (solo con `local-test-server`) |
| `tools/controller-press.mjs` | preme i pulsanti del controller finto |
| `tools/cut-texts.mjs`, `cut-texts-scenes.mjs` | cerca i testi tagliati nell'anteprima; l'elenco delle finestre da aprire |
| `tauri.conf.json`, `capabilities/` | cosa può fare la pagina: solo i nostri comandi e la sua finestra |
| `ui/src/main.tsx` | avvio della pagina: lingua, tema, elenco, icone, poi mostra la finestra |
| `ui/src/MainWindow.tsx` | la Home e i flussi di backup e ripristino (3.x `main_window.py`, `gui_handlers.py`) |
| `ui/src/Startup.tsx` | prima della Home: quale domanda mostrare |
| `ui/src/dialogs/FirstLaunchDialog.tsx`, `StartupDialog.tsx` | il primo avvio; le altre domande (3.x `main.py`, `backup_dir_validator.py`) |
| `ui/src/dialogs/UpdateDialog.tsx`, `ReleaseNotes.tsx` | "Aggiornamento di SaveState" e le note (3.x `update_dialog.py`) |
| `ui/src/gui_components/UpdateIndicator.tsx` | il pallino accanto al titolo (3.x `update_indicator.py`) |
| `ui/src/gui_components/ConsoleLog.tsx` | il pannello del log e il suo pulsante |
| `ui/src/Setup.css` | misure e colori di queste finestre |
| `ui/src/common/firstDrawing.ts` | che cosa aspettare prima di mostrare la finestra, e per quanto |
| `ui/src/common/markdown.ts` | le note di una versione: da Markdown a testo sicuro, mai HTML |
| `ui/src/common/updates.ts`, `startup.ts`, `developer.ts` | testi e stati di aggiornamenti, domande e modalità sviluppatore |
| `ui/src/gui_components/ProfileListManager.tsx` | la tabella dei profili |
| `ui/src/gui_components/useProfileSearch.ts` | la ricerca della Home: che cosa apre e che cosa chiude il campo |
| `ui/src/gui_components/DragDropHandler.tsx` | l'overlay "Drop Here" e la lettura del drop |
| `ui/src/gui_components/SearchOverlay.tsx` | "Ricerca..." sopra tutta la finestra, con Annulla ed Esc |
| `ui/src/gui_components/BusyIndicator.tsx` | la barra in basso mentre il programma lavora o cerca (3.x `BusyIndicator`) |
| `ui/src/gui_components/ProfileCreationManager.tsx` | dopo il drop, Trova giochi o Nuovo profilo: messaggi, percorso dei salvataggi, nuovo profilo |
| `ui/src/gui_components/MultiProfileDialog.tsx` | "Gestisci profili": più giochi insieme (3.x `multi_profile_dialog.py`) |
| `ui/src/gui_components/FindGamesPage.tsx` | "Trova giochi" (4.1): una categoria per ogni launcher e una per i giochi trovati dai loro salvataggi |
| `ui/src/gui_components/FindGamesSteam.tsx` | la categoria Steam: Steam Cloud e scelta dell'account (3.x `steam_dialog.py`) |
| `ui/src/dialogs/MinecraftDialog.tsx` | "Seleziona mondo Minecraft" (3.x `minecraft_dialog.py`) |
| `ui/src/dialogs/GameDialogs.css` | misure e colori di queste tre finestre |
| `ui/src/dialogs/EmulatorSelectionDialog.tsx` | "Seleziona gioco ...": i giochi di un emulatore trascinato e la cartella di ognuno (3.x `emulator_selection_dialog.py`); le due pagine di RetroArch e ares (3.x `retroarch_dialog.py`, `ares_dialog.py`) |
| `ui/src/gui_components/SavePathSelectionDialog.tsx` | "Conferma percorso salvataggi": scelta tra i percorsi trovati |
| `ui/src/gui_components/ProfileContextMenu.tsx` | il menu del clic destro sulla tabella |
| `ui/src/gui_components/ProfileIcon.tsx` | l'icona nella tabella e la riga "Icona: Cambia icona... Reimposta" (3.x `icon_extractor.py`) |
| `ui/src/gui_components/NotePopupWidget.tsx` | la nota di un profilo: anteprima e modifica (3.x `note_popup_widget.py`) |
| `ui/src/gui_components/ProfileEditor.tsx` | "Modifica profilo" al posto della lista (3.x `show_profile_editor`, `handle_profile_edit_save`) |
| `ui/src/gui_components/AutoBackupBox.tsx` | il riquadro "Backup automatico" dell'editor (3.x `auto_backup_group`) |
| `ui/src/gui_components/SpinBox.tsx` | la casella numerica |
| `ui/src/dialogs/settingsSave.ts` | il salvataggio delle impostazioni con le sue domande, comune al primo avvio |
| `ui/src/dialogs/SettingsDialog.tsx` | "Impostazioni applicazione" al posto della lista (3.x `show_settings_panel`, `handle_settings_save`) |
| `ui/src/gui_components/SettingsPages.tsx` | la forma dei due pannelli di impostazioni (applicazione e cloud): sezioni a sinistra, una riga per opzione. Per un'opzione nuova basta una `SwitchRow` o una `SettingRow` in una sezione |
| `ui/src/gui_components/LanguageSelector.tsx` | pulsante con la bandiera e scelta della lingua (3.x `language_selector.py`) |
| `ui/src/Panels.css` | misure e colori dei pannelli, del menu e della scelta della lingua |
| `ui/src/gui_components/CenteredIconButton.tsx` | i pulsanti grandi con icona |
| `ui/src/gui_components/EmptyStateWidget.tsx` | la tabella vuota |
| `ui/src/gui_components/svg_icons.tsx` | le icone (da `icons/*.svg` della 3.x), e quale disegno usa ogni tema: si decide solo qui |
| `ui/src/gui_components/lineIcons.tsx` | i disegni a linee: griglia 20 × 20, tratto 1,5, un colore |
| `ui/src/gui_components/ThemesPage.tsx` | la sezione "Temi" delle impostazioni, con le anteprime e le azioni |
| `ui/src/gui_components/ThemeEditor.tsx`, `ColorField.tsx`, `ThemeSample.tsx` | l'editor dei temi: i campi, un colore con i suoi cursori, i pezzi del programma accanto |
| `ui/src/gui_components/ThemeNotice.tsx` | "Torna a ...", quando un tema non si riesce a leggere |
| `ui/src/dialogs/userThemes.ts` | importare, esportare ed eliminare un tema, con le domande |
| `ui/src/Themes.css` | misure della sezione "Temi" e dell'editor |
| `ui/src/dialogs/RestoreDialog.tsx` | scelta del backup da ripristinare |
| `ui/src/dialogs/GroupDialog.tsx` | crea e modifica gruppo; scelta dei membri da ripristinare (3.x `group_dialog.py`) |
| `ui/src/dialogs/ScriptDialog.tsx` | istruzioni e script per Playnite e Heroic |
| `ui/src/dialogs/ManageBackupsDialog.tsx` | Gestisci backup: elenco, blocco, cancellazione |
| `ui/src/dialogs/Dialog.tsx` | finestre di messaggio (Sì/No, OK) dentro la finestra |
| `ui/src/cloud_utils/useCloud.tsx` | lo stato del cloud e tutti i flussi (3.x `cloud_panel.py`) |
| `ui/src/cloud_utils/CloudPanel.tsx` | "Sync cloud", il pannello principale (3.x `cloud_panel.py`) |
| `ui/src/cloud_utils/cloudTable.ts`, `cloudMessages.ts` | righe della tabella, ordine, stati; testi di errori e risultati |
| `ui/src/cloud_utils/CloudSettingsPanel.tsx` | "Impostazioni salvataggi cloud" (3.x `cloud_settings_panel.py`) |
| `ui/src/cloud_utils/*ConfigDialog.tsx`, `ProviderForm.tsx` | le finestre di FTP, WebDAV, cartella di rete, Git e RomM, e la parte comune |
| `ui/src/cloud_utils/RommLinkDialog.tsx`, `rommLinks.ts` | "Collega a RomM": quale gioco riceve i backup di un profilo |
| `ui/src/cloud_utils/RommNewGame.tsx` | il "+" di quella finestra: crea in RomM un gioco che non c'è e aspetta la scansione |
| `ui/src/cloud_utils/GoogleSignInDialog.tsx` | l'attesa dell'accesso a Google |
| `ui/src/cloud_utils/CloudProfileLinkDialog.tsx` | "Configura il backup scaricato" |
| `ui/src/cloud_utils/Cloud.css` | misure e colori del cloud |
| `ui/src/controller/focus.ts` | il gestore del focus: una regola sola per Home, pannelli e finestre (3.x `_ctrl_*`, `controller_dialog_badger.py`) |
| `ui/src/controller/layers.ts` | cosa è aperto sopra la finestra, dal basso in alto |
| `ui/src/controller/model.ts`, `capture.ts` | pulsanti, azioni, colori, dove va uno spostamento; la scelta di una scorciatoia |
| `ui/src/controller/Controller.css` | cornice del focus, lettere sui pulsanti, pannello |
| `ui/src/gui_components/ControllerPanel.tsx`, `ControllerShortcutsPanel.tsx` | "Impostazioni controller" e la scheda "Scorciatoie" (3.x `controller_panel.py`, `controller_shortcuts_panel.py`) |
| `ui/src/common/i18n.ts` | `tr()` e `trn()`: le traduzioni da `lang/*.json` della 3.x |
| `ui/src/common/log.ts` | `logLine`: una riga della pagina nel log del programma |
| `ui/src/common/errors.ts` | il testo di ogni codice di errore di Rust: per le finestre, le notifiche e la riga di stato |
| `ui/src/common/notices.ts` | i testi delle notifiche e dei problemi di backup e cloud |
| `ui/src/common/format.ts` | date, dimensioni, testo della colonna "Info backup" |
| `ui/src/common/themes.css` | i colori di Scuro e Chiaro, e il nome di ogni variabile |
| `ui/src/common/theme.ts` | i temi che ci sono, quello salvato e quello sullo schermo |
| `ui/src/common/themeFile.ts` | il formato di un tema e i suoi controlli ([12-temi.md](../../../docs/rust-rewrite/12-temi.md)) |
| `ui/src/common/themeColors.ts`, `colors.ts` | dai colori principali a tutte le variabili; mescolare e misurare i colori |
| `ui/src/common/lines.css` | che cosa cambia oltre ai colori: caselle e segni a linee, la luce della riga selezionata |
| `ui/src/common/userThemes.ts`, `themeReading.ts` | il file di un tema, i nomi liberi, che cosa fare di uno importato; che cosa si legge male |
| `ui/src/themes/*.json` | i temi nostri fatti di un file (OLED) |
| `ui/src/api/service.ts` | le chiamate a Rust |
| `ui/src/api/types.ts` | i dati che arrivano da Rust (uguali a `ss-service/src/views.rs`) |
| `ui/src/api/mock.ts` | servizio finto per l'anteprima nel browser |
| `ui/src/api/mockThemes.ts` | i temi finti dell'anteprima (`?themes=many`, `?pick=...`) |
| `ui/src/api/mockCloud.ts` | il cloud finto dell'anteprima |
| `ui/src/api/mockGames.ts` | Steam, Minecraft, librerie, RetroArch e ares finti dell'anteprima |
| `ui/src/api/mockSetup.ts` | aggiornamenti, primo avvio, portatile e log finti dell'anteprima |
| `ui/src/api/mockController.ts` | il controller finto dell'anteprima |
| `ui/src/api/mockToasts.tsx` | le notifiche dell'anteprima, dentro la pagina |
| `ui/src/gui_components/NotificationPopup.tsx` | la scheda di una notifica |
| `ui/src/toast.tsx` | la pagina di una finestra di notifica |

## Perché queste librerie

Il tray usa le funzioni `tray-icon` e `linux-ksni` di Tauri, senza plugin.
Su Linux `ksni` (Unlicense) parla da solo con il tray via D-Bus: evita
`libayatana-appindicator`, che andrebbe installata a parte. Con
`ksni` arrivano in `Cargo.lock` `pastey` (macro), `task-local` e
`crossbeam-queue`, solo per Linux. Nessun `unsafe` nostro.

`open` (MIT) apre la pagina di Google nel browser predefinito, su Windows e
Linux. `ss-cloud-testkit`, che non viene mai distribuito, usa anche
`socket2`: era già in `Cargo.lock`.

La cartella si apre con `ss-platform`, quindi `tauri-plugin-opener` non
c'è più. Le icone si leggono in `ss-platform` (`image` e `resvg`, spiegate
nel suo README). `ss-platform` serve qui solo a `make-sandbox`, per creare
i programmi finti con un'icona. `ss-updater` serve solo a `update-server`,
con la feature `local-test-server`. `tracing` (MIT) sono le macro del log.

`happy-dom` (MIT, solo sviluppo) dà ai test una pagina senza browser: serve
per provare il gestore del focus su pulsanti e finestre veri. Le librerie
che leggono il controller sono spiegate in `ss-controller`.

## Come funziona il controller

- **Home.** Croce o levetta scorrono la lista; ogni pulsante fa l'azione
  scelta nel pannello, premendo lo stesso pulsante che si vede sullo schermo.
  Con LT tenuto valgono i pulsanti di "Generale". Le frecce muovono solo il
  profilo scelto, come nella 3.x: sulla prima e sull'ultima riga si fermano,
  Sinistra e Destra non fanno niente. Pulsanti, barra del titolo, stella, "+"
  e registro non prendono mai il focus: nella barra del titolo si usa il
  mouse.
- **Pannelli e finestre: una regola sola.** Le frecce vanno al controllo più
  vicino, A lo usa, B torna indietro, Start preme il pulsante verde, LB e RB
  saltano. In una lista le frecce scelgono e A preme il pulsante verde; X
  usa la casella o il lucchetto della riga. Una tendina o un numero si apre
  con A, si cambia con le frecce, si conferma con A o si annulla con B.
- **Una lista è una cosa sola.** Su e Giù vanno da una riga all'altra; la
  freccia tenuta premuta si ferma in fondo, e solo una pressione nuova porta
  ai pulsanti. Tornando nella lista si è sulla riga lasciata. Ovunque la
  freccia opposta annulla l'ultimo spostamento. Le liste sono in `LISTS` di
  `focus.ts` (`role="listbox"`, `role="list"`, `.check-list`, ...): una lista
  nuova usa uno di quelli.
- **Chi scrive una finestra nuova** di solito non deve fare niente: `Dialog`
  si registra da solo. Se serve, gli attributi `data-pad-key="X"` (questo
  pulsante si preme con X), `data-pad-first` (il focus parte da qui),
  `data-pad-scroll` (testo da scorrere), `data-pad-skip` (da saltare). Una
  cosa aperta sopra la finestra senza `Dialog` chiama `useLayer`.
- **Sicurezza.** Con un altro programma davanti non esce niente, tranne le
  scorciatoie segnate per il tray. Ripristino e cancellazione chiedono
  sempre conferma, anche dal tray (la finestra viene davanti), e il focus
  parte dalla risposta sicura. Il pulsante che ha aperto una finestra va
  lasciato prima che un altro possa rispondere.
- **Mouse e controller.** Il mouse toglie subito l'aspetto del controller;
  dopo mezzo secondo un pulsante lo rimette, senza fare altro. Il focus del
  controller è un attributo (`data-pad-focus`), non quello del browser: `Tab`
  continua a funzionare come prima.

## Differenze volute dalla 3.x (backup automatico)

Quelle dei crate hanno un test `differs_from_3x_*`; le altre sono qui.

- Processi: prima quelli che usano più memoria. La 3.x guardava anche la
  GPU, ma servirebbe codice `unsafe`. I programmi di sistema si nascondono
  per nome intero: la 3.x nascondeva anche i giochi con un pezzo di quel
  nome.
- "Alla chiusura del gioco" senza un programma non si salva: la 3.x lo
  salvava e il backup non partiva mai.
- Un profilo senza backup automatico resta senza la voce `auto_backup`: la
  3.x la scriveva in ogni profilo modificato.
- La casella online guarda le impostazioni salvate, non se il cloud è
  collegato in quel momento.
- Lo stesso problema di un profilo si dice una volta, fino a quando si
  risolve; la 3.x lo ripeteva a ogni tentativo.
- Cartella dei salvataggi sparita: una notifica sola, che resta 30 secondi
  e nomina al massimo 5 profili (gli altri sono contati). Un disco non
  collegato si dice solo dopo una settimana. I dettagli sono nel log. La
  3.x lo scriveva solo nel log.
- Backup fatto ma non inviato: il titolo è il nome del gioco, non "Backup
  automatico non riuscito".
- "In esecuzione in background" è una notifica di SaveState, non un
  fumetto di Windows.
- Più collegamenti `--backup` insieme, con SaveState chiuso: ogni programma
  mostra la sua notifica nello stesso angolo, una sopra l'altra. La 3.x le
  metteva in fila con un file. Con SaveState aperto stanno in fila.

## Differenze volute dalla 3.x (cloud)

- Il pannello si apre subito e il collegamento si può annullare.
- Cambiare servizio scollega quello di prima.
- Gli errori dicono il motivo (password, certificato, server che non
  risponde), non solo "connessione non riuscita".
- La password salvata vale solo per quel server e quel nome utente: se
  cambiano, va riscritta. Quella della cartella di rete sta nel
  portachiavi, la 3.x la chiedeva ogni volta.
- FTPS: c'è la casella "Verifica certificato SSL". Accesa per chi inizia
  adesso, spenta per chi arriva da una 3.x senza quella voce.
- L'accesso a Google aspetta 5 minuti (nella 3.x 3).
- Dopo uno scaricamento le richieste di configurazione si fermano al primo
  "Annulla"; un messaggio dice quante cartelle restano.
- La sincronizzazione periodica avvisa solo se ha caricato qualcosa, o una
  volta per ogni problema.
- "Elimina" è spento quando non c'è niente da eliminare. Nel tema chiaro i
  colori degli stati sono più scuri, per leggerli.
- Lo stato dello spazio porta il nome del servizio attivo.
- "Prova connessione" aspetta al massimo 15 secondi un server che non
  risponde (`differs_from_3x_a_test_does_not_wait_a_minute_for_a_silent_server`);
  prima un minuto. Git non ha questo limite: lavora in una cartella di
  questo computer e non si può lasciare a metà.

## Differenze volute dalla 3.x (Steam e più giochi insieme)

Quelle dei crate hanno un test `differs_from_3x_*`; le altre sono qui.

- Un gioco senza cartella trovata non diventa mai un profilo. Con Steam e
  più giochi, la 3.x in una lingua diversa dall'inglese salvava il testo
  "(Nessun percorso trovato)" come percorso.
- Un profilo esistente non cambia mai senza dirlo: la finestra mostra la
  cartella usata adesso, o chiede "Vuoi usare la nuova cartella?". La 3.x lo
  sostituiva e perdeva le impostazioni proprie.
- Nell'elenco Steam un profilo si riconosce anche dalla cartella del gioco,
  non solo dal nome: un profilo rinominato resta "[PROFILO ESISTENTE]".
- Lo stato Steam Cloud non blocca niente: si può configurare un gioco o fare
  un backup mentre arriva.
- "Annulla" durante l'analisi risponde subito, anche a metà di un gioco.
- Un gioco di una libreria non salva la sua cartella come programma da
  avviare: la 3.x la scriveva in `game_executable`.
- Un mondo Minecraft con un nome già usato diventa "Nome (2)": la 3.x si
  fermava con un errore.
- Il Nuovo profilo resta aperto sotto l'elenco dei mondi: Annulla torna lì.

## Differenze volute dalla 3.x (emulatori)

- Memory card nuova di un gioco che ha già un profilo: entra in quel
  profilo, e la finestra lo dice e consiglia un backup. La 3.x la saltava.
- Conferma del ripristino: i percorsi che il backup non contiene sono in un
  elenco a parte, "restano come sono".
- Due utenti PS3 o PS4 con lo stesso gioco: due righe con il nome
  dell'utente ("utente 2" se non ha un nome).
- xemu: la finestra Ripristina normale con una riga sul disco (3.x:
  `xemu_restore_dialog.py`). Se il disco manca, non si può usare o xemu è
  aperto, "Ripristina" è spento; si riaccende da solo dopo la chiusura di
  xemu.
- Ripristino di più profili: i saltati sono divisi per motivo. La 3.x
  scriveva "nessun backup" per tutti.
- "Indietro" in "Seleziona gioco ..." è un pulsante con la freccia nostra.
  Con il controller B torna alla pagina prima; Esc chiude, come prima.
- La cartella delle ROM ricordata si legge sotto l'elenco dei giochi
  (percorso lungo accorciato, intero al passaggio del mouse). "Dimentica"
  toglie solo quel ricordo: nessun file viene cancellato, e l'elenco diventa
  quello del prossimo trascinamento.

## Come compare la finestra

La finestra nasce nascosta e si mostra già completa. `main.tsx` legge le
impostazioni, poi insieme la lingua, le domande dell'avvio e l'elenco dei
profili con i loro backup; disegna la Home, aspetta le icone che si vedono e
chiama `window_ready`. Quello che può andare piano non la trattiene
(`common/firstDrawing.ts`):

- backup non contati entro 400 ms (disco lento): l'elenco compare senza i
  numeri, che arrivano dopo nel posto già tenuto libero;
- pagina non disegnata entro 250 ms: su Linux WebKit non disegna una finestra
  nascosta, quindi la finestra compare lo stesso (prima restava nascosta);
- icone non pronte entro 400 ms (la prima volta si leggono dal programma del
  gioco): arrivano dopo, anche loro nel loro posto;
- backup automatico, controllo degli aggiornamenti e cloud partono quando la
  finestra è già sullo schermo.

Nel registro ogni fase ha il suo tempo ("Start, ..."). Nell'anteprima
`?slowlist` fa aspettare i numeri dei backup tre secondi.

## Quando un aggiornamento è "riuscito"

Il vecchio programma aspetta che il nuovo confermi, al massimo 90 secondi;
poi rimette sé stesso. La conferma parte da `window_ready`: la pagina è
disegnata, la finestra è sullo schermo (o nel tray, se era voluto) e la
configurazione si è aperta. All'inizio di `main` sarebbe troppo presto: un
programma che non riesce ad aprire la finestra avrebbe già confermato e la
versione buona sarebbe persa. Se il nuovo programma non riesce ad aprire la
configurazione, si chiude da solo e torna il vecchio.

Prima di avviare il nuovo, il vecchio ferma i lavori, lascia
`auto_backup.lock` e il canale "un solo SaveState" (`src/handover.rs`); se il
nuovo non parte, li riprende e continua.

## Differenze volute dalla 3.x (aggiornamenti, avvio, log)

Quelle dei crate hanno un test `differs_from_3x_*`; le altre sono qui.

- "Salta questa versione" vale subito; nella 3.x serviva premere "Scarica".
- "Cerca aggiornamenti" nelle impostazioni: nella 3.x, con il controllo
  spento o una versione saltata, non c'era modo di controllare.
- Le note di una versione sono testo e Markdown semplice, senza HTML né
  immagini; i link si aprono solo nel browser e solo se `https`.
- Nel primo avvio "Annulla" permette anche di tornare indietro; la lingua
  scelta si vede subito; c'è la casella del controllo aggiornamenti.
- I file danneggiati si dicono, con la copia tenuta, e si possono riprendere
  dalla cartella dei backup. I problemi piccoli si dicono una volta sola.
- Dopo la modalità portatile SaveState non propone di cancellare i file
  rimasti sul computer.
- Il log resta su disco. Nella 3.x si perdeva alla chiusura.
- Il gruppo "Ripristina backup configurazione" della 3.x non c'è: nella 3.4
  non si raggiunge; il ripristino è nel primo avvio e nelle domande.

## Differenze volute dalla 3.x (controller)

Con un test `differs_from_3x_*` in `ui/src/controller/`, `ss-controller` e
`ss-service`:

- Una domanda pericolosa parte da "No". Nella 3.x A rispondeva sempre "Sì".
- Il primo pulsante dopo il mouse mostra soltanto dove si è; nella 3.x
  faceva subito l'azione.
- Un pulsante "(Nessuna — disattivato)" non fa niente; nella 3.x restava
  l'azione di partenza.
- In ogni finestra si raggiunge ogni controllo. Nella Home no, come nella
  3.x: le frecce sono solo per la lista.
- Una scorciatoia si sceglie premendo i suoi pulsanti insieme; nella 3.x uno
  alla volta.
- Due scorciatoie con gli stessi pulsanti danno un avviso: vale solo la
  prima. La 3.x non lo diceva.
- Le altre (ripetizione della croce, primo pulsante di una scorciatoia,
  scorciatoie di un profilo rinominato) sono nei README dei due crate.

Senza un test con quel nome: una scorciatoia può valere per il profilo
selezionato ("(Profilo selezionato)"); dal tray il backup si fa in silenzio
con una notifica, le altre azioni aprono la finestra; la domanda di uscita
parte da "Annulla" e "Chiudi" fa quello che fa la X.

## Messaggi

- Chi legge solo le parole in grassetto (`<b>`) deve capire il problema o la
  domanda: mai una parola isolata, mai tutto il testo.
- Un errore arriva da Rust come codice, percorsi (`details`) e grandezze in
  byte (`sizes`). Le parole stanno in `common/errors.ts`; quelle del cloud
  in `cloudMessages.ts`, degli aggiornamenti in `updates.ts`. Il messaggio
  inglese del motore va solo nel registro.
- Un codice nuovo in Rust vuole il suo testo: `errors.test.ts` legge i
  sorgenti Rust e fallisce se manca.
- Niente finestre "creato con successo": basta la riga di stato.
- Pulsanti in fondo a una finestra: prima quello che conferma, poi alla sua
  destra "Annulla" / "Esci". Vale ovunque.

## Traduzioni

La pagina usa gli stessi `lang/*.json` della 3.x (una copia sola per
tutte e due). `tr("testo inglese", valori...)` funziona come nella 3.x.

`tools/i18n_check.py` legge anche la pagina (`ui/src`, tranne i test e
`i18n.ts`): un testo nuovo va scritto dentro `tr("...")` (anche più pezzi
uniti con `+`, o `cond ? "a" : "b"`) e tradotto in tutti i `lang/*.json`.

## Rifiniture da fare a lavori finiti

Quelle che non chiedevano una scelta sono fatte (pezzo 7a). Restano queste:
prima di farle decide Matteo.

- Controller: una tastiera sullo schermo per i campi di testo (sullo Steam
  Deck c'è già quella di Steam).
- Cloud: nella Home, l'icona dei profili non allineati al cloud.
- Le due illustrazioni dell'editor (`overrides_illustration.png`,
  `auto_backup_illustration.png`) sono ancora i PNG della 3.x. I disegni SVG
  nuovi sono pronti come proposta, sceglie Matteo. Anche "Edit Group" nel menu usa ancora una cartella
  disegnata da noi al posto di un'icona di `icons/`.
- Caselle di spunta: nella 3.4 sono quadrati bianchi con la spunta scura,
  qui prendono il colore d'accento (rosso / indaco) come nel resto della
  4.0. Da decidere.
- "Seleziona gioco ...": il titolo usa il nome interno dell'emulatore in
  minuscolo ("Seleziona gioco yuzu", "Seleziona gioco eden") come la 3.x.
- Ymir (Saturn): l'etichetta di un salvataggio è il nome del file della
  RAM (`bup-int.bin`, `bup-ext-32M.bin`); due RAM con lo stesso nome
  (portatile e installato) mostrano il percorso intero, lungo. I nomi
  vengono dalla tabellina della 3.x, gli altri dal nome del salvataggio
  (`Sonicjam`). Possibile miglioria: etichette "Console" / "Cartuccia"
  tradotte, il commento del salvataggio accanto al nome (come lo mostra
  Ymir).
- PSP e PS3 senza nome nel `PARAM.SFO` mostrano il codice (`ULUS10041`),
  Vita mostra `Game (PCSB00001)`, come la 3.x. La finestra di scelta non
  dice quante cartelle ha un gioco PSP/PS3 (vanno tutte nel profilo).
  Possibile miglioria: stesso formato per tutti e "3 cartelle" accanto al
  nome.
- Ryujinx senza nome mostra `Game (Title ID: 0100…)` o `Game Data (Save
  ID: 0000…)`, Citra/Azahar il codice intero (`0004000000099999`), come la
  3.x. Le etichette `Citra Folder`, `Azahar Folder`, `Lime3DS Folder`
  (salvataggio trovato nella cartella di un altro emulatore della
  famiglia) sono in inglese come quelle di Eden. Possibile miglioria:
  stesso formato `Game (…)` per tutti ed etichette tradotte.
- Dolphin: i salvataggi delle memory card (`.gci`) prendono il nome dal
  nome del file come nella 3.x (`super mario sunshine`, minuscolo, con
  gli spazi al posto di `_`); senza nome si vede il codice (`GMSE`, Wii
  `524d4750`), Cemu il codice (`101c9500`). Possibile miglioria: il nome
  del gioco scritto dentro il file `.gci` ("Super Mario Sunshine") e lo
  stesso formato `Game (…)` degli altri emulatori.
- Cartella delle ROM (mGBA, SameBoy, Snes9x, melonDS, ares, RetroArch):
  oggi è un messaggio con i pulsanti "Scegli cartella ROM..." / "Annulla"
  e poi il selettore di cartelle del sistema; nell'elenco dei giochi c'è
  "Cambia cartella ROM...". Possibile miglioria: il selettore che parte
  dalla cartella che l'emulatore ricorda (melonDS `LastROMFolder`, mGBA
  `lastDirectory`).
- PCSX2: un gioco presente su due card (o due card con lo stesso nome in
  due cartelle) mostra come "cartella" il nome della card (`Mcd001.ps2`,
  `Mcd001.ps2 (memcards)`), non tradotto.
- Notifiche: il titolo lungo va su due righe in tedesco e russo (nella 3.4
  usciva dalla scheda). L'ombra è più stretta della 3.4, perché la
  finestra finisce 14 px oltre la scheda.
- Elenco dei processi: possibile miglioria, l'icona accanto a ogni
  programma.
- Xenia: lo stesso gioco salvato da due profili Xbox mostra come
  "cartella" il codice del profilo (`B13EBABEBABEBABE`), non il gamertag
  (scritto nel file `Account` del profilo, cifrato). Il profilo Xbox
  stesso (gamertag, obiettivi) non si salva, come nella 3.x. Possibile
  miglioria: il gamertag come etichetta e il profilo come voce a parte.
