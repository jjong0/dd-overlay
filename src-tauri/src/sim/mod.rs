//! Final hero stats: class base + equipment, plus trinket, quirk/disease and
//! active (runtime) buffs, evaluated against the current situation.
//!
//! Formula (per stat): `(base + Σadd) × (1 + Σmultiply)`. In the game data,
//! "add" buffs target accuracy/dodge/speed/crit/protection and "multiply" buffs
//! target max HP/damage, so the order of operations rarely matters.
//! Torchlight bonuses come from `shared/rules.json` (`darkness.range_table`).

use serde::Serialize;

use crate::gamedata::GameData;
use crate::gamedata::defs::{Buff, RuleData};
use crate::gamedata::heroes::SkillLevel;
use crate::model::Hero;

/// Where the hero is: town, or in a raid with the current torch/rank/dungeon.
#[derive(Debug, Clone, Default)]
pub struct Context {
    pub in_raid: bool,
    pub torch: Option<f64>,
    /// 1-based rank in the party
    pub rank: Option<usize>,
    pub dungeon: Option<String>,
    pub in_corridor: Option<bool>,
    /// Set when evaluating an attack against a specific enemy.
    pub target: Option<Target>,
}

/// The enemy an attack is aimed at (makes target-dependent rules decidable).
#[derive(Debug, Clone, Default)]
pub struct Target {
    /// "man", "unholy", "beast", "eldritch" …
    pub types: Vec<String>,
    pub size: u32,
    pub first_round: bool,
    /// Marked status, if known
    pub tagged: Option<bool>,
}

impl Context {
    pub fn label(&self) -> String {
        if !self.in_raid {
            return "영지 (원정 조건 미적용)".into();
        }
        let mut parts = vec!["원정".to_string()];
        if let Some(t) = self.torch {
            parts.push(format!("횃불 {}", t.round()));
        }
        if let Some(r) = self.rank {
            parts.push(format!("{r}열"));
        }
        parts.join(" · ")
    }
}

/// One contribution to a stat.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub source: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StatLine {
    pub key: String,
    pub label: String,
    pub base: f64,
    pub value: f64,
    /// "" | "%"
    pub unit: String,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SkillStats {
    pub id: String,
    pub name: String,
    pub level: i64,
    /// "근접" | "원거리" | ""
    pub kind: String,
    pub accuracy: Option<f64>,
    pub crit: Option<f64>,
    pub dmg_low: Option<f64>,
    pub dmg_high: Option<f64>,
    /// Skill damage modifier, e.g. -0.4 for -40%
    pub dmg_mod: Option<f64>,
    pub heal: Option<(f64, f64)>,
    /// "1·2열"
    pub launch: String,
    /// "적 1·2열", "적 1·2열 전체", "아군 전체", "자신"
    pub target: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FinalStats {
    pub context: String,
    pub stats: Vec<StatLine>,
    pub resistances: Vec<StatLine>,
    /// Non-combat totals ("스트레스 +20%", "받는 치료 +15%" …)
    pub extras: Vec<Part>,
    /// Bonuses that depend on the target or moment (monster type, first round …)
    pub conditional: Vec<Part>,
    pub skills: Vec<SkillStats>,
}

/// A buff from any source, normalized.
#[derive(Debug, Clone)]
struct Eff {
    buff: Buff,
    source: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Applies {
    Yes,
    No,
    Conditional,
}

/// Runtime `buff_group` codes observed in real saves (see README).
pub fn runtime_stat_type(code: i64) -> Option<&'static str> {
    match code {
        2 => Some("combat_stat_add"),
        3 => Some("combat_stat_multiply"),
        30 => Some("stress_dmg_received_percent"),
        _ => None,
    }
}
pub fn runtime_rule(code: i64) -> Option<&'static str> {
    match code {
        0 => Some("always"),
        13 => Some("actorStatus"),
        14 => Some("monsterType"),
        _ => None,
    }
}

