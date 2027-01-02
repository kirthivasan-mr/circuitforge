# CircuitForge 0.4.12

See the [README](../README.md) for installation and connecting agents. Sections with a date describe the feature as it was added.

## Live projects and agents

1. Call `cf_open` without arguments or `cf_inspect {"query":"summary"}`. The server reads the atomic selection file at `%LOCALAPPDATA%\CircuitForge\active-project.json` at startup and before each call. The most recently opened project wins. A session lock prevents binding to a dead workspace. Without a live selection every tool tells the agent not to design in its own folder. For a new design it calls `cf_open {"new":{"name":"..."}}`, which makes the project in the CircuitForge folder and shows it: in a window that has no project open, otherwise in a new window. `cf_inspect {"query":"guide"}` returns the design method. Check `project_path` and request a fresh revision on `project_changed`.
2. Stage edits with `cf_draft`, review validation, and commit with `cf_transaction` using the transaction ID and digest. Save and undo operate in place. Each changed file is replaced atomically, with rollback on ordinary write failures. If a multi-file write is interrupted, repeat the same commit or undo to finish it. It refuses if one of those files was edited meanwhile. The transaction's base snapshot stays available. Keep `.circuitforge` with the project. It holds checkpoints, tickets, receipts, and `agent-feed.jsonl` outside the revision digest. The window loads committed changes automatically when idle. Finish local edits or exit previews first. While an agent works, its drafts show read-only by themselves.
3. The explicit `CircuitForge.exe board.kicad_pcb mcp` command and board-specific CLI retain the legacy export workflow. Only forward exports can be opened by path. Live mode returns to the GUI selection on the next call.

## Introduction

The first start shows three pages: how a change is checked and saved, how agents connect through MCP, and what to ask an agent first. You can connect agents on the second page. **Skip** leads to the project chooser. To see it again, choose **How CircuitForge works** in the project chooser or the command palette. The file `%LOCALAPPDATA%\CircuitForge\welcome-seen` marks that it was shown. It appears once, also when you close the window on its first page, and never after an update.

After that, CircuitForge opens your last project on the board or sheet you left. If the project was moved or deleted, or is open in another CircuitForge window, the project chooser appears instead. Choose **Open project** at any time to switch.

## Commands and shortcuts

Press **Ctrl+Shift+P** or **F1**, or click **Commands** in the status bar. Type part of a name, choose with the arrow keys and press Enter. Commands that cannot run at the moment are not listed.

| Command | Shortcut |
|---|---|
| Open project | Ctrl+O |
| New project | Ctrl+N |
| Save project | Ctrl+S |
| Open project folder in File Explorer | Shift+Alt+R |
| Open project in KiCad | |
| Open terminal in project folder | |
| Open CircuitForge projects folder | |
| Copy project path | |
| Select all components in the open view | Ctrl+A |
| Copy and paste selected symbols | Ctrl+C, Ctrl+V |
| Reload project from disk | |

The list also has the views, checks, component library, agents and manufacturing commands.

## Final board review

After an agent has routed and committed a board, it runs a review with `cf_inspect`. It gets pictures of the board, can zoom in on any part, net or area, and states the current of power nets and the heat of parts. CircuitForge then lists thin tracks, missing vias and parts with too little cooling copper. The agent fixes them through checked drafts and reviews again, up to three times.

The stated loads stay with the project, so **Design checks** lists the same findings. Click one to center it. The numbers are estimates, not a thermal simulation. Details are in [PHASE2.md](PHASE2.md).

## Board sizing and quality

`cf_draft` accepts a `board` object. With a starter layout it automatically fits the outline around the rotated courtyard bounds, preserving pad coordinates and edge sides identified by the placement planner. On a placed board request `"board":{}` to refit. The default margin is 3 mm and grid is 0.1 mm. Override `margin_nm` and `grid_nm` or specify `{"width_nm":60000000,"height_nm":40000000,"origin":[10000000,10000000],"corner_radius_nm":2000000}`. For a round board pass `{"diameter_nm":70000000}`, with `origin` as the corner of the square around it, to both `cf_layout` and `cf_draft`. Automatic placement keeps whole courtyards inside the circle. Resizing requires one unlocked rectangular or circular Edge.Cuts graphic. Rounded output uses lines and arcs. Verify connector alignment and existing copper when resizing imported boards.

For a rectangular board omit a new zone's outline for an inset pour. Same-layer split zones use their own pad bounds and a shared resistor or net-tie split when identifiable. Supply explicit polygons for complex boundaries or overlapping regions. Island removal is mandatory. Empty and disconnected fills, isolated copper, and copper edge clearance findings are listed as errors. They do not prevent saving, but they block the manufacturing ZIP, also when the board already had them. Overlapping silkscreen is listed too, and the manufacturing ZIP asks you to accept it. Review `validation.blocking_findings` and `validation.zones.warnings` for positions. Other warnings remain advisory.

`cf_manufacture` rechecks the saved revision. It asks you to accept missing or unreadable courtyards, overlapping silkscreen, outlines exceeding twice the courtyard envelope by area or dimension (the default 3 mm fit is always accepted, also on small boards), and detected decouplers more than 5 mm from a matching IC supply pin. This is a net and reference based heuristic. Review `validation.manufacturing_issues`, return paths, ratings and manufacturer limits independently.

## Installed KiCad libraries

CircuitForge reads the user's installed KiCad 10 symbol and footprint libraries at runtime. It caches searchable metadata and footprint names locally. It embeds the selected symbol definitions in the design when staging a schematic. KiCad's upstream libraries are provided under CC BY-SA 4.0 with a design-use exception. See the notices in your installed libraries for their terms and any third-party exceptions. The source and installer do not redistribute the installed library collection.

## Electrical and manufacturing review, 20 December 2026


1. Open a saved board and choose the **Design checks** tab, which runs KiCad. Click an electrical advisory to center the PCB on its location. The review flags possible gaps in adjacent reference pours, distant bypass capacitors, crystal networks using different grounds and supplies without a recognized output. The 5 mm bypass distance is a review heuristic. Check the actual current loop, datasheet and external supplies.
2. With no pending edits, choose **Fabrication profile…** in the inspector. Choose one of the generic profiles for 2, 4, 6 or 8 layers, or one of your own. Select **Stage and check**, review the effective minimums, then choose **Save project**. The four-layer option can expand a current-format implicit two-layer starter board. It does not remove layers, build a dielectric stack or automatically add planes. Existing stricter minimums remain. Without a profile, existing fabrication settings are left alone.
3. Use **Manufacturing ZIP** on a checked export. Inspect Design checks, BOM.csv and Review.json. Missing MPNs and missing capacitor voltage ratings are warnings. Unapproved isolated copper blocks export even when KiCad reports no errors. The profile is generic. Confirm the finish, dimensions and assembly requirements with the fabricator. ERC and DRC cannot establish electrical correctness or manufacturability.

