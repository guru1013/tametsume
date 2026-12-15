//! The checks. They pose the figure themselves: the skin and the cloth are each skinned with
//! their own weights, and every test is a ray against the cloth the skin would have to cross.

use super::form::{Form, Weights};
use super::garments::{Outfit, Role, Sheet};
use crate::{BONES, Issue, Wearer};
use glam::{Mat4, Quat, Vec3, vec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub const MAX_TRIANGLES: usize = 14_000;
pub const MAX_TOTAL_TRIANGLES: usize = 40_000;

/// A pile of triangles with a grid to find them by.
pub struct Tris {
    tri: Vec<[Vec3; 3]>,
    normal: Vec<Vec3>,
    owner: Vec<u32>,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

const CELL: f32 = 0.04;

fn cell(p: Vec3) -> [i32; 3] {
    [(p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32, (p.z / CELL).floor() as i32]
}

/// Where along a ray a triangle is, if it is.
fn hit(from: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let h = d.cross(e2);
    let a = e1.dot(h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = from - t[0];
    let u = f * s.dot(h);
    if !(-1e-4..=1.0001).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * d.dot(q);
    if v < -1e-4 || u + v > 1.0002 {
        return None;
    }
    Some(f * e2.dot(q))
}

impl Tris {
    /// `facing` says which way the front of each triangle is, roughly.
    pub fn new(items: impl Iterator<Item = ([Vec3; 3], Vec3, u32)>) -> Tris {
        let mut out = Tris { tri: Vec::new(), normal: Vec::new(), owner: Vec::new(), cells: HashMap::new() };
        for (t, facing, owner) in items {
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            if n.length_squared() < 1e-14 {
                continue;
            }
            let n = n.normalize();
            let n = if n.dot(facing) < 0.0 { -n } else { n };
            let id = out.tri.len() as u32;
            let low = cell(t[0].min(t[1]).min(t[2]));
            let high = cell(t[0].max(t[1]).max(t[2]));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        out.cells.entry([x, y, z]).or_default().push(id);
                    }
                }
            }
            out.tri.push([t[0], t[1], t[2]]);
            out.normal.push(n);
            out.owner.push(owner);
        }
        out
    }

    /// Every hit on the segment `from + d t`, `t` in `[t0, t1]`: `(t, owner, facing)`.
    pub fn along(&self, from: Vec3, d: Vec3, t0: f32, t1: f32, mut each: impl FnMut(f32, u32, f32)) {
        let (a, b) = (from + d * t0, from + d * t1);
        let (low, high) = (cell(a.min(b)), cell(a.max(b)));
        let mut seen: Vec<u32> = Vec::new();
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    let Some(list) = self.cells.get(&[x, y, z]) else { continue };
                    for &id in list {
                        if seen.contains(&id) {
                            continue;
                        }
                        seen.push(id);
                        if let Some(t) = hit(from, d, &self.tri[id as usize]) {
                            if t >= t0 && t <= t1 {
                                each(t, self.owner[id as usize], self.normal[id as usize].dot(d));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// What lies over and under a bit of skin or cloth.
#[derive(Default, Clone, Copy)]
pub struct Probe {
    /// The nearest cloth facing the same way at or above it: how far, whose.
    pub above: Option<(f32, u32)>,
    /// The nearest cloth below it facing the same way: how deep, whose.
    pub below: Option<(f32, u32)>,
}

pub fn probe(cloth: &Tris, p: Vec3, n: Vec3, depth: f32, reach: f32) -> Probe {
    let mut out = Probe::default();
    cloth.along(p, n, -depth, reach, |t, owner, facing| {
        if facing < 0.25 {
            return;
        }
        if t >= -0.0012 {
            if out.above.is_none_or(|a| t < a.0) {
                out.above = Some((t, owner));
            }
        } else if out.below.is_none_or(|b| -t < b.0) {
            out.below = Some((-t, owner));
        }
    });
    out
}

// ---- Posing ---------------------------------------------------------------------------------------

pub struct Pose {
    pub name: &'static str,
    /// Bone name, axis and degrees, turned about the bone's joint.
    pub turns: Vec<(&'static str, char, f32)>,
}

pub fn poses() -> Vec<Pose> {
    let both = |bone: &'static str, axis: char, d: f32| [(bone, axis, d)];
    let _ = both;
    vec![
        Pose { name: "raise_arm", turns: vec![("leftUpperArm", 'z', -105.0), ("rightUpperArm", 'z', 105.0)] },
        Pose { name: "arms_forward", turns: vec![("leftUpperArm", 'x', 80.0), ("rightUpperArm", 'x', 80.0), ("leftLowerArm", 'x', 75.0), ("rightLowerArm", 'x', 75.0)] },
        Pose { name: "lift_knee", turns: vec![("leftUpperLeg", 'x', 88.0), ("leftLowerLeg", 'x', -100.0), ("leftFoot", 'x', 15.0)] },
        Pose {
            name: "crouch",
            turns: vec![
                ("leftUpperLeg", 'x', 95.0), ("rightUpperLeg", 'x', 95.0), ("leftLowerLeg", 'x', -125.0), ("rightLowerLeg", 'x', -125.0),
                ("leftFoot", 'x', 30.0), ("rightFoot", 'x', 30.0), ("spine", 'x', -25.0), ("chest", 'x', -10.0),
            ],
        },
        Pose {
            name: "walk",
            turns: vec![
                ("leftUpperLeg", 'x', 33.0), ("rightUpperLeg", 'x', -24.0), ("rightLowerLeg", 'x', -22.0), ("leftLowerLeg", 'x', -6.0),
                ("leftUpperArm", 'x', -22.0), ("rightUpperArm", 'x', 22.0), ("rightFoot", 'x', 10.0),
            ],
        },
        Pose { name: "wide_step", turns: vec![("leftUpperLeg", 'z', -32.0), ("rightUpperLeg", 'z', 32.0), ("leftUpperArm", 'z', -25.0), ("rightUpperArm", 'z', 25.0)] },
    ]
}

pub struct Rig {
    rest: Vec<Vec3>,
}

impl Rig {
    pub fn new(wearer: &Wearer) -> Result<Rig, String> {
        let rest = BONES.iter().map(|b| wearer.joint(b.0).ok_or_else(|| format!("no joint `{}`", b.0))).collect::<Result<_, _>>()?;
        Ok(Rig { rest })
    }

    /// The matrix each bone moves rest points by.
    pub fn matrices(&self, pose: &Pose) -> Vec<Mat4> {
        let mut all: Vec<Mat4> = Vec::with_capacity(BONES.len());
        for (i, &(name, parent)) in BONES.iter().enumerate() {
            let mut local = Mat4::IDENTITY;
            for &(bone, axis, degrees) in &pose.turns {
                if bone == name {
                    let r = degrees.to_radians();
                    let q = match axis {
                        'x' => Quat::from_rotation_x(r),
                        'y' => Quat::from_rotation_y(r),
                        _ => Quat::from_rotation_z(r),
                    };
                    let j = self.rest[i];
                    local = Mat4::from_translation(j) * Mat4::from_quat(q) * Mat4::from_translation(-j);
                }
            }
            let up = BONES.iter().position(|b| b.0 == parent).map_or(Mat4::IDENTITY, |k| all[k]);
            all.push(up * local);
        }
        all
    }
}

pub fn skin(m: &[Mat4], w: &Weights, p: Vec3, n: Vec3) -> (Vec3, Vec3) {
    let (mut q, mut r) = (Vec3::ZERO, Vec3::ZERO);
    for &(b, k) in w {
        if k > 0.0 {
            q += m[b as usize].transform_point3(p) * k;
            r += m[b as usize].transform_vector3(n) * k;
        }
    }
    (q, r.normalize_or(n))
}

// ---- The skin to be tested --------------------------------------------------------------------

pub struct Sample {
    pub p: Vec3,
    pub n: Vec3,
    pub w: Weights,
    pub area: Option<(&'static str, f32)>,
}

pub struct Body {
    pub samples: Vec<Sample>,
    /// For each face of the mesh: is it on an arm?
    face_arm: Vec<bool>,
    /// Every distinct corner of the body mesh, with weights, and the triangles on them.
    corners: Vec<(Vec3, Vec3, Weights)>,
    faces: Vec<[u32; 3]>,
}

impl Body {
    pub fn new(wearer: &Wearer, form: &Form) -> Body {
        // The skin as drawn: the cage's when the wearer has one.
        let faces = if wearer.cage.is_some() { wearer.faces() } else { wearer.body.mesh(0.009).0 };
        let mut found: HashMap<[i64; 3], u32> = HashMap::new();
        let mut corners: Vec<(Vec3, Vec3, Weights)> = Vec::new();
        let mut out = Vec::new();
        for (positions, normals) in faces {
            let mut ids = [0u32; 3];
            for k in 0..3 {
                let p = positions[k];
                let key = [p.x, p.y, p.z].map(|v| (v * 2e4).round() as i64);
                ids[k] = *found.entry(key).or_insert_with(|| {
                    corners.push((p, normals[k], form.skin_weights(p)));
                    corners.len() as u32 - 1
                });
            }
            out.push(ids);
        }
        let mut cells: HashMap<[i32; 3], ()> = HashMap::new();
        let mut samples = Vec::new();
        for &(p, n, w) in &corners {
            let c = [(p.x / 0.0075).floor() as i32, (p.y / 0.0075).floor() as i32, (p.z / 0.0075).floor() as i32];
            if cells.insert(c, ()).is_some() {
                continue;
            }
            // Skin under another piece of the body (the end of a cage's forearm inside its hand,
            // which is open at the cuff): no one sees it, no cloth covers it.
            if wearer.cage.is_some() && wearer.distance(p) < -0.0015 {
                continue;
            }
            samples.push(Sample { p, n, w, area: form.area(p) });
        }
        let face_arm = out.iter().map(|f| {
            let c = (corners[f[0] as usize].0 + corners[f[1] as usize].0 + corners[f[2] as usize].0) / 3.0;
            form.arm(c) < form.body(c)
        }).collect();
        Body { samples, face_arm, corners, faces: out }
    }

    /// Edges of the bare body that a pose pulls to over twice their length: the rig's own limit.
    fn stretched(&self, m: &[Mat4]) -> usize {
        let moved: Vec<Vec3> = self.corners.iter().map(|c| skin(m, &c.2, c.0, c.1).0).collect();
        let mut count = 0;
        for f in &self.faces {
            for k in 0..3 {
                let (a, b) = (f[k] as usize, f[(k + 1) % 3] as usize);
                let (before, after) = (self.corners[a].0.distance(self.corners[b].0), moved[a].distance(moved[b]));
                if before > 0.001 && after > before * 3.0 && after - before > 0.05 {
                    count += 1;
                }
            }
        }
        count
    }

    #[cfg(test)]
    pub(super) fn posed_tris(&self, m: &[Mat4]) -> Tris {
        self.posed(m)
    }

    fn posed(&self, m: &[Mat4]) -> Tris {
        let moved: Vec<(Vec3, Vec3)> = self.corners.iter().map(|c| skin(m, &c.2, c.0, c.1)).collect();
        Tris::new(self.faces.iter().zip(&self.face_arm).map(|(f, &arm)| ([moved[f[0] as usize].0, moved[f[1] as usize].0, moved[f[2] as usize].0], moved[f[0] as usize].1 + moved[f[1] as usize].1 + moved[f[2] as usize].1, arm as u32)))
    }
}

/// Cloth, moved by `m`, as triangles: the pieces that stand for the garment (not drawn creases).
pub(super) fn cloth_tris(outfit: &Outfit, m: Option<&[Mat4]>, keep: impl Fn(&Sheet) -> bool) -> Tris {
    let mut items = Vec::new();
    for s in outfit.sheets.iter().filter(|s| s.role != Role::Fold && keep(s)) {
        let moved: Vec<(Vec3, Vec3)> = match m {
            Some(m) => s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.weights).map(|((&p, &n), w)| skin(m, w, p, n)).collect(),
            None => s.mesh.positions.iter().copied().zip(s.mesh.normals.iter().copied()).collect(),
        };
        for t in s.mesh.indices.chunks(3) {
            let corner = |k: usize| moved[t[k] as usize];
            items.push(([corner(0).0, corner(1).0, corner(2).0], corner(0).1 + corner(1).1 + corner(2).1, s.garment as u32 | (s.drape as u32) << 16));
        }
    }
    Tris::new(items.into_iter())
}

fn label(outfit: &Outfit, g: u32) -> String {
    let g = g & 0xffff;
    format!("garment {} ({})", g + 1, outfit.garments[g as usize].kind.name())
}

pub struct Verdict {
    pub issues: Vec<Issue>,
    pub metrics: Value,
    pub covers: Vec<Value>,
}

/// Every code this harness can report; the guide lists each.
pub const CODES: [&str; 22] = [
    "skin_through", "bare_skin", "skin_posed", "fold_pinch", "layers_cross", "layers_cross_posed", "open_seam", "tears", "hem_in_legs",
    "arm_in_cloth", "hidden", "covered_up", "too_many_triangles", "cloth_unstable", "cloth_frozen", "body_hidden", "layer_poke", "flare_lost", "peplum", "layer_order_motion", "hem_front_narrow", "hem_ragged",
];

fn issue(level: &'static str, code: &'static str, message: String) -> Issue {
    assert!(CODES.contains(&code), "unlisted code {code}");
    Issue { level, code, message }
}

/// Skin that comes through the cloth: bare skin samples whose cloth lies below them.
fn pokes(outfit: &Outfit, body: &Body, covered: &[bool], m: Option<&[Mat4]>, creased: Option<&Tris>) -> (BTreeMap<u32, (usize, f32)>, Vec<Option<(usize, f32)>>) {
    let cloth = cloth_tris(outfit, m, |_| true);
    let mut per: BTreeMap<u32, (usize, f32)> = BTreeMap::new();
    let mut at = vec![None; body.samples.len()];
    for (i, s) in body.samples.iter().enumerate() {
        if s.area.is_none() || !covered[i] {
            continue;
        }
        let (p, n) = match m {
            Some(m) => skin(m, &s.w, s.p, s.n),
            None => (s.p, s.n),
        };
        // In a crease the skin is inside the other limb, whatever the cloth does.
        if let Some(b) = creased {
            let mut inside = false;
            b.along(p, n, 0.003, 0.03, |_, _, facing| inside |= facing < -0.2);
            if inside {
                continue;
            }
        }
        let r = probe(&cloth, p, n, 0.03, 0.15);
        if r.above.is_none() {
            if let Some((depth, owner)) = r.below {
                // At rest, cloth found past the far side of a thin part (through a hand to the
                // jacket it hangs beside) is not under this skin: the probe left the body first.
                let hit = p - n * depth;
                if m.is_none() && outfit.form.body(hit).min(outfit.form.arm(hit)) > 0.002 {
                    continue;
                }
                // A hanging hem that an arm rests in is `arm_in_cloth`, not skin through cloth.
                if owner >> 16 != 0 && s.area.is_some_and(|a| a.0.contains("Arm") || a.0.contains("Hand")) {
                    continue;
                }
                // Posed, skin in the fold of a hip or knee is counted apart (bit 8).
                let fold = if m.is_some() && outfit.form.in_fold(s.p) { 0x100 } else { 0 };
                let owner = owner & 0xff;
                let e = per.entry(owner | fold).or_insert((0, 0.0));
                e.0 += 1;
                e.1 = e.1.max(depth);
                at[i] = Some((owner as usize, depth));
            }
        }
    }
    (per, at)
}

/// Skin covered at rest that a pose leaves with no cloth over it or under it: a gap opened
/// between garments or between the pieces of one (a sleeve pulled off the shoulder). Each with
/// the garment that covered it at rest.
#[cfg(test)]
pub(super) fn opened(outfit: &Outfit, body: &Body, m: &[Mat4], creased: &Tris) -> Vec<(usize, u32)> {
    let rest = cloth_tris(outfit, None, |_| true);
    let cloth = cloth_tris(outfit, Some(m), |_| true);
    let mut out = Vec::new();
    for (i, s) in body.samples.iter().enumerate() {
        if s.area.is_none() {
            continue;
        }
        let Some((_, owner)) = probe(&rest, s.p, s.n, 0.03, 0.15).above else { continue };
        // A hanging hem lifts off the legs by design; it is judged walking.
        if owner >> 16 != 0 {
            continue;
        }
        let (p, n) = skin(m, &s.w, s.p, s.n);
        let mut inside = false;
        creased.along(p, n, 0.003, 0.03, |_, _, facing| inside |= facing < -0.2);
        if inside {
            continue;
        }
        let r = probe(&cloth, p, n, 0.03, 0.15);
        if r.above.is_none() && r.below.is_none() {
            out.push((i, owner & 0xff));
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    Plain,
    /// Where a bent joint folds the body onto itself.
    Fold,
}

/// Cloth that lies inside the skin it is fitted to: per garment, places, deepest, first area.
fn cloth_in_skin(outfit: &Outfit, body: &Body, m: Option<&[Mat4]>, kind: Option<Fault>) -> BTreeMap<u32, (usize, f32, &'static str, Vec3)> {
    let form = &outfit.form;
    let wherever = |p: Vec3, arm: bool| {
        let q = form.skin_point(p, arm);
        let f = |v: Vec3| if arm { form.arm(v) } else { form.body(v) };
        let h = 0.002;
        let g = vec3(f(q + Vec3::X * h) - f(q - Vec3::X * h), f(q + Vec3::Y * h) - f(q - Vec3::Y * h), f(q + Vec3::Z * h) - f(q - Vec3::Z * h));
        (q, g.normalize_or(Vec3::Y), form.skin_weights(q))
    };
    let skin_tris = m.map(|m| body.posed(m));
    let mut out: BTreeMap<u32, (usize, f32, &'static str, Vec3)> = BTreeMap::new();
    for s in outfit.sheets.iter().filter(|s| s.role != Role::Fold && !s.drape) {
        let moved: Vec<(Vec3, Vec3)> = match m {
            Some(m) => s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.weights).map(|((&p, &n), w)| skin(m, w, p, n)).collect(),
            None => s.mesh.positions.iter().copied().zip(s.mesh.normals.iter().copied()).collect(),
        };
        let mut points: Vec<(usize, Vec3, Vec3, Vec3)> = (0..moved.len()).map(|i| (i, moved[i].0, moved[i].1, s.mesh.positions[i])).collect();
        // At rest the cloth is built on the field, so its corners say it all; a triangle's
        // middle only matters when it has been moved by the skinning.
        for t in s.mesh.indices.chunks(3).filter(|_| m.is_some()) {
            let c = (moved[t[0] as usize].0 + moved[t[1] as usize].0 + moved[t[2] as usize].0) / 3.0;
            let n = (moved[t[0] as usize].1 + moved[t[1] as usize].1 + moved[t[2] as usize].1).normalize_or(Vec3::Y);
            let rest = (s.mesh.positions[t[0] as usize] + s.mesh.positions[t[1] as usize] + s.mesh.positions[t[2] as usize]) / 3.0;
            points.push((t[0] as usize, c, n, rest));
        }
        for (_, q, n, at) in points {
            // Cloth that starts inside another part of the body (a sleeve's cap in the chest)
            // is not seen, and is not skin through cloth.
            if (s.arm && form.body(at) < 0.003) || (!s.arm && form.arm(at) < 0.003) {
                continue;
            }
            let here = if !s.arm && form.in_fold(at) { Fault::Fold } else { Fault::Plain };
            if kind.is_some_and(|k| k != here) {
                continue;
            }
            // Where the skin beneath is itself pressed into another part of the body (the calf
            // against the thigh), the cloth goes in with it.
            if let Some(tris) = &skin_tris {
                let (q0, n0, w0) = wherever(at, s.arm);
                let (sq, sn) = skin(m.unwrap(), &w0, q0, n0);
                let mut buried = false;
                tris.along(sq, sn, 0.004, 0.03, |_, _, facing| buried |= facing > 0.25 || facing < -0.2);
                if buried {
                    continue;
                }
            }
            let depth = match &skin_tris {
                None => {
                    let d = if s.arm { form.arm(q) } else { form.body(q) };
                    // The rest skin is exactly the field; a mesh of it is not.
                    if d < -0.0012 { Some(-d) } else { None }
                }
                Some(tris) => {
                    let (mut found, mut meets): (Option<f32>, Vec<f32>) = (None, Vec::new());
                    tris.along(q, n, 0.0, 0.03, |t, owner, facing| {
                        if (owner == 1) == s.arm && facing > 0.25 && t > 0.0025 && found.is_none_or(|f| t < f) {
                            found = Some(t);
                        }
                        if facing < -0.2 {
                            meets.push(t);
                        }
                    });
                    // Where the body folds on itself the cloth is squeezed with it; that is a
                    // crease, not a fault.
                    found.filter(|&f| !meets.iter().any(|&t| t > f))
                }
            };
            if let Some(d) = depth {
                let e = out.entry(s.garment as u32).or_insert((0, 0.0, form.area(at).map_or("?", |a| a.0), at));
                e.0 += 1;
                e.1 = e.1.max(d);
            }
        }
    }
    out
}

pub fn judge(outfit: &Outfit, wearer: &Wearer) -> Result<Verdict, String> {
    judge_poses(outfit, wearer, None)
}

/// `judge`, trying only the named poses (none, for the rest checks alone) when `only` is given.
pub fn judge_poses(outfit: &Outfit, wearer: &Wearer, only: Option<&[&str]>) -> Result<Verdict, String> {
    let form = &outfit.form;
    let body = Body::new(wearer, form);
    let rig = Rig::new(wearer)?;
    let mut issues: Vec<Issue> = Vec::new();
    let mut metrics = serde_json::Map::new();

    // Triangles.
    let mut per_garment = vec![0usize; outfit.garments.len()];
    for s in &outfit.sheets {
        per_garment[s.garment] += s.mesh.indices.len() / 3;
    }
    let total: usize = per_garment.iter().sum();
    for (g, &n) in per_garment.iter().enumerate() {
        if n > MAX_TRIANGLES {
            issues.push(issue("error", "too_many_triangles", format!("{} has {n} triangles, over {MAX_TRIANGLES}; lower `detail` or leave out folds", label(outfit, g as u32))));
        }
    }
    if total > MAX_TOTAL_TRIANGLES {
        issues.push(issue("error", "too_many_triangles", format!("the outfit has {total} triangles, over {MAX_TOTAL_TRIANGLES}; lower `detail` or drop a garment")));
    }
    metrics.insert("triangles_per_garment".into(), json!(per_garment));

    // At rest: which skin is covered, and which comes through.
    let all = cloth_tris(outfit, None, |_| true);
    let covered: Vec<bool> = body
        .samples
        .iter()
        .map(|s| s.area.is_some() && probe(&all, s.p, s.n, 0.03, 0.15).above.is_some())
        .collect();
    // Skin inside a covering's own volume that has no cloth over it: a hole in what should be covered.
    let mut bare: BTreeMap<usize, (usize, &'static str, Vec3)> = BTreeMap::new();
    for (i, s) in body.samples.iter().enumerate() {
        let Some((area, _)) = s.area else { continue };
        if covered[i] {
            continue;
        }
        let limb = area.contains("Arm") || area.contains("Hand");
        // Skin that faces back into the body (a finger's side toward the next, the end of the
        // forearm inside the wrist, a thigh toward the other in the crotch) is never seen,
        // whatever covers it. The first few millimetres are its own skin's curve.
        let into = |q: Vec3| if limb { outfit.form.arm(q) } else { outfit.form.body(q) };
        if (2..=10).any(|k| into(s.p + s.n * 0.003 * k as f32) < -0.001) {
            continue;
        }
        // In a crease (between two fingers, the crotch, the armpit) cloth bridges over the skin
        // at a slant: cloth the ray leaves through at any outward angle covers it.
        {
            let mut bridged = false;
            all.along(s.p, s.n, 0.0, 0.03, |t, _, facing| bridged |= t >= -0.0012 && facing > 0.0);
            if bridged {
                continue;
            }
        }
        if let Some(l) = outfit.layers.iter().find(|l| !l.hangs && l.arm == limb && (l.field)(s.p) < -0.0008 && (l.cover)(s.p) > 0.004) {
            bare.entry(l.garment).or_insert((0, area, s.p)).0 += 1;
        }
    }
    for (&g, &(n, area, at)) in &bare {
        if n > 12 {
            issues.push(issue("error", "bare_skin", format!("skin shows in {n} places where {} should cover it, first at the {area} (x {:.3} y {:.3} z {:.3}): a hole in the cloth, or a surface built too thin for the grid; raise `detail`", label(outfit, g as u32), at.x, at.y, at.z)));
        }
    }
    metrics.insert("bare_skin".into(), json!(bare.iter().map(|(g, v)| json!({ "garment": g + 1, "samples": v.0 })).collect::<Vec<_>>()));
    let (rest, rest_at) = pokes(outfit, &body, &vec![true; body.samples.len()], None, None);
    // Skin at rest that has cloth under it and none over it. Cloth that is deeper in the
    // body is never seen, which `hidden` reports.
    for (&g, &(n, depth)) in &rest {
        if n > 1 && depth > 0.003 {
            let at = rest_at.iter().position(|x| x.is_some_and(|x| x.0 == g as usize));
            let first = at.and_then(|i| body.samples[i].area).map_or("?", |a| a.0);
            let place = at.map_or(String::new(), |i| { let p = body.samples[i].p; format!(" (x {:.3} y {:.3} z {:.3})", p.x, p.y, p.z) });
            // A hand or arm the garment does not dress, met by it at rest: the garment stands out
            // to the arm hanging beside it, and looser would only reach further.
            let dresses_arms = outfit.layers.iter().any(|l| l.garment == g as usize && l.arm);
            let advice = if (first.contains("Hand") || first.contains("Arm")) && !dresses_arms {
                "it reaches out to the arm hanging beside it: make it closer there (lower `looseness` or `flare`), not looser"
            } else {
                "make it looser or thicker there"
            };
            issues.push(issue(
                "error",
                "skin_through",
                format!("skin comes through {} at rest in {n} places, up to {:.1} mm, first at the {first}{place}; {advice}", label(outfit, g), depth * 1000.0),
            ));
        }
    }
    let inside = cloth_in_skin(outfit, &body, None, None);
    for (&g, &(n, depth, area, _)) in &inside {
        if n > 3 && !rest.contains_key(&g) {
            issues.push(issue("error", "skin_through", format!("{} lies inside the skin in {n} places at rest, up to {:.1} mm, first at the {area}; make it looser or thicker there", label(outfit, g), depth * 1000.0)));
        }
    }
    metrics.insert("rest_cloth_inside_skin".into(), json!(inside.iter().map(|(g, v)| json!({ "garment": g + 1, "points": v.0, "max_mm": v.1 * 1000.0 })).collect::<Vec<_>>()));
    metrics.insert("rest_skin_through".into(), json!(rest.iter().map(|(g, v)| json!({ "garment": g + 1, "samples": v.0, "max_mm": v.1 * 1000.0 })).collect::<Vec<_>>()));

    // Cloth that is nearly all inside the body, or under everything else.
    for g in 0..outfit.garments.len() {
        let (mut outside, mut count, mut buried) = (0, 0, 0);
        let outer = cloth_tris(outfit, None, |s| s.garment > g);
        for s in outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.drape) {
            for ((&p, &n), &cut) in s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.pattern) {
                // The cut edge itself (a waist, a hem) is a line, not cloth that shows: lying at
                // the same height as the edge of the garment over it, it is seen edge on.
                if s.openings.iter().any(|f| f(cut).abs() < 0.005) {
                    continue;
                }
                count += 1;
                if wearer.distance(p) > 0.0 {
                    outside += 1;
                    if probe(&outer, p, n, 0.0, 0.12).above.is_some() {
                        buried += 1;
                    }
                }
            }
        }
        if count > 0 && (outside as f32) < 0.4 * count as f32 {
            issues.push(issue("error", "hidden", format!("{} is mostly inside the body ({outside} of {count} points out): it never shows; check `rise`, `length` and `looseness`", label(outfit, g as u32))));
        } else if count > 0 && g + 1 < outfit.garments.len() && buried as f32 >= 0.98 * outside as f32 {
            issues.push(issue("warning", "covered_up", format!("{} lies entirely under the garments worn over it and never shows", label(outfit, g as u32))));
        }
    }

    // Layers: the cloth of each garment against the garments over it.
    let mut layer_report = Vec::new();
    let mut check_layers = |m: Option<&[Mat4]>, pose: &str, issues: &mut Vec<Issue>| {
        let mut crossings = 0;
        for outer in 1..outfit.garments.len() {
            let hangs = outfit.sheets.iter().any(|s| s.garment == outer && s.drape && s.role == Role::Cloth);
            // A hanging hem is not carried by the legs: it is judged walking, below.
            if m.is_some() && hangs {
                continue;
            }
            let over_all = cloth_tris(outfit, m, |s| s.garment == outer);
            let over_solid = cloth_tris(outfit, m, |s| s.garment == outer && !s.drape);
            for inner in 0..outer {
                let (mut count, mut deep) = (0, 0.0f32);
                // An arm in a hanging hem, or a hand over one, is `arm_in_cloth`'s to say.
                let only = |g: usize, f: fn(&Sheet) -> bool| outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth).all(f);
                let (inner_hangs, inner_arm) = (only(inner, |s| s.drape), only(inner, |s| s.arm));
                let (outer_hangs, outer_arm) = (only(outer, |s| s.drape), only(outer, |s| s.arm));
                if (inner_hangs && outer_arm) || (inner_arm && outer_hangs) {
                    continue;
                }
                for s in outfit.sheets.iter().filter(|s| s.garment == inner && s.role == Role::Cloth) {
                    let over = if s.arm { &over_solid } else { &over_all };
                    for ((&p, &n), w) in s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.weights) {
                        if wearer.distance(p) < -0.002 && m.is_none() {
                            continue;
                        }
                        let (q, nq) = match m {
                            Some(m) => skin(m, w, p, n),
                            None => (p, n),
                        };
                        let r = probe(&over, q, nq, 0.03, 0.15);
                        if r.above.is_none() {
                            if let Some((d, _)) = r.below {
                                // At rest, the outer cloth past the body (the trousers beside a gloved
                                // hand, reached through the hand) is not what this cloth comes out of.
                                if m.is_none() && (1..4).any(|k| { let v = q - nq * d * k as f32 / 4.0; outfit.form.body(v).min(outfit.form.arm(v)) < 0.0 }) {
                                    continue;
                                }
                                count += 1;
                                deep = deep.max(d);
                            }
                        }
                    }
                }
                if count > if m.is_some() { 12 } else { 2 } && deep > if m.is_none() { 0.003 } else { 0.006 } {
                    crossings += 1;
                    let code = if m.is_some() && hangs { "hem_in_legs" } else if m.is_some() { "layers_cross_posed" } else { "layers_cross" };
                    issues.push(issue(
                        if m.is_some() && !hangs { "warning" } else { "error" },
                        code,
                        format!(
                            "{}: {} comes out through {} in {count} places, up to {:.1} mm; loosen the outer one or put them in the other order",
                            if m.is_some() { format!("in `{pose}`") } else { "at rest".into() },
                            label(outfit, inner as u32),
                            label(outfit, outer as u32),
                            deep * 1000.0
                        ),
                    ));
                }
                if count > 0 {
                    layer_report.push(json!({ "pose": pose, "inner": inner + 1, "outer": outer + 1, "points": count, "max_mm": deep * 1000.0 }));
                }
            }
        }
        crossings
    };
    check_layers(None, "rest", &mut issues);

    // Poses.
    let mut pose_report = serde_json::Map::new();
    for pose in poses().into_iter().filter(|p| only.is_none_or(|o| o.contains(&p.name))) {
        let m = rig.matrices(&pose);
        let posed_body = body.posed(&m);
        let (found, at) = pokes(outfit, &body, &covered, Some(&m), Some(&posed_body));
        let mut entry = serde_json::Map::new();
        for (&g, &(n, depth, _, at)) in &cloth_in_skin(outfit, &body, Some(&m), Some(Fault::Fold)) {
            entry.insert(format!("fold_pinch_{}", g + 1), json!({ "points": n, "max_mm": depth * 1000.0 }));
            if n > 60 {
                issues.push(issue("warning", "fold_pinch", format!("in `{}` {} is pinched by the fold of the hip or knee in {n} places, up to {:.1} mm (rest x {:.2} y {:.2} z {:.2}): the skin of the two body parts overlap there whatever is worn", pose.name, label(outfit, g), depth * 1000.0, at.x, at.y, at.z)));
            }
        }
        for (&g, &(n, depth, area, at)) in &cloth_in_skin(outfit, &body, Some(&m), Some(Fault::Plain)) {
            entry.insert(format!("cloth_in_skin_{}", g + 1), json!({ "points": n, "max_mm": depth * 1000.0 }));
            if n > 25 {
                issues.push(issue("error", "skin_posed", format!("in `{}` {} lies inside the skin in {n} places, up to {:.1} mm, first at the {area} (rest x {:.2} y {:.2} z {:.2}); raise looseness there or fix its weights", pose.name, label(outfit, g), depth * 1000.0, at.x, at.y, at.z)));
            }
        }
        for (&key, &(n, depth)) in &found {
            let (g, fold) = (key & 0xff, key & 0x100 != 0);
            if fold {
                entry.insert(format!("skin_fold_{}", g + 1), json!({ "samples": n, "max_mm": depth * 1000.0 }));
                if n > 60 {
                    issues.push(issue("warning", "fold_pinch", format!("in `{}` skin comes through {} in {n} places in the fold of the hip or knee, up to {:.1} mm: the skin of the two body parts overlap there whatever is worn", pose.name, label(outfit, g), depth * 1000.0)));
                }
                continue;
            }
            // A hanging skirt is judged by `hem_in_legs`, not here.
            if outfit.sheets.iter().any(|s| s.garment == g as usize && s.drape && s.role == Role::Cloth) && outfit.sheets.iter().all(|s| s.garment != g as usize || s.drape || s.role != Role::Cloth) {
                continue;
            }
            entry.insert(format!("skin_through_{}", g + 1), json!({ "samples": n, "max_mm": depth * 1000.0 }));
            if n > 25 {
                let first = at.iter().position(|x| x.is_some_and(|x| x.0 == g as usize)).and_then(|i| body.samples[i].area).map_or("?", |a| a.0);
                issues.push(issue(
                    "error",
                    "skin_posed",
                    format!("in `{}` skin comes through {} in {n} places, up to {:.1} mm, first at the {first}; raise looseness there or fix its weights", pose.name, label(outfit, g), depth * 1000.0),
                ));
            }
        }
        check_layers(Some(&m), pose.name, &mut issues);

        // Cloth pulled out of shape.
        let mut stretched = 0;
        let mut worst = (1.0f32, "");
        for s in outfit.sheets.iter().filter(|s| s.role != Role::Fold) {
            let moved: Vec<Vec3> = s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.weights).map(|((&p, &n), w)| skin(&m, w, p, n).0).collect();
            for t in s.mesh.indices.chunks(3) {
                for k in 0..3 {
                    let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                    let (before, after) = (s.mesh.positions[a].distance(s.mesh.positions[b]), moved[a].distance(moved[b]));
                    if before > 0.001 && after > before * 3.0 && after - before > 0.05 {
                        stretched += 1;
                                if after / before > worst.0 {
                            worst = (after / before, s.name.as_str());
                        }
                    }
                }
            }
        }
        entry.insert("stretched_edges".into(), json!(stretched));
        entry.insert("skin_stretched_edges".into(), json!(body.stretched(&m)));
        // The body's own skin stretches at a raised shoulder; only cloth that tears well beyond it is a fault.
        let own = body.stretched(&m);
        if stretched > 6 {
            issues.push(issue(if stretched > 20 + own / 4 && worst.0 >= 5.0 { "error" } else { "warning" }, "tears", format!("in `{}` {stretched} edges of cloth stretch to over three times their length (worst x{:.1} in `{}`): its skin weights pull it apart", pose.name, worst.0, worst.1)));
        }

        pose_report.insert(pose.name.into(), Value::Object(entry));
    }

    // Hanging cloth under a stride: the cloth of `cloth.rs` carried by the hips, the legs in its way.
    if only.is_none_or(|o| o.contains(&"walk")) {
        let walk = poses().into_iter().find(|p| p.name == "walk").unwrap();
        let mut report = Vec::new();
        for sw in super::motion::simulate(outfit, wearer, &walk, 30, 15, 45) {
            let limit = super::cloth::fabric(outfit.garments[sw.garment].fabric).map_or(0.05, |f| f.limit);
            report.push(json!({ "garment": sw.garment + 1, "overstretched_edges": sw.overstretched, "worst_strain": sw.worst_strain, "peak_energy_j": sw.peak_energy, "travelled_m": sw.travelled }));
            if !sw.finite || sw.peak_energy > 50.0 {
                issues.push(issue("error", "cloth_unstable", format!("{} blows up under the stride (peak energy {:.1} J): its pattern has edges that cannot be satisfied together", label(outfit, sw.garment as u32), sw.peak_energy)));
            } else if sw.overstretched > 12 {
                issues.push(issue(
                    "error",
                    "hem_in_legs",
                    format!("walking, {} would have to stretch {} edges by up to {:.0} percent (the fabric gives {:.0}) to let the legs through; make it wider (`flare`, `looseness`) or open at the front", label(outfit, sw.garment as u32), sw.overstretched, sw.worst_strain * 100.0, limit * 100.0),
                ));
            }
            if !overlap_under(outfit, sw.garment, &sw.rest, true).is_empty() {
                issues.push(issue(
                    "warning",
                    "layer_order_motion",
                    format!("{} lies under a garment that hangs free as well: the walk holds a skirt against skinned garments only, so how those two meet in motion is not checked", label(outfit, sw.garment as u32)),
                ));
            }
            if let Some((frames, f, count, deep, quarter)) = walk_order(outfit, &sw) {
                issues.push(issue(
                    "error",
                    "layer_order_motion",
                    format!("walking, {} comes out over the garment worn over it in {frames} frames, worst in frame {} at the {quarter} ({count} corners, up to {:.1} cm): its top is not held to the body; pin more of it to the hips or give the garment over it a longer hem", label(outfit, sw.garment as u32), f + 1, deep * 100.0),
                ));
            }
            if let Some((bad, cut, floor, low, f)) = walk_flare(outfit, &sw) {
                report.push(json!({ "garment": sw.garment + 1, "walk_hem_over_waist_lowest": low, "as_cut": cut, "floor": floor, "frames_below": bad }));
                if bad > 5 {
                    issues.push(issue(
                        "error",
                        "flare_lost",
                        format!("walking, {} closes up to {:.2} times as far from the axis at the hem as at the waist (frame {}, {bad} frames below {:.2}, which is 70 percent of the flare it was cut with, {:.2}): the pleats collapse under the stride", label(outfit, sw.garment as u32), low, f + 1, floor, cut),
                    ));
                }
            }
            if let Some((bad, low, f, _)) = walk_front(outfit, &sw) {
                if bad > 5 {
                    issues.push(issue(
                        "warning",
                        "hem_front_narrow",
                        format!("walking, {} seen from the front closes to {:.0} percent of its standing hem width over hem depth (frame {}, {bad} frames under 80): the legs push the hem into an ellipse and it reads as a tube; let the pleats open sideways (`flare`, `pleats`)", label(outfit, sw.garment as u32), low * 100.0, f + 1),
                    ));
                }
            }
            if let Some((bad, worst, f, standing)) = walk_hem_rough(outfit, &sw) {
                report.push(json!({ "garment": sw.garment + 1, "walk_hem_rough_mm": worst, "standing_hem_rough_mm": standing, "frames_ragged": bad }));
                if bad > 5 {
                    issues.push(issue(
                        "error",
                        "hem_ragged",
                        format!("walking, the front of {}'s hem is ragged: its outline bends {:.1} mm from corner to corner (frame {}, {bad} frames over {:.1}; standing {:.1}); the hem needs more corners round it or a stiffer edge", label(outfit, sw.garment as u32), worst, f + 1, HEM_RAGGED_MM, standing),
                    ));
                }
            }
            if sw.travelled < 0.004 {
                issues.push(issue("warning", "cloth_frozen", format!("{} does not move when the body does: it is pinned or too stiff to swing", label(outfit, sw.garment as u32))));
            }
        }
        metrics.insert("walk_cloth".into(), json!(report));
    }

    // Open edges.
    let mut seams = Vec::new();
    for (g, _) in outfit.garments.iter().enumerate() {
        let (open, loose, stray, first) = open_edges(outfit, g);
        seams.push(json!({ "garment": g + 1, "open_edges": open, "non_manifold": loose, "degenerate": stray }));
        if open > 4 || loose > 4 || stray > 0 {
            issues.push(issue(
                "error",
                "open_seam",
                format!(
                    "{} has {open} open edges outside its hems, necks and fronts, {loose} edges shared by three triangles and {stray} collapsed triangles{}; a hole or open seam",
                    label(outfit, g as u32),
                    first.map_or(String::new(), |p| format!(" (first at x {:.2} y {:.2} z {:.2})", p.x, p.y, p.z))
                ),
            ));
        }
    }

    for (inner, outer, count, thin, at) in layer_pokes(outfit) {
        metrics.insert(format!("layer_poke_{}_{}", inner + 1, outer + 1), json!({ "samples": count, "thinnest_mm": thin * 1000.0 }));
        if count > 120 {
            issues.push(issue(
                "error",
                "layer_poke",
                format!(
                    "{} shows through {} at rest with weight {count} (thinnest {:.1} mm, first at x {:.2} y {:.2} z {:.2}): the two surfaces fight for the pixel; keep the outer one at least 2 mm clear of the inner",
                    label(outfit, inner as u32), label(outfit, outer as u32), thin * 1000.0, at.x, at.y, at.z
                ),
            ));
        }
    }

    for g in 0..outfit.garments.len() {
        if let Some(step) = hem_step(outfit, g) {
            metrics.insert(format!("hem_step_{}", g + 1), json!({ "cm": step * 100.0 }));
            if step > 0.025 {
                issues.push(issue(
                    "error",
                    "peplum",
                    format!("{} stands {:.1} cm further from the body just above its hem than at the waist: it rides out over the hips like a peplum; keep what is beneath it closer to the body there or shorten it", label(outfit, g as u32), step * 100.0),
                ));
            }
        }
    }

    // A pleated skirt holds its shape: pressed folds keep the hem open.
    for (g, spec) in outfit.garments.iter().enumerate() {
        if spec.kind == super::spec::Kind::Skirt && spec.pleats > 0 {
            if let Some(f) = hem_flare(outfit, g, false) {
                let floor = 1.0 + 0.8 * (hem_flare(outfit, g, true).unwrap_or(1.0) - 1.0).max(0.0);
                metrics.insert(format!("hem_flare_{}", g + 1), json!({ "hem_over_waist": f, "as_cut": hem_flare(outfit, g, true), "floor": floor }));
                if f < floor {
                    issues.push(issue(
                        "error",
                        "flare_lost",
                        format!("{} hangs with its hem only {:.2} times as far from the axis as its waist (a pleated skirt keeps at least 80 percent of the flare it was cut with: {:.2}): the pleats have gone slack", label(outfit, g as u32), f, floor),
                    ));
                }
            }
        }
    }

    // A fitted garment follows the waist: its ease there stays within the cut's own.
    for g in 0..outfit.garments.len() {
        if let Some((chest, waist, allowed)) = waist_gaps(outfit, g) {
            metrics.insert(format!("waist_gap_{}", g + 1), json!({ "chest_cm": chest * 100.0, "waist_cm": waist * 100.0, "allowed_cm": allowed * 100.0 }));
            if waist > allowed {
                issues.push(issue(
                    "error",
                    "body_hidden",
                    format!(
                        "{} stands {:.1} cm off the waist (the cut allows {:.1}, the chest is {:.1}): it bridges chest to hip and hides the body's curve; lower `looseness` or add waist suppression",
                        label(outfit, g as u32), waist * 100.0, allowed * 100.0, chest * 100.0
                    ),
                ));
            }
        }
    }

    // An arm in a hanging hem.
    for g in 0..outfit.garments.len() {
        let hanging = cloth_tris(outfit, None, |s| s.drape && s.garment == g);
        if hanging.tri.is_empty() {
            continue;
        }
        let top = hanging.tri.iter().flatten().fold(f32::MIN, |m, p| m.max(p.y));
        let bottom = hanging.tri.iter().flatten().fold(f32::MAX, |m, p| m.min(p.y));
        let mut inside = 0;
        for s in body.samples.iter().filter(|s| s.area.is_some_and(|a| a.0.contains("Arm") || a.0.contains("Hand"))) {
            if s.p.y < top - 0.02 && s.p.y > bottom + 0.02 {
                let axis = vec3(0.0, s.p.y, 0.0);
                let d = s.p - axis;
                let mut out = false;
                hanging.along(axis, d.normalize_or(Vec3::X), 0.0, d.length(), |_, _, facing| out |= facing > 0.0);
                if !out {
                    inside += 1;
                }
            }
        }
        if inside > 8 {
            issues.push(issue("warning", "arm_in_cloth", format!("{} reaches the arms at rest ({inside} points); less `flare`, or the arms are meant to be in it", label(outfit, g as u32))));
        }
    }

    metrics.insert("poses".into(), Value::Object(pose_report));
    metrics.insert("layers".into(), json!(layer_report));
    metrics.insert("seams".into(), json!(seams));
    metrics.insert("triangles".into(), json!(total));
    let covers = coverage(outfit, &body, &all);
    Ok(Verdict { issues, metrics: Value::Object(metrics), covers })
}


/// An inner garment that shows through the outer one at rest: the middle of its triangles (and of
/// their edges) lying outside the outer cloth, or so close under it that the two fight for the
/// pixel. Returns (inner, outer, samples, thinnest gap in metres, first place).
pub fn layer_pokes(outfit: &Outfit) -> Vec<(usize, usize, usize, f32, Vec3)> {
    let mut out = Vec::new();
    for outer in 1..outfit.garments.len() {
        let over = cloth_tris(outfit, None, |s| s.garment == outer);
        let solid = cloth_tris(outfit, None, |s| s.garment == outer && !s.drape);
        // The inner garment is meant to meet the outer's top and bottom rims.
        let (rim_low, rim_high) = outfit.sheets.iter().filter(|s| s.garment == outer && s.role == Role::Cloth).flat_map(|s| s.mesh.positions.iter()).fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        for inner in 0..outer {
            let (inner_low, inner_high) = outfit.sheets.iter().filter(|s| s.garment == inner && s.role == Role::Cloth).flat_map(|s| s.mesh.positions.iter()).fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
            let (mut count, mut thin, mut first) = (0, f32::MAX, Vec3::ZERO);
            for s in outfit.sheets.iter().filter(|s| s.garment == inner && s.role == Role::Cloth) {
                let against = if s.arm { &solid } else { &over };
                for t in s.mesh.indices.chunks(3) {
                    let v: Vec<(Vec3, Vec3)> = t.iter().map(|&i| (s.mesh.positions[i as usize], s.mesh.normals[i as usize])).collect();
                    let mids = [
                        ((v[0].0 + v[1].0 + v[2].0) / 3.0, v[0].1 + v[1].1 + v[2].1),
                        ((v[0].0 + v[1].0) / 2.0, v[0].1 + v[1].1),
                        ((v[1].0 + v[2].0) / 2.0, v[1].1 + v[2].1),
                        ((v[2].0 + v[0].0) / 2.0, v[2].1 + v[0].1),
                    ];
                    for (p, n) in mids {
                        // Below the chest: at the neck and shoulders the inner garment is meant to show or to meet the outer's cut.
                        if p.y > outfit.form.chest_joint.y || p.y > rim_high - 0.012 || p.y < rim_low + 0.012 || p.y < inner_low + 0.015 || p.y > inner_high - 0.015 {
                            continue;
                        }
                        let n = n.normalize_or(Vec3::Y);
                        let r = probe(against, p, n, 0.03, 0.15);
                        // Outside the outer cloth, or under it by less than a millimetre and a half.
                        // Out past the outer cloth means nothing of the body between the two:
                        // a glove on the back of a hand is not outside the trousers beside it.
                        let through = |d: f32| (1..4).any(|k| {
                            let q = p - n * d * k as f32 / 4.0;
                            outfit.form.body(q).min(outfit.form.arm(q)) < 0.0
                        });
                        let gap = match (r.above, r.below) {
                            (None, Some((d, _))) if through(d) => continue,
                            (None, Some((d, _))) => -d,
                            (Some((d, _)), _) => d,
                            _ => continue,
                        };
                        if gap < 0.0015 {
                            // Outside the outer cloth weighs ten times a near touch.
                            count += if gap < 0.0 { 10 } else { 1 };
                            if gap < thin {
                                thin = gap;
                                first = p;
                            }
                        }
                    }
                }
            }
            if count > 0 {
                out.push((inner, outer, count, thin, first));
            }
        }
    }
    out
}

/// The outward step of a fitted top below the waist, in metres: how much further from the body its
/// cloth stands just above the hem than at the waist, in the worst quarter. A top that
/// follows the body has about none; a peplum riding over a skirt's bulge has several centimetres.
pub fn hem_step(outfit: &Outfit, g: usize) -> Option<f32> {
    use super::spec::Kind;
    let spec = &outfit.garments[g];
    if !matches!(spec.kind, Kind::Shirt | Kind::Jacket) || spec.looseness > 0.55 {
        return None;
    }
    let low = outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.drape && !s.arm).flat_map(|s| s.mesh.positions.iter()).fold(f32::MAX, |m, p| m.min(p.y));
    let (hem, waist) = (low + 0.025, outfit.form.spine.y);
    let net = |y: f32, k: usize| band_sector(outfit, g, y, false, Some(k));
    (0..4).filter_map(|k| Some(net(hem, k)? - net(waist, k)?)).reduce(f32::max)
}

/// How far a skirt opens: the mean distance of its cloth from the body's axis in the lowest
/// 3 cm over the same in the top 3 cm. 1 is a cylinder.
pub fn hem_flare(outfit: &Outfit, g: usize, cut: bool) -> Option<f32> {
    let pts: Vec<Vec3> = outfit.sheets.iter().filter(|s| s.garment == g && s.drape && s.role == Role::Cloth).flat_map(|s| if cut { s.pattern.iter() } else { s.mesh.positions.iter() }.copied().collect::<Vec<_>>()).collect();
    if pts.len() < 50 {
        return None;
    }
    let (top, bottom) = pts.iter().fold((f32::MIN, f32::MAX), |(t, b), p| (t.max(p.y), b.min(p.y)));
    let mean = |f: &dyn Fn(f32) -> bool| {
        let r: Vec<f32> = pts.iter().filter(|p| f(p.y)).map(|p| (p.x * p.x + p.z * p.z).sqrt()).collect();
        if r.is_empty() { 0.0 } else { r.iter().sum::<f32>() / r.len() as f32 }
    };
    let (w, h) = (mean(&|y| y > top - 0.03), mean(&|y| y < bottom + 0.03));
    if w > 0.01 { Some(h / w) } else { None }
}

/// The corners of garment `g`'s hanging cloth (welded `rest` positions) that lie under the cloth of the
/// garments over it, in the top band: each with the horizontal direction out of the body there.
pub fn overlap_band(outfit: &Outfit, g: usize, rest: &[Vec3]) -> Vec<(usize, Vec3)> {
    overlap_under(outfit, g, rest, false)
}

/// The same, under the garments over it that hang free too (`hanging`) or the ones that are skinned.
pub fn overlap_under(outfit: &Outfit, g: usize, rest: &[Vec3], hanging: bool) -> Vec<(usize, Vec3)> {
    let outer_rest = cloth_tris(outfit, None, |s| s.garment > g && s.drape == hanging && !s.arm);
    let top = rest.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let ring: Vec<Vec3> = rest.iter().filter(|p| p.y > top - 0.01).copied().collect();
    if ring.is_empty() {
        return Vec::new();
    }
    let centre = ring.iter().fold(Vec3::ZERO, |a, p| a + vec3(p.x, 0.0, p.z)) / ring.len() as f32;
    let mut band = Vec::new();
    for (i, &p) in rest.iter().enumerate() {
        if p.y < top - 0.14 {
            continue;
        }
        let out = vec3(p.x - centre.x, 0.0, p.z - centre.z);
        if out.length() < 0.03 {
            continue;
        }
        let n = out.normalize();
        if probe(&outer_rest, p, n, 0.0, 0.12).above.is_some() {
            band.push((i, n));
        }
    }
    band
}

/// Walking: the skirt's cloth against the cloth worn over it. Over every frame, the skirt's corners that
/// lie under the outer garment at rest (its top band) must stay under it. Returns the number of frames
/// with at least three corners outside by more than 4 mm, the worst frame, how many corners and how
/// deep, and which quarter of the body that is.
pub fn walk_order(outfit: &Outfit, sw: &super::motion::Swing) -> Option<(usize, usize, usize, f32, &'static str)> {
    let g = sw.garment;
    // The rows at the outer hem's own edge are left out: a ray level with an edge can pass under it.
    let band = overlap_band(outfit, g, &sw.rest);
    let edge = band.iter().map(|&(i, _)| sw.rest[i].y).fold(f32::MAX, f32::min) + 0.012;
    let band: Vec<(usize, Vec3)> = band.into_iter().filter(|&(i, _)| sw.rest[i].y > edge).collect();
    if band.is_empty() {
        return None;
    }
    let (mut bad_frames, mut worst) = (0usize, (0usize, 0usize, 0.0f32, Vec3::Z));
    for (f, frame) in sw.frames.iter().enumerate() {
        let outer = cloth_tris(outfit, Some(&sw.bones[f]), |s| s.garment > g && !s.drape && !s.arm);
        let (mut count, mut deep, mut at) = (0usize, 0.0f32, Vec3::Z);
        for &(i, n) in &band {
            let n = sw.hips[f].transform_vector3(n).normalize_or_zero();
            let r = probe(&outer, frame[i], n, 0.08, 0.12);
            if let (None, Some((d, _))) = (r.above, r.below) {
                if d > 0.004 {
                    count += 1;
                    if d > deep {
                        deep = d;
                        at = n;
                    }
                }
            }
        }
        if count >= 3 {
            bad_frames += 1;
            if count > worst.1 {
                worst = (f, count, deep, at);
            }
        }
    }
    if bad_frames == 0 {
        return None;
    }
    let (f, count, deep, at) = worst;
    let hips = sw.hips[f].inverse();
    let at = hips.transform_vector3(at);
    let quarter = if at.z.abs() >= at.x.abs() { if at.z < 0.0 { "front" } else { "back" } } else if at.x > 0.0 { "right" } else { "left" };
    Some((bad_frames, f, count, deep, quarter))
}

/// Walking: a pleated skirt's hem over its waist, in the hips' frame, frame by frame. Returns the frames
/// below the floor (70 percent of the flare it was cut with), the cut and floor ratios, and the lowest
/// ratio with its frame.
pub fn walk_flare(outfit: &Outfit, sw: &super::motion::Swing) -> Option<(usize, f32, f32, f32, usize)> {
    let g = sw.garment;
    let spec = &outfit.garments[g];
    if spec.kind != super::spec::Kind::Skirt || spec.pleats == 0 {
        return None;
    }
    let cut = hem_flare(outfit, g, true)?;
    let floor = 1.0 + 0.7 * (cut - 1.0).max(0.0);
    let (top, bottom) = sw.rest.iter().fold((f32::MIN, f32::MAX), |(t, b), p| (t.max(p.y), b.min(p.y)));
    let up: Vec<usize> = (0..sw.rest.len()).filter(|&i| sw.rest[i].y > top - 0.03).collect();
    let down: Vec<usize> = (0..sw.rest.len()).filter(|&i| sw.rest[i].y < bottom + 0.03).collect();
    if up.is_empty() || down.is_empty() {
        return None;
    }
    let (mut bad, mut low) = (0usize, (f32::MAX, 0usize));
    for (f, frame) in sw.frames.iter().enumerate() {
        let inv = sw.hips[f].inverse();
        let mean = |ix: &[usize]| ix.iter().map(|&i| { let p = inv.transform_point3(frame[i]); (p.x * p.x + p.z * p.z).sqrt() }).sum::<f32>() / ix.len() as f32;
        let w = mean(&up);
        let ratio = if w > 0.01 { mean(&down) / w } else { continue };
        if ratio < floor {
            bad += 1;
        }
        if ratio < low.0 {
            low = (ratio, f);
        }
    }
    Some((bad, cut, floor, low.0, low.1))
}

/// Walking: how wide a flared skirt's hem is seen from the front against how deep it is from the side,
/// in the hips' frame, over the same standing. The legs push the hem front and back, and a skirt that
/// keeps its side flare opens sideways as they do, so the hem stays a bell and does not turn into a tube.
/// Returns the frames under 80 percent of the standing ratio, that ratio at its lowest, the frame, and
/// the standing width over depth.
pub fn walk_front(outfit: &Outfit, sw: &super::motion::Swing) -> Option<(usize, f32, usize, f32)> {
    let g = sw.garment;
    if outfit.garments[g].kind != super::spec::Kind::Skirt || hem_flare(outfit, g, true)? < 1.15 {
        return None;
    }
    let bottom = sw.rest.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let down: Vec<usize> = (0..sw.rest.len()).filter(|&i| sw.rest[i].y < bottom + 0.03).collect();
    let shape = |at: &dyn Fn(usize) -> Vec3| {
        let ext = |ax: usize| {
            let v: Vec<f32> = down.iter().map(|&i| at(i)[ax]).collect();
            v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)
        };
        ext(0) / ext(2).max(0.01)
    };
    let standing = shape(&|i| sw.rest[i]);
    let (mut bad, mut low) = (0usize, (f32::MAX, 0usize));
    for (f, frame) in sw.frames.iter().enumerate() {
        let inv = sw.hips[f].inverse();
        let ratio = shape(&|i| inv.transform_point3(frame[i])) / standing;
        if ratio < 0.8 {
            bad += 1;
        }
        if ratio < low.0 {
            low = (ratio, f);
        }
    }
    Some((bad, low.0, low.1, standing))
}

/// The most the front of a skirt's hem may bend from corner to corner (root mean square of the second
/// difference of its height along the hem, in millimetres). Smooth cloth, a thigh lifting it, bends it
/// about a millimetre; a pleat turned by a swinging leg lifts every other corner by several.
pub const HEM_RAGGED_MM: f32 = 2.0;

/// Walking: how ragged the hem's outline is from the front, frame by frame, in the hips' frame. The hem
/// is the lowest corner at each heading round the skirt, taken in order from the front (-z), which is
/// where the camera looks from. What is measured is how far each corner has moved up or down from where
/// it stood, so a hem cut level, slanted or scalloped is not ragged at rest. Returns the frames over
/// `HEM_RAGGED_MM`, the worst roughness in millimetres, its frame, and the roughness at the first frame.
pub fn walk_hem_rough(outfit: &Outfit, sw: &super::motion::Swing) -> Option<(usize, f32, usize, f32)> {
    // A pleated skirt's hem is one loop round the body; a divided skirt's is two.
    if outfit.garments[sw.garment].kind != super::spec::Kind::Skirt || outfit.garments[sw.garment].pleats == 0 {
        return None;
    }
    let angle = |i: usize| sw.rest[i].x.atan2(-sw.rest[i].z);
    let bottom = sw.rest.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    // The lowest corner in each three degrees of heading, among those near the lowest edge.
    let mut lowest: std::collections::BTreeMap<i32, usize> = Default::default();
    for i in (0..sw.rest.len()).filter(|&i| sw.rest[i].y < bottom + 0.03) {
        let a = angle(i);
        if a.abs() < 1.75 {
            let bin = (a.to_degrees() / 3.0).floor() as i32;
            let e = lowest.entry(bin).or_insert(i);
            if sw.rest[i].y < sw.rest[*e].y {
                *e = i;
            }
        }
    }
    let front: Vec<usize> = lowest.into_values().collect();
    if front.len() < 12 {
        return None;
    }
    let rough = |at: &dyn Fn(usize) -> Vec3| -> f32 {
        let d: Vec<f32> = front.iter().map(|&i| at(i).y - sw.rest[i].y).collect();
        let sum: f32 = (1..d.len() - 1).map(|k| (d[k - 1] - 2.0 * d[k] + d[k + 1]).powi(2)).sum();
        (sum / (d.len() - 2) as f32).sqrt() * 1000.0
    };
    let (mut bad, mut worst) = (0usize, (0.0f32, 0usize));
    let mut first = 0.0;
    for (f, frame) in sw.frames.iter().enumerate() {
        let inv = sw.hips[f].inverse();
        let r = rough(&|i| inv.transform_point3(frame[i]));
        if f == 0 {
            first = r;
        }
        if r > HEM_RAGGED_MM {
            bad += 1;
        }
        if r > worst.0 {
            worst = (r, f);
        }
    }
    Some((bad, worst.0, worst.1, first))
}

/// For a fitted shirt, jacket or bodysuit: how far its cloth stands off the body at the chest and at
/// the waist (the 80th percentile of the corners in a thin band, sleeves left out), and how far the
/// cut allows at the waist. None for loose garments and other kinds.
pub fn waist_gaps(outfit: &Outfit, g: usize) -> Option<(f32, f32, f32)> {
    use super::spec::Kind;
    let spec = &outfit.garments[g];
    let (base, fitted) = match spec.kind {
        Kind::Shirt => (0.002, spec.looseness <= 0.55),
        Kind::Jacket => (0.0075, spec.looseness <= 0.55),
        Kind::Bodysuit => (0.0045, true),
        _ => return None,
    };
    let form = &outfit.form;
    if !fitted {
        return None;
    }
    let gap = |y: f32| band_gap(outfit, g, y, false);
    let chest = gap(form.chest_joint.y - 0.03)?;
    let waist = gap(form.spine.y)?;
    // What is worn beneath stands off the body too, and holds this one out by as much.
    let under = (0..g).filter_map(|h| band_gap(outfit, h, form.spine.y, true)).fold(0.0, f32::max);
    Some((chest, waist, base + spec.looseness * 0.016 + 0.024 + under))
}

/// The 80th percentile of the distance from the body of one garment's trunk cloth in a thin band.
fn band_gap(outfit: &Outfit, g: usize, y: f32, drape: bool) -> Option<f32> {
    band_sector(outfit, g, y, drape, None)
}

/// `band_gap` for one quarter round the body (0 front, 1 right, 2 back, 3 left), or all.
fn band_sector(outfit: &Outfit, g: usize, y: f32, drape: bool, sector: Option<usize>) -> Option<f32> {
    let form = &outfit.form;
    let mut near: Vec<f32> = Vec::new();
    for s in outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && (drape || !s.drape) && !s.arm) {
        for p in &s.mesh.positions {
            if (p.y - y).abs() < 0.012 && form.arm(*p) > 0.05 && sector.is_none_or(|k| ((super::garments::theta_of(*p) / (std::f32::consts::TAU / 4.0) + 0.5).floor() as usize) % 4 == k) {
                near.push(form.body(*p));
            }
        }
    }
    if near.len() < 12 {
        return None;
    }
    near.sort_by(|a, b| a.total_cmp(b));
    Some(near[near.len() * 4 / 5])
}

/// Open and unusual edges of a garment's cloth, welded by position.
pub fn open_edges(outfit: &Outfit, g: usize) -> (usize, usize, usize, Option<Vec3>) {
    let sheets: Vec<&Sheet> = outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth).collect();
    let mut edges: HashMap<(u32, u32), Vec<(usize, Vec3, Vec3, [Vec3; 2])>> = HashMap::new();
    let mut stray = 0;
    let every: Vec<Vec3> = sheets.iter().flat_map(|s| s.mesh.positions.iter().copied()).collect();
    let joined = super::shell::weld_map(&every, super::garments::WELD);
    let mut offset = 0usize;
    for (si, s) in sheets.iter().enumerate() {
        for t in s.mesh.indices.chunks(3) {
            let w: Vec<u32> = (0..3).map(|k| joined[offset + t[k] as usize]).collect();
            if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] {
                stray += 1;
                continue;
            }
            for k in 0..3 {
                let (a, b) = (w[k], w[(k + 1) % 3]);
                let (pa, pb) = (s.mesh.positions[t[k] as usize], s.mesh.positions[t[(k + 1) % 3] as usize]);
                edges.entry((a.min(b), a.max(b))).or_default().push((si, (pa + pb) / 2.0, s.mesh.normals[t[k] as usize], [s.pattern[t[k] as usize], s.pattern[t[(k + 1) % 3] as usize]]));
            }
        }
        offset += s.mesh.positions.len();
    }
    // A belt or band laid over a seam hides it, as it does on a real coat.
    let all = cloth_tris(outfit, None, |s| s.garment == g && s.role != Role::Fold);
    let (mut open, mut loose, mut first) = (0, 0, None);
    for list in edges.values() {
        if list.len() > 2 {
            loose += 1;
            first.get_or_insert(list[0].1);
        }
        if list.len() != 1 {
            continue;
        }
        let (si, mid, n, ends) = list[0];
        // An edge whose two ends lie on an opening is its edge, however the opening curves
        // between them (over the top of a shoulder a straight edge cuts the corner).
        if sheets[si].openings.iter().any(|f| f((ends[0] + ends[1]) / 2.0).abs() < 0.005 || ends.iter().all(|&e| f(e).abs() < 0.001)) {
            continue;
        }
        // Buried in the same garment: a join that is meant to be hidden.
        let r = probe(&all, mid + n * 0.0004, n, 0.0, 0.12);
        if r.above.is_none() {
            open += 1;
            first.get_or_insert(mid);
        }
    }
    (open, loose, stray, first)
}

