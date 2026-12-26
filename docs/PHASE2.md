# CircuitForge 0.3.0 | Agent workflow and validation

## Electrical and manufacturing checks in the quality build

Use `target/release/circuitforge.exe` for the current API. Use `cf_inspect` with `{"query":"validation"}` to run saved-board DRC and electrical review without editing the source. Draft and manufacturing responses also include these checks.

- Read `validation.advisories`. Locations are absolute board `xy_nm`. Signal track centerlines and tessellated arcs are checked against filled, adjacent ground and supply zones. The first uncovered or split location per signal and layer pair is reported. Missing adjacent planes are called out once per signal layer. Nearby small pours, clearances and via voids can produce warnings. This check does not model return currents.
- A capacitor from a recognized supply to ground more than 5 mm from its nearest recognized IC supply pin is a bypass candidate. Distance is pad center to pad center. The crystal check compares ground nets on Y/X devices and capacitors sharing their signal nets. Power checks recognize conventional net and reference names, pad types, power outputs and battery positives. External supplies, unusual names, intentional bulk capacitors and separate ground domains require judgement.
- CircuitForge starter placement and sync require courtyard geometry. The project sets missing, malformed and overlapping courtyards to error. Earlier generated boards with matching deterministic footprint IDs receive equivalent scratch checks. Isolated fill blocks publication unless the specific zone explicitly uses `"islands":"keep"`. Other DRC errors still block. Inspect `validation.zones.blocked` and warnings. The raw KiCad reports stay intact. Identical warning records appear once in the review.
- A draft symbol can include `"Manufacturer":"Example","MPN":"TEST-C1","Voltage":"16V","Tolerance":"5%","Dielectric":"X7R"` directly or in `properties`. Supply each key once. Manufacturing derives `validation.bom_warnings` from the exported assembly BOM, including missing MPNs and capacitor voltage ratings. No part search or rating verification is performed.

Stage a profile alone with `{"revision":"<saved revision>","fab_profile":"generic_2layer"}` or include it with the layout or routing draft. Apply separately from sync. Review `validation.fab_profile` and the effective board rules. Reopen the committed output before manufacturing.

| Profile | Copper | Track / gap mm | Through drill mm | Via ring / diameter mm | Mask web mm | Finish |
|---|---:|---:|---:|---:|---:|---|
| generic_2layer | 2 | 0.20 / 0.20 | 0.30 | 0.15 / 0.60 | 0.10 | Lead-free HASL |
| generic_4layer | 4 | 0.15 / 0.15 | 0.30 | 0.15 / 0.60 | 0.10 | ENIG |
| generic_6layer | 6 | 0.15 / 0.15 | 0.30 | 0.15 / 0.60 | 0.10 | ENIG |
| generic_8layer | 8 | 0.15 / 0.15 | 0.30 | 0.15 / 0.60 | 0.10 | ENIG |

