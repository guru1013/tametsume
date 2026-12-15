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
    let (a, b, c) = (-y.to_degrees(), -x.to_degrees(), -z.to_degrees());
    // The same turn reads as (yaw + 180, 180 - pitch, roll + 180): past 90 degrees of pitch (a
    // foot swung back with its sole up) that one has the small roll. A field that writes no
    // roll (`foot_turn`) needs it, or it turns the foot over.
    if c.abs() > 90.0 {
        let wrap = |d: f32| (d + 540.0).rem_euclid(360.0) - 180.0;
        Vec3::new(wrap(a - 180.0), wrap(-180.0 - b), wrap(c - 180.0))
    } else {
        Vec3::new(a, b, c)
    }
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

/// The `waist_turn` that puts the neck where the clip has it: the solver bends the spine from
/// `waist_turn` low and `chest_turn` high (`solve::torso`), and a capture's spine splits its bend
/// its own way, which moves the shoulders and head by centimetres in a bow.
fn waist(f: &Solved, skeleton: &crate::skeleton::Skeleton, hips: Vec3, chest: Vec3) -> Vec3 {
    use crate::pose::turn;
    use Bone::*;
    let h = turn(hips);
    let neck = |w: Vec3| {
        let spine = (h * Quat::IDENTITY.slerp(turn(w), 0.34)).normalize();
        let mid = (h * Quat::IDENTITY.slerp(turn(w.lerp(chest, 0.5)), 0.67)).normalize();
        let top = (h * turn(chest)).normalize();
        let at_chest = f.position[Spine as usize] + spine * skeleton.offset(Chest as usize);
        let at_upper = at_chest + mid * skeleton.offset(UpperChest as usize);
        at_upper + top * skeleton.offset(Neck as usize)
    };
    let want = f.position[Neck as usize];
    let miss = |w: Vec3| neck(w).distance(want);
    let mut best = chest;
    for step in [8.0f32, 4.0, 2.0, 1.0, 0.5] {
        loop {
            let mut moved = false;
            for d in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
                let w = best + d * step;
                if miss(w) < miss(best) - 1e-5 {
                    best = w;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    }
    best
}

/// The weapon a frame holds, as `[weapon]` writes it: kind, grip to tip, grip to butt.
fn weapon(f: &Solved) -> Option<(&'static str, f32, f32)> {
    use crate::spec::Kind;
    let kind = match f.kind {
        Kind::Empty => return None,
        Kind::Sword => "sword",
        Kind::Dual => "dual",
        Kind::Hammer => "hammer",
        Kind::Staff => "staff",
        Kind::Pistol => "pistol",
    };
    Some((kind, f.grip.distance(f.tip), f.grip.distance(f.pommel)))
}

/// How a frame holds its weapon: where the blade points, its angle off the forearm (`grip`),
/// and whether the left hand is on the haft.
fn held_pose(f: &Solved) -> String {
    let blade = (f.tip - f.grip).normalize_or(Vec3::NEG_Z);
    let forearm = (f.position[Bone::RHand as usize] - f.position[Bone::RLowerArm as usize]).normalize_or(blade);
    let grip = forearm.angle_between(blade).to_degrees().clamp(30.0, 150.0);
    // The left hand holds when its wrist sits on the haft, between the butt and the tip.
    let (a, b) = (f.pommel, f.tip);
    let wrist = f.position[Bone::LHand as usize];
    let along = (wrist - a).dot(b - a) / (b - a).length_squared().max(1e-6);
    let on = a.lerp(b, along.clamp(0.0, 1.0)).distance(wrist) < 0.1;
    format!("two_handed = {on}\nblade = {}\ngrip = {grip:.0}\n", round(file(blade), 3))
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
    let _ = writeln!(s, "waist_turn = {}", round(waist(f, skeleton, turns[0], turns[1]).to_array(), 1));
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
        // The girdle as `solve::shrug` builds it: chest, then raise about the forward axis, then
        // forward about the vertical, both signed outward.
        let girdle = if side == "right" { RShoulder } else { LShoulder };
        let outward = if side == "right" { 1.0 } else { -1.0 };
        let (z, y, _) = (rot(UpperChest).inverse() * rot(girdle)).to_euler(EulerRot::ZYX);
        let _ = writeln!(s, "{side}_shrug = [{:.1}, {:.1}]", z.to_degrees() * outward, y.to_degrees() * outward);
        let _ = writeln!(s, "{side}_hand = {}", round(file(wrist - ground), 3));
        // The wrist of a hand that holds nothing, as `solve` builds it back: the forearm as the
        // hand sees it. Ignored while the hand holds a weapon.
        let along = if side == "right" { Vec3::X } else { Vec3::NEG_X };
        let from = rot(hand).inverse() * (rot(low) * along);
        let bend = from.y.atan2(from.x * along.x).to_degrees();
        let sideways = (-from.z).clamp(-1.0, 1.0).asin().to_degrees();
        let _ = writeln!(s, "{side}_wrist = [{bend:.0}, {sideways:.0}]");
        let _ = writeln!(s, "{side}_elbow = {}", round(file(elbow), 2));
    }
    for (s_i, (side, [up, low, foot])) in [("left", [LUpperLeg, LLowerLeg, LFoot]), ("right", [RUpperLeg, RLowerLeg, RFoot])].into_iter().enumerate() {
        // Yaw and pitch only: `foot_turn` has no roll, so a foot rolled onto its edge or
        // pivoting on its ball in the clip is written flat across.
        let mut turn = angles(rot(foot));
        // Off the floor the solver takes the pitch from the shin, as an ankle bends: a lifted
        // foot is written with its bend against the shin, not against the floor.
        let tiptoe = 0.12 * turn.y.max(0.0).to_radians().sin();
        let height = at(foot).y - skeleton.rest[foot as usize].y - tiptoe;
        // The solver blends the two as the foot rises from 4 to 14 cm, and so does this.
        let lifted = ((height - 0.04) / 0.1).clamp(0.0, 1.0);
        if lifted > 0.0 {
            turn.y += (angles(rot(low).inverse() * rot(foot)).y - turn.y) * lifted;
        }
        // A leg straight to the last millimetre reads to the solver as too short, and it rolls
        // the foot further onto its ball: the ankle is written just inside the leg's reach.
        let reach = skeleton.offset(low as usize).length() + skeleton.offset(foot as usize).length();
        let hip = at(up);
        let ankle = hip + (at(foot) - hip).clamp_length_max(reach * 0.997);
        let written = crate::solve::foot_for(skeleton, s_i, ankle, turn.x, turn.y);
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
fn extremes(frames: &[Solved], tolerance: f32, forced: &[usize]) -> Vec<usize> {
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
    keys.extend(forced.iter().copied().filter(|&i| i > 0 && i < n - 1));
    keys.sort_unstable();
    keys.dedup();
    let mut open: Vec<(usize, usize)> = keys.windows(2).map(|w| (w[0], w[1])).collect();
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

/// What a capture is turned into besides its keys: the blows found in it, each keyed where it
/// lands, the gathered pose before it held still, and the stretch of the clip kept.
#[derive(Clone, Debug, Default)]
pub struct Draft {
    /// The part that strikes (`right_hand`, `left_hand`, `right_foot`, `left_foot`): its fastest
    /// moments become hits. None writes the clip as it is.
    pub strike: Option<String>,
    /// How many blows to find, fastest first.
    pub blows: usize,
    /// Seconds the gathered pose before each blow is held, so the blow bursts out of stillness.
    pub hold: f32,
    /// Seconds of the clip to keep.
    pub range: Option<[f32; 2]>,
}

/// The bone whose path a strike is timed on.
fn striking(part: &str) -> Result<Bone, String> {
    Ok(match part {
        "right_hand" => Bone::RHand,
        "left_hand" => Bone::LHand,
        "right_foot" => Bone::RToe,
        "left_foot" => Bone::LToe,
        _ => return Err(format!("`{part}`: a strike is right_hand, left_hand, right_foot or left_foot")),
    })
}

/// A blow found in a clip: the frame it gathers on (the last still one before the burst) and
/// the frame it lands on (as far from the pelvis as the part gets just after its fastest).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blow {
    pub gather: usize,
    pub land: usize,
    pub speed: f32,
}

/// The `count` fastest blows of `part`, at least 0.35 s apart, each over 2 m/s, in time order.
pub fn blows(frames: &[Solved], part: Bone, count: usize) -> Vec<Blow> {
    let fps = crate::compile::FPS as f32;
    let n = frames.len();
    if n < 5 {
        return Vec::new();
    }
    let at = |i: usize| frames[i].position[part as usize];
    let speed: Vec<f32> = (0..n).map(|i| at((i + 1).min(n - 1)).distance(at(i.saturating_sub(1))) * fps / 2.0).collect();
    let mut peaks: Vec<usize> = (1..n - 1).filter(|&i| speed[i] >= speed[i - 1] && speed[i] > speed[i + 1] && speed[i] > 2.0).collect();
    peaks.sort_by(|&a, &b| speed[b].total_cmp(&speed[a]));
    let apart = (0.35 * fps) as usize;
    let mut chosen: Vec<usize> = Vec::new();
    for p in peaks {
        if chosen.len() < count && chosen.iter().all(|&c| c.abs_diff(p) >= apart) {
            chosen.push(p);
        }
    }
    chosen.sort_unstable();
    chosen
        .into_iter()
        .map(|p| {
            let reach = |i: usize| at(i).distance(frames[i].position[Bone::Hips as usize]);
            // At the full reach, but no later than where the part has lost half its speed: a
            // blow lands while it still drives (a kick's foot slows well before the leg is long).
            let last = (p..=(p + (0.12 * fps) as usize).min(n - 1)).find(|&i| speed[i] < 0.5 * speed[p]).unwrap_or((p + (0.12 * fps) as usize).min(n - 1));
            let land = (p..=last).max_by(|&a, &b| reach(a).total_cmp(&reach(b))).unwrap_or(p);
            let earliest = p.saturating_sub((0.4 * fps) as usize);
            let gather = (earliest..p).rev().find(|&i| speed[i] < 0.3 * speed[p]).unwrap_or(p.saturating_sub((0.15 * fps) as usize));
            Blow { gather: gather.max(1).min(land.saturating_sub(2)), land, speed: speed[p] }
        })
        .collect()
}

/// The motion file for `clip`, keyed as `spacing` says, always on the first and last frame,
/// shaped by `draft`. Nothing is added on compiling it (no leads, drift, breath or overshoot):
/// the keys carry the motion as it was; with blows found, `tsume` packs each burst.
pub fn write(clip: &Clip, spacing: Spacing, kind: &str, draft: &Draft) -> Result<String, String> {
    let fps = crate::compile::FPS as f32;
    let all = &clip.frames;
    let [from, to] = match draft.range {
        Some([a, b]) => [((a * fps).round() as usize).min(all.len().saturating_sub(1)), ((b * fps).round() as usize).min(all.len().saturating_sub(1))],
        None => [0, all.len().saturating_sub(1)],
    };
    let frames = &all[from..=to];
    let n = frames.len();
    let found = match &draft.strike {
        Some(part) => blows(frames, striking(part)?, draft.blows.max(1)),
        None => Vec::new(),
    };
    let forced: Vec<usize> = found.iter().flat_map(|b| [b.gather, b.land]).collect();
    let at: Vec<usize> = match spacing {
        Spacing::Every(every) => {
            let mut at: Vec<usize> = (0..n).step_by(every.max(1)).chain(forced.iter().copied()).collect();
            at.push(n - 1);
            at.sort_unstable();
            at.dedup();
            at
        }
        Spacing::Within(tolerance) => extremes(frames, tolerance, &forced),
    };
    let how = match spacing {
        Spacing::Every(e) => format!("a key every {e} frames"),
        Spacing::Within(t) => format!("a key wherever the body strays {:.0} cm from a straight path", t * 100.0),
    };
    let mut s = String::new();
    let _ = writeln!(s, "# Written by `tametsume keys` from {}: {how}, every pose spelled out.", clip.name);
    if found.is_empty() {
        let _ = writeln!(s, "# Mark the hit (`hit = true`) and edit the poses; the timing is the clip's own.");
    } else {
        let _ = writeln!(s, "# {} blow(s) found with the {}: each lands on its fastest reach (`hit`), after its", found.len(), draft.strike.as_deref().unwrap_or(""));
        let _ = writeln!(s, "# gathered pose held {:.2} s (`hold`). Push the gathered and hit poses further, then compile.", draft.hold);
    }
    let _ = writeln!(s, "name = \"{}\"", clip.name);
    let _ = writeln!(s, "kind = \"{kind}\"\n");
    // Pose positions are in the clip's own body: say how tall its pelvis stands, so a body of
    // another size is fitted as the tool fits any motion written for one.
    let _ = writeln!(s, "authored_hips = {:.4}", clip.skeleton.rest[Bone::Hips as usize].y);
    let held = weapon(&frames[0]);
    match held {
        Some((kind, length, handle)) => {
            let [tilt, lean, gap] = clip.mount;
            let reversed = if frames[0].reversed { "\nreversed = true" } else { "" };
            let _ = writeln!(s, "\n[weapon]\nkind = \"{kind}\"\nlength = {length:.3}\nhandle = {handle:.3}\ntilt = {tilt}\nlean = {lean}\ngap = {gap}{reversed}\n");
        }
        None => {
            let _ = writeln!(s, "\n[weapon]\nkind = \"empty\"\n");
        }
    }
    let tsume = if found.is_empty() { "" } else { "tsume = 1\n" };
    let _ = writeln!(s, "[feel]\nleads = false\ndrift = 0\nbreath = 0\nfollow_decay = 0\nstep_lift = 0\n{tsume}");
    let mut prev = None;
    for (k, &i) in at.iter().enumerate() {
        let (text, turns) = pose(&frames[i], &clip.skeleton, prev.as_ref());
        prev = Some(turns);
        let grip = if held.is_some() { held_pose(&frames[i]) } else { "two_handed = false\n".to_string() };
        let _ = writeln!(s, "[poses.k{k:03}]\n{grip}{text}");
    }
    let mut shift = 0.0;
    for (k, &i) in at.iter().enumerate() {
        // The blow arrives at full speed: eased in, as an impact is.
        let ease = if found.iter().any(|b| b.land == i) { "in" } else { "linear" };
        let _ = writeln!(s, "[[keys]]\nt = {:.4}\npose = \"k{k:03}\"\nease = \"{ease}\"", i as f32 / fps + shift);
        if let Some(b) = found.iter().find(|b| b.gather == i) {
            if draft.hold > 0.0 {
                let _ = writeln!(s, "hold = {:.3}  # gathered: the blow bursts from here ({:.1} m/s)", draft.hold, b.speed);
                shift += draft.hold;
            }
        }
        if found.iter().any(|b| b.land == i) {
            let _ = writeln!(s, "hit = true\nstrike = \"{}\"\nstop = 0.13", draft.strike.as_deref().unwrap_or("right_hand"));
        }
        let _ = writeln!(s);
    }
    Ok(s)
}

