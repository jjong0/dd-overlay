//! Curio advice: for each curio on the known map, whether to investigate it,
//! use an item on it, or leave it alone — from the game's curio outcome table
//! and the party's current supplies.

use serde::Serialize;

use super::Named;
use super::raid::Item;
use crate::gamedata::GameData;
use crate::gamedata::curios::{Curio, Outcome};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CurioAdvice {
    /// "방 F", "복도 F–J"
    pub area: String,
    /// In the party's current area
    pub here: bool,
    pub id: String,
    pub name: String,
    /// "use" | "avoid" | "caution" | "ok" | "ignore"
    pub verdict: String,
    /// Item to use (for "use"), or the item that would make it safe (for "avoid")
    pub item: Option<Named>,
    /// One-line advice
    pub text: String,
    /// Chance of a good / bad result when investigated without items
    pub good: f64,
    pub bad: f64,
    /// Outcome breakdown ("전리품 20%", "기벽 20% (좋음 67%)" …)
    pub details: Vec<String>,
    /// Items that must NOT be used on it ("횃불: 소환")
    pub never_use: Vec<String>,
}

fn kind_label(k: &str) -> &str {
    match k {
        "Nothing" => "변화 없음",
        "Loot" => "전리품",
        "Quirk" => "기벽",
        "Effect" => "효과",
        "Purge" => "정화",
        "Scouting" => "정찰",
        "Teleport" => "순간이동",
        "Disease" => "질병",
        "Summon" => "적 소환",
        "Buff" => "강화 효과",
        other => other,
    }
}

/// Good / bad share of one outcome (the rest is neutral).
fn classify(o: &Outcome, gd: &GameData) -> (f64, f64) {
    match o.kind.as_str() {
        // e.g. shovel on a strongbox: "Loot" with a 50% "Nothing" sub-result
        "Loot" => {
            let nothing: f64 = o.sub.iter().filter(|s| s.0.eq_ignore_ascii_case("nothing")).map(|s| s.1).sum();
            ((1.0 - nothing).max(0.0), 0.0)
        }
        "Purge" | "Scouting" | "Buff" => (1.0, 0.0),
        "Disease" | "Summon" => (0.0, 1.0),
        "Quirk" => {
            let pos: f64 = o.sub.iter().filter(|s| s.0.eq_ignore_ascii_case("positive")).map(|s| s.1).sum();
            let neg: f64 = o.sub.iter().filter(|s| s.0.eq_ignore_ascii_case("negative")).map(|s| s.1).sum();
            if pos + neg > 0.0 { (pos, neg) } else { (0.5, 0.5) }
        }
        "Effect" => {
            let (mut g, mut b) = (0.0, 0.0);
            for (name, share) in &o.sub {
                match gd.effects.get(name).and_then(|e| e.str("curio_result_type")) {
                    Some("positive") => g += share,
                    _ => b += share, // unknown effects are treated as bad
                }
            }
            if g + b > 0.0 { (g, b) } else { (0.0, 1.0) }
        }
        _ => (0.0, 0.0),
    }
}

fn totals(outcomes: &[Outcome], gd: &GameData) -> (f64, f64) {
    outcomes.iter().fold((0.0, 0.0), |(g, b), o| {
        let (cg, cb) = classify(o, gd);
        (g + o.chance * cg, b + o.chance * cb)
    })
}

/// Short Korean description of an effect sub-result ("Stress 2" -> "스트레스").
fn effect_label(name: &str, gd: &GameData) -> String {
    use crate::gamedata::effects::EffectKind::*;
    match gd.effects.get(name).map(|e| e.kind()) {
        Some(Stress) => "스트레스".into(),
        Some(Bleed) => "출혈".into(),
        Some(Blight) => "중독".into(),
        Some(Stun) => "기절".into(),
        Some(Debuff) => "약화".into(),
        _ => {
            let positive = gd.effects.get(name).and_then(|e| e.str("curio_result_type")) == Some("positive");
            if name.contains("Heal") { "회복".into() } else if positive { "강화".into() } else { name.to_string() }
        }
    }
}

