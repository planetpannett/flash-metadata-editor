//! The install wizard: Welcome (or Upgrade), Options, Installing, Finished.

use std::cmp::Ordering;
use std::path::PathBuf;

use eframe::egui::{
    self, epaint::Mesh, vec2, Align, Align2, CentralPanel, Color32, ColorImage, Frame, Id, Layout, Pos2, Rect,
    RichText, Rounding, Sense, Shape, Stroke, TextureHandle, TextureOptions, ThemePreference, Ui, UiBuilder,
    ViewportCommand,
};

use crate::msi::{self, Install, Installed};
use crate::theme::{self, font, font_semibold, palette, Palette};
use crate::widgets::{self as w, ButtonKind, Icon};

/// The MSI built by make-installers.bat, embedded at compile time.
static PACKAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/package.msi"));
const VERSION: &str = env!("CARGO_PKG_VERSION");

const TITLE_H: f32 = 38.0;
const SIDE_W: f32 = 210.0;
const BAR_H: f32 = 62.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Options,
    Installing,
    Done,
    Failed,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Fresh,
    Upgrade,
    Reinstall,
    Newer,
}

pub struct Wizard {
    page: Page,
    mode: Mode,
    installed: Option<Installed>,
    folder: String,
    start_menu: bool,
    desktop: bool,
    context_menu: bool,
    launch: bool,
    app_running: bool,
    install: Option<Install>,
    error: String,
    log: PathBuf,
    old_app: bool,
    logo: Option<TextureHandle>,
    icon: Option<TextureHandle>,
}

fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
    let d = eframe::icon_data::from_png_bytes(png).ok()?;
    let img = ColorImage::from_rgba_unmultiplied([d.width as usize, d.height as usize], &d.rgba);
    Some(ctx.load_texture(name, img, TextureOptions::LINEAR))
}

impl Wizard {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        theme::install_fonts(ctx);
        theme::install_styles(ctx);
        ctx.set_theme(ThemePreference::System);

