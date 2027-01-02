# CircuitForge | Limits and tasks

Problems found while using CircuitForge, and the work that makes it easier to use and proves it on real boards. New items are added as they turn up. `[ ]` means open and `[x]` means done.

**Priority:** P1 stops common work or breaks trust. P2 makes everyday work smooth. P3 makes starting easier or adds more proof.

**Item letters:** U is a bug found in use, E is ease of use, H is proof on real hardware and L is a limit found in review.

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

## Feedback from a first user, 27 December 2026

| Item | Priority | Problem | Task | Done when |
|---|---|---|---|---|
| [x] F1 | P1 | An agent designed in its own workspace although CircuitForge was connected. | Say it first in the instructions, which hosts cut at about 4,000 characters, and let agents make projects with `cf_open new`. | A new design opens in CircuitForge. **Done.** Test: `tests/new_project.py`. |
| [x] F2 | P1 | Boards got more vias than needed, and once 6 layers. | Make vias expensive in the router, name needless ones, ask before adding layers. | Small sample boards route with 6 instead of 18 vias. More layers need `accept`. **Done.** Tests: `router.rs`, `ipc.rs`, `tests/quality.py`. |
| [x] F3 | P1 | Parts and text lay on one another. | Leave room between parts and move text to free places. | No overlap in KiCad after placing. **Done.** Test: `tests/neat_sheet.py`. |
| [x] F4 | P1 | IPC rules were checked for track current only. | Add spacing by voltage, rings, hole depth and solder reliefs. Do not call a review clear while loads are unknown. | The final review lists them. **Done** for selected IPC-2221 rules. Test: `ipc.rs`. |
| [x] F5 | P2 | Every pin got its own power symbol, and blocks were not marked. | Add rails and titled frames. | One symbol for each rail. **Done.** Test: `tests/neat_sheet.py`. |
| [x] F6 | P1 | Nothing checked whether the datasheet was followed. | Keep the facts of each datasheet with their source and compare them with the schematic. | Missing or broken facts show in drafts and review. **Done.** Test: `facts.rs`, `tests/neat_sheet.py`. |
| [x] F7 | P2 | The agent progress covered the drawing. | Show Schematic, PCB and Routing only. Put errors in a tab of the bottom panel. | **Done.** Test: `tests/steps_ui.py`. |

## Agent session, 27 December 2026

From the log of a full design session between Codex and CircuitForge 0.4.10: a CAN sensor data logger, 80 x 60 mm, 2 layers, 99 parts. It ended with 0 unrouted connections, 0 DRC errors and 0 ERC errors, but the way there was long.

| Measure | Value |
|---|---|
| Working time | 42 minutes in two turns, stopped once with 8 connections open |
| CircuitForge calls | 124: 59 `cf_draft`, 37 `cf_inspect`, 25 `cf_transaction`, 2 `cf_layout`, 1 `cf_open` |
| Time inside CircuitForge | 9 minutes, of which about 4 minutes were autorouting |
| Codex's own approval check | 124 checks, 8 minutes. It ran before every call, also before calls that only read |
| Model input | 40 million tokens over 126 requests, mostly cached. The approval check read another 18 million |
| Refused calls | 22, of which 8 in a row before the first schematic draft was accepted |

