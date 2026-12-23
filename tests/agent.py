"""An agent builds, lays out and routes a voltage divider through MCP alone.

Starts from the empty Blank project, uses only cf_* tool calls over stdio,
and checks the results from KiCad-backed transactions. Needs KiCad 10.0.8/10.0.9.
"""

from pathlib import Path
from agent_client import board, original, server, rpc, tool, nm, nets, check_autoroute

try:
    rpc(
        "initialize",
        dict(
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo=dict(name="agent-test", version="0"),
        ),
    )
    names = {t["name"] for t in rpc("tools/list")["tools"]}
    assert {
        "cf_inspect",
        "cf_draft",
        "cf_layout",
        "cf_open",
        "cf_transaction",
    } <= names, names
    rev = tool("cf_inspect", query="summary")["revision"]
    lib = {
        s["lib"]: s["pins_by_angle"]
        for s in tool("cf_inspect", query="library", full=True)["symbols"]
    }

    # Place parts and compute pin positions from the library offsets.
    parts = [
        ("R1", "CircuitForge:Resistor", "22k", nm(101.6, 68.58), 270),
        ("R2", "CircuitForge:Resistor", "10k", nm(101.6, 83.82), 270),
        ("J1", "CircuitForge:Header_3", "IN / OUT / GND", nm(132.08, 76.2), 0),
    ]
    pin = {}
    for ref, name, _, xy, angle in parts:
        for p in lib[name][str(angle)]:
            pin[ref + "." + p["number"]] = [
                xy[0] + p["offset_nm"][0],
                xy[1] + p["offset_nm"][1],
            ]
    symbols = [
        dict(id=None, lib=lib_id, reference=r, value=v, xy=xy, angle=a)
        for r, lib_id, v, xy, a in parts
    ]
    mid = nm(101.6, 76.2)
    corner_top, corner_bottom = nm(121.92, 63.5), nm(121.92, 88.9)
    outer = [
        [pin["R1.1"], corner_top],
        [corner_top, [corner_top[0], pin["J1.1"][1]]],
        [[corner_top[0], pin["J1.1"][1]], pin["J1.1"]],
        [pin["R2.2"], corner_bottom],
        [corner_bottom, [corner_bottom[0], pin["J1.3"][1]]],
        [[corner_bottom[0], pin["J1.3"][1]], pin["J1.3"]],
    ]

    def sheet(wires, junctions=()):
        return [
            dict(
                file="Blank.kicad_sch",
                symbols=symbols,
                wires=wires,
                remove=[],
                junctions=list(junctions),
            )
        ]

    # 1. A branch ending mid-wire without a split leaves J1.2 unconnected: blocked.
    bad = tool(
        "cf_draft",
        revision=rev,
        sheets=sheet(outer + [[pin["R1.2"], pin["R2.1"]], [mid, pin["J1.2"]]]),
    )
    assert (
        bad["validation"]["allowed"] is False
        and bad["validation"]["erc"]["allowed"] is False
    )
    assert tool("cf_transaction", transaction=bad["transaction"], action="abort")[
        "aborted"
    ]
    # 2. A junction on an unsplit wire would join its interior: refused outright.
    refused = tool(
        "cf_draft",
        revision=rev,
        sheets=sheet(outer + [[pin["R1.2"], pin["R2.1"]], [mid, pin["J1.2"]]], [mid]),
    )
    assert "junction" in refused["error"], refused
    # 3. Split at the branch with a junction: allowed.
    good = tool(
        "cf_draft",
        revision=rev,
        sheets=sheet(
            outer + [[pin["R1.2"], mid], [mid, pin["R2.1"]], [mid, pin["J1.2"]]], [mid]
        ),
    )
    assert good["validation"]["allowed"] is True, good["validation"]
    assert good["validation"]["erc"]["unrouted"] is None
    out = tool(
        "cf_transaction",
        transaction=good["transaction"],
        action="commit",
        digest=good["digest"],
    )["output"]
    assert tool("cf_open", path=out)["revision"] == good["digest"]
    connected = nets(tool("cf_inspect", query="connectivity"))
    assert connected == [
        ["J1.1", "R1.1"],
        ["J1.2", "R1.2", "R2.1"],
        ["J1.3", "R2.2"],
    ], connected
    placed = tool("cf_inspect", query="sheet")
    assert {s["ref"] for s in placed["symbols"]} == {"R1", "R2", "J1"}
    assert [
        p["xy_nm"] for s in placed["symbols"] if s["ref"] == "J1" for p in s["pins"]
    ][1] == pin["J1.2"]

    # 4. Starter layout, then route every net pad to pad.
    rev = good["digest"]
    layout = tool("cf_layout", revision=rev)
    check_autoroute(rev, layout)
    pads = {
        f["ref"] + "." + p["number"]: (p["xy_nm"], p["net"])
        for f in layout["pads"]["footprints"]
        for p in f["pads"]
    }
    print("pads", pads, flush=True)

    def route(a, b, *via_mm):
        (start, net), (end, other) = pads[a], pads[b]
        assert net == other, (a, b)
        return dict(
            net=net,
            layer="F.Cu",
            width_nm=250_000,
            points=[start, *(nm(*p) for p in via_mm), end],
        )

    routes = [
        route("J1.1", "R1.1", (27, 17.46), (41.19, 17.46), (44.19, 20.46)),
        route("J1.2", "R1.2", (28, 27), (47, 27)),
        route("R1.2", "R2.1"),
        route("J1.3", "R2.2", (27.5, 29.04), (66, 29.04)),
    ]
    # 5. Missing one net: KiCad reports an unconnected pair, so commit is blocked.
    partial = tool("cf_draft", revision=rev, layout=layout["digest"], routes=routes[:3])
    assert partial["validation"]["allowed"] is False
    assert partial["validation"]["unrouted"] == 1, partial
    assert any(
        f["type"] == "unconnected_items"
        for f in partial["validation"]["new_or_uncertain"]
    )
    blocked = tool(
        "cf_transaction",
        transaction=partial["transaction"],
        action="commit",
        digest=partial["digest"],
    )
    assert "rejected" in blocked["error"], blocked
    # 6. Fully routed: allowed, committed and reopened.
    done = tool("cf_draft", revision=rev, layout=layout["digest"], routes=routes)
    assert done["validation"]["allowed"] is True, done["validation"]
    assert done["validation"]["unrouted"] == 0, done
    out = tool(
        "cf_transaction",
        transaction=done["transaction"],
        action="commit",
        digest=done["digest"],
    )["output"]
    assert (
        tool("cf_open", path=str(Path(out) / board.name))["revision"] == done["digest"]
    )
    final = tool("cf_inspect", query="board")
    assert len(final["footprints"]) == 3 and len(final["tracks"]) == 11, len(
        final["tracks"]
    )
    # 7. Exports of other projects cannot be opened.
    assert (
        "only exports"
        in tool("cf_open", path=str(Path("samples/Probe/Probe.kicad_pcb").resolve()))[
            "error"
        ]
    )
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
    print(
        "PASS agent-built divider: schematic, ERC gate, junction guard, layout, routing, DRC gate, export chain"
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
