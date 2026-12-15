//! Each kind of garment, built over the skin and whatever was put on before it.

use super::form::{Form, Weights, along, left, mirrored_bone, on_line, pack, smin, smooth};
use super::shell::{Field, Mesh, band, clip, gradient, net, nodes, nodes_with, project, stroke};
use super::spec::{Collar, Garment, Kind};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::f32::consts::{PI, TAU};
use std::sync::Arc;

/// Room left between one garment and the next.
pub const GAP: f32 = 0.0055;

/// Vertices closer than this are one.
pub const WELD: f32 = 0.0003;

/// A function that is zero along a designed edge.
pub type Cut = Arc<dyn Fn(Vec3) -> f32 + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Cloth,
    /// Collars, bands and buttons: lie on the cloth.
    Trim,
    /// Drawn creases.
    Fold,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Cloth => "cloth",
            Role::Trim => "trim",
            Role::Fold => "fold",
        }
    }
}

#[derive(Clone)]
pub struct Sheet {
    pub garment: usize,
    pub name: String,
    pub role: Role,
    pub color: [u8; 3],
    pub mesh: Mesh,
    pub weights: Vec<Weights>,
    /// Edges that are meant to be open. Any other edge must be hidden by the same garment.
    pub openings: Vec<Cut>,
    /// The corners as cut, before the cloth was let fall: openings are measured there.
    pub pattern: Vec<Vec3>,
    /// Hangs free of the body: a skirt or coat tails.
    pub drape: bool,
    /// Fitted to the arm's skin rather than the trunk and legs'.
    pub arm: bool,
}

#[derive(Clone)]
pub struct Layer {
    pub garment: usize,
    /// A hanging hem, open below: not a covering of skin.
    pub hangs: bool,
    pub arm: bool,
    pub field: Field,
    /// Not negative where the garment is there.
    pub cover: Field,
}

/// `own`, pushed out over everything already worn.
fn over(own: Field, layers: &[Layer], arm: bool) -> Field {
    let under: Vec<Layer> = layers.iter().filter(|l| l.arm == arm).cloned().collect();
    if under.is_empty() {
        return own;
    }
    Arc::new(move |p| {
        under.iter().fold(own(p), |d, l| {
            let there = smooth(-0.035, 0.0, (l.cover)(p));
            if there <= 0.0 { d } else { d.min((l.field)(p) - GAP + 0.06 * (1.0 - there)) }
        })
    })
}

// ---- Distances round the upright axis, for what hangs --------------------------------------------

const AROUND: usize = 72;

/// 0 faces front, positive toward the character's right.
fn heading(theta: f32) -> Vec3 {
    vec3(theta.sin(), 0.0, -theta.cos())
}

pub fn theta_of(p: Vec3) -> f32 {
    p.x.atan2(-p.z).rem_euclid(TAU)
}

/// The furthest surface of `f` from the axis in one direction at one height; 0 if none.
fn reach_out(f: &Field, theta: f32, y: f32) -> f32 {
    let d = heading(theta);
    let at = |r: f32| f(vec3(d.x * r, y, d.z * r));
    let mut r = 0.45;
    while r > 0.0 && at(r) >= 0.0 {
        r -= 0.006;
    }
    if r <= 0.0 {
        return 0.0;
    }
    let (mut low, mut high) = (r, r + 0.006);
    for _ in 0..6 {
        let mid = (low + high) / 2.0;
        if at(mid) < 0.0 { low = mid } else { high = mid }
    }
    low
}

/// Radii by height (top first) and direction.
#[derive(Clone)]
struct Radial {
    top: f32,
    step: f32,
    rows: Vec<[f32; AROUND]>,
}

impl Radial {
    fn of(f: &Field, top: f32, bottom: f32, count: usize) -> Radial {
        let step = (top - bottom) / (count - 1) as f32;
        let mut rows = vec![[0.0f32; AROUND]; count];
        std::thread::scope(|scope| {
            for (i, row) in rows.iter_mut().enumerate() {
                scope.spawn(move || {
                    for (k, r) in row.iter_mut().enumerate() {
                        *r = reach_out(f, k as f32 / AROUND as f32 * TAU, top - i as f32 * step);
                    }
                });
            }
        });
        Radial { top, step, rows }
    }

    fn at(&self, theta: f32, y: f32) -> f32 {
        let v = ((self.top - y) / self.step).clamp(0.0, (self.rows.len() - 1) as f32);
        let u = theta.rem_euclid(TAU) / TAU * AROUND as f32;
        let (i, k) = ((v as usize).min(self.rows.len() - 2), u as usize % AROUND);
        let (fv, fu) = (v - i as f32, u.fract());
        let row = |i: usize| self.rows[i][k] * (1.0 - fu) + self.rows[i][(k + 1) % AROUND] * fu;
        row(i) * (1.0 - fv) + row(i + 1) * fv
    }

    /// Cloth is stretched across hollows round the body.
    fn taut_around(&mut self) {
        for row in &mut self.rows {
            let points: Vec<(f32, f32)> = (0..AROUND).map(|k| {
                let d = heading(k as f32 / AROUND as f32 * TAU);
                (d.x * row[k], d.z * row[k])
            }).collect();
            let hull = hull(points);
            for (k, r) in row.iter_mut().enumerate() {
                let d = heading(k as f32 / AROUND as f32 * TAU);
                *r = r.max(ray_hull(&hull, (d.x, d.z)));
            }
        }
    }

    /// Hanging from the widest place above: never narrower going down, and flaring by `slope`.
    fn hang(&mut self, slope: f32) {
        for i in 1..self.rows.len() {
            let above = self.rows[i - 1];
            for (r, a) in self.rows[i].iter_mut().zip(above) {
                *r = r.max(a + slope * self.step);
            }
        }
    }

    /// Straight from one wide place to the next down the body, as loose cloth falls.
    fn taut_down(&mut self) {
        let n = self.rows.len();
        for k in 0..AROUND {
            let column: Vec<f32> = self.rows.iter().map(|r| r[k]).collect();
            for i in 0..n {
                for a in 0..=i {
                    for b in i..n {
                        if b > a {
                            let t = (i - a) as f32 / (b - a) as f32;
                            self.rows[i][k] = self.rows[i][k].max(column[a] * (1.0 - t) + column[b] * t);
                        }
                    }
                }
            }
        }
    }
}

fn hull(mut p: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    p.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let turn = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut out: Vec<(f32, f32)> = Vec::new();
    for pass in 0..2 {
        let start = out.len();
        for &q in &p {
            while out.len() >= start + 2 && turn(out[out.len() - 2], out[out.len() - 1], q) <= 0.0 {
                out.pop();
            }
            out.push(q);
        }
        out.pop();
        if pass == 0 {
            p.reverse();
        }
    }
    out
}

/// How far from the origin a ray toward `d` leaves a convex polygon round it.
fn ray_hull(hull: &[(f32, f32)], d: (f32, f32)) -> f32 {
    let mut best = 0.0f32;
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let e = (b.0 - a.0, b.1 - a.1);
        let denominator = d.0 * e.1 - d.1 * e.0;
        if denominator.abs() < 1e-9 {
            continue;
        }
        let t = (a.0 * e.1 - a.1 * e.0) / denominator;
        let u = (a.0 * d.1 - a.1 * d.0) / denominator;
        if t > 0.0 && (-1e-4..=1.0001).contains(&u) {
            best = best.max(t);
        }
    }
    best
}

/// The first surface of `f` going out from a point inside.
fn surface(f: &Field, from: Vec3, d: Vec3) -> Vec3 {
    let mut r = 0.004;
    while r < 0.4 && f(from + d * r) < 0.0 {
        r += 0.004;
    }
    project(&**f, from + d * r, 0.0)
}

// ---- The outfit ----------------------------------------------------------------------------------

pub struct Outfit {
    /// The mesh fineness the cloth was made at.
    pub detail: f32,
    pub form: Arc<Form>,
    pub sheets: Vec<Sheet>,
    pub garments: Vec<Garment>,
    /// Spring chains of each garment, if it has loose hems.
    pub springs: Vec<Vec<Value>>,
    pub layers: Vec<Layer>,
}

struct Tailor<'a> {
    form: Arc<Form>,
    layers: Vec<Layer>,
    sheets: Vec<Sheet>,
    garment: usize,
    spec: &'a Garment,
    detail: f32,
}

#[derive(Clone, Copy)]
enum Skin {
    Body,
    Arm,
    Drape,
}

