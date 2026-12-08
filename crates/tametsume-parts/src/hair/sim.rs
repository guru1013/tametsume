//! The hair's spring bones, run: the VRM spring-bone update rule on the chains the harness
//! emits, driven by body motion, and the checks that read the result.
//!
//! The rule is the one UniVRM's `VRMSpringBone` and bevy_vrm1's `spring_bone` follow, per
//! frame and per joint, root to tip:
//!
//! ```text
//! next = tail + (tail - previous) * (1 - dragForce)          // verlet, damped
//!             + parentRotation * restDirection * stiffness * dt // back toward the rest shape
//!             + gravityDir * gravityPower * dt
//! next = joint + normalize(next - joint) * boneLength          // the bone does not stretch
//! next = pushed out of every collider sphere (radius + hitRadius), then the length again
//! rotation = fromTo(parentRotation * restDirection, next - joint) * parentRotation
//! ```
//!
//! Stiffness and gravity are multiplied by `scale` (head height over 0.225 m), as UniVRM 1.0's
//! scaling does, so a small body and a tall one sway alike.

use crate::{Issue, Part, Wearer};
use glam::{Quat, Vec3};
use serde_json::Value;
use std::collections::BTreeMap;

/// The VRM bones that drive hair or collide with it.
pub const BONES: [(&str, &str); 7] = [
    ("hips", ""),
    ("spine", "hips"),
    ("chest", "spine"),
    ("neck", "chest"),
    ("head", "neck"),
    ("leftUpperArm", "chest"),
    ("rightUpperArm", "chest"),
];

/// Where a bone is, against where it rests.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub rot: Quat,
    pub origin: Vec3,
    pub rest: Vec3,
}

impl Pose {
    pub fn apply(&self, p: Vec3) -> Vec3 {
        self.origin + self.rot * (p - self.rest)
    }
}

pub type Poses = BTreeMap<&'static str, Pose>;

/// A body pose: the hips' move from rest and every bone's rotation from rest, local to its parent.
#[derive(Clone, Default)]
pub struct Locals {
    pub hips: Vec3,
    pub rot: BTreeMap<&'static str, Quat>,
}

/// Forward kinematics from rest joints of the mannequin.
pub fn fk(wearer: &Wearer, locals: &Locals) -> Poses {
    let mut out = Poses::new();
    for (bone, parent) in BONES {
        let rest = wearer.joint(bone).unwrap_or(Vec3::ZERO);
        let local = locals.rot.get(bone).copied().unwrap_or(Quat::IDENTITY);
        let pose = match out.get(parent) {
            None => Pose { rot: local, origin: rest + locals.hips, rest },
            Some(p) => Pose { rot: p.rot * local, origin: p.origin + p.rot * (rest - p.rest), rest },
        };
        out.insert(bone, pose);
    }
    out
}

/// A body that turns its head by `degrees` (about the vertical), holds, and turns back, then
/// stands still: 60 frames a second.
pub fn head_turn(wearer: &Wearer, degrees: f32) -> Vec<Poses> {
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    (0..180)
        .map(|f| {
            let t = f as f32 / 60.0;
            let k = ease((t / 0.3).clamp(0.0, 1.0)) - ease(((t - 0.5) / 0.3).clamp(0.0, 1.0));
            let a = (degrees * k).to_radians();
            let mut locals = Locals::default();
            locals.rot.insert("neck", Quat::from_rotation_y(a * 0.35));
            locals.rot.insert("head", Quat::from_rotation_y(a * 0.65));
            fk(wearer, &locals)
        })
        .collect()
}

