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
        expect(page.locator("#three")).to_be_enabled(timeout=60000)
        advanced = os.getenv("CIRCUITFORGE_TEST_LOGGER") == "1"
        options = {"passes": 5}
        if advanced:
            pair = dict(positive=["U5.6", "U1.14"], negative=["U5.4", "U1.13"], gap_nm=250000, max_skew_nm=50000, layer="In1.Cu")
            length = dict(net="/CC1", target_nm=14000000, tolerance_nm=50000)
            options = dict(passes=10, copper_layers=4, constraints=dict(pairs=[pair], lengths=[length]))
        page.evaluate("autoroute => stageBoard({autoroute, accept: ['layers_added']}, 'Routing')", options)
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
        expect(page.locator("#reject")).to_be_hidden(timeout=30000)
        assert page.evaluate("scene.tracks.length") == 0
        assert hashlib.sha256(board.read_bytes()).digest() == before
        assert not errors, errors
        print("PASS", root, result["autoroute"])
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=15)

