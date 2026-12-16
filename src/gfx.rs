//! Rasterization of text, SF Symbols (and the few drawn here that it lacks) and app icons into
//! CGImages that CALayers show as contents.
//! Everything is drawn at the pixel scale of the screen it goes on and cached, so a layer that
//! shows the same text again (a digit of the calendar, the label of a pill) reuses the bitmap.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSFontWeight, NSFontWeightBold, NSFontWeightHeavy, NSFontWeightLight,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSGraphicsContext, NSImage,
    NSImageSymbolConfiguration, NSWorkspace,
};
use objc2_core_foundation::{CFDictionary, CFRetained, CFString, CFType, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGBlendMode, CGColor, CGColorSpace, CGContext,
    CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGMutablePath,
};
use objc2_core_text::{CTFont, CTLine, kCTFontAttributeName, kCTForegroundColorAttributeName};
use objc2_foundation::{NSRect, NSSize, NSString};

/// A color as straight (not premultiplied) sRGB components, 0..1.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Rgba(pub f64, pub f64, pub f64, pub f64);

impl Rgba {
    pub const TRANSPARENT: Rgba = Rgba(0.0, 0.0, 0.0, 0.0);

    /// `#rrggbb`, `#rrggbbaa`, `0xaarrggbb` (SketchyBar's order) or `rrggbb`.
    pub fn parse(s: &str) -> Option<Rgba> {
        let s = s.trim();
        let (hex, argb) = if let Some(h) = s.strip_prefix("0x") {
            (h, true)
        } else {
            (s.trim_start_matches('#'), false)
        };
        let v = u32::from_str_radix(hex, 16).ok()?;
        let c = |shift: u32| ((v >> shift) & 0xff) as f64 / 255.0;
        match (hex.len(), argb) {
            (6, _) => Some(Rgba(c(16), c(8), c(0), 1.0)),
            (8, true) => Some(Rgba(c(16), c(8), c(0), c(24))),
            (8, false) => Some(Rgba(c(24), c(16), c(8), c(0))),
            _ => None,
        }
    }

    /// At `a` of its opacity: the same as setting the alpha for an opaque color, and right for the
    /// translucent ones of the macOS palette.
    pub fn faded(self, a: f64) -> Rgba {
        Rgba(self.0, self.1, self.2, self.3 * a)
    }

    /// Linear blend towards `other` by `t` (0 = self).
    pub fn mix(self, other: Rgba, t: f64) -> Rgba {
        let l = |a: f64, b: f64| a + (b - a) * t;
        Rgba(l(self.0, other.0), l(self.1, other.1), l(self.2, other.2), l(self.3, other.3))
    }

    pub fn cg(self) -> CFRetained<CGColor> {
        CGColor::new_srgb(self.0, self.1, self.2, self.3)
    }

