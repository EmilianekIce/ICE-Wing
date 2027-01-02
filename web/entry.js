// build.py inserts the content-addressed release descriptor above this module.
const $ = id => document.getElementById(id);
const launch = $("launch");
const key = $("key");
const quality = $("quality");
quality.value = "";
globalThis.icewingLaunchQuality = () => observer || practice ? "" : quality.value;
const navigation = launch.querySelector("nav");
const graphics = $("graphics");
const preferences = $("preferences");
let section = "";
globalThis.icewingLaunchSection = () => observer || practice ? "" : section;

function settings(open) {
  preferences.hidden = !open;
  graphics.setAttribute("aria-expanded", String(open));
}
graphics.onclick = () => settings(preferences.hidden);
document.addEventListener("pointerdown", e => {
  if (!preferences.contains(e.target) && !graphics.contains(e.target)) settings(false);
});
quality.onchange = () => {
  settings(false);
  $("play").focus();
};
document.addEventListener("keydown", e => {
  if (e.key === "Escape" && !preferences.hidden) {
    settings(false);
    graphics.focus();
  }
});
function hideMenu() {
  key.hidden = navigation.hidden = true;
  settings(false);
}

// A small hint for future visits. Only the game decodes saves and chooses which
// file to resume. Never accept a path, invitation or game action from a URL.
const marker = "icewing:resume:";
globalThis.icewingMarkResume = (path, active) => {
  if (observer || practice || !/^profile\/saves\/host-[^/]+\.icesave$/.test(path)) return;
  const id = marker + path.slice(0, -".icesave".length);
  try {
    if (active && localStorage.getItem("icewing:v1:" + path)) {
      localStorage.setItem(id, "1");
    } else {
      localStorage.removeItem(id);
    }
  } catch { /* Optional, including when a full profile cannot store the hint. */ }
};
function hasResume() {
  return Object.keys(localStorage).some(k => k.startsWith(marker + "profile/saves/host-") &&
    localStorage.getItem("icewing:v1:" + k.slice(marker.length) + ".icesave"));
}
const progress = $("progress");
const status = $("status");
const retry = $("retry");
const canvas = $("icewing");
const origin = location.origin;
const compat = new URLSearchParams(location.search).get("renderer") === "webgl2";
const switchRenderer = $("renderer");
if (compat) {
  $("compat").href = switchRenderer.href = "./";
  $("compat").textContent = switchRenderer.textContent = "Use automatic graphics selection";
}
// An input preference never changes the device reported to a match partner.
// Keep it stable through rotation, desktop mode on a tablet and attaching a mouse.
const phone = /ICEWingAndroid\/|iPhone|iPod|iPad|Android|Windows Phone/i.test(navigator.userAgent)
  || navigator.userAgentData?.mobile === true || (navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1);
const touch = $("touch");
touch.checked = phone || matchMedia("(pointer: coarse)").matches ||
  (navigator.maxTouchPoints > 0 && !matchMedia("(any-pointer: fine)").matches);
$("layout-option").hidden = phone;
globalThis.icewingPhone = () => phone;
globalThis.icewingTouch = () => phone || touch.checked;
function applyLayout() {
  document.body.classList.toggle("touch", icewingTouch());
}
applyLayout();
touch.onchange = () => {
  applyLayout();
  prompt();
};
let ready = false;
let starting = false;
let fatal = false;
// Only an observer address can carry data in the URL. A local save always
// requires the private MessagePort handshake with the game window below.
const remote = location.hash.startsWith("#watch=");
const popup = location.hash === "#observer" && !!window.opener;
const observer = remote || popup;
const practice = location.hash === "#practice" && !!window.opener;
let mode = remote ? location.hash.slice(1) : practice ? "practice" : "play";
globalThis.icewingObserverLink = token => {
  const url = new URL("./", location.hostname === "appassets.androidplatform.net"
    ? "https://icewing.net/play/" : location.href);
  url.hash = "watch=" + token;
  return url.href;
};
// Pasting a link into an already open launcher or another live view may
// change only the fragment. Never reload an active player's game here.
window.addEventListener("hashchange", () => {
  if (remote || (!starting && !popup && location.hash.startsWith("#watch="))) location.reload();
});
let watcher;
let observerPort;
let parentPort;
let code;
let client;
const packets = [];

