//! Town advice (rule-based, from game data): which quest to take, the party
//! and its supplies, who goes to the abbey/tavern, and sanitarium treatments,
//! with a gold budget.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;

use crate::gamedata::GameData;
use crate::gamedata::effects::EffectKind;
use crate::model::estate::Estate;
use crate::model::{Hero, b, entries, i, s};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PartySlot {
    pub rank: usize,
    pub hero_id: String,
    pub name: String,
    pub class_name: String,
    pub level: usize,
    /// Skills usable from this rank
    pub usable: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SupplyLine {
    pub id: String,
    pub name: String,
    pub amount: i64,
    pub cost: i64,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Expedition {
    pub quest_id: String,
    /// "폐허 · 전투 · 짧음 · 견습 (1레벨)"
    pub quest_label: String,
    pub reward: String,
    pub party: Vec<PartySlot>,
    pub party_notes: Vec<String>,
    pub supplies: Vec<SupplyLine>,
    pub supply_cost: i64,
    /// Other quests considered, best first ("label (점수)")
    pub alternatives: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Todo {
    /// "stress" | "sanitarium"
    pub kind: String,
    pub hero_id: String,
    pub text: String,
    pub detail: String,
    pub cost: i64,
    /// 1 = urgent, 2 = recommended, 3 = optional
    pub priority: u8,
    /// Still affordable after higher-priority spending
    pub affordable: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TownAdvice {
    pub gold: i64,
    pub planned_cost: i64,
    pub expedition: Option<Expedition>,
    pub todos: Vec<Todo>,
    pub recruits: Vec<crate::town_extra::RecruitAdvice>,
    pub trinket_moves: Vec<crate::town_extra::TrinketMove>,
    pub notes: Vec<String>,
}

// ------------------------------------------------------------ town save ----

struct TownSave {
    bought: HashSet<(String, String)>,
    /// building -> activity -> occupied slot count
    occupied: HashMap<String, HashMap<String, usize>>,
    unlocked: HashSet<String>,
    busy: HashSet<String>,
    /// hero id -> (building, activity) they're staying in this week
    staying: Vec<(String, String, String)>,
}

fn town_save(town: Option<&Value>, upgrades: Option<&Value>, gd: &GameData) -> TownSave {
    let mut bought = HashSet::new();
    if let Some(u) = upgrades {
        for (_, p) in entries(&u["purchases"]) {
            if b(p, "is_purchased") {
                if let Some(tree) = gd.town.upgrade_trees.get(&(i(p, "tree_id") as i32)) {
                    bought.insert((tree.clone(), s(p, "requirement_code").to_string()));
                }
            }
        }
    }
    let mut occupied: HashMap<String, HashMap<String, usize>> = HashMap::new();
    let mut unlocked = HashSet::new();
    let mut busy = HashSet::new();
    let mut staying = Vec::new();
    if let Some(t) = town {
        for (bid, bdata) in entries(&t["buildings"]) {
            let acts = &bdata["activities"];
            if acts.as_object().is_some_and(|o| !o.is_empty()) {
                unlocked.insert(bid.clone());
            }
            for (aid, slots) in entries(acts) {
                let mut n = 0;
                for (_, slot) in entries(slots) {
                    let hero = i(slot, "hero");
                    if hero > 0 && slot.get("visitsRemaining").is_some() {
                        n += 1;
                        busy.insert(hero.to_string());
                        staying.push((hero.to_string(), bid.clone(), aid.clone()));
                    }
                }
                occupied.entry(bid.clone()).or_default().insert(aid.clone(), n);
            }
        }
    }
    TownSave { bought, occupied, unlocked, busy, staying }
}

/// The last entry of an upgrade list whose requirement has been purchased.
fn level<'a>(list: &'a Value, default_tree: &str, bought: &HashSet<(String, String)>) -> Option<&'a Value> {
    let mut best = None;
    for e in list.as_array()? {
        match e["upgrade_requirement_code"].as_str() {
            None => best = Some(e),
            Some(code) => {
                let tree = e["upgrade_tree_id"].as_str().unwrap_or(default_tree);
                if bought.contains(&(tree.to_string(), code.to_string())) {
                    best = Some(e);
                }
            }
        }
    }
    best
}

fn gold_cost(v: Option<&Value>) -> i64 {
    v.and_then(|e| e["cost_currency"]["amount"].as_i64()).unwrap_or(0)
}

// --------------------------------------------------------------- skills ----

struct Roles {
    heal: bool,
    stun: bool,
    stress_heal: bool,
}

fn skill_ranks(h: &Hero, gd: &GameData) -> Vec<(String, Vec<u32>)> {
    let Some(class) = gd.heroes.get(&h.class.id) else { return Vec::new() };
    h.combat_skills
        .iter()
        .filter_map(|sk| {
            let lvl = class.skill(&sk.id, sk.level)?;
            Some((sk.name.clone(), lvl.launch.chars().filter_map(|c| c.to_digit(10)).collect()))
        })
        .collect()
}

fn roles(h: &Hero, gd: &GameData) -> Roles {
    let mut r = Roles { heal: false, stun: false, stress_heal: false };
    let Some(class) = gd.heroes.get(&h.class.id) else { return r };
    for sk in &h.combat_skills {
        let Some(lvl) = class.skill(&sk.id, sk.level) else { continue };
        if lvl.heal.is_some() {
            r.heal = true;
        }
        for e in lvl.effects.iter().filter_map(|n| gd.effects.get(n)) {
            if e.kind() == EffectKind::Stun {
                r.stun = true;
            }
            if e.has("healstress") {
                r.stress_heal = true;
            }
        }
    }
    r
}

fn final_stat(h: &Hero, key: &str) -> f64 {
    h.final_stats.as_ref().and_then(|f| f.stats.iter().find(|s| s.key == key)).map(|s| s.value).unwrap_or(0.0)
}

/// Best lineup (front rank first) for up to 4 heroes, with its score.
fn best_party<'a>(cands: &[&'a Hero], gd: &GameData) -> Option<(f64, Vec<&'a Hero>, Vec<String>)> {
    let n = cands.len();
    if n == 0 {
        return None;
    }
    let k = n.min(4);
    let ranks: Vec<Vec<(String, Vec<u32>)>> = cands.iter().map(|h| skill_ranks(h, gd)).collect();
    let role: Vec<Roles> = cands.iter().map(|h| roles(h, gd)).collect();
    let mut best: Option<(f64, Vec<usize>)> = None;

    let mut combo: Vec<usize> = (0..k).collect();
    loop {
        // every ordering of this combination
        let mut perm = combo.clone();
        permute(&mut perm, 0, &mut |order: &[usize]| {
            let mut score = 0.0;
            for (pos, &hi) in order.iter().enumerate() {
                let rank = pos as u32 + 1;
                let h = cands[hi];
                let usable = ranks[hi].iter().filter(|(_, l)| l.contains(&rank)).count() as f64;
                score += if usable == 0.0 { -30.0 } else { usable * 3.0 };
                if rank <= 2 {
                    score += final_stat(h, "max_hp") / 5.0 + final_stat(h, "protection_rating") / 5.0;
                }
            }
            let sel: Vec<usize> = order.to_vec();
            if sel.iter().any(|&x| role[x].heal) {
                score += 10.0;
            }
            if sel.iter().any(|&x| role[x].stun) {
                score += 5.0;
            }
            if sel.iter().any(|&x| role[x].stress_heal) {
                score += 3.0;
            }
            for &x in &sel {
                let h = cands[x];
                score += h.level as f64 * 2.0 - h.stress / 8.0 - h.diseases.len() as f64 * 6.0;
                if h.affliction.is_some() {
                    score -= 20.0;
                }
            }
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, order.to_vec()));
            }
        });
        // next combination (lexicographic)
        let mut i = k;
        loop {
            if i == 0 {
                let (score, order) = best?;
                let lineup: Vec<&Hero> = order.iter().map(|&x| cands[x]).collect();
                let mut notes = Vec::new();
                if !order.iter().any(|&x| role[x].heal) {
                    notes.push("치유 스킬을 가진 영웅이 없습니다".into());
                }
                if !order.iter().any(|&x| role[x].stun) {
                    notes.push("기절 스킬이 없습니다".into());
                }
                if lineup.len() < 4 {
                    notes.push(format!("출발 가능한 영웅이 {}명뿐입니다", lineup.len()));
                }
                return Some((score, lineup, notes));
            }
            i -= 1;
            if combo[i] < n - k + i {
                combo[i] += 1;
                for j in i + 1..k {
                    combo[j] = combo[j - 1] + 1;
                }
                break;
            }
        }
    }
}

