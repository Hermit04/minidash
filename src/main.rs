//! Clock and PC stats for a small secondary screen of any size or shape.
#![windows_subsystem = "windows"]
mod alert;
mod gfx;
mod gpu;
mod settings;
mod stats;
mod ui;
mod win;

use settings::{Autostart, Settings};
use stats::Stats;
use std::{cell::RefCell, ptr::null, time::{Duration, Instant}};

use win::*;


struct App { set: Settings, alerts: alert::Alerts, stats: Stats, gpu: Option<gpu::Gpu>, fonts: ui::Fonts, placed: Option<RECT>, frame: Option<gfx::Frame>, shown: ui::Shown, sampled: Instant, drawn: Instant, looked: Instant }
thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });


// ---- finding the screen ----

struct Screen { rect: RECT, primary: bool, device: String, adapter: String }

fn screens() -> Vec<Screen> {
    unsafe extern "system" fn each(m: H, _: H, _: *mut RECT, out: isize) -> i32 {
        let mut i: MONITORINFOEXW = std::mem::zeroed();
        i.size = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(m, &mut i) != 0 {
            (*(out as *mut Vec<Screen>)).push(Screen { rect: i.monitor, primary: i.flags & 1 != 0, device: narrow(&i.device), adapter: String::new() });
        }
        1
    }
    let mut v: Vec<Screen> = Vec::new();
    unsafe {
        EnumDisplayMonitors(0, null(), each, &mut v as *mut _ as isize);
        for n in 0.. {
            let mut d: DISPLAY_DEVICEW = std::mem::zeroed();
            d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
            if EnumDisplayDevicesW(null(), n, &mut d, 0) == 0 { break; }
            let name = narrow(&d.name);
            if let Some(s) = v.iter_mut().find(|s| s.device == name) { s.adapter = narrow(&d.string); }
        }
    }
    v
}

/// The USB display if present, otherwise the smallest screen that is not the primary one.
fn target() -> Option<RECT> {
    let v = screens();
    v.iter().filter(|s| !s.primary)
        .min_by_key(|s| (!s.adapter.contains("usb_graphic"), (s.rect.r - s.rect.l) * (s.rect.b - s.rect.t)))
        .map(|s| s.rect)
}

/// Keeps the window on the small screen, and hides it while that screen is unplugged.
fn place(hwnd: H, force: bool) {
    let want = target();
    let changed = APP.with_borrow_mut(|a| a.as_mut().is_some_and(|a| { let c = a.placed != want; a.placed = want; c }));
    if !changed && !force { return; }
    unsafe {
        match want {
            // topmost; no activate + show
            Some(r) => { SetWindowPos(hwnd, -1, r.l, r.t, r.r - r.l, r.b - r.t, 0x10 | 0x40); InvalidateRect(hwnd, null(), 0); }
            None => { ShowWindow(hwnd, 0); }
        }
    }
}

unsafe fn paint(hwnd: H) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    APP.with_borrow_mut(|a| if let Some(a) = a {
        if a.frame.as_ref().is_none_or(|f| (f.w, f.h) != (r.r, r.b)) { a.frame = gfx::Frame::new(r.r, r.b); }
        let Some(to) = &a.frame else { return };
        // When every update brings a new reading there is nothing to slide between.
        let every = a.set.sample_every();
        let slide = if a.set.frame_ms() as u128 >= every.as_millis() { 1.0 } else { a.sampled.elapsed().as_secs_f32() / every.as_secs_f32() };
        a.shown.advance(&a.stats, a.drawn.elapsed().as_secs_f64(), slide);
        a.drawn = Instant::now();
        let when = ui::When::now(a.set.clock);
        match a.alert() {
            Some((kind, d)) => ui::draw_alert(to, &mut a.fonts, &when, &a.stats, kind, d),
            None => ui::draw(to, &mut a.fonts, &a.set, &when, &a.stats, &a.shown),
        }
        GdiFlush();
        BitBlt(dc, 0, 0, r.r, r.b, to.dc, 0, 0, 0x00CC_0020);
    });
    EndPaint(hwnd, &ps);
}

impl App {
    fn alert(&self) -> Option<(alert::Kind, Duration)> {
        if self.set.alerts == 0 { self.alerts.current(Instant::now()) } else { None }
    }
}

/// Dismisses an alert if one is showing, otherwise moves to the next view.
fn click(h: H) {
    let dismissed = APP.with_borrow_mut(|a| a.as_mut().is_some_and(|a| match a.alert() {
        Some((kind, _)) => { a.alerts.dismiss(kind); true }
        None => false,
    }));
    if dismissed { unsafe { InvalidateRect(h, null(), 0); } }
    else { change(h, |s| s.view = (s.view + 1) % settings::VIEWS.len()); }
}

