use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::gamedata::{self, GameData};
use crate::model::{self, GameState};

fn load(name: &str) -> Option<(GameState, GameData)> {
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok())?;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let mut saves: HashMap<String, Value> = HashMap::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with("persist.") {
            saves.insert(n, crate::dson::decode(&std::fs::read(e.path()).unwrap()).unwrap());
        }
    }
    let st = model::build(&|f| saves.get(f), Some(&gd));
    Some((st, gd))
}

fn pct(v: f64) -> String {
    format!("{:.0}%", v * 100.0)
}

/// Hand-checked: battle2 (torch 75), 피스 (crusader, weapon 6–12, crit 3%) uses
/// 강타 Lv1 (acc 85%, "Unholy Killer 1" = +15% vs unholy) on 해골 폭도 (unholy,
/// HP 8, dodge 0, prot 0):
///   hit 85%; rolls 6..12 × 1.15 -> 7,8,9,10,12,13,14 (mean 73/7); crit 12×1.15×1.5 = 21
///   expected = 0.85 × (0.97 × 73/7 + 0.03 × 21) = 9.13
///   kill (≥8) = 0.85 × (0.97 × 6/7 + 0.03) = 0.732
#[test]
fn smite_vs_militia() {
    let Some((st, _)) = load("battle2") else { return };
    let c = st.combat.as_ref().expect("combat view");
    let h = c.heroes.iter().find(|h| h.rank == 1).unwrap();
    let smite = h.skills.iter().find(|s| s.skill_id == "smite").unwrap();
    assert!(smite.usable);
    let cell = smite.cells[0].as_ref().expect("rank 1 is targetable");
    assert!((cell.hit - 0.85).abs() < 1e-9);
    assert_eq!((cell.dmg_low, cell.dmg_high, cell.crit_dmg), (7.0, 14.0, 21.0));
    assert!((cell.expected - 0.85 * (0.97 * 73.0 / 7.0 + 0.03 * 21.0)).abs() < 1e-6, "{}", cell.expected);
    assert!((cell.kill - 0.85 * (0.97 * 6.0 / 7.0 + 0.03)).abs() < 1e-6, "{}", cell.kill);
    assert!(cell.bonuses.iter().any(|b| b.contains("불경")));
    // Ranks 3–4 are out of smite's reach
    assert!(smite.cells[2].is_none() && smite.cells[3].is_none());
}

/// Enemy side: the skeleton courtier can't use its stress goblet from rank 1.
#[test]
fn courtier_goblet_needs_back_rank() {
    let Some((st, _)) = load("battle1") else { return };
    let c = st.combat.as_ref().unwrap();
    let courtier = c.enemies.iter().find(|e| e.rank == 1).unwrap();
    let goblet = courtier.threats.iter().find(|t| t.skill_id == "tempting_goblet").unwrap();
    assert!(!goblet.usable);
    assert!(goblet.cells.iter().flatten().all(|cell| cell.stress > 10.0));
}

/// Recommendation sanity: valid probabilities, deterministic for a seed, fast enough.
///   cargo test advice_fixtures -- --nocapture
#[test]
fn advice_fixtures() {
    use crate::sim::advice::{Preset, recommend};
    for name in ["battle1", "battle2"] {
        let Some((st, gd)) = load(name) else { return };
        let a = recommend(&st, &gd, Preset::Safe, 42).expect("advice in battle");
        eprintln!(
            "===== {name}: round {} actor {:?} ({} sims × {} options, {} ms) {:?} warnings {:?}",
            a.round,
            a.actor_name,
            a.sims_per_candidate,
            a.candidates.len(),
            a.elapsed_ms,
            a.message,
            a.warnings
        );
        for c in &a.candidates {
            let m = &c.metrics;
            eprintln!(
                "  {:7.1}  {:32} 승 {:>3.0}% 사망 {:>3.0}% 문턱 {:>3.0}% HP-{:.1} 스트+{:.1} {:.1}R  {:?}",
                c.score,
                c.label,
                m.win * 100.0,
                m.death * 100.0,
                m.dd * 100.0,
                m.hp_loss,
                m.stress,
                m.rounds,
                c.reasons
            );
            for v in [m.win, m.death, m.dd] {
                assert!((0.0..=1.0).contains(&v));
            }
        }
        let again = recommend(&st, &gd, Preset::Safe, 42).unwrap();
        assert_eq!(
            a.candidates.iter().map(|c| c.label.clone()).collect::<Vec<_>>(),
            again.candidates.iter().map(|c| c.label.clone()).collect::<Vec<_>>(),
            "deterministic for a fixed seed"
        );
    }
}

