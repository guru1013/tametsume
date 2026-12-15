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
pub fn squash(frames: &mut [crate::solve::Solved], most: f32, events: &[(usize, f32)], ranges: &std::collections::BTreeMap<String, [f32; 2]>) {
    if most <= 0.0 || events.is_empty() {
        return;
    }
    let defaults = std::collections::BTreeMap::new();
    let ks: Vec<f32> = (0..frames.len())
        .map(|i| {
            let mut k = 0.0f32;
            for &(e, w) in events {
                let v = squash_curve(i as i32 - e as i32) * w;
                if v.abs() > k.abs() {
                    k = v;
                }
            }
            (most * k).clamp(-most * 0.5, most)
        })
        .collect();
    // Each frame's hips sink as far as keeps its joints in range (an ankle the sinking hips bend
    // too far takes less), then the amounts are smoothed so the give never jumps. The trunk is
    // drawn shorter in full either way: that turns no joint.
    let took: Vec<f32> = ks
        .iter()
        .zip(frames.iter())
        .map(|(&k, f)| {
            let mut k = k;
            for _ in 0..4 {
                let mut g = f.clone();
                squash_frame(&mut g, k, k);
                let fine = [ranges, &defaults].into_iter().all(|r| {
                    let before = crate::limits::out_of_range(&f.rotation, r);
                    crate::limits::out_of_range(&g.rotation, r).into_iter().all(|(j, over)| before.iter().any(|(b, was)| *b == j && over <= was + 1.0))
                });
                if fine {
                    return k;
                }
                k *= 0.5;
            }
            0.0
        })
        .collect();
    // Where a frame took less than the curve asked, its neighbours give up as large a share,
    // so the give eases off instead of dipping for one frame; elsewhere the curve is untouched.
    let n = took.len();
    let share: Vec<f32> = (0..n).map(|i| if ks[i].abs() > 1e-6 { took[i] / ks[i] } else { 1.0 }).collect();
    let took: Vec<f32> = (0..n)
        .map(|i| ks[i] * (i.saturating_sub(1)..(i + 2).min(n)).map(|j| share[j]).fold(1.0f32, f32::min))
        .collect();
    for ((f, sink), k) in frames.iter_mut().zip(took).zip(ks) {
        squash_frame(f, k, sink);
    }
}