impl Tailor<'_> {
    fn weights(&self, mesh: &Mesh, skin: Skin) -> Vec<Weights> {
        mesh.positions.iter().map(|&p| match skin {
            Skin::Body => {
                // A loose hem hangs from the waist: it does not ride the thigh as the skin does.
                let fit = self.form.fit_weights(p, false);
                // At a sleeveless or skin-tight armhole the skin beneath is the arm's as much as the trunk's: the body's
                // cloth there follows the arm's skin too, or a raised arm lifts the skin through it.
                let reach = self.form.arm(p);
                let fit = if (self.spec.sleeve <= 0.0 || self.spec.kind == Kind::Bodysuit) && reach < ARMHOLE_REACH { self.form.blend(&fit, &self.form.fit_weights(p, true), 0.5 * smooth(ARMHOLE_REACH, 0.0, reach)) } else { fit };
                let hip = self.form.leg_line[0].y;
                let k = smooth(0.012, 0.04, self.form.body(p)) * smooth(hip + 0.06, hip - 0.02, p.y);
                if k > 0.0 && matches!(self.spec.kind, Kind::Shirt | Kind::Jacket | Kind::Coat) { self.form.blend(&fit, &self.form.drape_weights(p, 0.8), k) } else { fit }
            }
            Skin::Arm => self.form.fit_weights(p, true),
            Skin::Drape => self.form.drape_weights(p, 0.75),
        }).collect()
    }

    fn add(&mut self, name: &str, role: Role, color: [u8; 3], mut mesh: Mesh, skin: Skin, openings: Vec<Cut>) {
        if mesh.indices.is_empty() {
            return;
        }
        if role != Role::Fold {
            mesh.weld(WELD);
        }
        mesh.orient();
        let mut weights = self.weights(&mesh, skin);
        // Loose cloth hangs between where it is fitted: the nearest skin can jump across an
        // armpit or a crotch, and weights that jump tear it when it moves.
        match skin {
            Skin::Drape => smooth_weights(&mesh, &mut weights, 8, |_| 1.0),
            _ if matches!(self.spec.kind, Kind::Shirt | Kind::Jacket | Kind::Coat) && role != Role::Fold => {
                // Only where the cloth hangs well clear of the skin: close to it the weights must be the skin's.
                let arm = matches!(skin, Skin::Arm);
                let form = self.form.clone();
                smooth_weights(&mesh, &mut weights, 6, move |p| smooth(0.025, 0.06, if arm { form.arm(p) } else { form.body(p) }));
            }
            _ => {}
        }
        let name = format!("{}_{}_{name}", self.garment + 1, self.spec.kind.name());
        let pattern = mesh.positions.clone();
        self.sheets.push(Sheet { garment: self.garment, name, role, color, mesh, weights, openings, pattern, drape: matches!(skin, Skin::Drape), arm: matches!(skin, Skin::Arm) });
    }

    /// The same sheet on both sides of the body.
    fn add_pair(&mut self, name: &str, role: Role, color: [u8; 3], mesh: Mesh, skin: Skin, openings: Vec<Cut>) {
        let other = mesh.mirrored();
        let there: Vec<Cut> = openings.iter().map(|f| {
            let f = f.clone();
            Arc::new(move |p: Vec3| f(vec3(-p.x, p.y, p.z))) as Cut
        }).collect();
        self.add(&format!("{name}_left"), role, color, mesh, skin, openings);
        self.add(&format!("{name}_right"), role, color, other, skin, there);
    }

    fn leg_height(&self) -> f32 {
        self.form.leg_line[0].y - self.form.leg_line[2].y
    }

    /// The height a share of the way from the hip joint to the ankle.
    fn down(&self, share: f32) -> f32 {
        self.form.leg_line[0].y - share * self.leg_height()
    }

    fn waist(&self, rise: f32) -> f32 {
        let f = &self.form;
        (f.leg_line[0].y + 0.035) * (1.0 - rise) + (f.spine.y + 0.05) * rise
    }

    fn arm_cut(&self, s: f32, keep_toward_shoulder: bool) -> (Cut, Vec3, Vec3) {
        let (point, axis) = on_line(&self.form.arm_line, s);
        let sign = if keep_toward_shoulder { 1.0 } else { -1.0 };
        (Arc::new(move |p| (point - left(p)).dot(axis) * sign), point, axis)
    }

    fn wrist(&self) -> f32 {
        let a = &self.form.arm_line;
        a[0].distance(a[1]) + a[1].distance(a[2])
    }

    /// How thick the bare limb is at a place along it.
    fn limb_radius(&self, arm: bool, s: f32) -> f32 {
        let form = &self.form;
        let line = if arm { form.arm_line } else { form.leg_line };
        let (c, axis) = on_line(&line, s);
        let side = axis.cross(Vec3::Z).normalize_or(Vec3::X);
        let front = side.cross(axis).normalize_or(Vec3::Z);
        let f = |p: Vec3| if arm { form.arm(p) } else { form.leg(p) };
        let mut total = 0.0;
        for k in 0..8 {
            let a = k as f32 / 8.0 * TAU;
            let d = side * a.cos() + front * a.sin();
            let mut r = 0.004;
            while r < 0.2 && f(c + d * r) < 0.0 {
                r += 0.002;
            }
            total += r;
        }
        total / 8.0
    }

    /// A limb's field with the cloth falling straight from `from` to `to` along it, `extra`
    /// wider at the end.
    fn straight(&self, arm: bool, off: f32, from: f32, to: f32, loose: f32, extra: f32) -> Field {
        let form = self.form.clone();
        const N: usize = 16;
        let radii: Vec<f32> = (0..=N).map(|i| self.limb_radius(arm, from + (to - from) * i as f32 / N as f32)).collect();
        let (first, last) = (radii[0], radii[N]);
        let cloth: Vec<f32> = radii.iter().enumerate().map(|(i, &r)| {
            let t = i as f32 / N as f32;
            let line = first * (1.0 - t) + last.max(first * 0.62) * t;
            r + (line - r).max(0.0) * loose + extra * t * t + off
        }).collect();
        Arc::new(move |p| {
            let q = left(p);
            let line = if arm { form.arm_line } else { form.leg_line };
            let skin = if arm { form.arm(q) } else { form.leg(q) } - off - form.ease(p);
            let s = along(&line, q);
            if s < from || s > to + 0.08 {
                return skin;
            }
            let x = ((s - from) / (to - from)).min(1.0) * N as f32;
            let i = (x as usize).min(N - 1);
            let r = cloth[i] + (cloth[i + 1] - cloth[i]) * (x - i as f32);
            let (c, _) = on_line(&line, s);
            skin.min(q.distance(c) - r)
        })
    }

    /// Grid nodes over a box: `step` apart (a finer grid below some height), with a node at
    /// x = 0 when the garment goes right round the body.
    fn axes(&self, low: Vec3, high: Vec3, step: f32, fine: Option<(f32, f32)>, whole: bool, slot: bool) -> [Vec<f32>; 3] {
        let step = step / self.detail;
        let mut ys: Vec<(f32, f32, f32)> = fine.map(|(to, small)| (f32::MIN, to, small / self.detail)).into_iter().collect();
        let x = if whole {
            // The crotch is a slot a few millimetres wide: it needs nodes of its own.
            let crotch = self.form.crotch;
            let mut xs = Vec::new();
            if slot {
                ys.push((crotch - 0.055, crotch + 0.05, 0.0062 / self.detail));
                xs.push((-0.034, 0.034, 0.0057 / self.detail));
            }
            let first = (low.x / step).floor() * step;
            let mut out = nodes_with(first, high.x, step, &xs);
            // Keep a node exactly on the midline.
            let near = out.iter().copied().enumerate().min_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|a| a.0).unwrap_or(0);
            out[near] = 0.0;
            out
        } else {
            nodes(low.x, high.x, step, None)
        };
        [x, nodes_with(low.y, high.y, step, &ys), nodes(low.z, high.z, step, None)]
    }

    fn bounds_arm(&self) -> (Vec3, Vec3) {
        let a = &self.form.arm_line;
        let (low, high) = a.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)));
        (low - vec3(0.14, 0.12, 0.13), vec3((high.x + 0.12).min(-0.004), high.y + 0.12, high.z + 0.13))
    }

    fn bounds_body(&self, low: f32, high: f32) -> (Vec3, Vec3) {
        let wide = self.form.height * 0.19 + 0.06;
        (vec3(-wide, low, -0.34), vec3(wide, high, 0.32))
    }

    // ---- Sleeves -------------------------------------------------------------------------------

    fn sleeves(&mut self, off: f32) {
        let spec = self.spec;
        if spec.sleeve <= 0.0 {
            return;
        }
        let end = (spec.sleeve * self.wrist() - 0.008).max(0.07);
        let loose = if spec.kind == Kind::Bodysuit { 0.0 } else { spec.looseness };
        let own = self.straight(true, off, 0.06, end, loose, spec.flare * 0.065);
        let field = over(own, &self.layers, true);
        let (cut, ..) = self.arm_cut(end, true);
        let (low, high) = self.bounds_arm();
        let mut mesh = clip(&net(&field, self.axes(low, high, 0.0145, None, false, false)), &*cut);
        if self.form.on_cage() {
            // A cage's arm field changes sign inside the skin under the arm, where the skin
            // nearest turns from the arm's to the trunk's; a grid cell over that step leaves
            // corners inside the arm, off the cloth's surface. Each is walked out onto it from
            // the inside, where the field is smooth: cloth on its surface lies outside the arm.
            let form = self.form.clone();
            for p in mesh.positions.iter_mut().filter(|p| form.arm(**p) < -0.001) {
                *p = project(&*field, *p, 0.0);
            }
        }
        let cuff = band(&mesh, &field, &*cut, if spec.collar == Collar::None { 0.009 } else { 0.022 }, 0.002);
        let mut folds = Mesh::default();
        if spec.folds > 0.0 && spec.kind != Kind::Bodysuit {
            let a = self.form.arm_line;
            let elbow = a[0].distance(a[1]);
            let at = |s: f32, degrees: f32| {
                let (c, axis) = on_line(&a, s);
                let front = (Vec3::NEG_Z - axis * axis.dot(Vec3::NEG_Z)).normalize();
                let outer = (Vec3::NEG_X - axis * axis.dot(Vec3::NEG_X) - front * front.dot(Vec3::NEG_X)).normalize();
                let (sin, cos) = degrees.to_radians().sin_cos();
                surface(&field, c, front * cos + outer * sin)
            };
            let w = spec.folds * (0.006 + 0.008 * spec.looseness);
            if end > elbow + 0.03 {
                stroke(&mut folds, &field, &[at(elbow - 0.012, -25.0), at(elbow + 0.002, 20.0), at(elbow - 0.012, 55.0)], w);
                stroke(&mut folds, &field, &[at(elbow + 0.028, -10.0), at(elbow + 0.016, 30.0), at(elbow + 0.040, 60.0)], w * 0.8);
                stroke(&mut folds, &field, &[at(elbow - 0.045, 62.0), at(elbow - 0.020, 50.0), at(elbow - 0.020, 35.0)], w * 0.7);
            }
            if spec.flare > 0.25 {
                for degrees in [-30.0, 35.0, 100.0, 170.0, 240.0] {
                    stroke(&mut folds, &field, &[at(end - 0.006, degrees), at(end - 0.10, degrees + 12.0)], w);
                }
            }
        }
        let shade = spec.shade;
        self.add_pair("sleeve_fold", Role::Fold, shade, folds, Skin::Arm, Vec::new());
        self.add_pair("cuff", Role::Trim, spec.trim, cuff, Skin::Arm, Vec::new());
        self.add_pair("sleeve", Role::Cloth, spec.color, mesh, Skin::Arm, vec![cut.clone()]);
        self.layers.push(Layer { garment: self.garment, hangs: false, arm: true, field, cover: Arc::new(move |p| cut(p)) });
    }

    // ---- Collars and fronts --------------------------------------------------------------------

    /// The height of the neck opening in a direction round the neck.
    fn neckline(&self) -> (f32, f32) {
        let neck = self.form.neck.y;
        match (self.spec.collar, self.spec.kind) {
            (Collar::None, _) => (neck - 0.018, 0.045),
            (Collar::Crew, _) => (neck + 0.002, 0.022),
            (Collar::Stand, _) => (neck + 0.014, 0.012),
            _ => (neck + 0.006, 0.022),
        }
    }

    /// Half the width of the opening down the front at a height.
    fn front_width(&self) -> Option<Arc<dyn Fn(f32) -> f32 + Send + Sync>> {
        let spec = self.spec;
        let v = spec.collar == Collar::Lapel;
        if spec.open <= 0.02 && !v {
            return None;
        }
        let open = spec.open * 0.085;
        let (top, bottom) = (self.form.neck.y + 0.01, self.form.chest_joint.y - 0.015);
        Some(Arc::new(move |y: f32| {
            let lapel = if v { 0.048 * ((y - bottom) / (top - bottom)).clamp(0.0, 1.0) } else { 0.0 };
            lapel.max(open)
        }))
    }

    fn collar(&mut self, field: &Field) {
        let spec = self.spec;
        let (line, drop) = self.neckline();
        let neck_y = move |theta: f32| line - drop * smooth(0.1, 1.0, theta.cos());
        let mut mesh = Mesh::default();
        if matches!(spec.collar, Collar::Stand | Collar::Fold | Collar::Lapel) {
            let gap = match spec.collar {
                Collar::Lapel => 0.85,
                Collar::Fold => 0.16,
                _ => 0.07,
            };
            const N: usize = 48;
            let mut previous: Option<Vec<u32>> = None;
            for i in 0..=N {
                let theta = gap + (TAU - 2.0 * gap) * i as f32 / N as f32;
                let d = heading(theta);
                let y = neck_y(theta);
                let base = surface(field, vec3(0.0, y - 0.004, 0.0), d);
                let radius = vec3(base.x, 0.0, base.z).length();
                // How near the front ends: where the points of a shirt collar are.
                let front = (PI - (theta - PI).abs() - gap).max(0.0);
                let tip = if spec.collar == Collar::Fold { (1.0 - front / 0.75).max(0.0) } else { 0.0 };
                let mut row = vec![base + d * 0.002];
                if spec.collar == Collar::Stand {
                    let high = surface(field, vec3(0.0, y + 0.012, 0.0), d);
                    let r = vec3(high.x, 0.0, high.z).length().min(radius).max(radius * 0.82);
                    row.push(vec3(d.x * (r + 0.0025), y + 0.012, d.z * (r + 0.0025)));
                    row.push(vec3(d.x * (r + 0.0035), y + 0.026, d.z * (r + 0.0035)));
                } else {
                    let stand = if spec.collar == Collar::Fold { 0.016 } else { 0.012 };
                    row.push(vec3(d.x * (radius + 0.003), y + stand, d.z * (radius + 0.003)));
                    let width = if spec.collar == Collar::Fold { 0.022 + 0.032 * tip } else { 0.024 };
                    let fall = if spec.collar == Collar::Fold { 0.010 + 0.030 * tip } else { 0.012 };
                    let out = vec3(d.x * (radius + width), y - fall, d.z * (radius + width));
                    let on = project(&**field, out, 0.0);
                    let n = gradient(&**field, on).normalize_or(Vec3::Y);
                    let mid = (row[1] + on + n * 0.008) / 2.0 + vec3(d.x, 0.4, d.z) * 0.006;
                    row.push(mid);
                    row.push(on + n * 0.006);
                }
                let now: Vec<u32> = row.into_iter().map(|p| mesh.vertex(p, d)).collect();
                if let Some(before) = &previous {
                    for k in 0..now.len() - 1 {
                        mesh.quad(before[k], now[k], now[k + 1], before[k + 1]);
                    }
                }
                previous = Some(now);
            }
            normals_from_faces(&mut mesh);
        }
        if spec.collar == Collar::Lapel {
            if let Some(width) = self.front_width() {
                let (top, bottom) = (neck_y(0.9) - 0.004, self.form.chest_joint.y - 0.015);
                for side in [-1.0f32, 1.0] {
                    const N: usize = 14;
                    let mut previous: Option<[u32; 3]> = None;
                    for i in 0..=N {
                        let t = i as f32 / N as f32;
                        let y = top + (bottom - top) * t;
                        // Widest a third down, with a notch above that.
                        let wide = 0.010 + 0.038 * smooth(1.0, 0.35, t) - 0.020 * smooth(0.12, 0.02, (t - 0.2).abs());
                        let on = |x: f32| {
                            let mut z = -0.34;
                            while z < 0.0 && field(vec3(x * side, y, z)) > 0.0 {
                                z += 0.004;
                            }
                            let p = project(&**field, vec3(x * side, y, z), 0.0);
                            let n = gradient(&**field, p).normalize_or(Vec3::NEG_Z);
                            (p, n)
                        };
                        let w = width(y);
                        let ((a, na), (b, nb), (c, nc)) = (on(w + 0.001), on(w + wide * 0.5), on(w + wide));
                        let now = [mesh.vertex(a + na * 0.004, na), mesh.vertex(b + nb * 0.008, nb), mesh.vertex(c + nc * 0.0035, nc)];
                        if let Some(before) = previous {
                            for k in 0..2 {
                                if side < 0.0 {
                                    mesh.quad(before[k], before[k + 1], now[k + 1], now[k]);
                                } else {
                                    mesh.quad(before[k], now[k], now[k + 1], before[k + 1]);
                                }
                            }
                        }
                        previous = Some(now);
                    }
                }
            }
        }
        self.add("collar", Role::Trim, spec.trim, mesh, Skin::Body, Vec::new());
    }

    fn buttons(&mut self, field: &Field, low: f32, high: f32) {
        let mut mesh = Mesh::default();
        let count = 3 + ((high - low) / 0.14) as usize;
        for i in 0..count {
            let y = high - (high - low) * (i as f32 + 0.5) / count as f32;
            let x = self.front_width().map_or(0.0, |w| w(y) + if w(y) > 0.002 { 0.012 } else { 0.0 });
            let p = surface(field, vec3(x, y, 0.0), Vec3::NEG_Z);
            let n = gradient(&**field, p).normalize_or(Vec3::NEG_Z);
            let u = n.cross(Vec3::Y).normalize_or(Vec3::X);
            let v = u.cross(n);
            let centre = mesh.vertex(p + n * 0.006, n);
            let rim: Vec<u32> = (0..8).map(|k| {
                let a = k as f32 / 8.0 * TAU;
                mesh.vertex(p + n * 0.003 + (u * a.cos() + v * a.sin()) * 0.0085, n)
            }).collect();
            for k in 0..8 {
                mesh.tri(centre, rim[k], rim[(k + 1) % 8]);
            }
        }
        self.add("button", Role::Trim, self.spec.trim, mesh, Skin::Body, Vec::new());
    }

    // ---- Shirt, jacket and the top of a coat ---------------------------------------------------

    fn top(&mut self) {
        let spec = self.spec;
        let form = self.form.clone();
        let coat = spec.kind == Kind::Coat;
        let base = match spec.kind {
            Kind::Shirt => 0.002,
            Kind::Jacket => 0.0075,
            _ => 0.009,
        };
        let off = base + spec.looseness * 0.016;
        // A coat's skirt is separate, and covers where its body is cut off.
        let hem = if coat { form.spine.y - 0.055 } else { self.down(spec.length) };
        // Ease in cm round the chest, waist and hips: a fitted shirt 2-4 at the chest and 3-6 at the
        // waist, a tailored jacket 6-10 at the chest and a shaped waist (circumference is 2 pi times this).
        let waist_cut = match spec.kind {
            Kind::Jacket => 0.85,
            Kind::Shirt => 0.6,
            _ => 0.0,
        };
        let waist_y = form.spine.y;
        let skin: Field = {
            let form = form.clone();
            Arc::new(move |p| {
                let at = smooth(0.1, 0.0, (p.y - waist_y).abs());
                form.body(p) - off * (1.0 - waist_cut * at) - form.ease(p)
            })
        };
        let close = over(skin, &self.layers, false);
        let chest = form.chest_joint.y + 0.10;
        let bottom = hem.min(form.spine.y - 0.06) - 0.03;
        let mut hanging = Radial::of(&close, chest, bottom, 24);
        let fitted = hanging.clone();
        hanging.taut_around();
        hanging.taut_down();
        let drape = if coat { (spec.looseness * 1.25).min(0.92) } else { (spec.looseness * 0.3).min(0.3) };
        let hips = form.leg_line[0].y + 0.02;
        // A hem that stays above the crotch is not carried round the legs: it follows the body.
        let round_legs = if hem < form.crotch + 0.05 || coat { 1.0 } else { 0.0 };
        let field: Field = Arc::new(move |p| {
            let d = close(p);
            if p.y >= chest || p.y <= bottom - 0.01 {
                return d;
            }
            let theta = theta_of(p);
            // Below the hips the hem goes round both legs, however close the cloth.
            let how = drape.max(smooth(hips + 0.03, hips - 0.03, p.y) * round_legs);
            let r = fitted.at(theta, p.y) * (1.0 - how) + hanging.at(theta, p.y) * how;
            if r <= 0.0 { d } else if coat { d.min((p.x * p.x + p.z * p.z).sqrt() - r) } else { smin(d, (p.x * p.x + p.z * p.z).sqrt() - r, 0.02) }
        });

        let (line, drop) = self.neckline();
        let neck_cut: Cut = {
            let form = form.clone();
            Arc::new(move |p| {
                // Measured at the skin under the cloth: where the shoulder slopes up into the
                // neck, cloth lifted off it along its normal would otherwise be cut above skin
                // that is still below the line.
                let d = form.body(p);
                let q = if d > 0.0 && d < 0.04 { p - gradient(&|v| form.body(v), p).normalize_or(Vec3::ZERO) * d } else { p };
                let front = smooth(0.1, 1.0, -q.z / (q.x * q.x + q.z * q.z).sqrt().max(1e-4));
                line - drop * front - q.y
            })
        };
        let hem_cut: Cut = Arc::new(move |p| p.y - hem);
        let mut cuts = vec![neck_cut.clone()];
        let width = self.front_width();
        let tip = form.chest_joint.y - 0.015;
        let front_cut: Option<Cut> = width.clone().map(|w| {
            Arc::new(move |p: Vec3| {
                let half = w(p.y);
                // Below the point of the V nothing is open, so nothing there may pass for an edge.
                if half < 0.0015 && p.y < tip - 0.03 { 1.0 } else { (p.x.abs() - half).max(p.z) }
            }) as Cut
        });
        cuts.extend(front_cut.clone());
        if spec.sleeve <= 0.0 {
            let sleeve_room = over({
                let form = form.clone();
                Arc::new(move |p| form.arm(p) - off)
            }, &self.layers, true);
            let armpit = form.arm_line[0].y - 0.085;
            cuts.push(Arc::new(move |p| (sleeve_room(p) - 0.004).max((armpit - p.y) * 0.5)));
        }
        let (low, high) = self.bounds_body(hem - 0.03, form.neck.y + 0.05);
        let mut mesh = net(&field, self.axes(low, high, 0.0175, None, true, false));
        for f in cuts.iter().chain([&hem_cut]) {
            mesh = clip(&mesh, &**f);
        }

        let mut trim = Mesh::default();
        let mut openings = cuts.clone();
        if !coat {
            openings.push(hem_cut.clone());
            let hem_band = band(&mesh, &field, &*hem_cut, 0.018, 0.0018);
            append(&mut trim, &hem_band);
        }
        if spec.collar == Collar::Crew || spec.collar == Collar::None {
            let wide = if spec.collar == Collar::Crew { 0.016 } else { 0.008 };
            append(&mut trim, &band(&mesh, &field, &*neck_cut, wide, 0.002));
        }
        for f in cuts.iter().skip(1) {
            // The edges of the front and the armholes.
            append(&mut trim, &band(&mesh, &field, &**f, 0.012, 0.0022));
        }

        let mut folds = Mesh::default();
        if spec.folds > 0.0 {
            let w = spec.folds * (0.007 + 0.009 * spec.looseness);
            let at = |theta: f32, y: f32| surface(&field, vec3(0.0, y, 0.0), heading(theta.to_radians()));
            let (c, s) = (form.chest_joint.y, form.spine.y);
            for side in [-1.0f32, 1.0] {
                let a = |theta: f32| (theta * side).rem_euclid(360.0);
                stroke(&mut folds, &field, &[at(a(82.0), c + 0.095), at(a(55.0), c + 0.045), at(a(30.0), c + 0.022)], w);
                if s - 0.01 > hem {
                    stroke(&mut folds, &field, &[at(a(100.0), s + 0.045), at(a(75.0), s + 0.030), at(a(42.0), s + 0.044)], w);
                    stroke(&mut folds, &field, &[at(a(97.0), s + 0.008), at(a(68.0), s + 0.012)], w * 0.7);
                    stroke(&mut folds, &field, &[at(a(110.0), s + 0.04), at(a(145.0), s + 0.012)], w * 0.8);
                }
            }
            // The line the front closes on.
            if spec.open <= 0.02 {
                let end = (hem + 0.02).max(form.spine.y - 0.08);
                let start = if spec.collar == Collar::Lapel { form.chest_joint.y - 0.015 } else { line - drop - 0.012 };
                let path: Vec<Vec3> = (0..=6).map(|i| surface(&field, vec3(0.012, start + (end - start) * i as f32 / 6.0, 0.0), Vec3::NEG_Z)).collect();
                stroke(&mut folds, &field, &path, 0.0045);
            }
        }
        self.add("fold", Role::Fold, spec.shade, folds, Skin::Body, Vec::new());
        self.add("band", Role::Trim, spec.trim, trim, Skin::Body, Vec::new());
        self.add("torso", Role::Cloth, spec.color, mesh, Skin::Body, openings);
        self.collar(&field);
        if spec.kind != Kind::Shirt && spec.open <= 0.3 || spec.kind == Kind::Shirt && spec.collar == Collar::Fold && spec.open <= 0.02 {
            let high = if spec.collar == Collar::Lapel { form.chest_joint.y - 0.015 } else { line - drop - 0.02 };
            let low = (hem + 0.03).max(form.spine.y - 0.06);
            if high - low > 0.05 {
                self.buttons(&field, low, high);
            }
        }
        let covers: Vec<Cut> = cuts.iter().cloned().chain([hem_cut]).collect();
        self.layers.push(Layer { garment: self.garment, hangs: false, arm: false, field: field.clone(), cover: Arc::new(move |p| covers.iter().fold(f32::MAX, |m, f| m.min(f(p)))) });
        self.sleeves(off * 0.9);
    }

    // ---- Trousers, shorts and the bodysuit -----------------------------------------------------

    fn legs(&mut self) {
        let spec = self.spec;
        let form = self.form.clone();
        let suit = spec.kind == Kind::Bodysuit;
        let off = if suit { 0.0034 } else { 0.0055 + spec.looseness * 0.012 };
        let hem = if suit {
            let top = form.crotch - 0.035;
            top + (self.down(0.985) - top) * spec.length
        } else {
            self.down(spec.length)
        };
        let own: Field = if suit {
            let form = form.clone();
            Arc::new(move |p| form.body(p) - off - form.ease(p))
        } else {
            let hip = form.leg_line[0].y;
            let end = (hip - hem).max(0.16);
            let tube = self.straight(false, off, 0.13, end, spec.looseness, spec.flare * 0.06);
            let form = form.clone();
            Arc::new(move |p| {
                let d = form.body(p) - off - form.ease(p);
                if p.y > form.crotch + 0.02 { d } else { smin(d, tube(p), 0.01) }
            })
        };
        let composed = over(own, &self.layers, false);
        let crotch = form.crotch;
        // The two legs are kept apart, or lifting one would drag the other. A cage's crotch is
        // a rounded saddle, not a notch: a slot cut level 4 mm under its lowest point would
        // leave cloth thinner than the grid under the rest of it, and a hole. There the slot
        // follows the saddle front to back, 4 mm under the skin: the same for every garment,
        // so the slot of one pair of legs lies on that of the pair over it, and more than a
        // grid cell above the underside of any cloth that stands 12 mm or more off the skin.
        // It stops 8 mm over the lowest point: higher, where the saddle turns up into the front
        // and the back, it would split the cloth there instead of the cloth between the legs.
        let saddle: Option<(Vec<f32>, f32)> = form.on_cage().then(|| {
            let gap = 0.004;
            let low = (0..=64).map(|k| {
                let z = -0.08 + k as f32 * 0.0025;
                let mut y = crotch + 0.08;
                if form.body(vec3(0.0, y, z)) >= 0.0 {
                    return crotch - 0.004;
                }
                while y > crotch - 0.05 && form.body(vec3(0.0, y - 0.001, z)) < 0.0 {
                    y -= 0.001;
                }
                (y - gap).min(crotch + 0.008)
            }).collect();
            (low, gap)
        });
        let field: Field = Arc::new(move |p| {
            let d = composed(p);
            let top = match &saddle {
                Some((low, _)) => {
                    let k = ((p.z + 0.08) / 0.0025).clamp(0.0, 64.0);
                    let (a, t) = ((k as usize).min(63), k.fract());
                    let at = if k >= 64.0 { low[64] } else { low[a] * (1.0 - t) + low[a + 1] * t };
                    at.max(crotch - 0.004)
                }
                None => crotch - 0.004,
            };
            if p.y < top { d.max(0.0035 - p.x.abs()) } else { d }
        });
        let waist = if suit { None } else { Some(self.waist(spec.rise)) };
        let hem_cut: Cut = Arc::new(move |p| p.y - hem);
        let mut cuts: Vec<Cut> = vec![hem_cut.clone()];
        let (line, drop) = self.neckline();
        let neck_cut: Cut = Arc::new(move |p| {
            let front = smooth(0.1, 1.0, -p.z / (p.x * p.x + p.z * p.z).sqrt().max(1e-4));
            line - drop * front - p.y
        });
        match waist {
            Some(w) => cuts.push(Arc::new(move |p| w - p.y)),
            None => cuts.push(neck_cut.clone()),
        }
        if suit && spec.sleeve <= 0.0 {
            let room = over({
                let form = form.clone();
                Arc::new(move |p| form.arm(p) - off)
            }, &self.layers, true);
            let armpit = form.arm_line[0].y - 0.085;
            // Wider than the cloth's own offset: on a cage the trunk ends in a thin ridge over
            // the top of the shoulder, and cloth on that ridge sags into the trunk between corners.
            let wide = 0.006;
            cuts.push(Arc::new(move |p| (room(p) - wide).max((armpit - p.y) * 0.5)));
        }
        let top = waist.unwrap_or(form.neck.y + 0.03);
        let (low, high) = self.bounds_body(hem - 0.03, top + 0.03);
        let mut mesh = net(&field, self.axes(low, high, if suit { 0.0165 } else { 0.0170 }, None, true, true));
        if self.form.on_cage() {
            // As for sleeves: under the arm the cage's trunk field steps inside the skin, and a
            // grid cell over the step leaves corners in the body. Each is walked out onto the cloth.
            let form = self.form.clone();
            for p in mesh.positions.iter_mut().filter(|p| form.body(**p) < -0.001) {
                for _ in 0..5 {
                    *p = project(&*field, *p, 0.0);
                }
            }
        }
        for f in &cuts {
            mesh = clip(&mesh, &**f);
        }

        if self.form.on_cage() {
            // The cut's own new corners lie between two kept ones and can fall a few millimetres
            // into the trunk where the armhole meets it: each is lifted just clear of the skin.
            // Deeper corners are not the cut's, and lifting them tears the armhole open.
            let form = self.form.clone();
            for p in mesh.positions.iter_mut() {
                let d = form.body(*p);
                if d < -0.001 && d > -0.009 {
                    *p += gradient(&|v| form.body(v), *p).normalize_or(Vec3::ZERO) * (0.0015 - d);
                    // Lifted past a cut (over the top of the shoulder), it is put back on that cut.
                    for c in &cuts {
                        if c(*p) < 0.0 {
                            *p = project(&**c, *p, 0.0);
                        }
                    }
                }
            }
        }
        let mut trim = Mesh::default();
        match waist {
            Some(_) => {
                append(&mut trim, &band(&mesh, &field, &*cuts[1], 0.032, 0.0022));
                append(&mut trim, &band(&mesh, &field, &*cuts[0], 0.016, 0.0018));
            }
            None => {
                for f in &cuts {
                    append(&mut trim, &band(&mesh, &field, &**f, 0.012, 0.002));
                }
                // A seam down each side, which is what makes a suit read as one.
                for side in [-1.0f32, 1.0] {
                    let path: Vec<Vec3> = (0..=10).map(|i| {
                        let y = form.chest_joint.y + 0.07 + (form.crotch - 0.01 - form.chest_joint.y - 0.07) * i as f32 / 10.0;
                        surface(&field, vec3(0.0, y, 0.0), heading(side * 1.25))
                    }).collect();
                    for pair in path.windows(2) {
                        stroke_even(&mut trim, &field, pair[0], pair[1], 0.011);
                    }
                }
            }
        }

        let mut folds = Mesh::default();
        if spec.folds > 0.0 {
            let w = spec.folds * if suit { 0.006 } else { 0.007 + 0.008 * spec.looseness };
            let torso = |theta: f32, y: f32| surface(&field, vec3(0.0, y, 0.0), heading(theta.to_radians()));
            let knee = form.leg_line[1].y;
            for side in [-1.0f32, 1.0] {
                let a = |theta: f32| (theta * side).rem_euclid(360.0);
                // Pulled from the crotch to the hips, front and back.
                stroke(&mut folds, &field, &[torso(a(8.0), crotch + 0.030), torso(a(32.0), crotch + 0.050), torso(a(55.0), crotch + 0.095)], w);
                if !suit {
                    stroke(&mut folds, &field, &[torso(a(172.0), crotch + 0.01), torso(a(140.0), crotch + 0.005), torso(a(115.0), crotch + 0.035)], w);
                }
                let leg = |y: f32, degrees: f32| {
                    let s = along(&form.leg_line, vec3(form.leg_line[0].x, y, 0.0));
                    let (c, _) = on_line(&form.leg_line, s);
                    // Degrees from the front of the leg toward the outside.
                    let (sin, cos) = degrees.to_radians().sin_cos();
                    let p = surface(&field, vec3(-c.x.abs(), y, c.z), vec3(-sin, 0.0, -cos));
                    vec3(p.x * -side, p.y, p.z)
                };
                if hem < knee - 0.05 {
                    stroke(&mut folds, &field, &[leg(knee + 0.020, 140.0), leg(knee + 0.002, 180.0), leg(knee + 0.014, 225.0)], w);
                    stroke(&mut folds, &field, &[leg(knee - 0.030, 220.0), leg(knee - 0.018, 185.0), leg(knee - 0.026, 150.0)], w * 0.7);
                    stroke(&mut folds, &field, &[leg(knee + 0.035, 60.0), leg(knee - 0.005, 25.0), leg(knee - 0.008, -10.0)], w * 0.8);
                }
                if !suit && spec.length > 0.85 {
                    stroke(&mut folds, &field, &[leg(hem + 0.075, -60.0), leg(hem + 0.045, 0.0), leg(hem + 0.068, 45.0)], w);
                    stroke(&mut folds, &field, &[leg(hem + 0.038, 70.0), leg(hem + 0.022, 20.0), leg(hem + 0.034, -35.0)], w * 0.8);
                }
                if !suit && spec.length <= 0.55 {
                    stroke(&mut folds, &field, &[torso(a(20.0), crotch - 0.005), torso(a(45.0), crotch - 0.015)], w * 0.8);
                }
            }
        }
        self.add("fold", Role::Fold, spec.shade, folds, Skin::Body, Vec::new());
        self.add(if suit { "band" } else { "waistband" }, Role::Trim, spec.trim, trim, Skin::Body, Vec::new());
        self.add("cloth", Role::Cloth, spec.color, mesh, Skin::Body, cuts.clone());
        if suit && spec.collar != Collar::Crew && spec.collar != Collar::None {
            self.collar(&field);
        }
        self.layers.push(Layer { garment: self.garment, hangs: false, arm: false, field, cover: Arc::new(move |p| cuts.iter().fold(f32::MAX, |m, f| m.min(f(p)))) });
        if suit {
            self.sleeves(off);
        }
    }

    // ---- Stockings and gloves -------------------------------------------------------------------

    fn stockings(&mut self) {
        let spec = self.spec;
        let form = self.form.clone();
        let top = self.down(spec.top);
        let own: Field = {
            let form = form.clone();
            Arc::new(move |p| form.leg(p) - 0.0028 - form.ease(p))
        };
        let composed = over(own, &self.layers, false);
        let field: Field = Arc::new(move |p| composed(p).max(p.x + 0.0025));
        let cut: Cut = Arc::new(move |p| top - p.y);
        let hip = form.leg_line[0];
        let low = vec3(hip.x - 0.17, -0.012, form.leg_line[3].z - 0.14);
        let high = vec3(0.0, top + 0.03, 0.2);
        let mesh = clip(&net(&field, self.axes(low, high, 0.0145, Some((0.11, 0.0048)), false, false)), &*cut);
        let trim = band(&mesh, &field, &*cut, 0.028, 0.0018);
        let mirrored = |m: &Mesh| (m.clone(), m.mirrored());
        let (a, b) = mirrored(&trim);
        self.add("welt_left", Role::Trim, spec.trim, a, Skin::Body, Vec::new());
        self.add("welt_right", Role::Trim, spec.trim, b, Skin::Body, Vec::new());
        self.add_pair("cloth", Role::Cloth, spec.color, mesh, Skin::Body, vec![cut.clone()]);
        let both: Field = {
            let field = field.clone();
            Arc::new(move |p| field(left(p)))
        };
        self.layers.push(Layer { garment: self.garment, hangs: false, arm: false, field: both, cover: Arc::new(move |p| cut(p)) });
    }

    fn gloves(&mut self) {
        let spec = self.spec;
        let form = self.form.clone();
        let own: Field = {
            let form = form.clone();
            Arc::new(move |p| form.arm(p) - 0.0032 - form.ease(p))
        };
        let field = over(own, &self.layers, true);
        let s = self.wrist() * (1.0 - spec.length) - 0.022;
        let (cut, point, axis) = self.arm_cut(s, false);
        let (low, high) = self.bounds_arm();
        // Fingers are thin: not coarser than this, whatever the outfit's detail.
        let d = self.detail.max(1.0);
        // Up the forearm of a long glove the cloth is a plain tube: a coarser grid there.
        let hand_top = form.arm_line[2].y + 0.03;
        let rows = nodes(low.y, high.y, 0.013 / d, Some((hand_top, 0.0085 / d)));
        let mesh = clip(&net(&field, [nodes(low.x, high.x, 0.0055 / d, None), rows, nodes(low.z, high.z, 0.0085 / d, None)]), &*cut);
        let trim = band(&mesh, &field, &*cut, 0.024, 0.0022);
        let mut lines = Mesh::default();
        if spec.folds > 0.0 {
            // Three ribs on the back of the hand.
            let a = form.arm_line;
            let (k, hand) = (a[2], (a[3] - a[2]).normalize());
            let outer = (Vec3::NEG_X - hand * hand.dot(Vec3::NEG_X)).normalize();
            let ahead = hand.cross(outer).normalize();
            for i in [-1.0f32, 0.0, 1.0] {
                let at = |t: f32| surface(&field, k + hand * t + ahead * i * 0.011, outer);
                stroke(&mut lines, &field, &[at(0.022), at(0.048), at(0.072)], 0.0045 * spec.folds);
            }
        }
        let _ = (point, axis);
        self.add_pair("stitch", Role::Fold, spec.shade, lines, Skin::Arm, Vec::new());
        self.add_pair("cuff", Role::Trim, spec.trim, trim, Skin::Arm, Vec::new());
        self.add_pair("cloth", Role::Cloth, spec.color, mesh, Skin::Arm, vec![cut.clone()]);
        self.layers.push(Layer { garment: self.garment, hangs: false, arm: true, field, cover: Arc::new(move |p| cut(p)) });
    }

    // ---- What hangs: skirts and coat tails ------------------------------------------------------

    /// The shape of something hanging from `top` to `hem` round everything worn so far.
    fn hung(&self, off: f32, top: f32, hem: f32, slope: f32, yoke: f32) -> Radial {
        let form = self.form.clone();
        let own: Field = Arc::new(move |p| form.body(p) - off - form.ease(p));
        let close = over(own, &self.layers, false);
        let mut r = Radial::of(&close, top, hem, 28);
        r.taut_around();
        let tight = r.clone();
        r.hang(slope);
        r.taut_around();
        // A yoke: the top of the skirt keeps to the hips before the pleats open.
        for i in 0..r.rows.len() {
            let t = smooth(0.0, yoke.max(1e-4), i as f32 * r.step);
            for k in 0..AROUND {
                r.rows[i][k] = tight.rows[i][k] * (1.0 - t) + r.rows[i][k] * t;
            }
        }
        r
    }

    fn drape_layer(&mut self, radial: Radial, top: f32, hem: f32, open: Option<Arc<dyn Fn(f32) -> f32 + Send + Sync>>) -> Field {
        let radial = Arc::new(radial);
        let field: Field = Arc::new(move |p| (p.x * p.x + p.z * p.z).sqrt() - radial.at(theta_of(p), p.y));
        let cover: Field = Arc::new(move |p| {
            let t = theta_of(p);
            let gap = open.as_ref().map_or(1.0, |o| (PI - (t - PI).abs()) - o(p.y));
            (top - p.y).min(p.y - hem).min(gap)
        });
        self.layers.push(Layer { garment: self.garment, hangs: true, arm: false, field: field.clone(), cover });
        field
    }

    fn springs(&self, label: &str, points: impl Fn(f32, f32) -> Vec3, angles: &[f32], stiffness: f32) -> Vec<Value> {
        angles.iter().enumerate().map(|(i, &theta)| {
            let joints: Vec<[f32; 3]> = [0.25, 0.5, 0.75, 1.0].iter().map(|&t| points(theta, t).to_array()).collect();
            json!({
                "name": format!("{}_{}_{label}_{i}", self.garment + 1, self.spec.kind.name()),
                "parent": "hips",
                "joints": joints,
                "hit_radius": 0.022,
                "stiffness": stiffness,
                "drag": 0.4,
                "gravity": 0.15,
                "colliders": ["leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg"],
            })
        }).collect()
    }

    fn skirt(&mut self) -> Vec<Value> {
        let spec = self.spec;
        let top = self.waist(spec.rise);
        let hem = self.down(spec.length).min(top - 0.1);
        let off = 0.0065 + spec.looseness * 0.014;
        let radial = self.hung(off, top, hem, spec.flare * 0.5, 0.2);
        let pleats = spec.pleats as usize;
        const ROWS: usize = 18;
        let y = |row: usize| top + (hem - top) * row as f32 / ROWS as f32;
        // Columns round: with pleats, the raised edge and the sunk edge of each.
        let columns: Vec<(f32, f32)> = if pleats == 0 {
            (0..72).map(|i| (i as f32 / 72.0 * TAU, 0.0)).collect()
        } else {
            (0..pleats).flat_map(|i| {
                let at = |t: f32| (i as f32 + t) / pleats as f32 * TAU + PI / pleats as f32;
                [(at(0.0), 1.0), (at(0.38), 0.55), (at(0.76), 0.0)]
            }).collect()
        };
        let place = |theta: f32, raised: f32, row: usize| {
            let t = row as f32 / ROWS as f32;
            let depth = (0.017 + 0.2 * 0.017 * spec.flare) * smooth(0.06, 0.6, t);
            let r = radial.at(theta, y(row)) + raised * depth;
            heading(theta) * r + Vec3::Y * y(row)
        };
        let n = columns.len();
        let (mut lit, mut shaded) = (Mesh::default(), Mesh::default());
        for (c, &(theta, raised)) in columns.iter().enumerate() {
            let (next, next_raised) = columns[(c + 1) % n];
            // The face that turns back under the next pleat is drawn in the shade colour.
            let back = pleats > 0 && c % 3 == 2;
            let mesh = if back { &mut shaded } else { &mut lit };
            let first = mesh.positions.len() as u32;
            for row in 0..=ROWS {
                let (a, b) = (place(theta, raised, row), place(next, next_raised, row));
                mesh.vertex(a, heading(theta));
                mesh.vertex(b, heading(next));
            }
            for row in 0..ROWS as u32 {
                let at = first + row * 2;
                mesh.indices.extend([at, at + 2, at + 3, at, at + 3, at + 1]);
            }
        }
        if pleats == 0 {
            weld(&mut lit);
            normals_from_faces(&mut lit);
        } else {
            flat_pleat_normals(&mut lit);
            flat_pleat_normals(&mut shaded);
        }
        let openings: Vec<Cut> = vec![Arc::new(move |p| p.y - top), Arc::new(move |p| p.y - hem)];
        let mut band_mesh = Mesh::default();
        ring(&mut band_mesh, 72, &[top + 0.002, top - 0.014, top - 0.032], |theta, y| radial.at(theta, y) + 0.0035, 0.0, TAU);
        let mut folds = Mesh::default();
        let outline = radial.clone();
        let field = self.drape_layer(radial, top, hem, None);
        if spec.folds > 0.0 && pleats == 0 {
            for degrees in [20.0f32, 65.0, 115.0, 160.0, 200.0, 245.0, 295.0, 340.0] {
                let at = |t: f32, d: f32| {
                    let (theta, y) = (d.to_radians(), top + (hem - top) * t);
                    heading(theta) * outline.at(theta, y) + Vec3::Y * y
                };
                stroke(&mut folds, &field, &[at(1.0, degrees), at(0.65, degrees + 2.0), at(0.28, degrees + 3.0)], 0.022 * spec.folds);
            }
        }
        let angles: Vec<f32> = (0..8).map(|i| i as f32 / 8.0 * TAU).collect();
        let springs = self.springs("skirt", |theta, t| {
            let y = top + (hem - top) * t;
            heading(theta) * outline.at(theta, y) + Vec3::Y * y
        }, &angles, 0.5);
        self.add("waistband", Role::Trim, spec.trim, band_mesh, Skin::Drape, Vec::new());
        self.add("fold", Role::Fold, spec.shade, folds, Skin::Drape, Vec::new());
        self.add("panel", Role::Cloth, spec.color, lit, Skin::Drape, openings.clone());
        let under: [u8; 3] = if pleats > 0 { spec.shade } else { spec.color };
        self.add("pleat", Role::Cloth, under, shaded, Skin::Drape, openings);
        springs
    }

    fn tails(&mut self) -> Vec<Value> {
        let spec = self.spec;
        let form = self.form.clone();
        let top = form.spine.y;
        let hem = self.down(spec.length);
        // The coat's own body is already a layer: the tails go just outside it.
        let off = 0.009 + spec.looseness * 0.016;
        let radial = self.hung(off + 0.002, top, hem, 0.03 + spec.flare * 0.2, 0.0);
        let width = self.front_width();
        let open = spec.open;
        let shape = radial.clone();
        let half: Arc<dyn Fn(f32) -> f32 + Send + Sync> = Arc::new(move |y: f32| {
            let t = ((top - y) / (top - hem)).clamp(0.0, 1.0);
            let w = width.as_ref().map_or(0.0, |w| w(top));
            (w + 0.002 + t * (0.025 + open * 0.07)) / shape.at(0.0, y).max(0.05)
        });
        const ROWS: usize = 22;
        const N: usize = 72;
        let mut mesh = Mesh::default();
        for row in 0..=ROWS {
            let y = top + (hem - top) * row as f32 / ROWS as f32;
            let gap = half(y);
            for i in 0..=N {
                let theta = gap + (TAU - 2.0 * gap) * i as f32 / N as f32;
                mesh.vertex(heading(theta) * radial.at(theta, y) + Vec3::Y * y, heading(theta));
            }
        }
        // A vent up the back, so the legs can stride.
        const VENT: usize = 6;
        let vent_y = top + (hem - top) * VENT as f32 / ROWS as f32;
        for row in 0..ROWS {
            for i in 0..N {
                if row >= VENT && (33..39).contains(&i) {
                    continue;
                }
                let at = (row * (N + 1) + i) as u32;
                let below = at + N as u32 + 1;
                mesh.indices.extend([at, below, below + 1, at, below + 1, at + 1]);
            }
        }
        normals_from_faces(&mut mesh);
        let edge: Cut = {
            let half = half.clone();
            Arc::new(move |p| (PI - (theta_of(p) - PI).abs()) - half(p.y))
        };
        let vent_side: Cut = {
            let half = half.clone();
            Arc::new(move |p| {
                if p.y > vent_y + 0.01 {
                    return 1.0;
                }
                let g = half(p.y);
                let u = (theta_of(p) - g) / (TAU - 2.0 * g) * N as f32;
                ((u - 36.0).abs() - 3.0) * 0.012
            })
        };
        let vent_top: Cut = {
            let half = half.clone();
            Arc::new(move |p| {
                let g = half(p.y);
                let u = (theta_of(p) - g) / (TAU - 2.0 * g) * N as f32;
                if (u - 36.0).abs() <= 3.3 { p.y - vent_y } else { 1.0 }
            })
        };
        let openings: Vec<Cut> = vec![Arc::new(move |p| p.y - top), Arc::new(move |p| p.y - hem), edge, vent_side, vent_top];
        let mut trim = Mesh::default();
        let gap = half(top);
        ring(&mut trim, 72, &[top + 0.016, top, top - 0.016], |theta, y| radial.at(theta, y.min(top)) + 0.0042, gap, TAU - gap);
        for side in [false, true] {
            // Facing down each front edge.
            let mut previous: Option<[u32; 2]> = None;
            for row in 0..=ROWS {
                let y = top + (hem - top) * row as f32 / ROWS as f32;
                let g = half(y);
                let at = |d: f32| {
                    let theta = if side { TAU - g - d } else { g + d };
                    heading(theta) * (radial.at(theta, y) + 0.0035) + Vec3::Y * y
                };
                let now = [trim.vertex(at(0.0), heading(g)), trim.vertex(at(0.014 / radial.at(g, y)), heading(g))];
                if let Some(b) = previous {
                    if side {
                        trim.quad(b[0], b[1], now[1], now[0]);
                    } else {
                        trim.quad(b[0], now[0], now[1], b[1]);
                    }
                }
                previous = Some(now);
            }
        }
        ring(&mut trim, 72, &[hem + 0.026, hem + 0.001], |theta, y| radial.at(theta, y) + 0.003, half(hem), TAU - half(hem));
        let mut folds = Mesh::default();
        let outline = radial.clone();
        let field = self.drape_layer(radial, top, hem, Some(half.clone()));
        if spec.folds > 0.0 {
            for degrees in [55.0f32, 120.0, 160.0, 200.0, 240.0, 305.0] {
                let at = |t: f32, d: f32| {
                    let (theta, y) = (d.to_radians(), top + (hem - top) * t);
                    heading(theta) * outline.at(theta, y) + Vec3::Y * y
                };
                stroke(&mut folds, &field, &[at(0.96, degrees + 3.0), at(0.6, degrees), at(0.12, degrees - 2.0)], 0.024 * spec.folds);
            }
        }
        let angles = [0.5f32, 1.4, 2.4, PI, TAU - 2.4, TAU - 1.4, TAU - 0.5];
        let springs = self.springs("tail", |theta, t| {
            let y = top + (hem - top) * t;
            heading(theta) * outline.at(theta, y) + Vec3::Y * y
        }, &angles, 0.6);
        self.add("belt", Role::Trim, spec.trim, trim, Skin::Drape, Vec::new());
        self.add("fold", Role::Fold, spec.shade, folds, Skin::Drape, Vec::new());
        self.add("tails", Role::Cloth, spec.color, mesh, Skin::Drape, openings);
        springs
    }
}

