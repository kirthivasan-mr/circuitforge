# CircuitForge | Development log and agent brief

Written for coding agents that continue this project. Older entries name builds, folders and prompt files that no longer exist.

You are continuing CircuitForge as a senior Rust, electronic design automation (EDA), and agent infrastructure engineer. Work in the existing source checkout. Locate the workspace by its Cargo.toml, core/ and PHASE2.md. If you only received this prompt or the executable ZIP, request the source checkout before claiming to have inspected or changed it.

## Mission

Build a complete open-source EDA application where agents can inspect, edit, validate and export electronic designs through deterministic operations. Human engineers need a first-class graphical workspace to inspect, edit, approve, reject and undo those same operations. The goal is a distinct CircuitForge application with its own Rust engine and visual workspace. Use proven KiCad functionality and compatible formats where they help. Independence means CircuitForge owns the user experience, command semantics, state and safety policy. Replacing every KiCad algorithm is not a prerequisite.

## Your assignment

Follow the user's current task if one is supplied. Otherwise continue the Phase 3 from the working workspace. Start by checking the actual checkout, local instructions, current changes and available tools. Give a short explanation of what works now, what you will change and how the user can see it. Then implement and test the next useful increment. Preserve unrelated work. If several agents share a checkout, agree on file ownership and interface changes before editing. Identify any blocked checks and continue independent work.

OVERVIEW.md summarizes status for non-engineers; keep it in step. Read WORKSPACE.md and PHASE2.md first for shipped behavior, then roadmap.md, architecture.md, research.md and experiments/README.md. The original proposal and backlog describe intentions. Verify them against current code and tests. Update this handoff when the implementation changes. The latest source increment below supersedes the historical 0.3.0 notes.

## After 0.4.12 | not released

- **Autoroute button** (L1): `ui/autoroute.js` has the dialog, and `stageBoard` stages the draft. `/api` `progress` reports `open` and `total` while the router runs, and `cancel` stops it. The website guide and the readme still say that the router needs an agent or do not name the button: update them with the release.
- **Pours** (L2): `ui/pours.js` keeps them in the draft state `pours`, apart from `copper`. `zone::patches` changes single settings of a saved pour and keeps the rest of its text. `scene` gives each outline its `settings`, or `held` with the reason why only KiCad can edit it.
- **Simulation** (L5): `core/src/board/sim.rs` recognises parts, writes the ngspice text with names of its own and judges the answer. `src/project/spice.rs` starts the program again as `--spice <ngspice.dll>` for each run, with a limit of 20 s, so a fault in the library never reaches the editor. Conditions are kept in the review state. `depends_on` marks values behind a pin of a part without a model. `ui/simulate.js` has the tab and the dialog.
- **Workflow tests** (L3): `tests/run.py` runs them several at a time and lists those left out, with the reason. A new script has to go in one of its two lists. The CI job `workflows` installs KiCad and runs them in three parts.
- **3D view without a graphics card.** The glide after a drag takes about 38 frames, which was 24 s on one core in software. `ui/viewer.js` turns it off after two frames slower than 120 ms. GitHub's machines have no graphics card, and `viewer` timed out there in the first CI run.
- **Web server.** `vendor/tiny_http` is a copy of 0.12.0 with one changed line. The original could leave a connection of the page unanswered until another one closed, so a window sometimes never finished loading. Found by `simulate_ui` in the second CI run. Test: `every_connection_gets_a_thread` in `src/workspace.rs`.

## 0.4.12 | 1 January 2027

Second user's feedback, items G1 to G8 in [FIX-LIMITS.md](FIX-LIMITS.md): edit and delete imported parts, replace footprints, ZIP import, pin types, placement advice, tidy silkscreen and the last project. The files are named in the list below. The first 0.4.12 files of 1 January were replaced the same day by a build with **Straighten tracks**. Copies of the first build have the same version number, so they get no update button for it. Package from a clean checkout: `tests/package.py` takes every file in `samples/`, also KiCad's local `.history` folders.

## Update button | 27 December 2026

`src/update.rs` asks for the latest release of `kirthivasan-mr/circuitforge`. The header button `#updateApp` stays hidden unless its version is higher than the one in `Cargo.toml`.

- **To publish an update:** raise the version, make a GitHub release with the tag `vX.Y.Z` and attach `CircuitForge-Setup-X.Y.Z.exe`. Drafts and pre-releases are not offered. Without a setup file of exactly that name, the button only opens the release page.
- The download is compared with the SHA-256 that GitHub gives for the file. The setup file is not signed.
- Copies up to 0.4.10, and the first 0.4.11 build of 27 December, have no button and need one manual update.
- **Tested by hand on 1 January 2027.** The published 0.4.11 found 0.4.12, downloaded its setup file, compared the checksum and opened Setup. The steps in Setup were not clicked through. There is no automatic test. Tests set `CIRCUITFORGE_UPDATES=off` in `tests/lab.py`.
- **Quiet update, 2 January 2027, after 0.4.12.** `update::install` runs setup with `/SILENT /NOCANCEL /NORESTART /UPDATE=<process id>` and `/ALLUSERS` or `/CURRENTUSER`, as it was installed, and waits, so an answer to the page means that it failed. In `CircuitForge.iss`, `CloseAgentCopies` ends that window and `OpenAgain` starts the program with `--gui --updated`, or the old one with `--gui` after a failure. `active::others` refuses while another window has a project open. 0.4.12 and older still open the full Setup once. `tests/installer.py` covers the setup side.
- The release workflow makes a draft. Publish it from **Releases** with the pencil of the draft itself: `releases/edit/vX.Y.Z` opens an empty second release without files.

## Limits found in use | 26 December 2026

[FIX-LIMITS.md](FIX-LIMITS.md) has the state of each item. Packaged as 0.4.9: root exe, both ZIPs and `CircuitForge-Setup-0.4.9.exe`.

- **Placement.** `layout::extend` adds missing parts to a board through `sync::merge`. `placement::Plan` has `fixed` (rooms of saved parts), `loops` (odd outlines) and `left_out`. Parts keep 0.5 mm (`EDGE_GAP`) from the edge. Edge connectors sit on the circle.
- **Outline.** A stated size is kept as `circuitforge_outline` in the `.kicad_pro`. Another shape or size gives the finding `outline_changed`, which `accept` allows.
- **Sheet.** `core/src/board/page.rs` keeps schematics inside their frame (`keep_on_sheet`) and boards in the middle (`start_centred`, `centre_board`). New boards start at 60 mm. `samples/Blank` still starts at 10 mm, and `is_template` knows both. ERC findings hold positions, so only a sheet that was empty is moved.
- **Saving.** `validation.can_save` decides whether a commit is accepted, `validation.allowed` still means no new errors. A ticket keeps `validation.state` with the error counts, and `Project::saved_state` reads it back for the last save. `manufacture` runs its own full checks and does not rely on either.
- **File changes.** `Project::state` returns the revision of all files and a digest of the design files. The editor asks every two seconds (`syncDisk`). If only other files changed it takes over the revision, otherwise it reloads or asks. Autosaved drafts compare the design digest. The 3D export takes no project lock.
- **Editor.** `ui/group.js` has selection and group edits, `ui/import.js` the part import, edit and delete, `ui/pins.js` the pin inspector, `ui/steps.js` the agent steps and `ui/tutorial.js` the tutorial. All scripts join into one file, in the order of the list in `src/workspace.rs`. The CI script check has the same list.
- **Part import.** `src/project/import.rs` prepares the files beside the project, then moves them in and adds the table rows. A failed step takes the earlier ones back. `src/project/import/own.rs` changes and deletes imported parts. It touches only libraries whose table rows say `Imported`.
- **Replace a footprint.** `any_package` on a sheet symbol allows a package outside the symbol's filters. `sync::merge` puts a new package on the board with the old pose, side and UUIDs, and `refresh` draws changed library footprints again. UI in `ui/footprint.js`, test `tests/footprint_ui.py`.
- **Placement advice.** `core/src/board/placement/advice.rs` sorts parts by net, pin and name, and searches free places. Review notes `noise_near`, `cf_inspect` query `placement`, UI in `ui/advice.js`.
- **Straighten tracks.** `core/src/board/straight.rs` finds chains that zigzag in short pieces and searches the path with the fewest pieces, checked against exact copper shapes, holes, edges and keepouts. `Draft.straighten`: None for an agent's new tracks, `true` for the whole board, `false` for none (the editor's own drafts). Note `stepped_track`, test `tests/straight_ui.py`. The CAN logger went from 2,204 to 1,617 pieces with the same KiCad report.
- **ZIP import.** `src/project/import/unzip.rs` reads only KiCad and 3D files and writes them under plain names. It uses `miniz_oxide`.
- **Pin types.** `core/src/board/schematic/pins.rs` changes the type in the `lib_symbols` copy of the sheet. `compatible` ignores the type, so more parts with that symbol can be placed. No list of changes is stored: `pin_changes` compares the sheets with the libraries.
- **Last project.** `active::last` reads `active-project.json` and `last-view.json`. It returns nothing while another window holds the session lock.
- **Agent steps.** `ui/steps.js` works them out from the feed alone. Feed events carry a `session` ID, which tells a new agent run from the old one. While a board check runs, the feed does not say whether it is placement or routing, so the strip shows the likely one until the result arrives.
- **Examples.** `tests/build_examples.py` rebuilds `samples/Examples` through the MCP tools. A workspace started with `--serve` ends after five minutes without a request, so scripts must keep asking. The setup and both ZIPs include the examples and the tutorial.
- **Open.** Net labels do not move with a group. If the user has unsaved edits from the moment a project opens and its feed is over 256 KB, the badge and the steps miss the newest events. The file dialogs behind **Browse** have no automatic test.
- KiCad checks slow down a lot when several tests run together. Wait for them with `editor_wait.until`. If a test times out, run it alone before you look for a fault.

## Project libraries and round boards | 26 December 2026

- `src/project/catalog.rs` reads the project's `sym-lib-table` and `fp-lib-table`. Only entries with a `${KIPRJMOD}/` path inside the project are used, and they come before installed libraries. `definitions` and `footprint` take the project folder.
- `BoardSize.diameter_nm` writes one `gr_circle`. `Plan.round` keeps automatic placement inside it. A stated position only needs the middle of each courtyard side on the board, because mounting hole courtyards are round.
- A footprint with a PCB Edge marker aligned with the square around the circle. Fixed since, see above.
- `tests/round_custom.py` covers both, from a custom symbol to a routed round board. The router tests overflow in debug builds, so run the Rust tests with `--release`.
- Packaged as 0.4.7: root exe, both ZIPs and `CircuitForge-Setup-0.4.7.exe`.

## Fixed limits | 26 December 2026

- [FIX-LIMITS.md](FIX-LIMITS.md) lists what changed, what was checked and what is open: B2 (signing), B4 (Linux) and part of R4.
- New files: `core/src/board/flip.rs`, `core/src/board/carry.rs`, `src/project/kicad.rs` and `ui/text.js`. CI runs format, Clippy and the Rust tests on Windows.
- Packaged as 0.4.6: root exe, both ZIPs and `CircuitForge-Setup-0.4.6.exe`.

## Updating with agents connected | 26 December 2026

- An agent's `CircuitForge.exe mcp` has no window, so Windows' Restart Manager cannot close it and the 0.4.4 update failed with "Access is denied". `CloseAgentCopies` in `installer/CircuitForge.iss` ends such copies before the file check, again just before the program is replaced, and before uninstalling. It matches the program path in `{app}` and a command line ending in ` mcp`; editor windows and copies in other folders are not touched.
- `tests/installer.py` updates and uninstalls with agents running, and keeps one running from another folder.
- Packaged as 0.4.5: root exe, both ZIPs and `CircuitForge-Setup-0.4.5.exe`.

## Setup, introduction and commands | 26 December 2026

