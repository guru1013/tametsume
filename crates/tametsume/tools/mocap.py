"""Motion capture as a tametsume-clip-1: retarget a capture (BVH, ASF/AMC or a .glb action) onto a VRM skeleton.

  python mocap.py <file.bvh | file_NN.amc | glb:<file>|<action>[|<rest action>]> <skel.json> <out.clip.json>
                  [find=run|walk] [from=<frame>] [to=<frame>] [whole=1] [steps=2] [frames=0] [smooth=12]
                  [trunk=rest|upright|frame:<n>] [yaw=<deg>] [lift=0] [name=<clip name>]

It retargets rotations, not positions: each joint's world turn from the capture's rest pose, carried into the skeleton's axes
and laid on its bone through the turn between the two rest directions, so the arms' and spine's twist come along. The hips
ride at the capture's height scaled by leg length; a loop is run in place.
Reads: BVH with 100STYLE / Mixamo-style names (Hips, Spine, LeftUpLeg...) or CMU's (lfemur...), ASF/AMC (CMU), and a .glb
action on a Mixamo, Rigify (DEF-*) or UE mannequin (pelvis, spine_01...) rig.
Where: the steadiest straight stretch at speed, then `steps` steps from a left foot strike; from= starts there; from= and
to= take a one-off stretch (a jump: not looped, resampled without wrapping); whole=1 takes the whole take as one loop.
trunk: rest (default) turns each trunk bone by its rest direction; upright uses none (a capture whose pelvis-to-spine offset
is not upward); frame:<n> squares the trunk over the pelvis's own facing (read from the hip joints) at capture frame n,
whatever the rest offsets are (fixes a torso that comes out yawed or pitched a quarter turn).
yaw: the way the capture faces in degrees (a move in place has no travel to read it from). lift=0: the hips never rise
above rest (the game lifts the body in a jump, the clip only crouches). frames: resample to that many keys (0: keep the
capture's). smooth: Fourier terms kept round a loop (closes the seam; 0 = off).
A skel.json is {bone: [x, y, z] rest position in metres}, VRM bone names (J_Bip_*), y up, facing -z (as footage.py).
Check the result frame by frame: captured arms often come out stiff or wide, and a take's style is the performer's.
Mind each capture's licence (CMU: free for any use; 100STYLE: CC BY 4.0; ACCAD: CC BY 3.0). Reads files only; run it any
number of times. Needs: numpy.
"""
import json, math, sys
import numpy as np

# our bone <- the capture's joint (100STYLE names; CMU-converted files use the same set under other names, see ALIAS)
MAP = {"J_Bip_C_Hips": "Hips", "J_Bip_C_Spine": "Chest", "J_Bip_C_Chest": "Chest2", "J_Bip_C_UpperChest": "Chest4", "J_Bip_C_Neck": "Neck",
       "J_Bip_C_Head": "Head"}
for s, S in (("L", "Left"), ("R", "Right")):
    MAP.update({"J_Bip_%s_Shoulder" % s: S + "Collar", "J_Bip_%s_UpperArm" % s: S + "Shoulder", "J_Bip_%s_LowerArm" % s: S + "Elbow",
                "J_Bip_%s_Hand" % s: S + "Wrist", "J_Bip_%s_UpperLeg" % s: S + "Hip", "J_Bip_%s_LowerLeg" % s: S + "Knee",
                "J_Bip_%s_Foot" % s: S + "Ankle", "J_Bip_%s_ToeBase" % s: S + "Toe"})
# the child that gives each of our bones its rest direction (ours, theirs)
CHILD = {"J_Bip_C_Hips": ("J_Bip_C_Spine", "Chest"), "J_Bip_C_Spine": ("J_Bip_C_Chest", "Chest2"), "J_Bip_C_Chest": ("J_Bip_C_UpperChest", "Chest4"),
         "J_Bip_C_UpperChest": ("J_Bip_C_Neck", "Neck"), "J_Bip_C_Neck": ("J_Bip_C_Head", "Head")}
