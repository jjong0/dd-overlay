//! More town advice: blacksmith/guild upgrades, stage coach recruits and
//! trinket assignment.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::gamedata::GameData;
use crate::gamedata::effects::EffectKind;
use crate::model::{Hero, entries};
use crate::town::Todo;

type Bought = HashSet<(String, String)>;

fn discount(bought: &Bought, tree: &str) -> f64 {
    (bought.iter().filter(|(t, _)| t == tree).count() as f64 * 0.1).min(0.9)
}

// ------------------------------------------------------------- upgrades ----

/// Next weapon/armour tier and next level of each selected combat skill that
/// can be bought now, ranked by stat gain per gold (party members first).
pub fn upgrades(heroes: &[&Hero], party: &HashSet<String>, bought: &Bought, gd: &GameData) -> (Vec<Todo>, Vec<String>) {
    let mut out: Vec<(f64, Todo)> = Vec::new();
    let mut blocked_by_building = HashSet::new();
    let eq_disc = discount(bought, "blacksmith.cost");
    let sk_disc = discount(bought, "guild.cost");

    for h in heroes {
        let Some(class) = gd.heroes.get(&h.class.id) else { continue };
        let in_party = party.contains(&h.id);
        let weight = if in_party { 2.0 } else { 1.0 };

        // Can step `code` of `tree` be bought? (prerequisites on the hero's own
        // tree are implied by the current rank/level)
        let mut check = |tree: &str, code: &str| -> Option<i64> {
            let req = gd.town.hero_trees.get(tree)?.iter().find(|r| r.code == code)?;
            if (h.level as i64) < req.resolve_level {
                return None;
            }
            for (t, c) in &req.prereqs {
                if !t.starts_with(&format!("{}.", h.class.id)) && !bought.contains(&(t.clone(), c.clone())) {
                    blocked_by_building.insert(t.split('.').next().unwrap_or("").to_string());
                    return None;
                }
            }
            Some(req.gold)
        };

        // Weapon / armour
        for (slot, label) in [("weapon", "무기"), ("armour", "방어구")] {
            let rank = if slot == "weapon" { h.weapon_rank } else { h.armour_rank } as usize;
            let Some(gold) = check(&format!("{}.{slot}", h.class.id), &rank.to_string()) else { continue };
            let cost = (gold as f64 * (1.0 - eq_disc)).round() as i64;
            let (value, detail) = if slot == "weapon" {
                let (Some(a), Some(b)) = (class.weapons.get(rank), class.weapons.get(rank + 1)) else { continue };
                let v = ((b.dmg_low + b.dmg_high) - (a.dmg_low + a.dmg_high)) / 2.0 * 3.0 + (b.crit - a.crit) * 150.0 + (b.spd - a.spd) * 4.0;
                (v, format!("피해 {}–{} → {}–{}, 치명 {:.0}% → {:.0}%, 속도 {} → {}", a.dmg_low, a.dmg_high, b.dmg_low, b.dmg_high, a.crit * 100.0, b.crit * 100.0, a.spd, b.spd))
            } else {
                let (Some(a), Some(b)) = (class.armours.get(rank), class.armours.get(rank + 1)) else { continue };
                let v = (b.hp - a.hp) * 1.2 + (b.def - a.def) * 60.0 + (b.spd - a.spd) * 4.0;
                (v, format!("최대 HP {} → {}, 회피 {:.0} → {:.0}", a.hp, b.hp, a.def * 100.0, b.def * 100.0))
            };
            let name = if slot == "weapon" { class.weapons.get(rank + 1) } else { None }
                .map(|w| w.name.clone())
                .or_else(|| (slot == "armour").then(|| class.armours.get(rank + 1).map(|a| a.name.clone())).flatten())
                .and_then(|n| gd.equipment_name(&n))
                .unwrap_or_default();
            out.push((
                value * weight / cost.max(1) as f64,
                Todo {
                    kind: "upgrade".into(),
                    hero_id: h.id.clone(),
                    text: format!("{} {label} 강화 {}→{}단계 {name}", h.name, rank + 1, rank + 2),
                    detail: format!("대장간 · {detail}{}", if in_party { " · 다음 원정 파티" } else { "" }),
                    cost,
                    priority: if in_party { 2 } else { 3 },
                    affordable: true,
                },
            ));
        }

        // Selected combat skills
        for sk in &h.combat_skills {
            let next = sk.level + 1;
            let Some(gold) = check(&format!("{}.{}", h.class.id, sk.id), &next.to_string()) else { continue };
            let cost = (gold as f64 * (1.0 - sk_disc)).round() as i64;
            let (Some(a), Some(b)) = (class.skill(&sk.id, sk.level), class.skills.get(&sk.id).and_then(|l| l.iter().find(|x| x.level == next))) else { continue };
            let d = |x: Option<f64>, y: Option<f64>| y.unwrap_or(0.0) - x.unwrap_or(0.0);
            let heal_gain = match (a.heal, b.heal) {
                (Some(x), Some(y)) => (y.0 + y.1 - x.0 - x.1) / 2.0,
                _ => 0.0,
            };
            let mut value = d(a.atk, b.atk) * 50.0 + d(a.crit, b.crit) * 100.0 + d(a.dmg, b.dmg) * 30.0 + heal_gain * 3.0;
            if value <= 0.0 {
                value = 3.0; // effect-only improvements (stun chance, buff strength …)
            }
            let mut parts = Vec::new();
            if d(a.atk, b.atk) > 0.0 {
                parts.push(format!("명중 +{:.0}", d(a.atk, b.atk) * 100.0));
            }
            if d(a.crit, b.crit) > 0.0 {
                parts.push(format!("치명 +{:.0}%", d(a.crit, b.crit) * 100.0));
            }
            if heal_gain > 0.0 {
                parts.push(format!("치유 +{heal_gain:.1}"));
            }
            if parts.is_empty() {
                parts.push("효과 강화".into());
            }
            out.push((
                value * weight / cost.max(1) as f64,
                Todo {
                    kind: "upgrade".into(),
                    hero_id: h.id.clone(),
                    text: format!("{} 스킬 강화: {} {}→{}", h.name, sk.name, sk.level + 1, next + 1),
                    detail: format!("길드 · {}{}", parts.join(", "), if in_party { " · 다음 원정 파티" } else { "" }),
                    cost,
                    priority: if in_party { 2 } else { 3 },
                    affordable: true,
                },
            ));
        }
    }
    out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut notes = Vec::new();
    let mut blocked: Vec<String> = blocked_by_building.into_iter().filter(|b| !b.is_empty()).collect();
    blocked.sort();
    for b in blocked {
        let name = match b.as_str() {
            "blacksmith" => "대장간",
            "guild" => "길드",
            other => other,
        };
        notes.push(format!("일부 강화는 {name} 건물 강화(가보 사용) 후에 가능합니다"));
    }
    (out.into_iter().take(12).map(|(_, t)| t).collect(), notes)
}

