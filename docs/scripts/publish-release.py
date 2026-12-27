"""Verify portable release files. --publish uploads a draft, checks its digests, then publishes."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey

ROOT = Path(__file__).resolve().parents[2]
REPO = "EmilianekIce/ICE-Wing"
NAMES = {"ICE-Wing-windows-x86_64.exe", "ICE-Wing-linux-x86_64"}


def verified_files(directory):
    manifest = directory / "update.json"
    signed = json.loads(manifest.read_bytes())
    public = (ROOT / "crates/icewing-update/src/release-key.hex").read_text("ascii")
    Ed25519PublicKey.from_public_bytes(bytes.fromhex(public)).verify(
        bytes.fromhex(signed["signature"]), signed["payload"].encode())
    release = json.loads(signed["payload"])
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf8"))["workspace"]["package"]["version"]
    if (release["product"] != "ICE-Wing/1" or set(release["assets"]) != NAMES
            or version != release["version"] or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)):
        raise SystemExit("Incorrect release version, product or platforms")
    checks = dict(release["assets"])
    checks["update.json"] = {"size": manifest.stat().st_size,
                             "sha256": hashlib.sha256(manifest.read_bytes()).hexdigest()}
    for name, info in checks.items():
        path = directory / name
        if not path.is_file() or path.is_symlink() or path.stat().st_size != info["size"]:
            raise SystemExit(f"Wrong file or size: {name}")
        with path.open("rb") as file:
            if hashlib.file_digest(file, "sha256").hexdigest() != info["sha256"]:
                raise SystemExit(f"Wrong SHA-256: {name}")
    return "v" + version, checks


def command(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8").strip()


def publish(directory, tag, checks, notes):
    if command("git", "status", "--porcelain"):
        raise SystemExit("Publish from a clean checkout")
    head = command("git", "rev-parse", "HEAD")
    if command("git", "rev-parse", f"{tag}^{{commit}}") != head:
        raise SystemExit("Local tag differs from HEAD")
    remote = command("gh", "api", f"repos/{REPO}/commits/{tag}", "--jq", ".sha")
    if remote != head:
        raise SystemExit("Remote tag differs from HEAD")
    previous = json.loads(command("gh", "api", f"repos/{REPO}/releases?per_page=100"))
    if any(item["tag_name"] == tag for item in previous):
        raise SystemExit("Tag already has a release or draft. Inspect it before retrying.")
    for item in previous:
        other = item["tag_name"]
        if not item["draft"] and re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", other):
            if tuple(map(int, other[1:].split("."))) >= tuple(map(int, tag[1:].split("."))):
                raise SystemExit(f"Already released {other}")
    command("gh", "release", "create", tag, "--repo", REPO, "--draft", "--verify-tag",
            "--title", f"ICE-Wing {tag}", "--notes-file", str(notes.resolve(strict=True)),
            *(str(directory / name) for name in sorted(checks)))
    releases = json.loads(command("gh", "api", f"repos/{REPO}/releases?per_page=100"))
    draft = next(item for item in releases if item["tag_name"] == tag and item["draft"])
    actual = {f["name"]: (f["size"], f["digest"]) for f in draft["assets"] if f["state"] == "uploaded"}
    expected = {name: (info["size"], "sha256:" + info["sha256"]) for name, info in checks.items()}
    if actual != expected or len(draft["assets"]) != len(checks):
        raise SystemExit("Remote assets differ. The draft has not been published.")
    command("gh", "release", "edit", tag, "--repo", REPO, "--draft=false", "--latest")
    print(f"https://github.com/{REPO}/releases/tag/{tag}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dir", type=Path, default=ROOT / "dist")
    parser.add_argument("--publish", type=Path, metavar="NOTES.md", help="Publish with these release notes")
    args = parser.parse_args()
    folder = args.dir.resolve()
    tag, checks = verified_files(folder)
    print(f"{tag} signature and local checksums verified", flush=True)
    if args.publish:
        publish(folder, tag, checks, args.publish)
