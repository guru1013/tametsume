//! Poses with every value filled in, converted to model space.

use crate::hand::Hand;
use crate::spec::{Arms, Kind, MotionSpec, PoseSpec, V3};
use glam::{Quat, Vec2, Vec3};

/// `[right, up, forward]` to model space (the character faces -Z).
pub fn model(v: V3) -> Vec3 {
    Vec3::new(v[0], v[1], -v[2])
}

#[derive(Clone, Copy)]
pub struct Pose {
    pub hips: Vec3,
    pub spin: f32,
    /// Whole-body turns about the pelvis: head over heels, and sideways.
    pub flip: f32,
    pub tumble: f32,
    /// Yaw, pitch, roll in degrees.
    pub hips_turn: Vec3,
    pub chest_turn: Vec3,
    /// The chest turn as the lower spine sees it: the same at keys, slightly earlier between.
    pub waist_turn: Vec3,
    pub head_turn: Vec3,
    pub right_hand: Vec3,
    pub right_elbow: Vec3,
    pub blade: Vec3,
    pub left_hand: Vec3,
    pub left_blade: Vec3,
    pub left_elbow: Vec3,
    /// A free left hand's wrist, degrees [bend, sideways].
    pub left_wrist: Vec2,
    /// 0..1, so grabbing and releasing the grip blends.
    pub two_handed: f32,
    /// 0 standing on the floor, 1 off it.
    pub air: f32,
    /// Hand shapes, left then right.
    pub fingers: [Hand; 2],
    pub feet: [Vec3; 2],
    pub foot_turn: [Vec2; 2],
    /// Degrees between the forearm and the weapon the solver steers toward, and how firmly:
    /// 0 when only the default band applies, 1 when the pose wrote `grip`.
    pub grip: f32,
    pub grip_firm: f32,
    /// Where each knee is aimed, left then right; zero leaves it to the solver, and between a
    /// key that aims it and one that does not, the aim fades with the vector's length.
    pub knees: [Vec3; 2],
}

/// Where a sword hand holds its blade against the forearm when nothing else says: the middle
/// of the band captured katana cuts keep (forearm to blade 71 to 107 degrees, 78 at the median).
pub const GRIP: f32 = 80.0;

impl Default for Pose {
    fn default() -> Self {
        Pose {
            hips: Vec3::ZERO,
            spin: 0.0,
            flip: 0.0,
            tumble: 0.0,
            hips_turn: Vec3::ZERO,
            chest_turn: Vec3::ZERO,
            waist_turn: Vec3::ZERO,
            head_turn: Vec3::ZERO,
            right_hand: model([0.22, 0.80, 0.02]),
            right_elbow: model([0.5, -0.2, -1.0]).normalize(),
            blade: model([0.1, -0.5, 1.0]).normalize(),
            left_hand: model([-0.22, 0.80, 0.02]),
            left_elbow: model([-0.5, -0.2, -1.0]).normalize(),
            left_wrist: Vec2::ZERO,
            left_blade: model([-0.1, -0.5, 1.0]).normalize(),
            two_handed: 0.0,
            air: 0.0,
            fingers: [Hand::RELAX, Hand::GRIP],
            feet: [model([-0.09, 0.101, 0.0]), model([0.09, 0.101, 0.0])],
            foot_turn: [Vec2::ZERO; 2],
            grip: GRIP,
            grip_firm: 0.0,
            knees: [Vec3::ZERO; 2],
        }
    }
}

/// The least `grip` a pose may write: 30, the solver's own floor and kendo's guard, except in a
/// carry, where the arm hangs about 20 degrees off the body and the sword about 40 (a
/// reviewer's estimate; the carry kind rejects under 15 as in line).
pub fn least_grip(spec: &MotionSpec) -> f32 {
    if spec.kind.as_deref() == Some("carry") { 20.0 } else { 30.0 }
}

fn apply(pose: &mut Pose, s: &PoseSpec, least_grip: f32) -> Result<(), String> {
    let direction = |v: V3| model(v).normalize_or_zero();
    if let Some(v) = s.hips { pose.hips = model(v) }
    if let Some(v) = s.spin { pose.spin = v }
    if let Some(v) = s.flip { pose.flip = v }
    if let Some(v) = s.tumble { pose.tumble = v }
    if let Some(v) = s.hips_turn { pose.hips_turn = v.into() }
    if let Some(v) = s.chest_turn { pose.chest_turn = v.into() }
    if let Some(v) = s.head_turn { pose.head_turn = v.into() }
    if let Some(v) = s.right_hand { pose.right_hand = model(v) }
    if let Some(v) = s.right_elbow { pose.right_elbow = direction(v) }
    if let Some(v) = s.blade { pose.blade = direction(v) }
    if let Some(v) = s.left_hand { pose.left_hand = model(v) }
    if let Some(v) = s.left_blade { pose.left_blade = direction(v) }
    if let Some(v) = s.left_elbow { pose.left_elbow = direction(v) }
    if let Some(v) = s.left_wrist { pose.left_wrist = v.into() }
    if let Some(v) = s.two_handed { pose.two_handed = if v { 1.0 } else { 0.0 } }
    if let Some(v) = s.air { pose.air = if v { 1.0 } else { 0.0 } }
    if let Some(v) = s.left_foot { pose.feet[0] = model(v) }
    if let Some(v) = s.right_foot { pose.feet[1] = model(v) }
    if let Some(v) = s.left_foot_turn { pose.foot_turn[0] = v.into() }
    if let Some(v) = s.right_foot_turn { pose.foot_turn[1] = v.into() }
    if let Some(v) = s.grip {
        if !(least_grip..=150.0).contains(&v) {
            return Err(format!("`grip` = {v} must be between {least_grip} and 150 degrees{}", if least_grip > 20.0 { " (20 in a `carry`)" } else { "" }));
        }
        pose.grip = v;
        pose.grip_firm = 1.0;
    }
    if let Some(v) = s.left_knee { pose.knees[0] = direction(v) }
    if let Some(v) = s.right_knee { pose.knees[1] = direction(v) }
    if let Some(v) = &s.left_fingers { pose.fingers[0] = Hand::parse(v)? }
    if let Some(v) = &s.right_fingers { pose.fingers[1] = Hand::parse(v)? }
    described(pose, s)
}

