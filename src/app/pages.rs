//! The pages: Files, General, track pages, Attachments, Preview, Output &
//! history, Settings and About.

use std::path::{Path, PathBuf};

use eframe::egui::{self, vec2, Align, Align2, Color32, CursorIcon, Layout, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Shape, Stroke, Ui};

use super::helpers::*;
use super::{badge_color, plural, App, Page, ProbeState, RunKind, StatusKind};
use crate::backup::Batch;
use crate::model::{badge, CoverMode, Format, NameCond, Rule, Track, TrackKind};
use crate::names;
use crate::plan::{self, Op};
use crate::probe::TrackInfo;
use crate::runner::LogKind;
use crate::settings::{builtin_dir, detect_installed, ThemeMode, ToolsMode};
use crate::theme::{font, font_semibold, palette, Palette};
use crate::update;
use crate::widgets::{self as w, ButtonKind, Icon, Picked, PickerSource};
use crate::winutil;

const MAX_TRACKS: usize = 200;
const MAX_RULES: usize = 20;

/// Small coloured label drawn at a position (for badges inside list rows).
fn paint_pill(ui: &Ui, p: &Palette, at: Pos2, text: &str, color: Color32) -> f32 {
    let g = ui.painter().layout_no_wrap(text.to_string(), font_semibold(10.5), color);
    let size = vec2(g.size().x + 14.0, 18.0);
    let r = Rect::from_min_size(Pos2::new(at.x, at.y - 9.0), size);
    ui.painter().rect_filled(r, Rounding::same(9.0), color.gamma_multiply(if p.dark { 0.18 } else { 0.12 }));
    ui.painter().galley(r.center() - g.size() / 2.0, g, color);
    size.x
}

fn reset_button(ui: &mut Ui) -> bool {
    w::button(ui, ButtonKind::Ghost, Some(Icon::Reset), "Reset this page").on_hover_text("Turn off every change on this page").clicked()
}

/// Page title with a "Reset this page" button on the right.
fn header_with_reset(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str, can_reset: bool) -> bool {
    let mut reset = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(font_semibold(24.0)).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(can_reset, |ui| reset = reset_button(ui));
        });
    });
    ui.label(RichText::new(subtitle).size(13.0).color(p.text_dim));
    ui.add_space(14.0);
    reset
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

impl App {
    fn formats(&self) -> (bool, bool) {
        let mp4 = self.files.iter().any(|f| Format::of(f) == Some(Format::Mp4));
        let mkv = self.files.iter().any(|f| Format::of(f) == Some(Format::Matroska));
        (mkv, mp4)
    }

    /* ================================================================ Files */

