//! Dry runs: seed a defect someone has seen into a motion that is known to be good, compile
//! the changed copy and see whether the report says so. Nothing is written into the motion
//! files; each changed copy lives in memory.
//!
//! `tametsume dryrun [motion.toml...] [--out dir] [--defect id]... [--kind name] [--profile file]`
//! writes `dryrun.json` (every case), `dryrun.md` (the matrix and the gaps) and, for every
//! defect the report did not name, `gaps/<motion>__<defect>.png`: the good motion above, the
//! seeded one below, at the frame the defect was put in, from the game camera, three-quarter
//! and side.

use crate::check::{self, Report};
use crate::compile::{Clip, FPS};
use crate::skeleton::{Bone, Skeleton};
use crate::{Harness, Loaded};
use glam::{Quat, Vec3};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toml::{Table, Value};

/// Corpus motions made for a body other than the built-in one, by their path under `motions/`,
/// with that body's file beside them: each is judged on the body it was written for, as its
/// own header says to compile it. Everything else is judged on the skeleton given.
pub const MADE_FOR: &[(&str, &str)] = &[("hammer/smash.toml", "hammer/small.skel.json")];

/// The body a corpus motion was made for, if it names one in `MADE_FOR`.
pub fn made_for(path: &Path) -> Result<Option<Skeleton>, String> {
    let name = short(path);
    let Some((_, body)) = MADE_FOR.iter().find(|m| m.0 == name) else { return Ok(None) };
    let motions = path.to_string_lossy().replace('\\', "/");
    let base = motions.strip_suffix(name.as_str()).unwrap_or("");
    Skeleton::open(&PathBuf::from(format!("{base}{body}"))).map(Some)
}

/// Shipped motions that warn under their own kind, each looked at and judged a real defect
/// of the clip, not of the check. A warning on a corpus motion that is not listed here is a
/// false warning: a defect of the tool.
pub const KNOWN_DEFECTS: &[(&str, &[&str], &str)] = &[
    ("ual:sword_c", &["handle_in_body"], "the follow-through puts the butt 6 cm into this body's right thigh: the source body's thigh is thinner; a retarget artifact"),
    ("anime/air/backflip.toml", &["foot_slide"], "the feet slide 5-7 cm at take-off and landing"),
    ("anime/air/front_flip.toml", &["foot_slide"], "the feet slide 8 cm as she rises onto the toes to take off"),
    ("anime/air/landing_roll.toml", &["foot_slide"], "the feet slide 5-8 cm on landing"),
    ("anime/air/cartwheel.toml", &["foot_slide", "joint_limit", "weapon_in_floor"], "upside down the right hip rolls 97 degrees and the planted foot drags 29 cm: the legs read broken"),
    ("anime/air/super_jump.toml", &["foot_slide", "limb_pop", "limb_snap", "out_of_reach", "weak_impact"], "the hero landing's fist is out of reach and snaps the elbow 83 degrees in a frame; the landing hit is timed on a blade the clip does not swing; landing, the raised left elbow rolls 24 degrees out and back in one frame"),
    ("anime/attack/aerial.toml", &["grip_off"], "in the wind-up the wrist cranks 36-40 degrees toward the thumb for 4 frames and the blade hangs down behind the head"),
    ("anime/study/cut_down.toml", &["edge_trails", "flat_cut"], "the edge is 39 degrees off the travel at the hit, and the blade rebounds off it back-first (107) the frame after"),
    ("anime/study/cut_rising.toml", &["blade_close", "edge_trails"], "the blade passes 3 cm from the head at the impact; it rebounds off the hit back-first (128) the frame after"),
    ("anime/study/cut_side.toml", &["edge_trails", "flat_cut", "limb_pop"], "the left shoulder flips 68 degrees for one frame at the burst; the edge is 31 off at the hit and the blade rebounds back-first (115, 111)"),
    ("anime/study/jump_attack.toml", &["blade_adjusted", "edge_trails", "flat_cut"], "the first pose asks for a blade no arm can hold (33 degrees off); the edge is 34 off at the hit and the back leads once in the follow-through (179)"),
    ("anime/study/spin_cut.toml", &["edge_trails"], "the flat leads for two frames just after the hit (82, 60) as the follow pose swings the blade back"),
    ("katana/slash_b.toml", &["arms_cross", "blade_adjusted"], "the forearms cross 5 cm for 13 frames and the hit's blade cannot be held"),
    ("hammer/smash.toml", &["handle_in_body", "limb_snap"], "the haft's end sinks 7 cm into the left thigh; the right elbow snaps 69 degrees in one frame"),
];

/// A motion compiled and judged.
pub struct Judged {
    pub clip: Clip,
    pub report: Report,
}

impl Judged {
    /// Each issue as (level, code, time).
    fn found(&self) -> Vec<(&'static str, &'static str, f32)> {
        self.report.issues.iter().map(|i| (i.level, i.code, i.t)).collect()
    }
}

/// Compile a motion (as read, or a changed copy) and judge it as `tametsume` would, by the
/// motion's own kind unless `harness` names another. `advise` adds the slow `whole_body` tries.
pub fn judge(path: &Path, table: Table, skeleton: &Skeleton, harness: &Harness, advise: bool) -> Result<Judged, String> {
    let Loaded { mut clip, previous, next, table } = crate::load_table(path, table, skeleton, &[])?;
    harness.apply(&mut clip)?;
    let mut report = check::check(&clip, previous.as_ref());
    if advise && !clip.floating {
        report.issues.extend(crate::advise::advise(&table, skeleton, previous.as_ref(), &clip));
    }
    report.issues.extend(next.and_then(|n| check::handover(&clip, &n)));
    report.issues.retain(|i| clip.profile.judges(i.code));
    Ok(Judged { clip, report })
}

fn read(path: &Path) -> Result<Table, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    text.parse().map_err(|e: toml::de::Error| format!("{}: {e}", path.display()))
}

// ---- Reading and changing a motion table -------------------------------------------------

fn keys(t: &Table) -> Vec<Table> {
    t.get("keys").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(|k| k.as_table().cloned()).collect())
}

fn set_keys(t: &mut Table, keys: Vec<Table>) {
    t.insert("keys".into(), Value::Array(keys.into_iter().map(Value::Table).collect()));
}

fn key_pose(k: &Table) -> String {
    k.get("pose").and_then(Value::as_str).unwrap_or_default().to_string()
}

fn key_t(k: &Table) -> f32 {
    k.get("t").and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))).unwrap_or(0.0) as f32
}

fn flag(k: &Table, name: &str) -> bool {
    k.get(name).and_then(Value::as_bool).unwrap_or(false)
}

fn number(v: &Value) -> Option<f32> {
    v.as_float().or(v.as_integer().map(|i| i as f64)).map(|x| x as f32)
}

