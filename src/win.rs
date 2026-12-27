//! Hand-written declarations for the few Windows APIs the app uses.
#![allow(non_snake_case, clippy::upper_case_acronyms)]
use std::ffi::c_void;

pub type H = isize;
pub type WndProc = unsafe extern "system" fn(H, u32, usize, isize) -> isize;
pub type MonitorProc = unsafe extern "system" fn(H, H, *mut RECT, isize) -> i32;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct RECT { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)]
pub struct WNDCLASSW {
    pub style: u32, pub proc_: WndProc, pub cls_extra: i32, pub wnd_extra: i32,
    pub inst: H, pub icon: H, pub cursor: H, pub brush: H,
    pub menu: *const u16, pub name: *const u16,
}
#[repr(C)]
#[derive(Default)]
pub struct MSG { pub hwnd: H, pub msg: u32, pub w: usize, pub l: isize, pub time: u32, pub pt: POINT, pub private: u32 }
#[repr(C)]
#[derive(Default)]
pub struct PAINTSTRUCT { pub hdc: H, pub erase: i32, pub rc: RECT, pub restore: i32, pub inc: i32, pub reserved: [u8; 32] }
#[repr(C)]
pub struct MONITORINFOEXW { pub size: u32, pub monitor: RECT, pub work: RECT, pub flags: u32, pub device: [u16; 32] }
#[repr(C)]
pub struct DISPLAY_DEVICEW {
    pub cb: u32, pub name: [u16; 32], pub string: [u16; 128], pub flags: u32, pub id: [u16; 128], pub key: [u16; 128],
}
#[repr(C)]
#[derive(Default)]
pub struct MEMORYSTATUSEX {
    pub len: u32, pub load: u32, pub total: u64, pub avail: u64,
    pub total_page: u64, pub avail_page: u64, pub total_virt: u64, pub avail_virt: u64, pub avail_ext: u64,
}

#[link(name = "user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(v: isize) -> i32;
    pub fn RegisterClassW(c: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(ex: u32, cls: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: H, menu: H, inst: H, p: *const c_void) -> H;
    pub fn DefWindowProcW(h: H, m: u32, w: usize, l: isize) -> isize;
    pub fn GetMessageW(m: *mut MSG, h: H, a: u32, b: u32) -> i32;
    pub fn DispatchMessageW(m: *const MSG) -> isize;
    pub fn PostQuitMessage(c: i32);
    pub fn DestroyWindow(h: H) -> i32;
    pub fn SetTimer(h: H, id: usize, ms: u32, f: usize) -> usize;
    pub fn SetWindowPos(h: H, after: H, x: i32, y: i32, cx: i32, cy: i32, f: u32) -> i32;
    pub fn ShowWindow(h: H, c: i32) -> i32;
    pub fn GetClientRect(h: H, r: *mut RECT) -> i32;
    pub fn InvalidateRect(h: H, r: *const RECT, erase: i32) -> i32;
    pub fn BeginPaint(h: H, p: *mut PAINTSTRUCT) -> H;
    pub fn EndPaint(h: H, p: *const PAINTSTRUCT) -> i32;
    pub fn LoadCursorW(inst: H, name: usize) -> H;
    pub fn GetCursorPos(p: *mut POINT) -> i32;
    pub fn SetForegroundWindow(h: H) -> i32;
    pub fn CreatePopupMenu() -> H;
    pub fn DestroyMenu(m: H) -> i32;
    pub fn AppendMenuW(m: H, f: u32, id: usize, s: *const u16) -> i32;
    pub fn TrackPopupMenu(m: H, f: u32, x: i32, y: i32, r: i32, h: H, rc: *const RECT) -> i32;
    pub fn EnumDisplayMonitors(dc: H, clip: *const RECT, f: MonitorProc, l: isize) -> i32;
    pub fn GetMonitorInfoW(m: H, i: *mut MONITORINFOEXW) -> i32;
    pub fn EnumDisplayDevicesW(dev: *const u16, i: u32, d: *mut DISPLAY_DEVICEW, f: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: H) -> H;
    pub fn SelectObject(dc: H, o: H) -> H;
    pub fn DeleteObject(o: H) -> i32;
    pub fn DeleteDC(dc: H) -> i32;
    pub fn BitBlt(d: H, x: i32, y: i32, w: i32, h: i32, s: H, sx: i32, sy: i32, rop: u32) -> i32;
    pub fn SetBkMode(dc: H, m: i32) -> i32;
    pub fn SetTextColor(dc: H, c: u32) -> u32;
    pub fn SetTextAlign(dc: H, a: u32) -> u32;
    pub fn TextOutW(dc: H, x: i32, y: i32, s: *const u16, n: i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: H, s: *const u16, n: i32, p: *mut POINT) -> i32;
    pub fn CreateDIBSection(dc: H, info: *const [i32; 10], usage: u32, bits: *mut *mut u32, sec: H, off: u32) -> H;
    pub fn GdiFlush() -> i32;
    pub fn CreateFontW(h: i32, w: i32, e: i32, o: i32, wt: i32, i: u32, u: u32, s: u32, cs: u32, op: u32, cp: u32, q: u32, pf: u32, name: *const u16) -> H;
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    pub fn GlobalMemoryStatusEx(m: *mut MEMORYSTATUSEX) -> i32;
    pub fn GetDiskFreeSpaceExW(p: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    pub fn GetTimeFormatEx(loc: *const u16, f: u32, t: *const c_void, fmt: *const u16, out: *mut u16, n: i32) -> i32;
    pub fn GetDateFormatEx(loc: *const u16, f: u32, t: *const c_void, fmt: *const u16, out: *mut u16, n: i32, cal: *const u16) -> i32;
    pub fn CreateMutexW(a: *const c_void, own: i32, name: *const u16) -> H;
    pub fn GetLocalTime(t: *mut u16);
    pub fn SetPriorityClass(process: H, class: u32) -> i32;
    pub fn GetLastError() -> u32;
    pub fn GetModuleHandleW(n: *const u16) -> H;
    pub fn LoadLibraryExW(n: *const u16, r: H, f: u32) -> H;
    pub fn GetProcAddress(m: H, n: *const u8) -> *const c_void;
    pub fn GetProcessHeap() -> H;
    pub fn HeapAlloc(h: H, f: u32, n: usize) -> *mut c_void;
}
#[link(name = "iphlpapi")]
extern "system" {
    pub fn GetBestInterface(addr: u32, idx: *mut u32) -> u32;
    pub fn GetIfEntry2(row: *mut c_void) -> u32;
}

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
pub fn narrow(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}
#[link(name = "advapi32")]
extern "system" {
    pub fn RegGetValueW(k: H, sub: *const u16, name: *const u16, f: u32, ty: *mut u32, data: *mut c_void, n: *mut u32) -> i32;
    pub fn RegSetKeyValueW(k: H, sub: *const u16, name: *const u16, ty: u32, data: *const c_void, n: u32) -> i32;
    pub fn RegDeleteKeyValueW(k: H, sub: *const u16, name: *const u16) -> i32;
    #[cfg(test)]
    pub fn RegDeleteKeyW(k: H, sub: *const u16) -> i32;
}
