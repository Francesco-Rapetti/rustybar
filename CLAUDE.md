# RustyBar

Barra di stato per macOS in Rust: un solo processo, dati letti in-process e a eventi, Core Animation
per le animazioni, popup costruiti con componenti (anche da Lua). Nasce per sostituire la barra
SketchyBar dei dotfiles (`~/Developer/dotfiles/sketchybar`) con le stesse funzioni, molto più leggera.
Il [README](README.md) è la documentazione per chi la usa; qui ci sono le regole per lavorarci.

## Comandi

Rust viene da Homebrew ed è keg-only: ogni comando `cargo`, anche dentro `scripts/bundle.sh`, vuole
prima `export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`.

- `cargo build --release`, `cargo test --release`, `cargo clippy --release`. Clippy ha due avvisi
  vecchi (`ui/layout.rs`, `widgets/aerospace.rs`): niente di nuovo oltre a quelli.
- `scripts/bundle.sh` → `target/RustyBar.app`, firmata con il certificato "RustyBar Local" del
  portachiavi (se manca, ad hoc).
- La barra vera è `/Applications/RustyBar.app`, avviata dal LaunchAgent
  `io.github.francesco-rapetti.rustybar` (log in `~/Library/Logs/rustybar.log`) con la config dei
  dotfiles (`~/.config/rustybar` → `~/Developer/dotfiles/rustybar`; server e account in
  `rustybar.local.toml`, fuori da git). Per metterci una build: `scripts/bundle.sh`, sostituire
  l'app in `/Applications`, poi `launchctl kickstart -k gui/$(id -u)/io.github.francesco-rapetti.rustybar`.
- Per una prova a parte: una config in un'altra cartella, con `[bar] offset = 40` (la barra va
  subito sotto quella vera), poi
  `open -n target/RustyBar.app --env RUSTYBAR_CONFIG_DIR=<cartella> --stdout <log> --stderr <log>`.
  Con un suo `RUSTYBAR_CONFIG_DIR` ha socket e cache suoi, quindi gira accanto alla barra vera senza
  toccarla; `RUSTYBAR_CONFIG_DIR=<cartella> rustybar msg …` parla con lei. Per uno schermo stretto
  basta un `margin` grande; per il notch, un gruppo `center` (stesso codice: ogni lato il suo spazio).
