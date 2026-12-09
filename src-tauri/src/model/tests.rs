use std::collections::HashMap;
use std::path::PathBuf;

use super::*;
use crate::gamedata::{self, GameData};

fn load_saves() -> Option<HashMap<String, Value>> {
    let dir = PathBuf::from(std::env::var("DD_SAVE_DIR").ok()?);
    let mut m = HashMap::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        let name = p.file_name()?.to_string_lossy().into_owned();
        if name.starts_with("persist.") && name.ends_with(".json") {
            let v = crate::dson::decode(&std::fs::read(&p).ok()?).ok()?;
            m.insert(name, v);
        }
    }
    Some(m)
}

fn load_dir(dir: &std::path::Path) -> HashMap<String, Value> {
    let mut m = HashMap::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("persist.") && name.ends_with(".json") {
            m.insert(name, crate::dson::decode(&std::fs::read(&p).unwrap()).unwrap());
        }
    }
    m
}

/// 2026-12-04 13:38, right after a party wipe: the game keeps the four dead
/// heroes in the roster with roster.status 3 / HP -1.
#[test]
fn dead_heroes_are_removed() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/after_wipe");
    let saves = load_dir(&dir);
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok());
    let st = build(&|f| saves.get(f), gd.as_ref());
    let names: Vec<&str> = st.heroes.iter().map(|h| h.name.as_str()).collect();
    eprintln!("alive {names:?}, fallen {:?}", st.fallen);
    for dead in ["레이널드", "타온", "린드베이", "마르텔"] {
        assert!(!names.contains(&dead), "{dead} is dead");
    }
    for id in ["1", "14", "15", "16"] {
        assert!(st.fallen.iter().any(|f| f == id));
    }
    assert!(names.contains(&"디스마스"));
    if let Some(t) = &st.town_advice {
        if let Some(e) = &t.expedition {
            assert!(e.party.iter().all(|p| !st.fallen.contains(&p.hero_id)), "no dead hero in the suggested party");
        }
    }
    // Summary: the previous state had them alive
    let mut before = st.clone();
    before.heroes.push(Hero { id: "15".into(), name: "린드베이".into(), ..st.heroes[0].clone() });
    let lines = summary::summarize(&before, &st);
    assert!(lines.iter().any(|l| l.contains("영웅 사망: 린드베이")), "{lines:?}");
}

/// Mid-expedition saves captured 2026-12-01 (crypts, short cleanse quest).
#[test]
fn fixture_raid() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/raid1");
    let saves = load_dir(&dir);
    let gd = std::env::var("DD_GAME_DIR")
        .ok()
        .map(PathBuf::from)
        .or_else(gamedata::locate)
        .and_then(|r| GameData::load(&r).ok());
    let st = build(&|f| saves.get(f), gd.as_ref());

    let raid = st.raid.as_ref().expect("raid state while inraid");
    eprintln!("{raid:#?}");
    assert_eq!(raid.dungeon.id, "crypts");
    assert_eq!(raid.torch, 75.0, "torchlight decoded as float");
    assert_eq!(raid.party, vec!["13", "12", "11"]);
    assert!(raid.supplies.iter().any(|x| x.id == "torch" && x.amount == 9), "torch stacks merged");
    assert_eq!(raid.gold, 500);
    let map = raid.map.as_ref().expect("map");
    assert_eq!((map.rooms_total, map.rooms_visited), (7, 2));
    assert_eq!(map.location, "복도 F–J");
    assert_eq!(raid.stats.battles, 1);
    if gd.is_some() {
        assert_eq!(raid.dungeon.name, "폐허");
        assert_eq!(raid.quest.name, "전투");
        assert!(raid.supplies.iter().any(|x| x.name == "횃불"));
    }
}

