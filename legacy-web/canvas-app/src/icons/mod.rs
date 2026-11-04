//! SVG icons rendered exactly as the React app renders them:
//! * `File` — svgr `?react` imports (file attributes, props override them);
//! * `Lucide` — `lucide-react` (`lucide lucide-<name>` classes, `aria-hidden`);
//! * `ReactIcons` — `react-icons` (`1em` sizing, `currentColor`).

mod generated;
pub use generated::*;

use leptos::prelude::*;
use leptos::tachys::html::InertElement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconKind {
    File,
    Lucide,
    ReactIcons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SvgIcon {
    pub kind: IconKind,
    pub class: &'static str,
    pub attrs: &'static [(&'static str, &'static str)],
    pub inner: &'static str,
}

/// Props accepted by the icon components (the subset the app passes).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SvgProps {
    pub class: String,
    /// Lucide `size` / react-icons `size`.
    pub size: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    /// Lucide `strokeWidth`.
    pub stroke_width: Option<String>,
    /// Lucide `absoluteStrokeWidth`.
    pub absolute_stroke_width: bool,
    /// Lucide/react-icons `color`.
    pub color: Option<String>,
    /// Extra attributes (`aria-label`, `data-testid`, `style`, `fill`, …).
    pub attrs: Vec<(String, String)>,
}

pub fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn set(attrs: &mut Vec<(String, String)>, key: &str, value: String) {
    if let Some(slot) = attrs.iter_mut().find(|(k, _)| k == key) {
        slot.1 = value;
    } else {
        attrs.push((key.to_string(), value));
    }
}

fn has_a11y_prop(attrs: &[(String, String)]) -> bool {
    attrs
        .iter()
        .any(|(k, _)| k.starts_with("aria-") || k == "role" || k == "title")
}

impl SvgIcon {
    pub fn to_html(&self, props: &SvgProps) -> String {
        let mut attrs: Vec<(String, String)> = self
            .attrs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        match self.kind {
            IconKind::Lucide => {
                let size = props.size.clone().unwrap_or_else(|| "24".into());
                set(&mut attrs, "width", size.clone());
                set(&mut attrs, "height", size.clone());
                set(
                    &mut attrs,
                    "stroke",
                    props.color.clone().unwrap_or_else(|| "currentColor".into()),
                );
                let stroke = props.stroke_width.clone().unwrap_or_else(|| "2".into());
                let stroke = if props.absolute_stroke_width {
                    let sw: f64 = stroke.parse().unwrap_or(2.0);
                    let sz: f64 = size.parse().unwrap_or(24.0);
                    format_js_number(sw * 24.0 / sz)
                } else {
                    stroke
                };
                set(&mut attrs, "stroke-width", stroke);
                let class = merge_classes(&[self.class, &props.class]);
                set(&mut attrs, "class", class);
                if !has_a11y_prop(&props.attrs) {
                    set(&mut attrs, "aria-hidden", "true".into());
                }
            }
            IconKind::ReactIcons => {
                let size = props.size.clone().unwrap_or_else(|| "1em".into());
                if !props.class.is_empty() {
                    set(&mut attrs, "class", props.class.clone());
                }
                if let Some(color) = &props.color {
                    set(&mut attrs, "style", format!("color: {color};"));
                }
                set(&mut attrs, "height", size.clone());
                set(&mut attrs, "width", size);
            }
            IconKind::File => {
                if !props.class.is_empty() {
                    set(&mut attrs, "class", props.class.clone());
                }
            }
        }
        if let Some(w) = &props.width {
            set(&mut attrs, "width", w.clone());
        }
        if let Some(h) = &props.height {
            set(&mut attrs, "height", h.clone());
        }
        for (k, v) in &props.attrs {
            set(&mut attrs, k, v.clone());
        }
        let mut html = String::with_capacity(self.inner.len() + 256);
        html.push_str("<svg");
        for (k, v) in &attrs {
            html.push(' ');
            html.push_str(k);
            html.push_str("=\"");
            html.push_str(&escape_attr(v));
            html.push('"');
        }
        html.push('>');
        html.push_str(self.inner);
        html.push_str("</svg>");
        html
    }

    /// Renders the icon with only a class.
    pub fn view(self, class: impl Into<String>) -> impl IntoView {
        let props = SvgProps {
            class: class.into(),
            ..Default::default()
        };
        InertElement::new(self.to_html(&props))
    }

    pub fn view_with(self, props: SvgProps) -> impl IntoView {
        InertElement::new(self.to_html(&props))
    }
}

/// lucide `mergeClasses`.
fn merge_classes(classes: &[&str]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for c in classes {
        for part in [c.trim()] {
            if !part.is_empty() && !seen.contains(&part) {
                seen.push(part);
            }
        }
    }
    seen.join(" ")
}

fn format_js_number(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `<Icon icon=… class=… />` with reactive class/size.
#[component]
pub fn Icon(
    icon: SvgIcon,
    #[prop(optional, into)] class: Signal<String>,
    #[prop(optional, into)] size: Option<String>,
    #[prop(optional, into)] width: Option<String>,
    #[prop(optional, into)] height: Option<String>,
    #[prop(optional, into)] stroke_width: Option<String>,
    #[prop(optional, into)] color: Option<String>,
    #[prop(optional)] attrs: Vec<(String, String)>,
) -> impl IntoView {
    move || {
        let props = SvgProps {
            class: class.get(),
            size: size.clone(),
            width: width.clone(),
            height: height.clone(),
            stroke_width: stroke_width.clone(),
            absolute_stroke_width: false,
            color: color.clone(),
            attrs: attrs.clone(),
        };
        InertElement::new(icon.to_html(&props))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lucide_matches_react_output() {
        let html = LUCIDE_CHECK_CIRCLE_2.to_html(&SvgProps {
            class: "w-4 h-4".into(),
            size: Some("16".into()),
            ..Default::default()
        });
        assert!(html.contains("class=\"lucide lucide-circle-check w-4 h-4\""));
        assert!(html.contains("width=\"16\""));
        assert!(html.contains("aria-hidden=\"true\""));
    }

    #[test]
    fn file_icon_class_overrides() {
        let html = ARROW_SEND.to_html(&SvgProps {
            class: "x".into(),
            ..Default::default()
        });
        assert!(html.starts_with("<svg width=\"12\" height=\"17\""));
        assert!(html.contains("class=\"x\""));
    }
}
