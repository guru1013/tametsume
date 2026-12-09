//! The judge. Each finding names the parameter to change and which way.
//!
//! `error` is something nobody would ship, `warning` something that usually looks wrong, and
//! `hint` a difference from the measured drawings that may well be intended.

use crate::head::{self, Head, Layout};
use crate::mesh::{Image, Model, Part, Primitive};
use crate::paint::{Eye, brow_line};
use crate::proportions::{self, Proportion};
use crate::registry::{Character, Kind, find};
use crate::render::{Frame, Pixel, Renderer, View, camera};
use crate::sheet;
use glam::{Vec2, vec2, vec3};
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
    "half_face_shadow",
    "floating_shadow",
    "straight_terminator",
    "faint_at_distance",
    "mouth_lost_at_distance",
    "stray_lid_marks",
    "lash_noise",
    "face_proportions",
    "jaw_corner",
    "expressions_alike",
    "weak_expression",
    "faint_in_play",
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
        if ratio >= FAR_EYE {
            continue;
        }
        let side = ["left", "right"][far];
        let (message, change) = if without_hair < 0.34 {
            // How much of the far eye the cheek hides depends on spacing, face width and the
            // eye's own size together, and not always the same way round: past some spacing,
            // moving the eyes inward shrinks the far eye faster than it uncovers it. So try
            // the candidates and advise the one that helps most.
            match far_eye_remedy(c, ratio) {
                Some((change, after)) => (
                    format!("at 45 degrees the face itself swallows the {side} eye; the change below raises it to {after:.2} of the near eye"),
                    vec![change],
                ),
                None => (
                    format!("at 45 degrees the face itself swallows the {side} eye, and no single change of spacing, face width or eye size brings it back; try a rounder cheek or larger eyes together"),
                    Vec::new(),
                ),
            }
        } else {
            let group = culprit(renderer, &v, eyes, far, bare[far]);
            (
                format!("at 45 degrees {group} hair hides the {side} eye"),
                clear_hair(c, group, without_hair - ratio),
            )
        };
        out.push(measured(issue("warning", "far_eye_lost", message, change), ratio, FAR_EYE));
        break;
    }
}

/// How much of the near eye the far one shows at three quarters, at least.
pub const FAR_EYE: f32 = 0.30;

/// The far eye's pixels against the near eye's bare pixels, the worse of the two turns.
pub fn far_eye_ratio(c: &Character) -> f32 {
    let model = crate::model::build(c);
    let renderer = Renderer::new(&model);
    let layout = Head::new(c).layout();
    let eyes = [Eye::new(c, &layout, 1.0), Eye::new(c, &layout, -1.0)];
    [(45.0, 1usize), (-45.0, 0)]
        .into_iter()
        .map(|(yaw, far)| {
            let v = view(yaw);
            let bare = eye_pixels(&renderer.draw(&v, |p| p.part != Part::Hair, false), &eyes);
            let seen = eye_pixels(&renderer.draw(&v, |_| true, false), &eyes);
            seen[far] as f32 / bare[1 - far].max(1) as f32
        })
        .fold(f32::MAX, f32::min)
}

