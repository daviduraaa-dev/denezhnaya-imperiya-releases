"""Упрощённые модели для дальних зданий.

Здание собрано из сотен отдельных замкнутых тел (коробки окон, рамы, трубы), поэтому обычное «схлопывание рёбер» его
портит. Здесь каждое тело («остров») упрощается само:
  lod1 — силуэт и окна на месте: мелочь убрана, у окон и рам осталась одна лицевая грань, спрятанные внутри стен грани
         выброшены, круглое огрублено;
  lod2 — только объём: окна и рамы стен не рисуются, стена красится смесью «facade» (доли цветов считаются по площади).
Весь кусок здания (a, b, m, t) — один меш: ключ материала записан в развёртке (номер цвета в палитре).
"""
import math

import bmesh
import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

# не рисуются вдали: контур, закрытые веки, блики
SKIP = ("ink", "lid", "lash", "spark")
# тонкие стержни этих ключей — силуэт вышек и кранов, остаются и в lod2
FRAME = {"metal", "steel", "crane", "accent", "rust", "wood", "gear", "rail", "Metal", "Bark"}
FACADE = {"glass", "trim", "accent", "dark", "white", "light"}


class Island:
    def __init__(s, key, pos, tri, smooth):
        s.key, s.pos, s.tri, s.smooth = key, pos, tri, smooth
        s.size = pos.max(0) - pos.min(0)
        s.diag = float(np.linalg.norm(s.size))


def face_normals(pos, tri):
    a, b, c = pos[tri[:, 0]], pos[tri[:, 1]], pos[tri[:, 2]]
    n = np.cross(b - a, c - a)
    area = np.linalg.norm(n, axis=1)
    return n / np.maximum(area, 1e-12)[:, None], area / 2


def soft_normals(pos, tri):
    """Нормали углов: усредняются соседние грани с изломом меньше 50°, торцы цилиндров остаются чёткими."""
    n, area = face_normals(pos, tri)
    around = {}
    for f, t in enumerate(tri.tolist()):
        for v in t:
            around.setdefault(v, []).append(f)
    out = np.empty((len(tri) * 3, 3))
    for f, t in enumerate(tri.tolist()):
        for k, v in enumerate(t):
            near = np.array(around[v])
            near = near[n[near] @ n[f] > 0.64]
            s = (n[near] * area[near][:, None]).sum(0)
            size = np.linalg.norm(s)
            out[f * 3 + k] = s / size if size > 1e-12 else n[f]
    return out


def islands(key, pos, nrm, tri):
    """Разобрать меш на связные тела (вершины сшиваются по положению)."""
    _, inv = np.unique(np.round(pos, 3) + 0.0, axis=0, return_inverse=True)
    inv = inv.reshape(-1)
    parent = list(range(inv.max() + 1))

    def find(x):
        while parent[x] != x:
            parent[x] = parent[parent[x]]
            x = parent[x]
        return x

    for a, b, c in inv[tri].tolist():
        a, b, c = find(a), find(b), find(c)
        parent[b] = a
        parent[find(c)] = a
    root = np.array([find(x) for x in inv[tri][:, 0].tolist()])
    fn, _ = face_normals(pos, tri)
    soft = (np.einsum("ij,ikj->ik", fn, nrm[tri]).min(1) < 0.999)
    out = []
    order = np.argsort(root, kind="stable")
    for part in np.split(order, np.flatnonzero(np.diff(root[order])) + 1):
        welded = inv[tri[part]]
        ids, local = np.unique(welded, return_inverse=True)
        p = np.zeros((len(ids), 3))
        p[local.reshape(-1)] = pos[tri[part]].reshape(-1, 3)
        t = local.reshape(-1, 3)
        t = t[(t[:, 0] != t[:, 1]) & (t[:, 1] != t[:, 2]) & (t[:, 0] != t[:, 2])]
        if len(t):
            out.append(Island(key, p, t, bool(soft[part].mean() > 0.3)))
    return out


def volume(i):
    a, b, c = (i.pos[i.tri[:, k]] - i.pos.mean(0) for k in range(3))
    return float(np.einsum("ij,ij->i", a, np.cross(b, c)).sum() / 6)


