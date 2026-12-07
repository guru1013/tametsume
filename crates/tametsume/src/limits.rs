//! Can a human body do this? Joint angles against anatomical ranges of motion.
//!
//! Works on bone rotations away from the T-pose alone, so it judges compiled clips and
//! animation from elsewhere alike. Ranges are textbook adult values with some slack, since
//! stylised action pushes them a little.

use crate::skeleton::{BODY, Bone};
use glam::{EulerRot, Quat, Vec3};
use serde::Serialize;

/// One kind of joint motion that leaves its range somewhere in a clip.
#[derive(Serialize)]
pub struct Violation {
    pub joint: String,
    /// The worst angle and the end of the range it passed, in degrees.
    pub angle: f32,
    pub limit: f32,
    /// Frame of the worst angle, and how many frames are out of range.
    pub frame: usize,
    pub frames: usize,
}

struct Reading {
    joint: &'static str,
    angle: f32,
    range: [f32; 2],
}

/// Angle of `q`'s rotation about `axis`, the part left over after the bone's direction.
pub(crate) fn twist(q: Quat, axis: Vec3) -> f32 {
    let along = Vec3::new(q.x, q.y, q.z).dot(axis);
    let angle = 2.0 * along.atan2(q.w).to_degrees();
    (angle + 540.0).rem_euclid(360.0) - 180.0
}

fn read(r: &[Quat]) -> Vec<Reading> {
    use Bone::*;
    let local = |child: Bone, parent: Bone| r[parent as usize].inverse() * r[child as usize];
    let mut out = Vec::with_capacity(40);
    let mut add = |joint, angle: f32, lo: f32, hi: f32| out.push(Reading { joint, angle, range: [lo, hi] });
    let asin = |x: f32| x.clamp(-1.0, 1.0).asin().to_degrees();

    for (side, bones, names) in [
        (-1.0, [LUpperArm, LLowerArm, LHand, LUpperLeg, LLowerLeg, LFoot], &LEFT),
        (1.0, [RUpperArm, RLowerArm, RHand, RUpperLeg, RLowerLeg, RFoot], &RIGHT),
    ] {
        let [upper, lower, hand, thigh, shin, foot] = bones;
        let along = Vec3::X * side;

        let arm = local(upper, UpperChest);
        let d = arm * along;
        add(names[0], asin(d.z), -180.0, 65.0); // arm behind the body
        add(names[1], asin(-d.x * side), -180.0, 55.0); // arm across the chest
        add(names[2], twist(arm, along), -135.0, 135.0); // upper arm rolled in its socket

        let elbow = local(lower, upper);
        let d = elbow * along;
        let bend = d.dot(along).clamp(-1.0, 1.0).acos().to_degrees();
        add(names[3], bend, 0.0, 155.0);
        // A hinge: it folds forward only.
        add(names[4], if bend > 25.0 { d.z.atan2(d.y.hypot(-d.z.min(0.0))).to_degrees() } else { 0.0 }, -90.0, 20.0);

        let wrist = local(hand, lower);
        let d = wrist * along;
        add(names[5], twist(elbow, along) + twist(wrist, along), -105.0, 105.0); // forearm roll
        add(names[6], (-d.y).atan2(d.dot(along)).to_degrees(), -80.0, 85.0); // wrist bend
        add(names[7], asin(d.z), -30.0, 45.0); // wrist sideways: thumb side, little side

        let hip = local(thigh, Hips);
        let d = hip * Vec3::NEG_Y;
        add(names[8], (-d.z).atan2(-d.y).to_degrees(), -35.0, 130.0); // thigh forward and back
        add(names[9], asin(d.x * side), -35.0, 60.0); // thigh out and in
        add(names[10], twist(hip, Vec3::Y), -60.0, 60.0);

        let knee = local(shin, thigh);
        let d = knee * Vec3::NEG_Y;
        add(names[11], d.z.atan2(-d.y).to_degrees(), -8.0, 155.0); // knee fold

        let ankle = local(foot, shin);
        let ahead = ankle * Vec3::NEG_Z;
        add(names[12], asin(ahead.y), -60.0, 40.0); // toes down and up
        add(names[13], twist(ankle, Vec3::Y), -45.0, 45.0);
    }

    let (yaw, pitch, roll) = local(Head, UpperChest).to_euler(EulerRot::YXZ);
    add("neck turn", yaw.to_degrees(), -85.0, 85.0);
    add("neck nod", pitch.to_degrees(), -65.0, 65.0);
    add("neck tilt", roll.to_degrees(), -45.0, 45.0);
    let (yaw, pitch, roll) = local(UpperChest, Hips).to_euler(EulerRot::YXZ);
    add("spine twist", yaw.to_degrees(), -55.0, 55.0);
    add("spine bend", pitch.to_degrees(), -70.0, 40.0); // negative leans forward
    add("spine side bend", roll.to_degrees(), -40.0, 40.0);
    out
}

macro_rules! side_names {
    ($s:literal) => {
        [
            concat!($s, " shoulder behind"), concat!($s, " shoulder across"), concat!($s, " upper arm roll"),
            concat!($s, " elbow fold"), concat!($s, " elbow backwards"), concat!($s, " forearm roll"),
            concat!($s, " wrist bend"), concat!($s, " wrist sideways"), concat!($s, " hip flex"),
            concat!($s, " hip spread"), concat!($s, " hip roll"), concat!($s, " knee"),
            concat!($s, " ankle flex"), concat!($s, " ankle turn"),
        ]
    };
}
const LEFT: [&str; 14] = side_names!("left");
const RIGHT: [&str; 14] = side_names!("right");

/// Scan a clip's frames of bone rotations. Passing glances (under 3 frames) are ignored.
/// Worst first.
pub fn scan<'a>(frames: impl Iterator<Item = &'a [Quat]>) -> Vec<Violation> {
    let mut found: Vec<Violation> = Vec::new();
    for (frame, rotations) in frames.enumerate() {
        if rotations.len() < BODY {
            continue;
        }
        for reading in read(rotations) {
            let [lo, hi] = reading.range;
            let limit = if reading.angle < lo { lo } else { hi };
            if reading.angle >= lo && reading.angle <= hi {
                continue;
            }
            let over = (reading.angle - limit).abs();
            match found.iter_mut().find(|v| v.joint == reading.joint) {
                Some(v) => {
                    v.frames += 1;
                    if over > (v.angle - v.limit).abs() {
                        (v.angle, v.limit, v.frame) = (reading.angle, limit, frame);
                    }
                }
                None => found.push(Violation {
                    joint: reading.joint.into(),
                    angle: reading.angle,
                    limit,
                    frame,
                    frames: 1,
                }),
            }
        }
    }
    found.retain(|v| v.frames >= 3);
    found.sort_by(|a, b| (b.angle - b.limit).abs().total_cmp(&(a.angle - a.limit).abs()));
    found
}
