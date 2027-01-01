"""Work is saved with its errors listed. Manufacturing waits until they are fixed.

Usage: python tests/save_errors.py [exe]"""

import os
import re
import tempfile
from pathlib import Path

from build_examples import Session, nm
from editor_wait import until
from playwright.sync_api import sync_playwright

lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", lab, flush=True)
SHEET = "Errors.kicad_sch"


def part(ref, lib, value, x, y, angle=0):
    return dict(lib="CircuitForge:" + lib, reference=ref, value=value, xy=[nm(x), nm(y)], angle=angle)


def refused(s, name, **args):
    try:
        s.tool(name, **args)
    except AssertionError as e:
        return str(e)
    raise SystemExit(name + " was not refused")


def commit(s, draft):
    return s.tool("cf_transaction", action="commit", transaction=draft["transaction"], digest=draft["digest"])


def summary(s):
    return s.tool("cf_inspect", query="summary")


s = Session(lab, "Errors")
file = lambda kind: (s.root / f"Errors.kicad_{kind}").read_text(encoding="utf8")
try:
    # Three parts without a single wire: ERC errors, and still saved.
    parts = [part("BT1", "Battery", "3V", 101.6, 101.6, 270), part("R1", "Resistor", "330", 139.7, 88.9), part("D1", "LED", "Red", 177.8, 101.6, 90)]
    draft = s.tool("cf_draft", revision=s.revision(), sheets=[dict(file=SHEET, symbols=parts)])
    v = draft["validation"]
    assert not v["allowed"] and v["can_save"] and draft["errors"] and "blocked_by" not in draft, draft
    saved = commit(s, draft)
    assert saved["in_place"] and saved["errors"] and "Do not call the board finished" in saved["next_step"], saved
    assert '"R1"' in file("sch") and saved["saved_state"]["erc_errors"] == 6, saved
    now = summary(s)
    assert now["saved_state"]["erc_errors"] == 6, now
    print("saved with ERC errors:", saved["next_step"], flush=True)

    # A file that is not part of the design does not make the list disappear.
    (s.root / "notes.txt").write_text("x")
    assert summary(s)["saved_state"]["erc_errors"] == 6

    # The next draft fixes them.
    links = [{"from": "BT1.1", "to": "R1.1"}, {"from": "R1.2", "to": "D1.2"}, {"from": "D1.1", "to": "BT1.2", "via": [[nm(177.8), nm(127)], [nm(101.6), nm(127)]]}]
    draft = s.tool("cf_draft", revision=s.revision(), sheets=[dict(file=SHEET, connect=links)])
    assert draft["validation"]["allowed"], draft
    assert commit(s, draft)["saved_state"]["erc_errors"] == 0

    # A placement with one wrong track: a short circuit and open connections.
    rev = s.revision()
    laid = s.tool("cf_layout", revision=rev)
    pads = {(f["ref"], p["number"]): p for f in laid["pads"]["footprints"] for p in f["pads"]}
    commit(s, s.tool("cf_draft", revision=rev, layout=laid["digest"]))
    a, b = pads["D1", "1"], pads["D1", "2"]
    wrong = dict(net=a["net"], layer="F.Cu", width_nm=300000, points=[a["xy_nm"], b["xy_nm"]])
    draft = s.tool("cf_draft", revision=s.revision(), routes=[wrong])
    assert not draft["validation"]["allowed"] and draft["errors"], draft
    saved = commit(s, draft)
    state = saved["saved_state"]
    assert state["drc_errors"] > 0 and state["unrouted"] == 3 and state["erc_errors"] == 0, state
    assert "(segment" in file("pcb")
    print("saved with DRC errors:", saved["next_step"], flush=True)
    before = sorted(p.name for p in lab.iterdir())
    why = refused(s, "cf_manufacture", revision=s.revision())
    assert "Manufacturing blocked by" in why and before == sorted(p.name for p in lab.iterdir()), why

    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=880))
        failed = []
        page.on("pageerror", lambda e: failed.append(str(e)))
        page.goto(s.url + "/#" + s.key)
        until(page, "typeof model !== 'undefined' && !!model && !busy && !following")
        assert re.fullmatch(r"Saved project with \d+ errors? and 3 open connections", page.inner_text("#state")), page.inner_text("#state")

        # The user's own save works the same way: a wire is missing.
        # The view is read only until 20 seconds after the last agent call.
        # Before the first answer about the agent its last call is not known yet.
        until(page, "feedAt && !busy && !following && !(lastEvent && fresh(lastEvent))")
        page.click("#schematic")
        page.evaluate("wire = sheet.wires[0]; symbol = null; inspect(); paint()")
        page.keyboard.press("Delete")
        until(page, "pendingCount() === 1")
        page.click("#issues")
        until(page, "!busy")
        assert "You can save and fix them later" in page.inner_text("#result"), page.inner_text("#result")
        assert page.is_enabled("#save")
        page.screenshot(path=lab / "check.png")
        page.click("#save")
        until(page, "!busy && !pendingCount()")
        assert "Saved with" in page.inner_text("#result") and "errors" in page.inner_text("#state")
        page.screenshot(path=lab / "saved.png")
        assert summary(s)["saved_state"]["erc_errors"] > 0
        assert not failed, failed
        browser.close()

    # Undo works for a save with errors too.
    tx = saved["transaction"] if "transaction" in saved else saved["receipt"]["transaction"]
    head = (s.root / ".circuitforge/head").read_text()
    assert head != tx
    ticket = s.tool("cf_transaction", action="status", transaction=head)["preview"]
    s.tool("cf_transaction", action="undo", transaction=head, digest=ticket["digest"])
    ticket = s.tool("cf_transaction", action="status", transaction=tx)["preview"]
    s.tool("cf_transaction", action="undo", transaction=tx, digest=ticket["digest"])
    assert "(segment" not in file("pcb")

    # Without errors the files are made.
    draft = s.tool("cf_draft", revision=s.revision(), autoroute=dict(passes=10, width_nm=300000))
    state = commit(s, draft)["saved_state"]
    assert state["drc_errors"] == state["unrouted"] == 0 and not state["erc_errors"], state
    made = s.tool("cf_manufacture", revision=s.revision())
    if made.get("needs_acceptance"):
        made = s.tool("cf_manufacture", revision=s.revision(), accept=made["needs_acceptance"])
    assert made["files"], made
    print("PASS saved with ERC and DRC errors, manufacturing refused, user save, undo, fixed and made", lab)
finally:
    s.close()
