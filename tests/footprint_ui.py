"""Replace the footprint of placed parts, from the board and the schematic, and ask
for placement advice. Parts keep their place, side and nets, and KiCad agrees.

Usage: python tests/footprint_ui.py [exe]"""

import private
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

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
name = "USB-C 3.3 V supply"
board = shutil.copytree(f"samples/Examples/{name}", root / "Board") / f"{name}.kicad_pcb"
print("Test root", root, flush=True)
IDLE = "() => typeof model !== 'undefined' && model && model.path && !busy && !recovering && !following"
PARTS = "Object.fromEntries(parts.map(p => [p.ref, {lib: p.library, at: [p.x, p.y, p.angle_deg, p.layer], nets: p.pads.map(q => q.number + ' ' + q.net).sort()}]))"


def drc():
    out = root / "drc.json"
    kicad = os.environ.get("CIRCUITFORGE_KICAD") or str(Path(private._home) / "Programs/KiCad/10.0/bin/kicad-cli.exe")
    subprocess.run([kicad, "pcb", "drc", "--schematic-parity", "--format", "json", "-o", out, board], check=True, capture_output=True)
    return json.loads(out.read_text(encoding="utf8"))


server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: (errors.append(str(e)), print(e, flush=True)))
        page.goto(server.stdout.readline().strip())
        until(page, IDLE)
        start = page.evaluate(PARTS)

        def replace(text, wanted, everything=False):
            page.click("#changeFootprint")
            expect(page.locator("#footprintDlg")).to_be_visible()
            if everything:
                page.check("#footprintAny")
            page.fill("#footprintFilter", text)
            page.locator("#footprintDlg .row").filter(has_text=wanted).first.click(timeout=60000)
            if everything:
                expect(page.locator("#footprintNote")).to_contain_text("not in the usual list")
            page.screenshot(path=root / f"pick-{text}.png")
            page.click("#footprintGo")
            expect(page.locator("#pcbChanges")).to_be_visible(timeout=180000)
            expect(page.locator("#syncRows tr")).to_have_count(1)
            expect(page.locator("#syncRows tr").first).to_contain_text("new footprint")
            page.screenshot(path=root / f"review-{text}.png")
            page.click("#closeChanges")

        def save():
            expect(page.locator("#save")).to_be_enabled(timeout=60000)
            page.click("#save")
            until(page, "!busy && !pendingCount()")

        # From the board: another size from the usual list. Nothing is saved before the click.
        before = board.read_bytes()
        page.evaluate("select(parts.find(p => p.ref === 'R3'))")
        replace("0603", "R_0603_1608Metric")
        assert board.read_bytes() == before
        save()
        now = page.evaluate(PARTS)
        assert now["R3"]["lib"] == "Resistor_SMD:R_0603_1608Metric", now["R3"]
        assert {**now, "R3": {**now["R3"], "lib": start["R3"]["lib"]}} == start
        report = drc()
        assert not report["schematic_parity"], report["schematic_parity"]
        print("PASS replaced from the board", flush=True)

        # A part on the back, from the schematic, with a footprint outside the usual list.
        flipped = page.evaluate("""async () => {
            const p = parts.find(p => p.ref === 'R2'), d = makeDraft();
            d.moves = [{revision: model.revision, id: p.id, x_nm: Math.round(p.x * 1e6), y_nm: Math.round(p.y * 1e6), turns: 1, flip: true, tracks: 'keep'}];
            const r = await api('draft', {draft: d});
            return api('transaction', {transaction: r.transaction, digest: r.digest, action: 'commit'});
        }""")
        assert flipped["in_place"], flipped
        page.evaluate("async () => { clearDraft(); await syncDisk(); await reloadModel(); }")
        until(page, IDLE)
        back = page.evaluate(PARTS)["R2"]
        assert back["at"][3] == "B.Cu", back
        page.click("#schematic")
        page.locator("#list button").filter(has_text=re.compile(r"^R2")).first.click()
        replace("C_1206_3216Metric", "Capacitor_SMD:C_1206_3216Metric", everything=True)
        save()
        page.evaluate("setView(false)")
        now = page.evaluate(PARTS)["R2"]
        assert now["lib"] == "Capacitor_SMD:C_1206_3216Metric" and {**now, "lib": back["lib"]} == back, (now, back)
        report = drc()
        assert not report["schematic_parity"], report["schematic_parity"]
        ids = page.evaluate("parts.find(p => p.ref === 'R2').pads.length")
        assert ids == 2
        print("PASS replaced on the back, outside the list", flush=True)

        # Advice: this board has tracks, so there are groups but no moves.
        page.evaluate("placementAdvice()")
        expect(page.locator("#adviceNote")).to_contain_text("has tracks", timeout=30000)
        expect(page.locator("#adviceDlg")).to_contain_text("J1, J2")
        assert page.is_disabled("#adviceGo")
        page.screenshot(path=root / "advice.png")
        page.keyboard.press("Escape")

        # A move that the advice suggests is one draft edit that undo takes back.
        page.evaluate("""() => { const real = api; api = async (op, v) => op !== 'placement' ? real(op, v) : ({
            groups: {connector: [], power: [], noisy: [], sensitive: []}, after: 0, warnings: [{message: 'C2 is near.'}],
            moves: [{id: parts.find(p => p.ref === 'C2').id, reference: 'C2', x_nm: 1000000, y_nm: 2000000}]}); placementAdvice(); }""")
        expect(page.locator("#adviceGo")).to_be_enabled(timeout=30000)
        page.click("#adviceGo")
        assert page.evaluate("[pendingCount(), parts.find(p => p.ref === 'C2').x]") == [1, 1]
        page.click("#undo")
        assert page.evaluate("pendingCount()") == 0
        assert not errors, errors
        browser.close()
    print("PASS placement advice")
finally:
    server.kill()
