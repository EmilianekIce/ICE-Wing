"""Check backend selection in a built site without repeatedly downloading WASM.

Run smoke.py separately with --renderer webgpu and --renderer webgl2 for real draws.
"""
import argparse
import json
import re
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright
from serve import Preview
from smoke import launch_browser


def release_info(site):
    html = (site / "play/index.html").read_text("utf-8")
    entry = re.search(r'<script type="module" src="([^"]+)"', html)[1]
    script = (site / "play" / entry).read_text("utf-8")
    release = json.JSONDecoder().raw_decode(script.removeprefix("const release = "))[0]
    gl = release["webgl2"]
    assert gl["game"] != release["game"] and gl["glue"] != release["glue"]
    for client in (release, gl):
        assert (site / client["glue"]).stat().st_size
        assert client["bytes"] == sum((site / f).stat().st_size for f in (client["game"], release["data"]))
    return release


def check_resolution(page, software):
    # The game buffer follows CSS content pixels × DPR, but its displayed
    # bounds and pointer coordinates must still cover the whole viewport.
    def check(width, height):
        sizes = page.evaluate("""() => {
            const canvas = document.querySelector("#icewing");
            const rect = canvas.getBoundingClientRect();
            return [canvas.clientWidth * devicePixelRatio, canvas.clientHeight * devicePixelRatio,
                    Math.round(rect.width), Math.round(rect.height)];
        }""")
        window = page.viewport_size
        assert sizes == [width, height, window["width"], window["height"]], sizes

    check(1280 if software else 1920, 720 if software else 1080)
    assert page.evaluate("icewingDisplayHeight()") == 1440
    for height in (1440, 1080, 900, 720, 540, 450, 396, 360):
        page.evaluate("h => icewingResolution(h)", height)
        check(height * 16 // 9, height)
    page.evaluate("""() => {
        document.querySelector("#launch").hidden = true;
        const canvas = document.querySelector("#icewing");
        canvas.addEventListener("pointerdown", e => {
            window.clickPosition = [e.offsetX / canvas.clientWidth, e.offsetY / canvas.clientHeight];
        }, {once: true});
    }""")
    page.mouse.click(960, 540)
    assert all(abs(n - 0.75) < 0.002 for n in page.evaluate("clickPosition"))
    page.evaluate("icewingResolution(0)")
    check(2560, 1440)
    page.evaluate("icewingResolution(720)")
    check(1280, 720)
    page.set_viewport_size({"width": 600, "height": 340})
    page.wait_for_function("document.querySelector('#icewing').clientWidth === 600")
    check(1200, 680)


def check_choice(browser, url, release, mode, expected, warning=None):
    page = browser.new_page(viewport={"width": 1280, "height": 720}, device_scale_factor=2)
    page.set_default_timeout(10000)
    requested = []
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("request", lambda r: requested.append(r.url.removeprefix(url)))
    # Keep the loader waiting on its own fetches during the assertions.
    # Real script imports are observed, but neither game binary is transferred.
    pending = []
    page.route("**/*.bin", lambda route: pending.append(route))
    page.add_init_script("const testMode = " + json.dumps(mode) + ";" + """
        Object.defineProperty(navigator, "gpu", {value:
            ["missing", "neither"].includes(testMode) ? undefined : {
                async requestAdapter() {
                    if (testMode === "reject") throw new Error("Adapter unavailable");
                    if (testMode === "null") return null;
                    if (testMode.startsWith("fallback-")) return {info: {isFallbackAdapter: true}};
                    return {async requestDevice() {
                        if (testMode === "device-reject") throw new Error("Cannot open device");
                        return {destroy() { window.releasedProbe = true; }};
                    }};
                }
            }
        });
        if (testMode === "neither" || testMode.startsWith("fallback-") || testMode === "manual-software") {
            const original = HTMLCanvasElement.prototype.getContext;
            HTMLCanvasElement.prototype.getContext = function(type, options) {
                if (type !== "webgl2") return original.call(this, type, options);
                if (testMode === "neither" || testMode === "fallback-blocked") return null;
                return {
                    isContextLost: () => false,
                    getExtension(name) {
                        if (name === "WEBGL_lose_context") return {loseContext() {}};
                        return testMode === "fallback-private" ? null : {UNMASKED_RENDERER_WEBGL: 1};
                    },
                    getParameter() {
                        return testMode.endsWith("-software") ? "ANGLE (SwiftShader Device)" : "Hardware";
                    }
                };
            };
        }
    """)
    try:
        play = url + "play/" + ("?renderer=webgl2" if mode.startswith("manual") else "")
        clients = {"webgpu": release, "webgl2": release["webgl2"]}
        assets = {release["data"]} | {c[k] for c in clients.values() for k in ("glue", "game")}
        if expected is None:
            page.goto(play)
            page.keyboard.press("Enter")
            page.locator("#status").filter(has_text="WebGL 2").wait_for()
            assert "WebGL 2" in page.locator("#status").inner_text()
            assert not page.locator("#icewing").get_attribute("data-renderer")
            assert not assets.intersection(requested), (mode, requested)
        else:
            client = clients[expected]
            wanted = {client["glue"], client["game"], release["data"]}
            # The launcher starts the chosen download immediately. Neither
            # graphics settings nor Enter should open another transfer.
            with (page.expect_request(url + client["glue"]),
                  page.expect_request(url + client["game"]),
                  page.expect_request(url + release["data"])):
                page.goto(play)
            page.locator("#key").wait_for()
            assert not page.locator("#icewing").get_attribute("data-renderer")
            assert page.evaluate("icewingLaunchQuality()") == ""
            if mode == "adapter":
                for choice in ("potato", "low", "medium", "auto", "high"):
                    page.locator("#graphics").click()
                    page.locator("#quality").select_option(choice)
                    assert page.evaluate("icewingLaunchQuality()") == choice
                assert page.evaluate("document.activeElement.id") == "play"
            page.keyboard.press("Enter")
            page.locator(f'#icewing[data-renderer="{expected}"]').wait_for(state="attached")
            assert page.locator("#icewing").get_attribute("data-renderer") == expected, mode
            if mode == "adapter":
                assert page.evaluate("window.releasedProbe")
            assert sorted(r for r in requested if r in assets) == sorted(wanted), (mode, requested)
            if warning is not None:
                assert page.locator("#software").is_visible() == warning, mode
            if mode in ("adapter", "fallback-software"):
                check_resolution(page, warning)
        assert not errors, (mode, errors)
        print(f"{mode} -> {expected or 'unsupported'}", flush=True)
    finally:
        for route in pending:
            route.abort()
        page.close()


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    args = cli.parse_args()
    release = release_info(args.site)
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw)
        try:
            for case in (
                ("adapter", "webgpu", False), ("manual", "webgl2"),
                ("missing", "webgl2"), ("null", "webgl2"),
                ("reject", "webgl2"), ("device-reject", "webgl2"), ("neither", None),
                ("fallback-hardware", "webgl2", False), ("fallback-software", "webgl2", True),
                ("fallback-blocked", "webgpu", True), ("fallback-private", "webgpu", True),
                ("manual-software", "webgl2", True),
            ):
                check_choice(browser, server.url, release, *case)
        finally:
            browser.close()
            server.shutdown()