## Agent reliability build, 20 December 2026


Parts that KiCad lacks can come from the project. Save `NAME.kicad_sym` and `NAME.pretty` in the project folder and add them to `sym-lib-table` and `fp-lib-table` with a `${KIPRJMOD}/` path. Source `project` lists them, and they are placed and checked like installed parts. A project library replaces an installed one with the same name. Libraries outside the project folder are not read. Mounting holes without pins, such as `Mechanical:MountingHole` with `MountingHole:MountingHole_3.2mm_M3`, are placed like other parts. Make pins and pads from the datasheet, because CircuitForge compares only their numbers.

For an agent building a starter board, use `cf_inspect` with `{"query":"library","source":"kicad","ids":["Device:C","Device:R"]}`. Use `filters` for several searches or `full:true` to get pin offsets on exact matches. Review numbering and the manufacturer drawing before choosing a footprint.

For a footprint with a PCB Edge marker, Create layout automatically aligns that marker to the board edge. On unmarked parts an agent can request a flush or overhanging courtyard by specifying the side and the exact position. For the CUI SJ-3523-SMT horizontal jack, one example placement is `{"reference":"J2","x_nm":80000000,"y_nm":71500000,"rotation":0,"edge":"bottom"}`. Its courtyard reaches 0.5 mm beyond the board. Check the returned `edges`, repeat the placements with the digest in the draft, and check `validation.edges` and DRC. Overhang describes the courtyard only. Confirm pad clearances, body orientation and connector access separately.

A commit or undo produces a sibling named from the original folder and a single transaction suffix. Follow can switch between earlier folders and these exports. The agent must open a descendant to continue. Keep the sibling `.circuitforge` transaction store with the design.


CircuitForge runs a local Rust process and shows the workspace in its own frameless window (WebView2). Without WebView2 it falls back to an Edge or Chrome app window. The editor and renderer are embedded in the executable. Editing works offline without Python. AI model mode is optional. A running KiCad editor is optional. Install KiCad 10.0.8 or 10.0.9 separately for validation and schematic analysis.

## Window and layout

- **Title bar.** The header acts as the title bar. Drag an empty part of it to move the window; double-click to maximize or restore. Window snapping works as usual.
- **Window buttons.** Minimize, maximize/restore and close follow **Save project**. Close asks first when draft changes have not been saved.
- **Resize.** Drag the window edges when it is not maximized. Drag the edges between the left panel, canvas, right panel and activity log to resize panels; double-click an edge to reset it. Panel sizes reset on the next start.
- **Update.** An **Update** button appears in the header only while a newer release is published on GitHub. Otherwise it is hidden, also when you are offline. It shows what is new. **Update now** downloads the setup file and compares it with the checksum of the release. Setup then closes CircuitForge, shows a progress bar and opens the new version with the same project and sheet. Save your changes first, and close other windows that have a project open. Windows asks for permission when CircuitForge was installed for all users. Agents that were connected need a restart. A portable copy opens the release page instead. CircuitForge asks GitHub at the start and every six hours, and sends nothing about you or your project. Set `CIRCUITFORGE_UPDATES=off` to turn this off.
- **Links** in the workspace open in your default browser.
- **Data.** The window keeps its WebView2 profile in `%LOCALAPPDATA%\CircuitForge\WebView2`. The uninstaller removes it.

For a finished example, open `samples/Divider/Divider.kicad_sch` by path. This sample was made with the chat and editor workflow below, with a 22k upper resistor and a 10k lower resistor.

## Tutorial and examples

- **Tutorial.** Press Ctrl+Shift+P and choose **Start the 5-minute tutorial**. It leads through nine steps from an empty project to a checked board. The steps are also in [TUTORIAL.md](TUTORIAL.md).
- **Examples.** The start window lists four finished boards: Button LED, USB-C 3.3 V supply, Blinking LED and Round temperature sensor. Each opens as your own copy in `Documents/CircuitForge`. They pass the KiCad checks. None of them has been built yet.

## Start a new design

