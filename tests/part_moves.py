"""Agent moves on the Probe sample: tracks follow, stay or join another layer,
parts flip, and a blocked draft is corrected with amend instead of sent again."""

import lab  # noqa: F401
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
board = shutil.copytree("samples/Probe", root / "Probe") / "Probe.kicad_pcb"
saved = board.read_bytes()
server = subprocess.Popen(
    [exe, board, "mcp"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
    encoding="utf-8",
)


def tool(name, **args):
    call = dict(jsonrpc="2.0", id=1, method="tools/call")
    call["params"] = dict(name=name, arguments=args)
    server.stdin.write(json.dumps(call) + "\n")
    server.stdin.flush()
    return json.loads(server.stdout.readline())["result"]["structuredContent"]


def candidate(draft):
    folder = next(root.rglob(draft["transaction"]))
    text = (folder / "candidate" / board.name).read_text(encoding="utf8")
    tool("cf_transaction", transaction=draft["transaction"], action="abort")
    return text


try:
    data = tool("cf_inspect", query="board")
    rev = data["revision"]
    first = data["footprints"][0]
    track = data["tracks"][0]
    x, y = first["xy_nm"]
    move = dict(revision=rev, id=first["id"], x_nm=x, y_nm=y - 3_000_000)

    # The track on TP1 follows by default. With keep it stays and the net opens.
    follow = tool("cf_draft", revision=rev, moves=[move])
    v = follow["validation"]
    assert v["allowed"] and v["unrouted"] == 0, v
    text = candidate(follow)
    assert f"{x / 1e6:g} {(y - 3_000_000) / 1e6:g}" in text.replace(".000000", "")

    keep = tool("cf_draft", revision=rev, moves=[dict(move, tracks="keep")])
    assert keep["validation"]["unrouted"] == 1, keep["validation"]
    assert not keep["validation"]["allowed"], keep["validation"]
    assert keep["blocked_by"], keep

    # Only the wrong item is replaced. Everything else comes from the refused draft.
    fixed = tool(
        "cf_draft",
        revision=rev,
        amend=dict(transaction=keep["transaction"], drop=dict(moves=[0])),
        moves=[move],
    )
    v = fixed["validation"]
    assert v["allowed"] and v["unrouted"] == 0, fixed
    candidate(fixed)

    # A flipped part is on the back, mirrored, and its front track no longer joins it.
    flip = tool(
        "cf_draft", revision=rev, moves=[dict(move, y_nm=y, flip=True, tracks="keep")]
    )
    assert flip["validation"]["unrouted"] == 1, flip["validation"]
    text = candidate(flip)
    part = next(f for f in text.split("(footprint ")[1:] if first["id"] in f)
    assert '"B.Cu"' in part and '"F.Cu"' not in part, part

    # The layer has to exist on the board, and the message says so.
    bad = tool(
        "cf_draft",
        revision=rev,
        routes=[
            dict(
                net=track["net"],
                layer="In1.Cu",
                width_nm=300000,
                points=[[x, y], [x + 1_000_000, y]],
            )
        ],
    )
    assert "In1.Cu" in bad["error"] or "layer" in bad["error"], bad
    assert board.read_bytes() == saved
finally:
    server.stdin.close()
    server.wait(15)
print("PASS agent moves: follow, keep, amend, flip, unknown layer")
