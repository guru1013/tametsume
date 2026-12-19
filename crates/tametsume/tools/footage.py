"""Footage and clips, frame by frame: take a motion's shape from video, and measure how close a clip is to it.

  python footage.py extract <video | dir of pngs> <skel.json> <out.clip.json> [--fps 30] [--heading right|left]
                    [--cycle N] [--frames 36] [--harmonics 6]
  python footage.py match <video | dir of pngs> <clip.json> <skel.json> [--fps 30] [--step S] [--clip-step S]
                    [--heading right|left] [--out dir]

extract: MediaPipe's 3D joint estimate on every frame (a runner or fighter seen from the side works best), the near and far
  limb kept apart where the estimator trades them, the loop smoothed (--cycle: source frames in one loop; kept to its first
  --harmonics Fourier terms, resampled to --frames keys) and written as a tametsume-clip-1 for the skeleton given (each
  bone's world rotation from rest, the hips' offset), which `tametsume film` and any clip reader take. Trunk and legs come
  out well; arms are rough (their twist is a guess from one camera), so keep the clip as a target, not as a finished move.
match: the same estimator on the footage and the clip's own joints by forward kinematics, both seen from the side; the
  angles that make a gait or a blow (trunk lean, head, front and rear thigh and knee, upper arm and elbow, hip height in
  legs) folded onto one step (--step / --clip-step: frames a step, else found from the thigh's repeat), slid to their best
  alignment and compared: an RMS a feature, a score (100 = the same, 0 at 25 degrees RMS) and the curves (out/curves.png).

Footage you do not own is for measuring and study. A clip taken from another game's footage is that game's animation:
do not ship it; write your own motion toward the numbers instead.

Needs: pip install mediapipe opencv-python numpy matplotlib, and the pose model (Apache 2.0):
  https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_heavy/float16/latest/pose_landmarker_heavy.task
  saved where TAMETSUME_POSE_MODEL points (default: pose_landmarker_heavy.task beside this file).
A skel.json is {bone: [x, y, z] rest position in metres}, VRM bone names (J_Bip_*), y up, the body facing -z
(motions/bodies/*.skel.json)."""
import argparse, glob, json, math, os, sys
import numpy as np

MODEL = os.environ.get("TAMETSUME_POSE_MODEL", os.path.join(os.path.dirname(os.path.abspath(__file__)), "pose_landmarker_heavy.task"))
NOSE, L_EAR, R_EAR, L_SH, R_SH, L_EL, R_EL, L_WR, R_WR = 0, 7, 8, 11, 12, 13, 14, 15, 16
L_HIP, R_HIP, L_KN, R_KN, L_AN, R_AN, L_HEEL, R_HEEL, L_TOE, R_TOE = 23, 24, 25, 26, 27, 28, 29, 30, 31, 32
LEGS = [(L_HIP, R_HIP), (L_KN, R_KN), (L_AN, R_AN), (L_HEEL, R_HEEL), (L_TOE, R_TOE)]
ARMS = [(L_SH, R_SH), (L_EL, R_EL), (L_WR, R_WR), (19, 20)]
CHAIN = {"J_Bip_C_Spine": "J_Bip_C_Hips", "J_Bip_C_Chest": "J_Bip_C_Spine", "J_Bip_C_UpperChest": "J_Bip_C_Chest",
         "J_Bip_C_Neck": "J_Bip_C_UpperChest", "J_Bip_C_Head": "J_Bip_C_Neck"}
for _s in "LR":
    CHAIN.update({"J_Bip_%s_Shoulder" % _s: "J_Bip_C_UpperChest", "J_Bip_%s_UpperArm" % _s: "J_Bip_%s_Shoulder" % _s,
                  "J_Bip_%s_LowerArm" % _s: "J_Bip_%s_UpperArm" % _s, "J_Bip_%s_Hand" % _s: "J_Bip_%s_LowerArm" % _s,
                  "J_Bip_%s_UpperLeg" % _s: "J_Bip_C_Hips", "J_Bip_%s_LowerLeg" % _s: "J_Bip_%s_UpperLeg" % _s,
                  "J_Bip_%s_Foot" % _s: "J_Bip_%s_LowerLeg" % _s, "J_Bip_%s_ToeBase" % _s: "J_Bip_%s_Foot" % _s})
