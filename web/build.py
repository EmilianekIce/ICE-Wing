"""Build the ICE-Wing browser client and stage public static files. Python 3.11+."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(ROOT / "docs" / "scripts"))
from portable import resources  # noqa: E402


def at_start(name):
    """Synchronous lookups needed by the rule engine, font and GLB metadata readers."""
    if not name.startswith("pack/media/"):
        return True
    p = Path(name)
    return (name == "pack/media/index.json" or
            name.startswith("pack/media/fonts/") or
            (name.startswith("pack/media/dice/") and p.suffix == ".glb") or
            (name.startswith("pack/media/ships/") and p.name in ("icon.png", "mounts.json")))


def write_static(out, name, data):
    stem, ext = name.rsplit(".", 1)
    digest = hashlib.sha256(data).hexdigest()[:16]
    target = out / f"{stem}-{digest}.{ext}"
    target.write_bytes(data)
    return target.name


def build_code(bindgen, dest, renderer):
    version = next(p["version"] for p in tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))["package"]
                   if p["name"] == "wasm-bindgen")
    actual = subprocess.check_output([bindgen, "--version"], text=True).strip().split()[-1]
    if actual != version:
        raise ValueError(f"Cargo.lock requires wasm-bindgen-cli {version}, found {actual}")
    subprocess.run(["cargo", "build", "--locked", "--profile", "web", "--target",
                    "wasm32-unknown-unknown", "-p", "icewing-app", "--no-default-features",
                    "--features", renderer], cwd=ROOT, check=True)
    target = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    subprocess.run([bindgen, "--target", "web", "--no-typescript", "--remove-name-section",
                    "--remove-producers-section", "--out-dir", dest,
                    "--out-name", "icewing", target / "wasm32-unknown-unknown/web/icewing.wasm"],
                   check=True)


def launcher_pack(out):
    """Reuse the active launcher's models even in builds containing older packs."""
    launcher = out / "play/index.html"
    if not launcher.is_file():
        return ""
    script = re.search(r'src="\.\./(entry-[0-9a-f]+\.js)"', launcher.read_text("utf-8"))
    if not script:
        return ""
    source = (out / script[1]).read_text("utf-8")
    root = re.search(r'"root":\s*"(pack-[0-9a-f]+)"', source)
    return root[1] if root else ""


def stage_landing(out, media_root=None, *, google_verification=None):
    """Serve the tour at the project root and keep existing media URLs stable."""
    about = out / "about"
    assets = about / "assets"
    assets.mkdir(parents=True, exist_ok=True)
    landing = HERE / "landing"
    for name in ("robots.txt", "sitemap.xml", "404.html"):
        shutil.copyfile(landing / name, out / name)
    for name in ("landing.css", "landing.js", "flyby.js", "releases.js", "releases.json"):
        shutil.copyfile(landing / name, about / name)
    for name in ("ice-wing.jpg", "ice-rise.webp", "ice-rise-tall.webp", "ice-rise-square.webp",
                 "blue-leader.webp", "blue-port.webp", "blue-starboard.webp",
                 "vulture.webp", "intercept.webp", "menu-master.webp", "menu-public.webp",
                 "watch-overview.webp", "watch-zoom.webp", "watch-cleanzoom.webp", "dice-luck.webp",
                 "orbit.webp", "xwing.webp", "fighter.webp", "freighter.webp", "wing.svg",
                 "Inter-Regular.woff2", "Inter-SemiBold.woff2", "OFL.txt", "gameplay.mp4",
                 "plan-flight.jpg"):
        shutil.copyfile(landing / "assets" / name, assets / name)
    for name in ("dogfight", "tabletop", "attack-targets", "combat-dice", "observer"):
        shutil.copyfile(ROOT / "docs/screenshots" / f"{name}.jpg", assets / f"{name}.jpg")
    for faction in ("empire", "rebels"):
        name = f"training-{faction}.json"
        shutil.copyfile(ROOT / "docs/scripts" / name, assets / name)
    shutil.copyfile(landing / "about.html", about / "index.html")
    page = (landing / "index.html").read_text("utf-8")
    # Keep owner verification out of redistributable builds and forks.
    if google_verification is not None:
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", google_verification):
            raise ValueError("Invalid Google site verification value")
        tag = f'<meta name="google-site-verification" content="{google_verification}">'
        page = page.replace("</head>", f"  {tag}\n</head>", 1)
    root = media_root if media_root is not None else launcher_pack(out)
    (out / "index.html").write_bytes(page.replace('data-pack=""', f'data-pack="{root}"').encode("utf-8"))
    shutil.copyfile(HERE / "bugs/index.html", out / "bugs.html")
    for name in ("bugs.js", "bugs.css"):
        shutil.copyfile(HERE / "bugs" / name, about / name)
    # Keep every game, pack and presentation request on static Pages hosting.
    routes = {"version": 1, "include": ["/api/bugs"], "exclude": []}
    (out / "_routes.json").write_text(json.dumps(routes) + "\n", encoding="utf-8", newline="\n")


