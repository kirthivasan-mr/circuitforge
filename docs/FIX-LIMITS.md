# CircuitForge | Limits and tasks

Problems found while using CircuitForge, and the work that makes it easier to use and proves it on real boards. New items are added as they turn up. `[ ]` means open and `[x]` means done.

**Priority:** P1 stops common work or breaks trust. P2 makes everyday work smooth. P3 makes starting easier or adds more proof.

**Item letters:** U is a bug found in use, E is ease of use and H is proof on real hardware.

The earlier list, from the audit of version 0.4.5, is in the Git history: `git show v0.4.7:docs/FIX-LIMITS.md`.

## Task order

Work from top to bottom.

| Step | Priority | Items | Task | Why here |
|---|---|---|---|---|
| 1 | P1 | U1 | Make Select work after an agent stops | Selecting parts is the most basic action |
| 2 | P1 | U3, E1, E2 | Reload when project files change, and explain errors clearly | These share one cause: the project folder changes while the editor is open |
| 3 | P1 | U4, U5, U6 | Place all parts on a board that already has some, and keep the outline the user asked for | An agent cannot finish the round sensor board without this |
| 4 | P1 | H1 | Make and test one simple board | The biggest gap: no board made with CircuitForge is known to have been built and tested |
| 5 | P2 | U2, E3 | Select and edit several components together | Both need the same multi-selection |
| 6 | P2 | E4 | Import part files with a button | Missing parts stopped the round sensor board |
| 7 | P2 | E5 | Show agent progress as steps | Users can see where the agent is |
| 8 | P2 | H2 | Finish, make and test the round sensor board | Harder than H1, so it comes after it |
| 9 | P2 | H3 | Publish the evidence for each board | Needs H1, then H2 |
| 10 | P3 | E6, E7 | Example projects and a short tutorial | Best made once the steps above are stable |
| 11 | P3 | H4, H5 | More kinds of boards, and a comparison of agents | Shows that the results repeat |
| 12 | P3 | E8 | Sign the installer | Needs a paid certificate |

## Bugs

| Item | Priority | Problem | Expected | Found |
|---|---|---|---|---|
| [x] U1 | P1 | After an agent stops, the toolbar shows **Select**, but clicking a component does not select it. The canvas acts like **Pan**. Clicking **Pan** and then **Select** makes it work again. | When **Select** is shown, components can be selected right away. | Reported by the user, 26 December 2026, version 0.4.8. **Fixed.** With Select on, only the pads and the origin of a part could be clicked. A click on the body of a part moved the view, as Pan does. Now a click anywhere on the part selects it. Not reproduced: that clicking **Pan** and then **Select** cures it. Test: `tests/select_ui.py`. |
| [x] U3 | P1 | The 3D view opens blank while an agent works on the project. Only the small text `stale revision` is shown. | The 3D view shows the saved board, or a clear message with a button that reloads the project. | Reported by the user, 26 December 2026, version 0.4.8, on a round board. **The round outline is not the cause.** Reproduced on copies: round and rectangular boards both open, and both go blank once any file is added to the project folder while the editor is open, such as `Custom.kicad_sym` made by an agent. `glb` in `src/project/model3d.rs` then refuses, because the folder no longer matches the revision the editor loaded. The editor does not reload after such file changes. **Fixed.** The editor takes in changed files, and the 3D view opens. If it cannot, the message says why and has a **Try again** button. Test: `tests/reload_ui.py`. |
| [x] U4 | P1 | Once a few parts are on the board, there is no way to place the rest in one go. `cf_layout` accepts only an empty board. `sync_pcb` adds the parts by itself, and its draft was blocked. It does not accept positions or an outline. | New parts can be added with chosen positions to a board that already has parts, and saved before routing. Parts that do not fit stay inside the outline or are listed as not placed. They never land outside the board or on a mounting hole. | Found in the user's round sensor board, 26 December 2026, version 0.4.8. Three mounting holes were saved first. Then `cf_layout` with 82 placements was refused because of them. `sync_pcb` put the new parts past the circle and on hole H3, and was blocked with 253 new errors, 211 of them open connections. **Fixed.** `cf_layout` adds the missing parts to a board that has some, and `cf_draft` saves them before routing. Parts without room are listed in `not_placed`. `sync_pcb` keeps new parts inside the outline too. Test: `tests/add_parts.py`. |
| [x] U5 | P1 | An agent can replace the outline the user asked for, here a 70 mm circle, with another shape and size. The draft passes without a warning. | The requested outline is remembered as a design rule. A draft that changes its shape or size is blocked until the user agrees. If the parts do not fit, the agent says so and offers choices: smaller parts, both sides, more layers or a larger circle. | Same project. After the refusals in U4, the agent drafted a 160 x 160 mm square, and it was allowed (`resize` in `core/src/board/placement.rs`). The agent then tried twice to save it. Codex's own approval check stopped that, not CircuitForge. The saved board stayed round. **Fixed.** The size asked for is kept in the project file. Another shape or size is blocked as `outline_changed` until the user agrees. A rectangle saved by 0.4.8 or older is protected once its size is stated again. Test: `tests/add_parts.py`. |
| [x] U6 | P1 | On a round board, `cf_layout` with `spread:true` answers `no free place for J1` and advises a larger board, although the parts fit. This happens when a position is given for a connector with a **PCB Edge** marker. | Edge connectors can be placed on the circle. If a stated position is wrong, the message names the edge rule and the position that works. It does not advise a larger board unless the parts really do not fit. | Same project. Tested on a copy: all 82 parts are placed when J1 has no stated position, and refused when it has one, even in the middle of the board. The marker must lie on the square around the circle, and `spread` never moves a part towards that edge (`core/src/board/placement.rs`). **Fixed.** Edge connectors sit on the circle. A wrong position is answered with the edge rule and a position that works, and `spread` moves the connector there. Test: `tests/add_parts.py`. |
| [x] U2 | P2 | **Ctrl+A** selects all the text in the window and no components. | **Ctrl+A** selects all components in the open view. In a text field it still selects that field's text. | Reported by the user, 26 December 2026, version 0.4.8. The editor has no Ctrl+A command (`document.onkeydown` in `ui/app.js`). **Fixed.** Test: `tests/select_ui.py`. |
| [x] U7 | P1 | Parts placed on the schematic lie outside the A4 or A3 sheet when the file is opened in KiCad, spread out instead of together. | The drawing lies inside the frame of its sheet. | Reported by the user, 26 December 2026. Nothing checked the sheet. **Fixed.** A sheet grows when its drawing does not fit (A4 to A0). A drawing on a sheet that was empty also moves to the middle. Saved parts are never moved: parts left of or above the frame are reported instead. Test: `tests/sheet_fit.py`. |
| [x] U8 | P1 | The board lies in the corner of the KiCad sheet, and its outline touches the frame. | The board lies in the middle of its sheet. | Reported by the user, 26 December 2026. New boards started at 10 mm, where KiCad draws its frame. **Fixed** for new projects: they start at 60 mm, and the sheet follows the outline. Boards from 0.4.8 and older stay where they are. Test: `tests/sheet_fit.py`. |
| [x] U9 | P1 | An agent cannot commit unfinished work. A new DRC or ERC error or an unrouted part refuses the whole draft, and the project stays blank. | A commit always saves the work and lists the errors. Only manufacturing needs a board without them. | Reported by the user, 26 December 2026, with an agent in Antigravity. **Fixed** for agents and for **Save project**. Still refused: files KiCad cannot read, files that changed on disk, and an outline change the user did not agree to. Test: `tests/save_errors.py`. |

