//! Small anti-aliased software renderer: gradients, rounded cards, ring gauges and area graphs.
use crate::win::*;
use std::{cell::RefCell, collections::VecDeque};

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Colour in the form GDI text calls expect.
    pub const fn gdi(self) -> u32 { self.0 as u32 | (self.1 as u32) << 8 | (self.2 as u32) << 16 }
    pub fn mix(self, o: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        let f = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t + 0.5) as u8;
        Rgb(f(self.0, o.0), f(self.1, o.1), f(self.2, o.2))
    }
}

/// Lets the benchmark compare drawing with and without the saved background.
#[cfg(test)]
pub static NO_CACHE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Off-screen bitmap that both GDI text and the renderer below can draw on.
pub struct Frame { pub dc: H, pub w: i32, pub h: i32, bmp: H, old: H, px: RefCell<&'static mut [u32]>, still: RefCell<Option<(String, Vec<u32>)>> }

/// Card outline in pixels, also used to clip graphs to the rounded corners.
#[derive(Clone, Copy)]
pub struct Card { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub r: f32 }

impl Card {
    /// Signed distance from a point to the outline; negative inside.
    fn dist(&self, px: f32, py: f32) -> f32 {
        let qx = (px - self.x - self.w / 2.0).abs() - self.w / 2.0 + self.r;
        let qy = (py - self.y - self.h / 2.0).abs() - self.h / 2.0 + self.r;
        // Only the corners need the square root.
        if qx <= 0.0 || qy <= 0.0 { return qx.max(qy) - self.r; }
        (qx * qx + qy * qy).sqrt() - self.r
    }
}

impl Frame {
    pub fn new(w: i32, h: i32) -> Option<Frame> {
        unsafe {
            let head = [40, w, -h, 1 | 32 << 16, 0, w * h * 4, 0, 0, 0, 0];
            let (dc, mut bits) = (CreateCompatibleDC(0), std::ptr::null_mut());
            let bmp = CreateDIBSection(dc, &head, 0, &mut bits, 0, 0);
            if bmp == 0 || bits.is_null() { DeleteDC(dc); return None; }
            let old = SelectObject(dc, bmp);
            // The slice lives exactly as long as the bitmap, which Drop releases.
            Some(Frame { dc, w, h, bmp, old, px: RefCell::new(std::slice::from_raw_parts_mut(bits, (w * h) as usize)), still: RefCell::new(None) })
        }
    }

    /// Paints the background once, then restores it from a copy until `key` changes.
    pub fn still(&self, key: &str, paint: impl FnOnce()) {
        #[cfg(test)]
        if NO_CACHE.load(std::sync::atomic::Ordering::Relaxed) { return paint(); }
        unsafe { GdiFlush(); }
        if let Some((k, s)) = &*self.still.borrow() {
            if k == key { self.px.borrow_mut().copy_from_slice(s); return; }
        }
        paint();
        unsafe { GdiFlush(); }
        // Reuses the old copy's memory, so there is never more than one.
        let mut copy = self.still.take().map_or(Vec::new(), |(_, v)| v);
        copy.clear();
        copy.extend_from_slice(&self.px.borrow());
        *self.still.borrow_mut() = Some((key.to_string(), copy));
    }

    /// Runs `f` for each pixel centre in a box; it returns a colour and its opacity.
    fn shade(&self, x0: f32, y0: f32, x1: f32, y1: f32, mut f: impl FnMut(f32, f32) -> (Rgb, f32)) {
        unsafe { GdiFlush(); }
        let mut px = self.px.borrow_mut();
        let (l, r) = ((x0.floor() as i32).max(0), (x1.ceil() as i32).min(self.w));
        for y in (y0.floor() as i32).max(0)..(y1.ceil() as i32).min(self.h) {
            for x in l..r {
                let (c, a) = f(x as f32 + 0.5, y as f32 + 0.5);
                if a <= 0.0 { continue; }
                let p = &mut px[(y * self.w + x) as usize];
                let m = Rgb((*p >> 16) as u8, (*p >> 8) as u8, *p as u8).mix(c, a);
                *p = (m.0 as u32) << 16 | (m.1 as u32) << 8 | m.2 as u32;
            }
        }
    }

