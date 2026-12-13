//! Hair strands as the game drew them, after its springs: each strand a chain of points per
//! tick, with the frame of the bone it hangs from (the head). Whether every vertex weight sums
//! to one and every joint is sound says nothing of a tip that flips over like a fan when the
//! body starts running; this follows each strand in its head's frame, against its own shape
//! at rest, so a tip that was bent from the start is not taken for one that folds.

use crate::check::Issue;
use crate::compile::FPS;
use glam::{Mat3, Vec3};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A joint bent this far (degrees between one segment and the next), and this much past its
/// bend at rest, is folded over.
pub const FOLD_DEG: f32 = 120.0;
pub const FOLD_PAST_REST_DEG: f32 = 60.0;
/// A segment longer than at rest by this share and this many mm, for `STRETCH_TICKS` ticks.
pub const STRETCH_SHARE: f32 = 0.2;
pub const STRETCH_MM: f32 = 5.0;
pub const STRETCH_TICKS: usize = 2;
/// Two neighbouring strands on the other side of each other from at rest, for this many ticks.
pub const SWAP_TICKS: usize = 2;

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Strand {
    /// `left`, `right`, `back`, ... as the game names it.
    #[serde(default)]
    pub side: String,
    /// Bones the game named for this strand and could not find: the strand is shorter, or
    /// absent, by these.
    #[serde(default)]
    pub missing: Vec<String>,
    /// Per tick: the frame it hangs from `[ox, oy, oz, xx, xy, xz, yx, yy, yz, zx, zy, zz]`
    /// (origin and axes in the world), then each point of the chain `x, y, z`, root first.
    #[serde(default)]
    pub rows: Vec<Vec<f32>>,
}

struct Shape {
    /// Points in the frame it hangs from, per tick.
    local: Vec<Vec<Vec3>>,
    /// Points in the world, per tick.
    world: Vec<Vec<Vec3>>,
    frames: Vec<(Vec3, Mat3)>,
}

fn shape(s: &Strand) -> Option<Shape> {
    let n = s.rows.first()?.len().checked_sub(12)? / 3;
    if n < 2 {
        return None;
    }
    let mut out = Shape { local: Vec::new(), world: Vec::new(), frames: Vec::new() };
    for r in &s.rows {
        if r.len() != 12 + 3 * n {
            return None;
        }
        let o = Vec3::new(r[0], r[1], r[2]);
        let b = Mat3::from_cols(Vec3::new(r[3], r[4], r[5]).normalize_or_zero(), Vec3::new(r[6], r[7], r[8]).normalize_or_zero(), Vec3::new(r[9], r[10], r[11]).normalize_or_zero());
        let world: Vec<Vec3> = (0..n).map(|k| Vec3::new(r[12 + 3 * k], r[13 + 3 * k], r[14 + 3 * k])).collect();
        out.local.push(world.iter().map(|p| b.transpose() * (*p - o)).collect());
        out.world.push(world);
        out.frames.push((o, b));
    }
    Some(out)
}

fn bends(p: &[Vec3]) -> Vec<f32> {
    p.windows(3).map(|w| (w[1] - w[0]).normalize_or_zero().angle_between((w[2] - w[1]).normalize_or_zero()).to_degrees()).collect()
}

fn runs(ticks: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &t in ticks {
        match out.last_mut() {
            Some(r) if r.1 + 1 == t => r.1 = t,
            _ => out.push((t, t)),
        }
    }
    out
}

fn mm(v: f32) -> f32 {
    (v * 10000.0).round() / 10.0
}

/// Ticks worth drawing: around the worst fold, else around the largest jolt of a tip.
pub struct Worst {
    pub tick: usize,
    pub why: String,
}

