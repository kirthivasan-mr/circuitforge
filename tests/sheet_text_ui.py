"""Schematic text stays readable: an LM74700 circuit at all four rotations, with a
label on every pin. No text may cover other text or a part, saved or turned in the
editor. Needs KiCad's symbol libraries."""

import private  # noqa: F401
import json
import re
import shutil
import subprocess

from agent_client import board, exe, nm, root, rpc, server, tool
from editor_wait import until
from playwright.sync_api import sync_playwright

PARTS = {"IC": "Power_Management:LM74700", "C": "CircuitForge:Capacitor", "FLAG": "power:PWR_FLAG"}
CHECK = """() => {
  const items = sheetText(sheet), bad = [];
  items.forEach((a, i) => items.forEach((b, j) => {
    if (i < j && crosses(a.box, b.box)) bad.push(a.text + ' on ' + b.text);
  }));
  for (const p of sheet.symbols) {
    const { body } = symbolShape(p, defFor(p));
    for (const t of items) if (!t.pin && crosses(t.box, body)) bad.push(t.text + ' on ' + p.ref);
  }
  return { bad, count: items.length };
}"""

try:
    rpc("initialize", dict(protocolVersion="2025-11-25", capabilities={}, clientInfo=dict(name="text", version="0")))
    rev = tool("cf_inspect", query="summary")["revision"]
    symbols, labels, quiet = [], [], []
    ic = tool("cf_inspect", query="library", source="kicad", filter="LM74700", full=True)
    pins = next(s for s in ic["symbols"] if s["lib"] == PARTS["IC"])["pins_by_angle"]["0"]
    for i, angle in enumerate((0, 90, 180, 270)):
        x, y = 63.5 + 76.2 * (i % 2), 50.8 + 76.2 * (i // 2)
        symbols.append(dict(id=None, lib=PARTS["IC"], reference=f"U{i + 1}", xy=nm(x, y), angle=angle, value="LM74700-Q1"))
        for k, dy in enumerate((0, 27.94)):
            symbols.append(dict(id=None, lib=PARTS["C"], reference=f"C{2 * i + k + 1}", xy=nm(x + 35.56, y + dy), angle=angle, value="100n"))
            labels += [dict(pin=f"C{2 * i + k + 1}.1", text="VIN_FUSED"), dict(pin=f"C{2 * i + k + 1}.2", text="GND")]
        symbols.append(dict(id=None, lib=PARTS["FLAG"], reference=f"#FLG0{i + 1}", xy=nm(x + 35.56, y - 27.94), angle=0, value="PWR_FLAG"))
        labels.append(dict(pin=f"#FLG0{i + 1}.1", text="VIN_FUSED"))
        labels += [dict(pin=f"U{i + 1}.{p['number']}", text="LM_" + re.sub(r"\W", "", p["name"])) for p in pins]
    sheet = dict(file="Blank.kicad_sch", symbols=symbols, labels=labels)
    draft = tool("cf_draft", revision=rev, sheets=[sheet])
    assert "transaction" in draft, draft
    # A symbol on top of another one is reported (it does not block).
    assert "crowded_symbols" not in draft["validation"], draft["validation"]["crowded_symbols"]
finally:
    server.stdin.close()
    server.wait(timeout=30)

# The sheet is about text, not a working circuit, so the checked copy is opened
# instead of a saved one.
candidate = next(root.rglob(draft["transaction"])) / "candidate"
project = shutil.copytree(candidate, root / "Sheet") / "Blank.kicad_sch"
print("Sheet", project, flush=True)
app = subprocess.Popen([exe, "--serve", project.with_suffix(".kicad_pcb")], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel="chrome")
        page = browser.new_page(viewport=dict(width=1600, height=1000))
        errors = []
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(re.search(r"http\S+", app.stdout.readline())[0])
        until(page, "typeof sheet === 'object' && !!sheet?.symbols.length")
        page.evaluate("setView(true)")
        page.evaluate("fit()")
        page.wait_for_timeout(300)
        page.screenshot(path=root / "sheet.png")
        found = page.evaluate(CHECK)
        print(json.dumps(found), flush=True)
        assert found["count"] > 60 and not found["bad"], found
        # Turning a part in the editor keeps its text clear as well.
        for ref in ("U1", "C1"):
            for turn in range(3):
                page.evaluate("(ref) => { const p = sheet.symbols.find((p) => p.ref === ref); p.angle = norm(p.angle + 90); paint(); }", ref)
                bad = page.evaluate(CHECK)["bad"]
                assert not [b for b in bad if b.endswith(" on " + ref) or b.startswith((ref, "100n", "LM74700"))], (ref, turn, bad)
        ms = page.evaluate("(() => { const t = performance.now(); for (let i = 0; i < 20; i++) sheetText(sheet); return (performance.now() - t) / 20; })()")
        print(f"Text layout {ms:.1f} ms", flush=True)
        assert not errors, errors
        browser.close()
finally:
    app.kill()
print("PASS schematic text", flush=True)
