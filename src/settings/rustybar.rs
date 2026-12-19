//! The pages of RustyBar: the bar and the screens, the theme, the layout and one page for each
//! widget, with where it sits in the bar and its options. A Lua widget, or a key no page knows,
//! gets a control for each value it has.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSControlSize, NSFontManager, NSStackViewGravity, NSView};
use objc2_foundation::{NSEdgeInsets, NSString};
use toml_edit::{InlineTable, Table};

use super::form::{self, Form, Num, Opt, hex, opts};
use super::store::{self, Spot, Value, rb};
use crate::config::Config;
use crate::gfx::Rgba;
use crate::i18n::t;
use crate::theme::{self, Theme};
use crate::widgets::{self, KINDS};

const SIDES: [&str; 3] = ["left", "center", "right"];

/// The name, SF Symbol and description of a kind of widget.
fn info(kind: &str) -> (&'static str, &'static str, &'static str) {
    match kind {
        "apple" => (t("Menu Apple", "Apple menu"), "apple.logo", t("Il logo Apple, con i comandi del menu Apple e questa finestra.", "The Apple logo, with the commands of the Apple menu and this window.")),
        "aerospace" => ("AeroSpace", "square.grid.2x2.fill", t("I workspace di AeroSpace con le icone delle loro finestre.", "AeroSpace's workspaces with the icons of their windows.")),
        "front_app" => (t("App attiva", "Front app"), "macwindow", t("Il nome dell'app in primo piano.", "The name of the app in front.")),
        "now_playing" => (t("In riproduzione", "Now Playing"), "play.circle.fill", t("Cosa suonano Music e Spotify (o qualunque app, con l'opzione), con un player nel popup.", "What Music and Spotify are playing (or any app, with the option), with a player in the popup.")),
        "system" => (t("Sistema", "System"), "cpu", t("CPU, GPU e memoria, colorate dal carico; nel popup anche i dischi.", "CPU, GPU and memory, colored by load; the disks too in the popup.")),
        "battery" => (t("Batteria", "Battery"), "battery.75percent", t("La carica, con un'icona per il suo stato.", "The charge, with an icon for its state.")),
        "devices" => (
            t("Dispositivi", "Devices"),
            "computermouse.fill",
            t("La batteria di mouse, tastiere, controller e cuffie, anche dietro un ricevitore o un cavo.", "The battery of mice, keyboards, controllers and headphones, also behind a receiver or a cable."),
        ),
        "fn_keys" => (
            t("Tasti F", "Function keys"),
            "fn",
            t("Un segno mentre F1, F2… sono tasti standard, e i modi per cambiarli al volo.", "A mark while F1, F2… are standard keys, and quick ways to switch them."),
        ),
        "whatsapp" => (
            "WhatsApp",
            "phone.bubble.fill",
            t("I messaggi non letti di WhatsApp, da leggere e a cui rispondere dalla barra; nel notch, dove c'è.", "WhatsApp's unread messages, to read and answer from the bar; in the notch, where there is one."),
        ),
        "telegram" => (
            "Telegram",
            "paperplane.fill",
            t("I messaggi non letti di Telegram, da leggere e a cui rispondere dalla barra; nel notch, dove c'è. Prima: rustybar telegram login.", "Telegram's unread messages, to read and answer from the bar; in the notch, where there is one. First: rustybar telegram login."),
        ),
        "slack" => (
            "Slack",
            "number",
            t("I messaggi che Slack notifica su questo Mac, da leggere dalla barra; nel notch, dove c'è. Serve Accesso completo al disco.", "The messages Slack notifies on this Mac, to read from the bar; in the notch, where there is one. Needs Full Disk Access."),
        ),
        "teams" => (
            "Teams",
            "person.2.fill",
            t("I messaggi che Teams notifica su questo Mac, da leggere dalla barra; nel notch, dove c'è. Serve Accesso completo al disco.", "The messages Teams notifies on this Mac, to read from the bar; in the notch, where there is one. Needs Full Disk Access."),
        ),
        "clock" => (t("Orologio", "Clock"), "clock.fill", t("Data e ora, con un calendario nel popup.", "Date and time, with a calendar in the popup.")),
        "audio" => ("Audio", "speaker.wave.2.fill", t("L'uscita e l'ingresso in uso, con il volume.", "The output and input in use, with their volume.")),
        "network" => (t("Rete", "Network"), "wifi", t("La VPN, la rete Wi-Fi o Ethernet.", "The VPN, the Wi-Fi network or Ethernet.")),
        "events" => (t("Eventi", "Events"), "calendar", t("Il prossimo evento di oggi dai calendari del Mac.", "Today's next event from the Mac's calendars.")),
        "notifications" => (t("Notifiche", "Notifications"), "bell.badge.fill", t("I crash di RustyBar e gli aggiornamenti di Homebrew; ogni app scelta è un widget suo lì accanto, con ciò che notifica.", "RustyBar's crashes and Homebrew updates; each app you choose is a widget of its own beside it, with what it notifies.")),
        "home" => ("Home Assistant", "house.fill", t("I dispositivi di casa, in diretta, e una plancia per comandarli.", "The devices of the house, live, and a dashboard to control them.")),
        "claude" => ("Claude", "sparkle", t("Quanto dei limiti del piano ha usato ogni account Claude.", "How much of the plan's limits each Claude account has used.")),
        "halo" => (
            "Halo",
            "smallcircle.filled.circle",
            t(
                "Quello che Halo, l'app di casa, ha in corso: stampe, robot, timer, buste paga, il citofono che suona. Nel notch, o in una pillola al centro.",
                "What Halo, the app of the house, has going on: prints, the robot, timers, payslips, the intercom ringing. In the notch, or in a pill in the middle.",
            ),
        ),
        "docker" => ("Docker", "shippingbox.fill", t("I container, con i pulsanti per gestirli, e lo spazio su disco da pulire.", "The containers, with buttons to manage them, and the disk space to clean up.")),
        _ => ("", "puzzlepiece.extension.fill", t("Un widget scritto in Lua, in widgets/ accanto alla config.", "A widget written in Lua, in widgets/ next to the config.")),
    }
}

fn files() -> Vec<std::path::PathBuf> {
    [store::path(store::File::Bar), store::path(store::File::BarLocal)].into_iter().filter(|p| p.exists()).collect()
}

/// What the bar draws now, for the palette shown in the menus.
fn current_theme() -> Theme {
    Theme::from_config(&crate::config::load().map(|c| c.theme).unwrap_or_default())
}

/// The three sides of `[layout]`, as the bar reads them.
fn sides() -> [Vec<String>; 3] {
    let d = Config::default().layout;
    let get = |key: &str, d: Vec<String>| store::get_strings(&rb(&format!("layout.{key}"))).unwrap_or(d);
    [get("left", d.left), get("center", d.center), get("right", d.right)]
}

/// The kind of the widget called `name`: its `type`, or the name itself.
fn kind_of(name: &str) -> String {
    store::get_str(&rb("widgets").k(name).k("type")).unwrap_or_else(|| name.to_string())
}

