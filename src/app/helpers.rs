//! Small drawing helpers shared by the pages.

use eframe::egui::{self, vec2, Align, Align2, Color32, DragValue, Frame, Layout, Margin, Pos2, Rect, RichText, Rounding, ScrollArea, Sense, Stroke, Ui};
use std::path::Path;

use crate::model::{file_stem, pad_number, AttachmentInfo, AttachmentMatch, FileSource, Flag, Numbered, SourceMode};
use crate::theme::{font, font_semibold, Palette};
use crate::widgets::{self as w, ButtonKind, Icon, Picked, Picker, PickerSource};

pub const LABEL_W: f32 = 132.0;
pub const CONTENT_MAX_W: f32 = 920.0;



pub fn short_name(path: &str) -> String {
    let stem = file_stem(Path::new(path));
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if name.is_empty() {
        stem
    } else {
        name.to_string()
    }
}

pub fn match_index(m: AttachmentMatch) -> usize {
    match m {
        AttachmentMatch::Name => 0,
        AttachmentMatch::Id => 1,
        AttachmentMatch::MimeType => 2,
    }
}

pub fn match_from(i: usize) -> AttachmentMatch {
    match i {
        0 => AttachmentMatch::Name,
        1 => AttachmentMatch::Id,
        _ => AttachmentMatch::MimeType,
    }
}

pub fn match_hint(m: AttachmentMatch) -> &'static str {
    match m {
        AttachmentMatch::Name => "Attachment name, e.g. cover.jpg",
        AttachmentMatch::Id => "Attachment ID, e.g. 1",
        AttachmentMatch::MimeType => "MIME type, e.g. application/x-truetype-font",
    }
}

pub fn page_header(ui: &mut Ui, p: &Palette, title: &str, subtitle: &str) {
    ui.label(RichText::new(title).font(font_semibold(24.0)).color(p.text));
    ui.label(RichText::new(subtitle).size(13.0).color(p.text_dim));
    ui.add_space(14.0);
}

pub fn scroll_page(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        let max_w = ui.available_width().min(CONTENT_MAX_W);
        ui.set_max_width(max_w);
        add(ui);
        ui.add_space(8.0);
    });
}

pub fn section(ui: &mut Ui, p: &Palette, text: &str) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        ui.label(RichText::new(text).size(11.0).color(p.text_faint).strong());
    });
    ui.add_space(2.0);
}

pub fn nav_item(ui: &mut Ui, p: &Palette, icon: Icon, label: &str, selected: bool, badge: Option<String>) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, Rounding::same(8.0), p.accent_soft);
        let bar = Rect::from_min_size(Pos2::new(rect.left(), rect.center().y - 9.0), vec2(3.0, 18.0));
        painter.rect_filled(bar, Rounding::same(2.0), p.accent);
    } else if resp.hovered() {
        painter.rect_filled(rect, Rounding::same(8.0), p.hover);
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let fg = if selected { p.accent_text } else { p.text_dim };
    w::paint_icon(painter, Rect::from_center_size(Pos2::new(rect.left() + 22.0, rect.center().y), vec2(17.0, 17.0)), icon, fg);
    painter.text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        if selected { font_semibold(14.0) } else { font(14.0) },
        if selected { p.text } else { p.text_dim },
    );
    if let Some(b) = badge {
        let g = painter.layout_no_wrap(b, font_semibold(11.5), if selected { p.on_accent } else { p.accent_text });
        let size = vec2((g.size().x + 14.0).max(22.0), 20.0);
        let br = Rect::from_center_size(Pos2::new(rect.right() - 8.0 - size.x / 2.0, rect.center().y), size);
        painter.rect_filled(br, Rounding::same(10.0), if selected { p.accent } else { p.accent_soft });
        painter.galley(br.center() - g.size() / 2.0, g, p.text);
    }
    resp
}

