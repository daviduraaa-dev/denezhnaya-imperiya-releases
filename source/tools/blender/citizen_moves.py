"""Мультяшные движения горожан: поза человека в любой момент клипа.

Здесь нет Blender: только углы суставов и расчёт положения частей тела. Оси — как в glTF:
Y вверх, лицо в +Z, правая рука со стороны −X. Углы в градусах.

Клип — функция от доли времени p (0..1). Она заполняет `Pose`; `Body.solve` ставит человека
на землю, подводит вторую руку к инструменту и отдаёт локальные преобразования узлов.
"""
from dataclasses import dataclass, field
from math import atan2, cos, degrees, pi, radians, sin

import numpy as np

FPS = 30
SIDES = ("R", "L")


def rot(axis, deg):
    c, s = cos(radians(deg)), sin(radians(deg))
    a, b = {"x": (1, 2), "y": (2, 0), "z": (0, 1)}[axis]
    m = np.eye(3)
    m[a, a] = m[b, b] = c
    m[a, b], m[b, a] = -s, s
    return m


def wave(p, shift=0.0):
    """Синус с периодом в один клип; `shift` — опоздание в долях клипа."""
    return sin(2 * pi * (p - shift))


def keys(p, *points):
    """Плавный переход между точками (доля, значение); конец соединяется с началом."""
    p %= 1.0
    first, last = points[0], points[-1]
    points = [(last[0] - 1, last[1]), *points, (first[0] + 1, first[1])]
    for (a, x), (b, y) in zip(points, points[1:]):
        if a <= p <= b and b > a:
            t = (p - a) / (b - a)
            return x + (y - x) * t * t * (3 - 2 * t)
    return points[-1][1]


def hop(p, start, end):
    """Дуга полёта 0..1..0 между двумя моментами клипа."""
    t = (p - start) / (end - start)
    return 4 * t * (1 - t) if 0 < t < 1 else 0.0


@dataclass
class Arm:
    fwd: float = 6.0  # вперёд и вверх: 90 — перед собой, 180 — над головой
    out: float = 6.0  # в сторону
    inn: float = 0.0  # поднятую вперёд руку — внутрь, к середине груди
    elbow: float = 12.0  # сгиб локтя
    hand: float = 0.0  # наклон кисти
    wag: float = 0.0  # кисть вправо-влево


@dataclass
class Leg:
    fwd: float = 0.0
    out: float = 0.0
    knee: float = 0.0
    foot: float = 0.0  # наклон ступни к земле: + на носок, − на пятку


@dataclass
class Pose:
    R: Arm = field(default_factory=Arm)
    L: Arm = field(default_factory=Arm)
    legR: Leg = field(default_factory=Leg)
    legL: Leg = field(default_factory=Leg)
    air: float = 0.0  # высота над землёй, доля роста
    squash: float = 0.0  # + вытянуться, − сплющиться
    turn: float = 0.0  # поворот всего тела
    wheel: float = 0.0  # колесо через бок
    side: float = 0.0  # сдвиг вбок, доля роста
    hips: tuple = (0, 0, 0)  # наклон вперёд, поворот, завал вбок
    chest: tuple = (0, 0, 0)
    head: tuple = (0, 0, 0)
    head_pop: float = 0.0
    hair: float = 0.0
    hat: float = 0.0  # шапка подлетает, доля роста
    # Наклон, поворот и вращение инструмента. Наклон — относительно груди: 90 — верхом вперёд.
    tool: tuple | None = None
    grip: tuple | None = None  # точка инструмента, за которую берётся левая рука, доли роста
    grip_shift: tuple = (0, 0, 0)
    slide: float = 0.0  # инструмент выдвинут вдоль рукояти, доля роста: рука берётся за конец
    toss: float = 0.0  # подброшенный инструмент: высота над руками, доля роста

    def arm(self, side):
        return self.R if side == "R" else self.L

    def leg(self, side):
        return self.legR if side == "R" else self.legL

    def crouch(self, amount, spread=6):
        """Присесть: колени вперёд, ступни на месте."""
        for leg in (self.legR, self.legL):
            leg.fwd += amount
            leg.knee += amount * 2
            leg.out += spread * amount / 40


