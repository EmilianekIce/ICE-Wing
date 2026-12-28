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
    // Two moving star layers. Animate each layer as a unit, not each point.
    for (const [count, duration] of [[85, 24], [42, 14]]) {
        const layer = document.createElement("i");
        layer.className = "stars";
        layer.setAttribute("aria-hidden", "true");
        layer.style.animationDuration = duration + "s";
        layer.style.boxShadow = Array.from({length: count}, () =>
            `${Math.random() * 120}vw ${Math.random() * 110}vh 1px #bdeaff`
        ).join(",");
        hero.append(layer);
    }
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
    const end = $(".loop-end");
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

    // Scroll stays native. Reuse the live hero after the footer so its controls,
    // selected model and animations stay in sync as the next pass begins.
    function paint() {
        frame = null;
        const height = innerHeight;
        const seam = end.offsetTop;
        let y = scrollY;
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

        if (animated && seam > 0 && y >= seam - 1) {
            if (location.hash) history.replaceState(null, "", location.pathname + location.search);
            window.scrollTo({top: 0, behavior: "instant"});
            if ($("footer").contains(document.activeElement)) hero.focus({preventScroll: true});
            y = 0;
        }
        const returning = animated && y > seam - height - 160;
        hero.style.translate = returning ? "0 " + seam + "px" : "";
        header.classList.toggle("dark", y > 24 && (!returning || seam - y > header.offsetHeight));
        header.style.setProperty("--progress", animated ? clamp(y / seam) : 0);
        const travel = animated && !returning ? clamp(y / heroHeight) : 0;
        hero.style.setProperty("--travel", travel);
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
    addEventListener("resize", schedule);
    new ResizeObserver(schedule).observe(document.body);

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
        document.documentElement.classList.toggle("moving", enabled);
        toggle.hidden = !motion.matches;
        toggle.setAttribute("aria-pressed", String(enabled));
        toggle.title = enabled ? "Pause page motion" : "Enable page motion";
        schedule();
    }
    toggle.onclick = () => setMotion(!animated);
    motion.addEventListener("change", () => setMotion(motion.matches));
    setMotion(animated);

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
        const url = new URL(location.pathname, location.origin);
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
        const file = "assets/training-" + button.dataset.squad + ".json";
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
