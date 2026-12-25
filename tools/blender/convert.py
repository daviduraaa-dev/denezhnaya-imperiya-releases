"""Модели игры для Bevy: F:\\DI_assets + стили из деталей (styles.py) -> assets/models/*/<вид>.glb и catalog.json.

Запуск (исходные папки только читаются):
  blender --background --factory-startup --python tools/blender/convert.py -- <DI_assets> <src/shared игры> <assets> [вид…]
С перечнем видов пишутся только они и каталог из них: для проб в отдельную папку.

Почему не перезапуск исходных генераторов: buildings.py берёт зерно от hash(str), а он в каждом запуске Python свой,
поэтому заводы получились бы не те, что стоят в игре. Источник — готовые .glb.

Что делается с моделью:
  * из файла группы (20 видов на сетке) вырезается вид, опорная точка «p_pivot» становится началом координат;
  * поворот на 180° вокруг Y: получаются координаты исходной игры (фасад на +Z), формулы World.lua и Toon.lua годятся
    без пересчёта. 1 единица = 1 стад;
  * у многоэтажек низ каждого куска (b, m, t) ставится в ноль — куски складываются стопкой по полю stack;
  * всем мешам даётся одинаковый набор вершинных данных (положение, нормаль, развёртка 1/8) — иначе Bevy не объединит их;
  * считаются упрощённые модели lod1 и lod2 (lod.py). Исходная геометрия не меняется.
"""
import json
import os
import re
import shutil
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(sys.argv[sys.argv.index("--python") + 1])))
import bpy
import numpy as np

import glb
import lod
import styles

SRC, SHARED, OUT = sys.argv[sys.argv.index("--") + 1:][:3]
ONLY = set(sys.argv[sys.argv.index("--") + 4:])
MODELS = os.path.join(OUT, "models")
TURN = np.array([-1.0, 1.0, -1.0])

# ------------------------------------------------------------------ ключи частей
# pal — цвет из палитры вида (или скина), white — осветление к белому, surface — материал, если он не из палитры;
# color — постоянный цвет; detail — мелочь: скрывается настройкой «Детали зданий», не отбрасывает тень;
# hidden — видна только в анимации (закрытые веки); invert — вывернутая оболочка мультяшного контура
KEYS = {}


def key(names, **kw):
    for n in names.split():
        assert n not in KEYS, n
        KEYS[n] = dict(slot=len(KEYS), **kw)


