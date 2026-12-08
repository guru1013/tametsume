//! The head: a fixed grid of rings from chin to crown. Each ring is a cross-section drawn
//! through six points, and each point's position is a curve over height, so the front outline,
//! the profile and the three-quarter cheek line are controlled separately.
//!
//! With the face template the front half of every ring comes from `face_template` instead: the
//! surface of a modelled anime face. The back of the head and the shading stay generated.

use crate::curve::{bump, catmull, lerp, smooth, spline};
use crate::face_template as template;
use crate::mesh::{Mesh, Part};
use crate::registry::Character;
use crate::sliders::Warp;
use glam::{Vec2, Vec3, vec2, vec3};
use std::f32::consts::PI;

/// The window of the face texture, in head heights.
pub const FACE_MIN: Vec2 = vec2(-0.52, -0.08);
pub const FACE_MAX: Vec2 = vec2(0.52, 0.82);

pub fn face_uv(x: f32, y: f32) -> Vec2 {
    vec2((x - FACE_MIN.x) / (FACE_MAX.x - FACE_MIN.x), (FACE_MAX.y - y) / (FACE_MAX.y - FACE_MIN.y))
}

/// Outline width over the face: none around the nose and mouth, a thin line elsewhere. The
/// exported mask texture and the preview use this same function.
pub fn outline_factor(x: f32, y: f32, layout: &Layout) -> f32 {
    // Fainter around the nose and mouth, but enough to draw the profile from the side.
    let middle = (-(x / 0.07).powi(2)).exp() * smooth(layout.chin_y + 0.035, layout.chin_y + 0.09, y);
    // None round the eyes: they never make the silhouette, and where a closing lid folds the
    // skin the hull would show as loose dark hairs under the lash.
    let eye = (1.0 - smooth(layout.eye_w * 0.6, layout.eye_w * 0.9, (x.abs() - layout.eye_x).abs()))
        * (1.0 - smooth(layout.eye_h * 1.0, layout.eye_h * 1.6, (y - layout.eye_y).abs()));
    0.85 * (1.0 - 0.55 * middle) * (1.0 - eye)
}

/// Where the features sit, in head heights.
pub struct Layout {
    pub eye_y: f32,
    pub eye_x: f32,
    pub eye_w: f32,
    pub eye_h: f32,
    pub brow_y: f32,
    pub nose_y: f32,
    pub mouth_y: f32,
    pub chin_y: f32,
    /// Face width at the eye line.
    pub face_w: f32,
    /// Eye x, y, width and height before the sliders: what brows and ears are placed by.
    pub rest_eye: (f32, f32, f32, f32),
}

pub struct Head<'a> {
    c: &'a Character,
}

/// Where the skull stops widening and the dome starts.
const DOME: f32 = 0.62;
const APEX_Z: f32 = -0.045;
/// Nose tip height. Anime faces keep it close under the eyes, with a short philtrum: about a
/// quarter of the head height on the VRoid samples (0.237..0.261).
const NOSE_H: f32 = 0.245;
const TEMPLATE_NOSE: f32 = 0.018;

/// Shape parameters that do nothing to a templated face.
const TEMPLATE_FIXED: &[&str] = &["face.cheek", "face.chin_point", "face.profile_depth", "nose.size", "nose.ridge"];

/// Half width of the generated front outline before the shape parameters.
fn outline(h: f32) -> f32 {
    spline(
        &[
            (0.0, 0.020),
            (0.02, 0.060),
            (0.06, 0.133),
            (0.11, 0.208),
            (0.16, 0.262),
            (0.23, 0.298),
            (0.31, 0.314),
            (0.40, 0.3181),
            (0.50, 0.332),
            (DOME, 0.345),
        ],
        h,
    )
}

/// Whether the face surface comes from the template.
pub fn templated(c: &Character) -> bool {
    match c.choice("face.template") {
        "female" => true,
        "generated" => false,
        _ => c.choice("style.reference") == "female",
    }
}

/// Whether changing `key` would leave this character's face as it is.
pub fn fixed(c: &Character, key: &str) -> bool {
    templated(c) && TEMPLATE_FIXED.contains(&key)
}

