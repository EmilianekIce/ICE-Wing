"""Special Ops shuttles, in flight. All dimensions in table millimetres.

The local z axis runs from nose to stern. Cross sections below are sampled
along that axis, with separate physical skins for the removable armour.
"""

import numpy as np


VOID = "#141923"
IRON = "#343d4c"
STEEL = "#626e7b"
RIM = "#a9b5b9"
LIGHT = "#e9efd9"
BRASS = "#c79558"
RED = "#bf4436"
BLUE = "#51c4ff"
GLASS = "#192f45"
OCT = [(-.68, 1), (.68, 1), (1, .52), (1, -.52),
       (.68, -1), (-.68, -1), (-1, -.52), (-1, .52)]


def _skin(m, stations, colors, section=OCT, x=0, gap=.14):
    """Each station is (z, centre height, half width, half height)."""
    def rings(scale):
        return np.array([[(x + u * width * scale, y + v * height * scale, z)
                          for u, v in section]
                         for z, y, width, height in stations])

    outer = rings(1)
    if isinstance(colors, str):
        m.loft(outer, colors)
        return
    # Thinner dark core visible between slightly separated bands.
    inner = rings(.963)
    inner[0, :, 2] += gap
    inner[-1, :, 2] -= gap
    m.loft(inner, VOID)
    for a, b, color in zip(outer[:-1], outer[1:], colors, strict=True):
        offset = (b-a) * (.5 * gap / (b[0, 2] - a[0, 2]))
        m.loft([a + offset, b - offset], color)


def _fin(m, outline, x, depth, color):
    """Extrude a side elevation in (z, height) pairs."""
    m.plate([(x, y, z) for z, y in outline], (depth, 0, 0), color)


def _vent(m, x, y, z, width, length, count, color=STEEL):
    m.box((x, y, z), (width, .18, length), VOID)
    step = length / count
    for i in range(count):
        m.box((x, y + .14, z - length/2 + step * (i + .5)),
              (.9 * width, .22, step * .49), color, (-18, 0, 0))


def _gun(m, x, y, z, length, r):
    """Concentric muzzle, sleeve, cooling ring and barrel."""
    def piece(a, b, radius, color):
        m.tube((x, y, z - a*length), (x, y, z - b*length), r*radius, color, n=8)
    piece(0, .51, 1.65, IRON)
    piece(.12, .43, 1.72, STEEL)
    piece(.37, .98, 1, VOID)
    piece(.69, .77, 1.25, RIM)
    piece(.86, 1, 1.19, STEEL)
    piece(.98, 1.02, .76, VOID)
    m.gun((x, y, z - length*1.02))


def _exhaust(m, x, y, z, width, height, light, hot):
    """Rounded, nested exit vanes with the thrust source at the bright core."""
    for start, end, a, b, color in [
        (-3, -.65, 1.65, 1.43, IRON), (-1.28, -.9, 1.58, 1.58, STEEL),
        (-.75, -.39, 1.4, 1.34, RIM), (-.48, -.22, 1.2, 1.18, VOID),
        (-.3, -.06, 1.09, 1.02, light), (-.1, 0, .83, .77, hot)
    ]:
        _skin(m, [(z+start, y, width*a, height*a), (z+end, y, width*b, height*b)],
              color, x=x)
    m.engine((x, y, z), (width*height)**.5, light)


# Omicron. The black inset areas and clipped forward tips are shared by
# the fixed vertical foil and the two articulated foils in the down position.
GRAPHITE = "#202533"
CELL = "#191d29"
STRUT = "#454f5e"
HULL = "#727c86"
PALE = "#929ba3"
CANOPY = "#8a2734"