- `src/dialog.rs` opens the Windows file dialogs in this process (IFileDialog through the `windows` crate that wry already uses). They replace PowerShell with Windows Forms, which ran at 96 DPI and was stretched on scaled displays. `OWNER` holds the native window; in the browser fallback the dialogs have no owner. Cancelling returns `cancelled` and keeps the open project.
- `ui/welcome.js` holds the introduction and the command palette. The introduction shows when `open` answers `welcome`, which depends on `welcome-seen` in the CircuitForge data folder, because the page's own storage is lost with each session's port. Tests with a fresh profile must click `#welcomeSkip`. `#agentPanel` is shared by the introduction and the agents dialog and moves between them.
- Palette commands with an id press that button, so they follow its disabled and hidden state. Shortcuts are caught before the editor's own keys: Shift+Alt+R would otherwise also rotate the selected part.
- `installer/CircuitForge.iss` uses Inno Setup's dark style (needs 6.7 or later) with pictures from `installer/art`, drawn by `render.py`. The KiCad notice is on the first and Ready pages instead of a message box, and `setup-info.txt` is gone. `BuildReadyPage` replaces the standard text box with four rows beside `ready-*.png`; its row distance must match `ready.svg`. Setup shows the text box again whenever the page opens, so `FillReadyPage` hides it. SmokeTest builds create no shortcuts, because the desktop is a real folder even with a test profile.
- `tests/onboarding_ui.py` covers the introduction, chooser, palette and shortcuts.
- Verified on Windows at 125% scaling: 82 Rust tests, Clippy, and the Python tests onboarding_ui, agents_ui, live_project, installer, windows_package, studio, workspace, drafts, catalog_ui, copper_ui, vias_ui and part_tracks_ui. The setup pages and the file dialogs were also checked by eye in the real windows. Not tested: Windows 10, other scalings, high contrast and Linux.
- Packaged as 0.4.4: root exe, both ZIPs and `CircuitForge-Setup-0.4.4.exe`. Set `CIRCUITFORGE_KICAD` for `tests/installer.py` and `tests/live_project.py`, because they use their own profile.

## Final board review | 24 December 2026

- `core/src/board/loads.rs`: stated loads, IPC-2221 widths, via groups and connected copper area. Constants are at the top of the file. Findings join `validation.advisories`, so Design checks lists them.
- `src/project/review.rs`: saved loads and the count of fix rounds in `<store>/review-<key>.json`. `src/api.rs` adds the `image` and `review` queries to `cf_inspect`, `next_step` after a routed commit and `final_review` in manufacturing.
- `src/diagram.rs` draws tracks, pads and vias at their real size and takes `frame.view` (region, layer, marks).
- Plane gap advisories are notes in the review because pad clearances on two-layer boards always cause some.
- Packaged as `CircuitForge-Setup-0.4.3.exe` only, with `python tests/installer.py target/release/circuitforge.exe`. The root executable and both ZIPs are still 0.4.2.

## Simpler header | 23 December 2026

- The header shows the project name; the full path is its tooltip. Follow agent, Agent review, Autoroute and Run checks are gone, with their dialogs. `cf_draft.autoroute` and `stageBoard` (shove, fabrication profile) remain.
- Following is automatic: `agentTick` in `ui/app.js` polls the feed and uses event times to decide whether an agent is working (`AGENT_IDLE`, `AGENT_CALL`). `held()` protects unsaved edits, proposals and the 3D view. Events stay unread until those are done.
- Save project runs `checkDesign` when no passing result exists for the draft. The Design checks tab runs it on demand.
- The feed panel, `agent_status` and the recent-projects list were removed.
- Packaged as 0.4.2: root exe, both ZIPs and `CircuitForge-Setup-0.4.2.exe`. Run the editor tests on an extracted copy of the ZIP under `.lab`, not on the root exe: the app refuses projects inside its own folder.

## Connect agents | 23 December 2026

