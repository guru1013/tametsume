//! Numbers that catch what a reviewer would otherwise have to spot by eye.

use crate::compile::{Clip, FPS};
use crate::skeleton::Bone;
use crate::solve::Solved;
use crate::pose::Pose;
use crate::spec::Kind;
use glam::{Quat, Vec2, Vec3};
use serde::Serialize;

#[derive(Serialize, Debug)]
pub struct Issue {
    pub level: &'static str,
    pub code: &'static str,
    pub t: f32,
    pub message: String,
}

#[derive(Serialize)]
pub struct Stance {
    pub t: f32,
    pub feet_cm: f32,
    pub knees_cm: f32,
}

/// The one frame a planted foot moved furthest along the floor.
#[derive(Serialize)]
pub struct SlideWorst {
    pub foot: &'static str,
    /// How far it moved in that one frame, centimetres.
    pub cm: f32,
    pub t: f32,
}

#[derive(Serialize)]
pub struct Report {
    /// The body file used for thickness and mass, if the character had one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<crate::volumes::Volumes>,
    pub name: String,
    pub seconds: f32,
    pub hit_at: Vec<f32>,
    pub peak_tip_speed_mps: f32,
    pub peak_tip_speed_at: f32,
    /// Smallest gap between the blade and her own head, body or legs (cm).
    pub blade_clearance_cm: f32,
    /// Deepest the handle end goes into the body past the clothes, centimetres (0 when it
    /// stays clear); `handle_in_body` over 3.
    pub handle_depth_cm: f32,
    pub foot_slide_cm: f32,
    /// The worst single frame of slide: a total under the limit can still hide one skid the
    /// eye catches, and a total over it may be many small creeps or one jump.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub foot_slide_worst: Option<SlideWorst>,
    pub max_overreach_cm: f32,
    pub max_wrist_bend_deg: f32,
    /// How big the biggest pose looks from a high game camera (m^2 on screen, averaged over
    /// three facings), with the weapon and without it. Bigger reads better at a distance.
    pub silhouette_m2: f32,
    pub body_silhouette_m2: f32,
    /// How far the chest and the hips turn around the hit that turns them most, in degrees.
    /// Reported, not judged: professional full cuts turn 156-180 and 80-149, jabs far less.
    pub swing_turn_deg: Option<[f32; 2]>,
    /// Percent of the body's weight over the left foot at each hit, the rest over the right:
    /// where the centre of mass falls between the two. Reported, not judged.
    /// How far apart the ankles and the knees are, seen from above: on the first frame, then
    /// at each hit.
    pub stance: Vec<Stance>,
    pub weight_on_left_at_hit: Vec<u8>,
    /// Per hit: the order the body's parts reach top speed and the posture at the blow.
    pub chain: Vec<Chain>,
    /// Per hit: how the blow is staged, its 溜め against its release.
    pub staging: Vec<Staging>,
    /// Per blow met and thrown back (`brace` keys): each stretch from contact to recovery.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub brace: Vec<BraceReport>,
    /// With `[physics]`: what the motors were asked, as multiples of what they have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub load: Option<crate::physics::Load>,
    /// Largest joint jump from the previous attack's cancel frame to this one's start (cm).
    pub seam_cm: Option<f32>,
    /// With `windup = false`: how far the weapon's tip (or the striking hand) is from where
    /// it started, 0.1 s in, in cm. A parry that has not travelled has not met anything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub early_travel_cm: Option<f32>,
    /// Pistol only, per hit: where the bullet leaves and the way the barrel points, so the
    /// game can fire from the muzzle along the barrel.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shots: Vec<Shot>,
    /// Per hit: how hard the blow lands, for the game to scale hit-stop, shake and knockback.
    pub impact: Vec<Impact>,
    /// Held weapons only: how it sits in the hand (`grip_off`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grip: Option<Grip>,
    /// Per hit the weapon lands: the plane, height and arc of the cut (`swing_scoop`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub swings: Vec<crate::measure::Swing>,
    /// Frames with the weapon in the pocket between the arm and the trunk (`blade_tucked`).
    pub tucked_frames: usize,
    /// Swords: how far the edge is off the way the tip travels, on every cutting frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge: Option<EdgeReport>,
    pub issues: Vec<Issue>,
    /// What this report did not judge: checks switched off and why, checks run over part of
    /// the clip, and what no check of one clip can see.
    pub coverage: crate::coverage::Coverage,
}

#[derive(Serialize)]
pub struct Impact {
    pub t: f32,
    /// The striking end's speed over the last frames before the hit, m/s.
    pub speed_mps: f32,
    /// Weapon mass times that speed, kg m/s. Anime timing is faster than life, so compare
    /// blows within one set of motions (to scale hit-stop, shake or knockback between them),
    /// not with physical measurements.
    pub momentum: f32,
}

/// Where the blow lands from in this frame: the weapon's tip, or the hand or foot named.
fn striking(f: &Solved, strike: crate::spec::Strike) -> Vec3 {
    use crate::spec::Strike;
    match strike {
        Strike::Weapon => f.tip,
        Strike::LeftHand => f.position[Bone::LHand as usize],
        Strike::RightHand => f.position[Bone::RHand as usize],
        Strike::LeftFoot => f.position[Bone::LToe as usize],
        Strike::RightFoot => f.position[Bone::RToe as usize],
    }
}

fn impacts(clip: &Clip) -> Vec<Impact> {
    let frames = &clip.frames;
    clip.hits
        .iter()
        .enumerate()
        .filter_map(|(n, &t)| {
            let i = ((t * FPS as f32).round() as usize).min(frames.len() - 1);
            let at = |f: &Solved| striking(f, clip.strike(n));
            (i >= 2).then(|| {
                let speed = at(&frames[i]).distance(at(&frames[i - 2])) * FPS as f32 / 2.0;
                let r = |v: f32| (v * 10.0).round() / 10.0;
                Impact { t, speed_mps: r(speed), momentum: r(clip.weapon_mass * speed) }
            })
        })
        .collect()
}

#[derive(Serialize)]
pub struct Shot {
    pub t: f32,
    /// The muzzle, m, `[right, up, forward]` from the point between the feet at rest.
    pub muzzle: [f32; 3],
    /// Unit direction of the barrel.
    pub barrel: [f32; 3],
    /// Degrees the barrel points left (negative) or right of `fires`, and above it.
    pub off_deg: [f32; 2],
}

/// The barrel at each hit, measured against where the game sends the shot.
fn shots(clip: &Clip) -> Vec<Shot> {
    let frames = &clip.frames;
    if frames.is_empty() || frames[0].kind != Kind::Pistol {
        return Vec::new();
    }
    let round = |v: Vec3, k: f32| [v.x, v.y, v.z].map(|c| (c * k).round() / k);
    clip.hits
        .iter()
        .map(|&t| {
            let f = &frames[((t * FPS as f32).round() as usize).min(frames.len() - 1)];
            // Solved frames face -Z; the file and the report face +Z.
            let authored = |v: Vec3| Vec3::new(v.x, v.y, -v.z);
            let barrel = authored((f.tip - f.grip).normalize_or(Vec3::NEG_Z));
            let heading = |v: Vec3| v.x.atan2(v.z);
            let pitch = |v: Vec3| v.y.clamp(-1.0, 1.0).asin();
            let i = ((t * FPS as f32).round() as usize).min(frames.len() - 1);
            let fires = clip.fires.unwrap_or_else(|| authored(clip.poses[i].blade).normalize_or(Vec3::Z));
            let mut yaw = (heading(barrel) - heading(fires)).to_degrees();
            yaw = (yaw + 540.0).rem_euclid(360.0) - 180.0;
            let up = (pitch(barrel) - pitch(fires)).to_degrees();
            Shot { t, muzzle: round(authored(f.tip), 1000.0), barrel: round(barrel, 1000.0), off_deg: [yaw.round(), up.round()] }
        })
        .collect()
}

pub(crate) fn segment_distance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    // Sampled: plenty for a centimetre-level report on short segments.
    let mut best = f32::MAX;
    for i in 0..=24 {
        let a = p1.lerp(q1, i as f32 / 24.0);
        let d = q2 - p2;
        let t = if d.length_squared() > 1e-8 {
            ((a - p2).dot(d) / d.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        best = best.min(a.distance(p2 + d * t));
    }
    best
}

/// Largest distance any joint or the blade jumps between two frames.
fn jump(a: &Solved, b: &Solved) -> f32 {
    let joints = a.position.iter().zip(&b.position).map(|(a, b)| a.distance(*b));
    joints.fold(a.tip.distance(b.tip), f32::max)
}

/// How far the last frame lies from the first frame of the motion the game plays next,
/// with ground travel taken out: the game carries the body to where the step ended.
pub fn handover(clip: &Clip, next: &Clip) -> Option<Issue> {
    let (a, b) = (clip.frames.last()?, next.frames.first()?);
    let mut shift = a.position[0] - b.position[0];
    shift.y = 0.0;
    let joints = a.position.iter().zip(&b.position).map(|(p, q)| (p.distance(*q + shift), true));
    // The weapon by its turn, not its tip: the hand that holds it is a joint above, and a tip
    // a metre out moves 3 cm when the blade turns under 2 degrees, which the settling of the
    // blade's drag after the last key gives even when that key is the next motion's first
    // pose. 4 degrees is the same 3 cm at a 45 cm reach, as for the joints.
    let along = |f: &Solved| (f.tip - f.grip).normalize_or_zero();
    let turned = along(a).angle_between(along(b)).to_degrees();
    let blade = if turned.is_finite() && turned > 4.0 { a.tip.distance(b.tip + shift) } else { 0.0 };
    let (worst, body) = joints
        .chain([(blade, false)])
        .fold((0.0f32, true), |m, j| if j.0 > m.0 { j } else { m });
    let cm = worst * 100.0;
    (cm > 3.0).then(|| Issue {
        level: "warning",
        code: "end_gap",
        t: ((clip.frames.len() - 1) as f32 / FPS as f32 * 1000.0).round() / 1000.0,
        message: format!(
            "the last frame is {cm:.0} cm from the first frame of `{}` (worst: {}), so the game pops when it switches; end on that motion's first pose, or key it as the last key",
            next.name,
            if body { "a joint" } else { "the weapon tip" }
        ),
    })
}

/// Area of the convex outline around the points.
fn hull_area(mut points: Vec<Vec2>) -> f32 {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y)));
    let half = |points: &mut dyn Iterator<Item = &Vec2>| {
        let mut out: Vec<Vec2> = Vec::new();
        for &p in points {
            while out.len() > 1 && (out[out.len() - 1] - out[out.len() - 2]).perp_dot(p - out[out.len() - 2]) <= 0.0 {
                out.pop();
            }
            out.push(p);
        }
        out.pop();
        out
    };
    let mut outline = half(&mut points.iter());
    outline.extend(half(&mut points.iter().rev()));
    let n = outline.len();
    (0..n).map(|i| outline[i].perp_dot(outline[(i + 1) % n])).sum::<f32>().abs() * 0.5
}

/// On-screen size of one frame: a camera 36 degrees above, the character facing across the
/// screen, toward it and away from it.
fn silhouette(f: &Solved, weapon: bool) -> f32 {
    use Bone::*;
    let mut points: Vec<Vec3> = [Hips, Head, LHand, RHand, LLowerArm, RLowerArm, LFoot, RFoot, LLowerLeg, RLowerLeg]
        .map(|b| f.position[b as usize])
        .into();
    if weapon {
        points.push(f.tip);
        points.extend(f.off.map(|o| o[1]));
    }
    let (sin, cos) = 36f32.to_radians().sin_cos();
    [90f32, 25.0, 155.0]
        .iter()
        .map(|heading| {
            let turn = Quat::from_rotation_y((heading + 180.0).to_radians());
            let flat = points.iter().map(|&p| {
                let q = turn * p;
                Vec2::new(q.x, q.y * cos - q.z * sin)
            });
            hull_area(flat.collect())
        })
        .sum::<f32>()
        / 3.0
}

