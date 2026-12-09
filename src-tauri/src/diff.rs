//! Structural JSON diff with dotted paths (e.g. `base_root.heroes.1.hero_file_data.raw_data.base_root.m_Stress`).

use serde::Serialize;
use serde_json::Value;

use crate::gamedata::names::NameTable;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

/// Full change record (written to `*.diff.json`).
#[derive(Debug, Clone, Serialize)]
pub struct Change {
    pub path: String,
    pub kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new: Option<Value>,
}

/// Compact record for the UI / console (values shortened).
#[derive(Debug, Clone, Serialize)]
pub struct ChangePreview {
    pub path: String,
    pub kind: Kind,
    pub old: Option<String>,
    pub new: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Counts {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

pub fn diff(old: &Value, new: &Value) -> Vec<Change> {
    let mut out = Vec::new();
    walk(old, new, &mut String::new(), &mut out);
    out
}

fn walk(old: &Value, new: &Value, path: &mut String, out: &mut Vec<Change>) {
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => {
            for (k, va) in a {
                with_seg(path, k, |p| match b.get(k) {
                    Some(vb) => walk(va, vb, p, out),
                    None => out.push(change(p, Kind::Removed, Some(va), None)),
                });
            }
            for (k, vb) in b {
                if !a.contains_key(k) {
                    with_seg(path, k, |p| out.push(change(p, Kind::Added, None, Some(vb))));
                }
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            // Small arrays of scalars (int vectors, two-bools, ...) read better as one change.
            let scalar = |v: &Vec<Value>| v.iter().all(|x| !x.is_object() && !x.is_array());
            if scalar(a) && scalar(b) && (a.len() <= 16 || b.len() <= 16) {
                if a != b {
                    out.push(change(path, Kind::Changed, Some(old), Some(new)));
                }
                return;
            }
            for i in 0..a.len().max(b.len()) {
                with_seg(path, &i.to_string(), |p| match (a.get(i), b.get(i)) {
                    (Some(x), Some(y)) => walk(x, y, p, out),
                    (Some(x), None) => out.push(change(p, Kind::Removed, Some(x), None)),
                    (None, Some(y)) => out.push(change(p, Kind::Added, None, Some(y))),
                    (None, None) => {}
                });
            }
        }
        _ => {
            if !same_scalar(old, new) {
                out.push(change(path, Kind::Changed, Some(old), Some(new)));
            }
        }
    }
}

/// Treat 1 and 1.0 as equal (numbers can round-trip differently).
fn same_scalar(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

fn with_seg(path: &mut String, seg: &str, f: impl FnOnce(&mut String)) {
    let len = path.len();
    if !path.is_empty() {
        path.push('.');
    }
    path.push_str(seg);
    f(path);
    path.truncate(len);
}

fn change(path: &str, kind: Kind, old: Option<&Value>, new: Option<&Value>) -> Change {
    Change {
        path: path.to_string(),
        kind,
        old: old.cloned(),
        new: new.cloned(),
    }
}

pub fn counts(changes: &[Change]) -> Counts {
    let mut c = Counts::default();
    for ch in changes {
        match ch.kind {
            Kind::Added => c.added += 1,
            Kind::Removed => c.removed += 1,
            Kind::Changed => c.changed += 1,
        }
    }
    c
}

pub fn preview(ch: &Change, max_len: usize, names: Option<&NameTable>) -> ChangePreview {
    ChangePreview {
        path: ch.path.clone(),
        kind: ch.kind,
        old: ch.old.as_ref().map(|v| short(v, max_len, names)),
        new: ch.new.as_ref().map(|v| short(v, max_len, names)),
    }
}

/// Integers that are hashed game strings get their name appended:
/// `954282113` -> `954282113(weald)`.
fn scalar(v: &Value, names: Option<&NameTable>) -> String {
    if let (Some(n), Some(t)) = (v.as_i64(), names) {
        if let Some(name) = i32::try_from(n).ok().and_then(|h| t.get(h)) {
            return format!("{n}({name})");
        }
    }
    v.to_string()
}

/// One-line rendering of a value, truncated to `max_len` characters.
pub fn short(v: &Value, max_len: usize, names: Option<&NameTable>) -> String {
    let s = match v {
        Value::Object(m) => format!("{{…{} keys}}", m.len()),
        Value::Array(a) if a.iter().any(|x| x.is_object() || x.is_array()) => {
            format!("[…{} items]", a.len())
        }
        Value::Array(a) => format!("[{}]", a.iter().map(|x| scalar(x, names)).collect::<Vec<_>>().join(",")),
        _ => scalar(v, names),
    };
    if s.chars().count() > max_len {
        let mut t: String = s.chars().take(max_len.saturating_sub(1)).collect();
        t.push('…');
        t
    } else {
        s
    }
}

/// Shorten long paths for display: the embedded hero-file wrapper
/// `hero_file_data.raw_data.base_root` becomes `~`.
pub fn compact_path(p: &str) -> String {
    p.replace(".hero_file_data.raw_data.base_root", ".~")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn basic() {
        let a = json!({"base_root": {"gold": 10, "heroes": {"1": {"m_Stress": 28.0}}, "gone": 1, "v": [1,2]}});
        let b = json!({"base_root": {"gold": 25, "heroes": {"1": {"m_Stress": 28}, "2": {}}, "v": [1,3]}});
        let d = diff(&a, &b);
        let paths: Vec<_> = d.iter().map(|c| (c.path.as_str(), c.kind)).collect();
        assert_eq!(
            paths,
            vec![
                ("base_root.gold", Kind::Changed),
                ("base_root.heroes.2", Kind::Added),
                ("base_root.gone", Kind::Removed),
                ("base_root.v", Kind::Changed),
            ]
        );
    }
}
