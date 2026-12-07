//! Turn a pose into bone rotations: two-bone IK for arms and legs, a natural wrist for the grip.

use crate::hand::Hand;
use crate::limits::{pronation, twist as twist_deg, wrist as wrist_angles};
use crate::pose::{Pose, turn};
use crate::skeleton::{Bone, COUNT, PARENTS, Skeleton, finger};
use crate::spec::{Kind, Weapon};
use glam::{Mat3, Quat, Vec3};

#[derive(Clone)]
pub struct Solved {
    /// Each bone's rotation away from the T-pose, in model space.
    pub rotation: [Quat; COUNT],
    pub position: [Vec3; COUNT],
    /// Where the right hand holds the weapon, and the blade tip.
    pub grip: Vec3,
    pub tip: Vec3,
    pub pommel: Vec3,
    pub kind: Kind,
    /// Grip and tip of the second sword.
    pub off: Option<[Vec3; 2]>,
    /// How far (m) the requested hand or foot was beyond the limb's reach.
    pub overreach: [f32; 4],
    /// What to add to each requested position to bring it within reach, `[right, up, forward]`.
    pub miss: [Vec3; 4],
    pub wrist_bend: f32,
    /// How each arm settled, left then right, for the next frame to start from.
    pub arms: [ArmMemory; 2],
    /// Degrees each hand had to turn from what was authored for a body to manage it, left
    /// then right. On the right that moves the weapon; on the left, a two-handed grip.
    pub gave: [f32; 2],
    /// The direction the weapon really points, `[right, up, forward]`.
    pub blade_used: Vec3,
}

fn frame(axis: Vec3, pole: Vec3) -> Mat3 {
    let x = axis.normalize();
    let y = (pole - x * pole.dot(x)).normalize_or(x.any_orthonormal_vector());
    Mat3::from_cols(x, y, x.cross(y))
}

/// Rotation taking (rest axis, rest pole) onto (axis, pole).
fn aim(rest_axis: Vec3, rest_pole: Vec3, axis: Vec3, pole: Vec3) -> Quat {
    Quat::from_mat3(&(frame(axis, pole) * frame(rest_axis, rest_pole).transpose())).normalize()
}

#[derive(Clone, Copy)]
struct Limb {
    root: Vec3,
    lengths: [f32; 2],
    rest: [Vec3; 2],
    rest_pole: Vec3,
}

/// Returns (upper rotation, lower rotation, middle joint, end joint, overreach).
fn two_bone(limb: Limb, target: Vec3, pole: Vec3) -> (Quat, Quat, Vec3, Vec3, f32) {
    let [a, b] = limb.lengths;
    let to = target - limb.root;
    let distance = to.length();
    let reach = distance.clamp((a - b).abs() + 0.01, a + b - 0.001);
    let along = to.normalize_or(Vec3::NEG_Y);
    let bend = (pole - along * pole.dot(along)).normalize_or(along.any_orthonormal_vector());
    let cos = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
    let middle = limb.root + along * (a * cos) + bend * (a * (1.0 - cos * cos).sqrt());
    let end = limb.root + along * reach;
    let upper = aim(limb.rest[0], limb.rest_pole, middle - limb.root, bend);
    let lower = aim(limb.rest[1], limb.rest_pole, end - middle, bend);
    (upper, lower, middle, end, (distance - (a + b)).max(0.0))
}

/// The twist part of `q` around `axis`.
fn twist(q: Quat, axis: Vec3) -> Quat {
    let projected = axis * Vec3::new(q.x, q.y, q.z).dot(axis);
    Quat::from_xyzw(projected.x, projected.y, projected.z, q.w).normalize()
}

struct Arm {
    upper: Quat,
    lower: Quat,
    elbow: Vec3,
    wrist: Vec3,
    over: f32,
    hand: Quat,
    memory: ArmMemory,
    gave: f32,
}

#[derive(Clone, Copy, Default)]
pub struct ArmMemory {
    /// Degrees the elbow was swung from the authored hint.
    swivel: f32,
    /// Degrees the forearm roll was held back.
    held: f32,
}

