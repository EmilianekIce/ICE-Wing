"""Original miniature geometry for two Ace racers and the First Order heavy fighter.

All stations are in table millimetres. Bow is -Z, dorsal is +Y.
"""

from math import cos, sin, tau


SOOT = '#1c212b'
RUBBER = '#303339'
IRON = '#50525a'
STEEL = '#85878b'
SILVER = '#bbbdbd'
CREAM = '#f5f2d9'
GLASS = '#182a34'
REFLEX = '#304a59'
AMBER = '#ef9922'
LEMON = '#fff270'
RED = '#e13d24'
GREEN = '#53ad4c'
LIME = '#80c845'
PINE = '#20784a'
GOLD = '#ffcb13'
OCHRE = '#da8f09'
BRASS = '#a86e15'


def _body(m, stations, color, x=0, bevel=.17):
    """Chamfered fuselage, stations given as (z, half beam, keel, deck)."""
    rings = []
    for z, w, low, high in stations:
        b = min(2*w, high-low)*bevel
        rings.append([(x+a, y, z) for a, y in (
            (w-b, high), (-w+b, high), (-w, high-b), (-w, low+b),
            (-w+b, low), (w-b, low), (w, low+b), (w, high-b))])
    m.loft(rings, color)


def _shaft(m, x, y, sections, n=14):
    for front, back, r1, r2, color in sections:
        m.tube((x, y, front), (x, y, back), r1, color, r2=r2, n=n)


def _wing(m, side, x0, y0, slope, outline, depth, color):
    """Cut the foil in its local plane. Return the painter for the same plane."""
    def points(vertices, lift):
        return [(side*x, y0+slope*(x-x0)+lift, z) for x, z in vertices]
    m.plate(points(outline, 0), (0, -depth, 0), color)

    def patch(vertices, tint, lift=.065, thickness=0):
        if thickness:
            m.plate(points(vertices, lift), (0, -thickness, 0), tint)
        else:
            m.panel(points(vertices, lift), tint)
    return patch


def _cowl(m, x, y, z, r, color):
    """Recessed intake with vanes, spinner and a folded metal lip."""
    def p(i, radius, depth):
        a = i*tau/12
        return (x+cos(a)*r*radius, y+sin(a)*r*radius, z+r*depth)
    m.tube((x, y, z+r*.39), (x, y, z+r*.58), r*.94, SOOT, n=24)
    for i in range(12):
        m.panel([p(i, .3, .34), p(i+.6, .3, .33), p(i+1, .87, .35), p(i+.47, .87, .35)],
                STEEL if i%3==0 else IRON)
    for a, b, c, d, tint in [(.08, .98, .46, .99, color), (0, .92, .08, .98, SILVER),
                         (0, .84, 0, .92, color), (0, .84, .42, .8, IRON)]:
        for i in range(24):
            u = i/2
            m.panel([p(u, b, a), p(u+.5, b, a), p(u+.5, d, c), p(u, d, c)], tint)
    m.tube((x, y, z+.04*r), (x, y, z+.42*r), .2*r, IRON, r2=.34*r)
    m.tube((x, y, z+.03*r), (x, y, z+.08*r), .145*r, STEEL)


def _jet(m, x, y, z, r, flame, core):
    m.tube((x, y, z-r*.45), (x, y, z), r*1.14, RUBBER, r2=r, n=18)
    m.tube((x, y, z-.18), (x, y, z+.05), r*1.02, STEEL, n=18)
    m.tube((x, y, z+.04), (x, y, z+.11), r*.88, SOOT, n=18)
    m.tube((x, y, z+.1), (x, y, z+.16), r*.74, flame, n=18)
    m.tube((x, y, z+.15), (x, y, z+.21), r*.48, core)
    m.engine((x, y, z+.22), r*.74, flame)


def _canopy(m, front, ridge, rear, frame, glass):
    """Trapezoid windshield, struts, roof and two panes on either side."""
    z0, y0, a = front
    z1, y1, b = ridge
    z2, y2, c = rear
    m.panel([(-a, y0, z0), (a, y0, z0), (b, y1, z1), (-b, y1, z1)], glass)
    m.panel([(-b, y1, z1), (b, y1, z1), (c, y2, z2), (-c, y2, z2)], GLASS)
    for s in (-1, 1):
        p = (s*a, y0, z0)
        q = (s*b, y1, z1)
        r = (s*c, y2, z2)
        w = (s*(b+.68), y0, z1+.18)
        v = (s*(c+.68), y0, z2)
        m.panel([p, q, w], GLASS)
        m.panel([q, r, v, w], glass)
        for u, t in [(p, q), (q, r), (q, w), (p, w), (w, v), (v, r)]:
            m.tube(u, t, .115, frame, n=6)
        # A narrow highlight set into the glazing.
        m.panel([(s*a*.63, y0+.05, z0), (s*a*.82, y0+.05, z0),
                 (s*b*.82, y1+.05, z1), (s*b*.63, y1+.05, z1)], '#567386')
    for z, y, w in [front, ridge, rear]:
        m.tube((-w, y, z), (w, y, z), .135, frame, n=6)
    m.tube((0, y1, z1), (0, y2, z2), .095, frame, n=6)