FEATURES = ["trunk", "head", "thigh_front", "thigh_rear", "knee_front", "knee_rear", "arm_front", "arm_rear",
            "elbow_front", "elbow_rear", "hip_height"]
STEPS = 24


# ---- footage ----

def read_frames(src):
    import cv2
    if os.path.isdir(src): return [cv2.imread(f) for f in sorted(glob.glob(os.path.join(src, "*.png")) + glob.glob(os.path.join(src, "*.jpg")))]
    cap = cv2.VideoCapture(src); out = []
    while True:
        ok, img = cap.read()
        if not ok: return out
        out.append(img)


def detect(imgs, world):
    """-> per frame (33, 3) world metres (hips at the origin; x image right, y down, z away) or (33, 2) pixels, None where lost"""
    import cv2, mediapipe as mp
    from mediapipe.tasks import python as mpt
    from mediapipe.tasks.python import vision
    if not os.path.exists(MODEL): sys.exit("pose model not found: %s (see the docstring)" % MODEL)
    det = vision.PoseLandmarker.create_from_options(vision.PoseLandmarkerOptions(
        base_options=mpt.BaseOptions(model_asset_path=MODEL), running_mode=vision.RunningMode.IMAGE, num_poses=1,
        min_pose_detection_confidence=0.3, min_pose_presence_confidence=0.3))
    out = []
    for img in imgs:
        # small figures are found far more often at twice the size
        big = cv2.resize(img, None, fx=2, fy=2, interpolation=cv2.INTER_CUBIC)
        r = det.detect(mp.Image(image_format=mp.ImageFormat.SRGB, data=cv2.cvtColor(big, cv2.COLOR_BGR2RGB)))
        if world: out.append(np.array([[p.x, p.y, p.z] for p in r.pose_world_landmarks[0]]) if r.pose_world_landmarks else None)
        else:
            h, w = img.shape[:2]; out.append(np.array([[p.x * w, p.y * h] for p in r.pose_landmarks[0]]) if r.pose_landmarks else None)
    return out


def fill(P):
    ok = [i for i, p in enumerate(P) if p is not None]
    if not ok: sys.exit("no pose found in the footage")
    A = np.zeros((len(P),) + P[ok[0]].shape)
    for i in range(len(P)):
        if P[i] is not None: A[i] = P[i]; continue
        lo = max([j for j in ok if j < i], default=None); hi = min([j for j in ok if j > i], default=None)
        A[i] = P[lo] if hi is None else P[hi] if lo is None else P[lo] + (P[hi] - P[lo]) * (i - lo) / (hi - lo)
    return A


def unswap(A):
    """seen from the side the estimator trades the near and far leg (or arm) between frames: keep each where it was"""
    for i in range(1, len(A)):
        for group in (LEGS, ARMS):
            same = sum(np.linalg.norm(A[i, l] - A[i - 1, l]) + np.linalg.norm(A[i, r] - A[i - 1, r]) for l, r in group)
            swap = sum(np.linalg.norm(A[i, r] - A[i - 1, l]) + np.linalg.norm(A[i, l] - A[i - 1, r]) for l, r in group)
            if swap < same * 0.8:
                for l, r in group: A[i, [l, r]] = A[i, [r, l]]
    return A


# ---- extract ----

def body_axes(A, heading):
    """estimator axes -> the skeleton's (her left at -x, y up, facing -z); a figure heading right shows her right side"""
    s = 1.0 if heading == "right" else -1.0
    B = np.empty_like(A); B[..., 0] = -A[..., 2] * s; B[..., 1] = -A[..., 1]; B[..., 2] = -A[..., 0] * s
    if np.mean(B[:, L_HIP, 0] - B[:, R_HIP, 0]) > 0: B[..., 0] *= -1      # the depth guess came out mirrored
    return B


def loop_smooth(B, cycle, harmonics, n_out):
    F = np.fft.rfft(B[:cycle], axis=0); F[harmonics + 1:] = 0
    t = np.arange(n_out) / n_out * cycle; W = np.exp(2j * np.pi * np.outer(t, np.arange(F.shape[0])) / cycle); W[:, 1:] *= 2
    if cycle % 2 == 0: W[:, -1] /= 2
    return np.real(np.tensordot(W, F, axes=(1, 0))) / cycle


