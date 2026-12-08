//! Mass, gravity and joint strength. The keyed poses are what the body means to do; here
//! motors with a limit try to do it. With strength to spare the poses come out exactly as
//! written. Without it the hand falls behind, sags under what it holds, and carries on past
//! where it meant to stop. Nothing runs unless the motion has a `[physics]` table.
//!
//! This is not a ragdoll: it moves the few things that carry the mass (hips, chest turn, the
//! hands and the weapon) and leaves the limbs to the solver, so poses stay anatomical.

use crate::pose::Pose;
use crate::spec::{Kind, Physics, Weapon};
use crate::volumes::Volumes;
use glam::Vec3;
use serde::Serialize;
use std::f32::consts::TAU;

const SUBSTEPS: u32 = 8;
const G: f32 = 9.81;
/// How quickly a motor with force to spare closes a gap, in Hz.
const RESPONSE: f32 = 8.0;

// What `strength = 1` can give. These are an action hero's, not a person's: drawn sword
// swings need several times what a human arm has.
/// Force at one hand, in newtons.
const ARM: f32 = 900.0;
/// Torque turning a weapon, per hand on it, in newton metres.
const WRIST: f32 = 180.0;
/// Torque turning the chest.
const WAIST: f32 = 300.0;
/// Force of the legs under the hips, as a multiple of body weight.
const LEGS: f32 = 8.0;
/// A motor that loses is still held by the body: how far from the pose a hand (m), the hips
/// (m) and the chest (radians) can be dragged before bone and ligament stop them.
const SLACK: [f32; 3] = [0.45, 0.2, 0.9];
/// Frames after a hit in which a late weapon still counts as landing on what it strikes.
const LATE: usize = 6;
/// Demand is averaged over this many frames: a single frame's spike is the keys stopping
/// dead, not effort.
const WINDOW: usize = 4;
/// Short of a drawn pose by less than this, the correction makes it up; by twice this, none of it.
pub const SHORT_CM: f32 = 10.0;
pub const SHORT_DEG: f32 = 15.0;
/// Short by less than this nobody sees it, and the simulation stands as it is.
const VISIBLE_CM: f32 = 5.0;
const VISIBLE_DEG: f32 = 8.0;
/// How much the correction may change from one frame to the next.
const EASE: f32 = 0.25;

/// What the motors were asked for, over the worst few frames.
#[derive(Serialize, Default, Clone)]
pub struct Load {
    /// Worst demand as a multiple of what the motor can give: above 1 it falls behind.
    pub arm: f32,
    pub wrist: f32,
    pub waist: f32,
    pub legs: f32,
    /// How far short of the written pose the weapon hand and weapon are at the worst hit.
    pub hand_short_cm: f32,
    pub weapon_short_deg: f32,
    /// Plain physics missed the hit visibly, so `snap` made it up.
    pub corrected: bool,
}

pub fn weapon_mass(weapon: &Weapon) -> f32 {
    if weapon.mass > 0.0 && weapon.kind != Kind::Empty {
        return weapon.mass;
    }
    match weapon.kind {
        Kind::Sword | Kind::Dual => 1.1,
        Kind::Hammer => 6.0,
        Kind::Staff => 1.5,
        Kind::Pistol => 0.9,
        Kind::Empty => 0.0,
    }
}

/// One mass on one motor.
struct Body {
    value: Vec3,
    velocity: Vec3,
}

impl Body {
    /// Chase `at(t)` for one frame. `gravity` is the acceleration the motor has to hold off,
    /// `limit` the most it can give. Returns the demand as a multiple of the limit.
    fn step(&mut self, at: [Vec3; 3], gravity: Vec3, limit: f32, h: f32) -> f32 {
        let [before, now, after] = at;
        let w = TAU * RESPONSE;
        let target_velocity = (after - before) / (2.0 * h);
        let target_acceleration = (after - now * 2.0 + before) / (h * h);
        let wanted = target_acceleration + (target_velocity - self.velocity) * 2.0 * w + (now - self.value) * w * w;
        let motor = wanted - gravity;
        // What the written motion asks: its own acceleration against gravity. The catch-up
        // after falling behind is the consequence, not the request, and counting it made a
        // lagging weapon read as asking for a hundred times its strength.
        let demand = (target_acceleration - gravity).length() / limit.max(1e-3);
        let motor = motor.clamp_length_max(limit);
        self.velocity += (motor + gravity) * h;
        self.value += self.velocity * h;
        demand
    }

