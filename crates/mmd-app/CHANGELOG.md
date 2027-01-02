# Sabi Dance changelog

Sabi Dance is a MikuMikuDance replacement built on the same engine as Sabi.

## 0.2.3 — 2027-01-02

- A fast turn no longer tears hair apart for good: a part that gets more than 2 units away from its locked joint is put back at once, as in MikuMikuDance. Before, the torn end sank to the floor and crept back slowly or not at all.

## 0.2.2 — 2027-01-02

- Hair, skirts and other parts moved by physics hang as in MikuMikuDance. Long chains on locked joints with strong damping no longer stretch down to the floor.
- Models that their authors closed to editing (`PMXH` instead of `PMX ` at the start of the file) open, as in MikuMikuDance. "Save model as" is refused for them, so the mark is not lost. Sabi, the editor, still does not open them.
- Fixed a crash when a panel with a scroll bar, such as the timeline, was made very small.
- Other places that could fail in a very small window were made safe: the list of effects, the legacy scroll bars and the selection frame on the timeline.

## 0.2.1 — 2027-01-02

- Poses are counted by the rules of MikuMikuDance itself, checked against the running program: IK takes the same steps, in the same order of layers, so feet, toes and IK hair stand where MMD puts them (before, a knee or a hair chain could differ by several centimetres). A chain of bones that lend their movement to each other passes on all of it, and a bone morph turns a turned bone the way MMD does. A bone also gets the turn of a bone that is calculated after it.
- Where MMD errs, it is not repeated: a completely straight leg still bends when its IK goal is raised, helper bones of knees are not left behind, and the skirt helpers of old models follow the leg also with IK off.
- A model attached to one that comes later in the calculation order stands right at once after a jump to another frame; before, it stayed one calculation behind. Models attached to each other in a circle no longer fly apart.
- Interpolation curves are solved in the same twelve steps as in MMD, so values between keys are the same.
- `.pmm`: the frames between which an outside parent holds, and the place of a camera that follows a bone, are written as MMD writes them.
- Legacy look: deleting the first camera key keeps its view angle and perspective, and the first key of an accessory its shadow, as in MikuMikuDance.
- Legacy look: "all" in the bone panel also takes the ends of IK chains (toes, hair and necktie tips), so they are copied, reset and registered with the rest.
- `.pmm`: "physics off" and "changed but not registered" of the current pose were written in each other's place. A project saved by MikuMikuDance with a pose not yet registered opened with physics off on those bones, and the same happened the other way round.
- `.pmx` bones with a fixed axis no longer take an outside parent, as in MikuMikuDance; the extra row made the lists in a saved `.pmm` differ from its own.
- Legacy look: registering a bone without physics keeps the "physics off" mark of the key already on that frame, and a new key gets none, as in MikuMikuDance.
- A material made more than opaque by a morph no longer turns see-through parts of its picture solid: stickers, glasses and painted strokes showed as black patches.
- The shadow of a model on itself is smooth and as strong as in MikuMikuDance; before, its edge was jagged.
- The ground shadow lies where MikuMikuDance draws it, a tenth above the floor, and the outline of the model is part of it.
- A project saved by MikuMikuDance with a model without an English name no longer shows "Null_00" in its place.
- `.vmd`: a bone name that does not fit is cut in the middle of a character, as in MikuMikuDance. Cut by whole characters, the hidden tip of a skirt took the name of the skirt bone itself and its keys replaced those of the skirt on loading. Motions saved by MikuMikuDance now find such bones too.
- Untouched light is written into `.pmm` exactly as MikuMikuDance writes it.

## 0.2.0 — 2027-01-02

- New icon: a dancer with joints. The taskbar button is dark, and bright when the taskbar of Windows is light.

### Legacy look

