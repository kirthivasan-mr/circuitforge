"""Agent progress as a short list: schematic, PCB, routing. Errors are in a tab.

Usage: python tests/steps_ui.py [exe] [fresh output dir]
A real MCP server builds the battery / resistor / LED circuit. One draft is
blocked and then corrected. A window opened late and one with unsaved edits show
the same steps, and a new agent session starts without the old ones.
"""

import private  # noqa: F401
import json
import os
import subprocess
from editor_wait import until
from playwright.sync_api import sync_playwright

os.environ["CIRCUITFORGE_TEST_LIVE"] = "1"
from agent_client import board, exe, root, server, tool, nm  # noqa: E402

STRIP = """() => document.getElementById('agentSteps')?.hidden === false
    ? [...document.querySelectorAll('#agentSteps li.step')].map(s => s.className.split(' ')[1]).join(' ') : ''"""


def shows(page, want, why=""):
    try:
        until(page, f"() => ({STRIP})() === '{want}'", timeout=30000)
    except AssertionError:
        raise AssertionError(f"{why}: expected {want}, got {page.evaluate(STRIP)}, {page.inner_text('#agentSteps')}")
    print("steps", want, flush=True)


def ready(page, url):
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.goto(url)
    until(page, "() => typeof model !== 'undefined' && model && model.path && !busy")


def commit(draft):
    assert draft["validation"]["allowed"], draft.get("errors") or draft.get("blocked_by")
    out = tool("cf_transaction", transaction=draft["transaction"], action="commit", digest=draft["digest"])
    assert "error" not in out, out
    return tool("cf_inspect", query="summary")["revision"]


