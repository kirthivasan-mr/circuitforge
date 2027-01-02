"""Copper pours in the editor: change, reshape, draw, undo, save and delete.
Works on a copy of an example board.

Usage: python tests/pours_ui.py [exe]"""

import private  # noqa: F401
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
source = Path("samples/Examples/Blinking LED")
skip = shutil.ignore_patterns(".history", ".circuitforge", "*.lck", "*.kicad_prl")
board = shutil.copytree(source, lab / "Pours", ignore=skip) / "Blinking LED.kicad_pcb"
IDLE = "typeof model !== 'undefined' && !!model && !busy && !recovering && !following"

server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = server.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=880))
        failed = []
        page.on("pageerror", lambda e: failed.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(url)
        until(page, IDLE)
        ev = page.evaluate

        def at(x, y):
            """Screen position of a point on the board."""
            return ev("([x, y]) => { const r = canvas.getBoundingClientRect(); return [r.x + X + x * S, r.y + Y + y * S]; }", [x, y])

        def click(x, y):
            page.mouse.click(*at(x, y))

        def drag(a, b):
            page.mouse.move(*at(*a))
            page.mouse.down()
            for i in range(1, 6):
                page.mouse.move(*at(*(p + (q - p) * i / 5 for p, q in zip(a, b))))
            page.mouse.up()

        def save():
            page.click("#save")
            until(page, "!busy && !preview?.transaction && !pendingCount()")

        # Select the ground pour of the back by its edge and change it.
        ev("hidden.delete('Zones'); layers(); paint(); $('copper').value = 'B.Cu'")
        saved = ev("livePours().map(g => ({net: g.net, layer: g.layer, held: g.held ?? null}))")
        assert len(saved) == 2 and all(g["held"] is None for g in saved), saved
        back = ev("livePours().find(g => g.layer === 'B.Cu')")
        (ax, ay), (bx, by) = back["points"][:2]
        on = [ax + (bx - ax) * 0.3, ay + (by - ay) * 0.3]
        click(*on)
        assert ev("pickedPour()?.id") == back["id"]
        expect(page.locator("#info h2")).to_have_text("Copper pour")
        page.fill("#pourGapNow", "0.45")
        page.press("#pourGapNow", "Tab")
        assert ev("pickedPour().clearance_nm") == 450000 and ev("pendingCount()") == 1
        page.click("#undo")
        assert ev("pickedPour().clearance_nm") == back["clearance_nm"] and ev("pendingCount()") == 0
        page.click("#redo")
        # Move a corner, add one in the middle of a side, and take it away again.
        cx, cy = back["points"][0]
        sign = lambda v, mid: 1 if v < mid else -1
        mid = ev("[pcbBounds.cx, pcbBounds.cy]")
        drag((cx, cy), (cx + 2 * sign(cx, mid[0]), cy + sign(cy, mid[1])))
        moved = ev("pickedPour().points[0]")
        assert moved != [cx, cy], moved
        a, b = ev("[pickedPour().points[1], pickedPour().points[2]]")
        half = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]
        drag(half, (half[0] + 2 * sign(half[0], mid[0]), half[1]))
        assert ev("pickedPour().points.length") == len(back["points"]) + 1
        drag(ev("pickedPour().points[2]"), ev("pickedPour().points[1]"))
        assert ev("pickedPour().points.length") == len(back["points"])
        page.screenshot(path=lab / "selected.png")

        # Draw a pour for another net inside the one of the front.
        page.keyboard.press("Escape")
        page.click("#newPour")
        expect(page.locator("#pourNet")).to_have_value(back["net"])
        net = ev("pourNets().find(n => /5V|VCC|VBUS/.test(n)) || pourNets()[1]")
        page.select_option("#pourNet", net)
        page.select_option("#pourLayer", "F.Cu")
        page.screenshot(path=lab / "dialog.png")
        page.click("#pourDraw")
        pad = ev("net => { for (const p of parts) for (const k of p.pads) if (k.net === net) return [p.x + k.dx, p.y + k.dy]; }", net)
        x, y = pad
        before = ev("pendingCount()")
        for p in [(x - 2, y - 2), (x + 2, y - 2), (x + 2, y + 2)]:
            click(*p)
        # A wrong corner can be taken back.
        click(x + 1, y - 3)
        page.keyboard.press("Backspace")
        click(x - 2, y + 2)
        page.screenshot(path=lab / "drawing.png")
        page.keyboard.press("Enter")
        new = ev("pickedPour()")
        assert new and new["net"] == net and len(new["points"]) == 4, new
        # The small pour goes before the large one of the ground.
        assert new["priority"] == 1, new
        assert ev("pendingCount()") == before + 1
        page.keyboard.press("Control+z")
        assert ev("pours.added.length") == 0
        page.keyboard.press("Control+y")
        assert ev("pours.added.length") == 1

        # A crossed outline is refused.
        why = ev("badOutline([[0,0],[5,5],[5,0],[0,5]])")
        assert "crosses" in why, why

        text = board.read_text(encoding="utf8")
        # An unsaved pour survives a restart.
        ev("saveNow()")
        page.reload()
        until(page, IDLE + " && pendingCount() > 1")
        assert ev("pours.added.length") == 1 and ev("Object.keys(pours.changed).length") == 1
        save()
        now = board.read_text(encoding="utf8")
        assert now.count("(zone") == text.count("(zone") + 1
        assert now.count("(segment") == text.count("(segment")
        state = {g["id"]: g for g in ev("livePours()")}
        assert state[back["id"]]["clearance_nm"] == 450000
        assert state[back["id"]]["points"][0] == moved
        # KiCad filled every pour of the saved board.
        assert ev("scene.zone_outlines.every(g => g.filled)"), ev("scene.zone_outlines.map(g => g.filled)")
        assert ev("api('check', {revision: model.revision}).then(r => r.validation.unrouted)") == 0
        assert not ev("hidden.has('Zones')"), "a new pour stays visible after saving"
        page.screenshot(path=lab / "saved.png")

        # Delete the new one again.
        mine = next(g for g in state.values() if g["net"] == net)
        ev("id => pickPour(id)", mine["id"])
        page.keyboard.press("Delete")
        assert ev("pickedPour()") is None and ev("pendingCount()") == 1
        page.click("#changes")
        expect(page.locator("#events")).to_contain_text("Removed pour")
        save()
        assert board.read_text(encoding="utf8").count("(zone") == text.count("(zone")

        # The whole board in two clicks.
        page.click("#newPour")
        page.select_option("#pourNet", net)
        page.click("#pourWhole")
        box = ev("extent(pickedPour().points)")
        size = ev("[pcbBounds.w, pcbBounds.h]")
        assert abs(box[2] - box[0] - size[0] + 1) < 0.01 and abs(box[3] - box[1] - size[1] + 1) < 0.01, (box, size)
        assert not failed, failed
        browser.close()
        print("PASS pours: change, reshape, draw, undo, restore, save and delete")
finally:
    server.terminate()
    server.wait(timeout=15)
