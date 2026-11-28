//! What a pack id holds: every scene ported into it, across runs. A port runs on the pack's whole pick, the earlier
//! scenes and the new ones together, so porting one more scene adds it rather than replacing the pack.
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

fn union(mut a: Vec<String>, b: &[String]) -> Vec<String> {
    for s in b {
        if !a.contains(s) {
            a.push(s.clone());
        }
    }
    a
}

/// the earlier pick of `pack_id` joined with this one, (files, scene ids); an earlier pick from another mods-folder
/// pack is not joined (the same id reused for a different pack starts over)
pub fn with_earlier(
    repo: &Path,
    pack_id: &str,
    pack_path: &str,
    files: &[String],
    scenes: &[String],
) -> Result<(Vec<String>, Vec<String>), String> {
    let cfg = load_config(repo)?;
    let src = cfg.get("sources").and_then(|s| s.get(pack_id));
    let same = src
        .and_then(|s| s.get("from"))
        .and_then(|v| v.as_str())
        .is_some_and(|f| f.eq_ignore_ascii_case(pack_path));
    if !same {
        return Ok((files.to_vec(), scenes.to_vec()));
    }
    let picked = src.and_then(|s| s.get("picked"));
    Ok((
        union(strings(picked.and_then(|p| p.get("files"))), files),
        union(strings(picked.and_then(|p| p.get("scenes"))), scenes),
    ))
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
    fn a_second_port_adds_to_the_first() {
        let d = std::env::temp_dir().join(format!("cp77wb_picks_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("build.json"), "{}").unwrap();
        let cfg = json!({"sources": {"p": {"from": r"D:\mods\Anub", "run": "R"}}});
        fs::write(d.join("build.local.json"), cfg.to_string()).unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();

        save(&d, "p", &s(&["a.json"]), &s(&["mast1"])).unwrap();
        let (f, sc) =
            with_earlier(&d, "p", r"d:\MODS\anub", &s(&["a.json"]), &s(&["agra"])).unwrap();
        assert_eq!((f, sc.clone()), (s(&["a.json"]), s(&["mast1", "agra"])));

        // the same id for another pack does not carry the first pack's scenes
        let (_, other) =
            with_earlier(&d, "p", r"D:\mods\Other", &s(&["b.json"]), &s(&["x"])).unwrap();
        assert_eq!(other, s(&["x"]));
        let _ = fs::remove_dir_all(&d);
    }
}
