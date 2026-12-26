"""Import a downloaded part with the button, place it, and check it with KiCad.
An unsaved edit survives the import. Files that do not match, and names that are
taken, are refused and leave the project as it was.

Usage: python tests/import_part.py [exe]"""

import private  # noqa: F401
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

exe = Path(sys.argv[1] if len(sys.argv) > 1 else "target/release/circuitforge.exe").resolve()
root = Path(tempfile.mkdtemp(dir=".lab")).resolve()
board = shutil.copytree("samples/Blank", root / "Blank") / "Blank.kicad_pcb"
print("Test root", root, flush=True)
FONT = "(effects (font (size 1.27 1.27)))"


# As part sites deliver them: a KiCad 6 symbol and a KiCad 5 footprint without courtyard.
def symbol(name):
    fields = "".join(
        f'(property "{k}" "{v}" (id {i}) (at 0 {5 - i} 0) {FONT})'
        for i, (k, v) in enumerate([("Reference", "U"), ("Value", name), ("Footprint", "old:thing"), ("Datasheet", "")])
    )
    pins = "".join(
        f'(pin passive line (at {x} 0 {a}) (length 2.54) (name "{t}" {FONT}) (number "{n}" {FONT}))'
        for n, t, x, a in [("1", "IN", -7.62, 0), ("2", "OUT", 7.62, 180)]
    )
    return f'(symbol "{name}" (in_bom yes) (on_board yes) {fields} (symbol "{name}_1_1" {pins}))'


def module(second):
    text = "".join(
        f"(fp_text {k} {v} (at 0 {y}) (layer {l}) (effects (font (size 1 1) (thickness 0.15))))"
        for k, v, y, l in [("reference", "REF**", -2, "F.SilkS"), ("value", "X", 2, "F.Fab")]
    )
    pads = "".join(f"(pad {n} smd rect (at {x} 0) (size 0.8 1) (layers F.Cu F.Paste F.Mask))" for n, x in [(1, -1), (second, 1)])
    return f"(module OTHER (layer F.Cu) (tedit 5A02) {text} {pads})"


files = root / "Downloads"
files.mkdir()
(files / "parts.kicad_sym").write_text(
    f'(kicad_symbol_lib (version 20211014) (generator site) {symbol("FIRST")} {symbol("LDO33")})', encoding="utf8"
)
(files / "SOT 2.kicad_mod").write_text(module(2), encoding="utf8")
(files / "wrong.kicad_mod").write_text(module(7), encoding="utf8")
(files / "body.step").write_text("ISO-10303-21;", encoding="utf8")
(files / "part.olb").write_text("other program", encoding="utf8")
design = {p.name: p.read_bytes() for p in board.parent.glob("Blank.kicad_*")}


def listing():
    return sorted(p.name for p in board.parent.iterdir() if p.name != ".circuitforge")


server = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
try:
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        errors = []
        page.on("pageerror", lambda e: (errors.append(str(e)), print(e, flush=True)))
        page.goto(server.stdout.readline().strip())
        until(page, "() => typeof model !== 'undefined' && model && model.path && !busy && !recovering")
        page.click("#schematic")

        def click(x, y):
            page.mouse.click(*page.evaluate(
                "([x,y])=>{const r=canvas.getBoundingClientRect();return [X+x*S+r.x,Y+y*S+r.y]}", [x, y]))

        def fill(kind, name):
            page.fill("#import-" + kind, str(files / name))
            page.press("#import-" + kind, "Tab")

        # An unsaved part is on the sheet before the import.
        page.click("#library")
        page.click("#detail button.primary")
        click(101.6, 76.2)
        assert page.evaluate("pendingCount()") == 1
        revision = page.evaluate("model.revision")

        page.click("#library")
        page.click("#importPart")
        report = page.locator("#importReport")
        fill("footprint", "wrong.kicad_mod")
        fill("symbol", "part.olb")
        expect(report).to_contain_text("Symbol Editor")
        fill("symbol", "parts.kicad_sym")
        expect(report).to_contain_text("no pad for pin 2", timeout=30000)
        expect(report).to_contain_text("no pin for pad 7")
        assert page.is_disabled("#importGo")
        before = listing()
        fill("footprint", "SOT 2.kicad_mod")
        fill("model", "body.step")
        expect(report).to_contain_text("All 2 pins have a pad", timeout=30000)
        page.select_option("#importPick", "LDO33")
        expect(page.locator("#importName")).to_have_value("LDO33", timeout=30000)
        expect(report).to_contain_text("courtyard")
        assert listing() == before, "the preview writes nothing"
        page.screenshot(path=root / "import.png")
        page.click("#importGo")
        expect(page.locator("#importDlg")).to_be_hidden(timeout=30000)
        assert listing() == sorted(before + ["LDO33.kicad_sym", "LDO33.pretty", "LDO33.3dshapes"])
        assert design == {p.name: p.read_bytes() for p in board.parent.glob("Blank.kicad_*")}
        text = (board.parent / "LDO33.pretty/SOT_2.kicad_mod").read_text(encoding="utf8")
        assert "${KIPRJMOD}/LDO33.3dshapes/body.step" in text, text[-500:]
        assert "FIRST" not in (board.parent / "LDO33.kicad_sym").read_text(encoding="utf8")

        # The editor took the new revision over and kept the unsaved part.
        until(page, "() => model.revision !== '" + revision + "'", timeout=15000)
        assert page.evaluate("pendingCount()") == 1

        # The Project tab offers it. It is placed with its own footprint and passes the checks.
        expect(page.locator("#detail small").first).to_have_text("LDO33:LDO33", timeout=30000)
        assert "active" in page.get_attribute("#used", "class")
        page.click("#detail button.primary")
        click(127, 76.2)
        assert page.evaluate("[symbol.lib, symbol.ref, symbol.footprint]") == ["LDO33:LDO33", "U1", "LDO33:SOT_2"]
        draft = page.evaluate("""async () => {
            const d = makeDraft(), pins = symbol.ref;
            d.sheets[0].symbols = d.sheets[0].symbols.filter(s => s.lib === 'LDO33:LDO33');
            d.sheets[0].no_connect = [pins + '.1', pins + '.2'];
            return api('draft', {draft: d});
        }""")
        assert draft["validation"]["allowed"], draft["validation"]
        saved = page.evaluate("t => api('transaction', {transaction: t.transaction, digest: t.digest, action: 'commit'})", draft)
        assert saved["in_place"], saved
        # The footprint reaches the PCB, courtyard included.
        laid = page.evaluate("async () => api('layout', {revision: (await api('disk')).revision})")
        assert [f["library"] for f in laid["footprints"]] == ["LDO33:SOT_2"], laid["footprints"]

        # The same name again: refused in plain words, and nothing changes.
        now = {p: p.read_bytes() for p in board.parent.rglob("*") if p.is_file() and ".circuitforge" not in p.parts}
        again = page.evaluate("v => api('import_part', v).then(() => '', e => e.message)",
            dict(symbol=str(files / "parts.kicad_sym"), footprint=str(files / "SOT 2.kicad_mod"), pick="LDO33", write=True))
        assert "already has a library called LDO33" in again, again
        assert now == {p: p.read_bytes() for p in board.parent.rglob("*") if p.is_file() and ".circuitforge" not in p.parts}
        assert not errors, errors
        browser.close()
    print("PASS import: preview, old formats, mismatch, overwrite refused, placed from Project tab, draft and layout checked, unsaved edit kept")
finally:
    server.kill()