/// Applies and saves a changed setting.
fn change(h: H, f: impl FnOnce(&mut Settings)) {
    let set = APP.with_borrow_mut(|a| a.as_mut().map(|a| { f(&mut a.set); a.set }));
    if let Some(set) = set {
        set.save();
        unsafe { SetTimer(h, 1, set.frame_ms(), 0); InvalidateRect(h, null(), 0); }
    }
}

/// Right-click menu: one submenu per setting, with the current choice ticked.
unsafe fn menu(h: H) {
    const CLOSE: usize = 1;
    const STARTUP: usize = 2;
    let Some(mut set) = APP.with_borrow(|a| a.as_ref().map(|a| a.set)) else { return };
    let m = CreatePopupMenu();
    for (n, (name, list, now)) in set.fields().into_iter().enumerate() {
        let sub = CreatePopupMenu();
        for (i, item) in list.iter().enumerate() { AppendMenuW(sub, if i == *now { 8 } else { 0 }, (n + 1) * 100 + i, wide(item).as_ptr()); }
        AppendMenuW(m, 0x10, sub as usize, wide(name).as_ptr());
    }
    let auto = Autostart::REAL.is_on();
    AppendMenuW(m, 0x800, 0, null());
    AppendMenuW(m, if auto { 8 } else { 0 }, STARTUP, wide("Start with Windows").as_ptr());
    AppendMenuW(m, 0, CLOSE, wide("Close").as_ptr());
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    SetForegroundWindow(h); // lets a click elsewhere dismiss the menu
    let pick = TrackPopupMenu(m, 0x100, p.x, p.y, 0, h, null()) as usize;
    DestroyMenu(m); // also frees the submenus
    match pick {
        0 => {}
        CLOSE => { DestroyWindow(h); }
        STARTUP => Autostart::REAL.set(!auto),
        _ => change(h, |s| if let Some((_, _, v)) = s.fields().into_iter().nth(pick / 100 - 1) { *v = pick % 100; }),
    }
}

unsafe extern "system" fn wndproc(h: H, m: u32, w: usize, l: isize) -> isize {
    match m {
        0x000F => paint(h),
        0x0014 => return 1, // WM_ERASEBKGND: paint covers everything
        0x0113 => {
            // WM_TIMER
            let look = APP.with_borrow_mut(|a| a.as_mut().is_some_and(|a| {
                let due = a.sampled.elapsed() + Duration::from_millis(a.set.frame_ms() as u64 / 4) >= a.set.sample_every(); // allows for timer jitter
                if due { a.stats.sample(a.gpu.as_ref()); a.alerts.update(&a.stats, Instant::now()); a.sampled = Instant::now(); }
                // Windows announces display changes, so this check is only a fallback.
                let look = a.looked.elapsed() >= Duration::from_secs(5);
                if look { a.looked = Instant::now(); }
                look
            }));
            if look { place(h, false); }
            InvalidateRect(h, null(), 0);
        }
        0x007E => {
            // WM_DISPLAYCHANGE: Windows may have moved the window, so always place it again
            place(h, true);
        }
        0x0202 => click(h), // WM_LBUTTONUP
        0x0205 => menu(h), // WM_RBUTTONUP
        0x0002 => PostQuitMessage(0),
        _ => return DefWindowProcW(h, m, w, l),
    }
    0
}

fn main() {
    unsafe {
        CreateMutexW(null(), 0, wide("Local\\minidash-single-instance").as_ptr());
        if GetLastError() == 183 { return; } // already running
        SetProcessDpiAwarenessContext(-4);
        SetPriorityClass(-1, 0x4000); // below normal: games and other apps go first

        let primary = screens().into_iter().find(|s| s.primary).map(|s| s.device).unwrap_or_default();
        let set = Settings::load();
        let mut app = App {
            set,
            alerts: Default::default(),
            stats: Stats::default(),
            gpu: gpu::Gpu::open(&primary),
            fonts: ui::Fonts::new(1.0, 150.0),
            placed: None, frame: None, shown: ui::Shown::default(), sampled: Instant::now(), drawn: Instant::now(), looked: Instant::now(),
        };
        app.stats.sample(app.gpu.as_ref());
        APP.set(Some(app));

        let (inst, class) = (GetModuleHandleW(null()), wide("minidash"));
        RegisterClassW(&WNDCLASSW {
            style: 0, proc_: wndproc, cls_extra: 0, wnd_extra: 0, inst, icon: 0,
            cursor: LoadCursorW(0, 32512), brush: 0, menu: null(), name: class.as_ptr(),
        });
        // Topmost, no taskbar button, never takes keyboard focus; borderless popup.
        let hwnd = CreateWindowExW(0x8 | 0x80 | 0x0800_0000, class.as_ptr(), wide("Minidash").as_ptr(), 0x8000_0000, 0, 0, 800, 480, 0, 0, inst, null());
        if hwnd == 0 { return; }
        place(hwnd, true);
        SetTimer(hwnd, 1, set.frame_ms(), 0);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 { DispatchMessageW(&msg); }
    }
}

