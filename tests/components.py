"""Fast rejection and capacitor editing checks without a KiCad export."""

import private  # noqa: F401
import os
import subprocess

from editor_wait import until
from playwright.sync_api import expect, sync_playwright

from agent_client import board, exe, nm, original, server, tool


def check_invalid():
    revision = tool("cf_inspect", query="library")["revision"]
    symbols = [
        dict(lib="CircuitForge:" + part, reference=ref, xy=nm(x, 76.2), angle=0, **data)
        for part, ref, x, data in [
            ("Resistor", "R1", 76.2, dict(value="10uF")),
            ("Capacitor", "C1", 101.6, dict(value_si=100, unit="nF")),
            ("Inductor", "L1", 127, dict(value="1mH", properties={"Current": "5V"})),
        ]
    ]
    error = tool(
        "cf_draft",
        revision=revision,
        sheets=[dict(file=board.with_suffix(".kicad_sch").name, symbols=symbols)],
    )["error"]
    assert all(
        token in error for token in ("R1", "4k7", "C1", "100nF", "L1", "Current")
    )


def check_editor(url):
    with sync_playwright() as pw:
        browser = pw.chromium.launch(channel=os.getenv("BROWSER_CHANNEL", "chrome"))
        page = browser.new_page(viewport=dict(width=1440, height=900))
        page.goto(url)
        page.click("#schematic")
        for x, value in [(76.2, "0.1uF"), (101.6, "1e-7F")]:
            page.click("#library")
            page.fill("#lookupPart", "capacitor")
            page.click("#detail button")
            pt = page.evaluate(
                """x => {
                  const r = canvas.getBoundingClientRect();
                  return [X+x*S+r.x,Y+76.2*S+r.y];
                }""",
                x,
            )
            page.mouse.click(*pt)
            page.fill("#value", value)
            expect(page.locator("#componentPreview")).to_contain_text("100n =")
            if not page.locator("#componentDetails").evaluate("e => e.open"):
                page.click("#componentDetails summary")
            page.fill("[name=Voltage]", "16V")
            page.fill("[name=Dielectric]", "x7r")
            page.fill("[name=MPN]", "TEST-CAP")
            page.click("#editValue button")
            until(
                page, "symbol.value==='100n' && symbol.properties?.Dielectric==='X7R'"
            )
        page.click("#library")
        page.click("#showBom")
        expect(page.locator("#bomRows tr")).to_have_count(1)
        expect(page.locator("#bomRows td").first).to_have_text("2")
        expect(page.locator("#bomRows")).to_contain_text("TEST-CAP")
        browser.close()


try:
    check_invalid()
    gui = subprocess.Popen([exe, "--serve", board], stdout=subprocess.PIPE, text=True)
    try:
        check_editor(gui.stdout.readline().strip())
    finally:
        gui.terminate()
        gui.wait(timeout=10)
    assert original == (
        board.with_suffix(".kicad_sch").read_bytes(),
        board.read_bytes(),
    )
    print(
        "PASS per-symbol rejection, capacitor normalization, properties and BOM grouping"
    )
finally:
    server.stdin.close()
    server.wait(timeout=10)