/// Lengths of the body positions are written for: hip joint to ankle, shoulder to wrist.
const LEG: f32 = 0.77;
const ARM: f32 = 0.43;
/// The right shoulder joint from the middle of the upper chest, model space.
const SHOULDER: Vec3 = Vec3::new(0.11, 0.05, 0.03);
/// Ankle height of a foot flat on the floor.
const ANKLE: f32 = 0.101;

/// The described fields of a pose, turned into its numbers. `reach` waits for the whole pose
/// (`reached`), since the shoulder is wherever the rest of it puts the trunk.
fn described(pose: &mut Pose, s: &PoseSpec) -> Result<(), String> {
    use crate::spec::{Lean, Side};
    if let Some(c) = s.crouch {
        if !(0.0..=0.8).contains(&c) {
            return Err(format!("`crouch` = {c} is a share of the leg, 0 to 0.8"));
        }
        pose.hips.y = -c * LEG;
    }
    if let Some(l) = s.lean {
        // The pelvis tips about half a lean, the spine above it the rest. A lean written as
        // one number is forward only and leaves the sideways tilt as it was.
        let (forward, right) = match l {
            Lean::Forward(f) => (f, None),
            Lean::Both([f, r]) => (f, Some(r)),
        };
        pose.hips_turn.y = forward * 0.5;
        pose.chest_turn.y = forward * 0.5;
        if let Some(r) = right {
            pose.hips_turn.z = r * 0.5;
            pose.chest_turn.z = r * 0.5;
        }
    }
    if let Some(f) = s.face {
        pose.hips_turn.x = f;
    }
    if let Some(t) = s.twist {
        pose.chest_turn.x = t;
    }
    if let Some(st) = s.stance {
        let (x, z) = (pose.hips.x, pose.hips.z);
        let ahead = |side: Side| if side == st.front { st.depth / 2.0 } else { -st.depth / 2.0 };
        pose.feet[0] = Vec3::new(x - st.width / 2.0, ANKLE, z - ahead(Side::Left));
        pose.feet[1] = Vec3::new(x + st.width / 2.0, ANKLE, z - ahead(Side::Right));
    }
    if let Some(st) = s.step {
        let i = if st.foot == Side::Left { 0 } else { 1 };
        let out = if st.foot == Side::Left { -1.0 } else { 1.0 };
        pose.feet[i] += Vec3::new(st.side * out, st.up, -st.forward);
    }
    Ok(())
}

/// A named direction of the body, or a written one, for a hand on `side`, in model space.
fn toward(t: &crate::spec::Toward, side: crate::spec::Side) -> Result<Vec3, String> {
    use crate::spec::{Side, Toward};
    let out = if side == Side::Left { -1.0 } else { 1.0 };
    let v = match t {
        Toward::Vector(v) => model(*v),
        Toward::Named(name) => {
            let mut v = Vec3::ZERO;
            for word in name.split(['_', '+', ' ']).filter(|w| !w.is_empty()) {
                v += match word {
                    "forward" => Vec3::NEG_Z,
                    "back" => Vec3::Z,
                    "up" => Vec3::Y,
                    "down" => Vec3::NEG_Y,
                    "out" => Vec3::X * out,
                    "across" => Vec3::X * -out,
                    w => return Err(format!("`toward` = \"{name}\": `{w}` is not a direction (forward, back, up, down, out, across)")),
                };
            }
            v
        }
    };
    if v.length() < 1e-3 {
        return Err("`toward` must point somewhere".into());
    }
    Ok(v.normalize())
}

