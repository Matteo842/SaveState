# ss-archive

**Cosa farà:** il formato dei backup. Crea gli zip (prima in un file
temporaneo, poi rinomina), scrive e legge `savestate/manifest.json`, verifica
gli zip, li elenca, applica la rotazione (rispettando i lock), controlla e
prepara il ripristino, blocca i percorsi pericolosi dentro gli zip (Zip Slip).
Gli zip devono restare leggibili dalla 3.x e dall'app Android.

**Stato:** vuoto (fase 0). Si scrive nella fase 1.

**Dipenderà da:** `ss-model`, `ss-store`.

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §3.4.
