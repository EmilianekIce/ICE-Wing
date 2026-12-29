(() => {
  const $ = selector => document.querySelector(selector);
  const all = selector => [...document.querySelectorAll(selector)];
  const menu = $("#menu");
  const links = $("#links");

  function setMenu(open) {
    menu.setAttribute("aria-expanded", String(open));
  }
  menu.onclick = () => setMenu(menu.getAttribute("aria-expanded") !== "true");
  document.addEventListener("click", event => {
    if (!menu.contains(event.target)) setMenu(false);
  });
  document.addEventListener("focusin", event => {
    if (event.target !== menu && !links.contains(event.target)) setMenu(false);
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" && menu.getAttribute("aria-expanded") === "true") {
      setMenu(false);
      menu.focus();
    }
  });
  matchMedia("(max-width: 940px)").addEventListener("change", () => setMenu(false));

  const navigation = all('#links a[href^="#"]').map(link => ({link, section: $(link.hash)}));
  const motion = $("#motion");
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const root = document.documentElement;
  const mobile = root.classList.contains("mobile");
  const header = $("header");
  const hero = $(".hero");
  const sky = $(".scene picture");
  const formation = $(".squadron");
  const stars = $("#stars");
  const pen = mobile ? null : stars.getContext("2d");
  let paused = false;
  try { paused = localStorage.getItem("icewing:tour:paused") === "true"; } catch { /* Optional. */ }

  // Do not display engine light before the ship has loaded.
  for (const img of all(".hull img")) {
    if (img.naturalWidth) continue;
    img.parentElement.classList.add("loading");
    img.addEventListener("load", () => img.parentElement.classList.remove("loading"), {once: true});
  }

  // A scroll-driven camera, with browser scrolling left in charge of all movement.
  const opening = $(".opening");
  const intro = $(".intro");
  const horizon = $(".horizon");
  const jump = $(".jump-light");
  const port = $(".port");
  const starboard = $(".starboard");
  const modes = all(".mode");
  const models = mobile ? [] : all(".art").map(art => ({
    art, canvas: art.querySelector("canvas"), craft: art.querySelector(".craft"),
    ring: art.querySelector(".radar"), kind: art.closest("section").id,
  }));
  const observer = $("#spectate");
  const stage = $(".observer");
  const camera = $(".camera-preview .shot");
  const walkthrough = $(".walkthrough");
  const table = $(".walkthrough .shot");
  const downloads = $("#download");
  const platforms = all(".platforms > div");
  const cameraButtons = all(".angles button");
  const clamp = value => Math.max(0, Math.min(1, value));
  function ramp(from, to, value) {
    const t = clamp((value - from) / (to - from));
    return t * t * (3 - 2 * t);
  }

  // Streaks are projected from the same vanishing point as the ships.
  const dust = mobile ? [] : Array.from({length: 1050}, () => ({
    angle: Math.random() * Math.PI * 2,
    z: Math.random(),
    light: .2 + Math.random() * .8,
  }));
  // Paint one soft line once, then stretch and rotate it for each passing star.
  const trail = mobile ? null : document.createElement("canvas");
  const brush = trail?.getContext("2d");
  if (brush) {
    trail.width = 128;
    trail.height = 10;
    const light = brush.createLinearGradient(0, 0, 128, 0);
    light.addColorStop(0, "#006aff00");
    light.addColorStop(.4, "#3498eb5c");
    light.addColorStop(.9, "#91eaff");
    light.addColorStop(.97, "#fff");
    light.addColorStop(1, "#e2faff00");
    brush.fillStyle = light;
    brush.fillRect(0, 0, 128, 10);
    const edge = brush.createLinearGradient(0, 0, 0, 10);
    edge.addColorStop(0, "#fff0");
    edge.addColorStop(.5, "#fff");
    edge.addColorStop(1, "#fff0");
    brush.globalCompositeOperation = "destination-in";
    brush.fillStyle = edge;
    brush.fillRect(0, 0, 128, 10);
  }
  function paintStars(time, progress, warp) {
    if (!pen) return;
    const w = stars.width;
    const h = stars.height;
    const radius = Math.hypot(w, h) * .67;
    const depth = progress * 4 + time * .000051;
    const cx = w * .5;
    const cy = h * (.61 - flight * .22);
    const streak = .065 * Math.pow(clamp(1 - time / 980), 3) + .36 * warp;
    pen.clearRect(0, 0, w, h);
    const count = 280 + Math.floor(770 * warp);
    for (let i = 0; i < count; i++) {
      const point = dust[i];
      const z = (point.z + depth) % 1;
      const angle = point.angle + progress * .72;
      const dx = Math.cos(angle), dy = Math.sin(angle);
      const r = z * z * radius;
      const x = cx + r * dx, y = cy + r * dy;
      if (x < 0 || x > w || y < 0 || y > h) continue;
      const a = point.light * ramp(.12, .48, z) * (i < 280 ? .53 : .76 * warp);
      const len = 1.2 + streak * r * point.light;
      pen.globalAlpha = a;
      if (len > 4 && brush) {
        const size = 1.5 + z * point.light * (1.3 + 5.2 * warp);
        pen.setTransform(dx, dy, -dy, dx, x, y);
        pen.drawImage(trail, 0, -size / 2, len, size);
        pen.resetTransform();
        continue;
      }
      pen.strokeStyle = i % 4 === 0 ? "#329eff" : i % 3 === 0 ? "#69dbff" : "#dcf7ff";
      pen.lineWidth = .55 + z * point.light * (1 + 3 * warp);
      pen.beginPath();
      pen.moveTo(x, y);
      pen.lineTo(x + dx * len, y + dy * len);
      pen.stroke();
    }
  }

  let mx = 0, my = 0, x = 0, y = 0;
  let queued = false, dirty = true;
  let flight = 0, targetFlight = 0, progress = 0, startTime, travelTime = 0;
  let previousFrame;
  let manualCamera = false;
  function launch() {
    // The squadron banks towards the viewer before accelerating into the distance.
    const bank = ramp(0, .42, flight);
    const burn = ramp(.32, .86, flight);
    const narrow = innerWidth <= 720;
    const scale = (1 + bank * (narrow ? .48 : .79)) * (1 - burn * .985);
    const roll = ((narrow ? -13 : -17) * bank + 28 * burn) + x * 1.6;
    const lift = -21 * bank - 11.4 * burn;
    formation.style.transform = "translate3d(" + (x * 15) + "px, calc(" + lift + "% + " +
      (y * 9) + "px), 0) rotate(" + roll + "deg) scale(" + scale + ")";
    formation.style.opacity = 1 - ramp(.70, .83, flight);
    const converge = ramp(.01, .37, flight);
    port.style.scale = starboard.style.scale = 1 - .41 * bank;
    port.style.translate = "calc(-50% + " + (narrow ? 15 : 12) * converge + "vw) -50%";
    starboard.style.translate = "calc(-50% - " + (narrow ? 6 : 6.5) * converge +
      "vw) calc(-50% + " + (narrow ? -2 : 3.8) * converge + "svh)";
    formation.style.setProperty("--jet", ramp(.14, .55, flight) * (1 + 1.4 * burn));
  }

  function scrollOpening() {
    const leave = ramp(.02, .32, flight);
    intro.style.opacity = 1 - leave;
    intro.style.transform = "translateY(" + (-50 - leave * 105) + "%) scale(" + (1 - .25 * leave) + ")";
    horizon.style.opacity = 1 - ramp(0, .14, flight);
    // Keep the keyboard sequence intact but never let invisible links intercept a tap.
    intro.style.pointerEvents = leave > .8 ? "none" : "";
    horizon.style.pointerEvents = flight > .1 ? "none" : "";
    sky.style.scale = 1 + .88 * ramp(.08, .74, flight);
    sky.style.rotate = 8 * Math.sin(flight * Math.PI) + "deg";
    sky.style.opacity = 1 - ramp(.28, .81, flight);
    jump.style.opacity = ramp(.24, .65, flight) * (1 - ramp(.68, .99, flight));
    opening.style.opacity = 1 - ramp(.85, 1, flight);
    modes[0].parentElement.style.setProperty("--line-opacity", .17 * ramp(.65, .9, flight));
    modes.forEach((mode, i) => {
      const u = 1 - ramp(.61 + i * .037, .85 + i * .037, flight);
      mode.style.transform = "perspective(950px) translate3d(" + (i-1)*u*24 + "%," +
        (u*100) + "%," + (-u*350) + "px) rotateX(" + u*50 + "deg)";
      mode.style.opacity = 1 - u;
      mode.style.pointerEvents = u > .8 ? "none" : "";
    });
  }

  function flyby(model, rect) {
    const {art, canvas, kind} = model;
    // Load only the nearby models. The Blender render remains visible until WebGL is ready.
    if (!model.draw && window.icewingFlyby && rect.top < innerHeight * 1.6 && rect.bottom > -innerHeight * .6) {
      model.draw = window.icewingFlyby(canvas, kind);
    }
    model.visible = rect.top < innerHeight * 1.1 && rect.bottom > -innerHeight * .1;
    art.classList.toggle("visible", model.visible);
    model.target = clamp((innerHeight - rect.top) / (innerHeight + rect.height)) * (innerWidth <= 720 ? .76 : 1);
    if (!model.visible) model.position = model.target;
  }

  // Blend scroll and pointer input into the same turn. Stop drawing when it has settled.
  for (const model of models) {
    model.aim = model.look = 0;
    model.art.addEventListener("pointermove", e => {
      if (e.pointerType !== "mouse" || root.classList.contains("still")) return;
      const rect = model.art.getBoundingClientRect();
      model.aim = ((e.clientX - rect.left) / rect.width - .5) * .26;
      schedule();
    });
    model.art.addEventListener("pointerleave", () => {
      model.aim = 0;
      schedule();
    });
  }
  function drawModel(model, ease) {
    if (!model.visible) return;
    const {canvas, craft, ring, kind, target, aim} = model;
    const sign = kind === "solo" ? 1 : -1;
    model.position ??= target;
    model.position = approach(model.position, target, ease);
    model.look = approach(model.look, aim, ease);
    if (model.position !== target || model.look !== aim) schedule();
    const p = model.position;
    const turn = 2 * p - 1;
    const distance = Math.pow(Math.abs(turn), 2);
    const enter = 1 - ramp(.06, .43, p);
    const depart = ramp(.54, 1, p);
    const zoom = 1.04 - .66 * enter + .56 * depart;
    const horizontal = sign * (enter * 58 + depart * 45);
    const tilt = canvas.classList.contains("ready") ? 0 : (turn + model.look) * sign * 38;
    craft.style.transform = "translate(" + horizontal + "%," + (enter * 24 - depart * 30) +
      "%) rotate(" + tilt + "deg) scale(" + zoom + ")";
    ring.style.transform = "scale(" + (1 - distance * .66) + ") rotate(" + sign * turn * 135 + "deg)";
    ring.style.opacity = 1 - distance;
    model.draw?.(clamp(ramp(.06, .94, p) + model.look));
  }

  function frameTable(rect, pin, length) {
    const entry = 1 - ramp(0, .39, (innerHeight - rect.top) / innerHeight);
    const angle = 20 * entry;
    camera.style.transform = "rotateY(" + (-angle) + "deg) rotateX(" + angle + "deg) scale(" + (1 - entry * .34) + ")";
    if (manualCamera || rect.top >= innerHeight || rect.bottom <= 0) return;
    const p = pin ? clamp((header.offsetHeight - rect.top) / length) :
      clamp((innerHeight * .42 - camera.parentElement.getBoundingClientRect().top) / (innerHeight * .38));
    const index = p < .25 ? 0 : p < .69 ? 1 : 2;
    if (cameraButtons[index].getAttribute("aria-pressed") !== "true") {
      chooseView(cameraButtons[index]);
    }
  }

  function approach(value, target, ease) {
    const next = value + (target - value) * ease;
    return Math.abs(next - target) < .001 ? target : next;
  }

  function paint(now) {
    queued = false;
    const still = root.classList.contains("still");
    const changed = dirty;
    if (dirty) {
      const pin = !still && stage.offsetHeight + header.offsetHeight <= innerHeight && innerWidth > 940;
      observer.classList.toggle("pinned", pin);
      progress = clamp(scrollY / Math.max(1, root.scrollHeight - innerHeight));
      const active = progress >= .999 ? navigation.at(-1) :
        navigation.filter(({section}) => section.getBoundingClientRect().top <= innerHeight * .33).at(-1);
      const openingHeight = opening.offsetHeight;
      const runway = Math.max(1, hero.offsetHeight - openingHeight + openingHeight * .26);
      targetFlight = still ? 0 : clamp(scrollY / runway);
      if (still || previousFrame == null || scrollY > runway + 50) flight = targetFlight;
      hero.classList.toggle("away", targetFlight === 1);
      header.classList.toggle("opaque", scrollY > 24);
      for (const item of navigation) {
        if (item === active) item.link.setAttribute("aria-current", "location");
        else item.link.removeAttribute("aria-current");
      }
      if (!still) {
        const positions = models.map(model => model.art.getBoundingClientRect());
        const view = observer.getBoundingClientRect();
        const travel = view.height - stage.offsetHeight;
        const round = walkthrough.getBoundingClientRect();
        const store = downloads.getBoundingClientRect();
        models.forEach((model, i) => flyby(model, positions[i]));
        frameTable(view, pin, travel);
        const entry = 1 - ramp(0, .42, 1 - round.top / innerHeight);
        table.style.transform = "perspective(1300px) translateY(" + entry * 16 +
          "%) rotateX(" + entry * 23 + "deg) rotateY(" + entry * -14 + "deg)";
        const rise = (innerHeight - store.top) / innerHeight;
        downloads.style.setProperty("--rise", (1 - ramp(0, 1, rise)) * 30 + "%");
        platforms.forEach((platform, i) => {
          const lift = 1 - ramp(.04 + i * .055, .65 + i * .07, rise);
          platform.style.transform = "perspective(900px) translateY(" + lift * 36 + "%) rotateX(" + lift * 22 + "deg)";
        });
      }
      dirty = false;
    }
    if (still) return;
    // Ease wheel steps without intercepting scrolling, anchor links or touch events.
    const dt = previousFrame == null ? Infinity : Math.min(48, now - previousFrame);
    const ease = 1 - Math.exp(-dt / 48);
    models.forEach(model => drawModel(model, ease));
    if (flight !== targetFlight) {
      flight = approach(flight, targetFlight, ease);
      scrollOpening();
    } else if (changed) scrollOpening();
    previousFrame = now;
    if (flight < 1) {
      x += (mx - x) * .085;
      y += (my - y) * .085;
      launch();
      startTime ??= now;
      travelTime = now - startTime;
      if (!document.hidden) schedule();
    }
    const warp = ramp(.14, .61, flight) * (1 - ramp(.60, .81, flight));
    if (changed || flight < 1) paintStars(travelTime, progress + .28 * flight, warp);
  }
  function schedule() {
    if (!queued) requestAnimationFrame(paint);
    queued = true;
  }
  function refresh() {
    dirty = true;
    schedule();
  }
  function resize() {
    if (!mobile) {
      stars.width = Math.min(2000, innerWidth);
      stars.height = Math.min(1400, innerHeight);
    }
    refresh();
  }
  addEventListener("scroll", refresh, {passive: true});
  addEventListener("resize", resize);
  document.addEventListener("visibilitychange", refresh);
  new ResizeObserver(refresh).observe(document.body);
  opening.addEventListener("focusin", event => {
    if (root.classList.contains("journey") && event.target.matches(":focus-visible") && scrollY > 0) {
      previousFrame = undefined;
      scrollTo({top: 0, behavior: "instant"});
      refresh();
    }
  });
  hero.addEventListener("pointermove", e => {
    if (e.pointerType === "mouse") {
      mx = e.clientX * 2 / innerWidth - 1;
      my = e.clientY * 2 / innerHeight - 1;
    }
  });
  hero.addEventListener("pointerleave", () => { mx = my = 0; });

  function setMotion() {
    const still = mobile || paused || reduced.matches;
    const anchor = [...navigation].reverse().find(item =>
      item.section !== document.body && item.section.getBoundingClientRect().top <= innerHeight / 2)?.section;
    const before = anchor?.getBoundingClientRect().top;
    previousFrame = undefined;
    root.classList.toggle("journey", !still);
    root.classList.toggle("still", still);
    motion.setAttribute("aria-pressed", String(!still));
    motion.title = still ? "Enable motion" : "Pause motion";
    stars.hidden = still;
    if (still) {
      hero.classList.add("resumed");
      for (const el of [opening, intro, horizon, formation, port, starboard, sky, jump, downloads, modes[0].parentElement, ...modes]) {
        el.removeAttribute("style");
      }
    }
    observer.classList.toggle("pinned", !still && innerWidth > 940 &&
      stage.offsetHeight + header.offsetHeight <= innerHeight);
    if (anchor) scrollBy({top: anchor.getBoundingClientRect().top - before, behavior: "instant"});
    refresh();
  }
  if (!mobile) {
    const flybyScript = document.createElement("script");
    flybyScript.src = "about/flyby.js?v=1";
    flybyScript.onload = refresh;
    document.head.append(flybyScript);
    motion.onclick = () => {
      paused = !paused;
      setMotion();
      try { localStorage.setItem("icewing:tour:paused", String(paused)); } catch { /* This visit only. */ }
    };
    reduced.addEventListener("change", setMotion);
  }
  setMotion();
  resize();

  function select(group, show) {
    const buttons = all(group + " button");
    for (const button of buttons) {
      button.onclick = () => {
        for (const item of buttons) item.setAttribute("aria-pressed", String(item === button));
        show(button.dataset);
      };
    }
  }
  function revealChoice(element) {
    if (!root.classList.contains("still")) {
      element.animate([{opacity: .55, transform: "translateY(4px)"}, {opacity: 1, transform: "none"}],
        {duration: 260, easing: "ease-out"});
    }
  }
  function showFrame(container, file, description) {
    const shot = $(container + " .shot");
    const picture = shot.querySelector("img");
    picture.onload = () => {
      if (shot !== camera) return revealChoice(picture);
      if (!root.classList.contains("still")) {
        picture.animate([{opacity: .65, transform: "scale(1.075)"}, {opacity: 1, transform: "none"}],
          {duration: 420, easing: "cubic-bezier(.16,.78,.28,1)"});
      }
    };
    picture.alt = description;
    shot.href = picture.src = "about/assets/" + file;
  }
  select(".levels", data => {
    $("#strategy").textContent = data.description;
    revealChoice($("#strategy"));
  });
  select(".steps", data => showFrame(".walkthrough", data.image, data.alt));
  function chooseView(button) {
    for (const item of cameraButtons) item.setAttribute("aria-pressed", String(item === button));
    const {frame, alt} = button.dataset;
    showFrame(".camera-preview", "watch-" + frame + ".webp", alt);
  }
  for (const button of cameraButtons) {
    button.onclick = () => {
      manualCamera = true;
      chooseView(button);
    };
  }

  const viewer = $("#viewer");
  const video = viewer.querySelector("video");
  const image = viewer.querySelector("img");
  const enlargement = image.parentElement;
  for (const link of all(".shot, .watch")) {
    link.onclick = event => {
      if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || !viewer.showModal) return;
      event.preventDefault();
      const movie = link.classList.contains("watch");
      video.hidden = !movie;
      enlargement.hidden = movie;
      if (!movie) {
        image.src = link.href;
        image.alt = link.querySelector("img").alt;
      }
      viewer.setAttribute("aria-label", movie ? "Gameplay video" : image.alt);
      viewer.showModal();
      if (movie) {
        video.muted = false;
        video.play().catch(() => { /* Keep native playback controls available. */ });
      }
    };
  }
  viewer.querySelector(".close").onclick = () => viewer.close();
  function zoom(x, y) {
    const zoomed = enlargement.classList.toggle("zoomed");
    image.setAttribute("aria-pressed", String(zoomed));
    if (zoomed) {
      enlargement.scrollLeft = x * image.clientWidth - enlargement.clientWidth / 2;
      enlargement.scrollTop = y * image.clientHeight - enlargement.clientHeight / 2;
    }
  }
  image.onclick = event => zoom(event.offsetX / image.clientWidth, event.offsetY / image.clientHeight);
  image.onkeydown = event => {
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      zoom(.5, .5);
    }
  };
  viewer.onclick = event => { if (event.target === viewer) viewer.close(); };
  viewer.onclose = () => {
    if (!video.hidden) {
      video.pause();
      video.currentTime = 0;
    }
    enlargement.classList.remove("zoomed");
    image.setAttribute("aria-pressed", "false");
    image.removeAttribute("src");
  };

  $("#copy-link").onclick = async () => {
    const url = new URL("./#download", location.href);
    try {
      await navigator.clipboard.writeText(url.href);
      $("#link-status").textContent = "Link copied.";
    } catch {
      $("#link-status").textContent = url.href;
    }
  };
  for (const button of all("[data-squad]")) {
    button.onclick = async () => {
      const file = "about/assets/training-" + button.dataset.squad + ".json";
      const result = $("#copied");
      try {
        const response = await fetch(file);
        if (!response.ok) throw new Error(response.status);
        const squad = await response.json();
        await navigator.clipboard.writeText(JSON.stringify(squad));
        result.textContent = squad.name + " copied.";
      } catch {
        const link = document.createElement("a");
        link.className = "textlink";
        link.href = file;
        link.download = "";
        link.textContent = "Download XWS";
        result.replaceChildren("Couldn’t copy. ", link);
      }
    };
  }
})();