/// How much of the weapon's length that camera sees, when attacking toward `heading`.
fn shown(f: &Solved, heading: f32) -> f32 {
    let (sin, cos) = 36f32.to_radians().sin_cos();
    let q = Quat::from_rotation_y((heading + 180.0).to_radians()) * (f.tip - f.grip).normalize_or(Vec3::Y);
    Vec2::new(q.x, q.y * cos - q.z * sin).length()
}

/// Degrees between the sword's edge and the way its tip travels around a hit, averaged over
/// the fastest part of the swing, with the time it is fastest. Professional sword clips
/// measure 6 to 13.
pub(crate) fn edge_off(frames: &[Solved], hit: f32) -> Option<(f32, f32)> {
    edge_off_with(frames, hit, |f| f.edge)
}

/// The edge as it would face with the wrist straight: the hand turned back onto the forearm.
/// Whatever the edge still leads by then, the arm and the body did, not the wrist.
fn neutral_edge(f: &Solved) -> Vec3 {
    use Bone::*;
    f.rotation[RLowerArm as usize] * f.rotation[RHand as usize].inverse() * f.edge
}

fn edge_off_with(frames: &[Solved], hit: f32, edge_of: impl Fn(&Solved) -> Vec3) -> Option<(f32, f32)> {
    let at = (hit * FPS as f32).round() as usize;
    let swing: Vec<(f32, f32, usize)> = (at.saturating_sub(6).max(1)..=(at + 3).min(frames.len() - 1))
        .filter_map(|i| {
            let f = &frames[i];
            let blade = (f.tip - f.grip).normalize_or_zero();
            let travel = f.tip - frames[i - 1].tip;
            let across = travel - blade * travel.dot(blade);
            // A thrust has no edge to lead with.
            if across.length() < 0.6 * travel.length() || travel.length() * (FPS as f32) < 8.0 {
                return None;
            }
            let edge = edge_of(f);
            let edge = edge - blade * edge.dot(blade);
            Some((travel.length(), edge.angle_between(across).to_degrees(), i))
        })
        .collect();
    let fastest = swing.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))?;
    let (sum, weight) = swing
        .iter()
        .filter(|s| s.0 >= 0.6 * fastest.0)
        .fold((0.0, 0.0), |(sum, weight), s| (sum + s.0 * s.1, weight + s.0));
    Some((sum / weight, fastest.2 as f32 / FPS as f32))
}

/// The edge on the cutting frames of a clip.
#[derive(Serialize)]
pub struct EdgeReport {
    /// [frame, degrees the edge is off the tip's travel across the blade, phase index].
    pub per_frame: Vec<[i16; 3]>,
    /// Per cutting phase: [frames, 5th, 50th and 95th percentile, largest].
    pub by_phase: std::collections::BTreeMap<String, [f32; 5]>,
}

/// The cutting frames of a sword clip and how far the edge is off the travel on each:
/// (frame, degrees, phase). Cutting: the `swing`, `impact` and `follow` frames where the tip
/// moves faster than `CUTTING_MPS` across the blade. A frame the eye sees the blade sweep
/// sideways on is judged whatever the swing does next (a recoil included); a tip moving along
/// the blade (a thrust, a pull straight back) has no edge to lead with.
pub(crate) fn edge_frames(clip: &Clip, phase: &[usize]) -> Vec<(usize, f32, usize)> {
    edge_judged(clip, phase).into_iter().filter_map(|(i, e, p)| e.ok().map(|e| (i, e, p))).collect()
}

/// Tip speed, m/s with the body's travel over the floor taken out, from which a frame cuts:
/// the speed `flat_cut` has always counted from. Absolute, not a share of the peak: under
/// tsume the crossing peaks at 100+ m/s in one frame and a share of that would drop the frames
/// either side of it, which are on screen.
const CUTTING_MPS: f32 = 8.0;

/// Every frame of a cutting phase: the degrees, or why it is not a cutting frame.
fn edge_judged(clip: &Clip, phase: &[usize]) -> Vec<(usize, Result<f32, &'static str>, usize)> {
    let frames = &clip.frames;
    if frames.len() < 2 || !matches!(frames[0].kind, Kind::Sword | Kind::Dual) {
        return Vec::new();
    }
    let tip = |i: usize| {
        let hips = frames[i].position[Bone::Hips as usize];
        frames[i].tip - Vec3::new(hips.x, 0.0, hips.z)
    };
    let mut out = Vec::new();
    for i in 1..frames.len() {
        let p = phase.get(i).copied().unwrap_or(0);
        if !(2..=4).contains(&p) {
            continue;
        }
        let f = &frames[i];
        let blade = (f.tip - f.grip).normalize_or_zero();
        let travel = tip(i) - tip(i - 1);
        let across = travel - blade * travel.dot(blade);
        let judged = if across.length() * (FPS as f32) < CUTTING_MPS {
            Err("SLOW")
        } else if across.length() < 0.6 * travel.length() {
            Err("ALONG")
        } else {
            let edge = f.edge - blade * f.edge.dot(blade);
            Ok(edge.angle_between(across).to_degrees())
        };
        out.push((i, judged, p));
    }
    out
}

/// For `look --edge`: the frame, its phase, and how far the edge is off the travel there, or
/// that it is not a cutting frame.
pub fn edge_label(clip: &Clip, frame: usize) -> String {
    let phase = crate::measure::phases(clip);
    let frame = frame.min(clip.frames.len() - 1);
    let name = crate::measure::PHASES[phase[frame]].to_uppercase();
    let hit = if clip.hits.iter().any(|&t| (t * FPS as f32).round() as usize == frame) { " HIT" } else { "" };
    let said = match edge_judged(clip, &phase).into_iter().find(|e| e.0 == frame) {
        Some((_, Ok(deg), p)) => {
            let key = if !hit.is_empty() { "hit" } else if p == 2 { "swing" } else { "after" };
            let over = clip.profile.edge.get(key).is_some_and(|l| deg > *l) || deg > 90.0;
            format!("EDGE {deg:.0}{}", if over { " TRAILS" } else { "" })
        }
        Some((_, Err(why), _)) => format!("NOT CUTTING: {why}"),
        None => "NOT CUTTING".into(),
    };
    format!("F{frame}{hit} {name} / {said}")
}

/// The weapon in the hand, every frame: degrees between the forearm and the blade, and the
/// wrist's sideways bend (negative toward the little finger), with their 5th, 50th and 95th
/// percentiles. Sword mocap: 45 / 78 / 108 and -48 / -12 / 18.
#[derive(Serialize)]
pub struct Grip {
    pub blade_forearm_deg: [f32; 3],
    pub wrist_deviation_deg: [f32; 3],
    /// Per frame: angle, deviation, and the phase (its index in `measure::PHASES`).
    pub per_frame: Vec<[i16; 3]>,
    /// The 5th, 50th and 95th percentiles in each phase of the cut.
    pub by_phase: std::collections::BTreeMap<String, PhaseGrip>,
}

#[derive(Serialize, Debug, Clone)]
pub struct PhaseGrip {
    pub frames: usize,
    pub angle: [f32; 3],
    pub deviation: [f32; 3],
}

/// Whether a shoulder jump is mostly roll: the upper arm points much where it did.
fn rolled_over(frames: &[Solved], v: &crate::limits::Violation) -> bool {
    use Bone::*;
    let [upper, lower] = match v.joint.as_str() {
        "left shoulder speed" => [LUpperArm, LLowerArm],
        "right shoulder speed" => [RUpperArm, RLowerArm],
        _ => return false,
    };
    let along = |f: &Solved| {
        f.rotation[UpperChest as usize].inverse() * (f.position[lower as usize] - f.position[upper as usize])
    };
    let before = &frames[v.frame.saturating_sub(1)];
    along(before).angle_between(along(&frames[v.frame])).to_degrees() < v.angle * 0.4
}

/// Where the centre of mass falls from the right foot (0) to the left (1), seen from above.
fn left_share(f: &Solved) -> f32 {
    use Bone::*;
    let p = |b: Bone| f.position[b as usize];
    // Rough shares of body weight by segment.
    let mut parts = vec![(Head, Head, 8.0), (Hips, UpperChest, 30.0), (UpperChest, Neck, 20.0)];
    for [upper, lower, hand, thigh, shin, foot] in [
        [LUpperArm, LLowerArm, LHand, LUpperLeg, LLowerLeg, LFoot],
        [RUpperArm, RLowerArm, RHand, RUpperLeg, RLowerLeg, RFoot],
    ] {
        parts.extend([(upper, lower, 2.7), (lower, hand, 2.2), (thigh, shin, 10.0), (shin, foot, 6.0)]);
    }
    let total: f32 = parts.iter().map(|p| p.2).sum();
    let centre = parts.iter().map(|&(a, b, w)| (p(a) + p(b)) * 0.5 * (w / total)).sum::<Vec3>();
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    // The middle of each sole, between the ankle and the ball.
    let left = flat((p(LFoot) + p(LToe)) * 0.5);
    let right = flat((p(RFoot) + p(RToe)) * 0.5);
    let across = left - right;
    ((flat(centre) - right).dot(across) / across.length_squared().max(1e-4)).clamp(0.0, 1.0)
}

/// The largest turn between any two frames of the strike: 0.2 s before the hit to 0.13 s after.
fn swing_turn(clip: &Clip, bone: Bone) -> Option<f32> {
    let last = clip.frames.len() - 1;
    clip.hits
        .iter()
        .map(|&hit| {
            let at = (hit * FPS as f32).round() as usize;
            let turns: Vec<Quat> = clip.frames[at.saturating_sub(12).min(last)..=(at + 8).min(last)]
                .iter()
                .map(|f| f.rotation[bone as usize])
                .collect();
            turns
                .iter()
                .flat_map(|a| turns.iter().map(move |b| a.angle_between(*b).to_degrees()))
                .fold(0.0, f32::max)
        })
        .reduce(f32::max)
}

/// How a blow is staged: the gathered pose before it (溜め, the frame the body is most compact
/// in the half second before the hit) against the hit itself.
#[derive(Serialize, Clone)]
pub struct Staging {
    pub t: f32,
    /// When the gathered pose is.
    pub gather_t: f32,
    /// Degrees the trunk (pelvis to neck) leans from upright: gathered, then at the hit.
    pub lean_deg: [f32; 2],
    /// The body's longest reach, foot to hand or weapon tip, in metres: gathered, then at the hit.
    pub extent_m: [f32; 2],
    /// Frames the body holds nearly still just before the burst.
    pub held_frames: u32,
    /// How far the spine curves (pelvis up against upper chest up), gathered and at the hit.
    pub bend_deg: [f32; 2],
    /// Whether the curve reverses between the gather and the hit: a coil away that whips through.
    pub bend_flips: bool,
    /// The line of action through the legs: degrees the line from the head to the pelvis bends
    /// against the line from the pelvis to the far foot (0 is one straight line from the head
    /// to that heel), gathered and at the hit.
    pub line_deg: [f32; 2],
    /// Shoulder line against hip line, gathered and at the hit: `[twist, tilt]` in degrees.
    /// Twist is how far the shoulders are turned past the hips seen from above (positive to the
    /// right); tilt is how much more one line slopes out of level than the other (contrapposto).
    pub contrapposto_deg: [[f32; 2]; 2],
    /// How far the pelvis is below standing, as a fraction of the leg's length, gathered and
    /// at the hit. Off the ground the game moves the body, so it says little there.
    pub hip_drop: [f32; 2],
}

/// Degrees the line from the head through the pelvis bends on its way to the foot furthest
/// from the head: 0 when head, pelvis and that foot are in one line.
pub fn line_of_action(f: &Solved) -> f32 {
    use Bone::*;
    let [head, hips] = [Head, Hips].map(|b| f.position[b as usize]);
    let foot = [LFoot, RFoot]
        .map(|b| f.position[b as usize])
        .into_iter()
        .max_by(|a, b| a.distance(head).total_cmp(&b.distance(head)))
        .unwrap_or(hips);
    (hips - head).angle_between(foot - hips).to_degrees()
}