class Body:
    """Размеры одного человека: узлы, их места и вершины деталей."""

    def __init__(self, nodes, height):
        # nodes: имя -> (родитель, место, вершины N×3 или None), родители раньше детей
        self.nodes, self.height = nodes, height
        self.tool = next((n for n in nodes if n.startswith("tool.")), None)
        self.bend = {s: degrees(atan2(nodes["hand." + s][1][2], -nodes["hand." + s][1][1])) for s in SIDES}
        self.box = self.tool in ("tool.purchase", "tool.sales")
        self.guess = None
        self.coat = nodes["chest"][2][:, 1].min() < -0.07 * height  # полы закрывают бёдра

    def arm_rot(self, a, side):
        k = -1 if side == "R" else 1
        # согнутое предплечье уже есть в самой модели рабочего: вычитаем его
        return (rot("y", -k * a.inn) @ rot("z", k * a.out) @ rot("x", -a.fwd),
                rot("x", self.bend[side] - a.elbow))

    def local(self, pose):
        """Повороты и размеры узлов до постановки на землю."""
        r = {n: np.eye(3) for n in self.nodes}
        for name, (pitch, yaw, roll) in (("pelvis", pose.hips), ("chest", pose.chest), ("head", pose.head)):
            r[name] = rot("y", yaw) @ rot("x", pitch) @ rot("z", roll)
        r["hair"] = rot("x", pose.hair)
        for s in SIDES:
            k = -1 if s == "R" else 1
            leg = pose.leg(s)
            r["thigh." + s] = rot("z", k * leg.out) @ rot("x", -leg.fwd)
            r["shin." + s] = rot("x", leg.knee)
            r["foot." + s] = rot("x", leg.fwd - leg.knee + leg.foot - pose.hips[0]) @ rot("z", -k * leg.out)
            a = pose.arm(s)
            r["upper_arm." + s], r["forearm." + s] = self.arm_rot(a, s)
            r["hand." + s] = rot("x", a.hand) @ rot("z", a.wag)
        if self.tool and pose.tool is not None:
            pitch, yaw, roll = pose.tool
            arm = r["upper_arm.R"] @ r["forearm.R"]
            if self.box:  # коробку держат две руки: кисти на одной оси, наклоняется сама коробка
                r[self.tool] = rot("x", pitch + pose.R.fwd + pose.R.elbow - self.bend["R"])
            else:
                r["hand.R"] = arm.T @ rot("x", pitch)
                r[self.tool] = rot("y", yaw) @ rot("z", roll)
        return r

    def world(self, r, moved=()):
        out = {}
        for n, (parent, at, _) in self.nodes.items():
            at = at + moved[n] if n in moved else at
            if parent is None:
                out[n] = (r[n], at)
            else:
                m, t = out[parent]
                out[n] = (m @ r[n], t + m @ at)
        return out

    def reach(self, r, pose, moved):
        """Подвести левую кисть к инструменту: четыре угла руки, метод наименьших квадратов."""
        w = self.world(r, moved)
        m, t = w[self.tool]
        goal = t + m @ (np.array(pose.grip) * self.height) + np.array(pose.grip_shift) * self.height
        cm, ct = w["chest"]
        goal = cm.T @ (goal - ct)
        shoulder, fore, hand = (self.nodes[n][1] for n in ("upper_arm.L", "forearm.L", "hand.L"))
        palm = np.array([0, -0.025 * self.height, 0.0])
        # недостижимая цель раскачивает решение: рука дёргается между кадрами
        far = 0.97 * (np.linalg.norm(fore) + np.linalg.norm(hand + palm))
        goal = shoulder + (goal - shoulder) * min(1.0, far / np.linalg.norm(goal - shoulder))

        def at(x):
            u, f = self.arm_rot(Arm(x[0], x[1], x[2], x[3]), "L")
            return shoulder + u @ (fore + f @ (hand + palm))

        home = np.array([45.0, 12.0, 25.0, 60.0])
        x = home.copy() if self.guess is None else self.guess.copy()
        for _ in range(12):
            e = goal - at(x)
            j = np.array([(at(x + d) - at(x - d)) / 2 for d in np.eye(4)]).T
            # слабая пружина к удобной позе: рука не выворачивается
            a = j.T @ j + np.eye(4) * 2e-6
            x = x + np.linalg.solve(a, j.T @ e + 2e-6 * (home - x))
            x = np.clip(x, [-40, -10, -20, 5], [175, 100, 80, 140])
        self.guess = x
        u, f = self.arm_rot(Arm(*x), "L")
        r["upper_arm.L"], r["forearm.L"] = u, f
        # ладонь поперёк рукояти
        r["hand.L"] = np.eye(3)

    def solve(self, pose):
        """Поза → {узел: (место, поворот 3×3, размер)} в локальных осях."""
        r = self.local(pose)
        h = self.height
        moved = {}
        if pose.slide:
            moved[self.tool] = r[self.tool] @ np.array([0, pose.slide * h, 0])
        if self.tool and pose.grip is not None:
            self.reach(r, pose, moved)
        if "headwear" in self.nodes and pose.hat:
            moved["headwear"] = np.array([0, pose.hat * h, 0])
        if pose.toss:  # вверх в осях мира, а не кисти
            hand = self.world(r)[self.nodes[self.tool][0]][0]
            moved[self.tool] = hand.T @ np.array([0, pose.toss * h, 0])
        r["root"] = rot("y", pose.turn) @ rot("z", pose.wheel)
        w = self.world(r, moved)
        body = [n for n, (_, _, box) in self.nodes.items() if box is not None and not n.startswith("tool")]
        if not pose.wheel:
            body = ["foot.R", "foot.L"]
        low = min((w[n][1] + self.nodes[n][2] @ w[n][0].T)[:, 1].min() for n in body)
        sy = 1 + pose.squash
        sx = sy ** -0.5
        out = {}
        for n, (_, at, _) in self.nodes.items():
            at = at + moved[n] if n in moved else at
            out[n] = (at, r[n], (1.0, 1.0, 1.0))
        middle = np.array([0, h * 0.5, 0])
        shift = middle - r["root"] @ middle if pose.wheel else np.zeros(3)
        out["root"] = (np.array([pose.side * h + shift[0], pose.air * h - low * sy, 0]), r["root"], (sx, sy, sx))
        s = 1 + pose.head_pop
        out["head"] = (*out["head"][:2], (s ** -0.5, s, s ** -0.5))
        return out


# ---------------------------------------------------------------- шаги


def steps(pose, p, swing, knee, toe=30, heel=20, spread=2):
    """Ноги шага и бега: правая ставится на пятку в p = 0, левая — на полклипа позже."""
    for s, shift in (("R", 0.0), ("L", 0.5)):
        q = (p - shift) % 1
        leg = pose.leg(s)
        leg.fwd = swing * cos(2 * pi * q) + swing * 0.12
        leg.knee = 6 + knee * max(0.0, sin(2 * pi * (q - 0.5))) ** 1.2 + 14 * hop(q, 0.0, 0.3)
        leg.foot = keys(q, (0, -heel), (0.12, 0), (0.34, 0), (0.52, toe), (0.72, toe * 0.6))
        leg.out = spread


