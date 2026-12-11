//! Tracked physics (`[feel] track`): a hand-held ragdoll. The compiled motion is what the body
//! means to do; here the trunk, neck, head and arms are rigid masses on joints, and each joint is
//! a damped spring (a PD servo with a torque limit) chasing the compiled pose. What they do is
//! laid back over the motion: the trunk and head lag, overshoot and settle, a free arm swings
//! after the body, the elbows trail. The arms' and weapon's own mass, moved as written, pushes
//! the trunk round as it would push a real one.
//!
//! What must not move does not: the pelvis is pinned to the compiled path, so the body cannot
//! fall and the legs and feet are untouched; hands on the weapon are put back where they were
//! by solving the arm again from the shoulder the trunk carried away, so the weapon and its
//! edge are exactly as compiled; and the springs stiffen into every hit, the cancel frame and
//! the last frame, which come out as compiled.
//!
//! What is integrated is each joint's turn away from the compiled pose (semi-implicit Euler,
//! 1200 Hz): the motion's own angular accelerations, the shove of the joint above and the arms'
//! load, smoothed so the keys' drawn snaps are not felt, pull it away; the spring, scaled by the
//! inertia of everything hanging from the joint, pulls it back. Last, a guard keeps less of the
//! result wherever a joint would go further past its range, jump in a frame, or an arm sink
//! deeper into the body than compiled.
//!
//! Fixed step, no randomness: the same motion gives the same clip. No balance is learned.

use crate::pose::Pose;
use crate::skeleton::{Bone, COUNT, PARENTS, Skeleton};
use crate::solve::Solved;
use crate::spec::{Kind, Strike, Track, Weapon};
use glam::{Mat3, Quat, Vec3};

/// Integration steps per 60 fps frame: 1200 Hz.
const SUBSTEPS: usize = 20;
/// Frames before a pinned frame over which the springs stiffen into it, and after a hit over
/// which they let go again.
const GATHER: f32 = 5.0;
const RELEASE: f32 = 4.0;
/// How much stiffer (in frequency) a joint is on a pinned frame.
const PIN_STIFF: f32 = 4.0;
/// After a hit the springs loosen by `[track] loosen` of their frequency, over this many frames.
const LOOSE: f32 = 12.0;
/// The pelvis on its legs: frequency (Hz) and damping of the knees' give, the most it sinks or
/// rises (m) and tips (radians), and how much of the blow's momentum it takes per unit of
/// `[track] root`.
const ROOT_HZ: f32 = 3.5;
const ROOT_ZETA: f32 = 0.4;
const ROOT_SINK: f32 = 0.09;
const ROOT_RISE: f32 = 0.015;
const ROOT_TIP: f32 = 0.12;
const ROOT_TAKE: f32 = 1.5;
const ROOT_TIP_RATE: f32 = 2.5;
/// Of the arms' and weapon's inertial load on the trunk, the part passed on. Anime keys stop
/// a blade dead in one frame, which no body would; the whole of that reads as a lurch.
const LOAD: f32 = 0.5;
/// The body feels the motion through a smoothing of this many Hz: the keys' own snaps and
/// stops are drawn as they are, and only the broad strokes move its mass.
const FEEL_HZ: f32 = 5.0;
/// A joint moving less than this (m) in a frame is standing still.
const STILL: f32 = 0.008;
/// The most angular acceleration (rad/s²) the felt motion asks of a joint.
const FELT_MOST: f32 = 400.0;

/// Radians an elbow on the weapon may swing from where it was compiled.
const SWIVEL: f32 = 0.2;
/// And one holding nothing.
const FREE_SWIVEL: f32 = 0.5;

#[derive(Clone, Copy, PartialEq)]
enum Group {
    Trunk,
    Head,
    Arm,
}

/// One simulated segment: the bone, its spring, and how far it may stray from the pose.
#[derive(Clone, Copy)]
struct Joint {
    bone: usize,
    group: Group,
    /// Natural frequency (Hz), damping ratio and the most angular acceleration its spring may
    /// give (rad/s², with the weight hanging from it) when it holds the weapon or is part of the
    /// trunk; `free` the same for an arm that holds nothing. Gains are per unit of inertia, so
    /// the spring is as strong as what it carries is heavy.
    hz: f32,
    zeta: f32,
    torque: f32,
    free: [f32; 3],
    /// Degrees the result may differ from the compiled bone, approached softly.
    stray: f32,
    /// Share of the body's mass.
    share: f32,
}

const fn joint(bone: Bone, group: Group, hz: f32, zeta: f32, torque: f32, free: [f32; 3], stray: f32, share: f32) -> Joint {
    Joint { bone: bone as usize, group, hz, zeta, torque, free, stray, share }
}

const NONE: [f32; 3] = [0.0; 3];

/// How much of each spring's damping `[track] bounce` = 1 takes away.
const BOUNCE_UNDAMP: f32 = 0.45;

/// Parents before children.
const JOINTS: [Joint; 11] = [
    joint(Bone::Spine, Group::Trunk, 8.0, 0.6, 600.0, NONE, 10.0, 0.10),
    joint(Bone::Chest, Group::Trunk, 8.0, 0.6, 600.0, NONE, 10.0, 0.12),
    joint(Bone::UpperChest, Group::Trunk, 8.0, 0.6, 600.0, NONE, 10.0, 0.15),
    joint(Bone::Neck, Group::Head, 6.0, 0.55, 500.0, NONE, 6.0, 0.012),
    joint(Bone::Head, Group::Head, 6.0, 0.5, 500.0, NONE, 9.0, 0.07),
    joint(Bone::LUpperArm, Group::Arm, 9.0, 0.6, 2000.0, [5.5, 0.5, 1500.0], 25.0, 0.027),
    joint(Bone::LLowerArm, Group::Arm, 10.0, 0.6, 2000.0, [6.0, 0.5, 1500.0], 30.0, 0.016),
    joint(Bone::LHand, Group::Arm, 12.0, 0.6, 2000.0, [8.0, 0.6, 1500.0], 20.0, 0.006),
    joint(Bone::RUpperArm, Group::Arm, 9.0, 0.6, 2000.0, [5.5, 0.5, 1500.0], 25.0, 0.027),
    joint(Bone::RLowerArm, Group::Arm, 10.0, 0.6, 2000.0, [6.0, 0.5, 1500.0], 30.0, 0.016),
    joint(Bone::RHand, Group::Arm, 12.0, 0.6, 2000.0, [8.0, 0.6, 1500.0], 20.0, 0.006),
];

/// Bones between the pelvis and the arms that are not simulated but carried rigidly by their
/// parent: the collarbones ride on the upper chest.
const CARRIED: [Bone; 2] = [Bone::LShoulder, Bone::RShoulder];

fn rotvec(q: Quat) -> Vec3 {
    let q = if q.w < 0.0 { -q } else { q };
    q.to_scaled_axis()
}

fn exp(v: Vec3) -> Quat {
    Quat::from_scaled_axis(v)
}

/// The angle (radians) of the turn `q`.
fn angle(q: Quat) -> f32 {
    rotvec(q).length()
}

fn skew_inertia(m: f32, c: Vec3) -> Mat3 {
    // Parallel axis: a point mass `m` at `c`.
    Mat3::from_diagonal(Vec3::splat(m * c.length_squared())) - m * Mat3::from_cols(c * c.x, c * c.y, c * c.z)
}