key("wall", pal="wall")
key("trim", pal="trim")
key("roof", pal="roof")
key("glass", pal="glass", surface="Glass")
key("accent", pal="accent", surface="SmoothPlastic")
key("glow ring", pal="accent", surface="Neon", detail=True)
key("facade", mix=True)  # только в lod2: смесь цветов стены и окон, доли — в поле facade вида
key("walla", pal="wall", white=0.15)
key("wallb", pal="wall", white=0.30)
key("wallc", pal="wall", white=0.10)
key("walld", pal="wall", white=0.20)
key("pane", pal="wall", surface="Glass", alpha=0.7)
key("awning", pal="accent", surface="Fabric", detail=True)
key("earl earr tail tip board", pal="wall", surface="SmoothPlastic")
key("lidl lidr", pal="wall", surface="SmoothPlastic", hidden=True)
# MeshBuildings.lua, FIXED
key("stone", color=(170, 168, 162), surface="Concrete")
key("metal", color=(70, 72, 78), surface="Metal", detail=True)
key("leaves", color=(70, 125, 58), surface="Grass", detail=True)
key("bark", color=(96, 66, 42), surface="Wood", detail=True)
key("wood", color=(140, 95, 60), surface="WoodPlanks")
key("dark", color=(35, 36, 40), surface="SmoothPlastic")
key("light", color=(255, 226, 160), surface="Neon", detail=True)
key("grass", color=(95, 150, 70), surface="Grass")
key("water", color=(70, 160, 230), surface="Water", alpha=0.9)
key("red", color=(220, 40, 40), surface="Neon", detail=True)
key("white", color=(240, 240, 238), surface="SmoothPlastic")
key("steel", color=(185, 190, 196), surface="Metal")
key("pile", color=(125, 112, 95), surface="Ground")
key("rust", color=(140, 80, 55), surface="CorrodedMetal")
key("pupl pupr", color=(25, 22, 28), surface="SmoothPlastic")
key("sparkl sparkr", color=(255, 255, 255), surface="SmoothPlastic")
key("lashl lashr", color=(40, 24, 14), surface="SmoothPlastic", hidden=True)
key("door", color=(150, 156, 166), surface="DiamondPlate")
key("hinge", color=(70, 72, 78), surface="Metal")
key("wheel", color=(255, 205, 90), surface="Foil")
key("spoutl spoutr", color=(255, 214, 104), surface="Foil")
key("coin", color=(255, 200, 60), surface="Foil")
key("gold", color=(255, 196, 56), surface="Foil", detail=True)
key("bill", color=(118, 182, 104), surface="SmoothPlastic", detail=True)
key("ticker", color=(14, 16, 24), surface="SmoothPlastic")
key("blush", color=(255, 150, 175), surface="SmoothPlastic")
key("ink inkwall inktrim inkroof inkglass inkaccent inkwhite inkgold inkdark inkgrass inkwater inksteel inkbill inkred "
    "inkspoutl inkspoutr inkticker inkhinge inkboard inkbox inkwedge inkcyl inkball",
    color=(45, 28, 22), surface="SmoothPlastic", detail=True, invert=True)
# Architect.lua: цвета, записанные прямо у деталей
key("trunk", color=(100, 70, 45), surface="Wood", detail=True)
key("crown", color=(70, 140, 60), surface="Grass", detail=True)
key("tank", color=(140, 100, 70), surface="WoodPlanks", detail=True)
key("flue", color=(120, 70, 60), surface="Brick", detail=True)
key("entry", color=(110, 75, 50), surface="Wood", detail=True)
key("pool", color=(80, 170, 220), surface="Glass", detail=True)
key("solar", color=(30, 40, 80), surface="Glass", detail=True)
key("shed", color=(150, 150, 157), surface="Metal")
key("loga", color=(120, 85, 55), surface="Wood", detail=True)
key("logb", color=(130, 92, 60), surface="Wood", detail=True)
key("crane", color=(220, 180, 40), surface="Metal", detail=True)
key("moss", color=(80, 90, 70), surface="Slate")
key("gear", color=(60, 60, 65), surface="Metal", detail=True)
key("ore", color=(80, 75, 70), surface="Slate", detail=True)
key("hole", color=(30, 28, 26), surface="Slate")
key("rail", color=(90, 90, 95), surface="Metal", detail=True)
key("gate", color=(86, 88, 94), surface="DiamondPlate", detail=True)
key("soot", color=(40, 40, 40), surface="Metal", detail=True)
key("asphalt", color=(70, 72, 78), surface="Concrete", detail=True)
key("dock", color=(120, 120, 125), surface="Concrete")
key("marble", color=(200, 200, 205), surface="Marble")
key("sign", color=(255, 220, 80), surface="Neon", detail=True)
key("bulb", color=(255, 245, 230), surface="Neon", detail=True)
key("tire", color=(30, 30, 32), surface="Rubber", detail=True)
key("carglass", color=(60, 95, 130), surface="Glass", detail=True)
for _n, _c in dict(carred=(200, 40, 40), carblue=(40, 115, 205), carorange=(230, 150, 40), cargreen=(50, 145, 80),
                   carwhite=(240, 240, 245), carblack=(30, 30, 35), caryellow=(250, 200, 40)).items():
    key(_n, color=_c, surface="SmoothPlastic", detail=True)
