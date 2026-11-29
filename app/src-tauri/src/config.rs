use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize)]
pub struct HealthInfo {
    pub ok: bool,
    pub blender: String,
    pub skyrim_mods: String,
    pub game: String,
    pub checks: Vec<String>,
}

/// Where the port, cp77_handoff and Tenour's tools are.
#[derive(Debug, Clone)]
pub struct Roots {
    pub port: PathBuf,
    pub handoff: PathBuf,
    pub tenour: PathBuf,
}

static ROOTS: std::sync::OnceLock<Roots> = std::sync::OnceLock::new();

/// set once at start by find_roots; main() stops with a message box before any command when that fails
pub fn roots() -> Result<&'static Roots, String> {
    ROOTS
        .get()
        .ok_or_else(|| "the tool folders were not found at start".to_string())
}

fn is_port(dir: &Path) -> bool {
    dir.join("tools").join("port.py").is_file() && dir.join("build.json").is_file()
}

/// workbench.json in the exe's folder or any folder above it: {"port", "handoff", "tenour"}, with the folder it
/// is in (its relative paths are from there). A file that is not valid JSON is an error, not skipped.
fn read_workbench_json() -> Result<(Value, PathBuf), String> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        let mut cur = exe.parent().map(|p| p.to_path_buf());
        while let Some(d) = cur {
            cur = d.parent().map(|p| p.to_path_buf());
            dirs.push(d);
        }
    }
    for d in dirs {
        let f = d.join("workbench.json");
        if f.is_file() {
            let txt =
                fs::read_to_string(&f).map_err(|e| format!("reading {}: {e}", f.display()))?;
            let v = serde_json::from_str::<Value>(txt.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{} is not valid JSON: {e}", f.display()))?;
            return Ok((v, d));
        }
    }
    Ok((Value::Null, PathBuf::new()))
}

fn given(env_key: &str, json: &Value, base: &Path, key: &str) -> Option<PathBuf> {
    if let Some(v) = std::env::var(env_key).ok().filter(|s| !s.is_empty()) {
        return Some(PathBuf::from(v));
    }
    json.get(key)
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| resolve_rel(base, s))
}

/// Each path from CP77_ANIMPORT / CP77_HANDOFF / TENOUR, else workbench.json, else found: the bundle's layout
/// (all inside the port), then the workspace's (cyberpunk_animport, cp77_handoff, tenour_unicorn side by side).
pub fn find_roots() -> Result<Roots, String> {
    let (json, base) = read_workbench_json()?;
    let port = match given("CP77_ANIMPORT", &json, &base, "port") {
        Some(p) if is_port(&p) => p,
        Some(p) => {
            return Err(format!(
                "no tools\\port.py and build.json in {}",
                p.display()
            ))
        }
        None => find_repo_root()?,
    };
    let bundle = port.join("CyberpunkBlenderWorkflow");
    let side = port
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| port.clone());
    let pick = |inside: PathBuf, beside: PathBuf| if inside.is_dir() { inside } else { beside };
    let handoff = given("CP77_HANDOFF", &json, &base, "handoff")
        .unwrap_or_else(|| pick(bundle.join("cp77_handoff"), side.join("cp77_handoff")));
    let motion = |root: PathBuf| root.join("tenour_unicorn").join("source").join("motion");
    let tenour = given("TENOUR", &json, &base, "tenour")
        .unwrap_or_else(|| pick(motion(bundle.clone()), motion(side.clone())));
    // the Blender fix needs both; the rest of the app works without them, so only a wrong given path is refused
    for (what, p, env) in [
        ("cp77_handoff", &handoff, "CP77_HANDOFF"),
        ("Tenour's tools", &tenour, "TENOUR"),
    ] {
        let set = std::env::var(env).is_ok()
            || json
                .get(if env == "TENOUR" { "tenour" } else { "handoff" })
                .is_some();
        if set && !p.is_dir() {
            return Err(format!(
                "{what} not found at {} (set by {env} or workbench.json)",
                p.display()
            ));
        }
    }
    let r = Roots {
        port,
        handoff,
        tenour,
    };
    let _ = ROOTS.set(r.clone());
    Ok(r)
}

/// The port from the exe's or the working folder upward, either as the root itself or as a cyberpunk_animport in it.
pub fn find_repo_root() -> Result<PathBuf, String> {
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            starts.push(p.to_path_buf());
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }

    for start in starts {
        let mut cur: Option<&Path> = Some(&start);
        while let Some(dir) = cur {
            if is_port(dir) {
                return Ok(dir.to_path_buf());
            }
            if is_port(&dir.join("cyberpunk_animport")) {
                return Ok(dir.join("cyberpunk_animport"));
            }
            cur = dir.parent();
        }
    }
    Err("cyberpunk_animport not found: set CP77_ANIMPORT or \"port\" in workbench.json beside the exe".into())
}