def carry(pose, p, who, sway):
    """Руки рабочего на ходу: инструмент почти не болтается; в пальто шаг короче, чтобы брюки не вышли сквозь полы."""
    if who.coat:
        pose.chest = (0, pose.chest[1] * 0.3, pose.chest[2] * 0.4)
        pose.hips = (pose.hips[0], pose.hips[1] * 0.3, pose.hips[2] * 0.5)
        pose.legR.fwd, pose.legL.fwd = pose.legR.fwd * 0.4, pose.legL.fwd * 0.4
    if who.box:
        b = 2 * abs(wave(p)) - 1
        for a in (pose.R, pose.L):
            a.fwd, a.out, a.elbow = 6 + 4 * b, 0, who.bend["R"] + 5 * b
        pose.tool = (4 * wave(2 * p, 0.1), 0, 0)
    elif who.tool:
        pose.R = Arm(6 - sway * 0.35 * cos(2 * pi * p), 9, 0, who.bend["R"] + 6 * wave(2 * p))
        pose.tool = (7 * wave(2 * p, 0.15), 0, 0)


def walk(who, p):
    k = who.zest
    pose = Pose()
    steps(pose, p, 27 * k, 58 * k)
    c = cos(2 * pi * p)
    lag = cos(2 * pi * (p - 0.07))
    for s, d in (("R", -1), ("L", 1)):
        a = pose.arm(s)
        a.fwd, a.out = 4 + d * 34 * k * c, 9 + 4 * abs(c)
        a.elbow = 26 + d * 18 * k * lag
        a.hand = -d * 14 * lag
    b = cos(4 * pi * p)  # в момент шага тело внизу, в середине — вверху
    pose.squash = -0.035 * k * cos(4 * pi * (p - 0.06))
    pose.air = 0.012 * k * (1 - b) / 2
    pose.hips = (3, -9 * k * c, 5 * k * wave(p))
    pose.chest = (3 + 2 * b, 17 * k * c, -7 * k * wave(p))
    pose.head = (-5 - 3 * cos(4 * pi * (p - 0.1)), -8 * k * c, 6 * k * wave(p, 0.05))
    pose.hair = 3 * cos(4 * pi * (p - 0.12))
    pose.hat = 0.008 * k * (1 - cos(4 * pi * (p - 0.12))) / 2
    if who.age == "senior":
        pose.chest = (13, 9 * c, -5 * wave(p))
        pose.head = (-14, -5 * c, 5 * wave(p, 0.05))
    carry(pose, p, who, 26)
    return pose


def run(who, p):
    k = who.zest
    pose = Pose()
    steps(pose, p, 46 * k, 100 * k, toe=42, heel=6)
    c, lag = cos(2 * pi * p), cos(2 * pi * (p - 0.05))
    q = (2 * p) % 1
    pose.air = 0.06 * k * hop(q, 0.5, 1.0)
    pose.squash = keys(q, (0.0, 0.03), (0.16, -0.10 * k), (0.5, 0.06), (0.75, 0.08 * k))
    for s, d in (("R", -1), ("L", 1)):
        a = pose.arm(s)
        a.fwd, a.out, a.elbow = 8 + d * 58 * k * c, 14, 88 + d * 16 * lag
    pose.hips = (8, -12 * c, 4 * wave(p))
    pose.chest = (13, 26 * c, -6 * wave(p))
    pose.head = (-15 + 4 * cos(4 * pi * (p - 0.12)), -13 * c, 5 * wave(p, 0.05))
    pose.hair = -4 + 4 * cos(4 * pi * (p - 0.15))
    pose.hat = 0.03 * k * hop(q, 0.55, 1.0)
    if who.age == "child" and not who.tool:  # «самолётик»: руки-крылья, корпус кренится
        bank = 13 * wave(p)
        for s, d in (("R", 1), ("L", -1)):
            pose.__dict__[s] = Arm(0, 84 + d * bank * 1.4, 0, 8, 0, d * 12 * wave(2 * p))
        pose.chest = (20, 8 * c, bank)
        pose.head = (-20, -5 * c, -bank * 0.6)
    carry(pose, p, who, 34)
    return pose


def skip(who, p):
    """Вприпрыжку: подскок на одной ноге, второе колено вверх."""
    pose = Pose()
    side = "R" if p < 0.5 else "L"
    other = "L" if side == "R" else "R"
    q = (2 * p) % 1
    up = keys(q, (0.0, 0.25), (0.22, 0.0), (0.6, 1.0), (0.82, 0.8))
    stand, free = pose.leg(side), pose.leg(other)
    # опорная нога меняется в приземлении, обе позы там совпадают
    stand.fwd, stand.knee, stand.foot = keys(q, (0, 24), (0.2, 18), (0.5, -8), (0.85, -10), (1, -10)), \
        keys(q, (0, 20), (0.2, 44), (0.45, 4), (0.7, 30), (0.9, 36), (1, 36)), \
        keys(q, (0, -8), (0.2, 0), (0.45, 38), (0.8, 30), (1, 30))
    end = (24.0, 20.0, -8.0)  # поза опорной ноги при q = 0
    free.fwd = keys(q, (0, 0), (0.55, 78), (0.8, 66)) if q < 0.8 else 66 + (end[0] - 66) * (q - 0.8) / 0.2
    free.knee = keys(q, (0, 28), (0.55, 104), (0.8, 84)) if q < 0.8 else 84 + (end[1] - 84) * (q - 0.8) / 0.2
    free.foot = 14 if q < 0.8 else 14 + (end[2] - 14) * (q - 0.8) / 0.2
    if q < 0.3:  # задняя нога догоняет плавно
        t = q / 0.3
        free.fwd = -10 + (free.fwd + 10) * t
        free.knee = 36 + (free.knee - 36) * t
        free.foot = 30 + (free.foot - 30) * t
    pose.air = 0.13 * hop(q, 0.3, 0.98)
    pose.squash = keys(q, (0.0, 0.05), (0.18, -0.13), (0.36, 0.11), (0.65, 0.03))
    d = 1 if side == "R" else -1
    turn = d * sin(pi * q)
    for s, k in (("R", 1), ("L", -1)):
        pose.__dict__[s] = Arm(10 + 62 * k * turn, 30 + 26 * up, 0, 34 + 20 * up)
    pose.chest = (6 - 4 * up, 15 * turn, -7 * turn)
    pose.head = (-8 - 5 * up, -8 * turn, 11 * turn)
    pose.hair = 5 - 10 * up
    pose.hat = 0.05 * hop(q, 0.35, 1.0)
    return pose