fn append(to: &mut Mesh, from: &Mesh) {
    let first = to.positions.len() as u32;
    to.positions.extend(&from.positions);
    to.normals.extend(&from.normals);
    to.indices.extend(from.indices.iter().map(|i| i + first));
}

/// A straight strip of one width along the surface, for seams.
fn stroke_even(out: &mut Mesh, field: &Field, a: Vec3, b: Vec3, width: f32) {
    let mut pair = |p: Vec3| {
        let n = gradient(&**field, p).normalize_or(Vec3::Y);
        let across = n.cross(b - a).normalize_or_zero();
        let side = |s: f32| {
            let q = project(&**field, p + across * s * width / 2.0, 0.0);
            q + gradient(&**field, q).normalize_or(n) * 0.0018
        };
        [out.vertex(side(-1.0), n), out.vertex(side(1.0), n)]
    };
    let (from, to) = (pair(a), pair(b));
    out.quad(from[0], from[1], to[1], to[0]);
}

/// A band round the upright axis through the given heights, top first.
fn ring(mesh: &mut Mesh, n: usize, heights: &[f32], radius: impl Fn(f32, f32) -> f32, from: f32, to: f32) {
    let first = mesh.positions.len() as u32;
    for &y in heights {
        for i in 0..=n {
            let theta = from + (to - from) * i as f32 / n as f32;
            mesh.vertex(heading(theta) * radius(theta, y) + Vec3::Y * y, heading(theta));
        }
    }
    for row in 0..heights.len() - 1 {
        for i in 0..n {
            let at = first + (row * (n + 1) + i) as u32;
            let below = at + n as u32 + 1;
            mesh.indices.extend([at, below, below + 1, at, below + 1, at + 1]);
        }
    }
}

