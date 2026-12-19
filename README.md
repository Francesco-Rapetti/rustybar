# RustyBar

A status bar for macOS, written in Rust: one process that reads everything in-process and is
driven by events, with Core Animation for the animations and popups that you can build out of
real components (grids, scrolling lists, sliders, toggles, progress bars) in Lua.

At rest, with every built-in widget in the bar, it uses about **18 MB** of memory and **~0.1%
CPU** in a single process, and draws its first frame in **about 50 ms**. For comparison, the
SketchyBar setup it replaces took about 176 MB in 15 processes and ~1.3% CPU, and started some 150
processes a minute.

![The right end of the bar: sound, network, the next event, CPU, GPU and memory, battery, clock and notifications](docs/screenshots/bar.png)

## Widgets

| Widget | What it shows | Popup |
| --- | --- | --- |
| `apple` | The Apple logo | The Apple menu: About This Mac, Force Quit, Sleep, Restart, Shut Down, Lock Screen, Log Out, the switch of the function keys with a `fn_keys` in the bar (see [Function keys](#function-keys)), and last Dotfiles Settings (see [Settings window](#settings-window)) |
| `aerospace` | [AeroSpace](https://github.com/nikitabobko/AeroSpace) workspaces with the icons of their windows in on-screen order, the focused one under a sliding highlight, the binding mode | — (clicks switch workspace, focus a window, leave the mode) |
| `front_app` | The app in front | — |
| `now_playing` | What Music or Spotify is playing, or any app with `other_apps`: the cover, the title and the artist, dimmed while paused (`paused = false` hides it then), with a line along the bottom for where the track is; hidden when nothing plays. A long title takes the room left beside it, and scrolls while it plays if it still doesn't fit. Under the mouse it grows down with the progress, ⏮ ⏯ ⏭, shuffle and repeat. In the center by default; on a screen with a notch, black around the notch as an extension of it, with bars that move to the music in a ring of where the track is, and on the others the same in [an island](#the-island) that hangs in the middle of the bar. During a Google Meet, Slack, Teams or WhatsApp call, the call instead: the meeting, the camera and the mic | A player in the colors of the cover: the cover, title, artist and album, a bar to seek with the time gone and left, shuffle, previous, play/pause, next, repeat, the app's own volume, favorite (Music) and the app; a switch between the apps when more than one has a track. During a call: the mic, the camera, the raised hand, the call brought to the front and Leave |
| `system` | CPU, GPU and memory, colored by load and memory pressure | A dashboard: CPU and GPU with the last minute as a graph; memory split into app, wired and compressed; each disk with its used, available and purgeable space (a click opens it in the Finder); the apps that use the most CPU, GPU or memory; Activity Monitor and Storage settings |
| `battery` | The charge, written in the battery icon as in the menu bar of macOS, with a bolt after the number while it charges and a plug while it's plugged in but doesn't; while it charges and the bar has room, how long it takes and at what time it's full or at its limit (`25 min · 18:45`) | A dashboard: the state, with how long the charge takes and when it ends, and a bar of the charge that marks the limit, the Charge Limit (macOS 26.4+) as a slider with its steps and Charge to Full Now; tiles for the maximum capacity and the condition, the cycles against the ones the battery is made for, the temperature and the power the Mac draws; the adapter while one is plugged in; Battery settings |
| `devices` | The batteries of the mice, trackpads, keyboards, controllers and headphones that run low, or of the kinds you pin, side by side: the kind, a short name, a small bar and the level, colored by how full it is, and a bolt while it charges, with how long until it's full and at what time where the bar has room (`47 min · 15:52`, from how fast its level goes up); one asleep behind its receiver stays dimmed. Not in the default layout | A tile for each connected device: its kind, name, maker, how it's connected, whether it charges and when it will be full, the level big and as a bar (one for each half of a split keyboard, each earbud and the case), tinted when it runs low; then the others, and Bluetooth settings |
| `fn_keys` | A mark while F1, F2… are standard function keys (so that play/pause, volume and brightness want fn), where you choose: a pill like the fn key, a dot, fn beside the Apple logo or in the island, an F after AeroSpace's workspaces, a tab at the edge of the screen. Hidden the rest of the time; a click switches back. Not in the default layout | — (under the mouse, the key or the dot grows with a switch) |
| `deck` | While VS Code or Guitar Pro is in front and no Stream Deck is plugged in, that app's Stream Deck profile in [the island](#the-island): the app's state (VS Code: the branch with how far ahead and behind, problems, unsaved files, a bug while it debugs; Guitar Pro: the score and the track, loop, metronome and count-in, and whether it plays), and the music's sign if something plays; with the app behind, what goes on in it (a task or a script that runs, a score that plays). Under the mouse it grows with five commands and a dial; a compose sequence opens it from the keyboard, whichever app is in front (see [Deck](#deck)). Not in the default layout: after `now_playing` in `center` | The whole deck: the profile's pages as tabs, ten keys on each, and the dials (‹ › turn one, its middle pushes it); opened from the keyboard, every key and dial has a key of its own |
| `halo` | What [Halo](#halo), an app of the house, has going on live (a print, the robot, a timer, payslips that load, the intercom ringing): in the island, around the notch or in the middle of the bar, the most urgent thing with its time, `+1` for the others and a line as long as how far it has got; a mark in the music's island while something plays, but the intercom takes the notch. Under the mouse a row for each thing, with its line and its first button. Not in the default layout: after `now_playing` and `deck` in `center` | The card of a thing: its picture, its text, its line and its buttons, the others in rows under it, and Open Halo; the intercom opens it by itself |
| `clock` | Date and time in the language and format of your Mac | A calendar that scrolls through the months without end; a click on a day opens it in Calendar |
| `audio` | The output and the input in use, with the battery of Bluetooth devices and the volume of each: the pill has a part for the output and one for the input, with a line along its bottom as long as the volume, and a drag across a part changes it (`volume` picks another look: `veil` fills the part that far under the text, `solid` fills it with the accent, `mark` is a lighter veil that ends with a line, `slider` puts a slider after each device, `none` shows no volume); the sliders are the first thing to go when the bar has no room; the Mac's own speakers and microphone, or both halves of a headset, show as one pill, whole, with the output's volume along its bottom half and the microphone's, in another color, along its top one (a drag across a half changes that one) | A dashboard: the output and input volume, each with its level and a slider; tiles for the devices to switch to and for the paired Bluetooth headphones and speakers to connect or disconnect |
| `network` | The VPN, then the Wi-Fi network (a long name is cut short) and its band, or Ethernet; the icon turns yellow or red when there's no connection | A dashboard: on top Wi-Fi on and off with the nearby networks to join as tiles (the password is asked once and kept in the keychain) and the wired services with a switch; under them the connection with its signal (or Ethernet's link speed), download and upload with the last 30 seconds as a graph and the VPN; then Details, closed until clicked: on Wi-Fi the link rate and generation, channel, band and width, signal-to-noise and security, then local and public IP, router with its ping, provider, DNS, MAC address and IPv6, each copied with a click |
| `whatsapp` | WhatsApp's unread messages: its icon and how many wait. In the center group they're in [the island](#the-island): with the picture and the name of who wrote last, or a sign in the music's island while something plays; a new message grows the island for a moment with who wrote and how it starts. Hidden with nothing unread. Not in the default layout | The chats that wait, then the latest of the others; a click shows the chat: texts, pictures, videos and documents (a click opens them), voice notes played there, links, and a field to answer, sent through WhatsApp's app |
| `telegram` | Telegram's unread messages, as `whatsapp` shows WhatsApp's: the count, the island, the notice of a new message. Not in the default layout; first `rustybar telegram login` | The same popup: the chats that wait, then the latest; a chat with its texts, pictures, voice notes, videos and documents (downloaded when asked), and a field to answer, sent straight to Telegram |
| `slack`, `teams` | What Slack and Teams notify on this Mac (direct messages, mentions), as `whatsapp` shows its chats: the count, the island, the notice of a new message. Not in the default layout; needs Full Disk Access | The same popup: the conversations that wait, then the latest; each with the messages notified while the bar ran, and a button to answer in the app |
| `events` | Today's next event from the Mac's calendars: its time, colored as it gets close, the title and a countdown | A dashboard: the next event (or the one going on, with how much of it is gone) with its calendar, place, guests who accepted and Join for its Google Meet call; the all-day events; then the whole day in the colors of its calendars, with a line at the time it is now. A click joins the call or shows the event in Calendar |
| `notifications` | Two counts: new RustyBar crash reports (green) and Homebrew updates (red). Each app of its `apps` is a widget of its own before it, with what the app notifies, as `slack` (see [Slack and Teams](#slack-and-teams)); an entry that is no app's name stays here as a Dock badge | The crash reports and badged apps to open, or to dismiss with their ✕ or all at once (a badge comes back when it goes up), the packages to update one by one or all at once |
| `home` | [Home Assistant](https://www.home-assistant.io): its logo with how many devices are on, and the 3D printer's progress and time left while it prints, in a pill that opens all about the printer | A dashboard of tiles: lights and plugs (with brightness), blinds, climate (modes and − target +), vacuum, the 3D printer, scripts and scenes as chips |
| `claude` | How much of the Claude plan each account has used: the 5-hour session and the week, as numbers and drawn on the pill in the account's color, the session along its bottom and the week, fainter, along its top (`usage` picks `veil`, `solid` or `mark` as for `audio`, or `none`; `bars = "session"` draws the session alone, over all of the pill; `numbers = false` leaves the spark and the reset time). After the numbers, what Claude Code is doing: a ring that turns with how many sessions are working and a yellow hand with how many wait for you (a question, a permission, or a turn of the Claude app that ended asking you to choose, until you see it), while the pill's edge pulses yellow, and a blue dot with how many finished a turn you haven't seen yet, those with the blue dot in the Claude app; when one starts to wait the pill grows for a moment with its name (`sessions = false` and `session_notice = false` turn them off) | For each account its plan and two tiles, the session and the week, with a bar, when they reset and how long until then; how old the numbers are, ↻ to read them again, its sessions, each working, waiting for you or still to be seen, a click opening it in its app; log in and log out; the usage page on claude.ai |
| `docker` | How many containers run, red when one is unhealthy; hidden while Docker is off | A dashboard: the engine and what the containers use; every container, by Compose project, with its state, CPU, memory, image, ports (links to localhost) and uptime, and buttons to start, stop, restart and remove it (a project's at once too); disk usage of images, containers, volumes and build cache, unused networks and a system prune, each cleaned up only after saying what it would remove; Docker Desktop |

Each widget with its popup, on made-up data (see below):

<table>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/home.png" width="372" alt="A dashboard of Home Assistant tiles: lights, a blind, the air conditioner, a 3D printer, a vacuum and scenes"><br><code>home</code></td>
<td align="center" valign="top"><img src="docs/screenshots/printer.png" width="372" alt="The 3D printer's popup, opened from its pill: the model's picture and name, printing at 45% with the time left, when it ends, the layer and when it started; a frame of the camera; nozzle and bed with their temperature, target and the last minutes as bars; the fans; the filament with its color and how much the print takes; speed, nozzle, plate, Wi-Fi and hours printed"><br><code>home</code>, the 3D printer</td>
</tr>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/system.png" width="376" alt="CPU and GPU with a graph of the last minute, memory, the disks and the apps that use the most CPU"><br><code>system</code></td>
<td align="center" valign="top"><img src="docs/screenshots/claude.png" width="440" alt="Three Claude accounts, each with its sessions, its session and weekly usage and when they reset"><br><code>claude</code></td>
</tr>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/network.png" width="392" alt="The Wi-Fi networks to join and Ethernet, then the connection with its signal, download and upload graphs and the VPN, and the details open: the link and the addresses"><br><code>network</code></td>
<td align="center" valign="top"><img src="docs/screenshots/docker.png" width="392" alt="A dashboard of Docker containers by Compose project, with start, stop, restart and remove buttons, and the disk usage to clean up"><br><code>docker</code></td>
</tr>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/audio.png" width="429" alt="Output and input volume with sliders, tiles for the devices and for Bluetooth headphones and speakers"><br><code>audio</code></td>
<td align="center" valign="top"><img src="docs/screenshots/battery.png" width="392" alt="The battery charging up to its limit, with how long it takes and at what time it gets there in the bar and in the popup, the Charge Limit as a slider, tiles for capacity, cycles, temperature and power, and the adapter"><br><code>battery</code></td>
</tr>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/notifications.png" width="370" alt="A crash report, the Dock badge of an app and Homebrew updates"><br><code>notifications</code><br><br><img src="docs/screenshots/whatsapp.png" width="404" alt="WhatsApp's icon with five unread messages in the bar; in the popup a group chat: a link with its preview, a video with its length, a document, a voice note with a play button and a bar, each under the name of who sent it, and a field to write a reply with a send button"><br><code>whatsapp</code><br><br><img src="docs/screenshots/telegram.png" width="404" alt="Telegram's icon with six unread messages in the bar, in Telegram's blue; in the popup a chat: a document, a voice note with a play button and a bar, a picture with its caption, a text, and a field to write a reply with a send button"><br><code>telegram</code><br><br><img src="docs/screenshots/slack.png" width="404" alt="Slack's icon with five waiting messages in the bar, in the red of Slack's mark; in the popup a channel: the messages Slack notified, each under the name of who wrote it, one with the site of its link, and a button to answer in Slack"><br><code>slack</code><br><br><img src="docs/screenshots/teams.png" width="404" alt="Teams' icon with three waiting messages in the bar, in Teams' violet; in the popup a group chat: the messages Teams notified, each under the name of who wrote it, and a button to answer in Teams"><br><code>teams</code></td>
<td align="center" valign="top"><img src="docs/screenshots/apple.png" width="244" alt="The Apple menu"><br><code>apple</code><br><br><img src="docs/screenshots/clock.png" width="290" alt="A calendar that scrolls through the months"><br><code>clock</code></td>
</tr>
<tr>
<td align="center" valign="top"><img src="docs/screenshots/events.png" width="392" alt="The next event in a tile, with its calendar, room, guests and Join Google Meet, an all-day event as a chip, then the day: a past standup, a red line at the time it is now, the design review and lunch, each with the color of its calendar"><br><code>events</code><br><br><img src="docs/screenshots/aerospace.png" width="348" alt="AeroSpace workspaces with the icons of their windows"><br><code>aerospace</code><br><br><img src="docs/screenshots/front_app.png" width="121" alt="The app in front"><br><code>front_app</code></td>
<td align="center" valign="top"><img src="docs/screenshots/now_playing.png" width="343" alt="A player for Music in the colors of its cover, navy with golden controls: the cover, title, artist and album, a bar to seek, shuffle, previous, pause, next and repeat, the volume, and a switch to Spotify"><br><code>now_playing</code><br><br><img src="docs/screenshots/devices.png" width="392" alt="Earbuds at 15% and a keyboard at 8% in the bar; in the popup a tile for each device, with its kind in a round badge, name and link, the level big and as a bar: a controller, earbuds on an orange tile with each earbud and the case, a mouse charging on its cable with how long until it's full and at what time, a split keyboard with a bar for each half, a trackpad, a keyboard at 8% on a red tile, a mouse asleep behind its receiver, dimmed; then a controller not connected, and Bluetooth Settings"><br><code>devices</code></td>
</tr>
</table>

Widgets don't poll what macOS can tell them: AeroSpace events come from its socket, the battery
from IOKit and PowerUIAgent notifications, the front app from NSWorkspace, the mode of the
function keys from Keyboard Settings' notification, what plays from the
notifications of Music and Spotify, the sound from CoreAudio
listeners, the batteries of the devices from powerd's notifications and IOKit's (a receiver
plugged in or out), the network from the System Configuration store, the calendars from EventKit,
WhatsApp's chats from the file its app writes them to, VS Code's state for `deck` from the file its Galleon Dev Deck extension writes, Halo's state from the distributed notifications it posts, a Stream Deck plugged in or out from IOKit, Home Assistant from its WebSocket API, Docker from the `/events` stream of its Engine API, the clock
from a timer aligned to the minute. What has no event is read in-process on a timer: CPU, GPU and
memory every 2 seconds, the Dock badges every 2 seconds (through Accessibility), the batteries
behind a receiver or a cable every 5 minutes while one is plugged in, Guitar Pro's menus every 1.5
seconds while it's in front with `deck` (only what the notch shows) or plays behind, and only while
their popups are open Guitar Pro's every half second, the network's traffic and Wi-Fi link every second and, with its details
open, a ping to the router every 5, the battery's temperature and power every 2 seconds, and the
disks every 10. The bar is redrawn only when a value changes.

A few things still run a process: `brew outdated` every hour and on wake (only with `brewfile` or
`brew = true`), `system_profiler` for AirPods batteries and paired devices when the audio popup
opens and every 2 minutes while a Bluetooth device is in use, `system_profiler` for the battery
health at most once a day, when the battery popup opens, `curl` for the public IP and its provider
(from ipinfo.io) when the network popup's details open, and Claude Code (`claude auth status` and
`claude -p`, for each account) every 5 minutes, on wake, when the Claude popup opens and with ↻: it's the
only way to the plan's numbers. It asks for them without sending a message, so it doesn't use the
plan. The keychain is read and written through `security`, once for each secret. While the
settings window is open it runs as a second RustyBar process, which ends when it closes, and a
change to the borders starts `borders` with its new options if it's running. With `other_apps` of
`now_playing`, off by default, a `perl` process runs as long as the bar (see
[Now Playing](#now-playing)).

Until a widget has its first data, the bar shows its last known state, dimmed, or a shimmering
placeholder the very first time. A widget that fails shows an error pill; the rest of the bar
keeps working.

## Install

Requires macOS 13 or later and Rust (`brew install rustup && rustup-init`).

```bash
git clone https://github.com/Francesco-Rapetti/rustybar && cd rustybar
scripts/bundle.sh
cp -R target/RustyBar.app /Applications/
/Applications/RustyBar.app/Contents/MacOS/rustybar service install
```

`service install` adds a LaunchAgent that starts RustyBar at login and again if it ever crashes;
its log is `~/Library/Logs/rustybar.log`. `service uninstall` removes it.

macOS remembers permissions by code signature. With the default ad hoc signature it asks again
after every build; `scripts/signing-cert.sh` creates a local signing certificate once, and
`scripts/bundle.sh` uses it from then on (or set `RUSTYBAR_SIGN_IDENTITY` to a Developer ID).

RustyBar asks for each permission the first time a widget needs it:

| Permission | Widget | For |
| --- | --- | --- |
| Calendars | `events` | Today's events (at start) |
| Location | `network` | The nearby Wi-Fi networks and joining them, and on macOS 27 the name of the current network (when its popup opens); without it the bar says just `Wi-Fi` there |
| Bluetooth | `audio` | Connecting and disconnecting headphones and speakers (on the first click) |
| System & App Protection Override (Accessibility before macOS 27.3) | `notifications`, `now_playing`, `whatsapp`, `deck`, the compose key | The Dock badges (at start, only with `apps`); without it a yellow `!` shows, whose popup opens the list, and the rest of the widget works. Reading and controlling Slack, Teams and WhatsApp calls (asked from the call's controls). Sending a reply and marking a chat read through WhatsApp's window. Guitar Pro's commands. Reading the keyboard for the [compose key](#compose-key), only when it's turned on. See [below](#system--app-protection-override) |
| Data of other apps | `whatsapp` | Reading WhatsApp's chats from its app's folder: macOS asks each time the bar starts, unless RustyBar has Full Disk Access; without it a yellow `!` shows, whose popup says how to be asked again (`tccutil reset SystemPolicyAppData io.github.francesco-rapetti.rustybar`, or Full Disk Access) |
| Full Disk Access | `slack`, `teams`, the apps of `notifications` | Reading what the apps notify from Notification Center's database, which macOS keeps from every app without it; without it only the Dock's number shows, and the popup opens the list |
| Automation | `apple`, `claude`, `clock`, `now_playing` | Restart, Shut Down and Log Out; opening a session of the Claude app on it (on the first click of one in the popup; without it the app comes to the front all the same); showing a day in Calendar; for Music and Spotify, the position, the cover and the controls (when the popup opens or on a click); without it the bar still shows what plays |
| Local Network | `home`, `network` | Reaching a Home Assistant server on your network (at start); the ping to the router (when the network popup's details open), without which the rest works |

### System & App Protection Override

macOS 27.3 split the old Accessibility permission in two: the Accessibility list is now only for
assistive apps, such as screen readers, and an app that reads or controls others, as RustyBar does,
goes in **System & App Protection Override** (System Settings → Privacy & Security). If you allowed
RustyBar before, it stays allowed.

macOS doesn't ask for it with a dialog any more, so RustyBar shows one when it starts and something
needs it. *Open Settings* there, the `!` of `notifications`, a call's controls and the compose key's
page in the settings window all open the list, where RustyBar is added with `+`. macOS warns that
it's a very broad permission. It can be given for some apps only, and then works for what needs
those: the Dock for the badges, Slack, Teams or WhatsApp for their calls and replies, Guitar Pro
for its commands. The compose key types in any app, so it needs all of them.

To keep the macOS menu bar out of the way, turn on *Automatically hide and show the menu bar* in
System Settings → Control Center.

## Configure

The config is `~/.config/rustybar/rustybar.toml`, written with every default and a comment for
each key on the first start (see [config/rustybar.toml](config/rustybar.toml)). Saving it, or any
widget in `~/.config/rustybar/widgets/`, reloads the bar, with the changes animated.

```toml
[theme]
preset = "catppuccin-mocha"
primary = "mauve"

[layout]
left = ["apple", "aerospace", "front_app"]
right = ["system", "battery", "clock"]

[widgets.clock_utc]   # a second clock, by name
type = "clock"
timezone = "UTC"
```

The default preset, `macos`, takes the system's colors: light or dark as the Mac is, with the accent
color of System Settings as `accent` (the default `primary`), and it follows them when they change.
Its pills are on Liquid Glass (macOS 26; a blur before): `pill_glass = "clear"` is the clear glass
of the Dock, which bends the light at its edges, with a veil of the background color under the
text so it stays legible on any wallpaper; `"regular"` is the frosted glass of the menus. Its popups
are frosted glass. The font is the system's (SF Pro) and the pills are capsules.

The other palettes of `preset`, each from the theme's own repository, have the pills on the
palette's `base`, with a border. With `glass = true` they're on Liquid Glass too, as `macos` is,
with a veil of the palette's `base` over the glass of the pills and the popups; the glass is dark
or light as the palette is, whatever the Mac is (`glass = false` takes it away from `macos`):

| Theme | Presets |
| --- | --- |
| [Catppuccin](https://catppuccin.com) | `catppuccin-mocha`, `catppuccin-macchiato`, `catppuccin-frappe`, `catppuccin-latte` |
| [Dracula](https://draculatheme.com) | `dracula` |
| [Everforest](https://github.com/sainnhe/everforest) | `everforest-dark`, `everforest-light` |
| [Gruvbox](https://github.com/morhetz/gruvbox) | `gruvbox-dark`, `gruvbox-light` |
| [Kanagawa](https://github.com/rebelot/kanagawa.nvim) | `kanagawa-wave`, `kanagawa-dragon`, `kanagawa-lotus` |
| [Nord](https://www.nordtheme.com) | `nord` |
| [One](https://github.com/atom/atom/tree/master/packages/one-dark-syntax) | `one-dark`, `one-light` |
| [Rosé Pine](https://rosepinetheme.com) | `rose-pine`, `rose-pine-moon`, `rose-pine-dawn` |
| [Solarized](https://ethanschoonover.com/solarized/) | `solarized-dark`, `solarized-light` |
| [Tokyo Night](https://github.com/folke/tokyonight.nvim) | `tokyo-night`, `tokyo-night-storm`, `tokyo-night-moon`, `tokyo-night-day` |

Every preset has Catppuccin's color names (`rosewater`, `flamingo`, `pink`, `mauve`, `red`,
`maroon`, `peach`, `yellow`, `green`, `teal`, `sky`, `sapphire`, `blue`, `lavender`, then `text`,
`subtext1`, `subtext0`, `overlay2`…`overlay0`, `surface2`…`surface0`, `base`, `mantle`, `crust`),
so a color picked by name follows the preset. A theme with fewer colors repeats its nearest one
(Dracula's `blue` is its purple, as in its terminal colors), and the grays it lacks between the
text and the background are blends of the two around them. In `macos` they are the system colors
(`mauve` is purple, `teal` mint, `sky` cyan, `sapphire` teal, `lavender` indigo; the grays are the
label and fill colors, translucent as macOS has them). `[theme.colors]` overrides any of them, or
adds new names.

The left and right sides never overlap, nor go under the notch. When they don't fit on a screen,
first what's between them turns compact, if that keeps a widget of the sides in a bigger form:
the center group in the middle (`now_playing` without the artist, and a shorter title), or the
island of `now_playing` around the notch (the cover alone on the left of it). Then it takes no
more room than that. When the sides give way all the same, it keeps its own form and takes the
room they leave. Next the widgets of
`slim_first` (in `[displays]`) leave out what the bar can do without, in that order: by default
the time a print has left goes from `home`, the time until a charge is full from `devices` and `battery`, then the volume sliders of
`audio`, then `system` shows the memory alone, then `claude` shows one
pill for all its accounts. Then the widgets farthest from their edge give way, one at a time:
first they switch to their compact form (icons, short times; AeroSpace keeps the icons of the
focused workspace only), then they move to the popup of a `⋯` pill at the inner end of their
side, where a click opens each one's popup as in the bar. The widgets of `keep` (`claude` by
default) are the last, wherever they are: compact after all the others, and in the `⋯` popup only
when they don't fit even by themselves. That order says what matters less, so
nothing gives way that needn't: when a widget has to give way all the same, those that went
before it take their bigger form back if the room it leaves is enough (when `claude` goes to one
pill anyway, `system` shows CPU and GPU again if they fit). They take their place back when
there's room again. In `[displays]`,
`compact_on_notch = true` makes every widget compact on screens with a notch, `always_compact` lists
widgets compact on every screen, `keep` those that stay in the bar when the others leave it, and
`hide_on_notch` widgets that go in the `⋯` popup there.

#### The island

Some widgets of the `center` group (`now_playing`, `deck`, `halo`, `whatsapp`, `telegram`, `slack`,
`teams`, the apps of `notifications`) are one thing in the bar, not a pill each. On a screen with a
notch it's around the notch, black as the notch is. On the others it's an island that hangs in the
middle of the bar: a black capsule 4 points taller than the pills, the same with any theme. One of
them has it, the first with something to show in the order of the group, and what the others have is
a sign at its right end. Under the mouse, on a click and with a notice it grows, on a spring, into
its controls, its popup or the notice, in the same place. With nothing to show there's no island.

On a screen without a notch it's part of the center group: it goes where the group goes (see below),
it's as wide as the room there is, and the widgets of the group that aren't islands (a Lua one, or
one with `notch = false`) are pills beside it. `island = false` in `[displays]` gives each of them
its own pill there, as the others.

The `center` group is in the middle of the bar, between the two sides. They share the room it
leaves them: when one needs more than its half and the other leaves some of its own, the group
moves aside, no further than it must, and back to the middle once it can. On a screen with a notch
the middle is the notch's, so the group goes beside it: at the inner end of the left side if that
has room for it, else of the right one, else the same in its compact form; with no room on either
side it doesn't show there. It only takes the room the sides leave, and moves back to a better
place only with some to spare.
`rustybar msg query` says which widgets gave way on each screen.

What you'd rather keep out of a shared dotfiles repo, such as a server or your accounts, can go in
`rustybar.local.toml` next to `rustybar.toml`: its tables are merged over those of `rustybar.toml`,
key by key, and any other value replaces the one there.

### Home Assistant

The widget shows the entities you list, in groups, and needs a
[long-lived access token](https://www.home-assistant.io/docs/authentication/#your-account-profile)
(your profile → Security), saved in the login keychain:

```bash
pbpaste | rustybar secret set home-assistant
```

```toml
[widgets.home]
server = "https://home.example.com"   # or http://homeassistant.local:8123
dashboard = "/lovelace/0"             # what "Open Home Assistant" opens, a path or a URL

[[widgets.home.groups]]
title = "Lights"
entities = ["light.living_room", { id = "switch.desk_lamp", name = "Desk", icon = "lightbulb" }]

[[widgets.home.groups]]
title = "Climate"
entities = ["climate.living_room", "vacuum.robot", "scene.movie_night"]
```

Lights, switches, fans, `input_boolean`, covers, climates, vacuums, scripts and scenes each get a
tile of their kind (scripts and scenes are chips). A 3D printer, e.g. from the Bambu Lab
integration, gets a wide tile with its progress and, while it prints, a pill in the bar with the
progress and how long is left. The pill (or the chevron on the tile) opens a popup all about the
printer: the model's picture and name, what it's doing, when it ends, the layer, a frame of its
camera every 5 s, nozzle and bed with their targets and the last 5 minutes, the fans, the filament,
speed, nozzle, plate, Wi-Fi and hours printed, its errors, and the chamber light to toggle:

```toml
[widgets.home.printer]
plug = "switch.printer"               # its tile turns it on, and off at a second click
off = "script.printer_off"            # what turns it off: a script that waits for it to cool
status = "sensor.printer_status"
progress = "sensor.printer_progress"  # %
remaining = "sensor.printer_remaining" # hours
```

With the Bambu Lab integration that's all: the other entities are the ones of the same device,
found in Home Assistant's entity registry by their unique ids. For another printer, or one of
them by hand, `[widgets.home.printer.entities]` names them: `nozzle_temp`, `target_nozzle_temp`,
`bed_temp`, `target_bed_temp`, `chamber_temp`, `stage`, `subtask_name`, `start_time`, `end_time`,
`current_layer`, `total_layers`, `cooling_fan_speed`, `aux_fan_speed`, `chamber_fan_speed`,
`heatbreak_fan_speed`, `active_tray`, `print_weight`, `print_length`, `speed_profile`,
`nozzle_diameter`, `nozzle_type`, `print_bed_type`, `wifi_signal`, `total_usage_hours`, `hms`,
`print_error`, `camera`, `cover_image`, `chamber_light`. What isn't there isn't shown.

Lua widgets can read and drive Home Assistant too, with `rb.home` (see below); `watch` lists the
entities they need besides the tiles.

### Claude

The `claude` widget needs [Claude Code](https://claude.com/claude-code) logged in. The account of
`~/.claude` comes first; others, each with its own Claude Code config dir, follow:

```toml
[widgets.claude]
color = "#d97757"      # of the first account
warning = 75           # the numbers turn yellow from here
critical = 90          # and red from here
accounts = [{ dir = "~/.claude-work", color = "sky" }]
```

`default_account = false` leaves out the account of `~/.claude` (one you no longer have), when
`accounts` has others.

The pills also tell what Claude Code is doing, from the file each of its sessions keeps in its
config dir (`sessions/<pid>.json`), read when it changes: a ring that turns with how many sessions
are working, a yellow hand with how many wait for you (a question, a permission) while the edge of
the pill pulses, and the pill grows for a moment with the name of the one that just started to
wait.

A session of the Claude app that finishes a turn while it isn't on screen has a dot in the app's
sidebar until you open it, and the pill counts it too: a blue dot with how many have finished, and
the yellow hand for those whose turn ended asking you to choose, as their dot is yellow there. The
app keeps the list in its localStorage, and what each turn came to in its own record of the
session, both in its data folder: they're read when they change, as long as that copy of the app
is open. The app writes the list after a few seconds, or more when it's busy. A turn that failed
(a red dot there) isn't counted, nor is a session of the cloud or of a terminal.

In the popup a click on a session brings it to the front: the copy of the Claude app that runs it
(with one copy for each account, the one of its account), opened on it, or the terminal it runs
in. `sessions = false` leaves the usage alone, `session_notice = false` only the signs.

With more than one account, each has its own pill and popup; when the bar has no room for them
(after the volume sliders and the CPU and GPU of `system`, see `slim_first`) one pill shows the account whose usage went up last
(the one in use; the busiest until one does) and its popup has them all.

### Now Playing

The `now_playing` widget shows what Music or Spotify plays: macOS has no public way to know what
other apps play (MediaRemote, which Control Center uses, has answered only Apple's own apps since
macOS 15.4), and these two tell it with a notification at every change, which needs no permission.
The bar shows the one playing, or the one paused last; the popup has a switch when both have a
track.

It's [the island](#the-island), or a pill with `notch = false` (or with `island = false`, on a screen
without a notch).

A title too long for the pill takes the room the bar has left beside it: up to the notch, or, without
one, up to the sides (leaving the middle if only one of them has room); then the artist does. If it
still doesn't fit, it scrolls while the track plays, as in Spotify: all of it, a pause of 3
seconds, and again. Core Animation moves it in the window server, so RustyBar does nothing
meanwhile; with Reduce Motion (or `animations = false`) it's cut instead.

At rest the pill shows where the track is with a line along the straight part of its bottom edge,
in the theme's accent, gray while paused. Core Animation takes it on to the end of the track in the
window server, a few frames a second (half a pixel at a time), so RustyBar does nothing meanwhile:
it starts it again only on a pause, a seek or another track. A stream, which has no length, has no
line. When the pill grows under the mouse the line fades, as the card has its own bar.

With the mouse on the pill for a moment, the pill grows down into a card with quick controls: where
the track is, with the time gone and left (drag to seek), and previous, play/pause and next, as the
app takes them, with shuffle and repeat for Music and Spotify. Its top stays the pill as it was, and a click there opens the popup; when the mouse
leaves, it shrinks back. Next to the notch it grows away from the pills beside it. It's a window of
its own over the pill, which the bar hides meanwhile, so the bar doesn't change size; it ticks once
a second only while grown. `hover = false` turns it off.

As the island, on a screen with a notch it's an extension of the notch
(`notch = true`, the default): black as the notch and as tall, curving into the top of the screen
as the notch does. Left of the notch the cover, the title and the artist; right of it bars that
move to the music in the cover's liveliest color, or the pause sign, with the cover dimmed, in a
ring that fills as the track goes on (as the line under the pill does). The
cover and the bars always have their room; the title and the artist take what the sides leave, and
the title scrolls if it's cut. When that keeps a widget on the left of the notch in a bigger form,
the island is the first to give way: it keeps only the cover there, and the title and the artist
are in the quick controls. Under the mouse it grows down
with the quick controls, and a click grows it further into the player, black with the cover's
color, which stays open as a popup does: a click outside or on its top closes it. When the track
changes it grows by itself for 3 seconds with the cover bigger, the title, the artist and the
album: not for the first track after the bar starts, and not with the mouse on it. It moves on a
spring, a little past its size and back, as the Dynamic Island does; with Reduce Motion it doesn't
move. With nothing playing there's no island. At rest the bar draws it; grown, it's a window of its
own over the bar around the notch, as big as the player from the start (a window that resizes
shows its layers as they end up, without the spring). In that window the mouse outside the island
is on the bar under it, and a click below the bar only closes the player. `rustybar msg notice
now_playing` shows the notice. In the island of a screen without a notch it's all the same, with the
two parts side by side; as it grows they go to its ends.

The position in Music, the covers, shuffle, repeat, the volume and the controls go through Apple
events to the app, with the Automation permission: macOS asks for it the first time the popup
opens or a control is clicked, and RustyBar never asks at login. The events go only to an app that
runs, so they never launch it. Spotify's cover is downloaded from the address Spotify gives (its
image server); each cover is scaled down and kept in `~/Library/Caches/rustybar`, one per app.

The popup takes its colors from the cover, as Android's media player does: the background from the
color the cover has most of, the play button, the bars and what's on from its liveliest color with
a fair share of it. Both keep their hue at the lightness of the theme, dark or light, so the text
reads whatever the cover is; a black and white cover gives a gray popup. RustyBar works them out
once per cover, in the background, from a copy 64 pixels wide (a few milliseconds);
`cover_colors = false` keeps the theme's.

With `other_apps = true` it shows any other app too, a browser, Podcasts…, through MediaRemote
after all: Apple's processes can still ask it, and `/usr/bin/perl` is one of them. RustyBar starts
`perl` with a small helper it carries (`src/widgets/now_playing.m`, written to the cache folder):
one process of about 4 MB for as long as the bar runs, idle until MediaRemote says something
changed, which ends with the bar. It shows another app with a player, the one playing (or the one
it showed, paused), with its cover, play/pause and, if the app takes them, previous, next and seek;
it needs no permission. With Spotify playing over a video, the video stays in the popup; but macOS
sends the controls only to the app it calls playing, as Control Center has one, so while another
plays the video's player says to control it in its app. It's a trick, so it's off by default: a macOS update may end it, and then
the widget has Music and Spotify as before.

```toml
[widgets.now_playing]
paused = true          # a paused track stays in the bar, dimmed
notch = true           # the island: black around the notch, or in the middle of the bar
hover = true           # with the mouse on it, the pill grows down with quick controls
other_apps = false     # any app, through a perl process always running
cover_colors = true    # the popup in the colors of the cover
calls = true           # Google Meet, Slack, Teams and WhatsApp calls in place of the music
dictation_key = true   # during a call the dictation key 🎤 mutes and unmutes the mic
```

#### Calls

During a call of Google Meet (in the browser), a Slack huddle, a Teams meeting or a WhatsApp call
(the app for the Mac), `now_playing` shows the call: around the notch, or in the pill, the app's icon, the meeting's name, the camera
(dimmed when off) and the mic (red and crossed out when muted); compact, the icon and the mic. Under
the mouse and in the popup: the mic, the camera, the raised hand (Meet and Teams), the call brought
to the front (its tab or window) and a red Leave, each with a tip; for a Meet in Meet's own colors,
as in its control bar (muted in pink, the raised hand in blue, Leave a red pill). Around the notch it grows by
itself for a moment when a call starts, not for one already on when the bar starts. `calls = false`
turns it off. A Meet with no name of its own takes the title of today's event with its link, from
the calendars, or else shows its code. A Meet shows from its page before joining (*Ready to
join?*): the mic and the camera of the preview, the call brought to the front and a blue Join in
place of the hand and Leave, or *waiting to be let in* after *Ask to join*; its time counts from
joining.

With something to play too, the bar shows the latest of the two to change: the call as it starts,
the music when it starts playing, the call again at a pause or when the mic goes on. Tabs at the top
of the peek and of the popup switch between the call and each app with something to play, in the
bar too. With the mic on while something plays, the mic in the bar turns yellow, the peek and the
popup say that the others may hear it without headphones, and around the notch it grows to say so
for a moment.

During a call the dictation key (🎤, F5 on Apple's keyboards since 2021) mutes and unmutes the mic,
from any app, and the island or the pill grows for a moment to say which; dictation comes back when
the call ends. `dictation_key = false` leaves the key to dictation. While F1, F2… are standard keys,
it's fn-F5, as dictation would be. An app can catch a key without asking for Input Monitoring only
as a shortcut of the keyboard, and the dictation key isn't one: so for the length of the call every
keyboard maps it to F19 (or F18, F17, F16, the first no other app has as a shortcut), as
`hidutil property --set '{"UserKeyMapping": …}'` would, and RustyBar takes F19 as its shortcut. The
rest of each keyboard's mapping stays (Raycast's Hyper Key, say), a keyboard that maps the
dictation key already is left as it is, and a bar that crashes gives the key back at its next start.

No plugin or admin is needed:

- **Google Meet**, in a browser built on Chromium (Dia, Chrome, Arc, Brave, Edge, Vivaldi), through
  RustyBar's extension: the Meet page tells the bar when its call starts, changes and ends, and
  presses its own buttons when the bar asks, so nothing is read on a timer and macOS asks for no
  permission. The extension talks only to the bar, over a WebSocket on this Mac (`127.0.0.1:47823`,
  open only while a tab is on a meeting's page), and the bar takes only the extension. While the
  bar restarts, the extension's page in the browser lists the connections it refused: the
  extension tries again until the bar is back. It finds Meet's
  buttons by what doesn't change with Meet's language. To install it, in the browser's extensions
  page (`chrome://extensions`, or Dia's *Extensions*) turn on *Developer mode*, click *Load
  unpacked* and pick the `extension` folder of this repository, or the one in the app: ⌘⇧G and
  `/Applications/RustyBar.app/Contents/Resources/extension`. It's an unpacked extension, so the
  browser keeps it across restarts and updates of RustyBar, and when RustyBar brings a newer
  version of it the bar has the browser load it again from its folder, even during a call.
- **Slack** and **Teams**, through Accessibility: macOS tells RustyBar which apps capture audio
  (CoreAudio, from macOS 14.2, without any permission), so it asks Slack or Teams whether it's in a
  call only while it captures, and during a call reads its state every second, in-process, since
  neither says when it changes. The buttons of the call are found by their names and pressed
  without keystrokes, so the app stays where it is. Slack, built on Electron, shows the content of
  its window to Accessibility only when asked, which RustyBar does while Slack captures. Teams
  draws its pages in the web view of a child process (Edge's), which is asked as an assistive app
  would (`AXEnhancedUserInterface`), not Teams itself, whose windows a window manager would then
  move badly; its buttons are found by ids that don't change with the language, and the raised
  hand by the button's state. (Teams had a local API for this, which Microsoft retired in June
  2026.) CoreAudio doesn't always tell when an app starts to capture, so RustyBar also asks it
  again every 3 s: a few property reads in its own process.
- **WhatsApp** (the app for the Mac), the same way, with the name of who the call is with and
  its controls in WhatsApp's own colors (dark pills, white when off, a red pill to leave). A call
  has a window of its own, and only there its buttons are looked for. WhatsApp names them by
  their state, not by what a click does (`audio riattivato` while the mic is on), so its own
  words are matched whole, in Italian and English. The camera's button is named the other way
  round (`fotocamera disattivata` while the camera is on), so the picture of you in the call,
  which says when the camera is off, is believed first. A call that rings shows too, with
  *Answer* in place of Leave: WhatsApp is asked while it plays as well as while it captures,
  since a call that rings doesn't capture yet. Nothing is installed in WhatsApp.

The names of the buttons can change with an update of the app. `rustybar msg trigger call_dump`
writes what Accessibility sees of Slack and Teams, and the buttons the extension finds in each Meet
tab in a call, to `~/Library/Caches/rustybar/call-<app>.txt` (`call-meet-<tab>.txt`), to see what
changed (it has the names of people and channels: it stays on the Mac).

### WhatsApp

The `whatsapp` widget isn't in the default layout. It needs [WhatsApp for Mac](https://www.whatsapp.com/download)
installed and linked to your phone: the chats come from the database the app keeps on the Mac
(`ChatStorage.sqlite` in its group container), read in-process and read-only each time the app
writes it. Nothing is asked of WhatsApp's servers and no process runs; what the app hasn't
downloaded (an old picture) isn't there, and a click opens the chat in the app instead. macOS asks
whether RustyBar may read the data of other apps each time the bar starts, and the widget waits
for the answer; with Full Disk Access (Settings, Privacy & Security) it doesn't ask.

```toml
[layout]
center = ["now_playing", "whatsapp"]   # after now_playing, for the notch
```

In the bar it's WhatsApp's icon with how many messages wait, and nothing while none does (`always
= true` keeps it). Muted chats don't count (`muted = true` counts them), groups do (`groups =
false`). In the center group the unread messages are in [the island](#the-island), around the notch
or in the middle of the bar: the widget is the island while `now_playing` has nothing to show (the picture and the name of who
wrote last on the left, the count on the right), and a sign with the count in the music's island
while something plays. A new message grows the island for 3 seconds, with who wrote, the group and
the first two lines (`preview = false`: only who wrote); a click there opens the chat. Under the
mouse it grows with the chats that wait (`hover = false`: no). `notch = false` keeps it a pill.
The pill grows the same way. `notice = false` leaves only the count
to change, and `sound = "Tink"` plays one of macOS's sounds with the notice
(`/System/Library/Sounds`, by name).

The popup lists the chats with something unread, then the `recent` (5) latest of the others. A
click shows the chat, its last 40 messages:

- texts, with their links (a click opens the link), and the previews of links;
- pictures, GIFs and videos: the picture, or the first frame with the length; a click opens the
  file with its app;
- voice notes, played there (AVFoundation reads WhatsApp's Opus), with a bar to seek;
- documents, opened with a click; contacts, positions and polls, which open the chat in WhatsApp;
- a photo, a video or a voice note to view once: only that it's there, as WhatsApp keeps none of it
  on the Mac; a click opens the chat in the app.

Reading a chat in the bar doesn't tell WhatsApp: who wrote sees no blue ticks, a voice note isn't
marked as played, and the chat leaves the bar's green count until another message comes. While
WhatsApp still counts it, it stays in the bar dimmed: the sign and WhatsApp's number in gray, a
gray badge in the list, and no island growing for it; so the bar never says nothing while the app
says one. The ✓ at the top marks it read in WhatsApp, by opening the chat there: the app marks a
chat read only while it's in front, so it comes to the front for a moment, as for a reply.

The right side of the island shows all there is at once, whatever the left side shows: fn (see
`fn_keys`), WhatsApp's count with a wave while a voice note plays, the camera and the microphone of
a call, and the music's bars, or its pause sign, in the ring of where the track is.

With pills (`notch = false`, or `island = false`) it's the same: WhatsApp's pill beside the music's, with the
count, green or gray, and the wave; it grows down by itself for 3 seconds with a new message, as
under the mouse. The music's pill has the call's camera and microphone while a call goes on, and
the call's pill the music's bars or its pause sign. The music's pill grows by itself too, as
the island does: with the cover, the title, the artist and the album when the track changes, with
the call that starts, and when the microphone is on while something plays.

The field at the bottom writes a reply: Return, or the arrow, sends it. Nothing but the app can
write to a chat, so the reply goes through WhatsApp's own window, with Accessibility. WhatsApp
takes keys only while it's in front, so it comes to the front for a second or two: RustyBar opens
the chat there (by its row in the app's list; for a person who isn't in the list, by a link),
types the text with keys sent to WhatsApp's process alone, presses its send button, and brings
back the app that was in front. So the chat becomes read in WhatsApp, and its window shows that
chat afterwards; if the app isn't running or its window is closed, it's opened. Nothing is sent
unless the app shows the chat with that very name (or that number, for someone it shows by number)
and its field was empty; a text that didn't go is taken out of the field again, and the popup says
why. Two chats with the same name aren't told apart: the popup says to answer in the app. An
update of WhatsApp may move these controls: then nothing is sent, and the popup says so.

`rustybar msg trigger whatsapp_chat chat=<jid, or how the name starts>` opens the popup on a chat;
with the made-up data, `rustybar msg trigger whatsapp_message` brings the next made-up message.


### Telegram

The `telegram` widget is `whatsapp`'s with Telegram's chats: the same pill, island, notice, peek
and popup, in Telegram's blue, and the same options, plus `channels = true` to follow the
channels too (archived chats never are). Both can be in the bar, each with its sign in the island.

Telegram's Mac app keeps its messages in an encrypted database of its own, so here RustyBar is a
Telegram client itself, with Telegram's API (MTProto, through [grammers](https://codeberg.org/Lonami/grammers)):
it needs neither the app nor any permission of macOS. Sign in once, in a terminal:

```sh
rustybar telegram login     # api_id and api_hash (my.telegram.org → API development tools),
                            # your number, the code Telegram sends, the two-step password if any
rustybar telegram status    # who is signed in
rustybar telegram logout    # ends the session at Telegram and deletes it from the Mac
```

RustyBar then shows among your devices in Telegram's settings. The session (the key Telegram gave
it) is in `~/Library/Application Support/rustybar/telegram.json`, readable by you alone: as with
any Telegram client's files, whoever has it reads the account. The password and the api_hash
aren't kept.

One connection stays open and Telegram tells what changes, so nothing is polled: a new message, an
edit, a chat read on the phone. The 40 chats written to last are followed. What differs from
`whatsapp`:

- a reply goes straight to Telegram, without its app coming to the front, and marks the chat
  read, as any Telegram does; the ✓ marks it read without a reply;
- reading a chat in the bar still tells Telegram nothing, and the chat stays dimmed until then;
- pictures, stickers and voice notes of a chat are downloaded when the chat opens, into
  `~/Library/Caches/rustybar/telegram`; a video or a document with a click, then it opens;
- a photo or a video sent to view once only says it's there, and opens in Telegram's app;
- the ↗ opens the chat in Telegram's app (`tg://openmessage`).

### Slack and Teams

The `slack` and `teams` widgets are `whatsapp`'s again, in each app's color, for the accounts
where nothing else can be had: a company's workspace or tenant gives no token and lets no app of
yours in, and neither Mac app keeps its messages in a file to read. But both tell macOS of every
message meant for you (a direct message, a mention, a reply in a thread you follow), with who
wrote it and its text. So the widgets read Notification Center's own database, in-process, each
time macOS writes it:

- the apps leave their notifications there after you read the messages, so what waits is told
  by the number on the app's Dock icon: with a 2 there, the last two notified messages wait, and
  the earlier ones are the conversation's history. The count, the notch, the notice of a new
  message, the peek and the popup are then the same as `whatsapp`'s. The Dock is read as
  `notifications` reads it, with its [permission](#system--app-protection-override); without it,
  what came since the bar started waits, until the bar restarts;
- what isn't notified isn't there: no pictures or files (a notification says only that one
  came), nothing that came while the app was closed or with its notifications turned off in
  System Settings, and nothing you cleared from Notification Center;
- Slack says who wrote and where in the notification's title (`New message from …`, `New message
  in …`, in English or Italian); Teams gives the conversation's id, so its ↗ opens that very
  chat, while Slack's opens the app on its workspace;
- nothing of it is written to disk by RustyBar.

Any other app is shown the same way: each entry of `notifications`' `apps` (a bundle id, or the
name of an app in the Applications folders: `apps = ["com.apple.mail", "Messages", "Discord"]`)
is a widget of its own just before `notifications`, called `app-<bundle id>`, with the app's
icon and macOS's blue. Slack and Teams in that list are the widgets above, and an app that
already has its widget in the layout isn't there twice. For those apps the notification's title
is the conversation, the line under it who wrote, and the ↗ opens the app; one that never has a
number on its Dock icon (Calendar) counts what it notified since the bar started, until it's
read here. A number on the Dock higher than the notifications there are is a row with the rest
and no text. They all take their options from `[widgets.apps]`, the same as `whatsapp`'s
(`notch`, `always`, `recent`, `preview`, `hover`, `groups`).

The app's own notification and the bar's notice are two: to have one, either set `notice =
false` and keep macOS's, or keep the bar's and turn the app's banners off in System Settings →
Notifications (the bell in the widget's popup opens that page): the style *None*, with
*Notification Center* still on, so that macOS goes on recording what the bar reads. With the
banners on, macOS writes a notification down only when its banner leaves the screen, so the
bar's notice follows it by some five seconds.

macOS keeps that database from every app without **Full Disk Access** (System Settings, Privacy &
Security), given to RustyBar in the list its popup opens; restart the bar after. Without it
the widgets show the Dock's number alone, and their popup says what the texts need; with
neither that nor the permission for the Dock, a yellow `!`.

### Devices

The `devices` widget isn't in the default layout: add it where you like. Its pill shows the
connected devices that run low (`low`, 20% by default), the kinds of `pinned` always (`pinned =
["mouse", "keyboard", "controller"]`; a trackpad is a mouse), or every connected one with
`always = true`. Each has its kind (Apple's Magic Mouse, Trackpad and Keyboard, the
Galaxy Buds4 Pro and glasses that play sound their own), a short name (the model without its owner and maker: *Naga*,
*Azoth*, *MX Master 4*, *Magic Trackpad*; or yours, `names = { "Razer Naga V2 Pro" = "Desk"
}`), a small bar and the level: green above half, yellow down to a quarter, orange down to a
tenth, then red, the number in that color from yellow down; a bolt while it charges. Earbuds show
the lower of the two. Compact: the kinds, the bars and the bolts.

The batteries come from two places:

- **macOS's own list**, the one of `pmset -g accps` and the Batteries widget: what tells its
  battery over Bluetooth (Apple's mice, keyboards and trackpads, the Bluetooth Low Energy ones with
  the battery service, headsets, AirPods with each earbud and the case) and the game controllers
  macOS supports. powerd says when it changes; reading it takes about 0.1 ms. Over Bluetooth Low
  Energy a device tells its level and nothing else: it shows charging while the level goes up step
  after step, from the second step, each within 15 minutes of the one before, until it's full (a
  battery at rest comes back once, or slowly, and one on AA batteries never charges). A device
  that goes away stays in the popup, under *Not connected*, with the level it had, until the bar
  starts again.
- **Receivers and cables**, which macOS doesn't know, each maker's own way, all of it questions
  the device answers and never a setting: Razer (cable and HyperSpeed receivers), Logitech (HID++
  through Bolt, Unifying and Lightspeed receivers; the receiver knows the name of a mouse that
  sleeps), ASUS ROG (SpeedNova and Omni receivers, both halves of a split keyboard), the Steam
  Controller (2026), Lofree (the Hyzen67 on its dongle or its cable, as its web driver asks).
  One behind a receiver that sleeps (a keyboard left alone, a mouse that's off) stays in the bar
  dimmed, with the level it had when it last answered since the bar started.
  Only the HID interfaces of these makers are opened, and never one with a keyboard on it, so
  macOS asks for no permission. Lofree's is the exception: the battery comes through the interface
  with the keys, which macOS opens only with Input Monitoring. RustyBar opens it only if it has
  that already, keeps nothing but the battery's answer, and until then the popup has a row, *Read
  the battery of …*, that asks for it. They're read on a worker thread at the start, a second
  after IOKit says one came or went, on wake, when the popup opens and every 5 minutes while one
  is plugged in; one that didn't answer (a keyboard still finding its dongle, or asleep) is asked
  again after 4, 10 and 30 seconds, then every minute if it has answered since the bar started (a
  few ms; up to a few seconds of waiting for a Steam Controller's battery among its other
  reports). A device behind a receiver is asked only within a minute of being used (a key for a
  keyboard, a move, click or scroll for a mouse; of any keyboard or mouse, macOS doesn't say
  which): a question wakes one that sleeps, lights and all; until then it keeps the level it
  had. One on its cable is always asked. `receivers = false` keeps macOS's list alone.

A device seen in both (paired over Bluetooth, on its receiver now) shows once.

### Function keys

With *Use F1, F2, etc. keys as standard function keys* on in Keyboard Settings, the media keys
want fn. The `fn_keys` widget shows when they're on, and switches them quickly; it isn't in the
default layout: add it where you like (its place matters for its own pill and dot only).

```toml
[widgets.fn_keys]
show = ["key", "apple", "edge"]   # any of: key, dot, apple, island, aerospace, edge
hotkey = "ctrl-alt-f"
apps = ["com.example.game"]       # F1, F2… standard while one of these is in front
media_apps = ["com.spotify.client"] # the special features while one of these is
```

While F1, F2… are standard keys, the marks of `show` (the `key` by default) say so:

| Mark | Where |
| --- | --- |
| `key` | Its own pill, drawn as the fn key: fn and the globe. A dot when the bar has no room |
| `dot` | Its own: a dot in the theme's accent |
| `apple` | fn up beside the Apple logo |
| `island` | fn at the right end of [the island](#the-island), beside the bars of `now_playing` while something plays; with nothing in the notch, as a small island of its own right of it. Where there's an island it's the only mark: the others show on a screen without a notch while nothing is in its island |
| `aerospace` | An F after AeroSpace's workspaces, as one of its modes |
| `edge` | A tab at the left edge of the screen; the bar moves aside for it |

Each of them goes when the special features are back. To switch: a click on the key, the dot,
the island's fn, AeroSpace's F or the tab; the key, the dot or its own island under the mouse (`hover = false`
turns it off), which grows with a switch, the shortcut and the app it's on for; the switch in the Apple menu;
`hotkey`, a shortcut of RustyBar's own from any app (`ctrl-alt-f`, `cmd-shift-f12`…: modifiers and a
key by its place on a US keyboard, as AeroSpace writes them; it asks for no permission);
`rustybar msg trigger fn_keys` (with `mode=on` or `mode=off` to set one), for an AeroSpace
binding; and the widget's page in the settings window. With `apps` and `media_apps`, an app in
front gets the mode it wants, and the others the one you switched by hand; a switch while one of
those apps is in front lasts until another comes to the front.

The mode is read and set in-process, through the parameters of IOHIDSystem (`HIDFKeyMode`, what
the keyboards follow), and Keyboard Settings' notification says when it changes: no timer, no
process. Switching also writes the preference Keyboard Settings shows and posts that
notification, so the settings follow.

### Deck

The Stream Deck's profiles for VS Code and Guitar Pro, for when there isn't one: in [the
island](#the-island), around the notch, where they take no room in the bar, or in the middle of it. It isn't in the default layout; put it right after
`now_playing` in `center`:

```toml
[layout]
center = ["now_playing", "deck"]

[widgets.deck]
apps = ["vscode", "guitarpro"]                 # the profiles it has; both by default
compose = { vscode = "vsc", guitarpro = "gp" } # the compose sequences that open them ("" for none)
with_stream_deck = false                       # in the notch while a Stream Deck is plugged in too
hover = true                                   # under the mouse it grows with five commands
```

While one of the two apps is in front, the island shows it: the app's icon and its state either
side of the notch (side by side without one), and, if something plays, the sign of the music at the end (the music's island
comes back with another app in front; a call keeps the notch). Under the mouse it grows with five
commands (VS Code: Git, sync, problems, save all, the terminal; Guitar Pro: play, from the start,
loop, metronome and half speed) and a dial (the editor's tabs, the bars). A click opens the whole
deck: the profile's pages as tabs, ten keys on each, and the dials under them, ‹ › to turn one and
its middle to push it.

What goes on shows with the app behind too, in the bar as it is: a task of VS Code's (one of the
extension's keys that runs, like the type check or align with main, an npm script, a debug
session) or Guitar Pro playing. The notch then keeps the app's icon with the task's name (`+2` for
two more) and a ring that turns, or bars while the score plays; next to the music's island, the
icon in its ring goes in the island's right wing; with `island = false`, on a screen without a notch
it's a pill, which a click opens as the deck. A task that ends shows ✓, ✕ or – (stopped) for 6 seconds, even while
others go on. With the app in front the same sign and name sit right of the notch. Two limits: the
extension says a release runs only while it's on its release page, and Guitar Pro, which has no
events, is followed behind only if it was in front once since the bar started.

| Page | Keys |
| --- | --- |
| VS Code · Home | The extension's own keys, as the Stream Deck shows them: Git, sync, problems, unsaved files, the type check, debug, the command palette, the scripts, the terminals, align with main |
| VS Code · Debug | Start or continue, step over, into, out, stop, breakpoint (the profile's shortcuts), the projects, align |
| VS Code · Editor | Explorer, search, source control, the panel, back, forward, the projects |
| VS Code · Projects | The folders and workspaces VS Code opened last: a click opens one |
| Guitar Pro · Practice | Play, from the start, loop, metronome, half speed, the guitars alone in the multitrack view, multitrack, count-in, first and last bar |
| Guitar Pro · Writing | Quarter, eighth and sixteenth, dot, triplet, rest, tie, undo, redo, save |
| Guitar Pro · Effects | Bend, hammer-on, slide, palm mute, vibrato, dead note, harmonic, let ring, insert a bar, delete a beat |
| Guitar Pro · Recent | The scores Guitar Pro opened last: a click opens one |

VS Code's dials are the problems, Git, the terminals and the editor's tabs; Guitar Pro's the bars,
the sections and the tracks. A key that can't do anything now is dimmed, one that's on lit, one
whose task runs ringed (a press stops it).

From the keyboard: a tap of the compose key and `vsc` (VS Code) or `gp` (Guitar Pro) opens the
deck, from any app, with VS Code or Guitar Pro in front or not. Then every key goes to the deck, and each key of the page shows the key that presses it:

| Key | |
| --- | --- |
| `1`…`9`, `0` | The ten keys of the page |
| ⇥, ⇧⇥ | The next page, the one before |
| ↑ ↓ | The dial before or after (ringed): all of them in turn, left to right and then down |
| ← → | Turns it |
| ↩ | Pushes it |
| esc | Closes the deck |

It closes, and gives the keys back, with esc, a click elsewhere, another app in front, or 30
seconds without a key. Shortcuts with ⌘ or ⌃ still go to the app. The sequences need the compose
key on (see [Compose key](#compose-key)), and are in its list with the others.

VS Code needs the Galleon Dev Deck extension, the one the Stream Deck plugin talks to: RustyBar
reads the state it writes (`~/.galleon-deck`, as soon as it changes) and gives it commands the same
way, for the window it's in; the Debug and Editor keys send the shortcuts the profile sends.
Guitar Pro has no such way: RustyBar presses its menu items and reads which are ticked and its
window through Accessibility, every 1.5 seconds while it's in front, every half second with the
deck open, and never in between. The Stream Deck (an Elgato, or a Galleon 100 SD's keys) is
found through IOKit when it's plugged in or out.

`rustybar msg trigger deck keyboard=1 app=vscode` (or `app=guitarpro`) opens a deck from the
keyboard as its sequence does, for a binding of AeroSpace or another app; `key=` then presses one
(`1`…`0`, `tab`, `shift-tab`, `up`, `down`, `left`, `right`, `return`, `esc`) and `page=` shows
one. With the made-up data `app=` picks the app in front (`none` for neither),
`stream_deck=1` plays a Stream Deck plugged in, `task=` runs one of the extension's keys (`tsc`,
`align`…) or a script by name (`none` stops them all), `end=` ends one with `result=success`,
`error` or `canceled`, and `playing=1` or `0` plays or stops Guitar Pro.

### Halo

Halo is an app of the house (Home Assistant, money, the pantry) with its own way of showing what
goes on live: a print, the robot cleaning, a timer, payslips that load, the intercom ringing. The
`halo` widget draws it in [the island](#the-island), around the notch or in the middle of the bar. It isn't
in the default layout; put it after `now_playing` and `deck` in `center`:

```toml
[layout]
center = ["now_playing", "deck", "halo"]

[widgets.halo]
notch = true   # in the island; false, a pill
hover = true   # under the mouse it grows with a row for each thing
```

At rest the island shows the first thing Halo sends, the most urgent: its symbol and its name left
of the notch, its time and `+1` for the others right of it, a line along the bottom as long as how
far it has got (with one the island goes 3 points below the notch, which would hide it). While something plays the music keeps the notch and Halo's first thing is a mark
in its island; an urgent thing (the intercom ringing, the door open) takes the notch, and the
music is a mark in Halo's island. Under the mouse it grows with a row for each thing (its time, its
line, its first button); a click on one opens its card: the picture, the text, the line and every
button, the others in rows under it, and Open Halo. The intercom ringing opens its card by itself,
with the camera's photo, until it stops. Something that has just ended grows the island for a
moment with a summary.

Halo is sandboxed, so it talks to the bar through distributed notifications, with the JSON in the
notification's object (the sandbox drops `userInfo`):

- `com.francescorapetti.halo.live`, from Halo: the whole state, every time it changes.
  `{"version": 1, "accent": "#f2a93b", "items": [...], "notice": {...}}`. An item has an `id`, an
  SF Symbol (`symbol`, with a `tint`), a `label` for the island, a `title`, a `caption`, a `text`
  where `{time}` is the counting time, a `short` time (`1 h 12`), `since` or `until` (milliseconds
  since 1970) for a time that counts, a `progress` from 0 to 1, `paused`, `done`, `urgent`, `open`,
  a `photo` or a `preview` (base64) and its `buttons` (`action`, `label`, `symbol`, `style`:
  `primary`, `plain`, `red`, `green`, or `small` for a small one over the others, `enabled`). The `notice` (`id`, `symbol`, `title`, `text`)
  grows the island for a moment, once for each `id`. An empty `items` hides the widget. With
  `"ask": true` (Halo started after the bar) the bar answers with a hello.
- `io.github.francesco-rapetti.rustybar.halo`, from the bar: `{"type": "hello", "version": 1}` when
  it starts (Halo answers with its state), `{"type": "bye"}` when it quits, and
  `{"type": "action", "item": "<id>", "action": "<action>"}` for a button (`show` for Open Halo).

When Halo quits, what it showed goes. Any app can post these notifications, so Halo takes a
button only for a thing it has live, and an intercom's Open only while it rings.

With the made-up data `rustybar msg trigger halo state=` picks one of the states in
[examples/mock/halo.json](examples/mock/halo.json): `print`, `ring`, `silenced`, `call`, `door`,
`payslips`, `done` or `none`.

### Docker

The `docker` widget finds the Engine API socket of Docker Desktop, OrbStack, colima, Rancher
Desktop or `DOCKER_HOST=unix://…` by itself, and has no options.

Its popup does what the `docker` CLI would, through the same API. With the mouse resting on a
button, a tip says what it does and to which containers (`Stop db-1`, `Restart api-1, db-1 and
web-1 in shop`).

| In the popup | As |
| --- | --- |
| ▶ ■ ↻ on a container | `docker start` (`unpause` when paused), `stop`, `restart` |
| The bin | Asks first, then `docker rm -f`: running containers too; their anonymous volumes stay |
| ▶ ■ ↻ by a Compose project | The same on each of its containers, at once, without Compose's `depends_on` order |
| A port | Opens `http://localhost:<port>` |
| Images | Asks first, then `docker image prune -a`: every image no container uses |
| Containers | Asks first, then `docker container prune`: every stopped container |
| Volumes | Asks first, then `docker volume prune`: anonymous volumes only, named ones keep their data |
| Build Cache | Asks first, then `docker builder prune -a` |
| Clean Up Networks… | Asks first, then `docker network prune` |
| Clean Up All… | Asks first, then `docker system prune -a`: stopped containers, unused networks and images (those of the stopped containers too), build cache; not volumes |

Nothing is removed on the first click. The popup asks instead, in place of the dashboard: what
would go, by name and with its size (measured again first, so it's about how things are now),
what stays, what's lost for good (a container's files outside its volumes, a volume's data), and
how to get it back: `docker compose up -d` in the project's folder for a Compose container, the
same `docker run` for the others, `docker pull` or `docker build` for images. Stopped containers
on a network that a clean-up removes are named too, as they won't start again without it. The
button that does it says what (`Remove 3 Containers`), and a click on it within half a second of
the question, as from a double click, does nothing.

The disk usage is read (`/system/df` and `/networks`) when the popup opens, when it asks about a
clean-up and after each action, and the CPU and memory of the containers every few seconds while
the dashboard shows.

## Compose key

The compose key of Linux, for the characters a keyboard doesn't have: tap a key, type a short
sequence, and in its place comes a character. It's off until you turn it on:

```toml
[compose]
enabled = true
```

The key is the right ⌘ by default. A tap of it (pressed and released within `tap` seconds)
starts a sequence, and you can type as fast as you like: a letter that goes down before the key
is up still belongs to the sequence. Held for longer, it's the ⌘ it always was.

While the key is down and may still be a tap, a key that could begin a sequence waits to see
which of the two it is: the sequence, if the ⌘ comes up in time, or a shortcut, as soon as that
time has passed. So with the right ⌘ a shortcut on such a key (⌘A, ⌘S, ⌘,) arrives `tap`
seconds after the ⌘ went down, and wants it held that long; on any other key (⌘C, ⌘V, ⌘Tab) it's
a shortcut at once. The left ⌘ is never touched.

| Keys | Text | |
| --- | --- | --- |
| `e` | è | each vowel alone, lowercase or capital, takes the grave accent |
| `'` `e` | é | the acute, after `'` |
| `"` `u` | ü | the diaeresis, after `"` |
| `^` `o` | ô | the circumflex, after `^` |
| `~` `n` | ñ | the tilde, on `a`, `n` and `o` |
| `,` `c` | ç | |
| `s` `s` | ß | |
| `=` `e` | € | |
| `<` `<`, `>` `>` | « » | |
| `.` `.` | … | |
| `-` `-` `.`, `-` `-` `-` | – — | |
| `?` `?`, `!` `!` | ¿ ¡ | |

`[compose.sequences]` adds to these, changes them and removes them, keys = text (which may be
several characters):

```toml
[compose]
enabled = true
key = "right_cmd"   # or right_alt, right_ctrl, right_shift, and the left_ ones
tap = 0.3           # seconds from press to release, at most, for a tap
timeout = 5         # seconds without a key after which a sequence is dropped; 0: never
mark = true         # a tab at the left edge of the bar while a sequence waits for its keys
hints = true        # the keys that may come next and what each gives…
hints_after = 0.4   # …once a sequence has waited this many seconds for a key; 0: at once
hints_at = "text"   # …over the text cursor; "bar": always under the bar
hints_ask = true    # an app made with Electron or Chromium is asked for its pages, to know where that is

[compose.sequences]
"->" = "→"          # a new one
e = "ę"             # one of those above, changed
"'e" = ""           # one of those above, removed
```

Widgets can add sequences that do something instead of typing: `deck`'s `vsc` and `gp` open
its decks (see [Deck](#deck)). They show in the hints with the others, and one of yours with the
same keys wins.

The [settings window](#settings-window) has a page for all of it, with every sequence in a row
to change or remove and a field to try them in.

While a sequence waits for its keys a small tab with the compose sign, ⎄, shows at the left edge
of the bar, on every screen, over the bar so that nothing in it moves: you see that the next key
is taken, as after a tap by mistake. It comes after a moment (0.15 s), so typing fast nothing
flashes, and goes when the sequence ends or is dropped; `mark = false` turns it off.

<p align="center"><img src="docs/screenshots/compose.png" width="532" alt="The tab with the compose sign at the left edge of the bar and, under it, the hints at the start of a sequence: each vowel on its key with its grave accent; the keys ', double quote, ^ and ~ each with the accented letters that follow it; then , c for ç, s s for ß, = e for €, the guillemets, the ellipsis, the dashes, ¿ and ¡; at the bottom, ⇧ for the capitals and esc cancels"></p>

And when you don't remember how a sequence goes on, stop: after `hints_after` seconds without a
key (0.4) the hints show. There's one for each key that may come next: its cap and what it
gives, which is a character for a sequence that ends there, the keys left and the character for
one that goes on one way only (`s` `s` ß), and the first few characters for those that go on
from there (`'` á é í ó ú). From then they follow every key, Backspace too, to the end of the
sequence; typed in one go, a sequence never shows them. A sequence that is another in capitals
(`'` `E` for É) has no hint of its own: a line at the bottom says that ⇧ gives the capitals. The
mouse goes through them. `hints = false` turns them off.

They show where you're typing: over the text cursor, their first key above it, or under it when
there's no room above. RustyBar asks whoever has the keyboard where its cursor is, through
Accessibility, once, when the hints first show (the place, and the character before it, to tell
the start of a line: neither is kept). That's the app in front, or a panel that took the keyboard
without its app coming in front, as Raycast's does. Apps answer in their own ways, and some answers are no place at all, so
each is checked; a field of a line or two that says nothing of its cursor has the hints over the
field. An app that says nothing has them under the left end of the bar, on the screen you're
typing on, as in the picture. `hints_at = "bar"` has them under the bar everywhere.

The apps made with Electron or Chromium (Claude, VS Code, Slack, Chrome and the browsers made
from it) keep their pages from Accessibility until something asks for them, and till then say
nothing of their cursor. RustyBar asks, with `AXManualAccessibility`, at the first sequence typed in each (once
for each time the app runs), and the app answers from its next change of focus: the very first
hints in it may still be under the bar. From then on the app keeps its pages described for
Accessibility, as it does for a screen reader, which is some more work for it, until it quits.
`hints_ask = false` asks no app: there the hints stay under the bar.

A sequence ends as soon as it's complete, so `e` and `e=` can't live together (the page says
which is never reached). One that doesn't exist is typed as it is: a tap by mistake loses
nothing. Esc, a click or a shortcut drop a sequence, Backspace takes its last key back, and a
second tap cancels it. The keys are read as the characters your keyboard layout gives, so a
sequence is the same on any layout.

To tell the sequences apart RustyBar reads the keyboard with an event tap, which takes a
[permission](#system--app-protection-override), for every app: it's asked for the first time, and
the key starts as soon as it's given. The tap runs on
a thread of its own, so typing never waits for the bar; nothing you type is kept or logged, only
the keys of the sequence in progress until it ends. It doesn't reach where macOS guards the
keyboard: password fields, and Terminal with Secure Keyboard Entry.

`rustybar msg compose` says whether it's on and how the last presses of the key went: how long
it was down and what it was taken for (never what was typed), to see why a tap wasn't one and
set `tap`; and where the last hints showed, with the app and whether it said where its cursor
is. `rustybar msg hints show [keys]` draws the tab and the hints, under the bar, as with a
sequence that has those keys so far, without the keyboard, and `rustybar msg hints hide` takes
them away: to see them, with made-up data too. `rustybar msg caret` says who has the keyboard
and what it answers about its cursor (the place and the kind of field, never the text), to see
why the hints show where they do; `rustybar msg caret <pid>`, what that app answers.

## Lua widgets

Every `~/.config/rustybar/widgets/*.lua` file can define widgets; put their names in `[layout]`.

```lua
local rb = require("rustybar")

rb.widget {
  name = "weather",
  every = 600,                       -- seconds between update() calls
  update = function(self)
    rb.exec("curl -s 'wttr.in/?format=%t'", function(stdout, status)
      if status == 0 then self.temp = stdout end   -- the bar redraws after the callback
    end)
  end,
  bar = function(self, ctx)
    return rb.ui.pill { rb.ui.icon { "cloud.sun" }, rb.ui.text { self.temp or "…" }, on_click = "popup" }
  end,
  popup = function(self, ctx)
    return rb.ui.column { min_width = 220,
      rb.ui.section { "Weather", right = rb.ui.text { self.temp or "", color = "primary" } },
      rb.ui.button { rb.ui.text { "Open wttr.in" }, on_click = "https://wttr.in" },
    }
  end,
}
```

- **Widget fields**: `name`, `init(self)`, `update(self)` with `every`, `bar(self, ctx)`,
  `popup(self, ctx)`, `event(self, name, args)` with `on = { "wake", … }`. `ctx` has `compact`
  (the bar has no room for the full form), `spare` (in the center group, how many points wider the
  pill may be: the room the bar has left beside it), `notch`, `large`, `width` and `popup_open`.
- **Components** (`rb.ui.*`): `row`, `column`, `grid` (`columns = n`), `pill`, `button`, `box`,
  `text`, `icon` (an SF Symbol), `app` (an app icon by bundle id), `image`, `slider`, `progress`,
  `toggle`, `scroll` (`max_height`), `skeleton`, `spacer`, `divider`, `section`, `detail`,
  `disclosure` (a title whose children show only with `open = true`; its `on_click` flips your
  flag), `month`.
- **Options**: `gap`, `pad`, `width`, `height`, `min_width`, `max_width`, `grow`, `radius`,
  `background`, `border`, `opacity`, `align`, `justify`, `key`, `hover`, `tip` (what it does, shown
  under it when the mouse rests on it in a popup), `selected` (a sliding
  highlight behind the child with that key), `marquee = true` (a text that doesn't fit scrolls
  instead of being cut), `trace = { value = 0.3, rate = 1 / 214 }` (a line along the bottom edge
  as far as `value`, which Core Animation takes on by `rate` a second without a render; `along =
  "around"` for all the edge, a ring on a round box, plus `width`, `color` and `track`, the color
  of the rest of it), `level = 0.6` (the box goes over its parent, as large as it, and shows up
  to that much of its width: a fill behind the rest, or the same text in another color over it;
  `edge = 2` and `edge_color` for a line where it ends), colors by palette name (`"primary"`, `"green@0.5"`) or hex. A slider shows its percentage inside, unless `percent = false`, and its knob while the
  mouse is over it; with `labels = { "Low", "High" }` it stops at that many steps and shows the
  label of its step instead (`value` and `on_change` go from 0 for the first to 1 for the last).
- **Actions**: `on_click` (and `on_change` for sliders, `on_edge` for scrolls) takes a function, a
  URL to open, `"popup"`, or a shell command.
- **Functions**: `rb.exec(cmd, function(stdout, status, stderr) … end)` (in the background), `rb.shell(cmd)`, `rb.open(url)`,
  `rb.redraw()`, `rb.close_popup()`, `rb.trigger(name, args)`, `rb.color(name)`, `rb.theme`.
- **Home Assistant** (with the `home` widget in the config): `rb.home.state(id)` (the state and
  attributes, or `nil`), `rb.home.online()`, `rb.home.call(domain, service, data)`, and the event
  `home_assistant` whenever a state changes.

Lua runs inside RustyBar, sandboxed: no `os.execute`, `io.popen` or `os.exit`, and a call that
takes more than 250 ms is stopped. Anything slow goes through `rb.exec`.

`rustybar check` loads the config and the Lua widgets and reports the first error, and every
name in `[layout]` that is no widget, with the one most likely meant (`notification`:
`notifications`), and a mark or a hotkey of `fn_keys` it doesn't know. The bar skips such a
name, and its log says the same.

## Settings window

*Dotfiles Settings…*, at the bottom of the Apple menu, opens a window for what the dotfiles set up,
instead of their files:

- **RustyBar**: the bar and the displays, the theme (palette, accent, font, sizes, the palette's
  colors), the layout, and each widget, built-in or Lua, with its position and options; another
  widget of the same kind, such as a second clock. The layout shows the bar in small and the
  widgets of each side, to reorder, move to another side or remove, and adds only widgets that
  exist and aren't in the bar yet: no name is typed. A name the bar doesn't know is in red, with
  a button for the widget it's most likely a typo of. The [compose key](#compose-key) has its
  page there: its switch, the key, and every sequence to change, remove or add;
- **AeroSpace**: startup, layout and behavior, gaps (with a value per monitor), the bindings of
  each mode, workspaces on monitors and the rules for new windows;
- **borders** of [JankyBorders](https://github.com/FelixKratz/JankyBorders) (the `borders`
  command in AeroSpace's `after-startup-command`), **SwipeAeroSpace**, **MiddleClick** and the
  **Brewfile**, when they're there.

<p align="center"><img src="docs/screenshots/settings.png" width="560" alt="The settings window"></p>

A change is written at once, in place: comments, order and formatting stay as they were, a value
set back to its default goes away, and RustyBar's go to `rustybar.local.toml` when that's where the
key, or its table, already is. Then it's applied: the bar reloads by itself, AeroSpace is asked
to reload its config (its errors show at the bottom of the window), `borders` gets its new options,
SwipeAeroSpace reloads by itself, and MiddleClick has a button to restart it. A file that doesn't
parse is shown, and nothing is written to it until it's fixed.

The window runs in a process of its own, which ends when it closes: AppKit's controls leave some
35 MB behind in a process even after their window has gone, and the bar stays as light as it was.
`rustybar msg settings <page>` opens it on a page (`bar`, `theme`, `layout`, `compose`,
`widget:<name>`, `aerospace`, `gaps`, `keys`, `monitors`, `rules`, `borders`, `swipe`,
`middleclick`, `brew`).

## Made-up data

With `RUSTYBAR_MOCK` set to a folder, every widget but the clock reads `<folder>/<widget>.json`
instead of your Mac, and their actions do nothing (`fn_keys` switches its own made-up mode, never
the Mac's), for screenshots and demos. The compose key stays off, and no permission is asked;
`rustybar msg hints show` draws its hints all the same.
[examples/mock](examples/mock) has one file for each, and the settings window edits the configs in
[examples/mock/settings](examples/mock/settings) and applies nothing. AppKit's own flags pick
another language:

```bash
RUSTYBAR_MOCK=examples/mock target/release/rustybar -AppleLanguages '(en)' -AppleLocale en_US
```

`scripts/screenshots.py` takes the screenshots above from a bar started this way.

## Command line

```
rustybar msg reload                  reload the config
rustybar msg query                   the widgets, their state, where they are and which gave way
rustybar msg devices                 what `devices` shows, as JSON (name, kind, maker, link, level, charging, connected)
rustybar msg compose                 the compose key: whether it's on, how its last presses went, where its last hints showed
rustybar msg hints show [keys]       the compose key's tab and hints, as after those keys; hints hide: no more
rustybar msg caret [pid]             who has the keyboard (or pid) and where it says its text cursor is, for the hints
rustybar msg trigger <event> k=v…    send an event to every widget (Lua: event(self, name, args))
rustybar msg popup <widget>          open or close a popup
rustybar msg peek <widget>           grow a pill with its quick controls, as under the mouse, or back
rustybar msg notice <widget>         grow an island or a pill with its notice for a moment (the next track)
rustybar msg settings [page]         open the settings window, on a page
rustybar settings [page]             the same, without the bar
rustybar msg quit
rustybar secret set home-assistant   save the Home Assistant token, read from stdin, in the keychain
```

For example, AeroSpace bindings that move windows can run
`rustybar msg trigger aerospace_windows` so the workspaces update at once, and one can switch the
function keys with `rustybar msg trigger fn_keys` (see [Function keys](#function-keys)):

```toml
# ~/.config/aerospace/aerospace.toml
[mode.main.binding]
alt-shift-f = 'exec-and-forget rustybar msg trigger fn_keys'
```

## License

MIT
