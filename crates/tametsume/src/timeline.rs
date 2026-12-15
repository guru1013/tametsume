//! Sample the keyed poses over time, with overlapping action and follow-through.

use crate::pose::{Pose, resolve};
use crate::spec::{Arc, Ease, MotionSpec};
use glam::{Quat, Vec3};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub struct Key {
    pub t: f32,
    pub pose: Pose,
    pub ease: Ease,
    pub follow: f32,
    pub hit: bool,
    /// The end of a `hold`: nothing may start moving before it.
    pub held: bool,
    /// A point the weapon hand passes through on its way here.
    pub via: Option<Vec3>,
    /// Which way round the hand and blade swing into this key.
    pub arc: Arc,
}

pub fn keys(spec: &MotionSpec) -> Result<Vec<Key>, String> {
    if spec.keys.len() < 2 {
        return Err("a motion needs at least two keys".into());
    }
    let mut out: Vec<Key> = Vec::new();
    for k in &spec.keys {
        if out.last().is_some_and(|p| k.t <= p.t) {
            return Err(format!("key at t = {} must come after the previous key", k.t));
        }
        out.push(Key {
            t: k.t,
            pose: resolve(spec, &k.pose)?,
            ease: k.ease,
            follow: k.follow,
            hit: k.hit,
            held: k.held,
            via: k.via.map(crate::pose::model),
            arc: k.arc.unwrap_or(Arc::Short),
        });
    }
    // A key that is held still has no follow-through: the wobble would creep through the hold.
    for i in 0..out.len().saturating_sub(1) {
        if out[i + 1].held {
            out[i].follow = 0.0;
        }
    }
    Ok(out)
}

fn ease(e: Ease, x: f32) -> f32 {
    match e {
        Ease::Linear => x,
        Ease::Smooth => x * x * (3.0 - 2.0 * x),
        Ease::Out => 1.0 - (1.0 - x).powf(2.5),
        Ease::Snap => 1.0 - (1.0 - x).powi(4),
        Ease::In => x.powf(2.2),
    }
}

/// Travel along an arc around a pivot that moves from `pa` to `pb` (the shoulder, carried by
/// the trunk), so a hand swings instead of cutting through the body.
fn arc(a: Vec3, b: Vec3, [pa, pb]: [Vec3; 2], x: f32, way: Arc) -> Vec3 {
    let (u, v) = (a - pa, b - pb);
    let (lu, lv) = (u.length(), v.length());
    let pivot = pa.lerp(pb, x);
    if lu < 1e-4 || lv < 1e-4 {
        return a.lerp(b, x);
    }
    let (axis, angle) = turn_way(u, v, way);
    pivot + Quat::from_axis_angle(axis, angle * x) * (u / lu) * (lu + (lv - lu) * x)
}

/// Axis and angle from direction `a` to `b`, the way round `way` asks for.
fn turn_way(a: Vec3, b: Vec3, way: Arc) -> (Vec3, f32) {
    let (axis, angle) = turn_between(a, b).to_axis_angle();
    // The short way, as a slerp from no turn takes it.
    let (axis, angle) = if angle > std::f32::consts::PI { (-axis, std::f32::consts::TAU - angle) } else { (axis, angle) };
    if angle < 1e-4 || way == Arc::Short {
        return (axis, angle);
    }
    let long = (-axis, std::f32::consts::TAU - angle);
    let forward = |(axis, angle): (Vec3, f32)| -(Quat::from_axis_angle(axis, angle * 0.5) * a.normalize()).z;
    match way {
        Arc::Long => long,
        Arc::Front if forward(long) > forward((axis, angle)) => long,
        Arc::Back if forward(long) < forward((axis, angle)) => long,
        _ => (axis, angle),
    }
}

/// The turn that takes direction `a` to `b`. For nearly opposite directions any axis would do,
/// and picking one per frame made a weapon flip between the over and the under path; this one
/// always goes over the top (or, for a vertical weapon, round through the front).
fn turn_between(a: Vec3, b: Vec3) -> Quat {
    let (a, b) = (a.normalize_or_zero(), b.normalize_or_zero());
    if a == Vec3::ZERO || b == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    if a.dot(b) > -0.995 {
        return Quat::from_rotation_arc(a, b);
    }
    let side = if a.y.abs() < 0.9 { Vec3::Y } else { Vec3::Z };
    let axis = a.cross(side).normalize();
    Quat::from_axis_angle(axis, a.angle_between(b))
}

