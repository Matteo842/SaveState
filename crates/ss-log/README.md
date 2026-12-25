# ss-log

**Cosa fa:** il log di SaveState, per la finestra e per la riga di comando.
Ogni crate scrive con le macro `tracing`; questo crate raccoglie le righe,
toglie i segreti, tiene le ultime in memoria per il pannello "Log console" e
le scrive in `<cartella di configurazione>/logs/`.

Nella 3.x il log andava solo nella console e nel pannello: chiuso il
programma, non restava niente da guardare.

## Che cosa ci deve essere

Il log deve bastare da solo: chi non c'era deve capire che cosa ha fatto
l'utente, che cosa ha deciso il programma e perché, come è finita e quanto è
durata. Le regole per chi aggiunge una riga:

- Un fatto per riga, in inglese semplice, con il **nome** del profilo e non
  il suo id.
- `INFO` (sempre): ogni azione dell'utente, con l'inizio se può durare e la
  fine con tempo, grandezza e numero di file; ogni ricerca con le cartelle
  guardate e i risultati migliori; ogni finestra di messaggio con la
  risposta; ogni impostazione cambiata, prima e dopo.
- `DEBUG` (modalità sviluppatore): ogni cartella candidata e perché è stata
  presa o scartata. Mai una riga per file a `INFO`.
- Gli errori con il testo tecnico.
- Un lavoro che può durare crea un `Work`: dopo 10 secondi, dopo 30 e poi
  ogni minuto il log scrive da solo che cosa sta ancora facendo e dove
  (`step`, `looking_in`). Se il programma si blocca, l'ultima riga dice il
  posto.
- Più lavori uguali che vanno avanti insieme, ognuno sul suo thread, usano
  `Work::one_of_many`: ogni riga di quel thread comincia con il suo segno
  (`[3 of 57]`), così nel file si distinguono.
- Tempi, grandezze e quantità si scrivono con `took`, `size`, `count`.

## I file

- `savestate.log` è quello in uso; i più vecchi sono `savestate.1.log` ...
  `savestate.9.log`. Al massimo 2 MB l'uno, quindi 20 MB in tutto: settimane
  di uso normale, giorni con la modalità sviluppatore accesa.
- Finestra e CLI possono scrivere insieme. Ogni gruppo di righe è una sola
  aggiunta in fondo al file, quindi le righe non si mescolano; ogni riga
  dice quale programma l'ha scritta. A cambiare file è solo chi tiene
  `savestate.lock`.
- Scrive un thread a parte: chi fa un backup non aspetta mai il disco. Se il
  disco è troppo lento o la cartella non si può scrivere, le righe in più si
  perdono (e il log dice quante), ma il programma va avanti.
- La cartella `logs` nasce solo se esiste già la cartella di configurazione.
- In memoria restano le ultime 2000 righe (al massimo 1 MB); una riga non
  supera i 4000 caratteri.

## I segreti

Ogni riga passa da `redact::clean` prima di arrivare in memoria, nel file o
nel pannello. Non c'è un altro modo di scrivere nel log. Due reti:

1. I segreti che il programma ha in mano in quel momento (password del cloud,
   token di Google): `ss_cloud::Secret::new` li dichiara e il testo sparisce
   ovunque compaia, anche scritto in un indirizzo con i `%`.
2. Le forme: valori accanto a nomi come `password` o `access_token`,
   intestazioni `Authorization`, nome e password dentro un indirizzo, codici
   OAuth, token riconoscibili da soli (Google, GitHub, JWT), indirizzi
   e-mail, e gli argomenti di un collegamento (`-password x`, `--token=x`,
   `-login nome password` di Steam).

Nel dubbio il valore si nasconde. Si raccolgono solo le righe dei nostri
crate: un client HTTP potrebbe scrivere intestazioni e indirizzi.

## Livelli

`DEBUG`, `INFO`, `WARNING`, `ERROR`. Le righe `DEBUG` si scrivono solo con la
modalità sviluppatore (`set_detailed`), che vale fino alla chiusura. I panic
di ogni thread finiscono nel file come `ERROR`.

## File

| File | Contenuto |
|---|---|
| `src/lib.rs` | `start`, le righe in memoria, i panic |
| `src/subscriber.rs` | dagli eventi `tracing` dei nostri crate alle righe |
| `src/line.rs` | una riga: ora, livello, testo |
| `src/redact.rs` | il filtro dei segreti |
| `src/work.rs` | `Work`: un lavoro lungo che dice a che punto è |
| `src/text.rs` | `took`, `size`, `count`: tempi, grandezze e quantità scritti sempre uguali |
| `src/writer.rs` | il thread che scrive e la coda davanti |
| `src/files.rs` | i file: aggiunta, cambio, ultimi errori per `doctor` |
| `tests/log.rs` | segreti veri (finti) infilati da ogni strada, cartella che non si può scrivere |

## Perché queste librerie

| Libreria | Perché |
|---|---|
| `tracing` (MIT) | Le macro del log. Era già nel progetto con Tauri. Il raccoglitore è nostro (poche righe), quindi `tracing-subscriber` non serve |
| `regex` (MIT/Apache-2.0) | Le forme dei segreti. Era già nel progetto |

## Comandi

Dalla cartella principale:

```powershell
cargo test -p ss-log
```
