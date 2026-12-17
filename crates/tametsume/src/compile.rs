//! Motion file to baked frames.

use crate::pose::Pose;
use crate::skeleton::{Bone, NAMES, Skeleton};
use crate::solve::{Solved, solve};
use crate::spec::MotionSpec;
use crate::timeline::{Key, keys, sample};
use glam::Vec3;

pub const FPS: u32 = 60;

pub struct Clip {
    pub name: String,
    /// Name of the combo attack this one starts from.
    pub after: Option<String>,
    pub cancel: Option<f32>,
    /// Hit-stop per entry of `hits`, in seconds.
    pub stops: Vec<f32>,
    /// What lands each of `hits`.
    pub strikes: Vec<crate::spec::Strike>,
    pub stepped: bool,
    /// Ankle height of a foot standing on the floor.
    pub ankle: f32,
    /// The body the clip was solved for.
    pub skeleton: Skeleton,
    pub poses: Vec<Pose>,
    pub frames: Vec<Solved>,
    /// The frames as drawn, when anime stretch (`[feel] stretch`) draws an arm or the blade
    /// longer than it is; empty otherwise. Checks judge `frames`; pictures and the files the
    /// game reads show these.
    pub drawn: Vec<Solved>,
    pub hits: Vec<f32>,
    /// Times the hands let go of something thrown.
    pub releases: Vec<f32>,
    /// The last frame is the first again.
    pub looping: bool,
    /// Expected to wind up before its hits; `false` for parries.
    pub windup: bool,
    pub key_times: Vec<f32>,
    /// The pose each of `key_times` names.
    pub key_poses: Vec<String>,
    /// Ponytail points per frame, for the preview's secondary motion.
    pub tail: Vec<[Vec3; TAIL]>,
    /// Expression weights per frame.
    pub face: crate::face::Track,
    /// What `[physics]` asked of the body, if the motion has it.
    pub load: Option<crate::physics::Load>,
    /// Where a pistol's shot goes, `[right, up, forward]`.
    pub fires: Option<glam::Vec3>,
    /// A weapon that floats by the right hand (`[weapon] floats`).
    pub floats: Option<crate::spec::Floats>,
    /// What the weapon weighs, kg (the fist and forearm for a bare hand).
    pub weapon_mass: f32,
    /// How the weapon is mounted in the hand: `[tilt, lean, gap]` as `[weapon]` writes them.
    pub mount: [f32; 3],
    /// Anime spacing (`[feel] tsume`): fast crossings are smears to draw, not snaps.
    pub tsume: f32,
    /// `[float]`: weightless the whole motion, so ground-driven measures do not apply.
    pub floating: bool,
    /// Seconds between which a key with `tuck_ok` lets the weapon lie against the body.
    pub tuck_ok: Vec<[f32; 2]>,
    /// The plane asked for each of `hits`, if any.
    pub planes: Vec<Option<crate::spec::Plane>>,
    /// Per hit met and thrown back: its index in `hits` and the times of its compress, rebound
    /// and recover keys, where written (`Key::brace`).
    pub braces: Vec<(usize, [Option<f32>; 3])>,
    /// Where each of `hits` is meant to land (`at`), in model space, if written.
    pub targets: Vec<Option<Vec3>>,
    /// What landing each of `hits` on its `at` changed in its key, where it changed anything.
    pub aims: Vec<Option<Aim>>,
    /// The harness this motion is judged by: its `kind`, laid over with its `[checks]`.
    pub profile: crate::profile::Profile,
    /// The motion's own `[checks]`, kept so a clip can be judged again under another kind.
    pub checks: toml::Table,
}

pub const TAIL: usize = 7;

/// What the tool changed in a hit's key to land the blow on its `at`.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    /// How far the blade was turned, degrees.
    pub turned_deg: f32,
    /// How far the striking hand or foot was moved, `[right, up, forward]` metres of the body.
    pub moved: Vec3,
    /// Which hand or foot.
    pub part: crate::spec::Strike,
    /// The blade as it is now held in the key, `[right, up, forward]` of the body.
    pub blade: Vec3,
}

impl Clip {
    /// The frames as the game draws them: stretched where anime stretch is on.
    pub fn shown(&self) -> &[Solved] {
        if self.drawn.is_empty() { &self.frames } else { &self.drawn }
    }

    /// What lands hit number `i`.
    pub fn strike(&self, i: usize) -> crate::spec::Strike {
        self.strikes.get(i).copied().unwrap_or_default()
    }

    /// The frame at which the next attack takes over.
    pub fn cancel_frame(&self) -> Option<usize> {
        self.cancel.map(|t| ((t * FPS as f32).round() as usize).min(self.frames.len() - 1))
    }
}

thread_local! {
    /// The nudges that last landed a motion's aimed blows, by its name: a build compiles the
    /// same motion again and again with small changes (the arc settling, the repair tries), and
    /// starting from where the last one landed takes a round or two instead of ten.
    static LANDED: std::cell::RefCell<Option<(String, Vec<Nudge>)>> = const { std::cell::RefCell::new(None) };
}

pub(crate) fn forget_landed() {
    LANDED.with(|l| *l.borrow_mut() = None);
}

