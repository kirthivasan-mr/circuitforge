"""Build the routing-suite variant of the placed logger: three net classes and
an arbitrary outline (rounded corners, chamfered notch, two mounting cutouts).
The placed original is copied, never modified."""
import json
import re
import shutil
import sys
from pathlib import Path

src = Path("output/Smart-Environmental-Data-Logger-Placed")
dst = Path(sys.argv[1] if len(sys.argv) > 1 else "output/Routing-Suite/Logger-Input")
if dst.exists():
    shutil.rmtree(dst)
shutil.copytree(src, dst)
name = "Smart-Environmental-Data-Logger"
pro = dst / f"{name}.kicad_pro"
settings = json.loads(pro.read_text(encoding="utf8"))
ns = settings["net_settings"]
default = ns["classes"][0]
ns["classes"] = [
    default,
    {**default, "name": "Power", "track_width": 0.3, "clearance": 0.15,
     "via_diameter": 0.6, "via_drill": 0.3, "priority": 0},
    {**default, "name": "Analog", "clearance": 0.2, "priority": 1},
]
ns["netclass_patterns"] = [
    {"netclass": "Power", "pattern": p} for p in ["VBUS", "/VSYS", "/VBAT", "/SW_L*"]
] + [{"netclass": "Analog", "pattern": p} for p in ["/NTC", "/ISET", "/ILIM"]]
pro.write_text(json.dumps(settings, indent=2), encoding="utf8")

pcb = dst / f"{name}.kicad_pcb"
text = pcb.read_text(encoding="utf8")
rect = re.search(r'\(gr_rect \(start 10 10\) \(end 110 80\).*?\(uuid "[^"]+"\)\)', text)
assert rect, "expected the placed 100 x 70 mm rectangle"
r, k = 2.0, 0.585786  # corner radius and arc midpoint inset for r = 2
lines = [
    ((12, 10), (50, 10)), ((50, 10), (52, 15)), ((52, 15), (68, 15)), ((68, 15), (70, 10)),
    ((70, 10), (108, 10)), ((110, 12), (110, 78)), ((108, 80), (12, 80)), ((10, 78), (10, 12)),
]
arcs = [
    ((108, 10), (110 - k, 10 + k), (110, 12)), ((110, 78), (110 - k, 80 - k), (108, 80)),
    ((12, 80), (10 + k, 80 - k), (10, 78)), ((10, 12), (10 + k, 10 + k), (12, 10)),
]
f = lambda p: f"{p[0]:.6f} {p[1]:.6f}"
items = [f'(gr_line (start {f(a)}) (end {f(b)}) (stroke (width 0.05) (type default)) (layer "Edge.Cuts") (uuid "e{i:07d}-0000-4000-8000-000000000000"))' for i, (a, b) in enumerate(lines)]
items += [f'(gr_arc (start {f(a)}) (mid {f(m)}) (end {f(b)}) (stroke (width 0.05) (type default)) (layer "Edge.Cuts") (uuid "a{i:07d}-0000-4000-8000-000000000000"))' for i, (a, m, b) in enumerate(arcs)]
items += [f'(gr_circle (center {x} 15) (end {x + 1.6} 15) (stroke (width 0.05) (type default)) (fill none) (layer "Edge.Cuts") (uuid "c{i:07d}-0000-4000-8000-000000000000"))' for i, x in enumerate([15, 105])]
pcb.write_text(text.replace(rect.group(), "\n ".join(items)), encoding="utf8")
print(dst)