/// Turn a wanted hand until the forearm and wrist can take it. Returns the hand and the
/// degrees of forearm roll held back, which keeps the choice on one side from frame to frame.
fn within_anatomy(upper: Vec3, forearm: Vec3, mut hand: Quat, side: f32, previous: f32) -> (Quat, f32) {
    const ROLL: f32 = 100.0;
    let mut held = 0.0;
    if let Some(roll) = pronation(upper, forearm, hand, side) {
        if roll.abs() > ROLL {
            // Past half a turn either way round gets back into range; stay with the last one.
            let near = ROLL.copysign(roll) - roll;
            let far = -ROLL.copysign(roll) - (roll - 360f32.copysign(roll));
            let score = |c: f32| c.abs() + (c - previous).abs();
            held = if score(near) <= score(far) { near } else { far };
        }
        // Fade in as the elbow bends: a straight arm takes its roll from the shoulder.
        let hinge = upper.normalize().cross(forearm).length();
        held *= ((hinge - 0.3) / 0.2).clamp(0.0, 1.0);
        hand = Quat::from_axis_angle(forearm, held.to_radians()) * hand;
    }
    let [bend, sideways] = wrist_angles(forearm, hand, side);
    let (b, s) = (bend.clamp(-70.0, 75.0), sideways.clamp(-40.0, 45.0));
    if (b, s) != (bend, sideways) {
        let (b, s) = (b.to_radians(), s.to_radians());
        let wanted = Vec3::new(side * s.cos() * b.cos(), s.cos() * b.sin(), -s.sin());
        hand *= Quat::from_rotation_arc(wanted, hand.inverse() * forearm);
    }
    (hand.normalize(), held)
}

/// Solve an arm and its hand together. The elbow hint is only a wish: the elbow swings
/// about the shoulder-wrist line to where the forearm and wrist can really take the hand,
/// the way a person adjusts their elbow to hold something.
fn reach_with_hand(
    limb: Limb,
    target: Vec3,
    pole: Vec3,
    chest: Quat,
    side: f32,
    previous: Option<ArmMemory>,
    hand_for: impl Fn(Vec3, Quat) -> Quat,
) -> Arm {
    let along = Vec3::X * side;
    let axis = (target - limb.root).normalize_or(Vec3::NEG_Y);
    let over_range = |angle: f32, limit: f32| ((angle.abs() - limit).max(0.0) / 20.0).powi(2);
    let mut best: Option<(f32, Arm)> = None;
    for step in -30..=30 {
        let swivel = step as f32 * 5.0;
        let turned = Quat::from_axis_angle(axis, swivel.to_radians()) * pole;
        let (upper, lower, elbow, wrist, over) = two_bone(limb, target, turned);
        let forearm = (wrist - elbow).normalize();
        let wanted = hand_for(forearm, lower);
        let (hand, held) = within_anatomy(elbow - limb.root, forearm, wanted, side, previous.map_or(0.0, |p| p.held));
        let gave = wanted.angle_between(hand).to_degrees();
        // The same measures the report uses; on a straight arm, how wrung the skin would be.
        let roll = pronation(elbow - limb.root, forearm, hand, side).unwrap_or_else(|| {
            twist_deg(upper.inverse() * lower, along) + twist_deg(lower.inverse() * hand, along)
        });
        let [bend, sideways] = wrist_angles(forearm, hand, side);
        // A bent elbow shows where it is, so moving it from the hint costs; a straight
        // arm can roll in the shoulder for free.
        let bent = (elbow - limb.root).normalize().cross(forearm).length();
        let mut cost = over_range(roll, 70.0)
            + over_range(bend, 55.0) * 2.0
            + over_range(sideways, 25.0) * 2.0
            + over_range(twist_deg(chest.inverse() * upper, along), 100.0)
            + bent * (swivel / 60.0).powi(2) * 0.6
            // Moving the elbow is cheaper than not doing what was authored.
            + (gave / 20.0).powi(2) * 1.5;
        if let Some(p) = previous {
            // Smooth from frame to frame, though a violent swing may carry the elbow far.
            cost += (((swivel - p.swivel) / 30.0).powi(2) + ((held - p.held) / 30.0).powi(2)) * 0.5;
        }
        if best.as_ref().is_none_or(|(c, _)| cost < *c) {
            best = Some((cost, Arm {
                upper, lower, elbow, wrist, over, hand, gave,
                memory: ArmMemory { swivel, held },
            }));
        }
    }
    best.expect("at least one candidate").1
}