    fn key(self) -> u32 {
        let b = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u32;
        (b(self.0) << 24) | (b(self.1) << 16) | (b(self.2) << 8) | b(self.3)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum Weight {
    Light,
    #[default]
    Regular,
    Medium,
    Semibold,
    Bold,
    Heavy,
}

impl Weight {
    pub fn parse(s: &str) -> Weight {
        match s.to_ascii_lowercase().as_str() {
            "light" => Weight::Light,
            "medium" => Weight::Medium,
            "semibold" => Weight::Semibold,
            "bold" => Weight::Bold,
            "heavy" | "black" => Weight::Heavy,
            _ => Weight::Regular,
        }
    }

    fn ns(self) -> NSFontWeight {
        unsafe {
            match self {
                Weight::Light => NSFontWeightLight,
                Weight::Regular => NSFontWeightRegular,
                Weight::Medium => NSFontWeightMedium,
                Weight::Semibold => NSFontWeightSemibold,
                Weight::Bold => NSFontWeightBold,
                Weight::Heavy => NSFontWeightHeavy,
            }
        }
    }

    /// The PostScript suffix of the Helvetica Neue style closest to this weight.
    fn helvetica_suffix(self) -> &'static str {
        match self {
            Weight::Light => "-Light",
            Weight::Regular => "",
            Weight::Medium => "-Medium",
            Weight::Semibold | Weight::Bold | Weight::Heavy => "-Bold",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct FontSpec {
    pub family: String,
    pub weight: Weight,
    /// Size in hundredths of a point, so the spec can be hashed.
    pub size_c: u32,
}

impl FontSpec {
    pub fn new(family: &str, weight: Weight, size: f64) -> FontSpec {
        FontSpec { family: family.to_string(), weight, size_c: (size * 100.0).round() as u32 }
    }

    pub fn size(&self) -> f64 {
        self.size_c as f64 / 100.0
    }

    /// The PostScript name CoreText is asked for. Families with known weights map to their styles;
    /// anything else is taken as a PostScript name, and CoreText falls back to the system font.
    fn postscript_name(&self) -> String {
        match self.family.as_str() {
            "Helvetica Neue" | "HelveticaNeue" => {
                format!("HelveticaNeue{}", self.weight.helvetica_suffix())
            }
            "SF Pro" | "System" | "system" => match self.weight {
                Weight::Light => ".AppleSystemUIFontLight".into(),
                Weight::Regular => ".AppleSystemUIFont".into(),
                Weight::Medium => ".AppleSystemUIFontMedium".into(),
                Weight::Semibold => ".AppleSystemUIFontDemi".into(),
                Weight::Bold | Weight::Heavy => ".AppleSystemUIFontBold".into(),
            },
            other => other.to_string(),
        }
    }
}

/// A rasterized piece of content and its size in points.
#[derive(Clone)]
pub struct Bitmap {
    pub image: CFRetained<CGImage>,
    pub width: f64,
    pub height: f64,
}

impl Bitmap {
    pub fn as_contents(&self) -> &AnyObject {
        let cf: &CFType = &self.image;
        cf.as_ref()
    }
}

/// Measured text: the width and the line metrics, in points.
#[derive(Clone, Copy, Debug, Default)]
pub struct TextMetrics {
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
}

impl TextMetrics {
    pub fn height(&self) -> f64 {
        self.ascent + self.descent
    }
}

#[derive(Hash, PartialEq, Eq)]
enum Key {
    Text(String, FontSpec, u32, u32),
    Symbol(String, u32, Weight, u32, u32),
    App(String, u32, u32),
    File(String, u32, u32, Option<u32>, u32),
}

thread_local! {
    /// The bitmaps drawn since the last trim, and in `OLD` the ones from before it: a hit there
    /// moves back here, so what is still on screen stays cached and what moved on (the minutes of
    /// a clock, past CPU loads) goes at the next trim.
    static CACHE: RefCell<HashMap<Key, Option<Bitmap>>> = RefCell::new(HashMap::new());
    static OLD: RefCell<HashMap<Key, Option<Bitmap>>> = RefCell::new(HashMap::new());
    static FONTS: RefCell<HashMap<FontSpec, CFRetained<CTFont>>> = RefCell::new(HashMap::new());
    static METRICS: RefCell<HashMap<(String, FontSpec), TextMetrics>> = RefCell::new(HashMap::new());
}

/// Keeps the caches bounded, called after every render: once more than `max_entries` bitmaps were
/// drawn since the last trim, they become the old ones and the old ones are dropped. 0 drops
/// everything (a reload).
pub fn trim_cache(max_entries: usize) {
    if CACHE.with(|c| c.borrow().len()) > max_entries {
        let recent = CACHE.with(|c| c.take());
        OLD.with(|o| o.replace(recent));
    }
    if max_entries == 0 {
        OLD.with(|o| o.borrow_mut().clear());
    }
    METRICS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > max_entries * 4 {
            m.clear();
        }
    });
}

fn font(spec: &FontSpec) -> CFRetained<CTFont> {
    FONTS.with(|f| {
        f.borrow_mut()
            .entry(spec.clone())
            .or_insert_with(|| unsafe {
                CTFont::with_name(&CFString::from_str(&spec.postscript_name()), spec.size(), ptr::null())
            })
            .clone()
    })
}

/// The font of `spec` for AppKit: the same object, as Core Text's fonts are AppKit's.
pub fn ns_font(spec: &FontSpec) -> Retained<objc2_app_kit::NSFont> {
    let font = font(spec);
    let ptr = CFRetained::as_ptr(&font).as_ptr() as *mut objc2_app_kit::NSFont;
    unsafe { Retained::retain(ptr) }.expect("a font")
}

fn line(text: &str, spec: &FontSpec, color: Rgba) -> CFRetained<CTLine> {
    let font = font(spec);
    let cg = color.cg();
    let keys: [&CFString; 2] = unsafe { [kCTFontAttributeName, kCTForegroundColorAttributeName] };
    let values: [&CFType; 2] = [&font, &cg];
    let attrs = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
    // The narrow no-break space of 12-hour times ("11:24 AM") has no width in Helvetica Neue
    let string = CFString::from_str(&text.replace('\u{202f}', "\u{a0}"));
    unsafe {
        let attributed =
            objc2_core_foundation::CFAttributedString::new(None, Some(&string), Some(attrs.as_ref()))
                .expect("CFAttributedString");
        CTLine::with_attributed_string(&attributed)
    }
}

pub fn measure_text(text: &str, spec: &FontSpec) -> TextMetrics {
    let key = (text.to_string(), spec.clone());
    if let Some(m) = METRICS.with(|m| m.borrow().get(&key).copied()) {
        return m;
    }
    let line = line(text, spec, Rgba(1.0, 1.0, 1.0, 1.0));
    let (mut ascent, mut descent, mut leading) = (0.0, 0.0, 0.0);
    let width = unsafe { line.typographic_bounds(&mut ascent, &mut descent, &mut leading) };
    let m = TextMetrics { width: width.ceil(), ascent, descent };
    METRICS.with(|c| c.borrow_mut().insert(key, m));
    m
}

/// A premultiplied BGRA bitmap context of `w`×`h` points at `scale`, with the CTM scaled so that
/// drawing happens in points.
fn bitmap_context(w: f64, h: f64, scale: f64) -> Option<CFRetained<CGContext>> {
    let pw = (w * scale).ceil().max(1.0) as usize;
    let ph = (h * scale).ceil().max(1.0) as usize;
    let space = CGColorSpace::new_device_rgb()?;
    let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    let ctx = unsafe { CGBitmapContextCreate(ptr::null_mut(), pw, ph, 8, 0, Some(&space), info)? };
    CGContext::scale_ctm(Some(&ctx), scale, scale);
    Some(ctx)
}

fn finish(ctx: &CGContext, w: f64, h: f64) -> Option<Bitmap> {
    let image = CGBitmapContextCreateImage(Some(ctx))?;
    Some(Bitmap { image, width: w, height: h })
}

pub fn text(text: &str, spec: &FontSpec, color: Rgba, scale: f64) -> Option<Bitmap> {
    let key = Key::Text(text.to_string(), spec.clone(), color.key(), (scale * 100.0) as u32);
    cached(key, || {
        let m = measure_text(text, spec);
        let (w, h) = (m.width.max(1.0), m.height().ceil().max(1.0));
        let ctx = bitmap_context(w, h, scale)?;
        CGContext::set_should_antialias(Some(&ctx), true);
        CGContext::set_text_position(Some(&ctx), 0.0, h - m.ascent);
        unsafe { line(text, spec, color).draw(&ctx) };
        finish(&ctx, w, h)
    })
}

fn cached(key: Key, make: impl FnOnce() -> Option<Bitmap>) -> Option<Bitmap> {
    if let Some(hit) = CACHE.with(|c| c.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = match OLD.with(|o| o.borrow_mut().remove(&key)) {
        Some(old) => old,
        None => make(),
    };
    CACHE.with(|c| c.borrow_mut().insert(key, made.clone()));
    made
}

/// Draws an NSImage filling `w`×`h` points into a new bitmap.
fn draw_nsimage(image: &NSImage, w: f64, h: f64, scale: f64) -> Option<Bitmap> {
    draw_tinted(image, w, h, None, scale)
}

/// Draws an NSImage filling `w`×`h` points, then paints `tint` over it: source atop paints only
/// where the image is, keeping its antialiased edges.
fn draw_tinted(image: &NSImage, w: f64, h: f64, tint: Option<Rgba>, scale: f64) -> Option<Bitmap> {
    let ctx = bitmap_context(w, h, scale)?;
    let ns_ctx = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx, false);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ns_ctx));
    image.drawInRect(NSRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w, h)));
    NSGraphicsContext::restoreGraphicsState_class();
    if let Some(color) = tint {
        self::tint(&ctx, w, h, color);
    }
    finish(&ctx, w, h)
}

