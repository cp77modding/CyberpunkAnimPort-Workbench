# CyberpunkAnimPort Workbench

A desktop app over cyberpunk_animport: pick a Skyrim pack, choose its animations, retarget, fix hands in Blender
(cp77_handoff), cook and zip. Source only: no exe, tools or game files are kept here.

**Fixing a scene of our packs and sending the fix in:** [docs/fix-and-send.md](docs/fix-and-send.md).

## Quick start

1. **Get the port.** Clone [cyberpunk_animport](https://github.com/cp77modding/cyberpunk_animport) and set it up as
   its README says (Python and its packages, WolvenKit CLI).
2. **Get the app.** Download `CyberpunkAnimPort-Workbench-<version>.zip` from
   [Releases](https://github.com/cp77modding/CyberpunkAnimPort-Workbench/releases) and unzip it **inside or next to**
   the `cyberpunk_animport` folder. The app finds the port by looking up from its own folder. Anywhere else, put a
   `workbench.json` beside the exe: `{"port": "D:/mods/cyberpunk_animport"}` (also `handoff` and `tenour` for the
   Blender step).
3. **Run `CyberpunkAnimPort.exe`** (Windows 10/11; it needs WebView2, which Windows already has). Open
   **Locations** and check that every tool shows as found: Python, WolvenKit, Blender 4.5.
4. **Pick a source:**
   - **Convert a Skyrim pack**: a Git link or a local folder of a SexLab or OStim NG pack. Tick the scenes, then
     Retarget, check them in Blender, and Cook & Package makes the zip in `dist\`.
   - **Our packs**: fix a scene of OpenSex, OStim NG or Billyy that is already converted, and send the fix in as a
     pull request. Clone [CyberpunkAnimations](https://github.com/cp77modding/CyberpunkAnimations) (Git LFS
     installed) and set it as **packs** first. The whole flow: [docs/fix-and-send.md](docs/fix-and-send.md).
5. **Opened a pack before?** The app offers to **Resume** that work, or **Clean up** to delete it from this PC and
   port it again.

The Blender step needs `cp77_handoff` and Tenour's tools beside the port; without them everything else still works.

## Build

Needs Node.js, Rust (stable MSVC, `%USERPROFILE%\.cargo\bin`) and the Visual Studio C++ build tools.

```
.\build.ps1          the screens, the Rust, then CyberpunkAnimPort.exe at the repo root (-Debug: faster to compile)
.\check.ps1          before a commit: formatting, clippy (Rust's lint), the tests (-Fix: rewrite the formatting)
```

## Where it looks

The app looks for the port's root (`tools\port.py` and `build.json`) from its own folder upward, and the Blender fix
in `CyberpunkBlenderWorkflow\` beside that root. The original 0.1.0 bundle, with both laid out that way, is in
`..\CyberpunkAnimPort-Workbench-0.1.0` for reference.

| Path | What |
|---|---|
| `app\src-tauri\src\main.rs` | The commands the screens call |
| `app\src-tauri\src\config.rs` | Finding the port, the tool paths, `build.local.json` |
| `app\src-tauri\src\scanner.rs` | The Skyrim packs and their scenes |
| `app\src-tauri\src\pipeline.rs` | Retarget and package: runs the port's steps |
| `app\src-tauri\src\blender.rs` | The Blender fix: cp77_handoff's stages |
| `app\frontend\src\App.jsx` | Every screen |
