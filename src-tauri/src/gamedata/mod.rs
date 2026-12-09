//! Static game data (DD1 install folder): hero classes, quirks, trinkets, buffs,
//! localized strings and the hash reverse table.

pub mod brains;
pub mod curios;
mod darkest;
pub mod defs;
pub mod effects;
pub mod heroes;
pub mod monsters;
pub mod names;
pub mod strings;
pub mod town;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;

use defs::{Buff, Quirk, Trinket};
use heroes::HeroClass;
use names::NameTable;
use strings::{Arg, Strings, clean, printf};

pub const LANGUAGE: &str = "koreana";
pub const FALLBACK_LANGUAGE: &str = "english";

pub struct GameData {
    pub root: PathBuf,
    pub strings: Strings,
    pub heroes: HashMap<String, HeroClass>,
    pub quirks: HashMap<String, Quirk>,
    pub trinkets: HashMap<String, Trinket>,
    pub buffs: HashMap<String, Buff>,
    pub monsters: HashMap<String, monsters::Monster>,
    pub effects: HashMap<String, effects::EffectDef>,
    pub brains: HashMap<String, brains::Brain>,
    pub town: town::TownData,
    pub curios: curios::CurioData,
    pub names: NameTable,
    pub resolve_thresholds: Vec<u32>,
    pub rules: defs::Rules,
    pub warnings: Vec<String>,
    pub load_ms: u128,
}

/// Summary sent to the UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GameDataInfo {
    pub root: String,
    pub hero_classes: usize,
    pub quirks: usize,
    pub trinkets: usize,
    pub buffs: usize,
    pub monsters: usize,
    pub strings: usize,
    pub names: usize,
    pub warnings: Vec<String>,
    pub load_ms: u128,
}

pub fn is_game_dir(p: &Path) -> bool {
    p.join("heroes").is_dir() && p.join("localization").is_dir() && p.join("shared").is_dir()
}

/// Finds `<library>/steamapps/common/DarkestDungeon` in any Steam library.
pub fn locate() -> Option<PathBuf> {
    crate::settings::steam_libraries()
        .into_iter()
        .map(|l| l.join("steamapps").join("common").join("DarkestDungeon"))
        .find(|p| is_game_dir(p))
}

impl GameData {
    pub fn load(root: &Path) -> Result<Self, String> {
        if !is_game_dir(root) {
            return Err(format!(
                "{}: 다키스트 던전 설치 폴더가 아닙니다 (heroes/localization/shared 폴더 없음)",
                root.display()
            ));
        }
        let t0 = Instant::now();
        let mut warnings = Vec::new();
        let strings = Strings::load(&root.join("localization"), LANGUAGE, FALLBACK_LANGUAGE)?;
        let heroes = heroes::load(&root.join("heroes"), &mut warnings);
        let quirks = defs::load_quirks(root, &mut warnings);
        let trinkets = defs::load_trinkets(root, &mut warnings);
        let buffs = defs::load_buffs(root, &mut warnings);
        let resolve_thresholds = defs::load_resolve_thresholds(root, &mut warnings);
        let rules = defs::load_rules(root, &mut warnings);
        let monsters = monsters::load(&root.join("monsters"));
        if monsters.is_empty() {
            warnings.push("몬스터 정의를 읽지 못했습니다".into());
        }
        let brains = brains::load(&root.join("raid/ai"));
        let town = town::load(root, &mut warnings);
        let curios = curios::load(root);
        if curios.curios.is_empty() {
            warnings.push("호기심 물체 정의를 읽지 못했습니다".into());
        }
        let effects = effects::load(&root.join("effects"));
        if effects.is_empty() {
            warnings.push("스킬 효과 정의를 읽지 못했습니다".into());
        }

        let extra = heroes
            .keys()
            .cloned()
            .chain(quirks.keys().cloned())
            .chain(trinkets.keys().cloned())
            .chain(buffs.keys().cloned())
            .collect::<Vec<_>>();
        let names = NameTable::build(root, extra);

        Ok(GameData {
            root: root.to_path_buf(),
            strings,
            heroes,
            quirks,
            trinkets,
            buffs,
            monsters,
            effects,
            brains,
            town,
            curios,
            names,
            resolve_thresholds,
            rules,
            warnings,
            load_ms: t0.elapsed().as_millis(),
        })
    }

    pub fn info(&self) -> GameDataInfo {
        GameDataInfo {
            root: self.root.to_string_lossy().into_owned(),
            hero_classes: self.heroes.len(),
            quirks: self.quirks.len(),
            trinkets: self.trinkets.len(),
            buffs: self.buffs.len(),
            monsters: self.monsters.len(),
            strings: self.strings.len(),
            names: self.names.len(),
            warnings: self.warnings.clone(),
            load_ms: self.load_ms,
        }
    }

    /// Localized, markup-free string for `key`.
    pub fn text(&self, key: &str) -> Option<String> {
        self.strings.get(key).map(clean)
    }