/// Paints `color` where the context isn't transparent.
fn tint(ctx: &CGContext, w: f64, h: f64, color: Rgba) {
    CGContext::set_blend_mode(Some(ctx), CGBlendMode::SourceAtop);
    CGContext::set_fill_color_with_color(Some(ctx), Some(&color.cg()));
    CGContext::fill_rect(Some(ctx), objc2_core_foundation::CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w, h)));
}

/// `wifi@0.5`: a symbol with a variable value, which lights part of it (two bars of three).
/// Monochrome, in black: the caller paints it in its color afterwards, which keeps the glyphs that
/// fill symbols cut out of their shape (the bars of `pause.circle.fill`); a palette of one color
/// would fill them too.
fn symbol_image(name: &str, size: f64, weight: Weight) -> Option<Retained<NSImage>> {
    let base = match name.split_once('@') {
        Some((name, value)) => NSImage::imageWithSystemSymbolName_variableValue_accessibilityDescription(
            &NSString::from_str(name),
            value.parse().unwrap_or(1.0),
            None,
        )?,
        None => NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?,
    };
    let sized = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight.ns());
    let config = sized.configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationPreferringMonochrome());
    base.imageWithSymbolConfiguration(&config)
}

/// An SF Symbol at `size` points and `weight`, in `color`. The bitmap has the symbol's own
/// proportions: its height follows the point size, as for text.
///
/// `laptopcomputer+speaker.wave.2.fill+mic.fill` is a symbol with badges: the others, small, at
/// its bottom right, cut out of it with a gap around them (a Mac that plays and records).
///
/// `magictrackpad.fill`, `magickeyboard.fill`, `galaxybuds4.pro`, `printer3d.fill` and `compose`
/// aren't SF Symbols: they're drawn here (see `drawn_symbol`), without badges. Nor is
/// `battery.number@72`, a battery with its charge written in it, nor `battery.number@72+bolt.fill`,
/// with a symbol after the number (see `numbered_battery`).
pub fn symbol(name: &str, size: f64, weight: Weight, color: Rgba, scale: f64) -> Option<Bitmap> {
    let key = Key::Symbol(name.to_string(), (size * 100.0) as u32, weight, color.key(), (scale * 100.0) as u32);
    cached(key, || {
        let _mtm = MainThreadMarker::new()?;
        let mut names = name.split('+');
        let base = names.next()?;
        if let Some(level) = base.strip_prefix("battery.number@").and_then(|l| l.parse().ok()) {
            return numbered_battery(level, names.next(), size, color, scale);
        }
        if let Some((u, w, h, draw)) = drawn_symbol(base, size, scale) {
            let ctx = bitmap_context(w, h, scale)?;
            draw(&ctx, u, weight);
            tint(&ctx, w, h, color);
            return finish(&ctx, w, h);
        }
        let image = symbol_image(base, size, weight)?;
        let badges: Vec<Retained<NSImage>> = {
            let names: Vec<&str> = names.collect();
            let badge_size = size * if names.len() > 1 { 0.57 } else { 0.7 };
            names.iter().filter_map(|b| symbol_image(b, badge_size, weight)).collect()
        };
        let NSSize { width, height } = image.size();
        if badges.is_empty() {
            return draw_tinted(&image, width.ceil(), height.ceil(), Some(color), scale);
        }
        // The badges' corner sticks out a little to the right and below the symbol
        let unit = size / 14.0;
        let (gap, out) = (1.2 * unit, 0.4 * unit);
        let sizes: Vec<NSSize> = badges.iter().map(|b| b.size()).collect();
        let badges_width = sizes.iter().map(|s| s.width).sum::<f64>() + gap * (sizes.len() - 1) as f64;
        // On glasses a badge would hide a lens: they go further right
        let right = if base == "eyeglasses" { badges_width * 0.6 } else { out };
        let w = (width + right).max(badges_width).ceil();
        let h = (height + out).max(sizes.iter().map(|s| s.height).fold(0.0, f64::max)).ceil();
        let ctx = bitmap_context(w, h, scale)?;
        let ns_ctx = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx, false);
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ns_ctx));
        image.drawInRect(NSRect::new(CGPoint::new(0.0, out), CGSize::new(width, height)));
        let mut x = w;
        let places: Vec<NSRect> = sizes
            .iter()
            .map(|s| {
                x -= s.width;
                let r = NSRect::new(CGPoint::new(x, 0.0), *s);
                x -= gap;
                r
            })
            .collect();
        // The gap: each badge, moved around itself, erases what's under it
        for (badge, r) in badges.iter().zip(&places) {
            for i in 0..16 {
                let a = i as f64 * std::f64::consts::PI / 8.0;
                let moved = NSRect::new(CGPoint::new(r.origin.x + gap * a.cos(), r.origin.y + gap * a.sin()), r.size);
                badge.drawInRect_fromRect_operation_fraction(moved, NSRect::ZERO, objc2_app_kit::NSCompositingOperation::DestinationOut, 1.0);
            }
        }
        for (badge, r) in badges.iter().zip(&places) {
            badge.drawInRect(*r);
        }
        NSGraphicsContext::restoreGraphicsState_class();
        tint(&ctx, w, h, color);
        finish(&ctx, w, h)
    })
}