/// `[twist, tilt]` of the shoulder line against the hip line, in degrees. Twist is signed
/// (positive: shoulders turned further right than the hips, seen from above); tilt is how far
/// the slopes of the two lines out of level differ, unsigned: shoulders dropping one way while
/// the hips drop the other (contrapposto), or one line tipped while the other stays level.
pub fn contrapposto(f: &Solved) -> [f32; 2] {
    use Bone::*;
    let line = |l: Bone, r: Bone| f.position[r as usize] - f.position[l as usize];
    let (shoulders, hips) = (line(LUpperArm, RUpperArm), line(LUpperLeg, RUpperLeg));
    let flat = |v: Vec3| Vec2::new(v.x, v.z);
    // In (x, z) the angle from the hip line to the shoulder line is positive when the chest
    // is turned further right than the pelvis (`chest_turn` yaw positive).
    let twist = flat(hips).angle_to(flat(shoulders)).to_degrees();
    // Slope of each line out of the floor plane, so a body bent forward does not read as tilt.
    let slope = |v: Vec3| (v.y / v.length().max(1e-6)).clamp(-1.0, 1.0).asin().to_degrees();
    [twist, (slope(shoulders) - slope(hips)).abs()]
}

fn staging(clip: &Clip) -> Vec<Staging> {
    use Bone::*;
    let frames = &clip.frames;
    let points = |f: &Solved| {
        let mut p: Vec<Vec3> = [Head, LHand, RHand, LFoot, RFoot, Hips].map(|b| f.position[b as usize]).into();
        if f.kind != Kind::Empty {
            p.push(f.tip);
        }
        p
    };
    // How far the limb ends reach from the pelvis on average. Head to foot is the body's height
    // in any pose, so the widest span says little; the spread of the ends is what opens and closes.
    let extent = |f: &Solved| {
        let hips = f.position[Hips as usize];
        let mut ends: Vec<Vec3> = [LHand, RHand, LFoot, RFoot].map(|b| f.position[b as usize]).into();
        if f.kind != Kind::Empty {
            ends.push(f.tip);
        }
        ends.iter().map(|p| p.distance(hips)).sum::<f32>() / ends.len() as f32
    };
    // The spine's curve as an axis scaled by its angle: pelvis up turned onto upper chest up.
    let bend = |f: &Solved| {
        // Measured from the pelvis, so that turning the hips round between the gather and the
        // hit does not swing the axis and hide a curve that reverses.
        let hips = f.rotation[Hips as usize];
        let b = hips.inverse() * (f.rotation[UpperChest as usize] * Vec3::Y);
        Vec3::Y.cross(b).normalize_or_zero() * Vec3::Y.angle_between(b)
    };
    let lean = |f: &Solved| (f.position[Neck as usize] - f.position[Hips as usize]).angle_between(Vec3::Y).to_degrees();
    let rest = &clip.skeleton.rest;
    let leg = rest[LUpperLeg as usize].distance(rest[LFoot as usize]).max(0.1);
    let drop = |f: &Solved| (rest[Hips as usize].y - f.position[Hips as usize].y) / leg;
    clip.hits
        .iter()
        .filter_map(|&hit| {
            let at = ((hit * FPS as f32).round() as usize).min(frames.len().checked_sub(1)?);
            let from = at.saturating_sub(FPS as usize / 2);
            // Still: no body point moves more than 8 mm in a frame.
            let still = |i: usize| {
                i > 0 && points(&frames[i]).iter().zip(points(&frames[i - 1])).all(|(a, b)| a.distance(b) < 0.008)
            };
            let burst = (from..at).rev().find(|&i| still(i)).unwrap_or(at);
            let held = (from..=burst).rev().take_while(|&i| still(i)).count() as u32;
            // The gather is the held pose the burst leaves from. With no hold, the key the blow
            // starts from: not the idle before it, compact too but not a pose the attack shows,
            // and not a key passed through on the way (a dash before a lunging cut).
            let gather = if held >= 3 {
                burst
            } else {
                let key = clip.key_times.iter().rev().find(|&&k| k < hit - 0.02).copied()?;
                ((key * FPS as f32).round() as usize).min(at)
            };
            let round = |v: f32, k: f32| (v * k).round() / k;
            Some(Staging {
                t: hit,
                gather_t: round(gather as f32 / FPS as f32, 1000.0),
                lean_deg: [lean(&frames[gather]).round(), lean(&frames[at]).round()],
                extent_m: [round(extent(&frames[gather]), 100.0), round(extent(&frames[at]), 100.0)],
                held_frames: held,
                bend_deg: [bend(&frames[gather]).length().to_degrees().round(), bend(&frames[at]).length().to_degrees().round()],
                bend_flips: bend(&frames[gather]).dot(bend(&frames[at])) < 0.0,
                line_deg: [line_of_action(&frames[gather]).round(), line_of_action(&frames[at]).round()],
                contrapposto_deg: [gather, at].map(|i| contrapposto(&frames[i]).map(f32::round)),
                hip_drop: [gather, at].map(|i| round(drop(&frames[i]), 100.0)),
            })
        })
        .collect()
}

/// How the whole body delivers one blow: the order in which the parts reach their top speed,
/// and whether the posture at the hit can push along the swing.
#[derive(Serialize, Clone)]
pub struct Chain {
    pub t: f32,
    /// Milliseconds from the hit to the hand's fastest moment, which the peaks are timed from.
    pub fastest_ms: i32,
    /// Milliseconds from the hand's fastest moment at which the hips, chest, upper arm, forearm
    /// and weapon turn fastest, over the downswing (from where the weapon turns round, at most
    /// 0.3 s before the hit, to 0.1 s after the hand's fastest moment). A blow thrown by the whole body
    /// peaks in that order, each a little later: pelvis, thorax, arm, then club, bat or racket
    /// (Putnam 1993; Cheetham et al. 2008, Tinmark et al. 2010 in golf; Fleisig et al. 1999 in
    /// pitching). A captured real punch here: hips and chest 67-167 ms before the hand's
    /// fastest moment, upper arm at it, forearm and hand 0-33 ms after.
    pub peak_ms: [i32; 5],
    /// Those top speeds, degrees per second.
    pub peak_deg_s: [f32; 5],
    /// Of the four neighbouring pairs, how many peak in order (a frame's tie counts).
    pub in_order: u8,
    /// Share of the hand's speed into the hit that the trunk carries: the hand's motion if the
    /// arm were frozen to the chest, along the real one. Captured real punches and pushes 0.23
    /// to 0.43; a bench hammering, arms only, 0. Negative: the trunk turns against the blow.
    pub trunk_share: f32,
    /// Elbow's inner angle at the hit (180 straight). Captured strikes at top hand speed
    /// 85 to 130.
    pub elbow_deg: f32,
    /// How far the hand is bent off the line of the forearm at the hit. Captured strikes 15
    /// to 45.
    pub wrist_off_deg: f32,
    /// Percent of the weight on the front foot 0.2 s before the hit, and at the hit.
    pub front_weight_pct: [u8; 2],
    /// Swords: degrees the edge is off the travel as held, and as it would be with the wrist
    /// straight. A small second number means the arm and trunk turned the edge, not the wrist.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub edge_deg: Option<[f32; 2]>,
}

/// Degrees per second each segment turns at each frame, in world space.
fn spin_speed(frames: &[Solved], turn: impl Fn(&Solved) -> Quat) -> Vec<f32> {
    std::iter::once(0.0)
        .chain(frames.windows(2).map(|w| turn(&w[0]).angle_between(turn(&w[1])).to_degrees() * FPS as f32))
        .collect()
}

/// Weight share on whichever foot is further forward along the hips' facing.
fn front_share(f: &Solved) -> f32 {
    use Bone::*;
    let ahead = f.rotation[Hips as usize] * Vec3::NEG_Z;
    let left_ahead = (f.position[LFoot as usize] - f.position[RFoot as usize]).dot(ahead) > 0.0;
    let left = left_share(f);
    if left_ahead { left } else { 1.0 - left }
}

pub fn chain(clip: &Clip) -> Vec<Chain> {
    let hits: Vec<(usize, f32)> = clip.hits.iter().copied().enumerate().collect();
    chain_at(clip, &hits)
}

/// The share of the striking hand's travel from frame `a` to `b` that the chest carries, as
/// `Chain::trunk_share` measures it, frame by frame.
fn carried_share(frames: &[Solved], a: usize, b: usize, hand: impl Fn(&Solved) -> Vec3) -> f32 {
    use Bone::*;
    let shares: Vec<f32> = (a.max(1)..=b)
        .filter_map(|i| {
            let (a, b) = (&frames[i - 1], &frames[i]);
            let v = hand(b) - hand(a);
            if v.length() < 1e-4 {
                return None;
            }
            let chest = |f: &Solved| (f.position[UpperChest as usize], f.rotation[UpperChest as usize]);
            let ((pa, qa), (pb, qb)) = (chest(a), chest(b));
            let carried = pb + qb * qa.inverse() * (hand(a) - pa) - hand(a);
            Some(carried.dot(v) / v.length_squared())
        })
        .collect();
    if shares.is_empty() { 0.0 } else { shares.iter().sum::<f32>() / shares.len() as f32 }
}

/// A blow met and thrown back (`Key::brace`): its stages and what each stretch between them does.
#[derive(Serialize, Clone)]
pub struct BraceReport {
    /// The contact: the hit key.
    pub t: f32,
    /// Seconds of the compress, rebound and recover keys, where written.
    pub stages: [Option<f32>; 3],
    /// Each stretch from one stage to the next.
    pub stretches: Vec<Stretch>,
    /// The rebound judged as the blow, timed on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rebound_chain: Option<Chain>,
}

/// One stretch of a brace: how far the pelvis, chest and weapon hand travel, cm as
/// `[right, up, forward]` of the model, and the trunk's share of the hand's travel there.
#[derive(Serialize, Clone)]
pub struct Stretch {
    pub from: &'static str,
    pub to: &'static str,
    pub seconds: [f32; 2],
    pub hips_cm: [f32; 3],
    pub chest_cm: [f32; 3],
    pub hand_cm: [f32; 3],
    pub trunk_share: f32,
}

/// Least travel, cm, of the weapon hand from a brace's compress to its rebound before the blow
/// counts as thrown back. The braced parry study drives it 36 cm; a parry that stays pressed
/// moves it a few with the settling body.
const REBOUND_CM: f32 = 10.0;

