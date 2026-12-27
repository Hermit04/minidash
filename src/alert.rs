//! Decides when a problem is serious enough to take over the whole screen.
use crate::stats::Stats;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Gpu, Ram, Disk }

/// CPU is left out on purpose: short bursts at 100% are normal.
const KINDS: [Kind; 3] = [Kind::Gpu, Kind::Ram, Kind::Disk];
/// How long a value must stay over its limit before the alert appears.
const HOLD: Duration = Duration::from_secs(5);

impl Kind {
    /// Limit that raises the alert, and the lower one that ends it, so it cannot flicker.
    pub fn limits(self) -> (f64, f64) {
        match self { Kind::Gpu => (90.0, 87.0), Kind::Ram => (92.0, 89.0), Kind::Disk => (95.0, 94.0) }
    }
    fn value(self, s: &Stats) -> f64 {
        match self { Kind::Gpu => s.gpu.temp.unwrap_or(0) as f64, Kind::Ram => s.ram_percent(), Kind::Disk => s.disk_percent() }
    }
}

#[derive(Default, Clone, Copy)]
struct Watch { since: Option<Instant>, dismissed: bool }

#[derive(Default)]
pub struct Alerts([Watch; 3]);

impl Alerts {
    pub fn update(&mut self, s: &Stats, now: Instant) {
        for (w, k) in self.0.iter_mut().zip(KINDS) {
            let (v, (raise, clear)) = (k.value(s), k.limits());
            let shown = w.since.is_some_and(|t| now.duration_since(t) >= HOLD);
            if v < if shown { clear } else { raise } { *w = Watch::default(); }
            else if w.since.is_none() { w.since = Some(now); }
        }
    }
    /// The most important alert to show, and how long the problem has lasted.
    pub fn current(&self, now: Instant) -> Option<(Kind, Duration)> {
        self.0.iter().zip(KINDS).find_map(|(w, k)| {
            let d = now.duration_since(w.since?);
            (d >= HOLD && !w.dismissed).then_some((k, d))
        })
    }
    /// Hides one alert until its value has gone back to normal.
    pub fn dismiss(&mut self, k: Kind) { self.0[k as usize].dismissed = true; }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hot(temp: i32) -> Stats {
        let mut s = Stats { ram_total: 100, disk_total: 100, disk_free: 50, ..Default::default() };
        s.gpu.temp = Some(temp);
        s
    }
    #[test]
    fn waits_then_clears_without_flicker() {
        let (mut a, t) = (Alerts::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        a.update(&hot(91), at(0));
        assert!(a.current(at(4)).is_none());
        a.update(&hot(91), at(6));
        assert_eq!(a.current(at(6)).unwrap().0, Kind::Gpu);
        a.update(&hot(88), at(7)); // under the limit, but not yet back to normal
        assert!(a.current(at(7)).is_some());
        a.update(&hot(86), at(8));
        assert!(a.current(at(8)).is_none());
    }
    #[test]
    fn short_spikes_are_ignored() {
        let (mut a, t) = (Alerts::default(), Instant::now());
        for s in 0..20 { a.update(&hot(if s % 4 == 0 { 80 } else { 95 }), t + Duration::from_secs(s)); assert!(a.current(t + Duration::from_secs(s)).is_none()); }
    }
    #[test]
    fn dismissed_until_it_happens_again() {
        let (mut a, t) = (Alerts::default(), Instant::now());
        let at = |s| t + Duration::from_secs(s);
        a.update(&hot(95), at(0));
        a.dismiss(Kind::Gpu);
        a.update(&hot(95), at(60));
        assert!(a.current(at(60)).is_none());
        a.update(&hot(60), at(61));
        a.update(&hot(95), at(62));
        assert!(a.current(at(70)).is_some());
    }
    #[test]
    fn unknown_readings_never_alert() {
        let (mut a, t) = (Alerts::default(), Instant::now());
        a.update(&Stats::default(), t);
        assert!(a.current(t + Duration::from_secs(60)).is_none());
    }
}
