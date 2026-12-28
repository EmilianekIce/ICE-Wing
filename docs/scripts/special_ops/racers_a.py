"""Colossus racers, hand-built in mm from the three Star Wars Databank stills.

The nose is at negative Z. Paint follows the sides of each sectioned casting.
Flat wing panels are laid out in plan view before canting the wings.
"""

from math import cos, pi, sin, tau


GAP = "#1b2029"
IRON = "#414653"
STEEL = "#737987"
EDGE = "#a9b0ba"
GLASS = "#0e1520"
IVORY = "#faf8ed"


def _deck(m, side, outline, y, depth, color, slope=0):
    p = [(x * side, y + x * slope, z) for x, z in outline]
    if depth:
        m.plate(p, (0, -depth, 0), color)
    else:
        m.panel(p, color)


def _body(m, rows, color, *, n=16, bands=()):
    """Rows are Z, center X and Y, half-beam, half-height, from bow to stern.

    The facet index starts at the crown and increases towards positive X.
    Bands use inclusive station endpoints and angular bounds in facet units.
    """
    def ring(row, lift):
        z, x, y, w, h = row
        return [(x + (w + lift) * sin(i * tau / n),
                 y + (h + lift) * cos(i * tau / n), z) for i in range(n)]

    m.loft([ring(row, 0) for row in rows], color)
    if bands:
        surface = [ring(row, .035) for row in rows]
        for start, end, left, right, finish in bands:
            for a, b in zip(surface[start:end], surface[start + 1:end + 1]):
                for j in range(left, right):
                    i, k = j % n, (j + 1) % n
                    m.panel([a[i], a[k], b[k], b[i]], finish)


def _jet(m, x, y, z, r, glow):
    """Layered nozzle with a dark rim and a recessed, lit exhaust face."""
    for dz, length, radius, finish in [
        (-1.6, .7, 1.05, IRON), (-1, .23, 1.1, STEEL), (-.8, .68, 1, GAP),
        (-.54, .4, 1.02, STEEL), (-.19, .19, .97, IRON),
        (-.05, .09, .83, GLASS), (-.01, .09, .67, glow), (.04, .06, .4, IVORY),
    ]:
        m.tube((x, y, z + dz * r), (x, y, z + (dz + length) * r), r * radius, finish, n=16)
    for k in range(12):
        angle = k * pi / 6
        m.box((x + 1.02 * r * sin(angle), y + 1.02 * r * cos(angle), z - .48 * r),
              (.18 * r, .09 * r, .68 * r), IRON, rot=(0, 0, -30 * k))
    m.engine((x, y, z + .11 * r), .72 * r, glow)


def _batteries(m, *pairs):
    """Keep the order of firing ports alternating between port and starboard."""
    for x, y, z, length, r, color in pairs:
        for side in (-1, 1):
            _laser(m, side * x, y, z, length, r, color)


def _laser(m, x, y, z, length, r, color):
    # Tapered receiver, locking collars, long barrel and bored muzzle.
    for a, b, d, e, finish in [
        (0, .23, .95, .88, color), (.17, .24, 1, 1, IRON), (.23, .37, .82, .64, STEEL),
        (.36, .44, .6, .45, IRON), (.43, .85, .34, .27, STEEL), (.81, .89, .41, .4, GAP),
        (.87, .92, .48, .48, EDGE), (.91, 1, .45, .45, IRON), (.99, 1.01, .3, .3, GLASS),
    ]:
        m.tube((x, y, z - a * length), (x, y, z - b * length),
               d * r, finish, r2=e * r, n=10)
    m.gun((x, y, z - length * 1.02))


