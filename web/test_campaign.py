"""Exercise the Campaign briefing, fixed Yavin deployment and autosave on loopback.

Run on a built site with Playwright Chromium and Pillow. Each run uses isolated
browser profiles, including a first visit with the touch layout.
"""
import argparse
import base64
import io
from pathlib import Path
from threading import Thread

from PIL import Image
from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_join import click, launch_section
from test_pair import SAVE

PILOTS = [
    "lukeskywalker", "dutchvander", "wedgeantilles", "dextiree",
    "darthvader", "maulermithel", "backstabber", "idenversio",
]
FILES = """() => performance.getEntriesByType('resource').map(e => e.name)
    .filter(url => url.includes('/media/ships/') && url.endsWith('.glb'))"""


def action(page, output):
    """Find the large orange mission launch button in the rendered briefing."""
    width, height = page.viewport_size["width"], page.viewport_size["height"]
    cols = (635, 905) if width == 1280 else (85, width - 85)
    for _ in range(24):
        page.wait_for_timeout(300)
        screenshot = page.screenshot()
        canvas = Image.open(io.BytesIO(screenshot)).convert("RGB")
        rows = [y for y in range(height // 2, height - 12) if all(
            r > 216 and 130 < g < 225 and b < 118
            for r, g, b in (canvas.getpixel((x, y)) for x in cols)
        )]
        if rows and 24 <= max(rows) - min(rows) <= 68:
            output.write_bytes(screenshot)
            return sum(cols) // 2, (min(rows) + max(rows)) // 2
    raise AssertionError("Campaign launch action is not visible")


def key(page, key_name):
    page.keyboard.down(key_name)
    page.wait_for_timeout(100)
    page.keyboard.up(key_name)
    page.wait_for_timeout(350)


def undo(page):
    page.keyboard.down("Control")
    key(page, "z")
    page.keyboard.up("Control")
    page.wait_for_timeout(350)


def advance(page, previous):
    for _ in range(6):
        key(page, "n")
        if page.evaluate(SAVE) != previous:
            break
    page.wait_for_timeout(600)
    current = page.evaluate(SAVE)
    assert current != previous, "AI did not commit a dial"
    return current


def check(browser, url, renderer, out, touch=False):
    size = (390, 844) if touch else (1280, 720)
    page = browser.new_page(viewport=dict(width=size[0], height=size[1]),
                            has_touch=touch, is_mobile=touch)
    errors = []

    def observe(message):
        if message.type == "error" or "panicked at" in message.text or "GL_INVALID_" in message.text:
            errors.append(message.text)

    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("console", observe)
    page.on("response", lambda r: errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
    if not touch:
        # Step through one AI dial per keypress to make saves comparable.
        page.add_init_script("""if (location.protocol === 'http:' && !localStorage.length) {
            localStorage.setItem('icewing:v1:profile/settings.ron',
                '1:' + btoa('(bot_pace:(manual:true),graphics:(preset:Low))'));
        }""")

    def launch(section):
        page.goto(url + "play/?renderer=" + renderer)
        if touch:
            page.locator(f'[data-section="{section}"]').tap()
        else:
            launch_section(page, section, "Low")
        page.locator("#launch").wait_for(state="hidden", timeout=90000)
        assert page.locator("#icewing").get_attribute("data-renderer") == renderer
        assert page.evaluate("icewingTouch()") == touch
        page.wait_for_timeout(1500)

    def wait_table(name):
        page.wait_for_function(f"() => ({FILES})().length >= 5", timeout=20000)
        page.wait_for_timeout(1300)
        page.screenshot(path=str(out / f"{name}.png"))
        keys = page.evaluate("Object.keys(localStorage).filter(k => k.endsWith('.icesave'))")
        level = "pilot" if touch else "cadet"
        assert len(keys) == 1 and f"host-ai-{level}-yavin-" in keys[0], keys
        save = page.evaluate(SAVE)
        body = base64.b64decode(save)
        assert all((pilot + "-battleofyavin").encode() in body for pilot in PILOTS), "Wrong squad"
        print(f"{renderer} {name} has all eight pilots, {len(body)} bytes and one save", flush=True)
        return save

    try:
        launch("campaign")
        if touch:
            page.touchscreen.tap(*action(page, out / "touch-briefing.png"))
            wait_table("touch-deployed")
            assert not errors, errors[:2]
            return
        # Back must leave the briefing without committing either squad. Also
        # exercise the fourth card in the Rust menu independently of /play/.
        action(page, out / "briefing.png")
        key(page, "Escape")
        page.wait_for_timeout(450)
        assert page.evaluate(SAVE) is None
        page.screenshot(path=str(out / "home.png"))
        click(page, 1045, 360)
        x, y = action(page, out / "reopened.png")
        click(page, 610, y - 48)  # Cadet
        click(page, x, y)
        initial = wait_table("deployed")
        undo(page)
        assert page.evaluate(SAVE) == initial, "First Undo changed the preset deployment"
        print("Undo at start preserved deployment", flush=True)
        dial = advance(page, initial)
        assert page.evaluate("Object.keys(localStorage).some(k => k.endsWith('.ai.icesecret'))")
        launch("resume")
        resumed = wait_table("continued")
        assert resumed == dial, "Continue changed the save"
        current = advance(page, resumed)
        print("Launch Continue preserved the save byte-for-byte, and the bot committed another dial", flush=True)
        launch("campaign")
        x, y = action(page, out / "briefing-resume.png")
        click(page, x, y - 51)
        resumed = wait_table("mission-continued")
        assert resumed == current, "Campaign Continue changed the save"
        third_dial = advance(page, resumed)
        print("Campaign Continue preserved the save byte-for-byte, and the bot committed another dial", flush=True)
        undo(page)
        rolled_back = page.evaluate(SAVE)
        assert rolled_back != third_dial, "Undo of an ordinary AI commitment failed"
        launch("resume")
        restored = wait_table("after-undo")
        assert restored == rolled_back, "Undo could not be restored"
        advance(page, restored)
        print("Undo of an AI dial and resuming its private state succeeded", flush=True)
        assert not errors, errors[:2]
    except Exception:
        print("Browser errors", errors[:5], flush=True)
        page.screenshot(path=str(out / ("touch-failure.png" if touch else "failure.png")))
        raise
    finally:
        page.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--output", type=Path, default=Path("scratch/web/campaign"))
    args = cli.parse_args()
    out = args.output / args.renderer
    out.mkdir(parents=True, exist_ok=True)
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            check(browser, server.url, args.renderer, out, touch=True)
            check(browser, server.url, args.renderer, out)
        finally:
            browser.close()
            server.shutdown()