def decimate(i, target):
    if len(i.tri) <= target:
        return i
    me = bpy.data.meshes.new("lod")
    me.from_pydata(i.pos.tolist(), [], i.tri.tolist())
    ob = bpy.data.objects.new("lod", me)
    bpy.context.scene.collection.objects.link(ob)
    mod = ob.modifiers.new("d", "DECIMATE")
    mod.ratio = target / len(i.tri)
    mod.use_collapse_triangulate = True
    ev = ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh()
    ev.calc_loop_triangles()
    pos = np.array([v.co for v in ev.vertices], float).reshape(-1, 3)
    tri = np.array([t.vertices for t in ev.loop_triangles], int).reshape(-1, 3)
    bpy.data.objects.remove(ob)
    bpy.data.meshes.remove(me)
    if not len(tri):
        return i
    used, local = np.unique(tri, return_inverse=True)
    return Island(i.key, pos[used], local.reshape(-1, 3), i.smooth)


def hull(pos):
    bm = bmesh.new()
    for p in pos:
        bm.verts.new(p)
    res = bmesh.ops.convex_hull(bm, input=bm.verts, use_existing_faces=False)
    drop = {v for k in ("geom_interior", "geom_unused") for v in res[k] if isinstance(v, bmesh.types.BMVert)}
    for v in drop:
        bm.verts.remove(v)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.verts.index_update()
    p = np.array([v.co for v in bm.verts], float).reshape(-1, 3)
    t = np.array([[v.index for v in f.verts] for f in bm.faces], int).reshape(-1, 3)
    bm.free()
    return p, t


def spin(i, most, rings):
    """Тело вращения (цилиндр, бутылка, кольцо, купол, колонна): меньше граней вокруг оси, профиль прежний.

    Оставшиеся углы отсчитываются от общей сетки, а не от вершины тела, поэтому пояса и стены одной круглой башни
    огрубляются одинаково и не протыкают друг друга. Не тело вращения — None."""
    mid = (i.pos.max(0) + i.pos.min(0)) / 2
    for ax in (1, 0, 2):
        o = [k for k in range(3) if k != ax]
        x, y, h = i.pos[:, o[0]] - mid[o[0]], i.pos[:, o[1]] - mid[o[1]], i.pos[:, ax]
        r = np.hypot(x, y)
        far = r > 0.02 * r.max()
        ang = np.arctan2(y, x)
        was = len(np.unique(np.round(np.mod(ang[far], math.tau), 2) % 6.28))
        if not 10 <= was <= 64:
            continue
        rows = np.unique(np.round(np.column_stack([h, r])[far], 1), axis=0)
        if len(rows) * was > 1.5 * far.sum():  # кольца неполные: скошенный верх и подобное
            continue
        step = math.tau / was
        first = np.median((ang[far] / step) - np.round(ang[far] / step))
        if first < -0.49:
            first += 1.0
        turn = ang / step - first
        if np.abs(turn - np.round(turn))[far].max() > 0.06:
            continue
        counts = [k for k in range(6, was + 1) if was % k == 0]
        sides = max((k for k in counts if k <= most), default=counts[0])
        each = was // sides
        a = (np.floor(np.round(turn) / each) * each + first) * step
        # лишние кольца шара и купола; у профиля с уступами (две окружности на одной высоте) кольца не трогаются
        level = np.unique(np.round(h, 2))
        if len(level) > rings:
            at = np.abs(h[:, None] - level[None]).argmin(1)
            rad = np.array([r[at == k].max() for k in range(len(level))])
            if all(np.ptp(r[at == k]) < 0.03 * r.max() + 1e-3 for k in range(len(level))):
                keep = np.unique(np.round(np.linspace(0, len(level) - 1, rings)).astype(int))
                to = keep[np.abs(np.arange(len(level))[:, None] - keep[None]).argmin(1)]
                h, r = level[to[at]], rad[to[at]]
        p = np.zeros_like(i.pos)
        p[:, o[0]], p[:, o[1]], p[:, ax] = mid[o[0]] + r * np.cos(a), mid[o[1]] + r * np.sin(a), h
        _, idx, inv = np.unique(np.round(p, 3) + 0.0, axis=0, return_index=True, return_inverse=True)
        t = inv.reshape(-1)[i.tri]
        t = t[(t[:, 0] != t[:, 1]) & (t[:, 1] != t[:, 2]) & (t[:, 0] != t[:, 2])]
        p = p[idx]
        if not len(t):
            return None
        t = t[face_normals(p, t)[1] > 1e-5]
        return Island(i.key, p, t, i.smooth) if 4 <= len(t) else None
    return None