    /// Stop at `slack` from `target`, keeping only the speed that does not pull further.
    fn leash(&mut self, target: Vec3, slack: f32) {
        let away = self.value - target;
        if away.length() > slack {
            let out = away.normalize();
            self.value = target + out * slack;
            self.velocity -= out * self.velocity.dot(out).max(0.0);
        }
    }
}

/// Drive `poses` (one per frame) with the body's strength. `hits` are frames.
pub fn apply(
    poses: &mut [Pose],
    physics: &Physics,
    volumes: Option<&Volumes>,
    weapon: &Weapon,
    hits: &[usize],
    fps: u32,
) -> Load {
    let mut load = Load::default();
    if poses.len() < 2 {
        return load;
    }
    let target: Vec<Pose> = poses.to_vec();
    let dt = 1.0 / fps as f32;
    let h = dt / SUBSTEPS as f32;
    let strength = physics.strength.max(0.01);
    let gravity = Vec3::NEG_Y * G * physics.gravity;
    let held = weapon_mass(weapon);
    let dual = weapon.kind == Kind::Dual;

    let body_mass = if physics.body_mass > 0.0 { physics.body_mass } else { volumes.map_or(55.0, |v| v.mass_kg) };
    // Hand, forearm and the nearer half of the upper arm.
    let arm = volumes.map_or(body_mass * 0.03, |v| v.arm_kg);
    let torso = body_mass + physics.torso + held;
    // Where the weapon's mass sits from the grip, and its inertia about the grip.
    let reach = match weapon.kind {
        Kind::Hammer => weapon.length * 0.85,
        Kind::Pistol | Kind::Empty => 0.05,
        _ => ((weapon.length - weapon.handle) * 0.5).abs().max(0.05),
    };
    let spread = match weapon.kind {
        Kind::Hammer => 0.2,
        Kind::Empty => 0.1,
        _ => weapon.length + weapon.handle,
    };
    let inertia = held * (reach * reach + spread * spread / 12.0) + 0.01;
    // Torso, arms and whatever is carried, turning about the spine.
    let twist = body_mass * 0.025 + physics.torso * 0.03;

    let frame = |i: isize| -> &Pose { &target[i.clamp(0, target.len() as isize - 1) as usize] };
    // The target between frames, so that its speed and acceleration can be read off.
    let at = |i: usize, s: f32, get: &dyn Fn(&Pose) -> Vec3| -> Vec3 {
        let x = i as f32 - 1.0 + s;
        let low = x.floor();
        let k = x - low;
        // Catmull-Rom: smooth enough that acceleration is not a spike on every frame.
        let [a, b, c, d] = [-1, 0, 1, 2].map(|o| get(frame(low as isize + o)));
        b + 0.5 * k * (c - a + k * (2.0 * a - 5.0 * b + 4.0 * c - d + k * (3.0 * (b - c) + d - a)))
    };

    let start = |get: &dyn Fn(&Pose) -> Vec3| Body { value: get(&target[0]), velocity: (get(&target[1]) - get(&target[0])) / dt };
    let hips = |p: &Pose| p.hips;
    let chest = |p: &Pose| p.chest_turn * std::f32::consts::PI / 180.0;
    let right = |p: &Pose| p.right_hand;
    let left = |p: &Pose| p.left_hand;
    let blade = |p: &Pose| p.blade;
    let off = |p: &Pose| p.left_blade;
    let mut bodies = [start(&hips), start(&chest), start(&right), start(&left), start(&blade), start(&off)];

    let mut asked: Vec<[f32; 4]> = Vec::with_capacity(target.len());
    // Frames, from a landed hit on, whose braking the struck thing does; and how many frames
    // a weapon running late still has to reach what it strikes.
    let mut contact = 0usize;
    let mut late = 0usize;
    for i in 1..target.len() {
        let mut sum = [0.0f32; 4];
        let two = target[i].two_handed;
        // In free fall nothing hangs from anything: the weight is not felt.
        let gravity = gravity * (1.0 - target[i].air);
        // Two hands on a weapon share it.
        let right_mass = arm + held / (1.0 + two) + physics.right_hand;
        let left_mass = arm + physics.left_hand + if dual { held } else { held * two / (1.0 + two) };
        let turning = WRIST * strength * (1.0 + two);
        for sub in 0..SUBSTEPS {
            let s = (sub + 1) as f32 / SUBSTEPS as f32;
            let e = 1.0 / SUBSTEPS as f32;
            let sample = |get: &dyn Fn(&Pose) -> Vec3| [at(i, s - e, get), at(i, s, get), at(i, s + e, get)];
            let legs = bodies[0].step(sample(&hips), gravity, LEGS * body_mass * G * strength / torso, h);
            let waist = bodies[1].step(sample(&chest), Vec3::ZERO, WAIST * strength / twist, h);
            let r = bodies[2].step(sample(&right), gravity, ARM * strength / right_mass, h);
            let l = bodies[3].step(sample(&left), gravity, ARM * strength / left_mass, h);
            let mut wrist = 0.0f32;
            for (body, get) in [(4, &blade as &dyn Fn(&Pose) -> Vec3), (5, &off)] {
                let u = bodies[body].value.normalize_or(Vec3::NEG_Z);
                // Only the pull across the weapon turns it.
                let pull = (gravity - u * gravity.dot(u)) * held * reach / inertia;
                let limit = if body == 4 { turning } else { WRIST * strength } / inertia;
                let demand = bodies[body].step(sample(get), pull, limit, h);
                if body == 4 || dual {
                    wrist = wrist.max(demand);
                }
                // A direction stays a direction.
                let u = bodies[body].value.normalize_or(Vec3::NEG_Z);
                bodies[body].value = u;
                bodies[body].velocity -= u * bodies[body].velocity.dot(u);
            }
            for (total, demand) in sum.iter_mut().zip([r.max(l), wrist, waist, legs]) {
                *total += demand / SUBSTEPS as f32;
            }
            for (body, get, slack) in [(0, &hips as &dyn Fn(&Pose) -> Vec3, SLACK[1]), (1, &chest, SLACK[2]), (2, &right, SLACK[0]), (3, &left, SLACK[0])] {
                bodies[body].leash(at(i, s, get), slack);
            }
        }
        // The blow lands: what is struck stops the weapon and the hands driving it, not the
        // wrists. They leave the hit at the pace the keys go on at. A weapon running a little
        // late lands a few frames later; one still far behind has met nothing and swings on.
        if hits.contains(&i) {
            late = LATE;
            // Stopping on what is struck is not asked of the muscles, landed in time or not.
            contact = 3;
        }
        let hit_pose = hits.iter().rev().find(|&&h| h <= i).map_or(i, |&h| h);
        let landed = bodies[4].value.angle_between(target[hit_pose].blade).to_degrees() < SHORT_DEG
            && bodies[2].value.distance(target[hit_pose].right_hand) * 100.0 < SHORT_CM;
        if late > 0 && landed {
            late = 0;
            let next = |get: &dyn Fn(&Pose) -> Vec3| (get(frame(i as isize + 1)) - get(frame(i as isize))) / dt;
            for (body, get) in [(2, &right as &dyn Fn(&Pose) -> Vec3), (3, &left), (4, &blade), (5, &off)] {
                let u = bodies[body].value;
                let v = next(get);
                bodies[body].velocity = if body >= 4 { v - u * v.dot(u.normalize_or(Vec3::NEG_Z)) } else { v };
            }
        }
        late = late.saturating_sub(1);
        if contact > 0 {
            contact -= 1;
            sum[0] = 0.0;
            sum[1] = 0.0;
        }
        asked.push(sum);
        let amount = physics.amount.clamp(0.0, 1.0);
        let pose = &mut poses[i];
        let blend = |written: Vec3, done: Vec3| written.lerp(done, amount);
        pose.hips = blend(pose.hips, bodies[0].value);
        let turned = bodies[1].value * 180.0 / std::f32::consts::PI;
        let waist_follows = blend(pose.chest_turn, turned) - pose.chest_turn;
        pose.chest_turn += waist_follows;
        pose.waist_turn += waist_follows;
        pose.right_hand = blend(pose.right_hand, bodies[2].value);
        pose.left_hand = blend(pose.left_hand, bodies[3].value);
        pose.blade = blend(pose.blade, bodies[4].value).normalize_or(pose.blade);
        pose.left_blade = blend(pose.left_blade, bodies[5].value).normalize_or(pose.left_blade);
    }
    let size = WINDOW.min(asked.len());
    for run in asked.windows(size) {
        let mean = |k: usize| run.iter().map(|a| a[k]).sum::<f32>() / size as f32;
        load.arm = load.arm.max(mean(0));
        load.wrist = load.wrist.max(mean(1));
        load.waist = load.waist.max(mean(2));
        load.legs = load.legs.max(mean(3));
    }
    // Where it counts: the hits, or every frame of a motion that has none.
    let counted: Vec<usize> = if hits.is_empty() {
        (0..poses.len()).collect()
    } else {
        hits.iter().copied().filter(|&f| f < poses.len()).collect()
    };
    let short = |poses: &[Pose]| {
        counted.iter().fold((0.0f32, 0.0f32), |(cm, deg), &i| {
            let (done, meant) = (&poses[i], &target[i]);
            (cm.max(done.right_hand.distance(meant.right_hand) * 100.0),
             deg.max(done.blade.angle_between(meant.blade).to_degrees()))
        })
    };
    // A body close to managing the blow is given it, as a drawing would; one far from it is not.
    let (cm, deg) = short(poses);
    let managed = (2.0 - (cm / SHORT_CM).max(deg / SHORT_DEG)).clamp(0.0, 1.0);
    // And only where plain physics misses visibly: a result that already reads is left alone.
    let visible = cm > VISIBLE_CM || deg > VISIBLE_DEG;
    let keep = if visible { physics.snap.clamp(0.0, 1.0) * managed } else { 0.0 };
    load.corrected = keep > 0.0;
    if keep > 0.0 {
        for ((pose, meant), drawn) in poses.iter_mut().zip(&target).zip(drawn(&target, hits)).skip(1) {
            let x = keep * drawn;
            pose.hips = pose.hips.lerp(meant.hips, x);
            pose.chest_turn = pose.chest_turn.lerp(meant.chest_turn, x);
            pose.waist_turn = pose.waist_turn.lerp(meant.waist_turn, x);
            pose.right_hand = pose.right_hand.lerp(meant.right_hand, x);
            pose.left_hand = pose.left_hand.lerp(meant.left_hand, x);
            pose.blade = pose.blade.lerp(meant.blade, x).normalize_or(meant.blade);
            pose.left_blade = pose.left_blade.lerp(meant.left_blade, x).normalize_or(meant.left_blade);
        }
    }
    (load.hand_short_cm, load.weapon_short_deg) = short(poses);
    load
}

/// How much each frame is one the eye rests on: 1 at a hit and once a pose is held, easing off
/// on both sides so that nothing jumps.
fn drawn(target: &[Pose], hits: &[usize]) -> Vec<f32> {
    let mut still = 0;
    let mut weight: Vec<f32> = (0..target.len())
        .map(|i| {
            let (a, b) = (&target[i.saturating_sub(1)], &target[i]);
            let resting = a.right_hand.distance(b.right_hand) < 0.006
                && a.hips.distance(b.hips) < 0.006
                && a.blade.angle_between(b.blade) < 0.03;
            still = if resting { still + 1 } else { 0 };
            if hits.contains(&i) { 1.0 } else { (still as f32 / 6.0).min(1.0) }
        })
        .collect();
    for i in 1..weight.len() {
        weight[i] = weight[i].max(weight[i - 1] - EASE);
    }
    for i in (1..weight.len()).rev() {
        weight[i - 1] = weight[i - 1].max(weight[i] - EASE);
    }
    weight
}
