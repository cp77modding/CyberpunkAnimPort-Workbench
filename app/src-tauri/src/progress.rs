//! Work already done on a pack, found when it is opened again: each port of it (build.local.json's sources) and
//! the Blender stages built, saved or sent from it, so the window can ask "resume, or port again".
use crate::blender::{port_finished, variant};
use crate::config::load_config;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct Progress {
    pub pack_id: String,
    /// the port got far enough for Blender and Package
    pub finished: bool,
    /// why not, when it stopped part way
    pub stopped: String,
    pub scenes_ported: usize,
    /// Blender stages built, saved since the last send, and sent back
    pub stages_built: usize,
    pub stages_unsent: usize,
    pub stages_sent: usize,
    /// seconds since 1970 of the newest file in it (the port or a Blender save)
    pub changed: u64,
}

fn secs(p: &Path) -> u64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// the Blender folders of one pack under cp77_handoff\work\<pack>\: (built, unsent, sent, newest save)
pub fn blender_work(dir: &Path) -> (usize, usize, usize, u64) {
    let mut n = (0, 0, 0, 0);
    for scene in fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
    {
        let state: Value = fs::read_to_string(scene.join("stages.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let sent = state
            .get("sent")
            .and_then(|v| v.as_object())
            .cloned()
            .unwrap_or_default();
        for st in fs::read_dir(&scene)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| e.path().join("scene.blend").is_file())
        {
            let name = st.file_name().to_string_lossy().to_string();
            let v = variant(&scene, &name, sent.contains_key(&name));
            n.0 += 1;
            n.1 += usize::from(v.needs_apply);
            n.2 += usize::from(v.applied);
            n.3 = n.3.max(secs(&st.path().join("scene.blend")));
        }
    }
    n
}

/// every port of the pack at `pack_path` (or, for one made before ports recorded it, under `default_id`)
pub fn find_progress(
    repo: &Path,
    handoff_work: &Path,
    pack_path: &str,
    default_id: &str,
) -> Result<Vec<Progress>, String> {
    let cfg = load_config(repo)?;
    let mut out = Vec::new();
    for (id, src) in cfg
        .get("sources")
        .and_then(|s| s.as_object())
        .into_iter()
        .flatten()
    {
        let from = src.get("from").and_then(|v| v.as_str());
        let ours = match from {
            Some(f) => f.eq_ignore_ascii_case(pack_path),
            None => id == default_id,
        };
        let Some(run) = src.get("run").and_then(|v| v.as_str()).map(Path::new) else {
            continue;
        };
        if !ours || !run.join("manifest.json").is_file() {
            continue;
        }
        let (finished, stopped) = match port_finished(run) {
            Ok(f) => (f, String::new()),
            Err(e) => (false, e),
        };
        let scenes_ported = fs::read_to_string(run.join("scenes.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<Value>>(&s).ok())
            .map(|v| v.len())
            .unwrap_or(0);
        let (stages_built, stages_unsent, stages_sent, saved) =
            blender_work(&handoff_work.join(id));
        out.push(Progress {
            pack_id: id.clone(),
            finished,
            stopped,
            scenes_ported,
            stages_built,
            stages_unsent,
            stages_sent,
            changed: secs(&run.join("manifest.json")).max(saved),
        });
    }
    out.sort_by_key(|p| std::cmp::Reverse(p.changed));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_pack_s_work_and_its_blender_edits() {
        let d = std::env::temp_dir().join(format!("cp77wb_progress_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let run = d.join("runs").join("mine");
        fs::create_dir_all(run.join("glb")).unwrap();
        fs::write(run.join("manifest.json"), "[]").unwrap();
        fs::write(run.join("glb").join("a.glb"), "g").unwrap();
        fs::write(run.join("scenes.json"), "[{}, {}]").unwrap();
        let other = d.join("runs").join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("manifest.json"), "[]").unwrap();
        let cfg = serde_json::json!({"tools": {}, "sources": {
            "mine": {"run": run, "from": r"D:\mods\Pack A"},
            "older": {"run": run},
            "other": {"run": other, "from": r"D:\mods\Pack B"}}});
        fs::write(d.join("build.local.json"), cfg.to_string()).unwrap();
        fs::write(d.join("build.json"), "{}").unwrap();
        // one stage saved after its build (unsent), one sent and untouched
        let sc = d.join("hw").join("mine").join("scene_a");
        for st in ["s1", "s2"] {
            fs::create_dir_all(sc.join(st)).unwrap();
            fs::write(sc.join(st).join("baseline.json"), "{}").unwrap();
        }
        fs::write(sc.join("s2").join("scene.blend"), "b").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(sc.join("s1").join("scene.blend"), "b").unwrap();
        fs::write(sc.join("stages.json"), r#"{"sent": {"s2": {}}}"#).unwrap();

        let got = find_progress(&d, &d.join("hw"), r"d:\MODS\pack a", "older").unwrap();
        let ids: Vec<_> = got.iter().map(|p| p.pack_id.as_str()).collect();
        assert!(
            ids.contains(&"mine") && ids.contains(&"older") && !ids.contains(&"other"),
            "{ids:?}"
        );
        let mine = got.iter().find(|p| p.pack_id == "mine").unwrap();
        assert!(mine.finished);
        assert_eq!(
            (
                mine.scenes_ported,
                mine.stages_built,
                mine.stages_unsent,
                mine.stages_sent
            ),
            (2, 2, 1, 1)
        );
        let _ = fs::remove_dir_all(&d);
    }
}
