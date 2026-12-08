//! How far the nose stands out, read from a drawing.
//!
//! The midline of a face (between the eyes, the mouth, the chin) is one plane. Once the head
//! is turned, whatever stands in front of that line is shifted sideways from it, by about its
//! depth times the sine of the turn. So the nose tip's offset from the midline gives the
//! depth, provided the camera was solved without the tip. Near a front view the sine is near
//! zero and nothing can be said; at a profile the outline shows the depth directly.
//!
//! Drawings cheat the nose. Views that disagree are reported, never averaged.

use crate::head::Head;
use crate::matching::{Kindview, Projected, Reference, anchors};
use crate::metrics::{self, Metric};
use crate::registry::{Character, Kind, find};
use glam::{Vec2, Vec3};
use serde_json::{Value, json};

/// Assumed error of one mark, as a share of eye-to-chin height.
const MARK_ERROR: f32 = 0.015;
/// Assumed error of the solved turn.
const YAW_ERROR_DEG: f32 = 5.0;
/// Below this turn the picture does not carry the depth.
const LEAST_YAW_DEG: f32 = 8.0;
/// From this turn on the outline of the nose is the depth.
const PROFILE_YAW_DEG: f32 = 75.0;
/// A depth known no better than this (in E) is not worth stating.
const WORST_ERROR: f32 = 0.06;

#[derive(Clone, Debug)]
pub struct Estimate {
    pub reference: String,
    pub yaw_deg: f32,
    /// Depth of the tip in front of the midline, in E (eye centre to chin), and its error.
    pub depth: Option<(f32, f32)>,
    /// The model's own depth, measured against the same midline points.
    pub model: f32,
    pub how: &'static str,
    pub note: Option<String>,
}

/// The part of `line` at height `v` along the head, as a point.
fn at_height(line: &[Vec2], v: f32, height: impl Fn(Vec2) -> f32) -> Option<Vec2> {
    line.windows(2).find_map(|w| {
        let (a, b) = (height(w[0]), height(w[1]));
        ((a - v) * (b - v) <= 0.0 && (b - a).abs() > 1e-6).then(|| w[0].lerp(w[1], (v - a) / (b - a)))
    })
}

/// Offset of `tip` sideways from the line through `base`, both as (height, across), and how
/// much a unit error of one mark grows in it.
fn offset(base: &[(f32, f32)], tip: (f32, f32)) -> (f32, f32) {
    let n = base.len() as f32;
    let mean = base.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0 / n, a.1 + p.1 / n));
    let spread: f32 = base.iter().map(|p| (p.0 - mean.0).powi(2)).sum::<f32>().max(1e-6);
    let slope = base.iter().map(|p| (p.0 - mean.0) * (p.1 - mean.1)).sum::<f32>() / spread;
    let away = tip.0 - mean.0;
    let off = tip.1 - (mean.1 + slope * away);
    (off, (1.0 + 1.0 / n + away * away / spread).sqrt())
}

/// How far the model's tip stands in front of the line through the same midline points.
fn model_depth(tip: Vec3, base: &[Vec3]) -> f32 {
    let line: Vec<(f32, f32)> = base.iter().map(|p| (p.y, p.z)).collect();
    offset(&line, (tip.y, tip.z)).0
}