    /// Diagonal gradient over the whole frame.
    pub fn backdrop(&self, a: Rgb, b: Rgb) {
        let (w, h) = (self.w as f32, self.h as f32);
        self.shade(0.0, 0.0, w, h, |x, y| (a.mix(b, (x / w + y / h) / 2.0), 1.0));
    }

    pub fn card(&self, k: Card, top: Rgb, bottom: Rgb, edge: Rgb, border: f32) {
        self.shade(k.x, k.y, k.x + k.w, k.y + k.h, |x, y| {
            let d = k.dist(x, y);
            let fill = top.mix(bottom, (y - k.y) / k.h);
            (fill.mix(edge, (d + border + 0.5).clamp(0.0, 1.0)), (0.5 - d).clamp(0.0, 1.0))
        });
    }

    /// Rounded progress bar; the track belongs to the still layer.
    pub fn bar_track(&self, x: f32, y: f32, w: f32, h: f32, c: Rgb) {
        self.card(Card { x, y, w, h, r: h / 2.0 }, c, c, c, 0.0);
    }
    pub fn bar(&self, x: f32, y: f32, w: f32, h: f32, frac: f32, from: Rgb, to: Rgb) {
        if frac <= 0.0 { return; }
        let k = Card { x, y, w: (w * frac.min(1.0)).max(h), h, r: h / 2.0 };
        self.shade(x, y, x + k.w, y + h, |px, py| (from.mix(to, (px - x) / w), (0.5 - k.dist(px, py)).clamp(0.0, 1.0)));
    }

    /// 270 degree gauge that opens at the bottom, with rounded ends; the track belongs to the still layer.
    pub fn ring_track(&self, cx: f32, cy: f32, r: f32, thick: f32, c: Rgb) { self.arc(cx, cy, r, thick, 1.0, 0.0, c, c); }
    pub fn ring(&self, cx: f32, cy: f32, r: f32, thick: f32, frac: f32, from: Rgb, to: Rgb) {
        if frac > 0.0 { self.arc(cx, cy, r, thick, frac.min(1.0), 0.28, from, to); }
    }
    fn arc(&self, cx: f32, cy: f32, r: f32, thick: f32, frac: f32, glow: f32, from: Rgb, to: Rgb) {
        const START: f32 = 135.0;
        const SWEEP: f32 = 270.0;
        let sweep = SWEEP * frac;
        let cap = |deg: f32| { let (s, c) = deg.to_radians().sin_cos(); (r * c, r * s) };
        let (a, b) = (cap(START), cap(START + sweep));
        let reach = thick * 1.8 + 1.0;
        self.shade(cx - r - reach, cy - r - reach, cx + r + reach, cy + r + reach, |x, y| {
            let (dx, dy) = (x - cx, y - cy);
            let off = ((dx * dx + dy * dy).sqrt() - r).abs();
            if off > reach { return (from, 0.0); } // skips the angle maths for most pixels
            let along = dy.atan2(dx).to_degrees() - START;
            let along = if along < 0.0 { along + 360.0 } else { along };
            let d = if along <= sweep { off } else { (dx - a.0).hypot(dy - a.1).min((dx - b.0).hypot(dy - b.1)) } - thick / 2.0;
            let halo = (1.0 - d.max(0.0) / (thick * 1.3)).max(0.0).powi(2) * glow;
            let a = (0.5 - d).clamp(0.0, 1.0).max(halo);
            if a <= 0.0 { return (from, 0.0); }
            (from.mix(to, if along > SWEEP + 45.0 { 0.0 } else { along / SWEEP }), a)
        });
    }

