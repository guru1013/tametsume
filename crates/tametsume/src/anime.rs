//! Anime staging on top of the keyed motion: exaggeration and limited-animation holds.
//! Both are off at 0.

use crate::compile::FPS;
use crate::pose::Pose;
use crate::spec::{Ease, KeySpec};
use crate::timeline::Key;

/// `pose`, pushed `k` further away from `hit`. Hands move half as far so arms stay in reach,
/// and feet do not move at all.
fn exaggerate(pose: &Pose, hit: &Pose, k: f32) -> Pose {
    let more = |a: glam::Vec3, b: glam::Vec3, k: f32| a + (a - b) * k;
    let mut out = *pose;
    out.hips = more(pose.hips, hit.hips, k);
    out.hips_turn = more(pose.hips_turn, hit.hips_turn, k);
    out.chest_turn = more(pose.chest_turn, hit.chest_turn, k);
    out.waist_turn = more(pose.waist_turn, hit.waist_turn, k);
    out.right_hand = more(pose.right_hand, hit.right_hand, k * 0.5);
    out.left_hand = more(pose.left_hand, hit.left_hand, k * 0.5);
    out.blade = more(pose.blade, hit.blade, k * 0.5).normalize_or(pose.blade);
    out
}

/// A pose keyed twice in a row creeps further away from whatever comes next.
pub fn drift(keys: &mut [Key], spec: &[KeySpec], k: f32) {
    for i in 1..keys.len().saturating_sub(1) {
        if spec[i].pose == spec[i - 1].pose && !spec[i].held {
            keys[i].pose = exaggerate(&keys[i].pose, &keys[i + 1].pose, k);
        }
    }
}

/// Wind up further before each hit and swing further past it. The hit pose itself, the
/// first key (combo seams) and the last key are left alone.
pub fn punch(keys: &mut [Key], spec: &[KeySpec], k: f32) {
    if k == 0.0 {
        return;
    }
    let authored: Vec<Pose> = keys.iter().map(|key| key.pose).collect();
    let hits: Vec<usize> = (1..keys.len() - 1).filter(|&h| keys[h].hit).collect();
    for h in hits {
        for side in [h - 1, h + 1] {
            let name = spec[side].pose.as_str();
            // A held pose is several keys with one name: move them together.
            let mut i = side;
            while i > 0 && i < keys.len() - 1 && spec[i].pose == name {
                keys[i].pose = exaggerate(&authored[i], &authored[h], k);
                i = if side < h { i - 1 } else { i + 1 };
            }
        }
    }
}

/// Redraw only `rate` times a second ("on twos" at 12), counting from each key so key poses
/// stay exact. Segments that strike (`in`, `snap`) keep every frame.
pub fn step(poses: &mut [Pose], keys: &[Key], rate: f32) {
    if rate <= 0.0 {
        return;
    }
    let hold = (FPS as f32 / rate).round().max(1.0) as usize;
    let frame = |t: f32| ((t - keys[0].t) * FPS as f32).round() as usize;
    for pair in keys.windows(2) {
        if matches!(pair[1].ease, Ease::In | Ease::Snap) {
            continue;
        }
        let (from, to) = (frame(pair[0].t), frame(pair[1].t).min(poses.len() - 1));
        for i in from..to {
            poses[i] = poses[i - (i - from) % hold];
        }
    }
}

/// How far the arms turn down (degrees) at the shoulders when the body is fully slack.
const SLACK_DEG: f32 = 8.0;
/// Within this distance (m) of the pose the motion returns to, the hand counts as at rest.
const SLACK_NEAR: f32 = 0.1;
const SLACK_FAR: f32 = 0.35;
/// Seconds before a hit where the body is never slack.
const SLACK_HIT: f32 = 0.1;
/// Seconds after a hit before the body may start to let go: the follow-through still carries.
const SLACK_AFTER: f32 = 0.2;
/// Seconds to let go fully, or to gather again.
const SLACK_RAMP: f32 = 0.2;

/// How slack each frame is, 0..`amount`: where nothing is meant (the guard the motion starts or
/// ends in, an idle). It follows how close the weapon hand is to the motion's last pose, so a
/// clip that ends where the next begins sags the same at the seam, and is never slack near a hit.
pub fn slack_share(poses: &[Pose], keys: &[Key], from: f32, amount: f32, cancel: Option<f32>) -> Vec<f32> {
    if amount <= 0.0 || poses.is_empty() {
        return vec![0.0; poses.len()];
    }
    let rest = poses[poses.len() - 1].right_hand;
    let hits: Vec<f32> = keys.iter().filter(|k| k.hit).map(|k| k.t).collect();
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut share: Vec<f32> = poses
        .iter()
        .enumerate()
        .map(|(i, pose)| {
            let t = from + i as f32 / FPS as f32;
            let near = 1.0 - smooth(SLACK_NEAR, SLACK_FAR, pose.right_hand.distance(rest));
            let away = hits.iter().map(|&h| if t < h { smooth(SLACK_HIT, SLACK_HIT * 2.0, h - t) } else { smooth(SLACK_AFTER, SLACK_AFTER * 1.5, t - h) }).fold(1.0, f32::min);
            // A combo's next move starts from the cancel frame as it is: the body lets go only
            // once the cancel has passed.
            let first = keys.first().map_or(from, |k| k.t);
            let cut = match cancel {
                Some(c) if hits.first().is_some_and(|&h| t > h) => smooth(first + c, first + c + 0.1, t),
                _ => 1.0,
            };
            amount * near * away * cut
        })
        .collect();
    let step = 1.0 / (SLACK_RAMP * FPS as f32);
    for i in 1..share.len() {
        share[i] = share[i].min(share[i - 1] + step);
    }
    for i in (0..share.len().saturating_sub(1)).rev() {
        share[i] = share[i].min(share[i + 1] + step);
    }
    share
}

