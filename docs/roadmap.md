# Development backlog and verification

## Next steps prompt, 20 December 2026

Phase 1 source work covers bounded export names, transaction ancestry, connector overhang, actionable input errors and compact batched library inspection. The repeatable Windows exercises are `tests/export_chain.py`, `tests/reliability.py` and `tests/reference_board.py`. Phase 2 adds located electrical advisories, isolated copper gates, courtyard enforcement, BOM warnings and two generic fabrication profiles. See tests/quality.py, tests/quality_ui.py and tests/zones.py. Phase 3 awaits approval. Begin the licence work and reproduce viewer problems side by side with KiCad before selecting the native rendering approach. Phase 4 remains a design note only.

See [Phase 2 status](PHASE2.md) for the Windows and Linux workflow and remaining work. The items below describe the original acceptance targets.

Order reflects dependencies. P0 resolves evidence gaps before major implementation. P1 delivers the first agent workflow. P2 extends coverage. The table preserves the original targets. P1.1 through P1.4 passed the saved-project workflow. Further coverage and release hardening are tracked below.

| ID | Depends on | Outcome and acceptance check |
|---|---|---|
| P0.1 | Phase 1 sources | Review generated binding provenance and distribution choices. Record a license decision and dependency inventory for the exact package set. Keep unapproved redistribution out of builds. |
| P0.2 | Experiment fixtures | Add a clean populated board with an unlocked, safely movable item and a complete project including custom rules. Prove a no-op round trip preserves all expected files, IDs, nets, constraints and geometry. Check font and library substitutions. |
| P0.3 | P0.2 | Establish reliable baseline comparison. Repeat on different CPU counts. Test unchanged findings, swapped endpoints, a new error replacing an old one, worsened clearance and unresolved comparisons. Require zero false approvals in the corpus. |
| P0.4 | P0.2 | Test two real editor clients, unsaved human changes, disconnect after push and process termination during save. Reopen and compare original hashes. No partial output may be visible as committed. |
| P1.1 | P0.1–4 | Create the minimal Rust workspace, version discovery and read-only project inspection. Cross-check layer stack, dimensions, footprint and pad counts, rule sources and net membership against the editor and schematic netlist. |
| P1.2 | P1.1 | Add isolated preview, validation, commit, journal and checkpoint recovery. Prove one accepted move, the rejected C21 move, cancellation, duplicate request handling and conflict rejection. Rotation waits for transform coverage. |
| P1.3 | P1.2 | Expose CLI and MCP with shared schemas. Replay identical requests across both and compare normalized receipts. Verify malformed arguments, pagination, unknown operations, stale revision and timeouts. |
| P1.4 | P1.3 | Run an actual agent on a real KiCad project. Capture tool calls from inspection through export, independently reopen the copy and show the diff, validation and untouched source. Exercise at least one rejected edit. Repeat on Windows and Linux before claiming both platforms. |
| P2 | P1.4 | Add schematic hierarchy and ERC coverage, rotation, additional operations and human review. Gate each on round trips and typed failure cases. Investigate routing, 3D and fabrication outputs separately. |

## Measurement protocol

Record machine, OS, compiler, release profile, helper and KiCad versions, rules, library paths, fixture hashes and agent configuration. Use empty, clean populated, routed imperfect, hierarchical and large zone-heavy projects. Retain raw samples by revision. Compare against equivalent direct KiCad CLI and binding workflows with the same checks and input. Separate cold editor startup, warm connection, parsing, selection, mutation, validation and export.

Run five warmups and 30 measured trials per case where practical. Report median, p95, failures and outliers. Record private and combined peak resident memory, installed bytes with and without KiCad, and process counts. For agent tasks fix model, prompt, tokenization, timeouts and retry budget. Count schema, input and output tokens separately, tool calls, retries, elapsed time and independently verified task successes over repeated trials. Include failures in the denominator. Establish budgets after collecting representative baselines.

CI should run unit, property and golden-file tests on every change. Include malformed input, overflow, duplicate references, coordinate transforms, parser preservation, changed rules and journal replay. Run full IPC tests on dedicated desktop runners with supported KiCad builds. Keep version-specific snapshots and diff semantic output separately from raw serialization. Block releases on source corruption or incorrect acceptance regardless of latency.

## Phase 3 decisions for 0.3.0

- Patch known tokens and append typed KiCad nodes. Full-document rewrites previously migrated unrelated board data. Check exact preservation and reopen via KiCad. Reconsider native serialization when unknown-node round trips have a broader corpus.
- Use KiCad’s resolved netlist for the one-way starter layout, matching UUIDs and references. Avoid guessing connectivity from visible drawing coordinates. Broader synchronization needs package selection, board parity checks and tests preserving existing copper.
- Share the editor draft between human gestures and chat plans. Keep arbitrary tool execution and publication out of model output. Test an unsupported operation after a valid one for atomic rollback. The fixture verifies transport and edit behavior. Evaluate actual provider reliability separately.

## Current priority | 19 December 2026

The [native Rust router](NATIVE-ROUTER.md) passed the divider, LED and logger trials with zero open connections. The four-layer logger now exercises coupled routing and tuned lengths. Incremental routing supports fixed grid tracks and through vias. Next cover off-grid copper and multiple net classes. See [the handoff](CIRCUITFORGE-HANDOFF.md) for evidence and remaining steps.

