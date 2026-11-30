#!/usr/bin/env python3
# The README screenshots: each widget with its popup open under it, the right end of the bar, the
# hints of the compose key and the settings window, taken window by window (so nothing behind them
# shows) and put on a plain gradient. Run it with a
# RustyBar started on made-up data, in English, with every widget in [layout], e.g.
#   open -n target/RustyBar.app --env RUSTYBAR_CONFIG_DIR=<dir> --env RUSTYBAR_MOCK=$PWD/examples/mock \
#     --args -AppleLanguages '(en)' -AppleLocale en_US
# and the mouse on the main display, where the popups open. Needs Pillow and swiftc.
# Usage: scripts/screenshots.py [OUT_DIR] [WIDGET…|printer|compose|settings]; by default docs/screenshots, all.
import os, subprocess, sys, tempfile, time
from PIL import Image, ImageDraw

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
RB = os.path.join(ROOT, "target/release/rustybar")
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "docs/screenshots")
MARGIN = 24
# The widgets of the right end of the bar in the header image, as in the default config
HEADER = ["audio", "network", "events", "system", "battery", "clock", "notifications"]

# CGWindowList has no command line tool: a few lines of Swift list the windows of a process
SWIFT = """
import CoreGraphics
let pid = Int32(CommandLine.arguments[1])!
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in list where (w[kCGWindowOwnerPID as String] as? Int32) == pid {
    let b = w[kCGWindowBounds as String] as! [String: Double]
    print(w[kCGWindowNumber as String]!, Int(b["X"]!), Int(b["Y"]!), Int(b["Width"]!), Int(b["Height"]!))
}
"""
TMP = tempfile.mkdtemp()
LISTER = os.path.join(TMP, "windows")
with open(LISTER + ".swift", "w") as f:
    f.write(SWIFT)
subprocess.run(["swiftc", "-O", "-o", LISTER, LISTER + ".swift"], check=True)
# This repository's build only: not the bar in /Applications, with real data
EXE = os.path.join(ROOT, "target/RustyBar.app/Contents/MacOS/rustybar")
PID = subprocess.run(["pgrep", "-f", f"^{EXE}( -|$)"], capture_output=True, text=True).stdout.split()[0]

def windows(pid=None):
    out = subprocess.run([LISTER, pid or PID], capture_output=True, text=True).stdout
    return [tuple(int(x) for x in l.split()) for l in out.splitlines()]

def grab(win):
    """A window, at one pixel a point: on a Retina display the capture has two, and the canvas
    and the other screenshots are in points."""
    wid, _, _, w, h = win
    path = os.path.join(TMP, f"{wid}.png")
    subprocess.run(["screencapture", "-x", "-o", f"-l{wid}", path], check=True)
    img = Image.open(path).convert("RGBA")
    return img if img.size == (w, h) else img.resize((w, h), Image.LANCZOS)

def query():
    """The widgets on the main display: name → x, y, width, height."""
    out = subprocess.run([RB, "msg", "query"], capture_output=True, text=True).stdout
    rows = [l.split() for l in out.splitlines() if l.startswith("  ")]
    main = rows[0][:-3] if rows else []
    pos = {}
    for f in rows:
        if f[:-3] == main:
            (x, y), (w, h) = map(int, f[-2].split(",")), map(int, f[-1].split("x"))
            pos[f[-3]] = (x, y, w, h)
    return pos

def background(w, h):
    top, bottom = (0x58, 0x5B, 0x70), (0x3A, 0x3C, 0x54)
    im = Image.new("RGBA", (w, h))
    d = ImageDraw.Draw(im)
    for y in range(h):
        t = y / max(h - 1, 1)
        d.line([(0, y), (w, y)], fill=tuple(int(a + (b - a) * t) for a, b in zip(top, bottom)) + (255,))
    return im

pos = query()
x0, y0, w0, _ = next(iter(pos.values()))
# The bar of the main display: the window that spans it, with the first widget in it (also in y:
# a display under the main one can span the same x)
bar_win = next(w for w in windows() if w[1] <= x0 and x0 + w0 <= w[1] + w[3] and w[2] <= y0 < w[2] + w[4] and w[4] <= 60)
bars = {w[0] for w in windows() if w[4] == bar_win[4]}
bar = grab(bar_win)
_, bx, by, bw, _ = bar_win

def save(name, left, top, right, bottom, pills, popup=None):
    """The canvas from left to right on the screen, with the bar from pills[0] to pills[1] only, so
    no edge of the widgets next to it shows."""
    canvas = background(right - left, bottom - top)
    canvas.alpha_composite(bar.crop((pills[0] - bx, 0, pills[1] - bx, bar.height)), (pills[0] - left, by - top))
    if popup:
        img, px, py = popup
        canvas.alpha_composite(img, (px - left, py - top))
    canvas.convert("RGB").save(os.path.join(OUT, f"{name}.png"), optimize=True)

