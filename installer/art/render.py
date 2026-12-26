"""Draw the setup pictures at the sizes Inno Setup uses from 100% to 250% scaling.

Run after changing an SVG here: python installer/art/render.py (needs playwright and Chrome).
"""

from pathlib import Path

from playwright.sync_api import sync_playwright

here = Path(__file__).parent
sizes = {
    "side": [(202, 386), (269, 515), (336, 643), (403, 772), (534, 1022)],
    "mark": [(58, 58), (77, 77), (97, 97), (116, 116), (159, 159)],
    "ready": [(16, 202), (21, 265), (27, 341), (32, 404), (43, 543)],
}
with sync_playwright() as pw:
    page = pw.chromium.launch(channel="chrome").new_page()
    for name, all_sizes in sizes.items():
        svg = (here / f"{name}.svg").read_text(encoding="utf8")
        for w, h in all_sizes:
            page.set_viewport_size(dict(width=w, height=h))
            page.set_content(
                "<style>body{margin:0;background:none}svg{display:block;width:100vw;height:100vh}</style>"
                + svg.replace("<svg ", '<svg preserveAspectRatio="none" ', 1)
            )
            page.screenshot(path=here / f"{name}-{w}.png", omit_background=True)
