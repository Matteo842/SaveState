# SaveState 4.0 — riscrittura in Rust

Documenti di lavoro per riscrivere SaveState in Rust. Scritti il 2026-12-12 dopo
un'analisi completa del codice Python 3.4 (commit `bff0cc0`), della storia git
(762 commit dal 2025-04-06) e delle issue GitHub.

Questi file servono a chi lavorerà alla riscrittura (Matteo e le sessioni di
Claude): spiegano cosa fa oggi l'app, come va riorganizzata, in che ordine
lavorare e come provare che la versione Rust fa le stesse cose (o meglio).

> **Dal 2026-12-25** il codice Rust è nella radice del repository e la 3.x in
> Python sta nel branch `3.x`. Nei documenti scritti prima, `rust/<cartella>`
> vuol dire `<cartella>`, e i file `.py` si trovano nel branch `3.x`. Si
> pubblica direttamente la 4.0.0, senza beta (scelta di Matteo).

## Indice

| File | Contenuto |
|---|---|
| [01-analisi-codice-attuale.md](01-analisi-codice-attuale.md) | Inventario delle funzioni, mappa dei moduli, flussi principali, bug e debito tecnico trovati (con file e riga) |
| [02-architettura-rust.md](02-architettura-rust.md) | Come riorganizzare l'app: workspace, crate, modello dati, regole di progetto, compatibilità dei formati, scelta della GUI |
| [03-piano-migrazione.md](03-piano-migrazione.md) | Strategia, fasi, primi passi concreti, passaggio da 3.x a 4.0, rischi |
| [04-librerie-emulatori-cloud.md](04-librerie-emulatori-cloud.md) | Crate da usare per ogni area, tabella emulatori e launcher, provider cloud |
| [05-build-firma-rilascio.md](05-build-firma-rilascio.md) | CI GitHub Actions, firma SignPath, WinGet, VirusTotal, AppImage/Flatpak, updater |
| [06-strategia-test.md](06-strategia-test.md) | Tutti i test da scrivere, il "Python come oracolo", fixture, CI |
| [07-tauri-e-velocita.md](07-tauri-e-velocita.md) | Tauri 2 spiegato per chi viene da egui, analisi di Anker Launcher, come fare un'app istantanea, obiettivi di avvio e peso, revisione UI/UX |
| [08-ui-ux.md](08-ui-ux.md) | Ogni schermata della 3.4 con screenshot (`ui-3.4/`) e misure lette dal codice, testi tagliati in DE/RU, cambiamenti decisi da Matteo, note per React |
| [09-mappa-nomi.md](09-mappa-nomi.md) | Dove è finito cosa: ogni file della 3.x (`config.py`, `core_logic.py`, `SaveState_gui.py`, …) e il suo posto nella 4.0 |
| [10-uscita-fase-4.md](10-uscita-fase-4.md) | Controllo di uscita della fase 4: ogni funzione della 3.x senza finestra e il comando della CLI 4.0, cosa resta per la fase 5, i rinvii raccolti dai pezzi 1-5 |
| [11-prova-reale.md](11-prova-reale.md) | Prova di Matteo con i dati veri: problemi trovati, causa, pezzo che li sistema |
| [12-temi.md](12-temi.md) | Il formato dei temi, i colori principali, che cosa si ricava, che cosa si salva, il pezzo dopo |

## Sintesi in 10 punti

