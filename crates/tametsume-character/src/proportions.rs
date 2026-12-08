//! Landmark ratios of the built head beside the same ratios read off anime drawings.
//!
//! The reference values were measured by hand from a small set of portraits made with a local
//! anime image model: three front views of one adult woman and one of one adult man, and for the
//! profile five true profiles of different women and four of different men, each accepted by the
//! same test `match` applies before it judges a profile (one eye, the nose standing out against
//! the background). Profile values are medians, their ranges the spread of those drawings. They
//! are distances from lines between points of the profile, so a tilted head does not move them.
//! A style target, not ground truth. The unit `E` is the distance from the eye centre to the chin.

use crate::head::Head;
use crate::mesh::Mesh;
use crate::paint::{Eye, brow_line, mouth_half};
use crate::registry::{Character, Kind, find};
use crate::{bust, hair};
use glam::Vec2;
use serde::Serialize;

pub struct Reference {
    pub name: &'static str,
    pub doc: &'static str,
    /// Value and accepted range for each reference set.
    pub female: (f32, f32, f32),
    pub male: (f32, f32, f32),
    /// The parameter that moves this ratio.
    pub param: &'static str,
}

const fn r(name: &'static str, doc: &'static str, female: (f32, f32, f32), male: (f32, f32, f32), param: &'static str) -> Reference {
    Reference { name, doc, female, male, param }
}

pub const REFERENCES: &[Reference] = &[
    // Widened toward the VRoid samples: with the eyes as low as theirs (check::LANDMARK_RANGES)
    // E is shorter than in the drawings, and their whole head is 2.3 E wide at the eyes.
    r("face_width", "face width at the eyes / E", (1.55, 1.40, 1.68), (1.42, 1.25, 1.55), "face.width"),
    r("jaw_at_mouth", "face width at the mouth / at the eyes", (0.77, 0.73, 0.81), (0.82, 0.77, 0.87), "face.jaw_width"),
    r("lower_jaw", "face width midway mouth to chin / at the eyes", (0.51, 0.45, 0.57), (0.56, 0.50, 0.64), "face.chin_point"),
    r("eye_width", "eye width / E", (0.39, 0.36, 0.43), (0.33, 0.29, 0.36), "eyes.width"),
    r("eye_height", "eye height with lash / eye width", (0.78, 0.70, 0.92), (0.45, 0.38, 0.55), "eyes.aspect"),
    r("eye_gap", "gap between the eyes / eye width", (1.19, 1.02, 1.35), (1.32, 1.15, 1.50), "eyes.spacing"),
    r("iris_height", "visible iris height / eye height", (0.90, 0.80, 0.97), (0.84, 0.74, 0.97), "eyes.iris.size"),
    r("iris_width", "iris width / visible iris height", (0.78, 0.70, 0.88), (0.85, 0.74, 1.00), "eyes.iris.aspect"),
    r("brow_height", "brow above the eye centre / E", (0.35, 0.30, 0.41), (0.19, 0.13, 0.27), "brows.height"),
    r("nose_drop", "nose tip below the eye centre / E", (0.36, 0.32, 0.41), (0.40, 0.33, 0.50), "eyes.line"),
    r("mouth_drop", "mouth below the eye centre / E", (0.63, 0.59, 0.67), (0.65, 0.60, 0.70), "mouth.height"),
    r("mouth_width", "mouth width / E", (0.26, 0.22, 0.30), (0.36, 0.30, 0.42), "mouth.width"),
    r("neck_width", "neck width / face width", (0.46, 0.40, 0.51), (0.60, 0.52, 0.70), "face.neck_width"),
    r("hair_width", "hair width beside the face / face width", (1.55, 1.35, 1.80), (1.40, 1.20, 1.70), "hair.volume"),
    r("nose_projection", "profile: nose tip ahead of the bridge-to-lip line / E", (0.18, 0.14, 0.20), (0.163, 0.13, 0.20), "nose.height"),
    r("convexity", "profile: nose tip ahead of the bridge-to-chin line / E", (0.25, 0.20, 0.27), (0.213, 0.155, 0.245), "nose.height"),
    r("lip_inset", "profile: upper lip behind the nose-to-chin line / E", (0.016, 0.0, 0.045), (0.056, 0.005, 0.085), "face.profile_depth"),
];

#[derive(Serialize)]
pub struct Proportion {
    pub name: &'static str,
    pub meaning: &'static str,
    #[serde(serialize_with = "crate::decimals")]
    pub model: f32,
    #[serde(serialize_with = "crate::decimals")]
    pub reference: f32,
    #[serde(serialize_with = "crate::range")]
    pub range: (f32, f32),
    /// `ok`, `low` or `high`.
    pub verdict: &'static str,
    pub param: &'static str,
    #[serde(serialize_with = "crate::decimals")]
    pub now: f32,
    /// A value of `param` that brings the ratio toward the reference, when out of range.
    #[serde(rename = "try", skip_serializing_if = "Option::is_none", serialize_with = "crate::maybe_decimals")]
    pub suggest: Option<f32>,
}

/// Half the width of a mesh where it crosses height `y`.
pub fn half_width(mesh: &Mesh, y: f32) -> f32 {
    let mut widest = 0.0f32;
    for t in mesh.indices.chunks(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (p, q) = (mesh.positions[a as usize], mesh.positions[b as usize]);
            if (p.y - y) * (q.y - y) <= 0.0 && (p.y - q.y).abs() > 1e-7 {
                widest = widest.max(p.lerp(q, (y - p.y) / (q.y - p.y)).x.abs());
            }
        }
    }
    widest
}

