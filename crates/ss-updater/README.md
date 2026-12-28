# ss-updater

SaveState si aggiorna da solo dalle release di GitHub, in modo sicuro.
Sostituisce `managers/update_manager.py` della 3.x, che non controllava
nessuna firma (analisi 01, Sicurezza 3).

## Cosa fa, in ordine

1. **Controllo** (`Updater::check`): chiede a GitHub l'ultima release
   **stabile** (`/repos/Matteo842/SaveState/releases/latest`; bozze e
   pre-release non vengono mai proposte) e confronta la versione con
   quella in uso. È una richiesta di rete: parte solo se l'utente la
   chiede (comando, pulsante) o se l'impostazione
   `check_updates_on_startup` è accesa (decide `ss-service`).
2. **Tipo di installazione** (`install::detect`):
   - Windows, `SaveState.exe` in una cartella scrivibile → si aggiorna da solo;
   - Linux, file `.AppImage` (`$APPIMAGE`) in una cartella scrivibile → si aggiorna da solo;
   - Snap, WinGet → no: si indica il comando
     (`snap refresh`, `winget upgrade Matteo842.SaveState`);
   - Flatpak → no: è un file della release, si scarica e si apre quello nuovo;
   - build di sviluppo, nome diverso, cartella in sola lettura → no, con il motivo.
3. **Preparazione** (`Updater::prepare`): scarica il file del sistema
   (`SaveState_v<versione>_Win.zip` o `SaveState_v<versione>.AppImage`) e la
   sua firma `.minisig`, controlla la firma con la chiave pubblica
   incorporata nel programma, su Windows controlla anche la firma
   Authenticode (SignPath) del nuovo `SaveState.exe`, e scrive il nuovo
   programma accanto al vecchio (`SaveState.exe.new`). Ancora niente è
   sostituito: qualsiasi errore lascia la versione vecchia com'era.
4. **Installazione** (`Updater::install`): due rinomine. Il vecchio diventa
   `SaveState.exe.old` (Windows permette di rinominare un programma
   aperto), il nuovo prende il suo nome; se la seconda fallisce, la prima
   viene annullata. Se richiesto, il nuovo programma viene avviato e deve
   confermare (`confirm_started`) entro il tempo limite; altrimenti il
   vecchio viene rimesso al suo posto.
5. **Pulizia** (`cleanup_after_update`): il nuovo programma, una volta
   partito, cancella `.old`, `.new` e `.failed` rimasti accanto a sé.

La finestra (fase 5) usa due passi separati, come la 3.x: prima scarica,
poi "Installa e riavvia". Il programma scaricato resta accanto a quello
vecchio e al momento di installare viene controllato di nuovo
(`Updater::check_again`): in mezzo può passare molto tempo. La conferma
(`confirm_started`) arriva quando la finestra nuova è disegnata e la
configurazione si è aperta, non all'inizio di `main`: vedi il README della
GUI.

Il programma a riga di comando: `savestate-cli update check [--json]` e
`savestate-cli update install [--yes] [--exe <programma>]` (senza `--yes`
mostra solo cosa farebbe).

## Firma minisign

- Accettate solo firme minisign attuali: Ed25519 sull'hash BLAKE2b del file
  (minisign 0.10 e successive) o SLH-DSA (predefinita di minisign 2,
  quella della chiave di SaveState). La vecchia modalità
  "legacy" viene rifiutata.
- Il commento fidato (firmato insieme al file) deve contenere
  `file:<nome del file>`, che minisign scrive da solo. Così una firma
  valida di una release vecchia non può essere spacciata per quella nuova.
- La chiave pubblica vera **non è nel repository**: si passa in
  compilazione con la variabile `SAVESTATE_MINISIGN_PUBLIC_KEY` (la seconda
  riga del file `.pub`, quella che inizia con `U0w` o `RW`). Un programma compilato
  senza chiave controlla le versioni ma non installa niente: errore chiaro
  `updateNoKey` prima di qualsiasi download.
- Le chiavi in `tests/fixtures/` sono **solo di prova**: la loro parte
  privata è pubblica, non firmano niente di vero.

### Creare la chiave vera (una volta sola)

1. Installare minisign: `winget install jedisct1.minisign`, poi riaprire il
   terminale.
2. In una cartella **fuori dal repository**, con una password lunga:

   ```powershell
   minisign -G -p savestate-release.pub -s savestate-release.key
   ```

3. Mettere le chiavi su GitHub, dalla stessa cartella (il secondo comando
   chiede la password):

   ```powershell
   Get-Content savestate-release.key -Raw | gh secret set MINISIGN_KEY -R Matteo842/SaveState
   ```

   ```powershell
   gh secret set MINISIGN_PASSWORD -R Matteo842/SaveState
   ```

   ```powershell
   gh variable set MINISIGN_PUBLIC_KEY -R Matteo842/SaveState --body <seconda riga del file .pub>
   ```

4. Conservare `savestate-release.key` e la password in un posto sicuro, con
   una copia offline. Se si perdono, le 4.0 già installate non accetteranno
   più aggiornamenti: andranno riscaricate a mano.

