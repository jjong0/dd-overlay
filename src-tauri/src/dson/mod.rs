//! Darkest Dungeon binary save ("DSON") -> JSON decoder.
//!
//! Ported from robojumper/DarkestDungeonSaveEditor (MIT): `docs/dson.md`,
//! `ddsavelib/src/file/bin.rs` and the Java `DsonFile`/`DsonField`.
//! Decode-only; output is a `serde_json::Value` in field order.

mod header;
mod types;

#[cfg(test)]
mod tests;

use std::collections::HashMap;

use serde_json::{Map, Number, Value};

use header::{FieldInfo, Header, MAGIC, ObjectInfo, read_f32, read_i32, read_u32};
pub use header::name_hash;
use types::{HardType, hardcoded_type};

#[derive(Debug)]
pub enum DsonError {
    NotDson,
    Eof(usize),
    Format(String),
    Json(serde_json::Error),
}

impl std::fmt::Display for DsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DsonError::NotDson => write!(f, "not a DSON file (bad magic)"),
            DsonError::Eof(o) => write!(f, "unexpected end of data at offset {o}"),
            DsonError::Format(s) => write!(f, "format error: {s}"),
            DsonError::Json(e) => write!(f, "plain JSON parse error: {e}"),
        }
    }
}

impl std::error::Error for DsonError {}

/// Key under which the game build is emitted (same as the reference editor).
pub const REVISION_KEY: &str = "__revision_dont_touch";

/// Decode a save file. Binary DSON is decoded; older plain-text JSON saves are
/// parsed as-is.
pub fn decode(bytes: &[u8]) -> Result<Value, DsonError> {
    if bytes.starts_with(&MAGIC) {
        return decode_bin(bytes);
    }
    let text = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if text.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') {
        return serde_json::from_slice(text).map_err(DsonError::Json);
    }
    Err(DsonError::NotDson)
}

/// One open object while walking the field list.
struct Frame {
    name: String,
    map: Map<String, Value>,
    remaining: u32,
}

fn decode_bin(buf: &[u8]) -> Result<Value, DsonError> {
    let h = Header::parse(buf)?;
    let objects = header::parse_objects(buf, &h)?;
    let fields = header::parse_fields(buf, &h)?;
    let data = &buf[h.data_offset as usize..(h.data_offset + h.data_size) as usize];

    // A field's extent ends where the next-larger field offset begins.
    let mut offsets: Vec<usize> = fields.iter().map(|f| f.offset as usize).collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut extent_end: HashMap<usize, usize> = HashMap::with_capacity(offsets.len());
    for w in offsets.windows(2) {
        extent_end.insert(w[0], w[1]);
    }
    if let Some(&last) = offsets.last() {
        extent_end.insert(last, data.len());
    }

    let mut root = Map::new();
    root.insert(REVISION_KEY.to_string(), Value::from(h.revision));

    let mut stack: Vec<Frame> = Vec::new();
    for (idx, field) in fields.iter().enumerate() {
        let name = read_name(data, field)?;
        if name_hash(&name) != field.name_hash {
            return Err(DsonError::Format(format!(
                "field #{idx} '{name}': name hash mismatch"
            )));
        }

        // This field is a child of the current top frame.
        match stack.last_mut() {
            Some(top) => {
                if top.remaining == 0 {
                    return Err(DsonError::Format(format!(
                        "object '{}' has more children than declared",
                        top.name
                    )));
                }
                top.remaining -= 1;
            }
            None if !field.is_object() => {
                return Err(DsonError::Format(format!(
                    "top-level field '{name}' is not an object"
                )));
            }
            None => {}
        }

        if let Some(obj_idx) = field.object_index() {
            let obj: &ObjectInfo = objects.get(obj_idx).ok_or_else(|| {
                DsonError::Format(format!("field '{name}': bad object index {obj_idx}"))
            })?;
            if obj.field as usize != idx {
                return Err(DsonError::Format(format!(
                    "object #{obj_idx} points to field #{} but is referenced by field #{idx}",
                    obj.field
                )));
            }
            stack.push(Frame {
                name,
                map: Map::new(),
                remaining: obj.num_direct_children,
            });
        } else {
            let start = field.offset as usize + field.name_length();
            let end = *extent_end.get(&(field.offset as usize)).unwrap();
            if end <= start || end > data.len() {
                return Err(DsonError::Format(format!(
                    "field '{name}': empty or out-of-range data ({start}..{end})"
                )));
            }
            let parents: Vec<&str> = stack.iter().map(|f| f.name.as_str()).collect();
            let value = decode_value(data, start, end, &parents, &name);
            let top = stack.last_mut().unwrap();
            insert_unique(&mut top.map, name, value);
        }

        // Close every object that has received all of its children.
        while stack.last().is_some_and(|f| f.remaining == 0) {
            let done = stack.pop().unwrap();
            let target = match stack.last_mut() {
                Some(parent) => &mut parent.map,
                None => &mut root,
            };
            insert_unique(target, done.name, Value::Object(done.map));
        }
    }

    if let Some(open) = stack.last() {
        return Err(DsonError::Format(format!(
            "object '{}' is missing {} children",
            open.name, open.remaining
        )));
    }
    Ok(Value::Object(root))
}

fn read_name(data: &[u8], field: &FieldInfo) -> Result<String, DsonError> {
    let off = field.offset as usize;
    let len = field.name_length();
    if len == 0 {
        return Err(DsonError::Format(format!("zero-length name at {off}")));
    }
    let raw = data.get(off..off + len).ok_or(DsonError::Eof(off))?;
    let (last, body) = raw.split_last().unwrap();
    if *last != 0 || body.contains(&0) {
        return Err(DsonError::Format(format!("malformed name at {off}")));
    }
    String::from_utf8(body.to_vec())
        .map_err(|_| DsonError::Format(format!("name at {off} is not UTF-8")))
}

