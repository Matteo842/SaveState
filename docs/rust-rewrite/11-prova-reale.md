# 11 — Prova con i dati veri (dal 2026-12-22)

Cosa ha trovato Matteo usando la 4.0 sul suo PC, con la causa vista nel codice
e il pezzo di lavoro che la sistema. "Causa: da cercare" vuol dire che il
codice da solo non basta.

## Funziona

Copia e avviso al primo avvio, backup, ripristino, eliminazione di un backup,
profilo rifatto dopo l'eliminazione, limite di dimensione, Annulla nella
ricerca multipla. Gli emulatori rispondono quasi tutti all'istante.

## Pezzo 8-log — Il registro (si fa per primo)

Il registro di `ss-log` funziona, ma chi cerca non ci scrive: in `ss-emulators`,
`ss-detect` e `ss-sources` non c'è nemmeno una riga. In 33 minuti di prova sono
rimaste 19 righe, e nessuna dice che cosa è stato trascinato, dove si è cercato,
che cosa si è trovato e in quanto tempo. Per capire SameBoy, Azahar e il blocco
è servito guardare il disco a mano. Regola: ogni azione dell'utente e ogni
ricerca lascia nel registro che cosa è partito, che cosa ha deciso il programma
e perché, come è finita e quanto è durata.

## Pezzo 8a — Finestre e messaggi

| # | Problema | Causa |
|---|---|---|
| 1 | "Manage Profiles" mostra 4 giochi per volta | La 3.x apriva una finestra vera, alta almeno 800 px. Nella 4.0 è un riquadro dentro la finestra principale e non può superarla. Diventa una pagina al posto della Home, come Cloud e Impostazioni, con righe più basse |
| 2 | Finestre degli emulatori enormi con una riga sola (ares, RetroArch) | Altezza fissa di 440 px (`EmulatorSelectionDialog.tsx`) e minimi in `Dialog.css` (`.emulator-dialog`, `.emu-list`). L'altezza deve seguire il contenuto |
| 3 | Selezione multipla sbagliata negli emulatori | La regola della 3.x (`ProfileSelectionDelegate`): una riga scelta = barra sotto; più righe = barra verticale a sinistra. `Dialog.css` disegna sempre la barra sotto; la Home è giusta (`.profile-row.selected.multi`) |
| 4 | "the saves take 1392393703 bytes, over the limit of 104857600 bytes" | La pagina mostra il testo tecnico del motore, in inglese e in byte, invece di un testo suo (`outcomeLine`, `showError` in `MainWindow.tsx`). Vale per tutti gli errori del motore, non solo per questo |
| 5 | "Minimize to tray": in grassetto solo "off" | Regola applicata male: vedi sotto |
| 6 | Avviso "profili creati" inutile | Si toglie: basta la riga di stato e il profilo nuovo selezionato |
| 7 | Non si vede quanto pesa un backup | Il dato c'è già (`BackupRow.size`): serve una colonna in "Manage Backups" |
| 8 | Durante una ricerca non c'è la barra in basso | La 3.x mostrava `BusyIndicator` per ogni lavoro; la 4.0 solo per backup e ripristino |
| 9 | Titoli con il nome interno ("Select cemu Game") | Si usa la chiave invece del nome dell'emulatore |

**Regola del grassetto.** Chi legge solo le parole in grassetto deve capire
qual è il problema (o che cosa gli si chiede), senza leggere il resto. Una
parola isolata come "off" non basta; una frase intera è troppo. Misure sempre
in MB o GB, mai in byte.

## Pezzo 8b — Emulatori

| # | Problema | Causa |
|---|---|---|
| 10 | shadPS4: God of War III e CUSA00207 due volte | Lo stesso utente ha i salvataggi nella cartella vecchia (`savedata/1`) e in quella nuova (`home/1000`). `users::tell_apart` li riconosce come la stessa persona e quindi non mette etichette; `group_games` non li unisce, perché con shadPS4 e RPCS3 non raggruppa mai |
| 11 | Azahar: Luigi's Mansion due volte | Visto sul PC: lo stesso gioco (`001d1a00`) è nella cartella di Azahar e in quella di Citra. Il primo non ha etichetta e il secondo sì; `group_games` unisce solo quelli con etichetta, e poi toglie l'etichetta dal nome: restano due righe uguali |
| 12 | shadPS4: CUSA00207 senza nome | Manca nell'elenco dei titoli. Il nome è di solito anche dentro il salvataggio (`sce_sys/param.sfo`), che per shadPS4 non viene letto |
| 13 | Xenia: scelta della cartella illeggibile | Le etichette sono il codice del profilo Xbox (`E0300000221D26D9`) e il nome della cartella |
| 14 | SameBoy trova solo "he" | Visto sul PC: in `E:\ROM` ci sono 4 file `.sav` e nessuno è di Game Boy. `he.sav` sta in `Dolphin-rom`: un salvataggio senza la sua ROM accanto viene accettato sempre. Va scartato quando la cartella è di un'altra console; la risposta giusta era "nessun salvataggio di SameBoy qui" |

Regola per tutti gli emulatori: un elenco non mostra mai due righe con lo
stesso testo. Va provata con un test che passa su ognuno.

## Pezzo 8c — Velocità e blocco

| # | Problema | Causa |
|---|---|---|
| 15 | Ricerca multipla lenta come la 3.x o di più | `analyze_games` cerca un gioco alla volta e per ognuno rilegge da capo le stesse cartelle del PC |
| 16 | Prima cartella trascinata lenta, poi veloce | Causa: da misurare (prima lettura di Steam, dei collegamenti e delle cartelle) |
| 17 | Avvio: la finestra "si carica" a vista | Da studiare: ordine in cui compaiono finestra, elenco e icone |
| 18 | "Searching..." per un tempo lunghissimo | Matteo ha trascinato un collegamento fatto da SaveState ("Backup - ACShadows"). Il suo punto di partenza è la cartella del progetto, e la ricerca l'ha letta come se fosse un gioco. I collegamenti di SaveState (`--backup`, della 3.x e della 4.0) vanno riconosciuti e rifiutati con un messaggio |
| 19 | Durante quella ricerca si può cliccare la finestra sotto | La scritta della ricerca partita da un trascinamento (`DragDropHandler.tsx`) non ha la classe `blocking`, che ferma i clic; quella di Steam sì. Va fatto nel pezzo 8a, insieme al tasto Annulla |
