"""KiCad integration: named-net copper zones, refill, thermal relief, islands, shorts."""

import base64
import re
import struct
import zlib
from agent_client import server, rpc, tool, root, nm

MM = 1_000_000


def png_colors(reply, tag):
    text, image = reply["content"]
    assert text["type"] == "text" and image["mimeType"] == "image/png"
    png = base64.b64decode(image["data"], validate=True)
    pos, colors = 8, set()
    while pos < len(png):
        n = struct.unpack_from(">I", png, pos)[0]
        chunk = png[pos + 4 : pos + 8 + n]
        assert zlib.crc32(chunk) == struct.unpack_from(">I", png, pos + 8 + n)[0]
        if chunk[:4] == b"IDAT":
            pixels = zlib.decompress(chunk[4:])
            colors = {v >> 4 for v in pixels} | {v & 15 for v in pixels}
        pos += 12 + n
    (root / f"{tag}.png").write_bytes(png)
    return colors


def draft(tag=None, **args):
    reply = rpc("tools/call", dict(name="cf_draft", arguments=args))
    data = reply["structuredContent"]
    v = data.get("validation", {})
    print(
        "cf_draft",
        tag,
        "->",
        data.get("error")
        or dict(
            allowed=v.get("allowed"),
            unrouted=v.get("unrouted"),
            new=[f["type"] for f in v.get("new_or_uncertain", [])],
            zones=[
                (z["net"], z["pad_connection"], z["fill"]) for z in v["zones"]["zones"]
            ]
            if "zones" in v
            else None,
        ),
        flush=True,
    )
    if tag and "error" not in data:
        data["colors"] = png_colors(reply, tag)
    return data


def fills(data):
    """KiCad's filled polygons from the staged candidate, read as text."""
    text = (
        root / ".circuitforge" / data["transaction"] / "candidate" / "Blank.kicad_pcb"
    ).read_text(encoding="utf-8")
    out = []
    for m in re.finditer(r"\(filled_polygon", text):
        depth, i = 0, m.start()
        while True:
            depth += {"(": 1, ")": -1}.get(text[i], 0)
            i += 1
            if depth == 0:
                break
        body = text[m.start() : i]
        out.append(
            dict(
                layer=re.search(r'\(layer "([^"]+)"\)', body)[1],
                island="(island yes)" in body,
                pts=[
                    (float(x), float(y))
                    for x, y in re.findall(r"\(xy ([-\d.]+) ([-\d.]+)\)", body)
                ],
            )
        )
    return out


def inside(p, poly):
    x, y = p
    odd = False
    for (ax, ay), (bx, by) in zip(poly, poly[1:] + poly[:1]):
        if (ay > y) != (by > y) and x < ax + (y - ay) * (bx - ax) / (by - ay):
            odd = not odd
    return odd


def filled(p, data):
    return any(inside(p, f["pts"]) for f in fills(data))


def commit(d):
    assert d["validation"]["allowed"], d
    out = tool(
        "cf_transaction",
        transaction=d["transaction"],
        digest=d["digest"],
        action="commit",
    )
    return tool("cf_open", path=out["output"])["revision"]


def zone(net, outline, **extra):
    return dict(net=net, layer="F.Cu", outline=outline, clearance_nm=300000, **extra)


def box(x0, y0, x1, y1):
    return [nm(x0, y0), nm(x1, y0), nm(x1, y1), nm(x0, y1)]


