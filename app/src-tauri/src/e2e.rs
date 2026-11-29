//! The whole path the window takes, with no window: pick a scene, port it, list it on the Blender page, build a
//! stage. Each step had a test and the handover between them did not: a SexLab pack ported but not yet released
//! listed no stages. Minutes, not seconds (the port runs), so it is not part of `cargo test`:
//!     .\check.ps1 -E2e        (cargo test -- --ignored e2e --nocapture --test-threads 1)
#![cfg(test)]

use crate::{blender, config, pipeline, scanner};
use std::os::windows::process::CommandExt;
use std::path::Path;

/// one scene of one pack, through the app's own steps, under a pack id of its own (the user's runs are left alone)
fn port_then_open(pack_name: &str, scene_id: &str, pack_id: &str) {
    port_then_open_ticked(pack_name, scene_id, pack_id, &[scene_id]);
}

/// port exactly `ticked` (as the list sends it), then open `scene_id`; the Blender page must show what was ticked
/// and nothing else (it once showed an earlier port's scene the user had not ticked)
fn port_then_open_ticked(
    pack_name: &str,
    scene_id: &str,
    pack_id: &str,
    ticked: &[&str],
) -> String {
    let repo = config::find_roots().expect("repo root").port;
    let pack = scanner::scan_skyrim_mods(&repo)
        .expect("scan_packs")
        .into_iter()
        .find(|p| p.name == pack_name)
        .unwrap_or_else(|| panic!("{pack_name} is not in the mods folder"));
    let list = scanner::scan_pack_scenes(&repo, &pack.path, &pack.format).expect("scene list");
    let picked: Vec<_> = ticked
        .iter()
        .map(|t| {
            let s = list
                .iter()
                .find(|s| s.id == *t)
                .unwrap_or_else(|| panic!("{t} is not in {pack_name}'s list"));
            assert!(s.why_not.is_empty(), "{t} is greyed out: {}", s.why_not);
            s
        })
        .collect();
    let mut files: Vec<String> = picked.iter().flat_map(|s| s.rel_files.clone()).collect();
    files.dedup();

    let _slot = pipeline::JobSlot::take().expect("no other job");
    let done = pipeline::run_retarget(
        &pipeline::Job::headless("retarget"),
        repo.clone(),
        pack_id.into(),
        pack.path.clone(),
        pack.format.clone(),
        files,
        picked.iter().map(|s| s.id.clone()).collect(),
    );
    assert!(
        done.is_ok(),
        "{pack_name}: the port failed: {:?}",
        done.err()
    );
    // what the list ticks next time it opens this pack
    let held = crate::picks::held(&repo, pack_id, &pack.path).expect("held");
    assert_eq!(held, ticked, "{pack_name}: the pack holds {held:?}");

    let page = blender::list_workbench_scenes(&repo, pack_id).expect("the Blender page");
    let shown: Vec<_> = page.iter().map(|s| s.scene.to_lowercase()).collect();
    let mut want: Vec<_> = ticked.iter().map(|t| t.to_lowercase()).collect();
    let mut got = shown.clone();
    want.sort();
    got.sort();
    // OStim's Blender page names a scene by its clips (Delta's FG3D-FFM_Mistress3P-01 is ffm_sx-mistress3p-a-kiss3),
    // so there only the count is checked, and the row opened is the first
    let ostim = pack.format == "ostimng";
    if ostim {
        assert_eq!(
            got.len(),
            want.len(),
            "{pack_name}: ticked {ticked:?}, the Blender page shows {shown:?}"
        );
    } else {
        assert_eq!(
            got, want,
            "{pack_name}: ticked {ticked:?}, the Blender page shows {shown:?}"
        );
    }
    let row = page
        .iter()
        .find(|s| s.scene.eq_ignore_ascii_case(scene_id) || (ostim && page.len() == ticked.len()))
        .unwrap_or_else(|| {
            let shown: Vec<_> = page.iter().map(|s| &s.scene).collect();
            panic!("{pack_name}: ported {scene_id}, the Blender page shows {shown:?}")
        });
    assert!(
        row.error.is_none(),
        "{scene_id} cannot be opened: {:?}",
        row.error
    );
    let st = row
        .stages
        .first()
        .unwrap_or_else(|| panic!("{scene_id}: no stages on the Blender page"));

    let blend = blender::build_stage(
        &repo, pack_id, &row.scene, &st.stage, "default", "default", false,
    )
    .unwrap_or_else(|e| panic!("{scene_id} {}: Open failed: {e}", st.stage));
    assert!(Path::new(&blend).is_file(), "{blend} was not made");
    blend
}

