"""Verify the three card support modes and agreement in two Chromium profiles.

Use the 1280 × 720 software-rendered WebGL 2 layout from test_pair. The
invitation travels via iroh, without announcing a game in public matchmaking.
"""
import argparse
import io
from pathlib import Path
from threading import Thread
from types import SimpleNamespace

from PIL import Image
from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from support import acknowledge, confirm_button
from test_campaign_private import start
from test_join import click
from test_pair import SAVE, connect, place_squad, player


def press(page, x, y):
    page.bring_to_front()
    click(page, x, y)
    page.wait_for_timeout(650)


def screen(page, path):
    page.bring_to_front()
    page.wait_for_timeout(900)
    return Image.open(io.BytesIO(page.screenshot(path=path))).convert("RGB")


def amber(image, x, y):
    r, g, b = image.getpixel((x, y))
    return r > 216 and 130 < g < 225 and b < 118


def negotiate(browser, url, out, errors):
    args = SimpleNamespace(renderer="webgl2", preset="Low")
    pages = [player(browser, url, args, role, errors) for role in ("host", "guest")]
    host, guest = pages
    try:
        connect(host, guest)
        place_squad(host, "rebels")
        place_squad(guest, "empire")
        for page in pages:
            page.wait_for_function(f"""() => {{
                const data = atob(({SAVE})() || '');
                return data.includes('Rebel patrol') && data.includes('Imperial patrol');
            }}""", timeout=45000)
        guest.wait_for_timeout(1500)
        saved = host.evaluate(SAVE)
        assert saved == guest.evaluate(SAVE)
        press(host, 317, 171)  # Skip in None, without changing mode
        screen(guest, out / "different-skip.png")
        assert confirm_button(guest) is None
        press(guest, 317, 171)
        screen(host, out / "same-skip.png")
        assert confirm_button(host) is not None
        press(host, 860, 123)  # Queue
        press(host, 515, 280)  # 4, while the guest still has None
        screen(guest, out / "different-modes.png")
        assert confirm_button(guest) is None
        press(guest, 860, 123)  # Same mode but 3 slots
        screen(host, out / "different-limits.png")
        assert confirm_button(host) is None
        press(host, 638, 123)
        press(guest, 638, 123)
        press(host, 321, 393)  # Luke
        press(guest, 321, 483)  # Biggs
        for label, page in zip(("host", "guest"), pages):
            image = screen(page, out / f"different-{label}.png")
            for y in (393, 483):
                # Both disputed rows have amber labels, even off selection.
                assert sum(amber(image, x, j) for j in range(y-9, y+10)
                           for x in range(337, 635)) > 25
            assert confirm_button(page) is None
        press(guest, 520, 658)  # Copy, not consent
        acknowledge(host)
        assert confirm_button(guest) is not None
        press(guest, 321, 483)  # Revoke the host's approval by editing
        screen(host, out / "revoked.png")
        assert confirm_button(host) is None
        press(host, 520, 658)  # Copy the guest's revision
        acknowledge(host)
        assert all(page.evaluate(SAVE) == saved for page in pages)
        acknowledge(guest)
        # Both YASB lists include valid obstacles. The second vote releases
        # their automatic submission without a separate confirmation click.
        for label, page in zip(("host", "guest"), pages):
            page.wait_for_function(f"""() => {{
                const data = atob(({SAVE})() || '');
                return ['coreasteroid0', 'coreasteroid1', 'coreasteroid2',
                        'yt2400debris2', 'gascloud5', 'pomdebris3']
                    .every(name => data.includes(name));
            }}""", timeout=20000)
            screen(page, out / f"agreed-{label}.png")
        assert host.evaluate(SAVE) == guest.evaluate(SAVE) != saved
        print("Skip, mode, limit, May differences, copying, revoked vote, both confirmations and obstacle import passed.")
    finally:
        for page in pages:
            page.context.close()


