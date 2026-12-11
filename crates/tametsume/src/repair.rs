//! A fix that works, for the warnings a small change to one key pose can cure: the tool tries
//! turning the elbow hint or the blade, or moving the hand, on a copy of the motion, and names
//! the smallest change that clears the warning without bringing a new one.

use crate::check::Issue;
use crate::pose::resolve;
use crate::spec::MotionSpec;
use glam::{Quat, Vec3};
use std::collections::BTreeMap;

/// What can be tried for each warning: turn the elbow hint, turn the blade, move the hand.
fn remedies(code: &str) -> Option<(bool, bool, bool)> {
    Some(match code {
        "limb_pop" | "raised_elbow" | "wrist_snap" | "limb_snap" => (true, false, false),
        "arm_in_body" | "arms_cross" | "aim_strain" => (true, true, true),
        "wrist_bent" | "grip_off" | "flat_cut" | "joint_limit" => (true, true, false),
        "blade_tucked" | "blade_close" | "blade_hits_body" | "handle_in_body" => (false, true, true),
        "weapon_in_floor" | "blade_hidden" | "blade_off" | "blade_adjusted" | "edge_trails" => (false, true, false),
        _ => return None,
    })
}

/// Warnings by code, as the motion's kind judges them.
pub type Judged = BTreeMap<&'static str, usize>;

/// A field of `pose` as the file writes it, following `from`; `None` where the file leaves it
/// to the default or writes the arms from the chest (`arms = "chest"`), which the resolved pose
/// would not round-trip.
fn written(table: &toml::Table, spec: &MotionSpec, pose: &str, field: &str) -> Option<Vec3> {
    let poses = table.get("poses")?.as_table()?;
    let mut name = Some(pose.to_string());
    let mut chest = false;
    let mut found = None;
    let mut guard = 0;
    while let Some(n) = name {
        guard += 1;
        if guard > poses.len() + 1 {
            return None;
        }
        let p = poses.get(&n)?.as_table()?;
        chest |= p.get("arms").and_then(|a| a.as_str()) == Some("chest");
        // Written by name (`"out_down"`): not a vector to turn, so not tried.
        if found.is_none() && p.get(field).is_some_and(|v| !v.is_array()) {
            return None;
        }
        if found.is_none() {
            found = p.get(field).and_then(|v| v.as_array()).and_then(|a| {
                let f = |i: usize| a.get(i).and_then(|x| x.as_float().or_else(|| x.as_integer().map(|n| n as f64)));
                Some(Vec3::new(f(0)? as f32, f(1)? as f32, f(2)? as f32))
            });
        }
        name = p.get("from").and_then(|f| f.as_str()).map(String::from);
    }
    if found.is_some() || chest {
        return found;
    }
    // Unwritten: the default, back in `[right, up, forward]`.
    let p = resolve(spec, pose).ok()?;
    let v = match field {
        "right_elbow" => p.right_elbow,
        "left_elbow" => p.left_elbow,
        "blade" => p.blade,
        "right_hand" => p.right_hand,
        "left_hand" => p.left_hand,
        _ => return None,
    };
    Some(Vec3::new(v.x, v.y, -v.z))
}

fn value(v: Vec3) -> toml::Value {
    let r = |x: f32| (x as f64 * 100.0).round() / 100.0;
    toml::Value::Array(vec![r(v.x).into(), r(v.y).into(), r(v.z).into()])
}

fn show(v: &toml::Value) -> String {
    v.to_string().replace(".0,", ",").replace(".0]", "]")
}

struct Change {
    pose: String,
    field: &'static str,
    from: Vec3,
    to: Vec3,
    /// How big the change is: degrees, or centimetres.
    size: f32,
}

