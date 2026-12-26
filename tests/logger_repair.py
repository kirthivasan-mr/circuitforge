"""Verify incremental routing on a disposable copy of the four-layer logger."""
import lab  # noqa: F401
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

exe, original = (Path(a).resolve() for a in sys.argv[1:3])
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree(original.parent, root / "repair") / original.name
source = original.read_bytes()
track = re.compile(rb'\(segment \(start [^\r\n]+?\(uuid "[^"]+"\)\)')
via = re.compile(rb'\(via \(at [^\r\n]+?\(uuid "[^"]+"\)\)')
# Drop a single section within the CC1 tune, keeping the two disconnected ends.
removed = [s for s in track.findall(source) if b'(net 3)' in s and b'(start 17.300000 70.700000)' in s]
assert len(removed) == 1
partial = source.replace(removed[0], b"")
keep_usb = "--keep-usb" in sys.argv[3:]
options = {"passes": 10}
if keep_usb:
    def retain(match):
        item = match.group()
        return item if b"(net 21)" in item or b"(net 22)" in item else b""
    partial = via.sub(retain, track.sub(retain, source))
    rules = json.loads(Path(__file__).with_name("logger-constraints.json").read_text())
    options["constraints"] = {"lengths": rules["lengths"]}
board.write_bytes(partial)


def invoke(operation, **payload):
    args = [str(exe), str(board), operation]
    if payload:
        args.append(json.dumps(payload, separators=(",", ":")))
    result = subprocess.run(args, capture_output=True, timeout=180)
    assert result.returncode == 0, result.stderr[-1200:]
    return json.loads(result.stdout)


draft = invoke("draft", revision=invoke("inspect")["revision"], autoroute=options)
check = draft["validation"]
assert check["allowed"] and check["unrouted"] == 0, check
stats = check["autoroute"]
# The report also counts arcs and off-grid items. Only these two matter here.
kept = {k: stats["preserved"][k] for k in ("segments", "vias")}
assert kept == {"segments": len(track.findall(partial)), "vias": len(via.findall(partial))}, stats
if not keep_usb:
    assert stats["segments"] == 1 and stats["vias"] == 0, stats
else:
    assert stats["segments"] > 100 and stats["preserved"]["vias"] >= 4, stats
out = invoke("transaction", transaction=draft["transaction"], digest=draft["digest"], action="commit")
repaired = (Path(out["output"]) / board.name).read_bytes()
assert original.read_bytes() == source and board.read_bytes() == partial
for pattern in (track, via):
    assert set(pattern.findall(partial)) <= set(pattern.findall(repaired))
if keep_usb:
    for pattern in (track, via):
        for item in set(pattern.findall(repaired)) - set(pattern.findall(partial)):
            assert b"(net 21)" not in item and b"(net 22)" not in item
else:
    def endpoints(segment):
        coords = re.findall(rb"\((?:start|end) ([^)]*)\)", segment)
        return sorted(coords)
    added = set(track.findall(repaired)) - set(track.findall(partial))
    assert len(added) == 1 and endpoints(added.pop()) == endpoints(removed[0])
print(json.dumps(dict(board=str(Path(out["output"]) / board.name), stats=stats)))
