"""A pack's scenes as the port reads them, for the app's scene list: the port's own readers, so the list shows
what a retarget builds (OStim: one scene per file; SexLab: the man first, creature scenes left out).

    python scene_list.py <port tools\\retarget> <pack folder> ostimng|sexlab   -> JSON on stdout
"""
import json
import os
import sys

rt, root, fmt = sys.argv[1], sys.argv[2], sys.argv[3]
sys.path.insert(0, rt)
out = {"scenes": [], "skipped": 0}

if fmt == "ostimng":
    import skyrim_scenes_ostimng as r
    base = r.scene_root(root)
    files = sorted(os.path.join(d, f) for d, _, fs in os.walk(base) for f in fs if f.lower().endswith(".json"))
    for p in files:
        try:
            s = r.read_scene(p, root)
        except Exception as e:                        # one file the reader cannot take: listed as broken, the pack kept
            e = "%s: %s" % (type(e).__name__, e)
            out["scenes"].append({"id": os.path.basename(p)[:-5], "file": os.path.relpath(p, root).replace(os.sep, "/"),
                                  "error": str(e)})
            continue
        n = len(s["actors"])
        try:                                          # a transition's next scene: ticking it ticks that one too
            nxt = r.next_of(json.load(open(p, encoding="utf-8-sig")))
        except (OSError, ValueError, AttributeError):
            nxt = None
        # links name a scene by its full id ("FG3D/Sta/.../X-01"); the list's id is the file name
        base = lambda g: g.replace("\\", "/").split("/")[-1]  # noqa: E731
        goes = sorted({base(g) for g in list(s["goes"]) + ([nxt] if nxt else [])})
        out["scenes"].append({
            "id": s["id"], "file": s["file"], "name": s.get("name") or s["id"], "tags": s.get("tags") or [],
            "furniture": s.get("furniture") or "", "sexes": [a.get("intendedSex") or "" for a in s["actors"]],
            "goes": goes, "next": base(nxt) if nxt else None,
            "stages": [{"stage": "speed %d" % (i + 1), "animation": a["animation"],
                        "speed": a.get("playbackSpeed", 1.0),
                        "clips": ["%s_%d" % (a["animation"], k) for k in range(max(n, 1))]}
                       for i, a in enumerate(s["anims"])]})
elif fmt == "opensex":
    import skyrim_scenes as r
    base = os.path.join(root, r.SCENE_ROOT)
    files = sorted(os.path.join(d, f) for d, _, fs in os.walk(base) for f in fs if f.lower().endswith(".xml"))
    for p in files:
        rel = os.path.relpath(p, root).replace(os.sep, "/")
        try:
            s = r.read_scene(p, root)
        except Exception as e:                        # one file the reader cannot take: listed as broken
            out["scenes"].append({"id": os.path.basename(p)[:-4], "file": rel, "error": "%s: %s" % (type(e).__name__, e)})
            continue
        n = max(len(s["actors"]), 1)
        out["scenes"].append({
            "id": s["id"] or os.path.basename(p)[:-4], "file": rel, "name": s.get("name") or s["id"],
            "tags": s.get("tags") or [], "furniture": "", "sexes": [a.get("sex") or "" for a in s["actors"]],
            "goes": s.get("goes") or [],
            "stages": [{"stage": a["id"].lstrip("_"), "animation": a["id"], "speed": a.get("speed", 1.0),
                        "clips": ["%s_%d" % (a["id"], k) for k in range(n)]} for a in s["anims"] if a.get("id")]})
else:
    import skyrim_scenes_slal as r
    hkx = r.fnis_events(root)                         # each event's .hkx, by the FNIS lists: the app reads its length
    for s in r.read_scenes(root):
        if not s["human"]:                            # the port skips these: Cyberpunk has no creature bodies
            out["skipped"] += 1
            continue
        out["scenes"].append({
            "id": s["id"], "file": s["file"], "name": r.shown_name(s) or s["id"], "tags": s.get("tags") or [],
            "furniture": s.get("furniture") or "", "sexes": ["".join(a["sex"]) for a in s["actors"]],
            "stages": [{"stage": "s%d" % (i + 1), "animation": str(a["stage"]), "speed": 1.0,
                        "clips": [e or "" for e in a["events"]],
                        "files": [hkx.get((e or "").lower(), "") for e in a["events"]]}
                       for i, a in enumerate(s["anims"])]})

json.dump(out, sys.stdout)