pub fn compile(spec: &MotionSpec, skeleton: &Skeleton, previous: Option<&Clip>) -> Result<Clip, String> {
    if !spec.keys.iter().any(|k| k.at.is_some()) {
        return compile_nudged(spec, skeleton, previous, &vec![Nudge::default(); spec.keys.len()]);
    }
    let warm = LANDED.with(|l| l.borrow().as_ref().filter(|(name, n)| *name == spec.name && n.len() == spec.keys.len()).map(|(_, n)| n.clone()));
    let mut nudge = warm.unwrap_or_else(|| vec![Nudge::default(); spec.keys.len()]);
    let written = compile_nudged(spec, skeleton, previous, &nudge)?;
    if spec.keys.iter().any(|k| k.at.is_some() && !k.hit) {
        return Err("`at` says where a blow lands: write it on a `hit` key".into());
    }
    if spec.keys.iter().any(|k| k.at.is_some() && landing_spot(spec, k).is_none()) {
        return Err("`at` is a point `[right, up, forward]`, or \"target\" with the motion's `target` written".into());
    }
    let aimed_keys: Vec<usize> = (0..spec.keys.len()).filter(|&i| spec.keys[i].hit).collect();
    // Bring each aimed blow onto its spot and compile again, until every one lands within a
    // centimetre. A blade is turned toward the spot and the hand moved only along it by what
    // the length leaves; a hand or foot is moved by what it misses by. Both are turned back by
    // the key's own spin, flip and tumble, since the pose is written before them.
    use crate::spec::Strike;
    let plain = keys(spec)?;
    let mut latest: Option<Clip> = Some(written);
    // The closest the rounds came: the aim can swing back and forth where an elbow finds
    // another solution, so the best clip measured is kept, with the nudges that made it.
    let mut best: Option<(f32, Clip, Vec<Nudge>)> = None;
    let mut since_best = 0;
    for round in 0..10 {
        // Smaller steps each round: where the arm answers more than it is asked (a wrist that
        // turns the blade as the hand comes in), full steps swing back and forth past the spot.
        let step = 1.0 / (1.0 + 0.5 * round as f32);
        let Some(clip) = latest.take() else { break };
        let mut worst: f32 = 0.0;
        let before = nudge.clone();
        for (n, &i) in aimed_keys.iter().enumerate() {
            let (Some(target), Some(&t)) = (clip.targets.get(n).copied().flatten(), clip.hits.get(n)) else { continue };
            let f = ((t * FPS as f32).round() as usize).min(clip.frames.len() - 1);
            let s = &clip.frames[f];
            let strike = spec.keys[i].strike;
            let miss = target - landing(s, strike);
            worst = worst.max(miss.length());
            let p = crate::pose::resolve(spec, &spec.keys[i].pose)?;
            let turned = crate::pose::turn(Vec3::new(p.spin, 0.0, 0.0)) * crate::pose::turn(Vec3::new(0.0, p.flip, p.tumble));
            let limb = match strike {
                Strike::Weapon | Strike::RightHand => 0,
                Strike::LeftHand => 1,
                Strike::LeftFoot => 2,
                Strike::RightFoot => 3,
            };
            // Past the limb's reach the solver stops short; ask only for where the limb gets.
            let short = if s.overreach[limb] > 0.005 { Vec3::new(s.miss[limb].x, s.miss[limb].y, -s.miss[limb].z) } else { Vec3::ZERO };
            let bladed = strike == Strike::Weapon && s.kind != crate::spec::Kind::Empty;
            let (by, turn) = if bladed {
                let (now, want) = (s.tip - s.grip, target - s.grip);
                // Half the turn: the other half of the miss across the blade goes to the hand
                // below, so where the blade turns freely the two add up to the whole.
                let turn = glam::Quat::IDENTITY.slerp(glam::Quat::from_rotation_arc(now.normalize_or_zero(), want.normalize_or_zero()), 0.5);
                // Where a wrist or the second hand stops the blade turning, the hand carries
                // the point the rest of the way.
                let along = want.normalize_or_zero();
                let across = miss - along * miss.dot(along);
                // Where the wrist will not turn the blade any further, those two settle short
                // of the spot: the hand drawn back along the line as it rises. Round by round
                // the hand takes more of the plain miss, as a hand does that carries the point.
                let carry = (round as f32 / 4.0).min(1.0) * 0.6;
                ((along * (want.length() - now.length()) + across * 0.5).lerp(miss, carry), turn)
            } else {
                (miss, glam::Quat::IDENTITY)
            };
            let k = &mut nudge[i];
            k.part = strike;
            k.by = (k.by + turned.inverse() * (by + short) * step).clamp_length_max(0.5);
            k.turn = (turned.inverse() * glam::Quat::IDENTITY.slerp(turn, step) * turned * k.turn).normalize();
            // The keys after it that keep the striking hand or foot where the hit put it (a
            // `hold`, a pose that extends from the hit's) stay where the blow landed.
            let part = |k: &Key| match strike {
                Strike::Weapon | Strike::RightHand => k.pose.right_hand,
                Strike::LeftHand => k.pose.left_hand,
                Strike::LeftFoot => k.pose.feet[0],
                Strike::RightFoot => k.pose.feet[1],
            };
            for j in i + 1..spec.keys.len() {
                if spec.keys[j].hit || part(&plain[j]).distance(part(&plain[i])) > 1e-4 {
                    break;
                }
                nudge[j] = nudge[i];
            }
        }
        let done = worst < 0.01;
        if best.as_ref().is_none_or(|b| worst < b.0 - 0.002) {
            best = Some((worst, clip, before));
            since_best = 0;
        } else {
            since_best += 1;
        }
        // Landed, or three rounds without coming closer: the arm is swinging between solutions.
        if done || since_best >= 3 {
            break;
        }
        if round < 9 {
            latest = Some(compile_nudged(spec, skeleton, previous, &nudge)?);
        }
    }
    // A spot the body cannot reach from this pose is not chased: the limb would only be
    // dragged out of shape. The pose stays as written and `missed_target` says how far short.
    // Only a landing is remembered: a copy that misses leaves the last good start in place.
    if let Some(b) = best.as_ref().filter(|b| b.0 < 0.03) {
        LANDED.with(|l| *l.borrow_mut() = Some((spec.name.clone(), b.2.clone())));
    }
    Ok(match best {
        Some((worst, mut clip, nudge)) if worst < 0.03 => {
            clip.aims = aimed_keys
                .iter()
                .map(|&i| {
                    let n = nudge[i];
                    let turned_deg = n.turn.angle_between(glam::Quat::IDENTITY).to_degrees();
                    let blade = n.turn * plain[i].pose.blade;
                    (spec.keys[i].at.is_some() && (turned_deg > 0.5 || n.by.length() > 0.005))
                        .then_some(Aim {
                            turned_deg,
                            moved: Vec3::new(n.by.x, n.by.y, -n.by.z),
                            part: n.part,
                            blade: Vec3::new(blade.x, blade.y, -blade.z),
                        })
                })
                .collect();
            clip
        }
        // Not reached: the motion as written (the first round's clip, or built again).
        Some((_, clip, nudge)) if nudge.iter().all(|n| n.by == Vec3::ZERO && n.turn == glam::Quat::IDENTITY) => clip,
        _ => compile_nudged(spec, skeleton, previous, &vec![Nudge::default(); spec.keys.len()])?,
    })
}

/// How an aimed key's striking hand or foot is moved, and its blade turned, to land on `at`.
#[derive(Clone, Copy)]
struct Nudge {
    part: crate::spec::Strike,
    by: Vec3,
    turn: glam::Quat,
}

impl Default for Nudge {
    fn default() -> Self {
        Nudge { part: crate::spec::Strike::Weapon, by: Vec3::ZERO, turn: glam::Quat::IDENTITY }
    }
}

/// The camera shake of a blow of strength 1 (`accents[].shake.amplitude_m`), metres.
const SHAKE_M: f32 = 0.1;

/// Where a hit key's `at` is, `[right, up, forward]`: written, or the motion's `target`.
fn landing_spot(spec: &MotionSpec, k: &crate::spec::KeySpec) -> Option<crate::spec::V3> {
    match k.at.as_ref()? {
        crate::spec::Toward::Vector(v) => Some(*v),
        t if t.is_target() => spec.target,
        _ => None,
    }
}

/// Where `at` is in model space, fitted to the body as the keys are.
fn aimed(at: crate::spec::V3, skeleton: &Skeleton, authored_hips: Option<f32>) -> Vec3 {
    let hips = Bone::Hips as usize;
    let scale = skeleton.rest[hips].y / authored_hips.unwrap_or(Skeleton::default().rest[hips].y);
    crate::pose::model(at) * scale
}

/// What lands the blow, where it is: the weapon's tip, or the wrist or toes named.
pub(crate) fn landing(s: &Solved, strike: crate::spec::Strike) -> Vec3 {
    use crate::spec::Strike;
    match strike {
        Strike::Weapon if s.kind != crate::spec::Kind::Empty => s.tip,
        Strike::Weapon | Strike::RightHand => s.position[Bone::RHand as usize],
        Strike::LeftHand => s.position[Bone::LHand as usize],
        Strike::LeftFoot => s.position[Bone::LToe as usize],
        Strike::RightFoot => s.position[Bone::RToe as usize],
    }
}

