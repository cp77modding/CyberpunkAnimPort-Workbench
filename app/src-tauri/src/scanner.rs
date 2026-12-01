//! The Skyrim packs in the user's mods folder, and one pack's scenes. The pack cards are counted here; the scene
//! list comes from the port's own readers (scene_list.py), so it shows what a retarget builds.
use crate::config::{base_env, find_python, CREATE_NO_WINDOW};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use walkdir::WalkDir;

const SCENE_LIST_PY: &str = include_str!("scene_list.py");

#[derive(Debug, Clone, Serialize)]
pub struct PackInfo {
    pub id: String,
    pub name: String,
    pub author: String,
    pub format: String,
    pub path: String,
    pub scene_count: usize,
    pub stage_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct StageInfo {
    pub stage: String,
    pub animation: String,
    #[serde(rename = "playbackSpeed")]
    pub playback_speed: f64,
    pub clips: Vec<String>,
    pub hkx_count: usize,
    /// each found clip's length, seconds, in clip order
    pub seconds: Vec<f32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SceneInfo {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub rel_file: String,
    pub rel_files: Vec<String>,
    pub actors_count: usize,
    pub sexes: Vec<String>,
    pub tags: Vec<String>,
    pub furniture: String,
    pub stages: Vec<StageInfo>,
    pub stage_count: usize,
    pub tracks: Vec<u32>,
    /// the reader could not read this scene's file
    pub error: Option<String>,
    /// OStim: the scene ids this one leads to (navigations, auto advance)
    pub goes: Vec<String>,
    /// OStim: the scene a transition plays into; ticking the transition ticks it too, or it loops
    pub next: Option<String>,
    /// unique in the list (a SexLab file holds many scenes, so the file alone is not one)
    pub key: String,
    /// why this scene cannot be ported, empty when it can; the screen greys it out, the run refuses it
    pub why_not: String,
    /// what will not play right in game, empty when nothing; shown on the scene, the port still runs it
    pub warn: String,
}

const AUTHOR_HINTS: &[(&str, &str)] = &[
    ("Leito", "Leito"),
    ("Anub", "Anub"),
    ("Ayasato", "Ayasato"),
    ("Billyy", "Billyy"),
    ("Dogma", "Dogma"),
    ("Drago", "Drago"),
    ("Fencing in the Dark", "Fencing in the Dark"),
    ("FlufyFox", "FlufyFox"),
    ("Gunslicer", "Gunslicer"),
    ("Lovemaking Compendium", "Lovemaking Compendium"),
    ("Tweens", "Tweens"),
    ("Mike24", "Mike24"),
    ("Milky", "Milky"),
    ("NCK30", "NCK30"),
    ("Nibbles", "Nibbles"),
    ("Night-blooming Violets", "Night-blooming Violets"),
    ("OStim Community Resource", "OStim Community Resource"),
    ("OStim Standalone", "OStim Team"),
    ("Open Animations", "Open Animations / Ace"),
    ("Sole Purpose", "Sole Purpose"),
];

fn guess_author(mod_name: &str, fallback: &str) -> String {
    let lower = mod_name.to_lowercase();
    for (k, a) in AUTHOR_HINTS {
        if lower.contains(&k.to_lowercase()) {
            return (*a).to_string();
        }
    }
    fallback.to_string()
}

fn slugify(s: &str) -> String {
    let re = Regex::new(r"[^a-z0-9]+").expect("fixed pattern");
    let out = re
        .replace_all(&s.to_lowercase(), "_")
        .trim_matches('_')
        .to_string();
    if out.is_empty() {
        "custom_pack".into()
    } else {
        out.chars().take(36).collect()
    }
}

/// ids unique across the list: a second mod that slugs the same gets _2, _3, ...
fn unique_ids(packs: &mut [PackInfo]) {
    let mut seen: HashSet<String> = HashSet::new();
    for p in packs.iter_mut() {
        let base = p.id.clone();
        let mut n = 1;
        while !seen.insert(p.id.clone()) {
            n += 1;
            p.id = format!("{base}_{n}");
        }
    }
}

/// an OStim scene's speeds: a list, or (Delta of Venus) named entries {"medium": {...}}; the port's speed_list
pub fn speed_list(speeds: Option<&Value>) -> Vec<Value> {
    match speeds {
        Some(Value::Object(m)) => m.values().filter(|v| v.is_object()).cloned().collect(),
        Some(Value::Array(a)) => a.iter().filter(|v| v.is_object()).cloned().collect(),
        _ => Vec::new(),
    }
}

pub fn read_json_bom(path: &Path) -> Option<Value> {
    let bytes = fs::read(path).ok()?;
    let slice = bytes
        .strip_prefix(&[0xEF, 0xBB, 0xBF][..])
        .unwrap_or(&bytes);
    serde_json::from_slice(slice).ok()
}

fn find_ostim_scenes_dir(root: &Path) -> Option<PathBuf> {
    let direct = root
        .join("SKSE")
        .join("Plugins")
        .join("OStim")
        .join("scenes");
    if direct.is_dir() {
        return Some(direct);
    }
    WalkDir::new(root)
        .max_depth(4)
        .into_iter()
        .filter_map(Result::ok)
        .find_map(|e| {
            let p = e.path();
            (e.file_type().is_dir()
                && p.to_string_lossy()
                    .to_lowercase()
                    .ends_with(r"skse\plugins\ostim\scenes"))
            .then(|| p.to_path_buf())
        })
}

/// a file in SLAnims\json\ itself (the port's SLAnims/json/*.json; a folder below it is not read)
fn is_slal_json(p: &Path) -> bool {
    let low = |x: Option<&std::ffi::OsStr>| {
        x.map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let dir = p.parent();
    p.extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
        && !low(p.file_name()).ends_with(".slsb.json")
        && low(dir.and_then(|d| d.file_name())) == "json"
        && low(dir.and_then(|d| d.parent()).and_then(|d| d.file_name())) == "slanims"
}

/// the SexLab scene files of a pack, as the port's read_scenes takes them: every .slsb.json, and each SLAL json
/// with no .slsb.json of the same name
fn sexlab_files(root: &Path) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut slsb = Vec::new();
    let mut slal = Vec::new();
    for e in WalkDir::new(root).into_iter().filter_map(Result::ok) {
        if !e.file_type().is_file() {
            continue;
        }
        if e.file_name()
            .to_string_lossy()
            .to_lowercase()
            .ends_with(".slsb.json")
        {
            slsb.push(e.path().to_path_buf());
        } else if is_slal_json(e.path()) {
            slal.push(e.path().to_path_buf());
        }
    }
    let covered: BTreeSet<String> = slsb
        .iter()
        .filter_map(|p| {
            p.file_name().map(|s| {
                s.to_string_lossy()
                    .to_lowercase()
                    .trim_end_matches(".slsb.json")
                    .to_string()
            })
        })
        .collect();
    slal.retain(|p| {
        !covered.contains(
            &p.file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
        )
    });
    slsb.sort();
    slal.sort();
    (slsb, slal)
}

/// (scenes, stages) the port keeps from one SLSB file: human casts only
fn slsb_counts(j: &Value) -> (usize, usize) {
    let mut n = (0, 0);
    for s in j
        .get("scenes")
        .and_then(|v| v.as_object())
        .into_iter()
        .flat_map(|m| m.values())
    {
        let stages = s
            .get("stages")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let human = stages
            .iter()
            .flat_map(|st| {
                st.get("positions")
                    .and_then(|p| p.as_array())
                    .cloned()
                    .unwrap_or_default()
            })
            .all(|p| {
                p.get("race")
                    .and_then(|r| r.as_str())
                    .unwrap_or("")
                    .eq_ignore_ascii_case("human")
            });
        if human {
            n.0 += 1;
            n.1 += stages.len();
        }
    }
    n
}

/// (scenes, stages) the port keeps from one SLAL file: every actor male or female
fn slal_counts(j: &Value) -> (usize, usize) {
    let mut n = (0, 0);
    for a in j
        .get("animations")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
    {
        let actors = a
            .get("actors")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let human = actors.iter().all(|x| {
            matches!(
                x.get("type")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_lowercase()
                    .as_str(),
                "male" | "female"
            )
        });
        if human {
            n.0 += 1;
            n.1 += actors
                .iter()
                .map(|x| {
                    x.get("stages")
                        .and_then(|s| s.as_array())
                        .map(|s| s.len())
                        .unwrap_or(0)
                })
                .max()
                .unwrap_or(0);
        }
    }
    n
}

/// where OpenSex keeps its scene XML (the port's skyrim_scenes.SCENE_ROOT)
pub const OPENSEX_SCENES: &str = r"meshes\0SA\mod\0Sex\scene";

/// a mod's own folder, not a folder of mods: a mod manager writes meta.ini into each mod, and a pack keeps its
/// scenes at these places (only the top is looked at: a mods folder holds them one level down)
fn is_one_pack(dir: &Path) -> bool {
    dir.join("meta.ini").is_file()
        || dir.join(r"SKSE\Plugins\OStim\scenes").is_dir()
        || dir.join("SLAnims").is_dir()
        || dir.join(r"SKSE\SexLab").is_dir()
}

pub fn scan_packs(repo: &Path) -> Result<Vec<PackInfo>, String> {
    scan_packs_in(repo, &crate::source::packs_dir(repo)?)
}

/// the Skyrim mods folder of the settings, whatever the Source screen holds: the tests' packs
#[cfg(test)]
pub fn scan_skyrim_mods(repo: &Path) -> Result<Vec<PackInfo>, String> {
    let cfg = crate::config::load_config(repo)?;
    scan_packs_in(
        repo,
        Path::new(&crate::config::get_tool_str(&cfg, "skyrim_mods")),
    )
}

pub fn scan_packs_in(_repo: &Path, mods_dir: &Path) -> Result<Vec<PackInfo>, String> {
    let mods_dir = mods_dir.to_path_buf();
    if !mods_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut packs = Vec::new();
    // the source is one pack (a mod's own repo), or a folder of them (a mod manager's mods folder)
    let roots: Vec<PathBuf> = if is_one_pack(&mods_dir) {
        vec![mods_dir.clone()]
    } else {
        fs::read_dir(&mods_dir)
            .map_err(|e| format!("Failed reading {}: {e}", mods_dir.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect()
    };
    for root in roots {
        let mod_name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut pack =
            |format: &str, author: String, (scene_count, stage_count): (usize, usize)| {
                packs.push(PackInfo {
                    id: slugify(&mod_name),
                    name: mod_name.clone(),
                    author,
                    format: format.into(),
                    path: root.to_string_lossy().to_string(),
                    scene_count,
                    stage_count,
                })
            };

        // OpenSex is already converted (our opensex pack): edited under Source's "Our packs", never converted again.
        // Its own marker: OSex and Delta of Venus keep the same 0SA folders and are not OpenSex
        if root.join(OPENSEX_SCENES).is_dir()
            && root.join(r"SKSE\Plugins\Devour\OpenSex.json").is_file()
        {
            continue;
        }
        if let Some(sdir) = find_ostim_scenes_dir(&root) {
            let mut n = (0, 0);
            for f in WalkDir::new(&sdir).into_iter().filter_map(Result::ok) {
                if f.file_type().is_file()
                    && f.path()
                        .extension()
                        .is_some_and(|x| x.eq_ignore_ascii_case("json"))
                {
                    n.0 += 1;
                    let speeds = read_json_bom(f.path())
                        .map(|j| speed_list(j.get("speeds")))
                        .unwrap_or_default();
                    n.1 += speeds
                        .iter()
                        .filter(|sp| {
                            sp.get("animation")
                                .and_then(|a| a.as_str())
                                .is_some_and(|a| !a.is_empty())
                        })
                        .count();
                }
            }
            pack("ostimng", guess_author(&mod_name, "Unknown"), n);
            continue;
        }

        let (slsb, slal) = sexlab_files(&root);
        if slsb.is_empty() && slal.is_empty() {
            continue;
        }
        let mut author = guess_author(&mod_name, "Unknown");
        let mut n = (0, 0);
        for sf in &slsb {
            if let Some(j) = read_json_bom(sf) {
                if let Some(pa) = j
                    .get("pack_author")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    author = pa.to_string();
                }
                let c = slsb_counts(&j);
                n = (n.0 + c.0, n.1 + c.1);
            }
        }
        for sf in &slal {
            if let Some(j) = read_json_bom(sf) {
                let c = slal_counts(&j);
                n = (n.0 + c.0, n.1 + c.1);
            }
        }
        pack("sexlab", author, n);
    }
    packs.sort_by(|a, b| {
        a.author
            .to_lowercase()
            .cmp(&b.author.to_lowercase())
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    unique_ids(&mut packs);
    Ok(packs)
}

/// (bone tracks, seconds) from an animation .hkx's hkaAnimation header
fn hkx_header(path: &Path) -> Option<(u32, f32)> {
    let bytes = fs::read(path).ok()?;
    if bytes.starts_with(b"<?xml") {
        let s = String::from_utf8_lossy(&bytes);
        let get = |name: &str, kind: &str| {
            // the value may be followed by a comment: x41200000 <!-- 10.0 --></real>
            Regex::new(&format!(r#"<{kind} name="{name}">([^<]+)<"#))
                .ok()?
                .captures(&s)?
                .get(1)
                .map(|m| m.as_str().trim().to_string())
        };
        let nt = get("numberOfTransformTracks", "int")?.parse::<u32>().ok()?;
        // a tagfile writes its reals as the float's bits in hex: x41200000 is 10.0
        let d = get("duration", "real")?;
        let dur = match d.strip_prefix('x') {
            Some(h) => f32::from_bits(u32::from_str_radix(h, 16).ok()?),
            None => d.parse::<f32>().ok()?,
        };
        return Some((nt, dur));
    }
    let mut best: Option<(usize, u32, f32)> = None;
    for t in [3i32, 5i32] {
        let pat = t.to_le_bytes();
        let mut i = 0usize;
        while i + 16 <= bytes.len() {
            let Some(pos) = bytes[i..].windows(4).position(|w| w == pat) else {
                break;
            };
            let idx = i + pos;
            if idx + 16 <= bytes.len() {
                let word = |o: usize| <[u8; 4]>::try_from(&bytes[idx + o..idx + o + 4]).ok();
                if let (Some(d), Some(t), Some(f)) = (word(4), word(8), word(12)) {
                    let (dur, nt, nf) = (
                        f32::from_le_bytes(d),
                        i32::from_le_bytes(t),
                        i32::from_le_bytes(f),
                    );
                    if dur > 0.05
                        && dur < 1000.0
                        && (1..=400).contains(&nt)
                        && (0..=64).contains(&nf)
                    {
                        if best.map(|(b, _, _)| idx < b).unwrap_or(true) {
                            best = Some((idx, nt as u32, dur));
                        }
                        break;
                    }
                }
            }
            i = idx + 1;
        }
    }
    best.map(|(_, nt, dur)| (nt, dur))
}

/// a scene whose people's clips differ by more than a frame: Skyrim loops each on its own, our game does not yet
/// (nightcitynet docs/design/cast-own-loops.md)
fn uneven_lengths(stages: &[StageInfo]) -> String {
    for st in stages {
        let (lo, hi) = st
            .seconds
            .iter()
            .fold((f32::MAX, 0f32), |(l, h), &s| (l.min(s), h.max(s)));
        if st.seconds.len() > 1 && hi - lo > 1.0 / 30.0 + 1e-3 {
            let each: Vec<String> = st.seconds.iter().map(|s| format!("{s:.1} s")).collect();
            return format!(
                "Varied animation lengths not supported ({})",
                each.join(", ")
            );
        }
    }
    String::new()
}

fn index_hkx(root: &Path) -> HashMap<String, Vec<PathBuf>> {
    index_hkx_lists(root).0
}

/// every .hkx by its animation name (lower case), and the animlists that named some of them
pub fn index_hkx_lists(root: &Path) -> (HashMap<String, Vec<PathBuf>>, Vec<PathBuf>) {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let meshes = root.join("meshes");
    let search_root = if meshes.is_dir() {
        meshes
    } else {
        root.to_path_buf()
    };
    let mut lists = Vec::new();
    for e in WalkDir::new(&search_root)
        .into_iter()
        .filter_map(Result::ok)
    {
        let p = e.path();
        if !e.file_type().is_file() {
            continue;
        }
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("hkx")) {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                map.entry(stem.to_lowercase())
                    .or_default()
                    .push(p.to_path_buf());
            }
        } else if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
            let n = name.to_lowercase();
            if n.ends_with(".txt")
                && (n.contains("animlist") || (n.starts_with("fnis_") && n.contains("_list")))
            {
                lists.push(p.to_path_buf());
            }
        }
    }
    // an animation named apart from its file (Bloo's BDG_Lay_Idle_0 plays Lay\L_Idle_0.hkx): the pack's animlist
    // names the file, as the port reads it (skyrim_scenes_ostimng.listed_files); a file named for it wins
    // only where the port reads lists and clips (skyrim_scenes_ostimng.clip_files' folders), or it shows a scene
    // as portable that the port then drops
    lists.retain(|l| in_port_folders(l));
    for (event, path) in listed_files(&lists) {
        if in_port_folders(&path) {
            map.entry(event.to_lowercase())
                .or_insert_with(|| vec![path]);
        }
    }
    (map, lists)
}

fn in_port_folders(p: &Path) -> bool {
    let s = p.to_string_lossy().replace('\\', "/").to_lowercase();
    s.contains("/meshes/actors/character/animations/") || s.contains("/meshes/0sa/mod/0sex/anim/")
}

/// a path with its `..` taken out: an animlist names files as ..\BDG\Lay\L_Idle_0.hkx
fn plain(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// (event, .hkx) from FNIS-format animlists: `b -a,Tn Event file.hkx`, the file relative to the list
const LIST_KINDS: &[&str] = &["b", "s", "+", "a", "so", "fu", "fuo", "ofa"];

fn listed_files(lists: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for lst in lists {
        let (Ok(bytes), Some(dir)) = (fs::read(lst), lst.parent()) else {
            continue;
        };
        for line in String::from_utf8_lossy(&bytes).lines() {
            // a line's kind (b, s, +, fu, ...) first, as the port's skyrim_scenes_slal.fnis_events reads them
            let line = line.trim_start_matches('\u{feff}');
            let kind = line.split_whitespace().next().unwrap_or("");
            if !LIST_KINDS.contains(&kind) {
                continue;
            }
            let words: Vec<&str> = line
                .split_whitespace()
                .skip(1)
                .filter(|w| !w.starts_with('-'))
                .collect();
            let Some(at) = words
                .iter()
                .position(|w| w.to_lowercase().ends_with(".hkx"))
            else {
                continue;
            };
            if at == 0 {
                continue;
            }
            let path = plain(&dir.join(words[at].replace('\\', "/")));
            if path.is_file() {
                out.push((words[at - 1].to_string(), path));
            }
        }
    }
    out
}

/// the scene list helper's JSON as the screens show it; OStim clips get their .hkx found and track counted
pub fn parse_scene_list(v: &Value, hkx: &HashMap<String, Vec<PathBuf>>) -> Vec<SceneInfo> {
    let mut tracks_cache: HashMap<PathBuf, Option<(u32, f32)>> = HashMap::new();
    let strs = |x: Option<&Value>| -> Vec<String> {
        x.and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut out = Vec::new();
    for (i, s) in v
        .get("scenes")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
        .enumerate()
    {
        let file = s
            .get("file")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let mut track_set = BTreeSet::new();
        let stages: Vec<StageInfo> = s
            .get("stages")
            .and_then(|x| x.as_array())
            .into_iter()
            .flatten()
            .map(|st| {
                let clips = strs(st.get("clips"));
                // OStim: the clips whose .hkx is in the pack; SexLab (no index): the named ones, its FNIS lists find the files
                let named = clips.iter().filter(|c| !c.is_empty());
                let mut seconds = Vec::new();
                let hkx_count = if hkx.is_empty() {
                    // SexLab: the helper names each event's file from the FNIS lists
                    for f in strs(st.get("files")).iter().filter(|f| !f.is_empty()) {
                        let path = PathBuf::from(f);
                        if let Some((_, dur)) = *tracks_cache
                            .entry(path.clone())
                            .or_insert_with(|| hkx_header(&path))
                        {
                            seconds.push(dur);
                        }
                    }
                    named.count()
                } else {
                    named
                        .filter_map(|c| hkx.get(&c.to_lowercase()).and_then(|p| p.first()))
                        .fold(0, |n, path| {
                            if let Some((t, dur)) = *tracks_cache
                                .entry(path.clone())
                                .or_insert_with(|| hkx_header(path))
                            {
                                track_set.insert(t);
                                seconds.push(dur);
                            }
                            n + 1
                        })
                };
                StageInfo {
                    stage: st
                        .get("stage")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    animation: st
                        .get("animation")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string(),
                    playback_speed: st.get("speed").and_then(|x| x.as_f64()).unwrap_or(1.0),
                    clips,
                    hkx_count,
                    seconds,
                }
            })
            .collect();
        let warn = uneven_lengths(&stages);
        let sexes = strs(s.get("sexes"));
        out.push(SceneInfo {
            index: i + 1,
            id: s
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            name: s
                .get("name")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            rel_files: vec![file.clone()],
            rel_file: file,
            actors_count: sexes.len(),
            sexes,
            tags: strs(s.get("tags"))
                .into_iter()
                .map(|t| t.to_lowercase())
                .collect(),
            furniture: s
                .get("furniture")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string(),
            stage_count: stages.len(),
            stages,
            tracks: track_set.into_iter().collect(),
            error: s.get("error").and_then(|x| x.as_str()).map(String::from),
            goes: strs(s.get("goes")),
            next: s.get("next").and_then(|x| x.as_str()).map(String::from),
            key: String::new(),
            why_not: String::new(),
            warn,
        });
    }
    out
}

pub fn scan_pack_scenes(repo: &Path, pack_path: &str, fmt: &str) -> Result<Vec<SceneInfo>, String> {
    let root = Path::new(pack_path);
    if !root.is_dir() {
        return Err(format!("Pack folder not found: {pack_path}"));
    }
    let fmt = match fmt {
        "ostimng" | "opensex" => fmt,
        _ => "sexlab",
    };
    let rt = repo.join("tools").join("retarget");
    let py = find_python();
    let out = Command::new(&py)
        .arg("-c")
        .arg(SCENE_LIST_PY)
        .arg(&rt)
        .arg(root)
        .arg(fmt)
        .current_dir(repo)
        .envs(base_env())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Could not run Python ({py}): {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Reading the pack's scenes failed:\n{}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let v: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| format!("The scene list was not readable: {e}"))?;
    let hkx = if fmt == "ostimng" {
        index_hkx(root)
    } else {
        HashMap::new()
    };
    let mut scenes = parse_scene_list(&v, &hkx);
    mark(&mut scenes, fmt == "ostimng");
    Ok(scenes)
}

/// each scene's key and why_not. OStim: a scene none of whose clips is in the pack's .hkx files cannot be ported
/// (the cut-down copy finds the same files by the same names, `prepare_cutdown_input`)
pub fn mark(scenes: &mut [SceneInfo], ostim: bool) {
    for s in scenes.iter_mut() {
        s.key = format!("{}#{}", s.rel_file, s.id);
        s.why_not = if let Some(e) = &s.error {
            format!("Cannot be read: {e}")
        } else if s.stages.is_empty() {
            "No stages".into()
        } else if ostim && s.stages.iter().all(|st| st.hkx_count == 0) {
            "The pack has no animation files for this scene".into()
        } else {
            String::new()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slal_json_only_directly_in_slanims_json() {
        assert!(is_slal_json(Path::new(r"m\SLAnims\json\a.json")));
        assert!(!is_slal_json(Path::new(r"m\SLAnims\json\sub\a.json")));
        assert!(!is_slal_json(Path::new(r"m\other\json\a.json")));
        assert!(!is_slal_json(Path::new(r"m\SLAnims\json\a.slsb.json")));
    }

    #[test]
    fn creature_scenes_are_not_counted() {
        let slal = serde_json::json!({"animations": [
            {"actors": [{"type": "Male", "stages": [{}, {}]}, {"type": "Female", "stages": [{}, {}]}]},
            {"actors": [{"type": "Male", "stages": [{}]}, {"type": "Wolf", "stages": [{}]}]}
        ]});
        assert_eq!(slal_counts(&slal), (1, 2));
        let slsb = serde_json::json!({"scenes": {
            "a": {"stages": [{"positions": [{"race": "Human"}, {"race": "Human"}]}]},
            "b": {"stages": [{"positions": [{"race": "Human"}, {"race": "Horse"}]}]}
        }});
        assert_eq!(slsb_counts(&slsb), (1, 1));
    }

    #[test]
    fn ids_never_repeat() {
        let p = |id: &str| PackInfo {
            id: id.into(),
            name: String::new(),
            author: String::new(),
            format: String::new(),
            path: String::new(),
            scene_count: 0,
            stage_count: 0,
        };
        let mut v = vec![p("a"), p("a"), p("a_2"), p("a")];
        unique_ids(&mut v);
        let ids: Vec<_> = v.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 4, "{ids:?}");
    }

    #[test]
    fn scene_list_shape() {
        let v = serde_json::json!({"scenes": [
            {"id": "S", "file": "x/S.json", "name": "N", "tags": ["Kiss"], "furniture": "", "sexes": ["m", "f"],
             "stages": [{"stage": "s1", "animation": "1", "speed": 1.0, "clips": ["S_A2_S1", "S_A1_S1"]}]},
            {"id": "B", "file": "x/B.json", "error": "bad json"}
        ], "skipped": 3});
        let s = parse_scene_list(&v, &HashMap::new());
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].actors_count, 2);
        assert_eq!(s[0].tags, ["kiss"]);
        assert_eq!(s[0].stages[0].clips, ["S_A2_S1", "S_A1_S1"]);
        assert_eq!(s[1].error.as_deref(), Some("bad json"));
    }

    /// WB_PACK=<OStim pack folder> cargo test uneven_in_a_pack -- --ignored --nocapture: its binary .hkx lengths read
    #[test]
    #[ignore]
    fn uneven_in_a_pack() {
        let root = std::env::var("WB_PACK").expect("WB_PACK");
        let repo = crate::config::find_repo_root().unwrap();
        let s = scan_pack_scenes(&repo, &root, "ostimng").unwrap();
        let read = s
            .iter()
            .filter(|x| x.stages.iter().any(|st| !st.seconds.is_empty()))
            .count();
        let warned: Vec<_> = s.iter().filter(|x| !x.warn.is_empty()).collect();
        println!(
            "{} scenes, {} with lengths read, {} warned",
            s.len(),
            read,
            warned.len()
        );
        for x in warned.iter().filter(|x| x.id.contains("gazeFemale-06")) {
            println!("{}: {}", x.id, x.warn);
        }
        assert!(read > 0, "no binary .hkx length read");
    }

    /// cargo test uneven_in_every_pack -- --ignored --nocapture: every local pack's scenes with varied lengths
    #[test]
    #[ignore]
    fn uneven_in_every_pack() {
        let repo = crate::config::find_repo_root().unwrap();
        for p in scan_skyrim_mods(&repo).unwrap() {
            let Ok(s) = scan_pack_scenes(&repo, &p.path, &p.format) else {
                println!("ROW\t{}\t{}\tunreadable", p.name, p.format);
                continue;
            };
            let read = s
                .iter()
                .filter(|x| x.stages.iter().any(|st| !st.seconds.is_empty()))
                .count();
            let warned = s.iter().filter(|x| !x.warn.is_empty()).count();
            println!(
                "ROW\t{}\t{}\t{}\t{}\t{}",
                p.name,
                p.format,
                s.len(),
                read,
                warned
            );
            for x in s.iter().filter(|x| !x.warn.is_empty()) {
                println!("WARN\t{}\t{}\t{}", p.name, x.id, x.warn);
            }
        }
    }

    #[test]
    fn animlist_names_a_clip_s_file() {
        let root = std::env::temp_dir().join(format!("wb_animlist_{}", std::process::id()));
        let ad = root
            .join("meshes")
            .join("actors")
            .join("character")
            .join("animations")
            .join("BDG");
        fs::create_dir_all(ad.join("Lay")).unwrap();
        for f in ["L_Idle_0.hkx", "BDG_Own_0.hkx"] {
            fs::write(ad.join("Lay").join(f), "h").unwrap();
        }
        fs::write(
            ad.join("ATT_BDG_animlist.txt"),
            "\u{feff}b -Tn BDG_Lay_Idle_0 ..\\BDG\\Lay\\L_Idle_0.hkx\n' a comment\nb -a,Tn BDG_Lay_Again_0 Lay\\L_Idle_0.hkx\n\
             b BDG_Gone_0 Lay\\Missing.hkx\nb -Tn BDG_Own_0 Lay\\L_Idle_0.hkx\ns -a BDG_Seq_0 Lay\\BDG_Own_0.hkx\n\
             + -a BDG_Seq_1 Lay\\L_Idle_0.hkx\n",
        )
        .unwrap();
        let (map, lists) = index_hkx_lists(&root);
        fs::remove_dir_all(&root).ok();
        let idle = ad.join("Lay").join("L_Idle_0.hkx");
        assert_eq!(
            map["bdg_lay_idle_0"],
            vec![idle.clone()],
            "the list's ..\\ path is the file"
        );
        assert_eq!(map["bdg_lay_again_0"], [idle]);
        assert!(
            !map.contains_key("bdg_gone_0"),
            "a listed file that is not there"
        );
        assert!(
            map["bdg_own_0"][0].ends_with("BDG_Own_0.hkx"),
            "a file named for the animation wins"
        );
        assert_eq!(lists.len(), 1);
        assert!(map.contains_key("bdg_seq_1"), "a + line of a sequence");
        let outside = Path::new("D:/m/meshes/textures/x.hkx");
        assert!(
            !in_port_folders(outside),
            "a clip outside the port's folders"
        );
    }

    #[test]
    fn uneven_clip_lengths_warn() {
        let dir = std::env::temp_dir().join(format!("wb_uneven_{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut hkx: HashMap<String, Vec<PathBuf>> = HashMap::new();
        // u_1 as a tagfile writes it: the float's bits in hex
        let hex = format!("x{:08x} <!-- 2.95 -->", 2.95f32.to_bits());
        for (clip, dur) in [
            ("u_0", "16.0"),
            ("u_1", hex.as_str()),
            ("e_0", "3.0"),
            ("e_1", "3.01"),
        ] {
            let p = dir.join(format!("{clip}.hkx"));
            fs::write(
                &p,
                format!(
                    "<?xml version=\"1.0\"?><int name=\"numberOfTransformTracks\">99</int>\
                <real name=\"duration\">{dur}</real>"
                ),
            )
            .unwrap();
            hkx.insert(clip.into(), vec![p]);
        }
        let scene = |id: &str| {
            serde_json::json!({"id": id, "file": format!("{id}.json"), "sexes": ["m", "f"],
            "stages": [{"stage": "s1", "animation": id, "clips": [format!("{id}_0"), format!("{id}_1")]}]})
        };
        let s = parse_scene_list(
            &serde_json::json!({"scenes": [scene("u"), scene("e")]}),
            &hkx,
        );
        // SexLab: no index, each event's file named by the helper (the FNIS lists)
        let f = |c: &str| hkx[c][0].to_string_lossy().to_string();
        let sl = parse_scene_list(
            &serde_json::json!({"scenes": [{"id": "L", "file": "L.json", "sexes": ["m", "f"],
                "stages": [{"stage": "s1", "animation": "1", "clips": ["ev_a", "ev_b"],
                            "files": [f("u_0"), f("u_1")]}]}]}),
            &HashMap::new(),
        );
        fs::remove_dir_all(&dir).ok();
        assert!(
            sl[0].warn.contains("16.0 s, 3.0 s"),
            "SexLab: {}",
            sl[0].warn
        );
        assert_eq!(s[0].stages[0].seconds, [16.0, 2.95]);
        assert!(s[0].warn.contains("16.0 s, 3.0 s"), "{}", s[0].warn);
        assert_eq!(s[1].warn, "", "a third of a frame apart is one length");
    }
}
