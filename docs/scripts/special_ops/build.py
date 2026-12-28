"""Build the Special Operatives miniatures. Millimetres, Y up, nose along -Z.

python docs/scripts/special_ops/build.py --out scratch/ops/pack --preview
Requires numpy, pillow, mapbox-earcut and (only for --preview) moderngl.
"""
import argparse
from importlib import import_module
import json
from pathlib import Path
import struct
import sys

import mapbox_earcut as earcut
import numpy as np
from PIL import Image, ImageColor, ImageDraw

sys.dont_write_bytecode = True
SCALE = 17.2945
MODELS = {
    "heavy": ("racers_b", "firstordertierbheavy"),
    "sheathipede": ("shuttles", "sheathipedeiclassshuttle"),
    "omicron": ("shuttles", "omicronclassattackshuttle"),
    "blue": ("racers_a", "resistanceracer/blue"),
    "black": ("racers_a", "resistanceracer/black"),
    "red": ("racers_a", "resistanceracer/red"),
    "yellow": ("racers_b", "resistanceracer/yellow"),
    "green": ("racers_b", "resistanceracer/green"),
}


def unit(v):
    return v / np.maximum(1e-12, np.linalg.norm(v, axis=-1, keepdims=True))


def rotation(angles):
    x, y, z = np.deg2rad(angles)
    a, b, c = np.cos([x, y, z])
    u, v, w = np.sin([x, y, z])
    return np.array([[c, -w, 0], [w, c, 0], [0, 0, 1]]) @ np.array(
        [[b, 0, v], [0, 1, 0], [-v, 0, b]]
    ) @ np.array([[1, 0, 0], [0, a, -u], [0, u, a]])


def triangulate(points):
    normal = np.cross(points, np.roll(points, -1, axis=0)).sum(axis=0)
    axis = np.argmax(abs(normal))
    plane = np.delete(points, axis, axis=1)
    ix = earcut.triangulate_float64(plane, np.array([len(points)], dtype=np.uint32))
    faces = points[ix.reshape(-1, 3)]
    # Earcut always chooses its own winding in projected coordinates.
    return faces[:, ::-1] if normal[axis] * (-1 if axis == 1 else 1) < 0 else faces


def rgb(color):
    return ImageColor.getrgb(color)[:3] if isinstance(color, str) else tuple(color)


