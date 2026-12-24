# 12 — Temi

Decisione 25 in [08-ui-ux.md](08-ui-ux.md) §20. Fatto il 2026-12-24: il
formato, la sezione "Temi" delle impostazioni e il tema OLED. Importare,
esportare e modificare i temi è il pezzo dopo (in fondo).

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
variabile cambia solo se il tema dice uno dei suoi colori: un tema senza
colori è identico alla sua base. `details` vale per ultimo.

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
`src/theme.rs` legge `window` dagli stessi file.

## Il pezzo dopo: importare, esportare, modificare

- **Leggere un file**: `readThemeText` è pronto, con i problemi in inglese
  per il log. `readTheme` e `variablesOf` sono funzioni senza effetti:
  l'anteprima dell'editor può usarle a ogni tasto.
- **L'elenco**: `THEMES` in `theme.ts` è fisso. Deve diventare l'elenco nostro
  più quello della cartella dell'utente. `ThemesPage` disegna una scheda per
  ogni tema, e c'è posto per "Aggiungi tema...".
- **Rust**: leggere e scrivere la cartella dei temi, con il limite di
  dimensione prima di leggere; `src/theme.rs` cerca il colore della finestra
  solo tra i file nostri (`FILES`) e deve guardare anche lì. In modalità
  portatile la cartella va con la configurazione.
- **`id` uguali**: decidere che cosa fare. Quelli nostri non si sostituiscono.
- **Esportare Scuro e Chiaro** come punto di partenza: i loro colori sono in
  `BASE_COLORS`.
- **Guida per gli autori**: le tabelle qui sopra, con le figure.
