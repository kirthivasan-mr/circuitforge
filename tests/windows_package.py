"""Extract the portable ZIP, start it and check a copy of a packaged sample."""

import private  # noqa: F401
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
app = root / "Portable App"
with zipfile.ZipFile("CircuitForge-Windows.zip") as z:
    z.extractall(app)
exe = app / "CircuitForge.exe"
assert exe.read_bytes() == Path("CircuitForge.exe").read_bytes()
# Packaged samples are read only, so work on a copy outside the app folder.
board = shutil.copytree(app / "samples/Divider", root / "Divider") / "Divider.kicad_sch"
server = subprocess.Popen([exe, "--serve"], stdout=subprocess.PIPE, text=True, cwd=app)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page(viewport=dict(width=1366, height=768))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(server.stdout.readline().strip())

        def wait():
            expect(page.locator("#open")).to_be_enabled(timeout=140000)

        # Without a project the app introduces itself once, then asks for one.
        page.click("#welcomeSkip", timeout=20000)
        expect(page.locator("#chooser")).to_be_visible(timeout=20000)
        page.fill("#path", str(board))
        page.click("#loadpath button")
        wait()
        assert page.evaluate("sch && parts.length===3 && scene.tracks.length===12 && sheet.symbols.length===3")
        page.click("#issues")
        wait()
        # This early sample has no courtyards, which later versions report.
        v = page.evaluate("preview.validation")
        assert v["baseline_errors"] == 3 and not v["new_or_uncertain"], v
        page.click("#erc")
        wait()
        assert page.evaluate("electrical.total===0")
        assert not errors, errors
        browser.close()
        print("PASS extracted ZIP: project chooser, Divider schematic and PCB, known DRC findings, clean ERC")
finally:
    server.terminate()
    server.wait(timeout=10)
