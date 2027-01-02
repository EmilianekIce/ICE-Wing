"""Exercise the three Campaign briefings, deployments and autosaves on loopback.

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
from support import acknowledge
from test_join import click, launch_section
from test_pair import SAVE

# Cover order, XWS suffix, distinctive hull and expected pilots.
BATTLES = {
    "yavin": ("battleofyavin", "btla4ywing", [
        "lukeskywalker", "dutchvander", "wedgeantilles", "dextiree",
        "darthvader", "maulermithel", "backstabber", "idenversio",
    ]),
    "coruscant": ("siegeofcoruscant", "sithinfiltrator", [
        "anakinskywalker", "obiwankenobi", "jag", "kickback",
        "countdooku", "dbs404", "dis347", "dist81",
    ]),
    "endor": ("battleoverendor", "asf01bwing", [
        "wedgeantilles", "tychocelchu", "yendor", "adonfox",
        "soontirfel", "captainyorr", "lieutenanthebsly", "mausmonare",
    ]),
}
# Check the two distinct four-ship squads, including repeated generic pilots.
ONLINE_BATTLES = {**BATTLES, "trench": ("", "btla4ywing", [
    "redsquadronveteran", "graysquadronbomber", "redsquadronveteran", "redsquadronveteran",
    "tempestsquadronpilot", "tempestsquadronpilot", "stormsquadronace", "stormsquadronace",
])}


def online_pilots(battle):
    suffix, _, pilots = ONLINE_BATTLES[battle]
    return [f"{p}-{suffix}" if suffix else p for p in pilots]


FILES = """() => performance.getEntriesByType('resource').map(e => e.name)
    .filter(url => url.includes('/media/ships/') && url.endsWith('.glb'))"""


def planning(save):
    # Format 28 before the first System phase ends in NextPhase (variant 18),
    # hash_after, three zero clock/legacy fields and the revealed squad nonce, then no planning timer.
    return (len(save) >= 71 and save[0] == 28 and save[-1] == 0 and save[-70] == 18
            and save[-37:-33] == bytes([0, 0, 0, 1]))


def wait_hull(page, battle):
    page.wait_for_function(
        f"""hull => ({FILES})().some(url => url.endsWith('/' + hull + '/model.glb'))""",
        arg=ONLINE_BATTLES[battle][1], timeout=45000)


def agree_online(pages, battle):
    """Wait for both lists to be public before approving the shared mode."""
    expected = online_pilots(battle)
    for page in pages:
        page.wait_for_function(f"""pilots => {{
            const bytes = atob(({SAVE})() || '');
            return pilots.every(id => bytes.split(id).length > pilots.filter(p => p === id).length);
        }}""", arg=expected, timeout=60000)
    first, second = pages
    before = [page.evaluate(SAVE) for page in pages]
    acknowledge(first)
    first.wait_for_timeout(500)
    assert before == [page.evaluate(SAVE) for page in pages], "One vote advanced the game"
    acknowledge(second)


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
            if output:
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
                '1:' + btoa('(seen_help:true,bot_pace:(manual:true),graphics:(preset:Low))'));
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

    def select(battle, filename):
        i = list(BATTLES).index(battle)
        if touch:
            page.touchscreen.tap(195, 159 + i * 114)
        else:
            click(page, 315 + i * 325, 245)
        return action(page, out / f"{filename}.png")

    def wait_table(name, battle="yavin"):
        suffix, _, pilots = BATTLES[battle]
        wait_hull(page, battle)
        # Solo creates the formation before it asks about card abilities.
        # Continue also asks because this choice belongs to the session.
        acknowledge(page)
        page.wait_for_timeout(1300)
        page.screenshot(path=str(out / f"{name}.png"))
        keys = page.evaluate("""battle => Object.keys(localStorage)
            .filter(k => k.endsWith('.icesave') && k.includes('-' + battle + '-'))""", battle)
        level = "pilot" if touch else "cadet"
        assert len(keys) == 1 and f"host-ai-{level}-{battle}-" in keys[0], keys
        save = page.evaluate("key => localStorage.getItem(key).split(':')[1]", keys[0])
        body = base64.b64decode(save)
        assert all(f"{pilot}-{suffix}".encode() in body for pilot in pilots), "Wrong squad"
        print(f"{renderer} {name} has all eight pilots, {len(body)} bytes and one save", flush=True)
        return save

    try:
        launch("campaign")
        page.wait_for_function("""() => ['campaign', 'coruscant', 'endor'].every(name =>
            performance.getEntriesByType('resource').some(r => r.name.includes('/' + name + '-')
            && r.name.endsWith('.jpg') && r.responseEnd > 0))""")
        page.screenshot(path=str(out / ("touch-gallery.png" if touch else "gallery.png")))
        if touch:
            for battle in ("coruscant", "endor"):
                _, y = select(battle, f"touch-{battle}")
                page.touchscreen.tap(60, size[1] - y)  # Back to battle selection
                page.wait_for_timeout(500)
            page.touchscreen.tap(*select("yavin", "touch-briefing"))
            wait_table("touch-deployed")
            assert not errors, errors[:2]
            return
        # Back must leave the briefing without committing either squad. Also
        # exercise the fourth card in the Rust menu independently of /play/.
        select("yavin", "briefing")
        key(page, "Escape")  # briefing → battle selection
        _, y = select("coruscant", "coruscant-before")
        click(page, 290, size[1] - y - 8)  # Back
        page.wait_for_timeout(500)
        select("endor", "endor-before")
        key(page, "Escape")
        key(page, "Escape")
        page.wait_for_timeout(450)
        assert page.evaluate(SAVE) is None
        page.screenshot(path=str(out / "home.png"))
        click(page, 1045, 360)
        x, y = select("yavin", "reopened")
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
        x, y = select("yavin", "briefing-resume")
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
        saved = {"yavin": advance(page, restored)}
        print("Undo of an AI dial and resuming its private state succeeded", flush=True)

        # Keep all three saves in one browser profile. Returning to the first
        # mission must not load the most recently played battle by mistake.
        for battle in ("coruscant", "endor"):
            launch("campaign")
            x, y = select(battle, f"{battle}-briefing")
            click(page, 610, y - 48)
            click(page, x, y)
            saved[battle] = wait_table(f"{battle}-deployed", battle)
        for i, battle in enumerate(BATTLES):
            launch("campaign")
            if not i:
                page.screenshot(path=str(out / "gallery-saved.png"))
            x, y = select(battle, f"{battle}-resume")
            click(page, x, y - 51)
            resumed = wait_table(f"{battle}-continued", battle)
            assert resumed == saved[battle], f"Wrong save for {battle}"
        launch("history")
        page.screenshot(path=str(out / "history.png"))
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
