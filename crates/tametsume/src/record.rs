//! A record of what a game showed: the pose on screen every tick, after its blends, layers, springs
//! and IK, with the clips it asked for and played, where it moved the character and its events
//! (`godot/tametsume_record.gd` writes one). A record is a clip.json with a `record` table, so every
//! check of a clip judges it; this module puts the record's own facts beside the report: which
//! clip was on screen at each warning, a name played from two different files, and the shoe soles
//! as the game skinned them.

use crate::check::Issue;
use crate::compile::FPS;
use crate::profile::Profile;
use crate::skeleton::{Bone, Skeleton};
use glam::{Quat, Vec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize, Default, Clone)]
pub struct Record {
    /// Per tick, the character node's place in the world and its turn about the vertical,
    /// degrees, for a model facing -Z: `[x, y, z, yaw]`. Absent: the clip is in the model's
    /// own space and nothing moved it.
    #[serde(default)]
    pub root: Vec<[f32; 4]>,
    #[serde(default)]
    pub ticks: Vec<Tick>,
    /// Per tick, per foot (left, right), the lowest point of the skinned shoe or foot in the
    /// world, `[x, y, z, vertex]`, the floor at y = 0.
    #[serde(default)]
    pub soles: Vec<[[f32; 4]; 2]>,
    /// The model the game drew, as it names it: file and hash.
    #[serde(default)]
    pub model: Option<Value>,
    /// Per tick, the held prop as it was drawn: the two ends of its long axis in the world,
    /// `[ax, ay, az, bx, by, bz]`, taken from its own mesh.
    #[serde(default)]
    pub prop: Vec<[f32; 6]>,
    /// Per named thing the player sees move (an effect, a shield, a book), per tick:
    /// `[x, y, z, fx, fy, fz, ux, uy, uz, shown]` in the world.
    #[serde(default)]
    pub nodes: std::collections::BTreeMap<String, Vec<[f32; 10]>>,
    /// Per blend shape of the face, its weight per tick.
    #[serde(default)]
    pub face: std::collections::BTreeMap<String, Vec<f32>>,
    /// Per hair strand (or any chain the game's springs move), the chain after the springs,
    /// per tick, with the frame it hangs from.
    #[serde(default)]
    pub strands: std::collections::BTreeMap<String, crate::strands::Strand>,
    /// The tick the strands hang as modelled, before anything moves them (default the first).
    #[serde(default)]
    pub strand_rest: usize,
    /// The game's camera, per tick.
    #[serde(default)]
    pub camera: Vec<crate::camera::Camera>,
    /// The height of the ground under her, per tick (a kerb, a step, a slope), above the floor
    /// the record is measured from. Absent: the floor everywhere. The game says where the ground
    /// is; the body's own height in a jump is never taken for it.
    #[serde(default)]
    pub ground: Vec<f32>,
    /// Each tick the game put her somewhere else (`teleport` events), as `unwarp` laid it back.
    #[serde(default)]
    pub teleports: Vec<Value>,
    /// Per tick, how `unwarp` moved the world, `[yaw, x, y, z]`; empty when nothing was.
    #[serde(default)]
    pub warp: Vec<[f32; 4]>,
    /// Per afterimage (a copy playing the body's clips with a delay), per tick, what it showed.
    /// Kept as the game drew it: never laid back by a teleport.
    #[serde(default)]
    pub ghosts: BTreeMap<String, Vec<Ghost>>,
}

#[derive(Deserialize, Default, Clone)]
pub struct Ghost {
    #[serde(default)]
    pub clip: String,
    #[serde(default)]
    pub time: f32,
    #[serde(default)]
    pub shown: bool,
    /// Left and right hand in the world.
    #[serde(default)]
    pub hands: [[f32; 3]; 2],
    /// The prop's two ends in the world, when it carries one.
    #[serde(default)]
    pub prop: Vec<f32>,
}

/// An effect whose age stands still this many ticks in a row while the game runs is frozen.
pub const STALE_TICKS: usize = 3;

#[derive(Deserialize, Default, Clone)]
pub struct Tick {
    /// The game's clock, seconds.
    #[serde(default)]
    pub t: f32,
    /// Every animation the game asked for in this tick, in order.
    #[serde(default)]
    pub requests: Vec<String>,
    /// What was on screen: each clip with its weight.
    #[serde(default)]
    pub layers: Vec<Layer>,
    /// Game events in this tick (`hit`, `stop`, `air`, `land`, `release`, ...).
    #[serde(default)]
    pub events: Vec<String>,
}

#[derive(Deserialize, Default, Clone)]
pub struct Layer {
    pub clip: String,
    /// The file it was played from, and that file's hash.
    #[serde(default)]
    pub resource: String,
    #[serde(default)]
    pub hash: String,
    /// Where in the clip, seconds, and how fast it ran.
    #[serde(default)]
    pub time: f32,
    #[serde(default = "one")]
    pub speed: f32,
    #[serde(default = "one")]
    pub weight: f32,
    /// What part of the body it drives (`full`, `upper`, ...), as the game names it.
    #[serde(default)]
    pub mask: String,
    /// The clip drawn before this one and how long ago, seconds, the game switched: where the
    /// game cross-fades and cannot say by how much.
    #[serde(default)]
    pub after: String,
    #[serde(default)]
    pub since: Option<f32>,
}

fn one() -> f32 {
    1.0
}

/// The event a game sends in the tick it puts the character somewhere else on purpose (a blink,
/// a dash through a foe, a cut that lands beside the next one).
pub const TELEPORT: &str = "teleport";
/// A root that moves this far in one tick (m) with no `teleport` event was put somewhere, which
/// the record's own world paths then take for motion (`camera::JUMP_M`, the same line).
pub const TELEPORT_M: f32 = crate::camera::JUMP_M;

/// A turn about the vertical (degrees) and a move: how a stretch of the record after a teleport
/// is laid back onto the stretch before it.
#[derive(Clone, Copy)]
struct Rigid {
    yaw: f32,
    at: Vec3,
}

impl Rigid {
    const NONE: Rigid = Rigid { yaw: 0.0, at: Vec3::ZERO };
    fn root(r: &[f32; 4]) -> Rigid {
        Rigid { yaw: r[3], at: Vec3::new(r[0], r[1], r[2]) }
    }
    fn turn(&self) -> Quat {
        Quat::from_rotation_y(self.yaw.to_radians())
    }
    fn then(&self, b: &Rigid) -> Rigid {
        Rigid { yaw: self.yaw + b.yaw, at: self.turn() * b.at + self.at }
    }
    fn inverse(&self) -> Rigid {
        let back = Quat::from_rotation_y(-self.yaw.to_radians());
        Rigid { yaw: -self.yaw, at: -(back * self.at) }
    }
    fn point(&self, p: &mut [f32]) {
        let q = self.turn() * Vec3::new(p[0], p[1], p[2]) + self.at;
        p[..3].copy_from_slice(&q.to_array());
    }
    fn way(&self, d: &mut [f32]) {
        let q = self.turn() * Vec3::new(d[0], d[1], d[2]);
        d[..3].copy_from_slice(&q.to_array());
    }
}

/// Lays every stretch of the record after a `teleport` event back onto the stretch before it, so
/// the world paths run on as if the body had stayed (the one tick of the jump is taken as still):
/// the root, the soles, the prop, the named things, the strands and the camera all move together,
/// and nothing in the body's own pose changes. What stayed behind (a thing the game did not move
/// with her) is then seen as left behind. Returns each teleport: its tick, how far and how much
/// the body was turned.
fn unwarp(value: &mut Value) -> Vec<Value> {
    let Some(record) = value.get_mut("record") else { return vec![] };
    let root: Vec<[f32; 4]> = record.get("root").and_then(|r| serde_json::from_value(r.clone()).ok()).unwrap_or_default();
    let marked: Vec<bool> = (0..root.len())
        .map(|i| record.pointer(&format!("/ticks/{i}/events")).and_then(Value::as_array).is_some_and(|e| e.iter().any(|x| x == TELEPORT)))
        .collect();
    let mut fix = Rigid::NONE;
    let mut fixes = Vec::with_capacity(root.len());
    let mut found = Vec::new();
    for i in 0..root.len() {
        if i > 0 && marked[i] {
            let (a, b) = (Rigid::root(&root[i - 1]), Rigid::root(&root[i]));
            found.push(json!({ "tick": i, "moved_m": a.at.distance(b.at), "turned_deg": ((b.yaw - a.yaw + 540.0).rem_euclid(360.0) - 180.0).abs() }));
            fix = fix.then(&a).then(&b.inverse());
        }
        fixes.push(fix);
    }
    if found.is_empty() {
        return found;
    }
    let each = |list: Option<&mut Value>, f: &dyn Fn(&Rigid, &mut Vec<f32>)| {
        let Some(Value::Array(rows)) = list else { return };
        for (i, row) in rows.iter_mut().enumerate() {
            let Some(fix) = fixes.get(i) else { break };
            if let Ok(mut v) = serde_json::from_value::<Vec<f32>>(row.clone()) {
                f(fix, &mut v);
                *row = json!(v);
            }
        }
    };
    each(record.get_mut("root"), &|fix, r| {
        fix.point(r);
        r[3] += fix.yaw;
    });
    each(record.get_mut("prop"), &|fix, p| {
        fix.point(&mut p[0..3]);
        fix.point(&mut p[3..6]);
    });
    if let Some(Value::Array(rows)) = record.get_mut("soles") {
        for (i, row) in rows.iter_mut().enumerate() {
            for foot in 0..2 {
                if let (Some(fix), Ok(mut v)) = (fixes.get(i), serde_json::from_value::<Vec<f32>>(row[foot].clone())) {
                    fix.point(&mut v);
                    row[foot] = json!(v);
                }
            }
        }
    }
    if let Some(Value::Object(nodes)) = record.get_mut("nodes") {
        for (_, list) in nodes.iter_mut() {
            each(Some(list), &|fix, n| {
                fix.point(&mut n[0..3]);
                fix.way(&mut n[3..6]);
                fix.way(&mut n[6..9]);
            });
        }
    }
    if let Some(Value::Object(strands)) = record.get_mut("strands") {
        for (_, s) in strands.iter_mut() {
            each(s.get_mut("rows"), &|fix, r| {
                fix.point(&mut r[0..3]);
                for k in 0..3 {
                    fix.way(&mut r[3 + 3 * k..6 + 3 * k]);
                }
                let mut k = 12;
                while k + 3 <= r.len() {
                    fix.point(&mut r[k..k + 3]);
                    k += 3;
                }
            });
        }
    }
    if let Some(Value::Array(cams)) = record.get_mut("camera") {
        for (i, c) in cams.iter_mut().enumerate() {
            let Some(fix) = fixes.get(i) else { break };
            for (key, place) in [("at", true), ("forward", false), ("up", false)] {
                if let Ok(mut v) = serde_json::from_value::<Vec<f32>>(c[key].clone()) {
                    if place { fix.point(&mut v) } else { fix.way(&mut v) }
                    c[key] = json!(v);
                }
            }
        }
    }
    record["teleports"] = json!(found);
    record["warp"] = json!(fixes.iter().map(|f| [f.yaw, f.at.x, f.at.y, f.at.z]).collect::<Vec<_>>());
    found
}

