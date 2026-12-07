//! Can a human body do this? Joint angles against anatomical ranges of motion.
//!
//! Works on bone rotations away from the T-pose alone, so it judges compiled clips and
//! animation from elsewhere alike. Ranges are textbook adult values with some slack, since
//! stylised action pushes them a little. The slack was checked against a library of
//! professionally made clips: a range that library breaks all the time is a wrong range.

use crate::skeleton::{BODY, Bone};
use glam::{Quat, Vec3};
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

fn wrap(degrees: f32) -> f32 {
    (degrees + 540.0).rem_euclid(360.0) - 180.0
}

/// Twist, forward-or-back bend and side bend of an upright bone (spine, neck). Measured
/// apart from each other, so a deep bow does not turn into a bogus twist.
fn upright(q: Quat) -> [f32; 3] {
    let up = q * Vec3::Y;
    [
        twist(q, Vec3::Y),
        up.z.atan2(up.y).to_degrees(),
        (-up.x).clamp(-1.0, 1.0).asin().to_degrees(),
    ]
}

/// How far the forearm is rolled, judged from where things are rather than how the upper
/// arm bone happens to be spun: the elbow's fold fixes which way a relaxed hand would face.
/// `None` while the arm is nearly straight, when the shoulder can supply any roll.
pub(crate) fn pronation(upper: Vec3, forearm: Vec3, hand: Quat, side: f32) -> Option<f32> {
    let hinge = upper.normalize_or_zero().cross(forearm.normalize_or_zero());
    if hinge.length() < 0.5 {
        return None;
    }
    let along = forearm.normalize();
    let relaxed = hinge.normalize() * side;
    let back = hand * Vec3::Y;
    let back = (back - along * back.dot(along)).normalize_or(relaxed);
    Some(relaxed.cross(back).dot(along).atan2(relaxed.dot(back)).to_degrees())
}

/// How the wrist is bent and tipped sideways, in degrees. The wrist's own axes turn with the
/// forearm's roll, so both are read in the hand's frame: where the forearm comes in from.
pub(crate) fn wrist(forearm: Vec3, hand: Quat, side: f32) -> [f32; 2] {
    let from = hand.inverse() * forearm.normalize_or(Vec3::X * side);
    [from.y.atan2(from.x * side).to_degrees(), (-from.z).clamp(-1.0, 1.0).asin().to_degrees()]
}

/// Angle of `q`'s rotation about `axis`, the part left over after the bone's direction.
pub(crate) fn twist(q: Quat, axis: Vec3) -> f32 {
    let along = Vec3::new(q.x, q.y, q.z).dot(axis);
    wrap(2.0 * along.atan2(q.w).to_degrees())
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

        let roll = pronation(r[upper as usize] * along, r[lower as usize] * along, r[hand as usize], side);
        add(names[4], roll.unwrap_or(0.0), -105.0, 105.0); // forearm roll
        let [bend, sideways] = wrist(r[lower as usize] * along, r[hand as usize], side);
        add(names[5], bend, -80.0, 85.0); // wrist bend
        add(names[6], sideways, -45.0, 50.0); // wrist sideways: thumb side, little side

        let hip = local(thigh, Hips);
        let d = hip * Vec3::NEG_Y;
        add(names[7], (-d.z).atan2(-d.y).to_degrees(), -45.0, 140.0); // thigh forward and back
        add(names[8], asin(d.x * side), -35.0, 65.0); // thigh out and in
        add(names[9], twist(hip, Vec3::Y), -60.0, 60.0);

        let knee = local(shin, thigh);
        let d = knee * Vec3::NEG_Y;
        add(names[10], d.z.atan2(-d.y).to_degrees(), -8.0, 155.0); // knee fold

        let ankle = local(foot, shin);
        let ahead = ankle * Vec3::NEG_Z;
        add(names[11], asin(ahead.y), -65.0, 50.0); // toes down and up
        add(names[12], twist(ankle, Vec3::Y), -45.0, 45.0);
    }

    let [turn, nod, tilt] = upright(local(Head, UpperChest));
    add("neck turn", turn, -85.0, 85.0);
    add("neck nod", nod, -65.0, 65.0);
    add("neck tilt", tilt, -45.0, 45.0);
    let [turn, bend, side] = upright(local(UpperChest, Hips));
    add("spine twist", turn, -55.0, 55.0);
    add("spine bend", bend, -75.0, 40.0); // negative leans forward
    add("spine side bend", side, -40.0, 40.0);
    out
}