def stage_headers(out):
    """Only the production home page belongs in search. Cache hashed assets separately."""
    # Pages applies rules in order. Keep the default on pages.dev and on future files.
    # The API is a Function and must set its own header.
    lines = ["/*", "  Referrer-Policy: no-referrer", "  X-Content-Type-Options: nosniff",
             "  X-Frame-Options: SAMEORIGIN", "  X-Robots-Tag: noindex, nofollow, nosnippet", "",
             "https://icewing.net/", "  ! X-Robots-Tag", ""]
    for path in sorted(out.iterdir()):
        if re.fullmatch(r"[a-z]+-[0-9a-f]{16}(?:\.[a-z0-9]+)?", path.name):
            route = "/" + path.name + ("/*" if path.is_dir() else "")
            lines.extend([route, "  Cache-Control: public, max-age=31536000, immutable", ""])
    (out / "_headers").write_bytes(("\n".join(lines) + "\n").encode("utf-8"))


def stage_launcher(out, boot, sky):
    """Publish the launcher under play/ while keeping shared files at their build URLs."""
    # The HTML launcher and the in-game menu use the same browser image cache.
    menu = {}
    for mode in ("public", "private", "bot", "campaign", "coruscant", "endor"):
        image = ROOT / f"crates/icewing-app/assets/menu/{mode}.jpg"
        menu[image.name] = write_static(out, image.name, image.read_bytes())
    # Optional landscape art in episode order. Keep the slots stable on older packs.
    covers = [f"{boot['root']}/media/menu/{name}.png" for name in ("dawn", "frost", "canopy")]
    images = [*menu.values(), *(path if (out / path).is_file() else None for path in covers)]
    # Keep indices 3–8 stable for campaign covers and episodes.
    images.append("about/assets/ice-rise-tall.webp")
    script = "const release = " + json.dumps({**boot, "menu": images}) + ";\n"
    script += (HERE / "keyboard.js").read_text("utf-8") + "\n"
    script += (HERE / "entry.js").read_text("utf-8")
    js = write_static(out, "entry.js", script.encode("utf-8"))
    # Resolve the mat relative to the stylesheet at the site root, including on Pages.
    styles = (HERE / "site.css").read_text("utf-8").replace("sky.jpg", f"{boot['root']}/media/mats/{sky}")
    for name, url in menu.items():
        styles = styles.replace(name, url)
    css = write_static(out, "site.css", styles.encode("utf-8"))
    html = (HERE / "index.html").read_text("utf-8").replace("entry.js", js).replace("site.css", css)
    (out / "play").mkdir(exist_ok=True)
    (out / "play/index.html").write_bytes(html.encode("utf-8"))