/// A pose's field, following `from`.
fn field(t: &Table, pose: &str, name: &str) -> Option<Value> {
    let poses = t.get("poses")?.as_table()?;
    let mut at = pose.to_string();
    for _ in 0..16 {
        let p = poses.get(&at)?.as_table()?;
        if let Some(v) = p.get(name) {
            return Some(v.clone());
        }
        at = p.get("from")?.as_str()?.to_string();
    }
    None
}

fn vec3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some(Vec3::new(number(&a[0])?, number(&a[1])?, number(&a[2])?))
}

fn value(v: Vec3) -> Value {
    let r = |x: f32| ((x * 1000.0).round() / 1000.0) as f64;
    Value::Array(vec![r(v.x).into(), r(v.y).into(), r(v.z).into()])
}

fn pose_vec(t: &Table, pose: &str, name: &str) -> Option<Vec3> {
    field(t, pose, name).as_ref().and_then(vec3)
}

/// The first key that lands a blow with the weapon (or the fist, empty-handed).
fn hit_key(t: &Table) -> Option<usize> {
    keys(t).iter().position(|k| flag(k, "hit") && k.get("strike").and_then(Value::as_str).is_none_or(|s| s == "weapon"))
}

/// Put `changes` on the pose of key `index` and of the keys next to it on the same pose (a
/// held pose stays held), through a new pose so the other keys keep the old one.
fn change_key(t: &mut Table, index: usize, changes: &[(&str, Value)]) -> Option<()> {
    let mut list = keys(t);
    let old = key_pose(list.get(index)?);
    let name = format!("{old}__dryrun{index}");
    let mut pose = Table::new();
    pose.insert("from".into(), old.clone().into());
    for (k, v) in changes {
        pose.insert((*k).into(), v.clone());
    }
    t.get_mut("poses")?.as_table_mut()?.insert(name.clone(), Value::Table(pose));
    let (mut lo, mut hi) = (index, index);
    while lo > 0 && key_pose(&list[lo - 1]) == old {
        lo -= 1;
    }
    while hi + 1 < list.len() && key_pose(&list[hi + 1]) == old {
        hi += 1;
    }
    for k in &mut list[lo..=hi] {
        k.insert("pose".into(), name.clone().into());
    }
    set_keys(t, list);
    Some(())
}

/// The key the blow is gathered on: the last one before the hit on another pose.
fn gather_key(t: &Table, hit: usize) -> Option<usize> {
    let list = keys(t);
    let pose = key_pose(&list[hit]);
    (1..hit).rev().find(|&i| key_pose(&list[i]) != pose)
}

/// The key the blow follows through to: the first after the hit on another pose.
fn follow_key(t: &Table, hit: usize) -> Option<usize> {
    let list = keys(t);
    let pose = key_pose(&list[hit]);
    (hit + 1..list.len()).find(|&i| key_pose(&list[i]) != pose)
}

fn frame_of(t: f32, clip: &Clip) -> usize {
    ((t * FPS as f32).round() as usize).min(clip.frames.len().saturating_sub(1))
}

fn reversed(t: &Table) -> bool {
    t.get("weapon").and_then(|w| w.get("reversed")).and_then(Value::as_bool).unwrap_or(false)
}

fn sword(t: &Table) -> bool {
    let kind = t.get("weapon").and_then(|w| w.get("kind")).and_then(Value::as_str).unwrap_or("sword");
    matches!(kind, "sword" | "dual")
}

// ---- The defects ---------------------------------------------------------------------------

/// What a seed did, for the record: which key it changed and the frame to look at.
pub struct Seeded {
    pub change: String,
    pub frame_t: f32,
}

/// One kind of defect, how to put it into a motion and how to tell it is there.
pub struct Defect {
    pub id: &'static str,
    pub what: &'static str,
    /// A person has seen this on a clip (the first to cover).
    pub seen: bool,
    /// Codes any of which says it.
    pub expect: &'static [&'static str],
    /// Run the `whole_body` tries too (slow): only for defects they name.
    pub advise: bool,
    seed: fn(&mut Table, &Path, &Judged, &Skeleton, &Harness) -> Option<Seeded>,
    /// The defect measured on the seeded clip, and whether it is there, against the good one.
    measure: fn(&Judged, &Judged, &Seeded) -> Option<(String, bool)>,
}

fn always(_: &Judged, _: &Judged, _: &Seeded) -> Option<(String, bool)> {
    None
}

/// The edge at the hit: degrees off the travel as held.
fn edge(j: &Judged) -> Option<f32> {
    j.report.chain.first().and_then(|c| c.edge_deg).map(|e| e[0])
}

/// The edge through the swing into the hit keyed at `at`: the worst two cutting frames running,
/// as the lesser of them, degrees off the travel.
fn mid_swing_edge(clip: &Clip, at: f32) -> Option<f32> {
    // A hit lands on the next whole frame after its key (`compile`).
    let t = clip.hits.iter().copied().find(|h| (h - at).abs() < 1.5 / FPS as f32).unwrap_or(at);
    let hit = frame_of(t, clip);
    let phase = crate::measure::phases(clip);
    let edges: Vec<(usize, f32)> =
        crate::check::edge_frames(clip, &phase).into_iter().filter(|e| e.2 == 2 && e.0 < hit && e.0 + 20 > hit).map(|e| (e.0, e.1)).collect();
    edges.windows(2).filter(|w| w[1].0 == w[0].0 + 1).map(|w| w[0].1.min(w[1].1)).reduce(f32::max)
}

fn grip_at(j: &Judged, s: &Seeded) -> Option<(f32, f32)> {
    // A hit lands on the next whole frame after its key (`compile`): measure the frame the
    // game freezes on, not the one before it.
    let t = j.clip.hits.iter().copied().find(|h| (h - s.frame_t).abs() < 1.5 / FPS as f32).unwrap_or(s.frame_t);
    let f = &j.clip.frames[frame_of(t, &j.clip)];
    crate::measure::grip(f).map(|(angle, wrist)| (angle, wrist.y))
}

/// The worst one-frame turn of the right upper arm or forearm within 3 frames of `at`, degrees.
fn arm_jump(j: &Judged, at: usize) -> f32 {
    let f = &j.clip.frames;
    let mut worst = 0.0f32;
    for i in at.saturating_sub(3).max(1)..(at + 4).min(f.len()) {
        for b in [Bone::RUpperArm, Bone::RLowerArm] {
            let a = f[i - 1].rotation[b as usize].angle_between(f[i].rotation[b as usize]).to_degrees();
            worst = worst.max(a);
        }
    }
    worst
}

