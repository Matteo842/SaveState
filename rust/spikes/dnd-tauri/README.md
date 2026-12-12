# Prototipo fase 0: drag & drop con Tauri 2 + React

**Codice da buttare.** Serve solo a rispondere a una domanda: *cosa arriva
all'app quando si trascina qualcosa sulla finestra?* Prova anche tray,
istanza singola e una notifica personalizzata. Non fa parte del workspace
`rust/` e la CI non lo compila.

## Cosa si vede

All'avvio si aprono due finestre affiancate, nascoste finché la pagina non è
pronta (niente lampo bianco):

| Finestra | Gestore del drop | Cosa può ricevere |
|---|---|---|
| **A · drop nativo Tauri** | gestore nativo di Tauri (`dragDropEnabled` acceso) | solo percorsi di file e cartelle |
| **B · drop HTML5 + WebView2** | gestore nativo spento (`dragDropEnabled: false`) | testo e URL (`text/uri-list`, es. `steam://`) dalla pagina; percorsi veri dei file chiesti a WebView2 con `postMessageWithAdditionalObjects` |

Ogni drop compare nella finestra come scheda colorata:

- **tauri-native** (blu): percorsi dal gestore nativo;
- **html5** (verde): tipi, testi, nomi dei file visti dalla pagina;
- **webview2** (arancione): percorsi veri letti da Rust tramite WebView2.

Ogni risultato viene anche aggiunto a `drop-results.jsonl` in questa cartella
(un oggetto JSON per riga, ignorato da git).

Altro:

- **Tray**: clic sinistro mostra le finestre; clic destro apre il menu
  (Mostra finestre, Notifica di prova, Esci). Chiudere una finestra la nasconde
  nel tray, come la 3.x. Per uscire davvero: *Esci* dal tray.
- **Istanza singola**: avviare il programma una seconda volta riporta in primo
  piano le finestre e mostra una notifica con gli argomenti ricevuti.
- **Notifica personalizzata**: finestra senza bordi, trasparente, sempre in
  primo piano, nell'angolo in basso a destra; creata senza focus (da
  verificare con un gioco a schermo intero); sparisce dopo
  4,5 secondi o con un clic. Più notifiche si impilano.
- **Tempo di avvio**: in alto a destra, millisecondi dalla creazione del
  processo alla finestra pronta.

Niente viene scritto in AppData: i dati di WebView2 stanno accanto all'eseguibile
(`src-tauri/target/.../spike-webview-data`).

## Requisiti

Rust (già installato), Node.js 22, pnpm, WebView2 (già presente in Windows 10/11).

## Comandi

Da eseguire in questa cartella (`rust/spikes/dnd-tauri`):

| Comando | Cosa fa |
|---|---|
| `pnpm install` | scarica le dipendenze del frontend (una volta) |
| `pnpm tauri dev` | avvia il prototipo in sviluppo (si aggiorna salvando i file `.tsx`/`.css`) |
| `pnpm tauri build --no-bundle` | crea l'eseguibile ottimizzato `src-tauri/target/release/dnd-tauri.exe` |
| `.\measure-startup.ps1 -Exe .\src-tauri\target\release\dnd-tauri.exe -Arguments "--exit-when-ready" -WindowTitle "A *"` | misura l'avvio 5 volte (con `--exit-when-ready` il prototipo si chiude da solo e scrive i suoi tempi interni in `src-tauri\target\release\startup-ms.txt`) |
| `.\measure-startup.ps1 -Exe "<percorso>\SaveState.exe" -WindowTitle "SaveState - *" -Runs 3 -Manual` | stessa misura sulla 3.x (la chiudi tu ogni volta) |

## Casi da provare (Windows 10)

Per ogni caso: sceglierlo nel menu *Caso in prova* (vale per tutte e due le
finestre), trascinare l'oggetto sulla finestra **A**, poi lo stesso oggetto
sulla finestra **B**.

1. `.lnk` di un gioco
2. `.lnk` a una cartella
3. `.url` di Steam
4. `.url` di Epic
5. gioco trascinato direttamente dalla libreria Steam
6. cartella con dentro eseguibili
7. 20 file insieme

La tabella dei risultati è in `docs/rust-rewrite/03-piano-migrazione.md` §7.1.

Nota: `pnpm` tiene la sua cache dei pacchetti in `D:\.pnpm-store` (stesso disco
del progetto). Si può cancellare quando il prototipo non serve più.