# Props.lua, LOOK: имена частей уличных моделей — с большой буквы, как в исходнике
key("Metal", color=(48, 50, 56), surface="Metal")
key("Light", color=(255, 226, 160), surface="Neon")
key("Bark", color=(96, 66, 42), surface="Wood")
key("Leaves", color=(70, 125, 58), surface="Grass")
key("Wood", color=(150, 100, 60), surface="WoodPlanks")
key("Paint", color=(180, 40, 40), surface="SmoothPlastic")  # машины перекрашиваются из car_colors
key("Glass", color=(60, 80, 95), surface="Glass", alpha=0.65)
key("Tire", color=(25, 25, 25), surface="Rubber")
key("Chrome", color=(210, 210, 215), surface="Metal")
key("Stone", color=(196, 190, 180), surface="Limestone")
key("Water", color=(70, 160, 230), surface="Water", alpha=0.9)
key("Red", color=(230, 40, 40), surface="Neon")
key("Green", color=(40, 220, 80), surface="Neon")
key("Amber", color=(255, 160, 0), surface="Neon")
key("Sign", color=(30, 90, 190), surface="SmoothPlastic")
SLOTS = 128
assert len(KEYS) <= SLOTS

# материалы Roblox -> числа PBR: [шероховатость, металличность]; у Neon — светится
SURFACES = dict(SmoothPlastic=(0.55, 0.0), Concrete=(0.95, 0.0), Brick=(0.95, 0.0), Plaster=(0.95, 0.0), WoodPlanks=(0.85, 0.0),
                Wood=(0.8, 0.0), Metal=(0.4, 0.5), Glass=(0.1, 0.0), Water=(0.08, 0.0), Slate=(0.9, 0.0), RoofShingles=(0.95, 0.0),
                ClayRoofTiles=(0.85, 0.0), Limestone=(0.95, 0.0), Marble=(0.3, 0.0), Granite=(0.6, 0.0), CorrodedMetal=(0.85, 0.3),
                DiamondPlate=(0.45, 0.5), Foil=(0.25, 0.6), Neon=(1.0, 0.0), Grass=(1.0, 0.0), Ground=(1.0, 0.0), Sand=(1.0, 0.0),
                Fabric=(1.0, 0.0), Rubber=(0.95, 0.0))

SCALE = {"prpoop": 0.7, "chpoop": 0.3}  # MeshBuildings.lua, SCALE
SHINE = {"prgold": 0.25, "prpoop": 0.08, "prvault": 0.08, "prcrystal": 0.3}  # Architect.lua


def P(shine=None, **kw):
    return {**kw, **({"shine": shine} if shine else {})}


