//! Port of react-aria `calculatePosition` (the parts HeroUI overlays use):
//! placement on an axis, flipping when there is no room, and clamping to the
//! viewport with `containerPadding`.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    pub fn flipped(self) -> Self {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Side::Top => "top",
            Side::Bottom => "bottom",
            Side::Left => "left",
            Side::Right => "right",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Center,
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub side: Side,
    pub align: Align,
}

impl Placement {
    pub fn parse(s: &str) -> Self {
        let mut parts = s.split('-');
        let side = match parts.next().unwrap_or("top") {
            "bottom" => Side::Bottom,
            "left" => Side::Left,
            "right" => Side::Right,
            _ => Side::Top,
        };
        let align = match parts.next() {
            Some("start") => Align::Start,
            Some("end") => Align::End,
            _ => Align::Center,
        };
        Self { side, align }
    }

    pub fn as_string(&self) -> String {
        match self.align {
            Align::Center => self.side.as_str().to_string(),
            Align::Start => format!("{}-start", self.side.as_str()),
            Align::End => format!("{}-end", self.side.as_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn from_dom(r: &web_sys::DomRect) -> Self {
        Self {
            left: r.left(),
            top: r.top(),
            width: r.width(),
            height: r.height(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Position {
    pub left: f64,
    pub top: f64,
    pub placement: Placement,
    pub max_height: f64,
}

fn space(side: Side, trigger: &Rect, view_w: f64, view_h: f64, padding: f64) -> f64 {
    match side {
        Side::Top => trigger.top - padding,
        Side::Bottom => view_h - (trigger.top + trigger.height) - padding,
        Side::Left => trigger.left - padding,
        Side::Right => view_w - (trigger.left + trigger.width) - padding,
    }
}

/// Computes the overlay's viewport position (`position: fixed` coordinates;
/// callers add scroll offsets for `absolute`).
pub fn calculate_position(
    trigger: Rect,
    overlay_w: f64,
    overlay_h: f64,
    placement: Placement,
    offset: f64,
    cross_offset: f64,
    should_flip: bool,
    container_padding: f64,
) -> Position {
    let window = web_sys::window().unwrap();
    let view_w = window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1024.0);
    let view_h = window.inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(768.0);

    let mut placement = placement;
    let needed = match placement.side {
        Side::Top | Side::Bottom => overlay_h + offset,
        Side::Left | Side::Right => overlay_w + offset,
    };
    if should_flip && space(placement.side, &trigger, view_w, view_h, container_padding) < needed {
        let flipped = placement.side.flipped();
        if space(flipped, &trigger, view_w, view_h, container_padding)
            > space(placement.side, &trigger, view_w, view_h, container_padding)
        {
            placement.side = flipped;
        }
    }

    let (mut left, mut top) = match placement.side {
        Side::Top => (0.0, trigger.top - overlay_h - offset),
        Side::Bottom => (0.0, trigger.top + trigger.height + offset),
        Side::Left => (trigger.left - overlay_w - offset, 0.0),
        Side::Right => (trigger.left + trigger.width + offset, 0.0),
    };
    match placement.side {
        Side::Top | Side::Bottom => {
            left = match placement.align {
                Align::Center => trigger.left + trigger.width / 2.0 - overlay_w / 2.0,
                Align::Start => trigger.left,
                Align::End => trigger.left + trigger.width - overlay_w,
            } + cross_offset;
            left = left.max(container_padding).min((view_w - container_padding - overlay_w).max(container_padding));
        }
        Side::Left | Side::Right => {
            top = match placement.align {
                Align::Center => trigger.top + trigger.height / 2.0 - overlay_h / 2.0,
                Align::Start => trigger.top,
                Align::End => trigger.top + trigger.height - overlay_h,
            } + cross_offset;
            top = top.max(container_padding).min((view_h - container_padding - overlay_h).max(container_padding));
        }
    }
    let max_height = match placement.side {
        Side::Top => trigger.top - offset - container_padding,
        Side::Bottom => view_h - (trigger.top + trigger.height) - offset - container_padding,
        _ => view_h - 2.0 * container_padding,
    }
    .max(0.0);
    Position {
        left,
        top,
        placement,
        max_height,
    }
}