    pub(super) fn page_files(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        page_header(ui, &p, "Files", "MKV, WebM, MP4, M4V and MOV files to edit. Drag files or folders onto the window, or drag rows to reorder them.");
        let ctx = ui.ctx().clone();

        ui.horizontal(|ui| {
            if w::button(ui, ButtonKind::Secondary, Some(Icon::AddFile), "Add files").clicked() {
                self.pick_video_files(&ctx);
            }
            if w::button(ui, ButtonKind::Secondary, Some(Icon::AddFolder), "Add folder").clicked() {
                self.pick_video_folder(&ctx);
            }
            if let Some(scan) = &self.scan {
                ui.add_space(8.0);
                ui.add(egui::Spinner::new().size(16.0).color(p.accent_text));
                ui.label(RichText::new(format!("Searching… {} found", scan.found)).size(13.0).color(p.text_dim));
                if w::button(ui, ButtonKind::Ghost, Some(Icon::Stop), "Stop").clicked() {
                    scan.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has = !self.files.is_empty();
                let sel = !self.selected.is_empty();
                if ui.add_enabled_ui(has, |ui| w::icon_button(ui, Icon::Trash, "Clear the list", Some(p.danger))).inner.clicked() {
                    self.files.clear();
                    self.selected.clear();
                }
                if ui.add_enabled_ui(sel, |ui| w::icon_button(ui, Icon::Remove, "Remove selected (Delete)", Some(p.danger))).inner.clicked() {
                    self.remove_selected();
                }
                ui.add_space(6.0);
                if ui.add_enabled_ui(sel, |ui| w::icon_button(ui, Icon::Bottom, "Move to bottom", None)).inner.clicked() {
                    self.move_selected(2);
                }
                if ui.add_enabled_ui(sel, |ui| w::icon_button(ui, Icon::Down, "Move down", None)).inner.clicked() {
                    self.move_selected(1);
                }
                if ui.add_enabled_ui(sel, |ui| w::icon_button(ui, Icon::Up, "Move up", None)).inner.clicked() {
                    self.move_selected(-1);
                }
                if ui.add_enabled_ui(sel, |ui| w::icon_button(ui, Icon::Top, "Move to top", None)).inner.clicked() {
                    self.move_selected(-2);
                }
                if sel {
                    ui.label(RichText::new(format!("{} selected", self.selected.len())).size(12.5).color(p.text_dim));
                } else if has {
                    let mut counts: Vec<(String, usize)> = Vec::new();
                    for f in &self.files {
                        let b = badge(f);
                        match counts.iter_mut().find(|(k, _)| *k == b) {
                            Some(c) => c.1 += 1,
                            None => counts.push((b, 1)),
                        }
                    }
                    let n = self.files.len();
                    let parts: Vec<String> = counts.iter().map(|(k, c)| format!("{c} {k}")).collect();
                    ui.label(RichText::new(format!("{} file{} · {}", n, plural(n), parts.join(" · "))).size(12.5).color(p.text_faint));
                }
            });
        });
        ui.add_space(8.0);

        let focus = self.anchor.filter(|&i| i < self.files.len()).unwrap_or(0);
        let detail_rows = match self.files.get(focus).and_then(|f| self.info(f)) {
            Some(info) => info.tracks.len().max(1),
            None => 1,
        };
        let detail_h = if self.files.is_empty() { 0.0 } else { (90.0 + detail_rows as f32 * 26.0).min(240.0) };
        let avail = ui.available_size();
        let list_h = if detail_h > 0.0 { (avail.y - detail_h - 12.0).max(140.0) } else { avail.y };
        let (rect, _) = ui.allocate_exact_size(vec2(avail.x, list_h), Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(10.0), p.surface);
        ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));

        if self.files.is_empty() {
            let r = rect.shrink(18.0);
            let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
            ui.painter().extend(Shape::dashed_line(&pts, Stroke::new(1.5_f32, p.border_strong), 8.0, 6.0));
            let c = r.center();
            w::paint_icon(ui.painter(), Rect::from_center_size(c - vec2(0.0, 34.0), vec2(40.0, 40.0)), Icon::Drop, p.text_faint);
            ui.painter().text(c + vec2(0.0, 6.0), Align2::CENTER_CENTER, "Drop video files or folders here", font_semibold(17.0), p.text);
            ui.painter().text(c + vec2(0.0, 32.0), Align2::CENTER_CENTER, "MKV, WebM, MP4, M4V or MOV  ·  or use Add files / Add folder above", font(13.5), p.text_dim);
            return;
        }

        let first_info = self.files.first().and_then(|f| self.info(f)).cloned();
        let inner = rect.shrink2(vec2(6.0, 6.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        child.spacing_mut().item_spacing.y = 0.0;
        let row_h = 64.0;
        let total = self.files.len();
        let (shift, cmd) = child.input(|i| (i.modifiers.shift, i.modifiers.command));
        let pointer = child.input(|i| i.pointer.interact_pos());
        let released = child.input(|i| i.pointer.any_released());
        let mut clicked: Option<usize> = None;
        let mut drag_start: Option<usize> = None;
        let mut drop_at: Option<usize> = None;
        let dragging = self.drag;
        ScrollArea::vertical().auto_shrink([false, false]).show_rows(&mut child, row_h, total, |ui, range| {
            let width = ui.available_width();
            for i in range {
                let (r, resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click_and_drag());
                let selected = self.selected.contains(&i);
                if dragging == Some(i) {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), Rounding::same(7.0), p.surface_alt);
                } else if selected {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), Rounding::same(7.0), p.accent_soft);
                } else if resp.hovered() && dragging.is_none() {
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 1.0)), Rounding::same(7.0), p.surface_alt);
                }
                let f = &self.files[i];
                let name = file_name(f);
                let dir = f.parent().map(|d| d.to_string_lossy().to_string()).unwrap_or_default();
                let grip = Rect::from_center_size(Pos2::new(r.left() + 14.0, r.center().y), vec2(14.0, 14.0));
                w::paint_icon(ui.painter(), grip, Icon::Grip, if resp.hovered() { p.text_dim } else { p.border_strong });
                w::paint_icon(
                    ui.painter(),
                    Rect::from_center_size(Pos2::new(r.left() + 38.0, r.center().y), vec2(18.0, 18.0)),
                    Icon::Video,
                    if selected { p.accent_text } else { p.text_faint },
                );

                let (summary, summary_color) = match self.probes.get(f) {
                    Some(ProbeState::Done(info)) => (self.summary(info), p.text_dim),
                    Some(ProbeState::Failed(e)) => (format!("Couldn't read this file: {e}"), p.warning),
                    _ => ("Reading…".to_string(), p.text_faint),
                };
                let differs = i > 0
                    && match (&first_info, self.info(f)) {
                        (Some(a), Some(b)) => !a.same_layout(b),
                        _ => false,
                    };
                let text_left = r.left() + 60.0;
                let clip = ui.painter().with_clip_rect(r.with_max_x(r.right() - 40.0));
                let name_g = ui.painter().layout_no_wrap(name.clone(), font_semibold(14.0), p.text);
                let name_w = name_g.size().x.min(r.width() - 260.0);
                clip.galley(Pos2::new(text_left, r.top() + 14.0 - name_g.size().y / 2.0), name_g, p.text);
                let mut bx = text_left + name_w + 8.0;
                bx += paint_pill(ui, &p, Pos2::new(bx, r.top() + 14.0), &badge(f), badge_color(&p, f)) + 6.0;
                if differs {
                    paint_pill(ui, &p, Pos2::new(bx, r.top() + 14.0), "Different tracks", p.warning);
                }
                clip.text(Pos2::new(text_left, r.top() + 33.0), Align2::LEFT_CENTER, &summary, font(12.5), summary_color);
                clip.text(Pos2::new(text_left, r.top() + 50.0), Align2::LEFT_CENTER, &dir, font(11.5), p.text_faint);
                ui.painter().text(Pos2::new(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, (i + 1).to_string(), font(12.0), p.text_faint);

                let resp = if differs {
                    resp.on_hover_text("Its tracks don't line up with the first file's, so Track 1, 2… may be different languages here. Rules (on the track pages) avoid this.")
                } else {
                    resp
                };
                if resp.hovered() && dragging.is_none() {
                    ui.ctx().set_cursor_icon(if resp.hover_pos().map(|pp| pp.x < r.left() + 26.0).unwrap_or(false) { CursorIcon::Grab } else { CursorIcon::Default });
                }
                if resp.drag_started() {
                    drag_start = Some(i);
                }
                if resp.clicked() {
                    clicked = Some(i);
                }
                if dragging.is_some() {
                    if let Some(pp) = pointer {
                        if r.contains(pp) || (pp.y >= r.top() && pp.y < r.bottom()) {
                            let at = if pp.y < r.center().y { i } else { i + 1 };
                            drop_at = Some(at);
                            let y = if at == i { r.top() } else { r.bottom() };
                            ui.painter().line_segment([Pos2::new(r.left() + 4.0, y), Pos2::new(r.right() - 4.0, y)], Stroke::new(2.5_f32, p.accent));
                        }
                    }
                }
            }
        });
        if let Some(i) = drag_start {
            self.drag = Some(i);
        }
        if self.drag.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if drop_at.is_some() {
                self.drop_at = drop_at;
            }
            if released {
                if let (Some(from), Some(to)) = (self.drag, self.drop_at) {
                    self.move_row(from, to);
                }
                self.drag = None;
                self.drop_at = None;
            }
        }

        // details of the focused file
        ui.add_space(12.0);
        let focus_path = self.files[focus.min(self.files.len() - 1)].clone();
        let focus_name = file_name(&focus_path);
        let state = self.probes.get(&focus_path).cloned();
        let rows: Vec<(TrackInfo, usize)> = match &state {
            Some(ProbeState::Done(info)) => {
                let mut counters = [0usize; 3];
                info.tracks
                    .iter()
                    .map(|t| {
                        let k = t.kind as usize;
                        counters[k] += 1;
                        (t.clone(), counters[k])
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let langs: Vec<String> = rows.iter().map(|(t, _)| format!("{} ({})", self.lang_name(&t.language), t.language)).collect();
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                w::icon(ui, Icon::Files, 16.0, p.accent_text);
                ui.label(RichText::new("Current details").font(font_semibold(14.5)).color(p.text));
                ui.label(RichText::new(&focus_name).size(12.5).color(p.text_dim));
            });
            match &state {
                Some(ProbeState::Failed(e)) => {
                    ui.label(RichText::new(format!("Couldn't read this file: {e}")).color(p.warning));
                    if Format::of(&focus_path) == Some(Format::Matroska) {
                        w::hint(ui, "MKV details are read with mkvmerge from MKVToolNix (see Settings).");
                    }
                }
                Some(ProbeState::Done(info)) => {
                    ui.horizontal(|ui| {
                        fixed_text(ui, "Title", 78.0, p.text_dim, false);
                        let t = if info.title.is_empty() { "(none)".to_string() } else { info.title.clone() };
                        ui.label(RichText::new(t).size(13.0).color(if info.title.is_empty() { p.text_faint } else { p.text }));
                        if info.has_cover {
                            pill(ui, &p, "Cover art", p.accent_text);
                        }
                    });
                    if rows.is_empty() {
                        w::hint(ui, "This file has no video, audio or subtitle tracks.");
                    }
                    ScrollArea::vertical().id_salt("track-details").max_height(detail_h - 90.0).auto_shrink([false, true]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (idx, (t, n)) in rows.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let (ic, label) = match t.kind {
                                    TrackKind::Video => (Icon::Video, "Video"),
                                    TrackKind::Audio => (Icon::Audio, "Audio"),
                                    TrackKind::Subtitle => (Icon::Subtitles, "Subtitle"),
                                };
                                w::icon(ui, ic, 15.0, p.text_dim);
                                let avail = (ui.available_width() - 200.0).max(360.0);
                                fixed_text(ui, &format!("{label} {n}"), 78.0, p.text, true);
                                fixed_text(ui, &t.format(), avail * 0.26, p.text_dim, false);
                                fixed_text(ui, &langs[idx], avail * 0.36, p.text, false);
                                let name = if t.name.is_empty() { "-".to_string() } else { format!("\"{}\"", t.name) };
                                fixed_text(ui, &name, avail * 0.38 - 78.0, if t.name.is_empty() { p.text_faint } else { p.text_dim }, false);
                                if t.default && t.kind != TrackKind::Video {
                                    pill(ui, &p, if info.format == Format::Mp4 { "Enabled" } else { "Default" }, p.accent_text);
                                }
                                if t.forced {
                                    pill(ui, &p, "Forced", p.warning);
                                }
                                if !t.enabled && info.format == Format::Matroska {
                                    pill(ui, &p, "Disabled", p.danger);
                                }
                            });
                        }
                    });
                }
                _ => w::hint(ui, "Reading…"),
            }
        });
        if let Some(i) = clicked {
            if shift {
                let a = self.anchor.unwrap_or(i);
                let (lo, hi) = if a <= i { (a, i) } else { (i, a) };
                if !cmd {
                    self.selected.clear();
                }
                self.selected.extend(lo..=hi);
            } else if cmd {
                if !self.selected.remove(&i) {
                    self.selected.insert(i);
                }
                self.anchor = Some(i);
            } else {
                self.selected.clear();
                self.selected.insert(i);
                self.anchor = Some(i);
            }
        }
    }

    /* ============================================================== General */

    pub(super) fn page_general(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let can_reset = self.ch.general_count() > 0;
        if header_with_reset(ui, &p, "General", "File-wide changes applied to every file in the list.", can_reset) {
            let und = self.und;
            let fresh = crate::model::Changes::new(und);
            self.ch.general = fresh.general;
            self.ch.meta = fresh.meta;
            self.ch.cover = fresh.cover;
        }
        let (has_mkv, has_mp4) = self.formats();
        let example_file = self.files.first().cloned();
        let mut browse_chapters = false;
        let mut browse_tags = false;
        let mut browse_cover = false;
        scroll_page(ui, |ui| {
            let ch = &mut self.ch;
            // ---- title
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Edit), "Title", "The title players show for the file.");
                w::toggle_label(ui, &mut ch.general.set_title, "Change the title");
                ui.add_enabled_ui(ch.general.set_title, |ui| {
                    ui.add_space(4.0);
                    w::row(ui, "Pattern", LABEL_W, |ui| {
                        let wdt = ui.available_width().min(560.0);
                        w::text_field(ui, &mut ch.general.title.text, "e.g. {show} - S{season}E{episode} - {episode_title}", wdt);
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(LABEL_W + 8.0);
                        ui.horizontal_wrapped(|ui| {
                        for t in names::TOKENS {
                            let r = ui.add(egui::Button::new(RichText::new(*t).monospace().size(12.0).color(p.accent_text)).fill(p.accent_soft).stroke(Stroke::NONE).rounding(Rounding::same(6.0)));
                            if r.on_hover_text("Add to the pattern").clicked() {
                                ch.general.title.text.push_str(t);
                            }
                        }
                        });
                    });
                    if ch.general.title.text.contains("{num}") {
                        numbering(ui, &p, &mut ch.general.title);
                    }
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.add_space(LABEL_W + 8.0);
                        match &example_file {
                            Some(f) => {
                                let stem = crate::model::file_stem(f);
                                let parts = names::parse(&stem);
                                let mut t = ch.general.title.text.replace("{num}", &crate::model::pad_number(ch.general.title.padding, ch.general.title.start));
                                t = names::fill(&t, &parts, &stem);
                                ui.label(RichText::new("Example:").size(12.5).color(p.text_dim));
                                ui.label(RichText::new(if t.trim().is_empty() { "(empty)".into() } else { t }).size(12.5).strong().color(p.text));
                                ui.label(RichText::new(format!("from \"{}\"", file_name(f))).size(12.0).color(p.text_faint));
                            }
                            None => w::hint(ui, "{show}, {season}, {episode} and {episode_title} are read from each file name, e.g. \"Show - S01E05 - Title\"."),
                        }
                    });
                });
            });
            ui.add_space(12.0);

            // ---- show tags
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Tag), "Tags", "Show details that Plex, Jellyfin and Apple TV read. MKV gets Matroska tags; MP4 and MOV get iTunes-style tags.");
                ui.horizontal(|ui| {
                    w::toggle(ui, &mut ch.meta.set);
                    ui.label(RichText::new("Set tags").color(p.text));
                    ui.add_space(8.0);
                    w::hint(ui, "Fields left empty are filled from each file name where possible, or left unchanged");
                });
                ui.add_enabled_ui(ch.meta.set, |ui| {
                    ui.add_space(4.0);
                    w::row(ui, "Show", LABEL_W, |ui| {
                        w::text_field(ui, &mut ch.meta.show, "from the file name", 230.0);
                        ui.add_space(10.0);
                        ui.label(RichText::new("Year").color(p.text));
                        w::text_field(ui, &mut ch.meta.year, "from the file name", 140.0);
                    });
                    w::row(ui, "Season / episode", LABEL_W, |ui| {
                        let mut i = if ch.meta.season_episode { 0 } else { 1 };
                        if w::segmented(ui, &mut i, &["From the file name (S01E05)", "Leave unchanged"]) {
                            ch.meta.season_episode = i == 0;
                        }
                    });
                    w::row(ui, "Genre", LABEL_W, |ui| {
                        w::text_field(ui, &mut ch.meta.genre, "optional, e.g. Sci-Fi", 230.0);
                    });
                    w::row(ui, "Description", LABEL_W, |ui| {
                        let wdt = ui.available_width().min(560.0);
                        w::text_field(ui, &mut ch.meta.description, "optional", wdt);
                    });
                    if has_mkv {
                        ui.horizontal(|ui| {
                            ui.add_space(LABEL_W + 8.0);
                            w::hint(ui, "MKV: replaces the file's existing global tags.");
                        });
                    }
                });
            });
            ui.add_space(12.0);

            // ---- cover art
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Image), "Cover art", "");
                ui.horizontal(|ui| {
                    w::toggle(ui, &mut ch.cover.set);
                    ui.label(RichText::new("Add cover art").color(p.text));
                    ui.add_space(10.0);
                    ui.add_enabled_ui(ch.cover.set, |ui| {
                        let mut i = if ch.cover.mode == CoverMode::FromFolder { 0 } else { 1 };
                        if w::segmented(ui, &mut i, &["From each file's folder", "One image for all"]) {
                            ch.cover.mode = if i == 0 { CoverMode::FromFolder } else { CoverMode::OneImage };
                        }
                    });
                });
                ui.add_enabled_ui(ch.cover.set, |ui| {
                    if ch.cover.mode == CoverMode::OneImage {
                        w::row(ui, "Image", LABEL_W, |ui| {
                            let wdt = (ui.available_width() - 100.0).min(470.0);
                            w::text_field(ui, &mut ch.cover.image, "A JPEG or PNG image", wdt);
                            if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Browse").clicked() {
                                browse_cover = true;
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.add_space(46.0);
                            w::hint(ui, "Looks for cover.jpg, poster.jpg or folder.jpg (or .png) next to each file. Replaces existing cover art.");
                        });
                    }
                });
            });
            ui.add_space(12.0);

            // ---- MKV only
            let mkv_note = if has_mp4 { "  (MKV only: MP4 / MOV files are skipped)" } else { "" };
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Files), "Chapters", &format!("Remove chapters, or replace them from an XML / OGM text file.{mkv_note}"));
                browse_chapters = source_card(ui, &p, "chapters", &mut ch.general.chapters);
            });
            ui.add_space(12.0);
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::General), "Tags from a file", &format!("Remove all tags, or replace them from a Matroska tags XML file.{mkv_note}"));
                browse_tags = source_card(ui, &p, "tags", &mut ch.general.tags);
            });
            ui.add_space(12.0);
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Terminal), "Extra parameters", &format!("Additional mkvpropedit arguments for every file. These can't be undone.{mkv_note}"));
                w::toggle_label(ui, &mut ch.general.set_extra, "Add extra parameters");
                ui.add_enabled_ui(ch.general.set_extra, |ui| {
                    ui.add_space(4.0);
                    w::row(ui, "Parameters", LABEL_W, |ui| {
                        let wdt = ui.available_width().min(560.0);
                        w::text_field(ui, &mut ch.general.extra, "e.g. --edit info --set date=2024-01-01T00:00:00Z", wdt);
                    });
                });
            });
        });
        if browse_chapters {
            if let Some(f) = self.pick_any_file("Choose a chapters file", Some(("Chapters (XML, text)", &["xml", "txt"][..]))) {
                self.ch.general.chapters.value = f;
            }
        }
        if browse_tags {
            if let Some(f) = self.pick_any_file("Choose a tags file", Some(("Tags (XML)", &["xml"][..]))) {
                self.ch.general.tags.value = f;
            }
        }
        if browse_cover {
            if let Some(f) = self.pick_any_file("Choose a cover image", Some(("Images (JPEG, PNG)", &["jpg", "jpeg", "png"][..]))) {
                self.ch.cover.image = f;
            }
        }
    }

    /* =========================================================== Tracks */

    pub(super) fn page_tracks(&mut self, ui: &mut Ui, kind: TrackKind) {
        let p = palette(ui.ctx());
        let k = kind as usize;
        let (title, noun) = match kind {
            TrackKind::Video => ("Video tracks", "video"),
            TrackKind::Audio => ("Audio tracks", "audio"),
            TrackKind::Subtitle => ("Subtitle tracks", "subtitle"),
        };
        let can_reset = self.ch.kinds[k].change_count() > 0 || self.ch.kinds[k].use_rules || self.ch.kinds[k].only_one_default;
        if header_with_reset(ui, &p, title, &format!("Change the flags, name and language of {noun} tracks."), can_reset) {
            self.ch.kinds[k] = crate::model::KindChanges::new(self.und);
            self.cur_track[k] = 0;
            self.filled_from = None;
        }
        let (has_mkv, has_mp4) = self.formats();

        // mode
        ui.horizontal(|ui| {
            ui.label(RichText::new("Choose tracks by").color(p.text_dim));
            let mut i = usize::from(self.ch.kinds[k].use_rules);
            if w::segmented(ui, &mut i, &["Position (Track 1, 2…)", "Rules (language / name)"]) {
                self.ch.kinds[k].use_rules = i == 1;
                self.picker.close();
            }
            ui.add_space(6.0);
            w::hint(ui, if self.ch.kinds[k].use_rules { "Rules find the right track in every file, even when the order differs." } else { "Track 1 is the first track of this type in each file." });
        });
        ui.horizontal(|ui| {
            w::toggle(ui, &mut self.ch.kinds[k].only_one_default);
            ui.label(RichText::new("Only one default").color(p.text));
            ui.add_space(6.0);
            w::hint(ui, &format!("When a track is made default, the other {noun} tracks in the file stop being default"));
        });
        ui.add_space(6.0);
        let mp4_default = if has_mp4 { "MP4/MOV: sets \"enabled\"" } else { "" };
        let hints = [
            if has_mp4 && has_mkv { "Players may use this track (MP4/MOV: same as Default)" } else if has_mp4 { "MP4/MOV: same as Default" } else { "Players may use this track" },
            if has_mp4 { mp4_default } else { "Picked automatically by players" },
            if has_mp4 && !has_mkv { "Not supported in MP4/MOV files" } else if has_mp4 { "Always shown (MP4/MOV: not supported, skipped)" } else { "Always shown (e.g. foreign-language subtitles)" },
        ];

        if self.ch.kinds[k].use_rules {
            self.rules_editor(ui, &p, kind, hints);
        } else {
            self.position_editor(ui, &p, kind, hints);
        }
    }

    fn position_editor(&mut self, ui: &mut Ui, p: &Palette, kind: TrackKind, hints: [&str; 3]) {
        let k = kind as usize;
        let first = self.files.first().cloned();
        let first_name = first.as_ref().map(|f| file_name(f)).unwrap_or_default();
        let first_state = first.as_ref().and_then(|f| self.probes.get(f)).cloned();
        let current: Vec<TrackInfo> = match &first_state {
            Some(ProbeState::Done(info)) => info.of_kind(kind).into_iter().cloned().collect(),
            _ => Vec::new(),
        };
        let max_tracks = self.ch.kinds[k].tracks.len().max(current.len());
        let mut differs: Vec<Vec<String>> = vec![Vec::new(); max_tracks];
        if matches!(first_state, Some(ProbeState::Done(_))) {
            for f in self.files.iter().skip(1) {
                let Some(info) = self.info(f) else { continue };
                let theirs = info.of_kind(kind);
                for (n, d) in differs.iter_mut().enumerate() {
                    let a = current.get(n).map(|t| t.language.as_str());
                    let b = theirs.get(n).map(|t| t.language.as_str());
                    if a != b {
                        d.push(file_name(f));
                    }
                }
            }
        }
        let current_lang_names: Vec<String> = current.iter().map(|t| self.lang_name(&t.language)).collect();

        let mut auto = self.settings.auto_fill;
        ui.horizontal(|ui| {
            w::toggle(ui, &mut auto);
            ui.label(RichText::new("Fill in from the first file").color(p.text));
            ui.add_space(6.0);
            let (msg, color) = if !auto {
                ("Off: tracks keep the values you set".to_string(), p.text_faint)
            } else {
                match &first_state {
                    None if first.is_none() => ("Add files to see their current tracks".to_string(), p.text_faint),
                    Some(ProbeState::Done(_)) if current.is_empty() => (format!("{first_name} has no {} tracks", kind.label().to_lowercase()), p.text_faint),
                    Some(ProbeState::Done(_)) => (format!("Current values from {first_name}"), p.text_dim),
                    Some(ProbeState::Failed(e)) => (format!("Couldn't read {first_name}: {e}"), p.warning),
                    _ => (format!("Reading {first_name}…"), p.text_faint),
                }
            };
            ui.label(RichText::new(msg).size(12.5).color(color));
        });
        if auto != self.settings.auto_fill {
            self.settings.auto_fill = auto;
            self.settings.save();
            self.filled_from = None;
        }
        ui.add_space(6.0);

        let mut picked_lang = None;
        {
            let App { ch, cur_track, picker, lang_names, lang_codes, lang_index, und, .. } = self;
            let list = &mut ch.kinds[k].tracks;
            let cur = &mut cur_track[k];
            if *cur >= list.len() {
                *cur = list.len().saturating_sub(1);
            }
            ui.horizontal_wrapped(|ui| {
                for i in 0..list.len() {
                    let changes = list[i].change_count();
                    let text = match current_lang_names.get(i) {
                        Some(l) => format!("Track {} · {}", i + 1, short(l, 16)),
                        None => format!("Track {}", i + 1),
                    };
                    if chip(ui, p, &text, *cur == i, changes).clicked() {
                        *cur = i;
                        picker.close();
                    }
                }
                if list.len() < MAX_TRACKS && w::icon_button(ui, Icon::Add, "Add another track", Some(p.accent_text)).clicked() {
                    list.push(Track::new(*und));
                    *cur = list.len() - 1;
                }
                if list.len() > 1 && w::icon_button(ui, Icon::Remove, "Remove this track", Some(p.danger)).clicked() {
                    list.remove(*cur);
                    *cur = (*cur).min(list.len() - 1);
                    picker.close();
                }
            });
            ui.add_space(8.0);

            let Some(index) = lang_index.as_ref() else { return };
            let src = PickerSource { names: lang_names.as_slice(), codes: Some(lang_codes.as_slice()), index, placeholder: "Choose a language", noun: "languages", allow_custom: false };
            let t = &mut list[*cur];
            let label = kind.label();
            let tn = *cur + 1;
            scroll_page(ui, |ui| {
                w::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        w::icon(ui, match kind { TrackKind::Video => Icon::Video, TrackKind::Audio => Icon::Audio, TrackKind::Subtitle => Icon::Subtitles }, 18.0, p.accent_text);
                        ui.label(RichText::new(format!("{label} track {tn}")).font(font_semibold(15.0)).color(p.text));
                        if let Some(ci) = current.get(tn - 1) {
                            let mut meta = vec![ci.format(), current_lang_names[tn - 1].clone()];
                            if !ci.name.is_empty() {
                                meta.push(format!("\"{}\"", ci.name));
                            }
                            if ci.default {
                                meta.push("default".into());
                            }
                            if ci.forced {
                                meta.push("forced".into());
                            }
                            ui.label(RichText::new(meta.join("  ·  ")).size(12.5).color(p.text_dim));
                        } else if matches!(first_state, Some(ProbeState::Done(_))) {
                            ui.label(RichText::new("not in the first file").size(12.5).color(p.text_faint));
                        }
                    });
                    if let Some(d) = differs.get(tn - 1).filter(|d| !d.is_empty()) {
                        ui.horizontal(|ui| {
                            w::icon(ui, Icon::Warning, 13.0, p.warning);
                            let n = d.len();
                            let shown: Vec<&str> = d.iter().take(12).map(|s| s.as_str()).collect();
                            let more = if n > 12 { format!("\n…and {} more", n - 12) } else { String::new() };
                            ui.label(RichText::new(format!("This track is different (or missing) in {n} other file{}. Rules avoid this.", plural(n))).size(12.5).color(p.warning))
                                .on_hover_text(format!("{}{more}", shown.join("\n")));
                        });
                    }
                    ui.add_space(2.0);
                    w::toggle_label(ui, &mut t.edit, "Edit this track");
                    ui.add_space(6.0);
                    ui.add_enabled_ui(t.edit, |ui| {
                        if let Some(l) = track_fields(ui, p, t, picker, &src, ("pos", k, tn), hints, current.get(tn - 1).map(|c| c.language.clone()), &current_lang_names.get(tn - 1).cloned()) {
                            picked_lang = Some(l);
                        }
                    });
                });
            });
        }
        if let Some(l) = picked_lang {
            self.used_language(l);
        }
    }

    fn rules_editor(&mut self, ui: &mut Ui, p: &Palette, kind: TrackKind, hints: [&str; 3]) {
        let k = kind as usize;
        // which files each rule matches
        let probed: Vec<(String, Vec<Vec<usize>>)> = self
            .files
            .iter()
            .filter_map(|f| self.info(f).map(|i| (file_name(f), plan::rule_hits(&self.ch.kinds[k], kind, i, &self.langs()))))
            .collect();
        let total_files = self.files.len();
        let mut picked_lang = None;
        let mut remove = None;
        {
            let App { ch, picker, lang_names, lang_codes, lang_index, und, .. } = self;
            let Some(index) = lang_index.as_ref() else { return };
            let src = PickerSource { names: lang_names.as_slice(), codes: Some(lang_codes.as_slice()), index, placeholder: "Choose a language", noun: "languages", allow_custom: false };
            let rules = &mut ch.kinds[k].rules;
            if rules.is_empty() {
                rules.push(Rule::new(*und));
            }
            scroll_page(ui, |ui| {
                for (ri, rule) in rules.iter_mut().enumerate() {
                    w::card(ui, |ui| {
                        ui.horizontal(|ui| {
                            pill(ui, p, &format!("Rule {}", ri + 1), p.accent_text);
                            ui.label(RichText::new("When the track's language is").strong().color(p.text));
                            let mut any = usize::from(rule.language.is_some());
                            if w::segmented(ui, &mut any, &["Any", "This one"]) {
                                rule.language = if any == 1 { Some(rule.language.unwrap_or(rule.track.language)) } else { None };
                            }
                            if let Some(l) = rule.language {
                                if let Some(Picked::Index(i)) = picker.field(ui, ("rule-lang", k, ri), Some(l), src.names[l], &src, 200.0) {
                                    rule.language = Some(i);
                                    picked_lang = Some(i);
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if w::icon_button(ui, Icon::Close, "Remove this rule", Some(p.danger)).clicked() {
                                    remove = Some(ri);
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.add_space(60.0);
                            ui.label(RichText::new("and its name").color(p.text_dim));
                            let mut i = match rule.name_cond {
                                NameCond::Anything => 0,
                                NameCond::Contains => 1,
                                NameCond::DoesntContain => 2,
                            };
                            if w::segmented(ui, &mut i, &["is anything", "contains", "doesn't contain"]) {
                                rule.name_cond = [NameCond::Anything, NameCond::Contains, NameCond::DoesntContain][i];
                            }
                            if rule.name_cond != NameCond::Anything {
                                w::text_field(ui, &mut rule.name_text, "e.g. Commentary", 180.0);
                            }
                        });
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);
                        rule.track.edit = true;
                        if let Some(l) = track_fields(ui, p, &mut rule.track, picker, &src, ("rule", k, ri), hints, None, &None) {
                            picked_lang = Some(l);
                        }
                        // matches
                        ui.add_space(2.0);
                        let mut files_hit = 0;
                        let mut tracks_hit = 0;
                        let mut exactly_one = true;
                        let mut misses = Vec::new();
                        for (name, hits) in &probed {
                            let n = hits.get(ri).map(|h| h.len()).unwrap_or(0);
                            if n > 0 {
                                files_hit += 1;
                                tracks_hit += n;
                            } else {
                                misses.push(name.clone());
                            }
                            exactly_one &= n == 1;
                        }
                        ui.horizontal(|ui| {
                            ui.add_space(46.0);
                            if probed.is_empty() {
                                w::hint(ui, if total_files == 0 { "Add files to see which tracks this rule matches" } else { "Reading files…" });
                            } else {
                                w::icon(ui, Icon::Check, 13.0, if files_hit > 0 { p.success } else { p.text_faint });
                                let text = if exactly_one {
                                    format!("Matches 1 track in each of {} file{}", probed.len(), plural(probed.len()))
                                } else {
                                    format!("Matches {} track{} in {} of {} files", tracks_hit, plural(tracks_hit), files_hit, probed.len())
                                };
                                ui.label(RichText::new(text).size(12.5).color(p.text_dim));
                                if !misses.is_empty() {
                                    let shown: Vec<String> = misses.iter().take(2).cloned().collect();
                                    let more = if misses.len() > 2 { format!(" and {} more", misses.len() - 2) } else { String::new() };
                                    ui.label(RichText::new(format!("·  no match in {}{more}", shown.join(", "))).size(12.5).color(p.warning))
                                        .on_hover_text(misses.join("\n"));
                                }
                            }
                        });
                    });
                    ui.add_space(10.0);
                }
                if rules.len() < MAX_RULES && w::button(ui, ButtonKind::Secondary, Some(Icon::Add), "Add rule").clicked() {
                    rules.push(Rule::new(*und));
                }
                ui.add_space(4.0);
                w::hint(ui, "Rules are applied in order; a later rule wins where two change the same thing.");
            });
            if let Some(i) = remove {
                rules.remove(i);
                picker.close();
            }
        }
        if let Some(l) = picked_lang {
            self.used_language(l);
        }
    }

    /* ======================================================== Attachments */

    pub(super) fn page_attachments(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let can_reset = self.ch.attachment_count() > 0;
        let sub = if self.formats().1 {
            "Add, replace or delete attached files such as fonts. MKV only: MP4 / MOV files are skipped."
        } else {
            "Add, replace or delete attached files such as fonts and cover art."
        };
        if header_with_reset(ui, &p, "Attachments", sub, can_reset) {
            self.ch.att = Default::default();
            self.add_edit = None;
            self.rep_edit = None;
            self.del_edit = None;
        }
        let labels = [
            format!("Add  ({})", self.ch.att.add.len()),
            format!("Replace  ({})", self.ch.att.replace.len()),
            format!("Delete  ({})", self.ch.att.delete.len()),
        ];
        let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        if w::segmented(ui, &mut self.att_tab, &label_refs) {
            self.picker.close();
        }
        ui.add_space(10.0);
        let mut browse: Option<u8> = None;
        if self.mime_index.is_none() {
            self.mime_index = Some(crate::search::Index::new(self.mime_names.iter().copied()));
        }
        let App { ch, att_tab, add_form, add_edit, rep_form, rep_edit, del_form, del_edit, picker, mime_names, mime_index, .. } = self;
        let att = &mut ch.att;
        let Some(mindex) = mime_index.as_ref() else { return };
        let mime_src = PickerSource { names: mime_names.as_slice(), codes: None, index: mindex, placeholder: "Automatic", noun: "MIME types", allow_custom: true };
        scroll_page(ui, |ui| match *att_tab {
            0 => {
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Attachment), "Files to attach", "");
                    if att.add.is_empty() {
                        w::hint(ui, "Nothing yet. Choose a file below and press Add to list.");
                    }
                    let mut remove = None;
                    for (i, a) in att.add.iter().enumerate() {
                        let mut details = Vec::new();
                        if !a.info.name.is_empty() { details.push(format!("name: {}", a.info.name)); }
                        if !a.info.mime.is_empty() { details.push(a.info.mime.clone()); }
                        if !a.info.description.is_empty() { details.push(a.info.description.clone()); }
                        match list_row(ui, &p, Icon::File, &short_name(&a.file), &details.join("  ·  "), *add_edit == Some(i)) {
                            RowAction::Edit => { *add_form = a.clone(); *add_edit = Some(i); }
                            RowAction::Remove => remove = Some(i),
                            RowAction::None => {}
                        }
                    }
                    if let Some(i) = remove { att.add.remove(i); *add_edit = None; *add_form = super::empty_add(); }
                });
                ui.add_space(12.0);
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Add), if add_edit.is_some() { "Edit attachment" } else { "Add an attachment" }, "");
                    w::row(ui, "File", LABEL_W, |ui| {
                        let wdt = (ui.available_width() - 100.0).min(470.0);
                        w::text_field(ui, &mut add_form.file, "Path of the file to attach", wdt);
                        if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Browse").clicked() { browse = Some(0); }
                    });
                    info_rows(ui, &mut add_form.info, picker, &mime_src, "add");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(LABEL_W + 8.0);
                        let ok = !add_form.file.trim().is_empty();
                        let label = if add_edit.is_some() { "Save changes" } else { "Add to list" };
                        if ui.add_enabled_ui(ok, |ui| w::button(ui, ButtonKind::Primary, Some(Icon::Check), label)).inner.clicked() {
                            let item = add_form.clone();
                            match add_edit.take() { Some(i) => att.add[i] = item, None => att.add.push(item) }
                            *add_form = super::empty_add();
                        }
                        if add_edit.is_some() && w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                            *add_edit = None;
                            *add_form = super::empty_add();
                        }
                    });
                });
            }
            1 => {
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Attachment), "Attachments to replace", "");
                    if att.replace.is_empty() {
                        w::hint(ui, "Nothing yet. Say which attachment to replace below.");
                    }
                    let mut remove = None;
                    for (i, r) in att.replace.iter().enumerate() {
                        let title = format!("{} {} → {}", r.by.label(), r.original, short_name(&r.file));
                        let mut details = Vec::new();
                        if !r.info.name.is_empty() { details.push(format!("name: {}", r.info.name)); }
                        if !r.info.mime.is_empty() { details.push(r.info.mime.clone()); }
                        match list_row(ui, &p, Icon::File, &title, &details.join("  ·  "), *rep_edit == Some(i)) {
                            RowAction::Edit => { *rep_form = r.clone(); *rep_edit = Some(i); }
                            RowAction::Remove => remove = Some(i),
                            RowAction::None => {}
                        }
                    }
                    if let Some(i) = remove { att.replace.remove(i); *rep_edit = None; *rep_form = super::empty_rep(); }
                });
                ui.add_space(12.0);
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Edit), if rep_edit.is_some() { "Edit replacement" } else { "Replace an attachment" }, "");
                    w::row(ui, "Match by", LABEL_W, |ui| {
                        let mut i = match_index(rep_form.by);
                        if w::segmented(ui, &mut i, &["Name", "ID", "MIME type"]) { rep_form.by = match_from(i); }
                    });
                    w::row(ui, "Original", LABEL_W, |ui| {
                        let wdt = ui.available_width().min(470.0);
                        w::text_field(ui, &mut rep_form.original, match_hint(rep_form.by), wdt);
                    });
                    w::row(ui, "Replace with", LABEL_W, |ui| {
                        let wdt = (ui.available_width() - 100.0).min(470.0);
                        w::text_field(ui, &mut rep_form.file, "Path of the new file", wdt);
                        if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Browse").clicked() { browse = Some(1); }
                    });
                    info_rows(ui, &mut rep_form.info, picker, &mime_src, "rep");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(LABEL_W + 8.0);
                        let ok = !rep_form.file.trim().is_empty() && !rep_form.original.trim().is_empty();
                        let label = if rep_edit.is_some() { "Save changes" } else { "Add to list" };
                        if ui.add_enabled_ui(ok, |ui| w::button(ui, ButtonKind::Primary, Some(Icon::Check), label)).inner.clicked() {
                            let item = rep_form.clone();
                            match rep_edit.take() { Some(i) => att.replace[i] = item, None => att.replace.push(item) }
                            *rep_form = super::empty_rep();
                        }
                        if rep_edit.is_some() && w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                            *rep_edit = None;
                            *rep_form = super::empty_rep();
                        }
                    });
                });
            }
            _ => {
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Trash), "Attachments to delete", "");
                    if att.delete.is_empty() {
                        w::hint(ui, "Nothing yet. Say which attachments to delete below.");
                    }
                    let mut remove = None;
                    for (i, d) in att.delete.iter().enumerate() {
                        let title = format!("{}: {}", d.by.label(), d.value);
                        match list_row(ui, &p, Icon::Trash, &title, "", *del_edit == Some(i)) {
                            RowAction::Edit => { *del_form = d.clone(); *del_edit = Some(i); }
                            RowAction::Remove => remove = Some(i),
                            RowAction::None => {}
                        }
                    }
                    if let Some(i) = remove { att.delete.remove(i); *del_edit = None; *del_form = super::empty_del(); }
                });
                ui.add_space(12.0);
                w::card(ui, |ui| {
                    w::card_header(ui, Some(Icon::Trash), if del_edit.is_some() { "Edit deletion" } else { "Delete attachments" }, "");
                    w::row(ui, "Match by", LABEL_W, |ui| {
                        let mut i = match_index(del_form.by);
                        if w::segmented(ui, &mut i, &["Name", "ID", "MIME type"]) { del_form.by = match_from(i); }
                    });
                    w::row(ui, "Value", LABEL_W, |ui| {
                        let wdt = ui.available_width().min(470.0);
                        w::text_field(ui, &mut del_form.value, match_hint(del_form.by), wdt);
                    });
                    if del_form.by == crate::model::AttachmentMatch::MimeType {
                        w::hint(ui, "Deleting by MIME type removes every attachment of that type.");
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(LABEL_W + 8.0);
                        let ok = !del_form.value.trim().is_empty();
                        let label = if del_edit.is_some() { "Save changes" } else { "Add to list" };
                        if ui.add_enabled_ui(ok, |ui| w::button(ui, ButtonKind::Primary, Some(Icon::Check), label)).inner.clicked() {
                            let item = del_form.clone();
                            match del_edit.take() { Some(i) => att.delete[i] = item, None => att.delete.push(item) }
                            *del_form = super::empty_del();
                        }
                        if del_edit.is_some() && w::button(ui, ButtonKind::Ghost, None, "Cancel").clicked() {
                            *del_edit = None;
                            *del_form = super::empty_del();
                        }
                    });
                });
            }
        });
        match browse {
            Some(0) => {
                if let Some(f) = self.pick_any_file("Choose a file to attach", None) {
                    self.add_form.file = f;
                }
            }
            Some(_) => {
                if let Some(f) = self.pick_any_file("Choose the replacement file", None) {
                    self.rep_form.file = f;
                }
            }
            None => {}
        }
    }

    /* ============================================================ Preview */

    pub(super) fn page_preview(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        page_header(ui, &p, "Preview", "Exactly what Process files will change. Nothing has been written yet.");
        if self.files.is_empty() {
            w::hint(ui, "Add some files first.");
            return;
        }
        let plans = self.plans();
        let s = plan::summarise(&plans);
        let waiting = self.pending_count();
        ui.horizontal_wrapped(|ui| {
            pill(ui, &p, &format!("{} file{} will change", s.files_changing, plural(s.files_changing)), p.accent_text);
            pill(ui, &p, &format!("{} change{}", s.changes, plural(s.changes)), p.success);
            if s.unchanged > 0 {
                pill(ui, &p, &format!("{} file{} unchanged: skipped", s.unchanged, plural(s.unchanged)), p.text_dim);
            }
            if s.unsupported > 0 {
                pill(ui, &p, &format!("{} option{} not possible", s.unsupported, plural(s.unsupported)), p.warning);
            }
            if waiting > 0 {
                pill(ui, &p, &format!("Still reading {waiting}"), p.text_faint);
            } else if s.unreadable > 0 {
                pill(ui, &p, &format!("{} couldn't be read", s.unreadable), p.danger);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                w::hint(ui, "Undo backups are saved before writing");
            });
        });
        ui.add_space(10.0);
        let avail = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(10.0), p.surface);
        ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(16.0, 12.0))).layout(Layout::top_down(Align::Min)));
        if self.ch.count() == 0 {
            child.add_space(20.0);
            w::hint(&mut child, "Nothing to change yet: turn on an option in General, a track page or Attachments.");
            return;
        }
        ScrollArea::vertical().auto_shrink([false, false]).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            // changing files first, then unchanged ones
            let mut order: Vec<&plan::FilePlan> = plans.iter().filter(|x| x.will_change()).collect();
            order.extend(plans.iter().filter(|x| !x.will_change()));
            for (n, fp) in order.iter().enumerate() {
                if n > 0 {
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(file_name(&fp.file)).font(font_semibold(14.0)).color(if fp.will_change() { p.text } else { p.text_dim }));
                    pill(ui, &p, &badge(&fp.file), badge_color(&p, &fp.file));
                    let info = if let Some(e) = &fp.error {
                        e.clone()
                    } else if fp.will_change() {
                        let mut t = format!("{} change{}", fp.lines.len(), plural(fp.lines.len()));
                        if !fp.notes.is_empty() {
                            t.push_str(&format!(" · {} skipped", fp.notes.len()));
                        }
                        t
                    } else {
                        "no changes needed: skipped".to_string()
                    };
                    ui.label(RichText::new(info).size(12.5).color(if fp.error.is_some() { p.danger } else { p.text_faint }));
                });
                if !fp.will_change() {
                    for note in &fp.notes {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new(note).size(12.5).color(p.warning));
                        });
                    }
                    continue;
                }
                for l in &fp.lines {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        fixed_text(ui, &l.what, 190.0, p.text_dim, false);
                        if !l.field.is_empty() {
                            ui.label(RichText::new(&l.field).size(13.0).color(p.text));
                        }
                        if !l.before.is_empty() {
                            ui.label(RichText::new(&l.before).size(13.0).color(p.text_faint));
                        }
                        ui.label(RichText::new("→").size(13.0).color(p.accent_text));
                        ui.add(egui::Label::new(RichText::new(&l.after).size(13.0).color(p.text)).truncate());
                    });
                }
                for note in &fp.notes {
                    ui.horizontal(|ui| {
                        ui.add_space(8.0);
                        w::icon(ui, Icon::Warning, 12.0, p.warning);
                        ui.label(RichText::new(note).size(12.5).color(p.warning));
                    });
                }
                if let Op::Mkv(m) = &fp.op {
                    if !m.undo_complete {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0);
                            ui.label(RichText::new("Extra parameters can't be undone").size(12.0).color(p.text_faint));
                        });
                    }
                }
            }
        });
    }

    /* ==================================================== Output & history */

    pub(super) fn page_output(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Output & history").font(font_semibold(24.0)).color(p.text));
                ui.label(RichText::new("Results of each batch. Every batch can be undone: the original details are backed up before writing.").size(13.0).color(p.text_dim));
            });
        });
        ui.add_space(14.0);
        let running = self.running();
        let mut undo: Option<Batch> = None;
        w::card(ui, |ui| {
            ui.horizontal(|ui| {
                w::icon(ui, Icon::History, 18.0, p.accent_text);
                ui.label(RichText::new("Recent batches").font(font_semibold(15.0)).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if w::button(ui, ButtonKind::Ghost, Some(Icon::Folder), "Backup folder").clicked() {
                        winutil::open_folder(&crate::backup::root());
                    }
                });
            });
            if self.batches.is_empty() {
                w::hint(ui, "Nothing processed yet.");
            }
            ScrollArea::vertical().id_salt("batches").max_height(176.0).auto_shrink([false, true]).show(ui, |ui| {
                for (i, b) in self.batches.iter().enumerate() {
                    let current = self.run.as_ref().map(|r| r.batch.id == b.id).unwrap_or(false);
                    let frame = egui::Frame::none()
                        .fill(if i == 0 { p.accent_soft } else { Color32::TRANSPARENT })
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 5.0));
                    frame.show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            fixed_text(ui, &winutil::friendly_time(b.time), 130.0, if i == 0 { p.text } else { p.text_dim }, i == 0);
                            ui.add(egui::Label::new(RichText::new(&b.summary).size(13.0).color(if i == 0 { p.text } else { p.text_dim })).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if b.undoable() && !current {
                                    let label = if i == 0 { "Undo this batch" } else { "Undo" };
                                    if ui.add_enabled_ui(!running, |ui| w::button(ui, ButtonKind::Secondary, Some(Icon::Undo), label)).inner.clicked() {
                                        undo = Some(b.clone());
                                    }
                                }
                                if b.undone {
                                    pill(ui, &p, "Undone", p.text_dim);
                                } else if current {
                                    pill(ui, &p, "Running", p.accent_text);
                                } else if b.errors > 0 {
                                    pill(ui, &p, &format!("{} failed", b.errors), p.danger);
                                } else if b.warnings > 0 {
                                    pill(ui, &p, &format!("{} warning{}", b.warnings, plural(b.warnings)), p.warning);
                                } else if b.files.iter().any(|f| f.ok) {
                                    pill(ui, &p, "All OK", p.success);
                                }
                            });
                        });
                    });
                }
            });
        });
        if let Some(b) = undo {
            self.start_undo(b, &ctx);
        }
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label(RichText::new("Log").font(font_semibold(14.0)).color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has = !self.log.is_empty();
                if ui.add_enabled_ui(has && !running, |ui| w::button(ui, ButtonKind::Ghost, Some(Icon::Trash), "Clear")).inner.clicked() {
                    self.log.clear();
                }
                if ui.add_enabled_ui(has, |ui| w::button(ui, ButtonKind::Ghost, Some(Icon::Copy), "Copy all")).inner.clicked() {
                    let text: Vec<&str> = self.log.iter().map(|(_, l)| l.as_str()).collect();
                    ui.ctx().copy_text(text.join("\n"));
                    self.status = Some((StatusKind::Success, "Log copied to the clipboard".into()));
                }
            });
        });
        ui.add_space(4.0);
        let avail = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(avail, Sense::hover());
        let bg = if p.dark { p.input_bg } else { p.surface };
        ui.painter().rect_filled(rect, Rounding::same(10.0), bg);
        ui.painter().rect_stroke(rect, Rounding::same(10.0), Stroke::new(1.0_f32, p.border));
        if self.log.is_empty() {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Nothing here yet. Press Process files.", font(14.0), p.text_faint);
            return;
        }
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(14.0)).layout(Layout::top_down(Align::Min)));
        ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(true).show(&mut child, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (kind, line) in &self.log {
                let (color, strong) = match kind {
                    LogKind::Info => (p.text_dim, false),
                    LogKind::File => (p.text, true),
                    LogKind::Command => (p.accent_text, false),
                    LogKind::Normal => (p.text, false),
                    LogKind::Warning => (p.warning, false),
                    LogKind::Error => (p.danger, false),
                    LogKind::Success => (p.success, true),
                };
                let mut t = RichText::new(if line.is_empty() { " " } else { line.as_str() }).monospace().color(color);
                if strong {
                    t = t.strong();
                }
                ui.add(egui::Label::new(t).selectable(true));
            }
        });
    }

    /* =========================================================== Settings */

    pub(super) fn page_settings(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let ctx = ui.ctx().clone();
        page_header(ui, &p, "Settings", "Saved in your Windows user profile.");
        let mut save = false;
        let mut tools_changed = false;
        let mut browse_tools = false;
        let mut export = false;
        let mut import = false;
        let mut check = false;
        let builtin = builtin_dir();
        let installed = detect_installed();
        let checking = self.update.rx.is_some();
        let update_line = self.update_line();
        scroll_page(ui, |ui| {
            let s = &mut self.settings;
            // ---- MKVToolNix
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Terminal), "MKVToolNix", "Used for MKV and WebM files. MP4 and MOV files don't need it.");
                w::row(ui, "Use", LABEL_W, |ui| {
                    let ver = self.tools_version.clone().map(|v| format!(" ({v})")).unwrap_or_default();
                    let b = if s.tools_mode == ToolsMode::BuiltIn && builtin.is_some() { format!("Built-in{ver}") } else { "Built-in".to_string() };
                    let mut i = match s.tools_mode {
                        ToolsMode::BuiltIn => 0,
                        ToolsMode::Installed => 1,
                        ToolsMode::Custom => 2,
                    };
                    if w::segmented(ui, &mut i, &[&b, "Installed copy", "Custom location"]) {
                        s.tools_mode = [ToolsMode::BuiltIn, ToolsMode::Installed, ToolsMode::Custom][i];
                        tools_changed = true;
                    }
                });
                if s.tools_mode == ToolsMode::Custom {
                    w::row(ui, "Folder", LABEL_W, |ui| {
                        let wdt = (ui.available_width() - 100.0).min(420.0).max(160.0);
                        if w::text_field(ui, &mut s.tools_dir, "Folder containing mkvpropedit.exe", wdt).lost_focus() {
                            tools_changed = true;
                        }
                        if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Browse").clicked() {
                            browse_tools = true;
                        }
                    });
                }
                ui.horizontal(|ui| {
                    ui.add_space(LABEL_W + 8.0);
                    let (ok, text) = match (s.tools_mode, &self.tools.dir) {
                        (ToolsMode::BuiltIn, Some(d)) if builtin.as_ref() == Some(d) => (true, "Included with Flash Metadata Editor, nothing else to install".to_string()),
                        (ToolsMode::BuiltIn, Some(d)) => (true, format!("Not included in this build, using {}", d.display())),
                        (ToolsMode::Installed, Some(d)) => (true, format!("Found: {}", d.display())),
                        (ToolsMode::Custom, Some(d)) => (true, format!("Using {}", d.display())),
                        (ToolsMode::Installed, None) => (false, "No installed MKVToolNix was found".to_string()),
                        (ToolsMode::Custom, None) => (false, "mkvpropedit wasn't found in that folder".to_string()),
                        (ToolsMode::BuiltIn, None) => (false, "Not found. Reinstall the app, or install MKVToolNix".to_string()),
                    };
                    w::icon(ui, if ok { Icon::Check } else { Icon::Cross }, 13.0, if ok { p.success } else { p.danger });
                    ui.label(RichText::new(text).size(12.5).color(if ok { p.text_dim } else { p.danger }));
                    let _ = &installed;
                });
            });
            ui.add_space(12.0);
            // ---- adding files
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::AddFolder), "Adding files", "");
                save |= w::toggle_label(ui, &mut s.include_subfolders, "Include subfolders when adding a folder").changed();
                w::row(ui, "File types", LABEL_W, |ui| {
                    for ext in crate::model::ALL_EXTS.iter().filter(|e| **e != "mk3d") {
                        let on = s.file_types.iter().any(|t| t == ext);
                        let color = if Format::of(Path::new(&format!("x.{ext}"))) == Some(Format::Mp4) { p.success } else { p.accent_text };
                        let text = ext.to_uppercase();
                        let r = ui.add(
                            egui::Button::new(RichText::new(text).size(12.0).strong().color(if on { color } else { p.text_faint }))
                                .fill(if on { color.gamma_multiply(if p.dark { 0.18 } else { 0.12 }) } else { Color32::TRANSPARENT })
                                .stroke(Stroke::new(1.0_f32, if on { Color32::TRANSPARENT } else { p.border }))
                                .rounding(Rounding::same(10.0)),
                        );
                        if r.clicked() {
                            if on {
                                s.file_types.retain(|t| t != ext);
                            } else {
                                s.file_types.push(ext.to_string());
                            }
                            save = true;
                        }
                    }
                    w::hint(ui, "click to turn off or on");
                });
            });
            ui.add_space(12.0);
            // ---- processing
            w::card(ui, |ui| {
                w::card_header(ui, Some(Icon::Play), "Processing", "");
                w::row(ui, "Files at once", LABEL_W, |ui| {
                    let mut i = match s.files_at_once {
                        1 => 0,
                        4 => 2,
                        _ => 1,
                    };
                    if w::segmented(ui, &mut i, &["1", "2", "4"]) {
                        s.files_at_once = [1, 2, 4][i];
                        save = true;
                    }
                    w::hint(ui, "More is faster on SSDs; use 1 for a single hard drive");
                });
                ui.horizontal(|ui| {
                    save |= w::toggle(ui, &mut s.keep_dates).changed();
                    ui.label(RichText::new("Keep each file's \"date modified\"").color(p.text));
                    ui.add_space(6.0);
                    w::hint(ui, "so Plex doesn't treat edited files as new");
                });
                save |= w::toggle_label(ui, &mut s.taskbar_progress, "Taskbar progress").changed();
                save |= w::toggle_label(ui, &mut s.notify, "Notify me when a batch finishes").changed();
                save |= w::toggle_label(ui, &mut s.preview_first, "Preview before processing").changed();
                save |= w::toggle_label(ui, &mut s.warn_on_close, "Warn me if I close while a batch is running").changed();
            });
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                w::card(&mut cols[0], |ui| {
                    w::card_header(ui, Some(Icon::Undo), "Undo backups", "");
                    w::row(ui, "Keep for", 70.0, |ui| {
                        let mut i = match s.backup_days {
                            7 => 0,
                            0 => 2,
                            _ => 1,
                        };
                        if w::segmented(ui, &mut i, &["7 days", "30 days", "Forever"]) {
                            s.backup_days = [7, 30, 0][i];
                            save = true;
                        }
                    });
                    w::hint(ui, "Only the details are saved (a few KB per file), never the videos.");
                    if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Open backup folder").clicked() {
                        winutil::open_folder(&crate::backup::root());
                    }
                });
                w::card(&mut cols[1], |ui| {
                    w::card_header(ui, Some(Icon::Auto), "Appearance", "");
                    w::row(ui, "Theme", 70.0, |ui| {
                        let mut i = match s.theme {
                            ThemeMode::Auto => 0,
                            ThemeMode::Light => 1,
                            ThemeMode::Dark => 2,
                        };
                        if w::segmented(ui, &mut i, &["Auto", "Light", "Dark"]) {
                            s.theme = [ThemeMode::Auto, ThemeMode::Light, ThemeMode::Dark][i];
                            save = true;
                        }
                    });
                    if w::toggle_label(ui, &mut s.auto_fill, "Fill track pages from the first file").changed() {
                        save = true;
                    }
                });
            });
            ui.add_space(12.0);
            ui.columns(2, |cols| {
                w::card(&mut cols[0], |ui| {
                    w::card_header(ui, Some(Icon::Bolt), "Updates", "");
                    save |= w::toggle_label(ui, &mut s.check_updates, "Check GitHub for updates when the app starts").changed();
                    ui.horizontal(|ui| {
                        if ui.add_enabled_ui(!checking, |ui| w::button(ui, ButtonKind::Secondary, None, if checking { "Checking…" } else { "Check now" })).inner.clicked() {
                            check = true;
                        }
                        if let Some((ok, text)) = &update_line {
                            w::icon(ui, if *ok { Icon::Check } else { Icon::Bolt }, 13.0, if *ok { p.success } else { p.accent_text });
                            ui.label(RichText::new(text).size(12.5).color(p.text_dim));
                        }
                    });
                });
                w::card(&mut cols[1], |ui| {
                    w::card_header(ui, Some(Icon::Save), "Settings and presets", "");
                    ui.horizontal(|ui| {
                        export = w::button(ui, ButtonKind::Secondary, Some(Icon::Export), "Export…").clicked();
                        import = w::button(ui, ButtonKind::Secondary, Some(Icon::Import), "Import…").clicked();
                    });
                    w::hint(ui, "Saves settings and presets to a .json file, for backups or a new PC.");
                });
            });
        });
        if browse_tools {
            let filter: (&str, &[&str]) = if cfg!(windows) { ("mkvpropedit", &["exe"][..]) } else { ("All files", &["*"][..]) };
            if let Some(f) = self.pick_any_file("Find mkvpropedit", Some(filter)) {
                if let Some(d) = Path::new(&f).parent() {
                    self.settings.tools_dir = d.to_string_lossy().to_string();
                }
                tools_changed = true;
            }
        }
        if tools_changed {
            self.settings.save();
            self.refresh_tools_version(&ctx);
            let files: Vec<PathBuf> = self.files.iter().filter(|f| Format::of(f) == Some(Format::Matroska)).cloned().collect();
            self.reprobe(files);
        }
        if save {
            self.settings.save();
        }
        if check {
            self.check_for_updates(&ctx);
        }
        if export {
            self.export_settings();
        }
        if import {
            self.import_settings(&ctx);
        }
    }

    /// (up to date?, text) for the last update check.
    fn update_line(&self) -> Option<(bool, String)> {
        if self.update.rx.is_some() {
            return None;
        }
        match &self.update.result {
            None => None,
            Some(Err(e)) => Some((false, format!("Couldn't check: {}", short(e, 60)))),
            Some(Ok(r)) if update::newer(&r.version, update::current()) => Some((false, format!("Version {} is available (see About)", r.version))),
            Some(Ok(_)) => Some((true, format!("You're up to date ({})", update::current()))),
        }
    }

    /* ============================================================== About */

    pub(super) fn page_about(&mut self, ui: &mut Ui) {
        let p = palette(ui.ctx());
        let ctx = ui.ctx().clone();
        let mut check = false;
        let mut install = false;
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(18.0);
                if let Some(t) = &self.logo_tex {
                    ui.add(egui::Image::new(t).fit_to_exact_size(vec2(112.0, 112.0)));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(crate::APP_NAME).font(font_semibold(26.0)).color(p.text));
                ui.label(RichText::new(format!("Version {}", update::current())).size(14.0).color(p.text_dim));
                ui.add_space(10.0);
                ui.set_max_width(580.0);
                ui.label(
                    RichText::new("Change titles, track languages, default and forced flags, tags and cover art for MKV, WebM, MP4, M4V and MOV files, without re-encoding or rewriting your videos.")
                        .size(14.0)
                        .color(p.text_dim),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let total = 3.0 * 160.0;
                    ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                    if w::button(ui, ButtonKind::Primary, Some(Icon::GitHub), "View on GitHub").clicked() {
                        winutil::open_url(&update::repo_page());
                    }
                    let checking = self.update.rx.is_some();
                    if ui.add_enabled_ui(!checking, |ui| w::button(ui, ButtonKind::Secondary, Some(Icon::Bolt), if checking { "Checking…" } else { "Check for updates" })).inner.clicked() {
                        check = true;
                    }
                    if w::button(ui, ButtonKind::Secondary, Some(Icon::Files), "Release notes").clicked() {
                        winutil::open_url(&update::releases_page());
                    }
                });
                ui.add_space(18.0);
                ui.set_max_width(580.0);
                w::card(ui, |ui| {
                    ui.set_width(560.0);
                    match (&self.update.result, self.update_available()) {
                        (_, Some(r)) => {
                            ui.horizontal(|ui| {
                                w::icon(ui, Icon::Bolt, 16.0, p.accent_text);
                                ui.label(RichText::new(format!("Version {} is available", r.version)).strong().color(p.text));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let downloading = self.update.download_rx.is_some();
                                    let label = if downloading { "Downloading…" } else if r.installer.is_some() { "Download and install" } else { "Open the release" };
                                    if ui.add_enabled_ui(!downloading && !self.running(), |ui| w::button(ui, ButtonKind::Primary, None, label)).inner.clicked() {
                                        install = true;
                                    }
                                });
                            });
                            w::hint(ui, "Downloads the new Setup.exe and upgrades in place. Your settings, presets and undo history are kept.");
                            if let Some(e) = &self.update.download_error {
                                ui.label(RichText::new(e).size(12.5).color(p.danger));
                            }
                            if !r.notes.trim().is_empty() {
                                ui.add_space(6.0);
                                ScrollArea::vertical().id_salt("notes").max_height(140.0).show(ui, |ui| {
                                    ui.label(RichText::new(r.notes.trim()).size(12.5).color(p.text_dim));
                                });
                            }
                        }
                        (Some(Ok(_)), None) => {
                            ui.horizontal(|ui| {
                                w::icon(ui, Icon::Check, 16.0, p.success);
                                ui.label(RichText::new("You're up to date").strong().color(p.text));
                                if let Some(t) = self.update.checked_at {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(RichText::new(format!("Checked {}", winutil::friendly_time(t).to_lowercase())).size(12.5).color(p.text_faint));
                                    });
                                }
                            });
                        }
                        (Some(Err(e)), None) => {
                            ui.horizontal(|ui| {
                                w::icon(ui, Icon::Warning, 16.0, p.warning);
                                ui.label(RichText::new("Couldn't check for updates").strong().color(p.text));
                            });
                            w::hint(ui, e);
                        }
                        (None, None) => {
                            ui.horizontal(|ui| {
                                w::icon(ui, Icon::Info, 16.0, p.text_dim);
                                ui.label(RichText::new(if self.update.rx.is_some() { "Checking GitHub…" } else { "Press Check for updates to look for a newer version" }).color(p.text_dim));
                            });
                        }
                    }
                    ui.add_space(4.0);
                    ui.label(RichText::new(format!("github.com/{}", update::REPO)).size(12.5).color(p.text_faint));
                });
                ui.add_space(14.0);
                w::hint(ui, "MKV and WebM editing uses MKVToolNix (GPL), included with the app.");
                w::hint(ui, "Settings are kept in the registry under HKEY_CURRENT_USER\\Software\\Flash Metadata Editor.");
            });
        });
        if check {
            self.check_for_updates(&ctx);
        }
        if install {
            self.download_update(&ctx);
        }
        let _ = Page::About;
        let _ = RunKind::Edit;
    }
}

