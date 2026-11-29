# Editing a pack we already ship

Status: built (`app/src-tauri/src/edit_pack.rs`). Create PR has not been run against the real repo yet.

## What the user does

1. **Source**: "Our packs". The packs folder from the settings (`packs`, the `cp77modding/CyberpunkAnimations`
   clone).
2. **Packs**: our packs that ship their GLBs (a `glb` folder) and are a port source in `build.json`: today `opensex`
   and `ostimng`. One opens only when its port run (`manifest.json`) is on this PC.
3. **Edit in Blender**: every scene of the pack. Nothing is retargeted from Skyrim. A stage keeps its first build as
   `scene.before.blend`, the "before" of the GIFs.
4. **Cook & Package**, two buttons:
   - **Update package locally**: the Blender edits sent back, then only the edited stages' sets (`edit_sets.txt`)
     rebuilt, cooked and packed into the pack folder. Nothing leaves the PC.
   - **Create PR**: the same, plus a Skyrim | before | after GIF of each edited stage; then a branch made in a
     temporary worktree (the user's checkout is not switched), the changed files and the GIFs (`pr-media/<branch>/`)
     committed, pushed, and a pull request opened with the GIFs in its description. Only on that click.

## Facts the build depends on

- The shipped GLBs are the port run's GLBs, copied (`ship_glb`); edits go into the run and are shipped from it.
- `CyberpunkAnimations` keeps `.anims`, `.archive`, `.glb` and `.blend` in Git LFS: the PR's worktree skips the LFS
  download and copies in only the changed files.

Converting a new Skyrim pack is the other Source choice (Git or local folder), through Retarget as before.