fn collect(h: &Hero, gd: &GameData) -> Vec<Eff> {
    let mut out = Vec::new();
    let mut add = |ids: &[String], source: String| {
        for id in ids {
            if let Some(b) = gd.buffs.get(id) {
                out.push(Eff { buff: b.clone(), source: source.clone() });
            }
        }
    };
    for q in h.quirks.iter().chain(&h.diseases) {
        if let Some(def) = gd.quirks.get(&q.id) {
            let kind = if q.disease { "질병" } else { "기벽" };
            add(&def.buffs, format!("{kind}: {}", q.name));
        }
    }
    for t in &h.trinkets {
        if let Some(def) = gd.trinkets.get(&t.id) {
            add(&def.buffs, format!("장신구: {}", t.name));
        }
    }
    for a in &h.active_buffs {
        let (Some(stat), Some(rule)) = (runtime_stat_type(a.stat_type), runtime_rule(a.rule)) else { continue };
        // Permanent target-conditional entries are residue of skill effects
        // ("Unholy Killer" etc.); skills add those themselves (see skill_effs).
        if a.duration < 0 && (a.rule == 13 || a.rule == 14) {
            continue;
        }
        out.push(Eff {
            buff: Buff {
                id: String::new(),
                stat_type: stat.to_string(),
                stat_sub_type: a.stat_sub_type.clone(),
                amount: a.amount,
                rule_type: rule.to_string(),
                is_false_rule: a.is_false_rule,
                rule_data: RuleData { float: a.rule_data_number, string: a.rule_data_string.clone() },
            },
            source: if a.duration < 0 { "고유/지속 효과".into() } else { format!("전투 효과 ({}턴)", a.duration) },
        });
    }
    out
}

fn eval(b: &Buff, h: &Hero, ctx: &Context, max_hp: f64, skill_kind: Option<&str>) -> Applies {
    use Applies::*;
    let f = b.rule_data.float;
    let r = match b.rule_type.as_str() {
        "" | "always" => Yes,
        "lightabove" => ctx.torch.map_or(Conditional, |t| if t > f { Yes } else { No }),
        "lightbelow" => ctx.torch.map_or(Conditional, |t| if t < f { Yes } else { No }),
        "in_rank" => ctx.rank.map_or(Conditional, |r| if r == f as usize + 1 { Yes } else { No }),
        "in_dungeon" => match &ctx.dungeon {
            Some(d) => if *d == b.rule_data.string { Yes } else { No },
            None => Conditional,
        },
        "in_corridor" => ctx.in_corridor.map_or(Conditional, |c| if c { Yes } else { No }),
        "hpbelow" if max_hp > 0.0 => if h.hp / max_hp < f { Yes } else { No },
        "hpabove" if max_hp > 0.0 => if h.hp / max_hp > f { Yes } else { No },
        "at_deaths_door" => if ctx.in_raid && h.hp <= 0.0 { Yes } else { No },
        "stress_above" => if h.stress > f { Yes } else { No },
        "meleeonly" => match skill_kind {
            Some("melee") => Yes,
            Some(_) => No,
            None => Conditional,
        },
        "rangedonly" => match skill_kind {
            Some("ranged") => Yes,
            Some(_) => No,
            None => Conditional,
        },
        "monsterType" => match &ctx.target {
            Some(t) => if t.types.iter().any(|x| *x == b.rule_data.string) { Yes } else { No },
            None => Conditional,
        },
        "actorStatus" | "is_actor_status" => match ctx.target.as_ref().and_then(|t| {
            (b.rule_data.string == "tagged").then_some(t.tagged).flatten()
        }) {
            Some(true) => Yes,
            Some(false) => No,
            None => Conditional,
        },
        "firstroundonly" => ctx.target.as_ref().map_or(Conditional, |t| if t.first_round { Yes } else { No }),
        "monsterSize" => ctx.target.as_ref().map_or(Conditional, |t| if t.size as f64 == f { Yes } else { No }),
        _ => Conditional,
    };
    match (r, b.is_false_rule) {
        (Yes, true) => No,
        (No, true) => Yes,
        (x, _) => x,
    }
}

/// Performer-side stat effects of a skill that modify the attack itself,
/// e.g. "Unholy Killer 1" = damage +15% against unholy targets.
fn skill_effs(gd: &GameData, lvl: &SkillLevel, skill_name: &str) -> Vec<Eff> {
    let mut out = Vec::new();
    for name in &lvl.effects {
        let Some(e) = gd.effects.get(name) else { continue };
        if !e.is_performer() {
            continue;
        }
        let (rule, data) = if let Some(t) = e.str("monsterType") {
            ("monsterType", t)
        } else if let Some(s) = e.str("keyStatus") {
            ("actorStatus", s)
        } else {
            continue; // unconditional self-buffs (e.g. guard stances) apply after the action
        };
        for (st, sub, amount) in e.stat_changes() {
            out.push(Eff {
                buff: Buff {
                    stat_type: st.into(),
                    stat_sub_type: sub.into(),
                    amount,
                    rule_type: rule.into(),
                    rule_data: RuleData { float: 0.0, string: data.into() },
                    ..Default::default()
                },
                source: format!("스킬: {skill_name}"),
            });
        }
    }
    out
}

