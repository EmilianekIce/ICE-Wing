(() => {
    const $ = selector => document.querySelector(selector);
    const all = selector => [...document.querySelectorAll(selector)];
    const language = $("#language");
    const params = new URLSearchParams(location.search);
    const pl = () => document.documentElement.lang === "pl";
    const strings = all("[data-en], [data-alt], [data-label]").map(node => {
        const [key, property] = node.dataset.alt ? ["alt", "alt"] :
            node.dataset.label ? ["label", "ariaLabel"] : ["en", "textContent"];
        return {node, property, pl: node[property], en: node.dataset[key]};
    });

    function translate(lang) {
        document.documentElement.lang = lang;
        strings.forEach(entry => entry.node[entry.property] = entry[lang]);
        language.querySelector("span").textContent = lang.toUpperCase();
        language.ariaLabel = pl() ? "Switch to English" : "Przełącz na język polski";
        $("#copied").textContent = "";
        document.dispatchEvent(new Event("languagechange"));
    }

    const initial = params.get("lang");
    translate(["pl", "en"].includes(initial) ? initial : navigator.language.startsWith("pl") ? "pl" : "en");
    language.onclick = () => {
        translate(pl() ? "en" : "pl");
        params.set("lang", document.documentElement.lang);
        history.replaceState(null, "", "?" + params + location.hash);
    };

    const menu = $("#menu");
    const closeMenu = () => menu.setAttribute("aria-expanded", "false");
    menu.onclick = () => menu.setAttribute("aria-expanded", menu.getAttribute("aria-expanded") !== "true");
    document.addEventListener("click", e => {
        if (!e.target.closest("#menu, #language")) closeMenu();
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
    const header = $("header");
    function scroll() {
        header.classList.toggle("dark", scrollY > 24);
        if (scrollY <= hero.offsetHeight) {
            hero.style.setProperty("--drift", (motion.matches ? scrollY * .16 : 0) + "px");
            hero.style.setProperty("--float", (motion.matches ? scrollY * -.08 : 0) + "px");
        }
    }
    addEventListener("scroll", scroll, {passive: true});
    motion.addEventListener("change", scroll);
    scroll();
    if (motion.matches && "IntersectionObserver" in window) {
        const observer = new IntersectionObserver(entries => {
            for (const entry of entries) {
                if (entry.isIntersecting) {
                    entry.target.classList.add("in");
                    observer.unobserve(entry.target);
                }
            }
        });
        all(".intro, #round .wrap, .steps, .observer, #download .wrap, #updates").forEach(node => {
            node.classList.add("reveal");
            observer.observe(node);
        });
    }

    const steps = all(".walkthrough details");
    const shots = all(".gallery a");
    steps.forEach((step, index) => {
        step.ontoggle = () => {
            if (!step.open) return;
            steps.forEach(other => {
                if (other !== step) other.open = false;
            });
            shots.forEach((shot, i) => shot.classList.toggle("active", i === index));
        };
    });

    const viewer = $("#viewer");
    const video = $("video");
    const photo = $("#viewer img");
    all(".watch, .gallery a, .still").forEach(link => {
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

    all("[data-squad]").forEach(button => {
        const file = "assets/training-" + button.dataset.squad + ".json";
        button.onclick = async () => {
            try {
                const response = await fetch(file);
                if (!response.ok) throw new Error(response.status);
                const squad = await response.json();
                await navigator.clipboard.writeText(JSON.stringify(squad));
                $("#copied").textContent = squad.name + (pl() ? " — skopiowano." : " copied.");
            } catch {
                const link = document.createElement("a");
                link.className = "textlink";
                link.href = file;
                link.download = "";
                link.textContent = pl() ? "Pobierz plik XWS" : "Download XWS file";
                $("#copied").replaceChildren(link);
            }
        };
    });
})();
