# CircuitForge | Project overview

**Version:** 0.4.12 · **Stage:** Phase 3, active development · **Updated:** 1 January 2027
**Technology:** Rust engine, JavaScript and HTML Canvas workspace in a native WebView2 window, KiCad 10 command-line tools, MCP

Engineers can review electrical warnings at their PCB locations and stage generic two- or four-layer fabrication rules with a proposed finish. CircuitForge checks courtyards on generated layouts, blocks undeclared isolated copper and flags missing BOM information. The warnings use geometry and naming heuristics. Check electrical behavior, package drawings, ratings and fabricator requirements separately. The earlier packaged releases remain unchanged.


CircuitForge is an electronic design automation (EDA) application where engineers and AI agents edit the same KiCad projects through checked, reversible operations. Every change is previewed and validated against the original design before it can be exported. The original project is never overwritten.

This overview separates three things: what works today, what is done in source but not yet packaged, and what is proposed. See [WORKSPACE.md](WORKSPACE.md) for usage and limits, [PHASE2.md](PHASE2.md) for the agent workflow and test evidence, and [CIRCUITFORGE-HANDOFF.md](CIRCUITFORGE-HANDOFF.md) for engineering priorities.

## 1. What makes it different: the transaction model

- **Preview before publication.** Edits are staged on an isolated copy of the project. Nothing touches the source until a validated export.
- **Finding-by-finding comparison.** KiCad DRC and ERC run on both the original and the candidate. Existing errors may remain. New, changed or ambiguous errors block export. Totals and exit codes are never trusted alone.
- **Revision and integrity checks.** Stale revisions, altered candidates and changed sources are rejected. Exports go to a new sibling folder with an on-disk receipt. Undo exports a separate snapshot.
- **Stable selection.** Agents resolve parts by UUID before writing, not by position or display order.

A passing check does not establish electrical or manufacturing readiness.

## 2. Workspace and agent capabilities

### Graphical workspace (Windows)

| Area | Working | Limits |
|---|---|---|
| PCB view | Pan, zoom, net highlighting, search, layer visibility, grid snapping | Some pad, text and zone geometry is approximate. The 3D tab shows the saved board. |
| PCB editing | Move and quarter-turn eligible footprints. Flip them to the other side. Draw straight and 45° tracks on any copper layer with chosen width, snapping to pads and vias. Select, delete, drag and resize saved tracks and vias. Select several parts with a box or Ctrl+A and move them in one step. | Up to 128 unlocked, ungrouped front or back footprints per draft. Tracks follow moved footprints, but not flipped ones. Dragging copper shows conflicts but does not avoid them. Curved, locked and grouped copper cannot be moved. The source draft API adds through vias and ground or power zones filled by KiCad. |
| Schematic | Browse sheets. Place, move, rotate (90°), delete and revalue symbols. Draw and delete wires. Move, copy and delete several symbols together. | New parts go on the root sheet or a sheet used once directly below it. Nested and repeated sheets are limited. |
| Library | 15 built-in symbols. Search project symbols and footprints. **Import part** adds downloaded KiCad files or their ZIP. Imported parts can be changed and deleted, and the footprint of a placed part can be replaced. | Searches installed KiCad libraries (0.3.2). |
| Schematic to PCB | Starter layout and linked updates in source | Up to 200 parts with verified packages, on an empty board or added to one that has parts. Defaults group connected parts. The outline the user asked for is kept. Agents can set front footprint positions and rotations. Use Update PCB to preview changes on supported linked boards. |
| History | Undo and redo across both views, one entry per gesture or chat turn | 100 entries. Pending drafts autosave with their history and are offered back after a crash or refresh. |

### Integrated AI chat

- **Offline commands** work with no model: templates (voltage divider, LED circuit, RC filter), add, connect, set value, move, rotate and route.
- **Model mode** uses a Chat Completions endpoint you configure. No model is bundled. A turn returns up to 64 actions. An invalid action rolls back the whole turn.
- Chat edits the draft only. It cannot run checks or export.
- Model mode sends a limited design summary and recent conversation to the configured endpoint.
- Tested with a local test fixture only. Reliability with a live model is unverified.

### External agents (CLI and MCP)

The 0.3.2 source archive defines eight tools, with the current draft and inspection options.

| Tool | Purpose |
|---|---|
| cf_inspect | Query summary, footprints, nets, rules, schematics, resolved connectivity or ERC |
| cf_preview | Preview one footprint move with optional quarter turns. Returns a transaction and validation. |
| cf_validate | Recheck a staged transaction's revision and hash |
| cf_transaction | Status, abort, commit or undo with the reviewed digest |
| cf_draft | Stage schematic edits, placement, tracks, through vias and named-net copper zones, with route feedback and KiCad-filled zone reports |
| cf_layout | Build an initial board with optional placements and return pad coordinates and a PNG diagram |
| cf_open | Continue from a committed or restored copy |
| cf_manufacture | Generate local files from a checked commit |

### Validation

DRC and ERC run through KiCad 10.0.8 or a later 10.0 version, installed separately. CircuitForge compares the findings as described in section 1.

## 3. Development build

