// Included before entry.js by build.py. Keep selection, clipboard access and
// draft text inside the editor. Only the form's Apply commits a change.
function createKeyboard(editor, field) {
  const pad = editor.querySelector("#keypad");
  const paste = editor.querySelector("#key-paste");
  const toggle = editor.querySelector("#key-system");
  const status = editor.querySelector("#key-status");
  const layer = editor.querySelector("#caret-layer");
  const [before, caret, after] = layer.children;
  const pages = [
    ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
    ["1234567890", "@#%&-+()/=", "!?\"':;_"],
    ["[]{}<>\\|~`", "_^$*€£¥§°•", "+-=÷×:/"],
  ];
  const icons = {
    Shift: "M12 3 2 13h6v8h8v-8h6Z",
    "Caps lock": "M12 2 3 11h5v6h8v-6h5ZM8 21h8",
    Backspace: "M9 5h13v14H9l-7-7ZM12 9l6 6m0-6-6 6",
    Enter: "M20 5v9H4m5-5-5 5 5 5",
  };
  let active = false;
  let page = 0;
  let shift = 0;
  let lastShift = 0;
  let revision = 0;
  let repeat;
  let drag;

  // The readonly control suppresses automatic system keyboards even where
  // inputmode=none is ignored. Draw the insertion point at its text offset.
  function syncCaret() {
    const pos = field.selectionStart;
    layer.hidden = !active || pad.hidden || !editor.open || pos !== field.selectionEnd;
    if (layer.hidden) return;
    before.textContent = field.value.slice(0, pos);
    after.textContent = field.value.slice(pos);
    const y = caret.offsetTop;
    if (y < field.scrollTop) field.scrollTop = y;
    if (y + 22 > field.scrollTop + field.clientHeight) field.scrollTop = y + 22 - field.clientHeight;
    layer.scrollTop = field.scrollTop;
  }
  field.addEventListener("scroll", () => { layer.scrollTop = field.scrollTop; });
  field.addEventListener("select", syncCaret);
  field.addEventListener("pointerup", () => requestAnimationFrame(syncCaret));
  field.addEventListener("keyup", syncCaret);
  window.addEventListener("resize", syncCaret);

  function insert(text, erase = false) {
    if (!active || !editor.open) return;
    revision++;
    status.hidden = true;
    let start = field.selectionStart;
    const end = field.selectionEnd;
    if (erase && start === end && start) {
      start--;
      if (start && field.value.codePointAt(start - 1) > 0xffff) start--;
    }
    field.focus({preventScroll: true});
    field.setRangeText(text, start, end, "end");
    field.dispatchEvent(new Event("input", {bubbles: true}));
    syncCaret();
  }

  async function pasteText() {
    const request = ++revision;
    try {
      const text = await navigator.clipboard.readText();
      if (request !== revision || !editor.open) return;
      if (text) return insert(text);
      status.textContent = "The clipboard is empty.";
    } catch {
      if (request !== revision || !editor.open) return;
      status.textContent = "Choose System, then hold the text field to paste.";
    }
    status.hidden = false;
  }
  paste.addEventListener("click", pasteText);
  field.addEventListener("input", () => revision++);
  field.addEventListener("keydown", event => {
    if (!active || pad.hidden || event.isComposing || event.altKey) return;
    const key = event.key;
    if (event.ctrlKey || event.metaKey) {
      if (key.toLowerCase() !== "v") return;
      pasteText();
    } else if (key === "Backspace") insert("", true);
    else if (key === "Enter") insert("\n");
    else if (key.length === 1) insert(key);
    else return;
    event.preventDefault();
  });

  function draw() {
    pad.replaceChildren();
    const rows = [...pages[page], ""];
    rows.forEach((letters, i) => {
      const row = document.createElement("div");
      row.className = "key-row";
      const key = (label, action) => {
        const button = document.createElement("button");
        button.type = "button";
        if (action) button.dataset.key = action;
        if (icons[label]) {
          const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
          svg.setAttribute("viewBox", "0 0 24 24");
          svg.setAttribute("aria-hidden", "true");
          const path = document.createElementNS(svg.namespaceURI, "path");
          path.setAttribute("d", icons[label]);
          svg.append(path);
          button.append(svg);
          button.setAttribute("aria-label", label);
        } else button.textContent = label;
        row.append(button);
        return button;
      };
      if (i === 2) {
        if (page) key(page === 1 ? "#+=" : "123", "shift");
        else key(shift === 2 ? "Caps lock" : "Shift", "shift").setAttribute("aria-pressed", String(!!shift));
      }
      for (const letter of letters) key(shift ? letter.toUpperCase() : letter);
      if (i === 2) key("Backspace", "backspace");
      if (i === 3) {
        key(page ? "ABC" : "123", "page");
        key(",");
        key("Space", "space");
        key(".");
        key("Enter", "enter");
      }
      pad.append(row);
    });
  }

  function press(key) {
    switch (key.dataset.key) {
      case "shift": {
        const now = performance.now();
        if (page) page = 3 - page;
        else if (shift === 1 && now - lastShift < 400) shift = 2;
        else shift = shift ? 0 : 1;
        lastShift = now;
        draw();
        return;
      }
      case "page":
        page = page ? 0 : 1;
        shift = 0;
        draw();
        return;
      case "backspace": return insert("", true);
      case "space": return insert(" ");
      case "enter": return insert("\n");
      default: insert(key.textContent);
    }
    if (shift === 1) {
      shift = 0;
      draw();
    }
  }

  function stop() {
    clearTimeout(repeat);
    drag?.key.classList.remove("held");
    drag = undefined;
  }
  // Handle each thumb separately. Synthesized clicks are reserved for
  // keyboard navigation and assistive technology.
  pad.addEventListener("pointerdown", event => {
    const key = event.target.closest("button");
    if (!key || event.button !== 0) return;
    event.preventDefault();
    stop();
    const action = key.dataset.key;
    if (action === "backspace" || action === "space") {
      key.setPointerCapture(event.pointerId);
      key.classList.add("held");
      drag = {key, id: event.pointerId, x: event.clientX, moved: false};
      if (action === "space") return;
      const erase = () => {
        if (!editor.open || !field.selectionEnd) return;
        insert("", true);
        repeat = setTimeout(erase, 64);
      };
      repeat = setTimeout(erase, 420);
    }
    press(key);
  });
  pad.addEventListener("pointermove", event => {
    if (event.pointerId !== drag?.id || drag.key.dataset.key !== "space") return;
    const steps = Math.trunc((event.clientX - drag.x) / 10);
    if (!steps) return;
    drag.x += steps * 10;
    drag.moved = true;
    let pos = Math.max(0, Math.min(field.value.length, field.selectionEnd + steps));
    if (pos && field.value.codePointAt(pos - 1) > 0xffff) pos += Math.sign(steps);
    field.setSelectionRange(pos, pos);
    syncCaret();
  });
  for (const name of ["pointerup", "pointercancel", "lostpointercapture"]) {
    pad.addEventListener(name, event => {
      if (event.pointerId !== drag?.id) return;
      if (name === "pointerup" && !drag.moved && drag.key.dataset.key === "space") press(drag.key);
      stop();
    });
  }
  pad.addEventListener("click", event => {
    const key = event.target.closest("button");
    if (key && event.detail === 0) press(key);
  });
  pad.addEventListener("contextmenu", event => event.preventDefault());
  window.addEventListener("blur", stop);

  function setSystem(system) {
    stop();
    revision++;
    status.hidden = true;
    editor.classList.toggle("system-keys", system);
    toggle.textContent = system ? "ICE-Wing" : "System";
    toggle.setAttribute("aria-label", system ? "Use ICE-Wing keyboard" : "Use system keyboard");
    pad.hidden = system;
    field.readOnly = !system;
    field.inputMode = system ? "text" : "none";
    if (!system) draw();
    requestAnimationFrame(syncCaret);
  }
  toggle.addEventListener("click", () => {
    field.blur();
    setSystem(!pad.hidden);
    field.focus({preventScroll: true});
  });
  return {
    open({enabled}) {
      if (!enabled) return;
      active = true;
      page = shift = 0;
      paste.hidden = toggle.hidden = false;
      editor.classList.add("has-keyboard");
      setSystem(false);
    },
    close() {
      if (!active) return; // The read-only copy dialog owns its own state.
      stop();
      active = false;
      revision++;
      field.readOnly = false;
      field.removeAttribute("inputmode");
      editor.classList.remove("has-keyboard", "system-keys");
      pad.hidden = paste.hidden = toggle.hidden = layer.hidden = status.hidden = true;
      before.textContent = after.textContent = "";
    },
  };
}