/// The single change that brings the far eye back furthest, tried on a copy, and the ratio it
/// gives. None when nothing tried improves it.
fn far_eye_remedy(c: &Character, now: f32) -> Option<(Change, f32)> {
    let tries = [("eyes.spacing", -0.12), ("eyes.spacing", 0.12), ("face.width", 0.2), ("eyes.width", 0.02)];
    tries
        .into_iter()
        .map(|(key, by)| nudge(c, key, by))
        .filter(|change| (change.now - change.suggest).abs() > 1e-4)
        .map(|change| {
            let after = far_eye_ratio(&c.with(&change.param, change.suggest));
            (change, after)
        })
        .filter(|(_, after)| *after > now + 0.002)
        .max_by(|a, b| a.1.total_cmp(&b.1))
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

/// Where a sheet light falls on the face: degrees round from the front of the face.
fn light_from_front(view: &View) -> f32 {
    let (around, above) = (view.light.0.to_radians(), view.light.1.to_radians());
    let l = camera(view.yaw, view.pitch).transpose() * vec3(around.sin() * above.cos(), above.sin(), around.cos() * above.cos());
    l.x.atan2(l.z).to_degrees().abs()
}

/// What the face shows of shadow under one light: the share of the front of the face in
/// shadow, and the share in shadow that floats, cut off from the outline by lit skin.
pub struct FaceShadow {
    pub label: &'static str,
    pub from_front: f32,
    pub shaded: f32,
    pub floating: f32,
    /// Above the eye: the shadow's width at the brow over its width at the top of the eye.
    /// A drawn shadow narrows round the brow ridge and temple toward the outline; near 1 it
    /// runs straight up to the hairline.
    pub taper: Option<f32>,
}

/// The face under each light of the review sheet. Drawings keep a face's shadow small and
/// designed: a crescent along the far cheek and jaw that grows from the outline as the light
/// turns. Half the face shaded down a line through the nose, or a patch out in the cheek with
/// lit skin between it and the outline, reads as a rendering fault.
pub fn face_shadows(renderer: &Renderer, layout: &Layout) -> Vec<FaceShadow> {
    let mut out = Vec::new();
    for (light, yaw, label) in sheet::LIGHTS {
        let v = View { light, ..view(yaw) };
        let frame = renderer.draw(&v, |p| p.part == Part::Face && p.group == "head", false);
        // The front of the face between the brows and the jaw; the underside of the jaw shades
        // as it should.
        let front = |p: &Pixel| {
            p.part == Some(Part::Face) && p.at.z > 0.12 && p.at.y > layout.chin_y + 0.07 && p.at.y < layout.eye_y + 0.10
        };
        let (mut all, mut shaded, mut floating) = (0usize, 0usize, 0usize);
        let (low, high) = (layout.eye_y + layout.eye_h * 0.5, layout.brow_y + 0.05);
        let mut band: Vec<(f32, usize)> = Vec::new();
        for row in frame.pixels.chunks(v.width) {
            let upper: Vec<&Pixel> =
                row.iter().filter(|p| p.part == Some(Part::Face) && p.at.z > 0.0 && p.at.y > low && p.at.y < high).collect();
            if upper.len() > 10 {
                let y = upper.iter().map(|p| p.at.y).sum::<f32>() / upper.len() as f32;
                band.push((y, upper.iter().filter(|p| p.lit < 0.5).count()));
            }
            let face: Vec<&Pixel> = row.iter().filter(|p| p.part == Some(Part::Face)).collect();
            // Lit skin that cuts a shadow off from the outline. The side of the skull behind
            // the face does not count.
            let cuts = |p: &&Pixel| p.lit >= 0.5 && p.at.z > 0.05;
            for (i, p) in face.iter().enumerate() {
                if !front(p) {
                    continue;
                }
                all += 1;
                if p.lit < 0.5 {
                    shaded += 1;
                    let reached = !face[..i].iter().any(cuts) || !face[i + 1..].iter().any(cuts);
                    floating += usize::from(!reached);
                }
            }
        }
        let all = all.max(1) as f32;
        let mean = |from: f32, to: f32| {
            let rows: Vec<f32> = band
                .iter()
                .filter(|(y, _)| (*y - low) / (high - low) >= from && (*y - low) / (high - low) < to)
                .map(|(_, w)| *w as f32)
                .collect();
            rows.iter().sum::<f32>() / rows.len().max(1) as f32
        };
        let (bottom, top) = (mean(0.0, 0.3), mean(0.7, 1.0));
        let taper = (bottom >= 3.0).then(|| top / bottom);
        out.push(FaceShadow {
            label,
            from_front: light_from_front(&v),
            shaded: shaded as f32 / all,
            floating: floating as f32 / all,
            taper,
        });
    }
    out
}

/// Light from within this many degrees of the front of the face must leave most of it lit.
const HALF_FACE_LIGHT: f32 = 75.0;
const HALF_FACE_SHARE: f32 = 0.3;
const FLOATING_SHARE: f32 = 0.02;

/// Shaded width at the top of the band above the eye over its width at the bottom.
const STRAIGHT_TAPER: f32 = 1.0;

fn designed_shadow(c: &Character, renderer: &Renderer, layout: &Layout, out: &mut Vec<Issue>) {
    let found = face_shadows(renderer, layout);
    let half = found
        .iter()
        .filter(|s| s.from_front <= HALF_FACE_LIGHT)
        .max_by(|a, b| a.shaded.total_cmp(&b.shaded));
    if let Some(s) = half.filter(|s| s.shaded > HALF_FACE_SHARE) {
        let message = format!(
            "under {} ({:.0} degrees from the front of the face) {:.0}% of the face is in shadow; a drawn face keeps a \
             crescent along the far cheek, not half the face",
            s.label.to_lowercase(),
            s.from_front,
            s.shaded * 100.0
        );
        let change = vec![nudge(c, "shading.shift", 0.15), set(c, "shading.face_smoothing", 1.0)];
        out.push(measured(issue("warning", "half_face_shadow", message, change), s.shaded, HALF_FACE_SHARE));
    }
    let worst = found.iter().max_by(|a, b| a.floating.total_cmp(&b.floating));
    if let Some(s) = worst.filter(|s| s.floating > FLOATING_SHARE) {
        let message = format!(
            "under {} {:.1}% of the face is a shadow patch with lit skin between it and the outline",
            s.label.to_lowercase(),
            s.floating * 100.0
        );
        let change = vec![set(c, "shading.face_smoothing", 1.0)];
        out.push(measured(issue("warning", "floating_shadow", message, change), s.floating, FLOATING_SHARE));
    }
    // Above the eye the shadow edge should curve out round the brow and temple: the shaded
    // width there narrows going up. A shadow as wide or wider at the hairline is a straight
    // vertical edge, which reads as a cylinder.
    let straight = found.iter().filter_map(|s| s.taper.map(|t| (s, t))).max_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((s, taper)) = straight.filter(|(_, t)| *t > STRAIGHT_TAPER) {
        let message = format!(
            "under {} the shadow above the eye is {:.2} times as wide at the hairline as at the brow; it runs straight up              instead of curving round the temple",
            s.label.to_lowercase(),
            taper
        );
        let change = vec![set(c, "shading.face_smoothing", 1.0)];
        out.push(measured(issue("warning", "straight_terminator", message, change), taper, STRAIGHT_TAPER));
    }
}

/// How well a feature stands out of the skin in one game-distance thumbnail: lightness (L*) of
/// the skin around it less the darkest pixel of the feature.
pub struct Distant {
    pub size: usize,
    pub eyes: f32,
    pub nose: f32,
    pub mouth: f32,
    pub brows: f32,
    /// Mean contrast over the pixels of the eyes: whether they read as a mark or a speck.
    pub eye_mass: f32,
}

pub fn at_distance(c: &Character, renderer: &Renderer, layout: &Layout) -> Vec<Distant> {
    let eyes = [Eye::new(c, layout, 1.0), Eye::new(c, layout, -1.0)];
    let half = crate::paint::mouth_half(c);
    let brows: Vec<Vec2> = [1.0, -1.0].into_iter().flat_map(|side| brow_line(c, layout, side)).collect();
    let feature = |p: &Pixel| -> Option<usize> {
        if p.part != Some(Part::Face) || p.at.z < 0.1 {
            return None;
        }
        let q = vec2(p.at.x, p.at.y);
        // The opening and the lash over it.
        if eyes.iter().any(|e| e.contains(q) || e.contains(q - vec2(0.0, e.lash_width(c)))) {
            return Some(0);
        }
        if q.x.abs() < 0.035 && q.y > layout.nose_y - 0.02 && q.y < layout.nose_y + 0.035 {
            return Some(1);
        }
        if q.x.abs() < half && (q.y - layout.mouth_y).abs() < 0.02 {
            return Some(2);
        }
        if brows.iter().any(|b| b.distance_squared(q) < 0.006 * 0.006) {
            return Some(3);
        }
        None
    };
    let mut out = Vec::new();
    for size in sheet::DISTANT {
        let v = sheet::distant_view(size);
        let big = View { width: v.width * 3, height: v.height * 3, ..v };
        let frame = renderer.draw(&big, |_| true, true);
        let (mut darkest, mut skin, mut eye_sum) = ([f32::MAX; 4], Vec::new(), Vec::new());
        for y in 0..v.height {
            for x in 0..v.width {
                let mut sum = [0u32; 3];
                let mut count = [0usize; 5];
                for dy in 0..3 {
                    for dx in 0..3 {
                        let (bx, by) = (x * 3 + dx, y * 3 + dy);
                        let color = frame.image.get(bx, by);
                        for k in 0..3 {
                            sum[k] += color[k] as u32;
                        }
                        let p = &frame.pixels[by * big.width + bx];
                        match feature(p) {
                            Some(f) => count[f] += 1,
                            None if p.part == Some(Part::Face)
                                && p.at.z > 0.15
                                && p.at.y > layout.mouth_y + 0.03
                                && p.at.y < layout.eye_y - layout.eye_h
                                && p.at.x.abs() > 0.05 =>
                            {
                                count[4] += 1
                            }
                            None => {}
                        }
                    }
                }
                let light = lab(sum.map(|s| ((s + 4) / 9) as u8))[0];
                if count[0] >= 3 {
                    eye_sum.push(light);
                }
                for f in 0..4 {
                    if count[f] >= 3 {
                        darkest[f] = darkest[f].min(light);
                    }
                }
                if count[4] == 9 {
                    skin.push(light);
                }
            }
        }
        skin.sort_by(f32::total_cmp);
        let ground = skin.get(skin.len() / 2).copied().unwrap_or(0.0);
        let contrast = |d: f32| if d == f32::MAX { 0.0 } else { (ground - d).max(0.0) };
        out.push(Distant { size, eyes: contrast(darkest[0]), nose: contrast(darkest[1]), mouth: contrast(darkest[2]), brows: contrast(darkest[3]),
            eye_mass: eye_sum.iter().map(|l| (ground - l).max(0.0)).sum::<f32>() / eye_sum.len().max(1) as f32,
        });
    }
    out
}

/// Least contrast (L*) for each feature: the darkest pixel of the eyes in every thumbnail and
/// of the nose and mouth in the largest, where a player still looks at the face; and in the
/// smallest, the eyes on average (opening and lash), or they shrink to a pale speck.
const EYES_AT_DISTANCE: f32 = 40.0;
const EYE_MASS_SMALLEST: f32 = 24.0;
const NOSE_AT_DISTANCE: f32 = 10.0;
const MOUTH_AT_DISTANCE: f32 = 14.0;

fn distance_reading(c: &Character, renderer: &Renderer, layout: &Layout, out: &mut Vec<Issue>) {
    let found = at_distance(c, renderer, layout);
    let mut faint: Vec<(String, f32, f32)> = Vec::new();
    for d in &found {
        if d.eyes < EYES_AT_DISTANCE {
            faint.push((format!("the eyes at {} pixels", d.size), d.eyes, EYES_AT_DISTANCE));
        }
    }
    if let Some(d) = found.last().filter(|d| d.eye_mass < EYE_MASS_SMALLEST) {
        faint.push((format!("the eyes as a whole at {} pixels", d.size), d.eye_mass, EYE_MASS_SMALLEST));
    }
    if let Some(d) = found.first() {
        if d.nose < NOSE_AT_DISTANCE {
            faint.push((format!("the nose at {} pixels", d.size), d.nose, NOSE_AT_DISTANCE));
        }
        if d.mouth < MOUTH_AT_DISTANCE {
            faint.push((format!("the mouth at {} pixels", d.size), d.mouth, MOUTH_AT_DISTANCE));
        }
    }
    let Some(worst) = faint.iter().max_by(|a, b| (a.2 - a.1).total_cmp(&(b.2 - b.1))) else { return };
    let names: Vec<&str> = faint.iter().map(|f| f.0.as_str()).collect();
    let mut message = format!("at game distance these barely stand out of the skin: {}", names.join(", "));
    if faint.iter().any(|f| f.0.starts_with("the eyes")) {
        message += "; darken `eyes.lash.color` and `eyes.iris.top_color`, or raise `eyes.lash.thickness`";
    }
    out.push(measured(issue("warning", "faint_at_distance", message, Vec::new()), worst.1, worst.2));
}

/// An open mouth in the smallest game-distance thumbnail: how many pixels of it show, and how
/// much darker than the skin (L*) it is on average.
pub struct OpenMouth {
    pub name: String,
    pub open: f32,
    pub pixels: f32,
    pub contrast: f32,
}

pub fn open_mouths(c: &Character, model: &Model) -> Vec<OpenMouth> {
    let layout = Head::new(c).layout();
    let size = *sheet::DISTANT.last().expect("a thumbnail size");
    let v = sheet::distant_view(size);
    let big = View { width: v.width * 3, height: v.height * 3, ..v };
    let mut out = Vec::new();
    for (name, parts) in crate::expressions::of(c) {
        let open = parts.get("mouth_open").copied().unwrap_or(0.0);
        if open < 0.4 {
            continue;
        }
        let Some(worn) = sheet::wearing(model, &name) else { continue };
        let frame = Renderer::new(&worn).draw(&big, |_| true, true);
        let (mut count, mut sum, mut skin) = (0usize, 0.0f32, Vec::new());
        for (i, p) in frame.pixels.iter().enumerate() {
            let light = || lab(frame.image.get(i % big.width, i / big.width))[0];
            // The mouth piece also draws strokes and iris rings round the eyes: the mouth only.
            if p.part == Some(Part::Face) && p.group == "mouth" && (p.at.y - layout.mouth_y).abs() < 0.08 {
                count += 1;
                sum += light();
            } else if p.part == Some(Part::Face)
                && p.group == "head"
                && p.at.z > 0.15
                && (p.at.y - layout.nose_y).abs() < 0.02
                && p.at.x.abs() > 0.05
            {
                skin.push(light());
            }
        }
        skin.sort_by(f32::total_cmp);
        let ground = skin.get(skin.len() / 2).copied().unwrap_or(0.0);
        let contrast = if count == 0 { 0.0 } else { (ground - sum / count as f32).max(0.0) };
        out.push(OpenMouth { name, open, pixels: count as f32 / 9.0, contrast });
    }
    out
}

/// An open mouth must still read as an opening in the smallest thumbnail: a few pixels, dark.
const OPEN_MOUTH_PIXELS: f32 = 2.0;
const OPEN_MOUTH_CONTRAST: f32 = 30.0;

fn mouths_at_distance(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let found = open_mouths(c, model);
    let lost: Vec<&OpenMouth> =
        found.iter().filter(|m| m.pixels < OPEN_MOUTH_PIXELS || m.contrast < OPEN_MOUTH_CONTRAST).collect();
    let Some(worst) = lost.iter().min_by(|a, b| a.pixels.total_cmp(&b.pixels)) else { return };
    let names: Vec<&str> = lost.iter().map(|m| m.name.as_str()).collect();
    let message = format!(
        "in the {}-pixel thumbnail the open mouth of {} shows as {:.1} pixels, {:.0} darker than the skin; it reads as \
         shut. Open it further in `[expressions]` or widen `mouth.width`",
        sheet::DISTANT.last().copied().unwrap_or(0),
        names.join(", "),
        worst.pixels,
        worst.contrast
    );
    let change = vec![nudge(c, "mouth.width", 0.3)];
    out.push(measured(issue("warning", "mouth_lost_at_distance", message, change), worst.pixels, OPEN_MOUTH_PIXELS));
}

/// A closed eye: how much of the skin between the closed lid and the brow is marked dark, as
/// when lash or crease texture is left behind and stretched as the lid comes down.
pub struct ClosedLid {
    pub name: String,
    /// Share of the skin pixels there more than `STRAY_DARKER` L* below the skin around them.
    pub stray: f32,
}

const STRAY_DARKER: f32 = 18.0;
pub const STRAY_SHARE: f32 = 0.02;

/// For each expression that shuts the eyes, the pixels near the eyes that still show the eye's
/// white: near-white, colourless, and lighter than any skin. A sliver left at a corner under
/// the closed lash reads as an eye peeking open.
pub fn closed_white(c: &Character, model: &Model) -> Vec<(String, usize)> {
    let layout = Head::new(c).layout();
    let view = View {
        target: vec3(0.0, layout.eye_y + 0.015, 0.33),
        half: 0.17,
        ..View::face(0.0, 766, 218)
    };
    let mut out = Vec::new();
    for (name, parts) in crate::expressions::of(c) {
        if parts.get("eye_close").copied().unwrap_or(0.0) < 0.9 {
            continue;
        }
        let Some(worn) = sheet::wearing(model, &name) else { continue };
        let frame = Renderer::new(&worn).draw(&view, |_| true, false);
        let mut white = 0;
        for (i, p) in frame.pixels.iter().enumerate() {
            if p.part != Some(Part::Face) || p.group != "head" {
                continue;
            }
            if (p.at.x.abs() - layout.eye_x).abs() > layout.eye_w * 0.8 || (p.at.y - layout.eye_y).abs() > layout.eye_h * 1.2 {
                continue;
            }
            let [l, a, b] = lab(frame.image.get(i % view.width, i / view.width));
            white += usize::from(l > 90.0 && a.hypot(b) < 6.5);
        }
        out.push((name, white));
    }
    out
}

/// For each expression at part weight, the pixels where the strokes the mouth piece draws
/// (a squeezed eye's lower stroke, the lid line, creases) lie over an eye that is still open
/// there: an in-between frame with a stroke across the iris reads as broken.
pub fn strokes_over_open_eyes(c: &Character, model: &Model) -> Vec<(String, f32, usize)> {
    let mut out = Vec::new();
    for e in &model.expressions {
        for weight in [0.3, 0.6] {
            out.push((e.name.clone(), weight, strokes_over_eyes(c, &sheet::worn_at(model, e, weight))));
        }
    }
    out
}

/// The pixels where the strokes the mouth piece draws lie over an eye still open, in one
/// worn model (see `strokes_over_open_eyes`).
pub fn strokes_over_eyes(c: &Character, worn: &Model) -> usize {
    let layout = Head::new(c).layout();
    let eyes = [1.0, -1.0].map(|side| crate::paint::Eye::new(c, &layout, side));
    let view = View {
        target: vec3(0.0, layout.eye_y + 0.015, 0.33),
        half: 0.17,
        ..View::face(0.0, 766, 218)
    };
    let size = crate::head::FACE_MAX - crate::head::FACE_MIN;
    let renderer = Renderer::new(worn);
    let with = renderer.draw(&view, |_| true, false);
    let without = renderer.draw(&view, |p| p.group != "mouth", false);
    let mut over = 0;
    for (a, b) in with.pixels.iter().zip(&without.pixels) {
        // The strokes only: not the mouth, nor the line along a closing lid.
        let stroke = a.group == "mouth" && (a.uv.x - crate::expressions::LASH_U).abs() < 0.01 && (a.uv.y - crate::expressions::STROKE_V).abs() < 0.05 && (a.at.y - layout.mouth_y).abs() > 0.06;
        if !stroke || b.group != "head" {
            continue;
        }
        let at = glam::vec2(crate::head::FACE_MIN.x + b.uv.x * size.x, crate::head::FACE_MAX.y - b.uv.y * size.y);
        over += usize::from(eyes.iter().any(|eye| eye.contains(at)));
    }
    over
}

/// A one-second change of expression as a game plays it, 30 frames a second: neutral, into
/// angry, across into stretch_hit, back to neutral, each change eased. Per frame the weight of
/// each expression in it.
pub fn expression_clip() -> Vec<Vec<(&'static str, f32)>> {
    let ease = |a: f32, b: f32, t: f32| crate::curve::smooth(a, b, t);
    (0..30)
        .map(|f| {
            let t = f as f32 / 29.0;
            let angry = ease(0.1, 0.25, t) * (1.0 - ease(0.45, 0.55, t));
            let stretch = ease(0.45, 0.55, t) * (1.0 - ease(0.7, 0.9, t));
            vec![("angry", angry), ("stretch_hit", stretch)]
        })
        .collect()
}

/// The clip worn frame by frame.
pub fn clip_models(model: &Model, clip: &[Vec<(&str, f32)>]) -> Vec<Model> {
    clip.iter()
        .map(|frame| {
            let mix: Vec<(&crate::expressions::Expression, f32)> = frame
                .iter()
                .filter_map(|(name, w)| model.expressions.iter().find(|e| e.name == *name).map(|e| (e, *w)))
                .filter(|(_, w)| *w > 0.0)
                .collect();
            sheet::worn_mix(model, &mix)
        })
        .collect()
}

/// Each frame of the clip at game size (`GAME_FACE_PX`), as `game_size` draws it.
pub fn clip_at_game_size(c: &Character, models: &[Model]) -> Vec<Image> {
    const SUPER: usize = 4;
    const SIDE: usize = 64;
    let layout = Head::new(c).layout();
    let span = layout.brow_y + 0.04 - (layout.chin_y - 0.03);
    let big = SIDE * SUPER;
    let view = View { half: SIDE as f32 * span / (2.0 * GAME_FACE_PX), ..sheet::expression_view(c, 0.0, big, big) };
    models
        .iter()
        .map(|m| {
            let frame = Renderer::new(m).draw(&view, |_| true, true);
            let mut out = Image::new(SIDE, SIDE, [0, 0, 0]);
            for y in 0..SIDE {
                for x in 0..SIDE {
                    let mut sum = [0.0f32; 3];
                    for dy in 0..SUPER {
                        for dx in 0..SUPER {
                            let p = frame.image.get(x * SUPER + dx, y * SUPER + dy);
                            for k in 0..3 {
                                sum[k] += p[k] as f32;
                            }
                        }
                    }
                    out.put(x, y, sum.map(|v| (v / (SUPER * SUPER) as f32).round() as u8));
                }
            }
            out
        })
        .collect()
}

/// How many pixels of a game-size frame change plainly from the one before.
pub fn frame_changes(frames: &[Image]) -> Vec<usize> {
    frames
        .windows(2)
        .map(|w| {
            (0..w[0].width * w[0].height)
                .filter(|&k| {
                    let (p, q) = (lab(w[0].get(k % w[0].width, k / w[0].width)), lab(w[1].get(k % w[1].width, k / w[1].width)));
                    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt() > GAME_CHANGE
                })
                .count()
        })
        .collect()
}

/// The frames of a clip that jump on their own: a game-size change from the frame before over
/// `POP` times the larger of the changes either side of it, and at least `POP_MIN` pixels. A
/// stroke that flips, folds or appears for one frame shows as such a spike in a smooth ease.
pub fn clip_pops(changes: &[usize]) -> Vec<usize> {
    const POP: f32 = 2.5;
    const POP_MIN: usize = 40;
    (0..changes.len())
        .filter(|&k| {
            let before = if k > 0 { changes[k - 1] } else { 0 };
            let after = changes.get(k + 1).copied().unwrap_or(0);
            changes[k] >= POP_MIN && changes[k] as f32 > POP * before.max(after).max(1) as f32
        })
        .map(|k| k + 1)
        .collect()
}

/// For each expression, how much more of the screen the upper lash covers than at rest: the
/// dark pixels drawn from the lash's part of the face over those at rest. A lash stretched by a
/// brow or lid pulling on it draws as a thick dark clump.
pub fn lash_spread(c: &Character, model: &Model) -> Vec<(String, f32)> {
    let layout = Head::new(c).layout();
    let eyes = [1.0, -1.0].map(|side| crate::paint::Eye::new(c, &layout, side));
    let view = View {
        target: vec3(0.0, layout.eye_y + 0.015, 0.33),
        half: 0.17,
        ..View::face(0.0, 766, 218)
    };
    let size = crate::head::FACE_MAX - crate::head::FACE_MIN;
    let count = |frame: &Frame| {
        frame
            .pixels
            .iter()
            .enumerate()
            .filter(|(k, p)| {
                if p.group != "head" || lab(frame.image.get(k % view.width, k / view.width))[0] > 30.0 {
                    return false;
                }
                let at = glam::vec2(crate::head::FACE_MIN.x + p.uv.x * size.x, crate::head::FACE_MAX.y - p.uv.y * size.y);
                eyes.iter().any(|eye| {
                    (at.x - eye.centre.x).abs() < eye.width * 0.5
                        && at.y > eye.iris_centre.y + eye.iris_radius.y * 0.5
                        && at.y < eye.centre.y + eye.height * 0.5 + 0.05
                        && !eye.contains(at)
                })
            })
            .count()
    };
    let rest = count(&Renderer::new(model).draw(&view, |_| true, false)).max(1) as f32;
    model
        .expressions
        .iter()
        .filter(|e| !e.shuts_eyes)
        .map(|e| (e.name.clone(), count(&Renderer::new(&sheet::worn(model, e)).draw(&view, |_| true, false)) as f32 / rest))
        .collect()
}

pub fn closed_lids(c: &Character, model: &Model) -> Vec<ClosedLid> {
    let layout = Head::new(c).layout();
    let view = View {
        target: vec3(0.0, layout.eye_y + 0.015, 0.33),
        half: 0.17,
        ..View::face(0.0, 766, 218)
    };
    let weight = crate::paint::brow_weight(c);
    let brows = [brow_line(c, &layout, -1.0), brow_line(c, &layout, 1.0)];
    // The bottom edge of the brow over `x`, at rest.
    let under_brow = |x: f32| -> Option<f32> {
        let line = brows.iter().find(|l| l[0].x.signum() == x.signum())?;
        let (low, high) = line.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
        if x < low || x > high {
            return None;
        }
        let near = line.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs()))?;
        Some(near.y - weight * 0.8)
    };
    let mut out = Vec::new();
    for (name, parts) in crate::expressions::of(c) {
        if parts.get("eye_close").copied().unwrap_or(0.0) < 0.9 {
            continue;
        }
        let Some(worn) = sheet::wearing(model, &name) else { continue };
        let frame = Renderer::new(&worn).draw(&view, |_| true, true);
        let (w, h) = (view.width, view.height);
        let at = |x: usize, y: usize| {
            let [l, a, b] = lab(frame.image.get(x, y));
            (&frame.pixels[y * w + x], l, a.hypot(b))
        };
        let skin = |p: &Pixel| p.part == Some(Part::Face) && p.group == "head";
        // How far the texture moves down one pixel: small where the lid has stretched it.
        let step = |x: usize, y: usize| -> Option<f32> {
            let (a, b) = (&frame.pixels[y * w + x], &frame.pixels[(y + 1).min(h - 1) * w + x]);
            (y + 1 < h && skin(a) && skin(b)).then(|| (a.uv.y - b.uv.y).abs())
        };
        let mut steps: Vec<f32> = (0..h).flat_map(|y| (0..w).filter_map(move |x| step(x, y))).collect();
        if steps.is_empty() {
            continue;
        }
        steps.sort_by(f32::total_cmp);
        let usual = steps[steps.len() / 2];
        // Skin between eye and brow, column by column, above the closed lash line by a few
        // pixels: (lightness, stretched).
        let mut region = Vec::new();
        for x in 0..w {
            let mut column = Vec::new();
            let mut lash = None;
            for y in 0..h {
                let (p, l, chroma) = at(x, y);
                if !skin(p) {
                    continue;
                }
                let Some(top) = under_brow(p.at.x) else { continue };
                if (p.at.x.abs() - layout.eye_x).abs() > layout.eye_w * 0.4 || p.at.y > top - 0.006 {
                    continue;
                }
                if l < 35.0 {
                    lash.get_or_insert(y);
                } else if lash.is_none() {
                    let stretched = step(x, y).is_some_and(|s| s < usual * 0.4);
                    column.push((y, l, chroma, stretched));
                }
            }
            let Some(lash) = lash else { continue };
            region.extend(column.into_iter().filter(|(y, ..)| *y + 3 < lash).map(|(_, l, c, s)| (l, c, s)));
        }
        if region.len() < 20 {
            continue;
        }
        let mut sorted: Vec<f32> = region.iter().map(|r| r.0).collect();
        sorted.sort_by(f32::total_cmp);
        let ground = sorted[sorted.len() * 3 / 4];
        // The tint of the lit skin there.
        let mut tints: Vec<f32> = region.iter().filter(|r| r.0 > ground - 4.0).map(|r| r.1).collect();
        tints.sort_by(f32::total_cmp);
        let tint = tints[tints.len() / 2];
        // Dark marks the closing lid has stretched: smeared lash ink and crease. Marks drawn for
        // the closed eye are not stretched; painted shade over the lid is far more saturated
        // than the skin (twice, on the default face), lash ink mixed into skin is not.
        let dark = region
            .iter()
            .filter(|(l, chroma, stretched)| *stretched && *l < ground - STRAY_DARKER && *chroma < tint * 1.5)
            .count();
        out.push(ClosedLid { name, stray: dark as f32 / region.len() as f32 });
    }
    out
}

