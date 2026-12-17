//! Theme tokens + custom-painted icons for the native shell.

use std::f32::consts::PI;

use eframe::egui;

pub const BASE: egui::Color32 = egui::Color32::from_rgb(0x14, 0x14, 0x13);
pub const SURFACE: egui::Color32 = egui::Color32::from_rgb(0x1C, 0x1C, 0x1A);
pub const SURFACE_RAISED: egui::Color32 = egui::Color32::from_rgb(0x24, 0x24, 0x21);
pub const BORDER: egui::Color32 = egui::Color32::from_rgb(0x26, 0x26, 0x24);
pub const BORDER_STRONG: egui::Color32 = egui::Color32::from_rgb(0x32, 0x32, 0x2E);
pub const TEXT: egui::Color32 = egui::Color32::from_rgb(0xEC, 0xEA, 0xE4);
pub const TEXT_SOFT: egui::Color32 = egui::Color32::from_rgb(0xA8, 0xA6, 0x9E);
pub const MUTED: egui::Color32 = egui::Color32::from_rgb(0x8E, 0x8C, 0x84);
pub const DIM: egui::Color32 = egui::Color32::from_rgb(0x6E, 0x6D, 0x66);
pub const GREEN: egui::Color32 = egui::Color32::from_rgb(0x5A, 0x9E, 0x6F);
pub const SUCCESS: egui::Color32 = GREEN;
pub const RED: egui::Color32 = egui::Color32::from_rgb(0xC9, 0x63, 0x5B);
pub const BLUE: egui::Color32 = egui::Color32::from_rgb(0x5B, 0x8C, 0xC9);
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(0xEC, 0xEA, 0xE4);
pub const GOLD: egui::Color32 = egui::Color32::from_rgb(0xD9, 0x77, 0x57);

pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    install_fonts(ctx);
    apply_style(ctx);
    ctx.set_zoom_factor(1.0);
}

fn read_first_font(candidates: &[&str]) -> Option<Vec<u8>> {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            return Some(bytes);
        }
    }
    None
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let win_reg = format!("{windir}\\Fonts\\segoeui.ttf");
    let win_sb = format!("{windir}\\Fonts\\seguisb.ttf");
    let win_mono = format!("{windir}\\Fonts\\consola.ttf");
    let regular = read_first_font(&[
        &win_reg,
        "/system/fonts/Roboto-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/SFNS.ttf",
    ]);
    let semibold = read_first_font(&[
        &win_sb,
        "/system/fonts/Roboto-Medium.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/System/Library/Fonts/SFNS.ttf",
    ]);
    let mono = read_first_font(&[
        &win_mono,
        "/system/fonts/DroidSansMono.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/System/Library/Fonts/Menlo.ttc",
    ]);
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
    style.interaction.multi_widget_text_select = false;
    visuals.panel_fill = BASE;
    visuals.window_fill = SURFACE;
    visuals.extreme_bg_color = SURFACE;
    visuals.faint_bg_color = SURFACE_RAISED;
    visuals.code_bg_color = SURFACE;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = egui::Color32::from_rgba_unmultiplied(0xD9, 0x77, 0x57, 0x55);
    visuals.selection.stroke = egui::Stroke::new(1.0, TEXT);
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
    let stroke = egui::Stroke::new(1.45, color);
    let r = rect.shrink2(egui::vec2(rect.width() * 0.10, rect.height() * 0.14));
    let l = r.left();
    let rt = r.right();
    let t = r.top();
    let b = r.bottom();
    let tab_w = r.width() * 0.38;
    let tab_h = r.height() * 0.22;
    let shoulder = r.width() * 0.10;
    // Single continuous folder outline with top-left tab and angled shoulder (no inner box overlap)
    let pts = vec![
        egui::pos2(l, t + tab_h),
        egui::pos2(l, t),
        egui::pos2(l + tab_w, t),
        egui::pos2(l + tab_w + shoulder, t + tab_h),
        egui::pos2(rt, t + tab_h),
        egui::pos2(rt, b),
        egui::pos2(l, b),
        egui::pos2(l, t + tab_h),
    ];
    painter.add(egui::Shape::line(pts, stroke));
    if open {
        let flap_y = t + tab_h + r.height() * 0.24;
        painter.line_segment(
            [egui::pos2(l + 1.0, flap_y), egui::pos2(rt - 1.0, flap_y)],
            egui::Stroke::new(1.15, color),
        );
    }
}