def _basis(a, s):
    a = a / np.linalg.norm(a); s = s - a * (a @ s); s = s / max(np.linalg.norm(s), 1e-9); return np.stack([a, s, np.cross(a, s)], 1)


def turn(rest_a, rest_s, a, s):
    """the quaternion [x, y, z, w] taking the rest frame (axis rest_a, side rest_s) onto (a, s)"""
    M = _basis(a, s) @ _basis(rest_a, rest_s).T; tr = np.trace(M)
    if tr > 0:
        k = 2 * math.sqrt(1 + tr); return np.array([(M[2, 1] - M[1, 2]) / k, (M[0, 2] - M[2, 0]) / k, (M[1, 0] - M[0, 1]) / k, k / 4])
    i = int(np.argmax(np.diag(M))); j, l = (i + 1) % 3, (i + 2) % 3; k = 2 * math.sqrt(max(1e-12, 1 + M[i, i] - M[j, j] - M[l, l]))
    q = np.zeros(4); q[i] = k / 4; q[j] = (M[j, i] + M[i, j]) / k; q[l] = (M[l, i] + M[i, l]) / k; q[3] = (M[l, j] - M[j, l]) / k
    return q


def solve(P, rest):
    R = lambda b: np.array(rest[b], float)
    hip = (P[L_HIP] + P[R_HIP]) / 2; sh = (P[L_SH] + P[R_SH]) / 2; ear = (P[L_EAR] + P[R_EAR]) / 2
    up, left, fwd = np.array([0, 1.0, 0]), np.array([-1.0, 0, 0]), np.array([0, 0, -1.0])
    q = {"J_Bip_C_Hips": turn(up, left, sh - hip, P[L_HIP] - P[R_HIP])}
    chest = turn(up, left, sh - hip, P[L_SH] - P[R_SH])
    for b in ("J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest"): q[b] = chest
    q["J_Bip_C_Neck"] = turn(up, left, ear - sh, P[L_SH] - P[R_SH])
    face = P[NOSE] - ear; q["J_Bip_C_Head"] = turn(up, fwd, ear - sh + 0.3 * face, face)
    for s, (SH, EL, WR, HP, KN, AN, TOE) in (("L", (L_SH, L_EL, L_WR, L_HIP, L_KN, L_AN, L_TOE)), ("R", (R_SH, R_EL, R_WR, R_HIP, R_KN, R_AN, R_TOE))):
        b = lambda n: "J_Bip_%s_%s" % (s, n)
        q[b("Shoulder")] = chest
        bend = np.cross(P[EL] - P[SH], P[WR] - P[EL]); bent = np.linalg.norm(bend) > 1e-4
        q[b("UpperArm")] = turn(R(b("LowerArm")) - R(b("UpperArm")), up, P[EL] - P[SH], np.cross(bend, P[EL] - P[SH]) if bent else up)
        q[b("LowerArm")] = turn(R(b("Hand")) - R(b("LowerArm")), up, P[WR] - P[EL], np.cross(bend, P[WR] - P[EL]) if bent else up)
        q[b("Hand")] = q[b("LowerArm")]
        # a knee points the way its shin folds
        leg = P[AN] - P[HP]; kf = (P[KN] - P[HP]) + (P[KN] - P[AN]); kf = kf - leg * (kf @ leg) / max(leg @ leg, 1e-9)
        kf = kf if np.linalg.norm(kf) > 1e-3 else fwd
        q[b("UpperLeg")] = turn(R(b("LowerLeg")) - R(b("UpperLeg")), fwd, P[KN] - P[HP], kf)
        q[b("LowerLeg")] = turn(R(b("Foot")) - R(b("LowerLeg")), fwd, P[AN] - P[KN], kf)
        if b("ToeBase") in rest: q[b("Foot")] = turn(R(b("ToeBase")) - R(b("Foot")), up, P[TOE] - P[AN], P[KN] - P[AN]); q[b("ToeBase")] = q[b("Foot")]
    return {k: v / np.linalg.norm(v) for k, v in q.items() if k in rest}