/// Draws a symbol in black, with `u` its unit: a point of a symbol of 14 points.
type Draw = fn(&CGContext, f64, Weight);

/// The symbols SF Symbols doesn't have, drawn in the style of its `magicmouse.fill` and about as
/// big as a symbol of `size` points: Apple's Magic Trackpad, a pad with the Apple logo cut out low
/// as on the mouse, and Magic Keyboard, with its half-height function keys and the arrows as an
/// inverted T; Samsung's Galaxy Buds4 Pro, with their flat stems in front and the heads, fainter,
/// behind them; a 3D printer, a gantry on two legs, with the head on its rail over what it prints
/// on the bed; and the sign of the compose key, a ring with a bar that comes in from the left to
/// its middle (⎄ in Unicode, which no font draws readably at the size of the bar). On whole
/// pixels, so they stay sharp on a screen at 1x too: the unit is `size / 14` rounded to pixels, and
/// every key is a whole number of units (2 wide, 1 apart). Their unit, size and how to draw them.
fn drawn_symbol(name: &str, size: f64, scale: f64) -> Option<(f64, f64, f64, Draw)> {
    let u = (size / 14.0 * scale).round().max(1.0) / scale;
    match name {
        "magictrackpad.fill" => Some((u, 17.0 * u, 12.0 * u, magic_trackpad)),
        "magickeyboard.fill" => Some((u, 21.0 * u, 14.0 * u, magic_keyboard)),
        "galaxybuds4.pro" => Some((u, 17.0 * u, 13.0 * u, galaxy_buds)),
        "printer3d.fill" => Some((u, 16.0 * u, 15.0 * u, printer_3d)),
        "compose" => Some((u, 12.0 * u, 9.0 * u, compose_sign)),
        _ => None,
    }
}