/// Mass, first moment and inertia about the joint, in the rest pose's frame.
#[derive(Clone, Copy)]
struct Mass {
    m: f32,
    /// Mass times the centre of mass, from the joint.
    mc: Vec3,
    inertia: Mat3,
}

impl Mass {
    fn add(self, other: Mass) -> Mass {
        Mass { m: self.m + other.m, mc: self.mc + other.mc, inertia: self.inertia + other.inertia }
    }
    fn centre(&self) -> Vec3 {
        self.mc / self.m.max(1e-6)
    }
    /// Inertia about the centre of mass.
    fn about_centre(&self) -> Mat3 {
        self.inertia - skew_inertia(self.m, self.centre())
    }
}

/// A box `size` = [across, along, deep] hanging along `axis` from its joint.
fn segment(m: f32, along: Vec3, across: f32, deep: f32) -> Mass {
    let length = along.length().max(0.02);
    let axis = along / length;
    // In the segment's own frame (y along), about its centre.
    let centre = Mat3::from_diagonal(Vec3::new(
        m * (length * length + deep * deep) / 12.0,
        m * (across * across + deep * deep) / 12.0,
        m * (length * length + across * across) / 12.0,
    ));
    let turn = Mat3::from_quat(Quat::from_rotation_arc(Vec3::Y, axis));
    let half = along * 0.5;
    Mass { m, mc: half * m, inertia: turn * centre * turn.transpose() + skew_inertia(m, half) }
}

/// The weapon's mass, held by the hand whose wrist is at `wrist` turned by `hand` (authored),
/// with its grip at `grip` and pointing at `tip`.
fn weapon_load(weapon: &Weapon, mass: f32, wrist: Vec3, hand: Quat, grip: Vec3, tip: Vec3) -> Mass {
    let to = hand.inverse();
    let along = (tip - grip).normalize_or(Vec3::NEG_Z);
    let (reach, spread) = match weapon.kind {
        Kind::Hammer => (weapon.length * 0.85, 0.2),
        Kind::Pistol | Kind::Empty => (0.05, 0.1),
        _ => (((weapon.length - weapon.handle) * 0.5).abs().max(0.05), weapon.length + weapon.handle),
    };
    let c = to * (grip + along * reach - wrist);
    let d = to * along;
    let rod = mass * spread * spread / 12.0 * (Mat3::IDENTITY - Mat3::from_cols(d * d.x, d * d.y, d * d.z));
    Mass { m: mass, mc: c * mass, inertia: rod + skew_inertia(mass, c) }
}

/// The weight of being pinned at frame `x` (fractional): 1 on a pinned frame, rising over
/// `GATHER` frames into it and falling over `RELEASE` after a hit.
fn pinned(pins: &[(usize, bool)], x: f32) -> f32 {
    let smooth = |u: f32| {
        let u = u.clamp(0.0, 1.0);
        u * u * (3.0 - 2.0 * u)
    };
    pins.iter()
        .map(|&(p, hit)| {
            let d = x - p as f32;
            if d <= 0.0 {
                smooth(1.0 + d / GATHER)
            } else if hit {
                smooth(1.0 - d / RELEASE)
            } else {
                smooth(1.0 - d / 1.5)
            }
        })
        .fold(0.0, f32::max)
}

/// How far into the follow-through after a hit the body is let go, 0..1: stiff into the blow
/// (溜め→詰め), loose after it, so the weight carries through the zanshin and the springs then
/// take hold again (Neff and Fiume's varying stiffness, the anime way round).
fn relaxed(hits: &[(usize, Strike)], x: f32) -> f32 {
    hits.iter()
        .map(|&(f, _)| {
            let d = x - f as f32;
            if d <= 0.0 { 0.0 } else { (d / RELEASE).min(1.0) * (1.0 - (d - RELEASE) / LOOSE).clamp(0.0, 1.0) }
        })
        .fold(0.0, f32::max)
}

/// The damping ratio every joint has once the cancel has passed: the body goes back to its
/// guard without swinging past it, which a game that does not cut the clip there would show.
const SETTLE_ZETA: f32 = 0.9;
/// How far the trunk and head may stray after the cancel, as a share of their `stray`: the
/// three trunk joints together then stay within about 10 degrees.
const SETTLE_STRAY: f32 = 0.3;

/// The damping ratio at least, at frame `x`: none before the cancel, `SETTLE_ZETA` from two
/// frames after it.
fn settled(cancel: Option<usize>, x: f32) -> f32 {
    cancel.map_or(0.0, |c| SETTLE_ZETA * ((x - c as f32) / 2.0).clamp(0.0, 1.0))
}

/// What the simulation is told, per motion.
pub struct Setup<'a> {
    pub skeleton: &'a Skeleton,
    pub poses: &'a [Pose],
    pub weapon: &'a Weapon,
    /// Frames of the hits and what lands each.
    pub hits: &'a [(usize, Strike)],
    /// Frames that must come out as compiled besides the hits: the cancel, the last.
    pub fixed: &'a [usize],
    /// 0..1, how much of the simulation is kept.
    pub amount: f32,
    pub gains: Track,
    /// How much of each blow's push the knees take (`[track] root`, or the kind's).
    pub root: f32,
    /// The cancel frame: after it the body settles into what follows without swinging past it.
    pub cancel: Option<usize>,
    /// Per frame, 0 to 1, how far the left hand bears on the floor (a cartwheel, a hand
    /// landing): held where it was compiled, as on a weapon, or the spring drags it off its spot.
    pub left_on_floor: &'a [f32],
}

/// How far a hand at wrist height `y` (m above the floor) bears on it: fully with the palm
/// down (the wrist 8 cm up or less), starting from 32 cm, so a hand coming down is taken
/// over gradually rather than snapped onto its spot in one frame.
pub fn on_floor(y: f32) -> f32 {
    ((0.32 - y) / 0.24).clamp(0.0, 1.0)
}

/// What the simulation did on one frame: each joint's world rotation, in the order of
/// `JOINTS`, and how far the pelvis sank (m) and tipped (a turn about a level axis).
#[derive(Clone, Copy)]
struct Step {
    q: [Quat; JOINTS.len()],
    drop: f32,
    tilt: Vec3,
    /// How far each joint may stray, as a share of its `stray`: a softer spring is let go
    /// further.
    slack: [f32; JOINTS.len()],
}

type Run = Vec<Step>;

