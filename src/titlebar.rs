//! Custom window chrome: our own title bar with minimise / maximise / close,
//! dragging, double-click to maximise and resizing from the window edges.

use eframe::egui::{
    self, vec2, viewport::ResizeDirection, Align2, Color32, CursorIcon, Frame, Id, LayerId, Order, Pos2, Rect,
    Rounding, Sense, Stroke, TextureHandle, TopBottomPanel, ViewportCommand,
};

use crate::settings::ThemeMode;
use crate::theme::{font, font_semibold, palette};
use crate::widgets::{paint_icon, Icon};

pub const HEIGHT: f32 = 40.0;
const BUTTON_W: f32 = 46.0;
const EDGE: f32 = 6.0;

fn is_maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Resize from the window edges (the window has no system frame).
/// Call before laying out panels.
pub fn handle_resize(ctx: &egui::Context) {
    if is_maximized(ctx) {
        return;
    }
    let screen = ctx.screen_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let left = pos.x <= screen.left() + EDGE;
    let right = pos.x >= screen.right() - EDGE;
    let top = pos.y <= screen.top() + EDGE;
    let bottom = pos.y >= screen.bottom() - EDGE;
    let corner = EDGE * 2.5;
    let near_left = pos.x <= screen.left() + corner;
    let near_right = pos.x >= screen.right() - corner;
    let near_top = pos.y <= screen.top() + corner;
    let near_bottom = pos.y >= screen.bottom() - corner;

    let dir = if (top && near_left) || (left && near_top) {
        Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe))
    } else if (top && near_right) || (right && near_top) {
        Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw))
    } else if (bottom && near_left) || (left && near_bottom) {
        Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw))
    } else if (bottom && near_right) || (right && near_bottom) {
        Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe))
    } else if left {
        Some((ResizeDirection::West, CursorIcon::ResizeHorizontal))
    } else if right {
        Some((ResizeDirection::East, CursorIcon::ResizeHorizontal))
    } else if top {
        Some((ResizeDirection::North, CursorIcon::ResizeVertical))
    } else if bottom {
        Some((ResizeDirection::South, CursorIcon::ResizeVertical))
    } else {
        None
    };

    if let Some((d, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
        }
    }
}

/// Thin border around the window when it isn't maximised.
pub fn paint_border(ctx: &egui::Context) {
    if is_maximized(ctx) {
        return;
    }
    let p = palette(ctx);
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("window-border")));
    painter.rect_stroke(ctx.screen_rect().shrink(0.5), Rounding::ZERO, Stroke::new(1.0_f32, p.border_strong));
}

/// Returns true when the theme button was clicked (theme cycled).
pub fn show(ctx: &egui::Context, app_icon: Option<&TextureHandle>, title: &str, theme: &mut ThemeMode) -> bool {
    let p = palette(ctx);
    let mut theme_changed = false;
    TopBottomPanel::top("titlebar")
        .exact_height(HEIGHT)
        .show_separator_line(false)
        .frame(Frame::none().fill(p.chrome))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let maximized = is_maximized(ctx);

            // whole bar: drag to move, double-click to maximise
            let bar = ui.interact(rect, Id::new("titlebar-drag"), Sense::click_and_drag());
            if bar.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            } else if bar.drag_started_by(egui::PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            let painter = ui.painter();
            // icon + title
            let mut x = rect.left() + 14.0;
            if let Some(tex) = app_icon {
                let r = Rect::from_center_size(Pos2::new(x + 10.0, rect.center().y), vec2(20.0, 20.0));
                painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                x += 30.0;
            }
            let t = painter.text(Pos2::new(x, rect.center().y), Align2::LEFT_CENTER, title, font_semibold(13.5), p.text);
            painter.text(
                Pos2::new(t.right() + 8.0, rect.center().y + 0.5),
                Align2::LEFT_CENTER,
                concat!("v", env!("CARGO_PKG_VERSION")),
                font(12.0),
                p.text_faint,
            );

            // window buttons, right to left
            let mut right = rect.right();
            let mut button = |icon: Icon, tooltip: &str, close: bool| -> bool {
                let r = Rect::from_min_max(Pos2::new(right - BUTTON_W, rect.top()), Pos2::new(right, rect.bottom()));
                right -= BUTTON_W;
                let resp = ui.interact(r, Id::new(("titlebar-btn", tooltip)), Sense::click());
                let hovered = resp.hovered();
                let pressed = resp.is_pointer_button_down_on();
                let (bg, fg) = if close && hovered {
                    (if pressed { Color32::from_rgb(0xA8, 0x25, 0x18) } else { Color32::from_rgb(0xC4, 0x2B, 0x1C) }, Color32::WHITE)
                } else if hovered {
                    (if pressed { p.border_strong } else { p.hover }, p.text)
                } else {
                    (Color32::TRANSPARENT, p.text_dim)
                };
                ui.painter().rect_filled(r, Rounding::ZERO, bg);
                paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(11.0, 11.0)), icon, fg);
                resp.on_hover_text(tooltip).clicked()
            };
            if button(Icon::Close, "Close", true) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            if button(if maximized { Icon::Restore } else { Icon::Maximize }, if maximized { "Restore" } else { "Maximise" }, false) {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            if button(Icon::Minimize, "Minimise", false) {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }

            // theme switch
            let r = Rect::from_center_size(Pos2::new(right - 26.0, rect.center().y), vec2(32.0, 28.0));
            let resp = ui.interact(r, Id::new("titlebar-theme"), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, Rounding::same(6.0), p.hover);
            }
            let icon = match theme {
                ThemeMode::Auto => Icon::Auto,
                ThemeMode::Light => Icon::Sun,
                ThemeMode::Dark => Icon::Moon,
            };
            paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(15.0, 15.0)), icon, p.text_dim);
            let tip = format!("Theme: {} (click to change)", theme.label());
            if resp.on_hover_text(tip).clicked() {
                *theme = theme.next();
                theme_changed = true;
            }
        });
    theme_changed
}
