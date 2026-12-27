"""Makes assets/rogue/rogue.glb from KayKit's Rogue_Hooded.glb (see assets/rogue/CC0.txt):
python -I rogue.py Rogue_Hooded.glb assets/rogue/rogue.glb   (needs numpy)

The engine reads one mesh with one picture, so the six body parts are joined. The weapons go, and the
cape, which with no cloth hid the legs from behind. Only the clips the demo plays are kept. And it is
made less of a toddler, to sit better in the valley: the head smaller, the legs longer."""
import json
import struct
import sys

import numpy as np

CLIPS = ['Idle', 'Walking_A', 'Running_B', 'Jump_Idle']
HEAD, LEGS = 0.6, 1.9
TYPES = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4, 'MAT4': 16}

data = open(sys.argv[1], 'rb').read()
n = struct.unpack_from('<I', data, 12)[0]
g = json.loads(data[20:20 + n])
blob = data[28 + n:]


def read(i):
    a = g['accessors'][i]
    v = g['bufferViews'][a['bufferView']]
    kind = TYPES[a['componentType']]
    width = WIDTH[a['type']]
    at = v.get('byteOffset', 0) + a.get('byteOffset', 0)
    step = v.get('byteStride') or width * kind().itemsize
    rows = [np.frombuffer(blob, kind, width, at + k * step) for k in range(a['count'])]
    return np.array(rows)


nodes = g['nodes']
skin = g['skins'][0]

parts = {k: [] for k in ['POSITION', 'NORMAL', 'TEXCOORD_0', 'JOINTS_0', 'WEIGHTS_0']}
indices, count = [], 0
for node in nodes:
    if node.get('skin') != 0:
        continue
    for prim in g['meshes'][node['mesh']]['primitives']:
        a = prim['attributes']
        position = read(a['POSITION'])
        for key, value in zip(parts, [position] + [read(a[k]) for k in ['NORMAL', 'TEXCOORD_0', 'JOINTS_0', 'WEIGHTS_0']]):
            parts[key].append(value)
        indices.append(read(prim['indices']).astype(np.uint32) + count)
        count += len(position)

names = [nodes[j]['name'] for j in skin['joints']]
binds = [np.linalg.inv(m.reshape(4, 4).T) for m in read(skin['inverseBindMatrices']).astype(np.float64)]
height = {name: m[1, 3] for name, m in zip(names, binds)}
ankle, hip, neck = height['foot.l'], height['upperleg.l'], height['head']
up = (hip - ankle) * (LEGS - 1)
kinds = ['leg' if n.startswith(('upperleg', 'lowerleg')) else 'foot' if n.startswith(('foot.', 'toes.'))
         else 'head' if n == 'head' else 'body' for n in names]

# every vertex by the bones that pull it
position, normal = np.concatenate(parts['POSITION']).astype(np.float64), np.concatenate(parts['NORMAL']).astype(np.float64)
joints, weights = np.concatenate(parts['JOINTS_0']), np.concatenate(parts['WEIGHTS_0']).astype(np.float64)
weights /= weights.sum(1, keepdims=True)
moved = {kind: position.copy() for kind in ['leg', 'foot', 'head', 'body']}
moved['leg'][:, 1] = np.where(position[:, 1] > ankle, ankle + (position[:, 1] - ankle) * LEGS, position[:, 1])
moved['head'] = [0, neck, 0] + (position - [0, neck, 0]) * HEAD + [0, up, 0]
moved['body'][:, 1] += up
held = np.stack([moved[kind] for kind in kinds])
parts['POSITION'] = [sum(weights[:, k, None] * held[joints[:, k], np.arange(len(position))] for k in range(4))]
leg = sum(weights[:, k] * np.isin(joints[:, k], [i for i, kind in enumerate(kinds) if kind == 'leg']) for k in range(4))
normal[:, 1] /= 1 + (LEGS - 1) * leg
parts['NORMAL'] = [normal / np.linalg.norm(normal, axis=1, keepdims=True)]


def longer(node, at):
    """Where a bone now sits from its parent."""
    name = nodes[node].get('name', '')
    if name == 'hips':
        return at + [0, up, 0]
    return at * LEGS if name.startswith(('lowerleg', 'foot.')) else at