/// Replace `frames` with what the tracked body does.
pub fn apply(frames: &mut [Solved], setup: &Setup) {
    let amount = setup.amount.clamp(0.0, 1.0);
    if amount <= 0.0 || frames.len() < 3 {
        return;
    }
    let authored: Vec<Solved> = frames.to_vec();
    let mut pins: Vec<(usize, bool)> = setup.hits.iter().map(|&(f, _)| (f, true)).collect();
    pins.extend(setup.fixed.iter().map(|&f| (f, false)));
    pins.push((0, false));
    pins.retain(|&(f, _)| f < frames.len());
    // The pelvis is held by the same pins except the holds after the last blow: a held kick or
    // zanshin is where the knees take the blow's weight.
    let mut grounded = pins.clone();
    // A pose the keys hold still is held still: anime holds its gathered pose dead, so the
    // springs settle into it as they do into a hit, and the hold is exactly as compiled.
    for i in 1..frames.len() {
        // The body's ends, as the staging measure reads a hold.
        let moved = [Bone::Head, Bone::LHand, Bone::RHand, Bone::LFoot, Bone::RFoot, Bone::Hips]
            .map(|b| authored[i].position[b as usize].distance(authored[i - 1].position[b as usize]))
            .into_iter()
            .fold(authored[i].tip.distance(authored[i - 1].tip), f32::max);
        // The frame the body arrives on is the first of the hold.
        if moved < STILL {
            pins.push((i - 1, false));
            pins.push((i, false));
            if setup.hits.iter().any(|&(f, _)| f > i) {
                grounded.push((i - 1, false));
                grounded.push((i, false));
            }
        }
    }
    let joints = simulate(&authored, setup, &pins);
    let root = settle(&authored, setup, &grounded);
    let slack = JOINTS.map(|j| match j.group {
        Group::Trunk => (1.0 / setup.gains.trunk.max(0.01).sqrt()).clamp(1.0, 2.0),
        Group::Head => (1.0 / setup.gains.head.max(0.01).sqrt()).clamp(1.0, 2.0),
        Group::Arm => 1.0,
    });
    // Once the cancel has passed the trunk and head may stray only a third as far: whatever the
    // body still carries, it goes back to its guard without swinging far past it.
    let run: Run = joints
        .into_iter()
        .zip(root)
        .enumerate()
        .map(|(i, (q, (drop, tilt)))| {
            let calm = settled(setup.cancel, i as f32) / SETTLE_ZETA;
            let slack = std::array::from_fn(|k| match JOINTS[k].group {
                Group::Arm => slack[k],
                _ => slack[k] * (1.0 - calm) + SETTLE_STRAY * calm,
            });
            Step { q, drop, tilt, slack }
        })
        .collect();
    let share = |i: usize| amount * (1.0 - pin_out(&pins, i));
    let lowered = |i: usize| amount * (1.0 - pin_out(&grounded, i));
    // How much of the simulation a frame can keep, found by halving: `ok(i, f)` says whether
    // `f` of it is fine on frame `i`.
    let most = |ok: &dyn Fn(usize, f32) -> bool| -> Vec<f32> {
        let mut cap: Vec<f32> = (0..frames.len())
            .map(|i| {
                if ok(i, 1.0) {
                    return 1.0;
                }
                let (mut lo, mut hi) = (0.0f32, 1.0f32);
                for _ in 0..10 {
                    let mid = (lo + hi) * 0.5;
                    if ok(i, mid) { lo = mid } else { hi = mid }
                }
                lo
            })
            .collect();
        ease(&mut cap);
        cap
    };
    // The knees first, alone: where they would take a held hand out of reach, or bend a joint
    // further past its range than compiled, the pelvis gives less. Then the trunk and arms over
    // what the knees kept, by the same rules.
    let mut sink = most(&|i, f| fine(&authored[i], &run[i], setup, i, (0.0, lowered(i) * f)));
    gently(&mut sink);
    let mut cap = most(&|i, f| fine(&authored[i], &run[i], setup, i, (share(i) * f, lowered(i) * sink[i])));
    // Over the whole clip: a joint that now jumps in one frame, or an elbow raised over a low
    // hand, where the compiled motion had none (or less), gives the simulation up around it.
    let ground = vec![true; frames.len()];
    let faults = |f: &[Solved]| {
        let rot = || f.iter().map(|x| &x.rotation[..crate::skeleton::BODY]);
        let mut all = crate::limits::pops(rot());
        all.extend(crate::limits::snaps(rot()));
        all.extend(crate::limits::wings(rot(), &ground));
        all.extend(crate::limits::scan(rot()));
        let at: Vec<Vec<Vec3>> = f.iter().map(|x| crate::limits::pose(setup.skeleton, &x.rotation)).collect();
        all.extend(crate::limits::buried(setup.skeleton, at.iter().map(Vec::as_slice).zip(rot())));
        all
    };
    let before = faults(&authored);
    // A hand seen from the chest moves no further in one frame than the compiled clip's
    // fastest: the trunk lagging under a hand that is held still can make it look to jump.
    let steps = |f: &[Solved]| -> Vec<f32> {
        let at = |x: &Solved, hand: Bone| {
            let uc = Bone::UpperChest as usize;
            x.rotation[uc].inverse() * (x.position[hand as usize] - x.position[uc])
        };
        (0..f.len())
            .map(|i| if i == 0 { 0.0 } else { [Bone::LHand, Bone::RHand].map(|h| at(&f[i - 1], h).distance(at(&f[i], h))).into_iter().fold(0.0, f32::max) })
            .collect()
    };
    let fastest = steps(&authored).into_iter().fold(0.0, f32::max);
    // Where the compiled motion itself jumps in a frame, that crossing is drawn: it is left as
    // it is, or the joints around it are judged as moving in ways they were not.
    let rot = || authored.iter().map(|x| &x.rotation[..crate::skeleton::BODY]);
    for v in crate::limits::snaps(rot()).into_iter().chain(crate::limits::pops(rot())) {
        for c in &mut cap[v.frame.saturating_sub(1)..(v.frame + 2).min(frames.len())] {
            *c = 0.0;
        }
    }
    ease(&mut cap);
    for round in 0..10 {
        for (i, frame) in frames.iter_mut().enumerate() {
            let w = (share(i) * cap[i], lowered(i) * sink[i]);
            *frame = if w.0 > 0.0 || w.1 > 0.0 { compose(&authored[i], &run[i], setup, i, w) } else { authored[i].clone() };
        }
        let worse: Vec<usize> = faults(frames)
            .into_iter()
            .filter(|v| before.iter().find(|u| u.joint == v.joint).is_none_or(|u| v.angle.abs() > u.angle.abs() + 0.1))
            .map(|v| v.frame)
            .chain(steps(frames).into_iter().enumerate().filter(|&(_, d)| d > fastest + 0.002).map(|(i, _)| i))
            .collect();
        if worse.is_empty() {
            break;
        }
        // The trunk and arms give way first; the knees only once that has not been enough.
        for f in worse {
            for i in f.saturating_sub(2)..(f + 3).min(frames.len()) {
                cap[i] *= 0.5;
                if round >= 4 {
                    sink[i] *= 0.5;
                }
            }
        }
        ease(&mut cap);
        gently(&mut sink);
    }
}

/// The pelvis's share changes by at most a tenth a frame: its weight shows when it jerks.
fn gently(cap: &mut [f32]) {
    for i in 1..cap.len() {
        cap[i] = cap[i].min(cap[i - 1] + 0.1);
    }
    for i in (1..cap.len()).rev() {
        cap[i - 1] = cap[i - 1].min(cap[i] + 0.1);
    }
}

/// The share kept changes by at most a fifth a frame.
fn ease(cap: &mut [f32]) {
    for i in 1..cap.len() {
        cap[i] = cap[i].min(cap[i - 1] + 0.2);
    }
    for i in (1..cap.len()).rev() {
        cap[i - 1] = cap[i - 1].min(cap[i] + 0.2);
    }
}

