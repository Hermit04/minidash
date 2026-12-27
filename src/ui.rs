//! Responsive views. Everything is placed in design units, then scaled to real pixels.
use crate::{alert::Kind, gfx::{Card, Frame, Rgb}, settings::Settings, stats::{gb, rate, Stats}, win::*};
use std::{collections::VecDeque, ptr::null, time::Duration};

/// Ring start colour, then ring end colour (also used for labels and graphs).
type Pair = (Rgb, Rgb);

struct Theme { bg: Pair, card: Pair, edge: Rgb, track: Rgb, text: Rgb, muted: Rgb, warm: Rgb, hot: Rgb, cpu: Pair, gpu: Pair, ram: Pair, net: Pair,
    /// Flat fills of the Levels view, chosen so `text` stays readable on them.
    levels: [Rgb; 4], level_warm: Rgb, level_hot: Rgb,
}

const MIDNIGHT: Theme = Theme {
    bg: (Rgb(18, 27, 46), Rgb(6, 8, 14)), card: (Rgb(33, 43, 63), Rgb(18, 24, 37)), edge: Rgb(52, 65, 91), track: Rgb(47, 58, 81),
    text: Rgb(244, 247, 252), muted: Rgb(164, 177, 200), warm: Rgb(255, 184, 64), hot: Rgb(255, 82, 82),
    cpu: (Rgb(45, 112, 255), Rgb(84, 200, 255)), gpu: (Rgb(208, 58, 190), Rgb(255, 128, 214)),
    ram: (Rgb(126, 87, 255), Rgb(204, 146, 255)), net: (Rgb(20, 184, 140), Rgb(94, 234, 170)),
    levels: [Rgb(37, 102, 216), Rgb(135, 69, 201), Rgb(20, 128, 111), Rgb(74, 91, 115)], level_warm: Rgb(176, 98, 0), level_hot: Rgb(190, 40, 34),
};
/// In the same order as `settings::THEMES`.
const THEMES: [Theme; 3] = [
    MIDNIGHT,
    Theme { bg: (Rgb(0, 0, 0), Rgb(0, 0, 0)), card: (Rgb(18, 20, 25), Rgb(9, 10, 13)), edge: Rgb(42, 46, 55), track: Rgb(42, 46, 55), ..MIDNIGHT },
    Theme {
        bg: (Rgb(238, 242, 249), Rgb(213, 222, 236)), card: (Rgb(255, 255, 255), Rgb(246, 249, 253)), edge: Rgb(200, 210, 226), track: Rgb(214, 222, 235),
        text: Rgb(20, 28, 44), muted: Rgb(84, 98, 122), warm: Rgb(204, 112, 0), hot: Rgb(212, 38, 38),
        cpu: (Rgb(37, 99, 235), Rgb(12, 128, 208)), gpu: (Rgb(170, 36, 152), Rgb(208, 54, 164)),
        ram: (Rgb(98, 64, 220), Rgb(134, 82, 230)), net: (Rgb(8, 132, 98), Rgb(6, 146, 104)),
        levels: [Rgb(150, 193, 255), Rgb(219, 178, 245), Rgb(146, 220, 203), Rgb(186, 201, 222)], level_warm: Rgb(255, 196, 92), level_hot: Rgb(255, 150, 142),
    },
];

/// 0 = normal, 1 = warm, 2 = hot.
fn state(v: f64, warm: f64, hot: f64) -> usize { if v >= hot { 2 } else if v >= warm { 1 } else { 0 } }

impl Theme {
    /// Swaps a card's own colours for amber or red once a value passes its limits.
    fn heat(&self, v: f64, warm: f64, hot: f64, normal: Pair) -> Pair {
        match state(v, warm, hot) { 2 => (self.hot.mix(self.bg.1, 0.25), self.hot), 1 => (self.warm.mix(self.hot, 0.4), self.warm), _ => normal }
    }
}

/// Smallest design size of each layout: wide, or tall.
const WIDE: (f64, f64) = (800.0, 480.0);
const TALL: (f64, f64) = (480.0, 800.0);
const MARGIN: f64 = 16.0;
const GAP: f64 = 12.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout { pub scale: f64, pub tall: bool, pub w: f64, pub h: f64 }

impl Layout {
    /// Picks the layout that can be drawn largest; `w` and `h` become the screen size in design units.
    pub fn new(pw: i32, ph: i32) -> Layout {
        let (pw, ph) = (pw.max(1) as f64, ph.max(1) as f64);
        let fit = |(w, h): (f64, f64)| (pw / w).min(ph / h);
        let tall = fit(TALL) >= fit(WIDE);
        let scale = if tall { fit(TALL) } else { fit(WIDE) };
        Layout { scale, tall, w: pw / scale, h: ph / scale }
    }
}

pub struct Fonts { scale: f64, clock_size: f64, clock: H, mark: H, date: H, label: H, value: H, gauge: H, small: H, note: H, level: H, level_small: H }

