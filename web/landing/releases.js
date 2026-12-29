// Desktop filenames are stable. Keep a known versioned APK link when GitHub is offline.
(() => {
    const repo = "EmilianekIce/ICE-Wing";
    const github = `https://github.com/${repo}/`;
    const api = `https://api.github.com/repos/${repo}/releases`;
    const snapshot = new URL("releases.json", document.currentScript.src);
    snapshot.search = new URL(document.currentScript.src).search;
    const list = document.querySelector("#release-list");
    const status = document.querySelector("#release-status");
    const files = {
        windows: "ICE-Wing-windows-x86_64.exe",
        linux: "ICE-Wing-linux-x86_64",
    };

    function element(tag, className = "", text = "") {
        const node = document.createElement(tag);
        if (className) node.className = className;
        if (text) node.textContent = text;
        return node;
    }

    // Support the formatting used in our release notes. Never interpret remote HTML.
    function inline(node, text) {
        const tokens = /\*\*([^*]+)\*\*|`([^`]+)`|\[([^\]]+)\]\(([^)]+)\)/g;
        let start = 0;
        for (const match of text.matchAll(tokens)) {
            const [token, bold, code, label, href] = match;
            node.append(text.slice(start, match.index));
            if (bold) node.append(element("strong", "", bold));
            else if (code) node.append(element("code", "", code));
            else if (href.startsWith(github)) {
                const link = element("a", "", label);
                link.href = href;
                node.append(link);
            } else node.append(label);
            start = match.index + token.length;
        }
        node.append(text.slice(start));
    }

    function release(item, index) {
        const lines = (item.body || "").trim().split(/\r?\n/).map(line => line.trim());
        const heading = lines[0].match(/^#{1,4}\s+(.+)/);
        if (heading) lines.shift();
        const details = element("details", "release");
        details.open = index === 0;
        const summary = element("summary");
        const title = element("span", "release-title");
        title.lang = "en";
        inline(title, heading?.[1] || item.name || "ICE-Wing");
        const date = element("time");
        date.dateTime = item.published_at;
        const toggle = element("span", "release-toggle");
        toggle.setAttribute("aria-hidden", "true");
        summary.append(element("span", "release-tag", item.tag_name), title, date, toggle);

        const body = element("div", "release-body");
        body.lang = "en";
        let bullets;
        for (const line of lines) {
            // The original notes also advertise downloads for historical versions.
            if (!line || /^(?:- )?\[(Play in your browser|Windows x64|Linux x86-64)\]\(/.test(line)) continue;
            if (/^[-*] /.test(line)) {
                if (!bullets) {
                    bullets = element("ul");
                    body.append(bullets);
                }
                const li = element("li");
                inline(li, line.slice(2));
                bullets.append(li);
            } else {
                bullets = null;
                const block = element(/^#{1,4} /.test(line) ? "h4" : "p");
                inline(block, line.replace(/^#{1,4} /, ""));
                body.append(block);
            }
        }
        const more = element("a", "release-link");
        more.href = `${github}releases/tag/${encodeURIComponent(item.tag_name)}`;
        body.append(more);
        details.append(summary, body);
        return details;
    }

    let verified;
    function downloads(item) {
        // A saved number can be out of date. Only put live metadata on the buttons.
        if (item) verified = item.tag_name;
        const label = item?.tag_name || (verified ? `Last checked ${verified}` : "Releases");
        document.querySelectorAll("[data-version]").forEach(node => node.textContent = label);
        const builds = { ...files };
        if (item && /^v\d+\.\d+\.\d+$/.test(item.tag_name)) {
            builds.android = 'ICE-Wing-' + item.tag_name.slice(1) + '-android.apk';
        }
        for (const [platform, name] of Object.entries(builds)) {
            const link = document.querySelector(`[data-download="${platform}"]`);
            const asset = item?.assets?.find(file => file?.name === name);
            // A release may be published before every build is uploaded.
            const missing = item && !asset;
            link.href = `${github}releases/latest` + (missing ? "" : `/download/${name}`);
            if (platform === "android" && asset) {
                link.href = github + "releases/download/" + item.tag_name + "/" + name;
            }
            link.querySelector("[data-file-version]").textContent = missing ? "View release ↗" : item?.tag_name || "Latest";
            link.querySelector("[data-size]").textContent = asset?.size > 0 ? `${Math.round(asset.size / 1e6)} MB` : "";
        }
    }

    async function read(url, single = false) {
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 5000);
        try {
            const response = await fetch(url, { signal: controller.signal, credentials: "omit" });
            if (!response.ok) return [];
            const data = await response.json();
            const items = single ? [data] : data;
            return items.filter(item => item && !item.draft && !item.prerelease &&
                typeof item.tag_name === "string" && item.tag_name && Number.isFinite(Date.parse(item.published_at)) &&
                (!item.name || typeof item.name === "string") &&
                (!item.body || typeof item.body === "string") && (!item.assets || Array.isArray(item.assets)))
                .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at)).slice(0, 3);
        } catch {
            return [];
        } finally {
            clearTimeout(timer);
        }
    }

    // The most recently published notes need not be the release marked Latest.
    let saved;
    const savedReleases = () => saved ??= read(snapshot);
    let lastCheck = 0;
    async function refreshDownloads() {
        if (Date.now() - lastCheck < 60000) return;
        lastCheck = Date.now();
        const [latest] = await read(api + "/latest", true);
        if (!latest && !verified) verified = (await savedReleases()).find(entry => entry.latest === true)?.tag_name;
        downloads(latest);
    }

    async function loadNotes() {
        const live = await read(api + "?per_page=6");
        const entries = live.length ? live : await savedReleases();
        if (entries.length) list.replaceChildren(...entries.map(release));
        const date = new Intl.DateTimeFormat("en-GB", { dateStyle: "medium" });
        list.querySelectorAll("time").forEach(node => node.textContent = date.format(new Date(node.dateTime)));
        list.querySelectorAll(".release-link").forEach(node => node.textContent = "View release on GitHub ↗");
        status.hidden = live.length > 0;
        if (!live.length) {
            status.textContent = entries.length
                ? "Could not refresh the list. Showing saved release notes."
                : "Could not load release notes.";
        }
    }

    refreshDownloads();
    loadNotes();
    document.addEventListener("visibilitychange", () => {
        if (!document.hidden) refreshDownloads();
    });
    addEventListener("pageshow", event => {
        if (event.persisted) refreshDownloads();
    });
    setInterval(() => {
        if (!document.hidden) refreshDownloads();
    }, 300000);
})();