def _wing(m, side):
    # Planform in horizontal coordinates. Long spars and the inner brace
    # segment the recessed black field, following the sweep of the wing.
    def pt(x, z, lift=0):
        return (side*x, .75 - .445*(x-13) + lift, z)

    def foil(points, low, high, color):
        m.plate([pt(x, z, low) for x, z in points], (0, high-low, 0), color)

    outline = [(12, -.3), (40.8, -1.7), (54.5, -12.8), (55, -10.6),
               (45.3, 11.6), (22, 20.7), (13.5, 28.5), (12, 28.5)]
    foil(outline, -.54, .54, HULL)
    foil([(12.07, -.46), (40.73, -1.86), (54.56, -13.1), (53.5, -10.8),
          (41.3, -.6), (12, .85)], -.72, .72, PALE)
    foil([(11.94, 26.4), (13, 26.4), (14.3, .7), (11.94, .8)], -.8, .8, STEEL)
    fields = [
        ([(14.1, 5.3), (25.5, 17.8), (21.5, 19.3), (14.3, 25.8)], GRAPHITE),
        ([(14.4, 1), (27, .39), (32.3, 15.1), (26.8, 17.4), (14.4, 3.8)], CELL),
        ([(27.3, .35), (41.2, -.32), (52.7, -9.4), (44.1, 10.3), (32.6, 15)], GRAPHITE),
    ]
    for face in [-1, 1]:
        for field, color in fields:
            foil(field, .51*face, .64*face, color)
        foil([(14.1, 4), (26.4, 17.6), (25.8, 17.7), (14.1, 4.8)],
             .52*face, .77*face, RIM)
        # Ribbed, smoked panels. Vary rib length where the outer tip narrows.
        for x, z1, z2 in [(16, 1.1, 5.1), (18, 1, 7.35), (20, 1, 9.5),
                          (22, .9, 11.8), (24, .8, 14), (26, .7, 16.3),
                          (28, .6, 16.6), (30, .5, 15.8), (32, .35, 15),
                          (34, .25, 14.2), (36, .12, 13.35), (38, 0, 12.6),
                          (40, -.05, 11.7), (42, -.7, 10.9), (44, -2.35, 10),
                          (46, -3.9, 5.7), (48, -5.5, 1.1), (50, -7, -3.6)]:
            foil([(x, z1), (x+.09, z1), (x+.09, z2), (x, z2)],
                 .62*face, .68*face, "#303542")
    # Twin barrel pods at both wingtips. The fifth light cannon is on the fin.
    for x, z in [(53.9, -11.7), (54.66, -11.18)]:
        px, py, pz = pt(x, z)
        _gun(m, px, py, pz + 1.45, 4.25, .21)
    foil([(42.7, -.75), (43, -1), (43.8, -1.65), (43.1, .22)], .48, .77, RED)


def _vertical_wing(m):
    _skin(m, [(-3, 7.8, .3, .4), (3, 8.6, 1.06, 1.9),
              (23, 8.2, 1.06, 2.4), (26.6, 7.2, .75, .9)], STRUT)
    shape = [(-13, 29), (-9.8, 29), (18, 16.9), (24.3, 12.8), (25.5, 9.6),
             (-8, 9.6), (-3.5, 12), (-7.5, 23.2)]
    _fin(m, shape, -.54, 1.08, PALE)
    for s in [-1, 1]:
        _fin(m, [(-10.8, 28.3), (-7.9, 27.1), (-1.6, 10.75), (-5, 10.6),
                 (-2.6, 12), (-6.8, 23.5)], s*.52, s*.12, GRAPHITE)
        _fin(m, [(-6.8, 26.6), (16.9, 16.3), (21.8, 13.2), (21.6, 12.8),
                 (9, 12.8), (8.5, 12.1), (-1.8, 12.1)], s*.52, s*.12, CELL)
        for i in range(9):
            z = -4.7 + 2.55*i
            _fin(m, [(z, 25.5 - (z+4.7)*.435), (z+.12, 25.4 - (z+4.7)*.435),
                     (z+3.4, 13), (z+3.28, 13)], s*.62, s*.06, STRUT)
        for i in range(5):
            _fin(m, [(10+i*2, 10), (10.4+i*2, 10), (11.4+i*2, 11.4), (11+i*2, 11.4)],
                 s*.53, s*.09, STEEL)
    _gun(m, 0, 28.67, -10.3, 5.8, .27)


