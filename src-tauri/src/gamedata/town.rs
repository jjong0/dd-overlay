//! Town data: building activities (abbey/tavern/sanitarium), upgrade tree ids,
//! supply prices, provision rules and which curios accept which items per region.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use super::darkest;
use crate::dson::name_hash;

#[derive(Debug, Default)]
pub struct TownData {
    /// Building id -> `<id>.building.json` contents
    pub buildings: HashMap<String, Value>,
    /// Hash of an upgrade tree id -> id ("abbey.meditation")
    pub upgrade_trees: HashMap<i32, String>,
    /// Dungeon id ("crypts", "all" …) -> item id -> number of curio types accepting it
    pub curio_items: HashMap<String, HashMap<String, u32>>,
    /// "supply:torch" / "provision:" -> (price, stack limit)
    pub supplies: HashMap<String, (f64, i64)>,
    /// Minimum food the game warns about, by quest length index
    pub min_food: Vec<i64>,
    /// Hero class -> free items given at embark
    pub class_items: HashMap<String, Vec<(String, String, i64)>>,
    /// Quest length -> free items given at embark (firewood …)
    pub length_items: Vec<Vec<(String, String, i64)>>,
    /// Hero upgrade trees ("crusader.weapon", "crusader.smite" …)
    pub hero_trees: HashMap<String, Vec<UpgradeReq>>,
    /// blacksmith / guild / stage_coach building json
    pub other_buildings: HashMap<String, Value>,
}

/// One step of an upgrade tree.
#[derive(Debug, Clone)]
pub struct UpgradeReq {
    pub code: String,
    pub gold: i64,
    /// (tree id, requirement code) that must be purchased first
    pub prereqs: Vec<(String, String)>,
    pub resolve_level: i64,
}

fn items(v: &Value) -> Vec<(String, String, i64)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let amount = i["amount"].as_i64()?;
            (amount > 0).then(|| (i["type"].as_str().unwrap_or("").to_string(), i["id"].as_str().unwrap_or("").to_string(), amount))
        })
        .collect()
}