LISTS = dict(
    # Architect.ByBuilding без видов из Blender (они добавляются ниже)
    by_building=dict(
        farm=["farm_barn", "farm_green", "farm_modern"], forestry=["wood_mill", "wood_hangar", "wood_hut"],
        mine=["mine_head", "mine_plant", "mine_adit"], quarry=["q_pit", "q_crusher", "q_belt"],
        factory=["f_brick", "f_hangar", "f_modern"], store=["s_corner", "s_super", "s_boutique"],
        pharmacy=["s_boutique", "s_corner", "s_super"],
        housing=["panel", "brick", "stalin", "garden", "loft", "dome", "stripes", "heli", "setback", "round", "glass", "spire"],
        office=["glass", "spire", "setback", "heli", "round", "stripes", "stalin", "panel", "brick", "loft", "dome", "garden"],
        mall=["round", "dome", "glass", "stripes", "setback", "heli", "panel", "brick", "stalin", "loft", "spire", "garden"],
        clinic=["panel", "glass", "brick", "stalin", "setback", "round"],
        gasstation=["gas_canopy", "gas_eco", "gas_retro"], carshop=["car_show", "car_lot", "car_garage"],
        logistics=["log_depot", "log_hub", "log_yard"], carplant=["car_plant", "f_hangar", "f_modern"],
        bank=["stalin", "dome", "glass", "setback", "spire", "round"]),
    by_decor=dict(tower=["glass", "spire", "setback", "round", "heli", "stripes"],
                  midrise=["panelw", "brickw", "stalinw", "loftw", "domew", "gardenw"], houses=list(styles.LOW)),
    # Architect.Skins: серия перекрашивает здание, kit ставится на участок, roof — украшение крыши
    series=dict(
        pink=dict(kit="kitpink", roof="dcbow", pal=P(wall=(255, 185, 215), wallMat="SmoothPlastic", trim=(255, 248, 252), trimMat="SmoothPlastic",
                  roof=(255, 110, 180), roofMat="SmoothPlastic", glass=(255, 215, 235), accent=(255, 80, 150))),
        chocolate=dict(kit="kitchoc", roof="chpoop", roof_own_palette=True, pal=P(wall=(115, 70, 40), wallMat="SmoothPlastic", trim=(240, 225, 200), trimMat="SmoothPlastic",
                       roof=(75, 42, 22), roofMat="SmoothPlastic", glass=(170, 125, 90), accent=(95, 55, 30))),
        silver=dict(kit="kitsilv", roof="dcorbs", pal=P(0.25, wall=(200, 205, 212), wallMat="Metal", trim=(240, 242, 245), trimMat="Metal",
                    roof=(130, 135, 145), roofMat="Metal", glass=(175, 205, 235), accent=(230, 235, 240))),
        gold=dict(kit="kitgold", roof="dcorbg", pal=P(0.3, wall=(215, 175, 55), wallMat="Foil", trim=(255, 220, 110), trimMat="Metal",
                  roof=(175, 135, 35), roofMat="Metal", glass=(255, 230, 150), accent=(255, 215, 80)))),
    premium=dict(poop="prpoop", twist="prtwist", goldsky="prgold", pinkoffice="prpink",
                 vaultbank="prvault", crystalbank="prcrystal", piggybank="prpiggy", moneybag="prbag"),
    decor=dict(
        dollargold=dict(model="dcdollar", mount="roof", pal=P(0.3, trim=(255, 200, 60), trimMat="Foil", accent=(235, 160, 30), roof=(70, 52, 22), roofMat="Metal")),
        dollarsilver=dict(model="dcdollar", mount="roof", pal=P(0.35, trim=(215, 220, 228), trimMat="Metal", accent=(170, 178, 190), roof=(60, 62, 70), roofMat="Metal")),
        dollarpink=dict(model="dcdollar", mount="roof", pal=P(0.15, trim=(255, 150, 200), trimMat="SmoothPlastic", accent=(255, 70, 150), roof=(255, 230, 242), roofMat="SmoothPlastic")),
        cats=dict(model="dccats", mount="front"), fountain=dict(model="dcfount", mount="front"),
        flags=dict(model="dcflags", mount="front"), neon=dict(model="dcneon", mount="front", label=True)),
    decor_front_z=27.5,
    car_colors=[(180, 40, 40), (40, 80, 170), (230, 230, 230), (30, 30, 35), (150, 150, 155), (235, 190, 40), (40, 120, 70)],
)


# ------------------------------------------------------------------ чтение каталогов Lua
def lua_table(text):
    """Таблица из одних литералов (так пишут генераторы) -> list/dict."""
    tok = re.findall(r'"[^"]*"|[{}=,]|[^\s{}=,"]+', re.sub(r"--[^\n]*", "", text).split("return", 1)[1])
    at = 0

    def value():
        nonlocal at
        t = tok[at]
        at += 1
        if t != "{":
            return t[1:-1] if t[0] == '"' else float(t) if "." in t else int(t)
        seq, rec = [], {}
        while tok[at] != "}":
            if tok[at + 1] == "=":
                name = tok[at]
                at += 2
                rec[name] = value()
            else:
                seq.append(value())
            if tok[at] == ",":
                at += 1
        at += 1
        assert not (seq and rec)
        return rec or seq

    return value()


