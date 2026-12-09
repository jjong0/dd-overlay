//! Expedition state from `persist.raid.json` + `persist.map.json`.
//! Only built while `persist.game.json` says `inraid`.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::{Named, b, entries, f, i, s};
use crate::dson::name_hash;
use crate::gamedata::GameData;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Goal {
    pub id: String,
    pub label: String,
    pub current: i64,
    pub target: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Quest {
    /// Localized quest name ("전투", "소탕" …)
    pub name: String,
    pub kind: String,
    pub length: Named,
    pub difficulty: Named,
    pub goals: Vec<Goal>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MapInfo {
    pub rooms_total: usize,
    pub rooms_visited: usize,
    pub rooms_scouted: usize,
    pub corridors_total: usize,
    pub corridors_visited: usize,
    /// "방 F", "복도 F–J"
    pub location: String,
    pub location_is_room: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Enemy {
    /// 1-based front rank
    pub rank: u32,
    pub size: u32,
    pub class: String,
    pub name: String,
    pub hp: f64,
    pub max_hp: Option<f64>,
    /// Corpses keep a rank slot but don't act.
    pub corpse: bool,
    pub stunned: bool,
    /// Runtime buffs/debuffs on the enemy (e.g. weakening curse: PROT -10%)
    pub buffs: Vec<super::roster::ActiveBuff>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Battle {
    pub round: i64,
    pub monsters_surprised: bool,
    pub party_surprised: bool,
    pub enemies: Vec<Enemy>,
    /// This round's acting order (highest initiative first)
    pub turn_order: Vec<TurnEntry>,
    /// Raw `currentturn` from the save
    pub current_turn: i64,
    /// `before_turn_save`: true = saved at round start (nobody acted yet);
    /// false = saved right after `turn_order[current_turn]` finished acting.
    pub before_turn_save: bool,
    /// Index into `turn_order` of the unit that acts next (None = round over,
    /// waiting for the next round's initiative roll).
    pub next_turn: Option<usize>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TurnEntry {
    pub is_hero: bool,
    /// Hero roster id, or the enemy's index in `enemies`
    pub id: String,
    /// Stable identity across saves: "H<roster id>" / "M<battle guid>"
    pub key: String,
    pub initiative: f64,
}

/// Turn tracking across consecutive saves of one battle.
///
/// The game saves at round start (`before_turn_save`) and after every action,
/// with `currentturn` = index of the unit that just acted. When a unit dies it
/// leaves the initiative list and `currentturn` can lag behind by the number of
/// units removed this round, so the previous save's prediction is used to tell
/// who actually acted.
#[derive(Debug, Clone, Default)]
pub struct BattleTrack {
    round: i64,
    order: Vec<String>,
    cur: i64,
    bts: bool,
    /// Unit predicted to act next
    next: Option<String>,
    /// Units that left the initiative list this round
    removed_round: usize,
}

/// Returns the updated track and the index (into `turn_order`) of the next actor.
pub fn track_turn(prev: Option<&BattleTrack>, b: &Battle) -> (BattleTrack, Option<usize>) {
    let keys: Vec<String> = b.turn_order.iter().map(|t| t.key.clone()).collect();
    let cur = b.current_turn.max(0) as usize;
    let simple = if b.before_turn_save { cur } else { cur + 1 };
    let same_round = prev.is_some_and(|p| p.round == b.round);
    let removed_now: Vec<&String> = match prev {
        Some(p) if same_round => p.order.iter().filter(|k| !keys.contains(k)).collect(),
        _ => Vec::new(),
    };
    let removed_round = if same_round { prev.map(|p| p.removed_round).unwrap_or(0) + removed_now.len() } else { 0 };

    let idx = match prev {
        _ if !same_round || b.before_turn_save => simple,
        // Same save content again (e.g. another file of the same save): nothing happened
        Some(p) if p.order == keys && p.cur == b.current_turn && p.bts == b.before_turn_save => {
            p.next.as_ref().and_then(|n| keys.iter().position(|k| k == n)).unwrap_or(simple)
        }
        Some(p) => match p.next.as_ref().and_then(|n| keys.iter().position(|k| k == n)) {
            // The predicted unit acted if currentturn points at it, or lags behind
            // it by at most the units removed this round.
            Some(ai) if cur <= ai && ai <= cur + removed_round => ai + 1,
            Some(_) => simple,
            // The predicted unit died before acting: the actor is that many places on
            None => cur + removed_round + 1,
        },
        None => simple,
    };
    let next = keys.get(idx).cloned();
    let track = BattleTrack {
        round: b.round,
        order: keys,
        cur: b.current_turn,
        bts: b.before_turn_save,
        next,
        removed_round,
    };
    (track, (idx < b.turn_order.len()).then_some(idx))
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RaidStats {
    pub rooms_visited: i64,
    pub battles: i64,
    pub monsters_defeated: i64,
    pub curios: i64,
    pub hallway_steps: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Raid {
    pub dungeon: Named,
    pub quest: Quest,
    pub torch: f64,
    /// 밝음 / 희미함 / 어스름 / 어두움 / 칠흑
    pub torch_level: String,
    /// Roster ids, front rank first.
    pub party: Vec<String>,
    /// Supplies & provisions (consumables)
    pub supplies: Vec<Item>,
    /// Gold, gems, trinkets, heirlooms, journal pages … picked up this run
    pub loot: Vec<Item>,
    pub gold: i64,
    pub map: Option<MapInfo>,
    pub battle: Option<Battle>,
    pub stats: RaidStats,
    /// Curios on the known map with advice (current area first)
    pub curios: Vec<super::curio::CurioAdvice>,
}

pub fn torch_level(t: f64) -> &'static str {
    match t {
        t if t > 75.0 => "밝음",
        t if t > 50.0 => "희미함",
        t if t > 25.0 => "어스름",
        t if t > 0.0 => "어두움",
        _ => "칠흑",
    }
}

pub fn build(raid: &Value, map: Option<&Value>, gd: Option<&GameData>) -> Raid {
    let inst = &raid["raid_instance"];
    let dungeon_id = s(inst, "dungeon");
    let kind = s(inst, "type");
    let length = i(inst, "length");
    let difficulty = i(inst, "difficulty");
    let goal_ids: Vec<String> = inst["goal_ids"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();

    let quest = Quest {
        name: goal_ids
            .first()
            .and_then(|g| gd.and_then(|gd| gd.quest_name(kind, length, dungeon_id, g)))
            .unwrap_or_else(|| kind.to_string()),
        kind: kind.to_string(),
        length: Named::new(&length.to_string(), gd.and_then(|g| g.quest_length_name(length))),
        difficulty: Named::new(&difficulty.to_string(), gd.and_then(|g| g.difficulty_name(difficulty))),
        goals: goal_ids.iter().flat_map(|g| goals(g, &inst[g])).collect(),
    };

    let torch = f(raid, "torchlight");
    let party = raid["party"]["heroes"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_i64).map(|n| n.to_string()).collect())
        .unwrap_or_default();

    // Inventory: merge stacks of the same item.
    let mut supplies: Vec<Item> = Vec::new();
    let mut loot: Vec<Item> = Vec::new();
    for (_, it) in entries(&raid["party"]["inventory"]["items"]) {
        let (k, id, amount) = (s(it, "type"), s(it, "id"), i(it, "amount"));
        if k.is_empty() {
            continue;
        }
        let bucket = if k == "supply" || k == "provision" { &mut supplies } else { &mut loot };
        // journal pages: the id is the page number, keep them as one entry
        let (k, id) = if k == "journal_page" { (k, "") } else { (k, id) };
        match bucket.iter_mut().find(|x| x.kind == k && x.id == id) {
            Some(x) => x.amount += amount,
            None => bucket.push(Item {
                kind: k.to_string(),
                id: id.to_string(),
                name: gd.and_then(|g| g.item_name(k, id)).unwrap_or_else(|| if id.is_empty() { k.to_string() } else { id.to_string() }),
                amount,
            }),
        }
    }
    let gold = loot.iter().filter(|x| x.kind == "gold").map(|x| x.amount).sum();

    let stat = |key: &str| i(&raid["stat_database"][key], "count");
    let stats = RaidStats {
        rooms_visited: stat("ROOM_VISITED"),
        battles: stat("BATTLE_COMPLETED"),
        monsters_defeated: stat("MONSTER_DEFEATED"),
        curios: stat("CURIO_INVESTIGATED"),
        hallway_steps: stat("HALLWAY_STEP_COMPLETED"),
    };

    let battle = (b(raid, "inbattle") && raid["battle"].is_object()).then(|| battle(&raid["battle"], gd));

    let curios = match (map, gd) {
        (Some(m), Some(gd)) => curio_list(&m["map"], i(raid, "in_area"), &supplies, gd),
        _ => Vec::new(),
    };

    Raid {
        dungeon: Named::new(dungeon_id, gd.and_then(|g| g.dungeon_name(dungeon_id))),
        quest,
        torch,
        torch_level: torch_level(torch).to_string(),
        party,
        supplies,
        loot,
        gold,
        curios,
        map: map.and_then(|m| map_info(&m["map"], i(raid, "in_area"))),
        battle,
        stats,
    }
}

/// Curios in known areas. A tile holds a curio when `curio_prop` (hash of the
/// prop name in curio_props.csv) is set and `content` isn't 0 (0 = already used).
fn curio_list(map: &Value, in_area: i64, supplies: &[Item], gd: &GameData) -> Vec<super::curio::CurioAdvice> {
    let Some(dynamic) = map["static_dynamic"]["areas"].as_object() else { return Vec::new() };
    let statics = &map["static_dynamic"]["static_save"]["base_root"]["areas"];
    let current = entries(statics)
        .find(|(_, v)| v.get("id").and_then(Value::as_i64) == Some(in_area))
        .map(|(k, _)| k.clone())
        .or_else(|| dynamic.keys().find(|k| name_hash(k) as i64 == in_area).cloned());

    let mut out: Vec<(u8, super::curio::CurioAdvice)> = Vec::new();
    for (key, area) in dynamic.iter().filter(|(k, _)| !k.contains('#')) {
        let here = current.as_deref() == Some(key.as_str());
        let knowledge = i(area, "knowledge");
        if !here && knowledge < 2 {
            continue;
        }
        for (_, tile) in entries(&area["tiles"]) {
            let prop = i(tile, "curio_prop");
            if prop == 0 || i(tile, "content") == 0 {
                continue;
            }
            let Some(def) = gd.curios.props.get(&(prop as i32)).and_then(|t| gd.curios.curios.get(t)) else { continue };
            let ui = gd.curios.prop_ui.get(&(prop as i32)).map(String::as_str);
            let (label, _) = area_label(key);
            let order = if here { 0 } else if knowledge == 2 { 1 } else { 2 };
            out.push((order, super::curio::advise(def, ui, &label, here, supplies, gd)));
        }
    }
    out.sort_by_key(|(o, c)| (*o, c.area.clone()));
    out.into_iter().map(|(_, c)| c).collect()
}

/// A goal object holds `current_*` / `target_*` counter pairs.
fn goals(id: &str, v: &Value) -> Vec<Goal> {
    let label = match id {
        "battle_all_rooms" => "방 전투",
        "explore_all_rooms" => "방 탐험",
        "kill_boss" | "boss" => "보스 처치",
        "activate" | "activate_all" => "활성화",
        "gather" => "수집",
        _ => id,
    };
    let mut out = Vec::new();
    for (k, cur) in entries(v) {
        let Some(name) = k.strip_prefix("current_") else { continue };
        if let Some(target) = v.get(format!("target_{name}")).and_then(Value::as_i64) {
            out.push(Goal { id: id.to_string(), label: label.to_string(), current: cur.as_i64().unwrap_or(0), target });
        }
    }
    out
}

fn battle(bt: &Value, gd: Option<&GameData>) -> Battle {
    let mut enemies: Vec<(i64, &Value)> = entries(&bt["enemies"])
        .filter_map(|(k, v)| k.parse::<i64>().ok().map(|n| (n, v)))
        .collect();
    enemies.sort_by_key(|(n, _)| *n);
    let enemies_guids: Vec<i64> = enemies.iter().map(|(_, e)| i(&e["data"], "battle_guid")).collect();
    let mut rank = 1;
    let list = enemies
        .into_iter()
        .map(|(_, e)| {
            let d = &e["data"];
            let class = s(d, "monster_class");
            let def = gd.and_then(|g| g.monsters.get(class));
            let size = def.map(|m| m.size.max(1)).unwrap_or(1);
            let actor_name = s(&d["actor"], "name");
            let enemy = Enemy {
                rank,
                size,
                class: class.to_string(),
                name: if actor_name.is_empty() {
                    gd.and_then(|g| g.monster_name(class)).unwrap_or_else(|| class.to_string())
                } else {
                    actor_name.to_string()
                },
                hp: f(&d["actor"], "current_hp"),
                max_hp: def.map(|m| m.hp),
                corpse: class.contains("corpse"),
                stunned: i(&d["actor"], "stunned") > 0,
                buffs: super::roster::active_buffs(&d["actor"]),
            };
            rank += size;
            enemy
        })
        .collect();
    // Turn order: heroes by roster guid, monsters by battle guid.
    let guid_to_idx: HashMap<i64, usize> = enemies_guids.iter().enumerate().map(|(i, g)| (*g, i)).collect();
    let mut turn_order: Vec<TurnEntry> = Vec::new();
    for (_, t) in entries(&bt["initiative"]["heroes"]) {
        let id = i(t, "roster_guid").to_string();
        turn_order.push(TurnEntry { is_hero: true, key: format!("H{id}"), id, initiative: init_value(t) });
    }
    for (_, t) in entries(&bt["initiative"]["monsters"]) {
        let guid = i(t, "battle_guid");
        if let Some(idx) = guid_to_idx.get(&guid) {
            turn_order.push(TurnEntry { is_hero: false, id: idx.to_string(), key: format!("M{guid}"), initiative: init_value(t) });
        }
    }
    turn_order.sort_by(|a, b| b.initiative.partial_cmp(&a.initiative).unwrap_or(std::cmp::Ordering::Equal));

    // The game saves at round start and after every action (not when a unit
    // starts choosing), so the unit to act next depends on `before_turn_save`.
    let current_turn = i(bt, "currentturn");
    let before_turn_save = b(bt, "before_turn_save");
    let next = if before_turn_save { current_turn } else { current_turn + 1 }.max(0) as usize;
    let next_turn = (next < turn_order.len()).then_some(next);

    Battle {
        round: i(bt, "round"),
        monsters_surprised: b(bt, "monsters_surprised"),
        party_surprised: b(bt, "party_surprised"),
        enemies: list,
        turn_order,
        current_turn,
        before_turn_save,
        next_turn,
    }
}

/// Initiative is an f32; older logs hold the raw bits as an integer.
fn init_value(t: &Value) -> f64 {
    let v = f(t, "initiative");
    if v > 1.0e6 { f32::from_bits(v as u32) as f64 } else { v }
}

/// `rooF` -> "방 F", `coFJ` -> "복도 F–J"
fn area_label(key: &str) -> (String, bool) {
    if let Some(r) = key.strip_prefix("roo") {
        (format!("방 {r}"), true)
    } else if let Some(c) = key.strip_prefix("cor").filter(|c| c.chars().count() == 1) {
        // tutorial map: "corA" = the corridor leading from room A
        (format!("복도 ({c} 쪽)"), false)
    } else if let Some(c) = key.strip_prefix("co") {
        let chars: Vec<char> = c.chars().collect();
        if chars.len() == 2 {
            (format!("복도 {}–{}", chars[0], chars[1]), false)
        } else {
            (format!("복도 {c}"), false)
        }
    } else {
        (key.to_string(), false)
    }
}

/// Exploration summary. Dynamic `areas.<key>.knowledge`: 3 = visited, 2 = scouted.
/// The party's `in_area` hash matches the static `areas.<key>.id`.
fn map_info(map: &Value, in_area: i64) -> Option<MapInfo> {
    let dynamic = map["static_dynamic"]["areas"].as_object()?;
    let statics = &map["static_dynamic"]["static_save"]["base_root"]["areas"];

    let id_to_key: HashMap<i64, &str> = entries(statics)
        .filter_map(|(k, v)| v.get("id").and_then(Value::as_i64).map(|id| (id, k.as_str())))
        .collect();

    let (mut rt, mut rv, mut rs, mut ct, mut cv) = (0, 0, 0, 0, 0);
    for (k, a) in dynamic.iter().filter(|(k, _)| !k.contains('#')) {
        let knowledge = i(a, "knowledge");
        if k.starts_with("roo") {
            rt += 1;
            if knowledge >= 3 {
                rv += 1;
            } else if knowledge == 2 {
                rs += 1;
            }
        } else {
            ct += 1;
            if knowledge >= 3 {
                cv += 1;
            }
        }
    }
    // Fallback: some areas may be keyed by name hash instead of the static id.
    let key = id_to_key.get(&in_area).copied().or_else(|| {
        dynamic.keys().map(String::as_str).find(|k| name_hash(k) as i64 == in_area)
    });
    let (location, location_is_room) = key.map(area_label).unwrap_or_else(|| ("알 수 없음".into(), false));
    Some(MapInfo {
        rooms_total: rt,
        rooms_visited: rv,
        rooms_scouted: rs,
        corridors_total: ct,
        corridors_visited: cv,
        location,
        location_is_room,
    })
}
