"""Pair two browser profiles via the real iroh transport and a simulated Nostr service.

Playwright intercepts both discovery URLs so the test cannot invite a stranger.
One relay refuses the search. The other exchanges only public advertisements.
By default both players use standard Quick match. Pass --battle endor for a
campaign or add --opponent-battle coruscant to check incompatible searches.
Use --host-browse to list a table, request it and check both assigned sides.
Only browser saves are compared, without writing any game data to disk.
"""
import argparse
import base64
import io
import json
import re
import time
from collections import Counter
from pathlib import Path
from threading import Thread

from PIL import Image
from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_campaign import BATTLES, ONLINE_BATTLES, action, agree_online, planning, wait_hull
from test_trilogy import CASES, open_episode, select
from test_join import click, launch_section
from test_pair import SAVE

if not __debug__:
    raise SystemExit("Run Python without -O so the browser checks are active.")


class Discovery:
    def __init__(self):
        self.listeners = {}
        self.refused = 0
        self.opened = 0
        self.peers = Counter()
        self.topics = set()
        self.modes = set()

    def connect(self, socket):
        self.opened += 1

        def message(raw):
            cmd, *args = json.loads(raw)
            if cmd == "REQ":
                if "nos.lol" in socket.url:
                    self.refused += 1
                    socket.send(json.dumps(["CLOSED", args[0], "auth-required: test"]))
                else:
                    self.listeners[socket] = args[0]
                    socket.send(json.dumps(["EOSE", args[0]]))
            elif cmd == "EVENT":
                event = args[0]
                # Check both relays, including an event sent before CLOSED arrives.
                # The selected battle must be exchanged only on the private stream.
                assert set(event) == {"kind", "id", "pubkey", "sig", "created_at", "tags", "content"}
                assert event["kind"] == 24571 and re.fullmatch("[a-f0-9]{64}", event["content"])
                assert not any(token in raw.lower() for token in ("icewing1", "matchqa", "campaign", *ONLINE_BATTLES))
                topic = event["tags"][0][1]
                assert re.fullmatch(r"icewing-match-v\d+-\d+-[a-f0-9]{64}", topic)
                mode = event["tags"][1][1]
                assert mode in ("Quick", "Host", "Browse")
                assert event["tags"] == [["t", topic], ["m", mode]]
                self.topics.add(topic)
                self.modes.add(mode)
                if socket not in self.listeners:
                    return
                self.peers[event["content"]] += 1
                socket.send(json.dumps(["OK", event["id"], True, ""]))
                for other, sub in list(self.listeners.items()):
                    other.send(json.dumps(["EVENT", sub, event]))
            elif cmd == "CLOSE":
                self.listeners.pop(socket, None)

        socket.on_close(lambda *_: self.listeners.pop(socket, None))
        socket.on_message(message)


def amber(page, left, right):
    img = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
    for y in range(220, 600, 3):
        run = 0
        for x in range(left, right):
            r, g, b = img.getpixel((x, y))
            run = run + 1 if r > 196 and 119 < g < 219 and b < 122 else 0
            if run >= 64:
                return x - 20, y + 12


def primary(page, label, left, right, seconds=45, row=0):
    # The egui canvas has no DOM buttons. Locate the solid amber top edge,
    # waiting for the dialog to settle after egui measures the new content.
    deadline = time.monotonic() + seconds
    last = None
    while time.monotonic() < deadline:
        page.wait_for_timeout(300)
        point = amber(page, left, right)
        if point and point == last:
            # Browse and Host are one and two rows below Quick in either menu.
            click(page, point[0], point[1] + row * 88)
            return
        last = point
    raise AssertionError(f"Could not click {label}")


def open_search(page, battle, output, renderer, mode):
    launch_section(page, "campaign" if battle else "public")
    page.locator("#launch").wait_for(state="hidden", timeout=120000)
    if battle:
        page.wait_for_timeout(1500)
        if battle in CASES:
            open_episode(page, CASES[battle][0])
            select(page, CASES[battle][1])
            _, y = action(page, output / "briefing.png" if output else None)
            click(page, 949, 720 - y - 8)
        else:
            index = list(BATTLES).index(battle)
            click(page, 315 + index * 325, 245)
            page.wait_for_timeout(450)
            # Header of the first-visit briefing at 1280×720, without a Solo save.
            click(page, 949, 168 + index * 8)
        page.wait_for_timeout(500)
    if output:
        page.screenshot(path=output / f"{renderer}-{battle or 'standard'}-{mode}.png")
    primary(page, mode, 620 if battle else 550, 850 if battle else 705,
            row=("Quick", "Browse", "Host").index(mode))
    page.wait_for_timeout(500)
    if output:
        page.screenshot(path=output / f"{renderer}-{battle or 'standard'}-{mode}-consent.png")


def listing(page):
    # A single listing has a wide secondary Request game button at the
    # right margin. The shorter Cancel button stays below and to its right.
    image = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
    for y in range(310, 460):
        if all(max(abs(c - ref) for c, ref in zip(image.getpixel((x, y)), (28, 40, 58))) < 5
               for x in range(762, 850, 5)):
            return y + 9


def request_table(page, output):
    deadline = time.monotonic() + 60
    page.mouse.move(50, 50)
    while time.monotonic() < deadline:
        page.wait_for_timeout(400)
        if y := listing(page):
            if output:
                page.screenshot(path=output / "listing.png")
            click(page, 804, y)
            return
    if output:
        page.screenshot(path=output / "no-table.png")
    raise AssertionError("The host did not appear under Public games")


