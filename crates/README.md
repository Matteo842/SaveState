# SaveState — il codice Rust

Com'è diviso il codice. Il progetto completo è in
[`docs/rust-rewrite/`](../docs/rust-rewrite/README.md). La 3.x in Python sta
nel branch `3.x` (vedi in fondo).

## Struttura

| Cartella | Cosa contiene | Stato |
|---|---|---|
| `crates/ss-model` | tipi dei dati: profili, gruppi, impostazioni, manifest | fase 1: profili e impostazioni fatti |
| `crates/ss-store` | lettura e scrittura della configurazione | fase 1: dove sta, salvataggio sicuro, specchio fatti |
| `crates/ss-archive` | formato dei backup (zip + manifest) | fase 1 fatta: scrittura, manifest, elenco, rotazione, ripristino |
| `crates/ss-engine` | backup e ripristino, un solo percorso per tutto | fase 1 fatta: piano e controlli, backup, rotazione, ripristino (gestore Generic) |
| `crates/ss-ps2mc` | memory card PS2 di PCSX2: elenco, export e sostituzione di un salvataggio | fase 2 fatta; gestore `Pcsx2Memcard` in `ss-engine` |
| `crates/ss-xemu` | disco di xemu (QCOW2 + FATX): elenco dei giochi, backup e ripristino di un solo gioco | fase 2 fatta; gestore `XemuTitle` in `ss-engine` |
| `crates/ss-saturn-bup` | RAM di backup Saturn di Ymir (`bup-int.bin`, cartucce): elenco, export `.bup` e import di un salvataggio | fase 2 fatta; gestore `YmirBup` in `ss-engine`, riconoscimento in `ss-emulators` |
| `crates/ss-sources` | da quello che si trascina al gioco: `.lnk`, `.url`, `.desktop`, cartelle, Steam, Heroic, Playnite | fase 3: fatto, non ancora usato dalla GUI |
| `crates/ss-emulators` | emulatori: riconoscimento (tutti i 32 della 3.x), cassetta degli attrezzi comune, giochi e salvataggi | fase 3: yuzu e fork (Eden, Eglantine, Lichii, Citron), shadPS4 (PS4), KytyPS5 (PS5), PPSSPP (PSP), RPCS3 (PS3), Vita3K (PS Vita), Ryujinx (Switch), Citra e Azahar (3DS), Dolphin (GameCube/Wii), Cemu (Wii U), mGBA (GBA), SameBoy (Game Boy), Snes9x (SNES), PCSX2 (PS2), xemu (Xbox), DuckStation (PS1), Xenia e Xenia Canary (Xbox 360), gopher64 (Nintendo 64), Mednafen e Mednaffe (molte console), DeSmuME (Nintendo DS), xbased (Xbox), ares (molte console), RetroArch (tutti i core), Flycast (Dreamcast, Naomi), Ymir (Saturn), melonDS (Nintendo DS) fatti, usato dalla GUI |
| `apps/savestate-cli` | programma a riga di comando | fase 1 fatta: `list`, `backup`, `restore`, `export-json`, `doctor` |
| `crates/ss-log` | il log: file in `<config>/logs/`, righe per il pannello, filtro dei segreti | fatto |
| `crates/ss-service` | l'unica porta d'ingresso della GUI: righe della Home, backup, ripristino, blocchi, sandbox | passo 1-2 della GUI fatti |
| `crates/ss-controller` | lettura dei controller: pressioni, ripetizioni, scorciatoie | fase 5: fatto, usato dalla GUI |
| `apps/savestate-gui` | la finestra 4.0 (Tauri 2 + React): Home come la 3.4, backup e ripristino | fatta |
| `xtask` | attività di sviluppo (`cargo xtask ...`), non finisce nell'app | `parity-export`, `parity-ps2mc`, `parity-xemu`, `parity-bup`, `parity-sources`, `parity-emulators`, `convert-title-maps` |
| `tests/fixtures/` | file di prova condivisi dai crate (configurazioni 3.x inventate) | fase 1 |
| `tests/parity/` | risultati del Python 3.x sulle fixture, per i test differenziali | fase 1 |
| `spikes/` | prototipi da buttare (non fanno parte del workspace) | fase 0 |

Gli altri crate del piano (`ss-handlers`, `ss-formats`, `ss-detect`, ...)
nascono nella fase in cui servono. Ogni crate ha il suo `README.md` in italiano.

## Comandi

Da eseguire nella cartella principale:

| Comando | Cosa fa |
|---|---|
| `cargo build --workspace` | compila tutto |
| `cargo test --workspace` | esegue tutti i test |
| `cargo clippy --workspace --all-targets -- -D warnings` | controllo di qualità severo (ogni avviso è un errore) |
| `cargo fmt --all` | formatta il codice |
| `cargo deny check` | controlla licenze (compatibili con GPLv3), vulnerabilità note e provenienza dei crate |
| `cargo run -p savestate-cli -- --version` | avvia la CLI |
| `cargo xtask parity-export` | rigenera `tests/parity/` lanciando il Python 3.x in una sandbox (serve Python con i pacchetti della 3.x) |

La CI esegue gli stessi controlli a ogni push che tocca il codice, su Windows e
Ubuntu 22.04 (`.github/workflows/rust-check.yml`). Il rilascio è
`.github/workflows/build-and-sign.yml`: passi in
[05](../docs/rust-rewrite/05-build-firma-rilascio.md) §8.

## Regole

- Commenti e nomi nel codice in inglese, `README.md` dei crate in italiano.
- Niente `unsafe` (vietato in tutto il workspace; quando servirà per le API di
  Windows si aprirà un'eccezione solo nel crate `ss-platform`).
- Niente `unwrap()` fuori dai test.
- Le regole complete sono in `docs/rust-rewrite/02-architettura-rust.md` §1.

## File di configurazione

| File | A cosa serve |
|---|---|
| `Cargo.toml` | elenco dei crate, versione comune, regole di clippy, profilo release piccolo |
| `Cargo.lock` | versioni esatte delle dipendenze (va nel repository) |
| `rustfmt.toml` | stile del codice |
| `clippy.toml` | eccezioni per i test, nomi di prodotto ammessi nei commenti |
| `deny.toml` | licenze ammesse, sorgenti ammesse |

## La 3.x in Python

Sta nel branch `3.x`, uguale al tag `v3.4`. Le attività `cargo xtask parity-*`
la fanno girare e la cercano nella cartella `legacy/` (ignorata da git):

```powershell
git worktree add legacy 3.x
```

In `legacy/` si avvia come prima con `python main.py`.
