//! The judge. Each finding names the parameter to change and which way.
//!
//! `error` is something nobody would ship, `warning` something that usually looks wrong, and
//! `hint` a difference from the measured drawings that may well be intended.

use crate::head::{self, Head, Layout};
use crate::mesh::{Model, Part, Primitive};
use crate::paint::{Eye, brow_line};
use crate::proportions::{self, Proportion};
use crate::registry::{Character, Kind, find};
use crate::render::{Frame, Pixel, Renderer, View};
use glam::{Vec2, vec2};
use serde::Serialize;

pub const TRIANGLE_BUDGET: usize = 34_000;

/// Every code this judge can report.
pub const CODES: &[&str] = &[
    "beyond_safe",
    "eyes_crowded",
    "feature_order",
    "bangs_cover_eyes",
    "fringe_gap",
    "far_eye_lost",
    "shadow_islands",
    "eyes_washed_out",
    "hair_blends_with_skin",
    "strand_inside_head",
    "over_budget",
    "off_reference",
    "slider_ignored",
    "body_ignored",
];

#[derive(Serialize, Clone)]
pub struct Change {
    pub param: String,
    #[serde(serialize_with = "crate::decimals")]
    pub now: f32,
    #[serde(rename = "try", serialize_with = "crate::decimals")]
    pub suggest: f32,
}

#[derive(Serialize)]
pub struct Issue {
    pub level: &'static str,
    pub code: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::maybe_decimals")]
    pub measured: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "crate::maybe_decimals")]
    pub limit: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub change: Vec<Change>,
}

pub struct Verdict {
    pub issues: Vec<Issue>,
    pub proportions: Vec<Proportion>,
}

impl Verdict {
    pub fn ok(&self) -> bool {
        !self.issues.iter().any(|i| i.level == "error")
    }
}

