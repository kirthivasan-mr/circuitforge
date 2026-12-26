"""Local stdio MCP fixture shared by the two end-to-end builds."""

import lab  # noqa: F401
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

exe = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else "target/release/circuitforge" + (".exe" if sys.platform == "win32" else "")
).resolve()
root = (
    Path(tempfile.mkdtemp(dir=".lab")) if len(sys.argv) < 3 else Path(sys.argv[2])
).resolve()
print("Test root", root, flush=True)
board = shutil.copytree("samples/Blank", root / "Blank") / "Blank.kicad_pcb"
original = board.with_suffix(".kicad_sch").read_bytes(), board.read_bytes()
# LIVE: follow the project open in a workspace instead of naming a board.
LIVE = os.environ.get("CIRCUITFORGE_TEST_LIVE") == "1"
server = subprocess.Popen(
    [exe, "mcp"] if LIVE else [exe, board, "mcp"],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
    encoding="utf-8",
)
seq = 0
reply_bytes = 0
failed_calls = 0


def rpc(method, params=None):
    global seq, reply_bytes, failed_calls
    seq += 1
    server.stdin.write(
        json.dumps(dict(jsonrpc="2.0", id=seq, method=method, params=params or {}))
        + "\n"
    )
    server.stdin.flush()
    line = server.stdout.readline()
    reply_bytes += len(line.encode("utf-8"))
    reply = json.loads(line)
    assert reply["id"] == seq and "result" in reply, reply
    failed_calls += int(reply["result"].get("isError", False))
    return reply["result"]


def tool(name, **args):
    out = rpc("tools/call", dict(name=name, arguments=args))
    data = out["structuredContent"]
    print(
        name,
        args.get("query") or args.get("action") or "",
        "->",
        json.dumps(data)[:160],
        flush=True,
    )
    return data


MM = 1_000_000


def nm(*v):
    return [round(x * MM) for x in v]


def nets(data):
    return sorted(
        sorted(p["reference"] + "." + p["number"] for p in n["pins"])
        for n in data["items"]
    )

def check_autoroute(revision, layout):
    """Optional native router round trip without changing the manual route test."""
    if os.getenv("CIRCUITFORGE_TEST_AUTOROUTE") != "1":
        return
    draft = tool("cf_draft", revision=revision, layout=layout["digest"], autoroute={"passes": 3})
    assert "error" not in draft, draft
    result = draft["validation"]
    assert result["allowed"] and result["unrouted"] == 0, result
    assert result["autoroute"]["segments"] > 0
    assert tool("cf_transaction", action="abort", transaction=draft["transaction"])["aborted"]
    assert result["autoroute"]["backend"] == "native-rust"
    print("PASS native router", result["autoroute"], flush=True)