/// The widgets for the sidebar: those in the bar first, in its order, then the others. Each with
/// its title, symbol and whether it's in the bar.
pub fn widget_entries(lua: &[String]) -> Vec<(String, String, &'static str, bool)> {
    let used: Vec<String> = sides().concat();
    let mut names: Vec<String> = used.iter().filter(|n| describe(n, lua).is_some()).cloned().collect();
    for name in store::keys(&rb("widgets")).into_iter().chain(KINDS.iter().map(|k| k.to_string())).chain(lua.iter().cloned()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
        .into_iter()
        .map(|name| {
            let kind = kind_of(&name);
            let (title, symbol, _) = info(&kind);
            let title = if lua.contains(&name) || title.is_empty() {
                name.clone()
            } else if name != kind {
                format!("{title} ({name})")
            } else {
                title.to_string()
            };
            let used = used.contains(&name);
            (name, title, symbol, used)
        })
        .collect()
}

// ---- the bar -----------------------------------------------------------------------------------

pub fn bar(f: &mut Form) {
    let d = Config::default();
    f.header(t("Barra", "Bar"), t("La barra in cima a ogni schermo, e cosa fa quando lo spazio non basta.", "The bar at the top of every screen, and what it does when there isn't room."), &files());
    f.group(None);
    f.number_at(t("Altezza", "Height"), Some(t("Le pillole stanno al centro, in verticale", "The pills are centered in it")), &rb("bar.height"), d.bar.height, Num::new(16.0, 120.0, 1.0, 0));
    f.number_at(t("Margine", "Margin"), Some(t("Dai bordi dello schermo alla prima e all'ultima pillola", "From the screen edges to the first and last pill")), &rb("bar.margin"), d.bar.margin, Num::new(0.0, 1000.0, 1.0, 0));
    f.number_at(t("Distanza dei popup", "Popup gap"), Some(t("Fra le pillole e i loro popup", "Between the pills and their popups")), &rb("bar.popup_gap"), d.bar.popup_gap, Num::new(0.0, 60.0, 1.0, 0));
    f.number_at(t("Spostamento in basso", "Offset"), Some(t("Abbassa la barra, per esempio per provarla sotto un'altra", "Moves the bar down, e.g. to try it under another bar")), &rb("bar.offset"), d.bar.offset, Num::new(0.0, 1000.0, 1.0, 0));
    f.toggle_at(t("Sopra la barra dei menu", "Above the menu bar"), Some(t("Quando la barra dei menu di macOS scende, resta sotto la barra, come i banner delle notifiche", "When the macOS menu bar slides in, it stays under the bar, and so do notification banners")), &rb("bar.topmost"), d.bar.topmost);

    f.group(Some(t("Schermi", "Displays")));
    f.toggle_at(
        t("Isola anche senza notch", "An island without a notch too"),
        Some(t(
            "Sugli schermi senza notch i widget al centro (In riproduzione, Deck, Halo, le chat) sono una sola isola nera sospesa nella barra, come attorno al notch; spento, una pillola ciascuno",
            "On screens without a notch the widgets in the middle (Now Playing, Deck, Halo, the chats) are one black island that hangs in the bar, as around the notch; off, a pill each",
        )),
        &rb("displays.island"),
        d.displays.island,
    );
    f.toggle_at(t("Tutto compatto col notch", "All compact with a notch"), Some(t("Sugli schermi col notch ogni widget usa la forma compatta, anche se c'è spazio", "On screens with a notch every widget draws its compact form, even with room")), &rb("displays.compact_on_notch"), d.displays.compact_on_notch);
    f.tokens_at(t("Sempre compatti", "Always compact"), Some(t("Widget compatti su ogni schermo", "Widgets compact on every screen")), &rb("displays.always_compact"), t("nessuno", "none"));
    f.tokens_or_at(t("Snelliti per primi", "Slim first"), Some(t("Senza spazio, prima che un widget diventi compatto, in quest'ordine: home senza il tempo che manca alla stampa, devices e battery senza il tempo di carica, audio senza gli slider del volume, system con la sola memoria, claude in una pillola", "With no room, before any widget turns compact, in this order: home without the time the print has left, devices and battery without the time to full, audio without its volume sliders, system with the memory alone, claude in one pill")), &rb("displays.slim_first"), &d.displays.slim_first, t("nessuno", "none"));
    f.tokens_or_at(t("Sempre nella barra", "Always in the bar"), Some(t("Senza spazio diventano compatti dopo tutti gli altri, e nel popup della pillola ⋯ vanno prima gli altri", "With no room they turn compact after all the others, and the others go in the popup of the ⋯ pill before them")), &rb("displays.keep"), &d.displays.keep, t("nessuno", "none"));
    f.tokens_at(t("Nel ⋯ col notch", "In the ⋯ with a notch"), Some(t("Widget che sugli schermi col notch vanno nel popup della pillola ⋯, anche se c'è spazio", "Widgets that go in the popup of the ⋯ pill on screens with a notch, even with room")), &rb("displays.hide_on_notch"), t("nessuno", "none"));
    f.number_at(t("Schermo grande da", "Large screen from"), Some(t("Da questa larghezza in punti uno schermo è grande: i widget Lua possono mostrare di più (ctx.large)", "From this width in points a screen is large: Lua widgets can show more (ctx.large)")), &rb("displays.large_width"), d.displays.large_width, Num::new(800.0, 10000.0, 10.0, 0));
    f.footer(t(
        "Quando i due lati non ci stanno, prima si snelliscono i widget della lista, poi i widget più lontani dal bordo diventano compatti e passano nel popup di una pillola ⋯, finché non torna lo spazio; quelli sempre nella barra per ultimi. Quando un widget deve cedere comunque, quelli che hanno ceduto prima di lui tornano interi se lo spazio che lascia basta.",
        "When the two sides don't fit, the widgets of the slim list go slim first, then the widgets farthest from their edge switch to their compact form and move to the popup of a ⋯ pill, until there's room again; those always in the bar come last. When a widget has to give way all the same, those that gave way before it take their whole form back if the room it leaves is enough.",
    ));
}

// ---- the theme ---------------------------------------------------------------------------------

const ACCENTS: &[&str] = &["accent", "rosewater", "flamingo", "pink", "mauve", "red", "maroon", "peach", "yellow", "green", "teal", "sky", "sapphire", "blue", "lavender"];

pub fn theme(f: &mut Form) {
    let d = Config::default().theme;
    let theme = current_theme();
    f.header(t("Tema", "Theme"), t("I colori, i caratteri e le forme della barra e dei popup.", "The colors, fonts and shapes of the bar and the popups."), &files());

    f.group(Some(t("Colori", "Colors")));
    // Each with its own color for the current accent
    let primary = store::get_str(&rb("theme.primary")).unwrap_or_else(|| d.primary.clone());
    let presets = theme::presets()
        .map(|(name, label)| {
            let colors = theme::palette(name).unwrap_or_default();
            let color = |n: &str| colors.iter().find(|(k, _)| *k == n).map(|(_, c)| *c);
            Opt { value: name.into(), label: label.into(), swatch: color(&primary).or(color("accent")) }
        })
        .collect();
    let preset = store::get_str(&rb("theme.preset")).unwrap_or_else(|| d.preset.clone());
    let (spot, default) = (rb("theme.preset"), toml::Value::String(d.preset.clone()));
    f.choice(t("Palette", "Palette"), None, presets, &preset, move |v| {
        store::put(&spot, Value::from(v), Some(&default));
        // The swatches of the accents and the default of the glass are the new palette's
        super::refresh_later();
    });
    f.toggle_at(
        "Liquid Glass",
        Some(t(
            "Dietro le pillole e i popup, scuro o chiaro come la palette. Di serie solo con macOS",
            "Behind the pills and the popups, dark or light as the palette. By default only with macOS",
        )),
        &rb("theme.glass"),
        // macOS, as an unknown palette is
        theme::preset(&preset).is_none(),
    );
    let accents = ACCENTS.iter().map(|n| Opt { value: n.to_string(), label: n.to_string(), swatch: theme.color(n) }).collect();
    f.choice_at(t("Colore principale", "Accent"), Some(t("Il workspace attivo, oggi, le azioni, i cursori e le barre", "The focused workspace, today, actions, sliders and bars")), &rb("theme.primary"), accents, &d.primary);

    f.group(Some(t("Testo", "Text")));
    let mut families: Vec<String> = NSFontManager::sharedFontManager(f.mtm).availableFontFamilies().iter().map(|s| s.to_string()).filter(|s| !s.starts_with('.')).collect();
    families.sort();
    // First the two whose weights the bar knows (see `gfx::FontSpec`)
    let mut fonts = vec![
        Opt { value: "Helvetica Neue".into(), label: "Helvetica Neue".into(), swatch: None },
        Opt { value: "System".into(), label: t("Sistema (SF Pro)", "System (SF Pro)").into(), swatch: None },
    ];
    fonts.extend(families.iter().filter(|n| !matches!(n.as_str(), "Helvetica Neue" | "SF Pro")).map(|n| Opt { value: n.clone(), label: n.clone(), swatch: None }));
    f.choice_at(t("Carattere", "Font"), Some(t("Grassetto e leggero solo con i primi due", "Bold and light only with the first two")), &rb("theme.font"), fonts, &d.font);
    f.number_at(t("Dimensione", "Size"), None, &rb("theme.font_size"), d.font_size, Num::new(6.0, 40.0, 1.0, 1));
    f.number_at(t("Dimensione piccola", "Small size"), Some(t("Dettagli e testi secondari", "Details and secondary text")), &rb("theme.small_size"), d.small_size, Num::new(6.0, 40.0, 1.0, 1));
    f.number_at(t("Dimensione delle icone", "Icon size"), None, &rb("theme.icon_size"), d.icon_size, Num::new(6.0, 40.0, 1.0, 1));

    f.group(Some(t("Pillole", "Pills")));
    f.number_at(t("Altezza", "Height"), None, &rb("theme.pill_height"), d.pill_height, Num::new(12.0, 100.0, 1.0, 0));
    f.number_at(t("Raggio degli angoli", "Corner radius"), None, &rb("theme.pill_radius"), d.pill_radius, Num::new(0.0, 50.0, 1.0, 0));
    f.number_at(t("Bordo", "Border"), Some(t("Non sul vetro", "Not on glass")), &rb("theme.pill_border"), d.pill_border, Num::new(0.0, 10.0, 0.5, 1));
    f.choice_at(
        t("Vetro", "Glass"),
        Some(t("Con Liquid Glass", "With Liquid Glass")),
        &rb("theme.pill_glass"),
        opts(&[("clear", t("Trasparente, come il Dock", "Clear, as the Dock")), ("regular", t("Smerigliato, come i menu", "Frosted, as the menus"))]),
        &d.pill_glass,
    );
    f.number_at(t("Spazio interno", "Padding"), None, &rb("theme.pill_padding"), d.pill_padding, Num::new(0.0, 40.0, 1.0, 0));
    f.number_at(t("Spazio fra le pillole", "Gap between pills"), None, &rb("theme.item_gap"), d.item_gap, Num::new(0.0, 40.0, 1.0, 0));

    f.group(Some("Popup"));
    f.number_at(t("Raggio degli angoli", "Corner radius"), None, &rb("theme.popup_radius"), d.popup_radius, Num::new(0.0, 50.0, 1.0, 0));
    f.number_at(t("Bordo", "Border"), None, &rb("theme.popup_border"), d.popup_border, Num::new(0.0, 10.0, 0.5, 1));
    f.number_at(t("Opacità", "Opacity"), Some(t("Senza vetro", "Without glass")), &rb("theme.popup_opacity"), d.popup_opacity, Num::new(0.2, 1.0, 0.05, 2));
    f.toggle_at(t("Sfocatura dello sfondo", "Background blur"), Some(t("Senza vetro", "Without glass")), &rb("theme.popup_blur"), d.popup_blur);
    f.number_at(t("Raggio delle righe", "Row radius"), Some(t("L'evidenziazione delle righe al passaggio del mouse", "The highlight of rows under the mouse")), &rb("theme.row_radius"), d.row_radius, Num::new(0.0, 20.0, 1.0, 0));
    f.toggle_at(t("Animazioni", "Animations"), Some(t("Si fermano anche con Riduci movimento nelle Impostazioni di Sistema", "They also stop with Reduce Motion in System Settings")), &rb("theme.animations"), d.animations);

    f.group(Some(t("Colori della palette", "Palette colors")));
    let table = rb("theme.colors");
    for name in store::keys(&table) {
        let value = store::get_str(&table.k(&name)).unwrap_or_default();
        let (t1, old) = (table.clone(), name.clone());
        let name_field = f.field(&name, t("nome", "name"), 160.0, move |new| {
            let new = new.trim().to_string();
            if new.is_empty() || !store::rename(&t1, &old, &new) {
                super::status(t("C'è già un colore con questo nome", "There's already a color with this name"), true);
            }
            super::refresh_later();
        });
        let s = table.k(&name);
        let well = f.color_well(theme.color(&value), move |c| store::set(&s, Value::from(hex(c))));
        let value_label = form::label(f.mtm, &value, 11.0, false, true);
        let s = table.k(&name);
        let menu = f.menu_button(vec![(
            t("Elimina", "Delete").into(),
            Box::new(move || {
                store::remove(&s);
                super::refresh_later();
            }),
        )]);
        f.line(&[&name_field, &well, &value_label], Some(&menu));
    }
    let t2 = table.clone();
    let add = f.button(t("Aggiungi un colore", "Add a color"), move || {
        let taken = store::keys(&t2);
        let name = (1..).map(|i| format!("color{i}")).find(|n| !taken.contains(n)).expect("a free name");
        store::set(&t2.k(&name), Value::from("#cba6f7"));
        super::refresh_later();
    });
    f.buttons(&[&add]);
    f.footer(t(
        "Un nome della palette (base, text, surface0, mauve…) cambia quel colore ovunque; un nome nuovo si può usare nelle opzioni dei widget e in Lua.",
        "A palette name (base, text, surface0, mauve…) changes that color everywhere; a new name can be used in widget options and in Lua.",
    ));
}

// ---- the layout ----------------------------------------------------------------------------------

/// The gray of the widgets' icons, as in the sidebar, and the red of a name the bar doesn't know.
const GRAY: Rgba = Rgba(0.43, 0.455, 0.506, 1.0);
const RED: Rgba = Rgba(0.92, 0.3, 0.27, 1.0);

/// How a widget of the layout shows: its title, the line under it and its symbol.
struct Shown {
    title: String,
    detail: String,
    symbol: &'static str,
}

/// A name of `[layout]` as the settings show it, or None when the bar doesn't know it: neither a
/// kind (itself, or by its `type`) nor a Lua widget.
fn describe(name: &str, lua: &[String]) -> Option<Shown> {
    if lua.iter().any(|n| n == name) {
        return Some(Shown { title: name.to_string(), detail: format!("{name} · Lua"), symbol: info("").1 });
    }
    let kind = kind_of(name);
    if !KINDS.contains(&kind.as_str()) {
        return None;
    }
    // As in the sidebar; under it, always the name of the TOML
    let (title, symbol, _) = info(&kind);
    let title = if name == kind { title.to_string() } else { format!("{title} ({name})") };
    Some(Shown { title, detail: name.to_string(), symbol })
}

/// Every widget the bar can show: the kinds, the other widgets of a kind in `[widgets]` and the
/// Lua ones.
fn known(lua: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for n in KINDS.iter().map(|k| k.to_string()).chain(store::keys(&rb("widgets"))).chain(lua.iter().cloned()) {
        if !names.contains(&n) && describe(&n, lua).is_some() {
            names.push(n);
        }
    }
    names
}

fn write_side(side: &str, list: &[String]) {
    store::set(&rb(&format!("layout.{side}")), store::strings(list));
    super::refresh_later();
}

/// The bar in small: the icons of its widgets on their sides, a red question mark for a name it
/// doesn't know.
fn preview(f: &Form, lists: &[Vec<String>; 3], lua: &[String]) -> Retained<NSView> {
    let mtm = f.mtm;
    let bar = form::Rounded::new(mtm, Some(NSColor::labelColor().colorWithAlphaComponent(0.08)), 10.0);
    form::set_width(&bar, form::GROUP_W);
    bar.heightAnchor().constraintEqualToConstant(38.0).setActive(true);
    let row = form::stack(mtm, false, 6.0);
    row.setEdgeInsets(NSEdgeInsets { top: 0.0, left: 10.0, bottom: 0.0, right: 10.0 });
    for (list, gravity) in lists.iter().zip([NSStackViewGravity::Leading, NSStackViewGravity::Center, NSStackViewGravity::Trailing]) {
        for name in list {
            let tile = match describe(name, lua) {
                Some(w) => {
                    let tile = form::icon_tile(mtm, w.symbol, GRAY);
                    tile.setToolTip(Some(&NSString::from_str(&w.title)));
                    tile
                }
                None => {
                    let tile = form::icon_tile(mtm, "questionmark", RED);
                    tile.setToolTip(Some(&NSString::from_str(name)));
                    tile
                }
            };
            row.addView_inGravity(&tile, gravity);
        }
    }
    form::pin(&row, &bar, (0.0, 0.0, 0.0, 0.0));
    Retained::into_super(bar)
}

pub fn layout(f: &mut Form, lua: &[String]) {
    f.header(t("Disposizione", "Layout"), t("Quali widget ci sono nella barra, e in che ordine.", "Which widgets are in the bar, and in what order."), &files());
    let lists = sides();
    let view = preview(f, &lists, lua);
    f.add_view(&view);
    let known = known(lua);
    let used = lists.concat();
    let free: Vec<&String> = known.iter().filter(|n| !used.contains(n)).collect();
    let titles = [t("A sinistra", "Left"), t("Al centro", "Center"), t("A destra", "Right")];
    for (i, &side) in SIDES.iter().enumerate() {
        f.group(Some(titles[i]));
        if lists[i].is_empty() {
            f.note(t("Nessun widget da questo lato.", "No widgets on this side."));
        }
        for j in 0..lists[i].len() {
            layout_row(f, lua, &known, side, &lists[i], j);
        }
        // Only widgets the bar knows, and not twice
        let items: Vec<form::Command> = free
            .iter()
            .map(|name| {
                let w = describe(name, lua).expect("known");
                let (list, name) = (lists[i].clone(), (*name).clone());
                let add: Box<dyn Fn()> = Box::new(move || {
                    let mut list = list.clone();
                    list.push(name.clone());
                    write_side(side, &list);
                });
                (w.title, w.symbol, add)
            })
            .collect();
        let title = if items.is_empty() { t("Tutti i widget sono nella barra", "Every widget is in the bar") } else { t("Aggiungi un widget", "Add a Widget") };
        let add = f.pull_down(title, items);
        f.line(&[&add], None);
        if i == 1 {
            f.footer(t(
                "In riproduzione, Deck, Halo e le chat sono una sola isola, attorno al notch o sospesa in mezzo alla barra: la prende il primo che ha qualcosa da mostrare, gli altri sono segni alla sua destra. Gli altri widget, sugli schermi col notch, vanno accanto al notch: a sinistra se c'è spazio, se no a destra, se no non si vedono.",
                "Now Playing, Deck, Halo and the chats are one island, around the notch or hanging in the middle of the bar: the first with something to show has it, the others are signs at its right. On screens with a notch the other widgets go beside it: on the left if there's room, else on the right, else they don't show.",
            ));
        }
    }
    f.footer(t(
        "Le frecce cambiano l'ordine; ⋯ sposta un widget su un altro lato, lo toglie dalla barra o apre le sue opzioni.",
        "The arrows change the order; ⋯ moves a widget to another side, removes it from the bar or opens its options.",
    ));

    f.group(Some(t("Un altro widget dello stesso tipo", "Another widget of the same kind")));
    let name_field = f.field("", t("nome, es. clock_utc", "name, e.g. clock_utc"), 170.0, |_| {});
    let kind = Rc::new(RefCell::new(KINDS[0].to_string()));
    let k = kind.clone();
    let kinds: Vec<Opt> = KINDS.iter().map(|k| Opt { value: k.to_string(), label: info(k).0.to_string(), swatch: None }).collect();
    let popup = f.popup(kinds, KINDS[0], move |v| *k.borrow_mut() = v);
    let nf = name_field.clone();
    let add = f.button(t("Aggiungi a destra", "Add on the right"), move || {
        let name: String = nf.stringValue().to_string().trim().chars().map(|c| if c.is_alphanumeric() || c == '_' { c } else { '_' }).collect();
        if name.is_empty() || sides().concat().contains(&name) || KINDS.contains(&name.as_str()) {
            super::status(t("Scegli un nome che nessun widget ha già", "Pick a name no widget has yet"), true);
            return;
        }
        store::set(&rb("widgets").k(&name).k("type"), Value::from(kind.borrow().as_str()));
        let mut right = sides()[2].clone();
        right.insert(0, name.clone());
        store::set(&rb("layout.right"), store::strings(&right));
        super::select(&format!("widget:{name}"));
    });
    f.line(&[&name_field, &popup], Some(&add));
    f.footer(t(
        "Per esempio un secondo orologio con un altro fuso orario: ha una pagina sua, con le sue opzioni.",
        "For example a second clock with another time zone: it gets a page of its own, with its own options.",
    ));
}

/// A widget of a side: its icon, title and name, ↑ ↓ and ⋯; a name the bar doesn't know in red,
/// with the fix for a typo.
fn layout_row(f: &mut Form, lua: &[String], known: &[String], side: &'static str, list: &[String], i: usize) {
    let name = list[i].clone();
    let shown = describe(&name, lua);
    let fix = shown.is_none().then(|| widgets::closest(&name, known.iter().map(String::as_str)).map(String::from)).flatten();
    let swap = |a: usize, b: usize| {
        let list = list.to_vec();
        move || {
            let mut list = list.clone();
            list.swap(a, b);
            write_side(side, &list);
        }
    };
    let up = f.icon_button("chevron.up", t("Sposta prima", "Move earlier"), swap(i, i.saturating_sub(1)));
    up.setEnabled(i > 0);
    let down = f.icon_button("chevron.down", t("Sposta dopo", "Move later"), swap(i, (i + 1).min(list.len() - 1)));
    down.setEnabled(i + 1 < list.len());

    let mut menu: Vec<(String, Box<dyn Fn()>)> = Vec::new();
    if shown.is_some() {
        let n = name.clone();
        menu.push((t("Opzioni del widget…", "Widget Options…").to_string(), Box::new(move || super::select(&format!("widget:{n}")))));
        menu.push((String::new(), Box::new(|| {})));
    }
    let moves = [("left", t("Sposta a sinistra", "Move to the Left")), ("center", t("Sposta al centro", "Move to the Center")), ("right", t("Sposta a destra", "Move to the Right"))];
    for (to, title) in moves.into_iter().filter(|(to, _)| *to != side) {
        let n = name.clone();
        menu.push((title.to_string(), Box::new(move || {
            move_to(&n, to);
            super::refresh_later();
        })));
    }
    let mut rest = list.to_vec();
    rest.remove(i);
    menu.push((t("Togli dalla barra", "Remove from the Bar").to_string(), Box::new(move || write_side(side, &rest))));
    let more = f.menu_button(menu);

    let (icon, title, detail) = match &shown {
        Some(w) => (form::icon_tile(f.mtm, w.symbol, GRAY), w.title.clone(), w.detail.clone()),
        None => {
            let detail = match &fix {
                Some(fix) => t(&format!("Widget sconosciuto: forse {fix}?"), &format!("Unknown widget: {fix}?")).to_string(),
                None => t("Widget sconosciuto: la barra lo salta", "Unknown widget: the bar skips it").to_string(),
            };
            (form::icon_tile(f.mtm, "questionmark", RED), name.clone(), detail)
        }
    };
    match fix {
        Some(fix) => {
            let mut fixed = list.to_vec();
            fixed[i] = fix.clone();
            let button = f.button(&format!("{} {fix}", t("Usa", "Use")), move || write_side(side, &fixed));
            button.setControlSize(NSControlSize::Small);
            f.item(&icon, &title, &detail, true, &[&button, &up, &down, &more]);
        }
        None => f.item(&icon, &title, &detail, shown.is_none(), &[&up, &down, &more]),
    }
}

// ---- a widget ----------------------------------------------------------------------------------

pub fn widget(f: &mut Form, name: &str, lua: &[String]) {
    let spot = rb("widgets").k(name);
    let kind = kind_of(name);
    let is_lua = lua.iter().any(|n| n == name);
    let (title, _, about) = info(if is_lua { "" } else { &kind });
    let title = if is_lua || title.is_empty() { name.to_string() } else if name != kind { format!("{title} ({name})") } else { title.to_string() };
    f.header(&title, about, &files());

    let lists = sides();
    let side = SIDES.iter().zip(&lists).find(|(_, l)| l.iter().any(|n| n == name)).map(|(s, _)| *s).unwrap_or("");
    f.group(Some(t("Nella barra", "In the bar")));
    let n = name.to_string();
    f.choice(
        t("Posizione", "Position"),
        None,
        opts(&[("left", t("A sinistra", "Left")), ("center", t("Al centro", "Center")), ("right", t("A destra", "Right")), ("", t("Non nella barra", "Not in the bar"))]),
        side,
        move |v| move_to(&n, &v),
    );
    member(f, t("Sempre compatto", "Always compact"), Some(t("La forma corta su ogni schermo, anche se c'è spazio", "The short form on every screen, even with room")), &rb("displays.always_compact"), name);
    let keep = Config::default().displays.keep;
    let keep: Vec<&str> = keep.iter().map(String::as_str).collect();
    member_or(f, t("Sempre nella barra", "Always in the bar"), Some(t("Senza spazio nella pillola ⋯ vanno prima gli altri", "With no room the others go in the ⋯ pill before it")), &rb("displays.keep"), name, &keep);
    member(f, t("Nel ⋯ col notch", "In the ⋯ with a notch"), Some(t("Sugli schermi col notch va nel popup della pillola ⋯", "On screens with a notch it goes in the popup of the ⋯ pill")), &rb("displays.hide_on_notch"), name);

    let known: &[&str] = match kind.as_str() {
        _ if is_lua => &[],
        "apple" => {
            f.group(Some(t("Opzioni", "Options")));
            f.text_at(t("Simbolo", "Symbol"), Some(t("Un SF Symbol al posto della mela", "An SF Symbol in place of the apple")), &spot.k("icon"), "apple.logo");
            &["icon"]
        }
        "aerospace" => {
            f.group(Some(t("Opzioni", "Options")));
            f.tokens_at(t("Workspace", "Workspaces"), Some(t("Una lista fissa; vuota, quelli che AeroSpace conosce", "A fixed list; empty, the ones AeroSpace knows")), &spot.k("workspaces"), t("quelli di AeroSpace", "AeroSpace's own"));
            f.toggle_at(t("Nascondi quelli vuoti", "Hide the empty ones"), Some(t("Tranne quello attivo", "Except the focused one")), &spot.k("hide_empty"), true);
            &["workspaces", "hide_empty"]
        }
        "clock" => {
            f.group(Some(t("Opzioni", "Options")));
            f.text_at(t("Data", "Date"), Some(t("Uno schema Unicode, come EEE dd/MM; l'ora segue la regione del Mac", "A Unicode pattern, such as EEE dd/MM; the time follows the region of the Mac")), &spot.k("date"), "EEE dd/MM");
            f.text_at(t("Fuso orario", "Time zone"), Some(t("Un nome come UTC o America/New_York; vuoto, quello del Mac", "A name such as UTC or America/New_York; empty, the Mac's")), &spot.k("timezone"), t("quello del Mac", "the Mac's"));
            &["date", "timezone"]
        }
        "audio" => {
            f.group(Some(t("Opzioni", "Options")));
            let looks = opts(&[
                ("line", t("Linea in basso", "Line at the bottom")),
                ("veil", t("Velo sulla pillola", "Veil over the pill")),
                ("solid", t("Pillola piena", "Filled pill")),
                ("mark", t("Velo con tacca", "Veil with a mark")),
                ("slider", t("Cursore", "Slider")),
                ("none", t("Niente", "Nothing")),
            ]);
            f.choice_at(t("Volume nella barra", "Volume in the bar"), Some(t("Come la pillola mostra il volume dell'uscita e dell'ingresso; tranne che col cursore, si cambia trascinando sulla pillola", "How the pill shows the volume of the output and of the input; but for the slider, a drag across the pill changes it")), &spot.k("volume"), looks, "line");
            &["volume"]
        }
        "system" => {
            f.group(Some(t("Opzioni", "Options")));
            f.number_at(t("Gialla da", "Yellow from"), Some(t("CPU e GPU, in percentuale", "CPU and GPU, in percent")), &spot.k("warning"), 75.0, Num::new(0.0, 100.0, 1.0, 0));
            f.number_at(t("Rossa da", "Red from"), None, &spot.k("critical"), 90.0, Num::new(0.0, 100.0, 1.0, 0));
            f.number_at(t("Disco giallo da", "Disk yellow from"), Some(t("Spazio usato, in percentuale", "Space used, in percent")), &spot.k("storage_warning"), 90.0, Num::new(0.0, 100.0, 1.0, 0));
            f.number_at(t("Disco rosso da", "Disk red from"), None, &spot.k("storage_critical"), 95.0, Num::new(0.0, 100.0, 1.0, 0));
            &["warning", "critical", "storage_warning", "storage_critical"]
        }
        "events" => {
            f.group(Some(t("Opzioni", "Options")));
            let mins = Num::new(0.0, 600.0, 1.0, 0);
            f.number_at(t("Gialla da", "Yellow from"), Some(t("Minuti prima dell'evento", "Minutes before the event")), &spot.k("soon"), 30.0, mins);
            f.number_at(t("Arancione da", "Peach from"), None, &spot.k("sooner"), 15.0, mins);
            f.number_at(t("Rossa da", "Red from"), None, &spot.k("imminent"), 5.0, mins);
            &["soon", "sooner", "imminent"]
        }
        "devices" => {
            f.group(Some(t("Nella barra", "In the bar")));
            f.number_at(t("Quando scende a", "When it drops to"), Some(t("Un dispositivo collegato va nella barra da questa carica in giù, in percentuale", "A connected device goes in the bar from this charge down, in percent")), &spot.k("low"), 20.0, Num::new(0.0, 100.0, 1.0, 0));
            f.toggle_at(t("Sempre tutti", "Always all of them"), Some(t("Ogni dispositivo collegato, con qualunque carica", "Every connected device, whatever its charge")), &spot.k("always"), false);
            let pinned = spot.k("pinned");
            member(f, t("Sempre i mouse e i trackpad", "Always mice and trackpads"), None, &pinned, "mouse");
            member(f, t("Sempre le tastiere", "Always keyboards"), None, &pinned, "keyboard");
            member(f, t("Sempre i controller", "Always controllers"), None, &pinned, "controller");
            f.group(Some(t("Opzioni", "Options")));
            f.toggle_at(
                t("Ricevitori e cavi", "Receivers and cables"),
                Some(t("Anche Razer, Logitech, ROG e lo Steam Controller dietro il loro ricevitore o un cavo, non solo il Bluetooth", "Razer, Logitech, ROG and the Steam Controller behind their receiver or a cable too, not just Bluetooth")),
                &spot.k("receivers"),
                true,
            );
            &["low", "always", "pinned", "receivers", "names"]
        }
        "whatsapp" | "telegram" | "slack" | "teams" => {
            // Slack and Teams notify what counts themselves: nothing muted comes
            let notified = matches!(kind.as_str(), "slack" | "teams");
            f.group(Some(t("Cosa conta", "What counts")));
            if !notified {
                f.toggle_at(t("Anche le chat silenziate", "Muted chats too"), None, &spot.k("muted"), false);
            }
            f.toggle_at(if notified { t("Anche canali e gruppi", "Channels and groups too") } else { t("Anche i gruppi", "Groups too") }, None, &spot.k("groups"), true);
            if kind == "telegram" {
                f.toggle_at(t("Anche i canali", "Channels too"), Some(t("Vale al prossimo avvio della barra", "From the next start of the bar")), &spot.k("channels"), false);
            }
            f.toggle_at(t("Nella barra anche senza messaggi", "In the bar with no messages too"), Some(t("Per aprire le chat recenti quando non c'è niente da leggere", "To open the recent chats when there's nothing to read")), &spot.k("always"), false);
            f.number_at(t("Chat recenti", "Recent chats"), Some(t("Quante chat senza niente da leggere il popup elenca sotto le altre", "How many chats with nothing to read the popup lists under the others")), &spot.k("recent"), 5.0, Num::new(0.0, 30.0, 1.0, 0));
            f.group(Some(t("Opzioni", "Options")));
            f.toggle_at(
                t("Nell'isola", "In the island"),
                Some(t(
                    "Attorno al notch o in mezzo alla barra: da sola, o un segno nell'isola della musica; un messaggio nuovo la allunga per un momento. Spento, una pillola",
                    "Around the notch or in the middle of the bar: by itself, or a sign in the music's island; a new message grows it for a moment. Off, a pill",
                )),
                &spot.k("notch"),
                true,
            );
            f.toggle_at(t("Testo del messaggio nell'isola", "The message's text in the island"), Some(t("Spento, solo chi ha scritto", "Off, only who wrote")), &spot.k("preview"), true);
            f.toggle_at(t("Chat sotto il mouse", "Chats under the mouse"), Some(t("Col mouse sopra si allunga con le chat da leggere", "Under the mouse it grows with the chats to read")), &spot.k("hover"), true);
            f.toggle_at(
                t("Avviso di un messaggio nuovo", "Notice of a new message"),
                Some(t("L'isola o la pill si allunga per un momento; spento, cambia solo il conto (per chi tiene la notifica dell'app)", "The island or the pill grows for a moment; off, only the count changes (for who keeps the app's own notification)")),
                &spot.k("notice"),
                true,
            );
            f.text_at(t("Suono dell'avviso", "Sound of the notice"), Some(t("Un suono di macOS per nome: Tink, Glass, Pop, Ping… Vuoto, nessuno", "One of macOS's sounds by name: Tink, Glass, Pop, Ping… Empty, none")), &spot.k("sound"), t("nessuno", "none"));
            match kind.as_str() {
                "telegram" => &["muted", "groups", "channels", "always", "recent", "notch", "preview", "hover", "notice", "sound"],
                "slack" | "teams" => &["groups", "always", "recent", "notch", "preview", "hover", "notice", "sound"],
                _ => &["muted", "groups", "always", "recent", "notch", "preview", "hover", "notice", "sound"],
            }
        }
        "fn_keys" => {
            fn_keys(f, &spot, !side.is_empty());
            &["show", "hover", "hotkey", "apps", "media_apps"]
        }
        "notifications" => {
            notifications(f, &spot);
            &["apps", "brewfile", "brew"]
        }
        "home" => {
            home(f, &spot);
            &["server", "dashboard", "watch", "groups", "printer"]
        }
        "claude" => {
            claude(f, &spot);
            &["color", "default_account", "warning", "critical", "usage", "bars", "numbers", "accounts"]
        }
        "now_playing" => {
            f.group(Some(t("Opzioni", "Options")));
            f.toggle_at(t("Anche in pausa", "Also when paused"), Some(t("Nella barra resta, attenuato, la traccia in pausa", "The paused track stays in the bar, dimmed")), &spot.k("paused"), true);
            f.toggle_at(
                t("Nell'isola", "In the island"),
                Some(t(
                    "Nero come il notch, attorno a lui o sospeso in mezzo alla barra: si allunga in giù col mouse, al clic e quando cambia la traccia. Spento, una pillola",
                    "Black as the notch, around it or hanging in the middle of the bar: it grows down under the mouse, on a click and when the track changes. Off, a pill",
                )),
                &spot.k("notch"),
                true,
            );
            f.toggle_at(
                t("Controlli sotto il mouse", "Controls under the mouse"),
                Some(t(
                    "Col mouse sopra, la pillola si allunga in giù con l'avanzamento, ⏮ ⏯ ⏭ e, per Music e Spotify, casuale e ripeti",
                    "With the mouse on it, the pill grows down with the progress, ⏮ ⏯ ⏭ and, for Music and Spotify, shuffle and repeat",
                )),
                &spot.k("hover"),
                true,
            );
            f.toggle_at(
                t("Anche le altre app", "Other apps too"),
                Some(t(
                    "Browser, Podcast e le altre, con un processo perl sempre acceso: un trucco che un aggiornamento di macOS può chiudere",
                    "Browsers, Podcasts and the others, with a perl process always running: a trick that a macOS update may end",
                )),
                &spot.k("other_apps"),
                false,
            );
            f.toggle_at(
                t("Colori della copertina", "Cover colors"),
                Some(t("Il popup prende i colori dalla copertina di quello che suona", "The popup takes its colors from the cover of what plays")),
                &spot.k("cover_colors"),
                true,
            );
            f.toggle_at(
                t("Chiamate", "Calls"),
                Some(t(
                    "Durante una chiamata di Google Meet, Slack o Teams, al posto della musica: microfono, videocamera, mano ed Esci",
                    "During a Google Meet, Slack or Teams call, in place of the music: mic, camera, hand and Leave",
                )),
                &spot.k("calls"),
                true,
            );
            f.toggle_at(
                t("Tasto della dettatura", "Dictation key"),
                Some(t(
                    "Durante una chiamata il tasto 🎤 disattiva e riattiva il microfono, al posto della dettatura",
                    "During a call the 🎤 key mutes and unmutes the mic, in place of dictation",
                )),
                &spot.k("dictation_key"),
                true,
            );
            &["paused", "notch", "hover", "other_apps", "cover_colors", "calls", "dictation_key"]
        }
        "halo" => {
            f.group(Some(t("Opzioni", "Options")));
            f.toggle_at(
                t("Nell'isola", "In the island"),
                Some(t(
                    "Attorno al notch o in mezzo alla barra; mentre suona la musica è un segno nella sua isola, ma il citofono prende l'isola. Spento, una pillola",
                    "Around the notch or in the middle of the bar; while music plays it's a mark in its island, but the intercom takes the island. Off, a pill",
                )),
                &spot.k("notch"),
                true,
            );
            f.toggle_at(t("Righe sotto il mouse", "Rows under the mouse"), Some(t("Col mouse sopra si allunga con una riga per ogni cosa in corso", "Under the mouse it grows with a row for each thing going on")), &spot.k("hover"), true);
            f.note(t("Cosa mostrare lo decide Halo, nelle sue Impostazioni › Notifiche in diretta.", "What to show is up to Halo, in its Settings › Live notifications."));
            &["notch", "hover"]
        }
        "front_app" | "battery" | "network" | "docker" => {
            f.group(Some(t("Opzioni", "Options")));
            f.note(t("Questo widget non ha opzioni.", "This widget has no options."));
            &[]
        }
        _ => &[],
    };
    others(f, &spot, known, is_lua || !KINDS.contains(&kind.as_str()));
}

/// Moves `name` to the end of `side` ("" takes it out of the bar).
fn move_to(name: &str, side: &str) {
    let lists = sides();
    for (key, list) in SIDES.iter().zip(lists) {
        let mut new: Vec<String> = list.iter().filter(|n| *n != name).cloned().collect();
        if *key == side {
            new.push(name.to_string());
        }
        if new != list {
            store::set(&rb(&format!("layout.{key}")), store::strings(&new));
        }
    }
    super::refresh_sidebar_later();
}

/// A switch for whether `name` is in the list at `spot`.
fn member(f: &mut Form, title: &str, help: Option<&str>, spot: &Spot, name: &str) {
    member_or(f, title, help, spot, name, &[]);
}

/// As `member`, for a list that is `default` without its key.
fn member_or(f: &mut Form, title: &str, help: Option<&str>, spot: &Spot, name: &str, default: &[&str]) {
    let default: Vec<String> = default.iter().map(|d| d.to_string()).collect();
    let on = store::get_strings(spot).unwrap_or_else(|| default.clone()).iter().any(|n| n == name);
    let (s, n) = (spot.clone(), name.to_string());
    f.toggle(title, help, on, move |v| {
        let mut list: Vec<String> = store::get_strings(&s).unwrap_or_else(|| default.clone()).into_iter().filter(|x| *x != n).collect();
        if v {
            list.push(n.clone());
        }
        store::put(&s, store::strings(&list), Some(&toml::Value::Array(default.iter().map(|d| toml::Value::String(d.clone())).collect())));
    });
}

/// The page of `fn_keys`: the mode now, which the switch changes at once (through the bar, which
/// keeps track of the apps that want one, when it's in the bar), where the marks go and the ways
/// to switch.
fn fn_keys(f: &mut Form, spot: &Spot, in_bar: bool) {
    f.group(Some(t("Adesso", "Now")));
    f.toggle(
        t("Tasti F1, F2… standard", "F1, F2… as standard keys"),
        Some(t("Luminosità, volume e musica allora vogliono fn; come in Impostazioni Tastiera", "Brightness, volume and music then want fn; as in Keyboard Settings")),
        widgets::fn_keys::mode(),
        move |v| widgets::fn_keys::request(v, in_bar),
    );
    f.group(Some(t("Dove si vede, mentre sono standard", "Where it shows, while they're standard")));
    let show = spot.k("show");
    let mark = |f: &mut Form, title: &str, help: &str, name: &str| member_or(f, title, Some(help), &show, name, &["key"]);
    mark(f, t("Tasto fn", "fn key"), t("Una pillola come il tasto fn, al posto del widget; un pallino se la barra non ha spazio", "A pill like the fn key, in the widget's place; a dot when the bar has no room"), "key");
    mark(f, t("Pallino", "Dot"), t("Solo un pallino nel colore d'accento, al posto del widget", "Just a dot in the accent color, in the widget's place"), "dot");
    mark(f, t("Sulla mela", "On the Apple logo"), t("fn in alto accanto al logo", "fn up beside the logo"), "apple");
    mark(f, t("Nell'isola", "In the island"), t("fn a destra nell'isola, accanto alle barre di In riproduzione; nel notch anche da solo se non suona niente. Dove c'è un'isola gli altri segni non compaiono", "fn at the right of the island, beside the bars of Now Playing; in the notch by itself too when nothing plays. Where there's an island the other marks don't show"), "island");
    mark(f, t("Dopo i workspace", "After the workspaces"), t("Una F nella pillola di AeroSpace, come uno dei suoi modi", "An F in AeroSpace's pill, as one of its modes"), "aerospace");
    mark(f, t("Linguetta al bordo", "Tab at the edge"), t("Al bordo sinistro dello schermo, prima della barra", "At the left edge of the screen, before the bar"), "edge");
    f.group(Some(t("Per cambiarli", "To switch them")));
    f.toggle_at(
        t("Controlli sotto il mouse", "Controls under the mouse"),
        Some(t("Col mouse sopra, il tasto fn o il pallino si allunga con l'interruttore e la scorciatoia", "With the mouse on it, the fn key or the dot grows with the switch and the shortcut")),
        &spot.k("hover"),
        true,
    );
    f.text_at(
        t("Scorciatoia", "Shortcut"),
        Some(t("Come le scrive AeroSpace, per esempio ctrl-alt-f; non chiede permessi", "As AeroSpace writes them, e.g. ctrl-alt-f; it asks for no permission")),
        &spot.k("hotkey"),
        "ctrl-alt-f",
    );
    f.tokens_at(
        t("App coi tasti F", "Apps with F keys"),
        Some(t("Bundle id delle app in cui F1, F2… sono standard mentre sono in primo piano", "Bundle ids of the apps where F1, F2… are standard while they're in front")),
        &spot.k("apps"),
        "com.example.app",
    );
    f.tokens_at(
        t("App coi tasti speciali", "Apps with special keys"),
        Some(t("Bundle id delle app in cui F1, F2… fanno luminosità, volume e musica mentre sono in primo piano", "Bundle ids of the apps where F1, F2… do brightness, volume and music while they're in front")),
        &spot.k("media_apps"),
        "com.example.app",
    );
    f.footer(t(
        "Anche dal menu Apple, con un clic su un segno e con rustybar msg trigger fn_keys [mode=on|off], per un tasto di AeroSpace. Nelle altre app, il modo scelto a mano.",
        "Also from the Apple menu, with a click on a mark and with rustybar msg trigger fn_keys [mode=on|off], for an AeroSpace binding. In the other apps, the mode switched by hand.",
    ));
}

/// `~/…` for a path in the home folder.
fn tilde(path: &std::path::Path) -> String {
    let home = crate::config::home();
    match path.strip_prefix(&home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

fn notifications(f: &mut Form, spot: &Spot) {
    f.group(Some(t("Badge del Dock", "Dock badges")));
    f.tokens_at(t("App", "Apps"), Some(&format!(
        "{} “{}” {}",
        t("Bundle id o nomi di app, come com.tinyspeck.slackmacgap o Mail: ognuna è un widget suo con ciò che notifica; servono", "Bundle ids or names of apps, such as com.tinyspeck.slackmacgap or Mail: each is a widget of its own with what it notifies; it needs"),
        crate::accessibility::name(),
        t("e, per i testi, Accesso completo al disco", "and, for the texts, Full Disk Access"),
    )), &spot.k("apps"), t("nessuna", "none"));
    let s = spot.k("apps");
    let pick = f.button(t("Aggiungi un'app…", "Add an app…"), move || {
        if let Some(id) = form::choose_file(Some(std::path::Path::new("/Applications")), true).and_then(|p| form::bundle_id(&p)) {
            let mut list = store::get_strings(&s).unwrap_or_default();
            if !list.contains(&id) {
                list.push(id);
                store::set(&s, store::strings(&list));
            }
            super::refresh_later();
        }
    });
    f.buttons(&[&pick]);

    f.group(Some("Homebrew"));
    let current = store::get_str(&spot.k("brewfile")).unwrap_or_default();
    let s = spot.k("brewfile");
    let field = f.field(&current, "~/Brewfile", 220.0, move |v| {
        let v = v.trim();
        if v.is_empty() { store::remove(&s) } else { store::set(&s, Value::from(v)) }
        super::refresh_sidebar_later();
    });
    let s = spot.k("brewfile");
    let choose = f.button(t("Scegli…", "Choose…"), move || {
        if let Some(p) = form::choose_file(Some(&crate::config::home()), false) {
            store::set(&s, Value::from(tilde(&p)));
            super::refresh_later();
        }
    });
    let row = form::stack(f.mtm, false, 6.0);
    row.addArrangedSubview(&field);
    row.addArrangedSubview(&choose);
    f.row(t("Brewfile", "Brewfile"), Some(t("I pacchetti di cui cercare gli aggiornamenti, ogni ora", "The packages to check for updates, every hour")), &row);
    f.toggle_at(t("Tutti i pacchetti", "Every package"), Some(t("Senza Brewfile: tutto ciò che è installato", "Without a Brewfile: everything installed")), &spot.k("brew"), false);
}

/// The text of a key of an entity of Home Assistant, which is either a string (its id) or a table.
fn entity_key(v: &toml::Value, key: &str) -> String {
    match v {
        toml::Value::String(s) if key == "id" => s.clone(),
        toml::Value::Table(t) => t.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string(),
        _ => String::new(),
    }
}

/// Writes `key` of the entity at `spot`: a string becomes a table when it gets a name or an icon,
/// and a table with only its id goes back to a string.
fn set_entity_key(spot: &Spot, key: &str, value: &str) {
    let (key, value) = (key.to_string(), value.trim().to_string());
    store::update(spot, move |v| {
        if let Some(id) = v.as_str().map(String::from) {
            let mut t = InlineTable::new();
            t.insert("id", Value::from(id));
            let decor = v.decor().clone();
            *v = Value::InlineTable(t);
            *v.decor_mut() = decor;
        }
        if let Value::InlineTable(t) = v {
            if value.is_empty() {
                t.remove(&key);
                // Or the spaces around the keys that were there go wrong
                t.fmt();
            } else if let Some(old) = t.get_mut(&key) {
                let decor = old.decor().clone();
                *old = Value::from(value.as_str());
                *old.decor_mut() = decor;
            } else {
                t.insert(&key, Value::from(value.as_str()));
                t.fmt();
            }
            if t.len() == 1
                && let Some(id) = t.get("id").and_then(|i| i.as_str()).map(String::from)
            {
                let decor = v.decor().clone();
                *v = Value::from(id);
                *v.decor_mut() = decor;
            }
        }
    });
}

/// Commands to move or delete element `i` of the list at `spot`, of `n`.
pub(super) fn list_menu(spot: &Spot, i: usize, n: usize) -> Vec<(String, Box<dyn Fn()>)> {
    let mut items: Vec<(String, Box<dyn Fn()>)> = Vec::new();
    if i > 0 {
        let s = spot.clone();
        items.push((t("Sposta su", "Move up").into(), Box::new(move || {
            store::swap(&s, i, i - 1);
            super::refresh_later();
        })));
    }
    if i + 1 < n {
        let s = spot.clone();
        items.push((t("Sposta giù", "Move down").into(), Box::new(move || {
            store::swap(&s, i, i + 1);
            super::refresh_later();
        })));
    }
    let s = spot.i(i);
    items.push((t("Elimina", "Delete").into(), Box::new(move || {
        store::remove(&s);
        super::refresh_later();
    })));
    items
}

fn home(f: &mut Form, spot: &Spot) {
    f.group(Some(t("Server", "Server")));
    f.text_at(t("Indirizzo", "Address"), Some(t("Il server di Home Assistant", "The Home Assistant server")), &spot.k("server"), "http://homeassistant.local:8123");
    f.text_at(t("Plancia", "Dashboard"), Some(t("Cosa apre «Apri Home Assistant»: un percorso sul server o un URL", "What \"Open Home Assistant\" opens: a path on the server or a URL")), &spot.k("dashboard"), "/");
    let token = f.button(t("Imposta il token…", "Set the token…"), ask_token);
    f.row(t("Token", "Token"), Some(t("Un token di accesso a lungo termine, nel Portachiavi come rustybar-home-assistant", "A long-lived access token, in the keychain as rustybar-home-assistant")), &token);
    f.tokens_at(t("Entità per Lua", "Entities for Lua"), Some(t("Quelle che i widget Lua leggono con rb.home.state, oltre ai riquadri", "The ones Lua widgets read with rb.home.state, besides the tiles")), &spot.k("watch"), t("nessuna", "none"));

    let groups = spot.k("groups");
    let count = store::len(&groups);
    for g in 0..count {
        let group = groups.i(g);
        let title = store::get_str(&group.k("title")).unwrap_or_default();
        f.group(Some(&if title.is_empty() { format!("{} {}", t("Gruppo", "Group"), g + 1) } else { title.clone() }));
        let s = group.k("title");
        let title_field = f.field(&title, t("titolo del gruppo", "group title"), 220.0, move |v| {
            store::set(&s, Value::from(v.trim()));
            super::refresh_later();
        });
        let menu = f.menu_button(list_menu(&groups, g, count));
        f.line(&[&form::label(f.mtm, t("Titolo", "Title"), 13.0, false, false), &title_field], Some(&menu));
        let entities = group.k("entities");
        let list = store::get(&entities).and_then(|v| v.as_array().cloned()).unwrap_or_default();
        for (e, v) in list.iter().enumerate() {
            let fields: Vec<_> = [("id", "light.living_room", 190.0), ("name", t("nome", "name"), 150.0), ("icon", t("icona", "icon"), 80.0)]
                .into_iter()
                .map(|(key, placeholder, width)| {
                    let s = entities.i(e);
                    f.field(&entity_key(v, key), placeholder, width, move |value| {
                        if key == "id" && value.trim().is_empty() {
                            return;
                        }
                        set_entity_key(&s, key, &value);
                    })
                })
                .collect();
            let menu = f.menu_button(list_menu(&entities, e, list.len()));
            f.line(&[&fields[0], &fields[1], &fields[2]], Some(&menu));
        }
        let s = entities.clone();
        let add = f.button(t("Aggiungi un'entità", "Add an entity"), move || {
            store::push(&s, Value::from("light.new"));
            super::refresh_later();
        });
        f.buttons(&[&add]);
    }
    let s = groups.clone();
    let add = f.button(t("Aggiungi un gruppo", "Add a group"), move || {
        let mut t = Table::new();
        t.insert("title", toml_edit::value(crate::i18n::t("Nuovo gruppo", "New group")));
        t.insert("entities", toml_edit::value(toml_edit::Array::new()));
        store::push_table(&s, t);
        super::refresh_later();
    });
    f.group(None);
    f.buttons(&[&add]);
    f.footer(t(
        "Ogni gruppo è un titolo con i suoi riquadri. L'icona è un'icona di Home Assistant (lightbulb, fan…); vuota, quella del tipo di entità.",
        "Each group is a title with its tiles. The icon is a Home Assistant icon (lightbulb, fan…); empty, the one of the kind of entity.",
    ));

    f.group(Some(t("Stampante 3D", "3D printer")));
    let printer = spot.k("printer");
    f.text_at(t("Presa", "Plug"), None, &printer.k("plug"), "switch.printer");
    f.text_at(t("Spegnimento", "Turn off"), Some(t("Uno script che non fa niente mentre stampa", "A script that does nothing while it prints")), &printer.k("off"), "script.printer_off");
    f.text_at(t("Stato", "Status"), None, &printer.k("status"), "sensor.printer_status");
    f.text_at(t("Avanzamento", "Progress"), Some("%"), &printer.k("progress"), "sensor.printer_progress");
    f.text_at(t("Tempo rimanente", "Time left"), Some(t("In ore", "In hours")), &printer.k("remaining"), "sensor.printer_remaining");
    f.footer(t(
        "Mentre stampa ha una pillola sua, che apre tutto sulla stampante: temperature, ventole, filamento, la videocamera. Con l'integrazione Bambu Lab il resto delle entità si trova da sé, da quella dello stato.",
        "While it prints it has a pill of its own, which opens all about the printer: temperatures, fans, filament, the camera. With the Bambu Lab integration the other entities are found by themselves, from the one of the status.",
    ));
}

/// Asks for the Home Assistant token and saves it in the keychain, where the widget reads it.
fn ask_token() {
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSSecureTextField};
    use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
    let Some(mtm) = objc2::MainThreadMarker::new() else { return };
    let alert = NSAlert::new(mtm);
    alert.setMessageText(&NSString::from_str(t("Token di Home Assistant", "Home Assistant token")));
    alert.setInformativeText(&NSString::from_str(t(
        "Un token di accesso a lungo termine, dal tuo profilo di Home Assistant → Sicurezza. Si salva nel Portachiavi.",
        "A long-lived access token, from your Home Assistant profile → Security. It's saved in the keychain.",
    )));
    alert.addButtonWithTitle(&NSString::from_str(t("Salva", "Save")));
    alert.addButtonWithTitle(&NSString::from_str(t("Annulla", "Cancel")));
    let field = NSSecureTextField::initWithFrame(<NSSecureTextField as objc2::MainThreadOnly>::alloc(mtm), NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(320.0, 24.0)));
    alert.setAccessoryView(Some(&field));
    alert.window().setInitialFirstResponder(Some(&field));
    if alert.runModal() != NSAlertFirstButtonReturn {
        return;
    }
    let token = field.stringValue().to_string().trim().to_string();
    if token.is_empty() || store::mock_dir().is_some() {
        return;
    }
    crate::runtime::spawn("settings-token", move || {
        let user = std::env::var("USER").unwrap_or_else(|_| "rustybar".into());
        let ok = crate::secret::set("rustybar-home-assistant", &user, &token);
        if ok {
            // The bar's widget connects again with it
            let _ = crate::ipc::send(&["trigger".into(), "home_assistant_token".into()]);
        }
        crate::runtime::on_main(move || {
            if ok {
                super::status(t("Token salvato nel Portachiavi", "Token saved in the keychain"), false);
            } else {
                super::status(t("Il Portachiavi non ha salvato il token", "The keychain didn't save the token"), true);
            }
        });
    });
}

fn claude(f: &mut Form, spot: &Spot) {
    let theme = current_theme();
    f.group(Some(t("Opzioni", "Options")));
    let color = store::get_str(&spot.k("color")).unwrap_or_else(|| "#d97757".into());
    let s = spot.k("color");
    let well = f.color_well(theme.color(&color), move |c| store::put(&s, Value::from(hex(c)), Some(&toml::Value::String("#d97757".into()))));
    f.row(t("Colore di ~/.claude", "Color of ~/.claude"), Some(t("L'account di Claude Code predefinito", "The default Claude Code account")), &well);
    f.toggle_at(
        t("Account di ~/.claude", "Account of ~/.claude"),
        Some(t("Spento, restano solo gli altri account (se ce n'è almeno uno)", "Off, only the other accounts stay (when there's at least one)")),
        &spot.k("default_account"),
        true,
    );
    f.number_at(t("Gialla da", "Yellow from"), Some(t("In percentuale del limite", "In percent of the limit")), &spot.k("warning"), 75.0, Num::new(0.0, 100.0, 1.0, 0));
    f.number_at(t("Rossa da", "Red from"), None, &spot.k("critical"), 90.0, Num::new(0.0, 100.0, 1.0, 0));
    let looks = opts(&[
        ("line", t("Linee sui bordi", "Lines along the edges")),
        ("veil", t("Velo sulla pillola", "Veil over the pill")),
        ("solid", t("Pillola piena", "Filled pill")),
        ("mark", t("Velo con tacca", "Veil with a mark")),
        ("none", t("Solo i numeri", "The numbers alone")),
    ]);
    f.choice_at(t("Uso sulla pillola", "Usage on the pill"), Some(t("Quanto è usato, disegnato sulla pillola nel colore dell'account", "How much is used, drawn on the pill in the account's color")), &spot.k("usage"), looks, "line");
    let bars = opts(&[("both", t("Sessione in basso, settimana in alto", "Session at the bottom, week at the top")), ("session", t("Solo la sessione", "The session alone"))]);
    f.choice_at(t("Cosa disegna", "What it draws"), None, &spot.k("bars"), bars, "both");
    f.toggle_at(t("Numeri nella pillola", "Numbers in the pill"), Some(t("Senza, restano la scintilla e l'ora del reset; i numeri sono nel popup", "Without them the spark and the reset time stay; the numbers are in the popup")), &spot.k("numbers"), true);

    f.toggle_at(
        t("Sessioni sulla pillola", "Sessions on the pill"),
        Some(t("Un anello che gira con quante sessioni di Claude Code lavorano, una mano gialla con quante aspettano te, un pallino blu con quante hanno finito e sono da vedere", "A turning ring with how many Claude Code sessions are working, a yellow hand with how many wait for you, a blue dot with how many have finished and are still to be seen")),
        &spot.k("sessions"),
        true,
    );
    f.toggle_at(t("Avvisa quando una aspetta", "Tell when one waits"), Some(t("La pillola cresce per un momento col nome della sessione che aspetta una risposta", "The pill grows for a moment with the name of the session that waits for an answer")), &spot.k("session_notice"), true);

    f.group(Some(t("Altri account", "More accounts")));
    let accounts = spot.k("accounts");
    let list = store::get(&accounts).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    for (i, a) in list.iter().enumerate() {
        let dir = a.get("dir").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let color = a.get("color").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let s = accounts.i(i).k("dir");
        let field = f.field(&dir, "~/.claude-work", 280.0, move |v| {
            if !v.trim().is_empty() {
                store::set(&s, Value::from(v.trim()));
            }
        });
        let s = accounts.i(i).k("color");
        let well = f.color_well(theme.color(&color), move |c| store::set(&s, Value::from(hex(c))));
        let menu = f.menu_button(list_menu(&accounts, i, list.len()));
        f.line(&[&field, &well], Some(&menu));
    }
    if list.is_empty() {
        f.note(t("Solo l'account di ~/.claude.", "Only the account of ~/.claude."));
    }
    let s = accounts.clone();
    let add = f.button(t("Aggiungi un account", "Add an account"), move || {
        // A folder no account uses yet, to be renamed
        let used: Vec<String> = (0..store::len(&s)).filter_map(|i| store::get_str(&s.i(i).k("dir"))).collect();
        let dir = (2..).map(|n| format!("~/.claude-{n}")).find(|d| !used.contains(d)).unwrap_or_default();
        let mut t = InlineTable::new();
        t.insert("dir", Value::from(dir));
        t.insert("color", Value::from("sky"));
        store::push(&s, Value::InlineTable(t));
        super::refresh_later();
    });
    f.buttons(&[&add]);
    f.footer(t(
        "La cartella di config di Claude Code di ogni account (quella di CLAUDE_CONFIG_DIR=<cartella> claude), e il suo colore.",
        "The Claude Code config folder of each account (the one of CLAUDE_CONFIG_DIR=<folder> claude), and its color.",
    ));
}

/// A control for each key of the widget that no page knows, by the kind of its value; for a Lua
/// widget, also a way to add one.
fn others(f: &mut Form, spot: &Spot, known: &[&str], can_add: bool) {
    let keys: Vec<String> = store::keys(spot).into_iter().filter(|k| k != "type" && !known.contains(&k.as_str())).collect();
    if keys.is_empty() && !can_add {
        return;
    }
    f.group(Some(if known.is_empty() { t("Opzioni", "Options") } else { t("Altre opzioni", "More options") }));
    for k in &keys {
        let s = spot.k(k);
        match store::get(&s) {
            Some(toml::Value::Boolean(b)) => f.toggle(k, None, b, move |v| store::set(&s, Value::from(v))),
            Some(toml::Value::Integer(i)) => f.number(k, None, i as f64, Num::new(-1e6, 1e6, 1.0, 0), move |v| store::set(&s, store::number(v, 0))),
            Some(toml::Value::Float(x)) => f.number(k, None, x, Num::new(-1e6, 1e6, 0.1, 3), move |v| store::set(&s, store::number(v, 3))),
            Some(toml::Value::String(v)) => match Rgba::parse(&v).filter(|_| v.starts_with('#')) {
                Some(c) => {
                    let well = f.color_well(Some(c), move |c| store::set(&s, Value::from(hex(c))));
                    f.row(k, Some(&v), &well);
                }
                None => f.text(k, None, &v, "", move |v| store::set(&s, Value::from(v))),
            },
            Some(toml::Value::Array(a)) if a.iter().all(|v| v.is_str()) => {
                let list: Vec<String> = a.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                f.tokens(k, None, &list, "", move |v| store::set(&s, store::strings(&v)));
            }
            Some(other) => {
                let mut text = other.to_string();
                if text.len() > 300 {
                    text.truncate(300);
                    text.push('…');
                }
                f.row(k, Some(&text), &form::label(f.mtm, t("dal file", "in the file"), 11.0, false, true));
            }
            None => {}
        }
    }
    if keys.is_empty() {
        f.note(t("Nessuna opzione nella config.", "No options in the config."));
    }
    if can_add {
        let name = f.field("", t("nome", "name"), 160.0, |_| {});
        let kind = Rc::new(RefCell::new("text".to_string()));
        let k = kind.clone();
        let popup = f.popup(opts(&[("text", t("Testo", "Text")), ("number", t("Numero", "Number")), ("bool", t("Sì o no", "Yes or no")), ("list", t("Lista", "List"))]), "text", move |v| *k.borrow_mut() = v);
        let (s, nf) = (spot.clone(), name.clone());
        let add = f.button(t("Aggiungi", "Add"), move || {
            let key = nf.stringValue().to_string().trim().to_string();
            if key.is_empty() {
                return;
            }
            let v = match kind.borrow().as_str() {
                "number" => Value::from(0),
                "bool" => Value::from(false),
                "list" => store::strings::<&str>(&[]),
                _ => Value::from(""),
            };
            store::set(&s.k(&key), v);
            super::refresh_later();
        });
        f.line(&[&name, &popup], Some(&add));
    }
}
