//! Retarget and package: the port's steps, called as tools/port.py calls them, one job at a time.
use crate::blender::{inspect_stage_edits, list_workbench_scenes};
use crate::config::{
    base_env, find_python, get_packs_dir, get_tool_str, get_work_dir, load_config, CREATE_NO_WINDOW,
};
use crate::localcfg;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tauri::{AppHandle, Emitter};
use walkdir::WalkDir;

/// the mod's own two packs: tools/port.py runs them its own way, so the app leaves them alone
pub const BUILTIN: [&str; 2] = ["opensex", "ostimng"];
const SCENES_REL: [&str; 8] = [
    "bin",
    "x64",
    "plugins",
    "cyber_engine_tweaks",
    "mods",
    "nightcitynet",
    "data",
    "scenes",
];

static BUSY: AtomicBool = AtomicBool::new(false);
static JOB_SEQ: AtomicU64 = AtomicU64::new(0);

/// held while a job runs: a second job is refused instead of racing the first over the same files
pub struct JobSlot;

impl JobSlot {
    pub fn take() -> Result<JobSlot, String> {
        if BUSY.swap(true, Ordering::SeqCst) {
            return Err("Another job is still running: wait for it to finish.".into());
        }
        Ok(JobSlot)
    }
}

impl Drop for JobSlot {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// a pack id as tools/port.py takes it: lower case letters, digits and _, not one of the mod's own packs
pub fn clean_pack_id(raw: &str) -> Result<String, String> {
    let id = raw.trim().to_lowercase();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("Pack ID must use letters, digits or _ only.".into());
    }
    if BUILTIN.contains(&id.as_str()) {
        return Err(format!(
            "\"{id}\" is one of NightCityNet's own packs: pick another Pack ID."
        ));
    }
    Ok(id)
}

fn new_job_id(prefix: &str) -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{prefix}_{ms}_{}", JOB_SEQ.fetch_add(1, Ordering::SeqCst))
}

#[derive(Debug, Clone, Serialize)]
pub struct JobEvent {
    pub job_id: String,
    pub kind: String,
    pub status: String,
    pub stage: String,
    pub line: Option<String>,
    pub result: Option<Value>,
    pub error: Option<String>,
}

/// one running job: where its log lines and state changes go
pub struct Job {
    /// None: no window (the end-to-end test); the lines go to stdout
    app: Option<AppHandle>,
    id: String,
    kind: &'static str,
}

impl Job {
    #[cfg(test)]
    pub fn headless(kind: &'static str) -> Job {
        Job {
            app: None,
            id: new_job_id("t"),
            kind,
        }
    }

    /// a job whose lines go to the window (None: to stdout)
    pub(crate) fn new(app: Option<AppHandle>, prefix: &str, kind: &'static str) -> Job {
        Job {
            app,
            id: new_job_id(prefix),
            kind,
        }
    }

    pub(crate) fn id(&self) -> String {
        self.id.clone()
    }
}

impl Job {
    fn send(
        &self,
        status: &str,
        stage: &str,
        line: Option<String>,
        result: Option<Value>,
        error: Option<String>,
    ) {
        let ev = JobEvent {
            job_id: self.id.clone(),
            kind: self.kind.into(),
            status: status.into(),
            stage: stage.into(),
            line,
            result,
            error,
        };
        match &self.app {
            Some(app) => {
                if let Err(e) = app.emit("job-event", ev) {
                    eprintln!("job {}: event not delivered: {e}", self.id);
                }
            }
            None => println!(
                "[{}] {}",
                ev.stage,
                ev.line.or(ev.error).unwrap_or_default()
            ),
        }
    }

    pub(crate) fn log(&self, stage: &str, line: &str) {
        self.send("running", stage, Some(line.into()), None, None);
    }

    pub(crate) fn stage(&self, stage: &str) {
        self.send("running", stage, None, None, None);
    }

