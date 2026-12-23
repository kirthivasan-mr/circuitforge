"""Place vias by hand in the PCB editor, check them in KiCad and save."""

import private  # noqa: F401
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)


def project(name, change=lambda text: text):
    board = shutil.copytree("samples/Probe", root / name) / "Probe.kicad_pcb"
    board.write_text(change(board.read_text()), newline="\n")
    pro = board.with_suffix(".kicad_pro")
    settings = json.loads(pro.read_text())
    settings["net_settings"] = {
        "classes": [
            {"name": "Default", "clearance": 0.2, "track_width": 0.25, "via_diameter": 0.6, "via_drill": 0.3},
            {"name": "Wide", "clearance": 0.2, "track_width": 0.25, "via_diameter": 0.7, "via_drill": 0.35},
        ],
        "netclass_patterns": [{"netclass": "Wide", "pattern": "SIG*"}],
        "netclass_assignments": None,
    }
    pro.write_text(json.dumps(settings))
    return board


def plane(text):
    """No track between the pads: a filled plane on the back has to join them."""
    lines = [n for n in text.splitlines() if not n.startswith(" (segment")]
    assert lines[-1] == ")"
    lines[-1] = """ (zone (net 1) (net_name "SIGNAL") (layer "B.Cu") (uuid "b1d70020-1111-4000-b222-abcdef0123aa") (hatch edge 0.5)
  (connect_pads (clearance 0.3)) (min_thickness 0.25) (fill yes (thermal_gap 0.5) (thermal_bridge_width 0.5))
  (polygon (pts (xy 11 11) (xy 49 11) (xy 49 34) (xy 11 34))))
)"""
    return "\n".join(lines) + "\n"


routed, planar, shoved = project("Routed"), project("Plane", plane), project("Shove")
server = subprocess.Popen(
    [exe, "--serve", routed], stdout=subprocess.PIPE, text=True
)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(server.stdout.readline().strip())

        def wait():
            expect(page.locator("#open")).to_be_enabled(timeout=120000)

        def at(x, y):
            return page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
                [x, y],
            )

        def tap(x, y):
            page.mouse.click(*at(x, y))

        def key(k, x, y):
            page.mouse.move(*at(x, y))
            page.keyboard.press(k)

        def hint(text):
            expect(page.locator("#hint")).to_contain_text(text)

        def load(board):
            page.click("#open")
            page.fill("#path", str(board))
            page.click("#loadpath button")
            wait()
            expect(page.locator("#file")).to_have_attribute("title", re.compile(re.escape(board.parent.name)))
            page.click("#fit")

        def check():
            page.click("#issues")
            wait()
            state = page.evaluate("preview?.validation")
            print(page.locator("#result").inner_text(), flush=True)
            return state

        def save():
            page.click("#save")
            wait()
            until(page, "!preview && !pendingCount()")

        wait()
        page.click("#fit")
        expect(page.locator("#via")).to_be_disabled()
        # Outside routing V still selects.
        page.click("#pan")
        page.keyboard.press("v")
        assert page.evaluate("mode") == "select"

        page.click("#route")
        tap(20, 18)
        expect(page.locator("#via")).to_be_enabled()
        key("v", 20, 18)
        hint("Move away")
        key("v", 20, 28)
        hint("Cannot join")
        assert page.evaluate("line.vias.length") == 0
        # V at the pointer, then the button for the second via.
        tap(20, 22)
        key("v", 26, 22)
        hint("Via 0.7 / 0.35 mm")
        assert page.locator("#copper").input_value() == "B.Cu"
        key("v", 26, 22)
        hint("already a via")
        page.select_option("#viaSize", ".8/.4")
        tap(26, 26)
        tap(34, 26)
        page.click("#via")
        page.mouse.move(*at(34, 22))
        page.screenshot(path=root / "drawing.png")
        tap(34, 22)
        assert page.locator("#copper").input_value() == "F.Cu"
        tap(40, 22)
        tap(40, 18)
        r = page.evaluate("routes[0]")
        assert [(r["points"][v["point"]], v["size"], v["drill"]) for v in r["vias"]] == [
            ([26, 22], 0.7, 0.35),
            ([34, 22], 0.8, 0.4),
        ], r
        # Corners away from the vias are bevelled.
        assert [20, 22] not in r["points"] and [26, 26] not in r["points"], r
        assert page.evaluate("legs(routes[0]).map(g=>g.layer)") == ["F.Cu", "B.Cu", "F.Cu"]
        page.click("#undo")
        assert page.evaluate("routes.length") == 0
        page.click("#redo")
        assert page.evaluate("routes[0].vias.length") == 2
        # A reload restores the vias with the draft.
        until(page, "saveTimer === null")
        page.wait_for_timeout(1000)
        page.reload()
        wait()
        until(page, "routes.length === 1 && routes[0].vias.length === 2")
        page.click("#fit")
        page.screenshot(path=root / "drawn.png")
        v = check()
        assert v["allowed"] and [(t["from"], t["to"]) for t in v["transitions"]] == [
            ("F.Cu", "B.Cu"),
            ("B.Cu", "F.Cu"),
        ], v
        save()
        assert page.evaluate("scene.vias.map(v=>[v.xy,v.size,v.drill,v.net])") == [
            [[26, 22], 0.7, 0.35, "SIGNAL"],
            [[34, 22], 0.8, 0.4, "SIGNAL"],
        ]
        assert routed.read_text().count("(via ") == 2

        # Short tracks that end in vias join two pads through a plane.
        load(planar)
        page.select_option("#viaSize", "")
        for x, end in [(20, 23), (40, 37)]:
            page.click("#route")
            tap(x, 18)
            key("v", end, 21)
            page.keyboard.press("Enter")
            # The next track starts on the front again.
            assert page.locator("#copper").input_value() == "F.Cu"
        assert page.evaluate("routes.map(r=>r.vias.length)") == [1, 1]
        v = check()
        assert v["allowed"] and v["unrouted"] == 0, v
        page.screenshot(path=root / "plane.png")
        save()

        # Shove takes the vias along.
        load(shoved)
        page.check("#shove")
        page.click("#route")
        tap(20, 18)
        key("v", 24, 22)
        key("v", 36, 22)
        tap(40, 18)
        until(page, "preview?.copper && !busy", 120000)
        assert page.evaluate("preview.validation.allowed && scene.vias.length") == 2
        assert not errors, errors
        browser.close()
        print("PASS hand-placed vias: sizes, refusals, undo, recovery, DRC, save, plane and shove", root)
finally:
    server.terminate()
    server.wait(timeout=10)