def _astromech(m, y, z, color):
    # Compact dorsal socket, two-tone dome and optical port.
    m.tube((0, y-.36, z), (0, y+.14, z), 1.04, RUBBER)
    m.tube((0, y+.1, z), (0, y+.24, z), .94, SILVER)
    m.ball((0, y+.18, z), (.84, 1.08, .82), CREAM, n=12)
    m.ball((0, y+.31, z), (.53, 1.01, .84), color, n=12)
    m.tube((0, y+.66, z-.48), (0, y+.66, z-.92), .27, SOOT, n=10)
    m.tube((0, y+.66, z-.87), (0, y+.66, z-.96), .125, RED, n=8)


def green(m):
    """G30. Swept V wings, two high-mounted guns and small ventral canards."""
    _body(m, [(-20.9, 1.7, -3.15, -2.62), (-18, 2.1, -3.15, 1.28),
              (-11, 2.64, -2.93, 2.12), (-6, 2.95, -3.16, 2.12),
              (1, 3.54, -3.35, 2.12), (5.4, 4.36, -3.2, 4.56),
              (13.55, 3.67, -2.29, 4.56), (16.46, 3.26, -1.55, 3.6)], GREEN)
    _body(m, [(-17.7, 1.96, -3.26, -2.32), (-6, 2.89, -3.4, -2.5),
              (7, 3.79, -3.4, -2.46), (15, 2.8, -2.1, -1.1)], PINE)
    # Nose guard and the recessed ladder between the two blades.
    m.panel([(-1.07, -2.5, -21.03), (1.07, -2.5, -21.03), (.9, 1.36, -18.14),
             (-.9, 1.36, -18.14)], RUBBER)
    for s in (-1, 1):
        m.tube((s*.48, -2.75, -21.15), (s*.48, 1.04, -18.4), .15, STEEL, n=8)
        m.tube((s*1.83, -2.79, -20.71), (s*2.08, .94, -17.97), .17, PINE, n=7)
        blade = _wing(m, s, 1.48, -2.65, -.48,
                      [(1.48, -19.7), (3.3, -19.52), (6.1, -17.13),
                       (5.66, -15.34), (1.48, -16.2)], .42, GREEN)
        blade([(2, -19.4), (3.1, -19.2), (5.69, -17.1), (5.4, -15.7), (2, -16.42)], LIME)
        blade([(1.9, -19.6), (3.22, -19.43), (4.1, -18.67), (2.08, -18.61)], PINE, .13)
        # White leading stripes, chin cannons and intakes.
        m.panel([(s*.12, 1.38, -17.98), (s*1.46, 1.38, -17.98),
                 (s*1.86, 2.21, -11), (s*.12, 2.21, -11)], CREAM)
        m.tube((s*1.35, 2.15, -12.1), (s*1.41, 2.24, -10.65), .15, STEEL, n=8)
        _shaft(m, s*2.35, -1.68, [(-17.54, -16.18, .49, .5, SOOT),
               (-16.18, -15.66, .57, .57, STEEL), (-15.66, -12.7, .58, .67, RUBBER)])
        m.tube((s*2.57, .14, -16.4), (s*3.1, .07, -8.6), .54, CREAM, r2=.27, n=8)
        m.tube((s*2.57, .14, -16.57), (s*2.57, .14, -16.35), .38, IRON, n=8)
    m.box((0, -1.99, -20.85), (1.65, 2.1, .28), IRON, rot=(36, 0, 0))
    m.box((0, 1.21, -17.65), (.99, .33, 1.05), LEMON)
    _canopy(m, (-11, 2.17, 1.69), (-4.42, 4.55, 1.96), (-1.09, 4.64, 2), CREAM, GLASS)
    _body(m, [(-1.12, 2.72, 1.74, 4.67), (1.22, 3.11, 1.85, 4.67),
              (3.5, 3.61, 1.49, 4.55)], CREAM)
    _astromech(m, 4.63, .43, LIME)
    m.box((0, 4.56, 8.85), (4.8, .22, 10.22), SILVER)
    m.box((0, 4.71, 7.36), (4.35, .2, 6.17), RUBBER)
    m.box((0, .93, 16.51), (4.71, 3.8, .38), PINE)
    m.box((0, .98, 16.72), (3.8, 2.88, .28), SOOT)
    for i in range(5):
        m.box((0, -.05+i*.51, 16.94), (3.67, .22, .28), STEEL)
    for i in range(6):
        m.box((0, 4.83, 10.84+.53*i), (3.69, .25, .3), IRON)
    for s in (-1, 1):
        # Raised shoulders either side of the gearbox.
        _body(m, [(-.72, .47, 1.22, 2.15), (2.67, 1.18, .55, 4.66),
                  (11.57, 1.37, .6, 4.67), (16.96, .97, .72, 5.27)], LIME, x=s*3.5)
        m.box((s*3.05, 4.7, 8), (1.0, .22, 8.95), GREEN)
        m.box((s*4.86, 3.69, 6.77), (.17, .55, 6.87), PINE)
        m.box((s*3.48, 3.35, 16.97), (1.15, .88, .17), IRON)
        m.box((s*3.48, 3.35, 17.1), (.72, .37, .11), RED)
        m.box((s*1.16, 4.92, 7.79), (1.41, .4, 4.17), STEEL)
        m.tube((s*1.49, 5.47, 4.63), (s*1.49, 5.47, 9.73), .14, IRON, n=8)
        for z in [4.63, 9.73]:
            m.tube((s*1.49, 4.63, z), (s*1.49, 5.47, z), .14, IRON, n=8)
        # Painted race badges recessed in the side fairings.
        for z, x, rad in [(-4.23, 3.24, 1.71), (.18, 3.57, .82)]:
            for dx, f, tint in [(0, 1, AMBER), (.07, .87, SOOT), (.14, .66, LEMON)]:
                m.tube((s*(x-.3), -.17, z), (s*(x+dx+.17), -.17, z), f*rad, tint, n=16)
            m.box((s*(x+.34), -.17, z), (.11, rad*.48, rad*1.3), GREEN, rot=(40, 0, 0))
        m.plate([(s*3.24, -1.62, -2.14), (s*3.24, -1.11, -.33),
                 (s*3.24, -1.67, .43)], (.4*s, 0, 0), AMBER)
        # Big aft engines with scalloped white service bands.
        x, y = s*6.92, -.34
        m.box((s*4.68, -.52, 10.8), (2.74, 3.38, 12.77), IRON)
        _shaft(m, x, y, [(2.82, 4.51, 2.54, 2.86, IRON), (4.51, 4.88, 2.92, 2.92, SILVER),
                       (4.88, 7.73, 2.84, 3.04, RUBBER), (7.73, 8.25, 3, 3, CREAM),
                       (8.25, 13, 2.99, 2.94, STEEL), (13, 14.18, 3.02, 3.02, IRON),
                       (14.18, 17.69, 2.86, 2.73, CREAM), (17.69, 18.16, 2.77, 2.75, STEEL),
                       (18.16, 19.65, 2.69, 2.32, IRON)], n=18)
        _cowl(m, x, y, 1.83, 2.69, IRON)
        _jet(m, x, y, 20.56, 2.16, '#ff852c', '#fff394')
        for z in [5.26, 5.94, 6.62, 13.21, 17.8]:
            r = 2.98 if z<10 else (3.12 if z<14 else 2.85)
            m.tube((x, y, z), (x, y, z+.24), r, STEEL, n=18)
        # Dihedral hinge, deep vent shadow and stepped leading edge.
        wing = _wing(m, s, 6.42, 2.49, .835, [(6.42, 4.57), (10.5, 4.96),
            (11.1, 5.79), (17.32, 7.19), (17.73, 6.81), (20.98, 7.53), (20.98, 13.38),
            (18.87, 14.07), (6.42, 12.54)], 1.43, PINE)
        wing([(6.5, 4.86), (10.46, 5.18), (11.12, 5.93), (19.97, 7.94),
              (20.88, 13.18), (18.83, 13.95), (6.5, 12.39)], GREEN, .15, .22)
        wing([(7.2, 6.77), (10.9, 6.37), (18.85, 8.42), (18.87, 13.2),
              (7.2, 11.67)], LIME, .23)
        wing([(7.35, 11.41), (18.81, 12.79), (18.84, 13.49), (7.35, 12.16)], CREAM, .28)
        wing([(9.79, 8.13), (19.48, 9.95), (19.48, 11), (9.79, 9.21)], LEMON, .28)
        wing([(10.23, 7.99), (16.24, 9.09), (16.24, 10.51), (10.23, 9.43)], AMBER, .34)
        for i in range(9):
            u = 10.55+.58*i
            a = 8.23+.109*i
            wing([(u, a), (u+.26, a+.04), (u+.48, a+.99), (u+.19, a+.94)], CREAM, .38)
        wing([(6.71, 5.26), (9.75, 5.62), (9.75, 10.95), (6.72, 10.58)], SILVER, .4, .32)
        wing([(7.21, 6.42), (9.41, 6.73), (9.41, 10.62), (7.21, 10.28)], IRON, .48)
        for i in range(5):
            u = 7.39+.39*i
            wing([(u, 6.67), (u+.16, 6.76), (u+.16, 10.26), (u, 10.25)], RUBBER, .54)
        wing([(16.9, 9.42), (20.95, 9.91), (20.95, 12.42), (16.9, 11.84)], LEMON, .52, .45)
        wing([(17.23, 9.81), (18.56, 9.96), (18.56, 11.82), (17.23, 11.54)], RUBBER, .58)
        wing([(7.2, 5.51), (20.12, 8.08), (20.21, 12.96), (7.2, 11.99)], GREEN, -1.48)
        wing([(7.9, 10.42), (19.8, 11.53), (19.8, 12.52), (7.9, 11.41)], LEMON, -1.56)
        wing([(15.32, 8.31), (19.83, 8.95), (19.83, 11.22), (15.32, 10.89)], IRON, -1.6)
        for i in range(5):
            u = 15.67+.78*i
            wing([(u, 8.63+.1*i), (u+.42, 8.71+.1*i), (u+.42, 10.64+.08*i),
                  (u, 10.59+.08*i)], SOOT, -1.68)
        # Long stepped cannons on the wing tips.
        x, y = s*21.05, 14.12
        _shaft(m, x, y, [(-3.9, -1.41, .13, .27, RUBBER), (-1.41, 2.77, .24, .29, IRON),
                      (2.77, 3.18, .41, .41, SILVER), (3.18, 5.65, .39, .39, RUBBER),
                      (5.65, 6.01, .88, .88, STEEL), (6.01, 8.52, .83, .88, IRON),
                      (8.52, 13.64, .86, .86, SILVER), (13.64, 14.62, .78, .62, IRON)])
        for z in [-1.4, 3.4, 6.25, 7.15, 12.88]:
            r = .34 if z<2 else (.48 if z<4 else .93)
            m.tube((x, y, z), (x, y, z+.27), r, STEEL)
        m.box((x, 14.94, 11.41), (1.15, .22, 3.17), LEMON)
        m.gun((x, y, -3.93))