def omicron(m):
    """Marauder, extended wings, five tip guns and a rear observation blister."""
    # Long chined prow leading up to a low, red segmented windscreen.
    bow = [(-.46, 1), (.46, 1), (.95, .53), (1, -.19), (.8, -.75),
           (.47, -1), (-.47, -1), (-.8, -.75), (-1, -.19), (-.95, .53)]
    _skin(m, [(-43, -.2, .74, .53), (-41, -.15, 1.64, .98),
              (-34, -.02, 3.6, 2.2), (-28, .06, 4.93, 3.42),
              (-21, .16, 6.21, 4.66), (-14, .2, 7, 5.66),
              (-7, .32, 7.21, 6.12), (-2, .34, 7.14, 6.45), (3, .5, 6.32, 6)],
          [STEEL, PALE, HULL, PALE, HULL, STEEL, HULL, IRON], bow, gap=.18)
    _skin(m, [(-27.9, 3.1, 2.3, .39), (-20, 4.48, 4.23, 1.49),
              (-14, 5.1, 4.34, 1.98), (-10.9, 5.29, 3.48, 1.65)],
          STRUT, [(-.6, 1), (.6, 1), (1, -.16), (.99, -1), (-.99, -1), (-1, -.16)])
    for side in (-1, 1):
        def pane(points, color):
            m.plate([(side*x, y-.08, z) for x, y, z in points], (0, .22, 0), color)
        pane([(.23, 4.17, -24.85), (1.72, 4.17, -24.85), (2.38, 5.95, -20.1),
              (.23, 5.95, -20.1)], CANOPY)
        pane([(.23, 6.02, -19.75), (2.4, 6.02, -19.75), (2.45, 6.97, -14.6),
              (.23, 6.97, -14.6)], "#612231")
        pane([(.29, 4.23, -24.8), (1.64, 4.23, -24.8), (1.78, 4.52, -24.1),
              (.29, 4.52, -24.1)], RED)
        for z1, z2, y1, y2, x1, x2 in [(-23.6, -20.1, 4.69, 5.94, 1.99, 2.52),
                                        (-19.7, -14.8, 6.02, 6.94, 2.53, 2.61)]:
            pane([(x1, y1, z1), (x2, y2, z2), (x2+1.56, y2-1.6, z2),
                  (x1+1.04, y1-1.04, z1)], CANOPY)
        # Side access recesses, landing lights and the sloped coaming.
        m.tube((side*3.4, .14, -34), (side*5.73, .3, -23.6), .28, STRUT, n=6)
        m.tube((side*4.4, .15, -29.8), (side*5.1, .23, -26.6), .3, VOID, n=6)
        m.tube((side*.55, 1, -40), (side*1.08, 3.57, -27.6), .11, RIM, n=5)
        m.tube((side*2.7, 5.13, -22.5), (side*3.67, 5.96, -14.42), .085, RED, n=6)
        m.tube((side*1.41, 3.48, -28), (side*2.61, 4.93, -20.53), .13, STEEL, n=6)
        m.tube((side*4.76, 1.4, -27.37), (side*5.7, 1.93, -22.02), .13, STEEL, n=6)
        m.tube((side*5.13, .14, -26.15), (side*5.37, .16, -25.22), .32, PALE, n=8)
        _vent(m, side*1.5, 6.67, -5.7, 1.93, 4.6, 5)
        m.box((side*6.96, .67, -10), (.56, .39, 2.5), IRON)
        m.box((side*7.26, .67, -10.7), (.1, .28, .75), RED)

    # Aft pressure hull, rear armoured bubble and paired rear-facing barrels.
    _skin(m, [(-3, .33, 6.3, 5.44), (.6, .59, 8.58, 7.25), (7, .65, 9, 7.37),
              (16, .64, 9.24, 7.46), (24, .58, 8.56, 7.41), (29, .41, 5, 6.4),
              (31.7, .55, 4.15, 5.41)], [IRON, HULL, STEEL, HULL, STRUT, STEEL])
    _skin(m, [(-1.78, .49, 7.49, 6.59), (-.34, .55, 8.26, 7.12)],
          STEEL)
    _skin(m, [(27.3, 2.3, 4.35, 4.02), (32.2, 2, 4.12, 4.12),
              (35.7, 1.5, 3.05, 3.22), (36.7, 1.53, 1.75, 2.38)],
          [STRUT, CANOPY, VOID])
    m.box((0, -5.98, 13), (6.2, 1.6, 26), IRON)
    m.box((0, -6.91, 13), (4.4, .62, 18), STEEL)
    _vertical_wing(m)
    for side in [-1, 1]:
        x = side*7.3
        _wing(m, side)
        m.tube((side*1.32, .6, 35.1), (side*1.32, .6, 41.8), .41, IRON, n=8)
        m.tube((side*1.32, .6, 40.3), (side*1.32, .6, 42), .56, STEEL, n=8)
        m.rear_gun((side*1.32, .6, 42))
        m.tube((side*2.72, 6.15, 32.24), (side*2, 4.74, 35.76), .16, STRUT, n=6)
        m.tube((side*4.11, 3.9, 32.26), (side*3.06, 3.08, 35.84), .15, STRUT, n=6)
        m.tube((side*4.1, 1.08, 32.33), (side*3.1, 1, 35.76), .17, IRON, n=6)
        # Inner wing bearing, main laser and engine shroud.
        m.tube((side*8.6, .4, 10), (side*13.8, .4, 10), 4.56, STRUT, n=10)
        m.tube((side*11.7, .24, -2.9), (side*11.7, .24, 28), 2.44, IRON)
        for z in [-2, 1.8, 7.1, 12.4, 17.7, 23.2]:
            m.tube((side*11.7, .24, z), (side*11.7, .24, z+2.9), 2.84, HULL)
        for z in [4.94, 10.37, 15.58, 20.86]:
            m.tube((side*11.7, .24, z), (side*11.7, .24, z+.47), 2.56, RIM)
        m.tube((side*11.7, .24, -2.96), (side*11.7, .24, -2.16), 2.48, STRUT)
        _gun(m, side*11.7, .24, -1.4, 10.25, .87)
        m.plate([(side*q, 1.82, z) for q, z in
                 [(7.01, -5.35), (12.52, -4.11), (13.55, -1.17),
                  (11.26, 1.64), (7.41, 1.12)]], (0, 1.11, 0), HULL)
        m.tube((side*7.23, 2.97, -3.2), (side*12.98, 2.97, -2.31), .154, STRUT, n=6)
        m.tube((side*11.73, -1.54, -2.8), (side*11.73, -.61, -9.69), .345, STEEL, n=8)
        m.tube((side*10.56, 1.37, -2.9), (side*10.56, 1.37, -3.32), .47, LIGHT, n=8)
        _skin(m, [(3, 0, 2.12, 3.69), (11, 0, 3.85, 5.41),
                  (20, 0, 4.12, 5.74), (25, 0, 4, 5.35), (29.9, 0, 3.8, 3.95)],
              [STEEL, HULL, PALE, STRUT], x=x)
        _exhaust(m, x, 0, 32, 2.38, 1.65, BLUE, "#bdeeff")
        _vent(m, side*3.65, 8.1, 18.9, 3.9, 8.75, 8)
        m.box((side*3.65, 8.14, 8.6), (3.79, .29, 7.85), PALE)
        m.box((side*3.65, 8.32, 5.7), (2.55, .14, .44), STRUT)
        m.box((side*2.83, 8.32, 6.48), (.93, .12, .29), RED)
        m.box((side*3.64, 8.36, 11.85), (3.3, .21, .29), STEEL)
        m.box((side*3.64, 7.84, 25.25), (3.59, .49, 1.04), STRUT)
        m.box((side*3.64, 8.12, 25.25), (1.69, .18, .38), BRASS)
        m.ball((side*7.7, -2, -.5), (.7, .65, .43), LIGHT, n=8)
        # Exposed conduits on top of each sponson.
        for u, color in [(8.23, STEEL), (8.91, PALE), (9.56, STRUT)]:
            m.tube((side*u, 5.51, 10.9), (side*u, 5.51, 21.3), .27, color, n=6)
        for z in (12.7, 18.3):
            m.box((side*8.94, 5.56, z), (2.43, .78, .65), STRUT)

    # Salvos start at the heavy cannons, alternate port/starboard at each
    # wingtip station, and finish with the single gun on the dorsal foil.
    m.guns.sort(key=lambda gun: (gun[0] == 0, abs(gun[0]), gun[0]))


