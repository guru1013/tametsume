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
const HELD: f32 = 0.2;

fn held(c: &Collider) -> f32 {
    if c.bone == body::HIPS { 0.05 } else { HELD }
}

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
            Spring { stiffness: 0.7, gravity: 0.5, drag: 0.3, radius: 0.025 }
        } else {
            Spring { stiffness: 1.6, gravity: 0.4, drag: 0.4, radius: 0.025 }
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

/// Spheres down each thigh and shin, as thick as the body's skin there, and one in each side
/// of the seat.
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
        // The seat, which the upper part of a scabbard lies against.
        let hip = joints[upper];
        let seat: Vec<Vec3> = body
            .positions
            .iter()
            .copied()
            .filter(|p| p.z > hip.z + 0.03 && p.x * hip.x > 0.0 && p.x.abs() > 0.02 && p.y > hip.y - 0.12 && p.y < hip.y + 0.04)
            .collect();
        if seat.len() > 8 {
            let surface = seat.iter().copied().sum::<Vec3>() / seat.len() as f32;
            let centre = (surface + vec3(hip.x, surface.y, hip.z)) / 2.0;
            let mut reach: Vec<f32> = seat.iter().map(|p| p.distance(centre)).collect();
            reach.sort_by(f32::total_cmp);
            let radius = reach[reach.len() / 2].clamp(0.03, 0.1);
            out.push(Collider { bone: body::HIPS, offset: centre - joints[body::HIPS], radius });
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
    l.swinging.iter().map(|s| swing_one(s, &rest, &poses, clip.fps)).collect()
}

fn swing_one(s: &Swinging, rest: &[Vec3; COUNT], poses: &[Pose], fps: f32) -> Vec<Quat> {
    let length = s.at.distance(s.end);
    let dt = 1.0 / fps.max(1.0);
    let (at, axis) = rigid(s, rest, &poses[0]);
    let (mut tail, mut before) = (at + axis * length, at + axis * length);
    let step = |pose: &Pose, tail: &mut Vec3, before: &mut Vec3| -> Quat {
        let (at, axis) = rigid(s, rest, pose);
        // A leg that meets it shoulders it aside, to the outside, where it can fall back down,
        // rather than lifting it along the leg.
        let outward = pose.rotation[s.parent] * Vec3::X * s.at.x.signum();
        let mut next = *tail + (*tail - *before) * (1.0 - s.spring.drag) + axis * (s.spring.stiffness * dt) + Vec3::NEG_Y * (s.spring.gravity * dt);
        next = at + (next - at).normalize_or(axis) * length;
        for _ in 0..4 {
            for c in &s.colliders {
                let centre = pose.position[c.bone] + pose.rotation[c.bone] * c.offset;
                let t = nearest(at, next, centre);
                let point = at + (next - at) * t;
                let gap = point.distance(centre) - c.radius - s.spring.radius;
                // Near the mouth the belt or cords hold it against the hip; past that it gives way
                // to the legs. The seat it lies against all along.
                if gap < 0.0 && t > held(c) {
                    let away = (point - centre).normalize_or((next - centre).normalize_or(Vec3::Z));
                    let away = if c.bone == body::HIPS { away } else { (away + outward * 0.8).normalize_or(away) };
                    next += away * (-gap / t.max(HELD));
                    next = at + (next - at).normalize_or(axis) * length;
                }
            }
            next = above_floor(at, next, length, s.spring.radius + 0.01);
        }
        // No further than 75 degrees from its own way: belts and cords hold it to that.
        let now = (next - at).normalize_or(axis);
        let off = now.angle_between(axis);
        let limit = 75f32.to_radians();
        let now = if off > limit { Quat::from_rotation_arc(axis, now).slerp(Quat::IDENTITY, 1.0 - limit / off) * axis } else { now };
        // The floor has the last word.
        next = above_floor(at, at + now * length, length, s.spring.radius + 0.01);
        let now = (next - at).normalize_or(axis);
        *before = *tail;
        *tail = next;
        Quat::from_rotation_arc(axis, now)
    };
    // Settle on the first pose, as a game's would by the time it is drawn.
    for _ in 0..90 {
        step(&poses[0], &mut tail, &mut before);
    }
    poses.iter().map(|p| step(p, &mut tail, &mut before)).collect()
}

/// Turn the meshes that ride a swinging bone by that bone's swing in this frame (`turns[bone]`).
pub fn apply(l: &Loaded, rest: &[Vec3; COUNT], pose: &Pose, turns: &[Quat], meshes: &mut [(Vec<Vec3>, Vec<Vec3>)]) {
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
                    if t > held(c) && gap < legs.0 {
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