// ------------------------------------------------------------- recruits ----

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RecruitAdvice {
    pub name: String,
    pub class_name: String,
    pub level: usize,
    /// "+돌머리", "-도벽" …
    pub quirks: Vec<String>,
    pub score: f64,
    pub recommend: bool,
    pub reasons: Vec<String>,
}

struct ClassRoles {
    heal: bool,
    stun: bool,
}

fn class_roles(class: &str, gd: &GameData) -> ClassRoles {
    let mut r = ClassRoles { heal: false, stun: false };
    if let Some(c) = gd.heroes.get(class) {
        for levels in c.skills.values() {
            if let Some(l) = levels.first() {
                r.heal |= l.heal.is_some();
                r.stun |= l.effects.iter().filter_map(|n| gd.effects.get(n)).any(|e| e.kind() == EffectKind::Stun);
            }
        }
    }
    r
}

fn quirk_score(h: &Hero, gd: &GameData) -> f64 {
    h.quirks.iter().map(|q| if q.positive { 3.0 } else { -crate::town::quirk_harm_pub(&q.id, gd) }).sum()
}

pub fn recruits(town: Option<&Value>, alive: &[Hero], bought: &Bought, gd: &GameData) -> (Vec<RecruitAdvice>, Vec<String>) {
    let mut notes = Vec::new();
    let Some(generated) = town.map(|t| &t["buildings"]["stage_coach"]["store"]["hero_recruit"]["generated"]) else { return (Vec::new(), notes) };
    let cands: Vec<Hero> = entries(generated)
        .filter(|(_, v)| v.is_object() && v.get("heroClass").is_some())
        .map(|(k, v)| crate::model::roster::build_hero(&format!("recruit{k}"), v, Some(gd)))
        .collect();
    if cands.is_empty() {
        return (Vec::new(), notes);
    }

    let cap = gd
        .town
        .other_buildings
        .get("stage_coach")
        .and_then(|b| b["data"]["stores"].as_array()?.iter().find(|s| s["id"] == "hero_recruit").map(|s| s["data"]["roster_size_upgrades"].clone()))
        .and_then(|list| crate::town::level_pub(&list, "stage_coach.rostersize", bought).and_then(|e| e["amount"].as_i64()))
        .unwrap_or(9) as usize;
    let free = cap.saturating_sub(alive.len());
    notes.push(format!("명단 {}/{}명 · 빈자리 {free}", alive.len(), cap));

    let mut class_count: HashMap<String, usize> = HashMap::new();
    let (mut healers, mut stunners) = (0, 0);
    for h in alive {
        *class_count.entry(h.class.id.clone()).or_default() += 1;
        let r = class_roles(&h.class.id, gd);
        healers += r.heal as usize;
        stunners += r.stun as usize;
    }

    let mut scored: Vec<RecruitAdvice> = cands
        .iter()
        .map(|c| {
            let roles = class_roles(&c.class.id, gd);
            let same = class_count.get(&c.class.id).copied().unwrap_or(0);
            let qs = quirk_score(c, gd);
            let mut score = 10.0 + qs + c.level as f64 * 5.0 - same as f64 * 8.0;
            let mut reasons = Vec::new();
            if roles.heal && healers < 2 {
                score += 15.0;
                reasons.push(format!("치유 담당이 부족합니다 (현재 {healers}명)"));
            }
            if roles.stun && stunners < 2 {
                score += 6.0;
                reasons.push("기절 스킬 보유".into());
            }
            if same >= 2 {
                reasons.push(format!("같은 직업이 이미 {same}명"));
            } else if same == 0 {
                reasons.push("명단에 없는 직업".into());
            }
            if c.level > 0 {
                reasons.push(format!("{}레벨로 영입", c.level));
            }
            if qs <= -3.0 {
                reasons.push("나쁜 기벽이 많습니다".into());
            }
            RecruitAdvice {
                name: c.name.clone(),
                class_name: c.class.name.clone(),
                level: c.level,
                quirks: c.quirks.iter().map(|q| format!("{}{}", if q.positive { "+" } else { "-" }, q.name)).collect(),
                score,
                recommend: false,
                reasons,
            }
        })
        .collect();
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    let want = if alive.len() < 8 { free } else { free.min(1) };
    for r in scored.iter_mut().take(want) {
        r.recommend = r.score > 5.0 || alive.len() < 4;
    }
    if free == 0 {
        notes.push("명단이 가득 찼습니다. 영입하려면 영웅을 해고하거나 역마차를 강화하세요".into());
    }
    (scored, notes)
}