# Neimoidian shuttle. The broad horizontal rim, tall aft rudder and aerials
# distinguish it from the Rebel transport. Ivory and cobalt diplomatic livery.
IVORY = "#d4cbb1"
CHALK = "#ece3cb"
SAND = "#b9ad91"
TAUPE = "#968774"
DARK = "#60594c"
BRONZE = "#876446"
COBALT = "#2c599d"


def _rudder(m):
    # Rounded corners at the crown. Each cross-section tapers twice:
    # across the leading edge and towards the top.
    def profile(y, a, b, w):
        return [(x*w, y, z) for x, z in [
            (-.45, a), (.45, a), (1, a+.78), (1, b-.78), (.58, b),
            (-.58, b), (-1, b-.78), (-1, a+.78)]]

    m.loft([profile(1, .2, 18.4, 3.9), profile(5.2, .4, 17.4, 3.14),
            profile(23.1, 1, 10.3, 1.07), profile(24.4, 1.06, 9.5, .9),
            profile(25.15, 1.3, 8.29, .72)], IVORY)
    m.loft([profile(24.88, 1.15, 8.8, .83),
            profile(25.24, 1.37, 8.24, .67)], SAND)
    for side in (-1, 1):
        # Appliqués follow the slight rake on both sides of the fin.
        def badge(points, depth, color):
            m.plate([(side*(3.14 - .11564*(y-5.2) - depth), y, z)
                     for z, y in points], (side*(2*depth+.07), 0, 0), color)
        badge([(1.39, 5.22), (2, 22.95), (3.3, 22.95), (2.68, 5.22)], .015, DARK)
        badge([(1.73, 6), (2.26, 22.62), (2.99, 22.62), (2.44, 6)], .073, VOID)
        for i in range(13):
            y = 6.72 + i*1.21
            z = 2.19 + i*.04
            badge([(z-.36, y), (z+.32, y), (z+.32, y+.34), (z-.36, y+.34)],
                  .132, BRASS if i % 4 == 2 else TAUPE)
        for y in (11, 14.15, 17.3):
            end = 16.61 - .397*(y-5.2)
            badge([(4, y), (end, y), (end-.61, y+1.6), (4.08, y+1.6)], .041, COBALT)
        badge([(3.78, 20.48), (10.35, 20.48), (10.25, 20.7), (3.79, 20.7)], .04, TAUPE)
        badge([(3.77, 20.9), (7.5, 20.9), (7.4, 21.64), (3.78, 21.64)], .04, SAND)
        badge([(3.5, 7.79), (15.5, 7.79), (15.4, 7.98), (3.5, 7.98)], .02, TAUPE)
        for z in [4.1, 5.22, 6.34, 7.46, 13.3, 14.42]:
            badge([(z, 6), (z+.54, 6), (z+.54, 7.11), (z, 7.11)], .02, TAUPE)
    # Forward spine of the rudder above the mechanical coupling.
    _fin(m, [(.41, 5.5), (.98, 23.11), (1.45, 24.97),
             (.73, 24.31), (.18, 19.7), (-.18, 5.5)], -.51, 1.02, DARK)
    for y in (8, 12, 16, 20):
        m.box((0, y, -.2 + .024*(y-5)), (1.07, .31, .36), TAUPE)