/// Whether `w` of the simulation keeps the hands on the weapon within reach and asks no joint
/// more than the compiled frame does.
fn fine(authored: &Solved, run: &Step, setup: &Setup, i: usize, w: (f32, f32)) -> bool {
    if !reaches(authored, run, setup, i, w) {
        return false;
    }
    let tried = compose(authored, run, setup, i, w);
    // Degrees or centimetres past the limit, per joint.
    let past = |v: &crate::limits::Violation| (v.angle - v.limit).abs();
    let worse = |was: Vec<crate::limits::Violation>, now: Vec<crate::limits::Violation>| {
        now.iter().any(|v| {
            let before = was.iter().find(|u| u.joint == v.joint).map_or(0.0, past);
            past(v) > before + 1e-3
        })
    };
    // The scan counts a joint only when it is out for three frames: show it this one three times.
    let angles = |f: &Solved| crate::limits::scan(std::iter::repeat_n(&f.rotation[..crate::skeleton::BODY], 3));
    if worse(angles(authored), angles(&tried)) {
        return false;
    }
    let depth = |f: &Solved| {
        let at = crate::limits::pose(setup.skeleton, &f.rotation);
        let both = [(&at[..], &f.rotation[..]), (&at[..], &f.rotation[..])];
        crate::limits::buried(setup.skeleton, both.into_iter())
    };
    !worse(depth(authored), depth(&tried))
}

/// On the frame itself the result is exactly as compiled, two thirds and one third so on the
/// frames beside it.
fn pin_out(pins: &[(usize, bool)], i: usize) -> f32 {
    pins.iter().map(|&(p, _)| (1.0 - p.abs_diff(i) as f32 / 3.0).max(0.0)).fold(0.0, f32::max)
}

/// How much the left hand is held to where it was compiled at frame `x`: on a weapon, on the
/// floor, or landing a blow.
fn left_held(setup: &Setup, i: usize, x: f32) -> f32 {
    let on = if setup.weapon.kind == Kind::Dual { 1.0 } else { setup.poses[i].two_handed.clamp(0.0, 1.0) };
    let on = on.max(setup.left_on_floor.get(i).copied().unwrap_or(0.0));
    let striking = setup
        .hits
        .iter()
        .filter(|(_, s)| *s == Strike::LeftHand)
        .map(|&(f, _)| pinned(&[(f, true)], x))
        .fold(0.0, f32::max);
    on.max(striking)
}

/// Stiffness and torque multipliers of joint `j`, and whether it carries an arm held to the
/// weapon (1) or free (0).
fn gains_of(j: &Joint, setup: &Setup, i: usize, x: f32) -> (f32, f32, f32) {
    let g = &setup.gains;
    let left = matches!(j.bone, b if b == Bone::LUpperArm as usize || b == Bone::LLowerArm as usize || b == Bone::LHand as usize);
    let (scale, hold) = match j.group {
        Group::Trunk => (g.trunk, 1.0),
        Group::Head => (g.head, 1.0),
        Group::Arm if left => {
            let hold = left_held(setup, i, x);
            (g.free + (g.arms - g.free) * hold, hold)
        }
        // The right hand is always on the weapon, or is the fist that strikes.
        Group::Arm => (g.arms, 1.0),
    };
    (scale.max(0.01), scale.max(0.01), hold)
}

