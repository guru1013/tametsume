//! Textures drawn from the parameters: the face with its eyes, brows and mouth, the hair with
//! its ring of light, and the small sheet for ears and neck. Each comes as a lit and a shadow
//! picture, which is what MToon's base and shade textures are.

use crate::bust::{NECK_BOTTOM, NECK_TOP};
use crate::curve::{bezier, catmull, lerp, smooth};
use crate::hair;
use crate::head::{FACE_MAX, FACE_MIN, Head, Layout};
use crate::mesh::{Image, Mesh};
use crate::registry::Character;
use glam::{Vec2, vec2};
use std::f32::consts::{PI, TAU};

type Rgb = [f32; 3];

pub fn rgb(c: [u8; 3]) -> Rgb {
    c.map(|v| v as f32 / 255.0)
}

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)]
}

pub fn scale(a: Rgb, f: f32) -> Rgb {
    a.map(|v| (v * f).clamp(0.0, 1.0))
}

pub fn bytes(a: Rgb) -> [u8; 3] {
    a.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

/// A texture addressed in head heights.
struct Canvas {
    image: Image,
    min: Vec2,
    max: Vec2,
}

impl Canvas {
    fn new(size: usize, min: Vec2, max: Vec2, color: Rgb) -> Self {
        Canvas { image: Image::new(size, size, bytes(color)), min, max }
    }

    fn texel(&self) -> f32 {
        (self.max.x - self.min.x) / self.image.width as f32
    }

    /// Blend `paint(point) = (coverage, colour)` over the box.
    fn paint(&mut self, low: Vec2, high: Vec2, paint: impl Fn(Vec2) -> (f32, Rgb)) {
        let size = self.max - self.min;
        let (w, h) = (self.image.width as f32, self.image.height as f32);
        let column = |x: f32| ((x - self.min.x) / size.x * w).clamp(0.0, w) as usize;
        let row = |y: f32| ((self.max.y - y) / size.y * h).clamp(0.0, h) as usize;
        for j in row(high.y)..(row(low.y) + 1).min(self.image.height) {
            for i in column(low.x)..(column(high.x) + 1).min(self.image.width) {
                let p = vec2(
                    self.min.x + (i as f32 + 0.5) / w * size.x,
                    self.max.y - (j as f32 + 0.5) / h * size.y,
                );
                let (alpha, color) = paint(p);
                if alpha > 0.003 {
                    let under = rgb(self.image.get(i, j));
                    self.image.put(i, j, bytes(mix(under, color, alpha.min(1.0))));
                }
            }
        }
    }

    fn fill(&mut self, shape: &[Vec2], color: Rgb, alpha: f32) {
        let (low, high) = bounds(shape);
        let texel = self.texel();
        self.paint(low - Vec2::splat(texel), high + Vec2::splat(texel), |p| {
            (alpha * coverage(signed_distance(shape, p), texel), color)
        });
    }

    /// A soft-edged ellipse.
    fn glow(&mut self, centre: Vec2, radius: Vec2, color: Rgb, alpha: f32) {
        self.paint(centre - radius, centre + radius, |p| {
            let r = ((p - centre) / radius).length();
            (alpha * (1.0 - smooth(0.2, 1.0, r)), color)
        });
    }
}

fn bounds(shape: &[Vec2]) -> (Vec2, Vec2) {
    shape.iter().fold((Vec2::splat(f32::MAX), Vec2::splat(f32::MIN)), |(a, b), p| (a.min(*p), b.max(*p)))
}

/// Negative inside.
pub fn signed_distance(shape: &[Vec2], p: Vec2) -> f32 {
    let mut distance = f32::MAX;
    let mut inside = false;
    for i in 0..shape.len() {
        let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
        let e = b - a;
        let t = ((p - a).dot(e) / e.length_squared().max(1e-12)).clamp(0.0, 1.0);
        distance = distance.min((p - a - e * t).length_squared());
        if (a.y > p.y) != (b.y > p.y) && p.x < a.x + e.x * (p.y - a.y) / e.y {
            inside = !inside;
        }
    }
    if inside { -distance.sqrt() } else { distance.sqrt() }
}

fn canvas_texel(min: Vec2, max: Vec2, size: usize) -> f32 {
    (max.x - min.x) / size as f32
}

fn coverage(distance: f32, texel: f32) -> f32 {
    (0.5 - distance / texel).clamp(0.0, 1.0)
}

/// The outline of a stroke along `points` with a width at each.
fn stroke(points: &[Vec2], width: impl Fn(f32) -> f32) -> Vec<Vec2> {
    let n = points.len();
    let mut left = Vec::with_capacity(n * 2);
    let mut right = Vec::with_capacity(n);
    for i in 0..n {
        let along = (points[(i + 1).min(n - 1)] - points[i.saturating_sub(1)]).normalize_or(Vec2::X);
        let half = along.perp() * (width(i as f32 / (n - 1) as f32) * 0.5);
        left.push(points[i] + half);
        right.push(points[i] - half);
    }
    left.extend(right.into_iter().rev());
    left
}

fn sample(curve: [Vec2; 4], from: f32, to: f32, n: usize) -> Vec<Vec2> {
    (0..=n).map(|i| bezier(curve, lerp(from, to, i as f32 / n as f32))).collect()
}

/// A smooth line through `points`, from fraction `from` to `to` of its length in points.
fn through(points: &[Vec2], from: f32, to: f32, n: usize) -> Vec<Vec2> {
    let last = points.len() - 1;
    // Past the ends the line carries straight on.
    let at = |i: isize| match i {
        -1 => points[0] * 2.0 - points[1],
        i if i as usize > last => points[last] * 2.0 - points[last - 1],
        i => points[i as usize],
    };
    (0..=n)
        .map(|k| {
            let x = lerp(from, to, k as f32 / n as f32) * last as f32;
            let i = (x.floor() as usize).min(last - 1) as isize;
            catmull(at(i - 1), at(i), at(i + 1), at(i + 2), x - i as f32)
        })
        .collect()
}

/// A hair-fine curved lash: thick at the root, pointed at the end.
fn lash_hair(root: Vec2, bend: Vec2, tip: Vec2, width: f32) -> Vec<Vec2> {
    stroke(&sample([root, root.lerp(bend, 0.7), tip.lerp(bend, 0.5), tip], 0.0, 1.0, 10), |t| width * (1.0 - 0.92 * t))
}

/// One eye's outline in face coordinates.
pub struct Eye {
    /// +1 is the character's left.
    pub side: f32,
    pub centre: Vec2,
    pub width: f32,
    pub height: f32,
    tilt: Vec2,
    /// The lids in eye-local coordinates, both from the inner corner to the outer.
    upper: [Vec2; 6],
    lower: [Vec2; 7],
    pub iris_centre: Vec2,
    pub iris_radius: Vec2,
    pub opening: Vec<Vec2>,
}

impl Eye {
    pub fn new(c: &Character, layout: &Layout, side: f32) -> Eye {
        let (uc, lc) = (c.num("eyes.upper_curve"), c.num("eyes.lower_curve"));
        // Drawn eyes are not almonds: a long flat upper lid, a corner that turns down, and a
        // shallow rounded bottom. The curve parameters raise or drop the shoulders.
        // A flattened lid (narrow, stern eyes) ends in a sharp point instead of turning down.
        let sharp = -uc.min(0.0);
        let corner = vec2(1.0, 0.16 + 0.34 * sharp);
        let mut upper = [
            vec2(-1.0, -0.02),
            vec2(-0.80, 0.60 - 0.22 * uc),
            vec2(-0.42, 0.93 - 0.04 * uc),
            vec2(0.14, 1.0),
            vec2(0.66, 0.84 - 0.04 * uc),
            corner,
        ];
        let mut lower = [
            vec2(-1.0, -0.02),
            vec2(-0.86, -0.52 + 0.16 * lc),
            vec2(-0.52, -0.88 + 0.08 * lc),
            vec2(0.02, -1.0),
            vec2(0.52, -0.88 + 0.08 * lc),
            vec2(0.80, -0.52 + 0.16 * lc + 0.46 * sharp),
            corner,
        ];
        // Stretch so the opening is exactly the asked height.
        let top = through(&upper, 0.0, 1.0, 40).iter().fold(f32::MIN, |a, p| a.max(p.y));
        let bottom = through(&lower, 0.0, 1.0, 40).iter().fold(f32::MAX, |a, p| a.min(p.y));
        for p in upper.iter_mut().chain(lower.iter_mut()) {
            p.y = (p.y - (top + bottom) / 2.0) * 2.0 / (top - bottom);
        }
        // Slider offsets come after the stretch, which would otherwise take them back.
        let ch = |name: &str| c.channel(name);
        let (outer, centre, inner) = (ch("lid.outer"), ch("lid.center"), ch("lid.inner"));
        let (jito, droop, curve) = (ch("lid.jito"), ch("lid.droop"), ch("lid.inner_curve"));
        let (flat_up, flat_low) = (ch("lid.straight_upper"), ch("lid.straight_lower"));
        let offsets = [
            0.35 * inner,
            0.7 * inner + 0.30 * flat_up - 0.10 * jito - 0.25 * curve,
            0.35 * inner + centre + 0.06 * flat_up - 0.35 * jito,
            centre - 0.45 * jito,
            0.5 * centre + 0.5 * outer + 0.14 * flat_up - 0.30 * jito - 0.22 * droop,
            outer - 0.45 * droop,
        ];
        for (p, offset) in upper.iter_mut().zip(offsets) {
            p.y += offset;
        }
        let offsets = [
            0.35 * inner,
            0.5 * inner - 0.25 * flat_low,
            -0.10 * flat_low,
            0.0,
            -0.10 * flat_low + 0.15 * outer,
            0.5 * outer - 0.25 * flat_low - 0.2 * droop,
            outer - 0.45 * droop,
        ];
        for (p, offset) in lower.iter_mut().zip(offsets) {
            p.y += offset;
        }
        let angle = side * (c.num("eyes.tilt_deg") + ch("eye.tilt")).to_radians();
        let mut eye = Eye {
            side,
            centre: vec2(side * layout.eye_x, layout.eye_y),
            width: layout.eye_w,
            height: layout.eye_h,
            tilt: Vec2::from_angle(angle),
            upper,
            lower,
            iris_centre: Vec2::ZERO,
            iris_radius: Vec2::ZERO,
            opening: Vec::new(),
        };
        let tall = c.num("eyes.iris.size") * layout.eye_h;
        let wide = (tall * c.num("eyes.iris.aspect")).min(layout.eye_w * 0.72);
        // Taller than what shows: the upper lid cuts off the top of the iris.
        eye.iris_radius = vec2(wide * 1.07 * (1.0 + ch("iris.w")), tall * 1.12 * (1.0 + ch("iris.h"))) / 2.0;
        // Resting on the lower lid, toward the nose so the gaze meets the viewer.
        eye.iris_centre = eye.centre
            + vec2(-side * (0.045 + ch("iris.x")) * layout.eye_w, -layout.eye_h * 0.48 + tall * 0.56 + ch("iris.y") * layout.eye_h);
        let mut opening = eye.upper_line(0.0, 1.0);
        opening.extend(eye.lower_line(0.0, 1.0).into_iter().rev());
        eye.opening = opening;
        eye
    }

    /// From eye-local coordinates (u toward the outer corner, v up, both -1..1) to the face.
    fn at(&self, local: Vec2) -> Vec2 {
        let p = vec2(self.side * local.x * self.width / 2.0, local.y * self.height / 2.0);
        self.centre + self.tilt.rotate(p)
    }

    pub(crate) fn upper_line(&self, from: f32, to: f32) -> Vec<Vec2> {
        through(&self.upper, from, to, 32).into_iter().map(|p| self.at(p)).collect()
    }

    pub(crate) fn lower_line(&self, from: f32, to: f32) -> Vec<Vec2> {
        through(&self.lower, from, to, 32).into_iter().map(|p| self.at(p)).collect()
    }

    /// Weight of the upper lash. It follows the eye's width as well as its height, so a long
    /// narrow eye keeps a lash heavy enough to read at a distance.
    pub fn lash_width(&self, c: &Character) -> f32 {
        (self.height + self.width * 0.6) / 2.0 * (0.045 + 0.19 * c.num("eyes.lash.thickness"))
    }

    pub fn top(&self) -> f32 {
        self.upper_line(0.0, 1.0).iter().fold(f32::MIN, |a, p| a.max(p.y))
    }

    pub fn in_iris(&self, p: Vec2) -> bool {
        ((p - self.iris_centre) / self.iris_radius).length_squared() <= 1.0 && signed_distance(&self.opening, p) < 0.0
    }

    pub fn contains(&self, p: Vec2) -> bool {
        (p - self.centre).length_squared() < self.width * self.width && signed_distance(&self.opening, p) < 0.0
    }

    fn draw(&self, canvas: &mut Canvas, c: &Character, shaded: bool) {
        let texel = canvas.texel();
        let skin = rgb(c.color(if shaded { "skin.shade_color" } else { "skin.color" }));
        let dim = |color: Rgb| if shaded { mix(scale(color, 0.82), skin, 0.08) } else { color };
        let lash = rgb(c.color("eyes.lash.color"));
        let (low, high) = bounds(&self.opening);
        let upper = self.upper_line(0.0, 1.0);
        // How far straight below the upper lid, in eye heights.
        let below_lid = |p: Vec2| {
            let lid = upper.windows(2).fold(None::<f32>, |found, w| {
                let (a, b) = if w[0].x < w[1].x { (w[0], w[1]) } else { (w[1], w[0]) };
                if p.x < a.x || p.x > b.x {
                    return found;
                }
                let y = lerp(a.y, b.y, (p.x - a.x) / (b.x - a.x).max(1e-6));
                Some(found.map_or(y, |f| f.max(y)))
            });
            lid.map_or(0.0, |y| (y - p.y) / self.height)
        };

        // A warm shade on the lid above the lash, deepest over the outer half, as drawn faces
        // colour the lid instead of leaving it skin.
        let shade_skin = rgb(c.color("skin.shade_color"));
        let lid_color = mix(shade_skin, [0.80, 0.42, 0.42], 0.35);
        for i in 0..=14 {
            let t = lerp(0.12, 0.98, i as f32 / 14.0);
            let lid = self.at(through(&self.upper, t, t, 1)[0] + vec2(0.0, 0.30));
            let strength = 0.10 + 0.16 * smooth(0.2, 0.75, t);
            canvas.glow(lid, vec2(self.width * 0.10, self.height * 0.30), lid_color, strength);
        }

        // White, with the lid's shadow along its top as one hard-edged band.
        let white = dim([0.995, 0.98, 0.955]);
        let lid_shade = dim([0.77, 0.72, 0.72]);
        canvas.paint(low, high, |p| {
            let cover = coverage(signed_distance(&self.opening, p), texel);
            if cover == 0.0 {
                return (0.0, white);
            }
            let across = ((p.x - self.centre.x).abs() / (self.width / 2.0)).min(1.0);
            // Deeper on a narrow eye, whose white would otherwise read as a pale slit.
            let narrow = (1.0 - self.height / self.width / 0.68).clamp(0.0, 0.5);
            let band = (0.19 + 0.20 * narrow) * (1.0 - 0.75 * smooth(0.3, 0.95, across));
            (cover, mix(lid_shade, white, smooth(band - 0.01, band + 0.01, below_lid(p))))
        });

        // Iris in flat cel areas: dark above, light below, a pool of light on the lower rim,
        // all inside a heavy dark ring.
        let top = rgb(c.color("eyes.iris.top_color"));
        let bottom = rgb(c.color("eyes.iris.bottom_color"));
        let rim = scale(top, 0.32);
        let pupil_size = c.num("eyes.pupil.size");
        let pupil = match c.choice("eyes.pupil.shape") {
            "round" => vec2(pupil_size * 0.7, pupil_size * 0.6),
            "slit" => vec2(pupil_size * 0.28, pupil_size * 1.3),
            _ => vec2(pupil_size * 0.56, pupil_size * 0.72),
        };
        let radius = self.iris_radius;
        let centre = self.iris_centre;
        let iris_texel = texel / radius.x;
        // Whether `q` (iris units) is inside an ellipse, as coverage.
        let within = |q: Vec2, at: Vec2, size: Vec2| coverage((((q - at) / size).length() - 1.0) * size.min_element() / iris_texel, 1.0);
        canvas.paint(centre - radius, centre + radius, |p| {
            let q = (p - centre) / radius;
            let r = q.length();
            let cover = coverage((r - 1.0) / iris_texel, 1.0) * coverage(signed_distance(&self.opening, p), texel);
            if cover == 0.0 {
                return (0.0, top);
            }
            // Dark under the lid, through the middle colour, to the light at the bottom: a
            // smooth fall with two cel steps on it.
            let mut color = mix(scale(top, 0.78), top, smooth(0.75, 0.15, q.y));
            let middle = mix(top, bottom, 0.68);
            color = mix(color, middle, within(q, vec2(0.0, -0.66), vec2(0.96, 0.84)) * (0.55 + 0.45 * smooth(0.1, -0.5, q.y)));
            color = mix(color, bottom, within(q, vec2(0.0, -0.80), vec2(0.78, 0.66)) * smooth(0.0, -0.7, q.y));
            // Fine spokes in the lower half.
            let spoke = ((q.y.atan2(q.x) * 17.0).sin() * (q.y.atan2(q.x) * 7.0).cos()).max(0.0);
            color = mix(color, scale(bottom, 1.2), spoke * 0.3 * smooth(0.5, 0.65, r) * smooth(0.0, -0.3, q.y));
            color = mix(color, scale(top, 0.28), within(q, vec2(0.0, 0.06), pupil));
            let glow = mix(bottom, [1.0, 1.0, 0.62], 0.78);
            color = mix(color, glow, within(q, vec2(0.02, -0.70), vec2(0.50, 0.30)));
            // A thin line of reflected light inside the ring along the bottom.
            let edge = smooth(0.74, 0.79, r) * (1.0 - smooth(0.79, 0.82, r)) * smooth(-0.2, -0.6, q.y);
            color = mix(color, mix(bottom, [1.0, 1.0, 1.0], 0.45), 0.8 * edge);
            // The ring, heavier at the top.
            let inner = 0.83 - 0.07 * q.y.max(0.0);
            color = mix(color, rim, smooth(inner - 0.015, inner + 0.015, r));
            // The upper lid's shadow across the iris.
            color = mix(color, rim, 0.8 * (1.0 - smooth(0.17, 0.20, below_lid(p))));
            (cover, dim(color))
        });

        // Catch lights, the same way round in both eyes: a broad one up and to one side that
        // breaks the ring, a small one opposite. Their corners are squared off, as drawn.
        let size = c.num("eyes.highlight.size");
        let count = c.num("eyes.highlight.count") as usize;
        let lights: [(Vec2, Vec2, f32); 3] = [
            (vec2(-0.56, 0.32), vec2(0.62, 0.46), -0.85),
            (vec2(0.76, -0.40), vec2(0.25, 0.19), 0.6),
            (vec2(0.38, -0.10), vec2(0.12, 0.11), 0.0),
        ];
        for (at, shape, turn) in lights.into_iter().take(count) {
            let at = centre + at * radius;
            let shape = shape * size * radius.x;
            if shape.x <= 0.0 {
                continue;
            }
            let turn = Vec2::from_angle(turn);
            canvas.paint(at - Vec2::splat(shape.max_element() * 1.3), at + Vec2::splat(shape.max_element() * 1.3), |p| {
                let q = (turn.rotate(p - at) / shape).abs();
                let r = (q.x.powf(2.8) + q.y.powf(2.8)).powf(1.0 / 2.8);
                let cover = coverage((r - 1.0) * shape.min_element() / texel, 1.0)
                    * coverage(signed_distance(&self.opening, p), texel);
                (cover, if shaded { [0.86, 0.87, 0.95] } else { [1.0, 1.0, 1.0] })
            });
        }

        // The upper lash is one shape: fine at the inner end, swelling outward, ending in a
        // point past the corner and a wedge that runs down the outer side of the eye.
        let weight = self.lash_width(c);
        let flick = c.num("eyes.lash.flick");
        let lash_color = if shaded { scale(lash, 0.85) } else { lash };
        let line = self.upper_line(0.0, 1.0);
        let n = line.len();
        let thickness = |t: f32| weight * (0.22 + 0.80 * smooth(0.0, 0.42, t) + 0.38 * smooth(0.5, 0.82, t));
        let end = self.upper[5];
        let up = |t: f32| 2.0 * thickness(t) / self.height;
        let mut band: Vec<Vec2> =
            (0..n - 4).map(|i| line[i] + vec2(0.0, thickness(i as f32 / (n - 1) as f32))).collect();
        // The point past the corner.
        let tip = end + vec2(0.05 + 0.34 * flick, 0.03 + 0.37 * flick);
        band.push(self.at(tip));
        // Down the outer side to the lower lid, as deep as the lash is heavy and flicked.
        let reach = (weight / self.height * 8.0 * flick).min(1.0);
        let wedge = through(&self.lower, 1.0, 1.0 - 0.20 * reach, 6);
        let foot = *wedge.last().unwrap_or(&end);
        band.push(self.at(end.lerp(foot, 0.2) + vec2(0.03, 0.02) * reach));
        band.push(self.at(foot + vec2(0.0, -0.02)));
        band.extend(wedge.iter().rev().skip(1).map(|&p| self.at(p + vec2(-0.03, 0.02))));
        // Back along the lid, just over the eye.
        band.extend((0..n - 3).rev().map(|i| {
            line[i] - vec2(0.0, weight * 0.14 * smooth(0.0, 0.3, i as f32 / (n - 1) as f32))
        }));
        canvas.fill(&band, lash_color, 1.0);
        // The top of the lash mass is not a clean line: short points rise out of it, leaning
        // outward, the way drawn lashes are bunched.
        // Under a low brow they stay in the lower half of the room between lid and brow: the
        // closing lid carries that half down whole, and stretches what lies above it.
        let layout = Head::new(c).layout();
        let brow = brow_line(c, &layout, self.side);
        let brow_weight = brow_weight(c);
        let under_brow = |x: f32| {
            brow.iter().min_by(|p, q| (p.x - x).abs().total_cmp(&(q.x - x).abs())).map_or(f32::MAX, |p| p.y - brow_weight * 0.8)
        };
        for (t, lean, rise) in [(0.36, 0.06, 0.16), (0.48, 0.08, 0.20), (0.60, 0.10, 0.18)] {
            let a = through(&self.upper, t - 0.05, t - 0.05, 1)[0] + vec2(0.0, up(t - 0.05) * 0.85);
            let b = through(&self.upper, t + 0.04, t + 0.04, 1)[0] + vec2(0.0, up(t + 0.04) * 0.85);
            let base = a.lerp(b, 0.75);
            let lid = self.at(through(&self.upper, t, t, 1)[0]).y;
            let room = (under_brow(self.at(base).x) - lid).max(0.0);
            let full = rise * (0.4 + 0.6 * c.num("eyes.lash.thickness"));
            // Eye-local units are half the eye's height.
            let allowed = (lid + 0.45 * room - self.at(base).y) / (self.height * 0.5);
            let tip = base + vec2(lean, full.min(allowed.max(0.0)));
            canvas.fill(&[self.at(a + vec2(0.0, -0.06)), self.at(b + vec2(0.0, -0.06)), self.at(tip)], lash_color, 1.0);
        }
        // Two single lashes sweeping up and out: bold and tapered, so they still read as
        // strokes, not scratches, when the eye shuts or is drawn small. None at the inner end:
        // a hair there turns into a hook when the lid closes.
        if flick > 0.05 {
            let root = |t: f32| through(&self.upper, t, t, 1)[0] + vec2(0.0, up(t) * 0.6);
            let bold = weight * 0.62;
            for (t, bend, tip) in [(0.70, vec2(0.18, 0.08), vec2(0.32, 0.26)), (0.85, vec2(0.22, 0.02), vec2(0.40, 0.12))] {
                let from = root(t);
                let long = 0.35 + 0.7 * flick;
                canvas.fill(&lash_hair(self.at(from), self.at(from + bend * long), self.at(from + tip * long), bold), lash_color, 1.0);
            }
        }
        // Lower lash: a short firm line under the iris.
        let under = c.num("eyes.lash.lower");
        if under > 0.0 {
            // A fine line along the outer two thirds that firms up toward the corner and joins
            // the wedge of the upper lash, with a short heavier stroke under the iris.
            let shape = stroke(&self.lower_line(0.30, 0.97), |t| self.height * 0.030 * under * (0.3 + 0.7 * smooth(0.2, 0.95, t)));
            canvas.fill(&shape, mix(lash, skin, 0.35), 0.9);
            let shape = stroke(&self.lower_line(0.36, 0.66), |t| self.height * 0.09 * under * (0.2 + 0.8 * (t * PI).sin()));
            canvas.fill(&shape, mix(lash, skin, 0.08), 1.0);
            let shape = stroke(&self.lower_line(0.66, 0.86), |t| self.height * 0.045 * under * (1.0 - 0.5 * t));
            canvas.fill(&shape, mix(lash, skin, 0.3), 0.9);
        }
        // The crease of the lid: close over the lash and following it. Under a low brow it
        // stays in the part of the room the closing lid carries down whole; higher up it is
        // stretched into a row of teeth.
        let crease = c.num("eyes.double_lid");
        if crease > 0.0 {
            let line: Vec<Vec2> = (0..=32)
                .map(|i| {
                    let t = lerp(0.22, 0.80, i as f32 / 32.0);
                    let lid = self.at(through(&self.upper, t, t, 1)[0]);
                    let room = (under_brow(lid.x) - lid.y).max(0.0);
                    let want = thickness(t) + self.height * (0.085 + 0.03 * (t * PI).sin());
                    lid + vec2(0.0, want.min(0.40 * room))
                })
                .collect();
            let shape = stroke(&line, |t| self.height * 0.036 * (0.25 + 0.75 * (t * PI).sin()));
            canvas.fill(&shape, mix(skin, [0.45, 0.20, 0.22], 0.82), crease.sqrt());
        }
    }
}

/// The centre line of one brow, from the inner end out.
pub fn brow_line(c: &Character, layout: &Layout, side: f32) -> Vec<Vec2> {
    let inner_x = layout.rest_eye.0 - layout.rest_eye.2 * 0.50 + 0.022 * c.num("brows.spacing") + c.channel("brow.x");
    let length = layout.rest_eye.2 * (1.06 + 0.25 * c.num("brows.length")) * (1.0 + c.channel("brow.length"));
    let rise = (c.num("brows.angle_deg") + c.channel("brow.tilt")).to_radians().tan() * length;
    let arch = 0.036 * c.num("brows.arch") + c.channel("brow.arch");
    let a = vec2(side * inner_x, layout.brow_y - rise * 0.5);
    let d = vec2(side * (inner_x + length), layout.brow_y + rise * 0.5 + c.channel("brow.outer"));
    let b = a.lerp(d, 0.35) + vec2(0.0, arch);
    let end = d - vec2(0.0, arch * 0.45);
    let e = a.lerp(d, 0.72) + vec2(0.0, arch * 1.1);
    sample([a, b, e, end], 0.0, 1.0, 24)
}

/// Stroke weight of the brows, in head heights.
pub fn brow_weight(c: &Character) -> f32 {
    (0.0048 + 0.0175 * c.num("brows.thickness")) * (1.0 + c.channel("brow.weight")).max(0.2)
}

fn brow(canvas: &mut Canvas, c: &Character, layout: &Layout, side: f32) {
    let mut line = brow_line(c, layout, side);
    let weight = brow_weight(c);
    let color = rgb(c.color("brows.color"));
    // Even a straight brow is drawn with a slight lift over its middle: a ruler-straight one
    // reads as a bar.
    let lift = 0.006 * (1.0 - c.num("brows.arch")).clamp(0.0, 1.0);
    let last = (line.len() - 1).max(1) as f32;
    for (i, p) in line.iter_mut().enumerate() {
        let t = i as f32 / last;
        p.y += lift * 4.0 * t * (1.0 - t * 0.8) * (1.0 - t);
    }
    // Thick through the inner third, rounded at the inner end, then thinning to a point.
    let width = |t: f32| {
        weight * (0.72 + 0.28 * smooth(0.0, 0.12, t)) * (1.0 - 0.94 * smooth(0.33, 1.0, t).powf(0.85))
    };
    canvas.fill(&stroke(&line, width), color, 1.0);
    // A darker upper edge along the full part gives the stroke a drawn, inked look.
    let edge: Vec<Vec2> = line[..18].iter().enumerate().map(|(i, p)| *p + vec2(0.0, width(i as f32 / last) * 0.28)).collect();
    canvas.fill(&stroke(&edge, |t| weight * 0.38 * (1.0 - 0.8 * smooth(0.4, 1.0, t))), scale(color, 0.72), 0.9);
}

/// Half the drawn width of the mouth.
pub fn mouth_half(c: &Character) -> f32 {
    0.054 * (1.0 + 0.45 * c.num("mouth.width")) * (1.0 + c.channel("mouth.width"))
}

/// The height of the drawn mouth line at `x`.
pub fn mouth_line(c: &Character, layout: &Layout) -> impl Fn(f32) -> f32 + use<> {
    let half = mouth_half(c);
    let corner = c.num("mouth.corner") * 0.015 + c.channel("mouth.corner");
    let y = layout.mouth_y;
    move |x: f32| {
        let u = x / half;
        // Corners lift or drop; a very slight cupid's bow in the middle.
        y + corner * u * u + 0.0022 * (-((u.abs() - 0.3) / 0.22).powi(2)).exp() - 0.001
    }
}

fn mouth(canvas: &mut Canvas, c: &Character, layout: &Layout, shaded: bool) {
    let skin = rgb(c.color(if shaded { "skin.shade_color" } else { "skin.color" }));
    let lip = rgb(c.color("mouth.lip_color"));
    let half = mouth_half(c);
    let y = layout.mouth_y;
    let curve = mouth_line(c, layout);
    let line: Vec<Vec2> = (0..=32).map(|i| half * (i as f32 / 16.0 - 1.0)).map(|x| vec2(x, curve(x))).collect();
    let full = 1.0 + c.channel("mouth.lip");
    // A tint over both lips, fuller on the lower one.
    canvas.glow(vec2(0.0, y + 0.004), vec2(half * 0.55, 0.008 * full), lip, if shaded { 0.15 } else { 0.30 } * full);
    canvas.glow(vec2(0.0, y - 0.013), vec2(half * 0.62, 0.013 * full), lip, if shaded { 0.28 } else { 0.55 } * full);
    // One pressed line, full in the middle and fading into the skin at the corners.
    let ink = mix(lip, [0.12, 0.02, 0.04], 0.82);
    let shape = stroke(&line, |t| 0.0024 + 0.0048 * (t * PI).sin().max(0.0).powf(0.7));
    canvas.fill(&shape, ink, 1.0);
    let lower = y - 0.021 * full.max(0.5);
    // Under the lower lip a small crescent of shade, as drawings have.
    let under = lower - 0.004;
    let shadow: Vec<Vec2> = (0..=12)
        .map(|i| {
            let u = i as f32 / 6.0 - 1.0;
            vec2(u * half * 0.40, under + 0.002 * u * u)
        })
        .chain((0..=12).rev().map(|i| {
            let u = i as f32 / 6.0 - 1.0;
            vec2(u * half * 0.40, under - 0.007 * (1.0 - u * u) + 0.002 * u * u)
        }))
        .collect();
    canvas.fill(&shadow, mix(skin, [0.72, 0.36, 0.34], 0.5), 0.85);
}

/// Where the front hair would throw its shadow on the face, as a coverage mask.
fn fringe_shadow(canvas: &mut Canvas, hair: &[&Mesh], color: Rgb) {
    let size = canvas.image.width;
    let mut mask = vec![false; size * size];
    let extent = canvas.max - canvas.min;
    for mesh in hair {
        for t in mesh.indices.chunks(3) {
            let p = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
            if p.iter().all(|p| p.z < 0.18) {
                continue;
            }
            // Light from above the front: the shadow falls a little lower than the lock.
            let q = p.map(|p| {
                let at = vec2(p.x, p.y - 0.024);
                vec2((at.x - canvas.min.x) / extent.x, (canvas.max.y - at.y) / extent.y) * size as f32
            });
            let low = q[0].min(q[1]).min(q[2]).max(Vec2::ZERO);
            let high = q[0].max(q[1]).max(q[2]).min(Vec2::splat(size as f32 - 1.0));
            let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
            if area.abs() < 1e-6 {
                continue;
            }
            for y in low.y as usize..=high.y.max(0.0) as usize {
                for x in low.x as usize..=high.x.max(0.0) as usize {
                    let s = vec2(x as f32 + 0.5, y as f32 + 0.5);
                    let w = [(q[2] - q[1]).perp_dot(s - q[1]), (q[0] - q[2]).perp_dot(s - q[2]), (q[1] - q[0]).perp_dot(s - q[0])];
                    if w.iter().all(|w| *w / area >= -1e-4) {
                        mask[y * size + x] = true;
                    }
                }
            }
        }
    }
    for y in 0..size {
        for x in 0..size {
            // Three samples each way soften the stair steps.
            let mut hits = 0;
            for dy in 0..3 {
                for dx in 0..3 {
                    let (sx, sy) = ((x + dx).saturating_sub(1).min(size - 1), (y + dy).saturating_sub(1).min(size - 1));
                    hits += mask[sy * size + sx] as u32;
                }
            }
            if hits > 0 {
                let under = rgb(canvas.image.get(x, y));
                canvas.image.put(x, y, bytes(mix(under, color, hits as f32 / 9.0)));
            }
        }
    }
}

/// The face texture. `shaded` is the picture used where light does not reach.
pub fn face(c: &Character, head: &Head, fringe: &[&Mesh], shaded: bool) -> Image {
    let layout = head.layout();
    let skin = rgb(c.color("skin.color"));
    let shade = rgb(c.color("skin.shade_color"));
    let base = if shaded { shade } else { skin };
    let mut canvas = Canvas::new(1024, FACE_MIN, FACE_MAX, base);
    // Cheek colour: a soft wide oval under each eye, tinted toward the lips; strong blush
    // also gets the short slanted strokes drawings put over it.
    let blush = c.num("skin.blush");
    let tint = mix(rgb(c.color("mouth.lip_color")), [1.0, 0.42, 0.45], 0.5);
    for side in [-1.0f32, 1.0] {
        let at = vec2(side * (layout.eye_x + 0.02), layout.eye_y - layout.eye_h * 0.5 - 0.040);
        let strength = 0.55 * blush.sqrt() * if shaded { 0.6 } else { 1.0 };
        canvas.glow(at, vec2(0.090, 0.036), tint, strength);
        canvas.glow(at, vec2(0.050, 0.020), tint, strength * 0.5);
        let lines = smooth(0.3, 0.6, blush);
        if lines > 0.0 {
            for k in [-1.0f32, 0.0, 1.0] {
                let from = at + vec2(side * k * 0.018 - 0.004, 0.006);
                let hatch = stroke(&[from, from + vec2(0.008, -0.014)], |t| 0.0032 * (1.0 - 0.6 * t));
                canvas.fill(&hatch, mix(tint, [0.7, 0.2, 0.25], 0.4), 0.7 * lines);
            }
        }
    }
    if !shaded {
        fringe_shadow(&mut canvas, fringe, shade);
    }
    let cel = mix(shade, [0.55, 0.22, 0.18], 0.28);
    if !shaded {
        // Down the side of the nose away from the key light, from the inner corner of the eye
        // to the tip: narrow, so the nose stays short and small.
        let amount = c.num("shading.nose_shadow");
        if amount > 0.0 {
            let (top, end) = (layout.eye_y, layout.nose_y + 0.016);
            let wedge = [
                vec2(0.013, top),
                vec2(0.024, lerp(top, end, 0.4)),
                vec2(0.044, end + 0.018),
                vec2(0.016, end - 0.004),
                vec2(0.014, end + 0.045),
            ];
            canvas.fill(&wedge, cel, amount);
        }
        let amount = c.num("shading.brow_shadow");
        if amount > 0.0 {
            // A soft fall of shade under the inner half of each brow, into the eye socket,
            // fading out toward the middle of the brow.
            for side in [-1.0, 1.0] {
                let line = brow_line(c, &layout, side);
                for (i, p) in line[..12].iter().enumerate() {
                    let fade = 1.0 - i as f32 / 12.0;
                    let at = *p + vec2(-side * 0.004, -0.014 - 0.004 * amount);
                    canvas.glow(at, vec2(0.016, 0.011 + 0.004 * amount), cel, (0.22 * amount + 0.06) * fade);
                }
            }
        }
    }
    // The nose is one designed mark: a wedge of shade down the side of the tip that
    // sharpens into a short line under it, and a touch of light on the tip opposite.
    let tip = layout.nose_y + 0.014;
    let nose_shade = mix(shade, [0.62, 0.28, 0.26], 0.45);
    let wedge = [
        vec2(0.0035, tip + 0.046),
        vec2(0.0105, tip + 0.022),
        vec2(0.0185, tip + 0.002),
        vec2(0.0165, tip - 0.006),
        vec2(0.0045, tip - 0.002),
        vec2(0.0055, tip + 0.020),
    ];
    // Soft at the top, where the bridge meets the cheek, firm at the tip.
    canvas.paint(vec2(0.0, tip - 0.01), vec2(0.022, tip + 0.05), |p| {
        let inside = coverage(signed_distance(&wedge, p), canvas_texel(FACE_MIN, FACE_MAX, 1024));
        (inside * (0.35 + 0.65 * smooth(tip + 0.040, tip + 0.006, p.y)), nose_shade)
    });
    let under = through(&[vec2(0.0175, tip - 0.004), vec2(0.010, tip - 0.0075), vec2(0.0020, tip - 0.0090)], 0.0, 1.0, 12);
    let ink = mix(shade, rgb(c.color("eyes.lash.color")), 0.55);
    canvas.fill(&stroke(&under, |t| 0.0050 * (1.0 - 0.75 * t)), ink, 0.95);
    canvas.glow(vec2(-0.0045, tip + 0.010), vec2(0.0065, 0.0075), [1.0, 0.98, 0.96], if shaded { 0.1 } else { 0.6 });
    mouth(&mut canvas, c, &layout, shaded);
    for side in [-1.0, 1.0] {
        Eye::new(c, &layout, side).draw(&mut canvas, c, shaded);
        brow(&mut canvas, c, &layout, side);
    }
    canvas.image
}

/// Outline width over the face texture: none around the nose and mouth.
pub fn face_outline(head: &Head) -> Image {
    let layout = head.layout();
    let mut canvas = Canvas::new(128, FACE_MIN, FACE_MAX, [0.0; 3]);
    canvas.paint(FACE_MIN, FACE_MAX, |p| {
        let v = crate::head::outline_factor(p.x, p.y, &layout);
        (1.0, [v, v, v])
    });
    canvas.image
}

/// Left half: the inside of the ear. Right half: the neck, under the shadow of the chin.
pub fn skin_sheet(c: &Character, head: &Head, shaded: bool) -> Image {
    let skin = rgb(c.color("skin.color"));
    let shade = rgb(c.color("skin.shade_color"));
    let base = if shaded { shade } else { skin };
    let mut canvas = Canvas::new(512, Vec2::ZERO, Vec2::ONE, base);
    // Canvas y is up while texture v is down.
    let uv = |u: f32, v: f32| vec2(u, 1.0 - v);
    let line = |points: [(f32, f32); 4]| sample(points.map(|(u, v)| uv(u, v)), 0.0, 1.0, 24);
    let ink = mix(shade, [0.60, 0.28, 0.30], 0.4);
    let inner = stroke(&line([(0.19, 0.25), (0.46, 0.08), (0.43, 0.65), (0.25, 0.77)]), |t| 0.045 * (t * PI).sin().max(0.0).powf(0.6));
    canvas.fill(&inner, ink, 0.9);
    canvas.glow(uv(0.20, 0.52), vec2(0.09, 0.17), ink, 0.55);
    let fold = stroke(&line([(0.15, 0.47), (0.31, 0.40), (0.30, 0.55), (0.21, 0.64)]), |t| 0.026 * (t * PI).sin());
    canvas.fill(&fold, ink, 0.7);
    if !shaded {
        let chin = head.y(0.0);
        canvas.paint(vec2(0.5, 0.0), vec2(1.0, 1.0), |p| {
            if p.x < 0.5 {
                return (0.0, shade);
            }
            let theta = (p.x - 0.5) * 2.0 * TAU - PI;
            let y = lerp(NECK_BOTTOM, NECK_TOP, p.y);
            let edge = lerp(chin + 0.10, chin - 0.105, theta.cos().max(0.0).powf(1.5));
            (smooth(-0.003, 0.003, y - edge), shade)
        });
    }
    canvas.image
}

/// Outline width over the hair texture.
pub fn hair_outline() -> Image {
    let mut canvas = Canvas::new(64, vec2(0.0, hair::BOTTOM), vec2(1.0, hair::TOP), [0.0; 3]);
    canvas.paint(vec2(0.0, hair::BOTTOM), vec2(1.0, hair::TOP), |p| {
        let v = hair::outline_at(p.y);
        (1.0, [v, v, v])
    });
    canvas.image
}

/// Bars of the hair's highlight within half a turn: from, to, height offset, half thickness.
const LIGHTS: [(f32, f32, f32, f32); 7] = [
    (0.03, 0.075, 0.012, 0.030),
    (0.09, 0.21, -0.004, 0.026),
    (0.225, 0.25, 0.004, 0.018),
    (0.41, 0.50, 0.010, 0.022),
    (0.52, 0.545, 0.000, 0.028),
    (0.70, 0.84, -0.006, 0.024),
    (0.86, 0.885, 0.004, 0.015),
];

/// Hair colour around the head (u) and by height (v), with the ring of light.
pub fn hair(c: &Character, head: &Head, shaded: bool) -> Image {
    let color = rgb(c.color("hair.color"));
    let tip = rgb(c.color("hair.tip_color"));
    let shade = rgb(c.color("hair.shade_color"));
    let light = rgb(c.color("hair.highlight_color"));
    let strength = c.num("hair.highlight");
    // Tip colour tints the shadow by the same ratio it tints the light.
    let shade_tip: Rgb = std::array::from_fn(|k| (shade[k] * (tip[k] + 0.05) / (color[k] + 0.05)).clamp(0.0, 1.0));
    let mut canvas = Canvas::new(1024, vec2(0.0, hair::BOTTOM), vec2(1.0, hair::TOP), if shaded { shade } else { color });
    let ring = head.y(0.84);
    let triangle = |x: f32| (x.fract() * 2.0 - 1.0).abs();
    canvas.paint(vec2(0.0, hair::BOTTOM), vec2(1.0, hair::TOP), |p| {
        let (u, y) = (p.x, p.y);
        let fade = smooth(0.62, -0.05, y);
        let mut out = if shaded { mix(shade, shade_tip, fade) } else { mix(color, tip, fade) };
        if !shaded {
            // Painted shadow under the mass of the hair, with a torn upper edge.
            let edge = 0.07 + 0.24 * triangle(u * 13.0).powi(3) + 0.12 * triangle(u * 29.0 + 0.4).powi(2);
            out = mix(out, mix(shade, shade_tip, fade), 0.75 * smooth(-0.003, 0.003, edge - y));
        }
        // A few darker partings so large locks are not flat plates.
        let streak = ((u * TAU * 41.0).sin() + (u * TAU * 23.0 + 1.7).sin()) * 0.5;
        if streak > 0.86 && y < ring - 0.09 {
            out = mix(out, shade, 0.35 * smooth(ring - 0.09, ring - 0.3, y));
        }
        if !shaded {
            // The ring of light as drawn: a row of separate slanted bars of unequal length.
            let slanted = u + (y - ring) * 0.06;
            for (from, to, rise, tall) in LIGHTS {
                // Repeated twice around the head.
                let around = (slanted * 2.0).rem_euclid(1.0);
                if around > from && around < to {
                    let along = (around - from) / (to - from);
                    let middle = ring + rise - 0.012 * (along - 0.5).powi(2) * 4.0;
                    // Square at one end, sharpened at the other.
                    let half = tall * (1.0 - 0.7 * smooth(0.6, 1.0, along));
                    let inside = smooth(-0.002, 0.002, half * 1.2 - (y - middle).abs());
                    out = mix(out, light, inside * strength);
                }
            }
        }
        (1.0, out)
    });
    canvas.image
}
