//! Monster AI from `raid/ai/*.monster_brains.json`: weighted skill choice and
//! target preferences ("marked_target" ×2 etc.).

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct TargetDesire {
    /// "random_target", "marked_target", "health_target", "stunned_target", "stress_target" …
    pub kind: String,
    pub weight: f64,
    /// Only for this skill ("" = all skills)
    pub skill: String,
}

#[derive(Debug, Clone, Default)]
pub struct Brain {
    /// Skill id -> selection weight (`specific_skill` desires)
    pub skill_weights: HashMap<String, f64>,
    pub targets: Vec<TargetDesire>,
}

pub fn load(dir: &Path) -> HashMap<String, Brain> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for f in rd.flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().ends_with(".monster_brains.json")) {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else { continue };
        for b in v["monster_brains"].as_array().into_iter().flatten() {
            let Some(id) = b["id"].as_str() else { continue };
            let mut brain = Brain::default();
            for d in b["skill_selection_desires"].as_array().into_iter().flatten() {
                if d["type"] == "specific_skill" {
                    if let Some(sid) = d["data"]["combat_skill_id"].as_str() {
                        *brain.skill_weights.entry(sid.to_string()).or_default() += d["data"]["base_chance"].as_f64().unwrap_or(1.0);
                    }
                }
            }
            for d in b["target_selection_desires"].as_array().into_iter().flatten() {
                if d["data"]["is_enemy_target_desire"].as_bool() == Some(false) {
                    continue;
                }
                brain.targets.push(TargetDesire {
                    kind: d["type"].as_str().unwrap_or("").to_string(),
                    weight: d["data"]["base_chance"].as_f64().unwrap_or(1.0),
                    skill: d["data"]["specific_combat_skill_id"].as_str().unwrap_or("").to_string(),
                });
            }
            out.insert(id.to_string(), brain);
        }
    }
    out
}
