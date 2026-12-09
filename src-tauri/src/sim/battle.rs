//! Monte Carlo battle engine: plays the current battle to the end many times
//! to compare the acting hero's options.
//!
//! Modelled: initiative (speed + 1d8), stun skip, bleed/blight ticks, timed
//! debuffs, marks, push/pull, corpses, death's door + death blow, stress from
//! skills/crits, heart attacks at 200 stress, size-2 monsters, monster AI from
//! `monster_brains.json`. Not modelled (flagged as warnings): guard, riposte,
//! stealth, summons, items, retreat, afflicted behaviour.

use std::collections::HashMap;

use super::{Context, Target, attack_vs, stat_sum};
use crate::gamedata::GameData;
use crate::gamedata::brains::Brain;
use crate::gamedata::effects::{EffectDef, EffectKind};
use crate::model::GameState;

// ------------------------------------------------------------------ rng ----

/// Small deterministic RNG (xorshift64*), so results are reproducible per seed.
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in [0, 1)
    pub fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform integer in [lo, hi]
    pub fn int(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn pick(&mut self, weights: &[f64]) -> Option<usize> {
        let total: f64 = weights.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let mut r = self.f() * total;
        for (i, w) in weights.iter().enumerate() {
            if r < *w {
                return Some(i);
            }
            r -= w;
        }
        Some(weights.len() - 1)
    }
}

// --------------------------------------------------------------- static ----

const CRIT_MULT: f64 = 1.5;
const CRIT_EFFECT_BONUS: f64 = 0.2;
const MONSTER_CRIT_STRESS: f64 = 10.0;
const HERO_CRIT_RELIEF: f64 = 3.0;
const DEATHS_DOOR_STRESS: f64 = 8.0;
const MAX_ROUNDS: i64 = 25;

#[derive(Debug, Clone, Copy, PartialEq)]
enum ModStat {
    Acc,
    Dodge,
    Prot,
    Dmg,
    Speed,
    Crit,
    StressRecv,
}

#[derive(Debug, Clone)]
enum SEff {
    Stun,
    Dot { dmg: f64, turns: u32 },
    Push(i32),
    Mark(u32),
    Mods(Vec<(ModStat, f64)>, u32),
    Stress(f64),
    HealStress(f64),
}

#[derive(Debug, Clone)]
struct SEffect {
    eff: SEff,
    chance: f64,
    resist: Option<usize>,
}

#[derive(Debug, Clone)]
struct SSkill {
    id: String,
    name: String,
    launch: Vec<u32>,
    ranks: Vec<u32>,
    aoe: bool,
    ally: bool,
    self_only: bool,
    is_attack: bool,
    /// Per opponent static index for heroes; a single entry for monsters
    acc: Vec<f64>,
    crit: Vec<f64>,
    factor: Vec<f64>,
    lo: f64,
    hi: f64,
    effects: Vec<SEffect>,
    heal: Option<(f64, f64)>,
    weight: f64,
}

#[derive(Debug, Clone)]
struct SUnit {
    hero: bool,
    key: String,
    name: String,
    skills: Vec<SSkill>,
    brain: Option<Brain>,
    corpse_hp: Option<f64>,
    turns_per_round: u32,
    stress_mult: f64,
    max_hp: f64,
}

// Resistance slots
const R_STUN: usize = 0;
const R_BLEED: usize = 1;
const R_POISON: usize = 2;
const R_MOVE: usize = 3;
const R_DEBUFF: usize = 4;
const R_DEATHBLOW: usize = 5;

fn resist_slot(k: EffectKind) -> Option<usize> {
    match k {
        EffectKind::Stun => Some(R_STUN),
        EffectKind::Bleed => Some(R_BLEED),
        EffectKind::Blight => Some(R_POISON),
        EffectKind::Move => Some(R_MOVE),
        EffectKind::Debuff => Some(R_DEBUFF),
        _ => None,
    }
}

// -------------------------------------------------------------- dynamic ----

#[derive(Debug, Clone)]
struct Unit {
    s: usize,
    hp: f64,
    stress: f64,
    rank: u32,
    size: u32,
    speed: f64,
    dodge: f64,
    prot: f64,
    res: [f64; 6],
    alive: bool,
    corpse: bool,
    dd: bool,
    stunned: bool,
    dots: Vec<(f64, u32)>,
    mods: Vec<(ModStat, f64, u32)>,
    marked: u32,
}

impl Unit {
    fn active(&self) -> bool {
        self.alive && !self.corpse
    }
    fn modsum(&self, m: ModStat) -> f64 {
        self.mods.iter().filter(|x| x.0 == m).map(|x| x.1).sum()
    }
    fn occupies(&self, r: u32) -> bool {
        r >= self.rank && r < self.rank + self.size.max(1)
    }
}

#[derive(Debug, Clone)]
pub struct Sim {
    units: Vec<Unit>,
    round: i64,
    queue: Vec<usize>,
}

pub struct Setup {
    statics: Vec<SUnit>,
    /// Static index of each enemy (opponent index for hero skill tables)
    enemy_slot: HashMap<usize, usize>,
    pub start: Sim,
    /// Unit index of the unit whose turn it is
    pub actor: Option<usize>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Skill { skill: usize, target: Option<usize> },
    Move(i32),
    Pass,
}