/// The battery of the menu bar of macOS with its percentage: a body full up to `level` percent and
/// faint after it, with the number cut out of it and, if any, the symbol of its state (a bolt, a
/// plug) after the number, in a longer body. While the charge doesn't reach the number, a hole in
/// the faint part would hardly read, just when the battery is low: there the number is full, on a
/// fainter body. On whole pixels, in the units of `drawn_symbol`; the digits are the system font's,
/// as in SF Symbols, whatever the font of the bar.
fn numbered_battery(level: u32, badge: Option<&str>, size: f64, color: Rgba, scale: f64) -> Option<Bitmap> {
    let level = level.min(100);
    let px = |v: f64| (v * scale).round() / scale;
    let u = px(size / 14.0).max(1.0 / scale);
    // Three digits a little smaller, so 100 keeps some room around it
    let font_size = if level == 100 { 10.0 } else { 11.0 } * u;
    let spec = FontSpec::new("System", Weight::Bold, font_size);
    let number = line(&level.to_string(), &spec, Rgba(0.0, 0.0, 0.0, 1.0));
    let ink = unsafe { number.image_bounds(None) };
    let badge = badge.and_then(|b| symbol_image(b, 7.5 * u, Weight::Bold));
    let badge_size = badge.as_ref().map(|b| b.size());
    let after = badge_size.map_or(0.0, |s| u + s.width);

    // Two digits leave more room around them than 100: a symbol takes some of it
    let spare = if level == 100 || badge.is_none() { 0.0 } else { 4.0 * u };
    let (h, body) = (13.0 * u, 24.0 * u + px(after - spare));
    let w = body + 3.0 * u;
    let ctx = bitmap_context(w, h, scale)?;
    let filled = px(body * level as f64 / 100.0);
    let start = px((body - ink.size.width - after) / 2.0);
    let reached = filled > start;

    let part = |x0: f64, x1: f64, alpha: f64, shape: &dyn Fn()| {
        CGContext::save_g_state(Some(&ctx));
        CGContext::clip_to_rect(Some(&ctx), CGRect::new(CGPoint::new(x0, 0.0), CGSize::new((x1 - x0).max(0.0), h)));
        CGContext::set_fill_color_with_color(Some(&ctx), Some(&Rgba(0.0, 0.0, 0.0, alpha).cg()));
        shape();
        CGContext::fill_path(Some(&ctx));
        CGContext::restore_g_state(Some(&ctx));
    };
    let shell = || rounded(&ctx, 0.0, 0.0, body, h, 4.0 * u);
    let faint = if reached { 0.45 } else { 0.3 };
    part(0.0, filled, 1.0, &shell);
    part(filled, body, faint, &shell);
    // The tip, a unit apart from the body: the right half of an ellipse
    let tip = || CGContext::add_ellipse_in_rect(Some(&ctx), CGRect::new(CGPoint::new(body - u, 4.0 * u), CGSize::new(4.0 * u, 5.0 * u)));
    part(body + u, w, if level == 100 { 1.0 } else { faint }, &tip);

    CGContext::set_blend_mode(Some(&ctx), if reached { CGBlendMode::DestinationOut } else { CGBlendMode::Normal });
    let baseline = px((h - unsafe { font(&spec).cap_height() }) / 2.0);
    CGContext::set_text_position(Some(&ctx), start - ink.origin.x, baseline);
    unsafe { number.draw(&ctx) };
    if let (Some(badge), Some(s)) = (badge, badge_size) {
        let ns_ctx = NSGraphicsContext::graphicsContextWithCGContext_flipped(&ctx, false);
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ns_ctx));
        let place = NSRect::new(CGPoint::new(start + ink.size.width + u, (h - s.height) / 2.0), s);
        let operation = if reached { objc2_app_kit::NSCompositingOperation::DestinationOut } else { objc2_app_kit::NSCompositingOperation::SourceOver };
        badge.drawInRect_fromRect_operation_fraction(place, NSRect::ZERO, operation, 1.0);
        NSGraphicsContext::restoreGraphicsState_class();
    }
    tint(&ctx, w, h, color);
    finish(&ctx, w, h)
}