fn weld(mesh: &mut Mesh) {
    let mut found = std::collections::HashMap::new();
    let mut out = Mesh::default();
    for &i in &mesh.indices {
        let p = mesh.positions[i as usize];
        let key = [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i64);
        let at = *found.entry(key).or_insert_with(|| out.vertex(p, mesh.normals[i as usize]));
        out.indices.push(at);
    }
    *mesh = out;
}

fn normals_from_faces(mesh: &mut Mesh) {
    let mut sum = vec![Vec3::ZERO; mesh.positions.len()];
    for t in mesh.indices.chunks(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
        let n = (b - a).cross(c - a);
        for &i in t {
            sum[i as usize] += n;
        }
    }
    for (n, s) in mesh.normals.iter_mut().zip(sum) {
        // Keep to the side the builder said was out.
        let s = s.normalize_or(*n);
        *n = if s.dot(*n) < -0.2 { -s } else { s };
    }
}

/// Pleat faces are lit by the way they face, turned only partly from straight out, so that a
/// skirt reads as stripes and not as a saw.
fn flat_pleat_normals(mesh: &mut Mesh) {
    normals_from_faces(mesh);
    for (n, p) in mesh.normals.iter_mut().zip(&mesh.positions) {
        let out = vec3(p.x, 0.0, p.z).normalize_or(Vec3::Z);
        *n = (out * 1.5 + *n).normalize_or(out);
    }
}