def incompatible(pages, discovery, hosted):
    # Keep both searches active for at least one full advertisement refresh.
    # An offer itself would be a fault, even if nobody clicked Accept.
    deadline = time.monotonic() + 55
    pages[1].mouse.move(50, 50)
    while time.monotonic() < deadline:
        if hosted:
            assert listing(pages[1]) is None, "A table for another battle was listed"
        for page in pages:
            assert amber(page, 382, 557) is None, "Unexpected offer for two different battles"
            assert not page.evaluate(SAVE), "Incompatible searches started a session"
        if len(discovery.peers) == 2 and min(discovery.peers.values()) >= 2:
            assert len(discovery.listeners) == 2, "Both searches should still be active"
            return
        pages[0].wait_for_timeout(400)
    raise AssertionError("Did not observe two active, refreshing searches")


def agreed(pages, battle, hosted):
    # Both the initial table and Planning precede the game clock. This lets
    # us compare the entire serialized save, including its metadata.
    if battle:
        agree_online(pages, battle)
    names = []
    for page in pages:
        page.wait_for_function(SAVE, timeout=60000)
        if battle:
            wait_hull(page, battle)
        keys = page.evaluate("""() => Object.keys(localStorage)
            .filter(k => k.endsWith('.icesave')).map(k => k.split('/').pop())""")
        assert len(keys) == 1, "Expected one save per browser"
        names.append(keys[0])
    guest, host = sorted(names)
    assert guest.startswith("guest-") and host.startswith("host-"), "Expected a host and a guest"
    if hosted:
        assert names == [host, guest], "The player listing a table must be the host"
    if battle:
        assert host.startswith(f"host-online-{battle}-"), "Expected an online campaign host"
    else:
        assert not host.startswith(("host-online-", "host-ai-")), "Expected an ordinary host"
    pages[0].wait_for_timeout(2000)
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        left, right = [base64.b64decode(p.evaluate(SAVE), validate=True) for p in pages]
        if left and left == right and (not battle or planning(left)):
            return len(left)
        pages[0].wait_for_timeout(300)
    raise AssertionError("The browsers produced different saves")


def check(pw, url, args):
    discovery = Discovery()
    pages, errors = [], []
    battles = (args.battle, args.opponent_battle or args.battle)
    renderers = (args.renderer,) * 2 if args.renderer else ("webgl2", "webgpu")
    modes = ("Host", "Browse") if args.host_browse else ("Quick", "Quick")
    for i, (renderer, battle, mode) in enumerate(zip(renderers, battles, modes)):
        browser = launch_browser(pw, renderer=renderer)
        ctx = browser.new_context(viewport=dict(width=1280, height=720))
        ctx.route_web_socket(re.compile(r"^wss?://(nos\.lol|offchain\.pub)([/:?]|$)"), discovery.connect)
        ctx.add_init_script(f"""if (location.protocol === 'http:') localStorage.setItem(
            'icewing:v1:profile/settings.ron',
            '1:' + btoa('(player_name:"MatchQA{i}",seen_help:true,graphics:(preset:Low))'));""")
        page = ctx.new_page()
        pages.append(page)
        page.on("pageerror", lambda _: errors.append("JavaScript error"))
        page.on("console", lambda msg: errors.append("WASM panic") if "panicked at" in msg.text else None)
        page.goto(url + "play/?renderer=" + renderer)
        open_search(page, battle, args.output, renderer, mode)
        assert page.locator("#icewing").get_attribute("data-renderer") == renderer
        assert discovery.opened == 0, "Discovery started without consent"
    for page, mode in zip(pages, modes):
        primary(page, f"Confirm {mode}", 668, 908)
    if battles[0] != battles[1]:
        incompatible(pages, discovery, args.host_browse)
        result = "Different battles stayed in search without an offer"
    else:
        if args.host_browse:
            request_table(pages[1], args.output)
        for page in pages:
            primary(page, "Accept", 382, 557, seconds=60)
        length = agreed(pages, args.battle, args.host_browse)
        assert not discovery.listeners, "Discovery still active after matching"
        result = f"{args.battle or 'standard'} matched, identical browser saves ({length} bytes)"
        if args.battle:
            result += ", both full squads on each client"
    assert not errors, errors[:2]
    assert discovery.refused >= 2 and len(discovery.peers) == 2
    assert len(discovery.topics) == 1, "Public discovery must use the same topic for every battle"
    assert discovery.modes == set(modes)
    print(" + ".join(renderers), "/".join(modes), result, "with one simulated discovery relay available.", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--site", type=Path, default=Path("dist/web"))
    parser.add_argument("--battle", type=str.lower, choices=ONLINE_BATTLES, help="Campaign battle for both players")
    parser.add_argument("--host-browse", action="store_true", help="List and request a table instead of Quick")
    parser.add_argument("--opponent-battle", type=str.lower, choices=ONLINE_BATTLES,
                        help="Override the second choice to check incompatible searches")
    parser.add_argument("--renderer", choices=("webgl2", "webgpu"),
                        help="Force both browsers to use this renderer, otherwise use one of each")
    parser.add_argument("--output", type=Path, help="Optional menu and consent screenshots")
    args = parser.parse_args()
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            check(pw, server.url, args)
        finally:
            server.shutdown()
