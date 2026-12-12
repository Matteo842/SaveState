# ss-store

**Cosa farà:** legge e scrive la configurazione. Decide dove sta (AppData o
cartella portable), gestisce lo specchio `.savestate`, scrive i file in modo
atomico (file temporaneo, poi rinomina) e tiene preferiti, note e lock in un
unico posto. Alla prima apertura della 4.0 copia i file 3.x in `backup-v3/`.

**Stato:** vuoto (fase 0). Si scrive nella fase 1.

**Dipenderà da:** `ss-model`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.2 e §3.3.