fn compile_nudged(spec: &MotionSpec, skeleton: &Skeleton, previous: Option<&Clip>, nudge: &[Nudge]) -> Result<Clip, String> {
    let mut keys = keys(spec)?;
    fit(&mut keys, skeleton, spec.authored_hips);
    for (key, n) in keys.iter_mut().zip(nudge) {
        use crate::spec::Strike;
        let d = n.by;
        if n.part == Strike::Weapon {
            key.pose.blade = n.turn * key.pose.blade;
        }
        match n.part {
            Strike::Weapon | Strike::RightHand => key.pose.right_hand += d,
            Strike::LeftHand => key.pose.left_hand += d,
            Strike::LeftFoot => key.pose.feet[0] += d,
            Strike::RightFoot => key.pose.feet[1] += d,
        }
    }
    if let Some(p) = previous {
        let frame = p.cancel_frame().ok_or(format!("`{}` has no `cancel` time to follow", p.name))?;
        keys[0].pose = p.poses[frame];
    }
    let edge = glam::Vec3::from(spec.weapon.edge);
    if edge.length() < 1e-3 || edge.normalize().z.abs() > 0.95 {
        return Err(format!("`edge` = {:?} must point across the weapon, not along it", spec.weapon.edge));
    }
    if spec.weapon.fires.is_some_and(|f| glam::Vec3::from(f).length() < 1e-3) {
        return Err("`fires` must be a direction, not zero".to_string());
    }
    if spec.weapon.reversed && matches!(spec.weapon.kind, crate::spec::Kind::Pistol | crate::spec::Kind::Empty) {
        return Err("`reversed` is a grip on a blade or haft; a pistol or an empty hand has no end to reverse".to_string());
    }

    if !(0.0..=1.0).contains(&spec.feel.arc) {
        return Err(format!("`arc` = {} is outside 0..1", spec.feel.arc));
    }
    if !(0.0..=1.5).contains(&spec.feel.cartoon) {
        return Err(format!("`cartoon` = {} is outside 0..1.5", spec.feel.cartoon));
    }
    if !(0.0..=0.3).contains(&spec.feel.squash) {
        return Err(format!("`squash` = {} is outside 0..0.3", spec.feel.squash));
    }
    if !(0.0..=0.6).contains(&spec.feel.stretch) {
        return Err(format!("`stretch` = {} is outside 0..0.6", spec.feel.stretch));
    }
    if !(0.0..=1.0).contains(&spec.feel.track) {
        return Err(format!("`track` = {} is outside 0..1", spec.feel.track));
    }
    if !(0.0..=1.0).contains(&spec.feel.weight) {
        return Err(format!("`weight` = {} is outside 0..1", spec.feel.weight));
    }
    // A hit lands on a frame: between two, the frame shown would be short of the blow.
    let first = keys[0].t;
    for key in keys.iter_mut().filter(|k| k.hit) {
        key.t = first + ((key.t - first) * FPS as f32 - 0.01).ceil() / FPS as f32;
    }
    crate::anime::drift(&mut keys, &spec.keys, spec.feel.drift);
    crate::anime::punch(&mut keys, &spec.keys, spec.feel.punch);
    crate::anime::arc(&mut keys, spec.feel.arc * spec.feel.arc_keys.clamp(0.0, 1.0));
    let start = keys[0].t;
    let mut end = keys[keys.len() - 1].t;
    let steps = ((end - start) * FPS as f32).round() as usize;
    let count = steps + 1;
    // A loop is computed over three turns and the middle one kept, so that leads, drags,
    // springs and the choice of arm solution all carry across the seam.
    let mut cycle = None;
    if spec.looping {
        let (first, last) = (&spec.keys[0].pose, &spec.keys[spec.keys.len() - 1].pose);
        if first != last {
            return Err(format!("a loop must end on the pose it starts on: `{first}` then `{last}`"));
        }
        if spec.after.is_some() || spec.cancel.is_some() {
            return Err("a loop has no `after` or `cancel`".into());
        }
        let period = steps as f32 / FPS as f32;
        end = start + period;
        keys.last_mut().unwrap().t = end;
        let mut turns = Vec::with_capacity(keys.len() * 3);
        for turn in [-1.0, 0.0, 1.0] {
            // The seam key belongs to the turn that starts on it.
            let kept = if turn < 1.0 { keys.len() - 1 } else { keys.len() };
            turns.extend(keys[..kept].iter().map(|k| Key { t: k.t + turn * period, pose: k.pose, ..*k }));
        }
        keys = turns;
        cycle = Some(period);
    }
    let (from, total, lead) = match cycle {
        Some(period) => (start - period, steps * 3 + 1, steps),
        None => (start, count, 0),
    };
    let mut poses = crate::weight::apply(
        |t| sample(&keys, spec, t, cycle),
        from,
        total,
        FPS,
        spec.feel.weight,
    );
    {
        let reference = Skeleton::default();
        let (hips, ankle) = (Bone::Hips as usize, Bone::LFoot as usize);
        let scale = skeleton.rest[hips].y / spec.authored_hips.unwrap_or(reference.rest[hips].y);
        let ankles = (reference.rest[ankle].y, skeleton.rest[ankle].y);
        crate::contact::pin(&mut poses, &spec.contacts, from, FPS as f32, scale, ankles, skeleton.rest[hips].y);
    }
    let load = spec.physics.map(|physics| {
        let struck: Vec<usize> =
            keys.iter().filter(|k| k.hit && k.t >= from).map(|k| ((k.t - from) * FPS as f32).round() as usize).collect();
        crate::physics::apply(&mut poses, &physics, skeleton.volumes.as_ref(), &spec.weapon, &struck, FPS)
    });
    let slack = crate::anime::slack_share(&poses, &keys, from, spec.feel.slack, spec.cancel);
    crate::anime::step(&mut poses, &keys, spec.feel.step_fps);
    // A combo's arms carry on from the frame it cancelled out of.
    let arms = previous.and_then(|p| Some(p.frames[p.cancel_frame()?].arms));
    let within = |t: f32| t >= start - 1e-3 && t <= end + 1e-3;
    let hits: Vec<f32> = keys.iter().filter(|k| k.hit && within(k.t)).map(|k| k.t - start).collect();
    let hit_frames: Vec<usize> =
        keys.iter().filter(|k| k.hit && k.t >= from).map(|k| ((k.t - from) * FPS as f32).round() as usize).collect();
    let pinned = spec.cancel.map(|c| (c * FPS as f32).round() as usize);
    let mut frames: Vec<Solved> = solve(skeleton, &poses, &spec.weapon, arms, &hit_frames, pinned);
    if spec.feel.cartoon > 0.0 && spec.feel.step_fps <= 0.0 {
        // Pushed as far as the body follows: where a pushed frame reaches further than an arm or
        // leg goes, holds the blade off, or turns a joint past its range where the plain frame
        // did not, the push is halved around it and the frames solved again.
        let ranges = crate::profile::resolve(spec.kind.as_deref().unwrap_or("default"), std::slice::from_ref(&spec.checks))?.joints;
        let cancel = spec.cancel.map(|c| ((c - from) * FPS as f32).round() as usize);
        let plain = poses.clone();
        let mut scale = vec![1.0f32; poses.len()];
        // How deep the handle's end lies in the trunk, as `handle_in_body` measures it.
        let trunk = skeleton.volumes.map_or(0.115, |v| v.trunk);
        let butt = |f: &Solved| -> f32 {
            if f.grip.distance(f.pommel) <= 0.08 {
                return 0.0;
            }
            let (hips, chest) = (f.position[Bone::Hips as usize], f.position[Bone::UpperChest as usize]);
            trunk + 0.012 - crate::check::segment_distance(f.pommel, f.grip.lerp(f.pommel, 0.6), hips, chest)
        };
        let worse = |a: &Solved, b: &Solved| -> bool {
            let before = crate::limits::out_of_range(&b.rotation, &ranges);
            (butt(a) > 0.02 && butt(a) > butt(b) + 0.01)
                || (0..4).any(|l| a.overreach[l] > b.overreach[l] + 0.02)
                || a.blade_off > b.blade_off + 8.0
                || crate::limits::out_of_range(&a.rotation, &ranges).into_iter().any(|(j, over)| !before.iter().any(|(k, was)| *k == j && over <= was + 2.0))
        };
        for _ in 0..5 {
            let mut pushed = plain.clone();
            crate::anime::cartoon(&mut pushed, spec.feel.cartoon, &scale, &hit_frames, cancel, cycle.is_some());
            let tried = solve(skeleton, &pushed, &spec.weapon, arms, &hit_frames, pinned);
            let mut bad: Vec<usize> = (0..tried.len()).filter(|&i| worse(&tried[i], &frames[i])).collect();
            // A limb that flips for a frame or jumps where the plain frames did not.
            let jumps = |f: &[Solved]| {
                let mut v = crate::limits::pops(f.iter().map(|f| &f.rotation[..]));
                v.extend(crate::limits::snaps(f.iter().map(|f| &f.rotation[..])));
                v
            };
            let had = jumps(&frames);
            bad.extend(jumps(&tried).into_iter().filter(|v| !had.iter().any(|h| h.joint == v.joint && h.frame.abs_diff(v.frame) <= 2)).map(|v| v.frame));
            let done = bad.is_empty() || scale.iter().all(|&x| x < 0.05);
            if bad.is_empty() {
                poses = pushed;
                frames = tried;
                break;
            }
            let mut lowered = vec![false; scale.len()];
            for &i in &bad {
                for j in i.saturating_sub(3)..(i + 4).min(scale.len()) {
                    if !lowered[j] {
                        scale[j] *= 0.5;
                        lowered[j] = true;
                    }
                }
            }
            if done {
                break;
            }
        }
    }
    crate::solve::hands_on_floor(&mut frames, &poses, &spec.weapon);
    crate::solve::feet_on_floor(&mut frames, &poses);
    let profile = crate::profile::resolve(spec.kind.as_deref().unwrap_or("default"), std::slice::from_ref(&spec.checks))?;
    if spec.feel.track > 0.0 {
        let strikes: Vec<_> = spec.keys.iter().filter(|k| k.hit).map(|k| k.strike).collect();
        let hits: Vec<_> = hit_frames.iter().enumerate().map(|(j, &f)| (f, strikes.get(j % strikes.len().max(1)).copied().unwrap_or_default())).collect();
        let cancel = spec.cancel.map(|c| (c * FPS as f32).round() as usize);
        let mut fixed: Vec<usize> = cancel.into_iter().collect();
        if cycle.is_none() {
            fixed.push(frames.len() - 1);
        }
        let left_on_floor: Vec<f32> = frames.iter().map(|f| crate::track::on_floor(f.position[crate::skeleton::Bone::LHand as usize].y)).collect();
        let setup = crate::track::Setup {
            skeleton, poses: &poses, weapon: &spec.weapon, hits: &hits, fixed: &fixed, amount: spec.feel.track, gains: spec.track,
            root: spec.track.root.unwrap_or(profile.track_root), cancel, left_on_floor: &left_on_floor,
        };
        crate::track::apply(&mut frames, &setup);
    }
    crate::anime::slack(&mut frames, &slack);
    let mut drawn = Vec::new();
    if spec.feel.stretch > 0.0 || spec.feel.squash > 0.0 || spec.feel.arc > 0.0 {
        // Drawn as far as no joint leaves its range, jumps, pops or lifts its elbow where the
        // solved frames did not: the arc is halved, quartered and dropped first, then the squash.
        let cancel = spec.cancel.map(|c| (c * FPS as f32).round() as usize);
        let stops: Vec<f32> = spec.keys.iter().filter(|k| k.hit).map(|k| k.stop).collect();
        let weighted: Vec<(usize, f32)> = hit_frames.iter().enumerate().map(|(j, &f)| (f, stops.get(j).copied().unwrap_or(0.13))).collect();
        let events = crate::anime::squash_events(&frames, &weighted);
        let draw = |arc: f32, squash: f32| {
            let mut d = frames.clone();
            crate::anime::drawn_arc(&mut d, spec.feel.arc * arc, cancel, &profile.joints, skeleton);
            crate::anime::stretch(&mut d, spec.feel.stretch, &hit_frames);
            crate::anime::squash(&mut d, spec.feel.squash * squash, &events, &profile.joints);
            d
        };
        let base = drawn_faults(&frames, &profile.joints, skeleton);
        // The most of the two together first, the arc before the squash on a tie.
        let mut tries: Vec<(f32, f32)> = [1.0, 0.5, 0.25, 0.0].into_iter().flat_map(|a| [1.0, 0.5, 0.0].map(|q| (a, q))).collect();
        tries.sort_by(|x, y| (y.0 + y.1).total_cmp(&(x.0 + x.1)).then(y.0.total_cmp(&x.0)));
        drawn = tries.iter().map(|&(a, q)| draw(a, q)).find(|d| drawn_faults(d, &profile.joints, skeleton).is_subset(&base)).unwrap_or_else(|| draw(0.0, 0.0));
    }
    if cycle.is_some() {
        frames = frames.drain(lead..lead + count).collect();
        if !drawn.is_empty() {
            drawn = drawn.drain(lead..lead + count).collect();
        }
        poses = poses[lead..lead + count].to_vec();
        keys.retain(|k| within(k.t));
    }
    let tail = {
        let strikes: Vec<crate::spec::Strike> = spec.keys.iter().filter(|k| k.hit).map(|k| k.strike).collect();
        thrown_tail(&frames, &hit_frames, &strikes)
    };
    let taken_over = previous.and_then(|p| Some(crate::face::at(&p.face, p.cancel_frame()?))).unwrap_or_default();
    let face = crate::face::track(&spec.face, start, frames.len(), taken_over, spec.looping)?;
    if let Some(c) = spec.cancel {
        if c <= hits.last().copied().unwrap_or(0.0) || c > end - start {
            return Err(format!("`cancel` = {c} must be after the last hit and within the motion"));
        }
    }
    Ok(Clip {
        mount: [spec.weapon.tilt, spec.weapon.lean, spec.weapon.gap],
        name: spec.name.clone(),
        after: previous.map(|p| p.name.clone()),
        cancel: spec.cancel,
        stops: spec.keys.iter().filter(|k| k.hit).map(|k| k.stop).collect(),
        strikes: spec.keys.iter().filter(|k| k.hit).map(|k| k.strike).collect(),
        stepped: spec.feel.step_fps > 0.0,
        ankle: skeleton.rest[Bone::LFoot as usize].y,
        skeleton: skeleton.clone(),
        poses,
        tail,
        frames,
        drawn,
        hits,
        releases: spec
            .keys
            .iter()
            .filter(|k| k.release)
            .map(|k| (((k.t - spec.keys[0].t) * FPS as f32).round() / FPS as f32).clamp(0.0, end - start))
            .collect(),
        looping: spec.looping,
        windup: spec.windup,
        key_times: keys.iter().map(|k| k.t - start).collect(),
        key_poses: spec.keys.iter().map(|k| k.pose.clone()).collect(),
        face,
        load,
        fires: spec.weapon.fires.map(|f| glam::Vec3::from(f).normalize()),
        floats: spec.weapon.floats,
        weapon_mass: match spec.weapon.kind {
            crate::spec::Kind::Empty => 1.5,
            _ => crate::physics::weapon_mass(&spec.weapon),
        },
        tsume: spec.feel.tsume,
        floating: spec.float.is_some(),
        tuck_ok: spec
            .keys
            .iter()
            .enumerate()
            .filter(|(_, k)| k.tuck_ok)
            .map(|(i, _)| {
                // From the key before to the key after: the way into the pose and out of it.
                let t = |j: usize| (spec.keys[j].t - spec.keys[0].t).clamp(0.0, end - start);
                [t(i.saturating_sub(1)), t((i + 1).min(spec.keys.len() - 1))]
            })
            .collect(),
        planes: spec.keys.iter().filter(|k| k.hit).map(|k| k.plane).collect(),
        braces: braces(&spec.keys),
        targets: spec.keys.iter().filter(|k| k.hit).map(|k| landing_spot(spec, k).map(|a| aimed(a, skeleton, spec.authored_hips))).collect(),
        aims: Vec::new(),
        profile,
        checks: spec.checks.clone(),
    })
}