pub fn braces(clip: &Clip) -> Vec<BraceReport> {
    use Bone::*;
    let frames = &clip.frames;
    let last = frames.len().saturating_sub(1);
    let at = |t: f32| ((t * FPS as f32).round() as usize).min(last);
    let cm = |v: Vec3| [(v.x * 1000.0).round() / 10.0, (v.y * 1000.0).round() / 10.0, (-v.z * 1000.0).round() / 10.0];
    clip.braces
        .iter()
        .filter_map(|&(n, stages)| {
            let hit = *clip.hits.get(n)?;
            let named = ["contact", "compress", "rebound", "recover"];
            let points: Vec<(&'static str, f32)> = std::iter::once((named[0], hit))
                .chain(stages.iter().enumerate().filter_map(|(k, t)| t.map(|t| (named[k + 1], t))))
                .collect();
            let stretches = points
                .windows(2)
                .map(|w| {
                    let (a, b) = (at(w[0].1), at(w[1].1));
                    let moved = |bone: Bone| frames[b].position[bone as usize] - frames[a].position[bone as usize];
                    Stretch {
                        from: w[0].0,
                        to: w[1].0,
                        seconds: [w[0].1, w[1].1],
                        hips_cm: cm(moved(Hips)),
                        chest_cm: cm(moved(UpperChest)),
                        hand_cm: cm(frames[b].grip - frames[a].grip),
                        trunk_share: (carried_share(frames, a + 1, b, |f| f.grip) * 100.0).round() / 100.0,
                    }
                })
                .collect();
            let rebound_chain = stages[1].and_then(|t| chain_at(clip, &[(n, t)]).into_iter().next());
            Some(BraceReport { t: hit, stages, stretches, rebound_chain })
        })
        .collect()
}

/// The chain of each `(hit index, time)`: the blow timed at that time.
fn chain_at(clip: &Clip, hits: &[(usize, f32)]) -> Vec<Chain> {
    use Bone::*;
    let frames = &clip.frames;
    if frames.len() < 3 || matches!(frames[0].kind, Kind::Pistol) {
        return Vec::new();
    }
    let weapon = |f: &Solved| Quat::from_rotation_arc(Vec3::NEG_Z, (f.tip - f.grip).normalize_or(Vec3::NEG_Z));
    // The arm that throws the blow: the weapon's, or the free hand `strike` names.
    let arm_speeds = |left: bool, held: bool| {
        let [upper, lower, hand] = if left { [LUpperArm, LLowerArm, LHand] } else { [RUpperArm, RLowerArm, RHand] };
        [
            spin_speed(frames, |f| f.rotation[Hips as usize]),
            spin_speed(frames, |f| f.rotation[UpperChest as usize]),
            spin_speed(frames, |f| f.rotation[upper as usize]),
            spin_speed(frames, |f| f.rotation[lower as usize]),
            if held { spin_speed(frames, weapon) } else { spin_speed(frames, |f| f.rotation[hand as usize]) },
        ]
    };
    let weapon_arm = arm_speeds(false, frames[0].kind != Kind::Empty);
    let mut free_arms: [Option<[Vec<f32>; 5]>; 2] = [None, None];
    let last = frames.len() - 1;
    // A kick's chain runs through the leg, which these speeds do not follow: not judged.
    hits.iter()
        .filter(|(n, _)| !clip.strike(*n).is_foot())
        .map(|&(n, hit)| {
            let strike = clip.strike(n);
            let left = strike == crate::spec::Strike::LeftHand;
            let speeds: &[Vec<f32>; 5] = if strike == crate::spec::Strike::Weapon {
                &weapon_arm
            } else {
                free_arms[left as usize].get_or_insert_with(|| arm_speeds(left, false))
            };
            let [upper, lower, hand_bone] = if left { [LUpperArm, LLowerArm, LHand] } else { [RUpperArm, RLowerArm, RHand] };
            let point = |f: &Solved| if strike == crate::spec::Strike::Weapon { f.grip } else { f.position[hand_bone as usize] };
            let at = ((hit * FPS as f32).round() as usize).min(last);
            let before = (at.saturating_sub(FPS as usize * 3 / 10)).max(1);
            let after = (at + FPS as usize / 10).min(last);
            // As in the captured references: timed from the hand's fastest moment, over the
            // downswing only, from where the weapon turns round at the top.
            let hand = |i: usize| point(&frames[i]).distance(point(&frames[i - 1]));
            let fastest = (before..=after).max_by(|&a, &b| hand(a).total_cmp(&hand(b))).unwrap_or(at);
            // The downswing starts at the last key before the hit (the end of the wind-up or its
            // hold), less the hips' head start; a clip without keys starts where the weapon
            // turns round at the top.
            let key = clip.key_times.iter().map(|k| (k * FPS as f32).round() as usize).filter(|&k| k + 1 < at).max();
            let top = match key {
                Some(k) => k.saturating_sub(3).clamp(before, fastest),
                None => (before..=fastest).min_by(|&a, &b| speeds[4][a].total_cmp(&speeds[4][b])).unwrap_or(before),
            };
            let hi = (fastest + FPS as usize / 10).min(last);
            let mut peak_ms = [0; 5];
            let mut peak_deg_s = [0.0; 5];
            for (k, s) in speeds.iter().enumerate() {
                let (i, v) = (top..=hi).map(|i| (i, s[i])).fold((fastest, -1.0), |m, x| if x.1 > m.1 { x } else { m });
                peak_ms[k] = ((i as f32 - fastest as f32) * 1000.0 / FPS as f32).round() as i32;
                peak_deg_s[k] = v.round();
            }
            let frame = (1000.0 / FPS as f32).ceil() as i32;
            let in_order = peak_ms.windows(2).filter(|w| w[0] <= w[1] + frame).count() as u8;
            // The trunk's share: move the hand rigidly with the chest from one frame to the next.
            let trunk_share = carried_share(frames, at.saturating_sub(2), at, point);
            let f = &frames[at];
            let p = |b: Bone| f.position[b as usize];
            let elbow = (p(upper) - p(lower)).angle_between(p(hand_bone) - p(lower)).to_degrees();
            let before = &frames[at.saturating_sub(FPS as usize / 5)];
            let edge_deg = matches!(f.kind, Kind::Sword | Kind::Dual)
                .then(|| Some([edge_off(frames, hit)?.0.round(), edge_off_with(frames, hit, neutral_edge)?.0.round()]))
                .flatten();
            Chain {
                t: hit,
                fastest_ms: ((fastest as f32 - at as f32) * 1000.0 / FPS as f32).round() as i32,
                peak_ms,
                peak_deg_s,
                in_order,
                trunk_share: (trunk_share * 100.0).round() / 100.0,
                elbow_deg: elbow.round(),
                wrist_off_deg: f.wrist_bend.round(),
                front_weight_pct: [(front_share(before) * 100.0).round() as u8, (front_share(f) * 100.0).round() as u8],
                edge_deg,
            }
        })
        .collect()
}

/// What a blow's chain says is wrong with it, as (level, code, message).
pub(crate) fn chain_issues(c: &Chain) -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    // A trunk turning against the blow takes force out of it: clearly a fault.
    if c.trunk_share < -0.1 {
        out.push(("warning", "trunk_against", format!(
            "the chest carries the hand {:.0}% backwards against the blow; turn `chest_turn` and `hips_turn` the way the blade travels into the hit, against it in the wind-up",
            -c.trunk_share * 100.0)));
    } else if c.trunk_share < 0.1 {
        // The trunk's share is what says it, whatever else the chest does: a trunk that turns
        // fast after the hit still adds nothing to the blow. The three mocap cuts give 37 to
        // 67%, every accepted blow 18% or more (a parry's short beat); 10% is a trunk that
        // has stopped.
        out.push(("warning", "arms_only", format!(
            "the trunk adds {:.0}% of the hand's speed (sword mocap 37 to 67%): the blow is thrown with the arms alone; twist the chest and hips against the blow in the wind-up and through it at the hit",
            c.trunk_share * 100.0)));
    }
    // The trunk still speeding up after the weapon has peaked: the chain runs backwards.
    let frames = (1000.0 / FPS as f32).ceil() as i32 * 2;
    let late = c.peak_ms[0].max(c.peak_ms[1]);
    if c.peak_deg_s[1] > 200.0 && late > c.peak_ms[4] + frames {
        out.push(("hint", "chain_reversed", format!(
            "the {} turns fastest {} ms after the weapon does; the body should lead and the weapon come last: turn the hips and chest more in the stretch into the hit and less after it",
            if c.peak_ms[0] >= c.peak_ms[1] { "hips" } else { "chest" }, late - c.peak_ms[4])));
    }
    // The edge leads only because the wrist is cranked round: a hand bent like that cannot
    // hold the edge against a target.
    if let Some([held, straight]) = c.edge_deg {
        if held <= 35.0 && straight > 60.0 && c.wrist_off_deg > 50.0 {
            out.push(("hint", "wrist_edge", format!(
                "the wrist alone turns the edge into the cut: bent {:.0} degrees, and {straight:.0} degrees off with it straight; turn `blade` toward where the forearm already faces, or aim `right_elbow` so the forearm faces the travel",
                c.wrist_off_deg)));
        }
    }
    out
}

/// The key pose at `t`, or the two it falls between.
fn place(clip: &Clip, t: f32) -> Option<String> {
    let keys = || clip.key_times.iter().zip(&clip.key_poses);
    if let Some((_, pose)) = keys().find(|(k, _)| (**k - t).abs() < 1.5 / FPS as f32) {
        return Some(format!("at pose `{pose}`"));
    }
    let (_, from) = keys().filter(|(k, _)| **k < t).last()?;
    let (_, to) = keys().find(|(k, _)| **k > t)?;
    Some(format!("between poses `{from}` and `{to}`"))
}

/// What to change for a limb that flipped to another solution, by the joint that flipped: an
/// arm's elbow hint, hand and keys for an arm; a leg's knee hint, foot, hips and keys for a leg.
/// An elbow hint does nothing for a knee. `inherited`: in the first frames after `after`, where
/// the previous motion left the limb.
pub fn pop_remedy(joint: &str, inherited: bool) -> String {
    let side = if joint.starts_with("left") { "left" } else { "right" };
    let leg = joint.ends_with("knee") || joint.ends_with("hip");
    if inherited {
        let hint = if leg { format!("`{side}_knee`") } else { format!("`{side}_elbow`") };
        return format!("it is leaving the way the previous motion left it: move that motion's `cancel` a few frames, or turn its {hint} there; a hint in this file will not help");
    }
    if leg {
        format!("aim `{side}_knee` (the knee hint) another way, move `{side}_foot` or `hips` a few cm, or give the keys either side more time; the elbow hints do not move a leg")
    } else {
        format!("turn `{side}_elbow` about 20 degrees, move `{side}_hand`, or move less between these keys")
    }
}