1. **Perché Rust conviene davvero qui.** I problemi più gravi della 3.x non sono
   di Python come linguaggio ma di packaging e struttura: il binario Nuitka
   onefile estrae `main.dll` in `%TEMP%` a ogni avvio e Defender lo segnala
   come trojan (issue #44, #49); l'avvio su Linux si rompe per la memoria
   condivisa di Qt (issue #21); la logica di backup è copiata in 7 punti con
   regole diverse. Un eseguibile Rust nativo elimina il primo problema e la
   riscrittura è l'occasione per eliminare gli altri due.
2. **Prima il nucleo, la GUI per ultima.** Si scrive prima una libreria Rust
   senza interfaccia (`savestate-core`) più un programma a riga di comando
   (`savestate-cli`). La GUI arriva solo quando il nucleo fa già tutto.
3. **Python resta il riferimento.** La 3.x continua a funzionare e a essere
   rilasciata finché la 4.0 non la eguaglia. Ogni modulo Rust viene confrontato
   con l'uscita del Python sugli stessi dati ("test differenziali"). Il
   confronto misura, non detta: la 4.0 si riscrive meglio, non uguale. Le
   stranezze e i bug della 3.x non si copiano; restano solo le scelte volute
   di Matteo e i formati che devono restare compatibili. Unica eccezione:
   il rilevamento dei salvataggi (`save_path_finder.py`,
   `save_path_finder_linux.py`, scansione INI) si porta 1 a 1, identico in
   ogni dettaglio e senza cache.
4. **Un solo percorso per ogni operazione.** Backup da pulsante, Backup All,
   gruppo, scorciatoia sul desktop, controller e auto-backup passano tutti dalla
   stessa funzione. Oggi non è così: il backup selettivo PCSX2 esiste solo nel
   pulsante "Backup" singolo.
5. **Formati compatibili.** La 4.0 legge tutti i file della 3.x
   (`game_save_profiles.json`, `settings.json`, i backup `.zip` con
   `savestate/manifest.json`) e scrive zip che la 3.x e l'app Android sanno
   ancora leggere.
6. **Nessuno stato globale.** Tutti i percorsi (AppData, portable, cartella
   backup) arrivano da un unico oggetto di contesto. I test girano in una
   cartella temporanea senza mai toccare i salvataggi veri.
7. **Password nel portachiavi del sistema.** Mai più password in JSON o nel
   log (oggi FTP e WebDAV le salvano in chiaro, vedi analisi).
8. **GUI: Tauri 2 + React**, lo stesso stack di Anker Launcher. Il drag & drop
   (file `.lnk`/`.url`/`.desktop`, cartelle, URL `steam://`) è la funzione
   principale e nessun framework Rust lo gestisce tutto senza lavoro extra:
   il prototipo della fase 0 lo deve dimostrare. Slint resta il piano B.
9. **Stesso repository, stessa firma.** Il codice Rust vive in `rust/` dentro
   questo repo fino al passaggio, così SignPath, WinGet, le release e le issue
   restano collegati.
10. **Il nucleo Rust si può condividere con l'app Android** (Kotlin) tramite
    UniFFI: stesso formato di backup, stessi parser degli emulatori, stessi
    provider cloud. Non è un obiettivo della 4.0, ma l'architettura lo permette.

## Decisioni già prese in questi documenti

- Codice Rust in `rust/` nello stesso repository, lavoro su `main` senza branch.
- Workspace Cargo con crate separati per area (vedi architettura).
- `savestate-cli` esiste fin dal primo giorno ed è usato da test e scorciatoie.
- I file di traduzione `lang/*.json` restano identici: la 4.0 li riusa così come
  sono (chiave = testo inglese).
- Le mappe titoli `.pkl` vengono convertite una volta in un formato Rust
  incorporato nel binario; niente più `pickle`.

Decise da Matteo il 2026-12-12:

- **GUI**: Tauri 2 + React (TypeScript, primitive Radix UI). Il prototipo della
  fase 0 deve comunque passare i casi di drop.
- **Bug della 3.x**: quelli elencati nell'analisi non si correggono nella 3.x;
  la 4.0 li evita per costruzione, ognuno con il suo test.
- **Memory card PS2**: il modulo ps2mc si scrive da zero in Rust; mymc+ serve
  solo come riferimento e come oracolo nei test.
- **Commenti** e nomi nel codice in inglese, più un `README.md` in italiano per
  ogni crate.
- **Distribuzione Windows**: zip portatile come oggi, updater nostro con firma.
  Niente installer Velopack.
- **Linux**: AppImage al lancio, Flatpak dopo la 4.0.
- **Revisione UI/UX**: fatta in parallelo alla fase 1 (`08-ui-ux.md`). La
  Home resta identica; tutte le schermate restano come nella 3.4 salvo i
  cambiamenti in `08-ui-ux.md` §20 (per esempio dialoghi dentro la finestra
  principale, posizione e dimensione della finestra ricordate).
- **Notifiche personalizzate**: restano.
- **Non portati**: effetto drag globale (pynput), `tools/` e file `.spec`,
  macOS.
- **Google Drive**: alla prima apertura della 4.0 serve un nuovo accesso.
- **Prove manuali**: Windows 10 sul PC di Matteo; Linux in una VM.
- **Versione**: 4.0 per la prima release Rust.

## Decisioni aperte

- Conferma finale della GUI dopo il prototipo della fase 0.
- Manifest Ludusavi come fonte extra di rilevamento (fase 3): licenza da
  verificare.
