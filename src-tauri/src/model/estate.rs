//! Estate summary from `persist.estate.json` + `persist.game.json`.

use serde::Serialize;
use serde_json::Value;

use super::{Named, b, entries, i, s};
use crate::gamedata::GameData;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Currency {
    pub id: String,
    pub name: String,
    pub amount: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Estate {
    pub name: String,
    pub game_mode: String,
    pub in_raid: bool,
    pub raid_dungeon: Option<Named>,
    /// gold, bust, portrait, deed, crest …
    pub wallet: Vec<Currency>,
    pub roster_count: usize,
    pub save_time: String,
}

pub fn build(estate: Option<&Value>, game: Option<&Value>, roster_count: usize, gd: Option<&GameData>) -> Option<Estate> {
    if estate.is_none() && game.is_none() {
        return None;
    }
    let null = Value::Null;
    let e = estate.unwrap_or(&null);
    let g = game.unwrap_or(&null);

    let wallet = entries(&e["wallet"])
        .map(|(_, c)| {
            let id = s(c, "type");
            Currency {
                id: id.to_string(),
                name: gd.and_then(|gd| gd.currency_name(id)).unwrap_or_else(|| default_currency_name(id)),
                amount: i(c, "amount"),
            }
        })
        .collect();

    let raid = s(g, "raiddungeon");
    let in_raid = b(g, "inraid");
    Some(Estate {
        name: s(g, "estatename").to_string(),
        game_mode: s(g, "game_mode").to_string(),
        in_raid,
        raid_dungeon: (in_raid && !raid.is_empty() && raid != "none")
            .then(|| Named::new(raid, gd.and_then(|gd| gd.dungeon_name(raid)))),
        wallet,
        roster_count,
        save_time: s(g, "date_time").to_string(),
    })
}

fn default_currency_name(id: &str) -> String {
    match id {
        "gold" => "금화",
        "bust" => "흉상",
        "portrait" => "초상화",
        "deed" => "증서",
        "crest" => "문장",
        "blueprint" => "설계도",
        "memory" => "기억",
        _ => id,
    }
    .to_string()
}
