"""Чтение и запись .glb без зависимостей, кроме numpy (он есть в Python внутри Blender).

Меш здесь — тройка массивов (pos[N,3], nrm[N,3], tri[M,3]). Оси glTF: Y вверх, правая тройка.
"""
import json
import struct

import numpy as np

_TYPES = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
_WIDTH = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


def _quat(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                     [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


def read(path):
    """[(имя меша, pos, nrm, tri)] с учётом сдвига, поворота и масштаба узла (узлы верхнего уровня, без иерархии)."""
    raw = open(path, "rb").read()
    assert raw[:4] == b"glTF", path
    n = struct.unpack("<I", raw[12:16])[0]
    doc, body = json.loads(raw[20:20 + n]), raw[28 + n:]

    def accessor(i):
        a = doc["accessors"][i]
        v = doc["bufferViews"][a["bufferView"]]
        w = _WIDTH[a["type"]]
        assert "byteStride" not in v and "sparse" not in a
        start = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(body, _TYPES[a["componentType"]], a["count"] * w, start).reshape(-1, w)

    out = []
    for node in doc["nodes"]:
        assert "children" not in node and "matrix" not in node, (path, node)
        mesh = doc["meshes"][node["mesh"]]
        assert len(mesh["primitives"]) == 1, (path, node)
        p = mesh["primitives"][0]
        pos = accessor(p["attributes"]["POSITION"]).astype(np.float64)
        nrm = accessor(p["attributes"]["NORMAL"]).astype(np.float64)
        tri = accessor(p["indices"]).reshape(-1, 3).astype(np.int64)
        scale = np.array(node.get("scale", (1, 1, 1)), float)
        assert (scale > 0).all()
        rot = _quat(node.get("rotation", (0, 0, 0, 1)))
        pos = (pos * scale) @ rot.T + np.array(node.get("translation", (0, 0, 0)), float)
        nrm = (nrm / scale) @ rot.T
        nrm /= np.maximum(np.linalg.norm(nrm, axis=1, keepdims=True), 1e-12)
        out.append((node["name"], pos, nrm, tri))
    return out


def weld(pos, nrm, uv, tri):
    """Убрать совпадающие вершины (положение + нормаль + развёртка): вид тот же, вершин меньше."""
    key = np.concatenate([np.round(pos, 4), np.round(nrm, 3), np.round(uv, 4)], axis=1) + 0.0
    _, first, inv = np.unique(key, axis=0, return_index=True, return_inverse=True)
    inv = inv.reshape(-1)
    order = np.argsort(first, kind="stable")  # порядок вершин как в исходнике: лучше для кэша вершин
    rank = np.empty_like(order)
    rank[order] = np.arange(len(order))
    keep = first[order]
    return pos[keep], nrm[keep], uv[keep], rank[inv[tri]]


def write(path, scenes):
    """scenes: [(имя сцены, [(имя меша, сдвиг, pos, nrm, uv, tri)])]. Сцена 0 — та, что открывается по умолчанию."""
    body = bytearray()
    doc = {"asset": {"version": "2.0", "generator": "denezhnaya-imperiya tools/blender/convert.py"},
           "scene": 0, "scenes": [], "nodes": [], "meshes": [], "accessors": [], "bufferViews": []}

    def push(a, kind, target, bounds=False):
        while len(body) % 4:
            body.append(0)
        doc["bufferViews"].append({"buffer": 0, "byteOffset": len(body), "byteLength": a.nbytes, "target": target})
        acc = {"bufferView": len(doc["bufferViews"]) - 1, "count": len(a), "type": kind,
               "componentType": {np.dtype(np.uint16): 5123, np.dtype(np.uint32): 5125, np.dtype(np.float32): 5126}[a.dtype]}
        if bounds:
            acc["min"], acc["max"] = [float(x) for x in a.min(0)], [float(x) for x in a.max(0)]
        body.extend(a.tobytes())
        doc["accessors"].append(acc)
        return len(doc["accessors"]) - 1

    for scene, meshes in scenes:
        nodes = []
        for name, shift, pos, nrm, uv, tri in meshes:
            pos, nrm, uv, tri = weld(pos, nrm, uv, tri)
            idx = tri.reshape(-1).astype(np.uint16 if len(pos) < 65535 else np.uint32)
            doc["meshes"].append({"name": name, "primitives": [{
                "attributes": {"POSITION": push(pos.astype(np.float32), "VEC3", 34962, True),
                               "NORMAL": push(nrm.astype(np.float32), "VEC3", 34962),
                               "TEXCOORD_0": push(uv.astype(np.float32), "VEC2", 34962)},
                "indices": push(idx, "SCALAR", 34963)}]})
            node = {"name": name, "mesh": len(doc["meshes"]) - 1}
            if any(shift):
                node["translation"] = [float(x) for x in shift]
            nodes.append(len(doc["nodes"]))
            doc["nodes"].append(node)
        doc["scenes"].append({"name": scene, "nodes": nodes})
    while len(body) % 4:
        body.append(0)
    doc["buffers"] = [{"byteLength": len(body)}]
    head = json.dumps(doc, ensure_ascii=False, separators=(",", ":")).encode()
    head += b" " * (-len(head) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, 28 + len(head) + len(body)))
        f.write(struct.pack("<I4s", len(head), b"JSON") + head)
        f.write(struct.pack("<I4s", len(body), b"BIN\0") + body)


def uv_box(pos, nrm):
    """Развёртка «коробкой» по главной оси нормали: 1 повтор текстуры = 8 единиц, как в buildings.py (uv_box)."""
    ax = np.abs(nrm).argmax(1)
    u = np.where(ax == 0, pos[:, 2], pos[:, 0])
    v = np.where(ax == 1, pos[:, 2], pos[:, 1])
    return np.stack([u, v], 1) / 8