pub fn folder_plus(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    folder(painter, rect, color, false);
    let c = rect.center() + egui::vec2(0.0, rect.height() * 0.08);
    let s = rect.width() * 0.15;
    let stroke = egui::Stroke::new(1.45, color);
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

/// Crisp Git branch icon (two commit nodes on main stem + branched node on right).
pub fn git_branch_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let c = rect.center();
    let s = rect.width().min(rect.height()) / 14.0;
    let top_l = c + egui::vec2(-2.6 * s, -3.8 * s);
    let bot_l = c + egui::vec2(-2.6 * s, 3.8 * s);
    let top_r = c + egui::vec2(2.8 * s, -1.8 * s);
    let r = 1.7 * s;
    painter.circle_stroke(top_l, r, stroke);
    painter.circle_stroke(bot_l, r, stroke);
    painter.circle_stroke(top_r, r, stroke);
    painter.line_segment(
        [
            egui::pos2(top_l.x, top_l.y + r),
            egui::pos2(bot_l.x, bot_l.y - r),
        ],
        stroke,
    );
    let curve = vec![
        egui::pos2(top_r.x, top_r.y + r),
        egui::pos2(top_r.x, c.y + 0.8 * s),
        egui::pos2(bot_l.x, c.y + 1.4 * s),
    ];
    painter.add(egui::Shape::line(curve, stroke));
}

/// Crisp Home / Workspace root icon (pitched roof + house walls).
pub fn home_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.45, color);
    let r = rect.shrink(rect.width() * 0.14);
    let c = r.center();
    let roof = vec![
        egui::pos2(r.left(), c.y - r.height() * 0.04),
        egui::pos2(c.x, r.top()),
        egui::pos2(r.right(), c.y - r.height() * 0.04),
    ];
    painter.add(egui::Shape::line(roof, stroke));
    let w_inset = r.width() * 0.14;
    let walls = vec![
        egui::pos2(r.left() + w_inset, c.y - r.height() * 0.10),
        egui::pos2(r.left() + w_inset, r.bottom()),
        egui::pos2(r.right() - w_inset, r.bottom()),
        egui::pos2(r.right() - w_inset, c.y - r.height() * 0.10),
    ];
    painter.add(egui::Shape::line(walls, stroke));
}

/// Crisp Upload / Import icon (upward arrow + tray).
pub fn upload_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.45, color);
    let r = rect.shrink(rect.width() * 0.16);
    let c = r.center();
    // Arrow shaft
    let top_y = r.top();
    let shaft_bot = c.y + r.height() * 0.18;
    painter.line_segment([egui::pos2(c.x, shaft_bot), egui::pos2(c.x, top_y)], stroke);
    let aw = r.width() * 0.28;
    let ah = r.height() * 0.26;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(c.x - aw, top_y + ah),
            egui::pos2(c.x, top_y),
            egui::pos2(c.x + aw, top_y + ah),
        ],
        stroke,
    ));
    // Tray at bottom
    let tray_top = r.bottom() - r.height() * 0.24;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(r.left(), tray_top),
            egui::pos2(r.left(), r.bottom()),
            egui::pos2(r.right(), r.bottom()),
            egui::pos2(r.right(), tray_top),
        ],
        stroke,
    ));
}

/// Crisp Download / Export icon (downward arrow + tray).
pub fn download_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.45, color);
    let r = rect.shrink(rect.width() * 0.16);
    let c = r.center();
    let top_y = r.top();
    let bot_y = c.y + r.height() * 0.18;
    painter.line_segment([egui::pos2(c.x, top_y), egui::pos2(c.x, bot_y)], stroke);
    let aw = r.width() * 0.28;
    let ah = r.height() * 0.26;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(c.x - aw, bot_y - ah),
            egui::pos2(c.x, bot_y),
            egui::pos2(c.x + aw, bot_y - ah),
        ],
        stroke,
    ));
    let tray_top = r.bottom() - r.height() * 0.24;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(r.left(), tray_top),
            egui::pos2(r.left(), r.bottom()),
            egui::pos2(r.right(), r.bottom()),
            egui::pos2(r.right(), tray_top),
        ],
        stroke,
    ));
}