fn simulate(frames: &[Solved], setup: &Setup, pins: &[(usize, bool)]) -> Vec<[Quat; JOINTS.len()]> {
    let skeleton = setup.skeleton;
    let n = frames.len();
    let fps = crate::compile::FPS as f32;
    let h = 1.0 / (fps * SUBSTEPS as f32);
    let body = skeleton.volumes.map_or(55.0, |v| v.mass_kg);
    let size = skeleton.rest[Bone::Hips as usize].y / 0.91;

    // Each joint's segment: from its joint to the next one down the chain.
    let reach = |bone: Bone| -> Vec3 {
        let b = bone as usize;
        let child = match bone {
            Bone::Spine => Bone::Chest,
            Bone::Chest => Bone::UpperChest,
            Bone::UpperChest => Bone::Neck,
            Bone::Neck => Bone::Head,
            Bone::LUpperArm => Bone::LLowerArm,
            Bone::LLowerArm => Bone::LHand,
            Bone::RUpperArm => Bone::RLowerArm,
            Bone::RLowerArm => Bone::RHand,
            Bone::Head => return Vec3::Y * 0.2 * size,
            Bone::LHand => return skeleton.offset(Bone::LHand as usize).normalize() * 0.17 * size,
            Bone::RHand => return skeleton.offset(Bone::RHand as usize).normalize() * 0.17 * size,
            _ => return Vec3::Y * 0.1,
        } as usize;
        skeleton.rest[child] - skeleton.rest[b]
    };
    let weapon_mass = crate::physics::weapon_mass(setup.weapon);
    let first = &frames[0];
    let mass: Vec<Mass> = JOINTS
        .iter()
        .map(|j| {
            let bone: Bone = bone_of(j.bone);
            let m = body * j.share;
            let (across, deep) = match j.group {
                Group::Trunk => (0.30 * size, 0.19 * size),
                Group::Head if j.bone == Bone::Head as usize => (0.18 * size, 0.2 * size),
                _ => (0.08 * size, 0.08 * size),
            };
            let mut own = segment(m, reach(bone), across, deep);
            let wrist = first.position[j.bone];
            if j.bone == Bone::RHand as usize && weapon_mass > 0.0 {
                own = own.add(weapon_load(setup.weapon, weapon_mass, wrist, first.rotation[j.bone], first.grip, first.tip));
            }
            if j.bone == Bone::LHand as usize && setup.weapon.kind == Kind::Dual
                && let Some([grip, tip]) = first.off
            {
                own = own.add(weapon_load(setup.weapon, weapon_mass, wrist, first.rotation[j.bone], grip, tip));
            }
            own
        })
        .collect();

    // The arms' and weapon's load on the trunk as compiled: the force at the shoulders and the
    // moment about the origin it takes to move them so, per frame.
    let arms: Vec<usize> = (5..JOINTS.len()).collect();
    let centre = |f: &Solved, k: usize| f.position[JOINTS[k].bone] + f.rotation[JOINTS[k].bone] * mass[k].centre();
    let spin = |a: &Solved, b: &Solved, k: usize| rotvec(b.rotation[JOINTS[k].bone] * a.rotation[JOINTS[k].bone].inverse()) * fps;
    let loads: Vec<(Vec3, Vec3)> = (0..n)
        .map(|i| {
            if i == 0 || i + 1 >= n {
                return (Vec3::ZERO, Vec3::ZERO);
            }
            let (a, b, c) = (&frames[i - 1], &frames[i], &frames[i + 1]);
            let mut force = Vec3::ZERO;
            let mut moment = Vec3::ZERO;
            for &k in &arms {
                let at = centre(b, k);
                let acc = (centre(c, k) - at * 2.0 + centre(a, k)) * fps * fps;
                let turning = (spin(b, c, k) - spin(a, b, k)) * fps;
                let r = Mat3::from_quat(b.rotation[JOINTS[k].bone]);
                let inertia = r * mass[k].about_centre() * r.transpose();
                force += acc * mass[k].m;
                moment += at.cross(acc * mass[k].m) + inertia * turning;
            }
            (force * LOAD, moment * LOAD)
        })
        .collect();

    // What each joint's segment is made to do, per frame, as compiled: the turn it is given,
    // the shove of the joint it hangs from, and on the trunk what the arms and weapon cost it.
    // A body left alone keeps turning as it was; these are the angular accelerations its
    // springs must supply, and what they fail to supply is the lag.
    let up: [usize; 11] = [usize::MAX, 0, 1, 2, 3, 2, 5, 6, 2, 8, 9];
    let drive: Vec<[Vec3; JOINTS.len()]> = (0..n)
        .map(|i| {
            let mut out = [Vec3::ZERO; JOINTS.len()];
            if i == 0 || i + 1 >= n {
                return out;
            }
            let (a, b, c) = (&frames[i - 1], &frames[i], &frames[i + 1]);
            for (k, j) in JOINTS.iter().enumerate() {
                let bone = j.bone;
                let turning = (spin(b, c, k) - spin(a, b, k)) * fps;
                let p = b.position[bone];
                let shove = (c.position[bone] - p * 2.0 + a.position[bone]) * fps * fps;
                let r = |d: usize| Mat3::from_quat(b.rotation[JOINTS[d].bone]);
                let mut carried = Mat3::ZERO;
                let mut moment = Vec3::ZERO;
                for d in (0..JOINTS.len()).filter(|&d| below(d, k)) {
                    let at = centre(b, d) - p;
                    carried += r(d) * mass[d].about_centre() * r(d).transpose() + skew_inertia(mass[d].m, at);
                    moment -= at.cross(shove * mass[d].m);
                }
                if j.group == Group::Trunk {
                    let (force, about_origin) = loads[i];
                    moment -= about_origin - p.cross(force);
                }
                out[k] = carried.inverse() * moment - turning;
            }
            out
        })
        .collect();

    let bounce = setup.gains.bounce.clamp(0.0, 1.0);
    let mut lag = [Vec3::ZERO; JOINTS.len()];
    let mut lag_speed = [Vec3::ZERO; JOINTS.len()];
    let mut felt = [Vec3::ZERO; JOINTS.len()];
    let mut out: Vec<[Quat; JOINTS.len()]> = Vec::with_capacity(n);
    let record = |lag: &[Vec3; JOINTS.len()], i: usize, out: &mut Vec<[Quat; JOINTS.len()]>| {
        let mut row = [Quat::IDENTITY; JOINTS.len()];
        for (k, j) in JOINTS.iter().enumerate() {
            // The head carries the drawn overshoot; the trunk, which the arms on the weapon hang
            // from, only its undamped swing, or the wrists would have to bend past their range.
            let drawn = if matches!(j.group, Group::Head) { 1.0 + bounce } else { 1.0 };
            row[k] = (exp(lag[k] * drawn) * frames[i].rotation[j.bone]).normalize();
        }
        out.push(row);
    };
    record(&lag, 0, &mut out);
    let smooth = std::f32::consts::TAU * FEEL_HZ;
    for i in 0..n - 1 {
        for sub in 0..SUBSTEPS {
            let x = i as f32 + sub as f32 / SUBSTEPS as f32;
            let s = x - i as f32;
            let pin = pinned(pins, x);
            let loose = relaxed(setup.hits, x);
            let after_cancel = settled(setup.cancel, x);
            let mut push = [Vec3::ZERO; JOINTS.len()];
            for (k, j) in JOINTS.iter().enumerate() {
                // The keys' own snaps are drawn, not felt: only the motion's broad strokes move
                // the body's mass.
                let wanted = drive[i][k].lerp(drive[i + 1][k], s);
                felt[k] += (wanted - felt[k]) * (smooth * h).min(1.0);
                let (stiff, strong, hold) = gains_of(j, setup, i, x);
                // After the cancel a soft part is soft no longer.
                let calm = after_cancel / SETTLE_ZETA;
                let stiff = stiff + (stiff.max(1.0) - stiff) * calm;
                let blend = |a: f32, f: f32| if j.free == NONE { a } else { f + (a - f) * hold };
                let hz = blend(j.hz, j.free[0]) * stiff.sqrt() * (1.0 + (PIN_STIFF - 1.0) * pin) * (1.0 - setup.gains.loosen.clamp(0.0, 0.9) * loose * (1.0 - pin));
                let zeta = (blend(j.zeta, j.free[1]) * (1.0 - BOUNCE_UNDAMP * bounce)).max(after_cancel);
                let most = blend(j.torque, j.free[2]) * strong * (1.0 + 9.0 * pin);
                let w = std::f32::consts::TAU * hz;
                let (from, from_speed) = match up[k] {
                    usize::MAX => (Vec3::ZERO, Vec3::ZERO),
                    p => (lag[p], lag_speed[p]),
                };
                let servo = ((from - lag[k]) * w * w + (from_speed - lag_speed[k]) * 2.0 * zeta * w).clamp_length_max(most);
                push[k] = servo + felt[k].clamp_length_max(FELT_MOST) * (1.0 - pin);
            }
            for k in 0..JOINTS.len() {
                lag_speed[k] += push[k] * h;
                lag[k] += lag_speed[k] * h;
            }
        }
        record(&lag, i + 1, &mut out);
    }
    out
}

/// The pelvis on its knees: how far it sinks and tips each frame. Each blow pushes back on the
/// body with the momentum of what lands it; the knees give under it and come back up, a lightly
/// damped spring that the pins of the cancel, the last frame and the holds hold to nothing.
fn settle(frames: &[Solved], setup: &Setup, pins: &[(usize, bool)]) -> Vec<(f32, Vec3)> {
    let n = frames.len();
    let take = setup.root.max(0.0);
    let mut out = vec![(0.0, Vec3::ZERO); n];
    if take <= 0.0 {
        return out;
    }
    let fps = crate::compile::FPS as f32;
    let h = 1.0 / (fps * SUBSTEPS as f32);
    let body = setup.skeleton.volumes.map_or(55.0, |v| v.mass_kg);
    let weapon = crate::physics::weapon_mass(setup.weapon);
    let calm: Vec<(usize, bool)> = pins.iter().copied().filter(|&(_, hit)| !hit).collect();
    // The velocity given to the pelvis at each hit: sinking, and tipping toward the blow.
    let kicks: Vec<(usize, f32, Vec3)> = setup
        .hits
        .iter()
        .filter(|&&(f, _)| f >= 1 && f < n)
        .map(|&(f, strike)| {
            let at = |s: &Solved| match strike {
                Strike::Weapon if setup.weapon.kind != Kind::Empty => s.grip,
                Strike::Weapon | Strike::RightHand => s.position[Bone::RHand as usize],
                Strike::LeftHand => s.position[Bone::LHand as usize],
                Strike::LeftFoot => s.position[Bone::LFoot as usize],
                Strike::RightFoot => s.position[Bone::RFoot as usize],
            };
            // The blow at its fastest over the frames into it.
            let v = (f.saturating_sub(4).max(1)..=f)
                .map(|g| (at(&frames[g]) - at(&frames[g - 1])) * fps)
                .fold(Vec3::ZERO, |a, b| if b.length() > a.length() { b } else { a });
            // What lands the blow: an arm and what it holds, or a leg.
            let mass = if strike.is_foot() { 0.16 * body } else { 0.05 * body + weapon };
            let share = (mass / body) * take;
            let level = Vec3::new(v.x, 0.0, v.z);
            (f, ROOT_TAKE * share * v.length(), Vec3::Y.cross(level) * ROOT_TIP_RATE * share)
        })
        .collect();
    let (mut d, mut dv, mut t, mut tv) = (0.0f32, 0.0f32, Vec3::ZERO, Vec3::ZERO);
    for i in 0..n - 1 {
        for &(f, sink, tip) in &kicks {
            if f == i {
                dv += sink;
                tv += tip;
            }
        }
        for sub in 0..SUBSTEPS {
            let x = i as f32 + sub as f32 / SUBSTEPS as f32;
            // A pin holds the pelvis to the compiled one and takes the bounce out of it.
            let still = pinned(&calm, x);
            let w = std::f32::consts::TAU * ROOT_HZ * (1.0 + (PIN_STIFF - 1.0) * still);
            let zeta = (ROOT_ZETA + (1.0 - ROOT_ZETA) * still).max(settled(setup.cancel, x));
            let a = -w * w * d - 2.0 * zeta * w * dv;
            dv += a * h;
            d += dv * h;
            let at = -w * w * t - 2.0 * zeta * w * tv;
            tv += at * h;
            t += tv * h;
        }
        // Softly within what the legs can give.
        let most = if d >= 0.0 { ROOT_SINK } else { ROOT_RISE };
        let tilt = angle(exp(t));
        let tip = if tilt > 1e-6 { t * (ROOT_TIP * (tilt / ROOT_TIP).tanh() / tilt) } else { t };
        out[i + 1] = (most * (d / most).tanh(), tip);
    }
    out
}

