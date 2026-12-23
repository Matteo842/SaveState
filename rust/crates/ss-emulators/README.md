# ss-emulators

**Cosa fa:** gli emulatori. Dice se un file trascinato è un emulatore (e
quale), trova dove l'emulatore tiene i suoi dati e fa l'elenco dei giochi
con la cartella dei salvataggi di ognuno.

- **Riconoscimento di tutti i 32 emulatori della 3.x** e dei 56 "noti ma
  non supportati" (suyu, sudachi, Ryubing, ...): stesse parole chiave,
  stesso ordine, stesse regole della 3.x (`emulator_manager.py`). Sono
  scelte di Matteo e restano identiche: Lichii ed Eglantine prima di Eden,
  Azahar controllato per primo, `launcher.exe` di KytyPS5 solo con
  `kyty_emulator.exe` accanto.
- **Giochi e salvataggi: per ora la famiglia yuzu** (yuzu, Citron, Eden,
  Eglantine, Lichii), **shadPS4** (PS4), **KytyPS5** (PS5), **PPSSPP**
  (PSP), **RPCS3** (PS3), **Vita3K** (PS Vita), **Ryujinx** (Switch),
  la famiglia **Citra** (Citra, Azahar: 3DS), **Dolphin** (GameCube e
  Wii), **Cemu** (Wii U), **mGBA** (GBA, Game Boy), **SameBoy** (Game
  Boy), **Snes9x** (SNES), **PCSX2** (PS2), **xemu** (Xbox),
  **DuckStation** (PS1), la famiglia **Xenia** (Xenia, Xenia Canary:
  Xbox 360), **gopher64** (Nintendo 64), **Mednafen** con la sua finestra
  **Mednaffe** (molte console: PS1, Saturn, PC Engine, Game Boy, GBA,
  NES, SNES, Mega Drive, ...), **DeSmuME** (Nintendo DS), **xbased**
  (Xbox), **ares** (molte console: NES, SNES, Game Boy, GBA, Nintendo
  64, Mega Drive, PlayStation, PC Engine, ...), **RetroArch** (tutti i
  core), **Flycast** (Dreamcast, Naomi, Atomiswave), **Ymir** (Sega
  Saturn) e **melonDS** (Nintendo DS): tutti i 32 emulatori della 3.x.
  `EmulatorScan::NotPorted` resta solo per una chiave che non è
  nell'elenco.
- Nomi dei giochi Switch dal database dei titoli (24.742 titoli, convertiti
  dalla 3.x) o dal file `control.nacp`; PS4 dal database PS4 (2.915
  titoli); PS5 dal `param.json` del gioco installato o dal `param.bin` del
  salvataggio; PSP, PS3 e Vita dal `PARAM.SFO` (del salvataggio o, per
  Vita, del gioco installato); Ryujinx dal suo `metadata.json`, poi dal
  database Switch; 3DS dal database 3DS (3.512 titoli, convertiti dalla
  3.x); GameCube dal nome del file `.gci` o dal `banner.bin`, Wii dal
  banner del salvataggio; Wii U dal `meta.xml` del gioco o dall'elenco
  giochi di Cemu (`title_list_cache.xml`). Dolphin e Cemu non hanno
  database dei titoli nella 3.x (nessun `.pkl` da convertire). mGBA,
  SameBoy, Snes9x e DuckStation: dal nome del file, pulito come la 3.x
  (nessun `.pkl`). PS2 dall'`icon.sys` del salvataggio sulla memory card
  (letta con `ss-ps2mc`); Xbox (xemu e xbased) dal `TitleMeta.xbx` che il
  gioco scrive accanto ai suoi salvataggi, poi dalla piccola tabella della
  3.x, poi `Unknown (<id>)` (tutto in `ss-xemu`). Xbox 360 dal database Xbox 360 (2.722 titoli,
  convertiti dalla 3.x), poi dal file di intestazione del salvataggio
  (Xenia Canary ci scrive il nome del gioco). Nintendo 64 (gopher64): il
  nome che gopher64 mette nel file (quello scritto nella ROM, in
  maiuscolo), senza il codice della ROM. Mednafen: dal nome del file della
  ROM, pulito come la 3.x, senza il codice che Mednafen aggiunge.
  DeSmuME: dal nome del file della ROM, pulito come per mGBA e Snes9x.
  ares: dal nome del file della ROM, pulito come la 3.x. RetroArch: dal
  nome del file della ROM senza l'elenco delle lingue (come la 3.x);
  giochi PS2 dalla memory card come per PCSX2. Flycast: dalla descrizione
  che il gioco scrive nel suo salvataggio sulla VMU (quella che mostra il
  Dreamcast), o dal nome del file della ROM pulito come la 3.x. Ymir: dal
  nome del salvataggio nella RAM di backup (`SEGARALLY_0` → `Sega Rally
  Championship` con la tabellina della 3.x, altrimenti `SONIC_JAM` →
  `Sonic Jam`). melonDS: dal nome del file della ROM, pulito come per
  DeSmuME.

**Stato:** fase 3. Confrontato con la 3.x su 224 situazioni inventate (vedi
"Test"). Usato dalla GUI tramite `ss-service` (`src/emulators.rs`).

**Dipende da:** `ss-sources` (il tratto `EmulatorProbe`, `Environ`/`Os`,
il lettore dei `.lnk`), `ss-model` (`EmulatorSave`), `ss-ps2mc` (le
cartelle sulle memory card PS2), `ss-xemu` (i titoli sul disco xemu),
`ss-saturn-bup` (i salvataggi nelle RAM di backup del Saturn di Ymir),
`serde_json`, `zip` e `flate2` (solo per le fixture: card e dischi di
prova compressi), `encoding_rs` (nomi giapponesi dei banner GameCube), su
Windows `winreg` (vedi sotto). Nei test: `tempfile`.

**Non fa:** non crea profili e non mostra finestre (lo fa la GUI con
`ss-service`). Il registro di Windows lo legge solo
`EmuContext::from_process` (tre valori: la cartella `User` di Dolphin,
`LocalUserConfig`, la cartella Documenti vera) e solo se `APPDATA` è
quella vera dell'utente: con `APPDATA` finto (la sandbox della GUI) il
registro non si legge, così si vedono solo le cartelle finte. I valori
passano nelle variabili del contesto (`registry:HKCU\...`), quindi test e
fixture usano i loro.

**Elenco in due pagine:** `list_page` dice a quale parte dell'elenco
appartiene un gioco: il core per RetroArch, la console per ares (3.x
`retroarch_dialog.py`, `ares_dialog.py`). Gli altri emulatori hanno un
elenco solo. Il nome del profilo non cambia.

## Come è fatto: una cassetta degli attrezzi + un file per famiglia

Regola di Matteo: quello che tutti gli emulatori ripetono si scrive **una
volta sola** in `src/toolbox/`; ogni emulatore dice solo cosa ha di
speciale. Una famiglia di fork sta in **un solo file** e le differenze tra
i fork sono dati (elenchi di cartelle, nomi), non codice copiato.

**Nel log:** ogni emulatore dice quali cartelle guarda, se esistono, quanti
salvataggi hanno dato, quale file di impostazioni ne ha spostata una e che
cosa è rimasto fuori e perché. Un emulatore nuovo usa `toolbox::notes`.