/// A closed eye's lash, as drawn: how much of its ink is hair-fine strokes (two pixels or less
/// across in the eye close-up) rather than the few bold tapered strokes a closed eye is drawn
/// with. Loose hairs and hooks left at the corners read as scratches at game size.
pub struct LashNoise {
    pub name: String,
    pub share: f32,
}

pub const LASH_NOISE: f32 = 0.04;

pub fn lash_noise(c: &Character, model: &Model) -> Vec<LashNoise> {
    let layout = Head::new(c).layout();
    // One eye at a time, about 240 pixels across.
    let view = |side: f32| View {
        target: vec3(side * layout.eye_x, layout.eye_y, 0.33),
        half: layout.eye_w * 0.42,
        ..View::face(0.0, 440, 200)
    };
    let mut out = Vec::new();
    for (name, parts) in crate::expressions::of(c) {
        if parts.get("eye_close").copied().unwrap_or(0.0) < 0.9 {
            continue;
        }
        let Some(worn) = sheet::wearing(model, &name) else { continue };
        let renderer = Renderer::new(&worn);
        let (mut ink, mut fine) = (0usize, 0usize);
        for side in [-1.0f32, 1.0] {
        let view = view(side);
        let frame = renderer.draw(&view, |_| true, true);
        let (w, h) = (view.width, view.height);
        let near = |p: &Pixel| {
            p.part == Some(Part::Face)
                && p.group == "head"
                && (p.at.x.abs() - layout.eye_x).abs() < layout.eye_w * 0.85
                && (p.at.y - layout.eye_y).abs() < layout.eye_h * 1.1
        };
        let light = |i: usize| lab(frame.image.get(i % w, i / w))[0];
        let mut skin: Vec<f32> = (0..w * h).filter(|&i| near(&frame.pixels[i])).map(light).collect();
        if skin.len() < 50 {
            continue;
        }
        skin.sort_by(f32::total_cmp);
        let ground = skin[skin.len() * 3 / 4];
        let dark: Vec<bool> = (0..w * h).map(|i| near(&frame.pixels[i]) && light(i) < ground - 40.0).collect();
        // Length of the dark run through (x, y) along (dx, dy), up to 4 each way.
        let run = |x: usize, y: usize, dx: i32, dy: i32| {
            let mut n = 1;
            for sign in [-1, 1] {
                for k in 1..=4 {
                    let (px, py) = (x as i32 + sign * k * dx, y as i32 + sign * k * dy);
                    if px < 0 || py < 0 || px >= w as i32 || py >= h as i32 || !dark[py as usize * w + px as usize] {
                        break;
                    }
                    n += 1;
                }
            }
            n
        };
        // Across a stroke is its narrowest direction of four.
        let across: Vec<i32> = (0..w * h)
            .map(|i| {
                if !dark[i] {
                    return 0;
                }
                let (x, y) = (i % w, i / w);
                [(1, 0), (0, 1), (1, 1), (1, -1)].iter().map(|&(dx, dy)| run(x, y, dx, dy)).min().unwrap_or(0)
            })
            .collect();
        // A fine pixel counts when no bold ink is within a few pixels: a loose hair or hook,
        // not the tapering end or the soft edge of a bold stroke.
        const NEAR: i32 = 4;
        let bold_near = |x: usize, y: usize| {
            (-NEAR..=NEAR).any(|dy| {
                (-NEAR..=NEAR).any(|dx| {
                    let (px, py) = (x as i32 + dx, y as i32 + dy);
                    px >= 0 && py >= 0 && px < w as i32 && py < h as i32 && across[py as usize * w + px as usize] >= 4
                })
            })
        };
        for y in 0..h {
            for x in 0..w {
                let a = across[y * w + x];
                if a == 0 {
                    continue;
                }
                ink += 1;
                if a <= 2 && !bold_near(x, y) {
                    fine += 1;
                }
            }
        }
        }
        if ink > 0 {
            out.push(LashNoise { name, share: fine as f32 / ink as f32 });
        }
    }
    out
}

