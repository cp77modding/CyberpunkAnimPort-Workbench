# AGENTS.md

Guidance for AI coding agents (and human contributors) working in this repository. The user-facing docs are
[README.md](README.md) (quick start, build, where the app looks) and [docs/](docs/); this file is the agent-facing
summary plus the bar every change is expected to meet.

## Project snapshot

A Windows desktop app (Tauri: Rust backend in `app/src-tauri`, React screens in `app/frontend`) over
[cyberpunk_animport](https://github.com/cp77modding/cyberpunk_animport). It converts Skyrim sex-animation packs
(SexLab, OStim NG) for Cyberpunk 2077, hands stages to Blender through `cp77_handoff`, cooks and zips them, and lets
anyone fix a scene of our shipped packs ([CyberpunkAnimations](https://github.com/cp77modding/CyberpunkAnimations))
and send it as a pull request.

The app does no animation work itself: it runs the port's Python steps and Blender. **Where the port and the app
disagree, the port is right** — read its code before changing what the app expects of it.

| Path | What |
|---|---|
| `app/src-tauri/src/main.rs` | Every command the screens call, and their registration |
| `config.rs`, `localcfg.rs` | Finding the port, `cp77_handoff` and Tenour's tools; every write to `build.local.json` goes through `localcfg::update` |
| `scanner.rs`, `source.rs`, `picks.rs` | The Skyrim packs, their scenes, the picked scenes |
| `pipeline.rs` | Retarget and package: runs the port's steps |
| `blender.rs` | The Blender stages (`cp77_handoff`) |
| `edit_pack.rs`, `github.rs` | Editing our packs: Update package locally, Create PR, the fork setup |
| `progress.rs` | Earlier work on a pack: Resume and Clean up |
| `e2e.rs` | End-to-end tests (ignored by default) |
| `app/frontend/src/App.jsx`, `SceneGraph.jsx` | Every screen |

Default branch: `master`. Commits go straight to it.

## Build and verify before claiming done

```
.\build.ps1          screens, Rust, then CyberpunkAnimPort.exe at the repo root (-Debug: faster)
.\check.ps1          before a commit: cargo fmt --check, clippy -D warnings, cargo test
.\check.ps1 -E2e     also a real scene ported and opened, minutes
```

cargo lives in `%USERPROFILE%\.cargo\bin` and is often not on PATH in a shell; the scripts add it.

- **A screen change is tested in a browser before it is handed over**, not only built. Dump the backend's real
  answers with `UI_DATA=<abs path>\app\frontend\public\ui_data.json cargo test dump_ui_data -- --ignored`
  (`UI_PACK=<pack>` picks the pack whose graph and Blender page are dumped; default `opensex`; `UI_SCAN=<Skyrim pack
  folder>` adds the port screen's pack and scene lists), run
  `npx vite --port 5179 --host 127.0.0.1` in `app/frontend`, open `http://127.0.0.1:5179/?mock` and click through
  it. Read the console: a React render error blanks the whole window (that is how "picking billyy shows a black
  screen" shipped).
- **A backend reading pack data is tested on every pack we have**, not just one: OpenSex, OStim NG and SexLab
  (Billyy) name the same things differently (`id`, `animation`, `events`). `every_pack_of_ours_opens` in
  `edit_pack.rs` is the pattern.
- Ignored tests that touch the outside world — `a_real_pr` pushes a branch and opens a pull request — never run
  unasked.

## Content rule: nothing explicit on GitHub

These are adult animations. **No picture, GIF, video or render of a scene goes to GitHub** — not in a PR, an issue,
a release, a commit or a doc. The comparison GIFs stay on the user's PC. Create PR carries only the edited sets'
`.anims.glb` files (`edit_pack::of_sets`); keep it that way.

## Third-party work

`cp77_handoff` is MIT (cp77modding). Tenour's tools, his rig, Unicorn and the `scene.blend` files built with them
are his, used with his permission and credited; they are not under this repo's licence and are not copied into it.
See `NOTICE.md` for the rest.

## Code quality

- **Comments state a fact and its consequence.** Default to none; one or two lines when the why is not obvious from
  the code. No narration, no history of what the code used to do.
- **Minimal churn.** Touch only what the change needs; no drive-by reformatting or renames.
- **No placeholders.** Complete, working code; no TODO bodies.
- **A file deletion is guarded.** Anything that removes files on the user's PC (Clean up, the PR worktree) refuses
  paths outside the folder it owns, a folder another entry still uses, and our shipped packs, and has a test that
  watches each refusal fail closed. See `progress::clean_up`.
- **The user's settings file is theirs.** `build.local.json` is changed key by key through `localcfg::update`,
  never rewritten whole.

## Errors

- A failure reaches the screen with what failed and why (`fail(...)` in `App.jsx`); never a silent `.catch`.
- A command returns `Err(String)` worded for the user: which file, which pack, what to do.

## Commits, tags, releases

- `type(scope): summary`, lowercase; the summary states the claim, not the file touched
  (`fix(workbench): billyy and OStim NG open for editing -- ...`). Types: `feat fix refactor perf docs test`.
- Stage explicitly: `git commit -o <paths>`, never a bare commit of the whole index.
- No AI attribution anywhere in git: no `Co-Authored-By` trailer, no "Generated with" footer, in a commit, PR, tag
  or release note.
- Never commit, push, tag or publish a release without the maintainer's go-ahead; never force-push `master`.
- A release is cut by hand: bump `version` in `app/src-tauri/tauri.conf.json`, `app/src-tauri/Cargo.toml` and
  `app/frontend/package.json`, build, zip `CyberpunkAnimPort.exe` with `LICENSE`, `NOTICE.md`, `README.md` and
  `docs/` as `CyberpunkAnimPort-Workbench-<version>.zip`, tag `v<version>`, then `gh release create`.
- PR and release text describes the change for a reader, not the session that produced it.
