//! The Flash Metadata Editor window: navigation, the file list, the bottom bar,
//! processing, undo, presets, update checks and closing safely.

mod helpers;
mod pages;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use eframe::egui::{
    self, vec2, Align, Align2, Area, CentralPanel, Color32, ColorImage, Frame, Id, Key, LayerId, Layout, Margin, Order, Pos2,
    Rect, RichText, Rounding, Sense, Shape, SidePanel, Stroke, TextureHandle, TextureOptions, ThemePreference,
    TopBottomPanel, Ui,
};

use crate::backup::{self, Batch};
use crate::data::{LANGUAGES, MIME_TYPES};
use crate::model::{AddAttachment, AttachmentInfo, AttachmentMatch, Changes, DeleteAttachment, Format, ReplaceAttachment, TrackKind};
use crate::plan::{self, FilePlan, Langs};
use crate::probe::{FileInfo, Prober};
use crate::runner::{LogKind, Msg, Options, Runner, Status, Task};
use crate::search::Index;
use crate::settings::{self as cfg, Settings, ThemeMode};
use crate::state::{self, LangMap, Preset};
use crate::theme::{self, font, font_semibold, palette, Palette};
use crate::titlebar;
use crate::tools::{self, Tools};
use crate::update::{self, Release};
use crate::widgets::{self as w, ButtonKind, Icon, Picker};
use crate::winutil;

use helpers::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    Files,
    General,
    Video,
    Audio,
    Subtitles,
    Attachments,
    Preview,
    Output,
    Settings,
    About,
}

impl Page {
    fn key(self) -> &'static str {
        match self {
            Page::Files => "files",
            Page::General => "general",
            Page::Video => "video",
            Page::Audio => "audio",
            Page::Subtitles => "subtitles",
            Page::Attachments => "attachments",
            Page::Preview => "preview",
            Page::Output => "output",
            Page::Settings => "settings",
            Page::About => "about",
        }
    }
    fn from_key(k: &str) -> Page {
        match k {
            "general" => Page::General,
            "video" => Page::Video,
            "audio" => Page::Audio,
            "subtitles" => Page::Subtitles,
            "attachments" => Page::Attachments,
            "output" => Page::Output,
            "settings" => Page::Settings,
            "about" => Page::About,
            _ => Page::Files,
        }
    }
}

/// Current details of a file.
#[derive(Clone)]
enum ProbeState {
    Pending,
    Done(FileInfo),
    Failed(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatusKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RunKind {
    Edit,
    Undo,
}

/// A batch being processed (or undone).
struct RunState {
    kind: RunKind,
    batch: Batch,
    done: usize,
    total: usize,
    ok: usize,
    warnings: usize,
    errors: usize,
    changed: Vec<PathBuf>,
}

/// A folder being searched for files in the background.
struct Scan {
    rx: Receiver<Option<Vec<PathBuf>>>,
    cancel: Arc<AtomicBool>,
    found: usize,
}

#[derive(Default)]
struct UpdateState {
    rx: Option<Receiver<Result<Release, String>>>,
    result: Option<Result<Release, String>>,
    checked_at: Option<u64>,
    download_rx: Option<Receiver<Result<PathBuf, String>>>,
    download_error: Option<String>,
}

pub struct App {
    settings: Settings,
    applied_theme: Option<ThemeMode>,
    page: Page,
    last_page: Page,

    files: Vec<PathBuf>,
    selected: BTreeSet<usize>,
    anchor: Option<usize>,
    /// row being dragged to a new position
    drag: Option<usize>,
    drop_at: Option<usize>,
    scan: Option<Scan>,

    ch: Changes,
    cur_track: [usize; 3],

    att_tab: usize,
    add_form: AddAttachment,
    add_edit: Option<usize>,
    rep_form: ReplaceAttachment,
    rep_edit: Option<usize>,
    del_form: DeleteAttachment,
    del_edit: Option<usize>,

    log: Vec<(LogKind, String)>,
    runner: Option<Runner>,
    run: Option<RunState>,
    status: Option<(StatusKind, String)>,
    /// changes before "Clear all", so they can be brought back
    cleared: Option<Changes>,

    picker: Picker,
    lang_names: Vec<&'static str>,
    lang_codes: Vec<&'static str>,
    lang_index: Option<Index>,
    mime_names: Vec<&'static str>,
    mime_index: Option<Index>,
    und: usize,

    icon_tex: Option<TextureHandle>,
    logo_tex: Option<TextureHandle>,
    tools: Tools,
    tools_version: Option<String>,
    version_rx: Option<Receiver<Option<String>>>,

    prober: Prober,
    probes: HashMap<PathBuf, ProbeState>,
    inbox: Option<crate::instance::Inbox>,
    filled_from: Option<PathBuf>,

    presets: Vec<Preset>,
    preset: Option<usize>,
    preset_menu: bool,
    save_preset: Option<String>,

    batches: Vec<Batch>,
    update: UpdateState,
    close_dialog: bool,
    closing: bool,
}

fn empty_add() -> AddAttachment {
    AddAttachment { file: String::new(), info: AttachmentInfo::default() }
}
fn empty_rep() -> ReplaceAttachment {
    ReplaceAttachment { by: AttachmentMatch::Name, original: String::new(), file: String::new(), info: AttachmentInfo::default() }
}
fn empty_del() -> DeleteAttachment {
    DeleteAttachment { by: AttachmentMatch::Name, value: String::new() }
}

fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
    eframe::icon_data::from_png_bytes(png).ok().map(|d| {
        let img = ColorImage::from_rgba_unmultiplied([d.width as usize, d.height as usize], &d.rgba);
        ctx.load_texture(name, img, TextureOptions::LINEAR)
    })
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>, inbox: Option<crate::instance::Inbox>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        theme::install_styles(ctx);

        let lang_names: Vec<&'static str> = LANGUAGES.iter().map(|l| l.0).collect();
        let lang_codes: Vec<&'static str> = LANGUAGES.iter().map(|l| l.1).collect();
        let und = lang_codes.iter().position(|c| *c == "und").unwrap_or(0);
        let mime_names: Vec<&'static str> = MIME_TYPES.iter().copied().filter(|m| !m.is_empty()).collect();

        let repaint_ctx = ctx.clone();
        let prober = Prober::start(move || repaint_ctx.request_repaint());
        let settings = Settings::load();
        let tools = Tools::resolve(&settings);

        // tidy old undo backups without holding up the window
        let days = settings.backup_days;
        let put_back = backup::recover();
        std::thread::spawn(move || backup::clean_up(days));

        let mut app = Self {
            page: Page::from_key(&settings.last_page),
            last_page: Page::Files,
            applied_theme: None,
            files: Vec::new(),
            selected: BTreeSet::new(),
            anchor: None,
            drag: None,
            drop_at: None,
            scan: None,
            ch: Changes::new(und),
            cur_track: [0; 3],
            att_tab: 0,
            add_form: empty_add(),
            add_edit: None,
            rep_form: empty_rep(),
            rep_edit: None,
            del_form: empty_del(),
            del_edit: None,
            log: Vec::new(),
            runner: None,
            run: None,
            status: None,
            cleared: None,
            picker: Picker::default(),
            lang_names,
            lang_codes,
            lang_index: None,
            mime_names,
            mime_index: None,
            und,
            icon_tex: texture(ctx, "app-icon", include_bytes!("../../assets/icon-32.png")),
            logo_tex: texture(ctx, "app-logo", include_bytes!("../../assets/icon-256.png")),
            tools,
            tools_version: None,
            version_rx: None,
            prober,
            probes: HashMap::new(),
            inbox,
            filled_from: None,
            presets: Vec::new(),
            preset: None,
            preset_menu: false,
            save_preset: None,
            batches: backup::list(20),
            update: UpdateState::default(),
            close_dialog: false,
            closing: false,
            settings,
        };
        if matches!(app.page, Page::Preview) {
            app.page = Page::Files;
        }
        app.presets = cfg::load_presets_text().map(|t| state::presets_from(&t, &app.lang_map())).unwrap_or_default();
        if let Some(inbox) = &app.inbox {
            let c = ctx.clone();
            inbox.set_waker(move || c.request_repaint());
        }
        app.refresh_tools_version(ctx);
        if app.settings.check_updates {
            app.check_for_updates(ctx);
        }
        if !args.is_empty() {
            app.add_paths(args, ctx);
        }
        if !put_back.is_empty() {
            for v in &put_back {
                app.log.push((LogKind::Warning, format!("Its last edit was cut off, so it was put back as it was before: {}", v.display())));
            }
            let n = put_back.len();
            app.status = Some((StatusKind::Info, format!("{n} video{} put back: the last edit was cut off before it finished", plural(n))));
        }
        app
    }

