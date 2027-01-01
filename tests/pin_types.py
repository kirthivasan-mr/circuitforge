"""Change the electrical type of a pin in the pin inspector and as an agent. KiCad's ERC
must use it, the board takes it over, and the library type comes back exactly.

Usage: python tests/pin_types.py [exe]"""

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
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
NAME = "USB-C 3.3 V supply"
board = shutil.copytree(f"samples/Examples/{NAME}", root / NAME) / f"{NAME}.kicad_pcb"
sheet = board.with_suffix(".kicad_sch")
original = sheet.read_bytes()
print("Test root", root, flush=True)

server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: (errors.append(str(e)), print(e, flush=True)))
        page.goto(server.stdout.readline().strip())
        until(page, "() => typeof model !== 'undefined' && model && model.path && !busy && !recovering")
        page.click("#schematic")

        def inspector(ref="U1"):
            page.evaluate("r => pickSymbol(sheet.symbols.find(s => s.ref === r))", ref)
            page.click("#editPinTypes")
            expect(page.locator("#pinDlg")).to_be_visible(timeout=30000)

        def save():
            """Check the draft and save it. Returns the validation."""
            done = page.evaluate("""async () => {
                const d = await api('draft', {draft: makeDraft()});
                await api('transaction', {transaction: d.transaction, digest: d.digest, action: 'commit'});
                clearDraft();
                await reloadModel();
                return d.validation;
            }""")
            return done

        out = page.evaluate("defFor(sheet.symbols.find(s => s.ref === 'U1')).pins.find(p => p.name === 'VOUT').number")
        pick = f"#pinDlg select[data-pin='{out}']"

        # Power symbols have no types to change.
        page.evaluate("pickSymbol(sheet.symbols.find(s => s.ref.startsWith('#')))")
        assert page.locator("#editPinTypes").count() == 0

        inspector()
        expect(page.locator("#pinStatus")).to_have_text("All pins are as in the library.")
        assert page.is_disabled("#pinApply") and page.input_value(pick) == "power_out"
        page.fill("#pinFilter", "vout")
        assert page.locator("#pinDlg tbody tr:visible").count() == 1
        page.fill("#pinFilter", "")
        page.select_option(pick, "passive")
        expect(page.locator("#pinStatus")).to_have_text("1 pin differs from the library.")
        page.screenshot(path=root / "pins.png")
        page.click("#pinApply")
        assert page.evaluate("pendingCount()") == 1

        # It is one edit that Undo takes back.
        page.click("#undo")
        assert page.evaluate("pendingCount()") == 0
        page.click("#redo")
        assert page.evaluate("makeDraft().sheets[0].pin_types") == [dict(pin=f"U1.{out}", type="passive")]

        v = save()
        kinds = [f["type"] for f in v["erc"]["new_or_uncertain"]]
        assert kinds == ["power_pin_not_driven"], kinds
        change = v["pin_types"]
        assert [(c["pin"], c["type"], c["library_type"], c["parts"]) for c in change] == [(out, "passive", "power_out", ["U1"])], change
        assert sheet.read_bytes() != original

        # The board takes the type over with the next update from the schematic.
        pads = lambda: [p for p in board.read_text(encoding="utf8").split("(pad ") if f'pinfunction "VOUT"' in p or "pinfunction \"VOUT_" in p]
        assert pads() and "power_out" in pads()[0], pads()[:1]
        sync = page.evaluate("""async () => {
            const d = await api('draft', {draft: {revision: model.revision, sync_pcb: true, moves: [], routes: [], sheets: []}});
            await api('transaction', {transaction: d.transaction, digest: d.digest, action: 'commit'});
            await reloadModel();
            return d.validation.pcb_diff;
        }""")
        assert [(d["reference"], d["pin_types_changed"], d["nets_changed"]) for d in sync] == [("U1", True, False)], sync
        assert 'pintype "passive' in pads()[0], pads()[0]

        # Opened again, the inspector still knows the type of the library.
        page.click("#schematic")
        inspector()
        expect(page.locator("#pinStatus")).to_have_text("1 pin differs from the library.")
        row = page.locator("#pinDlg tr.changed")
        expect(row.locator("button")).to_have_text("Power output")
        row.locator("button").click()
        expect(page.locator("#pinStatus")).to_have_text("All pins are as in the library.")
        page.click("#pinApply")
        v = save()
        assert not v["erc"]["new_or_uncertain"] and v["pin_types"] == [], v["pin_types"]
        assert sheet.read_bytes() == original, "the schematic is as it was"

        # The same change as an agent sends it, by pin name, and a wrong one.
        ask = """([pin, type]) => api('draft', {draft: {revision: model.revision, moves: [], routes: [],
            sheets: [{file: sheet.file, pin_types: [{pin, type}]}]}}).then(d => d.validation.pin_types, e => e.message)"""
        assert page.evaluate(ask, ["U1.VOUT", "passive"])[0]["pin"] == out
        assert "unknown pin type" in page.evaluate(ask, ["U1.VOUT", "strong"])
        assert "has no pin" in page.evaluate(ask, ["U1.99", "input"])
        assert sheet.read_bytes() == original
        assert not errors, errors
        browser.close()
    print("PASS pin types: inspector, undo, ERC, board update, library type back, agent edit")
finally:
    server.kill()
