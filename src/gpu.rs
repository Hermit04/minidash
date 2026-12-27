//! AMD GPU sensors through the driver's own library (atiadlxx.dll), loaded at run time.
use crate::win::*;
use std::ffi::{c_void, CStr};
use std::mem::transmute;

type Ctx = *mut c_void;
type Malloc = unsafe extern "system" fn(i32) -> *mut c_void;
type Create = unsafe extern "C" fn(Malloc, i32, *mut Ctx) -> i32;
type GetInt = unsafe extern "C" fn(Ctx, *mut i32) -> i32;
type GetInfo = unsafe extern "C" fn(Ctx, *mut c_void, i32) -> i32;
type AdapterInt = unsafe extern "C" fn(Ctx, i32, *mut i32) -> i32;
type Temp = unsafe extern "C" fn(Ctx, i32, i32, *mut i32) -> i32;

unsafe extern "system" fn alloc(n: i32) -> *mut c_void { HeapAlloc(GetProcessHeap(), 8, n.max(0) as usize) }

#[derive(Default, Clone, Copy, Debug)]
pub struct Reading { pub load: Option<i32>, pub temp: Option<i32>, pub vram_mb: Option<i32> }

pub struct Gpu { ctx: Ctx, idx: i32, temp: Option<Temp>, perf: Option<AdapterInt>, vram: Option<AdapterInt> }

/// Size and field offsets of ADL's `AdapterInfo` on Windows.
const INFO: usize = 1572;
const NAME: usize = 280;
const DISPLAY: usize = 536;

impl Gpu {
    /// Opens the AMD adapter that drives `display` (such as `\\.\DISPLAY1`).
    pub fn open(display: &str) -> Option<Gpu> {
        unsafe {
            // 0x800: search System32 only.
            let m = LoadLibraryExW(wide("atiadlxx.dll").as_ptr(), 0, 0x800);
            if m == 0 { return None; }
            let sym = |n: &CStr| { let p = GetProcAddress(m, n.as_ptr() as _); (!p.is_null()).then_some(p) };
            let create: Create = transmute(sym(c"ADL2_Main_Control_Create")?);
            let count: GetInt = transmute(sym(c"ADL2_Adapter_NumberOfAdapters_Get")?);
            let info: GetInfo = transmute(sym(c"ADL2_Adapter_AdapterInfo_Get")?);
            let mut ctx: Ctx = std::ptr::null_mut();
            if create(alloc, 1, &mut ctx) != 0 { return None; }
            let mut n = 0;
            if count(ctx, &mut n) != 0 || n <= 0 { return None; }
            let mut buf = vec![0u8; INFO * n as usize];
            if info(ctx, buf.as_mut_ptr() as _, buf.len() as i32) != 0 { return None; }
            let text = |a: &[u8], o: usize| CStr::from_bytes_until_nul(&a[o..o + 256]).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let best = buf.chunks_exact(INFO).find(|a| text(a, DISPLAY) == display)
                .or_else(|| buf.chunks_exact(INFO).find(|a| text(a, NAME).contains(" RX ")))?;
            let idx = i32::from_ne_bytes(best[4..8].try_into().ok()?);
            Some(Gpu {
                ctx, idx,
                temp: sym(c"ADL2_OverdriveN_Temperature_Get").map(|p| transmute(p)),
                perf: sym(c"ADL2_OverdriveN_PerformanceStatus_Get").map(|p| transmute(p)),
                vram: sym(c"ADL2_Adapter_VRAMUsage_Get").map(|p| transmute(p)),
            })
        }
    }

    pub fn read(&self) -> Reading {
        unsafe {
            let temp = self.temp.and_then(|f| {
                let mut t = 0;
                (f(self.ctx, self.idx, 1, &mut t) == 0).then_some(if t > 1000 { t / 1000 } else { t })
            }).filter(|t| (1..150).contains(t));
            let load = self.perf.and_then(|f| {
                let mut s = [0i32; 64]; // larger than ADLODNPerformanceStatus; field 6 is activity %
                (f(self.ctx, self.idx, s.as_mut_ptr()) == 0).then_some(s[6])
            }).filter(|l| (0..=100).contains(l));
            let vram_mb = self.vram.and_then(|f| {
                let mut v = 0;
                (f(self.ctx, self.idx, &mut v) == 0).then_some(v)
            }).filter(|v| *v >= 0);
            Reading { load, temp, vram_mb }
        }
    }
}