    /* --------------------------------------------------------- languages */

    fn langs(&self) -> Langs<'_> {
        Langs { codes: &self.lang_codes, names: &self.lang_names }
    }

    fn lang_map(&self) -> LangMap<'_> {
        LangMap { codes: &self.lang_codes }
    }

    fn code_fn(&self, i: usize) -> String {
        self.lang_codes.get(i).map(|c| c.to_string()).unwrap_or_else(|| "und".into())
    }

    fn lang_name(&self, code: &str) -> String {
        self.langs().name(code)
    }

    fn lang_index_of(&self, code: &str) -> usize {
        self.lang_codes
            .iter()
            .position(|c| *c == code)
            .or_else(|| self.lang_codes.iter().position(|c| crate::model::same_language(c, code)))
            .unwrap_or(self.und)
    }

    /// The search index is only built when a language list is first opened.
    fn ensure_indexes(&mut self) {
        if self.lang_index.is_none() && matches!(self.page, Page::Video | Page::Audio | Page::Subtitles) {
            self.lang_index = Some(Index::new(self.lang_names.iter().copied()));
        }
        if self.mime_index.is_none() && self.page == Page::Attachments {
            self.mime_index = Some(Index::new(self.mime_names.iter().copied()));
        }
    }

    fn sync_favourites(&mut self) {
        self.picker.favs = self.settings.favourites.iter().map(|c| self.lang_index_of(c)).collect();
        self.picker.recent = self.settings.recent.iter().map(|c| self.lang_index_of(c)).collect();
    }

    fn after_pickers(&mut self) {
        if let Some(i) = self.picker.fav_clicked.take() {
            let code = self.code_fn(i);
            if let Some(p) = self.settings.favourites.iter().position(|c| *c == code) {
                self.settings.favourites.remove(p);
            } else {
                self.settings.favourites.push(code);
            }
            self.settings.save();
            self.sync_favourites();
        }
    }

    /// A language was chosen in a list: remember it as recent.
    fn used_language(&mut self, i: usize) {
        let code = self.code_fn(i);
        self.settings.used_language(&code);
        self.settings.save();
    }

    /* ------------------------------------------------------------- tools */

    fn refresh_tools_version(&mut self, ctx: &egui::Context) {
        self.tools = Tools::resolve(&self.settings);
        self.tools_version = None;
        let Some(dir) = self.tools.dir.clone() else {
            self.version_rx = None;
            return;
        };
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(tools::version(&dir));
            c.request_repaint();
        });
        self.version_rx = Some(rx);
    }

    fn mkvmerge(&self) -> String {
        self.tools.exe("mkvmerge")
    }

    /* ------------------------------------------------------------- files */

    fn add_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let mut dirs = Vec::new();
        let before = self.files.len();
        for p in paths {
            if p.is_dir() {
                dirs.push(p);
            } else if p.is_file() && Format::of(&p).is_some() {
                self.push_file(p);
            }
        }
        let added = self.files.len() - before;
        if !dirs.is_empty() {
            self.start_scan(dirs, ctx);
            if let Some(scan) = &mut self.scan {
                scan.found += added;
            }
            return;
        }
        if added > 0 {
            self.status = Some((StatusKind::Success, format!("Added {} file{}", added, plural(added))));
        } else if self.scan.is_none() {
            self.status = Some((StatusKind::Info, "No new video files found (MKV, WebM, MP4, M4V, MOV)".into()));
        }
    }

    /// Search folders on a background thread; files appear as they're found.
    fn start_scan(&mut self, dirs: Vec<PathBuf>, ctx: &egui::Context) {
        if let Some(s) = &self.scan {
            s.cancel.store(true, Ordering::SeqCst);
        }
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, deep) = (cancel.clone(), self.settings.include_subfolders);
        let wanted = self.settings.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let mut stack: Vec<PathBuf> = dirs;
            while let Some(dir) = stack.pop() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                let mut here = Vec::new();
                let mut subdirs = Vec::new();
                for e in rd.flatten() {
                    let p = e.path();
                    let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    if is_dir {
                        if deep {
                            subdirs.push(p);
                        }
                    } else if wanted.wants_ext(&p) {
                        here.push(p);
                    }
                }
                here.sort();
                subdirs.sort();
                subdirs.reverse();
                stack.extend(subdirs);
                if !here.is_empty() && tx.send(Some(here)).is_err() {
                    break;
                }
                c.request_repaint();
            }
            let _ = tx.send(None);
            c.request_repaint();
        });
        self.scan = Some(Scan { rx, cancel, found: 0 });
    }

    fn poll_scan(&mut self) {
        let Some(scan) = &mut self.scan else { return };
        let mut finished = false;
        let mut got = Vec::new();
        for m in scan.rx.try_iter() {
            match m {
                Some(files) => got.extend(files),
                None => finished = true,
            }
        }
        let cancelled = scan.cancel.load(Ordering::SeqCst);
        let before = self.files.len();
        for f in got {
            self.push_file(f);
        }
        if let Some(scan) = &mut self.scan {
            scan.found += self.files.len() - before;
            if finished || cancelled {
                let n = scan.found;
                self.status = Some(if n > 0 {
                    (StatusKind::Success, format!("Added {} file{}{}", n, plural(n), if cancelled { " (search stopped)" } else { "" }))
                } else {
                    (StatusKind::Info, "No new video files found in that folder".into())
                });
                self.scan = None;
            }
        }
    }

    fn push_file(&mut self, p: PathBuf) {
        if self.files.iter().any(|f| f == &p) {
            return;
        }
        if let Some(info) = self.prober.cached(&p) {
            self.probes.insert(p.clone(), ProbeState::Done(info));
        } else {
            self.request_probe(p.clone());
        }
        self.files.push(p);
    }

    fn request_probe(&mut self, p: PathBuf) {
        let exe = self.mkvmerge();
        self.probes.insert(p.clone(), ProbeState::Pending);
        self.prober.request(&exe, p);
    }

    /// Read files again (after processing, or when MKVToolNix changes).
    fn reprobe(&mut self, files: Vec<PathBuf>) {
        for f in files {
            self.prober.forget(&f);
            if self.files.contains(&f) {
                self.request_probe(f);
            }
        }
        self.filled_from = None;
    }

    fn poll_probes(&mut self) {
        let results: Vec<_> = self.prober.rx.try_iter().collect();
        for (path, st, r) in results {
            let state = match r {
                Ok(info) => {
                    self.prober.remember(&path, st, &info);
                    ProbeState::Done(info)
                }
                Err(e) => ProbeState::Failed(e),
            };
            self.probes.insert(path, state);
        }
    }

    fn info(&self, p: &Path) -> Option<&FileInfo> {
        match self.probes.get(p) {
            Some(ProbeState::Done(i)) => Some(i),
            _ => None,
        }
    }

    fn pending_count(&self) -> usize {
        self.files.iter().filter(|f| matches!(self.probes.get(*f), Some(ProbeState::Pending) | None)).count()
    }

    /// Fill the track pages with the first file's current values. Only fields whose
    /// switch is off are touched, so nothing is written unless you turn it on.
    fn autofill(&mut self) {
        if !self.settings.auto_fill {
            return;
        }
        let Some(first) = self.files.first().cloned() else {
            self.filled_from = None;
            return;
        };
        if self.filled_from.as_ref() == Some(&first) {
            return;
        }
        let Some(info) = self.info(&first).cloned() else { return };
        for (k, kind) in plan::KINDS.iter().enumerate() {
            let infos = info.of_kind(*kind);
            while self.ch.kinds[k].tracks.len() < infos.len() {
                self.ch.kinds[k].tracks.push(crate::model::Track::new(self.und));
            }
            for (n, ti) in infos.iter().enumerate() {
                let lang = self.lang_index_of(&ti.language);
                let t = &mut self.ch.kinds[k].tracks[n];
                if !t.set_language {
                    t.language = lang;
                }
                if !t.set_name {
                    t.name.text = ti.name.clone();
                }
                if !t.enabled.set {
                    t.enabled.value = ti.enabled;
                }
                if !t.default.set {
                    t.default.value = ti.default;
                }
                if !t.forced.set {
                    t.forced.value = ti.forced;
                }
            }
        }
        self.filled_from = Some(first);
    }

    /// One-line description of a file's tracks.
    fn summary(&self, info: &FileInfo) -> String {
        let mut parts = Vec::new();
        for (kind, label) in [(TrackKind::Video, "Video"), (TrackKind::Audio, "Audio"), (TrackKind::Subtitle, "Subs")] {
            let ts = info.of_kind(kind);
            if ts.is_empty() {
                continue;
            }
            let items: Vec<String> = ts
                .iter()
                .map(|t| {
                    let mut s = if kind == TrackKind::Video { t.format() } else { self.lang_name(&t.language) };
                    if kind == TrackKind::Audio && !t.name.is_empty() && !s.contains(&t.name) {
                        s.push_str(&format!(" \"{}\"", short(&t.name, 22)));
                    }
                    let mut flags = Vec::new();
                    if t.default && kind != TrackKind::Video {
                        flags.push(if info.format == Format::Mp4 { "enabled" } else { "default" });
                    }
                    if t.forced {
                        flags.push("forced");
                    }
                    if !flags.is_empty() {
                        s.push_str(&format!(" ({})", flags.join(", ")));
                    }
                    s
                })
                .collect();
            parts.push(format!("{label}: {}", items.join(", ")));
        }
        if parts.is_empty() {
            "No tracks".into()
        } else {
            parts.join("   ·   ")
        }
    }

    fn remember_folder(&mut self, p: &Path) {
        let dir = if p.is_dir() { Some(p.to_path_buf()) } else { p.parent().map(|d| d.to_path_buf()) };
        if let Some(d) = dir {
            self.settings.last_folder = d.to_string_lossy().to_string();
            self.settings.save();
        }
    }

    fn dialog(&self) -> rfd::FileDialog {
        let mut d = rfd::FileDialog::new();
        if !self.settings.last_folder.is_empty() && Path::new(&self.settings.last_folder).is_dir() {
            d = d.set_directory(&self.settings.last_folder);
        }
        d
    }

    fn pick_video_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = self
            .dialog()
            .set_title("Add video files")
            .add_filter("Video files (MKV, WebM, MP4, M4V, MOV)", crate::model::ALL_EXTS)
            .add_filter("All files", &["*"])
            .pick_files()
        {
            if let Some(f) = files.first() {
                self.remember_folder(f);
            }
            self.add_paths(files, ctx);
        }
    }

    fn pick_video_folder(&mut self, ctx: &egui::Context) {
        if let Some(dir) = self.dialog().set_title("Add a folder of video files").pick_folder() {
            self.remember_folder(&dir);
            self.add_paths(vec![dir], ctx);
        }
    }

    fn pick_any_file(&mut self, title: &str, filter: Option<(&str, &[&str])>) -> Option<String> {
        let mut d = self.dialog().set_title(title);
        if let Some((name, exts)) = filter {
            d = d.add_filter(name, exts).add_filter("All files", &["*"]);
        }
        let f = d.pick_file()?;
        self.remember_folder(&f);
        Some(f.to_string_lossy().to_string())
    }

    fn move_selected(&mut self, how: i32) {
        if self.selected.is_empty() {
            return;
        }
        let sel: Vec<usize> = self.selected.iter().copied().collect();
        let picked: Vec<PathBuf> = sel.iter().map(|&i| self.files[i].clone()).collect();
        match how {
            -2 | 2 => {
                let rest: Vec<PathBuf> =
                    self.files.iter().enumerate().filter(|(i, _)| !self.selected.contains(i)).map(|(_, f)| f.clone()).collect();
                let n = picked.len();
                self.files = if how == -2 { picked.into_iter().chain(rest).collect() } else { rest.into_iter().chain(picked).collect() };
                let start = if how == -2 { 0 } else { self.files.len() - n };
                self.selected = (start..start + n).collect();
            }
            -1 => {
                if sel[0] == 0 {
                    return;
                }
                for &i in &sel {
                    self.files.swap(i, i - 1);
                }
                self.selected = sel.iter().map(|i| i - 1).collect();
            }
            _ => {
                if *sel.last().unwrap() + 1 >= self.files.len() {
                    return;
                }
                for &i in sel.iter().rev() {
                    self.files.swap(i, i + 1);
                }
                self.selected = sel.iter().map(|i| i + 1).collect();
            }
        }
    }

    /// Drag and drop within the list: move row `from` so it lands before `to`.
    fn move_row(&mut self, from: usize, to: usize) {
        if from >= self.files.len() || to > self.files.len() || to == from || to == from + 1 {
            return;
        }
        let f = self.files.remove(from);
        let dest = if to > from { to - 1 } else { to };
        self.files.insert(dest, f);
        self.selected = [dest].into_iter().collect();
        self.anchor = Some(dest);
    }

    fn remove_selected(&mut self) {
        let sel = std::mem::take(&mut self.selected);
        let mut i = 0;
        self.files.retain(|_| {
            let keep = !sel.contains(&i);
            i += 1;
            keep
        });
        self.anchor = None;
    }

    /* ------------------------------------------------------- processing */

    fn running(&self) -> bool {
        self.runner.is_some()
    }

    fn plans(&self) -> Vec<FilePlan> {
        let info = |p: &Path| -> Option<Result<FileInfo, String>> {
            match self.probes.get(p) {
                Some(ProbeState::Done(i)) => Some(Ok(i.clone())),
                Some(ProbeState::Failed(e)) => Some(Err(e.clone())),
                _ => None,
            }
        };
        plan::plan_all(&self.files, &info, &self.ch, &self.langs())
    }

    /// What kinds of things a batch changes, e.g. "title, audio, tags, cover art".
    fn what_changes(&self) -> String {
        let c = &self.ch;
        let mut w = Vec::new();
        if c.general.set_title {
            w.push("title");
        }
        if c.kinds[0].change_count() > 0 {
            w.push("video");
        }
        if c.kinds[1].change_count() > 0 {
            w.push("audio");
        }
        if c.kinds[2].change_count() > 0 {
            w.push("subtitles");
        }
        if c.meta.set || c.general.tags.set {
            w.push("tags");
        }
        if c.cover.set {
            w.push("cover art");
        }
        if c.general.chapters.set {
            w.push("chapters");
        }
        if c.attachment_count() > 0 {
            w.push("attachments");
        }
        if c.general.set_extra {
            w.push("extra parameters");
        }
        w.join(", ")
    }

    /// Process files button: preview first (if that's switched on), then run.
    fn process_clicked(&mut self, ctx: &egui::Context) {
        if self.files.is_empty() {
            self.status = Some((StatusKind::Error, "Add some video files first".into()));
            self.page = Page::Files;
            return;
        }
        if self.ch.count() == 0 {
            self.status = Some((StatusKind::Error, "Nothing to change yet: turn on an option in General, a track page or Attachments".into()));
            return;
        }
        let pending = self.pending_count();
        if pending > 0 {
            self.status = Some((StatusKind::Info, format!("Still reading {} file{}, one moment…", pending, plural(pending))));
            return;
        }
        if self.settings.preview_first && self.page != Page::Preview {
            self.page = Page::Preview;
            self.status = Some((StatusKind::Info, "Check the changes below, then press Process files".into()));
            return;
        }
        self.start_processing(ctx);
    }

    fn start_processing(&mut self, ctx: &egui::Context) {
        let plans: Vec<FilePlan> = self.plans().into_iter().filter(|p| p.will_change()).collect();
        if plans.is_empty() {
            self.status = Some((StatusKind::Info, "Nothing to change: every file already matches".into()));
            return;
        }
        let needs_tools = plans.iter().any(|p| p.format == Some(Format::Matroska));
        if needs_tools && !self.tools.found() {
            self.status = Some((StatusKind::Error, "MKVToolNix wasn't found, so MKV files can't be edited. Check Settings.".into()));
            self.page = Page::Settings;
            return;
        }
        let changes: usize = plans.iter().map(|p| p.lines.len()).sum();
        let n = plans.len();
        let batch = Batch::new(format!("{} file{} · {} change{} · {}", n, plural(n), changes, plural(changes), self.what_changes()), changes);
        if let Err(e) = batch.save() {
            self.status = Some((StatusKind::Error, format!("Couldn't create the undo backup folder ({e}), so nothing was changed")));
            return;
        }
        let tasks: Vec<Task> =
            plans.into_iter().enumerate().map(|(i, plan)| Task::Edit { plan, data: format!("f{i}") }).collect();
        self.log.clear();
        self.log.push((LogKind::Info, format!("Processing {} file{}, {} at a time", n, plural(n), self.settings.files_at_once.min(n))));
        let opts = Options { tools: self.tools.clone(), keep_dates: self.settings.keep_dates, backup_dir: batch.dir() };
        let c = ctx.clone();
        self.runner = Some(Runner::start(tasks, self.settings.files_at_once, opts, move || c.request_repaint()));
        self.run = Some(RunState { kind: RunKind::Edit, batch, done: 0, total: n, ok: 0, warnings: 0, errors: 0, changed: Vec::new() });
        self.status = None;
        self.page = Page::Output;
        if self.settings.taskbar_progress {
            winutil::taskbar_progress(Some((0, n as u64)), false);
        }
    }

    fn start_undo(&mut self, batch: Batch, ctx: &egui::Context) {
        if self.running() {
            return;
        }
        let dir = batch.dir();
        let tasks: Vec<Task> =
            batch.files.iter().filter(|f| f.ok && !f.undone).map(|r| Task::Undo { record: r.clone(), dir: dir.clone() }).collect();
        if tasks.is_empty() {
            return;
        }
        let needs_tools = batch.files.iter().any(|f| f.format == Format::Matroska && f.ok && !f.undone);
        if needs_tools && !self.tools.found() {
            self.status = Some((StatusKind::Error, "MKVToolNix is needed to undo MKV changes. Check Settings.".into()));
            return;
        }
        let n = tasks.len();
        self.log.clear();
        self.log.push((LogKind::Info, format!("Undoing: {}", batch.summary)));
        let opts = Options { tools: self.tools.clone(), keep_dates: self.settings.keep_dates, backup_dir: dir };
        let c = ctx.clone();
        self.runner = Some(Runner::start(tasks, self.settings.files_at_once, opts, move || c.request_repaint()));
        self.run = Some(RunState { kind: RunKind::Undo, batch, done: 0, total: n, ok: 0, warnings: 0, errors: 0, changed: Vec::new() });
        self.status = None;
    }

    fn poll_runner(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.runner else { return };
        let msgs: Vec<Msg> = r.rx.try_iter().collect();
        let mut finished = None;
        for m in msgs {
            let Some(run) = &mut self.run else { break };
            match m {
                Msg::Started { .. } => {}
                Msg::Done { index: _, file, outcome } => {
                    run.done += 1;
                    match outcome.status {
                        Status::Ok => run.ok += 1,
                        Status::Warnings => run.warnings += 1,
                        Status::Failed => run.errors += 1,
                        Status::Skipped => {}
                    }
                    if !self.log.is_empty() {
                        self.log.push((LogKind::Normal, String::new()));
                    }
                    let name = file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.log.push((LogKind::File, format!("[{}/{}]  {}", run.done, run.total, name)));
                    self.log.extend(outcome.log);
                    if let Some(rec) = outcome.record {
                        run.changed.push(rec.path.clone());
                        match run.kind {
                            RunKind::Edit => run.batch.files.push(rec),
                            RunKind::Undo => {
                                if let Some(f) = run.batch.files.iter_mut().find(|f| f.path == rec.path && f.data == rec.data) {
                                    f.undone = true;
                                }
                            }
                        }
                    }
                    run.batch.warnings = run.warnings;
                    run.batch.errors = run.errors;
                    if run.kind == RunKind::Edit {
                        let _ = run.batch.save();
                    }
                    if self.settings.taskbar_progress {
                        winutil::taskbar_progress(Some((run.done as u64, run.total as u64)), run.errors > 0);
                    }
                }
                Msg::Finished { cancelled } => finished = Some(cancelled),
            }
        }
        let Some(cancelled) = finished else { return };
        self.runner = None;
        let Some(mut run) = self.run.take() else { return };
        let verb = if run.kind == RunKind::Undo { "undone" } else { "done" };
        let n = run.ok + run.warnings;
        let summary = format!(
            "{}{} file{} {}{}{}",
            if cancelled { "Stopped. " } else { "" },
            n,
            plural(n),
            verb,
            if run.warnings > 0 { format!(", {} with warnings", run.warnings) } else { String::new() },
            if run.errors > 0 { format!(", {} failed", run.errors) } else { String::new() },
        );
        if run.kind == RunKind::Undo {
            run.batch.undone = run.batch.files.iter().filter(|f| f.ok).all(|f| f.undone);
        }
        let _ = run.batch.save();
        self.log.push((LogKind::Normal, String::new()));
        self.log.push((
            if run.errors > 0 || cancelled { LogKind::Error } else if run.warnings > 0 { LogKind::Warning } else { LogKind::Success },
            summary.clone(),
        ));
        self.status = Some((if run.errors > 0 || cancelled { StatusKind::Error } else { StatusKind::Success }, summary.clone()));
        if self.settings.taskbar_progress {
            winutil::taskbar_progress(None, false);
        }
        if self.settings.notify && !self.closing {
            let title = if run.kind == RunKind::Undo { "Undo finished" } else { "Batch finished" };
            winutil::notify(title, &summary);
        }
        self.batches = backup::list(20);
        self.reprobe(run.changed);
        if self.closing {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    /// Files handed over by another launch: add them and bring the window forward.
    fn poll_inbox(&mut self, ctx: &egui::Context) {
        let Some(inbox) = &self.inbox else { return };
        let batches: Vec<Vec<PathBuf>> = inbox.rx.try_iter().collect();
        if batches.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        let files: Vec<PathBuf> = batches.into_iter().flatten().collect();
        if !files.is_empty() && !self.running() {
            self.add_paths(files, ctx);
            self.page = Page::Files;
        }
    }

    /* ----------------------------------------------------------- updates */

    fn check_for_updates(&mut self, ctx: &egui::Context) {
        if self.update.rx.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update::latest());
            c.request_repaint();
        });
        self.update.rx = Some(rx);
    }

    fn update_available(&self) -> Option<&Release> {
        match &self.update.result {
            Some(Ok(r)) if update::newer(&r.version, update::current()) => Some(r),
            _ => None,
        }
    }

    fn download_update(&mut self, ctx: &egui::Context) {
        let Some(r) = self.update_available() else { return };
        let Some((url, name)) = r.installer.clone() else {
            winutil::open_url(&r.page);
            return;
        };
        let sha256 = r.sha256.clone();
        let (tx, rx) = channel();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update::download(&url, &name, &sha256));
            c.request_repaint();
        });
        self.update.download_rx = Some(rx);
        self.update.download_error = None;
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.update.rx {
            if let Ok(r) = rx.try_recv() {
                self.update.result = Some(r);
                self.update.checked_at = Some(winutil::now_secs());
                self.update.rx = None;
            }
        }
        if let Some(rx) = &self.update.download_rx {
            if let Ok(r) = rx.try_recv() {
                self.update.download_rx = None;
                match r {
                    Ok(setup) => {
                        if self.running() {
                            self.update.download_error = Some("Wait for the batch to finish, then try again".into());
                        } else if std::process::Command::new(&setup).spawn().is_ok() {
                            self.save_window(ctx);
                            std::process::exit(0);
                        } else {
                            self.update.download_error = Some("Downloaded, but the installer couldn't be started".into());
                        }
                    }
                    Err(e) => self.update.download_error = Some(e),
                }
            }
        }
        if let Some(rx) = &self.version_rx {
            if let Ok(v) = rx.try_recv() {
                self.tools_version = v;
                self.version_rx = None;
            }
        }
    }

    /* ------------------------------------------------------------- presets */

    fn save_presets(&self) {
        cfg::save_presets_text(&state::presets_json(&self.presets, &self.lang_map()));
    }

    fn apply_preset(&mut self, i: usize) {
        if let Some(p) = self.presets.get(i) {
            self.ch = p.changes.clone();
            self.preset = Some(i);
            self.cur_track = [0; 3];
            self.status = Some((StatusKind::Success, format!("Loaded preset \"{}\"", p.name)));
        }
    }

    fn store_preset(&mut self, name: String) {
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let p = Preset { name: name.clone(), changes: self.ch.clone() };
        match self.presets.iter().position(|x| x.name == name) {
            Some(i) => {
                self.presets[i] = p;
                self.preset = Some(i);
            }
            None => {
                self.presets.push(p);
                self.preset = Some(self.presets.len() - 1);
            }
        }
        self.save_presets();
        self.status = Some((StatusKind::Success, format!("Saved preset \"{name}\"")));
    }

    fn export_settings(&mut self) {
        let Some(path) = self.dialog().set_title("Export settings and presets").set_file_name("Flash Metadata Editor settings.json").add_filter("Settings", &["json"]).save_file()
        else {
            return;
        };
        let text = state::export_json(&self.settings.pairs(), &self.presets, &self.lang_map());
        self.status = Some(match std::fs::write(&path, text) {
            Ok(()) => (StatusKind::Success, format!("Exported to {}", path.display())),
            Err(e) => (StatusKind::Error, format!("Couldn't save the file ({e})")),
        });
    }

    fn import_settings(&mut self, ctx: &egui::Context) {
        let Some(path) = self.dialog().set_title("Import settings and presets").add_filter("Settings", &["json"]).pick_file() else {
            return;
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                self.status = Some((StatusKind::Error, format!("Couldn't read the file ({e})")));
                return;
            }
        };
        match state::import_json(&text, &self.lang_map()) {
            Err(e) => self.status = Some((StatusKind::Error, e)),
            Ok((settings, presets)) => {
                self.settings.import(&settings);
                let n = presets.len();
                for p in presets {
                    match self.presets.iter().position(|x| x.name == p.name) {
                        Some(i) => self.presets[i] = p,
                        None => self.presets.push(p),
                    }
                }
                self.save_presets();
                self.refresh_tools_version(ctx);
                self.applied_theme = None;
                self.status = Some((StatusKind::Success, format!("Imported settings and {} preset{}", n, plural(n))));
            }
        }
    }

    /* ------------------------------------------------------------- frame */

    fn apply_theme(&mut self, ctx: &egui::Context) {
        if self.applied_theme != Some(self.settings.theme) {
            ctx.set_theme(match self.settings.theme {
                ThemeMode::Auto => ThemePreference::System,
                ThemeMode::Light => ThemePreference::Light,
                ThemeMode::Dark => ThemePreference::Dark,
            });
            self.applied_theme = Some(self.settings.theme);
        }
    }

    fn save_window(&mut self, ctx: &egui::Context) {
        let (outer, inner, maximized) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().inner_rect, i.viewport().maximized));
        if let (Some(o), Some(inn)) = (outer, inner) {
            let max = maximized.unwrap_or(false);
            if max {
                // keep the last normal size; only remember that it was maximised
                let old: Vec<&str> = self.settings.window.split(',').collect();
                if old.len() == 5 {
                    self.settings.window = format!("{},{},{},{},1", old[0], old[1], old[2], old[3]);
                }
            } else {
                self.settings.window = format!("{:.0},{:.0},{:.0},{:.0},0", o.min.x, o.min.y, inn.width(), inn.height());
            }
        }
        self.settings.last_page = self.page.key().to_string();
        self.settings.save();
    }

    /// Closing while files are being written: finish those first.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        if self.running() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.closing {
                return;
            }
            if self.settings.warn_on_close {
                self.close_dialog = true;
            } else {
                self.stop_and_close();
            }
        } else {
            self.save_window(ctx);
        }
    }

    fn stop_and_close(&mut self) {
        self.close_dialog = false;
        self.closing = true;
        if let Some(r) = &self.runner {
            r.cancel();
        }
        self.status = Some((StatusKind::Info, "Finishing the files being written, then closing…".into()));
    }

    fn close_dialog(&mut self, ctx: &egui::Context) {
        if !self.close_dialog {
            return;
        }
        if !self.running() {
            self.close_dialog = false;
            return;
        }
        let p = palette(ctx);
        let screen = ctx.screen_rect();
        ctx.layer_painter(LayerId::new(Order::Middle, Id::new("dim"))).rect_filled(screen, Rounding::ZERO, Color32::from_black_alpha(140));
        let (done, total) = self.run.as_ref().map(|r| (r.done, r.total)).unwrap_or((0, 0));
        Area::new(Id::new("close-dialog")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .rounding(Rounding::same(12.0))
                .inner_margin(Margin::same(22.0))
                .show(ui, |ui| {
                    ui.set_width(420.0);
                    ui.horizontal(|ui| {
                        w::icon(ui, Icon::Warning, 20.0, p.warning);
                        ui.label(RichText::new("A batch is still running").font(font_semibold(17.0)).color(p.warning));
                    });
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{done} of {total} files are done. If you close now, the files being edited are finished first, then the rest are left untouched."
                        ))
                        .color(p.text),
                    );
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if w::button(ui, ButtonKind::Danger, None, "Stop and close").clicked() {
                            self.stop_and_close();
                        }
                        if w::button(ui, ButtonKind::Secondary, None, "Keep running").clicked() {
                            self.close_dialog = false;
                        }
                    });
                });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_dialog = false;
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() && !self.running() {
            if let Some(f) = dropped.first() {
                self.remember_folder(f);
            }
            self.add_paths(dropped, ctx);
            self.page = Page::Files;
        }
        if self.page == Page::Files && !ctx.wants_keyboard_input() && !self.running() {
            let (del, all) = ctx.input(|i| (i.key_pressed(Key::Delete), i.modifiers.command && i.key_pressed(Key::A)));
            if del {
                self.remove_selected();
            }
            if all {
                self.selected = (0..self.files.len()).collect();
            }
        }
    }

    fn nav(&mut self, ctx: &egui::Context) {
        let p = palette(ctx);
        let general_n = self.ch.general_count();
        let track_n: Vec<usize> = self.ch.kinds.iter().map(|k| k.change_count()).collect();
        let att_n = self.ch.attachment_count();
        let update = self.update_available().is_some();
        let running = self.running();
        SidePanel::left("nav")
            .exact_width(214.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::none().fill(p.chrome).inner_margin(Margin { left: 10.0, right: 10.0, top: 8.0, bottom: 12.0 }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let mut item = |ui: &mut Ui, page: Page, icon: Icon, label: &str, badge: Option<String>| {
                    if nav_item(ui, &p, icon, label, self.page == page, badge).clicked() {
                        self.page = page;
                    }
                };
                section(ui, &p, "FILES");
                let fbadge = (!self.files.is_empty()).then(|| self.files.len().to_string());
                item(ui, Page::Files, Icon::Files, "Files", fbadge);
                ui.add_space(10.0);
                section(ui, &p, "CHANGES");
                let b = |n: usize| (n > 0).then(|| n.to_string());
                item(ui, Page::General, Icon::General, "General", b(general_n));
                item(ui, Page::Video, Icon::Video, "Video", b(track_n[0]));
                item(ui, Page::Audio, Icon::Audio, "Audio", b(track_n[1]));
                item(ui, Page::Subtitles, Icon::Subtitles, "Subtitles", b(track_n[2]));
                item(ui, Page::Attachments, Icon::Attachment, "Attachments", b(att_n));
                ui.add_space(10.0);
                section(ui, &p, "RESULTS");
                item(ui, Page::Preview, Icon::Eye, "Preview", None);
                let obadge = running.then(|| "•••".to_string());
                item(ui, Page::Output, Icon::History, "Output & history", obadge);

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    item(ui, Page::About, Icon::Info, "About", update.then(|| "1".to_string()));
                    item(ui, Page::Settings, Icon::Settings, "Settings", None);
                });
            });
    }

    fn clear_all(&mut self) {
        let empty = Changes::new(self.und);
        self.cleared = Some(std::mem::replace(&mut self.ch, empty));
        self.preset = None;
        self.cur_track = [0; 3];
        self.filled_from = None;
        self.status = Some((StatusKind::Info, "Cleared all changes".into()));
    }

    fn bottom_bar(&mut self, ctx: &egui::Context) {
        let p = palette(ctx);
        let hide = matches!(self.page, Page::Settings | Page::About);
        TopBottomPanel::bottom("actions")
            .exact_height(62.0)
            .show_separator_line(false)
            .frame(Frame::none().fill(p.surface).inner_margin(Margin::symmetric(20.0, 14.0)))
            .show_animated(ctx, !hide, |ui| {
                let r = ui.max_rect().expand2(vec2(20.0, 14.0));
                ui.painter().line_segment([r.left_top(), r.right_top()], Stroke::new(1.0_f32, p.border));

                ui.horizontal_centered(|ui| {
                    let running = self.running();
                    if !running {
                        ui.label(RichText::new("Preset").size(13.0).color(p.text_dim));
                        self.preset_field(ui, &p);
                        if w::button(ui, ButtonKind::Ghost, Some(Icon::Save), "Save as preset").clicked() {
                            self.save_preset = Some(self.preset.and_then(|i| self.presets.get(i)).map(|x| x.name.clone()).unwrap_or_default());
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if running {
                            let cancelling = self.runner.as_ref().map(|r| r.cancelling()).unwrap_or(false);
                            let resp = ui.add_enabled_ui(!cancelling, |ui| w::button(ui, ButtonKind::Danger, Some(Icon::Stop), if cancelling { "Stopping…" } else { "Stop" })).inner;
                            if resp.on_hover_text("Files being written now are finished; no more are started").clicked() {
                                if let Some(r) = &self.runner {
                                    r.cancel();
                                }
                            }
                            if let Some(run) = &self.run {
                                let frac = if run.total > 0 { run.done as f32 / run.total as f32 } else { 0.0 };
                                progress_bar(ui, &p, frac, 220.0);
                                let verb = if run.kind == RunKind::Undo { "Undoing" } else { "Processing" };
                                ui.label(RichText::new(format!("{verb}: {} of {} done", run.done, run.total)).color(p.text));
                            }
                        } else {
                            if w::button(ui, ButtonKind::Primary, Some(Icon::Play), "Process files").clicked() {
                                self.process_clicked(ctx);
                            }
                            if self.page != Page::Preview && w::button(ui, ButtonKind::Secondary, Some(Icon::Eye), "Preview changes").clicked() {
                                self.page = Page::Preview;
                            }
                            let any = self.ch.count() > 0;
                            if ui.add_enabled_ui(any, |ui| w::button(ui, ButtonKind::Ghost, Some(Icon::Reset), "Clear all")).inner.on_hover_text("Turn off every change (presets are kept)").clicked() {
                                self.clear_all();
                            }
                            // status, right-aligned before the buttons
                            if let Some((kind, text)) = self.status.clone() {
                                let color = match kind {
                                    StatusKind::Success => p.success,
                                    StatusKind::Error => p.danger,
                                    StatusKind::Info => p.text_dim,
                                };
                                if self.cleared.is_some() && text == "Cleared all changes" && w::button(ui, ButtonKind::Ghost, Some(Icon::Undo), "Bring back").clicked() {
                                    if let Some(c) = self.cleared.take() {
                                        self.ch = c;
                                        self.status = Some((StatusKind::Success, "Changes brought back".into()));
                                    }
                                }
                                ui.add(egui::Label::new(RichText::new(text).size(13.0).color(color)).truncate());
                            } else {
                                let n = self.files.len();
                                let c = self.ch.count();
                                ui.label(RichText::new(format!("{} file{}  ·  {} change{}", n, plural(n), c, plural(c))).size(13.0).color(p.text_dim));
                            }
                        }
                    });
                });
            });
    }

    /// The preset drop-down in the bottom bar.
    fn preset_field(&mut self, ui: &mut Ui, p: &Palette) {
        let label = self.preset.and_then(|i| self.presets.get(i)).map(|x| x.name.clone()).unwrap_or_else(|| "No preset".into());
        let (rect, resp) = ui.allocate_exact_size(vec2(240.0, 34.0), Sense::click());
        if resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(6.0), p.input_bg);
        painter.rect_stroke(rect.shrink(0.5), Rounding::same(6.0), Stroke::new(1.0_f32, if self.preset_menu { p.accent } else { p.border }));
        w::paint_icon(painter, Rect::from_center_size(Pos2::new(rect.left() + 16.0, rect.center().y), vec2(14.0, 14.0)), Icon::Star, p.text_dim);
        painter.with_clip_rect(rect.with_max_x(rect.right() - 28.0)).text(
            Pos2::new(rect.left() + 30.0, rect.center().y),
            Align2::LEFT_CENTER,
            &label,
            font(13.5),
            if self.preset.is_some() { p.text } else { p.text_faint },
        );
        w::paint_icon(painter, Rect::from_center_size(Pos2::new(rect.right() - 14.0, rect.center().y), vec2(13.0, 13.0)), Icon::ChevronDown, p.text_dim);
        if resp.clicked() {
            self.preset_menu = !self.preset_menu;
        }
        if !self.preset_menu {
            return;
        }
        let ctx = ui.ctx().clone();
        let pos = rect.left_top() - vec2(0.0, 6.0);
        let mut load = None;
        let mut delete = None;
        let area = Area::new(Id::new("preset-menu")).order(Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(pos).show(&ctx, |ui| {
            Frame::popup(ui.style())
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(6.0))
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if self.presets.is_empty() {
                        ui.add_space(8.0);
                        ui.label(RichText::new("  No presets yet. Set up some changes, then press Save as preset.").size(12.5).color(p.text_faint));
                        ui.add_space(8.0);
                    }
                    for (i, pr) in self.presets.iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::click());
                        let del = Rect::from_center_size(Pos2::new(r.right() - 16.0, r.center().y), vec2(22.0, 22.0));
                        let over_del = resp.hover_pos().map(|pp| del.contains(pp)).unwrap_or(false);
                        if resp.hovered() {
                            ui.painter().rect_filled(r, Rounding::same(6.0), p.hover);
                        }
                        if self.preset == Some(i) {
                            w::paint_icon(ui.painter(), Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), vec2(13.0, 13.0)), Icon::Check, p.accent_text);
                        }
                        ui.painter().with_clip_rect(r.with_max_x(r.right() - 34.0)).text(
                            Pos2::new(r.left() + 30.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &pr.name,
                            font(13.5),
                            p.text,
                        );
                        w::paint_icon(ui.painter(), del.shrink(5.0), Icon::Trash, if over_del { p.danger } else { p.text_faint });
                        if resp.clicked() {
                            if over_del {
                                delete = Some(i);
                            } else {
                                load = Some(i);
                            }
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new("  A preset saves every change on every page.").size(11.5).color(p.text_faint));
                    ui.add_space(4.0);
                });
        });
        if let Some(i) = load {
            self.apply_preset(i);
            self.preset_menu = false;
        }
        if let Some(i) = delete {
            let name = self.presets.remove(i).name;
            self.preset = match self.preset {
                Some(x) if x == i => None,
                Some(x) if x > i => Some(x - 1),
                other => other,
            };
            self.save_presets();
            self.status = Some((StatusKind::Info, format!("Deleted preset \"{name}\"")));
        }
        let menu = area.response.rect;
        if ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().map(|pp| !menu.contains(pp) && !rect.contains(pp)).unwrap_or(false))
            || ctx.input(|i| i.key_pressed(Key::Escape))
        {
            self.preset_menu = false;
        }
    }

    fn save_preset_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut name) = self.save_preset.take() else { return };
        let p = palette(ctx);
        let mut keep = true;
        let mut save = false;
        ctx.layer_painter(LayerId::new(Order::Middle, Id::new("dim-preset"))).rect_filled(ctx.screen_rect(), Rounding::ZERO, Color32::from_black_alpha(120));
        Area::new(Id::new("save-preset")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .rounding(Rounding::same(12.0))
                .inner_margin(Margin::same(20.0))
                .show(ui, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new("Save as preset").font(font_semibold(17.0)).color(p.text));
                    ui.add_space(4.0);
                    w::hint(ui, "Saves every change on every page, so you can use it again later.");
                    ui.add_space(10.0);
                    let r = w::text_field(ui, &mut name, "e.g. Anime: JP audio, EN subs", 400.0);
                    r.request_focus();
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    if self.presets.iter().any(|x| x.name == name.trim()) {
                        ui.add_space(4.0);
                        ui.label(RichText::new("A preset with this name will be replaced.").size(12.5).color(p.warning));
                    }
                    ui.add_space(14.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add_enabled_ui(!name.trim().is_empty(), |ui| w::button(ui, ButtonKind::Primary, Some(Icon::Save), "Save")).inner.clicked() {
                            save = true;
                        }
                        if w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                            keep = false;
                        }
                    });
                });
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            keep = false;
        }
        if save && !name.trim().is_empty() {
            self.store_preset(name);
        } else if keep {
            self.save_preset = Some(name);
        }
    }

    fn drop_overlay(&self, ctx: &egui::Context) {
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if !hovering || self.running() {
            return;
        }
        let p = palette(ctx);
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("drop-overlay")));
        let r = ctx.screen_rect();
        let r = Rect::from_min_max(Pos2::new(r.left(), r.top() + titlebar::HEIGHT), r.max).shrink(12.0);
        painter.rect_filled(r, Rounding::same(14.0), p.accent.gamma_multiply(if p.dark { 0.22 } else { 0.12 }));
        let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        painter.extend(Shape::dashed_line(&pts, Stroke::new(2.0_f32, p.accent), 10.0, 6.0));
        let c = r.center();
        w::paint_icon(&painter, Rect::from_center_size(c - vec2(0.0, 30.0), vec2(44.0, 44.0)), Icon::Drop, p.accent_text);
        painter.text(c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Drop to add files", font_semibold(20.0), p.text);
        painter.text(c + vec2(0.0, 40.0), Align2::CENTER_CENTER, "Folders are searched for MKV, WebM, MP4, M4V and MOV files", font(13.0), p.text_dim);
    }
}

