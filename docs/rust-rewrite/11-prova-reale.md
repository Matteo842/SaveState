# 11 — Prova con i dati veri (dal 2026-12-22)

Cosa ha trovato Matteo usando la 4.0 sul suo PC, con la causa vista nel codice
e il pezzo di lavoro che la sistema. "Causa: da cercare" vuol dire che il
codice da solo non basta.

## Funziona

Copia e avviso al primo avvio, backup, ripristino, eliminazione di un backup,
profilo rifatto dopo l'eliminazione, limite di dimensione, Annulla nella
ricerca multipla. Gli emulatori rispondono quasi tutti all'istante.

## Pezzo 8-log — Il registro: fatto (2026-12-22)

Il registro di `ss-log` funziona, ma chi cerca non ci scrive: in `ss-emulators`,
`ss-detect` e `ss-sources` non c'è nemmeno una riga. In 33 minuti di prova sono
rimaste 19 righe, e nessuna dice che cosa è stato trascinato, dove si è cercato,
che cosa si è trovato e in quanto tempo. Per capire SameBoy, Azahar e il blocco
è servito guardare il disco a mano. Regola: ogni azione dell'utente e ogni
ricerca lascia nel registro che cosa è partito, che cosa ha deciso il programma
e perché, come è finita e quanto è durata.

**Fatto.** Il registro racconta la sessione da solo. La prova di Matteo è
stata rifatta in una sandbox (cartella di giochi, un gioco, collegamento di
SaveState, shadPS4 e Azahar con i doppioni, SameBoy con la cartella delle ROM,
backup oltre il limite, ripristino, eliminazione, impostazioni, ricerca
annullata) e ogni passo si capisce dal file. Che cosa ci finisce e le regole
per aggiungere una riga sono nel README di `ss-log`. Cose già viste, utili
agli altri pezzi:

- **10, 11, 12, 14 (8b):** le righe doppie, `CUSA00207` senza titolo e "he"
  in `Dolphin-rom` si leggono nel registro con la cartella di ognuno.
- **15 (8c):** ogni gioco rilegge circa 1.000 cartelle e ci mette da 2,6 a
  3,7 secondi, sempre gli stessi posti: 9 giochi = 9.250 cartelle, 30 secondi.
- **17 (8c):** i tempi dell'avvio sono nel registro, fase per fase. In una
  sandbox, versione di sviluppo: finestra creata a 0,5 s, pagina in funzione
  a 1,1 s, elenco disegnato a 1,2 s. Al primo avvio in assoluto WebView2 ha
  aggiunto 2,5 secondi prima della pagina.
- **18 (8a):** il collegamento "Backup - ..." viene preso per un gioco e la
  ricerca legge tutta la cartella del programma (29.000 cartelle in 11
  secondi nella prova). Dopo 10 secondi il registro dice dove si trova.

Costo misurato (versione finale della CLI, prima e dopo): cartella con 10
collegamenti 29,7-30,1 s prima e 29,7-29,9 s dopo; un gioco 2,9-3,2 s e 3,1-3,7 s;
un emulatore circa 0,3 s in entrambi i casi. Gli stessi risultati. Un file
arriva a 2 MB e ne restano 10: una ricerca di un gioco lascia una decina di righe.

## Pezzo 8a — Finestre e messaggi: fatto (2026-12-22)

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
| 18 | "Searching..." per un tempo lunghissimo | Matteo ha trascinato un collegamento fatto da SaveState ("Backup - ACShadows"). Il suo punto di partenza è la cartella del progetto, e la ricerca l'ha letta come se fosse un gioco. I collegamenti di SaveState (`--backup`, della 3.x e della 4.0) vanno riconosciuti e rifiutati con un messaggio |
| 19 | Durante quella ricerca si può cliccare la finestra sotto | La scritta della ricerca partita da un trascinamento (`DragDropHandler.tsx`) non ha la classe `blocking`, che ferma i clic; quella di Steam sì. Serve anche il tasto Annulla |