/// Frames where a part crosses more in one frame than the eye follows: in anime spacing these
/// are drawn as smears, multiples or speed lines, which the game does. Each gives the part and
/// where it was on the frame before and on this one, in `[right, up, forward]`, and `base_from`
/// and `base_to`, the other end of what sweeps (the hand for the weapon's tip, the elbow for a
/// hand, the knee for a foot), so a sheet can be drawn between them. `blow` marks the part that
/// lands a hit (`strike`), over the 0.3 s into it: drawn alone, it is the blow that reads.
/// Where a weapon that floats by the right hand is on each frame, and which way it faces:
/// `{ at, facing, up }` per frame, in the space of `smears`. It follows the drawn hand and
/// chest, trailing the hand by `lag` seconds as a thing pulled along does; a loop starts from
/// where its end leaves it.
/// Each hit's brace keys: from its key to the next hit, the first of each stage written.
fn braces(keys: &[crate::spec::KeySpec]) -> Vec<(usize, [Option<f32>; 3])> {
    use crate::spec::Brace;
    let start = keys.first().map_or(0.0, |k| k.t);
    let mut out = Vec::new();
    let mut n = 0;
    for (i, k) in keys.iter().enumerate() {
        if !k.hit {
            continue;
        }
        let mut stages = [None; 3];
        for later in keys[i + 1..].iter().take_while(|l| !l.hit) {
            let slot = match later.brace {
                Some(Brace::Compress) => 0,
                Some(Brace::Rebound) => 1,
                Some(Brace::Recover) => 2,
                None => continue,
            };
            stages[slot].get_or_insert(later.t - start);
        }
        if stages.iter().any(Option::is_some) {
            out.push((n, stages));
        }
        n += 1;
    }
    out
}