def _yellow_outrigger(m, s):
    """Lower folding wing. The outer plane has a separate pivot and returns aft."""
    m.box((s*4.77, -2.61, -2.85), (6.1, 2.14, 5.75), IRON)
    m.box((s*4.33, -2.46, -2.8), (2.14, 2.58, 5.11), SOOT)
    x, y = s*7.82, -2.28
    _shaft(m, x, y, [(-9.01, -8.32, 2.97, 3.13, IRON),
                   (-8.32, -7.63, 3.14, 3.27, RUBBER), (-7.63, -6.15, 3.23, 3.41, IRON),
                   (-6.15, -3.18, 3.42, 3.47, SOOT), (-3.18, -2.21, 3.58, 3.52, STEEL),
                   (-2.21, .46, 3.48, 3.3, IRON), (.46, 1.05, 3.27, 3.27, SOOT),
                   (1.05, 2.12, 3.04, 2.63, IRON)], n=20)
    _cowl(m, x, y, -10.11, 3.06, STEEL)
    # Outer guard stands away from the compressor face on four brackets.
    for i in range(24):
        a = i*tau/24
        b = (i+1)*tau/24
        for r, tint in [(3.07, IRON), (2.85, STEEL)]:
            m.panel([(x+r*cos(a), y+r*sin(a), -11.52), (x+r*cos(b), y+r*sin(b), -11.52),
                     (x+r*cos(b), y+r*sin(b), -10.65), (x+r*cos(a), y+r*sin(a), -10.65)], tint)
        m.panel([(x+3.07*cos(a), y+3.07*sin(a), -11.52), (x+3.07*cos(b), y+3.07*sin(b), -11.52),
                 (x+2.85*cos(b), y+2.85*sin(b), -11.52), (x+2.85*cos(a), y+2.85*sin(a), -11.52)], SILVER)
        if i%6==0:
            m.box((x+2.92*cos(a), y+2.92*sin(a), -10.46), (.29, .79, 1.31),
                  RUBBER, rot=(0, 0, 15*i))
    _jet(m, x, y, 3.06, 2.38, '#4ab6ff', '#c6f6ff')
    for z in [-6.19, -4.43, -3.2, -2.25, .25]:
        r = 3.64 if -4<z<-2 else 3.51
        m.tube((x, y, z), (x, y, z+.23), r, RUBBER, n=20)
    for a in range(0, 360, 45):
        u = a*tau/360
        m.box((x+3.41*cos(u), y+3.41*sin(u), -3.54), (.29, .92, 3.11),
              STEEL if a%90==0 else IRON, rot=(0, 0, a))
    wing = _wing(m, s, 10, -.44, -.095,
                 [(9.86, -7.49), (16.68, -7.1), (19.56, -4.52), (19.87, -1.59),
                  (11.4, 1.32), (9.86, .51)], 2.3, RUBBER)
    wing([(10, -7.37), (16.63, -6.88), (18.46, -5.3), (17.16, -2.78),
          (11.32, 1), (10, .13)], GOLD, .2, .29)
    wing([(10.38, -7.12), (16.32, -6.63), (17.34, -5.64), (10.46, -6.18)], LEMON, .26)
    wing([(10.7, -6.97), (11.81, -6.86), (11.81, -6.44), (10.7, -6.53)], RED, .32)
    wing([(10.7, -5.58), (17.09, -5.06), (16.28, -3.43), (10.71, -4.14)], OCHRE, .26)
    wing([(10.81, -5.43), (16.83, -4.88), (16.12, -3.58), (10.78, -4.31)], GOLD, .33)
    wing([(10.02, -1.77), (12.47, -1.55), (12.02, .41), (10.05, .14)], BRASS, .26)
    wing([(10.23, -1.6), (12.12, -1.4), (11.87, .14), (10.28, -.04)], IRON, .33)
    wing([(10.01, -6.87), (16.4, -6.42), (18.97, -3.97), (11, .64)], OCHRE, -2.38)
    m.box((s*13.8, -1.96, -7.36), (6.32, 1.43, .34), IRON, rot=(0, -s*3, -s*5))
    for j in range(11):
        u = 11.39+.473*j
        m.box((s*u, -1.7-j*.044, -7.69+j*.023), (.25, .79, .27), STEEL, rot=(0, 0, -s*5))
    # Exposed linkage bar and the hinge pin.
    m.tube((s*17.53, -2.16, -5.98), (s*20.23, -1.48, -3.16), .57, IRON)
    m.tube((s*19.7, -2.53, -3.22), (s*19.7, -.99, -3.22), .84, SOOT)
    vane = _wing(m, s, 19.5, -1.42, .235,
                 [(16.47, -2.47), (19.68, -4.18), (22.55, -4.62), (30.29, 5.78),
                  (29.12, 6.53), (26.53, 5.67), (17.95, .44)], .89, GOLD)
    vane([(16.91, -2.31), (20.29, -3.95), (29.51, 5.44), (18.8, .7)], OCHRE)
    vane([(20.56, -4.08), (22.36, -4.27), (29.94, 5.68), (29.61, 5.84)], LEMON, .11)
    vane([(17.49, -1.86), (22.91, 1.25), (28.57, 5.76), (18.77, .27)], LEMON, .11)
    vane([(20.1, -.12), (23.16, 1.75), (26.73, 4.31), (22.54, 2.04)], BRASS, .14)
    vane([(22.23, -3.48), (24.92, .17), (28.3, 4.24), (25.05, -.42)], GOLD, .16)
    vane([(19.57, -1.3), (25.24, 2.44), (29.08, 5.42), (21.72, -.3)], GOLD, .15)
    vane([(20.91, -3.87), (21.83, -4), (22.03, -3.72), (21.11, -3.61)], RED, .17)
    vane([(19.43, -2.54), (22.23, -3.69), (29.09, 5.43), (23.38, 1.72)], OCHRE, -.94)
    m.tube((s*19.41, -1.86, -4.05), (s*22.48, -1.13, -4.52), .28, RUBBER, n=8)
    m.tube((s*20.48, -1.58, -4.39), (s*21.82, -1.28, -4.61), .14, CREAM, n=8)


