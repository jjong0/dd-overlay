//! Normalized, display-ready game state built from the decoded saves + game data.

pub mod curio;
pub mod estate;
pub mod raid;
pub mod roster;
pub mod summary;

#[cfg(test)]
mod tests;

use serde::Serialize;
use serde_json::Value;

use crate::gamedata::GameData;

pub use estate::Estate;
pub use roster::Hero;

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    pub estate: Option<Estate>,
    pub heroes: Vec<Hero>,
    /// Present only during an expedition.
    pub raid: Option<raid::Raid>,
    /// One-move combat calculator, present only during a battle.
    pub combat: Option<crate::sim::combat::CombatView>,
    /// What to do in town (only while not on an expedition).
    pub town_advice: Option<crate::town::TownAdvice>,
    /// False when the install folder isn't loaded: names fall back to raw ids.
    pub gamedata_loaded: bool,
    /// Roster ids of heroes that died (the game keeps them in the roster save)
    pub fallen: Vec<String>,
    pub warnings: Vec<String>,
    pub updated_at: String,
}

/// `save(name)` returns the decoded JSON of a save file (`persist.roster.json`).
pub fn build<'a>(save: &dyn Fn(&str) -> Option<&'a Value>, gd: Option<&GameData>) -> GameState {
    let mut warnings = Vec::new();
    let root = |file: &str| save(file).map(|v| &v["base_root"]);

    let mut heroes = match root("persist.roster.json") {
        Some(r) => roster::build(r, gd, &mut warnings),
        None => Vec::new(),
    };
    let estate = estate::build(root("persist.estate.json"), root("persist.game.json"), heroes.len(), gd);

    // The raid file can linger after returning to town; trust the game's inraid flag.
    let in_raid = estate.as_ref().is_some_and(|e| e.in_raid);
    let raid = match (in_raid, root("persist.raid.json")) {
        (true, Some(r)) => Some(raid::build(r, root("persist.map.json"), gd)),
        _ => None,
    };

    // Final stats: party members use the raid situation, everyone else town rules.
    if let Some(gd) = gd {
        for h in heroes.iter_mut() {
            let ctx = match &raid {
                Some(r) => match r.party.iter().position(|id| *id == h.id) {
                    Some(pos) => crate::sim::Context {
                        in_raid: true,
                        torch: Some(r.torch),
                        rank: Some(pos + 1),
                        dungeon: Some(r.dungeon.id.clone()),
                        in_corridor: r.map.as_ref().map(|m| !m.location_is_room),
                        target: None,
                    },
                    None => crate::sim::Context::default(),
                },
                None => crate::sim::Context::default(),
            };
            h.final_stats = Some(crate::sim::compute(h, gd, &ctx));
        }
    }

    let mut state = GameState {
        estate,
        heroes,
        raid,
        combat: None,
        town_advice: None,
        gamedata_loaded: gd.is_some(),
        fallen: root("persist.roster.json").map(roster::dead_ids).unwrap_or_default(),
        warnings,
        updated_at: chrono::Local::now().format("%H:%M:%S").to_string(),
    };
    if let (Some(gd), Some(r)) = (gd, state.raid.as_ref()) {
        state.combat = crate::sim::combat::compute(&state, r, gd);
    }
    if let (Some(gd), Some(e), false) = (gd, state.estate.as_ref(), in_raid) {
        state.town_advice = Some(crate::town::advise(save, &state.heroes, e, gd));
    }
    state
}

/// A game id with its localized name (or the id itself when unknown).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Named {
    pub id: String,
    pub name: String,
}

impl Named {
    pub fn new(id: &str, name: Option<String>) -> Self {
        Named { id: id.to_string(), name: name.unwrap_or_else(|| id.to_string()) }
    }
}

// --- small JSON accessors -------------------------------------------------

pub(crate) fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
pub(crate) fn f(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}
pub(crate) fn i(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(Value::as_i64).unwrap_or(0)
}
pub(crate) fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}
/// Iterates an object's entries, skipping duplicate-key copies (`key#2`).
pub(crate) fn entries(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v.as_object().into_iter().flatten().filter(|(k, _)| !k.contains('#'))
}
