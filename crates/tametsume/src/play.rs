//! A clip played the way the game plays it: a part of the take, a loop over part of that, for
//! as long as the game holds the state, at the game's rate. One clip judged on its own says
//! nothing about the frame the game jumps back to; this plays the schedule tick by tick and
//! measures every jump back against the clip's own largest steps.

use crate::check::Issue;
use crate::compile::{Clip, FPS};
use crate::skeleton::Bone;
use serde::Serialize;

/// A jump back this many cm, and twice the clip's own largest step, is a seam.
pub const SEAM_CM: f32 = 3.0;
/// A joint turning this many degrees in the tick of a jump back, and twice its own largest turn.
pub const SEAM_DEG: f32 = 10.0;

/// How the game plays the clip. Seconds are the clip's own; `seconds` and the ticks are the game's.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Play {
    /// The part of the take the game has: start and end, seconds.
    pub range: Option<[f32; 2]>,
    /// The part it loops, seconds of the clip: played to its end, then from its start again.
    #[serde(rename = "loop")]
    pub looped: Option<[f32; 2]>,
    /// How long the game stays in the state, seconds of game time.
    pub seconds: Option<f32>,
    /// Clip seconds per game second.
    pub rate: f32,
    /// The game takes the pelvis's travel over the floor out of the clip and moves the body
    /// itself (`--in-place`): positions are measured with that travel taken out.
    pub in_place: bool,
}

impl Play {
    pub fn new() -> Play {
        Play { rate: 1.0, ..Play::default() }
    }

    /// `a:b`, seconds.
    pub fn span(text: &str) -> Result<[f32; 2], String> {
        let (a, b) = text.split_once(':').ok_or_else(|| format!("`{text}`: write a span as start:end, seconds"))?;
        let (a, b): (f32, f32) = (a.trim().parse().map_err(|e| format!("`{text}`: {e}"))?, b.trim().parse().map_err(|e| format!("`{text}`: {e}"))?);
        if b <= a {
            return Err(format!("`{text}`: the end comes before the start"));
        }
        Ok([a, b])
    }
}

const PARTS: [(&str, Bone); 6] =
    [("pelvis", Bone::Hips), ("head", Bone::Head), ("left_hand", Bone::LHand), ("right_hand", Bone::RHand), ("left_foot", Bone::LFoot), ("right_foot", Bone::RFoot)];

#[derive(Serialize, Debug, Clone)]
pub struct Wrap {
    /// The game tick that shows the frame jumped back to.
    pub tick: usize,
    pub from_frame: usize,
    pub to_frame: usize,
    /// How far each part moves in that tick, cm (with `in_place`, the pelvis's travel over the
    /// floor taken out, as a game carrying the body does).
    pub step_cm: Vec<(String, f32)>,
    /// The most any joint turns in that tick, degrees.
    pub turn_deg: f32,
}

#[derive(Serialize, Debug, Clone)]
pub struct Played {
    pub play: Play,
    pub ticks: usize,
    /// Clip frame shown at each game tick.
    pub frames: Vec<usize>,
    /// How many times it jumped back.
    pub wraps: Vec<Wrap>,
    /// The largest step of each part between ticks that do not jump back, cm, and the largest
    /// turn of a joint, degrees: what the seams are measured against.
    pub own_step_cm: Vec<(String, f32)>,
    pub own_turn_deg: f32,
    /// The ticks drawn: before and after the worst jump back.
    pub look: Vec<usize>,
}

/// The clip frame shown at each game tick.
pub fn schedule(clip: &Clip, play: &Play) -> Result<Vec<usize>, String> {
    let dt = 1.0 / FPS as f32;
    let last = clip.frames.len() - 1;
    let end = last as f32 * dt;
    let [r0, r1] = play.range.unwrap_or([0.0, end]);
    if r0 < 0.0 || r1 > end + dt {
        return Err(format!("the range {r0}:{r1} lies outside the clip's 0:{end:.3} seconds"));
    }
    let looped = play.looped.or_else(|| clip.looping.then_some([r0, r1]));
    if let Some([a, b]) = looped {
        if a < r0 - 1e-4 || b > r1 + 1e-4 {
            return Err(format!("the loop {a}:{b} lies outside the range {r0}:{r1}"));
        }
    }
    let rate = if play.rate > 0.0 { play.rate } else { 1.0 };
    // Played once, or for a loop to its end and round twice.
    let seconds = play.seconds.unwrap_or(match looped {
        Some([a, b]) => (b - r0 + 2.0 * (b - a)) / rate,
        None => (r1 - r0) / rate,
    });
    let ticks = (seconds * FPS as f32).round() as usize;
    Ok((0..=ticks)
        .map(|k| {
            let mut t = r0 + k as f32 * dt * rate;
            match looped {
                Some([a, b]) if t > b + 1e-5 => t = a + (t - b) % (b - a),
                _ => t = t.min(r1),
            }
            ((t / dt).round() as usize).min(last)
        })
        .collect())
}