/// Turn the blade at `key` about each of `axes` by a few angles and keep the turn that
/// `score` likes best on the compiled copy, among those the arm can hold without the tool
/// turning the blade back. Returns the blade written, and the score.
fn turn_blade(t: &Table, path: &Path, skeleton: &Skeleton, key: usize, axes: &[Vec3], score: impl Fn(&Clip, usize) -> Option<f32>) -> Option<(Vec3, f32)> {
    let k = keys(t).get(key)?.clone();
    let blade = pose_vec(t, &key_pose(&k), "blade")?;
    let at = key_t(&k);
    let mut best: Option<(Vec3, f32)> = None;
    for &axis in axes {
        for deg in [-75.0f32, -50.0, -25.0, 25.0, 50.0, 75.0] {
            let turned = Quat::from_axis_angle(axis.normalize(), deg.to_radians()) * blade;
            let mut copy = t.clone();
            // The motion it hands over to is not needed to find the turn.
            copy.remove("then");
            change_key(&mut copy, key, &[("blade", value(turned))])?;
            let Ok(Loaded { clip, .. }) = crate::load_table(path, copy, skeleton, &[]) else { continue };
            let frame = frame_of(at, &clip);
            let f = &clip.frames[frame];
            if f.gave[1].max(f.blade_off) > 12.0 {
                continue;
            }
            let Some(value) = score(&clip, frame) else { continue };
            if best.is_none_or(|b| value > b.1) {
                best = Some((turned, value));
            }
        }
    }
    best
}

/// Turn the blade at `key` until the wrist bends nearest `target` degrees of deviation
/// (positive toward the thumb).
fn crank(t: &mut Table, path: &Path, skeleton: &Skeleton, key: usize, target: f32) -> Option<Seeded> {
    let at = key_t(keys(t).get(key)?);
    let (turned, _) = turn_blade(t, path, skeleton, key, &[Vec3::X, Vec3::Y, Vec3::Z], |clip, frame| {
        crate::measure::grip(&clip.frames[frame]).map(|(_, w)| -(w.y - target).abs())
    })?;
    change_key(t, key, &[("blade", value(turned))])?;
    Some(Seeded { change: format!("`blade` at {at:.2} turned to {}", value(turned)), frame_t: at })
}

fn measured_grip(base: &Judged, seeded: &Judged, s: &Seeded, past: f32) -> Option<(String, bool)> {
    let (_, before) = grip_at(base, s)?;
    let (angle, after) = grip_at(seeded, s)?;
    Some((format!("deviation {before:.0} -> {after:.0} (angle {angle:.0})"), after >= past && after - before >= 10.0))
}

