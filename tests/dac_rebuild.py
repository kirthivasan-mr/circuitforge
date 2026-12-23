"""Rebuild the routed DAC snapshot with anchored pours. Never touch the input."""

from pathlib import Path
import os, subprocess, shutil, sys, json, tempfile
from kicad_sexp import parse, kids, field

src = Path("tests/dac-snapshot")
dest = Path(sys.argv[1]).resolve()
assert not dest.exists(), dest
scratch = tempfile.TemporaryDirectory(dir=".lab")
out = Path(scratch.name).resolve() / "DAC"
cli = os.environ.get("CIRCUITFORGE_KICAD") or shutil.which("kicad-cli")
assert cli, "Set CIRCUITFORGE_KICAD to the KiCad 10 CLI"
shutil.copytree(src, out, ignore=shutil.ignore_patterns("*.kicad_prl", ".circuitforge"))
pcb = out / "Blank.kicad_pcb"
text = pcb.read_text(encoding="utf8")
# Star resistor R10 is at (58,60). Split between its pads.
text = text.split(" (zone (net 6)")[0]
text = text.replace("(start 10 10) (end 110 80)", "(start 17 22) (end 102.5 64)")
# J2 nose projects beyond the edge. Omit only the three external silk strokes.
jack = text.index('(footprint "Connector_Audio:')
nose = text.index("(fp_line\n\t\t(start -2.6 -8.6)", jack)
end = text.index("(fp_line\n\t\t(start 2.6 -6.1)", nose)
assert text[nose:end].count('(layer "F.SilkS")') == 3
text = text[:nose] + text[end:]
# Keep the local library and schematic consistent with the edge variant.
part = "Jack_3.5mm_CUI_SJ-3523-SMT_Horizontal"
library = (
    Path(cli).resolve().parents[1] / "share/kicad/footprints/Connector_Audio.pretty"
)
mod = (library / (part + ".kicad_mod")).read_text(encoding="utf8")
nose = mod.index("(fp_line\n\t\t(start -2.6 -8.6)")
end = mod.index("(fp_line\n\t\t(start 2.6 -6.1)", nose)
mod = mod[:nose] + mod[end:]
(out / "CircuitForge.pretty" / (part + "_Edge.kicad_mod")).write_text(
    mod.replace('"' + part + '"', '"' + part + '_Edge"'), encoding="utf8"
)


def edge(s):
    return s.replace("Connector_Audio:" + part, "CircuitForge:" + part + "_Edge")


text = edge(text)
sch = pcb.with_suffix(".kicad_sch")
sch.write_text(edge(sch.read_text(encoding="utf8")), encoding="utf8")
# Discard old copper. Re-place supply capacitors and route from the netlist.
text = text.split("\n(via (at")[0]
poses = {
    "C1": (50, 40),
    "C2": (52.2, 41),
    "C3": (51.7, 48),
    "C6": (64.4, 49),
    "C7": (66, 45.5),
    "C8": (64.1, 42.5),
    "C9": (61.5, 38.1),
}
for ref, (x, y) in poses.items():
    start = text.rindex('(footprint "', 0, text.index(f'(property "Reference" "{ref}"'))
    a = text.index("(at ", start)
    b = text.index(")", a)
    text = text[:a] + f"(at {x} {y} " + text[a:b].split()[-1] + text[b:]
    if ref in ("C2", "C6", "C8"):
        label = text.index(f'(property "Reference" "{ref}"', start)
        a = text.index("(at ", label)
        b = text.index(")", a)
        text = text[:a] + ("(at -3 0 90" if ref == "C2" else "(at 0 1.6 90") + text[b:]
# Stitch the analog star pad to B.Cu outside its solder mask opening.
text += ' (segment (start 58.775 60) (end 60 60) (width 0.25) (layer "F.Cu") (net 1) (uuid "ce21b21c-fcbb-4610-b7bd-85d653496daf"))\n'
text += ' (via (at 60 60) (size 0.6) (drill 0.3) (layers "F.Cu" "B.Cu") (net 1) (uuid "ba3aa342-b8e1-4e01-85d0-9e42dcf1ed42"))\n'
pcb.write_text(text + ")\n", encoding="utf8")


def cf(op, **args):
    proc = subprocess.run([sys.argv[2], pcb, op, json.dumps(args)], capture_output=True)
    if not proc.stdout:
        raise RuntimeError(proc.stderr.decode(errors="replace")[-500:])
    return json.loads(proc.stdout)


rev = cf("inspect", query="summary")["revision"]
zones = [
    dict(net="/" + name, layer="B.Cu", name=name + "_PLANE", clearance_nm=300000)
    for name in ["DGND", "AGND"]
]
d = cf("draft", revision=rev, autoroute=dict(passes=12, timeout_s=100), zones=zones)
v = d["validation"]
print(
    v["allowed"],
    v["unrouted"],
    v.get("manufacturing_issues"),
    v.get("blocking_findings"),
    v["new_or_uncertain"][:3],
    flush=True,
)
assert not v["zones"]["warnings"] and not v["geometry"]["oversized"]
assert v["allowed"] and not v["manufacturing_issues"] and v["unrouted"] == 0
receipt = cf(
    "transaction", transaction=d["transaction"], digest=d["digest"], action="commit"
)
shutil.copytree(receipt["output"], dest)
out = dest
pcb = out / "Blank.kicad_pcb"
for kind, task, design, opts in [
    ("pcb", "drc", pcb, ["--refill-zones", "--schematic-parity"]),
    ("sch", "erc", pcb.with_suffix(".kicad_sch"), []),
]:
    report = out.parent / (out.name + "-" + task + ".json")
    subprocess.run(
        [
            cli,
            kind,
            task,
            *opts,
            "--severity-all",
            "--format",
            "json",
            "-o",
            report,
            design,
        ],
        check=True,
    )
    data = json.loads(report.read_text(encoding="utf8"))
    issues = sum(
        (
            data.get(k, [])
            for k in ["violations", "unconnected_items", "schematic_parity"]
        ),
        [],
    )
    issues.extend(i for s in data.get("sheets", []) for i in s["violations"])
    assert not issues, issues[:4]
board = parse(pcb.read_text(encoding="utf8"))
assert len(kids(board, "footprint")) == 29
assert len(kids(board, "zone")) == 2 and all(
    kids(z, "filled_polygon") for z in kids(board, "zone")
)
for i in (1, 2):
    p = [float(field(f, "at", i)) for f in kids(board, "footprint")]
    edge = kids(board, "gr_rect")[0]
    assert float(field(edge, "end", i)) - float(field(edge, "start", i)) <= 2 * (
        max(p) - min(p)
    )
print("PASS 29 parts, both planes filled, compact outline, clean DRC, parity and ERC")
