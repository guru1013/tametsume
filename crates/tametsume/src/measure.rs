//! How a sword is held and swung, measured the same way on this tool's clips and on any
//! `tametsume-clip-1` file: a finished clip read back into frames, the grip against the
//! forearm, a weapon tucked against the body, the plane each cut travels in, and the numbers
//! `tametsume compare` puts side by side.

use crate::compile::{Clip, FPS};
use crate::pose::Pose;
use crate::skeleton::{BODY, Bone, COUNT, NAMES, PARENTS, Skeleton};
use crate::solve::{ArmMemory, Solved, palm};
use crate::spec::{Kind, Weapon};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

/// What a clip file says about the weapon it was made with, if it says anything.
#[derive(Deserialize, Clone, Copy)]
pub struct Held {
    pub kind: Kind,
    pub length: f32,
    pub handle: f32,
    /// Held reversed: the blade leaves the fist on the little-finger side.
    #[serde(default)]
    pub reversed: bool,
    /// How it was mounted in the hand; older files leave these out.
    pub tilt: Option<f32>,
    pub lean: Option<f32>,
    pub gap: Option<f32>,
}

#[derive(Deserialize)]
struct Mount {
    point: [f32; 3],
}

#[derive(Deserialize)]
struct External {
    #[serde(default)]
    name: String,
    fps: Option<f32>,
    bones: Vec<String>,
    rotations: Vec<Vec<[f32; 4]>>,
    #[serde(default)]
    hips: Vec<[f32; 3]>,
    #[serde(default)]
    check: Vec<[f32; 6]>,
    #[serde(default)]
    hits: Vec<f32>,
    #[serde(default)]
    strikes: Vec<crate::spec::Strike>,
    cancel: Option<f32>,
    #[serde(default)]
    stops: Vec<f32>,
    #[serde(default)]
    stepped: bool,
    #[serde(default, rename = "loop")]
    looping: bool,
    /// Older files have none of these four: a wind-up is assumed, on the floor, not under tsume.
    windup: Option<bool>,
    #[serde(default)]
    floating: bool,
    #[serde(default)]
    tsume: f32,
    #[serde(default)]
    air: Vec<f32>,
    #[serde(default)]
    braces: Vec<(usize, [Option<f32>; 3])>,
    weapon: Option<Held>,
    /// The way the point leaves the right hand, in the hand's own frame: an older file says the
    /// mount only by this.
    grip: Option<Mount>,
    kind: Option<String>,
    #[serde(default)]
    checks: toml::Table,
    /// Kept as written: a profile from an older build lacks fields added since.
    profile: Option<serde_json::Value>,
}

/// What a clip.json leaves out that the judge then assumes: a wind-up before the hits, a body
/// on the floor and not floating, no tsume. Files written before these were kept say nothing.
pub fn assumed(text: &str) -> Vec<&'static str> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Vec::new() };
    [("windup", "a wind-up before the hits"), ("air", "every frame on the floor"), ("floating", "not floating"), ("tsume", "no tsume")]
        .into_iter()
        .filter(|(k, _)| v.get(*k).is_none())
        .map(|(_, what)| what)
        .chain((v.get("strikes").is_none() && v["hits"].as_array().is_some_and(|h| !h.is_empty())).then_some("the weapon lands every hit"))
        .chain(
            v.get("profile")
                .is_some_and(|p| serde_json::from_value::<crate::profile::Profile>(p.clone()).is_err())
                .then_some("the limits of its kind as this build sets them (its own profile is from an older build)"),
        )
        .collect()
}

/// The built-in reference clips: Quaternius' Universal Animation Library 2 (CC0 1.0), sampled at
/// 60 fps. See `refs/README.md`.
pub const REFERENCES: [(&str, &str); 3] = [
    ("ual:sword_a", include_str!("../refs/ual_sword_regular_a.clip.json")),
    ("ual:sword_b", include_str!("../refs/ual_sword_regular_b.clip.json")),
    ("ual:sword_c", include_str!("../refs/ual_sword_regular_c.clip.json")),
];

/// A file's text, or a built-in reference's by name.
pub fn read(name: &str) -> Result<String, String> {
    if let Some((_, text)) = REFERENCES.iter().find(|(n, _)| *n == name) {
        return Ok(text.to_string());
    }
    if name.starts_with("ual:") {
        let known: Vec<&str> = REFERENCES.iter().map(|r| r.0).collect();
        return Err(format!("no built-in reference `{name}`; there are {}", known.join(", ")));
    }
    std::fs::read_to_string(name).map_err(|e| format!("{name}: {e}"))
}