/// Accuracy / crit / damage of one skill use with `ctx.target` set.
#[derive(Debug, Clone)]
pub struct AttackStats {
    /// Points (85 = 85%)
    pub accuracy: f64,
    /// Percent
    pub crit: f64,
    /// Total damage factor applied to the weapon roll (incl. skill modifier)
    pub dmg_factor: f64,
    /// Weapon damage range before any modifier (integers in the data)
    pub base_low: f64,
    pub base_high: f64,
    /// Which conditional bonuses applied against this target
    pub applied: Vec<Part>,
}

pub fn attack_vs(h: &Hero, gd: &GameData, ctx: &Context, lvl: &SkillLevel, skill_name: &str) -> AttackStats {
    let mut effs = collect(h, gd);
    effs.extend(skill_effs(gd, lvl, skill_name));
    let kind = lvl.kind.as_str();
    let core = core_stats(h, gd, ctx, &effs, Some(kind));
    let skill_mod = 1.0 + lvl.dmg.unwrap_or(0.0);
    let base_low = h.stats.as_ref().map(|s| s.dmg_low).unwrap_or(0.0);
    let base_high = h.stats.as_ref().map(|s| s.dmg_high).unwrap_or(0.0);
    let factor = if base_low > 0.0 { core.dmg_low / base_low * skill_mod } else { skill_mod };
    let applied = effs
        .iter()
        .filter(|e| matches!(e.buff.rule_type.as_str(), "monsterType" | "actorStatus" | "firstroundonly"))
        .filter(|e| eval(&e.buff, h, ctx, core.max_hp, Some(kind)) == Applies::Yes)
        .map(|e| Part { source: e.source.clone(), text: gd.describe(&e.buff) })
        .fold(Vec::new(), |mut v, p| {
            if !v.contains(&p) {
                v.push(p);
            }
            v
        });
    AttackStats {
        accuracy: lvl.atk.unwrap_or(0.0) * 100.0 + core.acc,
        crit: if lvl.crit_valid { (lvl.crit.unwrap_or(0.0) * 100.0 + core.crit).clamp(0.0, 100.0) } else { 0.0 },
        dmg_factor: factor,
        base_low,
        base_high,
        applied,
    }
}

/// Sum of a non-combat stat (e.g. "stun_chance", "stress_dmg_received_percent")
/// over all buffs that apply in `ctx`. Fractions (0.2 = +20%).
pub fn stat_sum(h: &Hero, gd: &GameData, ctx: &Context, stat_type: &str) -> f64 {
    let effs = collect(h, gd);
    let max_hp = h.final_stats.as_ref().and_then(|f| f.stats.first()).map(|s| s.value).unwrap_or(0.0);
    effs.iter()
        .filter(|e| e.buff.stat_type == stat_type && eval(&e.buff, h, ctx, max_hp, None) == Applies::Yes)
        .map(|e| e.buff.amount)
        .sum()
}

/// Display scale for "add" buffs: fractions become points (0.1 -> 10).
fn pts(v: f64) -> f64 {
    if v.fract() != 0.0 { v * 100.0 } else { v }
}

fn fmt_num(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{r:.0}") } else { format!("{r:.1}") }
}

struct Core {
    max_hp: f64,
    acc: f64,
    crit: f64,
    dmg_low: f64,
    dmg_high: f64,
    lines: Vec<StatLine>,
}

