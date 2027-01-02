"""First run introduction, project chooser and command palette, with a fake profile."""

import lab  # noqa: F401
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
home = root / "Home Folder"
env = dict(
    os.environ,
    USERPROFILE=str(home),
    APPDATA=str(home / "AppData/Roaming"),
    LOCALAPPDATA=str(home / "AppData/Local"),
)
for name in ["CODEX_HOME", "COPILOT_HOME", "CIRCUITFORGE_KICAD"]:
    env.pop(name, None)
(home / ".cursor").mkdir(parents=True)
(home / ".codex").mkdir()
board = shutil.copytree("samples/Divider", root / "Divider") / "Divider.kicad_pcb"
marker = home / "AppData/Local/CircuitForge/welcome-seen"
# Commands that open windows are recorded instead of run.
RECORD = """
window.opened = [];
const real = api;
window.api = (op, v) => ['reveal','kicad','terminal','projects_folder','pick_parent'].includes(op) || v?.file === 'pick'
  ? (opened.push(op), Promise.resolve(v?.file === 'pick' ? {cancelled: true} : {path: 'C:\\\\Picked'}))
  : real(op, v);
0
"""


def session(pw, then, *args):
    server = subprocess.Popen(
        [exe, "--serve", *args], stdout=subprocess.PIPE, text=True, env=env
    )
    browser = pw.chromium.launch(channel="chrome")
    try:
        page = browser.new_page(viewport=dict(width=1366, height=768))
        page.set_default_timeout(15000)
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(server.stdout.readline().strip())
        then(page)
        assert not errors, errors
    finally:
        browser.close()
        server.terminate()
        server.wait(timeout=10)


def settle(page):
    """Wait for the opening animation of a dialog before taking its picture."""
    page.wait_for_timeout(100)
    page.evaluate("Promise.all([...document.querySelectorAll('dialog[open]')].flatMap(d=>d.getAnimations()).map(a=>a.finished)).then(()=>0)")


def fits(page):
    """Nothing is cut off sideways, and the buttons at the bottom stay in view."""
    cut = page.evaluate(
        """[...document.querySelectorAll('#welcome, #welcome .wpage:not([hidden]) *')]
        // The agent list reaches into the padding around it so that its ticks line up.
        .filter(e => e.id !== 'agentPanel' && e.clientWidth && e.scrollWidth > e.clientWidth + 1)
        .map(e => e.tagName + ' ' + e.textContent.trim().slice(0, 40))"""
    )
    assert not cut, cut
    box = page.locator("#welcomeNext").bounding_box()
    assert box["y"] + box["height"] <= page.viewport_size["height"], box


def first_run(page):
    expect(page.locator("#welcome")).to_be_visible(timeout=30000)
    assert not page.is_visible("#chooser") and not page.is_visible("#mcp")
    # This profile has no KiCad unless it is installed for all users.
    expect(page.locator("#welcomeKicad")).to_contain_text("KiCad 10 was")
    for step, name in enumerate(["works", "connect", "first"]):
        page.wait_for_timeout(150)
        for width, height in [(1366, 768), (900, 560)]:
            page.set_viewport_size(dict(width=width, height=height))
            fits(page)
            page.screenshot(path=root / f"welcome-{name}-{width}.png")
        page.set_viewport_size(dict(width=1366, height=768))
        if name == "connect":
            assert page.locator("#welcome #agentList label").count() == 2
            page.uncheck('#agentList input[value="codex"]')
            page.click("#connectAgents")
            expect(page.locator("#connectionStatus")).to_have_text(
                "Connected Cursor. Restart it to finish."
            )
            entry = json.loads((home / ".cursor/mcp.json").read_text())
            assert entry["mcpServers"]["circuitforge"] == dict(
                command=str(exe), args=["mcp"]
            )
            assert not (home / ".codex/config.toml").exists()
            page.screenshot(path=root / "welcome-connected.png")
        if step < 2:
            page.click("#welcomeNext")
    page.click("#prompts button >> nth=0")
    expect(page.locator("#promptCopied")).to_contain_text("Copied")
    # Shown counts as seen: closing the window here must not bring it back.
    assert marker.exists()
    page.click("#welcomeNext")
    # The last button leads to a new project.
    expect(page.locator("#projectName")).to_be_focused()
    settle(page)
    page.screenshot(path=root / "new-project.png")
    page.evaluate(RECORD)
    page.click("#browseParent")
    expect(page.locator("#projectParent")).to_have_value("C:\\Picked")
    # Cancelling the file dialog returns to the chooser without an error.
    page.click("#pick")
    expect(page.locator("#chooser")).to_be_visible()
    assert page.inner_text("#openError") == ""
    assert marker.exists()
    page.click("#howItWorks")
    expect(page.locator("#welcome")).to_be_visible()
    page.click("#welcomeSkip")
    expect(page.locator("#chooser")).to_be_visible()


