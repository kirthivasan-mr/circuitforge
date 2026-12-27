"""Mistakes of a real agent session, each answered in one round.

Usage: python tests/one_round.py [exe] [fresh output dir]
A draft with several wrong parts names all of them with packages that fit. An
amended draft replaces parts, labels and marks by name. Positions may count from
the corner of the board, and a list of one net replaces the whole board.
"""

from agent_client import board, server, tool, nm

FILE = board.with_suffix(".kicad_sch").name


def part(ref, lib, value, xy, **more):
    return dict(lib=lib, reference=ref, value=value, xy=xy, angle=0, **more)


def sheet(*symbols, **more):
    return [dict(file=FILE, symbols=list(symbols), **more)]


try:
    rev = tool("cf_inspect", query="summary")["revision"]
    header = "Connector_PinHeader_2.54mm:PinHeader_1x03_P2.54mm_Vertical"
    wrong = tool(
        "cf_draft",
        revision=rev,
        sheets=sheet(
            part("Y1", "Device:Crystal", "a crystal", nm(50.8, 50.8)),
            part("L1", "Device:L", "10uH", nm(76.2, 50.8), footprint="Inductor_SMD:L_Bourns_SRN6045"),
            part("JP1", "Connector_Generic:Conn_01x02", "Boot", nm(101.6, 50.8), footprint=header),
            part("R1", "Device:R", "10k", nm(127, 50.8), footprint="Resistor_SMD:R_0603_1608Metric"),
        ),
    )["error"]
    print(wrong)
    assert wrong.startswith("4 mistakes in the parts"), wrong
    for text in ["Y1: invalid value", "has no footprint L_Bourns_SRN6045", "JP1 package", "invalid reference JP1"]:
        assert text in wrong, text
    assert "R1" not in wrong, wrong
    assert wrong.count("Packages that fit: ") == 2, wrong
    assert "PinHeader_1x02_P2.54mm_Vertical" in wrong, wrong

    # A board without parts does not stop a sheet that asks for a sync.
    r = [part(f"R{i}", "Device:R", "10k", nm(50.8 + 25.4 * i, 50.8), footprint="Resistor_SMD:R_0603_1608Metric") for i in (1, 2)]
    labels = [dict(pin="R1.1", text="OLD"), dict(pin="R1.2", text="MID"), dict(pin="R2.1", text="MID"), dict(pin="R2.2", text="GND")]
    first = tool("cf_draft", revision=rev, sync_pcb=True, sheets=sheet(*r, labels=labels, no_connect=[]))
    assert "error" not in first, first
    assert "cf_layout" in first["validation"]["pcb_sync"], first["validation"]

    # The same names replace what the draft had, without a drop.
    r[0]["value"] = "4k7"
    better = tool(
        "cf_draft",
        revision=rev,
        amend=dict(transaction=first["transaction"]),
        sheets=sheet(r[0], labels=[dict(pin="R1.1", text="GND")] + labels[1:]),
    )
    assert "error" not in better, better
    gone = tool("cf_draft", revision=rev, amend=dict(transaction=better["transaction"], drop=dict(symbols=["R9"])))
    assert "R1, R2" in gone["error"], gone
    done = tool("cf_transaction", transaction=better["transaction"], action="commit", digest=better["digest"])
    assert "error" not in done, done
    assert "error" not in tool("cf_open", path=done["output"])

    saved = tool("cf_inspect", query="sheet", filter=FILE)
    names = {s["ref"]: s["value"] for s in saved["symbols"] if s["ref"].startswith("R")}
    assert names["R1"].startswith("4.7k") or names["R1"].startswith("4k7"), names

    rev = tool("cf_inspect", query="summary")["revision"]
    size = dict(width_nm=30_000_000, height_nm=20_000_000)
    at = [dict(reference=f"R{i}", x_nm=x, y_nm=8_000_000, rotation=0) for i, x in ((1, 8_000_000), (2, 18_000_000))]
    refused = tool("cf_layout", revision=rev, placements=at, board=size)
    assert 'origin:"board"' in refused["error"], refused
    layout = tool("cf_layout", revision=rev, placements=at, board=size, origin="board")
    assert "error" not in layout, layout
    placed = layout["placements"]
    assert placed[1]["x_nm"] - placed[0]["x_nm"] == 10_000_000 and placed[0]["x_nm"] > 8_000_000, placed
    draft = tool("cf_draft", revision=rev, layout=layout["digest"], placements=placed, board=size)
    assert "error" not in draft, draft
    done = tool("cf_transaction", transaction=draft["transaction"], action="commit", digest=draft["digest"])
    assert "error" not in tool("cf_open", path=done["output"])

    one = tool("cf_inspect", query="board", filter="R1")
    assert [f["ref"] for f in one["footprints"]] == ["R1"], one
    both = tool("cf_inspect", query="board", filter="/MID")
    assert len(both["footprints"]) == 2, both
    assert "no part or net" in tool("cf_inspect", query="board", filter="NOPE")["error"]
    print("PASS one round per mistake")
finally:
    server.stdin.close()
    server.wait(timeout=20)