# ---------------------------------------------------------------- на месте


def idle(who, p):
    k = who.zest
    b = wave(2 * p)
    pose = Pose()
    if not who.coat:  # согнутое колено выходит сквозь полу
        pose.crouch(5 + 4 * k * (1 - b) / 2)
    pose.squash = 0.018 * k * wave(2 * p, 0.05)
    pose.R = Arm(4 + 3 * b, 9 + 3 * b, 0, 16 + 5 * wave(2 * p, 0.08))
    pose.L = Arm(4 + 3 * b, 9 + 3 * b, 0, 16 + 5 * wave(2 * p, 0.08))
    look = keys(p, (0, 0), (0.14, 24), (0.4, 24), (0.52, -20), (0.8, -20), (0.94, 0))
    pose.chest = (2 - 2 * b, look * 0.25, 2.5 * wave(p))
    pose.hips = (0, look * 0.1, -2 * wave(p))
    pose.head = (-3 + 3 * wave(2 * p, 0.1) - 5 * hop(p, 0.42, 0.52), look, 5 * wave(p, 0.2))
    pose.head_pop = 0.015 * b
    if who.age == "senior":
        pose.chest = (10 - 2 * b, look * 0.2, 2 * wave(p))
        pose.head = (-10 + 3 * b, look * 0.8, 4 * wave(p))
    if who.age == "child":  # не стоится: качается с носка на пятку и машет руками
        r = wave(2 * p)
        for leg in (pose.legR, pose.legL):
            leg.foot = 15 * max(0.0, r)
        for a in (pose.R, pose.L):
            a.fwd, a.out, a.elbow = -8 + 24 * wave(2 * p, 0.12), 16 + 10 * max(0.0, r), 18
        pose.side = 0.012 * wave(p)
        pose.head = (-6, look, 13 * wave(p, 0.1))
        pose.squash = 0.03 * wave(2 * p, 0.05)
    if who.box:
        for a in (pose.R, pose.L):
            a.fwd, a.out, a.elbow = 6 + 3 * b, 0, who.bend["R"] + 4 * b
        pose.tool = (3 * wave(2 * p, 0.12), 0, 0)
    elif who.tool:
        pose.R = Arm(8 + 3 * b, 9, 0, who.bend["R"] + 5 * b)
        pose.tool = (5 * wave(2 * p, 0.12), 0, 0)
    return pose


def greet(who, p):
    """Привет: замах, частое махание с запаздывающей кистью."""
    pose = Pose()
    on = keys(p, (0, 0), (0.16, 1), (0.84, 1), (0.99, 0))
    dip = hop(p, 0.0, 0.12) - 0.6 * hop(p, 0.86, 1.0)
    beat = 4 * p
    pose.crouch(5 + 16 * dip * (dip > 0) + 5 * on * (1 + wave(beat)) / 2)
    pose.squash = -0.06 * dip + 0.03 * on * wave(beat, 0.05)
    if who.box:  # руки заняты: здоровается коробкой и кивком
        for a in (pose.R, pose.L):
            a.fwd, a.out, a.elbow = 6 + on * (22 + 14 * wave(beat)), 0, who.bend["R"] + on * 12
        pose.tool = (-8 * on * wave(beat, 0.12), 0, 0)
        pose.head = (-6 * on + 12 * on * max(0, wave(beat)), 0, 16 * on * wave(2 * p))
        pose.chest = (-5 * on, 0, 5 * on * wave(2 * p))
        return pose
    w = wave(beat)
    arm = Arm(6 + 4 * on, 8 + on * 132, 0, 14 + on * (34 + 30 * w), 0, on * 26 * wave(beat, 0.14))
    pose.L = arm
    pose.chest = (0, 8 * on, -8 * on + 3 * on * w)
    pose.head = (-6 * on, 6 * on, on * (11 - 7 * w))
    if who.tool:
        pose.R = Arm(8, 10, 0, who.bend["R"] + 5 * on * w)
        pose.tool = (5 * on * w, 0, 0)
    else:
        pose.R = Arm(4, 12 + 8 * on, 0, 20 + 20 * on)
    if who.age == "child":  # двумя руками и подскакивая
        pose.R = Arm(arm.fwd, arm.out, 0, arm.elbow, 0, -arm.wag)
        q = (4 * p) % 1
        pose.air = 0.07 * on * hop(q, 0.25, 0.95)
        pose.squash += on * keys(q, (0.1, -0.07), (0.4, 0.07), (0.8, 0.0))
        pose.chest = (0, 0, 7 * on * wave(2 * p))
        pose.head = (-8 * on, 0, -12 * on * wave(2 * p))
        pose.hat = 0.03 * on * hop(q, 0.3, 1.0)
    return pose


