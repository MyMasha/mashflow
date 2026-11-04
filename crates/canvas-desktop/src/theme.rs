//! Theme tokens + custom-painted icons for the native shell.

use std::f32::consts::PI;

use eframe::egui;

pub const BASE: egui::Color32 = egui::Color32::from_rgb(0x0B, 0x0B, 0x0B);
pub const SURFACE: egui::Color32 = egui::Color32::from_rgb(0x16, 0x16, 0x16);
pub const SURFACE_RAISED: egui::Color32 = egui::Color32::from_rgb(0x20, 0x20, 0x20);
pub const BORDER: egui::Color32 = egui::Color32::from_rgb(0x26, 0x26, 0x26);
pub const BORDER_STRONG: egui::Color32 = egui::Color32::from_rgb(0x34, 0x34, 0x34);
pub const TEXT: egui::Color32 = egui::Color32::from_rgb(0xEC, 0xEC, 0xEC);
pub const TEXT_SOFT: egui::Color32 = egui::Color32::from_rgb(0xD6, 0xD6, 0xD6);
pub const MUTED: egui::Color32 = egui::Color32::from_rgb(0xA1, 0xA1, 0xA1);
pub const DIM: egui::Color32 = egui::Color32::from_rgb(0x78, 0x78, 0x78);
pub const GREEN: egui::Color32 = egui::Color32::from_rgb(0xA5, 0xE7, 0x5E);
pub const RED: egui::Color32 = egui::Color32::from_rgb(0xE7, 0x6A, 0x5E);
pub const BLUE: egui::Color32 = egui::Color32::from_rgb(0x59, 0x7F, 0xF4);
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xE6, 0xE6, 0xE6);
pub const GOLD: egui::Color32 = egui::Color32::from_rgb(0xE0, 0xD2, 0x92);

pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    install_fonts(ctx);
    apply_style(ctx);
    ctx.set_zoom_factor(1.0);
}