pub fn chip(ui: &mut Ui, p: &Palette, text: &str, selected: bool, changes: usize) -> egui::Response {
    let g = ui.painter().layout_no_wrap(text.to_string(), font(13.5), Color32::PLACEHOLDER);
    let extra = if changes > 0 { 24.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 26.0 + extra, 32.0), Sense::click());
    let (bg, fg, border) = if selected {
        (p.accent, p.on_accent, p.accent)
    } else if resp.hovered() {
        (p.hover, p.text, p.border_strong)
    } else {
        (p.surface, p.text, p.border)
    };
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    ui.painter().rect_filled(rect, Rounding::same(16.0), bg);
    ui.painter().rect_stroke(rect.shrink(0.5), Rounding::same(16.0), Stroke::new(1.0_f32, border));
    ui.painter().galley(Pos2::new(rect.left() + 13.0, rect.center().y - g.size().y / 2.0), g, fg);
    if changes > 0 {
        let c = Pos2::new(rect.right() - 18.0, rect.center().y);
        ui.painter().circle_filled(c, 9.0, if selected { p.on_accent } else { p.accent_soft });
        ui.painter().text(c, Align2::CENTER_CENTER, changes.to_string(), font_semibold(11.0), if selected { p.accent } else { p.accent_text });
    }
    resp
}

pub fn progress_bar(ui: &mut Ui, p: &Palette, frac: f32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(3.0), p.surface_alt);
    let mut fill = rect;
    fill.set_width((width * frac.clamp(0.0, 1.0)).max(6.0));
    ui.painter().rect_filled(fill, Rounding::same(3.0), p.accent);
}

pub fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max - 1).collect::<String>().trim_end())
    }
}

/// Text in a fixed-width column (clipped if too long).
pub fn fixed_text(ui: &mut Ui, text: &str, width: f32, color: Color32, strong: bool) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    let f = if strong { font_semibold(13.0) } else { font(13.0) };
    ui.painter().with_clip_rect(rect.shrink2(vec2(0.0, 0.0)).with_max_x(rect.right() - 8.0)).text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        text,
        f,
        color,
    );
    let _ = resp.on_hover_text(text);
}

/// Small rounded label, e.g. "Default".
pub fn pill(ui: &mut Ui, p: &Palette, text: &str, color: Color32) {
    let g = ui.painter().layout_no_wrap(text.to_string(), font_semibold(11.0), color);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 16.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(10.0), color.gamma_multiply(if p.dark { 0.18 } else { 0.12 }));
    ui.painter().galley(rect.center() - g.size() / 2.0, g, color);
}

pub fn fixed_label(ui: &mut Ui, p: &Palette, text: &str) {
    let enabled = ui.is_enabled();
    ui.allocate_ui_with_layout(vec2(LABEL_W, 30.0), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_width(LABEL_W);
        ui.label(RichText::new(text).color(if enabled { p.text } else { p.text_faint }));
    });
}

pub fn flag_row(ui: &mut Ui, p: &Palette, label: &str, f: &mut Flag, hint: &str) {
    ui.horizontal(|ui| {
        w::toggle(ui, &mut f.set);
        fixed_label(ui, p, label);
        ui.add_enabled_ui(f.set, |ui| {
            let mut i = if f.value { 0 } else { 1 };
            if w::segmented(ui, &mut i, &["Yes", "No"]) {
                f.value = i == 0;
            }
            ui.add_space(6.0);
            w::hint(ui, hint);
        });
    });
}

pub fn numbering(ui: &mut Ui, p: &Palette, n: &mut Numbered) {
    w::row(ui, "Numbering", LABEL_W, |ui| {
        w::toggle(ui, &mut n.numbering);
        ui.add_enabled_ui(n.numbering, |ui| {
            ui.add_space(8.0);
            ui.label(RichText::new("Start").color(p.text_dim));
            ui.add(DragValue::new(&mut n.start).range(0..=999_999).speed(0.25));
            ui.add_space(8.0);
            ui.label(RichText::new("Digits").color(p.text_dim));
            ui.add(DragValue::new(&mut n.padding).range(1..=9).speed(0.1));
            ui.add_space(8.0);
            let a = pad_number(n.padding, n.start);
            let b = pad_number(n.padding, n.start + 1);
            ui.label(RichText::new(format!("{a}, {b}, …")).size(12.5).color(p.text_faint));
        });
    });
}