def _bridge(m):
    # Domed windscreen with two panes on the roof and a continuous band of
    # side glass. Build the glazing bars on the same station lines as the skin.
    profile = [(-1, -.6), (-.98, .51), (-.58, 1), (.58, 1),
               (.98, .51), (1, -.6), (.9, -1), (-.9, -1)]
    canopy = [(-19.1, 1.61, 1.85, 1.32), (-17.74, 2.1, 2.38, 2.55),
              (-15.35, 2.83, 2.96, 3.55), (-12, 3.36, 3.62, 4.12),
              (-8.35, 3.59, 3.89, 4.47), (-6.36, 3.63, 3.98, 4.42)]
    _skin(m, canopy, GLASS, profile)
    # A thin frame follows the canopy instead of a flat decal.
    rings = [[(x*w, y+v*h, z) for x, v in profile] for z, y, w, h in canopy]
    for index, row in enumerate(rings):
        for a, b in zip(row[:5], row[1:6]):
            m.tube(a, b, .16 if index in (1, 4) else .11, CHALK, n=6)
    for i, (start, end) in enumerate(zip(rings, rings[1:])):
        for k in (1, 2, 3, 4):
            m.tube(start[k], end[k], .14, IVORY, n=6)
        if i < 3:
            m.tube((0, *start[2][1:]), (0, *end[2][1:]), .105, SAND, n=6)
    _skin(m, [(-19.69, .1, 1.7, .85), (-19, 1.48, 1.99, 1.55)],
          SAND, profile)
    _skin(m, [(-8.23, 3.55, 3.95, 4.55), (-7.45, 3.62, 4.07, 4.66),
              (-5.53, 3.61, 4.08, 4.63), (-5, 3.5, 3.87, 4.44)],
          [SAND, IVORY, TAUPE], profile, gap=.09)
    # Three staggered communication aerials and their porcelain insulators.
    for x, z, height in [(-1.06, -6.62, 23.66), (.16, -6.9, 17.23), (1.11, -6.21, 14.55)]:
        m.tube((x, 7.9, z), (x, 8.69, z), .54, DARK, .38, n=8)
        m.tube((x, 8.54, z), (x, height, z), .189, STEEL, .081, n=8)
        m.tube((x, 8.57, z), (x, 10.22, z), .245, BRONZE, n=8)
        m.tube((x, height-.94, z), (x, height+.05, z), .161, IRON, n=8)
        m.ball((x, height, z), (.16, .17, .16), RED, n=6)
    # The recessed, transverse housing between the cockpit and vertical foil.
    for a, b, r, color in [(-5.4, .94, 3.7, IRON), (-5.1, -3.2, 3.86, SAND),
                           (-3.13, -2.57, 3.83, STEEL), (-2.44, -2.12, 3.9, DARK),
                           (-1.91, -.76, 3.91, TAUPE), (-.69, .46, 3.78, SAND)]:
        m.tube((0, 3.67, a), (0, 3.67, b), r, color, n=16)