// winit sizes the drawing buffer from the canvas's CSS content box × DPR.
// Scale its parent back to the viewport so pointer offsets and rendering use
// the same coordinates. Preserve the aspect ratio, including on ultrawide screens.
function configureResolution(software) {
  const surface = canvas.parentElement;
  let budget;
  let displayHeight;
  function resize() {
    displayHeight = innerHeight * devicePixelRatio;
    const pixels = innerWidth * innerHeight * devicePixelRatio ** 2;
    const scale = pixels > budget ? Math.sqrt(budget / pixels) : 1;
    surface.style.width = surface.style.height = scale === 1 ? "" : scale * 100 + "%";
    surface.style.transform = scale === 1 ? "" : "scale(" + 1 / scale + ")";
  }
  globalThis.icewingSoftware = () => software;
  globalThis.icewingDisplayHeight = () => displayHeight;
  globalThis.icewingResolution = height => {
    const next = height ? height * height * 16 / 9 : Infinity;
    if (budget === next) return;
    budget = next;
    resize();
  };
  window.addEventListener("resize", resize);
  // Moving the window to another display can change DPR alone.
  function watchDpr() {
    matchMedia("(resolution: " + devicePixelRatio + "dppx)").addEventListener("change", () => {
      resize();
      watchDpr();
    }, { once: true });
  }
  watchDpr();
  globalThis.icewingResolution(icewingTouch() ? 600 : software ? (observer ? 450 : 720) : 1080);
}

function fail(message) {
  fatal = true;
  hideMenu();
  progress.hidden = $("software").hidden = true;
  launch.hidden = false;
  status.textContent = message;
  if (popup || practice) {
    status.textContent += " Close this window and reopen it from ICE-Wing.";
    return;
  }
  retry.hidden = false;
  $("desktop").hidden = remote;
  switchRenderer.hidden = !compat && client !== release;
}
globalThis.icewingObserverError = message => fail(message);
retry.onclick = () => location.reload();

// Feature checks are a usability gate. No fingerprinting or stored device identity.
function checkDevice() {
  if (!isSecureContext) return "Open the game over HTTPS or localhost.";
  if (!globalThis.WebAssembly || !globalThis.DecompressionStream)
    return "This browser cannot load ICE-Wing. Please update your browser.";
  if (remote) return;
  try {
    localStorage.setItem("icewing:test", "1");
    localStorage.removeItem("icewing:test");
  } catch {
    return "Allow site storage to keep your game saves and settings on this device.";
  }
}

function prompt() {
  if (starting || fatal) return;
  const problem = checkDevice();
  status.textContent = problem || "";
  key.hidden = navigation.hidden = !!problem;
  if (problem) settings(false);
  $("resume").hidden = !!problem || !hasResume();
  $("controls").textContent = problem ? "" : icewingTouch()
    ? "Tap to select · Two fingers to pan and zoom" : "Enter · Open game menu";
  return !problem;
}

// Test a throwaway canvas. Bevy creates the context on the game canvas.
function probeWebGL2() {
  let gl;
  try {
    gl = document.createElement("canvas").getContext("webgl2");
    if (!gl || gl.isContextLost()) return;
    // Use this optional hint only for this decision. Never retain the device name.
    const info = gl.getExtension("WEBGL_debug_renderer_info");
    const renderer = info && gl.getParameter(info.UNMASKED_RENDERER_WEBGL);
    if (!renderer) return "unknown";
    return /swiftshader|llvmpipe|softpipe|swrast|software rasterizer|microsoft basic render driver|mesa offscreen/i.test(renderer)
      ? "software" : "accelerated";
  } catch {
    // Privacy settings can disable the renderer hint on a working context.
    if (gl) return "unknown";
  } finally {
    try { gl?.getExtension("WEBGL_lose_context")?.loseContext(); } catch {}
  }
}

async function probeWebGPU() {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) return;
  const fallback = adapter.info?.isFallbackAdapter ?? adapter.isFallbackAdapter;
  // Some browsers can enumerate the GPU but cannot open the shader compiler
  // or create a device. Catch that before committing to the WebGPU download.
  if (!fallback) {
    const device = await adapter.requestDevice();
    device.destroy();
  }
  return { fallback };
}

async function selectClient() {
  if (!compat) {
    let timer;
    try {
      // Match Bevy's adapter preference. An enabled API can still return no adapter.
      const adapter = await Promise.race([
        probeWebGPU(),
        new Promise(resolve => { timer = setTimeout(resolve, 8000); })
      ]);
      if (adapter) {
        if (!adapter.fallback) return { client: release };
        // WebGL 2 can still have hardware acceleration. Even with both on
        // SwiftShader it has lower frame times during camera movement.
        const gl = probeWebGL2();
        if (gl && gl !== "unknown") return { client: release.webgl2, software: gl === "software" };
        return { client: release, software: true };
      }
    } catch {
      // Some browser/driver combinations reject the request instead of returning null.
    } finally {
      clearTimeout(timer);
    }
  }
  const gl = probeWebGL2();
  if (gl) return { client: release.webgl2, software: gl === "software" };
}

