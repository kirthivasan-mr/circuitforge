"""Verify lazy loading and the real KiCad GLB in a private Chrome session."""

import private  # noqa: F401
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from playwright.sync_api import sync_playwright, expect

exe, source = map(Path, sys.argv[1:3])
# The app refuses projects inside samples, and exports are cached: use a copy
# and an empty cache.
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
os.environ["CIRCUITFORGE_CACHE_DIR"] = str(root / "cache")
board = shutil.copytree(source.parent, root / "board") / source.name
original = board.read_bytes()
server = subprocess.Popen(
    [exe.resolve(), "--serve", board.resolve()], stdout=subprocess.PIPE, text=True
)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(
            channel=os.getenv("BROWSER_CHANNEL", "chrome"),
        )
        page = browser.new_page(viewport={"width": 1360, "height": 850})
        errors, paths = [], []
        page.on("pageerror", lambda error: errors.append(str(error)))
        page.on("request", lambda r: paths.append(r.url.split("/")[-1]))
        # Without a graphics card Chrome draws in software, which is much slower.
        print("Drawn by", page.evaluate("""() => {
            const gl = document.createElement('canvas').getContext('webgl2');
            const info = gl?.getExtension('WEBGL_debug_renderer_info');
            return info ? gl.getParameter(info.UNMASKED_RENDERER_WEBGL) : 'no WebGL';
        }"""), flush=True)
        address = server.stdout.readline().strip()
        key = address.split("#")[1]
        page.goto(address)
        expect(page.locator("#open")).to_be_enabled()
        assert not any(
            x in paths for x in ["viewer.js", "board.glb", "three.module.js"]
        )
        assert page.request.get(page.url.split("#")[0] + "board.glb").status == 404
        assert page.request.post(page.url.split("#")[0] + "board.glb").status == 404
        # A separate request must be answered while KiCad exports.
        ping = """async (key) => {
            const start = performance.now();
            const res = await fetch('/api', {method: 'POST', body: '{"op":"ping"}',
                headers: {'X-Session': key}});
            return [res.ok, performance.now() - start];
        }"""
        # Hold the request for the model, so that a fast KiCad cannot end the
        # loading before it is looked at.
        held = []
        page.route("**/board.glb", lambda route: held.append(route))
        started = time.monotonic()
        page.locator("#three").click()
        # Something moves while KiCad works: the step, a bar and a clock.
        loading = page.locator("#viewLoad")
        expect(loading).to_be_visible(timeout=30000)
        expect(loading.locator("li.now")).to_contain_text("KiCad builds")
        clock = page.locator("#viewTime").inner_text()
        page.wait_for_timeout(1500)
        assert page.locator("#viewTime").inner_text() != clock, clock
        page.screenshot(path=root / "loading.png")
        assert len(held) == 1, held
        held[0].continue_()
        page.unroute("**/board.glb")
        page.wait_for_timeout(100)
        ok, ms = page.evaluate(ping, key)
        assert page.locator("#viewFit").is_disabled(), "export finished before the check"
        assert ok and ms < 400, (ok, ms)
        try:
            expect(page.locator("#viewFit")).to_be_enabled(timeout=145000)
        finally:
            print(page.locator("#viewStatus").inner_text(), errors, flush=True)
        expect(loading).to_be_hidden()
        expect(page.locator("#traceSettings")).to_be_hidden()
        assert paths.count("board.glb") == 1 and "three.module.js" in paths
        canvas = page.locator("#space canvas")
        expect(canvas).to_be_visible()
        image = canvas.screenshot()
        first = time.monotonic() - started
        calls = int(page.locator("#space").get_attribute("data-calls"))
        assert calls < 150, calls
        page.screenshot(path=root / "3d.png")
        # Hiding the parts and seeing through the board both change the picture.
        for name, before, after in [("Parts", "true", "false"), ("Inside", "false", "true")]:
            button = page.locator("#view" + name)
            expect(button).to_have_attribute("aria-pressed", before)
            button.click()
            expect(button).to_have_attribute("aria-pressed", after)
            page.wait_for_timeout(300)
            page.screenshot(path=root / f"3d-{name}.png")
        assert image != canvas.screenshot()
        page.locator("#viewParts").click()
        page.locator("#viewInside").click()
        page.mouse.move(530, 420)
        page.mouse.down()
        page.mouse.move(660, 470, steps=8)
        page.mouse.up()
        assert image != canvas.screenshot()
        orbited = canvas.screenshot()
        page.mouse.wheel(0, -250)
        page.wait_for_timeout(250)
        assert orbited != canvas.screenshot()
        page.locator("#viewFit").click()
        page.locator("#pcb").click()
        expect(canvas).to_have_count(0)
        expect(page.locator(".stage canvas")).to_be_visible()
        # The second visit reads the cached export.
        started = time.monotonic()
        page.locator("#three").click()
        expect(page.locator("#viewFit")).to_be_enabled(timeout=145000)
        second = time.monotonic() - started
        assert len(list(root.glob("cache/**/*.glb"))) == 1
        print(f"first {first:.1f}s, again {second:.1f}s, {calls} draw calls, ping {ms:.0f} ms", root, flush=True)
        page.locator("#pcb").click()
        page.locator("#schematic").click()
        expect(page.locator("#sheet")).to_be_visible()
        if "--manufacture" in sys.argv:
            page.locator("#pcb").click()
            page.locator("#manufacture").click()
            page.locator("#fabCreate").click()
            expect(page.locator("#fabReceipt, #fabExport").filter(visible=True).first).to_be_visible(timeout=270000)
            if page.locator("#fabExport").is_visible():
                page.locator("#fabCreate").click()
            expect(page.locator("#fabReceipt")).to_be_visible(timeout=270000)
            path = Path(page.locator("#fabPath").inner_text().split(": ", 1)[-1])
            assert path.is_file(), path
            print("Manufacturing GUI", path, flush=True)
            page.locator("#fabClose").click()
        assert not errors, errors
        assert board.read_bytes() == original
        browser.close()
        print("PASS 3D lazy loading, responsive export, cache, layers, orbit, zoom and 2D return")
finally:
    server.terminate()
    server.wait(timeout=10)