/// The record in a clip.json, if it has one, with each stretch after a teleport laid back onto
/// the one before it (`unwarp`).
pub fn of(text: &str) -> Result<Option<Record>, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    unwarp(&mut value);
    match value.get("record") {
        None | Some(Value::Null) => Ok(None),
        Some(r) => serde_json::from_value(r.clone()).map(Some).map_err(|e| format!("record: {e}")),
    }
}

/// The skeleton the record was taken on, when it carries one (`skeleton`: joint name to rest
/// place, facing -Z).
pub fn skeleton(text: &str) -> Result<Option<Skeleton>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match value.get("skeleton") {
        None | Some(Value::Null) => Ok(None),
        Some(s) => Skeleton::load(&s.to_string()).map(Some).map_err(|e| format!("skeleton: {e}")),
    }
}

/// The clip.json with the record's root carried into the pose, so the body is judged where the
/// game put it: every bone turned by the node's yaw, the hips moved with the node.
pub fn in_world(text: &str, skeleton: &Skeleton) -> Result<String, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    unwarp(&mut value);
    let root: Vec<[f32; 4]> = match value.pointer("/record/root") {
        Some(r) => serde_json::from_value(r.clone()).map_err(|e| format!("record.root: {e}"))?,
        None => return Ok(text.to_string()),
    };
    if root.is_empty() {
        return Ok(text.to_string());
    }
    let rest = skeleton.rest[Bone::Hips as usize];
    let height = rest.y;
    let frames = value["rotations"].as_array().map_or(0, Vec::len);
    if root.len() != frames {
        return Err(format!("record.root has {} ticks, the clip {frames} frames", root.len()));
    }
    let ground: Vec<f32> = value.pointer("/record/ground").and_then(|g| serde_json::from_value(g.clone()).ok()).unwrap_or_default();
    for (i, r) in root.iter().enumerate() {
        let turn = Quat::from_rotation_y(r[3].to_radians());
        // On a kerb or a step the body is judged against the ground under it, not the floor.
        let place = Vec3::new(r[0], r[1] - ground.get(i).copied().unwrap_or(0.0), r[2]);
        if let Some(row) = value["rotations"][i].as_array_mut() {
            for q in row.iter_mut() {
                let a: [f32; 4] = serde_json::from_value(q.clone()).map_err(|e| e.to_string())?;
                *q = json!((turn * Quat::from_array(a)).normalize().to_array());
            }
        }
        let offset: [f32; 3] = value["hips"].get(i).map_or(Ok([0.0; 3]), |h| serde_json::from_value(h.clone())).map_err(|e| e.to_string())?;
        let hips = place + turn * (rest + Vec3::from(offset) * height);
        let hips_list = value["hips"].as_array_mut().ok_or("the record has no hips")?;
        hips_list[i] = json!(((hips - rest) / height).to_array());
    }
    Ok(value.to_string())
}

/// Sole heights under this, metres, for 2 ticks running, are the shoe in the floor; between
/// this and `SOLE_TOUCH` only a hint.
const SOLE_SUNK: f32 = 0.015;
/// A sole point under this height, metres, is on the floor.
const SOLE_TOUCH: f32 = 0.005;
/// A sole this near the floor, metres, carries weight: the support timeline's line between a
/// planted and a lifted foot. Wider than `SOLE_TOUCH`, which judges a slide along the floor.
const SOLE_CARRIES: f32 = 0.012;

/// A palm this near the prop's axis, metres, is on it: a fist round a haft holds it about this
/// far from the point the tool takes for the palm (`hand_off_haft` uses the same).
const ON_PROP: f32 = 0.06;
/// Fingers that bend less than this, degrees from the back of the hand to the last joint of the
/// middle finger, are open: a fist round a haft bends them 150 or more, a relaxed hand about 50.
const OPEN_FINGERS: f32 = 70.0;
/// How long a hand told to take hold may take to reach the prop when the game does not say.
const REGRIP_S: f32 = 0.1;

/// Each stretch a foot carries weight (its sole within `SOLE_CARRIES` of the ground under it):
/// its ticks, how often the lowest point of the sole changed (rolling heel to ball is a change),
/// how far the same point moved on the floor (every step, and only those over the slide step),
/// how far the toe joint went, where the body went and turned, and whether the foot turned on a
/// point that stayed put (a pivot) or dragged.
fn spans(record: &Record, clip: &crate::compile::Clip, foot: usize, sole: &dyn Fn(usize, usize) -> [f32; 4], air: &dyn Fn(usize) -> bool) -> Vec<Value> {
    let n = record.soles.len();
    let carries: Vec<bool> = (0..n).map(|i| sole(i, foot)[1] < SOLE_CARRIES && !air(i)).collect();
    let (toe, ankle) = if foot == 0 { (Bone::LToe, Bone::LFoot) } else { (Bone::RToe, Bone::RFoot) };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if !carries[i] {
            i += 1;
            continue;
        }
        let from = i;
        while i < n && carries[i] {
            i += 1;
        }
        let to = i - 1;
        let (mut changes, mut same, mut over_step, mut pivot_drift) = (0, 0.0f32, 0.0f32, 0.0f32);
        let mut supports: Vec<(usize, &str)> = Vec::new();
        let mut anchor: Option<(f32, Vec3)> = None;
        for k in from..=to {
            let s = sole(k, foot);
            let here = Vec3::new(s[0], 0.0, s[2]);
            // Heel or ball: which end of the foot the lowest point lies nearer.
            if let Some(f) = clip.frames.get(k) {
                let (a, t) = (f.position[ankle as usize], f.position[toe as usize]);
                let along = (here - Vec3::new(a.x, 0.0, a.z)).dot((Vec3::new(t.x, 0.0, t.z) - Vec3::new(a.x, 0.0, a.z)).normalize_or_zero());
                let end = if along > Vec3::new(t.x - a.x, 0.0, t.z - a.z).length() * 0.5 { "ball" } else { "heel" };
                if supports.last().is_none_or(|l| l.1 != end) {
                    supports.push((k, end));
                }
            }
            match anchor {
                Some((v, p)) if v == s[3] => {
                    let step = here.distance(p);
                    same += step;
                    if step > clip.profile.foot_slide_step_cm / 100.0 {
                        over_step += step;
                    }
                    pivot_drift = pivot_drift.max(step);
                    anchor = Some((v, here));
                }
                _ => {
                    if anchor.is_some() {
                        changes += 1;
                    }
                    anchor = Some((s[3], here));
                }
            }
        }
        let at = |k: usize, b: Bone| clip.frames.get(k).map_or(Vec3::ZERO, |f| f.position[b as usize]);
        let toe_travel: f32 = (from + 1..=to).map(|k| { let d = at(k, toe) - at(k - 1, toe); Vec3::new(d.x, 0.0, d.z).length() }).sum();
        let root = |k: usize| record.root.get(k).copied().unwrap_or([0.0; 4]);
        let (r0, r1) = (root(from), root(to));
        let turned = ((r1[3] - r0[3] + 540.0).rem_euclid(360.0) - 180.0).abs();
        out.push(json!({
            "from": from, "to": to, "ticks": to - from + 1, "middle": (from + to) / 2,
            "lowest_point_changes": changes,
            "same_point_cm": (same * 1000.0).round() / 10.0,
            "same_point_over_step_cm": (over_step * 1000.0).round() / 10.0,
            "toe_travel_cm": (toe_travel * 1000.0).round() / 10.0,
            "root_moved_cm": (Vec3::new(r1[0] - r0[0], 0.0, r1[2] - r0[2]).length() * 1000.0).round() / 10.0,
            "root_turned_deg": turned.round(),
            "support": supports.iter().map(|(k, e)| json!([k, e])).collect::<Vec<_>>(),
            // The toe swept round while the point it stood on stayed: a pivot, not a slide.
            "pivot": toe_travel > 0.03 && pivot_drift < clip.profile.foot_slide_step_cm / 100.0,
        }));
    }
    out
}

/// What a hand was told to do, from the record's `hold:<hand>[:<seconds>]` and
/// `release:<hand>` events.
#[derive(Clone, Copy, PartialEq)]
enum Intent {
    Free,
    /// Hold from this tick, reaching the prop within that many ticks.
    Hold(usize, usize),
}