Your own profiles come from a file, see [WORKSPACE.md](WORKSPACE.md#large-boards-and-your-own-fabrication-rules).

These are proposed minimums, independent of any vendor. The candidate .kicad_pro stores native rule minimums and CircuitForge profile and finish metadata. Existing higher values win, including the Blank template's 0.20 mm gap. The job preserves KiCad's measured DesignRules, sets GeneralSpecs.Finish and records effective constraints in the CircuitForgeFabricationProfile extension. Conflicting explicit finishes and layer mismatches block the ZIP. Other software may discard custom fields. Confirm with the fabricator. No profile is selected implicitly. ERC and DRC alone do not establish electrical correctness or manufacturability.

## MCP changes in the 20 December source build

Use `target/release/circuitforge.exe`. Earlier packaged builds and host configurations are unchanged.

- Each commit creates `<original>.cf-export-<16 hex digits>` beside the original. Undo adds `-undo`. The response includes `receipt.parent`, `receipt.transaction` and `receipt.digest` for the exported tree. The transaction directory retains the hashed ticket and commit or undo marker. Retain the store for forward navigation and manufacturing checks. Older nested chains remain readable. Follow can view earlier versions without granting reverse navigation to `cf_open`.
- Batch one to 32 queries with `{"query":"library","source":"kicad","ids":["Device:C","Device:R"]}` or `{"query":"library","filters":["LED","Header"]}`. Read `results` in request order and check each page for errors. Compact symbols include lib, pin_count, footprint and verified_packages. Up to three installed numbering matches are sampled on resolved symbols. Broad index hits can have no sample. Use item packages to enumerate matches. Pin numbering alone cannot establish electrical or mechanical suitability.
- An optional `placements[].edge` accepts left, right, top or bottom. Specify the exact grid position and rotation. An unmarked courtyard must reach the named side. Marked footprints must align the marker, including after rotation. Inspect `edges[].overhang_nm` and `validation.edges`. Other sides, overlap checks and commit gates still apply.
- Invalid draft or layout structures return a field, expected shape and example. Wire the reported unconnected pins or explicitly mark intentionally unused pins with no_connect. For engineering values provide text such as `"100nF"` or numeric `value_si` and matching unit.

16 December 2026. The Phase 2 exit workflow passed on Windows and Linux for supported saved-project moves. Phase 3 has started. Open CircuitForge.exe for the [graphical PCB workspace](WORKSPACE.md) or run CircuitForge.exe --console for the earlier text interface.

Keep each board inside its own project folder. CircuitForge snapshots the entire directory including local libraries, schematics and rule files. It skips .git, lock files, backup directories and KiCad local preferences. Links and Windows reparse points are rejected. Transactions, copies and reports remain under .circuitforge next to the project. Abort marks a preview unusable and retains evidence. Keep this directory private. External references are not packaged. Use self-contained projects.

## What actually runs

* Rust owns parsing, querying, the move operation, file hashes, validation comparison, locks, receipts and checkpoint export. The workspace, console, CLI and local MCP process use the same code. The binary requires no Python server.
* KiCad 10.0.8 or a later 10.0 version provides DRC, ERC and resolved netlists through kicad-cli. The program checks the per-user and Program Files installation directories, then PATH. Set CIRCUITFORGE_KICAD to an absolute CLI path for another installation of this release.
* The original IPC proposal migrated board syntax even on a no-op save. The move operation patches coordinate tokens in a saved copy. The workspace also stages new tracks and edits to schematic symbols and wires. It supports board revisions 20241229 and 20260206, one unlocked, ungrouped front footprint per agent preview and up to 128 per GUI draft. Footprints defining board edges are protected. Unknown syntax may be rejected by KiCad. The preview tool accepts optional turns from 0 through 3 for counterclockwise quarter turns. Track dragging and unsaved KiCad editor state are unsupported. Never assume a saved copy includes another engineer's unsaved edits.
* Inspection exposes UUIDs, placement, named pad nets, layers, straight and arc edge bounding boxes, track/via counts, project rules and a top-level schematic file inventory with symbols. Net labels describe intended membership. KiCad resolves hierarchical schematic connectivity and checks the saved schematic on request. Copper island reconstruction, general outline handling and schematic parity are pending.
* DRC runs on isolated baseline and candidate directories with matching basenames and project rules. Errors match as complete JSON records with multiplicity. The order of two identified participants is normalized for clearance, shorts and unconnected items. New, changed or ambiguous errors block. This can reject equivalent endpoints or an improved error. A worsening indistinguishable in KiCad's reported precision cannot be diagnosed. Warnings and exclusions are counted. See before.json and after.json for raw findings. A pass does not establish electrical or manufacturing readiness.
* The project revision includes in-folder dependencies. Validation records the release and ignored checks. Global libraries and environment are outside this digest. Re-preview after environment changes. A commit checks saved source and staged bytes, then promotes a fresh directory. Replaying the same transaction checks the destination hash. Undo exports another separate snapshot. A recovered intent with mismatched contents fails. Keep the original available for revision checks.

The current development build has a separate executable and eight MCP tools. The evidence in the original 0.3.0 sections predates this expansion. See the development notes at the end for the checked LED example.

## Agent setup

Use the following local stdio settings, replacing both paths for another checkout. The example uses the separate development executable. The project is bound when the server starts. Only attach trusted clients. The host controls approval of publication. This build uses the 2025-11-25 initialization flow. Codex app-server discovery and tool calls passed. Other hosts and protocol versions remain unverified.

~~~toml
[mcp_servers.circuitforge]
command = 'C:\path\to\circuitforge\target\release\circuitforge.exe'
args = ['C:\path\to\circuitforge\samples\Probe\Probe.kicad_pcb', 'mcp']
~~~

CLI arguments are board path, command, then a JSON object or @filename. Use PowerShell 7 or an argument array. Exit 3 denotes a blocked preview, 2 denotes other failures. CLI errors go to stderr. CLI inspect also accepts the full query.

~~~powershell
$board = 'samples\Probe\Probe.kicad_pcb'
$read = .\target\release\circuitforge.exe $board inspect '{"query":"footprints","filter":"TP3"}' | ConvertFrom-Json
$request = @{revision=$read.revision; id=$read.items[0].id; x_nm=30000000; y_nm=28000000} | ConvertTo-Json -Compress
$preview = .\target\release\circuitforge.exe $board preview $request | ConvertFrom-Json
$preview.validation
~~~

| MCP tool | CLI | Input |
|---|---|---|
| cf_inspect | inspect | query is summary, footprints, nets, rules, schematics, sheet, library, board, connectivity, validation or erc. sheet returns one schematic (filter = file name, default root) with absolute pin xy_nm, wires and junction UUIDs. library defaults to summaries. Request full:true for pin details on exact matches. board returns footprints with absolute pad xy_nm and nets, tracks and vias. Connectivity returns up to 15 resolved nets per page, filtered by exact net or reference. ERC returns up to 50 findings per page. Follow next as offset. Use filter for exact reference, UUID or pad net. Use offset for the next 25 footprints. Verify revision across pages. |
| cf_preview | preview | revision, id, x_nm, y_nm and optional turns, flip and tracks (`follow` or `keep`). Returns a fresh transaction, candidate digest and findings. |
| cf_validate | validate | transaction. Checks revision and staged hash and returns stored evidence. Request a fresh preview to rerun DRC. |
| cf_transaction | transaction | transaction and action. Choose status, abort, commit or undo. Supply the reviewed digest for commit and undo. |
| cf_draft | draft | revision plus any of sheets, moves, routes and layout. Optional placements require layout. One checked transaction for schematic edits (place, revalue, move, rotate, wire, junctions, remove), footprint moves, new tracks, optional through vias, named-net copper zones and starter layout. Zones carry an outline, clearance and optional thermal, island and priority settings. KiCad refills them on the candidate and validation.zones reports the fill. Each routes[].vias entry uses a zero-based interior point, size_nm and drill_nm, and `to` for an inner layer. Tracks follow moved footprints unless a move says `"tracks":"keep"`. `"flip":true` puts a footprint on the other side. A new layout can be committed before it is routed (`validation.routing` is `not routed`). `blocked_by` says why a draft is refused, and `amend` corrects it: `{"transaction":"<blocked draft>","drop":{"routes":[2]}}` plus the changed items. Inspect validation.transitions and validation.route_feedback. MCP adds a board diagram to supported PCB drafts. Integer nanometres. Runs DRC, and ERC when sheets change. |
| cf_layout | layout | revision and optional placements. The source build groups connected parts on an empty board (up to 200). `spread:true` separates overlapping parts. Pass `currents_a` to get a track width for each power net in `power_nets`. Repeat placements alongside layout (the returned digest) and routes in cf_draft. MCP also returns a placement diagram. See WORKSPACE.md, tests/placement.py and tests/vias.py. |
| cf_manufacture | manufacture | revision of the saved project. If it returns `needs_acceptance`, show the findings to the user and call again with `accept` naming those kinds. `outputs` adds `pdf`, `step`, `ipc2581` and `odb`. Creates a separate local ZIP after new DRC, parity and ERC checks. Returns the file list, digest and evidence. |
| cf_open | (MCP only) | path to an export of the bound project, such as a commit or undo output. Rebinds the server so the agent can continue from it. Other projects are refused. |

### Pictures and final review

`cf_inspect {"query":"image"}` returns a PNG of the saved board with copper at its real size. `filter` zooms in on a part, UUID or net, `region_nm` on [x0, y0, x1, y1], and `layer` shows one copper layer. The CLI returns the same data without the picture.

After a routed commit, `cf_transaction` answers with `next_step`, and the agent runs:

~~~json
{"query":"review","currents_a":{"VCC":1.5,"GND":1.5},"power_w":{"U1":0.6},"temp_rise_c":10}
~~~

- The loads are kept in `.circuitforge` beside the project and used by every later draft check, Design checks and manufacturing. 0 means negligible. Nets and parts without a stated load are listed under `loads.unknown` and never guessed. A part's `Current` property is a rating, so it is only shown there.
- `narrow_track` lists each track below the IPC-2221 width and a ready `fix.copper` edit for `cf_draft`. Every track of a net counts as carrying the full current, so branches can be reported although they carry less. Tracks fully under a pour of their net are skipped.
- `few_vias` compares the current with the vias of one layer change. On a net with a pour, all vias of the net are added up.
- `hot_part` compares connected copper within 25 mm of the part with the area needed in still air for 40 °C of board warming. `thermal_vias` reports main copper on another layer that is reached by too few vias. `over_rating` compares heat with the `Power` property.
- `status` is `fix`, `clear` or `stop`. It becomes `stop` after three changed boards. A pause of an hour or `restart:true` starts again. Pictures come back for the whole board, the back copper and up to three marked spots.

These are estimates. They do not model airflow, enclosures, pulsed loads, neighbouring hot parts or chip temperature. The loop is advisory: `cf_manufacture` only reports a missing review in `final_review`. Teardrops and edits to existing pours are not available. Run `python tests/final_review.py <exe>`.

The agent workflow is inspect → draft → read validation → commit → open the output → continue. python tests/agent.py builds the voltage divider from the empty Blank project through MCP alone: placement and wiring, an ERC-blocked mid-wire branch, a refused unsafe junction, layout, a DRC-blocked partial route, a fully routed commit and the export chain.

## Verified on 16 December 2026

- Windows GNU release, KiCad 10.0.8. Linux release on Ubuntu 24.04 under WSL, KiCad 10.0.9. The Windows package includes Rust dependency notices and the unmodified Tiny Tapeout demo subset with its upstream license. No KiCad binary, IPC bindings or hosted model are bundled. Project licensing remains open.
- The coding agent inspected Probe from each CLI and chose TP3 by UUID. It requested a move from (20,28) to (30,28) mm, read the validation evidence, committed the reviewed digest, compared board bytes and independently reopened each export with KiCad DRC. The only board change was the X coordinate. No violations or unconnected items were returned. Both candidate project hashes were f97b664dbd89398d256228c780d0103f5265be4a5c3dc9d675d2a6da7d07ccce. See tests/evidence for the selected tool inputs and outcomes.
- TP1 moved to (20,23) caused a missing connection. Both platforms blocked publication. The tests cover stale rules, altered staging, an existing output directory, recovery from a missing receipt, retry, undo, malformed MCP requests and abort. Replaying a simulated missing receipt covers a specific interruption window. Hardware power loss and unsaved editor concurrency remain unverified.
- Windows Codex app-server discovered four tools and completed inspect, preview, validate and commit through MCP. This separate compatibility check uses scripted calls to a real host, without a second model invocation.
- The editor loaded Tiny Tapeout with 309 footprints, 2,143 tracks and 405 vias. The C21 move from (150.5,60) to (155.5,60) produced a short, a courtyard conflict, a solder mask issue and a missing connection. Changing reported endpoints can add uncertain findings across runs. The sample has external library gaps and font substitutions.
- Linux publication requires atomic no-replace rename support. Export on a Windows-mounted WSL directory failed safely. Native Linux storage passed. On Windows use normal drive paths with external KiCad tools. A literal extended-length path can interfere with local library discovery.
- GUI testing covers a real drag, undo/redo, single and multiple moves, validation, export and reopen, net and layer selection, schematic checks and rejection of an agent proposal. Phase 3 still needs full drawing fidelity, live history across clients, incremental sheet-to-board synchronization, interactive routing around obstacles and broader platform testing.

## Phase 3 preview

The graphical assistant and manual editor share draft state and the Rust project transaction path. Eight tools are available in the development server, including checked manufacturing output. The packaged server still exposes seven. For draft ERC, the validator requires unchanged sheet UUID paths and compares each error record within its sheet, including multiplicity. The combined decision requires both DRC and ERC to allow publication. The earlier cross-platform evidence above tests the original placement workflow.

See [WORKSPACE.md](WORKSPACE.md) for model setup, privacy and limits. Sheet edits accept optional junctions. Each must join three or more wire ends in the result with no wire passing through it. Removals accept junction UUIDs only once a junction joins fewer than three wire ends and no wire passes through it. The editor splits a wire where a branch ends on its interior, never joins a crossing and drops junctions orphaned by a deletion. Run python tests/studio.py on Windows for the two-sheet viewer, library placement, wire drawing, tee split and crossing, provider fixture with rollback, real ERC, exported divider connectivity, generated through-hole layout, routing and board rotation. It runs a local HTTP fixture without a live language model.

## Reproduce

Use the separate target directory and commands in CIRCUITFORGE-HANDOFF.md. Desktop tests require Playwright and Chrome. The optional host test requires Codex. Use native Linux storage for tests/linux.sh. Ask before replacing the executable or ZIPs.

On this machine CircuitForgeLab is a registered WSL distribution. Its active disk lives in .lab/linux/ext4.vhdx. Do not delete or relocate .lab as a build cache. It is excluded from the archives.

## Development build | 1. Pin functions

16 December 2026, separate target/cf-check build. cf_inspect library with full:true returns name and function at each angle. LED and diode use 1 K, 2 A. Battery and polarized capacitor use 1 +, 2 -. Draft sheet validation, saved ERC and connectivity report advisory polarity warnings from KiCad nets. The check traces battery rails directly and through built-in resistors and fuses, skips ambiguous paths and cannot establish voltage or intent. Baseline cargo test --workspace --release --locked passed 11 tests and python tests/agent.py passed with CIRCUITFORGE_KICAD set. After changes the same Cargo command passed 12 tests and cargo build --release --locked passed. Root exe and archives unchanged.

## Development build | 2. Standard footprints

Each of the 15 symbols exposes a default footprint and pin_to_pad. New schematic instances carry that assignment. Layout imports the local KiCad 10 .kicad_mod, binds numbered pads to UUID-matched symbols and preserves geometry and model references. KICAD10_FOOTPRINT_DIR overrides discovery. Missing or ambiguous mappings fail. This earlier build was Blank-only with a 12-part limit. Current source supports 40 on Blank. Verify package dimensions and ratings separately. Windows cargo test --workspace --release --locked -- --include-ignored passed 13 tests including all packages. python tests/agent.py and python tests/led.py with the separate executable passed. The latter aborted a reversed LED, then committed BT1+ to R1 (330) to D1 A and D1 K to BT1-. KiCad 10.0.8 reported zero DRC errors and unrouted 0. Independent pcb drc --schematic-parity found no parity issues. Five DRC rules were ignored by the project.

## Development build | 3. Saved PCB in 3D

3D requests a private, revision-checked GLB from a snapshot via kicad-cli pcb export glb. Set CIRCUITFORGE_THREE_DIR to the installed three.js package directory (tested 0.180.0), or use node_modules/three beside the executable. No vendor code bundled. GLB export and three.js load only on demand. python tests/viewer.py <exe> <LED board> passed in headless Chrome, including access checks, orbit, zoom, reset and 2D return. The LED GLB contained BT1, D1 and R1. cargo clippy --workspace --all-targets --release --locked -- -D warnings passed. Missing models and unsaved edits can be absent.

## Development build | 4. Manufacturing output

Reopen a committed export, then choose Manufacturing ZIP or use cf_manufacture with revision. The CLI command is manufacture. The gate matches the ticket hash, receipt and saved digest, refuses existing DRC errors and unrouted connections and runs fresh DRC with schematic parity and ERC on an isolated snapshot. A sibling ZIP contains Gerbers, Excellon drills, BOM, positions in mm, and review evidence. An initial plot skipped disabled layers in Blank. Generated layouts now enable both masks, silkscreens and paste layers. Missing requested files block output. Windows cargo test --workspace --release --locked -- --include-ignored passed 14 tests and release Clippy passed. python tests/led.py, tests/viewer.py --manufacture and tests/manufacturing.py with the isolated executable passed, including ZIP CRC and CSV checks, stale digest, missing receipt, unchanged track-width error and unconnected cases. No physical fabrication or vendor review.

## Development build | 5. Test harness

The eight-tool tests/mcp.py takes an explicit binary. tests/agent.py reopens both output folders and board paths, checks the revision after each and asserts unrouted is 1 for partial routing, 0 for the finished board and null for ERC. tests/led.py now verifies cf_manufacture output and stale digest rejection. tests/export.py accepts the binary as well. All 14 Rust tests including installed libraries, release Clippy, formatting, targeted Ruff checks and eight Python workflows passed on Windows. The last section of CIRCUITFORGE-HANDOFF.md records exact commands, output paths and limitations. Alternate package selection was later delivered (see Package selection below). Existing hosts and packages remain on the earlier preview.

## Component draft inputs (source build)

Supply exactly one value representation per symbol. A capacitor may use `"value":"0.1uF"` or `"value_si":1e-7,"unit":"F"`. SI input takes base units only. Use ohm, F, H, Hz, V or A as appropriate. Text also accepts engineering prefixes and resistor shorthand such as 4k7 or R47. Non-numeric parts such as connectors require a nonempty name. Invalid values return reference-specific errors before KiCad checks.

Example symbol for a root sheet in cf_draft

```json
{"id":null,"reference":"C1","lib":"CircuitForge:Capacitor","xy":[101600000,76200000],"angle":0,"value":"100nF","properties":{"Voltage":"16V","Tolerance":"10%","Dielectric":"X7R","Temperature":"-40..85","Manufacturer":"Example","MPN":"TEST-100N","Datasheet":"https://example.com/spec"}}
```

Power and Current are also accepted as strings with units. Keys are case sensitive. Unspecified fields are preserved. These example identifiers are illustrative. Use verified manufacturer ratings for actual designs. Connectivity inspection includes properties from the saved KiCad netlist. Revision, digest, ERC, DRC and manufacturing checks still apply.

## KiCad 10 catalog in the development MCP server

Use `target/release/circuitforge.exe` with the board path and `mcp`. The installed host configuration is unchanged. Examples of cf_inspect arguments follow.

```json
{"query":"library","source":"kicad","filter":"amplifier","offset":0}
{"query":"library","source":"kicad","kind":"capacitance","pin_count":2}
{"query":"library","source":"kicad","symbol":"Amplifier_Operational:LM358","full":true}
{"query":"library","source":"project","filter":"LM358"}
{"query":"library","source":"kicad","item":"footprint","filter":"Capacitor_SMD:C_0402"}
```

Default source is builtin. Follow next as offset until null. Use full:true with an exact lib ID or a single match for KiCad pin data. For each angle, add offset_nm to the intended position. Keep pins with unit zero or the requested symbol_unit. The pin electrical_type and alternate functions come from the definition. Pin count covers all units. Each KiCad default footprint and ki_fp_filters string is advisory. No package map is implied. Project results are for inspection.

Within cf_draft sheets[].symbols, specify one entry per unit. Use the same reference, library ID and value for units of one physical component. The field unit remains the SI dimension used with value_si. Use symbol_unit for the 1-based gate or supply unit. Use alternates to map pin numbers to exact names from the symbol. Example of one unit follows.

```json
{"lib":"Amplifier_Operational:LM358","reference":"U1","symbol_unit":2,"value":"LM358","angle":0,"xy":[101600000,76200000]}
```

Power symbols require their library value and a unique reference, for example power:GND, GND and #PWR1. KiCad resolves their global nets. Missing definitions, incompatible cached definitions, duplicate units and invalid alternate choices reject staging. The draft embeds the flattened definition including inherited properties. ERC, digest, DRC and commit rules remain in effect. cf_layout accepts single-unit symbols with verified footprints.

## Schematic wiring (source build)

cf_draft sheets accept `paths` ([[[x,y],...]], nm) and `connect` ([{"from":"R1.2","to":"D1.A","via":[[x,y]]}]). Pins resolve by number, then by name, after the draft's own symbols are placed. Each leg runs horizontally, then vertically. core/src/board/wiring.rs splits a saved or new wire wherever a new end lands on its interior, adds a junction where three or more wire ends meet at a new end, keeps crossings apart and refuses collinear overlaps. The workspace uses the same planner for drawn wires and sends every new segment as a path, so staging is authoritative. A new path or connect segment that passes over any pin is refused with the pin named; end it on the pin or add via points. Raw wires are not checked, and connect does not route around symbol bodies. Verified 17 December 2026 by Rust unit and regression tests and tests/wiring.py, which checks KiCad's resulting nets.

## Package selection

Query cf_inspect with `{"query":"library","item":"packages","source":"kicad","symbol":"Device:C","filter":"0402"}`. Use the exact ID of a returned package in the symbol's footprint field in cf_draft. Use source project for saved embedded definitions. Follow next for subsequent pages. Each result includes pin_to_pad, body_mm (estimated from front fabrication graphics), and pitch_mm (nearest pad centers). These are geometric hints. A number match alone cannot establish component identity or function. Explicit selections are checked again in the draft. cf_layout checks the installed modules again and uses the selected assignments. Unassigned symbols, duplicate pads and missing pins fail closed.

## Update an existing linked board

Use cf_draft with sync_pcb set to true, revision and the desired sheets. To change an existing symbol send its UUID, lib, reference, value, xy and angle and the changed properties or footprint. Supply explicit unit and pin-function options only for new placements. Several symbol edits in the same sheet share a single transaction. Do not combine sync_pcb with layout, moves, routes or zones.

Read validation.pcb_diff for add/change/remove entries with symbol_id, reference and before/after data. Check validation.unrouted, new_or_uncertain and erc, then use the existing digest-bound cf_transaction flow. This mode includes schematic parity in the DRC comparison. A component removal requires the original UUID in sheets[].remove in the same draft. See WORKSPACE.md for scope and placement constraints. The normal sheet-only path remains available.

Verification, 17 December 2026: the final parts build (target/release/circuitforge.exe) passed tests/sync.py and tests/sync_ui.py, and a rerun of the nine earlier workflows (mcp, agent, placement, vias, zones, led, follow, studio, workspace) on the same build passed with KiCad 10.0.8 on Windows. Live model, Linux, packaging and installer remain untested for this increment.

## Agent update | 19 December 2026

In current source, a `cf_draft` sheet can include `"labels":[{"pin":"U1.4","text":"SDA"}]` and `"no_connect":["U1.5"]`. Resolve pins on the edited sheet. Place matching local labels on pins to join a net within that sheet. Flag only intentionally unused pins. The starter layout checks single-pin nets against those flags. Package inspection reports `pads_per_pin` for repeated lands and `ignored_pads` for skipped mechanical or aperture pads.

Use `"autoroute":{"passes":3}` in a separate PCB draft on supported unrouted or partially routed boards. See `validation.autoroute.preserved` for fixed tracks and through vias. The [native Rust router](NATIVE-ROUTER.md) uses no external router. Five passes are the default. For the placed logger set `copper_layers` to 4 and `passes` to 10, and load [these constraints](../tests/logger-constraints.json) into `autoroute.constraints`. Review `validation.autoroute`, `validation.unrouted` and KiCad findings before committing.