pub fn floating(clip: &Clip) -> serde_json::Value {
    let frames = floated(clip);
    if frames.is_empty() {
        return serde_json::Value::Null;
    }
    let round = |v: f32| (v as f64 * 100_000.0).round() / 100_000.0;
    let out = |v: glam::Vec3| [round(v.x), round(v.y), round(-v.z)];
    serde_json::json!({
        "at": frames.iter().map(|f| out(f.0)).collect::<Vec<_>>(),
        "facing": frames.iter().map(|f| out(f.1)).collect::<Vec<_>>(),
        "up": frames.iter().map(|f| out(f.2)).collect::<Vec<_>>(),
    })
}

/// The floating weapon per drawn frame, in model space: where it is, its front, its top.
pub(crate) fn floated(clip: &Clip) -> Vec<(glam::Vec3, glam::Vec3, glam::Vec3)> {
    use crate::skeleton::Bone;
    let Some(fl) = clip.floats else { return Vec::new() };
    let shown = clip.shown();
    if shown.is_empty() {
        return Vec::new();
    }
    let model = |v: [f32; 3]| glam::Vec3::new(v[0], v[1], -v[2]);
    let want: Vec<(glam::Vec3, glam::Quat)> = shown
        .iter()
        .map(|f| {
            let chest = f.rotation[Bone::UpperChest as usize];
            (f.position[Bone::RHand as usize] + chest * model(fl.at), chest)
        })
        .collect();
    let follow = if fl.lag > 0.0 { 1.0 - (-1.0 / (FPS as f32 * fl.lag)).exp() } else { 1.0 };
    let (mut at, mut turn) = want[0];
    if clip.looping {
        for w in &want {
            at = at.lerp(w.0, follow);
            turn = turn.slerp(w.1, follow);
        }
    }
    want.iter()
        .map(|w| {
            at = at.lerp(w.0, follow);
            turn = turn.slerp(w.1, follow).normalize();
            (at, turn * model(fl.facing).normalize_or(glam::Vec3::NEG_Z), turn * model(fl.up).normalize_or(glam::Vec3::Y))
        })
        .collect()
}

pub fn smears(clip: &Clip) -> serde_json::Value {
    use crate::skeleton::Bone;
    use crate::spec::Strike;
    let out = |v: glam::Vec3| [v.x, v.y, -v.z];
    let empty = clip.frames.first().is_some_and(|f| f.kind == crate::spec::Kind::Empty);
    let hits: Vec<(usize, &str)> = clip
        .hits
        .iter()
        .enumerate()
        .map(|(n, &t)| {
            let part = match clip.strike(n) {
                Strike::Weapon if empty => "right_hand",
                Strike::Weapon => "weapon_tip",
                Strike::LeftHand => "left_hand",
                Strike::RightHand => "right_hand",
                Strike::LeftFoot => "left_foot",
                Strike::RightFoot => "right_foot",
            };
            ((t * FPS as f32).round() as usize, part)
        })
        .collect();
    let blow = |i: usize, part: &str| hits.iter().any(|&(h, p)| p == part && i <= h + 1 && i + FPS as usize * 3 / 10 >= h);
    let mut list = Vec::new();
    for i in 1..clip.frames.len() {
        let (a, b) = (&clip.frames[i - 1], &clip.frames[i]);
        let at = |f: &crate::solve::Solved, bone: Bone| f.position[bone as usize];
        let mut parts: Vec<(&str, glam::Vec3, glam::Vec3, glam::Vec3, glam::Vec3)> = vec![
            ("right_hand", at(a, Bone::RHand), at(b, Bone::RHand), at(a, Bone::RLowerArm), at(b, Bone::RLowerArm)),
            ("left_hand", at(a, Bone::LHand), at(b, Bone::LHand), at(a, Bone::LLowerArm), at(b, Bone::LLowerArm)),
            ("right_foot", at(a, Bone::RFoot), at(b, Bone::RFoot), at(a, Bone::RLowerLeg), at(b, Bone::RLowerLeg)),
            ("left_foot", at(a, Bone::LFoot), at(b, Bone::LFoot), at(a, Bone::LLowerLeg), at(b, Bone::LLowerLeg)),
        ];
        if a.kind != crate::spec::Kind::Empty {
            parts.insert(0, ("weapon_tip", a.tip, b.tip, a.grip, b.grip));
        }
        for (part, from, to, base_from, base_to) in parts {
            // About a hand's length a frame at 60 fps: 6 m/s, past what reads as motion.
            if from.distance(to) > 0.1 {
                list.push(serde_json::json!({
                    "t": i as f32 / FPS as f32, "frame": i, "part": part, "from": out(from), "to": out(to),
                    "base_from": out(base_from), "base_to": out(base_to), "blow": blow(i, part),
                }));
            }
        }
    }
    serde_json::Value::Array(list)
}

/// Degrees between the weapon hand's forearm and the weapon over the clip: the 5th, 50th and
/// 95th percentile. Captured katana cuts hold 71 / 79 / 107. Empty when nothing is held.
pub fn grip_band(clip: &Clip) -> Vec<f32> {
    if matches!(clip.frames.first().map(|f| f.kind), None | Some(crate::spec::Kind::Empty)) {
        return Vec::new();
    }
    let mut all: Vec<f32> = clip.frames.iter().map(|f| f.grip_deg).collect();
    all.sort_by(f32::total_cmp);
    let at = |p: f32| all[((all.len() - 1) as f32 * p).round() as usize].round();
    vec![at(0.05), at(0.5), at(0.95)]
}

/// Each key as solved: which way the chest faces in the world (degrees, positive to the right),
/// where each hand sits seen from the chest (`[right, up, forward]` metres, as `arms = "chest"`
/// writes them, in the authored body's size) and the blade's angle to the forearm.
pub fn key_report(clip: &Clip) -> serde_json::Value {
    let last = clip.frames.len() - 1;
    let scale = 0.91 / clip.skeleton.rest[Bone::Hips as usize].y;
    let round = |v: f32| (v * 100.0).round() / 100.0;
    let side = |v: Vec3| [round(v.x), round(v.y), round(-v.z)];
    let list: Vec<_> = clip
        .key_times
        .iter()
        .zip(&clip.key_poses)
        .map(|(&t, name)| {
            let i = ((t * FPS as f32).round() as usize).min(last);
            let (pose, frame) = (&clip.poses[i], &clip.frames[i]);
            let facing = frame.rotation[Bone::UpperChest as usize] * Vec3::NEG_Z;
            let carry = Vec3::new(pose.hips.x, 0.0, pose.hips.z);
            let seen = |bone: Bone| {
                let floor = frame.position[bone as usize] - carry;
                let mut scaled = *pose;
                scaled.hips *= scale;
                crate::pose::to_chest(&scaled, floor * scale)
            };
            serde_json::json!({
                "t": round(t),
                "pose": name,
                "chest_yaw_deg": facing.x.atan2(-facing.z).to_degrees().round(),
                "right_hand_from_chest": side(seen(Bone::RHand)),
                "left_hand_from_chest": side(seen(Bone::LHand)),
                "grip_deg": frame.grip_deg.round(),
            })
        })
        .collect();
    serde_json::Value::Array(list)
}

/// Scale authored positions to the target body. Weapons keep their real size.
fn fit(keys: &mut [Key], skeleton: &Skeleton, authored_hips: Option<f32>) {
    let reference = Skeleton::default();
    let hips = Bone::Hips as usize;
    let scale = skeleton.rest[hips].y / authored_hips.unwrap_or(reference.rest[hips].y);
    let ankle = Bone::LFoot as usize;
    let (from, to) = (reference.rest[ankle].y, skeleton.rest[ankle].y);
    for key in keys {
        key.via = key.via.map(|v| v * scale);
        let p = &mut key.pose;
        p.hips *= scale;
        p.right_hand *= scale;
        p.left_hand *= scale;
        for foot in &mut p.feet {
            // Height above the floor is measured from the target's own ankle.
            let lift = foot.y - from;
            *foot *= scale;
            foot.y = to + lift * scale;
        }
    }
}