/// The pieces of a garment sewn into one cloth: corners at one place become one corner.
/// Returns the corners, the triangles on them, and for each corner of each piece (in order) its place in the list.
pub fn weld_pieces(sheets: &[Sheet], pieces: &[usize]) -> (Vec<Vec3>, Vec<u32>, Vec<u32>) {
    let all: Vec<Vec3> = pieces.iter().flat_map(|&i| sheets[i].mesh.positions.iter().copied()).collect();
    let joined = super::shell::weld_map(&all, WELD);
    let mut slot: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut unique: Vec<Vec3> = Vec::new();
    let mut at = Vec::with_capacity(all.len());
    for (k, &j) in joined.iter().enumerate() {
        let u = *slot.entry(j).or_insert_with(|| {
            unique.push(all[k]);
            (unique.len() - 1) as u32
        });
        at.push(u);
    }
    let mut indices: Vec<u32> = Vec::new();
    let mut offset = 0usize;
    for &i in pieces {
        indices.extend(sheets[i].mesh.indices.iter().map(|&v| at[offset + v as usize]));
        offset += sheets[i].mesh.positions.len();
    }
    (unique, indices, at)
}

/// Hanging cloth is let go at the waist and falls under gravity on the body and what is
/// worn under it (see `cloth.rs`); what it settles to is the rest shape. Trims and drawn
/// folds of the same garment follow the cloth they lie on.
/// Compliance (m/N) of the hold that pressed pleats keep to their cut shape: a few millimetres under their own weight.
pub const PLEAT_MEMORY: f32 = 3.0;