pub fn judge(clip: &Clip, play: &Play) -> Result<(Played, Vec<Issue>), String> {
    let frames = schedule(clip, play)?;
    let shown = clip.shown();
    let at = |frame: usize, bone: Bone| {
        let f = &shown[frame];
        let hips = f.position[Bone::Hips as usize];
        let p = f.position[bone as usize];
        if play.in_place { p - glam::Vec3::new(hips.x, 0.0, hips.z) } else { p }
    };
    let turn = |a: usize, b: usize| (0..shown[a].rotation.len()).map(|i| shown[a].rotation[i].angle_between(shown[b].rotation[i]).to_degrees()).fold(0.0f32, f32::max);
    let mut own = [0.0f32; PARTS.len()];
    let mut own_turn = 0.0f32;
    let mut wraps = Vec::new();
    for k in 1..frames.len() {
        let (a, b) = (frames[k - 1], frames[k]);
        let steps: Vec<f32> = PARTS.iter().map(|(_, bone)| at(a, *bone).distance(at(b, *bone)) * 100.0).collect();
        if b < a {
            wraps.push(Wrap { tick: k, from_frame: a, to_frame: b, step_cm: PARTS.iter().zip(&steps).map(|((n, _), s)| (n.to_string(), (s * 10.0).round() / 10.0)).collect(), turn_deg: turn(a, b).round() });
        } else {
            for (o, s) in own.iter_mut().zip(&steps) {
                *o = o.max(*s);
            }
            own_turn = own_turn.max(turn(a, b));
        }
    }
    let mut issues = Vec::new();
    let mut worst: Option<(f32, usize)> = None;
    // Each jump back that is a seam: its tick, what moved, and its size.
    let mut seams: Vec<(usize, Vec<String>, f32, &Wrap)> = Vec::new();
    for w in &wraps {
        let over: Vec<String> = w
            .step_cm
            .iter()
            .zip(&own)
            .filter(|((_, s), o)| *s > SEAM_CM && *s > 2.0 * **o)
            .map(|((n, s), o)| format!("the {} {s:.0} cm (its largest step otherwise {o:.1})", n.replace('_', " ")))
            .collect();
        let turned = w.turn_deg > SEAM_DEG && w.turn_deg > 2.0 * own_turn;
        let size = w.step_cm.iter().map(|s| s.1).fold(0.0f32, f32::max);
        if worst.is_none_or(|(s, _)| size > s) {
            worst = Some((size, w.tick));
        }
        if !over.is_empty() || turned {
            let mut what = over;
            if turned {
                what.push(format!("a joint turns {:.0} degrees (otherwise at most {own_turn:.0})", w.turn_deg));
            }
            seams.push((w.tick, what, size, w));
        }
    }
    if let Some((_, what, _, w)) = seams.iter().max_by(|a, b| a.2.total_cmp(&b.2)) {
        let ticks: Vec<String> = seams.iter().take(6).map(|s| s.0.to_string()).collect();
        issues.push(Issue {
            level: "warning",
            code: "play_seam",
            t: w.to_frame as f32 / FPS as f32,
            message: format!(
                "played as the game plays it, {} of {} jumps back are seams (ticks {}{}); the worst, tick {}, goes from frame {} to frame {}: {}. Make the frame looped back to the pose the loop ends on, or loop where the two already meet",
                seams.len(), wraps.len(), ticks.join(", "), if seams.len() > 6 { ", ..." } else { "" }, w.tick, w.from_frame, w.to_frame, what.join(", ")
            ),
        });
    }
    let look = worst.map_or(Vec::new(), |(_, tick)| vec![tick - 1, tick]);
    let played = Played {
        play: play.clone(),
        ticks: frames.len(),
        own_step_cm: PARTS.iter().zip(&own).map(|((n, _), s)| (n.to_string(), (s * 10.0).round() / 10.0)).collect(),
        own_turn_deg: own_turn.round(),
        wraps,
        look,
        frames,
    };
    Ok((played, issues))
}

/// Two versions of one motion (the source clip and what the game played, or the clip before and
/// after export) further apart than this, cm, for `OFF_FRAMES` frames in a row: `path_off`.
pub const OFF_CM: f32 = 5.0;
pub const OFF_FRAMES: usize = 3;
/// Both moving faster than this, m/s, in opposite directions for `REVERSED_FRAMES` frames in a
/// row: `path_reversed`, a key lost on the way and the limb going back where it came from.
pub const MOVING_MPS: f32 = 0.3;
pub const REVERSED_FRAMES: usize = 2;

const TRACED: [(&str, Bone); 5] = [("head", Bone::Head), ("left_hand", Bone::LHand), ("right_hand", Bone::RHand), ("left_foot", Bone::LFoot), ("right_foot", Bone::RFoot)];

