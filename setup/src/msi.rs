//! Installs the embedded MSI through the Windows Installer API, so the wizard can
//! show its own progress bar, and detects an existing installation (for upgrades).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Must match the UpgradeCode in installer/FlashMetadataEditor.wxs.
#[allow(dead_code)]
pub const UPGRADE_CODE: &str = "{EC10E7D0-219E-4DDD-B0D2-11EA878243A1}";
pub const APP_EXE: &str = "FlashMetadataEditor.exe";
/// the same app under its earlier name, replaced by this install
pub const OLD_EXE: &str = "FlashMKVEditor.exe";
const OLD_INSTALL_KEY: &str = "Software\\Flash MKV Editor\\Install";
const INSTALL_KEY: &str = "Software\\Flash Metadata Editor\\Install";

/// What an earlier install left in HKCU (written by the MSI).
#[derive(Clone, Debug)]
pub struct Installed {
    pub version: String,
    pub folder: String,
    pub start_menu: bool,
    pub desktop: bool,
    pub context_menu: bool,
}

pub fn installed() -> Option<Installed> {
    let version = reg::get_string(INSTALL_KEY, "Version")?;
    let folder = reg::get_string(INSTALL_KEY, "Folder").unwrap_or_default();
    if folder.is_empty() || !Path::new(&folder).join(APP_EXE).is_file() {
        return None;
    }
    Some(Installed {
        version,
        folder,
        start_menu: reg::get_dword(INSTALL_KEY, "StartMenu").unwrap_or(0) == 1,
        desktop: reg::get_dword(INSTALL_KEY, "Desktop").unwrap_or(0) == 1,
        context_menu: reg::get_dword(INSTALL_KEY, "ContextMenu").unwrap_or(0) == 1,
    })
}

/// Is Flash MKV Editor (this app's earlier name) installed? It's removed by the install.
pub fn old_app_installed() -> bool {
    reg::get_string(OLD_INSTALL_KEY, "Folder").map(|f| Path::new(&f).join(OLD_EXE).is_file()).unwrap_or(false)
}

/// Compare "a.b.c" versions numerically.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |v: &str| -> Vec<u64> { v.split(['.', '-', '+']).map(|p| p.parse().unwrap_or(0)).collect() };
    let (mut x, mut y) = (parse(a), parse(b));
    let n = x.len().max(y.len());
    x.resize(n, 0);
    y.resize(n, 0);
    x.cmp(&y)
}

pub fn default_folder() -> String {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| {
        std::env::var("HOME").map(|h| format!("{h}/.local/share")).unwrap_or_else(|_| ".".into())
    });
    PathBuf::from(base).join("Programs").join("Flash Metadata Editor").to_string_lossy().to_string()
}

/* ------------------------------------------------------------- progress */

#[derive(Default)]
pub struct Progress {
    /// 0.0 - 1.0
    pub fraction: f32,
    pub status: String,
    /// friendly steps already started, in order
    pub steps: Vec<String>,
    /// Some(Ok) when finished, Some(Err) with a message when failed
    pub result: Option<Result<(), String>>,
    #[cfg_attr(not(windows), allow(dead_code))]
    pub errors: Vec<String>,
    // internal tick counting (Windows Installer progress protocol)
    total: i64,
    done: i64,
    forward: bool,
    executing: bool,
    action_step: i64,
}

impl Progress {
    fn set_step(&mut self, step: &str) {
        if self.steps.last().map(|s| s.as_str()) != Some(step) && !self.steps.iter().any(|s| s == step) {
            self.steps.push(step.to_string());
        }
        self.status = step.to_string();
    }

    fn update_fraction(&mut self) {
        if self.total <= 0 {
            return;
        }
        let p = (self.done as f32 / self.total as f32).clamp(0.0, 1.0);
        // MSI first writes a script (fast), then runs it: map to 0-10% and 10-100%.
        let f = if self.executing { 0.1 + 0.9 * p } else { 0.1 * p };
        if f > self.fraction {
            self.fraction = f;
        }
    }