/// Crisp File + Plus icon (`+📄` replacement).
pub fn file_plus_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    doc_icon(painter, rect.center(), rect.width().min(rect.height()), color);
    let c = rect.center() + egui::vec2(0.0, rect.height() * 0.08);
    let s = rect.width() * 0.14;
    let stroke = egui::Stroke::new(1.4, color);
    painter.line_segment([c - egui::vec2(s, 0.0), c + egui::vec2(s, 0.0)], stroke);
    painter.line_segment([c - egui::vec2(0.0, s), c + egui::vec2(0.0, s)], stroke);
}

/// Crisp Trash / Delete icon (`🗑` replacement).
pub fn trash_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.4, color);
    let r = rect.shrink(rect.width() * 0.18);
    let lid_y = r.top() + r.height() * 0.20;
    painter.line_segment([egui::pos2(r.left(), lid_y), egui::pos2(r.right(), lid_y)], stroke);
    let hw = r.width() * 0.22;
    painter.line_segment(
        [
            egui::pos2(r.center().x - hw, r.top()),
            egui::pos2(r.center().x + hw, r.top()),
        ],
        stroke,
    );
    let bw = r.width() * 0.10;
    let body = vec![
        egui::pos2(r.left() + bw, lid_y),
        egui::pos2(r.left() + bw * 1.4, r.bottom()),
        egui::pos2(r.right() - bw * 1.4, r.bottom()),
        egui::pos2(r.right() - bw, lid_y),
    ];
    painter.add(egui::Shape::line(body, stroke));
}

/// Crisp Refresh / Reload circular arrow icon.
pub fn refresh_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.45, color);
    let center = rect.center();
    let radius = rect.width().min(rect.height()) * 0.34;
    let mut points = Vec::new();
    for step in 0..=18 {
        let angle = -0.35 + (step as f32 / 18.0) * 1.55 * PI;
        points.push(egui::pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    painter.add(egui::Shape::line(points, stroke));
    if let Some(&tip) = [egui::pos2(
        center.x + radius * (-0.35f32).cos(),
        center.y + radius * (-0.35f32).sin(),
    )]
    .first()
    {
        let s = rect.width() * 0.18;
        painter.line_segment([tip, tip + egui::vec2(-s, -s * 0.2)], stroke);
        painter.line_segment([tip, tip + egui::vec2(-s * 0.15, s)], stroke);
    }
}

/// Crisp Organization / Building vector icon (`🏢` replacement).
pub fn building_org_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.3, color);
    let r = rect.shrink(rect.width() * 0.14);
    let main_b = egui::Rect::from_min_max(
        r.left_top(),
        egui::pos2(r.left() + r.width() * 0.62, r.bottom()),
    );
    painter.rect_stroke(main_b, 1.2, stroke, egui::StrokeKind::Inside);
    let side_b = egui::Rect::from_min_max(
        egui::pos2(main_b.right() - 1.0, r.top() + r.height() * 0.32),
        r.right_bottom(),
    );
    painter.rect_stroke(side_b, 1.2, stroke, egui::StrokeKind::Inside);
    for wy in [0.28f32, 0.54] {
        let y = r.top() + r.height() * wy;
        painter.line_segment(
            [
                egui::pos2(main_b.left() + 2.2, y),
                egui::pos2(main_b.right() - 2.2, y),
            ],
            egui::Stroke::new(1.1, color),
        );
    }
}

/// Crisp Personal Account / User vector icon (`👤` replacement).
pub fn user_account_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let c = rect.center();
    let s = rect.width().min(rect.height());
    painter.circle_stroke(egui::pos2(c.x, c.y - s * 0.16), s * 0.18, stroke);
    let w = s * 0.34;
    let top_y = c.y + s * 0.08;
    let bot_y = c.y + s * 0.36;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(c.x - w, bot_y),
            egui::pos2(c.x - w * 0.75, top_y),
            egui::pos2(c.x + w * 0.75, top_y),
            egui::pos2(c.x + w, bot_y),
        ],
        stroke,
    ));
}