def jump(who, p):
    """Прыжок от радости: присел — сплющился, взлетел — вытянулся, приземлился и покачался."""
    k = who.zest
    pose = Pose()
    down = keys(p, (0, 0), (0.17, 1), (0.27, 0), (0.62, 0), (0.70, 0.95), (0.80, -0.05), (0.88, 0.22), (0.97, 0))
    fly = hop(p, 0.26, 0.64)
    up = keys(p, (0, 0), (0.14, -0.35), (0.42, 1), (0.56, 1), (0.74, 0.1), (0.9, 0))
    pose.crouch(6 + 38 * max(0, down))
    pose.squash = -0.17 * k * down + keys(p, (0.2, 0), (0.29, 0.17 * k), (0.42, 0.0), (0.58, 0.09 * k), (0.66, 0))
    pose.air = (0.30 if who.age == "child" else 0.2) * k * fly
    tuck = hop(p, 0.3, 0.62)
    for leg, d in ((pose.legR, 1), (pose.legL, -1)):
        if who.age == "child":  # звёздочка
            leg.out += 34 * tuck
        else:
            leg.fwd += tuck * (28 if d > 0 else -8)
            leg.knee += tuck * (72 if d > 0 else 58)
        leg.foot = 32 * tuck
    for a in (pose.R, pose.L):
        a.fwd = 6 - 46 * max(0, -up) * 2
        a.out = 10 + 138 * max(0, up)
        a.elbow = 14 + 20 * max(0, up) + 14 * tuck * wave(6 * p)
    pose.chest = (24 * max(0, down) - 6 * tuck, 0, 0)
    pose.head = (-16 * max(0, down) - 12 * tuck, 0, 6 * tuck * wave(3 * p))
    pose.head_pop = 0.05 * tuck - 0.05 * max(0, down)
    pose.hair = -7 * tuck + 5 * max(0, down)
    pose.hat = 0.025 * k * hop(p, 0.32, 0.73)  # выше шапка открывает пустую макушку
    if who.box:  # ноша остаётся перед грудью: выше она пройдёт сквозь голову
        for a in (pose.R, pose.L):
            a.fwd, a.out, a.elbow = 6 + 24 * max(0, up), 0, who.bend["R"]
        pose.tool = (-4 * down + 10 * tuck * wave(3 * p), 0, 0)
    elif who.tool:
        pose.R = Arm(8, 10 + 112 * max(0, up), 0, who.bend["R"] - 40 * max(0, up))  # в сторону, мимо лица
        pose.tool = (-10 * tuck, 0, 0)
    return pose


def dance(who, p):
    """Танец на восемь счётов: качает бёдрами, руки то в стороны, то вверх, в конце оборот."""
    k = who.zest
    pose = Pose()
    b, h = wave(4 * p), wave(2 * p)
    q = (8 * p) % 1
    pose.crouch(9 + 9 * k * (0.5 + 0.5 * cos(2 * pi * q)))
    pose.squash = 0.05 * k * -cos(2 * pi * (q - 0.1))
    pose.side = 0.05 * k * b
    pose.hips = (0, 10 * b, 13 * k * b)
    pose.chest = (4, -18 * k * b, -16 * k * b)
    pose.head = (6 * cos(2 * pi * q), 14 * h, 15 * k * b)
    pose.hair = 4 * b
    pose.hat = 0.02 * k * hop(q, 0.2, 0.9)
    high = keys(p, (0, 0), (0.22, 0), (0.28, 1), (0.47, 1), (0.53, 0), (0.72, 0), (0.78, 1), (0.88, 1))
    for s, d in (("R", 1), ("L", -1)):
        flat = Arm(64 + 34 * d * b, 26, 6, 82 - 26 * d * b)
        top = Arm(12, 128 + 18 * d * b, 0, 44 + 24 * d * b, 0, 18 * wave(4 * p, 0.08))
        a = pose.arm(s)
        for f in ("fwd", "out", "inn", "elbow", "wag"):
            setattr(a, f, getattr(flat, f) * (1 - high) + getattr(top, f) * high)
    if who.age != "senior":
        pose.turn = 360 * keys(p, (0, 0), (0.74, 0), (0.96, 1), (0.999, 1)) if p < 0.999 else 0
        for s, leg in (("R", pose.legR), ("L", pose.legL)):
            step = max(0.0, b if s == "R" else -b)
            leg.fwd += 24 * k * step
            leg.knee += 34 * k * step
    return pose


def cartwheel(who, p):
    """Колесо через бок: тело катится по раскинутым рукам и ногам."""
    pose = Pose()
    t = keys(p, (0, 0), (0.18, 0.0), (0.80, 1), (0.999, 1)) if p < 0.999 else 0
    open_ = keys(p, (0, 0), (0.2, 1), (0.78, 1), (0.95, 0))
    dip = hop(p, 0.80, 0.97)
    pose.wheel = -360 * t
    if t in (0, 1):
        pose.wheel = 0
    pose.crouch(8 * (1 - open_) + 26 * dip)
    for leg in (pose.legR, pose.legL):
        leg.out += 42 * open_
    for a in (pose.R, pose.L):
        a.fwd, a.out, a.elbow = 4, 10 + 128 * open_, 14 * (1 - open_) + 3
    pose.squash = -0.12 * dip + 0.05 * hop(p, 0.05, 0.2)
    pose.head = (-6 * open_, 0, 0)
    pose.hat = 0.0
    return pose


# ---------------------------------------------------------------- работа


def swing(p, hit):
    """Замах и удар с отскоком: 0 — внизу, 1 — над головой."""
    return keys(p, (0, 0.05), (0.12, -0.02), (hit - 0.17, 1.06), (hit - 0.09, 1.0), (hit + 0.07, -0.08), (hit + 0.15, 0.13),
                (hit + 0.24, 0.0), (0.92, 0.05))


def w_logging(who, p):
    pose = Pose()
    u = swing(p, 0.55)
    v = max(0, u)
    hit = hop(p, 0.56, 0.78)
    pose.crouch(22 - 14 * v + 8 * hit, 14)
    pose.R = Arm(48 + 50 * u, 8, 41, 22 + 20 * v)
    pose.tool, pose.slide = (84 - 80 * u, 90, 0), 0.17
    pose.grip = (0, -0.21, 0)
    pose.chest = (22 - 32 * u, 6 * v, 0)
    pose.head = (-14 + 18 * u + 7 * hit, 0, 4 * hit * wave(8 * p))
    pose.squash = 0.07 * v - 0.09 * hit
    pose.hat = 0.022 * hop(p, 0.6, 0.8)
    return pose


