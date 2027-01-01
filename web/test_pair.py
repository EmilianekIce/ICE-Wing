"""Play setup on two isolated browser profiles through the public iroh relay.

Requires Playwright Chromium, Pillow and icewing-cli. Both renderers share the
same machine. Draw intervals measure CPU submission cadence on SwiftShader.
Chat timings end when the sender saves a confirmed entry, including processing.
"""
import argparse
import base64
import io
import json
import math
import statistics
import subprocess
import tempfile
import time
from pathlib import Path
from threading import Thread

from PIL import Image, ImageChops, ImageStat
from playwright.sync_api import sync_playwright

from bench import PROBE, report, wait_ready
from serve import Preview, StaticSite
from smoke import launch_browser
from support import acknowledge
from test_join import INVITE_FIELD, JOIN_BUTTON, click, launch_section


SQUADS = Path(__file__).resolve().parents[1] / "docs" / "scripts"
SAVE = """() => Object.entries(localStorage)
    .find(([key]) => key.endsWith('.icesave'))?.[1].split(':')[1]"""

# Keep the saved compact layout used by the coordinate-based pair tests.
# Measure local input to confirmed autosave, then the next canvas submission.
# The setup clock is stopped during mission selection and the opening roll.
# For chat, wait for the unique text instead of counting unrelated saves.
TIMING = """
if (location.protocol === 'http:') {
    localStorage.setItem('icewing:v1:profile/settings.ron',
        '1:' + btoa('(player_name:"PLAYER",seen_help:true,show_journal:false,layout:(),ui_scale_pct:0,graphics:(preset:PRESET))'));
    addEventListener('keydown', e => {
        if (e.key === 'Enter' && window.marker) window.start = performance.now();
    }, true);
    addEventListener('pointerup', () => {
        if (window.marker === '') window.start = performance.now();
    }, true);
    const write = Storage.prototype.setItem;
    Storage.prototype.setItem = function(key, value) {
        write.call(this, key, value);
        if (!key.endsWith('.icesave') || window.marker == null || !window.start) return;
        const end = performance.now();
        if (!window.marker || atob(value.split(':')[1]).includes(window.marker)) {
            window.confirmed = end;
            window.marker = null;
        }
    };
}
"""


def player(browser, url, args, role, errors):
    context = browser.new_context(viewport=dict(width=1280, height=720),
                                  permissions=["clipboard-read", "clipboard-write"])
    context.add_init_script(PROBE.replace("RENDERER", json.dumps(args.renderer)))
    context.add_init_script(TIMING.replace("PLAYER", role.title() + "QA")
                            .replace("PRESET", args.preset))
    page = context.new_page()
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("response", lambda r: errors.append(f"{role}: HTTP {r.status} {r.url}")
            if r.status >= 400 and r.url.startswith(url) else None)
    page.goto(url + "play/" + ("?renderer=webgl2" if args.renderer == "webgl2" else ""))
    launch_section(page, "private", args.preset)
    wait_ready(page, args.renderer)
    page.evaluate("""() => {
        const canvas = document.querySelector('#icewing');
        window.buffers = [];
        function record() {
            const size = canvas.width + 'x' + canvas.height;
            if (size !== buffers.at(-1)) buffers.push(size);
        }
        record();
        new MutationObserver(record).observe(canvas, {attributeFilter: ['width', 'height']});
    }""")
    page.wait_for_timeout(1600)
    return page


def paste(page, text):
    page.evaluate("t => navigator.clipboard.writeText(t)", text)
    page.keyboard.press("Control+v")
    page.wait_for_timeout(650)


def wide(page):
    # At native 1280x720 the side panel is expanded. At the reduced
    # software resolution it collapses to a rail and recenters the prompts.
    return page.evaluate("!icewingSoftware() || icewing.height >= 720")


def connect(host, guest):
    host.bring_to_front()
    click(host, 640, 326)
    # Creating the relay ticket can take several seconds on a cold startup.
    deadline = time.monotonic() + 30
    while True:
        host.wait_for_timeout(1000)
        x, y = (640, 489) if wide(host) else (530, 505)
        click(host, x, y)
        ticket = host.evaluate("navigator.clipboard.readText()")
        if ticket.startswith("icewing1"):
            break
        if time.monotonic() > deadline:
            raise RuntimeError("The host did not copy an invitation")
    guest.bring_to_front()
    click(guest, *INVITE_FIELD)
    paste(guest, ticket)
    guest.mouse.move(*JOIN_BUTTON)
    guest.mouse.down()
    guest.wait_for_timeout(120)
    start = time.monotonic()
    guest.mouse.up()
    guest.wait_for_function(SAVE, timeout=45000)
    print(json.dumps(dict(join_ms=round((time.monotonic() - start) * 1000))), flush=True)
    guest.wait_for_timeout(1500)


def place_squad(page, squad):
    page.bring_to_front()
    x, y = (640, 569) if wide(page) else (515, 592)
    click(page, x, y)
    click(page, 415, 294)
    paste(page, (SQUADS / f"yasb-{squad}.txt").read_text("utf8").strip())
    # In the expanded layout both lists fit, so the button sits lower
    # for the six-ship squad than for the four-ship one.
    y = 620 if squad == "rebels" else 651
    click(page, 390, y if wide(page) else 642)


