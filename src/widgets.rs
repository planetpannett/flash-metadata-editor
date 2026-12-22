//! Custom-drawn widgets: vector icons, toggle switches, segmented controls,
//! buttons, cards and the searchable picker used for languages and MIME types.

use std::f32::consts::PI;

use eframe::egui::{
    self, vec2, Align, Align2, Area, Color32, CursorIcon, Frame, Id, Key, Layout, Margin, Order, Painter, Pos2,
    Rect, Response, Rounding, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, Vec2,
};

use crate::search::{self, Index};
use crate::theme::{font, font_semibold, palette};

/* ------------------------------------------------------------------ icons */

#[allow(dead_code)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Files,
    General,
    Video,
    Audio,
    Subtitles,
    Attachment,
    Output,
    Settings,
    Add,
    AddFile,
    AddFolder,
    Remove,
    Top,
    Up,
    Down,
    Bottom,
    Trash,
    Close,
    Minimize,
    Maximize,
    Restore,
    Sun,
    Moon,
    Auto,
    Search,
    Play,
    Stop,
    Terminal,
    Check,
    Cross,
    Folder,
    ChevronDown,
    Copy,
    Edit,
    Globe,
    Drop,
    File,
    Star,
    StarFilled,
    Info,
    GitHub,
    Undo,
    Eye,
    Reset,
    Image,
    Tag,
    Save,
    Export,
    Import,
    Grip,
    Warning,
    Bolt,
    History,
    Rule,
}

fn arc(c: (f32, f32), r: f32, a0: f32, a1: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            (c.0 + r * a.cos(), c.1 + r * a.sin())
        })
        .collect()
}