def w_mining(who, p):
    pose = w_logging(who, p)
    u = keys(p, (0, 0.05), (0.1, 0), (0.38, 1.08), (0.46, 1.0), (0.62, -0.1), (0.7, 0.16), (0.8, 0), (0.92, 0.05))
    pose.R.fwd, pose.R.elbow = 40 + 58 * u, 24 + 20 * max(0, u)
    pose.tool = (94 - 90 * u, -90, 0)
    pose.chest = (28 - 42 * u, 0, 0)
    return pose


def w_crop(who, p):
    """Мотыга: два коротких удара по земле и подтянуть к себе."""
    pose = Pose()
    u = keys(p, (0, 0.1), (0.16, 1), (0.28, -0.05), (0.36, 0.12), (0.52, 1.0), (0.64, -0.05), (0.72, 0.0), (0.9, 0.1))
    pull = keys(p, (0.66, 0), (0.88, 1), (0.98, 0))
    pose.crouch(17 - 8 * u + 5 * pull, 12)
    pose.R = Arm(42 + 28 * u - 26 * pull, 6, 39, 34 + 30 * u + 26 * pull)
    pose.tool, pose.slide = (-52 - 62 * u + 10 * pull, 90, 0), -0.13
    pose.grip = (0, 0.17, 0)
    pose.chest = (26 - 24 * u, 0, 0)
    pose.head = (-8 + 12 * u, 0, 7 * wave(p))
    pose.squash = 0.045 * u - 0.05 * hop(p, 0.26, 0.4) - 0.05 * hop(p, 0.62, 0.76)
    pose.hat = 0.018 * (hop(p, 0.28, 0.44) + hop(p, 0.64, 0.8))
    return pose


def w_quarrying(who, p):
    """Лопата: воткнуть, поднять, бросить через плечо в сторону."""
    pose = Pose()
    dig = keys(p, (0, 0.2), (0.16, 1), (0.28, 0.9), (0.42, 0), (0.9, 0))
    toss = keys(p, (0.34, 0), (0.44, -0.25), (0.58, 1.1), (0.68, 1), (0.92, 0))
    pose.crouch(12 + 22 * dig, 14)
    pose.R = Arm(42 + 14 * dig + 26 * max(0, toss), 6, 18, 38 - 14 * dig + 14 * toss)
    pose.tool = (-46 - 6 * dig - 62 * max(0, toss), 90, 0)
    pose.grip = (0, 0.14, 0)
    pose.chest = (20 + 12 * dig - 18 * toss, 38 * toss, -8 * toss)
    pose.hips = (0, 12 * toss, 0)
    pose.head = (-10 + 6 * toss, 12 * toss, 6 * toss)
    pose.squash = -0.07 * dig + 0.08 * hop(p, 0.46, 0.68)
    pose.hat = 0.02 * hop(p, 0.55, 0.75)
    return pose


def w_livestock(who, p):
    """Раскачать ведро и щедро плеснуть корм вперёд."""
    pose = Pose()
    a = keys(p, (0, 0), (0.18, -34), (0.36, 34), (0.52, -44), (0.70, 88), (0.8, 78), (0.97, 0))
    pour = keys(p, (0.56, 0), (0.71, 1), (0.8, 0.9), (0.95, 0))
    pose.crouch(8 + 12 * hop(p, 0.42, 0.68), 10)
    pose.R = Arm(a, 24, -34 * pour, 24 + 4 * pour)  # сбоку: дно ведра идёт назад, мимо груди
    pose.tool = (-0.35 * a + 100 * pour, 0, 0)
    pose.L = Arm(10 - a * 0.5, 26 + 34 * pour, 0, 26)
    pose.chest = (6 - a * 0.10 + 12 * pour, a * 0.18, -5)
    pose.head = (-4 - 6 * pour, -a * 0.1, 8 * wave(2 * p))
    pose.squash = 0.06 * pour - 0.05 * hop(p, 0.44, 0.62)
    pose.hat = 0.03 * hop(p, 0.68, 0.88)
    return pose


def w_manufacture(who, p):
    """Гаечный ключ: три быстрых рывка с отскоком, затем довольный кивок."""
    pose = Pose()
    turn = keys(p, (0, 40), (0.09, -48), (0.15, -36), (0.25, 44), (0.34, -48), (0.40, -36), (0.5, 44), (0.6, -54), (0.67, -38), (0.9, 40))
    nod = hop(p, 0.68, 0.94)
    pull = turn / 48
    pose.crouch(13 - 3 * pull, 10)
    pose.R = Arm(52, 8 + 6 * pull, 16, 62 - 10 * pull)
    pose.tool = (18, 0, turn)
    pose.L = Arm(58, 8, 34, 58)
    pose.chest = (14 - 8 * nod, 7 * pull, 5 * pull)
    pose.head = (6 - 16 * nod + 12 * hop(p, 0.74, 0.86), 5 * pull, 9 * pull * (1 - nod))
    pose.squash = -0.025 * pull + 0.05 * nod
    pose.hat = 0.015 * nod
    return pose


def w_purchase(who, p):
    """Взять коробку с пола, подбросить с оборотом, поймать, присев, и опустить."""
    pose = Pose()
    low = keys(p, (0, 1), (0.08, 1.05), (0.26, 0), (0.80, 0), (0.95, 1))
    throw = keys(p, (0.22, 0), (0.30, -0.35), (0.38, 1), (0.56, 0.7), (0.64, -0.4), (0.74, 0))
    fly = hop(p, 0.37, 0.61)
    pose.crouch(8 + 44 * low + 22 * max(0, -throw), 16)
    for a in (pose.R, pose.L):
        a.fwd, a.out = 12 + 26 * low + 26 * throw, 0
        a.elbow = who.bend["R"] - 34 * low + 10 * throw
    pose.chest = (4 + 34 * low - 6 * throw, 0, 0)
    pose.hips = (6 * low, 0, 0)
    spin = 360 * keys(p, (0, 0), (0.37, 0), (0.61, 1), (0.999, 1)) if p < 0.999 else 0
    pose.tool = (-pose.chest[0] * 0.8 - spin, 0, 0)
    pose.toss = 0.52 * fly
    pose.head = (-20 * low - 24 * fly, 0, 8 * wave(p))
    pose.squash = -0.06 * low + 0.08 * throw
    pose.hat = 0.02 * hop(p, 0.38, 0.55)
    return pose


