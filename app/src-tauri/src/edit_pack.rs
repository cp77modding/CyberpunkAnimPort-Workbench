//! Editing a pack we already ship (docs/edit-our-packs.md): the packs of the animations repo
//! (cp77modding/CyberpunkAnimations) that ship their GLBs, and the last step: Update package locally, or that and a
//! pull request of the edited sets.
use crate::config::{
    base_env, find_python, get_packs_dir, load_config, resolve_rel, CREATE_NO_WINDOW,
};
use crate::pipeline::{py_script, Job};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) fn git(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .envs(base_env())
        .envs(env.iter().copied())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {} failed:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

#[derive(Serialize, Debug)]
pub struct EditPack {
    /// the port source id (build.json "sources")
    pub id: String,
    pub path: String,
    pub glbs: usize,
    /// the port run is on this PC, so the Blender page has its scenes
    pub run_ready: bool,
}

/// our packs that can be edited: a port source whose pack folder ships its GLBs
pub fn list(repo: &Path) -> Result<Vec<EditPack>, String> {
    let cfg = load_config(repo)?;
    let packs = get_packs_dir(repo, &cfg);
    let mut out = Vec::new();
    for (id, src) in cfg["sources"].as_object().into_iter().flatten() {
        let Some(folder) = src["pack"].as_str() else {
            continue;
        };
        let dir = packs.join(folder);
        let glb = dir.join("glb");
        if !glb.is_dir() {
            continue;
        }
        let glbs = walkdir::WalkDir::new(&glb)
            .into_iter()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".glb"))
            .count();
        let run = resolve_rel(repo, src["run"].as_str().unwrap_or(""));
        out.push(EditPack {
            id: id.clone(),
            path: dir.to_string_lossy().to_string(),
            glbs,
            run_ready: run.join("manifest.json").is_file(),
        });
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// the repo a pack is in, and the pack's folder in it
pub(crate) fn animations_repo(repo: &Path, pack_id: &str) -> Result<(PathBuf, String), String> {
    let cfg = load_config(repo)?;
    // "pack" is a folder name under "packs"
    let pack = get_packs_dir(repo, &cfg).join(
        cfg["sources"][pack_id]["pack"]
            .as_str()
            .ok_or_else(|| format!("build.json has no pack folder for {pack_id}"))?,
    );
    let top = PathBuf::from(git(&pack, &["rev-parse", "--show-toplevel"], &[])?.trim());
    let rel = pack
        .canonicalize()
        .ok()
        .and_then(|p| {
            p.strip_prefix(top.canonicalize().ok()?)
                .ok()
                .map(Path::to_path_buf)
        })
        .ok_or_else(|| format!("{} is not inside {}", pack.display(), top.display()))?
        .to_string_lossy()
        .replace('\\', "/");
    Ok((top, rel))
}

/// the pack's files that differ from the repo's last commit: (path from the repo root, deleted)
pub(crate) fn changed_files(top: &Path, rel: &str) -> Result<Vec<(String, bool)>, String> {
    let out = git(
        top,
        &["status", "--porcelain", "-uall", "-z", "--", rel],
        &[],
    )?;
    let mut res = Vec::new();
    let mut it = out.split('\0').filter(|l| !l.is_empty());
    while let Some(l) = it.next() {
        if l.len() <= 3 {
            continue;
        }
        let xy = &l[..2];
        // a rename or copy is followed by its source path: that path is deleted by a rename
        if xy.contains('R') || xy.contains('C') {
            if let Some(src) = it.next() {
                if xy.contains('R') {
                    res.push((src.to_string(), true));
                }
            }
        }
        res.push((l[3..].to_string(), xy.contains('D')));
    }
    Ok(res)
}

/// the animations repo's default branch on GitHub
fn default_branch(top: &Path, remote: &str) -> Result<String, String> {
    let head = git(top, &["ls-remote", "--symref", remote, "HEAD"], &[])?;
    head.lines()
        .find_map(|l| l.strip_prefix("ref: refs/heads/"))
        .and_then(|l| l.split_whitespace().next())
        .map(str::to_string)
        .ok_or_else(|| "could not tell the animations repo's default branch".to_string())
}

/// the pack's files the local commits changed against `from` (remote/branch): (path, deleted)
fn committed_since(top: &Path, rel: &str, from: &str) -> Result<Vec<(String, bool)>, String> {
    let out = git(
        top,
        &["diff", "--name-status", "-z", from, "HEAD", "--", rel],
        &[],
    )?;
    let mut res = Vec::new();
    let mut it = out.split('\0').filter(|l| !l.is_empty());
    while let Some(st) = it.next() {
        let Some(p) = it.next() else { break };
        if st.starts_with('R') || st.starts_with('C') {
            let Some(to) = it.next() else { break };
            if st.starts_with('R') {
                res.push((p.to_string(), true));
            }
            res.push((to.to_string(), false));
        } else {
            res.push((p.to_string(), st.starts_with('D')));
        }
    }
    Ok(res)
}

/// the clip families of a --sets file ("opensex\anims\npc\stasta_ma.anims" -> "stasta")
fn families_of(sets: &str) -> Vec<String> {
    let mut out: Vec<String> = sets
        .lines()
        .filter_map(|l| l.trim().rsplit(['/', '\\']).next())
        .filter_map(|f| f.trim_end_matches(".anims").split('_').next())
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect();
    out.sort();
    out.dedup();
    out
}

/// a pack file the cook of these families writes: one of their .anims or glbs; never the archive, which is packed
/// from the whole local pack
fn of_sets(path: &str, families: &[String]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    // only the animation glbs: the cooked .anims and the archive are rebuilt from them at release; never a picture
    name.ends_with(".anims.glb")
        && families
            .iter()
            .any(|f| name.starts_with(&format!("{f}_")) || name.starts_with(&format!("{f}.")))
}

/// the stages edited in Blender (sent back now or before): (scene folder, stage, scene)
fn edited_stages(repo: &Path, pack_id: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut out = Vec::new();
    for sc in crate::blender::list_workbench_scenes(repo, pack_id)? {
        for st in &sc.stages {
            for v in st.variants.values().filter(|v| v.applied || v.needs_apply) {
                out.push((v.dir.clone(), st.stage.clone(), sc.scene.clone()));
            }
        }
    }
    Ok(out)
}

/// owner/name of a GitHub remote URL (https or ssh)
pub(crate) fn slug_of(remote: &str) -> Option<String> {
    let r = remote.trim().trim_end_matches('/').trim_end_matches(".git");
    let mut parts = r.rsplit(['/', ':']);
    let name = parts.next().filter(|s| !s.is_empty())?;
    let owner = parts.next().filter(|s| !s.is_empty())?;
    Some(format!("{owner}/{name}"))
}

/// the animation sets an edited stage's people play (stages.json's "set"), as the port's --sets file lists them
fn sets_of(stages: &[(String, String, String)]) -> Result<Vec<String>, String> {
    let mut sets = std::collections::BTreeSet::new();
    for (dir, stage, _) in stages {
        let p = Path::new(dir).join("stages.json");
        let txt = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let s: Value = serde_json::from_str(&txt).map_err(|e| format!("{}: {e}", p.display()))?;
        for x in s["stages"][stage].as_array().into_iter().flatten() {
            if let Some(set) = x["set"].as_str() {
                sets.insert(set.to_string());
            }
        }
    }
    Ok(sets.into_iter().collect())
}

pub fn spawn(
    app: Option<tauri::AppHandle>,
    repo: PathBuf,
    pack: String,
    pr: bool,
    title: String,
) -> Result<String, String> {
    let slot = crate::pipeline::JobSlot::take()?;
    let job = Job::new(app, "edit", "package");
    let id = job.id();
    std::thread::spawn(move || {
        let _slot = slot;
        let res = finish(&job, &repo, &pack, pr, &title);
        job.finish(res, "Complete");
    });
    Ok(id)
}

pub(crate) fn finish(
    job: &Job,
    repo: &Path,
    pack: &str,
    pr: bool,
    title: &str,
) -> Result<Value, String> {
    let py = find_python();
    let rt = repo.join("tools").join("retarget");
    let cfg = load_config(repo)?;
    let run = resolve_rel(repo, cfg["sources"][pack]["run"].as_str().unwrap_or(""));
    crate::pipeline::apply_blender_edits(job, repo, pack)?;
    let edited = edited_stages(repo, pack)?;
    if edited.is_empty() {
        return Err("No stage was edited in Blender: there is nothing to update.".into());
    }
    // only the edited sets are cooked: the rest of the pack stays as shipped
    let sets = run.join("edit_sets.txt");
    let names = sets_of(&edited)?;
    if names.is_empty() {
        // an empty --sets file would cook the whole pack
        return Err(
            "The edited stages name no animation set in stages.json: nothing to cook.".into(),
        );
    }
    fs::write(&sets, names.join("\n")).map_err(|e| e.to_string())?;
    let only = sets.to_string_lossy().to_string();
    for (st, step) in [
        ("Updating GLBs (keeping Blender edits)", "glbs"),
        ("Cooking .anims", "cook"),
        ("The big, fat and massive bodies", "bodies"),
        ("Packing the opensex archive", "pack"),
    ] {
        job.stage(st);
        let args = vec![
            py_script(&rt, "skyrim_port.py"),
            step.into(),
            "--source".into(),
            pack.into(),
            "--sets".into(),
            only.clone(),
        ];
        job.run(st, &py, &args, repo, &[], true)?;
    }
    let (top, rel) = animations_repo(repo, pack)?;
    // only the edited sets' files and the archive: the checkout's other changes stay out of a pull request
    let families = families_of(&fs::read_to_string(&sets).map_err(|e| e.to_string())?);
    let changed: Vec<(String, bool)> = changed_files(&top, &rel)?
        .into_iter()
        .filter(|(p, _)| of_sets(p, &families))
        .collect();
    if !pr {
        return Ok(
            json!({ "pack_id": pack, "local": true, "changed": changed.len(),
                          "folder": top.join(&rel).to_string_lossy() }),
        );
    }
    // committed here but never pushed: GitHub lacks it as much as an uncommitted change
    let mut changed = changed;
    let rm = crate::github::remotes(&top)?;
    let base = default_branch(&top, &rm.target)?;
    git(&top, &["fetch", "-q", &rm.target, &base], &[])?;
    for (p, d) in committed_since(&top, &rel, &format!("{}/{base}", rm.target))? {
        if of_sets(&p, &families) && !changed.iter().any(|(q, _)| *q == p) {
            changed.push((p, d));
        }
    }
    if changed.is_empty() {
        return Err(format!(
            "The {pack} pack did not change: there is nothing to send."
        ));
    }
    let url = make_pr(job, &top, &changed, &edited, title)?;
    Ok(json!({ "pack_id": pack, "pr_url": url, "changed": changed.len() }))
}

/// a branch with the changed files (no pictures: the scenes are explicit, GitHub is not the place), made in a worktree of its own (the user's checkout keeps the local
/// update and its branch), pushed, and a pull request opened on it
fn make_pr(
    job: &Job,
    top: &Path,
    changed: &[(String, bool)],
    edited: &[(String, String, String)],
    title: &str,
) -> Result<String, String> {
    let st = "Creating the pull request";
    job.stage(st);
    // a fork's clone pushes to the fork (origin) and asks our repo (upstream); a maintainer's, both origin
    let rm = crate::github::remotes(top)?;
    let base = default_branch(top, &rm.target)?;
    git(top, &["fetch", "-q", &rm.target, &base], &[])?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let branch = format!("opensex-edit-{stamp}");
    let wt = std::env::temp_dir().join(format!("ncn_pr_{stamp}"));
    let wts = wt.to_string_lossy().to_string();
    // LFS files stay pointers in the worktree: only the changed ones are copied in whole
    let skip = [("GIT_LFS_SKIP_SMUDGE", "1")];
    let from = format!("{}/{base}", rm.target);
    git(
        top,
        &["worktree", "add", "-q", "-b", &branch, &wts, &from],
        &skip,
    )?;
    let res = (|| -> Result<String, String> {
        let mut touched: Vec<&str> = Vec::new();
        for (path, deleted) in changed {
            let dst = wt.join(path);
            if *deleted {
                match fs::remove_file(&dst) {
                    Ok(()) => touched.push(path),
                    // not on the base branch either: nothing to delete
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(format!("{path}: {e}")),
                }
                continue;
            }
            touched.push(path);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p).map_err(|e| e.to_string())?;
            }
            fs::copy(top.join(path), &dst).map_err(|e| format!("{path}: {e}"))?;
        }
        let mut body =
            format!("{title}\n\nEdited in Blender with CyberpunkAnimPort-Workbench. Stages:\n\n");
        for (_, stage, scene) in edited {
            body += &format!("- {scene} {stage}\n");
        }
        // only the copied paths: nothing else of the worktree can ride along
        let mut add = vec!["add", "-A", "--"];
        add.extend(touched.iter().copied());
        git(&wt, &add, &skip)?;
        if git(&wt, &["diff", "--cached", "--quiet"], &skip).is_ok() {
            return Err(format!(
                "The edited sets already match {from}: there is nothing to send."
            ));
        }
        git(&wt, &["commit", "-q", "-m", title], &skip)?;
        job.log(st, &format!("Pushing {branch} to {}...", rm.push_slug));
        git(&wt, &["push", "-q", "-u", "origin", &branch], &skip)?;
        let head = rm.head(&branch);
        let out = Command::new("gh")
            .args([
                "pr",
                "create",
                "--repo",
                &rm.target_slug,
                "--base",
                &base,
                "--head",
                &head,
                "--title",
                title,
                "--body",
                &body,
            ])
            .current_dir(&wt)
            .envs(base_env())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("gh (GitHub CLI) is not installed: {e}"))?;
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_string();
            // no pull request: the pushed branch would sit on GitHub with nothing pointing at it
            return Err(match git(&wt, &["push", "-q", "origin", "--delete", &branch], &skip) {
                Ok(_) => format!("gh pr create failed (the branch {branch} was deleted again):\n{why}"),
                Err(e) => format!(
                    "gh pr create failed, and the pushed branch {branch} could not be deleted ({e}):\n{why}"
                ),
            });
        }
        let url = String::from_utf8_lossy(&out.stdout).trim().to_string();
        job.log(st, &format!("Pull request: {url}"));
        Ok(url)
    })();
    if let Err(e) = git(top, &["worktree", "remove", "--force", &wts], &[]) {
        job.log(
            st,
            &format!("WARNING: the worktree {wts} was not removed: {e}"),
        );
    }
    // the local branch is only the push's: kept, it piles up one per attempt
    if let Err(e) = git(top, &["branch", "-D", &branch], &[]) {
        job.log(
            st,
            &format!("WARNING: the branch {branch} was not deleted: {e}"),
        );
    }
    res
}

