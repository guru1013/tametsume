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
        "missed_target" | "small_hit" => (false, false, false),
        _ => return None,
    })
}

/// A tested fix as data: which table of the file (`poses.<name>` or `weapon`), what to write
/// there, and the warning it clears. `--fix` writes it into the file.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Edit {
    pub section: String,
    pub set: Vec<(String, toml::Value)>,
    pub clears: &'static str,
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
        "hips" => p.hips,
        "left_foot" => p.feet[0],
        "right_foot" => p.feet[1],
        "left_knee" => p.knees[0],
        "right_knee" => p.knees[1],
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
    /// A second field changed with it (a step in moves the hips and the front foot), written
    /// as the file writes it: its name, what it is now and what to write.
    also: Vec<(String, toml::Value, toml::Value)>,
    /// How big the change is: degrees, or centimetres.
    size: f32,
}

/// Changes tried for each warning before the deadline may stop the tries.
const MIN_TRIES: usize = 4;
/// For a blow that falls short, every step `step_in` offers: the one hint that lands it.
const MIN_STEPS: usize = 10;

/// For each warning the profile judges and a pose change might cure, the smallest change found
/// that clears it, as a hint beside it. `table` is the motion as its file writes it, `issues` the
/// report as judged, and `judge` builds a changed copy and counts its warnings: exactly as a build
/// would (with its `after`, `then` and settled arc) when asked to, otherwise quickly, in one pass
/// at the arc the motion as written settled on. `limit` caps how many warnings are worked on,
/// and past the smallest few the tries stop after 3 s.
pub fn repair(table: &toml::Table, issues: &[Issue], limit: usize, judge: impl Fn(toml::Table, bool) -> Option<Judged>) -> Vec<(Issue, Edit)> {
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
    // `small_hit` is a hint, but one a tested pose answers better than words.
    for issue in issues.iter().filter(|i| i.level != "hint" || i.code == "small_hit") {
        if out.len() >= limit {
            break;
        }
        if let Some((hint, lean)) = slant(table, &spec, issue, &now, &judge) {
            done.push(issue.code);
            out.push((hint, Edit { section: "weapon".into(), set: vec![("lean".into(), lean.into())], clears: issue.code }));
            continue;
        }
        let stepping = issue.code == "missed_target" || issue.code == "small_hit";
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
        // A leg that flipped is cured at the leg: its knee hint, its foot, the hips. An elbow
        // hint does nothing for a knee.
        let leg = issue.code == "limb_pop" && (m.contains("knee jumps") || m.contains("hip jumps"));
        let elbow = elbow && !leg;
        let mut tries: Vec<Change> = Vec::new();
        for (_, pose) in near.iter().take(2) {
            for side in sides.iter().filter(|_| leg) {
                let knee: &'static str = if *side == "left" { "left_knee" } else { "right_knee" };
                let out_side = if *side == "left" { -1.0 } else { 1.0 };
                match written(table, &spec, pose, knee).filter(|v| v.length() > 1e-3) {
                    // Aimed already: turned round as an elbow hint is.
                    Some(v) => {
                        for (yaw, pitch) in [(20.0f32, 0.0f32), (-20.0, 0.0), (0.0, 20.0), (0.0, -20.0), (40.0, 0.0), (-40.0, 0.0)] {
                            let q = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
                            tries.push(Change { pose: pose.clone(), field: knee, from: v, to: q * v, also: Vec::new(), size: yaw.abs() + pitch.abs() });
                        }
                    }
                    // Written by name: kept, as for the other hints.
                    None if table.get("poses").and_then(|p| p.get(pose.as_str())).and_then(|p| p.get(knee)).is_some_and(|v| !v.is_array()) => {}
                    // Left to the solver: aimed forward, out or down, each a firm choice.
                    None => {
                        for (k, d) in [Vec3::new(0.0, 0.0, 1.0), Vec3::new(out_side * 0.4, 0.0, 1.0), Vec3::new(0.0, -0.5, 1.0), Vec3::new(-out_side * 0.3, -0.3, 1.0)].into_iter().enumerate() {
                            tries.push(Change { pose: pose.clone(), field: knee, from: Vec3::ZERO, to: d.normalize(), also: Vec::new(), size: 15.0 + k as f32 * 10.0 });
                        }
                    }
                }
                let foot: &'static str = if *side == "left" { "left_foot" } else { "right_foot" };
                for (field, d) in [(foot, Vec3::Z * 0.03), (foot, Vec3::Z * -0.03), (foot, Vec3::X * out_side * 0.03), ("hips", Vec3::Y * -0.03), (foot, Vec3::Z * 0.06), ("hips", Vec3::Y * -0.06)] {
                    if let Some(v) = written(table, &spec, pose, field) {
                        tries.push(Change { pose: pose.clone(), field, from: v, to: v + d, also: Vec::new(), size: d.length() * 100.0 });
                    }
                }
            }
            for side in sides {
                let mut turned = |field: &'static str, steps: &[(f32, f32)]| {
                    if let Some(v) = written(table, &spec, pose, field) {
                        for &(yaw, pitch) in steps {
                            let q = Quat::from_rotation_y(yaw.to_radians()) * Quat::from_rotation_x(pitch.to_radians());
                            let to = (q * v.normalize_or_zero()) * v.length();
                            tries.push(Change { pose: pose.clone(), field, from: v, to, also: Vec::new(), size: yaw.abs() + pitch.abs() });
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
                            tries.push(Change { pose: pose.clone(), field: f, from: v, to: v + d, also: Vec::new(), size: d.length() * 100.0 });
                        }
                    }
                }
            }
        }
        if stepping
            && let Some((_, pose)) = near.first()
            && let Some(way) = to_go(&issue.message)
        {
            tries.extend(step_in(table, &spec, pose, way));
        }
        if issue.code == "small_hit"
            && let Some(pose) = spec.keys.iter().filter(|k| k.hit).min_by(|a, b| (a.t - at).abs().total_cmp(&(b.t - at).abs())).map(|k| k.pose.clone())
        {
            tries.extend(sink_in(table, &spec, &pose));
        }
        tries.sort_by(|a, b| a.size.total_cmp(&b.size));
        // The first change that clears the warning and brings nothing new, and a few beyond it
        // in case one of them also clears others: the one that leaves the fewest wins.
        let total = |m: &Judged| m.values().sum::<usize>();
        let mut fixed: Option<(Change, usize)> = None;
        let mut beyond = 0;
        // The smallest few are always tried, however long the builds take, so that a busy
        // machine gives the same hints as an idle one; the deadline only cuts the rest.
        for (tried, c) in tries.into_iter().enumerate() {
            if tried >= if stepping { MIN_STEPS } else { MIN_TRIES } && std::time::Instant::now() > deadline || fixed.is_some() && beyond >= 6 {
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
            for (field, _, to) in &c.also {
                entry.insert(field.clone(), to.clone());
            }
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
            let mut set = vec![(c.field.to_string(), value(c.to))];
            for (field, _, to) in &c.also {
                set.push((field.clone(), to.clone()));
            }
            let edit = Edit { section: format!("poses.{}", c.pose), set, clears: issue.code };
            out.push((Issue {
                level: "hint",
                code: "try",
                t: issue.t,
                message: format!(
                    "clears `{}` (tried on a copy: {} warnings left of {}, nothing new): write `{} = {}`{} in `[poses.{}]` (now {}{})",
                    issue.code,
                    left,
                    total(&now),
                    c.field,
                    show(&value(c.to)),
                    c.also.iter().map(|(f, _, to)| format!(" and `{f} = {}`", show(to))).collect::<String>(),
                    c.pose,
                    show(&value(c.from)),
                    c.also.iter().map(|(_, from, _)| format!(", {}", show(from))).collect::<String>(),
                ),
            }, edit));
        }
    }
    out
}