def sheathipede(m):
    """Separatist transport, with retracted landing claws and a tall aft fin."""
    # Deep, rounded lower shell and the continuous dark rubbing strip.
    belly = [(-1, 1), (1, 1), (.94, .46), (.66, -.66), (.42, -.99),
             (-.42, -.99), (-.66, -.66), (-.94, .46)]
    _skin(m, [(-19.69, -.24, 1.4, .36), (-15.08, -1.55, 4.67, 1.84),
              (-10.24, -2.16, 6.48, 2.46), (-2.95, -2.84, 8.86, 3.16),
              (3.25, -3.13, 9.28, 3.44), (8.76, -3.18, 8.59, 3.49),
              (14.33, -2.62, 7.37, 2.94), (17.95, -.81, 3.69, 1.08)],
          [TAUPE, SAND, IVORY, DARK, TAUPE, SAND, TAUPE], belly)
    rim = [(-.56, 1), (.56, 1), (.96, .3), (1, -.51),
           (.87, -1), (-.87, -1), (-1, -.51), (-.96, .3)]
    outline = [(-20, .04, 1.58, .48), (-19.23, .1, 3.44, .69),
               (-15.83, .1, 6.52, .78), (-10.55, .1, 9.63, .93),
               (-4.2, .1, 11.69, 1.01), (2.37, .1, 12.22, 1.04),
               (8.52, .1, 11.12, 1.09), (13.73, .1, 9.25, 1.08),
               (16.71, .1, 5.22, .97), (18.27, .1, 3.22, .69)]
    _skin(m, outline, DARK, rim)
    _skin(m, [(z, .54, w*1.01, h*.71) for z, _, w, h in outline],
          [IVORY, IVORY, CHALK, IVORY, TAUPE, SAND, IVORY, SAND, SAND], rim)
    _skin(m, [(z, -.24, w*1.008, h*.37) for z, _, w, h in outline],
          [SAND, SAND, IVORY, SAND, DARK, SAND, TAUPE, SAND, IVORY], rim, gap=.09)
    _bridge(m)
    _rudder(m)
    for s in (-1, 1):
        # Swept shoulder armour. The inside edge rises into the window sill.
        def shoulder(vertices, color):
            m.loft([[(s*x, y, z) for x, y, z in vertices],
                    [(s*x, .41, z) for x, _, z in vertices]], color)
        shoulder([(1.83, 1.44, -18.95), (3, 2.35, -15.44), (3.65, 2.78, -12.1),
                  (4.13, 3.32, -5.42), (10.83, 1.02, -4.58), (9.13, .94, -10.52),
                  (6.27, .84, -15.55), (3.38, .68, -18.92)], IVORY)
        m.tube((s*3.06, 2.33, -15.4), (s*3.65, 2.87, -11.9), .119, SAND, n=6)
        m.tube((s*3.65, 2.87, -11.9), (s*4.06, 3.33, -5.49), .119, CHALK, n=6)
        shoulder([(3.58, 3.65, .8), (3.91, 3.1, 15.58), (5.75, 1.32, 15.77),
                  (9.1, .98, 13.3), (11.24, .92, 6.03), (11.2, .93, 1.09)], IVORY)
        # Longitudinal pipework in the gap between fore and aft panels.
        m.box((s*7.26, 1.18, -1.95), (7.72, .76, 5.54), DARK)
        for i, (x, color) in enumerate([(4.28, STEEL), (5.32, BRONZE), (6.57, TAUPE),
                                        (8.23, BRASS), (9.45, STEEL), (10.56, TAUPE)]):
            y = 1.63 + .14 * (i % 3)
            m.tube((s*x, y, -5.01), (s*x, y, 1.2), .46, color, n=8)
            m.tube((s*x, y, -2.92), (s*x, y, -2.28), .53, DARK, n=8)
            m.tube((s*x, y, -.13), (s*x, y, .21), .53, SAND, n=8)
        # Louvered access plate, flush with the sloping aft shoulder.
        def grille(x, z, width, length, depth, color):
            m.plate([(s*u, 4.95 - .356*u - .029*v - depth*.5, v)
                     for u, v in [(x, z), (x+width, z), (x+width, z+length),
                                  (x, z+length)]], (0, depth, 0), color)
        grille(4.32, 3.01, 1.68, 4.41, .15, DARK)
        for k in range(5):
            grille(4.43, 3.2 + k*.84, 1.45, .44, .23, TAUPE)
        grille(4.32, 7.72, 1.68, 1.27, .16, SAND)
        grille(4.51, 8.02, .87, .56, .21, BRONZE)
        # Small access latches at the edge of the service bay.
        for z, color in ((-3.8, IVORY), (-1.9, BRASS), (-1.3, SAND), (-.6, DARK)):
            m.box((s*11.83, .4, z), (.48, .92, .42), color)
        _skin(m, [(7.88, 0, 1.94, 1.76), (12.52, 0, 2.59, 1.85),
                  (14.37, 0, 2.39, 1.51)], [SAND, TAUPE], x=s*6.58)
        _exhaust(m, s*6.58, 0, 16, 1.57, .81, "#ffd367", "#fffbe0")
        # Side pods, front guns and folded two-piece landing claws.
        m.ball((s*8.74, -1.22, -5.97), (1.28, 1.19, 3.28), DARK, n=10)
        _gun(m, s*8.74, -1.37, -8, 4.1, .29)
        for z in (-4.6, 6.94):
            m.tube((s*6.3, -1.67, z), (s*8.61, -2.1, z), .98, IRON, n=8)
            _fin(m, [(z-1.6, -1.26), (z-.48, -1.33), (z+2.01, -2.14),
                     (z+2.32, -2.86), (z+.32, -3.51), (z-1.4, -2.78)],
                 s*7, s*1.7, TAUPE)
            m.tube((s*8.56, -2.05, z), (s*8.94, -2.05, z), .76, SAND, n=8)
            m.tube((s*8.8, -2.05, z), (s*9.02, -2.05, z), .41, BRONZE, n=8)
        # Short aft cannons sit below the main thrust apertures.
        m.tube((s*3.63, -1.13, 15.07), (s*3.63, -1.13, 18.23), .57, DARK, n=8)
        m.tube((s*3.63, -1.13, 18), (s*3.63, -1.13, 19.87), .32, IRON, n=8)
        m.tube((s*3.63, -1.13, 19.19), (s*3.63, -1.13, 19.61), .37, STEEL, n=8)
        m.rear_gun((s*3.63, -1.13, 19.87))