/// `rest`: the tick the hair hangs as modelled (the first, unless the game says otherwise).
pub fn judge(strands: &BTreeMap<String, Strand>, rest: usize, issues: &mut Vec<Issue>) -> (Value, Option<Worst>) {
    let shapes: BTreeMap<&String, Shape> = strands.iter().filter_map(|(k, s)| shape(s).map(|sh| (k, sh))).collect();
    let mut out = serde_json::Map::new();
    let mut worst: Option<(f32, usize, String)> = None;
    let mut consider = |score: f32, tick: usize, why: String| {
        if worst.as_ref().is_none_or(|w| score > w.0) {
            worst = Some((score, tick, why));
        }
    };
    for (name, sh) in &shapes {
        let ticks = sh.local.len();
        let rest = rest.min(ticks - 1);
        let at_rest = &sh.local[rest];
        let tip = |t: usize| *sh.local[t].last().unwrap();
        let rest_bend = bends(at_rest);
        let rest_len: Vec<f32> = at_rest.windows(2).map(|w| w[0].distance(w[1])).collect();
        // From rest, one tick to the next, and the change of that (the jolt).
        let from_rest = (0..ticks).map(|t| (t, tip(t).distance(tip(rest)))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let moves = (1..ticks).map(|t| (t, tip(t).distance(tip(t - 1)))).max_by(|a, b| a.1.total_cmp(&b.1));
        let jolt = (1..ticks.saturating_sub(1)).map(|t| (t, (tip(t + 1) - 2.0 * tip(t) + tip(t - 1)).length())).max_by(|a, b| a.1.total_cmp(&b.1));
        // Folds: a joint bent over that was not at rest.
        let mut folded = Vec::new();
        let mut worst_fold = (0.0f32, 0usize, 0usize);
        for t in 0..ticks {
            for (j, (b, r)) in bends(&sh.local[t]).iter().zip(&rest_bend).enumerate() {
                if *b > FOLD_DEG && b - r > FOLD_PAST_REST_DEG {
                    if folded.last() != Some(&t) {
                        folded.push(t);
                    }
                    if *b > worst_fold.0 {
                        worst_fold = (*b, t, j + 1);
                    }
                }
            }
        }
        // A segment turned more than a right angle in one tick (in the head's frame).
        let flips: Vec<usize> = (1..ticks)
            .filter(|&t| {
                sh.local[t].windows(2).zip(sh.local[t - 1].windows(2)).any(|(a, b)| (a[1] - a[0]).normalize_or_zero().dot((b[1] - b[0]).normalize_or_zero()) < 0.0)
            })
            .collect();
        // Stretch.
        let mut stretched = Vec::new();
        let mut most = (0.0f32, 0usize, 0usize);
        for t in 0..ticks {
            let mut over = false;
            for (k, w) in sh.local[t].windows(2).enumerate() {
                let grow = w[0].distance(w[1]) - rest_len[k];
                if grow > most.0 {
                    most = (grow, t, k);
                }
                over |= grow > STRETCH_MM / 1000.0 && grow > STRETCH_SHARE * rest_len[k];
            }
            if over {
                stretched.push(t);
            }
        }
        if let Some(r) = runs(&folded).first() {
            issues.push(Issue {
                level: "warning",
                code: "strand_fold",
                t: r.0 as f32 / FPS as f32,
                message: format!(
                    "the strand `{name}` folds over at point {} ({:.0} degrees, {:.0} at rest) at tick {}, for {} ticks from tick {}: its tip turns back against its own root after the springs. Share the spring's weight across the strands beside it, lower the spring's pull on the tip, or keep its bend at rest",
                    worst_fold.2, worst_fold.0, rest_bend.get(worst_fold.2 - 1).copied().unwrap_or(0.0), worst_fold.1, folded.len(), r.0
                ),
            });
            consider(1000.0 + worst_fold.0, worst_fold.1, format!("`{name}` folds"));
        }
        if let Some(r) = runs(&stretched).iter().find(|r| r.1 - r.0 + 1 >= STRETCH_TICKS) {
            issues.push(Issue {
                level: "warning",
                code: "strand_stretch",
                t: r.0 as f32 / FPS as f32,
                message: format!(
                    "the strand `{name}` stretches: segment {} grows {:.1} mm ({:.0}% of {:.1} mm) at tick {}, longer than at rest by over {:.0}% from tick {} to {}. A spring or a skin weight pulls it apart; check the weights of that stretch",
                    most.2 + 1, most.0 * 1000.0, most.0 / rest_len[most.2].max(1e-6) * 100.0, rest_len[most.2] * 1000.0, most.1, STRETCH_SHARE * 100.0, r.0, r.1
                ),
            });
        }
        if let Some((t, j)) = jolt {
            consider(j * 1000.0, t, format!("`{name}` jolts"));
        }
        out.insert(name.to_string(), json!({
            "side": strands[*name].side,
            "points": at_rest.len(),
            "tip_from_rest_mm": [mm(from_rest.1), from_rest.0],
            "tip_tick_move_mm": moves.map(|(t, d)| json!([mm(d), t])),
            "tip_jolt_mm": jolt.map(|(t, d)| json!([mm(d), t])),
            "rest_bend_deg": rest_bend.iter().map(|b| b.round()).collect::<Vec<_>>(),
            "most_stretch_mm": [mm(most.0), most.2 + 1, most.1],
            "fold_ticks": folded.len(),
            "flip_ticks": flips.len(),
        }));
    }
    // Each strand against its nearest neighbour at rest: closest approach, and the ticks they
    // lie the other way round from at rest (a fan turned over).
    let names: Vec<&&String> = shapes.keys().collect();
    let mut pairs = Vec::new();
    for (i, a) in names.iter().enumerate() {
        let sa = &shapes[**a];
        let rest_a = rest.min(sa.world.len() - 1);
        let near = names.iter().enumerate().filter(|(j, _)| *j != i).min_by(|(_, b), (_, c)| {
            let d = |x: &Shape| x.world[rest.min(x.world.len() - 1)].last().unwrap().distance(*sa.world[rest_a].last().unwrap());
            d(&shapes[***b]).total_cmp(&d(&shapes[***c]))
        });
        let Some((j, b)) = near else { continue };
        if j < i && pairs.iter().any(|(x, y, _): &(usize, usize, Value)| *x == j && *y == i) {
            continue;
        }
        let sb = &shapes[**b];
        let ticks = sa.world.len().min(sb.world.len());
        let side = |t: usize| {
            let (_, frame) = sa.frames[t];
            frame.transpose() * (*sa.world[t].last().unwrap() - *sb.world[t].last().unwrap())
        };
        let rest_side = side(rest.min(ticks - 1));
        let gap = |t: usize| sa.world[t].iter().flat_map(|p| sb.world[t].iter().map(move |q| p.distance(*q))).fold(f32::MAX, f32::min);
        let closest = (0..ticks).map(|t| (t, gap(t))).min_by(|x, y| x.1.total_cmp(&y.1)).unwrap();
        let swapped: Vec<usize> = (0..ticks).filter(|&t| side(t).dot(rest_side) < 0.0).collect();
        if let Some(r) = runs(&swapped).iter().find(|r| r.1 - r.0 + 1 >= SWAP_TICKS) {
            issues.push(Issue {
                level: "hint",
                code: "strands_swap",
                t: r.0 as f32 / FPS as f32,
                message: format!("the tips of `{a}` and `{b}` lie the other way round from at rest from tick {} to {} ({} ticks in all): the strands cross over, as a fan turned over does. Overlap the two springs' reach so neighbours move together", r.0, r.1, swapped.len()),
            });
            consider(500.0 + swapped.len() as f32, r.0, format!("`{a}` and `{b}` cross"));
        }
        pairs.push((i, j, json!({ "strands": [a, b], "rest_tip_gap_mm": mm(rest_side.length()), "closest_mm": [mm(closest.1), closest.0], "swapped_ticks": swapped.len() })));
    }
    let missing: Vec<Value> = strands
        .iter()
        .filter(|(k, s)| !s.missing.is_empty() || !shapes.contains_key(k))
        .map(|(k, s)| json!({ "strand": k, "bones": s.missing, "drawn": shapes.contains_key(k) }))
        .collect();
    let summary = json!({
        "checked": shapes.len(),
        "named": strands.len(),
        "missing": missing,
        "rest_tick": rest,
        "strands": out,
        "neighbours": pairs.into_iter().map(|p| p.2).collect::<Vec<_>>(),
    });
    (summary, worst.map(|(_, tick, why)| Worst { tick, why }))
}

/// The strands round `tick`, seen from behind and from the side in the head's frame and from
/// the side in the world, one column per tick: what a fold or a flip looks like at 60 Hz.
pub fn sheet(strands: &BTreeMap<String, Strand>, tick: usize, why: &str) -> Option<crate::preview::Image> {
    let shapes: Vec<(String, Shape)> = strands.iter().filter_map(|(k, s)| shape(s).map(|sh| (k.clone(), sh))).collect();
    let ticks = shapes.iter().map(|s| s.1.local.len()).min()?;
    let from = tick.saturating_sub(3);
    let to = (tick + 3).min(ticks - 1);
    let views: [(&str, bool, fn(Vec3) -> (f32, f32)); 3] = [
        ("BACK", true, |p| (-p.x, p.y)),
        ("SIDE", true, |p| (p.z, p.y)),
        ("WORLD SIDE", false, |p| (p.z, p.y)),
    ];
    let mut lines = Vec::new();
    for (row, (_, local, project)) in views.iter().enumerate() {
        for (col, t) in (from..=to).enumerate() {
            for (k, (_, sh)) in shapes.iter().enumerate() {
                let pts: Vec<(f32, f32)> = if *local {
                    sh.local[t].iter().map(|p| project(*p)).collect()
                } else {
                    let (o, _) = sh.frames[t];
                    sh.world[t].iter().map(|p| project(*p - o)).collect()
                };
                lines.push((row, col, k, pts));
            }
        }
    }
    let labels: Vec<String> = views.iter().map(|v| v.0.to_string()).collect();
    let columns: Vec<String> = (from..=to).map(|t| if t == tick { format!("T {t} -") } else { format!("T {t}") }).collect();
    let _ = why;
    Some(crate::preview::lines_sheet(&format!("STRANDS T {tick}"), &labels, &columns, &lines, shapes.len()))
}
