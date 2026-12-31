"""Playwright helpers for the card support dialog on the game canvas."""
import io
import time

from PIL import Image

from test_join import click


def confirm_button(page):
    """Locate the solid amber bottom edge of the confirmation button."""
    screen = Image.open(io.BytesIO(page.screenshot())).convert("RGB")
    pixels = screen.load()
    width, height = screen.size
    for y in range(height - 32, height // 2, -2):
        run = 0
        for x in range(10 if width < 600 else width // 5, width // 2):
            r, g, b = pixels[x, y]
            run = run + 1 if r > 216 and 130 < g < 225 and b < 118 else 0
            if run >= 60:
                return x - 30, y - 12


def acknowledge(page):
    """Accept the initial None choice once, including on a resumed table."""
    page.bring_to_front()
    touch = page.evaluate("icewingTouch()")
    deadline = time.monotonic() + 40
    previous = None
    while time.monotonic() < deadline:
        page.wait_for_timeout(300)
        point = confirm_button(page)
        # Wait until egui has measured and centered the dialog.
        if point and point == previous:
            if touch:
                page.touchscreen.tap(*point)
            else:
                click(page, *point)
            return
        previous = point
    raise AssertionError("Card support confirmation did not appear")