| Item | Priority | Problem | Task | Done when |
|---|---|---|---|---|
| [x] A1 | P1 | The autorouter refuses a board whose ground pour is already saved: `copper pour without a net`. The agent had to undo the pour. KiCad 10 writes the net of a pour as `net`, and `core/src/board/specctra.rs` reads only `net_name`. | Read both forms. | A board with saved pours can be routed again. **Done.** A pour of a KiCad 10 board is read from `net`. Test: `routes_next_to_saved_pours_of_old_and_new_boards`. |
| [x] A2 | P1 | The autorouter stopped with 12, 9, 8 and 7 connections open and then said `no routes found`. It never moves tracks that are already saved, so a second run cannot free a blocked pin. The agent spent 14 minutes writing its own path finder in JavaScript and finished the board with it. | Let a run take up saved signal tracks that are in the way and route them again. Never accept a result with more open connections than before. | The saved board of this session with 8 open connections gets fewer without help from the agent. **Done.** Two changes. After the passes the router moves single tracks out of the way of a blocked link and routes them again (`router/rescue.rs`). When a pin stays shut in by saved copper, ordinary saved tracks are taken up and routed again (`router/again.rs`), and that only counts with fewer open connections. On the board of this session the old router stopped with 10 open. The new one finished it in 45 to 55 s, and a second run on the stuck board went from 10 to 0 in 75 s, both with no rule errors in KiCad. The same call through `cf_draft`: 0 open in 80 s. The result depends on time and machine: one of five runs without power tracks ended with 2 open. Give a dense board 60 s or more. |
| [x] A3 | P1 | A draft reports only the first mistake. Value of Y1, package of J1, footprint of L1, package and name of JP1, package of SW1 and the empty board each cost one more round. | Check all parts and list every mistake in one answer, with packages that fit. | One draft with several mistakes names them all. **Done.** One answer lists every wrong value, package and name with up to three packages that fit. A sheet edit with `sync_pcb` on a board without parts is accepted with a note. Test: `tests/one_round.py`. |
| [x] A4 | P1 | The tools do not say which calls only read. Codex therefore checks every call for risk: 8 minutes here. | Add the MCP annotations `readOnlyHint`, `destructiveHint`, `idempotentHint` and `openWorldHint`, stated truthfully. | `tools/list` returns them, and only calls that change project files count as changes. **Done.** `tools/list` returns the four hints. Only `cf_transaction` is destructive, only `cf_validate` is purely reading, because `cf_inspect` also stores datasheet facts, and no tool leaves the computer. Whether Codex then skips its own check is decided by Codex and was not measured. Test: `tests/mcp.py`. |
| [x] A5 | P1 | Schematic frames differ in size, do not line up and overlap, and leave most of the sheet empty. Nets are bare labels on the pins, which run into each other (`+5V_SYSDC_PRIO`, `LOAD1_SWLOAD_VIN`), and GND and supplies are text, not symbols. The agent saved the sheet with these findings open. | Follow the TinyTapeout sheet: lines of blocks with common edges, a sheet title, power symbols, short wires and net flags. Arrange the blocks in CircuitForge, not in the agent. | The logger drawn again has no overlaps, and the edges of its frames line up. **Done.** CircuitForge lines up blocks and parts when every part is in a group (`schematic/arrange.rs`), and draws power symbols, flags and joined rows (`schematic/dress.rs`). The logger drawn again: 13 blocks in lines on A2, nothing overlaps, the same 86 nets. |
| [x] A6 | P2 | The tab **Agent errors (9)** showed review notes as errors on a board without errors. The user had to ask what they were. | Count errors only. Show review notes under their own name. | A clean board shows no agent errors. **Done.** Missing copper and rule errors stay under Agent errors. Advice has its own tab, Review notes. Test: `tests/steps_ui.py`. |
| [x] A7 | P2 | The review listed 78 items, nearly all `distant_decoupling`, so the hot MOSFET was hard to find. | Put heat, width and clearance first, and join repeated notes of one kind. | The first items are the ones that matter. **Done.** Test: `heat_comes_first_and_repeated_notes_become_one`. |
| [x] A8 | P2 | `amend` was refused five times: a list position past the end, no way to drop `symbols`, items that were already there, and `autoroute` in an amended draft. | Say in the error what the draft holds and what to send. Let a corrected item replace the old one. | A corrected symbol or pin mark needs no `drop`. **Done.** Items with the same reference, title, pin or id replace the old one, `drop` takes names as well as positions, and `routes` may stand beside `autoroute`. Test: `tests/one_round.py`. |
| [x] A9 | P2 | `cf_layout` was called with positions from the corner of the board and refused, because it expects positions on the sheet, which start at 60 mm. | Accept `origin:"board"`, and name it in the error. | Positions from the corner of the board work. **Done.** Test: `tests/one_round.py`. |
| [x] A10 | P2 | New tracks cut the ground pour into islands. The agent wrote its own search for stitching vias. | Offer stitching vias as a ready fix. | A split pour can be joined with one call. **Done.** A `split_pour` advisory names every pour in pieces and holds one copper edit with the vias and short tracks that join them. On two scratch copies of the logger board, with every ground track and via removed, it joined 11 of 11 and 16 of 16 pieces with no rule errors in KiCad. Where nothing fits it says so and gives the place. Test: `tests/split_pour.py`. |
| [ ] A11 | P2 | An answer to `cf_draft` or `cf_inspect board` was often larger than 60 KB. | Leave out what did not change, and let `board` be filtered by part and net. | A routine draft answer stays below 15 KB. **Partly done.** `cf_inspect board` fell from 512 KB to 56 KB on this board and takes a part or net as `filter`. A routine draft fell from 53 KB to 18 to 24 KB, still above the goal. |
| [x] A12 | P1 | The 3D view looks flat and dark next to KiCad: parts, pads and silkscreen do not stand out. | Take over the colours and lights of KiCad's 3D viewer. | Compared side by side with KiCad on two boards. **Done.** Colours, light and materials follow KiCad's viewer. Compared on the logger and TinyTapeout. |
| [x] A13 | P1 | Opening the 3D view shows only a small text for up to a minute. It looks frozen. | Show a moving progress display with the current step and the time. | The user sees movement from the click until the board appears. **Done.** A panel with a moving mark, the current step and the time. Test: `tests/viewer.py`. |