#[derive(Debug, Clone, Default)]
pub struct Outcome {
    pub win: bool,
    pub deaths: u32,
    pub dd_entries: u32,
    pub hp_loss: f64,
    pub stress_gain: f64,
    pub rounds: f64,
}

// --------------------------------------------------------------- set-up ----

fn rank_digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn parse_effect(e: &EffectDef, chance_bonus: f64, gd: &GameData) -> Option<SEffect> {
    let k = e.kind();
    let turns = e.num("duration").unwrap_or(3.0).max(1.0) as u32;
    let eff = match k {
        EffectKind::Stun => SEff::Stun,
        EffectKind::Bleed => SEff::Dot { dmg: e.num("dotBleed")?, turns },
        EffectKind::Blight => SEff::Dot { dmg: e.num("dotPoison")?, turns },
        EffectKind::Move => SEff::Push(e.num("push").map(|v| v as i32).unwrap_or(0) - e.num("pull").map(|v| v as i32).unwrap_or(0)),
        EffectKind::Mark => SEff::Mark(turns),
        EffectKind::Stress => SEff::Stress(e.num("stress")?),
        EffectKind::Debuff => {
            let mut mods: Vec<(ModStat, f64)> = e
                .stat_changes()
                .into_iter()
                .filter_map(|(_, sub, v)| mod_stat(sub).map(|m| (m, v)))
                .collect();
            for id in e.str("buff_ids").into_iter() {
                if let Some(b) = gd.buffs.get(id) {
                    let m = if b.stat_type == "stress_dmg_received_percent" { Some(ModStat::StressRecv) } else { mod_stat(&b.stat_sub_type) };
                    if let Some(m) = m {
                        mods.push((m, b.amount));
                    }
                }
            }
            if mods.is_empty() {
                return None;
            }
            SEff::Mods(mods, turns)
        }
        EffectKind::Other if e.has("healstress") => SEff::HealStress(e.num("healstress")?),
        _ => return None,
    };
    Some(SEffect { eff, chance: e.chance() + chance_bonus, resist: resist_slot(k) })
}

fn mod_stat(sub: &str) -> Option<ModStat> {
    match sub {
        "attack_rating" => Some(ModStat::Acc),
        "defense_rating" => Some(ModStat::Dodge),
        "protection_rating" => Some(ModStat::Prot),
        "damage_low" => Some(ModStat::Dmg), // damage_high is the same value; counted once
        "speed_rating" => Some(ModStat::Speed),
        "crit_chance" => Some(ModStat::Crit),
        _ => None,
    }
}

fn final_stat(h: &crate::model::Hero, key: &str) -> f64 {
    h.final_stats
        .as_ref()
        .and_then(|f| f.stats.iter().chain(&f.resistances).find(|s| s.key == key))
        .map(|s| s.value)
        .unwrap_or(0.0)
}

