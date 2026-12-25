# 12 — Temi

Decisione 25 in [08-ui-ux.md](08-ui-ux.md) §20. Fatto il 2026-12-24: il
formato, la sezione "Temi" delle impostazioni e il tema OLED. Fatto il
2026-12-25: i temi dell'utente, con importa, esporta e l'editor (decisione 26).

## Che cos'è un tema

Un file JSON con nomi e colori. **Mai CSS**: un tema può venire da uno
sconosciuto, quindi passa solo quello che è scritto qui. Esempio intero:
`rust/apps/savestate-gui/ui/src/themes/oled.json`.

```json
{
  "format": 1,
  "id": "notte",
  "name": "Notte",
  "author": "chi l'ha fatto",
  "base": "dark",
  "icons": "line",
  "colors": { "window": "#10131a", "accent": "#e5242b" },
  "details": { "save-bg": "#0c3a20" }
}
```

| Chiave | Che cos'è |
|---|---|
| `format` | sempre `1`. Un numero più alto: "fatto per un SaveState più nuovo", e non si usa |
| `id` | il nome per il programma: `a-z`, `0-9` e `-`, al massimo 40. Mai un percorso |
| `name`, `author` | testo di una riga, al massimo 40 e 60 caratteri. `author` si può omettere |
| `base` | `dark` o `light`: da qui viene quello che il tema non dice, ed è il suo lato per il pulsante sole e luna |
| `icons` | `classic` (quelle della 3.x) o `line`. Se manca, `classic` |
| `colors` | i colori principali, `#rgb` o `#rrggbb`. Si possono omettere tutti |
| `details` | singole variabili, per chi vuole ritoccare. Vale anche `#rrggbbaa` |

Le chiavi sconosciute si ignorano. Un colore sbagliato si salta e gli altri
restano. Un file oltre 32 KB non si legge.

## I colori principali

| Nome | Che cosa colora |
|---|---|
| `window` | lo sfondo della finestra |
| `bar` | la barra del titolo |
| `surface` | finestre sopra la finestra, menu, notifiche |
| `field` | campi, tabelle, log |
| `button` | i pulsanti |
| `text` | il testo |
| `mutedText` | il testo meno importante |
| `border` | il bordo di quello che si preme o si scrive |
| `line` | le linee che dividono |
| `accent` | il colore del tema: segni, riga selezionata |
| `info` | Backup, collegamenti, "da caricare" |
| `ok` | Ripristina, Salva, interruttori accesi |
| `warning` | avvisi, stelle, note, lucchetti |
| `danger` | errori e cancellazioni |
| `glow` | facoltativo: accende la linea sotto la riga selezionata |

## Che cosa si ricava

La tabella `RULES` di `themeColors.ts` dice, per ogni variabile di
`themes.css`, da quali colori principali viene e come: il colore stesso, due
mescolati, uno trasparente, oppure uno **schiarito o scurito quanto basta** per
leggersi sul suo sfondo (4,5:1 un testo, 3:1 un'icona o un bordo). Una
variabile cambia solo se il tema dà a uno dei suoi colori un valore diverso
da quello della base: un tema senza colori è identico alla sua base. `details` vale per ultimo.

Ombre e testi sopra le ombre vengono dalla base, se `details` non li dice.

Per una variabile nuova in `themes.css` serve la sua regola in `RULES`: un
test lo controlla.

## Contrasto

I test misurano le coppie testo e sfondo di tutti i temi. **OLED è sopra le
soglie in tutte.** Scuro e Chiaro hanno i colori della 3.x e non sono stati
toccati: le coppie sotto la soglia (10 in Scuro, 6 in Chiaro) sono elencate
nel test `themeColors.test.ts`, così non se ne aggiungono altre. Le più
evidenti: in Scuro il bianco su Salva (3,7:1), in Chiaro il bianco su Elimina
(3,9:1) e il bordo dei pulsanti (1,5:1).

## Che cosa si salva

In `settings.json`:

| Chiave | Valore |
|---|---|
| `theme` | `dark` o `light`, come nella 3.x: il lato in uso |
| `theme_dark` | l'`id` del tema del lato scuro. Se manca, Scuro |
| `theme_light` | l'`id` del tema del lato chiaro. Se manca, Chiaro |

La 3.x conserva le due chiavi nuove quando salva (provato con il suo codice su
dati finti) e continua a usare `theme`.

Un tema che non c'è più, o del lato sbagliato, diventa quello semplice del
lato, con una riga nel log. La scelta salvata non si cancella.

Prima che la pagina sia disegnata la finestra ha già il colore del tema:
`src/theme.rs` legge `window` dagli stessi file, anche quelli dell'utente.

## I temi dell'utente

Decisione 26. Un file per tema in `themes/<id>.json`, nella cartella della
configurazione; in modalità portatile la cartella va con lei. **Il nome del
file vale più dell'`id` scritto dentro.** Un file con il nome di un tema
nostro (`dark`, `light`, `oled`) non si usa.

Chi fa che cosa:

| Dove | Che cosa |
|---|---|
| `ss-service` `src/themes.rs` | la cartella: elenco, lettura, scrittura, cancellazione. Mai che cosa c'è dentro |
| `common/themeFile.ts` | **l'unico posto che decide se un file è un tema** |
| `common/theme.ts` | l'elenco (nostri più dell'utente) e quello sullo schermo |
| `common/userThemes.ts` | testo del file, nomi liberi, "sono uguali?", che cosa fare di un file importato |
| `common/themeReading.ts` | che cosa si legge male |
| `dialogs/userThemes.ts` | importare, esportare, eliminare, con le domande |
| `gui_components/ThemeEditor.tsx` | l'editor, con `ColorField.tsx` e `ThemeSample.tsx` |