**Regola del grassetto.** Chi legge solo le parole in grassetto deve capire
qual è il problema (o che cosa gli si chiede), senza leggere il resto. Una
parola isolata come "off" non basta; una frase intera è troppo. Misure sempre
in MB o GB, mai in byte.

**Fatto.** Guardato nell'anteprima (9 lingue, due temi, finestra più
piccola). Nella finestra vera, su una sandbox finta, provati: collegamenti di
SaveState, ricerca fermata con Esc, più giochi insieme, ares, limite di
dimensione, "Gestisci backup". Il trascinamento era simulato, non fatto con
il mouse.

- **1:** "Gestisci profili" è una pagina al posto della Home, con una riga
  bassa per gioco: a 720 × 600 se ne vedono circa 12 invece di 4. "Annulla" o Esc
  tornano indietro.
- **2:** le finestre degli emulatori sono alte quanto il loro contenuto e
  scorrono solo se l'elenco non ci sta. Lo stesso difetto è stato tolto
  dalle altre finestre che lo avevano.
- **3:** una riga scelta = barra sotto, più righe = barra a sinistra, in
  tutti gli elenchi.
- **4:** ogni codice di errore ha un testo suo (`common/errors.ts`), nelle 8
  lingue; le misure arrivano da Rust come numeri. Un test legge i codici dai
  sorgenti Rust e fallisce se uno non ha un testo. Il messaggio tecnico va
  solo nel registro. La riga di stato, che è una sola, mostra solo le parole
  in grassetto.
  Corretto dal coordinatore: se un ripristino di xemu fallisce e il disco non
  torna come prima, il messaggio dice di nuovo di non aprire xemu (`xemuNotUndone`).
- **5:** riscritti messaggi e domande con la regola qui sopra.
- **6:** tolti gli avvisi "profili creati", "collegamento creato" e simili:
  restano la riga di stato e il profilo nuovo selezionato.
- **7:** colonna "Dimensione" in "Gestisci backup".
- **8:** la barra in basso si muove anche durante le ricerche.
- **9:** titoli con il nome dell'emulatore.
- **18:** un collegamento di SaveState si riconosce da `--backup` negli
  argomenti, non dal programma: vale per la 3.x (anche avviata con
  `pythonw main.py`) e per la 4.0. Da solo è rifiutato con un messaggio; in
  una cartella o tra altri file viene saltato e scritto nel registro.
- **19:** la ricerca copre tutta la finestra e si ferma con Annulla o Esc.
  La ricerca dei salvataggi si ferma davvero. Il riconoscimento del file
  trascinato e la lettura della cartella delle ROM non si possono
  interrompere: Annulla risponde subito e il loro risultato viene ignorato.

I backup automatici non mandano ancora le misure: la loro notifica dice
che i salvataggi superano il limite, senza i numeri.

**Da decidere (Matteo).** Su Windows il programma di un gioco (`.exe`)
trascinato da solo è rifiutato, come nella 3.x; insieme ad altri viene
accettato. Il messaggio ora dice di trascinare il collegamento. Si può
accettare anche da solo: non è stato cambiato.

## Pezzo 8b — Emulatori: fatto (2026-12-22)

| # | Problema | Causa |
|---|---|---|
| 10 | shadPS4: God of War III e CUSA00207 due volte | Lo stesso utente ha i salvataggi nella cartella vecchia (`savedata/1`) e in quella nuova (`home/1000`). `users::tell_apart` li riconosce come la stessa persona e quindi non mette etichette; `group_games` non li unisce, perché con shadPS4 e RPCS3 non raggruppa mai |
| 11 | Azahar: Luigi's Mansion due volte | Visto sul PC: lo stesso gioco (`001d1a00`) è nella cartella di Azahar e in quella di Citra. Il primo non ha etichetta e il secondo sì; `group_games` unisce solo quelli con etichetta, e poi toglie l'etichetta dal nome: restano due righe uguali |
| 12 | shadPS4: CUSA00207 senza nome | Manca nell'elenco dei titoli. Il nome è di solito anche dentro il salvataggio (`sce_sys/param.sfo`), che per shadPS4 non viene letto |
| 13 | Xenia: scelta della cartella illeggibile | Le etichette sono il codice del profilo Xbox (`E0300000221D26D9`) e il nome della cartella |
| 14 | SameBoy trova solo "he" | Visto sul PC: in `E:\ROM` ci sono 4 file `.sav` e nessuno è di Game Boy. `he.sav` sta in `Dolphin-rom`: un salvataggio senza la sua ROM accanto viene accettato sempre. Va scartato quando la cartella è di un'altra console; la risposta giusta era "nessun salvataggio di SameBoy qui" |

