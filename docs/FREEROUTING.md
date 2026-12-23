# Historical Freerouting service experiment

**Superseded on 19 December 2026.** The client, service configuration and CLI adapter were removed. The launcher now opens the [native Rust router](NATIVE-ROUTER.md). The instructions below apply only to the previous build.

## Open the Windows development build

Open a placed, unrouted board. To repeat the trial, pass `target\fr-logger\placed\Smart-Environmental-Data-Logger.kicad_pcb` to the launcher or open that file from the application. This is the isolated, unrouted input. Use **Autoroute**, inspect both copper layers and Design checks, then export a separate copy or reject the proposal. The operation starts a read-only proposal and clears the in-memory undo history after success. Save important edits first.

Build with `cargo build --release --locked`. KiCad CLI is still required. The root executable, existing MCP registrations, Windows installer and older archives have not been replaced.

## Backend selection

All CircuitForge routing code is Rust. Freerouting performs the search externally. No Python, Java bridge or embedded Freerouting runtime is required by the Rust client.

- **REST service** uses [Freerouting API v1](https://github.com/freerouting/freerouting/blob/master/docs/API/API_v1.md). Set `CIRCUITFORGE_FREEROUTING_URL` to an existing endpoint ending in `/v1`. The default is `http://127.0.0.1:37864/v1`. Set `CIRCUITFORGE_FREEROUTING_PROFILE` to the provider profile UUID if required, otherwise a UUID is generated. Set `CIRCUITFORGE_FREEROUTING_KEY` in the process environment for bearer authentication. Never store the key in requests, project files or source.
- **Local CLI** takes precedence when `CIRCUITFORGE_FREEROUTING_CLI` names the native Freerouting executable. The launcher selects the local 2.6.0 CLI when neither backend variable is set and the tool is present. To use an API server, unset the CLI variable and set the URL. Routing runs in a transaction subfolder. No external process is needed after a CLI job finishes.
- **Remote service** requires HTTPS and explicit `CIRCUITFORGE_ALLOW_REMOTE_ROUTING=1`. Obtain permission first. DSN contains board geometry, positions, connectivity, keepouts and dimensions with anonymous component and net identifiers. Those data can still reveal the design. CLI and MCP calls do not prompt separately. No external service received the logger during testing.

## Draft protocol

Call `cf_inspect` for the revision, then `cf_draft` or the CLI `draft` operation.

```json
{"revision":"<saved revision>","autoroute":{"passes":3,"timeout_s":120}}
```

An empty options object defaults to five passes and 120 seconds. Limits are 1–100 passes and 1–600 seconds. Optional `width_nm` overrides the class width. For a new layout repeat the `cf_layout` digest and placements. Moves apply before routing. Optional new zones apply after routing and KiCad refills them. Keep sheet changes, PCB sync and explicit routes separate. The transaction retains `routing/board.dsn` and `routing/result.ses`. A service error triggers best-effort job cancellation. The CLI is killed on timeout.

Inspect `validation.autoroute`, `validation.route_feedback`, `validation.unrouted` and the KiCad findings. A remaining open connection blocks autoroute export even when it already existed. Only the reviewed digest can be committed. The SES importer emits separate through vias for branched nets. It widens neck-downs to at least the requested width before checking actual copper.

## Current scope

Use an unrouted two-layer board with a single rectangular outline, front footprints at quarter turns, one net class and no existing copper pours. Existing tracks, vias, arcs and arbitrary outlines are unsupported. This version routes all nets together. It cannot tune differential pairs or enforce separate power widths. Only the tested SES resolution of 1000 units per micrometre is accepted.

Circle pads are round. Ovals, roundrects and supported custom polygons use rectangular bounds. For rectangular pads extending from a footprint keepout, the router may target the exposed tip. The full KiCad pads and keepouts stay unchanged for DRC. Review these approximations, current capacity, return paths, EMI, thermal design, component ratings and manufacturing constraints separately.

## Logger verification on 19 December 2026

The saved 35-footprint candidate from transaction `a8d4ba3c12fcf1d941e9e6516dc402945cd3d4b0068ea52cbb998bd8f3739adc` was copied to `target/fr-logger/placed`. All 14 source files matched after testing. On Windows the Rust client used a temporary local Freerouting 2.6.0 REST server on loopback with three passes. Its test-only runtime and server are under `target/fr-service`. The native CLI also ran independently. Both routes reached zero open connections from 117 with 434 segments, 61 vias and 0.25 mm requested width. Four U4 pad access windows were used and four neck-downs were widened. An earlier narrow-width trial was rejected.

The service transaction `d73c012088fbf3e1461c470609c422fbbffbfa0e18d74326daffda903d17733a` produced a separate export. The routed project omits local editor state and the original MCP configuration. KiCad 10.0.8 found zero DRC errors, zero parity differences and zero ERC findings under the active settings. Two silkscreen edge warnings involve J1. The C3 reference overlaps C2 silkscreen and solder mask. Review the ignored rules in DRC and ERC. No hardware or fabrication verification.

## Regression commands

Run with a configured service or native CLI. The two existing MCP fixtures exercise autorouting when the test flag is enabled, abort the test drafts and continue their manual routing checks.

```powershell
$exe = "target\release\circuitforge.exe"
cargo fmt --all --check
cargo clippy --workspace --all-targets --release --locked -- -D warnings
cargo test --workspace --release --locked -- --include-ignored
$env:CIRCUITFORGE_TEST_AUTOROUTE = '1'
python tests/agent.py $exe
python tests/led.py $exe
python tests/autoroute.py $exe target/fr-logger/placed/Smart-Environmental-Data-Logger.kicad_pcb
```
