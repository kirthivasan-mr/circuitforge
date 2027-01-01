"""Tracks that climb in tiny steps become plain: by themselves when an agent sends
them, never when the user draws them, and for a saved board with the command.

Usage: python tests/straight_ui.py [exe]"""

import os
import re
import tempfile
from pathlib import Path

from build_examples import Session, nm
from editor_wait import until
from playwright.sync_api import expect, sync_playwright

lab = Path(tempfile.mkdtemp(dir=".lab")).resolve()
print("Test root", lab, flush=True)
SHEET = "Steps.kicad_sch"


def part(ref, lib, value, x, y, angle=0):
    return dict(lib="CircuitForge:" + lib, reference=ref, value=value, xy=[nm(x), nm(y)], angle=angle)


def commit(s, draft):
    return s.tool("cf_transaction", action="commit", transaction=draft["transaction"], digest=draft["digest"])


def steps(a, b):
    """From a to b on a 0.05 mm grid, turning at every step."""
    grid, p, out = 50000, list(a), [list(a)]
    while any(abs(b[i] - p[i]) >= grid for i in (0, 1)):
        gap = [b[i] - p[i] for i in (0, 1)]
        far = 0 if abs(gap[0]) >= abs(gap[1]) else 1
        for both in (False, True):
            for i in (0, 1):
                if (i == far or both) and abs(b[i] - p[i]) >= grid:
                    p[i] += grid if b[i] > p[i] else -grid
            if out[-1] != p:
                out.append(list(p))
    return out if out[-1] == list(b) else out + [list(b)]


s = Session(lab, "Steps")
board = s.root / "Steps.kicad_pcb"
count = lambda: board.read_text(encoding="utf8").count("(segment")
try:
    parts = [part("BT1", "Battery", "3V", 101.6, 101.6, 270), part("R1", "Resistor", "330", 139.7, 88.9), part("D1", "LED", "Red", 177.8, 101.6, 90)]
    links = [{"from": "BT1.1", "to": "R1.1"}, {"from": "R1.2", "to": "D1.2"}, {"from": "D1.1", "to": "BT1.2", "via": [[nm(177.8), nm(127)], [nm(101.6), nm(127)]]}]
    commit(s, s.tool("cf_draft", revision=s.revision(), sheets=[dict(file=SHEET, symbols=parts, connect=links)]))
    rev = s.revision()
    # Two parts at different heights, so that the way between them is no single line.
    places = [dict(reference=r, x_nm=nm(x), y_nm=nm(y), rotation=0) for r, x, y in [("BT1", 90, 90), ("R1", 105, 75), ("D1", 125, 83)]]
    laid = s.tool("cf_layout", revision=rev, placements=places)
    commit(s, s.tool("cf_draft", revision=rev, layout=laid["digest"], placements=places))
    pads = {(f["ref"], p["number"]): p for f in laid["pads"]["footprints"] for p in f["pads"]}
    a, b = pads["R1", "2"], pads["D1", "2"]
    assert a["net"] == b["net"]
    points = steps(a["xy_nm"], b["xy_nm"])
    assert len(points) > 200, len(points)
    route = dict(net=a["net"], layer="F.Cu", width_nm=200000, points=points[:256])
    rest = dict(route, points=points[255:])
    routes = [route] + ([rest] if len(rest["points"]) > 1 else [])

    # An agent's steps are made plain. The ends stay.
    draft = s.tool("cf_draft", revision=s.revision(), routes=routes)
    done = draft["validation"]["straightened"]
    assert done["pieces_before"] > 200 and done["pieces_after"] <= 6 and not done["left"], done
    assert draft["validation"]["unrouted"] == 2, draft["validation"]
    # A correction of the draft does the same again.
    again = s.tool("cf_draft", revision=s.revision(), amend=dict(transaction=draft["transaction"]), routes=[])
    assert again["validation"]["straightened"] == done, again["validation"]["straightened"]
    s.tool("cf_transaction", action="abort", transaction=again["transaction"])
    print("PASS agent tracks", done, flush=True)

    # Asked for, the steps stay, and the review says so.
    draft = s.tool("cf_draft", revision=s.revision(), routes=routes, straighten=False)
    assert "straightened" not in draft["validation"]
    notes = [n for n in draft["validation"]["advisories"] if n["kind"] == "stepped_track"]
    assert len(notes) == 1 and "tiny steps" in notes[0]["message"], notes
    commit(s, draft)
    saved = count()
    assert saved > 200, saved

    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=880))
        failed = []
        page.on("pageerror", lambda e: failed.append(str(e)))
        page.goto(s.url + "/#" + s.key)
        until(page, "typeof model !== 'undefined' && !!model && !busy")
        until(page, "feedAt && !busy && !following && !(lastEvent && fresh(lastEvent))")
        # What the user draws is not changed.
        kept = page.evaluate("""async (routes) => {
            const r = await api('draft', {draft: {...makeDraft(), routes}});
            await api('transaction', {transaction: r.transaction, action: 'abort'});
            return r.validation.straightened ?? null;
        }""", [dict(net=pads["D1", "1"]["net"], layer="B.Cu", width_nm=200000, points=steps([nm(90), nm(100)], [nm(95), nm(102)]))])
        assert kept is None, kept

        before = board.read_bytes()
        page.keyboard.press("Control+Shift+P")
        page.keyboard.type("jagged")
        page.keyboard.press("Enter")
        until(page, "!busy && !!preview?.validation?.straightened")
        assert board.read_bytes() == before, "nothing is saved before the click"
        assert page.evaluate("scene.tracks.length") <= 6
        page.click("#issues")
        expect(page.locator("#events")).to_contain_text("Straightened tracks")
        page.screenshot(path=lab / "straight.png")
        page.click("#save")
        until(page, "!busy && !preview?.transaction")
        assert count() <= 6, count()
        # Nothing is left to do.
        why = page.evaluate("api('draft', {draft: {...makeDraft(), straighten: true}}).then(() => '', e => e.message)")
        assert "no stepped tracks" in why, why
        assert not failed, failed
        browser.close()
    print("PASS command: preview, save", saved, "to", count(), "pieces")
finally:
    s.close() if hasattr(s, "close") else None