    /// Fills a box from the bottom up to the current value; the top edge is the recent history.
    pub fn level(&self, k: Card, step: f32, c: Rgb, v: &VecDeque<f64>, max: f64, slide: f32) {
        let Some(&oldest) = v.front() else { return };
        unsafe { GdiFlush(); }
        let mut px = self.px.borrow_mut();
        let (l, r) = ((k.x as i32).max(0), ((k.x + k.w) as i32).min(self.w));
        let (t, b) = ((k.y as i32).max(0), ((k.y + k.h) as i32).min(self.h));
        let solid = (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
        let curve = |x: f32| {
            let back = ((k.x + k.w - x) / step).max(0.0) + 1.0 - slide;
            let i = back as usize;
            // Before the first sample the level simply continues.
            let at = |n: usize| (v.len().checked_sub(n + 1).map_or(oldest, |j| v[j]) / max) as f32;
            let (p, q, f) = (at(i), at(i + 1), back.fract());
            k.y + k.h * (1.0 - (p + (q - p) * f * f * (3.0 - 2.0 * f)).clamp(0.0, 1.0))
        };
        for x in l..r {
            let (a, b2) = (curve(x as f32), curve(x as f32 + 1.0));
            let (top, steep) = ((a + b2) / 2.0, (b2 - a).hypot(1.0)); // softens steep edges too
            let first = ((top - steep / 2.0) as i32).max(t);
            for y in first..b {
                let at = &mut px[(y * self.w + x) as usize];
                let cover = (y as f32 + 0.5 - top) / steep + 0.5;
                *at = if cover >= 1.0 { solid } else {
                    let m = Rgb((*at >> 16) as u8, (*at >> 8) as u8, *at as u8).mix(c, cover);
                    (m.0 as u32) << 16 | (m.1 as u32) << 8 | m.2 as u32
                };
            }
        }
    }

    /// Smooth filled graph across the bottom of a card, newest value at the right edge.
    /// `slide` runs from 0 to 1 between samples, moving the curve along by one step.
    pub fn graph(&self, k: Card, top: f32, step: f32, line: f32, c: Rgb, v: &VecDeque<f64>, max: f64, slide: f32) {
        if v.len() < 2 { return; }
        let (right, base) = (k.x + k.w, k.y + k.h);
        let tall = base - top - line * 2.0;
        // Height of the curve at a pixel column, or None before the first sample.
        let curve = |x: f32| {
            let back = ((right - x) / step).max(0.0) + 1.0 - slide;
            let i = back as usize;
            let at = |n: usize| v.len().checked_sub(n + 1).map(|j| (v[j] / max).clamp(0.0, 1.0) as f32);
            let (a, b) = (at(i)?, at(i + 1)?);
            let t = back.fract();
            Some(base - line * 1.5 - (a + (b - a) * t * t * (3.0 - 2.0 * t)) * tall)
        };
        let x0 = k.x.max(right - (v.len() as f32 - 2.0 + slide) * step);
        let mut col = (f32::NAN, None, 1.0);
        let cols: Vec<_> = (x0.floor() as i32..=right.ceil() as i32).map(|x| {
            let x = x as f32 + 0.5;
            let y = curve(x);
            let slope = match (curve(x - 0.5), curve(x + 0.5)) { (Some(a), Some(b)) => b - a, _ => 0.0 };
            (x, y, slope.hypot(1.0))
        }).collect();
        self.shade(x0, top, right, base, |x, y| {
            if col.0 != x { col = cols[(x - cols[0].0).round() as usize]; }
            let Some(cy) = col.1 else { return (c, 0.0) };
            let stroke = (line / 2.0 + 0.5 - (y - cy).abs() / col.2).clamp(0.0, 1.0);
            let fill = if y > cy { 0.42 * (1.0 - 0.8 * (y - top) / (base - top)) } else { 0.0 };
            let a = stroke.max(fill);
            if a <= 0.0 { return (c, 0.0); } // empty space above the curve
            (c, a * (0.5 - k.dist(x, y) - line * 0.5).clamp(0.0, 1.0))
        });
    }

    #[cfg(test)]
    pub fn save(&self, path: &str) {
        unsafe { GdiFlush(); }
        let px = self.px.borrow();
        let mut out = b"BM".to_vec();
        for v in [54 + px.len() as i32 * 4, 0, 54, 40, self.w, -self.h, 1 | 32 << 16, 0, px.len() as i32 * 4, 0, 0, 0, 0] { out.extend(v.to_le_bytes()); }
        for p in px.iter() { out.extend(p.to_le_bytes()); }
        std::fs::write(path, out).unwrap();
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe { SelectObject(self.dc, self.old); DeleteObject(self.bmp); DeleteDC(self.dc); }
    }
}