errors = []
gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    url = gui.stdout.readline().strip()
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport={"width": 1440, "height": 880})
        ready(page, url)
        assert not page.evaluate(STRIP), "no strip before an agent works"

        rev = tool("cf_inspect", query="summary")["revision"]
        until(page, "() => !document.getElementById('followBadge').hidden")
        assert not page.evaluate(STRIP), "reading the design is not a step"
        tool("cf_inspect", query="library", full=True)
        until(page, "() => stepsNow.runs[stepsNow.last]?.at === 'parts'")
        assert not page.evaluate(STRIP), "the parts list is not on the canvas"

        # One part alone: its pins are open, so ERC blocks it.
        file = board.with_suffix(".kicad_sch").name
        part = lambda ref, lib, value, xy, angle: dict(lib="CircuitForge:" + lib, reference=ref, value=value, xy=xy, angle=angle)
        lone = tool("cf_draft", revision=rev, sheets=[dict(file=file, symbols=[part("R1", "Resistor", "330", nm(116.84, 63.5), 0)])])
        assert not lone["validation"]["allowed"], lone
        shows(page, "blocked open open", "blocked draft")
        # The canvas shows the list alone. The reasons are in a tab of the bottom panel.
        assert page.locator("#agentSteps li > span:not(.stepWord)").all_inner_texts() == ["Schematic", "PCB", "Routing"]
        assert page.locator("#agentSteps button").count() == 0
        tab = page.locator("#agentErrors")
        assert tab.inner_text() == f"Agent errors ({len(lone['errors'])})", tab.inner_text()
        tab.click()
        assert page.locator("#events .event").count() == len(lone["errors"])
        assert page.locator("#events .event time").first.inner_text() == "Schematic"
        # The state is in words too, for a screen reader.
        assert "Schematic, has errors" in page.evaluate("() => document.querySelector('#agentSteps ol').textContent")
        assert "Schematic has errors" in page.evaluate("() => document.querySelector('#agentSteps [role=status]').textContent")
        # A click on the strip reaches the canvas, and badge and strip do not overlap.
        assert page.evaluate("""() => {
            const r = document.querySelector('#agentSteps ol').getBoundingClientRect(),
              b = document.getElementById('followBadge').getBoundingClientRect();
            return document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2) === canvas && b.bottom <= r.top;
        }""")
        page.screenshot(path=str(root / "steps-blocked.png"))

        # A dropped draft leaves no mark. The corrected one is done once it is saved.
        tool("cf_transaction", transaction=lone["transaction"], action="abort")
        shows(page, "current open open", "dropped draft")
        until(page, "() => document.getElementById('agentErrors').hidden && tab === 'activity'")
        good = tool(
            "cf_draft",
            revision=rev,
            amend=dict(transaction=lone["transaction"]),
            sheets=[dict(
                file=file,
                symbols=[part("BT1", "Battery", "3V", nm(101.6, 76.2), 270), part("D1", "LED", "Red", nm(132.08, 76.2), 90)],
                labels=[dict(pin=p, text=t) for p, t in [("BT1.1", "VCC"), ("R1.1", "VCC"), ("R1.2", "LED"), ("D1.2", "LED"), ("D1.1", "GND"), ("BT1.2", "GND")]],
            )],
        )
        assert good["validation"]["allowed"], good
        until(page, "() => document.getElementById('agentSteps').textContent.includes('checked, not saved')", timeout=30000)
        shows(page, "current open open", "checked draft")
        rev = commit(good)
        shows(page, "done open open", "saved schematic")

        layout = tool("cf_layout", revision=rev)
        shows(page, "done current open", "layout")
        rev = commit(tool("cf_draft", revision=rev, layout=layout["digest"]))
        shows(page, "done done open", "saved placement")

        pads = {f["ref"] + "." + p["number"]: p for f in layout["pads"]["footprints"] for p in f["pads"]}
        first = tool("cf_draft", revision=rev, autoroute=dict(passes=10))
        shows(page, "done done current", "routing draft")
        rev = commit(first)
        shows(page, "done done done", "saved routing")

        late = browser.new_page(viewport={"width": 1100, "height": 800})
        ready(late, url)
        shows(late, "done done done", "late window")
        # Unsaved edits leave the events unread. They are then read on every tick.
        until(late, "() => !following && !busy && !drag", timeout=60000)  # View only until the agent pauses.
        late.evaluate("""() => { const p = parts.find(active); commitEdit('Test move', () => (p.x += 0.5)); }""")
        assert late.evaluate("() => held()")
        # 8 A is far too much for these tracks.
        review = tool("cf_inspect", query="review", currents_a={"/VCC": 8}, power_w={"D1": 0})
        assert review["status"] == "fix", review
        shows(late, "done done done", "review beside unsaved edits")
        late.wait_for_timeout(1500)
        shows(late, "done done done", "events read again")
        assert late.evaluate("() => held() && pendingCount() === 1"), "the user's edit is untouched"
        shows(page, "done done done", "review")
        # A thin track is advice, not an error. It has a tab of its own.
        assert page.locator("#agentErrors").is_hidden(), page.inner_text("#agentErrors")
        assert page.inner_text("#agentNotes") == f"Review notes ({len(review['todo'])})", page.inner_text("#agentNotes")
        page.locator("#agentNotes").click()
        assert page.locator("#events .event").count() == len(review["todo"])
        page.screenshot(path=str(root / "steps-review.png"))

        undone = tool("cf_transaction", transaction=first["transaction"], action="undo", digest=first["digest"])
        assert "error" not in undone, undone
        shows(page, "done done open", "undone routing")

        # Another agent session starts without the steps of this one.
        again = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        try:
            call = dict(name="cf_inspect", arguments=dict(query="library"))
            again.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call", params=call)) + "\n")
            again.stdin.flush()
            again.stdout.readline()
            until(page, "() => stepsNow.runs[stepsNow.last]?.at === 'parts'")
            assert not page.evaluate(STRIP), "new session"
        finally:
            again.stdin.close()
            again.wait(timeout=10)
        assert not errors, errors
        browser.close()
    print("PASS agent steps: progress, blocked and corrected draft, late window, unsaved edits, undo, new session")
finally:
    gui.kill()
    server.stdin.close()
    server.wait(timeout=10)