// Let Bevy's normal fetches consume these same-origin preloads. Limit the
// list to shared table pieces, without guessing either player's squad.
function preloadTable(files) {
  const paths = [
    "tokens/arcindicators/SingleArcIndicator.glb", "tokens/arcindicators/DualArcIndicator.glb",
    "tokens/arcindicators/indicadorverm.png", "tokens/arcindicators/indicadorverde.png",
    "tokens/arcindicators/indicadoramar.png", "tokens/objective_new.glb", "tokens/objectiveTokenAMG.jpg",
    "dice/GreenDice.jpg", "dice/RedDice.jpg"
  ];
  // Returning players may have their own mat and dice selected.
  if (!localStorage.getItem("icewing:v1:profile/settings.ron")) {
    paths.push("mats/standard-19-blue-starfield-planets.png", "dice/Attack Dice/Base Red/RedDiceInfinite.jpg",
      "dice/Defence Dice/Base Green/GreenDiceInfinite.jpg");
  }
  for (const path of paths) {
    if (!files.has("pack/media/" + path)) continue;
    const link = document.createElement("link");
    link.rel = "preload";
    link.as = "fetch";
    link.crossOrigin = "anonymous";
    link.fetchPriority = "low";
    link.href = new URL(release.root + "/media/" + path, import.meta.url);
    document.head.append(link);
  }
}

// Use the very same URLs and image request mode as the CSS backgrounds.
// The game can draw labels and buttons even when an image is unavailable.
function menuArtwork() {
  const images = [];
  const blitz = 9;
  const interceptor = new Image();
  interceptor.src = new URL("about/assets/intercept.webp", import.meta.url);
  function load(index) {
    if (images[index]) return images[index];
    const image = new Image();
    image.decoding = "async";
    image.src = new URL(release.menu[index], import.meta.url);
    images[index] = image;
    return image;
  }
  // Only the front-page cards are visible now. The game requests the other
  // covers on opening Campaign, including when entered from the Rust menu.
  launch.querySelectorAll(".modes button").forEach((button, i) => load(button.dataset.section === "blitzwing" ? blitz : i));
  globalThis.icewingMenuImage = (index, width, height) => {
    if (!release.menu[index]) return;
    const image = load(index);
    if (!image.complete || (index === blitz && !interceptor.complete)) return;
    try {
      const buffer = document.createElement("canvas");
      buffer.width = width;
      buffer.height = height;
      const ctx = buffer.getContext("2d", { willReadFrequently: true });
      ctx.drawImage(image, 0, 0, width, height);
      if (index === blitz && interceptor.naturalWidth) {
        const h = height * 0.48;
        const w = h * interceptor.naturalWidth / interceptor.naturalHeight;
        ctx.drawImage(interceptor, (width - w) / 2, (height - h) * 0.4, w, h);
      }
      return new Uint8Array(ctx.getImageData(0, 0, width, height).data.buffer);
    } catch {
      return new Uint8Array();
    }
  };
}

// A single job owns both downloads. Clicking early joins that job, and
// clicking late can use the compiled module and already validated card data.
let preparation;
function prepare(shared) {
  const graphics = selectClient();
  const transfer = new AbortController();
  const job = { graphics, percent: 0 };
  job.result = graphics.then(selected =>
    selected && loadClient(selected.client, shared, job, transfer.signal)
  ).catch(error => {
    // A speculative failure shouldn't close the menu or leave another stream
    // updating the next attempt's progress. A click can retry after reconnect.
    transfer.abort();
    preparation = undefined;
    return { error };
  });
  return job;
}

function showProgress(percent) {
  const backend = client === release ? "WebGPU" : "WebGL 2";
  progress.value = percent / 100;
  status.textContent = percent < 100
    ? "Loading ICE-Wing · " + backend + " · " + percent + "%"
    : "Starting the 3D table…";
}

