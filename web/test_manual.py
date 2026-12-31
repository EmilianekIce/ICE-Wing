"""Review, commit and reverse one manual batch from two private browser profiles.

Uses the test_pair fixtures, a real iroh connection and the standard 1280×720
software-rendered table. The log stays private in a temporary directory.
"""
import argparse
import base64
import subprocess
import tempfile
import time
from pathlib import Path
from threading import Thread
from types import SimpleNamespace

from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser
from support import acknowledge
from test_join import click
from test_pair import SAVE, connect, place_squad, player


def verify(pw, url, cli, tmp):
    errors = []
    players = {}
    for role, renderer in (("host", "webgl2"), ("guest", "webgpu")):
        browser = launch_browser(pw, renderer=renderer)
        settings = SimpleNamespace(renderer=renderer, preset="Low")
        players[role] = player(browser, url, settings, role, errors)
    host, guest = players.values()
    connect(host, guest)
    place_squad(host, "rebels")
    place_squad(guest, "empire")
    for page in players.values():
        page.wait_for_function(f"""() => {{
            const data = atob(({SAVE})());
            return data.includes('Rebel patrol') && data.includes('Imperial patrol');
        }}""", timeout=45000)
    for page in players.values():
        acknowledge(page)

    def replay(role):
        path = tmp / f"{role}.icesave"
        path.write_bytes(base64.b64decode(players[role].evaluate(SAVE)))
        return subprocess.check_output([cli, "replay", path]).splitlines()

    def check_logs(seq, expected=None):
        deadline = time.monotonic() + 15
        prefix = f"seq={seq} hash=".encode()
        while True:
            left, right = replay("host"), replay("guest")
            if left[-1].startswith(prefix) and left[-1] == right[-1]:
                assert left[1:] == right[1:], "Different player logs"
                if expected is not None:
                    assert left[-1] == expected, "The first vote changed the state"
                assert not errors, errors[:1]
                return left
            if time.monotonic() >= deadline:
                raise AssertionError(f"Expected matching replays at seq={seq}")
            host.wait_for_timeout(300)

    def press(page, x, y):
        page.bring_to_front()
        click(page, x, y)
        page.wait_for_timeout(950)

    host.wait_for_timeout(1750)
    press(host, 640, 340)  # Chance Engagement
    before = check_logs(5)[-1]
    press(host, 1084, 24)  # Manual
    press(host, 360, 667)  # Biggs
    press(host, 470, 517)  # Tokens
    press(host, 370, 595)  # Focus +
    press(host, 1008, 25)  # Pass control
    press(guest, 369, 100)  # Same opponent ship
    press(guest, 469, 516)
    press(guest, 453, 595)  # Evade +
    press(guest, 1231, 25)  # Review
    press(host, 603, 488)
    check_logs(5, before)
    press(guest, 603, 488)
    committed = check_logs(6)
    event = committed[-2]
    assert b"ManualApplied" in event and b"reversed: None" in event
    assert b"player: Host, op: ChangeToken { ship: 3, token: Focus, delta: 1" in event
    assert b"player: Guest, op: ChangeToken { ship: 3, token: Evade, delta: 1" in event
    press(host, 996, 26)  # Reverse
    press(guest, 460, 490)
    check_logs(6, committed[-1])
    press(host, 460, 490)
    assert b"reversed: Some(6)" in check_logs(7)[-2]
    print("WebGL 2 and WebGPU agreed on both edits, both votes and the reversal.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--site", type=Path, default=Path("dist/web"))
    parser.add_argument("--cli", type=Path, required=True)
    args = parser.parse_args()
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw, tempfile.TemporaryDirectory() as tmp:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            verify(pw, server.url, args.cli, Path(tmp))
        finally:
            server.shutdown()