for s, S in (("L", "Left"), ("R", "Right")):
    CHILD.update({"J_Bip_%s_Shoulder" % s: ("J_Bip_%s_UpperArm" % s, S + "Shoulder"), "J_Bip_%s_UpperArm" % s: ("J_Bip_%s_LowerArm" % s, S + "Elbow"),
                  "J_Bip_%s_LowerArm" % s: ("J_Bip_%s_Hand" % s, S + "Wrist"), "J_Bip_%s_UpperLeg" % s: ("J_Bip_%s_LowerLeg" % s, S + "Knee"),
                  "J_Bip_%s_LowerLeg" % s: ("J_Bip_%s_Foot" % s, S + "Ankle"), "J_Bip_%s_Foot" % s: ("J_Bip_%s_ToeBase" % s, S + "Toe")})


# ---- rotations as 3x3 matrices ----
def rx(a): c, s = math.cos(a), math.sin(a); return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])
def ry(a): c, s = math.cos(a), math.sin(a); return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
def rz(a): c, s = math.cos(a), math.sin(a); return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])
AX = {"X": rx, "Y": ry, "Z": rz}


def between(a, b):
    """the smallest turn taking direction a onto b"""
    a = a / np.linalg.norm(a); b = b / np.linalg.norm(b); v = np.cross(a, b); c = float(a @ b)
    if c < -0.9999:
        p = np.cross(a, [1, 0, 0] if abs(a[0]) < 0.9 else [0, 1, 0]); p /= np.linalg.norm(p); return 2 * np.outer(p, p) - np.eye(3)
    K = np.array([[0, -v[2], v[1]], [v[2], 0, -v[0]], [-v[1], v[0], 0]]); return np.eye(3) + K + K @ K / (1 + c)


def quat(M):
    tr = np.trace(M)
    if tr > 0:
        k = 2 * math.sqrt(1 + tr); return np.array([(M[2, 1] - M[1, 2]) / k, (M[0, 2] - M[2, 0]) / k, (M[1, 0] - M[0, 1]) / k, k / 4])
    i = int(np.argmax(np.diag(M))); j, l = (i + 1) % 3, (i + 2) % 3; k = 2 * math.sqrt(max(1e-12, 1 + M[i, i] - M[j, j] - M[l, l]))
    q = np.zeros(4); q[i] = k / 4; q[j] = (M[j, i] + M[i, j]) / k; q[l] = (M[l, i] + M[i, l]) / k; q[3] = (M[l, j] - M[j, l]) / k
    return q


# ---- BVH ----
# BVH skeletons under other names (ACCAD's Open Motion Project, Mixamo-style names without the prefix): logical name -> theirs
BVH_ALIAS = {"Hips": "Hips", "Chest": "ToSpine", "Chest2": "Spine", "Chest4": "Spine1", "Neck": "Neck", "Head": "Head"}
for _S in ("Left", "Right"):
    BVH_ALIAS.update({_S + "Collar": _S + "Shoulder", _S + "Shoulder": _S + "Arm", _S + "Elbow": _S + "ForeArm", _S + "Wrist": _S + "Hand",
                      _S + "Hip": _S + "UpLeg", _S + "Knee": _S + "Leg", _S + "Ankle": _S + "Foot", _S + "Toe": _S + "ToeBase"})


# CMU-style names in a BVH (ACCAD's sprint)
BVH_CMU = {"Hips": "root", "Chest": "lowerback", "Chest2": "upperback", "Chest4": "thorax", "Neck": "neck", "Head": "head"}
for _S, _s in (("Left", "l"), ("Right", "r")):
    BVH_CMU.update({_S + "Collar": _s + "shoulderjoint", _S + "Shoulder": _s + "humerus", _S + "Elbow": _s + "radius", _S + "Wrist": _s + "hand",
                    _S + "Hip": _s + "femur", _S + "Knee": _s + "tibia", _S + "Ankle": _s + "foot", _S + "Toe": _s + "toes"})


