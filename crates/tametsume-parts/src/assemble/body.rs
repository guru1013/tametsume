//! The body as one skinned surface on the motion tool's skeleton, in its T-pose: the volume
//! mannequin of `tametsume_character::figure`, lifted level at the arms, meshed, thinned,
//! cut at the neck and weighted to the bones with smooth falloffs. Fingers are separate
//! closed tubes, because a mannequin hand is a mitten.

use glam::{Vec3, vec3};
use std::collections::HashMap;
use tametsume_character::curve::smooth;
use tametsume_character::figure::{Face, Loft, Mannequin, Point, Preset};

/// The motion tool's own bones (`crates/tametsume/src/skeleton.rs`).
pub const SKELETON: usize = 52;
/// Those and the two hip helpers after them.
pub const COUNT: usize = SKELETON + 2;
/// Bones before the fingers.
pub const BODY: usize = 22;

/// The motion tool's bones, parents first (`crates/tametsume/src/skeleton.rs`), then the hip
/// helpers: not humanoid bones, each turning half way from the hips to its thigh.
pub const NAMES: [&str; COUNT] = [
    "J_Bip_C_Hips", "J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest", "J_Bip_C_Neck", "J_Bip_C_Head",
    "J_Bip_L_Shoulder", "J_Bip_L_UpperArm", "J_Bip_L_LowerArm", "J_Bip_L_Hand",
    "J_Bip_R_Shoulder", "J_Bip_R_UpperArm", "J_Bip_R_LowerArm", "J_Bip_R_Hand",
    "J_Bip_L_UpperLeg", "J_Bip_L_LowerLeg", "J_Bip_L_Foot", "J_Bip_L_ToeBase",
    "J_Bip_R_UpperLeg", "J_Bip_R_LowerLeg", "J_Bip_R_Foot", "J_Bip_R_ToeBase",
    "J_Bip_L_Thumb1", "J_Bip_L_Thumb2", "J_Bip_L_Thumb3", "J_Bip_L_Index1", "J_Bip_L_Index2", "J_Bip_L_Index3",
    "J_Bip_L_Middle1", "J_Bip_L_Middle2", "J_Bip_L_Middle3", "J_Bip_L_Ring1", "J_Bip_L_Ring2", "J_Bip_L_Ring3",
    "J_Bip_L_Little1", "J_Bip_L_Little2", "J_Bip_L_Little3",
    "J_Bip_R_Thumb1", "J_Bip_R_Thumb2", "J_Bip_R_Thumb3", "J_Bip_R_Index1", "J_Bip_R_Index2", "J_Bip_R_Index3",
    "J_Bip_R_Middle1", "J_Bip_R_Middle2", "J_Bip_R_Middle3", "J_Bip_R_Ring1", "J_Bip_R_Ring2", "J_Bip_R_Ring3",
    "J_Bip_R_Little1", "J_Bip_R_Little2", "J_Bip_R_Little3",
    "J_Sec_L_HipHelper", "J_Sec_R_HipHelper",
];

pub const PARENTS: [i32; COUNT] = [
    -1, 0, 1, 2, 3, 4, 3, 6, 7, 8, 3, 10, 11, 12, 0, 14, 15, 16, 0, 18, 19, 20,
    9, 22, 23, 9, 25, 26, 9, 28, 29, 9, 31, 32, 9, 34, 35,
    13, 37, 38, 13, 40, 41, 13, 43, 44, 13, 46, 47, 13, 49, 50,
    HIPS as i32, HIPS as i32,
];

pub const HIPS: usize = 0;
pub const SPINE: usize = 1;
pub const CHEST: usize = 2;
pub const UPPER_CHEST: usize = 3;
pub const NECK: usize = 4;
pub const HEAD: usize = 5;
pub const L_SHOULDER: usize = 6;
pub const L_UPPER_ARM: usize = 7;
pub const L_LOWER_ARM: usize = 8;
pub const L_HAND: usize = 9;
pub const R_SHOULDER: usize = 10;
pub const R_UPPER_ARM: usize = 11;
pub const R_LOWER_ARM: usize = 12;
pub const R_HAND: usize = 13;
pub const L_UPPER_LEG: usize = 14;
pub const L_LOWER_LEG: usize = 15;
pub const L_FOOT: usize = 16;
pub const L_TOE: usize = 17;
pub const R_UPPER_LEG: usize = 18;
pub const R_LOWER_LEG: usize = 19;
pub const R_FOOT: usize = 20;
pub const R_TOE: usize = 21;
pub const L_HIP_HELPER: usize = 52;
pub const R_HIP_HELPER: usize = 53;

