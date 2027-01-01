# Sabi changelog

Your version is shown in Help → About.

## Unreleased

- Legacy look: "Front" in the selection window is about faces again: with it, the face tool and the rotation centre leave out faces seen from behind. A masked face hides the one behind it from the face tool, a click takes the vertex drawn last within its square, and the circle, "Φ" and the lasso also take hidden bones. Bones in one place are walked by their numbers.
- Legacy look, transform window: bones are not chosen with Shift or Ctrl held, and a click prefers a bone that can be moved.
- Legacy look: the weight brush paints only where the mouse came, with the chosen bone of the lowest number. The right and middle buttons together turn and move the camera at once.
- Legacy look: the signs of the camera and of "Four views" look as in PMX Editor, and every row of the "Mode" menu has its hint.
- Plugins of PMX Editor in the legacy look: opening a file is immediate and answers whether it worked, the path of the model and the centre of camera rotation can be set, each kind of selection is reported by its own event, and plugins are found by menu text as in PMX Editor.
- Legacy look: the name dictionary is the one of PMX Editor, read from `_data/EnTable.txt` beside the program when it is there, and names are matched exactly. `_data/_toon.txt` names the folder of the shared toons.
- Legacy look: models in the archive keep their anchors, and taking a model brings them back. Bones loaded from a `.psk` file are read by the rules of PMX Editor, and replacing all bones also normalizes the weights.
- Legacy look: morph rows of materials that were merged away lose their target instead of moving to the merged material, as in PMX Editor. A Shift click in a list counts from the row clicked last, even when Ctrl has just freed it.
- Legacy look: the numbers of "Shadow settings" and the circle radius act only on Enter, and the point size, the normal length and the opacity of chosen faces take 0 for what is not a number, as in PMX Editor. Ctrl+F12 in "Shadow settings" shows its hidden "ShadowMap" button.
- Legacy look: weight colours are read from `.vdt` files, and the standard effect settings are kept in `ViewSetting/fx.xml`. In "Load external plugins" the "..." button no longer writes the chosen file into the path field.
- Legacy look: CSV rows with missing fields are skipped instead of emptying the object, axes of pasted bones are aligned, and bones pasted into the list get at least the layer of their parents. CSV of the vertex list takes the rows chosen in the list. CSV text has one header for every list, and very small and large numbers look like in PMX Editor.
- Legacy look: the archive window works with the top one of the chosen rows, and with none when the choice is cleared. "Cancel jump" is never grey, and unsaved changes are asked about in different words when opening, importing and leaving.
- Legacy look: rows of the lists are chosen by dragging the mouse over them, and the menu of a list also opens below its rows. A soft body without a material no longer hides the whole model.
- Legacy look: the menu and keys of the offset list work on the first of several chosen morphs, the IK link list is closed while several bones are chosen, and Tab goes through the SDEF points. A row pasted from the menu of "Offset" or "Axis" gives several bones only the switch, and the numbers stay in the fields, as in PMX Editor.
- Legacy look: titles of closed boxes are grey, kinds of a body are underlined with their colours, the number of display frames stands beside "Total", and fields and captions of joints, soft bodies and bones have the places and words of PMX Editor.
- Legacy look: captions of closed morph offsets and joint limits are grey and have no menu, the numbers of a bone's tail and axis can be copied while their fields are closed, and the offset fields show -1 for an empty morph and the first row when several morphs are chosen.
- Legacy look, transform window: a VPD file moves only the bones it names and keeps every scale, and a file that is not a pose is skipped without a word. A bone that was only scaled still follows the motion, and keeps its scale.
- Legacy look, transform window: a motion ends with the last key of this model, its next round shows the first frame with the bodies in place, and its IK keys switch the IK as in PMX Editor. "To the start" changes only the frame number.
- Legacy look, transform window: new turns go around the axes of the parent, a motion also leads the bones and morphs it has no keys for and starts every track from rest, bones stay where it left them when it is switched off, and editing the pose of a paused motion steps it forward.
- Legacy look, transform window and motion player: bones without bodies of their own no longer follow a bone led by physics, and a chain of influence passes on the movement of its middle bone, as in PMX Editor.
- Legacy look, transform window and motion player: IK is solved as in PMX Editor, a bone placed before its parent in the deform order visibly tears off, a bone morph turns after the bone itself, and "Local" influence passes on the whole movement of its source.
- Legacy look, transform window and motion player: motions and poses find bones and morphs by their whole names and move only the first of those with the same name. Short paths of any motion list start at the folder of the standard one.
- Legacy look, transform window: a ring turns a bone around the ring that is shown, also when the bone has influence, IK or a morph, and the middle of the handle moves bones by the rules of PMX Editor.
- Legacy look, transform window: mirroring, pasting, resetting and undoing a pose leave the physics bodies swinging, editing during playback no longer speeds physics up, every start of playback puts the bodies in place, and "Enable physics" starts from the rest position of the model.
- Legacy look, motion player: a motion fix starts from the rest position of the bodies and leaves its last frame in the "from" field, bodies and joints are hidden while a fix is shown, unloading the light keeps the last light, and a right double click on "-" measures only bones and morphs. Joined impulse morphs have one row for each body.
- Legacy look, transform window: joints of every PMX 2.1 kind work as in PMX Editor, bodies without a bone go with the first bone, and gravity starts at 9.81 × 10.
- Legacy look: the "Size", "Reset" and "Mirror pose" buttons of the transform window work without a chosen bone, and a pose is mirrored only onto the bone with the other 左/右 sign. Two poses that differ only in morphs are not saved, and the list of motion fixes stays when another motion or model is loaded.
- Legacy look: bone types set in the building window take the bone 0 and leave the twist axis alone, new materials of that window and of the primitives multiply their sphere map, and a fading spray of weights weakens from vertex to vertex, as in PMX Editor.
- Legacy look: weights of a removed bone go to the bone before it in the list, as in PMX Editor.
- Legacy look: tilting the camera goes around its rotation centre, and Alt can be pressed or released during the drag. A reversed side view changes sides as in PMX Editor, and the view from below keeps +Z at the top. The camera can rotate around faces chosen without vertices.
- Legacy look: the selection frame also takes bones within 5 points of it, a held bone choice never becomes empty, parts hidden by a plugin cannot be chosen, and the face tool needs the "П" button. "Select near" compares projected depth, hiding vertices with the usual outline keeps the choice, and the copied direction is that of the first chosen bone.
- Legacy look: a new model has the centre bone in its "Root" frame. Saving as PMX 2.0 names everything that is replaced or left out and then really writes a 2.0 file, or switches to 2.1 if you refuse. A damaged PMX file can be opened as far as it can be read, after a question.
- Legacy look: "Show selection" copies the choice of the 3D window to every list and shows the first number. Ctrl+C and Ctrl+V act on rows only when the list was clicked last. Messages have the titles and signs of PMX Editor.
- Legacy look: adding a model from the archive joins nothing but display frames with the same name, and "Merge similar bones" of the import window works on the whole model. Files that cannot be read are skipped, each file goes to the import plugin of its own kind, and the outline grows together with a new X model. Materials of a PMD file are named as in PMX Editor.
- Legacy look: the program no longer looks for updates by itself at start, and opens the last PMX or PMD file among those given to it.
- Legacy look: the program starts with a small picture and its two windows, without the welcome window, and the marks in the menus start anew every time; the modern look keeps its own. "3D PMX editor" and "Tag editor" in the menus show and hide their windows, and the title of the 3D window names the weight, knife or editing mode.
- Legacy look: the spare copy of an unsaved model is kept in the settings folder instead of beside the model, and bringing it back is asked in a usual message box. Export to PMD no longer shows a list of what was left out, and a motion dropped on the main window does nothing.
- Legacy look: the windows for import and export offer the file kinds of PMX Editor and start at the current file, size options of import are off when only vertices are replaced, and several CSV files are loaded as one undo step. "Open a copy of the program" works for PMD and X files too, and the warning about slow lists is shown once.
- Legacy look: opening a file puts the camera back to its start, picks up the `.fx` or `.cfx` beside the model and names any file in the title, PMD and X too; a file imported as "New" opens the same way. "New" no longer touches the archive.
- Legacy look: undo and redo in the main window open the tab of what they changed and select the changed object. Letters, digits and F1–F12 act only when the 3D window was clicked last.
- Legacy look: the PMX version in "Save format" is a setting for every model and is no longer an undo step. "CSV format" copies and pastes the whole model, and "Load CSV" in the menu of a list takes only the rows of that list.
- Legacy look: an added model joins its display frames by name, "Root" and "表情" too, and "merge similar bones" merges every repeated name of the whole model. CSV rows of links, faces, offsets and frame items need the rows of their owners, and a header row sets version 2.1.
- Legacy look: normalizing all weights and removing bones order the weights as PMX Editor does and leave repeated bones apart. A morph split by the mask keeps both names. The colour captions of the material morph editor have the menu for copying and pasting a whole row.
- Legacy look: opening an .x file asks for its size first. The import window opens its checks for any kind of file, and the import, export, morph and question windows have the captions of PMX Editor.
- Legacy look: "Exclude" in the polygon menu detaches everything around the chosen faces and closes the gap with a strip, as PMX Editor does.
- Legacy look: joining near vertices, mirroring a morph, loading CSV and making anchors from weights show the small "State" window while they work. The names and UV copying windows start afresh every time, and UV copying holds the rest of the program.
- Legacy look: morphs made from dropped files report like PMX Editor: cancelling the size means 1, and at size 1 one unreadable file cancels them all.
- Legacy look: the bone rows of "Edit" work by the rules of PMX Editor: hidden "…先" bones are replaced with offsets even when vertices use them, hiding keeps offset tails, new bones get its names, bodies and joints on bones have no English name, and "_op" bones stay out of the display frames. Faces cut off with their vertices come apart at every shared corner, and "Select by mask" follows the mask window without changing the tab.
- Legacy look: file windows have the filters of PMX Editor with "All files", saving under an extension other than .pmx asks first, failures are told in its words, and "Load CSV" of a list takes only the rows of that list. The material morph editor blocks the rest of the program until it is closed.
- Legacy look: numbers and names are asked in the small window of PMX Editor, with the offered value selected and Enter for OK. The edge scale may be negative. Copying UVs between sets reports the result.
- Legacy look: "Edit" repairs bones and normals and merges similar materials, bones and morphs by the rules of PMX Editor: weights are kept, only broken normals are counted, notes of materials must match, and objects without a name are merged too.
- Legacy look: a model whose English comment has a `<readme>` tag shows that text file when it is opened, added or used for its vertices, with a choice of ShiftJIS or UTF-8. For a file of another kind the program asks before opening it, and programs and scripts are never offered.
- Legacy look: "Clear" in the tag editor removes the tag from the chosen comment after a question. Tag names may have any characters, the finished line can be copied with a double click, adding reports the result, and the menu item also closes the window. As in PMX Editor, tags can no longer be written to material notes from there.
- Legacy look: undo in the form goes back letter by letter. The material of a soft body is set for every selected one. The material morph editor starts from plain values when several offsets are selected and writes all of them, and its "Reset" brings back the numbers it opened with. Joining morphs says nothing and clears the selection, and only the first row stays selected after offsets are copied.
- Legacy look: the help about joints is shown whenever the window is tall enough and can be replaced by PMX Editor's `_data/JointExplain.txt` next to the program. The bone type window opens at the pointer and leaves the first bone selected, and a right click no longer changes the choice of IK links and anchors.
- Legacy look: the system display frames can no longer be deleted or moved with the buttons under the list, and numbers pasted into a frame skip what already stands in any frame. The morph masks of that page remember their choice.
- Legacy look: anchors, pinned vertices, presets and "Reset" of soft bodies apply to every selected soft body, pinned vertices are sorted and not repeated, and a preset sets the aero model too. Buttons of a joint and a vector pasted from a caption's menu set the whole value for every selected object.
- Legacy look: copies of morphs keep their names, stand where PMX Editor puts them and are added to the display frames of the originals. A new morph is empty, "+" adds one offset that points at the first object, and a group or flip made of chosen morphs goes to the end of the list. The target of an offset changes in every chosen row, and the new kind of a morph has to be picked each time.
- Legacy look: names beside closed fields of a bone stay visible in grey, turning on the axis limit or IK keeps the stored numbers, and the menus of the lists have the captions and the unavailable items of PMX Editor. Colours of the list marks can be replaced by the files of PMX Editor: put them in `_data/ListItemColor` next to the program.
- Legacy look: "+" under the lists adds to the end, and new objects get the numbered names and values of PMX Editor. Copies of a bone keep its name, and "Link" leaves an offset tail alone. Deleting a body or a morph keeps the joints and morph rows that used it, with an empty reference; children of a deleted bone move to the bone above it in the list, and its bodies are left without a bone.
- Legacy look: names and IK values are changed for every selected row, vertex and UV morphs turn into each other, limits of an IK link are kept while switched off, pasted IK links are sorted and not repeated, and the red mark of the bone order looks at "after physics" first. Soft body parameters can be typed, past the ends of the slider too.
- Legacy look: numbers in the weight window act on Enter, and Enter in any W4 field takes all four; the UV value is read at every stroke. The UV brush adds a missing extra UV set by itself. "Start" puts the handle away, always clears the selected vertices and blocks the areas in "Selection settings", as knife and extended editing do.
- Legacy look: texts of the mask, weight, anchor and selection windows are those of PMX Editor, frame morphs ask to save a new model first, and the texture window is never lower than in the original.
- Legacy look: vertices that belong to no face are hidden while the mask window works by materials, the "from – to" range acts at every typed digit, another model opens with the same mask settings, and "Include under influence" also sees bones with zero weight.
- Legacy look: W4 and QDEF weights are painted exactly as typed, without bringing their sum to 100. The QDEF brush no longer switches the file to version 2.1; saving a QDEF model as 2.0 asks first and then writes BDEF4. Shift+click past the bones drops the chosen bone, "↓" returns to the bone "↑" came from, and right-click on "UV value" resets it with Shift and changes its signs with Ctrl.
- Legacy look: a bone whose weight the brush painted away keeps its place on the vertex, so painting again at 50% gives the other half back to it, as in PMX Editor. A single bone painted by the QDEF brush is stored as BDEF1.
- Legacy look: "Show all vertices" cancels only hiding by selection and leaves the mask window as it was. Erasing ticked materials no longer hides the rest of the model unless PMX Editor would. The mask window can be stretched.
- Legacy look: "Decal area" has Cancel and changes nothing until OK, can be stretched, shows a picture dropped on it and remembers it, and draws the frame only while it is dragged.
- Legacy look: the anchor window can be stretched, bones in its tree are coloured by kind, the point coordinates have the vector menu and wait for Enter, and materials of an anchor switch the mask window to materials.
- Plugins of PMX Editor in the legacy look: the old view of a model holds morphs of every kind, the list of ten toon files, the "表情" frame and the morphs in display frames, and names bone kinds as PMX Editor does; new parts start with its values.
- Plugins of PMX Editor in the legacy look: choosing faces leaves the chosen vertices alone, and opening an .x file asks for its size while the plugin waits.
- Legacy look: limits of IK links come from `_data/IKLimit.txt` next to the program when a PMD file is opened and when an IK chain is made from the chosen bones.
- Plugins of PMX Editor can read and write VMD motions, build motions from events set frame by frame (VME) and preview them in the motion player, and edit the model in the form whose parts refer to each other directly.
- Legacy look: a plugin window that waits for an answer blocks the editor until it is closed, a plugin library that cannot be loaded is reported in a box with the whole error text, and "Load external plugins" stretches in width as in PMX Editor.
- Legacy look: plugins can write a copy of the model without renaming it, start a new model, add and convert files, build 3D text, move the camera and its up vector, read the inner lists of the tabs, and drive the masking, object, selection helper and weight painting windows. Models a plugin asks to remove with itself leave the view when it is released.
- Legacy look: OBJ files are written and read the way the OBJ plugins of PMX Editor do it, without mirroring or scaling, and import and export plugins are asked first for every file type.
- Legacy look: the "Plugins" menu holds only plugins of PMX Editor, as the original does; scripts stay in the command search and the console. Until the folder of PMX Editor is chosen, the menu has a row that asks for it. BMP, JPG and PNG pictures are imported as a textured plane even without that folder.
- Plugins of PMX Editor change only the part of the model they name, so edits made while a plugin window is open are no longer undone by it. Dragging a slider in a plugin is one undo step, and plugin lists have the colours of the editor's own lists.
- Legacy look: plugins of PMX Editor reach every window of the program. "Save window state" remembers and restores the open tab and the place, size and visibility of all windows; the body and joint masking plugin works in the main view and the second one; each view has its own display parameters, all of which plugins can read and set.
- Plugins of PMX Editor save their own settings when the program closes: it now waits up to 2.5 seconds for them.
- Legacy look: plugins of PMX Editor reach the transform window itself: they show, hide, move and stretch it, change its own display settings and choose which bodies and joints it shows.
- Legacy look: plugins open the motion player with their own model and motion, start and stop it, and hand it VME events, which it plays frame by frame.
- Legacy look: the transform window has display settings of its own. It starts with the usual ones instead of those of the 3D window, and "Save" in its settings keeps them in ViewSetting/_TransView.vdt, a file of the kind PMX Editor uses.
- Legacy look, transform window: the right side can be made wider and the border between bones and morphs can be dragged, as in PMX Editor; the window keeps its size when hidden and shown again.
- Legacy look, transform window: bones that are switched off are locked, recounting morphs for a pose first puts vertex and group morphs back to zero, and poses in the pose slider are forgotten when another model is opened but survive edits of the same one. Hiding the window closes its display, masking, physics and motion list windows for good, only the first dropped file decides what is done, and pasting text that is not a pose does nothing.
- Legacy look: "Load only" in the motion player changes nothing when the file has no keys of that kind, and only recording an AVI reports that it is done, as in PMX Editor.
- Legacy look: recording an AVI in the motion player asks for the compressor in the standard Windows dialog with every installed codec, as PMX Editor does; cancelling it cancels the recording.
- Legacy look: a posed model saved with physics on keeps the bodies, joints and soft bodies where the physics put them; with physics off its bodies grow with the scaled bones. Impulse morphs push the bodies in the transform window and the motion player.
- Flip morphs of PMX 2.1 work: the slider shows one of the listed morphs at a time.
- Legacy look: the motion player smooths edges with 2, 4, 8 or 16 samples, whatever the video card supports, and accepts any edge size. Its AVI counter and captions look as in PMX Editor.
- Legacy look: in the pose slider only ticked rows can be moved by hand and the window can be made lower. The morph sliders list the morphs of the display frames in their order, take typed values outside 0–1, and ignore dropped files that are not morph groups.
- Legacy look, transform window: the bone trees show names, unfold and follow the bone chosen in the list as in PMX Editor, and "Auto update" of the lists works. IK chains are numbered in order, "Copy pose" always includes morphs, mirroring a pose keeps the scale of the other bone, morphs made from poses get numbered names, and losing the selection no longer clears it in the main window. The VMD motion list and the IK window can be stretched.
- Legacy look: the motion player always shows its three file names and ignores the motion list while playing. File dialogs of the transform window, its sliders and the player open in the folders and with the filters of the original and suggest no names of ours.
- Legacy look: the transform window and the motion player treat motions as PMX Editor does. The player starts with the first motion of the standard list; "Enable motion" loads that list without opening its window; choosing a motion only puts it at its start and switches nothing on; a motion keeps playing after its row is removed, and a file dropped twice stands in the list once.
- Legacy look, transform window: menus have all access keys and marks of open windows, choosing an open window closes it, "Bone selecting" and the unlock button work as in the original, and Ctrl+X hands the selected faces over too. Recounting morphs for a pose shows its progress and can be cancelled, and a posed model asks for the file first and is saved without an extra message.
- Legacy look: "Check PMX" prints the report of PMX Editor — sections, counts, ○ △ × lines and the numbers of the objects at fault — in a window that can be resized. The report is made when the window opens, by the "Check" button and by the filters; checker plugins add their lines to it.
- Legacy look: memory cells of the object window keep only the kinds switched on in the toolbar, faces and anchor points included, and no longer touch materials and morphs. "Mirror weights" swaps only 左 and 右 at the ends of a bone name, takes the vertices when it opens and remembers the last number used.
- Legacy look: the second 3D window shares the sets of the selection helper with the main one, passes chosen bones to the transform window, starts with a look of its own and can save it, and closes its tool windows with itself.
- Legacy look: the "Create Primitive" window works as in PMX Editor: "New", "Edge" and "Name (auto)" boxes, its own material list, number fields with arrows, and values kept on every tab. Boxes, spheres, cylinders, tori and planes have the original vertices, the rope is a line with a soft body, and a new primitive is selected at once.
- Legacy look: text is built from a font chosen in the Windows font dialog, with the size, deviation and thickness of PMX Editor.
- Legacy look: the vertex editing mode of the object window (Ctrl+E) changes and restores only the six display settings PMX Editor does. In "Extended editing" the cursor position is shown before "Start", typed numbers take effect on Enter, and Alt+right-click no longer drops a bone chain.
- Legacy look: the selection helper takes only the kinds of objects switched on in the toolbar and is cleared when another model is opened.
- Legacy look: Ctrl+right-click on the UV "Apply" button of the object window copies U to V in every mode.
- Legacy look: the rows of the 3D window menu are always black, as in PMX Editor, except Undo, Redo and what a busy tool forbids; without a suitable selection they do nothing. The questions before deleting have the original wording. A broken effect is reported in every drawing mode.
- Legacy look: Copy Position takes the middle of everything selected, and setting a position moves the selected anchor points too. A frame or lasso leaves only faces whose corners are all selected, "Keep bone selection" also holds when faces are picked, and the handle comes back after a camera drag with selection off.
- Legacy look: QDEF leaves vertices with one weight as BDEF1, fixing the axis of a bone without direction is counted too, and new bones, bodies and materials have the names, sizes and settings of PMX Editor.
- Legacy look: the menus of the 3D window have the names and access letters of PMX Editor. A letter goes to the innermost open menu, and one shared by several rows only marks them in turn. While weights are painted, or the knife or the builder works, the keys of tools and kinds rest together with their buttons. Create Primitive and UV overlay have a check mark and close on the second click.
- Legacy look: Duplicate and Create Intermediate make full copies of bones, with IK, inheritance and flags, and leave the display frames alone. Join Vertices is one undo step. Average Face Normals counts every face equally. Half of the model takes only visible vertices, and the camera turns to the selected faces by their corners and planes.
- Legacy look: a press in the 3D window clears the selection of kinds whose buttons are off, faces are selected only with their button on or by Show Faces, and commands that add bones, bodies and joints leave the selection, the buttons and the list alone. A bone made from vertices has no parent.
- Legacy look: keys PMX Editor did not have (Escape, Ctrl+Minus, Ctrl+Space, Ctrl+Comma, Ctrl+Shift+S, Ctrl+Shift+Z) no longer act, and Ctrl+O and Ctrl+S work in the main window only.
- Legacy look: Smoothing Parameter applies the typed coefficient at once, Average Near Normals asks for the distance and looks for neighbours in the whole model, Join Near Vertices joins across UV seams in the middle of each group, and Delete Bad Faces looks only at the selected faces, as in PMX Editor.
- Legacy look: each border of the four views can be dragged along its whole length, the side views keep their position when switched off and on, and their buttons carry the characters and colors of PMX Editor. The button that turns a side view around no longer moves the main camera.
- Legacy look: the camera menu sets the reset position at once and only forgets it on request, and numpad 0 and 5 stand as close as in PMX Editor.
- Legacy look: Mirror Model reflects the whole model and swaps left and right in names, Create Mirrored copies everything selected to the other side, Mirror Selection moves the paired bones, Create IK builds the chain from the selected bones, Connect adds operation bones, and the two neighbour commands for faces select what they did in PMX Editor.
- Legacy look: Select All, Invert and the previous selection work on vertices, faces, bones, bodies, joints and anchors at once, for the kinds whose buttons are on. Face commands use the selected faces and leave them selected. Commands of the 3D menu ask the questions of the original and show their results in a box.
- Legacy look: in the 3D window Delete removes the selected bones, bodies, joints and anchors, and Shift+Delete the selected vertices; both ask first, as in PMX Editor. Before, Delete worked on one kind only and without a question. Deleting faces from the menu asks too.
- Legacy look: plugins of PMX Editor stand in Edit → Plugins in their own folders, with their own names and access keys, as in the original. The 3D window has a light title and opens right next to the main one.
- Tool windows open in the right colors, keep the size you give them and return to the window they were opened from when closed.
- Legacy look: the "Sending" window of the transform window has the fields of PMX Editor — all bones or only the moved ones, bones and morphs together or apart, the pause between files, and chains sent without IK.
- Sending to MMD: a file waits until MMD has closed its own message about the previous one; before, a pose sent together with the model came too early and was refused. The tilt of the camera is sent too.
- Legacy look: questions, warnings and results are message boxes of Windows. Tool windows always stay above the window they belong to, are minimized with it and take no place in the taskbar, as in PMX Editor; windows without a fixed size fit their contents.
- Legacy look: bodies, joints, bones, faces, vertices and normals lie over the model in the order of PMX Editor. "Front" hides vertices covered by faces instead of those whose normal looks away. The Weight mode paints the first three selected bones red, green and blue; Weight type, UV and additional UV have the original colors. Weight painting no longer replaces the drawing mode.
- Legacy look: the 3D handle and the bone icons have the shape and colors of PMX Editor, and additional UV is shown without the usual surface below it.
- Legacy look: Tab and Shift+Tab walk the fields of the main window and of the tool windows in the order of PMX Editor and skip menus, captions and toolbars; arrows move between buttons, Ctrl+Tab and Ctrl+PageUp/PageDown switch the tabs.
- Legacy look: the pose slider adds the shift of pose B to pose A, and gray grid lines run under the axes, as in PMX Editor.
- File dialogs belong to the window they were opened from and block it, as system dialogs do.
- The program has its own icon.
- The PMX Editor look is being made an exact copy of the original. The lists and the 3D view are two windows of the original size, other windows are windows of the system too. The menus have the original rows, order, access keys (Alt+F…) and check marks; whatever PMX Editor did not have is now in Help → About.
- The ten tabs work like the original ones: fields change the model at every letter (one undo step per field), rows have the colour boxes of materials, bones, morphs, bodies and joints, and the menus have the original rows, access keys and greyed-out items. The menu for copying three numbers is on the caption of the row.
- Lists keep their own selection. A single object picked in the 3D view is always shown in the list, several only for the kinds chosen in Edit → Lists.
- New in that look: the "Bone types" window, joint captions and limits for each kind of joint, joint help below the tab, and all soft-body settings with templates that can be edited in a file.
- Commands of the Edit menu ask first and show their result in a box, as in PMX Editor. Import and Export have their original windows: import a file as a new model, add it, or take only vertex positions or UV; export with a scale. Several files can be dropped at once.
- The 3D window of that look now behaves like the original: its handle with eleven modes, dragging of vertices, faces, bones, bodies and joints at once, the camera with its buttons, the four views with a movable cross, all nine drawing modes, the tools, single-letter keys and numpad views. Display settings (F1) and selection settings (F2) have every control of the original.
- Transform view (F9) of that look is a window of its own, as in PMX Editor: a copy of the model with its own camera, selection and undo. Drag bones with the handle or the Φ tool, set numbers and scale, switch IK, preview morphs, play a list of VMD motions with physics at 30 or 60 FPS, copy poses as text, and save, archive or apply the posed model, keeping its vertex morphs.
- Legacy look: Motion Player (Info menu of the 3D window), on a copy of the open model or with a model of its own. It plays VMD motions with their camera and light, with physics, at 30 or 60 FPS; keeps a motion fix that can be scrubbed and saved as VMD without physics; reads and writes the `.vdw` display settings; and records BMP frames or AVI, also with a transparent background.
- Legacy look: the Sub View window (F8, the «Д» button) – another 3D view with its own camera, display and selection that can be synchronized with the main one.
- Legacy look: child windows belong to their own parent (textures to the main window, tool windows to the 3D window), keep their place and size while closed, open at the cursor with Shift held.
- Legacy look: the 3D picture was compared with real frames of PMX Editor. Colours, toon shading, highlights, the shadow on the floor and the shadow of the model on itself, the grid and textures now match it. The "Shadow Settings" window has the map size, blur, strengths and range. Mip textures are off until you turn them on.
- Legacy look: anchors (Edit → Weight of the 3D window, F10) – cubes, spheres, cylinders and capsules at the bones that give vertices their weights. The window, its menus and keys are as in PMX Editor; anchors have mirrors, children, material and vertex masks, are dragged with the handle, are made from existing weights, and are kept in `.psk` files next to the model.
- Legacy look: the morph editor is a window with two views, as in PMX Editor: sculpt a copy of the model on the left, test the morph with the slider on the right. Mirroring, resetting, the archive, a second view, and creating morphs from model files dropped into the window all work.
- Legacy look: weight mirroring opens a window with the number of nearest vertices and a progress bar, and works like in PMX Editor.
- Legacy look: the UV overlay window follows the original (materials of the selection, margins in pixels, dropped files), and "Join textures" puts up to sixteen images into one.
- Legacy look: the effect settings window with one effect for the whole model, edge drawing, watching the file, and `fx.xml` files.
- Legacy look: the object settings window is a copy of the original – the same steps, axes and colours of the drag buttons, numbers with their copy menu, turning normals, a fixed axis, UV that loops at the edge or is clamped to it, and the Mirror menu. Mirrored editing now works for vertices, bones, bodies and joints, also with the handle and the Φ tool in the 3D view.
- Legacy look: masking hides only vertex points and keeps them from being selected; the model itself stays visible, as in PMX Editor.
- Legacy look: the icons of the 3D view strips look like the original ones.
- Legacy look: the archive window shows the chosen copy of the model in its own 3D view; copies can be reordered, removed, swapped with the open model or added to it, and `.pmx` files can be dropped into the list.
- Legacy look: Edit → Open plugin… is the original window that loads a plugin `.dll` from any folder and runs it; new-style plugins can be released and loaded again. The folder of PMX Editor is found around the plugin by itself. File formats of import and export plugins work in Import, Export and when files are dropped.
- Legacy look: the VMD motion list has the menus, keys and standard list file of the original.
- PMX check is a window with a text list and three filters.
- The working windows of the PMX Editor look are laid out as in PMX Editor: masking (by vertex range, bones, morphs or materials), display settings, selection, object settings, extended editing and primitives. In the object window you drag a button to move, rotate, scale, turn normals or edit UV; there are five selection slots and mirrored editing.
- Extended editing works as in PMX Editor: a click puts an object on the plane of the cursor and it is dragged until the button is released; chains of bones can be taken back; bodies are joined in a chain, linked to a bone, joints to two bodies; type, shape and group are set by a click or from the menu. The knife cuts only the edges the line crosses, Shift keeps it at 45°, and it can be limited to faces turned to you.
- Weight and UV painting (F6) is a copy of the original window: "Start" switches painting on, the painted bone is the one selected in the view, its parent and children are one click away, and there are an even and a soft brush with spraying, four bones at once, a range or a blend along a line, and UVs with four ways of blending. Shift+click picks the bone, Ctrl+click picks the weight or the UV under the pointer.
- Legacy look: masking, name restoring, the selection guide (presets are shared by all models), the morph slider, PoseSlider and the texture windows (texture, sphere and toon separately, opened by a click on the picture of the material) have the layout, menus, keys and behaviour of the original.
- The selection helper (F7) collects vertices, faces, bones, bodies and joints in lists and selects them again; named selections are in its menu.
- Vertex and UV morphs can be made by editing the model itself with any tool: the morph is the difference, and the model returns to its original shape. The same window opens an existing morph. Material morphs have their own window with all the numbers.
- Two sliders for previewing: all morphs by panel, and "Pose slider" that moves the model between two poses, bone by bone if needed. Two poses can be saved to and opened from the `.spd` files of PMX Editor.
- Name repair, tag editor, UV skin (frames on one image), copying UV, the decal area and the texture viewer look like the original ones.
- Colors of vertices and of selected vertices can be changed; the 3D handle can be larger or smaller and can hide while you drag it.
- In the PMX Editor look the menus of both windows have the original order and rows, including the ones that were missing: the model archive, clearing the history, the file version, copying and applying a position, the UV decal, cutting faces out, resetting and evening out weights, binding to the nearest bone, bodies and joints on bones, tip bones. They can be found by name in the new look too.
- The lists of that look have their original right-click menus and keys (Ctrl+I, P, D, R, L, J, K, X, N…). The keys work in the list you clicked last. IK links, morph offsets, frame items and anchors have menus and keys as well, and copied indices can be pasted into them.
- Double-clicking the name of a parent, target or morph item goes to it; Edit → Lists goes back. Bones listed before their parent are red.
- A right click on X, Y, Z fields copies or pastes all of them at once. Three numbers separated by commas or spaces fill the row too. A right click on a handle in the 3D view switches between moving, rotating and scaling, or hides it (both looks).
- SDEF → BDEF2, "Select nearest" and "Truncate" in the old menus do what they did in PMX Editor; before, they ran other commands.
- Help → Make a debug archive: the model with its unsaved changes, the file it was opened from, textures, effects, the log and a screenshot in one `.zip` for the developer. You choose what goes in, and nothing is sent anywhere. After a crash the program offers to make it.
- When the video card runs out of memory, textures or the 3D view become smaller; before, the program closed. The log of a run with such errors is kept in the `reports` folder.
- The ten standard toon ramps have exactly the shades of MikuMikuDance; before, they were approximate.
- With self shadow on, materials are shaded as in MikuMikuDance, including those that do not receive shadows.
- Models no longer lose their textures under ray-mmd and other effects when self shadow is on.
- Effects are compiled in the background and kept on disk: the window no longer freezes, and an effect opens at once the next time.
- When the program stops because of an error, a report stays next to its settings, and the next start says where it is.
- Fully transparent materials no longer cast shadows.
- Physics is tuned to the version of the engine inside MikuMikuDance: the chest of some models no longer moves far enough for the skin to show through the clothes.
- Right double click in the 3D view brings back the front view with the whole model, as in PMX Editor. With Ctrl it moves the centre of rotation to the point under the pointer.
- Every list has a right-click menu, in both looks: add, duplicate, remove, move, copy the indices, CSV. The click selects the row first.
- Materials can be merged, duplicated (faces only, with vertices, or with morphs too), and their properties copied to other materials, all together or one by one.
- The masking window has a right-click menu too: select the faces of a material, show only the selected ones, invert, remove the hidden ones.
- Legacy look: material properties are copied and pasted as text through the clipboard, in the format of PMX Editor, also between models and programs. Copies of materials go to the end of the list and get "+" in the Japanese name only.
- Legacy look: names, notes, colors and face vertices typed in the tabs reach every selected row. The four bones and weights of a vertex are always shown and are kept when the kind of deformation changes; "Normalize" follows the weight setting. A click in a field puts the caret there instead of selecting everything.
- Legacy look: deleting materials also deletes the morphs that became empty and says how many, and after deleting or merging no material is chosen, as in PMX Editor. The note of a material is saved when you leave the field; the list of shared toons keeps your last pick; the "Ambient" caption keeps its menu while the color follows the diffuse one.
- Legacy look: the fields of the Info, Vertex and Material tabs stand exactly where they do in PMX Editor, comments have a scroll bar, and a double click on "PMX version" tells the version the contents need.
- Legacy look: several scattered rows gather into one block when moved, as in PMX Editor; the last row is chosen after pasting CSV; the vertex and face fields show the row picked first. "Duplicate → All" of materials puts the rows of the copies into new morphs named "name+".
- Legacy look: the note of a material grows with the window. The texture windows offer your own picture editors from `TexEdit.txt` next to the settings, one program per line; the first one is used by "Open in Editor".
- Legacy look: the 3D view is lit by the formulas of PMX Editor. "Toon shader" switches the kind of lighting and leaves toon alone, toon "Type 2" and "Flat" have a look of their own, highlights are tinted by the texture, and a brighter light gives a darker self shadow.
- Legacy look: outlines get thicker as the camera comes closer and are also drawn in the weight, UV and coloured wire modes.
- Legacy look: changes of the display settings last until the program closes; "Save" keeps them for the next start together with bones, bodies, joints, grid, outline, perspective and "Front". "Open" and "Save as" use the `.vdt` files of PMX Editor, and its `_data/ViewSetting/_PmxView.vdt` next to the program is read at the start.
- Legacy look: turning effects on makes the light brighter and turning them off brings the usual colour back, as in PMX Editor.
- Legacy look: in the display settings numbers act on Enter with the limits of PMX Editor, a right click on a caption brings the usual number back, smoothing offers every sample count of the video card, and "Reset all" asks first. Without perspective the field of view is closed and the far limit follows "Z range".
- Legacy look: rings of round bodies and anchors stand at equal heights, "Bone weight" keeps vertices bound with zero weight, and colours of anchors are read from `_data/ListItemColor/Anchor.txt` next to the program.
- Legacy look: the wire modes and the selected faces no longer show through the model: only "Wire2" draws the edges of faces turned away from the camera. An effect is drawn in the "Wire" mode too.
- Legacy look: bones that are only an IK target or take rotation from another bone have the icons of PMX Editor, the line of a bone that starts behind the camera is not drawn, and the button of the shadow settings hides their window too.