    /// run a program, its output lines into the log; with `check`, a non-zero exit is an error
    pub(crate) fn run(
        &self,
        stage: &str,
        program: &str,
        args: &[String],
        cwd: &Path,
        env: &[(&str, &str)],
        check: bool,
    ) -> Result<i32, String> {
        self.log(stage, &format!("> {} {}", program, args.join(" ")));
        let mut child = Command::new(program)
            .args(args)
            .current_dir(cwd)
            .envs(base_env())
            .envs(env.iter().copied())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed starting {program}: {e}"))?;
        let stderr = child.stderr.take();
        let errs = {
            let job = Job {
                app: self.app.clone(),
                id: self.id.clone(),
                kind: self.kind,
            };
            let st = stage.to_string();
            std::thread::spawn(move || {
                if let Some(se) = stderr {
                    for line in BufReader::new(se).lines().map_while(Result::ok) {
                        job.log(&st, &line);
                    }
                }
            })
        };
        if let Some(so) = child.stdout.take() {
            for line in BufReader::new(so).lines().map_while(Result::ok) {
                self.log(stage, &line);
            }
        }
        if errs.join().is_err() {
            self.log(stage, "(the error output reader stopped early)");
        }
        let code = child
            .wait()
            .map_err(|e| format!("Failed waiting on {program}: {e}"))?
            .code()
            .unwrap_or(-1);
        if check && code != 0 {
            return Err(format!(
                "{} exited with code {code}",
                Path::new(program)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ));
        }
        Ok(code)
    }

    pub(crate) fn finish(&self, res: Result<Value, String>, done_stage: &str) {
        match res {
            Ok(v) => self.send("done", done_stage, None, Some(v), None),
            Err(e) => {
                self.log("Failed", &format!("ERROR: {e}"));
                self.send("failed", "Failed", None, None, Some(e));
            }
        }
    }
}

pub(crate) fn py_script(dir: &Path, name: &str) -> String {
    dir.join(name).to_string_lossy().to_string()
}

fn copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).map_err(|e| format!("Failed creating {}: {e}", p.display()))?;
    }
    fs::copy(src, dst)
        .map(|_| ())
        .map_err(|e| format!("Failed copying {}: {e}", src.display()))
}

fn inside(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a.starts_with(&b),
        _ => false,
    }
}

/// The selected scenes of a pack, copied with their clips into <work>\test_inputs\<pack>: the input the port
/// reads. Returns that folder and the clips a scene names that the pack does not have.
pub fn prepare_cutdown_input(
    work: &Path,
    pack_id: &str,
    pack_root: &Path,
    fmt: &str,
    scene_rel_files: &[String],
) -> Result<(PathBuf, Vec<String>), String> {
    let base = work.join("test_inputs");
    let dst_root = base.join(pack_id);
    if !pack_root.is_dir() {
        return Err(format!(
            "The pack folder {} does not exist.",
            pack_root.display()
        ));
    }
    if inside(pack_root, &base) || inside(&base, pack_root) {
        return Err(format!(
            "The pack folder {} overlaps the port's work folder {}.",
            pack_root.display(),
            base.display()
        ));
    }
    if dst_root.exists() {
        fs::remove_dir_all(&dst_root)
            .map_err(|e| format!("Failed cleaning {}: {e}", dst_root.display()))?;
    }
    fs::create_dir_all(&dst_root)
        .map_err(|e| format!("Failed creating {}: {e}", dst_root.display()))?;
    let mut missing = Vec::new();

    for rel in scene_rel_files {
        let src = pack_root.join(rel.replace('/', "\\"));
        if !src.is_file() {
            missing.push(rel.clone());
            continue;
        }
        copy_file(&src, &dst_root.join(rel.replace('/', "\\")))?;
    }

    if fmt == "ostimng" {
        let meshes = pack_root.join("meshes");
        let search_root = if meshes.is_dir() {
            meshes
        } else {
            pack_root.to_path_buf()
        };
        let mut hkx: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for e in WalkDir::new(&search_root)
            .into_iter()
            .filter_map(Result::ok)
        {
            let p = e.path();
            if e.file_type().is_file()
                && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hkx"))
            {
                if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                    hkx.entry(stem.to_lowercase())
                        .or_default()
                        .push(p.to_path_buf());
                }
            }
        }
        let mut copied = HashSet::new();
        for rel in scene_rel_files {
            let Some(j) = crate::scanner::read_json_bom(&pack_root.join(rel.replace('/', "\\")))
            else {
                continue;
            };
            let actors = j
                .get("actors")
                .and_then(|a| a.as_array())
                .map(|a| a.len())
                .unwrap_or(2)
                .max(1);
            for sp in crate::scanner::speed_list(j.get("speeds")) {
                let Some(anim) = sp
                    .get("animation")
                    .and_then(|a| a.as_str())
                    .filter(|a| !a.is_empty())
                else {
                    continue;
                };
                for ai in 0..actors {
                    let key = format!("{anim}_{ai}").to_lowercase();
                    let Some(paths) = hkx.get(&key) else {
                        missing.push(format!("{anim}_{ai}.hkx"));
                        continue;
                    };
                    for src in paths {
                        if copied.insert(src.clone()) {
                            let rel_hkx = src.strip_prefix(pack_root).map_err(|e| e.to_string())?;
                            copy_file(src, &dst_root.join(rel_hkx))?;
                        }
                    }
                }
            }
        }
        // stop here, in plain words, rather than let the port fail with "0 scenes read"
        if copied.is_empty() {
            return Err(format!(
                "None of the selected scenes has its animation files in the pack, so there is nothing to port.\n\
                 The pack ships these scenes without their clips: missing {}",
                missing.join(", ")
            ));
        }
    } else {
        for e in WalkDir::new(pack_root).into_iter().filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if e.file_type().is_file()
                && ((name.starts_with("fnis_") && name.ends_with("_list.txt"))
                    || name.ends_with(".hkx"))
            {
                let rel = e
                    .path()
                    .strip_prefix(pack_root)
                    .map_err(|e| e.to_string())?;
                copy_file(e.path(), &dst_root.join(rel))?;
            }
        }
    }

    for doc in ["LICENSE", "LICENSE.txt", "CREDITS.md"] {
        let p = pack_root.join(doc);
        if p.is_file() {
            copy_file(&p, &dst_root.join(doc))?;
        }
    }
    Ok((dst_root, missing))
}