        let installed = msi::installed();
        let mode = match &installed {
            None => Mode::Fresh,
            Some(i) => match msi::compare_versions(VERSION, &i.version) {
                Ordering::Greater => Mode::Upgrade,
                Ordering::Equal => Mode::Reinstall,
                Ordering::Less => Mode::Newer,
            },
        };
        let (folder, start_menu, desktop, context_menu) = match &installed {
            Some(i) => (i.folder.clone(), i.start_menu, i.desktop, i.context_menu),
            None => (msi::default_folder(), true, true, true),
        };
        Self {
            page: Page::Welcome,
            mode,
            installed,
            folder,
            start_menu,
            desktop,
            context_menu,
            launch: true,
            app_running: false,
            install: None,
            error: String::new(),
            log: std::env::temp_dir().join("FlashMetadataEditor-Setup.log"),
            old_app: crate::msi::old_app_installed(),
            logo: texture(ctx, "logo", include_bytes!("../../assets/icon-128.png")),
            icon: texture(ctx, "icon", include_bytes!("../../assets/icon-32.png")),
        }
    }

    fn step(&self) -> usize {
        match self.page {
            Page::Welcome => 0,
            Page::Options => 1,
            Page::Installing => 2,
            Page::Done | Page::Failed => 3,
        }
    }

    fn installing(&self) -> bool {
        self.page == Page::Installing
    }

    fn begin_install(&mut self, ctx: &egui::Context) {
        if msi::app_is_running() {
            self.app_running = true;
            return;
        }
        self.app_running = false;
        let path = std::env::temp_dir().join(format!("FlashMetadataEditor-{VERSION}.msi"));
        if let Err(e) = std::fs::write(&path, PACKAGE) {
            self.error = format!("Couldn't unpack the installer to {}: {e}", path.display());
            self.page = Page::Failed;
            return;
        }
        let options = msi::Options {
            folder: self.folder.clone(),
            start_menu: self.start_menu,
            desktop: self.desktop,
            context_menu: self.context_menu,
        };
        let c = ctx.clone();
        self.install = Some(msi::start(path, self.log.clone(), options, move || c.request_repaint()));
        self.page = Page::Installing;
    }

    fn poll_install(&mut self) {
        let Some(inst) = &self.install else { return };
        let result = inst.progress.lock().ok().and_then(|p| p.result.clone());
        match result {
            Some(Ok(())) => self.page = Page::Done,
            Some(Err(e)) => {
                self.error = e;
                self.page = Page::Failed;
            }
            None => {}
        }
    }

    fn launch_app(&self) {
        let exe = PathBuf::from(self.folder.trim()).join(msi::APP_EXE);
        let _ = std::process::Command::new(exe).spawn();
    }

    /* ------------------------------------------------------------ chrome */

    fn title_bar(&mut self, ui: &mut Ui, rect: Rect, p: &Palette) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(rect, Rounding::ZERO, p.chrome);
        let drag = ui.interact(rect, Id::new("setup-drag"), Sense::click_and_drag());
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut x = rect.left() + 12.0;
        if let Some(t) = &self.icon {
            let r = Rect::from_center_size(Pos2::new(x + 9.0, rect.center().y), vec2(18.0, 18.0));
            ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            x += 27.0;
        }
        ui.painter().text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, "Flash Metadata Editor Setup", font_semibold(13.0), p.text);

        let mut right = rect.right();
        for (icon, tip, close) in [(Icon::Close, "Close", true), (Icon::Minimize, "Minimise", false)] {
            let r = Rect::from_min_max(Pos2::new(right - 46.0, rect.top()), Pos2::new(right, rect.bottom()));
            right -= 46.0;
            let enabled = !(close && self.installing());
            let resp = ui.interact(r, Id::new(("setup-btn", tip)), if enabled { Sense::click() } else { Sense::hover() });
            let (bg, fg) = if close && resp.hovered() && enabled {
                (Color32::from_rgb(0xC4, 0x2B, 0x1C), Color32::WHITE)
            } else if resp.hovered() && enabled {
                (p.hover, p.text)
            } else {
                (Color32::TRANSPARENT, if enabled { p.text_dim } else { p.text_faint })
            };
            ui.painter().rect_filled(r, Rounding::ZERO, bg);
            w::paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(11.0, 11.0)), icon, fg);
            if resp.on_hover_text(tip).clicked() {
                ctx.send_viewport_cmd(if close { ViewportCommand::Close } else { ViewportCommand::Minimized(true) });
            }
        }
    }

    fn sidebar(&self, ui: &mut Ui, rect: Rect) {
        // vertical gradient
        let mut mesh = Mesh::default();
        let (top, bottom) = (Color32::from_rgb(0x4A, 0x63, 0xE8), Color32::from_rgb(0x2E, 0x25, 0x96));
        mesh.colored_vertex(rect.left_top(), top);
        mesh.colored_vertex(rect.right_top(), top);
        mesh.colored_vertex(rect.right_bottom(), bottom);
        mesh.colored_vertex(rect.left_bottom(), bottom);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(Shape::mesh(mesh));

        let painter = ui.painter();
        let x = rect.left() + 22.0;
        let mut y = rect.top() + 26.0;
        if let Some(t) = &self.logo {
            painter.image(t.id(), Rect::from_min_size(Pos2::new(x - 4.0, y), vec2(84.0, 84.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        y += 96.0;
        painter.text(Pos2::new(x, y), Align2::LEFT_TOP, "Flash Metadata", font_semibold(19.0), Color32::WHITE);
        painter.text(Pos2::new(x, y + 23.0), Align2::LEFT_TOP, "Editor", font_semibold(19.0), Color32::WHITE);
        painter.text(Pos2::new(x, y + 50.0), Align2::LEFT_TOP, format!("Version {VERSION}"), font(12.0), Color32::from_white_alpha(190));

        y += 92.0;
        let current = self.step();
        let amber = Color32::from_rgb(0xFF, 0xC1, 0x45);
        let indigo = Color32::from_rgb(0x2E, 0x25, 0x96);
        for (i, name) in ["Welcome", "Options", "Install", "Finish"].iter().enumerate() {
            let c = Pos2::new(x + 10.0, y);
            let (fill, ring, num_col, text_col) = if i < current {
                (Color32::from_white_alpha(220), Color32::TRANSPARENT, indigo, Color32::from_white_alpha(215))
            } else if i == current {
                (amber, Color32::TRANSPARENT, indigo, Color32::WHITE)
            } else {
                (Color32::TRANSPARENT, Color32::from_white_alpha(150), Color32::from_white_alpha(170), Color32::from_white_alpha(150))
            };
            painter.circle_filled(c, 10.0, fill);
            if ring != Color32::TRANSPARENT {
                painter.circle_stroke(c, 9.0, Stroke::new(1.5_f32, ring));
            }
            if i < current {
                w::paint_icon(painter, Rect::from_center_size(c, vec2(11.0, 11.0)), Icon::Check, num_col);
            } else {
                painter.text(c, Align2::CENTER_CENTER, (i + 1).to_string(), font_semibold(11.0), num_col);
            }
            let f = if i == current { font_semibold(13.5) } else { font(13.5) };
            painter.text(Pos2::new(x + 30.0, y), Align2::LEFT_CENTER, *name, f, text_col);
            y += 30.0;
        }
        painter.text(
            Pos2::new(x, rect.bottom() - 22.0),
            Align2::LEFT_CENTER,
            "Batch editor for video details",
            font(11.5),
            Color32::from_white_alpha(150),
        );
    }

    /* ------------------------------------------------------------- pages */

    fn content(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        match self.page {
            Page::Welcome => self.page_welcome(ui, ctx, p),
            Page::Options => self.page_options(ui, ctx, p),
            Page::Installing => self.page_installing(ui, p),
            Page::Done => self.page_done(ui, ctx, p),
            Page::Failed => self.page_failed(ui, ctx, p),
        }
    }

    fn heading(ui: &mut Ui, p: &Palette, title: &str, text: &str) {
        ui.label(RichText::new(title).font(font_semibold(22.0)).color(p.text));
        ui.add_space(2.0);
        ui.label(RichText::new(text).size(13.5).color(p.text_dim));
        ui.add_space(12.0);
    }

    fn page_welcome(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        let installed_version = self.installed.as_ref().map(|i| i.version.clone()).unwrap_or_default();
        match self.mode {
            Mode::Fresh => {
                Self::heading(ui, p, "Welcome", "This will install Flash Metadata Editor for your user account. Batch-edit titles, track names, languages, flags, tags and cover art of MKV, WebM, MP4, M4V and MOV files, without re-encoding.");
            }
            Mode::Upgrade => {
                Self::heading(ui, p, "Upgrade available", "An older version of Flash Metadata Editor is installed. Setup will replace its program files with the new version. Your settings are kept.");
                version_boxes(ui, p, &installed_version, VERSION);
                ui.add_space(10.0);
            }
            Mode::Reinstall => {
                Self::heading(ui, p, "Already installed", &format!("Flash Metadata Editor {VERSION} is already installed. You can reinstall it to repair it or to change its options."));
            }
            Mode::Newer => {
                Self::heading(ui, p, "A newer version is installed", &format!("Flash Metadata Editor {installed_version} is installed, which is newer than this setup ({VERSION}). There's nothing to do."));
            }
        }

        if PACKAGE.is_empty() {
            w::card(ui, |ui| {
                ui.label(RichText::new("This Setup.exe was built without the installer package. Build it with make-installers.bat.").color(p.danger));
            });
        } else if self.mode == Mode::Fresh {
            w::card(ui, |ui| {
                ui.horizontal(|ui| {
                    pill(ui, p, "MKVToolNix included", p.success);
                    if self.old_app {
                        pill(ui, p, "Replaces Flash MKV Editor", p.warning);
                    }
                });
                ui.add_space(2.0);
                w::hint(ui, "MKV and WebM files are edited with MKVToolNix, which comes with the app. MP4 and MOV files need nothing else.");
                if self.old_app {
                    w::hint(ui, "Flash MKV Editor (this app's earlier name) will be removed. Your settings carry over.");
                }
            });
            ui.add_space(10.0);
            w::card(ui, |ui| {
                ui.horizontal(|ui| {
                    w::hint(ui, "Download size");
                    ui.label(RichText::new(format!("{:.1} MB", PACKAGE.len() as f32 / 1_048_576.0)).strong().color(p.text));
                    ui.add_space(14.0);
                    w::icon(ui, Icon::Check, 14.0, p.success);
                    w::hint(ui, "No admin rights needed");
                });
            });
        } else if matches!(self.mode, Mode::Upgrade | Mode::Reinstall) {
            w::card(ui, |ui| {
                ui.horizontal(|ui| {
                    pill(ui, p, if self.mode == Mode::Upgrade { "Upgrade" } else { "Reinstall" }, p.warning);
                    path_text(ui, p, &format!("Same folder: {}", self.folder));
                });
                ui.add_space(2.0);
                w::hint(ui, "If Flash Metadata Editor is open, setup will ask to close it first.");
            });
        }

        let next = match self.mode {
            Mode::Fresh => Some("Next"),
            Mode::Upgrade => Some("Upgrade"),
            Mode::Reinstall => Some("Reinstall"),
            Mode::Newer => None,
        };
        bottom_bar(ui, p, "Step 1 of 4", |ui| {
            match next {
                Some(label) => {
                    if ui.add_enabled_ui(!PACKAGE.is_empty(), |ui| w::button(ui, ButtonKind::Primary, None, &format!("{label}  ›"))).inner.clicked() {
                        self.page = Page::Options;
                    }
                    if w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                None => {
                    if w::button(ui, ButtonKind::Primary, None, "Close").clicked() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
            }
        });
    }

    fn page_options(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        Self::heading(ui, p, "Install options", "Choose where and how to install. No admin rights are needed.");
        let same_folder = self.installed.is_some();
        let mut browse = false;
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(vec2(70.0, 30.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.set_min_width(70.0);
                    w::hint(ui, "Location");
                });
                ui.add_enabled_ui(!same_folder, |ui| {
                    let wdt = ui.available_width() - 96.0;
                    w::text_field(ui, &mut self.folder, "Install folder", wdt);
                    if w::button(ui, ButtonKind::Secondary, None, "Browse").clicked() {
                        browse = true;
                    }
                });
            });
            if same_folder {
                ui.horizontal(|ui| {
                    ui.add_space(78.0);
                    w::hint(ui, "Upgrades and reinstalls keep the current folder.");
                });
            }
        });
        if browse {
            if let Some(dir) = rfd::FileDialog::new().set_title("Choose where to install Flash Metadata Editor").pick_folder() {
                let dir = if dir.ends_with("Flash Metadata Editor") { dir } else { dir.join("Flash Metadata Editor") };
                self.folder = dir.to_string_lossy().to_string();
            }
        }
        ui.add_space(10.0);
        w::card(ui, |ui| {
            w::toggle_label(ui, &mut self.start_menu, "Start menu shortcut");
            w::toggle_label(ui, &mut self.desktop, "Desktop shortcut");
            w::toggle_label(ui, &mut self.context_menu, "Add \"Edit with Flash Metadata Editor\" to the right-click menu");
            ui.horizontal(|ui| {
                ui.add_space(46.0);
                w::hint(ui, "On MKV, WebM, MP4, M4V and MOV files, and on folders.");
            });
        });

        if self.app_running {
            ui.add_space(10.0);
            w::card(ui, |ui| {
                ui.horizontal(|ui| {
                    w::icon(ui, Icon::Cross, 14.0, p.warning);
                    ui.label(RichText::new("Flash Metadata Editor is open. Close it so its files can be replaced.").color(p.warning));
                });
                ui.horizontal(|ui| {
                    if w::button(ui, ButtonKind::Secondary, None, "Close it for me").clicked() {
                        msi::close_app();
                        self.begin_install(ctx);
                    }
                    if w::button(ui, ButtonKind::Ghost, None, "Try again").clicked() {
                        self.begin_install(ctx);
                    }
                });
            });
        }

        let label = match self.mode {
            Mode::Upgrade => "Upgrade",
            Mode::Reinstall => "Reinstall",
            _ => "Install",
        };
        let folder_ok = !self.folder.trim().is_empty();
        bottom_bar(ui, p, "Step 2 of 4", |ui| {
            if ui.add_enabled_ui(folder_ok, |ui| w::button(ui, ButtonKind::Primary, None, label)).inner.clicked() {
                self.begin_install(ctx);
            }
            if w::button(ui, ButtonKind::Ghost, None, "‹ Back").clicked() {
                self.app_running = false;
                self.page = Page::Welcome;
            }
        });
    }

    fn page_installing(&mut self, ui: &mut Ui, p: &Palette) {
        let title = if self.mode == Mode::Upgrade { "Upgrading..." } else { "Installing..." };
        Self::heading(ui, p, title, "Please wait while Flash Metadata Editor is set up.");
        let (fraction, status, steps) = self
            .install
            .as_ref()
            .and_then(|i| i.progress.lock().ok().map(|pr| (pr.fraction, pr.status.clone(), pr.steps.clone())))
            .unwrap_or_default();

        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        ui.painter().rect_filled(r, Rounding::same(4.0), p.surface_alt);
        let mut fill = r;
        fill.set_width((r.width() * fraction).max(8.0));
        ui.painter().rect_filled(fill, Rounding::same(4.0), p.accent);
        ui.horizontal(|ui| {
            w::hint(ui, if status.is_empty() { "Starting..." } else { &status });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                w::hint(ui, &format!("{:.0}%", fraction * 100.0));
            });
        });
        ui.add_space(8.0);
        w::card(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            if steps.is_empty() {
                w::hint(ui, "Preparing...");
            }
            for (i, s) in steps.iter().enumerate() {
                let last = i + 1 == steps.len();
                ui.horizontal(|ui| {
                    if last {
                        w::icon(ui, Icon::Play, 11.0, p.accent_text);
                        ui.label(RichText::new(s).monospace().color(p.text));
                    } else {
                        w::icon(ui, Icon::Check, 12.0, p.success);
                        ui.label(RichText::new(s).monospace().color(p.text_dim));
                    }
                });
            }
        });
        bottom_bar(ui, p, "Step 3 of 4", |ui| {
            if w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                if let Some(i) = &self.install {
                    i.cancel();
                }
            }
        });
    }

    fn page_done(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        let (title, text) = match self.mode {
            Mode::Upgrade => ("Upgrade complete", format!("Flash Metadata Editor was upgraded to {VERSION}.")),
            Mode::Reinstall => ("Reinstalled", format!("Flash Metadata Editor {VERSION} was reinstalled.")),
            _ => ("All done", format!("Flash Metadata Editor {VERSION} was installed successfully.")),
        };
        Self::heading(ui, p, title, &text);
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                pill(ui, p, "Installed", p.success);
                path_text(ui, p, &self.folder);
            });
            ui.add_space(2.0);
            w::hint(ui, "Uninstall any time from Settings › Apps › Installed apps.");
        });
        ui.add_space(10.0);
        w::card(ui, |ui| {
            w::toggle_label(ui, &mut self.launch, "Launch Flash Metadata Editor now");
        });
        bottom_bar(ui, p, "Step 4 of 4", |ui| {
            if w::button(ui, ButtonKind::Primary, None, "Finish").clicked() {
                if self.launch {
                    self.launch_app();
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        });
    }

    fn page_failed(&mut self, ui: &mut Ui, ctx: &egui::Context, p: &Palette) {
        Self::heading(ui, p, "Setup didn't finish", "Nothing was changed if the installation stopped part-way: Windows Installer rolls it back.");
        w::card(ui, |ui| {
            ui.label(RichText::new(&self.error).color(p.danger));
            ui.add_space(4.0);
            w::hint(ui, &format!("Details are in the log: {}", self.log.display()));
        });
        let log = self.log.clone();
        bottom_bar(ui, p, "", |ui| {
            if w::button(ui, ButtonKind::Primary, None, "Close").clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            if log.is_file() && w::button(ui, ButtonKind::Secondary, None, "Open log").clicked() {
                ctx.open_url(egui::OpenUrl::new_tab(format!("file:///{}", log.to_string_lossy().replace('\\', "/"))));
            }
            if w::button(ui, ButtonKind::Ghost, None, "Try again").clicked() {
                self.install = None;
                self.page = Page::Options;
            }
        });
    }
}