/// A finished clip read back into frames on `skeleton`: the rotations are world turns from the
/// T-pose, so they fit any body; the weapon is placed from the clip's `check` (wrist and blade
/// direction) in the hand of this body. `weapon` overrides what the file says it held; a file
/// that says nothing is taken to hold the default sword.
pub fn import(text: &str, skeleton: &Skeleton, weapon: Option<Weapon>) -> Result<Clip, String> {
    let ext: External = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if let Some(fps) = ext.fps
        && (fps - FPS as f32).abs() > 0.01
    {
        return Err(format!("the clip runs at {fps} fps; only {FPS} is read"));
    }
    if ext.rotations.len() < 2 {
        return Err("the clip has fewer than two frames".into());
    }
    let slot: Vec<Option<usize>> = NAMES.iter().map(|n| ext.bones.iter().position(|b| b == n)).collect();
    if slot[..BODY].iter().any(Option::is_none) {
        return Err("the clip does not drive all the body bones".into());
    }
    let weapon = weapon.unwrap_or_else(|| match ext.weapon {
        Some(h) => {
            let d = Weapon::default();
            // A file that does not give the mount says it by where the point leaves the hand,
            // which this tool's grip puts at (sin lean, -sin tilt cos lean, -cos tilt cos lean).
            let pointed = ext.grip.as_ref().filter(|_| !h.reversed && h.kind != Kind::Pistol).map(|g| {
                let p = Vec3::from(g.point).normalize_or(Vec3::NEG_Z);
                let lean = p.x.clamp(-1.0, 1.0).asin();
                [(-p.y / lean.cos().max(1e-3)).clamp(-1.0, 1.0).asin().to_degrees(), lean.to_degrees()]
            });
            Weapon {
                kind: h.kind,
                length: h.length,
                handle: h.handle,
                reversed: h.reversed,
                tilt: h.tilt.or(pointed.map(|p| p[0])).unwrap_or(d.tilt),
                lean: h.lean.or(pointed.map(|p| p[1])).unwrap_or(d.lean),
                gap: h.gap.unwrap_or(d.gap),
                ..d
            }
        }
        None => Weapon::default(),
    });
    let empty = weapon.kind == Kind::Empty;
    let height = skeleton.rest[Bone::Hips as usize].y;
    let mut frames = Vec::with_capacity(ext.rotations.len());
    let mut poses = Vec::with_capacity(ext.rotations.len());
    for (i, r) in ext.rotations.iter().enumerate() {
        let mut rotation = [Quat::IDENTITY; COUNT];
        for b in 0..COUNT {
            rotation[b] = match slot[b].and_then(|s| r.get(s)) {
                Some(q) => Quat::from_array(*q).normalize(),
                // A finger the file leaves out goes with its hand.
                None if b >= BODY => rotation[if b < BODY + 15 { Bone::LHand } else { Bone::RHand } as usize],
                None => return Err(format!("frame {i} has no rotation for `{}`", NAMES[b])),
            };
        }
        let mut position = [Vec3::ZERO; COUNT];
        position[0] = skeleton.rest[0] + Vec3::from(ext.hips.get(i).copied().unwrap_or_default()) * height;
        for b in 1..COUNT {
            let p = PARENTS[b] as usize;
            position[b] = position[p] + rotation[p] * skeleton.offset(b);
        }
        let hand = rotation[Bone::RHand as usize];
        let wrist = position[Bone::RHand as usize];
        // Where the file says how the weapon sits in the hand, the hand carries it: the blade is
        // what the game draws on that hand, whatever `check` says. This tool writes the two
        // alike; an exporter that writes `check` once and leaves it does not.
        let blade = match (ext.grip.as_ref(), ext.check.get(i)) {
            (Some(g), _) if !empty => (hand * Vec3::from(g.point)).normalize_or(hand * Vec3::X),
            (None, Some(c)) if !empty => Vec3::new(c[3], c[4], c[5]).normalize_or(hand * Vec3::X),
            _ => hand * Vec3::X,
        };
        let grip = wrist + hand * palm(skeleton, 1);
        let tip = grip + blade * if empty { 0.08 } else { weapon.length };
        let pommel = if empty { grip } else { grip - blade * weapon.handle };
        // The edge faces the way it does in this tool's own grip, seen from the hand.
        let [x, y, z] = weapon.edge;
        // Held reversed, the blade leaves the little-finger side: the same grip turned half
        // round the fingers.
        let flip = if weapon.reversed { Quat::from_rotation_x(std::f32::consts::PI) } else { Quat::IDENTITY };
        let held_along = flip * (hand.inverse() * blade);
        let edge = hand * (flip * (Quat::from_rotation_arc(Vec3::NEG_Z, held_along) * Vec3::new(-y, x, -z).normalize_or(Vec3::X)));
        let (lw, lh) = (position[Bone::LHand as usize], rotation[Bone::LHand as usize]);
        let left_palm = lw + lh * palm(skeleton, 0);
        // A left palm on the haft holds it; anywhere else it is free.
        let on_haft = {
            let from = left_palm - grip;
            let along = from.dot(blade);
            (-weapon.handle - 0.05..0.05).contains(&along) && (from - blade * along).length() < 0.06
        };
        // Fingers the file leaves out close round what the hand holds, or hang relaxed.
        for side in 0..2 {
            if (0..15).any(|k| slot[BODY + side * 15 + k].is_some()) {
                continue;
            }
            let holds = if side == 1 { !empty } else { on_haft };
            let shape = if holds { crate::hand::Hand::GRIP } else { crate::hand::Hand::RELAX };
            let hand = rotation[if side == 0 { Bone::LHand } else { Bone::RHand } as usize];
            for (digit, local) in shape.rotations(skeleton, side).into_iter().enumerate() {
                for (joint, q) in local.into_iter().enumerate() {
                    let bone = crate::skeleton::finger(side, digit, joint);
                    rotation[bone] = hand * q;
                    position[bone] = position[PARENTS[bone] as usize] + rotation[PARENTS[bone] as usize] * skeleton.offset(bone);
                }
            }
        }
        let free_hand = (!on_haft && weapon.kind != Kind::Dual).then_some([lw, left_palm]);
        let elbow = position[Bone::RLowerArm as usize];
        frames.push(Solved {
            air: ext.air.get(i).copied().unwrap_or(0.0),
            rotation,
            position,
            grip,
            tip,
            pommel,
            kind: weapon.kind,
            off: None,
            free_hand,
            overreach: [0.0; 4],
            miss: [Vec3::ZERO; 4],
            wrist_bend: (wrist - elbow).angle_between(hand * Vec3::X).to_degrees(),
            arms: [ArmMemory::default(); 2],
            gave: [0.0; 2],
            blade_used: Vec3::new(blade.x, blade.y, -blade.z),
            edge,
            blade_off: 0.0,
            head: weapon.head,
            haft_gap: 0.0,
            grip_deg: if empty { 0.0 } else { (wrist - elbow).angle_between(if weapon.reversed { -blade } else { blade }).to_degrees() },
            reversed: weapon.reversed && !empty,
        });
        poses.push(Pose {
            hips: position[0] - skeleton.rest[0],
            blade,
            right_hand: wrist,
            feet: [position[Bone::LFoot as usize], position[Bone::RFoot as usize]],
            two_handed: if on_haft { 1.0 } else { 0.0 },
            ..Pose::default()
        });
    }
    let mut stops = ext.stops.clone();
    stops.resize(ext.hits.len(), 0.0);
    Ok(Clip {
        name: if ext.name.is_empty() { "clip".into() } else { ext.name },
        after: None,
        cancel: ext.cancel,
        stops,
        strikes: {
            let mut s = ext.strikes.clone();
            s.resize(ext.hits.len(), crate::spec::Strike::default());
            s
        },
        stepped: ext.stepped,
        ankle: skeleton.rest[Bone::LFoot as usize].y,
        skeleton: skeleton.clone(),
        tail: crate::compile::ponytail(&frames),
        drawn: Vec::new(),
        poses,
        frames,
        hits: ext.hits,
        releases: Vec::new(),
        looping: ext.looping,
        windup: ext.windup.unwrap_or(true),
        key_times: Vec::new(),
        key_poses: Vec::new(),
        face: Vec::new(),
        load: None,
        fires: None,
        floats: None,
        weapon_mass: crate::physics::weapon_mass(&weapon),
        mount: [weapon.tilt, weapon.lean, weapon.gap],
        tsume: ext.tsume,
        floating: ext.floating,
        tuck_ok: Vec::new(),
        targets: Vec::new(),
        aims: Vec::new(),
        planes: Vec::new(),
        braces: ext.braces,
        // A clip this tool wrote says what it was judged by; any other is a sword cut.
        // A profile written by an older build, missing what was added since, is resolved again
        // from the clip's kind and checks, as one with none is.
        profile: match ext.profile.and_then(|v| serde_json::from_value::<crate::profile::Profile>(v).ok()) {
            Some(profile) => profile,
            None => crate::profile::resolve(ext.kind.as_deref().unwrap_or("katana_cut"), std::slice::from_ref(&ext.checks))?,
        },
        checks: ext.checks,
    })
}