try:
    rpc(
        "initialize",
        dict(
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo=dict(name="zone-test", version="1"),
        ),
    )
    data = tool("cf_inspect", query="library", full=True)
    cap = next(d for d in data["symbols"] if d["lib"] == "CircuitForge:Capacitor")
    parts, wires, poses = [], [[], []], []
    for i in range(2):
        xy = nm(101.6, 63.5 + 25.4 * i)
        ref = f"C{i + 1}"
        parts.append(
            dict(id=None, reference=ref, lib=cap["lib"], value="100n", angle=0, xy=xy)
        )
        for wire, pin in zip(wires, cap["pins_by_angle"]["0"]):
            wire.append([x + d for x, d in zip(xy, pin["offset_nm"])])
        poses.append(
            dict(reference=ref, rotation=0, x_nm=50 * MM, y_nm=(25 + 40 * i) * MM)
        )
    rev = commit(
        tool(
            "cf_draft",
            revision=data["revision"],
            sheets=[dict(file="Blank.kicad_sch", symbols=parts, wires=wires)],
        )
    )
    layout = tool("cf_layout", revision=rev, placements=poses)
    args = dict(revision=rev, layout=layout["digest"], placements=poses, board=dict(width_nm=100*MM,height_nm=70*MM))
    a, b = layout["pads"]["footprints"]
    pad1 = [p for p in a["pads"] if p["number"] == "1"][0]
    gnd = pad1["net"]
    signal = [p for p in a["pads"] if p["number"] == "2"][0]["net"]
    assert gnd and signal and gnd != signal
    # The second net always gets an explicit track; the first relies on the zone.
    track = [
        dict(net=p["net"], layer="F.Cu", width_nm=300000, points=[p["xy_nm"], q["xy_nm"]])
        for p, q in zip(a["pads"], b["pads"])
    ]
    by_net = {r["net"]: r for r in track}
    plane = box(12, 12, 108, 78)
    # KiCad spokes cross the pad centre on both axes, so probe a pad corner.
    w, h = pad1["size"]
    centre = (pad1["xy_nm"][0] / MM - w / 2 + 0.15, pad1["xy_nm"][1] / MM - h / 2 + 0.15)

    # Thermal relief: the plane alone joins both GND pads, spokes leave a gap ring.
    thermal = draft("thermal", routes=[by_net[signal]], zones=[zone(gnd, plane, name="GND")], **args)
    v = thermal["validation"]
    assert v["allowed"] and v["unrouted"] == 0, v
    z = v["zones"]
    assert z["refilled"] and z["count"] == 1 and not z["warnings"], z
    info = z["zones"][0]
    assert info["name"] == "GND" and info["net"] == gnd and info["clearance_mm"] == 0.3
    assert info["pad_connection"] == "thermal" and info["fill"]["polygons"] >= 1
    assert info["fill"]["islands"] == 0
    assert {8} <= thermal["colors"], thermal["colors"]
    assert not filled(centre, thermal), "thermal pad corner should sit in the relief gap"
    thermal_area = info["fill"]["area_mm2"]

    solid = draft(
        "solid",
        routes=[by_net[signal]],
        zones=[zone(gnd, plane, pad_connection="solid")],
        **args,
    )
    v = solid["validation"]
    assert v["allowed"] and v["unrouted"] == 0, v
    assert filled(centre, solid), "solid connection should fill over the pad"
    assert v["zones"]["zones"][0]["fill"]["area_mm2"] > thermal_area

    # No pad connection: the fill avoids the pads, so GND is left open and blocked.
    none = draft(
        routes=[by_net[signal]], zones=[zone(gnd, plane, pad_connection="none")], **args
    )
    v = none["validation"]
    assert not v["allowed"] and v["unrouted"] > 0, v
    assert "error" in tool(
        "cf_transaction",
        action="commit",
        transaction=none["transaction"],
        digest=none["digest"],
    )

    # Isolated islands: the signal track splits this zone in two, and only the
    # left half holds a GND track.
    split_zone = box(40, 32, 70, 58)
    keep = draft(routes=track,zones=[zone(gnd,split_zone,islands="keep")],**args)
    assert "island removal" in keep["error"], keep
    removed = draft(routes=track, zones=[zone(gnd, split_zone)], **args)
    v = removed["validation"]
    fill = v["zones"]["zones"][0]["fill"]
    assert v["allowed"] and fill["polygons"] == 1 and fill["islands"] == 0, v
    assert not v["zones"]["warnings"]
    # A zone touching nothing of its net: KiCad fills it without an island mark.
    alone = draft(routes=track, zones=[zone(gnd, box(85, 15, 105, 30))], **args)
    v = alone["validation"]
    assert not v["allowed"] and v["zones"]["zones"][0]["fill"]["unconnected"] == 1, v
    assert v["zones"]["blocked"]
    assert "rejected" in tool("cf_transaction", action="commit",transaction=alone["transaction"],digest=alone["digest"])["error"]
    intentional = draft(routes=track,zones=[zone(gnd,box(85,15,105,30),islands="keep")],**args)
    assert "island removal" in intentional["error"]
    assert len(v["zones"]["warnings"][0]["regions"][0]["xy_mm"])==2
    assert [w["kind"] for w in v["zones"]["warnings"]] == ["unconnected_fill"]

    # Shorts: equal-priority zones of two nets may not overlap ...
    left, right = box(12, 12, 70, 78), box(40, 12, 108, 78)
    clash = draft(routes=track, zones=[zone(gnd, left), zone(signal, right)], **args)
    assert "overlap" in clash["error"], clash
    # ... and with priorities KiCad keeps the two fills apart by the clearance.
    split = draft(
        "priority",
        routes=track,
        zones=[zone(gnd, left, priority=1), zone(signal, right)],
        **args,
    )
    v = split["validation"]
    assert v["allowed"] and v["unrouted"] == 0, v
    assert not [f for f in v["findings"] if f["type"] in ("shorting_items", "clearance")]
    polys = [f["pts"] for f in fills(split)]
    nets = [z["net"] for z in v["zones"]["zones"]]
    assert nets == [gnd, signal] and all(
        z["fill"]["polygons"] for z in v["zones"]["zones"]
    ), v["zones"]
    counts = [z["fill"]["polygons"] for z in v["zones"]["zones"]]
    gnd_fill, sig_fill = polys[: counts[0]], polys[counts[0] :]
    assert not any(inside(p, g) for s in sig_fill for p in s for g in gnd_fill)
    assert not any(inside(p, s) for g in gnd_fill for p in g for s in sig_fill)

    # Bad geometry is rejected before KiCad runs.
    bowtie = [nm(20, 20), nm(40, 40), nm(40, 20), nm(20, 40)]
    assert "crosses itself" in draft(zones=[zone(gnd, bowtie)], **args)["error"]
    assert "unknown zone net" in draft(zones=[zone("NOPE", plane)], **args)["error"]

    # Commit the thermal plane: the saved board carries KiCad's fill.
    out = tool(
        "cf_transaction",
        transaction=thermal["transaction"],
        digest=thermal["digest"],
        action="commit",
    )["output"]
    tool("cf_open", path=out)
    summary = tool("cf_inspect", query="summary")
    assert summary["zones"] == 1, summary
    saved = (root / out / "Blank.kicad_pcb").read_text(encoding="utf-8")
    assert saved.count("(filled_polygon") >= 1 and '(name "GND")' in saved
    print(
        "PASS zone refill, thermal/solid/none pads, island rejection/removal, overlap gate,"
        " priority separation, filled diagram, commit with fill",
        root,
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
