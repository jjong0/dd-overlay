//! One-move combat calculator: every party skill against every enemy, and every
//! enemy skill against every hero, for the battle in the current raid save.
//!
//! Rules used (see `assumptions()` for what is shown to the user):
//! - hit  = skill accuracy + accuracy mod − target dodge, clamped to 0–100%;
//!          ≥ `cutoffAlwaysHit` (rules.json, 0.95) counts as a sure hit
//! - crit = skill crit + crit stat (+ torch bracket), only on a hit
//! - damage = weapon roll (uniform integer) × modifiers × (1 − protection), rounded;
//!            crit = max roll × 1.5 (`player/monster_crit_multiplier_table`)
//! - effect chance = effect chance + "<kind>_chance" buffs − target resistance,
//!            +20% on crit (`effect_crit_roll_mod` −0.2)
//! - torch brackets (`darkness.range_table`) raise monster accuracy/damage/crit and
//!   stress damage; hero dodge/crit bonuses are already in the hero's final stats
//! - turn order: speed + 1d8, ties split evenly

use serde::Serialize;

use super::{Context, Target, attack_vs, stat_sum};
use crate::gamedata::GameData;
use crate::gamedata::effects::EffectKind;
use crate::model::raid::{Enemy, Raid};
use crate::model::roster::ActiveBuff;
use crate::model::{GameState, Hero};

