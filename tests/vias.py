"""KiCad integration: connect two front SMD pads through back copper."""

import base64
import struct
import zlib
from agent_client import server, rpc, tool, root, nm


def illustrated(name, tag, **args):
    reply = rpc("tools/call", dict(name=name, arguments=args))
    data = reply["structuredContent"]
    assert "error" not in data, data
    text, image = reply["content"]
    assert text["type"] == "text" and image["mimeType"] == "image/png"
    png = base64.b64decode(image["data"], validate=True)
    assert png.startswith(b"\x89PNG\r\n\x1a\n")
    pos = 8
    pixels = None
    while pos < len(png):
        n = struct.unpack_from(">I", png, pos)[0]
        chunk = png[pos + 4 : pos + 8 + n]
        assert zlib.crc32(chunk) == struct.unpack_from(">I", png, pos + 8 + n)[0]
        if chunk[:4] == b"IDAT":
            pixels = zlib.decompress(chunk[4:])
            assert len(pixels) == 401 * 576
            colors = {v >> 4 for v in pixels[: 401 * 550]} | {
                v & 15 for v in pixels[: 401 * 550]
            }
            assert {4, 6} <= colors
            if tag == "routed":
                assert {2, 3, 5} <= colors
            if tag == "layout":
                assert 7 in colors
        pos += 12 + n
    assert pixels is not None
    (root / f"{tag}.png").write_bytes(png)
    return data


def commit(d):
    assert d["validation"]["allowed"], d
    out = tool(
        "cf_transaction",
        transaction=d["transaction"],
        digest=d["digest"],
        action="commit",
    )
    return tool("cf_open", path=out["output"])["revision"]


try:
    rpc(
        "initialize",
        dict(
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo=dict(name="via-test", version="1"),
        ),
    )
    data = tool("cf_inspect", query="library", full=True)
    cap = next(d for d in data["symbols"] if d["lib"] == "CircuitForge:Capacitor")
    parts = []
    wires = [[], []]
    poses = []
    for i in range(2):
        xy = nm(101.6, 63.5 + 25.4 * i)
        ref = f"C{i + 1}"
        parts.append(
            dict(id=None, reference=ref, lib=cap["lib"], value="100n", angle=0, xy=xy)
        )
        for wire, pin in zip(wires, cap["pins_by_angle"]["0"]):
            wire.append([x + d for x, d in zip(xy, pin["offset_nm"])])
        poses.append(
            dict(
                reference=ref, rotation=0, x_nm=50_000_000, y_nm=(25 + 40 * i) * 1000000
            )
        )
    rev = commit(
        tool(
            "cf_draft",
            revision=data["revision"],
            sheets=[dict(file="Blank.kicad_sch", symbols=parts, wires=wires)],
        )
    )
    layout = illustrated("cf_layout", "layout", revision=rev, placements=poses)
    args = dict(revision=rev, layout=layout["digest"], placements=poses)
    a, b = layout["pads"]["footprints"]
    routes = [
        dict(
            net=p["net"], layer="F.Cu", width_nm=300000, points=[p["xy_nm"], q["xy_nm"]]
        )
        for p, q in zip(a["pads"], b["pads"])
    ]
    route = routes[0]
    start, end = route["points"]
    x = start[0]
    route["points"] = [start, [x, 35000000], [x, 55000000], end]
    via = dict(point=1, size_nm=800000, drill_nm=400000)
    route["vias"] = [via]
    broken = tool("cf_draft", routes=routes, **args)
    v = broken["validation"]
    # A new layout may be saved with open connections, but only marked as such.
    assert v["routing"] == "not routed" and v["unrouted"] > 0, v
    route["vias"] = [dict(via, size_nm=3200000), dict(via, point=2)]
    bad = tool("cf_draft", routes=routes, **args)
    v = bad["validation"]
    assert not v["allowed"] and any(
        f["type"] == "clearance" for f in v["new_or_uncertain"]
    ), v
    assert "error" in tool(
        "cf_transaction",
        action="commit",
        transaction=bad["transaction"],
        digest=bad["digest"],
    )
    route["vias"][0] = via
    good = illustrated("cf_draft", "routed", routes=routes, **args)
    v = good["validation"]
    assert v["allowed"] and v["unrouted"] == v["unchanged_errors"] == 0, v
    assert not v["route_feedback"]["warnings"]
    assert [(t["from"], t["to"], t["drill_nm"]) for t in v["transitions"]] == [
        ("F.Cu", "B.Cu", 400000),
        ("B.Cu", "F.Cu", 400000),
    ]
    commit(good)
    board = tool("cf_inspect", query="board")
    assert [t["layer"] for t in board["tracks"]] == ["F.Cu", "B.Cu", "F.Cu", "F.Cu"]
    assert len(board["vias"]) == 2 and all(
        item["layers"] == ["F.Cu", "B.Cu"]
        and item["net"] == route["net"]
        and item["drill"] == 0.4
        for item in board["vias"]
    )
    print(
        "PASS MCP diagrams, open SMD connection, via clearance gate, two-via commit and readback",
        root,
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
