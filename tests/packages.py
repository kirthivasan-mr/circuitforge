"""MCP regulator, selected SMD passives, starter layout, routing and fabrication BOM."""

import zipfile
from pathlib import Path
from agent_client import board, original, server, tool, nm, root


def commit(draft):
    assert draft["validation"]["allowed"], draft["validation"]
    out = tool(
        "cf_transaction",
        action="commit",
        digest=draft["digest"],
        transaction=draft["transaction"],
    )["output"]
    assert tool("cf_open", path=out)["revision"] == draft["digest"]
    return Path(out)


parts = []


def part(lib, ref, value, x, y, fp=None, **props):
    parts.append(
        dict(
            lib=lib,
            reference=ref,
            value=value,
            xy=nm(x, y),
            angle=0,
            footprint=fp,
            properties=props,
        )
    )


try:
    rev = tool("cf_inspect", query="library")["revision"]
    regulator = "Regulator_Linear:AP2127N-3.3"
    part(
        regulator,
        "U1",
        "AP2127N-3.3",
        101.6,
        76.2,
        "Package_TO_SOT_SMD:SOT-23",
        MPN="TEST-U1",
    )
    part(
        "Device:C",
        "C1",
        "100n",
        86.36,
        80.01,
        "Capacitor_SMD:C_0402_1005Metric",
        Dielectric="X7R",
        MPN="TEST-C1",
    )
    part(
        "Device:C",
        "C2",
        "10u",
        116.84,
        80.01,
        "Capacitor_SMD:C_0805_2012Metric",
        MPN="TEST-C2",
    )
    part(
        "Device:R",
        "R1",
        "4k7",
        129.54,
        80.01,
        "Resistor_SMD:R_0603_1608Metric",
        Tolerance="1%",
        MPN="TEST-R1",
    )
    part("CircuitForge:Header_2", "J1", "INPUT", 76.2, 77.47)
    part("power:PWR_FLAG", "#FLG1", "PWR_FLAG", 71.12, 76.2)
    part("power:PWR_FLAG", "#FLG2", "PWR_FLAG", 71.12, 78.74)
    for i, (x, y) in enumerate(
        [
            (71.12, 78.74),
            (86.36, 83.82),
            (101.6, 83.82),
            (116.84, 83.82),
            (129.54, 83.82),
        ]
    ):
        part("power:GND", f"#PWR{i + 1}", "GND", x, y)
    wires = [
        [nm(x, 76.2), nm(y, 76.2)]
        for x, y in [(71.12, 86.36), (86.36, 93.98), (109.22, 116.84), (116.84, 129.54)]
    ]

    def stage():
        return tool(
            "cf_draft",
            revision=rev,
            sheets=[dict(file="Blank.kicad_sch", symbols=parts, wires=wires)],
        )

    for p in parts[:4]:
        choices = tool(
            "cf_inspect",
            query="library",
            source="kicad",
            item="packages",
            symbol=p["lib"],
            filter=p["footprint"],
        )
        verified = next(
            m for m in choices["packages"] if m["footprint"] == p["footprint"]
        )
        assert verified["body_mm"] and verified["pitch_mm"] > 0
    saved = parts[3]["footprint"]
    parts[3]["footprint"] = "Package_TO_SOT_SMD:SOT-23"
    assert "error" in stage()
    parts[3]["footprint"] = saved
    parts[3]["value"] = "10uF"
    assert "4k7" in stage()["error"]
    parts[3]["value"] = "4k7"
    draft = stage()
    assert "validation" in draft, draft
    commit(draft)
    positions = [
        dict(reference=r, x_nm=round(x * 1e6), y_nm=round(y * 1e6), rotation=a)
        for r, x, y, a in [
            ("U1", 50, 40, 0),
            ("C1", 55.5, 40, 90),
            ("C2", 44, 40, 90),
            ("R1", 38, 40, 90),
            ("J1", 62, 41.27, 180),
        ]
    ]
    layout = tool("cf_layout", revision=draft["digest"], placements=positions)
    assert "pads" in layout, layout.get("error")
    fps = layout["pads"]["footprints"]
    assert {p["reference"]: p["footprint"] for p in parts[:4]} == {
        f["ref"]: f["library"] for f in fps if f["ref"] != "J1"
    }
    pads = {f["ref"] + "." + p["number"]: p for f in fps for p in f["pads"]}
    print("pads", [(r, p["xy_nm"], p["net"]) for r, p in pads.items()], flush=True)

    def trace(a, b, *corners):
        assert pads[a]["net"] == pads[b]["net"]
        return dict(
            net=pads[a]["net"],
            layer="F.Cu",
            width_nm=200000,
            points=[pads[a]["xy_nm"], *corners, pads[b]["xy_nm"]],
        )

    routes = [
        trace("R1.1", "C2.1"),
        trace("R1.2", "C2.2"),
        trace("C2.1", "U1.2"),
        trace("C2.2", "U1.1"),
        trace("U1.3", "C1.1"),
        trace("C1.1", "J1.1"),
        trace("C1.2", "J1.2"),
        trace("U1.1", "C1.2", nm(50, 37), nm(55, 37)),
    ]
    pcb = tool(
        "cf_draft",
        revision=draft["digest"],
        layout=layout["digest"],
        placements=positions,
        routes=routes,
    )
    assert "validation" in pcb, pcb
    v = pcb["validation"]
    assert v["unrouted"] == 0 and not v["new_or_uncertain"] and v["allowed"], v
    commit(pcb)
    fab = tool("cf_manufacture", revision=pcb["digest"])
    assert "output" in fab, fab
    with zipfile.ZipFile(fab["output"]) as z:
        bom = z.read(next(n for n in z.namelist() if n.endswith("BOM.csv"))).decode(
            "utf8"
        )
        for name in (
            ["100n", "10u", "4.7k", "X7R", "1%"]
            + [p[k] for p in parts[:4] for k in ("footprint",)]
            + [p["properties"]["MPN"] for p in parts[:4]]
        ):
            assert name in bom, bom
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
    print("PASS regulator, verified packages, ERC/DRC, routing and ZIP BOM", root)
finally:
    server.stdin.close()
    server.wait(timeout=10)
