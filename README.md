# CyberpunkAnimPort Workbench

A desktop app over cyberpunk_animport: pick a Skyrim pack, choose its animations, retarget, fix hands in Blender
(cp77_handoff), cook and zip. Source only: no exe, tools or game files are kept here.

**Fixing a scene of our packs and sending the fix in:** [docs/fix-and-send.md](docs/fix-and-send.md).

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