Regola per tutti gli emulatori: un elenco non mostra mai due righe con lo
stesso testo.

**Fatto.** Le righe dell'elenco le fa un posto solo (`list.rs` in
`ss-emulators`), e un test prova la regola su tutti i 32 emulatori. Confronto
prima e dopo, in sola lettura, su 73 programmi e collegamenti del PC di Matteo.

- **10:** stesso utente e stesso gioco = una riga, con la cartella salvata per
  ultima. Due utenti restano due
  righe e due profili, anche in RPCS3. L'elenco passa da 5 righe a 3.
- **11:** Azahar e Citra mostrano il gioco una volta, ognuno con la sua
  cartella.
- **12:** se l'elenco dei titoli non ha il nome, si legge dal salvataggio
  (`sce_sys/param.sfo`): `CUSA00207` ora è "Bloodborne". Un titolo generico
  ("GAME DATA") non viene usato e resta il codice.
- **13:** Xenia mostra solo la lista dei giochi: niente profili né cartelle.
  La seconda cartella era di un vecchio Xenia in Documenti.
- **14:** un salvataggio senza ROM viene scartato se la cartella è di
  un'altra console. SameBoy ora chiede di nuovo la cartella delle ROM. "he"
  è sparito anche da mGBA, melonDS e ares, che facevano lo stesso errore.
  Tolti anche un salvataggio di Game Boy Advance da melonDS e uno di DS da
  ares: il primo resta nell'elenco di mGBA. Snes9x e RetroArch: niente cambia.

Gli altri elenchi hanno gli stessi giochi di prima. I profili già fatti si
riconoscono dalla cartella: niente doppioni e stessi backup. Se un gioco ha
già il profilo di una cartella e si sceglie l'altra, prima non succedeva
niente; ora nasce un secondo profilo con il nome della cartella.

**Corretto il 2026-12-23 (Matteo: la lista dei giochi deve essere la prima e
unica domanda, come nella 3.4).** Rifatto il confronto con la 3.4 sui 31
collegamenti veri degli emulatori:

- La prima versione di 8b chiedeva la cartella anche per Xenia, Azahar,
  Citra e shadPS4: la domanda è stata tolta. La cartella la sceglie il
  programma (quella dell'emulatore trascinato, la più recente) e il registro
  dice quali altre ci sono. Resta solo per yuzu, Citron, Eden, Eglantine e
  Lichii, dove c'era già nella 3.4.
- **PPSSPP** prendeva un salvataggio vecchio in `memstick`: `installed.txt`
  conteneva l'avviso di PPSSPP invece di una cartella, e PPSSPP in quel caso
  usa Documenti.
- **Flycast** e il core di RetroArch mostravano `vmu_save`: ora il nome dei
  giochi nella VMU.

**Deciso (Matteo, 2026-12-23): resta la domanda.** SameBoy: sul PC non c'è nessun salvataggio di Game
Boy, quindi la 4.0 chiede la cartella delle ROM. La 3.4 elencava le ROM
stesse, e il backup copiava il gioco: era stato tolto il 2026-12-19.

## Pezzo 8c — Velocità e avvio: fatto (2026-12-23)

| # | Problema | Causa trovata misurando |
|---|---|---|
| 15 | Ricerca multipla lenta come la 3.x o di più | Per ogni gioco il programma chiedeva al disco, un nome alla volta, se esiste una cartella con quel nome: migliaia di domande, sempre negli stessi posti. Leggere le circa 1.000 cartelle costava molto meno |
| 16 | Prima cartella trascinata lenta, poi veloce | Quasi tutto è il disco: le cartelle dei giochi su un disco meccanico, lette per la prima volta, non sono ancora nella memoria di Windows |
| 17 | Avvio: la finestra "si carica" a vista | La finestra compariva con la sola barra del titolo; poi arrivava la Home vuota, poi l'elenco, poi le icone |

**Tempi** sul PC di Matteo, versione ottimizzata, in sola lettura, almeno tre
misure ciascuno (tra parentesi la prima risposta):

| Prova | Prima | Dopo |
|---|---|---|
| Un gioco | circa 3 s | 0,8-0,9 s |
| 10 giochi | 30,6-32,6 s (2,7-3,0 s) | 0,8-0,9 s (0,7 s) |
| 57 giochi, cartella intera | 189-210 s (2,9-3,1 s) | 2,7-2,9 s (0,7-0,8 s) |
| 12 giochi di Steam | 42,8-45,1 s (2,6-2,9 s) | 0,9-1,0 s (0,7 s) |
| Un gioco trascinato due volte di fila | 3 s e 3 s | 0,8 s e 0,8 s |

| Avvio | Prima | Dopo |
|---|---|---|
| Normale, 10 profili: si vede / è completa | 0,65-0,80 s / 0,68-0,89 s | 0,68-0,71 s / subito |
| Normale, 100 profili | 0,63-0,71 s / 0,67-0,74 s | 0,69-0,71 s / subito |
| Il primo in assoluto, 10 profili | 2,0-2,5 s / 2,7-3,2 s | 2,1-3,2 s / subito, ultime icone fino a 1,2 s dopo |
| Il primo in assoluto, 100 profili | 1,9-3,5 s / 2,3-4,1 s | 2,6-2,8 s / subito, ultime icone dopo |

"Il primo in assoluto" = senza i file di WebView2 e senza le icone già
estratte. Dopo un riavvio del PC non è stato provato. Prima, negli
avvii normali, la finestra compariva quasi sempre vuota per un attimo, e in
uno su 16 è rimasta incompleta per mezzo secondo.

- **15:** i giochi di una ricerca si dividono gli elenchi delle cartelle già
  lette, e se ne cercano quattro insieme. Con otto non si guadagna quasi
  niente. Su ogni disco un solo gioco per volta legge la propria cartella:
  i dischi meccanici peggiorano con più letture insieme. Gli elenchi si
  buttano a fine ricerca: quella dopo vede il disco com'è. Nella pagina
  più righe possono dire "Analisi..." insieme; nel registro le righe di ogni
  gioco cominciano con il suo numero (`[3 of 57]`).
- **Stessi risultati:** prima e dopo, sulla cartella dei giochi e su Steam,
  69 giochi e 162 cartelle: nessuna differenza di percorso, ordine o
  punteggio. I confronti con la 3.x girano anche con gli elenchi in comune.
- **16:** dentro il programma la prima e la seconda volta durano uguale. La
  prima ricerca della cartella intera, con i dischi "freddi", è durata 25
  secondi e le successive 7-8 (stessa versione, ancora un gioco per volta): 16
  secondi erano le cartelle di cinque giochi sui dischi meccanici. Una
  cartella mai letta costa 18-30 millesimi di secondo su un disco meccanico
  e 0,3 su un SSD; già letta, 0,1-0,4. Questa parte resta. Quella
  nostra, le domande ripetute, è sparita.
- **17:** la pagina legge impostazioni, elenco e backup prima di disegnare, e
  la finestra si mostra quando elenco e icone visibili sono pronti. Se il
  disco dei backup è lento, dopo 0,4 secondi l'elenco compare senza i numeri,
  che arrivano nel posto già tenuto libero. Backup automatico, aggiornamenti
  e cloud partono dopo. Anche lo sfondo ha il colore del tema.

**Non risolto.** Se il disco dei backup è spento (in risparmio energetico),
la finestra aspetta che riparta, come prima: all'avvio si controlla che la
cartella dei backup esista.