def extract(a):
    rest = json.load(open(a.skel))
    B = body_axes(unswap(fill(detect(read_frames(a.src), True))), a.heading); fps = a.fps
    if a.cycle: B = loop_smooth(B, a.cycle, a.harmonics, a.frames); fps = a.frames * a.fps / a.cycle
    leg = lambda h, k, an: np.linalg.norm(B[:, k] - B[:, h], axis=1) + np.linalg.norm(B[:, an] - B[:, k], axis=1)
    ours = np.linalg.norm(np.array(rest["J_Bip_L_LowerLeg"]) - rest["J_Bip_L_UpperLeg"]) + np.linalg.norm(np.array(rest["J_Bip_L_Foot"]) - rest["J_Bip_L_LowerLeg"])
    sc = ours / np.mean([leg(L_HIP, L_KN, L_AN), leg(R_HIP, R_KN, R_AN)])
    # the hips ride over the lower ankle; the ankle stands at its rest height
    hip = (B[:, L_HIP] + B[:, R_HIP]) / 2; low = np.minimum(B[:, L_AN, 1], B[:, R_AN, 1])
    joint_h = (hip[:, 1] - low) * sc + rest["J_Bip_L_Foot"][1]
    hips = [[0.0, float(h + rest["J_Bip_C_Hips"][1] - rest["J_Bip_L_UpperLeg"][1] - rest["J_Bip_C_Hips"][1]), 0.0] for h in joint_h]
    bones = [b for b in ["J_Bip_C_Hips"] + list(CHAIN) if b in rest]
    rots = [[[round(float(v), 5) for v in solve(B[k], rest).get(b, np.array([0, 0, 0, 1.0]))] for b in bones] for k in range(len(B))]
    json.dump({"format": "tametsume-clip-1", "name": os.path.splitext(os.path.basename(a.out))[0].replace(".clip", ""), "fps": round(fps, 3),
               "loop": bool(a.cycle), "bones": bones, "rotations": rots, "hips": hips, "source": a.src}, open(a.out, "w"))
    print("wrote %s: %d keys at %.1f fps; the footage's legs x%.2f to the skeleton's" % (a.out, len(rots), fps, sc))


# ---- match ----

def _qrot(q, v):
    u = np.array(q[:3]); return v + 2 * np.cross(u, np.cross(u, v) + q[3] * v)


def clip_side(path, skel):
    """a clip's joints by forward kinematics, seen from her right side: landmark-shaped (33, 2) arrays, x ahead, y down"""
    rest = json.load(open(skel)); c = json.load(open(path)); out = []
    for k, rots in enumerate(c["rotations"]):
        R = dict(zip(c["bones"], rots)); W = {"J_Bip_C_Hips": np.array(rest["J_Bip_C_Hips"]) + np.array(c["hips"][k])}
        def pos(b):
            if b not in W: par = CHAIN[b]; W[b] = pos(par) + _qrot(R.get(par, [0, 0, 0, 1]), np.array(rest[b]) - np.array(rest[par]))
            return W[b]
        ear = pos("J_Bip_C_Head") + _qrot(R.get("J_Bip_C_Head", [0, 0, 0, 1]), np.array([0, 0.08, 0.0]))
        P = np.zeros((33, 2)); put = lambda i, v: P.__setitem__(i, [-v[2], -v[1]])
        put(L_EAR, ear); put(R_EAR, ear); put(NOSE, ear)
        for s, (SH, EL, WR, HP, KN, AN) in (("L", (L_SH, L_EL, L_WR, L_HIP, L_KN, L_AN)), ("R", (R_SH, R_EL, R_WR, R_HIP, R_KN, R_AN))):
            for i, b in ((SH, "UpperArm"), (EL, "LowerArm"), (WR, "Hand"), (HP, "UpperLeg"), (KN, "LowerLeg"), (AN, "Foot")): put(i, pos("J_Bip_%s_%s" % (s, b)))
        out.append(P)
    return out, float(c["fps"])


