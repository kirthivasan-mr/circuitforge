"""Installed KiCad 10 catalog, multi-unit and power-symbol integration."""

import json
from pathlib import Path
import os
import subprocess
from agent_client import board, exe, original, server, tool, nm, root


def lookup(name, **extra):
    data = tool("cf_inspect", query="library", full=True, source="kicad", filter=name, **extra)
    assert "symbols" in data, data
    return data["symbols"][0]


def part(lib, ref, value, xy, **fields):
    return dict(lib=lib, reference=ref, value=value, xy=xy, angle=0, **fields)


def draft(parts):
    return tool(
        "cf_draft", revision=rev, sheets=[dict(file="Blank.kicad_sch", symbols=parts)]
    )


try:
    data = tool("cf_inspect", query="library", full=True)
    rev = data["revision"]
    assert len(data["symbols"]) == 15
    assert data["symbols"][0]["source"] == "builtin"
    page = tool("cf_inspect", query="library", full=True, source="kicad", filter="amplifier")
    assert page["next"] == 25, page
    assert lookup("amplifier", offset=25)["lib"] != page["symbols"][0]["lib"]
    assert lookup("Device:C", kind="capacitance", pin_count=2)["lib"] == "Device:C"
    packages = tool(
        "cf_inspect",
        query="library", full=True,
        source="kicad",
        item="footprint",
        filter="Capacitor_SMD:C_0402",
    )
    assert packages["total"] > 0
    op = lookup("Amplifier_Operational:LM358")
    assert op["units"] == 3 and op["pin_count"] == 8, op
    assert {p["unit"] for p in op["pins_by_angle"]["0"]} == {1, 2, 3}
    units = [
        part(op["lib"], "U1", "LM358", nm(25.4 * i, 38.1), symbol_unit=i)
        for i in range(1, 4)
    ]
    assert "duplicate" in draft([units[0], units[0]])["error"]
    mcu = lookup("MCU_ST_STM32F0:STM32F030F4Px")
    pin = next(p for p in mcu["pins_by_angle"]["0"] if p["alternates"])
    alt = pin["alternates"][0]["name"]
    chip = part(
        mcu["lib"], "U2", mcu["value"], nm(152.4, 76.2), alternates={pin["number"]: alt}
    )
    staged = draft(units + [chip])
    assert "validation" in staged, staged
    candidate = (
        root / ".circuitforge" / staged["transaction"] / "candidate" / "Blank.kicad_sch"
    )
    text = candidate.read_text(encoding="utf8")
    assert (
        "(extends " not in text
        and f'(pin "{pin["number"]}" (alternate "{alt}")' in text
    )
    erc = (candidate.parent.parent / "after-erc.json").read_text(encoding="utf8")
    assert alt in erc, "KiCad must see the chosen alternate function"
    assert text.count('(lib_id "Amplifier_Operational:LM358")') == 3
    assert tool("cf_transaction", action="abort", transaction=staged["transaction"])[
        "aborted"
    ]

    parts = []
    r = lookup("Device:R")
    for i in [1, 2]:
        xy = nm(50.8 * i, 76.2)
        parts.append(part(r["lib"], f"R{i}", "4k7", xy))
        for j, pin in enumerate(r["pins_by_angle"]["0"]):
            loc = [x + d for x, d in zip(xy, pin["offset_nm"])]
            name = ["VCC", "GND"][j]
            parts.append(part("power:" + name, f"#PWR{2 * i + j}", name, loc))
            if i == 1:
                parts.append(part("power:PWR_FLAG", f"#FLG{j + 1}", "PWR_FLAG", loc))
    result = draft(parts)
    assert "validation" in result, result
    candidate = (
        root / ".circuitforge" / result["transaction"] / "candidate" / "Blank.kicad_sch"
    )
    net = root / "power.net"
    subprocess.run(
        [
            os.environ["CIRCUITFORGE_KICAD"],
            "sch",
            "export",
            "netlist",
            "-o",
            net,
            candidate,
        ],
        check=True,
    )
    text = net.read_text(encoding="utf8")
    assert '(name "GND")' in text and '(name "VCC")' in text
    assert result["validation"]["allowed"], result["validation"]
    out = tool(
        "cf_transaction",
        action="commit",
        transaction=result["transaction"],
        digest=result["digest"],
    )["output"]
    assert Path(out).is_dir()
    offline = dict(os.environ, KICAD10_SYMBOL_DIR=str(root / "missing-library"))
    saved = json.loads(
        subprocess.check_output(
            [exe, Path(out) / board.name, "inspect", json.dumps({"query": "sheet"})],
            env=offline,
        )
    )
    assert len(saved["symbols"]) == len(parts)
    assert {d["lib"] for d in saved["defs"]} >= {"Device:R", "power:VCC", "power:GND"}
    tool("cf_open", path=out)
    resolved = tool("cf_inspect", query="connectivity")
    assert len(resolved["items"]) == 2
    assert all(len(n["pins"]) == 2 for n in resolved["items"])
    local = tool("cf_inspect", query="library", full=True, source="project", filter="Device:R")
    assert local["symbols"][0]["pin_count"] == 2
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
    print(
        "PASS installed search, derived units, alternate pin, embedded library and global nets"
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