#[cfg(test)]
mod tests {
    /// listed: the packs shipping GLBs, each with some
    #[test]
    fn the_editable_packs_are_the_ones_shipping_glbs() {
        let repo = crate::config::find_roots().expect("repo").port;
        let packs = super::list(&repo).expect("list");
        assert!(packs.iter().any(|p| p.id == "opensex"), "{packs:?}");
        for p in &packs {
            assert!(p.glbs > 0, "{} has no GLBs", p.id);
        }
    }

    /// an editable pack opens on the Blender page with its scenes: the name check lets our own packs through
    #[test]
    fn our_pack_opens_with_its_scenes() {
        let repo = crate::config::find_roots().expect("repo").port;
        let id = crate::pipeline::pack_id("opensex").expect("our pack refused");
        assert!(crate::pipeline::clean_pack_id("opensex").is_err());
        let page = crate::blender::list_workbench_scenes(&repo, &id).expect("the Blender page");
        assert!(page.len() > 50, "only {} scenes", page.len());
    }

    #[test]
    fn a_remote_names_its_repo() {
        for r in [
            "https://github.com/cp77modding/CyberpunkAnimations.git",
            "https://github.com/cp77modding/CyberpunkAnimations/",
            "git@github.com:cp77modding/CyberpunkAnimations.git",
        ] {
            assert_eq!(
                super::slug_of(r).as_deref(),
                Some("cp77modding/CyberpunkAnimations"),
                "{r}"
            );
        }
        assert_eq!(super::slug_of("nothing"), None);
    }