#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_sexlab_scene_ports_and_opens() {
    port_then_open(
        "Anubs Animation Pack 02.2023",
        "Anubs_f_mast1",
        "e2e_sexlab",
    );
    // the list ticks f_mast1 again and one more is ticked: both are in the pack
    let anub = "Anubs Animation Pack 02.2023";
    port_then_open_ticked(
        anub,
        "Anubs_anubAgrA",
        "e2e_sexlab",
        &["Anubs_f_mast1", "Anubs_anubAgrA"],
    );
    // f_mast1 unticked: only what is ticked is ported
    port_then_open_ticked(anub, "Anubs_anubAgrA", "e2e_sexlab", &["Anubs_anubAgrA"]);
}

/// a retarget replaces the scene's Blender file (the app reopened one from before a fix), and in it every actor
/// shorter than the stage is keyed on its last frame, so it stays where its clip ends (goto-b's woman2 and man glided
/// back to their start)
#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_retarget_replaces_the_blend_and_nobody_glides_back() {
    let (pack, scene) = (
        "Delta of Venus - Sex Fantasies for OStim NG",
        "FG3D-FFM_GoToMistressTenderB",
    );
    let first = port_then_open_ticked(pack, scene, "e2e_rebuild", &[scene]);
    let built = |b: &str| {
        std::fs::metadata(Path::new(b).with_file_name("handoff.json"))
            .and_then(|m| m.modified())
            .expect("handoff.json")
    };
    let before = built(&first);
    let again = port_then_open_ticked(pack, scene, "e2e_rebuild", &[scene]);
    // the Blender page's Skyrim vs ours GIF, on the same stage
    let repo = config::find_roots().expect("repo root").port;
    let page = blender::list_workbench_scenes(&repo, "e2e_rebuild").expect("the Blender page");
    let (sc, st) = (&page[0].scene, &page[0].stages[0].stage);
    let gif = blender::compare_gif(&repo, "e2e_rebuild", sc, st, "default", "default")
        .unwrap_or_else(|e| panic!("the GIF failed: {e}"));
    assert!(
        std::fs::metadata(&gif)
            .map(|m| m.len() > 100_000)
            .unwrap_or(false),
        "{gif} is missing or empty"
    );
    assert_eq!(first, again, "the same scene opened another file");
    assert!(
        built(&again) > before,
        "retargeted, and {again} is the Blender file from before"
    );

    let check = r#"
import glob, os, sys, numpy as np
bad = []
for p in glob.glob(os.path.join(sys.argv[1], "*_bones.npz")):
    d = np.load(p); last = d["loc"].shape[0] - 1; o = d["offs"]
    if any(d["keys"][o[i]:o[i + 1]].max() != last for i in range(len(o) - 1) if o[i + 1] > o[i]):
        bad.append(os.path.basename(p))
print("ok" if not bad else "not keyed on the last frame: " + ", ".join(bad))
"#;
    let dir = Path::new(&again).parent().unwrap();
    let out = std::process::Command::new("python")
        .args(["-c", check, &dir.to_string_lossy()])
        .creation_flags(crate::config::CREATE_NO_WINDOW)
        .output()
        .expect("python");
    let said = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        said.trim(),
        "ok",
        "{}{}",
        said,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// a walk-in ported alone plays into an end pose of its own, not a loop that snaps back
