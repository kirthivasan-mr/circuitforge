"""Use the routed regulator fixture (tests/fixture.py) as a disposable PCB."""

import lab  # noqa: F401
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from fixture import regulator

exe = Path(sys.argv[1]).resolve()
src = regulator(exe, sys.argv[2:])
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree(src.parent, root / "Linked") / src.name
sheet = board.with_suffix(".kicad_sch")
before = (board.read_bytes(), sheet.read_bytes())
print("Test root", root, flush=True)
server = subprocess.Popen(
    [exe, board, "mcp"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
    encoding="utf8",
)


def call(name, **args):
    server.stdin.write(
        json.dumps(
            dict(
                jsonrpc="2.0",
                id=1,
                method="tools/call",
                params=dict(name="cf_" + name, arguments=args),
            )
        )
        + "\n"
    )
    server.stdin.flush()
    result = json.loads(server.stdout.readline())["result"]["structuredContent"]
    assert "error" not in result, result
    return result


try:
    saved = call("inspect", query="sheet")
    symbols = {p["ref"]: p for p in saved["symbols"]}

    def change(ref, **fields):
        p = symbols[ref]
        return dict(
            dict(
                id=p["id"],
                reference=ref,
                lib=p["lib"],
                angle=int(p["angle"]),
                value=p["value"],
                xy=[round(x * 1e6) for x in p["xy"]],
            ),
            **fields,
        )

    def stage(parts, remove=None):
        data = call(
            "draft",
            revision=saved["revision"],
            sync_pcb=True,
            sheets=[dict(file=sheet.name, symbols=parts, remove=remove or [])],
        )
        print(
            "Diff",
            data["validation"]["pcb_diff"],
            "unrouted",
            data["validation"]["unrouted"],
            flush=True,
        )
        return data

    d = stage([change("R1", value="22k", properties=dict(MPN="TEST-22K"))])
    v = d["validation"]
    assert v["allowed"] and v["unrouted"] == 0 and len(v["pcb_diff"]) == 1, v
    assert v["pcb_diff"][0]["rotation"] == 90
    output = Path(
        call(
            "transaction",
            action="commit",
            transaction=d["transaction"],
            digest=d["digest"],
        )["output"]
    )
    assert (output / board.name).read_bytes() == before[0].replace(
        b'"4.7k"', b'"22k"'
    ).replace(b'"TEST-R1"', b'"TEST-22K"')
    d = stage(
        [
            change(
                "R1",
                footprint="Resistor_THT:R_Axial_DIN0207_L6.3mm_D2.5mm_P7.62mm_Horizontal",
            )
        ]
    )
    v = d["validation"]
    assert not v["allowed"] and v["unrouted"] > 0, v
    assert (
        v["pcb_diff"][0]["xy_nm"] == [38000000, 40000000]
        and v["pcb_diff"][0]["rotation"] == 90
    )
    candidate = root / ".circuitforge" / d["transaction"] / "candidate" / board.name

    def copper(text):
        return [
            line
            for line in text.splitlines()
            if line.strip().startswith(("(segment ", "(via ", "(zone "))
        ]

    assert copper(candidate.read_bytes().decode()) == copper(before[0].decode())
    assert call("transaction", action="abort", transaction=d["transaction"])["aborted"]
    d = stage(
        [change("C1", id=None, reference="C3", footprint=symbols["C1"]["footprint"])],
        [symbols["C1"]["id"]],
    )
    assert sorted(
        (e["action"], e["reference"]) for e in d["validation"]["pcb_diff"]
    ) == [("add", "C3"), ("remove", "C1")]
    assert call("transaction", action="abort", transaction=d["transaction"])["aborted"]
    assert before == (board.read_bytes(), sheet.read_bytes())
    print(
        "PASS UUID fields, swap, pose, unrouted gate, add/remove, original preservation"
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