- In English and Japanese the captions are those of MikuMikuDance itself: window titles, panels, buttons, lists, the timeline and messages. The outside parent window says "OP register", "frame register", "subject bone", "target model" and "target bone". Misspellings of the original that were already corrected stay corrected.
- The buttons under the timeline choose keys exactly as in MikuMikuDance: "v-sel" takes every key on the frames of the selected ones, "range-sel" clears only the rows it is about, and an empty frame field is zero. The list beside them has every bone and facial expression by name and remembers its line for each model.
- A project keeps the folded panels, the first visible frame, the last edited model and the chosen accessory, as in MikuMikuDance, and returns gravity that was changed but not registered.
- A motion made for another model is asked about, by its exact model name; a motion of a model with a long name, which VMD files cut, is no longer taken for a foreign one; a pose keeps bones only and is signed with the name of the model; camera motions of the oldest VMD files open; saving a motion with only gravity or accessory keys selected asks to select keys.
- A new background picture or video takes the whole width of the frame, as in MikuMikuDance, and stands in the middle of its height at any window size.
- Scripts of effect passes run completely: targets, clearing, loops and drawing in the written order. A script that names no clear colour clears with the background of the frame.
- "revers" pastes only bones and is grey when no bone keys are copied; copying with nothing selected empties what was copied before.
- A camera key keeps a whole view angle, and the field shows its whole part between keys. Loading a camera motion leaves moved accessories where they are, and closing the gravity window between two keys brings back the same noise.
- A key that switches the physics of a bone no longer stops the hair and clothes of other bones for a moment.
- The wheel over the left side of the window scrolls the rows of the timeline, and a selection box can start on a key.
- Touching the camera, light, shadow, gravity or an accessory highlights its row in the timeline, so the Enter key registers what was just changed.
- A double right click works everywhere above the lower panels, the timeline and the strips around the picture included: it leads from the camera to the model and, with a model, switches "select", so the same click goes to the timeline and back. Over the lower panels it only leads from the model to the camera.
- A double right click over a button, field, list or slider that is not grey does nothing, as in MikuMikuDance.
- The picture takes the same place and height as in MikuMikuDance, without the empty strip above the lower panels, and the frame number shown during playback no longer pushes the word and the time aside before frame 1000.
- The register buttons of the camera, light, shadow and accessory keep rows that were highlighted together; deleting an accessory leaves only the camera row, and freeing one to "ground" changes no rows. The word "local" / "global" answers the mouse on the whole strip it has in MikuMikuDance.
- Cells, frame numbers and names of the timeline stand where MikuMikuDance draws them, and clicks, boxes and dragged keys count frames from the same points.
- The splitter keeps its share of the window: a wider window gets a wider timeline. A width saved by an earlier version is converted.
- Leaving a frame with an unregistered pose no longer loses it: undo brings back the pose and the frame. Undoing or redoing a change of keys returns to the frame it was made on, and going to the current frame again drops the unregistered pose and scrolls the timeline to it, as in MikuMikuDance.
- The timeline answers the mouse as in MikuMikuDance: a click below the names clears the selection, Shift on a group flips every member by itself, the strip with "+" and "-" only opens groups, a quick second press is ignored, and cells and frame numbers do not react while the scene is playing.
- A click on the name of a group in the old timeline chooses its bones but keeps the active one, and the keys set by random blinking and lip sync are chosen right away.
- After playback the timeline of the old look stays where it was; with "frame stop" it begins six frames before the frame it stopped on.
- The move handle of a bone goes at MikuMikuDance's speed, which depends on the monitor and not on the view angle, and the bone follows the mouse when the camera is tilted too. The handle is taken before the signs in the corner, the word "local" / "global" changes as soon as it is pressed, and the view buttons choose the camera row while a model is edited too.
- While the physics window is open, the rotation handle leaves the bone alone, and without an active bone the signs in the corner are grey.
- Scroll bars move by a page when clicked beside the thumb and repeat while the button is held.
- "Select all accessory keys" takes every accessory, and the window for stretching frames opens with zeros for empty fields and with the cursor in the first one.
- The picture size is remembered between runs and by "new"; a fresh start gives 640×360, as in MikuMikuDance. A size the graphics card cannot draw is refused with a message.
- While the scene plays, the menu of the old look closes only what MikuMikuDance closes: view, physics, frame rate, background and other switches work during playback.
- Loading sound or a background picture or video and changing the edge thickness count as unsaved changes. Leaving with an unsaved enhanced model asks one question, not two.
- File windows of the old look have MikuMikuDance's titles and file types with "All Files", open in its `UserFile` folders, keep the last folder only when told to, and do not suggest a name when saving.
- Pictures can be saved as BMP (the default in the old look), JPEG, PNG, DDS, DIB, PFM and HDR, and all of these and TGA can be the background.
- The old look saves an enhanced model as PMD, as MikuMikuDance does, and lists what did not fit; PMX is still offered.
- "Enhance model" of the old look opens only for PMD models, as in MikuMikuDance, and the edge thickness window closes when the camera is chosen.
- A `.vsq` file dropped on the window starts lip sync. Dropped files are opened one by one, and "Cancel" on the question about the project skips the rest.
- The separate window and "to the fore" come back after a restart.
- Random blinking for a model without the blink morph says so at once instead of opening its window.
- The old look asks about a model's terms before adding it: the model appears only after "OK". Files that cannot be read or saved are reported in MikuMikuDance's own words.
- The windows for the drawing order, calculation order and accessories change the scene only on "OK"; accessories are renamed with Enter.
- Keys of bones moved by physics are registered where physics holds them, and poses are saved the same way.
- Loading a motion leaves exactly its keys selected. Loaded, pasted and stretched keys keep positions only for bones that have them and turn twist bones about their own axis; "paste reversed" keeps keys of bones that have no pair.
- Stretching frames, shifting lip keys, centre bias and the camera's view angle count as in MikuMikuDance. The numeric window and "set angles to 0" change only the active bone.
- I, K, U, J, H, Delete and the arrows work with Ctrl or Shift held.
- Number windows of the old look open with the cursor in the first field and keep the text exactly as typed. Expand/shrink takes any factor, and edge thickness any number.
- Random blinking and lip sync of the old look place keys by MikuMikuDance's rules: lips start at the times of the song, not at the current frame, and the timeline goes to the end of the last note.
- The physics window of the old look works as in MikuMikuDance: bodies and joints are drawn on the model while it is open, the signs in the corner move and turn the chosen one, new ones get MikuMikuDance's names and values, limits around Y stay under 90°, and a copied body survives closing the window.
- "paste" in the physics window brings the whole copied body, with its group, collisions, restitution and friction.
- The physics window closes instead of changing another model when a different model is chosen.
- When a project's accessory is missing, the old look opens MikuMikuDance's file window for accessories; cancelling it, or choosing a file that does not open, stops opening the project.
- While an AVI is recorded, the old look shows the frames in a window of their own size; Esc or closing it asks whether to stop. The frame rate can be fractional, such as 29.97.
- A film of the old look treats physics as playback does, lasts until the end of its last frame, and keeps the sound of a WAV file exactly as it is. The title of its window names the frame just written. Going to a frame with sound plays 33 ms, beginning one frame earlier.
- A model missing from a project of the oldest kind is asked for as in MikuMikuDance: a message, then the file window; cancelling it stops opening the project.
- Accessories of the old look show the screen on every texture with `screen.bmp` in its name, and an effect whose technique has an empty script draws nothing, as in MikuMikuEffect.
- At start the old look turns the sound, anti-aliasing, mipmapping and physics during playback back to their defaults, as MikuMikuDance does, and "new" turns off transparent models. Volume starts at full and "auto" of the curve is on.
- "auto" of the curve panel works as in MikuMikuDance: the panel always shows and edits the keys chosen on the timeline, and a registered bone key gets smooth curves from its neighbours, which change too; deleting a key smooths the next one. A rewritten camera key becomes linear. In "all", copy and paste keep a curve of its own for every axis.
- A cross of the curve is taken only by pressing on it, and the black lines from the corners are back. "copy", "paste" and "linear" of the curve are grey when MikuMikuDance greys them.
- "paste" and "revers" of a pose select the bones they changed, "select all" and "unregisted" switch to "select", and "reset" treats the first bone and bones without a parent as MikuMikuDance does, and marks the first bone as unregistered when it moved.
- "reset" of the camera keeps the view angle, perspective and the followed bone. Following a model and putting an accessory on one start with its first bone.
- Number fields of the panels behave as in MikuMikuDance: a click places the cursor and only Tab selects everything; what is typed is taken by Enter or by going to another field, Escape cancels nothing, and a click elsewhere drops it. Text is read up to the first wrong character, and the view angle, light and shadow range take any number.
- Sliders of the old look move by a fifth of their length towards the pointer and repeat while the button is held; the thumb no longer jumps under the pointer. Facial weights have four digits and go by hundredths, and "<<" and ">>" go round in a circle.
- The buttons X, Y, Z and "dist" beside the numbers set them to zero. "To model" without models offers to load one.
- Hidden bones are not offered to the camera and accessories. A camera that stops following stands 20 in front of the bone, and the view buttons do not break a view led by the edited model.
- "physics" of the bone panel is one switch for all bones, as in MikuMikuDance: it says how the keys of bones with physics are registered next and changes nothing by itself. Choosing a model presses "select" and shows the rotation curve. "regist" of an accessory takes the number still being typed, and Tab walks through the numbers of light and of playback.
- Playback of the old look ends at the last key even if the sound is longer, and "repeat" starts every round from the "from" field. The volume slider is as loud as in MikuMikuDance: its middle is 10 dB down. Numbers of the panels stand in the middle of their fields.
- The effect mapping window works on the scene itself, as in MikuMikuEffect: every change is seen at once, "Apply" makes it final and "Cancel" brings back the rest. There is one such window; its Edit menu also opens with the right button, a tick changes every selected line, and a material can be shown while its model is hidden.
- Effects of the whole picture and broken files can no longer be assigned to an object, and opening a mapping tells which objects it does not mention and which effect files are missing. Mappings of a model remember what is shown and hidden.
- The mapping window has the menus, group of buttons, tree of materials and file windows of MikuMikuEffect: letters choose menu items, a dropped `.fx` goes to the selected lines and a dropped `.emm` is opened, and a model mapping can be opened for several objects. The Tool menu disassembles an effect and skips the check by the graphics card.
- The effect log tells everything since the start, as in MikuMikuEffect: the graphics card, every loaded and unloaded effect, textures and errors. An effect that fails to load is reported in a message. The frame counter shows whole seconds, in the place and colours of MikuMikuDance.
- Physics of the old look runs as in MikuMikuDance: it never falls asleep while nothing plays, "trace" moves bodies only when the frame changes, and the frame rate limit holds all the time. Gravity noise comes in gusts twice a second and only adds to the pull.
- Hair and clothes of the old look move with MikuMikuDance's own step, hardly sag after a jump to a frame, and go on from where they are when playback or recording starts at the current frame. Slow playback and films of few frames lose no time.
- Loading a pose and going to a frame, even the current one, put the bodies of the old look back on the pose at once; only the one-frame steps do not. Switching the floor leaves the bodies where they are.
- The scene is painted in MikuMikuDance's order: outlines go on after the surfaces of all models, models with added colour have none, and the ground shadow is there for any light from above. In the old look, transparent models have no outline or ground shadow, and the wireframe keeps the colours of materials.
- Scripts of effects are read by the rules of MikuMikuEffect: commands in any case, faces of cube maps, only the techniques an effect lists, and `main_default`, which draws an object in an extra picture with the effect it brought itself. An effect whose script names something it does not have is refused with MikuMikuEffect's message.
- An `.emm` file with a mistake is refused as a whole, and the message names the line or what is missing. The mapping is saved with every project, even an empty one, and "Auto Reload" is on at every start, as in MikuMikuEffect.
- Editing keys in the old look re-reads only what was edited, as in MikuMikuDance: unregistered poses of other models and unregistered light, shadow and gravity stay. Inserting or deleting a frame after the last bone key leaves the pose and undo alone.
- Gravity whose direction is all zeros does not pull; MikuMikuDance turns it up at full strength.
- The gravity window of the old look takes any direction and noise, and numbers that were not registered are dropped when it closes.
- Hair and clothes of the old look keep moving when another model or an accessory is deleted, the order of models is changed, physics of keys is switched or camera keys are pasted; pasting to another bone and centre bias put them back on the pose.
- An effect named in brackets in a file name, such as `floor[mirror.fx].x`, is assigned by itself, and effects learn the model and bone their accessory is attached to (`(AttachedModel)`, `(AttachedBone)`).
- The mouse chooses bones of the old look as in MikuMikuDance: only with "select", at the press, bones in one place go by their number, and Shift flips all of them. The box is blue, selects while it is dragged, takes bones moved by physics too, and an empty one leaves no active bone.
- Turning by the handle or the corner signs turns only the active bone; the other chosen movable and IK bones go round it. A chosen bone below another chosen one is no longer moved twice, even with an unchosen bone between them.
- Marks of the old look tell apart the active, chosen and unregistered (green) bones. With "rotate" and "move" only the bones that will follow are shown, the active one with its line, and they stay in sight while the camera turns. Pointing at a corner sign shows the three axes of the bone.
- "regist" of the camera writes only the camera, whatever rows are highlighted. While the camera of the scene follows a bone, the view buttons, the right button with Ctrl and the wheel over the separate window leave its distance alone, and the Z sign in the corner moves it the right way. The wheel no longer moves a view led by the edited model.
- Choosing or registering a facial expression keeps the chosen bones, "select all" only adds bones, and neither it nor "unregisted" clears the other highlighted rows. The global axes stay when another model is chosen, and the IK list starts from its first line.
- The separate picture window takes the whole picture area with its buttons and number fields, and the timeline fills the main window. It opens where it was closed, answers the same keys and dropped files, and the wheel works anywhere in it.
- The signs in the corner and the "rotate" and "move" buttons are grey when MikuMikuDance does not let the chosen bones be turned or moved; a playing model leaves the mouse only the camera.
- A black line joins every working IK to its bone, the pointer is a hand over everything that can be dragged, and it hides while the magnifier and the arrows are dragged. These two signs are visible again.
- The axes of the grid are longer than the grid itself, as in MikuMikuDance.
- The magnifier and the arrows move and stretch the background of the old look: the video with Shift, the picture with Ctrl. Shift and Ctrl change what the right button does while it is held, and a camera that follows a bone moves at MikuMikuDance's speeds.
- Without an active bone the number fields under the picture show "-----". Dragging the camera by the corner signs leaves no undo step, and editing one model for long no longer uses up the last 30 undo steps of another.
- Keys play by MikuMikuDance's rules in the old look: accessories change only size and opacity smoothly, the shadow distance stays until its next key, and keys of hidden bones are kept but not played. A bone does not glide across a change of its outside parent.
- Outside parents of MikuMikuDance projects are kept and obeyed in full: a bone left on the "ground" stays in place while its model moves, the "root" row carries the whole model after a bone, and a bone can follow another bone of its own model.
- The outside parent window of the old look shows the parent of every bone it is turned to and does not offer hidden bones. "OP register" writes all parents into a display key without moving anything, and "frame register" writes only the bone of the window, in the place its fields show.
- A bone whose next key switches physics off leaves physics at once and goes to that key from where physics held it, as in MikuMikuDance.
- A new accessory of the old look casts no shadow until it is switched on. A `.vac` names the accessory after its `.x` file, and the number in its seventh line decides about the shadow.
- Loading a motion into the old look starts new display keys with every IK on and no outside parents, and each movement curve is read from its own row of the file.
- Mistakes of MikuMikuDance are not repeated in the old look: sound is recorded into a video from any frame, not only from frame 0; the opacity of accessories no longer loses a percent when a project is saved; "delete unused frames" keeps keys that switch physics; and bones turned together go round the active one as a whole even when the body is tilted.
- "edit English name" of the old look highlights the bone it names, its arrows go round in a circle, the cursor waits in the name field, and the list of groups has only the groups of the model itself. Typing numbers for the camera or zeroing its angles leaves the chosen timeline row alone.
- Editing English names, changing toon textures and "restore texture" leave hair and clothes of the old look where they are, and "toon texture" closes even when a file is missing. Without a sound device "load WAV file" says so at once, as in MikuMikuDance. A WAV with a spoilt header no longer blows up a recorded AVI.
- While a menu of the old look is open, the keyboard belongs to it: letters choose its items instead of running the program's own keys.
- Undo and redo that return to another frame bring the whole scene there, not the edited model alone, and unregistered poses of other models can still be undone. "Delete" with no keys selected does nothing, and pasting camera or light keys leaves the unregistered pose of a model alone.

