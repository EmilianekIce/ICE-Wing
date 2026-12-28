"""Measure draw cadence on Chromium SwiftShader, using a local replay.

Requires Playwright Chromium and Pillow. Use the same synthetic save for both
builds, with both squads' first pilots still flying at the last replay step.
"""
import argparse
import base64
import hashlib
import io
import json
import math
import statistics
import time
from pathlib import Path
from threading import Thread

from PIL import Image, ImageChops, ImageStat
from playwright.sync_api import sync_playwright
from serve import Preview, StaticSite
from smoke import launch_browser


# Count frames with WebGL draws or a WebGPU texture acquisition on the game canvas.
# This measures CPU submission cadence, not GPU completion or display scanout.
PROBE = """if (RENDERER === "webgl2" || window.GPUCanvasContext) {
    window.drawFrames = [];
    window.drawSizes = [];
    let frame;
    const gpu = RENDERER === "webgpu";
    const target = gpu ? GPUCanvasContext.prototype : WebGL2RenderingContext.prototype;
    const ops = gpu ? ["getCurrentTexture"] :
        ["drawArrays", "drawElements", "drawArraysInstanced", "drawElementsInstanced"];
    for (const op of ops) {
        const original = target[op];
        target[op] = function(...args) {
            if (this.canvas.id === "icewing") {
                if (!frame) {
                    const size = this.canvas.width + "×" + this.canvas.height;
                    if (drawSizes.at(-1) !== size) drawSizes.push(size);
                    frame = {ms: performance.now(), calls: 0};
                    drawFrames.push(frame);
                    window.gameContext = this;
                    requestAnimationFrame(() => { frame = null; });
                }
                frame.calls++;
            }
            return original.apply(this, args);
        };
    }
}"""


def wait_ready(page, renderer):
    page.wait_for_function("() => document.querySelector('#launch').hidden && drawFrames.length > 0",
                           timeout=90000)
    if page.locator("#icewing").get_attribute("data-renderer") != renderer:
        raise RuntimeError(f"Expected the {renderer} client")


def open_replay(context, url, data, renderer):
    page = context.new_page()
    page.goto(url + "play/" + ("?renderer=webgl2" if renderer == "webgl2" else ""))
    page.locator("#key").wait_for()
    page.keyboard.press("Enter")
    # The popup inherits the *selected* renderer, which is unset before Enter.
    wait_ready(page, renderer)
    with page.expect_popup() as popup:
        page.evaluate("""bytes => {
            const path = "profile/saves/host-bench.icesave";
            localStorage.setItem("icewing:v1:" + path, "1:" + bytes);
            if (!icewingWatch(path, false)) throw Error("Could not open observer");
        }""", base64.b64encode(data).decode())
    viewer = popup.value
    wait_ready(viewer, renderer)
    page.goto("about:blank")  # Do not benchmark a second active renderer in the background.
    viewer.bring_to_front()
    viewer.keyboard.press("End")  # Pause the replay at the final state.
    viewer.wait_for_function("""() => performance.getEntriesByType("resource")
        .some(r => r.name.includes("/media/ships/") && r.name.endsWith(".glb"))""")
    return viewer


def camera(page, step):
    # At 1280x720 these are the two top pilot cards. Click to follow at 2.45x.
    if step == 2:
        page.keyboard.press("Escape")
    else:
        page.mouse.click(160 if step == 0 else 1120, 115, delay=80)


def check_motion(page):
    # No readbacks or screenshots during timed runs. Compare just the mat.
    def mat():
        png = page.screenshot(clip=dict(x=370, y=70, width=540, height=540))
        return Image.open(io.BytesIO(png)).convert("L").resize((96, 96))

    previous = mat()
    for step in range(3):
        camera(page, step)
        page.wait_for_timeout(1100)
        current = mat()
        if ImageStat.Stat(ImageChops.difference(previous, current)).mean[0] < 2:
            raise RuntimeError(f"No visible camera motion at step {step + 1}. Check replay pilots.")
        previous = current


