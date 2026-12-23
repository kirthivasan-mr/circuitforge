"""MCP connect and paths: Rust resolves pins, splits saved wires and adds junctions.

R1 and R2 form a ring (connect). A second draft places R3 between the two ring
wires and branches into each wire's interior (paths), so both saved wires are
split and get a junction. KiCad's netlist must then put R3 on both nets.
"""

from agent_client import board, original, server, tool, nm, nets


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
    lib = tool("cf_inspect", query="library", full=True, filter="CircuitForge:Resistor")
    rev = lib["revision"]
    (res,) = [d for d in lib["symbols"] if d["lib"] == "CircuitForge:Resistor"]
    sheet = board.with_suffix(".kicad_sch").name
    y, low = 76.2, 101.6

    def part(ref, x, yy, angle):
        return dict(
            id=None,
            lib=res["lib"],
            reference=ref,
            value="10k",
            xy=nm(x, yy),
            angle=angle,
        )

    ring = [
        {"from": "R1.2", "to": "R2.1"},
        {
            "from": "R2.2",
            "to": "R1.1",
            "via": [nm(137.16, low), nm(91.44, low), nm(91.44, y)],
        },
    ]
    d = tool(
        "cf_draft",
        revision=rev,
        sheets=[
            dict(
                file=sheet,
                symbols=[part("R1", 101.6, y, 0), part("R2", 127.0, y, 0)],
                connect=ring,
            )
        ],
    )
    commit(d)
    saved = tool("cf_inspect", query="sheet")
    pins = {
        (s["ref"], p["number"]): p["xy_nm"] for s in saved["symbols"] for p in s["pins"]
    }
    left, right = pins["R1", "2"], pins["R2", "1"]
    assert left[1] == right[1], "R1.2 to R2.1 should be one straight wire"
    x = (left[0] + right[0]) // 2
    # R3 vertical at x, between the ring wire at y and the return wire at low.
    r3 = part("R3", x / 1e6, (y + low) / 2, 90)
    ends = sorted(
        (
            [a + b for a, b in zip(r3["xy"], p["offset_nm"])]
            for p in res["pins_by_angle"]["90"]
        ),
        key=lambda p: p[1],
    )
    d = tool(
        "cf_draft",
        revision=saved["revision"],
        sheets=[
            dict(
                file=sheet,
                symbols=[r3],
                paths=[[[x, left[1]], ends[0]], [ends[1], [x, nm(low)[0]]]],
            )
        ],
    )
    commit(d)
    after = tool("cf_inspect", query="sheet")
    joints = [n for n in after["annotations"] if n["kind"] == "junction"]
    assert len(joints) == 2, joints
    assert len(after["wires"]) == len(saved["wires"]) + 4, after["wires"]
    got = nets(tool("cf_inspect", query="connectivity"))
    print("nets", got, flush=True)
    assert len(got) == 2 and all(len(n) == 3 for n in got), got
    assert {p for n in got for p in n} == {
        "R1.1",
        "R1.2",
        "R2.1",
        "R2.2",
        "R3.1",
        "R3.2",
    }
    # A wire straight across R3's top pin is refused, naming the pin.
    g = nm(2.54)[0]
    over = tool(
        "cf_draft",
        revision=after["revision"],
        sheets=[dict(file=sheet, paths=[[[x - g, ends[0][1]], [x + g, ends[0][1]]]])],
    )
    assert "error" in over and "passes over pin R3." in over["error"], over
    bad = tool(
        "cf_draft",
        revision=after["revision"],
        sheets=[dict(file=sheet, connect=[{"from": "R9.1", "to": "R1.1"}])],
    )
    assert "error" in bad and "R9.1" in bad["error"], bad
    assert (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    ) == original
    print(
        "PASS connect ring, two branch splits, two junctions, KiCad nets, wire over pin and unknown pin refused"
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
