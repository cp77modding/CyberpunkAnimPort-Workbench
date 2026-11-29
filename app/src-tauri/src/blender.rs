//! The Blender fix, through cp77_handoff's stages.py: `scenes` lists a pack's scenes with their built folders,
//! `open` builds a stage and opens it, `send` puts a stage's fix back into the port and records it.
use crate::config::{base_env, find_blender, find_python, roots, CREATE_NO_WINDOW};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Serialize)]
pub struct WorkbenchRole {
    pub role: String,
    pub sex: String,
    pub clip: String,
}

/// one stage on one body choice: its folder, if built, and where its fix stands
#[derive(Debug, Clone, Serialize)]
pub struct StageVariant {
    pub dir: String,
    pub blend_path: String,
    pub has_blend: bool,
    /// saved in Blender since it was built or last sent
    pub needs_apply: bool,
    /// sent back (stages.json's record) and not changed since
    pub applied: bool,
    pub status: String,
    pub deltas: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkbenchStage {
    pub stage: String,
    pub label: String,
    pub roles: Vec<WorkbenchRole>,
    /// by body key "<man kind>/<woman kind>", e.g. "default/default", "massive/big"
    pub variants: BTreeMap<String, StageVariant>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkbenchScene {
    pub index: usize,
    pub scene: String,
    pub stages: Vec<WorkbenchStage>,
    pub male_kinds: Vec<String>,
    pub female_kinds: Vec<String>,
    /// stages.py refused this scene (e.g. one actor animated as both sexes)
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EditInspectResult {
    pub stage_dir: String,
    pub applied: bool,
    pub summary_lines: Vec<String>,
}

fn handoff_dir() -> Result<PathBuf, String> {
    let h = roots()?.handoff.clone();
    if !h.join("stages.py").is_file() {
        return Err(format!(
            "cp77_handoff not found at {}: set CP77_HANDOFF or \"handoff\" in workbench.json",
            h.display()
        ));
    }
    Ok(h)
}

/// cp77_handoff reads the port at ..\cyberpunk_animport: a junction there when the port sits elsewhere.
/// Only a junction is ever replaced; a real folder there is an error.
pub fn ensure_junctions(repo: &Path) -> Result<(), String> {
    let handoff = handoff_dir()?;
    let wf = handoff
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| handoff.clone());
    let port_link = wf.join("cyberpunk_animport");
    let repo_real = fs::canonicalize(repo).map_err(|e| format!("{}: {e}", repo.display()))?;
    if port_link.exists() || fs::symlink_metadata(&port_link).is_ok() {
        if fs::canonicalize(&port_link)
            .map(|r| r == repo_real)
            .unwrap_or(false)
        {
            return link_bodies(repo, &wf);
        }
        if fs::read_link(&port_link).is_err() {
            return Err(format!(
                "{} is a real folder, not a link to the port {}: move it away",
                port_link.display(),
                repo.display()
            ));
        }
        // a stale junction: rmdir removes the link itself, never what it points at
        run_cmd(
            &["/c", "rmdir", &port_link.to_string_lossy()],
            "removing the old cyberpunk_animport link",
        )?;
    }
    run_cmd(
        &[
            "/c",
            "mklink",
            "/J",
            &port_link.to_string_lossy(),
            &repo.to_string_lossy(),
        ],
        "linking cyberpunk_animport",
    )?;
    link_bodies(repo, &wf)
}

/// the bundle's bodies (CyberpunkBlenderWorkflow\assets\bodies) as the port's work\body, when the port has none
fn link_bodies(repo: &Path, wf: &Path) -> Result<(), String> {
    let body_link = repo
        .join("tools")
        .join("retarget")
        .join("work")
        .join("body");
    let assets = wf.join("assets").join("bodies");
    if body_link.exists() || !assets.is_dir() {
        return Ok(());
    }
    if let Some(parent) = body_link.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    run_cmd(
        &[
            "/c",
            "mklink",
            "/J",
            &body_link.to_string_lossy(),
            &assets.to_string_lossy(),
        ],
        "linking the bodies",
    )
}

fn run_cmd(args: &[&str], what: &str) -> Result<(), String> {
    let out = Command::new("cmd")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what} failed: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
        .trim()
        .to_string());
    }
    Ok(())
}

