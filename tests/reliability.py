"""MCP regression checks for compact lookup and actionable shape errors."""

from agent_client import server, tool

try:
    query = dict(query="library")
    compact = tool("cf_inspect", **query, filters=["Resistor", "Capacitor"])
    rev = compact["revision"]
    for result, part in zip(compact["results"], ["Resistor", "Capacitor"], strict=True):
        row = next(s for s in result["symbols"] if s["lib"] == "CircuitForge:" + part)
        assert (
            row["pin_count"] == 2
            and "pins_by_angle" not in row
            and row["footprint"] in row["verified_packages"]
        ), row
    detailed = tool("cf_inspect", **query, ids=["CircuitForge:Resistor"], full=True)
    assert len(detailed["results"][0]["symbols"][0]["pins_by_angle"]["0"]) == 2
    for name, args, field, example in [
        ("cf_draft", dict(sheets=[2000]), "sheets[0]", "Blank.kicad_sch"),
        ("cf_draft", dict(sheets={"file": "bad"}), "sheets", "Blank.kicad_sch"),
        (
            "cf_draft",
            dict(sheets=[dict(file="Blank.kicad_sch", symbols=[2])]),
            "sheets[0].symbols",
            "4k7",
        ),
        ("cf_layout", dict(placements=[{"x_nm": "oops"}]), "placements", "rotation"),
        ("cf_draft", dict(routes=[42]), "routes[0]", "width_nm"),
        ("cf_draft", dict(autoroute=2), "autoroute", "passes"),
        ("cf_layout", dict(placements=2), "placements", "rotation"),
    ]:
        message = tool(name, revision=rev, **args)["error"]
        assert all(s in message for s in [field, example, "example", "expected"]), (
            message
        )
    bad = dict(
        lib="CircuitForge:Capacitor",
        value="bad",
        xy=[25400000, 25400000],
        angle=0,
        reference="C1",
    )
    msg = tool(
        "cf_draft", revision=rev, sheets=[dict(file="Blank.kicad_sch", symbols=[bad])]
    )["error"]
    assert "100nF" in msg and "value_si" in msg, msg
    print("PASS compact and detailed batches, nested input shapes and value guidance")
finally:
    server.stdin.close()
    server.wait(timeout=10)
