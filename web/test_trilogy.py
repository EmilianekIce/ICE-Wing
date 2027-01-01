"""Play one AI Made mission per film and verify independent browser saves."""
import argparse
import base64
from collections import Counter
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from support import acknowledge
from test_campaign import action, key, online_pilots, undo
from test_join import click, launch_section

# Episode card, row in its mission list, pilot counts across the two squads.
CASES = {
    "trench": (0, 6, Counter(online_pilots("trench"))),
    "ridge": (1, 1, {"graysquadronbomber": 2, "greensquadronpilot": 2,
                     "scimitarsquadronpilot": 2, "baronoftheempire": 2}),
    "reactor": (2, 6, {"outerrimsmuggler": 1, "greensquadronpilot": 1, "redsquadronveteran": 2,
                       "patrolleader": 1, "stormsquadronace": 1, "sabersquadronace": 2}),
}


MAPS = {
    "dunes": ("dunes", (0, 1, {"graysquadronbomber": 2, "banditsquadronpilot": 2,
                              "scimitarsquadronpilot": 2, "obsidiansquadronpilot": 2})),
    "ridge": ("glacier", CASES["ridge"]),
    "asteroids": ("asteroids", (1, 3, {"outerrimsmuggler": 1, "redsquadronveteran": 2,
                                      "banditsquadronpilot": 1, "patrolleader": 1,
                                      "stormsquadronace": 1, "scimitarsquadronpilot": 2})),
    "bunker": ("forest", (2, 3, {"bluesquadronpilot": 2, "graysquadronbomber": 2,
                                "tempestsquadronpilot": 2, "scimitarsquadronpilot": 1,
                                "gammasquadronace": 1})),
}


def open_episode(page, episode, touch=False):
    if touch:
        page.touchscreen.tap(195, 530 + 114 * episode)
    else:
        click(page, 315 + 325 * episode, 535)
    page.wait_for_timeout(600)


def select(page, row, touch=False):
    if touch:
        page.touchscreen.tap(200, 330 + 66 * row)
    else:
        click(page, 800, 180 + 66 * row)
    page.wait_for_timeout(450)


def saved(page, slug):
    return page.evaluate("""slug => {
        const keys = Object.keys(localStorage)
            .filter(k => k.endsWith('.icesave') && k.includes('host-ai-') && k.includes('-' + slug + '-'));
        return keys.length === 1 ? localStorage.getItem(keys[0]).split(':')[1] : null;
    }""", slug)


def test(browser, url, renderer, out, touch, maps=False):
    out.mkdir(parents=True, exist_ok=True)
    size = (390, 844) if touch else (1280, 720)
    page = browser.new_page(viewport=dict(width=size[0], height=size[1]),
                            has_touch=touch, is_mobile=touch)
    page.add_init_script("""if (location.protocol==='http:' && !localStorage.length) {
        localStorage.setItem("icewing:v1:profile/settings.ron",
          "1:"+btoa('(seen_help:true,bot_pace:(manual:true),graphics:(preset:Low))'));
    }""")
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("console", lambda m: errors.append(m.text) if "panicked at" in m.text else None)
    page.on("response", lambda r: errors.append(r.status)
            if r.status >= 400 and r.url.startswith(url) else None)
    tap = page.touchscreen.tap if touch else lambda x, y: click(page, x, y)
    snapshots = {}
    try:
        missions = list(MAPS) if maps else (["reactor"] if touch else [*CASES, "trench"])
        for i, name in enumerate(missions):
            episode, row, pilots = MAPS[name][1] if maps else CASES[name]
            resume = name in snapshots
            page.goto(url + "play/?renderer=" + renderer)
            if touch:
                page.locator('[data-section="campaign"]').tap()
            else:
                launch_section(page, "campaign", "Low")
            page.locator("#launch").wait_for(state="hidden", timeout=90000)
            assert page.locator("#icewing").get_attribute("data-renderer") == renderer
            page.wait_for_timeout(1550)
            if maps:
                page.wait_for_function("""() => ['dawn', 'frost', 'canopy'].every(name =>
                    performance.getEntriesByType('resource').some(e =>
                        e.name.endsWith('/media/menu/' + name + '.png') && e.responseEnd > 0))""")
                assert page.evaluate("() => [6, 7, 8].every(i => icewingMenuImage(i, 2, 2)?.length === 16)")
            page.screenshot(path=out / f"{i}-gallery.png")
            open_episode(page, episode, touch)
            page.screenshot(path=out / f"{i}-list.png")
            select(page, row, touch)
            page.screenshot(path=out / f"{i}-selected.png")
            x, y = action(page, out / f"{i}-briefing.png")
            if not i and not touch:
                key(page, "Escape")
                select(page, row)
                action(page, out / "reopened.png")
                key(page, "Escape")
                key(page, "Escape")
                page.screenshot(path=out / "back-to-gallery.png")
                open_episode(page, episode)
                select(page, row)
                x, y = action(page, None)
            tap(x, y - 51 if resume else y)
            page.wait_for_timeout(800)
            acknowledge(page)
            if maps:
                page.wait_for_function("""file => performance.getEntriesByType('resource').some(
                    e => e.name.endsWith('/media/mats/' + file) && e.responseEnd > 0)""",
                    arg=f"ai-made-{MAPS[name][0]}.png", timeout=25000)
            page.wait_for_timeout(1700)
            page.screenshot(path=out / f"{i}-planning.png")
            data = saved(page, name)
            assert data, name
            save = base64.b64decode(data)
            assert b"rebelalliance" in save and b"galacticempire" in save, name
            assert sum(pilots.values()) == 8
            assert all(save.count(p.encode()) >= n for p, n in pilots.items()), name
            if maps:
                click(page, 325, 25)
                page.wait_for_timeout(550)
                page.screenshot(path=out / f"{i}-score.png")
            elif resume:
                assert data == snapshots[name], "Continue changed the saved game"
            elif not touch:
                undo(page)
                assert data == saved(page, name), "Undo changed initial formation"
                for _ in range(8):
                    key(page, "n")
                    if saved(page, name) != data:
                        break
                assert saved(page, name) != data, "AI never committed its first dial"
                snapshots[name] = saved(page, name)
            assert not errors, errors[:2]
            print(renderer, size, name, "resumed" if resume else "deployed", flush=True)
    except Exception:
        page.screenshot(path=out / "failure.png")
        print("Browser errors", errors[:3], flush=True)
        raise
    finally:
        page.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--output", type=Path, default=Path("scratch/trilogy"))
    cli.add_argument("--maps", action="store_true", help="Check all four additional mat textures")
    args = cli.parse_args()
    root = args.output / args.renderer
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            if args.maps:
                test(browser, server.url, args.renderer, root / "maps", False, maps=True)
            else:
                test(browser, server.url, args.renderer, root / "desktop", False)
                test(browser, server.url, args.renderer, root / "touch", True)
        finally:
            browser.close()
            server.shutdown()
