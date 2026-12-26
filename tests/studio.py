"""Compiled editor + local Chat Completions fixture + real KiCad, on disposable projects."""

import private  # noqa: F401
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path
from http.server import HTTPServer, BaseHTTPRequestHandler
from editor_wait import until
from playwright.sync_api import sync_playwright, expect

exe = Path(
    sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe"
).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root",root,flush=True)
blank = shutil.copytree("samples/Blank", root / "Blank") / "Blank.kicad_pcb"
probe = shutil.copytree("samples/Probe", root / "Probe") / "Probe.kicad_pcb"
tiny = (
    shutil.copytree("samples/TinyTapeout", root / "Tiny") / "tinytapeout-demo.kicad_pcb"
)
requests = []


class Fixture(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.headers["Authorization"] == "Bearer fixture-only"
        req = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        msg = json.loads(req["messages"][1]["content"])
        requests.append(msg)
        ops = [dict(op="set", ref="R1", value="22k")]
        if msg["message"] == "reject":
            ops.append(dict(op="export"))
        if msg["message"] == "design":
            ops = [
                dict(op="add", part="Resistor", ref="R3", value="330", x=54, y=76.2),
                dict(op="add", part="LED", ref="D1", value="Red", x=80, y=76.2),
                {"op": "connect", "from": "R3.2", "to": "D1.1"},
            ]
        body = json.dumps(
            dict(
                choices=[
                    dict(
                        message=dict(
                            content=json.dumps(
                                dict(message="Fixture reply", actions=ops)
                            )
                        )
                    )
                ]
            )
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(body)


fixture = HTTPServer(("127.0.0.1", 0), Fixture)
threading.Thread(target=fixture.serve_forever, daemon=True).start()
env = dict(
    os.environ,
    CIRCUITFORGE_AI_URL=f"http://127.0.0.1:{fixture.server_port}/v1/chat/completions",
    CIRCUITFORGE_AI_KEY="fixture-only",
)
server = subprocess.Popen(
    [exe, "--serve", tiny], stdout=subprocess.PIPE, text=True, env=env
)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: (print(e, flush=True), errors.append(str(e))))
        page.on("dialog", lambda d: d.accept())
        page.goto(server.stdout.readline().strip())

        def click(k):
            page.locator("#" + k).click()

        def wait():
            expect(page.locator("#open")).to_be_enabled(timeout=270000)

        def grab(k):
            page.wait_for_timeout(300)
            page.screenshot(path=root / (k + ".png"))

        def tap(x, y):
            pt = page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
                [x, y],
            )
            page.mouse.click(*pt)

        def load(p):
            click("open")
            page.fill("#path", str(p))
            page.click("#loadpath button")
            wait()
            expect(page.locator("#file")).to_have_text(p.stem)

        def save():
            """Save in place: same folder, no receipt, nothing pending."""
            click("save")
            wait()
            until(page, "!preview && !pendingCount()")

        def ask(text):
            page.fill("#prompt", text)
            click("submit")
            wait()
            print(page.locator("#messages .bubble").last.inner_text(), flush=True)

        def check(allowed):
            click("issues")
            wait()
            print(
                page.locator("#result").inner_text(),
                page.locator("#events").inner_text()[:390],
                flush=True,
            )
            assert page.evaluate("preview?.validation.allowed") == allowed
            assert page.locator("#save").is_enabled() == allowed

        wait()
        click("schematic")
        assert page.evaluate("docs.length===2 && sheet.root && sheet.symbols.length>30")
        grab("hierarchy")
        page.select_option("#sheet", "1")
        assert page.evaluate("!sheet.root && sheet.wires.length>50")
        load(blank)
        click("schematic")
        click("library")
        page.fill("#lookupPart", "resistor")
        grab("library")
        page.click("#detail button")
        tap(101.6, 76.2)
        click("rotate")
        assert page.evaluate("symbol.angle===90")
        page.fill("#value", "10uF")
        until(page, "document.querySelector('#componentPreview').textContent.includes('4k7')")
        page.fill("#value", "47")
        page.select_option("#componentUnit", label="k\u03a9")
        page.click("#componentDetails summary")
        page.fill('#componentFields input[name=Tolerance]', "1%")
        page.fill('#componentFields input[name=MPN]', "TEST-47K")
        page.click("#componentDetails summary")
        page.click("#editValue button")
        until(page, "symbol.value==='47k' && symbol.unit===1 && symbol.properties.Tolerance==='1%'")
        click("undo")
        assert page.evaluate("symbol.value==='10k' && !symbol.properties?.Tolerance")
        click("redo")
        assert page.evaluate("symbol.properties.Tolerance==='1%'")
        click("library")
        click("showBom")
        expect(page.locator("#bomRows")).to_contain_text("TEST-47K")
        click("closeBom")
        click("closeLibrary")
        click("route")
        tap(101.6, 81.28)
        tap(114.3, 81.28)
        tap(114.3, 71.12)
        tap(101.6, 71.12)
        # Drawn wires are planned in Rust, so wait for the edit to land.
        until(page, "sheet.wires.length===3")
        click("undo")
        assert page.evaluate("!sheet.wires.length")
        click("redo")
        click("reset")
        click("chat")
        ask("build a voltage divider")
        grab("divider")
        assert page.evaluate("sheet.symbols.length===3 && sheet.wires.length===9")
        click("undo")
        assert page.evaluate("pendingCount()===0")
        click("redo")
        page.select_option("#provider", "model")
        ask("reject")
        assert page.evaluate("sheet.symbols[0].value==='10k'")
        click("settings")
        page.fill("#modelUrl", env["CIRCUITFORGE_AI_URL"])
        page.fill("#modelName", "test-model")
        page.fill("#modelKey", "fixture-only")
        page.click("#connection button")
        ask("edit")
        assert page.evaluate("sheet.symbols[0].value==='22k'")
        ask("design")
        assert page.evaluate("sheet.symbols.length===5 && sheet.wires.length===10")
        click("undo")
        assert len(requests) == 3 and requests[1]["symbols"][0][0] == "R1"
        click("hideChat")
        check(True)
        save()
        # Keep the sheet-only project for the wiring checks below.
        out = (
            shutil.copytree(
                blank.parent,
                root / "Sheet",
                ignore=shutil.ignore_patterns(".circuitforge"),
            )
            / blank.name
        )
        click("schematic")
        assert page.evaluate(
            "sheet.symbols.length===3 && sheet.wires.length===9 && sheet.symbols[0].value==='22k'"
        )
        data = json.loads(
            subprocess.check_output(
                [exe, out, "inspect", json.dumps(dict(query="connectivity"))], env=env
            )
        )
        pins = sorted(
            sorted(p["reference"] + "." + p["number"] for p in net["pins"])
            for net in data["items"]
        )
        print("Reopened schematic nets", pins, flush=True)
        assert pins == [["J1.1", "R1.1"], ["J1.2", "R1.2", "R2.1"], ["J1.3", "R2.2"]]
        click("rotate")
        check(False)
        click("undo")
        click("pcb")
        click("generate")
        wait()
        print(page.locator("#result").inner_text(), flush=True)
        assert page.evaluate(
            "parts.length===3 && generated && generated.nets.filter(Boolean).length===3"
        )
        click("undo")
        assert page.evaluate("parts.length===0")
        click("redo")
        assert page.evaluate("parts.length===3")
        # An unrouted layout can be saved, clearly marked.
        check(True)
        expect(page.locator("#result")).to_contain_text("not routed")
        click("chat")
        ask("route J1.1 to R1.1")
        click("hideChat")
        assert page.evaluate("routes.length===1")
        click("fit")
        assert page.evaluate("bevel([[0,0],[4,0],[4,4]], 0.25)") == [[0,0],[3.5,0],[4,0.5],[4,4]]
        click("route")
        tap(51.81, 23)
        tap(68.19, 23)
        click("route")
        tap(24, 23)
        tap(28, 27)
        tap(47, 27)
        tap(51.81, 23)
        click("route")
        tap(24, 25.54)
        tap(27.5, 29.04)
        tap(66, 29.04)
        tap(75.81, 23)
        grab("starter")
        assert page.evaluate("routes.length===4")
        check(True)
        save()
        assert page.evaluate("parts.length===3 && scene.tracks.length>=8")
        load(probe)
        click("rotate")
        click("route")
        tap(20, 18)
        tap(24, 22)
        tap(36, 22)
        tap(40, 18)
        assert page.evaluate("chosen.turns===1 && routes.length===1")
        grab("route")
        click("undo")
        assert page.evaluate("routes.length===0")
        click("redo")
        check(True)
        save()
        assert page.evaluate("chosen.angle_deg===90 && scene.tracks.length===4")
        # Tee and crossing on the exported divider. J1.2 is re-joined by a
        # branch that ends inside R1's saved wire, which must be split.
        load(out)
        click("schematic")
        click("fit")
        assert page.evaluate("10/S < 1.2"), "zoom too coarse for grid taps"
        tap(114.3, 76.2)
        assert page.evaluate("wire && same(wire.points[1],[127,76.2])")
        joint = "sheet.notes.filter(n=>n.kind==='junction').length"
        assert page.evaluate(joint) == 1
        click("delete")
        # The middle junction now joins two ends only, so it is dropped.
        assert page.evaluate("sheet.wires.length===8") and page.evaluate(joint) == 0
        click("undo")
        assert page.evaluate("sheet.wires.length===9") and page.evaluate(joint) == 1
        click("redo")
        assert page.evaluate(joint) == 0 and page.evaluate("pendingCount()===2")
        click("route")
        tap(127, 76.2)
        tap(114.3, 74.93)
        tap(101.6, 74.93)
        page.keyboard.press("Enter")
        until(
            page,
            "sheet.wires.length===12 && junctionsFor(sheet).length===1"
            " && sheet.wires.filter(w=>w.points.some(p=>same(p,[101.6,74.93]))).length===3",
        )
        click("route")
        tap(107.95, 72.39)
        tap(107.95, 80.01)
        page.keyboard.press("Enter")
        until(page, "sheet.wires.length===13 && junctionsFor(sheet).length===1")
        grab("tee")
        click("undo")
        assert page.evaluate("sheet.wires.length===12 && junctionsFor(sheet).length===1")
        click("undo")
        assert page.evaluate("sheet.wires.length===8 && !junctionsFor(sheet).length")
        click("redo")
        assert page.evaluate("sheet.wires.length===12")
        check(True)
        save()
        tee = out
        # The orphaned middle junction is gone; only the tee's remains.
        text = tee.with_suffix(".kicad_sch").read_text()
        assert text.count("(junction") == 1 and "(junction (at 101.600000 74.930000)" in text
        data = json.loads(
            subprocess.check_output(
                [exe, tee, "inspect", json.dumps(dict(query="connectivity"))], env=env
            )
        )
        pins = sorted(
            sorted(p["reference"] + "." + p["number"] for p in net["pins"])
            for net in data["items"]
        )
        print("Tee schematic nets", pins, flush=True)
        assert pins == [["J1.1", "R1.1"], ["J1.2", "R1.2", "R2.1"], ["J1.3", "R2.2"]]
        assert not list(root.glob("*.cf-export-*"))
        assert not errors, errors
        print(
            "PASS sheets, library, drawing, tee split, crossing, rotation, offline and provider plans, rollback, ERC, netlist, routing, DRC, in-place save"
        )
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=10)
    fixture.shutdown()
