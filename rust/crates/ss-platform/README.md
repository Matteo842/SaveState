# ss-platform

**Cosa fa:** le cose che dipendono dal sistema operativo. Per ora solo una:
**l'elenco dei programmi in esecuzione** (`src/process.rs`), che serve al
backup automatico "quando il gioco si chiude".

- Tratto `ProcessList`: restituisce i nomi dei processi in esecuzione, in
  minuscolo e senza cartella (`Game.exe`, `C:\Games\Game.exe` e
  `/usr/bin/game` diventano `game.exe` e `game`), come la 3.x.
- `SystemProcesses`: Windows tramite `sysinfo`; Linux leggendo `/proc`
  (nome del processo e primo argomento della riga di comando, così si
  trovano anche i giochi lanciati con Wine o Proton). Altri sistemi:
  errore "non supportato".
- Solo lettura: nessun processo viene mai chiuso o segnalato.

**Stato:** fase 4, pezzo 3. Usato da `ss-scheduler` e `ss-service`. Le
altre parti legate al sistema (avvio con il sistema, servizio di Windows,
icona) arriveranno nei pezzi successivi, se servono.

## Differenze volute dalla 3.x

Ogni differenza ha un test che si chiama `differs_from_3x_*`:

- un percorso Windows (`C:\...\Game.exe`) si taglia alla cartella anche su
  Linux (la 3.x usava `os.path.basename`, che su Linux non taglia `\`);
- un elenco che non si legge (o vuoto) è un errore, non un elenco vuoto: la
  3.x lo leggeva come "non gira niente", e il gioco sembrava chiuso.

## Come provarlo

```powershell
cd rust
$env:CARGO_TARGET_DIR = "target/ss-scheduler"
cargo test -p ss-platform
```

Un test legge l'elenco vero del computer (solo lettura) e controlla che ci
sia almeno un processo. Gli altri leggono un `/proc` finto in una cartella
temporanea.

## Perché queste librerie

| Libreria | Perché |
|---|---|
| `sysinfo` (solo Windows, licenza MIT) | Elenco dei processi di Windows senza scrivere codice `unsafe`. Solo la parte "system", niente dischi, rete o componenti. Su Linux non serve: `/proc` si legge con la libreria standard |

## File

| File | Contenuto |
|---|---|
| `src/process.rs` | tratto `ProcessList`, `SystemProcesses`, lettura di `/proc`, nomi |
