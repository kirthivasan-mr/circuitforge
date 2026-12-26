"""A part from the project's own library on a round board, checked by KiCad."""

from pathlib import Path
from agent_client import board, server, tool, nm

SYMBOL = """(kicad_symbol_lib (version 20241209) (generator "test")
 (symbol "DEMO22" (pin_names (offset 1.016)) (exclude_from_sim no) (in_bom yes) (on_board yes)
  (property "Reference" "U" (at 0 6.35 0) (effects (font (size 1.27 1.27))))
  (property "Value" "DEMO22" (at 0 -6.35 0) (effects (font (size 1.27 1.27))))
  (property "Footprint" "Mine:DEMO_SOT" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
  (property "Datasheet" "" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
  (property "Description" "Demo load switch" (at 0 0 0) (effects (font (size 1.27 1.27)) (hide yes)))
  (symbol "DEMO22_0_1" (rectangle (start -5.08 5.08) (end 5.08 -5.08)
   (stroke (width 0.254) (type default)) (fill (type background))))
  (symbol "DEMO22_1_1"
   (pin passive line (at -7.62 0 0) (length 2.54) (name "VIN" (effects (font (size 1.27 1.27)))) (number "1" (effects (font (size 1.27 1.27)))))
   (pin passive line (at 7.62 0 180) (length 2.54) (name "GND" (effects (font (size 1.27 1.27)))) (number "2" (effects (font (size 1.27 1.27)))))
  )))
"""
FOOTPRINT = """(footprint "DEMO_SOT" (version 20241229) (generator "test") (layer "F.Cu")
 (property "Reference" "REF**" (at 0 -2.2 0) (layer "F.SilkS") (effects (font (size 1 1) (thickness 0.15))))
 (property "Value" "DEMO_SOT" (at 0 2.2 0) (layer "F.Fab") (effects (font (size 1 1) (thickness 0.15))))
 (attr smd)
 (fp_rect (start -1.6 -1) (end 1.6 1) (stroke (width 0.05) (type solid)) (fill no) (layer "F.CrtYd"))
 (fp_rect (start -0.8 -0.6) (end 0.8 0.6) (stroke (width 0.1) (type solid)) (fill no) (layer "F.Fab"))
 (pad "1" smd rect (at -1 0) (size 0.8 1) (layers "F.Cu" "F.Paste" "F.Mask"))
 (pad "2" smd rect (at 1 0) (size 0.8 1) (layers "F.Cu" "F.Paste" "F.Mask")))
"""


def row(table, name, uri):
    path = board.with_name(table)
    text = path.read_text(encoding="utf8").rstrip()
    assert text.endswith(")")
    lib = f'(lib (name "{name}")(type "KiCad")(uri "${{KIPRJMOD}}/{uri}")(options "")(descr ""))'
    path.write_text(text[:-1] + lib + ")", encoding="utf8")


def commit(staged):
    v = staged.get("validation")
    assert v and v["allowed"], staged
    done = tool(
        "cf_transaction",
        action="commit",
        transaction=staged["transaction"],
        digest=staged["digest"],
    )
    assert "error" not in done, done
    # A pinned session writes a new folder. Continue there.
    opened = tool("cf_open", path=done["output"])
    assert "error" not in opened, opened
    return next(Path(done["output"]).glob("*.kicad_pcb"))


def library(**q):
    return tool("cf_inspect", query="library", **q)