pub const DEFECTS: &[Defect] = &[
    Defect {
        id: "edge_off_travel",
        what: "the edge does not lead the cut: the hit's blade turned about the way the tip travels, so the flat or the back meets the target",
        seen: true,
        // The frames round the hit trail with it, so the swing check may name it first.
        expect: &["flat_cut", "wrist_edge", "edge_trails"],
        advise: false,
        seed: |t, path, base, skeleton, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let at = key_t(&keys(t)[hit]);
            let f = &base.clip.frames;
            let i = frame_of(at, &base.clip).max(2);
            let travel = (f[i].tip - f[i - 2].tip).normalize_or_zero();
            let (turned, off) = turn_blade(t, path, skeleton, hit, &[travel], |clip, _| crate::check::edge_off(&clip.frames, at).map(|e| e.0))?;
            change_key(t, hit, &[("blade", value(turned))])?;
            Some(Seeded { change: format!("hit `blade` turned about the travel to {} (edge {off:.0} deg off)", value(turned)), frame_t: at })
        },
        measure: |b, s, _| {
            let (before, after) = (edge(b)?, edge(s)?);
            Some((format!("edge {before:.0} -> {after:.0} deg off the travel"), after > 60.0 && after - before > 25.0))
        },
    },
    Defect {
        id: "edge_flipped_mid_swing",
        what: "the edge leads at the hit but trails through the middle of the swing: the gathered blade turned so the flat or the back cuts the air until the wrist rolls over at the last moment",
        seen: false,
        expect: &["edge_trails"],
        advise: false,
        seed: |t, path, base, skeleton, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let at = key_t(&keys(t)[hit]);
            let before = crate::check::edge_off(&base.clip.frames, at).map_or(0.0, |e| e.0);
            let f = &base.clip.frames;
            let i = frame_of(at, &base.clip).max(2);
            let travel = (f[i].tip - f[i - 2].tip).normalize_or_zero();
            let (turned, off) = turn_blade(t, path, skeleton, gather, &[travel, Vec3::X, Vec3::Y, Vec3::Z], |clip, _| {
                // The hit itself must still cut: only the middle of the swing is wrong.
                let hit_edge = crate::check::edge_off(&clip.frames, at).map_or(0.0, |e| e.0);
                if hit_edge > 35.0 || hit_edge > before + 15.0 {
                    return None;
                }
                mid_swing_edge(clip, at)
            })?;
            change_key(t, gather, &[("blade", value(turned))])?;
            let gt = key_t(&keys(t)[gather]);
            Some(Seeded { change: format!("gathered `blade` at {gt:.2} turned to {} (mid-swing edge {off:.0} deg off)", value(turned)), frame_t: at })
        },
        measure: |b, s, seeded| {
            let before = mid_swing_edge(&b.clip, seeded.frame_t).unwrap_or(0.0);
            let after = mid_swing_edge(&s.clip, seeded.frame_t)?;
            let hit = crate::check::edge_off(&s.clip.frames, seeded.frame_t).map_or(0.0, |e| e.0);
            Some((format!("mid-swing edge {before:.0} -> {after:.0} deg off the travel, {hit:.0} at the hit"), after > 75.0 && after - before > 30.0))
        },
    },
    Defect {
        id: "edge_reversed",
        what: "the back of the blade leads: the weapon's edge mounted the other way",
        seen: true,
        // At the hit it is a flat cut; through the swing and the follow-through the back leads.
        expect: &["flat_cut", "edge_trails"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let at = key_t(&keys(t)[hit]);
            let weapon = t.entry("weapon").or_insert(Table::new().into()).as_table_mut()?;
            weapon.insert("edge".into(), value(Vec3::new(0.0, 1.0, 0.0)));
            Some(Seeded { change: "[weapon] edge = [0, 1, 0]".into(), frame_t: at })
        },
        measure: |b, s, _| match (edge(b), edge(s)) {
            (Some(before), Some(after)) => Some((format!("edge {before:.0} -> {after:.0} deg off the travel"), after > 60.0)),
            // No sideways travel at the hit (a thrust): no edge to lead.
            _ => Some(("no edge travel at the hit".into(), false)),
        },
    },
    Defect {
        id: "wrist_cranked_hit",
        what: "the wrist cranked toward the thumb at the hit (the blade cocked back as it lands)",
        seen: true,
        expect: &["grip_off", "wrist_bent", "wrist_edge"],
        advise: false,
        seed: |t, path, _, skeleton, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            crank(t, path, skeleton, hit, 35.0)
        },
        measure: |b, s, seeded| measured_grip(b, s, seeded, 20.0),
    },
    Defect {
        id: "wrist_cranked_windup",
        what: "the wrist cranked 35-45 degrees toward the thumb at the gathered pose",
        seen: true,
        expect: &["grip_off", "wrist_bent"],
        advise: false,
        seed: |t, path, _, skeleton, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            crank(t, path, skeleton, gather, 40.0)
        },
        measure: |b, s, seeded| measured_grip(b, s, seeded, 35.0),
    },
    Defect {
        id: "blade_tucked",
        what: "the blade tucked along the flank under the arm at the gathered pose (the coil of a rejected parry)",
        seen: true,
        expect: &["blade_tucked", "blade_close", "blade_hits_body", "handle_in_body"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let at = key_t(&keys(t)[gather]);
            change_key(t, gather, &[
                ("right_hand", value(Vec3::new(0.2, 0.95, 0.15))),
                ("right_elbow", value(Vec3::new(0.6, -0.8, 0.2))),
                ("blade", value(Vec3::new(-0.15, 0.1, -1.0))),
                ("two_handed", false.into()),
            ])?;
            Some(Seeded { change: "gather: the rejected parry's coil, fist at the right hip, blade pointing back past the flank".into(), frame_t: at })
        },
        measure: |b, s, _| Some((
            format!("tucked frames {} -> {}, clearance {:.0} -> {:.0} cm", b.report.tucked_frames, s.report.tucked_frames, b.report.blade_clearance_cm, s.report.blade_clearance_cm),
            s.report.tucked_frames > b.report.tucked_frames || s.report.blade_clearance_cm < 2.0,
        )),
    },
    Defect {
        id: "handle_in_chest",
        what: "the handle buried in the chest: the hand pulled in to the sternum with the point forward",
        seen: true,
        expect: &["handle_in_body", "blade_tucked"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let at = key_t(&keys(t)[gather]);
            change_key(t, gather, &[
                ("right_hand", value(Vec3::new(0.02, 1.12, 0.14))),
                ("blade", value(Vec3::new(0.0, 0.5, 1.0))),
                ("two_handed", false.into()),
            ])?;
            Some(Seeded { change: "gather: hand at the sternum, point forward and up".into(), frame_t: at })
        },
        // The arm may not hold the blade that way: the solver turns it (`blade_adjusted`) and
        // the handle never reaches the chest.
        measure: |b, s, _| Some((
            format!("handle {:.1} -> {:.1} cm into the body", b.report.handle_depth_cm, s.report.handle_depth_cm),
            s.report.handle_depth_cm > 3.0,
        )),
    },
    Defect {
        id: "upward_scoop",
        what: "an upward scoop: the hand comes in low and rises through the hit",
        seen: true,
        expect: &["swing_scoop"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let follow = follow_key(t, hit)?;
            let list = keys(t);
            let (g, f) = (key_pose(&list[gather]), key_pose(&list[follow]));
            let low = pose_vec(t, &g, "right_hand")? * Vec3::new(1.0, 0.0, 1.0) + Vec3::Y * 0.8;
            let high = pose_vec(t, &f, "right_hand")? * Vec3::new(1.0, 0.0, 1.0) + Vec3::Y * 1.35;
            change_key(t, gather, &[("right_hand", value(low)), ("blade", value(Vec3::new(0.3, -0.4, -0.85)))])?;
            change_key(t, follow, &[("right_hand", value(high)), ("blade", value(Vec3::new(-0.3, 0.85, 0.4)))])?;
            Some(Seeded { change: "gather hand at hip height with the point trailing low, follow-through hand at 1.35 m pointing up".into(), frame_t: key_t(&list[hit]) })
        },
        measure: |b, s, _| {
            let rise = |j: &Judged| j.report.swings.first().map(|w| w.rise_deg);
            let (before, after) = (rise(b)?, rise(s)?);
            Some((format!("tip rises {before:.0} -> {after:.0} deg through the hit"), after > 45.0))
        },
    },
    Defect {
        id: "limb_pop",
        what: "the arm flips to its other solution for one frame in the held wind-up",
        seen: true,
        expect: &["limb_pop", "limb_snap", "joint_limit"],
        advise: false,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let mut list = keys(t);
            let pose = key_pose(&list[gather]);
            let start = key_t(&list[gather]);
            // The hold: a `hold` on the key, or the same pose keyed again.
            let held = list[gather].get("hold").and_then(number).unwrap_or(0.0);
            let end = if held > 0.0 { start + held } else if key_pose(&list[gather + 1]) == pose { key_t(&list[gather + 1]) } else { return None };
            if end - start < 4.0 / FPS as f32 {
                return None;
            }
            let elbow = pose_vec(t, &pose, "right_elbow")?;
            let name = format!("{pose}__dryrun_pop");
            let mut flipped = Table::new();
            flipped.insert("from".into(), pose.clone().into());
            // The other side of the arm: out becomes in, down becomes up.
            flipped.insert("right_elbow".into(), value(Vec3::new(-elbow.x, -elbow.y, elbow.z)));
            t.get_mut("poses")?.as_table_mut()?.insert(name.clone(), Value::Table(flipped));
            let mid = ((start + end) * 0.5 * FPS as f32).round() / FPS as f32;
            let at = |when: f32, p: &str| {
                let mut k = Table::new();
                k.insert("t".into(), ((when * 1000.0).round() / 1000.0).into());
                k.insert("pose".into(), p.into());
                k.insert("ease".into(), "linear".into());
                k
            };
            let step = 1.0 / FPS as f32;
            let mut added = vec![at(mid - step, &pose), at(mid, &name), at(mid + step, &pose)];
            if held > 0.0 {
                list[gather].remove("hold");
                added.push(at(end, &pose));
            }
            list.splice(gather + 1..gather + 1, added);
            set_keys(t, list);
            Some(Seeded { change: format!("one frame at {mid:.3} with `right_elbow` reversed"), frame_t: mid })
        },
        measure: |b, s, seeded| {
            let at = frame_of(seeded.frame_t, &s.clip);
            let (before, after) = (arm_jump(b, at), arm_jump(s, at));
            Some((format!("worst one-frame arm turn {before:.0} -> {after:.0} deg"), after > before + 15.0))
        },
    },
    Defect {
        id: "no_hold",
        what: "an anime burst with no hold: the gathered pose is not held before the release",
        seen: true,
        expect: &["no_tame"],
        advise: false,
        seed: |t, _, _, _, _| {
            let tsume = t.get("feel").and_then(|f| f.get("tsume")).and_then(number).unwrap_or(0.0);
            if tsume < 0.5 {
                return None;
            }
            let hit = hit_key(t)?;
            let mut list = keys(t);
            let gather = gather_key(t, hit)?;
            let pose = key_pose(&list[gather]);
            let had = list[gather].remove("hold").is_some();
            // A hold written as the same pose keyed twice: drop the earlier one.
            let twice = gather > 0 && key_pose(&list[gather - 1]) == pose;
            if twice {
                list.remove(gather - 1);
            }
            if !had && !twice {
                return None;
            }
            let at = key_t(&list[gather - usize::from(twice)]);
            set_keys(t, list);
            Some(Seeded { change: format!("hold on `{pose}` removed"), frame_t: at })
        },
        measure: |b, s, _| {
            let held = |j: &Judged| j.report.staging.first().map(|st| st.held_frames);
            let (before, after) = (held(b)?, held(s)?);
            Some((format!("held frames {before} -> {after}"), after < 3))
        },
    },
    Defect {
        id: "arms_only",
        what: "an arms-only cut: the trunk is already where the hit leaves it, so only the arms swing",
        seen: true,
        expect: &["arms_only", "whole_body", "trunk_against"],
        advise: true,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let list = keys(t);
            let pose = key_pose(&list[hit]);
            let turns: Vec<(&str, Value)> = ["hips", "hips_turn", "waist_turn", "chest_turn"]
                .into_iter()
                .filter_map(|n| field(t, &pose, n).map(|v| (n, v)))
                .collect();
            if turns.is_empty() {
                return None;
            }
            let mut done = Vec::new();
            for i in 1..hit {
                let p = key_pose(&keys(t)[i]);
                if p != pose && !done.contains(&p) {
                    change_key(t, i, &turns)?;
                    done.push(p);
                }
            }
            // The hit itself is unchanged: look at the gathered pose, where the trunk no longer coils.
            let at = gather_key(t, hit).map_or(key_t(&list[hit]), |g| key_t(&list[g]));
            Some(Seeded { change: format!("hips position and hips, waist and chest turns of `{pose}` written into every key before it"), frame_t: at })
        },
        measure: |b, s, _| {
            let share = |j: &Judged| j.report.chain.first().map(|c| c.trunk_share);
            let (before, after) = (share(b)?, share(s)?);
            Some((format!("trunk_share {before:.2} -> {after:.2}"), after < 0.1))
        },
    },
    Defect {
        id: "hit_early",
        what: "the hit time moved onto the gathered pose: the frozen frame shows the wind-up",
        seen: false,
        expect: &["weak_impact", "late_hit"],
        advise: false,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let gather = gather_key(t, hit)?;
            let mut list = keys(t);
            let moved: Vec<String> = ["hit", "stop", "ease"].iter().filter(|n| list[hit].contains_key(**n)).map(|s| s.to_string()).collect();
            for n in moved {
                let v = list[hit].remove(&n).unwrap();
                if n != "ease" {
                    list[gather].insert(n, v);
                }
            }
            let at = key_t(&list[gather]);
            set_keys(t, list);
            Some(Seeded { change: format!("`hit` moved to the key at {at:.2}"), frame_t: at })
        },
        measure: always,
    },
    Defect {
        id: "foot_slide",
        what: "the front foot slides 15 cm along the floor into the hit",
        seen: true,
        expect: &["foot_slide"],
        advise: false,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let list = keys(t);
            let pose = key_pose(&list[hit]);
            if field(t, &pose, "air").and_then(|v| v.as_bool()).unwrap_or(false) {
                return None;
            }
            let gather = gather_key(t, hit)?;
            let before = key_pose(&list[gather]);
            for side in ["left_foot", "right_foot"] {
                let foot = pose_vec(t, &pose, side)?;
                let pitch = |p: &str| field(t, p, &format!("{side}_turn")).as_ref().and_then(|v| v.as_array()?.get(1).and_then(number)).unwrap_or(0.0);
                // Planted through the blow: on the floor, toes down, not moved.
                let still = pose_vec(t, &before, side).is_some_and(|b| b.distance(foot) < 0.01);
                if foot.y < 0.11 && pitch(&pose) > -1.0 && pitch(&before) > -1.0 && still {
                    let moved = foot + Vec3::new(0.0, 0.0, 0.15);
                    change_key(t, hit, &[(side, value(moved))])?;
                    return Some(Seeded { change: format!("hit `{side}` {foot} -> {moved}, planted at the gather"), frame_t: key_t(&list[hit]) });
                }
            }
            None
        },
        measure: |b, s, _| Some((format!("slide {:.0} -> {:.0} cm", b.report.foot_slide_cm, s.report.foot_slide_cm), s.report.foot_slide_cm > b.report.foot_slide_cm + 4.0)),
    },
    Defect {
        id: "blade_into_body",
        what: "the follow-through blade points back into the trunk",
        seen: true,
        expect: &["blade_hits_body", "blade_close", "blade_adjusted"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let follow = follow_key(t, hit)?;
            let list = keys(t);
            let hand = pose_vec(t, &key_pose(&list[follow]), "right_hand")?;
            let hips = pose_vec(t, &key_pose(&list[follow]), "hips").unwrap_or(Vec3::ZERO);
            let into = (Vec3::new(hips.x, 1.05, hips.z) - hand).normalize_or_zero();
            change_key(t, follow, &[("blade", value(into))])?;
            Some(Seeded { change: format!("follow-through `blade` -> {into:?}, at the chest"), frame_t: key_t(&list[follow]) })
        },
        measure: |b, s, _| Some((format!("clearance {:.0} -> {:.0} cm", b.report.blade_clearance_cm, s.report.blade_clearance_cm), s.report.blade_clearance_cm < 0.0)),
    },
    Defect {
        id: "spin_unwound",
        what: "a spin past 270 degrees without its final value on the last pose, so the body winds back",
        seen: true,
        expect: &["turn_unwinds"],
        advise: false,
        seed: |t, _, _, _, _| {
            let list = keys(t);
            let last = list.len() - 1;
            let turned = (0..last).find(|&i| field(t, &key_pose(&list[i]), "spin").and_then(|v| number(&v)).is_some_and(|s| s.abs() >= 270.0))?;
            let spin = field(t, &key_pose(&list[turned]), "spin").and_then(|v| number(&v))?;
            change_key(t, last, &[("spin", 0.0.into())])?;
            Some(Seeded { change: format!("last pose `spin` {spin} -> 0"), frame_t: key_t(&list[last]) })
        },
        measure: always,
    },
    Defect {
        id: "out_of_reach",
        what: "the hit hand written 30 cm further forward than the arm reaches",
        seen: false,
        expect: &["out_of_reach"],
        advise: false,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let list = keys(t);
            let hand = pose_vec(t, &key_pose(&list[hit]), "right_hand")?;
            let moved = hand + Vec3::new(0.0, 0.0, 0.3);
            change_key(t, hit, &[("right_hand", value(moved))])?;
            Some(Seeded { change: format!("hit `right_hand` z + 0.3 m"), frame_t: key_t(&list[hit]) })
        },
        measure: |b, s, _| Some((format!("overreach {:.0} -> {:.0} cm", b.report.max_overreach_cm, s.report.max_overreach_cm), s.report.max_overreach_cm > 5.0)),
    },
    Defect {
        id: "weapon_in_floor",
        what: "the follow-through drives the weapon into the ground",
        seen: false,
        expect: &["weapon_in_floor"],
        advise: false,
        seed: |t, _, _, _, _| {
            if !sword(t) {
                return None;
            }
            let hit = hit_key(t)?;
            let follow = follow_key(t, hit)?;
            let list = keys(t);
            let hand = pose_vec(t, &key_pose(&list[follow]), "right_hand")?;
            let low = Vec3::new(hand.x, 0.55, hand.z.max(0.3));
            change_key(t, follow, &[("right_hand", value(low)), ("blade", value(Vec3::new(0.0, -1.0, 0.25)))])?;
            Some(Seeded { change: "follow-through hand at 0.55 m, point straight down".into(), frame_t: key_t(&list[follow]) })
        },
        measure: |_, s, _| {
            let lowest = s.clip.frames.iter().filter(|f| f.air < 0.5).map(|f| f.tip.y).fold(f32::MAX, f32::min);
            Some((format!("lowest tip {:.0} cm", lowest * 100.0), lowest < 0.0))
        },
    },
    Defect {
        id: "raised_elbow",
        what: "the elbow cocked up over the shoulder while the hand is low",
        seen: false,
        expect: &["raised_elbow", "joint_limit"],
        advise: false,
        seed: |t, _, _, _, _| {
            let hit = hit_key(t)?;
            let follow = follow_key(t, hit)?;
            let list = keys(t);
            let hand = pose_vec(t, &key_pose(&list[follow]), "right_hand")?;
            if hand.y > 1.15 {
                return None;
            }
            change_key(t, follow, &[("right_elbow", value(Vec3::new(0.3, 1.0, -0.2)))])?;
            Some(Seeded { change: "follow-through `right_elbow` = [0.3, 1, -0.2]".into(), frame_t: key_t(&list[follow]) })
        },
        measure: |b, s, seeded| {
            let lift = |j: &Judged| {
                let f = &j.clip.frames[frame_of(seeded.frame_t, &j.clip)];
                (f.position[Bone::RLowerArm as usize].y - f.position[Bone::RUpperArm as usize].y) * 100.0
            };
            let (before, after) = (lift(b), lift(s));
            Some((format!("elbow {before:.0} -> {after:.0} cm above the shoulder"), after > 3.0 && after - before > 8.0))
        },
    },
    Defect {
        id: "inverted_grip",
        what: "the weapon held end for end: `length` and `handle` swapped and every `blade` turned round, to fake a blade trailing behind (a consumer's walk/run feedback); the handle then leaves the fist by the thumb",
        seen: true,
        expect: &["grip_inverted"],
        advise: false,
        seed: |t, _, base, _, _| {
            if !sword(t) {
                return None;
            }
            let was_reversed = reversed(t);
            let weapon = t.entry("weapon").or_insert(Table::new().into()).as_table_mut()?;
            // A reversed carry faked this way is what the consumer did: the flag left out.
            weapon.remove("reversed");
            let d = crate::spec::Weapon::default();
            let length = weapon.get("length").and_then(number).unwrap_or(d.length);
            let handle = weapon.get("handle").and_then(number).unwrap_or(d.handle);
            weapon.insert("length".into(), (handle as f64).into());
            weapon.insert("handle".into(), (length as f64).into());
            // The author then writes where the real blade (now the "handle") should point.
            let poses = t.get_mut("poses")?.as_table_mut()?;
            for (_, pose) in poses.iter_mut() {
                if let Some(blade) = pose.get("blade").and_then(vec3) {
                    pose.as_table_mut()?.insert("blade".into(), value(-blade));
                }
            }
            let at = base.clip.hits.first().copied().unwrap_or(0.0);
            Some(Seeded {
                change: format!("[weapon] length = {handle}, handle = {length}{}; every `blade` turned round", if was_reversed { ", `reversed` taken out" } else { "" }),
                frame_t: at,
            })
        },
        measure: |_, s, seeded| {
            let f = &s.clip.frames[frame_of(seeded.frame_t, &s.clip)];
            let side = crate::hold::sides(f, &s.clip.skeleton).first().map(|x| x.1.butt_thumb)?;
            Some((format!("butt on the thumb axis {side:.2} (1 = thumb side)"), side > crate::hold::SIDE))
        },
    },
    Defect {
        id: "blade_in_line_carry",
        what: "a sword carried with arm and blade in one straight line, which a fist cannot hold: a mount leaning the blade toward the fingertips (`lean` 70) and every pose's `blade` written along its forearm",
        seen: true,
        expect: &["grip_off"],
        advise: false,
        seed: |t, _, base, _, _| {
            // A carry: a one-handed sword and no blow struck with it.
            if !sword(t) || reversed(t) || hit_key(t).is_some() {
                return None;
            }
            let list = keys(t);
            let mut written = Vec::new();
            for k in &list {
                let pose = key_pose(k);
                if written.contains(&pose) {
                    continue;
                }
                if field(t, &pose, "two_handed").and_then(|v| v.as_bool()).unwrap_or(false)
                    || field(t, &pose, "arms").is_some_and(|a| a.as_str() == Some("chest"))
                {
                    return None;
                }
                let f = &base.clip.frames[frame_of(key_t(k), &base.clip)];
                let forearm = (f.position[Bone::RHand as usize] - f.position[Bone::RLowerArm as usize]).normalize();
                let blade = Vec3::new(forearm.x, forearm.y, -forearm.z);
                t.get_mut("poses")?.as_table_mut()?.get_mut(&pose)?.as_table_mut()?.insert("blade".into(), value(blade));
                written.push(pose);
            }
            // No wrist takes the blade that far round: the solver would turn it back. A mount
            // leaning the blade toward the fingertips lets it through, as a game's attachment can.
            let weapon = t.entry("weapon").or_insert(Table::new().into()).as_table_mut()?;
            weapon.insert("lean".into(), 70.0.into());
            let at = key_t(list.first()?);
            Some(Seeded { change: format!("`lean` = 70 and `blade` along the forearm on {} poses", written.len()), frame_t: at })
        },
        measure: |b, s, _| {
            let low = |j: &Judged| j.report.grip.as_ref().map(|g| g.blade_forearm_deg[0]);
            let (before, after) = (low(b)?, low(s)?);
            Some((format!("blade off the forearm, 5th percentile {before:.0} -> {after:.0} deg"), after < 12.0 && before - after > 10.0))
        },
    },
    Defect {
        id: "no_return",
        what: "the motion ends on its follow-through instead of the idle it hands over to",
        seen: false,
        expect: &["end_gap"],
        advise: false,
        seed: |t, _, _, _, _| {
            t.get("then")?;
            let hit = hit_key(t)?;
            let follow = follow_key(t, hit)?;
            let mut list = keys(t);
            let pose = key_pose(&list[follow]);
            let last = list.len() - 1;
            list[last].insert("pose".into(), pose.clone().into());
            let at = key_t(&list[last]);
            set_keys(t, list);
            Some(Seeded { change: format!("last key on `{pose}`"), frame_t: at })
        },
        measure: always,
    },
];

