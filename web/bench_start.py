"""Time a fresh /play/ visit through the first visible game frame in Chromium."""
import argparse
import json
from pathlib import Path
from statistics import median
from threading import Thread

from playwright.sync_api import sync_playwright

from bench import PROBE, wait_ready
from serve import Preview, StaticSite
from smoke import launch_browser


TIMING = """
window.times = {};
for (const name of ["compileStreaming", "instantiate"]) {
    const original = WebAssembly[name];
    WebAssembly[name] = async function(...args) {
        const result = await original.apply(this, args);
        times[name] = performance.now();
        return result;
    };
}
window.addEventListener("keydown", e => {
    if (e.key === "Enter") times.enter = performance.now();
}, {capture: true, once: true});
document.addEventListener("DOMContentLoaded", () => {
    const launch = document.querySelector("#launch");
    times.menu = performance.now();
    new MutationObserver(() => {
        if (launch.hidden) times.reveal = performance.now();
    }).observe(launch, {attributes: true, attributeFilter: ["hidden"]});
});
"""


def measure(browser, url, renderer, delay, mbps):
    # Each visit gets its own profile, including a fresh HTTP cache.
    page = browser.new_page(viewport={"width": 1280, "height": 720})
    errors = []
    page.on("pageerror", lambda e: errors.append(str(e)))
    page.add_init_script("const RENDERER = " + json.dumps(renderer) + ";\n" + PROBE + TIMING)
    if mbps:
        cdp = page.context.new_cdp_session(page)
        cdp.send("Network.enable")
        cdp.send("Network.emulateNetworkConditions", dict(
            offline=False, latency=30, downloadThroughput=mbps * 125000, uploadThroughput=-1))
    try:
        page.goto(url + "play/" + ("?renderer=webgl2" if renderer == "webgl2" else ""),
                  wait_until="domcontentloaded")
        # Measure the pause from DOM readiness, even if a Playwright locator
        # would wait longer for other resource requests to settle.
        if delay:
            page.wait_for_function("""ms => times.menu && !document.querySelector('#key').hidden &&
                performance.now() >= times.menu + ms""", arg=delay)
        page.keyboard.press("Enter")
        wait_ready(page, renderer)
        page.wait_for_function("() => times.reveal && drawFrames.at(-1)?.ms >= times.reveal")
        result = page.evaluate("""() => {
            const requests = performance.getEntriesByType("resource")
                .filter(r => /client-[a-f0-9]+[.]bin$/.test(r.name));
            const visible = drawFrames.find(f => f.ms >= times.reveal).ms;
            return {requests: requests.length, fetch: requests[0].startTime, ...times,
                    visible, fromMenu: visible - times.menu, wait: visible - times.enter,
                    bytes: requests[0].encodedBodySize};
        }""")
        assert not errors, errors[:3]
        assert result["requests"] == 1, result
        return {k: round(v) for k, v in result.items()}
    finally:
        page.context.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--delay", type=int, default=3000, help="Milliseconds in the launcher before Enter")
    cli.add_argument("--mbps", type=float, default=0, help="Simulate this download rate and 30 ms latency")
    cli.add_argument("--runs", type=int, default=3)
    args = cli.parse_args()
    if args.delay < 0 or args.mbps < 0 or args.runs < 1:
        cli.error("Use a nonnegative delay and network rate and at least one run")
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            waits, totals = [], []
            for _ in range(args.runs):
                timing = measure(browser, server.url, args.renderer, args.delay, args.mbps)
                print(json.dumps(timing), flush=True)
                waits.append(timing["wait"])
                totals.append(timing["fromMenu"])
            print(f"{args.renderer} · median menu to visible draw: {median(totals)} ms")
            print(f"{args.renderer} · median Enter to visible draw: {median(waits)} ms")
        finally:
            browser.close()
            server.shutdown()
