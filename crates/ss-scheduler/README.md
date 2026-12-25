# ss-scheduler

**Cosa fa:** decide **quando** fare i backup automatici dei profili e
**quando** sincronizzare il cloud. Non fa i backup e non parla con il cloud:
chiede tutto a chi lo ospita (`ss-service`, tramite il tratto `Host`).

- I tre modi della 3.x, con le stesse chiavi del profilo
  (`auto_backup.enabled`, `mode`, `interval_minutes`, `process_names`,
  `sync_online`, lette da `ss-model`; nessun formato nuovo):
  - `interval_changed`: ogni N minuti, solo se i salvataggi sono cambiati;
  - `interval_fixed`: ogni N minuti; come nella 3.x salta il backup se
    niente è cambiato (scelta voluta della 3.x: una copia identica
    spingerebbe fuori dalla rotazione un backup più vecchio e utile);
  - `process_close`: quando il gioco si chiude (nomi dei processi).
- **Controllo di quiete** prima di ogni backup: i file non devono cambiare
  per 3 secondi (dimensione e data di ogni file). Se il gioco scrive
  ancora, si aspetta fino a 45 secondi; poi si rinuncia e si riprova dopo
  un minuto. Niente attese a vuoto ogni secondo: si guarda solo quando
  serve, e un evento dei file sposta in avanti la prossima occhiata.
- **Osservatore dei file** (`notify`): sui dischi locali gli eventi del
  sistema dicono quando qualcosa è cambiato, così un profilo fermo non
  viene riletto. Sui dischi di rete (Windows: percorsi `\\server\...` e
  unità mappate; Linux: `nfs`, `cifs`, `smb`, `sshfs`, `9p`, `fuse.*` ecc.)
  gli eventi non sono affidabili: lì si rilegge la cartella a ogni
  controllo, come la 3.x.
- **Processi** tramite il crate `ss-platform` (tratto `ProcessList`); nei
  test un elenco finto.
- **Cloud**: sincronizzazione all'avvio, sincronizzazione periodica
  (1–168 ore, come nel pannello della 3.x) e invio dopo un backup
  automatico (`sync_online`), al massimo un invio ogni 15 minuti per
  cartella come nella 3.x. La scelta di cosa inviare resta in `ss-cloud`
  (già corretto il bug 22).
- **Salvataggi spariti** (`src/missing.rs`): se una cartella (o un file) dei
  salvataggi non c'è più, lo dice **una volta sola** (vedi sotto).
- **Orologio** come tratto (`Clock`): quello vero e uno finto per i test,
  che può far passare il tempo, simulare una sospensione del computer o
  spostare l'ora.
- **Vista di stato** (`StatusView`): per ogni profilo cosa succederà e
  quando, senza fare niente (`savestate-cli auto-backup status`).

**Stato:** fase 4, pezzo 3. Collegato a `ss-service` (`src/auto_backup.rs`:
`ServiceHost`, lucchetto, `run_auto_backup`) e a `savestate-cli`
(`auto-backup run` e `auto-backup status`). La finestra (`savestate-gui`,
`src/background.rs`) usa lo stesso `ServiceHost` e lo stesso lucchetto.
Niente servizio di Windows.

**Dipende da:** `ss-model`, `ss-archive`, `ss-platform`, più `notify`,
`jiff`, `serde`.

## Come funziona

Lo scheduler è una macchina a passi: `step()` guarda l'ora, fa al massimo
un lavoro (un backup, un invio o una sincronizzazione, mai due insieme) e
dice quanto si può dormire. `run()` (`src/runner.rs`) lo ripete finché
arriva lo stop (Ctrl+C nella CLI); un evento dei file lo sveglia prima.
`Signal::reload()` fa rileggere subito profili e impostazioni (la finestra
la chiama dopo ogni salvataggio).

**Cosa conta come "cambiato":**

1. nessun backup ancora: cambiato;
2. la regola della 3.x: il file più recente è più nuovo dell'ora scritta
   nel nome dell'ultimo backup;
3. in più: le dimensioni o le date dei file sono diverse da quelle viste
   all'ultimo backup fatto dallo scheduler (o all'avvio del gioco). Serve
   per un salvataggio che arriva con una data vecchia (per esempio Steam
   Cloud). Vale solo finché l'ultimo backup è ancora quello: un backup a
   mano diventa il nuovo riferimento.