macro_rules! side_names {
    ($s:literal) => {
        [
            concat!($s, " shoulder behind"), concat!($s, " shoulder across"), concat!($s, " upper arm roll"),
            concat!($s, " elbow fold"), concat!($s, " forearm roll"),
            concat!($s, " wrist bend"), concat!($s, " wrist sideways"), concat!($s, " hip flex"),
            concat!($s, " hip spread"), concat!($s, " hip roll"), concat!($s, " knee"),
            concat!($s, " ankle flex"), concat!($s, " ankle turn"),
        ]
    };
}
const LEFT: [&str; 13] = side_names!("left");
const RIGHT: [&str; 13] = side_names!("right");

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

/// Joints that jump between two frames of a 60 fps clip. Neither end is out of range, but
/// no body moves like that, and the eye sees a teleport instead of a motion. Each limit is
/// just above the fastest frame found in a library of 112 professional clips, sword attacks
/// and rolls included: wrist 19, head 24, elbow 34, hip 39, shoulder 48, knee 53 degrees.
pub fn snaps<'a>(frames: impl Iterator<Item = &'a [Quat]>) -> Vec<Violation> {
    use Bone::*;
    let joints = [
        ("left wrist speed", LLowerArm, LHand, 30.0),
        ("right wrist speed", RLowerArm, RHand, 30.0),
        ("left elbow speed", LUpperArm, LLowerArm, 45.0),
        ("right elbow speed", RUpperArm, RLowerArm, 45.0),
        ("left shoulder speed", UpperChest, LUpperArm, 50.0),
        ("right shoulder speed", UpperChest, RUpperArm, 50.0),
        ("left hip speed", Hips, LUpperLeg, 45.0),
        ("right hip speed", Hips, RUpperLeg, 45.0),
        ("left knee speed", LUpperLeg, LLowerLeg, 55.0),
        ("right knee speed", RUpperLeg, RLowerLeg, 55.0),
        ("head speed", UpperChest, Head, 35.0),
    ];
    let mut found: Vec<Violation> = Vec::new();
    let mut last: Option<[Quat; 11]> = None;
    for (frame, r) in frames.enumerate() {
        if r.len() < BODY {
            continue;
        }
        let now = joints.map(|(_, parent, child, _)| r[parent as usize].inverse() * r[child as usize]);
        for (i, &(joint, .., limit)) in joints.iter().enumerate() {
            let Some(before) = last else { continue };
            let angle = 2.0 * before[i].dot(now[i]).abs().min(1.0).acos().to_degrees();
            if angle <= limit {
                continue;
            }
            match found.iter_mut().find(|v| v.joint == joint) {
                Some(v) => {
                    v.frames += 1;
                    if angle > v.angle {
                        (v.angle, v.frame) = (angle, frame);
                    }
                }
                None => found.push(Violation { joint: joint.into(), angle, limit, frame, frames: 1 }),
            }
        }
        last = Some(now);
    }
    found
}

/// Degrees an elbow is raised past what the hand calls for, from the directions of the upper
/// arm and forearm as the chest sees them. An elbow above the shoulder over a hand below it
/// is a "chicken wing": possible, but professional clips almost never do it.
pub(crate) fn winged(upper: Vec3, forearm: Vec3) -> f32 {
    let elevation = upper.y.clamp(-1.0, 1.0).asin().to_degrees();
    let allowed = if forearm.y < -0.25 {
        15.0
    } else if upper.y + forearm.y < 0.3 {
        30.0
    } else {
        90.0
    };
    (elevation - allowed).max(0.0)
}

/// Arms held like that for three frames or more.
pub fn wings<'a>(frames: impl Iterator<Item = &'a [Quat]>) -> Vec<Violation> {
    use Bone::*;
    let sides = [("left raised elbow", -1.0, LUpperArm, LLowerArm), ("right raised elbow", 1.0, RUpperArm, RLowerArm)];
    let mut found: Vec<Violation> = Vec::new();
    for (frame, r) in frames.enumerate() {
        if r.len() < BODY {
            continue;
        }
        let chest = r[UpperChest as usize].inverse();
        for (joint, side, upper, lower) in sides {
            let along = Vec3::X * side;
            let u = chest * (r[upper as usize] * along);
            let over = winged(u, chest * (r[lower as usize] * along));
            if over <= 0.0 {
                continue;
            }
            let angle = u.y.clamp(-1.0, 1.0).asin().to_degrees();
            let limit = angle - over;
            match found.iter_mut().find(|v| v.joint == joint) {
                Some(v) => {
                    v.frames += 1;
                    if over > v.angle - v.limit {
                        (v.angle, v.limit, v.frame) = (angle, limit, frame);
                    }
                }
                None => found.push(Violation { joint: joint.into(), angle, limit, frame, frames: 1 }),
            }
        }
    }
    found.retain(|v| v.frames >= 3);
    found
}