## 0.6.0 — 2026-12-28

- New look: every part of the window is a panel you can move. Drag a tab to another edge, into another panel or out of the window; drag the border between panels to resize them; double-click a tab to expand it.
- Layouts keep the arrangement of panels. Five are ready-made (Standard, Bones and physics, Mesh and UV, Morphs and materials, Viewing), and you can save your own. The menu is at the top right.
- The PMX Editor look is now laid out like PMX Editor itself: every tab is the same form with the same fields in the same places, the lists have the same buttons below them, and the 3D view has the same strips of letters and coloured icons on a white background.
- In that look a field takes effect when you leave it or press Enter; Esc puts the old value back. Pasting "1; 2; 3" into one of the X, Y, Z fields fills the whole row. Ctrl+S saves the value being typed too.
- With View → 3D view in a separate window, the main window shrinks to the size of PMX Editor, as the old program had it, and grows back afterwards.
- What PMX Editor did not have is still there under Details, below the fields.
- Any list can be opened as its own panel next to the others. The UV map and the edit history can be panels too.
- FBX files whose last block is empty and lacks its end mark now open. Sites that export models with "Trident FBX Writer" produce such files, and Blender's new importer refuses them too. Their upside-down UV is turned the right way up.
- Textures of FBX models taken from Unity games are attached automatically when the material descriptions (`Materials/*.json`) and pictures (`Textures`) lie next to the model.
- Imported models no longer get a separate vertex for every triangle corner: corners with the same position, normal and UV become one vertex.
- Models drawn through post effects have smooth edges, as in MikuMikuEffect.

