"""Exercise the native Rust router + KiCad on a disposable copy of a placed, unrouted PCB."""
import private  # noqa: F401
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from playwright.sync_api import expect, sync_playwright

exe, source = (Path(v).resolve() for v in sys.argv[1:3])
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree(source.parent, root / "Placed") / source.name
before = hashlib.sha256(board.read_bytes()).digest()
server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = server.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1540, "height": 950})
        errors = []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("dialog", lambda dialog: dialog.accept())
        page.goto(url)
        button = page.locator("#autoroute")
        expect(button).to_be_enabled(timeout=60000)
        button.click()
        advanced = os.getenv("CIRCUITFORGE_TEST_LOGGER") == "1"
        if advanced:
            page.select_option("#stackCount", "4")
            page.check("#pairOn")
            page.check("#lengthOn")
            page.select_option("#pairLayer", "In1.Cu")
            for key, value in {"posFrom":"U5.6", "posTo":"U1.14", "negFrom":"U5.4", "negTo":"U1.13", "lengthNet":"/CC1", "lengthTarget":"14", "passCount":"10"}.items():
                page.fill("#"+key, value)
            assert page.locator("#routeSetup").evaluate("d => d.scrollWidth <= d.clientWidth")
            assert page.locator("#pairGap").bounding_box()["width"] > 120
            page.screenshot(path=root / "constraints.png")
        page.click("#routeStart")
        expect(page.locator("#save")).to_be_enabled(timeout=180000)
        result = page.evaluate("preview.validation")
        assert result["autoroute"]["backend"] == "native-rust"
        assert result["allowed"] and result["unrouted"] == 0, result
        assert page.evaluate("scene.tracks.length") == result["autoroute"]["segments"] > 0
        assert page.evaluate("scene.vias.length") == result["autoroute"]["vias"]
        if advanced:
            stats = result["autoroute"]
            assert len(stats["layer_segments"]) == 4 and min(stats["layer_segments"].values()) > 0
            assert stats["constraints"]["pairs"][0]["skew_nm"] <= 50000
            assert abs(stats["constraints"]["lengths"][0]["length_nm"] - 14000000) <= 50000
            expect(page.locator("#layers")).to_contain_text("In1.Cu")
        page.screenshot(path=root / "autoroute.png")
        page.locator("#reject").click()
        expect(button).to_be_enabled(timeout=30000)
        assert page.evaluate("scene.tracks.length") == 0
        assert hashlib.sha256(board.read_bytes()).digest() == before
        assert not errors, errors
        print("PASS", root, result["autoroute"])
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=15)

