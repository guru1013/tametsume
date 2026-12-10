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

/// Spine arc (`[feel] arc`): the bend of the spine, the chest's pitch and roll against the
/// hips', is drawn `k` times further on every key but the first and the last (combo seams), so
/// the C of a gathered pose and the reverse C of the blow are deeper. The twist (yaw) is left as
/// written. 0 is off.
pub fn arc(keys: &mut [Key], k: f32) {
    if k <= 0.0 || keys.len() < 3 {
        return;
    }
    let n = keys.len();
    for key in &mut keys[1..n - 1] {
        let p = &mut key.pose;
        let bend = p.chest_turn - p.hips_turn;
        // Bent about the middle of the spine: the pelvis tips back by half of it, the chest on
        // by half, so the shoulders stay about where the hands were written from.
        let more = glam::Vec3::new(0.0, bend.y, bend.z) * k * 0.5;
        p.chest_turn += more;
        p.waist_turn += more;
        p.hips_turn -= more;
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
        // The frame a blow lands on, and the next, show the weapon as it is: the game freezes there.
        if hits.iter().any(|&h| i == h || i == h + 1) {
            continue;
        }
        // Two hands on one haft: stretching one arm would pull the other hand off it, or draw
        // its forearm half again as long. Only an arm that holds alone is stretched.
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

/// How the trunk's squash runs from a blow or a landing, `d` frames after it: it gives on the
/// frame before, is deepest on the contact and the two after (the frames a game freezes on), then
/// springs back past its length, the rebound, and settles. 1 is the full squash, below 0 a stretch.
fn squash_curve(d: i32) -> f32 {
    match d {
        ..=-2 => 0.0,
        -1 => 0.45,
        0..=2 => 1.0,
        _ => {
            let t = (d - 2) as f32;
            if t > 12.0 { 0.0 } else { (-t / 4.0).exp() * (t * std::f32::consts::PI / 7.0).cos() }
        }
    }
}

/// Squash (`[feel] squash`): on each blow and each landing the trunk is drawn shorter, by up to
/// `most` of its length (head and shoulders come down with it, the hips and legs stay), then
/// springs back a little past its length before it settles. `events` is each frame with its
/// weight (1 a heavy blow, about 0.2 s of hit-stop). Draws only: the checks see the frames before.
pub fn squash(frames: &mut [crate::solve::Solved], most: f32, events: &[(usize, f32)]) {
    use crate::skeleton::{Bone, COUNT, PARENTS};
    if most <= 0.0 || events.is_empty() {
        return;
    }
    let spine = [Bone::Spine, Bone::Chest, Bone::UpperChest, Bone::Neck, Bone::Head].map(|b| b as usize);
    for (i, f) in frames.iter_mut().enumerate() {
        let mut k = 0.0f32;
        for &(e, w) in events {
            let v = squash_curve(i as i32 - e as i32) * w;
            if v.abs() > k.abs() {
                k = v;
            }
        }
        let k = (most * k).clamp(-most * 0.5, most);
        if k.abs() < 1e-4 {
            continue;
        }
        // The hips sink as the knees give (squash only, not the rebound), feet where they are.
        let hips = Bone::Hips as usize;
        let mut drop = glam::Vec3::NEG_Y * k.max(0.0) * SQUASH_DROP * f.position[hips].y.max(0.0);
        if f.air > 0.5 {
            drop = glam::Vec3::ZERO;
        }
        let mut delta = [glam::Vec3::ZERO; COUNT];
        delta[hips] = drop;
        let legs = [Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot, Bone::LToe, Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot, Bone::RToe].map(|b| b as usize);
        for b in 1..COUNT {
            let p = PARENTS[b] as usize;
            delta[b] = delta[p];
            if spine.contains(&b) {
                delta[b] -= (f.position[b] - f.position[p]) * k;
            }
        }
        for b in 0..COUNT {
            if !legs.contains(&b) || b == Bone::LUpperLeg as usize || b == Bone::RUpperLeg as usize {
                f.position[b] += delta[b];
            }
        }
        if drop != glam::Vec3::ZERO {
            for [up, low, foot] in [[Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot], [Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot]].map(|l| l.map(|b| b as usize)) {
                bend_knee(f, up, low, foot, drop);
            }
        }
        let hand = delta[Bone::RHand as usize];
        f.grip += hand;
        f.tip += hand;
        f.pommel += hand;
    }
}

/// The share of the hips' height they sink by at full squash, per unit of `squash`.
const SQUASH_DROP: f32 = 0.5;

/// Puts the knee back where the thigh and shin keep their lengths after the hip joint moved,
/// bending the way it bent, the ankle where it was; turns the two bones to match.
fn bend_knee(f: &mut crate::solve::Solved, up: usize, low: usize, foot: usize, moved: glam::Vec3) {
    let (hip, knee, ankle) = (f.position[up], f.position[low], f.position[foot]);
    let old_hip = hip - moved;
    let a = (knee - old_hip).length();
    let b = (ankle - knee).length();
    let line = ankle - hip;
    let c = line.length();
    if c < 1e-4 || c >= a + b - 1e-4 {
        return;
    }
    let u = line / c;
    let x = (a * a + c * c - b * b) / (2.0 * c);
    let h = (a * a - x * x).max(0.0).sqrt();
    let side = knee - hip;
    let pole = (side - u * side.dot(u)).try_normalize().unwrap_or(glam::Vec3::Z);
    let new_knee = hip + u * x + pole * h;
    let turn_up = glam::Quat::from_rotation_arc((knee - old_hip).normalize(), (new_knee - hip).normalize());
    let turn_low = glam::Quat::from_rotation_arc((ankle - knee).normalize(), (ankle - new_knee).normalize());
    f.rotation[up] = (turn_up * f.rotation[up]).normalize();
    f.rotation[low] = (turn_low * f.rotation[low]).normalize();
    f.position[low] = new_knee;
}

/// The frames squash starts from: each blow (weighted by its hit-stop, 0.2 s = 1) and each
/// landing (a frame on the ground after one in the air, 1).
pub fn squash_events(frames: &[crate::solve::Solved], hits: &[(usize, f32)]) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = hits.iter().map(|&(f, stop)| (f, (if stop > 0.0 { stop } else { 0.13 } / 0.2).clamp(0.5, 1.4))).collect();
    for i in 1..frames.len() {
        if frames[i - 1].air > 0.5 && frames[i].air <= 0.5 {
            out.push((i, 1.0));
        }
    }
    out
}

/// How far the drawn arc bends the spine past what was solved, as a share of its own bend per
/// unit of `[feel] arc`, and the most it adds, degrees.
const DRAWN_ARC: f32 = 0.5;
const DRAWN_ARC_MOST: f32 = 15.0;
/// Frames over which the drawn arc fades in from the first frame and out to the last and the
/// cancel, so a combo's seams meet.
const DRAWN_ARC_FADE: f32 = 6.0;

/// The spine's arc, drawn (`[feel] arc`): each frame the bend of the upper chest against the
/// hips (its swing, not its twist about the spine) is carried further, a third at each spine
/// joint; then both arms are solved again from where the shoulders went so the hands, the weapon
/// and the fingers stay exactly where they were. Each frame takes as much as keeps its joints in
/// their range (`ranges` as the profile gives them) and its arms in reach, and the amounts are
/// smoothed over time so the arc never jumps.
pub fn drawn_arc(frames: &mut [crate::solve::Solved], k: f32, cancel: Option<usize>, ranges: &std::collections::BTreeMap<String, [f32; 2]>) {
    if k <= 0.0 || frames.len() < 3 {
        return;
    }
    let n = frames.len();
    let worse = |a: &crate::solve::Solved, b: &crate::solve::Solved| {
        let before = crate::limits::out_of_range(&a.rotation, ranges);
        crate::limits::out_of_range(&b.rotation, ranges).into_iter().any(|(j, over)| {
            let was = before.iter().find(|(k, _)| *k == j).map_or(0.0, |(_, o)| *o);
            over > was + 1.0
        })
    };
    // How much each frame can take.
    let mut extra: Vec<f32> = (0..n)
        .map(|i| {
            let mut fade = (i as f32 / DRAWN_ARC_FADE).min((n - 1 - i) as f32 / DRAWN_ARC_FADE).min(1.0);
            if let Some(c) = cancel {
                fade = fade.min((i as f32 - c as f32).abs() / DRAWN_ARC_FADE);
            }
            let mut e = arc_wanted(&frames[i]) * DRAWN_ARC * k * fade;
            e = e.clamp(-DRAWN_ARC_MOST.to_radians(), DRAWN_ARC_MOST.to_radians());
            for _ in 0..4 {
                match arc_frame(&frames[i], e) {
                    Some(f) if !worse(&frames[i], &f) => return e,
                    _ => e *= 0.5,
                }
            }
            0.0
        })
        .collect();
    // No frame takes more than its neighbours allow, then the steps are evened out.
    for _ in 0..2 {
        let low: Vec<f32> = (0..n).map(|i| (i.saturating_sub(2)..(i + 3).min(n)).map(|j| extra[j]).fold(extra[i], |a, b| if b.abs() < a.abs() { b } else { a })).collect();
        extra = (0..n).map(|i| (i.saturating_sub(2)..(i + 3).min(n)).map(|j| low[j]).sum::<f32>() / ((i + 3).min(n) - i.saturating_sub(2)) as f32).collect();
    }
    for i in 0..n {
        if let Some(f) = arc_frame(&frames[i], extra[i]) {
            frames[i] = f;
        }
    }
}

/// The signed angle, radians, of the upper chest's bend against the hips, about its own axis:
/// the swing, not the twist about the spine.
fn arc_wanted(f: &crate::solve::Solved) -> f32 {
    arc_swing(f).1
}

fn arc_swing(f: &crate::solve::Solved) -> (glam::Vec3, f32) {
    use crate::skeleton::Bone;
    use glam::{Quat, Vec3};
    let hips = f.rotation[Bone::Hips as usize];
    let chest = f.rotation[Bone::UpperChest as usize];
    let rel = (chest * hips.inverse()).normalize();
    let axis = (hips * Vec3::Y).normalize();
    let along = axis * Vec3::new(rel.x, rel.y, rel.z).dot(axis);
    let twist = Quat::from_xyzw(along.x, along.y, along.z, rel.w).normalize();
    let swing = (rel * twist.inverse()).normalize();
    let (swing_axis, angle) = swing.to_axis_angle();
    let angle = if angle > std::f32::consts::PI { angle - std::f32::consts::TAU } else { angle };
    (swing_axis, angle)
}

/// `f` with the spine bent `extra` radians further along its own swing and both arms solved
/// again to hands where they were; None where an arm cannot reach.
fn arc_frame(original: &crate::solve::Solved, extra: f32) -> Option<crate::solve::Solved> {
    use crate::skeleton::{Bone, COUNT, PARENTS};
    use glam::{Quat, Vec3};
    if extra.abs() < 1e-4 {
        return Some(original.clone());
    }
    let under = |b: usize, root: usize| {
        let mut x = b as i32;
        while x >= 0 {
            if x as usize == root {
                return true;
            }
            x = PARENTS[x as usize];
        }
        false
    };
    let (swing_axis, _) = arc_swing(original);
    let mut f = original.clone();
    let each = Quat::from_axis_angle(swing_axis, extra / 3.0);
    for joint in [Bone::Spine, Bone::Chest, Bone::UpperChest].map(|b| b as usize) {
        let pivot = f.position[joint];
        for b in 0..COUNT {
            if under(b, joint) {
                if b != joint {
                    f.position[b] = pivot + each * (f.position[b] - pivot);
                }
                f.rotation[b] = (each * f.rotation[b]).normalize();
            }
        }
    }
    for [up, low, hand] in [[Bone::LUpperArm, Bone::LLowerArm, Bone::LHand], [Bone::RUpperArm, Bone::RLowerArm, Bone::RHand]].map(|a| a.map(|b| b as usize)) {
        let (s, w) = (f.position[up], original.position[hand]);
        let a = original.position[low].distance(original.position[up]);
        let b = original.position[hand].distance(original.position[low]);
        let line = w - s;
        let c = line.length();
        if c >= a + b - 1e-3 || c < (a - b).abs() + 1e-3 {
            return None;
        }
        let u = line / c;
        let x = (a * a + c * c - b * b) / (2.0 * c);
        let h = (a * a - x * x).max(0.0).sqrt();
        // The elbow bends the way it bent: from where the old elbow stood off the new line.
        let side = original.position[low] - s;
        let pole = (side - u * side.dot(u)).try_normalize().unwrap_or(Vec3::NEG_Y);
        let elbow = s + u * x + pole * h;
        let turn_up = Quat::from_rotation_arc((f.position[low] - s).normalize(), (elbow - s).normalize());
        let turn_low = Quat::from_rotation_arc((f.position[hand] - f.position[low]).normalize(), (w - elbow).normalize());
        f.rotation[up] = (turn_up * f.rotation[up]).normalize();
        f.rotation[low] = (turn_low * f.rotation[low]).normalize();
        f.position[low] = elbow;
        // The hand and all it holds are back where they were.
        for b in 0..COUNT {
            if under(b, hand) {
                f.position[b] = original.position[b];
                f.rotation[b] = original.rotation[b];
            }
        }
    }
    f.grip = original.grip;
    f.tip = original.tip;
    f.pommel = original.pommel;
    Some(f)
}