The 0.4.12 setup file includes everything in current source: replacing footprints, placement advice, pin types, editing imported parts, ZIP import, the introduction, the command palette, the final board review with pictures, current and heat estimates, 3D viewing, hand-placed vias, track editing, tracks that follow parts, back-side parts, manufacturing output, through vias and zones, installed parts, package selection, linked PCB updates, shared wiring, recovery, pin labels, no-connect flags, repeated pads, edge connector placement and the native router. It runs in its own desktop window with an app icon, resizable panels and no console window. See the [handoff](CIRCUITFORGE-HANDOFF.md) for build paths and verification.

The in-process Rust engine routed the 35-footprint logger from 117 open connections to zero. KiCad reported four silkscreen warnings and zero errors. See [NATIVE-ROUTER.md](NATIVE-ROUTER.md) for the development launcher and test evidence.

## 4. Status summary

| Feature | Status |
|---|---|
| Rust engine: parsing, edits, transactions, validation policy | ✅ Working |
| KiCad file read and token-level write | ✅ Working (board revisions 20241229 and 20260206) |
| PCB visualization | ✅ Working, some geometry approximate |
| Footprint move and rotation | ✅ Working, eligible front and back footprints |
| DRC and ERC comparison | ✅ Working, needs KiCad installed |
| Schematic editor | Rust plans wire splits and junctions. Planned wires reject pin crossings and overlaps. Agent drafts can label pins and flag unused pins. |
| Manual routing | Front and back tracks. Through vias by hand or agent. Saved tracks and vias can be selected, deleted, dragged and resized by hand or agent. Copper zones via agent drafts. |
| Component library | 15 built-ins plus the installed KiCad catalog in source |
| Schematic to PCB | Verified package assignment and incremental updates on supported single-sheet starter boards. Existing copper stays fixed. |
| Integrated AI chat | Fixture-tested, live model unverified |
| External MCP agents | Checked edits, pin-to-pin connections, placement, explicit routing and manufacturing output |
| Linux | Earlier saved-project workflow verified. Current GUI unverified. |
| Draft persistence and crash recovery | Revision-checked restore as one undo step in source |
| 3D and manufacturing ZIP | Tested on the LED board in Windows development builds |

## 5. Next work (from the handoff)

1. **Native Rust autorouter.** The engine supports 2, 4, 6 and 8 signal layers, differential trunks and length targets. The four-layer logger passed connectivity checks with a tuned USB section and CC1 test trace. The router can also keep existing grid tracks and through vias fixed. Multiple net classes remain open.
2. **Editing and coverage.** Improve placement during linked updates, manual routing and shared chat operations. Extend Linux GUI and complex-board testing.

## 6. Proposed later phases

These are proposals, not commitments.

- **Advanced AI engineering:** free-form circuit generation, component and footprint selection, assisted placement and routing, error diagnosis and correction, multi-step plans, persistent agent history, evaluation on live models.
- **Professional EDA:** SPICE simulation, differential pairs and length matching.
- **Production readiness:** installer hardening and Linux distribution, large-project performance, collaboration and version history, plugins, broader automated testing.

**Gating every public release:** GPL-3.0 is the recorded direction. The exact variant and third-party distribution review remain open. No publication, bundling of third-party software or license adoption happens without the owner's approval.

## 7. Architecture

```
CircuitForge.exe
├── Graphical workspace (ui/, embedded; served on a private loopback session by src/workspace.rs)
│   ├── PCB and schematic editors, library, draft history (ui/studio.js, ui/app.js)
│   └── Integrated chat (ui/chat.js) → optional Chat Completions provider (src/chat.rs)
├── Agent interfaces (src/api.rs)
│   ├── CLI
│   └── MCP server over stdio (8 tools in source)
├── Project and transactions (src/project.rs)
│   └── Snapshots, revisions, locks, receipts, recovery, export
├── Rust core (core/)
│   ├── KiCad parsing and token-level edits (board.rs, board/edit.rs, schematic.rs, layout.rs)
│   ├── Scenes and geometry (board/scene.rs)
│   └── Validation comparison policy (policy.rs)
└── KiCad 10 command-line tools (installed separately)
    └── DRC, ERC and resolved netlists
```

## Source update for component selection

The development workspace and MCP share Rust validation for values and ratings. The editor previews conversions, keeps properties in undo history and groups a draft BOM. Hidden KiCad fields carry manufacturer, MPN, datasheet and ratings through starter layout and manufacturing export. The 0.3.2 package includes this behavior, installed parts and package selection.

## Installed component libraries (development build)

The workspace and MCP search the same KiCad 10 catalog. On the development machine the index found 22,911 symbols and 15,468 footprint names. CircuitForge can place installed symbols, including derived parts, individual units, alternate functions and global power symbols. The checked schematic copy contains the selected definitions. No library download or packaged update is needed. The following increments add package selection and linked board updates. See WORKSPACE.md for the development executable and limits.

## Verified package selection

The development workspace and agent drafts can choose installed packages from filtered, numbered pin matches. The starter layout accepts connected single-unit installed parts and uses the chosen footprint. An AP2127N regulator test exercised 0402 and 0805 capacitors, a 0603 resistor, routing and manufacturing ZIP readback with fixture MPNs. This is integration evidence only.

## Linked PCB updates

The source workspace offers batch editing in one undo step and an explicit Update PCB review. An agent can request the same preview with sync_pcb in cf_draft. On supported single-sheet starter layouts it matches schematic UUIDs, keeps existing poses, checks pin numbers, and reports new routing gaps before export. It does not reroute existing copper. See the handoff for the correct build.