impl Fonts {
    pub fn new(scale: f64, clock_size: f64) -> Fonts {
        let font = |size: f64, weight| unsafe {
            // 4 = grayscale antialiasing, which survives JPEG compression better than ClearType.
            CreateFontW(-((size * scale).round().max(1.0) as i32), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, wide("Bahnschrift").as_ptr())
        };
        Fonts {
            scale, clock_size,
            clock: font(clock_size, 400), mark: font(clock_size * 4.0 / 15.0, 400), date: font(28.0, 400), label: font(19.0, 600),
            value: font(50.0, 600), gauge: font(36.0, 600), small: font(19.0, 400), note: font(22.0, 400),
            level: font(88.0, 600), level_small: font(56.0, 600),
        }
    }
    /// Rebuilds the fonts when a size has changed, so text is always drawn at its real size.
    fn fit(&mut self, scale: f64, clock_size: f64) {
        if (self.scale, self.clock_size) != (scale, clock_size) { *self = Fonts::new(scale, clock_size); }
    }
}
impl Drop for Fonts {
    fn drop(&mut self) {
        for f in [self.clock, self.mark, self.date, self.label, self.value, self.gauge, self.small, self.note, self.level, self.level_small] { unsafe { DeleteObject(f); } }
    }
}

/// Values as currently shown, easing towards the latest sample.
#[derive(Default, Clone, Copy)]
pub struct Shown { cpu: f64, gpu: f64, ram: f64, net_max: f64, slide: f32 }

impl Shown {
    pub fn settled(s: &Stats) -> Shown {
        Shown {
            cpu: s.cpu, gpu: s.gpu.load.unwrap_or(0) as f64, ram: s.ram_percent(), slide: 1.0,
            // Scales to the busiest recent second, but never below 100 KB/s so idle noise stays low.
            net_max: s.net_hist.iter().cloned().fold(100.0 * 1024.0, f64::max),
        }
    }
    /// Moves on by `dt` seconds; `slide` is how far we are between two samples.
    pub fn advance(&mut self, s: &Stats, dt: f64, slide: f32) {
        let (to, k) = (Shown::settled(s), 1.0 - (-dt / 0.15).exp());
        for (v, t) in [(&mut self.cpu, to.cpu), (&mut self.gpu, to.gpu), (&mut self.ram, to.ram), (&mut self.net_max, to.net_max)] { *v += (t - *v) * k; }
        self.slide = slide.clamp(0.0, 1.0);
    }
}

/// Clock and date text, already formatted for the user's locale.
pub struct When { pub clock: String, pub mark: String, pub date: String, pub second: f32 }

impl When {
    /// `style` is an index into `settings::CLOCKS`.
    pub fn now(style: usize) -> When {
        let time = |fmt: Option<&str>, flags| {
            let (mut b, f) = ([0u16; 80], fmt.map(wide));
            unsafe { GetTimeFormatEx(null(), flags, null(), f.as_ref().map_or(null(), |f| f.as_ptr()), b.as_mut_ptr(), 80) };
            narrow(&b).trim().to_string()
        };
        let (mut d, mut t) = ([0u16; 80], [0u16; 8]); // SYSTEMTIME; fields 6 and 7 are seconds and milliseconds
        unsafe {
            GetDateFormatEx(null(), 2, null(), null(), d.as_mut_ptr(), 80, null());
            GetLocalTime(t.as_mut_ptr());
        }
        // 2 = no seconds, 4 = no AM/PM. If leaving AM/PM out changes nothing, Windows uses 24-hour time.
        let (clock, twelve) = match style {
            1 => (time(Some("h:mm"), 0), true),
            2 => (time(Some("HH:mm"), 0), false),
            _ => { let c = time(None, 2 | 4); let full = time(None, 2); (c.clone(), c != full) }
        };
        When { clock, mark: if twelve { time(Some("tt"), 0) } else { String::new() }, date: narrow(&d), second: t[6] as f32 + t[7] as f32 / 1000.0 }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum At { Left, Center, Right }

struct Canvas<'a> { to: &'a Frame, s: f64 }

impl Canvas<'_> {
    fn px(&self, v: f64) -> f32 { (v * self.s) as f32 }
    /// Rounded to whole pixels so straight edges stay crisp.
    fn snap(&self, v: f64) -> f32 { (v * self.s).round() as f32 }
    fn width(&self, f: H, s: &str) -> f64 {
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut p = POINT::default();
        unsafe { SelectObject(self.to.dc, f); GetTextExtentPoint32W(self.to.dc, t.as_ptr(), t.len() as i32, &mut p); }
        p.x as f64 / self.s
    }
    /// Draws text on a baseline and returns its width. `room` is the space it must stay within.
    fn text(&self, f: H, c: Rgb, x: f64, y: f64, at: At, room: f64, s: &str) -> f64 {
        let t: Vec<u16> = s.encode_utf16().collect();
        let w = self.width(f, s);
        unsafe {
            let dc = self.to.dc;
            SetBkMode(dc, 1);
            SetTextColor(dc, c.gdi());
            SetTextAlign(dc, 24 | match at { At::Left => 0, At::Center => 6, At::Right => 2 });
            TextOutW(dc, self.snap(x) as i32, self.snap(y) as i32, t.as_ptr(), t.len() as i32);
        }
        #[cfg(test)]
        assert!(w <= room, "{s:?} is {w:.0} wide, room {room:.0}, scale {:.2}", self.s);
        let _ = room;
        w
    }
    fn track(&self, x: f64, y: f64, w: f64, h: f64, c: Rgb) { self.to.bar_track(self.snap(x), self.snap(y), self.snap(w), self.snap(h).max(2.0), c); }
    fn bar(&self, x: f64, y: f64, w: f64, h: f64, frac: f64, c: Pair) { self.to.bar(self.snap(x), self.snap(y), self.snap(w), self.snap(h).max(2.0), frac as f32, c.0, c.1); }
}

