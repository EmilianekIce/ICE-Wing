"""Rebuild the ICE-Wing obstacle table from a read-only local TTS checkout.

Run from the repo root with Python 3.10+ and Shapely 2.2.0. No TTS script is
executed. The generated Rust table is part of the rules, like the movement LUTs.
"""

import argparse
import json
import re
from pathlib import Path

from shapely import MultiPoint, Polygon, constrained_delaunay_triangles, unary_union


def models(save):
    """Find the regular table pieces, ignoring bags and alternate textures."""
    found = {}

    def visit(node):
        if isinstance(node, dict):
            mesh = node.get("CustomMesh", {})
            path = mesh.get("ColliderURL", "")
            if path.endswith("-col.obj") and "Pride" not in mesh.get("DiffuseURL", ""):
                stem = path.split("/")[-1].removesuffix("-col.obj")
                scale = node["Transform"]
                if scale["scaleX"] != scale["scaleZ"]:
                    raise ValueError(f"{stem}: nonuniform scale")
                # The same token also occurs as a slightly smaller decorative
                # copy in this save. Use the full-size copy for all six clouds.
                name = node["Nickname"]
                found[name] = max(found.get(name, (0, "")), (scale["scaleX"], stem))
            for value in node.values():
                visit(value)
        elif isinstance(node, list):
            for value in node:
                visit(value)

    visit(json.loads(save.read_text(encoding="utf-8-sig")))
    return found


def contour(file, um_per_unit):
    """Project collider faces to the table. Preserve concavities between parts."""
    vertices = []
    faces = []
    for line in file.read_text().splitlines():
        if line.startswith("v "):
            _, x, _, z = line.split()
            vertices.append((float(x) * um_per_unit, -float(z) * um_per_unit))
        elif line.startswith("f "):
            indices = [int(corner.split("/")[0]) - 1 for corner in line.split()[1:]]
            face = MultiPoint([vertices[i] for i in indices]).convex_hull
            if face.area:
                faces.append(face)

    # Close hairline gaps in the OBJ seams before simplifying to 0.05 mm.
    raw = unary_union(faces)
    closed = raw.buffer(15, join_style="mitre").buffer(-15, join_style="mitre")
    if not isinstance(closed, Polygon):
        raise ValueError(f"{file}: disconnected contour")
    boundary = Polygon(closed.exterior).simplify(50)
    points = [(round(x), round(y)) for x, y in boundary.exterior.coords[:-1]]
    if not boundary.exterior.is_ccw:
        points.reverse()
    start = points.index(min(points))
    points = points[start:] + points[:start]
    shape = Polygon(points)
    if not shape.is_valid or len(set(points)) != len(points) or len(points) > 256:
        raise ValueError(f"{file}: invalid contour")
    if raw.symmetric_difference(shape).area > 0.005 * raw.area:
        raise ValueError(f"{file}: lost over 0.5% of the projected area")
    return points


def decompose(points):
    """Start with an exact triangulation, merging only adjacent convex pieces."""
    shape = Polygon(points)
    triangles = constrained_delaunay_triangles(shape)
    index = {p: i for i, p in enumerate(points)}

    def indices(poly):
        ring = list(poly.exterior.coords[:-1])
        if not poly.exterior.is_ccw:
            ring.reverse()
        ids = [index[p] for p in ring]
        start = ids.index(min(ids))
        return ids[start:] + ids[:start]

    pieces = sorted(triangles.geoms, key=indices)
    for i, piece in enumerate(pieces):
        j = i + 1
        while j < len(pieces):
            other = pieces[j]
            merged = piece.union(other)
            if isinstance(merged, Polygon) and merged.area == merged.convex_hull.area:
                pieces[i] = piece = merged
                pieces.pop(j)
                j = i + 1
            else:
                j += 1
    if sum(p.area for p in pieces) != shape.area or not unary_union(pieces).equals(shape):
        raise ValueError("invalid convex decomposition")
    return sorted(map(indices, pieces))


def generate(src):
    lua = src / "TTS_xwing/src"
    dim = (lua / "Dim.lua").read_text(encoding="utf8")
    ratio = float(re.search(r"^Dim\.mm_igu_ratio = ([\d.]+)", dim, re.M)[1])
    source = (lua / "Game/Component/Spawner/DataPad.lua").read_text(encoding="utf8")
    table = source.split("obstacleNames = {", 1)[1].split("}", 1)[0]
    names = dict(re.findall(r'(\w+)\s*=\s*"([^"]+)"', table))
    meshes = models(src / "older_versions/Beta.json")
    groups = [
        ("coreasteroid", 0, 6, "Asteroid"),
        ("core2asteroid", 0, 6, "Asteroid"),
        ("yt2400debris", 0, 3, "Debris"),
        ("vt49decimatordebris", 0, 3, "Debris"),
        ("gascloud", 1, 6, "Gas"),
        ("pomasteroid", 1, 3, "Asteroid"),
        ("pomdebris", 1, 3, "Debris"),
    ]
    for prefix, first, count, kind in groups:
        for i in range(first, first + count):
            xws = f"{prefix}{i}"
            scale, model = meshes[names[xws]]
            um = round(1000 * scale / ratio)
            points = contour(src / f"assets/models/obstacles/{model}-col.obj", um)
            yield xws, kind, model, um, points, decompose(points)


def rust(tokens):
    yield "// Generated by crates/icewing-pack/tools/obstacles.py. Units: µm."
    yield "#[rustfmt::skip]"
    yield "pub static CATALOG: &[ObstacleDef] = &["
    for xws, kind, model, um, points, parts in tokens:
        yield "    ObstacleDef {"
        yield f'        xws: "{xws}", kind: ObstacleKind::{kind},'
        yield f'        model: "{model}", um_per_unit: {um},'
        yield "        vertices: &["
        for start in range(0, len(points), 5):
            yield "            " + ", ".join(map(str, points[start:start+5])) + ","
        yield "        ],"
        yield "        parts: &["
        for piece in parts:
            yield f"            &{piece},"
        yield "        ],"
        yield "    },"
    yield "];"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=Path("ref/TTS_X-Wing2.0"))
    parser.add_argument("--rust", type=Path, default=Path("crates/icewing-core/src/geometry/obstacle_data.rs"))
    parser.add_argument("--json", type=Path, help="optional pack/data/obstacles.json export")
    parser.add_argument("--check", action="store_true", help="compare instead of writing the Rust table")
    args = parser.parse_args()
    tokens = list(generate(args.source))
    result = "\n".join(rust(tokens)) + "\n"
    if args.check:
        if args.rust.read_text(encoding="utf8") != result:
            raise SystemExit(f"{args.rust} is out of date")
    else:
        args.rust.write_text(result, encoding="utf8", newline="\n")
    if args.json:
        data = {
            xws: dict(kind=kind, model=model, mm_per_unit=um / 1000,
                      outline_mm=[[x / 1000, y / 1000] for x, y in points], parts=parts)
            for xws, kind, model, um, points, parts in tokens
        }
        args.json.write_text(json.dumps(data, sort_keys=True) + "\n", encoding="utf8", newline="\n")
    print(f"{len(tokens)} obstacles, {sum(len(t[-1]) for t in tokens)} convex parts")


if __name__ == "__main__":
    main()