/// Replays decoded snapshots from the watcher log folder in time order and prints
/// the summaries, to check what a real expedition looks like.
///
///   $env:DD_LOG_DIR="$env:APPDATA\com.ddoverlay.app\logs"; cargo test replay_logs -- --ignored --nocapture
#[test]
#[ignore]
fn replay_logs() {
    let Ok(dir) = std::env::var("DD_LOG_DIR") else { return };
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok());
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json") && !n.ends_with(".diff.json") && !n.contains("snapshot"))
        .collect();
    files.sort();

    let mut saves: HashMap<String, Value> = HashMap::new();
    let mut prev: Option<GameState> = None;
    let (mut events, mut lines) = (0, 0);
    for f in files {
        // "<date>_<time>_<ms>_persist.x.json"
        let name = f.splitn(4, '_').nth(3).unwrap().to_string();
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(PathBuf::from(&dir).join(&f)).unwrap()).unwrap();
        // Logs written before the torchlight fix hold the raw f32 bits as an int.
        if let Some(t) = v["base_root"]["torchlight"].as_i64() {
            if t > 1_000_000 {
                v["base_root"]["torchlight"] = serde_json::json!(f32::from_bits(t as u32) as f64);
            }
        }
        saves.insert(name.clone(), v);
        let st = build(&|k| saves.get(k), gd.as_ref());
        if let Some(p) = &prev {
            let s = summary::summarize(p, &st);
            if !s.is_empty() {
                events += 1;
                lines += s.len();
                eprintln!("[{}] {name}", &f[..19]);
                for l in &s {
                    eprintln!("    ▶ {l}");
                }
            }
        }
        if let Some(b) = st.raid.as_ref().and_then(|r| r.battle.as_ref()) {
            let e: Vec<String> = b.enemies.iter().map(|e| format!("{}#{} {}/{:?}", e.name, e.rank, e.hp, e.max_hp)).collect();
            eprintln!("        (전투 R{} {:?})", b.round, e);
        }
        prev = Some(st);
    }
    eprintln!("summary events: {events}, lines: {lines}");
}

/// Turn tracking over every logged battle save: prints the predicted next actor
/// and checks that each prediction is confirmed by the following save.
///   $env:DD_LOG_DIR=...; cargo test replay_turns -- --ignored --nocapture
#[test]
#[ignore]
fn replay_turns() {
    let Ok(dir) = std::env::var("DD_LOG_DIR") else { return };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with("_persist.raid.json"))
        .collect();
    files.sort();
    let mut track: Option<raid::BattleTrack> = None;
    let (mut confirmed, mut fallback, mut steps) = (0, 0, 0);
    let mut prev_next: Option<String> = None;
    for f in files {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(PathBuf::from(&dir).join(&f)).unwrap()).unwrap();
        let root = &v["base_root"];
        if !root["inbattle"].as_bool().unwrap_or(false) {
            track = None;
            prev_next = None;
            continue;
        }
        let r = raid::build(root, None, None);
        let b = r.battle.as_ref().unwrap();
        let (t, next) = raid::track_turn(track.as_ref(), b);
        let keys: Vec<&str> = b.turn_order.iter().map(|t| t.key.as_str()).collect();
        let next_key = next.map(|i| keys[i].to_string());
        // Confirmation: in an after-action save of the same round, the unit we
        // predicted is now behind the pointer (it acted).
        if let (Some(p), false) = (&prev_next, b.before_turn_save) {
            steps += 1;
            if let Some(pi) = keys.iter().position(|k| k == p) {
                let round_over = next.is_none() && pi + 1 >= keys.len();
                if round_over || next.is_some_and(|n| n == pi + 1) || next_key.as_deref() == Some(p.as_str()) {
                    confirmed += 1;
                } else {
                    fallback += 1;
                    eprintln!("  ? {} R{} cur{} predicted {p} -> next {:?} [{}]", &f[9..15], b.round, b.current_turn, next_key, keys.join(" "));
                }
            } else {
                confirmed += 1; // predicted unit died before acting; handled by the dead-unit rule
            }
        }
        eprintln!("{} R{} cur{} bts {} -> next {:?}", &f[9..15], b.round, b.current_turn, b.before_turn_save, next_key);
        prev_next = next_key;
        track = Some(t);
    }
    eprintln!("steps {steps}, consistent {confirmed}, unexplained {fallback}");
}

/// Curio advice whenever the party's area changes in the logged raids.
///   $env:DD_LOG_DIR=...; cargo test replay_curios -- --ignored --nocapture
#[test]
#[ignore]
fn replay_curios() {
    let Ok(dir) = std::env::var("DD_LOG_DIR") else { return };
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok()).expect("game data");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("20261204") && (n.ends_with("persist.raid.json") || n.ends_with("persist.map.json")))
        .collect();
    files.sort();
    let mut saves: HashMap<String, Value> = HashMap::new();
    let mut last = String::new();
    for f in files {
        let name = f.splitn(4, '_').nth(3).unwrap().to_string();
        saves.insert(name, serde_json::from_str(&std::fs::read_to_string(PathBuf::from(&dir).join(&f)).unwrap()).unwrap());
        let (Some(r), Some(m)) = (saves.get("persist.raid.json"), saves.get("persist.map.json")) else { continue };
        let raid = raid::build(&r["base_root"], Some(&m["base_root"]), Some(&gd));
        let loc = raid.map.as_ref().map(|m| m.location.clone()).unwrap_or_default();
        if loc == last {
            continue;
        }
        last = loc.clone();
        eprintln!("[{}] {} — {}", &f[9..15], raid.dungeon.name, loc);
        for c in raid.curios.iter().take(6) {
            eprintln!("    {}{} [{}] {}", if c.here { "★ " } else { "  " }, c.name, c.area, c.text);
        }
    }
}

