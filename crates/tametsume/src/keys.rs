//! A finished clip written back as a motion file: one key every few frames, each pose spelled
//! out in the fields an author writes (`hips`, `hips_turn`, `chest_turn`, `head_turn`, the
//! hands, elbows, feet, foot turns and knees). Motion capture read this way becomes a draft to
//! edit: mark the hit, push a pose further, cut what is not wanted, and compile.

use crate::compile::Clip;
use crate::skeleton::Bone;
use crate::solve::Solved;
use glam::{EulerRot, Quat, Vec3};
use std::fmt::Write;

/// `[yaw, pitch, roll]` in degrees as `pose::turn` reads them.
fn angles(q: Quat) -> Vec3 {
    let (y, x, z) = q.to_euler(EulerRot::YXZ);
    Vec3::new(-y.to_degrees(), -x.to_degrees(), -z.to_degrees())
}

/// From this tool's model space to `[right, up, forward]` as a file writes it.
fn file(v: Vec3) -> [f32; 3] {
    [v.x, v.y, -v.z]
}

fn round(v: [f32; 3], places: i32) -> String {
    let k = 10f32.powi(places);
    let r = |x: f32| {
        let x = (x * k).round() / k;
        if x == 0.0 { "0".to_string() } else { format!("{x}") }
    };
    format!("[{}, {}, {}]", r(v[0]), r(v[1]), r(v[2]))
}

/// The same angle as `prev` would reach by turning the short way: no key turns the long way
/// round because the angle wrapped past 180.
fn unwrap(a: f32, prev: f32) -> f32 {
    prev + (a - prev + 540.0).rem_euclid(360.0) - 180.0
}

/// One pose's fields, from a solved frame.
fn pose(f: &Solved, skeleton: &crate::skeleton::Skeleton, prev: Option<&[Vec3; 4]>) -> (String, [Vec3; 4]) {
    use Bone::*;
    let at = |b: Bone| f.position[b as usize];
    let rot = |b: Bone| f.rotation[b as usize];
    let hips = at(Hips) - skeleton.rest[Hips as usize];
    let ground = Vec3::new(hips.x, 0.0, hips.z);
    let mut turns = [angles(rot(Hips)), angles(rot(Hips).inverse() * rot(UpperChest)), angles(rot(Head)), Vec3::ZERO];
    if let Some(p) = prev {
        for (t, q) in turns.iter_mut().zip(p) {
            t.x = unwrap(t.x, q.x);
        }
    }
    let mut s = String::new();
    let _ = writeln!(s, "hips = {}", round(file(hips), 3));
    let _ = writeln!(s, "hips_turn = {}", round(turns[0].to_array(), 1));
    let _ = writeln!(s, "chest_turn = {}", round(turns[1].to_array(), 1));
    let _ = writeln!(s, "head_turn = {}", round(turns[2].to_array(), 1));
    for (side, [up, low, hand]) in [("right", [RUpperArm, RLowerArm, RHand]), ("left", [LUpperArm, LLowerArm, LHand])] {
        let wrist = at(hand);
        // Off the line from shoulder to wrist; on a straight arm, where that line says nothing,
        // the way the upper arm's back faces, which is where the elbow would bend out to.
        let line = (wrist - at(up)).normalize_or(Vec3::NEG_Y);
        let bent = (at(low) - at(up)).reject_from(line);
        let back = (rot(up) * Vec3::Z).reject_from(line).normalize_or(Vec3::NEG_Y);
        let w = (bent.length() / 0.04).min(1.0);
        let elbow = (bent.normalize_or(back) * w + back * (1.0 - w)).normalize_or(back);
        let _ = writeln!(s, "{side}_hand = {}", round(file(wrist - ground), 3));
        let _ = writeln!(s, "{side}_elbow = {}", round(file(elbow), 2));
    }
    for (s_i, (side, [up, low, foot])) in [("left", [LUpperLeg, LLowerLeg, LFoot]), ("right", [RUpperLeg, RLowerLeg, RFoot])].into_iter().enumerate() {
        let turn = angles(rot(foot));
        let written = crate::solve::foot_for(skeleton, s_i, at(foot), turn.x, turn.y);
        let knee = (at(low) - (at(up) + at(foot)) * 0.5).normalize_or(Vec3::NEG_Z);
        let _ = writeln!(s, "{side}_foot = {}", round(file(written), 3));
        let _ = writeln!(s, "{side}_foot_turn = [{:.0}, {:.0}]", turn.x, turn.y);
        let _ = writeln!(s, "{side}_knee = {}", round(file(knee), 2));
    }
    (s, turns)
}