/// `k` shortens the trunk, `sink` drops the hips over bending knees (squash only, not rebound).
fn squash_frame(f: &mut crate::solve::Solved, k: f32, sink: f32) {
    use crate::skeleton::{Bone, COUNT, PARENTS};
    let spine = [Bone::Spine, Bone::Chest, Bone::UpperChest, Bone::Neck, Bone::Head].map(|b| b as usize);
    {
        if k.abs() < 1e-4 {
            return;
        }
        // The hips sink as the knees give (squash only, not the rebound), feet where they are.
        let hips = Bone::Hips as usize;
        let mut drop = glam::Vec3::NEG_Y * sink.max(0.0) * SQUASH_DROP * f.position[hips].y.max(0.0);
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
/// False, changing nothing, where the leg cannot reach.
fn bend_knee(f: &mut crate::solve::Solved, up: usize, low: usize, foot: usize, moved: glam::Vec3) -> bool {
    let (hip, knee, ankle) = (f.position[up], f.position[low], f.position[foot]);
    let old_hip = hip - moved;
    let a = (knee - old_hip).length();
    let b = (ankle - knee).length();
    let line = ankle - hip;
    let c = line.length();
    if c < 1e-4 || c >= a + b - 1e-4 {
        return false;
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
    true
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
/// The most the drawn arc changes in one frame, degrees.
const DRAWN_ARC_STEP: f32 = 1.5;
/// How much longer than solved the drawn arc may draw a straight arm, as a share of its length.
const DRAWN_ARC_REACH: f32 = 0.04;

/// The spine's arc, drawn (`[feel] arc`): each frame the bend of the upper chest against the
/// hips (its swing, not its twist about the spine) is carried further, a third at each spine
/// joint; the shoulders are put back where they stood and the pelvis moves the other way, the
/// knees giving; then both arms are solved again so the hands, the weapon and the fingers stay
/// exactly where they were. Each frame takes as much as keeps its joints in their range (`ranges`
/// as the profile gives them, and the defaults a clip.json reader judges by), its elbows down,
/// its arms out of the trunk and in reach; the amounts change at most DRAWN_ARC_STEP a frame and
/// are lowered where a joint would turn faster or pop than it did solved.
pub fn drawn_arc(frames: &mut [crate::solve::Solved], k: f32, cancel: Option<usize>, ranges: &std::collections::BTreeMap<String, [f32; 2]>, skeleton: &crate::skeleton::Skeleton) {
    if k <= 0.0 || frames.len() < 3 {
        return;
    }
    let n = frames.len();
    // A joint the frame had in range stays in range, by the kind's ranges and by those a
    // reader of clip.json judges with; one already out may go a degree further.
    let defaults = std::collections::BTreeMap::new();
    // An elbow lifted over its shoulder, as the whole-clip check reads it.
    let wings = |f: &crate::solve::Solved| -> std::collections::BTreeSet<String> {
        let g = [f.air < 0.5; 3];
        crate::limits::wings(std::iter::repeat(&f.rotation[..]).take(3), &g).into_iter().map(|v| v.joint).collect()
    };
    // An arm through the trunk, as the clip.json reader poses the body.
    let buried = |f: &crate::solve::Solved| -> std::collections::BTreeSet<String> {
        let at = crate::limits::pose(skeleton, &f.rotation);
        crate::limits::buried(skeleton, std::iter::repeat((&at[..], &f.rotation[..])).take(3)).into_iter().map(|v| v.joint).collect()
    };
    let worse = |a: &crate::solve::Solved, b: &crate::solve::Solved| {
        !wings(b).is_subset(&wings(a)) || !buried(b).is_subset(&buried(a)) || [ranges, &defaults].into_iter().any(|ranges| {
            let before = crate::limits::out_of_range(&a.rotation, ranges);
            crate::limits::out_of_range(&b.rotation, ranges).into_iter().any(|(j, over)| match before.iter().find(|(k, _)| *k == j) {
                Some((_, was)) => over > was + 1.0,
                None => true,
            })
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
                match arc_frame(&frames[i], e, ranges) {
                    Some(f) if !worse(&frames[i], &f) => return e,
                    _ => e *= 0.5,
                }
            }
            0.0
        })
        .collect();
    // Each frame keeps at most what it can take, and the arc changes by no more than
    // DRAWN_ARC_STEP degrees a frame, so it eases into and out of the frames that take little.
    let step = DRAWN_ARC_STEP.to_radians();
    for _ in 0..2 {
        for i in 1..n {
            extra[i] = slope(extra[i], extra[i - 1], step);
        }
        for i in (0..n - 1).rev() {
            extra[i] = slope(extra[i], extra[i + 1], step);
        }
    }
    // A joint that would turn faster from one frame to the next than the solved one did
    // (an elbow already near its speed in a fast swing) takes the arc down there.
    let speeding = |pair: &[crate::solve::Solved]| -> std::collections::BTreeSet<String> {
        crate::limits::snaps(pair.iter().map(|f| &f.rotation[..])).into_iter().map(|v| v.joint).collect()
    };
    let solved_speeds: Vec<_> = (1..n).map(|i| speeding(&frames[i - 1..=i])).collect();
    let popping = |run: &[crate::solve::Solved]| -> std::collections::BTreeSet<String> {
        crate::limits::pops(run.iter().map(|f| &f.rotation[..])).into_iter().map(|v| v.joint).collect()
    };
    let solved_pops: Vec<_> = (3..n).map(|i| popping(&frames[i - 3..=i])).collect();
    for _ in 0..6 {
        let drawn: Vec<_> = (0..n).map(|i| arc_frame(&frames[i], extra[i], ranges).unwrap_or_else(|| frames[i].clone())).collect();
        let mut calm = true;
        for i in 1..n {
            if !speeding(&drawn[i - 1..=i]).is_subset(&solved_speeds[i - 1]) {
                extra[i] *= 0.5;
                extra[i - 1] *= 0.5;
                calm = false;
            }
        }
        for i in 3..n {
            if !popping(&drawn[i - 3..=i]).is_subset(&solved_pops[i - 3]) {
                for e in &mut extra[i - 3..=i] {
                    *e *= 0.5;
                }
                calm = false;
            }
        }
        if calm {
            break;
        }
        for i in 1..n {
            extra[i] = slope(extra[i], extra[i - 1], step);
        }
        for i in (0..n - 1).rev() {
            extra[i] = slope(extra[i], extra[i + 1], step);
        }
    }
    for i in 0..n {
        if let Some(f) = arc_frame(&frames[i], extra[i], ranges) {
            frames[i] = f;
        }
    }
}

/// `v` lowered toward zero until it is within `step` of its neighbour `by`, never past zero.
fn slope(v: f32, by: f32, step: f32) -> f32 {
    let most = if v * by >= 0.0 { by.abs() + step } else { (step - by.abs()).max(0.0) };
    v.signum() * v.abs().min(most)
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
fn arc_frame(original: &crate::solve::Solved, extra: f32, ranges: &std::collections::BTreeMap<String, [f32; 2]>) -> Option<crate::solve::Solved> {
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
    // The shoulders go back where they stood and the pelvis moves the other way, the knees
    // giving to keep the feet: a bend the arms on a haft have no length to follow is drawn
    // in the hips instead.
    let shoulders = |g: &crate::solve::Solved| (g.position[Bone::LUpperArm as usize] + g.position[Bone::RUpperArm as usize]) * 0.5;
    let shift = shoulders(original) - shoulders(&f);
    let planted = original.air < 0.5;
    let legs = [Bone::LLowerLeg, Bone::LFoot, Bone::LToe, Bone::RLowerLeg, Bone::RFoot, Bone::RToe].map(|b| b as usize);
    for b in 0..COUNT {
        if !(planted && legs.contains(&b)) {
            f.position[b] += shift;
        }
    }
    if planted {
        for [up, low, foot] in [[Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot], [Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot]].map(|l| l.map(|b| b as usize)) {
            if !bend_knee(&mut f, up, low, foot, shift) {
                return None;
            }
        }
    }
    for [up, low, hand] in [[Bone::LUpperArm, Bone::LLowerArm, Bone::LHand], [Bone::RUpperArm, Bone::RLowerArm, Bone::RHand]].map(|a| a.map(|b| b as usize)) {
        let (s, w) = (f.position[up], original.position[hand]);
        let a = original.position[low].distance(original.position[up]);
        let mut b = original.position[hand].distance(original.position[low]);
        let line = w - s;
        let c = line.length();
        // An arm already long is drawn a little longer (the forearm, as `stretch` draws it)
        // rather than leave the hand.
        if c >= a + b - 1e-3 && c <= (a + b) * (1.0 + DRAWN_ARC_REACH) {
            b = c - a + 1e-3;
        }
        if c >= a + b - 1e-4 || c < (a - b).abs() + 1e-3 {
            return None;
        }
        let u = line / c;
        let x = (a * a + c * c - b * b) / (2.0 * c);
        let h = (a * a - x * x).max(0.0).sqrt();
        // The elbow bends the way it bent: from where the old elbow stood off the new line,
        // swivelled about that line only as far as keeps this arm's joints in range.
        let side = original.position[low] - s;
        let pole = (side - u * side.dot(u)).try_normalize().unwrap_or(Vec3::NEG_Y);
        let arm_name = if hand == Bone::LHand as usize { "left " } else { "right " };
        let over = |g: &crate::solve::Solved| -> f32 {
            [ranges, &std::collections::BTreeMap::new()]
                .into_iter()
                .flat_map(|r| crate::limits::out_of_range(&g.rotation, r))
                .filter(|(j, _)| j.starts_with(arm_name))
                .map(|(_, o)| o)
                .sum()
        };
        let allowed = over(original) + 0.01;
        let mut best: Option<(f32, crate::solve::Solved)> = None;
        for swivel in [0.0f32, 4.0, -4.0, 8.0, -8.0, 14.0, -14.0, 20.0, -20.0] {
            let pole = Quat::from_axis_angle(u, swivel.to_radians()) * pole;
            let elbow = s + u * x + pole * h;
            let mut g = f.clone();
            let turn_up = Quat::from_rotation_arc((g.position[low] - s).normalize(), (elbow - s).normalize());
            let turn_low = Quat::from_rotation_arc((g.position[hand] - g.position[low]).normalize(), (w - elbow).normalize());
            g.rotation[up] = (turn_up * g.rotation[up]).normalize();
            g.rotation[low] = (turn_low * g.rotation[low]).normalize();
            g.position[low] = elbow;
            // The hand and all it holds are back where they were.
            for b in 0..COUNT {
                if under(b, hand) {
                    g.position[b] = original.position[b];
                    g.rotation[b] = original.rotation[b];
                }
            }
            let o = over(&g);
            if o <= allowed {
                best = Some((o, g));
                break;
            }
            if best.as_ref().map_or(true, |(b, _)| o < *b) {
                best = Some((o, g));
            }
        }
        f = best.unwrap().1;
    }
    f.grip = original.grip;
    f.tip = original.tip;
    f.pommel = original.pommel;
    Some(f)
}


/// Frames of the Gaussian the cartoon filter smooths the pose's acceleration over: about the
/// time a key-to-key move takes in anime action, so the wind-back and overshoot span a move.
const CARTOON_SIGMA: f32 = 4.0;
/// Frames over which the filter fades in from the cancel and each end of the clip, and out
/// after a hit; before a hit, where the blade is aimed and races in, the longer fade.
const CARTOON_FADE: f32 = 4.0;
const CARTOON_FADE_INTO_HIT: f32 = 7.0;
/// How far past the clip's own extremes a pushed turn may go, degrees; a hand may not go
/// further from the pelvis than it ever is in the clip.
const CARTOON_MARGIN: f32 = 10.0;

/// The cartoon animation filter (Wang, Drucker, Agrawala, Cohen, SIGGRAPH 2006): each value is
/// pushed against its own smoothed acceleration, `x - k·σ²·(G * x'')`. A move that starts winds
/// back a little first and one that stops runs past and settles: anticipation and
/// follow-through from the frames alone. The trunk, head, hands, elbows and blade are pushed;
/// spins, flips, the feet and the knees are not, so planted feet stay planted. At each frame in
/// `fixed` (the hits), the cancel and the ends of a clip that is not a loop it fades to nothing;
/// `scale` lowers it frame by frame where the body cannot follow.
pub fn cartoon(poses: &mut [crate::pose::Pose], k: f32, scale: &[f32], fixed: &[usize], cancel: Option<usize>, looped: bool) {
    let n = poses.len();
    if n < 5 || k <= 0.0 {
        return;
    }
    let radius = (CARTOON_SIGMA * 3.0).ceil() as i32;
    let kernel: Vec<f32> = (-radius..=radius).map(|i| (-(i * i) as f32 / (2.0 * CARTOON_SIGMA * CARTOON_SIGMA)).exp()).collect();
    let total: f32 = kernel.iter().sum();
    let at = |i: i32| -> usize { if looped { i.rem_euclid(n as i32) as usize } else { i.clamp(0, n as i32 - 1) as usize } };
    let mut anchors: Vec<usize> = cancel.into_iter().filter(|&c| c < n).collect();
    if !looped {
        anchors.extend([0, n - 1]);
    }
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let weight: Vec<f32> = (0..n)
        .map(|i| {
            let mut w = anchors.iter().map(|&a| smooth((i as f32 - a as f32).abs() / CARTOON_FADE)).fold(1.0, f32::min);
            for &h in fixed.iter().filter(|&&f| f < n) {
                let d = i as f32 - h as f32;
                w = w.min(smooth(if d < 0.0 { -d / CARTOON_FADE_INTO_HIT } else { d / CARTOON_FADE }));
            }
            w * scale.get(i).copied().unwrap_or(1.0)
        })
        .collect();
    hold_creep(poses, k, &weight);
    let original: Vec<crate::pose::Pose> = poses.to_vec();
    let push = |get: &dyn Fn(&crate::pose::Pose) -> glam::Vec3| -> Vec<glam::Vec3> {
        let x: Vec<glam::Vec3> = poses.iter().map(get).collect();
        let accel: Vec<glam::Vec3> = (0..n as i32).map(|i| x[at(i + 1)] - 2.0 * x[at(i)] + x[at(i - 1)]).collect();
        (0..n as i32)
            .map(|i| {
                let smooth: glam::Vec3 = (-radius..=radius).map(|j| accel[at(i + j)] * kernel[(j + radius) as usize]).sum::<glam::Vec3>() / total;
                x[i as usize] - smooth * (k * CARTOON_SIGMA * CARTOON_SIGMA * weight[i as usize])
            })
            .collect()
    };
    let hips = push(&|p| p.hips);
    let hips_turn = push(&|p| p.hips_turn);
    let chest_turn = push(&|p| p.chest_turn);
    let waist_turn = push(&|p| p.waist_turn);
    let head_turn = push(&|p| p.head_turn);
    let right_hand = push(&|p| p.right_hand);
    let left_hand = push(&|p| p.left_hand);
    let right_elbow = push(&|p| p.right_elbow);
    let left_elbow = push(&|p| p.left_elbow);
    let blade = push(&|p| p.blade);
    let left_blade = push(&|p| p.left_blade);
    // Each pushed value kept inside the clip's own range plus the margin: a turn, and a turn
    // against the part it sits on (the neck, the waist), so a pose already at the edge of what
    // the body does is not pushed past it.
    let envelope = |get: &dyn Fn(&crate::pose::Pose) -> glam::Vec3| -> (glam::Vec3, glam::Vec3) {
        let lo = original.iter().map(get).fold(glam::Vec3::splat(f32::MAX), glam::Vec3::min) - glam::Vec3::splat(CARTOON_MARGIN);
        let hi = original.iter().map(get).fold(glam::Vec3::splat(f32::MIN), glam::Vec3::max) + glam::Vec3::splat(CARTOON_MARGIN);
        (lo, hi)
    };
    let within = |v: glam::Vec3, (lo, hi): (glam::Vec3, glam::Vec3)| v.clamp(lo, hi);
    let (e_hips, e_chest, e_waist, e_head) = (envelope(&|p| p.hips_turn), envelope(&|p| p.chest_turn), envelope(&|p| p.waist_turn), envelope(&|p| p.head_turn));
    let (e_spine, e_neck) = (envelope(&|p| p.chest_turn - p.hips_turn), envelope(&|p| p.head_turn - p.chest_turn));
    let reach = |get: &dyn Fn(&crate::pose::Pose) -> glam::Vec3| original.iter().map(|p| (get(p) - p.hips).length()).fold(0.0, f32::max);
    let (r_right, r_left) = (reach(&|p| p.right_hand), reach(&|p| p.left_hand));
    let held = |hand: glam::Vec3, pelvis: glam::Vec3, most: f32| {
        let d = hand - pelvis;
        if d.length() > most { pelvis + d * (most / d.length()) } else { hand }
    };
    for (i, p) in poses.iter_mut().enumerate() {
        // Off the ground the game carries the body: its pelvis stays where it was written.
        if p.air < 0.5 {
            p.hips = hips[i];
        }
        p.hips_turn = within(hips_turn[i], e_hips);
        p.chest_turn = within(p.hips_turn + within(within(chest_turn[i], e_chest) - p.hips_turn, e_spine), e_chest);
        p.waist_turn = within(waist_turn[i], e_waist);
        p.head_turn = within(p.chest_turn + within(within(head_turn[i], e_head) - p.chest_turn, e_neck), e_head);
        p.right_hand = held(right_hand[i], p.hips, r_right);
        p.left_hand = held(left_hand[i], p.hips, r_left);
        p.right_elbow = right_elbow[i].try_normalize().unwrap_or(p.right_elbow);
        p.left_elbow = left_elbow[i].try_normalize().unwrap_or(p.left_elbow);
        p.blade = blade[i].try_normalize().unwrap_or(p.blade);
        p.left_blade = left_blade[i].try_normalize().unwrap_or(p.left_blade);
    }
}


/// Under this much travel a frame (metres, the hands and pelvis together, a degree of turn
/// counted as 5 mm) the body is held still.
const HOLD_STILL: f32 = 0.004;
/// The fewest still frames that make a hold, and how far after it a burst must start.
const HOLD_FRAMES: usize = 6;
/// The share of the burst's travel a hold creeps back by, per unit of `cartoon`.
const HOLD_CREEP: f32 = 0.15;

/// Each hold that a burst ends (a pose kept still for frames, then thrown somewhere in a few)
/// creeps back against the burst as it is held, slow at first and most just before it goes:
/// the gathering (溜め) that keys copied frame by frame lose. `weight` fades it as the cartoon
/// filter fades.
fn hold_creep(poses: &mut [crate::pose::Pose], k: f32, weight: &[f32]) {
    use crate::pose::Pose;
    let n = poses.len();
    let travel = |a: &Pose, b: &Pose| {
        a.hips.distance(b.hips) + a.right_hand.distance(b.right_hand) + a.left_hand.distance(b.left_hand)
            + 0.005 * ((a.chest_turn - b.chest_turn).abs().max_element() + (a.hips_turn - b.hips_turn).abs().max_element())
    };
    let speed: Vec<f32> = (0..n).map(|i| if i == 0 { 0.0 } else { travel(&poses[i], &poses[i - 1]) }).collect();
    let mut i = 1;
    while i < n {
        if speed[i] >= HOLD_STILL {
            i += 1;
            continue;
        }
        let start = i - 1;
        while i < n && speed[i] < HOLD_STILL {
            i += 1;
        }
        let end = i - 1;
        if end - start + 1 < HOLD_FRAMES || i >= n {
            continue;
        }
        // The burst: from the hold's last frame until the body is still again or 12 frames on.
        let mut stop = i;
        while stop + 1 < n && stop < i + 12 && speed[stop + 1] >= HOLD_STILL {
            stop += 1;
        }
        let (held, thrown) = (poses[end], poses[stop]);
        if travel(&held, &thrown) < HOLD_STILL * 8.0 {
            continue;
        }
        for j in start..=end {
            let u = (j - start) as f32 / (end - start) as f32;
            let a = -HOLD_CREEP * k * u * u * (3.0 - 2.0 * u) * weight[j];
            let p = &mut poses[j];
            let back = |now: glam::Vec3, from: glam::Vec3, to: glam::Vec3| now + (to - from) * a;
            if p.air < 0.5 {
                p.hips = back(p.hips, held.hips, thrown.hips);
            }
            p.hips_turn = back(p.hips_turn, held.hips_turn, thrown.hips_turn);
            p.chest_turn = back(p.chest_turn, held.chest_turn, thrown.chest_turn);
            p.waist_turn = back(p.waist_turn, held.waist_turn, thrown.waist_turn);
            p.head_turn = back(p.head_turn, held.head_turn, thrown.head_turn);
            p.right_hand = back(p.right_hand, held.right_hand, thrown.right_hand);
            p.left_hand = back(p.left_hand, held.left_hand, thrown.left_hand);
            p.blade = back(p.blade, held.blade, thrown.blade).try_normalize().unwrap_or(p.blade);
        }
    }
}
