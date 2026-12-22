//! User settings, kept in the registry under HKEY_CURRENT_USER\Software\Flash
//! Metadata Editor, so the app never writes a settings file next to itself.
//! (On other systems: ~/.config/flash-metadata-editor/settings.)
//! Settings from Flash MKV Editor (this app's earlier name) carry over.

use std::path::{Path, PathBuf};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeMode {
    Auto,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn key(self) -> &'static str {
        match self {
            ThemeMode::Auto => "auto",
            ThemeMode::Light => "light",
            ThemeMode::Dark => "dark",
        }
    }
    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            _ => ThemeMode::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Auto => "Auto",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }
    pub fn next(self) -> Self {
        match self {
            ThemeMode::Auto => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::Auto,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolsMode {
    /// the copy of MKVToolNix that comes with the app
    BuiltIn,
    /// an installed MKVToolNix (Program Files or PATH)
    Installed,
    /// a folder the user picked
    Custom,
}

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: ThemeMode,
    pub tools_mode: ToolsMode,
    /// folder containing mkvpropedit, for ToolsMode::Custom
    pub tools_dir: String,
    pub last_folder: String,
    /// Fill the track pages with the first file's current track settings.
    pub auto_fill: bool,
    pub include_subfolders: bool,
    /// file extensions picked up when adding folders
    pub file_types: Vec<String>,
    pub files_at_once: usize,
    pub keep_dates: bool,
    pub taskbar_progress: bool,
    pub notify: bool,
    pub preview_first: bool,
    pub warn_on_close: bool,
    /// 0 = keep forever
    pub backup_days: u32,
    pub check_updates: bool,
    /// language codes starred in the language lists
    pub favourites: Vec<String>,
    /// recently chosen language codes, newest first
    pub recent: Vec<String>,
    /// "x,y,w,h,maximised" in points
    pub window: String,
    pub last_page: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Auto,
            tools_mode: ToolsMode::BuiltIn,
            tools_dir: String::new(),
            last_folder: String::new(),
            auto_fill: true,
            include_subfolders: true,
            file_types: crate::model::ALL_EXTS.iter().map(|s| s.to_string()).collect(),
            files_at_once: 2,
            keep_dates: true,
            taskbar_progress: true,
            notify: true,
            preview_first: true,
            warn_on_close: true,
            backup_days: 30,
            check_updates: true,
            favourites: vec!["eng".into()],
            recent: Vec::new(),
            window: String::new(),
            last_page: String::new(),
        }
    }
}

