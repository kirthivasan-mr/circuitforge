"""Test folders in .lab. Import this first: folders a test makes with
tempfile.mkdtemp are deleted when it passes and kept when it fails.
CIRCUITFORGE_KEEP_LAB=1 keeps them all."""

import atexit
import os
import shutil
import stat
import sys
import tempfile

# Tests never ask GitHub for a newer release.
os.environ.setdefault("CIRCUITFORGE_UPDATES", "off")

_made = []
_make = tempfile.mkdtemp
_hook = sys.excepthook
_exit = sys.exit
_failed = False


def _mkdtemp(*args, **kwargs):
    path = _make(*args, **kwargs)
    _made.append(os.path.abspath(path))
    return path


def _fail(*args):
    global _failed
    _failed = True
    _hook(*args)


def _leave(code=0):
    global _failed
    _failed = _failed or bool(code)
    _exit(code)


def _again(remove, path, _error):
    """Windows marks some folders of a test profile read-only."""
    try:
        os.chmod(path, stat.S_IWRITE)
        remove(path)
    except OSError:
        pass


@atexit.register
def _clean():
    if _failed or os.environ.get("CIRCUITFORGE_KEEP_LAB") == "1":
        return
    for path in _made:
        # Python 3.12 renamed this option.
        option = "onexc" if sys.version_info >= (3, 12) else "onerror"
        shutil.rmtree(path, **{option: _again})


tempfile.mkdtemp = _mkdtemp
sys.excepthook = _fail
sys.exit = _leave