pub fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// Colour of a file-type badge: Matroska blue, MP4 / MOV green.
fn badge_color(p: &Palette, f: &Path) -> Color32 {
    if Format::of(f) == Some(Format::Mp4) {
        p.success
    } else {
        p.accent_text
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.apply_theme(ctx);
        self.poll_inbox(ctx);
        self.poll_runner(ctx);
        self.poll_probes();
        self.poll_scan();
        self.poll_background(ctx);
        self.autofill();
        self.handle_input(ctx);
        self.handle_close(ctx);
        if self.page != self.last_page {
            self.picker.close();
            self.preset_menu = false;
            if self.last_page != Page::Files || self.page != Page::Files {
                self.settings.last_page = self.page.key().to_string();
            }
            self.last_page = self.page;
        }
        self.ensure_indexes();
        self.sync_favourites();

        titlebar::handle_resize(ctx);
        if titlebar::show(ctx, self.icon_tex.as_ref(), crate::APP_NAME, &mut self.settings.theme) {
            self.settings.save();
        }
        self.bottom_bar(ctx);
        self.nav(ctx);

        let p = palette(ctx);
        let running = self.running();
        CentralPanel::default()
            .frame(Frame::none().fill(p.bg).inner_margin(Margin { left: 30.0, right: 30.0, top: 22.0, bottom: 18.0 }))
            .show(ctx, |ui| {
                let page = self.page;
                let editable = !running || matches!(page, Page::Output | Page::Settings | Page::About | Page::Preview);
                ui.add_enabled_ui(editable, |ui| match page {
                    Page::Files => self.page_files(ui),
                    Page::General => self.page_general(ui),
                    Page::Video => self.page_tracks(ui, TrackKind::Video),
                    Page::Audio => self.page_tracks(ui, TrackKind::Audio),
                    Page::Subtitles => self.page_tracks(ui, TrackKind::Subtitle),
                    Page::Attachments => self.page_attachments(ui),
                    Page::Preview => self.page_preview(ui),
                    Page::Output => self.page_output(ui),
                    Page::Settings => self.page_settings(ui),
                    Page::About => self.page_about(ui),
                });
            });
        self.after_pickers();

        self.drop_overlay(ctx);
        self.save_preset_dialog(ctx);
        self.close_dialog(ctx);
        titlebar::paint_border(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        winutil::taskbar_progress(None, false);
    }
}