def catalog(name):
    with open(os.path.join(SHARED, name), encoding="utf-8") as f:
        return lua_table(f.read())


# ------------------------------------------------------------------ один вид -> один файл
problems = []
fixed = {}
flat = {}
stats = dict(files=0, tris=[0, 0, 0], bytes=0)


def soup(pos, nrm, tri):
    return pos[tri].reshape(-1, 3), nrm[tri].reshape(-1, 3)


def check_solids(vid, key_, bodies):
    """Нормали и обход граней: замкнутые тела смотрят наружу, контур — внутрь."""
    for i in bodies:
        e = np.sort(np.concatenate([i.tri[:, [0, 1]], i.tri[:, [1, 2]], i.tri[:, [2, 0]]]), axis=1)
        if (np.unique(e, axis=0, return_counts=True)[1] % 2).any():
            continue  # не замкнуто: знак объёма ничего не значит
        v = lod.volume(i)
        if abs(v) > 1e-3 and (v < 0) != bool(KEYS[key_].get("invert")):
            problems.append("%s: часть %s вывернута (объём %.3f)" % (vid, key_, v))


def export(model, folder, parts, stack):
    """parts: {(кусок, ключ): (pos, nrm, tri)} в координатах игры, низ куска — в нуле."""
    vid = model["id"]
    near, far1, far2 = [], [], []
    tris = [0, 0, 0]
    base = {}
    y = 0.0
    for seg, h, _ in stack:
        base[seg] = y
        y += h
    lost_all, wall_area = {}, 0.0
    every = np.concatenate([p for p, _, _ in parts.values()])
    scale = min(1.0, float(np.linalg.norm(every.max(0) - every.min(0))) / 60)  # мелкие модели: пороги упрощения меньше
    mains = "m" if any(s[0] == "m" for s in stack) else "a"
    for seg, _, _ in stack:
        bodies = []
        for (s, k), (pos, nrm, tri) in parts.items():
            if s != seg:
                continue
            assert k in KEYS, (vid, k)
            fn, area = lod.face_normals(pos, tri)
            turned = np.einsum("ij,ij->i", fn, nrm[tri].mean(1)) < 0
            if turned.any():  # единичные грани скинов: нормаль смотрит против обхода, свет на них был бы вывернут
                pos, nrm = soup(pos, nrm, tri)
                tri = np.arange(len(pos)).reshape(-1, 3)
                nrm = nrm.reshape(-1, 3, 3).copy()
                nrm[turned] = fn[turned][:, None]
                nrm = nrm.reshape(-1, 3)
                fixed["%s_%s_%s" % (vid, seg, k)] = int(turned.sum())
            near.append(("%s_%s_%s" % (vid, seg, k), (0, base[seg], 0), pos, nrm, glb.uv_box(pos, nrm), tri))
            tris[0] += len(tri)
            own = lod.islands(k, pos, nrm, tri)
            check_solids(vid, k, own)
            bodies += own
        bodies = [b for b in bodies if not b.key.startswith(lod.SKIP)]
        if not bodies:
            continue
        for level, out in ((1, far1), (2, far2)):
            faces, lost = lod.simplify(bodies, level, scale)
            if not faces:
                continue
            if level == 2:
                if seg == mains:
                    lost_all = lost
                    for k, p, n in faces:
                        if k.startswith("wall"):
                            _, a = lod.face_normals(p, np.arange(len(p)).reshape(-1, 3))
                            wall_area += a[np.abs(n[::3, 1]) < 0.5].sum()
                faces = [("facade" if k == "wall" and np.abs(n[:, 1]).max() < 0.5 else k, p, n) for k, p, n in faces]
            pos = np.concatenate([f[1] for f in faces])
            nrm = np.concatenate([f[2] for f in faces])
            uv = np.concatenate([np.tile(((KEYS[f[0]]["slot"] + 0.5) / SLOTS, 0.5), (len(f[1]), 1)) for f in faces])
            out.append(("%s_%s_lod%d" % (vid, seg, level), (0, base[seg], 0), pos, nrm, uv, np.arange(len(pos)).reshape(-1, 3)))
            tris[level] += len(pos) // 3
    if not near:
        problems.append(vid + ": пусто")
    # доли цветов фасада: окна закрывают часть стены, рама видна только вокруг стекла
    glass = lost_all.get("glass", 0.0)
    share = {"glass": glass}
    for k, a in lost_all.items():
        if k != "glass":
            share[k] = max(a - glass, 0.3 * a) if k == "trim" else a
    total = max(wall_area, 1e-6)
    over = max(1.0, sum(share.values()) / total / 0.8)
    share = {k: round(a / total / over, 3) for k, a in share.items() if a / total / over > 0.01}
    model["facade"] = {"wall": round(1 - sum(share.values()), 3), **share}
    model["stack"] = [{"seg": s, "h": round(h, 4), **({"share": sh} if sh else {})} for s, h, sh in stack]
    model["tris"] = tris
    model["parts"] = sorted({k for _, k in parts}, key=lambda k: KEYS[k]["slot"])
    pts = np.concatenate([m[2] + np.array(m[1]) for m in near])
    model["min"], model["max"] = [round(float(v), 2) for v in pts.min(0)], [round(float(v), 2) for v in pts.max(0)]
    model["file"] = "%s/%s.glb" % (folder, vid)
    path = os.path.join(MODELS, folder, vid + ".glb")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    scenes = [("near", near), ("lod1", far1), ("lod2", far2)]
    for (name, list_), n in zip(scenes[1:], tris[1:]):
        if not list_ and vid != "inkprim":
            problems.append("%s: пустой %s" % (vid, name))
    glb.write(path, [s for s in scenes if s[1]])
    stats["files"] += 1
    stats["bytes"] += os.path.getsize(path)
    stats["tris"] = [a + b for a, b in zip(stats["tris"], tris)]


