"""Create a fresh LED project using only the MCP API and verify its resolved nets."""

from pathlib import Path
import zipfile
from manufacturing import verify
from agent_client import board, original, server, rpc, tool, nm, nets, check_autoroute


def commit(draft):
    assert draft["validation"]["allowed"], draft["validation"]
    out = tool(
        "cf_transaction",
        transaction=draft["transaction"],
        action="commit",
        digest=draft["digest"],
    )["output"]
    assert tool("cf_open", path=out)["revision"] == draft["digest"]
    return out


try:
    rpc(
        "initialize",
        dict(
            protocolVersion="2025-11-25",
            capabilities={},
            clientInfo=dict(name="led-test", version="1"),
        ),
    )
    data = tool("cf_inspect", query="library", full=True)
    lib = {d["lib"].split(":")[1]: d for d in data["symbols"]}
    parts = {
        "BT1": ("Battery", "3V", nm(101.6, 76.2), 270),
        "R1": ("Resistor", "330", nm(116.84, 63.5), 0),
        "D1": ("LED", "Red", nm(132.08, 76.2), 90),
    }
    pins, symbols = {}, []
    for ref, (name, value, xy, angle) in parts.items():
        d = lib[name]
        assert d["pin_to_pad"] == {"1": "1", "2": "2"}
        for p in d["pins_by_angle"][str(angle)]:
            pins[ref, p["name"]] = [a + b for a, b in zip(xy, p["offset_nm"])]
        symbols.append(
            dict(id=None, lib=d["lib"], reference=ref, value=value, xy=xy, angle=angle)
        )
    resistor = symbols[1]
    resistor["properties"] = {"MPN": "TEST-330", "Tolerance": "1%", "Power": "250mW"}
    wires = []
    for path in [
        [pins["BT1", "+"], nm(101.6, 63.5), pins["R1", "1"]],
        [pins["R1", "2"], nm(132.08, 63.5), pins["D1", "A"]],
        [pins["D1", "K"], pins["BT1", "-"]],
    ]:
        wires.extend(zip(path, path[1:]))

    def draft(angle):
        symbols[-1]["angle"] = angle
        return tool(
            "cf_draft",
            revision=data["revision"],
            sheets=[
                dict(
                    file=board.with_suffix(".kicad_sch").name,
                    symbols=symbols,
                    wires=wires,
                )
            ],
        )

    resistor["value"] = "10uF"
    assert "4k7" in draft(90)["error"]
    resistor.pop("value")
    resistor.update(value_si=330, unit="ohm")
    bad = draft(270)
    assert bad["validation"]["polarity"][0]["reference"] == "D1", bad
    assert tool("cf_transaction", transaction=bad["transaction"], action="abort")[
        "aborted"
    ]
    good = draft(90)
    assert good["validation"]["polarity"] == [] and good["validation"]["erc"]["allowed"]
    commit(good)
    resolved = tool("cf_inspect", query="connectivity")
    assert nets(resolved) == [["BT1.1", "R1.1"], ["BT1.2", "D1.1"], ["D1.2", "R1.2"]], (
        resolved
    )
    assert not resolved["polarity"]
    layout = tool("cf_layout", revision=good["digest"])
    check_autoroute(good["digest"], layout)
    assert "error" not in layout, layout
    assert {"F.Mask", "B.Mask", "F.Paste", "B.Paste"} <= set(layout["layers"])
    fps = layout["pads"]["footprints"]
    packages = {ref: lib[part[0]]["footprint"] for ref, part in parts.items()}
    assert {c["reference"]: c["footprint"] for c in resolved["components"]} == packages
    assert {f["ref"]: f["library"] for f in fps} == packages
    assert (
        packages["BT1"].startswith("Battery:")
        and packages["R1"].startswith("Resistor_THT:")
        and packages["D1"] == "LED_THT:LED_D5.0mm"
    )
    pads = {f["ref"] + "." + p["number"]: p for f in fps for p in f["pads"]}

    def route(a, b, *via):
        assert pads[a]["net"] == pads[b]["net"]
        return dict(
            net=pads[a]["net"],
            layer="F.Cu",
            width_nm=500000,
            points=[pads[a]["xy_nm"], *(nm(*pt) for pt in via), pads[b]["xy_nm"]],
        )

    routes = [
        route("BT1.1", "R1.1", (20.755, 16), (61.19, 16)),
        route("BT1.2", "D1.1"),
        route("D1.2", "R1.2", (56.27, 30), (68.81, 30)),
    ]
    done = tool(
        "cf_draft", revision=good["digest"], layout=layout["digest"], routes=routes
    )
    assert "validation" in done, done
    v = done["validation"]
    print("LED validation", v, flush=True)
    assert v["unrouted"] == v["unchanged_errors"] == 0 and not v["new_or_uncertain"]
    output = commit(done)
    final = tool("cf_inspect", query="board")
    assert len(final["tracks"]) == 7 and final["footprints"] == fps
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
    fab = tool("cf_manufacture", revision=done["digest"])
    assert "stale revision" in tool("cf_manufacture", revision=good["digest"])["error"]
    assert fab["validation"]["unrouted"] == 0 and not fab["validation"]["polarity"]
    verify(Path(fab["output"]), fab["sha256"])
    with zipfile.ZipFile(fab["output"]) as archive:
        bom = archive.read(next(n for n in archive.namelist() if n.endswith("BOM.csv")))
        assert all(v in bom for v in (b"TEST-330", b"250mW", b"1%")), bom
    assert b"TEST-330" in (Path(output) / board.name).read_bytes()
    print("PASS MCP battery / 330 ohm / LED", output)
finally:
    server.stdin.close()
    server.wait(timeout=10)