fn describe(o: &Outcome, gd: &GameData) -> String {
    let base = format!("{} {:.0}%", kind_label(&o.kind), o.chance * 100.0);
    match o.kind.as_str() {
        "Quirk" => {
            let pos: f64 = o.sub.iter().filter(|s| s.0.eq_ignore_ascii_case("positive")).map(|s| s.1).sum();
            if pos > 0.0 { format!("{base} (좋은 기벽 {:.0}%)", pos * 100.0) } else { base }
        }
        "Effect" => {
            let parts: Vec<String> = o.sub.iter().map(|(n, _)| effect_label(n, gd)).collect();
            format!("{base} ({})", parts.join("/"))
        }
        _ => base,
    }
}

/// Korean particle by final consonant: ("을", "를") -> "열쇠를", "성수를", "삽을".
fn josa(word: &str, with_final: &str, without: &str) -> String {
    let has_final = word
        .chars()
        .last()
        .map(|c| c as u32)
        .filter(|&c| (0xAC00..=0xD7A3).contains(&c))
        .is_some_and(|c| (c - 0xAC00) % 28 != 0);
    format!("{word}{}", if has_final { with_final } else { without })
}

/// Hallway curios have no title string in the game; Korean names for those.
const FALLBACK_NAMES: &[(&str, &str)] = &[
    ("sconce", "벽 촛대"),
    ("crate", "나무 상자"),
    ("sack", "자루"),
    ("discarded_pack", "버려진 배낭"),
    ("tutorial_food", "음식 꾸러미"),
    ("tutorial_holy", "성수 꾸러미"),
    ("tutorial_key", "열쇠 꾸러미"),
    ("tutorial_shovel", "삽 꾸러미"),
];

pub fn curio_name(id: &str, ui: Option<&str>, gd: &GameData) -> String {
    ui.and_then(|u| gd.text(&format!("str_curio_title_{u}")))
        .or_else(|| gd.text(&format!("str_curio_title_{id}")))
        .or_else(|| FALLBACK_NAMES.iter().find(|(k, _)| *k == id).map(|(_, v)| v.to_string()))
        .unwrap_or_else(|| id.replace('_', " "))
}

