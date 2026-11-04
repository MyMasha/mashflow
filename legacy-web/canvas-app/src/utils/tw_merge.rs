//! Port of `tailwind-merge` 3.x (`twMerge`) — the merge step of the original
//! `cn()` helper. The default config is serialised from the exact npm version
//! the original app pins (`tools/twmerge/dump-config.mjs`), so class conflict
//! resolution — and therefore the final class lists — match byte for byte.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use regex_lite::Regex;
use serde_json::Value;

const CONFIG_JSON: &str = include_str!("tw_merge_config.json");
const CLASS_PART_SEPARATOR: char = '-';
const ARBITRARY_PROPERTY_PREFIX: &str = "arbitrary..";
const IMPORTANT_MODIFIER: char = '!';
const MODIFIER_SEPARATOR: char = ':';

// ── validators ───────────────────────────────────────────────────────────────

struct Regexes {
    arbitrary_value: Regex,
    arbitrary_variable: Regex,
    fraction: Regex,
    tshirt: Regex,
    length_unit: Regex,
    color_function: Regex,
    shadow: Regex,
    image: Regex,
}

fn regexes() -> &'static Regexes {
    static R: OnceLock<Regexes> = OnceLock::new();
    R.get_or_init(|| Regexes {
        arbitrary_value: Regex::new(r"(?i)^\[(?:(\w[\w-]*):)?(.+)\]$").unwrap(),
        arbitrary_variable: Regex::new(r"(?i)^\((?:(\w[\w-]*):)?(.+)\)$").unwrap(),
        fraction: Regex::new(r"^\d+(?:\.\d+)?/\d+(?:\.\d+)?$").unwrap(),
        tshirt: Regex::new(r"^(\d+(\.\d+)?)?(xs|sm|md|lg|xl)$").unwrap(),
        length_unit: Regex::new(
            r"\d+(%|px|r?em|[sdl]?v([hwib]|min|max)|pt|pc|in|cm|mm|cap|ch|ex|r?lh|cq(w|h|i|b|min|max))|\b(calc|min|max|clamp)\(.+\)|^0$",
        )
        .unwrap(),
        color_function: Regex::new(
            r"^(rgba?|hsla?|hwb|(ok)?(lab|lch)|color-mix|color|light-dark)\(.+\)$",
        )
        .unwrap(),
        shadow: Regex::new(r"^(inset_)?-?((\d+)?\.?(\d+)[a-z]+|0)_-?((\d+)?\.?(\d+)[a-z]+|0)").unwrap(),
        image: Regex::new(
            r"^(url|image|image-set|cross-fade|element|(repeating-)?(linear|radial|conic)-gradient)\(.+\)$",
        )
        .unwrap(),
    })
}

/// JavaScript `Number(value)` — `None` where JS yields `NaN`.
pub fn js_number(value: &str) -> Option<f64> {
    let t = value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return Some(0.0);
    }
    let radix = |s: &str, r: u32| u64::from_str_radix(s, r).ok().map(|n| n as f64);
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return radix(h, 16);
    }
    if let Some(o) = t.strip_prefix("0o").or_else(|| t.strip_prefix("0O")) {
        return radix(o, 8);
    }
    if let Some(b) = t.strip_prefix("0b").or_else(|| t.strip_prefix("0B")) {
        return radix(b, 2);
    }
    match t {
        "Infinity" | "+Infinity" => return Some(f64::INFINITY),
        "-Infinity" => return Some(f64::NEG_INFINITY),
        _ => {}
    }
    // Rust accepts "inf"/"nan"/"infinity", JS does not.
    let lower = t.trim_start_matches(['+', '-']).to_ascii_lowercase();
    if lower.starts_with("inf") || lower.starts_with("nan") {
        return None;
    }
    t.parse::<f64>().ok()
}

fn is_number(v: &str) -> bool {
    !v.is_empty() && js_number(v).is_some()
}

fn is_integer(v: &str) -> bool {
    !v.is_empty() && js_number(v).is_some_and(|n| n.is_finite() && n.fract() == 0.0)
}

fn is_length_only(v: &str) -> bool {
    let r = regexes();
    r.length_unit.is_match(v) && !r.color_function.is_match(v)
}

fn arbitrary_value(v: &str, test_label: fn(&str) -> bool, test_value: fn(&str) -> bool) -> bool {
    match regexes().arbitrary_value.captures(v) {
        Some(c) => match c.get(1) {
            Some(label) => test_label(label.as_str()),
            None => test_value(c.get(2).map_or("", |m| m.as_str())),
        },
        None => false,
    }
}

