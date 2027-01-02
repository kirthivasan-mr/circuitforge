# CircuitForge

**A PCB and schematic editor where your AI agent does the hard part.** Tell it what board you need, and it picks the parts, draws the schematic, places everything and routes the tracks in your KiCad project. You watch it live and can change anything. Every change is checked with KiCad's own design rules, and every save can be undone.

Rust engine · native Windows app · KiCad 10 files · works with Claude, Codex, Cursor, Copilot, Antigravity, Gemini and any other MCP agent

**[Visit the website](https://kirthivasan-mr.github.io/circuitforge/)** for a demo video and boards in 3D, or [download the latest version](https://github.com/kirthivasan-mr/circuitforge/releases/latest).

![CircuitForge workspace](docs/workspace.png)

## What it does

- **Edit schematics and boards.** Place, move, rotate and copy parts, one or several at once. Tracks follow the parts. Draw tracks and vias, and edit saved ones.
- **Work with AI agents.** Ask for a board, and the agent draws the schematic, places the parts and routes them in the project you have open. You see each step live, and you can undo its work.
- **Get readable schematics.** Agents draw each function as its own titled block, with power symbols and net flags, inside the KiCad sheet.
- **Follow the datasheet.** The agent records pins, supply range and required parts of each chip with their source. CircuitForge compares the schematic with them.
- **Route automatically.** A built-in Rust router for 2, 4, 6 or 8 copper layers with net classes, ground pours and power planes. It moves tracks that are in the way. Start it with the **Autoroute** button or through an agent.
- **Draw copper pours.** Draw a ground or power area, reshape it and change its settings. KiCad fills it.
- **Simulate the circuit at rest.** See the voltage, current and heat of each part, compared with its ratings.
- **Review the finished board.** Track current, heat, spacing by voltage and hole sizes are checked with rules from IPC-2221. Many findings come with a ready fix, such as vias that join a cut ground pour.
- **Check with KiCad.** KiCad's DRC and ERC run on a copy before each save. You can save unfinished work: errors and open connections are listed, and only the manufacturing files need a clean board.
- **View in 3D** with colours like KiCad's viewer.
- **Export for manufacturing.** A ZIP with Gerbers, drill files, parts list and positions. PDF, STEP, IPC-2581 and ODB++ are optional.
- **Bring your own parts.** Use the KiCad libraries, or import symbols, footprints and 3D models you downloaded.
- **Start quickly.** Four example boards and a tutorial lead to a first board.

![3D view of the Tiny Tapeout demo board](docs/viewer-3d.png)

CircuitForge is in active development. Passing the checks does not prove that a design works or can be made. Review it before you order boards.

## Install

You need 64-bit Windows 10 or 11 and [KiCad 10.0.8 or a later 10.0 version](https://www.kicad.org/download/) with its standard libraries.

1. Download [CircuitForge-Setup-0.4.13.exe](https://github.com/kirthivasan-mr/circuitforge/releases/download/v0.4.13/CircuitForge-Setup-0.4.13.exe) and run it. Setup lists the coding agents it finds and connects the ticked ones.
2. Restart those agents.
3. Open CircuitForge. The first time, a short introduction shows how it works and how agents connect. Then choose **New project** or **Open existing project**.

[CircuitForge-Windows.zip](https://github.com/kirthivasan-mr/circuitforge/releases/download/v0.4.13/CircuitForge-Windows.zip) is the portable version. Extract it and run `CircuitForge.exe`.

From 0.4.11 on, an **Update** button shows when a newer release is out. It downloads the setup file and checks it. Up to 0.4.12 it then opens the setup, which you click through once. From 0.4.13 on, the update runs by itself: setup shows only a progress bar, and CircuitForge opens again with the same project.

## Connect your agents

Click **Connect agents**, leave the ones you want ticked and click **Connect**. Then restart them. CircuitForge finds Antigravity, Claude Desktop, Claude Code, Codex, Cursor, GitHub Copilot in VS Code, Gemini CLI and Kiro. For any other agent open **Use an agent that is not listed** and copy the settings.

- A yellow dot on the button means that an agent starts another copy of CircuitForge, such as an old version. Connect it again to update it.
- Only the CircuitForge entry in an agent's settings changes. The earlier file is kept in `%LOCALAPPDATA%\CircuitForge\agent-settings-backup`.

Then ask your agent something like *"Build a USB-C powered LED circuit in CircuitForge and route it."* See the [agent guide](docs/PHASE2.md) for the tools.

## What is new

**0.4.13**: autorouting, copper pours and a first circuit simulation in the editor.

- **Autoroute…** routes the open connections without an agent. It shows its progress and can be cancelled, and you check the result before you save it.
- **Pour…** draws a copper area for a net such as GND. Saved pours can be reshaped, changed and deleted.
- The **Simulation** tab calculates the circuit at rest with KiCad's ngspice and reports parts over their rating, reversed LEDs and short circuits. Chips are listed, not simulated.
- Updates after this one run by themselves, and CircuitForge opens again with the same project.
- A window no longer gets stuck while loading, which happened now and then.
- The 3D view comes to rest quickly on computers without a graphics card.

**0.4.12**: imported parts and footprints can be changed, and the editor helps with noise and tidy text.

- Click **Footprint** in the inspector to replace the footprint of a part that is already placed. It keeps its place, side and nets. Tracks are not moved.
- **Edit files…** and **Delete part…** change or remove an imported part, for example to add a 3D model later.
- **Import part** opens the ZIP of a part site directly.
- **Pin types…** shows and changes the electrical type of each pin, which ERC uses.
- **Placement advice…** groups parts as connectors, power, noisy and sensitive, warns about close pairs and suggests places on a board without tracks.
- Stepped tracks that an agent worked out itself become plain straight and 45° tracks. **Straighten tracks…** does it for a saved board.
- Silkscreen text keeps clear of parts, pads, lines and other text when you move parts or update the PCB.
- CircuitForge opens your last project where you left it.

**0.4.11**: a stronger autorouter, tidier schematics and a clearer 3D view.

- The autorouter can move tracks that are in the way, also saved ones, unless they are locked in KiCad.
- When tracks cut a ground pour into pieces, the agent gets a ready fix with the vias and short tracks that join them.
- Agents draw new schematics in aligned, titled blocks with power symbols and net flags.
- Parts, pads and text stand out in the 3D view, and a panel shows what is happening while it loads.
- An agent hears about all wrong parts of a draft at once, with packages that fit. Review notes have their own tab beside real errors.
- An **Update** button appears when a newer release is out.

**0.4.9**: your work is always saved, and designs stay on the KiCad sheet.

- Saving never waits for a finished design. Errors and open connections are listed, and only the manufacturing ZIP needs a board without them.
- A schematic stays inside its sheet, and the board of a new project lies in the middle of its own.
- Agents can add parts to a board that already has some. They cannot change the outline you asked for without your word.
- Click anywhere on a part to select it. Select several with a box or **Ctrl+A** and move them together.
- The project reloads when its files change, and unsaved edits are kept.
- **Import part** adds downloaded KiCad files, which you can change or delete later. The start window has four example boards, and a tutorial leads to a first board.
- A strip shows which step an agent is working on.

**0.4.7**: parts that KiCad lacks, and round boards.

- Agents can use symbols and footprints from the project's own libraries. An empty search says where to look next.
- Agents can make an exactly round board by its diameter. Automatic placement keeps parts inside the circle.
- Board pictures, size checks and default ground pours work on round boards.

**0.4.6**: fixes for 52 known limits.

- Schematic text no longer overlaps, and tracks are easy to see on the dark green 3D board.
- The board stays on screen while an agent works or pauses, and an agent can save the placement before routing.
- Flip parts to the other side, route on inner layers, and place parts on child sheets.
- The autorouter handles parts on the back and at any angle.
- Boards finished in KiCad can be exported, also as PDF, STEP, IPC-2581 or ODB++. You can accept findings that need judgement.
- Long checks show their progress and can be cancelled.

**0.4.5**: setup can update CircuitForge while agents are connected.

**0.4.4**: a new black setup, an introduction on first start, sharp Windows file dialogs, and a command palette. Press **Ctrl+Shift+P** to find commands such as **Open project folder**.

**0.4.3**: agents review the finished board with zoomable pictures and current and heat estimates.

**0.4.2**: a simpler header with just the project name. Agent work shows by itself, and **Save project** runs the KiCad checks.

**0.4.1**: one **Connect agents** button for all coding agents, also in setup.

**0.4.0**: a faster 3D viewer with inner copper, vias by hand (press **V**), editing of saved tracks, tracks that follow moved parts, and parts on the back of the board.

## Known limits

- **Files.** Boards must be in KiCad 9 or 10 format to be edited. Older ones can be viewed, and the app can upgrade a copy.
- **Export.** The manufacturing ZIP needs a board without DRC or ERC errors and without open connections. You are asked to confirm other findings first, such as overlapping silkscreen, a distant capacitor or a missing courtyard.
- **Autorouter.** It uses a fixed 0.05 mm grid, up to 2,048 pads, and 2, 4, 6 or 8 copper layers. Very large boards are refused. It makes no blind or buried vias and no curved tracks. A pad it cannot reach is reported as missed.
- **Automatic placement.** Up to 200 parts, on an empty board or added to one that has parts. Library parts need a verified package.
- **Several parts at once.** Net labels stay where they are when you move a group on the schematic. Parts on a PCB are copied and deleted in the schematic.
- **Flipping.** Parts with dimensions, tables, images or custom pad stacks have to be flipped in KiCad. Tracks do not follow a flipped part.
- **Tracks.** Dragging shows where copper gets too close, but does not avoid it. Curved tracks can only be deleted.
- **Schematic.** New parts go on the root sheet or on a sheet used once directly below it. Deeper and repeated sheets have limited editing.
- **Current and heat** figures are estimates from the loads you or the agent state. There is no thermal simulation.
- **Simulation.** Only the circuit at rest, with simple models: no signals over time. Chips, MOSFETs and Zener diodes are not simulated. State what they take or give.
- **Platforms.** CircuitForge is made for Windows. Linux is planned next. The command line and MCP server of an earlier version have run there.
- **Cut pours.** The ready fix joins the pieces where a via or a short track fits. Other places are named, and you or the agent have to make room there.
- **Updates.** The **Update** button needs a copy installed with the setup. The portable version opens the release page.
- **Signing.** The setup is not digitally signed yet, so Windows may show a warning. See the [code signing policy](#code-signing-policy).

## Build from source

Install Rust, then:

```powershell
cargo build --release --locked
cargo test --release --locked --workspace
```

The program is `target/release/circuitforge.exe`. The workflow tests also need KiCad 10, Chrome, Python 3.11 or later and `pip install playwright`. They make temporary projects in `.lab` and delete them when the test passes (set `CIRCUITFORGE_KEEP_LAB=1` to keep them). Run all of them, or name some:

```powershell
python tests/run.py
python tests/run.py mcp part_tracks_ui
```

Release files are built on GitHub by [release.yml](.github/workflows/release.yml), see the [code signing policy](docs/CODE-SIGNING.md). To package one on your computer, run `python tests/package.py target/release/circuitforge.exe` and then `python tests/installer.py` (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php)).

| Folder | Contents |
|---|---|
| `core/` | KiCad file parsing, checks and board operations |
| `src/` | App, MCP server, transactions, autorouter integration, agent setup |
| `ui/` | Editor and 3D viewer |
| `samples/` | Example projects |
| `tests/` | Workflow tests and packaging |
| `docs/` | Guides and design notes |
| `website/` | The [website](https://kirthivasan-mr.github.io/circuitforge/), published when it changes on `main` |

## Documentation

- [Website](https://kirthivasan-mr.github.io/circuitforge/), with a [guide](https://kirthivasan-mr.github.io/circuitforge/guide.html) for the first board and [how it works](https://kirthivasan-mr.github.io/circuitforge/how-it-works.html)
- [Workspace guide](docs/WORKSPACE.md): using the editor
- [Agent guide](docs/PHASE2.md): MCP tools and the command line
- [Privacy policy](docs/PRIVACY.md) and [code signing policy](docs/CODE-SIGNING.md)
- [Project overview](docs/OVERVIEW.md): what works and what is planned
- [Native router](docs/NATIVE-ROUTER.md), [architecture](docs/architecture.md), [roadmap](docs/roadmap.md) and [development log](docs/CIRCUITFORGE-HANDOFF.md)

## Code signing policy

Releases are not signed yet. We plan to apply to [SignPath Foundation](https://signpath.org), which offers code signing for open source projects. The [code signing policy](docs/CODE-SIGNING.md) says who may approve a release and how it is built, and the [privacy policy](docs/PRIVACY.md) says what the program sends.

## Licence

CircuitForge is free software under the [GNU General Public License](LICENSE), version 3 or any later version. It comes without any warranty.

## Third-party material

CircuitForge runs a separately installed KiCad and reads its libraries from your computer. It is not affiliated with the KiCad project. Notices for bundled components are in [THIRD-PARTY.txt](THIRD-PARTY.txt). The Tiny Tapeout sample has [its own licence](samples/TinyTapeout/LICENSE.txt).