fn size(b: u64) -> String {
    if gb(b) < 999.5 { format!("{:.0} GB", gb(b)) } else { format!("{:.1} TB", gb(b) / 1024.0) }
}

enum Face { Ring(Option<f64>), Number(String, &'static str) }
struct Tile<'a> { name: &'a str, state: usize, color: Pair, face: Face, note: String, extra: String, hist: &'a VecDeque<f64>, max: f64 }

/// Equal cards in a grid that fills the space below `top`.
struct Cards { cols: usize, top: f64, w: f64, h: f64 }

impl Cards {
    fn new(lay: &Layout, top: f64, cols: usize) -> Cards {
        let rows = 4 / cols;
        let w = (lay.w - 2.0 * MARGIN - GAP * (cols - 1) as f64) / cols as f64;
        Cards { cols, top, w, h: (lay.h - top - MARGIN - GAP * (rows - 1) as f64) / rows as f64 }
    }
    fn at(&self, i: usize, c: &Canvas) -> (f64, f64, Card) {
        let x = MARGIN + (i % self.cols) as f64 * (self.w + GAP);
        let y = self.top + (i / self.cols) as f64 * (self.h + GAP);
        let (l, u) = (c.snap(x), c.snap(y));
        (x, y, Card { x: l, y: u, w: c.snap(x + self.w) - l, h: c.snap(y + self.h) - u, r: c.px(16.0) })
    }
}

/// Everything a view needs to draw itself.
struct Scene<'a> {
    c: Canvas<'a>, lay: Layout, f: &'a Fonts, t: &'a Theme, when: &'a When, now: &'a Shown, tiles: [Tile<'a>; 4],
    free: String, total: String, used: f64, disk: Pair, key: String,
}

/// Draws the chosen view, filling the frame.
pub fn draw(to: &Frame, f: &mut Fonts, set: &Settings, when: &When, s: &Stats, now: &Shown) {
    let lay = Layout::new(to.w, to.h);
    f.fit(lay.scale, match (set.view, lay.tall) { (0, _) => 96.0, (2, false) => 270.0, (2, true) => 160.0, _ => 150.0 });
    let t = &THEMES[set.theme];

    let vram = s.gpu.vram_mb.map(|v| format!("{:.1} GB", v as f64 / 1024.0));
    let temp = s.gpu.temp.map(|t| format!("{t}°C"));
    let gpu_note = match (&temp, vram) {
        (Some(t), Some(v)) => format!("{t}  ·  {v}"),
        (Some(t), None) => t.clone(),
        (None, Some(v)) => format!("{v} used"),
        _ => "no sensor data".into(),
    };
    let ((down, du), (up, uu)) = (rate(s.down), rate(s.up));
    let tiles = [
        Tile { name: "CPU", state: state(s.cpu, 75.0, 90.0), color: t.heat(s.cpu, 75.0, 90.0, t.cpu), face: Face::Ring(Some(now.cpu)), note: "in use".into(), extra: String::new(), hist: &s.cpu_hist, max: 100.0 },
        // Full GPU load is normal in games, so its colour follows temperature instead.
        Tile { name: "GPU", state: state(s.gpu.temp.unwrap_or(0) as f64, 80.0, 90.0), color: t.heat(s.gpu.temp.unwrap_or(0) as f64, 80.0, 90.0, t.gpu), face: Face::Ring(s.gpu.load.map(|_| now.gpu)), note: gpu_note, extra: temp.unwrap_or_default(), hist: &s.gpu_hist, max: 100.0 },
        Tile { name: "RAM", state: state(s.ram_percent(), 80.0, 92.0), color: t.heat(s.ram_percent(), 80.0, 92.0, t.ram), face: Face::Ring(Some(now.ram)), note: format!("{:.1} of {:.0} GB", gb(s.ram_used), gb(s.ram_total)), extra: String::new(), hist: &s.ram_hist, max: 100.0 },
        Tile {
            name: "DOWNLOAD", state: 0, color: t.net, extra: String::new(),
            face: if s.online { Face::Number(down, du) } else { Face::Number("–".into(), "offline") },
            note: if s.online { format!("{up} {uu} up") } else { String::new() },
            hist: &s.net_hist, max: now.net_max,
        },
    ];

    let used = (s.disk_percent() * 10.0).round() / 10.0;
    let (free, total) = (size(s.disk_free), size(s.disk_total));
    // The still parts of a view are redrawn only when something in this key changes.
    let key = format!("{}|{}|{}|{}|{}|{free}|{total}|{used}|{:?}", set.view, set.theme, when.clock, when.mark, when.date, tiles.each_ref().map(|t| t.color));
    let scene = Scene { c: Canvas { to, s: lay.scale }, lay, f, t, when, now, tiles, free, total, used, disk: t.heat(used, 85.0, 95.0, t.net), key };
    match set.view { 0 => scene.levels(), 2 => scene.clock(), 3 => scene.graphs(), _ => scene.dashboard() }
}