def frames(players, scene=None):
    for role, page in players.items():
        draws = page.evaluate("drawFrames.splice(0)")
        if not scene:
            continue
        if len(draws) < 3:
            raise RuntimeError(f"No continuous rendering by {role} during {scene}")
        intervals = [b["ms"] - a["ms"] for a, b in zip(draws, draws[1:])]
        report(f"{role}-{scene}", 1, intervals, sum(f["calls"] for f in draws))


def rotate(page, seconds):
    # Verify a real camera movement without taking screenshots during sampling.
    def mat():
        png = page.screenshot(clip=dict(x=410, y=225, width=450, height=360))
        return Image.open(io.BytesIO(png)).convert("L").resize((96, 96))

    page.bring_to_front()
    page.mouse.move(640, 350)
    before = mat()
    page.mouse.down(button="right")
    page.mouse.move(760, 350, steps=8)
    page.wait_for_timeout(400)
    if ImageStat.Stat(ImageChops.difference(before, mat())).mean[0] < 2:
        raise RuntimeError("The right drag did not move the camera")
    page.evaluate("drawFrames.length = 0")
    start = time.monotonic()
    while (elapsed := time.monotonic() - start) < seconds:
        page.mouse.move(640 + 120 * math.cos(3 * elapsed), 350 + 55 * math.sin(4 * elapsed))
        page.wait_for_timeout(12)
    page.mouse.up(button="right")
    page.keyboard.press("Space")


def time_action(page, trigger, marker=""):
    page.evaluate("s => { window.start = null; window.marker = s; }", marker)
    trigger()
    result = page.wait_for_function("""() => {
        if (window.marker !== null) return;
        const next = drawFrames.find(f => f.ms >= window.confirmed);
        if (next) return {
            ack_ms: Math.round(window.confirmed - window.start),
            draw_ms: Math.round(next.ms - window.start),
        };
    }""", timeout=15000)
    return result.json_value()


def chat(role, page, samples):
    page.bring_to_front()
    if not wide(page):
        click(page, 35, 686)
    click(page, 85, 688)
    times = []
    for i in range(samples):
        marker = f"{role}x{i:03d}z"
        page.keyboard.type(marker, delay=55)
        timing = time_action(page, lambda: page.keyboard.press("Enter", delay=80), marker)
        times.append(timing["ack_ms"])
        page.wait_for_timeout(250)
    print(json.dumps(dict(role=role, ack_ms=times, median_ms=statistics.median(times))), flush=True)


def check(browser, url, args):
    print(json.dumps(dict(chromium=browser.version, renderer=args.renderer,
                          preset=args.preset, samples=args.samples, seconds=args.seconds)), flush=True)
    errors = []
    players = {role: player(browser, url, args, role, errors) for role in ("host", "guest")}
    host, guest = players.values()
    connect(host, guest)
    place_squad(host, "rebels")
    frames(players)
    place_squad(guest, "empire")
    for page in players.values():
        page.wait_for_function(f"""() => {{
            const data = atob(({SAVE})());
            return data.includes('Rebel patrol') && data.includes('Imperial patrol');
        }}""")
    for page in players.values():
        acknowledge(page)
    host.bring_to_front()
    host.wait_for_timeout(1800)
    mission = time_action(host, lambda: click(host, 640, 332))  # Chance Engagement
    print(json.dumps(dict(role="host", action="mission", **mission)), flush=True)
    host.wait_for_timeout(3000)
    frames(players, "setup")
    host.wait_for_timeout(args.seconds * 1000)
    frames(players, "still")
    for role, page in players.items():
        rotate(page, args.seconds)
        frames({role: page}, "rotate")
        page.wait_for_timeout(700)
    frames(players)
    for role, page in players.items():
        chat(role, page, args.samples)
    frames(players, "chat")
    roll = time_action(guest, lambda: click(guest, 1200, 25))
    print(json.dumps(dict(role="guest", action="roll-commit", **roll)), flush=True)
    guest.wait_for_timeout(4500)
    frames(players, "roll")
    assert not errors, errors[:2]
    with tempfile.TemporaryDirectory() as work:
        hashes = []
        for role, page in players.items():
            print(json.dumps(dict(role=role, buffers=page.evaluate("buffers"))), flush=True)
            path = Path(work) / f"{role}.icesave"
            path.write_bytes(base64.b64decode(page.evaluate(SAVE)))
            replay = subprocess.check_output([args.cli, "replay", path])
            assert b"ChanceEngagement" in replay and b"FirstPlayerRolled" in replay, role
            hashes.append(replay.splitlines()[-1])
        assert hashes[0].startswith(b"seq=") and hashes[0] == hashes[1], "Different replays"
        print(hashes[0].decode(), flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--cli", type=Path, required=True)
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--preset", choices=("Auto", "Low", "Potato", "Medium", "High"), default="Auto")
    cli.add_argument("--samples", type=int, default=3, help="Messages from each player")
    cli.add_argument("--seconds", type=float, default=6, help="Duration of each camera test")
    args = cli.parse_args()
    if args.samples < 1 or args.seconds < 1:
        cli.error("Use positive sample count and durations of at least one second")
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            check(browser, server.url, args)
        finally:
            browser.close()
            server.shutdown()
