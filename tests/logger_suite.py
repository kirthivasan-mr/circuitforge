"""End-to-end routing suite on disposable copies of the environmental logger.

1. full:     three net classes, arbitrary outline with cutouts, automatic
             GND/+3V3 planes, USB pair and CC1 length on four layers.
2. off-grid: replace part of the routed board with hand-placed off-grid and
             arc copper, then route incrementally and keep it verbatim.
3. shove:    draw a track through routed copper and shove what it displaces.

Every stage runs the application's checked draft (KiCad DRC, ERC parity and
connectivity) and commits only a clean result. Usage:
    python tests/logger_suite.py <circuitforge.exe> [stage ...]
"""
import json
import math
import re
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from kicad_sexp import field, kids, parse  # noqa: E402

exe = Path(sys.argv[1]).resolve()
stages = sys.argv[2:] or ["full", "offgrid", "shove"]
suite = Path("output/Routing-Suite").resolve()
review = suite / "review"
review.mkdir(parents=True, exist_ok=True)
name = "Smart-Environmental-Data-Logger"
ITEM = re.compile(r'\((?:segment|arc|via) [^\n]*?\(uuid "[^"]+"\)\)')


def invoke(board, operation, payload=None):
    args = [str(exe), str(board), operation]
    if payload is not None:
        job = review / f"job-{operation}.json"
        job.write_text(json.dumps(payload), encoding="utf8")
        args.append("@" + str(job))
    result = subprocess.run(args, capture_output=True, timeout=900)
    assert result.returncode == 0, result.stderr.decode(errors="replace")[-2000:]
    return json.loads(result.stdout)


def checked_draft(board, autoroute, label):
    revision = invoke(board, "inspect")["revision"]
    draft = invoke(board, "draft", {"revision": revision, "autoroute": autoroute, "accept": ["layers_added"]})
    v = draft["validation"]
    summary = {
        "label": label,
        "allowed": v["allowed"],
        "unrouted": v["unrouted"],
        "kicad": v.get("kicad"),
        "new_or_uncertain": v["new_or_uncertain"],
        "warnings_or_exclusions": v.get("candidate_warnings_or_exclusions"),
        "erc_new": (v.get("erc") or {}).get("new_or_uncertain"),
        "zones": v.get("zones"),
        "autoroute": v["autoroute"],
    }
    (review / f"{label}.json").write_text(json.dumps(summary, indent=1), encoding="utf8")
    assert v["allowed"] and v["unrouted"] == 0 and not v["new_or_uncertain"], json.dumps(
        {k: summary[k] for k in ["unrouted", "new_or_uncertain"]} | {"missed": v["autoroute"]["missed"]}
    )[:3000]
    out = invoke(board, "transaction", {"transaction": draft["transaction"], "digest": draft["digest"], "action": "commit"})
    return Path(out["output"]) / board.name, v["autoroute"]


def place(export, folder):
    """Move a committed sibling export into the suite folder."""
    target = suite / folder
    if target.exists():
        shutil.rmtree(target)
    shutil.move(str(export.parent), target)
    return target / export.name


def clone(folder, src_board):
    target = suite / folder
    if target.exists():
        shutil.rmtree(target)
    shutil.copytree(src_board.parent, target)
    return target / src_board.name


routed = suite / "Logger-Routed" / f"{name}.kicad_pcb"
if "full" in stages:
    subprocess.run([sys.executable, str(Path(__file__).with_name("logger_suite_input.py"))], check=True)
    board = suite / "Logger-Input" / f"{name}.kicad_pcb"
    rules = json.loads(Path(__file__).with_name("logger-suite-constraints.json").read_text())
    export, stats = checked_draft(board, {"passes": 12, "copper_layers": 4, "timeout_s": 300, "constraints": rules}, "full")
    routed = place(export, "Logger-Routed")
    text = routed.read_text(encoding="utf8")
    b = parse(text)
    zones = [(field(z, "net_name"), field(z, "layer")) for z in kids(b, "zone")]
    assert ("GND", "In1.Cu") in zones and ("+3V3", "In2.Cu") in zones, zones
    widths = {}
    nets = {k[1]: k[2] for k in kids(b, "net")}
    for s in kids(b, "segment"):
        widths.setdefault(nets[field(s, "net")], set()).add(float(field(s, "width")))
    assert widths["/VSYS"] == {0.3} and widths["VBUS"] == {0.3} and widths["/I2C_SDA"] == {0.25}, widths
    assert not any(field(s, "layer") in ("In1.Cu", "In2.Cu") for s in kids(b, "segment"))
    vias = {nets[field(v, "net")]: float(field(v, "size")) for v in kids(b, "via")}
    assert vias["GND"] == 0.5 and all(vias[n] == 0.6 for n in ("/VSYS", "VBUS", "/VBAT") if n in vias), vias
    edge = [g[0] for g in b if isinstance(g, list) and field(g, "layer") == "Edge.Cuts"]
    assert edge.count("gr_circle") == 2 and "gr_arc" in edge
    pair, cc1 = stats["constraints"]["pairs"][0], stats["constraints"]["lengths"][0]
    assert pair["skew_nm"] <= 50000 and abs(cc1["length_nm"] - 14_000_000) <= 50000
    print("full", json.dumps({k: stats[k] for k in ["segments", "vias", "misses_per_pass", "planes"]}))