impl eframe::App for Wizard {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_install();
        let p = palette(ctx);
        CentralPanel::default().frame(Frame::none().fill(p.bg)).show(ctx, |ui| {
            let full = ui.max_rect();
            let title = Rect::from_min_size(full.min, vec2(full.width(), TITLE_H));
            let side = Rect::from_min_max(Pos2::new(full.left(), title.bottom()), Pos2::new(full.left() + SIDE_W, full.bottom()));
            let content = Rect::from_min_max(Pos2::new(side.right(), title.bottom()), full.max);

            self.sidebar(ui, side);
            let mut child = ui.new_child(
                UiBuilder::new().max_rect(content.shrink2(vec2(30.0, 0.0)).with_min_y(content.top() + 26.0)).layout(Layout::top_down(Align::Min)),
            );
            child.set_clip_rect(content);
            self.content(&mut child, ctx, &p);
            self.title_bar(ui, title, &p);
            // window outline
            ui.painter().rect_stroke(full.shrink(0.5), Rounding::ZERO, Stroke::new(1.0_f32, p.border_strong));
        });
    }
}

/* ------------------------------------------------------------- helpers */

/// Action bar pinned to the bottom of the content area; buttons are laid out right to left.
fn bottom_bar(ui: &mut Ui, p: &Palette, step: &str, add: impl FnOnce(&mut Ui)) {
    let clip = ui.clip_rect();
    let bar = Rect::from_min_max(Pos2::new(clip.left(), clip.bottom() - BAR_H), clip.max);
    ui.painter().rect_filled(bar, Rounding::ZERO, p.surface);
    ui.painter().line_segment([bar.left_top(), bar.right_top()], Stroke::new(1.0_f32, p.border));
    ui.painter().text(Pos2::new(bar.left() + 30.0, bar.center().y), Align2::LEFT_CENTER, step, font(12.5), p.text_faint);
    let mut child = ui.new_child(UiBuilder::new().max_rect(bar.shrink2(vec2(20.0, 14.0))).layout(Layout::right_to_left(Align::Center)));
    add(&mut child);
}