/// Each hip helper and the thigh it follows half way. A linear blend of the hips and a thigh
/// raised past a right angle flattens the groin into a straight line and a sharp crease; the
/// skin the two share goes to a bone turned half way between them, which keeps it round.
pub const HELPERS: [(usize, usize); 2] = [(L_HIP_HELPER, L_UPPER_LEG), (R_HIP_HELPER, R_UPPER_LEG)];
// A helper hangs from the hips, at the hip joint (`PARENTS`), so a VRM 1.0 rotation constraint
// (source the thigh, weight 0.5) drives it in any runtime that reads constraints, and clips
// carry its track besides. A player that does neither leaves it turned with the hips. (Hung
// from the thigh, two blind judges preferred the undriven groin at low confidence, but no
// constraint can express the half turn from there, and the undriven fold was the worst.)
/// How much of the share the hips and a thigh hold in common goes to the helper. All of it: a
/// part left with the hips keeps a fifth bone on the vertex, and the four-bone cut tears there.
pub const HELPER_SHARE: f32 = 1.0;
/// How far from the hip joint, metres, a helper carries skin at all.
pub const HELPER_REACH: f32 = 0.2;

#[cfg(test)]
thread_local! {
    /// Build bodies on this thread without helper weights: the body as it was before them.
    pub static NO_HELPERS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether bone `i` is one of the hip helpers.
pub fn is_helper(i: usize) -> bool {
    i >= SKELETON
}

/// Index of a finger joint. `side` 0 is left; `digit` 0 is the thumb.
pub fn finger(side: usize, digit: usize, joint: usize) -> usize {
    BODY + side * 15 + digit * 3 + joint
}

/// Where each finger joint sits from the left wrist when the left hand is 0.067 m from wrist
/// to middle knuckle: thumb, index, middle, ring, little, three joints each. The motion
/// tool's own table; a test compares it with that file.
pub const FINGERS: [[f32; 3]; 15] = [
    [-0.008, -0.010, -0.015], [-0.040, -0.013, -0.043], [-0.062, -0.013, -0.060],
    [-0.065, 0.0, -0.020], [-0.097, 0.0, -0.020], [-0.118, 0.0, -0.020],
    [-0.067, 0.0, -0.002], [-0.102, 0.0, -0.002], [-0.124, 0.0, -0.002],
    [-0.065, 0.0, 0.015], [-0.097, 0.0, 0.015], [-0.118, 0.0, 0.015],
    [-0.061, 0.0, 0.030], [-0.088, 0.0, 0.030], [-0.105, 0.0, 0.030],
];

fn mirror(v: Vec3) -> Vec3 {
    vec3(-v.x, v.y, v.z)
}

/// The mannequin with its arms held level, and the joints of the whole skeleton in that pose.
pub fn t_pose(preset: &'static Preset, points: &[Point]) -> (Mannequin, Vec<Point>, [Vec3; COUNT]) {
    // The figure's own hand is placed on the hanging arm it was made with: left out, or it stays
    // by the hip while the arm is raised. The palm is the arm's loft and the fingers are made here.
    let mut m = Mannequin::new(preset, points).without_hands();
    let j = m.skeleton.joints.clone();
    let (ua, la, ha, ma) = (j["UpperArm"], j["LowerArm"], j["Hand"], j["MiddleProximal"]);
    let (upper, fore, palm) = (ua.distance(la), la.distance(ha), ha.distance(ma));
    let level = |x: f32| vec3(ua.x - x, ua.y, 0.0);
    m.skeleton.joints.insert("UpperArm", vec3(ua.x, ua.y, 0.0));
    m.skeleton.joints.insert("LowerArm", level(upper));
    m.skeleton.joints.insert("Hand", level(upper + fore));
    m.skeleton.joints.insert("MiddleProximal", level(upper + fore + palm));

    // The mitten stops at the knuckles; the fingers are made apart.
    let mut points = points.to_vec();
    if let Some(palm) = points.iter().find(|p| p.name == "palm").map(|p| p.radii) {
        if let Some(end) = points.iter_mut().find(|p| p.name == "fingers") {
            end.at = 0.9;
            end.radii = [palm[0] * 0.93, palm[1] * 0.9, palm[2] * 0.75, palm[3] * 0.78];
        }
    }
    m.lofts[1] = Loft::new(1, &m.skeleton, &points, preset.exponent);

    let j = &m.skeleton.joints;
    let mut out = [Vec3::ZERO; COUNT];
    let at = |name: &str| j[name];
    out[HIPS] = at("hips");
    out[SPINE] = at("spine");
    out[CHEST] = at("chest");
    out[NECK] = at("neck");
    out[HEAD] = at("head");
    out[UPPER_CHEST] = out[CHEST].lerp(out[NECK], 0.5);
    let (ua, la, ha) = (at("UpperArm"), at("LowerArm"), at("Hand"));
    let size = ha.distance(at("MiddleProximal")) / 0.067;
    for side in 0..2 {
        let flip = |v: Vec3| if side == 0 { v } else { mirror(v) };
        let first = L_SHOULDER + side * 4;
        out[first] = flip(vec3(ua.x * 0.18, ua.y + 0.02, 0.0));
        out[first + 1] = flip(ua);
        out[first + 2] = flip(la);
        out[first + 3] = flip(ha);
        for (i, offset) in FINGERS.iter().enumerate() {
            out[BODY + side * 15 + i] = flip(ha + Vec3::from_array(*offset) * size);
        }
        let leg = L_UPPER_LEG + side * 4;
        out[leg] = flip(at("UpperLeg"));
        out[leg + 1] = flip(at("LowerLeg"));
        out[leg + 2] = flip(at("Foot"));
        out[leg + 3] = flip(at("Toes"));
    }
    for (helper, thigh) in HELPERS {
        out[helper] = out[thigh];
    }
    (m, points, out)
}

// ---- The surface -------------------------------------------------------------------------------

/// Indexed triangles with welded corners.
#[derive(Clone, Default)]
pub struct Soup {
    pub p: Vec<Vec3>,
    pub t: Vec<[u32; 3]>,
}

fn key(p: Vec3) -> [i32; 3] {
    [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i32)
}

pub fn weld(faces: &[Face]) -> Soup {
    let mut at: HashMap<[i32; 3], u32> = HashMap::new();
    let mut soup = Soup::default();
    for (corners, _) in faces {
        let ids = corners.map(|c| {
            *at.entry(key(c)).or_insert_with(|| {
                soup.p.push(c);
                soup.p.len() as u32 - 1
            })
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            soup.t.push(ids);
        }
    }
    soup
}

fn normal_of(p: &[Vec3], t: [u32; 3]) -> Vec3 {
    let [a, b, c] = t.map(|i| p[i as usize]);
    (b - a).cross(c - a)
}

/// Collapse short edges of a closed surface, keeping it a closed surface and the shape.
pub fn decimate(s: &mut Soup, edge: f32) {
    let n = s.p.len();
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, t) in s.t.iter().enumerate() {
        for &v in t {
            around[v as usize].push(i as u32);
        }
    }
    let mut live_t = vec![true; s.t.len()];
    let mut live_v = vec![true; n];
    for _ in 0..20 {
        let mut edges: Vec<(f32, u32, u32)> = Vec::new();
        for (i, t) in s.t.iter().enumerate().filter(|(i, _)| live_t[*i]) {
            let _ = i;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let length = s.p[a as usize].distance(s.p[b as usize]);
                if a < b && length < edge {
                    edges.push((length, a, b));
                }
            }
        }
        edges.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut touched = vec![false; n];
        let mut done = 0;
        for (_, a, b) in edges {
            let (au, bu) = (a as usize, b as usize);
            if !live_v[au] || !live_v[bu] || touched[au] || touched[bu] {
                continue;
            }
            let ta: Vec<u32> = around[au].iter().copied().filter(|&t| live_t[t as usize]).collect();
            let tb: Vec<u32> = around[bu].iter().copied().filter(|&t| live_t[t as usize]).collect();
            let shared: Vec<u32> = ta.iter().copied().filter(|t| tb.contains(t)).collect();
            if shared.len() != 2 {
                continue;
            }
            let ring = |tris: &[u32], v: u32| -> Vec<u32> {
                let mut out: Vec<u32> = tris.iter().flat_map(|&t| s.t[t as usize]).filter(|&x| x != v).collect();
                out.sort_unstable();
                out.dedup();
                out
            };
            let (na, nb) = (ring(&ta, a), ring(&tb, b));
            // Only the two corners opposite the edge may be shared, or the surface pinches.
            if na.iter().filter(|x| nb.contains(x)).count() != 2 {
                continue;
            }
            let to = (s.p[au] + s.p[bu]) * 0.5;
            let mut fine = true;
            for &t in ta.iter().chain(&tb).filter(|t| !shared.contains(t)) {
                let old = s.t[t as usize];
                let new = old.map(|v| if v == a || v == b { u32::MAX } else { v });
                let place = |v: u32| if v == u32::MAX { to } else { s.p[v as usize] };
                let (before, after) = (normal_of(&s.p, old), {
                    let [x, y, z] = new.map(place);
                    (y - x).cross(z - x)
                });
                // A sliver's normal is noise; only real triangles may not fold over.
                if before.length_squared() > 1e-9 && before.normalize_or_zero().dot(after.normalize_or_zero()) < 0.1 {
                    fine = false;
                    break;
                }
            }
            if !fine {
                continue;
            }
            s.p[au] = to;
            for &t in &tb {
                if shared.contains(&t) {
                    live_t[t as usize] = false;
                } else {
                    for v in &mut s.t[t as usize] {
                        if *v == b {
                            *v = a;
                        }
                    }
                    around[au].push(t);
                }
            }
            live_v[bu] = false;
            touched[au] = true;
            touched[bu] = true;
            done += 1;
        }
        if done == 0 {
            break;
        }
    }
    let mut map = vec![u32::MAX; n];
    let mut out = Soup::default();
    for t in s.t.iter().enumerate().filter(|(i, _)| live_t[*i]).map(|(_, t)| *t) {
        let ids = t.map(|v| {
            if map[v as usize] == u32::MAX {
                map[v as usize] = out.p.len() as u32;
                out.p.push(s.p[v as usize]);
            }
            map[v as usize]
        });
        out.t.push(ids);
    }
    *s = out;
}

