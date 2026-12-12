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

#[derive(Deserialize)]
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
}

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

/// The record in a clip.json, if it has one.
pub fn of(text: &str) -> Result<Option<Record>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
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
    for (i, r) in root.iter().enumerate() {
        let turn = Quat::from_rotation_y(r[3].to_radians());
        let place = Vec3::new(r[0], r[1], r[2]);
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

/// The record's facts beside a report of its pose: what was on screen at each issue, the clips
/// played, the soles; new issues are added to `issues`.
pub fn judge(record: &Record, frames: usize, profile: &Profile, issues: &mut Vec<Issue>) -> Value {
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

    // The soles, as the game skinned them.
    let mut soles = Vec::new();
    if !record.soles.is_empty() {
        for foot in 0..2 {
            let side = if foot == 0 { "left" } else { "right" };
            let (mut lowest, mut at, mut sunk_run, mut worst_run) = (f32::MAX, 0usize, 0usize, (0usize, 0usize));
            let (mut slid, mut slide_at, mut in_contact) = (0.0f32, 0usize, 0.0f32);
            for (i, s) in record.soles.iter().enumerate() {
                let y = s[foot][1];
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
                    let p = record.soles[i - 1][foot];
                    let touching = y < SOLE_TOUCH && p[1] < SOLE_TOUCH && s[foot][3] == p[3];
                    let air = record.ticks.get(i).is_some_and(|t| t.events.iter().any(|e| e == "air"));
                    if touching && !air {
                        let step = Vec3::new(s[foot][0] - p[0], 0.0, s[foot][2] - p[2]).length();
                        if step > profile.foot_slide_step_cm / 100.0 {
                            in_contact += step;
                            if in_contact > slid {
                                (slid, slide_at) = (in_contact, i);
                            }
                        }
                    } else {
                        in_contact = 0.0;
                    }
                }
            }
            if worst_run.0 >= 2 {
                new.push(Issue { level: "warning", code: "sole_in_floor", t: worst_run.1 as f32 * dt, message: format!(
                    "the {side} shoe sinks into the floor for {} ticks, {:.0} mm deep at its lowest (tick {at}), as the game skinned it; raise that foot or the hips there",
                    worst_run.0, -lowest * 1000.0) });
            } else if lowest < -SOLE_TOUCH {
                new.push(Issue { level: "hint", code: "sole_in_floor", t: at as f32 * dt, message: format!(
                    "the {side} shoe dips {:.0} mm into the floor at tick {at}", -lowest * 1000.0) });
            }
            if slid > profile.foot_slide_cm / 100.0 {
                new.push(Issue { level: "warning", code: "sole_slide", t: slide_at as f32 * dt, message: format!(
                    "the {side} shoe slides {:.1} cm along the floor on one point of its sole, ending at tick {slide_at}; plant it, or lift it while it moves",
                    slid * 100.0) });
            }
            soles.push(json!({ "foot": side, "lowest_mm": (lowest * 1000.0).round(), "lowest_tick": at, "slide_cm": (slid * 1000.0).round() / 10.0 }));
        }
    }
    for i in new {
        if profile.judges(i.code) {
            issues.push(Issue { level: profile.level(i.level, i.code), ..i });
        }
    }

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
        json!({ "tick": i, "game_t": t.t, "shown": layers, "blending": blending, "requests": t.requests, "not_shown": hidden, "events": t.events })
    };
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
    let played: Vec<Value> = played
        .iter()
        .map(|(name, (files, first, last, ticks))| {
            json!({ "clip": name, "first_tick": first, "last_tick": last, "ticks": ticks,
                    "files": files.iter().map(|(h, r)| json!({ "resource": r, "hash": h })).collect::<Vec<_>>() })
        })
        .collect();
    json!({ "ticks": frames, "model": record.model, "played": played, "soles": soles, "at_issues": at_issues, "unchecked": unchecked })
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

    fn soles(left: impl Fn(usize) -> [f32; 4]) -> Vec<[[f32; 4]; 2]> {
        (0..30).map(|i| [left(i), [0.3, 0.0, 0.0, 7.0]]).collect()
    }

    #[test]
    fn a_sunk_shoe_and_a_sliding_one_are_found_and_a_planted_one_is_not() {
        let profile = Profile::default();
        let judge_soles = |s: Vec<[[f32; 4]; 2]>| {
            let record = Record { root: vec![], ticks: vec![], soles: s, model: None };
            let mut issues = Vec::new();
            judge(&record, 30, &profile, &mut issues);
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
        let record = Record { root: vec![], ticks, soles: vec![], model: None };
        let mut issues = Vec::new();
        let out = judge(&record, 10, &Profile::default(), &mut issues);
        assert_eq!(issues.iter().map(|i| i.code).collect::<Vec<_>>(), vec!["name_clash"]);
        let at = &out["at_issues"][0];
        assert_eq!(at["tick"], 0);
        assert_eq!(out["played"][0]["files"].as_array().unwrap().len(), 2);
        // Tick 6 asked for `run` and drew only a blend of idle.
        let row = |i: usize| {
            let mut issues = vec![Issue { level: "warning", code: "limb_pop", t: i as f32 / FPS as f32, message: String::new() }];
            judge(&record, 10, &Profile::default(), &mut issues)["at_issues"][0].clone()
        };
        let six = row(6);
        assert_eq!(six["blending"], true);
        assert_eq!(six["not_shown"], json!(["run"]));
        assert_eq!(six["shown"], json!(["idle@0.000s x0.40"]));
    }
}