## 0.5.0 — 2026-12-27

- Settings and restore points from the early test builds, which were named PMX Rusted, move over on the first start.
- The command-line tool is now called `sabi-cli`.
- The program is now free software under the GNU GPL, version 3 or later.
- Updates: the program checks GitHub for a new release at startup and installs it if you agree. To check by hand, use Help → Check for updates. The previous version is kept next to the program.
- The morph list is grouped by MMD panel: brows, eyes, mouth, other, system. Click a header to collapse the group, Ctrl+click to select all of it. Up and Down move a morph within its group.
- A new morph is placed on the same panel as the selected one.

## 0.4.0 — 2026-12-26

- Edit history (F8, the Edit menu, or the undo counter at the bottom): every step with its time and what it changed. Click a step to go to it, back or forward.
- Restore points on disk that survive closing the program: the model as it was opened, every save, every 5 minutes of editing, a model closed without saving, and your own named points.
- If you undo several steps and then edit in another direction, the undone work is kept as a restore point.
- Pose mode: Ctrl+Z and Ctrl+Y undo and redo bone movements, morph sliders, reset and mirroring. Baking a pose into the model is undone as one step.
- The last pose can be restored after leaving pose mode, as long as the model stays open.
- Clicking an empty spot or pressing Esc clears the selection.
- The Visual C++ Runtime is no longer required. Without it, earlier versions did not start.