#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_walk_in_alone_ends_on_its_end_pose() {
    port_then_open_ticked(
        "Delta of Venus - Sex Fantasies for OStim NG",
        "FG3D-FFM_GoToMistressTenderB",
        "e2e_walkalone",
        &["FG3D-FFM_GoToMistressTenderB"],
    );
    let repo = config::find_roots().expect("repo root").port;
    let cfg = config::load_config(&repo).expect("config");
    let run = Path::new(
        cfg["sources"]["e2e_walkalone"]["run"]
            .as_str()
            .expect("run"),
    );
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(run.join("manifest.json")).unwrap()).unwrap();
    let ends: Vec<_> = rows.iter().filter(|r| r.get("holdOf").is_some()).collect();
    assert!(!ends.is_empty(), "no end-pose clip in the manifest");
    for r in ends {
        let set = r["npcSet"]
            .as_str()
            .unwrap()
            .trim_end_matches(".anims")
            .replace('\\', "/");
        let npz = run
            .join("clips")
            .join(&set)
            .join(format!("{}.npz", r["clip"].as_str().unwrap()));
        assert!(npz.is_file(), "{} was not written", npz.display());
    }
}

/// a walk-in ported with the scene it walks into (Delta of Venus' goto-b slid back when ported alone)
#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_walk_in_ports_with_its_next_scene() {
    port_then_open_ticked(
        "Delta of Venus - Sex Fantasies for OStim NG",
        "FG3D-FFM_GoToMistressTenderB",
        "e2e_walkin",
        &["FG3D-FFM_GoToMistressTenderB", "FG3D-FFM_Mistress3P-01"],
    );
}

#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_ostim_scene_ports_and_opens() {
    port_then_open(
        "Lovemaking Compendium for OStim Standalone",
        "MLCBedAllfoursDoggy",
        "e2e_ostim",
    );
}

/// an OpenSex scene ticked from an OpenSex folder is ported into the built-in opensex pack, only its own sets
#[test]
#[ignore = "end to end: runs the port, minutes"]
fn e2e_opensex_scene_ports_into_the_opensex_pack() {
    let repo = config::find_roots().expect("repo root").port;
    let cfg = config::load_config(&repo).expect("config");
    let root = cfg["sources"]["opensex"]["input"]
        .as_str()
        .expect("opensex input")
        .to_string();
    let scene = "OpS|Kne!LyB|Sx|MissionaryHugKiss";
    let list = scanner::scan_pack_scenes(&repo, &root, "opensex").expect("scene list");
    let s = list
        .iter()
        .find(|s| s.id == scene)
        .expect("the scene is listed");
    assert!(s.why_not.is_empty(), "greyed out: {}", s.why_not);
    let _slot = pipeline::JobSlot::take().expect("no other job");
    let done = pipeline::run_retarget(
        &pipeline::Job::headless("retarget"),
        repo.clone(),
        "typed_id_is_ignored".into(),
        root.clone(),
        "opensex".into(),
        s.rel_files.clone(),
        vec![scene.into()],
    );
    assert!(done.is_ok(), "the port failed: {:?}", done.err());
    assert_eq!(done.unwrap()["pack_id"], "opensex");
    let held = crate::picks::held(&repo, "opensex", &root).expect("held");
    assert_eq!(held, [scene]);
    // the Blender page: every scene the pack ships, the ported one among them
    let page = blender::list_workbench_scenes(&repo, "opensex").expect("the Blender page");
    let shown: Vec<_> = page.iter().map(|s| s.scene.as_str()).collect();
    assert!(shown.contains(&"sx-missionaryhugkiss"), "{shown:?}");
    let s = page
        .iter()
        .find(|s| s.scene == "sx-missionaryhugkiss")
        .unwrap();
    assert!(s.error.is_none(), "{:?}", s.error);
}
