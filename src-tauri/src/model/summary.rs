//! Rule-based, human-readable summary of what changed between two states,
//! e.g. "레이널드 스트레스 28 → 40", "금화 +1,250", "디스마스 기벽 획득: 도벽".

use std::collections::HashMap;

use super::raid::{Item, Raid};
use super::{GameState, Hero};

pub fn summarize(old: &GameState, new: &GameState) -> Vec<String> {
    let mut out = Vec::new();
    estate(old, new, &mut out);
    if let (Some(o), Some(n)) = (&old.raid, &new.raid) {
        raid(o, n, &mut out);
    }

    let old_heroes: HashMap<&str, &Hero> = old.heroes.iter().map(|h| (h.id.as_str(), h)).collect();
    let new_ids: Vec<&str> = new.heroes.iter().map(|h| h.id.as_str()).collect();

    for h in &new.heroes {
        match old_heroes.get(h.id.as_str()) {
            Some(o) => hero(o, h, &mut out),
            None => out.push(format!("새 영웅: {} ({} {}레벨)", h.name, h.class.name, h.level)),
        }
    }
    for o in &old.heroes {
        if !new_ids.contains(&o.id.as_str()) {
            if new.fallen.contains(&o.id) {
                out.push(format!("✝ 영웅 사망: {} ({} {}레벨)", o.name, o.class.name, o.level));
            } else {
                out.push(format!("영웅 이탈: {} ({}) — 해고 또는 실종", o.name, o.class.name));
            }
        }
    }
    out
}

fn estate(old: &GameState, new: &GameState, out: &mut Vec<String>) {
    let (Some(o), Some(n)) = (&old.estate, &new.estate) else { return };
    for c in &n.wallet {
        let before = o.wallet.iter().find(|x| x.id == c.id).map(|x| x.amount).unwrap_or(0);
        if before != c.amount {
            out.push(format!("{} {} ({} → {})", c.name, signed(c.amount - before), group(before), group(c.amount)));
        }
    }
    if o.in_raid != n.in_raid {
        out.push(match (&n.raid_dungeon, n.in_raid) {
            (Some(d), true) => format!("원정 출발: {}", d.name),
            (None, true) => "원정 출발".to_string(),
            _ => "원정 종료 (영지로 귀환)".to_string(),
        });
    }
}

/// Raid saves happen every few steps, so only meaningful changes are reported:
/// torch used or crossing a light bracket, room entered, items, battles.
fn raid(o: &Raid, n: &Raid, out: &mut Vec<String>) {
    if n.torch > o.torch + 0.5 {
        out.push(format!("횃불 {} → {} ({})", o.torch.round(), n.torch.round(), n.torch_level));
    } else if n.torch_level != o.torch_level {
        out.push(format!("빛이 줄었습니다: {} ({})", n.torch_level, n.torch.round()));
    }

    if let (Some(om), Some(nm)) = (&o.map, &n.map) {
        if nm.location != om.location && nm.location_is_room {
            // ROOM_VISITED lives in the raid file, which is written before the map file.
            let visited = (n.stats.rooms_visited as usize).max(nm.rooms_visited);
            out.push(format!("{} 진입 (방 {}/{} 방문)", nm.location, visited, nm.rooms_total));
        }
        // Curios in the area just entered
        if nm.location != om.location {
            for c in n.curios.iter().filter(|c| c.here) {
                out.push(format!("호기심 물체 {}: {}", c.name, c.text));
            }
        }
    }

    match (&o.battle, &n.battle) {
        (None, Some(b)) => {
            let names: Vec<&str> = b.enemies.iter().filter(|e| !e.corpse).map(|e| e.name.as_str()).collect();
            let surprise = if b.monsters_surprised { " (기습 성공)" } else if b.party_surprised { " (기습당함)" } else { "" };
            out.push(format!("전투 시작{surprise}: {}", names.join(", ")));
        }
        (Some(_), None) if n.stats.battles > o.stats.battles => {
            out.push(format!("전투 승리 (처치 누계 {})", n.stats.monsters_defeated))
        }
        // No completed battle: retreat, or the game was quit mid-fight.
        (Some(_), None) => out.push("전투 중단 (후퇴 또는 게임 종료)".to_string()),
        _ => {}
    }
    if n.stats.curios > o.stats.curios {
        out.push(format!("호기심 물체 조사 ({}회째)", n.stats.curios));
    }

    let diff_items = |label_gain: &str, label_loss: &str, a: &[Item], b: &[Item], out: &mut Vec<String>| {
        for it in b {
            let before = a.iter().find(|x| x.kind == it.kind && x.id == it.id).map(|x| x.amount).unwrap_or(0);
            if it.amount > before {
                out.push(format!("{label_gain}: {} +{} ({}개)", it.name, it.amount - before, it.amount));
            } else if it.amount < before {
                out.push(format!("{label_loss}: {} -{} ({}개 남음)", it.name, before - it.amount, it.amount));
            }
        }
        for it in a {
            if !b.iter().any(|x| x.kind == it.kind && x.id == it.id) {
                out.push(format!("{label_loss}: {} -{} (없음)", it.name, it.amount));
            }
        }
    };
    diff_items("보급품 획득", "보급품 사용", &o.supplies, &n.supplies, out);
    diff_items("전리품", "전리품 감소", &o.loot, &n.loot, out);
}

