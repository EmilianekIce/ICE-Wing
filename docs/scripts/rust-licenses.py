"""Rebuild Rust-dependencies.txt from the local Cargo registry, offline.

Run from the root of ICE-Wing with Python 3.11+, fontTools, Cargo and
ripgrep (rg). Use --check to verify an existing inventory without writing.
Run after fetching the locked dependencies for all release targets.
Review notices and bundled third-party content whenever dependencies change.
"""
import argparse
from collections import defaultdict
import os
from pathlib import Path
import re
import subprocess
import tomllib
import xml.etree.ElementTree as ET

from fontTools.ttLib import TTFont


TARGETS = {
    "x86_64-pc-windows-msvc": "Windows",
    "x86_64-unknown-linux-gnu": "Linux",
    "wasm32-unknown-unknown": "Web",
}
ROOT_FILE = re.compile(
    r"^(?:licen[sc]e|copying|unlicen[sc]e|notice|copyright|patents|ofl|authors|credits|"
    r"third.party|thirdparty|mit-license|apache-license)([. _-]|$)", re.I
)
EXTRA = {
    "epaint_default_fonts": [
        "fonts/emoji-icon-font-mit-license.txt", "fonts/UFL.txt",
        "fonts/OFL.txt", "fonts/Hack-Regular.txt",
    ],
    "gilrs": ["SDL_GameControllerDB/LICENSE"],
    "regex-syntax": ["src/unicode_tables/LICENSE-UNICODE"],
    "ring": [
        "src/polyfill/once_cell/LICENSE-APACHE",
        "src/polyfill/once_cell/LICENSE-MIT", "third_party/fiat/LICENSE",
    ],
    "tracing-core": ["src/spin/LICENSE"],
    "wayland-protocols": ["protocols/COPYING"],
    "wayland-protocols-plasma": ["plasma-wayland-protocols/COPYING.LIB"],
}
HEADER = """ICE-Wing - Rust dependency licenses and third-party notices

Desktop features: portable, self-update
Windows: x86_64-pc-windows-msvc
Linux: x86_64-unknown-linux-gnu
Web: wasm32-unknown-unknown (webgpu and webgl2 builds)

This inventory follows the locked normal dependency graph for icewing-app.
It includes transitive dependencies and some compile-time components.
Platform labels identify Cargo targets. A listing does not imply that every
component or feature of a package is present in the compiled application.

The index identifies package versions and the license expressions declared
by the packages. Texts supplied by multiple packages are printed once in the
second part. Each L-number refers to a text there. Standard license texts
are identified separately where the crate archive lacks a root license file.
Additional notices cover selected bundled fonts, embedded code and protocols.
"""


def packages():
    result = defaultdict(list)
    for target, label in TARGETS.items():
        cmd = [
            "cargo", "tree", "-p", "icewing-app",
            "--target", target, "--locked", "--offline", "--prefix", "none",
            "-e", "normal", "-f", "{p}",
        ]
        variants = ("webgpu", "webgl2") if label == "Web" else ("portable,self-update",)
        lines = (line for features in variants
                 for line in subprocess.check_output(cmd + ["--features", features], encoding="utf-8").splitlines())
        for line in lines:
            match = re.match(r"([a-zA-Z0-9_-]+) v([^ ]+)", line)
            if not match:
                raise ValueError(f"Unknown Cargo line {line!r}")
            name, version = match.groups()
            if not name.startswith("icewing-") and label not in result[name, version]:
                result[name, version].append(label)
    return dict(sorted(result.items()))


def registry(graph):
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    for root in sorted((cargo / "registry/src").glob("index.crates.io-*")):
        if all((root / f"{n}-{v}" / "Cargo.toml").is_file() for n, v in graph):
            return root
    raise RuntimeError("The local Cargo registry is missing one or more locked packages.")


def source_notices(root, paths):
    # Limit command length on Windows and avoid scanning unrelated registry packages.
    notices = defaultdict(set)
    targets = sorted(p.name for p in paths)
    for i in range(0, len(targets), 180):
        cmd = [
            "rg", "-j", "6", "--no-ignore", "-H", "--no-heading", "--max-columns", "245",
            "-i", "-g", "*.{rs,h,c,cc,cpp,S,s,inl,wgsl,asm}",
            "-g", "!**/{tests,benches,examples,fuzz}/**", "--",
            r"^\s*(?://[!/]*|/\*|\*|#)\s*(?:SPDX-FileCopyrightText: |Copyright\s+|©\s*)"
            r"(?:\([cC]\)\s*|©\s*)?(?:[1-2][09]\d\d|[a-zA-Z])",
            *targets[i:i + 180],
        ]
        scan = subprocess.run(cmd, cwd=root, capture_output=True, encoding="utf-8", errors="replace")
        if scan.returncode not in (0, 1):
            raise RuntimeError(scan.stderr)
        for row in scan.stdout.splitlines():
            filename, _, line = row.partition(":")
            text = line.strip(" \t/*#!")
            if re.search(r"(?i)^copyright (?:notice|holder|owner|law|is |and |or |in |agreement|permissions?)", text):
                continue
            if re.match(r"(?i)(?:Copyright|SPDX-FileCopyrightText|©)", text) and not re.search(
                r"(?i)(?:\\n|<year>|yyyy|\[\w{4}\])", text
            ):
                notices[Path(filename).parts[0]].add(text)
    return notices


