//! Retarget for an OpenSex source: the port's built-in `opensex` source, its input pointed at the picked folder, and
//! only the ticked scenes' sets rebuilt (docs/opensex-edit-flow.md).
use crate::config::{find_python, get_tool_str, load_config, CREATE_NO_WINDOW};
use crate::pipeline::{py_script, python_has, Job};
use serde_json::{json, Value};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PACK: &str = "opensex";

/// a shallow clone lacks the commit OpenSex's restored scenes are read from (skyrim_scenes.RESTORED_AT)
fn deepen(job: &Job, stage: &str, root: &Path) -> Result<(), String> {
    if !root.join(".git").join("shallow").is_file() {
        return Ok(());
    }
    job.log(
        stage,
        "Fetching OpenSex's history once (its restored scenes come from an older commit)...",
    );
    let out = Command::new("git")
        .args(["fetch", "--unshallow"])
        .current_dir(root)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git fetch --unshallow failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// the npc sets the ticked scenes' clips are in, from the manifest the inventory wrote
fn sets_of(run: &Path, anims: &[String]) -> Result<Vec<String>, String> {
    let rows: Vec<Value> = serde_json::from_str(
        &fs::read_to_string(run.join("manifest.json"))
            .map_err(|e| format!("manifest.json: {e}"))?,
    )
    .map_err(|e| format!("manifest.json: {e}"))?;
    let want: Vec<String> = anims
        .iter()
        // the scene's anim _Sx-X_S1 is clip sx-x_s1_<actor> (the port drops the leading _)
        .map(|a| format!("{}_", a.trim_start_matches('_').to_lowercase()))
        .collect();
    let mut sets: Vec<String> = rows
        .iter()
        .filter(|r| {
            let c = r["clip"].as_str().unwrap_or("").to_lowercase();
            want.iter().any(|w| {
                c.strip_prefix(w.as_str())
                    .is_some_and(|n| n.chars().all(|ch| ch.is_ascii_digit()))
            })
        })
        .filter_map(|r| r["npcSet"].as_str().map(str::to_string))
        .collect();
    sets.sort();
    sets.dedup();
    Ok(sets)
}

pub fn run(
    job: &Job,
    repo: PathBuf,
    pack_path: String,
    anims: Vec<String>,
    scene_files: Vec<String>,
    scene_ids: Vec<String>,
) -> Result<Value, String> {
    let py = find_python();
    let rt = repo.join("tools").join("retarget");
    let root = Path::new(&pack_path);
    let st0 = "Preparing the selected scenes";
    job.stage(st0);
    job.log(
        st0,
        &format!(
            "{} scene(s), {} animation(s) into the opensex pack",
            scene_ids.len(),
            anims.len()
        ),
    );
    deepen(job, st0, root)?;
    crate::localcfg::update(&repo, |m| {
        let src = crate::localcfg::object(crate::localcfg::object(m, "sources")?, PACK)?;
        src.insert("input".into(), json!(pack_path));
        // the folder this port came from: the scene list ticks what it holds when it is opened again (picks.rs)
        src.insert("from".into(), json!(pack_path));
        Ok(())
    })?;
    // build.json gives it relative to the port repo
    let run = crate::config::resolve_rel(
        &repo,
        crate::config::load_config(&repo)?["sources"][PACK]["run"]
            .as_str()
            .ok_or("build.json has no opensex run folder")?,
    );
    let port = |stage: &str, args: &[&str]| {
        let mut a = vec![py_script(&rt, "skyrim_port.py")];
        a.extend(args.iter().map(|s| s.to_string()));
        job.run(stage, &py, &a, &repo, &[], true)
    };

    let st1 = "Stage 1: Reading scenes & building manifest";
    job.stage(st1);
    port(
        st1,
        &["inventory", "--source", PACK, "--opensex", &pack_path],
    )?;
    let sets = sets_of(&run, &anims)?;
    if sets.is_empty() {
        return Err(
            "None of the ticked scenes has a clip in OpenSex's files, so there is nothing to port."
                .into(),
        );
    }
    let list = run.join("app_sets.txt");
    fs::write(&list, sets.join("\n")).map_err(|e| format!("{}: {e}", list.display()))?;
    job.log(st1, &format!("{} set(s): {}", sets.len(), sets.join(", ")));
    let only = list.to_string_lossy().to_string();

    let st2 = "Stage 2: Decoding HKX & base retarget";
    job.stage(st2);
    port(st2, &["clips", "--source", PACK, "--sets", &only])?;

    let st2b = "Stage 2b: Pair fit (hands, lips, groin)";
    job.stage(st2b);
    let cfg = load_config(&repo)?;
    let mods = get_tool_str(&cfg, "skyrim_mods");
    if mods.is_empty() || !Path::new(&mods).is_dir() || !python_has(&py, "scipy") {
        job.log(
            st2b,
            "Pair fit skipped: needs scipy and skyrim_mods (CBBE, HIMBO) in the settings.",
        );
    } else {
        let bases: Vec<String> = anims
            .iter()
            .map(|a| a.trim_start_matches('_').to_lowercase())
            .collect();
        let matched = bases.join(",");
        job.run(
            st2b,
            &py,
            &[
                py_script(&rt, "pair_reach.py"),
                "--pack".into(),
                PACK.into(),
            ],
            &rt,
            &[],
            true,
        )?;
        let env = [
            ("MESH", "1"),
            ("SAVE", "1"),
            ("HANDFIT", "1"),
            ("MESH_SKIN", "1"),
            ("ACTORS", "2,3,4,5"),
            ("MATCH", matched.as_str()),
        ];
        if job.run(
            st2b,
            &py,
            &[py_script(&rt, "pair_batch.py"), PACK.into(), "4".into()],
            &rt,
            &env,
            false,
        )? != 0
        {
            job.log(st2b, "WARNING: some clips failed the pair fit and keep the plain fit: logs under work\\contact\\batch\\opensex");
        }
    }

    let st3 = "Stage 3: Assembling NPC & V GLBs";
    job.stage(st3);
    port(st3, &["glbs", "--source", PACK, "--sets", &only])?;
    crate::picks::save(&repo, PACK, &scene_files, &scene_ids)?;
    Ok(json!({ "pack_id": PACK, "run_dir": run.to_string_lossy(), "missing": [] }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_scene_takes_only_its_own_animations_sets() {
        let d = std::env::temp_dir().join("ncn_osx_sets");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("manifest.json"),
            r#"[{"clip":"kiss_0","npcSet":"a"},{"clip":"kiss_1","npcSet":"b"},
                {"clip":"kiss2_0","npcSet":"c"},{"clip":"kiss_x","npcSet":"d"}]"#,
        )
        .unwrap();
        assert_eq!(super::sets_of(&d, &["_Kiss".into()]).unwrap(), ["a", "b"]);
    }
}
