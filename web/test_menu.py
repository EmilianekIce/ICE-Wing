"""Launch-page mode selection, reduced motion and local Continue hints, without WebAssembly."""
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

from playwright.sync_api import expect, sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_observer import fixture


def check_home(browser, root):
    page = browser.new_page()
    for width, height in [(320, 640), (521, 375), (768, 1024), (1280, 720)]:
        page.set_viewport_size(dict(width=width, height=height))
        page.goto(root + "play/?renderer=webgl2")
        expect(page.locator("#play")).to_be_visible()
        home = page.get_by_role("link", name="Back to home")
        expect(home).to_be_in_viewport(ratio=1)
        expect(page.locator("#graphics")).to_be_in_viewport(ratio=1)
        home.click()
        expect(page).to_have_url(root)
    page.close()


def check_preparation(browser, url):
    play = url + "?renderer=webgl2"
    page = browser.new_page()
    errors, downloads = [], []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("request", lambda r: downloads.append(r.url.split("/")[-1]) if r.url.endswith(".bin") else None)
    page.goto(play)
    page.wait_for_function("window.prepared === 1")
    expect(page.locator("#play")).to_be_visible()
    assert page.evaluate("!window.starts && localStorage.length === 0")
    page.locator("#graphics").click()
    page.locator("#touch").check()
    page.locator("#quality").select_option("medium")
    page.locator('[data-section="bot"]').click()
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("[prepared, starts, icewingTouch(), icewingLaunchQuality(), icewingLaunchSection()]") == [
        1, 1, True, "medium", "bot"]
    assert sorted(downloads) == ["data.bin", "webgl.bin"]

    # A click during a slow transfer keeps the existing progress. Repeated
    # keys must not launch two games.
    downloads.clear()
    pending = []
    page.route("**/data.bin", lambda route: pending.append(route), times=1)
    with page.expect_request("**/data.bin"):
        page.goto(play)
    page.keyboard.press("Enter")
    page.keyboard.press("Enter")
    page.wait_for_function("document.querySelector('#progress').value > 0")
    assert not page.evaluate("window.starts")
    pending.pop().continue_()
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("[prepared, starts]") == [1, 1]
    assert sorted(downloads) == ["data.bin", "webgl.bin"]

    # A failed speculative download must leave a usable menu. The explicit
    # launch retries the failed data, with no global unhandled rejection.
    downloads.clear()
    page.route("**/data.bin", lambda route: route.fulfill(status=503), times=1)
    page.goto(play, wait_until="networkidle")
    expect(page.locator("#play")).to_be_visible()
    expect(page.locator("#retry")).to_be_hidden()
    page.keyboard.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert downloads.count("data.bin") == 2, downloads
    assert page.evaluate("[prepared, starts]") == [1, 1]

    downloads.clear()
    page.add_init_script('Object.defineProperty(navigator, "connection", {value: {saveData: true}})')
    page.goto(play, wait_until="networkidle")
    assert not downloads
    page.keyboard.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert sorted(downloads) == ["data.bin", "webgl.bin"]
    assert not errors, errors[:2]
    page.close()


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
    for section in ("public", "private", "bot", "campaign", "blitzwing", "tutorial", "history", "settings"):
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

    # Practice from an existing table has its own window, without the
    # player's launch choice, observer connection or access to resume hints.
    with page.expect_popup() as popup:
        assert page.evaluate("icewingOpenPractice()")
    child = popup.value
    expect(child.locator("#launch")).to_be_hidden()
    assert child.evaluate("icewingMode()") == "practice"
    assert child.evaluate("icewingLaunchSection()") == ""
    assert not child.evaluate("icewingOpenPractice()")
    assert not child.evaluate("icewingWatch('live', false)")
    child.evaluate("icewingMarkResume('profile/saves/host-a.icesave', false)")
    assert page.evaluate("icewingOpenPractice()")
    assert len(page.context.pages) == 2
    with child.expect_event("close"):
        child.evaluate("icewingClosePractice()")
    assert page.evaluate("icewingMode()") == "play"
    assert page.evaluate("icewingLaunchSection()") == "resume"
    assert not page.evaluate("() => { window.open = () => null; return icewingOpenPractice(); }")
    page.reload()
    expect(page.locator("#resume")).to_be_visible()
    mark("host-a", False)
    page.reload()
    expect(page.locator("#resume")).to_be_hidden()
    page.keyboard.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingLaunchSection()") == ""
    page.set_viewport_size({"width": 320, "height": 640})
    page.reload()
    campaign = page.get_by_role("button", name="Campaign Solo or online 1v1")
    expect(campaign).to_be_in_viewport(ratio=1)
    expect(page.locator(".modes button")).to_have_count(5)
    expect(page.locator('[data-section="blitzwing"]')).to_be_in_viewport(ratio=1)
    page.wait_for_function("() => icewingMenuImage(9, 2, 2)?.length === 16")
    page.wait_for_function("() => icewingMenuImage(3, 1, 1)?.length === 4")
    covers = """() => performance.getEntriesByType('resource')
        .map(e => e.name.split('/').pop().split('-')[0])
        .filter(prefix => ['coruscant', 'endor'].includes(prefix))"""
    assert not page.evaluate(covers), "Extra mission covers should load only after opening Campaign"
    campaign.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingLaunchSection()") == "campaign"
    # Stand in for the Rust gallery in this launcher-only test.
    page.wait_for_function("() => [3, 4, 5].every(i => icewingMenuImage(i, 2, 2)?.length === 16)")
    assert sorted(page.evaluate(covers)) == ["coruscant", "endor"]
    # The fixture has no optional episode art. Never request a missing pack URL.
    assert page.evaluate("() => [6, 7, 8].every(i => icewingMenuImage(i, 2, 2) === undefined)")
    page.reload()
    tutorial = page.get_by_role("button", name="Tutorial")
    expect(tutorial).to_be_in_viewport(ratio=1)
    tutorial.press("Enter")
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingLaunchSection()") == "tutorial"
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
                check_home(browser, server.url)
                check_preparation(browser, server.url + "play/")
                check(browser, server.url + "play/")
            finally:
                browser.close()
                server.shutdown()
    print("Play menu checks passed")