fn read_font(path: &str) -> Option<Vec<u8>> {
    std::fs::read(path).ok()
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let regular = read_font(&format!("{windir}\\Fonts\\segoeui.ttf"));
    let semibold = read_font(&format!("{windir}\\Fonts\\seguisb.ttf"));
    let mono = read_font(&format!("{windir}\\Fonts\\consola.ttf"));
    if let Some(bytes) = regular {
        fonts
            .font_data
            .insert("segoe".into(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe".into());
    }
    if let Some(bytes) = semibold {
        fonts.font_data.insert(
            "segoe-semibold".into(),
            egui::FontData::from_owned(bytes).into(),
        );
        fonts.families.insert(
            egui::FontFamily::Name("semibold".into()),
            vec!["segoe-semibold".into()],
        );
    }
    if let Some(bytes) = mono {
        fonts
            .font_data
            .insert("consola".into(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "consola".into());
    }
    ctx.set_fonts(fonts);
}

pub fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

fn apply_style(ctx: &egui::Context) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    let mut visuals = egui::Visuals::dark();
    style.interaction.selectable_labels = true;
    style.interaction.multi_widget_text_select = true;
    visuals.panel_fill = BASE;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = SURFACE;
    visuals.faint_bg_color = SURFACE_RAISED;
    visuals.code_bg_color = SURFACE;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = BLUE;
    visuals.selection.stroke = egui::Stroke::new(1.0, egui::Color32::WHITE);
    visuals.widgets.noninteractive.bg_fill = SURFACE;
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.inactive.bg_fill = SURFACE;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.hovered.bg_fill = SURFACE_RAISED;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.widgets.active.bg_fill = SURFACE_RAISED;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0, TEXT);
    visuals.window_stroke = egui::Stroke::new(1.0, BORDER);
    visuals.window_corner_radius = 12.0.into();
    visuals.menu_corner_radius = 8.0.into();
    style.visuals = visuals;
    style.animation_time = 0.14;
    style.spacing.item_spacing = egui::vec2(0.0, 0.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.interact_size = egui::vec2(28.0, 28.0);
    style.text_styles = [
        (
            egui::TextStyle::Heading,
            egui::FontId::new(32.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Body,
            egui::FontId::new(14.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Button,
            egui::FontId::new(14.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Small,
            egui::FontId::new(12.0, egui::FontFamily::Proportional),
        ),
        (
            egui::TextStyle::Monospace,
            egui::FontId::new(13.0, egui::FontFamily::Monospace),
        ),
    ]
    .into();
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::ThemePreference::Dark);
}

/// Smoothly interpolates between two colors (`t` in `0.0..=1.0`).
pub fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| -> u8 {
        ((x as f32) + ((y as f32) - (x as f32)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    egui::Color32::from_rgba_unmultiplied(mix(ar, br), mix(ag, bg), mix(ab, bb), mix(aa, ba))
}

/// Smoothly animates a boolean state (hover, focus, open) with a responsive 120ms curve.
pub fn animate_hover(ctx: &egui::Context, id: egui::Id, active: bool) -> f32 {
    ctx.animate_bool_responsive(id, active)
}

/// Cubic ease-out curve (`1 - (1 - t)^3`) for smooth deceleration.
pub fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Smoothly interpolates between two `egui::Rect`s (`t` in `0.0..=1.0`).
pub fn lerp_rect(from: egui::Rect, to: egui::Rect, t: f32) -> egui::Rect {
    let t = t.clamp(0.0, 1.0);
    let min = egui::pos2(
        from.min.x + (to.min.x - from.min.x) * t,
        from.min.y + (to.min.y - from.min.y) * t,
    );
    let max = egui::pos2(
        from.max.x + (to.max.x - from.max.x) * t,
        from.max.y + (to.max.y - from.max.y) * t,
    );
    egui::Rect::from_min_max(min, max)
}

// ── icons ────────────────────────────────────────────────────────────────────

pub fn plus(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, size: f32) {
    let c = rect.center();
    let s = size / 2.0;
    let stroke = egui::Stroke::new(1.8, color);
    painter.line_segment([c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0)], stroke);
    painter.line_segment([c - egui::vec2(0.0, s), c + egui::vec2(0.0, s)], stroke);
}

pub fn chevron(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    color: egui::Color32,
    dir: Chevron,
) {
    let s = size / 2.0;
    let stroke = egui::Stroke::new(1.8, color);
    let pts = match dir {
        Chevron::Right => [
            center + egui::vec2(-s * 0.5, -s),
            center + egui::vec2(s * 0.5, 0.0),
            center + egui::vec2(-s * 0.5, s),
        ],
        Chevron::Down => [
            center + egui::vec2(-s, -s * 0.5),
            center + egui::vec2(0.0, s * 0.5),
            center + egui::vec2(s, -s * 0.5),
        ],
        Chevron::Up => [
            center + egui::vec2(-s, s * 0.5),
            center + egui::vec2(0.0, -s * 0.5),
            center + egui::vec2(s, s * 0.5),
        ],
    };
    painter.line_segment([pts[0], pts[1]], stroke);
    painter.line_segment([pts[1], pts[2]], stroke);
}

#[derive(Clone, Copy)]
pub enum Chevron {
    Right,
    Down,
    Up,
}

pub fn gear(painter: &egui::Painter, center: egui::Pos2, radius: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    painter.circle_stroke(center, radius * 0.45, stroke);
    for i in 0..8 {
        let angle = i as f32 * PI / 4.0;
        let dir = egui::vec2(angle.cos(), angle.sin());
        painter.line_segment(
            [center + dir * radius * 0.62, center + dir * radius * 0.95],
            stroke,
        );
    }
}

pub fn check(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let s = size / 12.0;
    let stroke = egui::Stroke::new(1.9, color);
    painter.line_segment(
        [
            center + egui::vec2(-3.5, 0.0) * s,
            center + egui::vec2(-1.0, 2.5) * s,
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(-1.0, 2.5) * s,
            center + egui::vec2(3.5, -3.0) * s,
        ],
        stroke,
    );
}

pub fn folder(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32, open: bool) {
    let stroke = egui::Stroke::new(1.5, color);
    let r = rect.shrink(rect.width() * 0.12);
    let body = if open {
        egui::Rect::from_min_max(
            r.left_top() + egui::vec2(0.0, r.height() * 0.18),
            r.right_bottom(),
        )
    } else {
        r
    };
    painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Inside);
    let tab = egui::Rect::from_min_size(
        r.left_top(),
        egui::vec2(r.width() * 0.42, r.height() * 0.24),
    );
    painter.rect_stroke(tab, 2.0, stroke, egui::StrokeKind::Inside);
}

pub fn folder_plus(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    folder(painter, rect, color, false);
    let c = rect.center() + egui::vec2(rect.width() * 0.18, rect.height() * 0.16);
    let s = rect.width() * 0.16;
    let stroke = egui::Stroke::new(1.6, color);
    painter.line_segment([c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0)], stroke);
    painter.line_segment([c - egui::vec2(0.0, s), c + egui::vec2(0.0, s)], stroke);
}

/// Folder icon with a diagonal slash (`No Project`), matching Image 1.
pub fn folder_off(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    folder(painter, rect, color, false);
    let r = rect.shrink(rect.width() * 0.08);
    let stroke = egui::Stroke::new(1.6, color);
    painter.line_segment([r.left_top(), r.right_bottom()], stroke);
}

/// Desktop monitor icon (`This Computer`), matching Image 1 & Image 2.
pub fn monitor_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let r = rect.shrink(rect.width() * 0.12);
    let screen = egui::Rect::from_min_max(
        r.left_top(),
        egui::pos2(r.right(), r.bottom() - r.height() * 0.24),
    );
    painter.rect_stroke(screen, 2.0, stroke, egui::StrokeKind::Inside);
    let cx = r.center().x;
    painter.line_segment(
        [
            egui::pos2(cx, screen.bottom()),
            egui::pos2(cx, r.bottom()),
        ],
        stroke,
    );
    let base_half = r.width() * 0.28;
    painter.line_segment(
        [
            egui::pos2(cx - base_half, r.bottom()),
            egui::pos2(cx + base_half, r.bottom()),
        ],
        stroke,
    );
}

/// Clean GitHub / Octocat silhouette icon for the `GitHub` project menu row.
pub fn github_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.45, color);
    let c = rect.center();
    let rad = rect.width().min(rect.height()) * 0.38;
    painter.circle_stroke(c, rad, stroke);
    // Subtle cat ears on top of the circle
    let ear_y = c.y - rad * 0.72;
    painter.line_segment(
        [
            egui::pos2(c.x - rad * 0.65, ear_y),
            egui::pos2(c.x - rad * 0.42, c.y - rad * 1.05),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(c.x - rad * 0.42, c.y - rad * 1.05),
            egui::pos2(c.x - rad * 0.16, c.y - rad * 0.85),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(c.x + rad * 0.65, ear_y),
            egui::pos2(c.x + rad * 0.42, c.y - rad * 1.05),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(c.x + rad * 0.42, c.y - rad * 1.05),
            egui::pos2(c.x + rad * 0.16, c.y - rad * 0.85),
        ],
        stroke,
    );
    // Trunk at bottom
    painter.line_segment(
        [
            egui::pos2(c.x, c.y + rad * 0.25),
            egui::pos2(c.x, c.y + rad * 0.95),
        ],
        stroke,
    );
}

