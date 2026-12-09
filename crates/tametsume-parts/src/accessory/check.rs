//! The judging of accessories: fit, clashes, the face, posing, size and budget.

use super::anchor::*;
use super::make::{Item, Made};
use crate::{BONES, Issue};
use glam::{Mat3, Vec3, vec3};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Rest triangles of one piece, with its box.
struct Mesh {
    tris: Vec<[Vec3; 3]>,
    low: Vec3,
    high: Vec3,
}

fn mesh_of(p: &crate::Piece) -> Mesh {
    let tris: Vec<[Vec3; 3]> = p.indices.chunks(3).map(|t| [t[0], t[1], t[2]].map(|i| p.positions[i as usize])).collect();
    let (low, high) = p.positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &v| (l.min(v), h.max(v)));
    Mesh { tris, low, high }
}

fn overlap(a: &Mesh, b: &Mesh, margin: f32) -> bool {
    (a.low - margin).cmplt(b.high).all() && (b.low - margin).cmplt(a.high).all()
}

fn area(t: &[Vec3; 3]) -> f32 {
    (t[1] - t[0]).cross(t[2] - t[0]).length() / 2.0
}

fn warn(issues: &mut Vec<Issue>, level: &'static str, code: &'static str, message: String) {
    issues.push(Issue { level, code, message });
}

/// Where a segment meets a triangle, as the distances of its ends from the triangle's plane.
fn segment_through(a: Vec3, b: Vec3, t: &[Vec3; 3]) -> Option<(f32, f32)> {
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    let len = n.length();
    if len < 1e-12 {
        return None;
    }
    let n = n / len;
    let (da, db) = ((a - t[0]).dot(n), (b - t[0]).dot(n));
    if da * db >= 0.0 {
        return None;
    }
    let p = a + (b - a) * (da / (da - db));
    let inside = (0..3).all(|k| (t[(k + 1) % 3] - t[k]).cross(p - t[k]).dot(n) >= -1e-7);
    inside.then_some((da.abs(), db.abs()))
}

/// Ray against a triangle: distance along it.
fn ray_hit(origin: Vec3, dir: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = origin - t[0];
    let u = s.dot(p) / det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let d = e2.dot(q) / det;
    (d > 0.0).then_some(d)
}

/// Whether a point is inside a closed piece, by counting the crossings of one ray.
fn inside(m: &Mesh, p: Vec3) -> bool {
    let dir = vec3(0.3713, 0.8421, 0.3947).normalize();
    m.tris.iter().filter(|t| ray_hit(p, dir, t).is_some()).count() % 2 == 1
}