Not a fault of CircuitForge: Codex refused two commits that would have left more connections open than before. J1, J2, J3, J6, J7, L1 and U5 have no 3D model, because the KiCad library has none for these packages.

## Feedback from a second user, 1 January 2027

| Item | Priority | Problem | Task | Done when |
|---|---|---|---|---|
| [x] G1 | P1 | An imported part cannot be changed or deleted, not even to add a 3D model later. | Add both to the library window. | A new 3D model reaches the board, and an unused part can be deleted. **Done.** A symbol or footprint that the design uses is not replaced. Test: `tests/import_part.py`. |
| [x] G2 | P1 | Silkscreen text lies on parts. | Cover parts without a courtyard, value text, text on the board and lines outside a courtyard. | KiCad reports no overlapping text. **Done.** Checked on 13 board copies. Test: `silk.rs`. |
| [x] G3 | P1 | The electrical type of a pin cannot be changed. | Add a pin inspector. | ERC uses the new type. **Done.** Test: `tests/pin_types.py`. |
| [x] G4 | P2 | Each start asks for a project. | Open the last project, and ask only the first time. | A start goes on where the user stopped. **Done.** Test: `tests/onboarding_ui.py`. |
| [x] G5 | P2 | Parts are placed without regard to noise. | Done: **Placement advice** groups the parts, warns about close pairs and suggests free places on a board without tracks. | The review names such pairs. |
| [x] G6 | P3 | Downloaded parts have to be unpacked by hand. | Done: **Import part** opens the ZIP. | A ZIP can be chosen in **Import part**. |
| [x] G7 | P1 | The footprint of a placed part cannot be replaced. | Done: click **Footprint** in the inspector. Tracks stay as they are. | `tests/footprint_ui.py` passes. |
| [x] G9 | P2 | Tracks that an agent worked out itself climb in tiny steps. | Done: they are made plain when sent, and **Straighten tracks** does it for saved boards. | `tests/straight_ui.py` passes. |
| [ ] G8 | P3 | SnapEDA and Ultra Librarian have to be searched in a browser. | Checked on 1 January 2027: both [SnapEDA's terms](https://www.snapeda.com/about/terms/) (5.1 j) and [Ultra Librarian's](https://www.ultralibrarian.com/legal) forbid automated access. SnapEDA allows it with written permission and has an [API on request](https://www.snapeda.com/get-api/), with a free version. Ask for access first. | SnapEDA has given access, or the item is dropped. |

## Open problems, 1 January 2027

From a review of version 0.4.12, in order of priority. Older open items stay in their own tables: E8 (signing), A11 (large agent answers), G8 (part sites) and H1 to H5 (real boards).

| Item | Priority | Problem | Task | Done when |
|---|---|---|---|---|
| [x] L1 | P1 | The editor has no Autoroute button. Only an agent or the command line can start the router. | Add the button with progress and cancel. | A board can be routed without an agent. **Done** in 0.4.13. Test: `tests/autoroute_ui.py`. |
| [x] L2 | P1 | Ground pours are shown in the editor but cannot be drawn or edited. | Add drawing, editing and deleting of pours. | A pour can be made and changed by hand, and Undo takes it back. **Done** in 0.4.13. Test: `tests/pours_ui.py`, `zone.rs`. |
| [x] L3 | P1 | The workflow tests in `tests/` run only on a developer's computer. CI runs the Rust tests and a script syntax check. | Run them in CI with KiCad and Chrome. | A push that breaks a workflow fails in CI. **Done.** `tests/run.py` and the job `workflows`. First green run on 2 January 2027, after two red ones that found faults in the 3D view and the web server. |
| [ ] L4 | P1 | Two different builds were released as 0.4.12. Copies of the first get no update notice. | Release 0.4.13. Never reuse a version number. | Every 0.4.12 copy is offered the update. **Prepared** on 2 January 2027. Tick this off when 0.4.13 is published. |
| [x] L5 | P1 | Nothing calculates circuit voltages and currents. A wrong resistor value or an overloaded part can pass ERC and DRC. | Calculate the operating point with the ngspice that KiCad installs, and compare it with part ratings. List parts without a model. | A test circuit with an overloaded resistor is reported. **Done** in 0.4.13. At rest only, and chips are not simulated. Test: `tests/simulate_ui.py`, `sim.rs`. |
| [ ] L6 | P2 | Dragging a track shows where copper gets too close, but does not avoid it. | Steer around obstacles. | A dragged track keeps its clearance. |
| [ ] L7 | P2 | Net labels stay behind when a group moves on the schematic. | Move labels with their group. | The nets are the same after the move. |
| [ ] L8 | P2 | Updating the PCB adds parts, but does not reroute existing tracks. Tracks do not follow a flipped part or a replaced footprint. | Offer to reroute the affected nets. | A changed part can be reconnected in one step. |
| [ ] L9 | P2 | Repeated and deeply nested sheets have limited editing. | Support them for placing and wiring. | A project with a repeated sheet can be edited. |
| [ ] L10 | P2 | Datasheet facts come from the agent. A misread datasheet can pass the checks. | Show each fact with its source page for the user to confirm. | The review separates confirmed facts from unconfirmed ones. |
| [ ] L11 | P2 | Only KiCad 10.0.8 and later 10.0 versions are accepted. 10.1 would be refused. | Test new KiCad versions early and extend the check. | The next KiCad version works when it is released. |
| [x] L12 | P2 | `tests/package.py` packs local `.history` folders from `samples/`. | Leave them out. | A package from a used checkout holds no local history. **Done.** `local()` in `tests/package_samples.py` decides it for both ZIPs, and the installer has the same list. Checked with planted folders: the old installer packed 22 such files, the new one none. |
| [x] L13 | P2 | `OVERVIEW.md` is out of date. It lists net classes as open, but the router supports them. | Bring it up to date. | Its open items match the program. **Done** on 2 January 2027. |
| [ ] L14 | P3 | The router has a fixed 0.05 mm grid, at most 2,048 pads, no new blind or buried vias and no curved tracks. | Try a finer grid near small pads first. | A fine-pitch test board routes. |
| [ ] L15 | P3 | Differential pairs and length matching exist, but no impedance calculation. | Calculate the width and gap from the board stack. | The result agrees with a known calculator. |
| [ ] L16 | P3 | There are no voltage or frequency plots, and a manufacturer's SPICE model cannot be attached. Needs the operating point above. | Add plots and model import. | An RC filter shows the expected response. |
| [ ] L17 | P3 | Only Windows is supported. The Linux window is untested. | Test and package for Linux. | The workflow tests pass on Linux. |
| [ ] L18 | P3 | The built-in AI chat was tested only with a fixture, not a live model. | Test it with a live model. | The results are written down. |
| [ ] L19 | P3 | The update button has no automatic test. | Add one with a local release answer. | The test covers finding, downloading and checking an update. |
| [ ] L20 | P3 | Part stock, price and end-of-life state are not shown. | Find a source whose terms allow it. | The parts list shows them. |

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
