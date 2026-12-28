const release = {"root": "pack-ad1a4f09ee64e405", "glue": "client-6bd8546608bd42fc.js", "game": "client-1b58416030f5bb6c.bin", "data": "cards-d1075649424b3ca6.bin", "bytes": 18943091};
// build.py inserts the content-addressed release descriptor above this module.
const $ = id => document.getElementById(id);
const launch = $("launch");
const key = $("key");
const progress = $("progress");
const status = $("status");
const retry = $("retry");
const canvas = $("icewing");
const origin = location.origin;
const pointer = matchMedia("(any-pointer: fine)");
let ready = false;
let starting = false;
let fatal = false;
let mode = "play";
let watcher;
let observerPort;
let parentPort;
let code;
const packets = [];

function fail(message) {
  fatal = true;
  key.hidden = progress.hidden = true;
  launch.hidden = false;
  status.textContent = message;
  retry.hidden = false;
}
globalThis.icewingObserverError = message => fail(message);
retry.onclick = () => location.reload();

// Feature checks are a usability gate. No fingerprinting or stored device identity.
function checkDevice() {
  if (!isSecureContext) return "Open the game over HTTPS or localhost.";
  if (/iPhone|iPod|Android.*Mobile|Windows Phone/i.test(navigator.userAgent))
    return "Play on a computer or Chromebook with a keyboard and mouse or trackpad.";
  if (!pointer.matches) return "Connect a mouse or trackpad and a keyboard to play.";
  if (!navigator.gpu) return "WebGPU is unavailable. Try a current desktop browser with hardware acceleration enabled.";
  if (!globalThis.WebAssembly || !globalThis.DecompressionStream)
    return "This browser cannot load ICE-Wing. Please update your browser.";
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
  key.hidden = !!problem;
}

async function start() {
  if (fatal || starting) return;
  const problem = checkDevice();
  if (problem) return prompt();
  starting = true;
  key.hidden = true;
  progress.hidden = false;
  status.textContent = "Checking graphics support…";
  const gpu = await navigator.gpu.requestAdapter();
  if (!gpu) return fail("No WebGPU adapter is available. Enable graphics acceleration or try another computer.");
  let received = 0;
  let previous = -1;
  async function load(name, type) {
    const response = await fetch("./" + name);
    if (!response.ok) throw new Error("Could not load " + name + " (" + response.status + ")");
    const count = new TransformStream({
      transform(chunk, controller) {
        received += chunk.byteLength;
        const percent = Math.min(100, Math.floor(100 * received / release.bytes));
        if (percent !== previous) {
          progress.value = percent / 100;
          status.textContent = percent < 100
            ? "Loading ICE-Wing · " + percent + "%"
            : "Starting the 3D table…";
          previous = percent;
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
    import("./" + release.glue),
    code || Promise.all([
      WebAssembly.compileStreaming(load(release.game, "application/wasm")),
      load(release.data, "application/octet-stream").then(r => r.arrayBuffer())
    ])
  ]);
  const [wasm, data] = parts;
  code = parts;
  progress.value = 1;
  status.textContent = "Starting the 3D table…";
  const length = new DataView(data).getUint32(0, true);
  const { index, media } = JSON.parse(new TextDecoder().decode(new Uint8Array(data, 4, length)));
  const files = new Set([...Object.keys(index), ...media]);
  const offset = 4 + length;
  Object.assign(globalThis, {
    icewingRead(name) {
      const row = index[name];
      if (row) return new Uint8Array(data, offset + row[0], row[1]);
    },
    icewingExists: name => files.has(name),
    icewingFiles: dir => Object.keys(index).filter(k => k.startsWith(dir + "/")).map(k => k.slice(dir.length + 1)),
    icewingAssetRoot: () => release.root,
    icewingMode: () => mode,
    icewingReady() {
      if (fatal) return;
      ready = true;
      launch.hidden = true;
      canvas.focus({ preventScroll: true });
    }
  });
  await module.default({ module_or_path: wasm });
}

function problem(error) {
  if (/Using exceptions for control flow/.test(String(error))) return;
  console.error(error);
  if (!ready || error instanceof WebAssembly.RuntimeError)
    fail("ICE-Wing could not " + (ready ? "continue" : "start") + ". Check the connection and graphics support, then retry.");
}
window.addEventListener("unhandledrejection", e => problem(e.reason));
window.addEventListener("error", e => {
  if (e.error instanceof WebAssembly.RuntimeError) problem(e.error);
});
canvas.addEventListener("contextmenu", e => e.preventDefault());
canvas.addEventListener("wheel", e => e.preventDefault(), { passive: false });

// Keep the browser's real clipboard events, which bevy_egui already receives
// on document. A shortcut must never type the literal 'v' into an invite.
let selectAll = false;
window.addEventListener("keydown", e => {
  if (!ready || e.isComposing || e.altKey || !(e.ctrlKey || e.metaKey)) return;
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
let tipTimer;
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
      const tip = $("paste-tip");
      tip.textContent = "Click the text field and press Ctrl+V or ⌘V to paste.";
      tip.hidden = false;
      clearTimeout(tipTimer);
      tipTimer = setTimeout(() => { tip.hidden = true; }, 4500);
    });
  }
  if (paste?.field === field && paste.text !== undefined) {
    const result = paste.text;
    paste = undefined;
    return result;
  }
};

// A transferred message port binds the public renderer to its opener. The URL
// never contains a join ticket, a replay path, user names or the session log.
Object.assign(globalThis, {
  icewingWatch(view, fullHD) {
    if (mode !== "play") return false;
    const size = fullHD ? "width=1920,height=1080" : "width=1280,height=720";
    const child = window.open("./#observer", "_blank", "popup," + size);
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
        child.postMessage({ view, code, game: release.game, data: release.data }, origin, [port2]);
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

if (location.hash === "#observer" && window.opener) {
  document.title = "ICE-Wing Observer";
  status.textContent = "Opening the observer…";
  const timer = setTimeout(() => fail("Open a new observer from the game menu."), 15000);
  const connect = e => {
    if (e.origin !== origin || e.source !== window.opener || !e.ports[0]) return;
    if (e.data.view !== "live" && !/^profile\/saves\/[^/\\]+\.icesave$/.test(e.data.view)) return;
    window.removeEventListener("message", connect);
    clearTimeout(timer);
    mode = e.data.view;
    if (e.data.game === release.game && e.data.data === release.data) code = e.data.code;
    parentPort = e.ports[0];
    parentPort.onmessage = event => {
      if (event.data instanceof Uint8Array) packets.push(event.data);
    };
    start().catch(problem);
  };
  window.addEventListener("message", connect);
  window.opener.postMessage("icewing:connect", origin);
} else {
  prompt();
  pointer.addEventListener("change", prompt);
  window.addEventListener("keydown", e => {
    if (!e.isTrusted || starting || fatal || e.repeat || e.isComposing || e.target.closest("a, button")) return;
    if (e.key === "Enter" && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      start().catch(problem);
    }
  });
}
