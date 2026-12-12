# Risultati del Python 3.x (oracolo)

File scritti da `cargo xtask parity-export` (vedi `rust/xtask/README.md`):
sono quello che la 3.x calcola sulle fixture di `../fixtures/config-v3/` e
sui casi di `../fixtures/archive/cases.json`.
**Non si modificano a mano**: si rigenerano.

| File | Cosa contiene |
|---|---|
| `config/first-launch.json` | nessun file: impostazioni predefinite del primo avvio |
| `config/settings-*.json` | una fixture di impostazioni, senza profili |
| `config/profiles-*.json` | una fixture di profili con `settings-full.json` |
| `sanitize.json` | coppie nome → cartella di `sanitize_foldername` |
| `archive/<caso>.json` | file nello zip della 3.x, lo zip Rust visto dalla 3.x, i due ripristini della 3.x (zip suo e zip Rust) con l'albero risultante |
| `archive/<caso>.zip` | lo zip fatto dalla 3.x, che i test Rust ripristinano |

Il percorso della sandbox è sostituito da `<SANDBOX>`, così i file non
dipendono dal PC. In `inputs` c'è da quali fixture viene ogni file.

I test che li usano: `crates/ss-model/tests/parity_3x.rs` (configurazione) e
`crates/ss-archive/tests/parity_3x.rs` (zip). Ogni differenza voluta tra 3.x e
4.0 è elencata lì (`KNOWN_DIFFERENCES`, `KNOWN_3X_RESTORE_FAILURES`) con il
motivo.

Negli `archive/*.json` mancano apposta il nome dello zip, le date e il
contenuto del manifest della 3.x: cambiano a ogni backup. Gli
`archive/*.zip` sono fatti con l'orologio e le date dei file fissati, e nel
manifest il percorso della sandbox è `<SANDBOX>`. Così rilanciare l'export
dà gli stessi file.
