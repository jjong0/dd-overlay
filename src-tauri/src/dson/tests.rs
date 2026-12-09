use super::*;

#[test]
fn hash_matches_reference() {
    // From the header dump of a real persist.game.json: "base_root" -> 0x469049E2
    assert_eq!(name_hash("base_root"), 0x4690_49E2u32 as i32);
}

#[test]
fn rejects_garbage() {
    assert!(matches!(decode(b"hello"), Err(DsonError::NotDson)));
}

#[test]
fn passes_plain_json_through() {
    let v = decode(b"\xEF\xBB\xBF { \"base_root\": { \"a\": 1 } }").unwrap();
    assert_eq!(v["base_root"]["a"], 1);
}

/// Decodes every `persist.*.json` in `$DD_SAVE_DIR` (skipped when unset).
///
///   $env:DD_SAVE_DIR="C:\...\262060\remote\profile_0"; cargo test -- --nocapture real_saves
#[test]
fn real_saves() {
    let Ok(dir) = std::env::var("DD_SAVE_DIR") else {
        eprintln!("DD_SAVE_DIR not set; skipping");
        return;
    };
    let out_dir = std::env::var("DD_DECODE_OUT").ok();
    let mut count = 0;
    let mut failures = vec![];
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        if !(fname.starts_with("persist.") && fname.ends_with(".json")) {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        match decode(&bytes) {
            Ok(v) => {
                let text = serde_json::to_string_pretty(&v).unwrap();
                let undecoded = text.matches("__undecoded_hex").count()
                    + text.matches("__embedded_decode_error").count();
                eprintln!("OK   {fname:32} {:>8} bytes -> {:>8} chars, undecoded={undecoded}", bytes.len(), text.len());
                if let Some(o) = &out_dir {
                    std::fs::write(std::path::Path::new(o).join(&fname), text).unwrap();
                }
                if undecoded > 0 {
                    failures.push(format!("{fname}: {undecoded} undecoded fields"));
                }
            }
            Err(e) => {
                eprintln!("FAIL {fname}: {e}");
                failures.push(format!("{fname}: {e}"));
            }
        }
        count += 1;
    }
    assert!(count > 0, "no persist.*.json files found in {dir}");
    assert!(failures.is_empty(), "failures: {failures:#?}");
}
