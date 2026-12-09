//! Curio definitions from `curios/curio_type_library.csv` (a spreadsheet export)
//! and `curios/curio_props.csv` (map prop -> curio type).
//!
//! Block layout per curio:
//! ```text
//! ,21,Alchemy Table,,Mixed
//! ,,ID STRING,,RESULT TYPES,WEIGHT,% CHANCE,RESULT 1,R1 WEIGHT,R1 %,RESULT 2,…
//! ,,alchemy_table,,Nothing,1,25.00%,…            <- 8 result rows (Nothing, Loot,
//! ,,REGION FOUND,,Loot,…                             Quirk, Effect, Purge, Scouting,
//! ,,Ruins,,Quirk,…                                   Teleport, Disease)
//! …
//! ,,Item Interactions,,ITEM,RESULT TYPE,,RESULT 1,R1 WEIGHT,R1 %,…
//! ,,,,holy_water,Purge,,…
//! ```

use std::collections::HashMap;
use std::path::Path;

use crate::dson::name_hash;

#[derive(Debug, Clone)]
pub struct Outcome {
    /// "Nothing" | "Loot" | "Quirk" | "Effect" | "Purge" | "Scouting" | "Teleport" | "Disease" | "Summon" …
    pub kind: String,
    /// Probability 0–1
    pub chance: f64,
    /// Sub results with their share (e.g. ("positive", 0.67), ("Stress 2", 1.0))
    pub sub: Vec<(String, f64)>,
}

#[derive(Debug, Clone)]
pub struct ItemUse {
    pub item: String,
    pub outcomes: Vec<Outcome>,
}

#[derive(Debug, Clone)]
pub struct Curio {
    pub id: String,
    /// "crypts", "weald", "all" …
    pub region: String,
    /// "Good" | "Mixed" | "Bad" (designer's label)
    pub label: String,
    pub outcomes: Vec<Outcome>,
    pub items: Vec<ItemUse>,
}

#[derive(Debug, Default)]
pub struct CurioData {
    pub curios: HashMap<String, Curio>,
    /// Hash of a map prop name -> curio type id
    pub props: HashMap<i32, String>,
    /// Hash of a map prop name -> UI string name (used for the title key)
    pub prop_ui: HashMap<i32, String>,
}

fn pct(s: &str) -> Option<f64> {
    s.trim().strip_suffix('%')?.trim().parse::<f64>().ok().map(|v| v / 100.0)
}

fn col<'a>(row: &[&'a str], i: usize) -> &'a str {
    row.get(i).map(|s| s.trim()).unwrap_or("")
}

/// Sub results in columns (7,9), (10,12), (13,15): name and percentage.
fn subs(row: &[&str]) -> Vec<(String, f64)> {
    [(7, 9), (10, 12), (13, 15)]
        .iter()
        .filter_map(|&(n, p)| {
            let name = col(row, n);
            if name.is_empty() || name == "N/A" {
                return None;
            }
            Some((name.to_string(), pct(col(row, p)).unwrap_or(1.0)))
        })
        .collect()
}

pub fn parse_library(text: &str) -> HashMap<String, Curio> {
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split(',').collect()).collect();
    let mut out = HashMap::new();
    let mut i = 0;
    while i < rows.len() {
        let r = &rows[i];
        let is_header = !col(r, 1).is_empty() && col(r, 1).chars().all(|c| c.is_ascii_digit());
        if !is_header {
            i += 1;
            continue;
        }
        let label = col(r, 4).to_string();
        // Find the "ID STRING" row, then the 8 result rows below it.
        let mut j = i + 1;
        while j < rows.len() && col(&rows[j], 2) != "ID STRING" {
            j += 1;
        }
        let id = rows.get(j + 1).map(|r| col(r, 2).to_string()).unwrap_or_default();
        let mut curio = Curio { id: id.clone(), region: String::new(), label, outcomes: Vec::new(), items: Vec::new() };
        let mut k = j + 1;
        let mut in_items = false;
        while k < rows.len() {
            let row = &rows[k];
            let c1 = col(row, 1);
            if !c1.is_empty() && c1.chars().all(|c| c.is_ascii_digit()) {
                break; // next curio
            }
            if col(row, 2) == "REGION FOUND" {
                if let Some(next) = rows.get(k + 1) {
                    curio.region = region_id(col(next, 2));
                }
            }
            if col(row, 2) == "Item Interactions" {
                in_items = true;
                k += 1;
                continue;
            }
            if in_items {
                let item = col(row, 4);
                if !item.is_empty() && item != "ITEM" {
                    let kind = col(row, 5).to_string();
                    curio.items.push(ItemUse { item: item.to_string(), outcomes: vec![Outcome { kind, chance: 1.0, sub: subs(row) }] });
                }
            } else if let Some(chance) = pct(col(row, 6)) {
                let kind = col(row, 4).to_string();
                if !kind.is_empty() && chance > 0.0 {
                    curio.outcomes.push(Outcome { kind, chance, sub: subs(row) });
                }
            }
            k += 1;
        }
        if !id.is_empty() {
            out.insert(id, curio);
        }
        i = k;
    }
    out
}

fn region_id(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "ruins" => "crypts".into(),
        "darkest dungeon" => "darkestdungeon".into(),
        other => other.to_string(),
    }
}

pub fn load(root: &Path) -> CurioData {
    let mut d = CurioData::default();
    if let Ok(text) = std::fs::read_to_string(root.join("curios/curio_type_library.csv")) {
        d.curios = parse_library(&text);
    }
    if let Ok(text) = std::fs::read_to_string(root.join("curios/curio_props.csv")) {
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split(',').collect();
            let (Some(prop), Some(kind)) = (cols.first().map(|s| s.trim()), cols.get(2).map(|s| s.trim())) else { continue };
            if !prop.is_empty() && !kind.is_empty() {
                d.props.insert(name_hash(prop), kind.to_string());
                if let Some(ui) = cols.get(3).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    d.prop_ui.insert(name_hash(prop), ui.to_string());
                }
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_block() {
        let csv = "\
,21,Alchemy Table,,Mixed
,,ID STRING,,RESULT TYPES,WEIGHT,% CHANCE,RESULT 1,R1 WEIGHT,R1 %,RESULT 2,R2 WEIGHT,R2 %,RESULT 3,R3 WEIGHT,R3 %
,,alchemy_table,,Nothing,1,25.00%,N/A,N/A,N/A
,,REGION FOUND,,Loot,1,25.00%,A,2,<- # Draws
,,Ruins,,Quirk,1,25.00%,positive,2,66.67%,negative,1,33.33%
,,FULL CURIO?,,Effect,1,25.00%,Blight 1,1,100.00%
,,Yes,,Purge
,,,,,
,,Item Interactions,,ITEM,RESULT TYPE,,RESULT 1,R1 WEIGHT,R1 %
,,,,medicinal_herbs,Loot,,A,2,<- # Draws
,22,Next,,Good
";
        let m = parse_library(csv);
        let c = &m["alchemy_table"];
        assert_eq!(c.region, "crypts");
        assert_eq!(c.outcomes.len(), 4);
        assert_eq!(c.outcomes[2].sub[1].0, "negative");
        assert!((c.outcomes[2].sub[1].1 - 0.3333).abs() < 1e-9);
        assert_eq!(c.items[0].item, "medicinal_herbs");
        assert_eq!(c.items[0].outcomes[0].kind, "Loot");
    }
}
