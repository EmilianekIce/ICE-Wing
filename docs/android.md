# ICE-Wing for Android

The [Android APK](https://icewing.net/#download) bundles the [browser game](web.md), both renderers, the card snapshot and the table assets. It runs in Android System WebView. Installing the APK does not change the version at [icewing.net](https://icewing.net/play/).

## Play on a physical device

Use Android 11 or later with an up-to-date System WebView and WebGL 2 or WebGPU. The APK requests internet access for game connections. A device can meet the Android version requirement but lack a compatible graphics driver or sufficient memory. Start with **Auto** and use **Settings → Use WebGL 2 compatibility mode** if needed.

Open the APK on the device and follow the Android installation prompts. Launch **ICE-Wing**. The app always uses touch controls and identifies itself as mobile for public matchmaking. It handles rotation without reloading the table. Android Back closes a replay, tutorial or credits window. At the main table it puts the app in the background. Keep the game in the foreground during network play, as Android may suspend it.

The profile, local saves and rejoin keys are separate from Chrome and other browsers. Retain the app data when installing updates. Uninstalling or clearing storage removes local progress. The browser handles links to the project, donations and the public bug report form. A shared observer link points to the public site. Use the same game protocol and card data at both ends.

See [touch controls](web.md#touch-controls) for the ship selector, tap placement, zoom, cards and panel sizes. The app always skips animations and shows the results of rolls immediately.

## Updates

The release app (net.icewing.game) checks GitHub Releases on the launcher screen. It checks again when you return there after six hours, or after a minute if the network was unavailable. Starting a match keeps the prompt out of play. A check contacts GitHub directly and sends no game profile or saves.

Choose **Download** when you are ready for a full APK download. Keep the app running. The app checks the GitHub SHA-256 digest, package name, version and signing certificate. Choose **Install** and confirm in Android. If Android asks for permission to install apps from ICE-Wing, you can decline and install the official APK manually instead. Keep the existing app installed to retain your profile.

An earlier development preview (net.icewing.preview) remains a separate app. Install the release once to receive updates. The preview profile stays in the preview.

## In-game keyboard

Tap a game text field to use the built-in English QWERTY keyboard. The Android app draws the editor above the game and keeps the table at its current size. **Apply** replaces the original text. **Cancel** or Android Back discards the edit. The keyboard only runs inside ICE-Wing and requires no system keyboard registration.

- Use **Shift** for a capital or tap twice for **Caps**. Tap **123** for digits and punctuation, **#+=** for more symbols and **ABC** to return. Hold Backspace to keep deleting.
- Touch the text to move the cursor or select a range. **Paste** reads plain text from the clipboard only when pressed. No game suggestions are shown.
- **System** opens your device's input method on request. **ICE-Wing** restores the built-in keys. Each new edit starts with ICE-Wing.

## Build the local preview

Use Python 3.11+, a JDK (tested with 25), Android SDK Platform 36 and Build Tools 36.0.0. Set `JAVA_HOME` and `ANDROID_HOME`. Follow the [web build instructions](web.md#build-a-static-site) for the WASM prerequisites. From the repository root, with the same clean input pack and Rust dependency notices used for your site, run

```sh
python docs/scripts/rust-licenses.py
python web/build.py --pack pack --out dist/mobile-web --rust-notices scratch/Rust-dependencies.txt
python android/build.py
```

For an existing web export, use `python android/build.py --site dist/mobile-web`. The output is `dist/ICE-Wing-mobile.apk`. For another build of this version, supply a new path and increment the revision, for example `--out dist/ICE-Wing-mobile-2.apk --revision 2`. The script refuses to overwrite an existing APK.

The package name is `net.icewing.preview`. The first build generates a local development signing key under `~/.android/icewing-preview.p12`. Retain this file to install upgrades in place. The key uses a development password and is unsuitable for production releases. This script never installs an APK, connects to a device or publishes a release.

The script selects the current launcher and referenced media instead of packaging old builds, the web tour or developer files. It checks the media digest, runs Java tests on the host for asset paths and MIME types, verifies APK alignment and signing, then compares every embedded web file against the original by SHA-256. These checks do not exercise Android rendering, touch controls or connectivity.

## Build the official release

The publisher uses a PKCS12 keystore outside the checkout, alias icewing, with its certificate fingerprint recorded in android/release-cert.sha256. Pass the keystore path with --release-key and supply its password on standard input through a secure local prompt or secret manager. Never commit the keystore, password or password file. For example, for 0.8.5 the output name must be ICE-Wing-0.8.5-android.apk. Use a fresh web export from the same source revision. Upload the signed file to the matching stable GitHub release before marking it Latest. Keep the package name and signing key across releases.

## Checks on real hardware

1. Launch the APK with no network. Open **Play with a bot**, set a name with the on-screen keyboard, import or draw a squad, place ships and rotate the device. Rotate while editing and verify that the draft survives. Check Cancel, Apply, long deletion, explicit paste, input method switching and the table size. Inspect frame rate, buffer size and renderer in **Settings → Graphics**. Repeat during combat after the device has warmed up.
2. Verify taps on cards, manual **Done** windows and selection of a ship adjacent to another. Move and zoom the table while checking that it never confirms an action as a side effect. Start a tutorial, return to the table and reopen a saved game from History.
3. With the network connected, copy the private invite to a compatible desktop and test the reverse direction. Where WebView denies clipboard access, long-press in the text field to copy or paste. Rejoin using the same profile.
4. With two consenting players, test public browsing, hosting and quick match with and without phones. Check both players' consent. Verify the observer link with a separate browser. Do not send sample bug reports to production.

## WebView integration

The APK serves `/play/` from its own [local HTTPS origin](https://developer.android.com/develop/ui/views/layout/webapps/load-local-content) through [WebViewClient](https://developer.android.com/reference/android/webkit/WebViewClient). It disables file and content URI access. A local file miss returns 404. The launcher receives gzip-compressed WASM and card bundles as octet streams and decompresses them once. [WebChromeClient](https://developer.android.com/reference/android/webkit/WebChromeClient) hosts additional windows for History and Tutorial. A single named prompt from the active local game opens the editor and returns immediately. The app returns one JSON-quoted string or a cancellation to the originating game window. No Java object is exposed to page scripts.