/// Small padlock icon for private GitHub repositories.
pub fn lock_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let c = rect.center();
    let w = rect.width() * 0.62;
    let h = rect.height() * 0.44;
    let body = egui::Rect::from_center_size(egui::pos2(c.x, c.y + rect.height() * 0.12), egui::vec2(w, h));
    painter.rect_stroke(body, 1.8, stroke, egui::StrokeKind::Inside);
    let shackle = egui::Rect::from_min_max(
        egui::pos2(c.x - w * 0.30, body.top() - rect.height() * 0.24),
        egui::pos2(c.x + w * 0.30, body.top()),
    );
    painter.rect_stroke(shackle, 2.0, stroke, egui::StrokeKind::Inside);
}

pub fn pin(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let s = size / 2.0;
    painter.line_segment(
        [
            center + egui::vec2(-s, -s * 0.8),
            center + egui::vec2(s, -s * 0.8),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(0.0, -s * 0.8),
            center + egui::vec2(0.0, s * 0.25),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(0.0, s * 0.25),
            center + egui::vec2(0.0, s),
        ],
        stroke,
    );
}

pub fn more(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    for offset in [-4.0, 0.0, 4.0] {
        painter.circle_filled(center + egui::vec2(offset, 0.0), 1.3, color);
    }
}

