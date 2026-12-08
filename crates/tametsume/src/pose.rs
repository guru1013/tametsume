//! Poses with every value filled in, converted to model space.

use crate::hand::Hand;
use crate::spec::{Kind, MotionSpec, PoseSpec, V3};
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
    /// 0..1, so grabbing and releasing the grip blends.
    pub two_handed: f32,
    /// 0 standing on the floor, 1 off it.
    pub air: f32,
    /// Hand shapes, left then right.
    pub fingers: [Hand; 2],
    pub feet: [Vec3; 2],
    pub foot_turn: [Vec2; 2],
}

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
            left_blade: model([-0.1, -0.5, 1.0]).normalize(),
            two_handed: 0.0,
            air: 0.0,
            fingers: [Hand::RELAX, Hand::GRIP],
            feet: [model([-0.09, 0.101, 0.0]), model([0.09, 0.101, 0.0])],
            foot_turn: [Vec2::ZERO; 2],
        }
    }
}

fn apply(pose: &mut Pose, s: &PoseSpec) -> Result<(), String> {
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
    if let Some(v) = s.two_handed { pose.two_handed = if v { 1.0 } else { 0.0 } }
    if let Some(v) = s.air { pose.air = if v { 1.0 } else { 0.0 } }
    if let Some(v) = s.left_foot { pose.feet[0] = model(v) }
    if let Some(v) = s.right_foot { pose.feet[1] = model(v) }
    if let Some(v) = s.left_foot_turn { pose.foot_turn[0] = v.into() }
    if let Some(v) = s.right_foot_turn { pose.foot_turn[1] = v.into() }
    if let Some(v) = &s.left_fingers { pose.fingers[0] = Hand::parse(v)? }
    if let Some(v) = &s.right_fingers { pose.fingers[1] = Hand::parse(v)? }
    Ok(())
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
        pose.foot_turn = [Vec2::new(-6.0, 50.0), Vec2::new(8.0, 40.0)];
    }
    for p in chain.iter().rev() {
        apply(&mut pose, p)?;
    }
    if spec.weapon.kind == Kind::Empty && pose.two_handed > 0.0 {
        return Err(format!("pose `{name}`: `two_handed` needs a weapon, and `kind` is \"empty\""));
    }
    // `chain` runs from this pose to its oldest ancestor: the nearest one that says wins.
    pose.waist_turn = chain.iter().find_map(|p| p.waist_turn).map_or(pose.chest_turn, Into::into);
    Ok(pose)
}

/// Rotation for `[yaw, pitch, roll]` degrees: positive turns right, leans forward, leans right.
pub fn turn(t: Vec3) -> Quat {
    Quat::from_rotation_y(-t.x.to_radians())
        * Quat::from_rotation_x(-t.y.to_radians())
        * Quat::from_rotation_z(-t.z.to_radians())
}
