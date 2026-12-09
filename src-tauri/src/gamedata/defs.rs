//! JSON definitions: quirks, trinkets, buffs, resolve thresholds.

use std::collections::HashMap;
use std::path::Path;

use serde::Deserialize;
use serde::de::DeserializeOwned;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Quirk {
    pub id: String,
    pub is_positive: bool,
    pub is_disease: bool,
    pub classification: String,
    pub buffs: Vec<String>,
    pub curio_tag: String,
    pub show_explicit_buff_description: bool,
    pub show_flavor_description: bool,
}

impl Default for Quirk {
    fn default() -> Self {
        Quirk {
            id: String::new(),
            is_positive: false,
            is_disease: false,
            classification: String::new(),
            buffs: Vec::new(),
            curio_tag: String::new(),
            show_explicit_buff_description: true,
            show_flavor_description: false,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Trinket {
    pub id: String,
    pub buffs: Vec<String>,
    pub hero_class_requirements: Vec<String>,
    pub rarity: String,
    pub price: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RuleData {
    pub float: f64,
    pub string: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Buff {
    pub id: String,
    pub stat_type: String,
    pub stat_sub_type: String,
    pub amount: f64,
    pub rule_type: String,
    pub is_false_rule: bool,
    pub rule_data: RuleData,
}

#[derive(Deserialize)]
struct QuirkFile {
    quirks: Vec<Quirk>,
}
#[derive(Deserialize)]
struct TrinketFile {
    entries: Vec<Trinket>,
}
#[derive(Deserialize)]
struct BuffFile {
    buffs: Vec<Buff>,
}
#[derive(Deserialize)]
struct RosterVariables {
    resolve_level_thresholds: Vec<u32>,
}

fn read_json<T: DeserializeOwned>(p: &Path) -> Result<T, String> {
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let text = text.trim_start_matches('\u{feff}');
    serde_json::from_str(text).map_err(|e| format!("{}: {e}", p.display()))
}

pub fn load_quirks(root: &Path, warnings: &mut Vec<String>) -> HashMap<String, Quirk> {
    match read_json::<QuirkFile>(&root.join("shared/quirk/quirk_library.json")) {
        Ok(f) => f.quirks.into_iter().map(|q| (q.id.clone(), q)).collect(),
        Err(e) => {
            warnings.push(e);
            HashMap::new()
        }
    }
}

pub fn load_trinkets(root: &Path, warnings: &mut Vec<String>) -> HashMap<String, Trinket> {
    match read_json::<TrinketFile>(&root.join("trinkets/base.entries.trinkets.json")) {
        Ok(f) => f.entries.into_iter().map(|t| (t.id.clone(), t)).collect(),
        Err(e) => {
            warnings.push(e);
            HashMap::new()
        }
    }
}

pub fn load_buffs(root: &Path, warnings: &mut Vec<String>) -> HashMap<String, Buff> {
    let mut out = HashMap::new();
    let dir = root.join("shared/buffs");
    let Ok(rd) = std::fs::read_dir(&dir) else {
        warnings.push(format!("{} 폴더를 읽을 수 없습니다", dir.display()));
        return out;
    };
    let mut files: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".buffs.json"))
        .collect();
    files.sort();
    for f in files {
        match read_json::<BuffFile>(&f) {
            Ok(bf) => {
                for b in bf.buffs {
                    out.entry(b.id.clone()).or_insert(b);
                }
            }
            Err(e) => warnings.push(e),
        }
    }
    out
}

/// One row of `shared/rules.json` `darkness.range_table` (torchlight brackets).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct DarknessRange {
    pub lower: f64,
    pub upper: f64,
    /// Dodge points added to heroes
    pub player_def_increase: f64,
    /// Crit percentage points added to heroes
    pub player_crit_increase: f64,
    /// Accuracy points added to monsters
    pub monster_attack_increase: f64,
    /// Percent added to monster damage
    pub monster_damage_increase: f64,
    pub monster_crit_increase: f64,
    pub stress_damage_increase: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub darkness: Vec<DarknessRange>,
    /// Lower bound of each range is exclusive (torch 75 belongs to 50–75).
    pub darkness_lowest_excluded: bool,
    pub always_hit_cutoff: f64,
}

impl Rules {
    pub fn darkness_for(&self, torch: f64) -> Option<&DarknessRange> {
        self.darkness.iter().find(|r| {
            let above = if self.darkness_lowest_excluded { torch > r.lower } else { torch >= r.lower };
            above && torch <= r.upper
        })
    }
}

pub fn load_rules(root: &Path, warnings: &mut Vec<String>) -> Rules {
    let v: serde_json::Value = match read_json(&root.join("shared/rules.json")) {
        Ok(v) => v,
        Err(e) => {
            warnings.push(e);
            return Rules::default();
        }
    };
    let d = &v["darkness"];
    let darkness = d["range_table"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .map(|row| {
                    let mut r: DarknessRange = serde_json::from_value(row["value"].clone()).unwrap_or_default();
                    r.lower = row["range"]["lower"].as_f64().unwrap_or(f64::MIN);
                    r.upper = row["range"]["upper"].as_f64().unwrap_or(f64::MAX);
                    r
                })
                .collect()
        })
        .unwrap_or_default();
    Rules {
        darkness,
        darkness_lowest_excluded: d["lowest_excluded"].as_bool().unwrap_or(true),
        always_hit_cutoff: v["cutoffAlwaysHit"].as_f64().unwrap_or(0.95),
    }
}

/// Resolve XP needed for levels 0..=6.
pub fn load_resolve_thresholds(root: &Path, warnings: &mut Vec<String>) -> Vec<u32> {
    match read_json::<RosterVariables>(&root.join("campaign/roster/roster.variables.json")) {
        Ok(v) => v.resolve_level_thresholds,
        Err(e) => {
            warnings.push(e);
            vec![0, 2, 8, 14, 24, 36, 48]
        }
    }
}