// ---- Running ---------------------------------------------------------------------------

/// How the report met a seeded defect.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// An expected code, new on the seeded clip, as a warning or error.
    Caught,
    /// An expected code, but only as a hint (easy to pass over).
    Hinted,
    /// Not an expected code, but some new warning: the author is told something is wrong.
    Other,
    /// Nothing new above a hint: the report says nothing.
    Missed,
    /// The seed did not produce the defect on this motion (measured, or nothing changed on
    /// screen), so it proves nothing.
    NotSeeded,
    /// The motion's kind does not judge any of the expected codes, on purpose (a parry meets
    /// the blow with the flat): not a gap.
    Off,
}

#[derive(Serialize)]
pub struct Case {
    pub motion: String,
    pub kind: String,
    pub defect: &'static str,
    pub seen: bool,
    pub outcome: Outcome,
    pub expect: &'static [&'static str],
    /// New issues on the seeded clip, `level:code`.
    pub new: Vec<String>,
    pub change: String,
    /// The defect measured, good clip -> seeded.
    pub measured: Option<String>,
    /// Share of the game camera's pixels that changed at the seeded frame, in percent: how
    /// visible the defect is in play.
    pub visible_pct: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
}

#[derive(Serialize)]
pub struct CorpusEntry {
    pub motion: String,
    pub kind: String,
    /// Warnings and errors on the clip as shipped.
    pub warnings: Vec<String>,
    pub hints: Vec<String>,
    /// Warnings not on the known-defect ledger: defects of the tool.
    pub false_warnings: Vec<String>,
}