def black(m):
    """Black Ace, with a raised spherical cockpit and an open forked underwing."""
    pearl, ash, carbon = "#e9e5d7", "#797c82", "#24262c"
    exhaust = "#bddfff"
    y = -3.85
    _deck(m, 1, [(-4, 2), (-2, -.8), (2, -.8), (4, 2), (4, 12), (-4, 12)],
          y, .9, IRON)
    m.box((0, y + .02, 4.68), (2.43, .23, 9.79), GAP)
    for i in range(7):
        m.box((0, y + .19, 1.08 + i * .58), (1.92, .17, .24), STEEL)
    _batteries(m, (13.31, -1.67, -4.3, 3.83, .34, IRON),
               (12.27, -.37, 10.66, 8.24, .45, pearl))
    for side in (-1, 1):
        def wing(outline, height, finish, depth=0):
            _deck(m, side, outline, y + height, depth, finish)

        # Two long, stepped foils. The tips overhang the darker inner rails.
        wing([(.62, -23.2), (1.13, -23.2), (5.4, -11.2), (6.36, -4.4),
              (6.52, -.6), (9.5, 2.8), (10.4, 11.8), (7.4, 14), (3.4, 13.2),
              (1, 5), (1, 2), (1.45, 1.55), (1.45, -.65), (.84, -.8)], 0, GAP, .42)
        wing([(.96, -22.6), (1.18, -22.1), (5.2, -11), (6.1, -4.4),
              (6.2, -.9), (1.03, -1.6)], .12, ash, .17)
        wing([(1.12, -16.9), (2.95, -14.4), (3.82, -9.1), (1.09, -8.7)], .19, carbon, .1)
        wing([(2.81, -15.85), (3.94, -13.27), (5.96, -3.2), (4.38, -3.6)], .2, pearl)
        wing([(1.08, -6.6), (5.57, -6.15), (6.28, -.9), (7.52, .45),
              (7.82, 6), (2.46, 7.5), (1.1, 2.55), (1.61, 1.66), (1.61, -.9),
              (1.08, -1.16)], .26, pearl, .19)
        wing([(1.62, .68), (7.56, -1.3), (6.4, 3.13), (2.86, 5.36)], .32, carbon, .12)
        wing([(4.28, 1.35), (5.71, .91), (5.45, 2.05), (4.24, 2.55)], .38, IVORY)
        wing([(5, 3.5), (6.97, 2.54), (8.85, 6.72), (6.13, 7.62)], .41, IVORY, .11)
        for i in range(4):
            x = 1.29 + .94 * i
            wing([(x, -8.08), (x + .84, -8.08), (x + 1.12, -6.4), (x + .26, -6.5)],
                 .29, IRON)
            wing([(x + .1, -7.94), (x + .76, -7.94), (x + .96, -6.56), (x + .33, -6.59)],
                 .335, ash)
        for x, z, length in [(1.05, -11.65, 6), (5.96, -5.3, 2.8), (2.02, 2.5, 5.9)]:
            m.box((side * x, y + .33, z), (.21, .19, length), IRON)
        m.box((3.36 * side, y + .31, -4.11), (1.2, .14, .74), EDGE)
        m.box((3.36 * side, y + .44, -4.11), (.52, .16, .89), IVORY)
        # Outer auxiliary blade, raised slightly as it travels away from the hull.
        def foil(outline, height, finish, depth=0):
            _deck(m, side, outline, -5.89 + height, depth, finish, .29)

        foil([(6.4, -.52), (11.98, -6.41), (13.8, -6.41), (13.8, 8.86),
              (13.05, 11.72), (7.48, 14), (6.4, 10.1)], 0, carbon, .65)
        foil([(6.66, -.38), (11.92, -6), (13.4, -6), (13.4, 8.24),
              (10.7, 10.85), (6.55, 11.8)], .08, IRON)
        foil([(6.8, 1.27), (9.54, -2.13), (13.36, .39), (13.35, 7.8), (6.66, 11.28)],
             .15, pearl, .18)
        foil([(6.97, 3.47), (9.28, 3.16), (12.68, 5.83), (12.33, 7.43),
              (7.05, 10.53)], .22, GAP)
        foil([(7.19, 3.62), (9.13, 3.33), (10.19, 4.23), (7.19, 5.41)], .27, carbon)
        for i in range(3):
            m.box((side * (12.1 + .26 * i), -1.96 + .08 * i, -3.38), (.12, .09, 1.56), GAP)
        # The lower engines also carry the two swept stabilizers and cannons.
        x = side * 12.27
        _body(m, [(.54, x, -1.82, .31, .45), (3.92, x, -1.82, 1.13, 1.04),
                  (10, x, -1.82, 1.45, 1.44), (15.77, x, -1.82, 1.53, 1.42),
                  (17.43, x, -1.82, 1.3, 1.24)], pearl, bands=[(0, 1, 0, 16, IRON)])
        for z, h, r, finish in [(4.1, .3, 1.22, IRON), (7.55, .28, 1.46, EDGE),
                                (9.3, 2.72, 1.52, GAP), (11.9, .45, 1.6, STEEL)]:
            m.tube((x, -1.82, z), (x, -1.82, z + h), r, finish)
        for i in range(10):
            a = i * tau / 10
            m.box((x + sin(a) * 1.52, -1.82 + cos(a) * 1.52, 10.68),
                  (.31, .1, 2.12), "#815f4c", rot=(0, 0, -i * 36))
        _jet(m, x, -1.82, 18.44, 1.27, exhaust)
        m.plate([(x, -2.24, 6.9), (x, -5.97, 12.53), (x, -5.97, 15.26),
                 (x, -2.2, 14.8)], (side * .33, 0, 0), IRON)
        # Open triangular bracing on the forward edge of the pylon.
        m.loft([[(side * x, h, z) for x, h in cross] for z, cross in [
            (7.28, [(3.67, 4.17), (4.46, 4.17), (7.59, -.65), (6.61, -.79)]),
            (10.96, [(3.47, 5.35), (4.32, 5.46), (12.54, -1.1), (11.53, -1.39)]),
            (14.84, [(3.12, 4.73), (4.04, 4.95), (12.59, -1.13), (11.18, -1.65)]),
        ]], ash)
        m.panel([(4.32 * side, 5.54, 11.08), (4 * side, 5.08, 14.28),
                 (12.44 * side, -.87, 14.16), (12.45 * side, -.91, 11.1)], pearl)
        for x0, z0 in [(4.15, 7.51), (4.19, 10.74)]:
            m.tube((x0 * side, 4.18, z0), (12.22 * side, -.58, 7.92), .28, pearl, n=8)
        m.plate([(side * 4.11, 3.91, 7.27), (side * 4.11, 4.1, 13.04),
                 (side * 4.11, -3.7, 11.73), (side * 4.11, -3.7, 5.78)],
                (side * .65, 0, 0), IRON)
        for i in range(3):
            m.box((side * 4.82, -2.85, 7.42 + i * .57), (.28, 1.78, .29), STEEL)
    # Dorsal turbine and a subdued brass ribbed coupling beyond the ball.
    _body(m, [(10.42, 0, 3, 4.13, 3.54), (13.88, 0, 3, 3.71, 3),
              (17.82, 0, 3, 3.06, 2.48), (20.7, 0, 3, 1.07, 1.05)],
          pearl, bands=[(0, 1, 0, 16, IRON), (1, 3, -1, 1, ash), (2, 3, 5, 11, ash)])
    for z, r, finish in [(13.49, 3.47, GAP), (13.91, 3.42, STEEL),
                         (17.47, 2.79, ash), (20.29, 1.36, GAP)]:
        m.tube((0, 3, z), (0, 3, z + .31), r, finish, n=20)
    m.tube((0, 3, 20.25), (0, 3, 22.25), 1.22, ash)
    _jet(m, 0, 3, 22.94, 1.03, exhaust)
    # Spherical pressure shell and radial eight-pane glazing.
    m.ball((0, 2.92, 9.39), (4.41, 4.32, 3.77), ash, n=24)
    _body(m, [(5.44, 0, 2.92, 3.32, 3.32), (6.91, 0, 2.92, 3.88, 3.88),
              (8.81, 0, 2.92, 4.46, 4.41), (10.51, 0, 2.92, 4.27, 4.16)],
          pearl, bands=[(0, 1, -8, 8, carbon), (1, 3, -2, 2, ash)])
    for z, r, finish in [(5.73, 3.46, IRON), (5.45, 3.37, EDGE), (5.22, 3.14, GLASS),
                         (5.05, 1.6, STEEL), (4.99, 1.36, GAP)]:
        m.tube((0, 2.92, z), (0, 2.92, z + .35), r, finish, n=8 if r < 2 else 24)
    for i in range(8):
        a = (i + .5) * pi / 4
        def point(r, z):
            return (r * sin(a), 2.92 + r * cos(a), z)
        m.tube(point(1.48, 5.03), point(3.21, 5.16), .096, EDGE, n=6)
        m.tube(point(3.27, 5.32), point(4.44, 8.82), .126, IRON, n=6)
    for dz, w, finish in [(0, 2.67, GAP), (.24, 2.1, STEEL), (.4, 1.28, IRON)]:
        m.box((0, 7.18 + dz, 9.2), (w, .31, 3.4 - dz), finish)
    for i in range(4):
        m.box((0, 7.78, 8.37 + .57 * i), (1.08, .11, .26), ash)
    m.tube((-4.34, 3.55, 12.03), (-4.34, 5.63, 12.03), .82, IRON)
    m.ball((-4.34, 5.61, 12.03), (.77, .44, .77), carbon, n=12)
    m.box((-4.35, 5.65, 11.27), (.29, .21, .16), "#e14729")