/// Anime spacing: progress packed toward the keys (溜め before leaving one, 詰め arriving at the
/// next), so the drawings between sit near the poses and the crossing takes few frames. A move
/// eased `in` arrives at full speed, as a blow into its target does, so only its start is packed.
fn packed(e: Ease, x: f32, tsume: f32) -> f32 {
    if tsume <= 0.0 {
        return x;
    }
    let p = 1.0 + 3.0 * tsume.clamp(0.0, 1.0);
    let x = x.clamp(0.0, 1.0);
    match e {
        // Its ease already lingers at the start.
        Ease::In => x.powf(1.0 + (p - 1.0) * 0.5),
        Ease::Linear => x,
        _ => {
            let (a, b) = (x.powf(p), (1.0 - x).powf(p));
            a / (a + b)
        }
    }
}

/// Segment index and eased progress at time `t`.
fn locate(keys: &[Key], t: f32, tsume: f32) -> (usize, f32) {
    if t <= keys[0].t {
        return (0, 0.0);
    }
    for i in 0..keys.len() - 1 {
        if t < keys[i + 1].t {
            let x = (t - keys[i].t) / (keys[i + 1].t - keys[i].t);
            // A short move has no room to pack: the crossing still needs two or three drawings.
            let room = ((keys[i + 1].t - keys[i].t - 0.05) / 0.25).clamp(0.0, 1.0);
            return (i, ease(keys[i + 1].ease, packed(keys[i + 1].ease, x, tsume * room)));
        }
    }
    (keys.len() - 2, 1.0)
}

/// Damped wobble after each key that asks for follow-through: returns (segment, weight).
fn overshoot<'a>(
    keys: &'a [Key],
    t: f32,
    hz: f32,
    decay: f32,
) -> impl Iterator<Item = (&'a Pose, &'a Pose, f32)> {
    keys.windows(2).filter_map(move |w| {
        let since = t - w[1].t;
        if w[1].follow == 0.0 || since <= 0.0 || since > decay * 6.0 {
            return None;
        }
        // Starts at zero so the pose itself is hit exactly.
        let k = w[1].follow * (since * hz * TAU).sin() * (-since / decay).exp() * 1.6;
        Some((&w[0].pose, &w[1].pose, k))
    })
}

/// How far ahead in the keys one part of the trunk runs at `t`: the kinetic chain. A blow is
/// thrown from the ground up: the pelvis turns first and is already braking when the blow
/// lands, the chest a little later, and the arm arrives at full speed (proximal to distal:
/// Putnam 1993; Cheetham et al. 2008; Fleisig et al. 1999).
///
/// Away from the hits a part simply runs `lead` ahead, as before. Into a hit the lead shrinks
/// to nothing, so every part is on the authored pose on the hit frame and a part ahead slows
/// into the blow: at the hit it runs at `1 - brake` of its keyed speed. A part with a short
/// lead holds its speed longer and brakes later, so the hips peak first and the chest after.
/// Through the follow-through it trails by as much (the arm and weapon carry on past the trunk),
/// with its speed unbroken at the hit, and over the next stretch it returns to its lead.
fn chain_offset(keys: &[Key], t: f32, lead: f32, brake: f32) -> f32 {
    if lead <= 0.0 || brake <= 0.0 {
        return lead;
    }
    // `d = size * (1 - (1 - u)^n)` over `span`: its slope at the hit is `size * n / span`.
    // A slope under 1 keeps the part from ever running backwards.
    let brake = brake.min(0.9);
    let shape = |size: f32, span: f32, u: f32| {
        let n = (brake * span / size).max(1.0);
        size * (1.0 - (1.0 - u.clamp(0.0, 1.0)).powf(n))
    };
    let hits = || (1..keys.len()).filter(|&h| keys[h].hit);
    let span = |h: usize| (keys[h].t - keys[h - 1].t).max(lead / brake).max(1e-3);
    for h in hits() {
        let hit = keys[h].t;
        if t <= hit && t > hit - span(h) {
            return shape(lead, span(h), (hit - t) / span(h));
        }
    }
    for h in hits() {
        let (hit, Some(next)) = (keys[h].t, keys.get(h + 1)) else { continue };
        let follow = (next.t - hit).max(1e-3);
        // Trail by `lead`, or less on a follow-through too short to brake that much in.
        let behind = lead.min(brake * follow);
        if t > hit && t <= next.t {
            return -shape(behind, follow, (t - hit) / follow);
        }
        let back = keys.get(h + 2).map_or(0.2, |k| k.t - next.t).max((lead + behind) * 2.0);
        if t > next.t && t < next.t + back {
            let u = (t - next.t) / back;
            return -behind + (lead + behind) * u * u * (3.0 - 2.0 * u);
        }
    }
    lead
}