# видимые совпадающие плоскости разных частей (рябь): (кусок, часть, z) сдвигается наружу на 0,03
NUDGE = {"h013": ("a", "trim", 10.3), "h077": ("a", "accent", 11.86), "t012": ("b", "trim", 16.93), "t035": ("b", "trim", None)}


def unflicker(vid, parts):
    if vid in NUDGE:
        seg, k, z = NUDGE[vid]
        pos, nrm, tri = parts[seg, k]
        pos = pos.copy()
        z = z or np.abs(parts[seg, "stone"][0][:, 2]).max()
        at = np.abs(np.abs(pos[:, 2]) - z) < 0.006
        assert at.any(), vid
        pos[at, 2] += 0.03 * np.sign(pos[at, 2])
        parts[seg, k] = (pos, nrm, tri)
    # вертолётная площадка: у кольца разметки снизу остался диск в одной плоскости с площадкой
    if ("t", "accent") in parts and ("t", "dark") in parts:
        pos, nrm, tri = parts["t", "accent"]
        dark, _, dtri = parts["t", "dark"]
        n, area = lod.face_normals(dark, dtri)
        pads = {round(float(y), 2) for y in dark[dtri[(n[:, 1] > 0.99) & (area > 3)]][:, 0, 1]}
        n, _ = lod.face_normals(pos, tri)
        drop = (np.abs(n[:, 1]) > 0.99) & np.isin(np.round(pos[tri][:, 0, 1], 2), list(pads))
        if drop.any():
            parts["t", "accent"] = (pos, nrm, tri[~drop])
            flat[vid] = int(drop.sum())