/// The game saves at round start (`before_turn_save` = true) and right after each
/// action (false). Tutorial battle order: 디스마스 (10.0), 레이널드 (6.0), 적 (3.0).
#[test]
fn next_actor_follows_save_timing() {
    use crate::sim::advice::{Preset, recommend};
    // Round start: nobody acted yet -> 디스마스
    let Some((st, gd)) = load("tutorial_round_start") else { return };
    let a = recommend(&st, &gd, Preset::Safe, 1).unwrap();
    assert_eq!(a.actor_name.as_deref(), Some("디스마스"), "{:?}", a.message);
    assert!(!a.candidates.is_empty());

    // Saved right after 디스마스 acted (currentturn still 0) -> 레이널드
    let Some((st, gd)) = load("tutorial_after_dismas") else { return };
    let a = recommend(&st, &gd, Preset::Safe, 1).unwrap();
    assert_eq!(a.actor_name.as_deref(), Some("레이널드"), "{:?}", a.message);
    assert!(!a.candidates.is_empty());
    eprintln!("레이널드 추천: {}", a.candidates[0].label);
}

/// Prints the full calculator output for a fixture.
///   cargo test print_combat -- --ignored --nocapture
#[test]
#[ignore]
fn print_combat() {
    for name in ["battle1", "battle2"] {
        let Some((st, _)) = load(name) else { return };
        let c = st.combat.as_ref().expect("combat view");
        eprintln!("===== {name} round {}", c.round);
        for e in &c.enemies {
            eprintln!(
                "  적 {}열 {} HP {}/{:?} 회피 {} 방어 {}% 속도 {} 종류 {:?}{}",
                e.rank, e.name, e.hp, e.max_hp, e.dodge, e.prot, e.speed, e.types, if e.corpse { " (시체)" } else { "" }
            );
            for t in &e.threats {
                let cells: Vec<String> = t
                    .cells
                    .iter()
                    .map(|c| match c {
                        Some(c) => format!("명중 {} {}–{} 치명 {} 스트레스 {:.1} 0HP {}", pct(c.hit), c.dmg_low, c.dmg_high, pct(c.crit), c.stress, pct(c.zero_hp)),
                        None => "-".into(),
                    })
                    .collect();
                eprintln!("      {}{} {:?}", t.name, if t.usable { "" } else { " (사용 불가)" }, cells);
            }
        }
        for h in &c.heroes {
            eprintln!("  {}열 {} 속도 {} 선공 {:?}", h.rank, h.name, h.speed, h.acts_before.iter().map(|p| pct(*p)).collect::<Vec<_>>());
            for s in &h.skills {
                let cells: Vec<String> = s
                    .cells
                    .iter()
                    .map(|c| match c {
                        Some(c) => format!(
                            "명중 {} 피해 {}–{} 기대 {:.1} 처치 {} {:?}{}",
                            pct(c.hit),
                            c.dmg_low,
                            c.dmg_high,
                            c.expected,
                            pct(c.kill),
                            c.effects.iter().map(|e| format!("{} {}", e.label, pct(e.chance))).collect::<Vec<_>>(),
                            if c.bonuses.is_empty() { String::new() } else { format!(" +{:?}", c.bonuses) }
                        ),
                        None => "-".into(),
                    })
                    .collect();
                eprintln!("      {} [{}]{} {:?}", s.name, s.note, if s.usable { "" } else { " (위치 불가)" }, cells);
            }
        }
    }
}
