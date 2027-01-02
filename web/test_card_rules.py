"""Run the card timing regressions in Chromium using the WASM fixture."""
from test_trilogy_rules import RUN, build, launch_browser, sync_playwright


if __name__ == "__main__":
    data = build("card_rules.rs")
    with sync_playwright() as pw:
        browser = launch_browser(pw)
        results = browser.new_page().evaluate(RUN, data)
        browser.close()
    print(results)
    assert len(results) == 10 and all(r["games"] and not r["error"] for r in results)
