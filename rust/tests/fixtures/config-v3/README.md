# Fixture di configurazione 3.x

File JSON nel formato della 3.x, **inventati** (nomi di giochi finti, utente
`Player`). Non vengono da una configurazione vera e non contengono dati
personali: il repository è pubblico.

Li usano i test di `ss-model` (`crates/ss-model/tests/config_v3.rs`) e, dal
prossimo pezzo, `xtask parity-export`, che li fa leggere anche al Python 3.x
per confrontare i risultati.

| File | Cosa prova |
|---|---|
| `profiles-old-format.json` | formato più vecchio: `nome → percorso`, senza `__metadata__` |
| `profiles-basic.json` | `path`, `paths`, entrambi insieme, `backup_folder_name` presente o mancante, nomi con punti, spazi, caratteri vietati e Unicode |
| `profiles-groups.json` | due gruppi (impostazioni del gruppo accese e spente), override del profilo, membri nascosti |
| `profiles-groups-invalid.json` | membro inesistente, gruppo dentro gruppo, profilo in due gruppi, gruppo vuoto, gruppo senza lista, `member_of_group` sbagliato, due profili con la stessa cartella di backup |
| `profiles-overrides-autobackup.json` | override accesi, spenti, parziali, con alias `best`; auto-backup nei tre modi, spento, con valori strani |
| `profiles-emulators.json` | PCSX2 (con e senza `save_dir`), Ymir (`bup-int.bin`, `bup-ext`, senza id), xemu (`title_id`, `id`, id non valido), DuckStation (card e vecchio stile cartella), RetroArch |
| `profiles-invalid-entries.json` | voci che la 3.x scarta: senza percorso, lista vuota, percorsi non testo, radice del disco, numero, lista |
| `profiles-unknown-fields.json` | campi sconosciuti nel profilo, in `__metadata__` e alla radice |
| `profiles-corrupt.json` | JSON troncato |
| `settings-full.json` | impostazioni complete di una 3.4 |
| `settings-minimal.json` | solo due campi: il resto prende i valori predefiniti |
| `settings-invalid-values.json` | valori sbagliati (0, testo al posto di numeri, tema inesistente) |
| `settings-portable.json` | modalità portable |
| `settings-corrupt.json` | JSON troncato |
| `portable-pointer-string.json`, `portable-pointer-object.json` | le due forme del puntatore `.savestate_portable.json` (servono a `ss-store`) |