async function loadClient(target, shared, job, signal) {
  const reusable = shared?.game === target.game && shared.data === release.data && shared.code;
  let received = 0;
  async function load(name, type) {
    // Binaries and on-demand media live next to this module, one level above play/.
    const response = await fetch(new URL(name, import.meta.url), { signal });
    if (!response.ok) throw new Error("Could not load " + name + " (" + response.status + ")");
    const count = new TransformStream({
      transform(chunk, controller) {
        received += chunk.byteLength;
        const percent = Math.min(100, Math.floor(100 * received / target.bytes));
        if (percent !== job.percent) {
          job.percent = percent;
          if (starting && client && !signal.aborted) showProgress(percent);
        }
        controller.enqueue(chunk);
      }
    });
    const data = response.body.pipeThrough(count).pipeThrough(new DecompressionStream("gzip"));
    return new Response(data, { headers: { "Content-Type": type } });
  }
  // Start compiling while bytes arrive. Load only the metadata and the game rules
  // synchronously required at startup. Bevy fetches the rest on demand.
  const [module, parts] = await Promise.all([
    import("./" + target.glue),
    reusable || Promise.all([
      WebAssembly.compileStreaming(load(target.game, "application/wasm")),
      load(release.data, "application/octet-stream").then(r => r.arrayBuffer())
    ])
  ]);
  const [wasm, data] = parts;
  job.percent = 100;
  const length = new DataView(data).getUint32(0, true);
  const { index, media } = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 4, length)));
  const entries = Object.keys(index);
  const files = new Set([...entries, ...media]);
  const offset = 4 + length;
  Object.assign(globalThis, {
    icewingRead(name) {
      const row = index[name];
      if (row) return new Uint8Array(data, offset + row[0], row[1]);
    },
    icewingExists: name => files.has(name),
    icewingFiles: dir => entries.filter(k => k.startsWith(dir + "/")).map(k => k.slice(dir.length + 1)),
    icewingAssetRoot: () => new URL(release.root, import.meta.url).pathname,
    icewingMode: () => mode,
    icewingReady() {
      if (fatal) return;
      ready = true;
      launch.hidden = true;
      canvas.focus({ preventScroll: true });
    }
  });
  if (!observer && !practice && !navigator.connection?.saveData) preloadTable(files);
  // Older --generated builds start the game from default() itself.
  const init = () => module.default({ module_or_path: wasm });
  if (module.startGame) await init();
  return { parts, run: module.startGame || init };
}

async function start(shared) {
  if (fatal || starting) return;
  const problem = checkDevice();
  if (problem) return remote || practice ? fail(problem) : prompt();
  starting = true;
  applyLayout();
  hideMenu();
  progress.hidden = false;
  status.textContent = "Checking graphics support…";
  const job = preparation || prepare(shared);
  const selected = await job.graphics;
  if (!selected) {
    return fail(compat
      ? "This browser could not open a WebGL 2 context. Try automatic graphics selection."
      : "This browser could not start WebGPU or WebGL 2. Try another browser with graphics acceleration.");
  }
  client = selected.client;
  configureResolution(!!selected.software);
  $("software").hidden = !selected.software;
  switchRenderer.hidden = true;
  canvas.dataset.renderer = client === release ? "webgpu" : "webgl2";
  showProgress(job.percent);
  const result = await job.result;
  preparation = undefined;
  if (result.error) throw result.error;
  code = result.parts;
  showProgress(100);
  if (!popup && !practice && client === release) {
    // A driver may hang after adapter selection. Offer another path without
    // interrupting a slow startup or starting a second instance on this canvas.
    setTimeout(() => {
      if (!ready && !fatal) switchRenderer.hidden = false;
    }, 20000);
  }
  await result.run();
}

function problem(error) {
  if (fatal || /Using exceptions for control flow/.test(String(error))) return;
  if (!remote) console.error(error);
  if (!ready || error instanceof WebAssembly.RuntimeError)
    fail("ICE-Wing could not " + (ready ? "continue" : "start") + ". Check the connection and graphics support, then retry.");
}
window.addEventListener("unhandledrejection", e => problem(e.reason));
window.addEventListener("error", e => {
  if (e.error instanceof WebAssembly.RuntimeError) problem(e.error);
});
canvas.addEventListener("webglcontextlost", () => fail("The browser lost its WebGL 2 context. Reopen the game to reconnect."));
canvas.addEventListener("contextmenu", e => e.preventDefault());
canvas.addEventListener("wheel", e => e.preventDefault(), { passive: false });

// A real text control lets the OS handle IME, selection and long-press paste.
// Only commit to the originating egui field, and never forward its clipboard
// events to bevy_egui as a second paste.
const editor = $("editor");
const input = $("game-text");
const keyboard = createKeyboard(editor, input);
const nativeKeyboard = location.origin === "https://appassets.androidplatform.net"
  && navigator.userAgent.includes("ICEWingAndroid/");
