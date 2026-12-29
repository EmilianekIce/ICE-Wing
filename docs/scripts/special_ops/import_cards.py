"""Import the supplied full-color Special Operatives print sheets into an ICE-Wing pack.

Requires PyMuPDF >= 1.24. No network, card data changes or full media rebuild.
"""

import argparse
import hashlib
import json
from pathlib import Path
from tempfile import NamedTemporaryFile

import pymupdf


# Coordinates are specific to the Dec 20, 2026 standard edition. Some cards
# include text laid over several images, so render the final PDF page region.
SOURCE_SHA256 = "14d1b6d3ee13c57c6fd1c775cf75dbef69db90bd87a54c6ffe7f374bf3febcca"

# Page (one-based), effective YASB key stem, top left in PDF points.
PILOTS = [
    (2, "runehaako", 46.5, 110),
    (2, "nuvovindi", 219.5, 110),
    (2, "nutegunray", 392.5, 110),
    (2, "kalani", 119.5, 361.5),
    (2, "generalgrievous", 321, 361.5),
    (5, "wrecker", 126.48, 113.4),
    (5, "tech", 324.84, 113.4),
    (5, "omega", 126.48, 364.92),
    (5, "hunter", 324.84, 364.92),
    (8, "iotasquadronpilot", 45.72, 109.92),
    (8, "disruptor", 218.52, 109.92),
    (8, "pulse", 391.32, 109.92),
    (8, "screech", 45.72, 361.44),
    (8, "tormentor", 218.52, 361.08),
    (8, "thunderclap", 391.32, 360.36),
    (9, "hansolo", 228.12, 249.84),
    (11, "torradoza", 46.25, 110),
    (11, "hypefazon", 219, 110),
    (11, "griffhalloran", 391.75, 110),
    (11, "freyafenris", 129.5, 360.25),
    (11, "bokeevil", 308, 360.5),
    (12, "hodo", 122.16, 158.76),
    (12, "jojo", 306.24, 158.76),
]

# Page 10 also reprints Maneuver-Assist and Target-Assist. The game already
# has separate artwork for those two existing upgrades, keep it unchanged.
UPGRADES = [
    (3, "sarnath", 61.5, 111),
    (3, "runehaako", 315, 111),
    (3, "pogglethelesser", 61, 297.5),
    (3, "nutegunray", 315.5, 296),
    (3, "admiraltrench", 61, 482.25),
    (3, "lapizcutter", 315.75, 482.25),
    (4, "wattambor", 60, 108.5),
    (6, "echo", 62.04, 111.24),
    (6, "hunter", 316.92, 109.2),
    (6, "gonky", 63.96, 297.84),
    (6, "tech", 315.96, 297.84),
    (6, "wrecker", 62.04, 484.56),
    (6, "themarauder", 314.16, 484.56),
    (7, "omega", 62.4, 111.24),
    (7, "crosshair", 314.4, 111.24),
    (10, "defenseassistmgk300", 316.2, 108.84),
    (13, "powerdiverted", 65.52, 110.16),
    (13, "powerdiverted-sideb", 313.32, 110.16),
    (13, "heavytwinlaserturret", 196.92, 294),
]


def render(source: Path):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != SOURCE_SHA256:
        raise ValueError("Expected the Dec 20, 2026 Special Ops standard color PDF. "
                         "For a different edition, check the page layout and card IDs first.")
    with pymupdf.open(stream=data, filetype="pdf") as doc:
        for kind, layout, w, h in (("pilots", PILOTS, 170, 238), ("upgrades", UPGRADES, 238, 170)):
            for page, name, x, y in layout:
                stem, _, side = name.partition("-")
                key = f"{stem}-specialoperatives" + (f"-{side}" if side else "")
                pix = doc[page - 1].get_pixmap(dpi=200, clip=(x, y, x + w, y + h))
                yield kind, key, pix.tobytes("jpg", jpg_quality=95)


def import_cards(pack: Path, source: Path):
    index = pack / "media/index.json"
    original = index.read_bytes()
    media = json.loads(original)
    if media["format"] != 1:
        raise ValueError("Expected media/index.json format 1")
    pending = {}
    for kind, key, image in render(source):
        cards = media["cards"][kind]
        path = f"media/cards/{kind}/{key}.jpg"
        target = pack / path
        if cards.get(key, path) != path:
            raise ValueError(f"{kind}/{key} already points to {cards[key]}")
        if target.exists():
            if target.read_bytes() != image:
                raise ValueError(f"Refusing to overwrite a different image at {target}")
        else:
            pending[target] = image
        cards[key] = path
        # The full artwork includes the card title, text, charges and actions.
        media.get("card_crops", {}).get(kind, {}).pop(key, None)

    # Validate all destinations before writing. Publish the index last.
    for target, image in pending.items():
        target.parent.mkdir(parents=True, exist_ok=True)
        with target.open("xb") as file:
            file.write(image)
    for kind in ("pilots", "upgrades"):
        media["cards"][kind] = dict(sorted(media["cards"][kind].items()))
    if media != json.loads(original):
        with NamedTemporaryFile(dir=index.parent, delete=False) as tmp:
            tmp.write((json.dumps(media, ensure_ascii=False, indent=2) + "\n").encode())
        Path(tmp.name).replace(index)
    print(f"{pack}: {len(pending)} new images. Verified {len(PILOTS)} pilots "
          f"and {len(UPGRADES)} upgrade faces.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pack", type=Path, required=True)
    parser.add_argument("--pdf", type=Path, required=True)
    args = parser.parse_args()
    import_cards(args.pack, args.pdf)