def w_sales(who, p):
    """Подать ящик в кузов: поворот, рывок вперёд и обратно пружинкой."""
    pose = Pose()
    turn = keys(p, (0, -40), (0.12, -48), (0.36, 42), (0.46, 36), (0.62, 38), (0.86, -44), (0.94, -36))
    push = keys(p, (0.34, 0), (0.42, -0.2), (0.52, 1.1), (0.6, 0.95), (0.72, 0))
    take = keys(p, (0, 0.8), (0.1, 1), (0.24, 0), (0.86, 0))
    pose.crouch(10 + 24 * take + 7 * push, 16)
    for a in (pose.R, pose.L):
        a.fwd, a.out = 8 + 62 * push + 16 * take, 0
        a.elbow = who.bend["R"] - 40 * push - 12 * take
    pose.hips = (0, turn * 0.35, 0)
    pose.chest = (6 + 22 * push + 18 * take, turn * 0.75, 0)
    pose.tool = (-pose.chest[0] * 0.8, 0, 0)
    pose.head = (-8 - 12 * push - 10 * take, turn * 0.25, 5 * wave(2 * p))
    pose.squash = 0.06 * hop(p, 0.2, 0.36) + 0.05 * push - 0.05 * take
    return pose


def w_retail(who, p):
    """Сканер: пик слева, пик справа, пик в середине."""
    pose = Pose()
    aim = keys(p, (0, 26), (0.12, 30), (0.3, -24), (0.42, -28), (0.62, 4), (0.76, 2))
    beep = hop(p, 0.06, 0.18) + hop(p, 0.36, 0.48) + hop(p, 0.68, 0.8)
    pose.crouch(8 + 7 * beep)
    pose.R = Arm(58 + 10 * beep, 8, 22 + aim * 0.8, 46 - 26 * beep)
    pose.tool = (52 + 12 * beep, 0, 0)
    pose.L = Arm(40, 16, 26, 72 + 14 * wave(3 * p))
    pose.chest = (7 + 6 * beep, aim * 0.6, 0)
    pose.head = (3 + 7 * beep, aim * 0.5, 9 * wave(p, 0.1))
    pose.squash = -0.045 * beep
    pose.head_pop = 0.03 * beep
    return pose


def w_advertise(who, p):
    """Листовки направо и налево, с зазывающим взмахом."""
    pose = Pose()
    s = keys(p, (0, 0), (0.16, 1), (0.3, 1), (0.5, 0), (0.66, -1), (0.8, -1))
    out = hop(p, 0.06, 0.4) + hop(p, 0.56, 0.9)
    b = wave(4 * p)
    pose.crouch(8 + 5 * (1 + b) / 2)
    pose.R = Arm(44 + 34 * out, 10, 16 + 16 * s, 66 - 46 * out)
    pose.tool = (-8 + 12 * out, 0, 10 * b)
    pose.L = Arm(16, 112 + 14 * b, 0, 46 + 26 * b, 0, 20 * wave(4 * p, 0.1))
    pose.chest = (4 + 10 * out, 26 * s, 6 * b)
    pose.hips = (0, 8 * s, -4 * b)
    pose.head = (-8, 14 * s, -9 * b)
    pose.squash = 0.03 * b
    pose.side = 0.015 * s
    return pose


def desk(p, look=0):
    """Общая поза с документом перед собой."""
    pose = Pose()
    pose.crouch(6 + 3 * wave(2 * p))
    pose.R = Arm(46, 4, 34, 66)
    pose.tool = (-24, 0, 0)
    pose.chest = (5, look * 0.3, 0)
    pose.head = (15, look, 0)
    return pose


def w_bankdep(who, p):
    """Печать в сберкнижку: два хлопка с замахом."""
    pose = desk(p)
    up = keys(p, (0, 0.3), (0.16, 1), (0.27, 0), (0.33, 0.15), (0.5, 1), (0.61, 0), (0.67, 0.1), (0.9, 0.3))
    hit = hop(p, 0.25, 0.38) + hop(p, 0.59, 0.72)
    pose.grip, pose.grip_shift = (0, 0.03, 0.035), (0.025 * up, 0.065 * up, 0.025 * up)
    pose.R.inn = 49
    pose.tool = (-52, 0, 0)
    pose.crouch(9 * hit)
    pose.head = (17 - 16 * hop(p, 0.7, 0.98), 0, 9 * up - 4)
    pose.chest = (7 + 6 * hit, 0, 5 * up)
    pose.squash = 0.03 * up - 0.055 * hit
    return pose


def w_banklend(who, p):
    """Договор: быстро подписать, вскинуть бровью-головой и кивнуть."""
    pose = desk(p)
    write = keys(p, (0, 1), (0.55, 1), (0.66, 0), (0.9, 0))
    pose.grip = (-0.035 + 0.05 * wave(5 * p) * write, 0.05 - 0.12 * min(1, p / 0.55) * write * (p < 0.9), 0.03)
    pose.grip_shift = (0.10 * (1 - write), 0.09 * (1 - write), 0.05 * (1 - write))
    pose.R = Arm(54, 4, 58, 34)
    nod = hop(p, 0.64, 0.78) + hop(p, 0.78, 0.92)
    pose.tool = (-40 + 10 * (1 - write), 0, 0)
    pose.head = (17 * write - 6 * (1 - write) + 17 * nod, 0, 6 * wave(5 * p) * write)
    pose.squash = -0.03 * nod + 0.012 * wave(5 * p) * write
    pose.chest = (6, 0, 3 * wave(5 * p) * write)
    return pose