/// Rotation vector of `q` in degrees: axis times angle, the short way round.
pub(crate) fn degrees_of(q: Quat) -> Vec3 {
    let q = if q.w < 0.0 { -q } else { q };
    let s = Vec3::new(q.x, q.y, q.z);
    let length = s.length();
    if length < 1e-6 {
        return Vec3::ZERO;
    }
    s / length * (2.0 * length.atan2(q.w)).to_degrees()
}

/// How the weapon sits in the right hand on this frame: degrees between the forearm line (elbow
/// to wrist) and the blade, then the hand against the forearm as `[twist about the forearm,
/// deviation (negative toward the little finger), flex]`. Nothing for a bare hand or a pistol.
pub fn grip(f: &Solved) -> Option<(f32, Vec3)> {
    use Bone::*;
    if matches!(f.kind, Kind::Empty | Kind::Pistol) {
        return None;
    }
    let forearm = f.position[RHand as usize] - f.position[RLowerArm as usize];
    // The end that leaves the thumb side: the blade, or the handle of a reversed grip, so a
    // reversed hold is judged by the same bands as the fist that holds it.
    let blade = (f.tip - f.grip).normalize_or_zero() * if f.reversed { -1.0 } else { 1.0 };
    let wrist = degrees_of(f.rotation[RLowerArm as usize].inverse() * f.rotation[RHand as usize]);
    Some((forearm.angle_between(blade).to_degrees(), wrist))
}

