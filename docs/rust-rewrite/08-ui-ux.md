# 08 — Interfaccia della 3.4 e cosa portare nella 4.0

Documento della revisione UI/UX (2026-12-12), fatta in parallelo alla fase 1.
Serve alla fase 5 (GUI Tauri 2 + React): dice com'è fatta ogni schermata della
3.4, con le misure lette dal codice, e quali cambiamenti Matteo ha deciso.

**Regola.** Matteo ha disegnato a mano ogni elemento (posizione, dimensione,
colori). Nella 4.0 tutto resta identico, salvo i punti decisi da lui in §20.
**Dal 2026-12-24 la regola non vale più** (decisione 14 in §20): serviva a
tenere ferma la grafica durante la riscrittura. Le proposte di cambiamento sono in §19,
ciascuna come domanda; le risposte sono in §20.

## Indice

1. [Come sono stati fatti gli screenshot](#1-come-sono-stati-fatti-gli-screenshot)
2. [Regole comuni: misure, font, colori, icone, animazioni](#2-regole-comuni)
3. [Home](#3-home)
4. [Home: stati](#4-home-stati)
5. [Menu contestuale e nota del profilo](#5-menu-contestuale-e-nota-del-profilo)
6. [Editor del profilo](#6-editor-del-profilo)
7. [Impostazioni e scelta della lingua](#7-impostazioni-e-scelta-della-lingua)
8. [Controller](#8-controller)
9. [Cloud Sync](#9-cloud-sync)
10. [Ripristino](#10-ripristino)
11. [Gestione backup](#11-gestione-backup)
12. [Steam](#12-steam)
13. [Nuovo profilo e gruppi](#13-nuovo-profilo-e-gruppi)
14. [Drop: overlay, scelta del percorso, più profili](#14-drop)
15. [Emulatori con passi extra](#15-emulatori-con-passi-extra)
16. [Notifiche](#16-notifiche)
17. [Tray, log, aggiornamenti, conferme, primo avvio](#17-tray-log-aggiornamenti-conferme-primo-avvio)
18. [Testi tagliati in tedesco e russo](#18-testi-tagliati-in-tedesco-e-russo)
19. [Possibili cambiamenti (domande per Matteo)](#19-possibili-cambiamenti)
20. [Decisioni di Matteo](#20-decisioni-di-matteo)
21. [Cose a cui stare attenti in React](#21-cose-a-cui-stare-attenti-in-react)

---

## 1. Come sono stati fatti gli screenshot

- Codice Python 3.4 del repository (commit `ce27a8b`), avviato sul PC di
  Matteo (Windows 10, scala dello schermo 125%) con il permesso di Matteo.
- **Sandbox**: una cartella temporanea fuori dal repository (cancellata alla
  fine). `LOCALAPPDATA`, `APPDATA`, `TEMP`, `HOME` e `USERPROFILE` puntavano
  dentro la sandbox; cartella di configurazione e cartella dei backup pure. Lo
  script si fermava da solo se una cartella usata dall'app era fuori.
- **Dati tutti inventati**: 11 giochi di fantasia con icone disegnate dallo
  script, 1 gruppo, backup veri fatti dalla 3.4 nella sandbox, preferiti, una
  nota del profilo, note e blocco sui backup. Steam (giochi, account, stato
  del cloud), elenco dei processi e cartelle degli emulatori erano sostituiti
  da dati finti. Nessuna rete, nessun cloud collegato.
- Ogni finestra è stata salvata con `QWidget.grab()`: stessi font e stesso
  disegno dello schermo. Le immagini sono a scala 1,25: la finestra principale
  da 720×600 px logici diventa 900×750 pixel.
- Le finestre di dialogo sono salvate **senza la barra del titolo di Windows**
  (è disegnata dal sistema, non dall'app). Il titolo è scritto nel testo.
- Le date nella colonna Backup Info seguono il formato del sistema (qui
  italiano, `gg/mm/aaaa hh:mm`).
- File in [`ui-3.4/`](ui-3.4/). Nomi: `<schermata>.png` = inglese, tema
  scuro; `-light` = tema chiaro; `-de`, `-ru` = tedesco e russo.
- Non catturati: il dialogo di ripristino xemu (serve un disco QCOW2 vero),
  i dialoghi di sistema (scelta file/cartella di Windows), l'effetto drag
  globale (non portato nella 4.0) e l'icona nella barra di Windows.

## 2. Regole comuni

### 2.1 Misure

- Tutte le misure di questo documento sono **px logici** (scala 100%). In
  WebView2 un px CSS è un px logico, quindi i numeri valgono uguali in CSS.
- Qt usa i punti per i font. Su Windows 1 pt = 1,333 px:

| Qt | CSS |
|---|---|
| 9 pt | 12 px |
| 9,5 pt | 12,67 px |
| 10 pt (testo normale) | 13,33 px |
| 11 pt | 14,67 px |
| 11,5 pt | 15,33 px |
| 12 pt | 16 px |
| 13 pt | 17,33 px |
| 14 pt (titolo finestra) | 18,67 px |
| 18 pt | 24 px |
| 24 pt | 32 px |

### 2.2 Font

- `'Segoe UI', Arial, sans-serif`, 10 pt, in tutti e due i temi
  (`common/themes.py`). Cinese e giapponese: font sostitutivi impostati da
  `common/i18n.py` (`apply_font_fallbacks`). Su Linux Segoe UI non c'è: la 4.0
  deve scegliere un sostituto (vedi §21).
- Grassetto: titoli dei riquadri (QGroupBox), intestazioni delle tabelle,
  pulsanti Backup/Restore/Manage Backups, pulsante verde "Save".

### 2.3 Colori

Tema scuro (`DARK_THEME_QSS`, `common/themes.py:5`):

| Uso | Colore |
|---|---|
| Sfondo finestra principale | `#1E1E1E` (coperto quasi ovunque dai widget) |
| Sfondo widget (quello che si vede dietro i riquadri della Home) | `#2D2D2D` |
| Campi, liste, tabelle | `#3C3C3C`, bordo `#555555`, raggio 3 px, padding 3 px |
| Testo | `#F0F0F0`; etichette `#E0E0E0`; stato `#A0A0A0` |
| Pulsante normale | `#4A4A4A`, bordo `#666666`, raggio 4 px, padding 6×12 px, larghezza minima 80 px; hover `#5A5A5A`/`#888888`; premuto `#404040`; spento `#3A3A3A`, testo `#777777` |
| Pulsante "Save" (verde) | `#229954`, bordo `#1E8449`, grassetto; hover `#27AE60` |
| Pulsante pericoloso (rosso) | `#AA0000`, hover `#CC0000`, premuto `#880000` |
| Rosso accento (titoli dei riquadri, linea sotto le intestazioni, selezione, bordo scrollbar) | `#A10808` |
| Intestazione tabella | sfondo `#1E1E1E`, testo `#EAEAEA`, linea sotto 1 px `#A10808` |
| Righe tabella | linea sotto 1 px `#4A4A4A`, padding 4 px |
| Riga selezionata | sfondo `#2A2A2A` + barra `#A10808` di 4 px: **sotto** la riga con una selezione, **a sinistra** con più righe selezionate |
| Barra di avanzamento | bordo `#555555`, raggio 5 px, riempimento `#C62828` |
| Scrollbar | 14 px, maniglia `#4A4A4A` con bordo 2 px `#A10808`, raggio 4 px, niente frecce; hover bordo `#C10A0A`; premuta piena `#A10808` |
| Barra del titolo | `#0D0D0D`, linea sotto 1 px `#333333` (stile scritto nel codice: resta scura anche nel tema chiaro) |
| Menu contestuale | `#2D2D2D`, bordo `#555555`, raggio 6 px (resta scuro anche nel tema chiaro) |

Tema chiaro (`LIGHT_THEME_QSS`, `common/themes.py:531`, stile "Fluent"):

| Uso | Colore |
|---|---|
| Sfondo base / finestra | `#F4F5F7` / `#ECEDF0` |
| Superfici (campi, pulsanti, tabelle) | `#FFFFFF`; alternata `#F8F9FB` |
| Bordi | morbido `#E1E3E8`, medio `#C9CCD3`, hover `#A8ADB7` |
| Testo | `#1F2024`; secondario `#5A5D66`; spento `#8A8D96` |
| **Accento: indaco, non rosso** | `#4F46E5`, hover `#4338CA`, premuto `#3730A3`; tinta `#EEF2FF` |
| Riga selezionata | sfondo `#E0E4FF` + barra indaco `#4F46E5` |
| Pericolo / avviso | `#E5484D` / `#F5A524` |
| Pulsante "Save" | `#1B5E20`, hover `#2E7D32` |

Pulsanti di azione della Home (identici nei due temi tranne i colori):

| | Scuro | Chiaro |
|---|---|---|
| Sfondo, bordo | `#222222`, `#6B6B6B` | `#FFFFFF`, `#C9CCD3` |
| Testo Backup | `#2980B9` | `#1565C0` |
| Testo Restore | `#27AE60` | `#2E7D32` |
| Testo Manage Backups | `#E0E0E0` (11 pt) | `#37474F` (11 pt) |
| Hover | `#3A3A3A`, bordo `#8B8B8B` | tinta del colore del testo (`#EAF3FB`, `#EAF6EC`, `#ECEFF1`) |
| Spento | bordo `#444444`, testo `#555555` | `#F0F1F4`, testo `#B0B4BD` |

Nel codice ci sono anche 225 `setStyleSheet` sparsi (47 solo nel pannello
Cloud) con colori scritti a mano. Nella 4.0 tutti i colori diventano
variabili CSS (token) in un solo file per tema; i valori restano questi.

### 2.4 Icone

- **SVG nostri** in `icons/*.svg` (34 file, scritti a mano, con commenti).
  Quelli con `currentColor` vengono ricolorati per il tema da
  `gui_components/svg_icons.py` (`themed_svg_icon`; oggi solo
  `manage_backups.svg`: `#E0E0E0` scuro, `#37474F` chiaro). Nella 4.0 si
  usano gli stessi file, importati come componenti React; `currentColor`
  funziona già in CSS.
- **PNG rimasti**: `steam.png`, `heroic.png`, `minecraft.png`, `icon.png` e
  `SaveStateIconBK.ico` (icona dell'app, della notifica e del tray). Le due
  illustrazioni 104×104 dell'editor sono SVG nostri dal 2026-12-24: linee
  sottili di un colore solo (quelle colorate non sono piaciute a Matteo),
  più spente quando il riquadro è disattivato; i PNG
  `overrides_illustration.png` e `auto_backup_illustration.png` restano per
  la 3.x.
- **Collegamento di backup sul desktop**: l'icona del gioco dentro un
  dischetto (`backup_shortcut_frame.svg`), chiesto da Matteo il 2026-12-24:
  con l'icona semplice del gioco non si distingueva da quello che lo avvia.
- **Icone standard di Qt** (non esistono in un browser, vanno ridisegnate):
  minimizza e chiudi della barra del titolo, cartella (pulsanti "sfoglia"),
  cestino (Delete All, Delete Selected, eliminazione nel multi-profilo e nel
  pannello Cloud), chiudi (Close in Gestione backup), "Load from ZIP",
  ricarica (primo avvio). Elenco completo: `grep standardIcon`.
- Icone dei giochi: estratte dagli eseguibili (`gui_components/icon_extractor.py`)
  o scelte dall'utente, in cache `<cartella backup>/.savestate/.icon_cache`.
  Nella Home sono 16×16, nell'editor 48×48, nella notifica 42×42 con angoli
  arrotondati di 10 px.
- Badge del controller: cerchi disegnati nel codice
  (`MainWindow._make_ctrl_badge_icon`), 18 px, lettera bianca in grassetto.

### 2.5 Animazioni e tempi

| Cosa | Valore |
|---|---|
| Overlay "Drop Here": comparsa e scomparsa | dissolvenza 400 ms, curva InOutQuad, nero al 78% (`rgba(0,0,0,200)`) |
| Notifica | resta 12 s (minimo 3 s), poi si chiude |
| Lavoro in corso | "serpente" nella barra di stato (`gui_components/busy_indicator.py`) |
| Pressione lunga sul pulsante del log | 1,5 s → modalità sviluppatore |
| Riquadri non attivi con il controller | opacità 25% |

### 2.6 Elementi che si ripetono

- **Riquadro (QGroupBox)**: bordo 1 px `#555555`, raggio 4 px, margine sopra
  10 px; titolo in grassetto, rosso `#A10808` (indaco nel tema chiaro),
  10 px dal bordo sinistro.
- **Pulsanti del dialogo**: il pulsante che conferma è verde ("Save", "OK",
  "Yes", "Restore Selected", "Add Game"…), annulla è grigio, le azioni che
  cancellano sono rosse. Lo fa in automatico `_DialogConfirmButtonStyler`
  (`SaveState_gui.py:233`) per tutti i dialoghi.
- **Liste di scelta** (emulatori, RetroArch, ares, PCSX2): riga selezionata
  con barra rossa sotto, come la tabella della Home
  (`dialogs/selection_utils.py`).

---

## 3. Home

![Home](ui-3.4/home.png)

Altri: [riga selezionata](ui-3.4/home-selected.png) ·
[tema chiaro](ui-3.4/home-light.png) ·
[tema chiaro, riga selezionata](ui-3.4/home-selected-light.png) ·
[lista vuota](ui-3.4/home-empty.png) ·
[lista vuota, tema chiaro](ui-3.4/home-empty-light.png)

**Finestra.** Senza bordo di sistema (barra del titolo nostra). Dimensione
iniziale e minima **720×600**; si apre sempre a x=650, y=250 (posizione e
dimensione non vengono ricordate). Ridimensionabile dall'angolo in basso a
destra (size grip nella barra di stato). Niente pulsante "massimizza".

Posizioni misurate sulla finestra vera (px logici, origine in alto a sinistra):

| Elemento | x | y | larghezza | altezza | Note |
|---|---|---|---|---|---|
| Barra del titolo | 0 | 0 | 720 | 36 | margini 12/4/12/4, spaziatura 6 |
| Titolo "SaveState - 3.4" | 12 | 4 | — | 28 | 14 pt grassetto, `#F2F2F2` |
| Indicatore aggiornamento | dopo il titolo | | 14 | 28 | invisibile se non c'è niente da fare |
| Pulsante controller | 528 | 4 | 28 | 28 | icona 20×20 |
| Pulsante tema (sole/luna) | 562 | 4 | 28 | 28 | icona 16×16 |
| (spazio vuoto) | | | 16 | | |
| Impostazioni (ingranaggio) | 612 | 4 | 28 | 28 | icona 20×20; nel pannello Cloud diventa `cloud-option.svg` |
| Minimizza / Chiudi | 646 / 680 | 4 | 28 | 28 | icone 14×14; hover `rgba(255,255,255,.15)`, Chiudi hover `#B00020` |
| Riquadro "Profiles" | 12 | 44 | 696 | 327 | margini interni 6 |
| Tabella profili | 24 | 71 | 672 | 288 | intestazione alta 35, righe alte 36 |
| Riquadro "Actions" | 12 | 375 | 696 | 87 | margini 20/8/20/8, spaziatura 20 |
| Backup / Restore / Manage Backups | 38 / 259 / 481 | 404 | 201 / 202 / 201 | 44 | icone 26×26, 8 px tra icona e testo |
| Pulsante "+" (Backup All) | 211 | 417 | 22 | 18 | dentro il pulsante Backup, a destra |
| Riquadro "General" | 12 | 466 | 512 | 73 | margini 6, spaziatura 6 |
| New Profile… / Manage Steam / Open Backup Folder | 24 / 184 / 343 | 493 | 154 / 153 / 169 | 34 | icone 20×20, 6 px tra icona e testo |
| Riquadro Cloud (senza titolo) | 538 | 466 | 170 | 73 | 8 px dopo General |
| Cloud Sync | 550 | 493 | 146 | 34 | massimo 150, padding laterale 14 |
| Riga in basso | 12 | 543 | 696 | 30 | ricerca a sinistra, log a destra |
| Pulsante log | 684 | 546 | 24 | 24 | `terminal.svg`; in modalità sviluppatore `terminalDev.svg` |
| Barra di stato | 0 | 577 | 720 | 23 | linea sopra 1 px `#555555`, testo `#A0A0A0` |

Margini del contenuto sotto la barra del titolo: 12 sinistra/destra, 8 sopra,
4 sotto; 4 px tra un riquadro e l'altro.

**Tabella dei profili** (`gui_components/profile_list_manager.py`):

| Colonna | Larghezza | Contenuto |
|---|---|---|
| 1 | 34 (adatta al contenuto) | stella preferito (`star.svg` piena gialla / `emptystar.svg` grigia), clic = cambia |
| 2 "Profile" | il resto (355 a 720 px) | icona del gioco 16×16 + nome; icona nota (`note.svg`) a destra se il profilo ha una nota |
| 3 "Backup Info" | adatta al contenuto (216) | `Backups: N \| Last: data ora`, oppure `No backups`; gruppi: `Group (N) \| Last: …`; allineato a destra |
| 4 | 45 fissa | cestino (`trash.svg`) solo sulla riga selezionata |

- Ordine: preferiti prima, poi alfabetico senza maiuscole/minuscole.
- I profili membri di un gruppo non compaiono: compare il gruppo.
- Doppio clic su una riga: apre la cartella dei salvataggi.
- Selezione multipla con Ctrl e Shift (barra rossa a sinistra invece che sotto).
- Restore è attivo anche senza selezione (ripristino da ZIP).
- Il "+" nel pulsante Backup compare solo con almeno 3 profili e passa da
  "Backup" a "Backup All" ([screenshot](ui-3.4/home-backup-all-mode.png)).

## 4. Home: stati

| Stato | Screenshot | Cosa cambia |
|---|---|---|
| Più righe selezionate | [home-multiselect](ui-3.4/home-multiselect.png) | barra rossa a sinistra; Backup salva tutti i selezionati |
| Modalità Backup All | [home-backup-all-mode](ui-3.4/home-backup-all-mode.png) | testo del pulsante, tooltip del "+" |
| Ricerca | [home-search](ui-3.4/home-search.png) | si scrive con la finestra attiva: compare un campo in basso a sinistra e la lista si filtra |
| Lavoro in corso | [home-busy](ui-3.4/home-busy.png), [chiaro](ui-3.4/home-busy-light.png) | tutti i comandi spenti e grigi (anche stelle e icone), serpente nella barra di stato |
| Caricamento sul cloud | [home-cloud-upload](ui-3.4/home-cloud-upload.png) | barra rossa di 4 px in fondo alle righe dei profili caricati; azioni bloccate |
| Lista vuota | [home-empty](ui-3.4/home-empty.png) | riquadro tratteggiato con freccia (raggio 12), "Drop your first game here" 18 pt, "Steam link · Shortcut · Folder", suggerimento in corsivo 9 pt |
| Log aperto | [log-window](ui-3.4/log-window.png) | vedi §17 |

## 5. Menu contestuale e nota del profilo

| | |
|---|---|
| ![menu](ui-3.4/context-menu.png) | ![nota](ui-3.4/home-note-popup.png) |

- Menu con clic destro sulla riga. Varianti:
  [profilo](ui-3.4/context-menu.png) (Edit Profile, Add/Edit Note, Upload to
  Cloud se collegato, Create Backup Shortcut, Playnite Script, Heroic Script),
  [gruppo](ui-3.4/context-menu-group.png) (Edit Group, Ungroup, …),
  [più profili](ui-3.4/context-menu-multi.png) (Create Group (N profiles)),
  [tema chiaro](ui-3.4/context-menu-light.png) (resta scuro).
- Stile del menu: `#2D2D2D`, bordo `#555555`, raggio 6, voci con padding 5×12,
  separatori, senza ombra di sistema, angoli trasparenti.
- La nota del profilo compare passando sopra l'icona nota (anteprima); con
  un clic diventa modificabile. Riquadro scuro semitrasparente con il nome in
  grassetto.

## 6. Editor del profilo

![Editor](ui-3.4/profile-editor.png)

Altri: [senza opzioni del profilo](ui-3.4/profile-editor-plain.png) ·
[tema chiaro](ui-3.4/profile-editor-light.png)

- Si apre **al posto della lista**, dentro la finestra principale (non è un
  dialogo). Le sezioni Actions e General restano sotto ma spente.
- Riquadro "Edit Profile", margini 8/6/8/6, spaziatura 6.
- Riga icona: anteprima 48×48 (bordo 1 px `#555`, raggio 4), "Change Icon…",
  "Reset". Nascosta se le icone sono spente nelle impostazioni.
- Name, Save Path con pulsante cartella.
- "Use profile-specific settings" apre il riquadro **Overrides**: Max backups
  (1–999), Compression (standard/maximum/stored), Max source size (50 MB…5 GB,
  No Limit), Check free disk space; a destra l'illustrazione 104×104.
- "Enable automatic backup" apre il riquadro **Automatic Backup**: Trigger
  (quando il gioco si chiude / quando i file cambiano / a orari fissi),
  intervallo con unità (minuti/ore/giorni) per le due modalità a tempo,
  processo del gioco (casella modificabile + Refresh; quello rilevato è verde),
  "Sync backups online"; a destra l'illustrazione.
- Save (verde) e Cancel in basso a destra.

## 7. Impostazioni e scelta della lingua

![Impostazioni](ui-3.4/settings-panel.png)

Altri: [tema chiaro](ui-3.4/settings-panel-light.png) ·
[scelta della lingua](ui-3.4/settings-language-selector.png)

- Pannello **al posto della lista**, aperto dall'ingranaggio. Riquadro
  "Application Settings", griglia a due colonne (spaziatura 16 orizzontale,
  12 verticale), ogni gruppo margini 8:
  Backup Base Path (tutta la larghezza) · Portable Mode | Maximum Source Size ·
  Maximum Number of Backups (1–99, campo largo 80) | Backup Compression ·
  Space check/update | UI Settings · System Tray | Profile Appearance.
- In basso: pulsante bandiera + codice lingua a sinistra, Exit e Save a destra.
- La bandiera apre la **scelta della lingua** sopra tutta la finestra: riquadri
  190×160, 3 per riga, bandiere disegnate nel codice
  (`gui_components/language_selector.py`), campo di ricerca, "Automatic" con la
  lingua del sistema, lingua attuale con bordo rosso. Nota in basso: la lingua
  cambia al prossimo avvio.
- Non ci sono schede. Il dialogo con le stesse impostazioni si usa solo al
  primo avvio (§17).

## 8. Controller

| | |
|---|---|
| ![Mapping](ui-3.4/controller-panel.png) | ![Shortcuts](ui-3.4/controller-panel-shortcuts.png) |

- Pannello **al posto della lista**, aperto dall'icona controller. Interruttore
  "Enable controller compatibility" (verde `#2D7D46` acceso, grigio `#555555`
  spento), stato del collegamento a destra (rosso "No controller detected").
- [Tema chiaro](ui-3.4/controller-panel-light.png).
- Due schede fatte con pulsanti: **Button Mapping** (ogni tasto A, B, X, Y,
  Start, View/Select, LB, RB, LT+RT con il suo colore e una tendina
  dell'azione; righe fisse "D-pad" e "Hold LT") e **Shortcuts** (scorciatoie
  per profilo). Reset defaults (bordo arancione), Exit, Save.
- **Stati di focus col controller** sulla Home:
  [Actions attivo](ui-3.4/controller-focus-actions.png),
  [General attivo](ui-3.4/controller-focus-general.png). Il riquadro non attivo
  scende al 25% di opacità; i pulsanti del riquadro attivo mostrano il badge
  del tasto (A verde, X blu, Y giallo, St) al posto dell'icona; l'icona
  controller nella barra del titolo ha lo sfondo acceso.
- Dialogo di uscita col controller: [controller-exit-dialog](ui-3.4/controller-exit-dialog.png).
- Colori dei tasti: `CTRL_BADGE_COLOR` in `SaveState_gui.py`.

## 9. Cloud Sync

**Nella 4.0 il pannello principale è diverso** (decisione 21). Gli stati di un
profilo, e quando si dicono:

| Stato | Quando |
|---|---|
| Aggiornato | ogni backup di questo PC che deve stare nel cloud c'è (stesso nome e stessa dimensione) e il cloud non ha niente di più nuovo. **Al minimo dubbio non si dice** |
| Da caricare (2) | quanti backup manderebbe "Carica" |
| Da scaricare (1) | nel cloud ce n'è uno più nuovo del più nuovo di qui, per esempio fatto da un altro PC |
| Caricare 2, scaricare 1 | tutte e due le cose (due PC) |
| Non tutto nel cloud | un backup è solo qui e "Carica" non lo manderebbe: non c'è posto (limite di spazio), oppure è il più nuovo di qui e lo ferma il limite per profilo, perché il cloud è pieno di altri ancora più nuovi |
| Qui e nel cloud | ci sono da entrambe le parti ma il confronto non è certo (vedi sotto) |
| Solo nel cloud / Solo su questo PC | da una parte non c'è nessun backup |
| Su questo PC | non collegato: del cloud non si sa niente |
| Da configurare... | scaricato, ma nessun profilo lo può usare: è un pulsante (vale anche il doppio clic) |
| Nessun backup | cartella vuota |

Il suggerimento del mouse sulla riga dice il perché, una frase per ogni fatto.
Un gruppo è la somma dei suoi membri; è "Aggiornato" solo se lo sono tutti.

**Il confronto lo fa il motore**, con le stesse regole della sincronizzazione
(`ss-cloud/src/sync/compare.rs` conta quello che `plan.rs` farebbe):

- *Limite nel cloud*: i backup vecchi lasciati qui apposta non sono "da caricare".
  Quello **bloccato** invece va sempre nel cloud, anche se è vecchio, e non
  conta nel limite.
- *Limite del profilo*: i backup vecchi cancellati qui e rimasti nel cloud non
  sono "da scaricare". Il suggerimento dice quanti sono; "Scarica" li prende
  comunque, come prima.
- *Stesso nome, altra dimensione*: sono file diversi. "Carica" sostituisce
  quello nel cloud, "Scarica" quello di qui, e il suggerimento lo dice.
- *Non si sa* (mai "Aggiornato"): un backup nel cloud senza data nel nome e
  senza data del server, o con un nome che questo sistema non può usare; una
  cartella che non si riesce a leggere; il server che non ha risposto
  all'ultima richiesta.
- *Limite di spazio del cloud*: ogni riga è contata da sola; caricando molti
  profili insieme possono restarne fuori di più.
- "Più nuovo" segue l'ora scritta nel nome, che è quella del PC che ha fatto il
  backup.

**L'elenco del cloud resta in memoria nel motore** (`ss-service/src/cloud_compare.rs`).
A ogni backup nuovo, anche automatico, la pagina rilegge questo PC e il motore
confronta di nuovo, senza chiedere niente al server. Dopo un invio o una
cancellazione il motore aggiorna l'elenco da solo; se qualcosa è andato storto
lo butta, e fino alla lettura dopo non si dice "Aggiornato". Quello che cambia un
altro PC si vede con "Aggiorna lista" o riaprendo il pannello.

La 3.4, per riferimento:

![Cloud](ui-3.4/cloud-panel.png)

Altri: [tema chiaro](ui-3.4/cloud-panel-light.png) ·
[impostazioni cloud](ui-3.4/cloud-settings.png) ·
[impostazioni cloud, chiaro](ui-3.4/cloud-settings-light.png)

- Pannello **al posto di tutta l'area sotto la barra del titolo** (anche
  Actions e General spariscono). Titolo "Cloud Save Manager" (h2), stato a
  destra ("● Not Connected" rosso), descrizione.
- Riga provider: tendina (min 140 px), pulsante ingranaggio, Connect,
  Disconnect, "Show all backups". Pagine per provider:
  [Google Drive](ui-3.4/cloud-panel.png) ·
  [Network folder (SMB)](ui-3.4/cloud-panel-provider-smb.png) ·
  [FTP](ui-3.4/cloud-panel-provider-ftp.png) ·
  [WebDAV](ui-3.4/cloud-panel-provider-webdav.png) ·
  [Git](ui-3.4/cloud-panel-provider-git.png).
- Tabella "Available Backups": Select (casella), State (icona), Profile (★ per
  i preferiti), Local Status, Cloud Status. Ordinando per State, la 4.0 mette
  prima tutto quello che è in cloud (PC e cloud, poi solo cloud) e per ultimo
  quello che è solo sul PC; la 3.x metteva "solo cloud" in fondo. Una cartella
  vuota sul PC non conta: se il backup è in cloud, è "solo cloud".
- In basso: Refresh List, Upload Selected, Download Selected, "Delete Selected
  from Cloud" (rosso), uscita (`exit.svg`, 32×32).
- **Impostazioni cloud** (ingranaggio della barra del titolo, nel pannello
  Cloud): Connection, Automatic Sync (intervallo), Profile Sync, Backup
  Management, Storage Status (barre di uso), Advanced (limite di banda),
  Storage Limit, Notifications. Cancel e Save.
- Dialoghi di configurazione dei provider:
  [SMB](ui-3.4/cloud-config-smb.png) · [FTP](ui-3.4/cloud-config-ftp.png) ·
  [WebDAV](ui-3.4/cloud-config-webdav.png) · [Git](ui-3.4/cloud-config-git.png)
  (larghezza minima 450–500).

## 10. Ripristino

| | |
|---|---|
| ![Restore](ui-3.4/restore.png) | ![Gruppo](ui-3.4/restore-group.png) |

Altri: [tema chiaro](ui-3.4/restore-light.png) ·
[da ZIP](ui-3.4/restore-from-zip.png)

- Dialogo "Restore Backup for <profilo>", larghezza minima 450.
- L'ultimo backup in alto in grassetto; sotto il separatore "OLDER BACKUPS"
  (testo `#A8A8A8`, linea `#555555`); icona lucchetto per il backup bloccato,
  icona nota per i backup con nota (passando sopra si legge la nota).
- "Load from ZIP…" (bordo blu), "Restore Selected" (verde), Cancel.
- Gruppo: "Restore from Group: <nome>" con l'elenco dei membri da scegliere.
- 4.0, senza un profilo selezionato ("Restore from ZIP"): si apre subito la
  scelta dello ZIP, poi una sola domanda dice di quale gioco è e in quali
  cartelle vanno i salvataggi. Uno ZIP senza manifest, di un altro sistema o
  di un emulatore viene rifiutato e la finestra dice cosa fare.
- 4.0, solo profili xemu: una riga con il disco usato (decisione 12 in §20).

## 11. Gestione backup

![Manage](ui-3.4/manage-backups.png)

Altro: [tema chiaro](ui-3.4/manage-backups-light.png)

- Dialogo "Manage Backups for <profilo>", larghezza minima 550.
- Tabella Backup | Lock. La casella Lock diventa un lucchetto su sfondo blu
  quando il backup è bloccato. Icona nota sulla riga; clic destro per
  aggiungere, cambiare o togliere la nota.
- "Delete All" e "Delete Selected" rossi con cestino, "Close" con la X.

## 12. Steam

![Steam](ui-3.4/steam.png)

Altro: [tema chiaro](ui-3.4/steam-light.png)

- Dialogo "Steam Games Management", minimo 650×400.
- Tabella a 4 colonne: casella (36), nome del gioco (si allarga), Cloud (44,
  icona `steam-cloud-yes/no.svg`, nuvola blu se sconosciuto), AppID (120
  fissa). Testo 11 pt, righe alte almeno 32, linee `rgba(255,255,255,.08)`,
  selezione `rgba(180,40,40,.8)`.
- **La colonna AppID taglia il testo** ("AppID: 4100…") con ID di 7 cifre,
  come quelli dei giochi recenti.
- Refresh Games List, "Configure Selected Profile" (diventa "Configure N
  profiles" con più caselle), Close.

## 13. Nuovo profilo e gruppi

| | |
|---|---|
| ![Nuovo](ui-3.4/new-profile.png) | ![Percorso](ui-3.4/new-profile-path.png) |

- "New Profile": nome, separatore "or", "Select from Minecraft World…", OK
  (verde) e Cancel. Poi la richiesta del percorso
  ([new-profile-path](ui-3.4/new-profile-path.png)).
  [Tema chiaro](ui-3.4/new-profile-light.png).
- Gruppi: [modifica](ui-3.4/group-edit.png) e [creazione](ui-3.4/group-create.png)
  ("Edit/Create Profile Group", minimo 500×550): icona 48×48, nome, elenco dei
  profili con caselle, conteggio verde, "Group Settings (Override)".
  Tema chiaro: [modifica](ui-3.4/group-edit-light.png) ·
  [creazione](ui-3.4/group-create-light.png).

## 14. Drop

![Drop Here](ui-3.4/drop-overlay.png)

- **Overlay "Drop Here"** sopra tutta la finestra mentre si trascina: nero al
  78%, testo bianco 24 pt grassetto al centro, dissolvenza 400 ms.
  [Tema chiaro](ui-3.4/drop-overlay-light.png). Durante la ricerca resta
  visibile con un messaggio ([drop-overlay-busy](ui-3.4/drop-overlay-busy.png)).
- **Scelta del percorso** ("Confirm Save Path"): tendina con i percorsi
  trovati e la pillola verde "saves inside" (o grigia se la cartella sembra
  vuota): [drop-path-choice](ui-3.4/drop-path-choice.png), con punteggi
  [drop-path-choice-scores](ui-3.4/drop-path-choice-scores.png) (i punteggi
  si vedono solo in modalità sviluppatore). Tema chiaro:
  [senza](ui-3.4/drop-path-choice-light.png) ·
  [con punteggi](ui-3.4/drop-path-choice-scores-light.png).
  Negli screenshot la domanda è un testo di prova dello script, in inglese
  anche in DE e RU. Il testo vero è tradotto e su due righe: "These potential
  paths have been found for '{0}'. Select the correct one (sorted by
  probability) or choose manual input:".
- **Conferma del percorso automatico** ("Confirm Automatic Path"): Cancel
  rosso a sinistra, No e Yes (verde) a destra
  ([drop-auto-path-confirm](ui-3.4/drop-auto-path-confirm.png)).
- **Più profili insieme** ("Manage Profiles"): finestra senza bordo con barra
  del titolo nostra, **minimo 750×800** (più alta della finestra principale).
  Schede per gioco (sfondo `#363636`, bordo `#4A4A4A`, raggio 8, cestino
  36×36), "Show scores", barra di avanzamento, Cancel rosso a sinistra, pulsante
  principale a destra che cambia: Start Analysis → Analyzing… → Add N profiles.
  [Prima](ui-3.4/drop-multi-profile-start.png) ·
  [durante](ui-3.4/drop-multi-profile-running.png) ·
  [dopo](ui-3.4/drop-multi-profile-done.png). Tema chiaro:
  [prima](ui-3.4/drop-multi-profile-start-light.png) ·
  [durante](ui-3.4/drop-multi-profile-running-light.png) ·
  [dopo](ui-3.4/drop-multi-profile-done-light.png).

## 15. Emulatori con passi extra

| | |
|---|---|
| ![RetroArch 1](ui-3.4/emu-retroarch-cores.png) | ![RetroArch 2](ui-3.4/emu-retroarch-games.png) |
| ![ares 1](ui-3.4/emu-ares-systems.png) | ![ares 2](ui-3.4/emu-ares-games.png) |
| ![PCSX2](ui-3.4/emu-pcsx2-selection.png) | ![Minecraft](ui-3.4/emu-minecraft-worlds.png) |

- RetroArch e ares: un solo dialogo in due pagine (core o console → giochi),
  Next/Back. PCSX2: scelta dei giochi sulla memory card, "Select all games".
  Minecraft: scelta del mondo.
- Larghezze minime: RetroArch 520, ares 520, scelta giochi 460, Minecraft
  450×350.

## 16. Notifiche

![Pila di notifiche](ui-3.4/notification-stack.png)

Singole: [successo](ui-3.4/notification-1.png) ·
[successo con cloud](ui-3.4/notification-2.png) ·
[errore](ui-3.4/notification-3.png). Tema chiaro:
[pila](ui-3.4/notification-stack-light.png) ·
[1](ui-3.4/notification-1-light.png) · [2](ui-3.4/notification-2-light.png) ·
[3](ui-3.4/notification-3-light.png).

- Finestra senza bordo, sempre in primo piano, non prende il focus
  (`ToolTip`, `WindowDoesNotAcceptFocus`), nell'angolo in basso a destra a
  15 px dal bordo, una sopra l'altra.
- Scheda larga **370**, raggio 16, sfondo `#26272A`, bordo `#3A3C41`, ombra
  (sfocatura 30, spostamento 0/8, nero al 35%); margini 16/12/16/15.
- Riga in alto: icona dell'app 20×20 + "SaveState" (9,5 pt `#A9ACB3`) + "×".
  Contenuto: icona del gioco 42×42 (raggio 10), simbolo verde ✓ o rosso ✕
  20×20, titolo 11,5 pt semibold bianco, messaggio 9,5 pt `#C9CBD1`
  ("Starfall Odyssey · 3 of 5 backups kept"), riga cloud facoltativa (blu
  `#6BB8F5` sincronizzato, arancione `#F0A23B` fallito).
- Tema chiaro (`common/themes.py:1159`): scheda `#FFFFFF`, bordo `#E4E6EB`,
  nome app e messaggio `#5A5D66`, "×" `#9A9DA5`, titolo `#17181C`, cloud
  `#2F6FB3` sincronizzato e `#C77700` fallito.
- Durata 12 s.

## 17. Tray, log, aggiornamenti, conferme, primo avvio

- **Tray**: [menu](ui-3.4/tray-menu.png) con "Show SaveState" ed "Exit".
  Clic sinistro sull'icona mostra la finestra. Con "Minimize to tray on close"
  la X nasconde nel tray.
- **Log**: [log-window](ui-3.4/log-window.png) ·
  [modalità sviluppatore](ui-3.4/log-window-developer-mode.png) ·
  tema chiaro: [normale](ui-3.4/log-window-light.png) ·
  [sviluppatore](ui-3.4/log-window-developer-mode-light.png). Pannello
  "Console Log" agganciato in basso (minimo 150 px di altezza): la lista dei
  profili si accorcia. Righe colorate per livello (avvisi arancioni).
  **Nel tema scuro lo sfondo del testo è bianco** con testo grigio chiaro (si
  legge male). È un difetto: il codice vuole sfondo `#2D2D2D` e testo
  `#F0F0F0` (`SaveState_gui.py:1386`), ma il QSS scuro non ha una regola per
  `QPlainTextEdit` e il colore impostato a mano viene ignorato.
- **Aggiornamenti**: indicatore nella barra del titolo accanto alla versione
  ([disponibile](ui-3.4/update-indicator-available.png): punto verde;
  [in download](ui-3.4/update-indicator-downloading.png): anello verde che gira;
  scaricato: punto ambra). Dialogo "SaveState Update" (minimo 520):
  [disponibile](ui-3.4/update-available.png) ·
  [in download](ui-3.4/update-downloading.png) ·
  [scaricato](ui-3.4/update-downloaded.png) ·
  [aggiornato](ui-3.4/update-up-to-date.png). Versione 3.5 e note di
  rilascio sono inventate per lo screenshot.
- **Conferme** (QMessageBox, testo 11 pt):
  [elimina profilo](ui-3.4/confirm-delete-profile.png) ·
  [Backup All](ui-3.4/confirm-backup-all.png). Tema chiaro:
  [elimina profilo](ui-3.4/confirm-delete-profile-light.png) ·
  [Backup All](ui-3.4/confirm-backup-all-light.png).
- **Primo avvio**: [first-launch-settings](ui-3.4/first-launch-settings.png).
  Dialogo "Application Settings" (minimo 600) con le stesse impostazioni del
  pannello, più il recupero di profili e impostazioni dalla cartella di backup.
  Se l'utente annulla: domanda "Use default settings and continue?".

## 18. Testi tagliati in tedesco e russo

Catturate in tedesco (DE) e russo (RU) la Home e le 21 schermate più piene.
Il tedesco ha le parole più lunghe, il russo le frasi più lunghe. In tutte le
schermate non elencate sotto il testo entra.

| Schermata | DE | RU | Cosa si taglia |
|---|---|---|---|
| Home | [home-de](ui-3.4/home-de.png) · [selezione](ui-3.4/home-selected-de.png) | [home-ru](ui-3.4/home-ru.png) · [selezione](ui-3.4/home-selected-ru.png) | niente. La colonna "Backup Info" si allarga con il testo e "Profile" si stringe |
| Impostazioni | [settings-panel-de](ui-3.4/settings-panel-de.png) | [settings-panel-ru](ui-3.4/settings-panel-ru.png) | **RU**: "Проверять обновления при запуске (GitHub Re…" esce dal riquadro "Место/обновления" |
| Primo avvio | [first-launch-settings-de](ui-3.4/first-launch-settings-de.png) | [first-launch-settings-ru](ui-3.4/first-launch-settings-ru.png) | niente |
| Editor del profilo | [profile-editor-de](ui-3.4/profile-editor-de.png) | [profile-editor-ru](ui-3.4/profile-editor-ru.png) | niente |
| Menu contestuale | [context-menu-de](ui-3.4/context-menu-de.png) | [context-menu-ru](ui-3.4/context-menu-ru.png) | niente (il menu si allarga) |
| Controller | [mapping](ui-3.4/controller-panel-de.png) · [shortcuts](ui-3.4/controller-panel-shortcuts-de.png) | [mapping](ui-3.4/controller-panel-ru.png) · [shortcuts](ui-3.4/controller-panel-shortcuts-ru.png) | niente |
| Cloud | [cloud-panel-de](ui-3.4/cloud-panel-de.png) | [cloud-panel-ru](ui-3.4/cloud-panel-ru.png) | **RU**: intestazioni "Выбрать" e "Состояние" tagliate ai due lati ("ыбрат", "остояни"): le prime due colonne hanno larghezza fissa |
| Impostazioni cloud | [cloud-settings-de](ui-3.4/cloud-settings-de.png) | [cloud-settings-ru](ui-3.4/cloud-settings-ru.png) | niente |
| Ripristino | [restore-de](ui-3.4/restore-de.png) | [restore-ru](ui-3.4/restore-ru.png) | niente |
| Gestione backup | [manage-backups-de](ui-3.4/manage-backups-de.png) | [manage-backups-ru](ui-3.4/manage-backups-ru.png) | niente (le traduzioni usano "Sperr." e "Блок.") |
| Steam | [steam-de](ui-3.4/steam-de.png) | [steam-ru](ui-3.4/steam-ru.png) | **RU**: intestazione "Облако" diventa "Облак". **Tutte le lingue**: "AppID: 4100…" (colonna fissa 120) |
| Nuovo profilo | [new-profile-de](ui-3.4/new-profile-de.png) | [new-profile-ru](ui-3.4/new-profile-ru.png) | niente |
| Gruppi | [modifica](ui-3.4/group-edit-de.png) · [creazione](ui-3.4/group-create-de.png) | [modifica](ui-3.4/group-edit-ru.png) · [creazione](ui-3.4/group-create-ru.png) | niente |
| Scelta del percorso | [drop-path-choice-de](ui-3.4/drop-path-choice-de.png) · [punteggi](ui-3.4/drop-path-choice-scores-de.png) | [drop-path-choice-ru](ui-3.4/drop-path-choice-ru.png) · [punteggi](ui-3.4/drop-path-choice-scores-ru.png) | niente (la domanda in inglese è il testo di prova dello script, vedi §14) |
| Più profili | [prima](ui-3.4/drop-multi-profile-start-de.png) · [durante](ui-3.4/drop-multi-profile-running-de.png) · [dopo](ui-3.4/drop-multi-profile-done-de.png) | [prima](ui-3.4/drop-multi-profile-start-ru.png) · [durante](ui-3.4/drop-multi-profile-running-ru.png) · [dopo](ui-3.4/drop-multi-profile-done-ru.png) | niente |

Note:

- Molte traduzioni russe sono già accorciate per entrare ("Синхр. облака",
  "Макс. копий", "Удерж. LT"). Se nella 4.0 le misure restano uguali, i testi
  accorciati servono ancora: le traduzioni si possono riusare così come sono.
- In Qt un testo che non entra viene tagliato senza "…". In CSS conviene
  `text-overflow: ellipsis` con il testo intero nel tooltip, oppure larghezza
  minima uguale a quella della 3.4 e crescita col testo (vedi §19, domanda 5).
- Cinese e giapponese non sono stati catturati: usano font sostitutivi e testi
  più corti. Da controllare nel prototipo della fase 5.

## 19. Possibili cambiamenti

Tutto quello che non compare qui resta identico alla 3.4. Ogni punto è una
domanda per Matteo; le risposte sono in §20. "Costo" è il lavoro in più nella
fase 5 rispetto a rifare la schermata identica.

**1. Dialoghi dentro la finestra o finestre separate?**
Oggi ogni dialogo (Restore, Manage Backups, Steam, gruppi, scelta del
percorso, più profili, emulatori, conferme) è una finestra di Windows a parte,
con la barra del titolo di sistema.
Motivo: in Tauri ogni finestra in più è una WebView2 in più (la prima costa
380–420 ms, vedi `03-piano-migrazione.md` §7.1) e una pagina React separata
che deve ricevere i dati da Rust. Un dialogo disegnato dentro la finestra
principale, con lo sfondo scurito dietro, si apre subito, ha lo stesso stile
e condivide i dati. Contro: non si può spostare fuori dalla finestra; il
dialogo "più profili" (minimo 750×800) deve stare dentro 720×600 e quindi
scorre. Le notifiche restano finestre separate in ogni caso.
Costo: minore dentro la finestra; finestre separate richiedono anche una
barra del titolo nostra per non avere quella di Windows diversa dal resto.
Screenshot: [restore](ui-3.4/restore.png), [steam](ui-3.4/steam.png),
[drop-multi-profile-start](ui-3.4/drop-multi-profile-start.png).

**2. Ricordare posizione e dimensione della finestra?**
Oggi la finestra si apre sempre a x=650, y=250, 720×600, anche se l'utente
l'aveva spostata o allargata.
Motivo: comodità; Tauri ha un plugin ufficiale (`window-state`).
Costo: piccolo. Serve un controllo: se lo schermo salvato non c'è più, si
torna al centro.
Screenshot: [home](ui-3.4/home.png).

**3. Tema chiaro: barra del titolo e menu contestuale.**
Oggi nel tema chiaro la barra del titolo (`#0D0D0D`) e il menu del clic
destro (`#2D2D2D`) restano scuri, perché i loro colori sono scritti nel codice
e non nel tema.
Motivo: probabilmente non voluto; con le variabili CSS seguirebbero il tema
senza lavoro.
Costo: nessuno (anzi, tenerli scuri è un'eccezione da scrivere).
Screenshot: [home-light](ui-3.4/home-light.png),
[context-menu-light](ui-3.4/context-menu-light.png).

**4. Icone standard di Qt da ridisegnare.**
Minimizza, chiudi, cartella, cestino, "chiudi" di Manage Backups, "Load from
ZIP" e "ricarica" sono icone di Qt/Windows: in un browser non esistono.
Motivo: vanno rifatte comunque. Domanda: SVG nostri nello stile di quelli in
`icons/` (linea, `currentColor`), o copie il più possibile simili a quelle di
oggi?
Costo: piccolo in tutti e due i casi (circa 8 icone).
Screenshot: [manage-backups](ui-3.4/manage-backups.png),
[settings-panel](ui-3.4/settings-panel.png).

**5. Testi tagliati.**
Vedi §18: tre intestazioni russe, una casella russa e la colonna AppID in
tutte le lingue.
Motivo: correggerli costa poco. Proposta: dove oggi il testo si taglia, la
colonna o il riquadro cresce col testo; in inglese tutto resta identico.
Costo: piccolo.
Screenshot: [steam](ui-3.4/steam.png), [cloud-panel-ru](ui-3.4/cloud-panel-ru.png),
[settings-panel-ru](ui-3.4/settings-panel-ru.png).

**6. Sfondo del log nel tema scuro.**
Oggi è bianco con testo grigio chiaro, quindi si legge male. Il codice voleva
`#2D2D2D` con testo `#F0F0F0` (§17): è un difetto della 3.4.
Motivo: si legge meglio ed era l'intenzione originale.
Costo: nessuno.
Screenshot: [log-window](ui-3.4/log-window.png).

**7. Ricerca con Ctrl+F.**
Oggi la ricerca parte scrivendo con la finestra attiva; non c'è un pulsante,
quindi chi non lo sa non la trova.
Proposta: tenere tutto com'è e aggiungere solo la scorciatoia `Ctrl+F` (e
`Esc` per chiudere). La Home non cambia.
Costo: piccolo.
Screenshot: [home-search](ui-3.4/home-search.png).

**8. Rosso dei titoli dei riquadri.**
`#A10808` su `#2D2D2D` ha contrasto 1,67:1. Per un testo di quella misura le
linee guida (WCAG) chiedono 4,5:1: con poca luce o su schermi spenti i titoli
si leggono male.
Motivo: leggibilità. Contro: cambia l'aspetto della Home, che deve restare
identica.
Costo: nessuno (è un valore nel tema).
Screenshot: [home](ui-3.4/home.png).

Non proposti: barra laterale o griglia con copertine (la Home resta
identica); barra del titolo di Windows al posto della nostra; schede nelle
impostazioni (la griglia di oggi entra in una
schermata); pannello Cloud rifatto (identico, ma con i colori nel tema invece
dei 47 `setStyleSheet` di oggi).

## 20. Decisioni di Matteo

Risposte del 2026-12-12 alle domande di §19. Tutto il resto resta identico
alla 3.4.

| # | Domanda | Decisione |
|---|---|---|
| 1 | Dialoghi | **Dentro la finestra principale**, con lo sfondo scurito. Contenuto e misure dei dialoghi restano quelli di oggi; "più profili" scorre dentro 720×600. Le notifiche restano finestre separate |
| 2 | Posizione e dimensione | **Si ricordano** dall'ultima chiusura; se lo schermo salvato non c'è più, la finestra si apre al centro. Minimo sempre 720×600 |
| 3 | Tema chiaro | Barra del titolo e menu contestuale **seguono il tema chiaro**. L'accento indaco del tema chiaro resta |
| 4 | Icone di sistema | **SVG nostri** nello stile di `icons/`, con `currentColor` |
| 5 | Testi tagliati | **Si allarga solo dove oggi taglia** (§18: colonne Cloud e Steam, AppID, casella delle impostazioni). In inglese le misure restano identiche |
| 6 | Log nel tema scuro | **Sfondo `#2D2D2D`, testo `#F0F0F0`**, come voleva il codice. Nel tema chiaro resta bianco |
| 7 | Ricerca | Si aggiunge **`Ctrl+F`** (apre la ricerca) ed `Esc` (la chiude). Scrivere direttamente funziona come oggi; la Home non cambia |
| 8 | Rosso dei titoli | Resta `#A10808`: la Home resta identica. **Sostituita dalla 15** |

Risposte del 2026-12-22, su punti rimasti aperti nel README della GUI
("Rifiniture"):

| # | Domanda | Decisione |
|---|---|---|
| 9 | Backup automatico, cartella dei salvataggi sparita | **Una notifica sola**, con il nome del profilo. Non si ripete a ogni controllo né a ogni avvio; può tornare solo se la cartella torna e poi sparisce di nuovo |
| 10 | DuckStation, due memory card dello stesso gioco | **Stesso profilo.** Un profilo già fatto con una sola card tiene nome, impostazioni e backup |
| 11 | shadPS4 e RPCS3, due utenti con lo stesso gioco | **Si distinguono** con il nome dell'utente, se è scritto in chiaro, altrimenti "utente 1", "utente 2". Con un utente solo i nomi non cambiano |
| 12 | xemu, ripristino | **Finestra Ripristina normale** (niente finestra speciale, niente disegni) con una riga: quale disco si usa e di tenere xemu chiuso. Se il disco manca o non si può usare, lo dice prima |
| 13 | Nomi dei profili degli emulatori | **Restano come sono** nella 4.0 ("yuzu - Zelda (Cartella Yuzu)") |

Risposte del 2026-12-24, dopo la revisione di tutte le schermate della 4.0:

| # | Domanda | Decisione |
|---|---|---|
| 14 | "Identica alla 3.4" | **Regola tolta.** Serviva a non cambiare la grafica mentre si riscriveva il programma; ora la grafica si può migliorare |
| 15 | Titoli dei riquadri nel tema scuro | **Testo chiaro con un segno rosso davanti** (`--group-title`, `--group-mark`): il rosso `#A10808` sul grigio aveva contrasto 1,67. Nel tema chiaro restano indaco, con lo stesso segno. Più visibili anche Riduci a icona e Chiudi |
| 16 | Conferme che eliminano | **"Elimina" rosso e "Annulla"** al posto di "Sì" verde e "No". Tastiera e controller partono da "Annulla". Le altre conferme restano verdi |
| 17 | Ripristina senza selezione | Resta acceso, di proposito: serve a ripristinare uno ZIP quando si perde la configurazione. Senza selezione si chiama **"Ripristina da ZIP"**. Fatto il 2026-12-24: rimette i salvataggi nelle cartelle scritte nello ZIP |
| 18 | Home senza profili | Disegno, che cosa si può trascinare, e che cosa fare se non c'è niente da trascinare |
| 19 | "Effetto globale di trascinamento" | **Tolta dalle impostazioni**: nella 4.0 non c'è |
| 20 | Impostazioni, dell'applicazione e del cloud | **Rifatte, senza allargare la finestra**: sezioni a sinistra, una riga per opzione a destra con interruttore e spiegazione visibile (prima era nei suggerimenti del mouse). La parte destra scorre: c'è posto per opzioni nuove. Un numero (ore, GB, copie) si vede solo se la sua opzione è accesa. "Modifiche non salvate" in basso. Con il controller LB e RB cambiano sezione. Il primo avvio usa le stesse righe, senza "Accorcia i percorsi" |
| 21 | Pannello Cloud | **Rifatto**, nello stile delle impostazioni (20). In una riga: servizio, stato del collegamento, dove vanno i backup, azioni. "Disconnetti" lascia l'accesso salvato, "Esci dall'account..." lo cancella, e la riga dice se c'è un accesso salvato. L'unico ingranaggio è quello della barra del titolo (impostazioni cloud); il servizio si imposta con "Configura...". Ogni profilo ha **uno stato in parole** e i numeri dei backup in grigio. Carica, Scarica ed Elimina si vedono solo con qualcosa di selezionato, con quanti; la lista non si sposta. Un clic spunta o toglie una riga; Shift+clic spunta tutte quelle dall'ultima cliccata, come nella Home, e lascia le altre già spuntate. **"Aggiornato" si scrive solo quando il motore lo può provare** (dal 2026-12-24, vedi §9): confronta nome e dimensione di ogni backup con le regole della sincronizzazione, e nel dubbio dice "Qui e nel cloud" |
| 22 | Finestre dei servizi (cartella di rete, FTP, WebDAV, Git) | **Rifatte**, con le righe delle impostazioni (20). Prima l'indirizzo, l'utente e la password; quello che si tocca di rado sta chiuso sotto "Opzioni avanzate" e si apre da solo se è già stato cambiato. Un'opzione che dipende da un'altra si vede solo quando serve: il certificato con FTPS o con un indirizzo `https://`, push e pull di Git con un server. Spento il controllo del certificato, o con `http://`, la riga dice in arancione che cosa si perde; FTP senza cifratura lo dice in grigio, perché è il caso normale in casa. **"Prova connessione" ha un posto fisso** per la risposta e la finestra non cambia altezza: scorrono le righe, i pulsanti si vedono sempre. Un campo che manca è segnato sul campo stesso, senza un'altra finestra sopra |
| 23 | Home, colonna "Info backup" | **Quanti e da quando**: "5 backup · 2 ore fa", con la data e l'ora esatte nel suggerimento del mouse. Il numero è grigio, l'età no. "Proprio ora", minuti, ore (fino a 24), ieri, giorni; oltre 30 giorni, o nel futuro (orologio cambiato), la data. Le parole sono quelle di `Intl.RelativeTimeFormat` nella lingua del programma; si aggiornano ogni minuto senza chiedere niente al motore. La colonna ha il posto del testo più lungo possibile, quindi non si muove; il resto va al nome. Ripristina e Gestisci backup tengono la data. |
| 24 | Righe dei backup in Ripristina e Gestisci backup; "Annulla" nelle impostazioni; limite dei backup nel cloud | **Data e ora, nota, dimensione**: il nome sta già nel titolo e non si ripete in ogni riga; il nome del file è nel suggerimento del mouse (un profilo rinominato ha file con un altro nome). La nota si legge nella riga, in grigio, e finisce con i puntini se è lunga: data e dimensione non si tagliano mai. In Ripristina il lucchetto sta prima della dimensione, così le date sono in colonna. Niente età ("2 ore fa"): nella riga c'è già abbastanza. La domanda prima di eliminare dice profilo, data e ora. **"Annulla" al posto di "Esci"** nelle impostazioni dell'applicazione e del controller: lascia senza salvare, non chiude il programma. "Esci" resta nel menu dell'icona vicino all'orologio, che chiude davvero. **"Limita i backup per profilo" del cloud** dice che i più vecchi si eliminano dal cloud e non da questo PC, e che i bloccati restano |
| 25 | Temi, e il tema OLED | **Scuro e Chiaro restano identici**, con le loro icone. **OLED** è nuovo: nero vero (`#000000`) ovunque, niente pannelli grigi; la profondità la danno linee sottili e un po' di luce. Il rosso è di SaveState, per i segni e per la riga selezionata (una linea accesa sotto la riga); il verde conferma, il rosso scuro elimina. Il campo in cui si scrive si accende di bianco, perché il rosso accanto a un errore direbbe "sbagliato". Tutte le icone sono a linee; restano com'erano quelle dei giochi e i colori dei pulsanti del controller. Si sceglie in **Impostazioni, "Temi"**: una scheda per tema con una piccola Home nei suoi colori. Un clic lo mostra subito su tutta la finestra, **Salva lo tiene**, Annulla o qualunque altra uscita lo toglie. **Sole e luna cambiano lato**, scuro o chiaro, e ogni lato ricorda il suo tema: OLED, Chiaro, di nuovo OLED. Un tema è un file di dati, mai CSS: formato in [12-temi.md](12-temi.md) |
| 26 | Temi dell'utente: importa, esporta, elimina, editor | **Chiunque può fare un tema e darlo a un amico**, senza codice. Nella sezione "Temi" scorrono solo le schede; sotto, sempre in vista, le azioni sul tema scelto (Modifica, Esporta, Elimina) e "Crea tema..." e "Importa...". I nostri non si modificano né si eliminano: si copiano. **I file cambiano subito, quale tema si usa aspetta Salva**, ed è scritto sotto il nome ("In uso" o "Solo in prova"). L'editor prende il posto delle impostazioni: parole comuni al posto dei nomi tecnici, un quadratino che apre tre cursori, i pezzi veri del programma accanto, ogni cambiamento subito su tutta la finestra. Un avviso accanto al colore dice che cosa si leggerà male, senza bloccare. **Un tema illeggibile non intrappola nessuno**: comandi dell'editor e domande tornano ai colori semplici e in basso c'è sempre "Torna a ...". Domande con i pulsanti di sempre: verde conferma, rosso elimina o sostituisce. Dettagli in [12-temi.md](12-temi.md) |

## 21. Cose a cui stare attenti in React

**Finestra senza bordo.** `decorations: false` in `tauri.conf.json`, minimo
720×600, niente massimizza. La barra del titolo usa `data-tauri-drag-region`
(tranne i pulsanti). Il ridimensionamento dall'angolo in basso a destra va
fatto a mano con `startResizeDragging`. Su Windows 10 controllare ombra e
bordo di una finestra senza decorazioni. La finestra parte nascosta e si
mostra dopo il primo disegno (`07-tauri-e-velocita.md` §3, punto 7).

**Drop nativo e overlay.** Scelta tra gestore nativo di Tauri e gestore
ibrido HTML5 + percorsi da WebView2: vedi `03-piano-migrazione.md` §7.1 (si
decide dopo la prova Linux). In tutti e due i casi:

- l'overlay "Drop Here" si mostra all'entrata e si nasconde all'uscita o al
  drop, con la dissolvenza di 400 ms. La 3.x aveva un problema di sfarfallio
  (uscita ricevuta quando il mouse passava sopra un widget figlio): con
  l'HTML5 succede uguale con `dragleave` sui figli, quindi l'overlay va
  messo sopra tutto con `pointer-events` gestiti, oppure si contano entrate
  e uscite;
- l'ordine dei file non è garantito;
- durante la ricerca l'overlay resta con il messaggio
  ([drop-overlay-busy](ui-3.4/drop-overlay-busy.png)).

**Controller.** Gli eventi arrivano da Rust (`ss-controller`). Serve un gestore del
focus nostro: la navigazione col D-pad tra righe e pulsanti, il riquadro non
attivo al 25% di opacità, i badge dei tasti al posto delle icone, i badge
anche nei dialoghi, e il focus che passa al dialogo aperto e torna dopo. Il
focus del browser (`Tab`) e quello del controller devono restare separati.
Sullo Steam Deck in modalità gioco la finestra è a schermo intero: da provare
nella fase 5.

**Tray.** Plugin tray di Tauri: menu con "Show SaveState" ed "Exit"; clic
sinistro mostra la finestra; la X nasconde se l'opzione è accesa (provato
nella fase 0).

**Notifiche.** Finestra Tauri separata senza bordo, trasparente, sempre in
primo piano, senza focus, non nella barra delle applicazioni; scheda di 370
px, 12 s, più notifiche impilate dal basso a 15 px dal bordo. Le crea solo
l'istanza principale (le altre le chiedono via istanza singola). **Creare
la finestra solo da un comando `async`**: un comando sincrono blocca la
pagina (fase 0). Su Linux Wayland le finestre non si possono posizionare:
lì si usa la notifica di sistema (`02-architettura-rust.md` §7.4). Da
verificare: che non rubi il focus a un gioco a schermo intero.

**Misure e font.** Tutti i pt di Qt diventano px (§2.1). Font
`'Segoe UI'` su Windows; su Linux serve un sostituto di larghezza simile,
altrimenti i testi di §18 si tagliano in altri posti. Font cinesi e
giapponesi come oggi (`apply_font_fallbacks`).

**Scrollbar.** WebView2 accetta `::-webkit-scrollbar`: 14 px, maniglia con
bordo rosso (§2.3), niente frecce. WebKitGTK su Linux la accetta in parte:
controllare.

**Tabella della Home.** La barra rossa di selezione cambia posto (sotto con
una riga, a sinistra con più righe) e la barra di caricamento cloud è in fondo
alla riga: si fa con un bordo o uno pseudo-elemento, non con lo sfondo. La
colonna "Backup Info" si adatta al testo più lungo (vedi DE). Con 1000 profili
serve una lista virtuale per restare sotto i 16 ms (obiettivo in
`07-tauri-e-velocita.md` §4).

**Icone.** Gli SVG di `icons/` diventano componenti React; quelli con
`currentColor` prendono il colore dal CSS. Le icone dei giochi arrivano dal
protocollo `asset:`, non in base64 (`07-tauri-e-velocita.md` §3, punto 6).

**Colori.** Un file di variabili CSS per tema con i valori di §2.3; nessun
colore scritto dentro i componenti (oggi sono 225 `setStyleSheet`).

**Traduzioni.** Le chiavi di oggi (testo inglese) si possono riusare con
`i18next`. Attenzione ai testi con `{0}` e agli a capo (`\n`), come nella
domanda della scelta del percorso.
