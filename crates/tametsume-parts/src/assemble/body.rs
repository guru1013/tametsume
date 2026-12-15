//! The body as one skinned surface on the motion tool's skeleton, in its T-pose: the volume
//! mannequin of `tametsume_character::figure`, lifted level at the arms, meshed, thinned,
//! cut at the neck and weighted to the bones with smooth falloffs. The arms end just before
//! the wrists; the hands are made apart, much finer (`hand`).

use glam::{Quat, Vec3, vec3};
use std::collections::HashMap;
use tametsume_character::curve::smooth;
use tametsume_character::figure::{Loft, Mannequin, Point, Preset};

pub const COUNT: usize = 52;
/// Bones before the fingers.
pub const BODY: usize = 22;

/// The motion tool's bones, parents first (`crates/tametsume/src/skeleton.rs`).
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
];

pub const PARENTS: [i32; COUNT] = [
    -1, 0, 1, 2, 3, 4, 3, 6, 7, 8, 3, 10, 11, 12, 0, 14, 15, 16, 0, 18, 19, 20,
    9, 22, 23, 9, 25, 26, 9, 28, 29, 9, 31, 32, 9, 34, 35,
    13, 37, 38, 13, 40, 41, 13, 43, 44, 13, 46, 47, 13, 49, 50,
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

/// Index of a finger joint. `side` 0 is left; `digit` 0 is the thumb.
pub fn finger(side: usize, digit: usize, joint: usize) -> usize {
    BODY + side * 15 + digit * 3 + joint
}

/// Where each finger joint sits from the left wrist when the left hand is 0.067 m from wrist
/// to middle knuckle: thumb, index, middle, ring, little, three joints each. The motion
/// tool's own table; a test compares it with that file.
pub const FINGERS: [[f32; 3]; 15] = tametsume_character::hand::FINGERS;

/// The hand's size against the skeleton's: the standard figure's as it is, and
/// with the preset's `scale.hand` (a man's 1.1 to 1.2) somewhat over.
pub fn hand_size(preset: &Preset) -> f32 {
    preset.hand_scale().powf(0.6)
}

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
    // The arm ends a little before the wrist, inside the hand's own forearm (`hand`).
    let wrist = m.skeleton.joints["Hand"];
    let m = m.arms_ending_at(wrist + Vec3::X * super::hand::BODY_CUT * palm / 0.067 * hand_size(preset), -Vec3::X);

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
    // The skeleton's hand goes with the height alone; an anime woman's hand is drawn smaller
    // and a man's bigger (research_notes/character/benchmark.md), which the preset's thicker
    // or thinner hand (`scale.hand`) says.
    let size = ha.distance(at("MiddleProximal")) / 0.067 * hand_size(preset);
    let table = tametsume_character::hand::table(0.35);
    for side in 0..2 {
        let flip = |v: Vec3| if side == 0 { v } else { mirror(v) };
        let first = L_SHOULDER + side * 4;
        out[first] = flip(vec3(ua.x * 0.18, ua.y + 0.02, 0.0));
        out[first + 1] = flip(ua);
        out[first + 2] = flip(la);
        out[first + 3] = flip(ha);
        for (i, offset) in table.iter().enumerate() {
            out[BODY + side * 15 + i] = flip(ha + Vec3::from_array(*offset) * size);
        }
        let leg = L_UPPER_LEG + side * 4;
        out[leg] = flip(at("UpperLeg"));
        out[leg + 1] = flip(at("LowerLeg"));
        out[leg + 2] = flip(at("Foot"));
        out[leg + 3] = flip(at("Toes"));
    }
    (m, points, out)
}

// ---- The surface -------------------------------------------------------------------------------

pub use tametsume_character::hand::{Soup, decimate, key, weld};

/// Keep what lies below the plane `y`; the cut is closed by nothing and returned as the loop
/// of vertices that now stands open, in the order the surface runs along it.
pub fn cut_above(s: &Soup, y: f32) -> (Soup, Vec<u32>) {
    cut_beyond(s, Vec3::Y, y)
}