    /// the pack's changed files, as the PR copies them: the user's real animations repo, read only
    #[test]
    fn the_pack_lists_its_changed_files() {
        let repo = crate::config::find_roots().expect("repo").port;
        let (top, rel) = super::animations_repo(&repo, "opensex").expect("animations repo");
        assert_eq!(rel, "opensex");
        for (p, _) in super::changed_files(&top, &rel).expect("status") {
            assert!(p.starts_with("opensex/"), "{p} is outside the pack");
        }
    }

    /// everything a pull request does short of the push: the edited stages, the cook, the files it would carry.
    /// Writes the user's animations checkout, so run by hand only
    #[test]
    #[ignore]
    fn a_pr_dry_run() {
        let repo = crate::config::find_roots().expect("repo").port;
        for s in super::edited_stages(&repo, "opensex").expect("stages") {
            println!("edited {s:?}");
        }
        let job = crate::pipeline::Job::new(None, "edit", "package");
        let r = super::finish(&job, &repo, "opensex", false, "dry run").expect("update");
        println!("result {r}");
        let (top, rel) = super::animations_repo(&repo, "opensex").expect("animations repo");
        let cfg = crate::config::load_config(&repo).unwrap();
        let run =
            crate::config::resolve_rel(&repo, cfg["sources"]["opensex"]["run"].as_str().unwrap());
        let fam = super::families_of(&std::fs::read_to_string(run.join("edit_sets.txt")).unwrap());
        for (p, d) in super::changed_files(&top, &rel).unwrap() {
            if super::of_sets(&p, &fam) {
                println!("pr carries {p}{}", if d { " (deleted)" } else { "" });
            }
        }
    }