try:
    # Every empty search says where to look next.
    assert "source kicad" in library(filter="DEMO22")["hint"]
    assert "sym-lib-table" in library(filter="DEMO22", source="kicad")["hint"]
    rev = library(filter="DEMO22")["revision"]
    part = dict(lib="Mine:DEMO22", value="DEMO22", angle=0)
    missing = tool(
        "cf_draft",
        revision=rev,
        sheets=[dict(file="Blank.kicad_sch", symbols=[dict(part, reference="U1", xy=nm(50.8, 50.8))])],
    )
    assert "sym-lib-table" in missing["error"], missing

    # The files and table rows an agent adds.
    board.with_name("Mine.kicad_sym").write_text(SYMBOL, encoding="utf8")
    pretty = board.with_name("Mine.pretty")
    pretty.mkdir()
    (pretty / "DEMO_SOT.kicad_mod").write_text(FOOTPRINT, encoding="utf8")
    row("sym-lib-table", "Mine", "Mine.kicad_sym")
    row("fp-lib-table", "Mine", "Mine.pretty")

    found = library(source="project", filter="DEMO22")
    assert found["symbols"][0]["verified_packages"] == ["Mine:DEMO_SOT"], found
    full = library(source="project", ids=["Mine:DEMO22"], full=True)["results"][0]
    assert len(full["symbols"][0]["pins_by_angle"]["0"]) == 2, full
    names = library(source="project", item="footprint", filter="demo")
    assert names["footprints"] == ["Mine:DEMO_SOT"], names
    packs = library(source="project", item="packages", symbol="Mine:DEMO22")
    assert [p["footprint"] for p in packs["packages"]] == ["Mine:DEMO_SOT"], packs

    # KiCad's plain M3 hole has no pins and no net.
    hole = dict(
        lib="Mechanical:MountingHole", value="MountingHole", angle=0,
        footprint="MountingHole:MountingHole_3.2mm_M3",
    )
    # Two of them in parallel, on nets VIN and GND.
    places = {f"U{i}": nm(50.8, 25.4 * i) for i in (1, 2)}
    labels = [
        dict(pin=f"{r}.{n}", text=net)
        for r in places
        for n, net in ((1, "VIN"), (2, "GND"))
    ]
    staged = tool(
        "cf_draft",
        revision=found["revision"],
        sheets=[
            dict(
                file="Blank.kicad_sch",
                symbols=[
                    dict(part, reference=r, xy=xy, footprint="Mine:DEMO_SOT")
                    for r, xy in places.items()
                ]
                + [
                    dict(hole, reference=f"H{i}", xy=nm(101.6, 25.4 * i))
                    for i in (1, 2, 3)
                ],
                labels=labels,
            )
        ],
    )
    commit(staged)

    # A 70 mm round board: a corner of the square around it is off the board.
    rev = tool("cf_inspect", query="summary")["revision"]
    size = dict(diameter_nm=70_000_000)
    pose = lambda r, x, y: dict(reference=r, x_nm=nm(x)[0], y_nm=nm(y)[0], rotation=0)
    off = tool("cf_layout", revision=rev, board=size, placements=[pose("U1", 14, 14)])
    assert "round board" in off["error"], off
    poses = [
        pose("U1", 40, 45), pose("U2", 50, 45),
        pose("H1", 45, 15), pose("H2", 71, 60), pose("H3", 19, 60),
    ]
    made = tool("cf_layout", revision=rev, board=size, placements=poses)
    assert made["edge_bbox_size_nm"] == [70_000_000] * 2, made
    made_board = commit(
        tool(
            "cf_draft", revision=rev, board=size, layout=made["digest"], placements=poses
        )
    )
    text = made_board.read_text(encoding="utf8")
    assert "gr_circle" in text and "gr_rect" not in text

    # The router keeps inside the circle.
    rev = tool("cf_inspect", query="summary")["revision"]
    v = tool("cf_draft", revision=rev, autoroute=dict(passes=3))["validation"]
    assert v["allowed"] and v["unrouted"] == 0, v

    # Default pour, clipped to the circle by KiCad, and a routed net.
    rev = tool("cf_inspect", query="summary")["revision"]
    staged = tool(
        "cf_draft",
        revision=rev,
        zones=[dict(net="/GND", layer="F.Cu", clearance_nm=250_000)],
        routes=[
            dict(net="/VIN", layer="F.Cu", width_nm=250_000,
                 points=[nm(39, 45), nm(39, 48), nm(49, 48), nm(49, 45)])
        ],
    )
    v = staged["validation"]
    assert v["unrouted"] == 0 and not v["blocking_findings"], v
    assert "geometry" in v, v
    commit(staged)
    zone = tool("cf_inspect", query="board")
    placed = {f["ref"]: f["xy_nm"] for f in zone["footprints"]}
    assert placed["H2"] == nm(71, 60) and len(placed) == 5, placed
    rev = tool("cf_inspect", query="summary")["revision"]
    # Sheet changes still reach a board with holes, and a hole can be added.
    synced = tool(
        "cf_draft",
        revision=rev,
        sync_pcb=True,
        sheets=[dict(file="Blank.kicad_sch", symbols=[dict(hole, reference="H4", xy=nm(101.6, 101.6))])],
    )
    change = synced["validation"]["pcb_diff"]
    assert [c["reference"] for c in change] == ["H4"], change
    review = tool(
        "cf_inspect", query="review", currents_a={"/VIN": 0.1, "/GND": 0.1}, power_w={"U1": 0, "U2": 0}
    )
    assert "error" not in review and "H1" not in str(review.get("todo")), review
    picture = tool("cf_inspect", query="image")
    assert "error" not in zone and "error" not in picture, picture
    rev = tool("cf_inspect", query="summary")["revision"]
    refit = tool("cf_draft", revision=rev, board={})
    assert "diameter_nm" in refit["error"], refit
    print("PASS project library part, mounting holes, round outline, clipped pour, sync")
finally:
    server.kill()