| File | Contenuto |
|---|---|
| `src/lib.rs` | tipi comuni: `EmuContext` (sistema e variabili), `EmulatorAdapter` (il contratto di ogni emulatore), `EmulatorScan`, `EmulatorGame` |
| `src/registry.rs` | i 32 emulatori della 3.x in ordine, i 56 non supportati, le due regole di riconoscimento della 3.x |
| `src/probe.rs` | `Emulators`: implementa `EmulatorProbe` di `ss-sources` e `find_profiles` |
| `src/list.rs` | l'elenco che vede l'utente, uguale per tutti: una riga per gioco e utente, le cartelle tra cui scegliere (`Place`), mai due righe con lo stesso testo |
| `src/yuzu.rs` | yuzu e tutti i fork: la tabella `MEMBERS` (cartelle di ognuno) e la ricerca |
| `src/shadps4.rs` | shadPS4 (PS4): cartella `user`, i due schemi delle cartelle, impostazioni `config.toml`/`config.json` |
| `src/kyty.rs` | KytyPS5 (PS5): `_SaveData`, `Kyty.ini`, `param.json`, `param.bin` |
| `src/ppsspp.rs` | PPSSPP (PSP): `memstick`, `installed.txt`, Documenti |
| `src/rpcs3.rs` | RPCS3 (PS3): `dev_hdd0`, `vfs.yml`, utenti PS3 |
| `src/vita3k.rs` | Vita3K (PS Vita): `portable/fs`, `config.yml` (`pref-path`), `ux0` |
| `src/ryujinx.rs` | Ryujinx (Switch): cartella `portable`, `bis/user/save`, indice `imkvdb.arc`, `metadata.json` |
| `src/citra.rs` | Citra e Azahar (3DS): la tabella `MEMBERS` (cartelle di ognuno), `user` portatile, `sdmc`, `qt-config.ini` |
| `src/dolphin.rs` | Dolphin (GameCube, Wii): cartelle `User`, registro, `Dolphin.ini`, memory card `.gci`, banner, savestate |
| `src/cemu.rs` | Cemu (Wii U): `portable`, `settings.xml`, `mlc01`, account e `common`, `meta.xml`, `title_list_cache.xml` |
| `src/mgba.rs` | mGBA (GBA, Game Boy): `portable.ini`, `config.ini` (`savegamePath`, `lastDirectory`), ROM recenti di `qt.ini` |
| `src/sameboy.rs` | SameBoy (Game Boy): `prefs.bin`, cartelle accanto alle ROM, le cartelle provate dalla 3.x |
| `src/snes9x.rs` | Snes9x (SNES): `snes9x.conf` (`Dir:SRAM`, `SRAMDirectory`, `LastDirectory`), `Saves` |
| `src/pcsx2.rs` | PCSX2 (PS2): cartella dati (`portable.ini`, Documenti, `~/.config`), `PCSX2.ini` (`MemoryCards`, slot), una cartella di una card = un gioco |
| `src/xemu.rs` | xemu (Xbox): `xemu.toml` (`[sys.files] hdd_path`), un titolo del disco = un gioco |
| `src/duckstation.rs` | DuckStation (PS1): cartella dati (`portable.txt`, `%LOCALAPPDATA%`, Documenti, Linux), `settings.ini` (`[MemoryCards]`), le card `.mcd` di un gioco = un gioco |
| `src/xenia.rs` | Xenia e Xenia Canary (Xbox 360): la tabella `VARIANTS` (file delle impostazioni di ognuno), cartella dati (`portable.txt`, Documenti, `~/.local/share`), `[Storage] content_root`, profili Xbox, `Headers` |
| `src/gopher64.rs` | gopher64 (Nintendo 64): cartella dati (`portable.txt`, `%APPDATA%`, `~/.local/share`, Flatpak), tutti i file `<nome>-<codice>.eep/.sra/.fla/.mpk/.img/.romsave` di una ROM = un gioco |
| `src/desmume.rs` | DeSmuME (Nintendo DS): cartella dei salvataggi da `desmume.ini` accanto all'exe (`[PathSettings] Battery`, UTF-16), `~/.config/desmume`, Flatpak, macOS `Application Support/DeSmuME/<versione>/Battery`; ogni `<ROM>.dsv` = un gioco |
| `src/xbased.rs` | xbased (Xbox): cartella dati (accanto all'exe, `%APPDATA%\xbased`, Linux `portable.txt` o `~/.local/share/xbased`), `hdd=` di `xbased.ini` (o `XBASED_CONFIG`), ogni cartella `<hdd>/Partition1/UDATA/<title id>` = un gioco |
| `src/ares.rs` | ares (molte console): `settings.bml` (accanto all'eseguibile, `%LOCALAPPDATA%\ares`, `~/.local/share/ares`, Flatpak, macOS), `Paths/Saves`, tutti i file `<cartella dei salvataggi><sistema>/<ROM>.<tipo>` di un gioco = un gioco; senza cartella dei salvataggi `SavesNextToRoms` |
| `src/retroarch.rs` | RetroArch (tutti i core): `retroarch.cfg` (accanto all'eseguibile, `%APPDATA%`, `~/.config/retroarch`, Flatpak, Snap, macOS) letto come RetroArch, `savefile_directory`/`savestate_directory`/`system_directory` con `:` e `~`, cartelle per core e per cartella del gioco, tutti i file di una ROM in un core (salvataggi e savestate) = un gioco, memory card PS2, VMU Flycast; `savefiles_in_content_dir` = `SavesNextToRoms`; nome del profilo `<core> - <gioco>` (`profile_prefix`) |
| `src/flycast.rs` | Flycast (Dreamcast, Naomi, Atomiswave): cartelle di Flycast (accanto all'eseguibile e `data` su Windows, `~/.config/flycast` e `~/.local/share/flycast`, Flatpak, macOS), `emu.cfg` (`Dreamcast.VMUPath`, `Dreamcast.SavePath`), VMU per gioco, VMU condivise (`vmu_save`), salvataggi arcade `<ROM>.nvmem`/`.eeprom`/...: tutti i file di una ROM = un gioco |
| `src/ymir.rs` | Ymir (Sega Saturn): cartella del profilo (`Ymir.toml` accanto all'eseguibile, `%APPDATA%\StrikerX3\Ymir`, `~/.local/share/StrikerX3/Ymir`, Flatpak, macOS), `Ymir.toml` (`PathOverrides`, `InternalBackupRAMImagePath`, `[Cartridge.BackupRAM] ImagePath`), ogni RAM di backup (`bup-int.bin`, `bup-ext-*.bin`, quelle per gioco): un salvataggio = un gioco; salvataggi esportati e di altri emulatori come file normali |
| `src/melonds.rs` | melonDS (Nintendo DS): `melonDS.toml` (o il vecchio `melonDS.ini`) in `portable` accanto all'eseguibile, accanto all'eseguibile, `%LOCALAPPDATA%\melonDS\melonDS`, `~/.config/melonDS`, Flatpak, macOS; `SaveFilePath` (solo quella cartella), altrimenti il `.sav` di ogni ROM recente e i `.sav` dell'ultima cartella delle ROM; niente trovato = `SavesNextToRoms` |
| `src/mednafen.rs` | Mednafen e Mednaffe (molte console; una famiglia, differenze in `MEDNAFEN`/`MEDNAFFE`): cartella base (`MEDNAFEN_HOME`, `~/.mednafen`, cartella dell'exe), `mednafen.cfg` / `mednafen-09x.cfg` e file di override (`filesys.path_sav`), tutti i file `<ROM>.<codice>.<tipo>` di un gioco = un gioco |
| `src/toolbox/notes.rs` | le righe del log: cartelle guardate (c'è o non c'è, quanti salvataggi), impostazioni che le spostano, che cosa è rimasto fuori |
| `src/toolbox/places.rs` | dove stanno i dati: cartella portatile, `%APPDATA%`, cartelle XDG, Flatpak, macOS |
| `src/toolbox/qt_ini.rs` | file di configurazione Qt (`qt-config.ini`) letti come li scrive Qt |
| `src/toolbox/bml.rs` | file BML come li scrive nall (`settings.bml` di ares) |
| `src/toolbox/ini.rs` | file INI semplici come li scrive Dolphin (`Dolphin.ini`) |
| `src/toolbox/xml.rs` | piccoli file XML (`settings.xml` di Cemu, `meta.xml` Wii U) |
| `src/toolbox/win_registry.rs` | i valori del registro di Windows che servono agli emulatori |
| `src/toolbox/saves.rs` | elenco delle cartelle di salvataggio (ordinate, id controllati), file per estensione, ricerca nelle sottocartelle con un limite |
| `src/toolbox/vmu.rs` | VMU del Dreamcast (immagini da 128 KB): i file sulla VMU e la descrizione scritta dal gioco |
| `src/toolbox/rom_saves.rs` | emulatori con un file di salvataggio per gioco col nome della ROM (mGBA, SameBoy, Snes9x, DeSmuME, melonDS; gopher64 con più file per gioco); due nomi puliti uguali tengono il nome intero della ROM |
| `src/toolbox/rom_folder.rs` | la cartella delle ROM scelta dall'utente: letta con limiti fissi (2 livelli di sottocartelle, 20.000 voci, niente collegamenti, niente cartelle nascoste o di sistema) e i salvataggi che ogni emulatore scrive accanto alle sue ROM (`RomSaves`) |
| `src/toolbox/consoles.rs` | di quale console è una cartella (`GameCube`, `NDS`, `Dolphin`, ...) o una ROM (dall'estensione) |
| `src/toolbox/titles.rs` | database dei titoli incorporato nel programma |
| `src/toolbox/nacp.rs` | `control.nacp` di Switch: il nome del gioco |
| `src/toolbox/users.rs` | due utenti PS3 o PS4 con lo stesso gioco: il nome dell'utente o "user N" |
| `src/toolbox/sfo.rs` | `PARAM.SFO` di PlayStation (PSP, PS3, PS4, Vita): il nome del gioco |
| `src/toolbox/toml.rs` | file TOML (`config.toml` di shadPS4, `xemu.toml`, `melonDS.toml`): un testo o un elenco di testi di una tabella |
| `src/toolbox/yaml.rs` | file YAML scritti da yaml-cpp (`vfs.yml` di RPCS3, `config.yml` di Vita3K) |
| `src/toolbox/names.rs` | pulizia dei nomi (anche quella della 3.x per i file: `sanitize_profile_display_name`, e quella di SameBoy); il nome del gioco dentro il titolo di un salvataggio (`game_of_save_title`: KytyPS5, shadPS4) |
| `src/fixture.rs` | costruisce le cartelle finte dei test di confronto |
| `data/titles/switch.tsv` | titoli Switch: `ID<TAB>nome`, ordinati (generato, non toccare a mano) |
| `data/titles/ps4.tsv` | titoli PS4, stesso formato (generato) |
| `data/titles/3ds.tsv` | titoli 3DS, stesso formato (generato) |
| `data/titles/xbox360.tsv` | titoli Xbox 360, stesso formato (generato) |
| `tests/parity.rs` | confronto con la 3.x |
| `tests/parity_cards.rs` | confronto con la 3.x per PCSX2, xemu e DuckStation (memory card e disco) |
| `tests/parity_xenia.rs` | confronto con la 3.x per Xenia e Xenia Canary |
| `tests/parity_gopher64.rs` | confronto con la 3.x per gopher64 |
| `tests/parity_mednafen.rs` | confronto con la 3.x per Mednafen e Mednaffe |
| `tests/parity_desmume.rs` | confronto con la 3.x per DeSmuME |
| `tests/parity_xbased.rs` | confronto con la 3.x per xbased |
| `tests/parity_ares.rs` | confronto con la 3.x per ares |
| `tests/parity_retroarch.rs` | confronto con la 3.x per RetroArch |
| `tests/parity_flycast.rs` | confronto con la 3.x per Flycast |
| `tests/parity_ymir.rs` | confronto con la 3.x per Ymir |
| `tests/parity_melonds.rs` | confronto con la 3.x per melonDS |
| `tests/list.rs` | l'elenco di ogni emulatore del registro: mai due righe uguali, mai due cartelle uguali nella stessa riga |
| `tests/drop.rs` | un `eden.exe` trascinato, dal `handle_drop` vero fino ai giochi |

Per aggiungere un emulatore: un file `src/<famiglia>.rs` con i suoi dati
(nomi delle cartelle, schema delle cartelle di salvataggio) che usa la
cassetta degli attrezzi, poi `adapter: Some(...)` nella sua riga di
`EMULATORS`. Se serve un attrezzo nuovo (cartella `%LOCALAPPDATA%`,
`Documenti`, un altro formato di configurazione), va in `src/toolbox/`.

### Dove cerca la famiglia yuzu

Per ogni emulatore della famiglia, in ordine (ogni posto che esiste):

1. cartella portatile accanto all'eseguibile: `nand` lì accanto, in
   `user/` (lo schema portatile vero di yuzu) o in `Release/user/` (Citron);
2. le cartelle standard dei suoi nomi, la propria per prima:

   | Emulatore | Cartelle | Senza "(… Folder)" nel nome |
   |---|---|---|
   | yuzu | yuzu, citron | — |
   | Citron | citron, yuzu | — |
   | Eden | eden, yuzu | eden |
   | Eglantine | eglantine, eden, yuzu | eglantine |
   | Lichii | lichii, eglantine, eden, yuzu | lichii, eglantine |

   Windows `%APPDATA%\<nome>`; Linux `$XDG_DATA_HOME/<nome>`,
   `$XDG_CONFIG_HOME/<nome>` e per yuzu anche Flatpak
   (`~/.var/app/org.yuzu_emu.yuzu/data|config/yuzu`); macOS
   `~/Library/Application Support/<nome>`;
3. la cartella NAND scelta nelle impostazioni dell'emulatore
   (`qt-config.ini`, `[Data Storage] nand_directory`).

Ogni cartella NAND si guarda una volta sola. I salvataggi sono in
`nand/user/save/0000000000000000/<utente>/<title id>`.

### Dove cerca shadPS4

Come shadPS4 stesso (`path_util.cpp`): la cartella `user` accanto
all'eseguibile, poi `%APPDATA%\shadPS4` (Linux `$XDG_DATA_HOME/shadPS4`,
anche Flatpak; macOS `~/Library/Application Support/shadPS4`). Dentro,
tutti e due gli schemi:

- fino alla v0.20: `savedata/<utente>/<CUSA…>` (spostabile con
  `config.toml`, `[GUI] saveDataPath`);
- dalla v0.21: `home/<utente>/savedata/<CUSA…>` (spostabile con
  `config.json`, `General.home_dir`).

Un gioco per ogni cartella `<CUSA…>` di ogni utente. Il nome viene dal
database PS4; se manca, dal salvataggio stesso (`MAINTITLE` di
`<salvataggio>/sce_sys/param.sfo`, senza le parole "Save Data"; un titolo
generico come "GAME DATA" non dà nessun nome); altrimenti resta il codice.
Lo stesso utente con il gioco nei due schemi (chi ha aggiornato shadPS4) è
una riga sola, con la cartella salvata per ultima. Nessuna etichetta,
tranne quando due utenti hanno lo stesso gioco: vedi "Due utenti con lo
stesso gioco".

### Due utenti con lo stesso gioco (shadPS4, RPCS3)

Ogni utente è una riga dell'elenco e un profilo a sé: `Gioco (Giulia)`,
`Gioco (user 2)` (la finestra traduce: "utente 2"). Solo per i giochi che
due utenti hanno davvero: gli altri nomi non cambiano.

- **Il nome** viene dal file dell'emulatore, se è scritto in chiaro (al
  massimo 16 caratteri, ripulito): RPCS3 `home/<utente>/localusername`,
  shadPS4 `users.json`. Di `users.json` si usano solo numero e nome: il
  file contiene anche password e token, che non si tengono e non finiscono
  mai nel log.
- **Il numero** è quello dell'emulatore: RPCS3 `00000002` = 2, shadPS4 dalla
  v0.21 1001 = 2. Il vecchio utente `1` e il nuovo `1000` sono lo stesso.
- Un profilo già fatto si riconosce dalla cartella, non dal nome: non viene
  rinominato né creato due volte.

### Dove cerca KytyPS5

Solo portatile: `_SaveData` accanto all'eseguibile trascinato o una
cartella sopra (come la 3.x). Un gioco per ogni `_SaveData/<PPSA…>` (tutti
i salvataggi del gioco insieme). Nome, in ordine: gioco installato
(`sce_sys/param.json` nelle cartelle giochi di `Kyty.ini`, `[Launcher]
game_dirs`), titolo del salvataggio in `param.bin` senza "Save Data 1",
il codice. `Kyty.ini` accanto al launcher, accanto all'emulatore, poi
`%PROGRAMDATA%\Kyty` (Linux `~/.config/Kyty`).

### Dove cerca PPSSPP

Come PPSSPP stesso (`Core/System.cpp`): su Windows, se accanto
all'eseguibile c'è `installed.txt`, la cartella scritta lì (scelta nelle
impostazioni; vuoto o senza un percorso = `Documenti\PPSSPP`), poi `memstick` accanto
all'eseguibile (portatile), poi `Documenti\PPSSPP`. Linux
`~/.config/ppsspp` e Flatpak, macOS come la 3.x. Dentro, `PSP/SAVEDATA`.
Si guardano tutte; un gioco presente in due posti si prende dal primo.
Le cartelle di un gioco (`ULUS10041DATA00`, `ULUS10041PROFILE00`, ...)
sono **un solo profilo con tutte le cartelle**, come nella 3.x; nome dal
`TITLE` del `PARAM.SFO`, altrimenti il codice.

### Dove cerca RPCS3

La cartella dell'eseguibile (RPCS3 su Windows tiene tutto lì), poi
`%APPDATA%\rpcs3` (dalla 3.x), Linux `~/.config/rpcs3` e Flatpak. Il disco
PS3 è `dev_hdd0`, spostabile con `config/vfs.yml`. Salvataggi in
`dev_hdd0/home/<utente>/savedata/<codice>-<slot>`, tutti gli utenti. Gli
slot di un gioco (`BLUS30443-SAVE00`, `BLUS30443-SYS`) sono un solo
profilo; servono il `PARAM.SFO` (nome dal `TITLE`, altrimenti il codice).

### Dove cerca Vita3K

Come Vita3K stesso (`app_init.cpp`): la cartella scelta nelle impostazioni
(`config.yml`, `pref-path`), `portable/fs` accanto all'eseguibile,
`%APPDATA%\Vita3K\Vita3K` (Linux `~/.local/share/Vita3K/Vita3K` e
Flatpak); dalla 3.x anche `ux0` accanto all'eseguibile e
`%LOCALAPPDATA%\Vita3K\Vita3K`. Salvataggi in `ux0/user/00/savedata/<codice>`.
Nome dal `param.sfo` del gioco installato (`ux0/app/<codice>`), poi da
quello del salvataggio, altrimenti `Game (<codice>)` come la 3.x.

### Dove cerca Ryujinx

Come Ryujinx stesso (`AppDataManager.cs`): la cartella `portable` accanto
all'eseguibile (Ryujinx portatile), la cartella dell'eseguibile se c'è
`bis` (dalla 3.x), poi `%APPDATA%\Ryujinx` (Linux `~/.config/Ryujinx` e
Flatpak di Ryujinx e di Ryubing; macOS come la 3.x). Si guardano tutte;
un gioco presente in due posti si prende dal primo. Salvataggi in
`bis/user/save/<numero>`; di quale gioco sono lo dice l'indice
`bis/system/save/8000000000000000/0/imkvdb.arc`. Tutti i salvataggi di un
gioco (uno per utente Switch) sono **un solo profilo**. Nome da
`games/<id>/gui/metadata.json`, poi dal database Switch, altrimenti i
testi della 3.x. Ryubing e `ryujinx-ldn` usano lo stesso `Ryujinx.exe` e
le stesse cartelle; restano nell'elenco dei "non supportati" come nella
3.x quando il nome del file è il loro.

### Dove cerca la famiglia Citra

Per ogni emulatore, in ordine: la cartella `user` accanto all'eseguibile
(portatile), poi le cartelle standard dei suoi nomi, la propria per prima:

| Emulatore | Cartelle |
|---|---|
| Citra | Citra, Azahar, Lime3DS |
| Azahar | Azahar, Lime3DS, Citra |

Windows `%APPDATA%\<Nome>`, Linux `~/.local/share/<nome>-emu` (le
impostazioni in `~/.config/<nome>-emu`) e Flatpak, macOS `~/Library/Application
Support/<Nome>`; poi la scheda SD scelta nelle impostazioni
(`qt-config.ini`, `[Data Storage] use_custom_storage`, `sdmc_directory`).
Salvataggi in
`sdmc/Nintendo 3DS/<id>/<id>/title/00040000/<codice>/data/00000001`. Nello
stesso profilo va anche la cartella dei **dati extra** del gioco
(`extdata/00000000/<id>`: StreetPass, contenuti scaricati, foto), quella
il cui id è l'"id unico" del gioco (`00030100` → `00000301`, la regola del
3DS). L'id vero è scritto solo nel file del gioco: una cartella con un id
diverso non viene data a nessun gioco, per non mettere i dati di un gioco
nel profilo di un altro; se il gioco non ha dati extra c'è solo il
salvataggio. Quelli
della cartella di un altro emulatore hanno l'etichetta nel nome
(`Kid Icarus™: Uprising (Citra Folder)`), quelli della propria no (come la
3.x). Nell'elenco il gioco è una riga sola, con la cartella dell'emulatore
trascinato: Azahar la sua, Citra la sua.

### Dove cerca Dolphin

Come Dolphin stesso (`UICommon.cpp`), ma tutte le cartelle che esistono,
unite come nella 3.x (una vecchia cartella in Documenti ha ancora
salvataggi). Windows: `User` accanto all'eseguibile (`portable.txt`), la
cartella scritta nel registro (`UserConfigPath`: spostata dall'utente o
scritta da Dolphin stesso), `%APPDATA%\Dolphin Emulator`,
`Documenti\Dolphin Emulator` (la cartella Documenti vera, anche spostata,
poi `~\Documents`). Linux: `user` accanto all'eseguibile,
`$DOLPHIN_EMU_USERPATH`, `~/.local/share/dolphin-emu` (impostazioni in
`~/.config/dolphin-emu`), Flatpak, `~/.dolphin-emu`. macOS
`~/Library/Application Support/Dolphin`. Dentro, come la 3.x:

- `GC/<USA|EUR|JAP>/Card A|Card B/*.gci`: i salvataggi delle memory card
  (un file per salvataggio, come li scrive Dolphin:
  `01-GMSE-super_mario_sunshine.gci`); i file di un gioco sono **un solo
  profilo**, id il codice di 4 lettere (letto dal file stesso), nome dal
  nome del file. È la stessa unità della 3.x (i file del gioco, non tutta
  la cartella della memory card);
- `GC/<regione>/<codice di 6 lettere>` (cartelle della 3.x), nome dal
  `banner.bin`;
- `Wii/title/00010000/<8 cifre>`: la cartella del gioco Wii (come la
  3.x), nome dal banner del salvataggio (`data/banner.bin`);
- `StateSaves/<codice>.s01`...: i savestate vanno nel profilo del gioco
  (3.x).

Nuovo: le cartelle spostate in `Dolphin.ini` (`NANDRootPath` per il Wii,
`GCIFolderAPath`/`GCIFolderBPath` per le memory card). Non salvati, come
nella 3.x (decisione di Matteo, 2026-12-19: restano come la 3.x): le memory card intere
`GC/MemoryCardA.USA.raw` (tutti i giochi in un file solo) e i salvataggi
dei giochi Wii scaricati (`Wii/title/00010001`: WiiWare, Virtual Console).

### Dove cerca Cemu

Come Cemu stesso (`CemuApp.cpp`): la cartella `portable` accanto
all'eseguibile, la cartella dell'eseguibile se ha `settings.xml` (Cemu
1.x e 2.0 vecchi), `%APPDATA%\Cemu` (Linux `~/.local/share/Cemu` con le
impostazioni in `~/.config/Cemu`, Flatpak `info.cemu.Cemu`; macOS
`~/Library/Application Support/Cemu`); dalla 3.x anche `mlc01` accanto
all'eseguibile, `%LOCALAPPDATA%\Cemu\mlc01`, altre cartelle Linux/macOS e
il Cemu per Windows dentro Wine. In ognuna la memoria Wii U è la cartella
di `settings.xml` (`<mlc_path>`) o `mlc01`. Si guardano tutte; un gioco
presente in due posti si prende dal primo. Salvataggi in
`mlc01/usr/save/00050000/<8 cifre>/user/`: **tutte** le cartelle (un
account Wii U ciascuna, `80000001`, ..., e `common`, i dati comuni) in un
solo profilo. Nome dal `meta.xml` del gioco installato, poi da quello del
salvataggio, da `title.txt` (3.x), dall'elenco giochi di Cemu
(`title_list_cache.xml`), altrimenti il codice.

### Dove cerca mGBA

mGBA scrive il salvataggio accanto alla ROM (`Pokemon Emerald.gba` →
`Pokemon Emerald.sav`) o nella cartella scelta nelle impostazioni. Le
impostazioni, come mGBA stesso (`src/core/config.c`): la cartella
dell'eseguibile se c'è `portable.ini`, poi `%APPDATA%\mGBA` (Linux
`~/.config/mgba` e Flatpak `io.mgba.mGBA`; macOS `~/.config/mgba` e quella
della 3.x). Lì dentro: `config.ini` `[ports.qt] savegamePath` (la cartella
scelta), le ROM recenti di `qt.ini` (`[mru]`: le loro cartelle),
`config.ini` `[ports.qt] lastDirectory` (l'ultima cartella aperta, 3.x) e
`saves` (3.x). Ogni `.sav` di queste cartelle è un gioco; nome dal nome
del file, pulito come la 3.x (`Pokemon - Emerald Version (USA, Europe)` →
`Pokemon - Emerald Version`). Niente trovato e nessuna cartella dei
salvataggi impostata (mGBA salva accanto alle ROM): `SavesNextToRoms`, e la
GUI chiede la cartella delle ROM (vedi sotto).

### Dove cerca SameBoy

SameBoy scrive il salvataggio accanto alla ROM (`Tetris.gb` →
`Tetris.sav`) e non ha una cartella dei salvataggi né l'elenco delle ROM
recenti. Il suo `prefs.bin` (accanto all'eseguibile, `%APPDATA%\SameBoy`,
Linux `~/.local/share/SameBoy` e `~/.config/sameboy` della 3.x) contiene
solo la cartella delle boot ROM, che molti tengono con le ROM: si guarda
quella. Poi la cartella dell'eseguibile e le sue `ROMs`, `Saves`, `GB`, ...,
e le cartelle che provava la 3.x (`Documenti\ROMs\GB`, `Download`,
`Desktop`, su Windows anche ogni disco `D:\ROMs\GB`, `D:\Emulators\SameBoy`,
...; `%APPDATA%\SameBoy\Saves`): un elenco fisso di cartelle di cui si
controlla solo se esistono, nessuna ricerca nel disco. In ogni cartella i
`.sav` e `.srm`; se non ce ne sono, quelli delle sottocartelle fino a 3
livelli (al massimo 2000 cartelle). Il `.sav` e il `.srm` dello stesso gioco
nella stessa cartella sono un solo profilo. I dischi si leggono solo con
le cartelle vere dell'utente (come il registro): nella sandbox della GUI no.
Senza salvataggi la 3.x proponeva i file ROM come profili (il backup copiava
il gioco): tolti per decisione di Matteo (2026-12-19). Niente trovato:
`SavesNextToRoms`, e la GUI chiede la cartella delle ROM (vedi sotto).

### Dove cerca Snes9x

Snes9x scrive `<nome della ROM>.srm` nella sua cartella dei salvataggi.
Windows (`win32/wconfig.cpp`): `snes9x.conf` accanto all'eseguibile,
`[Settings\Win\Files] Dir:SRAM` (di solito `.\Saves`, accanto
all'eseguibile). Linux (`gtk_config.cpp`): `~/.config/snes9x/snes9x.conf` e
Flatpak `com.snes9x.Snes9x`, `[Files] SRAMDirectory` (vuoto = accanto alla
ROM, quindi anche `[Files] LastDirectory`, l'ultima cartella di ROM). Poi le
cartelle della 3.x: `Saves` accanto all'eseguibile, `%APPDATA%\Snes9x\Saves`,
`~/.local/share/snes9x/Saves`, ... Ogni `.srm` è un gioco, nome pulito come
la 3.x. Niente trovato: `SavesNextToRoms`, e la GUI chiede la cartella delle
ROM come faceva la 3.x (vedi sotto).

### Dove cerca PCSX2

Come PCSX2 (`EmuFolders`): la cartella dati è quella dell'eseguibile se
accanto c'è `portable.ini` o `portable.txt`, altrimenti Windows
`Documenti\PCSX2` (i Documenti veri, poi `~\Documents`), Linux
`~/.config/PCSX2` e Flatpak `net.pcsx2.PCSX2`, macOS
`~/Library/Application Support/PCSX2`. Dentro, `inis/PCSX2.ini`
`[Folders] MemoryCards` (di solito `memcards`) e le card degli slot
(`[MemoryCards] Slot1_Filename`, `Slot2_Filename`); PCSX2 1.6 scriveva
`inis/PCSX2_ui.ini`. Anche `memcards` resta guardata (card rimaste lì) e
una cartella trascinata con dentro le card (come la 3.x). Ogni cartella di
salvataggio di ogni card `.ps2` è un gioco: nome dall'`icon.sys` come la
3.x, etichetta = il file della card (`Mcd001.ps2`), quindi lo stesso
salvataggio su due card è un gioco con due card tra cui scegliere. Il
profilo salva **solo quella cartella** della card (`Pcsx2Memcard`, il
gestore di `ss-engine`).

### Dove cerca xemu

Il disco (`xbox_hdd.qcow2`) è quello di `xemu.toml`, `[sys.files]
hdd_path` (relativo = accanto a `xemu.toml`, come la 3.x). `xemu.toml`
come lo cerca xemu: accanto all'eseguibile (portatile), poi
`%APPDATA%\xemu\xemu`, Linux `~/.local/share/xemu/xemu`, Flatpak
`app.xemu.xemu`, `~/.config/xemu/xemu` (dove guardava la 3.x), macOS
`~/Library/Application Support/xemu/xemu`; vale il primo che esiste. Ogni
titolo in `E:\UDATA` è un gioco; il profilo salva **solo quel titolo** del
disco (`XemuTitle`, il gestore di `ss-engine`). Il nome viene dal
`TitleMeta.xbx` del disco. Un profilo si riconosce da disco e title id, mai
dal nome: quelli creati con il nome vecchio valgono ancora.

### Dove cerca DuckStation

Come DuckStation: la cartella dell'eseguibile se accanto c'è
`portable.txt` o `settings.ini`, poi Windows `%LOCALAPPDATA%\DuckStation`
(versioni nuove) e `Documenti\DuckStation`, Linux
`~/.local/share/duckstation`, `~/.config/duckstation` e Flatpak
`org.duckstation.DuckStation` (dati e config), macOS
`~/Library/Application Support/DuckStation`. Dentro, `settings.ini`
`[MemoryCards] Directory` (di solito `memcards`, che resta guardata) e le
card degli slot tenute altrove (`Card1Path`, `Card2Path`). Ogni file `.mcd`
è copiato intero (come la 3.x: nessun gestore speciale); nome dal nome del
file pulito come la 3.x.

Le card dello stesso gioco (`Gioco (USA)_1.mcd`, `Gioco (USA)_2.mcd`: lo
slot è il numero alla fine) sono **un gioco solo**: la prima dà id e nome,
le altre entrano nello stesso profilo. Non si uniscono le card condivise
(`shared_card_1.mcd`) né quelle scelte a mano con `Card1Path`/`Card2Path`
fuori dalla cartella delle card. Aperto: `Gioco (USA)` e `Gioco (Europe)`
sono giochi diversi con lo stesso nome pulito, e il secondo non diventa
profilo (come prima).

### Dove cerca Xenia

Xenia e Xenia Canary sono una famiglia: stesso file, le differenze sono
dati (`VARIANTS`). Come Xenia stesso (`xenia_main.cc`): la cartella dati è
quella dell'eseguibile se accanto c'è `portable.txt` (Canary su Windows:
sempre), altrimenti Windows `Documenti\Xenia` (i Documenti veri, poi
`~\Documents`), Linux `$XDG_DATA_HOME/Xenia` (di solito
`~/.local/share/Xenia`). Xenia non esiste per macOS. La cartella
dell'eseguibile vale se ha `portable.txt`, un file delle impostazioni o
`content`. Dalla 3.x anche `%APPDATA%\Xenia` e `~/.config/xenia`.

Nella cartella dati il file delle impostazioni (`xenia.config.toml`,
Canary `xenia-canary.config.toml`): `[Storage] content_root` sposta i
salvataggi (relativo = alla cartella dati); Canary legge lì anche
`[Storage] storage_root`. Anche `content` resta guardata.

Dentro `content`: Canary `<profilo>/<title id>/00000001/<salvataggio>`
(un profilo Xbox = 16 cifre esadecimali; `0000000000000000`, i contenuti
senza profilo come DLC e aggiornamenti, si salta come nella 3.x), Xenia
`<title id>/00000001/<salvataggio>`. Un gioco = la cartella `00000001`
(tutti i salvataggi del gioco) più `Headers` (Canary vede un salvataggio
solo se c'è il suo file `Headers/00000001/<salvataggio>.header`). Una
cartella senza nessun file non è un salvataggio e non si propone. Lo
stesso gioco in più posti è una riga sola, senza domande: vale la cartella
del Xenia trascinato e, se ha più profili Xbox, quello salvato per ultimo.
Le altre cartelle si leggono nel log. Il codice del profilo resta
l'etichetta interna (`folder_label`), per non cambiare i profili già fatti.
Il profilo Xbox stesso (`FFFE07D1/00010000`: gamertag, obiettivi) non si
salva, come nella 3.x.

### Dove cerca gopher64

Come gopher64 stesso (`src/ui.rs` `get_dirs`, `src/ui/storage.rs`
`init`): la cartella dati è `portable_data\data` accanto all'eseguibile se
lì c'è `portable.txt`, altrimenti `%APPDATA%\gopher64` (Windows),
`$XDG_DATA_HOME/gopher64` (di solito `~/.local/share/gopher64`; il Flatpak
`io.github.gopher64.gopher64` in `~/.var/app/.../data/gopher64`) su Linux,
`~/Library/Application Support/gopher64` su macOS. Nessuna impostazione la
sposta. Dalla 3.x anche `~/.config/gopher64/saves` (lì gopher64 tiene solo
le impostazioni). `%APPDATA%` è guardata anche quando l'eseguibile è
portatile.

I salvataggi sono in `<cartella dati>/saves`, un file per tipo di memoria
del gioco, tutti con lo stesso nome `<nome>-<codice>`: `.eep` (EEPROM),
`.sra` (SRAM), `.fla` (FlashRAM), `.mpk` (Controller Pak), `.img` (scheda
SD della SummerCart64), `.romsave` (scritture sulla ROM, 64DD). `<nome>` è
il nome scritto nella ROM (o il codice di 3 lettere del gioco se manca),
`<codice>` lo SHA-256 della ROM (64 cifre esadecimali). Un gioco = tutti i
file con lo stesso nome; il nome mostrato è `<nome>`. Due ROM con lo
stesso nome (due versioni di un gioco) sono due giochi:
`SUPER MARIO 64 (8F19CAF2)`, con l'inizio del codice. I savestate
(`states`) non si salvano, come nella 3.x.

### Dove cerca Mednafen

Come Mednafen stesso (sorgente 1.32.1: `src/drivers/main.cpp`
`GetBaseDirectory` e `LoadSettings`, `src/general.cpp` `MDFN_MakeFName`).
La cartella base è quella della variabile `MEDNAFEN_HOME` se c'è,
altrimenti `$HOME/.mednafen` (anche su Windows, se `HOME` c'è), altrimenti
su Windows la cartella di `mednafen.exe`. La cartella dell'eseguibile
trascinato si guarda sempre (come la 3.x).

Nella cartella base le impostazioni sono in `mednafen.cfg`; se manca o è
della 0.8.x (prima riga con `;VERSION 0.`) Mednafen legge
`mednafen-09x.cfg`. Una riga per impostazione, `nome valore`: il valore è
il resto della riga così com'è (niente virgolette, niente commenti in fondo;
le righe che iniziano con `;` o `#` sono commenti). `filesys.path_sav`
(di solito `sav`) è la cartella dei salvataggi: relativa = dentro la
cartella base, vuota = la cartella base stessa. Si leggono anche i file di
override che Mednafen legge all'avvio di un gioco: `<sistema>.cfg` nella
cartella base (`psx.cfg`, `ss.cfg`, ...) e `pgconfig/<gioco>.<sistema>.cfg`
(cartella `filesys.path_pgconfig`). Se la cartella delle impostazioni non
esiste, come la 3.x anche quella dell'altro file e `sav`.

I salvataggi si chiamano `<nome della ROM>.<codice MD5 del gioco>.<tipo>`
(senza codice se quel file c'era già): `.sav` (quasi tutte le console),
`.0.mcr`/`.1.mcr` (memory card PS1), `.bkr`/`.bcr`/`.smpc` (Saturn),
`.srm`/`.rtc` (SNES), `.eep` (GBA), `.flash` (Neo Geo Pocket,
WonderSwan), `.fds` (Famicom Disk System), `.fxb` (PC-FX), `.mg0`... (PC
Engine), `.0.afd.gz` (Apple II) e pochi altri. Un gioco = tutti i file con
lo stesso `<nome>.<codice>` (le due memory card, la RAM interna e la
cartuccia del Saturn); un file senza codice va col gioco dello stesso nome
se ce n'è uno solo. Nome mostrato = il nome della ROM pulito come la 3.x
(`Final Fantasy VII (USA)` → `Final Fantasy VII`); se due giochi hanno lo
stesso nome pulito si mostra il nome intero della ROM (`(Disc 1)`,
`(Disc 2)`), e se anche quello è uguale (due copie diverse della stessa
ROM) l'inizio del codice: `Tetris (735eb38e)`. Savestate (`mcs`), filmati
e le copie che Mednafen fa da solo (`b`) non si salvano, come nella 3.x.
Un `filesys.fname_sav` cambiato a mano con cartelle o `%d` (accanto alla
ROM) non si segue.

**Mednaffe** (la finestra per Mednafen, `src/medprocess.c` e
`src/mainwindow.c`) avvia Mednafen, quindi i salvataggi sono quelli di
Mednafen (nella 3.x stesso cercatore). Su Windows usa il `mednafen.exe`
accanto a sé, altrimenti la cartella scelta dall'utente, scritta in
`mednaffe.conf` accanto a `mednaffe.exe` (`[GUI] MedBaseDir`, formato
GKeyFile con `\\` per `\`). Su Linux usa `mednafen` del `PATH`, quindi
`~/.mednafen` o `MEDNAFEN_HOME` come sopra (il Flatpak vede la cartella
home vera). I profili si chiamano `mednaffe - <gioco>`, come nella 3.x.

### Dove cerca DeSmuME

Come DeSmuME stesso (github.com/TASEmulators/desmume: `src/path.cpp`,
`src/mc.cpp`, `src/frontend/windows/winutil.cpp`, Cocoa
`cocoa_file.mm` e `FileTypeInfo.plist`). Un file per gioco,
`<nome della ROM>.dsv`, nella cartella dei salvataggi ("Battery"):

- **Windows:** le impostazioni sono in `desmume.ini` accanto
  all'eseguibile (DeSmuME lo crea in UTF-16), `[PathSettings] Battery`;
  se manca, `.\Battery`. Un percorso senza `\`, `/` o `X:` all'inizio è
  relativo alla cartella dell'eseguibile; vuoto = quella cartella. Avviato
  dalla cartella temporanea (zip aperto in Esplora file) DeSmuME usa
  `%LOCALAPPDATA%\DeSmuME`: non seguito.
- **Linux** (GTK e riga di comando): tutto in
  `$XDG_CONFIG_HOME/desmume` (di solito `~/.config/desmume`), i `.dsv`
  direttamente lì; il Flatpak `org.desmume.DeSmuME` in
  `~/.var/app/org.desmume.DeSmuME/config/desmume`.
- **macOS:** `~/Library/Application Support/DeSmuME/<versione>/Battery`
  (`0.9.14`, `0.9.13`, ...), prima la versione più nuova.

Poi le cartelle della 3.x: `Battery`, `battery`, `Saves`, `saves` accanto
all'eseguibile, `%APPDATA%\DeSmuME\Battery|Saves` (Linux
`~/.config/desmume/Battery|saves` e quelle del Flatpak, macOS
`Application Support/DeSmuME|org.desmume.DeSmuME/Battery|Saves`). Uno
stesso salvataggio in due cartelle si prende dalla prima. Non si salvano:
la copia `.dsv.bak` (DeSmuME la fa da solo all'avvio di un gioco), il
`.sav` di no$gba (DeSmuME lo legge una volta e lo trasforma in `.dsv`),
i savestate (`States`, `.ds0`...).

**Salvataggi accanto alle ROM:** DeSmuME non ha questa scelta, la
cartella è sempre una. Solo il vecchio DeSmuME 0.9.7 per Mac (2011)
salvava accanto alla ROM: non seguito, le cartelle delle ROM non si
guardano (nella 3.x con melonDS bloccavano il PC; si rifà con Matteo).
Se l'utente sceglie come cartella dei salvataggi quella delle ROM, si
leggono solo i `.dsv` di quella cartella, mai le sottocartelle.

### Dove cerca xbased

Come xbased stesso (github.com/crazyriddler/xbased, `main` del
2026-12-18: `native/app/ui/config.c`, `dash_memory.c`, `win_main.c`).
Diversamente da xemu, il disco Xbox di xbased è una **cartella normale**:
il drive `E:` è `<hdd>/Partition1`, e i salvataggi sono in
`E:\UDATA\<title id>\<salvataggio>`. Ogni cartella `<title id>` (8 cifre
esadecimali; i giochi la scrivono in minuscolo) è un gioco, salvata
**intera** (salvataggi, `TitleMeta.xbx`, `TitleImage.xbx`) come file
normali. `TDATA` (dati del gioco, non salvataggi), savestate e
`eeprom.bin` non si salvano. xbased firma i salvataggi con la chiave di
`eeprom.bin`, uguale in ogni installazione nuova: un salvataggio
ripristinato in un altro xbased viene accettato.

- **Cartella dati:** Windows la cartella dell'eseguibile (lo zip
  scompattato dove si vuole), oppure `%APPDATA%\xbased` se lì xbased non
  può scrivere (una copia in Programmi). Linux (l'`AppImage`) la sua
  cartella se c'è un `portable.txt`, altrimenti `~/.local/share/xbased`
  (`$XDG_DATA_HOME`). La versione Xbox Series tiene tutto sulla console;
  per macOS non esiste (la cartella della 3.x si guarda ancora).
- **Disco:** la riga `hdd=` di `xbased.ini` nella cartella dati (o del
  file indicato dalla variabile `XBASED_CONFIG`, come fa xbased; righe
  `chiave=valore`, `#` commento, vale l'ultima), altrimenti
  `<cartella dati>\hdd`. Un percorso relativo xbased lo usa così com'è,
  cioè rispetto alla cartella da cui è avviato (quella dell'eseguibile):
  4.0 guarda lì, poi rispetto alla cartella dati come la 3.x.
- Vale la prima cartella dati che ha `Partition1/UDATA` (xbased ne usa
  una). Ordine: Windows eseguibile, `%APPDATA%\xbased`; Linux eseguibile
  con `portable.txt`, `~/.local/share/xbased`, eseguibile senza
  `portable.txt` (dove guardava la 3.x).
- **Nomi:** `TitleName=` di `TitleMeta.xbx` (UTF-16), poi la piccola
  tabella Xbox di `ss-xemu` (Halo 2, ...), poi `Unknown (<TITLE ID>)`
  come la 3.x. Due giochi con lo stesso nome hanno il title id dopo il
  nome: `Halo (4D530004)`.

### Dove cerca ares

Come ares stesso (github.com/ares-emulator/ares, `master` del
2026-12-02: `desktop-ui/desktop-ui.cpp` `locate`,
`desktop-ui/settings/settings.cpp`, `mia/pak/pak.cpp` `saveLocation`, i
nomi dei sistemi in `mia/medium` e `mia/system`).

- **Impostazioni:** `settings.bml`, il primo che esiste tra: cartella
  dell'eseguibile, `%LOCALAPPDATA%\ares` (Linux `~/.local/share/ares`
  o `$XDG_DATA_HOME/ares`, Flatpak `dev.ares.ares`; macOS
  `~/Library/Application Support/ares`, e la cartella di `ares.app` al
  posto di quella dell'eseguibile). Poi quelle della 3.x:
  `%APPDATA%\ares`, `~/.config/ares`. Il file è BML (un nodo per riga,
  rientri di due spazi, `Nome: valore`), letto come lo legge ares: un
  file rovinato ares non lo usa (parte con le impostazioni di base).
- **Cartella dei salvataggi:** `Paths` → `Saves`, quella scelta in ares
  (Settings → Paths → Saves). ares la scrive con la `/` finale e ci
  attacca il nome del sistema così com'è: senza `/` finale (scritta a
  mano) i salvataggi finiscono in `SavesGame Boy`, accanto, e si guarda
  lì.
- **Senza cartella dei salvataggi** (vuota, è la scelta di base di ares,
  o nessun `settings.bml`): ares salva **accanto alle ROM**. Le cartelle
  delle ROM non si cercano mai da sole (nella 3.x con melonDS bloccavano
  il PC): la risposta è `EmulatorScan::SavesNextToRoms` e la GUI chiede
  la cartella delle ROM, col consiglio della 3.x (in ares Settings →
  Paths → Saves si può scegliere una cartella dei salvataggi).
- **Salvataggi:** `<Saves>/<sistema>/<nome della ROM>.<tipo>`. Le
  cartelle sono i 45 nomi dei sistemi di ares, con gli spazi (`Super
  Famicom`, `Game Boy` anche per i giochi Game Boy Color, `Game Boy
  Advance`, `Nintendo 64`, `Mega CD`, `PlayStation`, `Atari 2600`,
  `Famicom Disk System`, ...); le altre (`Shaders`, ...) non si guardano.
  Tipi che ares scrive: `.ram`, `.eeprom`, `.flash`, `.rtc` (SNES anche
  `.iram`, `.bsx`, `.dram`), `.external.eeprom` (Famicom), `.pak`
  (Controller Pak N64), `.disk` (64DD), `.d1a`/`.d1b`/`.d2a`/`.d2b`
  (lati dei dischi Famicom Disk System), `.card` (memory card
  PlayStation), `.bram`/`.cram`/`.aram` (memoria della console stessa:
  `Mega CD/Mega CD.bram` tiene i salvataggi di tutti i giochi Mega CD),
  `.sav`, `.wav` (cassette); più quelli che prendeva la 3.x (`.srm`,
  `.mcd`, ...). Non si salvano: savestate (`.bs1`..., `.bsu`, `.blu`),
  le impostazioni DIP `.dip` (Arcade, Neo Geo), screenshot.
- **Un gioco** = tutti i file con lo stesso nome della ROM nella stessa
  cartella di sistema (`Zelda (USA).ram` + `Zelda (USA).rtc`), salvati
  come file normali. Nome = nome della ROM pulito come la 3.x
  (`Pokemon - Gold Version (USA, Europe)` → `Pokemon - Gold Version`),
  cioè il nome che la 3.x dava al profilo; due giochi con lo stesso nome
  tengono il nome intero della ROM, poi il sistema: `Tetris (Game Boy)`,
  `Tetris (Famicom)`. Id = quello della 3.x (`ares_game_boy_tetris`).

La 3.x chiedeva prima il sistema e poi i giochi di quel sistema (due
passi nella stessa finestra). La 4.0 li mostra tutti insieme, come per
gli altri emulatori: non si perde niente (i nomi dei profili sono gli
stessi) e un passo in meno.

### Dove cerca RetroArch

Come RetroArch stesso (github.com/libretro/RetroArch, `master` del
2026-12-19: `configuration.c` `open_default_config_file` e
`config_load_file`, `libretro-common/file/config_file.c`,
`file_path.c` `fill_pathname_expand_special`, `runloop.c`
`runloop_path_set_redirect`, `save.c`, le cartelle predefinite in
`frontend/drivers/platform_*.c`).

- **Impostazioni:** `retroarch.cfg`, il primo che esiste tra: Windows
  cartella dell'eseguibile, poi `%APPDATA%\retroarch.cfg` (proprio in
  `%APPDATA%`, non in una sottocartella); Linux accanto all'eseguibile
  (versione Steam), `$XDG_CONFIG_HOME/retroarch` o
  `~/.config/retroarch`, `~/.retroarch.cfg`, Flatpak
  `~/.var/app/org.libretro.RetroArch/config/retroarch` (prima di tutto
  se si trascina il Flatpak), Snap; macOS
  `~/Library/Application Support/RetroArch/config` (o `config` accanto a
  `RetroArch.app` con `portable.txt`). Poi i posti che guardava la 3.x
  (`config` accanto all'exe, cartella sopra, `%APPDATA%\RetroArch`,
  `%LOCALAPPDATA%\RetroArch`, ...). Il file ha righe `chiave = "valore"`,
  lette come RetroArch: vale la prima riga di una chiave, `#` commento
  fuori dalle virgolette, i file vecchi chiudono una cartella con `\"`.
- **Cartelle:** `savefile_directory`, `savestate_directory`,
  `system_directory`. Un `:` iniziale è la cartella dell'eseguibile
  (anche se il file è in `%APPDATA%`), `~` la variabile `HOME`.
  `default`, vuota o una cartella che non esiste = quella predefinita:
  Windows `saves`, `states`, `system` accanto all'eseguibile; Linux le
  stesse nella cartella delle impostazioni (`~/.config/retroarch/saves`,
  Flatpak e Steam nella loro); macOS `~/Documents/RetroArch/saves`.
- **Salvataggi accanto ai giochi:** con `savefiles_in_content_dir =
  "true"` (in RetroArch Settings → Saving → "Save File: Write to Content
  Directory") RetroArch salva **accanto alle ROM**. Le cartelle delle ROM
  non si cercano mai da sole: la risposta è
  `EmulatorScan::SavesNextToRoms` e la GUI chiede la cartella delle ROM,
  col consiglio di spegnere l'opzione. I savestate accanto alle ROM
  (`savestates_in_content_dir`) semplicemente non si salvano.
- **Salvataggi:** `<saves>/<core>/<ROM>.srm` (e `.rtc`) con le cartelle
  per core (`sort_savefiles_enable`, di base acceso; il core è il suo
  nome in RetroArch: `Snes9x`, `mGBA`, `Beetle PSX HW`, ...);
  `<saves>/<cartella del gioco>/<core>/` con anche "per cartella del
  contenuto" (`sort_savefiles_by_content_enable`); `<saves>/<cartella
  del gioco>/` solo con quella; `<saves>/` senza nessuna (etichetta
  `RetroArch`, come la 3.x). I file in cima alla cartella restano sempre
  visibili (salvataggi di prima che si ordinasse per core). Savestate
  uguali in `<states>` (`.state`, `.state1`..., `.state.auto`, miniature
  `.png`). Le cartelle che iniziano con `.` (`.netplay`) no.
- **Un gioco** = tutti i file con lo stesso nome della ROM nella cartella
  di un core, salvataggi e savestate insieme (la 3.x salvava anche i
  savestate): `.srm`, `.rtc`, i file dei core (`Crash_1.mcd`,
  `Tekken.1.mcr`, `Sonic.A1.bin`: il numero della card si toglie). Una
  cartella che il core crea nella sua (`PPSSPP/PSP`, `dolphin-emu/User`)
  è una voce intera. Le memory card PS2 (`.ps2` nelle cartelle dei
  salvataggi e in `<system>/pcsx2/memcards`, dove le tiene il core
  LRPS2): un gioco per cartella della card, come PCSX2 (si salva solo
  quella cartella). Le VMU condivise di Flycast
  (`<system>/dc/vmu_save_A1.bin`, ...): una voce intera, con
  il nome dei giochi che ci sono dentro.
- **Nome:** il nome della ROM senza l'elenco delle lingue
  (`Zelda (En,Fr,De)` → `Zelda`, come la 3.x); due ROM con lo stesso
  nome tengono il nome intero. Lo stesso gioco in più core è una riga
  sola con la scelta del core (il più recente prima), come le cartelle di
  yuzu. Il profilo si chiama come nella 3.x: `<core> - <gioco>`
  (`Gambatte - Pokemon Gold`), `RetroArch - <gioco>` per i file non
  ordinati per core, `PCSX2 - <gioco>` per le memory card PS2.

La 3.x chiedeva prima il core e poi i giochi di quel core (due passi
nella stessa finestra). La 4.0 li mostra tutti insieme: con molti core
non serve sapere in quale core è un gioco, il nome del profilo resta
quello della 3.x.

### Dove cerca Flycast

Solo Flycast da solo: il core Flycast di RetroArch è nella parte di
RetroArch. Come Flycast stesso (github.com/flyinghead/flycast, `master`
del 2026-12-19: `core/windows/winmain.cpp`, `core/linux-dist/main.cpp`,
`osx-main.mm`, `core/stdclass.cpp`, `core/cfg/ini.cpp`,
`core/oslib/oslib.cpp` `getVmuPath` e `getArcadeFlashPath`,
`core/hw/flashrom/nvmem.cpp`, `maple_jvs.cpp`, `systemsp.cpp`).

- **Cartelle:** una per le impostazioni (`emu.cfg`) e una per i dati
  (salvataggi, BIOS). Windows: la cartella dell'eseguibile e la sua
  `data` (Flycast per Windows è sempre portatile, niente `%APPDATA%`).
  Linux: `$XDG_CONFIG_HOME/flycast` (di solito `~/.config/flycast`) e
  `$XDG_DATA_HOME/flycast` (di solito `~/.local/share/flycast`); il
  Flatpak `org.flycast.Flycast` le stesse in `~/.var/app/<id>/config` e
  `data`. macOS: `~/.flycast/` se c'è, altrimenti `~/Library/Application
  Support/Flycast/`, i dati nella sua `data`.
- **Impostazioni:** `emu.cfg`, righe `chiave = valore` lette come Flycast
  (nomi con maiuscole e minuscole com'è, `;` commento, vale l'ultima riga).
  In `[config]`: `Dreamcast.VMUPath` (cartella delle VMU) e
  `Dreamcast.SavePath` (cartella dei salvataggi arcade), scelte in
  Settings → General; vuote = la cartella dei dati.
- **VMU** (la memory card del Dreamcast: un file da 128 KB per VMU):
  `vmu_save_A1.bin` ... `vmu_save_D2.bin` (porta e posto) sono condivise
  da tutti i giochi; con "Per-game VMU A1" (acceso di base) la VMU in A1
  è una per gioco: `<id del gioco>_vmu_save_A1.bin` (il codice del disco,
  `MK-51035`), nelle versioni vecchie `<file della ROM>_vmu_save_A1.bin`
  (`Crazy Taxi (USA).gdi_vmu_save_A1.bin`, Flycast le legge ancora).
  Nella cartella delle VMU, altrimenti in quella dei dati; le VMU vecchie
  anche nella cartella delle impostazioni (Flycast le legge lì).
- **Salvataggi arcade** (Naomi, Naomi 2, Atomiswave, System SP):
  `<cartella dei salvataggi arcade o dei dati>/<file della ROM>` più
  `.nvmem` (impostazioni e record), `.nvmem2` (Atomiswave), `.eeprom`,
  `-main.nvmem`/`-main.eeprom` (Derby Owners Club), `-jp|-us|-exp.eeprom`
  e `.rfid0`... (System SP), `.card`, `-p1.card` (lettori di schede),
  `-hopper.bin`: `mvsc2.zip` → `mvsc2.zip.nvmem` + `mvsc2.zip.eeprom`.
- **Un gioco** = tutti i file di una ROM (o di un id del gioco), salvati
  come file normali. Le VMU condivise (tutti i giochi negli stessi file)
  sono una voce sola con il nome dei giochi che ci sono dentro
  (`SONIC ADVENTURE, CRAZY TAXI`; dopo tre, `+N`), come per il core di
  RetroArch; l'id resta `vmu_save`. Un file
  con lo stesso nome in due cartelle si prende dalla prima (quella che
  Flycast usa). Una VMU vuota (Flycast ne crea una per ogni gioco avviato
  e ogni VMU collegata) non è un salvataggio. Non si salvano: savestate
  (`<ROM>.state`, come nella 3.x), la memoria del Dreamcast stesso
  `dc_nvmem.bin` (orologio e impostazioni della console), i BIOS.
- **Nomi:** VMU per gioco con l'id: la descrizione che il gioco scrive
  nel suo salvataggio (`CRAZY TAXI`, letta con `src/toolbox/vmu.rs`),
  altrimenti il nome del file sulla VMU, altrimenti l'id. Con la ROM: il
  nome del file della ROM pulito come la 3.x (`Crazy Taxi (USA).gdi` →
  `Crazy Taxi`; arcade `mvsc2.zip` → `mvsc2`). Due giochi con lo stesso
  nome: le ROM tengono il nome intero (`Crazy Taxi (Europe)`), gli id si
  aggiungono al nome (`SONIC ADVENTURE (MK-51000)`).
- **Accanto alle ROM:** Flycast non ci scrive mai (le legge soltanto, se
  ci sono): le cartelle delle ROM non si guardano e non serve nessun
  messaggio.
- Poi le cartelle della 3.x: `data`, `saves`, `VMU`, `save`, `user`
  accanto all'eseguibile, Windows `Documenti\Flycast\saves|data`,
  `AppData\Roaming\Flycast\saves|data`, `%LOCALAPPDATA%\Flycast\saves|data`,
  Linux `~/.local/share/flycast/data`, `~/.flycast/data`,
  `~/.config/flycast/data`. Le cartelle di RetroArch che guardava la 3.x
  (`saves/Flycast`) sono della parte di RetroArch.

### Dove cerca Ymir

Come Ymir stesso (github.com/StrikerX3/Ymir, `main` del 2026-12-19:
`apps/ymir-sdl3/src/app/app.cpp`, `profile.cpp`, `settings.cpp`,
`shared_context.cpp`, `events/emu_event_factory.cpp`,
`ui/views/backup_memory_view.cpp`; il formato delle RAM con
`ss-saturn-bup`).

- **Cartella del profilo:** quella dell'eseguibile se accanto c'è
  `Ymir.toml` (portatile; Ymir guarda prima la cartella corrente, che qui
  non si conosce), altrimenti quella dell'utente
  (`SDL_GetPrefPath("StrikerX3", "Ymir")`): Windows
  `%APPDATA%\StrikerX3\Ymir`, Linux `$XDG_DATA_HOME/StrikerX3/Ymir` (di
  solito `~/.local/share/StrikerX3/Ymir`; il Flatpak
  `io.github.strikerx3.ymir` sempre lì, dentro `~/.var/app/<id>/data`),
  macOS `~/Library/Application Support/StrikerX3/Ymir`. L'opzione `-p`
  di un collegamento può dare un'altra cartella: non si può sapere.
- **Sottocartelle:** `state` (la RAM interna e la cartuccia), `backup`
  (le RAM per gioco in `backup/games`), `backup/exported` (i salvataggi
  esportati uno per uno). `Ymir.toml` `[General.PathOverrides]`
  `PersistentState`, `BackupMemory`, `ExportedBackups` le spostano
  (Settings → General).
- **RAM di backup:** la memoria della console `[System]
  InternalBackupRAMImagePath` (di base `state/bup-int.bin`; con "Create
  internal backup memory images per game" una per gioco,
  `backup/games/bup-int-<titolo> [<codice>].bin`), la cartuccia
  `[Cartridge.BackupRAM] ImagePath` (di base
  `state/bup-ext-<4|8|16|32>M.bin`; i giochi che la vogliono
  `backup/games/bup-ext-32M-<gioco>.bin`). Percorsi relativi = dentro
  `state`. Si guardano tutte le RAM nelle cartelle (anche quelle di
  un'impostazione di prima): un file `.bin` o `.sav` con la misura di una
  RAM e il formato del Saturn (BIOS e immagini dei dischi accanto
  all'eseguibile si saltano senza leggerli). Anche le RAM "interleaved"
  (il formato di altri emulatori, che Ymir legge).
- **Un gioco** = un salvataggio in una RAM; il profilo salva e ripristina
  solo quello (`EmulatorSave::YmirBup`, il gestore di `ss-engine`),
  mai la RAM intera. Lo stesso salvataggio in due RAM (console e
  cartuccia) è una riga sola con la scelta della RAM (etichetta = nome del
  file; due file con lo stesso nome: il percorso intero).
- **Nomi:** come la 3.x (`_format_saturn_game_name`): il nome del
  salvataggio senza il numero finale, cercato nella tabellina della 3.x
  (il nome intero o l'inizio: `SHINING_A` → `Shining Force III`),
  altrimenti reso leggibile (`SONIC_JAM` → `Sonic Jam`). Due giochi
  diversi con lo stesso nome: si aggiunge il nome del salvataggio
  (`Sakura Taisen (SAKURA_02)`).
- **Come file normali** (come la 3.x): i salvataggi esportati (una voce
  per cartella `exported`, così entrano anche quelli esportati dopo; i
  `.bup`/`.ymbup` lasciati accanto alle RAM: quei file), e i file di altri
  emulatori Saturn lasciati nelle cartelle (`.bcr`, `.bkr`, `.srm`,
  `.smpc`, `.ram`: una voce per nome).
- Poi le cartelle della 3.x: la cartella dell'eseguibile anche senza
  `Ymir.toml`, `backup` e la cartella del profilo stessa (RAM lasciate
  lì), Linux `~/.local/share/Ymir` e `$XDG_DATA_HOME/Ymir`, un file
  `.desktop` di Linux trascinato (la cartella del programma della riga
  `Exec`). Le ROM non si guardano: Ymir non salva accanto ai dischi.

### Dove cerca melonDS

Come melonDS stesso (github.com/melonDS-emu/melonDS, `master` al commit
`068ef39` del 2026-12-10, letto il 2026-12-20: `src/frontend/qt_sdl/`
`Config.cpp`, `main.cpp` `pathInit`, `EmuInstance.cpp` `getAssetPath`,
`Window.cpp`; per la 0.9.x il tag `0.9.5`). Scelta approvata da Matteo il
2026-12-20: **mai cartelle indovinate, mai ricerche nelle sottocartelle**
(la 3.x indovinava le cartelle delle ROM su tutti i dischi e le
scorreva fino a 3 livelli: bloccava il PC).

- **Cartella delle impostazioni**, tutte quelle che esistono: `portable`
  accanto all'eseguibile (macOS: accanto a `melonDS.app`); la cartella
  dell'eseguibile (le versioni Windows sono "portatili" di base, e la
  0.9.x per Windows lo era sempre); `%LOCALAPPDATA%\melonDS\melonDS`
  (versioni Windows compilate senza "portatile"); Linux
  `$XDG_CONFIG_HOME/melonDS` (di solito `~/.config/melonDS`) e il
  Flatpak `~/.var/app/net.kuribo64.melonDS/config/melonDS`; macOS
  `~/Library/Preferences/melonDS`.
- **File delle impostazioni:** `melonDS.toml` (1.0); se manca, il
  vecchio `melonDS.ini` della 0.9.x (righe `Chiave=valore`, senza
  sezioni), che anche melonDS 1.0 legge in quel caso.
- **Chiavi:** `SaveFilePath` (in `[Instance0]` nel `.toml`: la cartella
  dei salvataggi della prima finestra; vuota = accanto alla ROM),
  `RecentROM` (elenco delle ultime 10 ROM, la più recente prima; nel
  `.ini` `RecentROM_0` ... `RecentROM_9`), `LastROMFolder` (la cartella
  dell'ultimo "Open ROM"). Un `SaveFilePath` relativo melonDS lo apre
  dalla cartella da cui parte: qui quella dell'eseguibile.
- **Nome del salvataggio:** `<nome della ROM senza estensione>.sav`.
  Una ROM dentro un archivio (`Giochi.zip|Pokemon Black (USA).nds`)
  salva accanto all'archivio col nome del file interno; una
  `Zelda.nds.zst` salva `Zelda.sav`. La seconda, terza, ... finestra di
  melonDS scrive `<nome>.sav.2`, `<nome>.sav.3`, ...: stanno nel profilo
  del gioco insieme al `.sav`.

Dove guarda la 4.0, per ogni file delle impostazioni:

1. **Cartella dei salvataggi impostata:** i `.sav` di quella cartella,
   senza sottocartelle. Nient'altro (melonDS scrive tutti i salvataggi
   lì; i vecchi `.sav` accanto alle ROM non li usa più).
2. **Nessuna cartella (salvataggi accanto alle ROM):** per ogni ROM
   recente un solo file, il suo `<nome>.sav` accanto; poi i `.sav`
   dell'ultima cartella delle ROM, senza sottocartelle. Nient'altro.
3. **Niente trovato** mentre i salvataggi vanno accanto alle ROM (anche
   quando melonDS non ha ancora un file delle impostazioni: la sua scelta
   di base): `EmulatorScan::SavesNextToRoms`, e la GUI chiede la
   cartella delle ROM (vedi sotto).

Un gioco = il suo `.sav` (più i `.sav.<n>` delle altre finestre), come
file normali. Nome = nome della ROM pulito come per DeSmuME, mGBA e
Snes9x; due salvataggi con lo stesso nome pulito (`(USA)` e `(Europe)`)
tengono il nome intero della ROM. Id = nome del file senza `.sav`
(come la 3.x). Lo stesso nome di salvataggio in due cartelle: vale la
prima trovata.

### La cartella delle ROM scelta dall'utente

mGBA, SameBoy, Snes9x, melonDS, ares e RetroArch possono scrivere i
salvataggi **accanto alle ROM**. La 4.0 non cerca mai le cartelle delle
ROM da sola (la 3.x le indovinava per melonDS su tutti i dischi e bloccava
il PC). Quando uno di questi emulatori risponde `SavesNextToRoms`, la GUI
chiede all'utente dov'è la cartella delle ROM (deciso con Matteo il
2026-12-20):

- **Quali emulatori:** quelli che danno un `RomSaves` in
  `EmulatorAdapter::rom_folder_saves` (`asks_for_rom_folder(key)`); gli
  altri non chiedono mai.
- **Come si legge** (`src/toolbox/rom_folder.rs`, `RomFolder::read`): la
  cartella scelta più al massimo 2 livelli di sottocartelle
  (`ROMs/Nintendo/GBA`); al massimo 20.000 voci in tutto, così un disco
  intero non blocca niente; mai dentro collegamenti, junction o altri
  reparse point (nemmeno i segnaposto del cloud, che farebbero partire un
  download); niente cartelle nascoste o di sistema (attributi di Windows,
  nomi che iniziano con `.` o `$`, `Windows`, `Program Files`,
  `$Recycle.Bin`, ...). Si leggono solo i nomi, mai il contenuto dei
  file. L'elenco dei nomi vietati della ricerca dei salvataggi della 3.x
  (`config`, `common`, `content`, ...) non si usa: sono nomi normali per
  una cartella di ROM.
- **Quali file sono salvataggi** (lo dice ogni emulatore): mGBA
  `<ROM>.sav`; SameBoy `<ROM>.sav` e `.srm`; Snes9x `<ROM>.srm`; melonDS
  `<ROM>.sav` (più i `.sav.2`, ... delle altre finestre); ares i file che
  ares scrive accanto alla ROM (`.ram`, `.eeprom`, `.rtc`, `.sav`, ...;
  non `.wav`, i savestate né le estensioni in più della 3.x come `.bak`);
  RetroArch `<ROM>.srm` e `.rtc`.
- **Cartella di ROM condivisa** (`ROMs/GBA`, `ROMs/NDS`, ...): un
  salvataggio con accanto file con lo stesso nome, nessuno dei quali è una
  ROM di quell'emulatore, non è suo (`Mario.sav` accanto a `Mario.nds`
  non è di mGBA). Un salvataggio **senza ROM** resta (la ROM può essere
  stata spostata), tranne quando la cartella è chiaramente di un'altra
  console: lo dicono il suo nome (`GameCube`, `NDS`, `Dolphin`, ...; anche
  quello delle cartelle sopra, esclusa quella scelta) o, se il nome non dice
  niente, le ROM che contiene. Ogni emulatore elenca le sue console
  (`RomSaves::consoles`); una cartella con un nome qualsiasi e senza ROM
  riconoscibili tiene tutto. Il log dice che cosa è rimasto fuori e perché.
  ares segue la stessa regola con le sue 18 console; RetroArch apre ROM di
  ogni tipo e tiene tutto.
- **Nomi:** puliti come gli altri giochi dello stesso emulatore; due nomi
  uguali tengono il nome intero della ROM; lo stesso gioco in due
  sottocartelle ha la sottocartella tra parentesi (`Tetris (USA)`), così
  diventano due profili.
- **Ricordata** da `ss-service` per ogni emulatore (vedi il suo README):
  al trascinamento dopo si legge di nuovo senza chiedere, insieme a quello
  che dicono le impostazioni dell'emulatore (un salvataggio già in elenco
  non si ripete).

## Cosa chiama la GUI

In `ss-service` (`src/drop.rs`, `identify_drop`), al posto di
`&NoEmulators`:

```rust
let emulators = ss_emulators::Emulators::from_process();
let ctx = DropContext { emulators: &emulators, /* resto uguale */ };
```

Quando `handle_drop` risponde `DropOutcome::Emulator { key, target, .. }`:

```rust
match emulators.find_profiles(&key, &target) {
    ss_emulators::EmulatorScan::Games(games) => { /* elenco da mostrare */ }
    ss_emulators::EmulatorScan::NotPorted => { /* messaggio "notPorted" di oggi */ }
    ss_emulators::EmulatorScan::SavesNextToRoms => { /* chiedi la cartella delle ROM */ }
}
```

La cartella delle ROM scelta: `ss_emulators::find_in_rom_folder(&key,
&cartella)` (legge il disco: fuori dal thread della finestra), poi
`toolbox::rom_folder::add_new_games` per unirla ai giochi già trovati.

Per ogni `EmulatorGame`: `display_name()` (nome come nella 3.x),
`game_name` (senza etichetta), `folder_label` (`Yuzu Folder`, ...),
`title_id`, `save_folder`; `to_save()` dà l'`EmulatorSave` del nuovo
profilo (file normali, o una cartella di una card PCSX2, o un titolo del
disco xemu); `ss_emulators::profile_save(key, title_id, paths)` fa lo stesso
dai valori che la pagina rimanda indietro. Le righe della finestra di scelta
le fa `list::rows(&key, &giochi)`, uguale per tutti gli emulatori:

- stesso gioco e stesso utente = una riga sola, in ordine di nome; due
  utenti restano due righe;
- **l'elenco è l'unica domanda** (Matteo, 2026-12-23): con salvataggi in più
  cartelle la riga ha quella dell'emulatore trascinato, la più recente se
  ne ha più di una. Le altre sono in `Row::aside` e nel log, ognuna con il
  suo `Place`: di quale emulatore è, nuova o vecchia, quale profilo, quale
  utente, e il percorso solo se il resto non basta;
- solo la famiglia yuzu chiede la cartella, come la 3.4
  (`EmulatorAdapter::asks_folder`): le `Choice` della riga sono tutte, la
  più recente per prima;
- due giochi diversi con lo stesso nome si distinguono con il codice, poi
  con la cartella, poi con un numero.

Un emulatore dice solo che cosa ha di speciale (`EmulatorAdapter::place`,
`label_is_user`, `list_page`). `tests/list.rs` prova la regola su ogni
emulatore del registro, anche con elenchi fatti apposta per romperla.

L'etichetta va tradotta: le chiavi `Yuzu Folder` e
`Citron Folder` esistono già nei file di lingua della 3.x (per Eden,
Eglantine e Lichii la 3.x la mostrava in inglese). Il nome del nuovo
profilo è `ss_emulators::profile_prefix(key, label, primo percorso)` +
` - ` + nome: la chiave dell'emulatore (`yuzu - Zelda`), per RetroArch il
core (`Snes9x - Zelda`, come la 3.x).

## Differenze volute dalla 3.x

Regola per gli emulatori: il salvataggio giusto deve esserci sempre; ogni
altra differenza ha un test `differs_from_3x_*` con il motivo.

- **La cartella delle ROM scelta dall'utente si legge davvero**
  (`tests/rom_folder.rs`). La 3.x la chiedeva solo per melonDS, mGBA e
  Snes9x e poi la passava alla ricerca come se fosse la cartella
  dell'eseguibile: mGBA la ignorava, Snes9x guardava solo la sua
  sottocartella `Saves`, melonDS ci indovinava altre cartelle (e tutti i
  dischi). La 4.0 legge la cartella scelta e 2 livelli sotto, e nient'altro;
  la chiede anche per SameBoy, ares e RetroArch (la 3.x per ares e
  RetroArch mostrava solo un messaggio, per SameBoy indovinava cartelle).
- **yuzu e Citron guardano anche la cartella l'uno dell'altro**, come la
  famiglia Eden ha sempre fatto. La 3.x guardava solo la prima cartella
  trovata, e per yuzu provava prima quella di Citron: con tutti e due
  installati i salvataggi di yuzu non si vedevano mai.
- **yuzu portatile:** lo schema vero è `user/nand` accanto all'eseguibile.
  La 3.x vedeva `user` ma cercava `nand` nel posto sbagliato e non trovava
  niente (e non guardava più `%APPDATA%`). Ora trova tutti e due.
- **NAND spostata dalle impostazioni:** ora vale per tutta la famiglia
  (prima solo per Eden e fork) e il file si legge come lo scrive Qt: una
  cartella con lettere accentate (`Mattèo`) scritta da Qt 5 come
  `Matt\xe8o` ora si trova.
- **Linux:** i salvataggi di yuzu sono in `~/.local/share/yuzu`, le
  impostazioni in `~/.config/yuzu`. La 3.x si fermava alla prima cartella
  esistente (quella delle impostazioni) e non trovava niente; idem per
  Flatpak (`data/` invece di `config/`). Ora si segue `$XDG_DATA_HOME` e le
  impostazioni si leggono dove l'emulatore le scrive.
- **Nomi:** un nome del database su due righe diventa una riga sola (26
  titoli); il `control.nacp` si legge nel punto giusto (la 3.x leggeva
  all'indirizzo sbagliato e mostrava sempre `Game (<id>)`).
- **Portatile in una cartella senza "yuzu"/"citron" nel nome:** la 3.x non
  metteva l'etichetta; ora è sempre "Yuzu Folder" / "Citron Folder".
- **Ordine dell'elenco:** cartelle ordinate per nome (la 3.x usava l'ordine
  del disco). Chi lo vede è la finestra di scelta, che riordina comunque.
- **shadPS4:** cerca anche in `%APPDATA%\shadPS4` e su Linux in
  `~/.local/share/shadPS4` (la 3.x solo accanto all'eseguibile), lo schema
  nuovo `home/<utente>/savedata` della v0.21 e le cartelle spostate nelle
  impostazioni. Lo stesso gioco salvato da due utenti PS4 dà due righe con
  il nome dell'utente (la 3.x ne teneva una sola e l'altra spariva); oltre a `CUSA…` legge ogni
  codice PlayStation (homebrew come `LAPY20001`).
- **KytyPS5:** `Kyty.ini` si cerca anche nella cartella trascinata (il
  launcher in una sottocartella dell'emulatore): la 3.x non lo trovava e
  mostrava il titolo del salvataggio al posto del nome del gioco.
- **PPSSPP:** la 3.x non guardava mai la cartella `memstick` portatile
  (riceveva la cartella dell'eseguibile ma controllava che fosse un file);
  leggeva solo cartelle che finiscono in `DATA00`/`PROFILE00` (i giochi
  PSP usano anche `SYSTEM`, `GAMEDATA`, ...); non leggeva `installed.txt`.
- **RPCS3:** la 3.x teneva solo il primo slot di ogni gioco (gli altri non
  finivano mai nel backup) e solo il primo utente PS3; non leggeva
  `vfs.yml`. Ora tutti gli slot nello stesso profilo, tutti gli
  utenti (con il nome, se hanno lo stesso gioco).
- **Vita3K:** cerca anche `portable/fs` (Vita3K portatile di oggi) e la
  cartella scelta nelle impostazioni; legge anche i salvataggi homebrew
  (`VITASHELL`), non solo `PCS…`/`NPS…`/`VCV…`.
- **Ryujinx:** il Ryujinx portatile vero (cartella `portable`) ora si
  trova: la 3.x la vedeva ma poi cercava `bis` nel posto sbagliato e non
  guardava più nemmeno `%APPDATA%`. L'id del profilo è il codice del gioco
  (letto dall'indice) e non il numero della cartella; i salvataggi di più
  utenti dello stesso gioco sono un solo profilo (nella 3.x erano due righe
  con lo stesso nome e solo una diventava profilo). Senza `metadata.json`
  (o con il file rovinato) il nome viene dal database Switch invece di
  `Game (Title ID: …)` / `Invalid Metadata (…)`. Anche il Flatpak di
  Ryubing.
- **Citra e Azahar:** la 3.x leggeva una sola cartella per tutti e due:
  quella di Azahar se esisteva, altrimenti quella di Citra. Così Citra
  mostrava i salvataggi di Azahar e mai i suoi, e una cartella Azahar
  vuota nascondeva tutto. Ora ognuno legge la propria per prima, poi
  quelle degli altri (con l'etichetta). Nuovi anche: `user` portatile,
  scheda SD spostata nelle impostazioni, Azahar e Lime3DS su Linux e
  Flatpak. Nomi su due righe (990 titoli) diventano una riga. I dati
  extra (`extdata`) del gioco vanno nel profilo: la 3.x non li salvava mai.
- **`PARAM.SFO`:** letto di qualunque versione (la 3.x solo la 1.1); un
  nome su due righe diventa una riga.
- **PS4 e PS5:** ogni gioco ha anche il `title_id` (uguale all'`id`); la
  3.x non lo scriveva nel profilo.
- **Dolphin:** la 3.x riceveva la cartella dell'eseguibile ma controllava
  che fosse un file, quindi la cartella `User` portatile non si leggeva
  mai. Nuove anche le cartelle spostate in `Dolphin.ini` e Linux con
  `$XDG_DATA_HOME`. Nomi: il `banner.bin` GameCube si legge nel punto
  giusto (la 3.x leggeva dentro l'immagine e mostrava il codice); un file
  `.gci` con un codice editore di lettere (`8P-GM4E-…`, Sega) ora ha il
  codice giusto (`GM4E`) e il nome pulito; il titolo Wii si ferma ai suoi
  32 caratteri (la 3.x poteva attaccarci il sottotitolo).
- **Cemu:** la 3.x salvava solo la prima cartella di `user/` (il primo
  account): gli altri account e `common` (dove molti giochi tengono il
  salvataggio) non finivano mai nel backup; ora tutte nello stesso profilo.
  La 3.x si fermava alla prima memoria trovata e leggeva `settings.xml`
  solo accanto all'eseguibile; ora anche `portable` (prima di tutto),
  `settings.xml` in `AppData` (dove lo scrive Cemu 2), Flatpak, Wine (la
  3.x lo voleva fare ma non ci arrivava mai), e i nomi dall'elenco giochi
  di Cemu. Nomi su due righe del `meta.xml` diventano una riga. Non si
  mostrano più le cartelle che Cemu non legge (una copia `101c9500 copia`,
  `usr/save/common`).

- **mGBA:** la 3.x guardava una cartella sola e cercava la cartella dei
  salvataggi sotto un nome che mGBA non scrive (`savedir`; quello vero è
  `savegamePath`), quindi non la trovava mai. Ora tutte le cartelle delle
  impostazioni, anche le ROM recenti, la copia portatile e Flatpak.
- **SameBoy:** la 3.x si fermava alla prima cartella con salvataggi; su
  Linux leggeva `prefs.bin` nel posto sbagliato; il `.sav` e il `.srm` di
  un gioco erano due righe con lo stesso id (solo una diventava profilo);
  la ricerca nelle sottocartelle non aveva limiti (su un disco intero poteva
  durare minuti). E senza salvataggi faceva "profili" dei file ROM (il
  backup copiava il gioco, non un salvataggio): ora no.
- **Snes9x:** la 3.x non leggeva `snes9x.conf`: una cartella dei
  salvataggi spostata nelle impostazioni (o i salvataggi accanto alle ROM
  su Linux) non si trovava.
- **PCSX2:** la 3.x cercava le card solo in `Documenti\PCSX2\memcards`
  (o nella cartella dell'eseguibile) e leggeva chiavi che PCSX2 non scrive:
  PCSX2 portatile, cartella delle card spostata nelle impostazioni, card
  degli slot altrove e Flatpak non si trovavano. E il profilo creato dal
  drop aveva `emulator: "pcsx2"`, mentre il backup di una sola cartella
  scattava solo con `"PCSX2"`: la 3.x salvava e ripristinava **la card
  intera** (ripristinare un gioco riportava indietro anche gli altri). Ora
  il profilo salva solo la cartella del gioco (decisione di Matteo,
  2026-12-19). Id della lista diversi
  (`<cartella>_<card>` invece di `pcsx2_<card>_<cartella>`).
- **xemu:** stesso disco e stessi titoli della 3.x; i nomi vengono dal disco
  (`TitleMeta.xbx`), non solo dalla tabella di 6 titoli (test
  `differs_from_3x_names_come_from_the_disk`).
- **DuckStation:** la 3.x guardava solo `Documenti\DuckStation\memcards`
  (su Linux la prima cartella trovata) e non leggeva `settings.ini`:
  DuckStation portatile, `%LOCALAPPDATA%` (versioni nuove), cartella delle
  card spostata, card degli slot altrove e la cartella dati del Flatpak non
  si trovavano. Id della lista = nome del file senza `.mcd`. Due card dello
  stesso gioco sono un profilo solo (nella 3.x la seconda veniva saltata).
- **Xenia:** la 3.x cercava in `%APPDATA%\Xenia` (Linux `~/.config/xenia`),
  dove le versioni di oggi non scrivono: Xenia non portatile (`Documenti\Xenia`,
  `~/.local/share/Xenia`) e la cartella spostata nelle impostazioni non si
  trovavano. Ogni salvataggio era una voce a sé (due righe "Halo 3", una
  sola diventava profilo) e i file `Headers` non si salvavano mai: Canary
  non vede un salvataggio ripristinato senza il suo file di intestazione.
  Ora un profilo per gioco con tutti i salvataggi e `Headers`. Con Xenia
  senza profili Xbox (`content/<title id>/...`) la 3.x leggeva un livello
  sbagliato: nome sempre `00000001` e un salvataggio con una sottocartella
  ridotto alla sottocartella. Non mostra più DLC e aggiornamenti
  (`00000002`, `000B0000`: non sono salvataggi). Nome anche dal file di
  intestazione quando manca nel database; due profili Xbox con lo stesso
  gioco hanno l'etichetta (nella 3.x stesso id, una riga si perdeva).
- **gopher64:** la 3.x guardava solo `%APPDATA%\gopher64\saves` (Linux
  `~/.config/gopher64/saves`, dove gopher64 non scrive i salvataggi):
  gopher64 portatile (`portable.txt`), Linux `~/.local/share` e il Flatpak
  non si trovavano. Ogni file era una voce a sé (Mario Kart 64 due volte:
  EEPROM coi record e Controller Pak coi fantasmi; una sola diventava
  profilo): ora un profilo per gioco con tutti i suoi file. Il nome era
  tagliato al primo `-` (`F-ZERO X` diventava "F", `BANJO-KAZOOIE`
  "BANJO"): ora si toglie solo il `-<codice>` aggiunto da gopher64. Due
  versioni dello stesso gioco avevano lo stesso nome (un profilo si
  perdeva): ora il nome ha l'inizio del codice. Non mostra più i file che
  gopher64 non scrive (`desktop.ini`, copie `.bak`, note).
- **Mednafen:** la 3.x guardava solo accanto all'eseguibile: con
  `MEDNAFEN_HOME`, su Linux (`~/.mednafen`, l'eseguibile è in `/usr/bin`)
  o con `HOME` su Windows non trovava niente; non leggeva i file di
  override (`psx.cfg`, `pgconfig`). Leggeva le impostazioni a modo suo
  (tagliava a `;`/`#`, toglieva le virgolette, espandeva `%VAR%` e `~`):
  ora come Mednafen. Toglieva solo l'ultima estensione, quindi le due
  memory card PS1 di un gioco erano due righe con lo stesso nome (una
  sola diventava profilo, l'altra card si perdeva) e senza parentesi nel
  nome restavano codice e numero (`Tekken 3.f0469bd9….0`): ora un profilo
  per gioco col nome pulito. Due giochi con lo stesso nome pulito (i dischi
  di un gioco, due copie della ROM) erano due righe uguali: ora si
  distinguono. Non mostra più i file che Mednafen non scrive come
  salvataggi (`desktop.ini`, note, savestate). Id della lista = nome del
  salvataggio (`<ROM>.<codice>`) invece di `mednafen_<nome in minuscolo>`.
  Mednaffe: ora legge anche la cartella di Mednafen in `mednaffe.conf`
  (la 3.x guardava solo accanto a `mednaffe.exe`).
- **DeSmuME:** la 3.x non leggeva `desmume.ini`: una cartella dei
  salvataggi scelta in DeSmuME (Config > Path Settings) non si trovava.
  Su Linux guardava solo `~/.config/desmume/Battery|saves`, ma DeSmuME
  scrive i `.dsv` direttamente in `~/.config/desmume` (o
  `$XDG_CONFIG_HOME/desmume`): non trovava niente. macOS: ora anche le
  cartelle per versione (`DeSmuME/0.9.13/Battery`). Il nome era pulito
  con una regola tutta sua (toglieva solo l'ultima parentesi, e solo se
  regione o lingue: `Pokemon - Platinum Version (USA) (Rev 1)` restava
  intero, `Super_Mario_64_DS` col `_`): ora come mGBA e Snes9x
  (`Pokemon - Platinum Version`, `Super Mario 64 DS`). Due ROM dello
  stesso gioco (`(USA)` e `(Europe)`) avevano lo stesso nome (un profilo
  si perdeva): ora tengono il nome intero. Lo stesso salvataggio in due
  cartelle era due righe uguali: ora una, quella che DeSmuME usa.
- **xbased:** un `hdd=` relativo in `xbased.ini` era unito alla cartella
  dati; xbased lo usa rispetto alla cartella da cui parte (quella
  dell'eseguibile): ora si guarda prima lì (con le impostazioni in
  `%APPDATA%\xbased` la 3.x non trovava niente). Su Linux senza
  `portable.txt` la 3.x guardava prima la cartella dell'eseguibile,
  ma xbased usa `~/.local/share/xbased`: ora prima quella. Due giochi
  con lo stesso `TitleName` avevano lo stesso nome (un profilo si
  perdeva): ora hanno il title id dopo il nome. Spazi doppi nel nome
  diventano uno (come per gli altri emulatori).
- **ares:** la 3.x aveva un elenco suo di cartelle e tipi di file, in
  parte sbagliato: non vedeva i salvataggi `.eeprom` e `.flash` (Nintendo
  64, GBA, WonderSwan, ...), il Controller Pak `.pak`, la memoria della
  console (`Mega CD.bram`: i salvataggi di tutti i giochi Mega CD) né le
  cartelle `Mega CD`, `Atari 2600`, `Famicom Disk System`, `Nintendo
  64DD`, `Arcade`, ... (le cercava senza spazi). Ora come ares. Non
  mostra più i file in cima alla cartella dei salvataggi e le cartelle
  che ares non crea (`GameBoy`). Con la cartella dei salvataggi scelta
  ma non ancora creata la 3.x diceva "percorso non configurato": ora
  "nessun gioco trovato". Su Linux leggeva prima `~/.config/ares` (ares
  non lo usa). Un `settings.bml` rovinato ares non lo legge (salva
  accanto alle ROM): ora nemmeno la 4.0. La cartella senza `/` finale si
  unisce come fa ares. I nomi della lista sono quelli che la 3.x dava ai
  profili (senza il sistema); due giochi con lo stesso nome ora si
  distinguono (nella 3.x stesso nome di profilo, uno si perdeva).
- **RetroArch:** niente più finestra "scegli il core": tutti i giochi in
  una lista, lo stesso gioco in più core è una riga con la scelta del
  core; nomi dei profili uguali alla 3.x (`Snes9x - Zelda`). Legge
  `%APPDATA%\retroarch.cfg` (la 3.x no: mostrava la cartella
  predefinita invece di quella scelta in RetroArch); `:` è la cartella
  dell'eseguibile come in RetroArch (la 3.x usava la cartella del file
  delle impostazioni); il primo file delle impostazioni trovato vale
  (la 3.x prendeva il più recente). Con "Save File: Write to Content
  Directory" acceso mostra un messaggio (la 3.x mostrava i vecchi file
  della cartella dei salvataggi, che RetroArch non usa più). I savestate
  stanno nel profilo del loro gioco (la 3.x faceva profili come `Mario
  (USA).state1` per le miniature e i savestate automatici). Le memory
  card PS1 stanno nel gioco (`Crash (USA)_1.mcd` + `_2.mcd`: un profilo
  `SwanStation - Crash (USA)`), e la voce "DuckStation" (non è un core
  di RetroArch, solo i `.mcd` ripetuti) non c'è più. Con le cartelle per
  gioco e per core il core è quello vero (`Snes9x`, la 3.x diceva
  `SNES`). Una cartella del core (`PPSSPP/PSP`) è una voce intera (la
  3.x faceva un profilo per file: `DATA`, `PARAM`). Flycast: ora trova
  le VMU dei giochi e quelle condivise in `system/dc` (la 3.x non trovava
  niente, e mostrava una voce "Flycast" vuota con un BIOS `.bin` in
  `system`).
- **Flycast:** la 3.x faceva una voce per ogni file dentro una VMU
  (`SONICADV_SYS`, `CRAZYTAXI_00`), tutte con la stessa VMU intera:
  ripristinare "Sonic" riportava indietro anche "Crazy Taxi". Ora una
  voce per gioco (tutti i suoi file) col nome che il gioco scrive nel
  salvataggio (`CRAZY TAXI`) o quello della ROM, e una voce `vmu_save`
  per le VMU condivise. Nuovi: i salvataggi arcade (Naomi, Atomiswave:
  `.nvmem`, `.eeprom`, ...; la 3.x non li vedeva), le cartelle di
  `emu.cfg` (`Dreamcast.VMUPath`, `Dreamcast.SavePath`), le VMU vecchie
  accanto all'eseguibile, Linux `~/.local/share/flycast` e Flatpak (la
  3.x cercava in una sottocartella `data` dove Flycast non scrive). La
  3.x si fermava alla prima cartella esistente (spesso la `data` vuota) e
  guardava tutte le sottocartelle: ora tutte le cartelle di Flycast, solo
  i file che Flycast scrive (non più `.vms` e VMU in altre
  sottocartelle). La cartella `saves/Flycast` di RetroArch resta alla
  parte di RetroArch. Due giochi con lo stesso nome ora si distinguono.
- **Ymir:** la 3.x metteva nel profilo la cartella della RAM
  (`.../state`) e non il file: il suo salvataggio "solo quel gioco" non
  partiva mai, si salvava la cartella intera e il ripristino riportava
  indietro **tutti** i salvataggi di tutti i giochi. Ora il profilo è il
  file della RAM più il nome del salvataggio: si salva e si ripristina
  solo quello, gli altri restano identici byte per byte. La 3.x prendeva
  solo l'ultima `bup-int.bin` trovata e un nome di salvataggio una volta
  sola su tutte le RAM: ora ogni RAM (portatile e installata, console e
  cartuccia, Flatpak, quelle per gioco in `backup/games`, quelle scelte in
  `Ymir.toml`). Una RAM vuota non è più una voce "Saturn Backup RAM"
  della cartella intera; una RAM "interleaved" (che la 3.x non leggeva)
  ora mostra i suoi salvataggi. Nomi: la 3.x prendeva un nome della
  tabellina trovato in qualunque punto (`VIRTUAON_01` → `Virtua Game`,
  `DAY` → `Daytona USA`, `SEGAAGES_GF` → `Sega Game`); ora solo il nome
  intero o l'inizio, senza le due voci generiche "Sega Game" e "Virtua
  Game". Due salvataggi con lo stesso nome (`SAKURA_01`, `SAKURA_02`)
  ora diventano due profili (la 3.x dava lo stesso nome a tutti e due e
  il secondo non si poteva aggiungere). Esportati: la 3.x li vedeva solo
  se `backup` aveva altri file (con Ymir di base mai), li chiamava col
  primo file e per i `.bup` accanto alle RAM salvava la cartella intera;
  ora sempre trovati, chiamati con tutti i salvataggi
  (`NIGHTS 1, SONIC R (Exported)`) e salvati da soli. In `ss-model` i
  profili Ymir si rileggono anche con le RAM per gioco
  (`bup-int-<gioco>.bin`) e con un nome scelto nelle impostazioni
  (`.bin`/`.sav`); la cartella di un profilo 3.x resta file normali.
- **melonDS:** la 3.x indovinava le cartelle delle ROM (la cartella
  dell'eseguibile e quelle vicine, `~/Games`, `~/Desktop`, `~/Roms`,
  `Emulation`, ... e le cartelle di **tutti i dischi** con "rom",
  "game", "emul" o "retro" nel nome) e le scorreva fino a 3 livelli (di
  più nelle cartelle `nds`): bloccava il PC. Teneva un `.sav` solo con
  una ROM dello stesso nome accanto, o col nome in un elenco
  `ds_game_names.txt`. Ora niente di tutto questo: solo quello che
  melonDS scrive nelle sue impostazioni (vedi "Dove cerca melonDS").
  Il suo lettore di `melonDS.ini` non funzionava (il file non ha
  `[sezioni]`) e `melonDS.toml` (1.0) non lo leggeva: ora una ROM
  recente o l'ultima cartella delle ROM fuori dalle cartelle indovinate
  si trova, e la cartella dei salvataggi scelta in melonDS (Config →
  Path settings) pure. Con la cartella dei salvataggi impostata contano
  solo quei salvataggi (non i vecchi accanto alle ROM). Nuovi: i
  salvataggi delle ROM dentro un archivio (`.zip|...`) e `.zst`, i
  `.sav.2`, ... delle altre finestre. Senza niente da leggere (nessun
  file delle impostazioni, ROM recenti senza salvataggio) la 4.0 non
  cerca a caso: risponde `SavesNextToRoms`. Nomi come DeSmuME (la 3.x
  toglieva solo l'ultima parentesi di regione o lingue); due ROM dello
  stesso gioco (`(USA)` e `(Europe)`) tengono il nome intero.

## Database dei titoli

`cargo xtask convert-title-maps` legge `emulator_utils/switch_game_map.pkl`
e `ps4_game_map.pkl` della 3.x (decodificati con lo stesso codice Python
della 3.x) e scrive `data/titles/switch.tsv` e `ps4.tsv` (e
`citra_titles_map.pkl` in `3ds.tsv`), poi lo rilegge e controlla che ogni titolo della
3.x dia lo stesso nome (e `xenia_title_map.pkl` in `xbox360.tsv`). Va
rilanciato solo se il `.pkl` cambia. I file (1,1 MB + 120 KB + 170 KB +
72 KB) sono dentro il programma così come sono; i documenti prevedevano
anche una compressione zstd, rinviata (non serve per ora).

## Test

```powershell
cd rust
$env:CARGO_TARGET_DIR="target/emulators"; cargo test -p ss-emulators
```

Il confronto con la 3.x (serve il Python della 3.x):

```powershell
cd rust
cargo xtask parity-emulators
```

Costruisce i "mondi" di `rust/tests/fixtures/emulators/<famiglia>/cases.json`
(15 yuzu, 7 shadPS4, 5 KytyPS5, 5 PPSSPP, 6 RPCS3, 5 Vita3K, 9 Ryujinx,
13 Citra/Azahar, 6 Dolphin, 9 Cemu, 5 mGBA, 6 SameBoy, 5 Snes9x, 6 PCSX2,
7 xemu, 5 DuckStation, 8 Xenia, 8 gopher64, 13 Mednafen/Mednaffe, 9 DeSmuME, 12 xbased, 14 ares, 15 RetroArch, 10 Flycast, 11 Ymir, 10 melonDS (card e dischi: copie delle fixture sintetiche di
`ss-ps2mc` e `ss-xemu`; RAM del Saturn: inventate, scritte con `ss-saturn-bup`); yuzu: yuzu in AppData, portatile, Citron `Release/user`, Eden + yuzu, Eglantine
con NAND spostata, Lichii portatile, Linux nativo, Flatpak, XDG, nomi,
riconoscimento di 21 percorsi e collegamenti `.lnk`) in
`rust/target/emulators-sandbox/`, ci fa girare la 3.x vera e salva i
risultati in `rust/tests/parity/emulators/<famiglia>/`. shadPS4: schema
vecchio e nuovo, AppData, Linux, cartelle spostate nelle impostazioni, due
utenti, riconoscimento. KytyPS5: con launcher, `Kyty.ini` in
`%PROGRAMDATA%` con le stringhe di Qt (virgole, `\xe8`), Linux con il
vecchio `game_dir`, launcher in una sottocartella, riconoscimento. Mai sulle cartelle vere
di Matteo.
