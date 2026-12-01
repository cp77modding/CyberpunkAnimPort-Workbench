#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod blender;
mod config;
mod e2e;
mod edit_pack;
mod github;
mod localcfg;
mod picks;
mod pipeline;
mod progress;
mod scanner;
mod source;

use std::path::PathBuf;
use std::process::Command;
use tauri::{AppHandle, State};

struct AppState {
    repo: PathBuf,
}

#[tauri::command(async)]
fn get_health(state: State<'_, AppState>) -> Result<config::HealthInfo, String> {
    config::check_health(&state.repo)
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Result<config::ToolSettings, String> {
    config::get_settings(&state.repo)
}

#[tauri::command(async)]
fn save_settings(
    state: State<'_, AppState>,
    settings: config::ToolSettings,
) -> Result<config::HealthInfo, String> {
    config::save_settings(&state.repo, settings)
}

#[tauri::command(async)]
fn auto_detect_setup(state: State<'_, AppState>) -> Result<config::ToolSettings, String> {
    config::auto_detect_setup(&state.repo)
}

/// one of our packs' last step: the edited sets cooked into it; with `pr`, a pull request of them too
#[tauri::command]
fn finish_edit(
    app: AppHandle,
    state: State<AppState>,
    pack: String,
    pr: bool,
    title: String,
) -> Result<String, String> {
    let title = if title.trim().is_empty() {
        format!("{pack}: animations edited in Blender")
    } else {
        title.trim().to_string()
    };
    edit_pack::spawn(Some(app), state.repo.clone(), pack, pr, title)
}

/// one of our packs' scenes and how they lead into each other, for the graph before Blender
#[tauri::command(async)]
fn pack_scene_graph(
    state: State<'_, AppState>,
    pack: String,
) -> Result<Vec<edit_pack::GraphScene>, String> {
    edit_pack::scene_graph(&state.repo, &pipeline::pack_id(&pack)?)
}

/// who the user is on GitHub, where their pull request goes and where it is pushed from
#[tauri::command(async)]
fn github_status(state: State<'_, AppState>, pack: String) -> Result<github::GitHubStatus, String> {
    github::status(&state.repo, &pipeline::pack_id(&pack)?)
}

/// the user's fork of the animations repo, made and set as the clone's origin (ours becomes upstream)
#[tauri::command(async)]
fn github_fork(state: State<'_, AppState>, pack: String) -> Result<github::GitHubStatus, String> {
    github::fork(&state.repo, &pipeline::pack_id(&pack)?)
}

/// the packs in our animations repo that ship their GLBs, so can be edited
#[tauri::command(async)]
fn list_edit_packs(state: State<'_, AppState>) -> Result<Vec<edit_pack::EditPack>, String> {
    edit_pack::list(&state.repo)
}

#[tauri::command]
fn get_source(state: State<AppState>) -> Result<source::Source, String> {
    source::get(&state.repo)
}

/// save the source; a Git one is cloned or updated now. Returns the folder the Packs screen will read
#[tauri::command(async)]
fn set_source(state: State<'_, AppState>, src: source::Source) -> Result<String, String> {
    if src.kind == "ours" {
        source::save(&state.repo, &src)?;
        let cfg = config::load_config(&state.repo)?;
        return Ok(config::get_packs_dir(&state.repo, &cfg)
            .to_string_lossy()
            .to_string());
    }
    if src.kind == "local" && !std::path::Path::new(src.path.trim()).is_dir() {
        return Err(format!("{} is not a folder", src.path));
    }
    if src.kind == "git" {
        let _slot = pipeline::JobSlot::take()?;
        source::sync(&state.repo, &src.url)?;
    }
    source::save(&state.repo, &src)?;
    Ok(source::packs_dir(&state.repo)?
        .to_string_lossy()
        .to_string())
}

#[tauri::command(async)]
fn list_packs(state: State<'_, AppState>) -> Result<Vec<scanner::PackInfo>, String> {
    scanner::scan_packs(&state.repo)
}

#[tauri::command(async)]
fn list_pack_scenes(
    state: State<'_, AppState>,
    path: String,
    fmt: String,
) -> Result<Vec<scanner::SceneInfo>, String> {
    scanner::scan_pack_scenes(&state.repo, &path, &fmt)
}

/// earlier work on the pack at `path`: its ports and the Blender stages edited from them, newest first
#[tauri::command(async)]
fn find_progress(
    state: State<'_, AppState>,
    path: String,
    default_id: String,
) -> Result<Vec<progress::Progress>, String> {
    let work = config::roots()?.handoff.join("work");
    progress::find_progress(&state.repo, &work, &path, &default_id)
}

/// delete one earlier port of a pack: its run, its Blender stages, its build.local.json source
#[tauri::command(async)]
fn clean_up_progress(state: State<'_, AppState>, pack_id: String) -> Result<(), String> {
    let work = config::roots()?.handoff.join("work");
    progress::clean_up(&state.repo, &work, &pack_id)
}

/// the scene ids `pack_id` already holds from the pack at `path`: the list ticks them
#[tauri::command(async)]
fn get_held_scenes(
    state: State<'_, AppState>,
    pack_id: String,
    path: String,
) -> Result<Vec<String>, String> {
    picks::held(&state.repo, &pack_id, &path)
}

/// the version the next zip of `pack_id` takes, for the Version box
#[tauri::command(async)]
fn get_next_version(state: State<'_, AppState>, pack_id: String) -> Result<String, String> {
    Ok(pipeline::next_version(
        &state.repo.join("dist"),
        &pipeline::clean_pack_id(&pack_id)?,
    ))
}

#[tauri::command]
fn start_retarget(
    app: AppHandle,
    state: State<AppState>,
    pack_id: String,
    pack_path: String,
    format: String,
    scene_rel_files: Vec<String>,
    scene_ids: Vec<String>,
) -> Result<String, String> {
    if scene_rel_files.is_empty() {
        return Err("Select at least one animation.".into());
    }
    pipeline::spawn_retarget(
        app,
        state.repo.clone(),
        pack_id,
        pack_path,
        format,
        scene_rel_files,
        scene_ids,
    )
}

#[tauri::command(async)]
fn get_workbench(
    state: State<'_, AppState>,
    pack_id: String,
) -> Result<Vec<blender::WorkbenchScene>, String> {
    blender::list_workbench_scenes(&state.repo, &pipeline::pack_id(&pack_id)?)
}

// (async): runs off the window's thread, so a minute-long build does not freeze the app
#[tauri::command(async)]
fn open_in_blender(
    state: State<'_, AppState>,
    pack_id: String,
    scene: String,
    stage: String,
    male_body: String,
    female_body: String,
) -> Result<String, String> {
    let _slot = pipeline::JobSlot::take()?;
    blender::open_in_blender(
        &state.repo,
        &pipeline::pack_id(&pack_id)?,
        &scene,
        &stage,
        &male_body,
        &female_body,
    )
}

/// stop the GIF being rendered: its script and the Blender it started end, and compare_gif answers "Stopped."
#[tauri::command]
fn stop_gif() -> bool {
    blender::stop_running()
}

/// Skyrim's bodies on the original clips beside ours, rendered as a GIF and opened in the viewer; returns its path
#[tauri::command(async)]
fn compare_gif(
    state: State<'_, AppState>,
    pack_id: String,
    scene: String,
    stage: String,
    male_body: String,
    female_body: String,
) -> Result<String, String> {
    let _slot = pipeline::JobSlot::take()?;
    let gif = blender::compare_gif(
        &state.repo,
        &pipeline::pack_id(&pack_id)?,
        &scene,
        &stage,
        &male_body,
        &female_body,
    )?;
    Command::new("explorer.exe")
        .arg(&gif)
        .spawn()
        .map_err(|e| format!("Failed opening {gif}: {e}"))?;
    Ok(gif)
}

#[tauri::command(async)]
fn check_stage_edits(
    state: State<'_, AppState>,
    pack_id: String,
    scene: String,
    stage: String,
    male_body: String,
    female_body: String,
    apply: bool,
) -> Result<blender::EditInspectResult, String> {
    let _slot = pipeline::JobSlot::take()?;
    blender::inspect_stage_edits(
        &state.repo,
        &pipeline::pack_id(&pack_id)?,
        &scene,
        &stage,
        &male_body,
        &female_body,
        apply,
    )
}

#[tauri::command]
fn start_package(
    app: AppHandle,
    state: State<AppState>,
    pack_id: String,
    display_name: String,
    version: String,
    all_bodies: bool,
    apply_blender: bool,
) -> Result<String, String> {
    pipeline::spawn_package(
        app,
        state.repo.clone(),
        pipeline::PackageArgs {
            pack_id,
            display_name,
            version,
            all_bodies,
            apply_blender,
        },
    )
}

#[tauri::command]
fn open_dist_folder(state: State<AppState>) -> Result<(), String> {
    let dist = state.repo.join("dist");
    std::fs::create_dir_all(&dist).map_err(|e| e.to_string())?;
    Command::new("explorer.exe")
        .arg(dist)
        .spawn()
        .map_err(|e| format!("Failed opening Explorer: {e}"))?;
    Ok(())
}

/// a Windows message box: the app has no window yet when it cannot start
fn fatal(msg: &str) -> ! {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    let wide = |s: &str| {
        s.encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<u16>>()
    };
    let (text, caption) = (wide(msg), wide("CyberpunkAnimPort"));
    // SAFETY: both strings are NUL-terminated UTF-16 that outlive the call; 0x10 = MB_ICONERROR
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x10) };
    eprintln!("{msg}");
    std::process::exit(1)
}