/// Paint an icon designed on a 16x16 grid into `rect`.
pub fn paint_icon(p: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let s = rect.width().min(rect.height()) / 16.0;
    let o = rect.center() - vec2(8.0 * s, 8.0 * s);
    let pt = |x: f32, y: f32| Pos2::new(o.x + x * s, o.y + y * s);
    let w = (1.5 * s).max(1.2);
    let st = Stroke::new(w, color);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let circle = |x: f32, y: f32, r: f32| {
        p.circle_stroke(pt(x, y), r * s, st);
    };
    let dot = |x: f32, y: f32, r: f32| {
        p.circle_filled(pt(x, y), r * s, color);
    };
    let rrect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), Rounding::same(r * s), st);
    };
    let document = || {
        closed(&[(4.0, 1.75), (9.5, 1.75), (13.0, 5.25), (13.0, 14.25), (4.0, 14.25)]);
        line(&[(9.5, 1.75), (9.5, 5.25), (13.0, 5.25)]);
    };
    let folder = || {
        closed(&[(1.75, 3.0), (6.0, 3.0), (7.5, 4.75), (14.25, 4.75), (14.25, 13.25), (1.75, 13.25)]);
    };

    match icon {
        Icon::Files | Icon::File => {
            document();
            if icon == Icon::Files {
                line(&[(6.5, 8.5), (10.5, 8.5)]);
                line(&[(6.5, 11.0), (10.5, 11.0)]);
            }
        }
        Icon::General => {
            for (y, k) in [(4.0, 10.5), (8.0, 5.5), (12.0, 11.5)] {
                line(&[(2.0, y), (14.0, y)]);
                dot(k, y, 1.9);
            }
        }
        Icon::Video => {
            rrect(1.75, 3.25, 14.25, 12.75, 2.0);
            p.add(Shape::convex_polygon(vec![pt(6.5, 5.75), pt(10.75, 8.0), pt(6.5, 10.25)], color, Stroke::NONE));
        }
        Icon::Audio => {
            closed(&[(2.0, 6.0), (4.75, 6.0), (8.0, 3.0), (8.0, 13.0), (4.75, 10.0), (2.0, 10.0)]);
            line(&arc((8.0, 8.0), 3.0, -0.8, 0.8, 8));
            line(&arc((8.0, 8.0), 5.75, -0.75, 0.75, 10));
        }
        Icon::Subtitles => {
            rrect(1.75, 3.0, 14.25, 13.0, 2.0);
            line(&[(4.25, 8.75), (7.75, 8.75)]);
            line(&[(9.5, 8.75), (11.75, 8.75)]);
            line(&[(4.25, 11.0), (10.25, 11.0)]);
        }
        Icon::Attachment => {
            let mut pts = vec![(5.0, 6.0), (5.0, 11.25)];
            pts.extend(arc((7.5, 11.25), 2.5, PI, 0.0, 10));
            pts.push((10.0, 4.25));
            pts.extend(arc((8.25, 4.25), 1.75, 0.0, -PI, 8));
            pts.push((6.5, 10.75));
            pts.extend(arc((7.25, 10.75), 0.75, PI, 0.0, 4));
            pts.push((8.0, 6.25));
            line(&pts);
        }
        Icon::Output | Icon::Terminal => {
            rrect(1.75, 2.75, 14.25, 13.25, 2.0);
            line(&[(4.5, 6.0), (6.75, 8.0), (4.5, 10.0)]);
            line(&[(8.25, 10.25), (11.5, 10.25)]);
        }
        Icon::Settings => {
            circle(8.0, 8.0, 2.25);
            circle(8.0, 8.0, 4.75);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                line(&[(8.0 + 4.75 * a.cos(), 8.0 + 4.75 * a.sin()), (8.0 + 6.6 * a.cos(), 8.0 + 6.6 * a.sin())]);
            }
        }
        Icon::Add => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::AddFile => {
            document();
            line(&[(8.5, 7.75), (8.5, 12.25)]);
            line(&[(6.25, 10.0), (10.75, 10.0)]);
        }
        Icon::AddFolder => {
            folder();
            line(&[(8.0, 6.75), (8.0, 11.25)]);
            line(&[(5.75, 9.0), (10.25, 9.0)]);
        }
        Icon::Folder => folder(),
        Icon::Remove => line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Top => {
            line(&[(3.0, 2.75), (13.0, 2.75)]);
            line(&[(4.0, 9.25), (8.0, 5.25), (12.0, 9.25)]);
            line(&[(4.0, 13.25), (8.0, 9.25), (12.0, 13.25)]);
        }
        Icon::Up => {
            line(&[(8.0, 3.5), (8.0, 13.0)]);
            line(&[(3.75, 7.5), (8.0, 3.25), (12.25, 7.5)]);
        }
        Icon::Down => {
            line(&[(8.0, 3.0), (8.0, 12.5)]);
            line(&[(3.75, 8.5), (8.0, 12.75), (12.25, 8.5)]);
        }
        Icon::Bottom => {
            line(&[(3.0, 13.25), (13.0, 13.25)]);
            line(&[(4.0, 3.0), (8.0, 7.0), (12.0, 3.0)]);
            line(&[(4.0, 7.0), (8.0, 11.0), (12.0, 7.0)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.0, 2.5), (10.0, 2.5), (10.0, 4.0)]);
            line(&[(3.75, 4.0), (4.5, 13.5), (11.5, 13.5), (12.25, 4.0)]);
            line(&[(6.75, 6.75), (6.75, 10.75)]);
            line(&[(9.25, 6.75), (9.25, 10.75)]);
        }
        Icon::Close | Icon::Cross => {
            line(&[(3.5, 3.5), (12.5, 12.5)]);
            line(&[(12.5, 3.5), (3.5, 12.5)]);
        }
        Icon::Minimize => line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Maximize => {
            p.rect_stroke(Rect::from_min_max(pt(3.5, 3.5), pt(12.5, 12.5)), Rounding::same(1.0 * s), st);
        }
        Icon::Restore => {
            p.rect_stroke(Rect::from_min_max(pt(3.0, 5.5), pt(10.5, 13.0)), Rounding::same(1.0 * s), st);
            line(&[(5.5, 5.5), (5.5, 3.0), (13.0, 3.0), (13.0, 10.5), (10.5, 10.5)]);
        }
        Icon::Sun => {
            circle(8.0, 8.0, 2.75);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                line(&[(8.0 + 4.75 * a.cos(), 8.0 + 4.75 * a.sin()), (8.0 + 6.25 * a.cos(), 8.0 + 6.25 * a.sin())]);
            }
        }
        Icon::Moon => {
            let mut pts = arc((8.0, 8.0), 5.75, -0.35 * PI, 1.15 * PI, 18);
            pts.extend(arc((10.25, 5.25), 4.4, 1.0 * PI, -0.12 * PI, 14).into_iter());
            closed(&pts);
        }
        Icon::Auto => {
            circle(8.0, 8.0, 5.75);
            let mut half: Vec<Pos2> = arc((8.0, 8.0), 5.75, 0.5 * PI, 1.5 * PI, 16).into_iter().map(|(x, y)| pt(x, y)).collect();
            half.push(pt(8.0, 8.0));
            p.add(Shape::convex_polygon(half, color, Stroke::NONE));
        }
        Icon::Search => {
            circle(7.0, 7.0, 4.25);
            line(&[(10.25, 10.25), (13.5, 13.5)]);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(4.5, 2.75), pt(13.0, 8.0), pt(4.5, 13.25)], color, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(pt(3.5, 3.5), pt(12.5, 12.5)), Rounding::same(1.5 * s), color);
        }
        Icon::Check => line(&[(3.25, 8.5), (6.5, 11.75), (12.75, 4.5)]),
        Icon::ChevronDown => line(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
        Icon::Copy => {
            rrect(5.25, 5.25, 13.75, 13.75, 1.5);
            line(&[(2.25, 10.25), (2.25, 2.25), (10.25, 2.25)]);
        }
        Icon::Edit => {
            closed(&[(10.5, 2.5), (13.5, 5.5), (5.5, 13.5), (2.5, 13.5), (2.5, 10.5)]);
            line(&[(8.75, 4.25), (11.75, 7.25)]);
        }
        Icon::Globe => {
            circle(8.0, 8.0, 6.0);
            line(&arc((8.0, 8.0), 6.0, -0.5 * PI, 0.5 * PI, 2));
            let ell: Vec<(f32, f32)> =
                (0..=16).map(|i| i as f32 * PI / 8.0).map(|a| (8.0 + 2.6 * a.cos(), 8.0 + 6.0 * a.sin())).collect();
            line(&ell);
            line(&[(2.0, 8.0), (14.0, 8.0)]);
        }
        Icon::Star | Icon::StarFilled => {
            let pts: Vec<(f32, f32)> = (0..10)
                .map(|i| {
                    let a = -PI / 2.0 + i as f32 * PI / 5.0;
                    let r = if i % 2 == 0 { 6.5 } else { 2.9 };
                    (8.0 + r * a.cos(), 8.4 + r * a.sin())
                })
                .collect();
            if icon == Icon::StarFilled {
                let c = pt(8.0, 8.4);
                for i in 0..10 {
                    let (a, b) = (pts[i], pts[(i + 1) % 10]);
                    p.add(Shape::convex_polygon(vec![c, pt(a.0, a.1), pt(b.0, b.1)], color, Stroke::NONE));
                }
            } else {
                closed(&pts);
            }
        }
        Icon::Info => {
            circle(8.0, 8.0, 6.25);
            line(&[(8.0, 7.25), (8.0, 11.25)]);
            dot(8.0, 4.9, 0.9);
        }
        Icon::GitHub => {
            p.circle_filled(pt(8.0, 8.0), 6.6 * s, color);
            let c2 = if color.r() as u32 + color.g() as u32 + color.b() as u32 > 380 { Color32::from_rgb(0x1D, 0x20, 0x29) } else { Color32::WHITE };
            let st2 = Stroke::new(w, c2);
            p.add(Shape::closed_line(
                [(5.2, 6.4), (5.6, 4.4), (7.0, 5.4), (9.0, 5.4), (10.4, 4.4), (10.8, 6.4), (11.2, 8.6), (9.8, 10.6), (6.2, 10.6), (4.8, 8.6)]
                    .iter()
                    .map(|&(x, y)| pt(x, y))
                    .collect(),
                st2,
            ));
            p.add(Shape::line(vec![pt(7.0, 10.6), pt(7.0, 13.4)], st2));
            p.add(Shape::line(vec![pt(9.0, 10.6), pt(9.0, 13.4)], st2));
        }
        Icon::Undo => {
            line(&[(5.5, 3.0), (2.5, 6.0), (5.5, 9.0)]);
            let mut pts = vec![(2.5, 6.0), (9.5, 6.0)];
            pts.extend(arc((9.5, 10.0), 4.0, -0.5 * PI, 0.5 * PI, 12));
            pts.push((6.0, 14.0));
            line(&pts);
        }
        Icon::Eye => {
            let mut top = arc((8.0, 13.0), 8.2, -0.83 * PI, -0.17 * PI, 12);
            top.extend(arc((8.0, 3.0), 8.2, 0.17 * PI, 0.83 * PI, 12));
            closed(&top);
            circle(8.0, 8.0, 2.0);
        }
        Icon::Reset | Icon::History => {
            let pts = arc((8.0, 8.0), 5.5, -0.85 * PI, 0.95 * PI, 22);
            line(&pts);
            line(&[(2.6, 2.6), (2.9, 5.6), (5.9, 5.3)]);
            if icon == Icon::History {
                line(&[(8.0, 5.0), (8.0, 8.3), (10.2, 9.7)]);
            }
        }
        Icon::Image => {
            rrect(1.75, 2.75, 14.25, 13.25, 2.0);
            circle(5.5, 6.0, 1.25);
            line(&[(2.0, 12.0), (5.8, 8.4), (8.5, 10.8), (10.5, 9.0), (14.0, 12.0)]);
        }
        Icon::Tag => {
            closed(&[(2.0, 2.0), (7.5, 2.0), (14.0, 8.5), (8.5, 14.0), (2.0, 7.5)]);
            circle(5.0, 5.0, 1.0);
        }
        Icon::Save => {
            closed(&[(2.5, 2.5), (11.5, 2.5), (13.5, 4.5), (13.5, 13.5), (2.5, 13.5)]);
            line(&[(5.0, 2.5), (5.0, 6.0), (10.0, 6.0), (10.0, 2.5)]);
            line(&[(5.0, 13.5), (5.0, 9.5), (11.0, 9.5), (11.0, 13.5)]);
        }
        Icon::Export => {
            line(&[(8.0, 10.0), (8.0, 2.0)]);
            line(&[(5.0, 5.0), (8.0, 2.0), (11.0, 5.0)]);
            line(&[(2.5, 11.0), (2.5, 13.5), (13.5, 13.5), (13.5, 11.0)]);
        }
        Icon::Import => {
            line(&[(8.0, 2.0), (8.0, 10.0)]);
            line(&[(5.0, 7.0), (8.0, 10.0), (11.0, 7.0)]);
            line(&[(2.5, 11.0), (2.5, 13.5), (13.5, 13.5), (13.5, 11.0)]);
        }
        Icon::Grip => {
            for x in [6.0, 10.0] {
                for y in [4.0, 8.0, 12.0] {
                    dot(x, y, 1.1);
                }
            }
        }
        Icon::Warning => {
            closed(&[(8.0, 2.0), (14.5, 13.5), (1.5, 13.5)]);
            line(&[(8.0, 6.5), (8.0, 9.7)]);
            dot(8.0, 11.6, 0.85);
        }
        Icon::Bolt => {
            p.add(Shape::convex_polygon(vec![pt(9.6, 1.5), pt(3.5, 9.2), pt(8.0, 9.2)], color, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![pt(8.0, 6.8), pt(12.5, 6.8), pt(6.4, 14.5)], color, Stroke::NONE));
            p.add(Shape::convex_polygon(vec![pt(9.6, 1.5), pt(8.0, 9.2), pt(8.0, 6.8)], color, Stroke::NONE));
        }
        Icon::Rule => {
            line(&[(2.0, 4.0), (9.0, 4.0)]);
            line(&[(2.0, 8.0), (7.0, 8.0)]);
            line(&[(2.0, 12.0), (9.0, 12.0)]);
            line(&[(11.0, 6.0), (14.0, 8.0), (11.0, 10.0)]);
        }
        Icon::Drop => {
            line(&[(8.0, 1.75), (8.0, 9.5)]);
            line(&[(4.75, 6.5), (8.0, 9.75), (11.25, 6.5)]);
            line(&[(1.75, 10.0), (1.75, 14.0), (14.25, 14.0), (14.25, 10.0)]);
        }
    }
}