/// The front outline of the face below the eyes.
#[derive(Debug, Clone)]
pub struct Jaw {
    /// The sharpest bend of the outline between the widest point of the cheek and the chin,
    /// in degrees between neighbouring samples 6% of the eye-to-chin height apart, worse side.
    pub turn_deg: f32,
    /// Where that bend is, from the eyes (0) to the chin (1).
    pub turn_at: f32,
    /// Width at the mouth over the widest cheek width.
    pub jaw: f32,
    /// Width 15% of the eye-to-chin height above the chin over the widest cheek width.
    pub chin: f32,
    /// The outline's direction at each sample, degrees from straight down, inward positive.
    pub directions: Vec<f32>,
    /// Half width over half the cheek width, every 2% from the eyes (0) to the chin (1).
    pub profile: Vec<(f32, f32)>,
    /// Eye-to-chin height over the cheek width.
    pub length: f32,
    /// Width at the mouth over the eye-to-chin height: what makes a jaw read square.
    pub jaw_e: f32,
    /// The outline's direction just above the chin, degrees from straight down: a broad,
    /// round chin runs nearly flat (high), a pointed one steeper.
    pub chin_deg: f32,
}

/// The female front references in `reports/anime-refs`, traced by hand: jaw at the mouth 1.03
/// and 1.09 of the eye-to-chin height (the faces as built were 1.10 to 1.25 and read as an
/// inverted pentagon), outline 58 to 59 degrees from straight down just above the chin. Their
/// outline turns about as sharply as the built faces' at the jaw: what reads as a corner is
/// the jaw's width for the face's length, not the bend.
pub const JAW_WIDTH: f32 = 1.10;