/// For each warning the profile judges and a pose change might cure, the smallest change found
/// that clears it, as a hint beside it. `table` is the motion as its file writes it, `issues` the
/// report as judged, and `judge` builds a changed copy and counts its warnings: exactly as a build
/// would (with its `after`, `then` and settled arc) when asked to, otherwise quickly, in one pass
/// at the arc the motion as written settled on. `limit` caps how many warnings are worked on,
/// and the tries stop after 3 s.
pub fn repair(table: &toml::Table, issues: &[Issue], limit: usize, judge: impl Fn(toml::Table, bool) -> Option<Judged>) -> Vec<Issue> {
    // Every try is a build: about 0.05 s on an ordinary motion, four times that with `[feel] arc`.
    // The loop of writing and compiling should stay quick, so the tries stop after 3 s.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let Ok(spec) = table.clone().try_into::<MotionSpec>() else { return Vec::new() };
    if spec.keys.len() < 3 {
        return Vec::new();
    }
    let Some(now) = judge(table.clone(), true) else { return Vec::new() };
    let ends = [spec.keys[0].pose.clone(), spec.keys[spec.keys.len() - 1].pose.clone()];
    let mut out = Vec::new();
    let mut done: Vec<&str> = Vec::new();
    for issue in issues.iter().filter(|i| i.level != "hint") {
        if out.len() >= limit {
            break;
        }
        let Some((elbow, blade, hand)) = remedies(issue.code) else { continue };
        if done.contains(&issue.code) {
            continue;
        }
        done.push(issue.code);
        let m = issue.message.as_str();
        let sides: &[&str] = match (m.contains("left"), m.contains("right")) {
            (true, false) => &["left"],
            (false, true) => &["right"],
            _ => &["right", "left"],
        };
        // The two key poses either side of the moment, nearest first; never the first or last,
        // where the game hands over.
        let at = issue.t;
        let mut near: Vec<(f32, String)> = spec
            .keys
            .iter()
            .filter(|k| !ends.contains(&k.pose))
            .map(|k| ((k.t - at).abs(), k.pose.clone()))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.dedup_by(|a, b| a.1 == b.1);
        let mut tries: Vec<Change> = Vec::new();
        for (_, pose) in near.iter().take(2) {
            for side in sides {
                let mut turned = |field: &'static str, steps: &[(f32, f32)]| {
                    if let Some(v) = written(table, &spec, pose, field) {
                        for &(yaw, pitch) in steps {
                            let q = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
                            let to = (q * v.normalize_or_zero()) * v.length();
                            tries.push(Change { pose: pose.clone(), field, from: v, to, size: yaw.abs() + pitch.abs() });
                        }
                    }
                };
                if elbow {
                    let f = if *side == "left" { "left_elbow" } else { "right_elbow" };
                    turned(f, &[(20.0, 0.0), (-20.0, 0.0), (0.0, 20.0), (0.0, -20.0), (40.0, 0.0), (-40.0, 0.0), (0.0, 40.0), (0.0, -40.0), (60.0, 0.0), (-60.0, 0.0)]);
                }
                if blade && *side == "right" {
                    turned("blade", &[(15.0, 0.0), (-15.0, 0.0), (0.0, 15.0), (0.0, -15.0), (30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0), (45.0, 0.0), (-45.0, 0.0), (60.0, 0.0), (-60.0, 0.0)]);
                }
                if hand {
                    let f = if *side == "left" { "left_hand" } else { "right_hand" };
                    if let Some(v) = written(table, &spec, pose, f) {
                        let out_side = if *side == "left" { -1.0 } else { 1.0 };
                        for d in [Vec3::X * out_side * 0.06, Vec3::Z * 0.06, Vec3::X * out_side * 0.12, Vec3::Z * 0.12, Vec3::new(out_side * 0.1, 0.0, 0.1)] {
                            tries.push(Change { pose: pose.clone(), field: f, from: v, to: v + d, size: d.length() * 100.0 });
                        }
                    }
                }
            }
        }
        tries.sort_by(|a, b| a.size.total_cmp(&b.size));
        // The first change that clears the warning and brings nothing new, and a few beyond it
        // in case one of them also clears others: the one that leaves the fewest wins.
        let total = |m: &Judged| m.values().sum::<usize>();
        let mut fixed: Option<(Change, usize)> = None;
        let mut beyond = 0;
        for c in tries {
            if std::time::Instant::now() > deadline || fixed.is_some() && beyond >= 6 {
                break;
            }
            if fixed.is_some() {
                beyond += 1;
            }
            let mut copy = table.clone();
            let Some(entry) = copy.get_mut("poses").and_then(|p| p.as_table_mut()).and_then(|p| p.get_mut(&c.pose)).and_then(|p| p.as_table_mut()) else {
                continue;
            };
            entry.insert(c.field.to_string(), value(c.to));
            let works = |then: &Judged| {
                let cleared = then.get(issue.code).copied().unwrap_or(0) < now.get(issue.code).copied().unwrap_or(0);
                let new = then.iter().any(|(code, n)| *n > now.get(code).copied().unwrap_or(0));
                cleared && !new && fixed.as_ref().is_none_or(|f| total(then) < f.1)
            };
            // A quick build first; one that passes is built again exactly as a build would be.
            let Some(quick) = judge(copy.clone(), false) else { continue };
            if !works(&quick) {
                continue;
            }
            let Some(then) = judge(copy, true) else { continue };
            if works(&then) {
                fixed = Some((c, total(&then)));
            }
        }
        if let Some((c, left)) = fixed {
            out.push(Issue {
                level: "hint",
                code: "try",
                t: issue.t,
                message: format!(
                    "clears `{}` (tried on a copy: {} warnings left of {}, nothing new): write `{} = {}` in `[poses.{}]` (now {})",
                    issue.code,
                    left,
                    total(&now),
                    c.field,
                    show(&value(c.to)),
                    c.pose,
                    show(&value(c.from)),
                ),
            });
        }
    }
    out
}
