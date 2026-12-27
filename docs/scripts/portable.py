"""Bundle an ICE-Wing binary built with --features portable and a local pack."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import tempfile
import zipfile


ROOT = Path(__file__).resolve().parents[2]


def resources(pack, rust_notices=None):
    for name in ("manifest.json", "data", "media", "yasb"):
        source = pack / name
        if not source.exists():
            raise FileNotFoundError(source)
        paths = [source] if source.is_file() else sorted(source.rglob("*"))
        for path in paths:
            if path.is_file():
                if path.is_symlink() or not path.resolve().is_relative_to(pack):
                    raise ValueError(path)
                yield path, "pack/" + path.relative_to(pack).as_posix()
    for name in ("LICENSE", "NOTICE", "docs/third-party-assets.md"):
        yield ROOT / name, name
    for path in sorted((ROOT / "LICENSES").glob("*.txt")):
        yield path, path.relative_to(ROOT).as_posix()
    if rust_notices is not None:
        yield rust_notices, "LICENSES/Rust-dependencies.txt"


def bundle(binary, pack, output, rust_notices=None):
    if output.exists():
        raise FileExistsError(output)
    if zipfile.is_zipfile(binary):
        raise ValueError("Expected the original executable without a bundle")
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        staged = Path(temp) / "game"
        with binary.open("rb") as src, staged.open("wb") as dst:
            shutil.copyfileobj(src, dst)
            digest = hashlib.sha256()
            with zipfile.ZipFile(dst, "w", zipfile.ZIP_DEFLATED, compresslevel=5) as archive:
                for path, name in resources(pack.resolve(), rust_notices):
                    data = path.read_bytes()
                    digest.update(name.encode() + b"\0" + hashlib.sha256(data).digest())
                    archive.writestr(name, data)
                archive.comment = ("ICE-Wing-" + digest.hexdigest()).encode()
        with zipfile.ZipFile(staged) as archive:
            bad = archive.testzip()
            if bad is not None:
                raise ValueError(f"Bad CRC: {bad}")
        os.chmod(staged, 0o755)
        staged.rename(output)
    print(output, output.stat().st_size, digest.hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("binary", "pack", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--rust-notices", type=Path)
    args = parser.parse_args()
    bundle(args.binary, args.pack, args.output, args.rust_notices)