/// The two neighbours of `x` in ascending positions, and the weight of the second.
fn locate(at: &[f32], x: f32) -> (usize, usize, f32) {
    let i = at.iter().rposition(|a| *a <= x).unwrap_or(0).min(at.len() - 2);
    (i, i + 1, ((x - at[i]) / (at[i + 1] - at[i])).clamp(0.0, 1.0))
}

fn between(points: &[(f32, f32)], x: f32) -> f32 {
    let i = points.iter().rposition(|p| p.0 <= x).unwrap_or(0).min(points.len() - 2);
    let (a, b) = (points[i], points[i + 1]);
    lerp(a.1, b.1, ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0))
}

impl<'a> Head<'a> {
    pub fn new(c: &'a Character) -> Self {
        Head { c }
    }

    fn n(&self, key: &str) -> f32 {
        self.c.num(key)
    }

    /// Height in the model of ring `h` (0 chin, 1 crown); chin and forehead stretch.
    pub fn y(&self, h: f32) -> f32 {
        h - 0.036 * (self.n("face.chin_length") + self.vline_chin()) * (1.0 - smooth(0.0, 0.24, h))
            + 0.05 * self.n("face.forehead") * smooth(0.5, 1.0, h)
    }

    /// The ring at a model height.
    pub fn ring_of(&self, y: f32) -> f32 {
        let (mut low, mut high) = (0.0f32, 1.0);
        for _ in 0..24 {
            let mid = (low + high) / 2.0;
            if self.y(mid) < y { low = mid } else { high = mid }
        }
        (low + high) / 2.0
    }

    /// How much narrower a female face is drawn than the template it is built on: a V-line.
    /// The template's jaw stood about 1.25 eye-to-chin heights wide at the mouth, where the
    /// female front references stand 1.03 to 1.09; that width for the face's length read as
    /// an inverted pentagon. Narrower overall, and more so from the cheekbone to the chin, the
    /// outline runs on toward a small chin instead of dropping and turning.
    fn vline(&self, h: f32) -> f32 {
        if !templated(self.c) {
            return 1.0;
        }
        let eye = self.n("eyes.line");
        // Hardly narrower at the eyes, where the far eye must still read at three quarters.
        let overall = 0.015 * (1.0 - smooth(eye + 0.05, 0.62, h));
        let taper = 0.075 * smooth(eye - 0.06, 0.13, h);
        // The chin itself comes to a small point instead of a broad round end.
        let point = 0.22 * (1.0 - smooth(0.0, 0.08, h));
        (1.0 - overall) * (1.0 - taper) * (1.0 - point)
    }

    /// The V-line's longer chin, in units of `face.chin_length`: the rest of what the
    /// references' longer lower face asks for, within the measured eye line and lower face.
    fn vline_chin(&self) -> f32 {
        if templated(self.c) { 0.42 } else { 0.0 }
    }

    /// Half width of the front outline.
    pub fn width(&self, h: f32) -> f32 {
        let base = outline(h) * self.vline(h);
        let scale = 1.0
            + 0.09 * self.n("face.width")
            + 0.09 * self.n("face.cheek") * bump(h, 0.22, 0.11)
            + 0.28 * self.n("face.jaw_width") * bump(h, 0.10, 0.10);
        let chin = 1.0 - 0.45 * self.n("face.chin_point") * (1.0 - smooth(0.0, 0.1, h));
        base * scale * chin
    }

    fn front(&self, h: f32) -> f32 {
        let base = spline(
            &[
                (0.0, 0.257),
                (0.022, 0.303),
                (0.055, 0.319),
                (0.10, 0.334),
                (0.17, 0.368),
                (0.25, 0.382),
                (0.33, 0.374),
                (0.40, 0.372),
                (0.48, 0.396),
                (0.55, 0.408),
                (DOME, 0.408),
            ],
            h,
        );
        base + 0.012 * self.n("face.chin_point") * (1.0 - smooth(0.0, 0.09, h))
    }

    fn back(&self, h: f32) -> f32 {
        spline(
            &[
                (0.0, 0.20),
                (0.02, 0.105),
                (0.05, 0.025),
                (0.09, -0.045),
                (0.15, -0.115),
                (0.22, -0.215),
                (0.30, -0.325),
                (0.40, -0.420),
                (0.50, -0.465),
                (DOME, -0.485),
            ],
            h,
        )
    }