/// is this a Blender 4.x: Tenour's tools break on 5.x (Action.fcurves is gone), the port's own Blender is 5.1
pub fn is_blender4(path: &str) -> bool {
    let low = path.to_lowercase();
    low.contains("blender 4.") || low.contains("blender-4.") || low.contains("blender4")
}

/// the Blender the fix builds with: $BLENDER45, the Locations one if it is a 4.x, else the standard 4.5 install
pub fn find_blender45(repo: &Path) -> Result<String, String> {
    let set = find_blender(repo);
    let candidates = [
        std::env::var("BLENDER45").unwrap_or_default(),
        set.clone(),
        r"C:\Program Files\Blender Foundation\Blender 4.5\blender.exe".into(),
    ];
    candidates
        .into_iter()
        .find(|p| !p.is_empty() && is_blender4(p) && Path::new(p).is_file())
        .ok_or_else(|| {
            format!(
                "Blender 4.5 not found. The Blender fix needs 4.5 (5.x breaks its tools); Locations has {}. \
                 Install Blender 4.5, or set BLENDER45 to its blender.exe.",
                if set.is_empty() { "none" } else { &set }
            )
        })
}

fn env_for(repo: &Path) -> Result<HashMap<String, String>, String> {
    let blender = find_blender45(repo)?;
    let tenour = &roots()?.tenour;
    if !tenour.is_dir() {
        return Err(format!(
            "Tenour's tools not found at {}: set TENOUR or \"tenour\" in workbench.json",
            tenour.display()
        ));
    }
    let mut env = base_env();
    env.insert("BLENDER45".into(), blender);
    env.insert("TENOUR".into(), tenour.to_string_lossy().to_string());
    // a pipe is the code page otherwise: a non-ASCII path in stages.py's output would come back mangled
    env.insert("PYTHONIOENCODING".into(), "utf-8".into());
    Ok(env)
}

/// python <handoff>\<script> args..., its stdout; a failure carries both outputs
/// the handoff script running now (one at a time: the job slot), so Stop can end it and what it started
static RUNNING: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
static STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// end the running handoff script and every process it started (Blender included); false when none runs
pub fn stop_running() -> bool {
    let Some(pid) = *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) else {
        return false;
    };
    STOPPED.store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .creation_flags(CREATE_NO_WINDOW)
        .output();
    true
}

