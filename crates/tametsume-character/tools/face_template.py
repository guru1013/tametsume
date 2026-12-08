"""Sample the face surface of a VRoid-style VRM 0.x head into src/face_template.rs.

    python face_template.py <model.vrm>

Only numbers come out: how far the skin is from an upright axis over a grid of heights and
angles. (The avatar's shading normals were tried and left out: under this crate's lighting they
draw patches at the mouth and chin.) The checked-in table was sampled from a CC0 sample avatar.
Units are head heights (chin 0, top of the face mesh 1), the face toward +Z.

The samples are not used quite as they are. A face with painted eyes has no eyeball behind a
lid opening and its eyes are drawn larger than the avatar's, so around the eyes the table is
smoothed, the hollow is filled partway and the outer half is brought slightly forward. The
lowest ring is drawn in so the chin closes.
"""
import json
import math
import struct
import sys
from pathlib import Path

import numpy as np

# How far the eye hollow is filled: 0 as sampled, 1 flat across.
SOCKET_FILL = 0.6
# How far the face is brought forward under the outer half of a drawn eye, which is wider than
# the sampled one and would otherwise slip round the side at three quarters.
EYE_LIFT = 0.012
# Where the sampling axis stands (z) at each height: well inside the head.
AXIS = [(0.0, 0.235), (0.05, 0.175), (0.10, 0.12), (0.18, 0.06), (0.28, 0.03), (0.45, 0.02), (0.65, 0.0)]
ANGLES = [0, 1.5, 3, 4.5, 6, 8, 10, 12, 15, 18, 21, 24, 28, 32, 36, 40, 45, 50, 55, 60, 66, 72, 78, 84, 90]
HEIGHTS = [0.004, 0.01, 0.018, 0.028, 0.04, 0.052, 0.065, 0.08, 0.095, 0.11, 0.122, 0.132, 0.14, 0.148,
           0.156, 0.165, 0.175, 0.188, 0.2, 0.212, 0.222, 0.231, 0.238, 0.245, 0.253, 0.262, 0.272, 0.285,
           0.30, 0.32, 0.34, 0.36, 0.385, 0.41, 0.43, 0.455, 0.48, 0.51, 0.55, 0.60, 0.65]


def load(path):
    b = Path(path).read_bytes()
    n = struct.unpack('<I', b[12:16])[0]
    j = json.loads(b[20:20 + n])
    blob = b[20 + n + 8:]

    def get(i):
        a = j['accessors'][i]
        v = j['bufferViews'][a['bufferView']]
        k = {'VEC3': 3, 'VEC2': 2, 'SCALAR': 1}[a['type']]
        dt = {5126: '<f4', 5125: '<u4', 5123: '<u2'}[a['componentType']]
        x = np.frombuffer(blob, dt, a['count'] * k, v.get('byteOffset', 0) + a.get('byteOffset', 0))
        return x.reshape(-1, k) if k > 1 else x.astype(int)

    primitives = j['meshes'][0]['primitives']
    name = lambda p: j['materials'][p['material']]['name']
    # The first skin primitive is the face, the second the ears.
    skin = next(p for p in primitives if '_Face_00_SKIN' in name(p))
    white = next(p for p in primitives if 'EyeWhite' in name(p))
    turn = np.array([-1, 1, -1])  # VRM 0.x faces -Z.
    return (get(skin['attributes']['POSITION']) * turn,
            get(skin['indices']).reshape(-1, 3), get(white['indices']).reshape(-1, 3))


def midline(pos, tris):
    out = []
    for t in tris:
        P = pos[t]
        for a, c in ((0, 1), (1, 2), (2, 0)):
            p, q = P[a], P[c]
            if p[0] * q[0] <= 0 and abs(q[0] - p[0]) > 1e-9:
                out.append(p + (q - p) * (-p[0] / (q[0] - p[0])))
        out += [v for v in P if abs(v[0]) < 1e-4]
    return np.array(out)


def ray(U, tris, origin, direction):
    A = U[tris[:, 0]]
    e1 = U[tris[:, 1]] - A
    e2 = U[tris[:, 2]] - A
    p = np.cross(direction, e2)
    det = (e1 * p).sum(1)
    ok = np.abs(det) > 1e-12
    inv = np.where(ok, 1 / np.where(ok, det, 1), 0)
    s = origin - A
    u = (s * p).sum(1) * inv
    q = np.cross(s, e1)
    v = (q * direction).sum(1) * inv
    t = (e2 * q).sum(1) * inv
    hit = np.nonzero(ok & (u >= -1e-6) & (v >= -1e-6) & (u + v <= 1 + 1e-6) & (t > 1e-4))[0]
    if not len(hit):
        return None
    best = hit[np.argmax(t[hit])]  # The outermost surface.
    return t[best]


