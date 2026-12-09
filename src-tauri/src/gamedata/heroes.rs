//! Hero class definitions from `heroes/<class>/<class>.info.darkest`.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use super::darkest;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Weapon {
    pub name: String,
    pub atk: f64,
    pub dmg_low: f64,
    pub dmg_high: f64,
    pub crit: f64,
    pub spd: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Armour {
    pub name: String,
    pub def: f64,
    pub prot: f64,
    pub hp: f64,
    pub spd: f64,
}

/// One level of a combat skill (`combat_skill: .id "smite" .level 0 …`).
#[derive(Debug, Clone, Default)]
pub struct SkillLevel {
    pub level: i64,
    /// "melee" | "ranged" | "" (heals/buffs often have no type)
    pub kind: String,
    pub atk: Option<f64>,
    pub dmg: Option<f64>,
    pub crit: Option<f64>,
    pub heal: Option<(f64, f64)>,
    /// Ranks the hero can use it from, e.g. "21" -> ranks 1 and 2
    pub launch: String,
    /// Target string: "12" enemy ranks, "~12" all of them, "@1234" allies, "" self
    pub target: String,
    /// Effect names (see gamedata::effects)
    pub effects: Vec<String>,
    pub crit_valid: bool,
}

#[derive(Debug, Clone)]
pub struct HeroClass {
    #[allow(dead_code)]
    pub id: String,
    /// (resistance id, fraction) in file order, e.g. ("stun", 0.4)
    pub resistances: Vec<(String, f64)>,
    pub weapons: Vec<Weapon>,
    pub armours: Vec<Armour>,
    /// Unique combat skill ids in file order.
    #[allow(dead_code)]
    pub combat_skills: Vec<String>,
    /// Skill id -> levels (index = level)
    pub skills: HashMap<String, Vec<SkillLevel>>,
}

impl HeroClass {
    pub fn skill(&self, id: &str, level: i64) -> Option<&SkillLevel> {
        let levels = self.skills.get(id)?;
        levels.iter().find(|l| l.level == level).or_else(|| levels.last())
    }
}

/// Loads every `heroes/<dir>/<dir>.info.darkest`.
pub fn load(heroes_dir: &Path, warnings: &mut Vec<String>) -> HashMap<String, HeroClass> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(heroes_dir) else {
        warnings.push(format!("{} 폴더를 읽을 수 없습니다", heroes_dir.display()));
        return out;
    };
    for entry in rd.flatten() {
        let dir = entry.path();
        let Some(id) = dir.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        let info = dir.join(format!("{id}.info.darkest"));
        let Ok(text) = std::fs::read_to_string(&info) else { continue };
        out.insert(id.clone(), parse_class(&id, &text));
    }
    out
}

fn parse_class(id: &str, text: &str) -> HeroClass {
    let mut c = HeroClass {
        id: id.to_string(),
        resistances: Vec::new(),
        weapons: Vec::new(),
        armours: Vec::new(),
        combat_skills: Vec::new(),
        skills: HashMap::new(),
    };
    for r in darkest::parse(text) {
        match r.key.as_str() {
            "resistances" => {
                for (k, v) in &r.fields {
                    if let Some(n) = v.first().and_then(|s| darkest::parse_num(s)) {
                        c.resistances.push((k.clone(), n));
                    }
                }
            }
            "weapon" => c.weapons.push(Weapon {
                name: r.str("name").unwrap_or_default().to_string(),
                atk: r.num("atk", 0).unwrap_or(0.0),
                dmg_low: r.num("dmg", 0).unwrap_or(0.0),
                dmg_high: r.num("dmg", 1).unwrap_or(0.0),
                crit: r.num("crit", 0).unwrap_or(0.0),
                spd: r.num("spd", 0).unwrap_or(0.0),
            }),
            "armour" => c.armours.push(Armour {
                name: r.str("name").unwrap_or_default().to_string(),
                def: r.num("def", 0).unwrap_or(0.0),
                prot: r.num("prot", 0).unwrap_or(0.0),
                hp: r.num("hp", 0).unwrap_or(0.0),
                spd: r.num("spd", 0).unwrap_or(0.0),
            }),
            "combat_skill" => {
                if let Some(sid) = r.str("id") {
                    if !c.combat_skills.iter().any(|s| s == sid) {
                        c.combat_skills.push(sid.to_string());
                    }
                    let lvl = SkillLevel {
                        level: r.num("level", 0).unwrap_or(0.0) as i64,
                        kind: r.str("type").unwrap_or_default().to_string(),
                        atk: r.num("atk", 0),
                        dmg: r.num("dmg", 0),
                        crit: r.num("crit", 0),
                        heal: match (r.num("heal", 0), r.num("heal", 1)) {
                            (Some(a), Some(b)) => Some((a, b)),
                            _ => None,
                        },
                        launch: r.str("launch").unwrap_or_default().to_string(),
                        target: r.get("target").and_then(|v| v.first()).cloned().unwrap_or_default(),
                        effects: r.get("effect").map(|v| v.to_vec()).unwrap_or_default(),
                        crit_valid: r.str("is_crit_valid").is_none_or(|v| v.eq_ignore_ascii_case("true")),
                    };
                    c.skills.entry(sid.to_string()).or_default().push(lvl);
                }
            }
            _ => {}
        }
    }
    c
}
