"""Sign the two portable release assets with a local, DPAPI-protected Ed25519 key.

Python 3.11+, cryptography, Windows. No signing secrets in Git or on GitHub.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib
import zipfile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


ROOT = Path(__file__).resolve().parents[2]
PUBLIC = ROOT / "crates/icewing-update/src/release-key.hex"
NAMES = ("ICE-Wing-windows-x86_64.exe", "ICE-Wing-linux-x86_64")


def dpapi(action, data):
    if action not in ("Protect", "Unprotect"):
        raise ValueError(action)
    # Binary data is sent through anonymous pipes, never on a command line.
    cmd = (
        "$ErrorActionPreference='Stop';"
        "Add-Type -AssemblyName System.Security;"
        "$inputBytes=New-Object System.IO.MemoryStream;"
        "[Console]::OpenStandardInput().CopyTo($inputBytes);"
        "$outputBytes=[Security.Cryptography.ProtectedData]::" + action +
        "($inputBytes.ToArray(),$null,'CurrentUser');"
        "[Console]::OpenStandardOutput().Write($outputBytes,0,$outputBytes.Length)"
    )
    ps = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    return subprocess.run([ps, "-NoProfile", "-NonInteractive", "-Command", cmd],
                          input=data, stdout=subprocess.PIPE, check=True).stdout


def load_key(initialize):
    secret = Path(os.environ["LOCALAPPDATA"]) / "ICE-Wing-publisher/ed25519.dpapi"
    if initialize:
        if secret.exists() or PUBLIC.exists():
            raise SystemExit("Key already configured. Never overwrite an existing key.")
        key = Ed25519PrivateKey.generate()
        secret.parent.mkdir(parents=True, exist_ok=True)
        encrypted = dpapi("Protect", key.private_bytes_raw())
        with secret.open("xb") as f:
            f.write(encrypted)
        with PUBLIC.open("x", encoding="ascii", newline="\n") as f:
            f.write(key.public_key().public_bytes_raw().hex() + "\n")
    key = Ed25519PrivateKey.from_private_bytes(dpapi("Unprotect", secret.read_bytes()))
    if key.public_key().public_bytes_raw().hex() != PUBLIC.read_text("ascii").strip():
        raise SystemExit("This key does not match the public key in the application.")
    return key


def sign(directory, key):
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf8"))["workspace"]["package"]["version"]
    if not re.fullmatch(r"(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)", version):
        raise SystemExit("Use a stable X.Y.Z version")
    assets = {}
    bundle = None
    for name in NAMES:
        path = directory / name
        with path.open("rb") as f:
            if not f.read(4).startswith(b"MZ" if name.endswith(".exe") else b"\x7fELF"):
                raise SystemExit(f"Wrong executable format: {name}")
            f.seek(0)
            digest = hashlib.file_digest(f, "sha256").hexdigest()
        with zipfile.ZipFile(path) as archive:
            if not archive.comment.startswith(b"ICE-Wing-") or archive.testzip():
                raise SystemExit(f"Invalid portable bundle: {name}")
            if bundle is not None and bundle != archive.comment:
                raise SystemExit("Both platforms must ship the same data and licenses.")
            bundle = archive.comment
        assets[name] = dict(size=path.stat().st_size, sha256=digest)
    payload = json.dumps(dict(product="ICE-Wing/1", version=version, assets=assets),
                         separators=(",", ":"), sort_keys=True)
    signature = key.sign(payload.encode())
    key.public_key().verify(signature, payload.encode())
    with (directory / "update.json").open("x", encoding="ascii", newline="\n") as f:
        json.dump(dict(payload=payload, signature=signature.hex()), f, indent=2)
        f.write("\n")
    print(f"Signed v{version}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--init", action="store_true", help="First release of a new fork only")
    group.add_argument("--dir", type=Path, help="Directory with the two completed portable files")
    args = parser.parse_args()
    signing_key = load_key(args.init)
    if args.dir:
        sign(args.dir, signing_key)