- `src/agents.rs` finds agents (Antigravity, Claude Desktop including the Store version's private folder, Claude Code, Codex, Cursor, Copilot, Gemini CLI, Kiro) and writes their entry. JSON is spliced in place and compared with the expected value before saving, so key order, spacing and numbers elsewhere stay. Codex TOML is edited by line and unusual layouts are refused. Settings paths come from each agent's documentation. Windsurf is left out because its path could not be confirmed.
- Claude Code reads local, then project, then user entries, so folders listed in `.claude.json` that have their own CircuitForge entry appear as separate rows. Network folders are skipped.
- `installer/CircuitForge.iss` repeats the detection in `AgentFound`. Keep both lists in step. Silent setup connects only agents named in `/TASKS`.
- Verified on Windows: 78 Rust tests with --include-ignored, Clippy, `tests/agents_ui.py`, live_project, installer (in a scratch copy), mcp, drafts, studio, workspace and follow. The real Codex and Claude Code programs read the entries from a throwaway profile. The other agents' programs were not run. The visible setup page was not clicked through. Packaged as 0.4.1: root exe, both ZIPs and `CircuitForge-Setup-0.4.1.exe`.

## Back-side parts and 0.4.0 | 23 December 2026

`edit_pcb` and the editor's `active` now accept footprints on F.Cu and B.Cu. KiCad stores a flipped footprint already mirrored, with angles in the same direction, so the move and rotation patches needed no change. To prove it, KiCad's own Python flipped 17 of the logger's 35 parts, and moving and rotating all 35 through a draft gave the same position, angle, layer and bounds for all 818 pads, texts and graphics. On a fully mirrored logger, 140 moves kept every pad connection. Where parts overlap, `hit` prefers the side of the routing layer and `draw` paints it on top. Flipping a part, linked PCB updates for back parts and rotating footprints that contain zones remain open.

Version 0.4.0 was packaged from this source: root CircuitForge.exe, both ZIPs and `CircuitForge-Setup-0.4.0.exe`.

## Tracks follow parts | 22 December 2026

In `ui/copper.js`, `attached(p)` finds the copper that a part's pads hold and `redraw` returns the edits for a new pose. `movePart` wraps both for typed positions, rotation and chat. A drag calls `attached` once and replans from the state before the drag. The result is ordinary `copper` edits next to the footprint move, so the engine did not change. `core/src/board/carry.rs` is the same planner in Rust for agent `moves` in `cf_draft`. The editor sends `tracks: "keep"` because it plans the copper itself. Change both together. `tests/part_tracks_ui.py <exe>` covers it. 331 moves and rotations on the logger and TinyTapeout boards kept every pad connection.

## Track editing | 22 December 2026

`core/src/board/copper.rs` removes, reshapes or adds single segments and vias by UUID and refuses locked, grouped, repeated or unknown IDs. Drafts take it as `copper`, applied before footprint moves and new routes. The workspace and `cf_draft` share it. `ui/copper.js` holds the editor side: `copper.changed` maps saved UUIDs to a new item or null, and `copper.added` lists new pieces. Editing a piece of a route that is still pending turns that route into added pieces. `slideTrack` and `moveVia` plan a drag from the state before it and return edits, so undo and recovery need nothing extra. `tests/copper_ui.py <exe>` covers drags, width, deletion, redrawing, undo, recovery, locks, DRC and save. Dragging does not avoid or push other copper, and arcs can only be deleted.

`src/workspace.rs` sends app.js, studio.js, text.js, copper.js, chat.js and welcome.js as one `/app.js`. Keep it that way: tiny_http 0.12 can leave a connection unanswered when a burst needs more than its four idle threads. With one more script file, 6 of 63 page loads hung. With one file, none of 66 did. Top-level names must be unique across these files. To check, join them in that order and run `node --check`.

## Hand-placed vias | 22 December 2026

The PCB route tool places through vias with V or the Via button (`ui/studio.js`: dropVia, legs, finished, viaSize). A drawn route keeps `vias` with point indices like the engine's `Route`. Each layer's run is bevelled by itself so indices stay on the via. `edit_pcb` now also accepts a via on a route's last point, for hand and agent routes. viaSize repeats the net class lookup of `router/classes.rs` in JavaScript, so change both together. `tests/vias_ui.py <exe>` covers sizes, refusals, undo, recovery, DRC, save, a plane connection and shove. Standalone stitching vias, blind and buried vias, and vias from integrated chat remain open.

## 3D viewer repair | 22 December 2026

The checkout is now a git repository. `src/project/model3d.rs` owns the 3D export. It holds the project lock only while copying the snapshot, points KiCad 6 to 9 model paths in that copy at the installed KiCad 10 STEP library, includes inner copper and caches the GLB by revision, KiCad build and model file state. `src/workspace.rs` answers `/board.glb` on its own thread. `ui/viewer.js` merges KiCad's primitives by material, adjusts the depth range to the camera and adds Parts and See-through. The board body is recognized as the last unnamed opaque shape KiCad writes. Recheck that after a KiCad upgrade.

TinyTapeout went from 33,207 to 24 draw calls and from 130 to 6 parts without a model. It takes under 2 s to reopen, but the first export still takes most of a minute. `tests/viewer.py <exe> <board>` checks this on a private copy with an empty cache. Frame rate on a real GPU has not been measured. Click-to-select, per-layer toggles and the native renderer remain open. The packaged executable and installers do not include this yet.

## Electrical and manufacturing quality | 20 December 2026

Phase 2 of PROMPT-NEXT-STEPS.md. Use `target/release/circuitforge.exe` for this build. From the checkout, pass the board path and `mcp` to use stdio or launch the executable for the editor. Build offline with `cargo build --offline --locked --release`. Use a fresh target while an executable is open. The installed release, root executable, installers, ZIPs and live MCP configuration remain unchanged. No new dependencies, licences or online part lookups.

- `core/src/board/review.rs` checks board-space pads and adjacent filled planes. `cf_inspect` query `validation`, checked drafts and manufacturing expose `validation.advisories`. The workspace centers the selected warning. These are screening checks with named-net, pin-type and reference heuristics. The 5 mm bypass threshold uses Euclidean distance. It does not measure actual loop inductance or distinguish all bulk capacitors. The plane check uses trace centers and reports one gap per net and adjacent layer pair. Check actual return currents and vias separately.
- `core/src/board/zone.rs` and `src/project/quality.rs` block disconnected regions without an explicit per-zone keep choice. DRC errors still apply. Plated holes need a copper contact test because thermal spokes can stop before the pad center. Anchor checks cover the inscribed pad disk, vias and track centerlines. Exotic pads and narrow corner contacts can need manual review. The checked raw reports are preserved. Identical warning records are deduplicated for the review.
- Starter and sync settings make missing, malformed and overlapping courtyards errors. Saved older placements are recognized from linked symbol IDs and checked on a scratch copy. Generated boards whose IDs were changed elsewhere may lose that association.
- Stage `fab_profile` from the inspector or draft. See PHASE2.md for two generic profiles, finish choices, schema and limitations. KiCad's measured job fields remain distinct from requested minima. Profile and finish metadata use custom project fields. Other editors may discard them. Review the emitted job with the fabricator. Manufacturer, MPN, Voltage, Tolerance and Dielectric can be top-level symbol strings or properties. BOM warnings reflect the exported CSV and omit DNP parts. ERC and DRC alone do not establish electrical correctness or manufacturability.

On an isolated copy of the 29-part USB-C audio DAC, validation flagged XTI over a gap at X 58.000 mm and Y 30.575 mm. The AGND zone had three disconnected fill regions but only one distinct KiCad isolated_copper warning. Publication was blocked. Both C14 and C15 in the two saved routed versions inspected connect to AGND, so their electrical net names did not trigger the mixed-ground test. A separate regression covers that case. Review their physical return paths.

Phase 3 of PROMPT-NEXT-STEPS.md needs fresh owner approval before starting. Its first steps are the specified licensing work and a matched comparison against KiCad's viewer. The later viewer repair is described above.

## Agent reliability | 20 December 2026

Phase 1 of PROMPT-NEXT-STEPS.md preceded the quality build above.

Use `target/release/circuitforge.exe` from the checkout for the GUI or pass a board path followed by `mcp`. Build with `cargo build --offline --locked --release`. The root app, installers, archives, target/release and host configuration remain unchanged. The pre-increment executable is `target/cf-check/next/before.exe`.

- Project exports retain the original basename and one transaction suffix. The parent, transaction and exported digest are in commit and replay results. The hashed ticket and local commit or undo marker establish ancestry across short siblings. Retain the transaction store. Existing nested names and the view-only Follow family rule still work. The manufacturing receipt gate recognizes either naming scheme.
- The Blank placement engine aligns PCB Edge markers, checks explicit side requests, and reports courtyard overhang in nm. Both DAC footprints are unmarked. The JAE DX07S024WJ3R400 is a vertical USB receptacle. A flush courtyard does not imply side-entry access. The CUI SJ-3523-SMT fixture uses a 0.5 mm bottom courtyard overhang. KiCad rejected a larger 2 mm overhang on that fixture for insufficient pad clearance.
- Library lookups default to compact summaries. Use full:true for offsets, ids or filters for batches and item packages for the complete verified numbering list. The desktop catalog keeps full geometry. See PHASE2.md and WORKSPACE.md for details and request examples.
- Schema diagnostics include field examples. Layout lists unconnected pins. Engineering value errors explain text and SI forms.
- Run the release Rust tests with --include-ignored and a separate empty CIRCUITFORGE_CACHE_DIR. A cache shared with live MCP runs can populate the recent project list and invalidate the isolated feed test fixture.

### Windows verification with KiCad 10.0.8

Offline locked release build, `cargo fmt --all --check`, all-target workspace release Clippy with warnings denied and all 60 release Rust tests passed, including the installed checks. Python workflows passed on the verified build for mcp, agent, placement, follow, workspace, reliability, catalog, led and reference_board. Set CIRCUITFORGE_KICAD to the installed kicad-cli.exe for catalog. The LED check verified a disposable 17-file manufacturing archive. The workspace reported font substitutions for Liberation Mono and FreeMono. Linux, packaged builds, a live model session and physical hardware were outside this run.

`tests/export_chain.py` made 30 real checked Windows commits from a two-suffix legacy fixture on the first Phase 1 build in target/cf-check/next. The export code remained unchanged through the final build. Replay, backward and sibling checks passed. The final executable also opened generation 30 directly from generation 1 and refused two reverse requests. Follow exercised an agent restart and read-only tracking.

### Reference session

From the checkout run `python tests/reference_board.py target/release/circuitforge.exe`. For the baseline use `target/cf-check/next/before.exe` with CF_BASELINE=1. Use the same warm CIRCUITFORGE_CACHE_DIR for both. The script times MCP tool calls from the first library lookup through the reopened routed export. It counts UTF-8 JSON-RPC reply bytes including diagrams, text and structured results. The fixture uses synthetic connections on a USB-C receptacle, audio jack, ATtiny85, resistor and capacitor. It exercises placement and routing only. It is not a functional USB device or a fabrication recommendation.

| Metric | Before | Phase 1 |
|---|---:|---:|
| Tool calls | 13 | 8 |
| Failed calls | 1 | 0 |
| Library reply bytes | 56,117 | 7,383 |
| Total reply bytes | 701,238 | 655,398 |
| Seconds, three runs | 29.900, 21.207, 21.138 | 20.948, 21.289, 20.801 |
| Median seconds | 21.207 | 20.948 |

Trials ran sequentially in before/after, after/before and before/after order. The baseline looked up five IDs individually and retried the rejected edge poses farther inside. The new build batched the same IDs and accepted the original requested poses with explicit edges. Both routed and committed. The slight median reduction is within observed timing variation. There was no model inference time in the benchmark. ERC and DRC do not establish electrical correctness or manufacturability.

## Previous state | 19 December 2026

**Phase 3 remains in active development.** The application manifest says 0.3.2. The 0.3.2 package (root exe, ZIPs, `CircuitForge-Setup-0.3.2.exe`) was built from 19 December source. This summary and the capability table describe that package. Dated entries below describe earlier snapshots.

| Entry point | What to expect |
|---|---|
| Root executable, ZIPs and 0.3.2 installer | Packaged from current source on 19 December, including Follow diagnostics and the ZIP save prompt: routing suite, native window, icon, resizable panels. The 0.3.0 and 0.3.1 setups beside it are older releases. |
| Root `.mcp.json` | Points to `target/release/circuitforge.exe` and the Blank project in `.lab/livenp6lfjho`. Check the connected process before assuming which features it has. |
| `Open-CircuitForge-*` shortcuts | Start `target/cf-check/{parts,advanced-router,routing-suite}/release/circuitforge.exe` without a console. All three were rebuilt from current source on 19 December. `tools/make-launchers.ps1` recreates them; `tools/cmd-launchers/*.cmd` accept a board path. |
| Logger project | `projects/Smart-Environmental-Data-Logger/.mcp.json` selects `target/release/circuitforge.exe` from 18 December. |
| Fresh source | Use **Reproduce and verify** below to build a separate executable. Preserve existing sessions, projects, transactions and `.lab/linux`. |

### Source changes since draft recovery

- In `cf_draft.sheets[]`, use `"labels":[{"pin":"U1.4","text":"SDA"}]` for local pin labels and `"no_connect":["U1.5"]` for intentionally unused pins. Starter layout accepts a single-pin net only at a flagged pin. See `core/src/board/schematic.rs`, `layout.rs` and regression test `labels_and_no_connect_resolve_on_pins`.
- Package matching accepts multiple physical pads for one pin and reports `pads_per_pin` and `ignored_pads`. Unnumbered non-plated holes and non-copper apertures are skipped. Sync tracks repeated pads by number and occurrence and rejects conflicting nets. See `packages.rs` and `sync.rs`.
- Starter placement recognizes a footprint's "PCB Edge" user text inside the courtyard. It clips the relevant bound and requires alignment to the outline within 0.005 mm. Check physical fit independently. See `core/src/board/placement.rs`.

### Logger and routing evidence

The logger README describes the first rejected schematic. Later work includes schematic exports and placed candidates. The saved transaction has `allowed=false` and `unrouted=117`. Its candidate has 35 footprints and zero track segments. The standalone Python experiment `route_logger.py` proposes routes and zones outside the product.

## Latest source increment | Follow diagnostics and ZIP save, 19 December 2026

Built in `target/cf-check/follow` and packaged on 19 December: root CircuitForge.exe, both ZIPs and `CircuitForge-Setup-0.3.2.exe` rebuilt from it (version unchanged). tests/package.py, tests/installer.py and tests/windows_package.py pass.

- `src/project/feed.rs`: `feed_status` (feed path, exists, last event time, agent board; reads only the tail and only time and path fields), `Project::remember` (recent list, best effort, 20 entries) and `Project::other_feeds` (stores of known boards, newest first, no scanning). Unit test `feed_status_and_other_feeds`.
- `src/workspace.rs`: ops `agent_status` and `fab_save` (SaveFileDialog or zenity; copies only `*-manufacturing-*.zip` beside the open project). `open` remembers the board; `src/api.rs` remembers the MCP board at start and tells agents to stay on the bound project.
- `ui/app.js`: `#followInfo` panel, refreshed every 3 s beside the unchanged 150 ms feed poll; one-click switch to the agent's project. Manufacturing ZIP prompts for a copy location (skipped under `navigator.webdriver`).
- Verified: fmt, release Clippy -D warnings, Rust tests, tests/follow.py, tests/workspace.py, and a manual run with the default board plus a second MCP server on another project. Not tested: the native Save dialog, Linux zenity save.

## Previous source increment | Desktop window, icon and layout, 19 December 2026

Version 0.3.2. The workspace no longer depends on an Edge app window.

- **Native window** (`src/native.rs`). `workspace::start` opens a frameless tao window with a wry WebView2 view of the loopback session on the main thread. The HTTP loop (`workspace::serve`) runs on a second thread and no longer exits on idle in this mode. The page sends `minimize`, `toggle`, `close`, `drag`, `resize:<dir>` and `state` through `window.ipc.postMessage`. Rust reports maximize changes with `cfWindowState(bool)`. External links open in the default browser. Data lives in `%LOCALAPPDATA%\CircuitForge\WebView2`.
- **Loader without a startup import.** The GNU toolchain would import `WebView2Loader.dll` at process start, which breaks the CLI and MCP wherever the DLL is absent. `vendor/webview2-com-sys` (patched 0.38.2, via `[patch.crates-io]`) resolves the five loader functions with `LoadLibraryW`/`GetProcAddress`. `src/native.rs` embeds the x64 loader and unpacks it to `%LOCALAPPDATA%\CircuitForge` when a window opens. Check with `objdump -p circuitforge.exe | grep "DLL Name"`: no WebView2Loader entry.
- **Fallback.** If WebView2 fails, `open_window` starts Edge or Chrome in app mode with a private profile (`%LOCALAPPDATA%\CircuitForge\Browser`, sync, implicit sign-in and extensions off). The page then frames the window through `POST /window` (title-matched Win32 calls), pushing the browser title bar above the work area when maximized.
- **GUI subsystem** (`src/main.rs`). No console window. CLI modes call `AttachConsole`, or `AllocConsole` for `--console`; inherited pipes (MCP, tests) are used as is.
- **Icon.** `assets/icon.{svg,png,ico}`; `build.rs` embeds `assets/icon.rc` with `windres` (MSYS2 ucrt64). The page serves `/favicon.svg`; the installer uses `SetupIconFile`.
- **Layout.** Header window buttons (`#winctl`), panel gutters (`.gutter.gx`, `.gutter.gy`; do not reuse the existing `.row` class), resize edges (`.edge`), font sizes +1 px, inspector padding, hover-only scrollbars on the log and layer list.
- **3D viewer** (`ui/viewer.js`). Canvas CSS size fixed at fractional display scale, PMREM studio environment, ACES tone mapping, contact shadow, damped on-demand rendering, Top/Bottom views, WebGL context loss handling.
- **Packaging.** `tests/package.py` includes `vendor/`, `assets/` and `build.rs` in the source ZIP and accepts other license file spellings. The installer removes window data on uninstall. `python tests/installer.py` passes for 0.3.2. The native window itself has no automated test; check minimize, maximize, drag, edge resize and close by hand.

## Latest source increment | Net classes, outlines, off-grid copper, shove and planes, 19 December 2026

Use `Open-CircuitForge-Routing-Suite` with `target/release/circuitforge.exe`. It opens `output/Routing-Suite/Logger-Routed`. See the routing-suite section of [NATIVE-ROUTER.md](NATIVE-ROUTER.md). New core modules: `core/src/board/outline.rs`, `router/classes.rs`, `router/planes.rs` and `router/shove.rs`; `router/existing.rs` was rewritten for geometric (off-grid) preservation. Routing uses one exact occupancy plane per net-class profile. The MCP `cf_draft.autoroute` schema accepts `constraints.planes`, `constraints.auto_planes` and `shove`. The editor adds plane options and a class summary to the Autoroute dialog, a Shove toggle on the track tool, and result rows in Design checks. `python tests/logger_suite.py <exe>` runs the full, off-grid and shove stages through KiCad 10.0.8: all allowed, 0 unrouted, 0 new errors, with the same four silkscreen warnings. 57 Rust tests pass, and clippy and fmt are clean. The two-layer logger regression still gives 480 segments and 70 vias. Earlier projects, launchers and executables are unchanged.

## Latest source increment | Multilayer Rust routing, 19 December 2026

Use `Open-CircuitForge-Router` with `target/release/circuitforge.exe`. The default project is Smart-Environmental-Data-Logger-Advanced. [Reproduction and limits](NATIVE-ROUTER.md) cover the new form, CLI and MCP. The owner requires an entirely in-process Rust router. Keep the original projects and earlier variants intact.

The 35-footprint logger reached zero opens in three passes with 491 segments and 69 through vias across four copper layers. Independent copper measurement verified the U5-to-U1 USB pair and a CC1 target. KiCad reported zero parity differences, DRC errors or ERC findings and four silk warnings under the project settings. Evidence is in `output/Advanced-Router-Review`. All 49 Rust tests passed, including forced inner crossings on 4, 6 and 8 layers. Chrome exercised preview and rejection. The root executable, installer and live host remain unchanged.

The incremental router in `core/src/board/router/existing.rs` preserves fixed grid-aligned tracks and through vias. A broken CC1 repair restored the original endpoints while preserving 490 segments and 69 vias. A larger reroute preserved 57 USB segments and seven USB vias, with 502 total segments and 72 total vias. Both passed KiCad parity and connectivity checks with the same four warnings. Run both modes of `tests/logger_repair.py` on disposable copies, as described in the router guide. The launcher still opens the original four-layer result.

Next address off-grid copper, multiple net classes, complex outlines, full-channel constraints, reference planes and interactive shove. The test gap and lengths do not qualify this board for USB or fabrication.

## Historical source increment | In-process Rust autorouter, 19 December 2026

The owner clarified that routing itself must run in Rust. This supersedes the Freerouting service plan and runtime instructions below. Use `Open-CircuitForge-Router` and `target/release/circuitforge.exe`. See [NATIVE-ROUTER.md](NATIVE-ROUTER.md). No REST, JAR, subprocess router or API credentials. The optional file interchange code remains separate. KiCad CLI still validates the staged result.

The native engine in `core/src/board/router.rs` implements minimum spanning trees, two-layer grid search, escape reservations, rip-up passes and per-net cleanup. The existing `cf_draft.autoroute` interface and workspace action use it directly. This is an independent implementation for supported boards. Fixed copper, arbitrary outlines, multiple net classes, differential pair routing, length tuning and interactive shove remain open.

Windows tests on the original 35-footprint placed logger went from 117 open connections to zero in five passes. Seven net improvements reduced via count from 75 to 70. The final board has 480 segments and four original silkscreen warnings. The earlier service result with 434 tracks and 61 vias remains separate. Keep the native result and service result distinct. Verification includes 44 inclusive Rust tests, formatting, release Clippy and the agent-built divider and LED workflows. Rebuild before packaging. No installer, host registration or public release changes.

## Historical source increment | Rust Freerouting integration, 19 December 2026

Run `Open-CircuitForge-Router` to open the routed logger. The development binary is `target/release/circuitforge.exe`. The implementation follows the owner's decision to use the Freerouting service with CircuitForge code entirely in Rust. Read [FREEROUTING.md](FREEROUTING.md) for setup, test commands and limits.

- `core/src/board/specctra.rs` exports anonymous DSN geometry and parses SES paths and independent vias. `src/project/freerouting.rs` handles REST v1 and an optional native CLI. Use `cf_draft.autoroute` or the Autoroute button. Output goes through the existing transaction and KiCad checks. Incomplete routing blocks export.
- The initial logger CLI experiment left four connections open. The new integration targets exposed pad tips at the U4 keepout, widens four neck-downs and checks the original KiCad geometry. Both local backends reached zero unrouted connections. The REST export has 434 segments at 0.25 mm and 61 vias. Independent KiCad 10.0.8 checks found zero DRC errors, parity differences or ERC findings. Four silkscreen warnings remain at J1 and C3. Five DRC checks and four ERC checks were ignored by the project. See review evidence.
- Windows verification passed formatting, Clippy with warnings denied, 41 inclusive Rust tests, real loopback service tests on the divider, LED and logger, and Chrome preview and rejection using the local CLI. KiCad printed registry access warnings. No public service call, packaging, installer, Linux or fabrication testing. The server test runtime is separate from the application.
- Next extend support to existing fixed copper, more outlines and net classes. Review power widths, return paths and differential pairs before considering fabrication. Preserve the original logger and its staged transactions.

**Licensing.** The previous handoff records GPL-3.0 as the owner's direction. Confirm the exact variant before adding LICENSE, matching Cargo metadata and README notices. Neither manifest declares a license yet. Review service terms and any redistributed material separately. No publishing or third-party bundling is authorized by this handoff.

## Previous source increment | Draft autosave and crash recovery, 17 December 2026

Claude Code, same parts build and launcher (`target/release/circuitforge.exe`). No root exe, archive, installer or MCP host configuration changed.

- The workspace autosaves the pending draft 0.6 s after each change through new loopback ops draft_save, draft_load and draft_discard (src/workspace.rs, Project::save_draft/load_draft/discard_draft in src/project.rs). One JSON file per project lives at `<parent>/.circuitforge/drafts/<hash of folder and board>.json`, beside transactions and outside the project tree, so saving never changes the revision. It is written atomically and capped at 16 MiB; the workspace /api body limit was raised from 1 MiB to 16 MiB to match (loopback, session key required).
- A draft stores the editor snapshot, the starter layout if one was created, catalog definitions used by new symbols, the undo labels, the revision and, after an export, the export folder. With no pending edits (for example after Undo or Discard all) the file is removed. Confirming "Discard pending edits" when switching projects or following an agent also removes it.
- On opening a project (or stopping Follow), a draft made on the same revision is offered with its time and edit count. Restore applies it as one undo step, "Restored draft (N edits)"; Cancel discards it. A draft whose revision no longer matches is never merged: OK discards it, Cancel keeps it on disk and pauses autosave for that session so it is not overwritten. A draft that does not fit the opened sheets is left on disk with a message.
- Limits: the undo history before a crash is collapsed into one step; edits from the last 0.6 s can be lost; a stale draft cannot be rebased or partially applied; one draft per project folder, so two editor windows on the same project overwrite each other; agent previews and Follow mode are not saved.
- tests/drafts.py (Chrome) edits R1, kills the workspace, restores the draft, checks Undo removes the file and Redo writes it again, then changes the project on disk and checks the stale prompt, kept draft, paused autosave, later discard and unchanged project files. A Rust test checks the no-draft, save, revision-unchanged, stale and discard cases. The crashed draft also holds a PCB track, so the restore exercises canvas path rebuilding.
- Bugs found while testing: restoring JSON turned cached Path2D and pad caches (_k, _path, _drill) into plain objects and broke drawing, so drafts now omit them; and leaving a project right after exporting it left a draft that was offered again on reopen, so a draft whose state was just exported is now removed when switching projects.
- Verification, Windows, KiCad 10.0.8: cargo fmt --all --check, workspace release Clippy with -D warnings and all 37 Rust tests with --include-ignored passed. On the final binary drafts, studio, workspace, follow, sync_ui and catalog_ui passed. wiring, mcp, agent, led, placement, vias, zones, sync, packages, catalog and components passed on the build just before the last two UI-only fixes (same Rust code). No drafts were left in samples/.circuitforge. Logs: target/cf-check/draft-<name>.log and draft2-<name>.log.

## Previous source increment | Shared schematic wiring in Rust, 17 December 2026

Claude Code, same parts build and launcher: `target/release/circuitforge.exe`, built with `cargo build --offline --release --locked`. No root exe, archive, installer or MCP host configuration changed.

- core/src/board/wiring.rs is the one wire planner. plan() splits saved and new two-point wires where a new end lands mid-wire (or a saved end lands on a new wire), adds junctions where three or more ends meet at a new end, never joins crossings and refuses collinear overlaps. paths() resolves pin links such as R1.2 or D1.A (number first, then name; ambiguous or unknown pins fail) and bends each leg horizontally then vertically.
- SheetEdit gains `paths` (polylines) and `connect` ([{from, to, via?}]). schematic::edit_with writes the symbol, removal, wire and junction edits first, then plans paths and connect against the result, so a connect can wire symbols placed in the same draft. The second stage uses the same checked writer and junction rules. The cf_draft schema text documents both fields and recommends them over raw wires.
- The workspace asks Rust to plan a drawn wire (loopback op `wires`) before it commits the undo entry, and every draft now sends new segments as `paths` with no client junctions, so staging is authoritative. The JavaScript split loop was removed. Chat and templates add segments as drawn and Rust splits them on staging; junctionsFor in ui/studio.js only counts junctions for the change list, and pruneJunctions still handles deletions client-side.
- tests/fixture.py builds a stable routed regulator at target/cf-check/fixtures/regulator with tests/packages.py when it is missing. tests/sync.py and tests/sync_ui.py use it when no board path is given. tests/wiring.py places an R1/R2 ring with connect, then branches R3 into both saved wires with paths, checks two junctions and KiCad's two three-pin nets, and refuses an unknown pin.
- Windows, KiCad 10.0.8: cargo fmt --all --check, workspace all-target release Clippy with -D warnings and all 35 release Rust tests with --include-ignored passed (27 earlier plus 7 wiring unit tests and connect_places_and_wires_pins_in_one_edit). Python on the final binary: wiring, studio, sync_ui, catalog_ui and components passed. mcp, agent, led, follow, workspace, placement, vias, zones, sync, packages and catalog passed on the binary just before a one-line UI fix (pendingCount read the old wires field); that fix only touches the change count. tests/studio.py now waits for drawn wires because planning is asynchronous.
- Follow-up the same day: plan() now refuses any new path or connect segment that passes over a pin ("wire passes over pin U1.3; end it on the pin or add via points around it"). Ending on a pin is allowed. Saved wires already over a pin are left alone. Pins come from the edited sheet on staging and from the editor's symbols when drawing. The check immediately caught connect_places_and_wires_pins_in_one_edit routing R1.2 to D1.A across the cathode; the test now asserts that refusal and connects D1.K. tests/wiring.py also refuses a wire across R3's pin. Raw `wires` are not checked, so prefer paths or connect.
- Verification after the pin check, Windows, KiCad 10.0.8: fmt, release Clippy with -D warnings and all 36 Rust tests with --include-ignored passed. All 16 Python workflows (wiring, studio, mcp, agent, led, follow, workspace, placement, vias, zones, sync, sync_ui, packages, catalog, catalog_ui, components) passed on one build. After a final cf_draft description-text change, mcp and wiring were rerun and passed. Logs: target/cf-check/pin-<name>.log.
- Limits: connect does not route around symbol bodies, so review the geometry; single-unit and multi-unit pins resolve only when one position matches. Templates and chat plans still run in ui/chat.js. Next candidates: overlap-aware placement for footprints added by board sync, template expansion in Rust, live-model evaluation.

## Previous source increment | Linked PCB updates and bulk edits, 17 December 2026

Run the Open-CircuitForge-Parts shortcut to start the development workspace from the checkout root. The separate executable for MCP and direct use is `target/release/circuitforge.exe`. Build with `cargo build --offline --release --locked`. No root exe, archive, installer, MCP host configuration or library distribution was changed. Preserve .lab/linux and .lab/livenp6lfjho.

- Select a symbol, expand Apply to more parts and tick targets for a shared undoable edit. In a populated starter design choose Update PCB, or use cf_draft with sync_pcb true. Inspect validation.pcb_diff and validation.unrouted before export. See WORKSPACE.md and PHASE2.md. Normal Run checks stages sheet edits separately.
- core/src/board/sync.rs compares direct root UUID paths and applies token changes only to affected footprints. Fields and nets are patched in place. Package swaps keep the pose, footprint UUID, pad UUIDs by number and board net codes by name. Copper stays fixed. KiCad can refill zones when geometry changes. Protected footprint changes and duplicate links are refused. DRC comparison includes parity in sync mode. A broken pad connection is reported and blocks export under the same validation policy.
- Current limits are single-sheet starter boards in format 20241229, one to forty connected single-unit packages, at least one surviving UUID match and quarter turns. Newly added footprints use starter slots. Check for collisions. Only explicitly removed symbols from this draft are removed from the board. Review changes to packages with customized local graphics because a swap loads the new library body. No arbitrary board rebuilding, fanout, routing repair or hierarchy sync. Multi-target footprint edits require the same library type. No live model, Linux, package or installer tests in this increment.
- Windows with KiCad 10.0.8 passed all 27 offline release Rust tests with --include-ignored, cargo fmt --all --check and all-target workspace release Clippy with -D warnings. Ruff passed on the modified Python tests. Browser waits now poll via Playwright page.evaluate without relaxing the workspace CSP. The final parts build passed catalog.py, catalog_ui.py, packages.py, components.py, sync.py and sync_ui.py. A field update changed only the value and MPN bytes in the PCB. The checked THT swap held R1 at 38,40 mm and 90 degrees, reported one unrouted connection and blocked export. Replacing C1 with C3 produced distinct removal and addition entries. Bulk tolerance editing and single-step undo/redo passed with 0 unrouted on the field-only preview.
- The preceding Part 4 build at target/cf-check/release passed the nine existing workflows mcp, agent, placement, vias, zones, led, follow, studio and workspace before the last sync-only refinements. On 17 December 2026 (Claude Code) all nine were rerun against the final parts build target/release/circuitforge.exe with KiCad 10.0.8 and all exited 0 (about 10 minutes total). Logs are target/cf-check/rerun-<name>.log. Cargo and Ruff were not rerun. The final regulator ZIP contained zero DRC violations, zero schematic parity differences and zero unrouted connections. Project settings ignored five DRC and four ERC checks. The local server and test processes did not change the running MCP host.
- Both follow-ups were done in the next increment (shared wiring in Rust and tests/fixture.py).
- To repeat, set CIRCUITFORGE_KICAD to the installed CLI, optionally set CIRCUITFORGE_CACHE_DIR to target/cf-check/test-cache, then run python tests/packages.py with the parts executable. Give tests/sync.py and tests/sync_ui.py the same executable; they build or reuse target/cf-check/fixtures/regulator via tests/fixture.py, or take an explicit routed Blank.kicad_pcb as the second argument. Its TEST- identifiers are placeholders. Do not treat it as a production design.

## Previous source increment | Verified packages, 17 December 2026

Part 3 uses target/release/circuitforge.exe. Workspace Properties and cf_inspect library item packages enumerate compatible installed modules. The checker in core/src/board/packages.rs requires a one-to-one pin/pad number match. The front fabrication extent and nearest pad spacing are estimates. Repeated or unnumbered pads fail. Caller-selected packages are checked on staging and again on layout. The original blank template still limits initial generation to 40 connected parts and a single sheet. Multi-unit layout and thermal pad exceptions are unsupported. The root app, installer, archives and host configuration are unchanged.

All 26 release Rust tests including both installed checks passed. tests/catalog_ui.py passed selection of C_0402_1005Metric, undo, redo, multi-unit placement, alternate pin and ERC blocking. tests/packages.py passed the disconnected-package rejection, wrong-unit rejection, regulator circuit, clean ERC/DRC, zero unrouted, commit and ZIP BOM readback. The outstanding Part 2 catalog, zones, studio and workspace regressions passed on the Part 2 binary.

## Previous source increment | Installed KiCad catalog and schematic placement, 16 December 2026

Run `target/release/circuitforge.exe` for the editor or MCP. Build with `cargo build --release --locked --offline`. The older build paths below describe earlier increments. The running host configuration, root exe, installer and distribution ZIPs are unchanged. No new dependency or download. Preserve .lab/linux and .lab/livenp6lfjho.

- Part 2 of PROMPT-PARTS-LIBRARY.md. On this Windows installation, 223 installed .kicad_sym files and 155 .pretty folders produced 22,911 symbol entries and 15,468 footprint names. The 15 built-ins require no installed index. Search in Library > KiCad and through cf_inspect with query library, source kicad. Use the exact symbol ID for detailed offsets. See WORKSPACE.md and PHASE2.md for examples.
- core/src/board/catalog.rs resolves local inheritance, preserves real pin functions and produces a self-contained definition for each placed symbol. src/project/catalog.rs discovers files, fingerprints metadata, caches the index per KiCad 10.0 installation and serves shared 25-item pages. Only metadata and footprint names go into the cache. The user cache is optional. Tests set CIRCUITFORGE_CACHE_DIR to target/cf-check/test-cache. Selected definitions are embedded only in draft and exported designs. Do not distribute the installed library files.
- The root-sheet writer supports symbol_unit and alternates on placement. Unit zero graphics and pins are common. Multiple gates share a reference when units are distinct with matching library and value. KiCad resolves global power nets. Explicit A/K and +/- pin functions supplement the simple battery polarity advisory. The revision, digest, ERC, DRC and separate export gates remain in place.
- Limits include default body style only, simplified graphics, numeric classification for common Device families rather than arbitrary manufacturer parts, and no multi-unit property synchronization. Project search covers saved definitions. Integrated chat templates remain built-in based. The footprint tab lists names only. Installed default footprints are unverified. Existing PCB updates, selectable packages and layout from installed symbols are still pending.
- Offline Windows verification using KiCad 10.0.8 passed cargo fmt --all --check, release workspace Clippy for all targets with -D warnings, and 25 release tests including both installed-library checks. Ruff passed on tests/catalog.py and tests/catalog_ui.py. Chrome tested installed search, paging, filtering, capacitor normalization, undo/redo, three LM358 units sharing U1, STM32 alternate selection and the disconnected ERC gate. The MCP workflow checks an embedded schematic with two global rails and verifies unchanged original files. KiCad printed sandbox registry warnings while producing usable reports.

## Previous source increment | Engineering values and properties, 16 December 2026

Read PROMPT-PARTS-LIBRARY.md. This is the first increment. Run `target/release/circuitforge.exe` for the editor or MCP. Build with `cargo build --offline --locked --release`. Other test directories under target/cf-check were used for concurrent checks and can contain earlier builds. The root exe, installer, archives and MCP configuration are unchanged. Preserve .lab/linux and .lab/livenp6lfjho.

- Rust in core/src/board/value.rs validates values for the numeric built-ins and selected Device identifiers. SI values are derived from canonical KiCad text at read time. The editor uses a loopback preview and stores the edits in one undo entry. The electrical unit is separate from the schematic unit number. Chat add and set values use the same preview. cf_draft checks every symbol before KiCad runs. See PHASE2.md for the schema.
- Hidden properties persist in schematic files, connectivity and generated footprint fields. The workspace groups loaded references under Library > Draft BOM. KiCad generates the manufacturing BOM with explicit rating and supplier columns. Tests use dummy MPNs. No supplier queries, downloads or new dependencies.
- Current limits include fixed packages, 15 placeable symbols, no PCB synchronization or bulk edits, no property clearing, a finite dielectric list and no verification of ratings against datasheets. Draft BOM counts distinct references and does not resolve repeated sheet instances or variants. Integrated chat supports value changes, while ratings are entered in the inspector or via MCP.
- Verification on Windows with KiCad 10.0.8 and offline Cargo under target/cf-check passed formatting, release Clippy for all targets with warnings denied, and all 22 release tests with --include-ignored. Ruff passed for components.py, studio.py and led.py. Registry warnings from sandboxed KiCad did not prevent report generation. The components workflow checked grouped capacitor values and three reference-specific failures. The LED workflow checked a rejected 10uF resistor, SI input, committed PCB fields and a 17-file manufacturing ZIP including TEST-330, 250mW and 1% in BOM.csv.

- Python results by binary, each invoked as python tests/<name>.py <exe>. The final components/release build passed components, mcp, placement, vias, led, studio and follow. The earlier target/cf-check/release build from this increment passed agent, zones and workspace. Those three ran before the last editor and PCB property refinements. Studio used a local provider fixture. No live model, Linux, installer or package test was run for this increment.

## Historical plan | Package selection

Continue with part 3 of PROMPT-PARTS-LIBRARY.md. Keep the installed search available and validate actual pin and pad numbering before allowing a footprint choice.

Add a verified package selector: validated alternate footprint mappings per built-in symbol (pin_to_pad checked against the installed KiCad library), chosen before cf_layout and visible in cf_inspect library. Then preview a UUID-based add/change/remove diff on a populated board that preserves existing copper, zones and locked objects. Keep the revision, candidate digest, DRC and export gates. No automatic publication.

## Packaged 0.3.1 (16 December 2026, evening)

The root `CircuitForge.exe`, both ZIPs and `CircuitForge-Setup-0.3.1.exe` now contain everything through the zones increment and selection fix below. Version strings were bumped in Cargo.toml/Cargo.lock, the MCP serverInfo, CLI usage, installer `.iss`/setup-info, tests/installer.py, README, WORKSPACE and OVERVIEW. An MCP host was running `target/release/circuitforge.exe` (PID 24936), so it was not stopped and `target/release` was not rebuilt. `tests/package.py` now takes an optional binary path and packaged `target/release/circuitforge.exe`. **The `.mcp.json` server still runs the older target/release build.** Stop it, run `cargo build --release --locked` and reconnect it to use 0.3.1 there. The old `CircuitForge-Setup-0.3.0.exe` was left in place. Delete it only with the owner's approval. Cleanup after packaging, approved by the owner: the 51 `.lab/tmp*` test folders (192 MB) were deleted. Tests recreate them, and the evidence images had already been kept in `output/playwright/`. `.lab/linux`, `.lab/livenp6lfjho`, the other `.lab` experiment files, `samples/.circuitforge` and the 0.3.0 installer were kept. Backup: `..\EDA-backup\CircuitForge-0.3.1\` holds the 0.3.1 exe, setup, both ZIPs, THIRD-PARTY.txt and this handoff, verified byte-for-byte. Verification: tests/package.py, tests/windows_package.py and tests/installer.py passed (see the installer line below). The installer is still unsigned.

## Previous source increment | Ground and power zones, 16 December 2026

The source build at `target/release/circuitforge.exe` and the packaged 0.3.1 files above both contain this increment. Preserve `.lab/linux` and `.lab/livenp6lfjho`. Ask before downloading, adding licenses, deleting files, publishing, stopping other processes or rebuilding packages. Cargo stays offline. No new dependency or key.

- `core/src/board/zone.rs` (new) defines `Zone` for `cf_draft.zones`: named net, F.Cu or B.Cu, outline (3 to 256 points, simple polygon, at least 0.01 mm², no repeated vertex), required `clearance_nm` (0 to 10 mm), optional `min_thickness_nm` (default 0.25 mm), `pad_connection` thermal/solid/none, `thermal_gap_nm`, `thermal_bridge_nm` (defaults 0.5 mm), `priority` 0 to 100, `islands` remove/keep and `name`. Up to 32 per draft. `edit_pcb` takes a zones slice and appends KiCad zone nodes with `(fill yes ...)` and no fill polygons. Different-net zones overlapping on one layer with equal priority are refused before KiCad runs. Unknown, empty or ambiguous nets and unsupported layers are refused.
- `board::refill(candidate, filled)` copies `filled_polygon`/`fill_segments` from a KiCad-saved copy into our text by zone UUID and leaves everything else byte-for-byte. KiCad 10 saves `(net "NAME")` instead of `(net N) (net_name ...)`, tabs and version 20260206, so a full-file save is never adopted. Missing, extra, renamed or re-netted zones fail the draft. Refilling twice replaces rather than appends.
- `src/project.rs` refills when the draft adds zones or touches copper (layout, routes, moves) on a board that already has zones: it copies the candidate to `<tx>/fill`, runs `kicad-cli pcb drc --refill-zones --save-board` there, splices the fill, deletes the scratch copy, then computes the candidate digest. The normal base/candidate DRC comparison still runs with `--refill-zones`. `validation.zones` lists each zone's net, layers, priority, clearance, pad connection, thermal settings, island mode and fill (`polygons`, `islands`, `unconnected`, `area_mm2`), capped at 64 zones, plus advisory warnings `empty_fill`, `islands_kept` and `unconnected_fill`. The ticket records the zones.
- KiCad 10.0.8 facts measured here: kept islands are written as `(island yes)` and reported as `isolated_copper` warnings, which do not block. KiCad marks an island only when another region of the same zone is connected. A zone that reaches nothing fills silently with no flag, hence the separate `unconnected_fill` check. It counts a region as connected if it contains a same-net pad or via centre or a track endpoint, or is crossed by a same-net track. Thermal spokes cross the pad centre on both axes, so relief gaps show at pad corners. `pad_connection: none` leaves the pad unconnected and DRC blocks it as unrouted.
- `core/src/board/scene.rs` adds net and island flags to `scene.zones` (fill) and a new `scene.zone_outlines` (outline, layer, net, UUID, filled flag). `src/diagram.rs` scanline-fills KiCad's fractured polygons (back side first, F.Cu dim red, B.Cu dim blue, kept islands orange), dashes zone outlines and adds a FILL legend entry. The 4-bit palette now has 11 colours.
- The draft preview callback is now `FnMut`. With zones it fires twice: the outline frame before the refill, then the filled frame before DRC. Follow therefore shows the dashed outline, then the real fill, then the checked candidate. `ui/app.js` turns the Zones layer on for agent views (`model.follow`), dashes outlines, tints islands, lists zones and zone warnings in Design checks (click to center) and describes zone drafts in Activity. Zone-only drafts open on the PCB tab. MCP schema, `INSTRUCTIONS`, cf_draft description and the diagram legend text describe zones. The feed summary adds `zones`, `zone_nets`, `islands` and `empty_zones`.
- Tests. `core/tests/regression.rs` adds `zones_write_named_net_settings_and_reject_bad_outlines` and `refill_copies_kicad_fill_by_uuid_only`, which includes the KiCad 10 net syntax, island flag, area and connectivity. New `tests/zones.py` uses two front 0805 capacitors and KiCad. A full-board thermal GND plane plus one signal track passes with unrouted 0, the PNG contains fill colour and a pad corner sits in the relief gap. Solid connection fills the pad corner and has more area. `none` leaves one unrouted and commit is refused. A zone split by the signal track keeps one `(island yes)` region with an `isolated_copper` warning and orange in the PNG, and removes it by default. A zone that reaches nothing reports `unconnected_fill`. Equal-priority overlap of two nets is refused. With priority 1 vs 0, both fills exist and no vertex of one lies inside the other, with no short or clearance finding. A self-crossing outline and an unknown net are refused. The thermal plane commits, reopens with one zone and the saved board contains `(filled_polygon` and the zone name. `tests/follow.py` now adds a B.Cu GND plane to the routed LED board. The follower sees a filled preview frame before checks finish, then the draft on the PCB tab with the Zones layer visible, and a tinted canvas pixel at the board centre. The commit is followed, and the event text names the zone net. Screenshot: `follow-zone.png` in the test root.
- Windows verification with KiCad 10.0.8, offline Cargo under target/cf-check: cargo fmt --all --check, cargo build --release --locked, all-target release Clippy with -D warnings, and release workspace tests (19 plus one ignored by default, all 20 with --include-ignored) passed. Ruff passed on tests/zones.py, follow.py, vias.py and studio.py. All nine Python workflows passed on the final executable, run in sequence: mcp.py, agent.py, placement.py, vias.py, zones.py (94 s), led.py, follow.py, studio.py and workspace.py. workspace.py drags a part on Tiny Tapeout, which now refills its 167 zones, and still passed in 77 s. KiCad printed sandbox registry warnings but returned usable reports. Not run: export.py (removes a fixture marker; ask first), viewer.py, manufacturing.py, host.py, Linux, package and installer tests. Gerber output of a zone board was not checked, although committed boards now carry KiCad's fill and manufacturing exports with --check-zones. No MCP client was restarted.
- Fixes during the run: the splice first compared `net_name`, which KiCad 10 no longer writes, and the zone net was then read in both syntaxes. The first island test used a zone that reached nothing, and KiCad did not flag it, which led to `unconnected_fill`. A zone-only draft opened on the schematic tab in Follow, and drafts with zones now open the PCB. The first thermal probe sat on a spoke.
- Images: `output/playwright/zone-fill/` (follow-zone.png from the browser, agent-zone.png, thermal.png, island.png and priority.png returned over MCP).
- Selection outline fix (owner report, same day): the PCB selection marker was a square of radius "farthest pad + pad size" around the footprint origin. BT1's origin is pad 1, so the square reached 20 mm left of it and hung off the board. `partBox` in `ui/app.js` now takes the footprint-local bounds of the courtyard, or pads and graphics if there is no courtyard. The outline is drawn rotated with the part. Follow no longer auto-selects a part, either on start or on each new model. tests/follow.py asserts `chosen === null` while following. Checked by hand on the LED board: BT1, D1 and R1 outlines stay inside the edge, and R1 rotated by 90° turns its outline. follow.py, studio.py and workspace.py passed again.
- Limits: no zone tool in the workspace; existing zones cannot be edited or removed through the API; one layer per new zone; no keepouts, hatched fills, teardrops or per-pad overrides; the `unconnected_fill` check is a geometric approximation; large zone-heavy boards (Tiny Tapeout has 167 zones) now pay one extra KiCad refill per copper draft.

## Previous source increment | Through vias, routing feedback and live previews, 16 December 2026

Use `target/release/circuitforge.exe` for both the workspace and MCP. The connected host, root exe, ZIPs and installer still use earlier code. Preserve `.lab/linux` and `.lab/livenp6lfjho`. Ask before downloading, adding licenses, deleting files, publishing, stopping other processes or rebuilding packages. Cargo stays offline. No new dependency or key is needed.

- `core/src/board/edit.rs` accepts optional `routes[].vias` via `cf_draft`. Each entry has a zero-based interior `point`, `size_nm` and `drill_nm`. Indices increase, locations are unique across new vias, drill is at least 10,000 nm and smaller than the outer diameter, diameter at most 10 mm. Each through via changes sides between F.Cu and B.Cu. Segments and vias share a resolved net and have separate UUIDs. `scene.rs` exposes layers and drill on readback. See WORKSPACE.md for a complete route.
- `src/project.rs` records transitions in validation, including direction and dimensions. Within each submitted route, advisory `validation.route_feedback` flags off-grid angles and same-layer bends of 90 degrees or more. Up to 100 warnings are returned. Perpendicular grid bends can carry a pair of replacement points. MCP geometry remains explicit. Reindex later vias and revalidate after edits. The manual and integrated chat drawing tools bevel perpendicular turns on creation. No obstacle avoidance, manual new-via tool, blind/buried vias, track replacement or automatic routing.
- `src/api.rs` and `src/diagram.rs` return an MCP image/png content block alongside structured data for cf_layout and supported PCB drafts, even for DRC-blocked routes. The local 800 by 576 indexed diagram shows approximate courtyards, reference labels, pad 1, connections before routing, both copper sides and via locations. It never captures the desktop. This is a planning aid. Curves, text, shapes and layers are simplified, fills omitted, references suppressed above 80 components. Boards lacking usable edge bounds or exceeding 512 footprints or 5,000 tracks can omit the image. Host display varies.
- `src/project/feed.rs`, `src/workspace.rs` and `ui/app.js` show progress before checks finish. Follow polls at 150 ms and can show placement, schematic or copper frames before the final checked transaction. One replaceable `agent-preview.json` per store contains design geometry, capped at 16 MiB on write and matched by hash, board and revision. A newer frame can supersede one still in flight. Feed events alone never authorize a commit. Candidate views check the ticket hash, project identity, abort status and digest. Opening another tab now loads the current saved version rather than resetting the session to its launch board. Explicit project changes still affect that shared workspace session.
- Agent review can load a checked layout or routed candidate read-only. Design checks lists layer changes, via drill and diameter and route warnings with click-to-center. Discard returns to the saved board. Follow remains view-only. Schematic proposals are viewable through Follow.
- `tests/vias.py` uses two front SMD capacitors. A missing return via leaves an open connection. An oversized via triggers a KiCad clearance finding and blocks commit. A correct pair of 0.8 mm vias with 0.4 mm drills passes with zero errors and zero unrouted, commits and reopens with the expected layers. The test also decodes both MCP images and checks PNG data and colors. `core/tests/regression.rs` covers reverse-side routing, bad indices, drill constraints and bend feedback. `tests/follow.py` exercises a two-via LED board and a second tab reviewing it. `tests/studio.py` checks corner trimming.
- Windows verification with KiCad 10.0.8 ran offline under target/cf-check. cargo fmt --all --check, cargo build --release --locked, release workspace Clippy for all targets with -D warnings, and release workspace tests passed (17 plus one ignored by default, all 18 with --include-ignored). Ruff passed on tests/vias.py, follow.py and studio.py. KiCad printed sandbox registry access warnings but returned usable reports.
- All eight requested and added Python workflows passed on the final isolated executable. They were tests/mcp.py, agent.py, placement.py, vias.py, led.py, follow.py, studio.py and workspace.py. The LED regression verified its 17-file manufacturing output. No remaining suite failures. Standalone export.py (removes a marker), viewer.py, manufacturing.py, a live model host, Linux and packaging/installer checks were outside this run. No installed MCP client was restarted.
- The initial two-tab review failed because the second tab reselected the launch board. The corrected test passed after the current-project fix. The extended Follow run then took the sharp corner feedback, aborted that LED draft, inserted the suggested pair of points and committed the clean result with eight segments, two vias, zero routing warnings and zero missing connections. The browser observed provisional sheet and copper frames. During this run the server emitted the two copper checking events 631 ms and 857 ms after draft start, approximately 15 and 16 seconds before validation finished. These are feed timestamps for a single run, not guaranteed display latency. Images are in `output/playwright/via-feedback-34ed8d4e3b6cdc4f/` (agent-placement.png, agent-routed.png and follow-pcb.png).

## Previous source increment | Agent-controlled placement, 16 December 2026

The original 10-part, 7-net live example motivated this change. Preserve `.lab/livenp6lfjho` and the registered WSL disk in `.lab/linux`. The release executable can be locked by an MCP host. Use the isolated build below. Ask the owner before downloads, licenses, deleting files, publishing, stopping other processes or rebuilding packages, ZIPs or the installer.

- `core/src/board/layout.rs::populate` accepts optional front placements through a slice. `core/src/board/placement.rs` checks unique known references, integer origins on a 5,000 nm grid, absolute counterclockwise rotations of 0, 90, 180 or 270 degrees, rotated front courtyard bounds strictly inside Blank and pairwise non-overlap including default parts. Pad and field angles use the same transform as board edits. Curved courtyard bounds reuse the board arc extrema calculation.
- The default walks weighted net adjacency with reference tie breaks, favouring smaller nets, then fills a serpentine grid with a nearby free site search for larger packages. It computes defaults independently so partial overrides never silently move neighbours. This is a heuristic. Courtyard boxes can reject valid tight arrangements. Up to 40 fully connected built-in symbols are accepted on one sheet, subject to fit. No back placement or populated-board sync.
- `src/api.rs` describes placement in the MCP schemas and initialize instructions. `cf_layout` returns absolute pads and nets. Send the same placements, layout digest and routes together to `cf_draft`. `src/project.rs` regenerates and verifies the board digest and records the placements in the ticket. `src/project/feed.rs` and `ui/app.js` report explicit placement counts for both calls. See WORKSPACE.md for an example.
- `core/tests/placement.rs` covers deterministic output, invalid inputs, rotations, partial overrides, 40 parts and rejection at 41. The installed-library test also generates a 40-resistor board for KiCad DRC, intentionally unrouted. `tests/placement.py` builds six header pairs with interleaved references and uses identical straight pad-to-pad routing for both layouts. Both passed with zero DRC errors and zero unrouted, 12 tracks each. Total length fell from 288 to 72 mm for this fixture. Reordered inputs preserved the digest. Omitting the overrides failed the digest check. Only the explicitly placed board was committed and reopened.
- Verified on Windows with KiCad 10.0.8 and offline Cargo in target/cf-check. Formatting, locked release build, all-target release Clippy with -D warnings and workspace release tests passed (16 passed by default, all 17 with --include-ignored). tests/mcp.py, agent.py, placement.py, led.py, follow.py, studio.py and workspace.py passed against the isolated release build. Follow initially checked the revision before stopFollow finished reloading. The regression now waits for the busy flag to clear and passed on rerun, including explicit placement counts for both events. The sandbox printed KiCad registry access warnings during checks. No download was needed.
- Outside this increment's checks were export.py (deletes a fixture marker), host, standalone viewer and manufacturing scripts, Linux, package and installer tests. The packaged exe, ZIPs, installer and bound MCP host are unchanged. Rebuild packages only with owner approval.

## Previous session (16 December 2026, Follow agent)

New: the workspace can follow an MCP agent live, view only. See WORKSPACE.md, "Follow an agent live".

- `src/project/feed.rs`: `Project::record` appends one summary line per MCP call to `<store>/agent-feed.jsonl` (best effort, never fails a tool call, rotates at 4 MB to `.1`). `Project::feed(after)` returns whole lines after a byte offset, with `reset` if the file rotated. `Project::candidate_scene(tx)` renders `<store>/<tx>/candidate` read-only without changing the open project. `summarize` builds the display-only event (tool, references, lib, value, wire/route/move counts, footprints from cf_layout, allowed, new errors, unrouted, polarity count, tx, output path, error text).
- `src/api.rs` records after every tools/call. `src/workspace.rs` adds ops `agent_feed`, `agent_candidate` and `agent_open`; the last uses `open_export`, so the workspace only steps along the bound project's export chain.
- `ui/app.js`: `openBoard` view setup was extracted into `showModel(next, file, keep)`. Follow logic (`startFollow`, `followTick`, `followEvent`, `describe`) polls every 700 ms, catches up on start (latest commit, then any later draft, last six events), shows schematic drafts on the sheet and PCB drafts on the board, and disables every edit control. `active()` and `commitEdit()` refuse edits while following. Header button `#follow`, stage badge `#followBadge`.
- `tests/follow.py <exe>`: a workspace follows while an MCP client builds the battery / 330 ohm / LED circuit; asserts the library and footprint events, the schematic draft on the sheet, 3D disabled for drafts, the commit, the routed PCB draft (3 footprints, 7 tracks), the final commit revision, view-only controls and that stopping restores editing.
- Verified on Windows with KiCad 10.0.8: cargo fmt --check, release build, release Clippy -D warnings, 13 Rust tests (one installed-library test ignored by default), tests/follow.py, mcp.py, agent.py, led.py, export.py, studio.py, workspace.py, package.py and windows_package.py. Root exe and both ZIPs rebuilt.
- Fix (same day): following an agent that restarted on the original project jumped back to the older chain and failed on each new commit, and stopping showed the stale board. The follower now tracks `agentAt(event)` (commit output, otherwise the event's board folder) and moves with `agent_open`, which uses the new view-only `Project::open_family` (same parent, same board name, same base folder before `.cf-export-`). Catch-up shows the agent's latest version plus any later draft there. tests/follow.py now restarts a second MCP server on the original, asserts the switch, a fresh follower's catch-up and that a foreign project (samples/Probe) is refused. cf_open is unchanged.
- Limits: polling, not push; a draft aborted or cleaned before the workspace reads it shows "draft is no longer available"; the feed is per store, so a workspace on another project sees nothing; a live Claude Code or Codex session driving the MCP server while following has not been recorded as a test.

## Windows installer (16 December 2026)

- `installer/CircuitForge.iss` (Inno Setup 6, found at `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`) builds `CircuitForge-Setup-<AppVersion>.exe` (0.3.1 is current; about 4.4 MB) in the repo root from the packaged `CircuitForge.exe`, `THIRD-PARTY.txt`, README, WORKSPACE, PHASE2 and the four samples (no `.circuitforge` stores, locks or exports). `installer/setup-info.txt` is the pre-install page.
- Per-user, no admin (`PrivilegesRequired=lowest`), default `{autopf}\CircuitForge` so the install folder stays writable (opening a sample writes exports beside it). Start menu entry, optional desktop icon, launch after install, uninstaller. Warns, without blocking, when KiCad 10.0 is not in its standard folders and `CIRCUITFORGE_KICAD` is unset.
- `tests/installer.py` compiles it, installs silently with no shortcuts into `.lab`, checks the installed exe matches the package, runs the installed app (default board, Divider sample, Run checks, embedded three.js), uninstalls and confirms removal. Passes. Rebuild order: `tests/package.py [binary]` then `tests/installer.py`.
- Not signed: Windows SmartScreen will warn on other PCs until a code-signing certificate is added. Bump `AppVersion` in the .iss with each release; keep `AppId` fixed so upgrades replace the old install.

## Previous session (16 December 2026, repackaged with embedded three.js)

The root CircuitForge.exe and both ZIPs now include everything in the development increment log below: named pins and polarity warnings, 15 mapped KiCad packages, the 3D viewer, checked manufacturing ZIPs and the eighth MCP tool, cf_manufacture.

three.js 0.180.0 (MIT) is vendored unmodified in `ui/vendor/three/` (three.module.js, three.core.js, GLTFLoader.js, OrbitControls.js, BufferGeometryUtils.js, LICENSE, README.txt) and embedded by `three_module` in src/workspace.rs via include_str!. It was copied from the owner's existing local npm install, which was the version previously tested; nothing was downloaded. CIRCUITFORGE_THREE_DIR and node_modules lookup were removed. tests/package.py appends the three.js licence to THIRD-PARTY.txt. To upgrade three.js, replace those files from the matching npm release, keep the URL layout under /three/, and re-run tests/viewer.py.

Verified on Windows with KiCad 10.0.8 after repackaging: cargo fmt --check, release build, release Clippy -D warnings, tests/package.py, tests/windows_package.py, tests/mcp.py, tests/agent.py, tests/led.py, tests/studio.py and tests/workspace.py with target/release; tests/viewer.py --manufacture passed using CircuitForge.exe extracted from CircuitForge-Windows.zip into an empty folder with no three.js environment variable. The extracted exe is 5.7 MB.

target/cf-check/Open-LED.cmd still sets the old variable; it is harmless build output. When an MCP host is connected it locks target/release/circuitforge.exe; stop it before rebuilding and reconnect afterwards.

## Packaged baseline

- Phase 1 compared Sculta, KiCad, LibrePCB and Rust libraries. Live experiments exercised KiCad IPC, commit cancellation, save-as, revert and JSON design-rule checking (DRC). A no-op save migrated the board format, and save-as omitted schematics. Repeated DRC runs sometimes reported different endpoints for the same missing connection.
- Phase 2 passed the supported saved-project agent workflow. See PHASE2.md and tests/evidence. CircuitForge.exe opens the Phase 3 PCB workspace with Tiny Tapeout. CircuitForge-Windows.zip contains the runnable preview. CircuitForge-Agent-Source.zip contains the Rust workspace, UI and tests.
- Rust core/src/board.rs, board/scene.rs and policy.rs handle parsing, resolved components, signals, pins, geometry, coordinate edits and validation comparison. src/project.rs owns snapshots, hashes, DRC, ERC, netlist export, locking and recovery. src/api.rs serves the CLI and seven MCP tools (cf_inspect, cf_draft, cf_layout, cf_open, cf_preview, cf_validate, cf_transaction). src/workspace.rs embeds ui/ and serves a private loopback session in an app window.
- Agents can inspect, preview one move, validate, commit, undo, abort or query status. The editor supports moves, rotations, trace drawing, sheet and symbol edits, library placement, undo/redo and proposal review. ui/studio.js owns draft history and tools. ui/chat.js and src/chat.rs integrate offline commands and optional Chat Completions plans. core/src/board/{edit,schematic,layout}.rs implement saved-file operations. See WORKSPACE.md for the one-way starter PCB limits. Only saved files are read. Board revisions 20241229 and 20260206 support placement edits. KiCad 10.0.8 and 10.0.9 are allowed for validation. Use native Linux storage for Linux export.
- Tested with real KiCad, Codex app-server on Windows, Chrome automation and Windows and Linux CLI workflows. Review the limitations in WORKSPACE.md before promising editing capabilities. On the original PC .lab/linux holds a registered WSL disk. Never treat it as disposable build output.

## Earlier session (16 December 2026, Claude Code)

The owner tested the MCP server live from a Claude Code session, then asked for agent-workflow fixes, a UI redesign, a rebuilt package and a folder cleanup. Everything below is in source **and** in the packaged CircuitForge.exe and both ZIPs.

**Live MCP test.** From the empty Blank project an agent built BT1 (3V) → R1 (330) → D1 (LED) in one cf_draft, passed ERC/DRC, committed, ran cf_layout and routed three nets (B.Cu and F.Cu, 0.5 mm, no vias) with zero DRC errors. Exports live under `.lab/livenp6lfjho/` (the project `.mcp.json` binds). Findings that drove the fixes: `remove` was mandatory, cf_open rejected the output folder, "routed" could only be inferred from the DRC error count, every built-in pin is named `~` so LED and battery polarity are unknowable, and the starter layout uses generic footprints.

**Agent workflow fixes (step 1).**
- `core/src/board/schematic.rs`: SheetEdit `symbols`, `wires`, `remove` (and `junctions`) default to empty, so agents may omit them.
- `src/project.rs` `Project::new`: accepts a folder holding exactly one `.kicad_pcb` (commit/undo outputs), so `cf_open` takes the folder path. Export-chain checks in `open_export` are unchanged.
- `core/src/policy.rs`: DRC comparisons now return `validation.unrouted` (count of `unconnected_items` in the candidate; `null` for ERC). Tool descriptions tell agents 0 means fully routed.
- `src/api.rs`: `initialize` returns MCP server `instructions` (const `INSTRUCTIONS`). Hosts such as Claude Code and Codex add them to the agent context. They give the workflow, tell the agent to research datasheets or reference circuits with its own web search before choosing values or wiring real parts and cite sources, to state pin-to-function assumptions (built-in pins are numbered only), the nm/grid rules, and never to call a board routed unless `unrouted` is 0. The server itself does no web access.

**UI redesign (owner asked for a Figma-like neutral theme and font, less clutter, smoother).**
- `ui/style.css` rewritten around variables in `:root`: neutral greys (#1e1e1e canvas, #2c2c2c panels), one accent #0d99ff, 40 px bars, ghost buttons, filled pill tabs, short dialog animation, `prefers-reduced-motion` respected. Font stack starts with Inter and falls back to Segoe UI Variable; Inter is **not bundled** (see next steps). Do not copy Figma's brand assets or its proprietary Figma Sans font.
- `ui/app.js`: dot grid drawn as one cached `createPattern` fill (`drawGrid`) instead of thousands of `fillRect` calls; pad and drill outlines cached as board-space `Path2D` per pad and rebuilt only when the part moves (`padShape`, key includes position, offset, angle, size); zoom/scale DOM writes skipped when unchanged (`hud`). Canvas selection, highlight and label colours moved to the accent. `ui/studio.js` selection colours likewise. List rows use `content-visibility: auto`.
- Measured on Tiny Tapeout (309 footprints, 2,143 tracks) in headless Chrome at 1440×880: 7.0 ms median, 7.7 ms p95 per wheel-zoom frame. The old UI was not measured, so no speed-up claim.

**Packaging and cleanup.** Release rebuilt, `tests/package.py` refreshed CircuitForge.exe and both ZIPs, `tests/windows_package.py` passed. Moved out of the checkout to `EDA-backup\`: CircuitForge-0.2.0.exe and two unreferenced screenshots. Deleted (regenerable): `.lab/tmp*` test folders, `target/debug`, `target/verify`, `target/tmp`, `.ruff_cache`, `samples/Probe.cf-export-*`, `samples/.circuitforge`. Kept everything else in `.lab` (WSL disk, MCP project, experiment tools and evidence). Tests recreate `.lab/tmp*`. Ask before removing them.

**Gaps in that packaged baseline.** The test gaps below are addressed in the subsequent source build.
- `tests/mcp.py` hard-codes `target/release` and ignores argv; the other test scripts accept a binary path.
- While an MCP host is connected, `target/release/circuitforge.exe` is locked, so `cargo build --release` and packaging fail. Build to another `CARGO_TARGET_DIR` for testing, or stop the server and reconnect it afterwards.
- `cf_open` with a folder is covered by a one-off scratch script, not a committed test. Add one to tests/agent.py.

## Decisions to preserve

1. Keep Rust core operations independent of the CLI, MCP, model provider and UI. Use typed, compact, discoverable operations with structured diagnostics. Resolve selectors to stable, unambiguous IDs before writing.
2. Preserve the original project, unsupported data and human changes. Preview before publication. Reject stale revisions, changed candidates, incomplete required checks and unsafe writes. Keep recovery and undo explicit. Never silently overwrite an open project.
3. Allow existing issues while rejecting new or worsened errors. Compare individual findings including multiplicity. Never rely on the total error count or CLI exit code alone. Keep ambiguous cases blocked until equivalence is proven. Expose warnings, exclusions, validation context and limits. Passing DRC does not establish electrical or manufacturing readiness.
4. Target Windows and Linux. A running KiCad editor is allowed. Follow the licensing direction above.

## Five-minute orientation

For current source run the fresh build with `--gui` from the checkout root. For the packaged tour open CircuitForge.exe with samples/ beside it. Select Open project → Voltage divider. Compare the schematic and PCB. The example has three symbols, three nets, three footprints and 12 track segments. Open project → New circuit → AI chat and send “Build a voltage divider”, then “Set R1 to 22k”. Undo once to revert just the value. Run checks → Export copy → Open exported board → Create layout. Unrouted connections should block the next export. See WORKSPACE.md for the pin map. For agents: the checkout's `.mcp.json` registers `target/release/circuitforge.exe <board> mcp`. Reconnect the server after rebuilding.

## Development capability boundaries

| Surface | Working in source | Limits |
|---|---|---|
| Schematic | Edit symbols and wires, split tees and preserve crossings. Agent drafts support local pin labels and no-connect flags. | Place on root only. Limited child edits. Planned paths reject pin crossings and collinear overlaps. Raw wires bypass the planner. |
| Library and layout | 15 built-ins, installed KiCad catalog, verified packages, bulk edits and UUID-based Update PCB. | Start with empty Blank, one sheet and 1-40 single-unit components. Sync requires supported linked starter boards and leaves copper fixed. Inspect added footprints and routing gaps. |
| PCB | Move and quarter-turn eligible front and back footprints, draw straight and 45° tracks on front or back copper, snap to pads and vias. cf_draft adds named-net zones that KiCad fills during checks. | Through vias need a track. Zones via cf_draft only; no zone editing in the workspace. Autoroute supports unrouted two-layer rectangular boards. No push-and-shove. Some display geometry is approximate. |
| Chat | Offline parser and three templates. Optional Chat Completions model returns up to 64 actions per turn. Invalid actions roll back the turn. | No model bundled. AI mode sends a limited design summary and conversation to the selected endpoint. Never put keys in source, logs or packages. |
| External agents | cf_inspect (incl. sheet, library, board), cf_draft, cf_layout, cf_open, cf_preview, cf_validate, cf_transaction, cf_manufacture. Agents can place, wire, revalue, move, lay out and route in checked transactions and chain exports. Server instructions on initialize; optional sheet fields; cf_open accepts an output folder; `validation.unrouted`. | cf_draft sheets accept paths and pin-to-pin connect; Rust splits, adds junctions and refuses wires over pins. Connect does not route around symbol bodies. Polarity checks are advisory and limited to simple battery paths. Integrated chat cannot publish. Trusted external clients can commit a validated copy. |
| Persistence | One undo entry per gesture or chat edit, up to 100 in memory. Checked transactions have on-disk receipts. | Workspace drafts autosave per project and are offered on reopen; a draft from another revision is never merged, and history collapses to one step. Unsaved KiCad edits are invisible. |

## Further engineering backlog

1. Exercise repeated pads, edge connectors and no-connect flags in end-to-end fixtures. Check collisions for newly synchronized parts.
2. Extend shared Rust operations to chat templates. Evaluate a live model with permission to send project context.
3. Add standalone vias, tracks that follow agent moves and dragging that avoids obstacles. Improve clearances, pad and slot rendering, keepouts and zone controls.
4. Expand coverage for multi-unit layouts, nested and repeated sheets, Linux GUI, multilayer exports and larger boards.

## Reproduce and verify

Run from the source root with Rust, Python, Playwright and Chrome, plus separately installed KiCad. Create .lab if absent. Use CIRCUITFORGE_KICAD for a nonstandard CLI location. The host test additionally needs Codex. Packaging refreshes the root executable and both ZIPs. Preserve any running session.

~~~powershell
$exe = "target\release\circuitforge.exe"
$env:CARGO_NET_OFFLINE = 'true'
cargo fmt --all --check
cargo build --release --locked
cargo test --workspace --release --locked
cargo test --workspace --release --locked -- --include-ignored
cargo clippy --workspace --all-targets --release --locked -- -D warnings
# tests/export.py removes a test marker. Ask before running it.
python tests/mcp.py $exe
python tests/agent.py $exe
python tests/placement.py $exe
python tests/vias.py $exe
python tests/zones.py $exe
python tests/follow.py $exe
python tests/led.py $exe
python tests/workspace.py $exe
python tests/studio.py $exe
foreach ($test in "components","catalog","catalog_ui","packages","sync","sync_ui","wiring","drafts") {
    python "tests/$test.py" $exe
    if ($LASTEXITCODE -ne 0) { throw "$test failed" }
}
~~~

For a persistent local fixture, pass a fresh directory after the binary to tests/led.py. Pass the resulting PCB to tests/viewer.py after the executable, optionally followed by --manufacture. Pass the ZIP after the executable to tests/manufacturing.py. Limit cleanup to specific new .lab/tmp* directories and respect owner permissions.

Earlier packaged verification (16 December 2026): 11 Rust tests, Clippy (-D warnings), tests/agent.py, tests/studio.py, tests/workspace.py, tests/package.py and tests/windows_package.py passed on Windows with KiCad 10.0.8; agent.py and the Rust tests were re-run after the cleanup. tests/mcp.py was not meaningful for this change (it runs the stale release binary). Not run this session: tests/export.py, tests/host.py, tests/linux.sh. After the MCP draft change, tests/agent.py and tests/mcp.py (7 tools) also passed. After the connectivity change, 11 Rust tests, Clippy, tests/export.py, tests/mcp.py and tests/studio.py passed on Windows with KiCad 10.0.8. The Windows 0.3.0 development run passed 10 Rust tests, Clippy, CLI conflict and recovery checks, MCP, scripted Codex host calls and Chrome workflows with KiCad 10.0.8. Probe TP3 moved safely. TP1 disconnection was blocked. The divider reopened with the expected three nets. Rotating a connected resistor triggered ERC and an unrouted layout failed DRC. The packaged routed example had zero reported ERC and DRC findings. The extracted ZIP test exercised the New circuit and Voltage divider menu buttons after a missing handler was fixed.

The chat provider test used a loopback HTTP fixture. Free-form reasoning on a live model remains unverified. Linux evidence covers the earlier saved-project workflow. Rerun tests/linux.sh on native Linux storage before extending platform claims to 0.3.0. Tiny Tapeout has existing errors and environment-dependent font and library substitutions.

## Handoff after each increment

Report what changed, what the user can open or run, exact tests and results, remaining risks and the next concrete task. Update PHASE2.md and roadmap.md to match reality. If shipping a Windows build, rebuild and verify the root executable, sample, notices and archive. Keep a distinction between working software, research experiments, and proposals. Never claim phase completion without demonstrating its exit criteria.

## Development build | 1. Pin functions

16 December 2026, separate target/cf-check build. cf_inspect library returns name and function at each angle. LED and diode use 1 K, 2 A. Battery and polarized capacitor use 1 +, 2 -. Draft sheet validation, saved ERC and connectivity report advisory polarity warnings from KiCad nets. The check traces battery rails directly and through built-in resistors and fuses, skips ambiguous paths and cannot establish voltage or intent. Baseline cargo test --workspace --release --locked passed 11 tests and python tests/agent.py passed with CIRCUITFORGE_KICAD set. After changes the same Cargo command passed 12 tests and cargo build --release --locked passed. Root exe and archives unchanged.

## Development build | 2. Standard footprints

Each of the 15 symbols exposes a default footprint and pin_to_pad. New schematic instances carry that assignment. Layout imports the local KiCad 10 .kicad_mod, binds numbered pads to UUID-matched symbols and preserves geometry and model references. KICAD10_FOOTPRINT_DIR overrides discovery. Missing or ambiguous mappings fail. The Blank-only and 12-part limits remain. Verify package dimensions and ratings separately. Windows cargo test --workspace --release --locked -- --include-ignored passed 13 tests including all packages. python tests/agent.py and python tests/led.py with the separate executable passed. The latter aborted a reversed LED, then committed BT1+ to R1 (330) to D1 A and D1 K to BT1-. KiCad 10.0.8 reported zero DRC errors and unrouted 0. Independent pcb drc --schematic-parity found no parity issues. Five DRC rules were ignored by the project.

## Development build | 3. Saved PCB in 3D

3D requests a private, revision-checked GLB from a snapshot via kicad-cli pcb export glb. Set CIRCUITFORGE_THREE_DIR to the installed three.js package directory (tested 0.180.0), or use node_modules/three beside the executable. No vendor code bundled. GLB export and three.js load only on demand. python tests/viewer.py <exe> <LED board> passed in headless Chrome, including access checks, orbit, zoom, reset and 2D return. The LED GLB contained BT1, D1 and R1. cargo clippy --workspace --all-targets --release --locked -- -D warnings passed. Missing models and unsaved edits can be absent.

## Development build | 4. Manufacturing output

Reopen a committed export, then choose Manufacturing ZIP or use cf_manufacture with revision. The CLI command is manufacture. The gate matches the ticket hash, receipt and saved digest, refuses existing DRC errors and unrouted connections and runs fresh DRC with schematic parity and ERC on an isolated snapshot. A sibling ZIP contains Gerbers, Excellon drills, BOM, positions in mm, and review evidence. An initial plot skipped disabled layers in Blank. Generated layouts now enable both masks, silkscreens and paste layers. Missing requested files block output. Windows cargo test --workspace --release --locked -- --include-ignored passed 14 tests and release Clippy passed. python tests/led.py, tests/viewer.py --manufacture and tests/manufacturing.py with the isolated executable passed, including ZIP CRC and CSV checks, stale digest, missing receipt, unchanged track-width error and unconnected cases. No physical fabrication or vendor review.

## Development build | 5. Regression checks and current result

Windows, 16 December 2026, KiCad 10.0.8. The two existing agent regressions now take a separate executable. tests/mcp.py checks the eight tool names on a disposable Probe. tests/agent.py opens a committed folder and a board path, checks the revision after both, and asserts one missing connection on the partial route, zero on the completed route and null on ERC. tests/export.py also accepts the test binary. Tests write disposable screenshots inside the test directory. The retained viewer screenshot is output/playwright/led-3d.png.

Run from the checkout with the environment below on the original PC. The local viewer installation is external and the demo folder is build output. On other systems supply the local paths and use tests/led.py with a fresh output directory to create the example.

~~~powershell
$env:CARGO_NET_OFFLINE = 'true'
$env:CIRCUITFORGE_KICAD = "$HOME\AppData\Local\Programs\KiCad\10.0\bin\kicad-cli.exe"
$env:CIRCUITFORGE_THREE_DIR = "$HOME\OneDrive\Documents\ChatGPT\genesis\node_modules\three"
$exe = 'target/release/circuitforge.exe'
$board = 'target/cf-check/led-final/Blank.cf-export-c37de22a0d9e545d.cf-export-37f2a65b4018037f/Blank.kicad_pcb'
$zip = 'target/cf-check/led-final/Blank-manufacturing-37f2a65b4018037f-9e7523529f0d.zip'
cargo fmt --all --check
cargo build --release --locked
cargo test --workspace --release --locked
cargo test --workspace --release --locked -- --include-ignored
cargo clippy --workspace --all-targets --release --locked -- -D warnings
ruff check --no-cache tests/agent_client.py tests/agent.py tests/led.py tests/viewer.py tests/manufacturing.py tests/mcp.py
python tests/mcp.py $exe
python tests/agent.py $exe
python tests/led.py $exe
python tests/export.py $exe
python tests/workspace.py $exe
python tests/studio.py $exe
python tests/viewer.py $exe $board --manufacture
python tests/manufacturing.py $exe $zip
~~~

All commands passed. The standard Rust suite passed 13 with one installed-library test skipped by default. The inclusive run passed all 14. The retained LED project was generated with python tests/led.py $exe target/cf-check/led-final. The final MCP regression also generated and verified its own ZIP. The LED example uses the Keystone 103 holder, DIN0207 7.62 mm resistor and 5 mm LED as defaults. Its seven track segments passed the fresh parity, DRC and ERC checks with zero reported missing connections. Nine Gerbers, two drill files, the job file, two CSVs and three JSON records passed archive readback. The design settings ignore five DRC rules and four ERC rules. Read Review.json before further engineering review.

The live host, Linux, packaging, multilayer assembly output and physical fabrication remain unverified in this increment. No server restart or package replacement. (Package selection and linked board updates were delivered on 17 December 2026; see the latest increment at the top.)