/// A frame's caption for `tametsume look`: its number and time, `HIT`, `TUCK` where the weapon
/// is in the pocket, then the phase of the cut, the grip's angle (`A`) and wrist deviation
/// (`D`), and `GRIP` where they are outside that phase's band.
pub fn label(clip: &Clip, frame: usize) -> String {
    let frame = frame.min(clip.frames.len() - 1);
    let f = &clip.frames[frame];
    let mut text = format!("F{frame} {:.2}", frame as f32 / FPS as f32);
    if clip.hits.iter().any(|&t| (t * FPS as f32).round() as usize == frame) {
        text.push_str(" HIT");
    }
    // Which stretch of a blow met and thrown back this frame is in: giving under the contact,
    // at its compress, driving out, at its rebound, settling, back on guard.
    let at = |t: f32| (t * FPS as f32).round() as usize;
    for &(n, stages) in &clip.braces {
        let Some(&hit) = clip.hits.get(n) else { continue };
        let mut stage = (at(hit) < frame).then_some("GIVE");
        for (k, t) in stages.iter().enumerate() {
            let Some(t) = *t else { continue };
            if at(t) == frame {
                stage = Some(["COMPRESS", "REBOUND", "RECOVER"][k]);
            } else if at(t) < frame {
                stage = [Some("DRIVE"), Some("SETTLE"), None][k];
            }
        }
        if let Some(s) = stage {
            text.push(' ');
            text.push_str(s);
        }
    }
    if tucked(f, &clip.skeleton, clip.profile.tuck_cm).is_some() {
        text.push_str(" TUCK");
    }
    if let Some((angle, wrist)) = grip(f).filter(|_| matches!(f.kind, Kind::Sword | Kind::Dual)) {
        let phase = PHASES[phases(clip)[frame]];
        text.push_str(&format!(" {} A{angle:.0} D{:.0}", phase.to_uppercase(), wrist.y));
        if clip.profile.grip[phase].outside(angle, wrist.y).0 > 0.0 {
            text.push_str(" GRIP");
        }
    }
    text
}

/// The 5th, 50th and 95th percentile.
pub fn percentiles(values: &[f32]) -> [f32; 3] {
    if values.is_empty() {
        return [0.0; 3];
    }
    let mut v = values.to_vec();
    v.sort_by(f32::total_cmp);
    let at = |p: f32| v[((p * (v.len() - 1) as f32) + 0.5) as usize];
    [at(0.05), at(0.5), at(0.95)]
}

