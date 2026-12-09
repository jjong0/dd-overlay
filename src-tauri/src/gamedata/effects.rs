//! Skill effect library from `effects/*.effects.darkest`:
//!
//! ```text
//! effect: .name "Stun 1" .target "target" .chance 100% .stun 1 .on_hit true .on_miss false
//! effect: .name "Unholy Killer 1" .target "performer" .monsterType "unholy" .combat_stat_buff 1 .damage_low_multiply 15% …
//! ```

use std::collections::HashMap;
use std::path::Path;

use super::darkest::{self, Record};

#[derive(Debug, Clone)]
pub struct EffectDef {
    pub name: String,
    rec: Record,
}

/// What a target-side effect does, for chance calculations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    Stun,
    Bleed,
    Blight,
    Move,
    Debuff,
    Mark,
    Stress,
    Other,
}

impl EffectKind {
    /// Resistance id the target rolls against (None = cannot be resisted).
    pub fn resistance(self) -> Option<&'static str> {
        match self {
            EffectKind::Stun => Some("stun"),
            EffectKind::Bleed => Some("bleed"),
            EffectKind::Blight => Some("poison"),
            EffectKind::Move => Some("move"),
            EffectKind::Debuff => Some("debuff"),
            _ => None,
        }
    }
    /// Hero buff stat that raises the chance to apply it.
    pub fn chance_stat(self) -> Option<&'static str> {
        match self {
            EffectKind::Stun => Some("stun_chance"),
            EffectKind::Bleed => Some("bleed_chance"),
            EffectKind::Blight => Some("poison_chance"),
            EffectKind::Move => Some("move_chance"),
            EffectKind::Debuff => Some("debuff_chance"),
            _ => None,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            EffectKind::Stun => "기절",
            EffectKind::Bleed => "출혈",
            EffectKind::Blight => "중독",
            EffectKind::Move => "이동",
            EffectKind::Debuff => "약화",
            EffectKind::Mark => "표식",
            EffectKind::Stress => "스트레스",
            EffectKind::Other => "기타",
        }
    }
}

/// Stat fields of `.combat_stat_buff` effects -> (buff stat_type, sub type).
pub const STAT_FIELDS: &[(&str, &str, &str)] = &[
    ("damage_low_multiply", "combat_stat_multiply", "damage_low"),
    ("damage_high_multiply", "combat_stat_multiply", "damage_high"),
    ("attack_rating_add", "combat_stat_add", "attack_rating"),
    ("crit_chance_add", "combat_stat_add", "crit_chance"),
    ("defense_rating_add", "combat_stat_add", "defense_rating"),
    ("protection_rating_add", "combat_stat_add", "protection_rating"),
    ("speed_rating_add", "combat_stat_add", "speed_rating"),
];

impl EffectDef {
    pub fn target(&self) -> &str {
        self.rec.str("target").unwrap_or("target")
    }
    pub fn is_performer(&self) -> bool {
        self.target().starts_with("performer")
    }
    /// Base application chance (1.0 = 100%; can exceed 1).
    pub fn chance(&self) -> f64 {
        self.rec.num("chance", 0).unwrap_or(1.0)
    }
    pub fn on_hit(&self) -> bool {
        self.rec.str("on_hit").is_none_or(|v| v.eq_ignore_ascii_case("true"))
    }
    pub fn num(&self, field: &str) -> Option<f64> {
        self.rec.num(field, 0)
    }
    pub fn str(&self, field: &str) -> Option<&str> {
        self.rec.str(field)
    }
    pub fn has(&self, field: &str) -> bool {
        self.rec.get(field).is_some()
    }

    pub fn kind(&self) -> EffectKind {
        if self.has("stun") {
            EffectKind::Stun
        } else if self.has("dotBleed") {
            EffectKind::Bleed
        } else if self.has("dotPoison") {
            EffectKind::Blight
        } else if self.has("push") || self.has("pull") {
            EffectKind::Move
        } else if self.has("tag") && !self.has("combat_stat_buff") {
            EffectKind::Mark
        } else if self.has("stress") {
            EffectKind::Stress
        } else if !self.is_performer() && (self.has("buff_ids") || self.has("combat_stat_buff")) {
            EffectKind::Debuff
        } else {
            EffectKind::Other
        }
    }

    /// Stat changes of a `.combat_stat_buff` effect as (stat_type, sub, amount fraction).
    pub fn stat_changes(&self) -> Vec<(&'static str, &'static str, f64)> {
        if !self.has("combat_stat_buff") {
            return Vec::new();
        }
        STAT_FIELDS
            .iter()
            .filter_map(|(field, st, sub)| self.num(field).map(|v| (*st, *sub, v)))
            .collect()
    }
}

pub fn load(dir: &Path) -> HashMap<String, EffectDef> {
    let mut out = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    let mut files: Vec<_> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".effects.darkest"))
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        for rec in darkest::parse(&text) {
            if rec.key != "effect" {
                continue;
            }
            if let Some(name) = rec.str("name").map(str::to_string) {
                out.entry(name.clone()).or_insert(EffectDef { name, rec });
            }
        }
    }
    out
}
