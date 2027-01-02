"""Poll Playwright expressions without asking the app to run JavaScript eval."""

from time import monotonic


def state(page):
    """What the page is doing, to understand a test that got stuck."""
    return page.evaluate("""() => {
        const flag = (f) => { try { return f(); } catch (e) { return String(e); } };
        return JSON.stringify({
            model: flag(() => !!model), busy: flag(() => busy), recovering: flag(() => recovering),
            following: flag(() => following), hint: document.querySelector('#hint')?.textContent,
            log: document.querySelector('#events')?.innerText.slice(-600),
            // Requests without an answer are not in this list.
            requests: performance.getEntriesByType('resource').map((r) =>
                r.name.split('/').pop() + ' ' + Math.round(r.startTime) + '+' + Math.round(r.duration)).slice(0, 25),
        });
    }""")


# KiCad checks take several times longer while other tests run beside this one.
def until(page, expression, timeout=120000):
    deadline = monotonic() + timeout / 1000
    while not page.evaluate(expression):
        if monotonic() >= deadline:
            raise AssertionError(f"Timed out waiting for {expression}. {state(page)}")
        page.wait_for_timeout(80)