/// Crisp Camera / Screenshot vector icon (`📸` replacement).
pub fn camera_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let r = rect.shrink2(egui::vec2(rect.width() * 0.12, rect.height() * 0.22));
    painter.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Inside);
    painter.circle_stroke(r.center(), r.height() * 0.28, stroke);
}

/// Crisp Cursor / Click vector icon (`🖱` replacement).
pub fn cursor_icon(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.35, color);
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.36;
    let pts = vec![
        c + egui::vec2(-s * 0.7, -s),
        c + egui::vec2(-s * 0.7, s * 0.75),
        c + egui::vec2(-s * 0.1, s * 0.30),
        c + egui::vec2(s * 0.65, s * 0.30),
        c + egui::vec2(-s * 0.7, -s),
    ];
    painter.add(egui::Shape::line(pts, stroke));
}

/// Crisp External Link (`↗`) icon for account sign-in buttons.
pub fn external_link_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    color: egui::Color32,
) {
    let rect = egui::Rect::from_center_size(center, egui::vec2(size, size));
    let stroke = egui::Stroke::new(1.45, color);
    let r = rect.shrink(rect.width() * 0.20);
    painter.line_segment([r.left_bottom(), r.right_top()], stroke);
    let aw = r.width() * 0.55;
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(r.right() - aw, r.top()),
            r.right_top(),
            egui::pos2(r.right(), r.top() + aw),
        ],
        stroke,
    ));
}

/// Crisp Terminal (`>_`) vector icon.
pub fn terminal(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    terminal_icon(painter, center, size, color);
}

/// Crisp Notification Bell vector icon.
pub fn bell_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let s = size * 0.42;
    let stroke = egui::Stroke::new(1.4, color);
    // Top stem
    painter.line_segment(
        [
            center + egui::vec2(0.0, -s * 0.96),
            center + egui::vec2(0.0, -s * 0.72),
        ],
        stroke,
    );
    // Bell dome + flared skirt
    let mut pts = Vec::with_capacity(19);
    pts.push(center + egui::vec2(-s * 0.82, s * 0.46));
    pts.push(center + egui::vec2(-s * 0.62, s * 0.16));
    for i in 0..=12 {
        let a = PI + (i as f32 / 12.0) * PI;
        pts.push(egui::pos2(
            center.x + a.cos() * s * 0.62,
            center.y - s * 0.12 + a.sin() * s * 0.60,
        ));
    }
    pts.push(center + egui::vec2(s * 0.62, s * 0.16));
    pts.push(center + egui::vec2(s * 0.82, s * 0.46));
    pts.push(center + egui::vec2(-s * 0.82, s * 0.46));
    painter.add(egui::Shape::line(pts, stroke));
    // Clapper at the bottom
    painter.line_segment(
        [
            center + egui::vec2(-s * 0.22, s * 0.76),
            center + egui::vec2(s * 0.22, s * 0.76),
        ],
        egui::Stroke::new(1.6, color),
    );
}

/// Brand accent color for a provider icon badge.
pub fn provider_brand_color(provider_id: &str) -> egui::Color32 {
    match provider_id {
        "gemini" => egui::Color32::from_rgb(0x66, 0x9D, 0xF6),     // Google / Gemini Blue
        "claude" => egui::Color32::from_rgb(0xD9, 0x77, 0x57),     // Anthropic Terracotta
        "chatgpt" => egui::Color32::from_rgb(0x10, 0xA3, 0x7F),    // OpenAI / ChatGPT Emerald
        "deepseek" => egui::Color32::from_rgb(0x4D, 0x6B, 0xFE),   // DeepSeek Indigo Blue
        "qwen" => egui::Color32::from_rgb(0x63, 0x66, 0xF1),       // Qwen / Alibaba Indigo Violet
        "kimi" => egui::Color32::from_rgb(0x38, 0xBD, 0xF8),       // Kimi / Moonshot Sky Cyan
        "mimo" => egui::Color32::from_rgb(0xFF, 0x69, 0x00),       // Xiaomi MiMo Orange
        "openrouter" => egui::Color32::from_rgb(0xA7, 0x8B, 0xFA), // OpenRouter Violet
        "opencode" => egui::Color32::from_rgb(0xE2, 0xA8, 0x4B),   // OpenCode Warm Amber
        "ollama" => egui::Color32::from_rgb(0x9C, 0x9A, 0x92),     // Local Stone
        "local" => egui::Color32::from_rgb(0x2D, 0xD4, 0xBF),      // Local Server Teal
        _ => GOLD,
    }
}