#[derive(Serialize)]
pub struct Matrix {
    pub corpus: Vec<CorpusEntry>,
    pub cases: Vec<Case>,
}

/// Issues on `seeded` that the good clip does not have at about the same time.
fn new_issues(base: &Judged, seeded: &Judged) -> Vec<(&'static str, &'static str)> {
    let had = base.found();
    let mut out: Vec<_> = seeded
        .found()
        .into_iter()
        .filter(|(l, c, t)| !had.iter().any(|(bl, bc, bt)| bl == l && bc == c && (bt - t).abs() < 0.05))
        .map(|(l, c, _)| (l, c))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn outcome(defect: &Defect, new: &[(&str, &str)], seeded: Option<bool>) -> Outcome {
    let expected = |c: &&str| defect.expect.contains(c);
    if new.iter().any(|(l, c)| *l != "hint" && expected(c)) {
        Outcome::Caught
    } else if new.iter().any(|(_, c)| expected(c)) {
        Outcome::Hinted
    } else if seeded == Some(false) {
        Outcome::NotSeeded
    } else if new.iter().any(|(l, _)| *l != "hint") {
        Outcome::Other
    } else {
        Outcome::Missed
    }
}

/// The game camera, three-quarter and side views of one frame, good above and seeded below.
fn pair(base: &Clip, seeded: &Clip, t: f32) -> crate::preview::Image {
    let a = crate::preview::moment(base, frame_of(t, base));
    let b = crate::preview::moment(seeded, frame_of(t, seeded));
    let mut rgb = a.rgb;
    rgb.extend_from_slice(&[255, 110, 110].repeat(a.w * 4));
    rgb.extend_from_slice(&b.rgb);
    crate::preview::Image { w: a.w, h: a.h + 4 + b.h, rgb }
}

/// Percent of the game camera's pixels that differ between the two clips at `t`.
fn visible(base: &Clip, seeded: &Clip, t: f32) -> f32 {
    let view = crate::preview::GAME;
    let a = crate::preview::render(base, frame_of(t, base), view, 230, 300);
    let b = crate::preview::render(seeded, frame_of(t, seeded), view, 230, 300);
    let back = &a.rgb[..3];
    let drawn = a.rgb.chunks(3).zip(b.rgb.chunks(3)).filter(|(p, q)| *p != back || *q != back).count();
    let changed = a.rgb.chunks(3).zip(b.rgb.chunks(3)).filter(|(p, q)| p.iter().zip(q.iter()).any(|(x, y)| x.abs_diff(*y) > 24)).count();
    (changed as f32 * 100.0 / drawn.max(1) as f32 * 10.0).round() / 10.0
}

/// The motion's name in the matrix: its path under `motions/` when it has one.
fn short(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    s.split_once("motions/").map_or(s.clone(), |(_, rest)| rest.to_string())
}

/// Seed every defect (or those named) into every motion and judge the copies.
pub fn run(files: &[PathBuf], only: &[String], skeleton: &Skeleton, harness: &Harness, out: &Path) -> Result<Matrix, String> {
    let gaps = out.join("gaps");
    std::fs::create_dir_all(&gaps).map_err(|e| e.to_string())?;
    let mut matrix = Matrix { corpus: Vec::new(), cases: Vec::new() };
    for path in files {
        let table = read(path)?;
        let name = short(path);
        let own = made_for(path)?;
        let skeleton = own.as_ref().unwrap_or(skeleton);
        let base = judge(path, table.clone(), skeleton, harness, false)?;
        let kind = base.clip.profile.kind.clone();
        let listed = KNOWN_DEFECTS.iter().find(|d| d.0 == name).map_or(&[][..], |d| d.1);
        let mut warnings: Vec<String> = base.report.issues.iter().filter(|i| i.level != "hint").map(|i| i.code.to_string()).collect();
        warnings.sort();
        warnings.dedup();
        let mut hints: Vec<String> = base.report.issues.iter().filter(|i| i.level == "hint").map(|i| i.code.to_string()).collect();
        hints.sort();
        hints.dedup();
        let false_warnings = warnings.iter().filter(|w| !listed.contains(&w.as_str())).cloned().collect();
        matrix.corpus.push(CorpusEntry { motion: name.clone(), kind: kind.clone(), warnings, hints, false_warnings });
        let mut advised: Option<Judged> = None;
        for defect in DEFECTS.iter().filter(|d| only.is_empty() || only.iter().any(|o| o == d.id)) {
            let mut copy = table.clone();
            let Some(seed) = (defect.seed)(&mut copy, path, &base, skeleton, harness) else { continue };
            let seeded = match judge(path, copy, skeleton, harness, defect.advise) {
                Ok(j) => j,
                Err(e) => {
                    eprintln!("{name} {}: {e}", defect.id);
                    continue;
                }
            };
            let good = if defect.advise {
                if advised.is_none() {
                    advised = Some(judge(path, table.clone(), skeleton, harness, true)?);
                }
                advised.as_ref().unwrap()
            } else {
                &base
            };
            let new = new_issues(good, &seeded);
            let measured = (defect.measure)(good, &seeded, &seed);
            let shown = visible(&good.clip, &seeded.clip, seed.frame_t);
            // Unmeasured and not a pixel changed: nothing was seeded.
            let there = measured.as_ref().map(|m| m.1).or((shown < 0.5).then_some(false));
            let mut result = outcome(defect, &new, there);
            if !defect.expect.iter().any(|c| base.clip.profile.judges(c)) && result != Outcome::NotSeeded {
                result = Outcome::Off;
            }
            let mut image = None;
            if matches!(result, Outcome::Missed | Outcome::Other | Outcome::NotSeeded | Outcome::Hinted) {
                let file = gaps.join(format!("{}__{}.png", name.trim_end_matches(".toml").replace('/', "_"), defect.id));
                pair(&good.clip, &seeded.clip, seed.frame_t).save(&file)?;
                image = Some(file.display().to_string());
            }
            matrix.cases.push(Case {
                motion: name.clone(),
                kind: kind.clone(),
                defect: defect.id,
                seen: defect.seen,
                outcome: result,
                expect: defect.expect,
                new: new.iter().map(|(l, c)| format!("{l}:{c}")).collect(),
                change: seed.change,
                measured: measured.map(|m| m.0),
                visible_pct: shown,
                image,
            });
        }
    }
    Ok(matrix)
}

/// The references judged as any clip: CC0 mocap cuts, read back onto `skeleton`.
pub fn references(skeleton: &Skeleton) -> Vec<CorpusEntry> {
    let mut out = Vec::new();
    for name in ["ual:sword_a", "ual:sword_b", "ual:sword_c"] {
        let Ok(text) = crate::measure::read(name) else { continue };
        let Ok(clip) = crate::measure::import(&text, skeleton, None) else { continue };
        let report = check::check(&clip, None);
        let listed = KNOWN_DEFECTS.iter().find(|d| d.0 == name).map_or(&[][..], |d| d.1);
        let mut warnings: Vec<String> = report.issues.iter().filter(|i| i.level != "hint" && clip.profile.judges(i.code)).map(|i| i.code.to_string()).collect();
        warnings.sort();
        warnings.dedup();
        let mut hints: Vec<String> = report.issues.iter().filter(|i| i.level == "hint").map(|i| i.code.to_string()).collect();
        hints.sort();
        hints.dedup();
        let false_warnings = warnings.iter().filter(|w| !listed.contains(&w.as_str())).cloned().collect();
        out.push(CorpusEntry { motion: name.into(), kind: clip.profile.kind.clone(), warnings, hints, false_warnings });
    }
    out
}

/// The matrix as Markdown: defects down, motions across; then the gaps and the corpus.
pub fn markdown(m: &Matrix) -> String {
    let mark = |o: Outcome| match o {
        Outcome::Caught => "caught",
        Outcome::Hinted => "hint",
        Outcome::Other => "other",
        Outcome::Missed => "**MISSED**",
        Outcome::NotSeeded => "n/s",
        Outcome::Off => "off",
    };
    let mut motions: Vec<&str> = m.cases.iter().map(|c| c.motion.as_str()).collect();
    motions.dedup();
    let mut s = String::from("# Dry run: seeded defects\n\n`caught` an expected code; `hint` only as a hint; `other` another warning; **MISSED** nothing above a hint; `n/s` the seed did not produce the defect here (measured); `off` the motion's kind does not judge it on purpose; blank: does not apply.\n\n");
    s += &format!("| defect | seen | {} |\n|---|---|{}\n", motions.iter().map(|n| n.trim_end_matches(".toml")).collect::<Vec<_>>().join(" | "), "---|".repeat(motions.len()));
    let mut tally: BTreeMap<&str, [usize; 6]> = BTreeMap::new();
    for d in DEFECTS {
        let row: Vec<String> = motions
            .iter()
            .map(|n| m.cases.iter().find(|c| c.motion == *n && c.defect == d.id).map_or(String::new(), |c| mark(c.outcome).to_string()))
            .collect();
        if row.iter().all(String::is_empty) {
            continue;
        }
        for c in m.cases.iter().filter(|c| c.defect == d.id) {
            tally.entry(d.id).or_default()[c.outcome as usize] += 1;
        }
        s += &format!("| {} | {} | {} |\n", d.id, if d.seen { "yes" } else { "" }, row.join(" | "));
    }
    s += "\n| defect | caught | hint | other | missed | n/s |\n|---|---|---|---|---|---|\n";
    for (id, t) in &tally {
        s += &format!("| {id} | {} | {} | {} | {} | {} |\n", t[0], t[1], t[2], t[3], t[4]);
    }
    s += "\n## Gaps: seeded, measured, and not reported\n\n";
    for c in m.cases.iter().filter(|c| matches!(c.outcome, Outcome::Missed | Outcome::Hinted | Outcome::Other)) {
        s += &format!("- {} in {} ({}): {}; {}. New: {}. Visible {:.1}% of the game view. {}\n",
            c.defect, c.motion, mark(c.outcome), c.change, c.measured.clone().unwrap_or_default(),
            if c.new.is_empty() { "nothing".into() } else { c.new.join(", ") }, c.visible_pct, c.image.clone().unwrap_or_default());
    }
    s += "\n## Good corpus: warnings on motions that are right for their kind\n\n| motion | kind | warnings | false warnings |\n|---|---|---|---|\n";
    for e in &m.corpus {
        s += &format!("| {} | {} | {} | {} |\n", e.motion, e.kind, e.warnings.join(", "), if e.false_warnings.is_empty() { "0".into() } else { format!("**{}**", e.false_warnings.join(", ")) });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions").join(rel)
    }

    /// Defects the report must keep naming: seeded into a shipped cut, each must come back
    /// as its own code. A change that loses one of these is a check that stopped working.
    #[test]
    fn seeded_defects_people_have_seen_are_still_reported() {
        let out = std::env::temp_dir().join("tametsume-dryrun-test");
        let only: Vec<String> = ["edge_reversed", "foot_slide", "blade_into_body", "out_of_reach"].map(String::from).to_vec();
        let m = run(&[motion("katana/slash_a.toml")], &only, &Skeleton::default(), &Harness::default(), &out).unwrap();
        assert_eq!(m.cases.len(), only.len());
        for c in &m.cases {
            assert_eq!(c.outcome, Outcome::Caught, "{} in {}: new {:?}, {}", c.defect, c.motion, c.new, c.measured.clone().unwrap_or_default());
        }
        assert!(m.corpus[0].false_warnings.is_empty(), "{:?}", m.corpus[0].false_warnings);
    }

    /// A weapon held end for end (`length` and `handle` swapped, as a consumer faked a
    /// reversed carry) and a carry with arm and blade in one line: both named, on the ordinary
    /// carries and on the reversed one, which pass as shipped.
    #[test]
    fn a_grip_held_end_for_end_and_a_blade_in_line_are_reported() {
        let out = std::env::temp_dir().join("tametsume-dryrun-grip-test");
        let only: Vec<String> = ["inverted_grip", "blade_in_line_carry"].map(String::from).to_vec();
        let files = [motion("anime/move/run_carry.toml"), motion("anime/move/walk_carry.toml"), motion("anime/move/run_carry_reversed.toml")];
        let m = run(&files, &only, &Skeleton::default(), &Harness::default(), &out).unwrap();
        // The in-line seed is for an ordinary grip; the reversed carry takes only the swap.
        assert_eq!(m.cases.len(), 5);
        for c in &m.cases {
            assert_eq!(c.outcome, Outcome::Caught, "{} in {}: new {:?}, {}", c.defect, c.motion, c.new, c.measured.clone().unwrap_or_default());
        }
        for e in &m.corpus {
            assert!(e.false_warnings.is_empty() && e.warnings.is_empty(), "{}: {:?}", e.motion, e.warnings);
        }
    }
}
