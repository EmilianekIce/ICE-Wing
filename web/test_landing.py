"""Regression checks for the landing page and browser game routes, independent of API limits."""
import argparse
import json
import time
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright
from serve import Preview


def check(browser, server, site):
    releases = json.loads((site / "about/releases.json").read_text("utf-8"))
    # The release marked Latest can differ from the newest changelog entry.
    item = dict(releases[1])
    tag = item["tag_name"]
    repo = "https://github.com/EmilianekIce/ICE-Wing"
    files = ("ICE-Wing-windows-x86_64.exe", "ICE-Wing-linux-x86_64")
    item["assets"] = [dict(name=name, size=12000000) for name in files]
    errors = []
    page = browser.new_page(locale="pl-PL", reduced_motion="reduce",
                            viewport={"width": 1366, "height": 768})
    page.set_default_timeout(10000)
    page.on("pageerror", lambda e: errors.append(str(e)))
    api = "https://api.github.com/repos/EmilianekIce/ICE-Wing/**"
    page.route(api, lambda r: r.fulfill(json=item if r.request.url.endswith("/latest") else releases))
    page.goto(server.url)
    play = page.locator("header a[href='play/']:visible")
    expect(play).to_have_text("Play in browser")
    expect(play).to_be_in_viewport(ratio=1)
    expect(page.locator("#download a[href='play/']")).to_have_text("Play in browser")
    expect(page.locator(".platforms")).to_contain_text("WebGPU or WebGL 2")
    expect(page.locator("main")).not_to_contain_text("low graphics quality")
    expect(page.locator(".platforms")).not_to_contain_text("Not recommended")
    play.click()
    expect(page).to_have_url(server.url + "play/")
    expect(page.locator("#launch")).to_be_visible()
    expect(page.locator("#quality")).to_be_hidden()
    for mode in ("public", "private", "bot", "history", "tutorial"):
        expect(page.locator(f'button[data-section="{mode}"]')).to_be_in_viewport()
    expect(page.locator("#resume")).to_be_hidden()
    page.locator("#graphics").click()
    expect(page.locator("#quality")).to_be_visible()
    page.keyboard.press("Escape")
    expect(page.locator("#quality")).to_be_hidden()
    expect(page.locator("#play")).to_be_enabled()
    expect(page.locator("#key")).not_to_contain_text("low graphics quality")
    page.locator("footer a[href='../']").click()
    expect(page).to_have_url(server.url)
    expect(page.locator(".hero")).to_be_visible()
    expect(page.locator("html")).to_have_attribute("lang", "en")
    expect(page.locator("#language")).to_have_count(0)
    expect(page.locator("#motion")).to_be_hidden()
    expect(page.locator(".flight")).to_be_hidden()
    expect(page.locator(".release")).to_have_count(3)
    expect(page.locator("#release-status")).to_be_hidden()
    expect(page.locator(".release-tag").first).to_have_text(releases[0]["tag_name"])
    expect(page.locator("[data-version]").first).to_have_text(tag)
    for i, name in enumerate(files):
        link = page.locator("[data-download]").nth(i)
        expect(link).to_have_attribute("href", f"{repo}/releases/latest/download/{name}")
        expect(link.locator("[data-file-version]")).to_have_text(tag)
        expect(link.locator("[data-size]")).to_have_text("12 MB")

    # Return to a tab after a new upload. The download paths must stay current.
    item["tag_name"] = "v9.9.9"
    item["assets"][0]["size"] = 20000000
    return_to_tab = """() => {
        const now = Date.now();
        Date.now = () => now + 120000;
        document.dispatchEvent(new Event('visibilitychange'));
    }"""
    page.evaluate(return_to_tab)
    expect(page.locator("[data-file-version]")).to_have_text(["v9.9.9", "v9.9.9"])
    expect(page.locator("[data-size=windows]")).to_have_text("20 MB")
    for i, name in enumerate(files):
        expect(page.locator("[data-download]").nth(i)).to_have_attribute(
            "href", f"{repo}/releases/latest/download/{name}")

    item["assets"].pop()
    page.evaluate(return_to_tab)
    expect(page.locator("[data-download=linux]")).to_have_attribute("href", f"{repo}/releases/latest")
    expect(page.locator("[data-size=linux]")).to_be_empty()
    expect(page.locator("[data-download=windows]")).to_have_attribute(
        "href", f"{repo}/releases/latest/download/{files[0]}")
    page.locator("#next").click()
    expect(page.locator("#model")).to_have_text("TIE/ln Fighter")
    page.locator("#previous").click()
    expect(page.locator("#model")).to_have_text("T-65 X-wing")
    page.locator("#links a[href='#round']").click()
    steps = page.locator(".walkthrough article")
    expect(steps).to_have_count(4)
    for i, shot in enumerate(("plan-flight", "tabletop", "attack-targets", "combat-dice")):
        steps.nth(i).evaluate("step => step.scrollIntoView({block: 'center', behavior: 'instant'})")
        expect(page.locator(".gallery a.active")).to_have_attribute("href", f"about/assets/{shot}.jpg")
    page.locator(".shot[href='about/assets/combat-dice.jpg']").click()
    expect(page.locator("#viewer img")).to_be_visible()
    expect(page.locator("#viewer img")).to_have_attribute("src", server.url + "about/assets/combat-dice.jpg")
    page.keyboard.press("Escape")
    page.locator(".watch").first.click()
    expect(page.locator("#viewer img")).to_be_hidden()
    expect(page.locator("#viewer button")).to_be_in_viewport()
    page.wait_for_function("""() => {
        const video = document.querySelector('#viewer video');
        return video.currentTime > 0 && !video.muted && video.volume > 0 &&
               video.webkitAudioDecodedByteCount > 0;
    }""")
    page.locator("#viewer button").click()
    expect(page.locator("#viewer")).to_be_hidden()
    page.route(api, lambda r: r.fulfill(status=403))
    page.reload()
    expect(page.locator(".release")).to_have_count(3)
    expect(page.locator("#release-status")).to_be_visible()
    saved = next(release for release in releases if release.get("latest"))
    expect(page.locator("#download [data-version]")).to_have_text(f"Last checked {saved['tag_name']}")
    expect(page.locator("[data-file-version]")).to_have_text(["Latest", "Latest"])
    expect(page.locator("[data-size]")).to_have_text(["", ""])
    for i, name in enumerate(files):
        expect(page.locator("[data-download]").nth(i)).to_have_attribute(
            "href", f"{repo}/releases/latest/download/{name}")
    for width in (320, 390, 570, 571, 800, 1060, 1061, 1280, 1920):
        page.set_viewport_size({"width": width, "height": 800})
        if width <= 570:
            page.locator("#menu").click()
        expect(play).to_have_count(1)
        expect(play).to_be_in_viewport(ratio=1)
        if width <= 570:
            page.keyboard.press("Escape")
        expect(page.locator(".walkthrough article a.shot")).to_have_count(4 if width <= 1060 else 0)
        expect(page.locator(".gallery a.shot")).to_have_count(0 if width <= 1060 else 4)
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), width
    page.set_viewport_size({"width": 390, "height": 844})
    page.locator("#menu").click()
    page.keyboard.press("Tab")
    expect(page.locator("nav a").first).to_be_focused()
    page.locator("#links a[href='#download']").click()
    expect(page.locator("#links")).to_be_hidden()
    expect(page.locator("[data-download=windows]")).to_be_in_viewport()
    assert not errors, errors
    page.close()