/// The editable fields of a track (or of a rule's changes). Returns a language
/// index when one was picked (to remember as recent).
#[allow(clippy::too_many_arguments)]
fn track_fields(
    ui: &mut Ui,
    p: &Palette,
    t: &mut Track,
    picker: &mut crate::widgets::Picker,
    src: &PickerSource,
    salt: (&str, usize, usize),
    hints: [&str; 3],
    current_lang: Option<String>,
    current_name: &Option<String>,
) -> Option<usize> {
    let mut picked = None;
    flag_row(ui, p, "Enabled", &mut t.enabled, hints[0]);
    flag_row(ui, p, "Default track", &mut t.default, hints[1]);
    flag_row(ui, p, "Forced display", &mut t.forced, hints[2]);
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        w::toggle(ui, &mut t.set_name);
        fixed_label(ui, p, "Name");
        ui.add_enabled_ui(t.set_name, |ui| {
            let wdt = ui.available_width().min(520.0);
            w::text_field(ui, &mut t.name.text, "e.g. English 5.1  or  Commentary {num}", wdt);
        });
    });
    if t.name.text.contains("{num}") {
        ui.add_enabled_ui(t.set_name, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(46.0);
                numbering(ui, p, &mut t.name);
            });
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        w::toggle(ui, &mut t.set_language);
        fixed_label(ui, p, "Language");
        ui.add_enabled_ui(t.set_language, |ui| {
            let display = src.names[t.language];
            if let Some(Picked::Index(i)) = picker.field(ui, salt, Some(t.language), display, src, 360.0) {
                t.language = i;
                picked = Some(i);
            }
            if let (Some(code), Some(name)) = (&current_lang, current_name) {
                if src.codes.map(|c| crate::model::same_language(c[t.language], code)) != Some(true) {
                    w::hint(ui, &format!("currently {name}"));
                }
            }
        });
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        w::toggle(ui, &mut t.set_extra);
        fixed_label(ui, p, "Extra parameters");
        ui.add_enabled_ui(t.set_extra, |ui| {
            let wdt = ui.available_width().min(520.0);
            w::text_field(ui, &mut t.extra, "MKV only, e.g. --set flag-hearing-impaired=1", wdt);
        });
    });
    ui.add_space(2.0);
    w::hint(ui, "In the name, {num} inserts a running number and {file_name} the file name.");
    picked
}
