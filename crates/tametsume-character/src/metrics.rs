//! Many separate measures of how a character differs from a drawing, each for one region, so
//! the caller can tell what to fix. Pixel measures are taken the same way from the art and from
//! the model rendered through the solved camera, each placed by its own landmarks.
//!
//! A measure is listed here only if a test shows it pointing back at a parameter that was
//! deliberately perturbed (`tests.rs`, `metrics_point_back`). Left out for want of that:
//! shadow shape overlap and face shadow amount (they depend on the art's unknown light),
//! hair shadow colour and amount (the crown that can be sampled is mostly lit),
//! line darkness (no parameter sets it), face outline thickness (read 1.5 to 4.8% of E for one
//! width on real drawings) and iris size from pixels. The tests are front views (and a side view
//! for the profile line); quarter views are not separately proven.

use crate::mesh::Image;
use serde::Serialize;
use serde_json::{Value, json};

use glam::{Vec2, vec2};
use std::collections::BTreeMap;

/// One picture and where things are in it.
pub struct Shot<'a> {
    pub image: &'a Image,
    /// Which pixels are the character, when that can be known.
    pub mask: Option<&'a [bool]>,
    pub points: &'a BTreeMap<&'static str, Vec2>,
    /// The line along the edge of the face: traced on the art, computed on the model.
    pub line: &'a [Vec2],
}

#[derive(Serialize, Clone)]
pub struct Metric {
    pub region: &'static str,
    pub name: &'static str,
    /// geometry, shape, colour, line or shading.
    pub kind: &'static str,
    pub art: Value,
    pub model: Value,
    /// Zero is identical. Units are given by the name.
    pub difference: Option<f64>,
    /// ok, off, far or cannot measure.
    pub status: &'static str,
    pub confidence: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub change: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// How far past acceptable, times how much a viewer sees that region.
    #[serde(skip)]
    pub visibility: f32,
}

