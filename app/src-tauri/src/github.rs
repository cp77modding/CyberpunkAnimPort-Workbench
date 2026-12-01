//! Where a pull request goes and where its branch is pushed, for the animations repo clone (docs/fix-and-send.md):
//! a maintainer pushes to our repo itself; anyone else pushes to their fork ("origin") and the pull request goes to
//! ours ("upstream"). Shown on the edit screen, and set up from there.
use crate::config::{base_env, CREATE_NO_WINDOW};
use crate::edit_pack::{animations_repo, git, slug_of};
use serde::Serialize;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

/// where a pull request is made: the remote it goes to and the one its branch is pushed to
pub struct Remotes {
    /// the remote the pull request goes to: "upstream" in a fork's clone, else "origin"
    pub target: String,
    pub target_slug: String,
    /// owner/name the branch is pushed to (always the "origin" remote)
    pub push_slug: String,
}

impl Remotes {
    /// gh's --head: a fork's branch is named by its owner
    pub fn head(&self, branch: &str) -> String {
        if self.push_slug == self.target_slug {
            branch.to_string()
        } else {
            format!(
                "{}:{branch}",
                self.push_slug.split('/').next().unwrap_or("")
            )
        }
    }
}

fn slug_of_remote(top: &Path, name: &str) -> Option<String> {
    git(top, &["remote", "get-url", name], &[])
        .ok()
        .and_then(|u| slug_of(&u))
}

pub fn remotes(top: &Path) -> Result<Remotes, String> {
    let push_slug = slug_of_remote(top, "origin")
        .ok_or("the animations clone's origin is not a GitHub repo")?;
    Ok(match slug_of_remote(top, "upstream") {
        Some(up) => Remotes {
            target: "upstream".into(),
            target_slug: up,
            push_slug,
        },
        None => Remotes {
            target: "origin".into(),
            target_slug: push_slug.clone(),
            push_slug,
        },
    })
}

fn gh(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("gh")
        .args(args)
        .current_dir(dir)
        .envs(base_env())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("the GitHub CLI (gh) is not installed: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[derive(Serialize, Debug, Default)]
pub struct GitHubStatus {
    /// the clone of the animations repo
    pub clone: String,
    /// the GitHub account gh is logged in as; empty when it is not
    pub user: String,
    /// where the pull request goes (owner/name)
    pub target: String,
    /// where its branch is pushed (owner/name)
    pub push: String,
    /// "fork": pushed to the user's fork; "direct": the user may push to our repo; "needs_fork": neither yet;
    /// "no_login": gh is missing or logged out
    pub mode: String,
    /// what is wrong, in words, when mode is not ready
    pub note: String,
}

pub fn status(repo: &Path, pack: &str) -> Result<GitHubStatus, String> {
    let (top, _) = animations_repo(repo, pack)?;
    let mut s = GitHubStatus {
        clone: top.to_string_lossy().into(),
        ..Default::default()
    };
    match gh(&top, &["api", "user", "--jq", ".login"]) {
        Ok(u) => s.user = u,
        Err(e) => {
            s.mode = "no_login".into();
            s.note = format!("Not logged in to GitHub: run `gh auth login` ({e})");
            return Ok(s);
        }
    }
    let r = remotes(&top)?;
    s.target = r.target_slug.clone();
    s.push = r.push_slug.clone();
    if r.push_slug != r.target_slug {
        s.mode = "fork".into();
        return Ok(s);
    }
    let can = gh(
        &top,
        &[
            "api",
            &format!("repos/{}", r.push_slug),
            "--jq",
            ".permissions.push",
        ],
    );
    if can.as_deref() == Ok("true") {
        s.mode = "direct".into();
    } else {
        s.mode = "needs_fork".into();
        s.note = format!(
            "{} cannot push to {}: set up your fork to send pull requests",
            s.user, r.push_slug
        );
    }
    Ok(s)
}

/// the user's fork of the clone's repo, made (or found) on GitHub: the clone's origin becomes the fork and our repo
/// "upstream"
pub fn fork(repo: &Path, pack: &str) -> Result<GitHubStatus, String> {
    let (top, _) = animations_repo(repo, pack)?;
    if slug_of_remote(&top, "upstream").is_some() {
        return status(repo, pack);
    }
    gh(
        &top,
        &["repo", "fork", "--remote", "--remote-name", "origin"],
    )
    .map_err(|e| format!("gh repo fork failed: {e}"))?;
    status(repo, pack)
}

#[cfg(test)]
mod tests {
    use super::Remotes;

    #[test]
    fn a_forks_branch_is_named_by_its_owner() {
        let mine = Remotes {
            target: "origin".into(),
            target_slug: "a/x".into(),
            push_slug: "a/x".into(),
        };
        assert_eq!(mine.head("b"), "b");
        let fork = Remotes {
            target: "upstream".into(),
            target_slug: "a/x".into(),
            push_slug: "me/x".into(),
        };
        assert_eq!(fork.head("b"), "me:b");
    }

    /// the real clone, read only
    #[test]
    fn the_clone_says_where_a_pr_goes() {
        let repo = crate::config::find_roots().expect("repo").port;
        let s = super::status(&repo, "opensex").expect("status");
        println!("{s:?}");
        assert!(!s.mode.is_empty());
    }
}