fn arbitrary_variable(v: &str, test_label: fn(&str) -> bool, match_no_label: bool) -> bool {
    match regexes().arbitrary_variable.captures(v) {
        Some(c) => match c.get(1) {
            Some(label) => test_label(label.as_str()),
            None => match_no_label,
        },
        None => false,
    }
}

fn label_position(l: &str) -> bool {
    l == "position" || l == "percentage"
}
fn label_image(l: &str) -> bool {
    l == "image" || l == "url"
}
fn label_size(l: &str) -> bool {
    l == "length" || l == "size" || l == "bg-size"
}
fn label_length(l: &str) -> bool {
    l == "length"
}
fn label_number(l: &str) -> bool {
    l == "number"
}
fn label_family_name(l: &str) -> bool {
    l == "family-name"
}
fn label_weight(l: &str) -> bool {
    l == "number" || l == "weight"
}
fn label_shadow(l: &str) -> bool {
    l == "shadow"
}
fn never(_: &str) -> bool {
    false
}
fn any(_: &str) -> bool {
    true
}

#[derive(Clone, Copy)]
enum Validator {
    IsAny,
    IsAnyNonArbitrary,
    IsArbitraryFamilyName,
    IsArbitraryImage,
    IsArbitraryLength,
    IsArbitraryNumber,
    IsArbitraryPosition,
    IsArbitraryShadow,
    IsArbitrarySize,
    IsArbitraryValue,
    IsArbitraryVariable,
    IsArbitraryVariableFamilyName,
    IsArbitraryVariableImage,
    IsArbitraryVariableLength,
    IsArbitraryVariablePosition,
    IsArbitraryVariableShadow,
    IsArbitraryVariableSize,
    IsArbitraryVariableWeight,
    IsArbitraryWeight,
    IsFraction,
    IsInteger,
    IsNamedContainerQuery,
    IsNumber,
    IsPercent,
    IsTshirtSize,
}

impl Validator {
    fn from_name(name: &str) -> Self {
        use Validator::*;
        match name {
            "isAny" => IsAny,
            "isAnyNonArbitrary" => IsAnyNonArbitrary,
            "isArbitraryFamilyName" => IsArbitraryFamilyName,
            "isArbitraryImage" => IsArbitraryImage,
            "isArbitraryLength" => IsArbitraryLength,
            "isArbitraryNumber" => IsArbitraryNumber,
            "isArbitraryPosition" => IsArbitraryPosition,
            "isArbitraryShadow" => IsArbitraryShadow,
            "isArbitrarySize" => IsArbitrarySize,
            "isArbitraryValue" => IsArbitraryValue,
            "isArbitraryVariable" => IsArbitraryVariable,
            "isArbitraryVariableFamilyName" => IsArbitraryVariableFamilyName,
            "isArbitraryVariableImage" => IsArbitraryVariableImage,
            "isArbitraryVariableLength" => IsArbitraryVariableLength,
            "isArbitraryVariablePosition" => IsArbitraryVariablePosition,
            "isArbitraryVariableShadow" => IsArbitraryVariableShadow,
            "isArbitraryVariableSize" => IsArbitraryVariableSize,
            "isArbitraryVariableWeight" => IsArbitraryVariableWeight,
            "isArbitraryWeight" => IsArbitraryWeight,
            "isFraction" => IsFraction,
            "isInteger" => IsInteger,
            "isNamedContainerQuery" => IsNamedContainerQuery,
            "isNumber" => IsNumber,
            "isPercent" => IsPercent,
            "isTshirtSize" => IsTshirtSize,
            other => panic!("unknown tailwind-merge validator {other}"),
        }
    }

