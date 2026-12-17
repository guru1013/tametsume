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
pub const BONES: [(&str, &str); 11] = [
    ("hips", ""),
    ("spine", "hips"),
    ("chest", "spine"),
    ("neck", "chest"),
    ("head", "neck"),
    ("leftUpperArm", "chest"),
    ("rightUpperArm", "chest"),
    ("leftLowerArm", "leftUpperArm"),
    ("rightLowerArm", "rightUpperArm"),
    ("leftHand", "leftLowerArm"),
    ("rightHand", "rightLowerArm"),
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

    /// The point of the rest pose that is at `p` now.
    pub fn unapply(&self, p: Vec3) -> Vec3 {
        self.rest + self.rot.inverse() * (p - self.origin)
    }
}

pub type Poses = BTreeMap<&'static str, Pose>;

/// A body pose: the hips' move from rest and every bone's rotation from rest, local to its parent.
#[derive(Clone, Default)]
pub struct Locals {
    pub hips: Vec3,
    pub rot: BTreeMap<&'static str, Quat>,
}

/// The arms of the mannequin hang at its sides; a clip's rotations are made against the arms
/// out in a T. This turns the hanging arm's geometry back into the T the clip speaks of.
fn arm_fix(wearer: &Wearer, bone: &str) -> Quat {
    let child = match bone {
        "leftUpperArm" => "leftLowerArm",
        "rightUpperArm" => "rightLowerArm",
        "leftLowerArm" => "leftHand",
        "rightLowerArm" => "rightHand",
        "leftHand" => "leftHand",
        "rightHand" => "rightHand",
        _ => return Quat::IDENTITY,
    };
    let (from, to) = match bone {
        "leftHand" => (wearer.joint("leftLowerArm"), wearer.joint("leftHand")),
        "rightHand" => (wearer.joint("rightLowerArm"), wearer.joint("rightHand")),
        _ => (wearer.joint(bone), wearer.joint(child)),
    };
    let (Some(from), Some(to)) = (from, to) else { return Quat::IDENTITY };
    let out = if wearer.joint(bone).map_or(1.0, |p| p.x) < 0.0 { Vec3::NEG_X } else { Vec3::X };
    Quat::from_rotation_arc(out, (to - from).normalize_or(out)).inverse()
}

/// Forward kinematics from rest joints of the mannequin.
pub fn fk(wearer: &Wearer, locals: &Locals) -> Poses {
    let mut out = Poses::new();
    let mut turned: BTreeMap<&str, Quat> = BTreeMap::new();
    for (bone, parent) in BONES {
        let rest = wearer.joint(bone).unwrap_or(Vec3::ZERO);
        let local = locals.rot.get(bone).copied().unwrap_or(Quat::IDENTITY);
        // The turn from the rest pose of the clip's skeleton, and the geometry's own, which for an
        // arm that hangs is that turn taken back out.
        let whole = turned.get(parent).map_or(local, |&p| p * local);
        turned.insert(bone, whole);
        let rot = whole * arm_fix(wearer, bone);
        let pose = match out.get(parent) {
            None => Pose { rot, origin: rest + locals.hips, rest },
            Some(p) => Pose { rot, origin: p.origin + p.rot * (rest - p.rest), rest },
        };
        out.insert(bone, pose);
    }
    out
}

/// The body as the mannequin stands, arms hanging at its sides: `Locals::default()` is the T
/// a clip's rotations are made against, which holds the upper arms level under hair that hangs
/// over the shoulders.
pub fn hanging(wearer: &Wearer) -> Locals {
    let mut locals = Locals::default();
    for (upper, lower, hand) in [("leftUpperArm", "leftLowerArm", "leftHand"), ("rightUpperArm", "rightLowerArm", "rightHand")] {
        let (u, l, h) = (arm_fix(wearer, upper), arm_fix(wearer, lower), arm_fix(wearer, hand));
        locals.rot.insert(upper, u.inverse());
        locals.rot.insert(lower, u * l.inverse());
        locals.rot.insert(hand, l * h.inverse());
    }
    locals
}

/// A body that turns its head by `degrees` (about the vertical), holds, and turns back, then
/// stands still, arms hanging: 60 frames a second.
pub fn head_turn(wearer: &Wearer, degrees: f32) -> Vec<Poses> {
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    (0..180)
        .map(|f| {
            let t = f as f32 / 60.0;
            let k = ease((t / 0.3).clamp(0.0, 1.0)) - ease(((t - 0.5) / 0.3).clamp(0.0, 1.0));
            let a = (degrees * k).to_radians();
            let mut locals = hanging(wearer);
            locals.rot.insert("neck", Quat::from_rotation_y(a * 0.35));
            locals.rot.insert("head", Quat::from_rotation_y(a * 0.65));
            fk(wearer, &locals)
        })
        .collect()
}

/// The frames of a compiled motion clip (`tametsume-clip-1`, trimmed to the bones used here),
/// then 90 frames of the last pose held.
pub fn clip_poses(wearer: &Wearer, clip: &Value) -> Vec<Poses> {
    let names: Vec<&str> = clip["bones"].as_array().map(|b| b.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let quat = |v: &Value| Quat::from_xyzw(v[0].as_f64().unwrap_or(0.0) as f32, v[1].as_f64().unwrap_or(0.0) as f32, v[2].as_f64().unwrap_or(0.0) as f32, v[3].as_f64().unwrap_or(1.0) as f32);
    let frames = clip["rotations"].as_array().cloned().unwrap_or_default();
    let hips = clip["hips"].as_array().cloned().unwrap_or_default();
    let mut poses: Vec<Poses> = frames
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
            locals.rot.insert("leftLowerArm", q("J_Bip_L_LowerArm"));
            locals.rot.insert("rightLowerArm", q("J_Bip_R_LowerArm"));
            locals.rot.insert("leftHand", q("J_Bip_L_Hand"));
            locals.rot.insert("rightHand", q("J_Bip_R_Hand"));
            fk(wearer, &locals)
        })
        .collect();
    // The body then stands still for a second and a half: the springs must settle.
    if let Some(last) = poses.last().cloned() {
        poses.extend(std::iter::repeat_n(last, 90));
    }
    poses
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
    /// Widest swing of a segment from its rest direction, radians.
    pub angle: f32,
    /// Share of the head's own acceleration that reaches the chain, 0 to 1.
    pub inertia: f32,
    /// How much softer the tip joint's pull to rest is than the root joint's, 0 to 1.
    pub falloff: f32,
}

