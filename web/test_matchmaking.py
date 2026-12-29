"""Pair two browser profiles via the real iroh transport and a simulated Nostr service.

Playwright intercepts both discovery URLs so the test cannot invite a stranger.
One relay refuses the search. Check that the other relay is sufficient and
neither the public events nor the test output expose game invitations.
"""
import argparse
import base64
import io
import json
import re
import subprocess
import tempfile
import time
from pathlib import Path
from threading import Thread

from PIL import Image
from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from test_join import click, launch_section
from test_pair import SAVE


class Discovery:
    def __init__(self):
        self.listeners = {}
        self.refused = 0
        self.opened = 0
        self.peers = set()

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
            elif cmd == "EVENT" and socket in self.listeners:
                event = args[0]
                assert event["kind"] == 24571 and re.fullmatch("[a-f0-9]{64}", event["content"])
                assert "icewing1" not in raw and "MatchQA" not in raw
                self.peers.add(event["content"])
                socket.send(json.dumps(["OK", event["id"], True, ""]))
                for other, sub in list(self.listeners.items()):
                    other.send(json.dumps(["EVENT", sub, event]))
            elif cmd == "CLOSE":
                self.listeners.pop(socket, None)

        socket.on_close(lambda *_: self.listeners.pop(socket, None))
        socket.on_message(message)


def primary(page, label, left, right, seconds=45):
    # The egui canvas has no DOM buttons. Locate the solid amber top edge,
    # waiting for the dialog to settle after egui measures the new content.
    deadline = time.monotonic() + seconds
    last = None
    while time.monotonic() < deadline:
        page.wait_for_timeout(300)
        img = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
        for y in range(220, 600, 3):
            run = 0
            for x in range(left, right):
                r, g, b = img.getpixel((x, y))
                run = run + 1 if r > 196 and 119 < g < 219 and b < 122 else 0
                if run >= 64:
                    point = (x - 20, y + 12)
                    if point == last:
                        click(page, *point)
                        return
                    last = point
                    break
            else:
                continue
            break
    raise AssertionError(f"Could not click {label}")


def check(pw, url, cli, root):
    discovery = Discovery()
    pages, errors = [], []
    for i, renderer in enumerate(("webgl2", "webgpu")):
        browser = launch_browser(pw, renderer=renderer)
        ctx = browser.new_context(viewport=dict(width=1280, height=720))
        ctx.route_web_socket(re.compile(r"^wss://(nos\.lol|offchain\.pub)/?$"), discovery.connect)
        ctx.add_init_script(f"""if (location.protocol === 'http:') localStorage.setItem(
            'icewing:v1:profile/settings.ron',
            '1:' + btoa('(player_name:"MatchQA{i}",seen_help:true,graphics:(preset:Low))'));""")
        page = ctx.new_page()
        pages.append(page)
        page.on("pageerror", lambda e: errors.append(str(e)))
        page.goto(url + "play/?renderer=" + renderer)
        launch_section(page, "public")
        page.locator("#launch").wait_for(state="hidden", timeout=120000)
        assert page.locator("#icewing").get_attribute("data-renderer") == renderer
        primary(page, "Quick match", 550, 705)
        page.wait_for_timeout(500)
        assert discovery.opened == 0, "Discovery started without consent"
    for page in pages:
        primary(page, "Find a match", 668, 908)
    for page in pages:
        primary(page, "Accept", 382, 557, seconds=60)
    for page in pages:
        page.wait_for_function(SAVE, timeout=60000)
    pages[0].wait_for_timeout(3000)
    hashes = []
    for i, page in enumerate(pages):
        path = root / f"player-{i}.icesave"
        path.write_bytes(base64.b64decode(page.evaluate(SAVE)))
        hashes.append(subprocess.check_output([cli, "hash", path]))
    assert hashes[0] == hashes[1], "Different game states after replay"
    assert not errors, errors[:2]
    assert discovery.refused >= 2 and len(discovery.peers) == 2
    assert not discovery.listeners, "Discovery still active after matching"
    print("WebGL 2 and WebGPU matched with one relay available. Both replays agree.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--site", type=Path, default=Path("dist/web"))
    parser.add_argument("--cli", type=Path, required=True)
    args = parser.parse_args()
    StaticSite.log_message = lambda *args: None
    with tempfile.TemporaryDirectory() as work, Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            check(pw, server.url, args.cli, Path(work))
        finally:
            server.shutdown()
