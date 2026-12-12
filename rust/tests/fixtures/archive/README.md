# Casi d'archivio

`cases.json` descrive alberi di salvataggi **inventati** (giochi finti, testi
finti): nessun dato vero, il repository è pubblico.

Per ogni caso:

| Campo | Cosa contiene |
|---|---|
| `profile_name` | nome del profilo |
| `sources` | i percorsi del profilo, relativi alla cartella `saves` |
| `files` | ogni file con il suo testo; `{"repeat": testo, "times": n}` per un file grande |
| `empty_folders` | cartelle vuote |

| Caso | Cosa prova |
|---|---|
| `one-folder` | una cartella con sottocartelle, un nome con accenti e un simbolo, un file vuoto, un file grande, una cartella vuota |
| `two-folders` | due cartelle con nomi diversi |
| `one-file` | un file singolo, con accanto un file che non fa parte del profilo |
| `two-files` | due file in due cartelle |
| `folder-and-file` | una cartella più un file (la 3.x non sa ripristinarlo) |

Li usano `cargo xtask parity-export`, che li fa salvare e ripristinare alla
3.x, e `crates/ss-archive/tests/parity_3x.rs`, che li fa salvare a Rust e
confronta. Si scrive in `/` anche su Windows.