pub fn search(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.6, color);
    let radius = size * 0.32;
    painter.circle_stroke(
        center - egui::vec2(size * 0.08, size * 0.08),
        radius,
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(size * 0.16, size * 0.16),
            center + egui::vec2(size * 0.4, size * 0.4),
        ],
        stroke,
    );
}

pub fn filter(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let c = rect.center();
    for (i, width) in [1.0f32, 0.7, 0.4].iter().enumerate() {
        let y = c.y - 4.0 + i as f32 * 4.0;
        let half = rect.width() * 0.32 * width;
        painter.line_segment(
            [egui::pos2(c.x - half, y), egui::pos2(c.x + half, y)],
            stroke,
        );
    }
}

pub fn x(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let s = size / 2.0;
    let stroke = egui::Stroke::new(1.5, color);
    painter.line_segment(
        [center + egui::vec2(-s, -s), center + egui::vec2(s, s)],
        stroke,
    );
    painter.line_segment(
        [center + egui::vec2(s, -s), center + egui::vec2(-s, s)],
        stroke,
    );
}

pub fn back_arrow(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, color);
    let s = size / 2.0;
    painter.line_segment(
        [center + egui::vec2(s, 0.0), center + egui::vec2(-s, 0.0)],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(-s * 0.4, -s * 0.55),
            center + egui::vec2(-s, 0.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(-s * 0.4, s * 0.55),
            center + egui::vec2(-s, 0.0),
        ],
        stroke,
    );
}

pub fn spinner(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    color: egui::Color32,
    time: f64,
) {
    let start = (time * 2.0) as f32 % (2.0 * PI);
    let points: Vec<egui::Pos2> = (0..=28)
        .map(|i| {
            let t = i as f32 / 28.0;
            let a = start + t * PI * 1.5;
            center + egui::vec2(a.cos(), a.sin()) * radius
        })
        .collect();
    painter.add(egui::Shape::line(points, egui::Stroke::new(3.0, color)));
}

pub fn context_ring(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    fraction: f32,
    color: egui::Color32,
) {
    painter.circle_stroke(center, radius, egui::Stroke::new(1.6, BORDER));
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return;
    }
    let steps = ((fraction * 60.0).ceil() as usize).max(2);
    let mut points = Vec::new();
    for step in 0..=steps {
        let angle = -PI / 2.0 + fraction * 2.0 * PI * (step as f32 / steps as f32);
        points.push(egui::pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(points, egui::Stroke::new(2.0, color)));
}
pub fn mic(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let width = size * 0.30;
    let height = size * 0.52;
    let capsule = egui::Rect::from_center_size(
        center - egui::vec2(0.0, size * 0.12),
        egui::vec2(width, height),
    );
    painter.rect_stroke(capsule, width / 2.0, stroke, egui::StrokeKind::Inside);
    let radius = size * 0.34;
    let mut points = Vec::new();
    for step in 0..=14 {
        let angle = (0.15 + (step as f32 / 14.0) * 0.70) * PI;
        points.push(egui::pos2(
            center.x + radius * angle.cos(),
            center.y - size * 0.12 + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(points, stroke));
    painter.line_segment(
        [
            egui::pos2(center.x, center.y + size * 0.22),
            egui::pos2(center.x, center.y + size * 0.36),
        ],
        stroke,
    );
    painter.line_segment(
        [
            egui::pos2(center.x - size * 0.16, center.y + size * 0.36),
            egui::pos2(center.x + size * 0.16, center.y + size * 0.36),
        ],
        stroke,
    );
}


pub fn rewind(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let radius = size * 0.42;
    let mut points = Vec::new();
    for step in 0..=20 {
        let angle = 0.8 - (step as f32 / 20.0) * 1.7 * PI;
        points.push(egui::pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.4, color)));
    let tip = egui::pos2(center.x + radius * 0.8f32.cos(), center.y + radius * 0.8f32.sin());
    let stroke = egui::Stroke::new(1.4, color);
    painter.line_segment([tip, tip + egui::vec2(-4.0, 1.0) * (size / 14.0)], stroke);
    painter.line_segment([tip, tip + egui::vec2(-1.0, 4.0) * (size / 14.0)], stroke);
}

pub fn copy_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, color);
    let unit = size / 14.0;
    let back = egui::Rect::from_center_size(
        center + egui::vec2(-2.0 * unit, -2.0 * unit),
        egui::vec2(9.0 * unit, 9.0 * unit),
    );
    let front = egui::Rect::from_center_size(
        center + egui::vec2(2.0 * unit, 2.0 * unit),
        egui::vec2(9.0 * unit, 9.0 * unit),
    );
    painter.rect_stroke(back, 2.0, stroke, egui::StrokeKind::Inside);
    painter.rect_filled(front, 2.0, BASE);
    painter.rect_stroke(front, 2.0, stroke, egui::StrokeKind::Inside);
}