pub fn jaw(c: &Character, model: &Model) -> Option<Jaw> {
    let layout = Head::new(c).layout();
    let view = View { target: vec3(0.0, (layout.eye_y + layout.chin_y) / 2.0, 0.0), half: 0.36, ..View::face(0.0, 800, 800) };
    let frame = Renderer::new(model).draw(&view, |p| p.part == Part::Face && p.group == "head", false);
    let (w, h) = (view.width, view.height);
    let face = |x: usize, y: usize| {
        let p = &frame.pixels[y * w + x];
        p.part == Some(Part::Face) && p.group == "head"
    };
    // Each row's outline, and the height on the head it shows.
    let rows: Vec<Option<(f32, f32, f32)>> = (0..h)
        .map(|y| {
            let left = (0..w).find(|&x| face(x, y))?;
            let right = (0..w).rev().find(|&x| face(x, y))?;
            let middle = &frame.pixels[y * w + (left + right) / 2];
            Some((left as f32, right as f32, middle.at.y))
        })
        .collect();
    let row_at = |height: f32| rows.iter().position(|r| r.is_some_and(|r| r.2 <= height));
    let eye = row_at(layout.eye_y)?;
    let mouth = row_at(layout.mouth_y)?;
    let chin = rows.iter().rposition(|r| r.is_some())?;
    let span = (chin - eye) as f32;
    let width = |y: usize| rows[y].map_or(0.0, |r| r.1 - r.0);
    let cheek_row = (eye..mouth).max_by(|a, b| width(*a).total_cmp(&width(*b)))?;
    let cheek = width(cheek_row);
    let step = 0.06 * span;
    let mut samples = Vec::new();
    let mut y = cheek_row as f32;
    while y < chin as f32 - 0.1 * span {
        samples.push(y.round() as usize);
        y += step;
    }
    let (mut turn, mut turn_row, mut directions) = (0.0f32, cheek_row, Vec::new());
    for side in [0, 1] {
        let x = |y: usize| rows[y].map_or(0.0, |r| if side == 0 { r.0 } else { w as f32 - r.1 });
        let dirs: Vec<f32> = samples.windows(2).map(|p| (x(p[1]) - x(p[0])).atan2((p[1] - p[0]) as f32).to_degrees()).collect();
        for (k, d) in dirs.windows(2).enumerate() {
            if (d[1] - d[0]).abs() > turn {
                turn = (d[1] - d[0]).abs();
                turn_row = samples[k + 1];
            }
        }
        if side == 0 {
            directions = dirs;
        }
    }
    let centre = rows[cheek_row].map_or(0.0, |r| (r.0 + r.1) / 2.0);
    let profile = (0..=50)
        .filter_map(|k| {
            let t = k as f32 / 50.0;
            let y = (eye as f32 + t * span).round() as usize;
            rows[y.min(h - 1)].map(|r| (t, (centre - r.0).max(r.1 - centre) / (cheek / 2.0)))
        })
        .collect();
    let edge = |t: f32| {
        let y = ((eye as f32 + t * span).round() as usize).min(h - 1);
        rows[y].map_or(0.0, |r| (r.1 - r.0) / 2.0)
    };
    let chin_deg = (edge(0.86) - edge(0.97)).atan2(0.11 * span).to_degrees();
    Some(Jaw {
        jaw_e: width(mouth) / span,
        chin_deg,
        length: span / cheek,
        profile,
        turn_deg: turn,
        turn_at: (turn_row - eye) as f32 / span,
        jaw: width(mouth) / cheek,
        chin: width((chin as f32 - 0.15 * span) as usize) / cheek,
        directions,
    })
}

