//! Heroes from `persist.roster.json` (each hero is an embedded save under
//! `heroes.<id>.hero_file_data.raw_data.base_root`).

use serde::Serialize;
use serde_json::Value;

use super::{Named, b, entries, f, i, s};
use crate::gamedata::GameData;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Quirk {
    pub id: String,
    pub name: String,
    pub positive: bool,
    pub disease: bool,
    pub locked: bool,
    /// Rendered buff texts (deduplicated); falls back to the flavor description.
    pub effects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub level: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Trinket {
    pub id: String,
    pub name: String,
    pub rarity: Named,
    pub effects: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Resistance {
    pub id: String,
    pub name: String,
    /// Fraction (0.4 = 40%)
    pub value: f64,
}

/// Stats from class definition + weapon/armour rank only
/// (trinkets, quirks, buffs and level bonuses are NOT applied).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BaseStats {
    pub max_hp: f64,
    pub dodge: f64,
    pub prot: f64,
    pub speed: f64,
    pub crit: f64,
    pub dmg_low: f64,
    pub dmg_high: f64,
    pub weapon: Named,
    pub armour: Named,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Hero {
    /// Roster key (stable across saves)
    pub id: String,
    pub name: String,
    pub class: Named,
    pub level: usize,
    pub resolve_xp: i64,
    /// XP needed for the next level (None at max level)
    pub next_level_xp: Option<u32>,
    pub stress: f64,
    pub hp: f64,
    pub weapon_rank: i64,
    pub armour_rank: i64,
    pub stats: Option<BaseStats>,
    pub affliction: Option<Named>,
    pub virtue: Option<Named>,
    /// Town building the hero is busy in (abbey, tavern, sanitarium …)
    pub building: Option<Named>,
    pub quirks: Vec<Quirk>,
    pub diseases: Vec<Quirk>,
    pub combat_skills: Vec<Skill>,
    pub camping_skills: Vec<Skill>,
    pub trinkets: Vec<Trinket>,
    pub resistances: Vec<Resistance>,
    pub kills: i64,
    pub deaths_door_visited: bool,
    /// Runtime buffs from `actor.buff_group` (numeric codes, see sim::runtime_*).
    pub active_buffs: Vec<ActiveBuff>,
    /// Computed after the whole state is known (needs raid context).
    pub final_stats: Option<crate::sim::FinalStats>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveBuff {
    pub stat_type: i64,
    pub stat_sub_type: String,
    pub amount: f64,
    /// Remaining turns; -1 = permanent while active
    pub duration: i64,
    pub rule: i64,
    pub is_false_rule: bool,
    pub rule_data_number: f64,
    pub rule_data_string: String,
    pub id: String,
}

pub fn build(root: &Value, gd: Option<&GameData>, warnings: &mut Vec<String>) -> Vec<Hero> {
    let mut out = Vec::new();
    for (id, h) in entries(&root["heroes"]) {
        let base = &h["hero_file_data"]["raw_data"]["base_root"];
        if !base.is_object() {
            warnings.push(format!("영웅 {id}: 내장 세이브를 읽을 수 없습니다"));
            continue;
        }
        // Dead heroes stay in the save with roster.status 3 and HP -1.
        if is_dead(base) {
            continue;
        }
        out.push(build_hero(id, base, gd));
    }
    // Sort by numeric roster id (recruit order).
    out.sort_by_key(|h| h.id.parse::<i64>().unwrap_or(i64::MAX));
    out
}

/// `roster.status`: 0 = in town, 1 = on an expedition, 2 = in a town building, 3 = dead.
pub const STATUS_DEAD: i64 = 3;

pub fn is_dead(base: &Value) -> bool {
    i(base, "roster.status") == STATUS_DEAD || f(&base["actor"], "current_hp") < 0.0
}

/// Names of heroes that are dead in this roster save (still listed by the game).
pub fn dead_ids(root: &Value) -> Vec<String> {
    entries(&root["heroes"])
        .filter(|(_, h)| is_dead(&h["hero_file_data"]["raw_data"]["base_root"]))
        .map(|(id, _)| id.clone())
        .collect()
}

fn dedup(v: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in v {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

pub fn build_hero(id: &str, h: &Value, gd: Option<&GameData>) -> Hero {
    let class_id = s(h, "heroClass");
    let actor = &h["actor"];
    let resolve_xp = i(h, "resolveXp");
    let thresholds: &[u32] = gd.map(|g| g.resolve_thresholds.as_slice()).unwrap_or(&[0, 2, 8, 14, 24, 36, 48]);
    let level = thresholds.iter().filter(|&&t| resolve_xp >= t as i64).count().saturating_sub(1);
    let next_level_xp = thresholds.get(level + 1).copied();
    let weapon_rank = i(h, "weapon_rank");
    let armour_rank = i(h, "armour_rank");

    let class_def = gd.and_then(|g| g.heroes.get(class_id));
    let stats = class_def.and_then(|c| {
        let w = c.weapons.get(weapon_rank as usize)?;
        let a = c.armours.get(armour_rank as usize)?;
        Some(BaseStats {
            max_hp: a.hp,
            dodge: a.def,
            prot: a.prot,
            speed: w.spd + a.spd,
            crit: w.crit,
            dmg_low: w.dmg_low,
            dmg_high: w.dmg_high,
            weapon: Named::new(&w.name, gd.and_then(|g| g.equipment_name(&w.name))),
            armour: Named::new(&a.name, gd.and_then(|g| g.equipment_name(&a.name))),
        })
    });
    let resistances = class_def
        .map(|c| {
            c.resistances
                .iter()
                .map(|(rid, v)| Resistance {
                    id: rid.clone(),
                    name: gd.and_then(|g| g.resistance_name(rid)).unwrap_or_else(|| rid.clone()),
                    value: *v,
                })
                .collect()
        })
        .unwrap_or_default();

    let mut quirks = Vec::new();
    let mut diseases = Vec::new();
    for (qid, q) in entries(&h["quirks"]) {
        let def = gd.and_then(|g| g.quirks.get(qid.as_str()));
        let mut effects: Vec<String> = def
            .map(|d| d.buffs.iter().map(|bid| gd.unwrap().describe_buff(bid)).collect())
            .unwrap_or_default();
        if effects.is_empty() {
            if let Some(desc) = gd.and_then(|g| g.quirk_description(qid)) {
                effects.push(desc);
            }
        }
        let quirk = Quirk {
            id: qid.clone(),
            name: gd.and_then(|g| g.quirk_name(qid)).unwrap_or_else(|| qid.clone()),
            positive: def.is_some_and(|d| d.is_positive),
            disease: def.is_some_and(|d| d.is_disease),
            locked: b(q, "is_locked"),
            effects: dedup(effects),
        };
        if quirk.disease {
            diseases.push(quirk);
        } else {
            quirks.push(quirk);
        }
    }
    // Positive first, then negative (game order within each group).
    quirks.sort_by_key(|q| !q.positive);

    let skills = &h["skills"];
    let combat_skills = entries(&skills["selected_combat_skills"])
        .map(|(sid, lvl)| Skill {
            id: sid.clone(),
            name: gd.and_then(|g| g.combat_skill_name(class_id, sid)).unwrap_or_else(|| sid.clone()),
            level: lvl.as_i64().unwrap_or(0),
        })
        .collect();
    let camping_skills = entries(&skills["selected_camping_skills"])
        .map(|(sid, lvl)| Skill {
            id: sid.clone(),
            name: gd.and_then(|g| g.camping_skill_name(sid)).unwrap_or_else(|| sid.clone()),
            level: lvl.as_i64().unwrap_or(0),
        })
        .collect();

    let trinkets = entries(&h["trinkets"]["items"])
        .filter_map(|(_, t)| {
            let tid = s(t, "id");
            if tid.is_empty() {
                return None;
            }
            let def = gd.and_then(|g| g.trinkets.get(tid));
            let rarity = def.map(|d| d.rarity.as_str()).unwrap_or("");
            Some(Trinket {
                id: tid.to_string(),
                name: gd.and_then(|g| g.trinket_name(tid)).unwrap_or_else(|| tid.to_string()),
                rarity: Named::new(rarity, gd.and_then(|g| g.trinket_rarity_name(rarity))),
                effects: dedup(
                    def.map(|d| d.buffs.iter().map(|bid| gd.unwrap().describe_buff(bid)).collect())
                        .unwrap_or_default(),
                ),
            })
        })
        .collect();

    let named_opt = |v: &str, f: &dyn Fn(&GameData, &str) -> Option<String>| {
        (!v.is_empty()).then(|| Named::new(v, gd.and_then(|g| f(g, v))))
    };

    Hero {
        id: id.to_string(),
        name: s(actor, "name").to_string(),
        class: Named::new(class_id, gd.and_then(|g| g.class_name(class_id))),
        level,
        resolve_xp,
        next_level_xp,
        stress: f(h, "m_Stress"),
        hp: f(actor, "current_hp"),
        weapon_rank,
        armour_rank,
        stats,
        affliction: named_opt(s(h, "affliction_type_id"), &|g, v| g.affliction_name(v)),
        virtue: named_opt(s(h, "virtue_type_id"), &|g, v| g.virtue_name(v)),
        building: named_opt(s(h, "roster.building_name"), &|g, v| g.building_name(v)),
        quirks,
        diseases,
        combat_skills,
        camping_skills,
        trinkets,
        resistances,
        kills: i(h, "enemies_killed"),
        deaths_door_visited: b(h, "visited_deaths_door"),
        active_buffs: active_buffs(actor),
        final_stats: None,
    }
}

/// Parses an actor's runtime `buff_group` (heroes and monsters share the layout).
pub fn active_buffs(actor: &Value) -> Vec<ActiveBuff> {
    entries(&actor["buff_group"])
        .map(|(_, v)| ActiveBuff {
            stat_type: i(v, "stat_type"),
            stat_sub_type: s(v, "stat_sub_type").to_string(),
            amount: f(v, "amount"),
            duration: i(v, "duration"),
            rule: i(v, "rule"),
            is_false_rule: b(v, "is_false_rule"),
            rule_data_number: f(v, "ruledata_number"),
            rule_data_string: s(v, "ruledata_string").to_string(),
            id: s(v, "id").to_string(),
        })
        .collect()
}
