# 07 — Tauri 2 spiegato (per chi viene da egui) e come fare un'app istantanea

## 1. egui e Tauri: due modi diversi di fare un'interfaccia

**egui** (quello che Matteo conosce) è "immediate mode": a ogni frame il codice
Rust ridisegna tutta l'interfaccia con la GPU. Un solo linguaggio, lo stato
dell'interfaccia sta in una struct Rust. È ottimo per strumenti e pannelli; i
limiti sono l'aspetto "da tool", testo e accessibilità meno curati, animazioni
e layout complessi da fare a mano, e il drop dal sistema che passa da `winit`
(solo percorsi di file, niente testo `steam://`).

**Tauri 2** divide l'app in due metà:

- **Backend Rust** (il processo principale): file, backup, rilevamento, cloud,
  tray, notifiche. Qui vivono i crate `ss-*` descritti in
  `02-architettura-rust.md`.
- **Frontend web**: HTML, CSS e TypeScript con React, disegnati dalla webview
  già presente nel sistema: WebView2 su Windows (il motore di Edge), WebKitGTK
  su Linux. Non c'è un browser impacchettato come in Electron, per questo
  l'eseguibile è piccolo.

Le due metà parlano in due modi:

- **Comandi**: il frontend chiama una funzione Rust e riceve la risposta in
  JSON.

  ```rust
  // Rust (src-tauri)
  #[tauri::command]
  fn list_profiles(service: tauri::State<AppService>) -> Result<Vec<ProfileView>, ApiError> {
      service.profiles()
  }
  ```

  ```ts
  // TypeScript (ui)
  const profiles = await invoke<ProfileView[]>("list_profiles");
  ```

- **Eventi**: Rust avvisa il frontend (avanzamento del backup, backup finito,
  nuovo drop, stato del cloud) e il frontend aggiorna la schermata.

Altre cose da sapere:

- **Capabilities**: un file elenca quali comandi e plugin il frontend può usare.
  Il frontend non può leggere file o lanciare programmi da solo.
- **Plugin ufficiali** per istanza singola, notifiche, avvio con il sistema,
  finestre di dialogo, apertura di cartelle e link, posizione delle finestre.
- **Sviluppo veloce**: con `pnpm tauri dev` la finestra si aggiorna appena si
  salva un file CSS o TSX, senza ricompilare Rust. L'interfaccia si può aprire
  anche nel browser con un backend finto: Matteo può vedere e provare una
  schermata prima che il motore esista.

| In egui | In Tauri + React |
|---|---|
| `fn update(&mut self, ctx)` ridisegna tutto | componenti React che si ridisegnano solo quando cambiano i loro dati |
| stato nella struct dell'app | dati veri nel backend Rust; nel frontend solo lo stato della schermata (filtro, selezione, finestra aperta) |
| `ctx.request_repaint()` | evento Rust → frontend |
| `egui::Window` | componente modale o seconda finestra Tauri |
| `rfd` per scegliere file | `tauri-plugin-dialog` |
| `Visuals` per i colori | variabili CSS (temi chiaro/scuro) |

## 2. Cosa usa Anker Launcher

Analisi in sola lettura del 2026-12-12 sulla versione 0.1.39 installata in
`%LocalAppData%\AnkerLauncher`, dai file `THIRD-PARTY-NOTICES.txt` e
`sq.version`. Nessun file è stato eseguito o modificato.

- **Tauri 2.11.5** (wry 0.55, tao 0.35, WebView2), `tokio`, `reqwest`,
  `tracing`, `serde_json`.
- **Frontend**: React 19.2 + TypeScript, primitive Radix UI (menu, select,
  dropdown), icone `lucide-react`, traduzioni `i18next` + `react-i18next`, font
  variabili Geist e Archivo, `hls.js` per i video.
- **Plugin**: single-instance, notification, autostart, dialog, fs, opener;
  `window-vibrancy` per l'effetto trasparente di Windows 11.
- **Aggiornamenti**: Velopack 1.2 (installer in AppData, cartella `current`,
  `Update.exe`) con verifica `minisign-verify`.
- **Programmi esterni**: `aria2c` per i download e **`ludusavi.exe` v0.31 per
  i backup dei salvataggi**. Anker non ha un motore suo per i salvataggi: usa
  Ludusavi.
- **Pesi**: `anker-launcher.exe` 43 MB (frontend incluso); cartella completa
  83 MB, di cui Ludusavi 35 MB e aria2 5,6 MB.
- Nessun database e nessuna libreria per liste virtuali: il catalogo (2309
  giochi) è tenuto in memoria e filtrato lì.