def main(path):
    pos, skin, white = load(path)
    mid = midline(pos, skin)
    chin = mid[np.argmax(0.75 * mid[:, 2] - mid[:, 1])]
    height = pos[np.unique(skin)][:, 1].max() - chin[1]
    origin = np.array([0, chin[1], chin[2] - 0.30 * height])
    U = (pos - origin) / height
    eye = U[np.unique(white)]
    eye_y = (eye[:, 1].max() + eye[:, 1].min()) / 2
    mid = (mid - origin) / height
    band = mid[(mid[:, 1] > eye_y * 0.4) & (mid[:, 1] < eye_y * 0.85)]
    nose_y = band[np.argmax(band[:, 2] + 0.15 * band[:, 1])][1]

    tris = np.concatenate([skin, white])
    axis = lambda y: float(np.interp(y, *zip(*AXIS)))
    R = np.full((len(HEIGHTS), len(ANGLES)), np.nan)
    for i, y in enumerate(HEIGHTS):
        o = np.array([0.0, y, axis(y)])
        for k, a in enumerate(ANGLES):
            found = []
            for side in (1, -1):  # Both halves, averaged.
                x = math.sin(math.radians(a)) if a else 1e-4
                d = np.array([side * x, 0.0, math.cos(math.radians(a))])
                d /= np.linalg.norm(d)
                hit = ray(U, tris, o, d)
                if hit:
                    found.append(hit)
            if found:
                R[i, k] = np.mean(found)

    # Rays that went through the mouth slit hit nothing: put the surface at the lips' rim.
    rim = []
    for k in range(len(ANGLES)):
        for i, y in enumerate(HEIGHTS):
            if np.isnan(R[i, k]) and 0.12 < y < 0.145:
                R[i, k] = 0.345 / math.cos(math.radians(ANGLES[k])) - axis(y)
                rim.append((i, k))
    # Anything else missed (the far side of the forehead) copies its neighbour toward the front.
    for i in range(len(HEIGHTS)):
        for k in range(1, len(ANGLES)):
            if np.isnan(R[i, k]):
                R[i, k] = R[i, k - 1]

    # The eye openings end in the eyeballs behind them. A painted eye needs the same hollow
    # without the sharp step at the lids, so soften the table around the eyes.
    rows = [i for i, y in enumerate(HEIGHTS) if 0.29 < y < 0.47]
    cols = [k for k, a in enumerate(ANGLES) if 18 <= a <= 66]
    for _ in range(10):
        r = R.copy()
        for i in rows:
            for k in cols:
                r[i, k] = (2 * R[i, k] + R[i - 1, k] + R[i + 1, k]) / 8 + (2 * R[i, k] + R[i, k - 1] + R[i, k + 1]) / 8
        R = r

    # At three quarters the full hollow lets the bridge of the nose cut into the far eye, which
    # drawings do not do: bring it partway out toward the straight line across it.
    across = lambda a: np.array([math.sin(math.radians(a)), math.cos(math.radians(a))])
    a, b = ANGLES.index(10), ANGLES.index(60)
    for i, y in enumerate(HEIGHTS):
        amount = SOCKET_FILL * float(np.interp(y, [0.27, 0.33, 0.43, 0.49], [0, 1, 1, 0]))
        p, q = R[i, a] * across(ANGLES[a]), R[i, b] * across(ANGLES[b])
        for k in range(a + 1, b):
            line = np.linalg.solve(np.array([across(ANGLES[k]), q - p]).T, q)[0]  # Where the ray meets it.
            R[i, k] += amount * max(0.0, line - R[i, k])
        lift = EYE_LIFT * float(np.interp(y, [0.25, 0.33, 0.43, 0.52], [0, 1, 1, 0]))
        R[i] += lift * np.interp(ANGLES, [24, 40, 62, 80], [0, 1, 1, 0])

    # Close the chin: below the lowest sample the ring draws in toward the tip, which would
    # otherwise end in a flat edge.
    draw_in = np.interp(ANGLES, [0, 20, 90], [0.9, 0.75, 0.25])
    R = np.vstack([R[0] * draw_in, R])
    heights = [0.0] + HEIGHTS

    def rows_of(values, form):
        return ''.join('    [%s],\n' % ', '.join(form(v) for v in row) for row in values)

    number = lambda v: '%.4f' % v
    text = [
        '//! The face of a sample avatar as numbers, written by `tools/face_template.py`: do not edit.',
        '//! Heights are in head heights from the chin; angles are degrees from straight ahead around',
        '//! an upright axis; the face is toward +Z.',
        '// Measurements, some of which happen to fall near 1/pi.',
        '#![allow(clippy::approx_constant)]',
        '',
        '/// Where the nose tip and the eye centres sit.',
        'pub const NOSE: f32 = %.4f;' % nose_y,
        'pub const EYE: f32 = %.4f;' % eye_y,
        '/// (height, z) of the axis the radii are measured from.',
        'pub const AXIS: [(f32, f32); %d] = [%s];' % (len(AXIS), ', '.join('(%.3f, %.3f)' % a for a in AXIS)),
        '',
    ]
    out = '\n'.join(text)
    out += 'pub const ANGLES: [f32; %d] = [%s];\n' % (len(ANGLES), ', '.join('%.1f' % a for a in ANGLES))
    out += 'pub const HEIGHTS: [f32; %d] = [\n    %s,\n];\n\n' % (len(heights), ', '.join('%.3f' % h for h in heights))
    out += '/// Distance from the axis to the skin.\n#[rustfmt::skip]\n'
    out += 'pub const RADIUS: [[f32; %d]; %d] = [\n%s];\n' % (len(ANGLES), len(heights), rows_of(R, number))
    target = Path(__file__).resolve().parent.parent / 'src' / 'face_template.rs'
    target.write_text(out, encoding='utf-8', newline='\n')
    print('head %.4f m, eye %.4f, nose %.4f, %d slit samples -> %s' % (height, eye_y, nose_y, len(rim), target))


if __name__ == '__main__':
    main(sys.argv[1])