def check_pages_subdirectory(browser, server):
    """A URL that escapes the project folder can still succeed at localhost /."""
    page = browser.new_page(reduced_motion="reduce")
    base = server.url + "ICE-Wing/"
    errors = []
    mats = []

    def serve_project(route):
        url = route.request.url
        if not url.startswith(base):
            errors.append(url)
            route.fulfill(status=404)
            return
        response = route.fetch(url=server.url + url.removeprefix(base))
        if not response.ok:
            errors.append(url)
        if "/media/mats/" in url and response.ok:
            mats.append(url)
        route.fulfill(response=response)

    page.route(server.url + "**", serve_project)
    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    page.goto(base + "play/")
    expect(page.locator("#launch")).to_be_visible()
    assert not errors and mats, (errors, mats)
    page.locator("footer a[href='../']").click()
    expect(page).to_have_url(base)
    expect(page.locator(".release")).to_have_count(3)
    assert not errors, errors
    page.close()


def check_redirects(browser, server):
    page = browser.new_page(reduced_motion="reduce")
    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    for source, target in (
        ("about/?lang=pl#download", "?lang=pl#download"),
        ("?renderer=webgl2", "play/?renderer=webgl2"),
        ("#observer", "play/#observer"),
    ):
        page.goto(server.url + source, wait_until="commit")
        expect(page).to_have_url(server.url + target)
        if target.startswith("play/"):
            expect(page.locator("canvas#icewing")).to_be_attached()
        else:
            expect(page.locator("#download h2")).to_be_in_viewport()
    page.close()


