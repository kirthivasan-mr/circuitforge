"""The simulation in the editor and for agents: an overloaded resistor is
reported, and supplies, loads and open switches can be stated. Works on copies.

Usage: python tests/simulate_ui.py [exe]"""

import private  # noqa: F401
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
skip = shutil.ignore_patterns(".history", ".circuitforge", "*.lck", "*.kicad_prl")
IDLE = "typeof model !== 'undefined' && !!model && !busy && !recovering && !following"


def copy(name, to, change=()):
    board = shutil.copytree(Path("samples/Examples") / name, lab / to, ignore=skip) / f"{name}.kicad_pcb"
    for file in (board, board.with_suffix(".kicad_sch")):
        text = file.read_text(encoding="utf8")
        for old, new in change:
            assert old in text, (file.name, old)
            text = text.replace(old, new)
        file.write_text(text, encoding="utf8", newline="\n")
    return board


def agent(board, *calls):
    """Answers of the MCP server to cf_inspect."""
    p = subprocess.Popen([exe, board, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf8")
    try:
        def rpc(i, method, params):
            p.stdin.write(json.dumps(dict(jsonrpc="2.0", id=i, method=method, params=params)) + "\n")
            p.stdin.flush()
            return json.loads(p.stdout.readline())["result"]

        rpc(0, "initialize", dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="test", version="1")))
        return [rpc(i, "tools/call", dict(name="cf_inspect", arguments=a)) for i, a in enumerate(calls, 1)]
    finally:
        p.terminate()
        p.wait(timeout=15)


# A 12 V battery on a circuit made for 3 V.
bad = copy("Button LED", "Bad", [('"3V"', '"12V"')])
sim, review, wrong = agent(
    bad,
    dict(query="simulate"),
    dict(query="review"),
    dict(query="simulate", conditions=dict(net_v={"NOPE": 5})),
)
sim = sim["structuredContent"]
found = {(f["reference"], f["kind"]) for f in sim["findings"]}
assert ("R1", "over_rating") in found and ("D1", "over_rating") in found, sim
resistor = next(p for p in sim["parts"] if p["reference"] == "R1")
# The circuit as a hand calculation: one loop, so one current.
ohm = resistor["v"] / resistor["a"]
assert abs(resistor["power_w"] - resistor["v"] ** 2 / ohm) < 1e-3 * resistor["power_w"]
led = next(p for p in sim["parts"] if p["reference"] == "D1")
assert abs(resistor["v"] + led["v"] - 12) < 0.01 and abs(resistor["a"] - led["a"]) < 1e-3 * led["a"], sim
todo = review["structuredContent"]["todo"]
assert any(t["kind"] == "over_rating" and t.get("reference") == "R1" for t in todo), todo
assert wrong["isError"] and "unknown net NOPE" in json.dumps(wrong), wrong

board = copy("Blinking LED", "Blink")
before = {f: f.read_bytes() for f in board.parent.iterdir() if f.suffix in (".kicad_sch", ".kicad_pcb")}
server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = server.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=880))
        failed = []
        page.on("pageerror", lambda e: failed.append(str(e)))
        page.goto(url)
        until(page, IDLE)
        events = page.locator("#events")
        page.click("#simulation")
        until(page, "!busy && !!simNow()")
        expect(events).to_contain_text("No part is over its rating")
        # The output of the timer is unknown, and the page says so.
        expect(events).to_contain_text("only if U1 does nothing there")
        page.screenshot(path=lab / "result.png")

        # State an output that is high, and the current of the chip.
        page.click("#simAsk")
        until(page, "simDialog.dlg.open && !busy")
        row = page.locator(".simRow").nth(0)
        row.get_by_label("Kind").select_option("pin_v")
        row.get_by_label("Net, pin or part").select_option("U1.3")
        page.click("#simGo")
        expect(page.locator(".simNote")).to_contain_text("Enter a value for U1.3")
        row.get_by_label("Value").fill("4.5")
        page.click("#simAdd")
        row = page.locator(".simRow").nth(1)
        row.get_by_label("Kind").select_option("pin_a")
        row.get_by_label("Net, pin or part").select_option("U1.8")
        row.get_by_label("Value").fill("6")
        page.screenshot(path=lab / "dialog.png")
        page.click("#simGo")
        until(page, "!busy && !!simNow()?.conditions?.pin_v?.['U1.3']")
        now = page.evaluate("simNow()")
        assert now["conditions"]["pin_a"] == {"U1.8": 0.006}, now["conditions"]
        lamp = next(p for p in now["parts"] if p["reference"] == "D1")
        assert 0.001 < lamp["a"] < 0.02 and "depends_on" not in lamp, lamp
        assert next(s for s in now["supplies"] if s["supply"] == "+5V")["a"] >= 0.006
        page.screenshot(path=lab / "stated.png")

        # The statements are kept with the project.
        page.reload()
        until(page, IDLE)
        page.click("#simulation")
        until(page, "!busy && !!simNow()")
        assert page.evaluate("simNow().conditions.pin_v") == {"U1.3": 4.5}
        assert not failed, failed
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=15)
assert all(f.read_bytes() == data for f, data in before.items()), "a simulation changes no design file"
print("PASS simulation: overloaded resistor, review, stated supplies and loads")