/// Allocate space and paint an icon.
pub fn icon(ui: &mut Ui, icon_kind: Icon, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    paint_icon(ui.painter(), rect, icon_kind, color);
    resp
}

/// egui already fades everything painted in a disabled `Ui` towards the
/// background, so colours are passed through unchanged.
fn fade(c: Color32, _enabled: bool) -> Color32 {
    c
}

/* ---------------------------------------------------------------- buttons */

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

pub fn button(ui: &mut Ui, kind: ButtonKind, icon_kind: Option<Icon>, text: &str) -> Response {
    let p = palette(ui.ctx());
    let enabled = ui.is_enabled();
    let f = if kind == ButtonKind::Primary { font_semibold(14.0) } else { font(14.0) };
    let galley = ui.painter().layout_no_wrap(text.to_string(), f, Color32::PLACEHOLDER);
    let icon_w = if icon_kind.is_some() { 16.0 + 8.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_w + 28.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hovered = resp.hovered() && enabled;
    let pressed = resp.is_pointer_button_down_on() && enabled;
    let (bg, fg, border) = match kind {
        ButtonKind::Primary => (
            if pressed { p.accent_hover.gamma_multiply(0.9) } else if hovered { p.accent_hover } else { p.accent },
            p.on_accent,
            Color32::TRANSPARENT,
        ),
        ButtonKind::Secondary => (if hovered { p.hover } else { p.surface }, p.text, p.border_strong),
        ButtonKind::Danger => (
            if hovered { p.danger.gamma_multiply(0.15) } else { p.surface },
            p.danger,
            p.danger.gamma_multiply(0.6),
        ),
        ButtonKind::Ghost => (if hovered { p.hover } else { Color32::TRANSPARENT }, p.text_dim, Color32::TRANSPARENT),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(7.0), fade(bg, enabled));
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(rect.shrink(0.5), Rounding::same(7.0), Stroke::new(1.0_f32, fade(border, enabled)));
    }
    let mut x = rect.left() + 14.0;
    if let Some(ic) = icon_kind {
        let r = Rect::from_center_size(Pos2::new(x + 8.0, rect.center().y), vec2(16.0, 16.0));
        paint_icon(painter, r, ic, fade(fg, enabled));
        x += 24.0;
    }
    painter.galley(Pos2::new(x, rect.center().y - galley.size().y / 2.0), galley, fade(fg, enabled));
    resp
}