/// The front line of the face seen from the side, as `(y, z)` from the chin up.
pub fn midline(mesh: &Mesh) -> Vec<Vec2> {
    let mut line: Vec<Vec2> = mesh
        .positions
        .iter()
        .filter(|p| p.x.abs() < 1e-5 && p.z > 0.15 && p.y < 0.75)
        .map(|p| Vec2::new(p.y, p.z))
        .collect();
    line.sort_by(|a, b| a.x.total_cmp(&b.x));
    line
}

fn depth_at(line: &[Vec2], y: f32) -> f32 {
    let i = line.partition_point(|p| p.x < y).clamp(1, line.len() - 1);
    let (a, b) = (line[i - 1], line[i]);
    a.y + (b.y - a.y) * ((y - a.x) / (b.x - a.x).max(1e-6)).clamp(0.0, 1.0)
}

fn furthest(line: &[Vec2], low: f32, high: f32) -> Vec2 {
    line.iter()
        .filter(|p| p.x >= low && p.x <= high)
        .fold(Vec2::new(low, f32::MIN), |best, p| if p.y > best.y { *p } else { best })
}

/// The measurements, in the order of [`REFERENCES`].
pub fn measure(c: &Character) -> Vec<f32> {
    let head = Head::new(c);
    let layout = head.layout();
    let face = head.mesh();
    let eye = Eye::new(c, &layout, 1.0);
    let top = eye.top() + eye.lash_width(c) * 0.9;
    let bottom = eye.opening.iter().fold(f32::MAX, |a, p| a.min(p.y));
    let centre = (top + bottom) / 2.0;
    let e = (centre - layout.chin_y).max(0.05);
    let width = half_width(&face, centre) * 2.0;
    let at = |y: f32| half_width(&face, y) * 2.0 / width;

    let iris_top = (eye.iris_centre.y + eye.iris_radius.y).min(eye.top());
    let iris_bottom = (eye.iris_centre.y - eye.iris_radius.y).max(bottom);
    let iris = (iris_top - iris_bottom).max(1e-3);
    let brow = brow_line(c, &layout, 1.0);
    let brow_y = brow[brow.len() / 2].y;

    let line = midline(&face);
    let tip = furthest(&line, layout.mouth_y + 0.04, centre - 0.05);
    let lip = furthest(&line, layout.mouth_y + 0.004, layout.mouth_y + 0.035);
    let chin = furthest(&line, layout.chin_y + 0.015, layout.chin_y + 0.07);
    let bridge = Vec2::new(centre, depth_at(&line, centre));
    // Distance of `p` in front of the line from `a` up to `b`, all as (height, depth).
    let ahead = |p: Vec2, a: Vec2, b: Vec2| {
        let along = (b - a).normalize_or(Vec2::X) * (b.x - a.x).signum();
        (p.y - a.y) * along.x - (p.x - a.x) * along.y
    };

    let neck = bust::neck(c.num("face.neck_width"));
    let hair_width = hair::build(c, &head)
        .iter()
        .flat_map(|g| g.mesh.positions.iter())
        .filter(|p| p.y > layout.chin_y && p.y < centre)
        .fold(0.0f32, |a, p| a.max(p.x.abs()))
        * 2.0;

    vec![
        width / e,
        at(layout.mouth_y),
        at((layout.mouth_y + layout.chin_y) / 2.0),
        layout.eye_w / e,
        (top - bottom) / layout.eye_w,
        2.0 * (layout.eye_x - layout.eye_w / 2.0) / layout.eye_w,
        iris / (top - bottom),
        eye.iris_radius.x * 2.0 / iris,
        (brow_y - centre) / e,
        (centre - tip.x) / e,
        (centre - layout.mouth_y) / e,
        mouth_half(c) * 2.0 / e,
        half_width(&neck, layout.chin_y - 0.12) * 2.0 / width,
        hair_width / width,
        ahead(tip, bridge, lip) / e,
        ahead(tip, bridge, chin) / e,
        -ahead(lip, chin, tip) / e,
    ]
}

/// The parameter value that would bring ratio `index` to `target`, found by trying it.
fn solve(c: &Character, index: usize, param: &str, now: f32, model: f32, target: f32) -> Option<f32> {
    let Kind::Number { safe, .. } = find(param)?.kind else { return None };
    let step = (safe.1 - safe.0) * 0.08;
    let step = if now + step > safe.1 { -step } else { step };
    let slope = (measure(&c.with(param, now + step))[index] - model) / step;
    if slope.abs() < 1e-4 {
        return None;
    }
    let value = (now + (target - model) / slope).clamp(safe.0.min(now), safe.1.max(now));
    let value = (value * 1000.0).round() / 1000.0;
    // Only offer it if it really is an improvement.
    let after = measure(&c.with(param, value))[index];
    ((after - target).abs() < (model - target).abs() - 1e-4).then_some(value)
}

pub fn compare(c: &Character) -> Vec<Proportion> {
    let male = c.choice("style.reference") == "male";
    let values = measure(c);
    REFERENCES
        .iter()
        .zip(values)
        .enumerate()
        .map(|(index, (reference, model))| {
            let (target, low, high) = if male { reference.male } else { reference.female };
            let verdict = if model < low { "low" } else if model > high { "high" } else { "ok" };
            let now = c.num(reference.param);
            let suggest = (verdict != "ok").then(|| solve(c, index, reference.param, now, model, target)).flatten();
            let round = |v: f32| (v * 1000.0).round() / 1000.0;
            Proportion {
                name: reference.name,
                meaning: reference.doc,
                model: round(model),
                reference: target,
                range: (low, high),
                verdict,
                param: reference.param,
                now: round(now),
                suggest,
            }
        })
        .collect()
}
