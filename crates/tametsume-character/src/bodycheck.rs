//! How the surface of a shaped body holds up: cracks, normal jumps, texture stretch, and the
//! same where joints are bent.

use crate::body::{Placed, Pose, Rig, Shape, Surface, placed_nodes, skinned};
use crate::glb::Glb;
use glam::{Mat3, Quat, Vec2, Vec3};
use serde_json::{Value, json};
use std::collections::HashMap;

fn key(p: Vec3) -> [i64; 3] {
    [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i64)
}

fn round(v: f32) -> f64 {
    crate::thousandths(v)
}

/// Total length of edges used by one triangle only, with vertices welded by place. A split
/// that leaves a vertex on a neighbour's side shows up here as new open edges.
pub fn open_mm(surface: &Surface) -> f32 {
    let mut edges: HashMap<[[i64; 3]; 2], (i32, f32)> = HashMap::new();
    for (piece, t) in surface.triangles() {
        let p = surface.corners(piece, t);
        for k in 0..3 {
            let (a, b) = (p[k], p[(k + 1) % 3]);
            let (ka, kb) = (key(a), key(b));
            if ka == kb {
                continue;
            }
            let found = edges.entry(if ka < kb { [ka, kb] } else { [kb, ka] }).or_insert((0, a.distance(b)));
            found.0 += 1;
        }
    }
    edges.values().filter(|e| e.0 == 1).map(|e| e.1).sum::<f32>() * 1000.0
}

/// A vertex now, its normal at rest and now, and where it was.
type Twin = (Vec3, Vec3, Vec3, Vec3);

/// For vertices that were in one place: the widest gap between them now, the angle between
/// their normals at rest (99th percentile: the file's own hard edges) and the most any such
/// angle grew.
fn splits(rest: &Surface, now: &Surface) -> (f32, f32, f32) {
    let mut at: HashMap<[i64; 3], Vec<Twin>> = HashMap::new();
    for (b, (was, is)) in rest.buffers.iter().zip(&now.buffers).enumerate() {
        let used: std::collections::BTreeSet<u32> = rest.pieces.iter().filter(|p| p.buffer == b).flat_map(|p| p.indices.iter().copied()).collect();
        for i in used {
            let i = i as usize;
            if was.moves[i] {
                at.entry(key(was.positions[i])).or_default().push((is.positions[i], was.normals[i], is.normals[i], was.positions[i]));
            }
        }
    }
    let (mut crack, mut jumps, mut added) = (0.0f32, Vec::new(), 0.0f32);
    for group in at.values() {
        for (i, a) in group.iter().enumerate() {
            for b in &group[i + 1..] {
                crack = crack.max(a.0.distance(b.0) - a.3.distance(b.3));
                let before = a.1.angle_between(b.1).to_degrees();
                // Opposite sides of a thin sheet are not one surface.
                if before < 90.0 {
                    jumps.push(before);
                    added = added.max(a.2.angle_between(b.2).to_degrees() - before);
                }
            }
        }
    }
    jumps.sort_by(f32::total_cmp);
    let p99 = jumps.get(jumps.len().saturating_sub(1) * 99 / 100).copied().unwrap_or(0.0);
    (crack * 1000.0, p99, added)
}

/// A band's solve: the volume it kept and, along its soft side's front, `[mm past the open
/// edge, mm out of the resting surface]`.
pub fn profile(band: &crate::body::Band, placed: &Placed, solved: &crate::band::Solved) -> Value {
    let Shape::Capsule { from, to, .. } = placed.shape else { return Value::Null };
    let length = from.distance(to);
    let width = band.width_mm / 1000.0;
    let round = |v: f32| crate::thousandths(v);
    let points: Vec<Value> = (-40..=40)
        .map(|i| i as f32 * 0.002)
        .filter(|u| (0.0..=length).contains(&band.along(*u, length)) || *u >= -width)
        .map(|u| json!([round(u * 1000.0), round(solved.at(band.along(u, length), 0.0) * 1000.0)]))
        .collect();
    json!({
        "region": band.region, "side": placed.side, "peak_mm": round(solved.peak_mm),
        "displaced_mm3": solved.displaced_mm3.round(), "volume_error": solved.volume_error, "points_mm": points,
    })
}

