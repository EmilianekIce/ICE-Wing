#!/usr/bin/env python3
"""Kontrola geometrii mediów z lokalnego modu. Bez sieci i bez uruchamiania Lua.

python docs/scripts/audit-table-models.py pack --csv scratch/models.csv
Porównuje indeksowane narożniki trójkątów i UV. Nie bada normalnych,
materiałów, transformacji nakładanych przez renderer ani treści reguł.
"""
import argparse
import csv
import json
import re
import struct
from collections import Counter, defaultdict
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
OPTIONAL_BUOYS = {f"media/tokens/devices/SensorBuoy{color}.png" for color in ("Red", "Blue")}


def extra_models():
    renderer = (ROOT / "crates/icewing-app/src/table.rs").read_text(encoding="utf-8")
    keys = renderer.split("const SUPPLEMENTAL_SHIPS:", 1)[1].split(";", 1)[0]
    return {f"media/ships/{key}/model.glb" for key in re.findall(r'"([a-z0-9-]+)"', keys)}


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def bindings(pack, index, objects):
    """Które pliki OBJ składają się na jedną siatkę według danych paczki."""
    for key, path in index["files"].items():
        if path.endswith(".glb"):
            yield path, [key]
    ships = {s["xws"]: s["model"] for s in read(pack / "data/ships.json")}
    pilots = {s["xws"]: s for s in read(pack / "data/pilots.json")}

    def parts(model, i, mesh=None):
        state = model.get("states") or [{}]
        return [v for v in (mesh or model.get("mesh"), state[i].get("mesh")) if v]

    for xws, media in index["ships"].items():
        if xws not in ships:
            # Paczka z mediami Epic/Legacy przy katalogu kart Standard.
            if xws == "yt2400lightfreighter2023":
                extra = [ships["yt2400lightfreighter"]["mesh"]]
            else:
                extra = sorted(k for k in objects if k.startswith(f"assets/ships-v2/huge/{xws}/"))
            yield media["model"], extra
            continue
        for i, path in enumerate([media["model"], *media.get("states", [])]):
            yield path, parts(ships[xws], i)
    for xws, path in index["pilot_models"].items():
        p = pilots[xws]
        yield path, parts(ships[p["ship"]], 0, p["model"]["mesh"])


def obj_corners(path):
    """Zachowuje ujemne indeksy OBJ i podział wielokątów na trójkąty."""
    xyz, uv = [None], [b"\0" * 8]
    with path.open(encoding="utf-8-sig") as file:
        for line in file:
            row = line.split()
            if not row:
                continue
            if row[0] == "v":
                xyz.append(struct.pack("<3f", *map(float, row[1:4])))
            elif row[0] == "vt":
                v = float(row[2]) if len(row) >= 3 else 0
                v = struct.unpack("<f", struct.pack("<f", v))[0]
                uv.append(struct.pack("<2f", float(row[1]), 1 - v))
            elif row[0] == "f":
                face = []
                for spec in row[1:]:
                    pos, tex, *_ = (spec + "//").split("/")
                    face.append(xyz[int(pos)] + uv[int(tex or 0)])
                for i in range(2, len(face)):
                    yield face[0], face[i - 1], face[i]


def glb_corners(path):
    raw = path.read_bytes()
    magic, version, size, length, kind = struct.unpack_from("<4sIII4s", raw)
    if (magic, version, size, kind) != (b"glTF", 2, len(raw), b"JSON"):
        raise ValueError("nagłówek GLB")
    meta = json.loads(raw[20:20 + length])
    start = length + 28
    prim = meta["meshes"][0]["primitives"][0]

    def stream(i, fmt, typ):
        a = meta["accessors"][i]
        view = meta["bufferViews"][a["bufferView"]]
        offset = start + view.get("byteOffset", 0) + a.get("byteOffset", 0)
        stride = struct.calcsize(fmt)
        if a["componentType"] != typ or view.get("byteStride", stride) != stride:
            raise ValueError("format atrybutu")
        return list(struct.iter_unpack(fmt, raw[offset:offset + stride * a["count"]]))

    pos = stream(prim["attributes"]["POSITION"], "<12s", 5126)
    uv = stream(prim["attributes"]["TEXCOORD_0"], "<8s", 5126)
    vertices = [p + t for (p,), (t,) in zip(pos, uv, strict=True)]
    indices = stream(prim["indices"], "<I", 5125)
    it = (vertices[i] for i, in indices)
    return zip(it, it, it, strict=True)