/// Where the keys go.
#[derive(Clone, Copy, Debug)]
pub enum Spacing {
    /// A key every so many frames.
    Every(usize),
    /// As few keys as keep the pelvis, head, elbows, hands, knees and feet within this many
    /// metres of the clip when drawn straight from key to key: keys land on the extremes and
    /// the turns of each path, where an animator would put them.
    Within(f32),
}

/// The parts whose paths decide where keys go.
const TRACED: [Bone; 9] = [Bone::Hips, Bone::Head, Bone::LLowerArm, Bone::RLowerArm, Bone::LHand, Bone::RHand, Bone::LLowerLeg, Bone::RLowerLeg, Bone::LFoot];

/// Frames to key: the first, the last, and between them each frame that strays furthest from
/// the straight line between its neighbours' keys until none strays past `tolerance`.
fn extremes(frames: &[Solved], tolerance: f32) -> Vec<usize> {
    let n = frames.len();
    if n < 3 {
        return (0..n).collect();
    }
    let mut points: Vec<Bone> = TRACED.to_vec();
    points.push(Bone::RFoot);
    let stray = |a: usize, b: usize| -> Option<usize> {
        let mut worst = (tolerance, None);
        for i in a + 1..b {
            let x = (i - a) as f32 / (b - a) as f32;
            let off = points
                .iter()
                .map(|&p| frames[a].position[p as usize].lerp(frames[b].position[p as usize], x).distance(frames[i].position[p as usize]))
                .fold(0.0, f32::max);
            if off > worst.0 {
                worst = (off, Some(i));
            }
        }
        worst.1
    };
    let mut keys = vec![0, n - 1];
    let mut open = vec![(0, n - 1)];
    while let Some((a, b)) = open.pop() {
        if let Some(i) = stray(a, b) {
            keys.push(i);
            open.push((a, i));
            open.push((i, b));
        }
    }
    keys.sort_unstable();
    keys
}

/// The motion file for `clip`, keyed as `spacing` says, always on the first and last frame.
/// Nothing is added on compiling it (no leads, drift, breath or overshoot): the keys carry the
/// motion as it was.
pub fn write(clip: &Clip, spacing: Spacing, kind: &str) -> String {
    let n = clip.frames.len();
    let fps = crate::compile::FPS as f32;
    let at: Vec<usize> = match spacing {
        Spacing::Every(every) => {
            let mut at: Vec<usize> = (0..n).step_by(every.max(1)).collect();
            if at.last() != Some(&(n - 1)) && n > 0 {
                at.push(n - 1);
            }
            at
        }
        Spacing::Within(tolerance) => extremes(&clip.frames, tolerance),
    };
    let how = match spacing {
        Spacing::Every(e) => format!("a key every {e} frames"),
        Spacing::Within(t) => format!("a key wherever the body strays {:.0} cm from a straight path", t * 100.0),
    };
    let mut s = String::new();
    let _ = writeln!(s, "# Written by `tametsume keys` from {}: {how}, every pose spelled out.", clip.name);
    let _ = writeln!(s, "# Mark the hit (`hit = true`) and edit the poses; the timing is the clip's own.");
    let _ = writeln!(s, "name = \"{}\"", clip.name);
    let _ = writeln!(s, "kind = \"{kind}\"\n");
    let _ = writeln!(s, "[weapon]\nkind = \"empty\"\n");
    let _ = writeln!(s, "[feel]\nleads = false\ndrift = 0\nbreath = 0\nfollow_decay = 0\n");
    let mut prev = None;
    for (k, &i) in at.iter().enumerate() {
        let (text, turns) = pose(&clip.frames[i], &clip.skeleton, prev.as_ref());
        prev = Some(turns);
        let _ = writeln!(s, "[poses.k{k:03}]\ntwo_handed = false\n{text}");
    }
    for (k, &i) in at.iter().enumerate() {
        let _ = writeln!(s, "[[keys]]\nt = {:.4}\npose = \"k{k:03}\"\nease = \"linear\"\n", i as f32 / fps);
    }
    s
}
