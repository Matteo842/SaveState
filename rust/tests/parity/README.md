# Risultati del Python 3.x (oracolo)

File scritti da `cargo xtask parity-export` (vedi `rust/xtask/README.md`):
sono quello che la 3.x calcola sulle fixture di `../fixtures/config-v3/`.
**Non si modificano a mano**: si rigenerano.

| File | Cosa contiene |
|---|---|
| `config/first-launch.json` | nessun file: impostazioni predefinite del primo avvio |
| `config/settings-*.json` | una fixture di impostazioni, senza profili |
| `config/profiles-*.json` | una fixture di profili con `settings-full.json` |
| `sanitize.json` | coppie nome → cartella di `sanitize_foldername` |

Il percorso della sandbox è sostituito da `<SANDBOX>`, così i file non
dipendono dal PC. In `inputs` c'è da quali fixture viene ogni file.

I test che li usano: `crates/ss-model/tests/parity_3x.rs`. Ogni differenza
voluta tra 3.x e 4.0 è elencata lì (`KNOWN_DIFFERENCES`) con il motivo.