def _yellow_tail(m, s):
    """Split upper stabilizer with a dark gap and a second pivot at the tip."""
    m.tube((s*1.94, 2.36, 10.43), (s*4.08, 2.36, 10.43), 1.07, IRON)
    vane = _wing(m, s, 2.4, 3.01, -.39,
               [(2.25, 8.48), (9.87, 9.62), (10.31, 13.21), (2.25, 15.78)], 1.86, RUBBER)
    vane([(2.56, 8.37), (9.87, 9.58), (10.2, 12.81), (2.56, 15.69)], GOLD, .22, .29)
    vane([(2.68, 9.89), (9.83, 10.61), (10.09, 12.09), (3.25, 13.6)], SOOT, .31)
    vane([(2.65, 8.53), (9.73, 9.68), (9.83, 10.1), (2.65, 9.27)], LEMON, .34)
    for i in range(6):
        u = 3.78+i*.85
        vane([(u, 10.24+.078*i), (u+.33, 10.33+.078*i),
              (u+.33, 13.06-.18*i), (u, 13.11-.18*i)], IRON, .4)
    vane([(2.9, 8.83), (9.5, 9.91), (9.45, 12.54), (2.9, 15.28)], GOLD, -1.93)
    m.tube((s*9.98, -.53, 9.58), (s*9.98, -.53, 13.35), .66, STEEL)
    fin = _wing(m, s, 10, -.06, .96,
              [(9.43, 9.52), (10.27, 9.66), (14.89, 17.92),
               (13.97, 18.42), (9.47, 13.83)], .79, GOLD)
    fin([(9.97, 9.99), (14.63, 17.78), (10.14, 13.56)], OCHRE, .08)
    fin([(10.24, 10.42), (14.26, 17.57), (13.14, 16.76), (10.37, 12.13)], LEMON, .14)
    fin([(9.84, 10.02), (14.23, 17.41), (9.89, 13.52)], OCHRE, -.85)


