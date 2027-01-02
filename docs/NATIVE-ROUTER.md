# CircuitForge native Rust autorouter

## Run it

Open a placed, unrouted board. To repeat the test from the placed board, use the launcher with the path to an unrouted PCB. You can also choose Open project inside CircuitForge. Click **Autoroute…** above the board, or ask your agent to route it with `cf_draft.autoroute`. Inspect the copper and Design checks afterwards.

The in-process router requires no network, service, API key, Python, Java or Freerouting executable. The CircuitForge application still uses KiCad CLI for validation. The browser interface calls the same Rust draft operation as CLI and MCP. The root executable, old installers and registered MCP host are older builds.

Build and exercise the standalone routing engine from the checkout with Rust and Cargo. This example prints the routing report without launching KiCad or writing the board.

```powershell
cargo build --release --locked
$exe = "target\release\circuitforge.exe"
$board = "output/Smart-Environmental-Data-Logger-Placed/Smart-Environmental-Data-Logger.kicad_pcb"
cargo run --release --locked -p circuitforge-core --example route -- $board 5
```

For a checked draft use the CLI or pass the same object to `cf_draft`. Native routing is the default and only backend.

```powershell
$rev = (& $exe $board inspect | ConvertFrom-Json).revision
@{revision=$rev; autoroute=@{passes=5; timeout_s=120}} |
    ConvertTo-Json -Depth 4 | Set-Content -Encoding utf8NoBOM target/job.json
& $exe $board draft '@target/job.json'
```

The example above uses PowerShell 7. The optional `width_nm` selects track width in integer nanometres. The default is the project class width or 250000 nm. Passes range from 1 to 100 and the routing timeout from 1 to 600 seconds. The default is five passes with 120 seconds. KiCad checks run separately. Starter layout digest, placements and moves may be supplied. Explicit routes and schematic changes require separate drafts. New zones are applied after routing and refilled through KiCad.

## Four-layer logger trial

Route the Placed input with `cf_draft.autoroute`. Use four layers and ten passes. Enable a pair from U5.6 to U1.14 and U5.4 to U1.13 on In1.Cu with 0.25 mm gap and 0.05 mm maximum skew. Enable a 14 mm target for /CC1 with 0.05 mm tolerance. These settings exercise the solver. They are not electrical specifications.

Use the same checked draft from PowerShell 7 after setting `$exe`, `$board` and `$rev` above.

```powershell
$rules = Get-Content tests/logger-constraints.json -Raw | ConvertFrom-Json
@{revision=$rev; autoroute=@{passes=10; copper_layers=4; constraints=$rules}} |
    ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8NoBOM target/logger-job.json
& $exe $board draft '@target/logger-job.json'
$env:CIRCUITFORGE_TEST_LOGGER = '1'
python tests/autoroute.py $exe $board
python tests/logger_copper.py projects/Smart-Environmental-Data-Logger-Advanced/Smart-Environmental-Data-Logger.kicad_pcb output/Advanced-Router-Review/report.json
```

The native run finished after three passes with 355 front, 40 In1, 12 In2 and 84 back segments and 69 through vias. Independent measurement of the exported copper gave 57.882547 mm and 57.884019 mm, 0.001472 mm skew and 0.25 mm minimum inner-layer gap. CC1 measured 14.003048 mm. KiCad 10.0.8 found zero opens, zero schematic differences, zero DRC errors and zero ERC findings with four silkscreen warnings. The reports list five ignored DRC checks and four ignored ERC checks. Review the warnings and ignored checks before engineering use.

### Constraint scope

- Omitting `copper_layers` preserves the stack. Only implicit two-layer stacks with supported layer IDs can expand. Added layers are signal layers. No dielectric thicknesses, reference planes or controlled impedances are inferred.
- The form accepts one pair and one length. The API accepts arrays of disjoint nets in [the example format](../tests/logger-constraints.json). Pair endpoints must be unique front-accessible reference and pad names. The router joins two front escapes to a shared back or inner corridor with two through vias per leg. Straight spacing rounds up to the grid. Diagonal spacing, escapes and tuning windows can widen. Other branches, including the logger connector section, route independently.
- The pair matches the longer initial leg unless `target_nm` is supplied. Single-net length rules require exactly two pads. Length is planar copper from snapped access points, excluding barrels and package delay. A clear straight window must fit the beveled meander. Impossible constraints fail the draft. These measurements do not establish USB signal integrity.
- The standalone example accepts a rules JSON path after the pass count for boards already containing the selected copper layers.