    fn side(&self, h: f32) -> f32 {
        spline(&[(0.0, 0.245), (0.04, 0.19), (0.10, 0.115), (0.18, 0.045), (0.28, -0.005), (0.45, -0.045), (DOME, -0.06)], h)
    }

    /// The template's height for ring `h`: its nose tip and eyes fall where this character's do.
    fn template_height(&self, h: f32) -> f32 {
        between(&[(0.0, 0.0), (NOSE_H, template::NOSE), (self.n("eyes.line"), template::EYE), (1.0, 1.0)], h)
    }

    /// Distance from the axis to the skin at `theta` (front half) and ring `h`.
    fn sample(&self, theta: f32, h: f32) -> f32 {
        let (i, j, t) = locate(&template::HEIGHTS, self.template_height(h));
        let (k, l, u) = locate(&template::ANGLES, theta.abs().to_degrees());
        let row = |i: usize| lerp(template::RADIUS[i][k], template::RADIUS[i][l], u);
        lerp(row(i), row(j), t)
    }

    /// How much broader or narrower than the template ring `h` is. The sampled avatar is wider
    /// at the eyes than the female reference drawings (its jaw agrees with them), so the width
    /// narrows to theirs from the jaw up.
    fn template_scale(&self, h: f32) -> f32 {
        let eye = self.n("eyes.line");
        let fit = lerp(1.0, outline(eye) / self.sample(PI / 2.0, eye), smooth(0.1, eye, h));
        fit * self.vline(h) * (1.0 + 0.09 * self.n("face.width") + 0.28 * self.n("face.jaw_width") * bump(h, 0.10, 0.10))
    }

    fn axis(&self, h: f32) -> f32 {
        between(&template::AXIS, self.template_height(h))
    }

    /// The point of the skull at angle `theta` (0 front, positive toward +X) and ring `h`.
    /// The generated skull has no nose or lips; `surface` adds them.
    pub fn base(&self, theta: f32, h: f32) -> Vec3 {
        let theta = theta - (theta / (2.0 * PI)).round() * 2.0 * PI;
        let ring = h.min(DOME);
        let mut w = self.width(ring);
        let (mut zf, mut zb) = (self.front(ring), self.back(ring));
        let mut zs = self.side(ring);
        let templated = templated(self.c);
        if templated {
            // The back half starts where the template's sides end.
            w = self.sample(PI / 2.0, ring) * self.template_scale(ring);
            zs = self.axis(ring);
        }
        let mut shrink = 1.0;
        if h > DOME {
            let t = ((h - DOME) / (1.0 - DOME)).clamp(0.0, 1.0);
            let s = (1.0 - t * t).max(0.0).sqrt();
            shrink = s;
            w *= s;
            zf = APEX_Z + (zf - APEX_Z) * s;
            zb = APEX_Z + (zb - APEX_Z) * s;
            zs = APEX_Z + (zs - APEX_Z) * s;
        }
        if templated && theta.abs() <= PI / 2.0 {
            let r = self.sample(theta, ring);
            let z = self.axis(ring) + r * theta.cos();
            let x = r * theta.sin() * self.template_scale(ring) * shrink;
            return vec3(x, self.y(h), APEX_Z + (z - APEX_Z) * shrink);
        }
        let cheek = self.n("face.cheek");
        // How far the section has fallen back from the front at about half and 5/6 width.
        let flat = spline(&[(0.0, 0.10), (0.1, 0.10), (0.25, 0.095), (0.33, 0.12), (0.42, 0.14), (0.5, 0.11), (DOME, 0.12)], ring);
        let corner = spline(&[(0.0, 0.50), (0.1, 0.55), (0.22, 0.74), (0.3, 0.77), (0.4, 0.745), (0.5, 0.72), (DOME, 0.62)], ring)
            + 0.07 * cheek * bump(ring, 0.22, 0.1);
        let points = [
            vec2(0.0, zf),
            vec2(0.52 * w, zf - flat * (zf - zs)),
            vec2(0.87 * w, zs + corner * (zf - zs)),
            vec2(w, zs),
            vec2(0.76 * w, zs + 0.72 * (zb - zs)),
            vec2(0.0, zb),
        ];
        const KNOTS: [f32; 6] = [0.0, 0.18, 0.34, 0.5, 0.75, 1.0];
        let a = (theta.abs() / PI).min(1.0);
        let i = KNOTS.iter().rposition(|k| *k <= a).unwrap_or(0).min(4);
        let t = (a - KNOTS[i]) / (KNOTS[i + 1] - KNOTS[i]);
        let at = |k: i32| -> Vec2 {
            match k {
                -1 => vec2(-points[1].x, points[1].y),
                6 => vec2(-points[4].x, points[4].y),
                _ => points[k as usize],
            }
        };
        let i = i as i32;
        let p = catmull(at(i - 1), at(i), at(i + 1), at(i + 2), t);
        let x = p.x.max(0.0);
        vec3(if theta < 0.0 { -x } else { x }, self.y(h) - self.nape_drop(theta, h), p.y)
    }