fn merge_json(a: &mut Value, b: &Value) {
    if let (Some(am), Some(bm)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in bm {
            if let Some(existing) = am.get_mut(k) {
                if existing.is_object() && v.is_object() {
                    merge_json(existing, v);
                    continue;
                }
            }
            am.insert(k.clone(), v.clone());
        }
    }
}

pub fn load_config(repo: &Path) -> Result<Value, String> {
    let base_txt = fs::read_to_string(repo.join("build.json"))
        .map_err(|e| format!("Failed reading build.json: {e}"))?;
    let mut cfg: Value =
        serde_json::from_str(&base_txt).map_err(|e| format!("Invalid build.json: {e}"))?;

    let local_path = repo.join("build.local.json");
    if local_path.is_file() {
        let local_txt = fs::read_to_string(&local_path)
            .map_err(|e| format!("Failed reading build.local.json: {e}"))?;
        let local_val: Value = serde_json::from_str(&local_txt)
            .map_err(|e| format!("Invalid build.local.json: {e}"))?;
        merge_json(&mut cfg, &local_val);
    }
    Ok(cfg)
}

pub fn resolve_rel(repo: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        repo.join(p)
    }
}

pub fn get_tool_str(cfg: &Value, key: &str) -> String {
    cfg.get("tools")
        .and_then(|t| t.get(key))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub fn get_packs_dir(repo: &Path, cfg: &Value) -> PathBuf {
    let raw = cfg
        .get("packs")
        .and_then(|v| v.as_str())
        .unwrap_or("../CyberpunkAnimations");
    resolve_rel(repo, raw)
}

pub fn get_work_dir(repo: &Path, cfg: &Value) -> PathBuf {
    let raw = cfg
        .get("work")
        .and_then(|v| v.as_str())
        .unwrap_or("tools/retarget/work");
    resolve_rel(repo, raw)
}

pub fn find_python() -> String {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        for ver in ["Python312", "Python311", "Python313"] {
            let p = PathBuf::from(&local)
                .join("Programs")
                .join("Python")
                .join(ver)
                .join("python.exe");
            if p.is_file() {
                return p.to_string_lossy().to_string();
            }
        }
    }
    "python".to_string()
}

pub fn find_blender(repo: &Path) -> String {
    if let Ok(cfg) = load_config(repo) {
        let configured = get_tool_str(&cfg, "blender");
        if !configured.is_empty() && Path::new(&configured).is_file() {
            return configured;
        }
    }
    for k in ["BLENDER45", "BLENDER"] {
        if let Ok(v) = std::env::var(k) {
            if Path::new(&v).is_file() {
                return v;
            }
        }
    }
    for candidate in [
        repo.join("tools").join("blender").join("blender.exe"),
        repo.join("third_party").join("blender").join("blender.exe"),
        PathBuf::from(r"C:\Program Files\Blender Foundation\Blender 4.5\blender.exe"),
        PathBuf::from(r"C:\Program Files\Blender Foundation\Blender\blender.exe"),
    ] {
        if candidate.is_file() {
            return candidate.to_string_lossy().to_string();
        }
    }
    String::new()
}

pub fn base_env() -> HashMap<String, String> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let dotnet = PathBuf::from(profile).join(".dotnet");
        if dotnet.is_dir() {
            // Windows names it Path outside a Unix shell: a second "PATH" key holding only .dotnet replaced it
            // for every child (git not found by the OpenSex reader)
            let key = env
                .keys()
                .find(|k| k.eq_ignore_ascii_case("PATH"))
                .cloned()
                .unwrap_or_else(|| "PATH".into());
            let cur = env.get(&key).cloned().unwrap_or_default();
            let dn = dotnet.to_string_lossy().to_string();
            if !cur.to_lowercase().contains(&dn.to_lowercase()) {
                env.insert(key, format!("{dn};{cur}"));
            }
        }
    }
    env.insert("PYTHONUNBUFFERED".into(), "1".into());
    env
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct ToolSettings {
    pub game: String,
    pub skyrim_mods: String,
    pub wolvenkit: String,
    pub wolvenkit_cook: String,
    pub hkxc: String,
    pub blender_hkx: String,
    pub blender: String,
    pub packs: String,
}