/// Chapters / tags source. Returns true when Browse was clicked.
pub fn source_card(ui: &mut Ui, p: &Palette, what: &str, src: &mut FileSource) -> bool {
    let mut browse = false;
    w::toggle_label(ui, &mut src.set, &format!("Change {what}"));
    ui.add_enabled_ui(src.set, |ui| {
        ui.add_space(4.0);
        w::row(ui, "Action", LABEL_W, |ui| {
            let mut i = match src.mode {
                SourceMode::Remove => 0,
                SourceMode::FromFile => 1,
                SourceMode::MatchFileName => 2,
            };
            if w::segmented(ui, &mut i, &["Remove", "From a file", "Match file name"]) {
                src.mode = [SourceMode::Remove, SourceMode::FromFile, SourceMode::MatchFileName][i];
            }
        });
        match src.mode {
            SourceMode::Remove => {
                ui.horizontal(|ui| {
                    ui.add_space(LABEL_W + 8.0);
                    w::hint(ui, &format!("All {what} will be removed from every file."));
                });
            }
            SourceMode::FromFile => {
                w::row(ui, "File", LABEL_W, |ui| {
                    let wdt = (ui.available_width() - 100.0).min(470.0);
                    w::text_field(ui, &mut src.value, &format!("The same {what} file is used for every MKV"), wdt);
                    if w::button(ui, ButtonKind::Secondary, Some(Icon::Folder), "Browse").clicked() {
                        browse = true;
                    }
                });
            }
            SourceMode::MatchFileName => {
                w::row(ui, "Suffix", LABEL_W, |ui| {
                    w::text_field(ui, &mut src.value, "optional, e.g. _chapters", 200.0);
                    let mut i = if src.ext_xml { 0 } else { 1 };
                    if w::segmented(ui, &mut i, &[".xml", ".txt"]) {
                        src.ext_xml = i == 0;
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(LABEL_W + 8.0);
                    let ext = if src.ext_xml { ".xml" } else { ".txt" };
                    w::hint(ui, &format!("Example: Movie.mkv uses Movie{}{} from the same folder.", src.value, ext));
                });
                let _ = p;
            }
        }
    });
    browse
}

pub enum RowAction {
    None,
    Edit,
    Remove,
}

pub fn list_row(ui: &mut Ui, p: &Palette, icon: Icon, title: &str, detail: &str, editing: bool) -> RowAction {
    let mut action = RowAction::None;
    let frame = Frame::none()
        .fill(if editing { p.accent_soft } else { p.surface_alt })
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(10.0, 6.0));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            w::icon(ui, icon, 16.0, p.text_dim);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(title).color(p.text));
                if !detail.is_empty() {
                    ui.label(RichText::new(detail).size(12.0).color(p.text_dim));
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if w::icon_button(ui, Icon::Close, "Remove", Some(p.danger)).clicked() {
                    action = RowAction::Remove;
                }
                if w::icon_button(ui, Icon::Edit, "Edit", None).clicked() {
                    action = RowAction::Edit;
                }
            });
        });
    });
    ui.add_space(4.0);
    action
}

pub fn info_rows(ui: &mut Ui, info: &mut AttachmentInfo, picker: &mut Picker, mime: &PickerSource, salt: &str) {
    w::row(ui, "Name", LABEL_W, |ui| {
        let wdt = ui.available_width().min(470.0);
        w::text_field(ui, &mut info.name, "Optional, defaults to the file name", wdt);
    });
    w::row(ui, "Description", LABEL_W, |ui| {
        let wdt = ui.available_width().min(470.0);
        w::text_field(ui, &mut info.description, "Optional", wdt);
    });
    w::row(ui, "MIME type", LABEL_W, |ui| {
        let current = mime.names.iter().position(|m| *m == info.mime);
        match picker.field(ui, ("mime", salt), current, &info.mime, mime, 300.0) {
            Some(Picked::Index(i)) => info.mime = mime.names[i].to_string(),
            Some(Picked::Custom(s)) => info.mime = s,
            None => {}
        }
        if !info.mime.is_empty() && w::icon_button(ui, Icon::Close, "Clear (detect automatically)", None).clicked() {
            info.mime.clear();
        }
    });
}
