"""Check the scratch DRC policy on a copy of an older generated board."""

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
pcb = shutil.copytree(sys.argv[2], root / "Legacy") / "Blank.kicad_pcb"
pro = pcb.with_suffix(".kicad_pro")
settings = json.loads(pro.read_bytes())
settings["board"]["design_settings"].setdefault("rule_severities", {})[
    "missing_courtyard"
] = "ignore"
pro.write_text(json.dumps(settings), encoding="utf8")
prefix, footprints = pcb.read_text(encoding="utf8").split('(footprint "', 1)
assert '(layer "F.CrtYd")' in footprints
pcb.write_text(
    prefix
    + '(footprint "'
    + footprints.replace('(layer "F.CrtYd")', '(layer "F.Fab")'),
    encoding="utf8",
)
saved = pcb.read_bytes(), pro.read_bytes()
result = subprocess.run(
    [exe, pcb, "inspect", json.dumps({"query": "validation"})], capture_output=True
)
assert result.returncode in (0, 3), result.stderr
v = json.loads(result.stdout)["validation"]
assert all(c["key"] != "missing_courtyard" for c in v["ignored_checks"]), v
assert any(
    i["type"] == "missing_courtyard" and i["severity"] == "error" for i in v["findings"]
), v
assert saved == (pcb.read_bytes(), pro.read_bytes())
print("PASS legacy missing courtyard errors, unchanged input")