/// A soft tie between joint `i` of two neighbouring locks.
#[derive(Clone, Copy, Debug)]
pub struct Link {
    pub a: usize,
    pub b: usize,
    pub i: usize,
    pub rest: f32,
}

/// A capsule on a bone: the segment `centre`-`tail` in the rest pose, and its radius.
pub struct Collider {
    pub bone: String,
    pub centre: Vec3,
    pub tail: Vec3,
    pub radius: f32,
}

/// The nearest point of the segment `a`-`b` to `p`.
pub fn on_segment(a: Vec3, b: Vec3, p: Vec3) -> Vec3 {
    let ab = b - a;
    a + ab * (((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0))
}

/// A little more room than the collider needs, so a joint that is pushed out does not fall back
/// in with the next move of a fast arm.
pub const CONTACT_MARGIN: f32 = 0.004;

/// How much of the sideways slide a contact takes away (UniVRM's capsule colliders have none;
/// hair on cloth does).
pub const FRICTION: f32 = 0.25;

/// The capsules as they stand in a pose: (a, b, radius, bone).
pub fn posed<'a>(rig: &'a Rig, pose: &Poses) -> Vec<(Vec3, Vec3, f32, &'a str)> {
    rig.colliders
        .iter()
        .map(|c| match pose.get(c.bone.as_str()) {
            Some(p) => (p.apply(c.centre), p.apply(c.tail), c.radius, c.bone.as_str()),
            None => (c.centre, c.tail, c.radius, c.bone.as_str()),
        })
        .collect()
}

pub struct Rig {
    pub chains: Vec<SpringChain>,
    pub colliders: Vec<Collider>,
    pub scale: f32,
    pub links: Vec<Link>,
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
                angle: c.get("angle_limit_deg").map_or(55.0, num).to_radians(),
                inertia: c.get("inertia").map_or(1.0, num),
                falloff: c.get("falloff").map_or(0.0, num),
            })
            .collect();
        let colliders = springs["colliders"]
            .as_array()?
            .iter()
            .map(|c| {
                let bone = c["bone"].as_str().unwrap_or("head").to_string();
                let rest = wearer.joint(&bone).unwrap_or(Vec3::ZERO);
                let tail = c.get("tail").map_or(vec(&c["offset"]), vec);
                Collider { centre: rest + vec(&c["offset"]), tail: rest + tail, radius: num(&c["radius"]), bone }
            })
            .collect();
        let mut rig = Rig { chains, colliders, scale: num(&springs["scale"]).max(0.1), links: Vec::new() };
        rig.tie_neighbours();
        Some(rig)
    }

    /// Tie each lock to the locks beside it, joint to joint, where they lie close at rest.
    pub fn tie_neighbours(&mut self) {
        self.links.clear();
        for a in 0..self.chains.len() {
            for b in a + 1..self.chains.len() {
                // Neighbours grow from neighbouring places of one head, in one group.
                if self.chains[a].group != self.chains[b].group || self.chains[a].joints[0].distance(self.chains[b].joints[0]) > NEIGHBOUR * self.scale {
                    continue;
                }
                let n = self.chains[a].joints.len().min(self.chains[b].joints.len());
                for i in 1..n {
                    let rest = self.chains[a].joints[i].distance(self.chains[b].joints[i]);
                    if rest < NEIGHBOUR * self.scale {
                        self.links.push(Link { a, b, i, rest });
                    }
                }
            }
        }
    }
}