fn round(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

/// Move a number by `by`, staying within what the registry accepts.
fn nudge(c: &Character, key: &str, by: f32) -> Change {
    let now = c.num(key);
    let suggest = c.with(key, now + by).num(key);
    Change { param: key.to_string(), now: round(now), suggest: round(suggest) }
}

fn set(c: &Character, key: &str, value: f32) -> Change {
    nudge(c, key, value - c.num(key))
}

fn issue(level: &'static str, code: &'static str, message: String, change: Vec<Change>) -> Issue {
    // A change that changes nothing (already at the limit) is not advice.
    let change = change.into_iter().filter(|c| (c.now - c.suggest).abs() > 1e-4).collect();
    Issue { level, code, message, measured: None, limit: None, change }
}

fn measured(mut i: Issue, value: f32, limit: f32) -> Issue {
    i.measured = Some(round(value));
    i.limit = Some(round(limit));
    i
}

fn safe_range(c: &Character, out: &mut Vec<Issue>) {
    for u in c.beyond_safe() {
        let doc = find(u.key).map_or("", |p| p.doc);
        let message = format!("`{}` = {} is outside the reviewed range {}..{} ({doc})", u.key, u.value, u.safe.0, u.safe.1);
        out.push(issue("warning", "beyond_safe", message, vec![set(c, u.key, u.value.clamp(u.safe.0, u.safe.1))]));
    }
}

/// A slider that is set but does nothing must say so.
fn ignored_sliders(c: &Character, out: &mut Vec<Issue>) {
    for &(index, value) in &c.sliders {
        let slider = &crate::sliders::catalogue()[index];
        if let (Some(why), true) = (&slider.todo, value != 0.0) {
            let message = format!("slider `{}` = {value} changes nothing: {why}", slider.id);
            out.push(issue("warning", "slider_ignored", message, Vec::new()));
        }
    }
}

fn ignored_body(c: &Character, out: &mut Vec<Issue>) {
    if c.body.is_some() {
        let message = "[body] changes nothing: a generated character is a head and shoulders; use a full-body [base] avatar".to_string();
        out.push(issue("warning", "body_ignored", message, Vec::new()));
    }
}

fn layout_checks(c: &Character, layout: &Layout, out: &mut Vec<Issue>) {
    let eye = Eye::new(c, layout, 1.0);
    // The eyes and the gap between them against the face.
    let outer = layout.eye_x + layout.eye_w / 2.0;
    let room = layout.face_w / 2.0 * 0.90;
    if outer > room {
        let spare = layout.eye_w * c.num("eyes.spacing") / 2.0 - (outer - room);
        let mut change = Vec::new();
        // Close the gap first; shrink the eyes if that is not enough.
        let spacing = (2.0 * spare / layout.eye_w).max(0.95);
        if c.num("eyes.spacing") > spacing + 0.02 {
            change.push(set(c, "eyes.spacing", spacing - 0.02));
        }
        let needed = c.num("eyes.width") * room / (layout.eye_x * (1.0 + spacing) / (1.0 + c.num("eyes.spacing")) + layout.eye_w / 2.0);
        if needed < c.num("eyes.width") - 0.002 {
            change.push(set(c, "eyes.width", needed - 0.004));
        }
        let message = "the outer eye corners reach the edge of the face".to_string();
        out.push(measured(issue("error", "eyes_crowded", message, change), outer / (layout.face_w / 2.0), 0.90));
    }

    // From top to bottom: brow, eye, nose, mouth, chin, each with room.
    let brow = brow_line(c, layout, 1.0);
    let lowest_brow = brow[..brow.len() * 3 / 4].iter().fold(f32::MAX, |a, p| a.min(p.y));
    let highest_eye = eye.top() + eye.lash_width(c);
    let lowest_eye = eye.opening.iter().fold(f32::MAX, |a, p| a.min(p.y));
    let mut order = |gap: f32, least: f32, message: &str, change: Vec<Change>| {
        if gap < least {
            out.push(measured(issue("error", "feature_order", message.to_string(), change), gap, least));
        }
    };
    let tilt = c.num("brows.angle_deg");
    order(
        lowest_brow - highest_eye,
        0.004,
        "the brow runs into the eye",
        {
            let mut change = vec![nudge(c, "brows.height", (0.012 - (lowest_brow - highest_eye)) / 0.045)];
            if tilt.abs() > 12.0 {
                change.push(set(c, "brows.angle_deg", tilt.signum() * 10.0));
            }
            change
        },
    );
    order(
        lowest_eye - (layout.nose_y + 0.04),
        0.025,
        "the eye reaches down to the nose",
        vec![nudge(c, "eyes.aspect", -0.1), nudge(c, "eyes.line", 0.02)],
    );
    order(
        layout.nose_y - layout.mouth_y,
        0.045,
        "the mouth sits against the nose",
        vec![set(c, "mouth.height", 0.42)],
    );
    order(layout.mouth_y - layout.chin_y, 0.06, "the mouth sits on the chin", vec![set(c, "mouth.height", 0.42)]);
}

/// CIE L*a*b*.
pub fn lab(color: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = color.map(|v| {
        let x = v as f32 / 255.0;
        if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
    });
    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let x = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.9505);
    let y = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let z = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.089);
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

fn color_checks(c: &Character, out: &mut Vec<Issue>) {
    let iris = lab(c.color("eyes.iris.top_color"))[0];
    if iris > 62.0 {
        let message = "the iris is so pale under the lid that the eye has no focus at a distance; darken `eyes.iris.top_color` \
                       (lightness below 60 of 100)";
        out.push(measured(issue("warning", "eyes_washed_out", message.into(), Vec::new()), iris, 62.0));
    }
    let (hair, skin) = (lab(c.color("hair.color")), lab(c.color("skin.color")));
    let difference = (0..3).map(|k| (hair[k] - skin[k]).powi(2)).sum::<f32>().sqrt();
    if difference < 16.0 {
        let message = "hair and skin are almost the same colour, so the face has no frame; make `hair.color` clearly \
                       darker, lighter or cooler than `skin.color`";
        out.push(measured(issue("warning", "hair_blends_with_skin", message.into(), Vec::new()), difference, 16.0));
    }
}

