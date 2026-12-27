"""Copy a portable ICE-Wing pack, removing image metadata without re-encoding.

Python 3.10+ and Pillow. Use a new destination. The source remains untouched.
This is a privacy check for the release pack, not a grant of distribution rights.
Inspect the sources and licensing of new assets separately.
"""

import argparse
import hashlib
import io
import re
import struct
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image, IptcImagePlugin


PNG_METADATA = {b"tEXt", b"zTXt", b"iTXt", b"eXIf", b"tIME"}
JPEG_METADATA = {0xE1, 0xEC, 0xED, 0xFE}  # EXIF/XMP, Ducky, Photoshop/IPTC, COM
RIGHTS = re.compile(
    r"author|artist|copyright|license|licence|attribution|credit|byline|"
    r"rights|usageterms|webstatement|^creator$|^owner$|^source$|^publisher$",
    re.I,
)


def check_credits(image):
    """Stop for review before dropping credits, rights or unrecognized notes."""
    if image.getexif().get(274, 1) != 1:
        raise ValueError("Non-default orientation needs review")
    for tag in (270, 315, 33432, 37510, 40093):
        if image.getexif().get(tag):
            raise ValueError("EXIF credit or description needs review")
    if image.format == "PNG":
        for key, value in image.text.items():
            if key == "Raw profile type iptc":
                profile = bytes.fromhex(value.split("\n", 3)[-1])
                # IPTC creation date/time from the original PNG export.
                for field in re.findall(rb"\x1c(..)", profile):
                    if field not in (b"\x027", b"\x02<"):
                        raise ValueError("IPTC field needs review")
            elif key == "Comment" and value == "Created with GIMP":
                continue
            elif not key.startswith(("Thumb::", "date:")) and key not in (
                "XML:com.adobe.xmp", "Raw profile type exif", "Software", "software"
            ):
                raise ValueError("Unrecognized PNG text needs review")
    else:
        iptc = IptcImagePlugin.getiptcinfo(image) or {}
        if set(iptc) - {(1, 90), (2, 0), (2, 55), (2, 60)}:
            raise ValueError("IPTC field needs review")
        if {1034, 1035} & image.info.get("photoshop", {}).keys():
            raise ValueError("Photoshop rights need review")
        for marker, data in image.applist:
            if marker == "COM" or (marker == "APP12" and not (
                data.startswith(b"Ducky") and len(data) == 15
            )):
                raise ValueError("JPEG comment needs review")

    xmp = image.info.get("xmp") or image.info.get("XML:com.adobe.xmp")
    if xmp:
        if isinstance(xmp, str):
            xmp = xmp.encode()
        if b"<!" in xmp:
            raise ValueError("Unexpected XMP declaration")
        for node in ET.fromstring(xmp).iter():
            for name, value in [(node.tag, "".join(node.itertext())), *node.attrib.items()]:
                field = name.rsplit("}", 1)[-1]
                if value.strip() and (
                    RIGHTS.search(field) or (field == "Marked" and value.lower() != "false")
                ):
                    raise ValueError("XMP attribution or rights need review")


def strip_png(raw):
    out = bytearray(raw[:8])
    i = 8
    while i + 12 <= len(raw):
        length, kind = struct.unpack_from(">I4s", raw, i)
        end = i + 12 + length
        if kind not in PNG_METADATA:
            out.extend(raw[i:end])
        i = end
        if kind == b"IEND" and i == len(raw):
            return bytes(out)
    raise ValueError("Malformed PNG or trailing data")


def strip_jpeg(raw):
    out = bytearray(raw[:2])
    i = 2
    while i + 4 <= len(raw) and raw[i] == 0xFF:
        marker = raw[i + 1]
        if marker == 0xDA:  # Keep the compressed scans verbatim.
            if not raw.endswith(b"\xff\xd9") or re.search(rb"\xff[\xe1\xec\xed\xfe\xd9]", raw[i:-2]):
                raise ValueError("Unexpected JPEG metadata or trailing data")
            return bytes(out) + raw[i:]
        size = int.from_bytes(raw[i + 2:i + 4], "big")
        if size < 2:
            break
        end = i + 2 + size
        if marker not in JPEG_METADATA:
            out.extend(raw[i:end])
        i = end
    raise ValueError("Malformed JPEG header")


def pixels(image):
    return image.size, image.info.get("icc_profile"), hashlib.sha256(
        image.convert("RGBA").tobytes()
    ).digest()


def clean_image(raw):
    with Image.open(io.BytesIO(raw)) as original:
        original.load()
        if original.format not in ("JPEG", "PNG") or getattr(original, "n_frames", 1) != 1:
            raise ValueError("Unexpected image format")
        check_credits(original)
        before = pixels(original)
        clean = strip_png(raw) if original.format == "PNG" else strip_jpeg(raw)
    with Image.open(io.BytesIO(clean)) as result:
        if pixels(result) != before:
            raise ValueError("Pixels or color profile changed")
    return clean


def resources(source):
    for name in ("manifest.json", "data", "media", "yasb"):
        root = source / name
        if not root.exists() or root.is_symlink() or root.resolve() != root:
            raise ValueError(f"Missing or redirected pack resource: {name}")
        for path in [root] if root.is_file() else sorted(root.rglob("*")):
            if path.is_symlink() or path.resolve() != path:
                raise ValueError("Redirected pack resource")
            if path.is_file():
                yield path


def export(source, output):
    if output.exists() or output.is_symlink() or output.resolve().is_relative_to(source):
        raise ValueError("Use a new destination outside the source")
    output.parent.mkdir(parents=True, exist_ok=True)
    total = images = saved = 0
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        stage = Path(temp) / "pack"
        for path in resources(source):
            name = path.relative_to(source)
            target = stage / name
            target.parent.mkdir(parents=True, exist_ok=True)
            data = path.read_bytes()
            if path.suffix.lower() in (".png", ".jpg", ".jpeg"):
                try:
                    clean = clean_image(data)
                except Exception as exc:
                    raise ValueError(f"Review {name}: {exc}") from exc
                saved += len(data) - len(clean)
                data = clean
                images += 1
            target.write_bytes(data)
            total += 1
        stage.rename(output)
    print(f"{total} files, {images} images verified, {saved} metadata bytes removed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.source.resolve(), args.output)