pub(crate) fn handoff_py(repo: &Path, script: &str, args: &[String]) -> Result<String, String> {
    let h = handoff_dir()?;
    STOPPED.store(false, std::sync::atomic::Ordering::SeqCst);
    let child = Command::new(find_python())
        .arg(h.join(script))
        .args(args)
        .current_dir(&h)
        .envs(env_for(repo)?)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed running {script}: {e}"))?;
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id());
    let out = child.wait_with_output();
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let out = out.map_err(|e| format!("Failed running {script}: {e}"))?;
    if STOPPED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return Err("Stopped.".into());
    }
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    if !out.status.success() {
        return Err(format!(
            "{script} {} failed:\n{}\n{}",
            args.first().map(String::as_str).unwrap_or(""),
            stdout.trim(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(stdout)
}

fn mtime(p: &Path) -> f64 {
    fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// "<man kind>/<woman kind>" of a folder's bodies ({role: kind}); None when two men (or women) differ
pub fn body_key(bodies: &BTreeMap<String, String>) -> Option<String> {
    let kind_of = |prefix: &str| -> Option<String> {
        let mut kinds: Vec<&String> = bodies
            .iter()
            .filter(|(r, _)| r.starts_with(prefix))
            .map(|(_, k)| k)
            .collect();
        kinds.dedup();
        match kinds.len() {
            0 => Some("default".into()),
            1 => Some(kinds[0].clone()),
            _ => None,
        }
    };
    Some(format!("{}/{}", kind_of("man")?, kind_of("woman")?))
}

/// stages.py's --body for a stage's cast: every man on `male`, every woman on `female`, default ones left out
pub fn body_arg(roles: &[WorkbenchRole], male: &str, female: &str) -> String {
    roles
        .iter()
        .filter_map(|r| {
            let k = if r.sex == "m" { male } else { female };
            (!k.is_empty() && k != "default").then(|| format!("{}={k}", r.role))
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn variant(dir: &Path, stage: &str, sent: bool) -> StageVariant {
    let d = dir.join(stage);
    let blend = d.join("scene.blend");
    let has_blend = blend.is_file();
    // handoff.py back --apply rewrites baseline.json: a save after it (or after the build) is unsent
    // no baseline (an old build, or its pose read failed): nothing to compare against, never "pending"
    let baseline = d.join("baseline.json");
    let needs_apply = has_blend && baseline.is_file() && mtime(&blend) > mtime(&baseline) + 1.0;
    let applied = has_blend && sent && !needs_apply;
    let deltas = fs::read_to_string(d.join("deltas.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let status = if needs_apply {
        "saved_pending"
    } else if applied {
        "applied"
    } else if has_blend {
        "opened"
    } else {
        "unedited"
    };
    StageVariant {
        dir: dir.to_string_lossy().to_string(),
        blend_path: blend.to_string_lossy().to_string(),
        has_blend,
        needs_apply,
        applied,
        status: status.into(),
        deltas,
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// does a folder's {role: kind} put every man on the key's man kind and every woman on its woman kind
pub fn fits(key: &str, bodies: &BTreeMap<String, String>, roles: &[WorkbenchRole]) -> bool {
    let (male, female) = key.split_once('/').unwrap_or(("default", "default"));
    roles.iter().all(|r| {
        let want = if r.sex == "m" { male } else { female };
        bodies.get(&r.role).map(String::as_str).unwrap_or("default") == want
    })
}

/// stages.py scenes --source <pack>, as the screens show it
pub fn parse_scenes(list: &Value) -> Vec<WorkbenchScene> {
    let mut out = Vec::new();
    for (i, e) in list.as_array().into_iter().flatten().enumerate() {
        let scene = e
            .get("scene")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let labels = e.get("labels").cloned().unwrap_or(Value::Null);
        type Folder = (String, PathBuf, Vec<String>, BTreeMap<String, String>);
        let folders: Vec<Folder> = e
            .get("folders")
            .and_then(|v| v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let bodies: BTreeMap<String, String> =
                    serde_json::from_value(f.get("bodies").cloned().unwrap_or_default())
                        .unwrap_or_default();
                Some((
                    body_key(&bodies)?,
                    PathBuf::from(f.get("dir")?.as_str()?),
                    strings(f.get("sent").unwrap_or(&Value::Null)),
                    bodies,
                ))
            })
            .collect();
        let mut stages = Vec::new();
        if let Some(map) = e.get("stages").and_then(|v| v.as_object()) {
            let mut names: Vec<&String> = map.keys().collect();
            names.sort_by_key(|s| s.trim_start_matches('s').parse::<usize>().unwrap_or(0));
            for st in names {
                let roles: Vec<WorkbenchRole> =
                    serde_json::from_value(map[st].clone()).unwrap_or_default();
                // a folder is this button's only when every role of the stage is on the key's kind
                let variants = folders
                    .iter()
                    .filter(|(key, _, _, bodies)| fits(key, bodies, &roles))
                    .map(|(key, dir, sent, _)| (key.clone(), variant(dir, st, sent.contains(st))))
                    .collect();
                stages.push(WorkbenchStage {
                    stage: st.clone(),
                    label: labels
                        .get(st)
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string(),
                    roles,
                    variants,
                });
            }
        }
        let kinds = |sex: &str| {
            strings(
                e.get("kinds")
                    .and_then(|k| k.get(sex))
                    .unwrap_or(&Value::Null),
            )
        };
        out.push(WorkbenchScene {
            index: i + 1,
            scene,
            stages,
            male_kinds: kinds("m"),
            female_kinds: kinds("f"),
            error: e.get("error").and_then(|v| v.as_str()).map(String::from),
        });
    }
    out
}

impl<'de> serde::Deserialize<'de> for WorkbenchRole {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct R {
            role: String,
            sex: String,
            clip: String,
        }
        let r = R::deserialize(d)?;
        Ok(WorkbenchRole {
            role: r.role,
            sex: r.sex,
            clip: r.clip,
        })
    }
}

/// has a port run got far enough for Blender: a manifest, and the body sets (glb\) the build opens
pub fn port_finished(run: &Path) -> Result<bool, String> {
    if !run.join("manifest.json").is_file() {
        return Ok(false);
    }
    let any_glb = walkdir::WalkDir::new(run.join("glb"))
        .into_iter()
        .filter_map(Result::ok)
        .any(|e| e.path().extension().is_some_and(|x| x == "glb"));
    if !any_glb {
        return Err("This pack's port stopped before it built the animation sets, so there is nothing to open in \
                    Blender yet. Run step 3 again and let it finish."
            .into());
    }
    Ok(true)
}

/// no list until the pack has been retargeted (no manifest yet)
pub fn list_workbench_scenes(repo: &Path, pack_id: &str) -> Result<Vec<WorkbenchScene>, String> {
    let cfg = crate::config::load_config(repo)?;
    let run = cfg
        .get("sources")
        .and_then(|s| s.get(pack_id))
        .and_then(|s| s.get("run"))
        .and_then(|v| v.as_str());
    match run {
        Some(r) if port_finished(&crate::config::resolve_rel(repo, r))? => {}
        _ => return Ok(Vec::new()),
    }
    ensure_junctions(repo)?;
    let txt = handoff_py(
        repo,
        "stages.py",
        &["scenes".into(), "--source".into(), pack_id.into()],
    )?;
    let v: Value =
        serde_json::from_str(&txt).map_err(|e| format!("stages.py scenes gave no list: {e}"))?;
    // every scene the pack ships: editing one of ours starts here, with no retarget
    Ok(parse_scenes(&v))
}

fn find_stage(
    repo: &Path,
    pack_id: &str,
    scene: &str,
    stage: &str,
) -> Result<WorkbenchStage, String> {
    let sc = list_workbench_scenes(repo, pack_id)?
        .into_iter()
        .find(|s| s.scene == scene)
        .ok_or_else(|| format!("Scene {scene} not found"))?;
    if let Some(e) = sc.error {
        return Err(e);
    }
    sc.stages
        .into_iter()
        .find(|s| s.stage == stage)
        .ok_or_else(|| format!("Stage {stage} not found in {scene}"))
}

/// the stage's Skyrim vs ours GIF (cp77_handoff compare.py), its Blender file built first if it needs to be
pub fn compare_gif(
    repo: &Path,
    pack_id: &str,
    scene: &str,
    stage: &str,
    male: &str,
    female: &str,
) -> Result<String, String> {
    let blend = build_stage(repo, pack_id, scene, stage, male, female, false)?;
    let folder = Path::new(&blend)
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| format!("{blend} is not in a stage folder"))?;
    let out = handoff_py(
        repo,
        "compare.py",
        &[
            "--dir".into(),
            folder.to_string_lossy().to_string(),
            "--stage".into(),
            stage.into(),
        ],
    )?;
    out.lines()
        .rev()
        .find_map(|l| l.strip_prefix("gif ").map(|p| p.trim().to_string()))
        .ok_or_else(|| format!("compare.py did not say what it made:\n{out}"))
}

/// build the stage (once) on these bodies and open it in Blender; returns the .blend
pub fn open_in_blender(
    repo: &Path,
    pack_id: &str,
    scene: &str,
    stage: &str,
    male: &str,
    female: &str,
) -> Result<String, String> {
    build_stage(repo, pack_id, scene, stage, male, female, true)
}

/// build the stage, and with `gui` open Blender on it; the end-to-end test builds with no window
pub fn build_stage(
    repo: &Path,
    pack_id: &str,
    scene: &str,
    stage: &str,
    male: &str,
    female: &str,
    gui: bool,
) -> Result<String, String> {
    let st = find_stage(repo, pack_id, scene, stage)?;
    let mut args: Vec<String> = if gui { vec![] } else { vec!["--no-gui".into()] };
    args.extend([
        "open".into(),
        scene.into(),
        "--stage".into(),
        stage.into(),
        "--source".into(),
        pack_id.into(),
    ]);
    let body = body_arg(&st.roles, male, female);
    if !body.is_empty() {
        args.extend(["--body".into(), body]);
    }
    let out = handoff_py(repo, "stages.py", &args)?;
    out.lines()
        .rev()
        .find_map(|l| l.strip_prefix("open ").map(|p| p.trim().to_string()))
        .ok_or_else(|| format!("stages.py open did not say what it opened:\n{out}"))
}

/// a stage's fix: `apply` sends it back into the port (stages.py send, recorded); else a preview of what it moves
pub fn inspect_stage_edits(
    repo: &Path,
    pack_id: &str,
    scene: &str,
    stage: &str,
    male: &str,
    female: &str,
    apply: bool,
) -> Result<EditInspectResult, String> {
    let st = find_stage(repo, pack_id, scene, stage)?;
    let key = format!(
        "{}/{}",
        if male.is_empty() { "default" } else { male },
        if female.is_empty() { "default" } else { female }
    );
    let v = st
        .variants
        .get(&key)
        .filter(|v| v.has_blend)
        .ok_or_else(|| {
            format!("{scene} {stage} is not built on the {key} bodies: open it first")
        })?;
    let dir = PathBuf::from(&v.dir);
    let out = if apply {
        handoff_py(
            repo,
            "stages.py",
            &[
                "send".into(),
                "--dir".into(),
                v.dir.clone(),
                "--stage".into(),
                stage.into(),
            ],
        )?
    } else {
        handoff_py(
            repo,
            "handoff.py",
            &[
                "back".into(),
                "--dir".into(),
                dir.join(stage).to_string_lossy().to_string(),
            ],
        )?
    };
    let lines: Vec<String> = out
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty() && !l.starts_with("[handoff] read"))
        .collect();
    let json = serde_json::to_string_pretty(&lines).map_err(|e| e.to_string())?;
    fs::write(dir.join(stage).join("deltas.json"), json)
        .map_err(|e| format!("writing deltas.json: {e}"))?;
    Ok(EditInspectResult {
        stage_dir: dir.join(stage).to_string_lossy().to_string(),
        applied: apply,
        summary_lines: lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roles() -> Vec<WorkbenchRole> {
        [("man", "m"), ("man2", "m"), ("woman", "f")]
            .iter()
            .map(|(r, s)| WorkbenchRole {
                role: r.to_string(),
                sex: s.to_string(),
                clip: String::new(),
            })
            .collect()
    }

    #[test]
    fn one_body_argument_for_everyone() {
        assert_eq!(
            body_arg(&roles(), "massive", "big"),
            "man=massive,man2=massive,woman=big"
        );
        assert_eq!(body_arg(&roles(), "default", "big"), "woman=big");
        assert_eq!(body_arg(&roles(), "default", "default"), "");
    }

    #[test]
    fn a_partial_body_set_fits_no_button() {
        let b = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(a, k)| (a.to_string(), k.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        // man massive, man2 left default: not "massive/default"
        assert!(!fits(
            "massive/default",
            &b(&[("man", "massive")]),
            &roles()
        ));
        assert!(fits(
            "massive/default",
            &b(&[("man", "massive"), ("man2", "massive")]),
            &roles()
        ));
        assert!(fits("default/default", &b(&[]), &roles()));
    }

    #[test]
    fn blender_waits_for_a_finished_port() {
        let d = std::env::temp_dir().join(format!("cp77wb_finished_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("glb").join("p").join("anims").join("npc")).unwrap();
        assert!(
            !port_finished(&d).unwrap(),
            "no manifest: not ported, no list"
        );
        fs::write(d.join("manifest.json"), "[]").unwrap();
        // Lovemaking: the run stopped at the pair fit, before the sets were built
        assert!(port_finished(&d).unwrap_err().contains("Run step 3 again"));
        fs::write(
            d.join("glb")
                .join("p")
                .join("anims")
                .join("npc")
                .join("x_ma.anims.glb"),
            "g",
        )
        .unwrap();
        assert!(port_finished(&d).unwrap());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_fix_never_gets_blender_5() {
        assert!(is_blender4(
            r"C:\Program Files\Blender Foundation\Blender 4.5\blender.exe"
        ));
        assert!(!is_blender4(
            r"C:\Program Files\Blender Foundation\Blender 5.1\blender.exe"
        ));
        assert!(!is_blender4(
            r"C:\Program Files\Blender Foundation\Blender\blender.exe"
        ));
    }

    #[test]
    fn body_keys() {
        let m = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(body_key(&m(&[])).unwrap(), "default/default");
        assert_eq!(
            body_key(&m(&[("man", "massive"), ("woman", "big")])).unwrap(),
            "massive/big"
        );
        assert!(
            body_key(&m(&[("man", "big"), ("man2", "massive")])).is_none(),
            "two men on two bodies fit no button"
        );
    }

    #[test]
    fn parses_the_scene_list() {
        let d = std::env::temp_dir().join(format!("cp77wb_blender_{}", std::process::id()));
        let st = d.join("sc+man_massive").join("s1");
        fs::create_dir_all(&st).unwrap();
        fs::write(st.join("baseline.json"), "{}").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::write(st.join("scene.blend"), "b").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        // touched after the build: the save is newer than baseline.json
        fs::write(st.join("scene.blend"), "b2").unwrap();
        let list = serde_json::json!([{
            "scene": "sc",
            "kinds": {"m": ["default", "big", "massive"], "f": ["default", "big"]},
            "labels": {"s1": "speed 1"},
            "stages": {"s2": [], "s1": [{"role": "man", "sex": "m", "clip": "sc_s1_0"}]},
            "folders": [{"dir": d.join("sc+man_massive").to_string_lossy(), "bodies": {"man": "massive"}, "built": ["s1"], "sent": ["s1"]}]
        }, {"scene": "bad", "kinds": {}, "stages": {}, "folders": [], "error": "both sexes"}]);
        let s = parse_scenes(&list);
        assert_eq!(s.len(), 2);
        assert_eq!(
            s[0].stages
                .iter()
                .map(|x| x.stage.as_str())
                .collect::<Vec<_>>(),
            ["s1", "s2"]
        );
        assert_eq!(s[0].stages[0].label, "speed 1");
        assert_eq!(s[0].male_kinds, ["default", "big", "massive"]);
        let v = &s[0].stages[0].variants["massive/default"];
        assert!(
            v.has_blend && v.needs_apply && !v.applied,
            "saved after the send: pending, not applied"
        );
        assert!(!s[0].stages[1].variants["massive/default"].has_blend);
        assert_eq!(s[1].error.as_deref(), Some("both sexes"));
        let _ = fs::remove_dir_all(&d);
    }
}