/// Lets the arms go where `share` says: both turn down at the shoulders about the line between
/// them, as one, so a two-handed grip and the weapon in it move together and nothing is solved
/// again. The weapon's weight takes the hands and its point down.
pub fn slack(frames: &mut [crate::solve::Solved], share: &[f32]) {
    use crate::skeleton::{BODY, Bone, COUNT};
    for (f, &s) in frames.iter_mut().zip(share) {
        if s <= 1e-4 {
            continue;
        }
        let (l, r) = (f.position[Bone::LUpperArm as usize], f.position[Bone::RUpperArm as usize]);
        let axis = (r - l).normalize_or(glam::Vec3::X);
        // The way down: the turn about the shoulder line that lowers the weapon hand.
        let q = glam::Quat::from_axis_angle(axis, (SLACK_DEG * s).to_radians());
        let hand = f.position[Bone::RHand as usize] - r;
        let q = if (q * hand).y > hand.y { q.inverse() } else { q };
        let about = |p: glam::Vec3, c: glam::Vec3| c + q * (p - c);
        for (bones, centre) in [([Bone::LUpperArm, Bone::LLowerArm, Bone::LHand], l), ([Bone::RUpperArm, Bone::RLowerArm, Bone::RHand], r)] {
            for b in bones {
                let b = b as usize;
                f.rotation[b] = (q * f.rotation[b]).normalize();
                f.position[b] = about(f.position[b], centre);
            }
            let left = centre == l;
            for b in BODY..COUNT {
                if (b < BODY + 15) == left {
                    f.rotation[b] = (q * f.rotation[b]).normalize();
                    f.position[b] = about(f.position[b], centre);
                }
            }
        }
        f.grip = about(f.grip, r);
        f.tip = about(f.tip, r);
        f.pommel = about(f.pommel, r);
        f.blade_used = q * f.blade_used;
        f.edge = q * f.edge;
        if let Some(off) = f.off.as_mut() {
            *off = off.map(|p| about(p, l));
        }
        if let Some(free) = f.free_hand.as_mut() {
            *free = free.map(|p| about(p, l));
        }
    }
}

/// Stretch (`[feel] stretch`): on frames where a hand crosses faster than reads as
/// motion, the arm grows along itself, as anime draws a fast limb longer. The upper arm and
/// forearm both lengthen by up to `most`; the hand, its fingers and what it holds move out with
/// it. With both hands on one haft the arms stay and the blade is drawn longer instead.
pub fn stretch(frames: &mut [crate::solve::Solved], most: f32, hits: &[usize]) {
    use crate::skeleton::{BODY, Bone, COUNT};
    if frames.len() < 3 || most <= 0.0 {
        return;
    }
    let before: Vec<[glam::Vec3; 2]> = frames.iter().map(|f| [f.position[Bone::LHand as usize], f.position[Bone::RHand as usize]]).collect();
    let n = frames.len();
    let speed = |i: usize, side: usize| {
        let (a, b) = (i.saturating_sub(1), (i + 1).min(n - 1));
        before[a][side].distance(before[b][side]) * FPS as f32 / (b - a) as f32
    };
    let smooth = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    for i in 0..frames.len() {
        // Two hands on one haft: stretching one arm would pull the other hand off it, or draw
        // its forearm half again as long. Only an arm that holds alone is stretched.
        // The frame a blow lands on, and the next, show the weapon as it is: the game freezes there.
        if hits.iter().any(|&h| i == h || i == h + 1) {
            continue;
        }
        let held = frames[i].kind != crate::spec::Kind::Empty && frames[i].haft_gap < 0.05;
        if held {
            // The blade is drawn longer instead, out from the grip.
            let f = &mut frames[i];
            let mut s = most * smooth(5.0, 12.0, speed(i, 1));
            // No longer than keeps the point 3 cm off the floor.
            let drop = f.grip.y - f.tip.y;
            if drop > 1e-4 {
                s = s.min(((f.grip.y - 0.03) / drop - 1.0).max(0.0));
            }
            f.tip = f.grip + (f.tip - f.grip) * (1.0 + s);
            continue;
        }
        for side in [1usize, 0] {
            let s = most * smooth(5.0, 12.0, speed(i, side));
            if s <= 1e-3 {
                continue;
            }
            let [up, low, hand] = if side == 0 { [Bone::LUpperArm, Bone::LLowerArm, Bone::LHand] } else { [Bone::RUpperArm, Bone::RLowerArm, Bone::RHand] }.map(|b| b as usize);
            let f = &mut frames[i];
            let elbow_d = (f.position[low] - f.position[up]) * s;
            let wrist_d = elbow_d + (f.position[hand] - f.position[low]) * s;
            f.position[low] += elbow_d;
            f.position[hand] += wrist_d;
            let moved = |left: bool, f: &mut crate::solve::Solved, d: glam::Vec3| {
                for b in BODY..COUNT {
                    if (b < BODY + 15) == left {
                        f.position[b] += d;
                    }
                }
            };
            moved(side == 0, f, wrist_d);
            if side == 1 && f.kind != crate::spec::Kind::Empty {
                f.grip += wrist_d;
                f.tip += wrist_d;
                f.pommel += wrist_d;
            }
        }
    }
}
