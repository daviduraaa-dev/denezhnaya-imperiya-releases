"""Анимировать людей из атласа в Blender. Движения — в `citizen_moves.py`.

blender --background --factory-startup --python tools/blender/animate_citizens.py -- models ВХОД ВЫХОД каталог.json [часть/частей]
blender --background --factory-startup --python tools/blender/animate_citizens.py -- sheet ВХОД снимок.png каталог.json файл:клип …
blender --background --factory-startup --python tools/blender/animate_citizens.py -- film ВХОД ролик.mp4 каталог.json секунд людей_в_ряду файл:клип,клип …
"""
import json
import sys
from pathlib import Path

import bpy
import numpy as np
from mathutils import Matrix, Vector

sys.path.insert(0, str(Path(__file__).parent))
import citizen_moves as cm  # noqa: E402

# glTF (Y вверх) → Blender (Z вверх)
C = np.array([[1, 0, 0], [0, 0, -1], [0, 1, 0]], float)
AGES = {"Ребёнок": "child", "Взрослый": "adult", "Старший возраст": "senior"}


def load(path, ages):
    """Модель на сцену: (узлы Blender по именам, Actor)."""
    old = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(path))
    new = [o for o in bpy.data.objects if o not in old]
    objects = {o.name.rsplit(".0", 1)[0] if o.name[-4:-3] == "." and o.name[-3:].isdigit() else o.name: o for o in new}
    root = objects["root"]
    order, nodes = [root], {}
    names = {o: n for n, o in objects.items()}
    for o in order:
        order += sorted(o.children, key=lambda c: names[c])
        box = np.array([v.co for v in o.data.vertices]) @ C if o.type == "MESH" else None
        nodes[names[o]] = (names.get(o.parent), np.array(o.location) @ C, box)
    actor = cm.Actor(nodes, root["height_cm"] / 100, ages[root["id"]], root["unit"])
    return objects, actor


def set_curves(action, obj, path, values):
    """Ключ на каждый кадр; у неподвижного канала — два."""
    at = np.arange(len(values))
    if np.ptp(values, axis=0).max() < 1e-5:
        at = at[[0, -1]]
    for i in range(values.shape[1]):
        curve = action.fcurve_ensure_for_datablock(obj, path, index=i)
        curve.keyframe_points.add(len(at))
        curve.keyframe_points.foreach_set("co", np.stack([at, values[at, i]], 1).ravel())
        curve.keyframe_points.foreach_set("interpolation", [1] * len(at))  # LINEAR
        curve.update()


def animate(objects, actor):
    """Каждый клип — дорожка NLA с одним именем у всех узлов: экспорт сводит её в одну анимацию.

    Набор каналов у всех клипов одинаков: проигрыватель не возвращает на место узел,
    о котором новый клип молчит.
    """
    clips = {n: actor.bake(func, seconds) for n, (func, seconds, _) in cm.clips(actor.age, actor.unit).items()}
    for node, obj in objects.items():
        channels = {"location": {}, "rotation_quaternion": {}, "scale": {}}
        for name, frames in clips.items():
            quats = [Matrix(C @ f[node][1] @ C.T).to_quaternion() for f in frames]
            for a, b in zip(quats, quats[1:]):
                b.make_compatible(a)
            channels["location"][name] = np.array([f[node][0] for f in frames]) @ C.T
            channels["rotation_quaternion"][name] = np.array(quats)
            channels["scale"][name] = np.array([f[node][2] for f in frames])[:, [0, 2, 1]]
        rest = {"location": C @ actor.nodes[node][1], "rotation_quaternion": [1, 0, 0, 0], "scale": [1, 1, 1]}
        used = [c for c, by in channels.items() if max(np.abs(v - rest[c]).max() for v in by.values()) > 1e-5]
        obj.animation_data_create()
        for name in clips if used else ():
            action = bpy.data.actions.new(f"{name}.{node}")
            obj.animation_data.action = action
            for c in used:
                set_curves(action, obj, c, channels[c][name])
            obj.animation_data.action = None
            track = obj.animation_data.nla_tracks.new()
            track.name = name
            strip = track.strips.new(name, 0, action)
            strip.action_slot = action.slots[0]