/// Singular values of the change of a triangle from `a` to `b`, in its own plane.
fn stretch(a: [Vec3; 3], b: [Vec3; 3]) -> Option<(f32, f32)> {
    let frame = |p: [Vec3; 3]| {
        let (u, v) = (p[1] - p[0], p[2] - p[0]);
        let x = u.normalize_or_zero();
        let y = u.cross(v).cross(u).normalize_or_zero();
        (Vec2::new(u.length(), 0.0), Vec2::new(v.dot(x), v.dot(y)))
    };
    let ((a1, a2), (b1, b2)) = (frame(a), frame(b));
    let det = a1.x * a2.y;
    // Slivers measure nothing but their own rounding.
    if det.abs() < 1e-8 {
        return None;
    }
    // J = [b1 b2] [a1 a2]^-1; the UVs are the same on both sides, so they cancel.
    let m00 = b1.x / a1.x;
    let m01 = (b2.x - b1.x * a2.x / a1.x) / a2.y;
    let m10 = b1.y / a1.x;
    let m11 = (b2.y - b1.y * a2.x / a1.x) / a2.y;
    let sum = m00 * m00 + m01 * m01 + m10 * m10 + m11 * m11;
    let area = (m00 * m11 - m01 * m10).abs();
    let spread = (sum * sum - 4.0 * area * area).max(0.0).sqrt();
    Some((((sum + spread) / 2.0).sqrt(), ((sum - spread) / 2.0).max(0.0).sqrt()))
}

/// How far from unchanged a set of triangles is: the larger of the greatest stretch and the
/// greatest squeeze, as a factor. The 95th percentile is by resting area.
fn summary(values: Vec<(f32, f32, f32)>) -> Value {
    let mut worst: Vec<(f32, f32)> = values.iter().map(|(hi, lo, area)| (hi.max(1.0 / lo.max(1e-3)), *area)).collect();
    worst.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f32 = worst.iter().map(|w| w.1).sum();
    let mut seen = 0.0;
    let p95 = worst.iter().find(|w| {
        seen += w.1;
        seen >= 0.95 * total
    });
    json!({ "triangles": worst.len(), "p95": round(p95.map_or(1.0, |w| w.0)), "worst": round(worst.last().map_or(1.0, |w| w.0)) })
}

fn area(p: [Vec3; 3]) -> f32 {
    (p[1] - p[0]).cross(p[2] - p[0]).length() / 2.0
}

fn inside(v: &Placed, p: Vec3) -> bool {
    let side = v.side == 0 || p.x * -(v.side as f32) > 0.0;
    side && match v.shape {
        Shape::Capsule { from, to, radius, .. } => {
            let along = to - from;
            let t = (p - from).dot(along) / along.length_squared();
            (0.0..=1.0).contains(&t) && (p - (from + along * t)).length() < 1.6 * radius
        }
        Shape::Ellipsoid { centre, radii } => ((p - centre) / radii).length() < 1.4,
    }
}

pub fn continuity(untouched: &Surface, split: &Surface, shaped: &Surface, volumes: &[Placed]) -> Value {
    let (crack0, jump0, _) = splits(untouched, untouched);
    let (crack, _, added) = splits(split, shaped);
    let mut regions = serde_json::Map::new();
    let mut names: Vec<&str> = volumes.iter().map(|v| v.name).collect();
    names.dedup();
    for name in names {
        let values: Vec<(f32, f32, f32)> = split
            .triangles()
            .filter_map(|(piece, t)| {
                let a = split.corners(piece, t);
                let centre = (a[0] + a[1] + a[2]) / 3.0;
                let (hi, lo) = volumes.iter().any(|v| v.name == name && inside(v, centre)).then(|| stretch(a, shaped.corners(piece, t))).flatten()?;
                Some((hi, lo, area(a)))
            })
            .collect();
        if values.iter().any(|(hi, lo, _)| (hi - 1.0).abs() > 0.005 || (lo - 1.0).abs() > 0.005) {
            regions.insert(name.to_string(), summary(values));
        }
    }
    json!({
        "crack_mm": { "untouched": round(crack0), "shaped": round(crack) },
        "normal_jump_deg": { "untouched_p99": round(jump0), "added_by_shaping": round(added) },
        "open_edges_mm": { "untouched": round(open_mm(untouched)), "shaped_rest": round(open_mm(split)) },
        "texture_stretch": regions,
    })
}

