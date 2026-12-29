"""Exercise a local Wrangler Pages server with a disposable D1 binding (see docs/web.md)."""
from argparse import ArgumentParser
from http.client import HTTPConnection
from uuid import uuid4
from xml.etree import ElementTree

from playwright.sync_api import expect, sync_playwright

EDIT_KEY = "a" * 96  # Disposable local database only.
FRAGMENT = "#superbugfixes-" + EDIT_KEY


def check_indexing(port):
    """Test actual Pages header matching, including the exception for the apex host."""
    host = "icewing.net"
    home = f"https://{host}/"

    def get(path, status=200, domain=host):
        conn = HTTPConnection("127.0.0.1", port, timeout=10)
        try:
            conn.request("GET", path, headers={"Host": domain})
            response = conn.getresponse()
            assert response.status == status, (path, response.status)
            directives = response.getheader("X-Robots-Tag", "")
            if domain == host and path == "/":
                assert not directives, directives
            else:
                assert "noindex" in directives, (domain, path, directives)
            return response.read().decode()
        finally:
            conn.close()

    page = get("/")
    assert f'<link rel="canonical" href="{home}">' in page and "noindex" not in page
    assert 'href="bugs" rel="nofollow"' in page
    get("/", domain="example.pages.dev")
    rules = get("/robots.txt")
    assert f"Sitemap: {home}sitemap.xml" in rules and "Disallow:" not in rules
    sitemap = ElementTree.fromstring(get("/sitemap.xml"))
    assert [loc.text for loc in sitemap.findall("{*}url/{*}loc")] == [home]
    for path in ("/bugs", "/bugs?before=2", "/play/", "/about/"):
        assert '<meta name="robots" content="noindex' in get(path), path
    for path in ("/bugs.html", "/bugs/"):
        get(path, 308)
    for path in ("/api/bugs", "/api/bugs?before=2", "/about/bugs.js", "/about/releases.json"):
        get(path)
    get("/api/bugs?before=invalid", 400)
    get("/missing-page", 404)


def check_edits(client, api, entry):
    auth = {"Authorization": "Bearer " + EDIT_KEY}
    wrong = {"Authorization": "Bearer " + "b" * 96}
    public = client.get(api).json()
    assert set(public) == {"reports", "next"} and public["reports"][0] == entry
    assert client.get(api, headers=wrong).json() == public
    assert client.get(api, headers=auth).json() == {**public, "editor": True}

    reply = "Poprawione 🧊\n<img src=x>"
    edit = {"id": entry["id"], "reply": "  " + reply + "  ", "fixed": True, "revision": 0}
    for headers in ({}, wrong, {"Authorization": "Bearer " + EDIT_KEY[:-1]}, {**auth, "Origin": "https://example.org"}):
        assert client.patch(api, data=edit, headers=headers).status == 403
    assert client.patch(api, data="text", headers=auth).status == 415
    for key in edit:
        missing = {k: v for k, v in edit.items() if k != key}
        assert client.patch(api, data=missing, headers=auth).status == 400
    for invalid in ({"id": 0}, {"title": "rewrite"}, {"fixed": 1}, {"revision": -1},
                    {"reply": None}, {"reply": "x" * 3001}, {"reply": "a\x00b"}, {"reply": FRAGMENT}):
        assert client.patch(api, data={**edit, **invalid}, headers=auth).status == 400
    assert client.patch(api, data={**edit, "id": entry["id"] + 1}, headers=auth).status == 404
    assert client.get(api).json() == public

    updated = {**entry, "reply": reply, "fixed": True, "revision": 1}
    saved = client.patch(api, data=edit, headers=auth)
    assert saved.status == 200 and saved.json() == updated
    assert "noindex" in saved.headers["x-robots-tag"]
    reopen = {**edit, "reply": "", "fixed": False}
    assert client.patch(api, data=reopen, headers=auth).status == 409
    assert client.get(api).json()["reports"][0] == updated
    saved = client.patch(api, data={**reopen, "revision": 1}, headers=auth)
    assert saved.status == 200 and saved.json() == {**entry, "revision": 2}
    assert client.get(api).json()["reports"][0] == saved.json()