/// Some files contain duplicate keys inside one object. Instead of dropping them
/// (as the reference editor does), keep them as `key#2`, `key#3`, ...
fn insert_unique(map: &mut Map<String, Value>, key: String, value: Value) {
    if !map.contains_key(&key) {
        map.insert(key, value);
        return;
    }
    let mut n = 2;
    loop {
        let k = format!("{key}#{n}");
        if !map.contains_key(&k) {
            map.insert(k, value);
            return;
        }
        n += 1;
    }
}

/// Decode a primitive field. Never fails: undecodable data is emitted as a
/// marker string with the raw bytes in hex so the rest of the file survives.
fn decode_value(data: &[u8], start: usize, end: usize, parents: &[&str], name: &str) -> Value {
    match try_decode_value(data, start, end, parents, name) {
        Some(v) => v,
        None => Value::String(format!("__undecoded_hex:{}", hex(&data[start..end]))),
    }
}

fn try_decode_value(
    data: &[u8],
    start: usize,
    end: usize,
    parents: &[&str],
    name: &str,
) -> Option<Value> {
    let len = end - start;
    let align = (4 - start % 4) % 4;
    let a = start + align; // aligned data start
    let alen = len.checked_sub(align); // aligned length

    // Embedded save files
    if name == "raw_data" || name == "static_save" {
        return decode_embedded(data, a, alen?);
    }

    if let Some(t) = hardcoded_type(parents, name) {
        return match t {
            HardType::Char => {
                let b = data[start];
                b.is_ascii().then(|| Value::String((b as char).to_string()))
            }
            HardType::Float => (alen? == 4).then(|| float(read_f32(data, a).ok()?))?,
            HardType::TwoInt => (alen? == 8).then(|| {
                Some(Value::Array(vec![
                    Value::from(read_i32(data, a).ok()?),
                    Value::from(read_i32(data, a + 4).ok()?),
                ]))
            })?,
            HardType::TwoBool => (alen? == 8).then(|| {
                Some(Value::Array(vec![
                    Value::Bool(read_i32(data, a).ok()? != 0),
                    Value::Bool(read_i32(data, a + 4).ok()? != 0),
                ]))
            })?,
            HardType::IntVector => {
                let n = read_u32(data, a).ok()? as usize;
                if alen? != 4 + n * 4 {
                    return None;
                }
                let v = (0..n)
                    .map(|i| read_i32(data, a + 4 + i * 4).map(Value::from))
                    .collect::<Result<Vec<_>, _>>()
                    .ok()?;
                Some(Value::Array(v))
            }
            HardType::StringVector => {
                let n = read_u32(data, a).ok()? as usize;
                let mut pos = a + 4;
                let mut v = Vec::with_capacity(n.min(4096));
                for i in 0..n {
                    if i > 0 {
                        pos = (pos + 3) & !3; // each element is 4-byte aligned relative to the data block
                    }
                    let slen = read_u32(data, pos).ok()? as usize;
                    let s = data.get(pos + 4..pos + 4 + slen)?;
                    v.push(Value::String(c_string(s)?));
                    pos += 4 + slen;
                }
                (pos <= end).then_some(Value::Array(v))
            }
            HardType::FloatArray => {
                let alen = alen?;
                if alen % 4 != 0 {
                    return None;
                }
                let v = (0..alen / 4)
                    .map(|i| read_f32(data, a + i * 4).ok().and_then(float))
                    .collect::<Option<Vec<_>>>()?;
                Some(Value::Array(v))
            }
        };
    }

    // Heuristic inference by size
    if len == 1 {
        return Some(Value::Bool(data[start] != 0));
    }
    let alen = alen?;
    match alen {
        4 => Some(Value::from(read_i32(data, a).ok()?)),
        5.. => {
            let slen = read_u32(data, a).ok()? as usize;
            if slen + 4 != alen {
                return None;
            }
            let s = &data[a + 4..a + 4 + slen];
            // Some strings are actually embedded files.
            if s.starts_with(&MAGIC) {
                if let Some(v) = decode_embedded(data, a, alen) {
                    return Some(v);
                }
            }
            Some(Value::String(c_string(s)?))
        }
        _ => None,
    }
}

fn decode_embedded(data: &[u8], a: usize, alen: usize) -> Option<Value> {
    let flen = read_u32(data, a).ok()? as usize;
    if flen + 4 != alen {
        return None;
    }
    let inner = data.get(a + 4..a + 4 + flen)?;
    match decode_bin(inner) {
        Ok(v) => Some(v),
        Err(e) => Some(Value::String(format!("__embedded_decode_error:{e}"))),
    }
}

/// A length-prefixed string's bytes include the trailing NUL.
fn c_string(bytes: &[u8]) -> Option<String> {
    let body = match bytes.iter().position(|&b| b == 0) {
        Some(p) => &bytes[..p],
        None => bytes,
    };
    Some(String::from_utf8_lossy(body).into_owned())
}

/// f32 -> JSON number using the shortest round-trip representation
/// (so 0.1f32 prints as 0.1, not 0.10000000149011612).
fn float(f: f32) -> Option<Value> {
    if f.is_finite() {
        let d: f64 = f.to_string().parse().ok()?;
        Number::from_f64(d).map(Value::Number)
    } else {
        Some(Value::String(f.to_string()))
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