def features(P):
    ang = lambda v: math.degrees(math.atan2(v[0], v[1])); up = lambda v: math.degrees(math.atan2(v[0], -v[1]))
    def bend(a, b, c):
        u, v = a - b, c - b; return 180 - math.degrees(math.acos(np.clip(u @ v / (np.linalg.norm(u) * np.linalg.norm(v) + 1e-9), -1, 1)))
    hip = (P[L_HIP] + P[R_HIP]) / 2; sh = (P[L_SH] + P[R_SH]) / 2; ear = (P[L_EAR] + P[R_EAR]) / 2
    legs = sorted([(ang(P[K] - P[H]), bend(P[H], P[K], P[A]), P[A][1], np.linalg.norm(P[K] - P[H]) + np.linalg.norm(P[A] - P[K]))
                   for H, K, A in ((L_HIP, L_KN, L_AN), (R_HIP, R_KN, R_AN))], key=lambda l: -l[0])
    arms = sorted([(ang(P[E] - P[S]), bend(P[S], P[E], P[W])) for S, E, W in ((L_SH, L_EL, L_WR), (R_SH, R_EL, R_WR))], key=lambda l: -l[0])
    return [up(sh - hip), up(ear - sh) - up(sh - hip), legs[0][0], legs[1][0], legs[0][1], legs[1][1], arms[0][0], arms[1][0],
            arms[0][1], arms[1][1], (max(l[2] for l in legs) - hip[1]) / max(l[3] for l in legs)]


def step_of(M, fps):
    x = M[2] - M[2].mean(); best = None
    for lag in range(max(2, int(0.15 * fps)), min(len(x) - 2, int(0.45 * fps)) + 1):
        c = np.dot(x[:-lag], x[lag:]) / (len(x) - lag)
        if best is None or c > best[0]: best = (c, lag)
    return float(best[1])


def fold(M, period):
    ph = (np.arange(M.shape[1]) / period) % 1.0; out = np.zeros((M.shape[0], STEPS))
    for j in range(STEPS):
        d = np.abs(((ph - (j + 0.5) / STEPS) + 0.5) % 1.0 - 0.5); w = np.exp(-(d / 0.06) ** 2); out[:, j] = (M * w).sum(1) / w.sum()
    return out


def match(a):
    ref = detect(read_frames(a.src), False)
    print("pose found in %d/%d frames of the footage" % (sum(p is not None for p in ref), len(ref)))
    A = fill(ref)
    if a.heading == "left": A[..., 0] *= -1
    MR = np.array([features(p) for p in A]).T
    pts, cfps = clip_side(a.clip, a.skel); MO = np.array([features(p) for p in pts * 3]).T
    FR = fold(MR, a.step or step_of(MR, a.fps)); FO = fold(MO, a.clip_step or step_of(MO, cfps))
    W = np.array([100.0 if f == "hip_height" else 1.0 for f in FEATURES])[:, None]
    shift = min(range(STEPS), key=lambda s: (((FR - np.roll(FO, s, 1)) * W) ** 2).sum()); FO = np.roll(FO, shift, 1)
    scores = []
    for i, f in enumerate(FEATURES):
        rms = float(np.sqrt(((FR[i] - FO[i]) ** 2).mean())); sc = max(0.0, 100 * (1 - rms / (0.25 if f == "hip_height" else 25.0))); scores.append(sc)
        print("%-12s footage %7.1f  clip %7.1f  rms %6.2f  score %5.1f" % (f, FR[i].mean(), FO[i].mean(), rms, sc))
    print("MATCH %.1f / 100" % np.mean(scores))
    if a.out:
        import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
        os.makedirs(a.out, exist_ok=True); fig, ax = plt.subplots(3, 4, figsize=(16, 9)); x = np.arange(STEPS) / STEPS
        for i, f in enumerate(FEATURES):
            g = ax.flat[i]; g.plot(x, FR[i], "k-", label="footage"); g.plot(x, FO[i], "r-", label="clip"); g.set_title("%s  %.0f" % (f, scores[i]))
        ax.flat[0].legend(); ax.flat[-1].axis("off"); fig.tight_layout(); fig.savefig(os.path.join(a.out, "curves.png"), dpi=70)


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0]); sub = p.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("extract"); e.add_argument("src"); e.add_argument("skel"); e.add_argument("out")
    m = sub.add_parser("match"); m.add_argument("src"); m.add_argument("clip"); m.add_argument("skel")
    for s in (e, m): s.add_argument("--fps", type=float, default=30.0); s.add_argument("--heading", default="right")
    e.add_argument("--cycle", type=int); e.add_argument("--frames", type=int, default=36); e.add_argument("--harmonics", type=int, default=6)
    m.add_argument("--step", type=float); m.add_argument("--clip-step", type=float); m.add_argument("--out")
    a = p.parse_args(); extract(a) if a.cmd == "extract" else match(a)


if __name__ == "__main__":
    main()
