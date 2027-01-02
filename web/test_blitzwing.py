"""Exercise the dedicated Blitzwing launcher, private invite and automatic setup."""
import argparse
import base64
import time
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from support import acknowledge
from test_campaign_private import start, launch
from test_join import click
from test_pair import SAVE


def private(host, guest):
    for page in (host, guest):
        page.bring_to_front()
        click(page, 485, 178)  # Private 1v1
    host.bring_to_front()
    click(host, 640, 366)
    deadline = time.monotonic() + 40
    host.evaluate("navigator.clipboard.writeText('')")
    while time.monotonic() < deadline:
        host.wait_for_timeout(800)
        click(host, 640, 489)
        code = host.evaluate("navigator.clipboard.readText()")
        if code.startswith('icewing1'):
            break
    else:
        raise AssertionError('No Blitzwing invitation')
    host.evaluate("navigator.clipboard.writeText('')")
    guest.bring_to_front()
    click(guest, 530, 475)
    guest.evaluate("code => navigator.clipboard.writeText(code)", code)
    guest.keyboard.press("Control+v")
    guest.wait_for_timeout(700)
    guest.evaluate("navigator.clipboard.writeText('')")
    click(guest, 640, 525)
    guest.wait_for_function(SAVE, timeout=45000)
    guest.wait_for_timeout(1500)
    print("Private invite accepted", flush=True)


def check(pw, url, args):
    errors = []
    browsers = []
    pages = []
    try:
        for i, renderer in enumerate([args.renderer, args.guest] if args.guest else [args.renderer]):
            browser = launch_browser(pw, renderer=renderer)
            browsers.append(browser)
            page = start(browser, url, f"BlitzQA{i}", errors)
            pages.append(page)
            launch(page, url, renderer, "blitzwing")
            assert page.evaluate("icewingLaunchSection()") == "blitzwing"
        if args.guest:
            private(*pages)
        else:
            click(page, 640, 630)
            page.wait_for_function(SAVE, timeout=30000)
            page.wait_for_timeout(1500)
        for page in pages:
            page.bring_to_front()
            page.wait_for_timeout(1000)
            click(page, 640, 569)  # Import squad
            page.wait_for_timeout(1700)
            click(page, 565, 265)  # Draw pair
            page.wait_for_timeout(700)
            acknowledge(page)  # Place squad
            print("Squad submitted", flush=True)
        for page in pages:
            acknowledge(page)  # Card support
        deadline = time.monotonic() + 30
        while time.monotonic() < deadline:
            pages[0].wait_for_timeout(600)
            saves = [base64.b64decode(p.evaluate(SAVE) or '') for p in pages]
            # Format 28 in Setup. Last action SetScenario(Blitzwing), then
            # 32 hash bytes and 37 bytes of clock, nonce and Planning metadata.
            data = saves[0]
            if len(data) >= 71 and data[0] == 28 and data[-71:-69] == bytes([31, 10]):
                if all(s == data for s in saves):
                    assert not errors, errors[:3]
                    print("Blitzwing selected automatically, saves agree", flush=True)
                    return
        raise AssertionError("Blitzwing setup did not finish")
    except Exception:
        if args.output:
            args.output.mkdir(parents=True, exist_ok=True)
            for i, page in enumerate(pages):
                page.screenshot(path=args.output / f"failure-{i}.png")
        print("Browser errors", errors[:3])
        raise
    finally:
        for browser in browsers:
            browser.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--output", type=Path)
    cli.add_argument("--renderer", choices=["webgl2", "webgpu"], default="webgl2")
    cli.add_argument("--guest", choices=["webgl2", "webgpu"], help="Run a private pair instead of Solo")
    args = cli.parse_args()
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            check(pw, server.url, args)
        finally:
            server.shutdown()
