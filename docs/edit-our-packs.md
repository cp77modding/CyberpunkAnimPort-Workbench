# Editing a pack we already ship

Status: built (`app/src-tauri/src/edit_pack.rs`), and Create PR run for real (2026-11-30). A contributor without access sends from
their fork (`github.rs`: the GitHub box, Set up my fork; the push goes to `origin`, the pull request to `upstream`);
the fork path has not been run with a real second account yet. The contributor's guide is [fix-and-send.md](fix-and-send.md).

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
   - **Create PR**: the same, then a branch made in a temporary worktree (the user's checkout is not switched) from
     GitHub's default branch, with only the edited sets' `.anims.glb` (the cooked `.anims` and the archive are rebuilt from them at release; changed, or committed locally
     and never pushed); committed, pushed, and a pull request opened listing the edited stages. Never the archive
     (packed from the whole local pack), never a GIF or picture (explicit content does not go to GitHub). A failed
     `gh pr create` deletes the pushed branch again. Only on that click.

## Facts the build depends on

- The shipped GLBs are the port run's GLBs, copied (`ship_glb`); edits go into the run and are shipped from it.
- `CyberpunkAnimations` keeps `.anims`, `.archive`, `.glb` and `.blend` in Git LFS: the PR's worktree skips the LFS
  download and copies in only the changed files.

Converting a new Skyrim pack is the other Source choice (Git or local folder), through Retarget as before.
