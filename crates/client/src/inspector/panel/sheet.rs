//! Lays what is told of a thing out as sections of short lines.

use serde_json::Value;

/// Lines of one section; the rest are in the copy.
const MOST: usize = 60;
/// A section longer than this lies folded until it is asked for.
const LONG: usize = 24;
const WIDEST: usize = 320;

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub depth: usize,
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub name: String,
    pub lines: Vec<Line>,
    pub more: usize,
}

impl Section {
    pub fn long(&self) -> bool {
        self.lines.len() > LONG
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    /// What is wrong with it, as far as the program can tell by itself.
    pub findings: Vec<String>,
    pub sections: Vec<Section>,
}

/// The letters the interface has.
pub fn plain(words: &str) -> String {
    let mut out: String = words.chars().take(WIDEST).map(|c| if c == ' ' || c.is_ascii_graphic() { c } else if c.is_whitespace() { ' ' } else { '?' }).collect();
    if words.chars().nth(WIDEST).is_some() {
        out.push_str("...");
    }
    out
}

fn number(n: &serde_json::Number) -> String {
    match n.as_f64() {
        Some(f) if !n.is_i64() && !n.is_u64() => {
            let said = format!("{f:.3}");
            said.trim_end_matches('0').trim_end_matches('.').to_string()
        }
        _ => n.to_string(),
    }
}

/// In a few words, when it has that few.
fn short(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => "none".into(),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        Value::Number(n) => number(n),
        Value::String(s) => plain(s),
        Value::Array(all) if all.is_empty() => "none".into(),
        Value::Array(all) if all.iter().all(|v| !v.is_array() && !v.is_object()) => {
            all.iter().filter_map(short).collect::<Vec<_>>().join(", ")
        }
        Value::Object(of) if of.is_empty() => "none".into(),
        Value::Object(of) if of.len() <= 3 && of.values().all(Value::is_number) => {
            of.iter().filter_map(|(k, v)| Some(format!("{k} {}", short(v)?))).collect::<Vec<_>>().join(", ")
        }
        _ => return None,
    })
}

fn lay(value: &Value, name: &str, depth: usize, out: &mut Vec<Line>) {
    let line = |text| Line { depth, name: plain(name).replace('_', " "), text };
    if let Some(text) = short(value) {
        return out.push(line(text));
    }
    if !name.is_empty() {
        out.push(line(String::new()));
    }
    match value {
        Value::Object(of) => of.iter().for_each(|(k, v)| lay(v, k, depth + 1, out)),
        Value::Array(all) => all.iter().enumerate().for_each(|(n, v)| lay(v, &(n + 1).to_string(), depth + 1, out)),
        _ => {}
    }
}

fn finding(value: &Value) -> String {
    match value {
        Value::Object(of) => of.values().filter_map(short).collect::<Vec<_>>().join(": "),
        other => short(other).unwrap_or_else(|| plain(&other.to_string())),
    }
}

pub fn read(value: &Value) -> Sheet {
    let Value::Object(of) = value else {
        let mut lines = Vec::new();
        lay(value, "", 0, &mut lines);
        return Sheet { findings: Vec::new(), sections: vec![Section { name: "what it is".into(), lines, more: 0 }] };
    };
    let mut sheet = Sheet::default();
    let mut first = Vec::new();
    for (name, value) in of {
        if name == "findings" {
            match value {
                Value::Array(all) => sheet.findings.extend(all.iter().map(finding)),
                Value::Null => {}
                other => sheet.findings.push(finding(other)),
            }
            continue;
        }
        let mut lines = Vec::new();
        if short(value).is_some() {
            lay(value, name, 0, &mut first);
            continue;
        }
        match value {
            Value::Object(of) => of.iter().for_each(|(k, v)| lay(v, k, 0, &mut lines)),
            Value::Array(all) => all.iter().enumerate().for_each(|(n, v)| lay(v, &(n + 1).to_string(), 0, &mut lines)),
            _ => {}
        }
        let more = lines.len().saturating_sub(MOST);
        lines.truncate(MOST);
        sheet.sections.push(Section { name: plain(name).replace('_', " "), lines, more });
    }
    if !first.is_empty() {
        sheet.sections.insert(0, Section { name: "what it is".into(), lines: first, more: 0 });
    }
    sheet
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_is_told_becomes_sections_of_lines() {
        let sheet = read(&json!({
            "findings": ["stands in a wall", { "rule": "drift", "detail": "4.2 tiles" }],
            "name": "Serjeant 41",
            "place": [1.5, 0.25],
            "sim": { "Body": { "pos": { "x": 1.25, "y": 2 }, "orders": [{ "to": "wall_3" }] }, "dead": false },
        }));
        assert_eq!(sheet.findings, ["stands in a wall", "4.2 tiles: drift"]);
        let names: Vec<&str> = sheet.sections.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["what it is", "sim"]);
        let line = |depth, name: &str, text: &str| Line { depth, name: name.into(), text: text.into() };
        assert_eq!(sheet.sections[0].lines, [line(0, "name", "Serjeant 41"), line(0, "place", "1.5, 0.25")]);
        assert_eq!(
            sheet.sections[1].lines,
            [
                line(0, "Body", ""),
                line(1, "orders", ""),
                line(2, "1", ""),
                line(3, "to", "wall_3"),
                line(1, "pos", "x 1.25, y 2"),
                line(0, "dead", "no"),
            ]
        );
    }

    #[test]
    fn long_and_foreign_words_are_cut_to_what_can_be_drawn() {
        assert_eq!(plain("a\u{2014}b\nc"), "a?b c");
        assert_eq!(plain(&"x".repeat(1000)).len(), WIDEST + 3);
        let many: serde_json::Map<String, Value> = (0..100).map(|n| (n.to_string(), json!(n))).collect();
        let sheet = read(&json!({ "many": many }));
        assert_eq!((sheet.sections[0].lines.len(), sheet.sections[0].more), (MOST, 40));
        assert!(sheet.sections[0].long());
    }
}
