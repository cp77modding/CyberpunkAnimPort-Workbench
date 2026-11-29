# Editing OpenSex's animations: Source, edit, then a PR or a local package

Status: steps 1-5 built (Source, OpenSex in Packs and Select, Retarget into the opensex pack, the Blender page
showing the ticked scenes). Step 6 (Update package locally, Create PR with before/after GIFs) is not built yet.
OpenSex is recognised by `SKSE\Plugins\Devour\OpenSex.json`: OSex and Delta of Venus share its 0SA folders.

## What the user does

1. **Source**: Git (OpenSex's repo, `https://github.com/VersuchDrei/OpenSex.git`) or a local folder. A Git source is
   cloned under the work folder (`sources/<repo>`) and updated on each Use.
2. **Packs**: the OpenSex clone is one pack, `OpenSex`, format `opensex`.
3. **Select Animations**: OpenSex's scenes, read from its scene XML (`meshes/0SA/mod/0Sex/scene`) by the port's own
   reader (`skyrim_scenes.py`), one row per scene, a stage per animation.
4. **Review & Retarget**: OpenSex is the port's built-in `opensex` source, so the ticked scenes are ported into it, not
   into a new pack: `sources.opensex.input` points at the clone, and only the sets of the ticked scenes are rebuilt.
5. **Edit in Blender**: the ticked scenes only. When a stage is first built, ours is rendered as the "before" GIF.
6. **Finish**, two buttons:
   - **Update package locally**: cook and pack the edited sets into `CyberpunkAnimations/opensex`. Nothing leaves the PC.
   - **Create PR**: the same, then a branch in `cp77modding/CyberpunkAnimations` with the changed files, pushed, and a
     pull request whose description shows each edited stage as Skyrim | before | after GIFs (the GIFs are committed
     on the branch under `pr-media/` and linked from the description).

## Facts the build depends on

- OpenSex's restored woman-and-woman scenes are read from an older commit (`skyrim_scenes.RESTORED_AT`): a shallow
  clone is deepened before the first retarget.
- `CyberpunkAnimations` keeps `.anims`, `.archive`, `.glb` and `.blend` in Git LFS.
- A PR is outward-facing: it is made only when the user presses Create PR, never by a retarget or a package.