    fn test(self, v: &str) -> bool {
        use Validator::*;
        let r = regexes();
        match self {
            IsAny => true,
            IsAnyNonArbitrary => !r.arbitrary_value.is_match(v) && !r.arbitrary_variable.is_match(v),
            IsArbitraryFamilyName => arbitrary_value(v, label_family_name, never),
            IsArbitraryImage => arbitrary_value(v, label_image, |x| regexes().image.is_match(x)),
            IsArbitraryLength => arbitrary_value(v, label_length, is_length_only),
            IsArbitraryNumber => arbitrary_value(v, label_number, is_number),
            IsArbitraryPosition => arbitrary_value(v, label_position, never),
            IsArbitraryShadow => arbitrary_value(v, label_shadow, |x| regexes().shadow.is_match(x)),
            IsArbitrarySize => arbitrary_value(v, label_size, never),
            IsArbitraryValue => r.arbitrary_value.is_match(v),
            IsArbitraryVariable => r.arbitrary_variable.is_match(v),
            IsArbitraryVariableFamilyName => arbitrary_variable(v, label_family_name, false),
            IsArbitraryVariableImage => arbitrary_variable(v, label_image, false),
            IsArbitraryVariableLength => arbitrary_variable(v, label_length, false),
            IsArbitraryVariablePosition => arbitrary_variable(v, label_position, false),
            IsArbitraryVariableShadow => arbitrary_variable(v, label_shadow, true),
            IsArbitraryVariableSize => arbitrary_variable(v, label_size, false),
            IsArbitraryVariableWeight => arbitrary_variable(v, label_weight, true),
            IsArbitraryWeight => arbitrary_value(v, label_weight, any),
            IsFraction => r.fraction.is_match(v),
            IsInteger => is_integer(v),
            IsNamedContainerQuery => is_named_container_query(v),
            IsNumber => is_number(v),
            IsPercent => v.strip_suffix('%').is_some_and(is_number),
            IsTshirtSize => r.tshirt.is_match(v),
        }
    }
}

/// `value[i]` on a JS string (UTF-16), approximated on chars (class names are ASCII).
fn char_at(v: &str, i: usize) -> Option<char> {
    v.chars().nth(i)
}

fn is_named_container_query(v: &str) -> bool {
    v.starts_with("@container")
        && ((char_at(v, 10) == Some('/') && char_at(v, 11).is_some())
            || (char_at(v, 11) == Some('s')
                && char_at(v, 16).is_some()
                && v.get(10..).is_some_and(|s| s.starts_with("-size/")))
            || (char_at(v, 11) == Some('n')
                && char_at(v, 18).is_some()
                && v.get(10..).is_some_and(|s| s.starts_with("-normal/"))))
}

// ── class map ────────────────────────────────────────────────────────────────

#[derive(Default)]
struct ClassPart {
    next_part: HashMap<String, ClassPart>,
    validators: Option<Vec<(String, Validator)>>,
    class_group_id: Option<String>,
}

impl ClassPart {
    fn get_part(&mut self, path: &str) -> &mut ClassPart {
        let mut current = self;
        for part in path.split(CLASS_PART_SEPARATOR) {
            current = current.next_part.entry(part.to_string()).or_default();
        }
        current
    }
}

fn process_definitions(defs: &[Value], part: &mut ClassPart, group_id: &str) {
    for def in defs {
        match def {
            Value::String(s) => {
                let target = if s.is_empty() { &mut *part } else { part.get_part(s) };
                target.class_group_id = Some(group_id.to_string());
            }
            Value::Object(obj) => {
                if let Some(theme) = obj.get("theme").and_then(Value::as_array) {
                    process_definitions(theme, part, group_id);
                } else if let Some(name) = obj.get("v").and_then(Value::as_str) {
                    part.validators
                        .get_or_insert_with(Vec::new)
                        .push((group_id.to_string(), Validator::from_name(name)));
                } else if let Some(entries) = obj.get("o").and_then(Value::as_array) {
                    for entry in entries {
                        let key = entry[0].as_str().unwrap_or("");
                        let values = entry[1].as_array().map(Vec::as_slice).unwrap_or(&[]);
                        process_definitions(values, part.get_part(key), group_id);
                    }
                }
            }
            _ => {}
        }
    }
}

struct Config {
    class_map: ClassPart,
    conflicting: HashMap<String, Vec<String>>,
    conflicting_modifiers: HashMap<String, Vec<String>>,
    postfix_lookup: Vec<String>,
    order_sensitive: Vec<String>,
}