def expected():
    for size in ("small", "medium", "large"):
        yield f"media/bases/{size}/base.glb"
        yield f"media/bases/{size}/id.glb"
        yield f"media/bases/pegs/{size}.glb"
    yield "media/bases/pegs/bwing.glb"
    device_src = ROOT / "crates/icewing-app/src/measure/devices.rs"
    yield from re.findall(r'"(media/[^"]+?\.(?:jpg|png|glb))"', device_src.read_text(encoding="utf-8"))
    yield "media/tokens/objective_new.glb"
    yield "media/tokens/objectiveTokenAMG.jpg"
    yield "media/obstacles/models/Buoy.glb"
    for file in ("SingleArcIndicator.glb", "DualArcIndicator.glb", "indicadorverm.png",
                 "indicadorverde.png", "indicadoramar.png"):
        yield f"media/tokens/arcindicators/{file}"
    for name in ("GlitterDice", "InfiniteDice"):
        yield f"media/dice/{name}.glb"
    src = ROOT / "crates/icewing-core/src/geometry/obstacle_data.rs"
    atlases = {"Core": "Core Astroids All.png", "TFA": "TFA Astroids All.png",
               "GasCloud": "GasCloudAll.jpg", "Debris": "Debrisfield All.png"}
    for model in re.findall(r'model: "([^"]+)"', src.read_text(encoding="utf-8")):
        if model.startswith("Pom"):
            yield f"media/obstacles/models/{model}.glb"
            yield f"media/obstacles/models/{model}.png"
        else:
            atlas = next(v for k, v in atlases.items() if model.startswith(k))
            yield f"media/obstacles/models/{model}-model.glb"
            yield f"media/obstacles/textures/{atlas}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pack", type=Path)
    parser.add_argument("--mod", type=Path, default=ROOT / "ref/TTS_X-Wing2.0")
    parser.add_argument("--csv", type=Path)
    opts = parser.parse_args()
    objects = {p.relative_to(opts.mod).as_posix() for p in (opts.mod / "assets").rglob("*")
               if p.suffix.lower() == ".obj"}
    files = {p.relative_to(opts.pack).as_posix() for p in (opts.pack / "media").rglob("*")
             if p.is_file()}
    models = {k for k in files if k.endswith(".glb")}
    sources = dict(bindings(opts.pack, read(opts.pack / "media/index.json"), objects))
    required = set(expected()) - OPTIONAL_BUOYS
    supplemental = (models - sources.keys()) & extra_models()
    problems = []
    for path in sorted((required - files) | ((models - supplemental) ^ sources.keys())):
        problems.append(f"plik lub indeks: {path}")
    used = defaultdict(list)
    results = {}
    for dst, keys in sorted(sources.items()):
        for key in keys:
            used[key].append(dst)
        try:
            missing = set(keys) - objects
            if missing:
                raise ValueError(f"poza lokalnym katalogiem OBJ: {sorted(missing)}")
            src = (t for key in keys for t in obj_corners(opts.mod / key))
            other = glb_corners(opts.pack / dst)
            for i, (a, b) in enumerate(zip(src, other, strict=True), 1):
                if a != b:
                    raise ValueError(f"trójkąt {i}")
            results[dst] = "OK"
        except (ValueError, KeyError, OSError, IndexError, struct.error) as error:
            results[dst] = str(error)
            problems.append(f"{dst}: {error}")
    if opts.csv:
        with opts.csv.open("w", encoding="utf-8-sig", newline="") as out:
            rows = csv.writer(out, delimiter=";")
            rows.writerow(["Źródło OBJ", "Pliki GLB", "Pozycje trójkątów i UV"])
            for src in sorted(objects | used.keys()):
                paths = used.get(src, [])
                status = sorted({results[p] for p in paths})
                rows.writerow([src, " | ".join(paths), " | ".join(status) or "poza paczką"])
    print(f"OBJ: {len(objects)}, w paczce: {len(objects & used.keys())}, "
          f"poza paczką: {len(objects - used.keys())}")
    print("GLB:", len(models), dict(Counter(k.split('/')[1] for k in sorted(models))))
    print(f"Zgodna geometria i UV: {sum(v == 'OK' for v in results.values())}/{len(sources)}")
    print(f"Modele i tekstury stołu: {len(required & files)}/{len(required)}")
    print("Opcjonalne tekstury boi", sorted(files & OPTIONAL_BUOYS))
    print("Modele dodatkowe spoza źródeł OBJ", sorted(supplemental))
    for problem in problems:
        print(problem)
    return int(bool(problems))


if __name__ == "__main__":
    raise SystemExit(main())