## Progress after 0.3.0

Done in source: schematic tees split the landed-on wire and add a junction. Crossings stay apart. KiCad 10.0.8 does not join a mid-wire branch without a junction, so the earlier editor could export a silently disconnected T. Core rejects junctions that touch a wire interior. MCP now exposes the full checked draft (cf_draft, cf_layout, cf_open, pin and pad queries); tests/agent.py builds and routes a divider through MCP alone. Late 16 December 2026: MCP sends server instructions, accepts omitted sheet fields and output folders, and reports `validation.unrouted`; the UI was restyled and the grid/pad drawing cached (see CIRCUITFORGE-HANDOFF.md, Latest session). The development build adds named pins, installed package defaults, 3D and checked manufacturing output. Source now supports up to 40 starter symbols, net-based grouping and explicit front placements in cf_layout and cf_draft. Checked through vias, routing feedback, MCP board diagrams and provisional Follow previews are now in source. Named-net ground and power zones are now in source as well, with KiCad refill on the candidate, fill reports, thermal and island settings, and filled previews. Verified package selection and UUID-based linked board updates followed on 17 December 2026. Pin-to-pin connect and automatic wire split and junctions now run in Rust for MCP, chat and the workspace (core/src/board/wiring.rs). Template expansion in Rust remains pending.

1. Keep the saved-file boundary and strict DRC gate. Expand endpoint fixtures, real process interruption testing, library isolation and supported environments. Verify full schematic parity separately from ERC.
2. Extend the working graphical PCB editor and transaction review with project browsing, persistent agent history and exact pad, text and zone rendering. Expand multi-unit and nested-sheet support, incremental PCB updates, and junction-aware routing. Test real local and hosted models against the checked draft workflow.
3. Gate new edit operations on round-trip tests. Measure latency and memory on larger designs before making performance claims. Keep public distribution on hold pending the license decision.

## Handoff rule

Record each backend decision with evidence, rejected alternatives and a trigger for reconsideration. Refresh this roadmap when a test changes a decision. Only the actual agent workflow satisfies the agreed Phase 2 exit. The Windows probes in this report establish feasibility for individual steps.

## Development build | 1. Pin functions

Named pins and advisory battery polarity checks implemented. The 12 Rust tests include reversed LED and capacitor fixtures. Use resolved nets because wire geometry alone is ambiguous.

## Development build | 2. Standard footprints

Default package assignments and explicit pin maps passed the MCP LED and divider builds. Import installed libraries because the generic patterns lacked physical detail. All 15 mapped in an installed-library test. Revisit defaults for part selection and incremental updates.

## Development build | 3. Saved PCB in 3D

3D passed a real Chrome and KiCad 10.0.8 test. Keep three.js external under the current distribution decision. No GLB or viewer request during the 2D startup test.

## Development build | 4. Manufacturing output

Manufacturing ZIP implemented for committed exports. KiCad skipped disabled layers in the Blank template, so generated layouts now declare both masks, paste and silk layers and the writer verifies expected plots. A 17-file LED ZIP passed readback. Existing DRC errors and unrouted items block this workflow even when ordinary copy export allows them.

## Development build | 5. Harness and next step

The explicit binary path prevents a running packaged server from hiding changes during verification. MCP tool discovery, folder reopen, revision and unrouted assertions passed. The Windows run also passed all 14 Rust tests including the installed-library check, release Clippy, the direct CLI suite, both agent builds, two editor workflows, the viewer and ZIP checks. See CIRCUITFORGE-HANDOFF.md for commands. Next add an alternate footprint selector and reject ambiguous pin maps before creating a draft. Keep public distribution on hold.

## Parts library progress

The first increment adds engineering values, rated properties and a grouped draft BOM. Next index installed KiCad libraries by version, test derived and multi-unit symbols, and share search and paging between the workspace and MCP. Then verify selectable packages against actual pads before layout. UUID-based board updates and bulk edits follow. Keep the transaction and manufacturing gates in place. See PROMPT-PARTS-LIBRARY.md for acceptance tests.

## Parts library increment 2

Installed KiCad symbol and footprint-name search, paging and schematic placement are implemented in the source build. Next complete the package selector from part 3 of PROMPT-PARTS-LIBRARY.md. Validate each real pad map before exposing it to users or agents and carry the selected package into cf_layout. Retain the digest, ERC and DRC gates. Test the MCU or regulator and SMD passives through routing and manufacturing after package support lands. UUID synchronization and bulk edits follow.

## Parts library increment 3

Shared footprint verification, inspector selection, explicit agent assignments and template layout for verified installed symbols are implemented. Next add checked UUID synchronization and bulk edits while preserving copper, locked items and the existing transaction gates.

## Parts library increment 4

Explicit root UUID synchronization and atomic bulk edits now cover the single-sheet starter workflow. Remaining work includes multi-unit physical layouts, repeated sheets and arbitrary board poses, more precise fab body dimensions, broader tests for repeated-pad package swaps, and placement controls for newly synchronized components. Preserve separate exports and existing validation gates.
