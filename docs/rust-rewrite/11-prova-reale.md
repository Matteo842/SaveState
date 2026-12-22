# 11 — Prova con i dati veri (dal 2026-12-22)

Cosa ha trovato Matteo usando la 4.0 sul suo PC, con la causa vista nel codice
e il pezzo di lavoro che la sistema. "Causa: da cercare" vuol dire che il
codice da solo non basta.

## Funziona

Copia e avviso al primo avvio, backup, ripristino, eliminazione di un backup,
profilo rifatto dopo l'eliminazione, limite di dimensione, Annulla nella
ricerca multipla. Gli emulatori rispondono quasi tutti all'istante.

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
| 11 | Azahar: Luigi's Mansion due volte | `group_games` unisce solo i salvataggi con un'etichetta. Due cartelle proprie dell'emulatore non ne hanno. Resta da vedere se qui sono due cartelle o due versioni regionali del gioco |
| 12 | shadPS4: CUSA00207 senza nome | Manca nell'elenco dei titoli. Il nome è di solito anche dentro il salvataggio (`sce_sys/param.sfo`), che per shadPS4 non viene letto |
| 13 | Xenia: scelta della cartella illeggibile | Le etichette sono il codice del profilo Xbox (`E0300000221D26D9`) e il nome della cartella |
| 14 | SameBoy non trova i salvataggi; con la cartella delle ROM trova solo "he" | Causa: da cercare. "he" è il nome del file; la lettura si ferma a due livelli di sottocartelle |

Regola per tutti gli emulatori: un elenco non mostra mai due righe con lo
stesso testo. Va provata con un test che passa su ognuno.

## Pezzo 8c — Velocità e blocco

| # | Problema | Causa |
|---|---|---|
| 15 | Ricerca multipla lenta come la 3.x o di più | `analyze_games` cerca un gioco alla volta e per ognuno rilegge da capo le stesse cartelle del PC |
| 16 | Prima cartella trascinata lenta, poi veloce | Causa: da misurare (prima lettura di Steam, dei collegamenti e delle cartelle) |
| 17 | Avvio: la finestra "si carica" a vista | Da studiare: ordine in cui compaiono finestra, elenco e icone |
| 18 | Bloccato su "Searching..." | Causa: da cercare nel registro. In ogni caso la scritta copre tutta la finestra e non ha un modo per annullare |
