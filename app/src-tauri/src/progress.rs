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

/// one earlier port of a pack, gone: its run folder, its Blender stages and its build.local.json source. Never a
/// pack we ship (build.json's, or one with a folder in the packs repo): those are edited, not ported again
pub fn clean_up(repo: &Path, handoff_work: &Path, id: &str) -> Result<(), String> {
    // ':' too: on Windows join("C:x") leaves handoff_work for another drive
    if id.is_empty() || id.contains(['/', '\\', '.', ':']) {
        return Err(format!("\"{id}\" is not a port id"));
    }
    let shipped: Value = fs::read_to_string(repo.join("build.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if shipped["sources"].get(id).is_some() {
        return Err(format!("{id} is one of our packs: it is not cleaned up"));
    }
    let cfg = load_config(repo)?;
    let src = &cfg["sources"][id];
    let pack = src["pack"].as_str().unwrap_or(id);
    if pack.is_empty() || pack.contains(['/', '\\', '.', ':']) {
        return Err(format!("{id}: \"{pack}\" is not a pack folder name"));
    }
    // a folder in the packs repo ships only when git tracks it; an untracked one is this port's own package output
    let packs = crate::config::get_packs_dir(repo, &cfg);
    let out_dir = packs.join(pack);
    let drop_out = out_dir.is_dir() && {
        let tracked =
            crate::edit_pack::git(&packs, &["ls-files", "--", pack], &[]).map_err(|e| {
                format!(
                    "{id}: cannot tell whether {} ships ({e}): it is not cleaned up",
                    out_dir.display()
                )
            })?;
        if !tracked.trim().is_empty() {
            return Err(format!(
                "{id} ships in the packs repo ({pack}): it is not cleaned up"
            ));
        }
        let shared = cfg["sources"]
            .as_object()
            .into_iter()
            .flatten()
            .any(|(other, s)| other != id && s["pack"].as_str().unwrap_or(other) == pack);
        !shared
    };
    // only a run under the port's work folder: a "run" pointing anywhere else is not ours to delete
    let work = crate::config::get_work_dir(repo, &cfg);
    if let Some(run) = src["run"].as_str().map(Path::new) {
        let inside = run
            .canonicalize()
            .ok()
            .zip(work.canonicalize().ok())
            .is_some_and(|(r, w)| r.starts_with(&w) && r != w);
        let canon = run.canonicalize().ok();
        // a run another source also points at (or into) stays: only this port's entry goes
        let shared = canon.as_ref().is_some_and(|r| {
            cfg["sources"]
                .as_object()
                .into_iter()
                .flatten()
                .any(|(other, s)| {
                    other != id
                        && s["run"]
                            .as_str()
                            .and_then(|o| Path::new(o).canonicalize().ok())
                            .is_some_and(|o| o.starts_with(r) || r.starts_with(&o))
                })
        });
        if run.exists() && !shared {
            if !inside {
                return Err(format!(
                    "{} is outside {}: not deleted",
                    run.display(),
                    work.display()
                ));
            }
            fs::remove_dir_all(run).map_err(|e| format!("{}: {e}", run.display()))?;
        }
    }
    let stages = handoff_work.join(id);
    if stages.is_dir() {
        fs::remove_dir_all(&stages).map_err(|e| format!("{}: {e}", stages.display()))?;
    }
    if drop_out {
        fs::remove_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    }
    crate::localcfg::update(repo, |m| {
        if let Some(s) = m.get_mut("sources").and_then(|s| s.as_object_mut()) {
            s.remove(id);
        }
        Ok(())
    })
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

    #[test]
    fn clean_up_deletes_a_port_and_never_a_shipped_pack() {
        let d = std::env::temp_dir().join(format!("cp77wb_cleanup_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let work = d.join("work");
        let run = work.join("runs").join("mine");
        fs::create_dir_all(&run).unwrap();
        fs::write(run.join("manifest.json"), "[]").unwrap();
        // the packs repo: "ours" tracked by git (ships), "loc" a local port's untracked package output
        let packs = d.join("packs");
        fs::create_dir_all(packs.join("ours")).unwrap();
        fs::write(packs.join("ours").join("f"), "x").unwrap();
        let g = |a: &[&str]| crate::edit_pack::git(&packs, a, &[]).unwrap();
        g(&["init", "-q"]);
        g(&["add", "ours"]);
        g(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "t",
        ]);
        fs::create_dir_all(packs.join("loc")).unwrap();
        fs::write(packs.join("loc").join("a.archive"), "x").unwrap();
        let shared = work.join("runs").join("shared");
        fs::create_dir_all(&shared).unwrap();
        let outside = d.join("elsewhere");
        fs::create_dir_all(&outside).unwrap();
        let cfg = serde_json::json!({"tools": {}, "work": work, "packs": d.join("packs"), "sources": {
            "mine": {"run": run}, "ours": {"run": work.join("runs").join("o"), "pack": "ours"}, "far": {"run": outside},
            "a": {"run": shared}, "b": {"run": shared}, "loc": {"run": work.join("runs").join("loc")}}});
        fs::write(d.join("build.local.json"), cfg.to_string()).unwrap();
        fs::write(d.join("build.json"), r#"{"sources": {"shipped": {}}}"#).unwrap();
        let hw = d.join("hw");
        fs::create_dir_all(hw.join("mine").join("scene").join("s1")).unwrap();

        assert!(clean_up(&d, &hw, "shipped").is_err());
        assert!(clean_up(&d, &hw, "ours").is_err());
        assert!(clean_up(&d, &hw, "far").is_err() && outside.is_dir());
        assert!(clean_up(&d, &hw, "../x").is_err() && clean_up(&d, &hw, "C:x").is_err());
        clean_up(&d, &hw, "a").unwrap();
        assert!(shared.is_dir());
        clean_up(&d, &hw, "mine").unwrap();
        assert!(!run.exists() && !hw.join("mine").exists());
        clean_up(&d, &hw, "loc").unwrap();
        assert!(!packs.join("loc").exists() && packs.join("ours").join("f").is_file());
        let left: Value =
            serde_json::from_str(&fs::read_to_string(d.join("build.local.json")).unwrap()).unwrap();
        assert!(left["sources"].get("mine").is_none() && left["sources"].get("ours").is_some());
        let _ = fs::remove_dir_all(&d);
    }
}
