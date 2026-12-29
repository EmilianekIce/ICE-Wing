"""Check ICE-Wing's editor in real desktop windows with the touch layout selected."""
import argparse
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright
from serve import Preview


def check(page, url):
    page.goto(url + "play/")
    page.locator("#play").wait_for()
    phone = page.evaluate("icewingPhone()")
    if not phone:
        page.click("#graphics")
        page.check("#touch")
        page.click("#graphics")
    assert page.evaluate("icewingTouch()") and page.evaluate("icewingPhone()") == phone
    size = page.locator("#icewing").bounding_box()
    page.evaluate("icewingEdit(17, 'old')")
    field = page.locator("#game-text")
    pad = page.locator("#keypad")
    pad.wait_for()
    assert field.evaluate("e => e.readOnly && e.inputMode === 'none'")
    assert page.locator("#icewing").bounding_box() == size
    assert page.locator("#editor").evaluate("e => e.scrollWidth <= e.clientWidth")

    def press(name):
        pad.get_by_role("button", name=name, exact=True).click()

    for label in ["Shift", "A", "b", "Space", "123", "3", "Backspace", "7", "#+=", "_"]:
        press(label)
    assert field.input_value() == "Ab 7_"
    page.click("[value=apply]")
    page.wait_for_function("() => !document.querySelector('#game-text').value")
    assert page.evaluate("icewingEdit(18)") is None
    assert page.evaluate("icewingEdit(17)") == "Ab 7_"
    assert page.evaluate("icewingEdit(17)") is None
    page.evaluate("icewingEdit(18, 'draft')")
    page.click("#key-system")
    assert pad.is_hidden() and field.is_editable()
    page.click("#key-system")
    assert pad.is_visible() and field.input_value() == "draft"
    page.click("[value=cancel]")
    page.wait_for_function("() => !document.querySelector('#game-text').value")
    assert page.evaluate("icewingEdit(18)") is None
    assert page.locator("#icewing").bounding_box() == size
    print("Keyboard OK", page.evaluate("[innerWidth, innerHeight]"))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/mobile-web"))
    cli.add_argument("--executable", type=Path, help="Local Chromium browser")
    args = cli.parse_args()
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            for width, height in [(420, 820), (860, 445)]:
                browser = pw.chromium.launch(headless=False, executable_path=args.executable,
                                             args=[f"--window-size={width},{height}"])
                try:
                    check(browser.new_page(no_viewport=True), server.url)
                finally:
                    browser.close()
        finally:
            server.shutdown()