## 0.1.1 — 2026-12-30

### Picture and effects

- Self shadow falls exactly where it does in MikuMikuDance: both modes, the shadow range and the camera now work as there. Before, a scene inside a closed room was completely in shadow.
- Effects that share a shadow map, such as ExcellentShadow, get the right one. Before, everything under such an effect was dark.
- A material hidden in one tab of MMEffect is hidden only there, and hiding it in a tab of an effect works. Before, such materials could glow white.
- Models with edge thickness 0 have no outline.
- Effects assigned by a full path are found.
- AutoLuminous and other glow, blur and sketch effects (ikDiffusion, ikDryBrush, Stillness, p_GrayBlue) now give the same picture as in MikuMikuDance with MikuMikuEffect. Before, blurs were spread too wide and glow could be missing or wash out the model.
- Shading matches MikuMikuDance when self shadow is on, including materials that do not receive shadows, and the ten standard toon ramps have exactly its shades.
- While the grid is shown, an invisible floor hides whatever is below it, as in MikuMikuDance.
- Fully transparent materials no longer cast shadows.
- The self shadow switch of a model works without effects too.
- Post effects such as AutoLuminous or ray can be switched off with their check box, as in MikuMikuEffect, and the choice is kept in the `.emm` file. A hidden object still shows which effect it has.
- Physics is tuned to the version of the engine inside MikuMikuDance. Before, the chest of some models sank or rose enough for the skin to show through the clothes.
- The grid and the axes are as bright as in MikuMikuDance.
- Models no longer lose their textures under ray-mmd and other effects when self shadow is on.
- Pictures are saved with a transparent background, as in MikuMikuDance, with and without effects. Edges have no rim of the background color.
- Mappings saved in `.emm` files are read by MikuMikuEffect.