Conclusione: l'app che Matteo trova istantanea usa esattamente lo stack
scelto per la 4.0 (Tauri 2 + React). La velocità viene da come è costruita,
non da una libreria segreta.

## 3. Perché un'app così si apre subito (e cosa copiamo)

1. **Niente da estrarre all'avvio.** Eseguibile nativo più la webview del
   sistema, spesso già in memoria perché la usa anche Edge. La 3.x con Nuitka
   onefile estrae l'interprete Python e `main.dll` in `%TEMP%` a ogni avvio.
2. **Frontend precompilato dentro l'eseguibile** (build Vite): un file JS
   piccolo servito dalla memoria, nessuna rete.
3. **Prima schermata dalla cache.** La lista profili si mostra subito dai dati
   salvati alla chiusura precedente; icone, stato del cloud e controlli
   arrivano dopo, in background.
4. **Mai lavoro pesante sul thread dell'interfaccia.** Backup, rilevamento e
   cloud girano in task `tokio`; il frontend riceve eventi.
5. **Ricerca in memoria.** Il filtro gira a ogni tasto sui dati già caricati,
   senza chiamare il disco o Rust. Con 1000 profili ci vuole meno di un
   millisecondo.
6. **Immagini pigre e in cache.** Icone e copertine estratte una volta,
   ridimensionate, salvate su disco e caricate solo quando sono visibili,
   tramite il protocollo `asset:` di Tauri (non in base64 dentro il JSON).
7. **Finestra mostrata solo quando è pronta** (`visible: false`, poi `show()`
   dopo il primo disegno): niente lampo bianco.
8. **Poche dipendenze nel frontend**: primitive Radix e componenti nostri,
   nessun grande kit grafico.
9. **Riscaldamento subito dopo la finestra** (idea di Matteo, 2026-12-14,
   come la 3.x che caricava i moduli pesanti dopo la UI). Appena la finestra
   è visibile, in background: si caricano tutti i pannelli del frontend (Cloud,
   Steam, impostazioni) e si preparano le parti lente di Rust (mappe dei titoli
   degli emulatori, client cloud, lettura dei backup). Così il primo clic su un
   pannello non ha il piccolo ritardo che c'era nella 3.x. In Rust non c'è il
   costo di "import" del Python: il codice è già tutto nell'eseguibile; il
   riscaldamento serve per i dati da leggere e preparare e per il JS dei
   pannelli. Da fare nella fase 5, con le misure prima e dopo.

## 4. Obiettivi misurabili per la 4.0

| Misura | 3.4 oggi | Obiettivo 4.0 |
|---|---|---|
| Download Windows | 95,5 MB (`SaveState_v3.4_Win.zip`) | meno di 20 MB |
| Download Linux | 111,5 MB (`SaveState_v3.4.AppImage`) | meno di 90 MB (WebKitGTK incluso nell'AppImage) |
| Avvio fino alla finestra pronta, a caldo | 4,3 s (mediana, misurata in fase 0; prototipo Tauri 0,59 s, vedi `03-piano-migrazione.md` §7.1) | meno di 300 ms |
| Avvio a freddo dopo il riavvio del PC | da misurare in fase 0 | meno di 1 s |
| Ricerca nella lista profili | da misurare | meno di 16 ms per tasto con 1000 profili |
| `--backup` da scorciatoia | tempo dello zip + avvio Python | tempo dello zip + meno di 100 ms |

Nota onesta sulla memoria: WebView2 usa più processi e qualche decina di MB di
RAM in più rispetto a un'app tutta nativa. È lo stesso costo che ha Anker. Il
guadagno vero è su avvio, peso e falsi positivi degli antivirus.

Le misure si salvano nel registro di `03-piano-migrazione.md` a ogni fase, così
un peggioramento si vede subito.

## 5. Revisione UI/UX

Deciso: si fa **in parallelo alla fase 1**, in una sessione separata, con
prototipi cliccabili nel browser (React con dati finti). Le decisioni vanno in
un documento `08-ui-ux.md` prima della fase 5. Cosa rivedere:

- layout generale: lista attuale o barra laterale come Anker; lista o griglia
  con copertine; ricerca con `Ctrl+K`;
- flusso di drop: overlay, scelta del percorso, più profili insieme;
- editor del profilo, impostazioni, pannello cloud (oggi molto grande);
- barra del titolo personalizzata o di sistema;
- navigazione con il controller (Steam Deck in modalità gioco);
- notifiche personalizzate (restano, vedi `02-architettura-rust.md` §7.4);
- primo avvio e passaggio dalla 3.x.

Regola: quello che funziona nella 3.x si tiene, si cambia solo dove la
revisione trova un motivo.