/// `(name, joint bone, parent, child)`: the joints that are bent and measured.
const JOINTS: [(&str, &str, &str, &str); 5] = [
    ("shoulder", "leftUpperArm", "leftShoulder", "leftLowerArm"),
    ("elbow", "leftLowerArm", "leftUpperArm", "leftHand"),
    ("hip", "leftUpperLeg", "spine", "leftLowerLeg"),
    ("knee", "leftLowerLeg", "leftUpperLeg", "leftFoot"),
    ("waist", "spine", "hips", "neck"),
];

/// The built-in strong bend of a joint. The left arm points to -X and the figure faces -Z.
pub fn bend(joint: &str) -> Vec<(&'static str, Vec3, f32)> {
    match joint {
        "shoulder" => vec![("leftUpperArm", Vec3::Z, 75.0)],
        "elbow" => vec![("leftLowerArm", Vec3::Y, -130.0)],
        "hip" => vec![("leftUpperLeg", Vec3::X, 100.0)],
        "knee" => vec![("leftLowerLeg", Vec3::X, -130.0)],
        _ => vec![("spine", Vec3::X, -30.0), ("chest", Vec3::X, -30.0)],
    }
}

/// The motion tool's clip: world turns of the `J_Bip_*` bones for every frame, read here as
/// data only.
pub struct Clip {
    pub frames: Vec<Pose>,
}

