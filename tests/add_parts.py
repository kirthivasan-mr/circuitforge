"""Add parts to a round board that already has mounting holes. The holes and the
outline stay, a PCB Edge connector goes to the circle, and parts that do not fit
are named instead of being put off the board."""

from pathlib import Path
from agent_client import board, server, tool, nm

FONT = "(effects (font (size 1.27 1.27)))"


def symbol(name):
    pins = "".join(
        f'(pin passive line (at {x} 0 {a}) (length 2.54) (name "{n}" {FONT}) (number "{n}" {FONT}))'
        for n, x, a in [("1", -7.62, 0), ("2", 7.62, 180)]
    )
    fields = "".join(
        f'(property "{k}" "{v}" (at 0 0 0) {FONT})'
        for k, v in [("Reference", "U"), ("Value", name), ("Footprint", f"Mine:{name}"), ("Datasheet", ""), ("Description", "")]
    )
    return f'(symbol "{name}" (exclude_from_sim no) (in_bom yes) (on_board yes) {fields} (symbol "{name}_1_1" {pins}))'


def footprint(name, w, h, extra=""):
    text = "".join(
        f'(property "{k}" "{v}" (at 0 0 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))'
        for k, v in [("Reference", "REF**"), ("Value", name)]
    )
    pads = "".join(
        f'(pad "{n}" smd rect (at {x} 0) (size 0.8 1) (layers "F.Cu" "F.Paste" "F.Mask"))' for n, x in [("1", -1), ("2", 1)]
    )
    return (
        f'(footprint "{name}" (version 20241229) (generator "test") (layer "F.Cu") {text} (attr smd) '
        f'(fp_rect (start {-w / 2} {-h / 2}) (end {w / 2} {h / 2}) (stroke (width 0.05) (type solid)) (fill no) (layer "F.CrtYd")) {extra} {pads})'
    )


EDGE = '(fp_text user "PCB Edge" (at 0 3) (layer "Dwgs.User") (effects (font (size 0.5 0.5) (thickness 0.1))))'
sizes = {"SMALL": (3.2, 2), "EDGE": (9, 8), "BIG": (60, 60)}
board.with_name("Mine.kicad_sym").write_text(
    '(kicad_symbol_lib (version 20241209) (generator "test")' + "".join(map(symbol, sizes)) + ")", encoding="utf8"
)
pretty = board.with_name("Mine.pretty")
pretty.mkdir()
for name, (w, h) in sizes.items():
    (pretty / f"{name}.kicad_mod").write_text(footprint(name, w, h, EDGE if name == "EDGE" else ""), encoding="utf8")
for table, uri in [("sym-lib-table", "Mine.kicad_sym"), ("fp-lib-table", "Mine.pretty")]:
    path = board.with_name(table)
    text = path.read_text(encoding="utf8").rstrip()
    path.write_text(
        text[:-1] + f'(lib (name "Mine")(type "KiCad")(uri "${{KIPRJMOD}}/{uri}")(options "")(descr "")))', encoding="utf8"
    )


def revision():
    return tool("cf_inspect", query="summary")["revision"]


def commit(staged):
    assert staged.get("validation", {}).get("allowed"), staged.get("blocked_by") or staged
    done = tool("cf_transaction", action="commit", transaction=staged["transaction"], digest=staged["digest"])
    assert "error" not in done, done
    assert "error" not in tool("cf_open", path=done["output"])
    return Path(done["output"])


def draw(symbols, **more):
    """Every part joins the nets A and B."""
    labels = [dict(pin=f"{s['reference']}.{n}", text=t) for s in symbols if s["lib"].startswith("Mine") for n, t in [("1", "A"), ("2", "B")]]
    return tool("cf_draft", revision=revision(), sheets=[dict(file="Blank.kicad_sch", symbols=symbols, labels=labels)], **more)


def part(kind, ref, x, y):
    return dict(lib=f"Mine:{kind}", footprint=f"Mine:{kind}", value=kind, reference=ref, angle=0, xy=nm(25.4 * x, 12.7 * y))


def pose(ref, x, y, rotation=0):
    return dict(reference=ref, x_nm=nm(x)[0], y_nm=nm(y)[0], rotation=rotation)


def places():
    return {f["ref"]: f["xy_nm"] for f in tool("cf_inspect", query="board")["footprints"]}