/// Recommendation at every logged hero turn.
///   $env:DD_LOG_DIR=...; cargo test --release replay_advice -- --ignored --nocapture
#[test]
#[ignore]
fn replay_advice() {
    let Ok(dir) = std::env::var("DD_LOG_DIR") else { return };
    let gd = gamedata::locate().and_then(|r| GameData::load(&r).ok()).expect("game data");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/raid1");
    let mut saves = load_dir(&fixture);
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".json") && !n.ends_with(".diff.json") && !n.contains("snapshot"))
        .collect();
    files.sort();
    let mut last_key = String::new();
    for f in files {
        let name = f.splitn(4, '_').nth(3).unwrap().to_string();
        let mut v: Value = serde_json::from_str(&std::fs::read_to_string(PathBuf::from(&dir).join(&f)).unwrap()).unwrap();
        if let Some(t) = v["base_root"]["torchlight"].as_i64() {
            if t > 1_000_000 {
                v["base_root"]["torchlight"] = serde_json::json!(f32::from_bits(t as u32) as f64);
            }
        }
        saves.insert(name, v);
        let st = build(&|k| saves.get(k), Some(&gd));
        let Some(a) = crate::sim::advice::recommend(&st, &gd, crate::sim::advice::Preset::Safe, 1) else { continue };
        let Some(best) = a.candidates.first() else { continue };
        let key = format!("{}-{:?}-{}", a.round, a.actor_name, best.label);
        if key == last_key {
            continue;
        }
        last_key = key;
        eprintln!(
            "[{}] R{} {:?}: {}  (승 {:.0}% 사망 {:.0}% 문턱 {:.0}% HP-{:.1}, 2위: {})  {}ms",
            &f[9..15],
            a.round,
            a.actor_name.unwrap_or_default(),
            best.label,
            best.metrics.win * 100.0,
            best.metrics.death * 100.0,
            best.metrics.dd * 100.0,
            best.metrics.hp_loss,
            a.candidates.get(1).map(|c| c.label.as_str()).unwrap_or("-"),
            a.elapsed_ms
        );
    }
}

/// Builds the state from real saves (`$DD_SAVE_DIR`) + the real install.
///
///   cargo test real_state -- --nocapture
#[test]
fn real_state() {
    let Some(saves) = load_saves() else {
        eprintln!("DD_SAVE_DIR not set; skipping");
        return;
    };
    let gd = std::env::var("DD_GAME_DIR")
        .ok()
        .map(PathBuf::from)
        .or_else(gamedata::locate)
        .and_then(|r| GameData::load(&r).ok());

    let st = build(&|f| saves.get(f), gd.as_ref());
    eprintln!("estate: {:?}", st.estate);
    eprintln!("warnings: {:?}", st.warnings);
    for h in &st.heroes {
        eprintln!(
            "#{} {} [{} Lv{}] HP {}/{} 스트레스 {} | 기벽 {:?} | 질병 {:?} | 스킬 {:?} | 장신구 {:?}",
            h.id,
            h.name,
            h.class.name,
            h.level,
            h.hp,
            h.stats.as_ref().map(|s| s.max_hp).unwrap_or(0.0),
            h.stress,
            h.quirks.iter().map(|q| format!("{}{}", if q.positive { "+" } else { "-" }, q.name)).collect::<Vec<_>>(),
            h.diseases.iter().map(|q| &q.name).collect::<Vec<_>>(),
            h.combat_skills.iter().map(|s| &s.name).collect::<Vec<_>>(),
            h.trinkets.iter().map(|t| format!("{} {:?}", t.name, t.effects)).collect::<Vec<_>>(),
        );
    }
    assert!(!st.heroes.is_empty());
    if gd.is_some() {
        // Every visible id should have resolved to a localized name.
        for h in &st.heroes {
            assert_ne!(h.class.name, h.class.id, "class name for {}", h.class.id);
            for q in h.quirks.iter().chain(&h.diseases) {
                assert_ne!(q.name, q.id, "quirk name for {}", q.id);
            }
            for t in &h.trinkets {
                assert_ne!(t.name, t.id, "trinket name for {}", t.id);
            }
        }
    }

    // Summary sanity: tweak a copy and diff.
    let mut changed = st.clone();
    changed.heroes[0].stress += 12.0;
    changed.heroes[0].quirks.pop();
    if let Some(e) = changed.estate.as_mut() {
        e.wallet[0].amount += 1250;
    }
    let lines = summary::summarize(&st, &changed);
    eprintln!("summary: {lines:#?}");
    assert!(lines.iter().any(|l| l.contains("스트레스")));
}
