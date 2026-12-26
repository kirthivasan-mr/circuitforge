# CircuitForge | Limits to fix

Audit of version 0.4.5 on Windows 11 with KiCad 10.0.8, 26 December 2026. The tables describe the limits as they were found. A tick means fixed. See [State of the fixes](#state-of-the-fixes) for what was done, what was checked and what is still open.

**Evidence:** *Tested* means seen while running the program on copies of real boards. *Code* means read in the source and not run. *Docs* means stated in the project's own documents. *User* means reported by the user. *Log* means read from a recorded agent session.

**Priority:** P1 stops common work. P2 limits what can be designed. P3 is polish or release work.

## Fix order

Work from top to bottom. All P1 steps come first. Each step groups items that change the same code.

| Step | Priority | Items | Why here |
|---|---|---|---|
| 1 | P1 | A1, A2 | The board vanishing makes the app look broken, and the fix is small and local |
| 2 | P1 | A3, A5, E2 | Lets agents save placement early and stops text overlaps from wasting finished work |
| 3 | P1 | A4, A6 | New agent instructions: parts list first, then current and track widths |
| 4 | P1 | T1, T2, T3 | The schematic must be readable before anyone can check agent work |
| 5 | P1 | V1 | Dark green board without glare, so tracks can be checked in 3D |
| 6 | P1 | E1, E3, E4 | Finished boards can be exported |
| 7 | P1 | B1, F1 | A KiCad update or a large board must not stop all checks |
| 8 | P1 | R1 | Autorouting with parts on the back |
| 9 | P2 | A7, A8, A9 | Fewer failed calls and faster agent sessions |
| 10 | P2 | B3, Q1, Q4 | Automatic tests and an honest README protect the later work |
| 11 | P2 | F2, F3, F4 | Faster checks |
| 12 | P2 | T4, D1, D2, D3, D4 | Everyday editing gaps |
| 13 | P2 | S1, S2, S3 | Larger and more varied boards |
| 14 | P2 | R2, R3, R4 | Autorouter coverage |
| 15 | P2 | E5, E6 | More export formats and manufacturer rules |
| 16 | P2 | C1, B2, B4 | Real AI models, signing and Linux before a wider release |
| 17 | P3 | D5, D6, D7, D8 | Editing polish |
| 18 | P3 | F5, R5, C2, C3 | Smaller limits |
| 19 | P3 | B5, B6, B7, Q2, Q3 | Build and test upkeep |

After each step: run the Rust tests and the matching workflow tests, tick the items below, and check the result on a real board.

## 1. Export

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] E1 | P1 | A grounded `C…` capacitor more than 5 mm from the nearest matching IC pin blocks the manufacturing ZIP, even a bulk capacitor. No override was found. | Tested: the finished logger has 0 DRC errors and 0 unrouted connections, but was refused because of C5, C6, C7, C10 and others | `core/src/board/review.rs`, `src/project/quality.rs` | Make it a warning the user can accept, and record that in `Review.json` |
| [x] E2 | P1 | Silkscreen overlap blocks the ZIP. | Tested: 1 overlap reported as blocking on the logger, 199 on Tiny Tapeout | `src/project/quality.rs` | Same: a warning the user can accept |
| [x] E3 | P1 | Missing courtyards, and outlines over about twice the parts' area or size, block the ZIP. | Courtyard tested on the Divider sample, outline from code | `src/project/quality.rs`, `core/src/board/placement.rs` | Same: a warning the user can accept |
| [x] E4 | P1 | A finished KiCad board cannot be exported until a change is made and saved in CircuitForge. | Tested on the command line. The app's rule is from code | `committed` in `src/project/manufacturing.rs` | Allow export of an unchanged board that passes the full checks |
| [x] E5 | P2 | The ZIP holds only Gerbers, drill files, BOM, positions and reports. No PDF, STEP, IPC-2581 or ODB++. | Tested: a real 17-file ZIP. Formats from code | `src/project/manufacturing.rs` | Add optional outputs through `kicad-cli` |
| [x] E6 | P2 | Only two generic fabrication profiles, for 2 and 4 layers. No manufacturer rules. | Code | `src/project/quality.rs` | Load profiles from a file, then add 6 and 8 layers |