    pub fn class_name(&self, class: &str) -> Option<String> {
        self.text(&format!("hero_class_name_{class}"))
    }
    pub fn quirk_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_quirk_name_{id}"))
    }
    pub fn quirk_description(&self, id: &str) -> Option<String> {
        self.text(&format!("str_quirk_description_{id}"))
    }
    pub fn trinket_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_inventory_title_trinket{id}"))
    }
    pub fn trinket_rarity_name(&self, rarity: &str) -> Option<String> {
        self.text(&format!("trinket_rarity_{rarity}"))
    }
    pub fn combat_skill_name(&self, class: &str, skill: &str) -> Option<String> {
        self.text(&format!("combat_skill_name_{class}_{skill}"))
    }
    pub fn camping_skill_name(&self, skill: &str) -> Option<String> {
        self.text(&format!("camping_skill_name_{skill}"))
    }
    pub fn affliction_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_affliction_name_{id}"))
    }
    pub fn virtue_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_virtue_name_{id}"))
            .or_else(|| self.text(&format!("str_affliction_name_{id}")))
    }
    pub fn building_name(&self, id: &str) -> Option<String> {
        self.text(&format!("town_name_{id}"))
    }
    pub fn dungeon_name(&self, id: &str) -> Option<String> {
        self.text(&format!("dungeon_name_{id}"))
    }
    pub fn currency_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_inventory_title_heirloom{id}"))
            .or_else(|| self.text(&format!("str_inventory_title_{id}")))
    }
    /// Inventory item: `("supply", "torch")` -> "횃불", `("provision", "")` -> "음식".
    pub fn item_name(&self, kind: &str, id: &str) -> Option<String> {
        self.text(&format!("str_inventory_title_{kind}{id}"))
            .or_else(|| self.text(&format!("str_inventory_title_{kind}")))
    }
    pub fn monster_skill_name(&self, id: &str) -> Option<String> {
        self.text(&format!("str_monster_skill_{id}"))
    }
    pub fn enemy_type_name(&self, t: &str) -> Option<String> {
        self.text(&format!("enemy_type_name_{t}"))
            .or_else(|| self.text(&format!("buff_rule_data_tooltip_{t}")))
    }
    pub fn monster_name(&self, class: &str) -> Option<String> {
        self.text(&format!("str_monstername_{class}"))
    }
    /// e.g. ("cleanse", 1, "crypts", "battle_all_rooms") -> "전투"
    pub fn quest_name(&self, kind: &str, length: i64, dungeon: &str, goal: &str) -> Option<String> {
        self.text(&format!("town_quest_name_{kind}+{length}+{dungeon}+{goal}"))
    }
    pub fn quest_length_name(&self, length: i64) -> Option<String> {
        self.text(&format!("town_quest_length_{length}"))
    }
    pub fn difficulty_name(&self, difficulty: i64) -> Option<String> {
        self.text(&format!("town_quest_difficulty_{difficulty}"))
    }

    /// `crusader_weapon_0` -> "낡은 장검"
    pub fn equipment_name(&self, id: &str) -> Option<String> {
        self.text(id)
    }
    /// Resistance label ("기절 저항") derived from its buff tooltip.
    pub fn resistance_name(&self, id: &str) -> Option<String> {
        let t = self.text(&format!("buff_stat_tooltip_resistance_{id}"))?;
        let cut = t.find('%').unwrap_or(t.len());
        Some(t[..cut].trim().to_string())
    }

    /// Human-readable text for a buff, e.g. "최대 체력 +10%" or
    /// "피해 +10% (횃불이 26보다 낮을 때)". Falls back to the raw stat id.
    pub fn describe_buff(&self, id: &str) -> String {
        match self.buffs.get(id) {
            Some(b) => self.describe(b),
            None => id.to_string(),
        }
    }

    /// Same as [`describe_buff`] for a buff that isn't in the library
    /// (e.g. decoded from a hero's runtime `buff_group`).
    pub fn describe(&self, b: &Buff) -> String {
        let mut keys = Vec::with_capacity(2);
        if !b.stat_sub_type.is_empty() {
            keys.push(format!("buff_stat_tooltip_{}_{}", b.stat_type, b.stat_sub_type));
        }
        keys.push(format!("buff_stat_tooltip_{}", b.stat_type));
        let stat = match keys.iter().find_map(|k| self.text(k)) {
            Some(fmt) => printf(&fmt, &[Arg::Num(scale(b.amount))]),
            None => {
                let sub = if b.stat_sub_type.is_empty() { String::new() } else { format!(".{}", b.stat_sub_type) };
                format!("{}{} {:+}", b.stat_type, sub, b.amount)
            }
        };

        if b.rule_type.is_empty() || b.rule_type == "always" {
            return stat;
        }
        let rule_key = if b.is_false_rule {
            format!("buff_rule_tooltip_{}_false", b.rule_type)
        } else {
            format!("buff_rule_tooltip_{}", b.rule_type)
        };
        match self.text(&rule_key) {
            Some(fmt) => {
                let data_str = if b.rule_data.string.is_empty() {
                    String::new()
                } else {
                    self.text(&format!("buff_rule_data_tooltip_{}", b.rule_data.string))
                        .or_else(|| self.dungeon_name(&b.rule_data.string))
                        .unwrap_or_else(|| b.rule_data.string.clone())
                };
                let num = if b.rule_type.contains("rank") {
                    b.rule_data.float + 1.0 // ranks are 0-based in data, 1-based in UI
                } else {
                    scale(b.rule_data.float)
                };
                let mut args = vec![Arg::Str(stat)];
                if fmt.matches("%s").count() >= 2 {
                    args.push(Arg::Str(data_str));
                }
                args.push(Arg::Num(num));
                printf(&fmt, &args)
            }
            None => format!("{stat} [{}]", b.rule_type),
        }
    }
}

/// Buff amounts are fractions for percentages (0.1 = 10%) and whole numbers
/// for flat stats (speed 1). Accuracy/dodge also use fractions (0.1 = +10).
fn scale(v: f64) -> f64 {
    if v.fract() != 0.0 { v * 100.0 } else { v }
}