- `rustybar msg query` (widget, stato, posizione, peek, isola), `msg devices` (la lista di
  `devices` in JSON), `msg compose` (il tasto Compose: acceso o no, come sono andate le ultime
  pressioni del tasto, solo tempi, e dove sono comparsi gli ultimi suggerimenti), `msg hints show [tasti]` e `msg hints hide` (linguetta e
  suggerimenti del tasto Compose come dopo quei tasti, senza tastiera, anche coi dati finti),
  `msg caret [pid]` (chi ha la tastiera e cosa risponde sul cursore di testo, o cosa risponde
  un'app: posto e tipo di campo, mai il testo),
  `msg popup <widget>`, `msg peek <widget>`
  (la pill cresce come sotto il mouse; resta finché il mouse non passa sulla barra),
  `msg notice <widget>` (l'isola cresce da sola per 3 s, come a un cambio di traccia), `msg reload`,
  `msg trigger <evento> k=v…`, `msg settings [pagina]`, `msg quit`; `rustybar check` controlla
  config, widget Lua e nomi del layout; `rustybar settings [pagina]` apre la finestra delle
  impostazioni senza barra.
- `RUSTYBAR_DEBUG=1` registra nel log i clic, cosa c'è sotto (e se ha un'azione) e le azioni
  mandate; `RUSTYBAR_MOCK=examples/mock` usa i dati finti (tutti i widget tranne `clock`);
  `-AppleLanguages '(en)' -AppleLocale en_US` dopo il binario, o dopo `--args` con `open`, la fa in
  inglese.
- `scripts/screenshots.py`: gli screenshot del README in `docs/screenshots`, finestra per finestra
  (niente di quello che c'è dietro) su uno sfondo neutro, dalla barra coi dati finti in inglese e
  ogni widget nel layout, più i suggerimenti del tasto Compose (`compose` da solo li rifà, con
  `msg hints show`) e la finestra delle impostazioni (`settings` da solo la rifà); il mouse
  sullo schermo principale. Apre i popup delle chat su una chat e quello di `network` coi
  Dettagli (`msg trigger network_details`); `printer` è il popup di `home` sulla stampante
  (`MORE`). Prende solo `target/RustyBar.app`, mai la barra vera. Guardali tutti
  prima di usarli.
- `scripts/measure.py [PID] [SECONDI]`: memoria, CPU e processi avviati da RustyBar (e da SketchyBar,
  se gira), per confrontarle.

## Com'è fatta

- `app.rs`: stato dell'app sul main thread (config, widget, una barra per schermo, il popup). Ogni
  chiamata a un widget passa per `catch_unwind`: un widget che va in panico mostra un errore e la
  barra resta su.
- `runtime.rs`: ponte fra thread e main thread via GCD (`runtime::after`, `spawn`), comandi in
  background (`run`, `fire`, `shell`, `open`, `open_app`, `which`).
- `fit.rs`: tiene separati i lati sinistro e destro; prima va ciò di cui la barra può fare a meno
  (forma `Slim`, per i widget di `[displays] slim_first` e nel loro ordine: gli slider di `audio`,
  `system` con la sola memoria, poi `claude` in una pill), poi cedono i widget più lontani dal loro
  bordo, prima compatti e poi nel popup di una pill `⋯`, con un margine prima di tornare grandi.
  L'ordine dice cosa conta meno: quando un passo serve comunque, quelli prima tornano indietro se
  lo spazio basta, dal più importante (`Given`: livello e passi risparmiati) (lo usa
  `App::bar_tree`, che disegna una forma solo quando serve misurarla).
- `menucover.rs`: su macOS 27 la finestra trasparente che MenuBarAgent tiene sulla riga della barra
  dei menu mentre è nascosta, e che si prende il mouse: la barra le sta sopra finché c'è
  (`App::follow_cover`, `bar_level`), vedi Stato.
- `surface.rs`, `ui/` (`node.rs` albero dichiarativo, `layout.rs` flexbox, `render.rs` diff dei
  layer con animazioni implicite), `gfx.rs` (testo, SF Symbols e icone in bitmap, più i simboli
  che SF Symbols non ha, disegnati lì su pixel interi: `magictrackpad.fill`, `magickeyboard.fill`,
  `galaxybuds4.pro`, `printer3d.fill`;
  con cache a due
  generazioni ripulita dopo ogni render, e del tutto quando un popup si chiude, insieme alle pagine
  libere di malloc), `theme.rs`, `palette.rs` (i colori di un'immagine in Oklab e un tema fatto
  con quelli), `config.rs` (`rustybar.local.toml` unito sopra `rustybar.toml`),
  `lua.rs` + `prelude.lua`,
  `ipc.rs`, `cache.rs` (ultimo stato su disco per l'avvio), `fnkeys.rs` (modo dei tasti F:
  `HIDFKeyMode` coi parametri di IOHIDSystem, preferenza e notifica di Impostazioni Tastiera),
  `hotkey.rs` (scorciatoie globali con gli hot key di Carbon, senza permessi; conta solo la prima
  pressione finché il tasto è giù), `compose.rs` (il tasto Compose: un event tap su un thread
  suo, vedi Stato), `caret.rs` (dov'è il cursore di testo dell'app davanti, con Accessibilità,
  per i suggerimenti del tasto Compose), `accessibility.rs` (il permesso di leggere e comandare le
  altre app: c'è, come si chiede, come si chiama; l'unico posto che lo controlla), `keymap.rs` (il
  tasto della dettatura preso in prestito, vedi le chiamate), `service.rs` (LaunchAgent), `iokit.rs`,
  `input.rs` (il campo di testo dei popup: un `NSTextField` in un pannello figlio che prende la
  tastiera senza attivare l'app), `i18n.rs` (`t("italiano", "english")`), `mock.rs`, `net.rs` (WebSocket e richieste HTTP con
  NSURLSession, HTTP/1.1 su socket Unix), `secret.rs` (portachiavi via `security`, e
  `rustybar secret set`), `time.rs` (ora locale, ISO 8601, durate come `2 h 57 min`).
- `settings/`: la finestra delle impostazioni dei dotfiles (dalla mela o `msg settings`), in un
  processo suo (`rustybar settings`, lanciato con Launch Services, uno solo per cartella di config:
  il secondo passa la pagina al primo su un socket) che finisce quando si chiude, perché AppKit
  lascia ~35 MB anche dopo la finestra. `store.rs` legge e scrive i TOML con `toml_edit` (commenti
  e ordine restano, valore di default = chiave tolta, RustyBar nel file che ha già la chiave),
  `form.rs` i controlli (checkbox e campi numerici: `NSSwitch` e `NSSlider` portano il processo
  oltre 120 MB su macOS 26; sfondi con un layer, non `drawRect`), poi una pagina per file
  (`rustybar.rs`, `compose.rs` per il tasto Compose, `aerospace.rs` con i bordi, `other.rs`). Dati finti: `<mock>/settings/`.
- `widgets/`: un file per widget, registrato in `widgets::create` (più `hid.rs`, i protocolli HID
  dei ricevitori per `devices`, `call.rs` e `meet.rs`, le chiamate per `now_playing`, con
  l'estensione del browser in `extension/`, `wa.rs`, il database e l'invio per `whatsapp`, e
  `vscode.rs` e `guitarpro.rs`, le due app di `deck`). Il trait `Widget` ha `start`,
  `bar`, `popup`, `peek`, `notice`, `ready`, `action(name, value, cx)`, `input(name, text, submit, cx)` (il testo di un
  `Kind::Input`), `key` (i tasti presi con `Cx::grab_keys`) ed `event` (`Wake`,
  `ScreensChanged`, `Trigger`, `PopupOpened`, `PopupClosed`, `PeekOpened`, `PeekClosed`). `Cx` dà
  `redraw`, `close_popup`, `open_popup`, `notice`, `grab_keys` (ogni tasto senza ⌘ né ⌃ al widget,
  dal tap del tasto Compose: `compose::grab`), `after`, `every`,
  `background` (lavoro su un thread, risultato sul main thread) e `handle` (per i thread lunghi:
  `send` e `alive`, che diventa falso al reload). `Rx` dà `pill`, `popup`, `section`, `detail`,
  `row_button`, `action`, `toggle_popup`, `compact` (la forma intera non ci sta, vedi `fit.rs`),
  `slim` (senza ciò di cui può fare a meno, per i widget di `slim_first`; vero anche da compatto) e
  `island` (il primo del gruppo `center`, attorno al notch o, sugli schermi senza, sospeso nella
  barra, `Island::floating`: `Rx::island(left, right)` lo
  disegna attorno al notch, e peek, popup e notice crescono dall'isola).
  Le opzioni del TOML arrivano come `Options` (`str`, `f64`, `bool`, `strings`).

### Regole del codice

- Niente polling quando macOS ha un evento (CoreAudio, SCDynamicStore, EventKit, IOKit,
  NSWorkspace…) e niente processi lanciati a regime: si legge in-process. Ciò che non ha eventi va
  su un timer in-process e ridisegna solo se il valore cambia. Un processo esterno solo dove non c'è
  alternativa, e documentato nel README (oggi: `brew` ogni ora, `system_profiler` con Bluetooth
  attivo, `curl` a ipinfo.io all'apertura dei dettagli del popup di rete, `claude` ogni 5 minuti,
  `security` una volta per segreto, la finestra delle impostazioni finché è aperta, `borders` quando
  se ne cambia un'opzione; sempre acceso solo `perl` con `other_apps` di `now_playing`, spento di
  default).
- AppKit e i layer solo sul main thread; il lavoro bloccante in `cx.background` o in un thread con
  `handle.alive()`.
- Ogni widget che legge dati personali ha i dati finti: `crate::mock::load::<T>("<widget>")`, un file
  in `examples/mock/` e azioni che con i dati finti non fanno niente.
- Commenti, README e messaggi di commit in inglese; il commento spiega cosa fa e perché, come nel
  resto del codice. Testi della barra in italiano e inglese con `i18n::t`.
- Dopo un cambiamento che può pesare, misura con `scripts/measure.py`. Obiettivi: < 30 MB,
  ~0% CPU a riposo, 0 processi a regime, primo frame < 100 ms (lo scrive il log).

## Regole di lavoro

- Commit e push solo quando lo chiede l'utente. Commit in stile conventional, in inglese, con un
  corpo che spiega (vedi `git log`).
- **Mai dati veri** in screenshot, mock, test o documentazione: niente nomi, email, dispositivi,
  reti o eventi reali. Gli screenshot del README si fanno con `RUSTYBAR_MOCK`.
- **Non cambiare lo stato reale del Mac** nelle prove senza chiedere: niente join Wi-Fi, connessioni
  Bluetooth, volume, dispositivo audio predefinito, `brew upgrade`, riavvio di AeroSpace.
- **Permessi (TCC)**: macOS li dà al processo responsabile. Il binario lanciato dal terminale li
  chiederebbe a nome del terminale o di Claude: le funzioni con permessi si provano solo sul bundle
  aperto con `open`. Con i dati finti non si chiede nessun permesso.
- La firma ad hoc fa richiedere Calendari a ogni build: per questo c'è il certificato
  "RustyBar Local" nel portachiavi, fatto con `scripts/signing-cert.sh` e l'OK dell'utente. Non
  rifarlo né toglierlo senza chiedere.
- Un clic altrove chiude il popup (monitor globale): se un `msg popup` sembra non aprirsi, è
  probabilmente quello.
- SketchyBar è spenta, e la sua config resta nei dotfiles come riserva: non toccarla e non
  riaccenderla senza l'utente.

## Stato

- **M1**: motore, `apple`, `aerospace`, `front_app`, `clock` con calendario scorrevole, `battery`,
  `system`.
- **M2**: `audio` + Bluetooth, `network` (Wi-Fi, VPN, reti vicine), `events` (calendari),
  `notifications` (badge del Dock, crash, Homebrew); dati finti in `examples/mock`. Misurata con
  tutti i widget: ~18 MB, ~0,1% CPU, 1 processo (SketchyBar: ~176 MB, 15 processi, ~1,3%).
- **M3** (in corso): `home` (Home Assistant), `claude` e `docker`, con specifica nel doc del modulo
  e dati finti; `rustybar secret set home-assistant`, `rb.home` in Lua, immagini colorate
  (`tint`) e SF Symbols monocromatici colorati dopo (i buchi dei simboli `.fill` restano).
  Misurata con i dati finti: ~18 MB, ~0,2% CPU, 0 processi in 60 s; coi dati veri (home, claude,
  docker): ~19 MB, ~0% CPU, 0 processi. Provati dal vero, uguali a SketchyBar: `home` (connessione,
  stati in diretta, token importato, `rb.home`, `POST` dei servizi), `claude` (tre account, popup),
  `docker` (avvio, `/events`, stats, si nasconde quando Docker si ferma); con l'utente i riquadri
  di `home` sui dispositivi veri e i pill dei singoli account di `claude`. Screenshot del README:
  dati finti anche per `apple`, `aerospace`, `front_app`, `system` e `battery`. Passaggio fatto il
  31/10/2026: RustyBar è la barra, dal LaunchAgent, con la config dei dotfiles e i binding di
  AeroSpace; SketchyBar spenta. Misurata dal vero con tutti i widget: ~20 MB all'avvio, ~25 MB dopo
  aver aperto ogni popup (prima di ripulire alla chiusura erano 31 MB e crescevano), ~0,2% CPU,
  0 processi in 60 s.
- Lati che non si sovrappongono mai (`fit.rs`), anche col notch: forme compatte e pill `⋯` con i
  widget che non ci stanno; forme compatte nuove per `aerospace` (icone solo nel workspace attivo),
  `front_app` e `claude` (una pill); `compact_on_notch` ora è `false`. Prima di tutto cedono gli
  slider di `audio`, poi `claude` va in una pill (forma `Slim`, `slim_first`; `audio` è senza
  slider anche da compatto, `claude` ha una pill per account su ogni schermo dove ci stanno).
  Provati con la barra di prova stretta e col gruppo centrale; coi dati finti in uno stato
  stretto: ~20 MB, ~0% CPU, 0 processi.
- Finestra delle impostazioni (dalla mela): tutte le pagine provate coi dati finti sulla barra di
  prova (scrittura, rinomina sul posto, ⋯ sposta/elimina, nuova istanza di widget, Brewfile, tema
  chiaro, voce della mela, fuoco e ritorno all'app di prima). Barra a riposo ~16 MB, ~0% CPU,
  0 processi; la finestra ~55–60 MB nel suo processo, la barra resta a 16 MB anche dopo.
  La pagina Disposizione non fa scrivere nomi: anteprima della barra, per lato un elenco con
  icona, nome del TOML, ↑ ↓ e ⋯ (opzioni, sposta di lato, togli), `Aggiungi un widget` con quelli
  che esistono e non sono già nella barra; un nome sconosciuto in rosso con `Usa <nome>` per un
  errore di battitura (`widgets::closest`, lo stesso di `rustybar check` e del log). Provata coi
  dati finti via AX per pid (AXPress, senza mouse): ogni controllo scrive il file giusto.
  System Events sbaglia `frontmost` (dice sempre Claude) e con due processi `rbtest` confonde le
  finestre: per le prove `NSWorkspace` e AX per pid. Da provare dal vero con l'utente: ricarica di
  AeroSpace, `borders` aggiornato al volo, riavvio di MiddleClick, token di Home Assistant.
- AeroSpace 0.22 (l'utente il 10/12/2026: aggiornato con `brew upgrade --cask`, tab native accese
  con `experimental-native-tabs = true` nei dotfiles). La 0.22 rifiuta le tabelle vuote (`gaps`,
  `key-mapping`, un modo, `if`…), accetta `mode.<nome>.binding = {}` e vuole `main` se c'è un altro
  modo. La pagina Scorciatoie, togliendo l'ultima scorciatoia di un modo, toglieva il modo (o
  lasciava `[mode.X]` vuoto, se commentato e con `binding.esc = …`): ora `remove_in` nel file di
  AeroSpace lascia sempre `binding`, vuoto se serve (`keep_table`: un dotted diventa
  `binding = {}`). Le tabelle con un commento restano: toml_edit attacca a un `[header]` anche i
  commenti in fondo alla tabella sopra (nei dotfiles le righe `# sticky…` di `service` stanno su
  `[workspace-to-monitor-force-assignment]`). Provato coi test di `store`, non nella finestra. Sulla
  barra vera dal 10/12/2026, 19:39 (HEAD `81a09aa`): 23 widget pronti, 33 MB in 2 processi, 0,46%
  CPU, 0 processi in 30 s; primo frame 188 ms, col carico medio a 92 in quel minuto. Imparato: riavviare
  AeroSpace riporta nel workspace attivo le finestre senza una regola (8 su 14): dirlo all'utente
  prima. Con le tab native `subscribe --all` dà un cambio di tab
  come finestra nuova (#2429) e il widget `aerospace` rilegge a ogni evento: da guardare il costo,
  e se una finestra con le tab conta come una sola.
- Temi: 24 palette in `theme::PRESETS` (Catppuccin ×4, Dracula, Everforest, Gruvbox, Kanagawa,
  Nord, One, Rosé Pine, Solarized, Tokyo Night), prese dai repository dei temi e messe sui 26 nomi
  di Catppuccin (colori mancanti ripetuti, grigi mancanti mescolati; un test controlla l'ordine dal
  testo allo sfondo e il contrasto). Provate tutte coi dati finti sulla barra di prova (barra e
  popup di `clock`, `audio`, `system`); un nome sbagliato va nel log e `rustybar check` lo rifiuta.
  Predefinito `macos`: colori di sistema (chiaro/scuro e accento seguiti con KVO su
  `effectiveAppearance` e `NSSystemColorsDidChangeNotification`), SF Pro, pill a capsula su
  Liquid Glass (`NSGlassEffectView` sotto la `SurfaceView`, uno per pill; `pill_glass` `clear` con
  un velo di `base` a 0,3, o `regular`), popup di vetro `regular`; sotto macOS 26 una sfocatura. Il
  vetro è disegnato da SwiftUI, che con l'`animator` di AppKit arriva un frame dopo: posizione e
  dissolvenze vanno con animazioni CA sul layer della vista, nella transazione dei layer, e solo la
  dimensione con l'`animator`. Provato coi dati finti su sfondi colorati, chiaro (con
  `-NSRequiresAquaSystemAppearance YES`) e scuro, e a metà animazione: ~24 MB, ~0,1% CPU,
  0 processi.
  Vetro per ogni tema: `glass` (non impostata: solo con `macos`; nelle impostazioni un
  interruttore sotto la palette, che ricarica la pagina). Su una palette il vetro prende chiaro o
  scuro dalla palette (`NSAppearance` del pannello, `Theme::glass_dark`), con un velo di `base` a
  0,3 sulle pill e a 0,5 sui popup. Il vetro già disegnato non segue un cambio di stile o di
  aspetto: `Window` lo rifà da capo. Provato coi dati finti sulla barra di prova, davanti a una
  finestra colorata finta (bianco, nero, righe), con Mac scuro: tutte le palette, `clear` e
  `regular`, popup di `audio` e `system`, cambio di tema al volo, interruttore via AX:
  ~18 MB, ~0,1% CPU, 0 processi. Sulla barra vera, Mocha col vetro dal 4/11/2026.
  Costo del vetro (anche di `macos`): la misura animata con l'`animator` fa rifare a ogni frame
  il layout della finestra e il vetro a SwiftUI, ~35 ms per animazione (le viste del vetro sono
  `CASDFLayer` privati di SwiftUI: niente animazione CA della misura). Coi dati veri le pill
  cambiano di 1–2 pt ogni 2–4 s (`system`, cifre proporzionali; `clock` ogni minuto): fino a
  `SNAP` (4 pt) la misura del vetro cambia subito, sopra resta animata; `setCornerRadius` solo se
  cambia. Prova con una pill Lua che cambia ogni secondo, 12 pill: 2 pt da ~4,75% a 0,5% CPU
  (senza vetro 0,13%); 16 pt ancora ~3,5–4,75%. Barra vera: da ~0,7% a ~0,2% CPU, ~21 MB,
  0 processi.
- `docker` a plancia: tutti i container (anche fermi, `?all=1`) per progetto Compose, con ▶ ■ ↻ e
  cestino (secondo clic) per container e ▶ ■ ↻ per progetto, le porte come link a localhost; lo
  spazio su disco (`/system/df`, all'apertura e dopo ogni azione) con la pulizia a due clic di
  immagini (`-a`), container, volumi anonimi e cache di build, più reti e `system prune -a`.
  Azioni con `net::unix_request` (POST/DELETE) in `cx.background`, poi rilettura subito. Provato
  coi dati finti (stati, conferme, note): ~16 MB, ~0% CPU, 0 processi. Da provare con l'utente sul
  Docker vero: le azioni e le pulizie (cambiano lo stato reale).
  Niente più secondo clic (l'utente ha eliminato tutti i container senza volerlo): cestino, riquadri
  del disco, `Pulisci reti…` e `Pulisci tutto…` mostrano al posto della plancia una domanda
  (`Ask`, `Sheet`) con cosa va via per nome e misura, cosa resta, cosa si perde e come riaverlo
  (`docker compose up -d` nella cartella del progetto, da `com.docker.compose.project.working_dir`;
  `docker run`; pull o build delle immagini), `Annulla` e un tasto rosso che dice cosa fa; un clic
  sul tasto entro 0,5 s dalla domanda non vale. Per le pulizie prima rilegge `/system/df` e
  `/networks` (tasto in attesa fino ad allora). Calcolato come Docker: `system prune` toglie anche
  le immagini dei container fermi; `network prune` toglie le reti senza endpoint, anche se un
  container fermo ci sta, che poi non riparte (verificato nel sorgente di moby): la domanda lo
  nomina. Riquadro Container: `N fermi`, non i MB. Tip su ogni tasto a icona (`Ferma db-1`,
  `Riavvia api-1, db-1 e web-1 di shop`).
  Tip nel motore (`Node::tip`, in Lua `tip`): col mouse fermo 0,6 s su un nodo di un popup,
  un'etichetta sotto (sopra se non c'è posto), da una all'altra subito; via a un clic (finché il
  mouse non va altrove), allo scroll e all'uscita. È un figlio `at` della radice del popup, aggiunto
  da `render_popup` dopo la misura, quindi non cambia la misura del popup; testo a capo con
  `ui::wrap`. Solo nei popup, non nella barra né nel peek. Provato coi dati finti sulla barra di
  prova (it/en), con un comando temporaneo che mandava eventi del mouse al popup (tolto): domande,
  annulla, conferma subito ignorata e dopo accettata, tip con ritardo e passaggio: ~22 MB, 0,13% CPU,
  0 processi. Sulla barra vera dal 17/11/2026 (insieme a `devices`): popup coi container veri,
  stats e disco letti (una cache di build vuota diceva `-0 MB`: la somma di niente è -0.0). Da
  provare con l'utente: il mouse vero sui tip, e una pulizia vera.
- `network` a plancia: in cima Wi-Fi (↻ e interruttore) con le reti vicine a riquadri e i servizi
  cablati con l'interruttore, sotto le metriche: la connessione col segnale (o la velocità di
  Ethernet), download e upload con gli ultimi 30 s a barre (contatori a 64 bit di `NET_RT_IFLIST2`),
  la VPN, poi i Dettagli, chiusi finché non si cliccano e poi aperti fino al reload
  (`Rx::disclosure`, in Lua `rb.ui.disclosure`): il link Wi-Fi (velocità e generazione, canale con
  banda e larghezza, SNR, sicurezza: CoreWLAN, senza la posizione), gli indirizzi che un clic copia
  (IP locale col prefisso, router col ping ICMP senza privilegi, IP pubblico con la latenza e il
  provider da ipinfo.io, DNS, MAC privato o no, IPv6). Contatori e link solo a popup aperto, ogni
  secondo; ping (ogni 5 s) e `curl` (una volta per popup) solo coi Dettagli aperti. Dettagli e
  `rb.ui.disclosure` provati coi dati finti sulla barra di prova (clic, riapertura). Provata coi
  dati finti (it/en) e dal vero, sulla barra di prova e su quella vera, su Ethernet; il ping al
  router lì non risponde (`EHOSTUNREACH` sulla barra di prova): quasi certamente il permesso Rete
  locale, che RustyBar non ha (`home` va in HTTPS, non lo prova). Il ping è provato su loopback nei
  test. Con tutti i widget: a riposo ~20 MB, ~0,1% CPU; popup aperto ~24 MB, ~0,6%
  CPU; 0 processi (un `curl` all'apertura dei Dettagli). Da provare dal vero: il link Wi-Fi con la
  Wi-Fi come connessione, il ping sulla barra vera, la copia negli appunti.
- `battery` a plancia: in cima lo stato con la barra della carica (colore dell'icona, segno al
  limite), il limite di carica come slider a scatti (`Rx::steps`, `labels` di `Kind::Slider`, anche
  da Lua: si ferma ai passi, pallini sui passi dopo, etichette 80–100% sotto; disattivato mentre
  Completa carica ora lo sospende) con Completa carica ora sotto; riquadri capacità e condizione,
  cicli su `DesignCycleCount9C`, temperatura e consumo (`PowerTelemetryData`, V×A della batteria)
  letti da IOKit solo a popup aperto, ogni 2 s; l'alimentatore (W, USB-C/MagSafe, V, potenza in
  ingresso). La griglia ora misura ogni riga alla sua altezza. Provata coi dati finti (quattro
  stati, it/en) e coi dati veri sulla barra di prova (lettura sola): ~15 MB, ~0,1% CPU a popup
  aperto, 0 processi. Da provare dal vero con l'utente: trascinare lo slider (cambia il limite).
- `system` a plancia: CPU e GPU affiancate con l'ultimo minuto a barre (30 letture tenute anche a
  popup chiuso, così il grafico è pieno all'apertura), memoria con la barra divisa in app, wired e
  compressa, un riquadro per disco (avvio prima, poi i volumi locali scrivibili visibili, niente
  immagini disco né condivisioni di rete: `getfsstat` con `MNT_NOWAIT`, poi `NSURL` per usato,
  disponibile ed eliminabile come il Finder, ~8 ms; all'avvio, all'apertura e ogni 10 s a popup
  aperto; clic → Finder; `storage_warning`/`storage_critical` 90/95), un solo elenco di app con
  il selettore CPU/GPU/Memoria (`selected`), Monitoraggio Attività e Impostazioni Archiviazione.
  Provato coi dati finti (it/en, scheda Memoria) e coi dati veri sulla barra di prova: uguale alla
  build di prima (14 MB all'avvio, 20 a popup aperto, 19 dopo; stessa CPU), 0 processi a riposo.
  Da provare: un disco esterno vero, il clic su un disco e su Impostazioni Archiviazione.
- `now_playing` (al centro di default): Music e Spotify, perché MediaRemote da macOS 15.4 risponde
  solo ai processi Apple. Stato e traccia dalle notifiche distribuite (`com.apple.Music.playerInfo`,
  `com.spotify.client.PlaybackStateChanged`, registrate con `DeliverImmediately`: RustyBar non è
  mai l'app attiva), il resto e i comandi con Apple event per pid (Automazione; senza prompt finché
  non c'è un clic o il popup). Copertine ridotte con ImageIO a PNG in `~/Library/Caches/rustybar`.
  Popup a player: copertina, avanzamento con seek, shuffle, ⏮ ⏯ ⏭, repeat, volume dell'app,
  preferito (Music), scelta fra le due app. Col notch il gruppo `center` va accanto al notch:
  a sinistra se c'è spazio, se no a destra, se no compatto, se no non si vede (`place_center`,
  con `SLACK` per tornare a un posto migliore). Provato coi dati finti sulla barra di prova col
  notch (sinistra, destra, compatto, nascosto): ~18 MB, ~0,07% CPU a riposo, 0,3% a popup aperto,
  0 processi. Da provare dal vero con l'utente: Music e Spotify veri, il permesso Automazione, i
  comandi; i clic sul popup (i clic sintetici con `postToPid` non arrivano alla barra).
  `other_apps` (spento di default, scelto dall'utente): qualunque app da MediaRemote, dentro
  `/usr/bin/perl` (firmato da Apple, quindi risponde; un nostro binario riceve niente). Un helper
  in Objective-C (`now_playing.m`, compilato da `build.rs` con `xcrun clang`, universal, dentro il
  binario con `include_bytes!`, scritto in `~/Library/Caches/rustybar/now_playing-<hash>.dylib`),
  chiamato da perl come XSUB: `MRNowPlayingRequest` (`localNowPlayingItem`, `localIsPlaying`,
  `localNowPlayingPlayerPath`, `localSupportedCommands`), copertina con
  `MRMediaRemoteRequestNowPlayingPlaybackQueueForPlayer` (320 px, JPEG, base64 in una riga sua),
  comandi con `MRMediaRemoteSendCommand` e `MRMediaRemoteSetElapsedTime`, eventi con
  `MRMediaRemoteRegisterForNowPlayingNotifications` (un cambio di traccia ne manda 6, niente in
  mezzo). `MRMediaRemoteGetNowPlayingInfo` su macOS 26 non risponde mai, neanche in perl. JSON su
  stdout, comandi su stdin; finisce con stdin (reload, quit, anche `kill -9` della barra); se muore
  riparte dopo 5 s, poi sempre più tardi. Terzo player `App::Other`, ignorato quando l'app è Music
  o Spotify. Provato sulla barra di prova: dati finti (solo l'altra app; tre sorgenti), dati veri
  (Spotify trattato per prova come altra app: copertina, testi, ⏮ ⏭ presenti), tre reload (un
  helper solo), `kill -9` dell'helper (riparte), quit. Barra + helper ~23 MB, ~0,2% CPU, helper
  ~4 MB e 0,02 s di CPU, 0 processi nuovi in 60 s. Dal vero con l'utente su Arc (YouTube):
  copertina della pagina, posizione che avanza (`elapsedTimeTimestamp` è un CFAbsoluteTime, non
  una data), solo ⏯ (Arc non dà ⏮ ⏭), pausa, play e seek mandati all'helper (la barra di prova
  vede la pausa e si attenua). Da provare: il clic sui controlli del popup (i clic sintetici non
  arrivano). Sulla barra vera dal 4/11/2026, con `center = ["now_playing"]` e `other_apps = true`
  nei dotfiles: col notch va a sinistra, compatto. A riposo 32 MB in 2 processi (helper ~4 MB),
  0,23% CPU, 0 processi nuovi. Nei primi minuti dopo l'installazione 2,55% a picchi (0,5–4%), con
  l'utente che passava ad Arc per il video; non si ripete: con Spotify, dopo un riavvio, e con
  Arc e Spotify insieme (barra vera e due barre di prova, solo `now_playing` e solo `system`)
  0,1–0,3%, helper 0. Quasi certamente le pill col vetro che cambiano misura al cambio di
  finestra (~35 ms l'una, vedi sopra), non la riproduzione. Con due app che suonano MediaRemote
  ne dà una sola (lì Spotify): per questo l'helper ora riporta tutti i client
  (`MRMediaRemoteGetNowPlayingClients`, per ognuno `MRPlayerPath` con `MROrigin.localOrigin`,
  `GetPlaybackStateForPlayer`, `GetSupportedCommandsForPlayer` e la coda), in una riga
  `{"players": […]}`; il widget tiene l'app che suona, se no quella che mostrava. I comandi però
  macOS li manda solo all'app che chiama in riproduzione, anche con un `MRPlayerPath` completo
  (`GetNowPlayingPlayerForClient`) e `SendCommandToPlayer`: provato, una pausa per Arc fermava
  Spotify. Quindi ogni player ha `active`, l'helper scarta i comandi per un'app non attiva e il
  popup al posto dei tasti dice di comandarla dalla sua app ("macOS manda i comandi a Spotify").
  Provato dal vero con Arc e Spotify insieme (scheda di Arc che resta, pausa per Arc scartata).
  Titolo lungo: il gruppo `center` riceve lo spazio che gli resta accanto (`Rx::spare`, in Lua
  `ctx.spare`; fino al notch, o fino ai lati quando è in mezzo) e `now_playing` lo dà al titolo,
  poi all'artista. `App::widen` ridisegna il gruppo con lo spazio, che segue subito un lato che
  cresce e uno che cala solo oltre 8 pt (`steady_spare`: le cifre di `system`). Se il titolo
  ancora non ci sta e suona, scorre (`Style::marquee`, in Lua `marquee = true`): striscia col
  testo e una copia dopo 32 pt, `CAKeyframeAnimation` su `transform.translation.x` (3 s fermo, poi
  30 pt/s), maschera a gradiente che sfuma a destra e, mentre scorre, a sinistra; tutto nel window
  server, al massimo 60 fps (`preferredFrameRateRange`); niente con Riduci movimento. Il riquadro
  che cambia non lo fa ripartire. Provato coi dati finti sulla barra di prova col notch: la pill
  arriva al notch, scorre, in pausa si ferma coi puntini, da ferma a scorrere e ritorno coi
  reload: ~18 MB, 0,05% CPU, 0 processi. Il costo nel WindowServer non si misura qui (oscilla
  33–43% per altre app); a coppie sembrava ~3 punti mentre scorre, a 60 come senza limite.
  Popup nei colori della copertina, come il player di Android Auto (`palette.rs`, `cover_colors`,
  di default acceso): copia a 64 px con ImageIO in `cx.background` una volta per copertina (pochi
  ms), pixel in Oklab, median cut poi k-means, colori vicini uniti; sfondo dal colore più esteso,
  accento col punteggio di Material (quota della tinta + croma) più la distanza di tinta dallo
  sfondo, e su uno sfondo colorato prima una tinta sua col 5%. Lo schema tiene la tinta e mette la
  luminosità del tema (scuro o chiaro, `Theme::dark`); un test controlla i contrasti. Hover
  espliciti (`th.highlight`), perché quello di default del popup è del tema globale. Sfondo del
  popup a 0,85 sul vetro. Provato coi dati finti sulla barra di prova: Mocha col vetro (Neon Harbor
  blu notte e oro), macOS scuro (Glass Orchard verde), Latte (oro che diventa ocra, per il
  contrasto del bianco sul play). Popup aperto 40 s: ~20 MB, 0,2% CPU, 0 processi (senza i colori
  19 MB, 0,25%). Da provare dal vero: copertine di Music, Spotify e di un'altra app.
- Peek (`Widget::peek`, per ora solo `now_playing`, `hover = true` di default): col mouse fermo
  0,1 s su una pill (0,25 s era lento per l'utente), la pill cresce in giù con quello che dà `peek`
  (qui avanzamento con i tempi e ⏮ ⏯ ⏭ come l'app li prende, o "Si comanda da X"); un clic sulla
  cima apre il popup. Uscendo (anche sulla barra) torna pill dopo 0,2 s, se il mouse non rientra;
  il mouse che torna sulla pill mentre si richiude la fa ricrescere subito. Niente bagliore
  dell'hover sulla pill né sulla cima cresciuta (l'ha chiesto l'utente): un `hover` trasparente
  vuol dire nessuno, nemmeno quello del tema; con `hover = false` torna quello solito. È una
  finestra sua (`SurfaceId::Peek`, al livello della barra) grande già da cresciuta: dentro una card
  con l'aspetto della pill (vetro, velo e bordo della pill anche da cresciuta: l'utente la vuole
  di vetro come la pill, il velo del popup la faceva piatta) che si allarga coi layer e ritaglia
  (`Style::clip`), il contenuto della pill fermo al suo posto (preso dal nodo che la barra ha
  disegnato, `Bar::tree`/`peek_pill`, anche allargato da `spare`). La pill nella barra intanto ha
  opacità 0, senza animazione (`App::instant`). Il vetro, imparato a fotogrammi su righe colorate:
  una `NSGlassEffectView` ad alpha 0 si vede ancora (sotto il peek c'erano due vetri, più scuri),
  e una tolta e rifatta compare scura e si schiarisce in ~0,3 s; quindi il vetro di una pill
  nascosta all'istante va fuori dalla finestra (`PARKED`) e torna senza essere rifatto. Il vetro
  prende una misura nuova dall'`animator` 2–3 fotogrammi dopo i layer: il contenitore dei vetri è
  capovolto come la superficie (`GlassHolder`), così uno che cresce in giù cambia solo misura; il
  vetro del peek ha la misura da cresciuto fin dal primo fotogramma (la card cresce dentro, mai
  fuori dal vetro) e si stringe dietro la card tornando. Alla fine la pill riappare e il peek si
  nasconde nello stesso render (card a opacità 0 e senza vetro, che va via subito); la finestra va
  0,1 s dopo, poi `trim_cache` e `release_memory` come per i popup. Pannelli senza animazione di
  finestra (`NSWindowAnimationBehavior::None`). Cresce dal lato del popup; il gruppo centrale
  accanto al notch verso lo spazio che ha trovato, non sulle pill del suo lato.
  Eventi `PeekOpened`/`PeekClosed` (Lua `peek_opened`/`peek_closed`), `Cx::peek_open`: il tick di
  1 s solo da cresciuta. Provato coi dati finti sulla barra di prova (Mocha col vetro, col notch,
  forma piena e compatta) con `msg peek`, a fotogrammi davanti a righe colorate: nessun fotogramma
  senza pill né con due vetri, il ritorno è un passo solo. A riposo ~16 MB, ~0,07% CPU, 0 processi
  (anche dopo 20 crescite); cresciuta ~18 MB, 0,2%. Una crescita e un ritorno ~125 ms di CPU (il
  popup ~64). Provato dall'utente col mouse vero sulla barra di prova il 4/11/2026: crescita,
  aspetto di vetro, ritorno senza sfarfallio, uscita e rientro veloci. Da provare: clic sui tasti
  e sulla cima, trascinare l'avanzamento.
- Isola del notch (`now_playing`, `notch = true` di default; decisioni di design dell'utente,
  prese con i mockup prima di scrivere codice): sugli schermi col notch il primo widget del
  gruppo `center` può essere un'estensione del notch (`Rx::island`, `Island` con la misura del
  notch, `notch_height` da `safeAreaInsets`): nero, alto quanto il notch (38 pt), con le
  "orecchie" concave in cima (`Style::notch`, `Notch { ear, area }`: maschera `CAShapeLayer` col
  percorso del notch, `notch_path`, stessi punti per ogni misura). `bar_tree` misura prima l'isola
  al minimo (copertina 26 pt + 36 pt di titolo a sinistra, barre a destra) e i lati le fanno
  posto, poi le dà quello che i lati lasciano accanto (`island_spare`, con `steady_spare`); a
  sinistra copertina, titolo e artista (titolo che scorre), a destra le barre (`Kind::Bars`,
  animate nel window server) nel colore più vivo della copertina (`Palette::dark_accent`), in
  pausa ⏸ e copertina attenuata; tema `Theme::notch` (nero anche coi temi chiari). Sotto il mouse
  cresce col peek (anche shuffle e repeat, ora anche nel peek della pill), al clic nel player
  (`Popup { view: None }`: il popup dell'isola è il peek allo stadio `Stage::Popup`), da sola per
  3 s a un cambio di traccia (`Widget::notice`, `Cx::notice`, `watch_track`: non la prima, non
  una pausa, non col mouse sopra, non col popup o il peek aperti). Si muove solo la maschera, con
  una molla (`Surface::spring`, `CASpringAnimation` su `path` dal percorso a schermo; `GROW` con un
  po' di rimbalzo, `SHRINK` senza); il contenuto resta al suo posto e il contenuto di ogni stadio
  ha la stessa chiave, così avanzamento e controlli scivolano dal peek al player. Imparato a
  fotogrammi (video di `screencapture -v`, fotogrammi con AVAssetImageGenerator): una finestra
  che cambia misura mostra i layer già arrivati, senza animazioni; quindi la finestra dell'isola
  ha da subito il posto per tutti gli stadi più il rimbalzo (`island_room`, `OVERSHOOT`) ed è
  larga solo attorno al notch (`Peek::room`), e un layer col notch che segue la molla cambia frame
  senza animazione (se no il nero restava indietro rispetto al contenuto). A riposo, nella barra,
  frame e maschera vanno insieme con l'animazione del render: il percorso di un `CAShapeLayer`
  non si anima da sé, quindi `set_notch` gli aggiunge un'animazione con durata ed ease della
  transazione (prima il nero saltava alla misura nuova quando compariva "fn", chiesto dall'utente
  il 30/11/2026 con una registrazione). Imparato lì anche: un layer aggiunto dentro la transazione
  animata faceva sfumare tutto il genitore da com'era (un secondo anello fermo che svaniva dove
  entrava "fn", in ogni riga dove qualcosa compare accanto a ciò che si sposta); ora si aggiunge e
  si toglie senza azioni, e il layer nuovo sfuma da sé come prima. Provato coi dati finti sulla
  barra di prova col notch vero (spostata a `offset = 640`, lontano dai popup della barra vera,
  davanti a una finestra a righe), a fotogrammi: bordo del nero e anello sempre alla stessa
  distanza, crescendo e tornando, nessun doppione; peek con la molla com'era. 14 MB, 0% CPU,
  0 processi in 20 s. Sulla barra vera dal 30/11/2026, 13:46 (HEAD più solo questo lavoro):
  tutti i widget pronti, isola di `now_playing`; 30 MB in 2 processi, 0,53% CPU nel primo
  minuto, 0 processi in 30 s. Visto dall'utente: va.
  Poi (l'utente, con un'altra registrazione: cambiando app "non si anima nulla e la barra sembra
  scattare") l'isola che passa da un widget all'altro (`deck` con VS Code davanti, `now_playing`
  con un'altra app): il nodo dell'isola ha come chiave il nome del widget, quindi erano due
  layer, uno sfumava via e l'altro compariva alla sua misura. Ora `Node::layer`, la chiave del
  solo layer (quella del nodo resta, per `items`, `drawn`, popup e peek): `bar_tree` dà a
  qualunque isola `shape`, così il nero va da una misura all'altra, ciò che hanno tutte e due con
  la stessa chiave (`fn`, l'anello `sign` della musica, le ali `left`/`right` → `wing`) scivola, e
  il resto sfuma. Provato coi dati finti sulla barra di prova (`center = ["now_playing",
  "deck"]`, `msg trigger deck app=none|vscode`), a fotogrammi; peek di `deck` com'era (un cambio
  d'app col peek aperto lo chiude, come prima). 15 MB, 0% CPU, 0 processi. Sulla barra vera dal
  30/11/2026, 14:02, compilata a parte da HEAD più solo questo lavoro: nella cartella c'erano
  modifiche temporanee di un'altra sessione (`TEMP-SEEK-TEST` in `ipc.rs`, `app.rs`,
  `whatsapp.rs`), finite per un momento nella build installata alle 13:59. 30 MB in 2 processi,
  0,30% CPU, 0 processi in 30 s. Nella finestra il mouse fuori dalla
  forma va alla barra sotto (`on_mouse`); un clic sotto la barra chiude solo il player. Esc non
  c'è: i popup non hanno tasti (servirebbe Monitoraggio input). Coi dati finti ⏮ ⏭ passano per la
  `queue` di `now_playing.json`. Provata coi dati finti sulla barra di prova (col notch vero,
  40 pt sotto): riposo, peek, player, notice, ritorno, a fotogrammi: a riposo ~18 MB, 0,07% CPU;
  peek 19 MB, 0,25%; player 20 MB, 0,2%; dopo 10 crescite 19 MB, 0%; 0 processi. Sulla barra
  vera dal 4/11/2026: attaccata al notch vero (orecchie comprese), a destra tutti compatti tranne
  `notifications`; a riposo (con l'helper di `other_apps`) 25 MB in 2 processi, 0,17% CPU,
  0 processi nuovi (il primo minuto dopo l'avvio 1,5%). Da provare con l'utente: il mouse vero
  (crescita, clic sulla cima, clic fuori, passaggio alla barra sotto), il notice a un cambio di
  traccia vero, le barre col colore di una copertina vera.
- `now_playing` è il primo a compattarsi (l'ha chiesto l'utente: `aerospace` era compatto e
  l'isola no), ma solo se serve: ciò che sta fra i lati, l'isola o il gruppo al centro senza
  notch, è compatto quando così un lato a cui lascia più posto cede meno (`fit` fatto due volte,
  livelli confrontati per lato: l'isola compatta aiuta solo il lato dove si stringe un'ala),
  prima degli `slim_first`; da compatto non prende altro spazio (niente `spare` né `widen`).
  Se i lati cedono lo stesso (con le finestre vere `aerospace` intero non ci sta neanche senza
  isola), resta intero e prende lo spazio che avanza: l'ha chiesto l'utente dopo averlo visto
  compatto per niente sulla barra vera. Torna intero solo con `SLACK` di scarto: da compatto la
  forma intera si misura con ogni lato più stretto di `SLACK` (`Bar::center_compact`). Isola
  compatta scelta dall'utente fra tre mockup: solo la copertina a sinistra (46 pt invece di 89 al
  minimo), barre a destra; titolo e artista nel peek. Il gruppo accanto al notch senza isola
  (`place_center`) è com'era: prende già solo lo spazio che avanza. Provato coi dati finti sulla
  barra di prova col notch (margini 250–360: isola compatta con `aerospace` intero, poi
  `aerospace` compatto e isola di nuovo intera; peek col titolo), senza notch con un ritocco
  temporaneo di `display.rs` (tolto), e al limite con una pill Lua che cambia di 10 pt ogni
  secondo (forme ferme da tutti e due i lati; un reload riparte da capo, `center_compact`
  compreso). Coi dati finti ~17 MB, 0,02% CPU, 0 processi. Sulla barra vera dal 6/11/2026:
  `aerospace` compatto, isola intera con 387 pt a sinistra; 27 MB in 2 processi, 0,35% CPU dopo
  qualche minuto.
- Avanzamento a riposo di `now_playing` (opzione D dei mockup, scelta dall'utente): sulla pill una
  linea dritta sulla parte piatta del bordo in basso (non segue la curva: l'utente la vuole dritta),
  nell'accento del tema, `overlay` in pausa; sull'isola un anello attorno alle barre (più piccole,
  13×10, `Kind::Bars` si stringe in un nodo più stretto) nel colore della copertina, su una traccia
  `surface`. È `Style::trace` (`Trace`: `value` a `at`, `rate` al secondo, `Along::Bottom` o
  `Around`; in Lua `trace = {…}`): un `CAShapeLayer` sopra i figli con `strokeEnd` animato da Core
  Animation fino alla fine della traccia, lineare, a pochi fps (mezzo pixel per fotogramma); un
  render lo rifà solo a pausa, seek, traccia nuova o se è indietro di più di 1 s secondo l'orologio
  di CA (`CACurrentMediaTime`, che si ferma col Mac in stop come l'animazione). Imparato: la
  transazione del render impone il suo ease alle animazioni esplicite aggiunte dentro (la linea
  andava ~4× troppo veloce all'inizio); va aggiunta in una transazione sua, lineare. Nella pill
  cresciuta (peek) la linea sparisce: c'è la barra del peek. Niente per uno stream (durata 0).
  Provato coi dati finti sulla barra di prova (pill in riproduzione e in pausa, misurata la
  velocità; peek), l'isola con un notch finto temporaneo (lo schermo col notch non c'era):
  ~12 MB, 0,07% CPU, 0 processi. Da provare col notch vero e coi player veri (pausa, seek, cambio
  di traccia, risveglio).
- `events` a plancia: in cima l'evento della barra (`featured`: quello in corso che finisce prima,
  finché non comincia il prossimo, se no il prossimo) in un riquadro col colore del conto alla
  rovescia, con orari, calendario (pallino del suo colore) e luogo, invitati che hanno accettato,
  avanzamento se è in corso e `Partecipa a Google Meet`; clic sul riquadro → Calendario. Sotto gli
  eventi di tutto il giorno come chip, poi tutti quelli con l'orario: barretta del colore del
  calendario, inizio sopra la fine, titolo sopra calendario · luogo, i passati attenuati e una riga
  rossa all'ora di adesso dopo quelli cominciati; `Apri Calendario…` in fondo. Da EventKit anche
  nome e colore del calendario (`NSColor` in sRGB, feature `objc2-app-kit` di `objc2-event-kit`),
  luogo (non un link) e partecipanti. Con i dati finti i clic non fanno niente. Provato coi dati
  finti (it/en, prossimo e in corso, titoli lunghi, chip su due righe): ~16 MB, ~0,1% CPU, 0
  processi, popup aperto o chiuso. Da provare dal vero con l'utente: colori dei calendari veri,
  i clic (riquadro, Partecipa, righe, chip).
- `events`, la chiamata con l'account dell'evento (l'utente il 4/12/2026: una riunione aperta
  dalla barra entrava in Dia con l'account personale, non con quello che l'ha in calendario): il
  link era aperto senza `authuser`, e Google prende il primo account del browser. Ora
  `?authuser=<indirizzo>` (`account`, `join_link`): l'indirizzo dell'utente fra gli invitati, poi
  come organizzatore, poi il nome dell'account del calendario se è un indirizzo; senza, il link
  com'era. `meet` resta senza parametri (lo confronta `meet_title`). Sulla barra vera dal
  4/12/2026 (HEAD più solo questo lavoro), provato dall'utente in Dia: va. Vale solo con
  l'account nello stesso profilo del browser.
- `notifications`, ignorare senza aprire: una ✕ in fondo a ogni riga di app e di crash (il resto
  della riga apre, come prima) e `Ignora tutte` sotto quando le righe sono almeno due. Un badge
  ignorato resta nascosto (dal conto verde, dal popup e dai pallini di `aerospace`) finché non sale:
  il widget tiene l'etichetta che aveva e, a ogni cambio del Dock, la abbassa se scende e la
  dimentica se il badge sparisce o sale (il pallino di Slack conta meno di ogni numero). Nei default
  (`badges.dismissed`, bundle → etichetta), non coi dati finti; i crash come all'apertura
  (`crashes.seen`). Popup rimasto vuoto: si chiude. Azioni per bundle, non per indice (`app:<bundle>`,
  `dismiss:<bundle>`); coi dati finti apertura dell'app e di Console non fanno niente. Provato coi
  dati finti sulla barra di prova, con clic veri: ✕ di Slack e del crash, `Ignora tutte` con e
  senza Homebrew (popup chiuso, widget via dalla barra). Da provare dal vero: un badge vero che
  torna, e che resta ignorato dopo un reload.
- `claude` in una pill sola (slim o compatto): l'account i cui numeri sono saliti per ultimi
  (quello in uso: sessione o settimana più alte, o una finestra nuova cominciata con qualcosa
  dentro; non i numeri vecchi di una lettura fallita né un altro login), ricordato nei default
  (`claude.latest`, per config dir) così resta dopo un reload; la sessione più impegnata finché
  nessuno sale, o se quell'account non ha numeri. Provato coi dati finti (`latest` in
  `claude.json`, e senza) e, coi dati veri sulla barra di prova, col valore scritto a mano nei
  default (poi tolto). Da provare dal vero: il passaggio da un account all'altro usandoli.
  Il piano viene dal profilo che Claude Code tiene in `.claude.json` (`oauthAccount.organizationType`,
  `claude_max` → `Max`, più il multiplo dal rate limit tier: `Max 5×`), non da `auth status`, che
  tiene il piano del login (diceva `pro` dopo il passaggio a Max). Provato coi dati veri sulla barra
  di prova: Pro, Team, Max 5×.
- `claude` senza l'account di `~/.claude` (l'utente l'1/12/2026: non ha più quell'account e la
  pill non si toglieva: era fissa nel codice, `accounts` aggiunge soltanto): `default_account =
  false` lo lascia fuori quando `accounts` ne ha altri (da solo resta), interruttore nella pagina
  delle impostazioni. Sulla barra vera dall'1/12/2026 (HEAD più solo questo lavoro), nei dotfiles
  in `rustybar.local.toml`: due account, `ready` su tutti e due gli schermi. Da provare:
  l'interruttore nella pagina (non aperta), l'aspetto visto dall'utente.
- Sessioni di Claude Code sulle pill di `claude` (chieste dall'utente l'1/12/2026: «mostrasse
  animatamente se claude ha una sessione in esecuzione, quante, e se qualcuna ha bisogno di un mio
  input»; forma scelta da lui fra tre mockup: C, anello e mano; e la pill che cresce). Fonte:
  il file che ogni sessione tiene in `<config dir>/sessions/<pid>.json` (`status` `busy`, `idle`
  o `waiting` con `waitingFor`: `input needed`, `dialog open`, `sandbox request`…; `name`, `cwd`;
  `spare` per quelle tenute calde dall'app desktop), visto dal vero anche per le sessioni
  dell'app desktop (una domanda aperta scrive `waiting`/`input needed`). `sessions.rs`: un thread
  con kqueue sulle cartelle, su ogni file (riaperti a ogni giro: non si sa se sono riscritti o
  rinominati) e sui processi delle sessioni al lavoro (`EVFILT_PROC`/`NOTE_EXIT`: un crash lascia
  il file su `busy`); un file letto a metà vale quello di prima; niente timer né processi. Pill:
  dopo i numeri l'anello (`Kind::Spinner`) nel colore dell'account con quante lavorano, una mano
  gialla con quante aspettano, e `Kind::Pulse` (nuovo nel motore: una linea lungo il bordo del
  nodo che sfuma e torna, nel window server) gialla sulla pill; ogni pill il suo account, la pill
  unica tutte. `Widget::notice`: nome della sessione, cosa aspetta, scintilla dell'account, quando
  una comincia ad aspettare (non alla prima lettura); con più pill cresce tutto il gruppo. Popup:
  le sessioni al lavoro sotto ogni account. `sessions = false`, `session_notice = false`
  (interruttori nella pagina). Dati finti: `sessions` in `claude.json`, `msg trigger
  claude_sessions account=N working=N waiting=N`. Provato coi dati finti sulla barra di prova
  (pill, crescita sullo schermo del mouse, popup) e coi dati veri in sola lettura (due account:
  1 al lavoro e 1 in attesa, come dicevano i file): 14 MB, 0,05% CPU, 0 processi in 20 s. Sulla
  barra vera dall'1/12/2026, 11:57 (HEAD più solo questo lavoro): anello col 2 sull'Odyssey e
  sulla pill unica slim del MQ16AHE. Da provare: il notch, gli interruttori
  nella pagina (non aperta), una richiesta di permesso vera (quale `waitingFor` scrive), una
  sessione del terminale, lo screenshot del README da rifare.
- Sessioni che aspettano una decisione, e il clic su una sessione (l'utente il 4/12/2026: «se ci
  sono due sessioni di claude in attesa la manina mi mostra sempre 1»; «dal popup […] cliccare
  sulla sessione e mi riporta nell'app giusta nella sessione che ho cliccato»). Le due che non
  contava avevano finito il turno chiedendo una scelta: l'app desktop le mette in *Needs input*,
  ma il loro file dice `idle` (Claude Code scrive `waiting` solo per una domanda o un permesso
  aperti: `requires_action` → `input needed` per AskUserQuestion e i `dialog:`, `permission prompt`
  per il resto). L'app lo scrive nel suo record della sessione,
  `<dati dell'app>/claude-code-sessions/<account>/<org>/<hostSessionId>.json`:
  `postTurnSummary.status_category = "blocked"`, valido se `postTurnSummaryFor` è
  `lastAssistantUuid` (il riassunto arriva qualche secondo dopo il turno) e non `isArchived`. La
  cartella dei dati è quella del Claude Code che l'app esegue (`proc_pidpath` del pid della
  sessione, fino a `/claude-code/`): una copia dell'app per account (`--user-data-dir`),
  ciascuna con la sua. `sessions.rs` legge e segue (kqueue, riaperto a ogni giro) il record solo
  delle sessioni `idle` dell'app; `Session::waiting = DECISION` («Aspetta una tua decisione»
  nella crescita). Clic su una riga del popup (`session:<pid>`): `call::app_of` risale dal pid
  alla copia dell'app (sessione → `disclaimer` → Claude), la porta davanti e le manda per pid
  l'Apple event `GURL` con `claude://claude.ai/epitaxy/<hostSessionId>` (il link che l'app dà alle
  sue sessioni; `open` lo darebbe a una copia qualsiasi); per una sessione del terminale, il
  terminale. Provato: test (record, `idle` → decisione con il record riscritto per rinomina →
  al lavoro), coi dati veri in sola lettura sulla barra di prova (✋2 su un account, ✋1
  sull'altro, popup con le tre) e sulla barra vera dal 4/12/2026, 9:36 (HEAD `88df110` più solo questo lavoro):
  ✋3 sulla pill unica slim; il thread delle sessioni si sveglia ~ogni 5 s per ~2 ms. Il `GURL`
  per pid provato a mano (da `osascript`) sulla copia di un account: apre la sessione. Il clic dalla barra
  provato dall'utente il 4/12/2026 («Sì, funziona»), col permesso Automazione per Claude dato.
  Da provare: una sessione del terminale; lo screenshot del README (righe del popup alte 24
  invece di 22).
- La decisione conta solo finché il turno non è visto, come il pallino giallo dell'app (l'utente
  il 4/12/2026: «le due sessioni che mi dice che sono in attesa di risposta in realtà non sono in
  attesa di risposta», «il pallino non è giallo come nel caso di una sessione con una decisione da
  prendere»: una aspettava una sessione annidata al lavoro, l'altra un passo dell'utente più
  avanti). Il riassunto dice `blocked` per qualsiasi attesa dell'utente, e resta. Dal codice
  dell'app (`ion-dist.asar`, la barra laterale): una sessione aspetta se ha un permesso o una
  domanda aperti, oppure se il riassunto dice `blocked` o `need_input`, il worker non lavora e la
  sessione è fra le non lette. Le non lette sono `epitaxy-unread-v1` nel localStorage di claude.ai
  della copia dell'app (`<dati dell'app>/Local Storage/leveldb`, `{"state":{"unreadIds":[…]}}`).
  Un turno finito ci va solo se la sessione non è a schermo, ed esce quando l'utente la apre (o la
  segna come letta). `lastFocusedAt` del record non basta: si aggiorna solo quando la sessione
  diventa visibile. Il menu del Dock dell'app conta invece solo i permessi aperti. `src/leveldb.rs`
  legge il valore più nuovo di una chiave fra le tabelle `.ldb` (blocchi Snappy, decompressi a mano)
  e il `.log`: vince il numero di sequenza più alto, senza MANIFEST; un file sparito durante la
  lettura dà `Err` (si tiene il valore di prima). `sessions.rs` lo legge e lo segue (la cartella e
  i `.log`) solo quando una sessione `idle` ha il riassunto che chiede: l'app ci scrive circa ogni
  30 s mentre si lavora. Provato: test (Snappy, tabelle con e senza Snappy, log su più blocchi,
  cancellazione, scrittura a metà; UTF-16 e Latin-1; decisione non vista → vista → al lavoro),
  coi dati veri in sola lettura (elenco vuoto in tutte e due le copie, come i pallini) e sulla
  barra vera dal 4/12/2026, 14:07 (HEAD `6409601` più solo questo lavoro): niente manina per le
  due, 27 MB di footprint, 0,4% CPU in un minuto, 0 processi. Da provare dal vero: un turno che
  finisce chiedendo mentre la sessione non è a schermo (manina, poi via quando la si apre).
- Sessioni finite e da vedere (l'utente il 15/12/2026: «apparissero anche le sessioni con il pallino
  blu, ovvero quelle che hanno finito ma che ancora devo visualizzare»): dopo anello e mano un
  pallino blu con quante sono, nel popup `Da vedere` (le ultime 5 per account, poi `Altre N da
  vedere`), clic come le altre; niente crescita della pill. Regola dell'app (`ion-dist.asar`):
  `ready` (blu) = in `unreadIds`, non archiviata, non al lavoro, non in attesa, senza errore;
  `awaiting` giallo, `error` rosso (riassunto `failed` o `error` nel record: fuori dal conto).
  Imparato: l'app chiude il processo di una sessione ferma da un po' (`teardownIdleProcess`), e col
  processo va via il file in `sessions/`; quindi si parte dalla lista dell'app, non dai file, anche
  per la mano (prima una decisione il cui processo era finito spariva dal conto). `sessions.rs`: i
  file dicono chi lavora o aspetta un permesso e quale copia dell'app è dell'account (`home`, dal
  programma della sessione; ricordata nei default, `claude.app.<config dir>`); `app` dice se quella
  copia è aperta e il suo pid, da chi ha il lock `fcntl` di `Local Storage/leveldb/LOCK`
  (`F_GETLK`; `SingletonLock` sul Mac non c'è); la lista si segue sempre, riletta solo se i file del
  LevelDB sono cambiati, e così i record. La lista arriva su disco da 4 a 26 s dopo la fine del
  turno (visto dal vero); per farla sparire subito vale anche `lastFocusedAt` > `lastTurnEdgeAt`
  nel record (a schermo dopo la fine), tranne per quelle segnate a mano (`explicitUnreadIds`), e una
  aperta dal popup è vista per 90 s (`OPENED`). Una finita mentre è a schermo con l'app in secondo
  piano l'app la tiene in `endedUnseenId`, senza pallino: fuori dal conto, come nell'app. Provato:
  test; coi dati finti sulla barra di prova (pill e popup, screenshot del README rifatto): 17 MB, 0%
  CPU, 0 processi in 20 s; coi dati veri in sola lettura, 4 minuti
  accanto alla lista dell'app (due blu, due gialle, una col processo già chiuso, una aperta
  dall'utente e sparita subito): 71 ms di CPU in 240 s. Sulla barra vera dal 15/12/2026, 9:45 (con
  `keep`): 24 widget pronti, primo frame 87 ms, 30 MB in 2 processi, 0,66% CPU, 0 processi in 30 s;
  lì una sessione ancora nella lista ma già aperta dall'utente non era contata, come deve. Da
  provare: il pallino blu visto sulla barra vera, il clic su una riga `Da vedere`. Imparato anche:
  avviare una barra di prova durante una chiamata rende il tasto della dettatura preso da quella
  vera (`keymap::tidy`); lo riprende con `msg reload` su quella vera.
- `Kind::Spinner` a cometa (l'utente l'1/12/2026: «non mi piace l'animazione degli spinner»,
  di tutta la barra: `claude`, `deck`; scelta fra cinque mockup). Prima tre quarti di anello a
  giro costante. Provati i raggi di macOS (otto, accesi in giro): a 12 pt su uno schermo 1x
  sono troppo sottili, l'utente non li ha voluti. Ora un anello tenue (colore a 0,25) sempre
  visibile e sopra un arco corto pieno (0,26 del giro) che corre, più veloce a metà (0,9 s,
  ease 0.5, 0.15, 0.5, 0.85), tratto un sesto e mezzo del diametro; sempre nel window server.
  Provato coi dati finti sulla barra di prova a fotogrammi (senso orario): 13 MB, 0,05% CPU,
  0 processi in 20 s. Sulla barra vera dall'1/12/2026, 12:10 (HEAD più le sessioni di `claude`
  e questo): 33 MB in 2 processi, 0,40% CPU, 0 processi in 30 s. Da vedere con l'utente: lo
  spinner del deck di VS Code con un task vero.
- Poi, lo stesso giorno, tre cose che all'utente non piacevano. (1) La cometa che accelera a
  metà giro: ora a velocità costante, 0,8 s a giro, fino a 60 fps (scelta sua fra quattro
  mockup). (2) Il bordo dell'attesa «illumina solo le curve e si vede poco»: il bordo di un
  layer è disegnato sopra i suoi sottolayer, quindi quello della pill copriva la metà esterna
  della linea di `Kind::Pulse` sui tratti dritti; ora `Pulse` ha `inset` (qui `pill_border`), è
  di 2 pt e scende a 0,15 (scelta sua: W3, bordo spesso). (3) La crescita «prende entrambe le
  pill e glitcha»: il motore faceva crescere il nodo intero del widget, con le pill dentro una
  card da pill. Ora `Widget::notice_part` dice quale figlio del nodo cresce (`claude`: la pill
  dell'account, `account-N`): `App::growing_part`, `pill_tree` prende quel figlio e il suo
  posto (`Layout::place` del nodo), e nella barra si nasconde solo lui; le altre restano dove
  sono. Solo per il notice. La card, più larga della pill, copre un pezzo di quella accanto,
  come ogni peek. Provato coi dati finti sulla barra di prova col tema della barra vera (Mocha
  col vetro), a fotogrammi: bordo intero che respira, solo la pill verde che cresce e torna.
- La cometa sulla barra vera non girava ancora a velocità costante (l'utente, lo stesso giorno):
  l'animazione dello spinner era aggiunta dentro la transazione del render, che le impone il suo
  ease anche se l'animazione dice lineare (già imparato con `Style::trace`): ogni giro partiva e
  finiva piano. Era così dalla prima versione di `Kind::Spinner`. Ora è aggiunta in una
  transazione sua, lineare. Misurato su un video dello schermo (`screencapture -v -V 4 -D 2`:
  non registra un rettangolo piccolo con `-R` e non sovrascrive un file che c'è; fotogrammi con
  AVAssetImageGenerator, angolo dell'arco attorno al centro): prima il giro in ~0,25 s e poi
  fermo ~0,5 s, a ogni giro; dopo 0,80 s a giro, in media a 12° da un giro costante (il rumore
  della misura a 1x). Le catture singole non bastano: il loro ritardo è incerto quanto un
  giro. `Kind::Bars` e `Kind::Pulse` sono aggiunte ancora dentro la transazione (non guardate).
- `system` cede prima di `claude` (l'ha chiesto l'utente: `claude` conta di più): `slim_first`
  di default `audio`, `system`, `claude`, e la forma slim di `system` è quella compatta (solo la
  memoria). L'ordine di `fit` dice cosa conta meno, non cosa deve cedere: quando un passo serve
  comunque, quelli prima tornano indietro se lo spazio basta, dal più importante, con `SLACK` se
  non erano già tornati (`Given`, ordinato su quanto ha ceduto il lato: il confronto del gruppo
  centrale compatto lo usa). Vale per tutti i passi: anche un widget lontano dal bordo torna
  intero quando uno più vicino è diventato compatto e lascia lo spazio. Provato coi dati finti
  sulla barra di prova sullo schermo esterno (1920 pt): `system` solo memoria con `claude`
  intero, poi `claude` in una pill con `system` intero, poi entrambi; stati fermi su tutti e due
  gli schermi: ~23 MB, 0,03% CPU, 0 processi. Sulla barra vera dal 10/11/2026 (build fatta da
  HEAD più solo questo cambiamento): sullo schermo esterno `system` e `claude` interi (solo
  `audio` slim; prima `claude` era in una pill); sul MacBook `system` e `claude` slim, `audio`
  compatto (prima compatti anche `home` e `docker`). Forme ferme per minuti (cambiano solo le
  larghezze di `system` e `front_app`); primo frame 33 ms; 27 MB nel primo minuto, 0,63% CPU;
  poi, con l'utente che cambiava app, 34 MB e 1,23% (il vetro di `front_app`), ma 10 s di
  `sample` ~0,3%; 0 processi.
- `devices` (chiesto dall'utente, come il widget `devices` di rustybar-windows, non di
  SketchyBar; non nel layout di default): le batterie di mouse, tastiere, trackpad, controller e
  cuffie. Pill: i collegati sotto `low` (20), i tipi di `pinned`, o tutti con `always`; per
  ognuno tipo, nome corto (`short_name`: senza proprietario, marca e parole generiche; `names` per
  i propri), barretta e numero col colore del livello, fulmine in carica, righe sottili fra uno e
  l'altro; compatta tipi, barrette e fulmini; quelli che dormono attenuati. Popup: un riquadro per
  collegato (badge del tipo, nome, marca · collegamento · stato, livello grande, una barra per
  parte: metà di una tastiera divisa, auricolari e custodia; tinta quando è basso), poi
  `Non collegati`, poi Impostazioni Bluetooth. Due fonti: l'elenco degli accessori di macOS
  (`IOPSCopyPowerSourcesByType(4)`, lo stesso di `pmset -g accps`: Bluetooth, BLE col servizio
  batteria, cuffie HFP, AirPods per parte) letto sul main thread (~0,1 ms) alle notifiche di
  powerd (`notify_register_dispatch` su `accpowersources.attach/.source/.timeremaining` e
  `powersources`, che su un MacBook arriva ogni minuto); e `hid.rs`, i protocolli di Windows
  portati su IOKit HID (Razer a feature report da 90 byte, Logitech HID++ 2.0 con i registri di
  Bolt e Unifying, ROG `12 01`/`12 07`, Steam Controller report 0x43) in `cx.background`:
  all'avvio, 1 s dopo che IOKit dice che un'interfaccia di quei produttori va o viene, al
  risveglio, all'apertura del popup e ogni 5 minuti se ce n'è una. Solo le interfacce di quei
  quattro produttori, aperte senza esclusiva, mai una con una collezione tastiera (1,6)/(1,7):
  così niente richiesta di Monitoraggio input. Sony e Xbox li lascia a macOS (gamecontrollerd),
  non provato. Un dispositivo visto da tutte e due le fonti (stesso produttore e tipo) compare
  una volta sola. Provato coi dati finti (it/en, screenshot del README) e coi dati veri sulla barra
  di prova (`always = true`): trackpad Apple, occhiali audio BLE e una tastiera ROG in Bluetooth
  da macOS, nessuna richiesta di permessi; dietro un ricevitore o un cavo una tastiera Razer è
  trovata (14 ms) ma risponde 4 (timeout) e va in `Non collegati`. ~15 MB, 0,02% CPU, 0 processi
  in 60 s; apertura e chiusura del popup ~50 ms di CPU; primo frame 36–43 ms. In 30 minuti nessun
  livello è cambiato: da provare che `accpowersources.*` arrivino a un cambio di livello. Da
  provare con l'utente: la tastiera Razer (cavo o HyperSpeed, accesa), il ricevitore ROG,
  ricevitori Logitech, controller in macOS, AirPods (parti raggruppate), la pagina delle
  impostazioni. Sulla barra vera dal 17/11/2026 (nei dotfiles prima di `battery`, opzioni di
  default; build HEAD + docker + devices): pronto su tutti e due gli schermi, lettura dei
  ricevitori 49–252 ms sul thread; 31 MB in 2 processi (con l'helper di `now_playing`), 0,32% CPU
  nel primo minuto, che ha 2 processi brevi all'avvio; poi 70 s senza nessuno.
  Icone dei modelli (chieste dall'utente): Magic Mouse `magicmouse.fill`, Magic Trackpad e Magic
  Keyboard disegnati in `gfx` nello stile di `magicmouse.fill` (SF Symbols non li ha, nemmeno fra
  quelli privati), riconosciuti dal vendor Apple o dal nome; occhiali (per macOS un `Headset`) dal
  nome, `eyeglasses`. Gli schermi dell'utente sono a 1x: l'unità è `size / 14` arrotondata ai
  pixel, tasti da 2 unità a 1 di distanza (la prima versione, 7 colonne in 22 pt, a 1x era
  sfocata). Provati coi dati finti sulla barra di prova (pill a 1x ingrandita, badge del popup) e
  sulla barra vera dal 17/11/2026 (trackpad e occhiali; la ROG resta `keyboard.fill`).
  In carica senza che lo dica: via BLE (la ROG col cavo a un caricatore, non al Mac) macOS ha solo
  il livello, senza `Is Charging` e con `Power Source State` = `Battery Power`. Quindi `rising`:
  un dispositivo che non lo dice (`says_charging`) è in carica dal secondo passo in su, ognuno
  entro `STEADY` (15 minuti) dal precedente, finché un passo non arriva in tempo, il livello
  scende o è al 100%; senza la chiave, `AC Power` vale in carica. Prima bastavano 2 punti sopra il
  minimo, fino alla discesa: un mouse Logitech a pila AA via BLE (mai in carica) era a 100% e in
  carica, per un solo salto in su (una pila a riposo si riprende) che a 100% non scendeva più.
  Sulla barra vera dal 17/11/2026: il mouse a 100% senza fulmine. Da riprovare: la ROG al
  caricatore (il fulmine ora dopo due passi in su, ~2 minuti).
  Il fulmine resta anche nella forma compatta (senza, da compatta la carica non si vedeva). Provato
  sulla barra vera dal 17/11/2026 con la ROG al caricatore (sale di 1–3 punti al minuto): dopo un
  riavvio, che azzera la memoria, fulmine in pill e popup ("in carica") entro 5 minuti.
  Lofree (chiesto dall'utente il 25/11/2026: la Hyzen67 col dongle 2.4G, `388D:0025`, non c'era):
  protocollo letto dal driver web (hyzen.lofree.tech, WebHID): report 4 della collezione
  `FF1C`/`92`, 63 byte; una domanda è inizio (`00 00 01`), comando, fine (`00 00 02`), ognuno con
  la sua risposta; `AA` dice se la tastiera c'è (0 = dongle da solo), `1A` il livello (byte 8 col
  report id davanti). Quel report sta sull'interfaccia coi tasti (NKRO, report 5), l'altra
  (consumer, feature di 64 byte) dà solo zeri, e senza aprire IOKit risponde `NotOpen`: quindi
  `Port::open_keys`, solo con Monitoraggio input già dato (`IOHIDCheckAccess`, che non chiede
  niente), e l'`Inbox` tiene solo il report 4 (i tasti sono scartati all'arrivo). Senza permesso
  `Found::locked` e nel popup la riga `Leggi la batteria di …` (`IOHIDRequestAccess`, poi le
  Impostazioni). RustyBar il permesso l'aveva già: sulla barra di prova (dati veri, `always`)
  pill e riquadro `HYZEN67 77% · Lofree · ricevitore`, lettura 84 ms, 16 MB, 0,05% CPU,
  0 processi in 20 s. Col cavo (`0024`, provato con l'utente lo stesso giorno) `AA` risponde 0
  ma `1A` dà il livello: lì non si chiede `AA`, e la tastiera è in carica (fulmine). Dongle e
  cavo hanno la stessa chiave (`lofree:<nome>`), così il dongle lasciato dentro non è una seconda
  tastiera. Il byte dopo il livello è 1 sia col dongle sia col cavo: non usato. Sulla barra vera
  dal 25/11/2026 (build dell'albero di lavoro, col lavoro non committato delle altre sessioni):
  `HYZEN67 77%` col fulmine, col cavo; 31 MB in 2 processi, 0,43% CPU nei primi 30 s. Da
  provare: la riga senza permesso (mai vista), la tastiera spenta o che dorme dietro il dongle,
  il fulmine col dongle e il cavo di ricarica insieme (lì non c'è).
  `rustybar msg devices` (per il plugin Deck Kit dello Stream Deck, che sul Mac aveva solo
  `pmset -g accps` e quindi non la Hyzen67): la lista del widget in JSON (`LISTING`, aggiornata
  da `publish` quando cambia), così il plugin non deve chiedere Monitoraggio input a nome di
  Stream Deck. Provato dal vero: barra vera e plugin (`battery.js`) con `HYZEN67 82%` in carica.
  Poi, passando dal cavo al dongle, la barra la dava inattiva mentre l'utente scriveva: la
  lettura 1 s dopo l'arrivo del dongle lo trova da solo (la tastiera ci mette qualche secondo ad
  agganciarlo) e la successiva era dopo 5 minuti. Ora chi non risponde è richiesto dopo 4, 10 e
  30 s (`RETRY`, da capo a ogni interfaccia che va o viene e al risveglio), poi ogni 60 s
  (`AGAIN`) solo se ha già risposto dall'avvio. Il byte dopo il livello è la carica: 1 col cavo,
  0 col dongle senza cavo (col dongle vale quello). Sulla barra vera: `HYZEN67 89%` col dongle,
  anche nel plugin. Da provare con l'utente: il passaggio cavo → dongle visto dal vivo, la
  tastiera che dorme e si sveglia, il fulmine col dongle e il caricatore.
  Poi (26/11/2026) l'utente ha visto la tastiera, ferma da un po', accendersi da sola: la
  domanda al dongle la sveglia. Visto così: ferma 25 minuti rispondeva a ogni lettura (ogni 5
  minuti), e 2 minuti e mezzo dopo una lettura non rispondeva più (`AA` = 0: dorme). Ora
  (`LOFREE_AWAKE`, `LOFREE_LAST` in `hid.rs`) dietro il dongle si chiede solo entro 60 s da un
  tasto (di qualunque tastiera, `CGEventSourceSecondsSinceLastEventType`, senza permessi) o se
  non le si è mai chiesto dall'avvio; se no vale l'ultima risposta, anche quando era nessuna.
  Col cavo si chiede sempre. Dopo un riavvio della barra con la tastiera che dorme compare
  entro 5 minuti dal primo tasto (`AGAIN` non vale per chi non ha mai risposto). Sulla barra
  vera dal 26/11/2026, 10:49. Da provare con l'utente: che non si accenda più da sola.
  Poi per ogni ricevitore (chiesto dall'utente lo stesso giorno), al posto di quello solo di
  Lofree: `awake` in `pass` (Razer, Logitech, ROG, Lofree; non Valve, che ascolta soltanto)
  rende ciò che il produttore ha risposto l'ultima volta (`ASKED`) se le interfacce sono le
  stesse e `ask` dice di no: si chiede se uno dei suoi dispositivi è stato usato da meno di
  `AWAKE` (60 s; tasto per una tastiera, movimento, clic o scroll per un mouse, qualunque cosa
  per gli altri o per un ricevitore senza niente), è in carica o sul cavo, o aspetta il
  permesso. Un mouse e una tastiera sullo stesso ricevitore si chiedono insieme. Sulla barra
  vera dal 26/11/2026, 10:55 (`HYZEN67 61%` alla prima lettura). Gli altri ricevitori non
  provati: l'utente non ne ha collegati.
- Senza notch il gruppo `center` non è più fisso a metà (l'utente vedeva pill compatte e la `⋯`
  a destra con ~190 pt liberi a sinistra, sul monitor da 1920 pt): i lati si dividono lo spazio
  che lascia (`Room::Shared`, una corsia sola come senza gruppo centrale; prima `Split`, metà
  ciascuno), e il gruppo resta in mezzo finché può, poi si sposta verso il lato che ha posto,
  quanto basta (`center_x`). Per il titolo prende tutto lo spazio fra i lati (`spare`), e il peek
  cresce lontano dal lato a cui si appoggia (`Bar::lean`). Col notch non cambia niente. Provato
  coi dati finti sulla barra di prova accanto alla build di prima, stessa config dei dotfiles:
  sul MQ16AHE (1920 pt) nessun widget nella `⋯` (prima cinque), `now_playing` compatto contro
  `home`; sull'Odyssey (5120 pt) `now_playing` intero con l'artista, `system` e `claude` interi
  (prima compatto, con `claude` e `audio` slim); peek della pill compatta verso sinistra. ~21 MB,
  0,03% CPU, 0 processi in 60 s; primo frame 36 ms. Sulla barra vera dal 17/11/2026 (build del
  working tree, con dentro il lavoro su `gfx.rs` che un'altra sessione stava facendo): sul MQ16AHE
  niente `⋯` e `home`, `network` e `clock` di nuovo interi; sull'Odyssey tutto intero,
  `now_playing` di 511 pt; 27 MB in 2 processi, 0,33% CPU nel primo minuto, 0 processi.
- Chiamate in `now_playing` (chieste dall'utente; scelte con i mockup: a riposo nome, videocamera e
  microfono; mic, videocamera, mano, mostra la chiamata, Esci; l'isola cresce da sola solo
  all'inizio di una chiamata): `call.rs` (Slack, Teams) e `meet.rs` (Meet).
  Meet con un'estensione Chromium di RustyBar (`extension/`, MV3, nell'app in
  `Contents/Resources/extension`; caricata non pacchettizzata dall'utente): lo script nella pagina
  di Meet trova i tasti da `data-is-muted` e dai nomi delle icone Material (`call_end`,
  `back_hand`), indipendenti dalla lingua, e guarda la pagina con un `MutationObserver` (al più ogni
  200 ms), quindi niente timer; la mano solo nella barra dei controlli (l'antenato di Esci con i
  `data-is-muted`): fuori c'è un'altra `back_hand` che apre i partecipanti. La mano alzata Meet la
  dice solo con l'etichetta (`Alza`/`Abbassa la mano`, nella lingua della pagina; niente
  `aria-pressed`): alzata, il tasto ha altre classi al posto di alcune di quelle con cui è fatto
  (`data-idom-class`), come il microfono da muto; visto a confronto di due dump, alzata e no.
  Installata o ricaricata (↻ sulla scheda o Aggiorna in `chrome://extensions`), l'estensione si
  mette da sola nelle schede di Meet aperte (`scripting`), senza ricaricare la riunione; la copia
  vecchia si ferma (per versione: il worker ascolta la più nuova di una scheda). Ogni cambiamento
  dell'estensione alza `version` nel manifest: alla prima linea (`hello`) la barra confronta la
  versione con quella dell'app e, se è più vecchia, le chiede di ricaricarsi dalla sua cartella
  (`chrome.runtime.reload`), una volta per versione; `rustybar msg trigger meet_reload` la ricarica
  senza cambiare versione. Dia ricarica davvero solo con la ↻ della scheda dell'estensione, non con
  quella della pagina. Nessun permesso per 127.0.0.1: Local Network Access di Chromium 158 (Dia)
  lascia passare il WebSocket del worker anche senza. Lo script parla col worker con una porta solo
  sulla pagina di una riunione (prima, durante e dopo la chiamata: così `call_dump` arriva anche a
  una pagina che non legge come chiamata), il worker tiene un WebSocket con la barra
  (`ws://127.0.0.1:47823/meet`, riprova 1→10 s, un messaggio ogni 20 s perché Chrome non lo fermi)
  solo finché una scheda è lì. I tentativi rifiutati mentre la barra riparte finiscono negli Errori
  della scheda dell'estensione (il browser li scrive comunque): innocui. Nella barra `meet.rs`: un server avviato una volta per processo, un thread per linea che
  aspetta il messaggio dopo (niente in mezzo), handshake RFC 6455 con `CC_SHA1`, solo con l'`Origin`
  dell'estensione (id `palkoaepeohmdiehbgmiglbndcebomlk`, fisso per la `key` del manifest); il
  browser dall'altra parte come fa `lsof` (`proc_pidfdinfo` di ogni processo, il socket TCP da
  quella porta a 47823: ~10 ms una volta per linea), poi `call::app_of`. Un reload chiede di nuovo
  lo stato alle linee aperte (`resend`). Una seconda barra (di prova) non ha la porta e lo scrive
  nel log. Prima era con Apple event, lasciati perché Dia esegue JavaScript solo se avviato con
  `--enable-applescript-javascript` (visto nel binario: il suo `execute` guarda
  `CommandLine.arguments`, non la preferenza `browser.allow_javascript_apple_events` che ArcCore ha)
  e l'utente non vuole avviarlo così. Nome: Meet non ne ha per una riunione fatta al momento (titolo
  `Meet - <codice>`): quello dell'evento di oggi col link (`events::meet_title`, EventKit in
  background, una volta per codice), se no il codice. La chiamata della barra viene da `settle`: le
  schede di Meet più quella di Slack o Teams letta (`polled`), tenuta quella mostrata. Una linea che
  si chiude tiene le sue chiamate fino a 20 s (`LINE_GONE`) se il browser c'è ancora (Dia ha chiuso
  da sé la linea due volte in una chiamata, tornata dopo ~16 s), 1 s se è uscito. Controlli di Meet
  con la grafica di Meet (chiesto dall'utente; `Look`): i colori della sua barra dei controlli presi
  da uno screenshot (scura in ogni tema, muto rosa `#f9dedc`/`#601410`, mano alzata blu
  `#a8c7fa`/`#062e6f`, neutri `#333537`, Esci una pillola rossa `#dc362e` con la sola icona), angoli
  di 12; Slack e Teams restano nei colori del tema. Provati coi dati finti sulla barra di prova
  (isola: peek e popup).
  Slack e Teams: Accessibilità, tasti per nome (dicono cosa fa il clic: "Mute" col microfono
  acceso), AXPress, `AXManualAccessibility` per Electron; elementi tenuti fra una lettura e l'altra.
  L'API locale di Teams (8124) è stata ritirata da Microsoft il 30/06/2026 (MC1266901, da una sola
  fonte); nei settaggi di Teams c'è ancora `enable_third_party_devices_service = false`. Senza
  permessi l'app che cattura compare con cosa manca (`Blocked`). `rustybar msg trigger call_dump`
  scrive l'albero AX di Slack e Teams in `~/Library/Caches/rustybar/call-<bundle>.txt`, e i tasti
  che l'estensione vede in ogni scheda di Meet in `call-meet-<scheda>.txt`. Dati finti:
  `examples/mock/call.json`, `msg trigger call service=meet|slack|teams|end`. Provato coi dati finti
  sulla barra di prova (isola, notice, peek, popup, pill, compatto): ~20 MB, 0,03% CPU, 0 processi.
  Da provare con l'utente, tutto dal vero: un huddle di Slack e una riunione di Teams (Accessibilità
  a RustyBar, poi `call_dump` per scrivere i nomi veri dei tasti: quelli di `ax::classify` sono
  ipotesi), il costo del polling durante una chiamata.
  Chiamata e musica insieme (chiesto dall'utente): la barra mostra l'ultimo dei due che cambia
  (`Focus`, `follow`): la chiamata quando comincia, la musica quando parte, di nuovo la chiamata
  alla pausa o quando il microfono si accende; schede in cima a peek e popup (la chiamata e ogni app
  con qualcosa, `source:call`/`source:<app>`), che cambiano anche la barra; peek e popup aperti
  restano sulla loro scheda (`view`) anche se la barra cambia. Microfono acceso mentre suona
  qualcosa: microfono giallo nella barra, avviso in peek e popup, l'isola cresce 3 s
  (`warning_notice`). Provato coi dati finti sulla barra di prova (isola: notice, peek e popup con
  le schede; pill e peek), con test per le regole. Dal vero, ancora con gli Apple event (Meet in Dia
  aperto con l'argomento): stato del microfono e della videocamera giusto. Con l'estensione in Dia,
  dal vero con l'utente: la mano alzata dalla barra, il suo stato letto dalle classi (tasto blu),
  l'aggiornamento da sé da 1.4 in poi. Da provare: microfono, videocamera, mostra ed Esci dalla
  barra; il nome dal calendario con una riunione in calendario. Il ponte provato con un client finto
  (`Origin` sbagliato → 403, quello dell'estensione → 101, chiamata in barra e via, ping → pong) e
  con un test che trova il processo dall'altra parte (`nc`). Sulla barra vera dal 23/11/2026: 25 MB
  in 2 processi, 0,8% CPU nei primi 30 s dopo l'avvio, 0 processi. Dal vero con l'utente in Dia:
  chiamata trovata (codice, microfono e videocamera giusti), mano alzata dalla barra, dump con la
  mano alzata e no; durante la chiamata 28 MB in 2 processi, 0,22% CPU in 60 s, 0 processi (con gli
  Apple event la lettura costava 20–50 ms ogni secondo).
  Tasto della dettatura (chiesto dall'utente): durante una chiamata con un microfono il tasto 🎤
  (F5 delle tastiere Apple) lo spegne e lo riaccende, da qualunque app, e l'isola o la pill
  crescono per un momento con `Microfono disattivato`/`attivo` (`mic_notice`, nei colori di
  `Look`); `dictation_key` (di default acceso, interruttore nelle impostazioni). Il tasto è un
  consumer control (pagina 0x0C, 0xCF), non un tasto che un hot key di Carbon prende, e senza
  Monitoraggio input non c'è altro: quindi `keymap.rs` per la durata della chiamata lo mappa a F19
  (se no F18, F17, F16: il primo che nessun'altra app ha come hot key) su ogni servizio tastiera
  e consumer control (`UserKeyMapping` con `IOHIDServiceClientSetProperty`, come `hidutil`, senza
  permessi né entitlement) e prende F19 come hot key; la dettatura non parte. Mai a livello del
  client di sistema: rifarebbe la mappatura di ogni tastiera, e l'utente ha Caps Lock → F20 (lo
  Hyper Key di Raycast) sulla tastiera interna, che resta; una tastiera che mappa già il tasto
  della dettatura a qualcos'altro non si tocca. Una tastiera che arriva durante la chiamata lo
  prende 1 s dopo la notifica di IOKit (`IOHIDEventService`). Imparato: i servizi sono del client
  che li ha dati, che deve vivere finché si usano (rilasciato prima, SIGSEGV). Nei default
  (`dictation.taken`) finché è preso: `keymap::tidy` all'avvio lo rende dopo un crash. Nei test
  mai (`cfg!(test)`: un test di `now_playing` registrava l'hot key e andava in SIGSEGV). Provato
  sulla barra di prova coi dati finti, con l'utente: due pressioni, muto e di nuovo attivo; fine
  della chiamata, reload, quit e `kill -9` (reso al riavvio successivo) rendono il tasto, la
  mappatura di Raycast resta. Col tasto preso 19 MB, 0,07% CPU, 0 processi in 30 s. Da provare:
  in una chiamata vera di Meet, con una tastiera esterna (Magic Keyboard con Touch ID).
  Meet dalla pagina prima di entrare (chiesto dall'utente: "Vuoi partecipare?"): `lobby` dalla
  1.5 dell'estensione, una pagina di riunione (`/abc-defg-hij`) coi toggle `data-is-muted`
  dell'anteprima e senza Esci; nella barra come una chiamata, nel peek e nel popup microfono,
  videocamera, mostra e `Partecipa` blu di Meet (`#0b57d0`, `Look::join`) al posto di mano ed
  Esci, nella riga `prima di entrare` (o `in attesa di entrare` dopo Chiedi di partecipare, senza
  Partecipa); il tempo parte dall'ingresso (`settle`: da `lobby` a chiamata, `since` = adesso).
  Partecipa (`Control::Join`) come Esci non vale entro 0,5 s dall'apertura. Imparato dal dump
  della pagina vera: `jsname="Qx7uuf"` è un `div` attorno al solo tasto Partecipa, che ha solo il
  testo (niente `aria-label`, icona o `jsname`): si preme il tasto dentro. Entrando, la pagina di
  prima va via prima che arrivino i controlli della chiamata: la barra vedeva finire una chiamata
  e cominciarne un'altra (isola cresciuta, tasto della dettatura reso e ripreso); dalla 1.8 lo
  script dopo una `lobby` tiene la chiamata fino a 10 s finché non arrivano. Dati finti:
  `msg trigger call service=meet lobby=1`. Provato coi dati finti sulla barra di prova (peek) e
  dal vero con l'utente in Dia: pagina riconosciuta (microfono e videocamera spenti letti giusti),
  Partecipa dalla barra (dentro, una sola riga `joined` dalla 1.8), estensione ricaricata dalla
  barra con `meet_reload` senza la ↻ (Dia la carica dalla cartella del repo).
  Chiamate di WhatsApp per Mac (chieste dall'utente il 26/11/2026: "come meet"; prima fatte nel
  plugin dello Stream Deck `~/Developer/streamdeck-whatsapp`, dove sono state viste dal vero):
  `Service::WhatsApp` in `call.rs`, per la stessa strada di Slack e Teams. Visto in chiamate vere
  (WhatsApp 26.47, italiano): la chiamata ha una finestra sua col gruppo `Calling_Window`, e i
  tasti si cercano solo lì (`search_whatsapp`); non hanno identificatori e si chiamano col loro
  stato, con un U+200E davanti: `audio riattivato` (en `mute off`) a microfono acceso, `audio
  disattivato`/`microfono disattivato` spento, `abbandona chiamata`; quindi nomi interi
  (`ax::whatsapp`), non parole. Il tasto della videocamera è al contrario (`fotocamera
  disattivata` con la videocamera accesa): si crede prima al riquadro col proprio video
  (`CallUI_FloatingSelfVideoView`, "Feed video ridotto", che aggiunge "Fotocamera disattivata"
  quando è spenta), `whatsapp_camera`; `Fotocamera non disponibile` è un Mac senza videocamera
  (nessun tasto nella barra). I tasti di una chiamata finita rispondono ancora coi loro nomi:
  valgono solo finché la loro finestra è fra quelle dell'app (`CFEqual`), se no la chiamata non
  finiva mai. Nome dal titolo della finestra (`Ada - Videochiamata WhatsApp`). Una chiamata che
  squilla non cattura: `capturing` dà WhatsApp anche quando suona (`PROCESS_OUTPUT`, ascoltato
  solo sui suoi processi), e con Accetta al posto di Abbandona è una chiamata in `lobby`
  (`sta squillando`, tasto verde `Rispondi`); Rifiuta nella barra non c'è. Controlli nei colori
  di WhatsApp, misurati sulla barra di una chiamata (`Look`: pillole `#323232`, bianche da
  spente, Abbandona `#d84550`, Rispondi `#21c063`). Dati finti: `service=whatsapp` in
  `call.json`. Provato coi dati finti sulla barra di prova (pill, popup in chiamata e mentre
  squilla): 24 MB, 0,37% CPU, 0 processi in 8 s, tasto della dettatura reso alla fine. Sulla
  barra vera dal 26/11/2026, 00:08 (build dell'albero di lavoro, col lavoro non committato delle
  altre sessioni): avvio normale, 34 MB in 2 processi, 0,60% CPU due minuti dopo l'avvio,
  0 processi in 30 s. Dal vero nella barra una chiamata non ancora: l'utente non poteva farne; i
  nomi dei tasti e la fine della chiamata sono quelli visti nel plugin dello Stream Deck. Mai visti dal vero: una chiamata che squilla (i nomi `Accetta`/`Rispondi`
  vengono dalle stringhe dell'app, e non è detto che stia in `Calling_Window`), una chiamata di
  gruppo, WhatsApp in inglese.
- `fn_keys` (chiesto dall'utente, segni scelti dai mockup: tasto fn, pallino, mela, isola,
  AeroSpace, linguetta; uno o più, a scelta in `show`; spenti, spariscono): mentre F1, F2… sono
  tasti standard un segno lo dice. Modo letto e cambiato in-process (`fnkeys.rs`:
  `IOHIDCopyCFTypeParameter`/`IOHIDSetCFTypeParameter` di `HIDFKeyMode` su IOHIDSystem, poi
  `com.apple.keyboard.fnState` nel dominio globale e la notifica `com.apple.keyboard.fnstatedidchange`
  di Impostazioni Tastiera, che la barra ascolta: niente timer). Stato condiviso con gli altri
  widget per generazione (`fn_keys::mark`, `fn_keys::switch`): `apple` (fn in alto accanto al logo,
  interruttore nel menu), `aerospace` (F cerchiata dopo i workspace), `now_playing` (fn nell'ala
  destra dell'isola), `App::bar_tree` (linguetta al bordo sinistro, il lato sinistro le fa posto).
  Per cambiarlo: clic su tasto, pallino, F e linguetta; peek con l'interruttore (un nodo senza
  pill, il pallino, cresce con l'aspetto della pill); menu della mela; `hotkey` (Carbon,
  `RegisterEventHotKey`); `msg trigger fn_keys [mode=on|off]`; interruttore nella pagina delle
  impostazioni (passa dalla barra); `apps`/`media_apps` col modo per app, il resto quello scelto a
  mano (`fn_keys.base` nei default). Provato coi dati finti sulla barra di prova col notch: tutti i
  segni, spento e riacceso (via trigger e dall'interruttore delle impostazioni via AX), peek di
  tasto e pallino, menu della mela, una casella dei segni che scrive il TOML: 17 MB, 0,03% CPU,
  0 processi. Dal vero sulla barra di prova, con l'OK dell'utente (e il modo rimesso com'era):
  cambio col trigger (preferenza e tutti i 232 servizi con `HIDFKeyMode`, senza permessi), un
  cambio da fuori seguito, la scorciatoia (un F19 sintetico vale solo col flag fn, che i tasti F
  veri hanno), `media_apps` con l'app davanti all'avvio, al reload e all'uscita: andando via il
  widget rimette il modo scelto a mano. Per questo i widget si chiudono in
  `applicationWillTerminate` (`App::stop`): nei thread local dopo exit il drop di un hot key
  mandava in abort. Sulla barra vera dal 23/11/2026 (build HEAD + `fn_keys`), con le scelte
  dell'utente nei dotfiles: `show = ["island", "edge"]` (nessuna pill), `ctrl-alt-f`, `apps` VS
  Code, Xcode e Android Studio, `media_apps` Spotify e Keynote; linguetta e "fn" nell'isola visti
  sullo schermo; 28 MB in 2 processi, 0,23% CPU, 0 processi in 60 s. Poi, chiesto dall'utente
  lo stesso giorno: dove l'isola mostra "fn" gli altri segni non compaiono (`shows`,
  `Rx::notch_island`: l'isola si disegna prima dei lati); servono agli schermi senza isola, e
  al notch quando non suona niente. "fn" nell'isola si clicca (anche da cresciuta), come gli altri
  segni: l'utente non aveva modo di spegnerli da lì. La linguetta sotto il mouse spariva: il
  colore di `hover` prende il posto dello sfondo, quindi su un nodo pieno dev'essere un colore
  pieno (`primary.mix(on_primary, 0.18)`, come il play). Provato coi dati finti sulla barra di
  prova col notch, con clic veri: con l'isola solo il suo "fn", senza (`center = []`) linguetta,
  mela, tasto e F di AeroSpace; clic su "fn" nell'isola e nell'isola cresciuta; linguetta sotto
  il mouse. Sulla barra vera: 27 MB in 2 processi, 0,22% CPU, 0 processi in 60 s. Da provare con
  l'utente: tastiere e Impostazioni Tastiera che seguono, il modo per app al cambio d'app.
  Segno `island` anche senza niente nel notch (chiesto dall'utente il 24/11/2026: senza musica
  vedeva la linguetta, non il notch): `fn_keys` è l'isola di riserva. `bar_tree` chiede l'isola
  prima al gruppo `center` (saltando `fn_keys`, se è lì), poi a `fn_keys::island_widget`, dovunque
  sia nel layout; il widget che fa da isola non è anche nel suo lato. Isola con la sola ala
  destra: "fn" allo stesso posto di quando è nell'isola della musica (cliccabile), niente a
  sinistra; sotto il mouse cresce col suo peek (interruttore, scorciatoia) sul nero del notch.
  Sullo schermo col notch quindi `island` è sempre l'unico segno. Provato coi dati finti sulla
  barra di prova col notch: da solo (`center = []`), clic su "fn" (via, e di nuovo con il
  trigger), peek, con la musica (isola della musica, "fn" nello stesso punto), `now_playing` in
  pill accanto (`notch = false`), `fn_keys` nel gruppo `center` prima di `now_playing` e da
  solo: 16 MB, 0,03% CPU, 0 processi in 30 s. Sulla barra vera dal 24/11/2026 (build
  dell'albero di lavoro, con dentro il lavoro non committato di un'altra sessione su chiamate ed
  estensione; riavviata con una pagina di Meet aperta in Dia, ritrovata dopo 2 s): 28 MB in
  2 processi, 0,25% CPU, 0 processi in 60 s. Lì i tasti F erano spenti, quindi l'isola di "fn"
  non si è vista. Da provare con l'utente: ⌃⌥F con niente nel notch, il mouse vero sull'isola.
- `whatsapp` (chiesto dall'utente; scelte sue: fonte l'app del Mac, leggere dalla barra non manda
  le spunte blu, nel notch chi scrive e l'anteprima, notch A e popup 1 dei mockup; non nel layout
  di default, va dopo `now_playing` in `center`): i non letti di WhatsApp, da leggere e a cui
  rispondere. `wa.rs` legge `ChatStorage.sqlite` nel group container dell'app
  (`group.net.whatsapp.WhatsApp.shared`, Core Data: `ZWACHATSESSION`, `ZWAMESSAGE`,
  `ZWAMEDIAITEM`, date dal 2001) con la SQLite di sistema via FFI, in sola lettura, in
  `cx.background`, a ogni scrittura dell'app (`notify` sulla cartella, solo `ChatStorage.sqlite*`,
  dopo 0,4 s di quiete): niente polling, niente processi. Solo chat e gruppi (tipi 0 e 1), non
  archiviati; tipi di messaggio 0 testo, 1 foto, 2 video, 3 vocale, 4 contatto, 5 posizione,
  7 link, 8 documento, 11 GIF, 14 eliminato, 15 sticker, 46 sondaggio; 6 e 10 (di sistema) fuori.
  I media recenti sono già sul disco (negli ultimi 3000 messaggi dell'utente 80 foto su 82 e 97
  vocali su 98): niente download né decifratura; per gli altri la miniatura e `Apri in WhatsApp`.
  I vocali (Opus in Ogg) li apre `AVAudioPlayer`, con AVFAudio caricato con `dlopen` al primo
  ascolto. Letto qui: `whatsapp.seen` nei default (jid → id dell'ultimo messaggio), fuori dal
  conto finché non ne arriva un altro; WhatsApp non ne sa niente.
  Notch: `bar_tree` ora prende come isola il primo del gruppo `center` che ne disegna una, quindi
  `whatsapp` è l'isola quando `now_playing` non ha niente (foto e nome di chi ha scritto per
  ultimo, a destra il conto), e quando c'è musica è un segno nell'ala destra della sua isola
  (`whatsapp::island_mark`, come `fn_keys`; stato condiviso per generazione); il suo `cx.notice()`
  senza isola propria fa crescere quella dell'altro (`App::notice`), che mostra
  `whatsapp::guest_notice`; il popup di un widget senza pill parte dall'ala destra dell'isola.
  Campo di testo nel motore: `Kind::Input` (`Node::input`), `Surface::inputs`, `App::sync_field`
  a ogni render mette `input::Field` sopra il popup, anche quello dell'isola; prende la tastiera
  alla creazione; ⌘V ⌘C ⌘X ⌘A a mano (la barra non ha il menu Composizione); Esc chiude.
  Invio (`wa::send`, non c'è altro modo di scrivere in una chat): Accessibilità sulla finestra
  dell'app, con gli identificatori visti nella 26.46 (`ChatListView_TableView`, righe `AXButton`
  con `AXDescription` = nome, `NavigationBar_HeaderViewButton`, `ChatBar_ComposerTextView`,
  `ChatBar_SendButton`, che c'è solo con un testo). Imparato dal vero: `AXValue` scritto resta nel
  campo ma l'app non se ne accorge (niente tasto Invia); i tasti con `CGEventPostToPid` arrivano
  solo con WhatsApp davanti (da dietro `AXFocused` non prende); un `AXPress` sul tasto appena
  comparso si perde. Quindi: si ricorda l'app davanti, WhatsApp davanti (`open_app`, fino a 5 s
  per la finestra), riga della chat (o link `whatsapp://send?phone=` per una persona fuori
  elenco), intestazione uguale al nome o al numero (la chat con se stessi e i non in rubrica
  l'app li mostra col numero: `same`), campo vuoto, `AXFocused`, testo a tasti (16 unità UTF-16
  per evento), `AXValue` uguale al testo, 0,35 s, `AXPress` (fino a tre volte, solo finché il
  testo è ancora lì), poi di nuovo l'app di prima; se non va, ⌘A e canc tolgono il testo. Gli
  errori vanno nel log senza il testo. Nel database 11 righe su 14 avevano il nome di
  `ZPARTNERNAME` (le altre il nome della rubrica).
  Provato coi dati finti sulla barra di prova col notch vero (`examples/mock/whatsapp.json`,
  immagini disegnate da uno script; `msg trigger whatsapp_message`, `whatsapp_chat chat=…`):
  segno e notice nell'isola della musica, isola propria a riposo, peek, notice, popup con elenco
  e chat (bolle, link, video, documento, vocale), testo scritto con tasti mandati al solo
  processo (`CGEvent.postToPid`) e Invio: 13 MB a riposo, 19 con la chat aperta, 17 dopo, 0% CPU,
  0 processi. Dal vero sulla barra di prova il 23/11/2026, con l'utente: la richiesta di macOS
  "accedere ai dati di altre app" all'avvio (la lettura aspetta la risposta, widget in
  `loading`), dopo il consenso `ready` e isola, 13 MB, 0% CPU, 0 processi in 30 s; un invio alla
  chat con se stesso scritto nel campo della barra (tasti al solo processo) e arrivato nel
  database dell'app. WhatsApp si è aggiornata da sola a metà prova (26.46.21, stessi
  identificatori). Da provare con l'utente: un invio a una persona e a un gruppo (la riga
  nell'elenco), se il popup resta aperto dopo l'invio, `Segna come letta`, un vocale vero, i clic
  col mouse, un messaggio che arriva, la risposta "no" a macOS; manca lo screenshot del README.
- `whatsapp`, letto solo nella barra (l'utente non vedeva niente nel notch mentre l'app diceva
  una notifica: l'unica chat non letta era già stata aperta nel popup): una chat letta qui che
  WhatsApp conta ancora (`held`) resta nella barra attenuata, segno e numero di WhatsApp in grigio
  (`tally`), badge grigio nell'elenco in cima con le altre, isola propria attenuata, nessun
  notice; verde solo il nuovo. Ala destra dell'isola con tutto insieme (chiesto dall'utente):
  `island_marks` (fn, WhatsApp con un'onda mentre suona un vocale), i segni della chiamata anche
  quando a sinistra c'è la musica, e `music_sign` (barre o pausa nell'anello) anche quando a
  sinistra c'è la chiamata. Provato coi dati finti sulla barra di prova col notch: musica,
  chiamata Meet finta e WhatsApp insieme, verde poi grigio dopo aver aperto le chat. Da provare:
  l'onda del vocale (serve un clic), la larghezza dell'ala con tutto su uno schermo stretto.
- Le stesse cose senza notch (chiesto dall'utente): `Widget::notice` vale anche per una pill, che
  cresce da sola come col peek (`App::notice` sceglie lo schermo del mouse fra quelli dove il
  widget è isola o pill; `pill_tree` prende lo stadio: peek o notice; `peek_tree` lo riceve anche
  da chiusa, per la misura della finestra). Un `cx.notice()` con la barra da ridisegnare aspetta
  0,05 s: il primo messaggio non letto è anche ciò che mette `whatsapp` nella barra (prima, senza
  isola già sua, il notice si perdeva). `now_playing` in pill: i segni della chiamata nella pill
  della musica, barre o pausa in quella della chiamata; l'onda del vocale nella pill di
  `whatsapp`. I notice di `now_playing` (traccia nuova, chiamata) restano solo dell'isola.
  Provato coi dati finti sulla barra di prova con un ritocco temporaneo di `display.rs` che
  toglieva il notch (tolto): pill che cresce col messaggio, pill della chiamata con la musica.
  Da provare su uno schermo vero senza notch. Poi, chiesti dall'utente, anche i notice di
  `now_playing` sotto la pill (traccia nuova, chiamata che comincia, microfono acceso mentre
  suona qualcosa), nei colori del tema e non sul nero del notch; provati coi dati finti con
  `notch = false` (`msg notice now_playing`, `msg trigger call service=meet`).
  Screenshot del README (`docs/screenshots/whatsapp.png`): `screenshots.py` apre il popup di
  `whatsapp` su una chat (`OPEN`) e prende la finestra più grande; dati finti ora in inglese come
  gli altri; il segnaposto del campo lo disegna il popup (`Kind::Input` in `render.rs`), non più
  l'`NSTextField`, la cui finestrella nella cattura veniva sporca. Fatto con `notch = false` e
  `whatsapp` a destra (col notch e la musica non ha una pill sua).
- `whatsapp`, bug trovati dall'utente sulla barra vera il 23/11/2026, tutti corretti e provati
  da lui lì: (1) la barra non rileggeva il database (messaggio nuovo non mostrato, notifica che
  restava dopo aver letto in WhatsApp): FSEvents non dice niente delle scritture su un file che
  l'app tiene aperto (lo dice alla chiusura), quindi la cartella osservata con `notify` taceva; ora
  `wa::watch` è un kqueue sul database e sul suo log (`NOTE_WRITE`/`EXTEND`, più la cartella per
  il log che l'app rifà), tutto su un thread suo: aprire qualcosa in quella cartella sul main
  thread ferma la barra finché l'utente non risponde a macOS; un test con `sqlite3` che tiene il
  file aperto. (2) Dopo un invio il campo non prendeva più tasti: WhatsApp passa davanti e si
  prende la tastiera; `wa::send` aspetta che l'app di prima sia di nuovo davanti, poi
  `Cx::focus_input` (`Effect::Focus`, `Field::focus`). Il tasto Invia a volte non prende
  l'`AXPress` (fallito tre volte alle 16:31): il secondo tentativo è Invio da tastiera. (3) Una
  chat con non letti nell'elenco dell'app si chiama `nome, <200e>2 messaggi non letti`
  (`row_of`): prima non si trovava proprio la chat da leggere. (4) WhatsApp segna una chat come
  letta solo da davanti: `Segna come letta` la porta davanti finché la riga perde il conto, poi
  torna. (5) Il tipo 12 è un messaggio da vedere una volta: riga vuota, niente file
  (`Kind::Once`, bolla che apre l'app). Il consenso "dati di altre app" macOS lo richiede a ogni
  avvio della barra (vale finché il processo vive), a meno dell'Accesso completo al disco: era
  l'attesa di ~30 s in `loading`. Da provare: un invio a una chat con non letti, la bolla "una
  volta" (non vista a schermo).
- Mittente nei gruppi (l'utente il 6/12/2026, con uno screenshot: nel popup di un gruppo di
  WhatsApp nessun nome sopra le bolle, «come se tutti i messaggi fossero inviati dalla stessa
  persona»). Visto nel database vero, solo coi conteggi: i membri dei gruppi ora sono `…@lid`, e
  `ZWAGROUPMEMBER.ZCONTACTNAME` è una stringa vuota, non un null, quindi il `coalesce` si fermava
  lì (262 messaggi su 262 dell'ultimo mese). Ora `nullif` su ogni nome, e prima di tutto il nome
  di rubrica da `ContactsV2.sqlite` nella stessa cartella (`wa::contacts`:
  `ZWAADDRESSBOOKCONTACT`, `ZLID` o `ZWHATSAPPID` → `ZFULLNAME`; 259 su 262), poi il nome che
  la persona si dà (`ZPUSHNAME` del messaggio, sempre pieno). Telegram: un messaggio arrivato
  da solo (update corto) non porta il mittente (`sender()` è `None`): `tg::sender` ricorda i nomi
  per id (`NAMES`), nome intero, e per uno mai visto richiede i messaggi della chat. Provato: il
  test di `wa` (nome vuoto → nome del messaggio → nome di rubrica). Poi, chiesto dall'utente
  appena visti i nomi («usa colori differenti per i nomi differenti»): un colore del tema per
  mittente (`TINTS`, dieci; `tints`: dal nome, quindi resta da un giorno all'altro, e due nomi
  della stessa chat lo dividono solo oltre i dieci), al posto del colore del servizio; con un
  test, e coi dati finti sulla barra di prova (screenshot di `whatsapp` del README rifatto).
  Sulla barra vera dal 6/12/2026, 16:34 e poi coi colori (HEAD `bb459aa` più solo questo lavoro).
  Non provato dal vero da me: il popup coi gruppi veri, e Telegram (che non andasse lì lo dice
  solo l'utente: dal codice la storia di una chat i nomi li ha).
- Slider dei vocali (l'utente il 30/11/2026: «se sposto lo slider di un audio whatsapp ricomincia
  comunque da 0 il vocale»). La causa vera l'ha mostrata il meter di `AVAudioPlayer`
  (`isMeteringEnabled`, `averagePower` ogni 0,1 s, a volume 0), non `currentTime`: su macOS 26,
  con un Ogg Opus (WhatsApp e Telegram) il player mette `currentTime` dove gli si dice e lo fa
  avanzare da lì, ma suona dall'inizio: dopo uno spostamento a 6, 20 o 43 s il suono è quello di
  0 s, identico, su un vocale vero di 86 s e su uno finto (`say`, `afconvert` in CAF, uno script
  che rimette i pacchetti in pagine Ogg). La prima correzione (14:16) si fidava di `currentTime`
  e quindi sembrava andare; dal vero no. Un CAF coi pacchetti Opus copiati così come sono
  (AudioFile, `ReadPacketData`/`WritePackets`) non si sposta lo stesso; uno decodificato sì (il
  meter dopo lo spostamento è quello del punto giusto, uguale a quello di `afconvert`). Quindi
  `playable`: un Ogg (`OggS` in testa) si decodifica in un thread con ExtAudioFile
  (`audio::decode`: PCM a 16 bit, 24 kHz, in `~/Library/Caches/rustybar/voice`, ~0,16 s e 4 MB
  per 86 s; la memoria del player è la stessa che con l'Ogg, il file non lo carica tutto); gli
  altri formati si suonano come sono. La copia va via con il suo `Sound`; ciò che lascia una
  barra che non si è fermata va via alla prima copia dopo l'avvio; un nome per copia, perché lo
  stesso vocale può essere decodificato due volte insieme. Mentre si decodifica (`loading`) ▶ e
  gli spostamenti aspettano in `from` e `paused`, e `sounds` li applica (anche ▶ e spostamento
  mandati di fila). Anche col CAF un `currentTime` uguale alla durata fa ripartire da 0: lo
  spostamento resta a `END` (0,25 s) dalla fine; la fine è `isPlaying` falso (quella a `END / 2`
  dalla fine era l'Ogg che suonava da 0). Lo slider va con la durata del player, anche prima del
  primo ▶ e dopo la fine (il vocale caricato in pausa lì). Nel log, solo numeri: una durata del
  player lontana più di 1 s da quella della chat, uno spostamento che non arriva, un Ogg che non
  si decodifica. Provato sulla barra di prova coi dati finti e l'Ogg finto al posto del vocale,
  con un trigger temporaneo per le azioni e il log delle posizioni (tolti): spostamento prima del
  ▶ (7,00 in pausa, poi il ▶ da lì), spostamento mentre suona, alla fine (finisce da solo), ▶
  dopo la fine (da 0, copia nuova), ▶ e spostamento di fila mentre decodifica, copie tolte (anche
  all'uscita); popup aperto col vocale caricato 24 MB, 0,05% CPU, 0 processi. Sulla barra vera
  dal 30/11/2026, 16:05 (HEAD più solo questo lavoro): tutti i widget pronti; 35 MB in 2
  processi, 0,43% CPU dopo i primi 30 s, 0 processi. Provato dall'utente lì con un vocale vero di
  WhatsApp: va dove si sposta lo slider. Da provare: un vocale di Telegram.
- Isola delle chat con le altre chat (l'utente il 30/11/2026: «il notch mi mostra solo whatsapp»,
  e a una notifica di Mail o Telegram l'isola cresceva col vecchio messaggio di WhatsApp). Accanto
  a un'isola i widget delle chat non hanno una pill (anche quelli dei lati, come Mail e Messaggi),
  ma solo le isole di `now_playing` e `deck` avevano i loro segni; e il notice di un widget senza
  pill fa crescere l'isola di un altro, dove `whatsapp` mostrava il suo ultimo arrivo, anche di
  ore prima. Ora l'isola di una chat ha i segni delle altre dopo il suo conto (`marks`, senza il
  suo servizio), e il suo notice è il messaggio arrivato per ultimo fra tutte (`guest_notice`, che
  comprende il suo), il suo solo se non ce n'è uno di adesso; l'isola di riserva di `fn_keys` ha
  gli stessi segni e lo stesso notice. Un test lo controlla. Provato coi dati finti sulla barra di
  prova col notch (`offset = 640`): isola di WhatsApp coi segni di Telegram e Slack, messaggio di
  Telegram e poi di WhatsApp, ognuno col suo; isola di `fn_keys` con Slack a destra e un suo
  messaggio. Sulla barra vera dal 30/11/2026, 18:54 (HEAD più solo questo lavoro): 31 MB in 2
  processi, 0,57% CPU, 0 processi in 30 s. Da provare con l'utente: una notifica vera di Mail e
  di Telegram con l'isola di WhatsApp.
- `telegram` (chiesto dall'utente: "lo stesso identico widget" di `whatsapp`; fonte scelta da lui:
  le API di Telegram). Il database dell'app del Mac (`ru.keepcoder.Telegram`, Postbox) è cifrato
  con SQLCipher e in un formato binario suo: niente lettura come per WhatsApp. `tg.rs` è un client
  MTProto con `grammers` 0.12 (più `tokio` a un thread solo; il binario passa da 5,8 a 8,3 MB):
  sessione in `~/Library/Application Support/rustybar/telegram.json` (0600; `Store`, il `Session`
  di grammers in memoria, perché quello suo vuole un SQLite tutto suo), `rustybar telegram
  login|status|logout` da terminale (api_id e api_hash dell'utente, codice, password 2FA senza
  eco), un thread `telegram` con la connessione: i 40 dialoghi più recenti non archiviati
  all'avvio e a `Cmd::Refresh` (risveglio, login), poi gli update (messaggio nuovo, modificato,
  eliminato, `ReadHistoryInbox`/`ReadChannelInbox` da un altro dispositivo), invio e
  `mark_as_read` diretti, download in cache (`~/Library/Caches/rustybar/telegram`) uno alla
  volta: foto profilo, e per la chat aperta foto (misura `x`), sticker webp, vocali, miniature di
  video e documenti; il file di un video o documento solo al clic (`Cmd::Fetch`). L'id di un
  messaggio per il widget è `data << 32 | id`, perché un canale conta i suoi messaggi da solo e
  il widget confronta gli id fra chat. Il widget è lo stesso di `whatsapp` (`whatsapp.rs`, con
  `Service` per nome, colore, simbolo, app, chiavi di default e trigger: `telegram.seen`,
  `telegram_message`, `telegram_chat`); `SHARED` tiene un segno per servizio, `island_mark` li
  mette insieme e `guest_notice` dà l'ultimo arrivato. Provato solo coi dati finti
  (`examples/mock/telegram.json`): `rustybar check`, widget `ready`, segno blu nell'isola della
  musica col conto che cala aprendo una chat; il popup visto nello screenshot del README
  (`docs/screenshots/telegram.png`, `screenshots.py` lo apre su una chat come per `whatsapp`).
  Dal vero il 23/11/2026, dopo il login dell'utente: sulla barra di prova `ready` in pochi secondi,
  30 foto profilo in cache, 15 MB, 0,10% CPU, 0 processi in 30 s, elenco e chat visti da lui;
  sulla barra vera dallo stesso giorno (nei dotfiles in `center` dopo `whatsapp`): 29 MB in 2
  processi, 0,30% CPU, 0 processi. Da provare: un messaggio in arrivo, invio, segna come letta,
  un video o documento al clic, `tg://openmessage`, riconnessione dopo lo stop.
- `slack` e `teams` (chiesti dall'utente: "la stessa cosa" di `telegram`; workspace e tenant
  aziendali, quindi niente app Slack sua, niente Graph, e lui ha scelto le notifiche di macOS
  invece della sessione dell'app). Slack sul disco non tiene i messaggi (IndexedDB di 1 MB). `nc.rs`
  legge il database di Centro Notifiche (`~/Library/Group Containers/group.com.apple.usernoted/db2/db`,
  tabelle `app` e `record`, `data` è un bplist: `req.titl`, `body`, `iden`, `usda`), con un lettore
  di bplist suo, in `cx.background`, a ogni scrittura (`wa::watch_files`, lo stesso kqueue di
  WhatsApp). Serve Accesso completo al disco (senza: `!` giallo e tasto per l'elenco; vale dal
  riavvio). Stesso widget (`whatsapp.rs`, `Service::Slack`/`Teams`, `notified()`), `Book` tiene le
  conversazioni in memoria. Visto dal vero (dump con nomi e testi mascherati, `msg trigger
  slack_dump`/`teams_dump` → `~/Library/Caches/rustybar/notes-<servizio>.txt`): Slack ha solo
  titolo e testo, `New message from X` (diretto) o `New message in Y` (canale o gruppo, testo
  `Chi: …`), `iden` = `T<workspace>_<ts>`, nessun id di conversazione (la ↗ apre
  `slack://open?team=`); Teams ha il mittente nel titolo e in `usda` (NSKeyedArchiver) il
  `convId` `19:…@unq.gbl.spaces` (a due) o altro (gruppo), la ↗ apre `msteams:/l/chat/<id>/conversations`.
  Imparato: le app NON tolgono le notifiche quando si legge (quelle del mattino erano ancora lì
  la sera): cosa aspetta lo dice il numero sul Dock (`notifications::dock_count`, letto col
  database e a ogni `dock`, il trigger che `notifications` manda quando un badge cambia): le
  ultime N notifiche aspettano, le altre sono cronologia; senza Accessibilità, quelle arrivate
  dall'avvio. Niente risposta dalla barra (`Rispondi in Slack` apre l'app): l'utente ha detto
  che va bene così; su Slack andrebbe cercata la chat per nome, con il rischio di scrivere al
  collega sbagliato. Provato coi dati finti (`examples/mock/slack.json`, `teams.json`) e dal vero
  sulla barra di prova il 23/11/2026, con l'Accesso completo al disco dato dall'utente: Slack
  niente da leggere e tre recenti, Teams 1 (app chiusa, badge rimasto); 14 MB, 0,03% CPU,
  0 processi in 30 s. Da provare: un messaggio che arriva (notice) e che va via leggendolo
  nell'app, il link di Teams, titoli di Slack per thread e in altre lingue, un gruppo di Teams
  (il titolo lì non l'ho visto); mancano gli screenshot del README.
- Un widget per ogni app di `notifications` (chiesto dall'utente: "tutte le app nel widget
  notification appaiano come slack e teams", tranne Homebrew; scelta sua fra tre: un widget per
  app, da solo): `App::create_widgets`, davanti a `notifications`, mette per ogni voce di `apps`
  (`whatsapp::bundle_of`: bundle id, o nome di un'app nelle cartelle Applicazioni) un widget
  `app-<bundle>` (`whatsapp::for_app`, `Service::of`: Slack e Teams i loro, le altre
  `Service::App(&'static AppInfo)`, in un registro che resta per la vita del processo; icona
  dell'app al posto del segno, blu di macOS), a meno che l'app abbia già il suo widget nel
  layout (`bundle_of_kind`); a `notifications` dice quali con l'opzione interna `_own`, e lei
  non le conta più (i pallini di `aerospace` restano). Opzioni da `[widgets.apps]`. Per
  un'app qualunque (`nc::App::Other`): conversazione = `thre` o titolo, mittente = sottotitolo.
  Un'app che non ha mai avuto un numero sul Dock (Calendario; ricordato in `<chiave>.badged`
  nei default) conta ciò che ha notificato dall'avvio. Numero del Dock più alto delle notifiche
  (tolte, o database non leggibile): una conversazione `~rest` col resto, senza messaggi; così
  senza Accesso completo al disco resta il numero, e il popup dice cosa serve (vale anche per
  `slack` e `teams`; il `!` solo senza nemmeno Accessibilità). Coi dati finti le app qualunque
  non hanno widget (restano badge di `notifications`), Slack e Teams sì: lo screenshot di
  `notifications` del README va rifatto. Provato dal vero sulla barra di prova il 24/11/2026:
  Mail, Messaggi, Calendario per nome, un nome che non esiste (ignorato), Slack nel layout (non
  due volte), una notifica finta di `osascript` (Script Editor: titolo, sottotitolo, testo,
  conto 1), Mail col suo conto nella notte. Da provare: il notice di un'app qualunque, molte
  app nell'ala dell'isola, un'app col badge e senza notifiche.
- Notice dei widget delle chat, chiesto dall'utente il 24/11/2026: (1) senza notch la pill non
  cresceva a una notifica: il widget chiede il notice prima del ridisegno (`cx.notice()` poi
  `cx.redraw()`), e `Effect::Notice` aspettava solo con la barra già `dirty`, quindi partiva
  subito su una barra senza ancora la pill e si perdeva; ora aspetta sempre 0,05 s. (2) Notifica
  di sistema e notice insieme: `notice = false` lascia solo il conto; l'altra metà è di macOS
  (stile Nessuno per l'app, Centro Notifiche acceso): una campanella nel popup apre la pagina
  (`x-apple.systempreferences:com.apple.Notifications-Settings.extension?id=<bundle>`), non
  cambiamo noi le impostazioni di sistema. (3) `sound = "Tink"`: `NSSound` per nome, col
  notice. Imparato: macOS scrive la notifica nel database quando il banner esce (~5 s), quindi
  il notice arriva 5–7 s dopo; senza banner dovrebbe scriverla subito (non provato). Provato
  sulla barra di prova, due schermi senza notch, con notifiche di `osascript`: pill assente che
  compare e cresce (prima no), pill presente che cresce. Da provare con l'utente: il suono
  (non lo sento), il link alle Impostazioni, lo stile Nessuno.
- Screenshot del README rifatti tutti il 24/11/2026 (chiesto dall'utente), dalla stessa barra:
  dati finti, inglese, `catppuccin-mocha` senza vetro, due schermi senza notch, ogni widget nel
  layout con `notch = false` per le chat e `apps` = Slack e Mail (Slack ha il suo widget, quindi
  in `notifications` resta Mail). Prima erano di giorni e temi diversi (`network` era nel tema
  `macos` con l'accento rosso). Nuovi `slack.png` e `teams.png`. Guardati tutti. L'orologio è
  quello vero del momento.
- Tempo di carica in `battery` e `devices` (chiesto dall'utente: quanto manca e a che ora, anche
  sulla pill dove c'è spazio): `battery` dal `Time to Full Charge` di macOS, nel popup
  (`Completa tra 1 h 20 min · alle 18:45`; col limite `80% tra 25 min · alle 15:29`, la quota del
  tempo a 100%: `Status::to_target`) e nella pill (`25 min · 15:29`). `devices`: nessun
  dispositivo dice quanto ci mette (nell'elenco di macOS c'è solo livello e `Is Charging`), quindi
  dal ritmo degli ultimi 8 passi in su (`pace`, con l'orologio, che va avanti anche col Mac in
  stop): compare dal secondo passo visto, riparte se il livello scende, se smette di caricare o
  dopo 45 minuti senza passi; riga `Carico tra … · alle …` nel riquadro, `47 min · 15:52` nella
  pill, ridisegnate ogni minuto solo finché c'è una stima. Sulla pill è la prima cosa a sparire:
  `slim_first` di default ora `devices`, `battery`, `audio`, `system`, `claude`. Provato coi dati
  finti sulla barra di prova col notch (pill intere, slim e compatte, i due popup). Sulla barra
  vera dal 23/11/2026: 25 MB in 2 processi, 0,23% CPU, 0 processi in 30 s. Dal vero lo stesso
  giorno, col Magic Mouse in carica: dall'8% al 10% in ~5 minuti dopo l'avvio, poi nel popup
  `Carico tra 6 h 29 min · alle 21:41` (saliva di un punto ogni ~4 minuti: la stima segue quel
  ritmo; sul MacBook `devices` è compatto, quindi nella pill non si è visto). Screenshot del
  README rifatti. Da provare dal vero: il Mac in carica col limite attivo (se macOS dà già il
  tempo fino al limite, la quota è troppo bassa), quanto è giusta la stima verso la fine (non
  resti indietro vicino al 100%), la pill su uno schermo dove `devices` è intero.
- Volume di `audio` sulla pill (chiesto dall'utente, come rustybar-windows; i quattro stili dei
  mockup tutti, a scelta, di default la linea): `volume` = `line` (linea in basso lunga quanto il
  volume, sulla parte dritta del bordo), `veil` (la parte riempita fin lì con l'accento a 0,3,
  sotto il testo: quello di Windows), `solid` (accento pieno, testo in `on_primary` dove è
  coperto), `mark` (velo a 0,16 con una riga dove finisce), `slider` (com'era), `none`;
  `sliders = false` vale ancora `none`. La pill è in parti, uscita e ingresso (un dispositivo per
  tutti e due, scelto dall'utente fra quattro mockup: una pill sola, intera, con l'uscita nella
  metà bassa e il microfono, in un altro colore, mauve o blue, in quella alta; si trascina la
  metà che si vuole; `both`, ritagliata dalla pill perché un layer alto metà non può avere il
  raggio intero), con una riga fra le due;
  nessuna percentuale nella pill (tolta dall'utente lo stesso giorno: c'è nel popup), compatto
  toglie il nome, il riempimento resta sempre; slim vale solo per `slider`. Nel motore:
  `Style::level` (`Level`, `Node::level`/`level_edge`, in Lua `level`, `edge`, `edge_color`): un
  nodo fuori dal flusso, grande quanto il genitore, che si vede fino a una quota della larghezza
  (il layer è largo quanto si vede e ritaglia; i figli restano disposti su tutta la larghezza,
  così lo stesso testo in un altro colore sta sopra quello del genitore); `Node::on_slide`
  (`Sliding` in `app.rs`): un trascinamento oltre 3 pt manda l'azione a ogni movimento col valore
  di partenza più lo spostamento sulla larghezza (relativo: un clic tremolante non porta il
  volume dov'è il mouse), senza muoversi è un clic (popup). `audio` chiama CoreAudio una volta
  per punto percentuale e per 0,4 s tiene il valore trascinato sopra le letture (`HOLD`). Muto:
  il volume letto è 0, quindi niente riempimento. Provato coi dati finti sulla barra di prova
  (Mocha, senza e col vetro): i quattro stili, slim e compatto, trascinamento con eventi veri del
  mouse su uscita e microfono, clic che apre il popup: 18 MB, 0,05% CPU, 0 processi in 20 s. Da
  provare: il volume vero trascinando (cambia lo stato del Mac), la scelta nella pagina delle
  impostazioni (non aperta), il tema `macos`; lo screenshot della barra nel README è da rifare.
  Sulla barra vera dal 24/11/2026 (build dell'albero di lavoro, col lavoro non committato di
  un'altra sessione): linea sotto uscita e microfono con le percentuali vere; nel primo minuto
  36 MB in 2 processi, 0,40% CPU, 0 processi in 30 s (da rimisurare a riposo).
  Poi, lo stesso giorno, senza percentuali e con la pill unica per un dispositivo solo (provata
  coi dati finti: quattro stili, vetro, trascinamento delle due metà con eventi veri): sulla
  barra vera con le cuffie che fanno da uscita e microfono, linea in basso e linea in alto;
  32 MB in 2 processi, 0,40% CPU, 0 processi nei primi 30 s.
- Uso di `claude` sulle pill (chiesto dall'utente dopo il volume di `audio`; le tre forme dei
  mockup tutte, a scelta): `usage` = `line` (default), `veil`, `solid`, `mark`, `none`; `bars` =
  `both` (sessione nella metà bassa, settimana più tenue in quella alta) o `session` (la
  sessione su tutta la pill); `numbers = false` lascia scintilla e ora del reset (con
  `usage = "none"` i numeri restano comunque). Colore dell'account, giallo e rosso da `warning`
  e `critical` come i numeri, grigio coi dati vecchi; non si trascina. Il disegno dei livelli è
  ora in `widgets/gauge.rs` (`Look`, `Band`, `fill`, `pill`), usato da `audio` e `claude`; nel
  pieno il testo sopra prende `ui::ink` del colore. Provato coi dati finti sulla barra di prova
  (tre account): ogni stile con `both` e `session`, senza numeri, due col vetro, clic di una
  pill che apre il popup del suo account: 17 MB, 0,05% CPU, 0 processi in 20 s. Poi la pill
  unica slim e compatta (anche senza numeri: la sola scintilla col velo), e le pagine di
  `claude` e `audio` delle impostazioni via AX per pid: ogni scelta scrive il TOML, il valore
  di default toglie la chiave. Screenshot di `claude` del README rifatto.
  Imparato sulla barra vera: una metà con un clic sta sopra il testo, e il suo `hover` (di un
  tema, un colore pieno) lo copriva; quindi una metà ha il clic solo se si trascina (`audio`),
  e lascia l'`hover` alla pill sotto (`Node::hover_below`: l'utente non voleva la pill accesa a
  metà, ma tutta, sempre), e quelle di `claude` lasciano il mouse alla pill sotto.
  Sulla barra vera dal 24/11/2026, tre account.
  A riposo, dopo un'ora e mezza: 39 MB in 2 processi, 0,48% CPU, 0 processi in 60 s. Sono
  ~10 MB più delle ultime misure (28–29 MB), con la barra di prova coi dati finti ferma a
  17 MB: da capire se è questo lavoro, quello non committato delle altre sessioni che la build
  contiene, o memoria che cresce col tempo.
  Trovato con `heap`: 3272 `NSRunningApplication` (più `NSLock`, `LSASN`, dizionari) dopo
  110 minuti, uno ogni 2 s: il thread `dock` di `notifications` non finisce mai e non aveva un
  autorelease pool, quindi ciò che AppKit e Accessibility rilasciano a ogni lettura del Dock
  restava (un thread breve li libera uscendo: `cx.background` va bene così). Ora un pool per
  giro. Barra di prova con la sola `notifications` sui dati veri, 60 s: prima da 4 a 34
  oggetti, dopo da 1 a 1. Era nel codice da prima di questo lavoro: le misure fatte poco dopo
  l'avvio non lo vedevano. Non spiega i ~4 MB in più già all'avvio (32 contro 28): non
  attribuiti (`heap` senza MallocStackLogging non dice di chi sono 11 MB di allocazioni Rust).
  Sulla barra vera dal 24/11/2026, 14:39: gli oggetti restano 1 in 90 s; due minuti dopo
  l'avvio 32 MB in 2 processi. Da rimisurare dopo qualche ora: deve restare lì.
- Stampante 3D di `home` (chiesto dall'utente: icona da stampante 3D, il tempo che manca nella
  pill, un popup suo con tutto). Icona `printer3d.fill` disegnata in `gfx` (portale su due gambe,
  testina con l'ugello sulla traversa, pezzo sul piatto staccato dal fondo), scelta dall'utente fra
  tre: la prima, una scatola aperta, a 1x si leggeva come una H. Pill: icona, `45%` e, se c'è
  spazio, `1 h 20 min` (`home` primo di `slim_first`); il clic apre il popup della stampante
  (`open:printer`), quello sul logo la plancia (`open:home`); col popup già aperto una pill passa
  all'altra pagina. Popup (`View::Printer`, anche dalla freccia sul riquadro; `‹` torna alla casa,
  lampadina della luce della camera in alto): lavoro (immagine del modello, nome, stato o fase,
  avanzamento, tempo, fine, strato, inizio), un fotogramma della videocamera ogni 5 s, ugello e
  piatto con target e gli ultimi 5 minuti (una lettura ogni 10 s, tenute anche a popup chiuso),
  ventole, filamento, velocità, ugello, piatto, Wi-Fi, ore, errori in rosso. Pausa, stop e velocità
  apposta no: un clic sbagliato rovina una stampa. Le entità oltre a `status`, `progress` e
  `remaining` vengono dal registro (`config/entity_registry/list` una volta dopo `auth_ok`): quelle
  dello stesso device con lo unique id che finisce come `KEYS` (l'integrazione Bambu Lab fa
  `<seriale>_<chiave>`, in ogni lingua); `printer.entities` le nomina a mano. Ridisegnano solo il
  popup aperto (`base` sono le entità che vedono barra e Lua). Videocamera (`/api/camera_proxy`)
  e immagine del modello (`/api/image_proxy`, quando cambia) col token, in
  `~/Library/Caches/rustybar`, un file per fotogramma (un'immagine si disegna una volta per
  percorso), il vecchio tolto. `msg trigger home_view view=printer|home`. Dati finti in
  `home.json` più due immagini disegnate in `examples/mock/home/`; nuovo `printer.png` nel README.
  Provato coi dati finti sulla barra di prova (popup intero, clic veri su pill, pill della casa col
  popup aperto, freccia e `‹`) e dal vero sulla barra di prova con la P1S dell'utente: entità
  trovate tutte (la P1S non ha la temperatura della camera), videocamera, immagine del modello,
  pausa (pill gialla), stampa annullata (`failed`: pill via, popup `Stampa non riuscita`). Solo
  `home` sui dati veri: 20 MB, 0,07% CPU a riposo; popup della stampante aperto 27 MB, 0,58%
  (13 fotogrammi al minuto); chiuso di nuovo 21 MB; 0 processi. Sulla barra vera dal 24/11/2026
  (build dell'albero di lavoro, col lavoro non committato delle altre sessioni), con una stampa
  vera: `2%  7 h 0 min` sull'Odyssey, `2%` (slim) sul MQ16AHE; dopo 7 minuti 36 MB in 2
  processi, 0,40% CPU. `measure.py` nel minuto in cui `claude` legge conta anche i suoi processi,
  memoria compresa (63 MB, 14 processi): non sono della barra. Da provare con l'utente: la luce
  della camera (cambia lo stato reale), il clic sulla pill vera, una stampa che finisce
  (`finish`, orari), gli avvisi HMS e l'errore di stampa, la stampante spenta dalla presa.
- Tasto Compose (chiesto dall'utente il 25/11/2026, che su Windows usa WinCompose: ⌘ destro di
  default, toccato da solo avvia una sequenza e tenuto premuto resta ⌘; `e` → è, `E` → È, `'e` →
  é per tutte le vocali; una pagina delle impostazioni per vedere e cambiare le sequenze e per
  accenderlo). Non è un widget: `compose.rs`, `[compose]` nella config (`enabled` spento di
  default, `key`, `tap` 0,3 s, `timeout` 5 s, `sequences`), seguito da `compose::apply` all'avvio
  e a ogni reload. Un event tap di sessione attivo (tasti, modificatori, clic) su un thread suo
  col suo run loop, così scrivere non aspetta mai il main thread; serve Accessibilità, e senza
  parte da sé quando arriva (notifica distribuita `com.apple.accessibility.api`). Il tap resta
  per la vita del processo, acceso o spento con `CGEventTapEnable`. `Engine` è la logica, senza
  AppKit e coi test: il tasto passa sempre (quindi tenuto premuto è il modificatore di prima); è
  un tocco se fra pressione e rilascio non c'è altro (tasto, altro modificatore, clic) ed entro
  `tap`, coi tempi degli eventi; poi i tasti sono inghiottiti (anche il rilascio e la
  ripetizione) e il testo scritto con `CGEventTapPostEvent` (eventi con la stringa Unicode,
  16 unità l'uno, dopo il tap: non rientrano). Una sequenza completa finisce subito (`e` ed
  `e=` non stanno insieme: la pagina lo dice in rosso), una che non esiste è scritta com'è, Esc,
  clic, scorciatoia e secondo tocco la lasciano, ⌫ toglie l'ultimo tasto. Le sequenze di serie
  (`DEFAULTS`, 57: le vocali da sole col grave e dopo `'` con l'acuto, poi quelle di Linux che
  non cominciano con una vocale) non stanno nel file: `[compose.sequences]` aggiunge, cambia e,
  con un testo vuoto, toglie (`listing`, usato dalla barra e dalla pagina). Imparato: il testo
  che un evento porta (`CGEventKeyboardGetUnicodeString`) per un evento fatto da un'altra app è
  quello di quando è stato creato, senza Shift; quindi i tasti si traducono con `UCKeyTranslate`
  sul layout corrente (`uchr` preso con TIS sul main thread, riletto alla notifica del cambio di
  sorgente; tipo di tastiera dall'evento), che va su ogni thread. Mai coi dati finti né nei
  test. Niente di ciò che si scrive va nel log. Provato sulla barra di prova (dati veri, solo
  `clock`): il processo della sessione ha Accessibilità e può mandare eventi, quindi tasti veri
  (`CGEvent.post` a livello HID) nel campo `Prova qui` della pagina, solo con quella finestra
  davanti, e valore letto via AX: 17 casi (ogni vocale, maiuscole, `'e`, `"u`, `=e`, `<<`,
  tenuto 450 ms, scorciatoia con ⌘ destro, sequenza che non esiste, Esc, ⌫, secondo tocco, in
  mezzo a un testo). La pagina via AX per pid: aggiungi, cambia, rinomina, togli e rimetti
  scrivono il TOML giusto e la barra li segue; interruttore spento e riacceso. 14 MB, 0% CPU,
  0 processi in 20 s. Attenzione nelle prove: la finestra delle impostazioni di una barra di
  prova senza `RUSTYBAR_MOCK` modifica i file veri di AeroSpace e SwipeAeroSpace; e via AX il
  genitore di un campo non è la sua riga (un `AXPress` sul primo tasto del genitore ha aperto
  `rustybar.toml` nell'editor): il tasto di una riga si trova per posizione. Sulla barra vera
  dal 25/11/2026 (la build che c'era più solo questo lavoro; `[compose] enabled = true` nei
  dotfiles): `compose: on (right_cmd, 57 sequences)` nel log, gli stessi 17 casi passati lì nel
  campo `Prova qui`; 34 MB in 2 processi, 0,40% CPU nel primo minuto, 0 processi in 20 s.
  Sostituire l'app sotto la barra accesa l'ha fatta uccidere da macOS (`OS_REASON_CODESIGNING`)
  prima del `kickstart`: launchd l'ha riavviata da sé dopo qualche secondo. Da provare con
  l'utente: la tastiera vera (il tocco a 0,3 s va bene?), la riga del permesso mancante (mai
  vista: RustyBar ha già Accessibilità), un altro layout, le app che leggono il codice del tasto
  invece del testo (il testo arriva col codice 0).
- Tasto Compose, tasti sovrapposti (l'utente lo stesso giorno, dopo averlo provato: «non è
  veloce ad attivarsi e molto spesso non mi prende le lettere accentate. Deve essere
  istantaneo»). La prima versione faceva partire la sequenza solo al rilascio del tasto, e un
  tasto premuto mentre era giù lo rendeva un modificatore: scrivendo veloci la lettera arriva
  prima del rilascio di ⌘ (finiva come ⌘E, e non compariva niente), e così ⇧ per una maiuscola.
  Ora, come un mod-tap di QMK senza permissive hold: tutto ciò che succede entro `tap` dalla
  pressione, col tasto rilasciato entro `tap`, è un tocco. Un tasto che può cominciare una
  sequenza (`Rules::leads`), premuto mentre il tasto Compose è giù e può ancora essere un tocco,
  è trattenuto (`Fate::Keep`: una copia dell'evento in `State::kept`), e con lui quelli dopo e i
  loro rilasci; al rilascio in tempo sono la sequenza (`Kept::Drop`, testo scritto subito), allo
  scadere di `tap` (un `CFRunLoopTimer` sul thread del tap, `Engine::deadline`, `Input::Tick`) o
  a un clic, a ⌃/⌥ o a un tasto che non scrive ripartono com'erano (`Kept::Replay`), scorciatoie
  di ⌘ tenuto. Un tasto che non comincia nessuna sequenza (⌘C, ⌘V, ⌘Tab) è una scorciatoia
  subito; dopo `tap` lo è tutto, senza attese. ⇧, Bloc Maiusc e fn non contano (`TYPING`): si
  può premere ⇧ prima, durante o dopo il tocco. Costo, detto all'utente: col ⌘ destro una
  scorciatoia su una lettera che apre una sequenza (⌘A, ⌘S) arriva `tap` secondi dopo la
  pressione di ⌘ e lo vuole giù fino ad allora; fatta più in fretta scrive l'accento.
  Imparato: gli eventi mandati fuori dalla callback del tap (dal timer) passano per
  `CGEventPost` a livello sessione e rientrano nel tap: sono marcati in
  `kCGEventSourceUserData` (`OURS`) e lasciati passare; dentro la callback resta
  `CGEventTapPostEvent`. Un modificatore non si inghiotte e non si rimanda mai: uno che non
  passa il tap com'è resterebbe giù per macOS. Due barre col compose acceso si pestano i piedi
  (il testo scritto da una rientra nel tap dell'altra come tasto col codice 0): per provare
  sulla barra di prova, spento su quella vera. `rustybar msg compose` (`report`, `PRESSES`): le
  ultime 20 pressioni del tasto, quanto è stato giù, cosa è stato (`Outcome`), quanti tasti nel
  frattempo, dopo quanto il primo e se è stato rilasciato prima del tasto; mai cosa si è
  scritto. Provato sulla barra di prova e su quella vera (dal 25/11/2026, 21:18) coi tasti
  mandati nel campo `Prova qui`: 26 casi, i 16 di prima più lettera prima del rilascio,
  rilasciata prima di ⌘, maiuscola con ⇧ premuto durante, due tasti prima del rilascio, in
  mezzo a una parola, ⌘ tenuto e poi `a`, `a` premuto presto e ⌘ tenuto oltre `tap` (parte dal
  timer), ⌘←. Poi l'utente l'ha provato con la tastiera vera («Sì, funziona») e `msg compose`
  ha detto perché prima no: nei suoi tocchi il tasto resta giù 93–191 ms e in 6 su 8 la lettera
  è arrivata prima del rilascio (dopo 51–122 ms); una pressione di 773 ms con un tasto è passata
  da scorciatoia. `tap` resta 0,3 s.
- Tasto Compose, il segno nella barra (chiesto dall'utente il 25/11/2026 dopo aver visto che
  funzionava; forma scelta da lui fra tre mockup: linguetta al bordo come quella di `fn_keys`,
  non «al posto della mela» né «riga sotto la barra»). `compose::edge_tab`, color `peach` con
  `ui::ink`, disegnata da `bar_tree` sopra la barra (sopra la linguetta di `fn_keys` se c'è, se
  no sul margine: le pill non si muovono), su ogni schermo, mentre una sequenza aspetta i suoi
  tasti; `mark = false` la toglie (interruttore nella pagina). Il thread del tap dice al main
  thread quando `Engine::composing` cambia (`State::tell`, `show_mark`, `runtime::post`): una
  sequenza che comincia e finisce nello stesso evento (lettera prima del rilascio: 6 tocchi su 8
  dell'utente) non lo dice mai; di una che comincia la barra sa solo dopo `MARK_AFTER` (0,15 s,
  col biglietto `MARK_TICKET`), così scrivendo veloci non lampeggia niente. Perché sparisca da
  sola allo scadere di `timeout`, ora anche quello ha il timer (`Engine::deadline` è il primo
  fra tasti trattenuti e sequenza lasciata; `Tick` conta il tempo, con `>=`): prima una sequenza
  scaduta era tolta solo al tasto dopo. Imparato: ⎄ (U+2384, il segno del tasto Compose, nel
  mockup) scritto come testo a 11 pt su uno schermo 1x è un quadratino illeggibile (Apple
  Symbols). Prima una «è» in grassetto, la più leggibile di 16 segni disegnati a 1x con uno
  script; l'utente non l'ha voluta («posso fare anche altre lettere accentate»). Quindi il
  segno vero, disegnato in `gfx` come gli altri che SF Symbols non ha (`compose`,
  `compose_sign`): un anello di 9 unità spesso 2 e una barretta di 1 unità dal bordo sinistro
  al suo centro, 12×9 unità, la proporzione scelta fra 8 provate a 1x. Provato sulla barra vera coi tasti mandati (tocco
  senza lettera, cattura dello schermo dopo 0,6 s e dopo 5,4 s): linguetta col segno su tutti e
  due gli schermi, mela e pill ferme, via da sola al timeout; poi i 26 casi di prima. 34 MB in 2
  processi, 0,46% CPU nel primo minuto, 0 processi. Mentre lavoravo, alle 22:00 qualcun altro
  (un'altra sessione, o l'utente) ha messo in `/Applications` la build di `target/RustyBar.app`
  che avevo appena fatto, col segno ancora da guardare, e ha ricaricato il LaunchAgent (`runs =
  1`): un `msg compose` in quel momento ha dato `timeout`. Da provare con l'utente: la linguetta
  dal vero (il ritardo di 0,15 s, il colore), sullo schermo col notch.
- Tasto Compose, i suggerimenti (chiesti dall'utente il 26/11/2026: «un sistema di suggerimenti
  delle sequenze»; la forma l'ho scelta io, senza mockup: da confermare con lui). Quando una
  sequenza aspetta un tasto da `hints_after` secondi (0,4; `hints = false` li toglie, tutti e due
  nella pagina delle impostazioni) sotto l'inizio della barra compare un riquadro coi tasti che
  possono seguire e cosa danno; da lì segue ogni tasto subito (anche ⌫) fino alla fine della
  sequenza. Scritta di fila, una sequenza non li mostra mai: l'attesa riparte a ogni tasto
  (`HINTS_TICKET`, come `MARK_TICKET` che però conta solo inizio e fine). `compose::hints` è la
  logica, coi test: fra le sequenze che continuano da lì (`Rules::reached`, nell'ordine di
  `listing` e senza quelle che una più corta ferma prima), una voce per tasto successivo: se di lì
  ne passa una sola, tutti i tasti che restano e il suo testo (`s` `s` ß), se no i tasti che
  hanno in comune (`-` `-` per – e —) e i primi 5 testi. Una sequenza che è un'altra in
  maiuscolo (tasti e testo uguali a `to_uppercase` dei suoi: `'E` → É) non ha una voce sua, e in
  fondo c'è «⇧ per le maiuscole»: all'inizio 18 voci invece di 29, cinque per riga (le vocali,
  poi gli accenti). Il thread del tap ora dice al main thread i tasti della sequenza in corso
  (`State::told`, `show`, `follow`; `TYPED`), non solo se ce n'è una: restano lì finché dura, mai
  nel log. Il riquadro (`compose::hints_panel`) è una finestra sua (`SurfaceId::Hints`,
  `App::render_hints` a ogni render), con sfondo e vetro dei popup (`popup_shell`,
  `popup_backdrop`, ora in comune con `render_popup`), al livello dei popup, che lascia passare
  il mouse, sullo schermo che ha la tastiera (`display::focused`, `NSScreen::mainScreen`), fatta
  quando serve e tolta alla fine con la pulizia dei popup. `msg hints show [tasti]` / `hide`
  (`compose::pretend`) la disegna senza tastiera: `apply` coi dati finti ora prende le sequenze
  (non legge mai la tastiera), così lo screenshot del README si fa come gli altri
  (`screenshots.py compose`). Provato coi dati finti sulla barra di prova (inizio, `'`, `-`,
  `--`, `s`; tema Mocha col vetro e senza; pagina delle impostazioni). Sulla barra vera dal
  26/11/2026 (HEAD più solo questo lavoro), coi tasti mandati nel campo `Prova qui` e le finestre
  della barra lette con CGWindowList: 22 controlli (niente a 0,25 s dal tocco, riquadro a 0,75 s,
  cambia subito dopo `'`, via con la é; mai scrivendo di fila, anche con un tasto ogni 0,15 s;
  l'attesa che riparte dopo `"`; ⌫ torna all'inizio; esc, secondo tocco e timeout lo tolgono),
  poi i 26 casi di scrittura di prima. 35 MB in 2 processi, 0,55% CPU subito dopo le prove,
  0 processi. Da provare con l'utente: la tastiera vera (0,4 s va bene?), il riquadro sul secondo
  schermo e su quello col notch (provato solo sullo schermo principale: `mainScreen` di un'app
  non attiva dovrebbe seguire la finestra che ha la tastiera), un layout di tastiera diverso.
- Suggerimenti sopra il testo (l'utente lo stesso giorno, visto il riquadro sotto la barra:
  «sarebbe possibile mostrarlo sopra il campo di testo in cui sto scrivendo?»). `hints_at`:
  `text` (default) o `bar`, scelta nella pagina. `caret.rs` chiede all'app davanti dov'è il
  cursore (`locate(pid)`, elemento a fuoco dell'app, timeout 0,25 s a domanda), una volta, quando
  i suggerimenti stanno per comparire (i tasti di una sequenza sono inghiottiti: il cursore non
  si muove), su un thread suo (`runtime::spawn("caret")`: la prima domanda a Slack prende
  35–40 ms), poi `SPOT` e il render; un tasto arrivato nel frattempo fa ripartire l'attesa.
  `App::render_hints` mette la finestra sopra il cursore (`beside`: bordo sinistro 14 pt prima,
  così il primo tasto sta sopra il cursore; 6 pt di distanza; sotto se sopra non c'è posto, e
  resta dal lato dove è nata mentre i tasti ne cambiano la misura; coordinate di Accessibilità
  dall'alto dello schermo principale, girate in quelle di Cocoa), sullo schermo del cursore, sotto
  la sua barra; senza risposta o senza posto, sotto la barra come prima. Imparato con uno script
  che fa tutte le domande a un'app (per pid, senza portarla davanti):
  Chromium (Slack) a `AXBoundsForRange` risponde un rettangolo vuoto in fondo allo schermo
  (`0,1440 0x0`) ma a `AXSelectedTextMarkerRange` + `AXBoundsForTextMarkerRange` quello giusto
  (largo 0, alto 19): quindi prima i marker; AppKit (`NSTextField`) i marker non li ha, e per un
  intervallo vuoto dà il rettangolo una riga più su (y sbagliata dell'altezza), mentre il
  carattere prima del cursore è giusto: quindi prima il bordo destro del carattere prima (non se
  è un a capo: `AXStringForRange`), poi il sinistro di quello dopo, e l'intervallo vuoto solo
  alla fine; ogni risposta è controllata (`sane`: alta fra 4 e 200 pt, dentro l'elemento) e un
  campo di testo basso (fino a 80 pt) senza cursore vale da sé (`field`): il riquadro va sopra il
  campo. VS Code, Claude e Dia (Electron e Chromium) non hanno un elemento a fuoco
  (`kAXErrorNoValue`) finché niente chiede le loro pagine; Slack sì perché `call.rs` gliele
  chiede per le chiamate (`AXManualAccessibility`). Mai `AXEnhancedUserInterface`, che fa
  muovere male le finestre ad AeroSpace (vedi `call.rs`). Sulla barra vera dal 26/11/2026:
  27 controlli coi tasti mandati nel campo `Prova qui` (campo vuoto: riquadro sopra il campo;
  dopo una parola: sopra il cursore, stesso lato dopo ogni tasto), i 26 casi di scrittura,
  `msg hints show` sotto la barra. 34 MB in 2 processi, 0,50% CPU, 0 processi. Da provare con
  l'utente: Slack e le app native vere (Mail, Note, Telegram, WhatsApp), un testo su più righe,
  il cursore vicino al bordo alto o destro dello schermo, il secondo schermo.
- Suggerimenti, chiedere le pagine alle app (l'utente lo stesso giorno, saputo che in Claude,
  Dia e VS Code restavano sotto la barra e perché: «Sì, prova»). `hints_ask` (default acceso,
  interruttore nella pagina): un'app senza elemento a fuoco riceve `AXManualAccessibility`, una
  volta per processo (`caret::KNOWN`), e da allora mostra le sue pagine ad Accessibilità finché
  non esce (è lavoro in più per lei: non misurato). Risponde solo dal cambio di fuoco dopo
  (Claude: niente a 2 s dalla richiesta, sì più tardi), quindi si chiede all'inizio di ogni
  sequenza che aspetta (`caret::prepare`, su un thread), non solo quando i suggerimenti stanno
  per comparire: i primi in un'app possono ancora stare sotto la barra. Provato con gli script
  di prima, per pid: Claude dopo la richiesta mostra 1438 elementi e il campo dei messaggi
  (`AXTextArea`; vuoto, i marker danno tutto il campo: allora vale come campo, senza i 14 pt);
  VS Code 910, col suo `AXTextArea` alto 1 pt (vale come campo: `sane` vuole almeno 4 pt), e
  nessuna voce «Screen Reader» nella finestra né dopo 2,5 s né più tardi (il timore era la
  modalità screen reader); Dia, che l'attributo non lo elenca fra i suoi, lo prende lo stesso
  (da 97 elementi a 1410, con la `AXWebArea`): quindi si chiede a qualunque app senza elemento
  a fuoco, non solo a quelle che lo elencano; una che non lo conosce risponde «fatto» e non
  cambia. `rustybar msg caret [pid]` (`caret::report`, sul thread dell'IPC, non sul main) dice
  cosa risponde un'app. Sulla barra vera dal 26/11/2026: Claude davanti → «the field at
  924,1358, 644 by 22»; Dia con un tasto a fuoco → nessun posto; di nuovo i 27 controlli e i 26
  casi; 34 MB in 2 processi, 0,40% CPU, 0 processi. Non provato, perché vuol dire scrivere nelle
  app dell'utente: il riquadro sopra il cursore in Claude, Dia, VS Code e Slack con del testo;
  VS Code era in un workspace nascosto (finestre fuori schermo). Da provare con l'utente, e da
  chiedergli se le app gli sembrano più lente.
- Suggerimenti in Raycast (l'utente lo stesso giorno: «neanche su Raycast funzionano i
  suggerimenti sopra l'input di testo»). Raycast, aperto dal suo tasto (⌘Spazio), è un pannello
  che prende la tastiera senza che l'app venga davanti: `NSWorkspace.frontmostApplication` resta
  l'app dietro, e `caret` chiedeva il cursore a quella (che in quel momento non ha niente a
  fuoco: sotto la barra). Ora chi ha la tastiera lo dice l'elemento system-wide di
  Accessibilità (`caret::keyboard`: `AXFocusedUIElement`, e il pid con `AXUIElementGetPid`); se
  non risponde (un'app che non mostra le pagine), `AXFocusedApplication`, e solo alla fine l'app
  davanti. Imparato: in uno strumento da riga di comando l'elemento system-wide risponde
  `kAXErrorCannotComplete` subito, finché il processo non ha una `NSApplication`; aprire Raycast
  con `open -a` lo attiva (davanti c'è Raycast, e dopo Esc resta davanti senza finestre: va
  riattivata l'app di prima), mentre col tasto no: per provarlo si manda ⌘Spazio. Il timeout
  non si mette sull'elemento system-wide (varrebbe per tutto il processo, anche per `call.rs` e
  `wa.rs`): se chi ha la tastiera non risponde entro `LOCATE` (0,5 s) i suggerimenti escono
  sotto la barra. `msg compose` ora elenca anche gli ultimi suggerimenti (`SHOWN`, `note`): sopra
  il cursore o il campo di quale app, o sotto la barra perché l'app non dice dov'è il cursore;
  così si vede cosa è successo dove l'utente dice che non va, senza indovinare. Il riquadro è al
  livello 101, sopra il pannello di Raycast (livello 8). Provato sulla barra vera il 26/11/2026
  con Raycast aperto da ⌘Spazio mandato come tasto: riquadro sopra il cursore a campo vuoto e
  dopo una parola (`perchè` scritto nel campo, poi svuotato e chiuso), `msg caret` dice Raycast
  e «the app in front is pid …»; poi di nuovo i 27 controlli e i 26 casi nel campo `Prova qui`.
  33 MB in 2 processi, 0,50% CPU, 0 processi. Non provati: Spotlight e gli altri pannelli dello
  stesso tipo. «Neanche» fa pensare che non andasse anche altrove: da chiedere all'utente dove,
  e leggere `msg compose` dopo che ci ha provato.
- `audio` fermo dopo un cambio di dispositivo (l'utente il 25/11/2026: «non riesco a cambiare né
  input né output»): il cambio riusciva (CoreAudio aveva i default nuovi) ma barra e popup
  restavano su quelli vecchi, per sempre. Deadlock, visto con `sample`: `watch_volumes` teneva il
  mutex dei listener mentre toglieva quelli del dispositivo di prima, e
  `AudioObjectRemovePropertyListener` aspetta i listener in corso, che aspettavano quel mutex
  (thread `audio-work` fermo, `reading` mai più falso). Ora `HANDLES` (preso dal listener, mai
  tenuto su una chiamata a CoreAudio) è separato da `VOLUMES`. Sulla barra vera dal 25/11/2026,
  22:00: default giusti all'avvio. Da provare con l'utente: il cambio dal popup (non fatto qui:
  cambia lo stato del Mac).
- `deck` (chiesto dall'utente il 30/11/2026: i profili dello Stream Deck per VS Code e Guitar Pro
  nel notch quando lo Stream Deck non c'è; scelte sue fra quattro mockup: C a riposo, B al clic, D
  da tastiera con compose `vsc` e `gp`, ogni tasto del deck con un tasto suo). Un widget del gruppo
  `center`, dopo `now_playing`: con VS Code o Guitar Pro davanti e nessuno Stream Deck (Elgato
  `0x0FD9` "Stream Deck", o i tasti del Galleon 100 SD, Corsair `0x2B18`; `hid::Watch::of` con
  i produttori, poi `iokit::services`) è l'isola: icona dell'app e stato ai lati (branch, ↑↓,
  problemi, non salvati, debug; spartito e traccia, L M C, riproduzione) più il segno della musica
  (`now_playing::island_mark`: `now_playing` lascia l'isola, `deck::holds_notch` per generazione, e
  sullo schermo col notch non ha neanche la pill; una chiamata vince). Peek con cinque comandi
  tondi e una manopola; popup col deck intero: pagine a schede, 10 tasti 64×64, manopole (‹ ›,
  centro = premi). Da tastiera: `compose::commands` (sequenze dei widget: azione invece di testo,
  nei suggerimenti con le altre, una della config con gli stessi tasti vince), poi
  `Cx::grab_keys`: il tap manda al widget ogni tasto senza ⌘/⌃ (`Widget::key`, `KeyPress`); 1–0,
  ⇥/⇧⇥, ↑↓ la manopola prima o dopo (tutte in fila: col salto di una riga quelle a destra della
  griglia 2×2 non si raggiungevano, l'ha visto l'utente), ←→ gira, ↩ premi, esc; si chiude a esc, clic fuori, altra app davanti, 30 s
  senza tasti. Senza notch, da tastiera, una pill per il popup.
  VS Code (`vscode.rs`): lo stato del ponte dell'estensione Galleon Dev Deck
  (`~/.galleon-deck/state.json`, kqueue con `wa::watch_files`; le immagini dei tasti sono data URI
  e diventano file in `Caches/rustybar/deck`), comandi come il plugin (`cmd/*.json` per la finestra
  `owner`: slot, o i comandi permessi delle manopole), le pagine Debug ed Editor con le scorciatoie
  del profilo (`compose::press`, con l'app davanti), progetti recenti dallo `state.vscdb`.
  Guitar Pro (`guitarpro.rs`): voci di menu premute e lette con Accessibilità (abilitata,
  spuntata, titolo: Play cambia nome mentre suona), velocità ×0,5, sole chitarre nella
  multitraccia, spartiti recenti dalle preferenze; un thread suo, letture ogni 1,5 s con l'app
  davanti (solo ciò che dice l'isola), 0,5 s col deck aperto, e solo con uno schermo col notch o
  dalla tastiera. Icone di Guitar Pro in SVG disegnate dal codice (come il plugin), in cache.
  Imparato: le immagini dell'estensione nei dati finti erano ancora data URI (NSImage dà niente:
  vanno decodificate); CoreSVG disegna anche `<text>`; il popup dell'isola è largo almeno quanto
  l'isola e la griglia (`columns`) dà alle celle tutta la larghezza (anche con `width`): il deck
  sta in mezzo in una colonna `Align::Center`. Provato coi dati finti sulla barra di prova col notch
  vero (`examples/mock/deck.json`, immagini dell'estensione in `deck/`; `msg trigger deck app=…
  keyboard=1 key=… page=…`): isola a riposo, peek, popup di tutte le pagine delle due app, modo
  tastiera con i numeri, ⇥ e ↓. Dal vero sulla barra di prova (solo `deck`, compose su ⌥ destro
  per non toccare quello della barra vera, tasti mandati a livello HID): ⌥ `v` `s` `c` apre il
  deck di VS Code coi dati veri del ponte, ⇥ e ↓ vanno al deck e non all'app davanti, esc lo
  chiude e rende i tasti; 19 MB, 0,03% CPU, 0 processi in 30 s. Non provati, perché agiscono
  sulle app dell'utente: i tasti e le manopole di VS Code, tutto Guitar Pro dal vero (non era
  aperto), uno Stream Deck vero che arriva e va. Sulla barra vera dal 30/11/2026, 11:05 (build
  dell'albero di lavoro, col lavoro non committato di un'altra sessione su `caret.rs` e i
  suggerimenti; nei dotfiles `center = ["now_playing", "deck", "whatsapp", …]`): con VS Code
  davanti l'isola col branch, "fn" e il segno della musica; l'utente l'ha usato da tastiera
  (pagina Progetti, manopole). Misure solo con l'utente al lavoro: 35–38 MB in 2 processi,
  1–1,6% CPU, 0 processi; un `sample` di 10 s dà il grosso a `fn_keys` (modo dei tasti F a ogni
  cambio fra VS Code e un'altra app, ~130 ms) e al disegno, non al deck. Da rimisurare a riposo.
  Ciò che è in corso anche con l'app dietro (chiesto dall'utente lo stesso giorno: «se qualche
  azione è in esecuzione, ad esempio un comando, lo stato deve essere mostrato nella barra da
  chiusa»): un task di VS Code (`vscode::State::tasks`: slot e fissi `running`, script di
  `running` senza doppioni, la sessione di debug; nomi con `vscode::label`) o Guitar Pro che suona.
  Con l'app dietro l'isola resta al deck (`behind`): icona, nome del task (`+N` per gli altri) e
  un anello che gira (`Kind::Spinner`, un `CAShapeLayer` che ruota nel window server, come
  `Kind::Bars`), o le barre per lo spartito; accanto all'isola della musica l'icona nell'anello va
  nella sua ala destra (`deck::island_mark`, `MARK` per generazione; anche `MUSIC` di
  `now_playing` ora per generazione: un reload senza `now_playing` lasciava il suo segno); senza
  notch una pill nel gruppo `center` (il clic apre il deck). Un task finito: ✓ ✕ – per 6 s
  (`DONE`), anche mentre altri girano, da `outcome` del ponte (id e `ts` in ms; vale se il task
  c'era e non c'è più, e l'esito ha meno di 60 s). Con l'app davanti, segno e nome nell'ala destra.
  Guitar Pro si legge anche da dietro finché suona (`gp_wanted`), ma solo se è stato davanti dopo
  l'avvio: non ha eventi. Una release l'estensione la dice solo sulla sua pagina delle release.
  Dati finti: `msg trigger deck task=<slot|script|none> end=<id> result=success|error|canceled
  playing=1|0`. Provato coi dati finti sulla barra di prova col notch (deck da solo e accanto alla
  musica: in corso, due in corso, errore, successo con un altro che gira, via dopo 6 s, Guitar
  Pro dietro) e senza notch con un ritocco temporaneo di `display.rs` (tolto): pill in corso,
  finito, Guitar Pro. Con un task in corso 15 MB, 0,03% CPU, 0 processi in 30 s. Sulla barra
  vera dal 30/11/2026, 11:51 (stessa base dell'installazione di prima): 31 MB in 2 processi,
  0,52% CPU nel primo minuto, 0 processi. Da provare con l'utente: un task vero (type check,
  script, debug), un esito vero, Guitar Pro che suona dietro.
- **`halo`** (12/12/2026): le notifiche in diretta di Halo, l'app di casa dell'utente (stampe,
  robot, timer, buste paga, citofono), nel notch o in una pill al centro. Halo è nella sandbox:
  non può lanciare `rustybar msg` né aprire il socket, quindi parla con notifiche distribuite
  (`com.francescorapetti.halo.live` da Halo, `io.github.francesco-rapetti.rustybar.halo` dalla
  barra: `hello`, `bye`, `action`), col JSON nell'`object` perché la sandbox toglie `userInfo`.
  Halo descrive ogni cosa (simbolo, nome, tempo, linea, foto, tasti) e la barra la disegna: la
  barra non sa niente di casa. Formato nel README («Halo»). Scelte dell'utente sui disegni:
  isola a riposo F (simbolo e nome a sinistra, tempo e `+1` a destra, linea in fondo), con la
  musica C (la musica tiene il notch e Halo è un segno nella sua isola; una cosa `urgent`, il
  citofono, prende il notch e la musica diventa il segno, con `halo::holds_notch` come per
  `deck`), squillo A (la scheda si apre da sola con la foto grande e i tasti), mouse A (righe,
  poi al clic la scheda). Le foto arrivano in base64 e si scrivono in
  `~/Library/Caches/rustybar/halo/`, tolte quando nessuno le usa più; l'anteprima di una stampa
  sta sotto i 170 pt, la foto del citofono è larga quanto la scheda. Quando Halo si chiude
  (`NSWorkspaceDidTerminateApplicationNotification`) quello che mostrava sparisce. Dati finti:
  `msg trigger halo state=print|ring|silenced|call|door|payslips|done|none`. Provato coi dati finti sulla barra
  di prova col notch (con un notch finto temporaneo in `display.rs`, tolto: isola a riposo, segno
  nell'isola della musica e del deck, squillo che prende il notch con la scheda aperta da sola,
  porta aperta col conto alla rovescia, avviso di fine, righe sotto il mouse, scheda) e senza
  notch (pill, scheda, squillo). Con lo squillo che conta i secondi e la scheda aperta 16 MB,
  0,26% CPU; a riposo 16 MB, 0,03% CPU, 0 processi in 30 s. Provato dal vivo lo stesso giorno con
  Halo vera nella sandbox: `hello` e i tasti arrivano a Halo, da Halo è arrivato fino a un
  `object` di 70 KB (la «Prova» delle sue Impostazioni, con l'icona in PNG), uno squillo del
  citofono finto ha aperto da solo la scheda; il testo della scheda va a capo su tre righe al
  massimo. `accent` arriva sempre (con «Sistema» è l'accento del Mac). Una Halo di prova con un
  altro bundle (`com.francescorapetti.halo.citofono`) parla anch'essa con la barra: la barra pulisce
  quando si chiude una qualsiasi `com.francescorapetti.halo…`. Installata sulla barra vera il
  12/12/2026, con `halo` dopo `deck` nel `center` dei dotfiles (35 MB, 1,6% CPU sulla barra vera
  intera, 0 processi in 30 s). Da provare con l'utente: un notch vero, una stampa vera, i tasti
  premuti col mouse. Dal 13/12/2026 lo stile di tasto `small` va in una riga sua sopra gli altri,
  centrata: è «Silenzia» del citofono (scelta A dell'utente, piccolo sopra i tre tasti grandi), che
  da silenziato è spento e toglie `urgent` e `open` allo squillo.
  Il 13/12/2026 i tasti non mandavano niente: il clic dà `do:<id>:<azione>` e si divideva al primo
  «:», ma gli id di Halo ne hanno (`citofono:<id>`) e anche le azioni di Casa (`tasto:pausa`); ora
  `split_do` prende l'id più lungo tra le cose mostrate (prova `splits_a_button_back`). «Prova» non
  lo mostrava: il suo id non ha «:», e il ritorno era stato provato mandando l'azione a mano.
  Il 17/12/2026 la linea dell'isola si vedeva solo ai lati (l'utente): stava negli ultimi 2 pt
  dell'isola, alta quanto il notch, quindi al centro era dietro il notch fisico; negli screenshot si
  vede intera, perché lì il notch non c'è. Ora un'isola con una linea scende 3 pt sotto il notch
  (`Rx::island_line`, `UNDER_NOTCH`: 1 pt di nero e la linea), con simbolo e testi fermi dov'erano, e
  su uno schermo col notch la finestra della barra è alta almeno fin lì (41 pt sul MacBook, le
  finestre di AeroSpace cominciano a 42). La linea comincia dove finisce la curva dell'angolo (prima
  contava dal bordo dell'orecchia e l'angolo la tagliava) e sfuma quando l'isola cresce, come nella
  pill. Imparato: ciò che sta nell'isola fra le due ali va provato sullo schermo vero, non in uno
  screenshot. Provato coi dati finti sulla barra di prova (`offset = 640`): linea fra 39 e 41 pt, peek,
  notice e ritorno con la linea allo stesso posto; 16 MB, 0,25% CPU, 0 processi in 20 s. Sulla
  barra vera dal 17/12/2026, 20:21 (HEAD `c8794d9` più solo questo lavoro), con una pulizia vera in
  corso: isola di 41 pt, linea fra 39 e 41 anche al centro; 24 widget pronti, primo frame 44 ms, 32 MB
  in 2 processi, 0,27% CPU, 0 processi in 30 s. Visto dall'utente sullo schermo vero: la linea si
  vede intera.
- `claude` sempre nella barra e logo di Home Assistant sparito (l'utente il 15/12/2026: «non si vede
  più l'icona di home assistant», «vorrei che il widget di claude fosse sempre visibile. È il widget
  più importante»). `[displays] keep` (default `["claude"]`, nella pagina Barra e in quella del
  widget, `Sempre nella barra`): in `fit::steps` quei widget diventano compatti dopo tutti gli altri
  e vanno nella `⋯` per ultimi, solo se non ci stanno neanche da soli; `slim_first` vale come prima
  (una pill sola prima che gli altri siano compatti). Prima contava solo la distanza dal bordo:
  `claude` andava nella `⋯` subito dopo `home` e `system`. Il logo: il 13/12 alle 16:51 qualcosa
  ha svuotato tutta `~/Library/Caches` (ogni cartella lì è nata dopo), con la barra accesa; `home`
  teneva solo il percorso, e al primo ridisegno dopo `trim_cache` restava il conto senza icona.
  Ora senza il file c'è la casetta, e al ping (30 s) lo riscarica (`check_logo`); stesso difetto
  nelle icone di Guitar Pro di `deck` (ora scritte ogni volta che mancano). Imparato: ciò che sta in
  Caches può sparire con la barra accesa, un percorso tenuto va controllato. Provato coi dati finti
  sulla barra di prova col notch, quattro margini, `keep` vuoto contro default: prima `claude` nella
  `⋯` in tutti e quattro, ora mai; 20 MB, 0,14% CPU, 0 processi in 20 s. Dal vero sulla barra di
  prova: file del logo tolto, tornato in 21 s. Sulla barra vera dal 15/12/2026, 9:39 (HEAD `57e3c33` più
  solo questo lavoro): primo frame 30 ms, 29 MB in 2 processi, 0,49% CPU, 0 processi in 30 s. Lì
  (notch, 1800 pt), con un non letto di Mail nella barra, `home` e `system` vanno nella `⋯` e
  `claude` resta: per l'utente va bene così, `home` non va in `keep`. Da provare: i due controlli
  nella finestra delle impostazioni (non aperta).
- macOS 27: la barra si vedeva ma non prendeva più né clic né mouse (l'utente il 15/12/2026, appena
  aggiornato a 27.3). Con la barra dei menu nascosta, `MenuBarAgent` tiene ora sulla sua riga una
  finestra trasparente a livello 25 (`NSStatusWindowLevel`), larga quanto lo schermo e alta 39, che
  aspetta il mouse al bordo alto: sta sopra la barra (livello 20) e si prende tutto. Visto con
  `NSWindow.windowNumber(at:)`, che dice quale finestra prende il mouse in un punto. Appena il menu
  comincia a scendere quella finestra è distrutta (il menu è a 24, finestra di Window Server), e ne
  nasce una nuova quando comincia a risalire. `menucover.rs`: la barra (e il peek o l'isola
  cresciuta) sta un livello sopra di lei finché c'è, e a 20 quando non c'è, così il menu le scende
  ancora sopra; torna su 0,3 s dopo che la finestra nuova è nata, se no taglierebbe il menu che
  risale. Niente polling: `SLSRegisterNotifyProc` di SkyLight, eventi 1325 (finestra creata) e 1326
  (distrutta), con spazio (8 byte) e numero della finestra (4), consegnati solo dal run loop di
  AppKit (un `RunLoop` nudo non li riceve); per ogni finestra creata da un'app si guarda solo quella.
  I banner delle notifiche ora stanno a 23, in una finestra a tutto schermo, disegnati sotto la riga:
  la barra a 26 non li copre. Prima di macOS 27 la finestra non c'è e non cambia niente. Provato:
  test; barra di prova coi dati finti nella riga vera con una finestra finta (un binario chiamato
  `MenuBarAgent`, pannello a livello 25 che nasce e sparisce): livello 26, 20, 26, e un clic che apre
  il popup dell'orologio; 24 MB, 0,15% CPU, 0 processi in 20 s. Imparato: con un altro utente sullo
  schermo (cambio rapido utente) la sessione resta su uno schermo virtuale ` (AirPlay)` senza notch
  né barra dei menu: lì `kCGSSessionOnConsoleKey` è 0, e gli eventi del mouse di una prova vanno
  mandati con `cgSessionEventTap`. Sulla barra vera dal 15/12/2026, 13:23 (HEAD `77d293f` più solo
  questo lavoro), provata lì con la finestra vera di macOS, sullo schermo col notch: clic
  sull'orologio (popup aperto e chiuso), mouse al bordo alto (barra a 20, il menu le scende sopra
  intero), mouse via (di nuovo a 26 a menu risalito); 33 MB in 2 processi, 0,47% CPU, 0 processi in
  36 s. Da provare: il menu quando il mouse tocca il bordo alto sull'isola, che arriva fino a y 0
  (non c'era musica); più schermi; la barra dei menu sempre visibile.
- `battery`, la percentuale dentro l'icona come nella barra dei menu di macOS (l'utente il
  15/12/2026: «per recuperare ulteriore spazio»). `gfx::numbered_battery`, simbolo
  `battery.number@72`, con `+bolt.fill` (in carica) o `+powerplug.fill` (collegata e ferma) dopo il
  numero in un corpo più lungo: 13 unità di altezza, 24 di corpo, cifre del font di sistema
  ritagliate. Le cifre ritagliate sulla parte vuota si leggono poco proprio quando la carica è bassa:
  finché il riempimento non arriva al numero (sotto il 25% circa) sono piene, su un corpo più tenue.
  Colori di prima; nel popup l'icona e la percentuale restano separate. Coi dati finti sulla barra di
  prova: da 83 a 47 pt a batteria, da 79 a 56 ferma al limite, da 85 a 60 al 100%; 15 MB, 0% CPU,
  0 processi in 10 s. A 1x vista solo disegnata in un test (le cifre si leggono), non su uno schermo.
  Screenshot di `battery` e della barra rifatti (la barra da una copia del repo senza notch: accanto
  al notch non ci sta). Sulla barra vera dal 15/12/2026, 15:03 (HEAD `247461c` più solo questo
  lavoro): 24 widget pronti, `battery` da 83 a 47 pt, il 46% si legge; primo frame 38 ms, 32 MB in
  2 processi, 0,70% CPU nel primo minuto, 0 processi in 30 s. Il crash report di quel momento
  (`Launch Constraint Violation`, come alle 13:23) è il primo riavvio dopo aver sostituito l'app:
  launchd la rilancia da sé. Il fulmine in carica visto lì alle 16:11. Da provare: gli schermi a
  1x, la spina (collegata e ferma).
- Permesso Accessibilità su macOS 27.3 (l'utente il 15/12/2026, dopo le note di AeroSpace 0.22.2,
  che cambia solo questo). Apple l'ha diviso: "Accessibilità" ora è per le app assistive (entitlement
  di Apple), le altre stanno in "Ignora protezioni di sistema e app" ("System & App Protection
  Override"); chi l'aveva già lo tiene. `AXIsProcessTrustedWithOptions` col prompt non mostra più
  niente: mette solo l'app fra le "Richieste recenti" del `+`. Lo stesso indirizzo di prima
  (`Privacy_Accessibility`) apre l'elenco nuovo (visto). Il permesso può valere solo per alcune app:
  la domanda prende `AXTrustedCheckOptionTargetBundleIdentifier` (un bundle id, o `*` per tutte).
  `accessibility.rs`: `granted(app)` (il Dock per i badge, Slack, Teams e WhatsApp per le loro
  chiamate, WhatsApp per le risposte, Guitar Pro, `ALL` per il tasto Compose; ~1 µs), `name` e
  `place` per i testi, `open` per un clic, `ask` all'avvio: da 27.3 una finestra nostra con
  `CFUserNotificationDisplayAlert` su un thread suo (un `NSAlert` terrebbe ferma la barra finché
  nessuno risponde). L'elenco nuovo c'è se c'è la costante `kAXTrustedCheckTargetAllApplications`
  (`dlsym`: l'SDK qui è il 27.2 e non la conosce). Provato con una copia dal bundle id diverso, quindi
  senza permesso (e senza la chiamata che la registra fra le richieste): log, finestra, `Apri
  Impostazioni` che apre l'elenco, riga nel popup di `notifications`, pagina Compose, barra che
  risponde con la finestra aperta; col bundle id vero, dalla barra di prova: permesso riconosciuto,
  nessuna finestra, 15 MB, 0,15% CPU, 0 processi in 20 s. Sulla barra vera dal 15/12/2026, 16:09
  (HEAD `9f9a442`): 24 widget pronti, permesso riconosciuto (tasto Compose acceso, `msg caret`
  risponde), nessuna finestra; primo frame 42 ms, 30 MB in 2 processi, 0,30% CPU, 0 processi in
  30 s; al riavvio il solito `Launch Constraint Violation`, una volta. Da provare: dare il permesso
  da zero (RustyBar nelle "Richieste recenti", il tasto Compose che parte da solo: la
  notifica `com.apple.accessibility.api` è ancora nel pannello di Impostazioni), darlo solo per alcune
  app, la finestra su macOS prima di 27.3 (lì resta quella di macOS).
- `network` senza il nome della rete su macOS 27.3 (l'utente il 15/12/2026, appena aggiornato): la
  pill diceva solo `Wi-Fi`, senza banda, e nel popup nessuna rete era `Connessa`. Il nome veniva da
  `CachedScanRecord` in `State:/Network/Interface/en0/AirPort`, che su 27.3 non c'è più; tutto il
  resto è oscurato (`SSID` un byte zero, `SSID_STR` vuoto, `<redacted>` da `ipconfig getsummary` e
  `system_profiler`, `networksetup -getairportnetwork` dice di non essere connesso). Ora, senza il
  record, nome e banda da CoreWLAN (`current`: `CWInterface.ssid`, che vuole il permesso Posizione;
  la banda no), letti in `read_state` agli stessi eventi; appena il permesso arriva si rilegge.
  Provato coi dati veri sulla barra di prova: nome e banda all'avvio, rete connessa in cima
  all'elenco, nome nel riquadro; 16 MB, 0% CPU, 0 processi in 20 s; una copia col bundle id diverso,
  senza permesso: `Wi-Fi` con la banda, nessuna richiesta. Sulla barra vera dal 16/12/2026, 9:32
  (HEAD `9f9a442` più solo questo lavoro), durante una chiamata di Meet, ritrovata dopo 2 s: 24
  widget pronti, primo frame 65 ms, 34 MB in 2 processi, 0,96% CPU nel primo minuto, 0 processi in
  30 s. Lì, con l'isola della chiamata, `network` è compatto: icona e banda, senza nome (una pill
  intera con un nome lungo prende ~250 pt, 78 da compatta). Da provare: il passaggio da una rete
  all'altra, dare il permesso da zero.
  Poi (chiesto dall'utente lo stesso giorno) il nome nella pill è lungo al massimo 110 pt (`NAME`,
  come i nomi di `devices`), intero nel popup: con un nome finto lungo quanto quello di casa da 249
  a 193 pt. Provato coi dati finti sulla barra di prova (12 MB, 0% CPU, 0 processi in 15 s) e con la
  config e i dati veri sul MacBook: senza un evento in `events` la rete è intera, con un evento
  resta compatta, anche col nome corto (destra: 774 pt). `[displays] keep` con `network` lì non
  basta: un evento di tutto il giorno ha il titolo anche da compatto (159 pt; uno con l'orario
  scende a ~84). Sulla barra vera dal 16/12/2026, 9:59 (HEAD `c9dc42d` più solo questo lavoro): 24
  widget pronti, primo frame 52 ms, 32 MB in 2 processi, 0,73% CPU nel primo minuto, 0 processi in
  30 s; nel popup la rete connessa col nome. Un nome accorciato lì non si è ancora visto.
- Icona delle Galaxy Buds4 Pro (l'utente il 16/12/2026: «vorrei che le buds pro 4 avessero la loro
  icona, come in simplebar»: intesa la SketchyBar dei dotfiles). Lì era una foto di Samsung
  schiarita, fuori da git; qui è un simbolo disegnato, `galaxybuds4.pro` (`gfx::galaxy_buds`, la
  sagoma misurata sulla foto), che prende i colori del tema e del dispositivo in uso come gli altri.
  Due toni: stelo pieno col foro del microfono, testa a 0,65; a 1x non c'è posto per lo stacco che
  SF Symbols lascia fra le parti. Riconosciute da `Buds4 Pro` nel nome, come in SketchyBar, in
  `audio` (pill, uscita e ingresso, Bluetooth) e in `devices`; le altre Buds restano cuffie. Provata
  coi dati finti sulla barra di prova (pill e i due popup): 17 MB, 0% CPU, 0 processi in 20 s. A 1x
  vista solo disegnata in un test, non su uno schermo. Sulla barra vera dal 16/12/2026, 12:01 (HEAD
  `06358a0` più solo questo lavoro): 24 widget pronti, l'icona nella pill di `devices` con le Buds
  vere; primo frame 65 ms, 31 MB in 2 processi, 0,73% CPU nel primo minuto, 0 processi in 30 s. Lì
  `audio` era nella `⋯`: nella sua pill con le Buds vere non vista.
- Isola anche senza notch (l'utente il 19/12/2026: «mi piace molto i widget integrati nel notch ma non
  mi piacciono sugli schermi che non hanno il notch, sembrano widget normali»; forma scelta da lui fra
  quattro mockup: B, isola sospesa). Su uno schermo senza notch il gruppo `center` è una sola capsula
  nera staccata dal bordo, 4 pt più alta delle pill (32 in una barra da 40, raggio 16): un widget dentro
  e gli altri segni alla sua destra, come attorno al notch; cresce con la stessa molla in peek, popup e
  notice. Con niente da mostrare non c'è, e tornano gli altri segni di `fn_keys` (la linguetta).
  `[displays] island` (di default acceso, nella pagina Barra) spento ridà una pill a ciascuno; `notch =
  false` di un widget vale anche qui. È la stessa macchina dell'isola del notch con `Island::floating`
  (`notch` ed `ear` a 0, `floating_island`) e `Notch::round` (`island_path`, tonda da tutti i lati, stessi
  punti per ogni misura): in `bar_tree` però resta uno del gruppo centrale (`floating`), quindi va in mezzo
  finché può, si sposta verso il lato che ha posto, si compatta e prende lo spazio che avanza come il
  gruppo (`widen` con `Island::left` al posto di `spare`). A riposo è larga quanto ciò che mostra, senza un
  notch che tenga separate le due parti: crescendo quelle vanno ai bordi e 6 pt in giù, lontane
  dall'angolo più tondo (`FLOATING_SIDE`, `FLOATING_TOP`), e ogni layer segue la molla della forma, non
  l'ease (`Surface::spring_frames`, solo qui). Appoggiata a un lato cresce dalla parte opposta e quel bordo
  resta fermo (`grown_x`). La linea di Halo sta sul suo fondo, senza i 3 pt sotto il notch. La cache tiene
  l'isola a riposo (`<widget>|island`), così all'avvio c'è subito. I widget non chiedono più se lo schermo
  ha il notch ma se c'è un'isola (`rx.island`, `rx.notch_island`, `display::has_island` per `deck`).
  Corretto lì anche: un cambio d'app con l'isola aperta faceva ricomparire quella nuova sfumando da zero
  (si vedeva attraverso il nero); ora quel render non si anima.
  Imparato: per registrare solo la barra di prova senza ciò che c'è sullo schermo va bene ScreenCaptureKit,
  ma il filtro che include un'app aggiunge tardi le finestre nuove (due fotogrammi senza isola che non
  esistono), e quello che esclude le altre esclude per bundle id, quindi con la barra vera toglie anche
  quella di prova: va lasciata fuori dall'elenco, con un fondo colorato dietro.
  Provato coi dati finti sulla barra di prova (Mocha col vetro, Odyssey e MQ16AHE, carico del Mac oltre
  200 per altre build): musica, deck, chiamata, stampa con la linea, citofono che si apre da solo, chat da
  sole al centro esatto, un messaggio di Telegram nell'isola di WhatsApp, popup di un segno, niente da
  mostrare, `island = false`, compatta contro `home` sul 1920; crescita, ritorno e cambio di widget a
  fotogrammi. Col notch, con uno finto in una copia del repo: com'era. Primo frame 76 ms, 29 MB,
  0,05% CPU, 0 processi in 20 s; con `island = false` 30 MB. Sulla barra vera
  dal 19/12/2026, 20:04 (HEAD `70b9b62` più solo questo lavoro): 24 widget pronti, primo frame 87 ms,
  isola di Telegram su tutti e due gli schermi (intera sull'Odyssey, compatta sul MQ16AHE), il suo popup
  aperto da lì; 34 MB in 2 processi, 0,6–1,1% CPU nei primi due minuti col Mac in uso, 0 processi. Da
  provare con l'utente: il mouse vero (crescita, uscita), il MacBook col notch vero insieme a uno schermo
  senza, l'interruttore nella finestra delle impostazioni (non aperta); lo screenshot di `now_playing`
  del README è ancora quello della pill.
- Ancora da provare sul Mac vero, con l'utente: connessione e disconnessione Bluetooth, join di una
  Wi-Fi con password, slider del volume, cambio del dispositivo predefinito, "Aggiorna tutto" di
  Homebrew e riavvio di AeroSpace. I badge del Dock aspettano che l'utente dia Accessibilità a
  RustyBar.app: macOS la chiede da sé una volta sola, poi la chiedono il `!` giallo di
  `notifications` e la riga nel suo popup (provati sulla barra di prova, il clic no).
  Della M3: la riconnessione di `home` al risveglio, login e logout di `claude`. Di `fit.rs`: un
  clic dentro il popup della `⋯`.
- Notch vero (MacBook, 1800×1169): AppKit teneva la barra sotto la riga del notch anche col menu
  nascosto; il pannello ora rifiuta `constrainFrameRect` e la barra sta nella riga, a livello 20, quello del
  Dock (prima `setFloatingPanel` rimetteva ogni pannello al livello 3; a 23 copriva i banner delle
  notifiche, che col menu nascosto scendono nella riga e stanno a 21). Lati e forme compatte provati
  lì sulla barra vera; i banner sopra la barra provati con `display notification`.

## M3

Per ogni widget, prima di scrivere codice, leggi nei dotfiles plugin, helper, sezione del README e
screenshot e scrivi la specifica del comportamento (testi, colori, stati, azioni): RustyBar deve fare
le stesse cose. Fatti 1–5; resta 6, con l'utente.

1. **Home Assistant** (`plugins/home.sh`, `helpers/home_assistant.swift`,
   `helpers/home_assistant_icons.js`): popup a plancia con riquadri per luci e prese (luminosità),
   clima (+/- e modalità), tende, aspirapolvere, stampante 3D (avanzamento), scene come chip;
   disposizione dal TOML o da Lua. WebSocket `subscribe_entities` su un thread, ping ogni 30 s,
   riconnessione dopo 1 s e poi 10 s, e al risveglio; azioni con REST `POST /api/services/…`. Token
   nel portachiavi (`rustybar-home-assistant`), impostato con `rustybar secret set home-assistant`
   (da stdin, comando da aggiungere), importato una volta da `sketchybar-home-assistant`.
2. **Claude** (`plugins/claude.sh`, `helpers/claude_icon.js`): uso del piano di ogni account
   (`claude auth status --json` e `claude -p … get_usage` in stream-json, uno per
   `CLAUDE_CONFIG_DIR`), ogni 5 minuti, al risveglio e al clic, cache di 60 s; azioni
   `claude auth login`/`logout`.
3. **Docker** (`plugins/docker.sh`, `helpers/docker_icons.js`): Engine API sul socket Unix
   (`/containers/json`, `/info`, `/containers/<id>/stats`, `/events` in streaming), niente CLI; clic
   → Docker Desktop.
4. **Screenshot e README**: uno per widget e per popup, con `RUSTYBAR_MOCK`, guardati prima di usarli.
5. **Passaggio dei dotfiles**, con l'utente: config in `~/Developer/dotfiles/rustybar`, avvio da
   `after-startup-command` di AeroSpace o `rustybar service install`, i binding che spostano finestre
   mandano `rustybar msg trigger aerospace_windows`, poi SketchyBar si spegne.
6. **Release**: binario universal arm64 + x86_64, tap Homebrew.