/// A file path on one line, cut short with "..." if it doesn't fit (full path on hover).
fn path_text(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).size(12.0).color(p.text_faint)).truncate());
}

fn pill(ui: &mut Ui, p: &Palette, text: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font_semibold(12.0), color);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 32.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(12.0), color.gamma_multiply(if p.dark { 0.18 } else { 0.12 }));
    w::paint_icon(ui.painter(), Rect::from_center_size(Pos2::new(rect.left() + 13.0, rect.center().y), vec2(11.0, 11.0)), Icon::Check, color);
    ui.painter().galley(Pos2::new(rect.left() + 23.0, rect.center().y - g.size().y / 2.0), g, color);
}

fn version_boxes(ui: &mut Ui, p: &Palette, old: &str, new: &str) {
    ui.horizontal(|ui| {
        let wdt = (ui.available_width() - 40.0) / 2.0;
        for (i, (label, value)) in [("Installed", old), ("New version", new)].iter().enumerate() {
            let (r, _) = ui.allocate_exact_size(vec2(wdt, 62.0), Sense::hover());
            let is_new = i == 1;
            ui.painter().rect_filled(r, Rounding::same(8.0), p.surface_alt);
            ui.painter().rect_stroke(r.shrink(0.5), Rounding::same(8.0), Stroke::new(1.0_f32, if is_new { p.accent } else { p.border }));
            ui.painter().text(r.left_top() + vec2(14.0, 18.0), Align2::LEFT_CENTER, *label, font(11.5), p.text_faint);
            ui.painter().text(r.left_top() + vec2(14.0, 40.0), Align2::LEFT_CENTER, *value, font_semibold(17.0), if is_new { p.accent_text } else { p.text });
            if i == 0 {
                let (a, _) = ui.allocate_exact_size(vec2(24.0, 62.0), Sense::hover());
                // right arrow
                let c = a.center();
                let st = Stroke::new(2.0_f32, p.accent_text);
                ui.painter().line_segment([c - vec2(7.0, 0.0), c + vec2(7.0, 0.0)], st);
                ui.painter().add(Shape::line(vec![c + vec2(2.0, -5.0), c + vec2(7.0, 0.0), c + vec2(2.0, 5.0)], st));
            }
        }
    });
}
