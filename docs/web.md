# ICE-Wing in a desktop browser

The browser builds the same Rust client as Windows and Linux. It uses WebAssembly, WebGPU or WebGL 2, Web Audio and the usual ICE-Wing invite codes. Versions 0.5.0 and 0.5.1 use protocol 32 on all three platforms. Players on 0.4.0 need to update before joining.

## Play

[Play on GitHub Pages](https://emilianekice.github.io/ICE-Wing/) or open the [local preview](http://127.0.0.1:8765/) while it is running. Use a current desktop browser with WebGPU or WebGL 2, a keyboard and a mouse or trackpad. Press **Enter** to launch, enter a name and choose **Host a game** or **Join a game**. The first launch checks the graphics adapter before downloading the program. A phone or a touch-only device should stop on the welcome screen. The input check is a convenience and cannot verify physical hardware.

- Keep both players on the same protocol and card data. The browser build uses the card snapshot packaged with the site. Reload after a site update. With desktop players, leave **Local network only** off so the invitation contains an iroh relay address. An internet connection is required to play together.
- Paste the invite or a YASB squad URL with Ctrl+V or ⌘V. If the **Paste** button cannot access your clipboard, click the field first and use the keyboard shortcut.
- Use **Settings → Graphics** to select Auto, Potato, Low, Medium or High and tune the effects. If a browser cannot identify its adapter, Auto starts conservatively. Try Low for slower GPUs. The browser controls the window size and refresh rate.
- Allow pop-ups for the game site to open replays or the public observer view in a separate window. Capture that window in OBS. The observer receives public frames through a local message channel.
- Settings, saves and reconnection keys stay in the current site's storage. Use the same browser profile and URL to resume. Clearing site data or ending a private browsing session can discard saves and keys. Browser and desktop profiles are separate. Avoid playing two simultaneous matches in one profile.

## Graphics on Linux and other desktops

After you press **Enter**, the site requests a WebGPU adapter. If the browser does not provide one, the site checks WebGL 2 and starts the compatible client automatically. Only the selected client downloads. Both use the same models, game rules, card data, network protocol and saved games.

If WebGPU starts but the table fails to appear, choose **Try WebGL 2 compatibility mode** on the welcome screen or [open WebGL 2 directly](https://emilianekice.github.io/ICE-Wing/?renderer=webgl2). Press **Enter** again. The regular site address restores automatic selection. In WebGL 2, the game uses a single shadow cascade, disables ambient occlusion and limits glow and high resolution textures according to the graphics device. Your saved WebGPU preferences stay intact.

A browser can report hardware acceleration while declining an adapter request from a particular page. If neither renderer opens, try a current desktop browser or the [Linux or Windows download](https://github.com/EmilianekIce/ICE-Wing/releases/latest). WebGL 1 alone cannot run the game.

## Build a static site

Use the repository's Rust toolchain, Python 3.11 or later, a full local pack, and Clang with LLVM's archiver available for the WASM target. The networking library needs them for its C dependencies. Install the wasm-bindgen CLI matching Cargo.lock. This checkout uses version 0.2.130.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130 --locked
python docs/scripts/rust-licenses.py
python web/build.py --pack pack --out dist/web --rust-notices scratch/Rust-dependencies.txt
python web/serve.py --site dist/web --open
```

The build compiles two separate WebAssembly modules. Bevy selects the renderer at compile time. To reuse wasm-bindgen outputs, pass `--generated DIR` with `webgpu/` and `webgl2/` subdirectories, each containing its own `icewing.js` and `icewing_bg.wasm`.

The Windows shortcut [Play-ICE-Wing.cmd](../web/Play-ICE-Wing.cmd) also opens a built site. Keep the preview process running and press Ctrl+C when finished. It serves static files on the loopback interface. Double-clicking index.html cannot load the game modules.

The development server binds only to 127.0.0.1. Another player needs their own copy or the public site URL. Game traffic uses iroh relays independently of where the page is hosted. No central game service, account, API credential or Cloudflare setup is required.

## Static hosting

Upload the contents of a clean output directory to a trusted HTTPS origin. A subdirectory works. The game needs only static file hosting. Keep the original file names, including .nojekyll. Serve JavaScript as text/javascript. The .bin files contain compressed bytes decoded by the client. Serve them as ordinary files without adding a gzip Content-Encoding header to the already compressed data. Revalidate index.html and cache the content-addressed assets. Use a fresh output directory for releases so old assets from local iterations are excluded.

The browser downloads rules, card data, small synchronous resources and compiled code at launch. Most textures, cards and ship models load when needed. The observer can reuse the already compiled module and immutable bundle without receiving the player's live memory. If the host enforces a content security policy, permit WebAssembly compilation, same-origin asset fetches and the iroh HTTPS and secure WebSocket endpoints. Host the game on an origin you trust because scripts on that origin share browser storage.

Before publishing, include the matching source, notices and applicable asset permissions. See [asset provenance](third-party-assets.md) and [the portable build notes](portable.md). Building the site never publishes it.

## Checks

```sh
cargo clippy --locked -p icewing-app --target wasm32-unknown-unknown --features webgpu --profile web -- -D warnings
cargo clippy --locked -p icewing-app --target wasm32-unknown-unknown --features webgl2 --profile web -- -D warnings
python -m pip install playwright
python -m playwright install chromium
python web/test_graphics.py --site dist/web
python web/smoke.py --site dist/web --renderer webgpu
python web/smoke.py --site dist/web --renderer webgl2
```

For a replay with ship models, add `--save path/to/synthetic.icesave --expect-ships` to each smoke test. The tests use two simulated touch devices and a fresh Chromium profile with software graphics. They exercise input, interface audio, graphics selection, local settings and the optional replay window. They do not measure hardware frame rates.

For a network test, use separate browser profiles, or use one browser and an online desktop client. Host a game, copy the invitation, join, and paste [Rebels](scripts/yasb-rebels.txt) and [Empire](scripts/yasb-empire.txt) in the two import windows. Both squads should appear together. Check the [mission, reroll and obstacle steps](playtest.md#set-up-a-mission-with-obstacles). Reload the guest and join again with the same code. Verify that the guest catches up to the host.
