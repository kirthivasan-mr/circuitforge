"""Agent progress as steps: parts, schematic, placement, routing, final check.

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
        shows(page, "current open open open open", "library lookup")

        # One part alone: its pins are open, so ERC blocks it.
        file = board.with_suffix(".kicad_sch").name
        part = lambda ref, lib, value, xy, angle: dict(lib="CircuitForge:" + lib, reference=ref, value=value, xy=xy, angle=angle)
        lone = tool("cf_draft", revision=rev, sheets=[dict(file=file, symbols=[part("R1", "Resistor", "330", nm(116.84, 63.5), 0)])])
        assert not lone["validation"]["allowed"], lone
        shows(page, "done blocked open open open", "blocked draft")
        why = page.locator("#agentSteps .stop button")
        assert why.inner_text().startswith(f"Schematic has errors ({len(lone['errors'])}): "), why.inner_text()
        full = page.locator("#agentSteps .stop ul")
        assert not full.is_visible()
        why.hover()
        assert full.is_visible() and full.locator("li").count() == len(lone["errors"]), full.inner_text()
        page.mouse.move(700, 500)
        assert not full.is_visible()
        why.focus()
        assert full.is_visible() and why.get_attribute("aria-describedby") == full.get_attribute("id")
        why.blur()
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
        shows(page, "done current open open open", "dropped draft")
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
        shows(page, "done current open open open", "checked draft")
        rev = commit(good)
        shows(page, "done done open open open", "saved schematic")

        layout = tool("cf_layout", revision=rev)
        shows(page, "done done current open open", "layout")
        rev = commit(tool("cf_draft", revision=rev, layout=layout["digest"]))
        shows(page, "done done done open open", "saved placement")

        pads = {f["ref"] + "." + p["number"]: p for f in layout["pads"]["footprints"] for p in f["pads"]}
        first = tool("cf_draft", revision=rev, autoroute=dict(passes=10))
        shows(page, "done done done current open", "routing draft")
        rev = commit(first)
        shows(page, "done done done done open", "saved routing")

        late = browser.new_page(viewport={"width": 1100, "height": 800})
        ready(late, url)
        shows(late, "done done done done open", "late window")
        # Unsaved edits leave the events unread. They are then read on every tick.
        until(late, "() => !following && !busy && !drag", timeout=60000)  # View only until the agent pauses.
        late.evaluate("""() => { const p = parts.find(active); commitEdit('Test move', () => (p.x += 0.5)); }""")
        assert late.evaluate("() => held()")
        # 8 A is far too much for these tracks.
        review = tool("cf_inspect", query="review", currents_a={"/VCC": 8}, power_w={"D1": 0})
        assert review["status"] == "fix", review
        shows(late, "done done done done blocked", "review beside unsaved edits")
        late.wait_for_timeout(1500)
        shows(late, "done done done done blocked", "events read again")
        assert late.evaluate("() => held() && pendingCount() === 1"), "the user's edit is untouched"
        shows(page, "done done done done blocked", "review")
        assert page.locator("#agentSteps .stop li").count() == min(review["todo_total"], 9)
        page.screenshot(path=str(root / "steps-review.png"))

        undone = tool("cf_transaction", transaction=first["transaction"], action="undo", digest=first["digest"])
        assert "error" not in undone, undone
        shows(page, "done done done open open", "undone routing")

        # Another agent session starts without the steps of this one.
        again = subprocess.Popen([exe, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, encoding="utf-8")
        try:
            call = dict(name="cf_inspect", arguments=dict(query="library"))
            again.stdin.write(json.dumps(dict(jsonrpc="2.0", id=1, method="tools/call", params=call)) + "\n")
            again.stdin.flush()
            again.stdout.readline()
            shows(page, "current open open open open", "new session")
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