/// Keep what lies on the near side of the plane `p . n = d`; as `cut_above`.
pub fn cut_beyond(s: &Soup, n: Vec3, d: f32) -> (Soup, Vec<u32>) {
    let y = d;
    let height = |p: Vec3| p.dot(n);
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
        let below = t.map(|v| height(s.p[v as usize]) <= y);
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
                    let f = (y - height(pa)) / (height(pb) - height(pa));
                    let p = pa.lerp(pb, f);
                    let p = p + n * (y - height(p));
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
/// How many edges of the welded soup have a triangle on one side only.
pub fn soup_open_edges(s: &Soup) -> usize {
    let mut directed: std::collections::HashSet<(u32, u32)> = Default::default();
    for t in &s.t {
        for k in 0..3 {
            directed.insert((t[k], t[(k + 1) % 3]));
        }
    }
    directed.iter().filter(|&&(a, b)| !directed.contains(&(b, a))).count()
}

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


    // The arm ends before the wrist: the hand and the wrist's skin are the hand's own (`hand`).
    let (shoulder, elbow) = (j[L_UPPER_ARM].x.abs(), j[L_LOWER_ARM].x.abs());
    let upper = smooth(shoulder - 0.01, shoulder + UPPER_RAMP, ax);
    let lower = smooth(elbow - 0.04, elbow + 0.04, ax);
    let arm_bone = L_SHOULDER + side * 4;
    w[arm_bone + 1] = arm_share * upper * (1.0 - lower);
    w[arm_bone + 2] = arm_share * lower;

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
    let cap = 0.6 * smooth(0.04, shoulder, ax) * smooth(top - 0.09, top - 0.02, p.y);
    // The shoulder blade behind and the chest's edge in front ride on the collarbone too, down
    // to the armpit: when the arm rises they rise with it, so the skin between the trunk and the
    // arm turns over two joints instead of stretching over one, and the armpit stays a hollow.
    let girdle = CLAVICLE_SHARE * smooth(shoulder - 0.075, shoulder - 0.01, ax) * smooth(top - 0.20, top - 0.09, p.y);
    let clavicle = cap.max(girdle);
    for (k, t) in trunk_w.into_iter().enumerate() {
        w[k] += left_over * t * (1.0 - clavicle);
    }
    w[arm_bone] += left_over * clavicle;
    w
}

const EXTRA: usize = 40;
/// How much of the shoulder blade and the chest's edge the collarbone carries.
const CLAVICLE_SHARE: f32 = 0.5;
/// Where the arms' weights are handed back to the trunk, metres inside and outside the shoulder joint.
const KEEP_IN: f32 = 0.05;
const KEEP_OUT: f32 = 0.015;
/// How far past the shoulder joint the upper arm takes all of its skin, metres.
const UPPER_RAMP: f32 = 0.07;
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
        // Only inside the joint: past it the skin is the arm's, or the arm's root lags behind
        // the trunk when it rises and the armpit stretches into a web.
        let keep = smooth(shoulder - KEEP_IN, shoulder + KEEP_OUT, p.x.abs());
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
    w.iter().map(|row| top_four(row)).collect()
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
        assert_eq!(rows.len(), COUNT);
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

// ---- Helper bones of the native file -----------------------------------------------------------

/// A bone beyond the humanoid skeleton that the native `.glb` carries and its animations drive.
/// It is a child of `parent`, sits at `joint`'s joint and turns by its `rule`, baked into every
/// frame when the file is written: the game only plays it back.
pub struct Helper {
    pub name: &'static str,
    pub parent: usize,
    pub joint: usize,
    pub rule: Rule,
}

pub enum Rule {
    /// `share` of the way from the parent's turn to `toward`'s swing (its turn less its roll
    /// about its own length): skin that follows a limb part of the way.
    Follow { toward: usize, share: f32 },
    /// `joint`'s swing from the parent, rolled `phase` of the way to `end`'s roll about `joint`'s
    /// length: the roll of a limb spread along it, as a real forearm's two bones spread it,
    /// instead of wringing the skin at one end.
    Roll { end: usize, phase: f32 },
}