/// the pack's source in build.local.json pointed at this input; every other key the user has there stays
pub fn update_local_source(
    repo: &Path,
    pack_id: &str,
    input_dir: &Path,
    run_dir: &Path,
    fmt: &str,
    pack_path: &str,
) -> Result<(), String> {
    let inventory = if fmt == "ostimng" {
        "ostimng"
    } else {
        "sexlab"
    };
    localcfg::update(repo, |m| {
        let src = localcfg::object(localcfg::object(m, "sources")?, pack_id)?;
        src.insert("input".into(), json!(input_dir.to_string_lossy()));
        src.entry("run")
            .or_insert_with(|| json!(run_dir.to_string_lossy()));
        src.entry("pack").or_insert_with(|| json!(pack_id));
        src.insert("inventory".into(), json!(inventory));
        // the mods-folder pack this port came from: opening that pack again finds this work (progress.rs)
        src.insert("from".into(), json!(pack_path));
        src.entry("ship_glb").or_insert(json!(false));
        Ok(())
    })
}

fn set_base_bodies(repo: &Path, pack_id: &str, base_bodies: bool) -> Result<(), String> {
    localcfg::update(repo, |m| {
        let src = m
            .get_mut("sources")
            .and_then(|s| s.get_mut(pack_id))
            .and_then(|s| s.as_object_mut())
            .ok_or_else(|| {
                format!("Pack \"{pack_id}\" has not been retargeted yet: run Retarget first.")
            })?;
        src.insert("base_bodies".into(), json!(base_bodies));
        Ok(())
    })
}

/// the run folder build.local.json names for the pack, else the port's default
fn run_dir_of(cfg: &Value, work: &Path, pack_id: &str) -> PathBuf {
    cfg.get("sources")
        .and_then(|s| s.get(pack_id))
        .and_then(|s| s.get("run"))
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| work.join("runs").join(pack_id))
}

/// the version as asked, refused when its zip exists (tools/port.py's rule: a release is never overwritten)
pub fn release_version(dist: &Path, pack_id: &str, requested: &str) -> Result<String, String> {
    let ver = if requested.trim().is_empty() {
        "0.1.0"
    } else {
        requested.trim()
    };
    if !ver
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    {
        return Err(format!(
            "Version \"{ver}\": use digits, letters and dots only (e.g. 0.1.0)."
        ));
    }
    let zip = dist.join(format!("{pack_id}-{ver}.zip"));
    if zip.exists() {
        return Err(format!(
            "{} already exists: use version {} or newer.",
            zip.display(),
            next_version(dist, pack_id)
        ));
    }
    Ok(ver.to_string())
}