/// Vector brand icon for each AI provider:
/// - `gemini`: 4-point Gemini sparkle star / Google G
/// - `claude`: Anthropic / Claude sunburst spark
/// - `chatgpt`: OpenAI hexagonal blossom / knot
/// - `deepseek`: DeepSeek wave + spark
/// - `qwen`: Alibaba Qwen geometric Q-orbit ring + tail
/// - `kimi`: Moonshot AI crescent moon + star
/// - `mimo`: Xiaomi MiMo geometric M-arch
/// - `openrouter`: Routing split arrows
/// - `ollama`: Local terminal chip
/// - `local`: Local headless server stack
pub fn provider_icon(
    painter: &egui::Painter,
    provider_id: &str,
    center: egui::Pos2,
    size: f32,
    color: egui::Color32,
) {
    let rect = egui::Rect::from_center_size(center, egui::vec2(size, size));
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.40;
    let stroke = egui::Stroke::new(1.5, color);
    match provider_id {
        "gemini" => {
            // 4-point curved Gemini star
            let inner = s * 0.28;
            let pts = vec![
                egui::pos2(c.x, c.y - s),
                egui::pos2(c.x + inner, c.y - inner),
                egui::pos2(c.x + s, c.y),
                egui::pos2(c.x + inner, c.y + inner),
                egui::pos2(c.x, c.y + s),
                egui::pos2(c.x - inner, c.y + inner),
                egui::pos2(c.x - s, c.y),
                egui::pos2(c.x - inner, c.y - inner),
                egui::pos2(c.x, c.y - s),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        "claude" => {
            // Anthropic Claude 8-ray sunburst spark
            for i in 0..8 {
                let angle = (i as f32) * (PI / 4.0) + 0.2;
                let r_in = s * 0.22;
                let r_out = if i % 2 == 0 { s * 0.96 } else { s * 0.72 };
                painter.line_segment(
                    [
                        c + egui::vec2(angle.cos() * r_in, angle.sin() * r_in),
                        c + egui::vec2(angle.cos() * r_out, angle.sin() * r_out),
                    ],
                    egui::Stroke::new(1.55, color),
                );
            }
        }
        "chatgpt" => {
            // OpenAI hexagonal knot
            let mut hex = Vec::with_capacity(7);
            for i in 0..=6 {
                let a = (i as f32) * (PI / 3.0) - PI / 6.0;
                hex.push(c + egui::vec2(a.cos() * s * 0.92, a.sin() * s * 0.92));
            }
            painter.add(egui::Shape::line(hex, stroke));
            painter.circle_stroke(c, s * 0.38, egui::Stroke::new(1.3, color));
        }
        "deepseek" => {
            // DeepSeek crest: sleek whale/wave arc + eye spark
            let mut arc = Vec::new();
            for step in 0..=16 {
                let a = -0.85 * PI + (step as f32 / 16.0) * 1.45 * PI;
                arc.push(c + egui::vec2(a.cos() * s * 0.88, a.sin() * s * 0.88));
            }
            painter.add(egui::Shape::line(arc, stroke));
            painter.line_segment(
                [
                    c + egui::vec2(-s * 0.35, s * 0.10),
                    c + egui::vec2(s * 0.65, -s * 0.45),
                ],
                stroke,
            );
            painter.circle_filled(c + egui::vec2(-s * 0.15, -s * 0.18), 1.5, color);
        }
        "qwen" => {
            // Qwen geometric Q-ring with diagonal tail + inner spark
            painter.circle_stroke(c, s * 0.76, stroke);
            painter.line_segment(
                [
                    c + egui::vec2(s * 0.20, s * 0.20),
                    c + egui::vec2(s * 0.92, s * 0.92),
                ],
                stroke,
            );
            painter.circle_filled(c, 1.5, color);
        }
        "kimi" => {
            // Moonshot AI crescent arc + orbital star dot
            let mut outer = Vec::new();
            for step in 0..=14 {
                let a = -0.70 * PI + (step as f32 / 14.0) * 1.40 * PI;
                outer.push(c + egui::vec2(-a.cos() * s * 0.88, a.sin() * s * 0.88));
            }
            painter.add(egui::Shape::line(outer, stroke));
            painter.circle_filled(c + egui::vec2(s * 0.48, -s * 0.38), 1.8, color);
        }
        "mimo" => {
            // Xiaomi MiMo geometric M-arch
            let pts = vec![
                c + egui::vec2(-s * 0.82, s * 0.68),
                c + egui::vec2(-s * 0.82, -s * 0.62),
                c + egui::vec2(0.0, s * 0.18),
                c + egui::vec2(s * 0.82, -s * 0.62),
                c + egui::vec2(s * 0.82, s * 0.68),
            ];
            painter.add(egui::Shape::line(pts, stroke));
        }
        "openrouter" => {
            // Routing split paths
            let left = c + egui::vec2(-s * 0.85, 0.0);
            let mid = c + egui::vec2(-s * 0.10, 0.0);
            let top_r = c + egui::vec2(s * 0.80, -s * 0.60);
            let bot_r = c + egui::vec2(s * 0.80, s * 0.60);
            painter.line_segment([left, mid], stroke);
            painter.line_segment([mid, top_r], stroke);
            painter.line_segment([mid, bot_r], stroke);
            painter.circle_filled(top_r, 1.6, color);
            painter.circle_filled(bot_r, 1.6, color);
        }
        "ollama" => {
            terminal_icon(painter, c, rect.width().min(rect.height()), color);
        }
        "local" => {
            // Two stacked local server units with indicator LEDs
            let w = s * 1.78;
            let h = s * 0.66;
            let top_box = egui::Rect::from_center_size(
                egui::pos2(c.x, c.y - s * 0.44),
                egui::vec2(w, h),
            );
            let bot_box = egui::Rect::from_center_size(
                egui::pos2(c.x, c.y + s * 0.44),
                egui::vec2(w, h),
            );
            let thin = egui::Stroke::new(1.35, color);
            painter.rect_stroke(top_box, 2.0, thin, egui::StrokeKind::Inside);
            painter.rect_stroke(bot_box, 2.0, thin, egui::StrokeKind::Inside);
            painter.circle_filled(
                egui::pos2(top_box.left() + s * 0.36, top_box.center().y),
                1.3,
                color,
            );
            painter.circle_filled(
                egui::pos2(bot_box.left() + s * 0.36, bot_box.center().y),
                1.3,
                color,
            );
            painter.line_segment(
                [
                    egui::pos2(top_box.center().x, top_box.center().y),
                    egui::pos2(top_box.right() - s * 0.28, top_box.center().y),
                ],
                thin,
            );
            painter.line_segment(
                [
                    egui::pos2(bot_box.center().x, bot_box.center().y),
                    egui::pos2(bot_box.right() - s * 0.28, bot_box.center().y),
                ],
                thin,
            );
        }
        _ => {
            layers_icon(painter, c, rect.width().min(rect.height()), color);
        }
    }
}

/// Crisp 4-point AI Sparkle / Magic Wand star icon (`✦`) for the Prompt Enhancer button.
pub fn sparkle_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, color: egui::Color32) {
    let s = size * 0.46;
    let c = center + egui::vec2(-size * 0.06, size * 0.04);
    let inner = s * 0.28;
    let pts = vec![
        c + egui::vec2(0.0, -s),
        c + egui::vec2(inner, -inner),
        c + egui::vec2(s, 0.0),
        c + egui::vec2(inner, inner),
        c + egui::vec2(0.0, s),
        c + egui::vec2(-inner, inner),
        c + egui::vec2(-s, 0.0),
        c + egui::vec2(-inner, -inner),
    ];
    painter.add(egui::Shape::convex_polygon(
        pts,
        color,
        egui::Stroke::new(0.8, color),
    ));
    // Secondary mini sparkle in top-right corner
    let c2 = center + egui::vec2(size * 0.28, -size * 0.26);
    let s2 = size * 0.18;
    let stroke = egui::Stroke::new(1.2, color);
    painter.line_segment([c2 + egui::vec2(0.0, -s2), c2 + egui::vec2(0.0, s2)], stroke);
    painter.line_segment([c2 + egui::vec2(-s2, 0.0), c2 + egui::vec2(s2, 0.0)], stroke);
}

