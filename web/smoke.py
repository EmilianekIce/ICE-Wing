"""Exercise the actual WebGPU client on loopback with isolated Playwright profiles."""
import argparse
import base64
from pathlib import Path
from threading import Thread

from playwright.sync_api import sync_playwright
from serve import Preview


def check_browser(browser, url, output, save):
    errors = []

    def observe(page):
        page.on("pageerror", lambda exc: errors.append(str(exc)))
        page.on("response", lambda r: errors.append(f"{r.status} {r.url}")
                if r.url.startswith(url) and r.status >= 400 else None)
        page.on("console", lambda m: errors.append(m.text)
                if m.type == "error" or "panicked at" in m.text else None)

    for label, device in [
        ("phone", dict(is_mobile=True, has_touch=True, user_agent="Android Mobile")),
        ("touch", dict(is_mobile=True, has_touch=True)),
    ]:
        page = browser.new_page(**device)
        observe(page)
        requests = []
        page.on("request", lambda r: requests.append(r.url))
        page.goto(url)
        page.keyboard.press("Enter")
        page.wait_for_timeout(350)
        assert page.locator("#key").is_hidden()
        assert "keyboard" in page.locator("#status").inner_text().lower()
        assert not any(u.endswith(".bin") for u in requests), label
        page.close()

    ctx = browser.new_context(viewport={"width": 1280, "height": 720})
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
    page.goto(url)
    page.locator("#key").wait_for(state="visible")
    page.keyboard.press("Enter")
    page.locator("#launch").wait_for(state="hidden", timeout=90000)
    page.wait_for_timeout(2700)
    assert not errors, errors[:3]
    assert page.evaluate("icewingExists('pack/media/index.json')")
    assert page.evaluate("icewingFiles('pack/data').length") > 5
    assert page.evaluate("icewingRead('pack/manifest.json').length") > 100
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

    if save:
        mode = "profile/saves/host-qa.icesave"
        payload = "1:" + base64.b64encode(save.read_bytes()).decode()
        with page.expect_popup() as popup:
            assert page.evaluate("""([mode, bytes]) => {
                localStorage.setItem("icewing:v1:" + mode, bytes);
                return icewingWatch(mode, false);
            }""", [mode, payload])
        viewer = popup.value
        viewer.locator("#launch").wait_for(state="hidden", timeout=90000)
        viewer.keyboard.press("End")
        viewer.wait_for_timeout(8000)
        assert viewer.evaluate("icewingMode()") == mode
        assert page.evaluate("icewingWatching()")
        assert viewer.evaluate("icewingRead('pack/manifest.json').length") > 100
        viewer.screenshot(path=str(output / "replay.png"))
        page.evaluate("icewingCloseWatch()")
        page.wait_for_function("() => !icewingWatching()")
    ctx.close()
    assert not errors, errors[:3]


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=Path("dist/web"))
    cli.add_argument("--output", type=Path, default=Path("scratch/web/smoke"))
    cli.add_argument("--save", type=Path, help="Local synthetic match fixture for replay")
    args = cli.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with Preview(args.site, 0) as server, sync_playwright() as pw:
        Thread(target=server.serve_forever, daemon=True).start()
        browser = pw.chromium.launch(headless=True, args=[
            "--enable-unsafe-webgpu", "--use-angle=swiftshader", "--enable-unsafe-swiftshader",
        ])
        try:
            check_browser(browser, server.url, args.output, args.save)
        finally:
            browser.close()
            server.shutdown()
    print("Browser checks passed")