class Mesh:
    def __init__(self):
        self.parts, self.colors, self.engines, self.guns, self.aft = [], [], [], [], []
        self.turret = None

    def begin_turret(self, pivot):
        self.turret = dict(start=len(self.colors), pivot=list(map(float, pivot)))

    def end_turret(self):
        self.turret['end'] = len(self.colors)

    def add(self, faces, color):
        if len(faces):
            self.parts.append(np.asarray(faces, dtype=float))
            self.colors.extend([rgb(color)] * len(faces))

    def tri(self, a, b, c, color):
        self.add([[a, b, c]], color)

    def panel(self, points, color):
        faces = triangulate(np.asarray(points, dtype=float))
        self.add(faces, color)
        self.add(faces[:, ::-1], color)

    def loft(self, rings, color):
        rings = np.asarray(rings, dtype=float)
        # One consistent winding, including concave perimeters and mirrored wings.
        perimeter = np.cross(rings, np.roll(rings, -1, axis=1)).sum(axis=(0, 1))
        if perimeter @ (rings[-1] - rings[0]).mean(axis=0) < 0:
            rings = rings[:, ::-1]
        a = rings[:-1].reshape(-1, 3)
        b = np.roll(rings[:-1], -1, axis=1).reshape(-1, 3)
        c = np.roll(rings[1:], -1, axis=1).reshape(-1, 3)
        d = rings[1:].reshape(-1, 3)
        self.add(np.stack((a, b, c), axis=1), color)
        self.add(np.stack((a, c, d), axis=1), color)
        self.add(triangulate(rings[0])[:, ::-1], color)
        self.add(triangulate(rings[-1]), color)

    def plate(self, points, offset, color):
        points = np.asarray(points, dtype=float)
        self.loft([points, points + offset], color)

    def box(self, center, size, color, rot=(0, 0, 0)):
        side = np.array([[-1,-1,-1], [1,-1,-1], [1,1,-1], [-1,1,-1]]) * size / 2
        r = rotation(rot)
        self.plate(side @ r.T + center, r[:, 2] * size[2], color)

    def tube(self, a, b, r, color, r2=None, n=12):
        axis = unit(np.subtract(b, a))
        x = unit(np.cross(axis, np.eye(3)[np.argmin(abs(axis))]))
        y = np.cross(axis, x)
        t = np.arange(n)[:, None] * (np.pi * 2 / n)
        circle = x * np.cos(t) + y * np.sin(t)
        self.loft([a + circle * r, b + circle * (r if r2 is None else r2)], color)

    def ball(self, center, radii, color, n=16, rot=(0, 0, 0)):
        t = np.arange(n) * (np.pi * 2 / n)
        phi = np.linspace(-np.pi/2, np.pi/2, max(4, n//2) + 1)[:, None]
        rings = np.stack([np.cos(phi)*np.cos(t), np.cos(phi)*np.sin(t),
                          np.sin(phi)*np.ones_like(t)], axis=-1)
        self.loft((rings * radii) @ rotation(rot).T + center, color)

    def engine(self, pos, radius, color):
        self.engines.append(dict(position=list(map(float, pos)), radius=float(radius), rgb=rgb(color)))

    def gun(self, pos):
        self.guns.append(list(map(float, pos)))

    def rear_gun(self, pos):
        self.aft.append(list(map(float, pos)))

    def geometry(self):
        faces = np.concatenate(self.parts)
        normals = np.cross(faces[:,1]-faces[:,0], faces[:,2]-faces[:,0])
        ok = np.linalg.norm(normals, axis=1) > 1e-7
        assert np.isfinite(faces).all() and ok.any()
        if self.turret:
            for k in ('start', 'end'):
                self.turret[k] = int(ok[:self.turret[k]].sum())
        return faces[ok], unit(normals[ok]), np.asarray(self.colors, dtype=np.uint8)[ok]


def enamel(faces, normals, colors):
    """Project the paint in model space, so adjacent coplanar plates share wear."""
    palette, indices = np.unique(colors, axis=0, return_inverse=True)
    count = int(np.ceil(np.sqrt(len(palette))))
    size = 1024 if count <= 6 else 2048
    cell = size // count
    texture = np.zeros((size, size, 3), dtype=np.uint8)
    rng = np.random.default_rng(20261228)
    for i, tint in enumerate(palette):
        col, row = i % count, i // count
        y, x = np.indices((cell, cell))
        # Uneven panel joints, fasteners, thin edge highlights and chipped paint.
        px, py = max(11, cell//9), max(17, cell//6)
        dx = (x + (y//py % 3)*px//3) % px
        dy = y % py
        value = rng.uniform(.955, 1.048, (cell//py+1, cell//px+2))[y//py, (x + (y//py % 3)*px//3)//px]
        value[(dx == 0) | (dy == 0)] *= .78
        value[(dx == 1) | (dy == 1)] *= 1.075
        value[((dx == 3) | (dx == px-3)) & (dy == 3)] *= .61
        grain = rng.normal(0, 3.2, (cell, cell))
        wear = (rng.random((cell,cell)) < .07) & ((dx <= 2) | (dy <= 2))
        paint = tint * value[:,:,None] + (grain + 26 * wear)[:,:,None]
        texture[row*cell:(row+1)*cell, col*cell:(col+1)*cell] = np.clip(paint, 0, 255)
    local = faces - (faces.max((0,1))+faces.min((0,1))) / 2
    local /= np.ptp(faces, axis=(0,1)).max()
    # Discard the least informative coordinate of each triangle.
    axes = np.array([[2,1], [0,2], [0,1]])[abs(normals).argmax(axis=1)]
    planar = np.take_along_axis(local, axes[:,None,:], axis=2)
    tile = np.column_stack((indices % count, indices // count))
    uv = ((tile[:,None,:] + .5) * cell + planar * (cell-16)) / size
    return texture, uv


def glb(path, faces, normals, uv, turret):
    vertices = np.concatenate([faces/SCALE, np.broadcast_to(normals[:,None,:], faces.shape), uv], axis=2)
    if turret:
        # Keep the moving section in a separate vertex range within the same primitive.
        joint = np.zeros((*vertices.shape[:2],1))
        joint[turret.pop('start'):turret.pop('end')] = 1
        vertices = np.concatenate([joint, vertices], axis=2)
    vertices, ix = np.unique(vertices.reshape(-1,vertices.shape[2]).astype('<f4'), axis=0, return_inverse=True)
    if turret:
        turret['first'] = int(np.count_nonzero(vertices[:,0] == 0))
        vertices = vertices[:,1:]
        print('turret', turret, 'end', len(vertices))
    attrs = [vertices[:,:3], vertices[:,3:6], vertices[:,6:], ix.reshape(-1).astype('<u4')]
    views, accessors, data = [], [], b''
    for i, (a, kind) in enumerate(zip(attrs, ['VEC3','VEC3','VEC2','SCALAR'])):
        views.append(dict(buffer=0, byteLength=a.nbytes, byteOffset=len(data), target=34963 if i==3 else 34962))
        accessors.append(dict(bufferView=i, componentType=5125 if i==3 else 5126, count=len(a), type=kind))
        data += a.tobytes()
    accessors[0].update(min=attrs[0].min(axis=0).tolist(), max=attrs[0].max(axis=0).tolist())
    doc = dict(asset=dict(version='2.0', generator='ICE-Wing Special Operatives'),
               scene=0, scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)],
               meshes=[dict(primitives=[dict(attributes=dict(POSITION=0, NORMAL=1, TEXCOORD_0=2),
                                              material=0, indices=3)])],
               images=[dict(uri='texture.png')], textures=[dict(source=0)],
               materials=[dict(pbrMetallicRoughness=dict(baseColorTexture=dict(index=0),
                                                        metallicFactor=.16, roughnessFactor=.55))],
               accessors=accessors, bufferViews=views, buffers=[dict(byteLength=len(data))])
    meta = json.dumps(doc, separators=(',',':')).encode()
    meta += b' '*(-len(meta)%4)
    path.write_bytes(struct.pack('<4sIIII', b'glTF', 2, 28+len(meta)+len(data), len(meta), 0x4e4f534a)
                     + meta + struct.pack('<I4s', len(data), b'BIN\0') + data)
    return len(vertices)


def silhouette(path, faces):
    xy = faces[:,:,[0,2]]
    xy = (xy - (xy.max((0,1))+xy.min((0,1)))/2) * (960/np.ptp(xy, axis=(0,1)).max()) + 512
    mask = Image.new("L", (1024, 1024))
    draw = ImageDraw.Draw(mask)
    for tri in xy:
        draw.polygon(tri.ravel().tolist(), fill=255)
    icon = Image.new('RGBA', (256,256), 'white')
    icon.putalpha(mask.resize(icon.size, Image.Resampling.LANCZOS))
    icon.save(path)


def build(out, name, preview):
    module, folder = MODELS[name]
    dest = out / "media/ships" / folder
    dest.mkdir(parents=True, exist_ok=True)
    mesh = Mesh()
    getattr(import_module(module), name)(mesh)
    faces, normals, colors = mesh.geometry()
    texture, uv = enamel(faces, normals, colors)
    Image.fromarray(texture).save(dest/'texture.png')
    vertex_count = glb(dest/'model.glb', faces, normals, uv, mesh.turret)
    silhouette(dest/'icon.png', faces)
    if name == 'blue':
        silhouette(dest.parent/'icon.png', faces)
    mounts = dict(vertices=vertex_count, engines=mesh.engines, guns=mesh.guns, aft=mesh.aft)
    if mesh.turret:
        mounts['turret'] = mesh.turret
    (dest/'mounts.json').write_text(json.dumps(mounts, indent=2, allow_nan=False)+'\n', encoding='utf8')
    print(name, len(faces), 'triangles, bounds (mm)', faces.min((0,1)).round(2), faces.max((0,1)).round(2),
          len(mesh.engines), 'engines', len(mesh.guns), 'guns')
    if preview:
        from preview import render
        render(out/(name+'.png'), faces, normals, texture, uv)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', required=True, type=Path)
    parser.add_argument('--only', nargs='+', choices=MODELS, default=list(MODELS))
    parser.add_argument('--preview', action='store_true')
    args = parser.parse_args()
    for model in args.only:
        build(args.out, model, args.preview)