/// The frame with the pelvis sunk and tipped by `w` of the simulation: everything above it
/// carried along, the legs solved again from the moved hips to the feet where they were.
/// Returns the frame and the turn the upper body was carried by.
fn rooted(authored: &Solved, run: &Step, skeleton: &Skeleton, w: f32) -> (Solved, Quat) {
    let turn = exp(run.tilt * w);
    let hips = Bone::Hips as usize;
    let at = authored.position[hips];
    let to = at - Vec3::Y * (run.drop * w);
    if w <= 0.0 || (run.drop.abs() < 1e-6 && run.tilt.length() < 1e-6) {
        return (authored.clone(), Quat::IDENTITY);
    }
    let mut out = authored.clone();
    let legs = [Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot, Bone::LToe, Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot, Bone::RToe].map(|b| b as usize);
    for b in 0..COUNT {
        if legs.contains(&b) {
            continue;
        }
        out.rotation[b] = (turn * authored.rotation[b]).normalize();
        out.position[b] = to + turn * (authored.position[b] - at);
    }
    for [up, low, foot] in [[Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot], [Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot]].map(|l| l.map(|b| b as usize)) {
        let hip = out.position[hips] + out.rotation[hips] * skeleton.offset(up);
        let (base_hip, base_knee, base_ankle) = (authored.position[up], authored.position[low], authored.position[foot]);
        let (a, b) = (skeleton.offset(low).length(), skeleton.offset(foot).length());
        let to_ankle = base_ankle - hip;
        let along = to_ankle.normalize_or(Vec3::NEG_Y);
        let reach = to_ankle.length().clamp((a - b).abs() + 0.01, a + b - 0.001);
        // The knee bends the way the compiled thigh's hinge faces (the leg's rest pole, -Z).
        let hinge = authored.rotation[up] * Vec3::NEG_Z;
        let bend = square(hinge, along).normalize_or(along.any_orthonormal_vector());
        let cos = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
        let sin = (1.0 - cos * cos).sqrt();
        let knee = hip + along * (a * cos) + bend * (a * sin);
        let ankle = hip + along * reach;
        let base_along = (base_ankle - base_hip).normalize_or(along);
        let pole_base = base_along.cross(square(hinge, base_along).normalize_or(base_along.any_orthonormal_vector()));
        let pole_new = along.cross(bend);
        out.rotation[up] = (carry(base_knee - base_hip, pole_base, knee - hip, pole_new, 1.0) * authored.rotation[up]).normalize();
        out.rotation[low] = (carry(base_ankle - base_knee, pole_base, ankle - knee, pole_new, 1.0) * authored.rotation[low]).normalize();
        out.position[up] = hip;
        out.position[low] = knee;
        out.position[foot] = ankle;
    }
    (out, turn)
}

/// Whether the legs still reach the feet from the moved hips.
fn legs_reach(authored: &Solved, run: &Step, skeleton: &Skeleton, w: f32) -> bool {
    let (moved, _) = rooted(authored, run, skeleton, w);
    [Bone::LFoot, Bone::RFoot].into_iter().all(|f| moved.position[f as usize].distance(authored.position[f as usize]) < 1e-3)
}

fn bone_of(index: usize) -> Bone {
    JOINTS_BONES.iter().copied().find(|b| *b as usize == index).unwrap_or(Bone::Hips)
}

const JOINTS_BONES: [Bone; 11] = [
    Bone::Spine, Bone::Chest, Bone::UpperChest, Bone::Neck, Bone::Head,
    Bone::LUpperArm, Bone::LLowerArm, Bone::LHand, Bone::RUpperArm, Bone::RLowerArm, Bone::RHand,
];

/// The shortest swing taking `axis` onto `to_axis`, then turned about it by `strength` of what
/// takes `pole` onto `to_pole`.
fn carry(axis: Vec3, pole: Vec3, to_axis: Vec3, to_pole: Vec3, strength: f32) -> Quat {
    let (axis, to_axis) = (axis.normalize_or(Vec3::X), to_axis.normalize_or(Vec3::X));
    let swing = Quat::from_rotation_arc(axis, to_axis);
    let (p, q) = (square(swing * pole, to_axis), square(to_pole, to_axis));
    if strength <= 0.0 || p.length() < 1e-5 || q.length() < 1e-5 {
        return swing;
    }
    let turn = p.cross(q).dot(to_axis).atan2(p.dot(q));
    (Quat::from_axis_angle(to_axis, turn * strength) * swing).normalize()
}

/// The part of `v` square to `along`.
fn square(v: Vec3, along: Vec3) -> Vec3 {
    let a = along.normalize_or(Vec3::X);
    v - a * v.dot(a)
}

/// Index in `JOINTS` of each joint's simulated parent; the spine's parent (the pelvis) is not
/// simulated and the arms hang from the carried collarbones, so theirs are worked out apart.
/// Whether joint `d` is `k` or hangs from it.
fn below(d: usize, k: usize) -> bool {
    // The arms hang from the upper chest through the collarbones.
    const UP: [usize; 11] = [usize::MAX, 0, 1, 2, 3, 2, 5, 6, 2, 8, 9];
    let mut at = d;
    loop {
        if at == k {
            return true;
        }
        if UP[at] == usize::MAX {
            return false;
        }
        at = UP[at];
    }
}

const PARENTS_SIM: [usize; 11] = [usize::MAX, 0, 1, 2, 3, usize::MAX, 5, 6, usize::MAX, 8, 9];

/// Local turns of joints whose parent is not simulated, from the simulation: the spine against
/// the compiled pelvis, an upper arm against its collarbone carried by the simulated chest.
fn run_local(authored: &Solved, run: &Step, k: usize) -> Quat {
    let b = JOINTS[k].bone;
    let parent = PARENTS[b] as usize;
    let parent_world = if b == Bone::Spine as usize {
        authored.rotation[parent]
    } else {
        // Collarbone carried by the simulated upper chest.
        let uc = Bone::UpperChest as usize;
        run.q[2] * (authored.rotation[uc].inverse() * authored.rotation[parent])
    };
    parent_world.inverse() * run.q[k]
}

