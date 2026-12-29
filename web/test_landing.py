"""Regression checks for the landing page and browser game routes, independent of API limits."""
import argparse
import json
from pathlib import Path
from threading import Thread

from playwright.sync_api import expect, sync_playwright
from serve import Preview


def check_donate(page, selector):
    link = page.locator(f'{selector} a[href="https://ko-fi.com/emilianice"]')
    expect(link).to_have_text("Donate")
    expect(link).to_have_attribute("target", "_blank")
    assert {"noopener", "noreferrer"} <= set(link.get_attribute("rel").split())
    link.scroll_into_view_if_needed()
    # A scrolled mobile menu may clip a fraction of a CSS pixel.
    expect(link).to_be_in_viewport(ratio=.98)
    link.click(trial=True)


def check_hero(page):
    expect(page.locator("header a[href='play/']")).to_have_count(0)
    expect(page.locator(".hero .scene")).to_be_in_viewport()
    expect(page.locator(".hero button")).to_have_count(0)
    page.wait_for_function("""() => [...document.querySelectorAll('.scene img')]
        .every(image => image.complete && image.naturalWidth > 0)""")
    actions = page.locator(".hero .actions :is(a, button)")
    expect(actions).to_have_text(["Download", "Play in browser"])
    for i, href in enumerate(("#download", "play/")):
        expect(actions.nth(i)).to_have_attribute("href", href)
        expect(actions.nth(i)).to_be_in_viewport(ratio=1)