    /// the whole Create PR, push and pull request included: run by hand only
    #[test]
    #[ignore]
    fn a_real_pr() {
        let repo = crate::config::find_roots().expect("repo").port;
        let job = crate::pipeline::Job::new(None, "edit", "package");
        let r = super::finish(
            &job,
            &repo,
            "opensex",
            true,
            "Blender edits: stasta, stakne",
        )
        .expect("pr");
        println!("result {r}");
    }

    #[test]
    fn a_pr_carries_only_the_edited_sets() {
        let fam = super::families_of(
            "opensex\\anims\\npc\\stasta_ma.anims\nopensex/anims/npc/kneafo_wa.anims\n",
        );
        let solo = super::families_of("x/solo.anims\n");
        assert_eq!(solo, ["solo"]);
        assert!(super::of_sets(
            "opensex/glb/opensex/anims/npc/solo.anims.glb",
            &solo
        ));
        assert_eq!(fam, ["kneafo", "stasta"]);
        assert!(!super::of_sets(
            "opensex/depot/opensex/anims/man_big/stasta_ma_man_big.anims",
            &fam
        ));
        assert!(!super::of_sets(
            "opensex/archive/pc/mod/opensex.archive",
            &fam
        ));
        assert!(!super::of_sets(
            "opensex/glb/opensex/anims/npc/3plying_ma.anims.glb",
            &fam
        ));
        assert!(!super::of_sets("opensex/scene-list.json", &fam));
        assert!(super::of_sets(
            "opensex/glb/opensex/anims/player/stasta_pma.anims.glb",
            &fam
        ));
        assert!(super::of_sets(
            "opensex/glb/opensex/anims/npc/stasta_ma.anims.glb",
            &fam
        ));
        assert!(!super::of_sets("opensex/glb/stasta_ma.gif", &fam));
        assert!(!super::of_sets("opensex/glb/stasta_ma.png", &fam));
        // a family is never a prefix of a longer one
        let kne = super::families_of("opensex\\anims\\npc\\kne_ma.anims");
        assert!(!super::of_sets(
            "opensex/glb/opensex/anims/npc/knelyb_ma.anims.glb",
            &kne
        ));
    }
}