fn magic_trackpad(ctx: &CGContext, u: f64, weight: Weight) {
    rounded(ctx, 0.0, 0.0, 17.0 * u, 12.0 * u, 2.4 * u);
    CGContext::fill_path(Some(ctx));
    let Some(logo) = symbol_image("apple.logo", 4.2 * u, weight) else { return };
    let NSSize { width, height } = logo.size();
    let ns_ctx = NSGraphicsContext::graphicsContextWithCGContext_flipped(ctx, false);
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&ns_ctx));
    let place = NSRect::new(CGPoint::new(8.5 * u - width / 2.0, 3.7 * u - height / 2.0), CGSize::new(width, height));
    logo.drawInRect_fromRect_operation_fraction(place, NSRect::ZERO, objc2_app_kit::NSCompositingOperation::DestinationOut, 1.0);
    NSGraphicsContext::restoreGraphicsState_class();
}

/// The two tones tell the stems from the heads: at 14 pixels there's no room for the gap that SF
/// Symbols leaves between the parts of its earbuds.
fn galaxy_buds(ctx: &CGContext, u: f64, _: Weight) {
    // The right one, in units from the bottom of its inner edge; the left one is its mirror image
    for (edge, side) in [(9.5, 1.0), (7.5, -1.0)] {
        let path = CGMutablePath::new();
        let at = |x: f64, y: f64| ((edge + side * x) * u, y * u);
        let curve = |a: (f64, f64), b: (f64, f64), to: (f64, f64)| {
            let (a, b, to) = (at(a.0, a.1), at(b.0, b.1), at(to.0, to.1));
            unsafe { CGMutablePath::add_curve_to_point(Some(&path), ptr::null(), a.0, a.1, b.0, b.1, to.0, to.1) };
        };
        // The head: an egg leaning outwards, its tip down and out
        let top = at(3.1, 13.0);
        unsafe { CGMutablePath::move_to_point(Some(&path), ptr::null(), top.0, top.1) };
        curve((5.4, 13.0), (7.5, 11.2), (7.5, 9.0));
        curve((7.5, 7.2), (6.6, 5.7), (4.9, 5.7));
        curve((2.6, 5.7), (0.0, 7.7), (0.0, 9.8));
        curve((0.0, 11.6), (1.3, 13.0), (3.1, 13.0));
        CGContext::set_fill_color_with_color(Some(ctx), Some(&Rgba(0.0, 0.0, 0.0, 0.65).cg()));
        CGContext::add_path(Some(ctx), Some(&path));
        CGContext::fill_path(Some(ctx));
        // The stem, flat and three units wide, round at the bottom
        let x = edge + side * 3.0 - 1.5;
        CGContext::set_fill_color_with_color(Some(ctx), Some(&Rgba(0.0, 0.0, 0.0, 1.0).cg()));
        rounded(ctx, x * u, 0.0, 3.0 * u, 12.0 * u, 1.5 * u);
        CGContext::fill_path(Some(ctx));
        rounded(ctx, x * u, 6.0 * u, 3.0 * u, 6.0 * u, 0.8 * u);
        CGContext::fill_path(Some(ctx));
        // The microphone near its top, a hole
        CGContext::set_blend_mode(Some(ctx), CGBlendMode::Clear);
        rounded(ctx, (x + 1.0) * u, 10.0 * u, u, u, 0.5 * u);
        CGContext::fill_path(Some(ctx));
        CGContext::set_blend_mode(Some(ctx), CGBlendMode::Normal);
    }
}

