//! Reverse table for hashed strings (`hash = hash * 53 + byte`).
//!
//! Like the reference save editor, candidate names are harvested from the game
//! data: folder names plus every identifier-like token in .json/.darkest files.

use std::collections::HashMap;
use std::path::Path;

use crate::dson::name_hash;

#[derive(Debug, Default)]
pub struct NameTable {
    map: HashMap<i32, String>,
}

/// Folders scanned for identifier tokens.
const SCAN_DIRS: &[&str] = &[
    "campaign", "dungeons", "monsters", "heroes", "shared", "raid", "inventory", "loot", "scripts",
    "curios", "trinkets", "modes",
];

impl NameTable {
    pub fn get(&self, h: i32) -> Option<&str> {
        self.map.get(&h).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn offer(&mut self, name: &str) {
        // Short tokens produce small hashes that collide with ordinary integers.
        if name.len() >= 3 {
            self.map.entry(name_hash(name)).or_insert_with(|| name.to_string());
        }
    }

    pub fn build(root: &Path, extra: impl IntoIterator<Item = String>) -> Self {
        let mut t = NameTable::default();
        for n in extra {
            t.offer(&n);
        }
        for d in SCAN_DIRS {
            scan(&root.join(d), &mut t, 0);
        }
        t
    }
}

fn scan(dir: &Path, t: &mut NameTable, depth: usize) {
    if depth > 6 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if p.is_dir() {
            t.offer(name);
            scan(&p, t, depth + 1);
        } else if name.ends_with(".json") || name.ends_with(".darkest") {
            if let Ok(text) = std::fs::read_to_string(&p) {
                for tok in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                    if tok.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
                        t.offer(tok);
                    }
                }
            }
        }
    }
}
