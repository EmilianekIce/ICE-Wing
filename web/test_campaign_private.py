"""Test online campaign presets over real P2P in two clean Chromium profiles."""
import argparse
import base64
import time
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_campaign import BATTLES, ONLINE_BATTLES, action, agree_online, online_pilots, planning, wait_hull
from test_trilogy import CASES, open_episode, select
from test_join import INVITE_FIELD, JOIN_BUTTON, click, launch_section
from test_pair import SAVE, wide


def start(browser, url, name, errors):
    ctx = browser.new_context(viewport=dict(width=1280, height=720),
                              permissions=['clipboard-write', 'clipboard-read'])
    ctx.add_init_script("""if (location.protocol==='http:' && !localStorage.length) {
        localStorage.setItem("icewing:v1:profile/settings.ron",
          "1:"+btoa('(player_name:"NAME",seen_help:true,graphics:(preset:Low))'));
    }""".replace("NAME", name))
    page = ctx.new_page()
    page.on("pageerror", lambda _: errors.append("JS"))
    page.on("response", lambda r: errors.append(r.status)
            if r.status >= 400 and r.url.startswith(url) else None)
    page.on("console", lambda m: errors.append('panic') if 'panicked at' in m.text else None)
    return page


def launch(page, url, renderer, section):
    page.bring_to_front()
    page.goto(url + "play/?renderer=" + renderer)
    launch_section(page, section, 'Low')
    page.locator("#launch").wait_for(state="hidden", timeout=90000)
    assert page.locator("#icewing").get_attribute("data-renderer") == renderer
    page.wait_for_timeout(1450)


def private(page, battle, out):
    if battle in CASES:
        open_episode(page, CASES[battle][0])
        select(page, CASES[battle][1])
    else:
        click(page, 315 + list(BATTLES).index(battle) * 325, 245)
    _, y = action(page, out / 'brief.png')
    click(page, 825, 720 - y - 8)
    page.wait_for_timeout(650)
    page.screenshot(path=out / 'private.png')


def invite(host, out):
    host.bring_to_front()
    host.evaluate("navigator.clipboard.writeText('')")
    host.wait_for_timeout(900)
    host.screenshot(path=out / 'waiting.png')
    end = time.monotonic() + 35
    copy = (644, 590) if wide(host) else (530, 606)
    while time.monotonic() < end:
        click(host, *copy)
        host.wait_for_timeout(450)
        code = host.evaluate("navigator.clipboard.readText()")
        if code.startswith('icewing1'):
            return code
    raise AssertionError("No invite")


def join(page, code, regular, trilogy=False):
    page.bring_to_front()
    offset = 19 if trilogy else 0
    click(page, *(INVITE_FIELD if regular else (720, 457 + offset)))
    page.evaluate("code => navigator.clipboard.writeText(code)", code)
    page.keyboard.press('Control+v')
    page.wait_for_timeout(750)
    page.evaluate("navigator.clipboard.writeText('')")
    if regular:
        click(page, *JOIN_BUTTON)
    else:
        click(page, 780, 506 + offset)


def synchronized(pages, battle, original=None):
    if original is not None:
        # The old pilots are already in localStorage. The guest only requests
        # models after synchronization with the host for the new session.
        wait_hull(pages[1], battle)
    agree_online(pages, battle)
    pilots = online_pilots(battle)
    end = time.monotonic() + 40
    while time.monotonic() < end:
        pages[0].wait_for_timeout(550)
        a, b = [base64.b64decode(page.evaluate(SAVE) or '') for page in pages]
        if a == b and planning(a) and all(a.count(p.encode()) >= pilots.count(p) for p in pilots):
            pages[0].wait_for_timeout(2400)
            if all(base64.b64decode(page.evaluate(SAVE)) == a for page in pages):
                if original is not None:
                    assert original == a
                return a
    raise AssertionError(f'No joint Planning, save lengths {len(a)}, {len(b)}')


def test(pw, url, args):
    out = args.output / args.battle
    out.mkdir(exist_ok=True, parents=True)
    errors = []
    backends = [args.renderer, args.guest or args.renderer]
    browsers = [launch_browser(pw, renderer=b) for b in backends]
    pages = [start(b, url, name, errors)
             for b, name in zip(browsers, ['FalconQA', 'DefenderQA'])]
    host, guest = pages
    try:
        launch(host, url, backends[0], 'campaign')
        private(host, args.battle, out)
        print('Private tab', flush=True)
        click(host, 786, 366 if args.battle in CASES else 348)
        ticket = invite(host, out)
        print('Host waiting', flush=True)
        launch(guest, url, backends[1], 'private' if args.regular else 'campaign')
        if not args.regular:
            private(guest, args.battle, out)
        join(guest, ticket, args.regular, args.battle in CASES)
        game = synchronized(pages, args.battle)
        for label, page in zip(('host', 'guest'), pages):
            page.screenshot(path=out / f'{label}.png')
        print(args.battle, backends, 'identical saves including eight pilots', len(game), flush=True)
        assert host.evaluate("name => Object.keys(localStorage).some(k=>k.includes('host-online-'+name+'-') && k.endsWith('.icesave'))", args.battle)
        for page in pages:
            assert not page.evaluate("Object.keys(localStorage).some(k=>k.includes('host-ai-') || k.endsWith('.ai.icesecret'))")
        if args.resume:
            guest.goto(url)
            host.goto(url)
            launch(host, url, backends[0], 'resume')
            ticket = invite(host, out)
            launch(guest, url, backends[1], 'private')
            join(guest, ticket, True)
            synchronized(pages, args.battle, game)
            guest.screenshot(path=out / 'rejoined.png')
            click(guest, 35, 686)
            click(guest, 85, 688)
            guest.keyboard.type("reconnectedqa", delay=60)
            guest.keyboard.press("Enter", delay=80)
            for page in pages:
                page.wait_for_function("() => atob(("+SAVE+")() || '').includes('reconnectedqa')", timeout=20000)
            print('Restored online session', flush=True)
        assert not errors, errors[:3]
    except Exception:
        # A failed guest may still have the private code in its text field.
        host.screenshot(path=out / 'host-failed.png')
        print('Errors', errors[:4], flush=True)
        raise
    finally:
        for browser in browsers:
            browser.close()


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('--site', type=Path, default=Path('dist/web'))
    cli.add_argument('--output', type=Path, default=Path('scratch/web/campaign-private'))
    cli.add_argument('--battle', choices=list(ONLINE_BATTLES), default='yavin')
    cli.add_argument('--renderer', choices=['webgl2', 'webgpu'], default='webgl2')
    cli.add_argument('--guest', choices=['webgl2', 'webgpu'])
    cli.add_argument('--regular', action='store_true')
    cli.add_argument('--resume', action='store_true')
    args = cli.parse_args()
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            test(pw, server.url, args)
        finally:
            server.shutdown()