def yellow(m):
    """Mark 71NB, articulated outriggers in the open racing configuration."""
    _body(m, [(-18.51, .67, -2.43, -1.81), (-16.9, 1.16, -2.63, -.61),
             (-11.6, 2.13, -2.9, 2.04), (-8.97, 2.58, -2.85, 2.13),
             (-7.15, 2.71, -2.84, 2.14)], IRON)
    _body(m, [(-7.63, 2.67, -2.79, 2.13), (-4.37, 2.76, -3.67, 2.13),
             (.6, 2.78, -3.8, 2.13), (3.21, 2.74, -2.94, 3.92),
             (5.8, 2.76, -2.43, 4.41), (12.73, 2.56, -1.32, 4.3),
             (15.8, 2.13, -.88, 3.66)], GOLD)
    _body(m, [(-6.48, 1.65, -4.16, -2.24), (-1.92, 1.52, -4.54, -2.34),
             (5, 1.23, -3.3, -1.16), (14.4, .62, -1.58, .3)], OCHRE)
    _canopy(m, (-8.95, 2.17, 1.71), (.46, 4.96, 1.86), (2.33, 4.91, 1.96), STEEL, REFLEX)
    _body(m, [(2.24, 2.68, 1.61, 4.91), (4.36, 2.57, 2.09, 4.8),
             (6.83, 2.4, 2.61, 4.58)], IRON)
    _astromech(m, 4.85, 3.77, GOLD)
    # Armoured rear engine bay with paired exposed cooling loops.
    m.box((0, 4.32, 10.61), (4.01, .26, 9.42), SOOT)
    for i in range(7):
        m.box((0, 4.51, 10.56+.61*i), (3.78, .26, .38), STEEL if i%2 else IRON)
    for i in range(5):
        m.box((0, .13+.53*i, 15.86), (2.98, .28, .28), RUBBER)
    for s in (-1, 1):
        for u in [.56, 1.42]:
            m.tube((s*u, 4.82, 5.53), (s*u, 5.54, 6.55), .32, STEEL, n=8)
            m.tube((s*u, 5.54, 6.55), (s*u, 5.54, 8.85), .32, IRON, n=8)
            m.tube((s*u, 5.54, 8.85), (s*u, 4.49, 9.92), .32, STEEL, n=8)
        _body(m, [(5.22, .42, 3.78, 4.78), (9.3, .51, 3.49, 4.65),
                 (15.8, .38, 3.46, 5.14)], GOLD, x=s*2.35)
        m.box((s*2.44, 4.98, 13.53), (.22, .31, 5.57), LEMON, rot=(-5, 0, 0))
        m.box((s*.78, 4.99, 1.66), (1.2, .09, .43), GOLD)
        m.panel([(s*.11, 2.2, -8.97), (s*1.32, 2.2, -8.97), (s*.13, 2.12, -11.63)], GOLD)
        m.panel([(s*.13, 2.12, -11.63), (s*.65, 2.12, -11.63), (s*.14, .96, -13.93)], GOLD)
        m.tube((s*.73, -.95, -17.29), (s*1.11, 1.86, -11.86), .085, STEEL, n=6)
        m.panel([(s*1.38, -1.71, -16.13), (s*2.15, .62, -11.78),
                 (s*2.46, .56, -9.6), (s*2.41, -.54, -9.6)], RUBBER)
        m.panel([(s*2.24, 1.38, -11.45), (s*2.72, 1.57, -8.25),
                 (s*2.72, .38, -8.25), (s*2.21, .39, -11.45)], STEEL)
        m.tube((s*2.74, -.45, -7.59), (s*2.84, -.35, 1.41), .12, OCHRE, n=6)
        m.tube((s*2.85, -.35, 1.41), (s*2.74, .65, 12.99), .12, BRASS, n=6)
        # Two hardpoints on the chin, independent of the wing hinges.
        x, y = s*2.58, -1.69
        m.box((s*2.23, -1.47, -11.49), (1.15, 1.33, 3.66), RUBBER)
        _shaft(m, x, y, [(-18.31, -17.36, .19, .3, SOOT), (-17.36, -15.99, .16, .22, GOLD),
               (-15.99, -15.01, .36, .41, IRON), (-15.01, -14.48, .5, .5, GOLD),
               (-14.48, -13.96, .52, .52, SOOT), (-13.96, -12.49, .46, .54, GOLD),
               (-12.49, -10.86, .66, .69, IRON)], n=10)
        m.gun((x, y, -18.34))
        _yellow_outrigger(m, s)
        _yellow_tail(m, s)


