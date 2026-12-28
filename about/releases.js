// The HTML links to /latest/download work even if both requests fail.
(() => {
    const repo = "EmilianekIce/ICE-Wing";
    const github = `https://github.com/${repo}/`;
    const snapshot = new URL("releases.json", document.currentScript.src);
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

    function downloads(item) {
        document.querySelectorAll("[data-version]").forEach(node => node.textContent = item.tag_name);
        for (const [platform, name] of Object.entries(files)) {
            const asset = item.assets?.find(file => file?.name === name);
            const url = `${github}releases/download/${encodeURIComponent(item.tag_name)}/${name}`;
            if (asset?.browser_download_url !== url) continue;
            document.querySelectorAll(`[data-download="${platform}"]`).forEach(link => link.href = url);
            if (asset.size > 0) {
                document.querySelectorAll(`[data-size="${platform}"]`).forEach(node => {
                    node.textContent = `${Math.round(asset.size / 1e6)} MB`;
                });
            }
        }
    }

    async function read(url) {
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 5000);
        try {
            const response = await fetch(url, { signal: controller.signal, credentials: "omit" });
            if (!response.ok) return [];
            const data = await response.json();
            return data.filter(item => item && !item.draft && !item.prerelease &&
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

    async function load() {
        const live = await read(`https://api.github.com/repos/${repo}/releases?per_page=6`);
        const entries = live.length ? live : await read(snapshot);
        if (live.length) downloads(live[0]);
        if (entries.length) list.replaceChildren(...entries.map(release));
        function localize() {
            const pl = document.documentElement.lang.startsWith("pl");
            const date = new Intl.DateTimeFormat(pl ? "pl-PL" : "en-GB", { dateStyle: "medium" });
            list.querySelectorAll("time").forEach(node => node.textContent = date.format(new Date(node.dateTime)));
            list.querySelectorAll(".release-link").forEach(node => {
                node.lang = pl ? "pl" : "en";
                node.textContent = pl ? "Zobacz wydanie na GitHubie ↗" : "View release on GitHub ↗";
            });
            status.hidden = live.length > 0;
            if (!live.length) {
                status.textContent = entries.length
                    ? (pl ? "Nie udało się odświeżyć listy. Wyświetlamy zapisaną kopię." : "Could not refresh the list. Showing saved release notes.")
                    : (pl ? "Nie udało się pobrać historii zmian." : "Could not load release notes.");
            }
        }
        localize();
        document.addEventListener("languagechange", localize);
    }

    load();
})();