**Difese.** La dimensione si guarda prima di leggere e di nuovo mentre si
legge (32 KB); al massimo 100 temi; solo file normali, mai collegamenti; il
percorso viene sempre dall'`id` controllato, mai da dentro un file; la
scrittura è atomica e rispetta la sandbox. Un file rotto lascia una riga nel
log e gli altri si vedono. Se la cartella non si legge il programma parte lo
stesso con Scuro o Chiaro.

**Quando si salva.** I file cambiano subito (importa, elimina, "Salva tema").
Quale tema si usa aspetta "Salva" delle impostazioni, come prima. Sotto le
schede c'è sempre scritto "In uso" o "Solo in prova: premi Salva per tenerlo".

| Caso | Che cosa succede |
|---|---|
| Annulla dopo un'importazione | il tema resta nell'elenco, la finestra torna a quello salvato |
| si modifica il tema in uso | la finestra segue il file, niente da salvare |
| si modifica e cambia lato | la scelta lo segue: resta quello in uso |
| si elimina il tema in uso | il suo lato torna subito a Scuro o Chiaro |
| si elimina un tema in prova | torna quello salvato |

**Importare.** Stesso contenuto di uno che c'è: si dice e basta. Stesso `id`
di uno dell'utente: tieni entrambe, sostituisci, annulla. Stesso `id` di uno
nostro: entra con un `id` libero. Colori sbagliati: entra senza, e si dice
quanti. L'ultimo tema buono si vede subito.

**Esportare.** JSON rientrato, che reimportato dà lo stesso tema. Scuro e
Chiaro escono con tutti i colori principali: un colore uguale a quello della
base conta come non detto (`ownColors`), quindi restano identici.

## L'editor

Prende il posto delle impostazioni, che intanto restano com'erano. A sinistra
i comandi, a destra i pezzi del programma: il colore sotto il mouse è segnato
dove si usa, e un clic su un pezzo apre il suo colore. "Guarda la finestra"
mostra la Home vera, senza poterla usare.

- **Il selettore dei colori è nostro** (tre cursori e i colori già nel tema):
  quello del sistema è una finestra a parte, diversa su ogni sistema, e il
  controller non ci arriva.
- **`details`** non si vedono uno per uno. Una riga dice che ci sono e si
  possono togliere; un colore coperto da loro lo dice e offre "Falle seguire".
- **Avvisi**: solo sulle coppie che il programma non corregge da solo, cioè i
  due testi sui quattro sfondi e i pulsanti senza bordo. Soglie: 4:1 per il
  testo, 3:1 per il secondario (quello di Scuro è 4,2:1). Non bloccano.
- **Nessuna trappola.** Se qualcosa si legge male, i comandi dell'editor
  prendono i colori semplici del lato (`data-theme` su una parte della
  pagina riparte da `themes.css`). Sotto 2,5:1 (`isUnreadable`) lo fanno anche
  tutte le finestre di domanda, e in basso compare "Torna a ...": anche al
  prossimo avvio, anche dopo un'importazione.
- **Uscire**: Annulla, Esc e la X chiedono solo se qualcosa andrebbe perso. La
  X e "Esci" del tray passano da `ask_or_quit` (`src/main.rs`): la domanda si
  fa una volta sola, così una pagina bloccata non tiene aperto il programma.

Guida per chi fa temi, in inglese: [themes.md](../themes.md).

## Non c'è

Catalogo in rete, scaricare da internet, condivisione automatica; caratteri,
immagini o CSS nei temi; trascinare un tema sulla finestra (il
trascinamento è dei giochi).
