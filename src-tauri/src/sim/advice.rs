//! Action recommendations: every option of the acting hero is simulated to
//! the end of the battle many times and scored by the chosen preset.

use std::time::Instant;

use serde::Serialize;

use super::battle::{Action, Outcome, Setup, setup};
use crate::gamedata::GameData;
use crate::model::GameState;

/// Total rollouts per recommendation (split across candidates).
const BUDGET: usize = 20_000;
const MIN_PER_CANDIDATE: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Preset {
    /// Minimise deaths and death's door
    #[default]
    Safe,
    Balanced,
    /// Finish quickly
    Fast,
}

impl Preset {
    pub fn parse(s: &str) -> Preset {
        match s {
            "balanced" => Preset::Balanced,
            "fast" => Preset::Fast,
            _ => Preset::Safe,
        }
    }
    pub fn label_id(self) -> &'static str {
        match self {
            Preset::Safe => "safe",
            Preset::Balanced => "balanced",
            Preset::Fast => "fast",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Preset::Safe => "안전 우선",
            Preset::Balanced => "균형",
            Preset::Fast => "속전속결",
        }
    }
    fn score(self, m: &Metrics) -> f64 {
        let (death, dd, hp, stress, rounds) = match self {
            Preset::Safe => (300.0, 60.0, 2.0, 0.5, 0.5),
            Preset::Balanced => (200.0, 30.0, 1.5, 0.4, 2.0),
            Preset::Fast => (150.0, 15.0, 1.0, 0.3, 6.0),
        };
        m.win * 100.0 - m.death * death - m.dd * dd - m.hp_loss * hp - m.stress * stress - m.rounds * rounds
    }
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metrics {
    /// Probability of winning
    pub win: f64,
    /// Probability that at least one hero dies
    pub death: f64,
    /// Probability that a hero enters death's door
    pub dd: f64,
    /// Expected total HP lost by the party
    pub hp_loss: f64,
    /// Expected total stress gained
    pub stress: f64,
    pub rounds: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    /// "강타 → 해골 병사 (2열)"
    pub label: String,
    pub skill_id: Option<String>,
    pub metrics: Metrics,
    pub score: f64,
    /// Short reasons comparing it with the alternatives
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub round: i64,
    pub preset: Preset,
    pub preset_label: String,
    /// Hero whose turn it is (None: an enemy is acting / unknown)
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    /// Best first
    pub candidates: Vec<Candidate>,
    pub sims_per_candidate: usize,
    pub elapsed_ms: u128,
    pub warnings: Vec<String>,
    pub message: Option<String>,
}

fn label(s: &Setup, actor: usize, a: Action) -> (String, Option<String>) {
    match a {
        Action::Pass => ("턴 넘기기".into(), None),
        Action::Move(d) => (if d < 0 { "앞으로 이동".into() } else { "뒤로 이동".into() }, None),
        Action::Skill { skill, target } => {
            let name = s.skill_name(actor, skill).to_string();
            let id = Some(s.skill_id(actor, skill).to_string());
            match target {
                Some(t) if t != actor => {
                    let rank = s.start_rank(t);
                    (format!("{name} → {} ({rank}열)", s.unit_name(t)), id)
                }
                _ => (name, id),
            }
        }
    }
}

fn average(outs: &[Outcome]) -> Metrics {
    let n = outs.len().max(1) as f64;
    Metrics {
        win: outs.iter().filter(|o| o.win).count() as f64 / n,
        death: outs.iter().filter(|o| o.deaths > 0).count() as f64 / n,
        dd: outs.iter().filter(|o| o.dd_entries > 0).count() as f64 / n,
        hp_loss: outs.iter().map(|o| o.hp_loss).sum::<f64>() / n,
        stress: outs.iter().map(|o| o.stress_gain).sum::<f64>() / n,
        rounds: outs.iter().map(|o| o.rounds).sum::<f64>() / n,
    }
}