struct Parts {
    tip: Vec3,
    base: Vec<(&'static str, Vec3)>,
    /// Eye centre to chin on the model, in head heights.
    e: f32,
}

fn parts(c: &Character, view: Kindview, facing: f32, names: &[&'static str]) -> Parts {
    let found = anchors(c, view, facing);
    let e = if c.base.is_some() {
        found.eye_y - found.point("chin").map_or(0.0, |p| p.y)
    } else {
        let layout = Head::new(c).layout();
        layout.eye_y - layout.chin_y
    };
    let base = names.iter().filter_map(|n| Some((*n, found.point(n)?))).collect();
    Parts { tip: found.point("nose").unwrap_or(Vec3::ZERO), base, e }
}

/// The depth of the nose in one picture, given the camera solved without it.
pub fn estimate(c: &Character, reference: &Reference, placed: &Projected) -> Estimate {
    let yaw = placed.camera.yaw;
    let mut out = Estimate {
        reference: reference.name.clone(),
        yaw_deg: yaw.round(),
        depth: None,
        model: 0.0,
        how: if yaw.abs() >= PROFILE_YAW_DEG { "the profile" } else { "the turn of the head" },
        note: None,
    };
    if let Some(why) = &reference.no_profile {
        out.note = Some(why.clone());
        return out;
    }
    if reference.hidden.contains(&"nose") {
        out.note = Some("cannot be judged from this art: the nose tip is marked hidden".into());
        return out;
    }
    let e = reference.span();
    let chin = reference.points["chin"];
    let Some(eye) = reference.eye_centre() else { return out };
    // Axes of the head in the picture, so roll does not count.
    let up = (eye - chin).normalize_or(-Vec2::Y);
    let right = Vec2::new(-up.y, up.x);
    let coordinates = |p: Vec2| ((p - chin).dot(up), (p - chin).dot(right));

    // Between the eyes: as marked, else off the traced profile or bridge line.
    let root = reference.points.get("nose_root").copied().or_else(|| {
        let height = |p: Vec2| coordinates(p).0;
        if reference.view == Kindview::Side {
            at_height(reference.lines.get("profile")?, height(eye), height)
        } else {
            let top = reference.lines.get("bridge")?.iter().copied().max_by(|a, b| height(*a).total_cmp(&height(*b)))?;
            ((height(top) - height(eye)).abs() < 0.15 * e).then_some(top)
        }
    });
    let marked: Vec<(&'static str, Vec2)> = [("nose_root", root), ("mouth", reference.points.get("mouth").copied()), ("chin", Some(chin))]
        .into_iter()
        .filter_map(|(n, p)| Some((n, p?)))
        .collect();
    let names: Vec<&'static str> = marked.iter().map(|m| m.0).collect();
    let model = parts(c, reference.view, reference.facing, &names);
    if model.base.len() >= 2 {
        out.model = model_depth(model.tip, &model.base.iter().map(|b| b.1).collect::<Vec<_>>()) / model.e;
    }
    let Some(tip) = reference.points.get("nose").copied() else {
        out.note = Some("mark `nose`, the tip".into());
        return out;
    };
    if model.base.len() < 2 {
        out.note = Some("mark `mouth` or `nose_root` as well as the chin, to give the midline".into());
        return out;
    }
    if yaw.abs() < LEAST_YAW_DEG {
        out.note = Some(format!("cannot tell: the head is turned only {:.0} degrees, so depth does not show", yaw.abs()));
        return out;
    }
    let art: Vec<(f32, f32)> = marked.iter().map(|m| coordinates(m.1)).collect();
    let (art_offset, grows) = offset(&art, coordinates(tip));
    // The same measurement on the model through the same camera.
    let seen: Vec<(f32, f32)> = model.base.iter().map(|b| coordinates(placed.camera.project(b.1))).collect();
    let (model_offset, _) = offset(&seen, coordinates(placed.camera.project(model.tip)));
    let deeper = offset(&seen, coordinates(placed.camera.project(model.tip + Vec3::Z * 0.02))).0;
    // Pixels of offset per head height of depth: scale times the sine of the turn.
    let per_depth = (deeper - model_offset) / 0.02;
    if per_depth.abs() < 1.0 {
        out.note = Some("cannot tell: depth hardly moves the tip in this view".into());
        return out;
    }
    let depth = out.model + (art_offset - model_offset) / per_depth / model.e;
    let from_marks = MARK_ERROR * e * grows / per_depth.abs() / model.e;
    let radians = yaw.abs().to_radians();
    let from_yaw = out.model * (radians.cos() / radians.sin()).abs() * YAW_ERROR_DEG.to_radians();
    let error = from_marks.hypot(from_yaw);
    if error > WORST_ERROR {
        out.note = Some(format!(
            "cannot tell: turned {:.0} degrees, the error would be {error:.2} E; add `nose_root` or a view turned further",
            yaw.abs()
        ));
        return out;
    }
    out.depth = Some((depth, error));
    if let Some(wedge) = reference.lines.get("nose_shadow") {
        let near = wedge.iter().map(|p| p.distance(tip)).fold(f32::MAX, f32::min);
        if near > 0.1 * e {
            out.note = Some("the tip mark is far from the drawn nose shadow; check it".into());
        }
    }
    out
}

pub struct Combined {
    /// Weighted depth and error, only when the views that can tell agree.
    pub depth: Option<(f32, f32)>,
    pub disagree: bool,
}

pub fn combine(list: &[Estimate]) -> Combined {
    let known: Vec<(f32, f32)> = list.iter().filter_map(|e| e.depth).collect();
    let disagree = known.iter().enumerate().any(|(i, a)| {
        known[i + 1..].iter().any(|b| (a.0 - b.0).abs() > 2.0 * a.1.hypot(b.1))
    });
    let weight: f32 = known.iter().map(|k| 1.0 / (k.1 * k.1)).sum();
    let depth = (!known.is_empty() && !disagree)
        .then(|| (known.iter().map(|k| k.0 / (k.1 * k.1)).sum::<f32>() / weight, weight.sqrt().recip()));
    Combined { depth, disagree }
}

/// The parameter that sets how far the nose stands out.
pub fn key(c: &Character) -> &'static str {
    if c.base.is_some() { "base.nose_depth" } else { "nose.height" }
}

/// The value of `nose.height` that gives the model the depth `wanted` (in E), within its safe
/// range, and how far the depth moves per unit of it.
pub fn height_for(c: &Character, view: Kindview, facing: f32, wanted: f32) -> Option<(f32, f32)> {
    let key = key(c);
    let Some(Kind::Number { safe, .. }) = find(key).map(|p| &p.kind) else { return None };
    let names = ["nose_root", "mouth", "chin"];
    let depth = |c: &Character| {
        let p = parts(c, view, facing, &names);
        model_depth(p.tip, &p.base.iter().map(|b| b.1).collect::<Vec<_>>()) / p.e
    };
    let now = c.num(key);
    let step = if now + 0.2 > safe.1 { -0.2 } else { 0.2 };
    let slope = (depth(&c.with(key, now + step)) - depth(c)) / step;
    (slope.abs() > 1e-4).then(|| ((now + (wanted - depth(c)) / slope).clamp(safe.0.min(now), safe.1.max(now)), slope))
}

pub fn metric(c: &Character, reference: &Reference, placed: &Projected) -> Metric {
    let found = estimate(c, reference, placed);
    let Some((depth, error)) = found.depth else {
        let why = found.note.unwrap_or_else(|| "cannot tell".into());
        return metrics::unmeasured("nose", "nose_depth_e", "geometry", why);
    };
    let confidence = if error < 0.02 { "medium" } else { "low" };
    let mut m = metrics::judged("nose", "nose_depth_e", "geometry", (depth, found.model), found.model - depth, error.max(0.02), confidence);
    if m.status != "ok"
        && let Some((value, _)) = height_for(c, reference.view, reference.facing, depth)
    {
        m.change = vec![json!({ "param": key(c), "now": metrics::round(c.num(key(c))), "try": metrics::round(value) })];
    }
    m.note = Some(format!("from {}, turned {:.0} degrees; error about {error:.3} E", found.how, found.yaw_deg.abs()));
    m
}

/// The section of the match report.
pub fn report(c: &Character, list: &[Estimate], first: (Kindview, f32)) -> Value {
    let combined = combine(list);
    let views: Vec<Value> = list
        .iter()
        .map(|e| {
            let height = e.depth.and_then(|d| height_for(c, first.0, first.1, d.0));
            json!({
                "reference": e.reference,
                "yaw_deg": e.yaw_deg,
                "status": if e.depth.is_some() { "measured" } else { "cannot tell" },
                "depth": e.depth.map(|d| metrics::round(d.0)),
                "error": e.depth.map(|d| metrics::round(d.1)),
                "nose_height_this_view_wants": height.map(|h| metrics::round(h.0)),
                "from": e.how,
                "note": e.note,
            })
        })
        .collect();
    let verdict = if combined.disagree {
        "the views disagree beyond their errors, as drawings of noses often do: not averaged; choose which view to follow"
    } else if combined.depth.is_some() {
        "one value"
    } else {
        "cannot tell from these pictures: add a view turned further, or a profile"
    };
    json!({
        "unit": "how far the tip stands in front of the line through between-the-eyes, mouth and chin, in E",
        "model": list.first().map(|e| metrics::round(e.model)),
        "views": views,
        "verdict": verdict,
        "depth": combined.depth.map(|d| metrics::round(d.0)),
        "error": combined.depth.map(|d| metrics::round(d.1)),
        "assumed": format!("each mark off by {:.1}% of E and the turn by {YAW_ERROR_DEG:.0} degrees; a drawing's own cheating is not in the error", MARK_ERROR * 100.0),
    })
}