fn list(v: &str) -> Vec<String> {
    v.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

fn flag(v: Option<String>, default: bool) -> bool {
    v.map(|v| v.trim() != "0").unwrap_or(default)
}

impl Settings {
    pub fn load() -> Self {
        let d = Settings::default();
        let g = store::get;
        let mut s = Settings {
            theme: g("Theme").map(|v| ThemeMode::from_key(&v)).unwrap_or(d.theme),
            tools_mode: match g("ToolsMode").as_deref() {
                Some("installed") => ToolsMode::Installed,
                Some("custom") => ToolsMode::Custom,
                _ => ToolsMode::BuiltIn,
            },
            tools_dir: g("ToolsFolder").unwrap_or_default(),
            last_folder: g("LastFolder").unwrap_or_default(),
            auto_fill: flag(g("AutoFill"), d.auto_fill),
            include_subfolders: flag(g("IncludeSubfolders"), d.include_subfolders),
            file_types: g("FileTypes").map(|v| list(&v)).unwrap_or(d.file_types),
            files_at_once: g("FilesAtOnce").and_then(|v| v.trim().parse().ok()).filter(|n| [1, 2, 4].contains(n)).unwrap_or(d.files_at_once),
            keep_dates: flag(g("KeepDates"), d.keep_dates),
            taskbar_progress: flag(g("TaskbarProgress"), d.taskbar_progress),
            notify: flag(g("Notify"), d.notify),
            preview_first: flag(g("PreviewFirst"), d.preview_first),
            warn_on_close: flag(g("WarnOnClose"), d.warn_on_close),
            backup_days: g("BackupDays").and_then(|v| v.trim().parse().ok()).unwrap_or(d.backup_days),
            check_updates: flag(g("CheckUpdates"), d.check_updates),
            favourites: g("FavouriteLanguages").map(|v| list(&v)).unwrap_or(d.favourites),
            recent: g("RecentLanguages").map(|v| list(&v)).unwrap_or_default(),
            window: g("Window").unwrap_or_default(),
            last_page: g("LastPage").unwrap_or_default(),
        };
        // Flash MKV Editor kept a path to mkvpropedit.exe
        if g("ToolsMode").is_none() {
            if let Some(old) = g("MkvpropeditPath").filter(|v| !v.trim().is_empty()) {
                if let Some(dir) = Path::new(old.trim()).parent() {
                    s.tools_mode = ToolsMode::Custom;
                    s.tools_dir = dir.to_string_lossy().to_string();
                }
            }
        }
        s
    }

    pub fn pairs(&self) -> Vec<(&'static str, String)> {
        let b = |v: bool| if v { "1".to_string() } else { "0".to_string() };
        vec![
            ("Theme", self.theme.key().to_string()),
            (
                "ToolsMode",
                match self.tools_mode {
                    ToolsMode::BuiltIn => "builtin",
                    ToolsMode::Installed => "installed",
                    ToolsMode::Custom => "custom",
                }
                .to_string(),
            ),
            ("ToolsFolder", self.tools_dir.clone()),
            ("LastFolder", self.last_folder.clone()),
            ("AutoFill", b(self.auto_fill)),
            ("IncludeSubfolders", b(self.include_subfolders)),
            ("FileTypes", self.file_types.join(",")),
            ("FilesAtOnce", self.files_at_once.to_string()),
            ("KeepDates", b(self.keep_dates)),
            ("TaskbarProgress", b(self.taskbar_progress)),
            ("Notify", b(self.notify)),
            ("PreviewFirst", b(self.preview_first)),
            ("WarnOnClose", b(self.warn_on_close)),
            ("BackupDays", self.backup_days.to_string()),
            ("CheckUpdates", b(self.check_updates)),
            ("FavouriteLanguages", self.favourites.join(",")),
            ("RecentLanguages", self.recent.join(",")),
            ("Window", self.window.clone()),
            ("LastPage", self.last_page.clone()),
        ]
    }

    pub fn save(&self) {
        for (k, v) in self.pairs() {
            store::set(k, &v);
        }
    }

    /// Apply values from an exported settings file.
    pub fn import(&mut self, pairs: &[(String, String)]) {
        for (k, v) in pairs {
            if k != "Window" {
                store::set(k, v);
            }
        }
        let window = std::mem::take(&mut self.window);
        *self = Settings::load();
        self.window = window;
    }

    /// Remember a chosen language (newest first, at most 6).
    pub fn used_language(&mut self, code: &str) {
        self.recent.retain(|c| c != code);
        self.recent.insert(0, code.to_string());
        self.recent.truncate(6);
    }

    pub fn wants_ext(&self, p: &Path) -> bool {
        p.extension()
            .and_then(|e| e.to_str())
            .map(|e| self.file_types.iter().any(|t| t.eq_ignore_ascii_case(e)))
            .unwrap_or(false)
    }
}

/// Presets are kept in the registry too, as one JSON text.
pub fn load_presets_text() -> Option<String> {
    store::get("Presets")
}

pub fn save_presets_text(text: &str) {
    store::set("Presets", text);
}

/// Look in the usual MKVToolNix install folders, then on PATH. Returns the folder.
pub fn detect_installed() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "mkvpropedit.exe" } else { "mkvpropedit" };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Ok(v) = std::env::var(var) {
                dirs.push(PathBuf::from(v).join("MKVToolNix"));
            }
        }
        if let Ok(v) = std::env::var("LOCALAPPDATA") {
            dirs.push(PathBuf::from(v).join("Programs").join("MKVToolNix"));
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs.into_iter().find(|d| d.join(exe).is_file())
}