/// How much of the weapon lies in the pocket the arms close over the trunk: in the upper
/// chest's frame, out to where the upper arms hang, from the belt up to the armpits, and from
/// behind the spine to a little in front of the chest. A weapon lying there is hidden by the
/// body and the arm from most views and reads as tucked under the arm or against the ribs,
/// however clear of the skin it is. A handle end touching the body is not a tuck; a length of
/// weapon lying along it is, so the fist and a fist's width either side of it do not count.
/// Gives the length inside (m), how deep the deepest point is (m, from the pocket's nearest
/// face), and which end of the weapon it is.
pub fn tucked(f: &Solved, skeleton: &Skeleton, least_cm: f32) -> Option<(f32, f32, &'static str)> {
    use Bone::*;
    if matches!(f.kind, Kind::Empty | Kind::Pistol) {
        return None;
    }
    let rest = &skeleton.rest;
    let size = rest[Neck as usize].distance(rest[Hips as usize]) / 0.40;
    let chest = f.rotation[UpperChest as usize];
    let origin = f.position[UpperChest as usize];
    let local = |p: Vec3| chest.inverse() * (p - origin);
    let armpit = local(f.position[RUpperArm as usize]).y.min(local(f.position[LUpperArm as usize]).y) - 0.06 * size;
    let [side, belt, front, back] = POCKET.map(|v| v * size);
    let least = least_cm / 100.0 * size;
    let length = f.tip.distance(f.grip);
    let handle = f.pommel.distance(f.grip);
    let along = (f.tip - f.grip).normalize_or_zero();
    let steps = ((length + handle) / 0.02).ceil() as usize;
    let (mut inside, mut deepest, mut part) = (0.0f32, 0.0f32, "blade");
    for k in 0..=steps {
        let s = -handle + (length + handle) * k as f32 / steps as f32;
        if s.abs() < 0.06 * size {
            continue;
        }
        let q = local(f.grip + along * s);
        // -z is in front of the chest.
        let depth = [side - q.x.abs(), q.y + belt, armpit - q.y, front + q.z, back - q.z].into_iter().fold(f32::MAX, f32::min);
        if depth > 0.0 {
            inside += (length + handle) / steps as f32;
            if depth > deepest {
                (deepest, part) = (depth, if s < 0.0 { "handle" } else { "blade" });
            }
        }
    }
    (inside >= least).then_some((inside, deepest, part))
}

/// The pocket's half-width, how far below the upper chest joint the belt is, how far in front
/// of and behind the spine it reaches,
/// in metres of the built-in body (the least length inside that counts is the profile's `tuck_cm`). Chosen on the clip a game owner rejected for a sword under
/// the armpit against the three mocap clips and every shipped clip: from 0.15 to 0.19 wide,
/// 0.14 to 0.18 in front and 0.12 to 0.18 long it flags the rejected coil and nothing else.
pub const POCKET: [f32; 4] = [0.17, 0.32, 0.16, 0.15];

/// One cut, from where the tip starts to race to where it has slowed again.
#[derive(Serialize, Clone, Debug)]
pub struct Swing {
    pub t: f32,
    /// The window: frames where the tip moves faster than 30% of its peak around the hit.
    pub from_t: f32,
    pub to_t: f32,
    /// The plane the tip travels in, degrees from level: 0 a level cut, 90 a vertical one.
    pub tilt_deg: f32,
    /// The furthest the tip strays from that plane, as a share of the arc's radius (the tip's
    /// distance from the shoulder).
    pub off_plane: f32,
    /// Where the blade's striking part (two thirds out) is at the hit, cm above the right
    /// shoulder (negative below).
    pub contact_cm: f32,
    /// Largest angle between two blade directions in the window, and the summed turn.
    pub span_deg: f32,
    pub sweep_deg: f32,
    pub peak_tip_mps: f32,
    /// Degrees the tip travels above level through the hit (negative: downward).
    pub rise_deg: f32,
    /// The right hand at the hit, cm above the upper chest joint.
    pub hand_cm: f32,
}

