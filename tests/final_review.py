"""Route an LED board with thin tracks, then review, fix and review it again over MCP."""

import base64

from agent_client import nm, rpc, server, tool


def pictures(name, **args):
    """A tool call that also returns its PNG images."""
    out = rpc("tools/call", dict(name=name, arguments=args))
    images = [base64.b64decode(c["data"]) for c in out["content"] if c["type"] == "image"]
    assert all(i.startswith(b"\x89PNG") for i in images)
    return out["structuredContent"], images


def commit(draft):
    assert draft.get("validation", {}).get("allowed"), draft
    out = tool(
        "cf_transaction",
        transaction=draft["transaction"],
        action="commit",
        digest=draft["digest"],
    )
    assert tool("cf_open", path=out["output"])["revision"] == draft["digest"]
    return out


try:
    rpc("initialize", dict(protocolVersion="2025-11-25", capabilities={}))
    rev = tool("cf_inspect", query="summary")["revision"]
    lib = {
        d["lib"].split(":")[1]: d["lib"]
        for d in tool("cf_inspect", query="library", full=True)["symbols"]
    }
    parts = [
        ("BT1", "Battery", "3V", nm(101.6, 76.2), 270),
        ("R1", "Resistor", "330", nm(116.84, 63.5), 0),
        ("D1", "LED", "Red", nm(132.08, 76.2), 90),
    ]
    sheet = tool(
        "cf_draft",
        revision=rev,
        sheets=[
            dict(
                file="Blank.kicad_sch",
                symbols=[
                    dict(id=None, lib=lib[k], reference=r, value=v, xy=xy, angle=a)
                    for r, k, v, xy, a in parts
                ],
                labels=[
                    dict(pin="BT1.1", text="VCC"),
                    dict(pin="R1.1", text="VCC"),
                    dict(pin="R1.2", text="LED"),
                    dict(pin="D1.2", text="LED"),
                    dict(pin="BT1.2", text="GND"),
                    dict(pin="D1.1", text="GND"),
                ],
            )
        ],
    )
    assert "next_step" not in commit(sheet)
    layout = tool("cf_layout", revision=sheet["digest"])
    pads = {
        f["ref"] + "." + p["number"]: p for f in layout["pads"]["footprints"] for p in f["pads"]
    }

    def route(a, b, *via):
        return dict(
            net=pads[a]["net"],
            layer="F.Cu",
            width_nm=250000,
            points=[pads[a]["xy_nm"], *(nm(*pt) for pt in via), pads[b]["xy_nm"]],
        )

    done = tool(
        "cf_draft",
        revision=sheet["digest"],
        layout=layout["digest"],
        routes=[
            route("BT1.1", "R1.1", (20.755, 16), (61.19, 16)),
            route("BT1.2", "D1.1"),
            route("D1.2", "R1.2", (56.27, 30), (68.81, 30)),
        ],
    )
    # No load is stated yet, so nothing is reported about loads.
    assert "loads" not in done["validation"]
    assert "cf_inspect review" in commit(done)["next_step"]
    rev = done["digest"]

    whole, a = pictures("cf_inspect", query="image")
    close, b = pictures("cf_inspect", query="image", filter="R1", layer="F.Cu")
    assert len(a) == len(b) == 1 and a != b
    assert whole["region_nm"] is None and close["region_nm"][0] < pads["R1.1"]["xy_nm"][0]
    for bad in [
        dict(filter="R99"),
        dict(region_nm=[0, 0, 1]),
        dict(layer="F.Mask"),
        dict(filter="R1", region_nm=nm(0, 0, 9, 9)),
    ]:
        data, images = pictures("cf_inspect", query="image", **bad)
        assert data["error"] and not images, data

    first, images = pictures("cf_inspect", query="review")
    vcc = pads["BT1.1"]["net"]
    # Nothing is wrong, but nothing is known about the loads either.
    assert first["status"] == "incomplete" and images, first
    assert vcc in first["missing"]["currents"] and "D1" in first["missing"]["power"], first["missing"]
    assert vcc in first["loads"]["unknown"]["currents"]
    assert "D1" in first["loads"]["unknown"]["power"]
    assert "error" in tool("cf_inspect", query="review", currents_a={"NOPE": 1})
    assert "error" in tool("cf_inspect", query="review", currents_a={"VCC": "1 A"})

    found, images = pictures(
        "cf_inspect", query="review", currents_a={"VCC": 1.5}, power_w={"R1": 0.5}
    )
    assert found["status"] == "fix" and found["fix_rounds_done"] == 0
    todo = {t["kind"]: t for t in found["todo"]}
    assert set(todo) == {"narrow_track", "hot_part"}, todo
    # A part that gets too hot comes before a thin track.
    assert [t["kind"] for t in found["todo"]] == ["hot_part", "narrow_track"], found["todo"]
    assert todo["narrow_track"]["mark"] in (1, 2) and len(images) >= 2
    print("Review", [t["message"] for t in found["todo"]], flush=True)

    # The ready copper edit passes KiCad, and the draft check reuses the loads.
    wider = tool("cf_draft", revision=rev, copper=todo["narrow_track"]["fix"]["copper"])
    kinds = [x["kind"] for x in wider["validation"]["advisories"]]
    assert "narrow_track" not in kinds and "hot_part" in kinds
    commit(wider)
    second = tool("cf_inspect", query="review")
    assert second["fix_rounds_done"] == 1 and second["status"] == "fix"
    assert [t["kind"] for t in second["todo"]] == ["hot_part"]

    # A pour on a net of the hot part cools it.
    cooled = tool(
        "cf_draft",
        revision=wider["digest"],
        zones=[dict(net=vcc, layer="B.Cu", clearance_nm=300000)],
    )
    commit(cooled)
    # Clear only once every load is stated, the ground current too.
    assert tool("cf_inspect", query="review")["status"] == "incomplete"
    third = tool("cf_inspect", query="review", currents_a={"GND": 0.5}, power_w={"D1": 0, "BT1": 0})
    assert third["status"] == "clear" and third["fix_rounds_done"] == 2, third["todo"]

    print("PASS review pictures, loads and fixes")
finally:
    server.stdin.close()
    server.wait(timeout=10)