def second_run(page):
    expect(page.locator("#chooser")).to_be_visible(timeout=30000)
    assert not page.is_visible("#welcome")
    settle(page)
    page.screenshot(path=root / "chooser.png")
    # No shortcut acts behind an open dialog.
    page.keyboard.press("Control+Shift+P")
    assert not page.is_visible("#palette")
    page.click("#cancel")
    page.keyboard.press("Control+Shift+P")
    titles = page.locator("#paletteList .command span").all_inner_texts()
    assert "Open CircuitForge projects folder" in titles
    assert not {"Open project folder", "Save project", "Undo"} & set(titles), titles


def palette(page):
    expect(page.locator("#open")).to_be_enabled(timeout=60000)
    assert not page.is_visible("#welcome")
    page.evaluate(RECORD)

    def run(text, title):
        page.keyboard.press("Control+Shift+P")
        page.keyboard.type(text)
        first = page.locator('.command[aria-selected="true"] span')
        expect(first).to_have_text(title)
        page.keyboard.press("Enter")
        expect(page.locator("#palette")).to_be_hidden()

    page.click("#commands")
    expect(page.locator("#paletteInput")).to_be_focused()
    settle(page)
    page.screenshot(path=root / "palette.png")
    page.keyboard.press("ArrowUp")
    last = page.locator(".command").last
    expect(last).to_have_attribute("aria-selected", "true")
    page.keyboard.type("zzz")
    assert page.inner_text("#paletteList") == "No command matches."
    page.keyboard.press("Escape")
    expect(page.locator("#palette")).to_be_hidden()

    run("project folder", "Open project folder")
    run("explorer project", "Open project folder")
    run("kicad", "Open project in KiCad")
    run("terminal", "Open terminal in project folder")
    run("projects", "Open CircuitForge projects folder")
    page.keyboard.press("Shift+Alt+R")
    assert page.evaluate("pendingCount()") == 0, "the shortcut rotated a part"
    page.keyboard.press("Control+o")
    expected = "reveal reveal kicad terminal projects_folder reveal open".split()
    for _ in range(50):  # Opening waits for the agent poll that is running.
        if page.evaluate("opened") == expected:
            break
        page.wait_for_timeout(100)
    assert page.evaluate("opened") == expected, page.evaluate("opened")
    expect(page.locator("#open")).to_be_enabled()
    # The open project stays when the file dialog is cancelled.
    assert not page.is_visible("#chooser") and page.evaluate("model.board") == board.name
    run("schematic", "Show schematic")
    assert page.evaluate("sch") is not None and page.evaluate("!!sch")
    run("show pcb", "Show PCB")
    assert not page.evaluate("!!sch")
    run("mcp", "Connect agents…")
    expect(page.locator("#mcpDlg #agentPanel")).to_be_visible()
    settle(page)
    page.screenshot(path=root / "agents.png")
    page.click("#mcpHow")
    expect(page.locator("#welcome .agentHost #agentPanel")).to_be_visible()
    assert page.inner_text("#welcomeSkip") == "Close"
    page.click("#welcomeSkip")
    assert not page.is_visible("#chooser")
    page.keyboard.press("Control+n")
    expect(page.locator("#projectName")).to_be_focused()


def ready(page):
    expect(page.locator("#open")).to_be_enabled(timeout=60000)
    page.wait_for_function("typeof model !== 'undefined' && !!model", timeout=60000)
    assert not page.is_visible("#chooser") and not page.is_visible("#welcome")
    return page.evaluate("[model.board, !!sch]")


def last_project(pw):
    """A start without a file goes on with the last project, on the view it was left in."""

    def leave_on(button, sch):
        def steps(page):
            shown = ready(page)
            with page.expect_response(lambda r: '"op":"view"' in (r.request.post_data or "")):
                page.click(button)
            return shown + [sch]
        return steps

    def other_window(page):
        assert ready(page) == [board.name, False], "the board was shown last"
        # The project is open here, so a second window asks.
        session(pw, lambda second: expect(second.locator("#chooser")).to_be_visible(timeout=30000))

    def missing(page):
        expect(page.locator("#chooser")).to_be_visible(timeout=30000)
        expect(page.locator("#openError")).to_contain_text("moved, renamed or deleted")
        assert board.name in page.inner_text("#openError")

    def on_sheet(page):
        assert ready(page) == [board.name, True], "the schematic was shown last"
        with page.expect_response(lambda r: '"op":"view"' in (r.request.post_data or "")):
            page.click("#pcb")

    session(pw, leave_on("#schematic", True), str(board))
    session(pw, on_sheet)
    session(pw, other_window)
    board.parent.rename(root / "Moved")
    session(pw, missing)


with sync_playwright() as pw:
    session(pw, first_run)
    session(pw, second_run)
    session(pw, palette, str(board))
    last_project(pw)
print("PASS introduction, agent connection, project chooser, command palette", root)