/// The combo as it plays when every attack cancels into the next. For previews.
pub fn join(clips: &[Clip]) -> Clip {
    let mut out = Clip {
        mount: clips.first().map_or([0.0; 3], |c| c.mount),
        name: "combo".into(),
        after: None,
        cancel: None,
        stops: Vec::new(),
        strikes: Vec::new(),
        stepped: false,
        ankle: clips.first().map_or(0.0, |c| c.ankle),
        skeleton: clips.first().map_or_else(Skeleton::default, |c| c.skeleton.clone()),
        poses: Vec::new(),
        frames: Vec::new(),
        drawn: Vec::new(),
        hits: Vec::new(),
        releases: Vec::new(),
        looping: false,
        windup: true,
        key_times: Vec::new(),
        key_poses: Vec::new(),
        tail: Vec::new(),
        // The preview mannequin has no face.
        face: Vec::new(),
        load: None,
        fires: None,
        floats: None,
        weapon_mass: clips.first().map_or(1.1, |c| c.weapon_mass),
        tsume: clips.iter().map(|c| c.tsume).fold(0.0, f32::max),
        floating: clips.iter().all(|c| c.floating),
        tuck_ok: Vec::new(),
        planes: Vec::new(),
        braces: Vec::new(),
        targets: Vec::new(),
        aims: Vec::new(),
        profile: clips.first().map(|c| c.profile.clone()).unwrap_or_default(),
        checks: toml::Table::new(),
    };
    for (i, clip) in clips.iter().enumerate() {
        // The cancel frame itself is dropped: it is the next clip's first frame.
        let cut = match clip.cancel_frame() {
            Some(f) if i + 1 < clips.len() => f,
            _ => clip.frames.len(),
        };
        let offset = out.frames.len() as f32 / FPS as f32;
        let kept = |t: &&f32| **t < cut as f32 / FPS as f32;
        for (i, (t, stop)) in clip.hits.iter().zip(&clip.stops).enumerate().filter(|(_, (t, _))| kept(t)) {
            out.hits.push(t + offset);
            out.stops.push(*stop);
            out.strikes.push(clip.strike(i));
            out.planes.push(clip.planes.get(i).copied().flatten());
            out.targets.push(clip.targets.get(i).copied().flatten());
            out.aims.push(clip.aims.get(i).copied().flatten());
        }
        out.tuck_ok.extend(clip.tuck_ok.iter().map(|[a, b]| [a + offset, b + offset]));
        out.key_times.extend(clip.key_times.iter().filter(kept).map(|t| t + offset));
        let named = clip.key_times.iter().zip(&clip.key_poses).filter(|(t, _)| kept(t));
        out.key_poses.extend(named.map(|(_, pose)| pose.clone()));
        out.poses.extend_from_slice(&clip.poses[..cut]);
        out.frames.extend_from_slice(&clip.frames[..cut]);
        out.drawn.extend_from_slice(&clip.shown()[..cut]);
    }
    if out.drawn.iter().zip(&out.frames).all(|(a, b)| a.tip == b.tip && a.position == b.position) {
        out.drawn.clear();
    }
    let hit_frames: Vec<usize> = out.hits.iter().map(|t| (t * FPS as f32).round() as usize).collect();
    out.tail = thrown_tail(&out.frames, &hit_frames, &out.strikes);
    out
}

/// A hanging chain driven by the head: shows drag and whip the way hair will behave.
pub(crate) fn ponytail(frames: &[Solved]) -> Vec<[Vec3; TAIL]> {
    ponytail_kicked(frames, &[])
}

/// The ponytail thrown by each blow at `hits` (frames), each landed by its `strikes`.
pub(crate) fn thrown_tail(frames: &[Solved], hits: &[usize], strikes: &[crate::spec::Strike]) -> Vec<[Vec3; TAIL]> {
    let kicks: Vec<(usize, Vec3)> = hits
        .iter()
        .enumerate()
        .filter(|(_, f)| **f < frames.len())
        .map(|(j, &f)| (f, (blow(frames, f, strikes.get(j).copied().unwrap_or_default()) * SECONDARY_THROW).clamp_length_max(SECONDARY_MOST)))
        .collect();
    ponytail_kicked(frames, &kicks)
}

/// The ponytail, thrown by each blow: at each `(frame, velocity)` the hair is given that
/// velocity, as the body stopping dead on a hit throws what hangs from it along the blow.
pub(crate) fn ponytail_kicked(frames: &[Solved], kicks: &[(usize, Vec3)]) -> Vec<[Vec3; TAIL]> {
    const SEGMENT: f32 = 0.07;
    let root = |f: &Solved| {
        f.position[Bone::Head as usize]
            + f.rotation[Bone::Head as usize] * Vec3::new(0.0, 0.13, 0.09)
    };
    let mut now = [Vec3::ZERO; TAIL];
    for (i, p) in now.iter_mut().enumerate() {
        *p = root(&frames[0]) + Vec3::new(0.0, -SEGMENT * i as f32, 0.02);
    }
    let mut last = now;
    let mut out = Vec::with_capacity(frames.len());
    let dt = 1.0 / (FPS as f32 * 4.0);
    // One second of settling on the first pose, then follow the motion.
    for step in 0..(FPS as usize * 4 + frames.len() * 4) {
        let index = step.saturating_sub(FPS as usize * 4) / 4;
        let f = &frames[index];
        if step >= FPS as usize * 4 && step % 4 == 0 {
            for &(at, v) in kicks.iter().filter(|(at, _)| *at == index) {
                let _ = at;
                for i in 1..TAIL {
                    // Further down the tail, further thrown.
                    last[i] -= v * dt * (i as f32 / (TAIL - 1) as f32);
                }
            }
        }
        let head = f.position[Bone::Head as usize]
            + f.rotation[Bone::Head as usize] * Vec3::new(0.0, 0.08, 0.0);
        for i in 1..TAIL {
            let velocity = (now[i] - last[i]) * 0.985;
            last[i] = now[i];
            now[i] += velocity + Vec3::new(0.0, -9.81, 0.0) * dt * dt;
        }
        now[0] = root(f);
        for i in 1..TAIL {
            let away = now[i] - head;
            if away.length() < 0.11 {
                now[i] = head + away.normalize_or(Vec3::Z) * 0.11;
            }
            now[i] = now[i - 1] + (now[i] - now[i - 1]).normalize_or(Vec3::NEG_Y) * SEGMENT;
        }
        if step >= FPS as usize * 4 && step % 4 == 0 {
            out.push(now);
        }
    }
    out.truncate(frames.len());
    out
}

/// What hangs from the body (hair, cloth, a scabbard) is thrown along the blow at this share of
/// its speed when the body stops on a hit, at most `SECONDARY_MOST` m/s.
const SECONDARY_THROW: f32 = 0.3;
const SECONDARY_MOST: f32 = 4.0;

/// What hangs from the body and where: the hair from the head, cloth (a skirt, a coat's tails)
/// from the pelvis, a scabbard from the left hip. When the body stops on a hit each carries on
/// with the speed its hanging point had coming into it and the blow's throw, by its share: the
/// hair, light and free at the end, all of it; cloth most; a scabbard, heavy and tied to the
/// belt at two points, least. The most each is thrown with goes by the same share.
const SECONDARY_PARTS: [(&str, Bone, f32); 3] = [("hair", Bone::Head, 1.0), ("cloth", Bone::Hips, 0.7), ("scabbard", Bone::LUpperLeg, 0.35)];

/// The most a part is thrown with, m/s.
const SECONDARY_PART_MOST: f32 = 8.0;