def read_bvh(path):
    tok = open(path).read().split(); i = 0; joints = []; stack = []
    while tok[i] != "MOTION":
        t = tok[i]
        if t in ("ROOT", "JOINT"):
            joints.append({"name": tok[i + 1], "parent": stack[-1] if stack else -1, "off": None, "ch": []}); i += 2
        elif t == "End":
            joints.append({"name": None, "parent": stack[-1], "off": None, "ch": []}); i += 2
        elif t == "{": stack.append(len(joints) - 1); i += 1
        elif t == "}": stack.pop(); i += 1
        elif t == "OFFSET": joints[stack[-1]]["off"] = np.array([float(x) for x in tok[i + 1:i + 4]]); i += 4
        elif t == "CHANNELS":
            n = int(tok[i + 1]); joints[stack[-1]]["ch"] = tok[i + 2:i + 2 + n]; i += 2 + n
        else: i += 1
    n = int(tok[i + 2]); dt = float(tok[i + 5]); vals = np.array(tok[i + 6:], float)
    width = sum(len(j["ch"]) for j in joints); return joints, vals.reshape(n, width), dt


def fk(joints, row):
    """-> per joint (world rotation 3x3, world position), in the capture's axes"""
    out = []; c = 0
    for j in joints:
        R = np.eye(3); p = j["off"].copy()
        for ch in j["ch"]:
            v = row[c]; c += 1
            if ch.endswith("position"): p["XYZ".index(ch[0])] = v
            else: R = R @ AX[ch[0]](math.radians(v))
        if j["parent"] < 0: out.append((R, p))
        else:
            PR, PP = out[j["parent"]]; out.append((PR @ R, PP + PR @ p))
    return out


# glb clip libraries (Mixamo, Rigify, UE mannequin): their joints under our logical (100STYLE) names
MIXAMO = {"Hips": "Hips", "Chest": "Spine", "Chest2": "Spine1", "Chest4": "Spine2", "Neck": "Neck", "Head": "Head"}
for _S in ("Left", "Right"):
    MIXAMO.update({_S + "Collar": _S + "Shoulder", _S + "Shoulder": _S + "Arm", _S + "Elbow": _S + "ForeArm", _S + "Wrist": _S + "Hand",
                   _S + "Hip": _S + "UpLeg", _S + "Knee": _S + "Leg", _S + "Ankle": _S + "Foot", _S + "Toe": _S + "ToeBase"})


# the Universal Animation Library's Rigify deform bones (ual1.glb, ual2.glb)
RIGIFY = {"Hips": "DEF-hips", "Chest": "DEF-spine.001", "Chest2": "DEF-spine.002", "Chest4": "DEF-spine.003", "Neck": "DEF-neck", "Head": "DEF-head"}
for _S, _s in (("Left", "L"), ("Right", "R")):
    RIGIFY.update({_S + "Collar": "DEF-shoulder." + _s, _S + "Shoulder": "DEF-upper_arm." + _s, _S + "Elbow": "DEF-forearm." + _s, _S + "Wrist": "DEF-hand." + _s,
                   _S + "Hip": "DEF-thigh." + _s, _S + "Knee": "DEF-shin." + _s, _S + "Ankle": "DEF-foot." + _s, _S + "Toe": "DEF-toe." + _s})

# the Universal Animation Library 2's mannequin (Unreal-style names)
UE = {"Hips": "pelvis", "Chest": "spine_01", "Chest2": "spine_02", "Chest4": "spine_03", "Neck": "neck_01", "Head": "Head"}
for _S, _s in (("Left", "l"), ("Right", "r")):
    UE.update({_S + "Collar": "clavicle_" + _s, _S + "Shoulder": "upperarm_" + _s, _S + "Elbow": "lowerarm_" + _s, _S + "Wrist": "hand_" + _s,
               _S + "Hip": "thigh_" + _s, _S + "Knee": "calf_" + _s, _S + "Ankle": "foot_" + _s, _S + "Toe": "ball_" + _s})