    /// Handle one INSTALLMESSAGE_PROGRESS message: "1: x 2: y 3: z 4: w".
    fn progress_message(&mut self, text: &str) {
        let mut f = [0i64; 4];
        for part in text.split("  ").flat_map(|p| p.split(' ')).collect::<Vec<_>>().windows(2) {
            if let Some(idx) = part[0].strip_suffix(':').and_then(|n| n.parse::<usize>().ok()) {
                if (1..=4).contains(&idx) {
                    f[idx - 1] = part[1].parse().unwrap_or(0);
                }
            }
        }
        match f[0] {
            0 => {
                // reset: field 2 = total ticks, field 3 = direction (0 forward),
                // field 4 = 1 while the install script is being prepared, 0 while it runs
                self.total = f[1];
                self.forward = f[2] == 0;
                self.done = if self.forward { 0 } else { self.total };
                self.executing = f[3] == 0;
                self.action_step = 0;
            }
            1 => {
                // action info: ticks per ACTIONDATA message
                self.action_step = if f[2] == 1 { f[1] } else { 0 };
            }
            2 => {
                // progress report
                if self.forward {
                    self.done += f[1];
                } else {
                    self.done -= f[1];
                }
            }
            3 => self.total += f[1],
            _ => {}
        }
        self.update_fraction();
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn action_data(&mut self) {
        if self.action_step > 0 {
            self.done += if self.forward { self.action_step } else { -self.action_step };
            self.update_fraction();
        }
    }

    fn action_start(&mut self, text: &str) {
        // "Action 18:02:11: InstallFiles. Copying new files"
        let name = text.split(": ").nth(1).unwrap_or("").split('.').next().unwrap_or("").trim();
        let friendly = match name {
            "FindRelatedProducts" => Some("Checking for a previous version"),
            "RemoveExistingProducts" => Some("Removing the previous version"),
            "RemoveFiles" | "UnpublishFeatures" => Some("Removing old files"),
            "InstallFiles" => Some("Copying program files"),
            "CreateShortcuts" => Some("Creating shortcuts"),
            "WriteRegistryValues" => Some("Registering with Windows"),
            "RegisterProduct" | "PublishProduct" => Some("Adding to Apps & Features"),
            "InstallFinalize" => Some("Finishing"),
            _ => None,
        };
        if let Some(s) = friendly {
            self.set_step(s);
        }
    }
}

pub struct Install {
    pub progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
}

impl Install {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }
}

pub struct Options {
    pub folder: String,
    pub start_menu: bool,
    pub desktop: bool,
    pub context_menu: bool,
}

impl Options {
    pub fn command_line(&self) -> String {
        let mut features = vec!["Main"];
        if self.start_menu {
            features.push("StartMenu");
        }
        if self.desktop {
            features.push("Desktop");
        }
        if self.context_menu {
            features.push("ContextMenu");
        }
        let folder = self.folder.trim().trim_end_matches(['\\', '/']).replace('"', "");
        format!("INSTALLFOLDER=\"{folder}\\\" ADDLOCAL={} REBOOT=ReallySuppress", features.join(","))
    }
}

