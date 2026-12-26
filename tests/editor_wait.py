"""Poll Playwright expressions without asking the app to run JavaScript eval."""

from time import monotonic


# KiCad checks take several times longer while other tests run beside this one.
def until(page, expression, timeout=120000):
    deadline = monotonic() + timeout / 1000
    while not page.evaluate(expression):
        if monotonic() >= deadline:
            raise AssertionError(f"Timed out waiting for {expression}")
        page.wait_for_timeout(80)
