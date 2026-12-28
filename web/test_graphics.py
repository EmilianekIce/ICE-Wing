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
    html = (site / "index.html").read_text("utf-8")
    entry = re.search(r'<script type="module" src="([^"]+)"', html)[1]
    script = (site / entry).read_text("utf-8")
    release = json.JSONDecoder().raw_decode(script.removeprefix("const release = "))[0]
    gl = release["webgl2"]
    assert gl["game"] != release["game"] and gl["glue"] != release["glue"]
    for client in (release, gl):
        assert (site / client["glue"]).stat().st_size
        assert client["bytes"] == sum((site / f).stat().st_size for f in (client["game"], release["data"]))
    return release


def check_choice(browser, url, release, mode, expected):
    page = browser.new_page()
    page.set_default_timeout(10000)
    requested = []
    errors = []
    page.on("pageerror", lambda exc: errors.append(str(exc)))
    page.on("request", lambda r: requested.append(r.url.removeprefix(url)))
    # Keep the loader waiting on its own fetches until this page is closed.
    # Real script imports are observed, but neither game binary is transferred.
    pending = []
    page.route("**/*.bin", lambda route: pending.append(route))
    page.add_init_script("const testMode = " + json.dumps(mode) + ";" + """
        Object.defineProperty(navigator, "gpu", {value:
            ["missing", "neither"].includes(testMode) ? undefined : {
                async requestAdapter() {
                    if (testMode === "reject") throw new Error("Adapter unavailable");
                    if (testMode === "null") return null;
                    return {};
                }
            }
        });
        if (testMode === "neither") {
            for (const canvas of [HTMLCanvasElement, globalThis.OffscreenCanvas]) {
                if (!canvas) continue;
                const original = canvas.prototype.getContext;
                canvas.prototype.getContext = function(type, ...rest) {
                    return type === "webgl2" ? null : original.call(this, type, ...rest);
                };
            }
        }
    """)
    try:
        page.goto(url + ("?renderer=webgl2" if mode == "manual" else ""))
        clients = {"webgpu": release, "webgl2": release["webgl2"]}
        assets = {release["data"]} | {c[k] for c in clients.values() for k in ("glue", "game")}
        if expected is None:
            page.keyboard.press("Enter")
            page.locator("#status").filter(has_text="WebGL 2").wait_for()
            assert "WebGL 2" in page.locator("#status").inner_text()
            assert not page.locator("#icewing").get_attribute("data-renderer")
            assert not assets.intersection(requested), (mode, requested)
        else:
            page.locator("#key").wait_for()
            client = clients[expected]
            wanted = {client["glue"], client["game"], release["data"]}
            with (page.expect_request(url + client["glue"]),
                  page.expect_request(url + client["game"]),
                  page.expect_request(url + release["data"])):
                page.keyboard.press("Enter")
            assert page.locator("#icewing").get_attribute("data-renderer") == expected, mode
            assert sorted(r for r in requested if r in assets) == sorted(wanted), (mode, requested)
        assert not errors, (mode, errors)
        print(f"{mode} -> {expected or 'unsupported'}", flush=True)
    finally:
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
            for mode, expected in (("adapter", "webgpu"), ("manual", "webgl2"),
                                   ("missing", "webgl2"), ("null", "webgl2"),
                                   ("reject", "webgl2"), ("neither", None)):
                check_choice(browser, server.url, release, mode, expected)
        finally:
            browser.close()
            server.shutdown()