const fn follow(name: &'static str, parent: usize, joint: usize, toward: usize, share: f32) -> Helper {
    Helper { name, parent, joint, rule: Rule::Follow { toward, share } }
}

const fn roll(name: &'static str, parent: usize, joint: usize, end: usize, phase: f32) -> Helper {
    Helper { name, parent, joint, rule: Rule::Roll { end, phase } }
}

/// The deltoids: the skin over the shoulder's cap swings half as far as the upper arm, so a raised
/// arm keeps the cap's volume instead of folding to a thin neck between the collarbone and the arm,
/// as linear blend skinning does with no bone between them. The shoulder blades: the skin over
/// them follows the collarbone and a quarter of the arm's swing, sliding round the ribs when the
/// arm reaches forward and turning up when it rises. The arms' rolls: the upper arm's skin rolls
/// from none at the shoulder to all of it at the elbow, the forearm's from none at the elbow to
/// the hand's at the wrist. The hips: the skin round each hip joint, where the pelvis and the
/// thigh share it, swings half as far as the thigh, so a knee raised past a right angle keeps the
/// groin and the crease of the hip round instead of flattening them to a straight fold.
pub const HELPERS: [Helper; 20] = [
    follow("J_Adj_L_Deltoid", L_SHOULDER, L_UPPER_ARM, L_UPPER_ARM, 0.5),
    follow("J_Adj_R_Deltoid", R_SHOULDER, R_UPPER_ARM, R_UPPER_ARM, 0.5),
    follow("J_Adj_L_Scapula", L_SHOULDER, L_SHOULDER, L_UPPER_ARM, SCAPULA_SHARE),
    follow("J_Adj_R_Scapula", R_SHOULDER, R_SHOULDER, R_UPPER_ARM, SCAPULA_SHARE),
    roll("J_Adj_L_UpperArmTwist0", L_SHOULDER, L_UPPER_ARM, L_UPPER_ARM, 0.0),
    roll("J_Adj_L_UpperArmTwist1", L_SHOULDER, L_UPPER_ARM, L_UPPER_ARM, 1.0 / 3.0),
    roll("J_Adj_L_UpperArmTwist2", L_SHOULDER, L_UPPER_ARM, L_UPPER_ARM, 2.0 / 3.0),
    roll("J_Adj_R_UpperArmTwist0", R_SHOULDER, R_UPPER_ARM, R_UPPER_ARM, 0.0),
    roll("J_Adj_R_UpperArmTwist1", R_SHOULDER, R_UPPER_ARM, R_UPPER_ARM, 1.0 / 3.0),
    roll("J_Adj_R_UpperArmTwist2", R_SHOULDER, R_UPPER_ARM, R_UPPER_ARM, 2.0 / 3.0),
    roll("J_Adj_L_ForeArmTwist0", L_UPPER_ARM, L_LOWER_ARM, L_HAND, 0.0),
    roll("J_Adj_L_ForeArmTwist1", L_UPPER_ARM, L_LOWER_ARM, L_HAND, 1.0 / 3.0),
    roll("J_Adj_L_ForeArmTwist2", L_UPPER_ARM, L_LOWER_ARM, L_HAND, 2.0 / 3.0),
    roll("J_Adj_L_ForeArmTwist3", L_UPPER_ARM, L_LOWER_ARM, L_HAND, 1.0),
    roll("J_Adj_R_ForeArmTwist0", R_UPPER_ARM, R_LOWER_ARM, R_HAND, 0.0),
    roll("J_Adj_R_ForeArmTwist1", R_UPPER_ARM, R_LOWER_ARM, R_HAND, 1.0 / 3.0),
    roll("J_Adj_R_ForeArmTwist2", R_UPPER_ARM, R_LOWER_ARM, R_HAND, 2.0 / 3.0),
    roll("J_Adj_R_ForeArmTwist3", R_UPPER_ARM, R_LOWER_ARM, R_HAND, 1.0),
    follow("J_Adj_L_Hip", HIPS, L_UPPER_LEG, L_UPPER_LEG, 0.5),
    follow("J_Adj_R_Hip", HIPS, R_UPPER_LEG, R_UPPER_LEG, 0.5),
];