def group_file(path):
    """{вид: {(кусок, ключ): (pos, nrm, tri)}} относительно опорной точки, в координатах игры."""
    raw, pivot = {}, {}
    for name, pos, nrm, tri in glb.read(path):
        m = re.fullmatch(r"(\w+)_([a-z])_([a-z]+)", name)
        if not m:
            problems.append("%s: имя части %s" % (path, name))
            continue
        vid, seg, k = m.groups()
        if seg == "p":
            lo, hi = pos.min(0), pos.max(0)
            pivot[vid] = np.array([(lo[0] + hi[0]) / 2, lo[1], (lo[2] + hi[2]) / 2])
        else:
            assert (seg, k) not in raw.setdefault(vid, {}), name
            raw[vid][seg, k] = (pos, nrm, tri)
    out = {}
    for vid, parts in raw.items():
        out[vid] = {at: ((p - pivot[vid]) * TURN, n * TURN, t) for at, (p, n, t) in parts.items()}
    return out


def blender_model(e, parts, folder, kind):
    model = dict(id=e["id"], name=e["name"], kind=kind, pal=e["pal"])
    for k in ("walls", "anim", "spin"):
        if k in e:
            model[k] = e[k]
    if e["id"] in SHINE:
        model["pal"] = dict(e["pal"], shine=SHINE[e["id"]])
    if e["id"] in SCALE:
        model["scale"] = SCALE[e["id"]]
    unflicker(e["id"], parts)
    segs = {s for s, _ in parts}
    if e["kind"] == "tall":
        if segs != {"b", "m", "t"}:
            problems.append("%s: куски %s вместо b, m, t" % (e["id"], sorted(segs)))
        stack = [("b", e["base"], None), ("m", e["mid"], 1.0), ("t", e["top"], None)]
        shift = {"b": 0.0, "m": e["base"], "t": e["base"] + e["mid"]}
        parts = {at: (p - (0, shift[at[0]], 0), n, t) for at, (p, n, t) in parts.items()}
        if "twist" in e:
            model["twist"] = e["twist"]
    else:
        if segs != {"a"}:
            problems.append("%s: куски %s вместо a" % (e["id"], sorted(segs)))
        # у домов высоты в каталоге нет: игра брала верх самой высокой части
        stack = [("a", e.get("top") or max(p[:, 1].max() for p, _, _ in parts.values()), None)]
    export(model, folder, parts, stack)
    return model


