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
