# ICE-Wing in a browser

The browser runs the same Rust client as Windows and Linux. It uses WebAssembly, WebGPU or WebGL 2, Web Audio and the usual ICE-Wing invite codes.

Browser release 0.8.20 uses protocol 42 for the shared dice skip setting. Browser release 0.8.19 uses protocol 41 for Rebel and Imperial campaign squads. Browser release 0.8.18 uses protocol 40 for AI Made missions. Versions 0.8.16 and 0.8.17 use protocol 39 for online campaigns and shared card support. [Browser releases](https://icewing.net/) 0.8.12 through 0.8.15 use protocol 37. Version 0.8.11 uses protocol 36. Versions 0.8.6 through 0.8.10 use protocol 35. Both players should reload the game before connecting. Finish older games in the original version if the replay check fails. Versions 0.8.2 through 0.8.5 use protocol 34 for Tallon Roll placement. Releases 0.6.0 through 0.8.1 use protocol 33. Both players need matching protocols and card data. Versions 0.5.0 and 0.5.1 use protocol 32. The current release also reads saves in formats 25–27. Use 0.6.0 or later to reopen games that include a failed Coordinate attempt without a target.

Reload the game to get the 0.7.1 tutorial. Choose **Tutorial** on the launch page to start a practice round. At a live table, **Tutorial** opens a separate window. Allow pop-ups for the site if the browser blocks it. A long transfer can keep going as long as data arrives within the connection limits. During play, the status bar shows how long you have been waiting if the host takes more than half a second to confirm an action.

## Blitzwing

Choose **Blitzwing** on the launch page or in the game menu.

- **Solo** draws a pair for the bot. Choose a faction, draw again or paste your own opponent list under **YASB / XWS**.
- **Private 1v1** lets one player host and the other join with the invite code.

At the table, open **Import squad** and choose **Draw pair** or paste two XWA ships worth exactly 25 points. Each player selects three obstacles. Once both sets are ready, the game sets up the central satellite automatically. The regular mission picker contains only standard scenarios.

The match clock starts at 15 minutes in the first Planning phase. The clock caption counts down 60 seconds each Planning phase. PLAN UP is a warning. Players still confirm their dials. Finish the current round when the match clock expires. From round two, a ship at range 0–2 of the central satellite earns its side 4 points if uncontested or 1 if contested. Each side scores once per round. Use Chance Engagement rules for ship losses, elimination, tied scores and the round limit, with a victory threshold of 25.

## Play

Browser release 0.8.24 uses protocol 45 and save format 28 for Blitzwing. Browser release 0.8.23 uses protocol 44 for surrender. Browser releases 0.8.21 and 0.8.22 use protocol 43. Both players need the same build. New desktop profiles start at 100% with the full queue and journal on the left and cards on the right. Small screens still fit the interface to the available space.

- Select a pilot in **Preview cards** or **May** to see their cards. Select the same name again to close the panel. During play, the game menu lists **Automatic** and **Manual** abilities under **May / Card support**. To change the agreement, open **Manual** and choose **Card support**. Both players confirm again.
- **Skip empty dice steps** covers both players and the windows before and after neutralization. Attack and defense rolls stay manual. The defender must click **Apply damage**, even on a miss.
- Choose **Surrender** in the game menu and confirm to award the win to your opponent. This cannot be undone. **Leave game** remains a separate option.
- **Home** in the launch header takes you back to the main site.
- Drag a ship during deployment and adjust it until ready. **Lock ship** confirms the position. The opponent sees the draft and the pointer on the mat. Press **Tab** to ping, **V** for the next ship or **Shift+Tab** for the previous ship. Pointer updates and draft positions stay out of saves.
- When the match clock reaches zero, finish the current round. Both players confirm **Finish game** in the End phase. Campaigns keep their own victory conditions.

[Play on icewing.net](https://icewing.net/play/) or open the [local preview](http://127.0.0.1:8765/play/) while it is running. Use a current browser with WebGPU or WebGL 2. The launcher checks the graphics adapter before downloading the program. The touch interface and public device filter are available in the browser and [Android APK](android.md) from version 0.8.5.

Opening `/play/` starts downloading and compiling the selected WebAssembly client and preparing the card data. You can choose a mode immediately or press **Enter** to open the main menu. The game uses any work already done. If the browser reports Data Saver, the download waits for your choice. The project home page does not download the game.

You can change graphics and touch controls during loading. The game starts the renderer and applies your choices when you open a mode. Enter a name when prompted.

- **Play Public** opens [matchmaking](#public-matchmaking).
- **Play Private** lets you **Host a game** or **Join a game** by invitation.
- [**Play with a bot**](solo.md) lets you choose the opponent's squad and difficulty. Click **Start game** to open the table.
- In [**Campaign**](campaign.md), choose a classic battle at the top or select an **AI Made** film cover below to see that film’s seven battles. Open a briefing to choose **Solo**, **Private** or **Matchmaking**, or resume a solo game. Hosts can resume online games from **History**. **Back** or **Esc** takes you back one screen.

Choose **History** in the header to replay a local match as host or guest. **Continue** at the bottom of the main menu resumes your latest unfinished game as host or against a bot. For older games use **History → Continue**. Guests rejoin with the host's current invitation.

### Card support

When both squads are visible, choose **None** for manual play, **May** to always trigger selected abilities, or **Queue** to set a limit of 1–99 waiting abilities per player. In Queue mode, click an ability normally. If it cannot fire yet, it waits in Cards until it can fire once. Use **×** to cancel it. A full queue still allows immediate use of a legal ability.

Online, both players must agree on the mode, including the limit or every checked ability in both squads. Compare the highlighted rows. **Copy opponent** replaces your proposal without confirming it. Each player presses **Confirm** separately. If either proposal changes, confirm the matching settings again. Reopening a save requires fresh confirmations. In Solo and the tutorial, choose your own settings and press **Confirm** once.

### Touch controls

The game opens in touch mode on Android and iOS, including tablets. On a PC use **Settings → Touch layout** before launch to choose the same interface. Choosing this layout on a computer does not change how other players see the device.

- Tap a ship to select it. **Prev** and **Next** cycle through your own ships. **Focus** centers the selected ship. Use **Fit** for the whole table, **−** and **+** for zoom. Move two fingers to pan and pinch to zoom. After deployment, swipe with one finger to pan.
- During deployment, drag the ship or select it, tap **Place** and tap the new center of its base. Tap **Place ×** to cancel. The same formation snap and placement rules apply to both methods.
- **Ships** shows both squads and the queue. **Pilot** opens the selected ship’s console. **Combat** keeps the usual dice and manual **Done** steps. **Cards** lists the selected ship’s cards. Tap the name to read the text and image, or **Use** to activate a card. **Log** shows messages and recent rolls.
- **Expand** enlarges the pilot, combat or card panel. **Split** restores the table alongside it. **Table** closes the current panel. In landscape the panel opens on the side when space allows. Selecting a target for an attack or action temporarily clears the panel from the table.
- Tap the phase for match details and the clock. **Tools** includes rotation, view controls, Undo and Cancel. **Point** works like Alt. **Shift** disables formation snap and selects the alternate attack line. Tap these switches again to turn them off.
- Tap a text field for the English ICE-Wing keyboard. Use **123** for symbols, double-tap Shift for capitals or hold Backspace to erase. **Apply** confirms the edit and **Cancel** discards it. **Paste** reads the clipboard on request. **System** opens your device keyboard for this edit.
- In **Play Public**, choose **All players** or **Exclude phones** for Quick match, Public games and Host public game. Both players' filters must match before an offer or table appears. The filter uses the other client's reported device type. It covers the APK and detected mobile browsers, including tablets. Some browsers hide the device type in desktop mode. Older clients count as desktop with All players. Changing the filter restarts the search. Private invitations are unaffected.

The touch layout always shows final positions and roll results immediately. It skips 3D dice, flight effects and interface transitions. It preserves sound, manual choices, match timing and the animation settings used by the desktop layout.

On touch devices **Auto** starts at Low with a 600p pixel budget on accelerated graphics. If sustained frame times are too long, it steps down to Low at 540p, then Potato at 480p and 432p. The interface keeps its size. Low and Potato use a 1024-pixel mat. Ship textures are capped at 256 pixels in touch mode. Cards keep their original resolution. The client can try a higher step again after a stable interval. Use the graphics settings to inspect the actual renderer, resolution and frame rate.

### Connection and settings

- Keep both players on the same protocol and card data. The browser build uses the card snapshot packaged with the site. Reload after a site update. With desktop players, leave **Local network only** off so the invitation contains an iroh relay address. An internet connection is required to play together.
- Paste the invite or a YASB squad URL with Ctrl+V or ⌘V. If the **Paste** button cannot access your clipboard, click the field first and use the keyboard shortcut.
- Before launch, open **Settings** in the header to choose graphics quality. Leave **Saved settings** selected to keep your last choices. New profiles start on **Auto**. Picking a preset resets resolution and effect overrides. This helps if your last settings were too demanding. Lighting, controls, player name and saves stay intact.
- For a [live spectator view](watch.md), choose **☰ → Share observer link → Copy observer link**. Both players can share. A spectator opens the link directly, without a profile, player invite or pop-up permission. Each spectator connects through an iroh relay. Only a player's own local replay needs a pop-up.
- Settings, saves and reconnection keys stay in the current site's storage. Use the same browser profile and URL to resume. Clearing site data or ending a private browsing session can discard saves and keys. Browser and desktop profiles are separate. Avoid playing two simultaneous matches in one profile.

## Graphics on Linux and other desktops

Open **Settings → Graphics** in the lobby or from the game menu during a match. The panel shows the graphics API, rendering device, active quality, buffer size and frame rate. Changes apply immediately on your screen. Your opponent can use different settings. A replay or observer window starts with your saved graphics preferences and adapts independently.

- **High** with **Native** resolution on a hardware WebGPU device gives the closest match to the desktop app. It uses the same table and sky texture sizes, detailed materials, 4× MSAA, reflections, soft shadows and glow. Leave the effect switches on **Preset** for these defaults. Enabling ambient occlusion changes the smoothing method. The first use of an effect or ship model may pause rendering while the browser prepares it.
- **Auto** starts at High with hardware acceleration. It steps down after sustained slow rendering. It can restore detail after a longer period of smooth rendering. Auto leaves your saved settings intact.
- **Medium** keeps shadows, reflections and smooth edges. **Low** skips edge smoothing and surface detail maps. **Potato** also hides the sky and uses a smaller mat. Select a specific quality to keep it fixed.
- **Resolution** sets a separate limit. **Native** uses the display pixels. The **720p**, **1080p** and **1440p** limits use the equivalent 16:9 pixel count and preserve the window shape. **Auto** follows quality. With acceleration, fixed High and Medium use native resolution, Low caps at 1080p and Potato at 720p. To keep detailed ships and shadows on a slower GPU, try Medium at 720p.

The launcher checks the WebGPU adapter and tries to open a hardware device before the download. If that fails, it checks WebGL 2. When WebGPU reports a fallback adapter, the site prefers WebGL 2 if it can identify the WebGL renderer. This includes SwiftShader, which ran more smoothly with WebGL 2 in our camera tests. If WebGL 2 is unavailable or its renderer is hidden, the site keeps the working WebGPU adapter. Only the selected client downloads. Both use the same game rules, card data, network protocol and saved games.

If you see a software rendering warning, keep **Auto** and the default lighting for smoother play. With both controls on Auto, the CPU renderer uses Low, caps the lobby at 1280×720 and starts the table at up to 800×450. It can reduce this to 704×396 or 640×360. Text may look softer. The game skips the wooden table and sky, draws the mat directly from its texture and simplifies the decorative rocks. Software rendering caps hull textures at 512 pixels per side. Movement and collisions stay the same. For a performance report, include the browser, operating system, the readout in Graphics and whether the slowdown happens when joining, loading ships, moving the camera or waiting for the host.

If WebGPU starts but the table fails to appear, open **Settings** on the new play page and choose WebGL 2, or [open WebGL 2 directly](https://icewing.net/play/?renderer=webgl2). Press **Enter** again. Open `play/` without the query to restore automatic selection. In WebGL 2, the game uses a single shadow cascade, disables ambient occlusion and limits glow and high resolution textures according to the graphics device. Your saved WebGPU preferences stay intact.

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

The optional AI Made backgrounds are square PNG files in the separate pack. Register `ai-made-asteroids.png`, `ai-made-dunes.png`, `ai-made-forest.png` and `ai-made-glacier.png` like the existing mats in `media/index.json`, with entries under `files` and `image_sizes`. The client requests them when it loads the relevant table. Older packs use the standard mats.

For the three AI Made covers, place `dawn.png`, `frost.png` and `canopy.png` in the pack's `media/menu/` directory, in episode order. Use 3:2 landscape renders without titles. The [cover credits](third-party-assets.md#ai-made-campaign-art) list the ships and backgrounds used for each film. The launcher includes their paths if present. The browser requests the covers only when Campaign opens. The buttons and their labels also work without the artwork.

The build compiles two separate WebAssembly modules. Bevy selects the renderer at compile time. To reuse wasm-bindgen outputs, pass `--generated DIR` with `webgpu/` and `webgl2/` subdirectories, each containing its own `icewing.js` and `icewing_bg.wasm`.

The Windows shortcut [Play-ICE-Wing.cmd](../web/Play-ICE-Wing.cmd) opens the game directly at `play/` on a built site. Keep the preview process running and press Ctrl+C when finished. It serves static files on the loopback interface. Double-clicking index.html cannot load the game modules.

The development server binds only to 127.0.0.1. Another player needs their own copy or the public site URL. Game traffic uses iroh relays independently of where the page is hosted. No central game service, account, API credential or Cloudflare setup is required.

## Public matchmaking

Open **Play Public** for a standard game. For a campaign, select a battle in **Campaign** and open **Matchmaking**. Only people looking for the same battle can be paired. Standard searches stay separate. **Quick match** pairs two people using that button. **Public games** lists players who chose **Host public game**. Pick a host and click **Request game**. Both players must click **Accept** within 30 seconds. Declining a match returns you to the search. **Cancel** stops it. To resume a match, the host selects **Continue** and sends a fresh invite code. The guest uses **Play Private → Join a game**.

The first public search in each launch asks for confirmation. No account, password or additional service configuration is required. Search needs the default online connection and a card pack. Public discovery requires the same protocol and base card pack. The guest still needs the host’s effective card data before play can start. Check for updates and refresh the browser if necessary.

The client sends a temporary identifier, search mode and compatibility information to [nos.lol](https://nos.lol/) and [offchain.pub](https://offchain.pub/) over WebSocket. The announcements use the ephemeral event type in [NIP-01](https://github.com/nostr-protocol/nips/blob/master/01.md). They contain no player name, IP address, invite code or game data. They are public and could be recorded. Relay operators can see the IP connecting to their service. Other clients can learn your display name and selected battle over iroh during pairing, even if the pairing fails. The public announcement omits the battle. When a game connects directly your opponent may see your IP address. Display names are not verified.

Availability and delays depend on the public relays. Keep the tab active while searching. If matchmaking fails, **Play Private** still works by code independently of Nostr. The browser always needs an iroh relay for the game connection.

## Project presentation and downloads

The [project presentation](https://icewing.net/) is the home page. The game and observer use [play/](https://icewing.net/play/). Old `about/` links redirect to the home page with their original query and section. Bookmarks such as `?renderer=webgl2` and observer popups from the old launcher redirect to `play/`. The presentation is in English even for old links with a language parameter. Old GitHub Pages links to the home page and game redirect to icewing.net. Browser storage is separate for each origin.

The home page links directly to [adaptive bots](https://icewing.net/#solo), [matchmaking](https://icewing.net/#online) and the [live observer](https://icewing.net/#spectate). Compare all five difficulty levels, switch camera views of the same engagement and step through a match from planning to the final dice statistics. The camera examples come from a paused local replay. A shared observer link only shows live play.

The opening scene has two actions. **Download** takes you to the platform choices and **Play in browser** opens the game. The gameplay video is in the **Gameplay** section. Mobile browsers use static illustrations, skip the flyby models and wait for you to play the video. Desktop browsers have a **Page motion** switch in the header. The presentation remembers this choice separately from the game settings. The system preference for reduced motion disables animation and hides the switch.

With motion enabled, the opening uses one formation throughout. The browser selects a wide, square or portrait sky. Mouse movement changes the viewing angle slightly. Scroll to bank the formation and accelerate towards the horizon. Scrolling back reverses the flight. The opening animation pauses off screen. Farther down the page, scrolling turns the ships and steps through three views of an engagement. Selecting a camera view manually keeps that view for the rest of the visit.

With motion enabled, the solo and matchmaking scenes use WebGL 2 to rotate the Vulture and the TIE interceptors. The browser loads their meshes and textures from the active game pack as the scenes approach the viewport. The illustrations remain available with reduced motion, an unavailable WebGL context or missing assets. A presentation-only refresh reads the pack name from the launcher under `play/`, so old pack directories can coexist with the current one. A standalone copy without a launcher uses illustrations.

`stage_launcher` in `web/build.py` writes `play/index.html`. The `stage_landing` step writes the root page and the redirect, keeping the styles, scripts, screenshots, video and practice squads under `about/`. After building the new layout once, run these commands from the repository root to refresh just the presentation.

```sh
python -c "from pathlib import Path; from web.build import stage_landing, stage_headers; site = Path('dist/web'); stage_landing(site); stage_headers(site)"
python web/serve.py --site dist/web
```

Open [the local presentation](http://127.0.0.1:8765/). The **App news** section explains the pause in downloadable builds. Publish browser releases without attachments and leave GitHub Latest on v0.8.9 for existing app updaters.

The changelog independently requests up to three stable releases in their original language. If GitHub is unavailable or rate-limited, the page uses `about/releases.json` and tells players it is showing saved notes. Refresh the fallback at release time with the public `tag_name`, `name`, `published_at` and `body` fields of the latest three stable releases. Mark only the entry verified against GitHub’s `releases/latest` endpoint with `"latest": true`. Bump the query parameter on `about/releases.js` in the landing page to refresh the snapshot too.

The 20-second clip uses game demonstrations and a local test match. Playback starts with sound on request. The game effects follow visible maneuvers, shots and impacts. Keep static views of the controls quiet when editing the clip. The ship renders use models and textures from the game pack. See the [third-party credits](third-party-assets.md) and the [Inter license](../web/landing/assets/OFL.txt). Keep invitation codes, profiles and private player names out of replacement footage.

## Search indexing

Only [the home page](https://icewing.net/) belongs in search. Its canonical URL and the only entry in [the sitemap](https://icewing.net/sitemap.xml) must match. Keep the sitemap declaration in `robots.txt` and let crawlers fetch other paths so they can read [Google's noindex directive](https://developers.google.com/search/docs/crawling-indexing/block-indexing). The top-level `404.html` prevents Pages from serving the home page for unknown paths.

The generated [Pages headers](https://developers.cloudflare.com/pages/configuration/headers/) exclude all static responses from search by default. Keep the exception for the exact production home page after the wildcard rule. The game, report page (including the editor) and old presentation redirect also carry a robots meta tag. The reports Function sets its own `X-Robots-Tag` on all JSON responses, including replies, pagination and errors. Anyone with the public URL can still read reports. Only the editor key authorizes changes.

For the production deployment only, pass the current Search Console tag's `content` value to `stage_landing(site, google_verification=value)` before generating the manifest. Run `stage_headers(site)` too. Keep this value out of downloadable builds. Check the home page still contains the verification tag after publishing. Only submit the root URL and the one-entry sitemap to Search Console. Never submit the editor bookmark to any external tool.

Run [the local Pages test](../web/test_bugs.py) on a full export. After deployment, check the canonical home page returns 200 without `noindex`, the sitemap is XML and the static paths, technical host and public JSON responses include `noindex`. Check with GET because the API rejects HEAD. Recheck old cached files after a header change. Older Pages deployments keep their own Functions and headers, even when the main domain has moved on.

## Public bug reports

[Bug reports](https://icewing.net/bugs) is a public list with a form. Reports appear immediately, newest first. Anyone can read or post without an account. Each report shows **Open** or **Fixed** and an optional public reply from ICE-Wing. The original report stays public and cannot be changed through the API. Leave out personal details, invite codes and observer links. The game adds the displayed version, platform and protocol to the description only when the player chooses **Publish report**.

The static page uses [one Pages Function](../web/functions/api/bugs.js) and a D1 database. The website and the game use the same JSON API.

- `GET /api/bugs` returns `reports` and `next`. For older entries call `GET /api/bugs?before=<next>` until `next` is null. Each page contains at most 20 reports. The query looks up at most 21 reports and their updates by primary key. Reports without updates have `reply: ""`, `fixed: false` and `revision: 0`. Valid editor requests also get a top-level `editor: true`.
- `POST /api/bugs` accepts a JSON object with a title of 1–120 characters and a description of 1–3000 characters. HTTP 201 returns the report with a numeric ID and UTC timestamp. Exact duplicates return 409. The game and website keep a draft after a failed request. Check the list before resending if the response was lost.
- `PATCH /api/bugs` requires editor access and a JSON object with exactly `id`, `revision`, `reply` (0–3000 characters) and `fixed` (boolean). HTTP 200 returns the updated report. A missing or invalid key gives 403, a missing report gives 404 and a stale revision gives 409. The server checks the revision in the write statement and increments it on success.
- Reports are plain text. The service uses a separate keyed tag of the connecting IP to enforce a one-minute cooldown. A new valid submission clears expired tags. The reports database stores no raw IP, chat, logs, saves or player IDs. Cloudflare sees web requests. People behind one IP share the limit. The limit cannot prevent distributed spam.

The [build script](../web/build.py) stages `bugs.html`, its assets and `_routes.json`. Only `/api/bugs` invokes a Function. Page views, downloads of game assets and matches do not require a database call. The game works even when bug reporting is unavailable. See [Pages pricing](https://developers.cloudflare.com/pages/functions/pricing/), [D1 pricing](https://developers.cloudflare.com/d1/platform/pricing/) and [database limits](https://developers.cloudflare.com/d1/platform/limits/). Monitor actual requests, rows read and written, and database size in Cloudflare.

### Editor bookmark

Open the private bookmark and choose **Reply & status**. Save a single public reply, mark **Fixed**, or do both at once. Edit the same reply later, clear it to remove it or uncheck **Fixed** to reopen the report. Use **Open public page** for a link to share with players.

Anyone with the bookmark can edit all reports. The page reads the random key from the URL fragment and sends it only in the `Authorization` header of same-origin API requests. The bookmark stays in the address bar and may be saved by browser history or bookmark sync. Keep it out of screenshots, logs, Git, chat and published files. The database holds only its SHA-256 digest. Editing stays disabled until the administrator installs a verifier.

To issue or replace the production bookmark, run the following in PowerShell from the checked Pages deployment directory after applying the schema. Use the actual path to [editor_link.py](../web/bugs/editor_link.py) and a new filename in a private folder outside the repo. The script creates a Windows shortcut and prints only the SQL for its verifier. Check the destination database before executing it.

```powershell
$sql = python /path/to/web/bugs/editor_link.py "$env:LOCALAPPDATA\ICE-Wing-editor.url"
if ($LASTEXITCODE -eq 0) { wrangler d1 execute BUGS --remote --command $sql }
```

The new verifier invalidates the previous link. To disable editing without issuing another bookmark, run `DELETE FROM editor_access WHERE id = 1` on the same D1 binding. Ordinary site deployments preserve access.

### Deploy an update to Pages

Use a clean deployment directory with separate `site/` (the checked public export, including `_headers` and `_routes.json`) and `functions/` (copy [web/functions](../web/functions)). Run Wrangler from their parent directory. Keep Wrangler config, local state, database files and tests outside `site/`. Keep the existing binding for the production project. A dashboard drag-and-drop upload omits the Function.

1. Download the current configuration with `wrangler pages download config icewing`. Verify `pages_build_output_dir` points to `./site` and the D1 binding `BUGS` uses the existing database `icewing-bugs`. For a separate instance, create its own D1 database and bind that instead. Keep previews isolated from the production database.
2. On initial setup and when upgrading the original public list, apply [schema.sql](../web/bugs/schema.sql) to the intended database before deploying the Function. Use `wrangler d1 execute BUGS --remote --file <path-to-web/bugs/schema.sql>`. The new `report_updates` and `editor_access` tables are separate from existing reports. Reapplying the schema preserves entries and keys.
3. Check the export, compare its manifest with the previous version and test locally. For production use `wrangler pages deploy site --project-name icewing --branch main`. Verify the home page, `/play/`, `/bugs` and the JSON at `/api/bugs`. Do not submit a test report to the public list.

### Local database test

Use a disposable local Pages workspace as above with a local D1 binding named `BUGS`. These commands use Wrangler's local database only. Start from an empty local database or wait one minute between test runs. Use the actual path to [schema.sql](../web/bugs/schema.sql).

```sh
wrangler d1 execute BUGS --local --file /path/to/web/bugs/schema.sql
wrangler d1 execute BUGS --local --command "INSERT INTO editor_access VALUES (1, X'ee4caa5518a866f33e174d6e71ba3961a86ca00a7486b132e5a9f01bfaa1d794')"
wrangler d1 execute BUGS --local --command "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<21) INSERT INTO reports(title,description,fingerprint) SELECT 'Example '||i,'Local test only.',randomblob(32) FROM n"
wrangler pages dev --local --ip 127.0.0.1 --port 8793
```

The verifier above is for the public test fixture only. Never install it remotely. In another terminal at the repository root, run `python web/test_bugs.py` (optionally with `--browser firefox` or `--browser webkit`). It submits to loopback only. The static server `web/serve.py` has no database and only previews the page layout.

## Static hosting

Upload the contents of a clean output directory to a trusted HTTPS origin. A subdirectory works. The game needs only static file hosting. Keep the original file names. Exclude local build markers such as .icewing-static and .nojekyll from Cloudflare Pages. Include the generated `_headers` file so browsers can reuse game files with a content hash in the URL for up to a year. Serve JavaScript as text/javascript. The .bin files contain compressed bytes decoded by the client. Serve them as ordinary files without adding a gzip Content-Encoding header to the already compressed data. Revalidate both the home and game HTML files and cache the content-addressed assets. Use a fresh output directory for releases so old assets from local iterations are excluded.

The loader prepares the rules, card data and a small set of common table assets. It reuses the launcher's images in the game menu. Once you submit a squad, the browser can prepare its ship models and textures while you wait for the other player. In Solo this also works for the bot's chosen squad. Your opponent's private list stays on their device until the normal squad exchange. Most art and models load on demand.

A shared `play/#watch=…` link launches a separate client. A local replay pop-up can reuse the compiled module and immutable bundle without receiving the player's live memory. If the host enforces a content security policy, permit WebAssembly compilation, same-origin asset fetches and the iroh HTTPS and secure WebSocket endpoints. Host the game on an origin you trust because scripts on that origin share browser storage.

Before publishing, include the matching source, notices and applicable asset permissions. See [asset provenance](third-party-assets.md) and [the portable build notes](portable.md). Building the site never publishes it.

## Checks

For the in-game keyboard, run `python web/test_keyboard.py --site dist/mobile-web` with Playwright and a desktop Chromium browser installed. Supply `--executable` to select an installed Chromium binary. The test uses two real window sizes, selects the touch layout, checks that the canvas stays put and verifies Apply, Cancel and field isolation.

```sh
cargo clippy --locked -p icewing-app --target wasm32-unknown-unknown --features webgpu --profile web -- -D warnings
cargo clippy --locked -p icewing-app --target wasm32-unknown-unknown --features webgl2 --profile web -- -D warnings
python -m pip install playwright Pillow
python -m playwright install chromium
python web/test_graphics.py --site dist/web
python web/test_menu.py
python web/test_blitzwing.py --site dist/web
python web/test_blitzwing.py --site dist/web --guest webgl2
python web/test_observer.py
python web/test_landing.py --site dist/web
python web/test_preload_hulls.py --site dist/web --renderer webgl2
python web/test_preload_hulls.py --site dist/web --renderer webgpu
python web/test_trilogy_rules.py
python web/test_trilogy_rules.py --pack pack
python web/test_trilogy.py --site dist/web --renderer webgl2
python web/test_trilogy.py --site dist/web --renderer webgpu
# For packs with the four AI Made backgrounds
python web/test_trilogy.py --site dist/web --renderer webgl2 --maps
python web/test_campaign.py --site dist/web --renderer webgl2
python web/test_campaign.py --site dist/web --renderer webgpu
python web/test_campaign_private.py --site dist/web --battle trench --guest webgpu --resume
python web/test_campaign_private.py --site dist/web --battle yavin --resume
python web/test_campaign_private.py --site dist/web --battle coruscant --regular
python web/test_campaign_private.py --site dist/web --battle endor --guest webgpu
python web/test_card_rules.py
python web/test_card_support.py --site dist/web
python web/smoke.py --site dist/web --renderer webgpu
python web/smoke.py --site dist/web --renderer webgl2
```

The AI Made rule checks compile a small WASM harness and run it in Chromium. They cover all 21 missions, Rebel and Imperial formations, scoring boundaries, end conditions, Undo and saved replays. Use the optional `--pack` argument to verify every pilot's faction and compare the two squads' base XWA points. The UI checks open each film’s battle list, verify pilots from both sides in the saves and resume the first mission after playing the other two.

The solo Classics checks cover mission selection on touch and desktop, Back and Escape, a difficulty change, the pilots in each formation and the initial Undo boundary. They check bot progress, launcher resume and the separate saves for all three missions in one profile. The private checks use two isolated browser profiles and a real iroh connection. They verify the two formations and identical saves in Planning. The resume check reconnects both browsers and confirms a new chat entry on both sides.

The card support check compares the same tutorial activation in None and May. It verifies that the selected S-foils open automatically only in May and stay closed after Undo. It also fills a two-slot queue and removes a waiting ability. Two private players then propose different modes, limits and May choices. The test checks the highlights, copying in both directions, revocation after an edit and the two separate confirmations. No native game client is needed.

To compare launch times, install Pillow and use the same network limit, renderer and time in the launcher for both builds. Each run opens a fresh browser profile. The test records the request, compilation, instantiation, Enter key and first canvas draw submission after the launcher disappears. It reports medians from DOM readiness and from Enter. Use `--delay 0` for an immediate launch and omit `--mbps` for an unthrottled loopback connection. The optional rate limit also adds 30 ms of simulated latency. Run each measurement separately with other tests stopped.

```sh
python web/bench_start.py --site dist/web --renderer webgl2 --delay 3000 --mbps 40 --runs 3
python web/bench_start.py --site dist/web --renderer webgpu --delay 3000 --mbps 40 --runs 3
```

For a replay with ship models, add `--save path/to/synthetic.icesave --expect-ships` to each smoke test. The desktop tests use a fresh Chromium profile with software graphics. They exercise input, interface audio, graphics selection, local settings and the optional replay window. They do not measure hardware frame rates. Follow the [physical device checks](android.md#checks-on-real-hardware) separately for touch, text entry and mobile performance.

To measure software rendering, use a synthetic save with the first pilot from each squad still on the table at the last event. Run each test on its own. The benchmark verifies SwiftShader and checks for visible camera motion before timing three six-second runs per scene. It measures the intervals between game draws in WebGL 2 or canvas texture acquisitions in WebGPU. These timings do not include presentation on a physical display.

```sh
python -m pip install Pillow
python web/bench.py --save path/to/synthetic.icesave --renderer webgl2
python web/bench.py --save path/to/synthetic.icesave --renderer webgpu
```

For a network test, use separate browser profiles, or use one browser and an online desktop client. Choose **Play Private** on both sides. Host a game, copy the invitation, join, and paste [Rebels](scripts/yasb-rebels.txt) and [Empire](scripts/yasb-empire.txt) in the two import windows. Both squads should appear together. Check the [mission, reroll and obstacle steps](playtest.md#set-up-a-mission-with-obstacles). Reload the guest and join again with the same code. Verify that the guest catches up to the host.

Run `python web/test_manual.py --site dist/web --cli target/debug/icewing-cli.exe` to test **Manual** in a private game. Two isolated Chromium profiles run WebGL 2 and WebGPU with software rendering. The host gives Biggs a Focus, passes control and the guest gives the same ship an Evade. The test replays both saves after each vote. It requires two approvals for the batch and two more to reverse it. It uses the iroh relay and does not enter public matchmaking.

Run the following checks with Playwright, Chromium and Pillow. They pair WebGL 2 and WebGPU profiles through iroh. Playwright simulates the discovery relays, including one refusal, so the tests stay out of the public queue. They check consent, mutual acceptance, matching saves, isolation of different battles and disconnection from discovery.

```text
python web/test_matchmaking.py --site dist/web
python web/test_matchmaking.py --site dist/web --battle endor
python web/test_matchmaking.py --site dist/web --battle trench
python web/test_matchmaking.py --site dist/web --battle coruscant --host-browse
python web/test_matchmaking.py --site dist/web --battle endor --opponent-battle coruscant
```

To time a browser guest, build the CLI and use a pack matching the site's card data. The test starts a local CLI host and an isolated Chromium profile. It uses public iroh relays, so use only a synthetic save. Omit `--save` for a new lobby.

```sh
cargo build --locked -p icewing-cli
python web/test_join.py --cli target/debug/icewing-cli.exe --pack path/to/pack --renderer webgl2
python web/test_join.py --cli target/debug/icewing-cli.exe --pack path/to/pack --renderer webgpu --save path/to/synthetic.icesave
```

The test joins twice with the same profile and compares the state hashes from both saves after each run. Each `sync_ms` measures from releasing **Join** to saving a new host message sent while the guest was away. Each `ack_ms` measures from pressing Enter to saving the guest's confirmed chat message. These are end-to-end timings for simple actions, including browser input and storage. Rolls and multi-step actions may require more round trips.

Run `python web/test_pair.py --cli target/debug/icewing-cli.exe --renderer webgl2` to test two browser profiles on the same machine. The test uses synthetic squads, SwiftShader and public iroh relays. It checks the host and guest saves by replay, records the initial load separately from still and moving views, and measures confirmation times for mission selection, chat and the opening roll. Use `--renderer webgpu` to exercise the other backend. The two profiles share CPU time. These numbers do not predict frame rates on separate devices.