/// Smallest-variance direction of points about their mean: the normal of the plane they lie
/// closest to. Jacobi rotations on the 3x3 scatter matrix.
pub(crate) fn plane_normal(points: &[Vec3]) -> Vec3 {
    let mean = points.iter().copied().sum::<Vec3>() / points.len() as f32;
    let mut a = [[0.0f32; 3]; 3];
    for p in points {
        let d = (*p - mean).to_array();
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += d[i] * d[j];
            }
        }
    }
    let mut v = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..30 {
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-12 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let (c, s) = (1.0 / (t * t + 1.0).sqrt(), t / (t * t + 1.0).sqrt());
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for row in &mut v {
                let (vp, vq) = (row[p], row[q]);
                row[p] = c * vp - s * vq;
                row[q] = s * vp + c * vq;
            }
        }
    }
    let smallest = (0..3).min_by(|&i, &j| a[i][i].total_cmp(&a[j][j])).unwrap_or(0);
    Vec3::new(v[0][smallest], v[1][smallest], v[2][smallest]).normalize_or(Vec3::Y)
}

/// The phases of a cut a frame can be in, as `phases` numbers them.
pub const PHASES: [&str; 5] = ["guard", "windup", "swing", "impact", "follow"];

/// Each frame's phase, read off the tip's speed round every weapon hit: `swing` while the tip
/// races into the blow (over 30% of its peak) up to the hit, `impact` the hit frame and the
/// two after it (the picture the game freezes on), `follow`
/// from there until the tip has slowed and 0.3 s more (zanshin), `windup` the 0.4 s before the
/// swing starts (the top, and a held gather), `guard` everything else.
pub fn phases(clip: &Clip) -> Vec<usize> {
    let n = clip.frames.len();
    let mut phase = vec![0usize; n];
    let fps = FPS as f32;
    for s in swings(clip) {
        let [a, h, b] = [s.from_t, s.t, s.to_t].map(|t| ((t * fps).round() as usize).min(n - 1));
        for p in phase.iter_mut().take(a).skip(a.saturating_sub((0.4 * fps) as usize)) {
            if *p == 0 {
                *p = 1;
            }
        }
        for p in phase.iter_mut().take(h).skip(a) {
            *p = 2;
        }
        for p in phase.iter_mut().take((h + 3).min(n)).skip(h) {
            *p = 3;
        }
        for p in phase.iter_mut().take((b.max(h + 2) + 1 + (0.3 * fps) as usize).min(n)).skip(h + 3) {
            if *p != 3 {
                *p = 4;
            }
        }
    }
    phase
}

/// The cut around each hit the weapon lands.
pub fn swings(clip: &Clip) -> Vec<Swing> {
    use Bone::*;
    let frames = &clip.frames;
    if frames.len() < 4 || matches!(frames[0].kind, Kind::Empty | Kind::Pistol) {
        return Vec::new();
    }
    let last = frames.len() - 1;
    // The tip as the body carries it, with travel over the floor taken out.
    let tip = |i: usize| {
        let hips = frames[i].position[Hips as usize];
        frames[i].tip - Vec3::new(hips.x, 0.0, hips.z)
    };
    let speed = |i: usize| if i == 0 { 0.0 } else { tip(i).distance(tip(i - 1)) * FPS as f32 };
    let along = |f: &Solved| (f.tip - f.grip).normalize_or_zero();
    clip.hits
        .iter()
        .enumerate()
        .filter(|(n, _)| clip.strike(*n) == crate::spec::Strike::Weapon)
        .filter_map(|(_, &hit)| {
            let at = ((hit * FPS as f32).round() as usize).min(last);
            // The tip races into the blow: its fastest moment is before the hit or just after.
            let (lo, hi) = (at.saturating_sub(FPS as usize * 3 / 10).max(1), (at + 2).min(last));
            let peak = (lo..=hi).max_by(|&a, &b| speed(a).total_cmp(&speed(b)))?;
            let top = speed(peak);
            if top < 1.0 {
                return None;
            }
            // Out from the hit itself: a parry whose fastest moment is the coil before it still
            // measures the cut that meets the blow.
            let (mut a, mut b) = (at.max(1), at.max(1));
            while a > 1 && speed(a - 1) > 0.3 * top {
                a -= 1;
            }
            while b < last && speed(b + 1) > 0.3 * top {
                b += 1;
            }
            a = a.saturating_sub(1);
            let points: Vec<Vec3> = (a..=b).map(tip).collect();
            let normal = plane_normal(&points);
            let mean = points.iter().copied().sum::<Vec3>() / points.len() as f32;
            let shoulder = |i: usize| {
                let hips = frames[i].position[Hips as usize];
                frames[i].position[RUpperArm as usize] - Vec3::new(hips.x, 0.0, hips.z)
            };
            let radius = (a..=b).map(|i| tip(i).distance(shoulder(i))).sum::<f32>() / points.len() as f32;
            let off = points.iter().map(|p| (*p - mean).dot(normal).abs()).fold(0.0, f32::max);
            let mut span = 0.0f32;
            for i in a..=b {
                for j in i..=b {
                    span = span.max(along(&frames[i]).angle_between(along(&frames[j])).to_degrees());
                }
            }
            let sweep: f32 = (a + 1..=b).map(|i| along(&frames[i - 1]).angle_between(along(&frames[i])).to_degrees()).sum();
            let f = &frames[at];
            let strike = f.grip.lerp(f.tip, 2.0 / 3.0);
            let travel = tip((at + 1).min(last)) - tip(at.saturating_sub(1));
            let rise = (travel.y / travel.length().max(1e-6)).clamp(-1.0, 1.0).asin().to_degrees();
            let r = |v: f32, k: f32| (v * k).round() / k;
            Some(Swing {
                t: hit,
                from_t: r(a as f32 / FPS as f32, 1000.0),
                to_t: r(b as f32 / FPS as f32, 1000.0),
                tilt_deg: normal.y.abs().clamp(0.0, 1.0).acos().to_degrees().round(),
                off_plane: r(off / radius.max(0.1), 100.0),
                contact_cm: ((strike.y - f.position[RUpperArm as usize].y) * 100.0).round(),
                span_deg: span.round(),
                sweep_deg: sweep.round(),
                peak_tip_mps: r(top, 10.0),
                rise_deg: rise.round(),
                hand_cm: ((f.position[RHand as usize].y - f.position[UpperChest as usize].y) * 100.0).round(),
            })
        })
        .collect()
}