def _canopy(m, rows, frame, trim):
    """Bubble with an opaque sill and narrow hoops following the glazing."""
    stations = [(z, 0, h, w, rise) for z, h, w, rise in rows]
    _body(m, stations, GLASS, n=20, bands=[(0, len(rows) - 1, 5, 15, IRON)])
    for i in frame:
        z, h, w, rise = rows[i]
        _body(m, [(z + dz, 0, h, w + extra, rise + extra)
                  for dz, extra in [(-.1, .07), (0, .115), (.1, .07)]], trim, n=20)
    for side in (-1, 1):
        for a, b in zip(rows, rows[1:]):
            m.tube((a[2] * side, a[1], a[0]), (b[2] * side, b[1], b[0]), .104, trim, n=6)


def blue(m):
    """Blue Ace, twin sculpted pontoons, swept fins and an open machinery bay."""
    aqua, bright, sea = "#75cdd9", "#b4e8e9", "#489eac"
    orange, ember, gold = "#f46527", "#c64417", "#ffc032"
    _body(m, [(-16.06, 0, -.41, 3.1, 1.02), (-14.1, 0, -.19, 3.97, 1.43),
              (-10, 0, -.15, 5.08, 1.89), (-4, 0, -.31, 5.43, 2.1),
              (1, 0, -.65, 4.88, 1.87), (9, 0, -.49, 5.01, 1.73),
              (13.58, 0, -.58, 5.32, 1.66), (15.22, 0, -.68, 3.65, 1.23)],
          orange, bands=[(2, 6, 5, 11, ember), (4, 5, -2, 2, IRON)])
    m.box((0, -.42, -16.06), (4.75, .91, .21), GAP)
    for i in range(-1, 2):
        m.box((0, -.42 + i * .24, -16.2), (4.22, .09, .11), IRON)
    _batteries(m, (21.76, -2.35, 7.29, 13.42, .78, STEEL),
               (5.23, -.28, -15.45, 2.83, .55, STEEL))
    for side in (-1, 1):
        def wing(outline, height, finish, depth=0):
            _deck(m, side, outline, 2.07 + height, depth, finish, -.197)

        # Arrow-shaped wings swept down to the outboard gun mounts.
        wing([(7.19, .5), (11.4, 2.37), (19.69, 6.71), (19.69, 8.86),
              (10.02, 12.26), (7.19, 11.85)], 0, sea, .92)
        wing([(8.25, 1.34), (11.46, 2.62), (19.46, 6.74), (19.46, 8.73),
              (10.22, 11.99), (8.25, 11.63)], .12, aqua, .2)
        wing([(9.1, 1.63), (11.46, 2.62), (13.31, 3.58), (12.52, 11.33),
              (9.13, 12.4)], .18, orange, .1)
        wing([(12.53, 11.32), (12.95, 4.32), (13.5, 6.41)], .23, ember)
        wing([(13.3, 10.77), (13.85, 8.56), (17.52, 9.28)], .21, bright)
        wing([(13.5, 4.15), (18.71, 6.81), (18.63, 7.61), (13.81, 5.18)], .18, bright)
        for i in range(4):
            u = 17 + .28 * i
            wing([(u, 7.65), (u + .12, 7.7), (u + .16, 8.86), (u, 8.88)], .2, sea)
        wing([(18.96, 6.31), (19.72, 6.66), (19.72, 8.94), (18.96, 9.24)],
             .24, gold, 1.14)
        wing([(19.45, 6.94), (21.9, 7.22), (21.9, 8.49), (19.45, 8.58)], .16, IRON, .87)
        x = side * 21.76
        m.tube((x, -2.35, 7.13), (x, -2.35, 9.62), .61, EDGE)
        m.tube((x, -2.35, 8.49), (x, -2.35, 8.86), .77, GAP)
        # The lower paint ribbon starts orange aft of the forward cheek guns.
        rows = [(-15.27, 5.11, -.16, 1.75, 1.51), (-14.61, 5.22, -.08, 2.43, 1.86),
                (-12.08, 5.65, .05, 3.11, 2.21), (-8.57, 6, .08, 3.53, 2.61),
                (-6.14, 6.04, .08, 3.54, 2.61), (-3.81, 6.08, -.04, 3.44, 2.5),
                (-2.53, 6.01, -.08, 3.36, 2.44), (1.01, 5.68, -.13, 2.77, 2.23),
                (3.17, 5.74, -.12, 2.81, 2.37), (5.86, 6.24, .08, 3.57, 2.88),
                (8.82, 6.68, .15, 3.62, 3.02), (12.15, 6.74, .11, 3.54, 2.99),
                (13.64, 6.64, .02, 3.31, 2.73), (14.84, 6.49, -.21, 2.66, 2.58)]
        # Mirror only the centers: angular indices already describe both flanks.
        bands = [(0, 5, 4, 12, sea), (5, 7, 5, 11, ember),
                 (6, 9, 3, 5, orange), (6, 9, 11, 13, orange),
                 (7, 13, 5, 11, orange), (9, 13, 4, 5, ember),
                 (9, 13, 11, 12, ember), (1, 3, -1, 1, bright), (12, 13, -2, 2, sea),
                 (6, 9, 2, 3, orange), (6, 9, 13, 14, orange)]
        _body(m, [(z, x * side, y, w, h) for z, x, y, w, h in rows], aqua, bands=bands)
        # Flush marker plates on the outside of the curving cheeks.
        for z, x, y, length, tilt, finish in [
            (-10.46, 9.04, .69, 1.46, 21, orange),
            (-10.46, 9.04, -.04, 1.59, 0, ember),
            (-10.46, 9.09, -.04, 1.14, 0, aqua),
        ]:
            m.box((x * side, y, z), (.35, .29, length), finish,
                  rot=(0, side * 12, side * tilt))
        x = side * 5.23
        m.tube((x, -.13, -15.08), (x, -.13, -15.48), 1.34, sea, r2=1.23)
        m.tube((x, -.13, -15.47), (x, -.13, -15.53), 1.09, GAP)
        for xx, yy, z in [(x - side * .56, .39, -15.59), (side * 2.62, -.49, -16.13)]:
            m.tube((xx, yy, z + .26), (xx, yy, z - .04), .28, IRON)
            m.tube((xx, yy, z), (xx, yy, z - .09), .16, IVORY)
        # Diamond access covers and a pair of banked shoulder intakes.
        for z, x, y, size, rake in [(-6.02, 6.11, 2.62, .77, 0), (8.56, 6.64, 3.09, 1, -3)]:
            x *= side
            m.box((x, y, z), (3.21 * size, .22, 3.35 * size), sea, rot=(rake, 0, 0))
            m.box((x, y + .09, z), (3.05 * size, .23, 3.19 * size), bright, rot=(rake, 0, 0))
            m.box((x, y + .21, z + .51 * size), (2.49 * size, .25, 1.64 * size), IRON,
                  rot=(rake, 0, 0))
            for i in range(-2, 3):
                m.box((x + i * .46 * size, y + .37, z + .55 * size),
                      (.24 * size, .13, 1.32 * size), STEEL, rot=(rake, 0, 0))
        for z, width, finish in [(11.43, .35, gold), (12.51, 1.27, sea), (12.5, .99, aqua)]:
            m.box((6.74 * side, 3.09 if finish != aqua else 3.17, z),
                  (2.53, .14, width), finish, rot=(8, 0, 0))
        x = 6.49 * side
        m.tube((x, -.21, 13.98), (x, -.21, 16.65), 2.55, STEEL, r2=2.14, n=18)
        _jet(m, x, -.21, 17.93, 2.12, "#ffbd4f")
        # Canted vanes on the outer edges of the two tail pipes.
        m.plate([(8.25 * side, .86, 13.11), (8.52 * side, 1.41, 12.47),
                 (10.49 * side, 3.24, 15.92), (10.63 * side, 3.31, 17.92),
                 (8.32 * side, .89, 16.57)], (.27 * side, -.26, 0), aqua)
        # Slender inner coaming following the cockpit and open engine bed.
        _deck(m, side, [(2.91, -9.34), (3.38, -7.24), (3.53, 10.27),
                        (2.94, 10.09)], 1.82, .79, sea)
    _canopy(m, [(-11.82, 1.67, .81, .39), (-11.03, 1.68, 1.87, 1.21),
                (-8.85, 1.71, 2.77, 2.38), (-6.39, 1.75, 3.12, 2.86),
                (-3.49, 1.75, 3.15, 2.89), (-2.24, 1.74, 3.02, 2.5),
                (-1.63, 1.66, 2.45, 2.23)], [2, 4], STEEL)
    _body(m, [(-2.31, 0, 1.64, 3.07, 2.65), (-1.41, 0, 1.58, 3.16, 2.58),
              (-.34, 0, 1.47, 2.94, 2), (1.14, 0, 1.15, 2.84, 1.04)],
          aqua, bands=[(0, 3, -2, 2, orange)])
    m.ball((0, 3.55, -.99), (1.25, .92, 1.09), bright)
    m.tube((0, 1.5, .96), (0, 2.17, .96), 1.04, IRON)
    m.ball((0, 2.16, .96), (.99, .87, .99), sea, n=12)
    m.box((.68, 2.37, 1.57), (.44, .46, .52), GLASS)
    m.box((0, 1.16, 5.04), (5.63, .42, 7.29), GAP)
    for side in (-1, 1):
        m.box((side * 2.16, 1.55, 5.06), (1.22, .54, 6.18), IRON)
        for i in range(6):
            m.box((side * 2.22, 1.83, 3.06 + i * .71), (.89, .14, .26), STEEL)
        m.tube((side * .74, 1.69, 2.04), (side * .74, 1.78, 8.4), .31, STEEL, n=8)
        _deck(m, side, [(.95, -13.1), (2.04, -13.89), (2.02, -12.56)], 1.61, 0, aqua)
    m.box((0, 1.86, 5.9), (2.94, .64, 1.37), IRON)
    for x in [-.84, 0, .84]:
        m.tube((x, 2.12, 5.9), (x, 2.29, 5.9), .31, EDGE, n=8)
    m.box((0, 1.18, 10.29), (6.36, .51, 3.45), orange, rot=(3, 0, 0))
    for i in range(-2, 3):
        m.box((i * .68, 1.04, 13.29), (.31, .07, 1.76), IRON, rot=(6, 0, 0))
    # Nose ornament, split down the center into two swept brackets.
    for side in (-1, 1):
        m.panel([(side * x, 1.44 + (z + 13.5) * .125, z)
                 for x, z in [(0, -14.13), (.94, -13.28), (.58, -12.56),
                              (.19, -12.56), (.5, -13.21), (0, -13.61)]], aqua)