fn lasted(d: Duration) -> String {
    match d.as_secs() { s @ 0..=59 => format!("{s} s"), s @ 60..=3599 => format!("{} min", s / 60), s => format!("{} h", s / 3600) }
}

/// Fills the whole screen with one problem.
pub fn draw_alert(to: &Frame, f: &mut Fonts, when: &When, s: &Stats, kind: Kind, d: Duration) {
    const RED: Rgb = Rgb(179, 38, 30);
    const WHITE: Rgb = Rgb(255, 255, 255);
    const SOFT: Rgb = Rgb(255, 222, 218);
    let lay = Layout::new(to.w, to.h);
    f.fit(lay.scale, if lay.tall { 196.0 } else { 270.0 });
    let c = Canvas { to, s: lay.scale };
    let limit = kind.limits().0;
    let (title, big, first, second) = match kind {
        Kind::Gpu => ("GPU is hot", format!("{}°", s.gpu.temp.unwrap_or(0)), format!("Load {}%", s.gpu.load.unwrap_or(0)), format!("Over {limit:.0}°C for {}", lasted(d))),
        Kind::Ram => ("Memory is almost full", format!("{:.0}%", s.ram_percent()), format!("{:.1} of {:.0} GB in use", gb(s.ram_used), gb(s.ram_total)), format!("Over {limit:.0}% for {}", lasted(d))),
        Kind::Disk => ("Disk C: is almost full", format!("{:.0}%", s.disk_percent()), format!("{} free of {}", size(s.disk_free), size(s.disk_total)), "Free up some space".into()),
    };
    let right = lay.w - 32.0;
    let clock = format!("{} {}", when.clock, when.mark);
    to.still(&format!("alert|{title}|{big}|{first}|{second}|{clock}"), || {
        to.backdrop(RED, RED);
        c.text(f.gauge, WHITE, 32.0, 62.0, At::Left, right - 32.0 - if lay.tall { 0.0 } else { 170.0 }, title);
        // The number sits midway between the title and the details.
        let (low, tall) = (lay.h - 112.0, f.clock_size * 0.7);
        c.text(f.clock, WHITE, 24.0, (80.0 + low + tall) / 2.0 - 8.0, At::Left, right - 24.0, &big);
        c.text(f.date, WHITE, 32.0, lay.h - 72.0, At::Left, right - 32.0, &first);
        c.text(f.date, WHITE, 32.0, lay.h - 34.0, At::Left, right - 32.0 - 142.0, &second);
        c.text(f.date, WHITE, right, if lay.tall { lay.h - 72.0 } else { 62.0 }, At::Right, 160.0, clock.trim());
        c.text(f.small, SOFT, right, lay.h - 34.0, At::Right, 142.0, "Click to dismiss");
    });
}