## 2. Autorouter

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] R1 | P1 | One part on the back of the board makes it refuse the whole board. | Tested: "unsupported footprint" | `core/src/board/specctra.rs` | Read back-side pads. Saved back parts are already mirrored |
| [x] R2 | P2 | One part not at a 90° step makes it refuse the whole board. | Tested: "unsupported rotation" | `core/src/board/specctra.rs` | Support any angle, using outer bounds for the pads |
| [x] R3 | P2 | It refuses an outline it cannot close. | Tested on Tiny Tapeout. The cause was not investigated | `core/src/board/outline.rs` | Find the cause first, then report where the gap is |
| [ ] R4 | P2 | It does not create blind or buried vias or curved tracks, and does not narrow a track to enter a fine-pitch pad. | Docs | `core/src/board/router.rs` | Start with narrowing at pads |
| [x] R5 | P3 | Size limits: 2,048 pads, 20 million grid positions, 2, 4, 6 or 8 layers, and a fixed 0.05 mm grid. | Code | `core/src/board/router.rs` | Measure on larger boards before changing |

## 3. Schematic to PCB

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] S1 | P2 | Starter layout works only from the blank CircuitForge template. | Tested | `core/src/board/layout.rs` | Accept any empty board with an outline |
| [x] S2 | P2 | 1 to 40 parts, one sheet, single-unit symbols only. | Code, Docs | `core/src/board/layout.rs` | Multi-unit parts first, then child sheets |
| [x] S3 | P2 | Parts must be placed within a 100 × 70 mm area. | Code | `LIMITS` in `core/src/board/placement.rs` | Use the board outline |

## 4. Editing

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] D1 | P2 | Parts cannot be flipped to the other side. | Docs | `core/src/board/edit.rs` | Add a flip operation that mirrors layers and pads |
| [x] D2 | P2 | Manual tracks go on front or back copper only. | Tested for agents: "unsupported trace layer" on In1.Cu | `core/src/board/edit.rs`, `src/api.rs`, `ui/studio.js` | Allow the inner layers the board has |
| [x] D3 | P2 | Tracks do not follow parts that an agent moves. | Docs | `ui/copper.js` has the planner | Move the planner to Rust |
| [x] D4 | P2 | New symbols go on the root sheet only. Nested and repeated sheets have limited editing. | Code, Docs | `core/src/board/schematic.rs` | Allow direct child sheets first |
| [x] D5 | P3 | Parts with their own zones, text boxes, groups or dimensions cannot rotate. | Docs | `core/src/board/edit.rs` | Rotate those items with the part |
| [x] D6 | P3 | Dragging tracks does not avoid other copper. Curved tracks can only be deleted. | Docs | `ui/copper.js` | Show conflicts while dragging |
| [x] D7 | P3 | Undo keeps 100 steps, in memory only. | Code, Docs | `ui/studio.js` | Save history with the draft |
| [x] D8 | P3 | Edits need board format 20241229 or 20260206. Older boards can be read but not edited until upgraded. | Tested with 20221018 | `core/src/board/edit.rs` | Offer the upgrade in the error message |

## 5. 3D viewer

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] V1 | P1 | Too much light and reflection on the board, so the tracks are hard to see. | User. The lights and reflections are in the code; the exact cause was not tested | `studio` and `showBoard` in `ui/viewer.js` | Make the board and solder mask dark green and matte, with less reflection and light. Keep the tracks clearly lighter than the board |

Done when: tracks are easy to see from the angled, Top and Bottom views and while turning the board, with no bright glare. Pads, silkscreen and parts stay clear, and Parts and See-through still work. Compare before and after pictures, then run `tests/viewer.py`.

## 6. Schematic text

