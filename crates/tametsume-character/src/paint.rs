//! Textures drawn from the parameters: the face with its eyes, brows and mouth, the hair with
//! its ring of light, and the small sheet for ears and neck. Each comes as a lit and a shadow
//! picture, which is what MToon's base and shade textures are.

use crate::bust::{NECK_BOTTOM, NECK_TOP};
use crate::curve::{bezier, lerp, smooth};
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

fn scale(a: Rgb, f: f32) -> Rgb {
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

/// One eye's outline in face coordinates.
pub struct Eye {
    /// +1 is the character's left.
    pub side: f32,
    pub centre: Vec2,
    pub width: f32,
    pub height: f32,
    tilt: Vec2,
    upper: [Vec2; 4],
    lower: [Vec2; 4],
    pub iris_centre: Vec2,
    pub iris_radius: Vec2,
    pub opening: Vec<Vec2>,
}

impl Eye {
    pub fn new(c: &Character, layout: &Layout, side: f32) -> Eye {
        let (uc, lc) = (c.num("eyes.upper_curve"), c.num("eyes.lower_curve"));
        let mut upper = [vec2(-1.0, -0.16), vec2(-0.78, 0.72 + 0.34 * uc), vec2(0.34, 1.22 + 0.34 * uc), vec2(1.0, 0.34)];
        let mut lower = [vec2(-1.0, -0.16), vec2(-0.70, -0.92 - 0.3 * lc), vec2(0.52, -1.22 - 0.3 * lc), vec2(1.0, 0.34)];
        // Stretch so the opening is exactly the asked height.
        let top = sample(upper, 0.0, 1.0, 40).iter().fold(f32::MIN, |a, p| a.max(p.y));
        let bottom = sample(lower, 0.0, 1.0, 40).iter().fold(f32::MAX, |a, p| a.min(p.y));
        for p in upper.iter_mut().chain(lower.iter_mut()) {
            p.y = (p.y - (top + bottom) / 2.0) * 2.0 / (top - bottom);
        }
        let angle = side * c.num("eyes.tilt_deg").to_radians();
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
        eye.iris_radius = vec2(wide, tall) / 2.0;
        // Resting on the lower lid, a touch toward the nose so the gaze meets the viewer.
        eye.iris_centre = eye.centre + vec2(-side * 0.015 * layout.eye_w, -layout.eye_h * 0.47 + tall / 2.0);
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

    fn upper_line(&self, from: f32, to: f32) -> Vec<Vec2> {
        sample(self.upper, from, to, 32).into_iter().map(|p| self.at(p)).collect()
    }

    fn lower_line(&self, from: f32, to: f32) -> Vec<Vec2> {
        sample(self.lower, from, to, 32).into_iter().map(|p| self.at(p)).collect()
    }

    pub fn lash_width(&self, c: &Character) -> f32 {
        self.height * (0.045 + 0.19 * c.num("eyes.lash.thickness"))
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
        let below_lid = |p: Vec2| {
            upper.windows(2).fold(f32::MAX, |d, w| {
                let e = w[1] - w[0];
                let t = ((p - w[0]).dot(e) / e.length_squared().max(1e-12)).clamp(0.0, 1.0);
                d.min((p - w[0] - e * t).length())
            }) / self.height
        };

        // White, with the lid's shadow along its top.
        let white = dim([0.99, 0.985, 0.98]);
        let lid_shade = dim([0.76, 0.78, 0.86]);
        canvas.paint(low, high, |p| {
            let cover = coverage(signed_distance(&self.opening, p), texel);
            if cover == 0.0 {
                return (0.0, white);
            }
            (cover, mix(lid_shade, white, smooth(0.12, 0.17, below_lid(p))))
        });

        // Iris: dark under the lid, bright below, with a rim, a pupil and a glow at the bottom.
        let top = rgb(c.color("eyes.iris.top_color"));
        let bottom = rgb(c.color("eyes.iris.bottom_color"));
        let rim = scale(top, 0.55);
        let pupil_size = c.num("eyes.pupil.size");
        let pupil = match c.choice("eyes.pupil.shape") {
            "round" => vec2(pupil_size, pupil_size * 0.85),
            "slit" => vec2(pupil_size * 0.34, pupil_size * 1.45),
            _ => vec2(pupil_size * 0.78, pupil_size * 1.05),
        };
        let radius = self.iris_radius;
        let centre = self.iris_centre;
        let iris_texel = texel / radius.x;
        canvas.paint(centre - radius, centre + radius, |p| {
            let q = (p - centre) / radius;
            let r = q.length();
            let cover = coverage((r - 1.0) / iris_texel, 1.0) * coverage(signed_distance(&self.opening, p), texel);
            if cover == 0.0 {
                return (0.0, top);
            }
            let mut color = mix(top, bottom, smooth(0.35, -0.65, q.y));
            // Fine spokes in the lower half.
            let spoke = ((q.y.atan2(q.x) * 17.0).sin() * (q.y.atan2(q.x) * 7.0).cos()).max(0.0);
            color = mix(color, scale(bottom, 1.25), spoke * 0.35 * smooth(0.45, 0.65, r) * smooth(0.0, -0.3, q.y));
            // The glow: a crescent above the lower rim.
            let outer = (q - vec2(0.0, -0.02)).length() < 0.84;
            let inner = (q - vec2(0.0, 0.30)).length() < 0.86;
            if outer && !inner && q.y < -0.2 {
                color = mix(color, mix(bottom, [1.0, 1.0, 1.0], 0.5), 0.75);
            }
            let in_pupil = ((q - vec2(0.0, 0.04)) / pupil).length();
            color = mix(color, scale(top, 0.3), coverage((in_pupil - 1.0) * pupil.x / iris_texel, 1.0));
            // A pool of light at the bottom.
            let pool = ((q - vec2(0.04, -0.60)) / vec2(0.40, 0.25)).length();
            color = mix(color, mix(bottom, [1.0, 1.0, 0.82], 0.7), coverage((pool - 1.0) * 0.25 / iris_texel, 1.0));
            // Rim, heavier at the top.
            color = mix(color, rim, smooth(0.78 - 0.1 * q.y.max(0.0), 0.88, r));
            // The upper lid's shadow across the iris.
            color = mix(color, scale(top, 0.45), 1.0 - smooth(0.20, 0.34, below_lid(p)));
            (cover, dim(color))
        });

        // Catch lights, the same way round in both eyes.
        let size = c.num("eyes.highlight.size");
        let count = c.num("eyes.highlight.count") as usize;
        let lights = [
            (vec2(-0.40, 0.34), vec2(0.58, 0.46), -0.5f32),
            (vec2(0.42, -0.42), vec2(0.28, 0.20), 0.7),
            (vec2(0.38, -0.12), vec2(0.13, 0.12), 0.0),
        ];
        for (at, shape, turn) in lights.into_iter().take(count) {
            let at = centre + at * radius;
            let shape = shape * size * radius.x;
            if shape.x <= 0.0 {
                continue;
            }
            let turn = Vec2::from_angle(-turn);
            canvas.paint(at - Vec2::splat(shape.x * 1.3), at + Vec2::splat(shape.x * 1.3), |p| {
                let q = turn.rotate(p - at) / shape;
                let cover = coverage((q.length() - 1.0) * shape.y / texel, 1.0)
                    * coverage(signed_distance(&self.opening, p), texel);
                (cover, if shaded { [0.86, 0.87, 0.95] } else { [1.0, 1.0, 1.0] })
            });
        }

        // Upper lash: a heavy tapering band that flicks out at the corner.
        let weight = self.lash_width(c);
        let flick = c.num("eyes.lash.flick");
        let line = self.upper_line(0.0, 1.0);
        let n = line.len();
        let thickness = |t: f32| weight * (0.3 + 0.7 * smooth(0.0, 0.6, t));
        let mut band: Vec<Vec2> = (0..n)
            .map(|i| {
                let t = i as f32 / (n - 1) as f32;
                line[i] + vec2(0.0, thickness(t))
            })
            .collect();
        let end = self.upper[3];
        band.push(self.at(end + vec2(0.14 + 0.24 * flick, 0.10 + 0.14 * flick)));
        band.push(self.at(end + vec2(0.03, -0.16 - 0.10 * flick)));
        band.push(self.at(end + vec2(-0.12, -0.10)));
        band.extend((0..n - 3).rev().map(|i| {
            let t = i as f32 / (n - 1) as f32;
            line[i] - vec2(0.0, weight * 0.16 * smooth(0.0, 0.3, t))
        }));
        let lash_color = if shaded { scale(lash, 0.85) } else { lash };
        canvas.fill(&band, lash_color, 1.0);
        // Two separate lashes at the outer end.
        if flick > 0.05 {
            for (t, reach) in [(0.72, 0.65), (0.85, 0.9), (0.97, 1.0)] {
                let base = bezier(self.upper, t);
                let up = vec2(0.0, 2.0 * thickness(t) / self.height);
                let spike = [
                    self.at(base + up * 0.6 + vec2(-0.09, 0.0)),
                    self.at(base + up + vec2(0.17, 0.16) * reach * (0.5 + flick)),
                    self.at(base + up * 0.4 + vec2(0.07, 0.0)),
                ];
                canvas.fill(&spike, lash_color, 1.0);
            }
        }
        // Lower lash, strongest toward the outer corner.
        let under = c.num("eyes.lash.lower");
        if under > 0.0 {
            let line = self.lower_line(0.42, 0.95);
            let shape = stroke(&line, |t| self.height * 0.105 * under * (0.15 + 0.85 * (t * PI * 0.85).sin()));
            canvas.fill(&shape, mix(lash, skin, 0.15), 0.95);
            let inner = self.lower_line(0.12, 0.42);
            let shape = stroke(&inner, |t| self.height * 0.035 * under * t);
            canvas.fill(&shape, mix(lash, skin, 0.45), 0.8);
            // Two stray lower lashes at the corner.
            for t in [0.80, 0.90] {
                let base = bezier(self.lower, t);
                let dash = stroke(&[self.at(base + vec2(0.0, -0.10)), self.at(base + vec2(0.07, -0.24))], |_| {
                    self.height * 0.028 * under * 2.0
                });
                canvas.fill(&dash, mix(lash, skin, 0.2), 0.9);
            }
        }
        // The crease of the lid.
        let crease = c.num("eyes.double_lid");
        if crease > 0.0 {
            let line: Vec<Vec2> =
                self.upper_line(0.2, 0.86).into_iter().map(|p| p + vec2(0.0, weight + self.height * 0.13)).collect();
            let shape = stroke(&line, |t| self.height * 0.04 * (0.2 + 0.8 * (t * PI).sin()));
            canvas.fill(&shape, mix(skin, [0.55, 0.27, 0.30], 0.75), crease);
        }
    }
}

/// The centre line of one brow, from the inner end out.
pub fn brow_line(c: &Character, layout: &Layout, side: f32) -> Vec<Vec2> {
    let inner_x = layout.eye_x - layout.eye_w * 0.50 + 0.022 * c.num("brows.spacing");
    let length = layout.eye_w * (1.06 + 0.25 * c.num("brows.length"));
    let rise = c.num("brows.angle_deg").to_radians().tan() * length;
    let arch = 0.036 * c.num("brows.arch");
    let a = vec2(side * inner_x, layout.brow_y - rise * 0.5);
    let d = vec2(side * (inner_x + length), layout.brow_y + rise * 0.5);
    let b = a.lerp(d, 0.35) + vec2(0.0, arch);
    let end = d - vec2(0.0, arch * 0.45);
    let e = a.lerp(d, 0.72) + vec2(0.0, arch * 1.1);
    sample([a, b, e, end], 0.0, 1.0, 24)
}

fn brow(canvas: &mut Canvas, c: &Character, layout: &Layout, side: f32) {
    let line = brow_line(c, layout, side);
    let weight = 0.004 + 0.017 * c.num("brows.thickness");
    let shape = stroke(&line, |t| weight * (0.75 + 0.25 * smooth(0.0, 0.2, t)) * (1.0 - 0.8 * smooth(0.55, 1.0, t)));
    canvas.fill(&shape, rgb(c.color("brows.color")), 0.95);
}

/// Half the drawn width of the mouth.
pub fn mouth_half(c: &Character) -> f32 {
    0.054 * (1.0 + 0.45 * c.num("mouth.width"))
}

fn mouth(canvas: &mut Canvas, c: &Character, layout: &Layout, shaded: bool) {
    let skin = rgb(c.color(if shaded { "skin.shade_color" } else { "skin.color" }));
    let lip = rgb(c.color("mouth.lip_color"));
    let half = mouth_half(c);
    let corner = c.num("mouth.corner") * 0.015;
    let y = layout.mouth_y;
    let curve = |x: f32| {
        let u = x / half;
        // Corners lift or drop; a very slight cupid's bow in the middle.
        y + corner * u * u + 0.0022 * (-((u.abs() - 0.3) / 0.22).powi(2)).exp() - 0.001
    };
    let line: Vec<Vec2> = (0..=32).map(|i| half * (i as f32 / 16.0 - 1.0)).map(|x| vec2(x, curve(x))).collect();
    // Pressed lips drawn as two strokes with a break in the middle.
    let ink = mix(lip, [0.12, 0.02, 0.04], 0.82);
    for (from, to) in [(0, 15), (18, 32)] {
        let shape = stroke(&line[from..=to], |t| 0.0058 + 0.0038 * (t * PI).sin().powf(0.6));
        canvas.fill(&shape, ink, 1.0);
    }
    // A tint inside the lips and a short shadow under the lower one.
    canvas.glow(vec2(0.0, y - 0.012), vec2(half * 0.55, 0.011), lip, if shaded { 0.2 } else { 0.32 });
    let under: Vec<Vec2> = (0..=12).map(|i| vec2(half * 0.32 * (i as f32 / 6.0 - 1.0), y - 0.029)).collect();
    let shape = stroke(&under, |t| 0.004 * (t * PI).sin());
    canvas.fill(&shape, mix(skin, [0.75, 0.42, 0.42], 0.45), 0.8);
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
    let blush = c.num("skin.blush") * if shaded { 0.5 } else { 1.0 };
    for side in [-1.0f32, 1.0] {
        let at = vec2(side * (layout.eye_x + 0.025), layout.eye_y - layout.eye_h * 0.5 - 0.038);
        canvas.glow(at, vec2(0.085, 0.040), [1.0, 0.45, 0.45], blush * 0.65);
    }
    if !shaded {
        fringe_shadow(&mut canvas, fringe, shade);
    }
    let cel = mix(shade, [0.55, 0.22, 0.18], 0.28);
    if !shaded {
        // Down the side of the nose away from the key light, from between the brows to the tip.
        let amount = c.num("shading.nose_shadow");
        if amount > 0.0 {
            let (top, end) = (layout.eye_y + layout.eye_h * 0.30, layout.nose_y + 0.016);
            let wedge = [
                vec2(0.014, top),
                vec2(0.030, layout.eye_y - layout.eye_h * 0.1),
                vec2(0.062, end + 0.022),
                vec2(0.016, end - 0.004),
                vec2(0.014, end + 0.045),
            ];
            canvas.fill(&wedge, cel, amount);
        }
        let amount = c.num("shading.brow_shadow");
        if amount > 0.0 {
            for side in [-1.0, 1.0] {
                let line = brow_line(c, &layout, side);
                let drop = vec2(0.0, -0.010 - 0.006 * amount);
                let mut shape: Vec<Vec2> = line[..11].to_vec();
                shape.push(line[10] + drop);
                shape.push(line[3] + drop * 2.2);
                shape.push(line[0] + drop * 1.9);
                canvas.fill(&shape, cel, (amount * 1.8).min(1.0));
            }
        }
    }
    // The nose is a hint: a sliver of shadow on one side under the tip.
    let tip = layout.nose_y + 0.014;
    let mark = [vec2(0.006, tip + 0.026), vec2(0.0185, tip - 0.002), vec2(0.002, tip - 0.005), vec2(0.009, tip + 0.002)];
    canvas.fill(&mark, mix(shade, [0.62, 0.30, 0.30], 0.35), 0.9);
    let dash = stroke(&[vec2(0.0115, tip - 0.006), vec2(0.0135, tip - 0.021)], |t| 0.0062 * (1.0 - 0.5 * t));
    canvas.fill(&dash, rgb(c.color("eyes.lash.color")), 0.8);
    canvas.glow(vec2(-0.004, tip + 0.012), vec2(0.007, 0.007), [1.0, 0.98, 0.96], if shaded { 0.1 } else { 0.55 });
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
    let inner = stroke(&line([(0.19, 0.25), (0.46, 0.08), (0.43, 0.65), (0.25, 0.77)]), |t| 0.045 * (t * PI).sin().powf(0.6));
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