    /// The V-line's longer chin lowers the bottom of the head, and the neck is fitted up into
    /// the head from there: behind the ears the skull's lower half drops with it, so the nape
    /// still covers the top of the neck (it showed through on thick male necks).
    fn nape_drop(&self, theta: f32, h: f32) -> f32 {
        0.036 * self.vline_chin() * smooth(0.0, 0.24, h) * (1.0 - smooth(0.35, 0.6, h)) * smooth(0.55 * PI, 0.8 * PI, theta.abs())
    }

    /// How much the nose, lips and eye hollows push the surface forward at `(x, ring h)`.
    fn relief(&self, x: f32, h: f32) -> f32 {
        if templated(self.c) {
            // The template has its own nose, lips and eye hollows; only the nose's depth moves.
            // Its tip is shallower than the measured drawings' by about this much.
            // The added depth comes to a point at the tip, so the profile shows a small
            // pointed nose instead of a round nub.
            let d = h - NOSE_H;
            let shape = if d < 0.0 { (1.0 + d / 0.032).max(0.0).powf(1.4) } else { (1.0 - d / 0.11).max(0.0).powf(1.6) };
            let narrow = lerp(0.022, 0.034, smooth(-0.01, 0.1, d));
            let mut z = (TEMPLATE_NOSE + 0.030 * self.n("nose.height")) * shape * (-(x / narrow).powi(2)).exp();
            // Lips the profile can read: the upper lip a little ahead of the lower, a crease
            // between them and a hollow under the lower lip.
            let (mouth, y) = (self.layout().mouth_y, self.y(h));
            let lips = 0.0026 * bump(y, mouth + 0.012, 0.010) + 0.0024 * bump(y, mouth - 0.014, 0.010)
                - 0.0055 * bump(y, mouth, 0.0045)
                - 0.0045 * bump(y, mouth - 0.040, 0.014);
            z += lips * (-(x / 0.06).powi(2)).exp();
            return z;
        }
        let depth = 1.0 + 0.8 * self.n("face.profile_depth");
        let size = 1.0 + 0.45 * self.n("nose.size");
        // Nose: a short steep underside and a long shallow bridge.
        let tip = (0.076 + 0.030 * self.n("nose.height")).max(0.004);
        let d = h - NOSE_H;
        let shape = if d < 0.0 {
            1.0 - smooth(0.0, 0.034, -d)
        } else {
            let bridge = 0.30 + 0.22 * self.n("nose.ridge");
            lerp(1.0, bridge, smooth(0.0, 0.05, d)) * (1.0 - smooth(0.05, 0.17, d))
        };
        let narrow = lerp(0.022, 0.034, smooth(-0.01, 0.1, d)) * size;
        let mut z = tip * shape * (-(x / narrow).powi(2)).exp();
        // Lips: barely there, enough to break the line from nose to chin.
        let mouth = self.layout().mouth_y;
        let y = self.y(h);
        let lips = 0.009 * bump(y, mouth + 0.017, 0.017) + 0.0055 * bump(y, mouth - 0.017, 0.016);
        z += lips * depth * (-(x / 0.07).powi(2)).exp();
        z -= 0.004 * depth * bump(y, mouth - 0.05, 0.024) * (-(x / 0.09).powi(2)).exp();
        let layout = self.layout();
        z -= 0.012 * depth * bump(x.abs(), layout.eye_x, layout.eye_w * 0.62) * bump(y, layout.eye_y, layout.eye_h * 0.8);
        z
    }

