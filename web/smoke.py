"""Exercise the real WebGPU or WebGL 2 client on loopback in isolated profiles."""
import argparse
import base64
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright
from serve import Preview


def launch_browser(pw):
    return pw.chromium.launch(headless=True, args=[
        "--enable-unsafe-webgpu", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
    ])


def check_browser(browser, url, output, save, renderer="auto", expect_ships=False):
    errors = []
    ship_models = set()
    dice_textures = set()
    start_url = url + ("?renderer=webgl2" if renderer == "webgl2" else "")

    def response(r):
        if not r.url.startswith(url):
            return
        if r.status >= 400:
            errors.append(f"{r.status} {r.url}")
        elif "/media/ships/" in r.url and r.url.endswith(".glb"):
            ship_models.add(r.url)
        elif "/media/dice/" in r.url and r.url.endswith("DiceInfinite.jpg"):
            dice_textures.add(r.url.rsplit("/", 1)[-1])

    def observe(page):
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("response", response)
        page.on("console", lambda m: errors.append(m.text)
                if m.type == "error" or "panicked at" in m.text or "GL_INVALID_" in m.text else None)

    def check_canvas(page, expected):
        page.wait_for_function(
            "() => document.querySelector('#launch').hidden || !document.querySelector('#retry').hidden",
            timeout=90000)
        assert page.locator("#launch").is_hidden(), (page.locator("#status").inner_text(), errors[:3])
        selected = page.locator("#icewing").get_attribute("data-renderer")
        assert selected in ("webgpu", "webgl2"), selected
        assert expected in ("auto", selected), (expected, selected)
        # Inspect the context requested by the game. Calling getContext ourselves could
        # create a new one and let a blank canvas pass the check.
        assert page.evaluate("window.gameContext") == selected, (selected, page.evaluate("window.gameContext"))
        print(f"{page.title()} rendered with {selected}", flush=True)
        return selected

    for label, device in [
        ("phone", dict(is_mobile=True, has_touch=True, user_agent="Android Mobile")),
        ("touch", dict(is_mobile=True, has_touch=True)),
    ]:
        page = browser.new_page(**device)
        observe(page)
        requests = []
        page.on("request", lambda r: requests.append(r.url))
        page.goto(start_url)
        page.keyboard.press("Enter")
        page.wait_for_timeout(350)
        assert page.locator("#key").is_hidden()
        assert "keyboard" in page.locator("#status").inner_text().lower()
        assert not any(u.endswith(".bin") for u in requests), label
        page.close()

    ctx = browser.new_context(viewport={"width": 1280, "height": 720})
    ctx.add_init_script("""{
        const get = HTMLCanvasElement.prototype.getContext;
        HTMLCanvasElement.prototype.getContext = function(type, ...rest) {
            const value = get.call(this, type, ...rest);
            if (value && this.id === "icewing") window.gameContext = type;
            return value;
        };
        document.addEventListener("webglcontextlost", event => {
            if (event.target.id === "icewing") console.error("Game canvas lost WebGL context");
        }, true);
    }""")
    # Check only game-generated buffers, without capturing any system or mic audio.
    ctx.add_init_script("""{
        window.playedEffect = false;
        const start = AudioBufferSourceNode.prototype.start;
        AudioBufferSourceNode.prototype.start = function(...args) {
            if (!window.playedEffect && this.context.state === "running" && this.buffer) {
                window.playedEffect = this.buffer.getChannelData(0).some(x => Math.abs(x) > 0.0001);
            }
            return start.apply(this, args);
        };
    }""")
    ctx.on("page", observe)
    page = ctx.new_page()
    page.goto(start_url)
    page.locator("#key").wait_for(state="visible")
    page.keyboard.press("Enter")
    selected = check_canvas(page, renderer)
    page.wait_for_timeout(2700)
    assert not errors, errors[:3]
    assert page.evaluate("icewingExists('pack/media/index.json')")
    assert page.evaluate("icewingFiles('pack/data').length") > 5
    assert page.evaluate("icewingRead('pack/manifest.json').length") > 100
    # The lobby loads the dice meshes and both default skins. The offscreen tray
    # cameras become active only on a live roll, not in the observer replay.
    assert page.evaluate("""() => ["InfiniteDice", "GlitterDice"].every(name =>
        new DataView(icewingRead("pack/media/dice/" + name + ".glb").slice().buffer)
            .getUint32(0, true) === 0x46546c67)""")
    page.screenshot(path=str(output / "launch.png"))
    page.mouse.click(590, 393, delay=130)
    page.wait_for_timeout(600)
    page.keyboard.press("Control+a")
    page.wait_for_timeout(600)
    page.keyboard.type("Nova", delay=150)
    page.wait_for_timeout(800)
    page.mouse.click(640, 470, delay=180)
    page.wait_for_function(
        "() => localStorage.getItem('icewing:v1:profile/settings.ron')", timeout=30000)
    settings = page.evaluate("localStorage.getItem('icewing:v1:profile/settings.ron')")
    assert b'"Nova"' in base64.b64decode(settings.split(":", 1)[1])
    page.wait_for_timeout(1200)
    page.screenshot(path=str(output / "lobby.png"))
    page.wait_for_function("() => window.playedEffect", timeout=15000)
    assert {"RedDiceInfinite.jpg", "GreenDiceInfinite.jpg"} <= dice_textures, dice_textures

    if save:
        ship_models.clear()
        mode = "profile/saves/host-qa.icesave"
        payload = "1:" + base64.b64encode(save.read_bytes()).decode()
        with page.expect_popup() as popup:
            assert page.evaluate("""([mode, bytes]) => {
                localStorage.setItem("icewing:v1:" + mode, bytes);
                return icewingWatch(mode, false);
            }""", [mode, payload])
        viewer = popup.value
        check_canvas(viewer, selected)
        viewer.keyboard.press("End")
        viewer.wait_for_timeout(8000)
        assert viewer.evaluate("icewingMode()") == mode
        assert page.evaluate("icewingWatching()")
        assert viewer.evaluate("icewingRead('pack/manifest.json').length") > 100
        viewer.screenshot(path=str(output / "replay.png"))
        if expect_ships:
            assert ship_models, "No ship GLB requested in the replay"
            print(f"Replay fetched {len(ship_models)} ship models", flush=True)
        page.evaluate("icewingCloseWatch()")
        page.wait_for_function("() => !icewingWatching()")
    ctx.close()
    assert not errors, errors[:3]


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--output", type=Path, default=Path("scratch/web/smoke"))
    cli.add_argument("--save", type=Path, help="Local synthetic match fixture for replay")
    cli.add_argument("--renderer", choices=("auto", "webgpu", "webgl2"), default="auto",
                     help="Require WebGPU on automatic startup or force WebGL 2 via the URL")
    cli.add_argument("--expect-ships", action="store_true", help="Require a replay that loads ship models")
    args = cli.parse_args()
    if args.expect_ships and not args.save:
        cli.error("--expect-ships requires --save")
    args.output.mkdir(parents=True, exist_ok=True)
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = launch_browser(pw)
        try:
            check_browser(browser, server.url, args.output, args.save, args.renderer, args.expect_ships)
        finally:
            browser.close()
            server.shutdown()
    print("Browser checks passed")
