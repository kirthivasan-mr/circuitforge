"""MCP placement benchmark. Set CF_BASELINE=1 for the pre-phase executable."""

import os
import time
import agent_client as client
from agent_client import tool, nm, server

old = os.getenv("CF_BASELINE") == "1"
ids = [
    "Connector:USB_C_Receptacle",
    "Connector_Audio:AudioJack3",
    "MCU_Microchip_ATtiny:ATtiny85-20P",
    "Device:R",
    "Device:C",
]
packages = [
    "Connector_USB:USB_C_Receptacle_JAE_DX07S024WJ3R400",
    "Connector_Audio:Jack_3.5mm_CUI_SJ-3523-SMT_Horizontal",
    "Package_DIP:DIP-8_W7.62mm",
    "Resistor_SMD:R_0603_1608Metric",
    "Capacitor_SMD:C_0603_1608Metric",
]
refs = ["J1", "J2", "U1", "R1", "C1"]
start = time.perf_counter()
try:
    query = dict(query="library", source="kicad")
    pages = (
        [tool("cf_inspect", **query, symbol=i) for i in ids]
        if old
        else tool("cf_inspect", **query, ids=ids)["results"]
    )
    for i, page in enumerate(pages):
        assert page["symbols"][0]["lib"] == ids[i], page
    lib_bytes = client.reply_bytes
    symbols = [
        dict(
            reference=r,
            lib=i,
            footprint=f,
            value=v,
            xy=nm(38.1 + 38.1 * j, 76.2),
            angle=0,
        )
        for j, (r, i, f, v) in enumerate(
            zip(refs, ids, packages, ["USB", "Audio", "ATtiny85", "5k1", "100n"])
        )
    ]
    pins = (
        ["A" + str(i) for i in range(1, 13)]
        + ["B" + str(i) for i in range(1, 13)]
        + ["SH"]
    )
    labels = [
        dict(pin=p, text=n)
        for n, ps in {
            "TEST": ["J1.B5", "R1.1", "U1.5", "J2.T"],
            "RETURN": ["J1.A1", "R1.2", "C1.2", "J2.S"],
            "AUX": ["C1.1", "U1.6", "J2.R"],
        }.items()
        for p in ps
    ]
    nc = [
        "J1." + p
        for p in pins
        if p not in ("B5", "A1", "A12", "B1", "B12", "A9", "B4", "B9")
    ] + ["U1." + str(i) for i in (1, 2, 3, 4, 7, 8)]

    def commit(d):
        if "validation" in d and "autoroute" in d["validation"]:
            assert d["validation"]["unrouted"] == 0
            if not old:
                assert d["validation"]["edges"] == layout["edges"]
        assert d.get("validation", {}).get("allowed"), str(
            d.get("error", d.get("validation", {}).get("new_or_uncertain"))
        )[:650]
        out = tool(
            "cf_transaction",
            action="commit",
            transaction=d["transaction"],
            digest=d["digest"],
        )
        return tool("cf_open", path=out["output"])["revision"]

    rev = commit(
        tool(
            "cf_draft",
            revision=pages[0]["revision"],
            sheets=[
                dict(
                    file="Blank.kicad_sch",
                    symbols=symbols,
                    labels=labels,
                    no_connect=nc,
                )
            ],
        )
    )
    places = [
        dict(reference="J1", x_nm=16_500_000, y_nm=55_000_000, rotation=0),
        dict(reference="J2", x_nm=80_000_000, y_nm=71_500_000, rotation=0),
    ]
    if not old:
        places[0]["edge"] = "left"
        places[1]["edge"] = "bottom"
    layout = tool("cf_layout", revision=rev, placements=places)
    if old:
        assert "off-board" in layout["error"]
        places[0]["x_nm"] += 500000
        places[1]["y_nm"] = 70_500_000
        layout = tool("cf_layout", revision=rev, placements=places)
    else:
        assert {x["reference"]: x["overhang_nm"] for x in layout["edges"]} == {
            "J1": 0,
            "J2": 500000,
        }, layout.get("edges")
    assert "digest" in layout, str(layout)[:500]
    commit(
        tool(
            "cf_draft",
            revision=rev,
            layout=layout["digest"],
            placements=places,
            autoroute=dict(passes=5),
        )
    )
    assert client.failed_calls == int(old)
    print(
        "PASS",
        dict(
            calls=client.seq,
            failed=client.failed_calls,
            library_bytes=lib_bytes,
            bytes=client.reply_bytes,
            seconds=round(time.perf_counter() - start, 3),
        ),
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
