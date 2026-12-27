//! Samples system statistics a few times a second.
use crate::{gpu, win::*};
use std::{collections::VecDeque, time::Instant};

/// Samples of history kept; the screen width decides how much is shown.
pub const HISTORY: usize = 700;

#[derive(Default)]
pub struct Stats {
    pub cpu: f64,
    pub ram_used: u64, pub ram_total: u64,
    pub disk_free: u64, pub disk_total: u64,
    pub down: f64, pub up: f64, pub online: bool,
    pub gpu: gpu::Reading,
    pub cpu_hist: VecDeque<f64>, pub gpu_hist: VecDeque<f64>, pub ram_hist: VecDeque<f64>, pub net_hist: VecDeque<f64>,
    pub last_cpu: Option<(u64, u64)>,
    pub last_net: VecDeque<(u32, u64, u64, Instant)>,
}

fn push(h: &mut VecDeque<f64>, v: f64) {
    if h.len() == HISTORY { h.pop_front(); }
    h.push_back(v);
}

/// Received and sent byte counters of the interface that carries internet traffic.
fn net_counters() -> Option<(u32, u64, u64)> {
    unsafe {
        let mut idx = 0;
        // Route lookup only; nothing is sent to this address.
        if GetBestInterface(0x0101_0101, &mut idx) != 0 { return None; }
        let mut row = [0u64; 169]; // MIB_IF_ROW2, 1352 bytes
        row[1] = idx as u64; // InterfaceIndex at byte 8
        if GetIfEntry2(row.as_mut_ptr() as _) != 0 { return None; }
        Some((idx, row[1208 / 8], row[1280 / 8]))
    }
}

impl Stats {
    pub fn sample(&mut self, gpu: Option<&gpu::Gpu>) {
        unsafe {
            let (mut i, mut k, mut u) = (0u64, 0u64, 0u64);
            if GetSystemTimes(&mut i, &mut k, &mut u) != 0 {
                let total = k + u; // kernel time already includes idle time
                if let Some((li, lt)) = self.last_cpu {
                    let (di, dt) = (i.saturating_sub(li), total.saturating_sub(lt));
                    if dt > 0 { self.cpu = (100.0 * (1.0 - di as f64 / dt as f64)).clamp(0.0, 100.0); }
                }
                self.last_cpu = Some((i, total));
            }
            let mut m = MEMORYSTATUSEX { len: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            if GlobalMemoryStatusEx(&mut m) != 0 { self.ram_total = m.total; self.ram_used = m.total - m.avail; }
            let mut avail = 0;
            GetDiskFreeSpaceExW(wide("C:\\").as_ptr(), &mut avail, &mut self.disk_total, &mut self.disk_free);
        }
        let now = net_counters();
        self.online = now.is_some();
        (self.down, self.up) = (0.0, 0.0);
        if let Some((idx, rx, tx)) = now {
            self.last_net.retain(|n| n.0 == idx);
            // Averaged over about a second: adapters do not update their counters evenly.
            if let Some((_, lrx, ltx, at)) = self.last_net.front() {
                let s = at.elapsed().as_secs_f64().max(0.001);
                self.down = rx.saturating_sub(*lrx) as f64 / s;
                self.up = tx.saturating_sub(*ltx) as f64 / s;
            }
            if self.last_net.len() == 2 { self.last_net.pop_front(); }
            self.last_net.push_back((idx, rx, tx, Instant::now()));
        } else { self.last_net.clear(); }
        self.gpu = gpu.map(|g| g.read()).unwrap_or_default();

        push(&mut self.cpu_hist, self.cpu);
        push(&mut self.gpu_hist, self.gpu.load.unwrap_or(0) as f64);
        let ram = self.ram_percent();
        push(&mut self.ram_hist, ram);
        push(&mut self.net_hist, self.down);
    }
    pub fn disk_percent(&self) -> f64 { if self.disk_total == 0 { 0.0 } else { 100.0 * (1.0 - self.disk_free as f64 / self.disk_total as f64) } }
    pub fn ram_percent(&self) -> f64 { 100.0 * self.ram_used as f64 / self.ram_total.max(1) as f64 }
}

pub fn gb(b: u64) -> f64 { b as f64 / (1u64 << 30) as f64 }

/// Splits a byte rate into a short number and its unit.
pub fn rate(b: f64) -> (String, &'static str) {
    let kb = b / 1024.0;
    if kb < 999.5 { (format!("{kb:.0}"), "KB/s") }
    else if kb / 1024.0 < 99.95 { (format!("{:.1}", kb / 1024.0), "MB/s") }
    else { (format!("{:.0}", kb / 1024.0), "MB/s") }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rates() {
        assert_eq!(rate(0.0), ("0".into(), "KB/s"));
        assert_eq!(rate(500.0 * 1024.0), ("500".into(), "KB/s"));
        assert_eq!(rate(1023.0 * 1024.0), ("1.0".into(), "MB/s"));
        assert_eq!(rate(250.0 * 1048576.0), ("250".into(), "MB/s"));
    }
    #[test]
    fn history_is_bounded() {
        let mut h = VecDeque::new();
        for i in 0..HISTORY + 100 { push(&mut h, i as f64); }
        assert_eq!((h.len(), h[HISTORY - 1]), (HISTORY, (HISTORY + 99) as f64));
    }
    #[test]
    fn live_sample_is_sane() {
        let mut s = Stats::default();
        s.sample(None);
        std::thread::sleep(std::time::Duration::from_millis(200));
        s.sample(None);
        assert!((0.0..=100.0).contains(&s.cpu));
        assert!(s.ram_used > 0 && s.ram_used < s.ram_total);
        assert!(s.disk_free > 0 && s.disk_free < s.disk_total);
    }
}