def read_glb(path, action, rest_action):
    """-> frames of {logical name: (world rotation, world position)}, the rest pose the same way, the frame time"""
    sys.path.insert(0, __import__("os").path.dirname(__file__))
    from glb_pose import Rig, Pose
    r = Rig(path)
    names = {n: "mixamorig:" + m for n, m in MIXAMO.items()} if "mixamorig:Hips" in r.ix else UE if "pelvis" in r.ix else RIGIFY
    hips = names["Hips"]
    def frames(name):
        T, R, _ = r.act(name); out = []
        a = [x for x in r.j["animations"] if x["name"] == name][0]; H = None
        for c in a["channels"]:      # the hips' own travel (glb_pose reads only our J_Bip hips')
            if c["target"]["path"] == "translation" and r.name[c["target"]["node"]] == hips:
                x = a["samplers"][c["sampler"]]; t = r.read(x["input"])[:, 0]; v = r.read(x["output"]); H = np.stack([np.interp(T, t, v[:, q]) for q in range(3)], 1)
        for k in range(len(T)):
            p = Pose(r, {b: v[k] for b, v in R.items()}, [0, 0, 0])
            if H is not None: r.off[r.ix[hips]] = H[k]
            fr = {}
            for logical, bone in names.items():
                q, pos = p.world(bone); fr[logical] = (quat_m(q), np.array(pos))
            out.append(fr)
        return out, (T[1] - T[0]) if len(T) > 1 else 1 / 30
    keep = r.off[r.ix[hips]].copy(); F, dt = frames(action); r.off[r.ix[hips]] = keep.copy(); Z, _ = frames(rest_action); r.off[r.ix[hips]] = keep
    return F, Z[0], dt


def quat_m(q):
    x, y, z, w = q
    return np.array([[1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)], [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                     [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)]])


# the CMU database's ASF bones under our logical names: a logical joint is the bone that starts there
CMU = {"Hips": "root", "Chest": "lowerback", "Chest2": "upperback", "Chest4": "thorax", "Neck": "lowerneck", "Head": "head"}
for _S, _s in (("Left", "l"), ("Right", "r")):
    CMU.update({_S + "Collar": _s + "clavicle", _S + "Shoulder": _s + "humerus", _S + "Elbow": _s + "radius", _S + "Wrist": _s + "hand",
                _S + "Hip": _s + "femur", _S + "Knee": _s + "tibia", _S + "Ankle": _s + "foot", _S + "Toe": _s + "toes"})


def euler(v, order="XYZ"):
    """ASF/AMC angles (deg) in the given order, the first applied first: M = R3 R2 R1"""
    M = np.eye(3)
    for ax, a in zip(order, v): M = AX[ax](math.radians(a)) @ M
    return M


def read_asfamc(asf, amc):
    """-> frames of {logical name: (world rotation, bone head position)}, the rest the same way, the frame time (CMU: 120 a second)"""
    bones = {}; parent = {}; cur = None; sec = None
    for line in open(asf):
        t = line.split()
        if not t or t[0].startswith("#"): continue
        if t[0].startswith(":"): sec = t[0]; continue
        if sec == ":bonedata":
            if t[0] == "begin": cur = {"dof": []}
            elif t[0] == "name": cur["name"] = t[1]
            elif t[0] == "direction": cur["dir"] = np.array(t[1:4], float)
            elif t[0] == "length": cur["len"] = float(t[1])
            elif t[0] == "axis": cur["C"] = euler([float(x) for x in t[1:4]], t[4])
            elif t[0] == "dof": cur["dof"] = t[1:]
            elif t[0] == "end": bones[cur["name"]] = cur
        elif sec == ":hierarchy" and t[0] not in ("begin", "end"):
            for c in t[1:]: parent[c] = t[0]
    order = ["root"]
    while len(order) < len(bones) + 1:
        order += [b for b, pa in parent.items() if pa in order and b not in order]
    def pose(vals):
        R = {}; head = {}; tail = {}
        rv = vals.get("root", [0] * 6)
        R["root"] = euler(rv[3:6]); head["root"] = tail["root"] = np.array(rv[:3], float)
        for b in order[1:]:
            B = bones[b]; m = dict(zip(B["dof"], vals.get(b, [])))
            M = euler([m.get("rx", 0.0), m.get("ry", 0.0), m.get("rz", 0.0)])
            # the bone's own turn carries its direction: its rest frame is the world's (ASF directions are global)
            R[b] = R[parent[b]] @ B["C"] @ M @ B["C"].T
            head[b] = tail[parent[b]]; tail[b] = head[b] + R[b] @ (B["dir"] * B["len"])
        out = {n: (R[b], head[b]) for n, b in CMU.items()}
        # the lower back starts at the root: the pelvis is taken between the hip joints, so it has a way up to the chest
        out["Hips"] = (R["root"], (head["lfemur"] + head["rfemur"]) / 2)
        return out
    frames = []; vals = None
    for line in open(amc):
        t = line.split()
        if not t or t[0].startswith((":", "#")): continue
        if len(t) == 1 and t[0].isdigit():
            if vals is not None: frames.append(pose(vals))
            vals = {}
        elif vals is not None: vals[t[0]] = [float(x) for x in t[1:]]
    if vals: frames.append(pose(vals))
    return frames, pose({}), 1 / 120.0


