//! User settings: chosen from the right-click menu and kept in %APPDATA%\minidash\settings.txt.
use crate::win::*;
use std::{ffi::c_void, fs, path::PathBuf, ptr::null_mut, time::Duration};

pub const VIEWS: &[&str] = &["Levels", "Dashboard", "Big clock", "Graphs"];
pub const THEMES: &[&str] = &["Midnight", "Black", "Light"];
pub const ALERTS: &[&str] = &["On", "Off"];
pub const CLOCKS: &[&str] = &["Same as Windows", "12-hour", "24-hour"];
pub const SPEEDS: &[&str] = &["1 per second", "2 per second", "5 per second", "10 per second", "30 per second"];
const RATES: [u32; 5] = [1, 2, 5, 10, 30];

/// Each field is an index into the matching list above.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings { pub view: usize, pub theme: usize, pub clock: usize, pub speed: usize, pub alerts: usize }

impl Default for Settings {
    fn default() -> Self { Settings { view: 0, theme: 0, clock: 0, speed: 2, alerts: 0 } }
}

impl Settings {
    /// Name, choices and value of every setting; the menu and the file are both built from this.
    pub fn fields(&mut self) -> [(&'static str, &'static [&'static str], &mut usize); 5] {
        [("View", VIEWS, &mut self.view), ("Theme", THEMES, &mut self.theme), ("Clock", CLOCKS, &mut self.clock), ("Updates", SPEEDS, &mut self.speed), ("Alerts", ALERTS, &mut self.alerts)]
    }
    /// Milliseconds between screen updates.
    pub fn frame_ms(&self) -> u32 { 1000 / RATES[self.speed] }
    /// Time between sensor readings: every update when slow, otherwise a few times a second.
    pub fn sample_every(&self) -> Duration { Duration::from_millis(self.frame_ms().max(400) as u64) }

    /// Unknown or damaged lines are ignored, so the defaults stay in place.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            for (name, list, field) in s.fields() {
                if name.eq_ignore_ascii_case(key.trim()) {
                    if let Some(i) = list.iter().position(|v| v.eq_ignore_ascii_case(value.trim())) { *field = i; }
                }
            }
        }
        s
    }
    fn text(mut self) -> String {
        self.fields().iter().map(|(name, list, i)| format!("{name} = {}\n", list[**i])).collect()
    }
    fn path() -> Option<PathBuf> { Some(PathBuf::from(std::env::var_os("APPDATA")?).join("minidash").join("settings.txt")) }
    pub fn load() -> Settings {
        Self::path().and_then(|p| fs::read_to_string(p).ok()).map(|t| Self::parse(&t)).unwrap_or_default()
    }
    pub fn save(self) {
        if let Some(p) = Self::path() {
            if let Some(dir) = p.parent() { let _ = fs::create_dir_all(dir); }
            let _ = fs::write(p, self.text());
        }
    }
}

/// "Start with Windows": a value under the current user's Run key.
pub struct Autostart { key: &'static str }

const HKCU: H = 0x8000_0001u32 as i32 as H;
const NAME: &str = "Minidash";

impl Autostart {
    pub const REAL: Autostart = Autostart { key: "Software\\Microsoft\\Windows\\CurrentVersion\\Run" };

    fn command() -> Option<String> { Some(format!("\"{}\"", std::env::current_exe().ok()?.display())) }
    /// True only if it starts this copy of the app.
    pub fn is_on(&self) -> bool {
        let (mut b, mut n) = ([0u16; 1024], 2048u32);
        let r = unsafe { RegGetValueW(HKCU, wide(self.key).as_ptr(), wide(NAME).as_ptr(), 2, null_mut(), b.as_mut_ptr() as *mut c_void, &mut n) };
        r == 0 && Some(narrow(&b)) == Self::command()
    }
    pub fn set(&self, on: bool) {
        let (key, name) = (wide(self.key), wide(NAME));
        unsafe {
            if !on { RegDeleteKeyValueW(HKCU, key.as_ptr(), name.as_ptr()); }
            else if let Some(c) = Self::command() {
                let c = wide(&c);
                RegSetKeyValueW(HKCU, key.as_ptr(), name.as_ptr(), 1, c.as_ptr() as *const c_void, c.len() as u32 * 2);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_survive_a_round_trip() {
        let s = Settings { view: 2, theme: 1, clock: 2, speed: 4, alerts: 1 };
        assert_eq!(Settings::parse(&s.text()), s);
    }
    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("View = Nope\n\u{0}garbage\nSpeed\nTheme = light"), Settings { theme: 2, ..Default::default() });
    }
    #[test]
    fn autostart_turns_on_and_off() {
        // A private key, so the real sign-in list is never touched.
        let a = Autostart { key: "Software\\minidash-test" };
        a.set(true);
        assert!(a.is_on());
        a.set(false);
        assert!(!a.is_on());
        unsafe { RegDeleteKeyW(HKCU, wide(a.key).as_ptr()); }
    }
}
