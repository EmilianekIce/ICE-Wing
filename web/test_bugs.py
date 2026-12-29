"""Exercise a local Wrangler Pages server with a disposable D1 binding (see docs/web.md)."""
from argparse import ArgumentParser
from uuid import uuid4

from playwright.sync_api import expect, sync_playwright


def check(pw, port):
    origin = f"http://127.0.0.1:{port}"
    api = origin + "/api/bugs"
    client = pw.request.new_context(max_redirects=0)
    title = f"Local test {uuid4().hex}"
    body = "Żółć 🧊\n<img src=x>\n" + "x" * 300
    valid = {"title": title, "description": body}
    for data in ({}, {**valid, "title": " "}, {**valid, "description": " "}, {**valid, "extra": 1},
                 {**valid, "title": "🧊" * 121}, {**valid, "description": "x" * 3001}):
        assert client.post(api, data=data).status == 400
    assert client.post(api, data=valid, headers={"Origin": "https://example.org"}).status == 403
    assert client.post(api, data="text").status == 415
    assert client.post(api, data={**valid, "title": "x" * 30000}).status == 413
    assert client.delete(api).status == 405
    assert client.get(api + "?before=invalid").status == 400
    before = client.get(api).json()
    assert len(before["reports"]) == 20 and before["next"], "Seed the local database first"

    browser = pw.chromium.launch()
    page = browser.new_page(viewport={"width": 1280, "height": 900})
    errors = []
    page.on("pageerror", lambda error: errors.append(error))
    page.route("**/*", lambda route: route.continue_() if route.request.url.startswith(origin + "/")
               else route.abort())
    page.goto(origin + "/bugs")
    expect(page.locator("article")).to_have_count(20)
    page.locator("#older").click()
    expect(page.locator("article").nth(20)).to_be_visible()
    ids = page.locator("article span").all_text_contents()
    assert len(set(ids)) == len(ids)
    assert ids[20] == "#" + str(client.get(api + f"?before={before['next']}").json()["reports"][0]["id"])
    page.locator("#title").fill(title)
    page.locator("#description").fill(body)
    page.route(api, lambda route: route.abort(), times=1)
    page.locator("button[type=submit]").click()
    expect(page.locator("#result")).to_contain_text("Could not confirm")
    expect(page.locator("#description")).to_have_value(body)
    page.locator("button[type=submit]").click()
    expect(page.locator("#result")).to_contain_text("published")
    expect(page.locator("#description")).to_have_value("")
    expect(page.locator("article").first).to_contain_text(body)
    expect(page.locator("article img")).to_have_count(0)
    assert client.post(api, data=valid).status == 409
    assert client.post(api, data={**valid, "title": title + " again"}).status == 429
    entry = client.get(api).json()["reports"][0]
    assert set(entry) == {"id", "createdAt", "title", "description"}
    assert entry["title"] == title and entry["description"] == body
    page.reload()
    expect(page.locator("article").first).to_contain_text(title)
    for width in (320, 390, 768, 941, 1280):
        page.set_viewport_size({"width": width, "height": 800})
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
    assert not errors, errors
    browser.close()
    client.dispose()


if __name__ == "__main__":
    cli = ArgumentParser(description=__doc__)
    cli.add_argument("--port", type=int, default=8793)
    with sync_playwright() as playwright:
        check(playwright, cli.parse_args().port)
    print("Bug list, pagination, public posting, errors and layout passed on local Pages.")