pub fn solve(skeleton: &Skeleton, pose: &Pose, weapon: &Weapon, previous: Option<[ArmMemory; 2]>) -> Solved {
    use Bone::*;
    let mut rotation = [Quat::IDENTITY; COUNT];
    let mut position = skeleton.rest;

    let hips = turn(pose.hips_turn);
    let part = |k: f32| (hips * Quat::IDENTITY.slerp(turn(pose.chest_turn), k)).normalize();
    rotation[Hips as usize] = hips;
    let waist = |k: f32, mix: f32| {
        let target = turn(pose.waist_turn.lerp(pose.chest_turn, mix));
        (hips * Quat::IDENTITY.slerp(target, k)).normalize()
    };
    rotation[Spine as usize] = waist(0.34, 0.0);
    rotation[Chest as usize] = waist(0.67, 0.5);
    let chest = part(1.0);
    rotation[UpperChest as usize] = chest;
    let head = turn(pose.head_turn);
    rotation[Neck as usize] = chest.slerp(head, 0.5);
    rotation[Head as usize] = head;
    rotation[LShoulder as usize] = chest;
    rotation[RShoulder as usize] = chest;
    position[Hips as usize] = skeleton.rest[Hips as usize] + pose.hips;

    let place = |position: &mut [Vec3; COUNT], rotation: &[Quat; COUNT], bone: usize| {
        let parent = PARENTS[bone] as usize;
        position[bone] = position[parent] + rotation[parent] * skeleton.offset(bone);
    };
    for bone in [Spine, Chest, UpperChest, Neck, Head, LShoulder, RShoulder, LUpperArm, RUpperArm,
        LUpperLeg, RUpperLeg]
    {
        place(&mut position, &rotation, bone as usize);
    }

    // Hand targets travel with the pelvis across the ground.
    let carry = Vec3::new(pose.hips.x, 0.0, pose.hips.z);
    let limb = |position: &[Vec3; COUNT], root: Bone, mid: Bone, end: Bone, pole: Vec3| {
        let (u, m, e) = (skeleton.offset(mid as usize), skeleton.offset(end as usize), root);
        Limb {
            root: position[e as usize],
            lengths: [u.length(), m.length()],
            rest: [u, m],
            rest_pole: pole,
        }
    };

    // The collarbone helps the arm: it shrugs for a raised hand and rolls into a reach.
    let shrug = |position: &mut [Vec3; COUNT], rotation: &mut [Quat; COUNT], side: usize, target: Vec3| {
        let [shoulder, upper, lower, hand] = [[LShoulder, LUpperArm, LLowerArm, LHand],
            [RShoulder, RUpperArm, RLowerArm, RHand]][side].map(|b| b as usize);
        let length = skeleton.offset(lower).length() + skeleton.offset(hand).length();
        let to = chest.inverse() * (target - position[upper]) / length;
        let outward = if side == 0 { -1.0 } else { 1.0 };
        let raise = (to.y * 28.0).clamp(-5.0, 24.0);
        // Reaching forward, or across the body, rounds the shoulder forward.
        let forward = ((-to.z).max(0.0) * 12.0 + (-to.x * outward).max(0.0) * 14.0 - to.z.max(0.0) * 10.0)
            .clamp(-10.0, 18.0);
        rotation[shoulder] = chest
            * Quat::from_rotation_z((outward * raise).to_radians())
            * Quat::from_rotation_y((outward * forward).to_radians());
        place(position, rotation, upper);
    };

    let mut overreach = [0.0; 4];
    let mut miss = [Vec3::ZERO; 4];
    let toward = |end: Vec3, target: Vec3| Vec3::new(end.x - target.x, end.y - target.y, target.z - end.z);

    // Right arm. The elbow's rest "point" direction is backward (+Z).
    shrug(&mut position, &mut rotation, 1, pose.right_hand + carry);
    let arm = limb(&position, RUpperArm, RLowerArm, RHand, Vec3::Z);

    // Grip: a weapon leaves the fist at a right angle to the fingers, and the fingers
    // continue the forearm as far as the weapon's direction allows. A pistol instead
    // points where the fingers do, slide up.
    let blade = pose.blade;
    let (lean_sin, lean_cos) = weapon.lean.to_radians().sin_cos();
    // Fingers that follow the forearm while holding something that points `blade`.
    let hold = move |blade: Vec3, forearm: Vec3, fallback: Vec3| {
        blade * lean_sin + (forearm - blade * forearm.dot(blade)).normalize_or(fallback) * lean_cos
    };
    let fingers_for = |forearm: Vec3| {
        if weapon.kind == Kind::Pistol {
            blade
        } else {
            hold(blade, forearm, blade.any_orthonormal_vector())
        }
    };
    // The weapon's direction in the hand's own frame.
    let held_along = if weapon.kind == Kind::Pistol {
        Vec3::X
    } else {
        let (sin, cos) = weapon.tilt.to_radians().sin_cos();
        Vec3::new(lean_sin, -sin * lean_cos, -cos * lean_cos)
    };
    let right = reach_with_hand(arm, pose.right_hand + carry, pose.right_elbow, chest, 1.0, previous.map(|p| p[1]),
        |forearm, _| {
            if weapon.kind == Kind::Pistol {
                aim(Vec3::X, Vec3::NEG_Z, blade, Vec3::Y)
            } else {
                aim(Vec3::X, held_along, fingers_for(forearm), blade)
            }
        });
    let Arm { upper, mut lower, elbow, wrist, over, hand, memory: right_memory, gave: right_gave } = right;
    overreach[0] = over;
    miss[0] = toward(wrist, pose.right_hand + carry);
    let forearm = (wrist - elbow).normalize();
    let wrist_bend = forearm.angle_between(hand * Vec3::X).to_degrees();
    // From here on the weapon is where the hand really holds it.
    let blade = (hand * held_along).normalize();
    // Share the wrist's roll with the forearm so the skin does not pinch.
    let roll = twist(hand * lower.inverse(), forearm);
    lower = Quat::IDENTITY.slerp(roll, 0.5) * lower;
    rotation[RUpperArm as usize] = upper;
    rotation[RLowerArm as usize] = lower;
    rotation[RHand as usize] = hand;
    position[RLowerArm as usize] = elbow;
    position[RHand as usize] = wrist;

    let grip = wrist + hand * Vec3::new(0.07, -0.02, 0.0);
    let tip = grip + blade * weapon.length;
    let pommel = grip - blade * weapon.handle;

    // Left arm: free, or holding the handle below the right hand.
    let on_grip = grip - blade * weapon.gap;
    let across = (on_grip - position[LUpperArm as usize]).normalize();
    let along_hand = (across - blade * across.dot(blade)).normalize_or(blade.any_orthonormal_vector());
    let target = (pose.left_hand + carry).lerp(on_grip - along_hand * 0.07, pose.two_handed);
    shrug(&mut position, &mut rotation, 0, target);
    let arm = limb(&position, LUpperArm, LLowerArm, LHand, Vec3::Z);
    let around = |forearm: Vec3| hold(blade, forearm, along_hand);
    // First pass finds the forearm; the wrist then moves so the palm stays on the haft.
    let target = if pose.two_handed > 0.0 {
        let (_, _, elbow, wrist, _) = two_bone(arm, target, pose.left_elbow);
        let seated = on_grip - around((wrist - elbow).normalize()) * 0.07;
        (pose.left_hand + carry).lerp(seated, pose.two_handed)
    } else {
        target
    };
    let left = reach_with_hand(arm, target, pose.left_elbow, chest, -1.0, previous.map(|p| p[0]),
        |forearm, lower| {
            let free = if weapon.kind == Kind::Dual {
                let blade = pose.left_blade;
                let fingers = hold(blade, forearm, blade.any_orthonormal_vector());
                aim(Vec3::NEG_X, Vec3::NEG_Z, fingers, blade)
            } else {
                lower
            };
            free.slerp(aim(Vec3::NEG_X, Vec3::NEG_Z, around(forearm), blade), pose.two_handed)
        });
    let Arm { upper, mut lower, elbow, wrist, over, hand, memory: left_memory, gave: left_gave } = left;
    overreach[1] = over;
    miss[1] = toward(wrist, target);
    let forearm = (wrist - elbow).normalize();
    let roll = twist(hand * lower.inverse(), forearm);
    lower = Quat::IDENTITY.slerp(roll, 0.5) * lower;
    rotation[LUpperArm as usize] = upper;
    rotation[LLowerArm as usize] = lower;
    rotation[LHand as usize] = hand;
    position[LLowerArm as usize] = elbow;
    position[LHand as usize] = wrist;
    let off = (weapon.kind == Kind::Dual).then(|| {
        let grip = wrist + hand * Vec3::new(-0.07, -0.02, 0.0);
        [grip, grip + (hand * Vec3::new(-lean_sin, 0.0, -lean_cos)) * weapon.length]
    });

    // Legs. The knee points forward (-Z), slightly following the foot.
    for (s, [up, low, foot, toe]) in [
        [LUpperLeg, LLowerLeg, LFoot, LToe],
        [RUpperLeg, RLowerLeg, RFoot, RToe],
    ]
    .into_iter()
    .enumerate()
    {
        let yaw = pose.foot_turn[s].x;
        let facing = turn(Vec3::new(yaw, 0.0, 0.0));
        let pole = (facing * Vec3::NEG_Z + hips * Vec3::NEG_Z * 0.4).normalize();
        let leg = limb(&position, up, low, foot, Vec3::NEG_Z);
        let (upper, lower, knee, ankle, over) = two_bone(leg, pose.feet[s], pole);
        overreach[2 + s] = over;
        miss[2 + s] = toward(ankle, pose.feet[s]);
        rotation[up as usize] = upper;
        rotation[low as usize] = lower;
        rotation[foot as usize] = turn(Vec3::new(yaw, pose.foot_turn[s].y, 0.0));
        // Toes stay flat on the floor, and point with the foot once it leaves it.
        let tiptoe = 0.12 * pose.foot_turn[s].y.max(0.0).to_radians().sin();
        let height = pose.feet[s].y - skeleton.rest[foot as usize].y - tiptoe;
        let airborne = ((height - 0.04) / 0.1).clamp(0.0, 1.0);
        rotation[toe as usize] = facing.slerp(rotation[foot as usize], airborne);
        position[low as usize] = knee;
        position[foot as usize] = ankle;
        place(&mut position, &rotation, toe as usize);
    }

    // Fingers last: they hang off the finished hands.
    let shapes = [pose.fingers[0].lerp(Hand::GRIP, pose.two_handed), pose.fingers[1]];
    for side in 0..2 {
        let hand = rotation[if side == 0 { LHand } else { RHand } as usize];
        for (digit, local) in shapes[side].rotations(skeleton, side).into_iter().enumerate() {
            for (joint, q) in local.into_iter().enumerate() {
                let bone = finger(side, digit, joint);
                rotation[bone] = hand * q;
                place(&mut position, &rotation, bone);
            }
        }
    }

    let spin = turn(Vec3::new(pose.spin, 0.0, 0.0));
    let rotation = rotation.map(|q| spin * q);
    let position = position.map(|p| spin * p);
    let off = off.map(|o| o.map(|p| spin * p));
    let (grip, tip, pommel) = (spin * grip, spin * tip, spin * pommel);
    let arms = [left_memory, right_memory];
    // A free hand has nothing authored to fall short of.
    let gave = [if pose.two_handed > 0.5 || weapon.kind == Kind::Dual { left_gave } else { 0.0 }, right_gave];
    let blade_used = Vec3::new(blade.x, blade.y, -blade.z);
    Solved {
        rotation, position, grip, tip, pommel, kind: weapon.kind, off, overreach, miss, wrist_bend,
        arms, gave, blade_used,
    }
}