/// Whether, with `w` of the simulation, every hand held to the weapon is still within reach.
fn reaches(authored: &Solved, run: &Step, setup: &Setup, i: usize, (w, wr): (f32, f32)) -> bool {
    if !legs_reach(authored, run, setup.skeleton, wr) {
        return false;
    }
    let (moved, turn) = rooted(authored, run, setup.skeleton, wr);
    let carried = Step { q: run.q.map(|q| (turn * q).normalize()), ..*run };
    let rot = blend_all(&moved, &carried, w);
    let pos = positions(setup.skeleton, &moved, &rot);
    [(Bone::RUpperArm, Bone::RLowerArm, Bone::RHand, 1.0), (Bone::LUpperArm, Bone::LLowerArm, Bone::LHand, left_held(setup, i, i as f32))]
        .into_iter()
        .filter(|(_, _, _, hold)| *hold > 0.5)
        .all(|(up, low, hand, _)| {
            let a = setup.skeleton.offset(low as usize).length();
            let b = setup.skeleton.offset(hand as usize).length();
            pos[up as usize].distance(authored.position[hand as usize]) < (a + b) * 0.995
        })
}

/// The world rotations of the trunk, neck, head and arms with `w` of the simulation laid
/// over the compiled frame, each joint kept softly within its stray.
fn blend_all(authored: &Solved, run: &Step, w: f32) -> [Quat; COUNT] {
    let mut fixed = run.q;
    for (k, &p) in PARENTS_SIM.iter().enumerate() {
        if p == usize::MAX {
            // Re-express so that `blended` finds the right local turn: give it a world rotation
            // whose turn from the authored parent equals the simulated local turn.
            let b = JOINTS[k].bone;
            let parent = PARENTS[b] as usize;
            fixed[k] = authored.rotation[parent] * run_local(authored, run, k);
        }
    }
    blended_with(authored, &fixed, &run.slack, w)
}

/// `blend_all` once each joint's simulated parent is known.
fn blended_with(authored: &Solved, run: &[Quat; JOINTS.len()], slack: &[f32; JOINTS.len()], w: f32) -> [Quat; COUNT] {
    let mut rot = authored.rotation;
    for b in 1..=Bone::RHand as usize {
        let parent = PARENTS[b] as usize;
        let compiled = authored.rotation[parent].inverse() * authored.rotation[b];
        let local = match JOINTS.iter().position(|j| j.bone == b) {
            Some(k) => {
                let simulated = match PARENTS_SIM[k] {
                    usize::MAX => authored.rotation[parent].inverse() * run[k],
                    p => run[p].inverse() * run[k],
                };
                let mixed = compiled.slerp(simulated, w);
                let off = mixed * compiled.inverse();
                let a = angle(off);
                let most = (JOINTS[k].stray * slack[k]).to_radians();
                if a > 1e-6 {
                    exp(rotvec(off) * (most * (a / most).tanh() / a)) * compiled
                } else {
                    mixed
                }
            }
            None => compiled,
        };
        rot[b] = rot[parent] * local;
    }
    rot
}

fn positions(skeleton: &Skeleton, authored: &Solved, rot: &[Quat; COUNT]) -> [Vec3; COUNT] {
    let mut pos = authored.position;
    for b in 1..=Bone::RHand as usize {
        let p = PARENTS[b] as usize;
        pos[b] = pos[p] + rot[p] * skeleton.offset(b);
    }
    pos
}

/// The frame with `w` of the simulation: trunk, neck and head from it, the arms solved again
/// from where the trunk carried the shoulders to where the hands are held.
fn compose(authored: &Solved, run: &Step, setup: &Setup, i: usize, (w, wr): (f32, f32)) -> Solved {
    let skeleton = setup.skeleton;
    let held = authored;
    let (moved, turn) = rooted(authored, run, skeleton, wr);
    let carried = Step { q: run.q.map(|q| (turn * q).normalize()), ..*run };
    let (authored, run) = (&moved, &carried);
    let sim = blend_all(authored, run, w);
    let pos = positions(skeleton, authored, &sim);
    let mut out = authored.clone();
    // Trunk, neck, head and collarbones as simulated.
    for b in 1..=Bone::Head as usize {
        out.rotation[b] = sim[b];
        out.position[b] = pos[b];
    }
    for b in CARRIED {
        out.rotation[b as usize] = sim[b as usize];
        out.position[b as usize] = pos[b as usize];
    }
    for (side, [up, low, hand]) in [[Bone::LUpperArm, Bone::LLowerArm, Bone::LHand], [Bone::RUpperArm, Bone::RLowerArm, Bone::RHand]]
        .map(|a| a.map(|b| b as usize))
        .into_iter()
        .enumerate()
    {
        let hold = if side == 1 { 1.0 } else { left_held(setup, i, i as f32) };
        let shoulder = pos[up];
        // The compiled arm: the bones' roll is kept from it, so the forearm still meets the hand
        // as the solver chose.
        let base_shoulder = authored.position[up];
        let (base_up, base_low) = (authored.rotation[up], authored.rotation[low]);
        let (base_elbow, base_wrist) = (authored.position[low], authored.position[hand]);
        // Where the simulated arm puts the elbow and wrist, and where the wrist must be.
        let (elbow_sim, wrist_sim) = (pos[low], pos[hand]);
        let wrist = wrist_sim.lerp(held.position[hand], hold);
        // A hand holding nothing hangs off its forearm as compiled: the wrist is too light for
        // the body's mass to say anything about it.
        let hand_seen = authored.rotation[low].inverse() * authored.rotation[hand];
        let (a, b) = (skeleton.offset(low).length(), skeleton.offset(hand).length());
        let to = wrist - shoulder;
        let distance = to.length();
        let reach = distance.clamp((a - b).abs() + 0.01, a + b - 0.001);
        let along = to.normalize_or(Vec3::NEG_Y);
        // The elbow swings about the line from shoulder to wrist as the simulation has it; on a
        // held arm only so far from the compiled elbow, softly.
        // The elbow bends the way the compiled upper arm's hinge faces (its rest pole, +Z): that
        // holds for a straight arm too, where the elbow's own place says nothing.
        let hinge = base_up * Vec3::Z;
        let compiled_bend = square(hinge, along).normalize_or(along.any_orthonormal_vector());
        let off_line = square(elbow_sim - shoulder, along);
        let simulated_bend = off_line.normalize_or(compiled_bend);
        let swing = compiled_bend.cross(simulated_bend).dot(along).atan2(compiled_bend.dot(simulated_bend));
        // Only where the simulated arm is bent enough for its elbow to say which way.
        let swing = swing * (off_line.length() / (0.1 * a)).clamp(0.0, 1.0);
        let most = (SWIVEL + (FREE_SWIVEL - SWIVEL) * (1.0 - hold)).max(1e-3);
        let swing = most * (swing / most).tanh();
        let bend = Quat::from_axis_angle(along, swing) * compiled_bend;
        let cos = ((a * a + reach * reach - b * b) / (2.0 * a * reach)).clamp(-1.0, 1.0);
        let sin = (1.0 - cos * cos).sqrt();
        let elbow = shoulder + along * (a * cos) + bend * (a * sin);
        let end = shoulder + along * reach;
        // Both bones turn about the hinge: its axis, square to the plane of the bend, is carried
        // from the compiled arm to the new one.
        let base_along = (base_wrist - base_shoulder).normalize_or(along);
        let pole_base = base_along.cross(square(hinge, base_along).normalize_or(base_along.any_orthonormal_vector()));
        let pole_new = along.cross(bend);
        let strength = 1.0;
        let upper = carry(base_elbow - base_shoulder, pole_base, elbow - shoulder, pole_new, strength) * base_up;
        let lower = carry(base_wrist - base_elbow, pole_base, end - elbow, pole_new, strength) * base_low;
        // A free hand keeps the turn the simulation gave it on its forearm; a held one is where
        // it was compiled.
        let hand_rot = (lower * hand_seen).slerp(held.rotation[hand], hold).normalize();
        out.rotation[up] = upper.normalize();
        out.rotation[low] = lower.normalize();
        out.rotation[hand] = hand_rot;
        out.position[up] = shoulder;
        out.position[low] = elbow;
        out.position[hand] = end;
        // Fingers hang off the hand.
        let turn = hand_rot * held.rotation[hand].inverse();
        for f in crate::skeleton::BODY..COUNT {
            let parent_hand = if f < crate::skeleton::BODY + 15 { Bone::LHand } else { Bone::RHand } as usize;
            if parent_hand == hand {
                out.rotation[f] = (turn * held.rotation[f]).normalize();
            }
        }
        for f in crate::skeleton::BODY..COUNT {
            let p = PARENTS[f] as usize;
            out.position[f] = out.position[p] + out.rotation[p] * skeleton.offset(f);
        }
        if side == 0 && out.free_hand.is_some() {
            out.free_hand = Some([end, end + hand_rot * crate::solve::palm(skeleton, 0)]);
        }
        if side == 1 {
            let forearm = end - elbow;
            out.wrist_bend = forearm.angle_between(hand_rot * Vec3::X).to_degrees();
            if setup.weapon.kind != Kind::Empty {
                let along = (held.tip - held.grip).normalize_or(Vec3::NEG_Z);
                out.grip_deg = forearm.angle_between(along).to_degrees();
            }
        }
    }
    out
}