if "offgrid" in stages:
    board = clone("Logger-OffGrid", routed)
    text = board.read_text(encoding="utf8")
    b = parse(text)
    nets = {k[2]: k[1] for k in kids(b, "net")}
    # Strip /I2C_SCL and replace a stretch from one pad with hand-drawn copper:
    # an off-grid 30 degree segment, an arc, then a stub ending off grid.
    code = nets["/I2C_SCL"]
    removed = [m.group() for m in ITEM.finditer(text) if f"(net {code})" in m.group()]
    assert removed
    for item in removed:
        text = text.replace(item, "")
    pads = []
    for f in kids(b, "footprint"):
        at = kids(f, "at")[0]
        ref = [p[2] for p in kids(f, "property") if p[1] == "Reference"][0]
        for p in kids(f, "pad"):
            if field(p, "net", 2) == "/I2C_SCL":
                pa = kids(p, "at")[0]
                ang = math.radians(-float(at[3]) if len(at) > 3 else 0)
                x, y = float(pa[1]), float(pa[2])
                pads.append((ref + "." + p[1], float(at[1]) + x * math.cos(ang) - y * math.sin(ang),
                             float(at[2]) + x * math.sin(ang) + y * math.cos(ang), field(p, "layers")))
    start = min(pads, key=lambda p: p[1])
    x0, y0 = start[1], start[2]
    x1, y1 = x0 - 1.7321 * 0.7, y0 - 0.7  # 30 degrees, 1.4 mm, off grid
    mx, my, x2, y2 = x1 - 0.41, y1 - 0.53, x1 - 0.5, y1 - 1.21
    x3, y3 = x2 - 0.0137, y2 - 0.8123
    new = [
        f'(segment (start {x0:.6f} {y0:.6f}) (end {x1:.6f} {y1:.6f}) (width 0.25) (layer "F.Cu") (net {code}) (uuid "0ff00000-0000-4000-8000-000000000001"))',
        f'(arc (start {x1:.6f} {y1:.6f}) (mid {mx:.6f} {my:.6f}) (end {x2:.6f} {y2:.6f}) (width 0.25) (layer "F.Cu") (net {code}) (uuid "0ff00000-0000-4000-8000-000000000002"))',
        f'(segment (start {x2:.6f} {y2:.6f}) (end {x3:.6f} {y3:.6f}) (width 0.25) (layer "F.Cu") (net {code}) (uuid "0ff00000-0000-4000-8000-000000000003"))',
    ]
    end = text.rindex(")")
    text = text[:end] + "\n " + "\n ".join(new) + "\n" + text[end:]
    board.write_text(text, encoding="utf8")
    before = set(ITEM.findall(text))
    export, stats = checked_draft(board, {"passes": 10, "timeout_s": 300, "constraints": {"auto_planes": True}}, "offgrid")
    after = set(ITEM.findall(export.read_text(encoding="utf8")))
    assert before <= after, "preserved copper changed"
    kept = stats["preserved"]
    assert kept["arcs"] == 1 and kept["off_grid"] >= 3, kept
    assert stats["planes"]["new_zones"] == 0 and all(p["fanouts"] == 0 for p in stats["planes"]["planes"]), stats["planes"]
    place(export, "Logger-OffGrid-Routed")
    print("offgrid", json.dumps({k: stats[k] for k in ["segments", "vias", "preserved", "planes"]}))

if "shove" in stages:
    board = clone("Logger-Shove", routed)
    text = board.read_text(encoding="utf8")
    b = parse(text)
    nets = {k[1]: k[2] for k in kids(b, "net")}
    # A straight F.Cu track for /SD_CS, drawn between its two pads, crosses
    # copper that must be shoved out of the way.
    code = [k for k, v in nets.items() if v == "/SD_CS"][0]
    removed = [m.group() for m in ITEM.finditer(text) if f"(net {code})" in m.group()]
    for item in removed:
        text = text.replace(item, "")
    board.write_text(text, encoding="utf8")
    ends = {}
    for f in kids(b, "footprint"):
        at = kids(f, "at")[0]
        ref = [p[2] for p in kids(f, "property") if p[1] == "Reference"][0]
        for p in kids(f, "pad"):
            if f"{ref}.{p[1]}" in ("U1.18", "J2.2"):
                pa = kids(p, "at")[0]
                ang = math.radians(-float(at[3]) if len(at) > 3 else 0)
                x, y = float(pa[1]), float(pa[2])
                ends[f"{ref}.{p[1]}"] = (round((float(at[1]) + x * math.cos(ang) - y * math.sin(ang)) * 1e6),
                                         round((float(at[2]) + x * math.sin(ang) + y * math.cos(ang)) * 1e6))
    a, z = ends["U1.18"], ends["J2.2"]
    # Leave the module pin straight down, jog 45 degrees onto the card pin's
    # column, then run straight through the routed area to the card pin.
    jog = a[1] + 1_500_000
    points = [list(a), [a[0], jog], [z[0], jog + abs(z[0] - a[0])], list(z)]
    shove = {"route": {"net": "/SD_CS", "layer": "F.Cu", "width_nm": 250000, "points": points}}
    export, stats = checked_draft(board, {"passes": 8, "timeout_s": 300, "shove": shove}, "shove")
    assert stats["ripped_segments"] + stats["ripped_vias"] > 0, stats
    final = export.read_text(encoding="utf8")
    assert f"(start {a[0] / 1e6:.6f} {a[1] / 1e6:.6f})" in final
    place(export, "Logger-Shove-Routed")
    print("shove", json.dumps({k: stats[k] for k in ["round", "ripped_segments", "ripped_vias", "shoved_nets"]}))