/// Which way a bone faces seen from above, degrees, positive turned to the right.
fn yaw(q: Quat) -> f32 {
    let f = q * Vec3::NEG_Z;
    f.x.atan2(-f.z).to_degrees()
}

/// Angles made continuous across the half turn.
fn unwrap(values: impl Iterator<Item = f32>) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::new();
    for v in values {
        let next = match out.last() {
            Some(&prev) => prev + (v - prev + 540.0).rem_euclid(360.0) - 180.0,
            None => v,
        };
        out.push(next);
    }
    out
}

/// Whole-clip numbers for putting a clip beside a reference.
#[derive(Serialize)]
pub struct Measures {
    pub name: String,
    pub seconds: f32,
    /// The lowest the pelvis goes below its standing height, and below where the clip starts.
    pub hips_below_standing_cm: f32,
    pub hip_drop_in_clip_cm: f32,
    /// The widest the ankles get apart seen from above, and how much wider than at the start.
    pub stance_max_m: f32,
    pub stance_gain_m: f32,
    /// How far the chest and the pelvis face round over the clip, degrees.
    pub chest_yaw_range: f32,
    pub hips_yaw_range: f32,
    /// The chest's facing less the pelvis's: its range and its largest size.
    pub twist_range: f32,
    pub twist_max: f32,
    pub peak_tip_mps: f32,
    /// Blade against forearm, and the wrist's deviation, 5th/50th/95th percentile.
    pub grip_deg: [f32; 3],
    pub wrist_deviation_deg: [f32; 3],
    /// Frames with the weapon in the pocket between the arm and the trunk.
    pub tucked_frames: usize,
    pub swings: Vec<Swing>,
}