    /// Where the sliders take a point of the face.
    pub fn posed(&self, p: Vec3) -> Vec3 {
        Warp::new(self.c).point(Part::Face, p)
    }

    pub fn surface(&self, theta: f32, h: f32) -> Vec3 {
        let mut p = self.base(theta, h);
        if theta.abs() < PI / 2.0 {
            p.z += self.relief(p.x, h);
        }
        p
    }

    /// Outward direction of the smooth skull.
    pub fn outward(&self, theta: f32, h: f32) -> Vec3 {
        let h = h.clamp(0.02, 0.992);
        let around = self.base(theta + 0.03, h) - self.base(theta - 0.03, h);
        let up = self.base(theta, h + 0.006) - self.base(theta, h - 0.006);
        let radial = vec3(theta.sin(), 0.0, theta.cos());
        let mut n = around.cross(up).normalize_or(radial);
        if h > 0.985 {
            n = Vec3::Y;
        }
        n
    }

    pub fn layout(&self) -> Layout {
        let eye_line = self.n("eyes.line");
        let eye_y = self.y(eye_line);
        let face_w = 2.0 * self.width(eye_line);
        let eye_w = self.n("eyes.width") * face_w;
        let eye_h = self.n("eyes.aspect") * eye_w;
        let eye_x = eye_w * (self.n("eyes.spacing") + 1.0) / 2.0;
        let nose_y = self.y(NOSE_H - 0.022);
        let chin_y = self.y(0.0);
        let mouth_y = lerp(nose_y, chin_y, self.n("mouth.height") * 0.9);
        let brow_y = eye_y + eye_h * 0.5 + 0.082 + 0.045 * self.n("brows.height") + self.c.channel("brow.y");
        let rest_eye = (eye_x, eye_y, eye_w, eye_h);
        let eye_x = eye_x + self.c.channel("eye.x");
        let eye_y = eye_y + self.c.channel("eye.y");
        let eye_w = eye_w * (1.0 + self.c.channel("eye.w"));
        let eye_h = eye_h * (1.0 + self.c.channel("eye.h"));
        let mouth_y = mouth_y + self.c.channel("mouth.y");
        Layout { eye_y, eye_x, eye_w, eye_h, brow_y, nose_y, mouth_y, chin_y, face_w, rest_eye }
    }

    /// Rings from chin to crown, dense where the profile has detail.
    fn rings() -> Vec<f32> {
        let mut out = Vec::new();
        // Densest from under the eyes to the brows, where closing lids move the painted lashes:
        // a coarse row there stretches the lash ink into streaks.
        for (from, to, steps) in [(0.0, 0.05, 7), (0.05, 0.30, 35), (0.30, 0.35, 5), (0.35, 0.47, 30), (0.47, 0.50, 3), (0.50, DOME, 5)] {
            out.extend((0..steps).map(|i| lerp(from, to, i as f32 / steps as f32)));
        }
        // Evenly around the dome, so the crown stays round. It is under the hair cap: ten
        // steps of nine degrees are enough.
        out.extend((0..=10).map(|i| DOME + (1.0 - DOME) * (i as f32 / 10.0 * PI / 2.0).sin()));
        out
    }

    /// Angles round the head of the face's columns, from the back round the front to the back:
    /// dense over the face, where the features move, and a few wide steps behind the ears,
    /// where the round skull is under the hair (it was 16 of 80 steps).
    fn columns() -> Vec<f32> {
        const FRONT: usize = 64;
        const BACK: usize = 2;
        let theta = |u: f32| PI * (0.55 * u + 0.45 * u * u * u);
        let edge = theta(0.8);
        let mut out: Vec<f32> = (0..BACK).map(|i| lerp(-PI, -edge, i as f32 / BACK as f32)).collect();
        out.extend((0..=FRONT).map(|i| theta(lerp(-0.8, 0.8, i as f32 / FRONT as f32))));
        out.extend((1..=BACK).map(|i| lerp(edge, PI, i as f32 / BACK as f32)));
        out
    }

    /// Depth of the face surface where the painted texture puts `(x, y)`.
    pub fn depth_at(&self, x: f32, y: f32) -> f32 {
        let h = self.ring_of(y);
        let (mut low, mut high) = (0.0f32, PI / 2.0);
        for _ in 0..18 {
            let mid = (low + high) / 2.0;
            if self.surface(mid, h).x < x.abs() { low = mid } else { high = mid }
        }
        self.surface(low, h).z
    }