#[derive(Serialize, Debug, Clone)]
pub struct Traced {
    pub part: String,
    /// Furthest apart, cm, and the frame of the first clip.
    pub most_cm: f32,
    pub most_at: usize,
    pub mean_cm: f32,
    /// Frames where the two move opposite ways.
    pub reversed_frames: Vec<usize>,
}

#[derive(Serialize, Debug, Clone)]
pub struct Trace {
    /// Seconds the second clip is shifted by against the first.
    pub offset_s: f32,
    /// Frames of the first clip compared (those the second also has at that time).
    pub frames: usize,
    pub parts: Vec<Traced>,
}

/// A part's place seen from the pelvis, turned with the pelvis's heading: where the game puts
/// and turns the body does not count, how the body moves round its pelvis does.
fn from_pelvis(f: &crate::solve::Solved, bone: Bone) -> glam::Vec3 {
    let hips = f.position[Bone::Hips as usize];
    let forward = f.rotation[Bone::Hips as usize] * glam::Vec3::Z;
    let yaw = forward.x.atan2(forward.z);
    glam::Quat::from_rotation_y(-yaw) * (f.position[bone as usize] - hips)
}

/// Runs of consecutive frames at least `length` long.
fn runs(frames: &[usize], length: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &f in frames {
        match out.last_mut() {
            Some(r) if r.1 + 1 == f => r.1 = f,
            _ => out.push((f, f)),
        }
    }
    out.retain(|r| r.1 - r.0 + 1 >= length);
    out
}

/// The paths of the head, hands and feet of `a` and of `b` on one clock, `b` shifted by `offset`.
pub fn trace(a: &Clip, b: &Clip, offset: f32) -> (Trace, Vec<Issue>) {
    let (fa, fb) = (a.shown(), b.shown());
    let pairs: Vec<(usize, usize)> = (0..fa.len())
        .filter_map(|i| {
            let j = ((i as f32 / FPS as f32 + offset) * FPS as f32).round();
            (j >= 0.0 && (j as usize) < fb.len()).then_some((i, j as usize))
        })
        .collect();
    let mut parts = Vec::new();
    let mut issues = Vec::new();
    for (name, bone) in TRACED {
        let pa: Vec<glam::Vec3> = pairs.iter().map(|&(i, _)| from_pelvis(&fa[i], bone)).collect();
        let pb: Vec<glam::Vec3> = pairs.iter().map(|&(_, j)| from_pelvis(&fb[j], bone)).collect();
        let gaps: Vec<f32> = pa.iter().zip(&pb).map(|(x, y)| x.distance(*y) * 100.0).collect();
        let (most_k, most) = gaps.iter().copied().enumerate().fold((0, 0.0f32), |m, (k, g)| if g > m.1 { (k, g) } else { m });
        let mut reversed = Vec::new();
        for k in 1..pa.len() {
            let (va, vb) = (pa[k] - pa[k - 1], pb[k] - pb[k - 1]);
            let fast = MOVING_MPS / FPS as f32;
            if va.length() > fast && vb.length() > fast && va.dot(vb) < -0.5 * va.length() * vb.length() {
                reversed.push(pairs[k].0);
            }
        }
        let off: Vec<usize> = gaps.iter().enumerate().filter(|(_, g)| **g > OFF_CM).map(|(k, _)| pairs[k].0).collect();
        let label = name.replace('_', " ");
        if let Some(r) = runs(&reversed, REVERSED_FRAMES).first() {
            issues.push(Issue {
                level: "warning",
                code: "path_reversed",
                t: r.0 as f32 / FPS as f32,
                message: format!("the {label} moves the opposite way in the second clip from frame {} to {} of the first: a key lost or reordered on the way (export, import, resampling). Compare the keys of that bone there", r.0, r.1),
            });
        }
        if let Some(r) = runs(&off, OFF_FRAMES).iter().max_by(|x, y| (x.1 - x.0).cmp(&(y.1 - y.0))) {
            issues.push(Issue {
                level: "warning",
                code: "path_off",
                t: r.0 as f32 / FPS as f32,
                message: format!("the {label} leaves the first clip's path by more than {OFF_CM:.0} cm from frame {} to {}, up to {most:.0} cm at frame {}; what was played is not what was written there", r.0, r.1, pairs.get(most_k).map_or(0, |p| p.0)),
            });
        }
        parts.push(Traced {
            part: name.to_string(),
            most_cm: (most * 10.0).round() / 10.0,
            most_at: pairs.get(most_k).map_or(0, |p| p.0),
            mean_cm: if gaps.is_empty() { 0.0 } else { (gaps.iter().sum::<f32>() / gaps.len() as f32 * 10.0).round() / 10.0 },
            reversed_frames: reversed,
        });
    }
    (Trace { offset_s: offset, frames: pairs.len(), parts }, issues)
}
