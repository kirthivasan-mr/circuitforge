"""Every installed example is complete, and opens as a copy from the start window."""

import private
import json
import os
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", root, flush=True)
HOME = Path("samples/Examples")
known = json.loads((HOME / "examples.json").read_text(encoding="utf8"))
assert 3 <= len(known) <= 5 and {e["name"] for e in known} == {p.name for p in HOME.iterdir() if p.is_dir()}
cli = os.environ.get("CIRCUITFORGE_KICAD") or str(Path(private._home) / "Programs/KiCad/10.0/bin/kicad-cli.exe")


def files(folder):
    return {p.relative_to(folder).as_posix(): p.read_bytes() for p in folder.rglob("*") if p.is_file() and ".circuitforge" not in p.parts}


def check(job):
    name, kind = job
    file = mine / name / f"{name}.kicad_{'pcb' if kind == 'drc' else 'sch'}"
    report = root / f"{name}-{kind}.json"
    more = ["pcb", "drc", "--all-track-errors", "--schematic-parity"] if kind == "drc" else ["sch", "erc"]
    # KiCad writes settings next to the board, so the copy is checked. It equals the original.
    subprocess.run([cli, *more, "--format", "json", "--severity-error", "-o", report, file], check=True, capture_output=True)
    found = json.loads(report.read_text(encoding="utf8"))
    items = found.get("violations", []) + found.get("unconnected_items", []) + found.get("schematic_parity", [])
    items += [v for s in found.get("sheets", []) for v in s["violations"]]
    assert not items, (name, kind, items)
    return f"{name} {kind}: 0 errors" + (", 0 unrouted" if kind == "drc" else "")


before = files(HOME)
assert not [p for p in before if p.endswith((".lck", ".kicad_prl"))], sorted(before)
env = dict(os.environ, USERPROFILE=str(root / "Home"))
(root / "Home").mkdir()
marker = Path(env["LOCALAPPDATA"]) / "CircuitForge/welcome-seen"
marker.parent.mkdir(parents=True, exist_ok=True)
marker.write_text("")
server = subprocess.Popen([exe, "--serve"], stdout=subprocess.PIPE, text=True, env=env)
mine = root / "Home/Documents/CircuitForge"
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1366, height=768))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(server.stdout.readline().strip())
        expect(page.locator("#chooser")).to_be_visible(timeout=60000)
        expect(page.locator("#exampleList button")).to_have_count(len(known))
        page.wait_for_timeout(300)
        page.screenshot(path=root / "chooser.png")
        # The first one twice: the second copy gets a free name.
        for name, folder in [(e["name"], e["name"]) for e in known] + [(known[0]["name"], known[0]["name"] + " 2")]:
            if not page.is_visible("#chooser"):
                page.click("#open")
            page.locator("#exampleList button").filter(has=page.locator("b", has_text=name)).click()
            expect(page.locator("#chooser")).to_be_hidden()
            expect(page.locator("#open")).to_be_enabled(timeout=60000)
            expect(page.locator("#file")).to_have_text(name)
            assert page.evaluate("parts.length > 1 && scene.tracks.length > 0 && pendingCount() === 0")
            assert files(mine / folder) == files(HOME / name), folder
            page.click("#fit")
            page.screenshot(path=root / f"{folder}.png")
        assert sorted(p.name for p in mine.iterdir()) == sorted([e["name"] for e in known] + [known[0]["name"] + " 2"])
        assert not errors, errors
        browser.close()
finally:
    server.kill()
with ThreadPoolExecutor(2) as pool:
    for line in pool.map(check, [(e["name"], kind) for e in known for kind in ("erc", "drc")]):
        print(line, flush=True)
assert files(HOME) == before, "an installed example changed"
print("PASS examples")
