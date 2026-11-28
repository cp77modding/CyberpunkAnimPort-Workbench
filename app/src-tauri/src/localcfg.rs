//! build.local.json, the port's per-machine settings: every write goes through `update`, one at a time,
//! changing only the keys it names and keeping the rest of the user's file.
use serde_json::{json, Map, Value};
use std::fs;
use std::path::Path;
use std::sync::Mutex;

static WRITE: Mutex<()> = Mutex::new(());

/// read the file (an empty object when missing), let `f` change it, write it back
pub fn update<T>(
    repo: &Path,
    f: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
) -> Result<T, String> {
    let _held = WRITE.lock().unwrap_or_else(|e| e.into_inner());
    let path = repo.join("build.local.json");
    let mut cur: Value = if path.is_file() {
        let txt =
            fs::read_to_string(&path).map_err(|e| format!("reading {}: {e}", path.display()))?;
        let txt = txt.trim_start_matches('\u{feff}');
        if txt.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str(txt)
                .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?
        }
    } else {
        json!({})
    };
    let obj = cur
        .as_object_mut()
        .ok_or_else(|| format!("{} must hold a JSON object {{...}}", path.display()))?;
    let out = f(obj)?;
    let txt = serde_json::to_string_pretty(&cur).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, format!("{txt}\n")).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| format!("writing {}: {e}", path.display()))?;
    Ok(out)
}

/// the object under `key`, made when missing; an error when it is something else
pub fn object<'a>(
    m: &'a mut Map<String, Value>,
    key: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    m.entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("\"{key}\" in build.local.json is not an object"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cp77wb_localcfg_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn keeps_other_keys() {
        let d = dir("keep");
        fs::write(
            d.join("build.local.json"),
            r#"{"tools":{"game":"G","hkxc":"H"},"sources":{"p":{"link":"L"}}}"#,
        )
        .unwrap();
        update(&d, |m| {
            object(m, "tools")?.insert("game".into(), json!("G2"));
            Ok(())
        })
        .unwrap();
        let v: Value =
            serde_json::from_str(&fs::read_to_string(d.join("build.local.json")).unwrap()).unwrap();
        assert_eq!(v["tools"]["game"], "G2");
        assert_eq!(v["tools"]["hkxc"], "H");
        assert_eq!(v["sources"]["p"]["link"], "L");
    }

    #[test]
    fn refuses_a_non_object_and_leaves_it() {
        let d = dir("array");
        fs::write(d.join("build.local.json"), "[]").unwrap();
        assert!(update(&d, |_| Ok(())).is_err());
        assert_eq!(
            fs::read_to_string(d.join("build.local.json")).unwrap(),
            "[]"
        );
    }

    #[test]
    fn makes_a_missing_file() {
        let d = dir("missing");
        update(&d, |m| {
            m.insert("a".into(), json!(1));
            Ok(())
        })
        .unwrap();
        assert!(d.join("build.local.json").is_file());
    }
}