/// How near the arm's skin, metres, the body's cloth starts to follow the arm.
const ARMHOLE_REACH: f32 = 0.02;

fn drape_on_body(form: &Arc<Form>, under: &[Layer], sheets: &mut [Sheet], garment: usize, spec: &Garment) -> Option<Field> {
    let fabric = spec.cloth()?;
    let hung: Vec<usize> = (0..sheets.len()).filter(|&i| sheets[i].garment == garment && sheets[i].drape).collect();
    if hung.is_empty() {
        return None;
    }
    let body: Field = over(
        {
            let form = form.clone();
            Arc::new(move |p| form.body(p))
        },
        under,
        false,
    );
    // One cloth for the garment, its pieces sewn: corners at one place are one corner.
    let pieces: Vec<usize> = hung.iter().copied().filter(|&i| sheets[i].role == Role::Cloth).collect();
    let (unique, indices, at) = weld_pieces(sheets, &pieces);
    let top = unique.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let mut cloth = super::cloth::Cloth::new(&unique, &unique, &indices, fabric);
    for (k, p) in unique.iter().enumerate() {
        if p.y > top - 0.004 {
            cloth.pin(k);
        } else if spec.pleats > 0 && spec.kind == Kind::Skirt {
            // Pressed pleats remember their shape: a soft hold to where they were cut.
            cloth.anchor[k] = Some((*p, PLEAT_MEMORY));
        }
    }
    super::cloth::settle(&mut cloth, &body, 0.009, 90);
    let mut moved: Vec<(Vec<Vec3>, Vec<Vec3>)> = Vec::new();
    let mut offset = 0usize;
    for &i in &pieces {
        let before = sheets[i].mesh.positions.clone();
        let after: Vec<Vec3> = (0..before.len()).map(|v| cloth.pos[at[offset + v] as usize]).collect();
        offset += before.len();
        sheets[i].mesh.positions = after.clone();
        moved.push((before, after));
    }
    // How far out the settled cloth lies from the cut one, by angle and height, for the layers over it.
    const NT: usize = 48;
    const NY: usize = 40;
    let (lo, hi) = moved.iter().flat_map(|m| m.0.iter()).fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
    let mut sum = vec![0.0f32; NT * NY];
    let mut num = vec![0u32; NT * NY];
    let bin = move |p: Vec3| {
        let t = ((theta_of(p) / TAU * NT as f32) as usize).min(NT - 1);
        let y = (((p.y - lo) / (hi - lo).max(1e-4) * NY as f32).max(0.0) as usize).min(NY - 1);
        t * NY + y
    };
    for (before, after) in &moved {
        for (b, a) in before.iter().zip(after) {
            let k = bin(*b);
            sum[k] += (a.x * a.x + a.z * a.z).sqrt() - (b.x * b.x + b.z * b.z).sqrt();
            num[k] += 1;
        }
    }
    let mut table: Vec<f32> = (0..NT * NY).map(|k| if num[k] > 0 { sum[k] / num[k] as f32 } else { 0.0 }).collect();
    // Smoothed, so that what lies over the cloth rides its swell and not its pleats and wrinkles.
    for _ in 0..4 {
        let before = table.clone();
        for t in 0..NT {
            for y in 0..NY {
                let mut acc = 0.0;
                let mut w = 0.0;
                for dt in [NT - 1, 0, 1] {
                    for dy in [-1i32, 0, 1] {
                        let yy = (y as i32 + dy).clamp(0, NY as i32 - 1) as usize;
                        acc += before[(t + dt) % NT * NY + yy];
                        w += 1.0;
                    }
                }
                table[t * NY + y] = acc / w;
            }
        }
    }
    let delta: Field = Arc::new(move |p: Vec3| if p.y < lo - 0.02 || p.y > hi + 0.02 { 0.0 } else { table[bin(p)] });
    for &i in &hung {
        if sheets[i].role == Role::Cloth {
            continue;
        }
        for p in sheets[i].mesh.positions.iter_mut() {
            let mut best = (f32::MAX, Vec3::ZERO);
            for (before, after) in &moved {
                for (b, a) in before.iter().zip(after) {
                    let d = b.distance_squared(*p);
                    if d < best.0 {
                        best = (d, *a - *b);
                    }
                }
            }
            *p += best.1;
        }
    }
    Some(delta)
}