/// A hafted weapon (a hammer, a staff) held square across the fist cannot follow the body's
/// middle in both hands: the wrists run out, and the solver tips the haft aside. A real haft
/// lies diagonally across the palm, so `[weapon] lean` is tried on a copy first: two builds at
/// most, always tried, as the smallest pose changes are.
fn slant(
    table: &toml::Table,
    spec: &MotionSpec,
    issue: &Issue,
    now: &Judged,
    judge: &impl Fn(toml::Table, bool) -> Option<Judged>,
) -> Option<(Issue, i64)> {
    use crate::spec::Kind;
    if !["blade_adjusted", "left_hand_adjusted", "hand_off_haft"].contains(&issue.code)
        || !matches!(spec.weapon.kind, Kind::Hammer | Kind::Staff)
        || spec.weapon.lean >= 20.0
    {
        return None;
    }
    let total = |m: &Judged| m.values().sum::<usize>();
    for lean in [30i64, 40] {
        let mut copy = table.clone();
        let weapon = copy.entry("weapon").or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut()?;
        weapon.insert("lean".into(), lean.into());
        let then = judge(copy, true)?;
        let cleared = then.get(issue.code).copied().unwrap_or(0) < now.get(issue.code).copied().unwrap_or(0);
        let new = then.iter().any(|(code, n)| *n > now.get(code).copied().unwrap_or(0));
        if cleared && !new {
            return Some((Issue {
                level: "hint",
                code: "try",
                t: issue.t,
                message: format!(
                    "clears `{}` (tried on a copy: {} warnings left of {}, nothing new): write `lean = {lean}` in `[weapon]` (now {}). A haft held in both hands lies diagonally across the palm; mount the weapon in the game with the same lean",
                    issue.code,
                    total(&then),
                    total(now),
                    spec.weapon.lean,
                ),
            }, lean));
        }
    }
    None
}