def check_scene_motion(page, running):
    expect(page.locator("header #motion")).to_have_attribute("aria-pressed", str(running).lower())
    expect(page.locator("html.still")).to_have_count(0 if running else 1)
    page.wait_for_function("""running => document.querySelector('.hero .scene')
        .getAnimations({subtree: true}).some(a => a.playState === 'running') === running""", arg=running)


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
    android = page.locator("[data-download=android]")
    expect(android).to_have_attribute("href", f"{repo}/releases/latest")
    expect(android.locator("[data-file-version]")).to_have_text("View release ↗")
    check_donate(page, "header #links")
    check_hero(page)
    expect(page.locator("#download a[href='play/']")).to_have_text("Play in browser")
    expect(page.locator(".platforms")).to_contain_text("WebGPU or WebGL 2")
    expect(page.locator("main")).not_to_contain_text("low graphics quality")
    expect(page.locator(".platforms")).not_to_contain_text("Not recommended")
    page.locator(".hero .actions a[href='play/']").click()
    expect(page).to_have_url(server.url + "play/")
    check_donate(page, "#launch footer")
    expect(page.locator("#launch")).to_be_visible()
    expect(page.locator("#quality")).to_be_hidden()
    for mode in ("public", "private", "bot", "history", "tutorial"):
        expect(page.locator(f'button[data-section="{mode}"]')).to_be_in_viewport()
    expect(page.locator("#resume")).to_be_hidden()
    page.locator("#graphics").click()
    expect(page.locator("#quality")).to_be_visible()
    page.locator("#touch").check()
    assert page.evaluate("icewingTouch() && !icewingPhone()")
    expect(page.locator("#play")).to_have_css("animation-name", "none")
    expect(page.locator("#play")).to_have_css("transition-duration", "0s")
    page.locator("#touch").uncheck()
    assert page.evaluate("!icewingTouch() && !icewingPhone()")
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
    check_scene_motion(page, False)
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
    apk = "ICE-Wing-9.9.9-android.apk"
    item["assets"].append(dict(name=apk, size=530000000))
    return_to_tab = """() => {
        const now = Date.now();
        Date.now = () => now + 120000;
        document.dispatchEvent(new Event('visibilitychange'));
    }"""
    page.evaluate(return_to_tab)
    expect(page.locator("[data-file-version]")).to_have_text(["v9.9.9"] * 3)
    expect(android).to_have_attribute("href", f"{repo}/releases/download/v9.9.9/{apk}")
    expect(android.locator("[data-size]")).to_have_text("530 MB")
    expect(page.locator("[data-size=windows]")).to_have_text("20 MB")
    for i, name in enumerate(files):
        expect(page.locator("[data-download]").nth(i)).to_have_attribute(
            "href", f"{repo}/releases/latest/download/{name}")

    item["assets"].pop(1)
    page.evaluate(return_to_tab)
    expect(page.locator("[data-download=linux]")).to_have_attribute("href", f"{repo}/releases/latest")
    expect(page.locator("[data-size=linux]")).to_be_empty()
    expect(page.locator("[data-download=windows]")).to_have_attribute(
        "href", f"{repo}/releases/latest/download/{files[0]}")
    expect(android).to_have_attribute("href", f"{repo}/releases/download/v9.9.9/{apk}")
    page.locator(".hero .actions a[href='#download']").click()
    expect(page.locator("#download h2")).to_be_in_viewport()

    for mode in ("solo", "online", "spectate"):
        page.locator(f".mode[href='#{mode}']").click()
        expect(page.locator(f"#{mode} h2")).to_be_in_viewport()
        expect(page.locator(f"#{mode} .shot img")).to_be_in_viewport()
        if mode == "solo":
            expect(page.locator("#solo")).to_contain_text("five rounds")
            for name in ("Cadet", "Pilot", "Ace", "Expert", "Master"):
                choice = page.locator(".levels").get_by_role("button", name=name, exact=True)
                choice.click()
                expect(choice).to_have_attribute("aria-pressed", "true")
                expect(page.locator("#strategy")).to_contain_text(name)
        if mode == "online":
            expect(page.locator("#online")).to_contain_text("30 seconds")
        picture = page.locator(f"#{mode} .shot")
        picture.click()
        expect(page.locator("#viewer img")).to_be_visible()
        expect(page.locator("#viewer img")).to_have_attribute("src", server.url + picture.get_attribute("href"))
        page.keyboard.press("Escape")
        expect(picture).to_be_focused()

    for view in ("zoom", "cleanzoom", "overview"):
        page.locator(f"[data-frame={view}]").click()
        expect(page.locator(".camera-preview .shot")).to_have_attribute("href", f"about/assets/watch-{view}.webp")
        page.wait_for_function("document.querySelector('.camera-preview img').naturalWidth > 0")

    page.locator("#links a[href='#round']").click()
    steps = page.locator(".steps button")
    expect(steps).to_have_count(5)
    for i, shot in enumerate(("plan-flight.jpg", "tabletop.jpg", "attack-targets.jpg", "combat-dice.jpg",
                              "dice-luck.webp")):
        steps.nth(i).click()
        expect(steps.nth(i).locator("span")).to_be_visible()
        expect(page.locator(".walkthrough .shot")).to_have_attribute("href", f"about/assets/{shot}")
    steps.nth(3).click()
    page.locator(".shot[href='about/assets/combat-dice.jpg']").click()
    expect(page.locator("#viewer img")).to_be_visible()
    expect(page.locator("#viewer img")).to_have_attribute("src", server.url + "about/assets/combat-dice.jpg")
    page.keyboard.press("Escape")
    expect(page.locator(".watch")).to_have_count(1)
    page.locator("#round .watch").click()
    expect(page.locator("#viewer img")).to_be_hidden()
    expect(page.locator("#viewer button")).to_be_in_viewport()
    page.wait_for_function("""() => {
        const video = document.querySelector('#viewer video');
        return video.currentTime > 0 && !video.muted && video.volume > 0 &&
               video.webkitAudioDecodedByteCount > 0;
    }""")
    page.locator("#viewer button").click()
    expect(page.locator("#viewer")).to_be_hidden()
    page.wait_for_function("document.querySelector('video').paused")
    page.route(api, lambda r: r.fulfill(status=403))
    page.reload()
    expect(page.locator(".release")).to_have_count(3)
    expect(page.locator("#release-status")).to_be_visible()
    saved = next(release for release in releases if release.get("latest"))
    expect(page.locator("#download [data-version]")).to_have_text(f"Last checked {saved['tag_name']}")
    # Android has a versioned fallback in the HTML even when the API is offline.
    for platform in ("windows", "linux"):
        expect(page.locator(f"[data-download={platform}] [data-file-version]")).to_have_text("Latest")
    expect(page.locator("[data-size]")).to_have_text([""] * 3)
    fallback = android.locator("[data-file-version]").inner_text()
    assert fallback.startswith("v") and fallback[1:].replace(".", "").isdigit()
    expect(android).to_have_attribute(
        "href", f"{repo}/releases/download/{fallback}/ICE-Wing-{fallback[1:]}-android.apk")
    for i, name in enumerate(files):
        expect(page.locator("[data-download]").nth(i)).to_have_attribute(
            "href", f"{repo}/releases/latest/download/{name}")
    page.locator("header .brand").click()
    for width in (320, 390, 570, 571, 760, 761, 800, 940, 941, 1080, 1081, 1280, 1920):
        page.set_viewport_size({"width": width, "height": 800})
        check_hero(page)
        expect(page.locator(".modes a")).to_have_count(3)
        expect(page.locator("#menu")).to_be_visible(visible=width <= 940)
        if width <= 940:
            page.locator("#menu").click()
            expect(page.locator("#links")).to_be_visible()
            page.keyboard.press("Escape")
            expect(page.locator("#links")).to_be_hidden()
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth"), width
    page.set_viewport_size({"width": 390, "height": 844})
    page.locator("#menu").click()
    page.keyboard.press("Tab")
    expect(page.locator("nav a").first).to_be_focused()
    page.locator("#links a[href='#download']").click()
    expect(page.locator("#links")).to_be_hidden()
    # On a narrow screen Android is first. Both desktop builds remain reachable.
    expect(android).to_be_in_viewport()
    for platform in ("windows", "linux"):
        link = page.locator(f"[data-download={platform}]")
        link.scroll_into_view_if_needed()
        expect(link).to_be_in_viewport()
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
        ("#watch=invalid", "play/#watch=invalid"),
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
                            has_touch=True, reduced_motion="no-preference", locale="pl-PL")
    requested = []
    page.on("request", lambda r: requested.append(r.url))
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    page.goto(server.url + "?lang=pl")
    expect(page.locator("#menu")).to_be_in_viewport(ratio=1)
    expect(page.locator("html")).to_have_attribute("lang", "en")
    expect(page.locator("#language")).to_have_count(0)
    check_hero(page)
    check_scene_motion(page, False)
    expect(page.locator("#motion")).to_be_hidden()
    expect(page.locator("#stars")).to_be_hidden()
    assert page.evaluate("document.querySelector('#viewer video').paused")
    page.locator("#menu").tap()
    check_donate(page, "header #links")
    page.locator("#links a[href='#round']").tap()
    page.locator(".steps button").last.tap()
    page.locator(".walkthrough .shot[href='about/assets/dice-luck.webp']").tap()
    expect(page.locator("#viewer img")).to_be_visible()
    page.locator("#viewer img").tap()
    expect(page.locator(".enlargement.zoomed")).to_be_visible()
    assert page.locator(".enlargement").evaluate("el => el.scrollWidth > el.clientWidth")
    page.locator("#viewer button").tap()
    for faction in ("empire", "rebels"):
        page.locator(f"[data-squad={faction}]").tap()
        expect(page.locator("#copied")).to_contain_text("copied.")
        expected = json.loads((Path(__file__).parent.parent / "docs/scripts" /
                               f"training-{faction}.json").read_text("utf-8"))
        expect(page.locator("#copied")).to_have_text(expected["name"] + " copied.")
        assert json.loads(page.evaluate("navigator.clipboard.readText()")) == expected
    page.locator("#copy-link").tap()
    expect(page.locator("#link-status")).to_have_text("Link copied.")
    assert page.evaluate("navigator.clipboard.readText()") == server.url + "#download"
    page.set_viewport_size({"width": 844, "height": 390})
    page.locator("#menu").tap()
    check_donate(page, "header #links")
    page.locator("#links a[href='#updates']").tap()
    expect(page.locator("#updates h2")).to_be_in_viewport()
    check_scene_motion(page, False)
    assert not [url for url in requested if "/flyby.js" in url or "/media/ships/" in url]
    page.set_viewport_size({"width": 390, "height": 844})
    page.locator("header .brand").tap()
    page.locator(".hero .actions a[href='play/']").tap()
    expect(page).to_have_url(server.url + "play/")
    expect(page.locator("#play")).to_be_visible()
    assert page.evaluate("icewingTouch()")
    expect(page.locator("#play")).to_have_css("animation-name", "none")
    check_donate(page, "#launch footer")
    page.close()