/// A hand `reach` sends out from its shoulder, where the pose's trunk has the shoulder.
fn reached(pose: &Pose, r: &crate::spec::Reach) -> Result<Vec3, String> {
    if !(0.2..=1.0).contains(&r.extend) {
        return Err(format!("`extend` = {} is a share of the arm, 0.2 to 1", r.extend));
    }
    let (chest, at) = chest_of(pose);
    let side = if r.hand == crate::spec::Side::Left { Vec3::new(-1.0, 1.0, 1.0) } else { Vec3::ONE };
    let shoulder = at + chest * (SHOULDER * side);
    // A wrist a hair short of the arm's full length: a locked-straight elbow reads as stiff
    // and leaves the solver nothing to bend.
    Ok(shoulder + toward(&r.toward, r.hand)? * ARM * r.extend.min(0.98))
}

pub fn resolve(spec: &MotionSpec, name: &str) -> Result<Pose, String> {
    let mut chain = Vec::new();
    let mut next = Some(name.to_string());
    while let Some(n) = next {
        if chain.len() > spec.poses.len() {
            return Err(format!("pose `{name}`: `from` forms a loop"));
        }
        let p = spec.poses.get(&n).ok_or(format!("unknown pose `{n}`"))?;
        chain.push(p);
        next = p.from.clone();
    }
    let mut pose = Pose::default();
    match spec.weapon.kind {
        Kind::Dual => pose.fingers[0] = Hand::GRIP,
        Kind::Pistol => pose.fingers[1] = Hand::TRIGGER,
        Kind::Empty => pose.fingers[1] = Hand::RELAX,
        _ => {}
    }
    if spec.float.is_some() {
        // Legs left to hang: knees soft, toes pointed, one a little higher and further back.
        pose.air = 1.0;
        pose.feet = [model([-0.08, 0.34, -0.17]), model([0.08, 0.27, -0.07])];
        pose.foot_turn = [Vec2::new(-6.0, 35.0), Vec2::new(8.0, 28.0)];
    }
    for p in chain.iter().rev() {
        apply(&mut pose, p, least_grip(spec))?;
    }
    if spec.weapon.kind == Kind::Empty && pose.two_handed > 0.0 {
        return Err(format!("pose `{name}`: `two_handed` needs a weapon, and `kind` is \"empty\""));
    }
    // `chain` runs from this pose to its oldest ancestor: the nearest one that says wins.
    pose.waist_turn = chain.iter().find_map(|p| p.waist_turn).map_or(pose.chest_turn, Into::into);
    if chain.iter().find_map(|p| p.arms) == Some(Arms::Chest) {
        from_chest(&mut pose);
    }
    // Each hand goes where the nearest pose that places it says: a written hand, or a reach.
    for side in [crate::spec::Side::Right, crate::spec::Side::Left] {
        let written = |p: &PoseSpec| if side == crate::spec::Side::Right { p.right_hand.is_some() } else { p.left_hand.is_some() };
        let reach = |p: &PoseSpec| p.reach.as_ref().and_then(|r| r.all().iter().find(|r| r.hand == side).cloned());
        let nearest = chain.iter().find(|p| written(p) || reach(p).is_some());
        if let Some(r) = nearest.and_then(|p| if written(p) { None } else { reach(p) }) {
            let hand = reached(&pose, &r)?;
            if side == crate::spec::Side::Right { pose.right_hand = hand } else { pose.left_hand = hand }
        }
    }
    Ok(pose)
}

/// Pelvis and upper-chest height of the body positions are written for.
const PELVIS: f32 = 0.91;
const CHEST: f32 = 1.22;

/// The rotation of the upper chest, and where its middle is, over the floor under the pelvis.
pub fn chest_of(pose: &Pose) -> (Quat, Vec3) {
    let hips = turn(pose.hips_turn);
    let chest = hips * turn(pose.chest_turn);
    // The spine bends along its length, so the chest is carried by about two thirds of the turn.
    let carried = hips * Quat::IDENTITY.slerp(turn(pose.chest_turn), 0.67);
    let pelvis = Vec3::new(0.0, PELVIS + pose.hips.y, 0.0);
    (chest, pelvis + carried * Vec3::new(0.0, CHEST - PELVIS, 0.0))
}

/// Arms written from the chest of a body standing straight, moved to where the trunk has put it.
fn from_chest(pose: &mut Pose) {
    let (chest, at) = chest_of(pose);
    let rest = Vec3::new(0.0, CHEST, 0.0);
    pose.right_hand = at + chest * (pose.right_hand - rest);
    pose.left_hand = at + chest * (pose.left_hand - rest);
    pose.right_elbow = chest * pose.right_elbow;
    pose.left_elbow = chest * pose.left_elbow;
    pose.blade = chest * pose.blade;
    pose.left_blade = chest * pose.left_blade;
}

/// The other way: a hand over the floor seen from the chest of a body standing straight.
pub fn to_chest(pose: &Pose, hand: Vec3) -> Vec3 {
    let (chest, at) = chest_of(pose);
    Vec3::new(0.0, CHEST, 0.0) + chest.inverse() * (hand - at)
}

/// Rotation for `[yaw, pitch, roll]` degrees: positive turns right, leans forward, leans right.
pub fn turn(t: Vec3) -> Quat {
    Quat::from_rotation_y(-t.x.to_radians())
        * Quat::from_rotation_x(-t.y.to_radians())
        * Quat::from_rotation_z(-t.z.to_radians())
}