let editing;
let completed;
for (const name of ["cut", "copy", "paste", "keydown", "keyup", "input"]) {
  editor.addEventListener(name, e => e.stopPropagation());
}
editor.addEventListener("close", () => {
  keyboard.close();
  if (!$("copy-tip").hidden) {
    input.readOnly = false;
    $("copy-tip").hidden = true;
    editor.querySelector("[value=apply]").hidden = false;
    editor.querySelector("[value=cancel]").textContent = "Cancel";
  } else if (editor.returnValue === "apply") {
    completed = { id: editing, text: input.value };
  }
  editing = undefined;
  input.value = "";
  canvas.focus({ preventScroll: true });
});
globalThis.icewingNativeText = text => {
  if (!nativeKeyboard || editing === undefined || editor.open) return;
  if (typeof text === "string") completed = { id: editing, text };
  editing = undefined;
  canvas.focus({ preventScroll: true });
};
function openEditor(value) {
  if (nativeKeyboard && window.prompt("ICE-Wing:edit:1", value) === "pending") return;
  input.value = value;
  editor.returnValue = "";
  keyboard.open({enabled: icewingTouch()});
  editor.showModal();
  input.focus({ preventScroll: true });
  input.select();
}
globalThis.icewingEdit = (id, value) => {
  if (value !== undefined && editing === undefined && !editor.open) {
    editing = id;
    completed = undefined;
    if (nativeKeyboard) setTimeout(() => openEditor(value), 0);
    else openEditor(value);
  }
  if (completed?.id === id) {
    const text = completed.text;
    completed = undefined;
    return text;
  }
};

// Some touch browsers and WebViews cannot write to the clipboard. Only
// confirm a copy after success, and keep the fallback out of editable fields.
let tipTimer;
function clipboardMessage(text, ms) {
  const tip = $("paste-tip");
  tip.textContent = text;
  tip.hidden = false;
  clearTimeout(tipTimer);
  tipTimer = setTimeout(() => { tip.hidden = true; }, ms);
}
globalThis.icewingCopy = async text => {
  try {
    await navigator.clipboard.writeText(text);
    clipboardMessage("Copied", 2000);
  } catch {
    if (editor.open || editing !== undefined) return;
    $("copy-tip").hidden = false;
    editor.querySelector("[value=apply]").hidden = true;
    editor.querySelector("[value=cancel]").textContent = "Close";
    input.readOnly = true;
    input.value = text;
    editor.showModal();
    input.focus();
    input.select();
  }
};

// Keep the browser's real clipboard events, which bevy_egui already receives
// on document. A shortcut must never type the literal 'v' into an invite.
let selectAll = false;
window.addEventListener("keydown", e => {
  if (!ready || editor.open || e.isComposing || e.altKey || !(e.ctrlKey || e.metaKey)) return;
  switch (e.code) {
    case "KeyA":
      selectAll = true;
      e.preventDefault();
      e.stopImmediatePropagation();
      break;
    case "KeyV": case "KeyX": case "KeyC":
      e.stopImmediatePropagation();
  }
}, true);
globalThis.icewingSelectAll = () => {
  const requested = selectAll;
  selectAll = false;
  return requested;
};

// Read the system clipboard only for an explicit Paste click. Ctrl+V also
// works when the site has no permission to read the clipboard programmatically.
let paste;
globalThis.icewingPaste = (field, clicked) => {
  if (clicked) {
    const request = paste = { field };
    Promise.resolve().then(() => navigator.clipboard.readText()).then(text => {
      if (paste !== request) return;
      if (!text.trim()) throw new Error("empty");
      request.text = text;
      setTimeout(() => { if (paste === request) paste = undefined; }, 2500);
    }).catch(() => {
      if (paste !== request) return;
      paste = undefined;
      clipboardMessage(icewingTouch() ? "Tap the field and use Paste on the ICE-Wing keyboard."
        : "Click the text field and press Ctrl+V or ⌘V to paste.", 4500);
    });
  }
  if (paste?.field === field && paste.text !== undefined) {
    const result = paste.text;
    paste = undefined;
    return result;
  }
};