fn hero(o: &Hero, n: &Hero, out: &mut Vec<String>) {
    let who = &n.name;
    if (o.stress - n.stress).abs() >= 0.5 {
        out.push(format!("{who} 스트레스 {} → {}", o.stress.round(), n.stress.round()));
    }
    if (o.hp - n.hp).abs() >= 0.5 {
        out.push(format!("{who} 체력 {} → {}", o.hp.round(), n.hp.round()));
    }
    if n.level > o.level {
        out.push(format!("{who} 레벨 업: {} → {}", o.level, n.level));
    }
    if n.weapon_rank != o.weapon_rank {
        out.push(format!("{who} 무기 강화: {}단계 → {}단계", o.weapon_rank + 1, n.weapon_rank + 1));
    }
    if n.armour_rank != o.armour_rank {
        out.push(format!("{who} 방어구 강화: {}단계 → {}단계", o.armour_rank + 1, n.armour_rank + 1));
    }

    named_set(who, "기벽", o.quirks.iter().map(|q| (&q.id, &q.name)), n.quirks.iter().map(|q| (&q.id, &q.name)), "획득", "제거", out);
    named_set(who, "질병", o.diseases.iter().map(|q| (&q.id, &q.name)), n.diseases.iter().map(|q| (&q.id, &q.name)), "감염", "치료", out);
    named_set(who, "장신구", o.trinkets.iter().map(|t| (&t.id, &t.name)), n.trinkets.iter().map(|t| (&t.id, &t.name)), "장착", "해제", out);

    for q in &n.quirks {
        if let Some(oq) = o.quirks.iter().find(|x| x.id == q.id) {
            if q.locked && !oq.locked {
                out.push(format!("{who} 기벽 고정: {}", q.name));
            }
        }
    }
    for s in n.combat_skills.iter().chain(&n.camping_skills) {
        let before = o.combat_skills.iter().chain(&o.camping_skills).find(|x| x.id == s.id);
        match before {
            Some(b) if s.level > b.level => out.push(format!("{who} 스킬 강화: {} {} → {}", s.name, b.level + 1, s.level + 1)),
            None => out.push(format!("{who} 스킬 선택: {}", s.name)),
            _ => {}
        }
    }
    if n.affliction != o.affliction {
        if let Some(a) = &n.affliction {
            out.push(format!("{who} 고통: {}", a.name));
        } else if o.affliction.is_some() {
            out.push(format!("{who} 고통 해소"));
        }
    }
    if n.virtue != o.virtue {
        if let Some(v) = &n.virtue {
            out.push(format!("{who} 미덕: {}", v.name));
        }
    }
    if n.building != o.building {
        match &n.building {
            Some(b) => out.push(format!("{who} → {}", b.name)),
            None => {
                if let Some(b) = &o.building {
                    out.push(format!("{who} {} 활동 종료", b.name));
                }
            }
        }
    }
}

fn named_set<'a>(
    who: &str,
    label: &str,
    old: impl Iterator<Item = (&'a String, &'a String)>,
    new: impl Iterator<Item = (&'a String, &'a String)>,
    gained: &str,
    lost: &str,
    out: &mut Vec<String>,
) {
    let old: Vec<_> = old.collect();
    let new: Vec<_> = new.collect();
    for (id, name) in &new {
        if !old.iter().any(|(oid, _)| oid == id) {
            out.push(format!("{who} {label} {gained}: {name}"));
        }
    }
    for (id, name) in &old {
        if !new.iter().any(|(nid, _)| nid == id) {
            out.push(format!("{who} {label} {lost}: {name}"));
        }
    }
}

fn signed(n: i64) -> String {
    if n >= 0 { format!("+{}", group(n)) } else { format!("-{}", group(-n)) }
}

/// 1250 -> "1,250"
fn group(n: i64) -> String {
    let s = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grouping() {
        assert_eq!(group(7765), "7,765");
        assert_eq!(group(100), "100");
        assert_eq!(signed(-1250), "-1,250");
    }
}
