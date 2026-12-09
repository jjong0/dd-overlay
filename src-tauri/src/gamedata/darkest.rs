//! Parser for the game's `.darkest` text format:
//!
//! ```text
//! weapon: .name "crusader_weapon_0" .atk 0% .dmg 6 12 .crit 3% .spd 1
//! ```
//!
//! A record starts with an unquoted `key:` token; `.field` tokens start fields and
//! every following token up to the next field/record is a value. Records may span
//! lines, so the whole file is tokenized at once.

#[derive(Debug, Clone)]
pub struct Record {
    pub key: String,
    pub fields: Vec<(String, Vec<String>)>,
}

impl Record {
    pub fn get(&self, field: &str) -> Option<&[String]> {
        self.fields
            .iter()
            .find(|(f, _)| f == field)
            .map(|(_, v)| v.as_slice())
    }

    pub fn str(&self, field: &str) -> Option<&str> {
        self.get(field)?.first().map(String::as_str)
    }

    /// Numeric value `i` of a field. `"85%"` -> `0.85`, `"6"` -> `6.0`.
    pub fn num(&self, field: &str, i: usize) -> Option<f64> {
        parse_num(self.get(field)?.get(i)?)
    }
}

pub fn parse_num(s: &str) -> Option<f64> {
    match s.strip_suffix('%') {
        Some(p) => p.parse::<f64>().ok().map(|v| v / 100.0),
        None => s.parse::<f64>().ok(),
    }
}

#[derive(Debug)]
enum Tok {
    Quoted(String),
    Bare(String),
}

fn tokenize(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut s = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            out.push(Tok::Quoted(s));
        } else {
            let mut s = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                s.push(c);
                chars.next();
            }
            out.push(Tok::Bare(s));
        }
    }
    out
}

fn is_field(s: &str) -> bool {
    let mut it = s.chars();
    it.next() == Some('.') && it.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

pub fn parse(text: &str) -> Vec<Record> {
    let mut records: Vec<Record> = Vec::new();
    for tok in tokenize(text) {
        match tok {
            Tok::Bare(s) if s.len() > 1 && s.ends_with(':') && !s.starts_with('.') => {
                records.push(Record { key: s[..s.len() - 1].to_string(), fields: Vec::new() });
            }
            Tok::Bare(s) if is_field(&s) => {
                if let Some(r) = records.last_mut() {
                    r.fields.push((s[1..].to_string(), Vec::new()));
                }
            }
            Tok::Bare(s) | Tok::Quoted(s) => {
                if let Some((_, vals)) = records.last_mut().and_then(|r| r.fields.last_mut()) {
                    vals.push(s);
                }
            }
        }
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_records() {
        let r = parse(
            "resistances: .stun 40% .poison 30%\n\
             weapon: .name \"crusader_weapon_0\" .atk 0% .dmg 6 12 .crit 3% .spd 1\n\
             combat_skill: .id \"smite\" .level 0 .target  .is_crit_valid True  .effect \"Unholy Killer 1\"\n",
        );
        assert_eq!(r.len(), 3);
        assert_eq!(r[0].num("stun", 0), Some(0.4));
        assert_eq!(r[1].str("name"), Some("crusader_weapon_0"));
        assert_eq!(r[1].num("dmg", 1), Some(12.0));
        assert_eq!(r[2].get("target").map(|v| v.len()), Some(0));
        assert_eq!(r[2].str("effect"), Some("Unholy Killer 1"));
    }
}