fn main() {
    let repo = match config::find_roots() {
        Ok(r) => r.port,
        Err(e) => fatal(&format!("Cannot start: {e}")),
    };
    tauri::Builder::default()
        .manage(AppState { repo })
        .invoke_handler(tauri::generate_handler![
            get_health,
            get_settings,
            save_settings,
            auto_detect_setup,
            finish_edit,
            stop_gif,
            list_edit_packs,
            pack_scene_graph,
            github_status,
            github_fork,
            get_source,
            set_source,
            list_packs,
            list_pack_scenes,
            find_progress,
            clean_up_progress,
            get_held_scenes,
            get_next_version,
            start_retarget,
            get_workbench,
            open_in_blender,
            check_stage_edits,
            compare_gif,
            start_package,
            open_dist_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running CyberpunkAnimPort");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_native_scanner_and_workbench() {
        let repo = config::find_roots().expect("repo root").port;
        let cfg = config::load_config(&repo).expect("config");
        assert!(
            cfg.get("tools").is_some(),
            "config should have tools section"
        );

        let packs = scanner::scan_skyrim_mods(&repo).expect("scan_packs");
        // every pack: the scene list (the port's readers) shows exactly what its card counted. Anub's once
        // listed 0 of 256, Nibbles' 242 files showed as fewer merged scenes.
        for p in &packs {
            let scenes = scanner::scan_pack_scenes(&repo, &p.path, &p.format)
                .unwrap_or_else(|e| panic!("{}: {e}", p.path));
            assert_eq!(
                scenes.len(),
                p.scene_count,
                "{} ({}): listed vs counted",
                p.path,
                p.format
            );
        }

        let wb =
            blender::list_workbench_scenes(&repo, "__nonexistent_pack__").expect("empty workbench");
        assert!(wb.is_empty());
    }

    /// every transition's next scene is in its pack's list, so ticking the walk-in can tick it (Delta of Venus'
    /// goto-b, ported alone, walked forward and snapped back)
    #[test]
    fn a_transition_names_a_next_scene_the_list_has() {
        let repo = config::find_roots().expect("repo root").port;
        let mut seen = 0;
        for p in scanner::scan_skyrim_mods(&repo).expect("scan_packs") {
            let scenes = scanner::scan_pack_scenes(&repo, &p.path, &p.format)
                .unwrap_or_else(|e| panic!("{}: {e}", p.path));
            for s in scenes.iter().filter(|s| s.next.is_some()) {
                // a next scene in another pack (Lovemaking's walk-ins go into OStim's own) cannot be ticked here
                let n = s.next.as_deref().unwrap();
                seen += usize::from(scenes.iter().any(|x| x.id == n));
            }
            if p.name.starts_with("Delta of Venus") {
                let g = scenes
                    .iter()
                    .find(|s| s.id == "FG3D-FFM_GoToMistressTenderB")
                    .expect("goto-b");
                assert_eq!(g.next.as_deref(), Some("FG3D-FFM_Mistress3P-01"));
            }
        }
        assert!(
            seen > 0,
            "no transition in any pack: the check checked nothing"
        );
    }

    /// what the screen lets you pick, the run must take: every pack, every scene the list greys out is refused by
    /// the cut-down copy, and a spread of the pickable ones goes through. Delta of Venus' MistressTender-12 (no clips
    /// in the pack) was pickable and the run failed; a SexLab click picked every scene of its file.
    #[test]
    fn what_you_can_pick_is_what_ports() {
        let repo = config::find_roots().expect("repo root").port;
        let work = std::env::temp_dir().join(format!("cp77wb_pick_{}", std::process::id()));
        for p in scanner::scan_skyrim_mods(&repo).expect("scan_packs") {
            let scenes = scanner::scan_pack_scenes(&repo, &p.path, &p.format)
                .unwrap_or_else(|e| panic!("{}: {e}", p.path));
            let keys: std::collections::HashSet<_> = scenes.iter().map(|s| &s.key).collect();
            assert_eq!(
                keys.len(),
                scenes.len(),
                "{}: two scenes share a key",
                p.name
            );
            let (bad, good): (Vec<_>, Vec<_>) = scenes.iter().partition(|s| !s.why_not.is_empty());
            let step = (good.len() / 3).max(1);
            let picks = bad
                .iter()
                .map(|s| (s, false))
                .chain(good.iter().step_by(step).take(3).map(|s| (s, true)));
            for (s, ok) in picks {
                if s.error.is_some() {
                    continue; // the reader cannot read it: never sent
                }
                let r = pipeline::prepare_cutdown_input(
                    &work,
                    "pick_test",
                    std::path::Path::new(&p.path),
                    &p.format,
                    &s.rel_files,
                );
                assert_eq!(
                    r.is_ok(),
                    ok,
                    "{} / {}: greyed out = {}, run said {:?}",
                    p.name,
                    s.id,
                    !ok,
                    r.err()
                );
            }
        }
        let _ = std::fs::remove_dir_all(&work);
    }
}