# the joints go with the flesh
for k, (name, kind) in enumerate(zip(names, kinds)):
    y = binds[k][1, 3]
    if kind == 'leg':
        binds[k][1, 3] = ankle + (y - ankle) * LEGS
    elif kind != 'foot' and name != 'root' and not name.startswith(('control', 'IK', 'kneeIK', 'heelIK', 'handIK', 'elbowIK')):
        binds[k][1, 3] += up
for i, node in enumerate(nodes):
    if 'translation' in node:
        node['translation'] = longer(i, np.array(node['translation'], float)).tolist()

out, views, accessors = bytearray(), [], []


def view(raw):
    out.extend(b'\0' * (-len(out) % 4))
    views.append({'buffer': 0, 'byteOffset': len(out), 'byteLength': len(raw)})
    out.extend(raw)
    return len(views) - 1


def add(array, component, kind, bounds=False):
    array = np.ascontiguousarray(array, TYPES[component]).reshape(len(array), -1)
    a = {'bufferView': view(array.tobytes()), 'componentType': component, 'count': len(array), 'type': kind}
    if bounds:
        a['min'], a['max'] = array.min(0).tolist(), array.max(0).tolist()
    accessors.append(a)
    return len(accessors) - 1


attributes = {}
for key, component, kind in [('POSITION', 5126, 'VEC3'), ('NORMAL', 5126, 'VEC3'), ('TEXCOORD_0', 5126, 'VEC2'),
                             ('JOINTS_0', 5121, 'VEC4'), ('WEIGHTS_0', 5126, 'VEC4')]:
    attributes[key] = add(np.concatenate(parts[key]), component, kind, key == 'POSITION')
prim = {'attributes': attributes, 'indices': add(np.concatenate(indices), 5123, 'SCALAR'), 'material': 0}
skin['inverseBindMatrices'] = add(np.array([np.linalg.inv(m).T.reshape(16) for m in binds]), 5126, 'MAT4')

animations = []
for name in CLIPS:
    clip = next(a for a in g['animations'] if a['name'] == name)
    times, samplers = {}, []
    targets = {c['sampler']: c['target'] for c in clip['channels']}
    for k, s in enumerate(clip['samplers']):
        if s['input'] not in times:
            times[s['input']] = add(read(s['input']), 5126, 'SCALAR', True)
        values = read(s['output'])
        kind = g['accessors'][s['output']]['type']
        assert g['accessors'][s['output']]['componentType'] == 5126
        if targets[k]['path'] == 'translation':
            values = longer(targets[k]['node'], values)
        samplers.append(dict(s, input=times[s['input']], output=add(values, 5126, kind)))
    animations.append({'name': name, 'channels': clip['channels'], 'samplers': samplers})

for node in nodes:
    node.pop('mesh', None)
    node.pop('skin', None)
nodes.append({'name': 'Body', 'mesh': 0, 'skin': 0})
rig = next(i for i, node in enumerate(nodes) if node.get('name') == 'Rig')
nodes[rig]['children'].append(len(nodes) - 1)

image = g['images'][0]
v = g['bufferViews'][image['bufferView']]
image['bufferView'] = view(blob[v.get('byteOffset', 0):v.get('byteOffset', 0) + v['byteLength']])

out.extend(b'\0' * (-len(out) % 4))
g.update(meshes=[{'name': 'Rogue', 'primitives': [prim]}], animations=animations, accessors=accessors,
         bufferViews=views, buffers=[{'byteLength': len(out)}], images=[image])
text = json.dumps(g, separators=(',', ':')).encode()
text += b' ' * (-len(text) % 4)
with open(sys.argv[2], 'wb') as f:
    f.write(struct.pack('<III', 0x46546C67, 2, 28 + len(text) + len(out)))
    f.write(struct.pack('<II', len(text), 0x4E4F534A) + text)
    f.write(struct.pack('<II', len(out), 0x004E4942) + out)
print(count, 'vertices,', sum(map(len, indices)) // 3, 'triangles,', 28 + len(text) + len(out), 'bytes')