def inside(xy, half=0):
    return ((xy[0] / 1e6 - 45) ** 2 + (xy[1] / 1e6 - 45) ** 2) ** 0.5 + half <= 35


try:
    hole = dict(lib="Mechanical:MountingHole", value="MountingHole", angle=0, footprint="MountingHole:MountingHole_3.2mm_M3")
    commit(draw([dict(hole, reference=f"H{i}", xy=nm(25.4 * i, 25.4)) for i in (1, 2, 3)]))
    holes = [pose("H1", 45, 15), pose("H2", 71, 60), pose("H3", 19, 60)]
    circle = dict(diameter_nm=70_000_000)
    made = tool("cf_layout", revision=revision(), board=circle, placements=holes)
    commit(tool("cf_draft", revision=revision(), board=circle, layout=made["digest"], placements=holes))
    saved = places()

    # 20 small parts and an edge connector join the three holes.
    small = [part("SMALL", f"U{i}", 1 + i % 5, 4 + i // 5) for i in range(1, 21)]
    commit(draw([part("EDGE", "U50", 7, 4), *small]))
    rev = revision()
    wrong = tool("cf_layout", revision=rev, placements=[*holes, pose("U50", 45, 45)])
    assert "U50" in wrong["error"] and "bottom edge" in wrong["error"] and "larger" not in wrong["error"], wrong
    moved = tool("cf_layout", revision=rev, placements=[pose("H1", 45, 20)])
    assert "H1 already on the board" in moved["error"], moved
    other = tool("cf_layout", revision=rev, board=dict(width_nm=160_000_000, height_nm=160_000_000))
    assert "round board of 70 mm" in other["error"] and "ask the user" in other["error"], other
    laid = tool("cf_layout", revision=rev, spread=True, placements=[*holes, pose("U50", 45, 45), pose("U1", 45, 15), pose("U2", 45, 40)])
    assert "error" not in laid and "not_placed" not in laid, laid
    staged = tool("cf_draft", revision=rev, layout=laid["digest"], placements=laid["placements"])
    assert staged["validation"]["routing"] == "not routed" and staged["validation"]["unrouted"] > 0, staged
    commit(staged)
    now = places()
    assert len(now) == 24 and all(now[r] == xy for r, xy in saved.items()), now
    assert all(inside(xy, 1.6) for r, xy in now.items() if r[0] == "U" and r != "U50"), now
    # The connector's edge line, 3 mm below its origin, lies on the circle.
    x, y = (v / 1e6 for v in now["U50"])
    assert inside([(x + 4.5) * 1e6, (y + 3) * 1e6], -0.01) and not inside([x * 1e6, (y + 3.6) * 1e6]), now["U50"]

    # The outline that was asked for needs the user's word to change.
    rev = revision()
    square = dict(board=dict(width_nm=160_000_000, height_nm=160_000_000, origin=nm(0, 0)))
    blocked = tool("cf_draft", revision=rev, **square)
    assert not blocked["validation"]["allowed"] and "round board of 70 mm" in blocked["blocked_by"][0], blocked
    assert "accept" in blocked["next_step"], blocked
    refused = tool("cf_transaction", action="commit", transaction=blocked["transaction"], digest=blocked["digest"])
    assert "not saved" in refused["error"], refused
    agreed = tool("cf_draft", revision=rev, accept=["outline_changed"], **square)
    assert "outline_changed" not in str(agreed["validation"]["blocking_findings"]), agreed
    tool("cf_transaction", action="abort", transaction=agreed["transaction"])

    # Update PCB places a new part by itself, and says which one has no room.
    synced = draw([part("SMALL", "U21", 7, 6), part("BIG", "U22", 7, 7)], sync_pcb=True)
    v = synced["validation"]
    assert [c["reference"] for c in v["pcb_diff"]] == ["U21"] and v["not_placed"] == ["U22"], v
    assert inside(v["pcb_diff"][0]["xy_nm"], 1.6) and v["routing"] == "not routed", v
    commit(synced)
    left = tool("cf_layout", revision=revision())
    assert left["not_placed"] == ["U22"] and "smaller parts" in left["next_step"], left
    assert len(places()) == 25
    print("PASS parts added to a round board with holes, edge connector, kept outline, parts without room")
finally:
    server.kill()
