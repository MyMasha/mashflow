//! Port of `components/shared/agent-brand-icon.tsx`.

use std::sync::OnceLock;

use leptos::prelude::*;
use leptos::tachys::html::InertElement;
use serde_json::Value;

use crate::icons::{SvgProps, BRAND_OPENHANDS_LOGO, TERMINAL};

fn marks() -> &'static Value {
    static M: OnceLock<Value> = OnceLock::new();
    M.get_or_init(|| serde_json::from_str(include_str!("../../../../openhands-types/data/acp-brand-marks.json")).unwrap())
}

fn mark(key: &str) -> String {
    marks()[key].as_str().unwrap_or_default().to_string()
}

fn esc(s: &str) -> String {
    crate::icons::escape_attr(s)
}

/// Renders the brand mark for `kind` (`openhands`, `claude-code`, `codex`,
/// `gemini`, `pi`, `opencode`, or anything else → generic terminal).
pub fn agent_brand_icon(kind: &str, size: u32, class: &str, test_id: Option<&str>) -> AnyView {
    let class_attr = |base: &str| crate::cn!(base, class);
    let testid = |default: &str| test_id.unwrap_or(default).to_string();
    let svg = |viewbox_key: &str, inner: String, default_id: &str| {
        let html = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"{}\" width=\"{size}\" height=\"{size}\" class=\"{}\" data-testid=\"{}\" aria-hidden=\"true\">{inner}</svg>",
            esc(&mark(viewbox_key)),
            esc(&class_attr("shrink-0")),
            esc(&testid(default_id)),
        );
        InertElement::new(html).into_any()
    };
    match kind {
        "openhands" => BRAND_OPENHANDS_LOGO
            .view_with(SvgProps {
                class: class_attr("shrink-0 [&_path:not([fill=transparent])]:fill-current"),
                width: Some(((size as f64) * 1.5).round().to_string()),
                height: Some(size.to_string()),
                attrs: vec![
                    ("data-testid".into(), testid("agent-brand-icon-openhands")),
                    ("aria-hidden".into(), "true".into()),
                ],
                ..Default::default()
            })
            .into_any(),
        "claude-code" => svg(
            "CLAUDE_CODE_VIEWBOX",
            format!("<path fill=\"currentColor\" d=\"{}\"></path>", esc(&mark("CLAUDE_CODE_MARK_PATH"))),
            "agent-brand-icon-claude-code",
        ),
        "codex" => svg(
            "CODEX_VIEWBOX",
            format!(
                "<path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"{}\" fill=\"currentColor\"></path>",
                esc(&mark("CODEX_MARK_PATH"))
            ),
            "agent-brand-icon-codex",
        ),
        "gemini" => svg(
            "GEMINI_VIEWBOX",
            format!("<path fill=\"currentColor\" d=\"{}\"></path>", esc(&mark("GEMINI_MARK_PATH"))),
            "agent-brand-icon-gemini",
        ),
        "pi" => svg(
            "PI_VIEWBOX",
            format!("<path fill=\"currentColor\" d=\"{}\"></path>", esc(&mark("PI_MARK_PATH"))),
            "agent-brand-icon-pi",
        ),
        "opencode" => svg(
            "OPENCODE_VIEWBOX",
            format!(
                "<path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"{}\" fill=\"currentColor\"></path><path d=\"{}\" fill=\"currentColor\" opacity=\"0.35\"></path>",
                esc(&mark("OPENCODE_MARK_OUTER_PATH")),
                esc(&mark("OPENCODE_MARK_INNER_PATH"))
            ),
            "agent-brand-icon-opencode",
        ),
        _ => TERMINAL
            .view_with(SvgProps {
                class: class_attr("shrink-0"),
                width: Some(size.to_string()),
                height: Some(size.to_string()),
                attrs: vec![
                    ("data-testid".into(), testid("agent-brand-icon-generic")),
                    ("aria-hidden".into(), "true".into()),
                ],
                ..Default::default()
            })
            .into_any(),
    }
}
