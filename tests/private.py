"""Import before starting a workspace. Opening a project publishes it as the active
one, so give tests their own LOCALAPPDATA or a running MCP server would follow them."""

import lab  # noqa: F401
import os
import tempfile
from pathlib import Path

_home = os.environ.get("LOCALAPPDATA")
if _home:
    # KiCad is normally found through the real LOCALAPPDATA.
    _cli = Path(_home) / "Programs/KiCad/10.0/bin/kicad-cli.exe"
    if _cli.is_file():
        os.environ.setdefault("CIRCUITFORGE_KICAD", str(_cli))
    os.environ["LOCALAPPDATA"] = str(Path(tempfile.mkdtemp(dir=".lab")).resolve())
