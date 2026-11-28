//! What a pack id holds: the scenes its last port ran on. Opening the pack again ticks them, so a port runs on
//! exactly what is ticked and a scene is dropped only by unticking it.
use crate::config::load_config;
use serde_json::{json, Value};
use std::path::Path;

fn strings(v: Option<&Value>) -> Vec<String> {
    v.and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// the scene ids `pack_id` holds, when it was ported from the pack at `pack_path` (the same id reused for another
/// pack holds none of this one's)
pub fn held(repo: &Path, pack_id: &str, pack_path: &str) -> Result<Vec<String>, String> {
    let cfg = load_config(repo)?;
    let src = cfg.get("sources").and_then(|s| s.get(pack_id));
    let same = src
        .and_then(|s| s.get("from"))
        .and_then(|v| v.as_str())
        .is_some_and(|f| f.eq_ignore_ascii_case(pack_path));
    Ok(if same {
        strings(
            src.and_then(|s| s.get("picked"))
                .and_then(|p| p.get("scenes")),
        )
    } else {
        Vec::new()
    })
}

/// record the pick a finished port ran on
pub fn save(repo: &Path, pack_id: &str, files: &[String], scenes: &[String]) -> Result<(), String> {
    crate::localcfg::update(repo, |m| {
        let src = crate::localcfg::object(crate::localcfg::object(m, "sources")?, pack_id)?;
        src.insert("picked".into(), json!({"files": files, "scenes": scenes}));
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_pack_holds_what_its_last_port_ran_on() {
        let d = std::env::temp_dir().join(format!("cp77wb_picks_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("build.json"), "{}").unwrap();
        let cfg = json!({"sources": {"p": {"from": r"D:\mods\Anub", "run": "R"}}});
        fs::write(d.join("build.local.json"), cfg.to_string()).unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();

        save(&d, "p", &s(&["a.json"]), &s(&["mast1", "agra"])).unwrap();
        assert_eq!(
            held(&d, "p", r"d:\MODS\anub").unwrap(),
            s(&["mast1", "agra"])
        );
        // the same id for another pack holds none of the first pack's scenes
        assert!(held(&d, "p", r"D:\mods\Other").unwrap().is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