### Speed, memory and errors

- Scenes with effects no longer copy every frame through main memory: a heavy one takes 5 ms per frame instead of 28.
- Help → make a debug archive: the scene as it is open now, its models, textures, effects, sound and motions, the log and a screenshot in one `.zip`. The scene opens from it on another computer. You choose what goes in, and the program only saves the file: nothing is sent anywhere. After a crash the program offers to pack the scene it was opening.
- Scenes with effects take less video memory (a heavy one went from 1.6 GB to under 1 GB): the textures of the models are kept once instead of twice, memory is no longer reserved in advance, and buffers of effects are made only when they are used. On cards with little memory such scenes became blurry or crashed the driver.
- A view that had to be drawn smaller returns to its full resolution as soon as there is memory for it.
- Effects start by themselves once a full-screen game gives the video card back; before, they stayed off until they were reloaded. Errors of Direct3D 9 are no longer shown as an empty message.
- When the video card runs out of memory, for example on opening a heavy project, the scene is drawn with smaller textures or at a lower resolution. Before, the frame failed and a new error window opened for every frame.
- An error of the video card is shown once, with its first cause, and the log of such a run is kept in the `reports` folder.
- Effects are compiled in the background on several cores, and compiled effects are kept on disk. Before, a scene with a heavy effect such as ray-mmd froze the window for up to half a minute, and Windows could close it as not responding; now the window keeps working, and the next time the effect opens at once.
- When the program stops because of an error, a report stays next to its settings, and the next start says where it is. The report has the last steps, the opened files and the name of the video card; nothing is sent anywhere.
- A failed video card command shows a message instead of closing the program, and a file that cannot be read never leaves the window loading forever.
- Scenes with effects are two to three times faster. The processor and the video card now work at the same time instead of waiting for each other, vertices are computed on all cores and are kept in video memory.

