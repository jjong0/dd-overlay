use super::*;

fn game_dir() -> Option<PathBuf> {
    std::env::var("DD_GAME_DIR").ok().map(PathBuf::from).or_else(locate)
}

/// Loads the real install (from `$DD_GAME_DIR` or auto-detected) and reports
/// how many ids resolve to localized names. Skipped when no install is found.
///
///   cargo test real_gamedata -- --nocapture
#[test]
fn real_gamedata() {
    let Some(root) = game_dir() else {
        eprintln!("game dir not found; skipping");
        return;
    };
    let gd = GameData::load(&root).expect("load");
    eprintln!("{:#?}", gd.info());

    let coverage = |label: &str, ids: Vec<String>, f: &dyn Fn(&str) -> Option<String>| {
        let missing: Vec<_> = ids.iter().filter(|i| f(i).is_none()).cloned().collect();
        eprintln!("{label:10} {}/{} named; missing: {:?}", ids.len() - missing.len(), ids.len(), &missing[..missing.len().min(12)]);
        missing.len()
    };
    let classes: Vec<String> = gd.heroes.keys().cloned().collect();
    let quirks: Vec<String> = gd.quirks.keys().cloned().collect();
    let trinkets: Vec<String> = gd.trinkets.keys().cloned().collect();
    let mut rarities: Vec<String> = gd.trinkets.values().map(|t| t.rarity.clone()).collect();
    rarities.sort();
    rarities.dedup();

    let missing_classes = coverage("classes", classes, &|i| gd.class_name(i));
    coverage("quirks", quirks, &|i| gd.quirk_name(i));
    coverage("trinkets", trinkets, &|i| gd.trinket_name(i));
    coverage("rarities", rarities, &|i| gd.trinket_rarity_name(i));
    coverage(
        "resist",
        ["stun", "poison", "bleed", "disease", "move", "debuff", "death_blow", "trap"].map(String::from).to_vec(),
        &|i| gd.resistance_name(i),
    );

    // Buffs referenced by quirks/trinkets must all render without raw fallbacks.
    let used: Vec<&String> = gd.quirks.values().flat_map(|q| &q.buffs).chain(gd.trinkets.values().flat_map(|t| &t.buffs)).collect();
    let raw: Vec<String> = used
        .iter()
        .map(|b| gd.describe_buff(b))
        .filter(|d| d.contains('[') || d.contains('_') || d.contains("%s") || d.contains("%d"))
        .collect();
    eprintln!("buffs      {}/{} rendered; raw samples: {:?}", used.len() - raw.len(), used.len(), &raw[..raw.len().min(10)]);

    for id in ["MAXHP10", "TRINKET_CROW_WINGFEATHER_BUFF"] {
        eprintln!("  {id} => {}", gd.describe_buff(id));
    }
    for q in ["god_fearing", "kleptomaniac", "unquiet_mind", "warrior_of_light", "syphilis"] {
        if let Some(def) = gd.quirks.get(q) {
            let effects: Vec<String> = def.buffs.iter().map(|b| gd.describe_buff(b)).collect();
            eprintln!("  quirk {q} ({:?}) => {:?}", gd.quirk_name(q), effects);
        }
    }
    let c = &gd.heroes["crusader"];
    eprintln!("  crusader: {:?} weapon0={:?} armour0={:?}", gd.class_name("crusader"), gd.equipment_name(&c.weapons[0].name), gd.equipment_name(&c.armours[0].name));
    eprintln!("  hash 954282113 => {:?}, -630469331 => {:?}, 1087201245 => {:?}", gd.names.get(954282113), gd.names.get(-630469331), gd.names.get(1087201245));

    assert_eq!(missing_classes, 0);
    assert!(gd.heroes["crusader"].weapons.len() == 5 && gd.heroes["crusader"].armours.len() == 5);
    assert_eq!(gd.names.get(-630469331), Some("crypts"));
}