/// Square icon-only button with hover background and tooltip.
pub fn icon_button(ui: &mut Ui, icon_kind: Icon, tooltip: &str, tint: Option<Color32>) -> Response {
    let p = palette(ui.ctx());
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    if resp.hovered() && enabled {
        ui.painter().rect_filled(rect, Rounding::same(7.0), p.hover);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let color = fade(tint.unwrap_or(p.text_dim), enabled);
    paint_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(16.0, 16.0)), icon_kind, color);
    resp.on_hover_text(tooltip)
}

/* ---------------------------------------------------------------- toggles */

/// iOS / Windows 11 style switch. Returns a response that is `changed()` when flipped.
pub fn toggle(ui: &mut Ui, on: &mut bool) -> Response {
    let p = palette(ui.ctx());
    let enabled = ui.is_enabled();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(38.0, 22.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let r = rect.height() / 2.0;
    let track = if *on { p.accent } else if p.dark { p.surface_alt } else { p.hover };
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(r), fade(track, enabled));
    if !*on {
        painter.rect_stroke(rect.shrink(0.5), Rounding::same(r), Stroke::new(1.0_f32, fade(p.border_strong, enabled)));
    }
    let x = egui::lerp((rect.left() + r)..=(rect.right() - r), t);
    let knob = if *on { Color32::WHITE } else if p.dark { p.text_dim } else { Color32::WHITE };
    painter.circle_filled(Pos2::new(x, rect.center().y), r - 4.0, fade(knob, enabled));
    if !*on && !p.dark {
        painter.circle_stroke(Pos2::new(x, rect.center().y), r - 4.0, Stroke::new(1.0_f32, p.border_strong));
    }
    resp
}