/// The MKVToolNix that comes with the app (a "mkvtoolnix" folder next to the .exe).
pub fn builtin_dir() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "mkvpropedit.exe" } else { "mkvpropedit" };
    let d = crate::winutil::exe_dir()?.join("mkvtoolnix");
    d.join(exe).is_file().then_some(d)
}

#[cfg(windows)]
mod store {
    use std::ffi::c_void;

    type Hkey = isize;
    const HKEY_CURRENT_USER: Hkey = -2147483647; // 0x80000001
    const REG_SZ: u32 = 1;
    const RRF_RT_REG_SZ: u32 = 0x0000_0002;
    const SUBKEY: &str = "Software\\Flash Metadata Editor";
    /// where Flash MKV Editor (this app's earlier name) kept its settings
    const OLD_SUBKEY: &str = "Software\\Flash MKV Editor";

    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(
            hkey: Hkey,
            sub_key: *const u16,
            value_name: *const u16,
            value_type: u32,
            data: *const c_void,
            data_len: u32,
        ) -> i32;
        fn RegGetValueW(
            hkey: Hkey,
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

    /// Read a value, falling back to the earlier name's key so settings carry over.
    pub fn get(name: &str) -> Option<String> {
        get_from(SUBKEY, name).or_else(|| get_from(OLD_SUBKEY, name))
    }

    fn get_from(subkey: &str, name: &str) -> Option<String> {
        let key = wide(subkey);
        let val = wide(name);
        let mut len: u32 = 0;
        unsafe {
            if RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                val.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut len,
            ) != 0
            {
                return None;
            }
            let mut buf = vec![0u16; (len as usize / 2) + 1];
            let mut len2 = (buf.len() * 2) as u32;
            if RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                val.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut c_void,
                &mut len2,
            ) != 0
            {
                return None;
            }
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(String::from_utf16_lossy(&buf[..end]))
        }
    }

    pub fn set(name: &str, value: &str) {
        let key = wide(SUBKEY);
        let val = wide(name);
        let data = wide(value);
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                val.as_ptr(),
                REG_SZ,
                data.as_ptr() as *const c_void,
                (data.len() * 2) as u32,
            );
        }
    }
}

#[cfg(not(windows))]
mod store {
    use std::path::PathBuf;

    fn base() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    }

    fn file() -> Option<PathBuf> {
        Some(base()?.join("flash-metadata-editor").join("settings"))
    }

    fn read_all() -> Vec<(String, String)> {
        let Some(f) = file() else { return Vec::new() };
        // first run after the rename: start from Flash MKV Editor's settings
        let f = if f.is_file() { f } else { base().map(|b| b.join("flash-mkv-editor").join("settings")).unwrap_or(f) };
        std::fs::read_to_string(f)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
            .collect()
    }

    pub fn get(name: &str) -> Option<String> {
        read_all().into_iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    pub fn set(name: &str, value: &str) {
        let Some(f) = file() else { return };
        let mut all = read_all();
        all.retain(|(k, _)| k != name);
        all.push((name.to_string(), value.replace('\n', " ")));
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let text: String = all.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        let _ = std::fs::write(f, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // on Windows this would overwrite your real settings in the registry
    #[cfg(not(windows))]
    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("fme-test-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        let mut s = Settings::default();
        s.theme = ThemeMode::Dark;
        s.tools_mode = ToolsMode::Custom;
        s.tools_dir = "/x".into();
        s.auto_fill = false;
        s.files_at_once = 4;
        s.favourites = vec!["eng".into(), "jpn".into()];
        s.save();
        let l = Settings::load();
        assert_eq!(l.theme, ThemeMode::Dark);
        assert_eq!(l.tools_mode, ToolsMode::Custom);
        assert_eq!(l.tools_dir, "/x");
        assert!(!l.auto_fill);
        assert_eq!(l.files_at_once, 4);
        assert_eq!(l.favourites, vec!["eng", "jpn"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