fn compose_sign(ctx: &CGContext, u: f64, _: Weight) {
    // A ring 9 units across and 2 thick, 3 units from the left; the bar, a unit thick, from the
    // left edge through the ring's middle row to its middle
    CGContext::add_ellipse_in_rect(Some(ctx), CGRect::new(CGPoint::new(3.0 * u, 0.0), CGSize::new(9.0 * u, 9.0 * u)));
    CGContext::add_ellipse_in_rect(Some(ctx), CGRect::new(CGPoint::new(5.0 * u, 2.0 * u), CGSize::new(5.0 * u, 5.0 * u)));
    CGContext::eo_fill_path(Some(ctx));
    CGContext::fill_rect(Some(ctx), CGRect::new(CGPoint::new(0.0, 4.0 * u), CGSize::new(8.0 * u, u)));
}

fn printer_3d(ctx: &CGContext, u: f64, _: Weight) {
    // In units from the bottom left: x, y, width, height. The frame is 2 units thick, its top
    // corners cut by one; the rail runs across under the top, the bed above the legs, a unit
    // apart from what it holds so the print doesn't melt into it
    let parts: [(f64, f64, f64, f64); 9] = [
        (1.0, 14.0, 14.0, 1.0),  // the top, with its corners cut
        (0.0, 13.0, 16.0, 1.0),
        (0.0, 0.0, 2.0, 13.0),   // the sides, down to the legs
        (14.0, 0.0, 2.0, 13.0),
        (2.0, 10.0, 12.0, 1.0),  // the rail
        (6.0, 9.0, 4.0, 3.0),    // the head on it
        (7.0, 8.0, 2.0, 1.0),    // its nozzle
        (5.0, 4.0, 6.0, 2.0),    // the print
        (2.0, 2.0, 12.0, 1.0),   // the bed
    ];
    for (x, y, w, h) in parts {
        CGContext::fill_rect(Some(ctx), CGRect::new(CGPoint::new(x * u, y * u), CGSize::new(w * u, h * u)));
    }
}

fn magic_keyboard(ctx: &CGContext, u: f64, _: Weight) {
    rounded(ctx, 0.0, 0.0, 21.0 * u, 14.0 * u, 2.4 * u);
    CGContext::fill_path(Some(ctx));
    // The keys are holes, six columns: from the top the function keys, two rows, the bottom row
    CGContext::set_blend_mode(Some(ctx), CGBlendMode::Clear);
    let r = 0.5 * u;
    let x = |i: usize| (2.0 + 3.0 * i as f64) * u;
    for i in 0..6 {
        rounded(ctx, x(i), 11.0 * u, 2.0 * u, u, r);
        rounded(ctx, x(i), 8.0 * u, 2.0 * u, 2.0 * u, r);
        rounded(ctx, x(i), 5.0 * u, 2.0 * u, 2.0 * u, r);
    }
    rounded(ctx, x(0), 2.0 * u, 2.0 * u, 2.0 * u, r);
    rounded(ctx, x(1), 2.0 * u, 5.0 * u, 2.0 * u, r);
    // The arrows: ← and → low, ↑ and ↓ as one key between them
    rounded(ctx, x(3), 2.0 * u, 2.0 * u, u, r);
    rounded(ctx, x(4), 2.0 * u, 2.0 * u, 2.0 * u, r);
    rounded(ctx, x(5), 2.0 * u, 2.0 * u, u, r);
    CGContext::fill_path(Some(ctx));
    CGContext::set_blend_mode(Some(ctx), CGBlendMode::Normal);
}

/// Adds a rounded rectangle to the path of `ctx`; CoreGraphics takes radii up to half a side.
fn rounded(ctx: &CGContext, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let path = CGMutablePath::new();
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    unsafe { CGMutablePath::add_rounded_rect(Some(&path), ptr::null(), CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)), r, r) };
    CGContext::add_path(Some(ctx), Some(&path));
}

/// The icon of the app with `bundle_id` at `size` points square, as in the Dock.
pub fn app_icon(bundle_id: &str, size: f64, scale: f64) -> Option<Bitmap> {
    let key = Key::App(bundle_id.to_string(), (size * 100.0) as u32, (scale * 100.0) as u32);
    cached(key, || {
        let ws = NSWorkspace::sharedWorkspace();
        let url = ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
        let path = url.path()?;
        let image = ws.iconForFile(&path);
        draw_nsimage(&image, size, size, scale)
    })
}