pub fn check(clip: &Clip, previous: Option<&Clip>) -> Report {
    use Bone::*;
    let dt = 1.0 / FPS as f32;
    let frames = &clip.frames;
    let mut issues = Vec::new();
    let mut clearance = (f32::MAX, 0.0, "");
    // Per foot, left then right: distance, worst single step, its time.
    let mut slid = [(0.0f32, 0.0f32, 0.0f32); 2];
    let mut over = (0.0f32, 0.0, 0, Vec3::ZERO);
    let mut wrist = (0.0f32, 0.0);
    // Deepest the handle end goes into the body, and nearest the blade comes to a free hand.
    let mut butt = (0.0f32, 0.0, "");
    let mut caught = (f32::MAX, 0.0);
    // Worst gap between the second hand and the haft, its time, and frames over 3 cm.
    let mut haft = (0.0f32, 0.0, 0);
    // Degrees given, time, frames, direction used; the weapon hand then the other.
    let mut gave = [(0.0f32, 0.0, 0, Vec3::ZERO); 2];
    let mut peak = (0.0f32, 0.0);

    for (i, f) in frames.iter().enumerate() {
        let t = i as f32 * dt;
        let p = |b: Bone| f.position[b as usize];
        let head = p(Head) + f.rotation[Head as usize] * Vec3::new(0.0, 0.08, 0.0);
        // The character's own thickness when it is known, else a slim figure's.
        let [round_head, trunk, thigh, shin] =
            clip.skeleton.volumes.map_or([0.095, 0.115, 0.065, 0.045], |v| [v.head, v.trunk, v.thigh, v.shin]);
        let body: [(&str, Vec3, Vec3, f32); 6] = [
            ("head", head, head, round_head),
            ("torso", p(Hips), p(UpperChest), trunk),
            ("left thigh", p(LUpperLeg), p(LLowerLeg), thigh),
            ("right thigh", p(RUpperLeg), p(RLowerLeg), thigh),
            ("left shin", p(LLowerLeg), p(LFoot), shin),
            ("right shin", p(RLowerLeg), p(RFoot), shin),
        ];
        // The blade starts just above the guard, so the fist itself is not counted.
        let mut parts = Vec::new();
        match f.kind {
            // A long gun can go through a leg; a sidearm lives against the body.
            Kind::Pistol if f.tip.distance(f.grip) > 0.35 => parts.push((f.grip.lerp(f.tip, 0.3), f.tip, 0.015)),
            Kind::Pistol | Kind::Empty => {}
            // A hammer hurts only at its head, which is fat; a staff is long at both ends.
            Kind::Hammer => parts.push((f.grip.lerp(f.tip, 0.8), f.tip, f.head)),
            Kind::Staff => {
                parts.push((f.grip.lerp(f.tip, 0.12), f.tip, 0.01));
                parts.push((f.pommel, f.grip.lerp(f.pommel, 0.3), 0.01));
            }
            Kind::Sword | Kind::Dual => parts.push((f.grip.lerp(f.tip, 0.12), f.tip, 0.0)),
        }
        if let Some([grip, tip]) = f.off {
            parts.push((grip.lerp(tip, 0.12), tip, 0.0));
        }
        for (what, a, b, radius) in body {
            for &(from, to, thick) in &parts {
                let gap = segment_distance(from, to, a, b) - radius - thick;
                if gap < clearance.0 {
                    clearance = (gap, t, what);
                }
            }
        }
        // The handle sticks out behind the fist. It rests against clothes in many guards, so
        // only a clear burial counts.
        if matches!(f.kind, Kind::Sword | Kind::Dual | Kind::Hammer) && f.grip.distance(f.pommel) > 0.08 {
            for (what, a, b, radius) in body {
                let depth = radius + 0.012 - segment_distance(f.pommel, f.grip.lerp(f.pommel, 0.6), a, b);
                if depth > butt.0 {
                    butt = (depth, t, what);
                }
            }
        }
        if let (Kind::Sword, Some([wrist_at, palm_at])) = (f.kind, f.free_hand) {
            let gap = segment_distance(wrist_at, palm_at, f.grip.lerp(f.tip, 0.12), f.tip);
            if gap < caught.0 {
                caught = (gap, t);
            }
        }
        // Only at key poses: a limb straightening while it travels between them is normal.
        let on_key = clip.key_times.iter().any(|k| (k - t).abs() <= dt * 0.5);
        for (limb, &o) in f.overreach.iter().enumerate() {
            if on_key && o > over.0 {
                over = (o, t, limb, f.miss[limb]);
            }
        }
        if f.wrist_bend > wrist.0 {
            wrist = (f.wrist_bend, t);
        }
        if f.haft_gap > 0.03 {
            haft.2 += 1;
            if f.haft_gap > haft.0 {
                haft = (f.haft_gap, t, haft.2);
            }
        }
        for (slot, degrees) in [f.gave[1], f.gave[0]].into_iter().enumerate() {
            if degrees > 20.0 {
                gave[slot].2 += 1;
                if degrees > gave[slot].0 {
                    gave[slot] = (degrees, t, gave[slot].2, f.blade_used);
                }
            }
        }
        if i > 0 {
            let last = &frames[i - 1];
            let mut speed = f.tip.distance(last.tip) / dt;
            if let (Some(a), Some(b)) = (last.off, f.off) {
                speed = speed.max(a[1].distance(b[1]) / dt);
            }
            if speed > peak.0 {
                peak = (speed, t);
            }
            // A foot is planted while its toes are down, whether or not its heel is.
            for (side, (foot, toe)) in [(LFoot, LToe), (RFoot, RToe)].into_iter().enumerate() {
                let floor = clip.skeleton.rest[toe as usize].y + 0.007;
                // Or written on the floor in both frames: a foot a few millimetres up because the
                // leg is short is still meant to stand, and a spin must not drag it round.
                let ankle = clip.skeleton.rest[foot as usize].y + 0.003;
                // A finished clip read back has no written feet, only where they went.
                let authored = !clip.key_times.is_empty();
                // A tumble or flip turns the written feet about the pelvis first, so a foot
                // written low there is not on the floor.
                let upright = |q: &crate::pose::Pose| [q.tumble, q.flip].iter().all(|a| a.rem_euclid(360.0).min(360.0 - a.rem_euclid(360.0)) < 1.0);
                let written = |j: usize| authored && clip.poses.get(j).is_some_and(|q| q.feet[side].y < ankle && q.foot_turn[side].y.abs() < 1.0 && upright(q));
                let down = (last.position[toe as usize].y < floor && p(toe).y < floor) || (written(i - 1) && written(i));
                if f.air < 0.5 && down {
                    // Pivoting on the heel or the toes is not sliding: both ends must travel.
                    let travel = |b: Bone| ((p(b) - last.position[b as usize]) * Vec3::new(1.0, 0.0, 1.0)).length();
                    let moved = travel(foot).min(travel(toe));
                    if moved > clip.profile.foot_slide_step_cm / 100.0 {
                        let s = &mut slid[side];
                        s.0 += moved;
                        if moved > s.1 {
                            (s.1, s.2) = (moved, t);
                        }
                    }
                }
            }
        }
    }

    let mut issue = |level, code, t: f32, message: String| {
        issues.push(Issue { level, code, t: (t * 1000.0).round() / 1000.0, message });
    };
    if clearance.0 == f32::MAX {
        clearance.0 = 1.0;
    }
    if butt.0 > 0.03 {
        issue("warning", "handle_in_body", butt.1, format!(
            "the handle end sinks {:.0} cm into the {}; hold `right_hand` further out or point `blade` less away from it", butt.0 * 100.0, butt.2));
    }
    if caught.0 < 0.015 {
        issue("warning", "blade_through_hand", caught.1,
            "the blade passes through the free left hand; move `left_hand` off the blade's path".to_string());
    }
    if clearance.0 < 0.0 {
        issue("error", "blade_hits_body", clearance.1, format!(
            "blade passes {:.1} cm into the {}; move `right_hand` away or change `blade` near this time",
            -clearance.0 * 100.0, clearance.2));
    } else if clearance.0 < 0.03 {
        issue("warning", "blade_close", clearance.1,
            format!("blade passes {:.1} cm from the {}", clearance.0 * 100.0, clearance.2));
    }
    if over.0 > 0.02 {
        let limb = ["right_hand", "left_hand", "left_foot", "right_foot"][over.2];
        issue("warning", "out_of_reach", over.1,
            format!("`{limb}` is {:.0} cm beyond reach; move it by [{:.2}, {:.2}, {:.2}] or move the hips",
                over.0 * 100.0, over.3.x, over.3.y, over.3.z));
    }
    let (degrees, t, count, used) = gave[0];
    // One frame is enough at a hit: the game freezes on it.
    let at_hit = clip
        .hits
        .iter()
        .map(|&t| (((t * FPS as f32).round() as usize).min(frames.len() - 1), t))
        .find(|&(i, _)| frames[i].gave[1] > 20.0);
    // Said apart from the worst spot below, which may be elsewhere.
    if let Some((i, t)) = at_hit {
        issue("warning", "blade_adjusted", t, format!(
            "no arm can hold `blade` as authored at the hit ({:.0} degrees); it was turned to [{:.2}, {:.2}, {:.2}]. Move `right_hand` lower or further out, or change `right_elbow`",
            frames[i].gave[1], frames[i].blade_used.x, frames[i].blade_used.y, frames[i].blade_used.z));
    }
    if count >= 3 {
        issue("warning", "blade_adjusted", t, format!(
            "no arm can hold `blade` as authored ({count} frames, {degrees:.0} degrees at worst); it was turned to [{:.2}, {:.2}, {:.2}] here. Author that, or move `right_hand` or `right_elbow`",
            used.x, used.y, used.z));
    }
    let turned = at_hit.is_some() || gave[0].2 >= 3;
    let (degrees, t, count, _) = gave[1];
    if count >= 3 {
        // Where the haft is, seen from the chest: the left hand wraps it from the middle of
        // the body, so say which way to bring it.
        let f = &frames[((t * FPS as f32).round() as usize).min(frames.len() - 1)];
        let chest = f.rotation[UpperChest as usize].inverse();
        let at = chest * (f.grip - f.position[UpperChest as usize]);
        let side = if at.x > 0.0 { "right" } else { "left" };
        let blade = chest * f.blade_used;
        issue("warning", "left_hand_adjusted", t, format!(
            "the left hand cannot take that grip ({count} frames, {degrees:.0} degrees off at worst): the haft is {:.0} cm {side} of the chest's middle and {:.0} cm in front of it, the blade pointing [{:.2}, {:.2}, {:.2}] from the chest. Bring `right_hand` toward the middle and out in front, point `blade` less across the body, or let go with `two_handed = false`",
            at.x.abs() * 100.0, at.z * 100.0, blade.x, blade.y, blade.z));
    }
    if haft.2 >= 3 {
        issue("warning", "hand_off_haft", haft.1, format!(
            "the left hand is {:.0} cm off the weapon at worst, for {} frames; keep `right_hand` near the middle of the body, within the left arm's reach, or let go with `two_handed = false`",
            haft.0 * 100.0, haft.2));
    }
    if wrist.0 > 80.0 {
        issue("warning", "wrist_bent", wrist.1, format!(
            "wrist bends {:.0} degrees; point `blade` more across the forearm or move `right_elbow`", wrist.0));
    }
    let slide = slid[0].0 + slid[1].0;
    if slide > clip.profile.foot_slide_cm / 100.0 {
        let (worse, other) = if slid[0].0 >= slid[1].0 { (0, 1) } else { (1, 0) };
        let [name, rest] = [["left", "right"][worse], ["left", "right"][other]];
        issue("warning", "foot_slide", slid[worse].2, format!(
            "the {name} foot drags {:.0} cm while planted (the {rest} {:.0} cm), {:.1} cm of it in the one frame at {:.2} s; give `{name}_foot` the same value in both poses, or lift it (a larger up value) on the way",
            slid[worse].0 * 100.0, slid[other].0 * 100.0, slid[worse].1 * 100.0, slid[worse].2));
    }
    for (n, &hit) in clip.hits.iter().enumerate() {
        let strike = clip.strike(n);
        // A hand or foot is timed on its own speed around its blow; the weapon as before, on
        // its fastest moment in the clip.
        let fastest = if strike == crate::spec::Strike::Weapon {
            peak.1
        } else {
            let at = ((hit * FPS as f32).round() as usize).min(frames.len() - 1);
            let (lo, hi) = (at.saturating_sub(FPS as usize * 3 / 10).max(1), (at + FPS as usize / 10).min(frames.len() - 1));
            let speed = |i: usize| striking(&frames[i], strike).distance(striking(&frames[i - 1], strike));
            (lo..=hi).max_by(|&a, &b| speed(a).total_cmp(&speed(b))).map_or(hit, |i| i as f32 / FPS as f32)
        };
        // A blow met and thrown back peaks in its rebound, after the contact.
        let thrown_back = clip.braces.iter().find(|b| b.0 == n).is_some_and(|(_, st)| {
            let end = st[2].or(st[1].map(|t| t + 0.1)).unwrap_or(hit);
            fastest >= hit && fastest <= end + 1.0 / FPS as f32
        });
        if (fastest - hit).abs() > 0.07 && !thrown_back {
            issue("warning", "weak_impact", fastest, format!(
                "the {} is fastest at {fastest:.2} s but the hit key is at {hit:.2} s; ease into the hit with `in`", strike.name()));
        }
    }

    // The lowest the weapon gets: its ends, and for a hammer the side of its head.
    let low = |f: &Solved| {
        let end = f.tip.y - if f.kind == Kind::Hammer { f.head } else { 0.0 };
        let second = f.off.map_or(f32::MAX, |[_, tip]| tip.y);
        end.min(f.pommel.y).min(second)
    };
    if let Some((depth, i)) = frames.iter().enumerate().filter(|(_, f)| f.air < 0.5).map(|(i, f)| (-low(f), i)).max_by(|a, b| a.0.total_cmp(&b.0)) {
        if depth > 0.01 {
            issue("warning", "weapon_in_floor", i as f32 * dt, format!(
                "the weapon goes {:.0} cm below the floor; raise `right_hand` or turn `blade` up (props do not shrink with a small body)", depth * 100.0));
        }
    }

    // Short of `blade_adjusted`, a turned blade still matters for a prop that has to touch something.
    let off_at_key = clip
        .key_times
        .iter()
        .map(|&t| ((t * FPS as f32).round() as usize).min(frames.len() - 1))
        .map(|i| (frames[i].blade_off, i))
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((degrees, i)) = off_at_key.filter(|&(d, _)| d > 5.0 && !turned) {
        let used = frames[i].blade_used;
        issue("hint", "blade_off", i as f32 * dt, format!(
            "the blade is held {degrees:.0} degrees off `blade`, at [{:.2}, {:.2}, {:.2}]; author that, or move `right_hand` or `right_elbow` if the point must be exact",
            used.x, used.y, used.z));
    }

    // A turn keyed to 360 and then left out of the next pose is wound back the whole way round.
    for (name, turn) in [("flip", (|p: &Pose| p.flip) as fn(&Pose) -> f32), ("tumble", |p: &Pose| p.tumble), ("spin", |p: &Pose| p.spin)] {
        let values: Vec<f32> = clip.poses.iter().map(turn).collect();
        let Some(top) = values.iter().copied().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())) else { continue };
        if let Some((back, v)) = values.iter().copied().enumerate().skip(top.0).find(|&(_, v)| (top.1 - v).abs() >= 270.0) {
            issue("warning", "turn_unwinds", back as f32 * dt, format!(
                "`{name}` goes from {:.0} back to {v:.0}, so the body turns the whole way back round; write `{name} = {:.0}` in the later poses too",
                top.1, top.1));
        }
    }

    // In anime spacing the crossing is meant to be this fast: the game draws it as a smear.
    let drawn = clip.tsume >= 0.5;
    let (fast, smear) = if drawn {
        ("hint", " (anime spacing: clip.json `smears` lists it for the game to draw)")
    } else {
        ("warning", "")
    };
    // Drawings held on twos jump by design.
    if !clip.stepped {
        for v in crate::limits::pops(frames.iter().map(|f| &f.rotation[..])).iter().take(3) {
            // Just after cancelling out of another motion the limb is still where that one left
            // it, and nothing authored here changes where it starts.
            let remedy = pop_remedy(&v.joint, previous.is_some() && v.frame <= 12);
            issue("warning", "limb_pop", v.frame as f32 * dt, format!(
                "the {} jumps {:.0} degrees in one frame while moving {:.0} around it ({} such frames); the limb flipped to another solution: {remedy}",
                v.joint, v.angle, v.limit, v.frames));
        }
    }

    // Whatever still differs between the ends of a loop shows once a turn.
    if clip.looping {
        let (a, b) = (&frames[0], &frames[frames.len() - 1]);
        let turned = (0..a.rotation.len())
            .map(|i| a.rotation[i].angle_between(b.rotation[i]).to_degrees())
            .fold(0.0, f32::max);
        if turned > 2.0 || jump(a, b) > 0.01 {
            issue("warning", "loop_seam", 0.0, format!(
                "the last frame is not the first: a joint differs by {turned:.0} degrees; key the same pose at both ends and give the motion into the last key as much time as the one out of the first"));
        }
    }

    let seam = previous.and_then(|p| Some(jump(&p.frames[p.cancel_frame()?], &frames[0]) * 100.0));
    if let Some(cm) = seam.filter(|&cm| cm > 3.0) {
        issue("warning", "seam_gap", 0.0,
            format!("jumps {cm:.0} cm when taking over from the previous attack"));
    }

    let sizes: Vec<f32> = frames.iter().map(|f| silhouette(f, true)).collect();
    let largest = sizes.iter().copied().fold(0.0, f32::max);
    for &hit in &clip.hits {
        let from = (hit * FPS as f32) as usize;
        let opened = sizes[from..(from + 12).min(sizes.len())].iter().copied().fold(0.0, f32::max);
        if clip.windup && frames[0].kind != Kind::Pistol && opened < sizes[0] * 1.15 {
            issue("hint", "small_silhouette", hit, format!(
                "the blow looks no bigger than the first pose ({opened:.2} vs {:.2} m^2 from the game camera); extend the arm and blade sideways, fling the free hand the other way",
                sizes[0]));
        }
    }

    // A blade aimed at the camera collapses to a dot just when the audience looks at it.
    for &hit in clip.hits.iter().filter(|_| matches!(frames[0].kind, Kind::Sword | Kind::Dual | Kind::Hammer | Kind::Staff)) {
        let after = (hit * FPS as f32) as usize;
        for (heading, side) in [(90.0, "right"), (270.0, "left")] {
            let hidden: Vec<usize> = (after..(after + 18).min(frames.len()))
                .filter(|&i| shown(&frames[i], heading) < 0.4)
                .collect();
            if hidden.len() >= 6 {
                issue("hint", "blade_hidden", hidden[0] as f32 * dt, format!(
                    "attacking screen-{side}, the blade points at the camera and all but vanishes; aim `blade` more forward, back or down"));
            }
        }
    }

    let broken = crate::limits::scan_with(frames.iter().map(|f| &f.rotation[..]), &clip.profile.joints);
    for v in broken.iter().take(4) {
        issue("warning", "joint_limit", v.frame as f32 * dt, format!(
            "{} reaches {:.0} degrees, past {:.0}, for {} frames", v.joint, v.angle, v.limit, v.frames));
    }

    let body = frames.iter().map(|f| (&f.position[..], &f.rotation[..]));
    for v in crate::limits::buried(&clip.skeleton, body) {
        let (code, what, remedy) = if v.joint == "forearms cross" {
            ("arms_cross", "the forearms pass through each other".to_string(), "turn the elbow hints apart, or bring the hands less far across the body")
        } else {
            let what = format!("the {}", v.joint.replace(" in ", " passes into the "));
            ("arm_in_body", what, "move that elbow hint outward or the hand away from the body")
        };
        issue("warning", code, v.frame as f32 * dt,
            format!("{what}, {:.0} cm deep, for {} frames; {remedy}", v.angle, v.frames));
    }

    // A sword cuts with its edge, which faces the way the knuckles do. A kick or a punch with
    // the free hand, sword in the other, is not a cut: the blade's edge is moot there.
    // Judged on the hit frame itself, the picture the game freezes on.
    if matches!(frames[0].kind, Kind::Sword | Kind::Dual) {
        let edges = edge_frames(clip, &crate::measure::phases(clip));
        let limit = clip.profile.edge.get("hit").copied().unwrap_or(f32::INFINITY);
        for (_, &hit) in clip.hits.iter().enumerate().filter(|(n, _)| clip.strike(*n) == crate::spec::Strike::Weapon) {
            let at = (hit * FPS as f32).round() as usize;
            if let Some(&(_, off, _)) = edges.iter().find(|e| e.0 == at) {
                if off > limit {
                    issue("warning", "flat_cut", at as f32 * dt, format!(
                        "the edge is {off:.0} degrees off the way the blade travels at the hit, past the {limit:.0} a cut holds there, so it slaps instead of cutting; let the elbow trail the swing, or make `blade` and hand travel the way the fist can face. For a thrust, the hand must travel along `blade`: start it straight behind where it ends"));
                }
            }
        }
    }

    // Seen from the ground only outside the swing and the hit (`measure::phases` 2 and 3).
    let ground: Vec<bool> = crate::measure::phases(clip).iter().map(|&p| p != 2 && p != 3).collect();
    for v in crate::limits::wings(frames.iter().map(|f| &f.rotation[..]), &ground) {
        issue("warning", "raised_elbow", v.frame as f32 * dt, format!(
            "{} stands {:.0} degrees above the shoulder with the hand below it, for {} frames; lower that elbow hint or raise the hand",
            v.joint.replace(" raised", ""), v.angle, v.frames));
    }

    // Drawings held on twos jump by design.
    if !clip.stepped {
        // A swing the eye cannot follow reads as the weapon teleporting.
        let turn = |i: usize| {
            let along = |f: &Solved| (f.tip - f.grip).normalize_or_zero();
            (along(&frames[i - 1]).angle_between(along(&frames[i])).to_degrees(), i)
        };
        if let Some((degrees, i)) = (1..frames.len()).map(turn).max_by(|a, b| a.0.total_cmp(&b.0)) {
            if degrees > clip.profile.blink_swing_deg && frames[0].kind != Kind::Pistol {
                issue(fast, "blink_swing", i as f32 * dt, format!(
                    "the weapon turns {degrees:.0} degrees in one frame, so the arc is never seen; give the swing more time (start it earlier, keep the hit where it is) or ease it with `in`{smear}"));
            }
        }
        // The usual cause of a `limb_snap`: the keys ask for more travel than the frames hold.
        for (side, [upper, lower, hand]) in [("left", [LUpperArm, LLowerArm, LHand]), ("right", [RUpperArm, RLowerArm, RHand])] {
            let at = |f: &Solved| {
                f.rotation[UpperChest as usize].inverse() * (f.position[hand as usize] - f.position[UpperChest as usize])
            };
            let first = &frames[0].position;
            let arm = first[upper as usize].distance(first[lower as usize]) + first[lower as usize].distance(first[hand as usize]);
            let travel = (1..frames.len()).map(|i| (at(&frames[i - 1]).distance(at(&frames[i])), i));
            if let Some((metres, i)) = travel.max_by(|a, b| a.0.total_cmp(&b.0)) {
                if metres > arm * clip.profile.hand_step {
                    issue(fast, "hand_jump", i as f32 * dt, format!(
                        "the {side} hand crosses {:.0} cm in one frame, and no more than {:.0} cm reads as movement for this arm; give those two keys more time or bring their `{side}_hand` closer{smear}",
                        metres * 100.0, arm * clip.profile.hand_step * 100.0));
                }
            }
        }
        for v in crate::limits::snaps(frames.iter().map(|f| &f.rotation[..])) {
            let (code, remedy) = if v.joint.ends_with("wrist speed") {
                ("wrist_snap", "give that change more time or make `blade` and the hand turn less between these keys")
            } else if rolled_over(frames, &v) {
                ("limb_snap", "the arm rolls over while barely moving, to hold the weapon another way: change that elbow hint or `blade` between these keys")
            } else {
                ("limb_snap", "give that change more time, move less between these keys, or add a pose halfway; `snap` and `in` crowd the travel into few frames")
            };
            // Through straight up or down there is no telling which way round to hold a weapon,
            // and the arm takes the other way from one frame to the next.
            let near = v.frame.saturating_sub(3)..(v.frame + 3).min(clip.poses.len());
            let vertical = frames[0].kind != Kind::Empty
                && (v.joint.starts_with("right") || clip.poses[near.clone()].iter().any(|p| p.two_handed > 0.5))
                && clip.poses[near].iter().any(|p| p.blade.normalize_or_zero().y.abs() > 0.94);
            let why = if vertical {
                "; the weapon passes vertical here, where the hand can hold it either way round: add a key between with `blade` tipped out to one side"
            } else {
                ""
            };
            // A rolled-over arm is a wrong solution whatever the spacing.
            let level = if rolled_over(frames, &v) { "warning" } else { fast };
            let smear = if level == "hint" { smear } else { "" };
            issue(level, code, v.frame as f32 * dt, format!(
                "{} turns {:.0} degrees in one frame ({} such frames); {remedy}{why}{smear}",
                v.joint.trim_end_matches(" speed"), v.angle, v.frames));
        }
    }

    // An attack that stands like the idle pose reads as weightless however fast it is.
    if let Some(&hit) = clip.hits.first().filter(|_| clip.windup) {
        let at = &frames[((hit * FPS as f32).round() as usize).min(frames.len() - 1)];
        let spread = |f: &Solved| f.position[LFoot as usize].distance(f.position[RFoot as usize]);
        let drop = frames[0].position[Hips as usize].y - at.position[Hips as usize].y;
        if at.air < 0.5 && drop < clip.profile.stiff_hit_drop_cm / 100.0 && spread(at) - spread(&frames[0]) < clip.profile.stiff_hit_step_cm / 100.0 && frames[0].kind != Kind::Pistol {
            issue("hint", "stiff_hit", hit,
                "the hit stands like the first pose; drop the hips, widen the stance or step into it".into());
        }
    }

    // A blow aimed with `at` that the body could not bring there.
    for (n, &hit) in clip.hits.iter().enumerate() {
        let Some(target) = clip.targets.get(n).copied().flatten() else { continue };
        let at = &frames[((hit * FPS as f32).round() as usize).min(frames.len() - 1)];
        let miss = target - crate::compile::landing(at, clip.strike(n));
        if miss.length() > 0.03 {
            let pelvis = at.position[Hips as usize];
            let reach = Vec3::new(target.x - pelvis.x, 0.0, target.z - pelvis.z).length();
            issue("warning", "missed_target", hit, format!(
                "the blow lands {:.0} cm short of `at` (still [{:.2}, {:.2}, {:.2}] to go); the spot is {:.2} m from the pelvis across the floor: step in or move `hips` toward it, or aim the arm or leg more straight at it",
                miss.length() * 100.0, miss.x, miss.y, -miss.z, reach));
        }
    }

    // A parry that lands after the blow it meets has met nothing.
    if let (Some(by), Some(&hit)) = (clip.profile.hit_by_s, clip.hits.first())
        && hit > by + 0.001
    {
        issue("warning", "late_hit", hit, format!(
            "the hit lands at {hit:.2} s; a {} must land by {by:.2} s (game parry windows open 0.08 to 0.17 s after the input): move the hit key earlier and take the travel from the first pose",
            clip.profile.kind));
    }
    if clip.looping {
        let seconds = (frames.len() - 1) as f32 * dt;
        let [short, long] = clip.profile.loop_s;
        if !(short..=long).contains(&seconds) {
            issue("hint", "loop_length", 0.0, format!(
                "the loop runs {seconds:.1} s; a {} loop runs {short} to {long} s (one breath is 3 to 5 s, under 1.5 reads as panting)",
                clip.profile.kind));
        }
    }

    // A grounded blow that neither leans into the hit nor sinks under it moves a few joints a
    // little: on the game's own character it reads small, whatever the mannequin shows.
    if clip.windup {
        let [lean_floor, drop_floor] = clip.profile.small_hit;
        for st in staging(clip) {
            let at = &frames[((st.t * FPS as f32).round() as usize).min(frames.len() - 1)];
            if at.air < 0.5 && st.lean_deg[1] < lean_floor && st.hip_drop[1] < drop_floor {
                issue("hint", "small_hit", st.t, format!(
                    "the hit leans {:.0} degrees and drops the pelvis {:.2} of the leg, which on a real character reads as a few joints moving; shipped hits that read well lean {lean_floor:.0} to 50 or drop {drop_floor:.2} to 0.42: sink the hips (`crouch`, `hips`), lean the trunk into the blow and step longer, moving the hands with the hips",
                    st.lean_deg[1], st.hip_drop[1]));
            }
        }
    }

    let chained = chain(clip);
    // Anime staging, asked for with `tsume`: a blow reads by the contrast between a held,
    // gathered pose (溜め) and a long release, with the body leaning into it.
    if clip.tsume >= 0.5 && clip.windup {
        for st in staging(clip) {
            // 3 frames (50 ms) is kept against the evidence gathered for it: an anime-look
            // fighting game holds its key poses 1 to 4 frames at 60 fps, while a drawing on
            // twos would argue for 5. Raising it would flag four of the shipped anime clips
            // (3 to 4 frames) on the less direct of the two for a game.
            if st.held_frames < clip.profile.tame_frames {
                issue("hint", "no_tame", st.gather_t, format!(
                    "the body holds still for {} frames before the burst; anime action holds the gathered pose for 3 or more (0.05 s): key the wind-up pose a second time with `hold`",
                    st.held_frames));
            }
            // The spread of the limbs (`extent_m`) is reported but not judged: a sword raised
            // overhead is as open as the hit and still a strong wind-up.
            // A tilted but straight trunk still reads as a post: a blind comparison of these
            // examples called every spine under 30 degrees of curve straight, and the one that
            // folded 45 degrees the clearest gather. 30 is a floor, not enough: raising one cut
            // from 20 to 38 was judged only slightly better and still not curved.
            if st.bend_deg[0].max(st.bend_deg[1]) < clip.profile.spine_bend_deg {
                issue("hint", "stiff_spine", st.t, format!(
                    "the spine curves {:.0} degrees gathered and {:.0} at the hit, which reads as a straight post; coil it 30 or more away from the target in the gather (`chest_turn` pitch or roll against `hips_turn`) and let it whip through the other way into the hit",
                    st.bend_deg[0], st.bend_deg[1]));
            }
            // A measured fencing lunge leans 17.5 degrees on average: 20 asks for no more than
            // just past a real strike. Spins stand near upright by nature (the study spin cut
            // leans 20 to 21), so a higher floor would flag them.
            if st.lean_deg[0].max(st.lean_deg[1]) < clip.profile.trunk_lean_deg {
                issue("hint", "upright_trunk", st.t, format!(
                    "the trunk leans {:.0} degrees gathered and {:.0} at the hit, which reads as standing up; lean the pelvis and chest 30 degrees or more into the gather or the blow (`hips_turn` and `chest_turn` pitch)",
                    st.lean_deg[0], st.lean_deg[1]));
            }
        }
    }

    // Weightless, the hips swing back against a blow by design: the ground-driven chain is moot.
    // A contact that is met and thrown back gives way on purpose: its rebound is the blow.
    let braced = braces(clip);
    let met = |t: f32| braced.iter().any(|b| (b.t - t).abs() < 1e-3);
    for c in chained.iter().filter(|c| clip.windup && !clip.floating && !met(c.t)) {
        for (level, code, message) in chain_issues(c) {
            issue(level, code, c.t, message);
        }
    }
    for b in braced.iter().filter(|_| !clip.floating) {
        // Met and never thrown back: the drive out of the compress barely moves the weapon hand.
        if let Some(drive) = b.stretches.iter().find(|s| s.to == "rebound") {
            let moved = Vec3::from(drive.hand_cm).length();
            if moved < REBOUND_CM {
                issue("warning", "no_rebound", drive.seconds[1], format!(
                    "the rebound carries the weapon hand {moved:.0} cm from the compress: the blow is met and never thrown back; drive the hips and chest up and through it into the `rebound` key, the hands after them"));
                continue;
            }
        }
        if let Some(c) = &b.rebound_chain {
            for (level, code, message) in chain_issues(c) {
                issue(level, code, c.t, format!("the rebound: {message}"));
            }
        }
    }

    let hit_frames: Vec<usize> = clip.hits.iter().map(|&t| ((t * FPS as f32).round() as usize).min(frames.len() - 1)).collect();
    // A sword under the armpit or along the ribs: seen by a game owner on a parry that passed
    // every other check (a coil with the blade level across the hips, under the raised arm).
    let allowed = |i: usize| clip.tuck_ok.iter().any(|[a, b]| (a * FPS as f32).round() as usize <= i && i <= (b * FPS as f32).round() as usize);
    let tucks: Vec<(usize, (f32, f32, &str))> = frames
        .iter()
        .enumerate()
        .filter(|(i, _)| !allowed(*i))
        .filter_map(|(i, f)| Some((i, crate::measure::tucked(f, &clip.skeleton, clip.profile.tuck_cm)?)))
        .collect();
    let runs = |found: &[usize]| {
        let mut best: (usize, usize) = (0, 0);
        let mut start = 0;
        for (k, &i) in found.iter().enumerate() {
            if k == 0 || found[k - 1] + 1 != i {
                start = i;
            }
            if i + 1 - start > best.1 {
                best = (start, i + 1 - start);
            }
        }
        best
    };
    let tucked_at: Vec<usize> = tucks.iter().map(|t| t.0).collect();
    let (start, longest) = runs(&tucked_at);
    let at_hit = tucked_at.iter().find(|i| hit_frames.contains(i));
    if longest >= clip.profile.tuck_frames || at_hit.is_some() {
        let (i, (length, depth, part)) = tucks.iter().copied().max_by(|a, b| a.1.0.total_cmp(&b.1.0)).unwrap_or((start, (0.0, 0.0, "blade")));
        issue("warning", "blade_tucked", at_hit.copied().unwrap_or(i) as f32 * dt, format!(
            "the {part} lies in the pocket between the arm and the trunk on {} frames ({:.0} cm of the weapon at worst, {:.0} cm deep); hold `right_hand` further out from the body or turn `blade` so the weapon points away from it. A draw from or return to a sheath may say `tuck_ok = true` on its key",
            tucked_at.len(), length * 100.0, depth * 100.0));
    }

    // The blade against the forearm and the wrist, against how sword mocap holds them: a game
    // owner called the grip on that same parry awkward.
    let grips: Vec<Option<(f32, Vec3)>> = frames.iter().map(crate::measure::grip).collect();
    // Each phase of a cut holds the sword its own way: cocked at the top, wrist rolling
    // through into the blow, in line at the impact.
    let phase = crate::measure::phases(clip);
    let band = |i: usize| clip.profile.grip[crate::measure::PHASES[phase[i]]];
    let outside = |i: usize| grips[i].map_or((0.0, "angle"), |(a, w)| band(i).outside(a, w.y));
    // The bands are a katana's; a hammer or staff is held across the fist another way.
    let sword = matches!(frames[0].kind, Kind::Sword | Kind::Dual);
    let out: Vec<usize> = (0..frames.len()).filter(|&i| sword && outside(i).0 > 0.0).collect();
    let (_, longest) = runs(&out);
    let at_hit = out.iter().find(|i| hit_frames.contains(i));
    if longest >= clip.profile.grip_frames || at_hit.is_some() {
        let i = at_hit.copied().unwrap_or_else(|| out.iter().copied().max_by(|a, b| outside(*a).0.total_cmp(&outside(*b).0)).unwrap_or(0));
        let (angle, wrist) = grips[i].unwrap_or_default();
        let (b, name) = (band(i), crate::measure::PHASES[phase[i]]);
        let (by, what) = outside(i);
        let said = if what == "deviation" {
            let side = if wrist.y < 0.0 { "ulnar (toward the little finger)" } else { "radial (toward the thumb)" };
            format!("{name}: the wrist bent {:.0} degrees {side}, {by:.0} past the {:.0} to {:.0} the {name} phase holds", wrist.y.abs(), b.deviation[0], b.deviation[1])
        } else {
            let end = if frames[i].reversed { "the handle (held reversed)" } else { "the blade" };
            format!("{name}: {end} {angle:.0} degrees off the forearm, {by:.0} past the {:.0} to {:.0} the {name} phase holds", b.angle[0], b.angle[1])
        };
        let phases_out: Vec<&str> = {
            let mut names: Vec<&str> = out.iter().map(|&i| crate::measure::PHASES[phase[i]]).collect();
            names.dedup();
            names
        };
        issue("warning", "grip_off", i as f32 * dt, format!(
            "{said} ({} frames out, in {}{}); turn `blade` more across the forearm, or move `right_elbow` so the forearm points where the blade can leave the fist",
            out.len(), phases_out.join(", "), if at_hit.is_some() { ", one of them the hit" } else { "" }));
    }

    // Whether the edge leads, frame by frame, while the blade is cutting: racing into the blow
    // (`swing`), at it (`impact`) and while the follow-through still carries it fast (over 30% of
    // that cut's peak tip speed). Before the swing and in the slow return nothing is being cut.
    let edges = edge_frames(clip, &phase);
    // Through the swing and after the hit, frame by frame: the hit frame itself is
    // `flat_cut`'s. Two frames running over the line, or any one with the back of the blade
    // leading (past 90 degrees), which no measured cut shows.
    let hit_frames_at: Vec<usize> = clip.hits.iter().map(|h| (h * FPS as f32).round() as usize).collect();
    let edge_limit = |e: &(usize, f32, usize)| -> Option<f32> {
        if hit_frames_at.contains(&e.0) {
            return None;
        }
        clip.profile.edge.get(if e.2 == 2 { "swing" } else { "after" }).copied()
    };
    let trailing: Vec<&(usize, f32, usize)> = edges.iter().filter(|e| edge_limit(e).is_some_and(|limit| e.1 > limit)).collect();
    let mut run: Vec<&(usize, f32, usize)> = Vec::new();
    let mut worst_run: Vec<&(usize, f32, usize)> = Vec::new();
    for &e in &trailing {
        if run.last().is_some_and(|l| l.0 + 1 != e.0) {
            run.clear();
        }
        run.push(e);
        if run.len() > worst_run.len() {
            worst_run = run.clone();
        }
    }
    let back = trailing.iter().copied().filter(|e| e.1 > 90.0).max_by(|a, b| a.1.total_cmp(&b.1));
    if worst_run.len() < clip.profile.edge_frames {
        worst_run = back.into_iter().collect();
    }
    if let Some(&&(i, deg, p)) = worst_run.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        let name = crate::measure::PHASES[p];
        let limit = edge_limit(&(i, deg, p)).unwrap_or(90.0);
        let at_hit = edges.iter().filter(|e| hit_frames_at.contains(&e.0)).last().map_or(String::new(), |e| format!("; at the hit it is {:.0}", e.1));
        let side = if deg > 90.0 { "the back of the blade" } else { "the flat" };
        // Why, in the two ways it goes wrong: no wrist can roll the edge round to a blade that
        // turns back on itself in a frame, or that bursts off while still facing the wind-up.
        let tip = |k: usize| {
            let hips = frames[k].position[Bone::Hips as usize];
            frames[k].tip - Vec3::new(hips.x, 0.0, hips.z)
        };
        let chord = |k: usize| if k == 0 { Vec3::ZERO } else { tip(k) - tip(k - 1) };
        let hit_before = hit_frames_at.iter().copied().filter(|&h| h < i).max();
        let burst_start = p == 2 && !edges.iter().any(|e| e.0 + 1 == i);
        let remedy = if let Some(h) = hit_before.filter(|_| p != 2) {
            let back = (h + 1..=i).any(|k| chord(k).dot(chord(k - 1)) < 0.0 || chord(k).dot(chord(h)) < 0.0);
            if back {
                "The follow pose sends the blade back the way it came: carry it on in the cut's direction and return only once slow (under 8 m/s)"
            } else {
                "Carry the follow-through on in the cut's direction, the edge first, and turn the blade only once it is slow"
            }
        } else if burst_start {
            "The blade still faces the wind-up when the hand bursts: add a pass-through key that turns it first"
        } else {
            "Turn `blade` at the pose before so the edge already faces the way the hand will go, or aim `right_elbow` so the forearm faces the travel"
        };
        issue("warning", "edge_trails", i as f32 * dt, format!(
            "{name}: the edge {deg:.0} degrees off the way the tip travels, {} frames running over the {limit:.0} it holds there{at_hit}: {side} leads. {remedy}",
            worst_run.len()));
    }

    // Which side of the fist the handle leaves: a weapon held end for end (`hold.rs`).
    if let Some(g) = crate::hold::grip_inverted(clip) {
        issue(g.level, g.code, g.t, g.message);
    }

    // A cut that rises steeply through the contact reads as a scoop: the same parry's "swing
    // angle" the owner called awkward rose 83 degrees there; the three mocap cuts rise at most 33.
    let swings = crate::measure::swings(clip);
    for (n, s) in swings.iter().enumerate() {
        let rising = matches!(clip.planes.get(n).copied().flatten(), Some(crate::spec::Plane::DiagonalUp | crate::spec::Plane::Vertical));
        if s.rise_deg > clip.profile.scoop_deg && !rising {
            issue("hint", "swing_scoop", s.t, format!(
                "the tip travels {:.0} degrees upward through the hit, so the cut reads as a scoop; sword mocap crosses the contact between 31 down and 33 up. Bring the blade in level or from above (a wind-up higher than the hit), or say `plane = \"diagonal_up\"` on the hit key if a rising cut is meant",
                s.rise_deg));
        }
    }

    // Say which poses to edit: a time alone does not tell the author where to look.
    for found in &mut issues {
        if let Some(place) = place(clip, found.t) {
            found.message = format!("{} ({place})", found.message);
        }
    }

    if let Some(load) = &clip.load
        && (load.hand_short_cm > crate::physics::SHORT_CM || load.weapon_short_deg > crate::physics::SHORT_DEG)
    {
        let part = [("arm", load.arm), ("wrist", load.wrist), ("waist", load.waist), ("legs", load.legs)]
            .into_iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or(("arm", 0.0));
        let at = clip.hits.first().copied().unwrap_or(0.0);
        issues.push(Issue {
            level: "warning",
            code: "too_heavy",
            t: at,
            message: format!(
                "at the hit the hand is {:.0} cm and the weapon {:.0} degrees short of the pose: the {} motor is asked for {:.1} times what it has. Raise `strength`, lighten the load, or give the swing more time and a wider wind-up; leave it if the blow is meant to labour",
                load.hand_short_cm, load.weapon_short_deg, part.0, part.1
            ),
        });
    }
    let shots = shots(clip);
    let impact = impacts(clip);
    if let Some(s) = shots.iter().max_by(|a, b| a.off_deg[0].hypot(a.off_deg[1]).total_cmp(&b.off_deg[0].hypot(b.off_deg[1]))) {
        let [yaw, up] = s.off_deg;
        if yaw.hypot(up) > 5.0 {
            let side = if yaw > 0.0 { "right" } else { "left" };
            let high = if up > 0.0 { "above" } else { "below" };
            issues.push(Issue {
                level: "warning",
                code: "muzzle_off",
                t: s.t,
                message: format!(
                    "at the shot the barrel points {:.0} degrees {side} of and {:.0} degrees {high} where the shot goes ({}): the bullet leaves the muzzle at an angle. {}",
                    yaw.abs(), up.abs(),
                    clip.fires.map_or("where `blade` aims".to_string(), |f| format!("[{:.2}, {:.2}, {:.2}]", f.x, f.y, f.z)),
                    if clip.fires.is_some() { "Make `blade` that direction at the hit, or set `[weapon] fires` to what the game really does" } else { "No arm could hold that aim: move `right_hand` or `right_elbow` until `blade_adjusted` is gone" }
                ),
            });
        }
    }
    // What this kind of motion does on purpose is not judged.
    issues.retain(|i| clip.profile.judges(i.code));
    for i in &mut issues {
        i.level = clip.profile.level(i.level, i.code);
    }
    let held: Vec<(f32, Vec3)> = grips.iter().flatten().copied().collect();
    let grip = (!held.is_empty()).then(|| Grip {
        blade_forearm_deg: crate::measure::percentiles(&held.iter().map(|g| g.0).collect::<Vec<_>>()).map(f32::round),
        wrist_deviation_deg: crate::measure::percentiles(&held.iter().map(|g| g.1.y).collect::<Vec<_>>()).map(f32::round),
        per_frame: grips.iter().zip(&phase).filter_map(|(g, &p)| g.map(|g| [g.0.round() as i16, g.1.y.round() as i16, p as i16])).collect(),
        by_phase: crate::measure::PHASES
            .iter()
            .enumerate()
            .filter_map(|(p, name)| {
                let at: Vec<(f32, Vec3)> = grips.iter().zip(&phase).filter(|(_, q)| **q == p).filter_map(|(g, _)| *g).collect();
                (!at.is_empty()).then(|| {
                    let angle = crate::measure::percentiles(&at.iter().map(|g| g.0).collect::<Vec<_>>()).map(f32::round);
                    let deviation = crate::measure::percentiles(&at.iter().map(|g| g.1.y).collect::<Vec<_>>()).map(f32::round);
                    (name.to_string(), PhaseGrip { frames: at.len(), angle, deviation })
                })
            })
            .collect(),
    });
    let edge = (!edges.is_empty()).then(|| EdgeReport {
        per_frame: edges.iter().map(|e| [e.0 as i16, e.1.round() as i16, e.2 as i16]).collect(),
        by_phase: ["swing", "impact", "follow"]
            .iter()
            .filter_map(|name| {
                let p = crate::measure::PHASES.iter().position(|q| q == name)?;
                let at: Vec<f32> = edges.iter().filter(|e| e.2 == p).map(|e| e.1).collect();
                (!at.is_empty()).then(|| {
                    let [lo, mid, hi] = crate::measure::percentiles(&at).map(f32::round);
                    (name.to_string(), [at.len() as f32, lo, mid, hi, at.iter().copied().fold(0.0, f32::max).round()])
                })
            })
            .collect(),
    });
    // A jump between frames around a blow aimed with `at` is the aim's doing: the hit's key moved
    // and the keys around it did not. Say so, with what it changed, rather than send the author
    // to keys they did not get wrong. A wrong edge, grip or blade at the hit is no such thing:
    // the blow lands badly wherever it lands, and keeps its own warning, with a note of the aim.
    for issue in &mut issues {
        let aimed = clip.hits.iter().zip(&clip.aims).find(|(h, a)| a.is_some() && (issue.t - **h).abs() <= 0.15);
        if let Some((_, Some(aim))) = aimed
            && ["flat_cut", "edge_trails", "grip_off", "blade_adjusted"].contains(&issue.code)
            && (aim.turned_deg >= 5.0 || aim.moved.length() >= 0.03)
        {
            issue.message += &format!(
                " (`at` turned the blade {:.0} degrees and moved the hand {:.0} cm at this hit: fix the hit's own pose for the aimed blow)",
                aim.turned_deg,
                aim.moved.length() * 100.0
            );
        }
        if !["wrist_snap", "limb_snap", "limb_pop"].contains(&issue.code) {
            continue;
        }
        let near = clip.hits.iter().zip(&clip.aims).find(|(h, a)| a.is_some() && (issue.t - **h).abs() <= 0.15);
        let Some((&hit, Some(aim))) = near else { continue };
        if aim.turned_deg < 5.0 && aim.moved.length() < 0.03 {
            continue;
        }
        let pose = clip.key_times.iter().zip(&clip.key_poses).find(|(t, _)| (**t - hit).abs() < 0.01).map_or("the hit", |(_, p)| p.as_str());
        let (b, m) = (aim.blade, aim.moved);
        let part = match aim.part {
            crate::spec::Strike::Weapon | crate::spec::Strike::RightHand => "right_hand",
            crate::spec::Strike::LeftHand => "left_hand",
            crate::spec::Strike::LeftFoot => "left_foot",
            crate::spec::Strike::RightFoot => "right_foot",
        };
        let mut done = Vec::new();
        let mut fix = Vec::new();
        if aim.turned_deg >= 5.0 {
            done.push(format!("turned the blade {:.0} degrees", aim.turned_deg));
            fix.push(format!("`blade = [{:.2}, {:.2}, {:.2}]`", b.x, b.y, b.z));
        }
        if m.length() >= 0.01 {
            done.push(format!("moved `{part}` {:.0} cm", m.length() * 100.0));
            fix.push(format!("`{part}` moved by [{:.2}, {:.2}, {:.2}]", m.x, m.y, m.z));
        }
        issue.message = format!(
            "landing the blow on `at` {} in `{pose}`, and the swing pays for it: {} ({}). The key before it was written for the blow as written: turn or move it toward the aimed hit ({} in `{pose}`) so the swing leads into it, or give the swing more frames, or move `at` toward where the blow lands as written",
            done.join(" and "), issue.message, issue.code, fix.join(", "));
        issue.code = "aim_strain";
    }
    Report {
        coverage: crate::coverage::of(clip),
        edge,
        grip,
        swings,
        tucked_frames: tucks.len(),
        shots,
        impact,
        body: clip.skeleton.volumes,
        load: clip.load.clone(),
        name: clip.name.clone(),
        seconds: (frames.len() - 1) as f32 * dt,
        hit_at: clip.hits.clone(),
        peak_tip_speed_mps: peak.0,
        peak_tip_speed_at: peak.1,
        blade_clearance_cm: clearance.0 * 100.0,
        handle_depth_cm: (butt.0.max(0.0) * 1000.0).round() / 10.0,
        early_travel_cm: (!clip.windup).then(|| {
            let at = (FPS as usize / 10).min(frames.len() - 1);
            frames[at].tip.distance(frames[0].tip) * 100.0
        }),
        foot_slide_cm: slide * 100.0,
        foot_slide_worst: {
            let side = if slid[0].1 >= slid[1].1 { 0 } else { 1 };
            (slid[side].1 > 0.0).then(|| SlideWorst {
                foot: ["left", "right"][side],
                cm: (slid[side].1 * 1000.0).round() / 10.0,
                t: (slid[side].2 * 1000.0).round() / 1000.0,
            })
        },
        max_overreach_cm: over.0 * 100.0,
        max_wrist_bend_deg: wrist.0,
        silhouette_m2: largest,
        body_silhouette_m2: frames.iter().map(|f| silhouette(f, false)).fold(0.0, f32::max),
        swing_turn_deg: swing_turn(clip, Bone::UpperChest).zip(swing_turn(clip, Bone::Hips)).map(|(c, h)| [c.round(), h.round()]),
        stance: std::iter::once(0.0)
            .chain(clip.hits.iter().copied())
            .map(|t| {
                let at = &frames[((t * FPS as f32).round() as usize).min(frames.len() - 1)];
                let gap = |a: Bone, b: Bone| {
                    let d = at.position[a as usize] - at.position[b as usize];
                    (d.x.hypot(d.z) * 100.0).round()
                };
                Stance { t, feet_cm: gap(LFoot, RFoot), knees_cm: gap(LLowerLeg, RLowerLeg) }
            })
            .collect(),
        weight_on_left_at_hit: clip
            .hits
            .iter()
            .map(|t| {
                let at = ((t * FPS as f32).round() as usize).min(frames.len() - 1);
                (left_share(&frames[at]) * 100.0).round() as u8
            })
            .collect(),
        seam_cm: seam,
        chain: chained,
        brace: braced,
        staging: staging(clip),
        issues,
    }
}