fn read_json(p: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

pub fn load(root: &Path, warnings: &mut Vec<String>) -> TownData {
    let mut t = TownData::default();

    for b in ["abbey", "tavern", "sanitarium"] {
        match read_json(&root.join(format!("campaign/town/buildings/{b}/{b}.building.json"))) {
            Some(v) => {
                t.buildings.insert(b.to_string(), v);
            }
            None => warnings.push(format!("{b}.building.json을 읽지 못했습니다")),
        }
    }

    for b in ["blacksmith", "guild", "stage_coach"] {
        if let Some(v) = read_json(&root.join(format!("campaign/town/buildings/{b}/{b}.building.json"))) {
            t.other_buildings.insert(b.to_string(), v);
        }
    }
    if let Ok(rd) = std::fs::read_dir(root.join("upgrades/heroes")) {
        for f in rd.flatten() {
            let Some(v) = read_json(&f.path()) else { continue };
            for tree in v["trees"].as_array().into_iter().flatten() {
                let Some(id) = tree["id"].as_str() else { continue };
                let reqs = tree["requirements"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| UpgradeReq {
                        code: r["code"].as_str().unwrap_or("").to_string(),
                        gold: r["currency_cost"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|c| c["type"] == "gold")
                            .filter_map(|c| c["amount"].as_i64())
                            .sum(),
                        prereqs: r["prerequisite_requirements"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|p| Some((p["tree_id"].as_str()?.to_string(), p["requirement_code"].as_str()?.to_string())))
                            .collect(),
                        resolve_level: r["prerequisite_resolve_level"].as_i64().unwrap_or(0),
                    })
                    .collect();
                t.hero_trees.insert(id.to_string(), reqs);
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir(root.join("upgrades/building")) {
        for f in rd.flatten() {
            if let Some(v) = read_json(&f.path()) {
                for tree in v["trees"].as_array().into_iter().flatten() {
                    if let Some(id) = tree["id"].as_str() {
                        t.upgrade_trees.insert(name_hash(id), id.to_string());
                    }
                }
            }
        }
    }

    if let Ok(text) = std::fs::read_to_string(root.join("inventory/base.supply.inventory.items.darkest")) {
        for r in darkest::parse(&text).into_iter().filter(|r| r.key == "inventory_item") {
            let key = format!("{}:{}", r.str("type").unwrap_or(""), r.str("id").unwrap_or(""));
            t.supplies.insert(key, (r.num("purchase_gold_value", 0).unwrap_or(0.0), r.num("base_stack_limit", 0).unwrap_or(99.0) as i64));
        }
    }

    if let Some(p) = read_json(&root.join("campaign/provision/provision.json")) {
        t.min_food = p["confirm_datas"].as_array().into_iter().flatten().map(|c| c["minimum_food"].as_i64().unwrap_or(0)).collect();
        t.length_items = p["raid_starting_length_inventory_item_lists"].as_array().into_iter().flatten().map(items).collect();
        for c in p["raid_starting_hero_class_item_lists"].as_array().into_iter().flatten() {
            if let Some(class) = c["hero_class"].as_str() {
                t.class_items.insert(class.to_string(), items(&c["item_lists"]));
            }
        }
    }

    if let Ok(text) = std::fs::read_to_string(root.join("curios/curio_type_library.csv")) {
        t.curio_items = parse_curios(&text);
    }
    t
}

/// The curio library is a spreadsheet export: a block per curio with
/// "REGION FOUND" (region on the next line) and "Item Interactions" rows
/// whose 5th column is the item id.
fn parse_curios(text: &str) -> HashMap<String, HashMap<String, u32>> {
    let mut out: HashMap<String, HashMap<String, u32>> = HashMap::new();
    let lines: Vec<Vec<&str>> = text.lines().map(|l| l.split(',').collect()).collect();
    fn col<'a>(row: &[&'a str], i: usize) -> &'a str {
        row.get(i).map(|s| s.trim()).unwrap_or("")
    }
    let mut region = String::new();
    let mut in_items = false;
    let mut seen: Vec<String> = Vec::new();
    let flush = |region: &str, seen: &mut Vec<String>, out: &mut HashMap<String, HashMap<String, u32>>| {
        if !region.is_empty() {
            for item in seen.drain(..) {
                *out.entry(region.to_string()).or_default().entry(item).or_default() += 1;
            }
        }
        seen.clear();
    };
    for (i, row) in lines.iter().enumerate() {
        if !col(row, 1).is_empty() && col(row, 1).chars().all(|c| c.is_ascii_digit()) {
            // new curio block
            flush(&region, &mut seen, &mut out);
            region.clear();
            in_items = false;
        }
        match col(row, 2) {
            "REGION FOUND" => {
                region = lines.get(i + 1).map(|r| region_id(col(r, 2))).unwrap_or_default();
                continue;
            }
            "Item Interactions" => {
                in_items = true;
                continue;
            }
            "ID STRING" => in_items = false,
            _ => {}
        }
        if in_items {
            let item = col(row, 4);
            if !item.is_empty() && item != "ITEM" && !seen.iter().any(|s| s == item) {
                seen.push(item.to_string());
            }
        }
    }
    flush(&region, &mut seen, &mut out);
    out
}

fn region_id(s: &str) -> String {
    match s.to_ascii_lowercase().as_str() {
        "ruins" => "crypts",
        "weald" => "weald",
        "warrens" => "warrens",
        "cove" => "cove",
        "darkest dungeon" => "darkestdungeon",
        "all" => "all",
        other => return other.to_string(),
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curio_blocks() {
        let csv = ",1,Unlocked Strongbox,,Good\n,,ID STRING,,RESULT TYPES\n,,x,,Nothing\n,,REGION FOUND,,Loot\n,,Ruins,,Quirk\n,,Item Interactions,,ITEM,RESULT TYPE\n,,,,holy_water,Purge\n,,,,shovel,Loot\n,2,B,,Bad\n,,REGION FOUND,,Loot\n,,ALL,,Q\n,,Item Interactions,,ITEM\n,,,,skeleton_key,Loot\n";
        let m = parse_curios(csv);
        assert_eq!(m["crypts"]["holy_water"], 1);
        assert_eq!(m["crypts"]["shovel"], 1);
        assert_eq!(m["all"]["skeleton_key"], 1);
    }
}