def check_motion(browser, server, width, height):
    # A narrow desktop window still uses desktop motion preferences.
    page = browser.new_page(viewport={"width": width, "height": height}, reduced_motion="no-preference")
    page.set_default_timeout(10000)

    def check_scroll(running):
        # Measure in opening coordinates so ordinary page scrolling cannot pass as flight.
        def sample(fraction):
            page.evaluate("y => scrollTo({top: y * innerHeight, behavior: 'instant'})", fraction)
            page.wait_for_timeout(350)
            return page.locator(".hero .squadron").evaluate("""ships => {
                const opening = ships.closest('.opening').getBoundingClientRect();
                const box = ships.getBoundingClientRect();
                return {
                    y: scrollY, top: opening.top, transform: ships.style.transform,
                    bounds: [box.left - opening.left, box.top - opening.top, box.width, box.height]
                };
            }""")

        def distance(a, b):
            return max(abs(x - y) for x, y in zip(a["bounds"], b["bounds"]))

        first, mid, last, back = (sample(fraction) for fraction in (0, .30, .60, 0))
        assert first["y"] == back["y"] == 0 < mid["y"] < last["y"], (first, mid, last, back)
        if running:
            assert abs(first["top"] - mid["top"]) < 1, (first, mid)
            for a, b in ((first, mid), (mid, last)):
                assert a["transform"] != b["transform"] and distance(a, b) > 1, (a, b)
            # Give an eased return a little longer on a slow renderer.
            if distance(first, back) >= 2:
                back = sample(0)
            assert distance(first, back) < 2, (first, back)
        else:
            for point in (mid, last, back):
                assert abs(point["top"] + point["y"] - first["top"]) < 1, (first, point)
                assert point["transform"] == first["transform"] and distance(first, point) < 1, (first, point)
        check_hero(page)

    page.route("https://api.github.com/**", lambda r: r.fulfill(status=403))
    page.goto(server.url + "about/?lang=pl#download")
    expect(page).to_have_url(server.url + "?lang=pl#download")
    expect(page.locator("#download h2")).to_be_in_viewport()
    page.goto(server.url)
    expect(page.locator(".release")).to_have_count(3)
    page.evaluate("document.fonts.ready")
    check_hero(page)
    check_scene_motion(page, True)
    motion = page.locator("header #motion")
    expect(motion).to_be_in_viewport(ratio=1)
    check_scroll(True)
    # The mode links overlap the sticky scene but should only accept taps after they appear.
    page.evaluate("scrollTo({top: .4 * innerHeight, behavior: 'instant'})")
    expect(page.locator(".mode").first).to_have_css("pointer-events", "none")
    page.evaluate("document.querySelector('#about').scrollIntoView({behavior: 'instant'})")
    expect(page.locator(".mode").first).to_have_css("pointer-events", "auto")
    page.locator(".mode").first.focus()
    page.keyboard.press("Shift+Tab")
    expect(page.locator(".horizon a")).to_be_focused()
    page.wait_for_function("scrollY === 0")
    expect(page.locator(".horizon")).to_have_css("opacity", "1")

    def observe(offset, view):
        page.evaluate("""offset => {
            const element = document.querySelector('#spectate');
            const top = element.getBoundingClientRect().top + scrollY - document.querySelector('header').offsetHeight;
            scrollTo({top: top + innerHeight * offset, behavior: 'instant'});
        }""", offset)
        expect(page.locator(".angles [aria-pressed=true]")).to_have_attribute("data-frame", view)

    observe(0, "overview")
    observe(.30 if width > 940 else .21, "zoom")
    observe(.56 if width > 940 else .39, "cleanzoom")
    observe(0, "overview")
    page.locator(".angles [data-frame=zoom]").click()
    observe(.56 if width > 940 else .39, "zoom")
    page.evaluate("scrollTo({top: 0, behavior: 'instant'})")
    expect(page.locator(".intro")).to_have_css("opacity", "1")
    # Leaving the opening pauses the flight without changing the saved preference.
    page.locator(".hero .actions a[href='#download']").click()
    expect(page.locator("#download h2")).to_be_in_viewport()
    expect(motion).to_have_attribute("aria-pressed", "true")
    page.wait_for_function("""() => document.querySelector('.scene')
        .getAnimations({subtree: true}).every(a => a.playState !== 'running')""")
    page.locator("header .brand").click()
    check_hero(page)
    check_scene_motion(page, True)
    motion.click()
    check_scene_motion(page, False)
    expect(page.locator(".hero .scene")).to_be_visible()
    check_scroll(False)
    page.reload()
    check_scene_motion(page, False)
    page.evaluate("window.scrollTo({top: document.documentElement.scrollHeight, behavior: 'instant'})")
    expect(page.locator("footer")).to_be_in_viewport()
    expect(motion).to_be_in_viewport(ratio=1)
    assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    page.locator("header .brand").click()
    motion.click()
    check_scene_motion(page, True)
    page.emulate_media(reduced_motion="reduce")
    check_scene_motion(page, False)
    expect(motion).to_be_hidden()
    check_scroll(False)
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