/// the settings as build.local.json holds them, not resolved: a save writes back exactly what the user sees
pub fn get_settings(repo: &Path) -> Result<ToolSettings, String> {
    let cfg = load_config(repo)?;
    Ok(ToolSettings {
        game: get_tool_str(&cfg, "game"),
        skyrim_mods: get_tool_str(&cfg, "skyrim_mods"),
        wolvenkit: get_tool_str(&cfg, "wolvenkit"),
        wolvenkit_cook: get_tool_str(&cfg, "wolvenkit_cook"),
        hkxc: get_tool_str(&cfg, "hkxc"),
        blender_hkx: get_tool_str(&cfg, "blender_hkx"),
        blender: get_tool_str(&cfg, "blender"),
        packs: cfg
            .get("packs")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
    })
}

/// the changed fields into build.local.json; a cleared field is removed (back to build.json's or found);
/// a field equal to build.json's own value is not copied into the local file
pub fn save_settings(repo: &Path, s: ToolSettings) -> Result<HealthInfo, String> {
    let base: Value = fs::read_to_string(repo.join("build.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let default_of = |k: &str| {
        base.get("tools")
            .and_then(|t| t.get(k))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    };
    let packs_default = base
        .get("packs")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    crate::localcfg::update(repo, |m| {
        let tools = crate::localcfg::object(m, "tools")?;
        for (k, v) in [
            ("game", &s.game),
            ("skyrim_mods", &s.skyrim_mods),
            ("wolvenkit", &s.wolvenkit),
            ("wolvenkit_cook", &s.wolvenkit_cook),
            ("hkxc", &s.hkxc),
            ("blender_hkx", &s.blender_hkx),
            ("blender", &s.blender),
        ] {
            let v = v.trim();
            if v.is_empty() || v == default_of(k) {
                tools.remove(k);
            } else {
                tools.insert(k.into(), serde_json::json!(v));
            }
        }
        let p = s.packs.trim();
        if p.is_empty() || p == packs_default {
            m.remove("packs");
        } else {
            m.insert("packs".into(), serde_json::json!(p));
        }
        Ok(())
    })?;
    check_health(repo)
}

/// tools/port.py setup: finds what it can and writes it into build.local.json. Exit 1 means "still missing
/// something", which the health check then lists; anything else is a failure, shown with its output.
pub fn auto_detect_setup(repo: &Path) -> Result<ToolSettings, String> {
    let py = find_python();
    let out = Command::new(&py)
        .arg(repo.join("tools").join("port.py"))
        .arg("setup")
        .current_dir(repo)
        .envs(base_env())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not run Python ({py}): {e}"))?;
    if !matches!(out.status.code(), Some(0) | Some(1)) {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let tail: String = text
            .chars()
            .rev()
            .take(1500)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        return Err(format!("port.py setup failed:\n{tail}"));
    }
    get_settings(repo)
}

pub fn check_health(repo: &Path) -> Result<HealthInfo, String> {
    let cfg = load_config(repo)?;
    let py = find_python();
    let port_py = repo.join("tools").join("port.py");
    let mut cmd = Command::new(&py);
    cmd.arg(&port_py)
        .arg("check")
        .current_dir(repo)
        .envs(base_env())
        .creation_flags(CREATE_NO_WINDOW);

    let out = cmd
        .output()
        .map_err(|e| format!("Failed running port.py check: {e}"))?;
    // stderr too: a traceback or a missing module is why a check failed
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let checks: Vec<String> = text
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    Ok(HealthInfo {
        ok: out.status.success(),
        blender: find_blender(repo),
        skyrim_mods: get_tool_str(&cfg, "skyrim_mods"),
        game: get_tool_str(&cfg, "game"),
        checks,
    })
}

#[cfg(test)]
mod path_tests {
    /// the app started from Explorer has Path, not PATH: the children must still find git and python
    #[test]
    fn the_childrens_path_keeps_the_users() {
        let env = super::base_env();
        let keys: Vec<_> = env
            .keys()
            .filter(|k| k.eq_ignore_ascii_case("PATH"))
            .collect();
        assert_eq!(keys.len(), 1, "two PATH keys: {keys:?}");
        let p = env[keys[0]].to_lowercase();
        let mine = std::env::var("PATH").unwrap_or_default().to_lowercase();
        let first = mine.split(';').find(|s| !s.is_empty()).unwrap_or("");
        assert!(p.contains(first), "the user's PATH was dropped: {p}");
    }
}
