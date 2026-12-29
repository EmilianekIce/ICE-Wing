"""Package a verified ICE-Wing site as a preview or a publisher-signed Android release."""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import tomllib
import zipfile


HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
JAVA = Path(os.environ["JAVA_HOME"]) / "bin"
SDK = Path(os.environ["ANDROID_HOME"])
ANDROID = SDK / "platforms/android-36/android.jar"
TOOLS = SDK / "build-tools/36.0.0"


def run(*args):
    subprocess.run(args, check=True)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def assets(site):
    """Include just the active launcher, its two renderers, data, credits and media."""
    if not (site / ".icewing-static").is_file():
        raise ValueError(f"{site} is not a web/build.py output directory")
    files = {}

    def add(name):
        source = site / name
        if (not source.is_file() or source.is_symlink() or "\\" in name
                or source.resolve().relative_to(site).as_posix() != name):
            raise ValueError(f"Missing or invalid web asset: {name}")
        files[name] = source
        return source

    def hashed(name):
        source = add(name)
        if not source.stem.endswith("-" + digest(source)[:16]):
            raise ValueError(f"Mismatched web asset: {name}")
        return source

    for name in ("NOTICE", "LICENSE", "docs/third-party-assets.md", "LICENSES/Rust-dependencies.txt",
                 "icewing.svg", "about/assets/wing.svg", "about/assets/OFL.txt"):
        add(name)
    for path in (site / "LICENSES").glob("*.txt"):
        add("LICENSES/" + path.name)
    page = add("play/index.html").read_text("utf-8")
    entry = re.search(r'src="\.\./(entry-[0-9a-f]+\.js)"', page)[1]
    css = re.search(r'href="\.\./(site-[0-9a-f]+\.css)"', page)[1]
    for url in re.findall(r'url\("([^"]+)"\)', hashed(css).read_text("utf-8")):
        add(url)
    script = hashed(entry).read_text("utf-8")
    release = json.loads(re.match(r"const release = (.*);\n", script)[1])
    data = hashed(release["data"])
    for backend in [release, release["webgl2"]]:
        hashed(backend["glue"])
        game = hashed(backend["game"])
        with gzip.open(game) as f:
            if f.read(8) != b"\0asm\x01\0\0\0" or game.stat().st_size + data.stat().st_size != backend["bytes"]:
                raise ValueError(f"Invalid WebAssembly release: {game}")
    for path in (site / "snippets").rglob("*.js"):
        add(path.relative_to(site).as_posix())
    with gzip.open(data) as f:
        header = json.loads(f.read(int.from_bytes(f.read(4), "little")))
    media = hashlib.sha256()
    for name in header["media"]:
        path = add(release["root"] + "/" + name.removeprefix("pack/"))
        media.update(name.encode("utf-8") + b"\0" + bytes.fromhex(digest(path)))
    if release["root"] != "pack-" + media.hexdigest()[:16]:
        raise ValueError("Media differs from the active web build")
    return files


def preview_key():
    # Dedicated development identity outside the checkout. Never use for releases.
    key = Path.home() / ".android/icewing-preview.p12"
    if not key.exists():
        key.parent.mkdir(parents=True, exist_ok=True)
        run(JAVA / "keytool", "-genkeypair", "-keystore", key, "-storetype", "PKCS12",
            "-storepass", "android", "-alias", "preview", "-dname", "CN=ICE-Wing local preview",
            "-keyalg", "RSA", "-keysize", "3072", "-validity", "10000")
    return key