/// Start installing `msi` on a background thread.
pub fn start(msi: PathBuf, log: PathBuf, options: Options, repaint: impl Fn() + Send + Sync + 'static) -> Install {
    let progress = Arc::new(Mutex::new(Progress::default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let p = progress.clone();
    let c = cancel.clone();
    std::thread::spawn(move || {
        let result = engine::run(&msi, &log, &options.command_line(), p.clone(), c, Box::new(repaint));
        let _ = std::fs::remove_file(&msi);
        if let Ok(mut st) = p.lock() {
            if result.is_ok() {
                st.fraction = 1.0;
                st.set_step("Done");
            }
            st.result = Some(result);
        }
    });
    Install { progress, cancel }
}

fn explain(code: u32, errors: &[String]) -> String {
    let base = match code {
        1602 => "Installation was cancelled.".to_string(),
        1603 => "Windows Installer hit a fatal error.".to_string(),
        1618 => "Another installation is already running. Wait for it to finish, then try again.".to_string(),
        1638 => "Another version of Flash Metadata Editor is already installed.".to_string(),
        1625 | 1643 => "Installing was blocked by a system policy.".to_string(),
        c => format!("Windows Installer returned error {c}."),
    };
    match errors.last() {
        Some(e) => format!("{base}\n\n{e}"),
        None => base,
    }
}

/* ------------------------------------------------------- running app */

/// Is the app (or its earlier version) open right now?
pub fn app_is_running() -> bool {
    #[cfg(windows)]
    {
        [APP_EXE, OLD_EXE].iter().any(|exe| {
            let out = hidden("tasklist", &["/FI", &format!("IMAGENAME eq {exe}"), "/NH", "/FO", "CSV"]);
            out.to_ascii_lowercase().contains(&exe.to_ascii_lowercase())
        })
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Ask the app to close (then force it after a few seconds).
pub fn close_app() {
    #[cfg(windows)]
    {
        hidden("taskkill", &["/IM", APP_EXE, "/IM", OLD_EXE]);
        for _ in 0..30 {
            if !app_is_running() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        hidden("taskkill", &["/F", "/IM", APP_EXE, "/IM", OLD_EXE]);
    }
}

#[cfg(windows)]
fn hidden(cmd: &str, args: &[&str]) -> String {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(cmd)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/* ------------------------------------------------- Windows Installer */

#[cfg(windows)]
mod engine {
    use super::*;
    use std::ffi::c_void;

    type Handler = unsafe extern "system" fn(ctx: *mut c_void, msg_type: u32, msg: *const u16) -> i32;

    #[link(name = "msi")]
    extern "system" {
        fn MsiSetInternalUI(level: u32, hwnd: *mut isize) -> u32;
        fn MsiSetExternalUIW(handler: Option<Handler>, filter: u32, ctx: *mut c_void) -> Option<Handler>;
        fn MsiEnableLogW(mode: u32, path: *const u16, attributes: u32) -> u32;
        fn MsiInstallProductW(package: *const u16, command_line: *const u16) -> u32;
    }

    const INSTALLUILEVEL_NONE: u32 = 2;
    const MSG_FATALEXIT: u32 = 0x0000_0000;
    const MSG_ERROR: u32 = 0x0100_0000;
    const MSG_WARNING: u32 = 0x0200_0000;
    const MSG_ACTIONSTART: u32 = 0x0800_0000;
    const MSG_ACTIONDATA: u32 = 0x0900_0000;
    const MSG_PROGRESS: u32 = 0x0A00_0000;
    // INSTALLLOGMODE_* = 1 << (message >> 24)
    const FILTER: u32 = 0x1 | 0x2 | 0x4 | 0x100 | 0x200 | 0x400;
    const LOG_ALL_VERBOSE: u32 = 0x1FFF;
    const LOG_FLUSH_EACH_LINE: u32 = 0x2;
    const IDOK: i32 = 1;
    const IDCANCEL: i32 = 2;

    struct Shared {
        progress: Arc<Mutex<Progress>>,
        cancel: Arc<AtomicBool>,
        repaint: Box<dyn Fn() + Send + Sync>,
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn from_wide(p: *const u16) -> String {
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }

    unsafe extern "system" fn handler(ctx: *mut c_void, msg_type: u32, msg: *const u16) -> i32 {
        if ctx.is_null() {
            return 0;
        }
        let shared = &*(ctx as *const Shared);
        let text = if msg.is_null() { String::new() } else { from_wide(msg) };
        let kind = msg_type & 0xFF00_0000;
        let mut handled = 0;
        if let Ok(mut p) = shared.progress.lock() {
            match kind {
                MSG_PROGRESS => {
                    p.progress_message(&text);
                    handled = IDOK;
                }
                MSG_ACTIONSTART => {
                    p.action_start(&text);
                    handled = IDOK;
                }
                MSG_ACTIONDATA => {
                    p.action_data();
                    handled = IDOK;
                }
                MSG_ERROR | MSG_FATALEXIT => {
                    if !text.trim().is_empty() {
                        p.errors.push(text.trim().to_string());
                    }
                }
                MSG_WARNING => {}
                _ => {}
            }
        }
        (shared.repaint)();
        if shared.cancel.load(Ordering::SeqCst) && kind == MSG_PROGRESS {
            return IDCANCEL;
        }
        handled
    }

    pub fn run(
        msi: &Path,
        log: &Path,
        command_line: &str,
        progress: Arc<Mutex<Progress>>,
        cancel: Arc<AtomicBool>,
        repaint: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let shared = Box::new(Shared { progress: progress.clone(), cancel, repaint });
        let ctx = Box::into_raw(shared) as *mut c_void;
        let log_w = wide(&log.to_string_lossy());
        let pkg_w = wide(&msi.to_string_lossy());
        let cmd_w = wide(command_line);
        let code = unsafe {
            MsiSetInternalUI(INSTALLUILEVEL_NONE, std::ptr::null_mut());
            MsiEnableLogW(LOG_ALL_VERBOSE, log_w.as_ptr(), LOG_FLUSH_EACH_LINE);
            let previous = MsiSetExternalUIW(Some(handler), FILTER, ctx);
            let code = MsiInstallProductW(pkg_w.as_ptr(), cmd_w.as_ptr());
            MsiSetExternalUIW(previous, 0, std::ptr::null_mut());
            drop(Box::from_raw(ctx as *mut Shared));
            code
        };
        match code {
            0 | 3010 => Ok(()),
            c => {
                let errors = progress.lock().map(|p| p.errors.clone()).unwrap_or_default();
                Err(explain(c, &errors))
            }
        }
    }
}

/// Stand-in used when building on Linux for previews: simulates an install.
#[cfg(not(windows))]
mod engine {
    use super::*;

    pub fn run(
        msi: &Path,
        _log: &Path,
        _command_line: &str,
        progress: Arc<Mutex<Progress>>,
        cancel: Arc<AtomicBool>,
        repaint: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        let _ = msi;
        let actions = [
            "Action 1: FindRelatedProducts. x",
            "Action 1: InstallInitialize. x",
            "Action 1: RemoveExistingProducts. x",
            "Action 1: InstallFiles. x",
            "Action 1: CreateShortcuts. x",
            "Action 1: WriteRegistryValues. x",
            "Action 1: RegisterProduct. x",
        ];
        if let Ok(mut p) = progress.lock() {
            p.progress_message("1: 0 2: 100 3: 0 4: 0");
        }
        for a in actions {
            if cancel.load(Ordering::SeqCst) {
                return Err(explain(1602, &[]));
            }
            if let Ok(mut p) = progress.lock() {
                p.action_start(a);
                p.progress_message("1: 2 2: 14 3: 0 4: 0");
            }
            repaint();
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        Ok(())
    }
}

/* ------------------------------------------------------------ registry */

#[cfg(windows)]
mod reg {
    use std::ffi::c_void;

    const HKEY_CURRENT_USER: isize = -2147483647; // 0x80000001
    const RRF_RT_REG_SZ: u32 = 0x2;
    const RRF_RT_REG_DWORD: u32 = 0x10;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegGetValueW(
            hkey: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            value_type: *mut u32,
            data: *mut c_void,
            data_len: *mut u32,
        ) -> i32;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn get_string(key: &str, name: &str) -> Option<String> {
        let (k, n) = (wide(key), wide(name));
        let mut len: u32 = 0;
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), std::ptr::null_mut(), &mut len) != 0 {
                return None;
            }
            let mut buf = vec![0u16; len as usize / 2 + 1];
            let mut len2 = (buf.len() * 2) as u32;
            if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len2) != 0 {
                return None;
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..end]))
        }
    }

    pub fn get_dword(key: &str, name: &str) -> Option<u32> {
        let (k, n) = (wide(key), wide(name));
        let mut v: u32 = 0;
        let mut len: u32 = 4;
        unsafe {
            if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), &mut v as *mut u32 as *mut c_void, &mut len) != 0 {
                return None;
            }
        }
        Some(v)
    }
}

