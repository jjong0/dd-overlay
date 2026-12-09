//! Monster definitions from `monsters/<base>/<class>/<class>.info.darkest`.

use std::collections::HashMap;
use std::path::Path;

use super::darkest;

#[derive(Debug, Clone, Default)]
pub struct MonsterSkill {
    pub id: String,
    /// "melee" | "ranged" | ""
    pub kind: String,
    pub atk: Option<f64>,
    pub dmg: Option<(f64, f64)>,
    pub crit: f64,
    pub crit_valid: bool,
    pub effects: Vec<String>,
    pub launch: String,
    pub target: String,
}

#[derive(Debug, Clone)]
pub struct Monster {
    pub hp: f64,
    /// Ranks occupied (1 or 2)
    pub size: u32,
    /// "man", "unholy", "beast", "eldritch" … (a monster can have several)
    pub types: Vec<String>,
    /// Fraction (0.125 = 12.5 dodge)
    pub def: f64,
    /// Fraction (0.25 = 25%)
    pub prot: f64,
    pub spd: f64,
    /// stun / poison / bleed / debuff / move … as fractions (2.0 = immune)
    pub resist: HashMap<String, f64>,
    pub skills: Vec<MonsterSkill>,
    pub turns_per_round: u32,
    /// Monster class it leaves behind on death (e.g. "corpse_A")
    pub corpse_class: Option<String>,
}

pub fn load(dir: &Path) -> HashMap<String, Monster> {
    let mut out = HashMap::new();
    let Ok(bases) = std::fs::read_dir(dir) else { return out };
    for base in bases.flatten() {
        let Ok(classes) = std::fs::read_dir(base.path()) else { continue };
        for class in classes.flatten() {
            let p = class.path();
            let Some(id) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
            let Ok(text) = std::fs::read_to_string(p.join(format!("{id}.info.darkest"))) else { continue };
            if let Some(m) = parse(&text) {
                out.insert(id, m);
            }
        }
    }
    out
}

fn parse(text: &str) -> Option<Monster> {
    let recs = darkest::parse(text);
    let get = |key: &str| recs.iter().find(|r| r.key == key);
    let stats = get("stats")?;
    let mut resist = HashMap::new();
    for (k, v) in &stats.fields {
        if let Some(r) = k.strip_suffix("_resist") {
            if let Some(n) = v.first().and_then(|s| darkest::parse_num(s)) {
                resist.insert(r.to_string(), n);
            }
        }
    }
    let skills = recs
        .iter()
        .filter(|r| r.key == "skill")
        .map(|r| MonsterSkill {
            id: r.str("id").unwrap_or_default().to_string(),
            kind: r.str("type").unwrap_or_default().to_string(),
            atk: r.num("atk", 0),
            dmg: match (r.num("dmg", 0), r.num("dmg", 1)) {
                (Some(a), Some(b)) => Some((a, b)),
                _ => None,
            },
            crit: r.num("crit", 0).unwrap_or(0.0),
            crit_valid: r.str("is_crit_valid").is_none_or(|v| v.eq_ignore_ascii_case("true")),
            effects: r.get("effect").map(|v| v.to_vec()).unwrap_or_default(),
            launch: r.str("launch").unwrap_or_default().to_string(),
            target: r.get("target").and_then(|v| v.first()).cloned().unwrap_or_default(),
        })
        .collect();
    Some(Monster {
        hp: stats.num("hp", 0).unwrap_or(0.0),
        size: get("display").and_then(|r| r.num("size", 0)).unwrap_or(1.0) as u32,
        types: recs
            .iter()
            .filter(|r| r.key == "enemy_type")
            .filter_map(|r| r.str("id").map(str::to_string))
            .collect(),
        def: stats.num("def", 0).unwrap_or(0.0),
        prot: stats.num("prot", 0).unwrap_or(0.0),
        spd: stats.num("spd", 0).unwrap_or(0.0),
        resist,
        skills,
        turns_per_round: get("initiative").and_then(|r| r.num("number_of_turns_per_round", 0)).unwrap_or(1.0) as u32,
        corpse_class: get("death_class")
            .and_then(|r| r.str("monster_class_id"))
            .filter(|s| !s.is_empty())
            .map(str::to_string),
    })
}