/// The expressions that must be told apart at a glance, with the resting face.
pub const DISTINCT: &[&str] = &["neutral", "happy", "angry", "sad", "relaxed", "surprised", "blink", "squash_hit", "stretch_hit"];

/// How different two expressions look: the share of the eye-and-brow and of the mouth region
/// whose colour changes plainly between the two renders.
pub struct Alike {
    pub a: String,
    pub b: String,
    pub eyes: f32,
    pub mouth: f32,
    pub distance: f32,
    pub floor: f32,
}

/// Any two of `DISTINCT` must differ by this much: the share of the eye-and-brow region
/// (weighted 0.65) and of the mouth region (0.35) whose colour plainly changes. Surprised and
/// stretch_hit were once the same face with the head stretched (not counted) and measured 0.063
/// to 0.083; they are now told apart on purpose and have their own floor below.
pub const DISTINCT_FLOOR: f32 = 0.06;
/// Pairs that are easily confused and must stay far apart. With both eyes shut the old relaxed,
/// blink and squash_hit measured 0.063 to 0.103 apart and read as one sleeping face; a faint
/// angry measured 0.119 and 0.123 from the resting face, against 0.139 to 0.142. Surprised (a
/// small round mouth, the iris a little smaller) and stretch_hit (a yell, pinpoint irises) were
/// 0.063 to 0.083 apart when they were one face.
pub const FAR_APART: &[(&str, &str, f32)] = &[
    ("relaxed", "blink", 0.11),
    ("squash_hit", "blink", 0.12),
    ("squash_hit", "relaxed", 0.12),
    ("angry", "neutral", 0.13),
    ("surprised", "stretch_hit", 0.10),
];

fn expressions_alike(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let alike: Vec<Alike> = expression_distances(c, model).into_iter().filter(|a| a.distance < a.floor).collect();
    let Some(worst) = alike.iter().min_by(|a, b| (a.distance - a.floor).total_cmp(&(b.distance - b.floor))) else { return };
    let message = format!(
        "{} and {} look alike from the front: {:.0}% of the eyes and brows and {:.0}% of the mouth change between them{}. Make them differ where the face says most: the lids (half shut against shut), the brows (up against down and together) and the mouth",
        worst.a,
        worst.b,
        worst.eyes * 100.0,
        worst.mouth * 100.0,
        if alike.len() > 1 { format!(", and {} more pairs", alike.len() - 1) } else { String::new() }
    );
    out.push(measured(issue("warning", "expressions_alike", message, Vec::new()), worst.distance, worst.floor));
}

/// An angry brow, after the expression, rises at least this many degrees from its inner end
/// to its outer. The examples' angry brows measure 13 to 22; a brow that droops at rest and
/// is only slanted the usual amount stays near level (4.8) and reads as worried, not angry.
pub const ANGRY_BROW_DEG: f32 = 12.0;

fn weak_expression(c: &Character, out: &mut Vec<Issue>) {
    let Some((_, parts)) = crate::expressions::of(c).into_iter().find(|(name, _)| name == "angry") else { return };
    let s = crate::expressions::strength(c, &parts);
    if s.brow_angle_deg >= ANGRY_BROW_DEG {
        return;
    }
    let message = format!(
        "angry leaves the brows nearly level ({:.0} degrees from the inner end up to the outer): it reads as worried or blank. Lower the inner ends more (`brow_inner`) and raise the outer (`brow_outer`) in `[expressions.angry]`, or give the resting brow less droop (`brows.angle_deg`)",
        s.brow_angle_deg
    );
    out.push(measured(issue("warning", "weak_expression", message, vec![nudge(c, "brows.angle_deg", ANGRY_BROW_DEG - s.brow_angle_deg)]), s.brow_angle_deg, ANGRY_BROW_DEG));
}

pub fn expression_distances(c: &Character, model: &Model) -> Vec<Alike> {
    distances_of(c, model, crate::expressions::of(c))
}