/// How far two pieces pass through each other: the deepest crossing, millimetres, and how many.
fn crossing(a: &Mesh, b: &Mesh) -> (f32, usize) {
    let mut deepest = 0.0f32;
    let mut count = 0;
    for (x, y) in [(a, b), (b, a)] {
        for t in &x.tris {
            let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            if !(low.cmple(y.high).all() && high.cmpge(y.low).all()) {
                continue;
            }
            for u in &y.tris {
                let (ulow, uhigh) = (u[0].min(u[1]).min(u[2]), u[0].max(u[1]).max(u[2]));
                if !(low.cmple(uhigh).all() && high.cmpge(ulow).all()) {
                    continue;
                }
                for k in 0..3 {
                    if let Some((da, db)) = segment_through(t[k], t[(k + 1) % 3], u) {
                        // Grazing contact is not a clash; one end must be well through.
                        let depth = da.min(db);
                        if depth > 0.0012 {
                            deepest = deepest.max(depth);
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    (deepest * 1000.0, count)
}

struct Sample {
    p: Vec3,
    w: f32,
    piece: usize,
}

fn samples(m: &Made) -> Vec<Sample> {
    let mut out = Vec::new();
    for (k, p) in m.pieces.iter().enumerate() {
        for t in p.indices.chunks(3) {
            let v = [t[0], t[1], t[2]].map(|i| p.positions[i as usize]);
            let a = area(&v);
            out.push(Sample { p: (v[0] + v[1] + v[2]) / 3.0, w: a, piece: k });
            for c in 0..3 {
                out.push(Sample { p: v[c], w: 0.0, piece: k });
            }
        }
    }
    out
}

fn in_root(m: &Made, p: Vec3) -> bool {
    m.roots.iter().any(|(c, r)| c.distance(p) < *r)
}

// ---- Posing ------------------------------------------------------------------------------------

pub(super) struct Pose {
    pub name: &'static str,
    turns: Vec<(usize, Vec3, f32)>,
}

pub(super) fn poses() -> Vec<Pose> {
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let both = |bones: [usize; 2], axis: [Vec3; 2], degrees: f32| bones.iter().zip(axis).map(|(&b, a)| (b, a, degrees)).collect::<Vec<_>>();
    let head = |axis: Vec3, neck: f32, head: f32| vec![(NECK, axis, neck), (HEAD, axis, head)];
    vec![
        Pose { name: "head turned left", turns: head(y, 22.0, 38.0) },
        Pose { name: "head turned right", turns: head(y, -22.0, -38.0) },
        Pose { name: "head down", turns: head(x, -12.0, -18.0) },
        Pose { name: "head up", turns: head(x, 10.0, 15.0) },
        Pose { name: "head tilted left", turns: head(z, -8.0, -14.0) },
        Pose { name: "head tilted right", turns: head(z, 8.0, 14.0) },
        Pose { name: "arms out to the side", turns: [both([L_UPPER_ARM, R_UPPER_ARM], [z, z], 0.0), vec![(L_UPPER_ARM, z, -90.0), (R_UPPER_ARM, z, 90.0)]].concat().into_iter().skip(2).collect() },
        Pose { name: "arms forward", turns: both([L_UPPER_ARM, R_UPPER_ARM], [x, x], 90.0) },
        Pose { name: "arms overhead", turns: vec![(L_UPPER_ARM, z, -140.0), (R_UPPER_ARM, z, 140.0)] },
        Pose { name: "elbows bent", turns: vec![(L_UPPER_ARM, x, 20.0), (R_UPPER_ARM, x, 20.0), (L_LOWER_ARM, x, 100.0), (R_LOWER_ARM, x, 100.0)] },
    ]
}

/// World turn and moved joint of every bone in a pose.
pub(super) struct Posed {
    turn: [Mat3; 19],
    joint: [Vec3; 19],
    rest: [Vec3; 19],
}

impl Posed {
    pub fn new(body: &Body, pose: &Pose) -> Posed {
        let rest: [Vec3; 19] = std::array::from_fn(|i| body.joint(BONES[i].0));
        let mut turn = [Mat3::IDENTITY; 19];
        let mut joint = rest;
        for i in 0..19 {
            let own = pose.turns.iter().filter(|t| t.0 == i).fold(Mat3::IDENTITY, |m, t| Mat3::from_axis_angle(t.1, t.2.to_radians()) * m);
            match BONES.iter().position(|b| b.0 == BONES[i].1) {
                Some(p) => {
                    turn[i] = turn[p] * own;
                    joint[i] = joint[p] + turn[p] * (rest[i] - rest[p]);
                }
                None => turn[i] = own,
            }
        }
        Posed { turn, joint, rest }
    }

    pub fn forward(&self, bone: usize, p: Vec3) -> Vec3 {
        self.joint[bone] + self.turn[bone] * (p - self.rest[bone])
    }

    pub fn back(&self, bone: usize, p: Vec3) -> Vec3 {
        self.rest[bone] + self.turn[bone].transpose() * (p - self.joint[bone])
    }

    pub fn vertex(&self, piece: &crate::Piece, i: usize) -> Vec3 {
        let p = piece.positions[i];
        match piece.weights.get(i) {
            Some(w) => w.iter().filter(|(_, v)| *v > 0.0).map(|&(b, v)| self.forward(b as usize, p) * v).sum(),
            None => self.forward(piece.bone, p),
        }
    }
}

/// How far the worst vertex of a piece goes into the body further than the skin under it does,
/// over every pose: the pose check's own judgement, for fitting a piece to a body.
pub(super) fn worst_excess(body: &Body, positions: &[Vec3], weights: &[[(u8, f32); 4]]) -> f32 {
    let mut each = vertex_excess(body, positions, weights);
    // The check counts a pose only when two vertices are in.
    each.sort_by(|a, b| b.total_cmp(a));
    each.get(1).copied().unwrap_or(0.0).max(0.0)
}

/// For each vertex, the furthest it goes into the body past the skin under it in any pose.
pub(super) fn vertex_excess(body: &Body, positions: &[Vec3], weights: &[[(u8, f32); 4]]) -> Vec<f32> {
    let rest: Vec<(f32, Vec3)> = positions.iter().map(|&v| {
        let d = body.skin(v);
        (d, v - body.wearer.normal(v) * d)
    }).collect();
    let mut worst = vec![0.0f32; positions.len()];
    for pose in poses() {
        let posed = Posed::new(body, &pose);
        for (v, &p) in positions.iter().enumerate() {
            let w = &weights[v];
            let moved: Vec3 = w.iter().filter(|(_, s)| *s > 0.0).map(|&(b, s)| posed.forward(b as usize, p) * s).sum();
            let depth = depth_in(body, &posed, moved);
            if depth <= 0.0 {
                continue;
            }
            let (d, foot) = rest[v];
            let foot: Vec3 = w.iter().filter(|(_, s)| *s > 0.0).map(|&(b, s)| posed.forward(b as usize, foot) * s).sum();
            let under = depth_in(body, &posed, foot);
            worst[v] = worst[v].max(depth - (-d * 1000.0).max(0.0).max(under));
        }
    }
    worst
}

/// The bones that move in some pose, and the part of the body each carries.
const MOVERS: [usize; 6] = [HEAD, NECK, L_UPPER_ARM, L_LOWER_ARM, R_UPPER_ARM, R_LOWER_ARM];

/// Which moving bone owns the skin at a rest point, if any of the body is there.
fn owner(body: &Body, q: Vec3) -> Option<usize> {
    let plain = body.wearer.distance(q);
    if plain > 0.0 {
        return None;
    }
    let head = body.head_distance(q);
    let trunk = body.loft(0, q);
    let left = q.x < 0.0;
    // On a cage the skin's own weights say what carries it; the head is the mannequin's.
    let (is_head, is_arm) = match body.on_arm(q) {
        Some(arm) => (head < 0.0, arm),
        None => {
            let arm = body.loft(1, q);
            (head <= arm.min(trunk), arm <= trunk + 0.012)
        }
    };
    if is_head {
        return Some(HEAD);
    }
    if is_arm {
        let (a, b) = if left { (body.joint("leftUpperArm"), body.joint("leftLowerArm")) } else { (body.joint("rightUpperArm"), body.joint("rightLowerArm")) };
        let t = (q - a).dot(b - a) / (b - a).length_squared();
        return Some(match (left, t < 1.0) {
            (true, true) => L_UPPER_ARM,
            (true, false) => L_LOWER_ARM,
            (false, true) => R_UPPER_ARM,
            (false, false) => R_LOWER_ARM,
        });
    }
    (q.y > body.joint("neck").y && trunk < 0.0 && vec3(q.x, 0.0, q.z).length() < body.neck_reach).then_some(NECK)
}

/// Whether a rest point is near enough to what `bone` carries to be worth asking.
fn near(body: &Body, bone: usize, q: Vec3) -> bool {
    let k = body.k;
    let segment = |a: Vec3, b: Vec3, r: f32| {
        let t = ((q - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
        q.distance(a + (b - a) * t) < r
    };
    let j = |n: &str| body.joint(n);
    match bone {
        HEAD => q.distance(body.skull) < 0.62 * body.head,
        NECK => q.y > j("neck").y - 0.01 && q.y < body.chin + 0.05 && vec3(q.x, 0.0, q.z).length() < body.neck_reach,
        L_UPPER_ARM => segment(j("leftUpperArm"), j("leftLowerArm"), 0.13 * k),
        L_LOWER_ARM => segment(j("leftLowerArm"), j("leftHand"), 0.14 * k),
        R_UPPER_ARM => segment(j("rightUpperArm"), j("rightLowerArm"), 0.13 * k),
        _ => segment(j("rightLowerArm"), j("rightHand"), 0.14 * k),
    }
}

/// How deep a posed point is inside the body, millimetres: the deepest over the parts that move
/// (each asked in its own rest frame) and over everything that stays.
fn depth_in(body: &Body, posed: &Posed, p: Vec3) -> f32 {
    let mut deepest = 0.0f32;
    for &bone in &MOVERS {
        let q = posed.back(bone, p);
        if near(body, bone, q) && owner(body, q) == Some(bone) {
            deepest = deepest.max(-body.skin(q));
        }
    }
    if body.wearer.distance(p) < 0.0 && owner(body, p).is_none() {
        deepest = deepest.max(-body.skin(p));
    }
    deepest * 1000.0
}

pub fn colliders(body: &Body) -> Value {
    let k = body.k;
    let j = |n: &str| body.joint(n);
    let capsule = |bone: &str, a: Vec3, b: Vec3, r: f32| json!({ "bone": bone, "shape": "capsule", "head": [a.x, a.y, a.z], "tail": [b.x, b.y, b.z], "radius": r });
    let mut list = vec![
        json!({ "bone": "head", "shape": "sphere", "centre": [body.skull.x, body.skull.y, body.skull.z], "radius": body.head * 0.44 }),
        capsule("neck", j("neck"), vec3(0.0, body.chin + 0.02, 0.0), 0.05 * k),
        capsule("chest", j("chest"), j("neck") - Vec3::Y * 0.02, 0.105 * k),
        capsule("spine", j("hips"), j("chest"), 0.1 * k),
    ];
    for side in ["left", "right"] {
        let (a, b, c) = (j(&format!("{side}UpperArm")), j(&format!("{side}LowerArm")), j(&format!("{side}Hand")));
        list.push(capsule(&format!("{side}UpperArm"), a, b, 0.045 * k));
        list.push(capsule(&format!("{side}LowerArm"), b, c, 0.035 * k));
    }
    Value::Array(list)
}

// ---- The checks --------------------------------------------------------------------------------

/// How far a strap may stand off the bare skin anywhere along its length, in metres. The hair
/// lift is not allowed for: a strap lies on the head.
pub(super) const STRAP_GAP: f32 = 0.007;

/// The widest gap between the skin and the lines of an item that should follow it, and where.
pub(super) fn path_gap(body: &Body, made: &Made) -> (f32, Vec3) {
    let mut worst = (0.0f32, Vec3::ZERO);
    for path in &made.paths {
        for &p in path {
            let g = body.skin(p);
            if g > worst.0 {
                worst = (g, p);
            }
        }
    }
    worst
}

pub(super) fn run(body: &Body, items: &[Item], made: &[Made], budget: usize, issues: &mut Vec<Issue>) -> Vec<Value> {
    let meshes: Vec<Vec<Mesh>> = made.iter().map(|m| m.pieces.iter().map(mesh_of).collect()).collect();
    let all: Vec<Vec<Sample>> = made.iter().map(samples).collect();
    let mut report: Vec<serde_json::Map<String, Value>> = items.iter().map(|_| serde_json::Map::new()).collect();
    let mut say = |i: usize, key: &str, v: Value| {
        report[i].insert(key.into(), v);
    };

    // Fit: buried and floating.
    for (i, item) in items.iter().enumerate() {
        let m = &made[i];
        let mut total = 0.0;
        let mut deep = 0.0;
        let mut deepest = (0.0f32, Vec3::ZERO, 0, 0.0f32);
        for s in &all[i] {
            if in_root(m, s.p) {
                continue;
            }
            let d = -body.skin(s.p);
            total += s.w;
            if d > 0.003 {
                deep += s.w;
            }
            let allowed = if m.soft.contains(&s.piece) { 0.02 } else { 0.012 };
            if d - allowed > deepest.3 {
                deepest = (d, s.p, s.piece, d - allowed);
            }
        }
        let share = deep / total.max(1e-9);
        say(i, "buried_share", json!((share * 1000.0).round() / 1000.0));
        say(i, "deepest_mm", json!((deepest.0 * 10000.0).round() / 10.0));
        if share > 0.12 || deepest.3 > 0.0 {
            warn(issues, "error", "buried", format!(
                "`{}` is inside the skin: {:.0}% of its surface and up to {:.0} mm deep (piece `{}`). Move it out with `offset`, make it smaller, or put it on another anchor",
                item.id, share * 100.0, deepest.0 * 1000.0, m.pieces[deepest.2].name));
        }
        let off: Vec<f32> = m.contacts.iter().map(|&c| body.skin(c) - m.lift).collect();
        let far = off.iter().filter(|&&g| g > 0.008).count();
        let worst = off.iter().copied().fold(0.0f32, f32::max);
        let (strap_gap, strap_at) = path_gap(body, m);
        if !m.paths.is_empty() {
            say(i, "strap_gap_mm", json!((strap_gap * 10000.0).round() / 10.0));
        }
        if strap_gap > STRAP_GAP {
            warn(issues, "error", "floating", format!(
                "`{}`: a strap stands {:.0} mm off the skin at its worst, near height {:.2} m (limit {:.0} mm); a strap has to lie on the head or body all the way along. Move it with `offset` or make it smaller",
                item.id, strap_gap * 1000.0, strap_at.y, STRAP_GAP * 1000.0));
        }
        say(i, "contacts", json!(off.len()));
        say(i, "contacts_off", json!(far));
        say(i, "worst_gap_mm", json!((worst * 10000.0).round() / 10.0));
        if !off.is_empty() && far as f32 / off.len() as f32 > 0.34 {
            warn(issues, "error", "floating", format!(
                "`{}` hangs off the body: {far} of {} places that should rest on the skin are further than 8 mm off, up to {:.0} mm. Move it toward the body with `offset`, or make it smaller",
                item.id, off.len(), worst * 1000.0));
        }
        // Every piece must touch the rest of the item or the body.
        for (k, piece) in m.pieces.iter().enumerate() {
            let mine: Vec<Vec3> = piece.positions.iter().copied().step_by(2).chain(all[i].iter().filter(|s| s.piece == k && s.w > 0.0).map(|s| s.p)).collect();
            let near_body = mine.iter().any(|&p| body.skin(p) - m.lift < 0.008);
            let near_item = m.pieces.iter().enumerate().filter(|(o, _)| *o != k && overlap(&meshes[i][k], &meshes[i][*o], 0.008)).any(|(o, other)| {
                let theirs = all[i].iter().filter(|s| s.piece == o).map(|s| s.p);
                let theirs: Vec<Vec3> = theirs.chain(other.positions.iter().copied()).collect();
                mine.iter().any(|&p| theirs.iter().any(|&q| p.distance(q) < 0.008))
            });
            if !near_body && !near_item {
                warn(issues, "error", "detached", format!("`{}`: piece `{}` touches neither the rest of the item nor the body; it floats free", item.id, piece.name));
            }
        }
    }

    // Two items through each other.
    for i in 0..items.len() {
        for j in i + 1..items.len() {
            let mut worst = (0.0f32, 0usize, "", "");
            for (a, ma) in meshes[i].iter().enumerate() {
                for (b, mb) in meshes[j].iter().enumerate() {
                    if !overlap(ma, mb, 0.0) {
                        continue;
                    }
                    let (depth, count) = crossing(ma, mb);
                    if count > 0 && depth > worst.0 {
                        worst = (depth, count, &made[i].pieces[a].name, &made[j].pieces[b].name);
                    }
                    if count == 0 && !ma.tris.is_empty() {
                        // One lying wholly inside the other.
                        let inner = |x: &Mesh, y: &Mesh| inside(y, x.tris[0][0]) && x.tris.iter().all(|t| inside(y, (t[0] + t[1] + t[2]) / 3.0));
                        if inner(ma, mb) || inner(mb, ma) {
                            if worst.1 == 0 {
                                worst = (0.1, 1, &made[i].pieces[a].name, &made[j].pieces[b].name);
                            }
                        }
                    }
                }
            }
            if worst.1 > 0 {
                warn(issues, "error", "clash", format!(
                    "`{}` and `{}` pass through each other (`{}` with `{}`, {} crossings, up to {:.1} mm). Move one with `offset`, or put them on different anchors",
                    items[i].id, items[j].id, worst.2, worst.3, worst.1, worst.0));
            }
        }
    }

    // The face.
    let h = body.head;
    let grid = |cx: f32, cy: f32, hx: f32, hy: f32, nx: usize, ny: usize| -> Vec<Vec3> {
        let mut v = Vec::new();
        for a in 0..nx {
            for b in 0..ny {
                let (u, w) = (a as f32 / (nx - 1) as f32 * 2.0 - 1.0, b as f32 / (ny - 1) as f32 * 2.0 - 1.0);
                v.push(body.face(cx + u * hx, cy + w * hy));
            }
        }
        v
    };
    let zones: Vec<(String, Vec<Vec3>, f32)> = vec![
        ("left eye".into(), grid(-EYE_X * h, body.chin + EYE_Y * h, EYE_HALF[0] * h, EYE_HALF[1] * h, 11, 7), 0.06),
        ("right eye".into(), grid(EYE_X * h, body.chin + EYE_Y * h, EYE_HALF[0] * h, EYE_HALF[1] * h, 11, 7), 0.06),
        ("mouth".into(), grid(0.0, body.chin + MOUTH_Y * h, 0.09 * h, 0.022 * h, 9, 3), 0.2),
        ("nose".into(), grid(0.0, body.chin + NOSE_Y * h, 0.03 * h, 0.03 * h, 3, 3), 0.3),
    ];
    let mut covered = vec![[[0.0f32; 3]; 4]; items.len()];
    for (z, (_, points, _)) in zones.iter().enumerate() {
        for (v, yaw) in [0.0f32, 20.0, -20.0].into_iter().enumerate() {
            let (s, c) = yaw.to_radians().sin_cos();
            let dir = vec3(s, 0.0, -c);
            for &p in points {
                for (i, ms) in meshes.iter().enumerate() {
                    let hit = ms.iter().any(|m| {
                        let o = p + dir * 0.0005;
                        m.tris.iter().any(|t| ray_hit(o, dir, t).is_some())
                    });
                    if hit {
                        covered[i][z][v] += 1.0 / points.len() as f32;
                    }
                }
            }
        }
    }
    for (i, item) in items.iter().enumerate() {
        let mut shown = serde_json::Map::new();
        for (z, (name, _, limit)) in zones.iter().enumerate() {
            let worst = covered[i][z].iter().copied().fold(0.0f32, f32::max);
            if worst > 0.0 {
                shown.insert(name.clone(), json!((worst * 100.0).round() / 100.0));
            }
            let own = item.kind == "eyepatch" && ((item.side > 0.0 && name == "right eye") || (item.side < 0.0 && name == "left eye"));
            if own {
                if covered[i][z][0] < 0.85 {
                    warn(issues, "error", "patch_off", format!(
                        "`{}` covers only {:.0}% of the {name}; make it larger, or move it onto the eye with `offset`", item.id, covered[i][z][0] * 100.0));
                }
            } else if !item.allow_cover && (0..3).any(|v| covered[i][z][v] > if v == 0 { *limit } else { *limit * 2.5 }) {
                // Seen straight on a frame must not touch the eye; from 20 degrees aside a rim
                // crossing the far corner a little is how glasses look.
                let v = (0..3).find(|&v| covered[i][z][v] > if v == 0 { *limit } else { *limit * 2.5 }).unwrap_or(0);
                let (worst, view) = (covered[i][z][v], [0.0, 20.0, -20.0][v]);
                warn(issues, "error", "covers_face", format!(
                    "`{}` hides {:.0}% of the {name} seen from {view:.0} degrees aside. Move it away from the face with `offset`, make it smaller, or set `allow_cover = true` if it should",
                    item.id, worst * 100.0));
            }
        }
        say(i, "face_covered", Value::Object(shown));
    }

    // Moving. Each vertex is judged by how far into the body it goes in the pose, less how far
    // the skin it rides goes in as well (a shoulder folds into the chest by itself).
    let rest: Vec<Vec<Vec<(f32, Vec3)>>> = made
        .iter()
        .map(|m| m.pieces.iter().map(|p| p.positions.iter().map(|&v| {
            let d = body.skin(v);
            (d, v - body.wearer.normal(v) * d)
        }).collect()).collect())
        .collect();
    let dangling: Vec<Vec<bool>> = made.iter().map(|m| (0..m.pieces.len()).map(|k| m.chains.iter().any(|c| c.piece == k)).collect()).collect();
    let rigid_bone = |m: &Made| {
        let first = m.pieces.first().map(|p| p.bone);
        (m.pieces.iter().all(|p| p.weights.is_empty() && Some(p.bone) == first)).then_some(first).flatten()
    };
    let mut worst_pose: Vec<(f32, &'static str, usize)> = vec![(0.0, "", 0); items.len()];
    let mut worst_dangle: Vec<(f32, &'static str, usize)> = vec![(0.0, "", 0); items.len()];
    for pose in poses() {
        let posed = Posed::new(body, &pose);
        let moved: Vec<Vec<Vec<Vec3>>> = made.iter().map(|m| m.pieces.iter().map(|p| (0..p.positions.len()).map(|v| posed.vertex(p, v)).collect()).collect()).collect();
        for (i, m) in made.iter().enumerate() {
            for (k, piece) in m.pieces.iter().enumerate() {
                let tolerance = if m.soft.contains(&k) { 20.0 } else { 10.0 };
                let (mut worst, mut count) = (0.0f32, 0);
                for v in 0..piece.positions.len() {
                    if in_root(m, piece.positions[v]) {
                        continue;
                    }
                    let depth = depth_in(body, &posed, moved[i][k][v]);
                    if depth <= tolerance {
                        continue;
                    }
                    let (d, foot) = rest[i][k][v];
                    let foot = match piece.weights.get(v) {
                        Some(w) => w.iter().filter(|(_, s)| *s > 0.0).map(|&(b, s)| posed.forward(b as usize, foot) * s).sum(),
                        None => posed.forward(piece.bone, foot),
                    };
                    // Where the skin under it is pressed in by the pose (a shoulder folds into the
                    // chest by itself) what stands on it goes in as far, and no further.
                    let under = depth_in(body, &posed, foot);
                    let excess = depth - (-d * 1000.0).max(0.0).max(under);
                    if excess > tolerance {
                        worst = worst.max(excess);
                        count += 1;
                    }
                }
                let slot = if dangling[i][k] { &mut worst_dangle[i] } else { &mut worst_pose[i] };
                if count >= 2 && worst > slot.0 {
                    *slot = (worst, pose.name, k);
                }
            }
        }
        // Items through each other in this pose.
        let posed_meshes: Vec<Vec<Mesh>> = made.iter().enumerate().map(|(i, m)| m.pieces.iter().enumerate().map(|(k, p)| {
            let tris: Vec<[Vec3; 3]> = p.indices.chunks(3).map(|t| [t[0], t[1], t[2]].map(|v| moved[i][k][v as usize])).collect();
            let (low, high) = moved[i][k].iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &v| (l.min(v), h.max(v)));
            Mesh { tris, low, high }
        }).collect()).collect();
        for i in 0..items.len() {
            for j in i + 1..items.len() {
                if rigid_bone(&made[i]).is_some() && rigid_bone(&made[i]) == rigid_bone(&made[j]) {
                    continue; // riding one bone they move as one, and were judged at rest
                }
                let prefix = format!("`{}` and `{}`", items[i].id, items[j].id);
                if issues.iter().any(|x| x.code == "pose_clash" && x.message.starts_with(&prefix)) {
                    continue;
                }
                let mut worst = (0.0f32, 0usize);
                for (a, ma) in posed_meshes[i].iter().enumerate() {
                    for (b, mb) in posed_meshes[j].iter().enumerate() {
                        if overlap(ma, mb, 0.0) && crossing(&meshes[i][a], &meshes[j][b]).1 == 0 {
                            let (depth, count) = crossing(ma, mb);
                            if count > 0 && depth > worst.0 {
                                worst = (depth, count);
                            }
                        }
                    }
                }
                if worst.1 > 0 && worst.0 > 3.0 {
                    warn(issues, "warning", "pose_clash", format!(
                        "{prefix} pass through each other with the {} (up to {:.0} mm). Move one so they stay apart, or accept it if a spring collider handles it",
                        pose.name, worst.0));
                }
            }
        }
    }
    for (i, item) in items.iter().enumerate() {
        let p = worst_pose[i];
        say(i, "pose_worst", json!({ "pose": p.1, "excess_mm": (p.0 * 10.0).round() / 10.0 }));
        if p.0 > 0.0 {
            warn(issues, "error", "pose_clip", format!(
                "with the {}, `{}` (piece `{}`) goes {:.0} mm into the body further than the skin under it does. Keep it further from where that part moves, make it smaller, or put it on a bone that goes with it",
                p.1, item.id, made[i].pieces[p.2].name, p.0));
        }
        let d = worst_dangle[i];
        if d.0 > 0.0 {
            warn(issues, "warning", "dangle_clip", format!(
                "with the {}, the hanging `{}` (piece `{}`) goes {:.0} mm into the body; its spring bone needs the body colliders in part.json to push it out",
                d.1, item.id, made[i].pieces[d.2].name, d.0));
        }
    }

    // Size at game size.
    for (i, item) in items.iter().enumerate() {
        let (best, view) = best_view(body, &meshes[i]);
        say(i, "game_px", json!({ "best": (best * 10.0).round() / 10.0, "yaw": view }));
        if best < 6.0 {
            let level = if best < 2.5 { "error" } else { "warning" };
            warn(issues, level, "too_small", format!(
                "`{}` shows only {best:.1} px at its best (from {view:.0} degrees) when the character is 140 px tall; make it larger with `size`, or give it a stronger colour or an accent",
                item.id));
        }
    }

    let triangles: usize = made.iter().map(|m| m.pieces.iter().map(|p| p.indices.len() / 3).sum::<usize>()).sum();
    for (i, item) in items.iter().enumerate() {
        say(i, "triangles", json!(made[i].pieces.iter().map(|p| p.indices.len() / 3).sum::<usize>()));
        say(i, "id", json!(item.id));
    }
    if triangles > budget {
        let mut heavy: Vec<(usize, &str)> = made.iter().zip(items).map(|(m, it)| (m.pieces.iter().map(|p| p.indices.len() / 3).sum::<usize>(), it.id.as_str())).collect();
        heavy.sort_by(|a, b| b.0.cmp(&a.0));
        warn(issues, "error", "over_budget", format!(
            "{triangles} triangles against a budget of {budget}; the heaviest is `{}` with {}. Drop an item or raise `budget` if the game allows it", heavy[0].1, heavy[0].0));
    }
    report.into_iter().map(Value::Object).collect()
}

/// The most pixels an item covers in any of eight views of a 140 px tall character, counting
/// only what the body does not hide.
fn best_view(body: &Body, meshes: &[Mesh]) -> (f32, f32) {
    let pixel = body.wearer.height() / 140.0;
    let sub = pixel / 4.0;
    let mut best = (0.0f32, 0.0f32);
    for yaw in [0.0f32, 45.0, 90.0, 135.0, 180.0, -45.0, -90.0, -135.0] {
        let (s, c) = yaw.to_radians().sin_cos();
        let (right, toward) = (vec3(c, 0.0, s), vec3(s, 0.0, -c));
        let mut cells: HashMap<(i32, i32), (f32, Vec3)> = HashMap::new();
        for m in meshes {
            for t in &m.tris {
                let q = t.map(|p| (p.dot(right) / sub, p.y / sub));
                let (x0, x1) = (q.iter().map(|v| v.0).fold(f32::MAX, f32::min).floor() as i32, q.iter().map(|v| v.0).fold(f32::MIN, f32::max).ceil() as i32);
                let (y0, y1) = (q.iter().map(|v| v.1).fold(f32::MAX, f32::min).floor() as i32, q.iter().map(|v| v.1).fold(f32::MIN, f32::max).ceil() as i32);
                let det = (q[1].0 - q[0].0) * (q[2].1 - q[0].1) - (q[2].0 - q[0].0) * (q[1].1 - q[0].1);
                if det.abs() < 1e-9 {
                    continue;
                }
                for x in x0..x1 {
                    for y in y0..y1 {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let a = ((q[1].0 - px) * (q[2].1 - py) - (q[2].0 - px) * (q[1].1 - py)) / det;
                        let b = ((q[2].0 - px) * (q[0].1 - py) - (q[0].0 - px) * (q[2].1 - py)) / det;
                        let g = 1.0 - a - b;
                        if a < 0.0 || b < 0.0 || g < 0.0 {
                            continue;
                        }
                        let p = t[0] * a + t[1] * b + t[2] * g;
                        let depth = p.dot(toward);
                        let e = cells.entry((x, y)).or_insert((f32::MIN, p));
                        if depth > e.0 {
                            *e = (depth, p);
                        }
                    }
                }
            }
        }
        let visible = cells.values().filter(|(_, p)| !hidden(body, *p, toward)).count();
        let px = visible as f32 / 16.0;
        if px > best.0 {
            best = (px, yaw);
        }
    }
    best
}

/// Whether the body stands between a point and a camera along `toward`.
fn hidden(body: &Body, p: Vec3, toward: Vec3) -> bool {
    let mut t = 0.004;
    for _ in 0..80 {
        let q = p + toward * t;
        let d = body.wearer.distance(q);
        if d < -0.003 {
            return true;
        }
        t += d.max(0.006) * 0.8;
        if t > 0.9 {
            return false;
        }
    }
    false
}

#[cfg(test)]
pub fn segment_through_for_test(a: Vec3, b: Vec3, t: &[Vec3; 3]) -> Option<(f32, f32)> {
    segment_through(a, b, t)
}

#[cfg(test)]
pub fn ray_hit_for_test(o: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    ray_hit(o, d, t)
}

/// Which vertices of an item go into the body in a named pose, for looking at.
#[cfg(test)]
pub fn debug_pose(body: &Body, made: &Made, name: &str) {
    for pose in poses().iter().filter(|p| p.name == name) {
        let posed = Posed::new(body, pose);
        for piece in &made.pieces {
            for v in 0..piece.positions.len() {
                let place = posed.vertex(piece, v);
                let depth = depth_in(body, &posed, place);
                let d = body.skin(piece.positions[v]);
                let foot = piece.positions[v] - body.wearer.normal(piece.positions[v]) * d;
                let under = depth_in(body, &posed, posed.forward(piece.bone, foot));
                if depth - (-d * 1000.0).max(0.0).max(under) > 10.0 {
                    println!("{} v{v} rest {:?} stands {:.1} mm, posed depth {depth:.1}, foot depth {under:.1}", piece.name, piece.positions[v], d * 1000.0);
                }
            }
        }
    }
}