pub fn advise(curio: &Curio, ui: Option<&str>, area: &str, here: bool, supplies: &[Item], gd: &GameData) -> CurioAdvice {
    let (good, bad) = totals(&curio.outcomes, gd);
    let name = curio_name(&curio.id, ui, gd);
    let item_name = |id: &str| {
        if id == "provision" { gd.item_name("provision", "") } else { gd.item_name("supply", id) }.unwrap_or_else(|| id.to_string())
    };
    // Food is stored as kind "provision" with an empty id
    let owned = |id: &str| supplies.iter().any(|s| (s.id == id || (id == "provision" && s.kind == "provision")) && s.amount > 0);

    let mut beneficial: Vec<(&str, String)> = Vec::new();
    let mut never_use = Vec::new();
    for u in &curio.items {
        let (g, b) = totals(&u.outcomes, gd);
        let what = u.outcomes.first().map(|o| kind_label(&o.kind).to_string()).unwrap_or_default();
        if b > 0.5 {
            never_use.push(format!("{}: {}", item_name(&u.item), what));
        } else if g >= 0.99 && b == 0.0 {
            beneficial.push((u.item.as_str(), what));
        }
    }
    let usable = beneficial.iter().find(|(id, _)| owned(id));

    let (verdict, item, mut text) = if let (Some((id, what)), true) = (usable, good < 0.99 || bad > 0.0) {
        ("use", Some(Named::new(id, Some(item_name(id)))), format!("{} 쓰세요 ({what} 확정)", josa(&item_name(id), "을", "를")))
    } else if bad > good + 0.05 {
        let safe = beneficial.first().map(|(id, _)| format!(" · {} 있으면 안전", josa(&item_name(id), "이", "가"))).unwrap_or_default();
        ("avoid", beneficial.first().map(|(id, _)| Named::new(id, Some(item_name(id)))), format!("건드리지 마세요 (나쁜 결과 {:.0}%){safe}", bad * 100.0))
    } else if good == 0.0 && bad == 0.0 {
        let hint = beneficial.first().map(|(id, w)| format!(" · {} 쓰면 {w}", josa(&item_name(id), "을", "를"))).unwrap_or_default();
        ("ignore", None, format!("그냥 지나가세요 (조사해도 변화 없음){hint}"))
    } else if bad >= 0.3 && good - bad < 0.15 {
        ("caution", None, format!("주의: 운에 맡기는 물체 (좋은 결과 {:.0}%, 나쁜 결과 {:.0}%)", good * 100.0, bad * 100.0))
    } else {
        ("ok", None, format!("조사해도 좋음 (좋은 결과 {:.0}%, 나쁜 결과 {:.0}%)", good * 100.0, bad * 100.0))
    };
    if !never_use.is_empty() {
        text.push_str(&format!(" · ⚠ 사용 금지: {}", never_use.join(", ")));
    }

    CurioAdvice {
        area: area.to_string(),
        here,
        id: curio.id.clone(),
        name,
        verdict: verdict.into(),
        item,
        text,
        good,
        bad,
        details: curio.outcomes.iter().map(|o| describe(o, gd)).collect(),
        never_use,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamedata::{self, GameData};

    /// Checks a few well-known curios against the game data.
    #[test]
    fn known_curios() {
        let Some(gd) = gamedata::locate().and_then(|r| GameData::load(&r).ok()) else { return };
        let key = |n: i64| vec![Item { kind: "supply".into(), id: "skeleton_key".into(), name: "만능 열쇠".into(), amount: n }];
        let get = |id: &str| gd.curios.curios.get(id).unwrap_or_else(|| panic!("{id} missing"));

        // Locked display cabinet: the key opens it safely
        let with_key = advise(get("locked_display_cabinet"), None, "복도", true, &key(1), &gd);
        let without = advise(get("locked_display_cabinet"), None, "복도", true, &key(0), &gd);
        eprintln!("{:?}\n{:?}", with_key, without);
        assert_eq!(with_key.verdict, "use");
        assert_ne!(without.verdict, "use");

        // Shambler's altar: nothing happens unless a torch is used, which summons the Shambler
        let altar = advise(get("shamblers_altar"), None, "복도", true, &[], &gd);
        eprintln!("{altar:?}");
        assert!(altar.never_use.iter().any(|n| n.contains("소환")), "{altar:?}");
        assert_eq!(altar.verdict, "ignore");

        let shelf = advise(get("bookshelf"), None, "복도", true, &[], &gd);
        eprintln!("{shelf:?}");
        assert!(shelf.details.len() >= 4);
        assert!(with_key.text.starts_with("만능 열쇠를"), "{}", with_key.text);
    }

    /// Every curio in the library: verdict without items, and effect names that
    /// aren't in the effect library (they'd be counted as bad).
    ///   cargo test all_curios -- --ignored --nocapture
    #[test]
    #[ignore]
    fn all_curios() {
        let Some(gd) = gamedata::locate().and_then(|r| GameData::load(&r).ok()) else { return };
        let mut ids: Vec<&String> = gd.curios.curios.keys().collect();
        ids.sort();
        let mut missing = std::collections::BTreeSet::new();
        for id in &ids {
            let c = &gd.curios.curios[*id];
            for o in c.outcomes.iter().chain(c.items.iter().flat_map(|u| u.outcomes.iter())) {
                if o.kind == "Effect" {
                    for (n, _) in &o.sub {
                        if !gd.effects.contains_key(n) {
                            missing.insert(n.clone());
                        }
                    }
                }
            }
            let a = advise(c, None, "-", true, &[], &gd);
            eprintln!("{:24} {:6} [{}] {}", id, a.verdict, c.region, a.text);
        }
        eprintln!("curios {}, props {}, unknown effects {:?}", ids.len(), gd.curios.props.len(), missing);
        assert!(ids.len() >= 50);
    }

    #[test]
    fn particles() {
        assert_eq!(josa("만능 열쇠", "을", "를"), "만능 열쇠를");
        assert_eq!(josa("삽", "을", "를"), "삽을");
        assert_eq!(josa("성수", "이", "가"), "성수가");
    }
}