def check_editor(page, origin):
    public = origin + "/bugs"
    api = origin + "/api/bugs"
    page.goto(public + FRAGMENT[:-1] + "b")
    expect(page.locator("#access")).to_contain_text("Invalid")
    expect(page.locator(".edit")).to_have_count(0)
    page.goto(public + FRAGMENT)
    expect(page.locator("#public-link")).to_be_visible()
    assert page.locator("#public-link").evaluate("a => a.href") == public
    assert page.evaluate("!localStorage.length && !sessionStorage.length && !document.cookie")
    expect(page.locator("#title")).not_to_be_visible()
    page.locator("#older").click()
    expect(page.locator(".edit").nth(20)).to_be_visible()
    first = page.locator("article").first
    first.locator(".edit").click()
    panel = first.locator(".editor")
    reply = panel.locator("textarea")
    fixed = panel.locator("input")
    save = panel.locator("button[type=submit]")
    expect(save).to_be_disabled()
    expect(page.locator("#refresh")).to_be_disabled()
    reply.fill("x" * 3001)
    expect(save).to_be_disabled()
    text = "Fixed in the next build. 🧊\n<img src=x> " + "x" * 250
    reply.fill(text)
    fixed.check()
    page.route(api, lambda route: route.abort(), times=1)
    save.click()
    expect(panel).to_contain_text("Could not confirm")
    expect(reply).to_have_value(text)
    expect(fixed).to_be_checked()
    for width in (320, 390, 768, 1280):
        page.set_viewport_size({"width": width, "height": 800})
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    save.click()
    expect(first.locator(".badge")).to_have_text("Fixed")
    expect(first.locator(".reply p")).to_have_text(text)
    expect(first.locator("img")).to_have_count(0)
    expect(page.locator("#refresh")).to_be_enabled()
    assert page.url == public + FRAGMENT
    page.reload()
    expect(first.locator(".badge")).to_have_text("Fixed")
    first.locator(".edit").click()
    expect(reply).to_have_value(text)
    expect(fixed).to_be_checked()
    fixed.uncheck()
    panel.get_by_text("Cancel").click()
    expect(first.locator(".badge")).to_have_text("Fixed")
    page.goto(public)
    expect(first.locator(".badge")).to_have_text("Fixed")
    expect(first.locator(".reply p")).to_have_text(text)
    expect(page.locator(".edit")).to_have_count(0)
    expect(page.locator("#title")).to_be_visible()
    page.goto(public + FRAGMENT)
    first.locator(".edit").click()
    fixed.uncheck()
    save.click()
    expect(first.locator(".badge")).to_have_text("Open")
    first.locator(".edit").click()
    reply.fill("")
    save.click()
    expect(first.locator(".editor")).to_have_count(0)
    expect(first.locator(".reply")).to_have_count(0)


def check(pw, port, browser_name):
    origin = f"http://127.0.0.1:{port}"
    api = origin + "/api/bugs"
    client = pw.request.new_context(max_redirects=0)
    title = f"Local test {uuid4().hex}"
    body = "Żółć 🧊\n<img src=x>\n" + "x" * 300
    valid = {"title": title, "description": body}
    for data in ({}, {**valid, "title": " "}, {**valid, "description": " "}, {**valid, "extra": 1},
                 {**valid, "reply": "fake", "fixed": True, "revision": 1}, {**valid, "description": FRAGMENT},
                 {**valid, "title": "🧊" * 121}, {**valid, "description": "x" * 3001}):
        assert client.post(api, data=data).status == 400
    assert client.post(api, data=valid, headers={"Origin": "https://example.org"}).status == 403
    assert client.post(api, data="text").status == 415
    assert client.post(api, data={**valid, "title": "x" * 30000}).status == 413
    assert client.delete(api).status == 405
    assert client.get(api + "?before=invalid").status == 400
    before = client.get(api).json()
    assert len(before["reports"]) == 20 and before["next"], "Seed the local database first"

    browser = getattr(pw, browser_name).launch()
    page = browser.new_page(viewport={"width": 1280, "height": 900})
    errors = []
    page.on("pageerror", lambda error: errors.append(error))
    requests = []
    page.on("request", lambda req: requests.append(req))
    page.route("**/*", lambda route: route.continue_() if route.request.url.startswith(origin + "/")
               else route.abort())
    page.goto(origin + "/bugs")
    expect(page.locator("article")).to_have_count(20)
    page.locator("#older").click()
    expect(page.locator("article").nth(20)).to_be_visible()
    ids = page.locator("article .number").all_text_contents()
    assert len(set(ids)) == len(ids)
    assert ids[20] == "#" + str(client.get(api + f"?before={before['next']}").json()["reports"][0]["id"])
    page.locator("#title").fill(title)
    page.locator("#description").fill(body)
    page.route(api, lambda route: route.abort(), times=1)
    page.locator("button[type=submit]").click()
    expect(page.locator("#result")).to_contain_text("Could not confirm")
    expect(page.locator("#description")).to_have_value(body)
    with page.expect_response(api) as published:
        page.locator("button[type=submit]").click()
    expect(page.locator("#result")).to_contain_text("published")
    expect(page.locator("#description")).to_have_value("")
    expect(page.locator("article").first).to_contain_text(body)
    expect(page.locator("article img")).to_have_count(0)
    assert client.post(api, data=valid).status == 409
    assert client.post(api, data={**valid, "title": title + " again"}).status == 429
    entry = published.value.json()
    assert set(entry) == {"id", "createdAt", "title", "description", "reply", "fixed", "revision"}
    assert entry["title"] == title and entry["description"] == body
    assert entry["reply"] == "" and entry["fixed"] is False and entry["revision"] == 0
    check_edits(client, api, entry)
    page.reload()
    expect(page.locator("article").first).to_contain_text(title)
    for width in (320, 390, 768, 941, 1280):
        page.set_viewport_size({"width": width, "height": 800})
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    check_editor(page, origin)
    for req in requests:
        assert EDIT_KEY not in req.url and EDIT_KEY not in (req.post_data or "")
        if "authorization" in req.headers:
            assert req.url.split("?")[0] == api and req.method in ("GET", "PATCH")
    assert not errors, errors
    browser.close()
    client.dispose()


if __name__ == "__main__":
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("--port", type=int, default=8793)
    cli.add_argument("--browser", choices=("chromium", "firefox", "webkit"), default="chromium")
    args = cli.parse_args()
    check_indexing(args.port)
    with sync_playwright() as playwright:
        check(playwright, args.port, args.browser)
    print("Bug list, pagination, public posting, editing, errors and layout passed on local Pages.")
