//! Field type inference.
//!
//! Binary DSON carries no type tags. Most types are inferred from the data size;
//! the rest are hard-coded by field name/path. This table is ported from
//! robojumper/DarkestDungeonSaveEditor `ddsavelib/src/file/mod.rs` (MIT).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HardType {
    Char,
    Float,
    IntVector,
    StringVector,
    FloatArray,
    TwoInt,
    TwoBool,
}

/// Each entry is a path whose LAST element is the field name and the preceding
/// elements must match the innermost parent names (`*` matches anything).
const TABLE: &[(HardType, &[&str])] = {
    use HardType::*;
    &[
        (Char, &["requirement_code"]),
        (Float, &["current_hp"]),
        (Float, &["m_Stress"]),
        (Float, &["actor", "buff_group", "*", "amount"]),
        (Float, &["chapters", "*", "*", "percent"]),
        (Float, &["non_rolled_additional_chances", "*", "chance"]),
        (Float, &["rarity_table", "*", "chance"]),
        (Float, &["chance_of_loot"]),
        (Float, &["shard_consume_percent"]),
        (Float, &["chances", "*"]),
        (Float, &["chance_sum"]),
        // Additions (not in the reference editor), verified against real raid saves:
        // torchlight 0x42960000 = 75.0, stat values 0x3F800000 = 1.0
        (Float, &["torchlight"]),
        (Float, &["ambush_start_torchlight"]),
        (Float, &["stat_database", "*", "entries", "*", "value"]),
        // battle turn order: speed + 1d8 stored as f32 (0x413FFF14 ≈ 12.0)
        (Float, &["initiative", "heroes", "*", "initiative"]),
        (Float, &["initiative", "monsters", "*", "initiative"]),
        (IntVector, &["read_page_indexes"]),
        (IntVector, &["raid_read_page_indexes"]),
        (IntVector, &["raid_unread_page_indexes"]),
        (IntVector, &["dungeons_unlocked"]),
        (IntVector, &["played_video_list"]),
        (IntVector, &["trinket_retention_ids"]),
        (IntVector, &["last_party_guids"]),
        (IntVector, &["dungeon_history"]),
        (IntVector, &["buff_group_guids"]),
        (IntVector, &["result_event_history"]),
        (IntVector, &["dead_hero_entries"]),
        (IntVector, &["additional_mash_disabled_infestation_monster_class_ids"]),
        (IntVector, &["mash", "valid_additional_mash_entry_indexes"]),
        (IntVector, &["party", "heroes"]),
        (IntVector, &["skill_cooldown_keys"]),
        (IntVector, &["skill_cooldown_values"]),
        (IntVector, &["bufferedSpawningSlotsAvailable"]),
        (IntVector, &["curioGroups", "*", "curios"]),
        (IntVector, &["curioGroups", "*", "curio_table_entries"]),
        (IntVector, &["raid_finish_quirk_monster_class_ids"]),
        (IntVector, &["narration_audio_event_queue_tags"]),
        (IntVector, &["dispatched_events"]),
        (IntVector, &["backer_heroes", "*", "combat_skills"]),
        (IntVector, &["backer_heroes", "*", "camping_skills"]),
        (IntVector, &["backer_heroes", "*", "quirks"]),
        (StringVector, &["goal_ids"]),
        (StringVector, &["roaming_dungeon_2_ids", "*", "s"]),
        (StringVector, &["quirk_group"]),
        (StringVector, &["backgroundNames"]),
        (StringVector, &["backgroundGroups", "*", "backgrounds"]),
        (StringVector, &["backgroundGroups", "*", "background_table_entries"]),
        (FloatArray, &["map", "bounds"]),
        (FloatArray, &["areas", "*", "bounds"]),
        (FloatArray, &["areas", "*", "tiles", "*", "mappos"]),
        (FloatArray, &["areas", "*", "tiles", "*", "sidepos"]),
        (TwoInt, &["killRange"]),
        (TwoBool, &["profile_options", "values", "quest_select_warnings"]),
        (TwoBool, &["profile_options", "values", "provision_warnings"]),
        (TwoBool, &["profile_options", "values", "deck_based_stage_coach"]),
        (TwoBool, &["profile_options", "values", "curio_tracker"]),
        (TwoBool, &["profile_options", "values", "dd_mode"]),
        (TwoBool, &["profile_options", "values", "corpses"]),
        (TwoBool, &["profile_options", "values", "stall_penalty"]),
        (TwoBool, &["profile_options", "values", "deaths_door_recovery_debuffs"]),
        (TwoBool, &["profile_options", "values", "retreats_can_fail"]),
        (TwoBool, &["profile_options", "values", "multiplied_enemy_crits"]),
    ]
};

/// `parents` is ordered outermost -> innermost (e.g. `["base_root", "heroes", "12"]`).
///
/// Note: like the reference implementation, the field name itself is matched
/// literally, so `["chances", "*"]` only matches a field literally named `*`.
pub fn hardcoded_type(parents: &[&str], name: &str) -> Option<HardType> {
    TABLE.iter().find_map(|(t, path)| {
        let (last, prefix) = path.split_last()?;
        if *last != name || parents.len() < prefix.len() {
            return None;
        }
        prefix
            .iter()
            .rev()
            .zip(parents.iter().rev())
            .all(|(p, n)| *p == "*" || p == n)
            .then_some(*t)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_paths() {
        assert_eq!(hardcoded_type(&["base_root", "heroes"], "m_Stress"), Some(HardType::Float));
        assert_eq!(
            hardcoded_type(&["base_root", "raid", "party"], "heroes"),
            Some(HardType::IntVector)
        );
        assert_eq!(hardcoded_type(&["base_root"], "heroes"), None);
        assert_eq!(
            hardcoded_type(&["x", "chapters", "3", "7"], "percent"),
            Some(HardType::Float)
        );
        assert_eq!(hardcoded_type(&["chapters", "3"], "percent"), None);
    }
}