/// Weights averaged with those of the neighbours a few times over, as far as `amount` says.
fn smooth_weights(mesh: &Mesh, weights: &mut [Weights], rounds: usize, amount: impl Fn(Vec3) -> f32) {
    let n = weights.len();
    let mut near: Vec<Vec<u32>> = vec![Vec::new(); n];
    for t in mesh.indices.chunks(3) {
        for k in 0..3 {
            near[t[k] as usize].push(t[(k + 1) % 3]);
            near[t[(k + 1) % 3] as usize].push(t[k]);
        }
    }
    let mut dense: Vec<[f32; 19]> = weights.iter().map(|w| {
        let mut d = [0.0; 19];
        for &(b, x) in w {
            d[b as usize] += x;
        }
        d
    }).collect();
    for _ in 0..rounds {
        let before = dense.clone();
        for i in 0..n {
            if near[i].is_empty() {
                continue;
            }
            for b in 0..19 {
                let mean = near[i].iter().map(|&j| before[j as usize][b]).sum::<f32>() / near[i].len() as f32;
                dense[i][b] = 0.5 * before[i][b] + 0.5 * mean;
            }
        }
    }
    for ((w, d), &p) in weights.iter_mut().zip(&dense).zip(&mesh.positions) {
        let t = amount(p);
        let mut list: Vec<(u8, f32)> = d.iter().enumerate().map(|(b, &x)| (b as u8, x * t)).collect();
        list.extend(w.iter().map(|&(b, x)| (b, x * (1.0 - t))));
        *w = pack(&list);
    }
}