/// An image file (PNG, PDF, SVG…) scaled to `w`×`h` points, or an image of an app,
/// `/Applications/Some.app#name` (one of its resources, as `NSBundle.imageForResource` finds it),
/// in `tint` if given. A height of 0 keeps the image's proportions at width `w`, and a width of 0
/// at height `h`.
pub fn image_file(path: &str, w: f64, h: f64, tint: Option<Rgba>, scale: f64) -> Option<Bitmap> {
    let key = Key::File(path.to_string(), (w * 100.0) as u32, (h * 100.0) as u32, tint.map(|t| t.key()), (scale * 100.0) as u32);
    cached(key, || {
        let image = match path.split_once(".app#") {
            Some((app, name)) => {
                let bundle = objc2_foundation::NSBundle::bundleWithPath(&NSString::from_str(&format!("{app}.app")))?;
                let image: Option<Retained<NSImage>> = unsafe { objc2::msg_send![&*bundle, imageForResource: &*NSString::from_str(name)] };
                image?
            }
            None => NSImage::initWithContentsOfFile(NSImage::alloc(), &NSString::from_str(path))?,
        };
        let NSSize { width, height } = image.size();
        let (w, h) = match (w, h) {
            (w, 0.0) if width > 0.0 => (w, (w * height / width).round()),
            (0.0, h) if height > 0.0 => ((h * width / height).round(), h),
            size => size,
        };
        draw_tinted(&image, w, h, tint, scale)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The alpha of every pixel, row by row from the top, and the width in pixels.
    fn alphas(b: &Bitmap, scale: f64) -> (Vec<u8>, usize) {
        let (w, h) = ((b.width * scale).ceil() as usize, (b.height * scale).ceil() as usize);
        let mut data = vec![0u8; w * h * 4];
        let space = CGColorSpace::new_device_rgb().unwrap();
        let info = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
        let ctx = unsafe { CGBitmapContextCreate(data.as_mut_ptr().cast(), w, h, 8, w * 4, Some(&space), info) }.unwrap();
        CGContext::draw_image(Some(&ctx), CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(w as f64, h as f64)), Some(&b.image));
        drop(ctx);
        (data.chunks(4).map(|p| p[3]).collect(), w)
    }

    #[test]
    fn writes_the_charge_in_the_battery() {
        let white = Rgba(1.0, 1.0, 1.0, 1.0);
        for scale in [1.0, 2.0] {
            let draw = |level| alphas(&numbered_battery(level, None, 14.0, white, scale).unwrap(), scale);
            // Always as long, whatever the number
            let widths: Vec<usize> = [5, 34, 80, 100].iter().map(|&l| draw(l).1).collect();
            assert!(widths.iter().all(|&w| w == (27.0 * scale) as usize), "{widths:?}");
            // The row over the digits: full up to the level, faint after it
            let (a, w) = draw(80);
            let row = &a[w..2 * w];
            let at = |x: f64| row[(x * scale) as usize];
            assert_eq!(at(17.0), 255);
            assert!((100..130).contains(&at(20.5)), "{}", at(20.5));
            // Cut out of the full part, and full on the faint one when the charge is low
            let middle = |level| {
                let (a, w) = draw(level);
                let y = (6.5 * scale) as usize;
                a[y * w..(y + 1) * w][(8.0 * scale) as usize..(16.0 * scale) as usize].to_vec()
            };
            assert!(middle(80).iter().any(|&a| a < 60));
            assert!(middle(5).iter().any(|&a| a > 200));
        }
    }

    #[test]
    fn draws_the_galaxy_buds() {
        for scale in [1.0, 2.0] {
            let (u, w, h, draw) = drawn_symbol("galaxybuds4.pro", 14.0, scale).unwrap();
            let ctx = bitmap_context(w, h, scale).unwrap();
            draw(&ctx, u, Weight::Semibold);
            let (a, width) = alphas(&finish(&ctx, w, h).unwrap(), scale);
            let at = |x: f64, y: f64| a[(y * scale) as usize * width + (x * scale) as usize];
            // From the top left: the head, fainter than the stem; the microphone in it; between the two
            assert!((150..180).contains(&at(1.5, 4.5)), "{}", at(1.5, 4.5));
            assert_eq!((at(4.5, 8.5), at(8.5, 4.5)), (255, 0));
            assert!(at(4.5, 2.5) < 90, "{}", at(4.5, 2.5));
            // One mirrors the other
            for row in a.chunks(width) {
                assert!(row.iter().zip(row.iter().rev()).all(|(l, r)| l.abs_diff(*r) <= 2), "{row:?}");
            }
        }
    }
}