fn strand_checks(c: &Character, head: &Head, out: &mut Vec<Issue>) {
    for (index, strand) in c.strands.iter().enumerate() {
        for (point, p) in strand.points.iter().enumerate() {
            let [x, y, z, ..] = *p;
            if !(0.05..0.98).contains(&y) {
                continue;
            }
            let theta = x.atan2(z + 0.05);
            let skin = head.base(theta, head.ring_of(y));
            let radius = |x: f32, z: f32| vec2(x, z + 0.05).length();
            let depth = radius(skin.x, skin.z) - radius(x, z);
            if depth > 0.01 {
                let message = format!(
                    "point {point} of `[[hair.strand]]` {index} is {depth:.3} head heights inside the head; move it \
                     outward to about x = {:.3}, z = {:.3}",
                    skin.x * 1.08,
                    (skin.z + 0.05) * 1.08 - 0.05
                );
                out.push(measured(issue("warning", "strand_inside_head", message, Vec::new()), depth, 0.01));
                break;
            }
        }
    }
}

const FRONT: usize = 360;

/// Which eye a pixel shows, 0 the character's left and 1 right.
fn eye_of(pixel: &Pixel, eyes: &[Eye; 2]) -> Option<usize> {
    if pixel.part != Some(Part::Face) || pixel.at.z < 0.1 {
        return None;
    }
    let p = Vec2::new(pixel.at.x, pixel.at.y);
    eyes.iter().position(|e| e.contains(p))
}

fn eye_pixels(frame: &Frame, eyes: &[Eye; 2]) -> [usize; 2] {
    let mut count = [0; 2];
    for pixel in &frame.pixels {
        if let Some(i) = eye_of(pixel, eyes) {
            count[i] += 1;
        }
    }
    count
}

fn view(yaw: f32) -> View {
    View::face(yaw, FRONT, FRONT * 5 / 4)
}

fn is_hair(p: &Primitive, group: &str) -> bool {
    p.part == Part::Hair && p.group == group
}

/// The hair group that hides the most of what `bare` shows of an eye.
fn culprit(renderer: &Renderer, view: &View, eyes: &[Eye; 2], eye: usize, bare: usize) -> &'static str {
    ["front", "side", "strand", "back"]
        .into_iter()
        .map(|group| {
            let frame = renderer.draw(view, |p| p.part != Part::Hair || is_hair(p, group), false);
            (group, bare.saturating_sub(eye_pixels(&frame, eyes)[eye]))
        })
        .max_by_key(|(_, hidden)| *hidden)
        .map_or("front", |(group, _)| group)
}

/// A change that takes the given hair group away from the eyes.
fn clear_hair(c: &Character, group: &str, hidden: f32) -> Vec<Change> {
    match group {
        "front" => {
            let shorter = (hidden * 0.25).clamp(0.03, 0.14);
            let mut change = vec![nudge(c, "hair.front.length", -shorter)];
            if c.choice("hair.front.preset") == "swept" {
                change.push(nudge(c, "hair.front.width", -0.03));
            }
            change
        }
        "side" => vec![nudge(c, "hair.side.width", -0.05), nudge(c, "hair.side.curl", -0.3)],
        _ => Vec::new(),
    }
}