/// the version the next zip of `pack_id` takes: one past the newest in dist/ (0.1.2 -> 0.1.3), 0.1.0 for the first
pub fn next_version(dist: &Path, pack_id: &str) -> String {
    let prefix = format!("{pack_id}-");
    let newest = fs::read_dir(dist)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let ver = name
                .strip_prefix(&prefix)?
                .strip_suffix(".zip")?
                .to_string();
            let nums: Vec<u64> = ver
                .split('.')
                .map(|p| p.parse().ok())
                .collect::<Option<_>>()?;
            (nums.len() == 3).then_some(nums)
        })
        .max();
    match newest {
        Some(n) => format!("{}.{}.{}", n[0], n[1], n[2] + 1),
        None => "0.1.0".into(),
    }
}

/// the pack's scene files: hand-edited once written, so packaging writes them only when there are none
pub fn scene_files_dir(packs: &Path, pack_id: &str) -> PathBuf {
    let mut p = packs.join(pack_id);
    for part in SCENES_REL {
        p.push(part);
    }
    p.join("integrations").join(pack_id)
}

fn has_files(dir: &Path) -> bool {
    fs::read_dir(dir)
        .map(|mut d| d.next().is_some())
        .unwrap_or(false)
}

pub(crate) fn python_has(py: &str, module: &str) -> bool {
    Command::new(py)
        .args(["-c", &format!("import {module}")])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub fn spawn_retarget(
    app: AppHandle,
    repo: PathBuf,
    pack_id: String,
    pack_path: String,
    fmt: String,
    scene_rel_files: Vec<String>,
    scene_ids: Vec<String>,
) -> Result<String, String> {
    let pack_id = clean_pack_id(&pack_id)?;
    let slot = JobSlot::take()?;
    let job = Job {
        app: Some(app),
        id: new_job_id("rt"),
        kind: "retarget",
    };
    let id = job.id.clone();
    std::thread::spawn(move || {
        let _slot = slot;
        let res = run_retarget(
            &job,
            repo,
            pack_id,
            pack_path,
            fmt,
            scene_rel_files,
            scene_ids,
        );
        job.finish(res, "Ready for Blender (optional) or Cook & Package");
    });
    Ok(id)
}

/// the port of the picked scenes, step by step, as the window runs it (and the end-to-end test, with no window)
pub fn run_retarget(
    job: &Job,
    repo: PathBuf,
    pack_id: String,
    pack_path: String,
    fmt: String,
    scene_rel_files: Vec<String>,
    scene_ids: Vec<String>,
) -> Result<Value, String> {
    // OpenSex is the port's own pack: ported into it, whatever the Pack ID box says
    if fmt == "opensex" {
        let anims: Vec<String> = crate::scanner::scan_pack_scenes(&repo, &pack_path, &fmt)?
            .into_iter()
            .filter(|s| scene_ids.contains(&s.id))
            .flat_map(|s| s.stages.into_iter().map(|st| st.animation))
            .collect();
        return crate::opensex::run(job, repo, pack_path, anims, scene_rel_files, scene_ids);
    }
    {
        {
            let cfg = load_config(&repo)?;
            let py = find_python();
            let rt = repo.join("tools").join("retarget");
            let work = get_work_dir(&repo, &cfg);
            let run_dir = run_dir_of(&cfg, &work, &pack_id);

            let st0 = "Preparing the selected scenes";
            job.stage(st0);
            job.log(st0, &format!("{} scene(s) into {pack_id}", scene_ids.len()));
            let (inp, missing) = prepare_cutdown_input(
                &work,
                &pack_id,
                Path::new(&pack_path),
                &fmt,
                &scene_rel_files,
            )?;
            for m in &missing {
                job.log(st0, &format!("WARNING: not in the pack: {m}"));
            }
            // the last port's files stay until the reader writes new ones: a run that fails keeps the old port
            update_local_source(&repo, &pack_id, &inp, &run_dir, &fmt, &pack_path)?;

            let st1 = "Stage 1: Reading scenes & building manifest";
            job.stage(st1);
            let (reader, flag) = if fmt == "ostimng" {
                ("skyrim_scenes_ostimng.py", "--ostimng")
            } else {
                ("skyrim_scenes_slal.py", "--input")
            };
            let mut args = vec![
                py_script(&rt, reader),
                run_dir.to_string_lossy().into(),
                flag.into(),
                inp.to_string_lossy().into(),
                "--pack".into(),
                pack_id.clone(),
            ];
            // SexLab: one file holds many scenes, so the picked ones are named, not only their files copied
            if fmt != "ostimng" {
                let list = inp.with_extension("scenes.txt");
                fs::write(&list, scene_ids.join("\n"))
                    .map_err(|e| format!("Failed writing {}: {e}", list.display()))?;
                args.extend(["--scenes".into(), list.to_string_lossy().into()]);
            }
            job.run(st1, &py, &args, &repo, &[], true)?;

            let st2 = "Stage 2: Decoding HKX & base retarget";
            job.stage(st2);
            job.run(
                st2,
                &py,
                &[
                    py_script(&rt, "skyrim_port.py"),
                    "clips".into(),
                    "--source".into(),
                    pack_id.clone(),
                ],
                &repo,
                &[],
                true,
            )?;

            // tools/port.py's pair_fit: skipped, and said, without Skyrim's bodies or scipy
            let st2b = "Stage 2b: Pair fit (hands, lips, groin)";
            job.stage(st2b);
            let mods = get_tool_str(&cfg, "skyrim_mods");
            if mods.is_empty() || !Path::new(&mods).is_dir() || !python_has(&py, "scipy") {
                job.log(st2b, "Pair fit skipped: needs scipy and skyrim_mods (CBBE, HIMBO) in the settings; pairs keep the plain fit.");
            } else {
                job.run(
                    st2b,
                    &py,
                    &[
                        py_script(&rt, "pair_reach.py"),
                        "--pack".into(),
                        pack_id.clone(),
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
                ];
                if job.run(
                    st2b,
                    &py,
                    &[py_script(&rt, "pair_batch.py"), pack_id.clone(), "4".into()],
                    &rt,
                    &env,
                    false,
                )? != 0
                {
                    job.log(st2b, &format!("WARNING: some clips failed the pair fit and keep the plain fit: logs under work\\contact\\batch\\{pack_id}"));
                }
            }

            let st3 = "Stage 3: Assembling NPC & V GLBs";
            job.stage(st3);
            job.run(
                st3,
                &py,
                &[
                    py_script(&rt, "skyrim_port.py"),
                    "glbs".into(),
                    "--source".into(),
                    pack_id.clone(),
                ],
                &repo,
                &[],
                true,
            )?;
            crate::picks::save(&repo, &pack_id, &scene_rel_files, &scene_ids)?;

            Ok(
                json!({ "pack_id": pack_id, "run_dir": run_dir.to_string_lossy(), "missing": missing }),
            )
        }
    }
}

/// every stage saved in Blender since it was built or sent, sent back into the port; the scenes they were in
pub(crate) fn apply_blender_edits(
    job: &Job,
    repo: &Path,
    pack_id: &str,
) -> Result<Vec<(String, String)>, String> {
    let st = "Using your saved Blender edits";
    job.stage(st);
    let mut sent = Vec::new();
    for sc in list_workbench_scenes(repo, pack_id)? {
        for stg in &sc.stages {
            for (key, _) in stg.variants.iter().filter(|(_, v)| v.needs_apply) {
                let (male, female) = key.split_once('/').unwrap_or(("default", "default"));
                job.log(
                    st,
                    &format!("Sending back {} {} ({key} bodies)...", sc.scene, stg.stage),
                );
                let r =
                    inspect_stage_edits(repo, pack_id, &sc.scene, &stg.stage, male, female, true)?;
                for ln in r.summary_lines {
                    job.log(st, &format!("  {ln}"));
                }
                sent.push((sc.scene.clone(), stg.stage.clone()));
            }
        }
    }
    if sent.is_empty() {
        job.log(st, "No pending Blender edits to apply.");
    }
    Ok(sent)
}

pub struct PackageArgs {
    pub pack_id: String,
    pub display_name: String,
    pub version: String,
    pub all_bodies: bool,
    pub apply_blender: bool,
}

pub fn spawn_package(app: AppHandle, repo: PathBuf, a: PackageArgs) -> Result<String, String> {
    let pack_id = clean_pack_id(&a.pack_id)?;
    let ver = release_version(&repo.join("dist"), &pack_id, &a.version)?;
    let slot = JobSlot::take()?;
    let job = Job {
        app: Some(app),
        id: new_job_id("pk"),
        kind: "package",
    };
    let id = job.id.clone();
    std::thread::spawn(move || {
        let _slot = slot;
        let res = (|| -> Result<Value, String> {
            let cfg = load_config(&repo)?;
            set_base_bodies(&repo, &pack_id, !a.all_bodies)?;
            let py = find_python();
            let rt = repo.join("tools").join("retarget");
            let ops = repo.join("tools").join("opensex");
            let port = |stage: &str, step: &str| {
                job.run(
                    stage,
                    &py,
                    &[
                        py_script(&rt, "skyrim_port.py"),
                        step.into(),
                        "--source".into(),
                        pack_id.clone(),
                    ],
                    &repo,
                    &[],
                    true,
                )
            };

            if a.apply_blender {
                apply_blender_edits(&job, &repo, &pack_id)?;
            }

            let st3 = "Stage 3: Updating GLBs (keeping Blender edits)";
            job.stage(st3);
            port(st3, "glbs")?;
            let st4 = "Stage 4: Cooking base & player .anims";
            job.stage(st4);
            port(st4, "cook")?;
            if a.all_bodies {
                let st5 = "Stage 5: The big, fat and massive bodies";
                job.stage(st5);
                port(st5, "bodies")?;
            }
            let st6 = "Stage 6: Packing animation archive";
            job.stage(st6);
            port(st6, "pack")?;

            let st7 = "Stage 7: NightCityNet scenes & workspots";
            job.stage(st7);
            let scenes = scene_files_dir(&get_packs_dir(&repo, &cfg), &pack_id);
            if has_files(&scenes) {
                job.log(st7, &format!("Kept: {} (scene files are hand-edited once written; delete the folder to rebuild them)", scenes.display()));
            } else {
                let name = if a.display_name.trim().is_empty() {
                    pack_id.clone()
                } else {
                    a.display_name.trim().to_string()
                };
                job.run(
                    st7,
                    &py,
                    &[
                        py_script(&ops, "make_integration.py"),
                        "--pack".into(),
                        pack_id.clone(),
                        "--name".into(),
                        name,
                    ],
                    &repo,
                    &[],
                    true,
                )?;
            }

            let st8 = "Stage 8: AMM poses";
            job.stage(st8);
            job.run(
                st8,
                &py,
                &[
                    py_script(&ops, "make_amm_poses.py"),
                    "--packs".into(),
                    pack_id.clone(),
                ],
                &repo,
                &[],
                true,
            )?;

            let st9 = format!("Stage 9: Packaging dist/{pack_id}-{ver}.zip");
            job.stage(&st9);
            job.run(
                &st9,
                &py,
                &[
                    py_script(&rt, "pack_release.py"),
                    ver.clone(),
                    "--packs".into(),
                    pack_id.clone(),
                ],
                &repo,
                &[],
                true,
            )?;

            let zip_path = repo.join("dist").join(format!("{pack_id}-{ver}.zip"));
            let size = fs::metadata(&zip_path)
                .map_err(|e| format!("The zip was not written ({}): {e}", zip_path.display()))?
                .len();
            Ok(json!({
                "pack_id": pack_id,
                "version": ver,
                "zip_path": zip_path.to_string_lossy(),
                "zip_name": format!("{pack_id}-{ver}.zip"),
                "size_mb": ((size as f64) / (1024.0 * 1024.0) * 100.0).round() / 100.0,
            }))
        })();
        job.finish(res, "Complete");
    });
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_box_offers_one_that_is_free() {
        let d = dir("nextver");
        assert_eq!(next_version(&d, "p"), "0.1.0");
        for z in [
            "p-0.1.0.zip",
            "p-0.1.2.zip",
            "p-0.1.10.zip",
            "pq-0.9.0.zip",
            "p-x.zip",
        ] {
            fs::write(d.join(z), "").unwrap();
        }
        let v = next_version(&d, "p");
        assert_eq!(v, "0.1.11");
        assert!(release_version(&d, "p", &v).is_ok());
        assert!(release_version(&d, "p", "0.1.0").is_err());
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cp77wb_pipe_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn pack_ids() {
        assert_eq!(clean_pack_id(" My_Pack2 ").unwrap(), "my_pack2");
        for bad in ["", "..", "a/b", "a b", "opensex", "OStimNG"] {
            assert!(clean_pack_id(bad).is_err(), "{bad:?} must be refused");
        }
    }

    #[test]
    fn one_job_at_a_time() {
        let a = JobSlot::take().unwrap();
        assert!(JobSlot::take().is_err());
        drop(a);
        assert!(JobSlot::take().is_ok());
    }

    #[test]
    fn job_ids_differ() {
        assert_ne!(new_job_id("rt"), new_job_id("rt"));
    }

    #[test]
    fn version_is_never_bumped() {
        let d = dir("ver");
        assert_eq!(release_version(&d, "p", "").unwrap(), "0.1.0");
        fs::write(d.join("p-0.1.0.zip"), "").unwrap();
        assert!(release_version(&d, "p", "0.1.0").is_err());
        assert_eq!(release_version(&d, "p", "0.2.0").unwrap(), "0.2.0");
        assert!(release_version(&d, "p", "..\\x").is_err());
    }

    #[test]
    fn source_update_keeps_the_users_keys() {
        let d = dir("src");
        fs::write(
            d.join("build.local.json"),
            r#"{"sources":{"p":{"run":"R","link":"L","base_bodies":true}}}"#,
        )
        .unwrap();
        update_local_source(
            &d,
            "p",
            Path::new("IN"),
            Path::new("OTHER"),
            "sexlab",
            "MODS",
        )
        .unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(d.join("build.local.json")).unwrap()).unwrap();
        let s = &v["sources"]["p"];
        assert_eq!(s["input"], "IN");
        assert_eq!(s["run"], "R", "an existing run folder is kept");
        assert_eq!(s["link"], "L");
        assert_eq!(s["base_bodies"], true);
        assert_eq!(s["inventory"], "sexlab");
    }

    #[test]
    fn base_bodies_needs_the_source() {
        let d = dir("bb");
        assert!(set_base_bodies(&d, "p", true).is_err());
    }

    #[test]
    fn cutdown_refuses_an_overlapping_pack() {
        let d = dir("cut");
        let work = d.join("work");
        let pack = work.join("test_inputs").join("p");
        fs::create_dir_all(&pack).unwrap();
        fs::write(pack.join("keep.txt"), "x").unwrap();
        assert!(prepare_cutdown_input(&work, "p", &pack, "sexlab", &[]).is_err());
        assert!(
            pack.join("keep.txt").is_file(),
            "the pack's own files must not be deleted"
        );
    }

    #[test]
    fn cutdown_copies_and_names_missing_clips() {
        let d = dir("cut2");
        let pack = d.join("pack");
        let scenes = pack
            .join("SKSE")
            .join("Plugins")
            .join("OStim")
            .join("scenes");
        let anims = pack
            .join("meshes")
            .join("actors")
            .join("character")
            .join("animations")
            .join("x");
        fs::create_dir_all(&scenes).unwrap();
        fs::create_dir_all(&anims).unwrap();
        fs::write(
            scenes.join("s.json"),
            r#"{"actors":[{},{}],"speeds":[{"animation":"A"}]}"#,
        )
        .unwrap();
        fs::write(anims.join("a_0.hkx"), "h").unwrap();
        let (out, missing) = prepare_cutdown_input(
            &d.join("work"),
            "p",
            &pack,
            "ostimng",
            &["SKSE/Plugins/OStim/scenes/s.json".into()],
        )
        .unwrap();
        assert!(out
            .join("SKSE")
            .join("Plugins")
            .join("OStim")
            .join("scenes")
            .join("s.json")
            .is_file());
        assert!(out
            .join("meshes")
            .join("actors")
            .join("character")
            .join("animations")
            .join("x")
            .join("a_0.hkx")
            .is_file());
        assert_eq!(missing, vec!["A_1.hkx".to_string()]);

        // a scene whose clips the pack does not ship at all (Delta of Venus' MistressTender-12): refused before the port
        fs::write(
            scenes.join("gone.json"),
            r#"{"actors":[{},{}],"speeds":{"medium":{"animation":"Gone"}}}"#,
        )
        .unwrap();
        let err = prepare_cutdown_input(
            &d.join("work"),
            "p",
            &pack,
            "ostimng",
            &["SKSE/Plugins/OStim/scenes/gone.json".into()],
        )
        .unwrap_err();
        assert!(err.contains("Gone_0.hkx"), "{err}");
    }

    #[test]
    fn scene_folder_path() {
        let p = scene_files_dir(Path::new("P"), "x");
        assert!(p.ends_with(
            r"x\bin\x64\plugins\cyber_engine_tweaks\mods\nightcitynet\data\scenes\integrations\x"
        ));
    }
}