/// The velocity `bone` comes into the hit at `f` with, over the last `SECONDARY_SPAN` frames:
/// what hangs from it carries that when the hit-stop freezes the body. Anime spacing crosses
/// into a blow in one or two frames (a head can jump 40 cm in one); hair that hangs from it
/// follows the move, not the jump.
fn hanging_speed(frames: &[Solved], f: usize, bone: Bone) -> Vec3 {
    if f == 0 || f >= frames.len() {
        return Vec3::ZERO;
    }
    let from = f.saturating_sub(SECONDARY_SPAN);
    (frames[f].position[bone as usize] - frames[from].position[bone as usize]) * FPS as f32 / (f - from) as f32
}

/// Frames over which what hangs takes up the body's speed into a hit (4 frames, 0.067 s).
const SECONDARY_SPAN: usize = 4;

/// The velocity of what lands the blow at frame `f`, the fastest over the frames into it.
pub(crate) fn blow(frames: &[Solved], f: usize, strike: crate::spec::Strike) -> Vec3 {
    use crate::spec::Strike;
    if f == 0 || f >= frames.len() {
        return Vec3::ZERO;
    }
    let at = |s: &Solved| match strike {
        Strike::Weapon if s.kind != crate::spec::Kind::Empty => s.tip,
        Strike::Weapon | Strike::RightHand => s.position[Bone::RHand as usize],
        Strike::LeftHand => s.position[Bone::LHand as usize],
        Strike::LeftFoot => s.position[Bone::LFoot as usize],
        Strike::RightFoot => s.position[Bone::RFoot as usize],
    };
    (f.saturating_sub(4).max(1)..=f)
        .map(|g| (at(&frames[g]) - at(&frames[g - 1])) * FPS as f32)
        .fold(Vec3::ZERO, |a, b| if b.length() > a.length() { b } else { a })
}

/// Per hit, what the game layers on top of the body to sell it: a camera shake, a flash and the
/// throw of what hangs from the body, timed to the hit and its hit-stop. Strength follows the
/// hit-stop (0.2 s, a heavy blow, is 1; light 0.65; a finisher 1.35). Directions are
/// `[right, up, forward]`, the blow's own; starting values for the game to scale.
pub(crate) fn accents(clip: &Clip) -> Vec<serde_json::Value> {
    let frames = &clip.frames;
    let last = frames.len().saturating_sub(1);
    let r = |c: f32| (c as f64 * 1000.0).round() / 1000.0;
    let out = |v: Vec3| [r(v.x), r(v.y), r(-v.z)];
    let mut list: Vec<serde_json::Value> = clip.hits
        .iter()
        .enumerate()
        .map(|(j, &t)| {
            let i = ((t * FPS as f32).round() as usize).min(last);
            let stop = clip.stops.get(j).copied().filter(|s| *s > 0.0).unwrap_or(0.13);
            let strength = (stop / 0.2).clamp(0.5, 1.6);
            let v = blow(frames, i, clip.strike(j));
            let dir = v.normalize_or(Vec3::NEG_Z);
            let throw = (v * SECONDARY_THROW).clamp_length_max(SECONDARY_MOST);
            let parts: serde_json::Map<String, serde_json::Value> = SECONDARY_PARTS
                .iter()
                .map(|&(name, bone, share)| {
                    let carried = (hanging_speed(&clip.frames, i, bone) + throw) * share;
                    (name.to_string(), out(carried.clamp_length_max(SECONDARY_PART_MOST * share)).into())
                })
                .collect();
            serde_json::json!({
                "kind": "hit",
                "t": t,
                "frame": i,
                "stop": stop,
                "strength": r(strength),
                // Shake the camera along the blow, decaying: offset(t) = direction * amplitude *
                // e^(-t/decay) * cos(2 pi hz t), from the hit, so it kicks hardest on the hit; at
                // 60 fps a 30 Hz shake swings side to side each frame (a sine would sit on its
                // zeros). The first `stop` seconds play while the game holds the hit-stop.
                // 0.1 m a strength: on the dressed film's game camera (720 pixels tall) a 0.75
                // hit swings about 4 pixels each way, under 1% of the screen; 2 cm, the size
                // before, moved it under one pixel and read as no shake at all.
                "shake": { "direction": out(dir), "amplitude_m": r(SHAKE_M * strength), "hz": 30.0, "decay_s": r(0.06 + 0.4 * stop) },
                // A white flash or impact frame on the hit: 2 frames for a light blow, 3 heavy, 4
                // a finisher, a quarter of the hit-stop, so the rest of the stop shows the pose.
                "flash": { "frame": i, "frames": ((stop * FPS as f32 / 4.0).round() as u32).clamp(2, 4) },
                // Spring bones and cloth: hold them for the hit-stop, then give them this velocity
                // (m/s), what the body's stop throws them with; `parts` gives it per thing that
                // hangs (hair, cloth, scabbard), each with the speed of where it hangs from.
                "secondary": { "hold_s": stop, "velocity": out(throw), "parts": parts },
            })
        })
        .collect();
    // Each landing (a frame on the ground after one in the air), as light as a light blow: the
    // camera drops and settles, no flash and no hold. Nothing freezes, so spring bones keep the
    // speed they fall with by themselves and are given none.
    let strength = LANDING_STRENGTH;
    for i in 1..frames.len() {
        if !(frames[i - 1].air > 0.5 && frames[i].air <= 0.5) {
            continue;
        }
        let parts: serde_json::Map<String, serde_json::Value> = SECONDARY_PARTS.iter().map(|&(name, ..)| (name.to_string(), serde_json::json!([0.0, 0.0, 0.0]))).collect();
        list.push(serde_json::json!({
            "kind": "landing",
            "t": r(i as f32 / FPS as f32),
            "frame": i,
            "stop": 0.0,
            "strength": r(strength),
            "shake": { "direction": [0.0, -1.0, 0.0], "amplitude_m": r(SHAKE_M * strength), "hz": 30.0, "decay_s": r(0.06 + 0.4 * 0.13) },
            "flash": { "frame": i, "frames": 0 },
            "secondary": { "hold_s": 0.0, "velocity": [0.0, 0.0, 0.0], "parts": parts },
        }));
    }
    list.sort_by(|a, b| a["t"].as_f64().unwrap_or(0.0).total_cmp(&b["t"].as_f64().unwrap_or(0.0)));
    list
}

/// A landing's accents are those of a light blow (0.13 s of hit-stop, strength 0.65).
const LANDING_STRENGTH: f32 = 0.65;

fn events(clip: &Clip) -> Vec<serde_json::Value> {
    let frames = &clip.frames;
    let last = frames.len().saturating_sub(1);
    let out = |v: Vec3| {
        let r = |c: f32| (c as f64 * 1000.0).round() / 1000.0;
        [r(v.x), r(v.y), r(-v.z)]
    };
    let mut list: Vec<(f32, &str)> = clip.hits.iter().map(|&t| (t, "hit")).chain(clip.releases.iter().map(|&t| (t, "release"))).collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    list.into_iter()
        .map(|(t, kind)| {
            let i = ((t * FPS as f32).round() as usize).min(last);
            let (a, b) = (i.saturating_sub(1), (i + 1).min(last));
            let speed = |get: &dyn Fn(&Solved) -> Vec3| (get(&frames[b]) - get(&frames[a])) * FPS as f32 / (b - a).max(1) as f32;
            let hand = |bone: Bone| move |f: &Solved| f.position[bone as usize];
            let (right, left) = (hand(Bone::RHand), hand(Bone::LHand));
            let between = |f: &Solved| (right(f) + left(f)) * 0.5;
            serde_json::json!({
                "t": t,
                "frame": i,
                "kind": kind,
                "right_hand": out(right(&frames[i])),
                "left_hand": out(left(&frames[i])),
                "between_hands": out(between(&frames[i])),
                "hands_velocity": out(speed(&between)),
                "tip": out(frames[i].tip),
                "at": (kind == "hit").then(|| clip.hits.iter().position(|&h| h == t)).flatten().and_then(|n| clip.targets.get(n).copied().flatten()).map(out),
                "tip_velocity": out(speed(&|f: &Solved| f.tip)),
            })
        })
        .collect()
}