    pub fn mesh(&self) -> Mesh {
        let mut mesh = self.unposed_mesh();
        // After the texture coordinates, so painted features go where the surface takes them.
        Warp::new(self.c).mesh(Part::Face, &mut mesh);
        mesh.smooth_normals();
        self.face_normals(&mut mesh);
        mesh
    }

    /// The face before the sliders move it, with its texture coordinates.
    pub fn unposed_mesh(&self) -> Mesh {
        let thetas = Self::columns();
        let columns = thetas.len();
        let mut mesh = Mesh::default();
        let rings = Self::rings();
        let layout = self.layout();
        for &h in &rings {
            for &theta in &thetas {
                let p = self.surface(theta, h);
                // Behind the sides, point the texture at plain skin.
                let away = smooth(1.55, 2.1, theta.abs());
                let x = lerp(p.x, FACE_MAX.x * theta.signum(), away);
                mesh.push(p, face_uv(x, p.y), outline_factor(x, p.y, &layout));
            }
        }
        mesh.grid(0, rings.len(), columns);
        // Close the underside of the chin.
        let centre = (0..columns).map(|c| mesh.positions[c]).sum::<Vec3>() / columns as f32;
        let tip = mesh.push(centre - Vec3::Y * 0.004, face_uv(0.0, centre.y), 0.6);
        for c in 0..columns as u32 - 1 {
            mesh.tri(tip, c + 1, c);
        }
        mesh
    }

    /// Anime faces are shaded as drawings: replace the geometric normals with those of a
    /// smooth upright form, so light makes one clean shape instead of patches around the
    /// eyes, nose and mouth.
    fn face_normals(&self, mesh: &mut Mesh) {
        let amount = self.n("shading.face_smoothing");
        let layout = self.layout();
        for (n, p) in mesh.normals.iter_mut().zip(&mesh.positions) {
            // Behind the ears: an upright egg-shaped proxy.
            let rise = (p.y - 0.42) * if p.y > 0.42 { 0.9 } else { 0.35 };
            let behind = vec3(p.x * 1.9, rise, p.z + 0.2).normalize_or(Vec3::Z);
            // In front: flat to the viewer in the middle and turning away ever faster toward
            // the outline, so a light turning round the face draws one crescent that grows in
            // from the far cheek and jaw and follows the outline, as drawn faces are shaded,
            // and reaches the nose only when the light is beside the head.
            let ring = self.ring_of(p.y).min(DOME);
            let width = if templated(self.c) { self.base(PI / 2.0, ring).x } else { self.width(ring) }.max(0.05);
            let across = (p.x.abs() / width).min(1.0);
            // Around the eye the edge of the shadow stands out toward the temple and comes
            // back in under the cheekbone: the eye stays in light.
            let eye = (-((p.y - layout.eye_y) / 0.075).powi(2)).exp();
            let cheek = (-((p.y - (layout.eye_y - 0.13)) / 0.07).powi(2)).exp();
            // Above the eye the forehead rounds back toward the temple, so the edge leaves the
            // brow ridge and curves out to the hairline instead of running straight up.
            let forehead = smooth(layout.eye_y + 0.02, layout.brow_y + 0.10, p.y);
            let across = (across * (1.0 - 0.10 * eye + 0.03 * cheek - 0.16 * forehead)).min(1.0);
            let turn = PI / 2.0 * across.powf(3.0);
            let forward = vec3(turn.sin() * p.x.signum(), 0.12 * rise.clamp(-1.0, 1.0), turn.cos()).normalize_or(Vec3::Z);
            let proxy = behind.lerp(forward, smooth(-0.14, 0.04, p.z)).normalize_or(Vec3::Z);
            // The underside of the jaw keeps its own normals and falls into shadow.
            // Only what truly faces down: a slope half way round would smear a soft band
            // across the lower cheek in a turned view.
            let under = smooth(0.70, 0.78, -n.y) * (1.0 - smooth(layout.chin_y + 0.08, layout.chin_y + 0.16, p.y));
            *n = n.lerp(proxy, amount * (1.0 - under)).normalize_or(proxy);
        }
    }
}
