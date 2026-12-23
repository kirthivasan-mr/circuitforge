"""Stable routed regulator fixture for the PCB sync tests.

Usage from a test: board = regulator(exe, sys.argv[2:]).
An explicit board path wins. Otherwise target/fixtures/regulator is
reused, or rebuilt with tests/packages.py when it is missing.
"""

import subprocess
import sys
from pathlib import Path

HOME = Path("target/fixtures/regulator")


def find(root):
    boards = [
        d / "Blank.kicad_pcb"
        for d in Path(root).glob("Blank.cf-export-*")
        if d.is_dir()
        and (d / "Blank.kicad_pcb").exists()
        and "(footprint " in (d / "Blank.kicad_pcb").read_text(encoding="utf8")
    ]
    assert len(boards) == 1, boards
    return boards[0].resolve()


def regulator(exe, extra):
    if extra:
        return Path(extra[0]).resolve()
    if not any(HOME.glob("Blank.cf-export-*")):
        assert not HOME.exists() or not any(HOME.iterdir()), (
            f"{HOME} is incomplete; remove it to rebuild"
        )
        HOME.parent.mkdir(parents=True, exist_ok=True)
        print("Building fixture", HOME, flush=True)
        subprocess.run(
            [sys.executable, "tests/packages.py", str(exe), str(HOME)], check=True
        )
    return find(HOME)