fn permute(v: &mut Vec<usize>, start: usize, f: &mut dyn FnMut(&[usize])) {
    if start == v.len() {
        f(v);
        return;
    }
    for i in start..v.len() {
        v.swap(start, i);
        permute(v, start + 1, f);
        v.swap(start, i);
    }
}

// ----------------------------------------------------------------- advise ----

fn max_level_for(difficulty: i64) -> usize {
    match difficulty {
        d if d <= 1 => 2,
        d if d <= 3 => 4,
        _ => 6,
    }
}

const ACTIVITY_NAMES: &[(&str, &str)] = &[
    ("meditation", "명상"),
    ("prayer", "기도"),
    ("flagellation", "채찍질"),
    ("bar", "음주"),
    ("gambling", "도박"),
    ("brothel", "유곽"),
];

pub fn advise<'a>(save: &dyn Fn(&str) -> Option<&'a Value>, heroes: &[Hero], estate: &Estate, gd: &GameData) -> TownAdvice {
    let root = |f: &str| -> Option<&'a Value> { save(f).map(|v| &v["base_root"]) };
    let ts = town_save(root("persist.town.json"), root("persist.upgrades.json"), gd);
    let gold = estate.wallet.iter().find(|c| c.id == "gold").map(|c| c.amount).unwrap_or(0);
    let mut notes = Vec::new();

    let busy = |h: &Hero| ts.busy.contains(&h.id) || h.building.is_some();
    let available: Vec<&Hero> = heroes.iter().filter(|h| !busy(h)).collect();
    let staying: Vec<String> = ts
        .staying
        .iter()
        .filter_map(|(hid, bid, aid)| {
            let h = heroes.iter().find(|h| h.id == *hid)?;
            let act = match bid.as_str() {
                "sanitarium" => if aid == "disease_treatment" { "질병 치료" } else { "기벽 치료" }.to_string(),
                _ => ACTIVITY_NAMES.iter().find(|(a, _)| a == aid).map(|(_, n)| n.to_string()).unwrap_or_else(|| aid.clone()),
            };
            Some(format!("{}({act})", h.name))
        })
        .collect();
    if !staying.is_empty() {
        notes.push(format!("이번 주 활동 중이라 출발할 수 없음: {}", staying.join(", ")));
    }

    // --- quest + party ---------------------------------------------------
    let mut options: Vec<(f64, Expedition)> = Vec::new();
    if let Some(q) = root("persist.quest.json") {
        for (_, quest) in entries(&q["quests"]) {
            let dungeon = s(quest, "dungeon");
            let difficulty = i(quest, "difficulty");
            let length = i(quest, "length");
            let max_lvl = max_level_for(difficulty);
            let cands: Vec<&Hero> = available
                .iter()
                .copied()
                .filter(|h| h.level <= max_lvl && h.stress < 70.0 && h.affliction.is_none())
                .collect();
            let Some((pscore, lineup, party_notes)) = best_party(&cands, gd) else { continue };
            let goal = quest["goal_ids"].as_array().and_then(|a| a.first()).and_then(Value::as_str).unwrap_or("");
            let kind = s(quest, "type");
            let rewards: Vec<(String, String, i64)> = entries(&quest["completion_reward"]["items_definition"]["items"])
                .map(|(_, it)| (s(it, "type").to_string(), s(it, "id").to_string(), i(it, "amount")))
                .collect();
            let reward_gold: i64 = rewards.iter().filter(|r| r.0 == "gold").map(|r| r.2).sum();
            let heirlooms: i64 = rewards.iter().filter(|r| r.0 == "heirloom").map(|r| r.2).sum();
            let boss = kind == "kill_boss" || b(quest, "is_plot_quest");
            let avg_level = lineup.iter().map(|h| h.level as f64).sum::<f64>() / lineup.len() as f64;
            let mut score = pscore + reward_gold as f64 / 500.0 + heirlooms as f64 * 0.5 - (length - 1) as f64 * 2.0;
            if lineup.len() < 4 {
                // Short-handed parties: prefer short quests
                score -= 25.0 * (4 - lineup.len()) as f64 + (length - 1) as f64 * 6.0;
            }
            // Boss/plot quests need a party at their level; other quests well
            // above the party's level are risky.
            if boss && avg_level + 0.5 < difficulty as f64 {
                continue;
            }
            if difficulty as f64 > avg_level + 1.5 {
                score -= (difficulty as f64 - avg_level - 1.5) * 8.0;
            }
            let dungeon_name = gd.dungeon_name(dungeon).unwrap_or_else(|| dungeon.to_string());
            let quest_name = gd.quest_name(kind, length, dungeon, goal).unwrap_or_else(|| kind.to_string());
            let label = format!(
                "{dungeon_name} · {quest_name} · {} · {}",
                gd.quest_length_name(length).unwrap_or_else(|| length.to_string()),
                gd.difficulty_name(difficulty).unwrap_or_else(|| format!("{difficulty}레벨"))
            );
            let reward = rewards
                .iter()
                .map(|(t, id, n)| match t.as_str() {
                    "gold" => format!("골드 {n}"),
                    "heirloom" => format!("{} {n}", gd.currency_name(id).unwrap_or_else(|| id.clone())),
                    "trinket" => format!("장신구 {}", gd.trinket_name(id).unwrap_or_else(|| id.clone())),
                    _ => format!("{t} {n}"),
                })
                .collect::<Vec<_>>()
                .join(", ");
            let mut pn = party_notes;
            if boss {
                pn.push("보스 퀘스트입니다".into());
            }
            let (supplies, supply_cost) = supplies(dungeon, length, &lineup, gd);
            let party = lineup
                .iter()
                .enumerate()
                .map(|(pos, h)| PartySlot {
                    rank: pos + 1,
                    hero_id: h.id.clone(),
                    name: h.name.clone(),
                    class_name: h.class.name.clone(),
                    level: h.level,
                    usable: skill_ranks(h, gd)
                        .into_iter()
                        .filter(|(_, l)| l.contains(&(pos as u32 + 1)))
                        .map(|(n, _)| n)
                        .collect(),
                })
                .collect();
            options.push((
                score,
                Expedition {
                    quest_id: s(quest, "id").to_string(),
                    quest_label: label,
                    reward,
                    party,
                    party_notes: pn,
                    supplies,
                    supply_cost,
                    alternatives: Vec::new(),
                },
            ));
        }
    }
    options.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let expedition = if options.is_empty() {
        notes.push("퀘스트 게시판 정보가 없습니다 (세이브에 퀘스트가 없거나 원정 중)".into());
        None
    } else {
        let alternatives = options.iter().skip(1).take(3).map(|(_, e)| format!("{} — {}", e.quest_label, e.reward)).collect();
        let mut best = options.swap_remove(0).1;
        best.alternatives = alternatives;
        Some(best)
    };
    let in_party: HashSet<String> = expedition.iter().flat_map(|e| e.party.iter().map(|p| p.hero_id.clone())).collect();

    // --- stress relief ------------------------------------------------------
    let mut todos = Vec::new();
    let mut assigned: HashMap<String, usize> = HashMap::new();
    let mut stressed: Vec<&Hero> = available
        .iter()
        .copied()
        .filter(|h| !in_party.contains(&h.id) && (h.stress >= 25.0 || h.affliction.is_some()))
        .collect();
    stressed.sort_by(|a, b| b.stress.partial_cmp(&a.stress).unwrap());
    let relief_open = ts.unlocked.contains("abbey") || ts.unlocked.contains("tavern");
    if !relief_open && !stressed.is_empty() {
        let req = gd.town.buildings.get("abbey").and_then(|v| v["requirements"]["number_of_quests_finished"].as_i64()).unwrap_or(2);
        notes.push(format!("수도원·주점이 아직 잠겨 있습니다 (원정 {req}회 완료 후 해금)"));
    }
    for h in stressed {
        let hero_quirks: Vec<&str> = h.quirks.iter().chain(&h.diseases).map(|q| q.id.as_str()).collect();
        let mut best: Option<(f64, String, String, i64, f64, f64)> = None; // (score, building, act, cost, heal, side)
        for building in ["abbey", "tavern"] {
            if !ts.unlocked.contains(building) {
                continue;
            }
            let Some(def) = gd.town.buildings.get(building) else { continue };
            for act in def["data"]["activities"].as_array().into_iter().flatten() {
                let Some(aid) = act["id"].as_str() else { continue };
                let d = &act["data"];
                let forbidden = d["requirements"].as_array().into_iter().flatten().any(|r| {
                    r["type"] == "not_have_quirks"
                        && r["data"]["quirk_library_names"].as_array().into_iter().flatten().any(|q| q.as_str().is_some_and(|q| hero_quirks.contains(&q)))
                });
                if forbidden {
                    continue;
                }
                let tree = format!("{building}.{aid}");
                let slots = level(&d["slot_upgrades"], &tree, &ts.bought).and_then(|e| e["number_of_slots"].as_u64()).unwrap_or(1) as usize;
                let used = ts.occupied.get(building).and_then(|m| m.get(aid)).copied().unwrap_or(0) + assigned.get(aid).copied().unwrap_or(0);
                if used >= slots {
                    continue;
                }
                let cost = gold_cost(level(&d["cost_upgrades"], &tree, &ts.bought));
                let heal_entry = level(&d["stress_upgrades"], &tree, &ts.bought);
                let heal_base = heal_entry
                    .map(|e| (e["heal_low"].as_f64().unwrap_or(0.0) + e["heal_high"].as_f64().unwrap_or(0.0)) / 2.0)
                    .unwrap_or(0.0);
                let bonus: f64 = h
                    .quirks
                    .iter()
                    .filter_map(|q| gd.quirks.get(&q.id))
                    .flat_map(|q| q.buffs.iter())
                    .filter_map(|bid| gd.buffs.get(bid))
                    .filter(|b| b.stat_type == "stress_heal_received_percent" && (b.rule_type == "always" || b.rule_data.string == aid))
                    .map(|b| b.amount)
                    .sum();
                let heal = heal_base * (1.0 + bonus);
                let side = d["side_effects"]["chance"].as_f64().unwrap_or(0.0);
                let useful = heal.min(h.stress.max(1.0));
                let score = useful / (cost.max(1) as f64) * 1000.0 + useful / 10.0 - side * 2.0;
                if best.as_ref().is_none_or(|b| score > b.0) {
                    best = Some((score, building.to_string(), aid.to_string(), cost, heal, side));
                }
            }
        }
        if let Some((_, building, aid, cost, heal, side)) = best {
            *assigned.entry(aid.clone()).or_default() += 1;
            let act_name = ACTIVITY_NAMES.iter().find(|(a, _)| *a == aid).map(|(_, n)| *n).unwrap_or(&aid);
            let bname = gd.building_name(&building).unwrap_or_else(|| building.clone());
            let urgent = h.stress >= 60.0 || h.affliction.is_some();
            todos.push(Todo {
                kind: "stress".into(),
                hero_id: h.id.clone(),
                text: format!("{} → {bname} {act_name}", h.name),
                detail: format!(
                    "스트레스 {:.0}{} · 회복 약 {:.0} · 부작용 확률 {:.0}%",
                    h.stress,
                    h.affliction.as_ref().map(|a| format!(" ({})", a.name)).unwrap_or_default(),
                    heal,
                    side * 100.0
                ),
                cost,
                priority: if urgent { 1 } else { 2 },
                affordable: true,
            });
        } else if relief_open {
            todos.push(Todo {
                kind: "stress".into(),
                hero_id: h.id.clone(),
                text: format!("{}: 이용 가능한 스트레스 활동이 없습니다", h.name),
                detail: format!("스트레스 {:.0} · 기벽 제한 또는 빈자리 없음", h.stress),
                cost: 0,
                priority: 3,
                affordable: true,
            });
        }
    }

    // --- sanitarium -----------------------------------------------------------
    if ts.unlocked.contains("sanitarium") {
        if let Some(def) = gd.town.buildings.get("sanitarium") {
            let acts = def["data"]["activities"].as_array().cloned().unwrap_or_default();
            let find = |id: &str| acts.iter().find(|a| a["id"] == id).map(|a| a["data"].clone());
            let treat = find("treatment").unwrap_or(Value::Null);
            let disease = find("disease_treatment").unwrap_or(Value::Null);
            let quirk_cost = gold_cost(level(&treat["negative_quirk_cost_upgrades"], "sanitarium.cost", &ts.bought));
            let disease_cost = gold_cost(level(&disease["disease_quirk_cost_upgrades"], "sanitarium.disease_quirk_cost", &ts.bought));
            let slots_t = level(&treat["slot_upgrades"], "sanitarium.slots", &ts.bought).and_then(|e| e["number_of_slots"].as_u64()).unwrap_or(1) as usize;
            let slots_d = level(&disease["slot_upgrades"], "sanitarium.disease_slots", &ts.bought).and_then(|e| e["number_of_slots"].as_u64()).unwrap_or(1) as usize;
            let mut free_t = slots_t.saturating_sub(ts.occupied.get("sanitarium").and_then(|m| m.get("treatment")).copied().unwrap_or(0));
            let mut free_d = slots_d.saturating_sub(ts.occupied.get("sanitarium").and_then(|m| m.get("disease_treatment")).copied().unwrap_or(0));
            let assigned_stress: HashSet<String> = todos.iter().filter(|t| t.kind == "stress" && t.cost > 0).map(|t| t.hero_id.clone()).collect();
            let pool: Vec<&Hero> = available.iter().copied().filter(|h| !in_party.contains(&h.id) && !assigned_stress.contains(&h.id)).collect();

            for h in pool.iter().filter(|h| !h.diseases.is_empty()) {
                if free_d == 0 {
                    break;
                }
                free_d -= 1;
                let names: Vec<&str> = h.diseases.iter().map(|q| q.name.as_str()).collect();
                todos.push(Todo {
                    kind: "sanitarium".into(),
                    hero_id: h.id.clone(),
                    text: format!("{} → 요양원 질병 치료", h.name),
                    detail: format!("{} ({})", names.join(", "), h.diseases.iter().flat_map(|q| q.effects.iter().cloned()).take(3).collect::<Vec<_>>().join(", ")),
                    cost: disease_cost,
                    priority: 1,
                    affordable: true,
                });
            }

            let mut quirk_cands: Vec<(f64, &Hero, &crate::model::roster::Quirk)> = Vec::new();
            for h in &pool {
                let worst = h
                    .quirks
                    .iter()
                    .filter(|q| !q.positive && !q.locked)
                    .map(|q| (quirk_harm(&q.id, gd), q))
                    .max_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
                if let Some((harm, q)) = worst {
                    if harm >= 3.0 {
                        quirk_cands.push((harm, h, q));
                    }
                }
            }
            quirk_cands.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
            for (harm, h, q) in quirk_cands {
                if free_t == 0 {
                    break;
                }
                free_t -= 1;
                todos.push(Todo {
                    kind: "sanitarium".into(),
                    hero_id: h.id.clone(),
                    text: format!("{} → 요양원 기벽 치료: {}", h.name, q.name),
                    detail: if q.effects.is_empty() { "행동 제약 기벽".into() } else { q.effects.join(", ") },
                    cost: quirk_cost,
                    priority: if harm >= 6.0 { 2 } else { 3 },
                    affordable: true,
                });
            }
        }
    }

    // --- blacksmith / guild, recruits, trinkets ---------------------------------
    let alive_refs: Vec<&Hero> = heroes.iter().collect();
    let (ups, up_notes) = crate::town_extra::upgrades(&alive_refs, &in_party, &ts.bought, gd);
    todos.extend(ups);
    notes.extend(up_notes);
    let (recruits, rec_notes) = crate::town_extra::recruits(root("persist.town.json"), heroes, &ts.bought, gd);
    notes.extend(rec_notes);
    let ranks: HashMap<String, usize> = expedition.iter().flat_map(|e| e.party.iter().map(|p| (p.hero_id.clone(), p.rank))).collect();
    let trinket_moves = crate::town_extra::trinkets(&alive_refs, &in_party, &ranks, root("persist.estate.json"), gd);

    // --- budget ---------------------------------------------------------------
    let mut left = gold - expedition.as_ref().map(|e| e.supply_cost).unwrap_or(0);
    if left < 0 {
        notes.push(format!("보급품 비용이 보유 골드보다 {}만큼 많습니다", -left));
    }
    todos.sort_by_key(|t| t.priority);
    let mut planned = expedition.as_ref().map(|e| e.supply_cost).unwrap_or(0);
    for t in todos.iter_mut() {
        t.affordable = t.cost <= left;
        if t.affordable {
            left -= t.cost;
            planned += t.cost;
        }
    }

    TownAdvice { gold, planned_cost: planned, expedition, todos, recruits, trinket_moves, notes }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use serde_json::Value;

    use crate::gamedata::{self, GameData};

    /// Old campaign in town (2026-11-28): 7 heroes, abbey/tavern/sanitarium open.
    #[test]
    fn town_fixture_advice() {
        let Some(gd) = gamedata::locate().and_then(|r| GameData::load(&r).ok()) else { return };
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/town1");
        let mut saves: HashMap<String, Value> = HashMap::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            saves.insert(n, crate::dson::decode(&std::fs::read(e.path()).unwrap()).unwrap());
        }
        let st = crate::model::build(&|f| saves.get(f), Some(&gd));
        let a = st.town_advice.expect("town advice outside raids");
        eprintln!("골드 {} · 계획 비용 {}", a.gold, a.planned_cost);
        if let Some(e) = &a.expedition {
            eprintln!("퀘스트: {} — 보상 {}", e.quest_label, e.reward);
            for p in &e.party {
                eprintln!("  {}열 {} ({} Lv{}) 사용 가능: {:?}", p.rank, p.name, p.class_name, p.level, p.usable);
            }
            eprintln!("  메모: {:?}", e.party_notes);
            for s in &e.supplies {
                eprintln!("  구매 {} ×{} = {} ({})", s.name, s.amount, s.cost, s.reason);
            }
            eprintln!("  보급 합계 {} / 대안 {:?}", e.supply_cost, e.alternatives);
        }
        for t in &a.todos {
            eprintln!("[{}] {} — {} (비용 {}, {})", t.priority, t.text, t.detail, t.cost, if t.affordable { "가능" } else { "골드 부족" });
        }
        eprintln!("notes {:?}", a.notes);
        for m in &a.trinket_moves {
            eprintln!("장신구 {} [{}] {:?} -> {:?} : {}", m.trinket, m.rarity, m.from, m.to, m.effects);
        }

        let e = a.expedition.as_ref().expect("quest board has quests");
        assert!(!e.party.is_empty() && e.party.len() <= 4);
        // Every party member can use at least one skill from their rank
        assert!(e.party.iter().all(|p| !p.usable.is_empty()), "{:?}", e.party);
        // No hero is both in the party and sent to an activity
        for t in &a.todos {
            assert!(!e.party.iter().any(|p| p.hero_id == t.hero_id && t.cost > 0));
        }
        assert!(e.supplies.iter().any(|s| s.id.is_empty()), "food is always bought");
        assert!(a.notes.iter().any(|n| n.contains("활동 중")), "busy heroes are explained");
    }

    /// 2026-12-04 13:37:59: after the wipe, three recruits at the stage coach.
    #[test]
    fn recruits_upgrades_trinkets() {
        let Some(gd) = gamedata::locate().and_then(|r| GameData::load(&r).ok()) else { return };
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/recruit_time");
        let mut saves: HashMap<String, Value> = HashMap::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            saves.insert(n, crate::dson::decode(&std::fs::read(e.path()).unwrap()).unwrap());
        }
        let st = crate::model::build(&|f| saves.get(f), Some(&gd));
        let a = st.town_advice.expect("in town");
        eprintln!("영웅 {:?}", st.heroes.iter().map(|h| format!("{} {} Lv{}", h.name, h.class.name, h.level)).collect::<Vec<_>>());
        for r in &a.recruits {
            eprintln!("영입 {} {} {:.0}점 {} {:?} {:?}", if r.recommend { "★" } else { " " }, r.name, r.score, r.class_name, r.quirks, r.reasons);
        }
        for t in a.todos.iter().filter(|t| t.kind == "upgrade") {
            eprintln!("강화 {} — {} ({})", t.text, t.detail, t.cost);
        }
        for m in &a.trinket_moves {
            eprintln!("장신구 {} [{}] {:?} -> {:?} : {}", m.trinket, m.rarity, m.from, m.to, m.effects);
        }
        eprintln!("notes {:?}", a.notes);
        assert_eq!(a.recruits.len(), 3);
        assert!(a.recruits.iter().any(|r| r.recommend), "6 alive heroes with free slots -> recruit");
        assert!(a.notes.iter().any(|n| n.contains("명단")));

        // Pretend blacksmith weapon/armour tier "a" and guild skill tier "a" were bought:
        // level-1 heroes can now take weapon/armour rank 2 and skill level 2.
        let mut saves2 = saves.clone();
        let purchases = saves2.get_mut("persist.upgrades.json").unwrap()["base_root"]["purchases"].as_object_mut().unwrap();
        for (k, tree) in [("900", "blacksmith.weapon"), ("901", "blacksmith.armour"), ("902", "guild.skill_levels")] {
            purchases.insert(
                k.into(),
                serde_json::json!({"instance_number": 0, "tree_id": crate::dson::name_hash(tree), "requirement_code": "a", "is_purchased": true}),
            );
        }
        let st2 = crate::model::build(&|f| saves2.get(f), Some(&gd));
        let ups: Vec<_> = st2.town_advice.unwrap().todos.into_iter().filter(|t| t.kind == "upgrade").collect();
        for t in &ups {
            eprintln!("강화(가정) {} — {} ({})", t.text, t.detail, t.cost);
        }
        assert!(ups.iter().any(|t| t.text.contains("강화 1→2단계")), "equipment tier 2 offered: {ups:?}");
        assert!(ups.iter().any(|t| t.text.contains("스킬 강화")), "{ups:?}");
        assert!(ups.iter().all(|t| t.cost > 0));
    }

    /// Same campaign, next week: every building slot freed.
    /// Quirk rules from the building data: 레이널드 (god_fearing) may only pray,
    /// 크로크 (enlightened) may only meditate.
    #[test]
    fn town_next_week_stress_rules() {
        let Some(gd) = gamedata::locate().and_then(|r| GameData::load(&r).ok()) else { return };
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/town1");
        let mut saves: HashMap<String, Value> = HashMap::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            saves.insert(n, crate::dson::decode(&std::fs::read(e.path()).unwrap()).unwrap());
        }
        fn clear(v: &mut Value) {
            match v {
                Value::Object(m) => {
                    if m.contains_key("visitsRemaining") {
                        m.insert("hero".into(), Value::from(0));
                    }
                    for x in m.values_mut() {
                        clear(x);
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(clear),
                _ => {}
            }
        }
        clear(saves.get_mut("persist.town.json").unwrap());
        let st = crate::model::build(&|f| saves.get(f), Some(&gd));
        let a = st.town_advice.unwrap();
        let e = a.expedition.as_ref().unwrap();
        eprintln!("퀘스트 {} / 파티 {:?}", e.quest_label, e.party.iter().map(|p| format!("{}열 {}", p.rank, p.name)).collect::<Vec<_>>());
        for t in &a.todos {
            eprintln!("[{}] {} — {} (비용 {}, {})", t.priority, t.text, t.detail, t.cost, if t.affordable { "가능" } else { "골드 부족" });
        }
        assert_eq!(e.party.len(), 4, "7 free heroes -> full party");
        let todo = |name: &str| a.todos.iter().find(|t| t.text.starts_with(name) && t.kind == "stress");
        if let Some(t) = todo("레이널드") {
            assert!(t.text.contains("기도"), "{}", t.text);
        }
        if let Some(t) = todo("크로크") {
            assert!(t.text.contains("명상"), "{}", t.text);
        }
        assert!(a.todos.iter().any(|t| t.kind == "stress"), "stressed heroes outside the party get relief");
    }
}

