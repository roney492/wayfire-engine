"""Writes hand.glb from the CC0 base mesh of MPFB2: the left hand with 4 cm of forearm, closed at
the cut, its vertices pulled by four bones at most and tinted. CC0.txt says where the inputs are
from. Standard library only:

    python -I make.py base.obj weights.mixamo.json rig.mixamo.json hand.glb
"""

import json
import math
import struct
import sys

FINGERS = ["Thumb", "Index", "Middle", "Ring", "Pinky"]
# the joints of hand.glb, in this order: finger f's joint k is 2 + 4 f + k, its fourth the tip
NAMES = ["ForeArm", "Hand"] + [f"{f}{k}" for f in FINGERS for k in (1, 2, 3, 4)]
STUB = 0.4  # how much forearm, in the mesh's decimetres
METRES = 0.1

# what a vertex's colour is multiplied by, before all are evened out to average 1
NAIL = (1.09, 1.01, 1.03)
KNUCKLE = (0.95, 0.91, 0.90)
PALM = (1.05, 1.02, 1.00)


def add(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def sub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def mul(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def unit(a):
    length = math.sqrt(dot(a, a))
    return mul(a, 1 / length) if length > 1e-9 else (0.0, 0.0, 0.0)


def off(a, way):
    """`a` without what of it goes the unit `way`."""
    return sub(a, mul(way, dot(a, way)))


def mean(points):
    return tuple(sum(c) / len(points) for c in zip(*points))


def step(low, high, x):
    t = min(max((x - low) / (high - low), 0.0), 1.0)
    return t * t * (3 - 2 * t)


def read_obj(path):
    points, body, cubes, group = [], [], {}, None
    with open(path, encoding="utf-8") as file:
        for line in file:
            words = line.split()
            if not words:
                continue
            if words[0] == "v":
                points.append(tuple(float(w) for w in words[1:4]))
            elif words[0] == "g":
                group = words[1]
            elif words[0] == "f":
                face = [int(w.split("/")[0]) - 1 for w in words[1:]]
                if group == "body":
                    body.append(face)
                else:
                    cubes.setdefault(group, set()).update(face)
    return points, body, cubes


def read_json(path, key):
    with open(path, encoding="utf-8") as file:
        return json.load(file)[key]


def main(obj, weights, rig, out):
    points, body, cubes = read_obj(obj)
    bones = read_json(rig, "bones")

    def joint(bone, end="head"):
        at = bones[f"mixamorig:Left{bone}"][end]
        if at["strategy"] == "CUBE":
            return mean([points[i] for i in sorted(cubes[at["cube_name"]])])
        return mean([points[i] for i in at["vertex_indices"]])

    # each vertex's pull by joint of hand.glb
    pull = {}
    for name, held in read_json(weights, "weights").items():
        short = name.removeprefix("mixamorig:Left").removeprefix("Hand")
        short = {"": "Hand", "ForeArm": "ForeArm"}.get(short, short)
        if name.startswith(("mixamorig:LeftHand", "mixamorig:LeftForeArm")) and short in NAMES:
            for v, w in held:
                of = pull.setdefault(v, {})
                of[NAMES.index(short)] = of.get(NAMES.index(short), 0.0) + w

    joints = [joint("ForeArm"), joint("Hand")]
    for finger in FINGERS:
        joints += [joint(f"Hand{finger}{k}") for k in (1, 2, 3)]
        joints.append(joint(f"Hand{finger}3", "tail"))

    wrist = joints[1]
    forearm = unit(sub(wrist, joints[0]))
    faces = [f for f in body if all(v in pull and dot(sub(points[v], wrist), forearm) > -STUB for v in f)]

    # the last joint of each finger is its very tip, so that the skin ends where a model's does
    for f in range(5):
        last, tip = 2 + 4 * f + 2, 2 + 4 * f + 3
        way = unit(sub(joints[tip], joints[last]))
        own = [v for v in {v for face in faces for v in face} if pull[v].get(last, 0) > 0.5]
        joints[tip] = points[max(own, key=lambda v: dot(sub(points[v], joints[last]), way))]

    # no face may go with two fingers: at a web the hand takes what is over half
    def shares(v):
        total = sum(pull[v].values())
        return [sum(pull[v].get(2 + 4 * f + k, 0) for k in range(4)) / total for f in range(5)]

    def finger_of(v):
        return next((f for f, share in enumerate(shares(v)) if share > 0.49), None)

    while True:
        joined = [face for face in faces if len({finger_of(v) for v in face} - {None}) > 1]
        if not joined:
            break
        v = min((v for v in joined[0] if finger_of(v) is not None), key=lambda v: max(shares(v)))
        f, total = finger_of(v), sum(pull[v].values())
        kept = 0.45 / shares(v)[f]
        for k in range(4):
            b = 2 + 4 * f + k
            if b in pull[v]:
                pull[v][1] = pull[v].get(1, 0) + pull[v][b] * (1 - kept)
                pull[v][b] *= kept

    used = sorted({v for face in faces for v in face})
    place = {v: i for i, v in enumerate(used)}
    at = [points[v] for v in used]
    pulls = []
    for v in used:
        most = sorted(pull[v].items(), key=lambda p: -p[1])[:4]
        total = sum(w for _, w in most)
        pulls.append([(b, w / total) for b, w in most])

    triangles = []
    for face in faces:
        a, b, c, d = (place[v] for v in face)
        if math.dist(at[a], at[c]) <= math.dist(at[b], at[d]):
            triangles += [(a, b, c), (a, c, d)]
        else:
            triangles += [(a, b, d), (b, c, d)]

    # close the cut: an edge with no other going back along it is on its rim
    edges = {(t[i], t[(i + 1) % 3]) for t in triangles for i in range(3)}
    rim = [(a, b) for a, b in sorted(edges) if (b, a) not in edges]
    centre = len(at)
    at.append(mean([at[a] for a, _ in rim]))
    pulls.append([(0, 1.0)])
    triangles += [(b, a, centre) for a, b in rim]
    volume = sum(dot(at[a], cross(at[b], at[c])) for a, b, c in triangles) / 6
    assert volume > 0, "faces turned inwards"

    normals = [(0.0, 0.0, 0.0)] * len(at)
    areas = [0.0] * len(at)
    for a, b, c in triangles:
        n = cross(sub(at[b], at[a]), sub(at[c], at[a]))
        for v in (a, b, c):
            normals[v] = add(normals[v], n)
            areas[v] += math.sqrt(dot(n, n))
    normals = [unit(n) for n in normals]

    # the hand's frame: along it, from the index finger to the little one, and out of its palm
    knuckles = [joints[2 + 4 * f] for f in range(1, 5)]
    along = unit(sub(mean(knuckles), wrist))
    across = unit(off(sub(knuckles[3], knuckles[0]), along))
    palm = mul(cross(along, across), -1)
    dorsal = mul(palm, -1)

    tints = []
    for v, p in enumerate(at):
        n, tint = normals[v], [1.0, 1.0, 1.0]

        def shade(colour, share):
            for i in range(3):
                tint[i] *= 1 + (colour[i] - 1) * share

        nail, knuckle = 0.0, 0.0
        for f in range(5):
            # the thumb's nail is turned out from the hand
            back = unit(sub(dorsal, across)) if f == 0 else dorsal
            chain = joints[2 + 4 * f : 6 + 4 * f]
            mine = shares(used[v])[f] if v < len(used) else 0.0
            if mine > 0.5:
                way = unit(sub(chain[3], chain[2]))
                u = dot(sub(p, chain[2]), way) / math.dist(chain[2], chain[3])
                facing = dot(n, unit(off(back, way)))
                nail = max(nail, step(0.36, 0.46, u) * (1 - step(0.93, 1.0, u)) * step(0.62, 0.78, facing))
            for k in range(3):
                way = unit(sub(chain[k + 1], chain[k]))
                from_joint = sub(p, chain[k])
                aside = math.hypot(*off(off(from_joint, way), unit(off(back, way))))
                if (mine > 0.5 or k == 0) and dot(from_joint, back) > 0:
                    near = (1 - step(0.03, 0.11, abs(dot(from_joint, way)))) * (1 - step(0.07, 0.12, aside))
                    knuckle = max(knuckle, near * step(0.3, 0.8, dot(n, back)))
        shade(NAIL, nail)
        shade(KNUCKLE, knuckle * (1 - nail))
        shade(PALM, step(0.1, 0.7, dot(n, palm)) * step(0.0, 0.3, dot(sub(p, wrist), along)))
        tints.append(tint)
    even = [sum(t[i] * a for t, a in zip(tints, areas)) / sum(areas) for i in range(3)]
    tints = [[t[i] / even[i] for i in range(3)] for t in tints]

    write(out, at, tints, pulls, triangles, joints)
    print(f"{len(at)} vertices, {len(triangles)} triangles, rim of {len(rim)}")


def write(path, at, tints, pulls, triangles, joints):
    at = [mul(p, METRES) for p in at]
    padded = [p + [(0, 0.0)] * (4 - len(p)) for p in pulls]
    parts = [
        (5126, "VEC3", len(at), b"".join(struct.pack("<3f", *p) for p in at)),
        (5126, "VEC3", len(at), b"".join(struct.pack("<3f", *t) for t in tints)),
        (5121, "VEC4", len(at), b"".join(struct.pack("<4B", *(b for b, _ in p)) for p in padded)),
        (5126, "VEC4", len(at), b"".join(struct.pack("<4f", *(w for _, w in p)) for p in padded)),
        (5123, "SCALAR", 3 * len(triangles), b"".join(struct.pack("<3H", *t) for t in triangles)),
    ]
    binary, views, accessors = b"", [], []
    for i, (part, kind, count, data) in enumerate(parts):
        views.append({"buffer": 0, "byteOffset": len(binary), "byteLength": len(data)})
        accessors.append({"bufferView": i, "componentType": part, "count": count, "type": kind})
        binary += data + bytes(-len(data) % 4)
    accessors[0]["min"] = [min(p[i] for p in at) for i in range(3)]
    accessors[0]["max"] = [max(p[i] for p in at) for i in range(3)]
    nodes = [{"name": name, "translation": mul(p, METRES)} for name, p in zip(NAMES, joints)]
    document = {
        "asset": {"version": "2.0", "copyright": "CC0 1.0, from MPFB2's base mesh"},
        "scene": 0,
        "scenes": [{"nodes": list(range(len(nodes) + 1))}],
        "nodes": nodes + [{"mesh": 0, "skin": 0}],
        "skins": [{"joints": list(range(len(nodes)))}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "COLOR_0": 1, "JOINTS_0": 2, "WEIGHTS_0": 3}, "indices": 4}]}],
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": views,
        "accessors": accessors,
    }
    text = json.dumps(document, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 4)
    with open(path, "wb") as file:
        file.write(struct.pack("<4sII", b"glTF", 2, 28 + len(text) + len(binary)))
        file.write(struct.pack("<I4s", len(text), b"JSON") + text)
        file.write(struct.pack("<I4s", len(binary), b"BIN\0") + binary)


if __name__ == "__main__":
    main(*sys.argv[1:])