## 0.3.0 — 2026-12-23

- Bones in the 3D view are drawn as handles instead of plain lines. A circle can be rotated, a square can also be moved, a crossed circle rotates around its own axis, orange marks IK. The selected bone is red, a posed one is green.
- A bone can be picked by its handle or its beam, and its name is shown under the pointer.
- Hidden bones are no longer picked by accident. View → Show hidden bones brings them back.
- Bone size can be changed in the display settings.
- Fixed: weight transfer missed very large faces.
- Fixed: creating bodies from bones lost a joint when the parent came later in the list than its child.

## 0.2.0 — 2026-12-23

- Old `.dll` plugins work, including the ones that draw in the 3D view.
- Two window layouts, new and classic. Panels, buttons, keys and mouse can be customised.
- Opens PMX, PMD, OBJ, X, FBX, GLB and VRM, also straight from a `.zip`. Saves PMX, PMD, OBJ and X.
- Model merging, automatic cleanup, a check assistant with fixes, a UV editor, a weight brush.
- Knife, extrusion, primitives, skeleton and morph tools, soft bodies.
- Bullet physics, VPD poses, MME effects (`.fx`), scripts in Rhai.
- PMX 2.1 materials drawn as points and lines and with vertex colours.
- Interface in Russian, English, Japanese and Chinese.

## 0.1.0 — 2026-12-21

First version.

- Reads and writes PMX 2.0 and 2.1. A file that was not edited is saved byte for byte the same. Opens PMD.
- 3D view in the style of MMD: toon, spheres, outlines.
- Editing of materials, textures, bones, morphs, display frames, bodies and joints, with undo and redo.
- Vertex selection and weights, a gizmo to move, rotate and scale, basic mesh tools, batch edits.
- Plays VMD motions with IK and morphs. No physics yet.
