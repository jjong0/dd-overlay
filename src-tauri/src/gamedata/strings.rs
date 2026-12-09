//! `localization/*.string_table.xml` reader. Each file holds every language:
//!
//! ```xml
//! <language id="koreana">
//!   <entry id="hero_class_name_crusader"><![CDATA[성전사]]></entry>
//! ```

use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Default)]
pub struct Strings {
    primary: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

impl Strings {
    /// Loads `primary` (e.g. "koreana") with `fallback` (e.g. "english").
    pub fn load(dir: &Path, primary: &str, fallback: &str) -> Result<Self, String> {
        let mut s = Strings::default();
        let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let mut files: Vec<_> = rd
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.to_string_lossy().ends_with(".string_table.xml"))
            .collect();
        files.sort();
        for f in files {
            let text = match std::fs::read_to_string(&f) {
                Ok(t) => t,
                Err(_) => continue,
            };
            parse_language(&text, primary, &mut s.primary);
            parse_language(&text, fallback, &mut s.fallback);
        }
        if s.primary.is_empty() && s.fallback.is_empty() {
            return Err(format!("{}: 문자열 테이블을 찾지 못했습니다", dir.display()));
        }
        Ok(s)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.primary
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.primary.len().max(self.fallback.len())
    }
}

fn parse_language(text: &str, lang: &str, out: &mut HashMap<String, String>) {
    let open = format!("<language id=\"{lang}\">");
    let mut rest = text;
    while let Some(start) = rest.find(&open) {
        let body_start = start + open.len();
        let body_end = rest[body_start..]
            .find("</language>")
            .map(|e| body_start + e)
            .unwrap_or(rest.len());
        parse_entries(&rest[body_start..body_end], out);
        rest = &rest[body_end..];
    }
}

fn parse_entries(body: &str, out: &mut HashMap<String, String>) {
    const OPEN: &str = "<entry id=\"";
    let mut rest = body;
    while let Some(p) = rest.find(OPEN) {
        rest = &rest[p + OPEN.len()..];
        let Some(q) = rest.find('"') else { break };
        let id = &rest[..q];
        rest = &rest[q..];
        let Some(gt) = rest.find('>') else { break };
        rest = &rest[gt + 1..];
        // Self-closing <entry id="x"/> has no value.
        if rest.trim_start().starts_with("<entry") || rest.starts_with("</") && !rest.starts_with("</entry>") {
            continue;
        }
        let value = if let Some(cdata) = rest.strip_prefix("<![CDATA[") {
            let Some(end) = cdata.find("]]>") else { break };
            let v = cdata[..end].to_string();
            rest = &cdata[end + 3..];
            v
        } else {
            let Some(end) = rest.find("</entry>") else { break };
            let v = unescape(&rest[..end]);
            rest = &rest[end..];
            v
        };
        if !value.is_empty() {
            out.insert(id.to_string(), value);
        }
    }
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Strips the game's inline markup: `{colour_start|x}`, `{colour_end}`, `{?string1}` …
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('{') {
        out.push_str(&rest[..p]);
        let tail = &rest[p..];
        let is_markup = tail.starts_with("{colour") || tail.starts_with("{?");
        match (is_markup, tail.find('}')) {
            (true, Some(e)) => rest = &tail[e + 1..],
            _ => {
                out.push('{');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.replace("\\n", " ").replace('\n', " ").trim().to_string()
}

/// Minimal printf for the formats the game uses: `%s %d %+d %-d %%` (and `%.Nf`).
pub enum Arg {
    Str(String),
    Num(f64),
}

pub fn printf(fmt: &str, args: &[Arg]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut chars = fmt.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&n) = chars.peek() {
            spec.push(n);
            chars.next();
            if n.is_ascii_alphabetic() || n == '%' {
                break;
            }
        }
        let conv = spec.chars().last().unwrap_or(' ');
        let flags = &spec[..spec.len().saturating_sub(conv.len_utf8())];
        match conv {
            '%' => out.push('%'),
            's' => match it.next() {
                Some(Arg::Str(s)) => out.push_str(s),
                Some(Arg::Num(n)) => out.push_str(&fmt_num(*n, false, None)),
                None => {}
            },
            'd' | 'i' | 'f' => {
                let n = match it.next() {
                    Some(Arg::Num(n)) => *n,
                    _ => 0.0,
                };
                let plus = flags.contains('+');
                let prec = if conv == 'f' {
                    flags.split('.').nth(1).and_then(|p| p.parse().ok()).or(Some(1))
                } else {
                    None
                };
                out.push_str(&fmt_num(n, plus, prec));
            }
            _ => {
                out.push('%');
                out.push_str(&spec);
            }
        }
    }
    out
}

fn fmt_num(n: f64, plus: bool, prec: Option<usize>) -> String {
    let body = match prec {
        Some(p) => format!("{n:.p$}"),
        None => format!("{}", n.round() as i64),
    };
    if plus && !body.starts_with('-') {
        format!("+{body}")
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printf_and_clean() {
        assert_eq!(printf("최대 체력 %+d%%", &[Arg::Num(10.0)]), "최대 체력 +10%");
        assert_eq!(printf("속도 %+d", &[Arg::Num(-2.0)]), "속도 -2");
        assert_eq!(
            clean("{?string1}%s (체력이 {?percent1}%d%%보다 낮을 때)"),
            "%s (체력이 %d%%보다 낮을 때)"
        );
        assert_eq!(clean("{colour_start|stun}기절{colour_end} 저항"), "기절 저항");
    }

    #[test]
    fn parses_entries() {
        let xml = r#"<root><language id="english"><entry id="a"><![CDATA[A]]></entry></language>
<language id="koreana"><entry id="a"><![CDATA[가]]></entry><entry id="b">x &amp; y</entry></language></root>"#;
        let mut m = HashMap::new();
        parse_language(xml, "koreana", &mut m);
        assert_eq!(m.get("a").map(String::as_str), Some("가"));
        assert_eq!(m.get("b").map(String::as_str), Some("x & y"));
    }
}