/// A whole-body turn (spin, flip, tumble) carried through its keys at an even rate: each key
/// passed on the way keeps the speed it had, and only a key where the turn stops or reverses
/// brings it to rest. Eased per key, a somersault nearly stopped at every key on the way round.
fn turning(keys: &[Key], t: f32, value: impl Fn(&Pose) -> f32) -> f32 {
    let (i, _) = locate(keys, t, 0.0);
    let (k0, k1) = (&keys[i], &keys[i + 1]);
    let span = (k1.t - k0.t).max(1e-4);
    let u = ((t - k0.t) / span).clamp(0.0, 1.0);
    let (v0, v1) = (value(&k0.pose), value(&k1.pose));
    if v0 == v1 {
        return v0;
    }
    // The rate through key j, from its neighbours; zero where the turn stops or turns back.
    let rate = |j: usize| -> f32 {
        if j == 0 || j + 1 >= keys.len() {
            return 0.0;
        }
        let (before, after) = (value(&keys[j].pose) - value(&keys[j - 1].pose), value(&keys[j + 1].pose) - value(&keys[j].pose));
        if before * after <= 0.0 {
            return 0.0;
        }
        (value(&keys[j + 1].pose) - value(&keys[j - 1].pose)) / (keys[j + 1].t - keys[j - 1].t)
    };
    let (m0, m1) = (rate(i) * span, rate(i + 1) * span);
    // Cubic Hermite; with both ends at rest this is the smooth ease the other parts use.
    let (u2, u3) = (u * u, u * u * u);
    (2.0 * u3 - 3.0 * u2 + 1.0) * v0 + (u3 - 2.0 * u2 + u) * m0 + (-2.0 * u3 + 3.0 * u2) * v1 + (u3 - u2) * m1
}

/// A part running ahead must not start the next move inside a `hold`: it waits for the hold's
/// end and then gathers its lead over twice as long, so it never jumps.
fn after_holds(keys: &[Key], t: f32, offset: f32) -> f32 {
    if offset <= 0.0 {
        return offset;
    }
    let mut offset = offset;
    for end in keys.iter().filter(|k| k.held).map(|k| k.t) {
        if t <= end {
            offset = offset.min(end - t);
        } else {
            offset = offset.min((t - end) * 0.5);
        }
    }
    offset.max(0.0)
}

/// Pelvis height of the body positions are written for.
const STANDING_HIPS: f32 = 0.91;

/// The middle of the shoulder line over the floor under the pelvis, carried by the hips and
/// chest: the pivot of a shaped hand arc.
fn pivot(pose: &Pose) -> Vec3 {
    crate::pose::chest_of(pose).1
}

/// How far apart the keys sit around `t`, in seconds, smoothly: dense keys copied from capture
/// already hold their own lead and lag, and the ones added here would blur them.
fn spacing(keys: &[Key], t: f32) -> f32 {
    const WIDTH: f32 = 0.1;
    let near: f32 = keys.iter().map(|k| (1.0 - (k.t - t).abs() / WIDTH).max(0.0)).sum();
    if near <= 0.0 { f32::INFINITY } else { WIDTH / near }
}

/// A move this long or shorter keeps the leads and drags as written; a longer one stretches
/// them with its length (up to four times), so slow moves overlap by the same share as quick ones.
const OVERLAP_PACE: f32 = 0.45;

