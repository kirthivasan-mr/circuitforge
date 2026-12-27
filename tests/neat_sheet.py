"""An MCU sheet as a person would draw it: one symbol per rail, titled blocks, datasheet facts.

Usage: python tests/neat_sheet.py [exe] [fresh output dir]
"""

from agent_client import board, nm, server, tool

FILE = board.with_suffix(".kicad_sch").name
MCU = "MCU_ST_STM32F1:STM32F103C8Tx"


def part(ref, lib, value, xy, angle=0):
    return dict(lib=lib, reference=ref, value=value, xy=xy, angle=angle)


def commit(draft):
    assert "error" not in draft, draft
    out = tool("cf_transaction", transaction=draft["transaction"], action="commit", digest=draft["digest"])
    assert "error" not in out, out
    tool("cf_open", path=out["output"])
    return tool("cf_inspect", query="summary")["revision"]


def powers():
    found = tool("cf_inspect", query="sheet")
    return [s for s in found["symbols"] if s["ref"].startswith("#PWR")]


def nets():
    items, at = [], 0
    while at is not None:
        page = tool("cf_inspect", query="connectivity", offset=at)
        items, at = items + page["items"], page["next"]
    return {i["name"]: {f"{p['reference']}.{p['number']}" for p in i["pins"]} for i in items}