/// one scene of a pack's scenes.json, for the scene graph: where it leads, and its Blender page names
#[derive(Serialize, Debug)]
pub struct GraphScene {
    pub id: String,
    /// the graph's selection key
    pub key: String,
    pub name: String,
    /// navigations and auto-advance destinations
    pub goes: Vec<String>,
    /// the Blender page's scene names its animations make (clip bases: _Sx-Kiss_S1 -> sx-kiss)
    pub pages: Vec<String>,
    /// why it cannot be ticked (a hub or redirect with no animation of its own); empty when it can
    pub why_not: String,
}

pub fn scene_graph(repo: &Path, pack: &str) -> Result<Vec<GraphScene>, String> {
    let cfg = load_config(repo)?;
    let folder = cfg["sources"][pack]["pack"]
        .as_str()
        .ok_or_else(|| format!("build.json has no pack folder for {pack}"))?;
    let p = get_packs_dir(repo, &cfg).join(folder).join("scenes.json");
    let txt = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let all: Value = serde_json::from_str(&txt).map_err(|e| format!("{}: {e}", p.display()))?;
    let stage = regex::Regex::new(r"(_a\d+)?_s\d+$").map_err(|e| e.to_string())?;
    let on_page: Vec<String> = crate::blender::list_workbench_scenes(repo, pack)?
        .into_iter()
        .map(|s| s.scene)
        .collect();
    let mut out = Vec::new();
    for s in all.as_array().ok_or("scenes.json is not a list")? {
        let id = s["id"].as_str().unwrap_or_default().to_string();
        let anims = s["anims"].as_array().cloned().unwrap_or_default();
        let mut goes: Vec<String> = s["goes"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(anims.iter().map(|a| &a["dest"]))
            .filter_map(|v| v.as_str().map(String::from))
            .collect();
        goes.dedup();
        // OpenSex names a stage's clip by "id", OStim NG by "animation"; SexLab lists each actor's in "events"
        // (B_B_3pFFMCG_A1_S1)
        let mut pages: Vec<String> = anims
            .iter()
            .flat_map(|a| {
                a["id"]
                    .as_str()
                    .into_iter()
                    .chain(a["animation"].as_str())
                    .chain(
                        a["events"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|e| e.as_str()),
                    )
            })
            .map(|a| {
                let a = a.trim_start_matches('_').to_lowercase();
                stage.replace(&a, "").to_string()
            })
            .filter(|a| on_page.contains(a))
            .collect();
        pages.sort();
        pages.dedup();
        let why_not = if pages.is_empty() {
            "No animation of its own (a hub or a redirect): nothing to edit in Blender".to_string()
        } else {
            String::new()
        };
        out.push(GraphScene {
            key: id.clone(),
            name: s["name"].as_str().unwrap_or(&id).to_string(),
            id,
            goes,
            pages,
            why_not,
        });
    }
    // a scene the port restored from older OpenSex is on the Blender page but not in scenes.json: a box of its own
    let named: std::collections::HashSet<String> =
        out.iter().flat_map(|s| s.pages.iter().cloned()).collect();
    for sc in on_page {
        if !named.contains(&sc) {
            out.push(GraphScene {
                id: sc.clone(),
                key: sc.clone(),
                name: format!("{sc} (restored, not in scenes.json)"),
                goes: Vec::new(),
                pages: vec![sc],
                why_not: String::new(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod graph_tests {
    /// every pack of ours opens: its graph and its Blender page read without an error
    #[test]
    fn every_pack_of_ours_opens() {
        let repo = crate::config::find_roots().expect("repo").port;
        for p in super::list(&repo).expect("packs") {
            let g = super::scene_graph(&repo, &p.id);
            let page = crate::blender::list_workbench_scenes(&repo, &p.id);
            println!(
                "{}: graph {:?}, page {:?}",
                p.id,
                g.as_ref().map(|g| g.len()),
                page.as_ref().map(|p| p.len())
            );
            let g = g.unwrap_or_else(|e| panic!("{} graph: {e}", p.id));
            page.unwrap_or_else(|e| panic!("{} page: {e}", p.id));
            // a pack whose scenes all read as hubs could not be edited at all (billyy's SexLab "events")
            assert!(
                g.iter()
                    .any(|s| s.why_not.is_empty() && !s.name.contains("restored")),
                "{}: no scene opens",
                p.id
            );
        }
    }

    /// every scene the Blender page lists is reachable from the graph: ticking a box can show any of them
    #[test]
    fn the_graph_names_the_blender_pages_scenes() {
        let repo = crate::config::find_roots().expect("repo").port;
        let g = super::scene_graph(&repo, "opensex").expect("graph");
        assert!(
            g.iter().map(|s| s.goes.len()).sum::<usize>() > 100,
            "hardly any links"
        );
        // a box that can be ticked opens something on the Blender page; one that cannot says why
        for s in &g {
            assert_eq!(s.pages.is_empty(), !s.why_not.is_empty(), "{}", s.id);
        }
        assert_eq!(g.iter().filter(|s| !s.why_not.is_empty()).count(), 14);
        let named: std::collections::HashSet<_> =
            g.iter().flat_map(|s| s.pages.iter().cloned()).collect();
        let page = crate::blender::list_workbench_scenes(&repo, "opensex").expect("page");
        let missing: Vec<_> = page
            .iter()
            .filter(|s| !named.contains(&s.scene))
            .map(|s| &s.scene)
            .collect();
        assert!(
            missing.is_empty(),
            "{} of {} not in the graph: {missing:?}",
            missing.len(),
            page.len()
        );
    }
}

#[cfg(test)]
mod ui_data {
    /// the backend's answers for the UI check (tools/ui_check): `cargo test dump_ui_data -- --ignored`
    #[test]
    #[ignore]
    fn dump_ui_data() {
        let repo = crate::config::find_roots().expect("repo").port;
        // UI_PACK: the pack whose graph and page the screens get (default opensex)
        let pack = std::env::var("UI_PACK").unwrap_or_else(|_| "opensex".into());
        let mut v = serde_json::json!({
            "get_source": crate::source::get(&repo).unwrap(),
            "list_edit_packs": super::list(&repo).unwrap(),
            "pack_scene_graph": super::scene_graph(&repo, &pack).unwrap(),
            "get_workbench": crate::blender::list_workbench_scenes(&repo, &pack).unwrap(),
            "github_status": crate::github::status(&repo, &pack).unwrap(),
        });
        // UI_SCAN: a Skyrim pack folder, whose scene list the port screen gets (every pack it opens shows it)
        if let Ok(scan) = std::env::var("UI_SCAN") {
            v["list_packs"] =
                serde_json::to_value(crate::scanner::scan_packs(&repo).unwrap()).unwrap();
            let fmt = if std::path::Path::new(&scan).join("SKSE").is_dir() {
                "ostimng"
            } else {
                "sexlab"
            };
            v["list_pack_scenes"] =
                serde_json::to_value(crate::scanner::scan_pack_scenes(&repo, &scan, fmt).unwrap())
                    .unwrap();
        }
        let out = std::env::var("UI_DATA").expect("UI_DATA");
        std::fs::write(out, serde_json::to_string(&v).unwrap()).unwrap();
    }
}