# First Order paint is blue-black. The almost white collectors make the
# silhouette readable even with the table lighting switched to its low preset.
BLACK = '#111622'
NAVY = '#252d3e'
GUNMETAL = '#374051'
RIM = '#555f74'
PANEL = '#d9dce6'
PLASMA = '#ff3428'
RUBY = '#971425'


def _tie_wing(m, s):
    contour = [(0, -21.28), (26, -11.6), (26, 11.6), (0, 21.28), (-26, 11.6), (-26, -11.6)]

    def p(x, y, z):
        return (s*x, y, z)

    def stripe(a, b, width, x, depth, tint):
        y, z = a
        h, k = b
        u, v = h-y, k-z
        d = width*.5/(u*u+v*v)**.5
        dy, dz = v*d, -u*d
        m.plate([p(x, y+dy, z+dz), p(x, h+dy, k+dz), p(x, h-dy, k-dz),
                 p(x, y-dy, z-dz)], (s*depth, 0, 0), tint)

    m.plate([p(25.95, y, z) for y, z in contour], (s*1.35, 0, 0), BLACK)
    for i, a in enumerate(contour):
        b = contour[(i+1)%6]
        # Receiver strips occupy six recessed triangular fields on each face.
        for x, sign in [(25.88, -1), (27.37, 1)]:
            def at(u, stretch, offset=0):
                y = (1-u)*a[0]+u*b[0]
                z = (1-u)*a[1]+u*b[1]
                return p(x+offset*sign, y*stretch, z*stretch)
            m.panel([at(.035, .18), at(.035, .954), at(.965, .954), at(.965, .18)],
                    PANEL if i%2 else '#e4e6ec')
            for j in range(1, 16):
                u = .035+j*.0579
                m.panel([at(u-.0035, .18, .044), at(u-.0035, .951, .044),
                         at(u+.0035, .951, .044), at(u+.0035, .18, .044)], '#a5abbc')
            stripe((0, 0), a, 1.27, x, sign*.29, NAVY)
            stripe(a, b, 1.04, x, sign*.25, NAVY)
            stripe((a[0]*.2, a[1]*.2), a, .29, x+sign*.29, sign*.095, RIM)
        # Slightly raised armour castings at all six vertices.
        y, z = a
        m.box(p(26.65, y*.974, z*.974), (2.21, 1.41, 1.43), GUNMETAL)
        m.box(p(27.79, y*.974, z*.974), (.19, .62, .62), RIM)
        m.tube(p(25.05, y*.174, z*.174), p(28.14, y*.174, z*.174),
               .64, GUNMETAL, n=8)
    for start, end, r, r2, col in [(24.4, 25.9, 4.11, 4.95, NAVY),
                                (25.83, 27.54, 4.65, 4.65, BLACK),
                                (27.38, 27.85, 4.33, 4.07, GUNMETAL),
                                (27.81, 28.17, 3.54, 3.39, NAVY),
                                (28.14, 28.31, 2.77, 2.67, BLACK),
                                (28.28, 28.47, 1.87, 1.86, RIM),
                                (28.43, 28.56, 1.34, 1.34, NAVY)]:
        m.tube(p(start, 0, 0), p(end, 0, 0), r, col, r2=r2, n=12)
    for i in range(6):
        a = i*tau/6
        m.tube(p(28, 2.31*sin(a), 2.31*cos(a)),
               p(28.48, 2.31*sin(a), 2.31*cos(a)), .26, STEEL, n=6)