pub fn fork_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, color);
    let unit = size / 14.0;
    let top = center + egui::vec2(-3.0 * unit, -4.0 * unit);
    let bottom = center + egui::vec2(-3.0 * unit, 4.0 * unit);
    let right = center + egui::vec2(4.0 * unit, 0.0);
    painter.circle_stroke(top, 2.2 * unit, stroke);
    painter.circle_stroke(bottom, 2.2 * unit, stroke);
    painter.circle_stroke(right, 2.2 * unit, stroke);
    painter.line_segment([top, egui::pos2(top.x, center.y)], stroke);
    painter.line_segment([egui::pos2(top.x, center.y), right], stroke);
    painter.line_segment([bottom, egui::pos2(bottom.x, center.y)], stroke);
}

pub fn forward_arrow(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.8, color);
    let s = size / 2.0;
    painter.line_segment(
        [center + egui::vec2(-s, 0.0), center + egui::vec2(s, 0.0)],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(s * 0.4, -s * 0.55),
            center + egui::vec2(s, 0.0),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(s * 0.4, s * 0.55),
            center + egui::vec2(s, 0.0),
        ],
        stroke,
    );
}

pub fn sidebar_toggle(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let r = rect.shrink2(egui::vec2(rect.width() * 0.16, rect.height() * 0.20));
    painter.rect_stroke(r, 2.5, stroke, egui::StrokeKind::Inside);
    let split_x = r.left() + r.width() * 0.36;
    painter.line_segment(
        [egui::pos2(split_x, r.top()), egui::pos2(split_x, r.bottom())],
        stroke,
    );
}

pub fn clock_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let radius = size * 0.44;
    painter.circle_stroke(center, radius, stroke);
    painter.line_segment(
        [center, center + egui::vec2(0.0, -radius * 0.55)],
        stroke,
    );
    painter.line_segment(
        [center, center + egui::vec2(radius * 0.45, radius * 0.15)],
        stroke,
    );
}

pub fn history_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    rewind(painter, center, size, color);
    let stroke = egui::Stroke::new(1.4, color);
    let radius = size * 0.42;
    painter.line_segment(
        [center, center + egui::vec2(0.0, -radius * 0.52)],
        stroke,
    );
    painter.line_segment(
        [center, center + egui::vec2(radius * 0.42, radius * 0.14)],
        stroke,
    );
}

pub fn toolbox_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let w = size * 0.86;
    let h = size * 0.62;
    let body = egui::Rect::from_center_size(center + egui::vec2(0.0, size * 0.08), egui::vec2(w, h));
    painter.rect_stroke(body, 2.2, stroke, egui::StrokeKind::Inside);
    let handle = egui::Rect::from_min_max(
        egui::pos2(center.x - w * 0.24, body.top() - size * 0.18),
        egui::pos2(center.x + w * 0.24, body.top()),
    );
    painter.rect_stroke(handle, 1.5, stroke, egui::StrokeKind::Inside);
    painter.line_segment(
        [
            egui::pos2(body.left(), body.center().y - 1.0),
            egui::pos2(body.right(), body.center().y - 1.0),
        ],
        stroke,
    );
}

pub fn doc_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let w = size * 0.68;
    let h = size * 0.84;
    let fold = size * 0.24;
    let left = center.x - w / 2.0;
    let right = center.x + w / 2.0;
    let top = center.y - h / 2.0;
    let bottom = center.y + h / 2.0;
    let outline = vec![
        egui::pos2(left, top),
        egui::pos2(right - fold, top),
        egui::pos2(right, top + fold),
        egui::pos2(right, bottom),
        egui::pos2(left, bottom),
        egui::pos2(left, top),
    ];
    painter.add(egui::Shape::line(outline, stroke));
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(right - fold, top),
            egui::pos2(right - fold, top + fold),
            egui::pos2(right, top + fold),
        ],
        stroke,
    ));
}

