"""Launch-page mode selection, reduced motion and local Continue hints, without WebAssembly."""
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

from playwright.sync_api import expect, sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_observer import fixture


def check(browser, url):
    page = browser.new_page(viewport={"width": 1280, "height": 720})
    page.set_default_timeout(10000)
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.goto(url + "?section=resume#private")
    expect(page.locator("#resume")).to_be_hidden()
    idle = page.locator("#play")
    expect(idle).to_be_visible()
    width = idle.bounding_box()["width"]
    idle.hover()
    page.wait_for_function("w => document.querySelector('#play').offsetWidth > w * 1.15", arg=width)
    for section in ("public", "private", "bot", "history", "settings"):
        if section == "settings":
            page.locator("#graphics").click()
        button = page.locator(f'button[data-section="{section}"]')
        button.click()
        expect(page.locator("#launch")).to_be_hidden()
        assert page.evaluate("icewingLaunchSection()") == section
        assert page.evaluate("icewingMode()") == "play"
        page.reload()
    page.emulate_media(reduced_motion="reduce")
    page.mouse.move(2, 2)
    expect(idle).to_have_css("transition-duration", "0s")
    idle.hover()
    assert abs(idle.bounding_box()["width"] - width) < 1

    # Synthetic saves exercise the hint only. The client must still check the real log.
    def mark(name, state):
        page.evaluate("""([name, state]) => {
            const path = "profile/saves/" + name + ".icesave";
            localStorage.setItem("icewing:v1:" + path, "1:AA==");
            icewingMarkResume(path, state);
        }""", [name, state])

    mark("guest-v27-123", True)
    mark("host-lobby", False)
    page.reload()
    expect(page.locator("#resume")).to_be_hidden()
    mark("host-a", True)
    mark("host-b", True)
    mark("host-b", False)
    page.reload()
    page.locator("#resume").click()
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingLaunchSection()") == "resume"
    mark("host-a", False)
    page.reload()
    expect(page.locator("#resume")).to_be_hidden()
    page.keyboard.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingLaunchSection()") == ""
    assert not errors, errors[:2]
    page.close()


if __name__ == "__main__":
    StaticSite.log_message = lambda *args: None
    with TemporaryDirectory() as work, sync_playwright() as pw:
        fixture(Path(work))
        with Preview(work, 0) as server:
            Thread(target=server.serve_forever, daemon=True).start()
            browser = launch_browser(pw)
            try:
                check(browser, server.url + "play/")
            finally:
                browser.close()
                server.shutdown()
    print("Play menu checks passed")