def _strut(m, start, end, r, r2):
    """Octagonal pylon with a ventilated armour strip on the forward face."""
    def ring(x, w):
        return [(x, y*w, z*w) for y, z in [(-.6, .96), (.6, .96), (.92, .51), (.92, -.51),
                                         (.6, -.96), (-.6, -.96), (-.92, -.51), (-.92, .51)]]
    m.loft([ring(start, r), ring(end, r2)], NAVY)
    for s in (-1, 1):
        m.plate([(start, s*r*.91, -r*.48), (end, s*r2*.91, -r2*.48),
                 (end, s*r2*.91, r2*.48), (start, s*r*.91, r*.48)],
                (0, s*.27, 0), GUNMETAL)
        m.plate([(start, -r*.4, s*r*.95), (end, -r2*.4, s*r2*.95),
                 (end, r2*.4, s*r2*.95), (start, r*.4, s*r*.95)],
                (0, 0, s*.28), BLACK)
        for i in range(1, 6):
            u = i/6
            x, radius = start*(1-u)+end*u, r*(1-u)+r2*u
            m.box((x, 0, s*(radius*.95+.32)), (.25, radius*.65, .22), GUNMETAL)
        for u in [.13, .84]:
            x, radius = start*(1-u)+end*u, r*(1-u)+r2*u
            m.box((x, s*(radius*.92+.3), 0), (.62, .27, radius*1.04), RIM)
    for x, radius in [(start, r), (end, r2)]:
        m.loft([ring(x-.33, radius+.41), ring(x+.33, radius+.41)], GUNMETAL)


def _tie_cabin(m, x):
    m.ball((x, 0, 0), (9.42, 9.42, 9.42), BLACK, n=28)
    # Faceted armour follows the pressure hull. Deliberate gaps expose the
    # dark underlayer both between the petals and around the equatorial band.
    def shell(u, v, r):
        a, b = u*tau/16, v*tau/360
        return (x+r*cos(a)*sin(b), r*sin(a)*sin(b), -r*cos(b))
    for i in range(16):
        for v1, v2, col in [(24, 47, GUNMETAL), (48, 81, NAVY), (83, 96, GUNMETAL),
                          (98, 132, NAVY), (134, 154, GUNMETAL)]:
            for lo, hi in [(v1, (v1+v2)/2), ((v1+v2)/2, v2)]:
                m.panel([shell(i+.025, lo, 9.85), shell(i+.975, lo, 9.85),
                         shell(i+.975, hi, 9.85), shell(i+.025, hi, 9.85)], col)
        if i%2==0:
            for a, b in [(28, 42), (54, 76), (106, 127)]:
                m.tube(shell(i+.07, a, 9.91), shell(i+.07, b, 9.91), .104, RIM, n=6)
            m.tube(shell(i+.52, 29, 9.84), shell(i+.52, 29, 10.22), .23, STEEL, n=6)
    # Recessed red navigation window in a silver eight-spoke pressure frame.
    _shaft(m, x, 0, [(-9.45, -8.49, 4.32, 4.77, BLACK), (-9.68, -9.41, 4.12, 4.32, RIM),
                  (-9.83, -9.64, 3.97, 4.04, NAVY), (-9.98, -9.78, 3.69, 3.75, SILVER),
                  (-10.02, -9.94, 3.29, 3.34, RUBY)], n=24)
    for i in range(8):
        a = (i+.5)*tau/8
        def spoke(r, z, b=a):
            return (x+cos(b)*r, sin(b)*r, z)
        m.tube(spoke(1.61, -10.59), spoke(3.43, -10.02), .168, SILVER, n=6)
        m.panel([spoke(1.7, -10.53), spoke(3.27, -10.05),
                 spoke(3.27, -10.05, a+tau/8), spoke(1.7, -10.53, a+tau/8)],
                RUBY if i%3 else '#641227')
        m.tube(spoke(3.91, -9.68), spoke(3.91, -9.92), .134, GUNMETAL, n=6)
    _shaft(m, x, 0, [(-10.68, -10.34, 1.85, 1.88, SILVER), (-10.76, -10.64, 1.46, 1.48, RUBY),
                  (-10.8, -10.74, .94, 1.04, '#c02024')], n=8)
    # Dorsal access hatch and inspection slits.
    for y, r, tint in [(9.08, 4.27, BLACK), (9.43, 4.07, GUNMETAL),
                     (9.74, 3.58, NAVY), (9.91, 2.72, BLACK), (10.1, 2.12, RIM)]:
        m.tube((x, y-.34, 0), (x, y+.16, 0), r, tint, n=16)
    for i in range(8):
        a = i*tau/8
        m.box((x+3.01*sin(a), 9.96, 3.01*cos(a)), (1.42, .25, .71), IRON, rot=(0, 45*i, 0))
    m.box((x, 10.29, 0), (2.59, .23, 1.33), NAVY)
    m.box((x, 10.43, 0), (1.98, .12, .32), STEEL)
    # Octagonal service cover and two small ion exhausts on the stern.
    _shaft(m, x, 0, [(8.17, 9.01, 4.98, 4.77, NAVY), (8.86, 9.33, 4.21, 4.15, RIM),
                  (9.27, 9.65, 3.68, 3.68, BLACK), (9.51, 9.73, 2.55, 2.55, GUNMETAL)], n=8)
    for i in range(7):
        m.box((x, -1.62+.54*i, 9.85), (3.3, .25, .33), BLACK)
    for s in (-1, 1):
        dx = x+s*5.87
        _shaft(m, dx, 0, [(6.63, 8.35, 1.75, 1.64, NAVY), (8.31, 8.59, 1.68, 1.68, RIM)], n=12)
        _jet(m, dx, 0, 9.09, 1.31, PLASMA, '#ffb396')
        m.tube((x+s*4.98, -3.18, -7.11), (x+s*5.37, -3.41, -8.09), .63, BLACK, n=8)
        m.tube((x+s*5.37, -3.41, -8.09), (x+s*5.41, -3.43, -8.21), .34, RUBY, n=8)


