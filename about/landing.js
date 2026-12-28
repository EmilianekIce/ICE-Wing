(() => {
    const $ = selector => document.querySelector(selector);
    const all = selector => [...document.querySelectorAll(selector)];
    const menu = $("#menu");
    const closeMenu = () => menu.setAttribute("aria-expanded", "false");
    menu.onclick = () => menu.setAttribute("aria-expanded", menu.getAttribute("aria-expanded") !== "true");
    document.addEventListener("click", e => {
        if (!e.target.closest("#menu")) closeMenu();
    });
    document.addEventListener("focusin", event => {
        if (!event.target.closest("header")) closeMenu();
    });
    document.addEventListener("keydown", e => {
        if (e.key === "Escape" && menu.getAttribute("aria-expanded") === "true") {
            closeMenu();
            menu.focus();
        }
    });

    const models = ["T-65 X-wing", "TIE/ln Fighter", "Millennium Falcon"];
    const ships = all(".ship");
    let current = 0;
    function selectShip(change) {
        ships[current].classList.remove("active");
        current = (current + change + ships.length) % ships.length;
        ships[current].classList.add("active");
        $("#model").textContent = models[current];
        $(".meter b").textContent = String(current + 1).padStart(2, "0");
        $(".meter").style.setProperty("--offset", current * 100 + "%");
    }
    $("#previous").onclick = () => selectShip(-1);
    $("#next").onclick = () => selectShip(1);

    const motion = matchMedia("(prefers-reduced-motion: no-preference)");
    const hero = $(".hero");
    let start;
    hero.addEventListener("touchstart", event => {
        start = event.touches.length === 1 && !event.target.closest("a, button") ? event.touches[0] : null;
    }, {passive: true});
    hero.addEventListener("touchend", event => {
        if (!start) return;
        const dx = event.changedTouches[0].clientX - start.clientX;
        const dy = event.changedTouches[0].clientY - start.clientY;
        if (Math.abs(dx) > Math.max(50, Math.abs(dy) * 2)) selectShip(dx < 0 ? 1 : -1);
        start = null;
    }, {passive: true});
    const header = $("header");
    const toggle = $("#motion");
    const gallery = $(".gallery");
    const shots = all(".shot");
    const steps = all(".walkthrough article");
    const narrow = matchMedia("(max-width: 1060px)");
    const scenes = all(".intro, .mission, .observer, #download");
    const clamp = value => Math.max(0, Math.min(1, value));
    let animated = motion.matches;
    let active = -1;
    let frame;

    function arrangeShots() {
        shots.forEach((shot, i) => {
            (narrow.matches ? steps[i] : gallery).append(shot);
        });
        schedule();
    }
    narrow.addEventListener("change", arrangeShots);
    arrangeShots();

    // The chosen model leaves its original berth. Keep that berth in the layout
    // so the first frame always matches the static page, even after rotation.
    const berth = $(".fleet");
    const flight = $(".flight");
    const space = $(".space");
    const sky = $(".starfield");
    const stars = sky.getContext("2d");
    const lerp = (a, b, t) => a + (b - a) * t;
    const ease = t => t * t * (3 - 2 * t);
    let route;
    let layoutChanged = true;

    // Use layout coordinates so that animated entry transforms cannot move
    // a waypoint while it is being approached.
    function pageTop(node) {
        let top = 0;
        for (; node; node = node.offsetParent) top += node.offsetTop;
        return top;
    }

    function chartCourse(width, height, end) {
        const start = berth.getBoundingClientRect();
        const gutter = $(".intro").getBoundingClientRect().left;
        const left = Math.min(gutter * .5, 120);
        const right = width - left;
        const small = Math.min(gutter * 1.08, 135);
        const mid = height * .54;
        const halfPass = Math.min(height * .24, width * .38, 265);
        const points = [];
        function at(scroll, x, y, size, angle, peak = 0) {
            points.push({scroll, x, y, size, angle, peak});
        }
        at(0, start.left + start.width / 2, start.top + scrollY + start.height / 2, start.width, 0);
        const stacked = start.left < width * .18;
        const launch = Math.min(hero.offsetHeight * (stacked ? .19 : .37), height * .39);
        at(launch, stacked ? left : right, height * (stacked ? .21 : .35), small, -68);

        // Fly across the spaces between blocks. During each pass the camera
        // tracks the ship in document coordinates, then it catches up at the edge.
        let side = stacked ? left : right;
        function pass(center, destination, peak, aim = mid) {
            const scroll = center - aim;
            const span = Math.min(halfPass, aim * .48, (scroll - points.at(-1).scroll) * .52, (end - scroll) * .67);
            if (span < 35) return;
            at(scroll - span, side, aim + span - 9, small, -68);
            at(scroll + span, destination, aim - span + 9, small, -68, peak);
            side = destination;
        }
        const across = () => side === left ? right : left;
        const wide = Math.min(width * .24, 230);
        if (stacked) pass(pageTop($(".intro")) + 10, right, Math.min(78, width * .18), height * .37);
        pass(pageTop($("#round")), left, wide);
        // The large sticky screenshot leaves a corridor down its left side.
        const lane = narrow.matches ? right : ($(".gallery").getBoundingClientRect().left +
            $(".walkthrough").getBoundingClientRect().right) / 2;
        for (const step of steps.slice(1)) {
            pass(pageTop(step), side === left ? lane : left, Math.min(118, width * .19));
        }
        pass(pageTop($(".mission")), narrow.matches ? across() : right, wide * .84);
        pass(pageTop($("#start")), across(), wide);
        function betweenRows(grid, target) {
            if (!narrow.matches) return;
            const gap = parseFloat(getComputedStyle(grid).rowGap);
            pass(pageTop(grid.children[target]) - gap / 2, across(), gap * .88);
        }
        betweenRows($(".steps"), 1);
        betweenRows($(".steps"), 2);
        const observer = $(".observer");
        pass(pageTop(observer) - parseFloat(getComputedStyle(observer).marginTop) / 2, across(), wide * .65);
        pass(pageTop($("#download")), across(), wide * .9);
        betweenRows($(".platforms"), 1);
        pass(pageTop($("#updates")), across(), wide);
        const dock = height <= 540 ? height - 102 : pageTop($("footer")) - end - 38;
        const finish = Math.min(height - dock - 24, height * .4, (end - points.at(-1).scroll) * .59);
        at(end - finish, side, dock + finish - 24, small, -68);
        at(end, width * (height <= 540 ? .81 : .72), dock, Math.min(height <= 540 ? 118 : 195, width * .32), 5);
        route = {points, width: start.width, end};

        // Limit the backing store on high-DPI phones. The field only redraws
        // on scroll or a layout change, with no background animation timer.
        const dpi = Math.min(devicePixelRatio, 1.5);
        if (sky.width !== Math.round(width * dpi)) sky.width = Math.round(width * dpi);
        if (sky.height !== Math.round(height * dpi)) sky.height = Math.round(height * dpi);
        stars?.setTransform(dpi, 0, 0, dpi, 0, 0);
    }

    function fly(y, width, height) {
        const {points} = route;
        const i = Math.max(1, points.findIndex(point => point.scroll >= y));
        const a = points[i - 1], b = points[i];
        const t = clamp((y - a.scroll) / Math.max(1, b.scroll - a.scroll));
        const p = ease(t);
        const bank = Math.sin(t * Math.PI) ** 2;
        const x = lerp(a.x, b.x, p);
        const cy = lerp(a.y, b.y, b.peak || i === points.length - 1 ? t : p);
        const size = b.peak ? lerp(a.size, b.peak, bank) : lerp(a.size, b.size, p);
        const turn = 1 - (1 - bank) ** 3;
        const angle = b.peak ? lerp(a.angle, b.x > a.x ? -155 : 17, turn) : lerp(a.angle, b.angle, p);
        const tilt = b.peak ? Math.sin(t * Math.PI * 2) * 32 : bank * 28;
        // Keep small silhouettes sharp without resizing the images every frame.
        const surface = [48, 120, 240].find(limit => size <= limit) ?? route.width;
        flight.style.width = surface + "px";
        flight.style.transform = `translate3d(${x}px,${cy}px,0) translate(-50%,-50%) rotate(${angle}deg) scale(${size / surface}) rotateX(${tilt}deg)`;
        flight.style.setProperty("--wake", clamp(y / 300));
        const drift = y / 940;
        space.style.setProperty("--haze", .18 * clamp(y / height));
        space.style.setProperty("--pan", Math.sin(drift) * 8 + "%");
        space.style.setProperty("--rise", Math.cos(drift * 1.2) * 8 + "%");
        space.style.setProperty("--roll", Math.sin(drift * .8) * 5 + "deg");
        drawStars(y, width, height);
    }

    // Project the same points at different depths from the scroll position.
    // Reversing the scroll therefore retraces even the nearest streaks.
    const dust = Array.from({length: 560}, () => ({
        x: Math.random() - .5, y: Math.random() - .5, z: Math.random()
    }));
    function drawStars(scroll, w, h) {
        if (!stars) return;
        stars.clearRect(0, 0, w, h);
        const shift = scroll / 1750;
        const vx = w * (.5 + .18 * Math.sin(shift * 1.83));
        const vy = h * (.48 + .13 * Math.cos(shift * 2.4));
        stars.strokeStyle = "#b5e5ff";
        stars.lineCap = "round";
        for (const point of dust) {
            const z = 1 - ((point.z + shift) % 1);
            const dx = point.x * w / z;
            const dy = point.y * h / z;
            const x = vx + dx, y = vy + dy;
            if (x < -10 || x > w + 10 || y < -10 || y > h + 10) continue;
            const tail = .035 * (1 - z) ** 2;
            stars.globalAlpha = .84 * (1 - z);
            stars.lineWidth = 2 - z * 1.36;
            stars.beginPath();
            stars.moveTo(x, y);
            stars.lineTo(x - dx * tail + .01, y - dy * tail);
            stars.stroke();
        }
    }

    function paint() {
        frame = null;
        const width = document.documentElement.clientWidth;
        const height = innerHeight;
        const end = Math.max(1, document.documentElement.scrollHeight - height);
        const y = Math.max(0, Math.min(scrollY, end));
        const heroHeight = hero.offsetHeight;
        const halfway = height * .53;
        const distances = steps.map(item => {
            const rect = item.getBoundingClientRect();
            return Math.abs(rect.top + rect.height / 2 - halfway);
        });
        const nearest = distances.indexOf(Math.min(...distances));
        const progress = scenes.map(node => {
            const rect = node.getBoundingClientRect();
            return clamp((height - rect.top) / (height + rect.height));
        });
        if (animated) {
            if (layoutChanged || route.end !== end) chartCourse(width, height, end);
            layoutChanged = false;
            fly(y, width, height);
        }
        header.classList.toggle("dark", y > 24);
        header.style.setProperty("--progress", animated ? y / end : 0);
        hero.style.setProperty("--travel", animated ? clamp(y / heroHeight) : 0);
        if (nearest !== active) {
            active = nearest;
            steps.forEach((item, i) => {
                item.classList.toggle("current", i === active);
                shots[i].classList.toggle("active", i === active);
            });
        }
        scenes.forEach((node, i) => node.style.setProperty("--pass", animated ? progress[i] : .5));
    }
    function schedule() {
        if (!frame) frame = requestAnimationFrame(paint);
    }
    addEventListener("scroll", schedule, {passive: true});
    function resize() {
        layoutChanged = true;
        schedule();
    }
    addEventListener("resize", resize);
    new ResizeObserver(resize).observe(document.body);

    const reveal = new IntersectionObserver(entries => {
        for (const {target, isIntersecting} of entries) {
            target.classList.toggle("in-view", isIntersecting);
        }
    }, {rootMargin: "0px 0px -3%"});
    function animateEntries(root) {
        for (const node of root.querySelectorAll(".label, .section h2, .mission h2, .deck, .steps article, .platforms > div, .walkthrough article, .scene, .release, footer .wrap")) {
            node.classList.add("entrance");
            reveal.observe(node);
        }
    }
    animateEntries(document);
    const list = $("#release-list");
    new MutationObserver(() => animateEntries(list)).observe(list, {childList: true});

    function setMotion(enabled) {
        animated = enabled;
        (enabled ? flight : berth).append(...ships);
        layoutChanged = true;
        document.documentElement.classList.toggle("moving", enabled);
        toggle.hidden = !motion.matches;
        toggle.setAttribute("aria-pressed", String(enabled));
        toggle.title = enabled ? "Pause page motion" : "Enable page motion";
        schedule();
    }
    toggle.onclick = () => setMotion(!animated);
    motion.addEventListener("change", () => setMotion(motion.matches));
    setMotion(animated);

    // Let deep links land immediately. A smooth scroll that starts during
    // layout can stop far above its target when the gallery moves on mobile.
    addEventListener("load", () => {
        requestAnimationFrame(() => document.documentElement.classList.add("ready"));
    }, {once: true});

    const viewer = $("#viewer");
    const video = $("video");
    const photo = $("#viewer img");
    all(".watch, .shot, .still").forEach(link => {
        link.onclick = event => {
            if (event.ctrlKey || event.metaKey || event.shiftKey) return;
            event.preventDefault();
            const play = link.classList.contains("watch");
            video.hidden = !play;
            photo.hidden = play;
            if (!play) {
                photo.src = link.href;
                photo.alt = link.querySelector("img").alt;
            }
            viewer.showModal();
            if (play) video.play().catch(() => { /* Native controls remain available. */ });
        };
    });
    viewer.onclick = event => {
        if (event.target !== video) viewer.close();
    };
    viewer.onclose = () => {
        video.pause();
        if (video.readyState) video.currentTime = 0;
    };

    $("#copy-link").onclick = async () => {
        const url = new URL("./", location.href);
        url.hash = "download";
        const status = $("#link-status");
        try {
            await navigator.clipboard.writeText(url.href);
            status.textContent = "Link copied.";
        } catch {
            status.textContent = url.href;
        }
    };

    all("[data-squad]").forEach(button => {
        const file = "about/assets/training-" + button.dataset.squad + ".json";
        button.onclick = async () => {
            try {
                const response = await fetch(file);
                if (!response.ok) throw new Error(response.status);
                const squad = await response.json();
                await navigator.clipboard.writeText(JSON.stringify(squad));
                $("#copied").textContent = squad.name + " copied.";
            } catch {
                const link = document.createElement("a");
                link.className = "textlink";
                link.href = file;
                link.download = "";
                link.textContent = "Download XWS file";
                $("#copied").replaceChildren(link);
            }
        };
    });
})();
