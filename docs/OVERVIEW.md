# CircuitForge | Project overview

**Released:** 0.4.12, 1 January 2027 · **Source:** newer than the release, see section 4 · **Updated:** 2 January 2027
**Technology:** Rust engine, JavaScript and HTML Canvas editor in a native WebView2 window, KiCad 10 command-line tools, MCP

CircuitForge is an application for designing electronics. Engineers and AI agents work on the same KiCad project, each change is checked with KiCad's rules, and every save can be undone.

This page says what works, what is limited and what is open. [WORKSPACE.md](WORKSPACE.md) is the user guide, [PHASE2.md](PHASE2.md) the agent guide, [FIX-LIMITS.md](FIX-LIMITS.md) the full list of open work and [CIRCUITFORGE-HANDOFF.md](CIRCUITFORGE-HANDOFF.md) the development log.

## 1. How a change is made

1. **Draft.** An edit by hand or by an agent is a draft first. The files of the project stay as they are.
2. **Check.** KiCad's design rule check (DRC) and electrical rule check (ERC) run on a copy. CircuitForge compares the findings one by one with those of the saved project, so new errors stand out from old ones.
3. **Save.** The checked draft is written into the project in place. Errors do not stop a save: they are listed until they are fixed. A save is refused when the files changed meanwhile, when KiCad cannot read the result, or when a board outline you asked for would change without your word.
4. **Undo.** Each save keeps the earlier state in the `.circuitforge` folder, which belongs to the project.

Only the manufacturing ZIP needs a board without errors and without open connections.

Passing the checks does not prove that a design works or can be made. Review it before ordering boards.

## 2. What works

| Area | Working | Limits |
|---|---|---|
| Board | Move parts, one or several at once. Turn, flip and place them. Draw tracks and vias on any copper layer, and edit saved ones. Tracks follow moved parts. Any closed outline, also round. | Dragging a track shows conflicts but does not avoid them. Tracks do not follow a flipped part or a replaced footprint. Curved tracks can only be deleted. |
| Schematic | Place, move, copy, wire and delete symbols. Change values, ratings and pin types. | Net labels stay behind when a group moves. Repeated and deeply nested sheets have limited editing. |
| Parts | 15 built-in symbols, the installed KiCad libraries, the project's own libraries and imported files or ZIPs. Footprints can be replaced. | A package is verified by its pin numbers only. Compare the drawing with the datasheet. |
| Schematic to board | Automatic placement of up to 200 parts, also added to a board that has parts. Placement advice. **Update PCB** takes over later changes. | Existing tracks are not rerouted after a change. |
| Autorouter | 2, 4, 6 or 8 copper layers, net classes, differential pairs, length matching and power planes. It moves tracks that are in the way. | Fixed 0.05 mm grid, up to 2,048 pads. No blind or buried vias, no curved tracks, no impedance calculation. |
| Review | Track current, heat, spacing by voltage and hole sizes with selected IPC-2221 rules. Many findings come with a ready fix. Datasheet facts are compared with the schematic. | Current and heat are estimates from stated loads. The facts come from the agent and are not confirmed by a person yet. |
| 3D view | The saved board with its parts, in colours like KiCad's viewer. | Unsaved changes are not shown. |
| Manufacturing | ZIP with Gerbers, drill files, parts list and positions. PDF, STEP, IPC-2581 and ODB++ are optional. | Part stock, price and end-of-life state are not shown. |
| First steps | Introduction, tutorial, four example boards, and one button that connects coding agents. | None of the example boards has been built yet. |

### AI agents

Agents such as Claude, Codex, Cursor and Copilot connect through MCP, a standard for giving agents tools. CircuitForge shows each step live. There are eight tools:

| Tool | Purpose |
|---|---|
| `cf_open` | Open a project or start a new one |
| `cf_inspect` | Read the project, search parts, get pictures and run the final review |
| `cf_draft` | Stage changes to the schematic and the board, by hand-made tracks or the autorouter |
| `cf_layout` | Place the parts of the schematic on the board |
| `cf_transaction` | Save, drop or undo a staged change |
| `cf_validate` | Check again that a staged change still fits the project |
| `cf_preview` | Preview the move of one part |
| `cf_manufacture` | Make the manufacturing files |

### Built-in AI chat

The chat has commands that work offline, such as templates for a voltage divider or an LED circuit. With a model of your own it can build drafts, which you check and save yourself. It was tested with a local stand-in only, not with a live model.

## 3. Platforms

CircuitForge runs on 64-bit Windows 10 and 11 with KiCad 10.0.8 or a later 10.0 version. KiCad 10.1 would be refused until it is tested. On Linux, only the command line and agent tools of an earlier version have run.

Setup is not digitally signed yet, so Windows may show a warning.

## 4. Done in source, not released yet

- **Autoroute button** with progress and cancel. In 0.4.12 the autorouter needs an agent.
- **Copper pours** can be drawn, reshaped, changed and deleted in the editor.
- **Simulation** of the circuit at rest: voltage, current and heat of each part, compared with its ratings. It uses the ngspice that KiCad installs. Chips, MOSFETs and Zener diodes are listed, not simulated, and there are no signals over time.
- **One-click update.** CircuitForge opens again with the same project.
- **Workflow tests in CI.** Each push runs 52 tests with KiCad and Chrome on GitHub.
- **Fixes.** A window no longer gets stuck while loading, and the 3D view comes to rest quickly without a graphics card.

## 5. Open work

[FIX-LIMITS.md](FIX-LIMITS.md) has every item with its priority and when it counts as done. The next ones are:

1. Release 0.4.13, so that every copy of 0.4.12 is offered the update.
2. Tracks that steer around obstacles, labels that move with their group, and rerouting after a part changes.
3. Datasheet facts that a person can confirm.
4. Measurements from real boards.

Later: a finer routing grid, impedance calculation, simulation plots and manufacturer models, Linux, and a signed setup.

## 6. Architecture

```
CircuitForge.exe
├── Window and editor (ui/, embedded; served on a private local session by src/workspace.rs)
├── Agent interfaces (src/api.rs)
│   ├── MCP server with 8 tools
│   └── Command line
├── Project and transactions (src/project.rs, src/project/)
│   └── Copies, revisions, checks, saving, undo, review, autorouting, simulation, manufacturing
├── Built-in chat (src/chat.rs) → optional model that the user configures
├── Rust core (core/)
│   ├── KiCad files: parsing and edits that keep the rest of the text
│   ├── Placement, router, pours, review rules and circuit model (core/src/board/)
│   └── Comparison of check findings (policy.rs)
└── KiCad 10 (installed separately)
    └── DRC, ERC, netlists, manufacturing files and ngspice
```

## 7. Licence

CircuitForge is free software under the [GNU General Public License](../LICENSE), version 3 or any later version. Notices for the components inside it are in [THIRD-PARTY.txt](../THIRD-PARTY.txt).