def stage(pack, generated, out, notices=None):
    if pack == out or pack in out.parents or out in pack.parents:
        raise ValueError("Keep the site and input pack in separate directories")
    if out.exists() and any(out.iterdir()) and not (out / ".icewing-static").is_file():
        raise ValueError("Choose an empty output directory or an existing ICE-Wing web build")
    out.mkdir(parents=True, exist_ok=True)
    (out / ".icewing-static").touch()
    (out / ".nojekyll").touch()

    # Version large assets separately from code so UI-only releases reuse the browser cache.
    media = []
    digest = hashlib.sha256()
    preload = {}
    payload = bytearray()
    for path, name in resources(pack, notices):
        if not name.startswith("pack/"):
            dest = out / name
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(path, dest)
            continue
        if at_start(name):
            raw = path.read_bytes()
            preload[name] = (len(payload), len(raw))
            payload.extend(raw)
        else:
            with path.open("rb") as f:
                checksum = hashlib.file_digest(f, "sha256").digest()
            digest.update(name.encode("utf-8") + b"\0" + checksum)
            media.append((path, name))
    if "pack/media/index.json" not in preload or not media:
        raise ValueError("Expected the full ICE-Wing media pack")
    root = "pack-" + digest.hexdigest()[:16]
    for path, name in media:
        dest = out / root / name.removeprefix("pack/")
        dest.parent.mkdir(parents=True, exist_ok=True)
        if not dest.is_file() or dest.stat().st_size != path.stat().st_size:
            shutil.copyfile(path, dest)
    header = json.dumps({"index": preload, "media": [name for _, name in media]},
                        separators=(",", ":"), ensure_ascii=False).encode("utf-8")
    bundle = gzip.compress(struct.pack("<I", len(header)) + header + payload, 6, mtime=0)

    def client(renderer):
        source = generated / renderer
        if (source / "snippets").exists():
            # Keep wasm-bindgen's content-addressed relative imports unchanged.
            shutil.copytree(source / "snippets", out / "snippets", dirs_exist_ok=True)
        binary = gzip.compress((source / "icewing_bg.wasm").read_bytes(), 9, mtime=0)
        return {
            "glue": write_static(out, "client.js", (source / "icewing.js").read_bytes()),
            "game": write_static(out, "client.bin", binary),
            "bytes": len(bundle) + len(binary),
        }

    boot = {
        "root": root,
        "data": write_static(out, "cards.bin", bundle),
        **client("webgpu"),
        "webgl2": client("webgl2"),
    }
    shutil.copyfile(ROOT / "crates/icewing-app/assets/icewing.svg", out / "icewing.svg")
    source = pack / "media/mats/standard-02-dark-blue-nebula.jpg"
    if not source.exists():
        source = next((pack / "media/mats").glob("*.jpg"))
    stage_launcher(out, boot, source.name)
    stage_landing(out, root)
    stage_headers(out)
    print(f"{out}\nWebGPU {boot['bytes'] / 1e6:.2f} MB or WebGL 2 "
          f"{boot['webgl2']['bytes'] / 1e6:.2f} MB at launch + JS, {len(media)} on-demand files")
    return boot


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--pack", type=Path, default=ROOT / "pack")
    cli.add_argument("--out", type=Path, default=ROOT / "dist/web")
    cli.add_argument("--bindgen", default="wasm-bindgen")
    cli.add_argument("--generated", type=Path, help="Reuse wasm-bindgen output in webgpu/ and webgl2/ subdirectories")
    cli.add_argument("--rust-notices", type=Path)
    args = cli.parse_args()
    with tempfile.TemporaryDirectory() as work:
        generated = args.generated or Path(work)
        if not args.generated:
            for renderer in ("webgpu", "webgl2"):
                # Both Cargo builds write icewing.wasm. Bind each before building the other.
                build_code(args.bindgen, generated / renderer, renderer)
        stage(args.pack.resolve(), generated, args.out.resolve(), args.rust_notices)