/// Keep what lies below the plane `y`; the cut is closed by nothing and returned as the loop
/// of vertices that now stands open, in the order the surface runs along it.
pub fn cut_above(s: &Soup, y: f32) -> (Soup, Vec<u32>) {
    let mut out = Soup::default();
    let mut kept: HashMap<u32, u32> = HashMap::new();
    let mut crossing: HashMap<(u32, u32), u32> = HashMap::new();
    let mut keep = |out: &mut Soup, v: u32| -> u32 {
        *kept.entry(v).or_insert_with(|| {
            out.p.push(s.p[v as usize]);
            out.p.len() as u32 - 1
        })
    };
    for t in &s.t {
        let below = t.map(|v| s.p[v as usize].y <= y);
        if below.iter().all(|b| !b) {
            continue;
        }
        let mut polygon: Vec<u32> = Vec::new();
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (ia, ib) = (below[k], below[(k + 1) % 3]);
            if ia {
                polygon.push(keep(&mut out, a));
            }
            if ia != ib {
                let ordered = if a < b { (a, b) } else { (b, a) };
                let id = *crossing.entry(ordered).or_insert_with(|| {
                    let (pa, pb) = (s.p[ordered.0 as usize], s.p[ordered.1 as usize]);
                    let f = (y - pa.y) / (pb.y - pa.y);
                    let mut p = pa.lerp(pb, f);
                    p.y = y;
                    out.p.push(p);
                    out.p.len() as u32 - 1
                });
                polygon.push(id);
            }
        }
        for k in 1..polygon.len().saturating_sub(1) {
            let tri = [polygon[0], polygon[k], polygon[k + 1]];
            if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
                out.t.push(tri);
            }
        }
    }
    let rim = open_loop(&out);
    (out, rim)
}