Text overlaps and is cut off, so labels are hard to read. Reported with a screenshot of an LM74700-Q1 circuit (C1, C2, PWR_FLAG). The causes below come from reading the code and were not tested.

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] T1 | P1 | Net labels are cut off by the part: `VIN_FUSED` shows as `VIN_` and `LM_VCAP` as `LM_V`. Labels always run to the right, and parts are painted over them. | User, Code | `drawSheet` in `ui/studio.js` | Use each label's saved direction and alignment, so left-side labels run away from the part. Paint labels after parts |
| [x] T2 | P1 | Pin names sit outside the part and collide with labels and pin numbers: `GND` on `GND`, `VCAP` and `EN` under the pins. A symbol with no saved name offset is treated as offset 0, which draws names outside. | User, Code. Likely cause | `pin_name_offset` in `core/src/board/schematic.rs`, `drawSymbol` in `ui/studio.js` | Use KiCad's default offset when none is saved, so names go inside the body |
| [x] T3 | P1 | Part names and values overlap the labels on top pins: `LM74700-Q1` over `LM_GATE`, `100n` over `VIN_FUSED`. Their position is calculated, without checking for labels. | User, Code | `drawSymbol` in `ui/studio.js` | Use the text positions saved in the file, or move the text clear of labels |
| [x] T4 | P2 | PWR_FLAG is drawn on top of C1. | User | Placement in the sheet; `core/src/board/schematic.rs` | Warn when a new symbol overlaps another, and leave space around parts |

Done when: on the LM74700-Q1 sheet no text overlaps other text or is hidden by a part, at normal zoom and for parts at all four rotations. Compare with the same sheet in KiCad.

## 7. Speed and project folders

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] F1 | P1 | KiCad checks stop at 120 s, so large boards may fail. | Limit from code. No timeout was seen | `run_kicad` in `src/project.rs` | Make it configurable, and show progress with Cancel |
| [x] F2 | P2 | Every check runs KiCad on the whole board. | Tested: 11 s for one small logger edit. Checking Tiny Tapeout took 77 s with other tests running | `src/project.rs` | Reuse the original board's report while it is unchanged |
| [x] F3 | P2 | All files in the project folder are hashed on each read and copied for each check, even unrelated ones. | Tested: a 300 MB file raised a read from 0.06 s to about 0.7 s | `tree` in `src/project.rs` | Skip unrelated files, or reuse hashes of unchanged files |
| [x] F4 | P2 | A folder link (junction) inside a project makes it refuse to open. | Tested: "links unsupported" | `tree` in `src/project.rs` | Skip links outside the design files and warn |
| [x] F5 | P3 | On the command line, projects in the same parent folder share one lock and block each other. | Tested: "project busy" | `src/project.rs` | Use one lock per project |

## 8. AI and analysis

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] C1 | P2 | The built-in chat has been tested only against a fake model. | Docs | `src/chat.rs`, `tests/studio.py` | Test with real local and hosted models |
| [x] C2 | P3 | A chat turn is limited to 64 actions and cannot run checks or save. | Docs | `src/chat.rs`, `ui/chat.js` | Offer a check after each turn |
| [x] C3 | P3 | Heat and current figures are estimates. There is no SPICE simulation. | Docs | `core/src/board/loads.rs` | Keep the estimate label. Treat SPICE as a separate project |

## 9. Build and release

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] B1 | P1 | Checks accept only KiCad 10.0.8 and 10.0.9. 10.0.10 would be rejected. | Code | `check_board` in `src/project.rs` | Accept later 10.0.x versions with a notice |
| [ ] B2 | P2 | The setup and app are not digitally signed, so Windows may warn users. | Tested | `installer/CircuitForge.iss` | Get a code signing certificate |
| [x] B3 | P2 | No automated CI. | Checked: no `.github` folder | Repository | Run format, Clippy and Rust tests on each push |
| [ ] B4 | P2 | The desktop window is Windows only. The current version is untested on Linux. | Docs | `src/native.rs` | Test the command line and MCP server on Linux first |
| [x] B5 | P3 | The Rust version is not pinned. | Checked: no `rust-toolchain.toml` | Repository | Add `rust-toolchain.toml` |
| [x] B6 | P3 | Without `windres`, the app builds with only a warning and has no icon. | Code | `build.rs` | Fail release packaging if the icon is missing |
| [x] B7 | P3 | A clean build with Rust tests took 2 min 50 s. | Tested | `Cargo.toml` | Cache dependencies in CI |