/// Each hand against the prop, tick by tick: the state, the distance, intervals and issues.
fn hands(record: &Record, clip: &crate::compile::Clip, profile: &Profile, new: &mut Vec<Issue>) -> Value {
    use crate::skeleton::finger;
    let dt = 1.0 / FPS as f32;
    let n = record.prop.len().min(clip.frames.len());
    let mut out = Vec::new();
    for side in 0..2 {
        let name = if side == 0 { "left" } else { "right" };
        let hand = if side == 0 { Bone::LHand } else { Bone::RHand } as usize;
        let mut intent = Intent::Free;
        let mut rows: Vec<(&str, f32)> = Vec::with_capacity(n);
        // This hold: whether the hand has been on yet, the current run off it and the worst.
        let (mut reached, mut off_run, mut worst_off) = (false, 0usize, (0usize, 0usize, 0.0f32));
        let (mut open_run, mut worst_open) = (0usize, (0usize, 0usize, 0.0f32));
        // Holds not reached in time: told at, seen at, still that far off (0 once on), allowed ticks.
        let mut late: Vec<(usize, usize, f32, usize)> = Vec::new();
        for i in 0..n {
            for e in record.ticks.get(i).map_or(&[][..], |t| &t.events[..]) {
                let mut parts = e.split(':');
                match (parts.next(), parts.next()) {
                    (Some("hold"), Some(h)) if h == name || h == "both" => {
                        let within = parts.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(REGRIP_S);
                        if !matches!(intent, Intent::Hold(..)) {
                            intent = Intent::Hold(i, (within / dt).round() as usize);
                            reached = false;
                        }
                    }
                    (Some("release"), Some(h)) if h == name || h == "both" => intent = Intent::Free,
                    _ => {}
                }
            }
            let f = &clip.frames[i];
            let palm = f.position[hand] + f.rotation[hand] * crate::solve::palm(&clip.skeleton, side);
            let p = record.prop[i];
            let (a, b) = (Vec3::new(p[0], p[1], p[2]), Vec3::new(p[3], p[4], p[5]));
            let along = ((palm - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
            let d = palm.distance(a + (b - a) * along);
            let on = d < ON_PROP;
            // How far the middle finger bends: the back of the hand against its last bone.
            let back = (f.position[finger(side, 2, 0)] - f.position[hand]).normalize_or_zero();
            let tip = (f.position[finger(side, 2, 2)] - f.position[finger(side, 2, 1)]).normalize_or_zero();
            let curl = back.dot(tip).clamp(-1.0, 1.0).acos().to_degrees();
            let state = match intent {
                Intent::Free => if on { "touch" } else { "free" },
                Intent::Hold(since, within) => {
                    if on {
                        if !reached && i > since + within {
                            late.push((since, i, 0.0, within));
                        }
                        reached = true;
                        "hold"
                    } else if !reached && i <= since + within {
                        "approach"
                    } else {
                        "off"
                    }
                }
            };
            // A hand that held and lost it, run by run.
            if state == "off" && reached {
                off_run += 1;
                if off_run > worst_off.0 || (off_run == worst_off.0 && d > worst_off.2) {
                    worst_off = (off_run, i + 1 - off_run, worst_off.2.max(d));
                }
            } else {
                off_run = 0;
            }
            if state == "hold" && curl < OPEN_FINGERS {
                open_run += 1;
                if open_run > worst_open.0 {
                    worst_open = (open_run, i + 1 - open_run, curl);
                }
            } else {
                open_run = 0;
            }
            // Never reached within the hold's time: report once, at its deadline.
            if let Intent::Hold(since, within) = intent
                && !reached
                && i == since + within + 1
            {
                late.push((since, i, d, within));
            }
            rows.push((state, d));
        }
        if worst_off.0 >= profile.grip_frames {
            new.push(Issue { level: "warning", code: "hand_off_prop", t: worst_off.1 as f32 * dt, message: format!(
                "the {name} hand, told to hold, leaves the prop for {} ticks from tick {}, {:.0} cm from its axis at most; keep it on the haft there, or `release` it on purpose",
                worst_off.0, worst_off.1, worst_off.2 * 100.0) });
        }
        // Each late hold once: the tick it arrived, or how far it still was at the deadline.
        let mut told = std::collections::BTreeSet::new();
        for (since, at, d, within) in late {
            if !told.insert(since) {
                continue;
            }
            let message = if d > 0.0 {
                format!("the {name} hand was told to take hold at tick {since} and is still {:.0} cm off the prop at tick {at}; bring it there sooner or give it longer (`hold:{name}:<seconds>`)", d * 100.0)
            } else {
                format!("the {name} hand was told to take hold at tick {since} within {:.0} ms and reaches the prop only at tick {at}, {:.0} ms late", within as f32 * dt * 1000.0, (at - since - within) as f32 * dt * 1000.0)
            };
            new.push(Issue { level: "warning", code: "late_regrip", t: since as f32 * dt, message });
        }
        if worst_open.0 >= profile.grip_frames {
            new.push(Issue { level: "hint", code: "open_grip", t: worst_open.1 as f32 * dt, message: format!(
                "the {name} hand is on the prop for {} ticks from tick {} with its fingers open ({:.0} degrees); close them round the haft, or let go",
                worst_open.0, worst_open.1, worst_open.2) });
        }
        // The ticks as intervals of one state.
        let mut spans: Vec<Value> = Vec::new();
        let mut start = 0;
        for i in 1..=rows.len() {
            if i == rows.len() || rows[i].0 != rows[start].0 {
                let far = rows[start..i].iter().map(|r| r.1).fold(0.0f32, f32::max);
                let near = rows[start..i].iter().map(|r| r.1).fold(f32::MAX, f32::min);
                spans.push(json!({ "state": rows[start].0, "from": start, "to": i - 1, "cm": [(near * 1000.0).round() / 10.0, (far * 1000.0).round() / 10.0] }));
                start = i;
            }
        }
        out.push(json!({ "hand": name, "spans": spans }));
    }
    json!(out)
}

/// The record's facts beside a report of its pose: what was on screen at each issue, the clips
/// played, the soles, the hands on the prop; new issues are added to `issues`.
pub fn judge(record: &Record, clip: &crate::compile::Clip, issues: &mut Vec<Issue>) -> Value {
    let frames = clip.frames.len();
    let profile = &clip.profile;
    let dt = 1.0 / FPS as f32;
    let tick = |t: f32| ((t / dt).round() as usize).min(frames.saturating_sub(1));
    let mut new = Vec::new();

    // Each clip name and every file it was played from.
    let mut played: BTreeMap<&str, (BTreeMap<&str, &str>, usize, usize, usize)> = BTreeMap::new();
    for (i, t) in record.ticks.iter().enumerate() {
        for l in &t.layers {
            let e = played.entry(l.clip.as_str()).or_insert((BTreeMap::new(), i, i, 0));
            e.0.insert(if l.hash.is_empty() { "?" } else { l.hash.as_str() }, l.resource.as_str());
            e.2 = i;
            e.3 += 1;
        }
    }
    for (name, (files, first, ..)) in &played {
        let hashed: Vec<_> = files.iter().filter(|f| *f.0 != "?").collect();
        if hashed.len() > 1 {
            let list: Vec<String> = hashed.iter().map(|(h, r)| format!("{r} ({})", &h[..h.len().min(12)])).collect();
            new.push(Issue { level: "warning", code: "name_clash", t: *first as f32 * dt, message: format!(
                "`{name}` was played from {} different files: {}. A check of one of them says nothing of the other; give each its own name or rebuild what the game loads",
                hashed.len(), list.join(", ")) });
        }
    }

    // The soles, as the game skinned them, above the ground under them.
    let sole = |i: usize, foot: usize| -> [f32; 4] {
        let mut s = record.soles[i][foot];
        s[1] -= record.ground.get(i).copied().unwrap_or(0.0);
        s
    };
    let air_at = |i: usize| record.ticks.get(i).is_some_and(|t| t.events.iter().any(|e| e == "air"));
    let mut soles = Vec::new();
    let mut contacts = Vec::new();
    if !record.soles.is_empty() {
        for foot in 0..2 {
            let side = if foot == 0 { "left" } else { "right" };
            let (mut lowest, mut at, mut sunk_run, mut worst_run) = (f32::MAX, 0usize, 0usize, (0usize, 0usize));
            // Every stretch of one point of the sole dragged along the floor: (from, to, metres).
            let mut stretches: Vec<(usize, usize, f32)> = Vec::new();
            let mut run: Option<(usize, usize, f32)> = None;
            for i in 0..record.soles.len() {
                let s = sole(i, foot);
                let y = s[1];
                if y < lowest {
                    (lowest, at) = (y, i);
                }
                if y < -SOLE_SUNK {
                    sunk_run += 1;
                    if sunk_run > worst_run.0 {
                        worst_run = (sunk_run, i + 1 - sunk_run);
                    }
                } else {
                    sunk_run = 0;
                }
                // The same point of the sole on the floor two ticks running: how far it moved.
                if i > 0 {
                    let p = sole(i - 1, foot);
                    let touching = y < SOLE_TOUCH && p[1] < SOLE_TOUCH && s[3] == p[3];
                    let step = Vec3::new(s[0] - p[0], 0.0, s[2] - p[2]).length();
                    if touching && !air_at(i) && step > profile.foot_slide_step_cm / 100.0 {
                        let r = run.get_or_insert((i - 1, i, 0.0));
                        r.1 = i;
                        r.2 += step;
                    } else if let Some(r) = run.take() {
                        stretches.push(r);
                    }
                }
            }
            stretches.extend(run.take());
            let over: Vec<&(usize, usize, f32)> = stretches.iter().filter(|r| r.2 > profile.foot_slide_cm / 100.0).collect();
            let slid = stretches.iter().map(|r| r.2).fold(0.0f32, f32::max);
            if worst_run.0 >= 2 {
                new.push(Issue { level: "warning", code: "sole_in_floor", t: worst_run.1 as f32 * dt, message: format!(
                    "the {side} shoe sinks into the floor for {} ticks, {:.0} mm deep at its lowest (tick {at}), as the game skinned it; raise that foot or the hips there",
                    worst_run.0, -lowest * 1000.0) });
            } else if lowest < -SOLE_TOUCH {
                new.push(Issue { level: "hint", code: "sole_in_floor", t: at as f32 * dt, message: format!(
                    "the {side} shoe dips {:.0} mm into the floor at tick {at}", -lowest * 1000.0) });
            }
            // Each stretch its own warning, so a fix of one is not taken for a fix of all.
            for r in over.iter().take(6) {
                new.push(Issue { level: "warning", code: "sole_slide", t: r.0 as f32 * dt, message: format!(
                    "the {side} shoe slides {:.1} cm along the floor on one point of its sole from tick {} to {}{}; plant it, or lift it while it moves",
                    r.2 * 100.0, r.0, r.1, if over.len() > 1 { format!(" (one of {} such stretches)", over.len()) } else { String::new() }) });
            }
            soles.push(json!({ "foot": side, "lowest_mm": (lowest * 1000.0).round(), "lowest_tick": at, "slide_cm": (slid * 1000.0).round() / 10.0,
                "slides": stretches.iter().filter(|r| r.2 > 0.005).map(|r| json!({ "from": r.0, "to": r.1, "cm": (r.2 * 1000.0).round() / 10.0, "warned": r.2 > profile.foot_slide_cm / 100.0 })).collect::<Vec<_>>() }));
            contacts.push(json!({ "foot": side, "spans": spans(record, clip, foot, &sole, &air_at) }));
        }
    }
    let held = if record.prop.is_empty() { Value::Null } else { hands(record, clip, profile, &mut new) };
    // A root put somewhere in one tick that the game did not call a teleport: every world path
    // after it (the soles, the swing, a trace) takes the jump for motion.
    let jumps: Vec<(usize, f32)> = record.root.windows(2).enumerate()
        .map(|(i, w)| (i + 1, Vec3::new(w[0][0], w[0][1], w[0][2]).distance(Vec3::new(w[1][0], w[1][1], w[1][2]))))
        .filter(|j| j.1 > TELEPORT_M).collect();
    if let Some(&(at, m)) = jumps.first() {
        new.push(Issue { level: "hint", code: "teleport_unmarked", t: at as f32 * dt, message: format!(
            "the character was put {m:.1} m away in one tick at tick {at} ({} such ticks) and the game sent no `teleport`: the soles, the swing and every world path take the jump for motion. Send `teleport` in that tick if it was put there on purpose", jumps.len()) });
    }
    let ghost_summary = if record.ghosts.is_empty() { Value::Null } else { ghosts(record, clip, &mut new) };
    for i in new {
        if profile.judges(i.code) {
            issues.push(Issue { level: profile.level(i.level, i.code), ..i });
        }
    }

    // Which feet carry the body, tick by tick, as spans; an issue says which carried then.
    let support_at = |i: usize| -> &'static str {
        if i >= record.soles.len() {
            return "";
        }
        match (sole(i, 0)[1] < SOLE_CARRIES, sole(i, 1)[1] < SOLE_CARRIES) {
            (true, true) => "both",
            (true, false) => "left",
            (false, true) => "right",
            (false, false) => "none",
        }
    };
    let mut support: Vec<Value> = Vec::new();
    let mut start = 0;
    for i in 1..=record.soles.len() {
        if i == record.soles.len() || support_at(i) != support_at(start) {
            let air = (start..i).any(|k| record.ticks.get(k).is_some_and(|t| t.events.iter().any(|e| e == "air")));
            support.push(json!({ "feet": support_at(start), "from": start, "to": i - 1, "air_event": air }));
            start = i;
        }
    }

    // Each named thing: how long it was shown and its largest move in one tick, with what was
    // on screen then (a shield that leaps when the clip under it changes).
    let node_summary: serde_json::Map<String, Value> = record
        .nodes
        .iter()
        .map(|(k, rows)| {
            let shown = rows.iter().filter(|r| r[9] > 0.5).count();
            let jump = rows
                .windows(2)
                .enumerate()
                .filter(|(_, w)| w[0][9] > 0.5 && w[1][9] > 0.5)
                .map(|(i, w)| (i + 1, Vec3::new(w[1][0], w[1][1], w[1][2]).distance(Vec3::new(w[0][0], w[0][1], w[0][2]))))
                .max_by(|a, b| a.1.total_cmp(&b.1));
            (k.clone(), json!({ "shown_ticks": shown, "largest_tick_move": jump.map(|(i, d)| json!({ "tick": i, "cm": (d * 1000.0).round() / 10.0 })) }))
        })
        .collect();
    // Each effect the game said the age of (`age:<name>:<seconds>`): when it was alive, how old
    // it got, the tick it last aged in. An effect whose age stands still while the game runs
    // (no `stop` event: not a hit-stop) is drawn frozen, a flash left on screen after it ended.
    let mut ages: BTreeMap<String, Vec<(usize, f32)>> = BTreeMap::new();
    for (i, t) in record.ticks.iter().enumerate() {
        for e in &t.events {
            if let Some((name, age)) = e.strip_prefix("age:").and_then(|r| r.rsplit_once(':')) {
                if let Ok(age) = age.parse::<f32>() {
                    ages.entry(name.to_string()).or_default().push((i, age));
                }
            }
        }
    }
    let stopped = |i: usize| record.ticks.get(i).is_some_and(|t| t.events.iter().any(|e| e == "stop" || e == "pause"));
    let effects: serde_json::Map<String, Value> = ages
        .iter()
        .map(|(name, rows)| {
            let mut stale: Vec<usize> = Vec::new();
            let mut aged = rows[0].0;
            for w in rows.windows(2) {
                if w[1].0 == w[0].0 + 1 && (w[1].1 - w[0].1).abs() < 1e-5 && !stopped(w[1].0) {
                    stale.push(w[1].0);
                } else if (w[1].1 - w[0].1).abs() >= 1e-5 {
                    aged = w[1].0;
                }
            }
            let run = {
                let mut best = (0usize, 0usize);
                let mut cur = (0usize, 0usize);
                for (k, &t) in stale.iter().enumerate() {
                    cur = if k > 0 && stale[k - 1] + 1 == t { (cur.0, cur.1 + 1) } else { (t, 1) };
                    if cur.1 > best.1 {
                        best = cur;
                    }
                }
                best
            };
            if run.1 >= STALE_TICKS {
                issues.push(Issue {
                    level: "warning",
                    code: "effect_stale",
                    t: run.0 as f32 / FPS as f32,
                    message: format!(
                        "the effect `{name}` stops ageing at {:.3} s from tick {} for {} ticks while the game runs (no `stop` event): it is drawn frozen, left on screen after it should have faded. Advance its clock every tick, or send `stop` where the freeze is meant",
                        rows.iter().find(|r| r.0 + 1 == run.0).map_or(0.0, |r| r.1), run.0 - 1, run.1 + 1
                    ),
                });
            }
            (name.clone(), json!({ "first_tick": rows[0].0, "last_tick": rows[rows.len() - 1].0, "first_age": rows[0].1, "oldest": rows.iter().map(|r| r.1).fold(0.0f32, f32::max), "last_aged_tick": aged, "still_ticks": stale.len() }))
        })
        .collect();
    // Each face shape: its strongest weight and its largest change in one tick (a face that
    // snaps to an expression instead of reaching it).
    let face_summary: serde_json::Map<String, Value> = record
        .face
        .iter()
        .map(|(k, w)| {
            let peak = w.iter().copied().fold(0.0f32, f32::max);
            let snap = w.windows(2).enumerate().map(|(i, p)| (i + 1, (p[1] - p[0]).abs())).max_by(|a, b| a.1.total_cmp(&b.1));
            (k.clone(), json!({ "peak": (peak * 100.0).round() / 100.0, "largest_tick_change": snap.map(|(i, d)| json!({ "tick": i, "by": (d * 100.0).round() / 100.0 })) }))
        })
        .collect();

    // What was on screen at each issue.
    let shown = |i: usize| -> Value {
        let Some(t) = record.ticks.get(i) else { return Value::Null };
        let layers: Vec<String> = t
            .layers
            .iter()
            .filter(|l| l.weight > 0.005)
            .map(|l| {
                let mut s = format!("{}@{:.3}s", l.clip, l.time);
                if (l.weight - 1.0).abs() > 0.005 {
                    s += &format!(" x{:.2}", l.weight);
                }
                if !l.mask.is_empty() && l.mask != "full" {
                    s += &format!(" [{}]", l.mask);
                }
                if let Some(since) = l.since.filter(|s| *s < 0.5 && !l.after.is_empty()) {
                    s += &format!(" ({since:.2} s after {})", l.after);
                }
                s
            })
            .collect();
        let blending = t.layers.iter().filter(|l| l.weight > 0.005 && l.weight < 0.995).count() > 0;
        // Asked for something this tick that is not what was drawn.
        let hidden: Vec<&String> = t.requests.iter().filter(|r| !t.layers.iter().any(|l| &l.clip == *r)).collect();
        let mut v = json!({ "tick": i, "game_t": t.t, "shown": layers, "blending": blending, "requests": t.requests, "not_shown": hidden, "events": t.events, "support": support_at(i) });
        let face: serde_json::Map<String, Value> =
            record.face.iter().filter_map(|(k, w)| w.get(i).filter(|w| **w > 0.1).map(|w| (k.clone(), json!((w * 100.0).round() / 100.0)))).collect();
        if !face.is_empty() {
            v["face"] = json!(face);
        }
        // Where each shown thing is from the pelvis, cm in the world.
        let pelvis = clip.frames.get(i).map(|f| f.position[Bone::Hips as usize]);
        let near: serde_json::Map<String, Value> = record
            .nodes
            .iter()
            .filter_map(|(k, rows)| {
                let r = rows.get(i).filter(|r| r[9] > 0.5)?;
                let d = Vec3::new(r[0], r[1], r[2]) - pelvis?;
                Some((k.clone(), json!([(d.x * 100.0).round(), (d.y * 100.0).round(), (d.z * 100.0).round()])))
            })
            .collect();
        if !near.is_empty() {
            v["nodes_from_pelvis_cm"] = json!(near);
        }
        v
    };
    // Whether the camera saw her, and whether the named things went where she was put.
    let events_at = |t: usize| record.ticks.get(t).map_or(Vec::new(), |k| k.events.clone());
    let view = (!record.camera.is_empty() || !record.nodes.is_empty()).then(|| crate::camera::judge(&record.camera, &clip.frames, &record.nodes, &events_at, issues));
    // Hair and other chains after the springs, judged before each issue is laid on the screen.
    let strands = (!record.strands.is_empty()).then(|| crate::strands::judge(&record.strands, record.strand_rest, issues).0);
    let at_issues: Vec<Value> = issues
        .iter()
        .map(|i| {
            let mut v = shown(tick(i.t));
            if let Some(o) = v.as_object_mut() {
                o.insert("code".into(), json!(i.code));
            }
            v
        })
        .collect();

    // What this record cannot say.
    let mut unchecked = Vec::new();
    if record.camera.is_empty() {
        unchecked.push(json!({ "what": "off_camera", "why": "the record has no camera (`rec.camera`): whether she was in the picture is not known" }));
    }
    if record.strands.is_empty() {
        unchecked.push(json!({ "what": "strand_fold, strand_stretch, strands_swap", "why": "the record has no hair strands after the springs (`rec.strand`)" }));
    }
    if record.soles.is_empty() {
        unchecked.push(json!({ "what": "sole_in_floor, sole_slide", "why": "the record has no skinned soles; the feet are judged by their joints only" }));
    }
    if record.root.is_empty() {
        unchecked.push(json!({ "what": "travel", "why": "the record has no root: feet and hips are judged in the model's own space" }));
    }
    if record.ticks.iter().all(|t| t.layers.is_empty()) {
        unchecked.push(json!({ "what": "clips on screen", "why": "the record names no layers: issues cannot be laid on clips or blends" }));
    }
    if record.ticks.iter().all(|t| t.layers.iter().all(|l| l.hash.is_empty())) {
        unchecked.push(json!({ "what": "name_clash", "why": "no layer gives its file's hash" }));
    }
    if record.prop.is_empty() {
        unchecked.push(json!({ "what": "hand_off_prop, late_regrip, open_grip", "why": "the record has no prop" }));
    } else if !record.ticks.iter().any(|t| t.events.iter().any(|e| e.starts_with("hold:"))) {
        unchecked.push(json!({ "what": "hand_off_prop, late_regrip", "why": "no hand was told to hold (`hold:<hand>` events): the distances are reported, not judged" }));
    }
    let played: Vec<Value> = played
        .iter()
        .map(|(name, (files, first, last, ticks))| {
            json!({ "clip": name, "first_tick": first, "last_tick": last, "ticks": ticks,
                    "files": files.iter().map(|(h, r)| json!({ "resource": r, "hash": h })).collect::<Vec<_>>() })
        })
        .collect();
    json!({ "ticks": frames, "model": record.model, "played": played, "soles": soles, "contacts": contacts, "support": support, "hands": held, "nodes": node_summary, "face": face_summary, "effects": effects, "strands": strands, "camera": view, "teleports": record.teleports, "ghosts": ghost_summary, "at_issues": at_issues, "unchecked": unchecked })
}

/// An afterimage this far (m) from the body at the moment of the clip it shows, a hand or the
/// prop, was not made from what the body showed (`ghost_off`, a hint).
pub const GHOST_OFF_M: f32 = 0.05;

/// Each afterimage laid against the body: every stretch it is shown, the clip and time it shows
/// as it appears, the body's tick that showed the same moment of the same clip, the delay
/// between them, and how far its hands and prop were then from where the body's were, and at
/// most over the stretch. Positions are compared as the game drew them, before any teleport was
/// laid back.
pub fn ghosts(record: &Record, clip: &crate::compile::Clip, issues: &mut Vec<Issue>) -> Value {
    let dt = 1.0 / FPS as f32;
    let raw = |tick: usize, p: Vec3| -> Vec3 {
        match record.warp.get(tick) {
            Some(w) => {
                let back = Rigid { yaw: w[0], at: Vec3::new(w[1], w[2], w[3]) }.inverse();
                back.turn() * p + back.at
            }
            None => p,
        }
    };
    // The body's tick that showed `clip` at `time`, the nearest within two ticks of clip time.
    let shown_by_body = |name: &str, time: f32, before: usize| -> Option<usize> {
        record.ticks.iter().enumerate().take(before + 1)
            .filter_map(|(i, t)| t.layers.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)).filter(|l| l.clip == name).map(|l| (i, (l.time - time).abs())))
            .filter(|(_, d)| *d <= 2.0 * dt)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let hands_at = |i: usize| -> Option<[Vec3; 2]> {
        let f = clip.frames.get(i)?;
        Some([raw(i, f.position[Bone::LHand as usize]), raw(i, f.position[Bone::RHand as usize])])
    };
    let prop_at = |i: usize| -> Option<[Vec3; 2]> {
        let p = record.prop.get(i)?;
        Some([raw(i, Vec3::new(p[0], p[1], p[2])), raw(i, Vec3::new(p[3], p[4], p[5]))])
    };
    let mut out = BTreeMap::new();
    for (label, rows) in &record.ghosts {
        let mut stretches = Vec::new();
        let mut i = 0;
        while i < rows.len() {
            if !rows[i].shown {
                i += 1;
                continue;
            }
            let from = i;
            while i < rows.len() && rows[i].shown {
                i += 1;
            }
            let to = i - 1;
            let (mut worst_hand, mut worst_prop) = (0.0f32, 0.0f32);
            let mut first: Option<(usize, f32, Option<f32>)> = None;
            let mut unmatched = 0;
            for g in from..=to {
                let row = &rows[g];
                let Some(b) = shown_by_body(&row.clip, row.time, g) else {
                    unmatched += 1;
                    continue;
                };
                let hand = hands_at(b).map_or(0.0, |h| h[0].distance(Vec3::from(row.hands[0])).max(h[1].distance(Vec3::from(row.hands[1]))));
                let prop = (row.prop.len() == 6).then(|| prop_at(b)).flatten().map(|p| p[0].distance(Vec3::new(row.prop[0], row.prop[1], row.prop[2])).max(p[1].distance(Vec3::new(row.prop[3], row.prop[4], row.prop[5]))));
                worst_hand = worst_hand.max(hand);
                worst_prop = worst_prop.max(prop.unwrap_or(0.0));
                if first.is_none() {
                    first = Some((b, hand, prop));
                }
            }
            let cm = |m: f32| (m * 1000.0).round() / 10.0;
            let row = &rows[from];
            let mut entry = json!({ "from": from, "to": to, "clip": row.clip, "time": row.time, "unmatched_ticks": unmatched,
                "most_hands_cm": cm(worst_hand), "most_prop_cm": cm(worst_prop) });
            if let Some((b, hand, prop)) = first {
                entry["body_tick"] = json!(b);
                entry["delay_ticks"] = json!(from as i64 - b as i64);
                entry["spawn_hands_cm"] = json!(cm(hand));
                entry["spawn_prop_cm"] = json!(prop.map(cm));
                let off = hand.max(prop.unwrap_or(0.0));
                if off > GHOST_OFF_M {
                    issues.push(Issue { level: "hint", code: "ghost_off", t: from as f32 * dt, message: format!(
                        "the afterimage `{label}` appears at tick {from} showing `{}` at {:.3} s, which the body showed at tick {b}, but its {} is {:.1} cm from where the body's was then: it was not made from what the body showed, or not placed where the body was",
                        row.clip, row.time, if prop.unwrap_or(0.0) > hand { "prop" } else { "hand" }, off * 100.0) });
                }
            }
            stretches.push(entry);
        }
        out.insert(label.clone(), stretches);
    }
    json!(out)
}