def check_touch(browser, server):
    page = browser.new_page(viewport={"width": 390, "height": 844}, is_mobile=True,
                            has_touch=True, reduced_motion="reduce", locale="pl-PL")
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    page.goto(server.url + "?lang=pl")
    expect(page.locator("#menu")).to_be_in_viewport(ratio=1)
    expect(page.locator("html")).to_have_attribute("lang", "en")
    expect(page.locator("#language")).to_have_count(0)
    cdp = page.context.new_cdp_session(page)
    start = time.time() - .6
    for event, x in [("touchStart", 322), ("touchMove", 204), ("touchMove", 85), ("touchEnd", None)]:
        points = [] if x is None else [dict(x=x, y=210)]
        cdp.send("Input.dispatchTouchEvent", {"type": event, "touchPoints": points, "timestamp": start})
        start += .2
    expect(page.locator("#model")).to_have_text("TIE/ln Fighter")
    page.locator("#menu").tap()
    page.locator("#links a[href='#round']").tap()
    expect(page.locator(".walkthrough article a.shot")).to_have_count(4)
    page.locator(".walkthrough article").last.locator(".shot[href='about/assets/combat-dice.jpg']").tap()
    expect(page.locator("#viewer img")).to_be_visible()
    page.locator("#viewer button").tap()
    page.locator("#copy-link").tap()
    expect(page.locator("#link-status")).to_have_text("Link copied.")
    assert page.evaluate("navigator.clipboard.readText()") == server.url + "#download"
    page.set_viewport_size({"width": 844, "height": 390})
    page.locator("#menu").tap()
    page.locator("#links a[href='#updates']").tap()
    expect(page.locator("#updates h2")).to_be_in_viewport()
    page.set_viewport_size({"width": 390, "height": 844})
    page.locator("#menu").tap()
    page.locator("#links a[href='play/']").tap()
    expect(page).to_have_url(server.url + "play/")
    expect(page.locator("#status")).to_contain_text("keyboard")
    page.close()


def check_motion(browser, server, width, height):
    page = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="no-preference",
                            is_mobile=width < 600, has_touch=width < 600)
    page.set_default_timeout(10000)
    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    page.goto(server.url + "about/?lang=pl#download")
    expect(page).to_have_url(server.url + "?lang=pl#download")
    expect(page.locator("#download h2")).to_be_in_viewport()
    page.goto(server.url)
    expect(page.locator(".release")).to_have_count(3)
    expect(page.locator("#motion")).to_be_visible()
    flight = page.locator(".flight")
    expect(flight).to_have_count(1)
    expect(flight).to_have_css("position", "fixed")
    expect(page.locator(".loop-end")).to_have_count(0)
    page.evaluate("document.fonts.ready")
    page.locator("#next").click()
    expect(flight.locator(".ship.active img")).to_have_attribute("src", "about/assets/fighter.webp")

    def scroll_to(fraction):
        # Allow the scroll handler and its animation frame to run before sampling.
        return flight.evaluate("""async (ship, fraction) => {
            const end = document.documentElement.scrollHeight - innerHeight;
            window.scrollTo({top: fraction * end, behavior: 'instant'});
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
            return ship.style.transform;
        }""", fraction)

    first, middle, last = (scroll_to(y) for y in (.2, .5, .8))
    assert all((first, middle, last)) and len({first, middle, last}) == 3
    scroll_to(1)
    expect(page.locator("footer")).to_be_in_viewport()
    expect(flight).to_be_in_viewport()
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert scroll_to(.5) == middle
    assert scroll_to(.2) == first
    page.locator("#motion").click()
    expect(page.locator("#motion")).to_have_attribute("aria-pressed", "false")
    expect(flight).to_have_css("display", "none")
    expect(page.locator(".fleet .ship.active img")).to_have_attribute("src", "about/assets/fighter.webp")
    scroll_to(1)
    expect(page.locator("footer")).to_be_in_viewport()
    page.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    args = cli.parse_args()
    with Preview(args.site, 0) as preview, sync_playwright() as pw:
        Thread(target=preview.serve_forever, daemon=True).start()
        chromium = pw.chromium.launch()
        try:
            check(chromium, preview, args.site)
            check_pages_subdirectory(chromium, preview)
            check_redirects(chromium, preview)
            check_touch(chromium, preview)
            check_motion(chromium, preview, 1366, 768)
            check_motion(chromium, preview, 390, 844)
        finally:
            chromium.close()
            preview.shutdown()
    print("Landing page checks passed")