#[cfg(test)]
mod tests {
    use crate::skeleton::{Bone, Skeleton};
    use std::path::PathBuf;

    fn motion(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/anime/attack/{name}.toml"))
    }

    fn compiled(name: &str, track: Option<f32>) -> crate::compile::Clip {
        let set: Vec<(String, f32)> = track.map(|t| ("track".to_string(), t)).into_iter().collect();
        crate::load(&motion(name), &Skeleton::default(), &set).unwrap().clip
    }

    /// The motion with every `track` setting taken out of its file.
    fn untracked(name: &str) -> crate::compile::Clip {
        let path = motion(name);
        let mut table: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        table.remove("track");
        if let Some(feel) = table.get_mut("feel").and_then(|f| f.as_table_mut()) {
            feel.remove("track");
        }
        crate::load_table(&path, table, &Skeleton::default(), &[]).unwrap().clip
    }

    fn exported(clip: &crate::compile::Clip) -> String {
        crate::compile::export(clip, &Skeleton::default()).to_string()
    }

    #[test]
    fn track_zero_is_the_motion_as_it_was() {
        for name in ["combo_1", "idle"] {
            assert_eq!(exported(&untracked(name)), exported(&compiled(name, Some(0.0))), "{name}");
        }
    }

    #[test]
    fn the_same_motion_tracks_the_same_way_every_time() {
        let (a, b) = (compiled("combo_1", Some(1.0)), compiled("combo_1", Some(1.0)));
        assert_eq!(exported(&a), exported(&b));
    }

    #[test]
    fn hits_hands_on_the_weapon_and_the_blade_stay_as_compiled() {
        let (plain, tracked) = (compiled("combo_1", Some(0.0)), compiled("combo_1", Some(1.0)));
        let mut moved = 0.0f32;
        for (i, (a, b)) in plain.frames.iter().zip(&tracked.frames).enumerate() {
            let hand = Bone::RHand as usize;
            assert!(a.position[hand].distance(b.position[hand]) < 1e-4, "frame {i}: the weapon hand moved");
            assert!(a.rotation[hand].angle_between(b.rotation[hand]) < 1e-3, "frame {i}: the weapon hand turned");
            assert!(a.tip.distance(b.tip) < 1e-4 && a.grip.distance(b.grip) < 1e-4, "frame {i}: the weapon moved");
            if plain.poses[i].two_handed > 0.99 {
                let left = Bone::LHand as usize;
                assert!(a.position[left].distance(b.position[left]) < 1e-3, "frame {i}: the second hand let go by {} m", a.position[left].distance(b.position[left]));
            }
            let chest = Bone::UpperChest as usize;
            moved = moved.max(a.rotation[chest].angle_between(b.rotation[chest]).to_degrees());
        }
        for &t in &plain.hits {
            let i = (t * crate::compile::FPS as f32).round() as usize;
            for (bone, (a, b)) in plain.frames[i].rotation.iter().zip(&tracked.frames[i].rotation).enumerate() {
                assert!(a.abs_diff_eq(*b, 1e-6) || a.abs_diff_eq(-*b, 1e-6), "hit frame {i}: bone {bone} differs");
            }
        }
        let cancel = plain.cancel_frame().unwrap();
        assert!(plain.frames[cancel].rotation.iter().zip(&tracked.frames[cancel].rotation).all(|(a, b)| a.abs_diff_eq(*b, 1e-6) || a.abs_diff_eq(-*b, 1e-6)));
        assert!(moved > 2.0, "the trunk never moved off the compiled pose: {moved} degrees");
    }

    #[test]
    fn the_knees_give_under_a_blow_and_the_feet_stay_planted() {
        let (plain, tracked) = (compiled("back_kick", Some(0.0)), compiled("back_kick", Some(1.0)));
        let hit = (plain.hits[0] * crate::compile::FPS as f32).round() as usize;
        let hips = Bone::Hips as usize;
        let mut sank = 0.0f32;
        for (i, (a, b)) in plain.frames.iter().zip(&tracked.frames).enumerate() {
            for foot in [Bone::LFoot, Bone::RFoot, Bone::LToe, Bone::RToe].map(|f| f as usize) {
                assert!(a.position[foot].distance(b.position[foot]) < 1e-3, "frame {i}: a foot moved");
            }
            let down = a.position[hips].y - b.position[hips].y;
            if i <= hit {
                assert!(down.abs() < 1e-6, "frame {i}: the pelvis moved before the blow");
            }
            sank = sank.max(down);
        }
        assert!(sank > 0.03, "the knees did not give: {sank} m");
    }

    #[test]
    fn a_rising_cut_keeps_its_pelvis_and_the_way_back_swings_little() {
        let (plain, tracked) = (compiled("launcher", Some(0.0)), compiled("launcher", Some(1.0)));
        let hips = Bone::Hips as usize;
        for (i, (a, b)) in plain.frames.iter().zip(&tracked.frames).enumerate() {
            assert!(a.position[hips].distance(b.position[hips]) < 1e-6, "frame {i}: the launcher's pelvis moved");
        }
        let (plain, tracked) = (compiled("combo_1", Some(0.0)), compiled("combo_1", Some(1.0)));
        let cancel = plain.cancel_frame().unwrap();
        let chest = Bone::UpperChest as usize;
        for i in cancel..plain.frames.len() {
            let (a, b) = (&plain.frames[i], &tracked.frames[i]);
            let off = (a.rotation[hips].inverse() * a.rotation[chest]).angle_between(b.rotation[hips].inverse() * b.rotation[chest]);
            assert!(off.to_degrees() < 12.0, "frame {i}: the chest swings {} degrees off its way back", off.to_degrees());
        }
    }
}