def sample(page, seconds, moving):
    page.evaluate("drawFrames.length = 0")
    if moving:
        steps = 3 * max(1, round(seconds / 1.8))
        for i in range(steps):
            start = time.monotonic()
            camera(page, i % 3)
            page.wait_for_timeout(max(0, seconds / steps - (time.monotonic() - start)) * 1000)
    else:
        page.wait_for_timeout(seconds * 1000)
    frames = page.evaluate("drawFrames")
    if len(frames) < 3:
        raise RuntimeError("Too few drawn frames, increase --seconds")
    return [b["ms"] - a["ms"] for a, b in zip(frames, frames[1:])], sum(f["calls"] for f in frames)


def report(scene, run, intervals, calls, samples=1):
    n = len(intervals)
    # Each window has one more frame than inter-frame durations. Omit gaps
    # between windows when reporting overall cadence.
    print(json.dumps(dict(scene=scene, run=run, frames=n + samples, intervals=n, calls=calls,
                          fps=round(n * 1000 / sum(intervals), 2),
                          within_30fps_pct=round(100 * sum(i <= 1000 / 30 for i in intervals) / n, 1),
                          median_ms=round(statistics.median(intervals), 2),
                          p95_ms=round(sorted(intervals)[math.ceil(n * .95) - 1], 2),
                          max_ms=round(max(intervals), 2))), flush=True)


def benchmark(browser, url, args):
    context = browser.new_context(viewport=dict(width=1280, height=720), device_scale_factor=1)
    context.add_init_script(PROBE.replace("RENDERER", json.dumps(args.renderer)))
    errors = []
    context.on("weberror", lambda e: errors.append(str(e.error)))
    context.on("response", lambda r: errors.append(f"{r.status} {r.url}") if r.status >= 400 else None)
    data = args.save.read_bytes()
    viewer = open_replay(context, url, data, args.renderer)
    viewer.wait_for_timeout(args.warmup * 1000)
    renderer, size = viewer.evaluate("""() => {
        const ctx = gameContext;
        const renderer = ctx.getParameter ?
            ctx.getParameter(ctx.getExtension("WEBGL_debug_renderer_info").UNMASKED_RENDERER_WEBGL) :
            ctx.getConfiguration().device.adapterInfo.architecture;
        return [renderer, [ctx.canvas.width, ctx.canvas.height]];
    }""")
    if "swiftshader" not in renderer.lower() or viewer.viewport_size != dict(width=1280, height=720):
        raise RuntimeError((renderer, viewer.viewport_size))
    print(json.dumps(dict(chromium=browser.version, backend=args.renderer, renderer=renderer, buffer=size,
                          replay=hashlib.sha256(data).hexdigest(), warmup=args.warmup,
                          seconds=args.seconds, samples=args.samples)), flush=True)
    check_motion(viewer)
    for scene in ("still", "follow"):
        combined = []
        total = 0
        for i in range(args.samples):
            intervals, draws = sample(viewer, args.seconds, scene == "follow")
            if errors or viewer.locator("#launch").is_visible():
                raise RuntimeError(errors or viewer.locator("#status").inner_text())
            report(scene, i + 1, intervals, draws)
            combined.extend(intervals)
            total += draws
        report(scene, "all", combined, total, args.samples)
        print(json.dumps(dict(scene=scene, buffers=viewer.evaluate("drawSizes.splice(0)"))), flush=True)
    context.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--save", type=Path, required=True)
    cli.add_argument("--renderer", choices=("webgl2", "webgpu"), default="webgl2")
    cli.add_argument("--samples", type=int, default=3)
    cli.add_argument("--seconds", type=float, default=6)
    cli.add_argument("--warmup", type=float, default=6)
    args = cli.parse_args()
    if args.samples < 1 or args.seconds < 1 or args.warmup < 1:
        cli.error("Use positive sample count and durations of at least one second")
    StaticSite.log_message = lambda *args: None
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw, renderer=args.renderer)
        try:
            benchmark(browser, server.url, args)
        finally:
            browser.close()
            server.shutdown()