/// The same for any list of expressions.
pub fn distances_of(c: &Character, model: &Model, all: Vec<(String, crate::expressions::Parts)>) -> Vec<Alike> {
    let head = Head::new(c);
    let layout = head.layout();
    // Squash and stretch scale the whole head: not something the face says, and it would
    // count every moved pixel as a difference.
    let mut list: Vec<(String, crate::expressions::Parts)> = vec![("neutral".into(), Default::default())];
    list.extend(all.into_iter().filter(|(name, _)| DISTINCT.contains(&name.as_str())).map(|(name, mut parts)| {
        parts.remove("squash");
        (name, parts)
    }));
    let expressions = crate::expressions::build_list(c, &head, &model.primitives, list);
    let view = sheet::expression_view(c, 0.0, 280, 280);
    let frames: Vec<(String, Frame)> =
        expressions.iter().map(|e| (e.name.clone(), Renderer::new(&sheet::worn(model, e)).draw(&view, |_| true, true))).collect();
    let Some((_, rest)) = frames.iter().find(|(name, _)| name == "neutral") else { return Vec::new() };
    let half = crate::paint::mouth_half(c);
    let region = |p: &Pixel| -> Option<usize> {
        if p.part != Some(Part::Face) || p.group != "head" {
            return None;
        }
        let eyes = (p.at.x.abs() - layout.eye_x).abs() < layout.eye_w * 0.85
            && p.at.y > layout.eye_y - layout.eye_h * 1.0
            && p.at.y < layout.brow_y + 0.04;
        let mouth = p.at.x.abs() < half * 1.6 && (p.at.y - layout.mouth_y).abs() < 0.05;
        if eyes {
            Some(0)
        } else if mouth {
            Some(1)
        } else {
            None
        }
    };
    let masks: Vec<Option<usize>> = rest.pixels.iter().map(region).collect();
    let w = view.width;
    let mut out = Vec::new();
    for i in 0..frames.len() {
        for j in i + 1..frames.len() {
            let (a, b) = (&frames[i], &frames[j]);
            let (mut all, mut changed) = ([0usize; 2], [0usize; 2]);
            for (k, mask) in masks.iter().enumerate() {
                let Some(r) = mask else { continue };
                all[*r] += 1;
                let (x, y) = (k % w, k / w);
                let (p, q) = (lab(a.1.image.get(x, y)), lab(b.1.image.get(x, y)));
                let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                changed[*r] += usize::from(d > 18.0);
            }
            let share = |r: usize| changed[r] as f32 / all[r].max(1) as f32;
            let floor = FAR_APART
                .iter()
                .find(|(x, y, _)| (*x == a.0 && *y == b.0) || (*x == b.0 && *y == a.0))
                .map_or(DISTINCT_FLOOR, |f| f.2);
            let (eyes, mouth) = (share(0), share(1));
            out.push(Alike { a: a.0.clone(), b: b.0.clone(), eyes, mouth, distance: 0.65 * eyes + 0.35 * mouth, floor });
        }
    }
    out
}

/// The face from the top of the brows to the chin, in pixels, as a game draws it.
pub const GAME_FACE_PX: f32 = 50.0;

/// One expression against the resting face at game size: the pixels of the eye-and-brow and
/// of the mouth region that change plainly, and the two small pictures.
pub struct GameSize {
    pub name: String,
    /// Changed pixels of the brows, the eyes and the mouth, plainly (over `GAME_CHANGE`)
    /// and strongly (over `GAME_STRONG`, a line appearing or going).
    pub changed: [usize; 3],
    pub strong: [usize; 3],
    pub image: Image,
    pub rest: Image,
}

/// Each of `DISTINCT` rendered with the resting face at `GAME_FACE_PX`, supersampled and
/// averaged down as a game's filtering does.
pub fn game_size(c: &Character, model: &Model) -> Vec<GameSize> {
    const SUPER: usize = 4;
    const SIDE: usize = 64;
    let head = Head::new(c);
    let layout = head.layout();
    let mut list: Vec<(String, crate::expressions::Parts)> = vec![("neutral".into(), Default::default())];
    list.extend(crate::expressions::of(c).into_iter().filter(|(name, _)| DISTINCT.contains(&name.as_str())).map(|(name, mut parts)| {
        parts.remove("squash");
        (name, parts)
    }));
    let expressions = crate::expressions::build_list(c, &head, &model.primitives, list);
    let span = layout.brow_y + 0.04 - (layout.chin_y - 0.03);
    let big = SIDE * SUPER;
    let view = View { half: SIDE as f32 * span / (2.0 * GAME_FACE_PX), ..sheet::expression_view(c, 0.0, big, big) };
    let half = crate::paint::mouth_half(c);
    // The band the brow sweeps: as far as it moves up or down, short of the lash.
    let brows = [brow_line(c, &layout, -1.0), brow_line(c, &layout, 1.0)];
    let near_brow = |x: f32, y: f32| {
        brows.iter().any(|line| {
            let (low, high) = line.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
            let near = line.iter().min_by(|a, b| (a.x - x).abs().total_cmp(&(b.x - x).abs())).unwrap();
            x > low - 0.01 && x < high + 0.01 && (y - near.y).abs() < 0.035
        })
    };
    let region = |p: &Pixel| -> Option<usize> {
        if p.part != Some(Part::Face) || p.group != "head" {
            return None;
        }
        let eyes = (p.at.x.abs() - layout.eye_x).abs() < layout.eye_w * 0.85
            && p.at.y > layout.eye_y - layout.eye_h * 1.0
            && p.at.y < layout.brow_y + 0.04;
        let mouth = p.at.x.abs() < half * 1.6 && (p.at.y - layout.mouth_y).abs() < 0.05;
        if near_brow(p.at.x, p.at.y) {
            Some(0)
        } else if eyes {
            Some(1)
        } else if mouth {
            Some(2)
        } else {
            None
        }
    };
    let small = |frame: &Frame| -> Image {
        let mut out = Image::new(SIDE, SIDE, [0, 0, 0]);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let mut sum = [0.0f32; 3];
                for dy in 0..SUPER {
                    for dx in 0..SUPER {
                        let p = frame.image.get(x * SUPER + dx, y * SUPER + dy);
                        for k in 0..3 {
                            sum[k] += p[k] as f32;
                        }
                    }
                }
                out.put(x, y, sum.map(|v| (v / (SUPER * SUPER) as f32).round() as u8));
            }
        }
        out
    };
    let frames: Vec<(String, Frame)> =
        expressions.iter().map(|e| (e.name.clone(), Renderer::new(&sheet::worn(model, e)).draw(&view, |_| true, true))).collect();
    let Some((_, rest)) = frames.iter().find(|(name, _)| name == "neutral") else { return Vec::new() };
    // A small pixel belongs to a region when most of what it averages does.
    let mut masks = vec![None; SIDE * SIDE];
    for (y, row) in masks.chunks_mut(SIDE).enumerate() {
        for (x, mask) in row.iter_mut().enumerate() {
            let mut count = [0usize; 3];
            for dy in 0..SUPER {
                for dx in 0..SUPER {
                    if let Some(r) = region(&rest.pixels[(y * SUPER + dy) * big + x * SUPER + dx]) {
                        count[r] += 1;
                    }
                }
            }
            *mask = (0..3).find(|&r| 2 * count[r] > SUPER * SUPER);
        }
    }
    let still = small(rest);
    frames
        .iter()
        .filter(|(name, _)| name != "neutral")
        .map(|(name, frame)| {
            let image = small(frame);
            let (mut changed, mut strong) = ([0usize; 3], [0usize; 3]);
            for (k, mask) in masks.iter().enumerate() {
                let Some(r) = mask else { continue };
                let (p, q) = (lab(image.get(k % SIDE, k / SIDE)), lab(still.get(k % SIDE, k / SIDE)));
                let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                changed[*r] += usize::from(d > GAME_CHANGE);
                strong[*r] += usize::from(d > GAME_STRONG);
            }
            GameSize { name: name.clone(), changed, strong, image, rest: still.clone() }
        })
        .collect()
}

/// A colour difference a player notices on a 50-pixel face (CIELAB), and one that draws or
/// removes a line there.
pub const GAME_CHANGE: f32 = 15.0;
pub const GAME_STRONG: f32 = 35.0;
/// Each expression must strongly change at least this share of what a blink changes on the
/// same 50-pixel face (brows, eyes and mouth against the resting face). A blink reads at a
/// glance on any face, and counting against it keeps a small-eyed face to its own measure.
/// The angry and sad that a blind judge and the sheet found too faint in play changed 0.38 to
/// 0.64 of a blink on the female faces; the male face's, with heavy dark brows, over 0.85.
pub const GAME_SHARE: f32 = 0.6;

