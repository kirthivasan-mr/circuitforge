"""Connect agents: finds agents in a fake profile and changes only their CircuitForge entry."""

import lab  # noqa: F401
import json
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1]).resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
home = root / "Home Folder"
roaming, local = home / "AppData/Roaming", home / "AppData/Local"
env = dict(os.environ, USERPROFILE=str(home), APPDATA=str(roaming), LOCALAPPDATA=str(local))
for k in ["CODEX_HOME", "COPILOT_HOME"]:
    env.pop(k, None)
old = root / "Old Copy/CircuitForge.exe"
old.parent.mkdir()
shutil.copy(exe, old)
entry = dict(command=str(exe), args=["mcp"])
stale = dict(command=str(old), args=["mcp"])


def put(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(text.encode())
    return path


other = '"other": {"command": "keep", "n": 1.10}'
store = local / "Packages/AnthropicPBC.Claude_abc/LocalCache/Roaming/Claude"
work, pinned = root / "Work", root / "Pinned"
files = {
    "antigravity": put(home / ".gemini/config/mcp_config.json", '{"mcpServers": {%s, "circuitforge": %s}}' % (other, json.dumps(stale))),
    "claude": store / "claude_desktop_config.json",
    "claudecode": put(home / ".claude.json", '{"z": 1.10,\r\n "projects": %s, "a": "}{"}' % json.dumps({str(work): {}, str(pinned): {}, "//server/share": {}})),
    "codex": put(home / ".codex/config.toml", "model = 'x'\n[projects.'c:\\a']\ntrust_level = \"trusted\"\n"),
    "copilot": home / ".copilot/mcp-config.json",
    "cursor": put(home / ".cursor/mcp.json", ""),
    "gemini": put(home / ".gemini/settings.json", "// my notes\n{}"),
    f"folder:{work}": put(work / ".mcp.json", json.dumps(dict(mcpServers=dict(circuitforge=stale)))),
    f"folder:{pinned}": put(pinned / ".mcp.json", json.dumps(dict(mcpServers=dict(circuitforge=dict(command=str(exe), args=["a.kicad_pcb", "mcp"]))))),
}
store.mkdir(parents=True)
(roaming / "Claude").mkdir(parents=True)
(roaming / "Code/User").mkdir(parents=True)
before = {k: p.read_bytes() if p.exists() else None for k, p in files.items()}
board = shutil.copytree("samples/Blank", root / "Blank") / "Blank.kicad_pcb"
server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True, env=env)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page(viewport=dict(width=1366, height=768))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(server.stdout.readline().strip())
        expect(page.locator("#open")).to_be_enabled(timeout=60000)
        # The dot shows without opening the dialog, and names who is out of date.
        expect(page.locator("#mcp.attention")).to_be_visible()
        assert "Antigravity, Claude Code in Work use" in page.get_attribute("#mcp", "title")
        page.screenshot(path=root / "toolbar.png")
        page.click("#mcp")
        expect(page.locator("#mcpDlg")).to_be_visible()
        rows = {
            r.locator("input").get_attribute("value"): (r.get_attribute("class"), r.locator("input").is_checked())
            for r in page.locator("#agentList label").all()
        }
        assert rows == {
            "antigravity": ("other", True),
            "claude": ("new", True),
            "claudecode": ("new", True),
            "codex": ("new", True),
            "copilot": ("new", True),
            "cursor": ("new", True),
            "gemini": ("unreadable", False),
            f"folder:{work}": ("other", True),
            f"folder:{pinned}": ("pinned", False),
        }, rows
        assert "Always opens one project: a.kicad_pcb" in page.inner_text("#agentList .pinned")
        page.screenshot(path=root / "agents.png")
        assert page.inner_text("#connectAgents") == "Connect 7 agents"
        page.uncheck('#agentList input[value="cursor"]')
        assert page.inner_text("#connectAgents") == "Connect 6 agents"
        page.click("#connectAgents")
        expect(page.locator("#connectionStatus")).to_contain_text("Restart them to finish")
        page.screenshot(path=root / "connected.png")
        left = {"cursor", "gemini", f"folder:{pinned}"}
        for k, p in files.items():
            if k in left:
                assert p.read_bytes() == before[k], k
        # The dot goes away. Cursor is still offered.
        assert page.locator("#mcp.attention").count() == 0
        assert page.inner_text("#connectAgents") == "Connect 1 agent"
        page.click("#connectAgents")
        expect(page.locator("#connectionStatus")).to_have_text("Connected Cursor. Restart it to finish.")
        page.click("#otherAgent summary")
        assert json.loads(page.input_value("#mcpJson")) == dict(mcpServers=dict(circuitforge=entry))
        # A name that is not on the list is refused.
        assert "unknown agent" in page.evaluate("api('connect',{agents:['../x']}).catch(e=>e.message)")
        assert not errors, errors
        browser.close()
finally:
    server.terminate()
    server.wait(timeout=10)

for k in ["antigravity", "claude", "claudecode", "cursor", f"folder:{work}"]:
    assert json.loads(files[k].read_bytes())["mcpServers"]["circuitforge"] == entry, k
copilot = json.loads(files["copilot"].read_bytes())["mcpServers"]["circuitforge"]
assert copilot == entry | dict(type="stdio", tools=["*"]), copilot
codex = tomllib.loads(files["codex"].read_text())
assert codex["mcp_servers"] == dict(circuitforge=entry) and codex["model"] == "x", codex
assert other in files["antigravity"].read_text()
text = files["claudecode"].read_bytes()
assert b'"z": 1.10,\r\n "projects"' in text and text.endswith(b'"a": "}{"}')
assert not (roaming / "Claude/claude_desktop_config.json").exists()
saved = [p.read_bytes() for p in (local / "CircuitForge/agent-settings-backup").iterdir()]
assert sorted(saved) == sorted(before[k] for k in ["antigravity", "claudecode", "codex", "cursor", f"folder:{work}"])
print("PASS connect agents: found, connected, old copies flagged, pinned and unreadable left alone, backups", root)