/// How much of the arm's swing the skin over the shoulder blade takes, past the collarbone's.
const SCAPULA_SHARE: f32 = 0.25;
/// How far from the shoulder joint, metres, the deltoid takes skin.
const DELTOID_REACH: f32 = 0.13;
/// How far from the hip joint, metres, the hip helper takes skin.
pub const HIP_REACH: f32 = 0.2;

/// The part of `q` that turns about `axis`, and the rest: `q = swing * twist`.
fn swing_twist(q: Quat, axis: Vec3) -> (Quat, Quat) {
    let along = Vec3::new(q.x, q.y, q.z).dot(axis) * axis;
    let twist = Quat::from_xyzw(along.x, along.y, along.z, q.w);
    let twist = if twist.length_squared() < 1e-12 { Quat::IDENTITY } else { twist.normalize() };
    ((q * twist.inverse()).normalize(), twist)
}

/// The rest direction of a limb part: from its joint to the next one along the arm.
fn length_of(rest: &[Vec3; COUNT], bone: usize) -> Vec3 {
    (rest[bone + 1] - rest[bone]).normalize()
}

/// A helper's turn in a frame, from the world turns of the humanoid bones.
pub fn helper_turn(h: &Helper, rest: &[Vec3; COUNT], rotation: &[Quat; COUNT]) -> Quat {
    let from = rotation[h.parent];
    match h.rule {
        Rule::Follow { toward, share } => {
            let (swing, _) = swing_twist(from.inverse() * rotation[toward], length_of(rest, toward));
            (from * Quat::IDENTITY.slerp(swing, share)).normalize()
        }
        Rule::Roll { end, phase } => {
            let axis = length_of(rest, h.joint);
            let (swing, _) = swing_twist(from.inverse() * rotation[h.joint], axis);
            let base = from * swing;
            let (_, twist) = swing_twist(base.inverse() * rotation[end], axis);
            (base * Quat::IDENTITY.slerp(twist, phase)).normalize()
        }
    }
}

