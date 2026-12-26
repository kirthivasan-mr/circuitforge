"""Test folders in .lab. Import this first: folders a test makes with
tempfile.mkdtemp are deleted when it passes and kept when it fails.
CIRCUITFORGE_KEEP_LAB=1 keeps them all."""

import atexit
import os
import shutil
import sys
import tempfile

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


@atexit.register
def _clean():
    if _failed or os.environ.get("CIRCUITFORGE_KEEP_LAB") == "1":
        return
    for path in _made:
        shutil.rmtree(path, ignore_errors=True)


tempfile.mkdtemp = _mkdtemp
sys.excepthook = _fail
sys.exit = _leave
