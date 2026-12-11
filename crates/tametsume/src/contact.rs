//! Contacts: a hand or foot held on one spot of the world while the body moves over it.

use crate::pose::{Pose, model, turn};
use crate::spec::{Contact, Limb};
use glam::Vec3;

/// Writes each contact's spot into the sampled poses, turned back by each frame's spin, flip
/// and tumble so that, turned again by the solver, the part lands on it. `start` is the time of
/// the first pose; `scale` and `ankle` (the reference and target ankle heights) fit the spot to
/// the body as the keys were fitted, and `pelvis` is the target's standing hips height.
pub fn pin(poses: &mut [Pose], contacts: &[Contact], start: f32, fps: f32, scale: f32, ankle: (f32, f32), pelvis: f32) {
    for c in contacts {
        let mut at = model(c.at) * scale;
        if matches!(c.part, Limb::LeftFoot | Limb::RightFoot) {
            at.y = ankle.1 + (c.at[1] - ankle.0) * scale;
        }
        for (i, pose) in poses.iter_mut().enumerate() {
            let t = start + i as f32 / fps;
            let w = if t < c.from {
                1.0 - (c.from - t) / c.ease.max(1e-3)
            } else if t > c.to {
                1.0 - (t - c.to) / c.ease.max(1e-3)
            } else {
                1.0
            };
            if w <= 0.0 {
                continue;
            }
            // The inverse of how the solver turns the whole body: spin about the floor under
            // the pelvis, flip and tumble about the pelvis.
            let unworld = |p: &Pose, w: Vec3| {
                let pivot = Vec3::new(0.0, pelvis, 0.0) + p.hips;
                let ground = Vec3::new(pivot.x, 0.0, pivot.z);
                let spin = turn(Vec3::new(p.spin, 0.0, 0.0));
                let over = turn(Vec3::new(0.0, p.flip, p.tumble));
                pivot + over.inverse() * (spin.inverse() * (w - ground) - (pivot - ground))
            };
            let carry = Vec3::new(pose.hips.x, 0.0, pose.hips.z);
            let here = match c.part {
                Limb::LeftHand => pose.left_hand + carry,
                Limb::RightHand => pose.right_hand + carry,
                Limb::LeftFoot => pose.feet[0],
                Limb::RightFoot => pose.feet[1],
            };
            let world = |p: &Pose, q: Vec3| {
                let pivot = Vec3::new(0.0, pelvis, 0.0) + p.hips;
                let ground = Vec3::new(pivot.x, 0.0, pivot.z);
                let spin = turn(Vec3::new(p.spin, 0.0, 0.0));
                let over = turn(Vec3::new(0.0, p.flip, p.tumble));
                ground + spin * (pivot - ground + over * (q - pivot))
            };
            // Off the spot by `r` (0 on it): it comes down from above and lifts straight up,
            // so it neither drags along the floor nor drops on it from the side.
            let r = 1.0 - w.min(1.0);
            let free = world(pose, here);
            let (across, up) = (r * r, r.sqrt());
            let placed = Vec3::new(at.x + (free.x - at.x) * across, at.y + (free.y - at.y) * up, at.z + (free.z - at.z) * across);
            let q = unworld(pose, placed);
            match c.part {
                Limb::LeftHand => pose.left_hand = q - carry,
                Limb::RightHand => pose.right_hand = q - carry,
                Limb::LeftFoot => pose.feet[0] = q,
                Limb::RightFoot => pose.feet[1] = q,
            }
        }
    }
}
