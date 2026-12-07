//! Turn a pose into bone rotations: two-bone IK for arms and legs, a natural wrist for the grip.

use crate::hand::Hand;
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

pub fn solve(skeleton: &Skeleton, pose: &Pose, weapon: &Weapon) -> Solved {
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
    let (upper, mut lower, elbow, wrist, over) =
        two_bone(arm, pose.right_hand + carry, pose.right_elbow);
    overreach[0] = over;
    miss[0] = toward(wrist, pose.right_hand + carry);

    // Grip: a weapon leaves the fist at a right angle to the fingers, and the fingers
    // continue the forearm as far as the weapon's direction allows. A pistol instead
    // points where the fingers do, slide up.
    let blade = pose.blade;
    let forearm = (wrist - elbow).normalize();
    let (fingers, hand) = if weapon.kind == Kind::Pistol {
        (blade, aim(Vec3::X, Vec3::NEG_Z, blade, Vec3::Y))
    } else {
        let fingers = (forearm - blade * forearm.dot(blade)).normalize_or(blade.any_orthonormal_vector());
        let (sin, cos) = weapon.tilt.to_radians().sin_cos();
        (fingers, aim(Vec3::X, Vec3::new(0.0, -sin, -cos), fingers, blade))
    };
    let wrist_bend = forearm.angle_between(fingers).to_degrees();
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
    let (upper, mut lower, elbow, wrist, over) = two_bone(arm, target, pose.left_elbow);
    overreach[1] = over;
    miss[1] = toward(wrist, target);
    let forearm = (wrist - elbow).normalize();
    let free = if weapon.kind == Kind::Dual {
        let blade = pose.left_blade;
        let fingers = (forearm - blade * forearm.dot(blade)).normalize_or(blade.any_orthonormal_vector());
        aim(Vec3::NEG_X, Vec3::NEG_Z, fingers, blade)
    } else {
        lower
    };
    let held = aim(Vec3::NEG_X, Vec3::NEG_Z, along_hand, blade);
    let hand = free.slerp(held, pose.two_handed);
    let roll = twist(hand * lower.inverse(), forearm);
    lower = Quat::IDENTITY.slerp(roll, 0.5) * lower;
    rotation[LUpperArm as usize] = upper;
    rotation[LLowerArm as usize] = lower;
    rotation[LHand as usize] = hand;
    position[LLowerArm as usize] = elbow;
    position[LHand as usize] = wrist;
    let off = (weapon.kind == Kind::Dual).then(|| {
        let grip = wrist + hand * Vec3::new(-0.07, -0.02, 0.0);
        [grip, grip + (hand * Vec3::NEG_Z) * weapon.length]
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
    Solved { rotation, position, grip, tip, pommel, kind: weapon.kind, off, overreach, miss, wrist_bend }
}