/// For a hit that reads small, the hips sunk lower and carried a little into the blow, the
/// front foot stepping on with them where the pose writes it: the hand stays where it lands.
/// The deepest that brings nothing new comes first: the least that clears the number still
/// reads small on the character.
fn sink_in(table: &toml::Table, spec: &MotionSpec, pose: &str) -> Vec<Change> {
    let Some(hips) = written(table, spec, pose, "hips") else { return Vec::new() };
    let own = table.get("poses").and_then(|p| p.get(pose)).and_then(|p| p.as_table());
    // Feet written by `step` or `stance` are left to them: the hips go alone.
    let derived = own.is_some_and(|p| p.contains_key("step") || p.contains_key("stance"));
    let front = match [written(table, spec, pose, "left_foot"), written(table, spec, pose, "right_foot")] {
        [Some(l), Some(r)] if !derived => Some(if l.z >= r.z { ("left_foot", l) } else { ("right_foot", r) }),
        _ => None,
    };
    // The weapon hand goes down with the hips, not forward with them: carried forward too, the
    // arm runs out of reach as the shoulders drop.
    let hand = written(table, spec, pose, "right_hand");
    let mut out = Vec::new();
    for s in [0.04f32, 0.06, 0.08, 0.1, 0.12] {
        let to = hips + Vec3::new(0.0, -s, s * 0.5);
        let lowered = hand.map(|h| ("right_hand".to_string(), value(h), value(h - Vec3::Y * s)));
        let foot = front.map(|(f, v)| (f.to_string(), value(v), value(v + Vec3::Z * s)));
        for (k, also) in [[foot.clone(), lowered.clone()].into_iter().flatten().collect::<Vec<_>>(), lowered.into_iter().collect(), foot.into_iter().collect(), Vec::new()].into_iter().enumerate() {
            out.push(Change { pose: pose.to_string(), field: "hips", from: hips, to, also, size: (0.13 - s) * 100.0 + k as f32 * 0.2 });
        }
    }
    out
}

/// The way still to go across the floor, `[right, forward]`, read from a `missed_target` message.
fn to_go(message: &str) -> Option<glam::Vec2> {
    let rest = &message[message.find("still [")? + 7..];
    let n: Vec<f32> = rest[..rest.find(']')?].split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let v = glam::Vec2::new(*n.first()?, *n.get(2)?);
    (v.length() > 0.01).then(|| v.normalize())
}

