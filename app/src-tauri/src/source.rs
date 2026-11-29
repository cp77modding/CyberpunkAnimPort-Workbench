//! Where the Packs screen reads packs from: a Git repo (cloned, then updated, under the work folder) or a local
//! folder. Kept in build.local.json as `workbench_source`; with none, the local folder is the Skyrim mods folder.
use crate::config::{get_tool_str, get_work_dir, load_config};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const OPENSEX_GIT: &str = "https://github.com/VersuchDrei/OpenSex.git";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Source {
    /// "git" or "local"
    pub kind: String,
    pub url: String,
    pub path: String,
}

/// the saved source, else the Skyrim mods folder
pub fn get(repo: &Path) -> Result<Source, String> {
    let cfg = load_config(repo)?;
    let mods = get_tool_str(&cfg, "skyrim_mods");
    let saved = cfg.get("workbench_source");
    let s = |k: &str| {
        saved
            .and_then(|v| v.get(k))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    // with none saved: our own packs, to edit
    let kind = match s("kind").as_str() {
        "git" => "git",
        "local" => "local",
        _ => "ours",
    };
    Ok(Source {
        kind: kind.into(),
        url: if s("url").is_empty() {
            OPENSEX_GIT.into()
        } else {
            s("url")
        },
        path: if s("path").is_empty() {
            mods
        } else {
            s("path")
        },
    })
}

pub fn save(repo: &Path, s: &Source) -> Result<(), String> {
    if !["git", "local", "ours"].contains(&s.kind.as_str()) {
        return Err(format!("unknown source kind {}", s.kind));
    }
    crate::localcfg::update(repo, |m| {
        m.insert(
            "workbench_source".into(),
            json!({"kind": s.kind, "url": s.url.trim(), "path": s.path.trim()}),
        );
        Ok(())
    })
}

/// the clone of `url` under the work folder: sources/<repo name>
pub fn clone_dir(repo: &Path, url: &str) -> Result<PathBuf, String> {
    let cfg = load_config(repo)?;
    let name = url
        .trim()
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':'])
        .next()
        .filter(|n| !n.is_empty() && !n.contains(['\\', '.']))
        .ok_or_else(|| format!("{url} does not end in a repo name"))?
        .to_string();
    Ok(get_work_dir(repo, &cfg).join("sources").join(name))
}

fn git(args: &[&str], dir: &Path) -> Result<String, String> {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("git is not installed or not on PATH: {e}"))?;
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() {
        return Err(format!("git {} failed:\n{}", args.join(" "), all.trim()));
    }
    Ok(all)
}

/// clone the repo, or bring an existing clone up to date; returns the folder
pub fn sync(repo: &Path, url: &str) -> Result<PathBuf, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("enter a Git URL".into());
    }
    let dir = clone_dir(repo, url)?;
    if dir.join(".git").is_dir() {
        git(&["pull", "--ff-only"], &dir)?;
    } else {
        let parent = dir.parent().ok_or("no work folder")?;
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        git(
            &["clone", "--depth", "1", url, &dir.to_string_lossy()],
            parent,
        )?; // the latest only: a full history is 357 MB
    }
    Ok(dir)
}

/// the folder the Packs screen reads: the clone (as it is, never fetched here) or the local folder
pub fn packs_dir(repo: &Path) -> Result<PathBuf, String> {
    let s = get(repo)?;
    if s.kind == "git" {
        let d = clone_dir(repo, &s.url)?;
        if !d.is_dir() {
            return Err(format!(
                "{} is not downloaded yet: press Download on the Source screen",
                s.url
            ));
        }
        Ok(d)
    } else {
        Ok(PathBuf::from(s.path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clone_is_named_after_its_repo() {
        let repo = crate::config::find_roots().expect("repo").port;
        for url in [
            "https://github.com/VersuchDrei/OpenSex.git",
            "https://github.com/VersuchDrei/OpenSex/",
            "git@github.com:VersuchDrei/OpenSex.git",
        ] {
            let d = clone_dir(&repo, url).unwrap();
            assert_eq!(d.file_name().unwrap(), "OpenSex", "{url}");
            assert_eq!(d.parent().unwrap().file_name().unwrap(), "sources");
        }
        assert!(clone_dir(&repo, "https://github.com/").is_err());
        assert!(clone_dir(&repo, "..").is_err());
    }
}

#[cfg(test)]
mod e2e {
    /// downloads OpenSex from GitHub, then updates it: a network run, so not part of `cargo test`
    #[test]
    #[ignore = "end to end: downloads from GitHub"]
    fn e2e_git_source_downloads_then_updates() {
        let repo = crate::config::find_roots().expect("repo").port;
        let d = super::sync(&repo, super::OPENSEX_GIT).expect("clone");
        assert!(d.join("meshes").is_dir(), "{} has no meshes", d.display());
        super::sync(&repo, super::OPENSEX_GIT).expect("update");
    }
}