## Incremental routing

Use `autoroute` on a partially wired board to close open connections. Existing axial and 45° tracks and uniform through vias on the 50 µm grid relative to the board origin (lower coordinate corner of the outline) stay fixed, except ordinary tracks that shut in a pin, see Saved tracks below. Each must belong to a named net with at least two pads. The router groups connected copper and prioritizes dangling tips. Use pair and length constraints only on nets with no prior copper. Existing lengths are not automatically inferred or enforced.

The report separates new copper from `preserved` counts. KiCad checks the combined board. Connectivity is approximated on grid centerlines, so inspect tracks ending away from pad centers and overlapping copper carefully. An already connected board with nothing to add returns a diagnostic.

```powershell
$routed = 'projects/Smart-Environmental-Data-Logger-Advanced/Smart-Environmental-Data-Logger.kicad_pcb'
python tests/logger_repair.py $exe $routed
python tests/logger_repair.py $exe $routed --keep-usb
```

Both workflows use disposable copies and verify preservation including UUIDs. The first breaks one CC1 segment and checks the repaired endpoints. The second keeps the USB tracks and vias and reroutes other nets with a CC1 length constraint.

The 19 December incremental checks used KiCad 10.0.8. The single break was closed with one segment and no vias. All 490 other tracks and 69 vias remained identical. The USB preservation run retained all 57 USB segments and seven USB vias and added 445 segments and 65 vias on three of the four available layers. Both outputs had zero opens, zero parity differences, zero DRC errors and the same four silkscreen warnings. Both measured the same USB length skew and CC1 length as the primary four-layer result. See the `repair-*` and `usb-*` reports in the review directory. The primary board remains the 491-segment version.

## Engine

- `core/src/board/router.rs` implements routing directly on KiCad geometry. `specctra::geometry::<false>` selects the shared geometry reader without DSN generation. The optional file interchange tools remain separate. There is no session-file input in the routing path.
- The 50 micrometre grid supports 2, 4, 6 or 8 copper layers. Obstacles account for pad layers, copper-to-edge limits, trace width, via diameter, clearance and polygon keepouts. Narrow rectangular pads reserve space for escape. A pad in a footprint keepout notch can use its exposed tip while its entire copper shape remains a clearance obstacle for other nets.
- A minimum spanning forest orders pin connections by eight-direction distance. Weighted A* joins disconnected trees using axial and diagonal steps, turn costs and through vias. Each new path can serve as a branch point. Incomplete passes are ripped up and rerouted with missed links promoted. The best partial result remains reviewable if the pass budget runs out.
- A layer change costs as much as a 7.5 mm detour. The cost falls when connections stay open. After the first complete pass more passes look for fewer vias, for up to an eighth of the time limit.
- On a complete solution the engine retries via-bearing nets one at a time while all other nets are fixed. Only cheaper complete replacements are kept. Collinear steps collapse into track segments. The report includes misses by pass, optimized nets and via counts. Solver estimates are distinct from KiCad's final `validation.unrouted`.
- The checked draft writes only into the transaction candidate. Existing stale-source, candidate-digest and validation checks apply. Remaining open connections block autoroute export. Use the reviewed digest to commit a sibling copy.

## Limits

This is an original Rust routing engine for the CircuitForge workflow. It does not reproduce all upstream Freerouting features. Footprints can be on either side and at any angle. Board edges drawn inside footprints, such as a USB cutout, count as outline. An open outline is reported with its position. New blind or buried vias and curved tracks are unsupported. The grid is bounded to 20 million layer positions and 2048 lands. Search is heuristic and bounded. Very tight escapes or large boards can fail. Custom polygon pads use conservative bounds. Independent physical and electrical review remains necessary.

