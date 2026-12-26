"""Files that change while a project is open (U3, E1, E2).

A new library must not disturb unsaved edits, the 3D view, checks or saving. A changed
design reloads by itself, unless there are unsaved edits: then the user is asked.
Usage: python tests/reload_ui.py [exe]
"""

import private  # noqa: F401
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from editor_wait import until
from playwright.sync_api import sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
board = shutil.copytree("samples/Divider", root / "Divider") / "Divider.kicad_pcb"
sheet = board.with_suffix(".kicad_sch")
gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = gui.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1440, "height": 880})
        errors, asked = [], []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: (asked.append(d.message), d.accept()))
        page.goto(url)
        until(page, "typeof model !== 'undefined' && !!model && !busy && !recovering")

        def edit(value):
            page.click("#schematic")
            page.locator("#list button").filter(has_text="R1").first.click()
            page.fill("#value", value)
            page.click("#editValue button")
            until(page, "pendingCount() === 1")

        r1 = "docs[0].symbols.find(p => p.ref === 'R1').value"

        # A library appears while an edit is unsaved. The edit stays and 3D opens.
        edit("47k")
        old = page.evaluate("model.revision")
        board.with_name("Custom.kicad_sym").write_text('(kicad_symbol_lib (version 20241209) (generator "test"))')
        page.click("#three")
        until(page, "!viewProblem.hidden || /Saved PCB/.test(viewStatus.textContent)")
        assert page.is_hidden("#viewProblem"), page.inner_text("#viewer")
        assert page.evaluate("model.revision") != old
        page.click("#schematic")
        assert page.evaluate(r1) == "47k" and page.evaluate("pendingCount()") == 1
        # Another file right before saving: the edit is checked and saved.
        board.with_name("notes.txt").write_text("from an agent")
        page.click("#save")
        until(page, "!busy && !pendingCount()")
        assert '"47k"' in sheet.read_text(encoding="utf8"), page.inner_text("#events")
        assert page.is_hidden("#diskBadge") and not asked, asked

        # The design changes and nothing is unsaved: it reloads and keeps the view.
        page.evaluate("center(100, 80, S * 1.5)")
        view = page.evaluate("[X, Y, S]")
        sheet.write_text(sheet.read_text(encoding="utf8").replace('"47k"', '"51k"'), encoding="utf8", newline="")
        until(page, r1 + " === '51k'", timeout=15000)
        assert page.evaluate("sch && [X, Y, S]") == view

        # The design changes under an unsaved edit: the edit stays, the user is told.
        edit("33k")
        sheet.write_text(sheet.read_text(encoding="utf8").replace('"51k"', '"56k"'), encoding="utf8", newline="")
        until(page, "!diskBadge.hidden", timeout=15000)
        assert page.evaluate(r1) == "33k" and "edits are kept" in page.inner_text("#diskBadge")
        page.screenshot(path=root / "changed.png")
        page.click("#save")
        until(page, "!busy")
        assert '"56k"' in sheet.read_text(encoding="utf8"), "an outside change must not be overwritten"
        shown = page.inner_text("#events") + page.inner_text("#result") + page.inner_text("#hint")
        assert "stale" not in shown.lower() and "source changed" not in shown and "files changed" in shown, shown
        page.click("#diskReload")
        until(page, "!busy && " + r1 + " === '56k' && !pendingCount() && diskBadge.hidden")
        assert len(asked) == 1 and "Discard 1 unsaved edit" in asked[0], asked

        # A 3D view that cannot open says so in the middle of the view, with a button.
        page.route("**/board.glb", lambda r: r.fulfill(status=400, body="The project files changed since they were last read."))
        page.click("#three")
        until(page, "!viewProblem.hidden", timeout=15000)
        assert "keep changing" in page.inner_text("#viewProblem")
        page.unroute("**/board.glb")
        page.click("#viewAgain")
        until(page, "/Saved PCB/.test(viewStatus.textContent) && viewProblem.hidden")
        assert not errors, errors
        browser.close()
    print("PASS new files adopted, 3D and saving go on, reload keeps the view, edits kept and asked about", root)
finally:
    gui.kill()
