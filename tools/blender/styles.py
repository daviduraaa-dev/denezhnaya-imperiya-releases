"""Здания из деталей: перенос src/shared/Architect.lua (47 стилей, которых нет среди моделей Blender).

Координаты внутри стилей — как в исходнике: Y вверх, y — низ детали, фасад смотрит на −Z. Готовая модель
поворачивается на 180° вокруг Y, чтобы фасад, как у всех моделей игры, смотрел на +Z (к тротуару и входу).

Многоэтажки в исходнике тянулись под любую высоту h. Здесь они разрезаны на повторяемые блоки: b — низ,
m — блок этажей, t — верх; у ступенчатого небоскрёба три яруса m, n, o с карнизами c, e.
"""
import math

import numpy as np

SEG = 24  # граней у цилиндра и шара


def rx(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])


def ry(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])


def rz(a):
    c, s = math.cos(a), math.sin(a)
    return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def angles(x, y, z):
    """CFrame.Angles, градусы."""
    return rx(math.radians(x)) @ ry(math.radians(y)) @ rz(math.radians(z))


def flat(faces):
    """Плоские грани: список многоугольников (обход против часовой, если смотреть снаружи)."""
    pos, nrm = [], []
    for f in faces:
        f = np.array(f, float)
        n = np.cross(f[1] - f[0], f[2] - f[0])
        n /= np.linalg.norm(n)
        for k in range(1, len(f) - 1):
            pos += [f[0], f[k], f[k + 1]]
            nrm += [n, n, n]
    return np.array(pos), np.array(nrm)


def cube():
    v = [(x, y, z) for x in (-.5, .5) for y in (-.5, .5) for z in (-.5, .5)]
    return flat([[v[k] for k in f] for f in ((0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3))])


def wedge():  # WedgePart: высокая сторона у +Z
    a, b = [(x, y, z) for x in (-.5,) for y, z in ((-.5, -.5), (-.5, .5), (.5, .5))], [(.5, y, z) for y, z in ((-.5, -.5), (-.5, .5), (.5, .5))]
    return flat([a, b[::-1], [a[0], b[0], b[1], a[1]], [a[1], b[1], b[2], a[2]], [a[2], b[2], b[0], a[0]]])


def cylinder():  # ось вдоль X, диаметр 1
    ring = [(math.cos(math.tau * k / SEG) / 2, math.sin(math.tau * k / SEG) / 2) for k in range(SEG)]
    pos, nrm = flat([[(.5, y, z) for y, z in ring], [(-.5, y, z) for y, z in ring[::-1]]])
    side, sn = [], []
    for k in range(SEG):
        a, b = ring[k], ring[(k + 1) % SEG]
        for x, r in ((-.5, a), (-.5, b), (.5, b), (-.5, a), (.5, b), (.5, a)):
            side.append((x, *r))
            sn.append((0, r[0] * 2, r[1] * 2))
    return np.concatenate([pos, side]), np.concatenate([nrm, sn])


def sphere():
    half = SEG // 2

    def at(i, j):
        t, p = math.pi * i / half, math.tau * j / SEG
        return (math.sin(t) * math.cos(p) / 2, math.cos(t) / 2, math.sin(t) * math.sin(p) / 2)

    pos = []
    for i in range(half):
        for j in range(SEG):
            a, b, c, d = at(i, j), at(i, j + 1), at(i + 1, j + 1), at(i + 1, j)
            if i:
                pos += [a, b, c]
            if i < half - 1:
                pos += [a, c, d]
    pos = np.array(pos)
    return pos, pos * 2


PRIMS = {"box": cube(), "wedge": wedge(), "cyl": cylinder(), "ball": sphere()}