pub fn quirk_harm_pub(id: &str, gd: &GameData) -> f64 {
    quirk_harm(id, gd)
}

pub fn level_pub<'a>(list: &'a Value, default_tree: &str, bought: &HashSet<(String, String)>) -> Option<&'a Value> {
    level(list, default_tree, bought)
}

/// How harmful a negative quirk is: 3 per always-on combat penalty, 1 per
/// conditional one; behaviour-only quirks (curio/activity) count as 1.
fn quirk_harm(id: &str, gd: &GameData) -> f64 {
    let Some(q) = gd.quirks.get(id) else { return 0.0 };
    if q.buffs.is_empty() {
        return 1.0;
    }
    q.buffs
        .iter()
        .filter_map(|b| gd.buffs.get(b))
        .map(|b| {
            let combat = matches!(b.stat_type.as_str(), "combat_stat_add" | "combat_stat_multiply" | "resistance" | "stress_dmg_received_percent");
            match (combat, b.rule_type.as_str()) {
                (true, "always") => 3.0,
                (true, _) => 1.0,
                _ => 0.5,
            }
        })
        .sum()
}

/// Shopping list for a quest: base food/torches by length plus dungeon items
/// weighted by how many curio types there accept them; free class items deducted.
fn supplies(dungeon: &str, length: i64, party: &[&Hero], gd: &GameData) -> (Vec<SupplyLine>, i64) {
    let li = length.clamp(1, 3) as usize;
    let td = &gd.town;
    let food_table = [0, 8, 14, 22];
    let torch_table = [0, 8, 12, 16];
    let min_food = td.min_food.get(li).copied().unwrap_or(0);
    let mut want: Vec<(String, String, i64, String)> = vec![
        ("provision".into(), "".into(), food_table[li].max(min_food), format!("{} 원정 기준 식량", ["", "짧은", "중간", "긴"][li])),
        ("supply".into(), "torch".into(), torch_table[li], "횃불 밝기 유지".into()),
        ("supply".into(), "shovel".into(), [0, 1, 2, 3][li], "장애물 제거".into()),
    ];
    let mult = [0.0, 0.25, 0.4, 0.6][li];
    for item in ["holy_water", "antivenom", "bandage", "medicinal_herbs", "skeleton_key"] {
        let n_here = td.curio_items.get(dungeon).and_then(|m| m.get(item)).copied().unwrap_or(0);
        let n_all = td.curio_items.get("all").and_then(|m| m.get(item)).copied().unwrap_or(0);
        let amount = ((n_here as f64 + n_all as f64 * 0.5) * mult).ceil() as i64;
        if amount > 0 {
            want.push(("supply".into(), item.into(), amount, format!("이 던전의 호기심 물체 {}종에 사용", n_here + n_all)));
        }
    }
    // Free items handed out at embark
    let mut free: HashMap<String, i64> = HashMap::new();
    for h in party {
        for (k, id, n) in td.class_items.get(&h.class.id).into_iter().flatten() {
            *free.entry(format!("{k}:{id}")).or_default() += n;
        }
    }
    for (k, id, n) in td.length_items.get(li).into_iter().flatten() {
        *free.entry(format!("{k}:{id}")).or_default() += n;
    }
    let mut lines = Vec::new();
    let mut total = 0;
    for (kind, id, amount, reason) in want {
        let key = format!("{kind}:{id}");
        let got = free.get(&key).copied().unwrap_or(0);
        let buy = (amount - got).max(0);
        if buy == 0 {
            continue;
        }
        let price = td.supplies.get(&key).map(|p| p.0).unwrap_or(0.0) as i64;
        let cost = price * buy;
        total += cost;
        lines.push(SupplyLine {
            id: id.clone(),
            name: gd.item_name(&kind, &id).unwrap_or_else(|| if id.is_empty() { kind.clone() } else { id.clone() }),
            amount: buy,
            cost,
            reason: if got > 0 { format!("{reason} (무료 지급 {got}개 제외)") } else { reason },
        });
    }
    (lines, total)
}