def main():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if not ONLY and os.path.isdir(MODELS):
        for d in os.scandir(MODELS):  # README.md остаётся
            if d.is_dir():
                shutil.rmtree(d.path)
    models = []
    files = {}
    for cat, sub in (("MeshCatalog.lua", "buildings"), ("SkinCatalog.lua", "skins")):
        for e in catalog(cat):
            g = e["group"]
            if g not in files:
                files[g] = group_file(os.path.join(SRC, sub, g + ".glb"))
                print("ГРУППА", g, len(files[g]), flush=True)
            parts = files[g].pop(e["id"])
            if ONLY and e["id"] not in ONLY:
                continue
            kind, folder = {"low": ("house", "houses"), "tall": ("tower", "towers")}.get(e["kind"], ("work", "works"))
            if sub == "skins":
                kind, folder = "skin", "skins"
            m = blender_model(e, parts, folder, kind)
            if kind == "work":
                LISTS["by_building"].setdefault(e["kind"], []).append(e["id"])
            models.append(m)
    for g, rest in files.items():
        if rest:
            problems.append("%s: нет в каталоге %s" % (g, sorted(rest)))
    if not ONLY:
        towers = [m["id"] for m in models if m["kind"] == "tower"]
        by = LISTS["by_building"]
        by["housing"] += towers
        by["office"] += towers
        by["carplant"] += [i for i in by["factory"] if i not in styles.WORK]
        LISTS["by_decor"]["tower"] += towers
        LISTS["by_decor"]["midrise"] += towers
        LISTS["by_decor"]["houses"] += [m["id"] for m in models if m["kind"] == "house"]
    print("СТИЛИ ИЗ ДЕТАЛЕЙ", flush=True)
    for kind, table in (("tower", styles.TALL), ("house", styles.LOW), ("work", styles.WORK)):
        for vid, st in table.items():
            if ONLY and vid not in ONLY:
                continue
            parts, stack = styles.build(st)
            model = dict(id=vid, name=st["name"], kind=kind, pal=st["pal"])
            if st["walls"]:
                model["walls"] = st["walls"]
            if st["mats"]:
                model["mats"] = st["mats"]
            export(model, "styles", {at: (p, n, np.arange(len(p)).reshape(-1, 3)) for at, (p, n) in parts.items()}, stack)
            models.append(model)
    print("УЛИЦА", flush=True)
    for f in sorted(os.listdir(os.path.join(SRC, "props"))):
        vid = f[:-4]
        if ONLY and vid not in ONLY:
            continue
        parts = {("a", re.match("[A-Za-z]+", name)[0]): (pos * TURN, nrm * TURN, tri) for name, pos, nrm, tri in glb.read(os.path.join(SRC, "props", f))}
        pts = np.concatenate([p for p, _, _ in parts.values()])
        lo, hi = pts.min(0), pts.max(0)
        pivot = np.array([(lo[0] + hi[0]) / 2, lo[1], (lo[2] + hi[2]) / 2])  # Props.lua: опора — центр низа модели
        model = dict(id=vid, name=vid, kind="prop")
        export(model, "props", {at: (p - pivot, n, t) for at, (p, n, t) in parts.items()}, [("a", float(hi[1] - lo[1]), None)])
        models.append(model)

    if not ONLY:
        known = {m["id"] for m in models}
        assert len(known) == len(models), "повтор id"
        used = [i for t in ("by_building", "by_decor") for v in LISTS[t].values() for i in v]
        used += list(LISTS["premium"].values()) + [s[k] for s in LISTS["series"].values() for k in ("kit", "roof")]
        used += [d["model"] for d in LISTS["decor"].values()]
        problems.extend("ссылка на неизвестный вид " + i for i in used if i not in known)
        for s in {v for m in models for k, v in {**m.get("pal", {}), **m.get("mats", {})}.items() if isinstance(v, str)}:
            if s not in SURFACES:
                problems.append("нет материала " + s)
        os.makedirs(os.path.join(OUT, "fx"), exist_ok=True)
        for f in os.listdir(os.path.join(SRC, "fx")):
            shutil.copyfile(os.path.join(SRC, "fx", f), os.path.join(OUT, "fx", f))
    write_catalog(models)
    print("ФАЙЛОВ %(files)d, БАЙТ %(bytes)d, ТРЕУГОЛЬНИКОВ (рядом, lod1, lod2) %(tris)s" % stats)
    print("ИСПРАВЛЕНЫ НОРМАЛИ ГРАНЕЙ", fixed)
    print("УБРАНЫ ДИСКИ ПОД РАЗМЕТКОЙ", flat)
    print("ЗАМЕЧАНИЙ %d" % len(problems))
    for p in problems[:60]:
        print("  !", p)


def write_catalog(models):
    def row(v):
        return json.dumps(v, ensure_ascii=False, separators=(",", ":"))

    top = {"_": "Создано tools/blender/convert.py, не править руками. Описание полей — assets/models/README.md",
           "version": 1, "slots": SLOTS}
    with open(os.path.join(MODELS, "catalog.json"), "w", encoding="utf-8", newline="\n") as f:
        f.write("{\n")
        for k, v in top.items():
            f.write("%s:%s,\n" % (row(k), row(v)))
        f.write('"surfaces":{\n%s\n},\n' % ",\n".join("%s:%s" % (row(k), row(v)) for k, v in SURFACES.items()))
        f.write('"keys":{\n%s\n},\n' % ",\n".join("%s:%s" % (row(k), row(v)) for k, v in KEYS.items()))
        for k, v in LISTS.items():
            f.write("%s:%s,\n" % (row(k), row(v)))
        f.write('"models":[\n%s\n]\n}\n' % ",\n".join(row(m) for m in models))


main()