fn eye_visibility(c: &Character, renderer: &Renderer, eyes: &[Eye; 2], out: &mut Vec<Issue>) {
    // From the front: how much of each eye the hair hides.
    let front = view(0.0);
    let bare = eye_pixels(&renderer.draw(&front, |p| p.part != Part::Hair, false), eyes);
    let seen = eye_pixels(&renderer.draw(&front, |_| true, false), eyes);
    let hidden: Vec<f32> = (0..2).map(|i| 1.0 - seen[i] as f32 / bare[i].max(1) as f32).collect();
    let worst = if hidden[0] > hidden[1] { 0 } else { 1 };
    if hidden[worst] > 0.25 {
        let group = culprit(renderer, &front, eyes, worst, bare[worst]);
        let side = ["left", "right"][worst];
        let level = if hidden[worst] > 0.55 { "error" } else { "warning" };
        let mut message = format!("{group} hair hides {:.0}% of the character's {side} eye from the front", hidden[worst] * 100.0);
        if group == "strand" {
            message += "; move that `[[hair.strand]]` away from the eye";
        }
        out.push(measured(issue(level, "bangs_cover_eyes", message, clear_hair(c, group, hidden[worst])), hidden[worst], 0.25));
    }

    // At three quarters the far eye must still read.
    for (yaw, far) in [(45.0, 1usize), (-45.0, 0)] {
        let v = view(yaw);
        let bare = eye_pixels(&renderer.draw(&v, |p| p.part != Part::Hair, false), eyes);
        let seen = eye_pixels(&renderer.draw(&v, |_| true, false), eyes);
        let near = 1 - far;
        let without_hair = bare[far] as f32 / bare[near].max(1) as f32;
        let ratio = seen[far] as f32 / bare[near].max(1) as f32;
        if ratio >= 0.30 {
            continue;
        }
        let side = ["left", "right"][far];
        let (message, change) = if without_hair < 0.34 {
            (
                format!("at 45 degrees the face itself swallows the {side} eye; bring the eyes inward"),
                vec![nudge(c, "eyes.spacing", -0.15), nudge(c, "face.width", 0.2)],
            )
        } else {
            let group = culprit(renderer, &v, eyes, far, bare[far]);
            (
                format!("at 45 degrees {group} hair hides the {side} eye"),
                clear_hair(c, group, without_hair - ratio),
            )
        };
        out.push(measured(issue("warning", "far_eye_lost", message, change), ratio, 0.30));
        break;
    }
}

/// A straight fringe should read as one mass, not a comb.
fn fringe(c: &Character, renderer: &Renderer, layout: &Layout, out: &mut Vec<Issue>) {
    if c.choice("hair.front.preset") != "blunt" || c.num("hair.front.length") < 0.4 {
        return;
    }
    let frame = renderer.draw(&view(0.0), |_| true, false);
    let (low, high) = (layout.brow_y + 0.03, 0.74);
    let (mut skin, mut all) = (0usize, 0usize);
    for p in &frame.pixels {
        if p.part.is_some() && p.at.y > low && p.at.y < high && p.at.x.abs() < 0.16 && p.at.z > 0.2 {
            all += 1;
            skin += usize::from(p.part == Some(Part::Face));
        }
    }
    let open = skin as f32 / all.max(1) as f32;
    if open > 0.18 {
        let message = format!("{:.0}% of the forehead shows through the straight fringe", open * 100.0);
        let change = vec![nudge(c, "hair.front.width", 0.06), nudge(c, "hair.front.count", 2.0)];
        out.push(measured(issue("warning", "fringe_gap", message, change), open, 0.18));
    }
}

/// Connected regions of at least `least` pixels.
fn regions(mask: &[bool], width: usize, least: usize) -> usize {
    let mut seen = vec![false; mask.len()];
    let mut count = 0;
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut stack = vec![start];
        let mut size = 0;
        while let Some(i) = stack.pop() {
            size += 1;
            let x = i % width;
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < width).then(|| i + 1),
                i.checked_sub(width),
                (i + width < mask.len()).then(|| i + width),
            ];
            for j in near.into_iter().flatten() {
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        count += usize::from(size >= least);
    }
    count
}

