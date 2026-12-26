"""Follow the built-in tutorial by real clicks, from the introduction to a checked board."""

import lab  # noqa: F401
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
cli = Path(os.environ["LOCALAPPDATA"]) / "Programs/KiCad/10.0/bin/kicad-cli.exe"
env = dict(os.environ, USERPROFILE=str(root / "Home"), LOCALAPPDATA=str(root / "Home/AppData/Local"))
env.setdefault("CIRCUITFORGE_KICAD", str(cli))
(root / "Home").mkdir()
server = subprocess.Popen([exe, "--serve"], stdout=subprocess.PIPE, text=True, env=env)
SLOW = 280000
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1366, height=768))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.on("dialog", lambda d: d.accept())
        page.goto(server.stdout.readline().strip())
        coach = page.locator("#coach")

        def step(n, title):
            expect(coach.locator("small")).to_have_text(f"Step {n} of 9", timeout=SLOW)
            expect(coach.locator("b")).to_have_text(title)
            page.wait_for_timeout(200)
            page.screenshot(path=root / f"step{n}.png")
            print("step", n, title, flush=True)

        def click(k):
            page.locator("#" + k).click()

        def tap(xy):
            page.mouse.click(*page.evaluate("([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}", xy))

        def save():
            click("save")
            until(page, "!busy && !preview && !pendingCount()", SLOW)

        # The introduction leads straight to the tutorial and a new project.
        expect(page.locator("#welcome")).to_be_visible(timeout=30000)
        click("welcomeNext")
        click("welcomeNext")
        page.screenshot(path=root / "welcome.png")
        click("welcomeTutorial")
        step(1, "Start a new project")
        assert page.input_value("#projectName") == "First board"
        page.locator("#newProject").get_by_role("button", name="Create project").click()

        step(2, "Place three parts")
        click("schematic")
        for name, xy in [("Battery", [101.6, 88.9]), ("Resistor", [88.9, 63.5]), ("LED", [116.84, 63.5])]:
            click("library")
            page.fill("#lookupPart", name)
            page.locator("#results .row").filter(has=page.get_by_text(name, exact=True)).first.click()
            page.get_by_role("button", name="Place on schematic").click()
            tap(xy)
            until(page, f"sheet.symbols.some(p => p.lib === 'CircuitForge:{name}')")
            page.keyboard.press("Escape")
            page.wait_for_timeout(400)
        # A minus pin next to the resistor would need a crossing wire: turn the LED.
        tap([116.84, 63.5])
        page.keyboard.press("r")
        page.keyboard.press("r")

        step(3, "Set the resistor to 330 ohm")
        tap([88.9, 63.5])
        page.fill("#value", "330")
        page.click("#editValue button")

        step(4, "Wire the circuit")
        pin = page.evaluate("Object.fromEntries(sheet.symbols.flatMap(p => pinsOf(p).map(k => [p.lib.split(':')[1] + k.number, k.xy])))")
        plus, minus = pin["Battery1"], pin["Battery2"]
        left, right = sorted([pin["Resistor1"], pin["Resistor2"]])
        for points in ([plus, [plus[0], 76.2], [left[0], 76.2], left], [right, pin["LED2"]], [pin["LED1"], [pin["LED1"][0], minus[1]], minus]):
            click("route")
            before = page.evaluate("sheet.wires.length")
            for p in points:
                tap(p)
            until(page, f"sheet.wires.length > {before}")
            page.keyboard.press("Escape")
        step(5, "Save the schematic")
        expect(coach).not_to_contain_text("Wire")
        save()

        step(6, "Create the board")
        # Undoing would go back, and closing keeps nothing: the step is read from the project.
        click("coachClose")
        expect(coach).to_be_hidden()
        page.keyboard.press("Control+Shift+P")
        page.keyboard.type("tutorial")
        page.keyboard.press("Enter")
        step(6, "Create the board")
        click("pcb")
        click("generate")

        step(7, "Route the tracks")
        click("fit")
        nets = page.evaluate(
            """(() => { const nets = {};
            for (const p of parts) for (const k of p.pads) if (k.net) (nets[k.net] ||= []).push([p.ref + '.' + k.number, p.x + k.dx, p.y + k.dy]);
            return Object.values(nets) })()"""
        )
        print("pads", json.dumps(nets), flush=True)
        expect(coach.locator("li")).to_have_count(3)
        wrong = False
        for i, ends in enumerate(nets):
            (a, x1, y1), (b, x2, y2) = ends
            names = [a, b]
            page.wait_for_timeout(100)
            click("route")
            tap([x1, y1])
            if names == ["BT1.1", "R1.1"] and not wrong:
                # Straight over other pads: the tutorial says so and does not go on.
                wrong = True
                tap([x2, y2])
                expect(coach.locator("li").first).to_contain_text("touches BT1 pad 2")
                page.screenshot(path=root / "touches.png")
                page.keyboard.press("Escape")
                page.keyboard.press("Control+z")
                until(page, "routes.length === 0")
                click("route")
                tap([x1, y1])
            around = {"BT1.1": 64, "D1.2": 81}.get(names[0])
            if around:
                tap([x1, around])
                tap([x2, around])
            tap([x2, y2])
            until(page, f"routes.length === {i + 1}")
            page.keyboard.press("Escape")
        step(8, "Check and save the board")
        save()

        step(9, "Look at it in 3D")
        click("three")
        expect(coach.locator("b")).to_have_text("You made and checked your first board", timeout=60000)
        page.wait_for_timeout(1500)
        page.screenshot(path=root / "done.png")
        click("coachClose")
        expect(coach).to_be_hidden()
        assert not errors, errors
        browser.close()
    board = root / "Home/Documents/CircuitForge/First board/First board.kicad_pcb"
    for kind, args in [("pcb drc", ["--all-track-errors", "--severity-error"]), ("sch erc", ["--severity-error"])]:
        file = board if kind.startswith("pcb") else board.with_suffix(".kicad_sch")
        report = root / (kind[:3] + ".json")
        subprocess.run([env["CIRCUITFORGE_KICAD"], *kind.split(), "--format", "json", *args, "-o", report, file], check=True, capture_output=True)
        found = json.loads(report.read_text(encoding="utf8"))
        assert not found.get("violations") and not found.get("unconnected_items"), found
        assert not any(s["violations"] for s in found.get("sheets", [])), found
    print("PASS tutorial", board)
finally:
    server.kill()
