# savestate-cli

**Cosa farà:** il programma a riga di comando di SaveState. Lo usano i test
(confronto con la 3.x in Python), la diagnostica e gli utenti esperti. Comandi
previsti: `backup`, `restore`, `list`, `detect`, `doctor`, `migrate`,
`export-json`. Non viene distribuito da solo: l'eseguibile finale
`SaveState.exe` conterrà gli stessi comandi sotto `SaveState.exe cli ...`.

**Stato:** fase 0. Risponde solo a `--version` e `--help`; un argomento
sconosciuto termina con codice 2. I test in `tests/cli.rs` avviano il
programma vero e controllano cosa stampa.

**Prova:** `cargo run -p savestate-cli -- --version` dalla cartella `rust/`.

**Riferimenti:** `docs/rust-rewrite/05-build-firma-rilascio.md` §2.1.