## 10. Tests and documents

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] Q1 | P2 | `logger_repair.py` fails because it expects an older report format. The routing itself worked. | Tested | `tests/logger_repair.py` | Compare only the segment and via counts |
| [x] Q2 | P3 | `copper_ui.py` timed out once under load, then passed alone. | Tested | `tests/copper_ui.py`, `tests/editor_wait.py` | Allow a longer wait |
| [x] Q3 | P3 | Tests never clean up `.lab`, which had reached 4.9 GB. | Tested | `tests/` | Delete the folder when a test passes |
| [x] Q4 | P2 | "Known limits" in the README does not mention the export blocks or autorouter refusals. | Checked | `README.md` | Add them until they are fixed |

## 11. Agent workflow

Reported by the user after watching Antigravity and Claude work. Checked against the recorded log of one session: the `antigravity` buck converter project, 26 December 2026, 13:55 to 14:41, 32 parts. The log supports the causes below, but they were not reproduced separately.

| Item | Priority | Limit | Evidence | Where | Suggested fix |
|---|---|---|---|---|---|
| [x] A1 | P1 | The whole board disappears when an agent aborts a draft, then comes back with the next one. The view returns to the saved project, and the saved board was still empty: the first board was saved at 14:34, after 5 routed drafts were aborted. | User, Log, Code | `followEvent` in `ui/app.js` | Keep showing the last draft, marked "not saved", until a new draft or a save replaces it |
| [x] A2 | P1 | The board also disappears when an agent pauses. After 20 s without a call the app decides the agent stopped and returns to the saved project. The log has 44 such pauses while the agent was still working. | Log, Code | `AGENT_IDLE` and `stopFollow` in `ui/app.js` | Keep the last draft on screen, and show "waiting for agent" |
| [x] A3 | P1 | An agent cannot save the placement before all routing is done. The draft with 32 placed parts was refused because of its 65 open connections, so every retry had to send the whole layout and about 79 routes again. | Log | `core/src/policy.rs`, `src/project.rs` | Allow open connections when saving a new layout, clearly marked "not routed". Keep them blocked for manufacturing |
| [x] A4 | P1 | Agents look for parts bit by bit. The session made 127 library lookups: 82 in the first 15 minutes before anything was placed, and 45 more after the last save. The instructions never ask for a full parts list first. | User, Log, Code | `INSTRUCTIONS` in `src/api.rs`, `docs/PHASE2.md` | Use the order below. Tell agents to look parts up in batches, which the tool already allows (32 per call) |
| [x] A5 | P1 | Small silkscreen text overlaps block a whole draft. Three fully routed drafts in a row were aborted for 1 or 2 overlaps each. The app's log showed only "blocked by checks (0 new)". | Log | `src/project/quality.rs`, `describe` in `ui/app.js` | Make it a warning for drafts, or move the reference text automatically. Always show the real reason |
| [x] A6 | P1 | Tracks are drawn very thick without a reason. Saved widths are 3 mm on `VIN_IN`, 2 mm on `VIN_FUSED` and `VBUS_SENSED`, and 1 to 1.5 mm for GND on the back. The agent sent these widths itself; the autorouter was not used. GND has no copper pour, so it became long thick tracks. The project has no net classes, no current was given, and the final review was never run. | User, Log | `INSTRUCTIONS` in `src/api.rs`, `core/src/board/loads.rs` | Ask for the current of each power net before routing and return a suggested width. Prefer a GND pour. Warn when a track is far wider than needed or than its pad. Wide tracks can be right for high current, so explain each width |
| [x] A7 | P2 | `cf_layout` reports one placement problem at a time. 17 of 25 layout calls failed, 14 of them for overlapping parts. | Log | `core/src/board/placement.rs` | Report all overlaps at once, with the distance needed. Offer to space the parts automatically |
| [x] A8 | P2 | Some refusals do not say what to change, so agents repeat them: "invalid or duplicate reference" three times in a row, "starter layout changed" twice. | Log | `core/src/board/schematic.rs`, `src/project.rs` | Name the item and the correction in every message |
| [x] A9 | P2 | A blocked draft cannot be corrected. The agent has to abort it and send everything again. | Log | `src/project.rs` | Let a new draft start from the blocked one and change only the faulty items |

