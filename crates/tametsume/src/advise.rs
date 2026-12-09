//! Concrete numbers for the author: when a blow is not thrown by the whole body, try changes
//! to the trunk on a copy of the motion and say which values work.
//!
//! The hit pose is the picture the game freezes on, so it is never touched. What is tried is
//! how far the pose before the hit (the wind-up or hold) is turned and shifted away from it,
//! and how far the follow-through carries the trunk on past it.

use crate::check::{Chain, Issue, chain, chain_issues, check};
use crate::compile::{Clip, compile};
use crate::pose::{Pose, resolve};
use crate::skeleton::Skeleton;
use crate::spec::MotionSpec;
use glam::Vec3;

/// The band of the trunk's share of the hand's speed the advice aims for. No published figure for a
/// sword cut exists; the three CC0 mocap cuts give 0.37 to 0.67, and an overhead cut reads well
/// near either end.
pub const SHARE: [f32; 2] = [0.25, 0.45];

/// Outside this the advice is given. Wider than `SHARE`: the captured strikes are punches and
/// pushes, and an overhead cut whose trunk arches back into the wind-up reads stronger at
/// about 0.6 than with the trunk turned down to fit the band.
pub const ADVISE: [f32; 2] = [0.2, 0.65];

/// One version of the motion and how it came out.
struct Tried {
    trunk: f32,
    hand: f32,
    follow: f32,
    table: toml::Table,
    chain: Chain,
    /// Warnings it has that the motion as written does not.
    warnings: usize,
}

fn authored(v: Vec3) -> toml::Value {
    // Model space back to `[right, up, forward]`, rounded as a person would write it.
    let r = |x: f32| (x as f64 * 1000.0).round() / 1000.0;
    toml::Value::Array(vec![r(v.x).into(), r(v.y).into(), r(-v.z).into()])
}

fn degrees(v: Vec3) -> toml::Value {
    let r = |x: f32| (x.round()) as f64;
    toml::Value::Array(vec![r(v.x).into(), r(v.y).into(), r(v.z).into()])
}

fn show(v: &toml::Value) -> String {
    v.to_string().replace(".0,", ",").replace(".0]", "]")
}