/// The longest closed chain of edges that belong to one triangle only.
pub fn open_loop(s: &Soup) -> Vec<u32> {
    let mut directed: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &s.t {
        for k in 0..3 {
            *directed.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    let mut next: HashMap<u32, u32> = HashMap::new();
    for (&(a, b), _) in &directed {
        if !directed.contains_key(&(b, a)) {
            next.insert(a, b);
        }
    }
    let mut best: Vec<u32> = Vec::new();
    let mut seen: std::collections::HashSet<u32> = Default::default();
    let mut starts: Vec<u32> = next.keys().copied().collect();
    starts.sort_unstable();
    for start in starts {
        if seen.contains(&start) {
            continue;
        }
        let mut chain = vec![start];
        seen.insert(start);
        let mut at = start;
        while let Some(&n) = next.get(&at) {
            if n == start || !seen.insert(n) {
                break;
            }
            chain.push(n);
            at = n;
        }
        if chain.len() > best.len() {
            best = chain;
        }
    }
    best
}

/// Edges used by one triangle only: zero for a closed surface. Welded by position, so two
/// vertices at one place count as one.
pub fn open_edges(positions: &[Vec3], indices: &[u32]) -> usize {
    let mut weld: HashMap<[i32; 3], u32> = HashMap::new();
    let ids: Vec<u32> = positions
        .iter()
        .map(|&p| {
            let next = weld.len() as u32;
            *weld.entry(key(p)).or_insert(next)
        })
        .collect();
    let mut count: HashMap<(u32, u32), i32> = HashMap::new();
    for t in indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (ids[t[k] as usize], ids[t[(k + 1) % 3] as usize]);
            if a != b {
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
    }
    count.values().filter(|&&c| c == 1).count()
}

// ---- Weights -----------------------------------------------------------------------------------

/// Height-wise weights of the trunk and head bones at `y`.
pub fn trunk_weights(y: f32, j: &[Vec3; COUNT]) -> [f32; 6] {
    let ramp = |bone: usize, half: f32| smooth(j[bone].y - half, j[bone].y + half, y);
    let (spine, chest, upper, neck) = (ramp(SPINE, 0.05), ramp(CHEST, 0.05), ramp(UPPER_CHEST, 0.05), ramp(NECK, 0.03));
    let head = smooth(j[NECK].y + 0.25 * (j[HEAD].y - j[NECK].y), j[HEAD].y, y);
    [1.0 - spine, spine * (1.0 - chest), chest * (1.0 - upper), upper * (1.0 - neck), neck * (1.0 - head), neck * head]
}

/// Weights of a point of the body surface to the 22 body bones, before smoothing.
fn raw_weights(m: &Mannequin, j: &[Vec3; COUNT], p: Vec3) -> [f32; BODY] {
    let mut w = [0.0f32; BODY];
    let side = usize::from(p.x >= 0.0);
    let ax = p.x.abs();
    let q = vec3(-ax, p.y, p.z);
    let [trunk, arm, leg, _] = &m.lofts;
    let d_trunk = trunk.distance(p);
    let arm_share = smooth(0.025, -0.025, arm.distance(q) - d_trunk) * smooth(j[HIPS].y + 0.15, j[HIPS].y + 0.25, p.y);
    // Far from a volume its distance is only a bound: the legs belong below the hips.
    let leg_share = smooth(0.05, -0.05, leg.distance(q) - d_trunk) * smooth(j[L_UPPER_LEG].y + 0.07, j[L_UPPER_LEG].y - 0.05, p.y);


    let (shoulder, elbow, wrist) = (j[L_UPPER_ARM].x.abs(), j[L_LOWER_ARM].x.abs(), j[L_HAND].x.abs());
    let upper = smooth(shoulder + 0.0, shoulder + 0.15, ax);
    let lower = smooth(elbow - 0.04, elbow + 0.04, ax);
    let hand = smooth(wrist - 0.02, wrist + 0.02, ax);
    let arm_bone = L_SHOULDER + side * 4;
    w[arm_bone + 1] = arm_share * upper * (1.0 - lower);
    w[arm_bone + 2] = arm_share * lower * (1.0 - hand);
    w[arm_bone + 3] = arm_share * hand;

    let (knee, ankle, toe) = (j[L_LOWER_LEG], j[L_FOOT], j[L_TOE]);
    let below_knee = smooth(knee.y + 0.055, knee.y - 0.055, p.y);
    let below_ankle = smooth(ankle.y + 0.035, ankle.y - 0.02, p.y);
    let ahead = smooth(toe.z + 0.035, toe.z - 0.005, p.z);
    // At the midline a leg is the nearer one only by a hair: both thighs share the skin between
    // them about equally, so the crotch travels to the middle of the two and the inner thighs meet
    // in a V. The hips' share rises with height, through the leg ramp above.
    let left = smooth(SPLIT, -SPLIT, p.x);
    let parts = [
        leg_share * (1.0 - below_knee),
        leg_share * below_knee * (1.0 - below_ankle),
        leg_share * below_ankle * (1.0 - ahead),
        leg_share * below_ankle * ahead,
    ];
    for (k, part) in parts.into_iter().enumerate() {
        w[L_UPPER_LEG + k] += part * left;
        w[R_UPPER_LEG + k] += part * (1.0 - left);
    }

    let left_over = 1.0 - w.iter().sum::<f32>();
    let trunk_w = trunk_weights(p.y, j);
    // The collarbone carries the shoulder's top and the arm's root.
    let top = j[L_SHOULDER].y;
    let clavicle = 0.6 * smooth(0.04, shoulder, ax) * smooth(top - 0.09, top - 0.02, p.y);
    for (k, t) in trunk_w.into_iter().enumerate() {
        w[k] += left_over * t * (1.0 - clavicle);
    }
    w[arm_bone] += left_over * clavicle;
    w
}

const EXTRA: usize = 40;
/// Rounds more at the hips alone.
const HIP_EXTRA: usize = 60;
/// The power the hips' share of the thighs is bent by: 1 - (1 - share)^HIP_BEND.
const HIP_BEND: f32 = 2.0;
/// Half the width, metres, over which the skin between the thighs goes from one leg to the other.
const SPLIT: f32 = 0.035;

/// Thighs that touch leave skin on the midline far down; the pelvis ends a hand's breadth or
/// two under the hip joint.
pub fn crotch_floor(lowest: f32, joint: f32) -> f32 {
    lowest.clamp(joint - 0.17, joint - 0.05)
}

/// Smooth weights for every vertex, four bones each, summing to one.
pub fn body_weights(m: &Mannequin, j: &[Vec3; COUNT], soup: &Soup) -> Vec<[(u8, f32); 4]> {
    let n = soup.p.len();
    let mut w: Vec<[f32; BODY]> = soup.p.iter().map(|&p| raw_weights(m, j, p)).collect();
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in &soup.t {
        for k in 0..3 {
            near[t[k] as usize].push(t[(k + 1) % 3]);
            near[t[k] as usize].push(t[(k + 2) % 3]);
        }
    }
    for list in &mut near {
        list.sort_unstable();
        list.dedup();
    }
    // Where a joint turns far, the change of bone is spread wider: more smoothing around the
    // shoulders and the hips.
    let wide: Vec<bool> = soup
        .p
        .iter()
        .map(|p| [L_UPPER_ARM, R_UPPER_ARM, L_UPPER_LEG, R_UPPER_LEG].iter().any(|&b| p.distance(j[b]) < 0.16))
        .collect();
    // The hips turn furthest of all: a knee raised to the chest folds the groin past a right
    // angle, and the skin there folds over itself unless the change of bone is spread wider still.
    let hip: Vec<bool> = soup.p.iter().map(|p| [L_UPPER_LEG, R_UPPER_LEG].iter().any(|&b| p.distance(j[b]) < 0.16)).collect();
    for round in 0..16 + EXTRA + HIP_EXTRA {
        let old = w.clone();
        for (i, row) in w.iter_mut().enumerate() {
            if near[i].is_empty() || (round >= 16 && !wide[i]) || (round >= 16 + EXTRA && !hip[i]) {
                continue;
            }
            for (k, v) in row.iter_mut().enumerate() {
                let mean = near[i].iter().map(|&o| old[o as usize][k]).sum::<f32>() / near[i].len() as f32;
                *v = 0.5 * old[i][k] + 0.5 * mean;
            }
        }
    }
    // Smoothed, the thighs' share at the hips rises evenly, and an evenly blended groin turns
    // half way with a raised knee: the thigh's top flattens into a straight line and meets the
    // belly in a sharp crease. Bent toward the thigh, the skin goes over to it sooner and keeps
    // its round top; the change of bone gathers at the crease.
    for (row, h) in w.iter_mut().zip(&hip) {
        let legs: f32 = (0..4).map(|k| row[L_UPPER_LEG + k] + row[R_UPPER_LEG + k]).sum();
        if !*h || legs <= 1e-4 || legs >= 1.0 - 1e-4 {
            continue;
        }
        let bent = 1.0 - (1.0 - legs).powf(HIP_BEND);
        for (b, v) in row.iter_mut().enumerate() {
            let leg = (L_UPPER_LEG..L_UPPER_LEG + 4).contains(&b) || (R_UPPER_LEG..R_UPPER_LEG + 4).contains(&b);
            *v *= if leg { bent / legs } else { (1.0 - bent) / (1.0 - legs) };
        }
    }
    // Smoothing also carries the arms' weights in over the chest, which the arms do not move:
    // what they hold inside the shoulder line goes back to the trunk.
    for (row, p) in w.iter_mut().zip(&soup.p) {
        let shoulder = j[L_UPPER_ARM].x.abs();
        let keep = smooth(shoulder - 0.04, shoulder + 0.08, p.x.abs());
        let trunk = trunk_weights(p.y, j);
        for side in 0..2 {
            for arm in 1..4 {
                let bone = L_SHOULDER + side * 4 + arm;
                let back = row[bone] * (1.0 - keep);
                row[bone] -= back;
                for (k, t) in trunk.iter().enumerate() {
                    row[k] += back * t;
                }
            }
        }
    }
    w.iter().zip(&soup.p).map(|(row, &p)| top_four(&with_helpers(row, p, j))).collect()
}

/// A body vertex's weights with what the hips and each thigh hold in common given to that
/// side's helper, twice over, as the helper turns half as far: where both bones hold half, the
/// skin turns rigidly with the helper instead of being averaged between the two. Only round
/// the hip joint: further off, the little the two still share is smoothing's tail.
pub fn with_helpers(row: &[f32; BODY], p: Vec3, j: &[Vec3; COUNT]) -> [f32; COUNT] {
    let mut full = [0.0f32; COUNT];
    full[..BODY].copy_from_slice(row);
    // The tests' body before the helpers, to compare against.
    #[cfg(test)]
    if NO_HELPERS.with(|n| n.get()) {
        return full;
    }
    // Where both thighs hold some of it (the crotch), the hips' weight is split between the two
    // sides as they hold the thighs, so the two helpers take it over instead of adding to it:
    // a vertex keeps no more bones than it had, and none is dropped by the four-bone limit.
    let hips = full[HIPS];
    let legs: f32 = HELPERS.iter().map(|&(_, thigh)| full[thigh]).sum();
    for (helper, thigh) in HELPERS {
        if legs <= 1e-6 {
            break;
        }
        let near = smooth(HELPER_REACH, HELPER_REACH * 0.6, p.distance(j[thigh]));
        let common = (hips * full[thigh] / legs).min(full[thigh]) * HELPER_SHARE * near;
        if common > 1e-4 {
            full[HIPS] -= common;
            full[thigh] -= common;
            full[helper] += 2.0 * common;
        }
    }
    full
}

/// The four largest weights, renormalised.
pub fn top_four(row: &[f32]) -> [(u8, f32); 4] {
    let mut order: Vec<usize> = (0..row.len()).collect();
    order.sort_by(|&a, &b| row[b].total_cmp(&row[a]));
    let total: f32 = order.iter().take(4).map(|&i| row[i]).sum();
    let mut out = [(0u8, 0.0f32); 4];
    if total <= 0.0 {
        out[0] = (0, 1.0);
        return out;
    }
    for (slot, &i) in out.iter_mut().zip(&order) {
        *slot = (i as u8, row[i] / total);
    }
    out
}

// ---- Fingers -----------------------------------------------------------------------------------

/// One closed tube per finger, skinned to its joints. Positions, normals, triangles, weights.
pub fn fingers(j: &[Vec3; COUNT]) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>, Vec<[(u8, f32); 4]>) {
    const AROUND: usize = 8;
    let (mut positions, mut normals, mut indices, mut weights) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for side in 0..2 {
        let hand = L_HAND + side * 4;
        let size = j[hand].distance(j[finger(side, 2, 0)]) / 0.067;
        for digit in 0..5 {
            let joint = |k: usize| j[finger(side, digit, k)];
            let bone = |k: usize| finger(side, digit, k) as u8;
            let (p1, p2, p3) = (joint(0), joint(1), joint(2));
            let (d1, d2) = ((p2 - p1).normalize(), (p3 - p2).normalize());
            let reach = p2.distance(p3) * 0.8;
            let grow = if digit == 0 { 1.22 } else { [1.0, 1.0, 0.97, 0.85][digit - 1] };
            let r = [0.0078, 0.0070, 0.0058].map(|v| v * size * grow);
            let hand_bone = hand as u8;
            let mid = |a: Vec3, b: Vec3| (a + b) * 0.5;
            // Ring centre, direction, radius, weights.
            let rings: Vec<(Vec3, Vec3, f32, [(u8, f32); 2])> = vec![
                (p1 - d1 * 0.014 * size, d1, r[0] * 0.92, [(hand_bone, 1.0), (0, 0.0)]),
                (p1, d1, r[0], [(hand_bone, 0.5), (bone(0), 0.5)]),
                (mid(p1, p2), d1.lerp(d2, 0.5).normalize(), (r[0] + r[1]) * 0.5, [(bone(0), 1.0), (0, 0.0)]),
                (p2, d1.lerp(d2, 0.5).normalize(), r[1], [(bone(0), 0.5), (bone(1), 0.5)]),
                (mid(p2, p3), d2, (r[1] + r[2]) * 0.5, [(bone(1), 1.0), (0, 0.0)]),
                (p3, d2, r[2], [(bone(1), 0.5), (bone(2), 0.5)]),
                (p3 + d2 * reach * 0.6, d2, r[2] * 0.95, [(bone(2), 1.0), (0, 0.0)]),
                (p3 + d2 * reach, d2, r[2] * 0.62, [(bone(2), 1.0), (0, 0.0)]),
            ];
            let first = positions.len() as u32;
            for (c, d, radius, w) in &rings {
                let a = d.cross(Vec3::Y).normalize_or(Vec3::Z);
                let b = a.cross(*d);
                for k in 0..AROUND {
                    let t = std::f32::consts::TAU * k as f32 / AROUND as f32;
                    let out = a * t.cos() + b * t.sin();
                    positions.push(*c + out * *radius);
                    normals.push(out);
                    weights.push([(w[0].0, w[0].1), (w[1].0, w[1].1), (0, 0.0), (0, 0.0)]);
                }
            }
            let cap = |positions: &mut Vec<Vec3>, normals: &mut Vec<Vec3>, weights: &mut Vec<[(u8, f32); 4]>, at: Vec3, axis: Vec3, w: u8| {
                positions.push(at);
                normals.push(axis);
                weights.push([(w, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
                positions.len() as u32 - 1
            };
            let last = rings.last().unwrap();
            let base_cap = cap(&mut positions, &mut normals, &mut weights, rings[0].0 - d1 * rings[0].2 * 0.6, -d1, hand_bone);
            let tip_cap = cap(&mut positions, &mut normals, &mut weights, last.0 + d2 * last.2 * 0.7, d2, bone(2));
            // Winding is fixed by testing the first quad against its outward direction.
            let ring_at = |r: usize, c: usize| first + (r * AROUND + c % AROUND) as u32;
            let probe = {
                let (a, b, c) = (positions[ring_at(0, 0) as usize], positions[ring_at(0, 1) as usize], positions[ring_at(1, 1) as usize]);
                (b - a).cross(c - a).dot(normals[ring_at(0, 0) as usize])
            };
            let flip = probe < 0.0;
            let mut tri = |a: u32, b: u32, c: u32| {
                if flip {
                    indices.extend([a, c, b]);
                } else {
                    indices.extend([a, b, c]);
                }
            };
            for r in 0..rings.len() - 1 {
                for c in 0..AROUND {
                    tri(ring_at(r, c), ring_at(r, c + 1), ring_at(r + 1, c + 1));
                    tri(ring_at(r, c), ring_at(r + 1, c + 1), ring_at(r + 1, c));
                }
            }
            for c in 0..AROUND {
                tri(base_cap, ring_at(0, c + 1), ring_at(0, c));
                tri(tip_cap, ring_at(rings.len() - 1, c), ring_at(rings.len() - 1, c + 1));
            }
        }
    }
    (positions, normals, indices, weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bone_table_is_the_motion_tools() {
        let source = include_str!("../../../tametsume/src/skeleton.rs");
        let rows: Vec<(String, i32, [f32; 3])> = source
            .lines()
            .filter_map(|line| {
                let (_, rest) = line.split_once(" = \"J_Bip_")?;
                let (name, rest) = rest.split_once('"')?;
                let rest = rest.trim_start_matches([',', ' ']);
                let (parent, rest) = rest.split_once(',')?;
                let numbers: Vec<f32> = rest.trim().trim_start_matches('[').trim_end_matches("];").split(',').filter_map(|v| v.trim().parse().ok()).collect();
                Some((format!("J_Bip_{name}"), parent.trim().parse().ok()?, [numbers[0], numbers[1], numbers[2]]))
            })
            .collect();
        assert_eq!(rows.len(), SKELETON);
        for (i, (name, parent, _)) in rows.iter().enumerate() {
            assert_eq!(NAMES[i], name);
            assert_eq!(PARENTS[i], *parent, "{name}");
        }
        // The finger table is the left hand's, from the wrist, at the tool's own hand size.
        let hand = rows[L_HAND].2;
        let size = (Vec3::from_array(rows[finger(0, 2, 0)].2) - Vec3::from_array(hand)).length() / 0.067;
        assert!((size - 1.0).abs() < 0.03, "{size}");
        for (i, offset) in FINGERS.iter().enumerate() {
            let from_tool = Vec3::from_array(rows[BODY + i].2) - Vec3::from_array(hand);
            assert!((from_tool - Vec3::from_array(*offset)).length() < 0.004, "finger joint {i}: {from_tool} against {offset:?}");
        }
    }
}