/// Toggle followed by a clickable label.
pub fn toggle_label(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        let mut r = toggle(ui, on);
        let p = palette(ui.ctx());
        let l = ui.add(egui::Label::new(egui::RichText::new(label).color(fade(p.text, ui.is_enabled()))).sense(Sense::click()));
        if l.clicked() {
            *on = !*on;
            r.mark_changed();
        }
        r
    })
    .inner
}

/// Segmented control. Returns true if the selection changed.
pub fn segmented(ui: &mut Ui, selected: &mut usize, options: &[&str]) -> bool {
    let p = palette(ui.ctx());
    let enabled = ui.is_enabled();
    let f = font(13.5);
    let galleys: Vec<_> =
        options.iter().map(|o| ui.painter().layout_no_wrap(o.to_string(), f.clone(), Color32::PLACEHOLDER)).collect();
    let pad = 14.0;
    let widths: Vec<f32> = galleys.iter().map(|g| g.size().x + pad * 2.0).collect();
    let total = widths.iter().sum::<f32>() + 6.0;
    let (rect, base) = ui.allocate_exact_size(vec2(total, 32.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, Rounding::same(8.0), fade(if p.dark { p.input_bg } else { p.surface_alt }, enabled));
    painter.rect_stroke(rect.shrink(0.5), Rounding::same(8.0), Stroke::new(1.0_f32, fade(p.border, enabled)));
    let mut changed = false;
    let mut x = rect.left() + 3.0;
    for (i, g) in galleys.into_iter().enumerate() {
        let seg = Rect::from_min_size(Pos2::new(x, rect.top() + 3.0), vec2(widths[i], rect.height() - 6.0));
        // segment ids derive from this control's own unique id
        let resp = ui.interact(seg, base.id.with(i), Sense::click());
        if resp.clicked() && *selected != i {
            *selected = i;
            changed = true;
        }
        let is_sel = *selected == i;
        if is_sel {
            painter.rect_filled(seg, Rounding::same(6.0), fade(if p.dark { p.accent_soft } else { p.surface }, enabled));
            painter.rect_stroke(seg, Rounding::same(6.0), Stroke::new(1.0_f32, fade(if p.dark { p.accent } else { p.border_strong }, enabled)));
        } else if resp.hovered() && enabled {
            painter.rect_filled(seg, Rounding::same(6.0), p.hover);
        }
        if resp.hovered() && enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        let color = if is_sel { if p.dark { p.text } else { p.accent_text } } else { p.text_dim };
        painter.galley(Pos2::new(seg.center().x - g.size().x / 2.0, seg.center().y - g.size().y / 2.0), g, fade(color, enabled));
        x += widths[i];
    }
    changed
}

/* ------------------------------------------------------------ containers */

/// A rounded surface card that fills the available width.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui.ctx());
    Frame::none()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(18.0, 16.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Card title with optional description.
pub fn card_header(ui: &mut Ui, icon_kind: Option<Icon>, title: &str, desc: &str) {
    let p = palette(ui.ctx());
    ui.horizontal(|ui| {
        if let Some(ic) = icon_kind {
            icon(ui, ic, 18.0, p.accent_text);
        }
        ui.label(egui::RichText::new(title).font(font_semibold(15.0)).color(p.text));
    });
    if !desc.is_empty() {
        ui.label(egui::RichText::new(desc).size(12.5).color(p.text_dim));
    }
    ui.add_space(4.0);
}

pub fn hint(ui: &mut Ui, text: &str) {
    let p = palette(ui.ctx());
    ui.label(egui::RichText::new(text).size(12.0).color(p.text_faint));
}

/// A fixed-width left label column followed by the control.
pub fn row<R>(ui: &mut Ui, label: &str, label_w: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let p = palette(ui.ctx());
        let enabled = ui.is_enabled();
        ui.allocate_ui_with_layout(vec2(label_w, 30.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(label_w);
            ui.label(egui::RichText::new(label).color(fade(p.text_dim, enabled)));
        });
        add(ui)
    })
    .inner
}