/// Light moving round the face must make one clean shadow, not patches.
fn shadows(c: &Character, renderer: &Renderer, layout: &Layout, out: &mut Vec<Issue>) {
    let mut worst = (0usize, 0.0f32);
    for around in [-60.0, -35.0, 0.0, 35.0, 60.0] {
        let v = View { light: (around, 20.0), ..view(0.0) };
        let frame = renderer.draw(&v, |p| p.part == Part::Face, false);
        // The middle of the face; the edges and the underside of the jaw shade as they should.
        let mask: Vec<bool> = frame
            .pixels
            .iter()
            .map(|p| {
                p.part == Some(Part::Face)
                    && p.lit < 0.5
                    && p.at.y > layout.chin_y + 0.07
                    && p.at.y < 0.72
                    && p.at.x.abs() < layout.face_w * 0.36
            })
            .collect();
        // One shadow from the far side is expected; anything more is a patch.
        let found = regions(&mask, v.width, 14);
        let patches = found.saturating_sub(usize::from(around != 0.0));
        if patches > worst.0 {
            worst = (patches, around);
        }
    }
    if worst.0 >= 1 {
        let smoothing = c.num("shading.face_smoothing");
        let (message, change) = if smoothing < 0.97 {
            ("the face breaks into shadow patches; shade it with the smooth proxy", vec![set(c, "shading.face_smoothing", 1.0)])
        } else {
            let mut change = vec![nudge(c, "shading.shift", 0.1)];
            if !head::fixed(c, "face.profile_depth") {
                change.push(nudge(c, "face.profile_depth", -0.3));
            }
            ("the face breaks into shadow patches; light more of it", change)
        };
        let message = format!("{message} (light {:.0} degrees from the front)", worst.1);
        out.push(measured(issue("warning", "shadow_islands", message, change), worst.0 as f32, 0.0));
    }
}

fn budget(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let triangles = model.triangles();
    if triangles > TRIANGLE_BUDGET {
        let change = ["hair.back.count", "hair.front.count", "hair.side.count"]
            .into_iter()
            .map(|key| nudge(c, key, -(c.num(key) * 0.3).ceil()))
            .collect();
        let message = format!("{triangles} triangles is over the budget of {TRIANGLE_BUDGET}; use fewer, wider locks");
        out.push(measured(issue("warning", "over_budget", message, change), triangles as f32, TRIANGLE_BUDGET as f32));
    }
}

fn reference(c: &Character, proportions: &[Proportion], out: &mut Vec<Issue>) {
    for p in proportions.iter().filter(|p| p.verdict != "ok") {
        let Some(Kind::Number { .. }) = find(p.param).map(|x| &x.kind) else { continue };
        let way = match p.suggest {
            Some(v) if v > p.now => format!("raise `{}`", p.param),
            Some(_) => format!("lower `{}`", p.param),
            None if head::fixed(c, p.param) => "the face template fixes this; `face.template` chooses it".into(),
            None => format!("`{}` cannot close the gap within its safe range", p.param),
        };
        let message = format!(
            "{} is {} for the reference drawings: {} against {} ({}..{}); {way}",
            p.name, p.verdict, p.model, p.reference, p.range.0, p.range.1
        );
        let change = p.suggest.map(|v| Change { param: p.param.into(), now: p.now, suggest: v }).into_iter().collect();
        out.push(measured(issue("hint", "off_reference", message, change), p.model, p.reference));
    }
}

pub fn judge(c: &Character, model: &Model) -> Verdict {
    let head = Head::new(c);
    let layout = head.layout();
    let mut issues = Vec::new();
    safe_range(c, &mut issues);
    ignored_sliders(c, &mut issues);
    ignored_body(c, &mut issues);
    layout_checks(c, &layout, &mut issues);
    color_checks(c, &mut issues);
    strand_checks(c, &head, &mut issues);
    budget(c, model, &mut issues);
    let renderer = Renderer::new(model);
    let eyes = [Eye::new(c, &layout, 1.0), Eye::new(c, &layout, -1.0)];
    eye_visibility(c, &renderer, &eyes, &mut issues);
    fringe(c, &renderer, &layout, &mut issues);
    shadows(c, &renderer, &layout, &mut issues);
    let proportions = proportions::compare(c);
    reference(c, &proportions, &mut issues);
    Verdict { issues, proportions }
}