// ------------------------------------------------------------- trinkets ----

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TrinketMove {
    pub trinket: String,
    pub rarity: String,
    /// Hero name, or None = back to storage
    pub to: Option<String>,
    /// Current holder, or None = storage
    pub from: Option<String>,
    pub effects: String,
}

struct Role {
    front: bool,
    support: bool,
}

/// Front-liner: placed in rank 1–2 of the suggested party, otherwise a class
/// with a sturdy base (armour HP 30+, e.g. crusader, man-at-arms, leper).
fn role(h: &Hero, rank: Option<usize>, gd: &GameData) -> Role {
    let class = gd.heroes.get(&h.class.id);
    let support = h
        .combat_skills
        .iter()
        .filter_map(|sk| class.and_then(|c| c.skill(&sk.id, sk.level)))
        .any(|l| l.heal.is_some());
    let front = match rank {
        Some(r) => r <= 2,
        None => class.and_then(|c| c.armours.first()).is_some_and(|a| a.hp >= 30.0),
    };
    Role { front, support }
}

/// Value of a trinket for a hero (higher is better; negative = harmful).
fn trinket_value(id: &str, h: &Hero, r: &Role, gd: &GameData) -> Option<f64> {
    let def = gd.trinkets.get(id)?;
    if !def.hero_class_requirements.is_empty() && !def.hero_class_requirements.contains(&h.class.id) {
        return None;
    }
    let mut v = 0.0;
    for b in def.buffs.iter().filter_map(|b| gd.buffs.get(b)) {
        let a = b.amount;
        let w = match (b.stat_type.as_str(), b.stat_sub_type.as_str()) {
            ("combat_stat_multiply", "damage_low") | ("combat_stat_multiply", "damage_high") => a * 100.0 * 0.5 * if r.support { 0.3 } else { 1.0 },
            ("combat_stat_add", "attack_rating") => a * 100.0 * 0.6,
            ("combat_stat_add", "crit_chance") => a * 100.0 * if r.support { 0.3 } else { 1.0 },
            ("combat_stat_add", "speed_rating") => a * 3.0,
            ("combat_stat_add", "defense_rating") => a * 100.0 * if r.front { 0.6 } else { 0.4 },
            ("combat_stat_add", "protection_rating") => a * 100.0 * if r.front { 0.8 } else { 0.3 },
            ("combat_stat_multiply", "max_hp") => a * 100.0 * if r.front { 0.6 } else { 0.3 },
            ("resistance", _) => a * 100.0 * 0.1,
            ("stress_dmg_received_percent", _) => -a * 100.0 * 0.5,
            ("hp_heal_percent", _) => a * 100.0 * if r.support { 0.6 } else { 0.0 },
            ("hp_heal_received_percent", _) => a * 100.0 * 0.2,
            ("stress_heal_percent", _) | ("stress_heal_received_percent", _) => a * 100.0 * 0.2,
            ("stun_chance", _) | ("bleed_chance", _) | ("poison_chance", _) | ("debuff_chance", _) | ("move_chance", _) => a * 100.0 * 0.3,
            _ => a.signum() * 0.5,
        };
        v += if b.rule_type.is_empty() || b.rule_type == "always" { w } else { w * 0.5 };
    }
    Some(v)
}