Due profili con la stessa cartella di backup: la regola 2 non serve (il
backup più recente può essere dell'altro profilo), conta solo la 3; la
prima volta si fa un backup.

**Cartella dei salvataggi sparita:** finché manca, il profilo non fa backup
automatici e non si tocca niente, né salvataggi né backup.

- Si guarda al massimo una volta al minuto. Deve mancare per 2 minuti di
  fila: molti giochi ed emulatori cancellano e riscrivono la cartella.
- Tutti i profili spariti insieme vanno in un solo avviso
  (`SchedulerEvent::SavesMissing`).
- **Disco non collegato** (manca la radice: `E:\`, la cartella di rete,
  `/media/...`): non è un problema, può essere un disco USB nel cassetto.
  L'avviso arriva solo dopo 7 giorni.
- Un profilo con più cartelle: basta che ne manchi una, e l'avviso lo dice
  (`partly`).
- Cosa è già stato detto lo ricorda chi ospita (`Host::missing`,
  `Host::keep_missing`), quindi vale anche dopo un riavvio. Se la cartella
  torna, si dimentica: una nuova sparizione si dice di nuovo.
- Limiti: una configurazione portatile usata su due PC può dirlo di nuovo;
  un altro disco con la stessa lettera sembra "cartella sparita", non
  "disco non collegato".

**Il tempo:** l'intervallo segue il tempo vero. Dopo una sospensione del
computer (o un salto dell'orologio di più di 2 minuti) si aspetta un
minuto prima di fare backup: il disco o la rete potrebbero non essere
ancora pronti.

## Differenze volute dalla 3.x

Ogni differenza ha un test che si chiama `differs_from_3x_*`:

- un gioco chiuso senza aver salvato non fa una copia (la 3.x copiava a
  ogni chiusura, e le copie uguali spingevano fuori quelle utili);
- un elenco dei processi che non si legge non vale come "gioco chiuso" (la
  3.x lo leggeva come "non gira niente" e faceva il backup a gioco aperto);
- un backup saltato (file in scrittura, disco occupato) si riprova dopo un
  minuto, anche dopo una chiusura del gioco (la 3.x aspettava il prossimo
  intervallo, un'ora di default, o non riprovava mai);
- su Linux il tempo di sospensione conta per l'intervallo (la 3.x usava un
  orologio che si ferma);
- un salvataggio copiato con una data vecchia è un cambiamento (vedi
  sopra);
- un invio dopo il backup che non si collega viene riprovato (1, 2, 4...
  fino a 30 minuti); la 3.x lo lasciava cadere. Se il cloud non è
  configurato non si riprova;
- la sincronizzazione all'avvio fallita per rete assente si riprova (la
  3.x la tentava una volta sola);
- un intervallo di sincronizzazione scritto a mano nel JSON resta tra 1 e
  168 ore come nel pannello (la 3.x accettava anche 0,01 ore = ogni 36
  secondi);
- una cartella dei salvataggi sparita si dice, una volta sola
  (`differs_from_3x_a_missing_save_folder_is_told_once`; la 3.x lo scriveva
  solo nel log);
- in `ss-service`: un backup automatico non crea mai la cartella dei
  backup se manca (la 3.x la creava: con il disco staccato i backup
  finivano su un altro disco); il backup viene segnalato e riprovato.

Tenuto uguale di proposito: `interval_fixed` salta un salvataggio identico
(`kept_from_3x_a_fixed_interval_skips_an_identical_save`).

## Come provarlo

```powershell
cd rust
$env:CARGO_TARGET_DIR = "target/ss-scheduler"
cargo test -p ss-scheduler -p ss-platform -p ss-service -p savestate-cli
```

I test usano l'orologio finto e un elenco dei processi finto: un'ora di
scheduler passa in meno di un secondo. Lavorano solo in cartelle
temporanee. Un test usa l'osservatore `notify` vero su una cartella
temporanea. Nessun processo vero viene chiuso o segnalato.

A mano, su una cartella di prova (con il file `SAVESTATE-SANDBOX.txt`):

```powershell
cargo run -p savestate-cli -- --config-dir <prova>\config --sandbox <prova> auto-backup status
cargo run -p savestate-cli -- --config-dir <prova>\config --sandbox <prova> auto-backup run
```

## Perché queste librerie

| Libreria | Perché |
|---|---|
| `notify` (licenza CC0) | Eventi dei file del sistema (Windows `ReadDirectoryChangesW`, Linux `inotify`). È la libreria usata da quasi tutti i programmi Rust per questo. Senza le funzioni facoltative: niente `crossbeam`, niente serializzazione |
| `jiff`, `serde` | Già usati dal resto del progetto |

In `savestate-cli` c'è anche `ctrlc` (MIT/Apache): ferma `auto-backup run`
con Ctrl+C finendo prima il lavoro in corso (un secondo Ctrl+C chiude
subito).

## File

| File | Contenuto |
|---|---|
| `src/scheduler.rs` | lo scheduler: modi, controllo di quiete, riprove, vista di stato |
| `src/runner.rs` | il ciclo `run()` e il segnale di stop/sveglia |
| `src/clock.rs` | orologio vero e finto, tempo dopo una sospensione |
| `src/files.rs` | impronta dei file, ultimo backup, regola "cambiato" |
| `src/missing.rs` | cartelle dei salvataggi sparite: conferma, disco non collegato, cosa è già stato detto |
| `src/watch.rs` | osservatore `notify`, dischi di rete, versione finta per i test |
| `src/cloud.rs` | tempi della sincronizzazione e degli invii, riprove |
| `src/profiles.rs` | profili con backup automatico acceso, cartelle condivise |
| `src/host.rs` | tratto `Host` (lo implementa `ss-service`) e risultati |
| `src/events.rs` | eventi per la CLI e la GUI |
| `src/status.rs` | vista di stato |
| `src/tuning.rs` | tempi (quiete, riprove, attesa dopo una sospensione) |
| `tests/` | `modes.rs`, `quiet_and_time.rs`, `cloud_and_watch.rs`, `missing_saves.rs`, `common/` (mondo finto) |