const CRIT_MULT: f64 = 1.5;
const CRIT_EFFECT_BONUS: f64 = 0.2;
const MONSTER_CRIT_STRESS: f64 = 10.0;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Chance {
    pub label: String,
    /// 0–1, already multiplied by the hit chance
    pub chance: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttackCell {
    pub hit: f64,
    pub crit: f64,
    pub dmg_low: f64,
    pub dmg_high: f64,
    pub crit_dmg: f64,
    /// Expected damage including misses and crits
    pub expected: f64,
    /// Chance this single use brings the target to 0 HP
    pub kill: f64,
    pub effects: Vec<Chance>,
    /// Conditional bonuses that applied against this target
    pub bonuses: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AttackRow {
    pub skill_id: String,
    pub name: String,
    pub level: i64,
    /// Usable from the hero's current rank
    pub usable: bool,
    /// "근접", "원거리", "보조" …
    pub note: String,
    /// Hits every target in range at once
    pub aoe: bool,
    /// One per enemy (same order as `enemies`); None = can't target it
    pub cells: Vec<Option<AttackCell>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HeroCombat {
    pub id: String,
    pub name: String,
    pub rank: usize,
    pub hp: f64,
    pub speed: f64,
    pub skills: Vec<AttackRow>,
    /// Chance to act before each enemy (same order as `enemies`)
    pub acts_before: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThreatCell {
    pub hit: f64,
    pub crit: f64,
    pub dmg_low: f64,
    pub dmg_high: f64,
    pub crit_dmg: f64,
    /// Expected stress including misses and crits
    pub stress: f64,
    /// Chance this attack drops the hero to 0 HP (death's door)
    pub zero_hp: f64,
    /// If the hero is already at death's door: chance this attack kills
    pub death: Option<f64>,
    pub effects: Vec<Chance>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ThreatRow {
    pub skill_id: String,
    pub name: String,
    pub usable: bool,
    pub aoe: bool,
    /// One per party hero (same order as `heroes`); None = can't reach
    pub cells: Vec<Option<ThreatCell>>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EnemyCombat {
    pub rank: u32,
    pub size: u32,
    pub name: String,
    pub hp: f64,
    pub max_hp: Option<f64>,
    pub corpse: bool,
    pub stunned: bool,
    pub types: Vec<String>,
    pub dodge: f64,
    /// Percent
    pub prot: f64,
    pub speed: f64,
    /// (label, percent)
    pub resist: Vec<(String, f64)>,
    pub threats: Vec<ThreatRow>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CombatView {
    pub round: i64,
    pub heroes: Vec<HeroCombat>,
    pub enemies: Vec<EnemyCombat>,
    pub assumptions: Vec<String>,
}

pub fn assumptions() -> Vec<String> {
    vec![
        "명중 = 스킬 명중 + 명중 보정 − 대상 회피 (95% 이상은 확정 명중, rules.json)".into(),
        "피해 = 무기 피해 굴림(정수 균등) × 보정 × (1 − 방어), 반올림 / 치명 = 최대 피해 × 1.5".into(),
        "상태이상 확률 = 효과 확률 + 해당 확률 보너스 − 대상 저항, 치명 시 +20%".into(),
        "행동 순서 = 속도 + 1d8 (동점은 반반)".into(),
        "표식 여부는 세이브에서 확인하지 못해 '표식 없음'으로 계산합니다".into(),
    ]
}

/// "21" -> [1, 2]
fn rank_set(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn occupies(e: &Enemy) -> Vec<u32> {
    (e.rank..e.rank + e.size.max(1)).collect()
}

fn hit_chance(acc_points: f64, dodge_points: f64, gd: &GameData) -> f64 {
    let h = ((acc_points - dodge_points) / 100.0).clamp(0.0, 1.0);
    let cutoff = if gd.rules.always_hit_cutoff > 0.0 { gd.rules.always_hit_cutoff } else { 0.95 };
    if h >= cutoff { 1.0 } else { h }
}

/// Runtime buff totals on an enemy (codes: 2 = add, 3 = multiply).
fn enemy_mod(buffs: &[ActiveBuff], code: i64, sub: &str) -> f64 {
    buffs
        .iter()
        .filter(|b| b.stat_type == code && b.stat_sub_type == sub && (b.rule == 0))
        .map(|b| b.amount)
        .sum()
}

/// Damage outcomes for a uniform integer roll in [lo, hi]:
/// returns (min, max, mean, P(dmg >= hp), crit damage).
fn damage_dist(lo: f64, hi: f64, factor: f64, prot: f64, hp: f64) -> (f64, f64, f64, f64, f64) {
    let lo_i = lo.round() as i64;
    let hi_i = (hi.round() as i64).max(lo_i);
    let n = (hi_i - lo_i + 1) as f64;
    let mut sum = 0.0;
    let mut kills = 0.0;
    let mut min = f64::MAX;
    let mut max: f64 = 0.0;
    for roll in lo_i..=hi_i {
        let d = (roll as f64 * factor * (1.0 - prot)).round().max(0.0);
        sum += d;
        min = min.min(d);
        max = max.max(d);
        if hp > 0.0 && d >= hp {
            kills += 1.0;
        }
    }
    let crit = (hi_i as f64 * factor * CRIT_MULT * (1.0 - prot)).round().max(0.0);
    (min, max, sum / n, kills / n, crit)
}

/// Skills with several effects of one kind (e.g. two debuffs) show it once,
/// with the best chance.
fn merge_chance(mut v: Vec<Chance>, c: Chance) -> Vec<Chance> {
    match v.iter_mut().find(|x| x.label == c.label) {
        Some(x) => x.chance = x.chance.max(c.chance),
        None => v.push(c),
    }
    v
}

fn effect_chance(base: f64, resist: f64, crit: f64) -> f64 {
    let normal = (base - resist).clamp(0.0, 1.0);
    let on_crit = (base + CRIT_EFFECT_BONUS - resist).clamp(0.0, 1.0);
    (1.0 - crit) * normal + crit * on_crit
}

/// P(a + d8 > b + d8), ties counted as half.
fn acts_before(a: f64, b: f64) -> f64 {
    let mut p = 0.0;
    for x in 1..=8 {
        for y in 1..=8 {
            let (ia, ib) = (a + x as f64, b + y as f64);
            if ia > ib {
                p += 1.0;
            } else if (ia - ib).abs() < f64::EPSILON {
                p += 0.5;
            }
        }
    }
    p / 64.0
}

fn final_stat(h: &Hero, key: &str) -> f64 {
    h.final_stats
        .as_ref()
        .and_then(|f| f.stats.iter().chain(&f.resistances).find(|s| s.key == key))
        .map(|s| s.value)
        .unwrap_or(0.0)
}

pub fn compute(state: &GameState, raid: &Raid, gd: &GameData) -> Option<CombatView> {
    let battle = raid.battle.as_ref()?;
    let party: Vec<(usize, &Hero)> = raid
        .party
        .iter()
        .enumerate()
        .filter_map(|(i, id)| state.heroes.iter().find(|h| h.id == *id).map(|h| (i + 1, h)))
        .collect();
    let darkness = gd.rules.darkness_for(raid.torch).cloned().unwrap_or_default();
    let first_round = battle.round == 0;

    // --- enemies -----------------------------------------------------------
    let mut enemies: Vec<EnemyCombat> = Vec::new();
    for e in &battle.enemies {
        let def = gd.monsters.get(&e.class);
        let dodge = def.map(|m| m.def * 100.0).unwrap_or(0.0) + enemy_mod(&e.buffs, 2, "defense_rating") * 100.0;
        let prot = (def.map(|m| m.prot).unwrap_or(0.0) + enemy_mod(&e.buffs, 2, "protection_rating")).clamp(0.0, 0.95);
        let speed = def.map(|m| m.spd).unwrap_or(0.0) + enemy_mod(&e.buffs, 2, "speed_rating");
        let types = def.map(|m| m.types.clone()).unwrap_or_default();
        let mut resist: Vec<(String, f64)> = def
            .map(|m| m.resist.iter().map(|(k, v)| (resist_label(k), v * 100.0)).collect())
            .unwrap_or_default();
        resist.sort_by(|a, b| a.0.cmp(&b.0));

        // Enemy skills vs party
        let mut threats = Vec::new();
        if let (Some(m), false) = (def, e.corpse) {
            for ms in &m.skills {
                let (Some(atk), Some((lo, hi))) = (ms.atk, ms.dmg) else { continue };
                if ms.target.is_empty() || ms.target.starts_with('@') {
                    continue;
                }
                let usable = rank_set(&ms.launch).contains(&e.rank) && !e.stunned;
                let targets = rank_set(&ms.target);
                let acc = atk * 100.0 + darkness.monster_attack_increase + enemy_mod(&e.buffs, 2, "attack_rating") * 100.0;
                let crit = if ms.crit_valid {
                    ((ms.crit * 100.0 + darkness.monster_crit_increase + enemy_mod(&e.buffs, 2, "crit_chance") * 100.0) / 100.0).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let dmg_factor = 1.0 + darkness.monster_damage_increase / 100.0
                    + enemy_mod(&e.buffs, 3, "damage_low");
                let stress_base: f64 = ms
                    .effects
                    .iter()
                    .filter_map(|n| gd.effects.get(n))
                    .filter(|ef| !ef.is_performer() && ef.on_hit())
                    .filter_map(|ef| ef.num("stress"))
                    .sum();
                let cells = party
                    .iter()
                    .map(|(rank, h)| {
                        if !targets.contains(&(*rank as u32)) {
                            return None;
                        }
                        let ctx = hero_ctx(raid, *rank, None);
                        let hit = hit_chance(acc, final_stat(h, "defense_rating"), gd);
                        let prot = (final_stat(h, "protection_rating") / 100.0).clamp(0.0, 0.95);
                        let (dmin, dmax, _mean, p_zero, crit_dmg) = damage_dist(lo, hi, dmg_factor, prot, h.hp);
                        let stress_mult = 1.0 + stat_sum(h, gd, &ctx, "stress_dmg_received_percent") + darkness.stress_damage_increase / 100.0;
                        let stress = hit * ((stress_base + crit * MONSTER_CRIT_STRESS) * stress_mult.max(0.0));
                        let zero = hit * ((1.0 - crit) * p_zero + crit * if h.hp > 0.0 && crit_dmg >= h.hp { 1.0 } else { 0.0 });
                        let death = (h.hp <= 0.0).then(|| hit * (1.0 - final_stat(h, "death_blow") / 100.0).clamp(0.0, 1.0));
                        let effects = ms
                            .effects
                            .iter()
                            .filter_map(|n| gd.effects.get(n))
                            .filter(|ef| !ef.is_performer() && ef.on_hit())
                            .filter_map(|ef| {
                                let k = ef.kind();
                                let res = k.resistance()?;
                                let resist = final_stat(h, res) / 100.0;
                                Some(Chance { label: k.label().into(), chance: hit * effect_chance(ef.chance(), resist, crit) })
                            })
                            .fold(Vec::<Chance>::new(), merge_chance);
                        Some(ThreatCell { hit, crit, dmg_low: dmin, dmg_high: dmax, crit_dmg, stress, zero_hp: zero, death, effects })
                    })
                    .collect();
                threats.push(ThreatRow {
                    skill_id: ms.id.clone(),
                    name: gd.monster_skill_name(&ms.id).unwrap_or_else(|| ms.id.clone()),
                    usable,
                    aoe: ms.target.starts_with('~'),
                    cells,
                });
            }
        }

        enemies.push(EnemyCombat {
            rank: e.rank,
            size: e.size,
            name: e.name.clone(),
            hp: e.hp,
            max_hp: e.max_hp,
            corpse: e.corpse,
            stunned: e.stunned,
            types: types.iter().map(|t| gd.enemy_type_name(t).unwrap_or_else(|| t.clone())).collect(),
            dodge,
            prot: prot * 100.0,
            speed,
            resist,
            threats,
        });
    }

    // --- party attacks -----------------------------------------------------
    let heroes = party
        .iter()
        .map(|(rank, h)| {
            let class = gd.heroes.get(&h.class.id);
            let skills = h
                .combat_skills
                .iter()
                .filter_map(|sk| {
                    let lvl = class?.skill(&sk.id, sk.level)?;
                    let usable = rank_set(&lvl.launch).contains(&(*rank as u32));
                    let is_attack = lvl.atk.is_some() && !lvl.target.is_empty() && !lvl.target.starts_with('@');
                    let note = match (is_attack, lvl.kind.as_str()) {
                        (false, _) => "보조",
                        (true, "melee") => "근접",
                        (true, "ranged") => "원거리",
                        _ => "",
                    };
                    let targets = rank_set(&lvl.target);
                    let cells = battle
                        .enemies
                        .iter()
                        .enumerate()
                        .map(|(i, e)| {
                            if !is_attack || !occupies(e).iter().any(|r| targets.contains(r)) {
                                return None;
                            }
                            let def = gd.monsters.get(&e.class);
                            let target = Target {
                                types: def.map(|m| m.types.clone()).unwrap_or_default(),
                                size: e.size,
                                first_round,
                                tagged: Some(false),
                            };
                            let ctx = hero_ctx(raid, *rank, Some(target));
                            let a = attack_vs(h, gd, &ctx, lvl, &sk.name);
                            let ec = &enemies[i];
                            let hit = hit_chance(a.accuracy, ec.dodge, gd);
                            let crit = (a.crit / 100.0).clamp(0.0, 1.0);
                            let prot = ec.prot / 100.0;
                            let (dmin, dmax, mean, p_kill, crit_dmg) = damage_dist(a.base_low, a.base_high, a.dmg_factor, prot, e.hp);
                            let expected = hit * ((1.0 - crit) * mean + crit * crit_dmg);
                            let kill = hit * ((1.0 - crit) * p_kill + crit * if e.hp > 0.0 && crit_dmg >= e.hp { 1.0 } else { 0.0 });
                            let effects = lvl
                                .effects
                                .iter()
                                .filter_map(|n| gd.effects.get(n))
                                .filter(|ef| !ef.is_performer() && ef.on_hit())
                                .filter_map(|ef| {
                                    let k = ef.kind();
                                    if matches!(k, EffectKind::Other | EffectKind::Stress) {
                                        return None;
                                    }
                                    let bonus = k.chance_stat().map(|s| stat_sum(h, gd, &ctx, s)).unwrap_or(0.0);
                                    let resist = k
                                        .resistance()
                                        .and_then(|r| def.and_then(|m| m.resist.get(r)))
                                        .copied()
                                        .unwrap_or(0.0);
                                    Some(Chance { label: k.label().into(), chance: hit * effect_chance(ef.chance() + bonus, resist, crit) })
                                })
                                .fold(Vec::<Chance>::new(), merge_chance);
                            Some(AttackCell {
                                hit,
                                crit: hit * crit,
                                dmg_low: dmin,
                                dmg_high: dmax,
                                crit_dmg,
                                expected,
                                kill,
                                effects,
                                bonuses: a.applied.iter().map(|p| format!("{} ({})", p.text, p.source)).collect(),
                            })
                        })
                        .collect();
                    Some(AttackRow {
                        skill_id: sk.id.clone(),
                        name: sk.name.clone(),
                        level: sk.level,
                        usable,
                        note: note.into(),
                        aoe: lvl.target.starts_with('~'),
                        cells,
                    })
                })
                .collect();
            let speed = final_stat(h, "speed_rating");
            HeroCombat {
                id: h.id.clone(),
                name: h.name.clone(),
                rank: *rank,
                hp: h.hp,
                speed,
                skills,
                acts_before: enemies.iter().map(|e| if e.corpse { 1.0 } else { acts_before(speed, e.speed) }).collect(),
            }
        })
        .collect();

    Some(CombatView { round: battle.round, heroes, enemies, assumptions: assumptions() })
}

fn hero_ctx(raid: &Raid, rank: usize, target: Option<Target>) -> Context {
    Context {
        in_raid: true,
        torch: Some(raid.torch),
        rank: Some(rank),
        dungeon: Some(raid.dungeon.id.clone()),
        in_corridor: raid.map.as_ref().map(|m| !m.location_is_room),
        target,
    }
}

fn resist_label(k: &str) -> String {
    match k {
        "stun" => "기절",
        "poison" => "중독",
        "bleed" => "출혈",
        "debuff" => "약화",
        "move" => "이동",
        "disease" => "질병",
        "death_blow" => "죽음의 일격",
        "trap" => "함정",
        _ => k,
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initiative_and_effects() {
        assert_eq!(acts_before(5.0, 5.0), 0.5);
        assert!(acts_before(8.0, 0.0) > 0.99);
        assert!((effect_chance(1.0, 0.25, 0.0) - 0.75).abs() < 1e-9);
        // crit adds 20%: 0.5 normal, 0.7 on crit, 10% crit -> 0.52
        assert!((effect_chance(0.75, 0.25, 0.1) - 0.52).abs() < 1e-9);
    }

    #[test]
    fn damage_distribution() {
        // 6–12 roll, no modifiers, 25% prot, target 5 HP
        let (min, max, mean, kill, crit) = damage_dist(6.0, 12.0, 1.0, 0.25, 5.0);
        assert_eq!((min, max), (5.0, 9.0)); // 4.5 -> 5 (round half away), 9
        assert!((mean - 48.0 / 7.0).abs() < 1e-9); // rolls -> 5,5,6,7,8,8,9
        assert_eq!(kill, 1.0);
        assert_eq!(crit, 14.0); // 12 * 1.5 * 0.75 = 13.5 -> 14
    }
}