def red(m):
    """Red Ace, low wide nose, gull wings, two exposed turbojets and a dorsal fin."""
    red, burgundy, scarlet = "#e03732", "#9d2224", "#fc5443"
    chalk, silver = "#e2e1d8", "#bcbab2"

    def chassis(rows, finish):
        # A low, flat upper deck with generous shoulders and a deeper lower bevel.
        m.loft([[(x * w, y * h, z) for x, y in [
            (-.81, 1), (.81, 1), (.96, .65), (1, .14), (.98, -.43),
            (.72, -1), (-.72, -1), (-.98, -.43), (-1, .14), (-.96, .65),
        ]] for z, w, h in rows], finish)

    chassis([(-16.64, 3.64, .77), (-14.81, 4.12, 1.06), (-11.6, 4.91, 1.38)], IVORY)
    chassis([(-11.6, 4.91, 1.38), (-6.85, 5.2, 1.71), (-2.96, 5.26, 1.87),
             (-1.84, 5.12, 1.83), (.53, 4.63, 1.54), (4.11, 4.41, 1.29),
             (9.74, 4.27, 1.14), (11.4, 3.48, .85)], red)
    # A shallow black intake underneath the white leading lip.
    m.box((0, -.18, -16.64), (5.77, .98, .21), IRON)
    for i in range(-4, 5):
        m.box((i * .56, -.18, -16.79), (.3, .71, .1), GLASS)
    # Broken white spear down the middle of the fuselage.
    _deck(m, 1, [(-1.51, -11.8), (1.51, -11.8), (1.8, -8.63), (-1.8, -8.63)],
          1.69, .66, chalk)
    m.box((0, .978, -13.91), (2.72, .46, 4.58), IVORY, rot=(-6.86, 0, 0))
    for i in range(6):
        m.box((0, 1.72, -10.86 + .21 * i), (2.64, .078, .124), STEEL)
    m.box((0, 1.77, -8.32), (3.4, .45, .54), GAP)
    _deck(m, 1, [(-1.98, -8.48), (1.98, -8.48), (2.83, -5.08), (2.69, .31),
                 (-2.69, .31), (-2.83, -5.08)], 2.03, .4, IVORY)
    _batteries(m, (20.53, -2.21, -1.83, 10.53, .72, chalk),
               (3.43, 0, -16.79, 5.1, .48, STEEL))
    for side in (-1, 1):
        def wing(outline, height, finish, depth=0):
            _deck(m, side, outline, 1.04 + height, depth, finish, -.136)

        # Thick root, tapered outer skins and recessed leading-edge equipment.
        wing([(4.24, -2.72), (8.14, -2.89), (16.71, -2.35), (20.48, -1.65),
              (20.48, 1.01), (10.91, 5.31), (5.96, 5.78), (4.21, 4.53)], 0, silver, 1.03)
        wing([(5.19, -2.57), (8.23, -2.67), (16.71, -2.14), (20.37, -1.56),
              (20.37, .98), (10.87, 5.12), (5.96, 5.63)], .12, IVORY, .18)
        wing([(7.2, -2.78), (8.14, -2.84), (14.02, -2.43), (13.58, -1.13), (7.2, -1.2)],
             -.96, chalk, .34)
        wing([(5.1, -2.66), (8.62, -2.78), (8.84, 5.14), (5.59, 5.32)], .19, chalk)
        wing([(8.94, 4.45), (9.71, 5.34), (15.08, 3.34), (15.08, 2.88),
              (10.44, 4.48)], .21, red)
        wing([(17.15, -.68), (20.22, -1.48), (20.22, .76), (19.57, 1.08)], .21, red)
        wing([(8.96, -2.29), (16.61, -1.82), (16.61, 2.02), (10.69, 3.95),
              (10.21, 3.64), (9.62, 3.64)], .175, silver)
        wing([(9.09, -2.16), (16.48, -1.7), (16.48, 1.93), (10.72, 3.83),
              (10.25, 3.51), (9.76, 3.51)], .209, IVORY)
        wing([(17.06, -1.69), (19.1, -1.47), (19.1, -1.23), (17.06, -1.42)], .21, silver)
        m.plate([(side * x, y - x * .136, z) for x, y, z in [
            (7.13, .94, -2.93), (13.88, .94, -2.58), (13.88, .21, -2.58),
            (7.13, .15, -2.93)]], (0, 0, .29), IRON)
        for i in range(9):
            x = 10.77 + .28 * i
            m.box((side * x, .57 - x * .136, -2.76 + .016 * i), (.15, .55, .19), GAP)
        for x in [7.6, 8.29, 9.91]:
            h = .52 - x * .136
            m.tube((side * x, h, -2.81), (side * x, h, -2.99), .26, STEEL, n=8)
            m.tube((side * x, h, -2.94), (side * x, h, -3.03), .14, GAP, n=8)
        x = side * 20.53
        m.tube((x, -2.21, -1.94), (x, -2.21, 1.12), .69, red)
        m.tube((x, -2.21, .71), (x, -2.21, .86), .72, burgundy)
        # Twin forward cannons embedded in white cylindrical sponsons.
        x = side * 3.43
        m.tube((x, 0, -16.78), (x, 0, -12.03), .78, chalk, r2=1)
        m.tube((x, 0, -16.53), (x, 0, -16.35), .82, red)
        m.tube((x, 0, -16.86), (x, 0, -16.71), .64, GAP)
        # Draw the nose livery on the inclined surface of the same casting.
        def hood(outline, finish, lift=.065):
            m.panel([(side * x, 1.38 + (z + 11.6) * (.135 if z < -11.6 else .069)
                      + lift, z) for x, z in outline], finish)

        hood([(1.13, -16.52), (1.47, -16.51), (1.75, -11.52),
              (1.45, -11.52)], red, .21)
        hood([(2.27, -16.38), (2.55, -16.38), (3.11, -11.69),
              (2.69, -12.32)], silver, .18)
        hood([(2.4, -11.79), (2.68, -11.79), (3.42, -7.21)], scarlet)
        hood([(1.7, -11.67), (2.23, -11.67), (2.04, -7.57), (1.7, -8.08)], burgundy)
        _deck(m, side, [(.05, -7.74), (.38, -7.73), (1.1, -6.81),
                        (.55, -6.77)], 2.08, 0, red)
        _deck(m, side, [(.67, -7.71), (1.32, -7.72), (1.04, -7.29)], 2.08, 0, red)
        _deck(m, side, [(2.13, -7.31), (3.16, -5.18), (3.82, -4.92),
                        (2.61, -7.07)], 1.94, .34, scarlet)
        m.ball((3.41 * side, 1.8, -3.44), (.6, .28, .81), red, n=12)
        m.box((5.19 * side, -.31, -5.58), (.09, .3, 5.75), chalk)
        # Armored conduits between the cockpit and engine inlets.
        m.box((side * 4.08, .68, 3.21), (2.12, 1.45, 10.12), red)
        m.box((side * 5.49, .49, .58), (1.05, .86, 5.76), GAP)
        m.box((side * 5.68, .96, .51), (.99, .42, 4.16), IRON)
        for i in range(6):
            m.box((side * 5.58, 1.18, -.95 + .48 * i), (.71, .16, .21), STEEL)
        m.tube((side * 4.91, 1.21, -1.78), (side * 4.91, 1.07, 3.88), .18, silver, n=8)
        # Each nacelle has a compressor nose, fluted core and a red exhaust jacket.
        x = 6.86 * side
        h = .02
        _body(m, [(2.13, x, h, 1.97, 1.97), (2.76, x, h, 2.12, 2.12),
                  (6.12, x, h, 2.07, 2.07), (7.3, x, h, 1.96, 1.96)], chalk,
              bands=[(0, 1, -8, 8, silver), (1, 2, -3, 3, IVORY)])
        for z, length, radius, finish in [
            (1.28, .81, 1.15, IRON), (1.41, .31, 1.27, STEEL),
            (1.15, .22, .94, GAP), (1.08, .14, .6, IRON), (1.87, .39, 1.76, GAP),
            (3.12, .29, 2.14, red), (6.53, .17, 2.08, silver), (7.31, .49, 1.88, STEEL),
            (7.73, 3.28, 1.68, IRON), (10.58, .38, 1.93, GAP), (10.94, .92, 1.99, STEEL),
            (11.81, .47, 2.07, burgundy), (12.16, 3.41, 2.11, red), (15.46, .22, 2.13, scarlet),
            (15.67, .86, 2.04, burgundy),
        ]:
            m.tube((x, h, z), (x, h, z + length), radius, finish, n=16)
        for i in range(16):
            a = i * tau / 16
            for r, z, dims, finish in [(1.48, 1.87, (.12, .61, .32), STEEL),
                                       (1.68, 9.17, (.16, .19, 2.85), silver)]:
                m.box((x + sin(a) * r, h + cos(a) * r, z), dims, finish, rot=(0, 0, -22.5 * i))
        m.box((x, 2.08, 4.84), (1.28, .19, 1.86), silver)
        m.box((x, 2.16, 4.84), (1.08, .13, 1.66), IVORY)
        m.plate([(x, 1.84, 12.21), (x, 2.94, 12.97), (x, 2.94, 15.36),
                 (x, 1.84, 15.77)], (side * .19, 0, 0), chalk)
        _jet(m, x, h, 18.34, 1.77, "#67d2fc")
    # Spinal fairing, avionics wells and the narrow dorsal rudder.
    _body(m, [(-1.26, 0, 1.38, 2.77, 2.13), (1.57, 0, 1.36, 2.97, 2.24),
              (4.25, 0, 1.17, 3.21, 2.22), (6, 0, .96, 3.43, 2.27)],
          STEEL, bands=[(0, 2, -2, 2, "#888b91")])
    _canopy(m, [(-6.48, 1.91, .54, .38), (-5.49, 1.91, 1.43, 1.21),
                (-3.82, 1.87, 2.07, 1.89), (-1.53, 1.74, 2.5, 2.39),
                (.61, 1.61, 2.63, 2.47), (1.89, 1.53, 2.53, 2.16)], [2, 5], IRON)
    for z0, z1, w, h, finish in [(4.11, 14.29, 3.16, 2.38, IRON),
                                  (14.2, 16.68, 3.36, 2.49, STEEL)]:
        m.loft([[(x, .97 + y, z) for x, y in [
            (-w + .52, h), (w - .52, h), (w, h - .56), (w, -h + .76),
            (w - .71, -h), (-w + .71, -h), (-w, -h + .76), (-w, h - .56),
        ]] for z in [z0, z1]], finish)
    m.box((0, 1.03, 16.67), (5.9, 4.29, .3), GAP)
    for i in range(-3, 4):
        m.box((0, .91 + .47 * i, 16.88), (5.38, .18, .24), IRON)
    m.box((0, 3.33, 9.31), (4.65, .34, 10.24), GAP)
    for side in (-1, 1):
        m.box((side * 2.68, 3.31, 9.28), (1.11, .55, 10.04), STEEL)
        m.box((side * 3.18, 1.68, 9.68), (.23, 1.41, 6.74), GAP)
        m.box((side * 3.35, 1.78, 8.81), (.15, .64, 3.87), STEEL)
        m.box((side * 3.46, 1.67, 9.1), (.12, .26, 1.09), red)
        for i in range(6):
            m.box((side * 1.46, 3.58, 8.68 + .86 * i), (.99, .37, .43), STEEL)
        m.tube((side * .87, 3.67, 8.33), (side * .87, 3.67, 14.19), .16, EDGE, n=8)
        m.tube((side * 2.37, 2.43, 2.53), (side * 2.37, 2.43, 4.39), .59, STEEL)
        m.tube((side * 2.37, 2.43, 2.47), (side * 2.37, 2.43, 2.61), .49, GAP)
    m.plate([(-.2, y, z) for z, y in [(10.5, 3.18), (14.5, 6.26), (18.84, 6.56),
                                        (19.23, 5.34), (18.98, 1.79), (16.11, 1.61)]],
            (.4, 0, 0), chalk)
    for side in (-1, 1):
        m.panel([(.236 * side, y, z) for z, y in [
            (11.32, 3.53), (14.63, 6), (18.61, 6.28), (18.94, 5.29),
            (16.49, 5.21), (16.37, 5.74), (14.56, 5.65)]], red)
        m.panel([(.236 * side, y, z) for z, y in [
            (16.59, 4.94), (18.94, 5), (18.76, 2.11), (16.76, 2.04)]], red)
    # Navigator socket with concentric cap and a forward lens.
    for y, radius, finish in [(3.46, 1.39, STEEL), (3.72, 1.27, chalk), (4.01, 1.23, red),
                               (4.23, 1.22, IVORY), (4.54, 1.09, IVORY), (4.64, .56, red)]:
        m.tube((0, y, 6.25), (0, y + .33, 6.25), radius, finish)
    m.tube((0, 4.33, 5.46), (0, 4.33, 4.86), .41, STEEL)
    m.tube((0, 4.33, 4.96), (0, 4.33, 4.79), .31, GLASS)
    m.box((.63, 4.29, 5.24), (.23, .17, .29), "#69edf6")