def _tie_turret(m, x):
    # The bearings stay on the pylons. Everything inside them pitches about X.
    for s in (-1, 1):
        m.tube((x+s*4.67, 0, 0), (x+s*5.72, 0, 0), 3.7, BLACK, n=16)
        m.tube((x+s*4.92, 0, 0), (x+s*5.25, 0, 0), 3.84, RUBY, n=16)
    m.begin_turret((x, 0, 0))
    m.ball((x, 0, 0), (5.4, 5.67, 5.45), NAVY, n=20)
    for i in range(12):
        a = i*tau/12
        m.box((x, 5.5*cos(a), 5.5*sin(a)), (3.36, .41, 2.56),
              GUNMETAL if i%2 else BLACK, rot=(30*i, 0, 0))
    for s in (-1, 1):
        m.tube((x+s*3.97, 0, 0), (x+s*4.64, 0, 0), 4.09, BLACK, n=16)
        m.tube((x+s*4.33, 0, 0), (x+s*4.58, 0, 0), 4.18, RIM, n=16)
        y = 4.6*s
        _shaft(m, x, y, [(-15.1, -13.75, .41, .53, BLACK), (-13.75, -13.28, .6, .6, RIM),
                      (-13.28, -9.08, .56, .67, GUNMETAL), (-9.08, -7.86, .94, .94, BLACK),
                      (-7.86, -6.61, .91, 1.11, GUNMETAL), (-6.61, -5.34, 1.18, 1.27, NAVY),
                      (-5.34, -4.59, 1.37, 1.37, RIM), (-4.59, -1.32, 1.63, 1.71, BLACK),
                      (-1.32, 2.8, 1.76, 1.52, GUNMETAL), (2.8, 3.39, 1.31, 1.04, BLACK)])
        m.tube((x, y, -15.19), (x, y, -15.07), .26, '#2ba15f', n=10)
        for j in range(3):
            z = -3.9+j*.75
            m.tube((x, y, z), (x, y, z+.25), 1.76, NAVY)
        for side in (-1, 1):
            m.box((x+side*1.31, y, -1.13), (.45, 2.51, 4.51), NAVY)
            m.box((x+side*1.61, y, -1.84), (.19, .74, 2.31), RIM)
        m.gun((x, y, -15.19))
    m.box((x, 0, -5.81), (3.14, 1.41, .4), BLACK)
    for i in range(4):
        m.box((x-1.11+.74*i, 0, -6.09), (.42, .79, .19), PLASMA if i==1 else RUBY)
    m.end_turret()


def heavy(m):
    """Paired white collectors and a port-side, independently rotating gun pod."""
    for s in (-1, 1):
        _tie_wing(m, s)
    _strut(m, -25.23, -20.71, 3.17, 3.39)
    _strut(m, -10.53, -3.65, 3.34, 4.84)
    _strut(m, 9.81, 25.31, 4.96, 3.13)
    _tie_cabin(m, 3.1)
    _tie_turret(m, -15.6)