pub fn measures(clip: &Clip) -> Measures {
    use Bone::*;
    let frames = &clip.frames;
    let rest = &clip.skeleton.rest;
    let hips: Vec<f32> = frames.iter().map(|f| f.position[Hips as usize].y).collect();
    let low = hips.iter().copied().fold(f32::MAX, f32::min);
    let stance: Vec<f32> = frames
        .iter()
        .map(|f| {
            let d = f.position[LFoot as usize] - f.position[RFoot as usize];
            d.x.hypot(d.z)
        })
        .collect();
    let chest = unwrap(frames.iter().map(|f| yaw(f.rotation[UpperChest as usize])));
    let pelvis = unwrap(frames.iter().map(|f| yaw(f.rotation[Hips as usize])));
    let twist: Vec<f32> = chest.iter().zip(&pelvis).map(|(c, h)| c - h).collect();
    let range = |v: &[f32]| v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min);
    let tip = (1..frames.len()).map(|i| frames[i].tip.distance(frames[i - 1].tip) * FPS as f32).fold(0.0, f32::max);
    let grips: Vec<(f32, Vec3)> = frames.iter().filter_map(grip).collect();
    let r = |v: f32, k: f32| (v * k).round() / k;
    Measures {
        name: clip.name.clone(),
        seconds: r((frames.len() - 1) as f32 / FPS as f32, 1000.0),
        hips_below_standing_cm: r((rest[Hips as usize].y - low) * 100.0, 10.0),
        hip_drop_in_clip_cm: r((hips[0] - low) * 100.0, 10.0),
        stance_max_m: r(stance.iter().copied().fold(0.0, f32::max), 100.0),
        stance_gain_m: r(stance.iter().copied().fold(0.0, f32::max) - stance[0], 100.0),
        chest_yaw_range: range(&chest).round(),
        hips_yaw_range: range(&pelvis).round(),
        twist_range: range(&twist).round(),
        twist_max: twist.iter().map(|t| t.abs()).fold(0.0, f32::max).round(),
        peak_tip_mps: r(tip, 10.0),
        grip_deg: percentiles(&grips.iter().map(|g| g.0).collect::<Vec<_>>()).map(f32::round),
        wrist_deviation_deg: percentiles(&grips.iter().map(|g| g.1.y).collect::<Vec<_>>()).map(f32::round),
        tucked_frames: frames.iter().filter(|f| tucked(f, &clip.skeleton, clip.profile.tuck_cm).is_some()).count(),
        swings: swings(clip),
    }
}

/// Two clips' measures side by side: `[this, reference]` per number, the swings paired by order.
pub fn compare(a: &Clip, reference: &Clip) -> serde_json::Value {
    let (x, y) = (measures(a), measures(reference));
    let (vx, vy) = (serde_json::to_value(&x).unwrap_or_default(), serde_json::to_value(&y).unwrap_or_default());
    let mut rows = serde_json::Map::new();
    if let (Some(mx), Some(my)) = (vx.as_object(), vy.as_object()) {
        for (key, value) in mx {
            if key == "swings" {
                continue;
            }
            rows.insert(key.clone(), serde_json::json!([value, my.get(key)]));
        }
    }
    let swings: Vec<serde_json::Value> = (0..x.swings.len().max(y.swings.len()))
        .map(|i| {
            let (sx, sy) = (x.swings.get(i).map(serde_json::to_value), y.swings.get(i).map(serde_json::to_value));
            let (sx, sy) = (sx.and_then(Result::ok), sy.and_then(Result::ok));
            let mut row = serde_json::Map::new();
            for key in sx.as_ref().or(sy.as_ref()).and_then(|v| v.as_object()).map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() {
                let get = |v: &Option<serde_json::Value>| v.as_ref().and_then(|v| v.get(&key).cloned());
                row.insert(key.clone(), serde_json::json!([get(&sx), get(&sy)]));
            }
            serde_json::Value::Object(row)
        })
        .collect();
    rows.insert("swings".into(), serde_json::Value::Array(swings));
    serde_json::Value::Object(rows)
}

#[cfg(test)]
mod round_trip {
    use crate::skeleton::Skeleton;

    /// The issue codes of a shipped motion as compiled, and of its clip.json read back.
    fn both(motion: &str) -> (Vec<&'static str>, Vec<&'static str>, String) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/{motion}.toml"));
        let skeleton = Skeleton::default();
        let clip = crate::load(&path, &skeleton, &[]).unwrap().clip;
        let text = crate::compile::export(&clip, &skeleton).to_string();
        let back = super::import(&text, &skeleton, None).unwrap();
        let codes = |c: &crate::compile::Clip| {
            let mut v: Vec<_> = crate::check::check(c, None).issues.iter().filter(|i| i.level != "hint").map(|i| i.code).collect();
            v.sort();
            v.dedup();
            v
        };
        (codes(&clip), codes(&back), text)
    }

    #[test]
    fn a_clip_read_back_keeps_its_wind_up_float_and_air() {
        // The three the read-back used to add: a parry judged as if wound up, a float or a jump
        // as if standing on the floor.
        for motion in ["anime/study/parry", "anime/float/palm_blast", "anime/air/double_jump"] {
            let (made, back, text) = both(motion);
            for code in ["stiff_hit", "arms_only", "chain_reversed", "weak_impact", "foot_slide"] {
                assert!(!back.contains(&code) || made.contains(&code), "{motion}: {code} only when read back ({made:?} vs {back:?})");
            }
            assert!(super::assumed(&text).is_empty(), "{motion}");
        }
        assert_eq!(super::assumed(r#"{"rotations": []}"#).len(), 4);
    }
}
