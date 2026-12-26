"""Select on the board and the sheet: bodies, box, Ctrl+A, group move, copy, delete.

U1: a click on the body of a part must select it, also after an agent stopped.
Usage: python tests/select_ui.py [exe]
"""

import private  # noqa: F401
import os
import subprocess
from editor_wait import until
from playwright.sync_api import sync_playwright

os.environ["CIRCUITFORGE_TEST_LIVE"] = "1"
from agent_client import board, exe, root, rpc, server, tool, nm  # noqa: E402

gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = gui.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1440, "height": 880})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url)
        until(page, "typeof model !== 'undefined' && !!model && !busy && !recovering")
        rpc("initialize", dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="select-test", version="1")))

        def save(draft):
            assert draft["validation"]["allowed"], draft
            tool("cf_transaction", action="commit", transaction=draft["transaction"], digest=draft["digest"])
            return tool("cf_inspect", query="summary")["revision"]

        # An agent draws and places three parts, then stops.
        nets = dict(R1=["A", "B"], R2=["B", "C"], J1=["A", "B", "C"])
        places = dict(R1=(101.6, 63.5), R2=(127, 63.5), J1=(114.3, 88.9))
        symbols = [
            dict(lib="CircuitForge:" + ("Header_3" if r == "J1" else "Resistor"), reference=r, value="X1" if r == "J1" else "330", xy=nm(*xy), angle=0)
            for r, xy in places.items()
        ]
        labels = [dict(pin=f"{r}.{i + 1}", text=n) for r, names in nets.items() for i, n in enumerate(names)]
        rev = save(tool("cf_draft", revision=tool("cf_inspect", query="summary")["revision"], sheets=[dict(file="Blank.kicad_sch", symbols=symbols, labels=labels)]))
        poses = [dict(reference=r, x_nm=nm(x)[0], y_nm=nm(y)[0], rotation=0) for r, x, y in [("R1", 30, 30), ("R2", 60, 30), ("J1", 45, 50)]]
        size = dict(width_nm=100_000_000, height_nm=70_000_000)
        made = tool("cf_layout", revision=rev, placements=poses, board=size)
        rev = save(tool("cf_draft", revision=rev, layout=made["digest"], placements=poses, board=size))
        pads = {(f["ref"], p["number"]): p for f in made["pads"]["footprints"] for p in f["pads"]}
        a, b = pads["R1", "2"], pads["R2", "1"]
        save(tool("cf_draft", revision=rev, routes=[dict(net=a["net"], layer="F.Cu", width_nm=400000, points=[a["xy_nm"], nm(45, 38), b["xy_nm"]])]))
        until(page, "following && parts.length === 3 && scene.tracks.length === 2")
        until(page, "!following && !busy", timeout=40000)

        def at(x, y):
            return page.evaluate("([x, y]) => { const q = canvas.getBoundingClientRect(); return [q.x + X + x * S, q.y + Y + y * S]; }", [x, y])

        def body(ref):
            """A point on the part's body that is not on a pad or its origin."""
            return page.evaluate(
                "r => { const p = parts.find(p => p.ref === r), [a, b, c, d] = p.box, u = a + (c - a) * .5, v = b + (d - b) * .1;"
                " const t = rad(p.angle_deg); return [p.x + u * Math.cos(t) - v * Math.sin(t), p.y + u * Math.sin(t) + v * Math.cos(t)]; }",
                ref,
            )

        def drag(start, end, shift=False):
            page.mouse.move(*at(*start))
            page.mouse.down()
            page.mouse.move(*at((start[0] + end[0]) / 2, (start[1] + end[1]) / 2))
            page.mouse.move(*at(*end))
            page.mouse.up()

        spots = "() => Object.fromEntries(parts.map(p => [p.ref, [p.x, p.y]]))"
        chosen = "groupSize() ? groupItems().map(p => p.ref).sort().join() : chosen && chosen.ref"

        # U1: right after the agent stops, Select picks parts by their body and never pans.
        assert "on" in page.get_attribute("#select", "class")
        page.keyboard.press("Escape")
        view = page.evaluate("[X, Y]")
        for ref in nets:
            page.mouse.click(*at(*body(ref)))
            assert page.evaluate(chosen) == ref, (ref, page.evaluate(chosen))
        drag([15, 65], [17, 68])
        assert page.evaluate("[X, Y]") == view, "Select must not pan"

        # A box selects what it encloses. The group moves as one undo step with its track.
        before = page.evaluate(spots)
        drag([20, 22], [75, 42])
        assert page.evaluate(chosen) == "R1,R2"
        page.screenshot(path=root / "group.png")
        start = body("R2")
        drag(start, [start[0] + 5, start[1] - 3])
        after = page.evaluate(spots)
        for ref in ("R1", "R2"):
            assert [round(n - o, 3) for n, o in zip(after[ref], before[ref])] == [5, -3], after
        assert after["J1"] == before["J1"] and page.evaluate("past.length") == 1
        bend = page.evaluate("liveCopper().tracks.flatMap(t => t.points).some(([x, y]) => Math.abs(x - 50) < 1e-6 && Math.abs(y - 35) < 1e-6)")
        assert bend, "a track between two moved parts keeps its shape"
        page.keyboard.press("Control+z")
        assert page.evaluate(spots) == before and not page.evaluate("pendingCount()")

        # U2: Ctrl+A selects every component, and only text while a text field has the focus.
        page.keyboard.press("Control+a")
        assert page.evaluate(chosen) == "J1,R1,R2"
        assert page.evaluate("String(getSelection())") == ""
        page.fill("#filter", "R1")
        page.keyboard.press("Control+a")
        assert page.evaluate("[filter.selectionStart, filter.selectionEnd]") == [0, 2]
        page.fill("#filter", "")
        page.mouse.click(*at(15, 65))
        assert page.evaluate("groupSize()") == 0
        page.mouse.click(*at(*body("R1")))
        page.keyboard.down("Control")
        page.mouse.click(*at(*body("J1")))
        page.keyboard.up("Control")
        assert page.evaluate(chosen) == "J1,R1"

        # The sheet: move, copy and delete together, each undone in one step.
        page.click("#schematic")
        page.keyboard.press("Control+a")
        assert page.evaluate(chosen) == "J1,R1,R2"
        assert page.evaluate("[...bulkTargets.querySelectorAll('input:checked')].length") == 2
        where = "() => Object.fromEntries(sheet.symbols.map(p => [p.ref, p.xy]))"
        before = page.evaluate(where)
        # The header is picked by its body, away from its origin.
        grab = page.evaluate("(() => { const [a, b, c, d] = symbolArea(sheet.symbols.find(p => p.ref === 'J1'), false); return [(a + c) / 2, b + (d - b) * .12]; })()")
        drag(grab, [grab[0] + 12.7, grab[1] + 5.08])
        after = page.evaluate(where)
        assert all([round(n - o, 3) for n, o in zip(after[r], before[r])] == [12.7, 5.08] for r in before), after
        page.keyboard.press("Control+z")
        assert page.evaluate(where) == before
        page.keyboard.press("Control+a")
        page.keyboard.press("Control+c")
        page.mouse.move(*at(114.3, 115))
        page.keyboard.press("Control+v")
        assert page.evaluate("sheet.symbols.map(p => p.ref).sort().join()") == "J1,J2,R1,R2,R3,R4"
        assert page.evaluate(chosen) == "J2,R3,R4"
        assert page.evaluate("sheet.symbols.find(p => p.ref === 'R4').value") == "330"
        page.keyboard.press("Delete")
        assert page.evaluate("sheet.symbols.length") == 3
        page.keyboard.press("Control+z")
        page.keyboard.press("Control+z")
        assert page.evaluate("sheet.symbols.length === 3 && !pendingCount()")
        assert not errors, errors
        browser.close()
    print("PASS select by body after an agent, box, group move with tracks, Ctrl+A, copy, paste, delete, undo", root)
finally:
    gui.kill()
    server.kill()
