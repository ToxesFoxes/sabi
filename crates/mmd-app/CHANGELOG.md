# Sabi Dance changelog

Sabi Dance is a MikuMikuDance replacement built on the same engine as Sabi.

## Unreleased

- As in MikuMikuDance, clicking a pressed bone button ("select", "box", "rotate", "move") releases it. With no button pressed the bones and handles are hidden, so a double click on "select" hides them and one more click brings them back. The `C` key does the same.
- The pressed bone button is saved in the project and restored from it.

## 0.1.0 — 2026-12-28

- Two looks: one laid out like MikuMikuDance, with the same panels, menus and dialogs in the same places, and a new one with a scene list, an inspector and a timeline at the bottom.
- Panels of the new look can be dragged by their tabs: next to other panels, into them as tabs, to an edge of the window or out into a window of their own. The arrangement is kept in named layouts; five are ready-made, and you can save your own.
- The interface is available in Russian, English, Japanese and Chinese.
- MMD projects (`.pmm`) are opened and saved in the same format. Projects of MMD 7 and older open too, if their models are found.
- Models (`.pmx`, `.pmd`), accessories (`.x`, `.vac`), motions (`.vmd`), poses (`.vpd`), sound (`.wav`, `.mp3`), and lip sync from `.vsq` files.
- Keyframes for bones, morphs, camera, light, self shadow, gravity and accessories, with interpolation curves, undo and redo.
- Physics by Bullet, the library MMD uses, including its "trace" mode.
- Outside parents, accessories attached to bones, self shadow, ground shadow, edge lines, additive blending.
- Lighting, normals and shadows of accessories, the plain light used while a model is being edited, and cameras that follow a bone match MikuMikuDance 9.31.
- MikuMikuEffect effects (`.fx`, `.fxsub`): object, scene and post effects, offscreen render targets, per-material mapping, `.emm` and `.emd` files, automatic reload. They also appear in exported pictures and videos.
- Background pictures and videos; the scene itself can be shown on `screen.bmp` textures.
- Video export to MP4 (H.264) and AVI, with sound; picture export.
- Rigid bodies and joints can be edited without leaving the program.

This is a test release: work on copies of important projects. There is no Kinect capture and no automatic update yet.