fn string_list_map(v: &Value) -> HashMap<String, Vec<String>> {
    v.as_object()
        .map(|o| {
            o.iter()
                .map(|(k, v)| {
                    let list = v
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|x| x.as_str().map(str::to_string))
                        .collect();
                    (k.clone(), list)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str().map(str::to_string))
        .collect()
}

impl Config {
    fn load() -> Self {
        let raw: Value = serde_json::from_str(CONFIG_JSON).expect("tw-merge config");
        let mut class_map = ClassPart::default();
        for group in raw["classGroups"].as_array().unwrap() {
            let id = group[0].as_str().unwrap();
            process_definitions(group[1].as_array().unwrap(), &mut class_map, id);
        }
        Self {
            class_map,
            conflicting: string_list_map(&raw["conflictingClassGroups"]),
            conflicting_modifiers: string_list_map(&raw["conflictingClassGroupModifiers"]),
            postfix_lookup: string_list(&raw["postfixLookupClassGroups"]),
            order_sensitive: string_list(&raw["orderSensitiveModifiers"]),
        }
    }

    fn get_class_group_id(&self, class_name: &str) -> Option<String> {
        if class_name.starts_with('[') && class_name.ends_with(']') && class_name.len() >= 2 {
            let content = &class_name[1..class_name.len() - 1];
            let colon = content.find(':')?;
            let property = &content[..colon];
            return (!property.is_empty()).then(|| format!("{ARBITRARY_PROPERTY_PREFIX}{property}"));
        }
        let parts: Vec<&str> = class_name.split(CLASS_PART_SEPARATOR).collect();
        let start = if parts[0].is_empty() && parts.len() > 1 { 1 } else { 0 };
        get_group_recursive(&parts, start, &self.class_map)
    }

    fn conflicting_ids(&self, group: &str, has_postfix: bool) -> Vec<String> {
        let base = self.conflicting.get(group);
        if has_postfix {
            if let Some(modifier) = self.conflicting_modifiers.get(group) {
                let mut out = base.cloned().unwrap_or_default();
                out.extend(modifier.iter().cloned());
                return out;
            }
        }
        base.cloned().unwrap_or_default()
    }

    fn sort_modifiers(&self, modifiers: &[String]) -> Vec<String> {
        let mut result = Vec::with_capacity(modifiers.len());
        let mut segment: Vec<String> = Vec::new();
        for m in modifiers {
            let sensitive = m.starts_with('[') || self.order_sensitive.iter().any(|s| s == m);
            if sensitive {
                segment.sort();
                result.append(&mut segment);
                result.push(m.clone());
            } else {
                segment.push(m.clone());
            }
        }
        segment.sort();
        result.append(&mut segment);
        result
    }
}

fn get_group_recursive(parts: &[&str], start: usize, part: &ClassPart) -> Option<String> {
    if parts.len() == start {
        return part.class_group_id.clone();
    }
    if let Some(next) = part.next_part.get(parts[start]) {
        if let Some(found) = get_group_recursive(parts, start + 1, next) {
            return Some(found);
        }
    }
    let validators = part.validators.as_ref()?;
    let rest = parts[start..].join("-");
    validators
        .iter()
        .find(|(_, v)| v.test(&rest))
        .map(|(id, _)| id.clone())
}

struct Parsed {
    modifiers: Vec<String>,
    has_important: bool,
    base: String,
    postfix_position: Option<usize>,
}

fn parse_class_name(class_name: &str) -> Parsed {
    let mut modifiers = Vec::new();
    let mut bracket = 0i32;
    let mut paren = 0i32;
    let mut modifier_start = 0usize;
    let mut postfix: Option<usize> = None;
    for (index, ch) in class_name.char_indices() {
        if bracket == 0 && paren == 0 {
            if ch == MODIFIER_SEPARATOR {
                modifiers.push(class_name[modifier_start..index].to_string());
                modifier_start = index + 1;
                continue;
            }
            if ch == '/' {
                postfix = Some(index);
                continue;
            }
        }
        match ch {
            '[' => bracket += 1,
            ']' => bracket -= 1,
            '(' => paren += 1,
            ')' => paren -= 1,
            _ => {}
        }
    }
    let with_important = if modifiers.is_empty() {
        class_name
    } else {
        &class_name[modifier_start..]
    };
    let (base, has_important) = if let Some(b) = with_important.strip_suffix(IMPORTANT_MODIFIER) {
        (b, true)
    } else if let Some(b) = with_important.strip_prefix(IMPORTANT_MODIFIER) {
        (b, true)
    } else {
        (with_important, false)
    };
    // JS: `postfix && postfix > modifierStart` (0 is falsy).
    let postfix_position = postfix
        .filter(|&p| p != 0 && p > modifier_start)
        .map(|p| p - modifier_start);
    Parsed {
        modifiers,
        has_important,
        base: base.to_string(),
        postfix_position,
    }
}

fn merge_class_list(class_list: &str, config: &Config) -> String {
    let mut in_conflict: Vec<String> = Vec::new();
    let class_names: Vec<&str> = {
        let t = class_list.trim();
        if t.is_empty() {
            vec![""]
        } else {
            t.split_whitespace().collect()
        }
    };
    let mut result = String::new();
    let prepend = |result: &mut String, name: &str| {
        if result.is_empty() {
            *result = name.to_string();
        } else {
            *result = format!("{name} {result}");
        }
    };
    for original in class_names.iter().rev() {
        let parsed = parse_class_name(original);
        let mut has_postfix = parsed.postfix_position.is_some();
        let mut group_id;
        if let Some(pos) = parsed.postfix_position {
            let without = parsed.base.get(..pos).unwrap_or(&parsed.base);
            group_id = config.get_class_group_id(without);
            let with_postfix = group_id
                .as_ref()
                .filter(|g| config.postfix_lookup.iter().any(|p| p == *g))
                .and_then(|_| config.get_class_group_id(&parsed.base));
            if let Some(wp) = with_postfix {
                if Some(&wp) != group_id.as_ref() {
                    group_id = Some(wp);
                    has_postfix = false;
                }
            }
        } else {
            group_id = config.get_class_group_id(&parsed.base);
        }
        let group_id = match group_id {
            Some(g) => g,
            None => {
                if !has_postfix {
                    prepend(&mut result, original);
                    continue;
                }
                match config.get_class_group_id(&parsed.base) {
                    Some(g) => {
                        has_postfix = false;
                        g
                    }
                    None => {
                        prepend(&mut result, original);
                        continue;
                    }
                }
            }
        };
        let variant = match parsed.modifiers.len() {
            0 => String::new(),
            1 => parsed.modifiers[0].clone(),
            _ => config.sort_modifiers(&parsed.modifiers).join(":"),
        };
        let modifier_id = if parsed.has_important {
            format!("{variant}{IMPORTANT_MODIFIER}")
        } else {
            variant
        };
        let class_id = format!("{modifier_id}{group_id}");
        if in_conflict.contains(&class_id) {
            continue;
        }
        in_conflict.push(class_id);
        for g in config.conflicting_ids(&group_id, has_postfix) {
            in_conflict.push(format!("{modifier_id}{g}"));
        }
        prepend(&mut result, original);
    }
    result
}

thread_local! {
    static CONFIG: Config = Config::load();
    static CACHE: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// `twMerge(classList)`.
pub fn tw_merge(class_list: &str) -> String {
    if let Some(hit) = CACHE.with(|c| c.borrow().get(class_list).cloned()) {
        return hit;
    }
    let result = CONFIG.with(|config| merge_class_list(class_list, config));
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 1000 {
            c.clear();
        }
        c.insert(class_list.to_string(), result.clone());
    });
    result
}

#[cfg(test)]
mod tests {
    use super::tw_merge;

    #[test]
    fn upstream_examples() {
        assert_eq!(tw_merge("px-2 py-1 bg-red hover:bg-dark-red p-3 bg-[#B91C1C]"), "hover:bg-dark-red p-3 bg-[#B91C1C]");
        assert_eq!(tw_merge("px-2 px-4"), "px-4");
        assert_eq!(tw_merge("text-sm text-base"), "text-base");
        assert_eq!(tw_merge("text-contrast text-red-500"), "text-red-500");
        assert_eq!(tw_merge("text-sm text-contrast"), "text-sm text-contrast");
        assert_eq!(tw_merge("p-3 px-5"), "p-3 px-5");
        assert_eq!(tw_merge("px-5 p-3"), "p-3");
        assert_eq!(tw_merge("inset-x-4 right-4"), "inset-x-4 right-4");
        assert_eq!(tw_merge("hover:focus:bg-red focus:hover:bg-blue"), "focus:hover:bg-blue");
        assert_eq!(tw_merge("!p-3 p-4"), "!p-3 p-4");
        assert_eq!(tw_merge("text-lg/7 text-sm"), "text-sm");
        assert_eq!(tw_merge("leading-5 text-sm/6"), "text-sm/6");
        assert_eq!(tw_merge("w-75 w-full"), "w-full");
        assert_eq!(tw_merge(""), "");
        assert_eq!(tw_merge("  a  b "), "a b");
        assert_eq!(tw_merge("rounded-xs rounded-lg"), "rounded-lg");
        assert_eq!(tw_merge("[mask-type:luminance] [mask-type:alpha]"), "[mask-type:alpha]");
    }
}
