"""Offline browser test for observer links, without a game session or a WASM build."""
import gzip
import struct
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Thread

from playwright.sync_api import expect, sync_playwright

from build import stage_launcher, HERE
from shutil import copyfile
from serve import Preview
from smoke import launch_browser


def fixture(site):
    # Keep the actual loader, replacing just the game binaries and metadata.
    (site / ".icewing-static").touch()
    (site / "index.html").touch()
    (site / "icewing.svg").touch()
    sky = site / "pack/media/mats/sky.jpg"
    sky.parent.mkdir(parents=True)
    sky.touch()
    header = b'{"index":{},"media":[]}'
    bundle = gzip.compress(struct.pack("<I", len(header)) + header)
    (site / "data.bin").write_bytes(bundle)
    binary = gzip.compress(b"\0asm\1\0\0\0")

    def client(name):
        (site / f"{name}.bin").write_bytes(binary)
        (site / f"{name}.js").write_text("""
            export default async ({module_or_path}) => {
                await WebAssembly.instantiate(module_or_path);
                window.prepared = (window.prepared || 0) + 1;
            };
            export function startGame() {
                window.starts = (window.starts || 0) + 1;
                icewingReady();
            }
        """, "utf-8")
        return dict(game=f"{name}.bin", glue=f"{name}.js", bytes=len(bundle) + len(binary))

    boot = dict(root="pack", data="data.bin", webgl2=client("webgl"), **client("webgpu"))
    stage_launcher(site, boot, sky.name)
    assets = site / "about/assets"
    assets.mkdir(parents=True)
    for name in ("intercept.webp", "ice-rise-tall.webp", "wing.svg", "Inter-Regular.woff2", "Inter-SemiBold.woff2"):
        copyfile(HERE / "landing/assets" / name, assets / name)


def check(browser, play):
    token = "v1" + "c" * 53
    mode = "watch=" + token
    url = play + "#" + mode
    compat = play + "?renderer=webgl2#" + mode
    player = browser.new_page()
    binaries = []
    player.context.on("request", lambda r: binaries.append(r.url) if r.url.endswith(".bin") else None)
    player.set_default_timeout(10000)
    save = "profile/saves/host.icesave"
    player.goto(play + "?renderer=webgl2&extra=remove#" + save)
    expect(player.locator("#play")).to_be_visible()
    assert player.evaluate("token => icewingObserverLink(token)", token) == url
    player.locator("#play").click()
    expect(player.locator("#launch")).to_be_hidden()
    assert player.evaluate("icewingMode()") == "play"
    with player.expect_popup() as popup:
        assert player.evaluate("s => icewingWatch(s, false)", save)
    expect(popup.value.locator("#launch")).to_be_hidden()
    assert popup.value.evaluate("icewingMode()") == save
    assert sorted(u.split("/")[-1] for u in binaries) == ["data.bin", "webgl.bin"], binaries
    player.evaluate("icewingCloseWatch()")
    player.close()

    context = browser.new_context(is_mobile=True, has_touch=True, user_agent="Android Mobile")
    context.set_default_timeout(10000)
    requests, errors = [], []
    context.on("request", lambda r: requests.append(r.url))
    context.on("weberror", lambda e: errors.append(str(e.error)))
    context.add_init_script("""
        Object.defineProperty(window, 'localStorage', {get() { throw Error('No storage'); }});
        Object.defineProperty(navigator, 'gpu', {value: {async requestAdapter() {
            return {async requestDevice() { return {destroy() {}}; }};
        }}});
        HTMLCanvasElement.prototype.getContext = () => ({
            isContextLost: () => false, getExtension: () => null
        });
    """)
    for bad in ("", save, "a&join=guest", token[:-1], token.upper()):
        page = context.new_page()
        page.goto(play + "#watch=" + bad)
        expect(page.locator("#status")).to_contain_text("invalid")
        expect(page.locator("#play")).to_be_hidden()
        page.close()
    assert not any(u.endswith(".bin") for u in requests)

    page = context.new_page()
    page.goto(url)
    for selected, alternate in (("webgpu", compat), ("webgl2", url)):
        expect(page.locator("#launch")).to_be_hidden()
        expect(page.locator("#icewing")).to_have_attribute("data-renderer", selected)
        assert page.title() == "ICE-Wing Observer"
        assert page.evaluate("icewingMode()") == mode
        assert not page.evaluate("icewingWatch('profile/saves/host.icesave', false)")
        page.evaluate("icewingObserverError('Live stream ended.')")
        expect(page.locator("#status")).to_have_text("Live stream ended.")
        expect(page.locator("#retry")).to_be_visible()
        expect(page.locator("#renderer")).to_have_attribute("href", alternate)
        if selected == "webgpu":
            page.locator("#renderer").click()
    page.locator("#retry").click()
    expect(page.locator("#launch")).to_be_hidden()
    assert page.evaluate("icewingMode()") == mode
    changed = "watch=v1" + "e" * 53
    page.evaluate("mode => { location.hash = mode; }", changed)
    page.wait_for_function("mode => window.icewingMode?.() === mode", arg=changed)
    assert not errors, errors
    assert not any(token in u for u in requests)
    context.close()


if __name__ == "__main__":
    with TemporaryDirectory() as work, sync_playwright() as pw:
        fixture(Path(work))
        with Preview(work, 0) as server:
            Thread(target=server.serve_forever, daemon=True).start()
            browser = launch_browser(pw)
            try:
                check(browser, server.url + "play/")
            finally:
                browser.close()
                server.shutdown()
    print("Observer launcher checks passed")
