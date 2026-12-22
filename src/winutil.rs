//! Small Windows helpers with no extra crates: taskbar progress, a "batch
//! finished" notification, opening links and folders, local time, and running
//! tools without flashing a console window. Other systems get simple stand-ins.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Run a console tool without a console window popping up.
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = cmd;
}

/// Folder the app keeps its undo backups in (never next to the .exe).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join(crate::APP_NAME)
}

pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Days since 1970-01-01 -> (year, month, day)
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Local date and time of a moment: (year, month, day, hour, minute)
pub fn local_time(secs: u64) -> (i64, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (y, mo, d) = civil(days);
    let (h, mi) = ((rem / 3600) as u32, ((rem % 3600) / 60) as u32);
    #[cfg(windows)]
    {
        let utc = sys::SystemTime {
            year: y as u16,
            month: mo as u16,
            day_of_week: 0,
            day: d as u16,
            hour: h as u16,
            minute: mi as u16,
            second: (rem % 60) as u16,
            ms: 0,
        };
        let mut local = utc;
        // SAFETY: plain value structs, null = current time zone
        if unsafe { sys::SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } != 0 {
            return (local.year as i64, local.month as u32, local.day as u32, local.hour as u32, local.minute as u32);
        }
    }
    (y, mo, d, h, mi)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "Today 23:31", "Yesterday 21:04", "18 Dec 19:40", "18 Dec 2025 19:40"
pub fn friendly_time(secs: u64) -> String {
    let (y, m, d, h, mi) = local_time(secs);
    let (ny, nm, nd, _, _) = local_time(now_secs());
    let (yy, ym, yd, _, _) = local_time(now_secs().saturating_sub(86_400));
    let day = if (y, m, d) == (ny, nm, nd) {
        "Today".to_string()
    } else if (y, m, d) == (yy, ym, yd) {
        "Yesterday".to_string()
    } else if y == ny {
        format!("{d} {}", MONTHS[(m as usize).clamp(1, 12) - 1])
    } else {
        format!("{d} {} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])
    };
    format!("{day} {h:02}:{mi:02}")
}

/// Open a web address in the default browser.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    sys::shell_open(url);
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// Show a folder in Explorer.
pub fn open_folder(p: &Path) {
    let _ = std::fs::create_dir_all(p);
    #[cfg(windows)]
    sys::shell_open(&p.to_string_lossy());
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(p).spawn();
    }
}

/// Taskbar button progress. `None` clears it.
pub fn taskbar_progress(progress: Option<(u64, u64)>, error: bool) {
    #[cfg(windows)]
    sys::taskbar(progress, error);
    let _ = (progress, error);
}

/// A short Windows notification (and a flashing taskbar button if the window
/// isn't in front).
pub fn notify(title: &str, text: &str) {
    #[cfg(windows)]
    sys::notify(title, text);
    let _ = (title, text);
}

/// Bounds of all monitors together, in pixels: (x, y, width, height)
pub fn virtual_screen() -> Option<(f32, f32, f32, f32)> {
    #[cfg(windows)]
    return sys::virtual_screen();
    #[cfg(not(windows))]
    None
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};

    type Hwnd = isize;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct SystemTime {
        pub year: u16,
        pub month: u16,
        pub day_of_week: u16,
        pub day: u16,
        pub hour: u16,
        pub minute: u16,
        pub second: u16,
        pub ms: u16,
    }

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    #[repr(C)]
    struct NotifyIconData {
        size: u32,
        hwnd: Hwnd,
        id: u32,
        flags: u32,
        callback_message: u32,
        icon: isize,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        timeout_or_version: u32,
        info_title: [u16; 64],
        info_flags: u32,
        guid: Guid,
        balloon_icon: isize,
    }

    #[repr(C)]
    struct FlashInfo {
        size: u32,
        hwnd: Hwnd,
        flags: u32,
        count: u32,
        timeout: u32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        pub fn SystemTimeToTzSpecificLocalTime(tz: *const c_void, utc: *const SystemTime, local: *mut SystemTime) -> i32;
        fn GetCurrentProcessId() -> u32;
        fn GetModuleHandleW(name: *const u16) -> isize;
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: extern "system" fn(Hwnd, isize) -> i32, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
        fn GetForegroundWindow() -> Hwnd;
        fn FlashWindowEx(info: *const FlashInfo) -> i32;
        fn LoadImageW(inst: isize, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> isize;
        fn LoadIconW(inst: isize, name: *const u16) -> isize;
        fn GetSystemMetrics(index: i32) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(hwnd: Hwnd, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
        fn Shell_NotifyIconW(msg: u32, data: *const NotifyIconData) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *const c_void, flags: u32) -> i32;
        fn CoCreateInstance(clsid: *const Guid, outer: *const c_void, ctx: u32, iid: *const Guid, out: *mut *mut c_void) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn fill(buf: &mut [u16], s: &str) {
        for (i, c) in s.encode_utf16().take(buf.len() - 1).enumerate() {
            buf[i] = c;
        }
    }

    pub fn shell_open(target: &str) {
        let op = wide("open");
        let t = wide(target);
        // SAFETY: valid null-terminated wide strings
        unsafe {
            ShellExecuteW(0, op.as_ptr(), t.as_ptr(), std::ptr::null(), std::ptr::null(), 1);
        }
    }

    static FOUND: AtomicIsize = AtomicIsize::new(0);

    extern "system" fn enum_cb(hwnd: Hwnd, _: isize) -> i32 {
        let mut pid = 0u32;
        // SAFETY: plain Win32 calls on a window handle given to us by EnumWindows
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == GetCurrentProcessId() && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, 4) == 0 {
                FOUND.store(hwnd, Ordering::SeqCst);
                return 0;
            }
        }
        1
    }

    /// The app's own main window.
    fn main_window() -> Hwnd {
        let known = FOUND.load(Ordering::SeqCst);
        if known != 0 {
            return known;
        }
        // SAFETY: callback only reads the handle it is given
        unsafe {
            EnumWindows(enum_cb, 0);
        }
        FOUND.load(Ordering::SeqCst)
    }

    static TASKBAR: AtomicUsize = AtomicUsize::new(0);

    /// ITaskbarList3, created once on the UI thread.
    fn taskbar_list() -> *mut *const usize {
        let p = TASKBAR.load(Ordering::SeqCst);
        if p != 0 {
            return p as *mut *const usize;
        }
        let clsid = Guid(0x56FD_F344, 0xFD6D, 0x11D0, [0x95, 0x8A, 0x00, 0x60, 0x97, 0xC9, 0xA0, 0x90]);
        let iid = Guid(0xEA1A_FB91, 0x9E28, 0x4B86, [0x90, 0xE9, 0x9E, 0x9F, 0x8A, 0x5E, 0xEF, 0xAF]);
        let mut out: *mut c_void = std::ptr::null_mut();
        // SAFETY: standard COM creation; the vtable call is HrInit (slot 3)
        unsafe {
            CoInitializeEx(std::ptr::null(), 0x2);
            if CoCreateInstance(&clsid, std::ptr::null(), 1, &iid, &mut out) != 0 || out.is_null() {
                return std::ptr::null_mut();
            }
            let obj = out as *mut *const usize;
            let hr_init: extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(*(*obj).add(3));
            hr_init(out);
            TASKBAR.store(out as usize, Ordering::SeqCst);
            obj
        }
    }

    pub fn taskbar(progress: Option<(u64, u64)>, error: bool) {
        let hwnd = main_window();
        let obj = taskbar_list();
        if hwnd == 0 || obj.is_null() {
            return;
        }
        // SAFETY: ITaskbarList3 vtable: SetProgressValue = 9, SetProgressState = 10
        unsafe {
            let set_value: extern "system" fn(*mut c_void, Hwnd, u64, u64) -> i32 = std::mem::transmute(*(*obj).add(9));
            let set_state: extern "system" fn(*mut c_void, Hwnd, u32) -> i32 = std::mem::transmute(*(*obj).add(10));
            match progress {
                None => {
                    set_state(obj as *mut c_void, hwnd, 0);
                }
                Some((done, total)) => {
                    set_state(obj as *mut c_void, hwnd, if error { 4 } else { 2 });
                    set_value(obj as *mut c_void, hwnd, done, total.max(1));
                }
            }
        }
    }

    pub fn notify(title: &str, text: &str) {
        let hwnd = main_window();
        if hwnd == 0 {
            return;
        }
        // SAFETY: NOTIFYICONDATAW filled as documented; removed again after a while
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let mut icon = LoadImageW(inst, 1 as *const u16, 1, 0, 0, 0x40);
            if icon == 0 {
                icon = LoadIconW(0, 32512 as *const u16);
            }
            let mut d: NotifyIconData = std::mem::zeroed();
            d.size = std::mem::size_of::<NotifyIconData>() as u32;
            d.hwnd = hwnd;
            d.id = 0xF1A5;
            d.flags = 0x2 | 0x4 | 0x10; // icon, tip, info
            d.icon = icon;
            fill(&mut d.tip, crate::APP_NAME);
            fill(&mut d.info, text);
            fill(&mut d.info_title, title);
            d.info_flags = 0x4 | 0x20; // app's own icon, large
            Shell_NotifyIconW(2, &d); // remove an earlier one
            Shell_NotifyIconW(0, &d);
            let id = d.id;
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(20));
                let mut r: NotifyIconData = std::mem::zeroed();
                r.size = std::mem::size_of::<NotifyIconData>() as u32;
                r.hwnd = hwnd;
                r.id = id;
                Shell_NotifyIconW(2, &r);
            });
            if GetForegroundWindow() != hwnd {
                let f = FlashInfo { size: std::mem::size_of::<FlashInfo>() as u32, hwnd, flags: 0x2 | 0xC, count: 0, timeout: 0 };
                FlashWindowEx(&f);
            }
        }
    }

    pub fn virtual_screen() -> Option<(f32, f32, f32, f32)> {
        // SAFETY: no arguments besides constants
        let (x, y, w, h) = unsafe { (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79)) };
        (w > 0 && h > 0).then_some((x as f32, y as f32, w as f32, h as f32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19_723), (2024, 1, 1));
        assert_eq!(civil(20_444), (2025, 12, 22));
        assert!(friendly_time(now_secs()).starts_with("Today "));
    }
}
