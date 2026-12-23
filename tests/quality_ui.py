"""Stage a profile on a disposable copy of a routed two-layer starter export."""

import private  # noqa: F401
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from playwright.sync_api import sync_playwright, expect

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
board = shutil.copytree(sys.argv[2], root / "Blank") / "Blank.kicad_pcb"
saved = board.read_bytes(), board.with_suffix(".kicad_pro").read_bytes()
gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1440, "height": 880})
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(gui.stdout.readline().strip())
        page.click("#fabRules")
        page.select_option("#profileName", "generic_4layer")
        page.screenshot(path=root / "profile.png")
        page.click("#profileStage")
        expect(page.locator("#save")).to_be_enabled(timeout=240000)
        expect(page.locator("#events")).to_contain_text("4 layers · ENIG")
        expect(page.locator("#events")).to_contain_text("manufacturability")
        page.screenshot(path=root / "checks.png")
        page.click("#save")
        # Saved in place, without an export copy.
        expect(page.locator("#fabRules")).to_be_enabled(timeout=30000)
        expect(page.locator("#dirty")).to_be_empty()
        assert not list(root.glob("*.cf-export-*"))
        page.click("#fabRules")
        expect(page.locator("#profileName")).to_have_value("generic_4layer")
        page.click("#profileCancel")
        assert not errors, errors
        assert board.with_suffix(".kicad_pro").read_bytes() != saved[1]
        browser.close()
        print("PASS profile selection, validation and in-place save")
finally:
    gui.terminate()
    gui.wait(timeout=10)
