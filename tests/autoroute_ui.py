"""The Autoroute button: routing an example board and saving it, rejecting a result,
and progress and Cancel on a large board. Works on copies without their tracks.

Usage: python tests/autoroute_ui.py [exe] [small|large]"""

import private  # noqa: F401
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from time import monotonic

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
only = sys.argv[2] if len(sys.argv) > 2 else None
lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
IDLE = "typeof model !== 'undefined' && !!model && !busy && !recovering && !following"


def bare(source, name):
    """A copy of a sample without tracks and vias."""
    skip = shutil.ignore_patterns(".history", ".circuitforge", "*.lck", "*.kicad_prl")
    board = shutil.copytree(source.parent, lab / name, ignore=skip) / source.name
    text, out, at = board.read_text(encoding="utf8"), [], 0
    for m in re.finditer(r"\((segment|arc|via)\s*\(", text):
        if m.start() < at:
            continue
        out.append(text[at : m.start()])
        at, depth, quoted = m.start(), 0, False
        while True:
            c = text[at]
            if c == '"' and text[at - 1] != "\\":
                quoted = not quoted
            depth += 0 if quoted else (c == "(") - (c == ")")
            at += 1
            if not depth:
                break
    board.write_text("".join(out) + text[at:], encoding="utf8", newline="\n")
    assert "(segment" not in board.read_text(encoding="utf8")
    return board


def digest(board):
    return hashlib.sha256(board.read_bytes()).digest()


def small(page, board):
    before = digest(board)
    button = page.locator("#routeAll")
    expect(button).to_be_enabled()
    # It belongs to the board, not to the schematic.
    page.click("#schematic")
    expect(button).to_be_hidden()
    page.click("#pcb")
    expect(button).to_be_enabled()

    # Pending edits come first.
    page.evaluate("commitEdit('Moved', () => { parts.find(active).x += 1; })")
    button.click()
    expect(page.locator("#hint")).to_contain_text("Save or discard")
    page.click("#undo")
    until(page, "pendingCount() === 0")

    button.click()
    expect(page.locator("#routeAllDlg")).to_be_visible()
    page.screenshot(path=lab / "dialog.png")
    page.click("#routeAllGo")
    until(page, "!busy && !!preview?.validation?.autoroute")
    v = page.evaluate("preview.validation")
    assert v["unrouted"] == 0 and v["autoroute"]["segments"] > 0, v
    assert digest(board) == before, "nothing is saved before the click"
    page.screenshot(path=lab / "routed.png")
    expect(button).to_be_disabled()
    expect(page.locator("#reject")).to_have_text("Reject routing")
    page.click("#reject")
    until(page, "!busy && !preview?.transaction && scene.tracks.length === 0")
    assert digest(board) == before

    # From the command palette, and this time it is saved.
    page.keyboard.press("Control+Shift+P")
    page.keyboard.type("autoroute")
    page.keyboard.press("Enter")
    page.click("#routeAllGo")
    until(page, "!busy && !!preview?.validation?.autoroute")
    page.click("#save")
    until(page, "!busy && !preview?.transaction && scene.tracks.length > 0")
    assert "(segment" in board.read_text(encoding="utf8")
    # Nothing is left to do, and the editor says so.
    until(page, IDLE)
    button.click()
    expect(page.locator("#hint")).to_contain_text("already routed")
    expect(page.locator("#routeAllDlg")).to_be_hidden()
    print("PASS small board: reject, save", v["autoroute"]["segments"], "segments", flush=True)


def large(page, board):
    before = digest(board)
    page.click("#routeAll")
    page.select_option("#routeAllLimit", "600")
    page.click("#routeAllGo")
    began = monotonic()
    until(page, "/\\d+ of \\d+ connected/.test($('hint').textContent)")
    line = page.inner_text("#hint")
    expect(page.locator("#stopCheck")).to_be_visible()
    page.screenshot(path=lab / "progress.png")
    asked = monotonic()
    page.click("#stopCheck")
    until(page, "!busy", 30000)
    took = monotonic() - asked
    expect(page.locator("#result")).to_contain_text("Cancelled. Nothing was changed.")
    assert took < 10, took
    assert digest(board) == before
    assert page.evaluate("!preview?.transaction && scene.tracks.length === 0")
    expect(page.locator("#stopCheck")).to_be_hidden()
    expect(page.locator("#routeAll")).to_be_enabled()
    # The cancel does not reach the next action.
    assert page.evaluate("api('progress').then(p => p.step)") is None
    assert page.evaluate("api('erc', {revision: model.revision}).then(() => '', e => e.message)") == ""
    print(f"PASS large board: '{line}', after {asked - began:.0f} s stopped in {took:.1f} s", flush=True)


CASES = {
    "small": (small, Path("samples/Examples/Blinking LED/Blinking LED.kicad_pcb")),
    "large": (large, Path("samples/TinyTapeout/tinytapeout-demo.kicad_pcb")),
}
for name, (case, source) in CASES.items():
    if only and name != only:
        continue
    board = bare(source, name)
    server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
    try:
        url = server.stdout.readline().strip()
        with sync_playwright() as pw:
            browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
            page = browser.new_page(viewport=dict(width=1440, height=880))
            failed = []
            page.on("pageerror", lambda e: failed.append(str(e)))
            page.on("dialog", lambda d: d.accept())
            page.goto(url)
            until(page, IDLE)
            case(page, board)
            assert not failed, failed
            browser.close()
    finally:
        server.terminate()
        server.wait(timeout=15)