impl Clip {
    pub fn read(path: &std::path::Path, rig: &Rig, glb: &Glb) -> Result<Clip, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let json: Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let (Some(bones), Some(rotations)) = (json["bones"].as_array(), json["rotations"].as_array()) else {
            return Err(format!("{}: no `bones` and `rotations`", path.display()));
        };
        let nodes: Vec<Option<usize>> = bones
            .iter()
            .map(|b| glb.list("nodes").iter().position(|n| n["name"] == *b).filter(|&n| n < rig.worlds.len()))
            .collect();
        if nodes.iter().all(Option::is_none) {
            return Err(format!("{}: none of its bones are in this avatar", path.display()));
        }
        let frames = rotations
            .iter()
            .map(|frame| {
                let mut pose = Pose::default();
                for (node, q) in nodes.iter().zip(frame.as_array().into_iter().flatten()) {
                    let v = |k: usize| q[k].as_f64().unwrap_or(0.0) as f32;
                    if let Some(node) = node {
                        let turn = Quat::from_xyzw(v(0), v(1), v(2), v(3));
                        pose.world.insert(*node, Mat3::from_quat(turn.normalize()));
                    }
                }
                pose
            })
            .collect();
        Ok(Clip { frames })
    }

    /// The frame where a joint is bent the most, and by how many degrees.
    pub fn strongest(&self, rig: &Rig, parent: usize, joint: usize) -> Option<(usize, f32)> {
        self.frames
            .iter()
            .enumerate()
            .map(|(i, pose)| {
                let nodes = placed_nodes(rig, pose);
                let between = Quat::from_mat3(&(nodes[parent].1.transpose() * nodes[joint].1));
                (i, between.angle_between(Quat::IDENTITY).to_degrees())
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

fn to_segment(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
    (p - (a + along * t)).length()
}

fn crosses(a: [Vec3; 3], b: [Vec3; 3]) -> bool {
    // Does any side of one triangle pass through the other?
    let through = |s: [Vec3; 3], t: [Vec3; 3]| {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        (0..3).any(|k| {
            let (from, d) = (s[k], s[(k + 1) % 3] - s[k]);
            let h = d.cross(e2);
            let det = e1.dot(h);
            if det.abs() < 1e-12 {
                return false;
            }
            let off = from - t[0];
            let u = off.dot(h) / det;
            let q = off.cross(e1);
            let v = d.dot(q) / det;
            let along = e2.dot(q) / det;
            u > 1e-3 && v > 1e-3 && u + v < 0.999 && (1e-3..0.999).contains(&along)
        })
    };
    through(a, b) || through(b, a)
}

/// Skin triangles round a joint, those on the parent's side and those on the child's.
type Sides = (Vec<(usize, [u32; 3])>, Vec<(usize, [u32; 3])>);

/// Bend each joint in turn and report what the surface round it does, before and after
/// shaping: volume kept, triangles passing through each other, texture stretch.
pub fn posed(rig: &Rig, glb: &Glb, split: &Surface, shaped: &Surface, volumes: &[Placed], clip: Option<&Clip>) -> Value {
    let mut out = serde_json::Map::new();
    let node = |b: &str| rig.bones.get(b).copied();
    let mut cases = Vec::new();
    for (name, joint, parent, child) in JOINTS {
        let (Some(j), Some(p), Some(c)) = (node(joint), node(parent).or(node("chest")), node(child)) else { continue };
        cases.push((name.to_string(), name, j, p, c, Pose::bent(rig, &bend(name)), None));
        let bent = if name == "waist" { node("chest").unwrap_or(j) } else { j };
        if let Some((frame, degrees)) = clip.and_then(|clip| clip.strongest(rig, p, bent)) {
            let pose = clip.map(|clip| clip.frames[frame].clone()).unwrap_or_default();
            cases.push((format!("{name}@clip"), name, j, p, c, pose, Some((frame, degrees))));
        }
    }
    for (label, name, j, p, c, pose, from_clip) in cases {
        let (j0, p0, c0) = (rig.worlds[j], rig.worlds[p], rig.worlds[c]);
        let radius = volumes
            .iter()
            .filter_map(|v| match v.shape {
                Shape::Capsule { from, radius, .. } if from.distance(j0) < 0.02 => Some(radius),
                _ => None,
            })
            .fold(0.045f32, f32::max);
        let reach = if name == "waist" { 0.16 } else { 2.0 * radius };
        let mut sides: Sides = (Vec::new(), Vec::new());
        let along = (c0 - p0).normalize_or(Vec3::Y);
        for (piece, t) in split.triangles().filter(|(piece, _)| split.pieces[*piece].material.contains("SKIN")) {
            let q = split.corners(piece, t);
            let centre = (q[0] + q[1] + q[2]) / 3.0;
            // Left joints: the other leg or arm is not part of them.
            if centre.distance(j0) < reach && (name == "waist" || centre.x < 0.0) {
                if (centre - j0).dot(along) < 0.0 { &mut sides.0 } else { &mut sides.1 }.push((piece, t));
            }
        }
        let both: Vec<(usize, [u32; 3])> = sides.0.iter().chain(&sides.1).copied().collect();
        if both.len() < 8 {
            out.insert(label, json!({ "skipped": "the file hides the skin here" }));
            continue;
        }
        let measure = |surface: &Surface| {
            let (bent, places) = skinned(rig, glb, surface, &pose);
            let (j1, p1, c1) = (places[j], places[p], places[c]);
            // Mean squared distance from the bones stands for the cross-section.
            let (mut before, mut after) = (0.0, 0.0);
            for &(piece, t) in &both {
                for (a, b) in surface.corners(piece, t).into_iter().zip(bent.corners(piece, t)) {
                    before += to_segment(a, p0, j0).min(to_segment(a, j0, c0)).powi(2);
                    after += to_segment(b, p1, j1).min(to_segment(b, j1, c1)).powi(2);
                }
            }
            let mut hits = 0;
            for &(a, s) in &sides.0 {
                let x = bent.corners(a, s);
                let rest = surface.corners(a, s);
                for &(b, t) in &sides.1 {
                    let near = surface.corners(b, t).iter().any(|q| rest.iter().any(|r| r.distance(*q) < 0.012));
                    if !near && crosses(x, bent.corners(b, t)) {
                        hits += 1;
                    }
                }
            }
            let change: Vec<(f32, f32, f32)> = both
                .iter()
                .filter_map(|&(piece, t)| {
                    let a = surface.corners(piece, t);
                    let (hi, lo) = stretch(a, bent.corners(piece, t))?;
                    Some((hi, lo, area(a)))
                })
                .collect();
            (1.0 - after / before.max(1e-9), hits, summary(change))
        };
        let (loss0, hits0, stretch0) = measure(split);
        let (loss, hits, change) = measure(shaped);
        out.insert(
            label,
            json!({
                "clip_frame": from_clip.map(|(f, d)| json!({ "frame": f, "bend_deg": round(d) })),
                "volume_loss": { "untouched": round(loss0), "shaped": round(loss) },
                "self_intersections": { "untouched": hits0, "shaped": hits },
                "texture_stretch": { "untouched": stretch0, "shaped": change },
            }),
        );
    }
    Value::Object(out)
}