/// Single-line text field with our styling.
pub fn text_field(ui: &mut Ui, value: &mut String, hint_text: &str, width: f32) -> Response {
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint_text)
            .desired_width(width)
            .margin(Margin::symmetric(8.0, 6.0)),
    )
}

/* --------------------------------------------------------- search picker */

pub enum Picked {
    Index(usize),
    Custom(String),
}

pub struct PickerSource<'a> {
    pub names: &'a [&'static str],
    pub codes: Option<&'a [&'static str]>,
    pub index: &'a Index,
    pub placeholder: &'a str,
    pub noun: &'a str,
    pub allow_custom: bool,
}

/// Section headings inside the result list (language lists with favourites).
const HEADER: usize = usize::MAX - 8;
const HEADINGS: [&str; 3] = ["FAVOURITES", "RECENT", "ALL LANGUAGES"];

fn is_header(i: usize) -> bool {
    i >= HEADER
}

/// State of the (single) open drop-down picker.
#[derive(Default)]
pub struct Picker {
    /// starred and recently used entries (language lists only), shown first
    pub favs: Vec<usize>,
    pub recent: Vec<usize>,
    /// set when a star was clicked: the app adds / removes the favourite
    pub fav_clicked: Option<usize>,
    open: Option<Id>,
    query: String,
    results: Vec<usize>,
    sel: usize,
    scroll: Option<f32>,
    offset: f32,
    view_h: f32,
    focus: bool,
    area_rect: Option<Rect>,
}

const ROW_H: f32 = 30.0;
const VISIBLE_ROWS: f32 = 11.0;

impl Picker {
    pub fn close(&mut self) {
        self.open = None;
    }

    /// The list shown before anything is typed.
    fn default_rows(&self, src: &PickerSource) -> Vec<usize> {
        let all = 0..src.names.len();
        if src.codes.is_none() || (self.favs.is_empty() && self.recent.is_empty()) {
            return all.collect();
        }
        let mut rows = Vec::new();
        if !self.favs.is_empty() {
            rows.push(HEADER);
            rows.extend(self.favs.iter().copied().filter(|i| *i < src.names.len()));
        }
        let recent: Vec<usize> = self.recent.iter().copied().filter(|i| *i < src.names.len() && !self.favs.contains(i)).collect();
        if !recent.is_empty() {
            rows.push(HEADER + 1);
            rows.extend(recent);
        }
        rows.push(HEADER + 2);
        rows.extend(all);
        rows
    }

    /// Move the selection off a heading, in the direction it was going.
    fn skip_headers(&mut self, down: bool, n: usize) {
        let mut guard = 0;
        while self.sel < self.results.len() && is_header(self.results[self.sel]) && guard < 4 {
            if down {
                if self.sel + 1 < n {
                    self.sel += 1;
                } else {
                    break;
                }
            } else if self.sel > 0 {
                self.sel -= 1;
            } else {
                self.sel += 1;
                break;
            }
            guard += 1;
        }
    }

    /// A drop-down field. Clicking it opens a popup with a search box and a ranked list.
    pub fn field(
        &mut self,
        ui: &mut Ui,
        id_salt: impl std::hash::Hash,
        current: Option<usize>,
        display: &str,
        src: &PickerSource,
        width: f32,
    ) -> Option<Picked> {
        let p = palette(ui.ctx());
        let enabled = ui.is_enabled();
        let id = ui.id().with(id_salt);
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
        let is_open = self.open == Some(id);
        if resp.hovered() && enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        // field look
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(6.0), fade(p.input_bg, enabled));
        let border = if is_open { p.accent } else if resp.hovered() && enabled { p.border_strong } else { p.border };
        painter.rect_stroke(rect.shrink(0.5), Rounding::same(6.0), Stroke::new(1.0_f32, fade(border, enabled)));
        let text_color = if display.is_empty() { p.text_faint } else { p.text };
        let shown = if display.is_empty() { src.placeholder } else { display };
        painter.with_clip_rect(rect.shrink2(vec2(10.0, 0.0)).with_max_x(rect.right() - 30.0)).text(
            Pos2::new(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            shown,
            font(14.0),
            fade(text_color, enabled),
        );
        if let Some(i) = current {
            if let Some(codes) = src.codes {
                painter.text(
                    Pos2::new(rect.right() - 32.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    codes[i],
                    font(12.5),
                    fade(p.text_faint, enabled),
                );
            }
        }
        paint_icon(
            painter,
            Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.center().y), vec2(14.0, 14.0)),
            Icon::ChevronDown,
            fade(p.text_dim, enabled),
        );