class Kit:
    """Как Kit в Architect.lua, но вместо цвета и материала — ключ (таблица ключей в convert.py)."""

    def __init__(k, w=44, d=44):
        k.w, k.d, k.seg, k.parts, k.lift = w, d, "a", {}, 0.0

    def part(k, key, shape, size, at, rot=np.eye(3)):
        pos, nrm = PRIMS[shape]
        size = np.array(size, float)
        if shape == "cyl":
            size[1] = size[2] = min(size[1], size[2])
        p = (pos * size) @ rot.T + np.array(at, float) + (0, k.lift, 0)
        n = (nrm / size) @ rot.T
        n /= np.linalg.norm(n, axis=1, keepdims=True)
        k.parts.setdefault((k.seg, key), []).append((p, n))

    def box(k, x, y, z, sx, sy, sz, key):
        k.part(key, "box", (sx, sy, sz), (x, y + sy / 2, z))

    def cyl(k, x, y, z, h, d, key):
        k.part(key, "cyl", (h, d, d), (x, y + h / 2, z), rz(math.pi / 2))

    def log(k, x, y, z, length, d, key):
        k.part(key, "cyl", (length, d, d), (x, y, z))

    def ball(k, x, y, z, d, key):
        k.part(key, "ball", (d, d, d), (x, y, z))

    def wedge(k, x, y, z, sx, sy, sz, rot, key):
        k.part(key, "wedge", (sx, sy, sz), (x, y + sy / 2, z), ry(math.radians(rot)))

    def gable(k, x, y, z, sx, sz, h, key):
        k.wedge(x, y, z - sz / 4, sx, h, sz / 2, 0, key)
        k.wedge(x, y, z + sz / 4, sx, h, sz / 2, 180, key)

    def gable_z(k, x, y, z, sx, sz, h, key):
        k.wedge(x - sx / 4, y, z, sz, h, sx / 2, 90, key)
        k.wedge(x + sx / 4, y, z, sz, h, sx / 2, -90, key)

    def tree(k, x, z, s):
        k.cyl(x, 0, z, 8 * s, 1.6 * s, "trunk")
        k.ball(x, 10 * s, z, 8 * s, "crown")

    def car(k, x, z, rot, key, y=0.0):
        r = ry(math.radians(rot))

        def at(*p):
            return np.array((x, y, z)) + r @ np.array(p, float)
        k.part(key, "box", (5.6, 1.6, 11), at(0, 1.6, 0), r)
        k.part(key, "box", (5, 1.6, 6), at(0, 3.2, 0.6), r)
        k.part("carglass", "box", (4.6, 1.3, 0.3), at(0, 3.2, -2.5), r)
        for wx in (-2.7, 2.7):
            for wz in (-3.4, 3.4):
                k.part("tire", "cyl", (1, 2.2, 2.2), at(wx, 1.1, wz), r)

    def truck(k, x, z, rot, key, long=False):
        r, n = ry(math.radians(rot)), 22 if long else 13

        def at(*p):
            return np.array((x, 0, z)) + r @ np.array(p, float)
        k.part(key, "box", (6.4, 4.6, 4.6), at(0, 4, -n / 2 - 1), r)
        k.part("carglass", "box", (5.8, 2, 0.2), at(0, 4.8, -n / 2 - 3.35), r)
        k.part("white", "box", (6.6, 6, n), at(0, 5, 0.5), r)
        k.part(key, "box", (6.7, 1.2, n + 0.1), at(0, 3.4, 0.5), r)
        for wz in (-n / 2 - 1, n / 2 - 2, n / 2 - 5):
            for wx in (-3.2, 3.2):
                k.part("tire", "cyl", (1.2, 2.8, 2.8), at(wx, 1.4, wz), r)


