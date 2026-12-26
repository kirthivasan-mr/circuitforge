"""Playwright coverage for the installed library and editor draft."""

import private  # noqa: F401
import os
import subprocess
import tempfile
import sys
import shutil
from pathlib import Path

from editor_wait import until
from playwright.sync_api import sync_playwright, expect

root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree("samples/Blank", root / "Blank") / "Blank.kicad_pcb"
print("Test root", root, flush=True)
exe = Path(sys.argv[1]).resolve()
server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: (errors.append(str(e)), print(e, flush=True)))
        page.goto(server.stdout.readline().strip())
        page.click("#schematic")

        def place(x, y):
            page.click("#detail button.primary")
            pt = page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
                [x, y],
            )
            page.mouse.click(*pt)

        def search(name):
            page.click("#library")
            page.click("#kicadLib")
            page.fill("#lookupPart", name)
            expect(page.locator("#detail small").first).to_have_text(
                name, timeout=30000
            )

        page.click("#library")
        page.click("#kicadLib")
        page.fill("#lookupPart", "amplifier")
        # The first search reads all installed libraries.
        expect(page.locator("#matchCount")).to_contain_text("1-25", timeout=120000)
        page.click("#nextParts")
        expect(page.locator("#matchCount")).to_contain_text("26-50")
        page.click("#prevParts")
        page.select_option("#valueKind", "capacitance")
        page.fill("#pinCount", "2")
        page.fill("#lookupPart", "Device:C")
        expect(page.locator("#detail small").first).to_have_text("Device:C")
        page.screenshot(path=root / "catalog.png")
        place(101.6, 76.2)
        page.fill("#value", "0.1")
        page.select_option("#componentUnit", label="uF")
        page.click("#componentDetails summary")
        package = "Capacitor_SMD:C_0402_1005Metric"
        page.select_option("#packageChoice", package)
        expect(page.locator("#packageInfo")).to_contain_text("2 pads verified")
        page.click("#editValue button")
        until(page, "symbol.value==='100n' && symbol.lib==='Device:C'")
        page.click("#undo")
        assert page.evaluate("symbol.footprint") != package
        page.click("#redo")
        assert page.evaluate("symbol.footprint") == package
        assert page.evaluate("symbol.value==='100n' && pinsOf(symbol).length===2")
        for unit in [1, 2, 3]:
            search("Amplifier_Operational:LM358")
            page.select_option("#symbolUnit", str(unit))
            place(50.8 + unit * 25.4, 101.6)
        assert page.evaluate("""sheet.symbols.slice(1).every((s,i)=>
            s.ref==='U1' && s.unit===i+1 && pinsOf(s).length===(i===2?2:3))""")
        search("MCU_ST_STM32F0:STM32F030F4Px")
        page.locator("#detail label select").first.select_option(index=1)
        place(165.1, 76.2)
        assert page.evaluate("Object.keys(symbol.alternates).length===1")
        page.click("#issues")
        expect(page.locator("#open")).to_be_enabled(timeout=180000)
        assert page.evaluate("preview?.validation.erc.allowed===false"), (
            page.inner_text("#result")
        )
        assert not errors, errors
        print(
            "PASS KiCad search, paging, filters, value, undo/redo, LM358 units, MCU pin and ERC block"
        )
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=10)