pub fn trinkets(heroes: &[&Hero], party: &HashSet<String>, ranks: &HashMap<String, usize>, estate: Option<&Value>, gd: &GameData) -> Vec<TrinketMove> {
    // Every trinket instance: (id, current holder)
    let mut pool: Vec<(String, Option<String>)> = Vec::new();
    if let Some(e) = estate {
        for (_, it) in entries(&e["trinkets"]["items"]) {
            if it["type"] == "trinket" {
                for _ in 0..it["amount"].as_i64().unwrap_or(1).max(1) {
                    pool.push((it["id"].as_str().unwrap_or("").to_string(), None));
                }
            }
        }
    }
    for h in heroes {
        for t in &h.trinkets {
            pool.push((t.id.clone(), Some(h.id.clone())));
        }
    }
    if pool.is_empty() {
        return Vec::new();
    }

    let roles: Vec<Role> = heroes.iter().map(|h| role(h, ranks.get(&h.id).copied(), gd)).collect();
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new(); // (score, pool idx, hero idx)
    for (pi, (id, holder)) in pool.iter().enumerate() {
        for (hi, h) in heroes.iter().enumerate() {
            if let Some(v) = trinket_value(id, h, &roles[hi], gd) {
                let w = if party.contains(&h.id) { 1.5 } else { 1.0 };
                // Small bonus for keeping a trinket where it is (avoid churn)
                let keep = if holder.as_deref() == Some(h.id.as_str()) { 0.5 } else { 0.0 };
                if v > 0.0 {
                    pairs.push((v * w + keep, pi, hi));
                }
            }
        }
    }
    pairs.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut assigned: HashMap<usize, usize> = HashMap::new(); // pool -> hero
    let mut slots: Vec<Vec<String>> = vec![Vec::new(); heroes.len()];
    for (_, pi, hi) in pairs {
        if assigned.contains_key(&pi) || slots[hi].len() >= 2 || slots[hi].contains(&pool[pi].0) {
            continue;
        }
        assigned.insert(pi, hi);
        slots[hi].push(pool[pi].0.clone());
    }

    let mut moves = Vec::new();
    for (pi, (id, holder)) in pool.iter().enumerate() {
        let to = assigned.get(&pi).map(|&hi| heroes[hi].id.clone());
        if to == *holder {
            continue;
        }
        let name_of = |hid: &Option<String>| hid.as_ref().and_then(|x| heroes.iter().find(|h| h.id == *x)).map(|h| h.name.clone());
        let def = gd.trinkets.get(id);
        let mut effects: Vec<String> = def.map(|d| d.buffs.iter().map(|b| gd.describe_buff(b)).collect()).unwrap_or_default();
        effects.dedup();
        moves.push(TrinketMove {
            trinket: gd.trinket_name(id).unwrap_or_else(|| id.clone()),
            rarity: def.and_then(|d| gd.trinket_rarity_name(&d.rarity)).unwrap_or_default(),
            to: name_of(&to),
            from: name_of(holder),
            effects: effects.join(", "),
        });
    }
    // Equip moves first, storage moves last
    moves.sort_by_key(|m| m.to.is_none());
    moves
}
