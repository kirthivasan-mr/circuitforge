# Feasibility log · 2026-12-15

Windows x64, Rust and Cargo 1.100.1 (GNU, existing MSYS2 UCRT64 GCC), KiCad 10.0.8, Python 3.13, kicad-python 0.9.3, sexpdata 1.0.2. Rustup and KiCad installed per user via WinGet. Python wheels live under .lab/python only. The initial workspace was empty. The experiment uses the [KiCad Tiny Tapeout demo](https://github.com/KiCad/kicad-source-mirror/tree/10.0.8/demos/tiny_tapeout) under its [Apache 2.0 license](https://github.com/KiCad/kicad-source-mirror/blob/10.0.8/demos/tiny_tapeout/LICENSE.txt). No user board was used.

## What happened

* [Rust probe](move.rs) scanned a 4,541,774-byte board for one exact UUID and pose, changed one byte, refused to overwrite outputs and verified the readback. Scan and copy took about 12 ms on three runs, excluding I/O. This measures one fixed pattern, with no general parsing. The Python reader found 309 footprints and C21 pads on GND and +1V8. C21 started at (150.5, 60) mm, 180 degrees.
* [Live IPC](ipc.py) independently read 309 footprints, moved C21 on the test copy, dropped the pending change and read back x=150500000 nm. A second move was pushed and read back at 155500000 nm. Save-as created a board and project file in each export directory. Source board bytes stayed identical. Revert restored x=150500000. The editor was closed. Reverting a disposable document is distinct from undoing a human's latest action.
* The input format was 20241229. Even the untouched IPC export changed to 20260206 and 4,725,427 bytes. Control and candidate exports differed on line 487 only, from (at 150.5 60 180) to (at 155.5 60 180). Both reopened in the CLI. Each lacked the schematic files. Keep a full project manifest and compare against a control saved by the same backend.
* [DRC probe](check.py) used the same project basename, settings and zone refill for each run. The CLI returned 0 for all readable boards. [Recorded JSON](results.json) includes input hashes, durations, endpoint evidence and key differences. The direct candidate and repeat were byte-identical. CLI runs on valid direct copies took 10.012–13.275 seconds. The IPC exports took about 14 seconds each when checked concurrently.

| Error category | Original and IPC control | Moved and IPC candidate |
|---|---:|---:|
| Clearance | 8 | 8 |
| Shorting items | 3 | 4 |
| Overlapping courtyards | 8 | 9 |
| Footprint type mismatch | 1 | 1 |
| Solder mask bridge | 0 | 1 |
| Missing connections | 1 | 2 |

Only severity error is counted. The IPC CLI summaries across severities reported 763 versus 767 violations plus one versus two unconnected items. Fonts Liberation Mono and FreeMono were substituted. We fetched board, project, two schematics and license only. Full project libraries, custom configuration, ERC and schematic parity were outside these runs. These counts describe the local fixture, not the upstream design's quality.

**Failed hypothesis.** Sorting item UUIDs within each rule and comparing multisets gave five additions on one run and four on the same edited bytes on repeat. On Net-(C3-Pad1) the representative endpoint switched between J15 pad S2 and a track. The new C21 pad 2 disconnection appeared both times. Preserve both reports. Do not drop endpoint evidence or infer equivalence from a shared net name. Compare connected pad groups or report uncertainty.

**Failure cases.** Restoring original bytes recovered the baseline counts. Truncated input exited 3 with no report. [Failure probes](failures.py) gave zero violations and zero missing connections for an empty rectangular outline. Adding cf_unknown caused exit 3 with no report. A nonexistent IPC endpoint refused connection. Another process replacing a disk copy changed its digest. A writer exiting with code 9 left only the partial file. This establishes the limits of isolated staging. It does not exercise actual simultaneous GUI edits, disconnection during commit, a power loss, or semantic preservation across arbitrary designs.

## Reproduce from the workspace in PowerShell

Use a fresh .lab/editor directory for the editor test. The source files already exist locally. To reconstruct the fixture, download LICENSE.txt, tinytapeout-demo.kicad_pcb, tinytapeout-demo.kicad_pro, tinytapeout-demo.kicad_sch and rp2040.kicad_sch from the linked tag into .lab/source as raw bytes. The board digest is enforced by check.py. Keep the source unchanged. Run in a normal user terminal.

```powershell
$cli = "$env:LOCALAPPDATA\Programs\KiCad\10.0\bin\kicad-cli.exe"
python -m pip install --target .lab/python --only-binary=:all: kicad-python==0.9.3 sexpdata==1.0.2
rustc -O experiments/move.rs -o .lab/move.exe
.lab/move.exe .lab/source/tinytapeout-demo.kicad_pcb .lab/moved.kicad_pcb
python experiments/check.py $cli
python experiments/failures.py $cli
powershell.exe -NoProfile -File experiments/editor.ps1
# After first-run setup and board loading, with only this test editor active
python experiments/ipc.py
# In the printed output directory run this for control and candidate
& $cli pcb drc --refill-zones --all-track-errors --format json --severity-all -o drc.json control/tinytapeout-demo.kicad_pcb
```

The direct probe uses create-new semantics. Skip the initial move if .lab/moved.kicad_pcb already exists from this run. check.py refreshes results.json. Use distinct report paths for the two IPC checks. Editor setup uses the existing KiCad common settings as a template and enables IPC in an isolated config directory. Only use this script with the disposable project. Close the experiment editor after the revert.