/// Stepping in toward a spot the blow fell short of: the hips carried `way` across the floor,
/// and the front foot with them, as far as 0.5 m.
fn step_in(table: &toml::Table, spec: &MotionSpec, pose: &str, way: glam::Vec2) -> Vec<Change> {
    let Some(hips) = written(table, spec, pose, "hips") else { return Vec::new() };
    let own = table.get("poses").and_then(|p| p.get(pose)).and_then(|p| p.as_table());
    // The front foot: the one further forward. Written by `step` in this pose, that step goes
    // further; written by `stance` here, a foot written beside it would be overridden, so the
    // hips go alone.
    let feet = [written(table, spec, pose, "left_foot"), written(table, spec, pose, "right_foot")];
    // A kick steps in on the standing foot; any other blow on the front foot.
    use crate::spec::Strike;
    let strike = spec.keys.iter().find(|k| k.hit && k.pose == pose).map(|k| k.strike);
    let front = match (feet, strike) {
        ([Some(l), _], Some(Strike::RightFoot)) => Some(("left_foot", l)),
        ([_, Some(r)], Some(Strike::LeftFoot)) => Some(("right_foot", r)),
        ([Some(l), Some(r)], _) => Some(if l.z >= r.z { ("left_foot", l) } else { ("right_foot", r) }),
        _ => None,
    };
    let step = own.and_then(|p| p.get("step")).and_then(|s| s.as_table());
    let stance = own.is_some_and(|p| p.contains_key("stance"));
    let mut out = Vec::new();
    for s in [0.1, 0.2, 0.3, 0.4, 0.5] {
        let d = Vec3::new(way.x * s, 0.0, way.y * s);
        let also = if let Some(st) = step {
            let num = |k: &str| st.get(k).and_then(|v| v.as_float().or_else(|| v.as_integer().map(|n| n as f64))).unwrap_or(0.0);
            let foot = st.get("foot").and_then(|f| f.as_str()).unwrap_or("left");
            let out_side = if foot == "left" { -1.0 } else { 1.0 };
            let mut to = st.clone();
            let r = |x: f64| (x * 100.0).round() / 100.0;
            to.insert("forward".into(), r(num("forward") + d.z as f64).into());
            let side = r(num("side") + (d.x * out_side) as f64);
            if side.abs() > 0.005 || st.contains_key("side") {
                to.insert("side".into(), side.into());
            }
            Some(("step".to_string(), toml::Value::Table(st.clone()), toml::Value::Table(to)))
        } else if stance {
            None
        } else {
            front.map(|(f, v)| (f.to_string(), value(v), value(v + d)))
        };
        let size = s * 100.0;
        if let Some(also) = also {
            out.push(Change { pose: pose.to_string(), field: "hips", from: hips, to: hips + d, also: vec![also], size });
        }
        out.push(Change { pose: pose.to_string(), field: "hips", from: hips, to: hips + d, also: Vec::new(), size: size + 1.0 });
    }
    out
}

/// Writes `edit` into the motion file's text and keeps everything else as written: each field's
/// line in its table replaced, or added under the table's header. `None` when the table is not
/// written under a header of its own (`[poses.impact]`, `[weapon]`), which the text cannot be
/// changed in without rewriting the file.
pub fn apply(text: &str, edit: &Edit) -> Option<String> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = |l: &str| l.split('#').next().unwrap_or("").trim().to_string();
    let head = lines.iter().position(|l| header(l) == format!("[{}]", edit.section))?;
    for (field, value) in &edit.set {
        let end = (head + 1..lines.len()).find(|&i| lines[i].trim_start().starts_with('[')).unwrap_or(lines.len());
        let written = format!("{field} = {value}");
        let at = (head + 1..end).find(|&i| {
            let l = lines[i].trim_start();
            l.strip_prefix(field.as_str()).is_some_and(|rest| rest.trim_start().starts_with('='))
        });
        match at {
            Some(i) => {
                let indent: String = lines[i].chars().take_while(|c| c.is_whitespace()).collect();
                lines[i] = format!("{indent}{written}");
            }
            None => lines.insert(head + 1, written),
        }
    }
    let mut out = lines.join(newline);
    if text.ends_with('\n') {
        out.push_str(newline);
    }
    Some(out)
}

#[cfg(test)]
mod apply_tests {
    use super::*;

    #[test]
    fn a_fix_is_written_into_the_file_keeping_the_rest() {
        let text = "name = \"cut\"\n# the hit\n[poses.impact]\nright_hand = [0.2, 1.0, 0.5]   # far out\nblade = [0.0, 0.5, 0.8]\n\n[poses.follow]\nblade = [1, 0, 0]\n";
        let edit = Edit { section: "poses.impact".into(), set: vec![("blade".into(), toml::Value::Array(vec![(-0.2).into(), 0.7.into(), 0.69.into()])), ("right_elbow".into(), "out_down".into())], clears: "blade_adjusted" };
        let out = apply(text, &edit).unwrap();
        assert!(out.contains("blade = [-0.2, 0.7, 0.69]\n\n[poses.follow]\nblade = [1, 0, 0]"), "{out}");
        assert!(out.contains("[poses.impact]\nright_elbow = \"out_down\"\nright_hand = [0.2, 1.0, 0.5]   # far out"), "{out}");
        assert!(out.starts_with("name = \"cut\"\n# the hit\n"));
        let inline = "name = \"cut\"\n[poses]\nimpact = { blade = [0, 1, 0] }\n";
        assert!(apply(inline, &edit).is_none());
    }
}