1. Choose **Open project → New circuit**. This loads the included Blank template. Give each project a dedicated directory. Keep the original templates intact.
2. Open **AI chat**, choose **Build a voltage divider** and press Enter. This works in Offline commands mode. Try **set R1 to 22k**. Open **Changes** to see the draft. Each chat turn is one undo step. Close chat to see the inspector.
3. Choose **Save project**. It runs the KiCad checks first and then saves, also with errors, which it lists. To check without saving, open **Design checks**. For edits to schematics this checks both ERC and PCB DRC against isolated originals. Newly reported or changed errors are listed and block only the manufacturing ZIP, see [Saving with errors](#saving-with-errors). Inspect warnings separately.
4. With the exported blank PCB open, choose **Create layout**. KiCad resolves the saved schematic netlist. CircuitForge matches each reference and symbol UUID, assigns numbered pads and creates a draft. It supports up to 200 fully connected parts with verified packages, including parts with several units and parts on child sheets. The board must be empty. It keeps the outline you drew, or fits one to the parts on the Blank template. The development build reads standard KiCad 10 footprints from the installation or KICAD10_FOOTPRINT_DIR. Check the default package and pin-to-pad mapping in Library. The existing packaged preview uses the same standard packages and retains the 12-part limit. Check these dimensions against your actual parts. The assignment is a starting point. Update PCB explicitly checks an existing linked design against the schematic.
5. Route all nets before exporting the board. For the divider, connect J1.1 to R1.1, J1.2 to R1.2 and R2.1, and J1.3 to R2.2. Open Design checks, review the results and save. To change the sheet during initial layout, undo Create layout or reopen a saved copy. Schematic changes on a populated PCB do not change pad assignments or move copper.

## Agent placement in the source build

After committing and reopening the schematic, call `cf_layout` with the new revision. For example, to override one part on a board containing R1, send

```json
{
  "revision": "<saved revision>",
  "placements": [
    {"reference": "R1", "x_nm": 60000000, "y_nm": 45000000, "rotation": 90}
  ]
}
```

Each reference must exist and occur once in the request. Use the front footprint origin in integer nanometres on a 5,000 nm grid, with X right and Y down. Rotation is absolute, in counterclockwise degrees (0, 90, 180 or 270). Except on the marked or explicitly requested edge, the rotated front courtyard bounding boxes must stay strictly inside the board outline (X 60 to 160 mm, Y 60 to 130 mm in a new project, X 10 to 110 mm, Y 10 to 80 mm in one from 0.4.8 or older, more with `board` and a size) and must not overlap. One message lists every overlap with the distance to move. `"spread":true` moves overlapping parts to the nearest free place. This conservative check can exclude otherwise workable curved or irregular arrangements. The limit is 200 parts.

Omit placements for a deterministic first pass. Both Create layout and MCP group parts along a grid by shared nets, giving more weight to smaller nets. Partial overrides leave all other parts fixed. If a requested position conflicts with one of them, include both in the next request. Place by function and put decoupling capacitors near the pins they serve.

Connectors with a **PCB Edge** marker go to that edge by themselves, on a round board to the circle. If a stated position is off the edge, the message names the edge and a position that works, and `"spread":true` moves the connector there.

### Add parts to a board that already has some

The same two calls, `cf_layout` and then `cf_draft` with its digest, place the parts that are still missing. Saved parts, tracks and zones stay where they are, so list placements for the new parts only. The draft can be saved before the new parts are routed.

Parts without a free place are listed in `not_placed` and left out. They are never put outside the outline or on another part. To save the others first, pass the same `not_placed` list to `cf_draft`.

### Keep the outline the user asked for

A width, height or diameter that was asked for is remembered in the project file. A draft with another shape or size is blocked with the finding `outline_changed` until the user agrees and the agent sends `"accept":["outline_changed"]`. A saved circle always counts as asked for. A rectangle saved by version 0.4.8 or older is protected once its size is stated again.

### More copper layers need the user's yes

A draft with more copper layers than the saved board is blocked with the finding `layers_added` until the agent sends `"accept":["layers_added"]`. Choosing a profile in **Fabrication profile** in the editor counts as the yes.

### Draw a readable schematic

- **One symbol for each rail.** `sheets[].rails:[{"pins":["U1.VDD","U1.VBAT"],"power":"power:+3V3"}]` draws one wire along pins in a row, with one power symbol. `label` instead of `power` does it for any other net. `validation.repeated_power` names rows of separate symbols and has the edit that replaces them.
- **Titled blocks.** `sheets[].groups:[{"title":"MCU Reset","parts":["SW1","R3","C7"]}]` draws a blue frame with its title. The same title moves the frame, an empty list removes it, and a frame grows when something is added to its parts.
- **Text.** Reference and value of new symbols move to a free place. `validation.crowded_text` lists what still overlaps. On the board, references, values and other printed fields move clear of parts, pads, silkscreen lines and other text, also for parts without a courtyard: `validation.silk_text`. Fixed lines of a footprint stay, such as the outline of a connector at the board edge.

### Follow the datasheet

`cf_inspect {"query":"datasheet","facts":{"U1":{"source":"link, p. 12","supply_v":[2.0,3.6],"pins":[{"pin":"VDD","part":"capacitor","value":"100nF","count":3,"to":"GND"}]}}}` records what a datasheet asks for. Every sheet draft and the final review compare the schematic with it. The review stays `incomplete` while an IC or transistor has no facts, or a load is not stated. CircuitForge cannot tell whether the agent copied the datasheet correctly, so check the source it names.

### IPC-2221 checks

The review applies selected rules: track and via current, spacing by voltage (table 6-1), a copper ring of at least 0.15 mm around via holes, via holes no deeper than 8 times their width, and spokes on through pads in a pour. It also names layer changes that are not needed, with the edit that removes them. This is not a certificate of conformity. Mains and safety insulation need their own standard.

### Keep the design inside KiCad's sheet

- **Arranged blocks.** When a drawing starts on an empty sheet and every part is in a group, CircuitForge lines up the blocks and their parts in rows, gives the sheet a title, and draws supply and ground labels as power symbols and other nets as flags. The nets stay as they were sent. `arrange:false` keeps the positions of the draft, and `validation.sheets_fitted` says what was done.
- **Schematic.** The editor shows the paper and its frame. If a drawing does not fit, saving gives it a larger sheet, from A4 up to A0. A drawing on a sheet that was still empty also moves to the middle. `validation.sheets_fitted` has the new size and the distance, so read the positions again before adding to the sheet. Parts that were already saved are not moved.
- **Board.** The sheet of a new project follows the outline, so the board stays in the middle. If you choose another sheet size in KiCad, it stays. Boards from 0.4.8 and older start at 10 mm, where the frame is, and are not moved.

### Route the placed parts

Route from the returned `pads.footprints[].pads[].xy_nm` and `net` fields. Send `cf_draft` the same revision and placements, the preview digest in `layout`, and your `routes` together. A changed board fails digest verification. Check `validation.allowed` and require `validation.unrouted == 0` before calling it routed. Placement alone does not route a board.

## Route through both copper layers

Use the same source build for the MCP server and the workspace. For a checkout build, use `target/release/circuitforge.exe` from the repository root with the saved PCB path. The MCP command takes that same path and then `mcp`. Existing installations and running servers keep their earlier behavior until switched to the new build.

The server returns a local, top-down PNG with `cf_layout` and PCB `cf_draft` results on supported boards. It shows reference labels, approximate courtyards, pad 1 as a square, front tracks in red, back tracks in blue and plated vias in white. Shaded areas are KiCad's computed zone fill (orange marks a kept island) and dashed outlines are zone boundaries. Dotted lines on an unrouted layout show net membership, not a proposed track path. Review placement, pin orientation, escape paths and space for traces before routing. If your host only displays JSON, use `pads.footprints` and the workspace view. No desktop screenshot or separate model call is involved.

The following is one entry in `cf_draft.routes`. Substitute a resolved net name, actual pad positions and sizes suited to your board rules.

```json
{
  "net": "SIGNAL",
  "layer": "F.Cu",
  "width_nm": 300000,
  "points": [[49050000,25000000], [49050000,35000000], [49050000,55000000], [49050000,65000000]],
  "vias": [
    {"point": 1, "size_nm": 800000, "drill_nm": 400000},
    {"point": 2, "size_nm": 800000, "drill_nm": 400000}
  ]
}
```

The starting layer applies up to the first via. Each via switches sides for the next segment. Here the middle segment runs on B.Cu and the first and last on F.Cu. Use increasing, unique zero-based point indices after the first. A via on the last point ends the track there, for example at a plane. The diameter must exceed the drill. Each new via must have a distinct location. These are through vias only. Omitting `vias` keeps a route on its starting layer. The manual tool places vias too, see Draw and edit. Integrated chat can only snap to existing vias.

To change saved copper, pass `copper` with UUIDs from `cf_inspect` query `board`. It is applied before `routes`, so one draft can rip up and reroute a net:

```json
{"copper": {
  "remove": ["<track or via uuid>"],
  "tracks": [{"id": "<uuid>", "points": [[20000000, 20000000], [25000000, 20000000]], "width_nm": 300000}],
  "vias": [{"id": "<uuid>", "xy_nm": [25000000, 20000000]}]
}}
```

An entry without `id` adds a track (`net`, `layer`, `width_nm`, `points`) or a through via (`net`, `xy_nm`, `size_nm`, `drill_nm`). Moving an item does not move its neighbours, so give their new ends in the same draft.

Check `validation.transitions` for each layer change and `validation.route_feedback.warnings` for non-45-degree segments or same-layer turns of 90 degrees or more. The latter are advisory and apply within each new route. For an orthogonal corner, replace the indicated point with the two entries in `suggested_replacement_nm`, adjust subsequent via indices and recheck the whole draft. The suggestion does not check obstacles. Inspect DRC, new errors, warnings and missing connections separately. The previews simplify pads and curves. Exact coordinates and KiCad checks remain authoritative.

## Draw and edit

- Choose **Schematic** to inspect the matching root and select sheets in the left dropdown. Search by reference or value. Zoom to a symbol, drag it or enter a position. Use **R** to rotate counterclockwise and **Set** to change its value. Existing wires stay fixed. Select a symbol or wire and press Delete to remove it.
- Use **Library** or **A**. Search the 15 built-in symbols, preview a part and select **Place on schematic**. Press R before clicking to set orientation. Placement is on the open sheet if it is the root or a sheet used once directly below it. Project symbols and footprints are searchable previews that locate instances in the current design.
- Choose **Wire** or **W**. Click a pin, optional corners and a destination pin. The orthogonal preview snaps to pins, ports and wire endpoints. Enter ends a line at its last clicked point. Escape or right-click cancels. A branch that ends on the middle of a wire splits that wire and adds a junction, as KiCad's own editor does. The split is planned by the same Rust code that serves cf_draft, and checks re-plan it on staging. A new wire that passes over an existing wire end is split the same way. Wires that merely cross stay unconnected. KiCad only joins mid-wire points through a junction, so the checked export never adds one at a crossing. A new wire that passes over a pin is refused with the pin named, because KiCad would not join it there. End the wire on the pin instead. Deleting a wire or symbol removes a saved junction it leaves joining fewer than three wire ends and no wire interior. Undo restores it. Review the exported netlist.
- On **PCB**, select an editable footprint and press **R**. Parts on the front and back both move. Where they overlap, the routing layer (F.Cu or B.Cu) decides which side you pick, or hide the other side's copper layer. **Flip** puts the selected part on the other side and checks it. Its tracks stay behind, so flip a part before routing it. Pad positions and angles follow the new pose. Tracks and vias on the pads follow when you drag, rotate or type a position for a part. A track leaves along its old direction, then turns 45° to the pad. Stretches held by a branch, via or another part's pad stay where they are. Curved or locked copper stays too, and a new piece joins it to the pad. Hold **Shift** as you start dragging to leave the tracks behind. Red rings mark copper that gets too close while you drag. Tracks also follow parts that an agent moves through `cf_draft`. Use **Route** or **X**, choose a copper layer and a width, then start at a pad, via or track end with a net. Click corners to add 45° and straight segments. Click a same-net pad, via or track end to finish, or press Enter at the last clicked point. In the source build, the drawing tool and integrated chat bevel perpendicular corners. Press **V** while routing to bring the track to the pointer, put a through via there and continue on the other side. The **Via** button does the same at your next click. To go to an inner layer, choose it in the layer list and click where the via goes. Press Enter right after a via to end the track in it, for example to reach a ground plane. The via size menu starts at the net's class, raised to the board minimums. Hand-placed vias need a track. Run checks for clearance and connectivity.
- To edit tracks and vias, choose **Select** and click one. Shift-click adds or removes items, and a double-click selects the whole run up to the next pad or branch. Hold Alt to reach a track under a part. **Delete** removes the selection. Drag a track to slide it sideways: neighbouring tracks stretch or shorten along their own direction, and ends on pads, vias or branches stay attached through a 45° piece. Drag a via to move it with its tracks. The inspector changes the width of selected tracks. Undo, Changes and draft recovery cover all of this. A deletion that opens a net can be saved. It is listed as an open connection until the net is joined again. Locked or grouped copper is read only. Curved tracks can be deleted but not moved. Red rings mark copper that gets too close while you drag. Dragging does not avoid it.
- To edit several components together, choose **Select** and drag a box from an empty spot, press **Ctrl+A** for the whole view, or hold **Ctrl** or **Shift** and click each one. Then drag any of them to move them all. One Undo takes the whole move back. On the schematic **Ctrl+C** and **Ctrl+V** copy the group, and **Delete** removes it. The parts on a PCB come from the schematic, so copy and delete them there. Net labels do not move with a group on the schematic. Move them afterwards. In a text field, Ctrl+A still selects only that field's text.
- To pan while **Select** is on, hold the middle mouse button or choose **Pan**.
- Use Ctrl+Z and Ctrl+Y across both views. Up to 100 undo entries are kept, also with an unsaved draft after a restart. The **ERC** tab checks the saved root only. Use **Design checks** for the draft.

## Configure AI chat

Offline commands are a local parser and templates. Examples include **build an LED circuit**, **build an RC filter**, **add resistor R3 at 80 60**, **connect R1.2 to C1.1**, **move TP3 to 30 28**, **rotate TP3** and **route TP1.1 to TP2.1**. Move and rotate use the active view. Start with a blank sheet for templates.

For free-form chat choose **AI chat → Setup**, enter a trusted Chat Completions URL, model ID and optional bearer key, then choose **Use this model**. The default local endpoint is http://127.0.0.1:11434/v1/chat/completions with model qwen2.5-coder:7b. Supply a model installed on your server. No server, weights or credentials are included. System curl is required. Remote URLs require HTTPS. Endpoint query strings are unsupported.

Session settings stay in this window. Clear them in Setup. Alternatively set CIRCUITFORGE_AI_URL, CIRCUITFORGE_AI_MODEL and optionally CIRCUITFORGE_AI_KEY before launching and select **AI model** in chat. Launch credentials are only used with the launch endpoint. Opening another project resets chat to Offline commands.

AI mode sends the prompt, up to six recent turns and limited project data to the selected service. This includes values, coordinates, library pins, pad nets, up to 45 footprints and symbols each, recent wires and proposed routes. Consider confidentiality before enabling it. Select relevant items or mention references on large designs. The model returns a JSON plan of up to 64 actions. It can add and connect parts, set values, move or rotate parts, use templates and route between pads. An unsupported action cancels the turn. Review the resulting geometry and Changes panel. Model replies are untrusted. Only the user can run checks and export from this chat workflow.

## A first PCB edit

1. The included Tiny Tapeout board opens with C21 selected. Scroll to zoom around the pointer. Drag with the middle mouse button or the **Pan** tool to pan. Press F to fit the board. Click a reference or use / to search by reference or value. The target icon centers the selection. Click a net or a pad to highlight its connections. Escape clears the highlight.
2. Choose **Open project → Probe** for a small safe example. With TP3 selected, enter X 30 and Y 28 in the inspector and click **Apply position**. You can also drag the footprint with the select tool. The grid controls snapping. Ctrl+Z and Ctrl+Y undo and redo changes.
3. Click **Save project**. It checks the draft and saves it in place. Errors are listed and stay in the status bar until they are fixed. Without edits, **Design checks** inspects the saved board.
4. Move TP1 to X 20 and Y 23, then run checks. KiCad reports a missing connection, and export stays disabled. Expand **Design checks** with the arrow and click a new error to center its first reported item. Ctrl+Z reverses the move.
5. For your own saved project use **Open project** and choose a .kicad_pcb or its matching .kicad_pro. Use a dedicated folder containing the project, its local libraries and rules. The parent must be writable. Files stored outside the project are external dependencies. Save changes in KiCad before loading them here.

Use **ERC** for the matching saved root schematic. This separate diagnostic checks electrical rules across sheets. ERC runs on schematic edits, DRC on PCB edits. DRC compares the original and proposed board with the same project settings and zone refill. Existing errors can remain. Added, changed or ambiguous errors are listed after a save and block manufacturing. Warnings and exclusions remain visible. The panel lists up to 80 candidate findings plus all new errors. Validation can take a minute on large projects.

## Saving with errors

Saving never waits for a finished design. **Save project** and an agent's commit run the KiCad checks and then save, also with DRC errors, ERC errors or open connections. The status bar then shows, for example, **Saved project with 5 errors and 12 open connections**, and Design checks lists them. The agent gets the same list and has to tell you what is left. Undo takes a save back.

- **Manufacturing stays strict.** The manufacturing ZIP needs a board without errors and open connections.
- **A save is still refused** if KiCad cannot read the result, if the files changed on disk in the meantime, or if a draft changes a board outline you asked for and you did not agree.
- After an undo, or after a change outside CircuitForge, the status bar shows no count until the next save. Run **Design checks** to see the errors.

## Files that change while a project is open

CircuitForge looks at the project folder every two seconds. When another program or an agent changes the design and you have no unsaved edits, the project reloads by itself and keeps your view. With unsaved edits it asks first: a message offers **Discard my edits and reload**, and nothing is thrown away until you click it. Files that are not part of the design, such as notes, do not affect an unsaved draft.

While KiCad builds the model, a panel shows the current step and the time that has passed. If the 3D view cannot open the board, it says why and offers **Try again**.

## Review an agent proposal

Agents check and commit their own transactions through CLI or MCP. The workspace shows each draft and commit while the agent works. Proposals staged in the workspace itself, such as shove or a fabrication profile, are read-only: save or reject them. Configure approval of agent commits in the host.

## Boundaries

- PCB poses can move or rotate up to 128 unlocked, ungrouped front or back footprints per draft on board revisions 20241229 and 20260206. Footprints defining board edges are read-only. The draft API moves footprints only. The workspace adds the matching track edits. Rotation excludes footprints containing zones, text boxes, groups or dimensions. The 3D tab reads the saved board only. Orbit by dragging, zoom with the wheel and pan with right-drag. **Parts** hides the component models. **See-through** fades the board and hides the solder mask to show inner copper. The first view of a saved board runs KiCad, which can take about a minute on a large board while the rest of the app keeps responding. Later views use a cache of up to 512 MB in `%LOCALAPPDATA%\CircuitForge\kicad-10.0\board-3d`, which is safe to delete. Paths to older KiCad model libraries are matched to the installed KiCad 10 models. The status shows how many parts have no model; hover it for their references. Choose PCB or Schematic to return.
- The schematic editor supports the root and individually referenced direct child files beside it. Nested directories, repeated instances, alternate symbol bodies, complex graphics and mirrored symbols have limited support. The sheet and board must have matching basenames for root checks. Labels are generated from references. Some graphics, text, custom pads, slots and complex outlines are simplified or omitted. The renderer joins nearly coincident outline endpoints for display. Cached zone fills disappear while a local edit is pending. Checked drafts refill zones in KiCad and store the result.
- The GUI reads saved files. Unsaved edits in other applications are invisible. Drafts live in the window until exported. Closing or refreshing can lose them. Keep the local session URL private. After five minutes without session traffic the local server exits.
- The example design is the Tiny Tapeout demo from KiCad 10.0.8, under samples/TinyTapeout/LICENSE.txt. Some libraries and fonts are missing here. KiCad substituted fonts during testing. Treat findings as environment dependent. A pass does not certify manufacturing or electrical correctness.
- On Linux, use native storage with atomic no-replace rename support. Windows drives mounted through WSL may reject export. For headless use, run circuitforge --serve followed by the board path and open the private local URL. The Linux file dialog uses zenity. Manual path entry works independently.

See PHASE2.md for the command interface and test details.

## Development build and manufacturing files

The root CircuitForge.exe and both ZIPs include these features (repackaged 16 December 2026). three.js 0.180.0 (MIT) is vendored in ui/vendor/three and embedded in the executable, so the 3D tab works offline in any extracted copy; no CIRCUITFORGE_THREE_DIR or node_modules is needed.

## Ground and power zones

Add copper pours with `cf_draft.zones` in the source build. Each zone names a resolved net, one copper layer, a closed outline and an explicit clearance:

```json
{
  "net": "GND",
  "layer": "B.Cu",
  "outline": [[12000000,12000000], [108000000,12000000], [108000000,78000000], [12000000,78000000]],
  "clearance_nm": 300000,
  "pad_connection": "thermal",
  "thermal_gap_nm": 500000,
  "thermal_bridge_nm": 500000,
  "min_thickness_nm": 250000,
  "priority": 0,
  "islands": "remove",
  "name": "GND"
}
```

Only `net`, `layer`, `outline` and `clearance_nm` are required. The outline is a simple polygon with 3 to 256 points and no repeated closing point. KiCad applies the larger of `clearance_nm` and the net class or custom rule clearance. `pad_connection` is `thermal` (spokes across a relief gap), `solid` (pads merge into the fill) or `none` (pads are cut out and need their own copper). `islands` is `remove` (KiCad's default) or `keep`. Up to 32 zones per draft. Two zones of different nets that overlap on one layer must have different priorities. Otherwise the draft is refused before KiCad runs.

CircuitForge writes the outline and settings only. KiCad computes the fill: the draft runs `kicad-cli pcb drc --refill-zones --save-board` on a scratch copy and copies only the resulting fill polygons back into the candidate, matched by zone UUID. The candidate digest, the workspace view, the MCP image and a committed or manufactured board therefore carry the real fill. The usual DRC comparison then runs with refill. Any PCB draft on a board that already has zones refills them too, because moved parts and new tracks change the fill.

Read `validation.zones`. Each zone lists its net, layer, clearance, pad connection, filled region count, area in mm², kept islands and fill regions that touch no pad, via or track of the zone net. Warnings are `empty_fill`, `islands_kept` (KiCad also reports `isolated_copper` warnings) and `unconnected_fill`. KiCad marks an island only when another region of the same zone is connected, so a zone touching nothing at all fills silently. The `unconnected_fill` check catches that case. It checks pad and via centres, their inscribed copper extent and track segments. Isolated or unconnected regions count as errors and block manufacturing unless the specific zone explicitly uses `keep`. Review apparent false positives around unusual pad geometry and thermal reliefs. Zone copper counts as a connection, so `validation.unrouted` can reach 0 with no tracks on the zone net. Thermal spokes cross the pad centre on both axes, and relief gaps sit at the pad corners. No zone editing tool exists in the workspace yet, and existing zones cannot be changed or removed through the API.

Look in Library for default packages and pin maps. The LED and diode have cathode K on 1 and anode A on 2. Battery and polarized capacitor use 1 positive and 2 negative. The design checks flag suspected reversals across direct battery connections or paths through resistors and fuses. This advisory check cannot infer general circuit behavior. Saved legacy definitions can retain their old labels.

Save your routed design. With no draft changes, select **Manufacturing ZIP** in the inspector. Keep the sibling .circuitforge receipts with the project. A board finished in KiCad can be exported as well. Choose extra files if you need them: PDF, STEP, IPC-2581 or ODB++. If the checks find points that need your judgement, CircuitForge lists them first and records what you accept in `Review.json`. The operation reruns KiCad DRC with schematic parity and ERC on an isolated snapshot, and requires no errors or reported missing connections. Both mask, silk and paste layers must be enabled. It produces a new ZIP beside the project, then asks where to save a copy (cancel keeps only the copy beside the project; **Save a copy…** in the receipt asks again). A ZIP made by an agent through cf_manufacture stays beside the agent's project. Review the Gerbers, drills, BOM, positions, warnings and ignored rules. Positions use mm and include both sides. DNP parts are excluded from assembly CSVs. Actual parts, fabrication rules and assembly conventions still need review.

## Large boards and your own fabrication rules

- A KiCad step stops after 600 seconds. Set `CIRCUITFORGE_KICAD_TIMEOUT_S` (5 to 7200) for very large boards. A running check shows its step and time, and **Cancel** stops it without saving.
- Reports of the unchanged saved board are kept for 24 hours and reused. Files larger than 8 MB that are not part of the design, and folder links, are left out of checks and listed when the project opens.
- Checks accept KiCad 10.0.8 and later 10.0.x versions. Versions newer than 10.0.9 show a notice.
- Add your manufacturer's rules in `%LOCALAPPDATA%\CircuitForge\fab-profiles.json`. All six rules are required, in mm:

```json
{"profiles": [{
  "id": "my_fab_4layer", "name": "My manufacturer", "copper_layers": 4, "finish": "ENIG",
  "source": "Address of the rules page and the date you read it",
  "rules_mm": {"min_track_width": 0.1, "min_clearance": 0.1, "min_through_hole_diameter": 0.2,
    "min_via_annular_width": 0.1, "min_via_diameter": 0.4, "solder_mask_min_width": 0.1}
}]}
```

## Watch an agent work

When an agent drops a draft or pauses, its last draft stays on screen, marked as not saved. **Show saved project** returns to your project so you can edit.

There is nothing to switch on. When an agent works on the open project, an **Agent working** badge appears and the workspace shows its drafts and commits. It is view only from the agent's first change until about 20 seconds after its last call. If a call never finishes, that takes up to 3 minutes. Opening another project ends it at once. Reading calls show the badge but leave editing on. Unsaved edits, open proposals and the 3D view are never replaced. Save or discard them to see the agent's changes.

- A strip under the badge shows the steps: **Parts**, **Schematic**, **Placement**, **Routing** and **Final check**. A step counts as done once its draft is saved, and Undo takes that back. Routing stays in progress while connections are open. A blocked step says why. Point at it to read all the reasons.
- Each MCP call appears in Activity (library reads, placed parts with values, wires, footprints picked by cf_layout, explicit placement counts for layouts and drafts, check results, unrouted count, polarity warnings, commits, manufacturing).
- Placement appears as soon as cf_layout completes. While KiCad checks a draft, the workspace can show the provisional schematic or copper. Wait for the checked draft event before relying on the result. Open Design checks for clickable layer changes, drill dimensions and routing warnings.
- A staged cf_draft is shown read-only from its transaction candidate, on the schematic for sheet edits and on the PCB for layout, routes, moves or zones. 3D stays off for uncommitted drafts.
- Zone drafts show their dashed outline first, then KiCad's fill once the refill finishes, before DRC completes. Agent views turn the Zones layer on. Design checks lists each zone with its fill and warnings. Click a zone row to center it.
- The workspace tracks the version the agent is on (each event carries its board path). A commit or undo moves to the output; if the agent restarts on the original or another version of the same project, the workspace switches there. This view-only move may go to any version of the open project (original folder or its exports) and nothing outside it; cf_open keeps its forward-only rule. 3D works on committed versions.
- When the agent stops with an uncommitted draft on screen, the workspace returns to the saved project.

The MCP server appends JSON lines for tool calls and progress events to `agent-feed.jsonl` in the project's `.circuitforge` store (rotated at 4 MB). It holds tool names, references, library names, values, counts, check results and paths, never file contents or keys. A single replaceable agent-preview.json beside the feed holds display geometry for live placement and checking. Treat that cache as project data. The feed is display only; transactions and their checks stay authoritative. Only events for projects sharing that store are shown.


## Component values and properties (source build)

Open `target/release/circuitforge.exe` and load `samples/Blank/Blank.kicad_pcb`. Choose Schematic, then Library and place a capacitor. Select it and enter `0.1uF` in Auto mode, or type `100` and choose nF. Check the preview for `100n`. A bare number in Auto means base units, so `100` alone means 100 farads. Expand Properties, enter X7R, 16V and an MPN, then click Set. Undo and Redo restore the value and properties together. Save as usual.

Library > Draft BOM groups the loaded schematic by value, footprint and MPN. It counts distinct references per group and omits DNP and non-BOM parts. Repeated sheets, unresolved references and variants can affect counts. Use the KiCad-generated BOM.csv in the manufacturing ZIP for review. A starter layout copies the fields from the saved netlist. Use Update PCB for an explicit synchronization preview.

Ratings use strings such as 250mW, 1A, 5%, and -40..85 (degrees Celsius). Datasheet accepts HTTP(S) links. Verify ratings against the manufacturer's data. Omitted fields stay unchanged. Clearing saved fields is not supported.

## Installed library search and placement (development build)

Run `target/release/circuitforge.exe`. Choose **Open project > New circuit**, then **Schematic > Library**. The 15 built-ins open without an index. The first **KiCad** search scans the installation. Subsequent searches reuse cached metadata. Each page contains up to 25 matches. Search terms match the library ID, name, description, keywords, value, value kind or default footprint. Combine terms with spaces. An exact ID ranks first. Pin count is the full symbol count across units, including common pins once. The kind filter recognizes common Device families and built-ins. Other parts have text values.

- Try `Device:C` with capacitance and 2 pins. Place the part, then enter `100nF` in the inspector. Generic numeric symbols such as R and C need a real value before checks.
- Search for `Amplifier_Operational:LM358`. Place units 1 and 2, then unit 3 for the supplies. The editor chooses the first matching reference missing that unit. A repeated unit starts another package when no existing reference can accept it. Inspect the reference and actual pin names before wiring.
- For `MCU_ST_STM32F0:STM32F030F4Px`, select alternate functions below the placement button before clicking Place. The pin functions list shows the definition for the selected unit. The inspector on the sheet shows the chosen functions.
- Place `power:GND` or `power:VCC` on pins or wire ends. KiCad resolves global nets by the power symbols. A power label alone does not guarantee the rail is driven.
- **Project** inspects embedded definitions on saved sheets. **Board** locates existing footprints. **Footprints** searches installed package names. Use the Properties selector to choose a checked footprint. Always verify the manufacturer drawing.

New placements go on the root sheet. Open Design checks and review the findings before saving. Existing projects can render the embedded symbols without the external library. Alternate pin choices and unit selection are placement options. The canvas simplifies symbol graphics and omits alternate body styles. Polarity warnings use explicit terminal names and known battery circuits. They cannot establish intent or voltage compatibility.

Point `KICAD10_SYMBOL_DIR` at the directory containing .kicad_sym files and `KICAD10_FOOTPRINT_DIR` at the directory containing .pretty folders to override discovery. Otherwise CircuitForge looks relative to the KiCad CLI and in standard Linux locations. The index lives under `CircuitForge/kicad-10.0` in LOCALAPPDATA or the Linux user cache. Set `CIRCUITFORGE_CACHE_DIR` to override its parent. Symbol paths, sizes and modification times and footprint directory metadata invalidate it. Only footprint names are cached. Cache write failures leave the in-memory index usable.

## Import a part that KiCad lacks

1. Download the part for KiCad from the manufacturer or a part site.
2. Open **Library → Import part** and choose the downloaded ZIP. Or choose the symbol file, the footprint file and a 3D model one by one. When the ZIP has several footprints of the part, a list lets you pick one. The plain name is usually the normal one, `-L` has less and `-M` more solder around the pads.
3. Compare the pin names with the datasheet. The table shows a pad for each pin, with mismatches first. **Import** stays off until the numbers match.
4. Click **Import**. The **Project** tab opens on the part, ready for **Place on schematic**.

CircuitForge copies the files into the project folder, links the symbol to its footprint and adds the library table rows. Your own files stay as they are, and unsaved edits are kept. A library name that is already in use is refused, so nothing is overwritten. KiCad converts older formats (`.lib` and old `.kicad_mod`). A footprint without a courtyard gets one around its pads. Files from other programs have to be converted in KiCad first.

### Change or delete an imported part

Open **Library → Project** and select the part.

- **Edit files…** replaces the symbol, the footprint or the 3D model. Choose only the files you want to change. A new 3D model is also set for parts that are already on the board. Each field also takes a ZIP.
- A new footprint is also drawn on the board, in the same place. Tracks stay as they are, so run **Design checks** afterwards.
- A symbol that is on a sheet is not replaced, because its pins would no longer fit the wires. Delete the part from the design first, or import the new files under another name.
- **Delete part…** works when nothing uses the part, including your unsaved draft.

The old files move to `.circuitforge/removed` in the project folder. Only parts that CircuitForge imported have these buttons.

## Replace a footprint

Select a part on the board or the schematic and click its **Footprint** in the inspector.

1. The list shows footprints whose pad numbers match the symbol. Tick **Search all installed footprints** to look beyond the symbol's usual list. Only the numbers are compared there, so check the pin order in the datasheet.
2. Click **Replace footprint**. **Linked PCB changes** opens with the result. The part keeps its place, side, turn and nets.
3. Save, then look at the tracks at the new pads. They are not moved.

Save or discard other board edits first. A locked or grouped part has to be unlocked in KiCad, and a part at an odd angle has to be turned to 0, 90, 180 or 270 degrees.

## Placement advice

Run **Placement advice…** from the command list. It sorts the parts of the saved board into connectors, power, noisy and sensitive ones, and lists noisy parts that are too close to sensitive ones. The review lists the same pairs.

On a board without tracks it also suggests free places for those parts and for decoupling capacitors that are far from their chip. **Move parts** makes that one draft edit. Connectors, locked parts and parts at the board edge stay. The groups are a guess from names, pin names and nets, so give nets clear names such as `ADC_IN` or `SW`.

## Autoroute

Click **Autoroute…** above the board, or run it from the command list, to route all open connections of the saved board without an agent.

- **Before:** save or discard your edits. Choose after how long the router has to stop, from 30 seconds to 10 minutes. It mostly ends much sooner.
- **Meanwhile:** a line shows the step, how many connections are made and the time. **Cancel** stops the router or the KiCad check, and nothing is changed.
- **After:** you see the tracks and the KiCad checks. **Save project** keeps them, **Reject routing** removes them. Connections that found no way stay open and are listed.
- Widths, gaps and via sizes come from the net classes. Saved tracks stay, unless they block a connection. Lock a track in KiCad to keep it in any case.
- Layers, planes, pairs and lengths can only be set by an agent or the command line, see [NATIVE-ROUTER.md](NATIVE-ROUTER.md).

## Copper pours

Click **Pour…** above the board. Choose the net, the layer, the gap to other nets and how pads join. **Fill whole board** covers the board up to its edge clearance. **Draw outline** lets you click the corners: **Enter** or a click on the first corner closes it, **Backspace** takes back the last one.

- **Select** a pour by its dashed edge. **Zones** has to be visible in the layer list. Where two pours share an edge, the layer chosen for routing wins.
- **Reshape** it by dragging a corner. Drag the middle of a side to add a corner, and drop a corner on the next one to remove it.
- The Inspector changes net, layer, gap, thinnest copper, pads, spokes and priority. **Delete** removes the pour. Undo and Redo work as for tracks.
- While a draft is open you see the area of changed pours. KiCad fills the copper when you save.
- Where pours of two nets overlap, a new smaller one gets the higher priority, so that the larger one goes around it.
- Pours with curves, holes or hatching, teardrops, rule areas and locked pours can only be changed in KiCad. A pour on several layers keeps them.
- Agents change saved pours with `copper.zones` and delete them with `copper.remove` in `cf_draft`.

## Simulation

Open the **Simulation** tab, or run **Simulate the circuit** from the commands. CircuitForge calculates the saved schematic at rest with the ngspice that KiCad installs: the voltage of each net, and the voltage, current and heat of each part. Nothing in the project files changes.

1. Nets whose name is a voltage, such as `+3V3`, supply it. Batteries supply their value. Switches count as closed.
2. Choose **Supplies and loads…** for what the schematic does not say: the voltage of `VBUS`, the current a chip takes, an output that is high, a diode voltage from the datasheet, or an open switch. The project keeps these entries.
3. Read the findings at the top. A part is reported when it is over its **Power**, **Voltage** or **Current** property. Without a stated rating, resistors are compared with the usual power of their size and LEDs with 20 mA. LEDs and polarized capacitors that are the wrong way round, and short circuits, are reported too.

Resistors, diodes, LEDs, NPN and PNP transistors, switches, fuses, coils and batteries are calculated with simple models. Chips, MOSFETs and Zener diodes are not. **Not simulated** names them, and a value that they could change says so. What is plugged into a connector is unknown, so state the current of its pin. **Assumed** lists every assumption. Treat the values as estimates. There are no signals over time.

Agents use `cf_inspect` with `query: simulate` and `conditions`. The final review runs the same calculation and adds its findings to the list.

## Straighten tracks

An agent that works out its own path can leave tracks that climb in tiny steps. They connect, but look rough and are hard to edit.

- **Agent tracks** are made plain by themselves when the agent sends them. The result names them under `validation.straightened`. With `straighten:false` the agent keeps its points.
- **Saved tracks:** run **Straighten tracks…** from the command list. You see the checked result before you save. Agents use `cf_draft` with `straighten:true`.

Ends, vias and branches stay in place. A new piece keeps the board's clearance to everything else, or at least the distance the steps had. Locked and grouped tracks, arcs, curves made of short pieces and tracks you draw yourself are not changed. Steps without room for a plain track stay, and the review lists them.

## Pin types

ERC compares the electrical type of connected pins, such as Output or Power input. When a library gives a pin the wrong type, select the part on the schematic and choose **Pin types…** in the inspector.

- A change holds for all parts with the same symbol in this project. The library is not changed.
- It is an unsaved edit like any other: Undo takes it back, and **Save project** runs ERC with the new type.
- The last column shows the type in the library. Click it to go back.
- Use **Update PCB** afterwards, so that the board has the new type too.

Check the datasheet first, because a wrong type can hide a real error. The final review names every pin that differs from its library. Agents use `pin_types: [{pin:"U1.3", type:"passive"}]` in a sheet edit.

## Verified packages (17 December development build)

Select a symbol on a schematic, expand Properties and choose Footprint. Check the F.Fab outline estimate and minimum pad-center spacing, then click Set. A 0402 part needs careful assembly. Current source checks the installed .kicad_mod and allows several pads for one pin on the same net. It skips unnumbered non-plated holes and non-copper apertures. Check pin functions, polarity, land pattern and the manufacturer drawing yourself. An inherited library footprint can be unverified until checked. The template layout accepts 1 to 40 single-unit parts with connected or explicitly flagged unused pins on one sheet including installed parts with verified packages. Global power symbols are excluded from the board count.

## Linked PCB updates and batch edits


1. Open an exported CircuitForge layout and switch to Schematic. Select a symbol. Expand **Apply to more parts** and tick the other unlocked parts you want to edit. Change the value, package or properties. Choose parts with the same library ID for a shared footprint. Click **Set** once. Undo or redo the group together.
2. Choose **Update PCB** to check both files and review each change by reference. Hover a row for its schematic UUID. Check the old and new values, properties and packages and the number of unrouted connections. Close the dialog and inspect the issues. The canvas continues to show the current board until you save.
3. **Save project** keeps the update. A package swap keeps the footprint origin and rotation, which can leave tracks short of pads. CircuitForge does not reroute them. New open connections are listed. Route them afterwards.

The first synchronization path supports boards in format 20241229 made with the single-sheet starter layout, with at least one matching root UUID, one to forty connected single-unit parts, explicit pad numbering and quarter-turn poses. Existing linked parts use their saved positions. Newly added parts use starter positions and may conflict with existing geometry. Removal applies only to symbols explicitly removed in the same draft. Unknown board-only items remain untouched. Protected changes, including changes to locked, grouped or back-side footprints, are rejected. Sync cannot be combined with manual placement or routing in one transaction. Existing copper, zone outlines and unrelated footprints stay in place. KiCad may refill zones after geometry changes.

## Draft recovery (development build)

Pending edits are saved automatically shortly after each change, beside the project's transactions rather than inside the project. If the workspace closes or crashes, reopening the same project offers to restore the draft as a single undo step. If the project changed on disk since the draft was made, CircuitForge will not merge it: choose OK to discard it or Cancel to keep the file and pause autosave for that session. Exporting a checked copy keeps the draft, and the restore prompt then says where it was exported. Undo back to the saved state, or Discard all, removes the saved draft.