def render(graph):
    root = registry(graph)
    paths = {k: root / f"{k[0]}-{k[1]}" for k in graph}
    headers = source_notices(root, paths.values())

    def read(name, filename):
        directory = next(path for (n, _), path in paths.items() if n == name)
        return (directory / filename).read_text(encoding="utf-8")

    standard = {
        "Apache-2.0": read("ab_glyph", "LICENSE"),
        "MIT-0": read("encase", "LICENSE"),
        "MIT": read("bevy", "LICENSE-MIT"),
        "BSL-1.0": read("error-code", "LICENSE"),
        "Unlicense": read("aho-corasick", "UNLICENSE"),
    }
    ofl = read("epaint_default_fonts", "fonts/OFL.txt")
    chromium = read("ring", "LICENSE-BoringSSL").split(
        "Copyright 2015 The Chromium Authors. All rights reserved."
    )[1].strip()
    contents = {}

    def record(text):
        text = "\n".join(line.rstrip() for line in text.splitlines()).strip("\n")
        if not text:
            raise ValueError("Empty notice")
        return contents.setdefault(text, f"L{len(contents) + 1:04d}")

    lines = [HEADER, f"Package index ({len(graph)} external package versions)", ""]
    fallback = []
    for (name, version), p in paths.items():
        meta = tomllib.loads((p / "Cargo.toml").read_text(encoding="utf-8"))["package"]
        license_id = meta.get("license") or meta.get("license-file")
        platforms = ", ".join(graph[name, version])
        lines.extend([f"{name} {version} [{platforms}]", f"  Cargo license: {license_id}"])
        files = sorted(Path(e.path) for e in os.scandir(p) if e.is_file() and ROOT_FILE.match(e.name))
        if (extra := meta.get("license-file")) and p / extra not in files:
            files.append(p / extra)
        if not files:
            fallback.append(name)
            if (url := meta.get("repository", "")).startswith("https://"):
                lines.append(f"  Project: {url}")
            if name == "taffy":
                authors = [author.split(" <")[0] for author in meta["authors"]]
                lines.append("  Package authors: " + ", ".join(authors))
            choices = set(re.split(r"[ ()/]+", license_id))
            if choices - set(standard) - {"", "AND", "OR"} and name != "epaint_default_fonts":
                raise ValueError(f"Review missing license for {name} ({license_id})")
            for key, text in standard.items():
                if key in choices:
                    lines.append(f"  Standard {key}: {record(text)}")
        for f in [*files, *(p / file for file in EXTRA.get(name, []))]:
            if not f.resolve().is_relative_to(p.resolve()):
                raise ValueError(f"License file outside package {name}")
            lines.append(f"  {f.relative_to(p).as_posix()}: " + record(f.read_text(encoding="utf-8-sig")))
        if name in ("bevy_text", "sctk-adwaita", "epaint_default_fonts"):
            for path in sorted(p.rglob("*.ttf")):
                with TTFont(path) as font:
                    labels = sorted({
                        item.toUnicode().split("This Font Software")[0].strip()
                        for item in font["name"].names if item.nameID == 0 and item.toUnicode().strip()
                    })
                if labels:
                    lines.append(f"  {path.name}: " + record("\n".join(labels)))
            if name != "epaint_default_fonts":
                lines.append("  Standard OFL-1.1: " + record(ofl))
        if name.startswith("wayland"):
            protocols = set()
            for path in sorted(p.rglob("*.xml")):
                for el in ET.parse(path).iter("copyright"):
                    if el.text and el.text.strip():
                        protocols.add(record(el.text.strip()))
            if protocols:
                lines.append("  Protocol notices: " + ", ".join(sorted(protocols)))
        if heads := sorted(headers[p.name]):
            lines.append("  Source notices: " + record("\n".join(heads)))
            if any("Chromium Authors" in text for text in heads):
                lines.append("  Chromium BSD terms: " + record(chromium))
        if name == "guillotiere":
            lines.append("  Standard Apache-2.0: " + record(standard["Apache-2.0"]))
        lines.append("")

    if set(contents.values()) != set(re.findall(r"L[0-9]{4}", "\n".join(lines))):
        raise ValueError("Notice reference mismatch")
    lines.append("License texts and notices")
    for text, number in contents.items():
        lines.extend(["", "=" * 74, number, "=" * 74, "", text])
    result = "\n".join(lines) + "\n"
    if re.search(
        r"(?i)(?:[a-z]:[\\/](?:Users|Windows)|/home/|/mnt/c/|/users/[^/]+/\.cargo|"
        r"\.icesecret|\.icesave|\.cargo/registry|github_pat_|ghp_[A-Za-z0-9]{28}|"
        r"BEGIN [A-Z ]*PRIVATE KEY)", result
    ) or str(Path.cwd()) in result or str(Path.home()) in result:
        raise ValueError("Check generated inventory for private data before distribution")
    print(f"{len(graph)} packages, {len(contents)} texts, {len(fallback)} standard license fallbacks")
    return result.encode("utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="Compare without changing any files")
    args = parser.parse_args()
    output = Path("scratch/Rust-dependencies.txt")
    output.parent.mkdir(exist_ok=True)
    lock = Path("Cargo.lock").read_bytes()
    result = render(packages())
    if lock != Path("Cargo.lock").read_bytes():
        raise SystemExit("Cargo.lock changed while collecting notices. Run again.")
    if args.check:
        if not output.is_file() or output.read_bytes() != result:
            raise SystemExit("Rust-dependencies.txt is missing or out of date")
        print("Rust-dependencies.txt is current")
    else:
        output.write_bytes(result)


if __name__ == "__main__":
    main()
