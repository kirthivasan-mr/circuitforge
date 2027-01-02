"""A design stays inside KiCad's sheet: a schematic drawn far away moves to the
middle, a saved one gets a larger sheet, and the board lies in the middle of its own.

Usage: python tests/sheet_fit.py [exe]"""

import os
import re
import subprocess
import tempfile
from pathlib import Path

from build_examples import Session, nm

A4, A3 = (297, 210), (420, 297)
lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", lab, flush=True)


def paper(text):
    return re.search(r'\(paper "(\w+)"(?: ([\d.]+) ([\d.]+))?', text).groups()


def places(text):
    """Symbols and wire ends of the sheet, without the library part of the file."""
    start = end = text.index("(lib_symbols")
    depth = 0
    for m in re.finditer(r'"(?:[^"\\]|\\.)*"|[()]', text[start:]):
        depth += {"(": 1, ")": -1}.get(m.group(), 0)
        if not depth:
            end = start + m.end()
            break
    body = text[end:]
    found = re.findall(r"\((?:at|xy) (-?[\d.]+) (-?[\d.]+)", body)
    return [(float(x), float(y)) for x, y in found]


def inside(points, size):
    return all(10 < p[i] < size[i] - 10 for p in points for i in (0, 1))


def part(ref, lib, value, x, y, angle=0):
    return dict(lib="CircuitForge:" + lib, reference=ref, value=value, xy=[nm(x), nm(y)], angle=angle)


def outline(s, name):
    text = (s.root / f"{name}.kicad_pcb").read_text(encoding="utf8")
    kind, w, h = paper(text)
    lo, hi = re.search(r"\(gr_rect\s*\(start ([\d. ]+)\)\s*\(end ([\d. ]+)\)", text).groups()
    lo, hi = [[float(v) for v in p.split()] for p in (lo, hi)]
    assert kind == "User", kind
    for i, side in enumerate((float(w), float(h))):
        assert abs(lo[i] - (side - hi[i])) < 0.01 and lo[i] > 40, (lo, hi, w, h)
    return lo, hi


def draw(s, name):
    # private.py sets it for a KiCad in LOCALAPPDATA, CI for its own.
    kicad = os.environ["CIRCUITFORGE_KICAD"]
    for kind in ("sch", "pcb"):
        extra = [] if kind == "sch" else ["--layers", "F.Cu,F.SilkS,Edge.Cuts", "--mode-single"]
        out = lab / (name + "-" + kind + ("" if kind == "sch" else ".pdf"))
        subprocess.run([kicad, kind, "export", "svg" if kind == "sch" else "pdf", "-o", out, *extra, s.root / f"{name}.kicad_{kind}"], check=True, capture_output=True)


s = Session(lab, "Fit")
try:
    outline(s, "Fit")
    # The template can be drawn anywhere, here far outside A4.
    edit = dict(
        file="Fit.kicad_sch",
        symbols=[part("BT1", "Battery", "3V", 508, 406.4, 270), part("R1", "Resistor", "330", 546.1, 393.7), part("D1", "LED", "Red", 584.2, 406.4, 90)],
        connect=[{"from": "BT1.1", "to": "R1.1"}, {"from": "R1.2", "to": "D1.2"}, {"from": "D1.1", "to": "BT1.2", "via": [[nm(584.2), nm(431.8)], [nm(508), nm(431.8)]]}],
    )
    made = s.tool("cf_draft", revision=s.revision(), sheets=[edit])
    fit = made["validation"]["sheets_fitted"][0]
    assert fit["paper"] == "A4" and all(v % 2540000 == 0 for v in fit["moved_nm"]), fit
    assert "new positions" in made["next_step"]
    s.save(made)
    text = (s.root / "Fit.kicad_sch").read_text(encoding="utf8")
    assert paper(text)[0] == "A4" and inside(places(text), A4), places(text)

    # The board that is made from it is in the middle too.
    rev = s.revision()
    laid = s.tool("cf_layout", revision=rev)
    s.save(s.tool("cf_draft", revision=rev, layout=laid["digest"]))
    print("board", outline(s, "Fit"), flush=True)

    # A saved drawing is not moved. Its sheet grows when a part goes further right.
    x, y = next(p for p in places(text))
    more = dict(file="Fit.kicad_sch", symbols=[part("R9", "Resistor", "1k", 355.6, 101.6)], no_connect=["R9.1", "R9.2"])
    made = s.tool("cf_draft", revision=s.revision(), sheets=[more])
    fit = made["validation"]["sheets_fitted"][0]
    assert fit["paper"] == "A3" and fit["moved_nm"] == [0, 0], fit
    s.save(made)
    text = (s.root / "Fit.kicad_sch").read_text(encoding="utf8")
    assert paper(text)[0] == "A3" and inside(places(text), A3) and (x, y) in places(text)
    draw(s, "Fit")
    print("PASS new drawing moved into its sheet, saved one keeps its place on a larger sheet, board in the middle", lab)
finally:
    s.close()
