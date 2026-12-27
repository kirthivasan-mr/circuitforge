"""Live release test. Run from project root with KiCad 10.0.8 installed."""

import lab  # noqa: F401
from pathlib import Path
import subprocess
import json
import sys
import shutil
import tempfile

exe = Path(
    sys.argv[1]
    if len(sys.argv) > 1
    else "target/release/circuitforge" + (".exe" if sys.platform == "win32" else "")
).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
board = shutil.copytree("samples/Probe", root / "Probe") / "Probe.kicad_pcb"
proc = subprocess.Popen(
    [exe, board, "mcp"], text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE
)


def rpc(method, **params):
    print(
        json.dumps(dict(jsonrpc="2.0", method=method, id=1, params=params)),
        file=proc.stdin,
        flush=True,
    )
    return json.loads(proc.stdout.readline())["result"]


def call(name, **kw):
    r = rpc("tools/call", name="cf_" + name, arguments=kw)
    print(name, r["structuredContent"], flush=True)
    return r["structuredContent"]


try:
    assert (
        "tools"
        in rpc(
            "initialize",
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo={"name": "test", "version": "1"},
        )["capabilities"]
    )
    print(
        '{"jsonrpc":"2.0","method":"notifications/initialized"}',
        file=proc.stdin,
        flush=True,
    )
    # Clients decide by these hints which calls need a closer look.
    hints = {t["name"][3:]: t["annotations"] for t in rpc("tools/list")["tools"]}
    assert [n for n, h in hints.items() if h["destructiveHint"]] == ["transaction"], hints
    assert [n for n, h in hints.items() if h["readOnlyHint"]] == ["validate"], hints
    assert not any(h["openWorldHint"] for h in hints.values()), hints
    assert {t["name"] for t in rpc("tools/list")["tools"]} == {
        "cf_inspect",
        "cf_draft",
        "cf_layout",
        "cf_open",
        "cf_preview",
        "cf_validate",
        "cf_transaction",
        "cf_manufacture",
    }
    for name, args in [
        ("inspect", {"offset": -1}),
        ("inspect", {"query": "unsupported"}),
        ("preview", {}),
        ("inspect", {"extra": 1}),
        ("unknown", {}),
    ]:
        assert "error" in call(name, **args)
    data = call("inspect", query="footprints", filter="TP1")
    # Tracks follow a moved part, so nothing comes loose. Left behind, they block.
    follow = call("preview", revision=data["revision"], id=data["items"][0]["id"], x_nm=20000000, y_nm=23000000)
    assert follow["validation"]["allowed"] and follow["validation"]["unrouted"] == 0, follow
    (fp,) = data["items"]
    test = call(
        "preview", revision=data["revision"], id=fp["id"], x_nm=20000000, y_nm=23000000, tracks="keep"
    )
    assert not test["validation"]["allowed"]
    assert any(
        x["type"] == "unconnected_items" for x in test["validation"]["new_or_uncertain"]
    )
    args = dict(transaction=test["transaction"], digest=test["digest"])
    assert test["validation"]["can_save"]
    assert call("transaction", action="abort", **args)["aborted"]
finally:
    proc.stdin.close()
    assert proc.wait(timeout=10) == 0