def lesson(page, url, saved_layout=True):
    if saved_layout:
        page.add_init_script("""if (location.protocol==='http:') {
            localStorage.setItem("icewing:v1:profile/settings.ron",
                "1:"+btoa('(player_name:"CardQA",seen_help:true,graphics:(preset:Low),show_journal:false,layout:(),ui_scale_pct:0)'));
        }""")
    page.goto(url + "play/?renderer=webgl2")
    page.locator('[data-section="tutorial"]').click()
    page.locator("#launch").wait_for(state="hidden", timeout=90000)
    page.wait_for_timeout(2400)
    press(page, 645, 256)
    page.wait_for_timeout(1000)


def default_preview(browser, url, out, errors):
    page = start(browser, url, "CardQA", errors)
    try:
        lesson(page, url, saved_layout=False)
        press(page, 370, 281)
        press(page, 405, 340)
        image = screen(page, out / "preview.png")
        assert sum(image.crop((980, 100, 1260, 320)).convert("L").histogram()[145:]) > 2000
        press(page, 637, 179)
        press(page, 357, 517)
        acknowledge(page)
        press(page, 695, 667)
        screen(page, out / "default-layout.png")
        press(page, 22, 22)
        press(page, 75, 105)
        screen(page, out / "may-review.png")
        press(page, 22, 22)
        page.mouse.move(473,315)
        page.keyboard.press("Tab")
        screen(page, out / "ping.png")
    finally:
        page.context.close()


def s_foils(browser, url, out, errors, automatic):
    page = start(browser, url, "CardQA", errors)
    mode = "may" if automatic else "none"

    def opened(step):
        image = screen(page, out / f"{mode}-{step}.png")
        # Only the closed side has a dark action bar on the right.
        bar = image.crop((1055, 582, 1085, 658)).convert("L")
        return sum(bar.histogram()[198:]) > bar.width * bar.height // 2

    try:
        lesson(page, url)
        if automatic:
            press(page, 637, 156)
            press(page, 320, 450)  # Only Open S-foils, side A
        acknowledge(page)
        press(page, 345, 650)  # Luke
        press(page, 427, 655)  # 1 straight
        assert not opened("planning")
        press(page, 1168, 23)
        page.wait_for_timeout(1500)
        press(page, 1168, 23)
        page.wait_for_timeout(1800)
        assert opened("activation") == automatic
        if automatic:
            press(page, 991, 25)  # Undo the flip
            page.wait_for_timeout(1200)
            assert not opened("undo")
        print(f"S-foils passed in {mode} mode.")
    finally:
        page.context.close()


def queue(browser, url, out, errors):
    page = start(browser, url, "CardQA", errors)
    try:
        lesson(page, url)
        press(page, 860, 156)
        press(page, 412, 312)  # 2 slots
        acknowledge(page)
        press(page, 345, 650)

        def pilot_top(name):
            image = screen(page, out / f"queue-{name}.png")
            region = image.crop((957, 265, 1180, 545)).convert("L")
            for y in range(region.height - 6):
                if sum(region.crop((0, y, region.width, y + 6)).histogram()[198:]) > 200 * 6:
                    return y + 265
            raise AssertionError("Luke's pilot card is missing")

        before = pilot_top("empty")
        press(page, 997, 641)  # S-foils
        first = pilot_top("one")
        press(page, 1190, 664)  # Heightened Perception
        second = pilot_top("two")
        assert 24 < first - before < 55 and 24 < second - first < 55
        press(page, 1094, 366)  # No free slot
        assert abs(pilot_top("full") - second) < 3
        press(page, 957, 247)  # Remove the first entry
        assert abs(pilot_top("removed") - first) < 3
        print("Ordinary clicks queued two abilities, respected the limit and removed one.")
    finally:
        page.context.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--output", type=Path, default=Path("scratch/web/card-support"))
    args = cli.parse_args()
    args.output.mkdir(exist_ok=True, parents=True)
    StaticSite.log_message = lambda *a: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer="webgl2")
        errors = []
        try:
            default_preview(browser, server.url, args.output, errors)
            for automatic in (False, True):
                s_foils(browser, server.url, args.output, errors, automatic)
            queue(browser, server.url, args.output, errors)
            negotiate(browser, server.url, args.output, errors)
            assert not errors, errors[:2]
        finally:
            browser.close()
            server.shutdown()
