# ss-controller

**Cosa fa:** legge i controller e dice alla finestra cosa è stato premuto:
una pressione, uno spostamento, LT tenuto, LT con RT, una scorciatoia. Non
conosce profili né azioni: cosa fa ogni pulsante lo decide `savestate-gui`.

- **Pulsanti** con gli stessi nomi della 3.x (`A`, `View/Select`, `D-Up`,
  ...), perché sono scritti in `settings.json`.
- **Regole della 3.x**: zona morta della levetta 8000, prima ripetizione
  dopo 0,45 s e poi ogni 0,12 s, grilletto premuto oltre la metà.
- **Scorciatoie** da 1 a 3 pulsanti insieme, con i pulsanti esatti (`LB+Y`
  non parte se è premuto anche `A`).
- **Con un altro programma davanti** valgono solo le scorciatoie segnate per
  il tray. Tutto il resto non esce nemmeno da questo crate.
- **Quello che è già premuto non conta**: all'inizio, quando la finestra
  torna davanti e quando si collega un controller, ogni pulsante va prima
  lasciato.
- **Quasi fermo quando non serve**: con il supporto spento il thread non
  esiste. Senza controller, o senza niente da ascoltare, guarda ogni 2
  secondi. Con un controller legge ogni 33 ms, come la 3.x.
- **Un driver che fallisce non ferma niente**: errori e panic si scrivono
  nel log e si riprova dopo 10 secondi.

**Stato:** fase 5, pezzo 6. Usato da `savestate-gui` (`src/controller.rs`).

**Dipende da:** `tracing`; `rusty-xinput` solo su Windows, `gilrs` solo su
Linux. Il server di build Linux ha bisogno di `libudev-dev`.

## File

| File | Contenuto |
|---|---|
| `src/button.rs` | i pulsanti, i loro nomi, un insieme di pulsanti |
| `src/pad.rs` | da quello che è premuto a pressioni, spostamenti e scorciatoie; niente orologio né driver, quindi si prova tutto nei test |
| `src/reader.rs` | il thread: quando legge, quando dorme, come si ferma |
| `src/source.rs` | il tratto `Source` (l'hardware) e `FakeSource`, quello finto |
| `src/windows.rs`, `src/linux.rs` | l'hardware vero |
| `tests/pad.rs`, `tests/reader.rs` | ripetizioni, grilletti, combinazioni, scorciatoie; collegare, scollegare, errori |

## Perché queste librerie

Il piano diceva `gilrs` per tutti e due i sistemi. Provato e letto prima di
adottarlo:

- **Windows: `rusty-xinput`** (MIT). `gilrs` su Windows usa di base
  `Windows.Gaming.Input`, che legge solo con la finestra davanti: le
  scorciatoie dal tray non andrebbero. La sua variante XInput legge anche
  dietro, ma tiene un thread che guarda ogni 10 ms per sempre e non si può
  fermare. `rusty-xinput` chiama la stessa `XInput` della 3.x, senza `unsafe`
  nostro, e il ritmo lo decidiamo noi. Come nella 3.x si vedono i controller
  Xbox; PlayStation e Nintendo passano da Steam Input o da `DS4Windows`.
- **Linux: `gilrs`** (MIT/Apache). Legge `evdev` anche con la finestra
  dietro e conosce i pulsanti di molti controller (tabelle di SDL). Sullo
  Steam Deck Steam Input mostra un controller Xbox 360. Non serve più SDL2.
  La funzione `xinput` di `gilrs` è attiva solo perché senza una delle due
  varianti di Windows non compila; su Linux non aggiunge niente.

## Differenze volute dalla 3.x

Nei test `differs_from_3x_*`:

- la croce direzionale si ripete come la levetta (nella 3.x no);
- il primo pulsante di una scorciatoia più lunga aspetta: agisce quando si
  lascia, se la scorciatoia non è arrivata. Nella 3.x `LB+Y` faceva anche
  l'azione di `LB`;
- senza controller o senza niente da ascoltare dorme (la 3.x leggeva sempre,
  30 volte al secondo).

## Non provato

Controller veri e Steam Deck. I test e le prove nella finestra usano quello
finto.

## Comandi

```powershell
cargo test -p ss-controller
```