# the capture faces +z with its right at -x; ours faces -z with her left at -x: half a turn about the vertical
C = np.diag([-1.0, 1.0, -1.0])


def main():
    if len(sys.argv) < 4: print(__doc__); sys.exit(1)
    a = dict(x.split("=", 1) for x in sys.argv[4:])
    rest = json.load(open(sys.argv[2]))
    if sys.argv[1].startswith("glb:"):
        # glb:<file>|<action>[|<rest action>]; a Windows drive letter's colon is kept with the file
        parts = sys.argv[1][4:].split("|"); path, action = parts[0], parts[1]; rest_action = parts[2] if len(parts) > 2 else ("MX_TPose" if "mixamo" in path else "A_TPose")
        Gd, zd, dt = read_glb(path, action, rest_action)
    elif sys.argv[1].endswith(".amc"):
        Gd, zd, dt = read_asfamc(sys.argv[1].rsplit("_", 1)[0] + ".asf", sys.argv[1])
    else:
        joints, M, dt = read_bvh(sys.argv[1])
        names = [j["name"] for j in joints]; fz = fk(joints, np.zeros(M.shape[1]))
        alias = BVH_ALIAS if "LeftUpLeg" in names else BVH_CMU if "lfemur" in names else {n: n for n in names if n}
        at = {n: k for k, n in enumerate(names) if n}
        zd = {lg: fz[at[th]] for lg, th in alias.items()}
        Gd = []
        for f in range(len(M)):
            g = fk(joints, M[f]); Gd.append({lg: g[at[th]] for lg, th in alias.items()})
    if np.linalg.norm(zd["Chest"][1] - zd["Hips"][1]) < 1e-6:      # the lower back starts at the root: the pelvis between the hip joints
        mid = lambda d: (d["Hips"][0], (d["LeftHip"][1] + d["RightHip"][1]) / 2)
        zd = {**zd, "Hips": mid(zd)}; Gd = [{**g, "Hips": mid(g)} for g in Gd]
    # face every capture the same way at rest: its left hip on +x (C then puts it on her left); a rig built facing another way
    # (ACCAD's) had its deltas and rest directions read a quarter turn off
    lr = zd["LeftHip"][1] - zd["RightHip"][1]; P = ry(math.atan2(lr[2], lr[0]))
    if abs(math.atan2(lr[2], lr[0])) > 1e-3:
        turn = lambda d: {n: (P @ R_ @ P.T, P @ p_) for n, (R_, p_) in d.items()}
        zd = turn(zd); Gd = [turn(g) for g in Gd]
    print("rest left hip at %.0f deg from +x" % math.degrees(math.atan2(lr[2], lr[0])))
    names = list(zd); ix = {n: k for k, n in enumerate(names)}
    zero = [zd[n] for n in names]; G = [[g[n] for n in names] for g in Gd]
    hip = np.array([g[ix["Hips"]][1] for g in G]); la = np.array([g[ix["LeftAnkle"]][1] for g in G])
    # where to take the loop: the steadiest straight stretch at speed (yaw of travel turning least), or from=
    vel = np.gradient(hip[:, [0, 2]], axis=0) / dt; speed = np.linalg.norm(vel, axis=1)
    head = np.unwrap(np.arctan2(vel[:, 0], vel[:, 1])); turn = np.abs(np.gradient(head)) / dt
    win = min(int(1.2 / dt), len(G) - 1)      # CMU takes are short: a second and a half of running
    if a.get("whole") == "1": start = 0
    elif "from" in a: start = int(a["from"])
    else:
        score = [np.mean(speed[k:k + win]) - 2.0 * np.mean(turn[k:k + win]) - 3.0 * np.std(speed[k:k + win]) if np.min(speed[k:k + win]) > 0.5 * np.max(speed) else -1e9
                 for k in range(0, max(1, len(G) - win), 5)]
        start = 5 * int(np.argmax(score))
    # a step's length from the left ankle's height; the loop begins at a left foot strike
    y = la[start:start + win, 1]; y = y - y.mean(); best = (0, 20)
    for lag in range(int(0.45 / dt), min(int(1.1 / dt), win - 5)):
        cval = np.dot(y[:-lag], y[lag:]) / (len(y) - lag)
        if cval > best[0]: best = (cval, lag)
    period = best[1] * int(a.get("steps", "2")) // 2
    s0 = start + int(np.argmin(la[start:start + best[1], 1]))
    if a.get("whole") == "1": s0, period = 0, len(G) - 1             # the action is one loop already, its last frame its first
    if "to" in a: s0, period = int(a["from"]), int(a["to"]) - int(a["from"]) + 1      # a one-off stretch (a jump), frames from..to
    s0 = min(s0, len(G) - period)      # a short take: the loop ends at its last frame
    F = list(range(s0, s0 + period))
    yaw = float(np.mean(head[s0:s0 + period])) if a.get("whole") != "1" else 0.0
    if "yaw" in a: yaw = math.radians(float(a["yaw"]))              # a jump in place has no way of travel to read: give it      # the stretch's way of travel (in place: it faces +z)
    Yi = ry(-yaw)                                                   # turn the capture so it runs along +z (then C: our -z)
    # rest directions, theirs (in our axes) and ours, for each bone
    A = {}
    for ours, (oc, tc) in CHILD.items():
        their = C @ (zero[ix[tc]][1] - zero[ix[MAP[ours]]][1]); mine = np.array(rest[oc]) - np.array(rest[ours]); A[ours] = between(mine, their)
    for b in ("J_Bip_C_Head", "J_Bip_L_Hand", "J_Bip_R_Hand", "J_Bip_L_ToeBase", "J_Bip_R_ToeBase"): A[b] = np.eye(3)
    # the trunk: both stand upright at rest, so no turn; a capture's pelvis-to-spine offset can point anywhere (ACCAD's points back
    # 80 degrees from up, and the pelvis came out pitched a quarter turn)
    if a.get("trunk", "rest") == "upright":
        for b in ("J_Bip_C_Hips", "J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest", "J_Bip_C_Neck"): A[b] = np.eye(3)
    # trunk=frame:<n>: at capture frame n (standing or walking upright) the trunk is set square over the pelvis's own facing, read
    # from the hip joints; whatever its rest offsets are (ACCAD's spine came out a quarter turn off the legs)
    if a.get("trunk", "").startswith("frame:"):
        f0 = int(a["trunk"].split(":")[1]); g0 = G[f0]
        hl = C @ Yi @ (g0[ix["LeftHip"]][1] - g0[ix["RightHip"]][1]); hl[1] = 0.0
        ol = np.array(rest["J_Bip_L_UpperLeg"]) - np.array(rest["J_Bip_R_UpperLeg"]); ol[1] = 0.0
        Q = between(ol / np.linalg.norm(ol), hl / np.linalg.norm(hl))
        for b in ("J_Bip_C_Hips", "J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest", "J_Bip_C_Neck", "J_Bip_C_Head"):
            if b in MAP and MAP[b] in ix:
                D0 = C @ Yi @ g0[ix[MAP[b]]][0] @ zero[ix[MAP[b]]][0].T @ Yi.T @ C.T; A[b] = D0.T @ Q
    bones = [b for b in MAP if b in rest]
    leg_t = np.linalg.norm(zero[ix["LeftKnee"]][1] - zero[ix["LeftHip"]][1]) + np.linalg.norm(zero[ix["LeftAnkle"]][1] - zero[ix["LeftKnee"]][1])
    leg_o = np.linalg.norm(np.array(rest["J_Bip_L_LowerLeg"]) - rest["J_Bip_L_UpperLeg"]) + np.linalg.norm(np.array(rest["J_Bip_L_Foot"]) - rest["J_Bip_L_LowerLeg"])
    sc = leg_o / leg_t
    floor = min(min(G[f][ix["LeftToe"]][1][1], G[f][ix["RightToe"]][1][1]) for f in F)
    rots, hips = [], []
    for f in F:
        g = G[f]; row = []
        for b in bones:
            D = C @ Yi @ g[ix[MAP[b]]][0] @ zero[ix[MAP[b]]][0].T @ Yi.T @ C.T       # the joint's world turn from its rest, in our axes
            row.append(quat(D @ A[b]))
        rots.append(row)
        h = (g[ix["Hips"]][1][1] - floor) - (zero[ix["Hips"]][1][1] - min(zero[ix["LeftToe"]][1][1], zero[ix["RightToe"]][1][1]))
        hips.append([0.0, min(h * sc, 0.0) if a.get("lift") == "0" else h * sc, 0.0])      # lift=0: the game lifts her in a jump, the clip only crouches
    R = np.array(rots); H = np.array(hips)
    for k in range(1, len(R)):                                      # keep each bone's quaternions on one side
        flip = (R[k] * R[k - 1]).sum(1) < 0; R[k][flip] *= -1
    n_keep = int(a.get("smooth", "12"))
    if n_keep > 0:                                                   # close the seam: keep the loop's first Fourier terms
        n = len(R)
        Fq = np.fft.rfft(R, axis=0); Fq[n_keep + 1:] = 0; R = np.fft.irfft(Fq, n=n, axis=0)
        Fh = np.fft.rfft(H, axis=0); Fh[n_keep + 1:] = 0; H = np.fft.irfft(Fh, n=n, axis=0)
        R /= np.linalg.norm(R, axis=2, keepdims=True)
    fps = 1.0 / dt
    if int(a.get("frames", "0")) > 0:
        n_out = int(a["frames"]); t = np.arange(n_out) * len(R) / n_out; lo = np.floor(t).astype(int); w = (t - lo)[:, None, None]
        if "to" in a: t = np.arange(n_out) * (len(R) - 1) / (n_out - 1); lo = np.minimum(np.floor(t).astype(int), len(R) - 2); w = (t - lo)[:, None, None]
        hi = (lo + 1) % len(R)                                       # a one-off stretch ends on its last frame, a loop wraps
        R = R[lo] * (1 - w) + R[hi] * w; R /= np.linalg.norm(R, axis=2, keepdims=True)
        H = H[lo] * (1 - w[:, :, 0]) + H[hi] * w[:, :, 0]; fps = fps * n_out / len(F)
    out = {"format": "tametsume-clip-1", "name": a.get("name", "mocap"), "fps": round(fps, 3), "loop": "to" not in a, "bones": bones,
           "rotations": [[[round(float(v), 5) for v in q] for q in row] for row in R], "hips": [[round(float(v), 4) for v in h] for h in H],
           "source": "%s frames %d-%d" % (sys.argv[1], F[0], F[-1])}
    json.dump(out, open(sys.argv[3], "w"))
    print("wrote %s: %d keys at %.1f fps from frames %d-%d (step %.2f s, speed %.1f m/s, legs x%.2f)" % (
        sys.argv[3], len(R), fps, F[0], F[-1], best[1] * dt, np.mean(speed[s0:s0 + period]) / 100, sc))


if __name__ == "__main__":
    main()