/// Each expression's strong changes at game size as a share of the blink's, lowest first.
pub fn faint_shares(c: &Character, model: &Model) -> Vec<(String, f32)> {
    let all = game_size(c, model);
    let Some(blink) = all.iter().find(|g| g.name == "blink").map(|g| g.strong.iter().sum::<usize>().max(1) as f32) else { return Vec::new() };
    let mut out: Vec<(String, f32)> =
        all.into_iter().filter(|g| g.name != "blink").map(|g| (g.name, g.strong.iter().sum::<usize>() as f32 / blink)).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

fn faint_in_play(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let faint: Vec<(String, f32)> = faint_shares(c, model).into_iter().filter(|g| g.1 < GAME_SHARE).collect();
    let Some(worst) = faint.first() else { return };
    let names: Vec<&str> = faint.iter().map(|g| g.0.as_str()).collect();
    let message = format!(
        "at game size (a {GAME_FACE_PX:.0}-pixel face) {} barely change the face: {} changes {:.0}% as much as a blink.          Exaggerate it in `[expressions]`: slant the lids (`eye_slant`), close or widen them further, shrink the iris, open the mouth",
        names.join(", "),
        worst.0,
        worst.1 * 100.0
    );
    out.push(measured(issue("warning", "faint_in_play", message, Vec::new()), worst.1, GAME_SHARE));
}


fn jaw_corner(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    if c.choice("style.reference") != "female" {
        return;
    }
    let Some(j) = jaw(c, model) else { return };
    if j.jaw_e <= JAW_WIDTH {
        return;
    }
    let message = format!(
        "the jaw is {:.2} of the eye-to-chin height wide at the mouth: the cheek drops nearly straight and turns into a broad chin ({:.0} degrees just above it), an inverted pentagon instead of a V-line; narrow the jaw",
        j.jaw_e, j.chin_deg
    );
    out.push(measured(issue("warning", "jaw_corner", message, vec![nudge(c, "face.jaw_width", -0.4)]), j.jaw_e, JAW_WIDTH));
}

fn closed_lash_noise(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let found = lash_noise(c, model);
    let Some(worst) = found.iter().max_by(|a, b| a.share.total_cmp(&b.share)) else { return };
    if worst.share <= LASH_NOISE {
        return;
    }
    let message = format!(
        "with the eyes shut in {} {:.0}% of the lash ink is hair-fine strokes; at game size they read as scratches. Draw the lash bolder: raise `eyes.lash.thickness`",
        worst.name,
        worst.share * 100.0
    );
    let change = vec![nudge(c, "eyes.lash.thickness", 0.3)];
    out.push(measured(issue("warning", "lash_noise", message, change), worst.share, LASH_NOISE));
}

fn stray_lid_marks(c: &Character, model: &Model, out: &mut Vec<Issue>) {
    let found = closed_lids(c, model);
    let Some(worst) = found.iter().max_by(|a, b| a.stray.total_cmp(&b.stray)) else { return };
    if worst.stray <= STRAY_SHARE {
        return;
    }
    let message = format!(
        "with the eyes shut in {} {:.1}% of the skin between lid and brow is dark marks: lash or crease texture left behind and stretched by the closing lid; raise the brows",
        worst.name,
        worst.stray * 100.0
    );
    // A higher brow leaves the closing lid room to move its marks down whole.
    let change = vec![nudge(c, "brows.height", 0.4)];
    out.push(measured(issue("warning", "stray_lid_marks", message, change), worst.stray, STRAY_SHARE));
}

/// Where the features sit up the front of the head, as fractions of its height from the chin to
/// the crown of the skull, as measured on the VRoid sample avatars.
pub struct Landmarks {
    pub eye: f32,
    pub nose: f32,
    pub mouth: f32,
    /// Nose tip to mouth line.
    pub philtrum: f32,
    /// Eye line to mouth over mouth to chin.
    pub middle_over_lower: f32,
}

pub fn landmarks(c: &Character) -> Landmarks {
    let head = Head::new(c);
    let layout = head.layout();
    let (chin, crown) = (head.posed(glam::vec3(0.0, head.y(0.0), 0.0)).y, head.posed(glam::vec3(0.0, head.y(1.0), 0.0)).y);
    // The nose tip: the most forward point of the midline between the mouth and the eyes.
    let tip = (0..=200)
        .map(|i| head.posed(head.surface(0.0, 0.12 + 0.30 * i as f32 / 200.0)))
        .max_by(|a, b| a.z.total_cmp(&b.z))
        .expect("points on the midline");
    let at = |y: f32| (y - chin) / (crown - chin);
    let (eye, mouth) = (layout.eye_y, layout.mouth_y);
    Landmarks {
        eye: at(eye),
        nose: at(tip.y),
        mouth: at(mouth),
        philtrum: (tip.y - mouth) / (crown - chin),
        middle_over_lower: (eye - mouth) / (mouth - layout.chin_y).max(1e-4),
    }
}

/// Accepted ranges: (name, meaning, female, male). Female from the seven VRoid sample avatars
/// (eye 0.369..0.390, nose 0.237..0.261, mouth 0.141..0.146, philtrum 0.095..0.117, middle over
/// lower 1.57..1.75) with a little room, the philtrum capped below the longest sample. No male
/// sample was at hand: the male ranges allow the longer lower face of the male drawings.
pub const LANDMARK_RANGES: [(&str, &str, (f32, f32), (f32, f32)); 5] = [
    ("eye", "eye line above the chin / head height", (0.365, 0.395), (0.37, 0.41)),
    ("nose", "nose tip above the chin / head height", (0.230, 0.262), (0.23, 0.275)),
    ("mouth", "mouth line above the chin / head height", (0.135, 0.152), (0.13, 0.16)),
    ("philtrum", "nose tip to mouth / head height", (0.088, 0.110), (0.088, 0.120)),
    ("middle_over_lower", "eye line to mouth / mouth to chin", (1.55, 1.80), (1.50, 1.85)),
];

fn face_proportions(c: &Character, out: &mut Vec<Issue>) {
    let m = landmarks(c);
    let male = c.choice("style.reference") == "male";
    for (name, meaning, female_range, male_range) in LANDMARK_RANGES {
        let (low, high) = if male { male_range } else { female_range };
        let value = match name {
            "eye" => m.eye,
            "nose" => m.nose,
            "mouth" => m.mouth,
            "philtrum" => m.philtrum,
            _ => m.middle_over_lower,
        };
        if (low..=high).contains(&value) {
            continue;
        }
        let target = (low + high) / 2.0;
        // `mouth.height` puts the mouth at nose * (1 - 0.9 height) above the chin.
        let per_mouth_height = 0.9 * m.nose.max(0.05);
        let change = match name {
            "eye" => vec![nudge(c, "eyes.line", target - value)],
            "mouth" => vec![nudge(c, "mouth.height", (value - target) / per_mouth_height)],
            "philtrum" => vec![nudge(c, "mouth.height", (target - value) / per_mouth_height)],
            "middle_over_lower" => {
                let slope = m.eye / (m.mouth * m.mouth).max(1e-4) * per_mouth_height;
                vec![nudge(c, "mouth.height", (target - value) / slope)]
            }
            // The nose tip has no parameter of its own.
            _ => Vec::new(),
        };
        let way = if value > high { "long" } else { "short" };
        let message = format!(
            "{meaning} is {value:.3}, {way} for an anime face ({low}..{high}); the middle of the face then reads realistic"
        );
        out.push(measured(issue("warning", "face_proportions", message, change), value, if value > high { high } else { low }));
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
    face_proportions(c, &mut issues);
    color_checks(c, &mut issues);
    strand_checks(c, &head, &mut issues);
    budget(c, model, &mut issues);
    let renderer = Renderer::new(model);
    let eyes = [Eye::new(c, &layout, 1.0), Eye::new(c, &layout, -1.0)];
    eye_visibility(c, &renderer, &eyes, &mut issues);
    jaw_corner(c, model, &mut issues);
    expressions_alike(c, model, &mut issues);
    weak_expression(c, &mut issues);
    if !model.expressions.is_empty() {
        faint_in_play(c, model, &mut issues);
    }
    fringe(c, &renderer, &layout, &mut issues);
    shadows(c, &renderer, &layout, &mut issues);
    designed_shadow(c, &renderer, &layout, &mut issues);
    distance_reading(c, &renderer, &layout, &mut issues);
    if !model.expressions.is_empty() {
        mouths_at_distance(c, model, &mut issues);
        stray_lid_marks(c, model, &mut issues);
        closed_lash_noise(c, model, &mut issues);
    }
    let proportions = proportions::compare(c);
    reference(c, &proportions, &mut issues);
    Verdict { issues, proportions }
}