def rest_pose(path, actor):
    """Экспорт пишет в узлы случайный кадр клипа; вернуть позу покоя."""
    data = path.read_bytes()
    size = int.from_bytes(data[12:16], "little")
    gltf = json.loads(data[20:20 + size])
    channels = [{(c["target"]["node"], c["target"]["path"]) for c in a["channels"]} for a in gltf["animations"]]
    assert all(c == channels[0] for c in channels), f"{path}: у клипов разные дорожки"
    for node in gltf["nodes"]:
        for key in ("translation", "rotation", "scale"):
            node.pop(key, None)
        at = actor.nodes[node["name"]][1]
        if at.any():
            node["translation"] = [round(float(v), 7) for v in at]
    text = json.dumps(gltf, ensure_ascii=False, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    rest = data[20 + size:]
    head = b"glTF" + (2).to_bytes(4, "little") + (20 + len(text) + len(rest)).to_bytes(4, "little")
    path.write_bytes(head + len(text).to_bytes(4, "little") + b"JSON" + text + rest)


def clear():
    for data in (bpy.data.objects, bpy.data.meshes, bpy.data.actions, bpy.data.materials):
        bpy.data.batch_remove(list(data))


def models(source, target, ages, part="1/1"):
    """Все модели из папок отделов: те же детали плюс клипы."""
    bpy.context.scene.render.fps = cm.FPS
    i, n = map(int, part.split("/"))
    for path in sorted(source.glob("*/*.glb"))[i - 1::n]:
        clear()
        objects, actor = load(path, ages)
        animate(objects, actor)
        out = target / path.relative_to(source)
        out.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.export_scene.gltf(
            filepath=str(out), export_format="GLB", export_extras=True, export_yup=True,
            export_animation_mode="NLA_TRACKS", export_force_sampling=True,
            export_optimize_animation_size=True, export_optimize_animation_keep_anim_object=True,
            export_vertex_color="ACTIVE", export_all_vertex_colors=False,
            export_active_vertex_color_when_no_material=True, export_copyright="",
        )
        rest_pose(out, actor)


# ---------------------------------------------------------------- снимки


def stage(width, height, wide, center, floor=True):
    """Светлая сцена с тенями для просмотра."""
    sc = bpy.context.scene
    sc.render.engine = "BLENDER_WORKBENCH"
    s = sc.display.shading
    s.light, s.color_type = "STUDIO", "VERTEX"
    s.show_cavity, s.show_shadows, s.shadow_intensity = True, True, 0.35
    s.background_type, s.background_color = "VIEWPORT", (0.62, 0.84, 0.95)
    sc.display.light_direction = (0.4, 0.75, 0.5)
    sc.view_settings.view_transform = "Standard"
    sc.render.resolution_x, sc.render.resolution_y, sc.render.fps = width, height, cm.FPS
    cam = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    sc.collection.objects.link(cam)
    sc.camera = cam
    cam.data.type, cam.data.ortho_scale = "ORTHO", wide
    c = Vector(center)
    cam.location = c + Vector((5, -14, 3.2))
    cam.rotation_euler = (c - cam.location).to_track_quat("-Z", "Y").to_euler()
    return sc


def put(objects, frame, shift):
    for node, obj in objects.items():
        at, r, s = frame[node]
        obj.location = Vector(C @ at) + (Vector(shift) if node == "root" else Vector())
        obj.rotation_quaternion = Matrix(C @ r @ C.T).to_quaternion()
        obj.scale = (s[0], s[2], s[1])


def copy(objects):
    """Второй такой же человек с теми же сетками."""
    new = {n: o.copy() for n, o in objects.items()}
    names = {o: n for n, o in objects.items()}
    for n, o in new.items():
        bpy.context.scene.collection.objects.link(o)
        if objects[n].parent:
            o.parent = new[names[objects[n].parent]]
    return new


def tile(shift, w, color):
    bpy.ops.mesh.primitive_plane_add(size=1, location=(shift[0], shift[1], shift[2] - 0.004))
    o = bpy.context.object
    o.scale = (w, 1.1, 1)
    layer = o.data.color_attributes.new("c", "FLOAT_COLOR", "POINT")
    for d in layer.data:
        d.color = (*color, 1)


def sheet(source, out, ages, *what, columns=9):
    """Лист: строка — клип, столбцы — его фазы."""
    clear()
    dx, dz = 1.5, 2.5
    for row, item in enumerate(what):
        file, clip = item.split(":")
        objects, actor = load(source / file, ages)
        func, seconds, _ = cm.clips(actor.age, actor.unit)[clip]
        frames = actor.bake(func, seconds)
        for col in range(columns):
            objects = objects if col == 0 else copy(objects)
            shift = (col * dx, 0, -row * dz)
            put(objects, frames[round(col / columns * (len(frames) - 1))], shift)
            tile(shift, 1.1, (0.35, 0.6, 0.3))
    h = len(what)
    stage(1800, int(1800 * h * dz / (columns * dx)), columns * dx if columns * dx > h * dz else h * dz,
          ((columns - 1) * dx / 2, 0, 0.95 - (h - 1) * dz / 2))
    bpy.context.scene.render.filepath = str(out)
    bpy.ops.render.render(write_still=True)


def film(source, out, ages, seconds, per, *what):
    """Ролик MP4: люди рядами, у каждого клипы по очереди."""
    clear()
    dx, cast = 1.45, []
    per = int(per)
    rows = (len(what) + per - 1) // per
    for i, item in enumerate(what):
        file, names = item.split(":")
        objects, actor = load(source / file, ages)
        table = cm.clips(actor.age, actor.unit)
        shift = ((i % per) * dx, 0, -(i // per) * 2.5)
        cast.append((objects, shift, [actor.bake(*table[n][:2]) for n in names.split(",")]))
        tile(shift, 1.2, (0.35, 0.6, 0.3))
    wide = per * dx
    sc = stage(1280, int(1280 * rows * 2.5 / wide) // 2 * 2, max(wide, rows * 2.5), ((per - 1) * dx / 2, 0, 0.98 - (rows - 1) * 1.25))
    total = int(float(seconds) * cm.FPS)

    def pose(scene, *_):
        t = scene.frame_current
        for objects, shift, series in cast:
            frames = series[t * len(series) // total]
            put(objects, frames[t % (len(frames) - 1)], shift)

    bpy.app.handlers.frame_change_pre.append(pose)
    sc.frame_start, sc.frame_end = 0, total - 1
    sc.render.image_settings.media_type = "VIDEO"
    sc.render.ffmpeg.format, sc.render.ffmpeg.codec = "MPEG4", "H264"
    sc.render.ffmpeg.constant_rate_factor = "MEDIUM"
    sc.render.filepath = str(out)
    bpy.ops.render.render(animation=True)


def main():
    mode, source, out, catalog, *rest = sys.argv[sys.argv.index("--") + 1:]
    people = json.loads(Path(catalog).read_text(encoding="utf-8"))["variants"]
    ages = {p["id"]: AGES[p["age"]] for p in people}
    bpy.ops.wm.read_factory_settings(use_empty=True)
    {"models": models, "sheet": sheet, "film": film}[mode](Path(source), Path(out).resolve(), ages, *rest)


main()