### MikuMikuDance look

- The MikuMikuDance look is being made an exact copy of the original. Menus are the classic ones, with the original rows and access keys. Dialogs are separate windows with the original titles and layouts, and questions and warnings are message boxes of Windows with MMD's wording.
- The bone marks, the corner icons, the axes caption and the frame rate grow and shrink with the picture, as in MMD.
- Tool windows open in the right colors, keep the size you give them and return to the window they were opened from when closed.
- In Japanese the windows have the layout of the Japanese windows of MMD.
- Keyboard shortcuts are those of MMD: view keys are on the numeric keypad only, `G` goes to the typed frame, `F` pastes to another bone, Enter in camera mode registers every selected row, Shift+G shows the shadow map.
- Up and Down walk the bones of unfolded groups, and in camera mode the camera, light, shadow, gravity and accessory rows. A held arrow repeats after 0.4 s and then at every frame; other keys do not repeat. Tab walks the numbers below the view and those of the accessory in a circle, as in MMD.
- Handles for rotating and moving bones, the corner icons (also for accessories), double right click and Shift/Ctrl speeds work as in MMD.
- AVI-out asks for the file first and then for frame rate, frames and codec, as in MMD. The list has the video codecs installed in Windows with their own settings windows, "AVI Raw" is chosen at first, and the size is only shown. MP4 is in the new look.
- Motion capture with Kinect works as in MMD, through the same `Data\DxOpenNI.dll` (versions 1.30 to 1.50): the sensor or an `.oni` file leads the selected model, and the capture is written as keys after a countdown. It has been tested with a stand-in library only, not with a real sensor.
- A Windows codec that cannot be written to AVI, such as WMVideo, is refused after OK and nothing is recorded, as in MMD.
- The timeline stands still during playback, attaching the camera to a bone clears its numbers, and a project saved with no bone button pressed opens with the bones hidden, as in MMD.
- The caption of the window has the path of the project, as in MMD.
- As in MikuMikuDance, clicking a pressed bone button ("select", "box", "rotate", "move") releases it. With no button pressed the bones and handles are hidden, so a double click on "select" hides them and one more click brings them back. The `C` key does the same.
- The track button and "camera & lighting tracking" are one switch, as in MMD: while a model is edited, the camera, light, shadow, gravity and accessories follow their registered frames. Without it they stay where they are. The switch is saved with the project.
- The view of an edited model turns around the origin, and with "model" or "bone" checked it keeps following the model or the chosen bone. The front, back and other view buttons also bring the camera back to its place.
- The mouse moves the camera at the speed of MMD: turning, sliding, the wheel (6 units a step), the corner icons, and Shift and Ctrl for ten times faster or slower. Ctrl with the right button no longer zooms the wrong way.
- The timeline shows a bone listed in several frames only once, and gathers all morphs in the "Facial" row, as MikuMikuDance does.

### Projects and files

- Projects with PMD models or with models that have no morphs open in MikuMikuDance again after being saved by Sabi Dance.
- Esc stops recording and keeps what is already written.
- When a project needs a model whose bones or morphs have changed, the program asks: fit the data to it, choose another file, skip it, or cancel.
- Toon textures are checked and applied by OK and can be changed again later.
- The pressed bone button is saved in the project and restored from it.
- Projects saved by Sabi Dance open in MikuMikuDance without the "Model structure is different from pmm" message: long and non-Japanese bone names, outside parents and models with more than 255 groups are written the way it expects.
- The camera of a project saved while a model was edited is read and written the way MMD does it.
- Models in folders with simplified Chinese or Korean names are found again when a project is opened.

### Windows

- File dialogs belong to the window they were opened from and block it, as system dialogs do.
- The window opens where it was closed, with the same size. `Data\color.txt` next to the program is read as MMD does.
- The program has its own icon.
- The Effect Mapping window can be stretched and maximized, its tabs stay in one row, and the border between its columns can be dragged. The effect log and the terms of use of a model stretch too.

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