/// Combat stats in display units (dodge/accuracy in points, crit/prot in %).
/// `skill_kind` resolves melee-only / ranged-only buffs for a specific skill.
fn core_stats(h: &Hero, gd: &GameData, ctx: &Context, effs: &[Eff], skill_kind: Option<&str>) -> Core {
    let s = h.stats.as_ref();
    let base = |f: fn(&crate::model::roster::BaseStats) -> f64| s.map(f).unwrap_or(0.0);
    let defs: [(&str, &str, &str, f64); 8] = [
        ("max_hp", "최대 HP", "", base(|s| s.max_hp)),
        ("defense_rating", "회피", "", base(|s| s.dodge) * 100.0),
        ("protection_rating", "방어", "%", base(|s| s.prot) * 100.0),
        ("speed_rating", "속도", "", base(|s| s.speed)),
        ("attack_rating", "명중 보정", "", class_weapon_atk(h, gd) * 100.0),
        ("crit_chance", "치명", "%", base(|s| s.crit) * 100.0),
        ("damage_low", "최소 피해", "", base(|s| s.dmg_low)),
        ("damage_high", "최대 피해", "", base(|s| s.dmg_high)),
    ];

    // Max HP first: HP-ratio rules need it.
    let hp_base = defs[0].3;
    let mut lines: Vec<StatLine> = Vec::new();
    for (key, label, unit, b) in defs {
        let max_hp_now = lines.first().map(|l| l.value).unwrap_or(hp_base);
        let mut add = 0.0;
        let mut mult = 0.0;
        let mut parts = Vec::new();
        for e in effs.iter().filter(|e| e.buff.stat_sub_type == key) {
            if eval(&e.buff, h, ctx, max_hp_now, skill_kind) != Applies::Yes {
                continue;
            }
            match e.buff.stat_type.as_str() {
                "combat_stat_add" => {
                    add += if key == "max_hp" || key.starts_with("damage") { e.buff.amount } else { pts(e.buff.amount) };
                }
                "combat_stat_multiply" => mult += e.buff.amount,
                _ => continue,
            }
            parts.push(Part { source: e.source.clone(), text: gd.describe(&e.buff) });
        }
        // Torchlight bracket bonuses
        if ctx.in_raid {
            if let Some(d) = ctx.torch.and_then(|t| gd.rules.darkness_for(t)) {
                let (bonus, what) = match key {
                    "defense_rating" => (d.player_def_increase, "회피"),
                    "crit_chance" => (d.player_crit_increase, "치명"),
                    _ => (0.0, ""),
                };
                if bonus != 0.0 {
                    add += bonus;
                    let lvl = crate::model::raid::torch_level(ctx.torch.unwrap_or(0.0));
                    parts.push(Part { source: format!("횃불 ({lvl})"), text: format!("{what} +{}", fmt_num(bonus)) });
                }
            }
        }
        let value = (b + add) * (1.0 + mult);
        lines.push(StatLine { key: key.into(), label: label.into(), base: b, value, unit: unit.into(), parts });
    }
    let v = |i: usize| lines[i].value;
    Core {
        max_hp: v(0),
        acc: v(4),
        crit: v(5),
        dmg_low: v(6),
        dmg_high: v(7),
        lines,
    }
}

fn class_weapon_atk(h: &Hero, gd: &GameData) -> f64 {
    gd.heroes
        .get(&h.class.id)
        .and_then(|c| c.weapons.get(h.weapon_rank as usize))
        .map(|w| w.atk)
        .unwrap_or(0.0)
}

/// "21" -> "1·2열"
fn ranks(s: &str) -> String {
    let mut d: Vec<char> = s.chars().filter(|c| c.is_ascii_digit()).collect();
    d.sort();
    d.dedup();
    let v: Vec<String> = d.iter().map(|c| c.to_string()).collect();
    if v.is_empty() { String::new() } else { format!("{}열", v.join("·")) }
}

fn target_label(t: &str) -> String {
    if t.is_empty() {
        return "자신".into();
    }
    if let Some(r) = t.strip_prefix('@') {
        let all = r.trim_start_matches('~');
        return if r.starts_with('~') || all.len() >= 4 { format!("아군 {} 전체", ranks(all)) } else { format!("아군 {}", ranks(all)) };
    }
    if let Some(r) = t.strip_prefix('~') {
        return format!("적 {} 전체", ranks(r));
    }
    format!("적 {}", ranks(t))
}

fn skill_stats(h: &Hero, gd: &GameData, ctx: &Context, effs: &[Eff]) -> Vec<SkillStats> {
    let Some(class) = gd.heroes.get(&h.class.id) else { return Vec::new() };
    let heal_mult: f64 = effs
        .iter()
        .filter(|e| e.buff.stat_type == "hp_heal_percent" && eval(&e.buff, h, ctx, 0.0, None) == Applies::Yes)
        .map(|e| e.buff.amount)
        .sum();
    h.combat_skills
        .iter()
        .filter_map(|sk| {
            let lvl: &SkillLevel = class.skill(&sk.id, sk.level)?;
            let kind = lvl.kind.as_str();
            let core = core_stats(h, gd, ctx, effs, Some(kind));
            let attacks = lvl.atk.is_some() && !lvl.target.starts_with('@') && !lvl.target.is_empty();
            Some(SkillStats {
                id: sk.id.clone(),
                name: sk.name.clone(),
                level: sk.level,
                kind: match kind {
                    "melee" => "근접",
                    "ranged" => "원거리",
                    _ => "",
                }
                .into(),
                accuracy: attacks.then(|| lvl.atk.unwrap_or(0.0) * 100.0 + core.acc),
                crit: attacks.then(|| (lvl.crit.unwrap_or(0.0) * 100.0 + core.crit).clamp(0.0, 100.0)),
                dmg_low: attacks.then(|| core.dmg_low * (1.0 + lvl.dmg.unwrap_or(0.0))),
                dmg_high: attacks.then(|| core.dmg_high * (1.0 + lvl.dmg.unwrap_or(0.0))),
                dmg_mod: if attacks { lvl.dmg } else { None },
                heal: lvl.heal.map(|(a, b)| (a * (1.0 + heal_mult), b * (1.0 + heal_mult))),
                launch: ranks(&lvl.launch),
                target: target_label(&lvl.target),
            })
        })
        .collect()
}

