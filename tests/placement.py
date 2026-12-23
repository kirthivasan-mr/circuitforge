"""Compare straight pad-to-pad traces for six independent header pairs."""

from math import dist
from agent_client import server, rpc, tool, nm


def commit(draft):
    assert draft["validation"]["allowed"], draft
    output = tool(
        "cf_transaction",
        action="commit",
        transaction=draft["transaction"],
        digest=draft["digest"],
    )["output"]
    return tool("cf_open", path=output)["revision"]


def routed(layout, placements):
    by_net = {}
    for fp in layout["pads"]["footprints"]:
        for pad in fp["pads"]:
            by_net.setdefault(pad["net"], []).append(pad["xy_nm"])
    assert len(by_net) == 12
    routes = [
        dict(net=net, layer="F.Cu", width_nm=300000, points=points)
        for net, points in by_net.items()
    ]
    length = sum(dist(a, b) for a, b in by_net.values()) / 1e6
    draft = tool(
        "cf_draft",
        revision=rev,
        layout=layout["digest"],
        placements=placements,
        routes=routes,
    )
    assert "validation" in draft, draft
    check = draft["validation"]
    assert check["allowed"] and check["unrouted"] == check["unchanged_errors"] == 0, (
        check
    )
    return draft, length


try:
    rpc(
        "initialize",
        dict(
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo=dict(name="placement-test", version="1"),
        ),
    )
    schemas = {
        t["name"]: t["inputSchema"]["properties"] for t in rpc("tools/list")["tools"]
    }
    assert schemas["cf_layout"]["placements"] == schemas["cf_draft"]["placements"]
    data = tool("cf_inspect", query="library", full=True)
    lib = next(s for s in data["symbols"] if s["lib"] == "CircuitForge:Header_2")
    symbols, wires, placements = [], [], []
    for i in range(6):
        # Interleave references so lexical placement would separate the pairs.
        pins = {}
        for side in range(2):
            ref = f"J{i + 1 + side * 6}"
            xy = nm(76.2 + 25.4 * side, 50.8 + 15.24 * i)
            symbols.append(
                dict(
                    id=None, reference=ref, lib=lib["lib"], value="Pair", angle=0, xy=xy
                )
            )
            for pin in lib["pins_by_angle"]["0"]:
                pins.setdefault(pin["number"], []).append(
                    [a + b for a, b in zip(xy, pin["offset_nm"])]
                )
            x, y = nm(24 + 14 * i, 38 + 6 * side)
            placements.append(dict(reference=ref, x_nm=x, y_nm=y, rotation=90))
        wires.extend(pins.values())
    rev = commit(
        tool(
            "cf_draft",
            revision=data["revision"],
            sheets=[dict(file="Blank.kicad_sch", symbols=symbols, wires=wires)],
        )
    )
    default = tool("cf_layout", revision=rev)
    base, before = routed(default, [])
    assert tool("cf_transaction", action="abort", transaction=base["transaction"])[
        "aborted"
    ]
    layout = tool("cf_layout", revision=rev, placements=placements)
    assert (
        layout["digest"]
        == tool("cf_layout", revision=rev, placements=placements[::-1])["digest"]
    )
    assert (
        "starter layout changed"
        in tool("cf_draft", revision=rev, layout=layout["digest"])["error"]
    )
    assert (
        "placements require layout"
        in tool("cf_draft", revision=rev, placements=placements)["error"]
    )
    draft, after = routed(layout, placements)
    assert after == 72 and after < before, (before, after)
    commit(draft)
    board = tool("cf_inspect", query="board")
    assert (
        board["footprints"] == layout["pads"]["footprints"]
        and len(board["tracks"]) == 12
    )
    print(f"PASS 12 headers, 12 tracks, default {before:g} mm, placed {after:g} mm")
finally:
    server.stdin.close()
    server.wait(timeout=10)
