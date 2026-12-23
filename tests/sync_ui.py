"""Bulk edits and checked Update PCB on the regulator fixture (tests/fixture.py)."""

import private  # noqa: F401
import os
from pathlib import Path

from fixture import regulator
import shutil
import subprocess
import sys
import tempfile

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

src = regulator(sys.argv[1], sys.argv[2:])
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree(src.parent, root / "Linked") / src.name
print("Test root", root, flush=True)
server = subprocess.Popen(
    [Path(sys.argv[1]).resolve(), "--serve", board], stdout=subprocess.PIPE, text=True
)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        page.on("pageerror", lambda err: print(err, flush=True))
        page.goto(server.stdout.readline().strip())
        page.click("#schematic")
        page.locator("#list button").filter(has_text="C1").first.click()
        page.click("#bulkFields summary")
        page.locator("#bulkTargets label").filter(has_text="C2").locator(
            "input"
        ).check()
        page.click("#componentDetails summary")
        page.fill("#componentFields input[name=Tolerance]", "5%")
        page.click("#editValue button")
        both = "sheet.symbols.filter(s=>s.properties.Tolerance==='5%').length===2"
        until(page, both)
        assert page.evaluate("past.length===1")
        page.click("#undo")
        assert not page.evaluate(both)
        page.click("#redo")
        assert page.evaluate(both)
        page.click("#syncBoard")
        expect(page.locator("#pcbChanges")).to_be_visible(timeout=180000)
        expect(page.locator("#syncRows tr")).to_have_count(2)
        expect(page.locator("#syncStatus")).to_contain_text("0 unrouted")
        page.screenshot(path=root / "review.png")
        page.click("#closeChanges")
        expect(page.locator("#save")).to_be_enabled()
        assert page.evaluate("sheet.symbols.find(p=>p.ref==='C2').value==='10u'")
        assert board.read_bytes() == src.read_bytes()
        browser.close()
        print(
            "PASS multi-select tolerance, atomic undo and redo, UUID preview and approval gate"
        )
finally:
    server.terminate()
    server.wait(timeout=10)