/// The frames of a compiled motion clip (`tametsume-clip-1`, trimmed to the bones used here).
pub fn clip_poses(wearer: &Wearer, clip: &Value) -> Vec<Poses> {
    let names: Vec<&str> = clip["bones"].as_array().map(|b| b.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let quat = |v: &Value| Quat::from_xyzw(v[0].as_f64().unwrap_or(0.0) as f32, v[1].as_f64().unwrap_or(0.0) as f32, v[2].as_f64().unwrap_or(0.0) as f32, v[3].as_f64().unwrap_or(1.0) as f32);
    let frames = clip["rotations"].as_array().cloned().unwrap_or_default();
    let hips = clip["hips"].as_array().cloned().unwrap_or_default();
    frames
        .iter()
        .enumerate()
        .map(|(f, row)| {
            let q = |name: &str| names.iter().position(|n| *n == name).map_or(Quat::IDENTITY, |i| quat(&row[i]));
            let mut locals = Locals::default();
            let h = &hips[f];
            locals.hips = Vec3::new(h[0].as_f64().unwrap_or(0.0) as f32, h[1].as_f64().unwrap_or(0.0) as f32, h[2].as_f64().unwrap_or(0.0) as f32);
            locals.rot.insert("hips", q("J_Bip_C_Hips"));
            locals.rot.insert("spine", q("J_Bip_C_Spine"));
            // The harness's skeleton has no upper chest or shoulders: they fold into the next bone.
            locals.rot.insert("chest", q("J_Bip_C_Chest") * q("J_Bip_C_UpperChest"));
            locals.rot.insert("neck", q("J_Bip_C_Neck"));
            locals.rot.insert("head", q("J_Bip_C_Head"));
            locals.rot.insert("leftUpperArm", q("J_Bip_L_Shoulder") * q("J_Bip_L_UpperArm"));
            locals.rot.insert("rightUpperArm", q("J_Bip_R_Shoulder") * q("J_Bip_R_UpperArm"));
            fk(wearer, &locals)
        })
        .collect()
}

pub struct SpringChain {
    pub name: String,
    pub group: String,
    /// Rest positions of the joints in the model, root first.
    pub joints: Vec<Vec3>,
    pub stiffness: f32,
    pub drag: f32,
    pub gravity: f32,
    pub hit: f32,
}

pub struct Collider {
    pub bone: String,
    pub centre: Vec3,
    pub radius: f32,
}

pub struct Rig {
    pub chains: Vec<SpringChain>,
    pub colliders: Vec<Collider>,
    pub scale: f32,
}

impl Rig {
    /// Read the chains and sphere colliders the harness wrote into `meta.springs`.
    pub fn from_meta(meta: &Value, wearer: &Wearer) -> Option<Rig> {
        let springs = meta.get("springs")?;
        let vec = |v: &Value| Vec3::new(v[0].as_f64().unwrap_or(0.0) as f32, v[1].as_f64().unwrap_or(0.0) as f32, v[2].as_f64().unwrap_or(0.0) as f32);
        let num = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        let chains = springs["chains"]
            .as_array()?
            .iter()
            .map(|c| SpringChain {
                name: c["name"].as_str().unwrap_or("?").to_string(),
                group: c["group"].as_str().unwrap_or("?").to_string(),
                joints: c["joints"].as_array().map(|j| j.iter().map(vec).collect()).unwrap_or_default(),
                stiffness: num(&c["stiffness"]),
                drag: num(&c["drag"]),
                gravity: num(&c["gravity"]),
                hit: num(&c["hit_radius"]),
            })
            .collect();
        let colliders = springs["colliders"]
            .as_array()?
            .iter()
            .map(|c| {
                let bone = c["bone"].as_str().unwrap_or("head").to_string();
                let rest = wearer.joint(&bone).unwrap_or(Vec3::ZERO);
                Collider { centre: rest + vec(&c["offset"]), radius: num(&c["radius"]), bone }
            })
            .collect();
        Some(Rig { chains, colliders, scale: num(&springs["scale"]).max(0.1) })
    }
}

/// Joint positions in the world, per frame, per chain.
pub struct Run {
    pub frames: Vec<Vec<Vec<Vec3>>>,
    /// The positions the same joints would have if the hair were rigid with the head.
    pub rigid: Vec<Vec<Vec<Vec3>>>,
    pub dt: f32,
}

fn limited(from: Vec3, to: Vec3, length: f32) -> Vec3 {
    from + (to - from).normalize_or(Vec3::NEG_Y) * length
}

/// A pose a fraction `t` of the way from `a` to `b`.
fn between(a: &Poses, b: &Poses, t: f32) -> Poses {
    a.iter().map(|(&name, pa)| (name, Pose { rot: pa.rot.slerp(b[name].rot, t), origin: pa.origin.lerp(b[name].origin, t), rest: pa.rest })).collect()
}

/// Each frame is run as `SUBSTEPS` steps with the body moved in between, so that a collider
/// that moves fast does not jump over a joint.
pub const SUBSTEPS: usize = 4;

pub fn simulate(rig: &Rig, poses: &[Poses], fps: f32) -> Run {
    let dt = 1.0 / fps / SUBSTEPS as f32;
    let mut now: Vec<Vec<Vec3>> = rig.chains.iter().map(|c| c.joints.iter().map(|&p| poses[0]["head"].apply(p)).collect()).collect();
    let mut before = now.clone();
    let mut frames = Vec::new();
    let mut rigid = Vec::new();
    for f in 0..poses.len() {
        for sub in 1..=SUBSTEPS {
            let pose = if f == 0 { poses[0].clone() } else { between(&poses[f - 1], &poses[f], sub as f32 / SUBSTEPS as f32) };
            let h = pose["head"];
            let spheres: Vec<(Vec3, f32)> = rig.colliders.iter().map(|c| (pose.get(c.bone.as_str()).map_or(c.centre, |p| p.apply(c.centre)), c.radius)).collect();
            for (k, chain) in rig.chains.iter().enumerate() {
                let n = chain.joints.len();
                before[k][0] = now[k][0];
                now[k][0] = h.apply(chain.joints[0]);
                let mut parent_rot = h.rot;
                for i in 1..n {
                    let rest_dir = (chain.joints[i] - chain.joints[i - 1]).normalize_or(Vec3::NEG_Y);
                    let length = chain.joints[i].distance(chain.joints[i - 1]);
                    let root = now[k][i - 1];
                    let tail = now[k][i];
                    // The damping and the pull are per frame in the rule; per step here.
                    let mut next = tail
                        + (tail - before[k][i]) * (1.0 - chain.drag).powf(1.0 / SUBSTEPS as f32)
                        + parent_rot * rest_dir * (chain.stiffness * dt * rig.scale)
                        + Vec3::NEG_Y * (chain.gravity * dt * rig.scale);
                    next = limited(root, next, length);
                    for &(centre, radius) in &spheres {
                        let reach = radius + chain.hit;
                        let d = next - centre;
                        if d.length() < reach {
                            next = centre + d.normalize_or(Vec3::Z) * reach;
                            next = limited(root, next, length);
                        }
                    }
                    parent_rot = Quat::from_rotation_arc(parent_rot * rest_dir, (next - root).normalize_or(rest_dir)) * parent_rot;
                    before[k][i] = tail;
                    now[k][i] = next;
                }
            }
        }
        let h = poses[f]["head"];
        rigid.push(rig.chains.iter().map(|c| c.joints.iter().map(|&p| h.apply(p)).collect()).collect());
        frames.push(now.clone());
    }
    Run { frames, rigid, dt: 1.0 / fps }
}

/// What the run shows, in numbers.
#[derive(Debug, Default, Clone)]
pub struct Sway {
    /// Deepest a point of a chain went into a collider sphere, millimetres.
    pub into_body_mm: f32,
    /// Pairs of locks whose order along the way between them swapped while close.
    pub crossings: usize,
    pub crossing: Option<(String, String)>,
    /// The speed still left at the end, as a share of the fastest the joints went.
    pub residual: f32,
    /// A joint that stretched away from its root, or a number that is not one.
    pub exploded: bool,
    /// The middle chain's greatest distance from the rigid pose, as a share of its length.
    pub motion: f32,
}

fn closest(a0: Vec3, a1: Vec3, b0: Vec3, b1: Vec3) -> (Vec3, f32) {
    // Closest points of two segments (Ericson).
    let (d1, d2, r) = (a1 - a0, b1 - b0, a0 - b0);
    let (a, e, f) = (d1.length_squared(), d2.length_squared(), d2.dot(r));
    let (s, t);
    if a < 1e-12 && e < 1e-12 {
        return (b0 - a0, (b0 - a0).length());
    }
    if a < 1e-12 {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e < 1e-12 {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let mut s0 = if denom > 1e-12 { ((b * f - c * e) / denom).clamp(0.0, 1.0) } else { 0.0 };
            let mut t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / a).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    let v = (b0 + d2 * t) - (a0 + d1 * s);
    (v, v.length())
}

/// Measure a run against the spheres `rig` carries (a run made without colliders is measured
/// against the rig that has them).
pub fn measure(rig: &Rig, poses: &[Poses], run: &Run) -> Sway {
    let mut sway = Sway::default();
    let mut peak_speed = 1e-9f32;
    let mut motions: Vec<f32> = Vec::new();
    let mut moved = vec![0.0f32; rig.chains.len()];
    // Pairs of segments close at rest: (chain a, segment, chain b, segment, rest direction).
    let mut pairs = Vec::new();
    let rest = &run.rigid[0];
    for a in 0..rig.chains.len() {
        for b in a + 1..rig.chains.len() {
            for i in 0..rest[a].len() - 1 {
                for j in 0..rest[b].len() - 1 {
                    let (v, d) = closest(rest[a][i], rest[a][i + 1], rest[b][j], rest[b][j + 1]);
                    let reach = rig.chains[a].hit + rig.chains[b].hit;
                    if d > reach && d < 0.12 && i > 0 && j > 0 {
                        pairs.push((a, i, b, j, v.normalize_or(Vec3::X), reach));
                    }
                }
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut frames_crossed: std::collections::BTreeMap<(usize, usize), usize> = std::collections::BTreeMap::new();
    for (f, frame) in run.frames.iter().enumerate() {
        let spheres: Vec<(Vec3, f32)> = rig.colliders.iter().map(|c| (poses[f].get(c.bone.as_str()).map_or(c.centre, |p| p.apply(c.centre)), c.radius)).collect();
        for (k, chain) in frame.iter().enumerate() {
            let root = chain[0];
            let total: f32 = rig.chains[k].joints.windows(2).map(|w| w[0].distance(w[1])).sum();
            for (i, &p) in chain.iter().enumerate() {
                if !p.is_finite() || p.distance(root) > total * 1.05 + 1e-3 {
                    sway.exploded = true;
                }
                if f > 0 {
                    peak_speed = peak_speed.max((p - run.frames[f - 1][k][i]).length() / run.dt);
                }
                moved[k] = moved[k].max(p.distance(run.rigid[f][k][i]));
            }
            for w in chain.windows(2) {
                for t in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let p = w[0].lerp(w[1], t);
                    for &(c, r) in &spheres {
                        sway.into_body_mm = sway.into_body_mm.max((r - p.distance(c)) * 1000.0);
                    }
                }
            }
        }
        for &(a, i, b, j, was, reach) in &pairs {
            let (v, d) = closest(frame[a][i], frame[a][i + 1], frame[b][j], frame[b][j + 1]);
            if d < reach * 0.6 && v.normalize_or(Vec3::X).dot(was) < -0.2 {
                // A brush for a frame or two is not a crossing; swapped for a tenth of a second or more is.
                let n = frames_crossed.entry((a, b)).or_insert(0);
                *n += 1;
                if *n >= 8 {
                    seen.insert((a, b));
                }
            }
        }
    }
    sway.crossings = seen.len();
    sway.crossing = seen.iter().next().map(|&(a, b)| (rig.chains[a].name.clone(), rig.chains[b].name.clone()));
    if run.frames.len() > 2 {
        let last = run.frames.len() - 1;
        let still = (0..rig.chains.len()).flat_map(|k| (1..run.frames[last][k].len()).map(move |i| (k, i))).map(|(k, i)| (run.frames[last][k][i] - run.frames[last - 1][k][i]).length() / run.dt).fold(0.0, f32::max);
        sway.residual = still / peak_speed;
    }
    for (k, chain) in rig.chains.iter().enumerate() {
        let length: f32 = chain.joints.windows(2).map(|w| w[0].distance(w[1])).sum();
        // Bangs are short and stiff on purpose: only hair that hangs is asked to swing.
        if length > 0.12 && matches!(chain.group.as_str(), "back" | "tails" | "sides") {
            motions.push(moved[k] / length);
        }
    }
    motions.sort_by(|a, b| a.total_cmp(b));
    sway.motion = if motions.is_empty() { 1.0 } else { motions[motions.len() / 2] };
    sway
}

pub const BODY_LIMIT_MM: f32 = 8.0;
pub const RESIDUAL_LIMIT: f32 = 0.05;
pub const MOTION_LEAST: f32 = 0.04;

/// What the numbers say.
pub fn issues(s: &Sway) -> Vec<Issue> {
    let mut out = Vec::new();
    if s.into_body_mm > BODY_LIMIT_MM {
        out.push(Issue { level: "error", code: "hair_in_body", message: format!("swinging hair goes {:.0} mm into the head, neck, shoulders or chest: move the chain away from the body, raise hit_radius, or make it stiffer", s.into_body_mm) });
    }
    if s.crossings > 0 {
        let (a, b) = s.crossing.clone().unwrap_or_default();
        out.push(Issue { level: "warning", code: "locks_cross", message: format!("{} pair(s) of locks pass through each other while swinging, first `{a}` and `{b}`: give them the same stiffness, drag and gravity, or space them further apart", s.crossings) });
    }
    if s.exploded || s.residual > RESIDUAL_LIMIT {
        out.push(Issue { level: "error", code: "spring_unstable", message: format!("the springs do not settle: {:.0}% of the peak speed is left at the end{}; lower stiffness, raise drag (0 to 1)", s.residual * 100.0, if s.exploded { ", and a joint stretched away" } else { "" }) });
    }
    if s.motion < MOTION_LEAST {
        out.push(Issue { level: "warning", code: "hair_stiff", message: format!("hanging hair moves only {:.1}% of its length from the rigid pose in a head turn: it will not read as sway; lower stiffness or raise gravity", s.motion * 100.0) });
    }
    out
}

/// The build-time check: a head turn, on this body.
pub fn sway_checks(part: &mut Part, wearer: &Wearer) {
    let Some(rig) = Rig::from_meta(&part.meta, wearer) else { return };
    if rig.chains.is_empty() {
        return;
    }
    let poses = head_turn(wearer, 70.0);
    let run = simulate(&rig, &poses, 60.0);
    let sway = measure(&rig, &poses, &run);
    part.metrics["sway"] = serde_json::json!({
        "into_body_mm": (sway.into_body_mm * 10.0).round() / 10.0,
        "crossings": sway.crossings,
        "residual": (sway.residual * 1000.0).round() / 1000.0,
        "motion": (sway.motion * 1000.0).round() / 1000.0,
        "chains": rig.chains.len(),
    });
    part.issues.extend(issues(&sway));
}

/// The part as it looks in one frame: each vertex skinned to the bones it is weighted to (head,
/// neck, chest) and moved by the chains it follows, by how far each joint has moved from where
/// the head's own motion would carry it.
pub fn deform(part: &Part, rig: &Rig, poses: &Poses, joints: &[Vec<Vec3>]) -> Part {
    let names = ["hips", "spine", "chest", "neck", "head"];
    let bone_names: Vec<&str> = crate::BONES.iter().map(|b| b.0).collect();
    let mut out = Part { pieces: part.pieces.clone(), ..Part::default() };
    let head = poses["head"];
    // How far each joint is from where the head would put it, in the head's own frame.
    let offsets: Vec<Vec<Vec3>> = rig.chains.iter().enumerate().map(|(k, c)| c.joints.iter().enumerate().map(|(i, &rest)| head.rot.inverse() * (joints[k][i] - head.apply(rest))).collect()).collect();
    let springs = &part.meta["springs"]["vertices"];
    for piece in &mut out.pieces {
        let rows: Vec<&Value> = springs[&piece.name].as_array().map(|r| r.iter().collect()).unwrap_or_default();
        for (v, p) in piece.positions.iter_mut().enumerate() {
            let mut at = *p;
            for row in rows.iter().filter(|r| r[0].as_u64() == Some(v as u64)) {
                let (chain, s, w) = (row[1].as_u64().unwrap_or(0) as usize, row[2].as_f64().unwrap_or(0.0) as f32, row[3].as_f64().unwrap_or(0.0) as f32);
                let (i, t) = ((s.floor() as usize).min(offsets[chain].len() - 1), s - s.floor());
                let j = (i + 1).min(offsets[chain].len() - 1);
                at += offsets[chain][i].lerp(offsets[chain][j], t) * w;
            }
            let skin = piece.weights.get(v).copied().unwrap_or([(piece.bone as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
            let mut moved = Vec3::ZERO;
            for (bone, w) in skin {
                if w <= 0.0 {
                    continue;
                }
                let name = bone_names[bone as usize];
                moved += match poses.get(name) {
                    Some(pose) if names.contains(&name) || name.ends_with("Arm") => pose.apply(at) * w,
                    _ => at * w,
                };
            }
            *p = moved;
        }
    }
    out
}
