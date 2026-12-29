"""Time a real browser guest against a native CLI host through the iroh relays.

Use only a synthetic save. The host and browser need matching card data.
The host runs locally, but the game traffic goes through the public relay.
"""
import argparse
import base64
import json
import statistics
import subprocess
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright

from serve import Preview, StaticSite
from smoke import launch_browser


@contextmanager
def host(args, root):
    ticket = root / "invite"
    cmd = [args.cli.resolve(), "host", "--name", "HostQA", "--quiet", "--offline",
           "--pack", args.pack.resolve(), "--data-dir", root / "data",
           "--save", root / "host.icesave", "--ticket-file", ticket]
    if args.save:
        cmd += ["--load", args.save.resolve()]
    with subprocess.Popen(cmd, cwd=root, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0)) as proc:
        try:
            deadline = time.monotonic() + 30
            while not ticket.exists() or not ticket.stat().st_size:
                if proc.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("The host did not create an invitation")
                time.sleep(.1)
            yield ticket.read_text().strip(), proc
        finally:
            if proc.poll() is None:
                try:
                    proc.communicate(b"/quit\n", timeout=5)
                except subprocess.TimeoutExpired:
                    proc.terminate()


# Measure from Enter to the first guest autosave containing the confirmed chat
# entry. During a match the clock can trigger unrelated writes, so check the
# unique text as well. Never log invitations, endpoint keys or save contents.
TIMER = """
if (location.protocol === 'http:') {
    localStorage.setItem('icewing:v1:profile/settings.ron',
        '1:' + btoa('(player_name:"GuestQA",seen_help:true,graphics:(preset:Low))'));
    window.timings = [];
    window.synced = false;
    let start;
    addEventListener('keydown', e => {
        if (e.key === 'Enter') start = performance.now();
    }, true);
    const write = Storage.prototype.setItem;
    Storage.prototype.setItem = function(key, value) {
        write.call(this, key, value);
        if (key.endsWith('.icesave') && window.marker) {
            const end = performance.now();
            if (atob(value.split(':')[1]).includes(window.marker)) {
                if (window.synced) timings.push(Math.round(end - start));
                window.synced = true;
                window.marker = null;
            }
        }
    };
}
"""


def click(page, x, y):
    page.mouse.move(x, y)
    page.wait_for_timeout(150)
    page.mouse.click(x, y, delay=120)
    page.wait_for_timeout(200)


def launch_section(page, section, preset=None):
    """Choose a mode in the launcher before the WebAssembly download."""
    if page.locator("button[data-section]").count():
        if preset:
            page.locator("#graphics").click()
            page.locator("#quality").select_option(preset.lower())
        page.locator(f'button[data-section="{section}"]').click()
        return
    # Keep the timing probes usable against builds with the old launcher.
    page.locator("#key").wait_for()
    if preset and page.locator("#quality").count():
        page.locator("#quality").select_option(preset.lower())
        page.locator("#play").click()
    else:
        page.keyboard.press("Enter")


# Both private-game probes use the same 1280 × 720 canvas.
INVITE_FIELD = (552, 436)
JOIN_BUTTON = (640, 484)


def join(page, url, ticket, args, run):
    page.goto(url + "play/" + ("?renderer=webgl2" if args.renderer == "webgl2" else ""))
    launch_section(page, "private")
    page.locator("#launch").wait_for(state="hidden", timeout=90000)
    selected = page.locator("#icewing").get_attribute("data-renderer")
    assert selected == args.renderer, (selected, args.renderer)
    page.wait_for_timeout(1300)
    click(page, *INVITE_FIELD)
    page.evaluate("t => navigator.clipboard.writeText(t)", ticket)
    page.keyboard.press("Control+v")
    page.wait_for_timeout(500)
    page.mouse.move(*JOIN_BUTTON)
    page.wait_for_timeout(150)
    page.mouse.down()
    page.wait_for_timeout(100)
    page.evaluate("text => { window.marker = text; }", f"hostsync{run}x")
    start = time.monotonic()
    page.mouse.up()
    page.wait_for_function("window.synced", timeout=45000)
    sync_ms = round((time.monotonic() - start) * 1000)
    # Let the table and optional ship models load before timing input.
    page.wait_for_timeout(4000)
    click(page, 35, 686)
    page.wait_for_timeout(500)
    click(page, 85, 688)
    for i in range(args.samples):
        marker = f"qa{run}x{i:03d}z"
        page.evaluate("text => { window.marker = text; }", marker)
        page.keyboard.type(marker, delay=55)
        page.keyboard.press("Enter", delay=80)
        page.wait_for_function("window.marker === null", timeout=15000)
        page.wait_for_timeout(300)
    timings = page.evaluate("timings")
    assert len(timings) == args.samples, timings
    print(json.dumps(dict(run=run, sync_ms=sync_ms, ack_ms=timings,
                          median_ms=statistics.median(timings))), flush=True)


def check(browser, url, args, root, ticket, proc):
    context = browser.new_context(viewport=dict(width=1280, height=720),
                                  permissions=["clipboard-read", "clipboard-write"])
    context.add_init_script(TIMER)
    page = context.new_page()
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    for run in range(2):
        # A returning guest can save its previous state before receiving any
        # packets. Only count the new host entry created while it was away.
        proc.stdin.write(f"hostsync{run}x\n".encode())
        proc.stdin.flush()
        join(page, url, ticket, args, run)
        data = page.evaluate("""Object.entries(localStorage)
            .find(([key]) => key.endsWith('.icesave'))[1].split(':')[1]""")
        (root / "guest.icesave").write_bytes(base64.b64decode(data))
        hashes = [subprocess.check_output([args.cli, "hash", root / f"{side}.icesave"])
                  for side in ("host", "guest")]
        assert hashes[0] == hashes[1], "Different game states after replay"
        assert not errors, errors[:2]
        page.goto("about:blank")
    context.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--cli", type=Path, required=True)
    cli.add_argument("--pack", type=Path, required=True)
    cli.add_argument("--save", type=Path, help="Optional synthetic host save with a live game")
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--samples", type=int, default=5)
    args = cli.parse_args()
    if args.samples < 1:
        cli.error("--samples must be positive")
    StaticSite.log_message = lambda *args: None
    with tempfile.TemporaryDirectory() as work, Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            with host(args, Path(work)) as (ticket, proc):
                check(browser, server.url, args, Path(work), ticket, proc)
        finally:
            browser.close()
            server.shutdown()