/// Builds the engine state from the current game state (None outside battle).
pub fn setup(state: &GameState, gd: &GameData) -> Option<Setup> {
    let raid = state.raid.as_ref()?;
    let battle = raid.battle.as_ref()?;
    let combat = state.combat.as_ref()?;
    let darkness = gd.rules.darkness_for(raid.torch).cloned().unwrap_or_default();
    let mut warnings = Vec::new();

    let mut statics: Vec<SUnit> = Vec::new();
    let mut units: Vec<Unit> = Vec::new();
    let mut enemy_slot = HashMap::new();

    // Enemies first so hero skill tables can index them.
    let enemy_units: Vec<usize> = (0..battle.enemies.len()).collect();
    for (i, e) in battle.enemies.iter().enumerate() {
        let def = gd.monsters.get(&e.class);
        let ec = &combat.enemies[i];
        let mut skills = Vec::new();
        if let Some(m) = def {
            let brain = gd.brains.get(&e.class);
            for ms in &m.skills {
                let effects: Vec<SEffect> = ms
                    .effects
                    .iter()
                    .filter_map(|n| gd.effects.get(n))
                    .inspect(|ef| {
                        for f in ["summon_monsters", "guard", "riposte", "stealth", "shuffleparty", "shuffletarget"] {
                            if ef.has(f) {
                                let w = format!("{}: {} 효과는 시뮬레이션하지 않습니다", e.name, f);
                                if !warnings.contains(&w) {
                                    warnings.push(w);
                                }
                            }
                        }
                    })
                    .filter(|ef| !ef.is_performer() && ef.on_hit())
                    .filter_map(|ef| parse_effect(ef, 0.0, gd))
                    .collect();
                let (lo, hi) = ms.dmg.unwrap_or((0.0, 0.0));
                let ally = ms.target.contains('@');
                skills.push(SSkill {
                    id: ms.id.clone(),
                    name: gd.monster_skill_name(&ms.id).unwrap_or_else(|| ms.id.clone()),
                    launch: rank_digits(&ms.launch),
                    ranks: rank_digits(&ms.target),
                    aoe: ms.target.contains('~'),
                    ally,
                    self_only: ms.target.is_empty(),
                    is_attack: ms.atk.is_some() && ms.dmg.is_some() && !ally && !ms.target.is_empty(),
                    acc: vec![ms.atk.unwrap_or(0.0) * 100.0 + darkness.monster_attack_increase],
                    crit: vec![if ms.crit_valid { (ms.crit * 100.0 + darkness.monster_crit_increase) / 100.0 } else { 0.0 }],
                    factor: vec![1.0 + darkness.monster_damage_increase / 100.0],
                    lo,
                    hi,
                    effects,
                    heal: None,
                    weight: brain.and_then(|b| b.skill_weights.get(&ms.id)).copied().unwrap_or(1.0),
                });
            }
        }
        let corpse_hp = def
            .and_then(|m| m.corpse_class.as_ref())
            .and_then(|c| gd.monsters.get(c))
            .map(|c| c.hp)
            .filter(|_| !e.corpse);
        enemy_slot.insert(i, statics.len());
        statics.push(SUnit {
            hero: false,
            key: i.to_string(),
            name: e.name.clone(),
            skills,
            brain: gd.brains.get(&e.class).cloned(),
            corpse_hp,
            turns_per_round: def.map(|m| m.turns_per_round.max(1)).unwrap_or(1),
            stress_mult: 1.0,
            max_hp: e.max_hp.unwrap_or(e.hp),
        });
        let r = |k: &str| def.and_then(|m| m.resist.get(k)).copied().unwrap_or(0.0);
        units.push(Unit {
            s: statics.len() - 1,
            hp: e.hp,
            stress: 0.0,
            rank: e.rank,
            size: e.size.max(1),
            speed: ec.speed,
            dodge: ec.dodge,
            prot: ec.prot / 100.0,
            res: [r("stun"), r("bleed"), r("poison"), r("move"), r("debuff"), 0.0],
            alive: true,
            corpse: e.corpse,
            dd: false,
            stunned: e.stunned,
            dots: Vec::new(),
            mods: Vec::new(),
            marked: 0,
        });
    }

    // Heroes
    for (pos, id) in raid.party.iter().enumerate() {
        let Some(h) = state.heroes.iter().find(|h| h.id == *id) else { continue };
        let rank = pos as u32 + 1;
        let base_ctx = Context {
            in_raid: true,
            torch: Some(raid.torch),
            rank: Some(rank as usize),
            dungeon: Some(raid.dungeon.id.clone()),
            in_corridor: raid.map.as_ref().map(|m| !m.location_is_room),
            target: None,
        };
        let class = gd.heroes.get(&h.class.id);
        let mut skills = Vec::new();
        for sk in &h.combat_skills {
            let Some(lvl) = class.and_then(|c| c.skill(&sk.id, sk.level)) else { continue };
            let ally = lvl.target.contains('@');
            let is_attack = lvl.atk.is_some() && !ally && !lvl.target.is_empty();
            let (mut acc, mut crit, mut factor) = (Vec::new(), Vec::new(), Vec::new());
            for &ei in &enemy_units {
                let e = &battle.enemies[ei];
                let tdef = gd.monsters.get(&e.class);
                let ctx = Context {
                    target: Some(Target {
                        types: tdef.map(|m| m.types.clone()).unwrap_or_default(),
                        size: e.size,
                        first_round: battle.round == 0,
                        tagged: Some(false),
                    }),
                    ..base_ctx.clone()
                };
                let a = attack_vs(h, gd, &ctx, lvl, &sk.name);
                acc.push(a.accuracy);
                crit.push(a.crit / 100.0);
                factor.push(a.dmg_factor);
            }
            let effects = lvl
                .effects
                .iter()
                .filter_map(|n| gd.effects.get(n))
                .filter(|ef| ef.on_hit() && (!ef.is_performer() || ef.has("healstress")))
                .filter_map(|ef| {
                    let bonus = ef.kind().chance_stat().map(|s| stat_sum(h, gd, &base_ctx, s)).unwrap_or(0.0);
                    parse_effect(ef, bonus, gd)
                })
                .collect();
            let base = h.stats.as_ref();
            skills.push(SSkill {
                id: sk.id.clone(),
                name: sk.name.clone(),
                launch: rank_digits(&lvl.launch),
                ranks: rank_digits(&lvl.target),
                aoe: lvl.target.contains('~') || (ally && rank_digits(&lvl.target).len() >= 4 && lvl.heal.is_none()),
                ally,
                self_only: lvl.target.is_empty(),
                is_attack,
                acc,
                crit,
                factor,
                lo: base.map(|b| b.dmg_low).unwrap_or(0.0),
                hi: base.map(|b| b.dmg_high).unwrap_or(0.0),
                effects,
                heal: lvl.heal,
                weight: 1.0,
            });
        }
        let stress_mult = (1.0 + stat_sum(h, gd, &base_ctx, "stress_dmg_received_percent") + darkness.stress_damage_increase / 100.0).max(0.0);
        let max_hp = final_stat(h, "max_hp");
        statics.push(SUnit {
            hero: true,
            key: h.id.clone(),
            name: h.name.clone(),
            skills,
            brain: None,
            corpse_hp: None,
            turns_per_round: 1,
            stress_mult,
            max_hp,
        });
        let r = |k: &str| final_stat(h, k) / 100.0;
        units.push(Unit {
            s: statics.len() - 1,
            hp: h.hp,
            stress: h.stress,
            rank,
            size: 1,
            speed: final_stat(h, "speed_rating"),
            dodge: final_stat(h, "defense_rating"),
            prot: (final_stat(h, "protection_rating") / 100.0).clamp(0.0, 0.95),
            res: [r("stun"), r("bleed"), r("poison"), r("move"), r("debuff"), r("death_blow")],
            alive: true,
            corpse: false,
            dd: h.hp <= 0.0,
            stunned: false,
            dots: Vec::new(),
            mods: Vec::new(),
            marked: 0,
        });
    }

    // Remaining turn order this round, starting with the current actor.
    let unit_of = |t: &crate::model::raid::TurnEntry| -> Option<usize> {
        units.iter().position(|u| statics[u.s].hero == t.is_hero && statics[u.s].key == t.id)
    };
    // Units still to act this round (dead ones are skipped by the engine).
    let queue: Vec<usize> = match battle.next_turn {
        Some(n) => battle.turn_order.iter().skip(n).filter_map(unit_of).collect(),
        None => Vec::new(),
    };
    let actor = queue.iter().copied().find(|&u| units[u].alive && !units[u].corpse);

    Some(Setup {
        statics,
        enemy_slot,
        start: Sim { units, round: battle.round.max(1), queue },
        actor,
        warnings,
    })
}