try:
    summary = tool("cf_inspect", query="summary")
    assert "RAILS" in summary["guide"].upper(), "an empty project comes with the guide"
    rev = summary["revision"]
    caps = [part(f"C{i + 1}", "CircuitForge:Capacitor", "100nF", nm(50.8 + 10.16 * i, 50.8), 90) for i in range(4)]
    symbols = [part("U1", MCU, "STM32F103C8Tx", nm(152.4, 101.6)), *caps,
               part("SW1", "CircuitForge:Resistor", "10k", nm(63.5, 101.6), 90),
               part("C5", "CircuitForge:Capacitor", "100nF", nm(63.5, 121.92), 90),
               part("R1", "CircuitForge:Resistor", "10k", nm(86.36, 121.92), 90)]
    symbols[5]["reference"] = "R2"
    pins = tool("cf_inspect", query="library", source="kicad", ids=[MCU], full=True)["results"][0]
    assert "st.com" in str(pins), "the library names the datasheet"
    draft = tool(
        "cf_draft",
        revision=rev,
        sheets=[dict(
            file=FILE,
            symbols=symbols,
            rails=[
                dict(pins=["U1.VDD", "U1.VDDA", "U1.VBAT"], power="power:+3V3"),
                dict(pins=["U1.VSS", "U1.VSSA"], power="power:GND"),
                dict(pins=[f"C{i}.2" for i in range(1, 5)], power="power:+3V3"),
                dict(pins=[f"C{i}.1" for i in range(1, 5)], power="power:GND"),
            ],
            labels=[dict(pin="U1.7", text="NRST"), dict(pin="R2.1", text="NRST"), dict(pin="C5.2", text="NRST"),
                    dict(pin="U1.44", text="BOOT0"), dict(pin="R1.2", text="BOOT0")],
            groups=[dict(title="Bypass Caps VDD", parts=["C1", "C2", "C3", "C4"]), dict(title="MCU Reset", parts=["R2", "C5"])],
        )],
    )
    assert "error" not in draft, draft
    v = draft["validation"]
    assert v["grouping"][0]["groups"] == ["Bypass Caps VDD", "MCU Reset"] and not v["grouping"][0]["overlaps"], v["grouping"]
    assert v["grouping"][0]["ungrouped"] == ["R1", "U1"], v["grouping"]
    assert not v.get("crowded_symbols") and not v.get("crowded_text") and not v.get("repeated_power"), v
    assert v["datasheets"]["missing"] == ["U1"] and "U1" in str(draft["improve"]), draft["improve"]
    rev = commit(draft)
    # Five supply pins and four capacitors share one symbol each.
    assert sorted(p["value"] for p in powers()) == ["+3V3", "+3V3", "GND", "GND"], powers()
    assert {"U1.1", "U1.24", "U1.36", "U1.48", "U1.9", "C1.2", "C4.2"} <= nets()["+3V3"], nets()
    assert {"U1.23", "U1.8", "C1.1", "C4.1"} <= nets()["GND"], nets()
    frames = [a for a in tool("cf_inspect", query="sheet")["annotations"] if a["kind"] == "frame"]
    assert len(frames) == 2, frames

    # What the datasheet says is kept and compared with the sheet.
    facts = dict(source="https://www.st.com/resource/en/datasheet/stm32f103c8.pdf p. 34", supply_v=[2.0, 3.6], pins=[
        dict(pin="VDD", part="capacitor", value="100nF", count=3, to="GND"),
        dict(pin="VSS", to="GND"),
        dict(pin="BOOT0", part="resistor", value="10k", to="GND"),
    ])
    assert "source" in tool("cf_inspect", query="datasheet", facts=dict(U1=dict(source="")))["error"]
    said = tool("cf_inspect", query="datasheet", facts=dict(U1=facts))
    assert not said["missing"] and [f["pin"] for f in said["findings"]] == ["44"], said

    # A symbol at every pin is named, with one rail as the ready fix.
    many = [part("#PWR", "power:GND", "GND", nm(177.8 + 10.16 * i, 71.12)) for i in range(4)]
    for i, s in enumerate(many):
        s["reference"] = f"#PWR10{i}"
    more = [part(f"C{10 + i}", "CircuitForge:Capacitor", "1uF", nm(177.8 + 10.16 * i, 50.8), 90) for i in range(4)]
    draft = tool("cf_draft", revision=rev, sheets=[dict(
        file=FILE, symbols=more + many,
        connect=[{"from": f"C{10 + i}.1", "to": f"#PWR10{i}.1"} for i in range(4)],
        rails=[dict(pins=[f"C{10 + i}.2" for i in range(4)], power="power:+3V3")],
    )])
    found = draft["validation"]["repeated_power"]
    assert len(found) == 1 and len(found[0]["fix"]["rails"]) == 1 and "improve" in draft, found
    rev = commit(draft)
    before = len(powers())
    draft = tool("cf_draft", revision=rev, sheets=[dict(file=FILE, **found[0]["fix"])])
    assert not draft["validation"].get("repeated_power"), draft
    rev = commit(draft)
    assert len(powers()) == before - 3 and "C13.1" in nets()["GND"], (powers(), nets())

    # The same title moves its frame, no parts removes it.
    draft = tool("cf_draft", revision=rev, sheets=[dict(file=FILE, groups=[dict(title="Bypass Caps VDD"), dict(title="MCU Boot", parts=["R1"])])])
    assert draft["validation"]["grouping"][0]["groups"] == ["MCU Reset", "MCU Boot"], draft["validation"]["grouping"]

    joined = set().union(*(x for x in nets().values() if len(x) > 1))
    free = [f"U1.{n}" for n in range(1, 49) if f"U1.{n}" not in joined]
    rev = commit(tool("cf_draft", revision=rev, sheets=[dict(
        file=FILE, no_connect=free,
        labels=[dict(pin="C5.1", text="GND"), dict(pin="R1.1", text="GND"), dict(pin="R2.2", text="+3V3")],
    )]))
    # The frame grew with the labels put on its parts.
    after = [a for a in tool("cf_inspect", query="sheet")["annotations"] if a["kind"] == "frame"]
    assert len(after) == 2 and max(f["size"][1] for f in after) > max(f["size"][1] for f in frames), (frames, after)
    # All parts dropped on nearly one spot: they are moved apart, with room for their text.
    refs = ["U1"] + [f"C{i}" for i in (1, 2, 3, 4, 5, 10, 11, 12, 13)] + ["R1", "R2"]
    poses = [dict(reference=r, x_nm=60_000_000 + 500_000 * (i % 4), y_nm=45_000_000 + 500_000 * (i // 4), rotation=0) for i, r in enumerate(refs)]
    layout = tool("cf_layout", revision=rev, placements=poses, spread=True)
    assert "error" not in layout and not layout.get("not_placed"), layout
    draft = tool("cf_draft", revision=rev, layout=layout["digest"], placements=layout["placements"])
    v = draft["validation"]
    print("silk", v.get("silk_text"), v["silk_overlaps"], v["silk_findings"][:2])
    assert v["silk_overlaps"] == 0 and "overlap" not in str(v["blocking_findings"]), v["silk_findings"]
    assert not (v.get("silk_text") or {}).get("hidden"), v["silk_text"]
    commit(draft)
    print("PASS rails, blocks, datasheet facts, repeated symbols, parts and text apart")
finally:
    server.stdin.close()
    server.wait(timeout=20)
