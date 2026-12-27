"""A pour that tracks cut into pieces is joined with one ready fix.

Usage: python tests/split_pour.py [exe] [fresh output dir]
A track runs across the whole ground pour between two capacitors. The fix of the
split_pour advisory goes back as it is, by amend. KiCad must then find no open
connection and no rule error, and the advisory must be gone.
"""

from agent_client import server, tool, nm

MM = 1_000_000


def split(draft):
    assert "error" not in draft, draft
    return [a for a in draft["validation"]["advisories"] if a["kind"] == "split_pour"]


def commit(d):
    assert d["validation"]["allowed"], d
    out = tool("cf_transaction", transaction=d["transaction"], digest=d["digest"], action="commit")
    return tool("cf_open", path=out["output"])["revision"]


try:
    data = tool("cf_inspect", query="library", full=True)
    cap = next(d for d in data["symbols"] if d["lib"] == "CircuitForge:Capacitor")
    parts, wires, poses = [], [[], []], []
    for i in range(2):
        xy, ref = nm(101.6, 63.5 + 25.4 * i), f"C{i + 1}"
        parts.append(dict(id=None, reference=ref, lib=cap["lib"], value="100n", angle=0, xy=xy))
        for wire, pin in zip(wires, cap["pins_by_angle"]["0"]):
            wire.append([x + d for x, d in zip(xy, pin["offset_nm"])])
        poses.append(dict(reference=ref, rotation=0, x_nm=50 * MM, y_nm=(25 + 40 * i) * MM))
    sheet = dict(file="Blank.kicad_sch", symbols=parts, wires=wires)
    rev = commit(tool("cf_draft", revision=data["revision"], sheets=[sheet]))
    layout = tool("cf_layout", revision=rev, placements=poses)
    args = dict(revision=rev, layout=layout["digest"], placements=poses, board=dict(width_nm=100 * MM, height_nm=70 * MM))
    a, b = layout["pads"]["footprints"]
    pad = {p["number"]: p for p in a["pads"]}
    other = {p["number"]: p for p in b["pads"]}
    gnd, signal = pad["1"]["net"], pad["2"]["net"]
    line = lambda *points: dict(net=signal, layer="F.Cu", width_nm=300_000, points=list(points))
    cut = [line(pad["2"]["xy_nm"], other["2"]["xy_nm"]), line(nm(11, 45), nm(109, 45))]
    plane = [nm(12, 12), nm(108, 12), nm(108, 78), nm(12, 78)]
    pour = lambda layer: dict(net=gnd, layer=layer, outline=plane, clearance_nm=300_000)

    for layers, tracks in ((["F.Cu"], True), (["F.Cu", "B.Cu"], False)):
        broken = tool("cf_draft", routes=cut, zones=[pour(l) for l in layers], **args)
        found = split(broken)
        assert broken["validation"]["unrouted"] > 0 and len(found) == 1, broken["validation"]
        fix = found[0]["fix"]["copper"]
        print(found[0]["message"])
        assert found[0]["net"] == gnd and "left" not in found[0], found
        assert fix["vias"] and bool(fix["tracks"]) == tracks, fix
        assert any("split_pour" in t for t in broken["improve"]), broken["improve"]
        joined = tool("cf_draft", revision=rev, amend=dict(transaction=broken["transaction"]), copper=fix)
        assert not split(joined), joined["validation"]["advisories"]
        v = joined["validation"]
        assert v["unrouted"] == 0 and v["allowed"] and not joined.get("errors"), v
    print("PASS")
finally:
    server.stdin.close()
    server.wait(20)