def build(site, out, rev, release_key=None):
    if out.exists() or out.suffix != ".apk":
        raise ValueError("Choose a new .apk path")
    files = assets(site)
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    major, minor, patch = map(int, version.split("."))
    code = (major * 10000 + minor * 100 + patch) * 100
    if minor >= 100 or patch >= 100 or not 0 < code <= 2_100_000_000:
        raise ValueError("Version outside the Android release range")
    manifest = (HERE / "AndroidManifest.xml").read_text("utf-8")
    if release_key:
        if (release_key.is_relative_to(ROOT) or not release_key.is_file()
                or out.name != f"ICE-Wing-{version}-android.apk"):
            raise ValueError("Use an external release keystore and the versioned APK name")
        manifest = manifest.replace('package="net.icewing.preview"', 'package="net.icewing.game"')
        if 'package="net.icewing.game"' not in manifest or "REQUEST_INSTALL_PACKAGES" not in manifest:
            raise ValueError("Invalid release manifest")
    else:
        code += rev
        version += f"-mobile.{rev}"
        manifest = "\n".join(line for line in manifest.splitlines() if "<!-- release only -->" not in line)
        if "REQUEST_INSTALL_PACKAGES" in manifest:
            raise ValueError("Preview cannot request installer access")
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as temp:
        work = Path(temp)
        resources = work / "res.zip"
        unsigned = work / "game.apk"
        aligned = work / "aligned.apk"
        signed = work / "signed.apk"
        classes = work / "classes"
        classes.mkdir()
        run(TOOLS / "aapt2", "compile", "--dir", HERE / "res", "-o", resources)
        source = work / "AndroidManifest.xml"
        source.write_text(manifest, encoding="utf-8")
        run(TOOLS / "aapt2", "link", "-I", ANDROID, "--manifest", source,
            "--version-code", str(code), "--version-name", version, "-o", unsigned, resources)
        run(JAVA / "javac", "-encoding", "UTF-8", "-g:none", "-Xlint:all,-options", "-Werror",
            "-source", "8", "-target", "8", "-bootclasspath",
            os.pathsep.join(map(str, (TOOLS / "core-lambda-stubs.jar", ANDROID))),
            "-d", classes, *sorted(HERE.glob("*.java")))
        run(JAVA / "java", "-cp", TOOLS / "lib/d8.jar", "com.android.tools.r8.D8",
            "--min-api", "30", "--lib", ANDROID, "--release", "--output", work,
            *sorted(classes.rglob("*.class")))
        run(JAVA / "javac", "-encoding", "UTF-8", "-cp", classes, "-d", classes,
            HERE / "tests/SiteFilesTest.java", HERE / "tests/UpdateTest.java")
        run(JAVA / "java", "-ea", "-cp", classes, "net.icewing.preview.UpdateTest")
        subprocess.run([JAVA / "java", "-cp", classes, "net.icewing.preview.SiteFilesTest"],
                       input="\n".join(files).encode("utf-8"), check=True)
        with zipfile.ZipFile(unsigned, "a") as apk:
            apk.write(work / "classes.dex", "classes.dex")
            for name, path in sorted(files.items()):
                direct = path.suffix in {".jpg", ".png", ".bin", ".webp", ".woff2"}
                apk.write(path, "assets/site/" + name, zipfile.ZIP_STORED if direct else zipfile.ZIP_DEFLATED)
        run(TOOLS / "zipalign", "4", unsigned, aligned)
        unsigned.unlink()  # Avoid keeping three copies of the game while signing.
        signer = [JAVA / "java", "--enable-native-access=ALL-UNNAMED", "-jar", TOOLS / "lib/apksigner.jar"]
        if release_key:
            if sys.stdin.isatty():
                raise ValueError("Supply the keystore password via a pipe")
            password = sys.stdin.buffer.readline().rstrip(b"\r\n")
            if not password:
                raise ValueError("Missing signing password")
            subprocess.run([*signer, "sign", "--ks", release_key, "--ks-key-alias", "icewing",
                            "--ks-pass", "stdin", "--v4-signing-enabled", "false", "--out", signed,
                            aligned], input=password + b"\n", check=True)
        else:
            run(*signer, "sign", "--ks", preview_key(), "--ks-key-alias", "preview",
                "--ks-pass", "pass:android", "--v4-signing-enabled", "false", "--out", signed, aligned)
        aligned.unlink()
        run(TOOLS / "zipalign", "-c", "4", signed)
        report = subprocess.check_output([*signer, "verify", "--verbose", "--print-certs", signed],
                                         encoding="utf-8")
        print(report, end="")
        if release_key:
            expected = (HERE / "release-cert.sha256").read_text("ascii").strip()
            certs = re.findall(r"certificate SHA-256 digest: ([0-9a-f]{64})", report)
            if certs != [expected] or "Verified using v3 scheme (APK Signature Scheme v3): true" not in report:
                raise ValueError("Wrong Android release certificate or signature scheme")
        with zipfile.ZipFile(signed) as apk:
            for name, path in files.items():
                with apk.open("assets/site/" + name) as f:
                    if hashlib.file_digest(f, "sha256").hexdigest() != digest(path):
                        raise ValueError(f"Incorrect bytes in APK: {name}")
        signed.rename(out)
    print(f"{out}\n{version} ({code}), {len(files)} site assets, {out.stat().st_size} bytes\nSHA-256 {digest(out)}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--site", type=Path, default=ROOT / "dist/mobile-web")
    cli.add_argument("--out", type=Path, default=ROOT / "dist/ICE-Wing-mobile.apk")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--revision", type=int, choices=range(1, 100), metavar="N", default=1)
    mode.add_argument("--release-key", type=Path, help="External keystore. Read password from stdin.")
    args = cli.parse_args()
    build(args.site.resolve(), args.out.resolve(), args.revision,
          args.release_key.resolve() if args.release_key else None)
