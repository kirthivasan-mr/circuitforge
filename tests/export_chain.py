"""Exercise 30 actual checked commits, including a legacy parent, on Windows."""

import lab  # noqa: F401
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
src = shutil.copytree("samples/Probe", root / "Probe")
legacy = shutil.copytree(src, root / ("Probe" + ".cf-export-1234567890abcdef" * 2))
exe = Path(sys.argv[1]).resolve()
server = subprocess.Popen(
    [exe, src, "mcp"], text=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE
)


def call(tool, **args):
    print(
        json.dumps(
            dict(
                id=1,
                jsonrpc="2.0",
                method="tools/call",
                params=dict(name="cf_" + tool, arguments=args),
            )
        ),
        file=server.stdin,
        flush=True,
    )
    return json.loads(server.stdout.readline())["result"]["structuredContent"]


try:
    assert "revision" in call("open", path=str(legacy))
    current = legacy
    seen = set()
    for i in range(30):
        inspect = call("inspect", query="footprints", filter="TP3")
        (part,) = inspect["items"]
        d = call(
            "preview",
            id=part["id"],
            revision=inspect["revision"],
            x_nm=30000000 + (i % 2) * 1000000,
            y_nm=28000000,
        )
        assert d.get("validation", {}).get("allowed"), str(d)[:600]
        args = dict(action="commit", transaction=d["transaction"], digest=d["digest"])
        out = call("transaction", **args)
        assert "output" in out, out
        receipt = out["receipt"]
        assert Path(receipt["parent"]).samefile(current)
        assert (
            receipt["transaction"] == args["transaction"]
            and receipt["digest"] == args["digest"]
        )
        assert call("transaction", **args)["replayed"]
        current = Path(out["output"])
        assert current.name.count(".cf-export-") == 1 and current not in seen
        seen.add(current)
        if i == 0:
            sibling = call("transaction", **dict(args, action="undo"))["output"]
        assert call("open", path=str(current))["revision"] == d["digest"]
        assert "error" in call("open", path=str(legacy))
        assert "error" in call("open", path=sibling)
        print(i + 1, current.name, flush=True)
    print("PASS 30 checked commits, replay, legacy, sibling and reverse rejection")
finally:
    server.stdin.close()
    server.wait(timeout=10)
