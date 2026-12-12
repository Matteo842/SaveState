# ss-engine

**Cosa farà:** backup e ripristino. Qualunque sia il motivo (pulsante, Backup
All, gruppo, scorciatoia sul desktop, controller, auto-backup) si passa sempre
dalle stesse due funzioni. Calcola le impostazioni effettive del profilo, fa i
controlli (spazio libero, ricorsione, dimensione) e sceglie il gestore giusto
(normale, memory card PS2, Saturn, Xbox, DuckStation).

**Stato:** vuoto (fase 0). Si scrive nella fase 1.

**Dipenderà da:** `ss-model`, `ss-store`, `ss-archive` (e dalla fase 2 anche
`ss-handlers`).

**Riferimenti:** `docs/rust-rewrite/02-architettura-rust.md` §4.
