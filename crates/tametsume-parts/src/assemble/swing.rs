//! Bones of the model's own that the motion tool's clips do not turn: a scabbard hung from the
//! belt or from cords. A game swings them as VRM 0.x spring bones; this does the same for the
//! sheets, the film and the checks, so what is judged is what the game shows. The step is the
//! VRM spring bone's (inertia, a pull back toward the bone's own direction, gravity, length kept),
//! with the colliders met along the whole length rather than only at the end, and the floor.

use super::body::{self, COUNT};
use super::pose::{Clip, Pose, forward};
use super::vrm::Loaded;
use super::Surface;
use glam::{Quat, Vec3, vec3};
use serde_json::{Value, json};

/// The share of a scabbard's length from the mouth that the belt or cords hold against the hip.
const HELD: f32 = 0.1;

/// A spring bone's settings, in the VRM 0.x spring bone's own units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f32,
    pub gravity: f32,
    pub drag: f32,
    /// How thick the swinging thing is, for the colliders.
    pub radius: f32,
}

impl Spring {
    /// Through the belt a scabbard is held firmly and only sways; from cords it hangs and swings.
    pub fn carried(carry: &str) -> Spring {
        if carry == "cords" {
            Spring { stiffness: 1.2, gravity: 1.0, drag: 0.3, radius: 0.025 }
        } else {
            Spring { stiffness: 6.0, gravity: 0.6, drag: 0.5, radius: 0.025 }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({ "stiffness": self.stiffness, "gravity": self.gravity, "drag": self.drag, "radius": self.radius })
    }
}

/// A sphere riding a bone: `offset` from the bone's joint in its rest frame.
#[derive(Clone, Copy, Debug)]
pub struct Collider {
    pub bone: usize,
    pub offset: Vec3,
    pub radius: f32,
}

/// Spheres down each thigh and shin, as thick as the body's skin there.
pub fn leg_colliders(joints: &[Vec3; COUNT], body: &Surface) -> Vec<Collider> {
    let mut out = Vec::new();
    for side in 0..2 {
        let (upper, lower, foot) = (body::L_UPPER_LEG + 4 * side, body::L_LOWER_LEG + 4 * side, body::L_FOOT + 4 * side);
        for (bone, from, to) in [(upper, joints[upper], joints[lower]), (lower, joints[lower], joints[foot])] {
            let along = to - from;
            // The skin's distance from the bone, for vertices that bone mostly carries.
            let mut reach: Vec<f32> = body
                .positions
                .iter()
                .zip(body.joints.iter().zip(&body.weights))
                .filter(|(_, (j, w))| j[0] as usize == bone && w[0] > 0.6)
                .map(|(p, _)| {
                    let t = ((*p - from).dot(along) / along.length_squared()).clamp(0.0, 1.0);
                    p.distance(from + along * t)
                })
                .collect();
            reach.sort_by(f32::total_cmp);
            let radius = reach.get(reach.len() / 2).copied().unwrap_or(0.06).clamp(0.03, 0.1);
            // The top of the thigh is the hip, where a scabbard's mouth rightly sits.
            for t in [0.4, 0.65, 0.9] {
                out.push(Collider { bone, offset: along * t, radius });
            }
        }
    }
    out
}

/// A swinging bone as read back from the file.
#[derive(Clone, Debug)]
pub struct Swinging {
    pub name: String,
    pub parent: usize,
    pub at: Vec3,
    pub end: Vec3,
    pub spring: Spring,
    pub colliders: Vec<Collider>,
    /// The swinging bone it hangs from, down a chain (hair); `parent` is then the chain root's.
    pub after: Option<usize>,
    /// On a chain's root written by assemble: the hair part's own settings for its simulation.
    pub hang: Value,
}

impl Swinging {
    /// A joint of a hanging chain (hair, a hem) rather than a scabbard on a belt or cords.
    pub fn in_chain(&self) -> bool {
        !self.name.contains("Scabbard")
    }
}

/// Where a swinging bone's mouth is in a frame, and the way it would point held rigidly.
fn rigid(s: &Swinging, rest: &[Vec3; COUNT], pose: &Pose) -> (Vec3, Vec3) {
    let turn = pose.rotation[s.parent];
    let at = pose.position[s.parent] + turn * (s.at - rest[s.parent]);
    (at, turn * (s.end - s.at).normalize_or(Vec3::NEG_Y))
}

/// The point of segment `a`..`b` nearest `c`, as the share of the way along.
fn nearest(a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let d = b - a;
    ((c - a).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0)
}

/// The end `next` of a bone `length` long from `at`, lifted to `low` above the floor if it is
/// under it: same heading, steeper or shallower to just touch.
fn above_floor(at: Vec3, next: Vec3, length: f32, low: f32) -> Vec3 {
    let drop = low - at.y;
    if next.y >= low || drop.abs() >= length {
        return next;
    }
    let flat = vec3(next.x - at.x, 0.0, next.z - at.z).normalize_or(Vec3::Z);
    at + flat * (length * length - drop * drop).sqrt() + Vec3::Y * drop
}

/// Each swinging bone's turn away from riding its parent rigidly, per frame (`[bone][frame]`).
pub fn track(l: &Loaded, clip: &Clip) -> Vec<Vec<Quat>> {
    let Some(rest) = l.rest() else { return Vec::new() };
    let poses: Vec<Pose> = (0..clip.rotations.len()).map(|f| forward(&rest, clip, f)).collect();
    let mut out: Vec<Vec<Quat>> = l.swinging.iter().map(|s| if s.in_chain() { Vec::new() } else { swing_one(s, &rest, &poses, clip) }).collect();
    let chained: Vec<usize> = (0..l.swinging.len()).filter(|&k| l.swinging[k].in_chain()).collect();
    if !chained.is_empty() {
        for (k, track) in chained.iter().zip(swing_chains(&l.swinging, &chained, &rest, &poses, clip)) {
            out[*k] = track;
        }
    }
    out
}

/// Where each chain joint starts in a frame, held rigidly on its body bone, and the way it points.
fn rigid_all(all: &[Swinging], rest: &[Vec3; COUNT], pose: &Pose) -> Vec<(Vec3, Vec3)> {
    all.iter().map(|s| rigid(s, rest, pose)).collect()
}

/// Where each swinging bone's joint is once the chains above it have swung (`turns`, this frame).
fn swung_starts(all: &[Swinging], rigid: &[(Vec3, Vec3)], turns: &[Quat]) -> Vec<Vec3> {
    let mut at: Vec<Vec3> = rigid.iter().map(|r| r.0).collect();
    for k in 0..all.len() {
        if let Some(j) = all[k].after.filter(|&j| j < k) {
            at[k] = at[j] + turns.get(j).copied().unwrap_or(Quat::IDENTITY) * (rigid[k].0 - rigid[j].0);
        }
    }
    at
}

/// Hanging chains (hair from the head, a hem from the hips) swung by the hair part's own simulation (`hair::sim`: the VRM spring
/// rule in substeps, the pull carrying the weight the hair was styled under, a cone round its rest
/// direction, capsules with friction, neighbouring locks tied), so the dressed model's hair moves
/// as the hair part's checks saw it. Per bone of `members`, its turn per frame away from riding its
/// body bone rigidly.
fn swing_chains(all: &[Swinging], members: &[usize], rest: &[Vec3; COUNT], poses: &[Pose], clip: &Clip) -> Vec<Vec<Quat>> {
    let fps = clip.fps;
    use crate::hair::sim;
    // Each chain: its bones root first.
    let mut chains: Vec<Vec<usize>> = Vec::new();
    for &k in members {
        match all[k].after.and_then(|j| chains.iter_mut().find(|c| c.last() == Some(&j))) {
            Some(c) => c.push(k),
            None => chains.push(vec![k]),
        }
    }
    // The bones the chains hang from and meet: the hair's, and the legs a hem swings off.
    const LEGS: [&str; 6] = ["leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg", "leftFoot", "rightFoot"];
    let names: Vec<&'static str> = sim::BONES.iter().map(|b| b.0).chain(LEGS).collect();
    let bone_name = |b: usize| names.iter().copied().find(|n| crate::assemble::bone_index(n) == b);
    let number = |v: &Value, or: f32| v.as_f64().map_or(or, |x| x as f32);
    let mut out = vec![Vec::new(); all.len()];
    // The simulation hangs every chain from `head`: a hem's chains run on their own, with the
    // hips standing in for it.
    let mut parents: Vec<usize> = chains.iter().map(|c| all[c[0]].parent).collect();
    parents.sort_unstable();
    parents.dedup();
    for parent in parents {
        let mine: Vec<&Vec<usize>> = chains.iter().filter(|c| all[c[0]].parent == parent).collect();
        let mut colliders: Vec<sim::Collider> = Vec::new();
        let mut scale = 1.0f32;
        let springs: Vec<sim::SpringChain> = mine
            .iter()
            .map(|c| {
                let root = &all[c[0]];
                let hang = &root.hang;
                if !hang.is_null() {
                    scale = number(&hang["scale"], 1.0);
                }
                for col in &root.colliders {
                    let Some(bone) = bone_name(col.bone) else { continue };
                    let centre = rest[col.bone] + col.offset;
                    if !colliders.iter().any(|o| o.bone == bone && o.centre.distance(centre) < 1e-5) {
                        colliders.push(sim::Collider { bone: bone.to_string(), centre, tail: centre, radius: col.radius });
                    }
                }
                let mut joints: Vec<Vec3> = c.iter().map(|&k| all[k].at).collect();
                joints.push(all[*c.last().unwrap()].end);
                // A chain read from a file without the part's settings: VRM 0.x's own values, unscaled.
                let unscaled = if hang.is_null() { 1.0 } else { scale.max(0.1) };
                sim::SpringChain {
                    name: hang["name"].as_str().unwrap_or(&root.name).to_string(),
                    group: hang["group"].as_str().unwrap_or("hair").to_string(),
                    joints,
                    stiffness: number(&hang["stiffness"], root.spring.stiffness / unscaled),
                    drag: number(&hang["drag"], root.spring.drag),
                    gravity: number(&hang["gravity"], root.spring.gravity / unscaled),
                    hit: number(&hang["hit_radius"], root.spring.radius),
                    angle: number(&hang["angle_limit_deg"], 55.0).to_radians(),
                    inertia: number(&hang["inertia"], 1.0),
                    falloff: number(&hang["falloff"], 0.0),
                }
            })
            .collect();
        let mut rig = sim::Rig { chains: springs, colliders, scale, links: Vec::new() };
        rig.tie_neighbours();
        let frames: Vec<sim::Poses> = poses
            .iter()
            .map(|p| {
                let at = |b: usize| sim::Pose { rot: p.rotation[b], origin: p.position[b], rest: rest[b] };
                let mut map: sim::Poses = names.iter().map(|&name| (name, at(crate::assemble::bone_index(name)))).collect();
                map.insert("head", at(parent));
                map
            })
            .collect();
        // Each hit's throw as its stop ends: a hem's chains take the cloth's, the hair the hair's.
        let push = |group: &str, t: f32| super::pose::push_on(clip, if group.starts_with("hem_") { "cloth" } else { "hair" }, t);
        let run = sim::simulate_pushed(&rig, &frames, fps, &push);
        for (f, pose) in poses.iter().enumerate() {
            for (c, bones) in mine.iter().enumerate() {
                for (i, &k) in bones.iter().enumerate() {
                    let (_, rigid_dir) = rigid(&all[k], rest, pose);
                    let swung = run.frames.get(f).and_then(|fr| fr.get(c)).map(|j| (j[i + 1] - j[i]).normalize_or(rigid_dir)).unwrap_or(rigid_dir);
                    out[k].push(Quat::from_rotation_arc(rigid_dir, swung));
                }
            }
        }
    }
    members.iter().map(|&k| std::mem::take(&mut out[k])).collect()
}

fn swing_one(s: &Swinging, rest: &[Vec3; COUNT], poses: &[Pose], clip: &Clip) -> Vec<Quat> {
    let fps = clip.fps;
    let length = s.at.distance(s.end);
    let dt = 1.0 / fps.max(1.0);
    let (at, axis) = rigid(s, rest, &poses[0]);
    let (mut tail, mut before) = (at + axis * length, at + axis * length);
    // Each hit's throw as its stop ends, as the game adds it to the scabbard's spring.
    let step = |pose: &Pose, push: Vec3, tail: &mut Vec3, before: &mut Vec3| -> Quat {
        let (at, axis) = rigid(s, rest, pose);
        // A leg that meets it shoulders it aside, to the outside, where it can fall back down,
        // rather than lifting it along the leg.
        let outward = pose.rotation[s.parent] * Vec3::X * s.at.x.signum();
        let mut next = *tail + (*tail - *before) * (1.0 - s.spring.drag) + axis * (s.spring.stiffness * dt) + Vec3::NEG_Y * (s.spring.gravity * dt) + push * dt;
        // No further than 75 degrees from its own way: belts and cords hold it to that.
        let now = (next - at).normalize_or(axis);
        let off = now.angle_between(axis);
        let limit = 75f32.to_radians();
        let now = if off > limit { Quat::from_rotation_arc(axis, now).slerp(Quat::IDENTITY, 1.0 - limit / off) * axis } else { now };
        next = at + now * length;
        for _ in 0..4 {
            for c in &s.colliders {
                let centre = pose.position[c.bone] + pose.rotation[c.bone] * c.offset;
                let t = nearest(at, next, centre);
                let point = at + (next - at) * t;
                let gap = point.distance(centre) - c.radius - s.spring.radius;
                // Near the mouth the belt or cords hold it against the hip; past that it gives way.
                if gap < 0.0 && t > HELD {
                    let away = (point - centre).normalize_or((next - centre).normalize_or(Vec3::Z));
                    next += (away + outward * 0.8).normalize_or(away) * (-gap / t);
                    next = at + (next - at).normalize_or(axis) * length;
                }
            }
            // Never in toward the seat past where it hangs at rest: the body is there.
            let now = (next - at).normalize_or(axis);
            let least = axis.dot(outward).min(0.05);
            if now.dot(outward) < least {
                next = at + (now + outward * (least - now.dot(outward))).normalize_or(axis) * length;
            }
            next = above_floor(at, next, length, s.spring.radius + 0.01);
        }
        let now = (next - at).normalize_or(axis);
        *before = *tail;
        *tail = next;
        Quat::from_rotation_arc(axis, now)
    };
    // Settle on the first pose, as a game's would by the time it is drawn.
    for _ in 0..90 {
        step(&poses[0], Vec3::ZERO, &mut tail, &mut before);
    }
    poses.iter().enumerate().map(|(f, p)| step(p, super::pose::push_on(clip, "scabbard", f as f32 / fps), &mut tail, &mut before)).collect()
}

/// Turn the meshes that ride a swinging bone by that bone's swing in this frame (`turns[bone]`).
pub fn apply(l: &Loaded, rest: &[Vec3; COUNT], pose: &Pose, turns: &[Quat], meshes: &mut [(Vec<Vec3>, Vec<Vec3>)]) {
    // Vertices that follow chains, each by its share in the joints it follows.
    if l.meshes.iter().any(|m| !m.follows.is_empty()) && turns.len() == l.swinging.len() {
        let rigid = rigid_all(&l.swinging, rest, pose);
        let starts = swung_starts(&l.swinging, &rigid, turns);
        for (mesh, (positions, normals)) in l.meshes.iter().zip(meshes.iter_mut()) {
            for ((follows, p), n) in mesh.follows.iter().zip(positions.iter_mut()).zip(normals.iter_mut()) {
                let (mut moved, mut turned) = (Vec3::ZERO, Vec3::ZERO);
                for &(k, w) in follows {
                    moved += (starts[k] + turns[k] * (*p - rigid[k].0) - *p) * w;
                    turned += (turns[k] * *n - *n) * w;
                }
                *p += moved;
                *n = (*n + turned).normalize_or(*n);
            }
        }
    }
    for (mesh, (positions, normals)) in l.meshes.iter().zip(meshes.iter_mut()) {
        let Some(k) = mesh.swing else { continue };
        let (Some(s), Some(&q)) = (l.swinging.get(k), turns.get(k)) else { continue };
        let (at, _) = rigid(s, rest, pose);
        for p in positions.iter_mut() {
            *p = at + q * (*p - at);
        }
        for n in normals.iter_mut() {
            *n = q * *n;
        }
    }
}

/// How each swinging bone fared through a clip: the most it swung, how near it came to the legs
/// (negative: into them) and to the floor.
pub fn measures(l: &Loaded, clip: &Clip, turns: &[Vec<Quat>]) -> Value {
    let Some(rest) = l.rest() else { return json!(null) };
    let list: Vec<Value> = l
        .swinging
        .iter()
        .zip(turns)
        .filter(|(s, _)| !s.in_chain())
        .map(|(s, track)| {
            let length = s.at.distance(s.end);
            let (mut swung, mut legs, mut floor) = ((0.0f32, 0usize), (f32::MAX, 0usize), (f32::MAX, 0usize));
            for (f, q) in track.iter().enumerate() {
                let pose = forward(&rest, clip, f);
                let (at, axis) = rigid(s, &rest, &pose);
                let end = at + *q * axis * length;
                let angle = q.angle_between(Quat::IDENTITY).to_degrees();
                if angle > swung.0 {
                    swung = (angle, f);
                }
                for c in &s.colliders {
                    let centre = pose.position[c.bone] + pose.rotation[c.bone] * c.offset;
                    let t = nearest(at, end, centre);
                    let point = at + (end - at) * t;
                    let gap = point.distance(centre) - c.radius - s.spring.radius;
                    if t > HELD && gap < legs.0 {
                        legs = (gap, f);
                    }
                }
                if end.y < floor.0 {
                    floor = (end.y, f);
                }
            }
            json!({
                "bone": s.name,
                "swing_max_deg": { "degrees": swung.0.round(), "frame": swung.1 },
                "leg_clearance_cm": { "cm": (legs.0 * 1000.0).round() / 10.0, "frame": legs.1 },
                "lowest_end_cm": { "cm": (floor.0 * 1000.0).round() / 10.0, "frame": floor.1 },
            })
        })
        .collect();
    json!(list)
}