fn pct(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

fn reasons(c: &Metrics, all: &[Metrics]) -> Vec<String> {
    let n = all.len().max(1) as f64;
    let avg = |f: fn(&Metrics) -> f64| all.iter().map(f).sum::<f64>() / n;
    let mut r = Vec::new();
    let (aw, ad, add, ahp, ast, ar) = (avg(|m| m.win), avg(|m| m.death), avg(|m| m.dd), avg(|m| m.hp_loss), avg(|m| m.stress), avg(|m| m.rounds));
    if c.win - aw >= 0.03 {
        r.push(format!("승률 {} (평균 {})", pct(c.win), pct(aw)));
    }
    if ad - c.death >= 0.02 {
        r.push(format!("사망 위험 {} (평균 {})", pct(c.death), pct(ad)));
    }
    if add - c.dd >= 0.03 {
        r.push(format!("죽음의 문턱 위험 {} (평균 {})", pct(c.dd), pct(add)));
    }
    if ahp - c.hp_loss >= 1.0 {
        r.push(format!("예상 HP 손실 {:.1} (평균 {:.1})", c.hp_loss, ahp));
    }
    if ast - c.stress >= 3.0 {
        r.push(format!("예상 스트레스 +{:.0} (평균 +{:.0})", c.stress, ast));
    }
    if ar - c.rounds >= 0.4 {
        r.push(format!("전투 {:.1}라운드 내 종료 예상 (평균 {:.1})", c.rounds, ar));
    }
    r
}

pub fn recommend(state: &GameState, gd: &GameData, preset: Preset, seed: u64) -> Option<Advice> {
    let t0 = Instant::now();
    let s = setup(state, gd)?;
    let round = state.raid.as_ref().and_then(|r| r.battle.as_ref()).map(|b| b.round).unwrap_or(0);
    let base = |actor_id, actor_name, message: &str| Advice {
        round,
        preset,
        preset_label: preset.label().into(),
        actor_id,
        actor_name,
        candidates: Vec::new(),
        sims_per_candidate: 0,
        elapsed_ms: t0.elapsed().as_millis(),
        warnings: s.warnings.clone(),
        message: Some(message.to_string()),
    };
    let Some(actor) = s.actor else {
        return Some(base(None, None, "이번 라운드가 끝났습니다. 다음 라운드 순서가 정해지면 추천합니다."));
    };
    if !s.is_hero(actor) {
        return Some(base(None, Some(s.unit_name(actor).to_string()), "적 차례입니다. 다음 영웅 차례에 추천합니다."));
    }
    if s.is_stunned(actor) {
        return Some(base(
            Some(s.hero_key(actor).to_string()),
            Some(s.unit_name(actor).to_string()),
            "기절 상태라 이번 차례는 건너뜁니다.",
        ));
    }

    let cands = s.candidates(actor);
    let per = (BUDGET / cands.len().max(1)).max(MIN_PER_CANDIDATE);
    let metrics: Vec<Metrics> = cands
        .iter()
        .enumerate()
        .map(|(ci, &a)| {
            // Common random numbers: the same seeds for every candidate reduce noise.
            let _ = ci;
            let outs: Vec<Outcome> = (0..per).map(|k| s.run(a, seed.wrapping_add(k as u64 * 7919))).collect();
            average(&outs)
        })
        .collect();

    let mut list: Vec<Candidate> = cands
        .iter()
        .zip(&metrics)
        .map(|(&a, m)| {
            let (label, skill_id) = label(&s, actor, a);
            Candidate { label, skill_id, metrics: m.clone(), score: preset.score(m), reasons: reasons(m, &metrics) }
        })
        .collect();
    list.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    Some(Advice {
        round,
        preset,
        preset_label: preset.label().into(),
        actor_id: Some(s.hero_key(actor).to_string()),
        actor_name: Some(s.unit_name(actor).to_string()),
        candidates: list,
        sims_per_candidate: per,
        elapsed_ms: t0.elapsed().as_millis(),
        warnings: s.warnings.clone(),
        message: None,
    })
}