def w_bankmort(who, p):
    """План квартиры: показать клиенту слева и справа и ткнуть пальцем."""
    pose = desk(p)
    s = keys(p, (0, 1), (0.3, 1), (0.5, -1), (0.8, -1))
    tap = hop(p, 0.06, 0.16) + hop(p, 0.18, 0.28) + hop(p, 0.56, 0.66) + hop(p, 0.68, 0.78)
    pose.R = Arm(62, 4, 45, 60)
    pose.tool = (4, 0, 6 * s)
    pose.grip = (0.04, 0.02, 0.035)
    pose.grip_shift = (0.04 * (1 - tap), 0.02 * (1 - tap), 0.10 * (1 - tap))
    pose.chest = (4 + 3 * tap, 22 * s, 5 * s)
    pose.head = (3, 12 * s, 9 * s)
    pose.side = 0.02 * s
    pose.squash = -0.02 * tap + 0.03 * hop(p, 0.32, 0.5) + 0.03 * hop(p, 0.82, 1.0)
    return pose


def w_research(who, p):
    """Колба: взболтать, присмотреться — и подскочить от открытия."""
    pose = Pose()
    mix = keys(p, (0, 1), (0.44, 1), (0.52, 0), (0.9, 0), (0.98, 1))
    wow = keys(p, (0.56, 0), (0.60, -0.3), (0.70, 1), (0.84, 1), (0.96, 0))
    peek = hop(p, 0.44, 0.64)
    w = 7 * p
    pose.crouch(8 + 20 * peek + 4 * mix * (1 + wave(w)) / 2)
    pose.R = Arm(58 + 40 * max(0, wow), 8, 20 - 18 * max(0, wow), 74 - 24 * max(0, wow) + 9 * mix * wave(w))
    pose.tool = (16 * mix * wave(w), 0, 24 * mix * wave(w, 0.25))
    pose.L = Arm(28 + 30 * mix, 12 + 112 * max(0, wow), 12 * mix, 70 - 26 * max(0, wow))
    pose.air = 0.09 * hop(p, 0.65, 0.84)
    pose.chest = (6 + 13 * peek - 8 * max(0, wow), 0, 4 * mix * wave(w, 0.1))
    pose.head = (8 + 8 * peek - 16 * max(0, wow), -14 * mix - 6 * peek, 7 * mix * wave(w, 0.15))
    pose.squash = -0.06 * peek + 0.10 * hop(p, 0.63, 0.78) - 0.08 * hop(p, 0.84, 0.95)
    pose.head_pop = 0.05 * max(0, wow)
    return pose


def w_fleet(who, p):
    """Ключ для колёс: раскрутить крест двумя руками, потом дожать."""
    pose = Pose()
    spin = 720 * keys(p, (0, 0), (0.62, 1), (0.999, 1)) if p < 0.999 else 0
    tight = hop(p, 0.64, 0.78) + hop(p, 0.8, 0.94)
    a = radians(spin)
    pose.crouch(24 + 6 * wave(2 * p) + 10 * tight, 18)
    pose.R = Arm(66, 6, 30, 30 + 6 * sin(a))
    pose.tool = (12, 0, spin + 18 * tight)
    pose.L = Arm(64 + 13 * sin(a), 8, 32 + 10 * cos(a), 38 - 10 * sin(a))
    pose.chest = (15 + 5 * tight, 7 * sin(a), 5 * cos(a) - 8 * tight)
    pose.head = (-3, 4 * sin(a), 7 * cos(a))
    pose.squash = 0.02 * sin(2 * a) - 0.06 * tight
    pose.hat = 0.012 * tight
    return pose


# Клипы: имя -> (функция, секунд, повторяется)
def clips(age, unit):
    fast = {"child": 0.72, "adult": 1.0, "senior": 1.25}[age]

    def sec(t):
        return max(8, round(t * fast * FPS)) / FPS

    out = {
        "idle": (idle, sec(1.9), True),
        "walk": (walk, sec(0.70), True),
        "run": (run, sec(0.50), True),
        "wave": (greet, sec(1.3), False),
        "jump": (jump, sec(1.0), False),
    }
    if unit == "street":
        out["dance"] = (dance, sec(2.2), True)
    else:
        out["work"] = (globals()["w_" + unit], WORK_SECONDS[unit], True)
    if age == "child":
        out["skip"] = (skip, 0.6, True)
        out["cartwheel"] = (cartwheel, 0.9, False)
    return out


WORK_SECONDS = dict(
    logging=1.0, crop=1.1, livestock=1.3, mining=0.9, quarrying=1.1, manufacture=1.2, purchase=1.6, sales=1.3,
    retail=1.2, advertise=1.2, bankdep=1.0, banklend=1.4, bankmort=1.4, research=1.6, fleet=1.2,
)


class Actor(Body):
    """Человек с возрастом и работой."""

    def __init__(self, nodes, height, age, unit):
        super().__init__(nodes, height)
        self.age, self.unit = age, unit
        self.zest = {"child": 1.2, "adult": 1.0, "senior": 0.72}[age]

    def bake(self, func, seconds):
        """Все кадры клипа; последний равен первому."""
        n = round(seconds * FPS)
        self.guess = None

        def pose(p):
            out = func(self, p)
            if self.unit == "quarrying" and func is not w_quarrying:
                out.slide = 0.07  # длинная лопата не чиркает по земле
            return out

        self.solve(pose(0.0))
        frames = [self.solve(pose(i / n)) for i in range(n)]
        return frames + [frames[0]]