## Verification

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --release --locked -- -D warnings
cargo test --workspace --release --locked -- --include-ignored
$env:CIRCUITFORGE_TEST_AUTOROUTE = '1'
python tests/agent.py $exe
python tests/led.py $exe
python tests/autoroute.py $exe $board
```

The Python commands are integration tests only. They exercise the compiled application over MCP or in a browser.

## Historical two-layer environmental logger result, Windows, 19 December 2026

The input is a fresh copy of the 35-footprint unrouted candidate in transaction `a8d4ba3c12fcf1d941e9e6516dc402945cd3d4b0068ea52cbb998bd8f3739adc`. No previous routed copper, DSN, SES or routing script is used. The final checked run set the old router variables to an absent executable and an unreachable endpoint. The standalone core, CLI draft and Chrome review reported the same counts. Two independent drafts produced identical ordered coordinates, widths, net assignments and via sites.

The native engine routed 117 open connections in five passes. It improved seven nets during cleanup, reducing 75 vias to 70. The checked run took 4.272 seconds for routing and produced 480 segments at 0.25 mm. KiCad 10.0.8 found zero open connections, zero DRC errors, zero schematic parity differences and zero ERC findings under the project settings. Two silkscreen edge warnings involve J1. The C3 reference overlaps C2 silkscreen and solder mask. The reports list five ignored DRC checks and four ignored ERC checks. KiCad printed registry permission warnings during sandboxed runs.

The earlier service trial used 434 segments and 61 vias. These are separate designs with different routing geometry. Inspect return paths, power and switching currents, thermal performance, USB differential routing, component ratings and fabrication constraints before use. This test demonstrates connectivity and the configured design checks only.

The project archive includes a placed input, a routed output and review evidence. Open the project in the Native folder to inspect the result. Use the Placed folder for a fresh routing experiment. Source-control and machine-specific MCP settings, editor state and lock files are excluded.


## Routing suite: net classes, outlines, off-grid copper, shove and planes (19 December 2026)

Build the release. Reproduce everything with:

```powershell
cargo build --release --locked
python tests/logger_suite.py "target\release\circuitforge.exe"
```

The suite rebuilds `output/Routing-Suite/Logger-Input` from the placed logger (`tests/logger_suite_input.py`), then runs three checked drafts and commits each clean result: `Logger-Routed`, `Logger-OffGrid-Routed` and `Logger-Shove-Routed`. Review JSON is in `output/Routing-Suite/review`.

- **Net classes** (`router/classes.rs`). Classes, `netclass_patterns` (`*`/`?` wildcards) and `netclass_assignments` come from the `.kicad_pro`; missing fields inherit Default. Each distinct width/clearance/via profile gets its own occupancy plane, stamped with the exact pairwise clearance `(wA+wB)/2 + max(cA,cB)`, so wide or high-clearance nets are exact even at 0.5 mm-pitch pins. Tracks use the class width, and vias use the class diameter and drill (`Copper::via_sizes`). Boards are limited to 16 M cells × profiles. `width_nm` overrides the Default class only.
- **Arbitrary outlines** (`board/outline.rs`). Edge.Cuts lines, arcs, rectangles, circles, polygons (with arcs) and Bezier curves are chained into closed loops. The largest loop is the board; the others must be non-nested cutouts. Curves are tessellated within 1 µm, and that 1 µm is added to the edge clearance.
- **Off-grid copper** (`router/existing.rs`). Tracks at any angle and position, `arc` tracks, vias of any size and position (including blind and buried spans) and copper graphics are kept verbatim. They are stamped as exact capsules and connected geometrically, as KiCad connects anchors. New copper attaches at dangling ends; an off-grid end gets a short final segment to the exact point. Copper on nets with fewer than two pads, and unconnected copper graphics, are obstacles for every net. Via padstacks remain unsupported.
- **Power planes** (`router/planes.rs`). `constraints.planes:[{net,layer,region?}]` or `auto_planes:true` (ground first, then the supply with the most pads; 2 inner layers give 2 planes, 4 give 2, 6 give 3; pair trunk layers are skipped). The plane layer is reserved for its net(s), and the net is not track-routed. Each pad off the plane layer gets a fanout stub plus through via; fanouts are jobs in the rip-up passes, so a starving link can push them aside. A full-board zone (or the region, for splits; split regions need distinct priorities and every net needs a region) is added and refilled by KiCad. Existing inner-layer pours are always adopted as planes, so incremental and shove runs never track-route GND or the supply there.
- **Rescue** (`router/rescue.rs`). When whole passes stop getting better, a blocked link may cross tracks of other nets at a price. Those are taken up and routed again. Places where that happened become dearer, so two nets do not push each other out for ever (negotiated congestion). Up to six price sets run side by side on half of the processor threads and share their best state. Pads, edges, fixed copper, plane fanouts and constrained nets are never crossed. `validation.autoroute.rescue` reports open links before and after.
- **Saved tracks** (`router/again.rs`). Saved copper is fixed at first. When connections stay open, saved tracks of normal width are taken up and routed again, first near the open links, then all of them. The result only counts when fewer connections stay open, and `validation.autoroute.taken_up` names the nets. Wider tracks, arcs, locked and grouped copper and single vias stay. Lock a track in KiCad to keep it.
- **Progress and stop** (`router/watch.rs`). One state for the whole program holds the step, the open connections and the wish to stop. A stop works like a time limit that is over. `src/project/autoroute.rs` then drops the result. Test: `core/tests/stop.rs`, `tests/autoroute_ui.py`.
- **Cut pours** (`router/stitch.rs`). Not part of a routing run. Every check looks at KiCad's fill regions: regions, pads, tracks and vias of one net that touch form a group. From the smallest group the search takes the cheapest way to the nearest other one, mostly a via where two pieces lie over each other. The net's own track width is tried first, then the narrowest one the board allows, never below 0.2 mm. The result is the ready fix of a `split_pour` advisory. It costs about 0.06 s on a whole pour and 0.6 s on one in 16 pieces.
- **Interactive shove** (`router/shove.rs`). `autoroute.shove:{route:{net,layer,width_nm,points,vias?},rounds?}`, or the **Shove** checkbox beside the track width in the editor. The drawn track is committed as fixed copper. Other-net tracks and vias that violate clearance with it are ripped, and their nets are rerouted from the cut ends by the incremental router. If that leaves opens, copper within 0.6 mm × round is ripped too (up to 4 rounds). A track through a foreign pad or over the board edge is refused.

### Logger results (KiCad 10.0.8)

| Stage | Result |
| --- | --- |
| Full: 4 layers, 3 classes (Default 0.25/0.15, Power 0.3/0.15 with 0.6/0.3 vias, Analog 0.25/0.20), rounded outline with chamfered notch and two Ø3.2 mm cutouts, auto planes, USB pair on B.Cu, CC1 tuned | 350 segments, 87 vias, 0 unrouted, 0 new DRC errors. GND plane on In1 (38 fanouts + 31 direct pads) and +3V3 on In2 (20 fanouts), each filled as one region with no islands. USB skew 0.001472 mm, CC1 14.003048 mm |
| Off-grid: /I2C_SCL replaced by a 30° off-grid segment, an arc and an off-grid stub, then incremental route | All 340 segments, 85 vias and the 3 hand-drawn items kept verbatim. 11 segments and 2 vias added. Planes adopted, no new zones or fanouts. 0 unrouted, 0 new errors |
| Shove: /SD_CS drawn straight from U1.18 to J2.2 through routed copper | 2 /SD_MOSI segments ripped in round 0 and rerouted with 7 segments and 3 vias. 0 unrouted, 0 new errors |

All stages keep the same four existing silkscreen warnings (J1 edge, C3/C2). The planes and classes are test settings chosen to exercise the router, not an electrical review: check plane return paths, the split between supply and ground, current capacity of the 0.3 mm power class, and impedance. The editor run of the same shove reported identical results in the Design checks tab.

Where the neighbours of a pad leave no room for the class width, a short narrower piece leads straight out of the pad (`narrowed_at_pads`), never below the board minimum. A pad without any legal access is reported as missed, and the rest is routed.

Measured on 26 December 2026: Tiny Tapeout (309 footprints, 5 net classes) needs about 25 million grid cells, 3 to 7 s in the router and 720 MB of memory. The limit is therefore 32 million cells over all net class profiles (it was 16 million).

Remaining limits: no push-and-shove of individual segments without rerouting; no curved new copper; via padstacks are unsupported; and the grid stays at 50 µm.