        if resp.clicked() {
            if is_open {
                self.open = None;
            } else {
                self.open = Some(id);
                self.query.clear();
                self.results = self.default_rows(src);
                self.sel = current.and_then(|c| self.results.iter().position(|r| *r == c)).unwrap_or(0);
                self.skip_headers(true, self.results.len());
                self.scroll = Some((self.sel as f32 * ROW_H - (VISIBLE_ROWS * ROW_H - ROW_H) / 2.0).max(0.0));
                self.focus = true;
                self.area_rect = None;
            }
        }
        if self.open != Some(id) || !enabled {
            if self.open == Some(id) && !enabled {
                self.open = None;
            }
            return None;
        }
        self.popup(ui.ctx(), id, rect, current, src)
    }

    fn popup(&mut self, ctx: &egui::Context, id: Id, field: Rect, current: Option<usize>, src: &PickerSource) -> Option<Picked> {
        let p = palette(ctx);
        let width = field.width().max(340.0);
        let list_h = VISIBLE_ROWS * ROW_H;
        let est_h = list_h + 92.0;
        let screen = ctx.screen_rect();
        let below = field.bottom() + 4.0 + est_h <= screen.bottom() - 8.0;
        let pos = if below { field.left_bottom() + vec2(0.0, 4.0) } else { field.left_top() - vec2(0.0, est_h + 4.0) };
        let pos = Pos2::new(pos.x.min(screen.right() - width - 8.0).max(screen.left() + 8.0), pos.y.max(screen.top() + 8.0));

        let mut picked: Option<Picked> = None;

        // keyboard
        let (down, up, pgdn, pgup, enter, esc) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::Enter),
                i.key_pressed(Key::Escape),
            )
        });
        let custom_row = src.allow_custom && !self.query.trim().is_empty();
        let n = self.results.len() + usize::from(custom_row);
        let page = (VISIBLE_ROWS as usize).saturating_sub(1).max(1);
        let mut moved = false;
        if n > 0 {
            if down {
                self.sel = (self.sel + 1).min(n - 1);
                moved = true;
            }
            if up {
                self.sel = self.sel.saturating_sub(1);
                moved = true;
            }
            if pgdn {
                self.sel = (self.sel + page).min(n - 1);
                moved = true;
            }
            if pgup {
                self.sel = self.sel.saturating_sub(page);
                moved = true;
            }
            if moved && !custom_row {
                self.skip_headers(down || pgdn, n);
            }
        }
        if moved {
            let y = self.sel as f32 * ROW_H;
            if y < self.offset {
                self.scroll = Some(y);
            } else if y + ROW_H > self.offset + self.view_h {
                self.scroll = Some(y + ROW_H - self.view_h);
            }
        }
        if esc {
            self.open = None;
            return None;
        }
        if enter && n > 0 {
            picked = self.choice(self.sel, custom_row);
        }

        let area = Area::new(id.with("popup")).order(Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            Frame::popup(ui.style())
                .fill(p.surface)
                .stroke(Stroke::new(1.0_f32, p.border_strong))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(8.0))
                .show(ui, |ui| {
                    ui.set_width(width - 16.0);
                    // search box
                    let te = ui.add(
                        TextEdit::singleline(&mut self.query)
                            .id(id.with("search"))
                            .hint_text(format!("Search {}...", src.noun))
                            .desired_width(f32::INFINITY)
                            .margin(Margin { left: 30.0, right: 8.0, top: 7.0, bottom: 7.0 }),
                    );
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(Pos2::new(te.rect.left() + 15.0, te.rect.center().y), vec2(14.0, 14.0)),
                        Icon::Search,
                        p.text_faint,
                    );
                    if self.focus {
                        te.request_focus();
                        self.focus = false;
                    }
                    if te.changed() {
                        let names = src.names;
                        self.results = if self.query.trim().is_empty() {
                            self.default_rows(src)
                        } else {
                            search::rank(names, src.codes, src.index, &self.query)
                        };
                        self.sel = 0;
                        self.scroll = Some(0.0);
                    }
                    ui.add_space(4.0);

                    let custom_row = src.allow_custom && !self.query.trim().is_empty();
                    let total = self.results.len() + usize::from(custom_row);
                    let row_w = ui.available_width();
                    let mut sa = ScrollArea::vertical().max_height(list_h).auto_shrink([false, true]);
                    if let Some(y) = self.scroll.take() {
                        sa = sa.scroll_offset(vec2(0.0, y));
                    }
                    let out = ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        sa.show_rows(ui, ROW_H, total, |ui, range| {
                            for row in range {
                                let (r, resp) = ui.allocate_exact_size(vec2(row_w, ROW_H), Sense::click());
                                if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                    self.sel = row;
                                }
                                let selected = self.sel == row;
                                if selected {
                                    ui.painter().rect_filled(r, Rounding::same(6.0), p.accent_soft);
                                }
                                if custom_row && row == 0 {
                                    ui.painter().text(
                                        r.left_center() + vec2(10.0, 0.0),
                                        Align2::LEFT_CENTER,
                                        format!("Use \"{}\"", self.query.trim()),
                                        font(14.0),
                                        p.accent_text,
                                    );
                                } else if is_header(self.results[row - usize::from(custom_row)]) {
                                    let h = self.results[row - usize::from(custom_row)] - HEADER;
                                    ui.painter().text(
                                        r.left_bottom() + vec2(10.0, -7.0),
                                        Align2::LEFT_BOTTOM,
                                        HEADINGS[h.min(2)],
                                        font_semibold(11.0),
                                        p.text_faint,
                                    );
                                } else {
                                    let i = self.results[row - usize::from(custom_row)];
                                    let is_current = current == Some(i);
                                    let name_font = if is_current { font_semibold(14.0) } else { font(14.0) };
                                    let name_color = if selected { p.text } else if is_current { p.accent_text } else { p.text };
                                    let mut left = r.left() + 10.0;
                                    if src.codes.is_some() {
                                        let star = Rect::from_center_size(Pos2::new(left + 7.0, r.center().y), vec2(14.0, 14.0));
                                        let fav = self.favs.contains(&i);
                                        let hover_star = resp.hover_pos().map(|pp| star.expand(4.0).contains(pp)).unwrap_or(false);
                                        let col = if fav { p.warning } else if hover_star { p.text_dim } else { p.border_strong };
                                        paint_icon(ui.painter(), star, if fav { Icon::StarFilled } else { Icon::Star }, col);
                                        if resp.clicked() && hover_star {
                                            self.fav_clicked = Some(i);
                                        }
                                        left += 24.0;
                                    }
                                    if is_current {
                                        paint_icon(
                                            ui.painter(),
                                            Rect::from_center_size(Pos2::new(left + 7.0, r.center().y), vec2(14.0, 14.0)),
                                            Icon::Check,
                                            p.accent_text,
                                        );
                                        left += 22.0;
                                    }
                                    ui.painter().with_clip_rect(r.with_max_x(r.right() - 56.0)).text(
                                        Pos2::new(left, r.center().y),
                                        Align2::LEFT_CENTER,
                                        src.names[i],
                                        name_font,
                                        name_color,
                                    );
                                    if let Some(codes) = src.codes {
                                        ui.painter().text(
                                            r.right_center() - vec2(10.0, 0.0),
                                            Align2::RIGHT_CENTER,
                                            codes[i],
                                            font(12.5),
                                            p.text_faint,
                                        );
                                    }
                                }
                                if resp.clicked() && self.fav_clicked.is_none() {
                                    picked = self.choice(row, custom_row);
                                }
                            }
                        })
                    });
                    self.offset = out.inner.state.offset.y;
                    self.view_h = out.inner.inner_rect.height().max(ROW_H);

                    // status line
                    let status = if self.query.trim().is_empty() {
                        if src.codes.is_some() {
                            format!("{} {}  ·  click a star to keep one at the top", src.names.len(), src.noun)
                        } else {
                            format!("{} {}", src.names.len(), src.noun)
                        }
                    } else if self.results.is_empty() {
                        format!("No matches for \"{}\"", self.query.trim())
                    } else {
                        format!(
                            "{} {}  ·  ↑↓ to move, Enter to choose",
                            self.results.len(),
                            if self.results.len() == 1 { "match" } else { "matches" }
                        )
                    };
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(status).size(12.0).color(p.text_faint));
                });
        });

        // click outside closes
        let area_rect = area.response.rect;
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer.interact_pos().map(|pos| !area_rect.contains(pos) && !field.contains(pos)).unwrap_or(false)
        });
        if clicked_outside {
            self.open = None;
        }
        if picked.is_some() {
            self.open = None;
        }
        let _ = self.area_rect.replace(area_rect);
        picked
    }

    fn choice(&self, row: usize, custom_row: bool) -> Option<Picked> {
        if custom_row && row == 0 {
            Some(Picked::Custom(self.query.trim().to_string()))
        } else {
            let i = *self.results.get(row - usize::from(custom_row))?;
            (!is_header(i)).then_some(Picked::Index(i))
        }
    }
}