pub fn round(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

fn weight(region: &str) -> f32 {
    match region {
        "hair_side_back" | "eyes" => 1.0,
        "bangs" => 0.9,
        "face_outline" | "profile" => 0.8,
        "iris" | "skin" => 0.6,
        "brows" => 0.5,
        _ => 0.35,
    }
}

/// A numeric measure judged against a tolerance.
pub fn judged(
    region: &'static str,
    name: &'static str,
    kind: &'static str,
    (art, model): (f32, f32),
    difference: f32,
    tolerance: f32,
    confidence: &'static str,
) -> Metric {
    let size = difference.abs() / tolerance.max(1e-6);
    let status = if size <= 1.0 { "ok" } else if size <= 2.5 { "off" } else { "far" };
    Metric {
        region,
        name,
        kind,
        art: round(art).into(),
        model: round(model).into(),
        difference: Some(round(difference)),
        status,
        confidence,
        change: Vec::new(),
        note: None,
        visibility: if size <= 1.0 { 0.0 } else { (size.min(6.0) - 1.0) * weight(region) },
    }
}

pub fn unmeasured(region: &'static str, name: &'static str, kind: &'static str, why: impl Into<String>) -> Metric {
    Metric {
        region,
        name,
        kind,
        art: Value::Null,
        model: Value::Null,
        difference: None,
        status: "cannot measure",
        confidence: "none",
        change: Vec::new(),
        note: Some(why.into()),
        visibility: 0.0,
    }
}

// ---- Colour ---------------------------------------------------------------------------------

/// OKLab.
pub fn oklab(c: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(|v| {
        let x = v as f32 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    });
    let l = (0.4122215 * r + 0.5363325 * g + 0.0514460 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.107397 * b).cbrt();
    let s = (0.0883025 * r + 0.2817188 * g + 0.6299787 * b).cbrt();
    [
        0.2104543 * l + 0.7936178 * m - 0.0040720 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.0259040 * l + 0.7827718 * m - 0.8086758 * s,
    ]
}

/// OKLab distance times 100.
pub fn difference(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (oklab(a), oklab(b));
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt() * 100.0
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn pixel(image: &Image, p: Vec2) -> Option<[u8; 3]> {
    (p.x >= 0.0 && p.y >= 0.0 && (p.x as usize) < image.width && (p.y as usize) < image.height)
        .then(|| image.get(p.x as usize, p.y as usize))
}

/// The pixel at rank `q` (0..1) by lightness.
fn ranked(mut found: Vec<[u8; 3]>, q: f32) -> Option<[u8; 3]> {
    if found.is_empty() {
        return None;
    }
    found.sort_by_cached_key(|c| (oklab(*c)[0] * 100_000.0) as i32);
    Some(found[((found.len() - 1) as f32 * q) as usize])
}

fn square(image: &Image, at: Vec2, radius: f32) -> Vec<[u8; 3]> {
    let r = radius.max(1.0) as i32;
    (-r..=r)
        .flat_map(|dy| (-r..=r).map(move |dx| vec2(dx as f32, dy as f32)))
        .filter_map(|d| pixel(image, at + d))
        .collect()
}

// ---- Sampling a shot ------------------------------------------------------------------------

pub(crate) struct Frame {
    pub(crate) eye: Vec2,
    pub(crate) chin: Vec2,
    pub(crate) up: Vec2,
    pub(crate) e: f32,
}

fn frame(shot: &Shot) -> Option<Frame> {
    let chin = *shot.points.get("chin")?;
    let lids = ["eye_l_top", "eye_l_bottom", "eye_r_top", "eye_r_bottom", "eye_top", "eye_bottom"];
    let found: Vec<Vec2> = lids.iter().filter_map(|n| shot.points.get(n).copied()).collect();
    if found.is_empty() {
        return None;
    }
    let eye = found.iter().sum::<Vec2>() / found.len() as f32;
    let e = eye.distance(chin).max(1.0);
    Some(Frame { eye, chin, up: (eye - chin) / e, e })
}

fn skin(shot: &Shot, f: &Frame) -> Option<[u8; 3]> {
    let found: Vec<[u8; 3]> = ["eye_l_bottom", "eye_r_bottom", "eye_bottom"]
        .iter()
        .filter_map(|n| shot.points.get(n))
        .flat_map(|p| square(shot.image, *p - f.up * f.e * 0.17, f.e * 0.035))
        .collect();
    ranked(found, 0.6)
}

fn iris(shot: &Shot, f: &Frame, lift: f32) -> Option<[u8; 3]> {
    let found: Vec<[u8; 3]> = ["_l", "_r", ""]
        .iter()
        .filter_map(|s| {
            let iris = *shot.points.get(format!("iris{s}").as_str())?;
            let height = shot.points.get(format!("eye{s}_top").as_str())?.distance(*shot.points.get(format!("eye{s}_bottom").as_str())?);
            Some(square(shot.image, iris + f.up * height * lift, height * 0.05))
        })
        .flatten()
        .collect();
    ranked(found, 0.5)
}

/// Percent of the iris that is catch light.
fn highlights(shot: &Shot, f: &Frame) -> Option<f32> {
    let (mut bright, mut all) = (0usize, 0usize);
    for s in ["_l", "_r", ""] {
        let (Some(iris), Some(top), Some(bottom)) = (
            shot.points.get(format!("iris{s}").as_str()),
            shot.points.get(format!("eye{s}_top").as_str()),
            shot.points.get(format!("eye{s}_bottom").as_str()),
        ) else {
            continue;
        };
        let height = top.distance(*bottom);
        let radius = vec2(height * 0.26, height * 0.36);
        for y in -(radius.y as i32)..=radius.y as i32 {
            for x in -(radius.x as i32)..=radius.x as i32 {
                let d = vec2(x as f32, y as f32);
                if (d / radius.max(Vec2::ONE)).length_squared() > 1.0 {
                    continue;
                }
                // Only the upper part: the lower iris is pale by itself.
                if d.dot(f.up) < -0.05 * height {
                    continue;
                }
                if let Some(c) = pixel(shot.image, *iris + d) {
                    all += 1;
                    bright += usize::from(oklab(c)[0] > 0.84);
                }
            }
        }
    }
    (all > 20).then(|| bright as f32 / all as f32 * 100.0)
}

/// Percent of the forehead above the eyes that is not skin.
fn bangs(shot: &Shot, f: &Frame) -> Option<f32> {
    let skin = skin(shot, f)?;
    let (a, b) = (*shot.points.get("eye_l_outer")?, *shot.points.get("eye_r_outer")?);
    let across = vec2(-f.up.y, f.up.x);
    let (from, to) = ((a - f.eye).dot(across), (b - f.eye).dot(across));
    let (mut hair, mut all) = (0usize, 0usize);
    for i in 0..60 {
        for j in 0..40 {
            let x = from + (to - from) * i as f32 / 59.0;
            // From above the brows to the hairline.
            let y = f.e * (0.50 + 0.35 * j as f32 / 39.0);
            if let Some(c) = pixel(shot.image, f.eye + across * x + f.up * y) {
                all += 1;
                hair += usize::from(difference(c, skin) > 14.0);
            }
        }
    }
    (all > 0).then(|| hair as f32 / all as f32 * 100.0)
}

/// The pixels of the crown, which are hair in nearly every style.
fn crown(shot: &Shot, f: &Frame) -> Vec<[u8; 3]> {
    let (Some(mask), Some(top)) = (shot.mask, shot.points.get("hair_top")) else { return Vec::new() };
    let height = (*top - f.eye).dot(f.up);
    let mut out = Vec::new();
    for y in 0..shot.image.height {
        for x in 0..shot.image.width {
            let p = vec2(x as f32, y as f32);
            let above = (p - f.eye).dot(f.up);
            if above > height - 0.42 * f.e && above > 0.55 * f.e && mask[y * shot.image.width + x] {
                out.push(shot.image.get(x, y));
            }
        }
    }
    out
}

/// Thickness of the dark stroke crossing a short probe from `from` to `to`, in pixels.
fn stroke_on(image: &Image, from: Vec2, to: Vec2, ground: f32, drop: f32) -> Option<f32> {
    let steps = (from.distance(to) * 2.0).ceil().max(2.0) as usize;
    let dark: Vec<bool> = (0..=steps)
        .map(|i| pixel(image, from.lerp(to, i as f32 / steps as f32)).is_some_and(|c| oklab(c)[0] < ground - drop))
        .collect();
    let (mut best, mut run) = (0usize, 0usize);
    for d in dark {
        run = if d { run + 1 } else { 0 };
        best = best.max(run);
    }
    (best > 0).then(|| best as f32 * from.distance(to) / steps as f32)
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    (!v.is_empty()).then(|| v[v.len() / 2])
}

fn lash(shot: &Shot, f: &Frame) -> Option<f32> {
    let ground = oklab(skin(shot, f)?)[0];
    let mut found = Vec::new();
    for s in ["_l", "_r", ""] {
        let (Some(top), Some(a), Some(b)) = (
            shot.points.get(format!("eye{s}_top").as_str()),
            shot.points.get(format!("eye{s}_inner").as_str()),
            shot.points.get(format!("eye{s}_outer").as_str()),
        ) else {
            continue;
        };
        for t in [0.35, 0.45, 0.55, 0.65] {
            let along = a.lerp(*b, t);
            // From just above the marked top of the lash down into the eye.
            let start = along + f.up * ((*top - along).dot(f.up) + 0.07 * f.e);
            found.extend(stroke_on(shot.image, start, start - f.up * 0.24 * f.e, ground, 0.5));
        }
    }
    median(found).map(|v| v / f.e * 100.0)
}

fn brow_weight(shot: &Shot, f: &Frame) -> Option<f32> {
    let ground = oklab(skin(shot, f)?)[0];
    let mut found = Vec::new();
    for s in ["_l", "_r", ""] {
        let (Some(a), Some(b)) =
            (shot.points.get(format!("brow{s}_inner").as_str()), shot.points.get(format!("brow{s}_outer").as_str()))
        else {
            continue;
        };
        for t in [0.2, 0.3, 0.4, 0.5, 0.6] {
            let at = a.lerp(*b, t);
            found.extend(stroke_on(shot.image, at + f.up * 0.12 * f.e, at - f.up * 0.05 * f.e, ground, 0.2));
        }
    }
    median(found).map(|v| v / f.e * 100.0)
}

// ---- Silhouette -----------------------------------------------------------------------------

fn boundary(mask: &[bool], width: usize, rows: usize) -> Vec<Vec2> {
    let mut out = Vec::new();
    for y in 1..rows.saturating_sub(1) {
        for x in 1..width - 1 {
            let i = y * width + x;
            if mask[i] && [i - 1, i + 1, i - width, i + width].iter().any(|&j| !mask[j]) {
                out.push(vec2(x as f32, y as f32));
            }
        }
    }
    let step = (out.len() / 900).max(1);
    out.into_iter().step_by(step).collect()
}

/// A word for where a point lies around the head.
pub fn place_name(p: Vec2, eye: Vec2, e: f32) -> String {
    let d = (p - eye) / e;
    let height = if d.y < -0.9 { "top" } else if d.y < -0.35 { "forehead" } else if d.y < 0.35 { "eye" } else if d.y < 0.8 { "mouth" } else { "chin" };
    let side = if d.x < -0.25 { "left " } else if d.x > 0.25 { "right " } else { "" };
    format!("{side}{height} level")
}

pub(crate) struct Silhouette {
    pub(crate) overlap: f32,
    pub(crate) art_only: f32,
    pub(crate) model_only: f32,
    /// Mean distance between the edges and the largest, in percent of E, and where that is.
    pub(crate) mean: f32,
    pub(crate) worst: f32,
    pub(crate) place: String,
}

/// Compare the two silhouettes between rows `from` and `to`.
pub(crate) fn silhouette(art: &[bool], model: &[bool], width: usize, from: usize, to: usize, f: &Frame) -> Option<Silhouette> {
    let (mut both, mut either, mut a_only, mut m_only) = (0usize, 0usize, 0usize, 0usize);
    for i in from * width..to * width {
        let (a, m) = (art[i], model[i]);
        both += usize::from(a && m);
        either += usize::from(a || m);
        a_only += usize::from(a && !m);
        m_only += usize::from(m && !a);
    }
    let rows = art.len() / width;
    let within = |v: Vec<Vec2>| v.into_iter().filter(|p| p.y >= from as f32 && p.y < to as f32).collect::<Vec<_>>();
    let (a, m) = (within(boundary(art, width, rows)), within(boundary(model, width, rows)));
    if a.is_empty() || m.is_empty() || either == 0 {
        return None;
    }
    let nearest = |p: Vec2, set: &[Vec2]| set.iter().fold(f32::MAX, |b, q| b.min(p.distance_squared(*q))).sqrt();
    let (mut sum, mut worst) = (0.0, (0.0f32, Vec2::ZERO));
    for (set, other) in [(&a, &m), (&m, &a)] {
        for p in set.iter() {
            let d = nearest(*p, other);
            sum += d;
            if d > worst.0 {
                worst = (d, *p);
            }
        }
    }
    let share = |n: usize| n as f32 / either as f32 * 100.0;
    Some(Silhouette {
        overlap: share(both),
        art_only: share(a_only),
        model_only: share(m_only),
        mean: sum / (a.len() + m.len()) as f32 / f.e * 100.0,
        worst: worst.0 / f.e * 100.0,
        place: place_name(worst.1, f.eye, f.e),
    })
}

// ---- All of them ----------------------------------------------------------------------------

/// How the character's parameters are, for suggestions.
pub trait Params {
    fn number(&self, key: &str) -> f32;
    /// `key` moved by `by`, kept within the accepted limits.
    fn nudged(&self, key: &str, by: f32) -> f32;
    fn colour(&self, key: &str) -> [u8; 3];
}

fn nudge(p: &dyn Params, key: &str, by: f32) -> Vec<Value> {
    let (now, next) = (p.number(key), p.nudged(key, by));
    if (next - now).abs() < 1e-4 {
        return Vec::new();
    }
    vec![json!({ "param": key, "now": round(now), "try": round(next) })]
}

fn colour_metric(
    p: &dyn Params,
    region: &'static str,
    name: &'static str,
    key: &'static str,
    art: Option<[u8; 3]>,
    model: Option<[u8; 3]>,
    confidence: &'static str,
) -> Metric {
    let (Some(art), Some(model)) = (art, model) else {
        return unmeasured(region, name, "colour", "the marks needed to find it are missing");
    };
    let d = difference(art, model);
    let mut m = judged(region, name, "colour", (0.0, 0.0), d, 4.0, confidence);
    m.art = hex(art).into();
    m.model = hex(model).into();
    if m.status != "ok" {
        // Move the parameter by what the render differs by, which allows for shading.
        let now = p.colour(key);
        let next: [u8; 3] = std::array::from_fn(|k| (now[k] as i32 + art[k] as i32 - model[k] as i32).clamp(0, 255) as u8);
        m.change = vec![json!({ "param": key, "now": hex(now), "try": hex(next) })];
    }
    m
}

/// Every pixel-based measure that the marks and pictures allow.
pub fn from_pictures(p: &dyn Params, art: &Shot, model: &Shot, side_view: bool, no_mask: Option<&str>) -> Vec<Metric> {
    let mut out = Vec::new();
    let (Some(a), Some(m)) = (frame(art), frame(model)) else { return out };

    out.push(colour_metric(p, "skin", "skin_colour_oklab", "skin.color", skin(art, &a), skin(model, &m), "medium"));
    if side_view {
        let why = "in profile the eye and brow are slivers; use a front view";
        for (region, name, kind) in [
            ("iris", "iris_top_colour_oklab", "colour"),
            ("iris", "iris_bottom_colour_oklab", "colour"),
            ("iris", "highlight_area_percent", "shading"),
            ("eyes", "lash_thickness_pct_e", "line"),
            ("brows", "brow_thickness_pct_e", "line"),
            ("bangs", "forehead_covered_percent", "shape"),
        ] {
            out.push(unmeasured(region, name, kind, why));
        }
    } else {
        front_features(p, art, &a, model, &m, &mut out);
    }
    hair_metrics(p, art, &a, model, &m, no_mask, &mut out);
    out
}

fn front_features(p: &dyn Params, art: &Shot, a: &Frame, model: &Shot, m: &Frame, out: &mut Vec<Metric>) {
    let missing = "the marks needed to find it are missing";
    out.push(colour_metric(p, "iris", "iris_top_colour_oklab", "eyes.iris.top_color", iris(art, a, 0.17), iris(model, m, 0.17), "low"));
    out.push(colour_metric(p, "iris", "iris_bottom_colour_oklab", "eyes.iris.bottom_color", iris(art, a, -0.22), iris(model, m, -0.22), "low"));
    match (highlights(art, a), highlights(model, m)) {
        (Some(x), Some(y)) => {
            let mut metric = judged("iris", "highlight_area_percent", "shading", (x, y), y - x, 4.0, "low");
            if metric.status != "ok" {
                metric.change = nudge(p, "eyes.highlight.size", (x - y).signum() * 0.2);
            }
            out.push(metric);
        }
        _ => out.push(unmeasured("iris", "highlight_area_percent", "shading", "mark the iris centres")),
    }

    match (bangs(art, a), bangs(model, m)) {
        (Some(x), Some(y)) => {
            let mut metric = judged("bangs", "forehead_covered_percent", "shape", (x, y), y - x, 8.0, "medium");
            if metric.status != "ok" {
                metric.change = nudge(p, "hair.front.length", ((x - y) * 0.003).clamp(-0.12, 0.12));
                metric.note = Some("the fringe cut (`hair.front.preset`, `part`) also decides this".into());
            }
            out.push(metric);
        }
        _ => out.push(unmeasured("bangs", "forehead_covered_percent", "shape", missing)),
    }

    // Lines.
    for (region, name, key, per, tolerance, values) in [
        ("eyes", "lash_thickness_pct_e", "eyes.lash.thickness", 0.11, 1.2, (lash(art, a), lash(model, m))),
        ("brows", "brow_thickness_pct_e", "brows.thickness", 0.22, 0.7, (brow_weight(art, a), brow_weight(model, m))),
    ] {
        match values {
            // Thicker than any brow can be set: the probe is reading hair across it.
            (Some(x), Some(y)) if region == "brows" && x.max(y) > 12.0 => {
                out.push(unmeasured(region, name, "line", "hair crosses the brow"));
            }
            (Some(x), Some(y)) => {
                let mut metric = judged(region, name, "line", (x, y), y - x, tolerance, "low");
                if metric.status != "ok" {
                    metric.change = nudge(p, key, ((x - y) * per).clamp(-0.5, 0.5));
                }
                out.push(metric);
            }
            _ => out.push(unmeasured(region, name, "line", "no stroke found where the marks say it should be")),
        }
    }

}

/// Hair colour and silhouette need to know which pixels are the character.
fn hair_metrics(p: &dyn Params, art: &Shot, a: &Frame, model: &Shot, m: &Frame, no_mask: Option<&str>, out: &mut Vec<Metric>) {
    if let Some(why) = no_mask {
        out.push(unmeasured("hair_side_back", "hair_colour_oklab", "colour", why));
        out.push(unmeasured("hair_side_back", "silhouette_overlap_percent", "shape", why));
        return;
    }
    let (ac, mc) = (crown(art, a), crown(model, m));
    let lit = (ranked(ac, 0.55), ranked(mc, 0.55));
    out.push(colour_metric(p, "hair_side_back", "hair_colour_oklab", "hair.color", lit.0, lit.1, "medium"));

    let (Some(am), Some(mm)) = (art.mask, model.mask) else { return };
    let width = art.image.width;
    let rows = |y: f32| (y.max(0.0) as usize).min(art.image.height);
    let eye_row = rows(a.eye.y);
    for (name_overlap, name_edge, from, to) in [
        ("crown_overlap_percent", "crown_edge_distance_pct_e", 0, eye_row),
        ("side_overlap_percent", "side_edge_distance_pct_e", eye_row, rows(a.chin.y)),
    ] {
        let Some(s) = silhouette(am, mm, width, from, to, a) else { continue };
        let grow = s.art_only - s.model_only;
        let mut overlap = judged("hair_side_back", name_overlap, "shape", (100.0, s.overlap), 100.0 - s.overlap, 8.0, "high");
        let mut edge = judged("hair_side_back", name_edge, "shape", (0.0, s.mean), s.mean, 3.0, "high");
        let note = format!(
            "art only {:.0}%, model only {:.0}%; worst gap {:.0}% of E at the {}",
            s.art_only, s.model_only, s.worst, s.place
        );
        if overlap.status != "ok" && grow.abs() > 3.0 {
            overlap.change = nudge(p, "hair.volume", (grow * 0.03).clamp(-0.5, 0.5));
        }
        overlap.note = Some(note.clone());
        edge.note = Some(note);
        out.push(overlap);
        out.push(edge);
    }
}

/// The traced edge of the face against the model's, with where the worst gap is.
pub fn contour(p: &dyn Params, art: &Shot, model: &Shot, side_view: bool) -> Metric {
    let (region, name) = if side_view { ("profile", "profile_line_distance_pct_e") } else { ("face_outline", "jaw_contour_distance_pct_e") };
    let Some(f) = frame(art) else { return unmeasured(region, name, "shape", "no eye marked") };
    if art.line.is_empty() {
        let line = if side_view { "profile" } else { "outline" };
        return unmeasured(region, name, "shape", format!("trace `[lines] {line}`"));
    }
    let nearest = |q: Vec2| {
        model
            .line
            .windows(2)
            .map(|w| {
                let d = w[1] - w[0];
                w[0] + d * ((q - w[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0)
            })
            .min_by(|x, y| q.distance_squared(*x).total_cmp(&q.distance_squared(*y)))
            .unwrap_or(q)
    };
    let gaps: Vec<(f32, Vec2, Vec2)> = art.line.iter().map(|q| (q.distance(nearest(*q)) / f.e * 100.0, *q, nearest(*q))).collect();
    let mean = gaps.iter().map(|g| g.0).sum::<f32>() / gaps.len() as f32;
    let worst = gaps.iter().copied().max_by(|x, y| x.0.total_cmp(&y.0)).unwrap_or((0.0, f.chin, f.chin));
    let tolerance = if side_view { 1.0 } else { 2.0 };
    let mut metric = judged(region, name, "shape", (0.0, mean), mean, tolerance, "medium");
    metric.note = Some(format!("worst gap {:.1}% of E at the {}", worst.0, place_name(worst.1, f.eye, f.e)));
    if metric.status != "ok" && !side_view {
        // Is the art wider or narrower than the model, and at what height?
        let axis = |q: Vec2| (q - f.eye).dot(vec2(-f.up.y, f.up.x)).abs();
        let mean_wider = |from: f32, to: f32| {
            let found: Vec<f32> = gaps
                .iter()
                .filter(|g| {
                    let down = (f.eye - g.1).dot(f.up) / f.e;
                    down >= from && down < to
                })
                .map(|g| (axis(g.1) - axis(g.2)) / f.e)
                .collect();
            (!found.is_empty()).then(|| found.iter().sum::<f32>() / found.len() as f32)
        };
        for (from, to, key, per) in [(-0.5, 0.35, "face.width", 6.0), (0.4, 0.82, "face.jaw_width", 9.0)] {
            if let Some(wider) = mean_wider(from, to)
                && wider.abs() > 0.012
            {
                metric.change.extend(nudge(p, key, (wider * per).clamp(-0.6, 0.6)));
            }
        }
    } else if metric.status != "ok" {
        // In profile: does the art's nose stand further out than the model's?
        if let Some(nose) = art.points.get("nose") {
            let forward = (nose.x - f.eye.x).signum();
            let ahead = gaps
                .iter()
                .filter(|g| g.1.distance(*nose) < 0.2 * f.e)
                .map(|g| (g.1.x - g.2.x) * forward / f.e)
                .max_by(|a, b| a.abs().total_cmp(&b.abs()));
            if let Some(ahead) = ahead
                && ahead.abs() > 0.01
            {
                metric.change = nudge(p, "nose.height", (ahead * 20.0).clamp(-0.6, 0.6));
            }
        }
    }
    metric
}