# ------------------------------------------------------------------ многоэтажные
# Функция рисует куски и возвращает стопку: [(кусок, высота, доля повторов или None)]. h куска — до низа следующего.
def floors(k, y0, mid, top, band="glass", tall=0.45, ring=0.0, cap=1.0):
    """Корпус: низ y0, блок этажей mid с лентами окон через 4, верх cap. y внутри куска — от его низа."""
    body = (lambda h: k.cyl(0, 0, 0, h, ring, "wall")) if ring else (lambda h: k.box(0, 0, 0, k.w, h, k.d, "wall"))
    k.seg = "b"
    body(y0)
    k.seg = "m"
    body(mid)
    if band:
        for f in range(int(mid // 4)):
            y, hh = f * 4 + 1.2, 4 * tall
            if ring:
                k.cyl(0, y, 0, hh, ring + 0.6, band)
            else:
                k.box(0, y, 0, k.w + 0.6, hh, k.d + 0.6, band)
    k.seg = "t"
    body(cap)
    return [("b", y0, None), ("m", mid, 1.0), ("t", cap + top, None)]


def panel(k):
    w, d = k.w, k.d
    st = floors(k, 2, 4, 6)
    k.seg = "m"
    k.box(0, 0, -d / 2 - 1.5, w * 0.3, 4, 3, "trim")  # лоджии
    k.seg = "t"
    k.box(0, 1, 0, w + 1, 1.2, d + 1, "roof")
    k.box(w * 0.2, 2.2, d * 0.1, 8, 5, 8, "trim")
    return st


def brick(k):
    st = floors(k, 2, 4, 7)
    k.box(0, 1, 0, k.w + 1.5, 1.5, k.d + 1.5, "trim")
    for s in (-1, 1):
        k.box(s * k.w * 0.3, 2.5, 0, 3, 5, 3, "wall")
    return st


def stalin(k):
    w, d = k.w, k.d
    st = floors(k, 7, 4, 22)
    k.seg = "b"
    k.box(0, 0, 0, w + 1, 6, d + 1, "trim")
    k.seg = "t"
    k.box(0, 1, 0, w + 3, 2, d + 3, "trim")
    k.box(0, 3, 0, w * 0.3, 8, d * 0.3, "wall")
    k.cyl(0, 11, 0, 10, 1.4, "accent")
    return st


def glass(k):
    w, d = k.w, k.d
    st = floors(k, 10, 10, 3, band=None, cap=0.02)
    for seg, h in (("b", 10), ("m", 10)):
        k.seg = seg
        for sx in (-1, 1):
            for sz in (-1, 1):
                k.box(sx * (w / 2 - 1), 0, sz * (d / 2 - 1), 2.4, h, 2.4, "trim")
        if seg == "m":
            k.box(0, 0, 0, w + 0.6, 1, d + 0.6, "trim")
    k.seg = "t"
    k.box(0, 0, 0, w, 1.5, d, "roof")
    return st


def spire(k):
    st = floors(k, 2, 4, 28, band="trim")
    k.box(0, 1, 0, k.w * 0.6, 8, k.d * 0.6, "trim")
    k.cyl(0, 9, 0, 16, 1.6, "accent")
    k.ball(0, 25, 0, 2.6, "glow")
    return st


def setback(k):
    for body, cap, s in (("m", "c", 1.0), ("n", "e", 0.75), ("o", None, 0.5)):
        k.seg = body
        k.box(0, 0, 0, k.w * s, 4, k.d * s, "wall")
        k.box(0, 1.2, 0, k.w * s + 0.6, 1.8, k.d * s + 0.6, "glass")
        if cap:
            k.seg = cap
            k.box(0, 0, 0, k.w * s + 0.5, 0.8, k.d * s + 0.5, "trim")
    return [("m", 4, 0.5), ("c", 0, None), ("n", 4, 0.3), ("e", 0, None), ("o", 4, 0.2)]


def round_(k):
    dia = min(k.w, k.d)
    st = floors(k, 2, 4, 8, ring=dia)
    k.cyl(0, 1, 0, 1.5, dia + 2, "trim")
    k.cyl(0, 2.5, 0, 5, dia * 0.4, "trim")
    return st


def heli(k):
    st = floors(k, 2, 4, 3)
    dia = min(k.w, k.d) * 0.8
    k.cyl(0, 1, 0, 1, dia, "roof")
    k.cyl(0, 2, 0, 0.2, dia * 0.9, "accent")
    k.cyl(0, 2.1, 0, 0.2, dia * 0.8, "roof")
    for x in (-3, 3):
        k.box(x, 2.2, 0, 1.5, 0.2, 9, "accent")
    k.box(0, 2.2, 0, 6, 0.2, 1.5, "accent")
    return st


def stripes(k):
    w, d = k.w, k.d
    st = floors(k, 2, 4, 3)
    for seg, h in (("b", 2), ("m", 4), ("t", 1)):
        k.seg = seg
        k.box(-w / 4, 0, -d / 2 - 0.4, 4, h, 1, "accent")
        k.box(w / 4, 0, d / 2 + 0.4, 4, h, 1, "accent")
        k.box(w / 2 + 0.4, 0, -d / 4, 1, h, 4, "accent")
        k.box(-w / 2 - 0.4, 0, d / 4, 1, h, 4, "accent")
    k.box(0, 1, 0, w + 1, 1.2, d + 1, "accent")
    return st


def loft(k):
    w, d = k.w, k.d
    st = floors(k, 2, 4, 17, tall=0.65)
    k.box(0, 1, 0, w + 1, 1.5, d + 1, "trim")
    k.box(w * 0.2, 2.5, d * 0.2, 7, 4, 7, "trim")
    k.cyl(w * 0.2, 6.5, d * 0.2, 8, 9, "tank")
    k.wedge(w * 0.2, 14.5, d * 0.2, 9, 3, 9, 0, "trim")
    return st


def dome(k):
    dia = min(k.w, k.d) * 0.6
    st = floors(k, 2, 4, 5.5 + dia / 2)
    k.box(0, 1, 0, k.w + 2, 1.5, k.d + 2, "trim")
    k.cyl(0, 2.5, 0, 4, dia, "wall")
    k.ball(0, 6.5, 0, dia, "accent")
    return st


def garden(k):
    w, d = k.w, k.d
    st = floors(k, 8, 8, 12)
    k.seg = "b"
    for y in (3.2, 7.2):  # окна первых двух этажей
        k.box(0, y - 0.2, 0, w + 0.6, 1.8 if y < 7 else 0.8, d + 0.6, "glass")
    k.seg = "m"
    k.box(0, 0, 0, w + 4, 1, d + 4, "trim")
    k.seg = "t"
    k.box(0, 1, 0, w, 1, d, "trim")
    k.lift = 2.0
    k.tree(-w / 4, -d / 4, 0.8)
    k.tree(w / 4, d / 4, 0.7)
    k.lift = 0.0
    return st


# ------------------------------------------------------------------ малоэтажные: возвращают высоту верха
def townhouses(k):
    uw, d = k.w / 3, k.d
    for i, key in ((-1, "wall"), (0, "walla"), (1, "wallb")):
        k.box(i * uw, 0, 0, uw - 1, 11, d * 0.55, key)
        k.gable(i * uw, 11, 0, uw - 0.5, d * 0.55 + 1, 6, "roof")
        k.box(i * uw, 0, -d * 0.275 - 0.3, 3, 6, 0.6, "trim")
    return 18


def cottage(k):
    k.box(0, 0, 0, 26, 10, 20, "wall")
    k.gable(0, 10, 0, 28, 22, 7, "roof")
    k.box(8, 12, 3, 3, 7, 3, "flue")
    k.box(0, 0, -10.3, 4, 7, 0.6, "entry")
    k.tree(-k.w / 2 + 6, -k.d / 2 + 6, 1)
    return 18


def wooden(k):
    k.box(0, 0, 0, 24, 9, 18, "wall")
    k.gable(0, 9, 0, 26, 20, 7, "roof")
    k.box(0, 0, -11.5, 12, 0.8, 5, "wall")
    for x in (-5, 5):
        k.box(x, 0.8, -13.5, 0.8, 7, 0.8, "wall")
    return 17


def mansard(k):
    k.box(0, 0, 0, 24, 8, 20, "wall")
    k.gable(0, 8, 0, 25, 21, 11, "roof")
    k.box(0, 10, -6, 6, 5, 5, "wall")
    k.wedge(0, 15, -6, 7, 2, 6, 0, "roof")
    return 21


def villa(k):
    k.box(-4, 0, 2, 30, 9, 18, "wall")
    k.box(6, 9, -2, 18, 8, 16, "wall")
    k.box(-4, 1, -7.2, 26, 5, 0.6, "glass")
    k.box(6, 10, -10.2, 14, 5, 0.6, "glass")
    k.box(6, 17, -2, 20, 0.8, 18, "trim")
    k.box(-8, 0, -18, 16, 0.6, 8, "pool")
    return 20


def mansion(k):
    k.box(0, 0, 0, 34, 1, 24, "trim")
    k.box(0, 1, 2, 32, 13, 20, "wall")
    for i in (-1.5, -0.5, 0.5, 1.5):
        k.cyl(i * 5, 1, -10.5, 13, 2, "trim")
    k.box(0, 14, -10.5, 22, 1.2, 4, "trim")
    k.gable_z(0, 15.2, -10.5, 22, 4, 5, "trim")
    k.box(0, 14, 2, 33, 1.5, 21, "roof")
    return 21


def terracotta(k):
    k.box(0, 0, 0, 26, 11, 20, "wall")
    k.gable(0, 11, 0, 28, 22, 6, "roof")
    for x in (-7, 7):
        k.box(x, 3, -10.3, 4, 5, 0.6, "glass")
    return 18


def ecohouse(k):
    k.box(0, 0, 0, 24, 9, 18, "wall")
    k.gable(0, 9, 0, 26, 20, 6, "roof")
    k.part("solar", "box", (10, 0.4, 6), (0, 13, -3), angles(-31, 0, 0))
    return 16


# ------------------------------------------------------------------ предприятия
def farm_barn(k):
    k.box(-6, 0, 0, 26, 14, 18, "wall")
    k.gable(-6, 14, 0, 27, 19, 7, "roof")
    k.box(-6, 0, -9.3, 8, 10, 0.6, "trim")
    k.cyl(16, 0, 0, 22, 9, "steel")
    k.ball(16, 22, 0, 9, "shed")
    return 27


def farm_green(k):
    for i in (-1, 0, 1):
        k.box(i * 15, 0, 0, 12, 7, 34, "pane")
        k.gable_z(i * 15, 7, 0, 12, 34, 4, "wall")
    k.box(0, 0, 22, 10, 6, 6, "trim")
    return 12


def farm_modern(k):
    k.box(-6, 0, 0, 30, 8, 22, "wall")
    k.log(-6, 8, 0, 29.9, 18, "accent")  # в исходнике 30: торец совпадал со стеной и рябил
    k.cyl(16, 0, -7, 20, 8, "wall")
    k.cyl(16, 0, 7, 16, 8, "wall")
    k.ball(16, 20, -7, 8, "accent")
    return 24


def wood_mill(k):
    k.box(-8, 0, 0, 26, 10, 18, "wall")
    k.gable(-8, 10, 0, 27, 19, 6, "roof")
    for i in range(3):
        k.log(14, 1.5 + i * 2.6, -4, 14, 2.6, "loga")
        k.log(14, 1.5 + i * 2.6, -1, 14, 2.6, "logb")
    return 17


def wood_hangar(k):
    k.box(0, 0, 4, 34, 12, 22, "wall")
    k.gable(0, 12, 4, 35, 23, 4, "roof")
    for x in (-12, 12):
        k.box(x, 0, -14, 1.5, 14, 1.5, "crane")
    k.box(0, 14, -14, 26, 1.5, 1.5, "crane")
    for i in range(2):
        k.log(0, 1.5 + i * 2.6, -14, 18, 2.6, "loga")
    return 19


def wood_hut(k):
    k.box(-6, 0, 0, 18, 9, 14, "wall")
    k.gable(-6, 9, 0, 19, 15, 6, "moss")
    for i in range(4):
        k.log(12, 1.3 + i * 2.4, 6 - i % 2, 12, 2.4, "logb")
    k.tree(14, -12, 1.2)
    k.tree(-18, -14, 1)
    return 16


def mine_head(k):
    k.box(-8, 0, 6, 24, 10, 18, "wall")
    k.box(-8, 10, 6, 25, 1, 19, "roof")
    for x in (8, 16):
        k.box(x, 0, -8, 1.6, 30, 1.6, "accent")
    k.box(12, 28, -8, 10, 1.6, 1.6, "accent")
    k.part("gear", "cyl", (1, 8, 8), (12, 31, -8))
    return 36


def mine_plant(k):
    k.box(-6, 0, 0, 28, 16, 20, "wall")
    k.box(-6, 16, 0, 29, 1, 21, "roof")
    k.part("gear", "box", (3, 1, 26), (14, 9, -6), angles(25, 0, 0))
    k.wedge(16, 0, 12, 10, 8, 10, 0, "ore")
    return 22


def mine_adit(k):
    k.ball(0, 2, 6, 34, "wall")
    k.box(0, 0, -10, 10, 10, 4, "hole")
    for x in (-5, 5):
        k.box(x, 0, -12, 1.5, 11, 1.5, "loga")
    k.box(0, 10, -12, 12, 1.5, 1.5, "loga")
    k.box(0, 0, -20, 4, 0.4, 16, "rail")
    return 21


def q_pit(k):
    for i, key in enumerate(("wall", "wallc", "walld")):
        k.box(0, i * 2.5, 0, 52 - i * 12, 2.5, 52 - i * 12, key)
    k.box(4, 7.5, 0, 8, 4, 5, "accent")
    k.box(4, 11.5, 0, 4, 3, 4, "accent")
    k.part("accent", "box", (10, 1, 1), (10, 13, 0), angles(0, 0, -25))
    return 16


def q_crusher(k):
    k.box(-10, 0, 0, 14, 18, 14, "wall")
    k.wedge(-10, 18, 0, 14, 6, 14, 0, "roof")
    k.ball(12, -4, 6, 20, "accent")
    k.part("gear", "box", (3, 1, 22), (2, 10, 6), angles(0, 90, -20))
    return 26


def q_belt(k):
    for sx in (-1, 1):
        for sz in (-1, 1):
            k.box(-10 + sx * 4, 0, sz * 4, 1.2, 8, 1.2, "rail")
    k.cyl(-10, 8, 0, 14, 12, "wall")
    k.wedge(-10, 22, 0, 12, 3, 12, 0, "roof")
    k.part("gear", "box", (30, 1, 3), (6, 12, 0), angles(0, 0, -20))
    k.ball(20, -5, 0, 18, "accent")
    return 25


def f_brick(k):
    k.box(0, 0, 4, 38, 14, 26, "wall")
    for i in (-1, 0, 1):
        k.wedge(i * 12.6, 14, 4, 26, 6, 12.6, 90, "roof")
    k.cyl(-12, 0, -14, 34, 4, "wall")
    k.cyl(-4, 0, -14, 28, 4, "wall")
    k.cyl(-12, 34, -14, 1, 4.6, "soot")
    return 36


def f_hangar(k):
    k.box(0, 0, 0, 40, 8, 30, "wall")
    k.part("wall", "cyl", (30, 26, 26), (0, 8, 0), angles(0, 90, 0))
    k.box(0, 0, -15.3, 14, 10, 0.8, "accent")
    return 22


def f_modern(k):
    k.box(0, 0, 2, 40, 14, 28, "wall")
    k.box(0, 2, -12.4, 36, 9, 0.6, "glass")
    k.box(0, 12, -12.5, 40, 2, 0.6, "accent")
    for x in (-10, 8):
        k.box(x, 14, 6, 8, 4, 8, "trim")
    k.cyl(16, 14, -4, 10, 3, "trim")
    return 24


def s_corner(k):
    k.box(0, 0, 4, 30, 11, 22, "wall")
    k.box(0, 1, -7.3, 22, 6, 0.6, "glass")
    k.wedge(0, 7.5, -9.5, 28, 2.5, 5, 0, "awning")
    k.box(0, 11, -7.05, 16, 3, 1, "accent")  # в исходнике -7: вывеска совпадала с краем крыши
    k.box(0, 11, 4, 31, 1, 23, "roof")
    return 16


def s_super(k):
    k.box(0, 0, 4, 46, 11, 34, "wall")
    k.box(0, 0.5, -13.3, 40, 8, 0.6, "glass")
    k.box(0, 11, -12.5, 46, 3, 1.5, "accent")
    k.box(0, 11, 4, 47, 1, 35, "roof")
    return 16


def s_boutique(k):
    k.box(0, 0, 3, 26, 13, 22, "wall")
    k.box(0, 1, -8.3, 18, 9, 0.6, "glass")
    for x in (-10, 10):
        k.cyl(x, 0, -9.5, 13, 2, "wall")
    k.box(0, 13, 3, 27, 1.5, 23, "accent")
    return 17


def log_depot(k):
    k.box(0, 0, 8, 44, 13, 24, "wall")
    k.box(0, 13, 8, 45, 1.2, 25, "accent")
    for x in (-14, 0, 14):
        k.box(x, 0, -4.3, 11, 10, 0.5, "gate")
        k.box(x, 10.4, -4.4, 11, 1, 0.3, "glow")
    k.box(0, 0, -14, 46, 0.3, 18, "asphalt")
    k.truck(-12, -14, 90, "carorange")
    k.truck(12, -16, 90, "carblue")
    return 17


def log_hub(k):
    k.box(0, 0, 6, 46, 15, 28, "wall")
    k.box(0, 15, 6, 47, 1, 29, "roof")
    k.box(0, 0, -9, 46, 3, 3, "dock")
    for x in (-16, -5.5, 5, 15.5):
        k.box(x, 3, -7.9, 8, 8, 0.5, "gate")
        k.box(x, 11.3, -8, 8, 0.6, 0.4, "glow")
    k.truck(-5.5, -19, 0, "carred", True)
    k.truck(15.5, -17, 0, "cargreen")
    return 19


def log_yard(k):
    k.box(-14, 0, 14, 16, 9, 14, "wall")
    k.box(-14, 1.5, 6.8, 12, 5, 0.5, "glass")
    k.box(-14, 9, 14, 17, 2.4, 15, "accent")
    k.box(4, 0, -2, 38, 0.3, 40, "asphalt")
    for x, key in ((-2, "carorange"), (8, "carblue"), (18, "carred")):
        k.truck(x, -4, 0, key, True)
    k.box(-22, 0, -20, 0.6, 14, 0.6, "rail")
    k.box(-22, 14, -20, 3, 1.5, 3, "light")
    return 14


def gas_canopy(k):
    k.box(0, 0, 14, 22, 9, 14, "wall")
    k.box(0, 1, 6.7, 14, 5.5, 0.5, "glass")
    k.box(0, 9, 14, 23, 1, 15, "accent")
    for x in (-9, 9):
        for z in (-14, -2):
            k.box(x, 0, z, 1.2, 12, 1.2, "wall")
    k.box(0, 12, -8, 26, 1.6, 18, "roof")
    k.box(0, 12.2, -8, 26.4, 1.1, 18.4, "glow")
    for x in (-5, 5):
        k.box(x, 0, -8, 2.4, 5, 1.6, "accent")
        k.box(x, 3.4, -8.85, 1.6, 1, 0.1, "dark")
    k.box(0, 0, -8, 22, 0.3, 14, "asphalt")
    k.box(-20, 0, -18, 1, 16, 1, "rail")
    k.box(-20, 12, -18, 6, 8, 1.2, "accent")
    k.box(-20, 13, -18.7, 4.6, 5, 0.2, "sign")
    k.car(5, -15, 0, "carblue")
    return 20


def gas_eco(k):
    k.box(8, 0, 14, 18, 8, 12, "wall")
    k.box(8, 1, 7.7, 12, 5, 0.5, "glass")
    k.box(-2, 11, -6, 30, 1, 20, "roof")
    for x in (-14, 10):
        k.cyl(x, 0, -6, 11, 1.4, "loga")
    for x in (-8, 0, 8):
        k.box(x, 0, -6, 2.2, 5, 1.6, "accent")
    k.box(-2, 11.9, -6, 22, 0.3, 14, "solar")
    k.car(-8, -16, 0, "carwhite")
    return 16


def gas_retro(k):
    k.box(0, 0, 12, 20, 9, 14, "wall")
    k.gable(0, 9, 12, 21, 15, 5, "roof")
    k.box(0, 1, 4.7, 8, 6, 0.5, "glass")
    k.box(0, 0, -6, 18, 0.3, 12, "asphalt")
    for x in (-6, 0, 6):
        k.cyl(x, 0, -6, 6, 2.2, "accent")
        k.ball(x, 7, -6, 2.4, "bulb")
    k.cyl(-16, 0, -14, 14, 0.8, "rail")
    k.log(-16, 15, -14, 1, 6, "accent")
    k.car(8, -16, 15, "carred")
    return 16


def car_garage(k):
    k.box(-8, 0, 6, 28, 12, 26, "wall")
    k.box(-8, 0.5, -7.3, 26, 10, 0.5, "glass")
    k.box(14, 0, 8, 16, 9, 22, "shed")
    k.box(14, 0, -3.3, 12, 7, 0.4, "gate")
    k.box(-8, 12, -7, 20, 3, 1, "glow")
    k.car(-14, 2, 30, "carblack", 0.1)
    k.car(-2, 4, -25, "carred", 0.1)
    k.car(14, -14, 0, "carblue")
    return 16


def car_show(k):
    k.box(0, 0, 4, 44, 0.6, 32, "marble")
    k.box(0, 0.6, 15, 44, 13, 6, "wall")
    k.box(0, 0.6, -11.7, 44, 12, 0.5, "glass")
    for x in (-21.7, 21.7):
        k.box(x, 0.6, 2, 0.5, 12, 27, "glass")
    k.box(0, 12.6, 4, 45, 1.2, 33, "wall")
    k.box(0, 13.8, -11, 24, 3.5, 1, "glow")
    k.car(-12, 0, 30, "carred", 0.6)
    k.car(0, 4, -20, "carblack", 0.6)
    k.car(12, 0, 25, "carwhite", 0.6)
    k.car(-14, -20, 90, "carblue")
    k.car(14, -20, 90, "caryellow")
    return 18


def car_lot(k):
    k.box(0, 0, 14, 30, 11, 12, "wall")
    k.box(0, 1, 7.7, 26, 8, 0.5, "glass")
    k.box(0, 11, 8, 30, 2.5, 1, "glow")
    k.box(0, 0, -6, 46, 0.3, 26, "asphalt")
    for i, key in enumerate(("carred", "carblack", "carwhite", "carblue", "cargreen", "caryellow")):
        k.car(-17 + (i % 3) * 17, -1 if i < 3 else -13, 0, key)
    for x in (-22, 22):
        k.box(x, 0, -19, 0.4, 10, 0.4, "steel")
        k.box(x + 1.5, 7, -19, 3, 2, 0.1, "awning")
    return 16


def car_plant(k):
    k.box(0, 0, 6, 46, 15, 30, "wall")
    for i in range(-2, 3):
        k.wedge(i * 9.2, 15, 6, 30, 5, 9.2, 90, "roof")
    k.box(0, 11, -9.3, 46, 2.5, 0.6, "accent")
    k.box(-12, 0, -9.3, 12, 10, 0.6, "gate")
    k.box(12, 2, -9.3, 16, 6, 0.6, "glass")
    for x, key in ((-14, "carred"), (-2, "carwhite"), (10, "carblack")):
        k.car(x, -18, 90, key)
    return 22


# ------------------------------------------------------------------ таблица: имя, цвета стен, отличия палитры
BASE = dict(wall=(220, 216, 205), wallMat="Concrete", trim=(160, 160, 165), trimMat="Concrete",
            roof=(85, 85, 92), roofMat="Slate", glass=(60, 95, 130), accent=(200, 80, 60))


def S(fn, name, walls=None, mats=None, w=44, d=44, **pal):
    """mats — материал, который стиль задаёт сам и который скин не меняет (в Architect.lua он записан у детали)."""
    return dict(fn=fn, name=name, walls=walls, mats=mats or {}, w=w, d=d, pal={**BASE, **pal})


TALL = {
    "panel": S(panel, "Панельная многоэтажка", [(225, 222, 212), (205, 215, 225), (230, 215, 190)]),
    "brick": S(brick, "Кирпичный дом", [(150, 75, 55), (170, 95, 70), (130, 70, 60)], wallMat="Brick", trim=(235, 230, 220)),
    "stalin": S(stalin, "Дом с башенкой", [(225, 205, 165), (215, 190, 150)], {"accent": "Metal"},
                wallMat="Limestone", trim=(245, 240, 225), trimMat="Limestone", accent=(200, 170, 60)),
    "glass": S(glass, "Стеклянная башня", [(70, 110, 150), (80, 130, 140), (60, 80, 110)], {"wall": "Glass", "trim": "Metal"}),
    "spire": S(spire, "Башня со шпилем", [(90, 120, 160), (110, 110, 130)], {"wall": "Glass", "trim": "Metal", "accent": "Metal"}, accent=(220, 200, 120)),
    "setback": S(setback, "Ступенчатый небоскрёб", [(200, 195, 185), (180, 185, 195)]),
    "round": S(round_, "Круглая башня", [(230, 230, 235), (200, 220, 230)]),
    "heli": S(heli, "Высотка с вертолётной площадкой", [(150, 155, 160), (120, 125, 135)], accent=(240, 200, 40)),
    "stripes": S(stripes, "Двухцветная башня", [(235, 235, 230), (215, 220, 225)], accent=(220, 110, 60)),
    "loft": S(loft, "Лофт с водонапорным баком", [(105, 60, 50), (90, 70, 60)], wallMat="Brick", trim=(40, 40, 45), trimMat="Metal"),
    "dome": S(dome, "Дом с куполом", [(235, 225, 205), (225, 235, 220)], {"accent": "Metal"}, wallMat="Plaster", accent=(70, 140, 120)),
    "garden": S(garden, "Эко-башня с террасами", [(210, 200, 185), (190, 175, 155)], wallMat="WoodPlanks", trim=(90, 150, 70), trimMat="Grass"),
}
# застройка «midrise» в World.lua ставит эти стили на пятно 50×36: отдельные модели с окончанием w
for _id in ("panel", "brick", "stalin", "loft", "dome", "garden"):
    TALL[_id + "w"] = dict(TALL[_id], w=50, d=36)

LOW = {
    "townhouses": S(townhouses, "Таунхаусы", [(230, 200, 170), (200, 220, 200), (220, 190, 200)], {"trim": "Wood"}, 56, 56, wallMat="Plaster", roof=(120, 60, 50)),
    "cottage": S(cottage, "Коттедж", [(240, 235, 220), (220, 200, 170), (200, 210, 230)], None, 56, 56, wallMat="Plaster", roof=(110, 55, 45)),
    "wooden": S(wooden, "Деревянный дом", [(160, 115, 75), (140, 100, 65)], wallMat="WoodPlanks", roof=(70, 75, 80)),
    "mansard": S(mansard, "Дом с мансардой", [(235, 225, 210), (210, 225, 215)], wallMat="Plaster", roof=(60, 70, 90)),
    "villa": S(villa, "Современная вилла", [(245, 245, 245), (235, 235, 230)], trim=(60, 60, 65), trimMat="Wood"),
    "mansion": S(mansion, "Мраморный особняк", [(240, 238, 232), (230, 225, 215)], wallMat="Marble", trim=(250, 250, 248), trimMat="Marble", roof=(120, 120, 125)),
    "terracotta": S(terracotta, "Дом под черепицей", [(240, 225, 195), (235, 210, 180)], wallMat="Plaster", roof=(190, 90, 50)),
    "ecohouse": S(ecohouse, "Эко-дом", [(170, 130, 90), (150, 120, 90)], wallMat="WoodPlanks", roof=(90, 150, 70), roofMat="Grass"),
}
WORK = {
    "farm_barn": S(farm_barn, "Красный амбар", None, {"trim": "Wood"}, wall=(160, 50, 40), wallMat="WoodPlanks", roof=(70, 70, 75)),
    "farm_green": S(farm_green, "Теплицы", None, {"wall": "Glass"}, wall=(200, 230, 220)),
    "farm_modern": S(farm_modern, "Агрокомплекс", None, {"accent": "Metal"}, wall=(200, 205, 210), wallMat="Metal", accent=(60, 140, 70)),
    "wood_mill": S(wood_mill, "Лесопилка", wall=(150, 110, 70), wallMat="WoodPlanks"),
    "wood_hangar": S(wood_hangar, "Склад древесины", wall=(120, 130, 120), wallMat="CorrodedMetal"),
    "wood_hut": S(wood_hut, "Кордон лесника", wall=(120, 85, 55), wallMat="Wood"),
    "mine_head": S(mine_head, "Копёр", None, {"accent": "Metal"}, wall=(170, 165, 155), accent=(170, 50, 40)),
    "mine_plant": S(mine_plant, "Обогатительная фабрика", wall=(140, 140, 135)),
    "mine_adit": S(mine_adit, "Штольня", wall=(110, 105, 100), wallMat="Slate"),
    "q_pit": S(q_pit, "Ступенчатый карьер", None, {"accent": "Metal"}, wall=(170, 160, 140), wallMat="Slate", accent=(230, 180, 30)),
    "q_crusher": S(q_crusher, "Дробильный узел", None, {"accent": "Sand"}, wall=(150, 150, 145), wallMat="Metal", accent=(220, 200, 150)),
    "q_belt": S(q_belt, "Конвейер и бункер", None, {"accent": "Sand"}, wall=(180, 175, 165), accent=(200, 170, 120)),
    "f_brick": S(f_brick, "Кирпичный цех", wall=(150, 75, 55), wallMat="Brick"),
    "f_hangar": S(f_hangar, "Металлический ангар", None, {"accent": "Metal"}, wall=(170, 175, 180), wallMat="CorrodedMetal"),
    "f_modern": S(f_modern, "Стеклянный завод", None, {"trim": "Metal"}, wall=(240, 240, 242), accent=(40, 120, 200)),
    "s_corner": S(s_corner, "Магазинчик с маркизой", wall=(235, 220, 190), wallMat="Plaster", accent=(200, 60, 60)),
    "s_super": S(s_super, "Супермаркет", wall=(230, 232, 235), accent=(40, 160, 90)),
    "s_boutique": S(s_boutique, "Бутик", None, {"accent": "Metal"}, wall=(240, 238, 232), wallMat="Marble", accent=(210, 170, 60)),
    "log_depot": S(log_depot, "Гараж автопарка", None, {"wall": "Metal"}, wall=(200, 205, 210), accent=(230, 150, 40)),
    "log_hub": S(log_hub, "Склад с доками", None, {"wall": "CorrodedMetal"}, wall=(150, 160, 175), accent=(240, 200, 40)),
    "log_yard": S(log_yard, "Стоянка фур", None, {"wall": "SmoothPlastic"}, wall=(235, 235, 235), accent=(40, 120, 220)),
    "gas_canopy": S(gas_canopy, "Заправка под навесом", None, {"wall": "SmoothPlastic", "roof": "SmoothPlastic"}, wall=(240, 240, 240), accent=(220, 50, 40), roof=(245, 245, 245)),
    "gas_eco": S(gas_eco, "Эко-заправка", None, {"wall": "WoodPlanks", "roof": "Grass"}, wall=(225, 235, 225), accent=(60, 170, 90), roof=(70, 160, 90)),
    "gas_retro": S(gas_retro, "Ретро-заправка", None, {"wall": "Plaster", "roof": "SmoothPlastic"}, wall=(250, 235, 200), accent=(40, 150, 170), roof=(200, 60, 50)),
    "car_garage": S(car_garage, "Дилерский центр с мастерской", None, {"wall": "SmoothPlastic"}, wall=(235, 235, 235), accent=(200, 30, 40)),
    "car_show": S(car_show, "Стеклянный автосалон", None, {"wall": "SmoothPlastic"}, wall=(235, 236, 240), accent=(30, 90, 200)),
    "car_lot": S(car_lot, "Автосалон со стоянкой", None, {"wall": "Metal"}, wall=(60, 62, 70), accent=(230, 170, 30)),
    "car_plant": S(car_plant, "Конвейерный автозавод", None, {"wall": "Metal"}, wall=(210, 214, 220), accent=(30, 90, 200)),
}


def build(style):
    """{(кусок, ключ): (pos, nrm)} и стопка кусков [(кусок, высота, доля)]; фасад повёрнут на +Z."""
    k = Kit(style["w"], style["d"])
    res = style["fn"](k)
    parts = {}
    for at, list_ in k.parts.items():
        p, n = (np.concatenate([x[j] for x in list_]) for j in (0, 1))
        parts[at] = (p * (-1, 1, -1), n * (-1, 1, -1))
    return parts, res if isinstance(res, list) else [("a", res, None)]