// --------------------------------------------------------------- engine ----

impl Setup {
    pub fn unit_name(&self, u: usize) -> &str {
        &self.statics[self.start.units[u].s].name
    }
    pub fn is_hero(&self, u: usize) -> bool {
        self.statics[self.start.units[u].s].hero
    }
    pub fn hero_key(&self, u: usize) -> &str {
        &self.statics[self.start.units[u].s].key
    }
    pub fn skill_name(&self, u: usize, s: usize) -> &str {
        &self.statics[self.start.units[u].s].skills[s].name
    }
    pub fn skill_id(&self, u: usize, s: usize) -> &str {
        &self.statics[self.start.units[u].s].skills[s].id
    }
    pub fn start_rank(&self, u: usize) -> u32 {
        self.start.units[u].rank
    }
    pub fn is_stunned(&self, u: usize) -> bool {
        self.start.units[u].stunned
    }

    /// Every distinct option for unit `u` in the start state.
    pub fn candidates(&self, u: usize) -> Vec<Action> {
        let sim = &self.start;
        let mut out = Vec::new();
        for (si, sk) in self.statics[sim.units[u].s].skills.iter().enumerate() {
            if !sk.launch.contains(&sim.units[u].rank) {
                continue;
            }
            let targets = self.targets(sim, u, si);
            if targets.is_empty() {
                continue;
            }
            if sk.aoe || sk.self_only {
                out.push(Action::Skill { skill: si, target: None });
            } else {
                for t in targets {
                    out.push(Action::Skill { skill: si, target: Some(t) });
                }
            }
        }
        let side_len = sim.units.iter().filter(|x| x.active() && self.statics[x.s].hero == self.statics[sim.units[u].s].hero).count() as u32;
        if sim.units[u].rank > 1 {
            out.push(Action::Move(-1));
        }
        if sim.units[u].rank < side_len {
            out.push(Action::Move(1));
        }
        out.push(Action::Pass);
        out
    }

