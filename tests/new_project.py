"""An agent starts a design with no project open: it is made in CircuitForge and shown there.

Usage: python tests/new_project.py [exe] [fresh output dir]
"""

import private  # noqa: F401
import os
import subprocess
import tempfile
from pathlib import Path
from playwright.sync_api import sync_playwright
from editor_wait import until

os.environ["CIRCUITFORGE_TEST_LIVE"] = "1"
home = Path(tempfile.mkdtemp(dir=".lab")).resolve()
real = {k: os.environ.get(k) for k in ("USERPROFILE", "HOME")}
os.environ["USERPROFILE"] = os.environ["HOME"] = str(home)
from agent_client import exe, rpc, server, tool  # noqa: E402

gui = subprocess.Popen([exe, "--serve"], stdout=subprocess.PIPE, text=True)
# Only the programs under test use the empty home folder, not the browser.
for k, v in real.items():
    os.environ.pop(k)
    if v is not None:
        os.environ[k] = v
try:
    # Hosts cut the instructions at about 4,000 characters.
    said = rpc("initialize")["instructions"]
    assert len(said) < 4000 and "Never design in your own workspace" in said, len(said)
    assert "RAILS" in tool("cf_inspect", query="guide")["guide"].upper()
    assert "cf_open with new" in tool("cf_inspect", query="summary")["error"]
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=880))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(gui.stdout.readline().strip())
        page.wait_for_selector("#welcomeSkip")
        made = tool("cf_open", new=dict(name="Agent board"))
        assert "error" not in made and made["footprint_count"] == 0 and "guide" in made, made
        until(page, "() => model && document.title.includes('Agent board') && !busy")
        assert page.is_hidden("#welcome") and not page.is_visible("#chooser")
        folder = home / "Documents/CircuitForge/Agent board"
        assert (folder / "Agent board.kicad_pcb").is_file(), list(home.rglob("*.kicad_pcb"))
        assert "Agent board" in tool("cf_inspect", query="summary")["project_path"]
        # An empty project is used, not left behind for another one.
        assert "still empty" in tool("cf_open", new=dict(name="Second"))["error"]
        assert "expected" in tool("cf_open", new=dict())["error"]
        assert not errors, errors
        browser.close()
    print("PASS an agent's new project opens in the waiting window")
finally:
    gui.kill()
    server.stdin.close()
    server.wait(timeout=10)