/// Preview stand-in: reads FLASH_SETUP_INSTALLED="version|folder" to fake an earlier install.
#[cfg(not(windows))]
mod reg {
    fn fake() -> Option<(String, String)> {
        let v = std::env::var("FLASH_SETUP_INSTALLED").ok()?;
        let (a, b) = v.split_once('|')?;
        Some((a.to_string(), b.to_string()))
    }
    pub fn get_string(_key: &str, name: &str) -> Option<String> {
        let (v, f) = fake()?;
        match name {
            "Version" => Some(v),
            "Folder" => Some(f),
            _ => None,
        }
    }
    pub fn get_dword(_key: &str, _name: &str) -> Option<u32> {
        fake().map(|_| 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        use std::cmp::Ordering::*;
        assert_eq!(compare_versions("2.1.0", "2.0.9"), Greater);
        assert_eq!(compare_versions("2.1", "2.1.0"), Equal);
        assert_eq!(compare_versions("2.10.0", "2.9.0"), Greater);
    }

    #[test]
    fn progress_protocol() {
        let mut p = Progress::default();
        // preparing the script
        p.progress_message("1: 0 2: 200 3: 0 4: 1 ");
        p.progress_message("1: 2 2: 100 3: 0 4: 0 ");
        assert!((p.fraction - 0.05).abs() < 1e-4, "{}", p.fraction);
        // running it
        p.progress_message("1: 0 2: 100 3: 0 4: 0 ");
        p.progress_message("1: 1 2: 10 3: 1 4: 0 ");
        p.action_start("Action 18:02:12: InstallFiles. Copying new files");
        for _ in 0..5 {
            p.action_data();
        }
        assert!((p.fraction - (0.1 + 0.9 * 0.5)).abs() < 1e-4, "{}", p.fraction);
        assert_eq!(p.steps, vec!["Copying program files"]);
    }

    #[test]
    fn command_line() {
        let o = Options { folder: r"C:\Users\A\AppData\Local\Programs\Flash Metadata Editor\".into(), start_menu: true, desktop: false, context_menu: true };
        assert_eq!(
            o.command_line(),
            r#"INSTALLFOLDER="C:\Users\A\AppData\Local\Programs\Flash Metadata Editor\" ADDLOCAL=Main,StartMenu,ContextMenu REBOOT=ReallySuppress"#
        );
    }
}
