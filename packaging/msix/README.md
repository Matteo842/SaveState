# Pacchetto per il Microsoft Store

**Cosa fa:** crea il file `.msix` da caricare su Partner Center. Non serve
Inno Setup, né l'app "MSIX Packaging Tool": bastano Python e il Windows SDK
(`makeappx.exe`).

## Aggiornare la versione nello Store

1. Compilare `SaveState.exe` (con il client Google, come nella release) e
   creare il pacchetto:
   `python packaging/msix/make_msix.py <percorso>/SaveState.exe`
2. Il file è `dist/msix/SaveState_<versione>_x64.msix`. **Non va firmato:** lo
   firma lo Store.
3. Su <https://partner.microsoft.com/dashboard> aprire **SaveState** (Store ID
   `9NC0X1C5ZBZR`) e creare un nuovo invio ("Update" / "Start update").
4. **Packages:** caricare il nuovo `.msix` e togliere quello vecchio.
5. **Submission options** e **Additional Testing Information:** motivo del permesso e note, con i testi di
   [`store-texts.md`](store-texts.md).
6. **Store listings:** aggiornare "What's new", descrizione e immagini.
   Le immagini (1920 x 1080, giochi inventati) sono in `screenshots/`.
7. Inviare. La revisione può durare qualche giorno.

La versione viene da `Cargo.toml` e deve crescere a ogni invio.

## Provarlo sul proprio PC

Serve un certificato di prova con lo stesso nome di `Publisher`, tra le
"Persone attendibili" del computer:

`python packaging/msix/make_msix.py <percorso>/SaveState.exe --test-sign <impronta>`

Poi `Add-AppxPackage` con il file `..._TEST.msix`. Per toglierlo:
`Get-AppxPackage Matteo842.SaveState | Remove-AppxPackage`.

## Perché il permesso `unvirtualizedResources`

Windows dà a ogni pacchetto una copia privata di `AppData`: una cartella nuova
creata in `AppData\Local` o `AppData\Roaming` la vede solo il pacchetto. Il
ripristino mette la cartella nuova al posto della vecchia e poi cancella la
vecchia. Prova del 25-12-2026 su Windows 10 22H2, con due pacchetti minuscoli
che facevano gli stessi passi:

| Dopo il ripristino, il gioco vede | Pacchetto normale | Con il permesso |
|---|---|---|
| `AppData\Local\<gioco>` | **niente** (vecchio cancellato, nuovo nascosto) | il salvataggio nuovo |
| `AppData\Roaming\<gioco>` | **niente** | il salvataggio nuovo |
| `AppData\LocalLow\<gioco>` | il salvataggio nuovo | il salvataggio nuovo |

Senza il permesso **non pubblicare**: il programma perderebbe salvataggi.

## Differenze dentro il pacchetto

- Gli aggiornamenti li fa lo Store: SaveState non cerca da solo nuove versioni
  (`ss-updater`, `Manager::MicrosoftStore`).
- Collegamenti, script e "Avvia con Windows" usano l'alias del pacchetto, che
  non cambia con la versione (`ss-platform`, `exe.rs`).
- Al primo avvio la configurazione della 2.6.0 dello Store viene copiata dalla
  copia privata (`ss-service`, `store_import.rs`).
- Il modo portatile non è disponibile: la cartella del programma è in sola
  lettura.
