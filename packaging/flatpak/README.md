# Flatpak di SaveState

Il file `SaveState_vX.X.X.flatpak` delle release su GitHub (issue #70). Lo fa
da solo il workflow di rilascio (`build-flatpak`): prende il programma già
compilato per l'AppImage, lo impacchetta, lo installa e lo avvia per prova.
Non c'è niente da aggiornare a mano: versione e data le scrive `build.sh`.

## Farlo a mano (Linux o WSL)

```bash
packaging/flatpak/build.sh target/release/SaveState 4.0.1 SaveState_v4.0.1.flatpak
```

Servono `flatpak` e `flatpak-builder`. La prima volta scarica il runtime di
GNOME da Flathub.

## File

| File | Cosa |
|---|---|
| `io.github.Matteo842.SaveState.yml` | permessi e contenuto del pacchetto, ogni permesso con il suo motivo |
| `io.github.Matteo842.SaveState.metainfo.xml` | la scheda per i negozi di programmi (Discover, GNOME Software) |
| `io.github.Matteo842.SaveState.desktop` | la voce nel menu |
| `build.sh` | fa il file `.flatpak` |

`runtime-version` è la versione di GNOME. Ognuna è seguita per circa un anno:
quando Flatpak avvisa che è vecchia ("end of life"), si mette la nuova e si
prova.

## Cosa cambia per chi lo usa

- Le impostazioni sono in `~/.var/app/io.github.Matteo842.SaveState/data/SaveState`,
  non in `~/.local/share/SaveState` dell'AppImage. I backup restano in
  `~/GameSaveBackups`.
- La sandbox è aperta, per scelta (28-12-2026): SaveState deve funzionare come
  l'AppImage, che non ne ha una.
  - `--filesystem=host`: tutte le cartelle e i dischi, tranne quelle di sistema
    (`/usr`, `/etc`, `/var`, `/tmp`, ...).
  - `--talk-name=org.freedesktop.Flatpak`: serve al backup "Quando il gioco
    viene chiuso", perché dalla sandbox non si vedono i programmi aperti.
    Permette di eseguire qualsiasi comando fuori dalla sandbox; SaveState lo
    usa solo per leggere l'elenco (`crates/ss-platform/src/process/flatpak.rs`).
  - Chi toglie questo permesso (per esempio con Flatseal) perde solo quel tipo di
    backup, e SaveState lo dice.
- Non si aggiorna da solo: SaveState avvisa della nuova versione e il nuovo
  `.flatpak` si installa sopra il vecchio.

Il codice che conosce la sandbox è in `crates/ss-sources/src/flatpak.rs`.

## Flathub

Non è su Flathub. Le sue regole (dicembre 2026) vietano i manifest scritti o
aiutati dall'IA e le richieste aperte dall'IA, e chiedono di dichiarare il
codice fatto con l'IA. Questo manifest è fatto con l'IA: non va inviato.
<https://docs.flathub.org/docs/for-app-authors/requirements>