/// How much of a chain's pull a vertex gets at `at` joints below its first: none at the root,
/// all of it 0.7 of a joint down, so the roots and the scalp stay rigid with the head.
pub fn root_ramp(at: f32) -> f32 {
    let t = (at / 0.7).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Locks closer than this at rest (metres on the reference head) are neighbours.
pub const NEIGHBOUR: f32 = 0.1;
/// A tie lets the neighbours drift to this many times their rest distance, then pulls.
pub const TIE_SLACK: f32 = 1.3;
/// How many turns ties and contact take each step.
const TIE_ROUNDS: usize = 3;
/// The fastest a joint may move relative to the head, metres a second on the reference head.
pub const SPEED_LIMIT: f32 = 3.5;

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

/// `next`, the joint `i` below `root`, moved out of every capsule and its stretch from `root`
/// kept out of them too.
fn contact(next: Vec3, root: Vec3, i: usize, hit: f32, capsules: &[(Vec3, Vec3, f32, &str)]) -> Vec3 {
    let mut next = next;
    for _ in 0..3 {
        for &(a, b, r, _) in capsules {
            let reach = r + hit + CONTACT_MARGIN;
            let centre = on_segment(a, b, next);
            let d = next - centre;
            if d.length() < reach {
                next = centre + d.normalize_or(Vec3::Z) * reach;
            }
            if i > 1 {
                for along in [0.5f32, 0.75] {
                    let at = root.lerp(next, along);
                    let centre = on_segment(a, b, at);
                    let d = at - centre;
                    if d.length() < reach {
                        next += d.normalize_or(Vec3::Z) * ((reach - d.length()) / along);
                    }
                }
            }
        }
    }
    next
}

/// A pose a fraction `t` of the way from `a` to `b`.
fn between(a: &Poses, b: &Poses, t: f32) -> Poses {
    a.iter().map(|(&name, pa)| (name, Pose { rot: pa.rot.slerp(b[name].rot, t), origin: pa.origin.lerp(b[name].origin, t), rest: pa.rest })).collect()
}

/// Each frame is run as `SUBSTEPS` steps with the body moved in between, so that a collider
/// that moves fast does not jump over a joint.
pub const SUBSTEPS: usize = 8;

/// Steps per frame for this run: `SUBSTEPS`, or `TAMETSUME_HAIR_STEPS` (1 to 32). Game runtimes
/// (Godot's SpringBoneSimulator3D, three-vrm, bevy_vrm) step springs once per frame, and on a
/// fast bend that hair hangs visibly differently from the 8-step preview: set it to 1 to see the
/// hair as the game will draw it.
pub fn steps() -> usize {
    std::env::var("TAMETSUME_HAIR_STEPS").ok().and_then(|v| v.parse().ok()).filter(|n: &usize| (1..=32).contains(n)).unwrap_or(SUBSTEPS)
}

/// How many frames' worth of steps the hair is given on the first pose before the run starts.
const SETTLE: usize = 3;

pub fn simulate(rig: &Rig, poses: &[Poses], fps: f32) -> Run {
    simulate_pushed(rig, poses, fps, &|_, _| Vec3::ZERO)
}

/// As `simulate`, with an outside force on each chain (by its group, at a clip time in seconds),
/// added as gravity is: a game's push on what hangs from the body as a hit-stop ends
/// (clip.json `accents[].secondary`, as `TametsumeClip.secondary_push` gives it).
pub fn simulate_pushed(rig: &Rig, poses: &[Poses], fps: f32, push: &dyn Fn(&str, f32) -> Vec3) -> Run {
    let substeps = steps();
    let dt = 1.0 / fps / substeps as f32;
    // The run starts from the pose the hair was built in and moves into the first pose over the
    // settling steps: a body that starts crouched or turned sweeps the hair aside rather than
    // appearing round it.
    let built: Poses = poses[0].iter().map(|(&name, p)| (name, Pose { rot: Quat::IDENTITY, origin: p.rest, rest: p.rest })).collect();
    let mut now: Vec<Vec<Vec3>> = rig.chains.iter().map(|c| c.joints.clone()).collect();
    let mut before = now.clone();
    let mut frames = Vec::new();
    let mut rigid = Vec::new();
    let mut previous = built["head"];
    let fastest = SPEED_LIMIT * rig.scale * dt;
    for f in 0..poses.len() {
        // The first frame is reached over `SETTLE` frames' worth of steps, the last third held.
        for sub in 1..=if f == 0 { substeps * SETTLE } else { substeps } {
            let into = |sub: usize| {
                let t = (sub as f32 / (substeps * SETTLE * 2 / 3) as f32).min(1.0);
                t * t * (3.0 - 2.0 * t)
            };
            let pose = if f == 0 { between(&built, &poses[0], into(sub)) } else { between(&poses[f - 1], &poses[f], sub as f32 / substeps as f32) };
            let h = pose["head"];
            let capsules = posed(rig, &pose);
            let time = if f == 0 { 0.0 } else { (f - 1) as f32 / fps + sub as f32 * dt };
            for (k, chain) in rig.chains.iter().enumerate() {
                let n = chain.joints.len();
                // The simulation runs in a space that follows the head (UniVRM and three-vrm's
                // `center`): of the head's own move, only the `inertia` share is left for the
                // chain to lag behind; the rest carries the joints along.
                let carry = 1.0 - chain.inertia;
                if carry > 0.0 {
                    for i in 1..n {
                        let (a, b) = (now[k][i], before[k][i]);
                        now[k][i] = a + (h.apply(previous.unapply(a)) - a) * carry;
                        before[k][i] = b + (h.apply(previous.unapply(b)) - b) * carry;
                    }
                }
                before[k][0] = now[k][0];
                now[k][0] = h.apply(chain.joints[0]);
                let mut parent_rot = h.rot;
                let outside = push(&chain.group, time) * (dt * rig.scale);
                for i in 1..n {
                    let rest_dir = (chain.joints[i] - chain.joints[i - 1]).normalize_or(Vec3::NEG_Y);
                    let length = chain.joints[i].distance(chain.joints[i - 1]);
                    let root = now[k][i - 1];
                    let tail = now[k][i];
                    // The damping and the pull are per frame in the rule; per step here.
                    // The pull to rest falls along the chain: the root holds, the tip is free to curl.
                    let soft = 1.0 - chain.falloff * (i - 1) as f32 / (n - 2).max(1) as f32;
                    // The pull to rest carries the weight the hair was styled under: at rest the two
                    // cancel and the hair holds the shape it was built in; when the head tips,
                    // gravity turns against it and the hair falls.
                    let step = (tail - before[k][i]) * (1.0 - chain.drag).powf(1.0 / substeps as f32)
                        + parent_rot * (rest_dir * (chain.stiffness * soft) + Vec3::Y * chain.gravity) * (dt * rig.scale)
                        + Vec3::NEG_Y * (chain.gravity * dt * rig.scale)
                        + outside;
                    let mut next = limited(root, tail + step.clamp_length_max(fastest), length);
                    // Contact wins over length: hair stretches a little before it goes into the body.
                    let push = |next: Vec3| {
                        let mut next = next;
                        for _ in 0..4 {
                            for &(a, b, radius, _) in &capsules {
                                let reach = radius + chain.hit + CONTACT_MARGIN;
                                let centre = on_segment(a, b, next);
                                let d = next - centre;
                                if d.length() < reach {
                                    let out = d.normalize_or(Vec3::Z);
                                    let moved = centre + out * reach - tail;
                                    // On the body the hair slides, a little held back by it.
                                    let slid = out * moved.dot(out) + (moved - out * moved.dot(out)) * (1.0 - FRICTION);
                                    next = tail + slid;
                                    let d = next - on_segment(a, b, next);
                                    if d.length() < reach {
                                        next = on_segment(a, b, next) + d.normalize_or(out) * reach;
                                    }
                                }
                                // The stretch of hair between the joints may not lie in it either:
                                // push the free end out by what the stretch is in by, scaled to the end.
                                if i > 1 {
                                    for along in [0.5f32, 0.75] {
                                        let at = root.lerp(next, along);
                                        let centre = on_segment(a, b, at);
                                        let d = at - centre;
                                        if d.length() < reach {
                                            next += d.normalize_or(Vec3::Z) * ((reach - d.length()) / along);
                                        }
                                    }
                                }
                            }
                        }
                        next
                    };
                    next = push(next);
                    // The cone: the segment never leaves `angle` of where the head holds it at rest.
                    let axis = h.rot * rest_dir;
                    let dir = (next - root).normalize_or(axis);
                    let cos = dir.dot(axis).clamp(-1.0, 1.0);
                    if cos < chain.angle.cos() {
                        let side = (dir - axis * cos).normalize_or(axis.any_orthonormal_vector());
                        next = root + (axis * chain.angle.cos() + side * chain.angle.sin()) * length;
                        next = push(next);
                    }
                    parent_rot = Quat::from_rotation_arc(parent_rot * rest_dir, (next - root).normalize_or(rest_dir)) * parent_rot;
                    before[k][i] = tail;
                    now[k][i] = next;
                }
            }
            // Ties and contact take turns: contact over a body part can fan two tied locks
            // apart, and the tie gets to pull them back while they stay out of it.
            for _ in 0..TIE_ROUNDS {
                // Soft ties between neighbours: a lock may not drift off its neighbour. Contact is
                // given the last word again afterwards, so a tie never drags hair into the body.
                for link in &rig.links {
                    let (pa, pb) = (now[link.a][link.i], now[link.b][link.i]);
                    let d = pa.distance(pb);
                    let limit = link.rest.max(0.02 * rig.scale) * TIE_SLACK;
                    if d > limit {
                        let pull = (pb - pa).normalize_or(Vec3::X) * ((d - limit) * 0.5);
                        for (k, sign) in [(link.a, 1.0), (link.b, -1.0)] {
                            let moved = now[k][link.i] + pull * sign;
                            let root = now[k][link.i - 1];
                            now[k][link.i] = contact(moved, root, link.i, rig.chains[k].hit, &capsules);
                        }
                    }
                }
                // Contact has the last word, root to tip: a tie that moved a joint may have swung the
                // stretch below it into the body.
                for (k, chain) in rig.chains.iter().enumerate() {
                    for i in 2..chain.joints.len() {
                        now[k][i] = contact(now[k][i], now[k][i - 1], i, chain.hit, &capsules);
                    }
                }
            }
            previous = h;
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
    /// Where that was: chain, frame and the bone it met.
    pub into_body_at: String,
    /// Pairs of locks whose order along the way between them swapped while close.
    pub crossings: usize,
    pub crossing: Option<(String, String)>,
    /// The speed still left at the end, as a share of the fastest the joints went.
    pub residual: f32,
    /// A joint that stretched away from its root, or a number that is not one.
    pub exploded: bool,
    /// The middle chain's greatest distance from the rigid pose, as a share of its length.
    pub motion: f32,
    /// The most of the scalp (the skull's upper shell, in hair area) that the hair has left in
    /// any frame, as a share of the area at rest.
    pub scalp_bare: f32,
    /// Most frames in a row some lock lay across the eye region.
    pub eye_frames: usize,
    /// The widest any two neighbouring locks drifted apart, as a multiple of their rest distance.
    pub gap: f32,
    /// Where that was: the two locks, the joint and the frame.
    pub gap_at: String,
    /// The group that moved as one stiff plate, with how much its chains differ from each other
    /// at the busiest moment (as a share of how far they moved together). `None` when no group
    /// of six or more chains moved far enough to tell.
    pub plate: Option<(String, f32)>,
    /// How far the hanging locks open out, at worst (`mass::opening`): the stretch of the edges
    /// of the back and side locks below the chin against their rest length. `None` with too
    /// little hair below the chin.
    pub fan: Option<f32>,
    /// The depth of the hair mass round the back of the head (`mass::volume`), head heights: at
    /// rest and in the frame where it is least.
    pub volume: Option<(f32, f32)>,
    /// How deep the hair stands straight behind the head below the chin (`mass::back_depth`),
    /// head heights: at rest and in the frame where it is least. `None` where no hair hangs there.
    pub depth: Option<(f32, f32)>,
    /// The hair's outline against the skull's (`mass::silhouette`), with the crown's least rise
    /// for this hair's `volume`; `None` without hair round the head.
    pub silhouette: Option<(super::mass::Silhouette, f32)>,
}

/// How differently the chains of a group move: for each group of six or more hanging chains,
/// the tips' offsets from the rigid pose are compared across the group frame by frame; the
/// best any frame manages is what the group can do. Fast and one board scores near 0.
fn plate(rig: &Rig, run: &Run) -> Option<(String, f32)> {
    let mut worst: Option<(String, f32)> = None;
    let mut groups: Vec<&str> = rig.chains.iter().map(|c| c.group.as_str()).collect();
    groups.sort_unstable();
    groups.dedup();
    for group in groups {
        let members: Vec<usize> = (0..rig.chains.len())
            .filter(|&k| rig.chains[k].group == group && rig.chains[k].joints.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() > 0.12)
            .collect();
        if members.len() < PLATE_CHAINS {
            continue;
        }
        let length = members.iter().map(|&k| rig.chains[k].joints.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>()).sum::<f32>() / members.len() as f32;
        let mut best: Option<f32> = None;
        for (frame, rigid) in run.frames.iter().zip(&run.rigid) {
            let offsets: Vec<Vec3> = members.iter().map(|&k| frame[k].last().copied().unwrap_or_default() - rigid[k].last().copied().unwrap_or_default()).collect();
            let mean = offsets.iter().sum::<Vec3>() / offsets.len() as f32;
            if mean.length() < PLATE_MOVE * length {
                continue;
            }
            let spread = offsets.iter().map(|o| o.distance(mean)).sum::<f32>() / offsets.len() as f32;
            best = Some(best.map_or(spread / mean.length(), |b: f32| b.max(spread / mean.length())));
        }
        if let Some(b) = best
            && worst.as_ref().is_none_or(|w| b < w.1)
        {
            worst = Some((group.to_string(), b));
        }
    }
    worst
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
pub fn measure(rig: &Rig, _wearer: &Wearer, poses: &[Poses], run: &Run) -> Sway {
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
        let capsules = posed(rig, &poses[f]);
        for (k, chain) in frame.iter().enumerate() {
            let root = chain[0];
            let total: f32 = rig.chains[k].joints.windows(2).map(|w| w[0].distance(w[1])).sum();
            for (i, &p) in chain.iter().enumerate() {
                if !p.is_finite() || p.distance(root) > total * 1.3 + 0.02 {
                    sway.exploded = true;
                }
                if f > 0 {
                    peak_speed = peak_speed.max((p - run.frames[f - 1][k][i]).length() / run.dt);
                }
                moved[k] = moved[k].max(p.distance(run.rigid[f][k][i]));
            }
            // The first stretch grows out of the scalp: it is in the head by design.
            for (n, w) in chain.windows(2).enumerate().skip(1) {
                for t in [0.0, 0.5] {
                    let _ = n;
                    let p = w[0].lerp(w[1], t);
                    // How far the lock's surface is inside the body, against the capsule fit. The
                    // capsules stand `HAIR_OFFSET` off the skin; a test holds them to the mesh's own
                    // distance field at rest (a posed body cannot be asked that: where an arm
                    // hangs against the trunk, a point moved back to rest lands in the wrong part).
                    for &(a, b, r, bone) in &capsules {
                        let axis = p.distance(on_segment(a, b, p));
                        let depth = (r - super::spring::HAIR_OFFSET + rig.chains[k].hit - axis) * 1000.0;
                        if depth > sway.into_body_mm {
                            sway.into_body_mm = depth;
                            sway.into_body_at = format!("`{}` in frame {f} against the {bone}", rig.chains[k].name);
                        }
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
    for link in &rig.links {
        let rest = link.rest.max(0.02 * rig.scale);
        for frame in &run.frames {
            let (pa, pb) = (frame[link.a][link.i], frame[link.b][link.i]);
            let d = pa.distance(pb);
            if d - link.rest > 0.01 * rig.scale && d / rest > sway.gap {
                sway.gap = d / rest;
                sway.gap_at = format!("`{}` and `{}` at joint {} (rest {:.0} mm, now {:.0} mm)", rig.chains[link.a].name, rig.chains[link.b].name, link.i, link.rest * 1000.0, d * 1000.0);
            }
        }
    }
    sway.plate = plate(rig, run);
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
/// The most of the scalp's hair a frame may lose.
pub const SCALP_LIMIT: f32 = 0.10;
/// Frames in a row a lock may lie across the eyes.
pub const EYE_FRAMES: usize = 3;
/// Neighbouring locks may drift to this many times their rest distance.
pub const GAP_LIMIT: f32 = 1.5;
/// A group needs this many chains for its motion to be judged as a plate.
pub const PLATE_CHAINS: usize = 6;
/// A group has moved when the mean offset of its tips is this share of a chain's length.
pub const PLATE_MOVE: f32 = 0.06;
/// A moving group whose chains differ by less than this share of the move is one board.
pub const PLATE_LIMIT: f32 = 0.15;
/// Hanging locks whose edges below the chin stretch past this many times their rest length
/// (95th percentile, worst frame) have opened into a fan. Hair between two chains stretches as
/// they swing apart: the shipped presets and the hair before cd04e78 reach 2.0 to 2.2; cd04e78's
/// split locks 3.4 to 4.9, the flare the eye sees as a folding fan.
pub const FAN_LIMIT: f32 = 3.0;
/// The least depth of hair straight behind the head below the chin, head heights, at rest. One
/// layer of locks side by side (the hair before cd04e78, and cd04e78) stands 0.068 to 0.076;
/// locks laid over the seams of an under layer, 0.093 to 0.11.
pub const DEPTH_LEAST: f32 = 0.09;
/// The least that depth may fall to in any frame of a swing, following the same points of the
/// hair, head heights. One layer of locks keeps 0.065 to 0.076; the two layers 0.09 or more.
pub const DEPTH_MOVING: f32 = 0.08;
/// The least the hair's outline at the ears may be against the skull's width. Anime model
/// sheets draw it 1.2 to 1.35 times; hair combed flat to the head reads about 1.05.
pub const EAR_WIDTH_LEAST: f32 = 1.2;
/// The least rise of the hair over the crown (head heights) is this plus `CROWN_PER_VOLUME`
/// times `volume`: anime hair stands about an eye's height (0.1) above the skull on top, sleek
/// hair (`volume = 0`) less. The presets before it read 0.066 to 0.091.
pub const CROWN_LEAST: f32 = 0.06;
pub const CROWN_PER_VOLUME: f32 = 0.08;
/// The least depth of hair round the back of the head at rest, head heights (a single layer of
/// thin ribbons is under 0.01; the shipped presets 0.03 (back hair combed up into tails) to 0.083).
pub const VOLUME_LEAST: f32 = 0.02;
/// The share of that depth a frame of the swing must keep (the shipped presets keep 0.5 or more).
pub const VOLUME_KEPT: f32 = 0.4;

/// What the numbers say.
pub fn issues(s: &Sway) -> Vec<Issue> {
    let mut out = Vec::new();
    if s.into_body_mm > BODY_LIMIT_MM {
        out.push(Issue { level: "error", code: "hair_in_body", message: format!("swinging hair goes {:.0} mm into the body ({}): move the chain away from the body, raise hit_radius, or make it stiffer", s.into_body_mm, s.into_body_at) });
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
    if s.scalp_bare > SCALP_LIMIT {
        out.push(Issue { level: "error", code: "scalp_exposed", message: format!("the head's hair lifts off the scalp: {:.0}% of its area is bare in the worst frame (limit {:.0}%): weight the vertices above the ear line 100% to the head and leave only what hangs below a chain's first joint to the chain", s.scalp_bare * 100.0, SCALP_LIMIT * 100.0) });
    }
    if s.eye_frames >= EYE_FRAMES {
        out.push(Issue { level: "warning", code: "bangs_cover_eyes", message: format!("a lock lies across the eyes for {} frames in a row: lower bangs.swing, raise bangs.stiffness or lower bangs.inertia so the fringe follows the head", s.eye_frames) });
    }
    if let Some((group, share)) = &s.plate
        && *share < PLATE_LIMIT
    {
        out.push(Issue { level: "warning", code: "plate_motion", message: format!("the `{group}` locks move as one stiff plate: at their busiest their tips differ by only {:.0}% of the way they move together (want {:.0}%): use more chains (`{group}.strands`), a softer tip (`{group}.falloff`), or a lower `{group}.stiffness`", share * 100.0, PLATE_LIMIT * 100.0) });
    }
    if let Some(f) = s.fan
        && f > FAN_LIMIT
    {
        out.push(Issue { level: "warning", code: "hair_fan", message: format!("the hanging locks open out like a folding fan: below the chin their edges stretch to {f:.1} times their rest length (limit {FAN_LIMIT:.1}): tie the locks closer (fewer `strands`), lower the swing, or give neighbouring locks the same stiffness") });
    }
    if let Some((rest, least)) = s.depth {
        if rest < DEPTH_LEAST {
            out.push(Issue { level: "warning", code: "hair_depth", message: format!("the hair behind the head below the chin is {rest:.3} head heights deep (want {DEPTH_LEAST}): one sheet of locks, not a mass; use `back.layers = 2` or raise back.volume") });
        } else if least < DEPTH_MOVING {
            out.push(Issue { level: "warning", code: "hair_depth", message: format!("in a swing the hair behind the head thins to {least:.3} head heights (want {DEPTH_MOVING}): the layers fall onto each other into one sheet; raise back.stiffness or back.volume") });
        }
    }
    if let Some((sil, crown_least)) = s.silhouette {
        let (crown, ear) = (sil.standoff[0], sil.ratio[1][0]);
        if crown.0.min(crown.1) < crown_least {
            out.push(Issue { level: "warning", code: "hair_silhouette", message: format!("the hair hugs the skull on top: it rises {:.3} head heights over the crown (want {crown_least:.3} for its volume): raise `volume`", crown.0.min(crown.1)) });
        } else if ear.0.min(ear.1) < EAR_WIDTH_LEAST {
            out.push(Issue { level: "warning", code: "hair_silhouette", message: format!("the hair hugs the skull at the sides: its outline at the ears is {:.2} times the skull's width{} (want {EAR_WIDTH_LEAST}): raise `volume` or sides.volume", ear.0.min(ear.1), if ear.1 < ear.0 { " in a swing" } else { "" }) });
        }
    }
    if let Some((rest, least)) = s.volume {
        if rest < VOLUME_LEAST {
            out.push(Issue { level: "warning", code: "hair_volume", message: format!("the hanging hair is {rest:.3} head heights deep round the back of the head (want {VOLUME_LEAST}): flat ribbons, not a mass; raise volume and back.volume, or add clumps that stand further out") });
        } else if least < rest * VOLUME_KEPT {
            out.push(Issue { level: "warning", code: "hair_volume", message: format!("in a swing the hair round the back of the head thins to {:.0}% of its depth at rest (want {:.0}%): the locks spread apart; tie them closer or raise stiffness", least / rest * 100.0, VOLUME_KEPT * 100.0) });
        }
    }
    if s.gap > GAP_LIMIT {
        out.push(Issue { level: "warning", code: "hair_gap", message: format!("neighbouring locks drift to {:.1} times their rest distance ({}): the hair tears open; give them the same stiffness and drag, or lower the swing", s.gap, s.gap_at) });
    }
    out
}

/// The build-time check: a head turn and the katana slash, on this body.
pub fn sway_checks(part: &mut Part, wearer: &Wearer) {
    let Some(rig) = Rig::from_meta(&part.meta, wearer) else { return };
    if rig.chains.is_empty() {
        return;
    }
    let clip: Value = serde_json::from_str(include_str!("slash_a.clip.json")).unwrap_or(Value::Null);
    let mut worst = Sway::default();
    let mut shown = serde_json::Map::new();
    for (what, poses) in [("turn", head_turn(wearer, 70.0)), ("slash", clip_poses(wearer, &clip))] {
        if poses.is_empty() {
            continue;
        }
        let run = simulate(&rig, &poses, 60.0);
        let mut sway = measure(&rig, wearer, &poses, &run);
        sway.scalp_bare = scalp_bare(part, &rig, wearer, &poses, &run);
        sway.eye_frames = eye_frames(&rig, wearer, &poses, &run);
        sway.fan = super::mass::opening(part, &rig, wearer, &poses, &run);
        sway.volume = super::mass::volume(part, &rig, wearer, &poses, &run);
        sway.depth = super::mass::back_depth(part, &rig, wearer, &poses, &run);
        if let Some(volume) = part.meta["volume"].as_f64() {
            sway.silhouette = Some((super::mass::silhouette(part, &rig, wearer, &poses, &run), CROWN_LEAST + CROWN_PER_VOLUME * volume as f32));
        }
        shown.insert(what.to_string(), serde_json::json!({
            "into_body_mm": (sway.into_body_mm * 10.0).round() / 10.0,
            "crossings": sway.crossings,
            "residual": (sway.residual * 1000.0).round() / 1000.0,
            "motion": (sway.motion * 1000.0).round() / 1000.0,
            "scalp_exposed": (sway.scalp_bare * 1000.0).round() / 1000.0,
            "bangs_cover_eyes": sway.eye_frames,
            "hair_gap": (sway.gap * 100.0).round() / 100.0,
            "plate_motion": sway.plate.as_ref().map(|p| (p.1 * 1000.0).round() / 1000.0),
            "hair_fan": sway.fan.map(|f| (f * 1000.0).round() / 1000.0),
            "hair_volume": sway.volume.map(|(rest, least)| [(rest * 1000.0).round() / 1000.0, (least * 1000.0).round() / 1000.0]),
            "hair_depth": sway.depth.map(|(rest, least)| [(rest * 1000.0).round() / 1000.0, (least * 1000.0).round() / 1000.0]),
            "hair_silhouette_ratio": sway.silhouette.map(|(s, _)| {
                let r = |v: (f32, f32)| [(v.0 * 100.0).round() / 100.0, (v.1 * 100.0).round() / 100.0];
                let mut levels = serde_json::Map::new();
                for (l, (name, _)) in super::mass::LEVELS.iter().enumerate() {
                    levels.insert(name.to_string(), serde_json::json!({ "width": r(s.ratio[l][0]), "depth": r(s.ratio[l][1]) }));
                }
                let m = |v: (f32, f32)| [(v.0 * 1000.0).round() / 1000.0, (v.1 * 1000.0).round() / 1000.0];
                serde_json::json!({ "levels": levels, "crown_rise": m(s.standoff[0]), "back_standoff": m(s.standoff[1]), "side_standoff": m(s.standoff[2]), "how": "[at rest, least in the swing]; width and depth are the outline of hair and skull over the skull's alone" })
            }),
        }));
        if what == "turn" {
            worst.motion = sway.motion;
        }
        if sway.into_body_mm > worst.into_body_mm {
            worst.into_body_mm = sway.into_body_mm;
            worst.into_body_at = format!("{what}: {}", sway.into_body_at);
        }
        worst.crossings = worst.crossings.max(sway.crossings);
        if sway.crossing.is_some() && worst.crossing.is_none() {
            worst.crossing = sway.crossing.clone();
        }
        worst.residual = worst.residual.max(sway.residual);
        worst.exploded |= sway.exploded;
        worst.scalp_bare = worst.scalp_bare.max(sway.scalp_bare);
        worst.eye_frames = worst.eye_frames.max(sway.eye_frames);
        if let Some(p) = &sway.plate
            && worst.plate.as_ref().is_none_or(|w| p.1 < w.1)
        {
            worst.plate = sway.plate.clone();
        }
        if let Some(f) = sway.fan
            && worst.fan.is_none_or(|w| f > w)
        {
            worst.fan = Some(f);
        }
        if let Some((rest, least)) = sway.depth
            && worst.depth.is_none_or(|w| least < w.1)
        {
            worst.depth = Some((rest, least));
        }
        if let Some((sil, want)) = sway.silhouette {
            // The least of every entry over both motions.
            let mut w = worst.silhouette.map_or(sil, |(w, _)| w);
            for l in 0..3 {
                for k in 0..2 {
                    w.ratio[l][k].1 = w.ratio[l][k].1.min(sil.ratio[l][k].1);
                }
                w.standoff[l].1 = w.standoff[l].1.min(sil.standoff[l].1);
            }
            worst.silhouette = Some((w, want));
        }
        if let Some((rest, least)) = sway.volume
            && worst.volume.is_none_or(|w| least / rest < w.1 / w.0)
        {
            worst.volume = Some((rest, least));
        }
        if sway.gap > worst.gap {
            worst.gap = sway.gap;
            worst.gap_at = sway.gap_at.clone();
        }
    }
    shown.insert("chains".into(), rig.chains.len().into());
    part.metrics["sway"] = Value::Object(shown);
    // Eyes drawn over the fringe (`bangs.over_eyes`) read through a lock that swings across them.
    let over_eyes = part.meta["over_eyes"].as_bool().unwrap_or(false);
    part.issues.extend(issues(&worst).into_iter().filter(|i| !(over_eyes && i.code == "bangs_cover_eyes")));
}

/// Where each vertex of each piece is bound: `[chain, at, weight]` rows per vertex.
pub type Bindings = Vec<Vec<Vec<(usize, f32, f32)>>>;

pub fn bindings(part: &Part) -> Bindings {
    let springs = &part.meta["springs"]["vertices"];
    part.pieces
        .iter()
        .map(|piece| {
            let mut rows = vec![Vec::new(); piece.positions.len()];
            for row in springs[&piece.name].as_array().map(|r| r.iter()).into_iter().flatten() {
                let v = row[0].as_u64().unwrap_or(0) as usize;
                if v < rows.len() {
                    rows[v].push((row[1].as_u64().unwrap_or(0) as usize, row[2].as_f64().unwrap_or(0.0) as f32, row[3].as_f64().unwrap_or(0.0) as f32));
                }
            }
            rows
        })
        .collect()
}

/// One joint as a skinning bone: where it is, and how its stretch of hair has turned from rest
/// (the head's own turn included).
struct Bone {
    rest: Vec3,
    now: Vec3,
    turn: Quat,
}

fn bones(rig: &Rig, head: &Pose, joints: &[Vec<Vec3>]) -> Vec<Vec<Bone>> {
    rig.chains
        .iter()
        .zip(joints)
        .map(|(chain, now)| {
            let n = chain.joints.len();
            (0..n)
                .map(|i| {
                    let j = i.min(n - 2);
                    let was = (chain.joints[j + 1] - chain.joints[j]).normalize_or(Vec3::NEG_Y);
                    let is = (now[j + 1] - now[j]).normalize_or(was);
                    let turn = if i == 0 { head.rot } else { Quat::from_rotation_arc(head.rot * was, is) * head.rot };
                    Bone { rest: chain.joints[i], now: now[i], turn }
                })
                .collect()
        })
        .collect()
}

fn skinned(skin: &[(u8, f32); 4], bone_names: &[&str], poses: &Poses, p: Vec3) -> Vec3 {
    let mut moved = Vec3::ZERO;
    for &(bone, w) in skin {
        if w <= 0.0 {
            continue;
        }
        let name = bone_names[bone as usize];
        moved += match poses.get(name) {
            Some(pose) => pose.apply(p) * w,
            None => p * w,
        };
    }
    moved
}

/// The part as it looks in one frame: each vertex skinned to the bones it is weighted to (head,
/// neck, chest), and the bound ones to the chain's joints as bones, each joint turning the hair
/// round itself as its stretch of the chain has turned. Where a vertex is not bound it is rigid
/// with the head.
pub fn deform(part: &Part, rig: &Rig, poses: &Poses, joints: &[Vec<Vec3>]) -> Part {
    let bone_names: Vec<&str> = crate::BONES.iter().map(|b| b.0).collect();
    let mut out = Part { pieces: part.pieces.clone(), ..Part::default() };
    let head = poses["head"];
    let chains = bones(rig, &head, joints);
    let rows = bindings(part);
    for (piece, rows) in out.pieces.iter_mut().zip(&rows) {
        for (v, p) in piece.positions.iter_mut().enumerate() {
            let rest = *p;
            let skin = piece.weights.get(v).copied().unwrap_or([(piece.bone as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
            let mut at = skinned(&skin, &bone_names, poses, rest);
            let rigid = head.apply(rest);
            for &(chain, s, w) in &rows[v] {
                let bones = &chains[chain];
                let i = (s.floor() as usize).min(bones.len() - 1);
                let j = (i + 1).min(bones.len() - 1);
                let t = (s - s.floor()).clamp(0.0, 1.0);
                let by = |b: &Bone| b.now + b.turn * (rest - b.rest);
                at += (by(&bones[i]).lerp(by(&bones[j]), t) - rigid) * w;
            }
            *p = at;
        }
    }
    out
}

/// The share of the scalp's hair a frame loses at worst. The scalp is the upper shell of the
/// head: hair above the brow line and above the ear line, within the skull's reach, on the
/// sections that cover it. A triangle of it that the frame carries more than a tenth of a head
/// off the head's own pose has left the scalp bare.
pub fn scalp_bare(part: &Part, rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> f32 {
    let head = super::geo::Head::new(wearer);
    let rows = bindings(part);
    // Triangles of the shell at rest, with their area.
    let mut zone: Vec<(usize, [u32; 3], f32)> = Vec::new();
    let mut total = 0.0f32;
    for (n, piece) in part.pieces.iter().enumerate() {
        if !["cap", "bangs", "sides", "back"].iter().any(|s| piece.name.starts_with(s)) {
            continue;
        }
        for t in piece.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| piece.positions[t[k] as usize]);
            let centre = head.local((a + b + c) / 3.0);
            if centre.y > 0.1 && centre.length() < 0.7 {
                let area = (b - a).cross(c - a).length() / 2.0;
                zone.push((n, [t[0], t[1], t[2]], area));
                total += area;
            }
        }
    }
    if total <= 0.0 {
        return 0.0;
    }
    let bone_names: Vec<&str> = crate::BONES.iter().map(|b| b.0).collect();
    let mut worst = 0.0f32;
    for f in (0..run.frames.len()).step_by(3) {
        let hp = poses[f]["head"];
        let chains = bones(rig, &hp, &run.frames[f]);
        let place = |n: usize, v: u32| {
            let piece = &part.pieces[n];
            let rest = piece.positions[v as usize];
            let skin = piece.weights.get(v as usize).copied().unwrap_or([(piece.bone as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
            let mut at = skinned(&skin, &bone_names, &poses[f], rest);
            let rigid = hp.apply(rest);
            for &(chain, s, w) in &rows[n][v as usize] {
                let b = &chains[chain];
                let i = (s.floor() as usize).min(b.len() - 1);
                let j = (i + 1).min(b.len() - 1);
                let by = |b: &Bone| b.now + b.turn * (rest - b.rest);
                at += (by(&b[i]).lerp(by(&b[j]), (s - s.floor()).clamp(0.0, 1.0)) - rigid) * w;
            }
            (at, rigid)
        };
        let mut bare = 0.0;
        for &(n, t, area) in &zone {
            let off = t.iter().map(|&v| { let (a, r) = place(n, v); a.distance(r) }).sum::<f32>() / 3.0;
            if off > 0.1 * head.size {
                bare += area;
            }
        }
        worst = worst.max(bare / total);
    }
    worst
}

/// Most frames in a row in which a lock's joints or the stretches between them lie in the eye
/// region of the face: the boxes `eyes_covered` looks through, in front of the skin.
pub fn eye_frames(rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> usize {
    use super::check::{EYE_HALF, EYE_X, EYE_Y};
    let head = super::geo::Head::new(wearer);
    let inside = |hp: &Pose, chain: &[Vec3]| {
        chain.windows(2).any(|w| {
            [0.0, 0.25, 0.5, 0.75, 1.0].iter().any(|&t| {
                let l = head.local(hp.unapply(w[0].lerp(w[1], t)));
                (l.x.abs() - EYE_X).abs() <= EYE_HALF.0 && (l.y - EYE_Y).abs() <= EYE_HALF.1 && l.z > 0.25
            })
        })
    };
    let (mut most, mut streak) = (0, 0);
    for (f, frame) in run.frames.iter().enumerate() {
        let hp = poses[f]["head"];
        // A fringe that already lies there at rest is `eyes_covered`'s to say, not the sway's.
        let across = frame.iter().enumerate().any(|(k, chain)| rig.chains[k].group == "bangs" && inside(&hp, chain) && !inside(&hp, &run.rigid[f][k]));
        streak = if across { streak + 1 } else { 0 };
        most = most.max(streak);
    }
    most
}