/// A pose whose every joint moves under this in one tick (m) is held still: the game's freeze,
/// or a stop it did not mean.
pub const STILL_M: f32 = 0.003;

/// The record on one clock: what was asked for, which clip was drawn and where in it, every
/// event the game sent, where the whole pose stood still, and how fast the pelvis, chest, head
/// and hands went, each with its peak. A freeze the game meant shows under `STOP`; a still
/// stretch with no stop over it is one it did not. Returns the picture and the same in numbers.
pub fn timeline(record: &Record, clip: &crate::compile::Clip, title: &str) -> (crate::preview::Image, Value) {
    use crate::preview::Mark;
    let n = clip.frames.len();
    let frame_of = |i: usize| record.ticks.get(i).map(|t| (t.t * FPS as f32).round() as i64);
    // What the game asked for.
    let mut inputs = Vec::new();
    for (i, t) in record.ticks.iter().enumerate().take(n) {
        for r in &t.requests {
            inputs.push(Mark { from: i, to: i, label: r.clone() });
        }
    }
    // The clip drawn on top, in stretches, each with where in its clip it began.
    let mut clips: Vec<Mark> = Vec::new();
    for (i, t) in record.ticks.iter().enumerate().take(n) {
        let Some(top) = t.layers.iter().max_by(|a, b| a.weight.total_cmp(&b.weight)) else { continue };
        match clips.last_mut() {
            Some(m) if m.to + 1 == i && m.label.split('@').next() == Some(top.clip.as_str()) => m.to = i,
            _ => clips.push(Mark { from: i, to: i, label: format!("{}@{:.2}", top.clip, top.time) }),
        }
    }
    // Every event the game sent, by name, in stretches (an effect's age is its own table).
    let mut events: BTreeMap<String, Vec<Mark>> = BTreeMap::new();
    for (i, t) in record.ticks.iter().enumerate().take(n) {
        for e in t.events.iter().filter(|e| !e.starts_with("age:")) {
            let (name, rest) = e.split_once(':').unwrap_or((e.as_str(), ""));
            let list = events.entry(name.to_uppercase()).or_default();
            match list.last_mut() {
                Some(m) if m.to + 1 == i && m.label == rest => m.to = i,
                _ => list.push(Mark { from: i, to: i, label: rest.to_string() }),
            }
        }
    }
    // Where the whole pose stood still.
    let step = |i: usize| -> f32 {
        if i == 0 || i >= clip.frames.len() {
            return f32::MAX;
        }
        let (a, b) = (&clip.frames[i - 1].position, &clip.frames[i].position);
        a.iter().zip(b.iter()).map(|(p, q)| p.distance(*q)).fold(0.0, f32::max)
    };
    let mut still: Vec<Mark> = Vec::new();
    for i in 1..n {
        if step(i) < STILL_M {
            match still.last_mut() {
                Some(m) if m.to + 1 == i => m.to = i,
                _ => still.push(Mark { from: i, to: i, label: String::new() }),
            }
        }
    }
    still.retain(|m| m.to > m.from);
    for m in &mut still {
        m.label = format!("{}", m.to - m.from + 1);
    }
    // How fast the parts that carry a blow went.
    let parts = [("pelvis", Bone::Hips), ("chest", Bone::UpperChest), ("head", Bone::Head), ("left hand", Bone::LHand), ("right hand", Bone::RHand)];
    let curves: Vec<(String, Vec<f32>)> = parts
        .iter()
        .map(|(name, bone)| {
            let v = (0..n)
                .map(|i| if i == 0 || i >= clip.frames.len() { 0.0 } else { clip.frames[i].position[*bone as usize].distance(clip.frames[i - 1].position[*bone as usize]) * FPS as f32 })
                .collect();
            (name.to_string(), v)
        })
        .collect();
    let peaks: BTreeMap<&str, Value> = curves
        .iter()
        .map(|(name, v)| {
            let (at, top) = v.iter().copied().enumerate().fold((0usize, 0.0f32), |m, (i, x)| if x > m.1 { (i, x) } else { m });
            (name.as_str(), json!({ "tick": at, "m_s": (top * 100.0).round() / 100.0 }))
        })
        .collect();
    let mut lanes: Vec<(String, Vec<Mark>)> = vec![("input".into(), inputs), ("clip".into(), clips)];
    for first in ["HIT", "STOP"] {
        if let Some(m) = events.remove(first) {
            lanes.push((first.into(), m));
        }
    }
    lanes.extend(events);
    // Each afterimage where it is shown: the clip moment it shows and its delay behind the body.
    let mut scratch = Vec::new();
    if let Value::Object(each) = ghosts(record, clip, &mut scratch) {
        for (label, list) in each {
            let marks = list.as_array().into_iter().flatten().map(|g| Mark {
                from: g["from"].as_u64().unwrap_or(0) as usize,
                to: g["to"].as_u64().unwrap_or(0) as usize,
                label: match g["delay_ticks"].as_i64() { Some(d) => format!("{}@{:.2} +{d}", g["clip"].as_str().unwrap_or(""), g["time"].as_f64().unwrap_or(0.0)), None => "NO MATCH".into() },
            }).collect();
            lanes.push((format!("ghost {label}"), marks));
        }
    }
    // A still stretch under the game's stop is the freeze it meant; one outside is not.
    let stopped: Vec<bool> = (0..n).map(|i| lanes.iter().any(|(name, marks)| name == "STOP" && marks.iter().any(|m| m.from <= i && i <= m.to))).collect();
    let (mut meant, mut unmeant): (Vec<Mark>, Vec<Mark>) = (Vec::new(), Vec::new());
    for m in &still {
        let mut from = m.from;
        for i in m.from..=m.to {
            if i == m.to || stopped[i + 1] != stopped[from] {
                let part = Mark { from, to: i, label: format!("{}", i - from + 1) };
                if stopped[from] { meant.push(part) } else { unmeant.push(part) }
                from = i + 1;
            }
        }
    }
    lanes.push(("still in stop".into(), meant));
    lanes.push(("still".into(), unmeant));
    let every = if n <= 120 { 10 } else if n <= 360 { 30 } else { 60 };
    let axis: Vec<(usize, String)> = (0..n).step_by(every).map(|i| (i, match frame_of(i) { Some(f) => format!("{i} F{f}"), None => format!("{i}") })).collect();
    let summary = json!({
        "ticks": n,
        "first_game_frame": frame_of(0),
        "peaks": peaks,
        "lanes": lanes.iter().map(|(name, marks)| (name.to_lowercase(), marks.iter().map(|m| json!({ "from": m.from, "to": m.to, "label": m.label })).collect::<Vec<_>>())).collect::<BTreeMap<_, _>>(),
    });
    let names: Vec<(String, Vec<f32>)> = curves.into_iter().map(|(name, v)| (format!("{name} m/s"), v)).collect();
    (crate::preview::timeline(title, n, &axis, &lanes, &names), summary)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A shipped motion as a game would record it: played as it is, the node at `root(tick)`.
    fn recorded(name: &str, root: impl Fn(usize) -> [f32; 4]) -> (String, String) {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/anime/attack/{name}.toml"));
        let skeleton = Skeleton::default();
        let clip = crate::load(&path, &skeleton, &[]).unwrap().clip;
        let mut value = crate::compile::export(&clip, &skeleton);
        let plain = value.to_string();
        let frames = value["rotations"].as_array().unwrap().len();
        value["record"] = json!({ "root": (0..frames).map(&root).collect::<Vec<_>>(), "ticks": [] });
        (plain, value.to_string())
    }

    fn codes(text: &str) -> Vec<(&'static str, &'static str)> {
        let skeleton = Skeleton::default();
        let text = in_world(text, &skeleton).unwrap();
        let clip = crate::measure::import(&text, &skeleton, None).unwrap();
        let mut c: Vec<_> = crate::check::check(&clip, None).issues.iter().map(|i| (i.level, i.code)).collect();
        c.sort();
        c
    }

    #[test]
    fn a_clip_recorded_as_it_plays_is_judged_as_the_clip_and_one_the_game_drags_slides() {
        let (plain, still) = recorded("idle", |_| [0.0, 0.0, 0.0, 0.0]);
        assert_eq!(codes(&plain), codes(&still));
        assert!(!codes(&still).iter().any(|c| c.1 == "foot_slide"));
        // The game carries the node forward a centimetre a tick while the clip stands still.
        let (_, dragged) = recorded("idle", |i| [0.0, 0.0, -0.01 * i as f32, 0.0]);
        assert!(codes(&dragged).contains(&("warning", "foot_slide")), "{:?}", codes(&dragged));
        // Turned by the game, the same pose is the same pose.
        let (_, turned) = recorded("idle", |_| [1.0, 0.0, 2.0, 90.0]);
        assert_eq!(codes(&plain), codes(&turned));
    }

    /// A clip of `n` frames, every one the first pose of a shipped motion.
    fn still(n: usize) -> crate::compile::Clip {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/attack/combo_1.toml");
        let mut clip = crate::load(&path, &Skeleton::default(), &[]).unwrap().clip;
        let first = clip.frames[0].clone();
        clip.frames = vec![first; n];
        clip
    }

    fn soles(left: impl Fn(usize) -> [f32; 4]) -> Vec<[[f32; 4]; 2]> {
        (0..30).map(|i| [left(i), [0.3, 0.0, 0.0, 7.0]]).collect()
    }

    #[test]
    fn a_sunk_shoe_and_a_sliding_one_are_found_and_a_planted_one_is_not() {
        let clip = still(30);
        let judge_soles = |s: Vec<[[f32; 4]; 2]>| {
            let record = Record { root: vec![], ticks: vec![], soles: s, model: None, prop: vec![], ..Default::default() };
            let mut issues = Vec::new();
            judge(&record, &clip, &mut issues);
            issues.iter().map(|i| (i.level, i.code)).collect::<Vec<_>>()
        };
        // Planted, a millimetre under: nothing.
        assert!(judge_soles(soles(|_| [0.0, -0.001, 0.0, 3.0])).is_empty());
        // 40 mm under for five ticks.
        let sunk = judge_soles(soles(|i| [0.0, if (10..15).contains(&i) { -0.04 } else { 0.0 }, 0.0, 3.0]));
        assert_eq!(sunk, vec![("warning", "sole_in_floor")]);
        // One tick 3 mm under is a dip, not a fault.
        let dip = judge_soles(soles(|i| [0.0, if i == 10 { -0.008 } else { 0.0 }, 0.0, 3.0]));
        assert_eq!(dip, vec![("hint", "sole_in_floor")]);
        // The same point of the sole dragged 1 cm a tick.
        let slide = judge_soles(soles(|i| [i as f32 * 0.01, 0.0, 0.0, 3.0]));
        assert_eq!(slide, vec![("warning", "sole_slide")]);
        // Rolling over the sole: the lowest point changes each tick, so it is not a slide.
        let roll = judge_soles(soles(|i| [i as f32 * 0.01, 0.0, 0.0, i as f32]));
        assert!(roll.is_empty());
    }

    #[test]
    fn one_name_from_two_files_is_a_clash_and_what_was_shown_lies_beside_each_issue() {
        let layer = |hash: &str, weight: f32| Layer { clip: "idle".into(), resource: format!("res://{hash}.glb"), hash: hash.into(), weight, ..Default::default() };
        let mut ticks: Vec<Tick> = (0..10).map(|_| Tick { layers: vec![layer("aaa", 1.0)], ..Default::default() }).collect();
        ticks[6] = Tick { requests: vec!["run".into(), "idle".into()], layers: vec![layer("bbb", 0.4)], ..Default::default() };
        let record = Record { root: vec![], ticks, soles: vec![], model: None, prop: vec![], ..Default::default() };
        let clip = still(10);
        let mut issues = Vec::new();
        let out = judge(&record, &clip, &mut issues);
        assert_eq!(issues.iter().map(|i| i.code).collect::<Vec<_>>(), vec!["name_clash"]);
        let at = &out["at_issues"][0];
        assert_eq!(at["tick"], 0);
        assert_eq!(out["played"][0]["files"].as_array().unwrap().len(), 2);
        // Tick 6 asked for `run` and drew only a blend of idle.
        let row = |i: usize| {
            let mut issues = vec![Issue { level: "warning", code: "limb_pop", t: i as f32 / FPS as f32, message: String::new() }];
            judge(&record, &clip, &mut issues)["at_issues"][0].clone()
        };
        let six = row(6);
        assert_eq!(six["blending"], true);
        assert_eq!(six["not_shown"], json!(["run"]));
        assert_eq!(six["shown"], json!(["idle@0.000s x0.40"]));
    }

    #[test]
    fn a_hand_that_lets_go_while_told_to_hold_is_found_and_one_told_to_let_go_is_not() {
        use crate::skeleton::Bone;
        let clip = still(40);
        let f = &clip.frames[0];
        // The prop through the left palm of the first pose, a metre long.
        let palm = f.position[Bone::LHand as usize] + f.rotation[Bone::LHand as usize] * crate::solve::palm(&clip.skeleton, 0);
        let on = |shift: Vec3| {
            let (a, b) = (palm + shift + Vec3::new(0.0, -0.3, 0.0), palm + shift + Vec3::new(0.0, 0.7, 0.0));
            [a.x, a.y, a.z, b.x, b.y, b.z]
        };
        let away = Vec3::new(0.0, 0.0, 0.2);
        let run = |prop: Vec<[f32; 6]>, events: &[(usize, &str)]| {
            let mut ticks: Vec<Tick> = (0..40).map(|_| Tick::default()).collect();
            for (i, e) in events {
                ticks[*i].events.push(e.to_string());
            }
            let record = Record { root: vec![], ticks, soles: vec![], model: None, prop, ..Default::default() };
            let mut issues = Vec::new();
            let out = judge(&record, &clip, &mut issues);
            let mut codes: Vec<&str> = issues.iter().map(|i| i.code).filter(|c| ["hand_off_prop", "late_regrip", "open_grip"].contains(c)).collect();
            codes.sort();
            (codes, out)
        };
        // Held throughout: nothing; the left hand's one span is `hold`.
        let (codes, out) = run((0..40).map(|_| on(Vec3::ZERO)).collect(), &[(0, "hold:left")]);
        assert!(codes.iter().all(|c| *c == "open_grip"), "{codes:?}");
        assert_eq!(out["hands"][0]["spans"][0]["state"], "hold");
        // The prop drawn 20 cm away for ticks 20..26 while the hand should hold: off.
        let slips: Vec<_> = (0..40).map(|i| on(if (20..26).contains(&i) { away } else { Vec3::ZERO })).collect();
        assert!(run(slips.clone(), &[(0, "hold:left")]).0.contains(&"hand_off_prop"));
        // The same, let go on purpose at 19 and told to hold again at 26: nothing.
        let (codes, _) = run(slips, &[(0, "hold:left"), (19, "release:left"), (26, "hold:left")]);
        assert!(!codes.contains(&"hand_off_prop") && !codes.contains(&"late_regrip"), "{codes:?}");
        // Told to take hold at 10 within 0.08 s, but the prop arrives only at 30: late.
        let late: Vec<_> = (0..40).map(|i| on(if i < 30 { away } else { Vec3::ZERO })).collect();
        assert_eq!(run(late, &[(10, "hold:left:0.08")]).0, vec!["late_regrip"]);
        // With no hold declared, distances are reported and nothing judged.
        let (codes, out) = run((0..40).map(|_| on(away)).collect(), &[]);
        assert!(codes.is_empty());
        assert_eq!(out["hands"][0]["spans"][0]["state"], "free");
    }

    #[test]
    fn the_support_timeline_says_which_feet_carry() {
        // Left lifted 5 cm for ticks 10..20, both lifted 20..25.
        let soles: Vec<[[f32; 4]; 2]> = (0..30)
            .map(|i| {
                let l = if (10..25).contains(&i) { 0.05 } else { 0.0 };
                let r = if (20..25).contains(&i) { 0.05 } else { 0.0 };
                [[0.1, l, 0.0, 1.0], [-0.1, r, 0.0, 2.0]]
            })
            .collect();
        let record = Record { root: vec![], ticks: vec![], soles, model: None, prop: vec![], ..Default::default() };
        let out = judge(&record, &still(30), &mut Vec::new());
        let spans: Vec<(String, u64, u64)> = out["support"].as_array().unwrap().iter()
            .map(|s| (s["feet"].as_str().unwrap().to_string(), s["from"].as_u64().unwrap(), s["to"].as_u64().unwrap()))
            .collect();
        let want = [("both", 0, 9), ("right", 10, 19), ("none", 20, 24), ("both", 25, 29)];
        assert_eq!(spans, want.map(|(f, a, b)| (f.to_string(), a, b)).to_vec());
    }

    #[test]
    fn named_things_and_the_face_are_summed_up_and_laid_beside_each_issue() {
        // An effect shown from tick 5 that leaps 40 cm at tick 12; a smile snapped on at 8.
        let spark: Vec<[f32; 10]> = (0..20)
            .map(|i| {
                let x = if i >= 12 { 0.4 } else { 0.0 };
                [x, 1.0, 0.0, 0.0, 0.0, -1.0, 0.0, 1.0, 0.0, if i >= 5 { 1.0 } else { 0.0 }]
            })
            .collect();
        let smile: Vec<f32> = (0..20).map(|i| if i >= 8 { 1.0 } else { 0.0 }).collect();
        let record = Record {
            ticks: (0..20).map(|_| Tick::default()).collect(),
            nodes: [("spark".to_string(), spark)].into(),
            face: [("happy".to_string(), smile)].into(),
            ..Default::default()
        };
        let mut issues = vec![Issue { level: "warning", code: "test", t: 15.0 / FPS as f32, message: String::new() }];
        let out = judge(&record, &still(20), &mut issues);
        assert_eq!(out["nodes"]["spark"]["shown_ticks"], 15);
        assert_eq!(out["nodes"]["spark"]["largest_tick_move"]["tick"], 12);
        assert_eq!(out["face"]["happy"]["largest_tick_change"]["tick"], 8);
        let at = &out["at_issues"][0];
        assert_eq!(at["face"]["happy"], 1.0);
        assert!(at["nodes_from_pelvis_cm"]["spark"].is_array());
    }

    /// A strand hanging from a head that turns and travels: `local(t)` gives its points in the
    /// head's frame, written out in the world as the recorder does.
    fn strand(ticks: usize, side: &str, local: impl Fn(usize) -> Vec<Vec3>) -> crate::strands::Strand {
        let rows = (0..ticks)
            .map(|t| {
                let turn = glam::Quat::from_rotation_y(t as f32 * 0.05);
                let o = Vec3::new(t as f32 * 0.02, 1.5, 0.0);
                let (x, y, z) = (turn * Vec3::X, turn * Vec3::Y, turn * Vec3::Z);
                let mut row = vec![o.x, o.y, o.z, x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z];
                for p in local(t) {
                    let w = o + turn * p;
                    row.extend([w.x, w.y, w.z]);
                }
                row
            })
            .collect();
        crate::strands::Strand { side: side.into(), missing: vec![], rows }
    }

    #[test]
    fn a_strand_that_folds_over_is_told_from_one_bent_from_the_start() {
        let hang = |x: f32| move |_| vec![Vec3::new(x, 0.0, -0.05), Vec3::new(x, -0.05, -0.06), Vec3::new(x, -0.1, -0.07), Vec3::new(x, -0.15, -0.08)];
        // Curled at rest: its tip turns back up 135 degrees, and stays so.
        let curled = |_| vec![Vec3::new(-0.06, 0.0, -0.05), Vec3::new(-0.06, -0.05, -0.05), Vec3::new(-0.06, -0.1, -0.05), Vec3::new(-0.06, -0.065, -0.085)];
        // Straight at rest; ticks 20..25 its tip folds back up; ticks 30..34 its last segment
        // stretches 15 mm.
        let folding = |t: usize| {
            let mut p = vec![Vec3::new(0.06, 0.0, -0.05), Vec3::new(0.06, -0.05, -0.05), Vec3::new(0.06, -0.1, -0.05), Vec3::new(0.06, -0.15, -0.05)];
            if (20..25).contains(&t) {
                p[3] = Vec3::new(0.06, -0.06, -0.045);
            }
            if (30..34).contains(&t) {
                p[3] = Vec3::new(0.06, -0.165, -0.05);
            }
            p
        };
        // Beside it on the right; ticks 40..44 its tip swings to the other side of the folding one.
        let swapping = |t: usize| {
            let x = if (40..44).contains(&t) { 0.03 } else { 0.09 };
            vec![Vec3::new(0.09, 0.0, -0.05), Vec3::new(0.09, -0.05, -0.05), Vec3::new(0.09, -0.1, -0.05), Vec3::new(x, -0.15, -0.05)]
        };
        let mut strands: std::collections::BTreeMap<String, crate::strands::Strand> = [
            ("back".to_string(), strand(60, "back", hang(0.0))),
            ("curl_l".to_string(), strand(60, "left", curled)),
            ("side_r".to_string(), strand(60, "right", folding)),
            ("side_rr".to_string(), strand(60, "right", swapping)),
        ]
        .into();
        strands.insert("tail".into(), crate::strands::Strand { side: "back".into(), missing: vec!["Hair_Tail_1".into()], rows: vec![] });
        let record = Record { ticks: (0..60).map(|_| Tick::default()).collect(), strands: strands.clone(), ..Default::default() };
        let mut issues = Vec::new();
        let out = judge(&record, &still(60), &mut issues);
        let s = &out["strands"];
        assert_eq!(s["checked"], 4);
        assert_eq!(s["missing"][0]["strand"], "tail");
        assert_eq!(s["missing"][0]["drawn"], false);
        // The head's own turn and travel move nothing.
        assert_eq!(s["strands"]["back"]["tip_from_rest_mm"][0], 0.0, "{s}");
        assert_eq!(s["strands"]["curl_l"]["fold_ticks"], 0, "{s}");
        assert_eq!(s["strands"]["side_r"]["fold_ticks"], 5, "{s}");
        let codes: Vec<&str> = issues.iter().map(|i| i.code).collect();
        let fold = issues.iter().find(|i| i.code == "strand_fold").unwrap_or_else(|| panic!("{codes:?}"));
        assert!(fold.message.contains("side_r") && fold.message.contains("tick 20"), "{}", fold.message);
        assert!(!issues.iter().any(|i| i.message.contains("curl_l")), "{codes:?}");
        let stretch = issues.iter().find(|i| i.code == "strand_stretch").unwrap_or_else(|| panic!("{codes:?}"));
        assert!(stretch.message.contains("15.0 mm"), "{}", stretch.message);
        let swap = issues.iter().find(|i| i.code == "strands_swap").unwrap_or_else(|| panic!("{codes:?}"));
        assert!(swap.message.contains("from tick 40 to 43"), "{}", swap.message);
        // The picture is drawn round the fold.
        let (_, worst) = crate::strands::judge(&strands, 0, &mut Vec::new());
        let worst = worst.unwrap();
        assert!((20..25).contains(&worst.tick), "{}", worst.tick);
        assert!(crate::strands::sheet(&strands, worst.tick, &worst.why).is_some());
        // A record without strands says it could not judge them.
        let bare = Record { ticks: (0..5).map(|_| Tick::default()).collect(), ..Default::default() };
        assert!(judge(&bare, &still(5), &mut Vec::new())["unchecked"].to_string().contains("strand_fold"));
    }

    #[test]
    fn an_effect_whose_age_stands_still_while_the_game_runs_is_frozen() {
        // A beam aged each tick from 72; from 80 its age stays 0.12 (the field stopped calling
        // its fades); a flash frozen 10..14 under a hit-stop is meant.
        let ticks: Vec<Tick> = (0..100)
            .map(|i| {
                let mut events = Vec::new();
                if i >= 72 {
                    events.push(format!("age:beam:{:.3}", ((i - 72) as f32 / 60.0).min(0.12)));
                }
                if (5..20).contains(&i) {
                    events.push(format!("age:flash:{:.3}", (i.clamp(5, 10) - 5) as f32 / 60.0));
                }
                if (11..20).contains(&i) {
                    events.push("stop".into());
                }
                Tick { events, ..Default::default() }
            })
            .collect();
        let record = Record { ticks, ..Default::default() };
        let mut issues = Vec::new();
        let out = judge(&record, &still(100), &mut issues);
        let stale: Vec<&Issue> = issues.iter().filter(|i| i.code == "effect_stale").collect();
        assert_eq!(stale.len(), 1, "{issues:?}");
        assert!(stale[0].message.contains("`beam`") && stale[0].message.contains("0.120 s from tick 80"), "{}", stale[0].message);
        assert_eq!(out["effects"]["beam"]["first_tick"], 72);
        assert_eq!(out["effects"]["flash"]["last_aged_tick"], 10);
    }

    #[test]
    fn a_camera_that_lost_her_and_a_prop_that_stayed_behind_are_told_apart_from_meant_ones() {
        // A camera 3 m in front looking at her; from tick 20 to 29 it looks away (not updated
        // after a move), ticks 40..44 she leaves on purpose; at tick 50 the body is put 140 m up
        // and the book stays, the effect is detached on purpose.
        let n = 60;
        let mut clip = still(n);
        for t in 50..n {
            for p in clip.frames[t].position.iter_mut() {
                p.y += 140.0;
            }
        }
        let pelvis = clip.frames[0].position[Bone::Hips as usize];
        let camera = |t: usize| {
            let away = (20..30).contains(&t) || (40..45).contains(&t);
            let look = if t >= 50 { pelvis + Vec3::Y * 140.0 } else { pelvis };
            let at = look + Vec3::new(0.0, 0.0, -3.0);
            let forward = if away { Vec3::X } else { (look - at).normalize() };
            crate::camera::Camera { at: at.to_array(), forward: forward.to_array(), up: [0.0, 1.0, 0.0], fov: 50.0, size: 0.0, aspect: 16.0 / 9.0, name: if t < 10 { "lobby".into() } else { "field".into() } }
        };
        let at_pelvis = |t: usize, dx: f32| {
            let p = clip.frames[if t >= 50 { 49 } else { t }].position[Bone::Hips as usize];
            [p.x + dx, p.y, p.z, 0.0, 0.0, -1.0, 0.0, 1.0, 0.0, 1.0]
        };
        let book: Vec<[f32; 10]> = (0..n).map(|t| at_pelvis(t, 0.3)).collect();
        let spark: Vec<[f32; 10]> = (0..n).map(|t| at_pelvis(t, -0.3)).collect();
        let ticks: Vec<Tick> = (0..n)
            .map(|t| {
                let mut events = Vec::new();
                if (40..45).contains(&t) {
                    events.push("offscreen".to_string());
                }
                if t == 45 {
                    events.push("detach:spark".to_string());
                }
                Tick { events, ..Default::default() }
            })
            .collect();
        let record = Record { ticks, camera: (0..n).map(camera).collect(), nodes: [("book".to_string(), book), ("spark".to_string(), spark)].into(), ..Default::default() };
        let mut issues = Vec::new();
        let out = judge(&record, &clip, &mut issues);
        let codes: Vec<&str> = issues.iter().map(|i| i.code).collect();
        let lost: Vec<&Issue> = issues.iter().filter(|i| i.code == "off_camera").collect();
        assert_eq!(lost.len(), 1, "{codes:?}");
        assert!(lost[0].message.contains("from tick 20 to 29"), "{}", lost[0].message);
        let behind: Vec<&Issue> = issues.iter().filter(|i| i.code == "prop_left_behind").collect();
        assert_eq!(behind.len(), 1, "{codes:?}");
        assert!(behind[0].message.contains("`book`") && !behind[0].message.contains("spark"), "{}", behind[0].message);
        let view = &out["camera"];
        assert_eq!(view["offscreen_meant_ticks"], 5);
        assert!(view["cuts"].as_array().unwrap().iter().any(|c| c["tick"] == 10 && c["to"] == "field"), "{view}");
        assert_eq!(view["body_jumps"][0]["tick"], 50);
    }

    #[test]
    fn soles_on_a_kerb_are_judged_on_the_kerb_and_every_slide_is_its_own_warning() {
        // A run onto a 15 cm kerb from tick 0: the left shoe stands on it, drags 4 cm at ticks
        // 10..14 and again at 82..86 on one point; the right rolls heel to ball, then lifts.
        let n = 100;
        let soles: Vec<[[f32; 4]; 2]> = (0..n)
            .map(|i| {
                let x = match i { 10..=14 => (i - 9) as f32 * 0.01, 15..=81 => 0.05, 82..=86 => 0.05 + (i - 81) as f32 * 0.01, _ if i > 86 => 0.10, _ => 0.0 };
                let right_y = if (40..60).contains(&i) { 0.15 + 0.08 } else { 0.15 };
                [[x, 0.15, 0.0, 3.0], [0.3, right_y, 0.0, if i < 20 { 7.0 } else { 8.0 }]]
            })
            .collect();
        let record = Record { ticks: (0..n).map(|_| Tick::default()).collect(), soles, ground: vec![0.15; n], ..Default::default() };
        let mut issues = Vec::new();
        let out = judge(&record, &still(n), &mut issues);
        let slides: Vec<&Issue> = issues.iter().filter(|i| i.code == "sole_slide").collect();
        assert_eq!(slides.len(), 2, "{issues:?}");
        assert!(slides[0].message.contains("from tick 9 to 14") && slides[1].message.contains("from tick 81 to 86"), "{slides:?}");
        assert!(!issues.iter().any(|i| i.code == "sole_in_floor"), "{issues:?}");
        // Without the kerb the shoes float 15 cm up and nothing is judged.
        let floating = Record { ground: vec![], ..record.clone() };
        let mut none = Vec::new();
        judge(&floating, &still(n), &mut none);
        assert!(!none.iter().any(|i| i.code == "sole_slide"));
        let left = &out["contacts"][0]["spans"];
        assert_eq!(left.as_array().unwrap().len(), 1, "{left}");
        assert_eq!(left[0]["same_point_cm"], 10.0, "{left}");
        let right = out["contacts"][1]["spans"].as_array().unwrap();
        assert_eq!(right.len(), 2, "{right:?}");
        assert_eq!(right[0]["lowest_point_changes"], 1, "{right:?}");
        assert_eq!(out["support"][0]["feet"], "both");
    }

    #[test]
    fn the_body_on_a_kerb_is_judged_against_the_ground_under_it() {
        let text = serde_json::json!({
            "rotations": [[], []], "hips": [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
            "record": { "root": [[0.0, 0.15, 0.0, 0.0], [0.0, 0.15, 0.0, 0.0]], "ground": [0.0, 0.15] }
        }).to_string();
        let world: Value = serde_json::from_str(&in_world(&text, &Skeleton::default()).unwrap()).unwrap();
        let (a, b) = (world["hips"][0][1].as_f64().unwrap(), world["hips"][1][1].as_f64().unwrap());
        // On the floor at tick 0 the root's 15 cm lifts her; on the kerb at tick 1 it does not.
        assert!(a > 0.1 && b.abs() < 1e-4, "{a} {b}");
    }

    #[test]
    fn a_teleport_lays_the_world_paths_after_it_onto_those_before() {
        // Planted feet; at tick 15 the game puts her 5.8 m away and turned 164 degrees.
        let n = 30;
        let root = |i: usize| if i < 15 { [0.0f32, 0.0, 0.0, 0.0] } else { [5.0, 0.0, 3.0, 164.0] };
        let foot = |i: usize, x: f32| -> Vec<f32> {
            let r = root(i);
            let p = Quat::from_rotation_y(r[3].to_radians()) * Vec3::new(x, 0.0, 0.0) + Vec3::new(r[0], r[1], r[2]);
            vec![p.x, 0.0, p.z, 3.0]
        };
        let text = |mark: bool| serde_json::json!({
            "rotations": vec![Vec::<[f32; 4]>::new(); n], "hips": vec![[0.0f32; 3]; n],
            "record": {
                "root": (0..n).map(root).collect::<Vec<_>>(),
                "ticks": (0..n).map(|i| json!({ "t": i as f32 / 60.0, "events": if mark && i == 15 { vec!["teleport"] } else { vec![] } })).collect::<Vec<_>>(),
                "soles": (0..n).map(|i| vec![foot(i, -0.1), foot(i, 0.1)]).collect::<Vec<_>>(),
                "camera": (0..n).map(|i| json!({ "at": foot(i, 0.0)[..3].to_vec(), "forward": [0.0, 0.0, -1.0], "up": [0.0, 1.0, 0.0], "fov": 50.0 })).collect::<Vec<_>>(),
            }
        }).to_string();
        let marked = of(&text(true)).unwrap().unwrap();
        let mut issues = Vec::new();
        let out = judge(&marked, &still(n), &mut issues);
        assert!(!issues.iter().any(|i| i.code == "sole_slide" || i.code == "teleport_unmarked"), "{issues:?}");
        let t = &out["teleports"][0];
        assert_eq!(t["tick"], 15);
        assert!((t["moved_m"].as_f64().unwrap() - 34f64.sqrt()).abs() < 1e-3 && (t["turned_deg"].as_f64().unwrap() - 164.0).abs() < 1e-3, "{t}");
        // The root and the camera run on where they were; the body's own pose is unchanged.
        let r = marked.root[20];
        assert!(r[0].abs() < 1e-4 && r[2].abs() < 1e-4 && (r[3].rem_euclid(360.0)).abs() < 1e-3, "{r:?}");
        assert!(marked.camera[20].at[0].abs() < 1e-4, "{:?}", marked.camera[20].at);
        let world: Value = serde_json::from_str(&in_world(&text(true), &Skeleton::default()).unwrap()).unwrap();
        assert_eq!(world["hips"][14], world["hips"][15]);
        // Unmarked, the same jump drags both feet across the floor and is named for what it is.
        let plain = of(&text(false)).unwrap().unwrap();
        let mut seen = Vec::new();
        judge(&plain, &still(n), &mut seen);
        assert!(seen.iter().any(|i| i.code == "sole_slide"), "{seen:?}");
        let hint = seen.iter().find(|i| i.code == "teleport_unmarked").expect("hint");
        assert!(hint.level == "hint" && hint.message.contains("tick 15"), "{hint:?}");
    }

    #[test]
    fn the_timeline_tells_a_freeze_the_game_meant_from_one_it_did_not() {
        // A still body for 40 ticks; the right hand swings out at 20..24 and snaps back at 25 (the
        // fastest tick); the game stops at 25..29.
        let n = 40;
        let mut clip = still(n);
        for i in 20..25 {
            let p = clip.frames[i].position[Bone::RHand as usize];
            clip.frames[i].position[Bone::RHand as usize] = p + Vec3::new(0.05 * (i - 19) as f32, 0.0, 0.0);
        }
        let ticks = (0..n)
            .map(|i| Tick {
                t: (30 + i) as f32 / 60.0,
                requests: if i == 18 { vec!["slash".into()] } else { vec![] },
                layers: vec![Layer { clip: if i < 18 { "idle".into() } else { "slash".into() }, time: i as f32 / 60.0, speed: 1.0, weight: 1.0, ..Default::default() }],
                events: if (25..30).contains(&i) { vec!["stop".into()] } else if i == 24 { vec!["hit".into()] } else { vec![] },
            })
            .collect();
        let record = Record { ticks, ..Default::default() };
        let (picture, out) = timeline(&record, &clip, "test");
        assert!(picture.w > 400 && picture.h > 200);
        assert_eq!(out["first_game_frame"], 30);
        assert_eq!(out["peaks"]["right hand"]["tick"], 25, "{}", out["peaks"]);
        assert_eq!(out["lanes"]["clip"].as_array().unwrap().len(), 2);
        assert_eq!(out["lanes"]["input"][0]["from"], 18);
        let meant = &out["lanes"]["still in stop"];
        assert_eq!((meant[0]["from"].as_u64(), meant[0]["to"].as_u64()), (Some(26), Some(29)), "{meant}");
        let unmeant: Vec<(u64, u64)> = out["lanes"]["still"].as_array().unwrap().iter().map(|m| (m["from"].as_u64().unwrap(), m["to"].as_u64().unwrap())).collect();
        assert_eq!(unmeant, vec![(1, 19), (30, 39)], "{unmeant:?}");
    }

    #[test]
    fn each_afterimage_is_laid_against_the_body_at_the_moment_it_shows() {
        // The right hand sweeps 1 cm a tick through a 40-tick slash. One afterimage follows 6
        // ticks behind exactly; the other shows the same moments with its hands 10 cm off.
        let n = 40;
        let mut clip = still(n);
        for i in 0..n {
            clip.frames[i].position[Bone::RHand as usize] += Vec3::new(0.01 * i as f32, 0.0, 0.0);
        }
        let hands = |i: usize, off: f32| {
            let f = &clip.frames[i];
            let (l, r) = (f.position[Bone::LHand as usize], f.position[Bone::RHand as usize]);
            [[l.x + off, l.y, l.z], [r.x + off, r.y, r.z]]
        };
        let ticks = (0..n).map(|i| Tick { t: i as f32 / 60.0, layers: vec![Layer { clip: "slash".into(), time: i as f32 / 60.0, speed: 1.0, weight: 1.0, ..Default::default() }], ..Default::default() }).collect();
        let ghost = |off: f32| -> Vec<Ghost> {
            (0..n).map(|i| if (20..30).contains(&i) {
                Ghost { clip: "slash".into(), time: (i - 6) as f32 / 60.0, shown: true, hands: hands(i - 6, off), prop: vec![] }
            } else { Ghost::default() }).collect()
        };
        let mut record = Record { ticks, ..Default::default() };
        record.ghosts.insert("true".into(), ghost(0.0));
        record.ghosts.insert("off".into(), ghost(0.1));
        let mut issues = Vec::new();
        let out = judge(&record, &clip, &mut issues);
        let fine = &out["ghosts"]["true"][0];
        assert_eq!((fine["from"].as_u64(), fine["to"].as_u64(), fine["body_tick"].as_u64(), fine["delay_ticks"].as_i64()), (Some(20), Some(29), Some(14), Some(6)), "{fine}");
        assert_eq!(fine["most_hands_cm"], 0.0);
        let off = &out["ghosts"]["off"][0];
        assert!((off["spawn_hands_cm"].as_f64().unwrap() - 10.0).abs() < 0.2, "{off}");
        let hints: Vec<&Issue> = issues.iter().filter(|i| i.code == "ghost_off").collect();
        assert!(hints.len() == 1 && hints[0].message.contains("`off`") && hints[0].level == "hint", "{issues:?}");
        let (_, lanes) = timeline(&record, &clip, "ghosts");
        assert_eq!(lanes["lanes"]["ghost true"][0]["label"], "slash@0.23 +6", "{}", lanes["lanes"]);
    }
}