pub fn right_sidebar_toggle(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let r = rect.shrink2(egui::vec2(rect.width() * 0.16, rect.height() * 0.20));
    painter.rect_stroke(r, 2.5, stroke, egui::StrokeKind::Inside);
    let split_x = r.left() + r.width() * 0.64;
    painter.line_segment(
        [egui::pos2(split_x, r.top()), egui::pos2(split_x, r.bottom())],
        stroke,
    );
}

pub fn diff_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let r = egui::Rect::from_center_size(center, egui::vec2(size * 0.80, size * 0.80));
    painter.rect_stroke(r, 2.2, stroke, egui::StrokeKind::Inside);
    let s = size * 0.16;
    let top_c = center + egui::vec2(0.0, -size * 0.14);
    painter.line_segment([top_c - egui::vec2(s, 0.0), top_c + egui::vec2(s, 0.0)], stroke);
    painter.line_segment([top_c - egui::vec2(0.0, s), top_c + egui::vec2(0.0, s)], stroke);
    let bot_c = center + egui::vec2(0.0, size * 0.18);
    painter.line_segment([bot_c - egui::vec2(s, 0.0), bot_c + egui::vec2(s, 0.0)], stroke);
}

pub fn terminal_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let r = egui::Rect::from_center_size(center, egui::vec2(size * 0.82, size * 0.72));
    painter.rect_stroke(r, 2.2, stroke, egui::StrokeKind::Inside);
    let c = center + egui::vec2(-size * 0.14, 0.0);
    let s = size * 0.12;
    painter.line_segment([c + egui::vec2(-s * 0.6, -s), c + egui::vec2(s * 0.6, 0.0)], stroke);
    painter.line_segment([c + egui::vec2(s * 0.6, 0.0), c + egui::vec2(-s * 0.6, s)], stroke);
    painter.line_segment(
        [
            center + egui::vec2(size * 0.04, s),
            center + egui::vec2(size * 0.22, s),
        ],
        stroke,
    );
}

pub fn layers_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let w = size * 0.40;
    let h = size * 0.20;
    let top_c = center + egui::vec2(0.0, -size * 0.12);
    let diamond = vec![
        top_c + egui::vec2(0.0, -h),
        top_c + egui::vec2(w, 0.0),
        top_c + egui::vec2(0.0, h),
        top_c + egui::vec2(-w, 0.0),
        top_c + egui::vec2(0.0, -h),
    ];
    painter.add(egui::Shape::line(diamond, stroke));
    for dy in [size * 0.06, size * 0.22] {
        let mc = center + egui::vec2(0.0, dy);
        painter.add(egui::Shape::line(
            vec![
                mc + egui::vec2(-w, -h * 0.3),
                mc + egui::vec2(0.0, h * 0.7),
                mc + egui::vec2(w, -h * 0.3),
            ],
            stroke,
        ));
    }
}

pub fn arrow_down(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(2.2, color);
    let s = size * 0.44;
    painter.line_segment(
        [
            center + egui::vec2(0.0, -s),
            center + egui::vec2(0.0, s),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(-s * 0.65, s * 0.25),
            center + egui::vec2(0.0, s),
        ],
        stroke,
    );
    painter.line_segment(
        [
            center + egui::vec2(s * 0.65, s * 0.25),
            center + egui::vec2(0.0, s),
        ],
        stroke,
    );
}

pub fn shield_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let w = size * 0.36;
    let h = size * 0.44;
    let pts = vec![
        center + egui::vec2(0.0, -h),
        center + egui::vec2(w, -h * 0.65),
        center + egui::vec2(w * 0.90, h * 0.18),
        center + egui::vec2(0.0, h),
        center + egui::vec2(-w * 0.90, h * 0.18),
        center + egui::vec2(-w, -h * 0.65),
        center + egui::vec2(0.0, -h),
    ];
    painter.add(egui::Shape::line(pts, stroke));
    painter.line_segment(
        [
            center + egui::vec2(0.0, -h * 0.35),
            center + egui::vec2(0.0, h * 0.35),
        ],
        egui::Stroke::new(1.2, color),
    );
}


