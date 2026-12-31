"""Verify early loading and reuse of ship assets in a loopback-only Solo game.

Run on the generated site with Playwright Chromium and Pillow. Use --baseline
for an older build that only requests the two fleets after squad exchange.
"""
import argparse
import io
import time
from collections import Counter
from pathlib import Path
from threading import Thread

from PIL import Image
from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_join import click, launch_section
from test_pair import SAVE, SQUADS


BOT = {
    "tieddefender/model.glb", "tieddefender/tex/skystrike.jpg",
    "tielnfighter/model.glb", "tielnfighter/tex/blue.jpg", "tielnfighter/tex/grey.jpg",
}
PLAYER = {
    "t65xwing/model.glb", "t65xwing/tex/wedge.jpg", "t65xwing/tex/biggs.jpg",
    "t65xwing/tex/luke.jpg", "btla4ywing/model.glb", "btla4ywing/tex/norra.jpg",
}
FILES = """() => performance.getEntriesByType('resource')
    .filter(r => r.name.includes('/media/ships/') && r.responseEnd)
    .map(r => r.name.split('/media/ships/')[1])"""


def select_import(page):
    # The initial random list can wrap to several rows, shifting all four
    # tabs. Locate the selected Random tab and click YASB / XWS on that row.
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        page.wait_for_timeout(300)
        img = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
        rows = [y for y in range(120, 235) if any(
            r > 200 and 120 < g < 220 and b < 110
            for r, g, b in (img.getpixel((x, y)) for x in range(384, 447))
        )]
        if rows and 18 <= max(rows) - min(rows) <= 28:
            click(page, 650, (min(rows) + max(rows)) // 2)
            return
    raise AssertionError("Could not locate the bot squad tabs")


def paste(page, side, x, y):
    # The in-game Paste button reads our fixture, leaving the OS clipboard alone.
    page.evaluate("""text => {
        window.pasted = false;
        navigator.clipboard.readText = async () => { window.pasted = true; return text; };
    }""", (SQUADS / f"yasb-{side}.txt").read_text("utf8").strip())
    click(page, x, y)
    page.wait_for_function("() => window.pasted", timeout=5000)
    page.wait_for_timeout(650)


def check(browser, url, renderer, baseline):
    page = browser.new_page(viewport=dict(width=1280, height=720))
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("response", lambda r: errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
    page.on("console", lambda m: errors.append(m.text) if m.type == "error"
            or "panicked at" in m.text or "GL_INVALID_" in m.text else None)
    page.add_init_script("""if (location.protocol === 'http:') {
        performance.setResourceTimingBufferSize(2000);
        localStorage.setItem('icewing:v1:profile/settings.ron',
            '1:' + btoa('(player_name:"HullQA",seen_help:true,graphics:(preset:Low))'));
    }""")
    page.goto(url + "play/?renderer=" + renderer)
    launch_section(page, "bot", "Low")
    page.locator("#launch").wait_for(state="hidden", timeout=90000)
    assert page.locator("#icewing").get_attribute("data-renderer") == renderer
    select_import(page)
    page.wait_for_timeout(600)
    paste(page, "empire", 408, 318)
    assert not page.evaluate(FILES), "Fetched ships while editing an unsubmitted list"
    click(page, 640, 620)  # Start game
    page.wait_for_function(SAVE, timeout=30000)
    page.wait_for_function("() => icewing.height === 450", timeout=15000)

    def wait_files(expected):
        page.wait_for_function(f"""paths => {{
            const loaded = ({FILES})();
            return paths.every(p => loaded.includes(p));
        }}""", arg=sorted(expected), timeout=30000)

    if not baseline:
        wait_files(BOT)
    page.wait_for_timeout(1200)
    early = Counter(page.evaluate(FILES))
    assert early == Counter(() if baseline else BOT), early
    click(page, 515, 592)  # Import squad
    page.wait_for_timeout(450)
    paste(page, "rebels", 328, 414)
    assert Counter(page.evaluate(FILES)) == early, "Player preview requested extra ship assets"
    click(page, 360, 665)  # Place squad
    page.wait_for_function(f"""() => {{
        const save = atob(({SAVE})());
        return save.includes('Rebel patrol') && save.includes('Imperial patrol');
    }}""", timeout=30000)
    wait_files(BOT | PLAYER)
    # Resource Timing includes cache hits. Counting just HTTP server requests
    # would miss a dropped handle followed by a second, cached fetch.
    page.wait_for_timeout(1500)
    final = Counter(page.evaluate(FILES))
    assert final == Counter(BOT | PLAYER), final
    assert not errors, errors[:2]
    print(f"{renderer} Solo: {len(early)} files before player import,"
          f" {len(final)} total, no repeated ship requests.")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--baseline", action="store_true")
    args = cli.parse_args()
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            check(browser, server.url, args.renderer, args.baseline)
        finally:
            browser.close()
            server.shutdown()
