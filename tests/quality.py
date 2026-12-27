"""Two capacitors on a routed starter. Test staged fabrication profiles and real outputs."""

import csv
import io
import json
import zipfile
from pathlib import Path
from agent_client import MM, board, nm, rpc, server, tool, original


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
            clientInfo=dict(name="profile-test", version="1"),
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
            dict(reference=ref, rotation=0, x_nm=(30 + 40*i) * MM, y_nm=(25 + 40 * i) * MM)
        )
    parts[0].update(
        Manufacturer="Example, Inc.",
        MPN="TEST-C1",
        Voltage="16V",
        Tolerance="5%",
        Dielectric="X7R",
    )
    rev = commit(
        tool(
            "cf_draft",
            revision=data["revision"],
            sheets=[dict(file="Blank.kicad_sch", symbols=parts, wires=wires)],
        )
    )
    layout = tool("cf_layout", revision=rev, placements=poses)
    args = dict(revision=rev, layout=layout["digest"], placements=poses)
    a, b = layout["pads"]["footprints"]
    pad1 = [p for p in a["pads"] if p["number"] == "1"][0]
    gnd = pad1["net"]
    signal = [p for p in a["pads"] if p["number"] == "2"][0]["net"]
    assert gnd and signal and gnd != signal
    # Both capacitor nets have explicit tracks so the manufacturing gate can check the board.
    track = [
        dict(
            net=p["net"], layer="F.Cu", width_nm=300000, points=[p["xy_nm"], q["xy_nm"]]
        )
        for p, q in zip(a["pads"], b["pads"])
    ]

    assert (
        "conflict"
        in tool(
            "cf_draft",
            **args,
            fab_profile="generic_2layer",
            autoroute={"copper_layers": 4},
        )["error"]
    )
    for count, finish in [(2, "Lead free HASL"), (4, "ENIG")]:
        profile = f"generic_{count}layer"
        draft = (
            tool("cf_draft", **args, routes=track, fab_profile=profile)
            if count == 2
            else tool("cf_draft", revision=rev, fab_profile=profile, accept=["layers_added"])
        )
        assert "validation" in draft, draft
        if count == 4:
            # More layers cost money, so without the user's yes they are blocked.
            held = tool("cf_draft", revision=rev, fab_profile=profile)
            assert held["validation"]["can_save"] is False and "layers_added" in held["next_step"], held
        v = draft["validation"]
        assert v["allowed"] and v["unrouted"] == 0, v
        assert not any(c["key"] == "missing_courtyard" for c in v["ignored_checks"])
        assert v["fab_profile"]["finish"] == finish
        assert v["fab_profile"]["rules_mm"]["min_clearance"] >= 0.2
        rev = commit(draft)
        rules = tool("cf_inspect", query="rules")["data"]
        assert rules["fab_profile"] == profile
        assert all(
            rules["design"][k] == val for k, val in v["fab_profile"]["rules_mm"].items()
        )
        fab = tool("cf_manufacture", revision=rev)
        assert "output" in fab, fab
        with zipfile.ZipFile(Path(fab["output"])) as z:
            job = json.loads(z.read("Blank-job.gbrjob"))
            assert (
                job["GeneralSpecs"]["Finish"] == finish
                and job["GeneralSpecs"]["LayerNumber"] == count
            )
            assert job["CircuitForgeFabricationProfile"] == v["fab_profile"]
            assert ("Blank-In1_Cu.gbr" in z.namelist()) == (count == 4)
            receipt = json.loads(z.read("Review.json"))
            assert receipt["validation"] == fab["validation"]
            assert {
                (w["reference"], w["kind"])
                for w in receipt["validation"]["bom_warnings"]
            } == {("C2", "missing_mpn"), ("C2", "missing_voltage")}
            rows = list(
                csv.DictReader(io.StringIO(z.read("BOM.csv").decode("utf-8-sig")))
            )
            c = next(x for x in rows if x["Refs"] == "C1")
            for key in ("Manufacturer", "MPN", "Voltage", "Tolerance", "Dielectric"):
                assert c[key] == parts[0][key], c
        print(
            "PASS", profile, finish, "project rules, copper layers, job, BOM, receipt"
        )
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
