use std::collections::HashMap;
use std::path::PathBuf;

use serde_json::Value;

use super::*;
use crate::gamedata;
use crate::model::{self, GameState};

fn fixture_state() -> Option<GameState> {
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok())?;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/raid1");
    let mut saves: HashMap<String, Value> = HashMap::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("persist.") {
            saves.insert(name, crate::dson::decode(&std::fs::read(e.path()).unwrap()).unwrap());
        }
    }
    Some(model::build(&|f| saves.get(f), Some(&gd)))
}

fn stat<'a>(fs: &'a FinalStats, key: &str) -> &'a StatLine {
    fs.stats.iter().find(|s| s.key == key).unwrap()
}

/// Hand-checked against game data:
/// 레이널드 = crusader, weapon/armour rank 0 (dmg 6–12, crit 3%, spd 1; dodge 5, prot 0, hp 33),
/// trinket 방어의 돌 = PROT +5%, SPD -1. Not in the raid party -> town rules.
#[test]
fn reynauld_in_town() {
    let Some(st) = fixture_state() else { return };
    let h = st.heroes.iter().find(|h| h.id == "1").unwrap();
    let fs = h.final_stats.as_ref().unwrap();
    eprintln!("{:#?}", fs);
    assert_eq!(stat(fs, "protection_rating").value, 5.0);
    assert_eq!(stat(fs, "speed_rating").value, 0.0);
    assert_eq!(stat(fs, "defense_rating").value, 5.0);
    assert_eq!(stat(fs, "max_hp").value, 33.0);
    // 빛의 전사 (damage +10% when torch above 75) can't apply in town -> conditional
    assert!(fs.conditional.iter().any(|c| c.source.contains("빛의 전사")));
    assert_eq!(stat(fs, "damage_low").value, 6.0);

    let smite = fs.skills.iter().find(|s| s.id == "smite").unwrap();
    assert_eq!(smite.accuracy, Some(85.0));
    assert_eq!(smite.crit, Some(3.0));
    assert_eq!((smite.dmg_low, smite.dmg_high), (Some(6.0), Some(12.0)));
    assert_eq!(smite.launch, "1·2열");
}

/// Party front-liner during the raid: torch 75 is the 50–75 bracket -> dodge +2.5.
#[test]
fn party_member_in_raid() {
    let Some(st) = fixture_state() else { return };
    let raid = st.raid.as_ref().unwrap();
    let front = st.heroes.iter().find(|h| h.id == raid.party[0]).unwrap();
    let fs = front.final_stats.as_ref().unwrap();
    eprintln!("{} {:#?}", front.name, fs);
    assert!(fs.context.contains("1열"));
    let dodge = stat(fs, "defense_rating");
    assert!(dodge.parts.iter().any(|p| p.source.contains("횃불")), "torch dodge bonus applied");
    assert_eq!(dodge.value - dodge.base, 2.5 + dodge.parts.iter().filter(|p| !p.source.contains("횃불")).count() as f64 * 0.0);
}

/// One line per hero, for eyeballing.  cargo test print_all -- --ignored --nocapture
#[test]
#[ignore]
fn print_all() {
    let Some(st) = fixture_state() else { return };
    for h in &st.heroes {
        let fs = h.final_stats.as_ref().unwrap();
        let line: Vec<String> = fs.stats.iter().map(|s| format!("{} {:.1}{}", s.label, s.value, s.unit)).collect();
        eprintln!("{} [{}] {} | {}", h.name, h.class.name, fs.context, line.join(", "));
        for p in fs.stats.iter().flat_map(|s| &s.parts) {
            eprintln!("    + {} — {}", p.text, p.source);
        }
        for p in &fs.extras {
            eprintln!("    * {} — {}", p.text, p.source);
        }
        for p in &fs.conditional {
            eprintln!("    ? {} — {}", p.text, p.source);
        }
    }
}

#[test]
fn rank_and_target_labels() {
    assert_eq!(ranks("21"), "1·2열");
    assert_eq!(target_label("~12"), "적 1·2열 전체");
    assert_eq!(target_label("@1234"), "아군 1·2·3·4열 전체");
    assert_eq!(target_label(""), "자신");
    assert_eq!(target_label("234"), "적 2·3·4열");
}