/// Weights for the native file. Where a vertex near the shoulder is shared between the trunk's
/// side and the upper arm, the shared part goes to the deltoid; the collarbone's share of the
/// back goes to the shoulder blade; each arm part's own weight is spread over its roll helpers by
/// how far along the part the vertex lies. `first_helper` is the helpers' first index among the
/// skin's joints; the result keeps the four largest, summing to one.
pub fn helper_weights(rest: &[Vec3; COUNT], p: Vec3, joints: [u8; 4], weights: [f32; 4], first_helper: usize) -> ([u8; 4], [f32; 4]) {
    let mut row: Vec<(usize, f32)> = joints.iter().zip(weights).filter(|e| e.1 > 0.0).map(|(&j, w)| (j as usize, w)).collect();
    let index = |name: &str| first_helper + HELPERS.iter().position(|h| h.name == name).unwrap();
    for side in ["L", "R"] {
        let (shoulder, upper) = if side == "L" { (L_SHOULDER, L_UPPER_ARM) } else { (R_SHOULDER, R_UPPER_ARM) };
        // The deltoid: over the cap and the arm's root only; inward of the joint the chest is the trunk's.
        let d = p.distance(rest[upper]);
        if d < DELTOID_REACH {
            let outward = smooth(rest[upper].x.abs() - 0.06, rest[upper].x.abs() - 0.02, p.x.abs());
            let near = smooth(DELTOID_REACH, DELTOID_REACH * 0.5, d) * outward;
            let before = |b: usize| b == shoulder || b == UPPER_CHEST || b == CHEST;
            let a: f32 = row.iter().filter(|e| before(e.0)).map(|e| e.1).sum();
            let b: f32 = row.iter().filter(|e| e.0 == upper).map(|e| e.1).sum();
            let shared = 2.0 * a.min(b) * near;
            if shared > 1e-4 {
                for e in &mut row {
                    if before(e.0) {
                        e.1 *= 1.0 - shared * 0.5 / a;
                    } else if e.0 == upper {
                        e.1 *= 1.0 - shared * 0.5 / b;
                    }
                }
                row.push((index(&format!("J_Adj_{side}_Deltoid")), shared));
            }
        }
        // The shoulder blade: the collarbone's share of the skin behind the shoulder.
        let back = smooth(rest[shoulder].z - 0.01, rest[shoulder].z - 0.04, p.z);
        if back > 0.0 {
            let blade = index(&format!("J_Adj_{side}_Scapula"));
            let mut moved = 0.0;
            for e in &mut row {
                if e.0 == shoulder {
                    moved += e.1 * back;
                    e.1 *= 1.0 - back;
                }
            }
            if moved > 1e-4 {
                row.push((blade, moved));
            }
        }
        // The rolls: each part's weight spread between the helpers at the phases either side of
        // where along it the vertex lies; the upper arm itself is phase 1.
        // Thirds keep a blend between two neighbours from narrowing a rolled arm by more than a few
        // per cent.
        for (bone, names) in [(upper, ["UpperArmTwist0", "UpperArmTwist1", "UpperArmTwist2", ""]), (upper + 1, ["ForeArmTwist0", "ForeArmTwist1", "ForeArmTwist2", "ForeArmTwist3"])] {
            let (a, b) = (rest[bone], rest[bone + 1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            let slots: Vec<usize> = names.iter().map(|n| if n.is_empty() { bone } else { index(&format!("J_Adj_{side}_{n}")) }).collect();
            let k = ((t * 3.0) as usize).min(2);
            let f = t * 3.0 - k as f32;
            let w: f32 = row.iter().filter(|e| e.0 == bone).map(|e| e.1).sum();
            if w <= 0.0 {
                continue;
            }
            row.retain(|e| e.0 != bone);
            row.push((slots[k], w * (1.0 - f)));
            row.push((slots[k + 1], w * f));
        }
    }
    // The hips: what the pelvis and each thigh hold in common goes to that side's helper, twice
    // over as it turns half as far, so where both hold half the skin turns rigidly with it. In
    // the crotch both thighs share the pelvis; it is split between them as they hold the thighs,
    // so a vertex gains no bone it did not have.
    let pelvis: f32 = row.iter().filter(|e| e.0 == HIPS).map(|e| e.1).sum();
    fn held(row: &[(usize, f32)], b: usize) -> f32 {
        row.iter().filter(|e| e.0 == b).map(|e| e.1).sum()
    }
    let legs = held(&row, L_UPPER_LEG) + held(&row, R_UPPER_LEG);
    if pelvis > 1e-6 && legs > 1e-6 {
        for (side, thigh) in [("L", L_UPPER_LEG), ("R", R_UPPER_LEG)] {
            let leg = held(&row, thigh);
            let near = smooth(HIP_REACH, HIP_REACH * 0.6, p.distance(rest[thigh]));
            let now = held(&row, HIPS);
            let common = (pelvis * leg / legs).min(leg).min(now) * near;
            if common <= 1e-4 {
                continue;
            }
            for e in &mut row {
                if e.0 == HIPS {
                    e.1 -= common * e.1 / now;
                } else if e.0 == thigh {
                    e.1 -= common * e.1 / leg;
                }
            }
            row.push((index(&format!("J_Adj_{side}_Hip")), 2.0 * common));
        }
    }
    // The same bone may now appear twice.
    let mut merged: Vec<(usize, f32)> = Vec::new();
    for (b, w) in row {
        match merged.iter_mut().find(|e| e.0 == b) {
            Some(e) => e.1 += w,
            None => merged.push((b, w)),
        }
    }
    let mut row = merged;
    row.sort_by(|x, y| y.1.total_cmp(&x.1));
    row.truncate(4);
    let total: f32 = row.iter().map(|e| e.1).sum::<f32>().max(1e-6);
    let mut j = [0u8; 4];
    let mut w = [0.0f32; 4];
    for (i, (b, v)) in row.iter().enumerate() {
        j[i] = *b as u8;
        w[i] = v / total;
    }
    (j, w)
}