fn kind_name(kind: crate::spec::Kind) -> &'static str {
    use crate::spec::Kind::*;
    match kind {
        Sword => "sword",
        Dual => "dual",
        Hammer => "hammer",
        Staff => "staff",
        Pistol => "pistol",
        Empty => "empty",
    }
}

/// The joints that leave their range, jump or pop somewhere in `frames`.
pub(crate) fn drawn_faults(frames: &[Solved], ranges: &std::collections::BTreeMap<String, [f32; 2]>, skeleton: &Skeleton) -> std::collections::BTreeSet<String> {
    let rotations = || frames.iter().map(|f| &f.rotation[..]);
    let mut out: std::collections::BTreeSet<String> = crate::limits::scan_with(rotations(), ranges).into_iter().map(|v| v.joint).collect();
    // What a reader of clip.json judges by, without the kind's ranges.
    out.extend(crate::limits::scan(rotations()).into_iter().map(|v| v.joint));
    let ground: Vec<bool> = frames.iter().map(|f| f.air < 0.5).collect();
    out.extend(crate::limits::wings(rotations(), &ground).into_iter().map(|v| v.joint));
    out.extend(crate::limits::snaps(rotations()).into_iter().map(|v| v.joint));
    out.extend(crate::limits::pops(rotations()).into_iter().map(|v| v.joint));
    // A limb through the trunk, as the clip.json reader poses the body from the rotations.
    let places: Vec<_> = frames.iter().map(|f| crate::limits::pose(skeleton, &f.rotation)).collect();
    out.extend(crate::limits::buried(skeleton, places.iter().map(Vec::as_slice).zip(frames.iter().map(|f| &f.rotation[..]))).into_iter().map(|v| v.joint));
    out
}

/// Bones drawn longer or shorter than at rest in some frame (anime stretch, `[feel] stretch`):
/// each with its length per frame as a multiple of its rest length.
pub fn lengths(clip: &Clip, skeleton: &Skeleton) -> Vec<(usize, Vec<f32>)> {
    let mut out = Vec::new();
    use Bone::*;
    for b in [Spine, Chest, UpperChest, Neck, Head, LLowerArm, LHand, RLowerArm, RHand].map(|b| b as usize) {
        let parent = crate::skeleton::PARENTS[b] as usize;
        let rest = skeleton.offset(b).length().max(1e-6);
        let per: Vec<f32> = clip.shown().iter().map(|f| f.position[b].distance(f.position[parent]) / rest).collect();
        if per.iter().any(|k| (k - 1.0).abs() > 0.003) {
            out.push((b, per));
        }
    }
    out
}

/// Grip to tip per frame as a multiple of the weapon's length, or null when never stretched.
fn blade_lengths(clip: &Clip) -> serde_json::Value {
    let length = clip.frames.first().map_or(1.0, |f| f.tip.distance(f.grip)).max(1e-6);
    let per: Vec<f64> = clip.shown().iter().map(|f| ((f.tip.distance(f.grip) / length) as f64 * 1e5).round() / 1e5).collect();
    if per.iter().any(|k| (k - 1.0).abs() > 0.003) { serde_json::json!(per) } else { serde_json::Value::Null }
}

/// The file the game imports: every bone's rotation away from the T-pose, per frame.
pub fn export(clip: &Clip, skeleton: &Skeleton) -> serde_json::Value {
    let hips = Bone::Hips as usize;
    let height = skeleton.rest[hips].y;
    let round = |v: f32| (v as f64 * 100_000.0).round() / 100_000.0;
    serde_json::json!({
        "format": "tametsume-clip-1",
        "name": clip.name,
        "fps": FPS,
        "hits": clip.hits,
        // What lands each hit (`weapon`, `left_foot`, ...), so a judge of the file times the
        // blow by the same part the motion did.
        "strikes": clip.strikes,
        "after": clip.after,
        "cancel": clip.cancel,
        "stops": clip.stops,
        // Hits and releases with where the hands and the weapon are and how fast they move,
        // `[right, up, forward]` in metres of this body, so the game can launch or spawn from them.
        "events": events(clip),
        "smears": smears(clip),
        "floats": floating(clip),
        // Per hit: camera shake, flash and the throw of hair and cloth, for the game to layer on.
        "accents": accents(clip),
        "stepped": clip.stepped,
        "windup": clip.windup,
        "floating": clip.floating,
        "tsume": clip.tsume,
        "air": clip.frames.iter().map(|f| round(f.air)).collect::<Vec<_>>(),
        "braces": clip.braces,
        "loop": clip.looping,
        // What the right hand holds, so a reader of the file can put it back: grip to tip and
        // grip to butt, metres.
        "weapon": clip.frames.first().map(|f| serde_json::json!({
            "kind": kind_name(f.kind),
            "length": round(f.tip.distance(f.grip)),
            "handle": round(f.pommel.distance(f.grip)),
            "reversed": f.reversed,
            "tilt": clip.mount[0],
            "lean": clip.mount[1],
            "gap": clip.mount[2],
        })),
        // What the motion is meant to be and the harness it was judged by, so `tametsume
        // clip.json` judges it the same way: the kind, the motion's own `[checks]`, and the
        // resolved profile with what each value rests on.
        "kind": clip.profile.kind,
        "checks": clip.checks,
        "profile": clip.profile,
        "bones": NAMES,
        // The blade drawn longer than it is (anime stretch with both hands on it): per frame,
        // grip to tip as a multiple of the weapon's length. Absent when never stretched.
        "blade_lengths": blade_lengths(clip),
        // Bones drawn longer than at rest (anime stretch): per frame, the bone's length as a
        // multiple of its rest length. A player scales the bone's rest offset from its parent.
        "lengths": lengths(clip, skeleton).into_iter().map(|(b, per)| (NAMES[b].to_string(), serde_json::json!(per.iter().map(|v| round(*v)).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        // Weights per frame of each expression the motion uses.
        "face": clip.face.iter().map(|(name, w)| (name.clone(), serde_json::json!(w.iter().map(|v| round(*v)).collect::<Vec<_>>())))
            .collect::<serde_json::Map<_, _>>(),
        // Right wrist and blade direction, so an importer can verify it reproduces the pose: the
        // pose as drawn, the one `rotations`, `hips` and `lengths` give (squash moves the wrist).
        "check": clip.shown().iter().map(|f| {
            let w = f.position[Bone::RHand as usize];
            let d = (f.tip - f.grip).normalize();
            [round(w.x), round(w.y), round(w.z), round(d.x), round(d.y), round(d.z)]
        }).collect::<Vec<_>>(),
        // How the weapon sits in the right hand, in that hand's own frame (its turn in
        // `rotations` carries these into each frame): the way the point and the edge face. An
        // importer mounting a weapon mesh turns it so its own point and edge lie on these.
        "grip": clip.frames.first().filter(|f| f.kind != crate::spec::Kind::Empty).map(|f| {
            let hand = f.rotation[Bone::RHand as usize].inverse();
            let (point, edge) = ((hand * (f.tip - f.grip)).normalize_or_zero(), hand * f.edge);
            serde_json::json!({ "point": [round(point.x), round(point.y), round(point.z)], "edge": [round(edge.x), round(edge.y), round(edge.z)] })
        }),
        // The way the edge faces in each frame, in the space of `check`.
        "edge": clip.shown().iter().map(|f| [round(f.edge.x), round(f.edge.y), round(f.edge.z)]).collect::<Vec<_>>(),
        "rotations": clip.shown().iter().map(|f| f.rotation.iter()
            .map(|q| [round(q.x), round(q.y), round(q.z), round(q.w)])
            .collect::<Vec<_>>()).collect::<Vec<_>>(),
        // In units of the rest hips height, so it fits characters of other sizes.
        "hips": clip.shown().iter().map(|f| {
            let d = (f.position[hips] - skeleton.rest[hips]) / height;
            [round(d.x), round(d.y), round(d.z)]
        }).collect::<Vec<_>>(),
    })
}