// The tutorial has its own table. No player session, message port or replay
// is transferred, and finishing it only closes the child window.
let tutorial;
globalThis.icewingOpenPractice = () => {
  if (mode !== "play") return false;
  try {
    if (tutorial && !tutorial.closed) {
      tutorial.focus();
      return true;
    }
    const url = client === release.webgl2 ? "./?renderer=webgl2#practice" : "./#practice";
    tutorial = window.open(url, "_blank", "popup,width=1280,height=800");
    return !!tutorial && !tutorial.closed;
  } catch {
    return false;
  }
};
globalThis.icewingClosePractice = () => {
  if (!practice) return;
  // Some browser settings keep script-opened windows alive after close().
  status.textContent = "Close this window to return to your game.";
  progress.hidden = $("software").hidden = true;
  launch.hidden = false;
  window.close();
};

// A transferred message port binds the public renderer to its opener. The URL
// never contains a join ticket, a replay path, user names or the session log.
Object.assign(globalThis, {
  icewingWatch(view, fullHD) {
    if (mode !== "play") return false;
    const size = fullHD ? "width=1920,height=1080" : "width=1280,height=720";
    const child = window.open(client === release.webgl2 ? "./?renderer=webgl2#observer" : "./#observer", "_blank", "popup," + size);
    if (!child) return false;
    const { port1, port2 } = new MessageChannel();
    observerPort?.close();
    watcher = child;
    observerPort = port1;
    const onMessage = e => {
      if (e.origin !== origin || e.source !== child || e.data !== "icewing:connect") return;
      window.removeEventListener("message", onMessage);
      clearTimeout(timer);
      if (child !== watcher) return;
      // Reuse compiled code and immutable card data. Never forward the player's
      // WebAssembly.Memory, browser storage or a session object to the renderer.
      try {
        child.postMessage({ view, code, game: client.game, data: release.data }, origin, [port2]);
      } catch {
        child.postMessage({ view }, origin, [port2]);
      }
    };
    const timer = setTimeout(() => window.removeEventListener("message", onMessage), 30000);
    window.addEventListener("message", onMessage);
    return true;
  },
  icewingWatching: () => !!watcher && !watcher.closed,
  icewingCloseWatch() {
    observerPort?.close();
    if (watcher && !watcher.closed) watcher.close();
    watcher = observerPort = undefined;
  },
  icewingSendFrame(bytes) {
    if (!watcher || watcher.closed) throw new Error("Observer closed");
    const packet = bytes.slice();
    observerPort.postMessage(packet, [packet.buffer]);
  },
  icewingReadFrame: () => packets.shift(),
});

if (observer) document.title = "ICE-Wing Observer";
if (remote) {
  document.querySelector(".subtitle").textContent = "Live observer";
  $("controls").textContent = "Live only · No replay";
  // Keep the address in the fragment, even when switching renderers.
  switchRenderer.hash = location.hash;
  // Skip the WASM download for malformed v1 links. Rust validates the
  // endpoint and relay before connecting.
  if (/^watch=v1[a-z2-7]{53}$/.test(mode)) {
    start().catch(problem);
  } else {
    fail("This observer link is invalid. Ask a player for a new link.");
  }
} else if (popup) {
  status.textContent = "Opening the observer…";
  const timer = setTimeout(() => fail("The observer could not connect."), 15000);
  const connect = e => {
    if (e.origin !== origin || e.source !== window.opener || !e.ports[0]) return;
    if (e.data.view !== "live" && !/^profile\/saves\/[^/\\]+\.icesave$/.test(e.data.view)) return;
    window.removeEventListener("message", connect);
    clearTimeout(timer);
    mode = e.data.view;
    parentPort = e.ports[0];
    parentPort.onmessage = event => {
      if (event.data instanceof Uint8Array) packets.push(event.data);
    };
    start(e.data).catch(problem);
  };
  window.addEventListener("message", connect);
  window.opener.postMessage("icewing:connect", origin);
} else if (practice) {
  document.title = "ICE-Wing Tutorial";
  document.querySelector(".subtitle").textContent = "Controls tutorial";
  $("controls").textContent = "Your game stays open in the original window.";
  start().catch(problem);
} else {
  if (prompt()) {
    menuArtwork();
    if (!navigator.connection?.saveData) preparation = prepare();
  }
  for (const button of launch.querySelectorAll("button[data-section]")) {
    button.onclick = () => {
      if (starting || fatal) return;
      section = button.dataset.section;
      start().catch(problem);
    };
  }
  window.addEventListener("keydown", e => {
    if (!e.isTrusted || starting || fatal || e.repeat || e.isComposing || e.target.closest("a, button, select")) return;
    if (e.key === "Enter" && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      start().catch(problem);
    }
  });
}