impl Scene<'_> {
    /// Background and empty cards.
    fn base(&self, cards: &Cards) {
        self.c.to.backdrop(self.t.bg.0, self.t.bg.1);
        for i in 0..4 { self.c.to.card(cards.at(i, &self.c).2, self.t.card.0, self.t.card.1, self.t.edge, self.c.px(1.0).max(1.0)); }
    }
    fn graph(&self, card: Card, top: f64, t: &Tile) {
        let c = &self.c;
        c.to.graph(card, c.snap(top), c.px(2.0).max(1.0), c.px(2.0).max(1.2), t.color.1, t.hist, t.max, self.now.slide);
    }
    /// A line that fills once a minute.
    fn minute(&self, y: f64) { self.c.bar(24.0, y, self.lay.w - 48.0, 4.0, self.when.second as f64 / 60.0, self.t.cpu); }

    /// Full-height columns (or bands on tall screens), each filled to its current value.
    fn levels(&self) {
        let Scene { c, lay, f, t, when, .. } = self;
        let right = lay.w - 24.0;
        let top = if lay.tall { 156.0 } else { 120.0 };
        let place = |i: usize| {
            let (cols, rows) = if lay.tall { (1, 4) } else { (4, 1) };
            let (w, h) = (lay.w / cols as f64, (lay.h - top) / rows as f64);
            let (x, y) = ((i % cols) as f64 * w, top + (i / cols) as f64 * h);
            // One pixel of background separates neighbours.
            let (l, u) = (c.snap(x), c.snap(y));
            (x, y, w, h, Card { x: l, y: u, w: c.snap(x + w) - l - if lay.tall { 0.0 } else { 1.0 }, h: c.snap(y + h) - u - if lay.tall { 1.0 } else { 0.0 }, r: 0.0 })
        };
        c.to.still(&self.key, || {
            c.to.backdrop(t.bg.0, t.bg.1);
            for i in 0..4 { c.to.card(place(i).4, t.card.1, t.card.1, t.card.1, 0.0); }
            let w = c.text(f.clock, t.text, 22.0, 90.0, At::Left, 260.0, &when.clock);
            let m = c.text(f.mark, t.muted, 32.0 + w, 90.0, At::Left, 70.0, &when.mark);
            let after = 52.0 + w + m;
            let color = if self.disk == t.net { t.muted } else { self.disk.1 };
            if lay.tall {
                c.text(f.note, color, right, 90.0, At::Right, right - after, &format!("{} free", self.free));
                c.text(f.date, t.text, 24.0, 134.0, At::Left, right - 24.0, &when.date);
            } else {
                c.text(f.date, t.text, right, 50.0, At::Right, right - after, &when.date);
                c.text(f.note, color, right, 86.0, At::Right, right - after, &format!("Disk C: {} free", self.free));
            }
            c.track(0.0, top - 5.0, lay.w, 4.0, t.track);
        });
        c.bar(0.0, top - 5.0, lay.w, 4.0, self.when.second as f64 / 60.0, t.cpu);
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y, w, h, area) = place(i);
            let fill = match tile.state { 0 => t.levels[i], 1 => t.level_warm, _ => t.level_hot };
            // The busiest download stays a little below the top, so its shape is visible.
            let max = if matches!(tile.face, Face::Number(..)) { tile.max * 1.25 } else { tile.max };
            c.to.level(area, c.px(2.0).max(1.0), fill, tile.hist, max, self.now.slide);
            let font = if matches!(tile.face, Face::Number(..)) { f.level_small } else { f.level };
            c.text(f.date, t.text, x + 18.0, y + 36.0, At::Left, w - 30.0, tile.name);
            if lay.tall {
                c.text(f.note, t.text, x + 18.0, y + h - 22.0, At::Left, 190.0, &tile.note);
                self.reading(tile, font, t.text, right, y + h - 22.0, At::Right, w - 240.0);
            } else {
                self.reading(tile, font, t.text, x + 16.0, y + h - 56.0, At::Left, w - 22.0);
                c.text(f.note, t.text, x + 18.0, y + h - 22.0, At::Left, w - 24.0, &tile.note);
            }
        }
    }

    /// Clock and disk on top, ring gauges with short graphs below.
    fn dashboard(&self) {
        let Scene { c, lay, f, t, when, .. } = self;
        let right = lay.w - 24.0;
        let cards = if lay.tall { Cards::new(lay, 262.0, 2) } else { Cards::new(lay, 210.0, 4) };
        let ring = |x: f64, y: f64| (c.px(x + cards.w / 2.0), c.px(y + 94.0), c.px(50.0), c.px(11.0));
        c.to.still(&self.key, || {
            self.base(&cards);
            c.track(24.0, 191.0, right - 24.0, 4.0, t.track);
            let room = if lay.tall { right - 24.0 } else { right - 224.0 };
            let w = c.text(f.clock, t.text, 20.0, 132.0, At::Left, room, &when.clock);
            c.text(f.mark, t.cpu.1, 34.0 + w, 132.0, At::Left, room - w - 10.0, &when.mark);
            c.text(f.date, t.muted, 24.0, 174.0, At::Left, room, &when.date);
            let of = format!("free of {}", self.total);
            if lay.tall {
                let a = c.text(f.label, t.muted, 24.0, 230.0, At::Left, 100.0, "DISK C:");
                let b = c.text(f.date, t.text, 34.0 + a, 230.0, At::Left, 130.0, &self.free);
                c.text(f.small, t.muted, 42.0 + a + b, 230.0, At::Left, right - 42.0 - a - b, &of);
                c.track(24.0, 240.0, right - 24.0, 8.0, t.track);
                c.bar(24.0, 240.0, right - 24.0, 8.0, self.used / 100.0, self.disk);
            } else {
                c.text(f.label, t.muted, right, 42.0, At::Right, 180.0, "DISK C:");
                c.text(f.value, t.text, right, 88.0, At::Right, 180.0, &self.free);
                c.text(f.small, t.muted, right, 113.0, At::Right, 180.0, &of);
                c.track(right - 176.0, 126.0, 176.0, 8.0, t.track);
                c.bar(right - 176.0, 126.0, 176.0, 8.0, self.used / 100.0, self.disk);
            }
            for (i, tile) in self.tiles.iter().enumerate() {
                let (x, y, _) = cards.at(i, c);
                c.text(f.label, tile.color.1, x + 14.0, y + 28.0, At::Left, cards.w - 16.0, tile.name);
                if i < 3 { let (cx, cy, r, w) = ring(x, y); c.to.ring_track(cx, cy, r, w, t.track); }
            }
        });
        self.minute(191.0);
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y, card) = cards.at(i, c);
            let (mid, room) = (x + cards.w / 2.0, cards.w - 16.0);
            self.graph(card, y + 176.0, tile);
            match &tile.face {
                Face::Ring(v) => {
                    let (cx, cy, r, w) = ring(x, y);
                    c.to.ring(cx, cy, r, w, v.unwrap_or(0.0) as f32 / 100.0, tile.color.0, tile.color.1);
                    c.text(f.gauge, t.text, mid, y + 107.0, At::Center, 88.0, &v.map_or("–".into(), |v| format!("{v:.0}%")));
                }
                Face::Number(v, unit) => {
                    c.text(f.value, t.text, mid, y + 102.0, At::Center, room, v);
                    c.text(f.small, t.muted, mid, y + 126.0, At::Center, room, unit);
                }
            }
            c.text(f.small, t.muted, mid, y + 163.0, At::Center, room, &tile.note);
        }
    }

    /// Value and unit on one baseline, starting at `x` or ending there.
    fn reading(&self, tile: &Tile, font: H, unit_color: Rgb, x: f64, y: f64, at: At, room: f64) {
        let (c, f, t) = (&self.c, self.f, self.t);
        let (v, unit) = match &tile.face {
            Face::Ring(v) => (v.map_or("–".into(), |v| format!("{v:.0}")), if v.is_some() { "%" } else { "" }),
            Face::Number(v, unit) => (v.clone(), *unit),
        };
        let (vw, uw) = (c.width(font, &v), c.width(f.small, unit));
        let x = if at == At::Right { x - vw - 6.0 - uw } else { x };
        c.text(font, t.text, x, y, At::Left, room - 6.0 - uw, &v);
        c.text(f.small, unit_color, x + vw + 6.0, y, At::Left, room, unit);
    }

    /// A clock to read from across the room, with one small card per reading.
    fn clock(&self) {
        let Scene { c, lay, f, t, when, .. } = self;
        let strip = if lay.tall { 2.0 * 104.0 + GAP } else { 104.0 };
        let cards = Cards::new(lay, lay.h - MARGIN - strip, if lay.tall { 2 } else { 4 });
        // Centres the clock, date and line in the space above the cards.
        let big = f.clock_size * 0.7;
        let y = (cards.top - (big + 88.0)) / 2.0 + big;
        c.to.still(&self.key, || {
            self.base(&cards);
            let (w, m, room) = (c.width(f.clock, &when.clock), c.width(f.mark, &when.mark), lay.w - 40.0);
            let gap = if when.mark.is_empty() { 0.0 } else { 14.0 };
            let x = (lay.w - w - gap - m) / 2.0;
            c.text(f.clock, t.text, x, y, At::Left, room - gap - m, &when.clock);
            c.text(f.mark, t.cpu.1, x + w + gap, y, At::Left, room, &when.mark);
            c.text(f.date, t.muted, lay.w / 2.0, y + 50.0, At::Center, room, &when.date);
            c.track(24.0, y + 74.0, lay.w - 48.0, 4.0, t.track);
            for (i, tile) in self.tiles.iter().enumerate() {
                let (x, y, _) = cards.at(i, c);
                c.text(f.label, tile.color.1, x + 14.0, y + 28.0, At::Left, cards.w - 28.0, tile.name);
                c.track(x + 14.0, y + 82.0, cards.w - 28.0, 7.0, t.track);
            }
        });
        self.minute(y + 74.0);
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y, _) = cards.at(i, c);
            c.text(f.small, t.muted, x + cards.w - 14.0, y + 28.0, At::Right, 80.0, &tile.extra);
            self.reading(tile, f.gauge, t.muted, x + 14.0, y + 69.0, At::Left, cards.w - 28.0);
            let v = match tile.face { Face::Ring(v) => v.unwrap_or(0.0), Face::Number(..) => tile.hist.back().copied().unwrap_or(0.0) };
            c.bar(x + 14.0, y + 82.0, cards.w - 28.0, 7.0, v / tile.max, tile.color);
        }
    }

    /// Four large history graphs under a slim header.
    fn graphs(&self) {
        let Scene { c, lay, f, t, when, .. } = self;
        let right = lay.w - 24.0;
        let cards = if lay.tall { Cards::new(lay, 118.0, 1) } else { Cards::new(lay, 82.0, 2) };
        c.to.still(&self.key, || {
            self.base(&cards);
            let w = c.text(f.value, t.text, 24.0, 52.0, At::Left, 180.0, &when.clock);
            let m = c.text(f.date, t.cpu.1, 32.0 + w, 52.0, At::Left, 60.0, &when.mark);
            let after = 48.0 + w + m;
            let free = c.text(f.small, t.muted, right, 52.0, At::Right, 130.0, &format!("{} free", self.free));
            if lay.tall { c.text(f.date, t.muted, 24.0, 90.0, At::Left, right - 24.0, &when.date); }
            else { c.text(f.date, t.muted, after, 52.0, At::Left, right - free - 10.0 - after, &when.date); }
            c.track(24.0, cards.top - 16.0, right - 24.0, 4.0, t.track);
            for (i, tile) in self.tiles.iter().enumerate() {
                let (x, y, _) = cards.at(i, c);
                c.text(f.label, tile.color.1, x + 16.0, y + 30.0, At::Left, 130.0, tile.name);
            }
        });
        self.minute(cards.top - 16.0);
        for (i, tile) in self.tiles.iter().enumerate() {
            let (x, y, card) = cards.at(i, c);
            self.graph(card, y + 72.0, tile);
            c.text(f.small, t.muted, x + 16.0, y + 56.0, At::Left, 160.0, &tile.note);
            self.reading(tile, f.value, t.muted, x + cards.w - 16.0, y + 54.0, At::Right, cards.w - 190.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::Reading;

    /// Renders off-screen to target/renders/<name>.bmp. Overflowing text fails in `Canvas::text`.
    fn render(name: &str, w: i32, h: i32, when: &When, s: &Stats) { show(name, w, h, 0, 0, when, s); }
    fn show(name: &str, w: i32, h: i32, view: usize, theme: usize, when: &When, s: &Stats) {
        let to = Frame::new(w, h).unwrap();
        draw(&to, &mut Fonts::new(1.0, 150.0), &Settings { view, theme, ..Default::default() }, when, s, &Shown::settled(s));
        std::fs::create_dir_all("target/renders").unwrap();
        to.save(&format!("target/renders/{name}.bmp"));
    }
    fn wave(k: f64) -> VecDeque<f64> { (0..700).map(|i| 50.0 + 45.0 * (i as f64 / k).sin()).collect() }
    fn worst() -> (When, Stats) {
        let g = 1u64 << 30;
        let s = Stats {
            cpu: 100.0, ram_used: 127 * g + g / 2, ram_total: 128 * g, disk_free: 888 * g, disk_total: 998 * g,
            down: 88.8 * 1048576.0, up: 88.8 * 1048576.0, online: true,
            gpu: Reading { load: Some(100), temp: Some(108), vram_mb: Some(23900) },
            cpu_hist: wave(9.0), gpu_hist: wave(15.0), ram_hist: wave(40.0), net_hist: wave(6.0).iter().map(|v| v * 1e6).collect(),
            ..Default::default()
        };
        (When { clock: "10:08".into(), mark: "PM".into(), date: "Wednesday, September 30, 2026".into(), second: 40.0 }, s)
    }

    #[test]
    fn typical_and_warm_states_render() {
        let (when, mut s) = worst();
        let g = 1u64 << 30;
        (s.cpu, s.ram_used, s.ram_total, s.disk_free) = (34.0, 14 * g, 30 * g, 327 * g);
        s.gpu = Reading { load: Some(62), temp: Some(58), vram_mb: Some(3200) };
        for (w, h) in [(800, 480), (1024, 600), (480, 320), (1920, 480), (1280, 400), (540, 960), (320, 480), (480, 480), (1280, 720)] {
            render(&format!("typical-{w}x{h}"), w, h, &when, &s);
        }
        (s.cpu, s.disk_free, s.ram_used) = (82.0, 100 * g, 25 * g);
        s.gpu.temp = Some(91);
        render("warm-800x480", 800, 480, &when, &s);
        (s.online, s.gpu) = (false, Reading::default());
        render("missing-800x480", 800, 480, &when, &s);
        render("first-second", 800, 480, &when, &Stats::default());
    }
    #[test]
    fn worst_case_text_fits_common_screens() {
        let (when, s) = worst();
        for (w, h) in [(320, 240), (480, 320), (800, 480), (960, 540), (1024, 600), (1280, 800), (1920, 1080), (1920, 480),
                       (1280, 400), (320, 480), (480, 800), (540, 960), (600, 1024), (1280, 720), (480, 480), (720, 720), (480, 1920)] {
            render(&format!("{w}x{h}"), w, h, &when, &s);
        }
    }
    /// One test per view, so they run at the same time.
    fn sweep(view: usize) {
        let (when, s) = worst();
        for w in (320..=1920).step_by(160) { for h in (240..=1080).step_by(120) { show(&format!("sweep-{view}"), w, h, view, 0, &when, &s); } }
    }
    #[test]
    fn levels_fit_a_sweep_of_sizes() { sweep(0); }
    #[test]
    fn dashboard_fits_a_sweep_of_sizes() { sweep(1); }
    #[test]
    fn clock_fits_a_sweep_of_sizes() { sweep(2); }
    #[test]
    fn graphs_fit_a_sweep_of_sizes() { sweep(3); }
    #[test]
    fn every_view_and_theme_renders() {
        let (when, mut s) = worst();
        let g = 1u64 << 30;
        (s.cpu, s.ram_used, s.ram_total, s.disk_free, s.disk_total) = (34.0, 14 * g, 30 * g, 327 * g, 446 * g);
        s.gpu = Reading { load: Some(62), temp: Some(58), vram_mb: Some(3200) };
        // Gentle, believable history that ends at the current value.
        let drift = |end: f64, by: f64| (0..700).map(|i| { let t = (699 - i) as f64; end + by * (t * 0.11).sin() * (1.0 + (t * 0.037).cos()) }).collect::<VecDeque<f64>>();
        s.down = 8.4 * 1048576.0;
        s.up = 0.6 * 1048576.0;
        (s.cpu_hist, s.gpu_hist, s.ram_hist, s.net_hist) = (drift(34.0, 6.0), drift(62.0, 9.0), drift(47.0, 0.8), drift(s.down, 2.4e6));
        assert_eq!((THEMES.len(), 4), (crate::settings::THEMES.len(), crate::settings::VIEWS.len()));
        for view in 0..4 { for theme in 0..3 { for (w, h) in [(800, 480), (480, 800), (1920, 480)] { show(&format!("v{view}t{theme}-{w}x{h}"), w, h, view, theme, &when, &s); } } }
    }
    #[test]
    fn alerts_fit_every_size() {
        let (when, s) = worst();
        for (k, name) in [(Kind::Gpu, "gpu"), (Kind::Ram, "ram"), (Kind::Disk, "disk")] {
            for (w, h) in [(320, 240), (480, 320), (800, 480), (1024, 600), (1920, 1080), (1920, 480), (320, 480), (480, 480), (480, 800), (480, 1920)] {
                let to = Frame::new(w, h).unwrap();
                draw_alert(&to, &mut Fonts::new(1.0, 150.0), &when, &s, k, Duration::from_secs(59 * 60));
                std::fs::create_dir_all("target/renders").unwrap();
                to.save(&format!("target/renders/alert-{name}-{w}x{h}.bmp"));
            }
        }
    }
    #[test]
    fn clock_styles_differ() {
        assert!(!When::now(1).mark.is_empty() || When::now(0).mark.is_empty());
        assert!(When::now(2).mark.is_empty() && When::now(2).clock.len() == 5);
    }
    #[test]
    fn layout_follows_shape() {
        assert_eq!(Layout::new(800, 480), Layout { scale: 1.0, tall: false, w: 800.0, h: 480.0 });
        assert!(Layout::new(540, 960).tall);
        assert!(!Layout::new(1920, 1080).tall);
    }
    #[test]
    fn values_ease_to_the_latest_sample() {
        let (_, s) = worst();
        let mut v = Shown::default();
        v.advance(&s, 0.033, 0.5);
        assert!(v.cpu > 0.0 && v.cpu < s.cpu);
        for _ in 0..60 { v.advance(&s, 0.033, 0.5); }
        assert!((v.cpu - s.cpu).abs() < 0.1 && (v.ram - s.ram_percent()).abs() < 0.1);
    }
    /// The cached background must not change the picture.
    #[test]
    fn repeated_frames_are_identical() {
        let (when, s) = worst();
        let (to, mut f) = (Frame::new(800, 480).unwrap(), Fonts::new(1.0, 150.0));
        let mut shot = |name: &str| { draw(&to, &mut f, &Settings::default(), &when, &s, &Shown::settled(&s)); to.save(name); std::fs::read(name).unwrap() };
        std::fs::create_dir_all("target/renders").unwrap();
        assert!(shot("target/renders/first.bmp") == shot("target/renders/again.bmp"));
    }
    #[test]
    fn colours_change_at_limits() {
        assert_eq!(MIDNIGHT.heat(74.9, 75.0, 90.0, MIDNIGHT.cpu), MIDNIGHT.cpu);
        assert_eq!(MIDNIGHT.heat(75.0, 75.0, 90.0, MIDNIGHT.cpu).1, MIDNIGHT.warm);
        assert_eq!(MIDNIGHT.heat(90.0, 75.0, 90.0, MIDNIGHT.cpu).1, MIDNIGHT.hot);
    }
}
