"""Run the workflow tests, several at a time, as CI does. Needs KiCad 10 and Chrome.

Usage: python tests/run.py [--exe PATH] [--jobs N] [--shard I/N] [name ...]

Without names it runs every test in TESTS. Logs are in .lab/logs. The exit code
is 1 when a test fails. --shard 2/3 runs the second of three equal parts."""

import argparse
import os
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# Longest first, so that the shards and the workers end at about the same time.
# Tests joined with > run one after the other, because they share a board.
TESTS = """
sync>sync_ui add_parts led>quality_ui agent studio neat_sheet save_errors follow pin_types
straight_ui footprint_ui autoroute_ui steps_ui copper_ui round_custom vias final_review
split_pour vias_ui catalog quality select_ui sheet_fit import_part part_tracks_ui catalog_ui
wiring examples one_round packages tutorial_ui placement pours_ui drafts reload_ui workspace
zones sheet_text_ui part_moves export_chain live_project onboarding_ui mcp viewer simulate_ui
agents_ui export components new_project reliability
""".split()
# Not run here, and why. A new script has to go in one of the two lists.
LEFT_OUT = {
    "agent_client": "helper",
    "editor_wait": "helper",
    "fixture": "helper",
    "kicad_sexp": "helper",
    "lab": "helper",
    "private": "helper",
    "run": "this file",
    "build_examples": "writes samples/Examples",
    "package": "builds the release files",
    "package_samples": "builds the release files",
    "installer": "needs Inno Setup and the release files",
    "windows_package": "needs the release files",
    "host": "needs an installed Codex",
    "review": "a tool, its caller chooses the step",
    "reference_board": "a benchmark",
    "autoroute": "needs a placed board, autoroute_ui covers the button",
    "manufacturing": "needs a board, led uses its checks",
    "quality_legacy": "needs an older board",
    "upgrade_kicad10": "needs an older design",
    "logger_copper": "needs the logger board",
    "logger_repair": "needs the logger board",
    "logger_suite": "needs the logger board",
    "logger_suite_input": "needs the logger board",
}
LIMIT = 900
LOGS = Path(".lab/logs")


def more(name):
    """Arguments after the program."""
    if name == "viewer":
        return ["samples/Examples/USB-C 3.3 V supply/USB-C 3.3 V supply.kicad_pcb"]
    if name in ("led", "quality_ui"):
        made = Path(".lab/made-by-led")
        if name == "led":
            # A new folder each time: an earlier run is never mixed in.
            made = Path(f"{made}-{os.getpid()}")
            return [str(made)]
        boards = [
            b.parent
            for b in Path(f"{made}-{os.getpid()}").rglob("Blank.kicad_pcb")
            if ".circuitforge" not in b.parts and "(segment" in b.read_text(encoding="utf8")
        ]
        return [str(max(boards, key=lambda b: b.stat().st_mtime))]
    return []


def run(chain):
    done = []
    for name in chain.split(">"):
        start = time.monotonic()
        log = LOGS / f"{name}.log"
        try:
            command = [sys.executable, f"tests/{name}.py", str(exe), *more(name)]
        except ValueError:
            log.write_text("The test before this one left no board", encoding="utf8")
            done.append((name, "no board", 0))
            continue
        with log.open("wb") as out:
            p = subprocess.Popen(command, stdout=out, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env)
            try:
                code = p.wait(LIMIT)
            except subprocess.TimeoutExpired:
                # The test may have a server and a browser of its own.
                if sys.platform == "win32":
                    subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], capture_output=True)
                p.kill()
                p.wait()
                code = f"stopped after {LIMIT} s"
        took = time.monotonic() - start
        print(f"{'ok  ' if code == 0 else 'FAIL'} {name:16} {took:5.0f} s", flush=True)
        done.append((name, code, took))
    return done


options = argparse.ArgumentParser()
options.add_argument("--exe", default="target/release/circuitforge.exe")
options.add_argument("--jobs", type=int, default=3)
options.add_argument("--shard", default="1/1")
options.add_argument("names", nargs="*")
options = options.parse_args()
exe = Path(options.exe).resolve()
assert exe.is_file(), f"Build the program first: {exe} is missing"
known = {n for c in TESTS for n in c.split(">")}
unlisted = {f.stem for f in Path("tests").glob("*.py")} - known - LEFT_OUT.keys()
assert not unlisted, f"Add these to TESTS or LEFT_OUT in tests/run.py: {sorted(unlisted)}"
LOGS.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, PYTHONIOENCODING="utf-8")
# Some tests call KiCad themselves and need to know where it is, as in CI.
local = Path(os.environ.get("LOCALAPPDATA", ""), "Programs/KiCad/10.0/bin/kicad-cli.exe")
if local.is_file():
    env.setdefault("CIRCUITFORGE_KICAD", str(local))
part, parts = map(int, options.shard.split("/"))
assert 1 <= part <= parts, "--shard needs a part of the whole, such as 2/3"
chosen = options.names or TESTS[part - 1 :: parts]
start = time.monotonic()
with ThreadPoolExecutor(options.jobs) as pool:
    results = [r for rows in pool.map(run, chosen) for r in rows]
bad = [r for r in results if r[1] != 0]
for name, code, _ in bad:
    text = (LOGS / f"{name}.log").read_text(encoding="utf8", errors="replace")
    lines = text.splitlines()
    # The end of a long trace says what went wrong, the part before it where.
    where = [x for x in lines[:-40] if "tests\\" in x or "tests/" in x or not x.startswith(" ")]
    print(f"\n=== {name}: {code}\n" + "\n".join([x[:300] for x in where[-20:]] + lines[-40:]))
print(f"\n{len(results) - len(bad)} of {len(results)} tests passed in {time.monotonic() - start:.0f} s")
sys.exit(1 if bad else 0)