def round_off(i, most):
    """Выпуклое тело (бак, труба, колесо, шар, купол): та же форма с меньшим числом граней.

    Из вершин остаются крайние в нескольких направлениях вокруг оси, поэтому цилиндр остаётся ровной призмой.
    Не выпуклое — None."""
    if len(i.pos) < 8:
        return None
    p, t = hull(i.pos)
    if not len(t):
        return None
    whole = Island(i.key, p, t, False)
    if abs(volume(i)) < 0.97 * abs(volume(whole)):
        return None
    cap = max(regions(whole), key=lambda f: f[2])[1]  # ось — нормаль торца; у шара годится любая
    a = np.array([0.0, 1.0, 0.0]) if abs(cap[1]) > 0.99 or len(i.tri) > 60 and abs(i.size[1] - i.size.min()) > 1e-3 and abs(cap[1]) > 0.5 else cap
    u = np.cross(a, (0, 0, 1) if abs(a[2]) < 0.9 else (1, 0, 0))
    u /= np.linalg.norm(u)
    v = np.cross(a, u)
    # сколько граней было вокруг оси; новое число делит старое, начало — у настоящей вершины: форма не перекосится
    mid = (i.pos.max(0) + i.pos.min(0)) / 2
    x, y = (i.pos - mid) @ u, (i.pos - mid) @ v
    far = np.hypot(x, y) > 0.2 * np.hypot(x, y).max()
    was = len(np.unique(np.round(np.arctan2(y, x)[far], 2)))
    start = math.atan2(y[np.hypot(x, y).argmax()], x[np.hypot(x, y).argmax()])
    sides = max((k for k in range(6, most + 1) if was % k == 0 and k < was), default=most)
    keep = {int((i.pos @ a).argmax()), int((i.pos @ a).argmin())}
    ring = [u * math.cos(start + math.tau * k / sides) + v * math.sin(start + math.tau * k / sides) for k in range(sides)]
    for lift in (-1.2, -0.45, -0.05, 0.05, 0.45, 1.2):
        for r in ring:
            keep.add(int((i.pos @ (r + a * lift)).argmax()))
    p, t = hull(i.pos[sorted(keep)])
    if len(t) >= len(i.tri):
        return None
    return Island(i.key, p, t, i.smooth)


def regions(i):
    """Плоские грани тела: [(номера треугольников, нормаль, площадь, меньшая сторона)]."""
    n, area = face_normals(i.pos, i.tri)
    d = np.einsum("ij,ij->i", n, i.pos[i.tri[:, 0]])
    _, g = np.unique(np.round(np.column_stack([n, d]), 2) + 0.0, axis=0, return_inverse=True)
    g = g.reshape(-1)
    out = []
    for k in range(g.max() + 1):
        ids = np.flatnonzero(g == k)
        nn = n[ids[0]]
        pts = i.pos[np.unique(i.tri[ids])]
        # меньшая сторона грани — у самого тесного прямоугольника вдоль одного из её рёбер
        e = (i.pos[i.tri[ids][:, [1, 2, 0]]] - i.pos[i.tri[ids]]).reshape(-1, 3)
        e /= np.maximum(np.linalg.norm(e, axis=1, keepdims=True), 1e-9)
        e = np.unique(np.round(e * np.where(e[:, :1] + e[:, 1:2] * 1e-3 + e[:, 2:] * 1e-6 < 0, -1, 1), 3) + 0.0, axis=0)
        w = np.stack([nn[1] * e[:, 2] - nn[2] * e[:, 1], nn[2] * e[:, 0] - nn[0] * e[:, 2], nn[0] * e[:, 1] - nn[1] * e[:, 0]], 1)
        along, across = (np.ptp(pts @ x.T, axis=0) for x in (e, w))
        j = (along * across).argmin()
        out.append((ids, nn, float(area[ids].sum()), float(min(along[j], across[j]))))
    return out


def solid_tree(items):
    pos, tri, owner, at = [], [], [], 0
    for k, i in enumerate(items):
        pos.append(i.pos)
        tri.append(i.tri + at)
        owner += [k] * len(i.tri)
        at += len(i.pos)
    return BVHTree.FromPolygons(np.concatenate(pos).tolist(), np.concatenate(tri).tolist()), owner


def inside(solids, me, p, n):
    """Точка у грани лежит внутри другого тела: луч наружу первым встречает изнанку. Своё тело не считается:
    огрублённая форма чуть меньше исходной и вся лежит внутри неё."""
    tree, owner = solids
    ray = Vector(n + np.array([0.013, 0.017, 0.011]))
    at = Vector(p + n * 0.02)
    for _ in range(12):
        hit, hn, face, _ = tree.ray_cast(at, ray)
        if hit is None:
            return False
        if owner[face] != me:
            return hn.dot(ray) > 0.05
        at = hit + ray * 0.002
    return False


def hidden(i, ids, n, solids, me):
    for t in i.tri[ids]:
        q = i.pos[t]
        c = q.mean(0)
        for p in (c, *(c + (q - c) * 0.9)):
            if not inside(solids, me, p, n):
                return False
    return True