pub fn make(form: Form, garments: Vec<Garment>, detail: f32) -> Outfit {
    let form = Arc::new(form);
    let mut layers = Vec::new();
    let mut sheets = Vec::new();
    let mut springs = Vec::new();
    let timing = std::env::var_os("TAMETSUME_TIMING").is_some();
    for (garment, spec) in garments.iter().enumerate() {
        let start = std::time::Instant::now();
        let under = layers.len();
        let mut tailor = Tailor { form: form.clone(), layers, sheets, garment, spec, detail };
        let mut chains = Vec::new();
        match spec.kind {
            Kind::Shirt | Kind::Jacket => tailor.top(),
            Kind::Coat => {
                tailor.top();
                chains = tailor.tails();
            }
            Kind::Trousers | Kind::Shorts | Kind::Bodysuit => tailor.legs(),
            Kind::Skirt => chains = tailor.skirt(),
            Kind::Stockings => tailor.stockings(),
            Kind::Gloves => tailor.gloves(),
        }
        springs.push(chains);
        (layers, sheets) = (tailor.layers, tailor.sheets);
        fold_weights(&mut sheets, garment);
        if let Some(delta) = drape_on_body(&form, &layers[..under], &mut sheets, garment, spec) {
            for l in layers[under..].iter_mut().filter(|l| l.garment == garment && l.hangs) {
                let (old, delta) = (l.field.clone(), delta.clone());
                l.field = Arc::new(move |p| old(p) - delta(p).max(0.0) * 1.0 - 0.004);
            }
        }
        if timing {
            eprintln!("clothing: garment {} ({}) in {:.1} s", garment + 1, spec.kind.name(), start.elapsed().as_secs_f32());
        }
    }
    let _ = mirrored_bone;
    Outfit { detail, form, sheets, garments, springs, layers }
}

/// A fold or trim line drawn on a garment moves as the cloth under it: each of its points takes
/// the weights of the nearest point of that garment's own cloth, which were smoothed where the
/// skin's would jump across an armpit or crotch; weighed apart, a line on the side of the chest
/// can ride the arm and stretch out from the body as it rises.
fn fold_weights(sheets: &mut [Sheet], garment: usize) {
    // A line on the body follows the body's cloth, one on a sleeve the sleeve's.
    let cloth = |arm: bool| -> Vec<(Vec3, Weights)> {
        sheets
            .iter()
            .filter(|s| s.garment == garment && s.role == Role::Cloth && s.arm == arm)
            .flat_map(|s| s.mesh.positions.iter().copied().zip(s.weights.iter().copied()))
            .collect()
    };
    let (body, arm) = (cloth(false), cloth(true));
    for s in sheets.iter_mut().filter(|s| s.garment == garment && s.role == Role::Fold) {
        let cloth = if s.arm { &arm } else { &body };
        for (p, w) in s.mesh.positions.iter().zip(s.weights.iter_mut()) {
            if let Some(near) = cloth.iter().min_by(|a, b| a.0.distance_squared(*p).total_cmp(&b.0.distance_squared(*p))) {
                *w = near.1;
            }
        }
    }
}