#[cfg(test)]
mod cost {
    use super::*;
    /// Prints the cost of each part. Run with: cargo test cost -- --ignored --nocapture
    #[test]
    #[ignore]
    fn cost() {
        fn time(name: &str, n: u32, mut f: impl FnMut()) {
            f();
            let t = Instant::now();
            for _ in 0..n { f(); }
            println!("{name}: {:.3} ms", t.elapsed().as_secs_f64() * 1000.0 / n as f64);
        }
        let primary = screens().into_iter().find(|s| s.primary).map(|s| s.device).unwrap_or_default();
        let g = gpu::Gpu::open(&primary);
        let mut s = Stats::default();
        time("find screen", 50, || { target(); });
        time("gpu read", 50, || { if let Some(g) = &g { g.read(); } });
        time("sample without gpu", 50, || s.sample(None));
        for i in 0..stats::HISTORY { for h in [&mut s.cpu_hist, &mut s.gpu_hist, &mut s.ram_hist, &mut s.net_hist] { h.push_back((i % 50) as f64); } }
        (s.cpu, s.ram_used, s.ram_total) = (40.0, 1, 2);
        time("format time", 50, || { ui::When::now(0); });
        let (to, mut f) = (gfx::Frame::new(800, 480).unwrap(), ui::Fonts::new(1.0, 150.0));
        let (when, shown) = (ui::When::now(0), ui::Shown::settled(&s));
        for (view, name) in settings::VIEWS.iter().enumerate() {
            let set = Settings { view, ..Default::default() };
            time(&format!("draw {name}"), 200, || ui::draw(&to, &mut f, &set, &when, &s, &shown));
        }
        time("  copy layer", 100, || to.still("x", || {}));
        time("  one ring at 50%", 100, || to.ring(100.0, 100.0, 50.0, 11.0, 0.5, gfx::Rgb(1, 2, 3), gfx::Rgb(9, 9, 9)));
        let k = gfx::Card { x: 0.0, y: 0.0, w: 183.0, h: 254.0, r: 16.0 };
        let v: std::collections::VecDeque<f64> = (0..200).map(|i| (i % 50) as f64).collect();
        time("  one graph", 100, || to.graph(k, 176.0, 2.0, 2.0, gfx::Rgb(1, 2, 3), &v, 100.0, 0.5));
    }

    /// Drawing time with and without the saved background, at several sizes.
    #[test]
    #[ignore]
    fn compare_cache() {
        use std::sync::atomic::Ordering::Relaxed;
        let mut s = Stats::default();
        for i in 0..stats::HISTORY { for h in [&mut s.cpu_hist, &mut s.gpu_hist, &mut s.ram_hist, &mut s.net_hist] { h.push_back((i % 50) as f64); } }
        (s.cpu, s.ram_used, s.ram_total) = (40.0, 1, 2);
        let (when, shown) = (ui::When::now(0), ui::Shown::settled(&s));
        for (w, h) in [(320, 240), (640, 480), (800, 480), (1280, 720), (1920, 1080)] {
            let (to, mut f) = (gfx::Frame::new(w, h).unwrap(), ui::Fonts::new(1.0, 150.0));
            let mut t = [Vec::new(), Vec::new()];
            for i in 0..122 {
                gfx::NO_CACHE.store(i % 2 == 1, Relaxed);
                let at = Instant::now();
                ui::draw(&to, &mut f, &Settings::default(), &when, &s, &shown);
                if i > 1 { t[i % 2].push(at.elapsed().as_secs_f64() * 1000.0); }
            }
            let [a, b] = t.map(|mut v| { v.sort_by(f64::total_cmp); v[v.len() / 2] });
            println!("{w}x{h}: with {a:.2} ms, without {b:.2} ms, picture {:.2} MB", (w * h * 4) as f64 / 1048576.0);
        }
        gfx::NO_CACHE.store(false, Relaxed);
    }
}