**Order the agent instructions should require:**

1. Restate the task: inputs, outputs, voltages, currents and board size. Ask the user about anything important that is missing.
2. List **all** parts at once: reference, value, rating, package and purpose, including connectors, protection, decoupling, test points and mounting holes.
3. Look up every part in batches and confirm its package and pins. Show the finished list to the user.
4. Set the current and track width for each power net, and decide on ground pours.
5. Draw the whole schematic, check it and save it.
6. Place all parts, check and save the placement.
7. Route, check and save. Correct only what was refused.
8. Run the final review, fix what it finds, then report.

Go back to the parts list only when a check shows that a part is missing or wrong, and tell the user why.

Done when: the same buck converter task shows one parts list before the first placement, the board never goes blank, placement is saved before routing, and every power track has a stated current and width.

## Test results behind this audit

- All 84 Rust tests passed, including the two that need KiCad's libraries. Format and Clippy were clean.
- All workflow scripts that were run passed in the end, except `logger_repair.py`.
- Not run: the installer and packaging tests and `logger_suite.py`, because they can overwrite release files or `output/`. A few helper and special-purpose scripts were also not run.

## State of the fixes

26 December 2026, part of version 0.4.6.

**Still open**

| Item | What is missing |
|---|---|
| B2 | Signing needs a certificate that has to be bought in your name. |
| B4 | Left for later: Windows comes first, Linux is the next target. The CircuitForgeLab WSL machine has KiCad 10.0.9 but no Rust. `tests/linux.sh` was updated for the current files but not run. CI builds and runs the Rust tests on Ubuntu once it is pushed. |
| R4 | Tracks narrow at fine-pitch pads. New blind or buried vias and curved tracks are not made. |

**Ticked, with a remaining limit**

| Item | Note |
|---|---|
| A4, A6 | The instructions now ask for the full parts list first and a current for each power net. This was not repeated with a real agent on the buck converter task. |
| B3, B7 | Runs on Windows only for now. |
| Q3 | Most of the 4.9 GB was not test output but the disk of the CircuitForgeLab Linux machine in `.lab/linux`. Keep it. |
| C1 | Tried with a real local model, Qwen3.5 4B (2-bit) in llama.cpp. The connection, answers, drawing and the check button work, at 30 to 37 s per answer. The model itself is too small: it answered a question correctly, but failed to place and wire two parts, and built a divider without wires. The time limit is now 5 minutes instead of 100 s, because the first try ran into it. No hosted model was tried. |
| C3 | The estimate label stays. SPICE is a separate project. |
| D1 | Tracks do not follow a flipped part. Parts with dimensions, tables, images or custom pad stacks are refused. |
| D4 | Deeper and repeated sheets still have limited editing. |
| D6 | Conflicts are shown while dragging, not avoided. Curved tracks can still only be deleted. |
| R3 | Tiny Tapeout has part of its outline inside the USB connector footprint. That is read now. Other open outlines are reported with their position. |
| R5 | Measured on Tiny Tapeout: 25 million cells, 3 to 7 s, 720 MB. The limit is now 32 million cells instead of 16 million. Pads, layers and grid step are unchanged. |

**Checked on real boards**

- Autorouter: the logger, the logger with two parts on the back and two turned by 30° and 45°, and Tiny Tapeout each end with 0 unrouted connections and no new DRC errors.
- Flip and turn: compared with KiCad's own result, item by item. 35 logger parts (785 items) and 20 Tiny Tapeout parts (225 items), 0 differences.
- Child sheets: a capacitor was placed on the RP2040 sheet of Tiny Tapeout. The overlap warning named the parts it covered.
- 3D view: before and after pictures of the logger and the USB-C DAC from an angle, top, bottom and see-through.
- Schematic text: the LM74700-Q1 sheet in `tests/sheet_text_ui.py` at all four rotations, compared with KiCad's SVG export.

**Tests:** all 95 Rust tests, format and Clippy pass, and so do the workflow tests. The installer and packaging tests pass with the 0.4.6 files. Not run: `logger_suite.py` and `upgrade_kicad10.py`.