pub fn compute(h: &Hero, gd: &GameData, ctx: &Context) -> FinalStats {
    let effs = collect(h, gd);
    let core = core_stats(h, gd, ctx, &effs, None);

    // Resistances: base + Σ resistance buffs (percentage points)
    let mut resistances = Vec::new();
    for r in &h.resistances {
        let mut add = 0.0;
        let mut parts = Vec::new();
        for e in effs.iter().filter(|e| e.buff.stat_type == "resistance" && e.buff.stat_sub_type == r.id) {
            if eval(&e.buff, h, ctx, core.max_hp, None) == Applies::Yes {
                add += e.buff.amount * 100.0;
                parts.push(Part { source: e.source.clone(), text: gd.describe(&e.buff) });
            }
        }
        resistances.push(StatLine {
            key: r.id.clone(),
            label: r.name.clone(),
            base: r.value * 100.0,
            value: r.value * 100.0 + add,
            unit: "%".into(),
            parts,
        });
    }

    // Extras: everything that isn't a core combat stat or resistance, summed per stat.
    let mut extras_acc: Vec<(String, String, f64, Vec<String>)> = Vec::new();
    let mut conditional = Vec::new();
    for e in &effs {
        let is_core = matches!(e.buff.stat_type.as_str(), "combat_stat_add" | "combat_stat_multiply");
        let is_res = e.buff.stat_type == "resistance";
        match eval(&e.buff, h, ctx, core.max_hp, None) {
            Applies::Conditional => {
                // damage_low/damage_high pairs render identically; keep one.
                let p = Part { source: e.source.clone(), text: gd.describe(&e.buff) };
                if !conditional.contains(&p) {
                    conditional.push(p);
                }
            }
            Applies::Yes if !is_core && !is_res => {
                match extras_acc.iter_mut().find(|x| x.0 == e.buff.stat_type && x.1 == e.buff.stat_sub_type) {
                    Some(x) => {
                        x.2 += e.buff.amount;
                        x.3.push(e.source.clone());
                    }
                    None => extras_acc.push((e.buff.stat_type.clone(), e.buff.stat_sub_type.clone(), e.buff.amount, vec![e.source.clone()])),
                }
            }
            _ => {}
        }
    }
    let extras = extras_acc
        .into_iter()
        .filter(|x| x.2 != 0.0)
        .map(|(st, sub, amount, sources)| {
            let b = Buff { stat_type: st, stat_sub_type: sub, amount, ..Default::default() };
            let mut srcs = sources;
            srcs.dedup();
            Part { source: srcs.join(", "), text: gd.describe(&b) }
        })
        .collect();

    // Skills' own target-conditional bonuses ("강타: 피해 +15% (불경 상대)")
    if let Some(class) = gd.heroes.get(&h.class.id) {
        for sk in &h.combat_skills {
            if let Some(lvl) = class.skill(&sk.id, sk.level) {
                for e in skill_effs(gd, lvl, &sk.name) {
                    let p = Part { source: e.source.clone(), text: gd.describe(&e.buff) };
                    if !conditional.contains(&p) {
                        conditional.push(p);
                    }
                }
            }
        }
    }

    // Runtime buffs whose numeric codes aren't decoded yet: show them raw.
    for a in &h.active_buffs {
        if runtime_stat_type(a.stat_type).is_none() || runtime_rule(a.rule).is_none() {
            let sub = if a.stat_sub_type.is_empty() { String::new() } else { format!(".{}", a.stat_sub_type) };
            conditional.push(Part {
                source: "미해독 효과".into(),
                text: format!("코드 {}{} {:+} (조건 코드 {}, {}턴)", a.stat_type, sub, a.amount, a.rule, a.duration),
            });
        }
    }

    FinalStats {
        context: ctx.label(),
        skills: skill_stats(h, gd, ctx, &effs),
        stats: core.lines,
        resistances,
        extras,
        conditional,
    }
}

pub mod advice;
pub mod battle;
pub mod combat;

#[cfg(test)]
mod combat_tests;
#[cfg(test)]
mod tests;