# What opens the popup of a widget on more than its first page: the chat widgets' on a chat,
# network's with its details, and home's on the house, whatever page it was left on
OPEN = {"whatsapp": [["trigger", "whatsapp_chat", "chat=Thursday"]], "telegram": [["trigger", "telegram_chat", "chat=Irene"]],
        "slack": [["trigger", "slack_chat", "chat=#launch"]], "teams": [["trigger", "teams_chat", "chat=Quarterly"]],
        "network": [["popup", "network"], ["trigger", "network_details"]],
        "home": [["trigger", "home_view", "view=home"], ["popup", "home"]]}
# Shots of a popup on another page, by a name of their own: the widget, what opens it
MORE = {"printer": ("home", [["trigger", "home_view", "view=printer"], ["popup", "home"]])}

def shot(name, widget, commands):
    x, y, w, h = pos[widget]
    for command in commands:
        subprocess.run([RB, "msg", *command], capture_output=True)
        time.sleep(0.3)
    time.sleep(1.6)
    # A popup hangs under its widget; another window is one still closing
    extra = [v for v in windows() if v[0] not in bars and v[1] < x + w and v[1] + v[3] > x and v[2] < y + h + 60]
    popup = None
    left, top, right, bottom = x, y, x + w, y + h
    if extra:
        # The biggest: the field to type in is a small window of its own over the popup
        win = max(extra, key=lambda v: v[3] * v[4])
        _, px, py, pw, ph = win
        popup = (grab(win), px, py)
        left, right, bottom = min(left, px), max(right, px + pw), max(bottom, py + ph)
        subprocess.run([RB, "msg", "popup", widget], capture_output=True)
        time.sleep(1.0)
    pills = (max(x - 6, bx), min(x + w + 6, bx + bw))
    save(name, max(left - MARGIN, bx), top - MARGIN // 2, min(right + MARGIN, bx + bw), bottom + MARGIN, pills, popup)
    print(name, "with its popup" if popup else "")

os.makedirs(OUT, exist_ok=True)
names = [n for n in sys.argv[2:] if n not in ("compose", "settings")] or ([] if sys.argv[2:] else list(pos) + [n for n, (widget, _) in MORE.items() if widget in pos])
for name in names:
    widget, commands = MORE.get(name, (name, OPEN.get(name, [["popup", name]])))
    shot(name, widget, commands)

shown = [pos[n] for n in HEADER if n in pos]
if shown and not sys.argv[2:]:
    left = min(p[0] for p in shown) - MARGIN
    top = min(p[1] for p in shown) - MARGIN // 2
    save("bar", left, top, bx + bw, top + 28 + MARGIN, (left + MARGIN - 6, bx + bw))
    print("bar")

# The compose key: its tab at the left edge of the bar and, under it, the hints at the start of a
# sequence, as `msg hints` shows them without the keyboard. They're on the display that has the
# keyboard, which may not be the main one: under whichever bar they hang from
if not sys.argv[2:] or "compose" in sys.argv[2:]:
    subprocess.run([RB, "msg", "hints", "show"], capture_output=True)
    time.sleep(1.0)
    hints = max((v for v in windows() if v[0] not in bars), key=lambda v: v[3] * v[4])
    _, px, py, pw, ph = hints
    over = next(w for w in windows() if w[0] in bars and w[1] <= px < w[1] + w[3] and 0 <= py - w[2] - w[4] < 60)
    img, tabbed = grab(hints), grab(over)
    _, ox, oy, _, oh = over
    # The bar as far as its first widget, whose pills are at the same place on every display
    first = min(pos.values())
    edge = first[0] - bx + first[2] + 6
    canvas = background(px - ox + pw + MARGIN, py + ph - oy + MARGIN + MARGIN // 2)
    canvas.alpha_composite(tabbed.crop((0, 0, edge, oh)), (0, MARGIN // 2))
    canvas.alpha_composite(img, (px - ox, py - oy + MARGIN // 2))
    canvas.convert("RGB").save(os.path.join(OUT, "compose.png"), optimize=True)
    subprocess.run([RB, "msg", "hints", "hide"], capture_output=True)
    time.sleep(0.5)
    print("compose")

# The settings window, which runs in a process of its own, on the Home Assistant page
if not sys.argv[2:] or "settings" in sys.argv[2:]:
    subprocess.run([RB, "msg", "settings", "widget:home"], capture_output=True)
    time.sleep(2.5)
    spid = subprocess.run(["pgrep", "-f", f"^{EXE} settings"], capture_output=True, text=True).stdout.split()[0]
    img = grab(max(windows(spid), key=lambda w: w[3] * w[4]))
    canvas = background(img.width + 2 * MARGIN, img.height + 2 * MARGIN)
    canvas.alpha_composite(img, (MARGIN, MARGIN))
    canvas.convert("RGB").save(os.path.join(OUT, "settings.png"), optimize=True)
    subprocess.run(["kill", spid])
    print("settings")