    fn targets(&self, sim: &Sim, u: usize, si: usize) -> Vec<usize> {
        let me = &sim.units[u];
        let st = &self.statics[me.s];
        let sk = &st.skills[si];
        if sk.self_only {
            return vec![u];
        }
        sim.units
            .iter()
            .enumerate()
            .filter(|(_, t)| t.alive)
            .filter(|(_, t)| {
                let same_side = self.statics[t.s].hero == st.hero;
                if sk.ally { same_side && !t.corpse } else { !same_side && (st.hero || !t.corpse) }
            })
            .filter(|(_, t)| sk.ranks.is_empty() || sk.ranks.iter().any(|r| t.occupies(*r)))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn run(&self, first: Action, seed: u64) -> Outcome {
        let mut sim = self.start.clone();
        let mut rng = Rng::new(seed);
        let start_hp: Vec<f64> = sim.units.iter().map(|u| u.hp).collect();
        let start_stress: Vec<f64> = sim.units.iter().map(|u| u.stress).collect();
        let mut out = Outcome::default();
        let start_round = sim.round;
        // Saves are taken before the next actor's turn starts, so its DOTs and
        // stun are processed normally before the forced first action.
        let mut forced = self.actor.map(|a| (a, first));

        loop {
            if let Some(win) = self.ended(&sim) {
                out.win = win;
                break;
            }
            if sim.round - start_round >= MAX_ROUNDS {
                break;
            }
            if sim.queue.is_empty() {
                sim.round += 1;
                self.roll_initiative(&mut sim, &mut rng);
                continue;
            }
            let a = sim.queue.remove(0);
            if !sim.units[a].active() {
                continue;
            }
            // Start of turn: damage over time, then stun check
            let tick: f64 = sim.units[a].dots.iter().map(|d| d.0).sum();
            sim.units[a].dots.retain_mut(|d| {
                d.1 -= 1;
                d.1 > 0
            });
            let is_forced = forced.is_some_and(|(fa, _)| fa == a);
            if tick > 0.0 {
                self.damage(&mut sim, a, tick, false, &mut rng, &mut out);
                if !sim.units[a].active() {
                    if is_forced {
                        forced = None;
                    }
                    continue;
                }
            }
            if sim.units[a].stunned {
                sim.units[a].stunned = false;
                self.end_turn(&mut sim, a);
                if is_forced {
                    forced = None;
                }
                continue;
            }
            let action = if is_forced {
                forced.take().map(|f| f.1).unwrap_or(Action::Pass)
            } else if self.statics[sim.units[a].s].hero {
                self.hero_policy(&sim, a)
            } else {
                self.monster_policy(&sim, a, &mut rng)
            };
            self.execute(&mut sim, a, action, &mut rng, &mut out);
            self.end_turn(&mut sim, a);
        }

        out.rounds = (sim.round - start_round + 1) as f64;
        for (i, u) in sim.units.iter().enumerate() {
            if self.statics[u.s].hero {
                let end_hp = if u.alive { u.hp } else { 0.0 };
                out.hp_loss += (start_hp[i] - end_hp).max(0.0);
                out.stress_gain += (u.stress - start_stress[i]).max(0.0);
            }
        }
        out
    }

    fn ended(&self, sim: &Sim) -> Option<bool> {
        let heroes = sim.units.iter().any(|u| u.active() && self.statics[u.s].hero);
        let monsters = sim.units.iter().any(|u| u.active() && !self.statics[u.s].hero);
        match (heroes, monsters) {
            (_, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    }

    fn roll_initiative(&self, sim: &mut Sim, rng: &mut Rng) {
        let mut order: Vec<(f64, usize)> = Vec::new();
        for (i, u) in sim.units.iter().enumerate() {
            if u.active() {
                for _ in 0..self.statics[u.s].turns_per_round {
                    order.push((u.speed + u.modsum(ModStat::Speed) + rng.int(1, 8) as f64 + rng.f() * 0.01, i));
                }
            }
        }
        order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        sim.queue = order.into_iter().map(|x| x.1).collect();
    }

    fn end_turn(&self, sim: &mut Sim, a: usize) {
        let u = &mut sim.units[a];
        u.mods.retain_mut(|m| {
            m.2 = m.2.saturating_sub(1);
            m.2 > 0
        });
        u.marked = u.marked.saturating_sub(1);
    }

    fn hit_chance(acc: f64, t: &Unit) -> f64 {
        let h = ((acc - t.dodge - t.modsum(ModStat::Dodge) * 100.0) / 100.0).clamp(0.0, 1.0);
        if h >= 0.95 { 1.0 } else { h }
    }

    fn execute(&self, sim: &mut Sim, a: usize, action: Action, rng: &mut Rng, out: &mut Outcome) {
        match action {
            Action::Pass => {}
            Action::Move(d) => self.shift(sim, a, d),
            Action::Skill { skill, target } => {
                let st = &self.statics[sim.units[a].s];
                let sk = &st.skills[skill];
                if !sk.launch.contains(&sim.units[a].rank) {
                    return;
                }
                let valid = self.targets(sim, a, skill);
                let targets: Vec<usize> = if sk.aoe || sk.self_only {
                    valid
                } else {
                    match target.filter(|t| valid.contains(t)).or_else(|| valid.first().copied()) {
                        Some(t) => vec![t],
                        None => return,
                    }
                };
                for t in targets {
                    if sk.ally || sk.self_only {
                        self.support(sim, a, t, sk, rng);
                    } else if sk.is_attack {
                        self.attack(sim, a, t, sk, rng, out);
                    }
                }
            }
        }
    }

    fn opp_index(&self, sim: &Sim, t: usize, hero_attacker: bool) -> usize {
        if hero_attacker { *self.enemy_slot.get(&sim.units[t].s).unwrap_or(&0) } else { 0 }
    }

    fn attack(&self, sim: &mut Sim, a: usize, t: usize, sk: &SSkill, rng: &mut Rng, out: &mut Outcome) {
        let hero_attacker = self.statics[sim.units[a].s].hero;
        let oi = self.opp_index(sim, t, hero_attacker).min(sk.acc.len().saturating_sub(1));
        let acc = sk.acc[oi] + sim.units[a].modsum(ModStat::Acc) * 100.0;
        if rng.f() >= Self::hit_chance(acc, &sim.units[t]) {
            return;
        }
        let crit_p = (sk.crit[oi] + sim.units[a].modsum(ModStat::Crit)).clamp(0.0, 1.0);
        let crit = rng.f() < crit_p;
        // Type bonuses don't apply to corpses
        let factor = if sim.units[t].corpse && hero_attacker { sk.factor.iter().cloned().fold(f64::MAX, f64::min) } else { sk.factor[oi] };
        let dmg_mod = 1.0 + sim.units[a].modsum(ModStat::Dmg);
        let prot = (sim.units[t].prot + sim.units[t].modsum(ModStat::Prot)).clamp(0.0, 0.95);
        let roll = if crit { sk.hi * CRIT_MULT } else { rng.int(sk.lo.round() as i64, sk.hi.round() as i64) as f64 };
        let dmg = (roll * factor * dmg_mod * (1.0 - prot)).round().max(0.0);
        self.damage(sim, t, dmg, true, rng, out);

        if crit {
            if hero_attacker {
                sim.units[a].stress = (sim.units[a].stress - HERO_CRIT_RELIEF).max(0.0);
            } else if self.statics[sim.units[t].s].hero {
                self.stress(sim, t, MONSTER_CRIT_STRESS, rng, out);
            }
        }
        for e in &sk.effects {
            if !sim.units[t].alive {
                break;
            }
            let resist = e.resist.map(|r| sim.units[t].res[r]).unwrap_or(0.0);
            let p = (e.chance + if crit { CRIT_EFFECT_BONUS } else { 0.0 } - resist).clamp(0.0, 1.0);
            if e.resist.is_some() && rng.f() >= p {
                continue;
            }
            match &e.eff {
                SEff::Stun => sim.units[t].stunned = true,
                SEff::Dot { dmg, turns } => sim.units[t].dots.push((*dmg, *turns)),
                SEff::Push(n) => self.shift(sim, t, *n),
                SEff::Mark(n) => sim.units[t].marked = *n,
                SEff::Mods(m, turns) => {
                    for (s, v) in m {
                        sim.units[t].mods.push((*s, *v, *turns));
                    }
                }
                SEff::Stress(n) => {
                    if self.statics[sim.units[t].s].hero {
                        self.stress(sim, t, *n, rng, out);
                    }
                }
                SEff::HealStress(n) => sim.units[a].stress = (sim.units[a].stress - n).max(0.0),
            }
        }
    }

    fn support(&self, sim: &mut Sim, a: usize, t: usize, sk: &SSkill, rng: &mut Rng) {
        if let Some((lo, hi)) = sk.heal {
            let amount = rng.int(lo.round() as i64, hi.round() as i64) as f64;
            let max = self.statics[sim.units[t].s].max_hp.max(1.0);
            let u = &mut sim.units[t];
            u.hp = (u.hp + amount).min(max);
            if u.hp > 0.0 {
                u.dd = false;
            }
        }
        for e in &sk.effects {
            if let SEff::HealStress(n) = e.eff {
                sim.units[t].stress = (sim.units[t].stress - n).max(0.0);
            }
        }
        let _ = a;
    }

    fn stress(&self, sim: &mut Sim, t: usize, amount: f64, rng: &mut Rng, out: &mut Outcome) {
        let mult = self.statics[sim.units[t].s].stress_mult * (1.0 + sim.units[t].modsum(ModStat::StressRecv));
        sim.units[t].stress += amount * mult.max(0.0);
        if sim.units[t].stress >= 200.0 {
            // Heart attack: straight to death's door (or death if already there)
            sim.units[t].stress = 170.0;
            if sim.units[t].dd {
                self.kill(sim, t, out);
            } else {
                sim.units[t].hp = 0.0;
                sim.units[t].dd = true;
                out.dd_entries += 1;
            }
        }
        let _ = rng;
    }

    fn damage(&self, sim: &mut Sim, t: usize, dmg: f64, from_hit: bool, rng: &mut Rng, out: &mut Outcome) {
        if dmg <= 0.0 {
            return;
        }
        if self.statics[sim.units[t].s].hero {
            if sim.units[t].dd {
                // Death blow check
                if rng.f() >= sim.units[t].res[R_DEATHBLOW] {
                    self.kill(sim, t, out);
                }
            } else if sim.units[t].hp - dmg <= 0.0 {
                sim.units[t].hp = 0.0;
                sim.units[t].dd = true;
                out.dd_entries += 1;
                self.stress(sim, t, DEATHS_DOOR_STRESS, rng, out);
            } else {
                sim.units[t].hp -= dmg;
            }
        } else {
            sim.units[t].hp -= dmg;
            if sim.units[t].hp <= 0.0 {
                let corpse_hp = self.statics[sim.units[t].s].corpse_hp;
                match (sim.units[t].corpse, corpse_hp, from_hit) {
                    (false, Some(c), _) => {
                        let u = &mut sim.units[t];
                        u.corpse = true;
                        u.hp = c;
                        u.dodge = -20.0;
                        u.prot = 0.0;
                        u.res = [2.0, 0.0, 0.0, 2.0, 2.0, 0.0];
                        u.dots.clear();
                        u.mods.clear();
                        u.stunned = false;
                    }
                    _ => self.kill(sim, t, out),
                }
            }
        }
    }

    fn kill(&self, sim: &mut Sim, t: usize, out: &mut Outcome) {
        if self.statics[sim.units[t].s].hero && sim.units[t].alive {
            out.deaths += 1;
        }
        sim.units[t].alive = false;
        sim.units[t].hp = 0.0;
        self.compact(sim, self.statics[sim.units[t].s].hero);
    }

    /// Reassigns ranks of one side front-to-back after deaths/moves.
    fn compact(&self, sim: &mut Sim, hero_side: bool) {
        let mut side: Vec<usize> = (0..sim.units.len())
            .filter(|&i| sim.units[i].alive && self.statics[sim.units[i].s].hero == hero_side)
            .collect();
        side.sort_by_key(|&i| sim.units[i].rank);
        let mut r = 1;
        for i in side {
            sim.units[i].rank = r;
            r += sim.units[i].size.max(1);
        }
    }

    /// Moves unit `t` back (`n` > 0) or forward (`n` < 0) by swapping.
    fn shift(&self, sim: &mut Sim, t: usize, n: i32) {
        if n == 0 {
            return;
        }
        let hero_side = self.statics[sim.units[t].s].hero;
        let mut side: Vec<usize> = (0..sim.units.len())
            .filter(|&i| sim.units[i].alive && self.statics[sim.units[i].s].hero == hero_side)
            .collect();
        side.sort_by_key(|&i| sim.units[i].rank);
        let Some(pos) = side.iter().position(|&i| i == t) else { return };
        let new_pos = (pos as i32 + n).clamp(0, side.len() as i32 - 1) as usize;
        let u = side.remove(pos);
        side.insert(new_pos, u);
        let mut r = 1;
        for i in side {
            sim.units[i].rank = r;
            r += sim.units[i].size.max(1);
        }
    }

    // ------------------------------------------------------------ policies

    fn expected_damage(&self, sim: &Sim, a: usize, si: usize, t: usize) -> f64 {
        let sk = &self.statics[sim.units[a].s].skills[si];
        let oi = self.opp_index(sim, t, true).min(sk.acc.len().saturating_sub(1));
        let hit = Self::hit_chance(sk.acc[oi], &sim.units[t]);
        let prot = sim.units[t].prot.clamp(0.0, 0.95);
        hit * (sk.lo + sk.hi) / 2.0 * sk.factor[oi] * (1.0 - prot)
    }

    /// Rollout policy for heroes after the first action: heal a badly hurt
    /// ally, otherwise the attack with the best damage/kill/stun value.
    fn hero_policy(&self, sim: &Sim, a: usize) -> Action {
        let st = &self.statics[sim.units[a].s];
        let rank = sim.units[a].rank;
        // Heal
        let hurt = sim
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.active() && self.statics[u.s].hero)
            .map(|(i, u)| (i, u.hp / self.statics[u.s].max_hp.max(1.0)))
            .filter(|(_, r)| *r < 0.35)
            .min_by(|x, y| x.1.partial_cmp(&y.1).unwrap());
        if let Some((victim, _)) = hurt {
            for (si, sk) in st.skills.iter().enumerate() {
                if sk.heal.is_some() && sk.launch.contains(&rank) && self.targets(sim, a, si).contains(&victim) {
                    return Action::Skill { skill: si, target: Some(victim) };
                }
            }
        }
        let mut best: Option<(f64, Action)> = None;
        for (si, sk) in st.skills.iter().enumerate() {
            if !sk.is_attack || !sk.launch.contains(&rank) {
                continue;
            }
            let targets = self.targets(sim, a, si);
            let score_of = |t: usize| {
                let u = &sim.units[t];
                let e = self.expected_damage(sim, a, si, t);
                let mut s = e + if e >= u.hp { 6.0 } else { 0.0 };
                if sk.effects.iter().any(|x| matches!(x.eff, SEff::Stun)) && !u.stunned && !u.corpse {
                    s += 3.0;
                }
                if u.corpse { s * 0.3 } else { s }
            };
            if sk.aoe {
                let s: f64 = targets.iter().map(|&t| score_of(t)).sum();
                if best.as_ref().is_none_or(|b| s > b.0) {
                    best = Some((s, Action::Skill { skill: si, target: None }));
                }
            } else {
                for t in targets {
                    let s = score_of(t);
                    if best.as_ref().is_none_or(|b| s > b.0) {
                        best = Some((s, Action::Skill { skill: si, target: Some(t) }));
                    }
                }
            }
        }
        best.map(|b| b.1).unwrap_or(Action::Pass)
    }

    /// Monster AI: weighted skill choice, then weighted target choice per brain.
    fn monster_policy(&self, sim: &Sim, a: usize, rng: &mut Rng) -> Action {
        let st = &self.statics[sim.units[a].s];
        let rank = sim.units[a].rank;
        let usable: Vec<usize> = (0..st.skills.len())
            .filter(|&si| st.skills[si].launch.contains(&rank) && !self.targets(sim, a, si).is_empty())
            .collect();
        if usable.is_empty() {
            return Action::Pass;
        }
        let w: Vec<f64> = usable.iter().map(|&si| st.skills[si].weight.max(0.01)).collect();
        let si = usable[rng.pick(&w).unwrap_or(0)];
        let sk = &st.skills[si];
        if sk.aoe || sk.self_only {
            return Action::Skill { skill: si, target: None };
        }
        let targets = self.targets(sim, a, si);
        let lowest = targets.iter().copied().min_by(|x, y| sim.units[*x].hp.partial_cmp(&sim.units[*y].hp).unwrap());
        let most_stressed = targets.iter().copied().max_by(|x, y| sim.units[*x].stress.partial_cmp(&sim.units[*y].stress).unwrap());
        let tw: Vec<f64> = targets
            .iter()
            .map(|&t| {
                let mut w = 1.0;
                if let Some(b) = &st.brain {
                    for d in b.targets.iter().filter(|d| d.skill.is_empty() || d.skill == sk.id) {
                        let hit = match d.kind.as_str() {
                            "marked_target" => sim.units[t].marked > 0,
                            "stunned_target" => sim.units[t].stunned,
                            "health_target" => Some(t) == lowest,
                            "stress_target" => Some(t) == most_stressed,
                            _ => false,
                        };
                        if hit {
                            w += d.weight;
                        }
                    }
                }
                w
            })
            .collect();
        Action::Skill { skill: si, target: Some(targets[rng.pick(&tw).unwrap_or(0)]) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill(acc: f64, lo: f64, hi: f64, effects: Vec<SEffect>) -> SSkill {
        SSkill {
            id: "s".into(),
            name: "s".into(),
            launch: vec![1, 2, 3, 4],
            ranks: vec![1, 2, 3, 4],
            aoe: false,
            ally: false,
            self_only: false,
            is_attack: true,
            acc: vec![acc],
            crit: vec![0.0],
            factor: vec![1.0],
            lo,
            hi,
            effects,
            heal: None,
            weight: 1.0,
        }
    }

    fn unit(s: usize, hp: f64, rank: u32, death_blow: f64) -> Unit {
        Unit {
            s,
            hp,
            stress: 0.0,
            rank,
            size: 1,
            speed: 0.0,
            dodge: 0.0,
            prot: 0.0,
            res: [0.0, 0.0, 0.0, 0.0, 0.0, death_blow],
            alive: true,
            corpse: false,
            dd: false,
            stunned: false,
            dots: Vec::new(),
            mods: Vec::new(),
            marked: 0,
        }
    }

    fn stat(hero: bool, skills: Vec<SSkill>, corpse_hp: Option<f64>) -> SUnit {
        SUnit { hero, key: "k".into(), name: "n".into(), skills, brain: None, corpse_hp, turns_per_round: 1, stress_mult: 1.0, max_hp: 20.0 }
    }

    /// statics: 0 = monster, 1 = hero; units: 0 = monster, 1 = hero (acting)
    fn duel(hero_skill: SSkill, monster_skill: SSkill, monster_hp: f64, corpse: Option<f64>, hero_hp: f64, db: f64) -> Setup {
        Setup {
            statics: vec![stat(false, vec![monster_skill], corpse), stat(true, vec![hero_skill], None)],
            enemy_slot: HashMap::from([(0, 0)]),
            start: Sim { units: vec![unit(0, monster_hp, 1, 0.0), unit(1, hero_hp, 1, db)], round: 1, queue: vec![1, 0] },
            actor: Some(1),
            warnings: vec![],
        }
    }

    #[test]
    fn killing_blow_leaves_corpse_and_wins() {
        let s = duel(skill(1000.0, 50.0, 50.0, vec![]), skill(0.0, 1.0, 1.0, vec![]), 10.0, Some(7.0), 20.0, 0.0);
        let o = s.run(Action::Skill { skill: 0, target: Some(0) }, 1);
        assert!(o.win, "a corpse doesn't count as an enemy");
        assert_eq!(o.rounds, 1.0);
    }

    #[test]
    fn deaths_door_then_death_blow() {
        // Monster always hits for 30; hero (20 HP, 0% death blow resist) passes forever.
        let s = duel(skill(0.0, 0.0, 0.0, vec![]), skill(1000.0, 30.0, 30.0, vec![]), 100.0, None, 20.0, 0.0);
        let o = s.run(Action::Pass, 3);
        assert!(!o.win);
        assert_eq!((o.dd_entries, o.deaths), (1, 1));
        assert!(o.stress_gain >= DEATHS_DOOR_STRESS);
    }

    #[test]
    fn death_blow_resist_keeps_hero_alive() {
        let s = duel(skill(0.0, 0.0, 0.0, vec![]), skill(1000.0, 30.0, 30.0, vec![]), 100.0, None, 20.0, 1.0);
        let o = s.run(Action::Pass, 3);
        assert_eq!(o.deaths, 0, "100% death blow resist never dies (until max rounds)");
        assert_eq!(o.dd_entries, 1);
    }

    #[test]
    fn bleed_ticks_at_turn_start() {
        // The hero's only attack misses (0 acc) but applies nothing; a 3-turn bleed of 5 on a 12 HP monster kills it.
        let mut s = duel(skill(0.0, 0.0, 0.0, vec![]), skill(0.0, 0.0, 0.0, vec![]), 12.0, None, 20.0, 0.0);
        s.start.units[0].dots.push((5.0, 3));
        let o = s.run(Action::Pass, 5);
        assert!(o.win, "bleed 5 × 3 turns >= 12 HP");
    }

    #[test]
    fn push_reorders_ranks() {
        let mut s = duel(skill(0.0, 0.0, 0.0, vec![]), skill(0.0, 0.0, 0.0, vec![]), 10.0, None, 20.0, 0.0);
        s.statics.push(stat(false, vec![], None));
        s.start.units.push(unit(2, 10.0, 2, 0.0));
        s.enemy_slot.insert(2, 2);
        let mut sim = s.start.clone();
        s.shift(&mut sim, 0, 1);
        assert_eq!((sim.units[0].rank, sim.units[2].rank), (2, 1));
    }

    #[test]
    fn rng_is_deterministic_and_uniform() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..100 {
            assert_eq!(a.int(1, 8), b.int(1, 8));
        }
        let mut r = Rng::new(1);
        let mut counts = [0; 8];
        for _ in 0..80_000 {
            counts[(r.int(1, 8) - 1) as usize] += 1;
        }
        assert!(counts.iter().all(|&c| (9_000..11_000).contains(&c)), "{counts:?}");
    }
}