/// Which skin each garment covers, by area and along each limb.
fn coverage(outfit: &Outfit, body: &Body, _all: &Tris) -> Vec<Value> {
    (0..outfit.garments.len())
        .map(|g| {
            let own = cloth_tris(outfit, None, |s| s.garment == g && !s.drape);
            let mut areas: BTreeMap<&'static str, (usize, usize, [(usize, usize); 10])> = BTreeMap::new();
            for s in &body.samples {
                let Some((name, along)) = s.area else { continue };
                let e = areas.entry(name).or_insert((0, 0, [(0, 0); 10]));
                let yes = probe(&own, s.p, s.n, 0.0, 0.08).above.is_some();
                let bin = ((along.clamp(0.0, 0.999)) * 10.0) as usize;
                e.0 += 1;
                e.2[bin].0 += 1;
                if yes {
                    e.1 += 1;
                    e.2[bin].1 += 1;
                }
            }
            let (mut hide, mut partial, mut bands) = (Vec::new(), serde_json::Map::new(), serde_json::Map::new());
            for (name, (n, c, bins)) in &areas {
                let share = *c as f32 / (*n).max(1) as f32;
                if *n >= 12 && share >= 0.97 {
                    hide.push(json!(name));
                } else if *c > 0 {
                    partial.insert((*name).into(), json!((share * 100.0).round() / 100.0));
                    // Runs of tenths of the bone that are covered whole.
                    let mut runs: Vec<[f32; 2]> = Vec::new();
                    for (i, &(total, got)) in bins.iter().enumerate() {
                        if total >= 3 && got as f32 >= 0.97 * total as f32 {
                            match runs.last_mut() {
                                Some(r) if (r[1] - i as f32 / 10.0).abs() < 1e-4 => r[1] = (i + 1) as f32 / 10.0,
                                _ => runs.push([i as f32 / 10.0, (i + 1) as f32 / 10.0]),
                            }
                        }
                    }
                    if !runs.is_empty() {
                        bands.insert((*name).into(), json!(runs));
                    }
                }
            }
            json!({ "hide": hide, "partial": partial, "hide_bands": bands })
        })
        .collect()
}
