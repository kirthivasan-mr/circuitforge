"""Crash recovery: an unsaved draft survives a killed workspace and is restored,
undone and discarded. A draft made on another revision is never merged."""

import private  # noqa: F401
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
project = shutil.copytree("samples/Divider", root / "Divider")
board = project / "Divider.kicad_pcb"
before = {f.name: f.read_bytes() for f in project.iterdir() if f.is_file()}
drafts = project / ".circuitforge" / "drafts"
print("Test root", root, flush=True)


def saved():
    return list(drafts.glob("*.json")) if drafts.exists() else []


def wait_for(test, what, seconds=20):
    import time

    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if test():
            return
        time.sleep(0.1)
    raise AssertionError("timed out waiting for " + what)


def session(pw, answer):
    """Start a workspace, open it in Chrome and answer every confirm with `answer`."""
    server = subprocess.Popen(
        [exe, "--serve", board], stdout=subprocess.PIPE, text=True
    )
    browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
    page = browser.new_page(viewport=dict(width=1440, height=900))
    page.on(
        "pageerror", lambda e: (print("pageerror", e, flush=True), errors.append(e))
    )
    asked = []

    def dialog(d):
        asked.append(d.message)
        d.accept() if answer else d.dismiss()

    page.on("dialog", dialog)
    page.goto(server.stdout.readline().strip())
    expect(page.locator("#open")).to_be_enabled(timeout=120000)
    return server, browser, page, asked


def close(server, browser, crash=False):
    browser.close()
    server.kill() if crash else server.terminate()
    server.wait(timeout=10)


r1 = "sheet.symbols.find(p=>p.ref==='R1')"
errors = []
# Two pads on one named net, in board mm, for a drawn PCB track.
PADS = """(() => { const at = parts.flatMap(p => p.pads.map(d => ({net: d.net, xy: [p.x + d.dx, p.y + d.dy]})));
  const a = at.find(d => d.net && at.filter(e => e.net === d.net).length > 1);
  return [a.xy, at.find(e => e !== a && e.net === a.net).xy]; })()"""


def tap(page, x, y):
    pt = page.evaluate(
        "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}",
        [x, y],
    )
    page.mouse.click(*pt)


try:
    with sync_playwright() as pw:
        # 1. Edit, see the draft saved, then kill the workspace.
        server, browser, page, asked = session(pw, True)
        assert not asked and not saved()
        page.click("#schematic")
        page.locator("#list button").filter(has_text="R1").first.click()
        page.fill("#value", "47k")
        page.click("#editValue button")
        until(page, r1 + ".value==='47k'")
        # A PCB track too, so restoring rebuilds cached canvas paths.
        page.click("#pcb")
        a, b = page.evaluate(PADS)
        page.click("#route")
        tap(page, *a)
        tap(page, b[0], a[1])
        tap(page, *b)
        until(page, "routes.length===1")
        wait_for(lambda: saved(), "draft file")
        close(server, browser, crash=True)

        # 2. Reopen: the draft is offered and restored with its undo steps.
        server, browser, page, asked = session(pw, True)
        until(page, "past.length===2 && routes.length===1 && " + r1 + ".value==='47k'")
        assert len(asked) == 1 and "(2 edits)" in asked[0], asked
        assert page.evaluate("pendingCount()") == 2
        page.click("#fit")
        page.wait_for_timeout(300)
        assert not errors, errors
        # Undo returns to the saved project and removes the draft file.
        page.click("#undo")
        until(page, "!routes.length && pendingCount()===1 && " + r1 + ".value==='47k'")
        page.click("#undo")
        until(page, r1 + ".value!=='47k' && !pendingCount()")
        wait_for(lambda: not saved(), "draft removal after undo")
        page.click("#redo")
        page.click("#redo")
        wait_for(lambda: saved(), "draft after redo")
        close(server, browser)

        # 3. A new file that is not part of the design does not touch the draft.
        (project / "notes.txt").write_text("added outside CircuitForge\n")
        server, browser, page, asked = session(pw, True)
        until(page, "routes.length===1 && " + r1 + ".value==='47k'")
        assert len(asked) == 1 and "Restore" in asked[0], asked
        close(server, browser)
        # The design changes on disk: the draft is stale and never merged.
        rules = next(project.glob("*.kicad_pcb")).with_suffix(".kicad_dru")
        assert not rules.exists()
        rules.write_text("(version 1)\n")
        server, browser, page, asked = session(pw, False)
        until(
            page,
            "recovering===true && document.querySelector('#events').textContent.includes('outdated')",
        )
        assert len(asked) == 1 and "cannot be restored" in asked[0], asked
        assert page.evaluate("!pendingCount() && " + r1 + ".value!=='47k'")
        assert saved(), "Cancel must keep the stale draft"
        # Autosave is paused, so a new edit does not overwrite the kept draft.
        kept = saved()[0].read_bytes()
        page.click("#schematic")
        page.locator("#list button").filter(has_text="R2").first.click()
        page.fill("#value", "1k")
        page.click("#editValue button")
        until(page, "pendingCount()===1")
        page.wait_for_timeout(1500)
        assert saved()[0].read_bytes() == kept
        close(server, browser)

        # 4. Accepting the stale prompt discards it.
        server, browser, page, asked = session(pw, True)
        until(page, "recovering===false")
        assert len(asked) == 1 and "cannot be restored" in asked[0], asked
        wait_for(lambda: not saved(), "stale draft discard")
        close(server, browser)

    after = {f.name: f.read_bytes() for f in project.iterdir() if f.is_file()}
    after.pop("notes.txt")
    after.pop(rules.name)
    assert {k: v for k, v in after.items() if not k.endswith(".kicad_prl")} == {
        k: v for k, v in before.items() if not k.endswith(".kicad_prl")
    }, "project files changed"
    print("PASS autosave, crash restore, undo discard, stale draft kept then discarded")
except BaseException:
    raise