/// The trunk of `pose`, moved `k` times as far from `hit` as it is now.
fn scaled(pose: &Pose, hit: &Pose, k: f32) -> [(&'static str, toml::Value); 3] {
    let far = |a: Vec3, b: Vec3| b + (a - b) * k;
    [
        ("hips_turn", degrees(far(pose.hips_turn, hit.hips_turn))),
        ("chest_turn", degrees(far(pose.chest_turn, hit.chest_turn))),
        ("hips", authored(far(pose.hips, hit.hips))),
    ]
}

fn set(table: &mut toml::Table, pose: &str, values: &[(&'static str, toml::Value)]) -> Option<()> {
    let poses = table.get_mut("poses")?.as_table_mut()?;
    let entry = poses.get_mut(pose)?.as_table_mut()?;
    for (field, value) in values {
        entry.insert(field.to_string(), value.clone());
    }
    Some(())
}

/// The kinds of warning in a report, each with how often it is given.
fn warnings(issues: &[Issue]) -> std::collections::BTreeMap<&'static str, usize> {
    let mut found = std::collections::BTreeMap::new();
    for i in issues.iter().filter(|i| i.level != "hint") {
        *found.entry(i.code).or_insert(0) += 1;
    }
    found
}

/// How many warnings `now` gives beyond `before`, kind by kind.
fn added(before: &std::collections::BTreeMap<&'static str, usize>, now: &std::collections::BTreeMap<&'static str, usize>) -> usize {
    now.iter().map(|(code, n)| n.saturating_sub(before.get(code).copied().unwrap_or(0))).sum()
}

/// Advice for each hit whose trunk does too little or too much, or turns in the wrong order.
pub fn advise(table: &toml::Table, skeleton: &Skeleton, previous: Option<&Clip>, base: &Clip) -> Vec<Issue> {
    let Ok(spec) = table.clone().try_into::<MotionSpec>() else { return Vec::new() };
    if !spec.windup || spec.looping {
        return Vec::new();
    }
    let chained = chain(base);
    let base_warnings = warnings(&check(base, previous).issues);
    let hits: Vec<usize> = (1..spec.keys.len()).filter(|&i| spec.keys[i].hit).collect();
    let mut out = Vec::new();
    for (n, (&h, now)) in hits.iter().zip(&chained).enumerate() {
        let reversed = chain_issues(now).iter().any(|i| i.1 == "chain_reversed");
        let within = (ADVISE[0]..=ADVISE[1]).contains(&now.trunk_share);
        if within && !reversed {
            continue;
        }
        let (wind, hit) = (&spec.keys[h - 1].pose, &spec.keys[h].pose);
        // The first and last keys are where the game hands over: they cannot be moved.
        let ends = [&spec.keys[0].pose, &spec.keys[spec.keys.len() - 1].pose];
        if wind == hit || ends.contains(&wind) {
            continue;
        }
        let follow_pose = spec.keys.get(h + 1).map(|k| k.pose.clone()).filter(|p| p != hit && p != wind && !ends.contains(&p));
        let (Ok(a), Ok(b)) = (resolve(&spec, wind), resolve(&spec, hit)) else { continue };
        let after = follow_pose.as_ref().and_then(|p| resolve(&spec, p).ok());
        let follows: &[f32] = if reversed && after.is_some() { &[1.0, 0.6] } else { &[1.0] };
        // The trunk can turn less or more, and the hands can wind up further: a trunk that
        // carries too much of the blow usually has an arm that swings too little against it.
        // `g` times as far from the hit, and `back` metres further behind (model +Z is back).
        let swing = |g: f32, back: f32| [("right_hand", authored(b.right_hand + (a.right_hand - b.right_hand) * g + Vec3::Z * back))];
        let mut tried: Vec<Tried> = Vec::new();
        for &k in &[0.6, 1.0, 1.3] {
            for &(g, back) in &[(1.0, 0.0), (1.25, 0.0), (1.5, 0.0), (1.0, 0.15), (1.5, 0.15)] {
                for &m in follows {
                    if (k, g, back, m) == (1.0, 1.0, 0.0, 1.0) {
                        continue;
                    }
                    let mut copy = table.clone();
                    if set(&mut copy, wind, &scaled(&a, &b, k)).is_none() {
                        continue;
                    }
                    if (g, back) != (1.0, 0.0) {
                        set(&mut copy, wind, &swing(g, back));
                    }
                    if let (Some(p), Some(c)) = (&follow_pose, &after) {
                        if m != 1.0 {
                            set(&mut copy, p, &scaled(c, &b, m));
                        }
                    }
                    let Ok(spec) = copy.clone().try_into::<MotionSpec>() else { continue };
                    let Ok(clip) = compile(&spec, skeleton, previous) else { continue };
                    let Some(c) = chain(&clip).into_iter().nth(n) else { continue };
                    let warnings = added(&base_warnings, &warnings(&check(&clip, previous).issues));
                    tried.push(Tried { trunk: k, hand: g + back, follow: m, table: copy, chain: c, warnings });
                }
            }
        }
        // In the band, in order (hips, then chest, then the weapon), and no more broken than
        // now. Of those, the one that keeps the most trunk turn, then the smallest change.
        let middle = (SHARE[0] + SHARE[1]) / 2.0;
        let frame = 17;
        let good = |t: &Tried| {
            let p = t.chain.peak_ms;
            (SHARE[0]..=SHARE[1]).contains(&t.chain.trunk_share)
                && p[0] <= p[1] + frame
                && p[1] <= p[4] + frame
                && p[0] < p[4]
                && t.warnings == 0
                // Turning the trunk less fits the band but takes the power out of the picture
                // (seen on an overhead finisher); only a trunk turning the wrong way may shrink.
                && (t.trunk >= 1.0 || reversed)
        };
        let rank = |t: &Tried| (-(t.trunk.min(1.0)), (t.hand - 1.0).abs() + (t.trunk - 1.0).abs() + (t.chain.trunk_share - middle).abs());
        if std::env::var_os("TAMETSUME_ADVISE").is_some() {
            for t in &tried {
                eprintln!("trunk {} hand {} follow {}: share {:.2} peaks {:?} new warnings {}",
                    t.trunk, t.hand, t.follow, t.chain.trunk_share, t.chain.peak_ms, t.warnings);
            }
        }
        let best = tried
            .iter()
            .filter(|t| good(t))
            .min_by(|x, y| rank(x).partial_cmp(&rank(y)).unwrap_or(std::cmp::Ordering::Equal));
        // Each changed field, from what the pose resolves to now to the value tried.
        let fields = |t: &Tried, pose: &str, was: &Pose| -> Vec<String> {
            let new = t.table["poses"][pose].as_table();
            let mut now = scaled(was, was, 1.0).to_vec();
            now.push(("right_hand", authored(was.right_hand)));
            now.iter()
                .filter_map(|(f, from)| {
                    let to = new?.get(*f)?;
                    (show(to) != show(from)).then(|| format!("{f} {} -> {}", show(from), show(to)))
                })
                .collect()
        };
        if tried.is_empty() {
            continue;
        }
        let message = match best {
            Some(t) => {
                let mut changes = vec![format!("`{wind}`: {}", fields(t, wind, &a).join(", "))];
                if t.follow != 1.0 {
                    if let (Some(p), Some(c)) = (&follow_pose, &after) {
                        changes.push(format!("`{p}`: {}", fields(t, p, c).join(", ")));
                    }
                }
                format!(
                    "the trunk carries {:.0}% of the hand's speed into this hit{} (aimed for: {:.0} to {:.0}%; the sword mocap gives 37 to 67). Tried on a copy, keeping `{hit}` as written: {} gives {:.0}%, hips peaking {} ms and chest {} ms from the hand's fastest moment, {}% of the weight on the front foot (now {}%)",
                    now.trunk_share * 100.0,
                    if reversed { ", and the trunk peaks after the weapon" } else { "" },
                    SHARE[0] * 100.0,
                    SHARE[1] * 100.0,
                    changes.join("; "),
                    t.chain.trunk_share * 100.0,
                    t.chain.peak_ms[0],
                    t.chain.peak_ms[1],
                    t.chain.front_weight_pct[1],
                    now.front_weight_pct[1],
                )
            }
            None => {
                let range = tried.iter().map(|t| t.chain.trunk_share).fold((f32::MAX, f32::MIN), |r, s| (r.0.min(s), r.1.max(s)));
                // The nearest miss that breaks nothing new, and what is still wrong with it.
                let near = tried
                    .iter()
                    .filter(|t| t.warnings == 0 && t.trunk >= 1.0 && !fields(t, wind, &a).is_empty())
                    .min_by(|x, y| (x.chain.trunk_share - middle).abs().total_cmp(&(y.chain.trunk_share - middle).abs()));
                let near = near.map_or(String::new(), |t| {
                    let p = t.chain.peak_ms;
                    format!(
                        " The nearest that keeps the trunk turn: `{wind}`: {} gives {:.0}% (hips peaking {} ms, chest {} ms and weapon {} ms from the hand's fastest moment).",
                        fields(t, wind, &a).join(", "), t.chain.trunk_share * 100.0, p[0], p[1], p[4])
                });
                format!(
                    "the trunk carries {:.0}% of the hand's speed into this hit (aimed for: {:.0} to {:.0}%; the sword mocap gives 37 to 67). Turning `{wind}` 0.6 to 1.3 times as far from `{hit}`, winding the hand up to 1.5 times as far and 15 cm further back, gives {:.0} to {:.0}%, but none lands in the band with the hips leading and nothing else broken.{near} {}",
                    now.trunk_share * 100.0,
                    SHARE[0] * 100.0,
                    SHARE[1] * 100.0,
                    range.0 * 100.0,
                    range.1 * 100.0,
                    if now.trunk_share > SHARE[1] {
                        format!("The arm swings too little against the chest: give `{wind}` a hand path that travels further relative to the chest (the hand lower and further behind the hip, or further behind the head for an overhead cut), and let the follow-through's `chest_turn` carry on past `{hit}` by less, rather than turning the wind-up's trunk less")
                    } else {
                        format!("Step in with the front foot and drop `hips` between `{wind}` and `{hit}`")
                    }
                )
            }
        };
        out.push(Issue { level: "hint", code: "whole_body", t: (now.t * 1000.0).round() / 1000.0, message });
    }
    out
}
