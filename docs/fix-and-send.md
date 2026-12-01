# Fix an animation and send it in

Anyone can fix a scene of our packs (OpenSex, OStim NG) in Blender and send the fix back. We review it and ship it
in the next pack release. This page is for the person doing the fixing.

## How it works

```
you: open a scene in Blender -> fix it -> Create PR
        |
        v
GitHub: a pull request on cp77modding/CyberpunkAnimations with only the animation files you changed
        |
        v
us: review the PR (we look at it in game) -> merge -> it ships in the next release of the pack
```

- One pull request carries every stage you edited since your last send.
- It carries only the animation `.glb` files of the sets you edited: never the cooked `.anims`, never the pack's
  archive, never anything else in your folder. We cook the `.anims` and rebuild the archive from your glbs when we
  release.
- **No pictures or GIFs go to GitHub.** These are adult scenes and GitHub does not allow sexual content. The app
  makes a comparison GIF on your PC for you to look at; post one where adult content is allowed (LoversLab, or Nexus
  with its adult flag) if you want to show the fix.

## What you need

- The Workbench (this app), with its settings filled in: the port (`cyberpunk_animport`), the Blender hand-off
  (`cp77_handoff`) and Blender 4.5.
- A clone of `cp77modding/CyberpunkAnimations` (Git LFS installed), set as **packs** in the settings.
- The pack's port run on your PC (the app says so when a pack cannot open).
- A GitHub account and the GitHub CLI, logged in: `gh auth login`.

You need no access to our repo. Your fix goes through **your own copy of it on GitHub (a fork)**: the app pushes
your branch there and opens the pull request on ours. The **GitHub** box on the Cook & Package page shows how it is
set up:

- **Logged in as**: your GitHub account.
- **Pull request goes to**: our repo, `cp77modding/CyberpunkAnimations`.
- **Pushed from**: your fork, `<you>/CyberpunkAnimations`.

The first time, it says you cannot push to our repo: press **Set up my fork**. It makes the fork on GitHub (or finds
the one you have) and points your clone at it, with ours kept as `upstream`. Create PR stays greyed out until the
box is ready. Cloning with `gh repo fork cp77modding/CyberpunkAnimations --clone` gives the same setup in one step.

## Steps

1. **Source:** "Our packs", then pick the pack.
2. **Edit in Blender:** pick a scene and a stage; Blender opens with both people on their Cyberpunk bodies. Fix it
   (the hand-off's README says how: controls, keying, the Stages tab), save, and send it back from the Stages tab.
3. **Look at it:** the GIF button shows Skyrim beside ours. A fix not sent back yet is drawn over a blue ghost of
   what it changed: grey did not move, yellow moved a little, red moved most.
4. **Update package locally** to try it in your own game first: your edited sets are cooked into your pack folder.
   Nothing leaves your PC.
5. **Create PR** when you are happy: the same cook, then the pull request. The app shows its link.

Write in the PR's comments what you fixed and why (a hand through her hip, a foot sliding). If we ask for changes,
fix again in Blender and press Create PR again; it opens a new pull request, and we close the old one.

## Credits

The Blender file is built on Tenour's hand-off tools and Unicorn (https://discord.gg/MdrV83UEN), used with his
permission. Your fixed `scene.blend` carries his rig and code: do not post the `.blend` itself publicly.