/// How long the move around `t` lasts, in seconds, blended across each key over 0.15 s either
/// side so the leads it sets never jump.
fn pace(keys: &[Key], t: f32) -> f32 {
    const W: f32 = 0.15;
    let n = keys.len();
    if n < 2 {
        return 0.0;
    }
    let len = |i: usize| keys[i + 1].t - keys[i].t;
    let i = (0..n - 1).find(|&i| t < keys[i + 1].t).unwrap_or(n - 2);
    let (from, to) = (t - keys[i].t, keys[i + 1].t - t);
    if from < W && i > 0 {
        let u = 0.5 + 0.5 * from.max(0.0) / W;
        len(i - 1) * (1.0 - u) + len(i) * u
    } else if to < W && i + 2 < n {
        let u = 0.5 + 0.5 * to.max(0.0) / W;
        len(i + 1) * (1.0 - u) + len(i) * u
    } else {
        len(i)
    }
}

/// `cycle` is the length of a loop in seconds, with `keys` repeated around it.
pub fn sample(keys: &[Key], spec: &MotionSpec, t: f32, cycle: Option<f32>) -> Pose {
    let f = &spec.feel;
    // Leads and drags fade out where the keys sit two frames apart or closer.
    let fps = crate::compile::FPS as f32;
    let fade = if f.leads { ((spacing(keys, t) * fps - 1.5) / 1.5).clamp(0.0, 1.0) } else { 0.0 };
    // A slow move spreads its parts further apart in time than a quick one: captured motion
    // overlaps by a share of the move, not by a fixed few frames, and parts that all set off
    // and settle on the same frame read as a mannequin (`overlap`).
    let slow = (pace(keys, t) / OVERLAP_PACE).clamp(1.0, 4.0);
    let (hips_lead, chest_lead) = (f.hips_lead * fade * slow, f.chest_lead * fade * slow);
    let (blade_drag, head_drag) = (f.blade_drag * fade * slow, f.head_drag * fade * slow);
    let at = |t: f32| {
        let (i, x) = locate(keys, t, f.tsume);
        (&keys[i].pose, &keys[i + 1].pose, x)
    };
    let v = |a: Vec3, b: Vec3, x: f32| a.lerp(b, x);
    let dir = |a: Vec3, b: Vec3, x: f32| {
        let (axis, angle) = turn_between(a, b).to_axis_angle();
        (Quat::from_axis_angle(axis, angle * x) * a).normalize()
    };

    // The pelvis leads, the chest follows, then the hands, then blade and head.
    // The lead ramps in, so the first frame is exactly the first pose (combo seams).
    let ramp = ((t - keys[0].t) / 0.1).clamp(0.0, 1.0);
    // Around a hit the lead of each part follows the kinetic chain; `chain = 0` keeps it fixed.
    let brake = 0.7 * f.chain.clamp(0.0, 1.0);
    let part = |lead: f32| at(t + after_holds(keys, t, chain_offset(keys, t, lead * ramp, brake)));
    let (a, b, x) = part(hips_lead);
    let mut out = Pose {
        hips: v(a.hips, b.hips, x),
        hips_turn: v(a.hips_turn, b.hips_turn, x),
        ..Pose::default()
    };
    // The twist climbs the spine: waist first, then the ribs.
    let (a, b, x) = part(chest_lead * 1.7);
    out.waist_turn = v(a.waist_turn, b.waist_turn, x);
    let (a, b, x) = part(chest_lead * 0.6);
    out.chest_turn = v(a.chest_turn, b.chest_turn, x);
    // The arms settle after the trunk, but are on their pose at a hit.
    let near = keys.iter().filter(|k| k.hit).map(|k| ((t - k.t).abs() / 0.1).min(1.0)).fold(1.0, f32::min);
    // Only an arm that holds nothing, and not under anime spacing, whose crossings are packed
    // into a few frames on purpose: an arm holding the weapon was posed with the trunk, and
    // pulled behind it the blade leaves the line it was written on.
    // A share of the move, as long as `arm_drag` on a move of OVERLAP_PACE: a quick one drags less.
    let arm_drag = f.arm_drag * (pace(keys, t) / OVERLAP_PACE).clamp(0.0, 4.0) * fade * near * ramp * (1.0 - f.tsume.clamp(0.0, 1.0));
    let (i, _) = locate(keys, t, f.tsume);
    let into = &keys[(i + 1).min(keys.len() - 1)];
    let (a, b, x) = at(t);
    let (fa, fb, fx) = at(t - arm_drag);
    let empty = spec.weapon.kind == crate::spec::Kind::Empty;
    out.spin = turning(keys, t, |p| p.spin);
    out.flip = turning(keys, t, |p| p.flip);
    out.tumble = turning(keys, t, |p| p.tumble);
    // A key that shapes its arc swings the hand about the chest where the trunk has carried it;
    // otherwise about a fixed point at standing chest height, as before.
    let old = into.via.is_none() && into.arc == Arc::Short;
    let pivots = || if old { [Vec3::new(0.0, 1.22, 0.0); 2] } else { [pivot(a), pivot(b)] };
    out.right_hand = match into.via {
        // Through the point written, half way there.
        Some(via) => {
            let [pa, pb] = pivots();
            let mid = pa.lerp(pb, 0.5);
            if x < 0.5 {
                arc(a.right_hand, via, [pa, mid], x * 2.0, into.arc)
            } else {
                arc(via, b.right_hand, [mid, pb], x * 2.0 - 1.0, into.arc)
            }
        }
        None => arc(a.right_hand, b.right_hand, pivots(), x, into.arc),
    };
    out.left_hand = arc(a.left_hand, b.left_hand, pivots(), x, Arc::Short);
    out.right_elbow = dir(a.right_elbow, b.right_elbow, x);
    out.left_elbow = dir(a.left_elbow, b.left_elbow, x);
    out.left_wrist = a.left_wrist.lerp(b.left_wrist, x);
    out.right_wrist = a.right_wrist.lerp(b.right_wrist, x);
    // The free arms settle after the trunk: the left unless it holds the haft, the right only
    // when nothing is in it.
    // Not while the whole body wheels or flies: the arms are tucked to the turn, and a lag
    // there swings them across it.
    let wheeling = |p: &Pose, q: &Pose| p.spin != q.spin || p.flip != q.flip || p.tumble != q.tumble || p.air > 0.0 || q.air > 0.0;
    // Faded out over 0.15 s toward such a stretch, so the arms never jump onto the key.
    let calm = keys
        .windows(2)
        .filter(|w| wheeling(&w[0].pose, &w[1].pose))
        .map(|w| ((w[0].t - t).max(t - w[1].t).max(0.0) / 0.15).min(1.0))
        .fold(1.0, f32::min);
    let calm = calm * calm * (3.0 - 2.0 * calm);
    let (fa, fb, fx) = if calm < 1.0 { at(t - arm_drag * calm) } else { (fa, fb, fx) };
    // Nor anywhere in a motion that leaves the ground or wheels: its arms are timed to the turn.
    let grounded = keys.windows(2).all(|w| !wheeling(&w[0].pose, &w[1].pose));
    if grounded && arm_drag * calm > 0.0 {
        let free_left = fa.two_handed < 0.5 && fb.two_handed < 0.5;
        // About the same pivots as the undragged arc, from the key the dragged arm is heading to.
        let (fi, _) = locate(keys, t - arm_drag * calm, f.tsume);
        let finto = &keys[(fi + 1).min(keys.len() - 1)];
        let fold = finto.via.is_none() && finto.arc == Arc::Short;
        let fpivots = if fold { [Vec3::new(0.0, 1.22, 0.0); 2] } else { [pivot(fa), pivot(fb)] };
        if free_left {
            out.left_hand = arc(fa.left_hand, fb.left_hand, fpivots, fx, Arc::Short);
            out.left_elbow = dir(fa.left_elbow, fb.left_elbow, fx);
            out.left_wrist = fa.left_wrist.lerp(fb.left_wrist, fx);
        }
        if empty && into.via.is_none() && finto.via.is_none() {
            out.right_hand = arc(fa.right_hand, fb.right_hand, fpivots, fx, finto.arc);
            out.right_elbow = dir(fa.right_elbow, fb.right_elbow, fx);
            out.right_wrist = fa.right_wrist.lerp(fb.right_wrist, fx);
        }
    }
    out.two_handed = a.two_handed + (b.two_handed - a.two_handed) * x;
    out.grip = a.grip + (b.grip - a.grip) * x;
    out.grip_firm = a.grip_firm + (b.grip_firm - a.grip_firm) * x;
    out.knees = [a.knees[0].lerp(b.knees[0], x), a.knees[1].lerp(b.knees[1], x)];
    out.air = a.air + (b.air - a.air) * x;
    for s in 0..2 {
        // A moving foot lifts off the floor; a foot that stays put stays exactly put.
        let travel = Vec3::new(b.feet[s].x - a.feet[s].x, 0.0, b.feet[s].z - a.feet[s].z);
        let lift = (travel.length() * 0.18).min(0.12) * (x * PI).sin();
        out.feet[s] = v(a.feet[s], b.feet[s], x) + Vec3::Y * lift;
        out.foot_turn[s] = a.foot_turn[s].lerp(b.foot_turn[s], x);
        // A foot planted through a spin stays put on the floor while the body turns over it.
        // Feet are written in the turned frame, so between keys a planted foot would cut the
        // chord of its own arc (and lift, having "travelled"): carry it in the world instead.
        if a.spin != b.spin {
            let ground = |p: &Pose| Vec3::new(p.hips.x, 0.0, p.hips.z);
            let world = |p: &Pose, f: Vec3| ground(p) + crate::pose::turn(Vec3::new(p.spin, 0.0, 0.0)) * (f - ground(p));
            let (w0, w1) = (world(a, a.feet[s]), world(b, b.feet[s]));
            let planted = a.feet[s].y < 0.13 && b.feet[s].y < 0.13 && a.air < 0.5 && b.air < 0.5;
            if planted && w0.distance(w1) < 0.12 {
                let g = ground(&out);
                let w = w0.lerp(w1, x);
                out.feet[s] = g + crate::pose::turn(Vec3::new(out.spin, 0.0, 0.0)).inverse() * (w - g);
                let yaw = |p: &Pose| p.spin + p.foot_turn[s].x;
                out.foot_turn[s].x = yaw(a) + (yaw(b) - yaw(a)) * x - out.spin;
            }
        }
        // The same through a flip or a tumble, which turn about the pelvis: a foot standing on
        // the floor while the body wheels over it (a cartwheel's landing, a walkover).
        if (a.flip != b.flip || a.tumble != b.tumble) && a.spin == b.spin {
            let pivot = |p: &Pose| Vec3::new(0.0, STANDING_HIPS, 0.0) + p.hips;
            let over = |p: &Pose| crate::pose::turn(Vec3::new(0.0, p.flip, p.tumble));
            let world = |p: &Pose, f: Vec3| pivot(p) + over(p) * (f - pivot(p));
            let (w0, w1) = (world(a, a.feet[s]), world(b, b.feet[s]));
            if w0.y < 0.13 && w1.y < 0.13 && w0.distance(w1) < 0.12 {
                let w = w0.lerp(w1, x);
                out.feet[s] = pivot(&out) + over(&out).inverse() * (w - pivot(&out));
            }
        }
    }
    // A hand closes from the little finger to the thumb, not all at once.
    for finger in 0..5 {
        let (a, b, x) = at(t - (4 - finger) as f32 * 0.008 * ramp);
        for side in 0..2 {
            let (from, to) = (a.fingers[side].curl[finger], b.fingers[side].curl[finger]);
            out.fingers[side].curl[finger] = from + (to - from) * x;
        }
    }
    let (a, b, x) = at(t);
    for side in 0..2 {
        let (from, to) = (a.fingers[side], b.fingers[side]);
        out.fingers[side].spread = from.spread + (to.spread - from.spread) * x;
        out.fingers[side].hook = from.hook + (to.hook - from.hook) * x;
    }
    // The blade trails the hand, but not at a hit: there it has to be where it was authored.
    // (Making it whip faster through the hit was tried: swords already turn about as fast in
    // a frame as reference attacks ever do, and it broke `blink_swing` and the edge.)
    let (a, b, x) = at(t - blade_drag * near);
    let (i, _) = locate(keys, t - blade_drag * near, f.tsume);
    let (axis, angle) = turn_way(a.blade, b.blade, keys[(i + 1).min(keys.len() - 1)].arc);
    out.blade = (Quat::from_axis_angle(axis, angle * x) * a.blade).normalize();
    out.left_blade = dir(a.left_blade, b.left_blade, x);
    let (a, b, x) = at(t - head_drag);
    out.head_turn = v(a.head_turn, b.head_turn, x);

    // Follow-through travels down the chain with the same ordering.
    let (hz, decay) = (f.follow_hz, f.follow_decay);
    for (a, b, k) in overshoot(keys, t, hz, decay) {
        out.hips += (b.hips - a.hips) * k * 0.4;
        out.hips_turn += (b.hips_turn - a.hips_turn) * k * 0.5;
    }
    for (a, b, k) in overshoot(keys, t - 0.02, hz, decay) {
        out.chest_turn += (b.chest_turn - a.chest_turn) * k;
        out.waist_turn += (b.waist_turn - a.waist_turn) * k;
    }
    for (a, b, k) in overshoot(keys, t - 0.035, hz, decay) {
        out.right_hand += (b.right_hand - a.right_hand) * k * 0.6;
        out.left_hand += (b.left_hand - a.left_hand) * k * 0.6;
    }
    for (a, b, k) in overshoot(keys, t - 0.055, hz, decay) {
        // Turned on through the same arc, not added: a sum of directions can cancel and flip.
        let on = |d: Vec3, from: Vec3, to: Vec3| {
            let (axis, angle) = turn_between(from, to).to_axis_angle();
            // As far as the old sum went, so the feel of follow-through is unchanged.
            let chord = 2.0 * (angle * 0.5).sin();
            (Quat::from_axis_angle(axis, (chord * k).atan()) * d).normalize()
        };
        out.blade = on(out.blade, a.blade, b.blade);
        out.left_blade = on(out.left_blade, a.left_blade, b.left_blade);
    }
    for (a, b, k) in overshoot(keys, t - 0.07, hz, decay) {
        out.head_turn += (b.head_turn - a.head_turn) * k * 0.7;
    }

    if let Some(fl) = &spec.float {
        // With nothing to push from, twisting the chest against the pelvis turns both: the
        // chest goes less far than written and the hips and legs swing the other way.
        let back = (out.chest_turn - keys[0].pose.chest_turn) * fl.reaction.clamp(0.0, 1.0);
        out.hips_turn -= back;
        // The legs hang from the pelvis and trail it: they are carried by where the pelvis was a
        // moment ago, turned as it was then.
        let (a, b, x) = at(t - fl.dangle);
        let (was, was_turn) = (v(a.hips, b.hips, x), v(a.hips_turn, b.hips_turn, x) - back);
        let pelvis = Vec3::new(0.0, STANDING_HIPS, 0.0);
        let swing = crate::pose::turn(was_turn);
        for s in 0..2 {
            out.feet[s] = was + pelvis + swing * (out.feet[s] - pelvis);
        }
        let rate = cycle.map_or(fl.rate, |c| (c * fl.rate).round().max(1.0) / c);
        let bob = (t * TAU * rate).sin() * fl.bob;
        out.hips.y += bob;
        out.right_hand.y += bob;
        out.left_hand.y += bob;
        for s in 0..2 {
            out.feet[s].y += bob;
        }
    }

    // Breathing, faded in only while the keys are holding still. A loop breathes throughout, a
    // whole number of times, so that it closes.
    let (a, b, _) = at(t);
    let still = (a.right_hand - b.right_hand).length() < 0.05 && (a.hips - b.hips).length() < 0.03;
    if still || cycle.is_some() {
        let rate = cycle.map_or(0.55, |c| (c * 0.55).round().max(1.0) / c);
        let breath = (t * TAU * rate).sin() * f.breath;
        out.hips.y += breath * 0.5;
        out.right_hand.y += breath;
        out.left_hand.y += breath;
    }
    out
}

#[cfg(test)]
mod turn_tests {
    use super::*;

    #[test]
    fn opposite_directions_always_turn_the_same_way_round() {
        // Nearly opposite: from_rotation_arc alone picks some axis, and a hair's change in the
        // keys sent the weapon under instead of over.
        for wobble in [-0.004f32, 0.0, 0.004] {
            let (a, b) = (Vec3::new(wobble, 0.0, 1.0).normalize(), Vec3::new(-wobble, 0.0, -1.0).normalize());
            let (axis, angle) = turn_between(a, b).to_axis_angle();
            let middle = Quat::from_axis_angle(axis, angle * 0.5) * a;
            assert!(middle.y > 0.99, "{wobble}: {middle}");
        }
        // Vertical ones go round through the front.
        let (axis, angle) = turn_between(Vec3::Y, Vec3::NEG_Y).to_axis_angle();
        assert!((Quat::from_axis_angle(axis, angle * 0.5) * Vec3::Y).z.abs() > 0.99);
    }
}