Il workflow di rilascio firma ogni file (senza `-t`, così il commento
contiene `file:<nome>`), controlla la firma con la chiave pubblica e carica
anche il `<file>.minisig`.

## Differenze dalla 3.x (ognuna con un test `differs_from_3x_*`)

- **Pre-release**: la 3.x leggeva `4.0.0-beta.1` come `4.0.0.1`, dopo
  `4.0.0`: chi usa una beta non avrebbe mai visto la 4.0.0. Ora
  `-beta.1` viene prima della versione senza (regole semver tra
  pre-release). `4.0-` (pre-release vuota) non è una versione.
- **Tag illeggibile**: la 3.x proponeva qualsiasi tag diverso; ora un tag
  che non è una versione non viene mai proposto (`updateUnknownVersion`).
- Solo cifre ASCII e numeri ragionevoli nei tag (Python accettava cifre di
  altri alfabeti e numeri di qualsiasi lunghezza; nessun tag di SaveState
  li usa).
- **Scelta del file**: la 3.x prendeva il primo `.exe`, poi un qualsiasi
  `win*.zip`, poi un qualsiasi `.zip` (Linux: `.AppImage`, poi `.tar.gz`).
  Ora solo il nome esatto del workflow per la versione della release, e
  solo se c'è la sua `.minisig`.
- **Firma**: la 3.x non controllava niente; ora minisign sempre, più
  Authenticode su Windows.
- **WinGet** riconosciuto (la 3.x sostituiva i file che WinGet controlla).
- Cartella scrivibile provata creando davvero un file (la 3.x usava
  `os.access`, che su Windows ignora i permessi della cartella).
- **Sostituzione**: la 3.x scriveva uno script `.bat`/`.sh` che aspettava la
  chiusura, spostava o copiava i file (`robocopy`) e riavviava, senza
  ritorno indietro. Ora due rinomine fatte da SaveState, annullate in caso
  di errore, e il vecchio programma resta finché il nuovo non è partito.
- Dallo zip esce solo `SaveState.exe`: `README.md` e `LICENSE` non vengono
  più scritti accanto al programma (la 3.x lo evitava solo sul Desktop).

Uguali alla 3.x (scelte volute o formati): `check_updates_on_startup` mancante = **acceso**, come il `True` della 3.x (scelta di Matteo, 2026-12-21; test in `ss-service`), ordine dei tag nello schema di
Matteo (`2.6 < 2.6b < 2.6c < 2.6.1 < 2.6.1b < 2.6.2 < 2.7`, `2.6 = 2.6.0`),
chiavi `check_updates_on_startup` e `skip_update_tag`, nomi dei file della
release. `cargo xtask parity-updater` registra le risposte della vera 3.x
(`tests/parity/updater/updater.json`); `tests/parity_3x.rs` controlla
che tutte le coppie di tag diano lo stesso ordine, tranne quelle con una
pre-release.

## Test

- `tests/updater.rs`: contro un GitHub finto su `127.0.0.1`
  (`ss_updater::testing::FakeGitHub`): versione più nuova, più vecchia,
  uguale, beta → stabile, pre-release ignorate, nessuna release, limite di
  GitHub, file mancante, file senza firma, firma sbagliata, chiave
  sbagliata, firma per un altro file, download interrotto, dimensione
  diversa, annulla, build senza chiave, Authenticode mancante (Windows),
  riavvio confermato, nuovo programma che esce o non risponde → vecchio
  rimesso al suo posto.
- Errori dello scambio dei file (prima o seconda rinomina, ritorno
  indietro impossibile): test in `src/apply.rs` con una rinomina finta.
- Il "programma" sostituito è sempre un file in una cartella temporanea.
  Il programma finto `ss-updater-fake-app` fa la parte del nuovo
  SaveState nei test di riavvio.
- **Mai GitHub vero nei test**: con la feature `local-test-server` (accesa
  solo dai test di questo crate, di `ss-service` e di `savestate-cli`, e
  dalle prove a mano della finestra su una sandbox) ogni
  indirizzo che non è di questo computer viene rifiutato prima ancora di
  cercarlo nel DNS, anche dopo un redirect. Una build release con quella
  feature non compila (`compile_error!` in `lib.rs`).
- Authenticode con un programma firmato vero: prova manuale con
  `SS_UPDATER_SIGNED_EXE=<percorso>` (provato con `git.exe`, firmato).

## Dipendenze nuove

- `minisign-verify` (MIT): solo verifica delle firme minisign, puro Rust,
  nessuna dipendenza.
- `minisign` (MIT): **solo test** (feature `local-test-server`), firma le
  release finte con la chiave di prova. Porta `scrypt`, `salsa20`,
  `pbkdf2`, `ct-codecs`, tutti puro Rust.
- Già nel workspace: `ureq` + `rustls` (ring) come `ss-cloud`, `zip`,
  `tempfile`, `serde`, `windows` (solo Windows, parte `WinTrust` per
  Authenticode; l'unica chiamata `unsafe` è in `src/authenticode.rs`).

## Da fare dopo

- Authenticode controlla che la firma sia valida, non chi ha firmato:
  si potrebbe fissare il certificato di SignPath Foundation.