def props_of(items, kept, gone, scale):
    """Отброшенные детали, без которых оставшееся тело повисает в воздухе: перекладина фонаря, палочка леденца."""
    lo = np.array([i.pos.min(0) for i in items]) - 0.05 * scale
    hi = np.array([i.pos.max(0) for i in items]) + 0.05 * scale

    def near(a, group):
        return [b for b in group if b != a and (lo[a] < hi[b]).all() and (lo[b] < hi[a]).all()]

    def spread(a, group):
        """Все, до кого можно дойти от a по соприкасающимся телам группы: номер -> через кого."""
        via, queue = {a: None}, [a]
        for x in queue:
            for y in near(x, group):
                if y not in via:
                    via[y] = x
                    queue.append(y)
        return via

    out, seen = set(), set()
    for a in kept:
        if a in seen:
            continue
        group = set(spread(a, kept))
        seen |= group
        if min(lo[b][1] for b in group) < 0.5:
            continue
        # кратчайшая цепочка отброшенных деталей до земли или до другого оставшегося тела
        ways = []
        for b in group:
            via = spread(b, gone)
            for end in list(via)[1:]:
                if lo[end][1] < 0.5 or any(c not in group for c in near(end, kept)):
                    way = []
                    while end != b:
                        way.append(end)
                        end = via[end]
                    ways.append(way)
        if ways:
            out.update(min(ways, key=lambda w: (len(w), -sum(items[k].diag for k in w))))
    return out


def simplify(items, level, scale):
    """[(ключ, pos, nrm)] треугольниками без общих вершин + площади для смеси facade."""
    solids = solid_tree(items)
    small = (1.6 if level == 1 else 6.0) * scale
    out = []
    lost = {}

    def lose(key, area):
        lost[key] = lost.get(key, 0.0) + area

    kept, gone = [], []

    def add(me, i, force=False):
        if i.key.startswith(SKIP):
            return
        ext = np.sort(i.size)
        if i.diag < small and not force:
            gone.append(me)
            if level == 2 and i.key in FACADE:
                lose(i.key, ext[1] * ext[2])
            return
        coarse = None  # огрублённое круглое тело: у него важна каждая грань
        if len(i.tri) > 12:  # круглое и сложное — огрубить
            flat = regions(i) if len(i.tri) <= 80 and not i.smooth else None
            if flat is None or len(flat) > 10:
                wide = np.sort(i.size)[1] > 14 * scale
                coarse = spin(i, 12 if level == 1 or wide else 8, 8 if level == 1 else 5) or round_off(i, 12 if level == 1 else 8)
                i = coarse or decimate(i, max(12 if level == 2 else 48 if scale > 0.6 else 160, int((i.diag / scale) ** 2 * (0.5 if level == 1 else 0.06))))
        faces = regions(i) if not i.smooth else [(np.arange(len(i.tri)), None, 0.0, 9.0)]
        big = max(faces, key=lambda f: f[2])
        section = math.sqrt(abs(volume(i)) / max(ext[2], 1e-6))  # толщина, если считать тело стержнем
        rod = ext[2] > 3 * section and big[3] < 1.2 * section + 0.01
        if not force and section < (0.3 if level == 1 else 0.9) * scale and rod and not (i.key in FRAME and ext[2] > 6 * scale):
            gone.append(me)
            return
        # тонкая пластина на стене: окно, рама, лента, вывеска
        plate = not rod and abs(volume(i)) < 0.7 * scale * big[2] and big[1] is not None and abs(big[1][1]) < 0.5
        if level == 2 and plate and i.key in FACADE and big[3] < 5 * scale:
            lose(i.key, big[2])
            return
        kept.append(me)
        for ids, n, area, width in faces:
            if n is None:  # гладкое тело: нормали усредняются
                out.append((i.key, i.pos[i.tri].reshape(-1, 3), soft_normals(i.pos, i.tri)))
                continue
            if not coarse and not rod and width < 0.75 * scale and area < 0.25 * big[2]:
                continue
            if not coarse and rod and area < 0.25 * big[2]:
                continue
            if n[1] < -0.99 and i.pos[i.tri[ids]][:, :, 1].max() < 0.5:  # дно на земле
                continue
            if hidden(i, ids, n, solids, me):
                continue
            p = i.pos[i.tri[ids]].reshape(-1, 3)
            out.append((i.key, p, np.repeat(n[None], len(p), 0)))

    for me, i in enumerate(items):
        add(me, i)
    for me in props_of(items, kept, gone, scale):
        add(me, items[me], True)
    return out, lost