## Ease of use

| Item | Priority | Now | Task | Done when |
|---|---|---|---|---|
| [x] E1 | P1 | The editor does not reload when an agent adds or changes files in the project folder. | Notice the change and reload the project. Never discard the user's unsaved edits: ask first. | A file added by an agent no longer blocks the 3D view, checks or saving, and an unsaved draft survives. **Done.** Test: `tests/reload_ui.py` and `tests/drafts.py`. |
| [x] E2 | P1 | Some messages use internal words, such as `stale revision` and `source changed`. | Say what happened and what to do, with a button that does it where possible. | None of these internal messages reaches the user on its own. **Done.** |
| [x] E3 | P2 | Several unlocked symbols can only be ticked in a list (**Apply to more parts**) to change their value, package or properties. | Add box selection, and move, copy and delete for several components at once. | A group can be selected by dragging and moved as one step that Undo takes back. **Done.** Parts on a PCB are copied and deleted in the schematic. Net labels do not move with a group yet. Test: `tests/select_ui.py`. |
| [x] E4 | P2 | A part that KiCad lacks needs files copied into the project and library tables edited by hand. | Add **Import part** for downloaded symbol and footprint files. Copy them, add the table rows and compare pins with pads. | A downloaded part can be placed without editing any file by hand. **Done.** Not tested by a script: the Windows file dialogs behind **Browse**. Test: `tests/import_part.py`. |
| [x] E5 | P2 | Agent work shows as a badge and a list of events. | Show the steps: parts, schematic, placement, routing, checks. | The current step and any blocked step are visible at a glance. **Done.** Test: `tests/steps_ui.py`. |
| [x] E6 | P3 | Sample boards are installed, but the editor has no way to start from one. | Offer 3 to 5 example projects that open as a copy. | A new user can open an example from the start window. **Done.** Four examples. Test: `tests/examples.py`. |
| [x] E7 | P3 | The introduction explains the idea, but does not lead through a design. | Add a 5-minute tutorial from an empty project to a checked board. | The tutorial can be followed without other help. **Done.** Nine steps, also in [TUTORIAL.md](TUTORIAL.md). Followed by a script, not yet by a new user. Test: `tests/tutorial_ui.py`. |
| [ ] E8 | P3 | Windows may warn when setup starts, because it is not signed. | Buy a certificate in the owner's name and sign the setup file and program. | Windows shows the publisher's name. |

## Proof on real hardware

Ordering, soldering and measuring are done by the owner. CircuitForge and the agents prepare the design, the files and the test plan.

| Item | Priority | Task | Done when |
|---|---|---|---|
| [ ] H1 | P1 | Design one simple board with an agent, such as an LED or USB-C power board. Order, solder and test it. | The board works, and its measurements are written down. **Prepared:** the design, order list and test plan are in [boards/button-led](boards/button-led/README.md). Ordering, soldering and measuring are open. |
| [ ] H2 | P2 | Finish the 70 mm round sensor board. Check the battery, radio and measuring parts separately. | The board is made, and each part has a test result. |
| [ ] H3 | P2 | Publish the design files, photos, measurements and mistakes of each board. | Someone else can repeat the build from the published files. |
| [ ] H4 | P3 | Make 3 to 5 different boards, such as power, sensor, microcontroller and 4-layer. | Each has a test result, including any that failed. |
| [ ] H5 | P3 | Give the same design tasks to different agents. Record how many finish, how often a person had to help and why drafts were refused. | A results table for each agent and version is in `docs`. |

## Not in this list

The owner will plan these later: tests with new users, and boards designed and built by other people.
