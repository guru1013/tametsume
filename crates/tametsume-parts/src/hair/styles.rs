//! The sections of a head of hair: cap, fringe, side locks, back, tails and plaits, spikes
//! and the one stray lock.

use super::geo::{
    Follow, Head, Node, Path, Section, Sheet, Tip, Vertex, add, along, direction, hairline, lock, path_length, sheet, taper, vary,
};
use super::spec::Spec;
use glam::{Vec3, vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tametsume_character::curve::{lerp, smooth, spline};

/// A string of spring joints through hanging hair, in the head's frame.
pub struct Chain {
    pub name: String,
    pub joints: Vec<Vec3>,
    pub stiffness: f32,
    pub drag: f32,
    pub radius: f32,
}

pub struct Hair<'a> {
    pub head: Head<'a>,
    pub spec: &'a Spec,
    pub sections: Vec<Section>,
    pub chains: Vec<Chain>,
}

/// A centre line that rides over the skull and then falls.
struct Fall {
    root_theta: f32,
    theta: f32,
    root_phi: f32,
    end_y: f32,
    /// Below this height the hair leaves the head and hangs.
    leave_y: f32,
    lift: f32,
    curl: f32,
    flare: f32,
    swell: f32,
    /// Which way it goes round the shoulders.
    toward: Vec3,
}

fn flat(v: Vec3) -> Vec3 {
    vec3(v.x, 0.0, v.z).normalize_or(Vec3::Z)
}

fn path(head: &Head, f: &Fall) -> Path {
    const STEPS: usize = 18;
    let stop = f.end_y.max(f.leave_y);
    let to = head.phi_at(f.theta, stop).min(f.root_phi - 0.05);
    let mut dense: Path = (0..=STEPS)
        .map(|i| {
            let k = i as f32 / STEPS as f32;
            let theta = lerp(f.root_theta, f.theta, smooth(0.0, 1.0, k.powf(0.6)));
            head.above(theta, lerp(f.root_phi, to, k), lerp(0.03, f.lift, smooth(0.0, 0.4, k)))
        })
        .collect();
    if f.end_y < stop - 1e-3 {
        let (from, out) = dense[STEPS];
        let radial = flat(out);
        let drop = from.y - f.end_y;
        let steps = ((drop / 0.045).ceil() as usize).clamp(4, 40);
        for i in 1..=steps {
            let k = i as f32 / steps as f32;
            let long = smooth(0.1, 0.9, drop);
            let spread = f.flare * 0.24 * long * k * k + f.swell * 0.08 * (k * PI * 0.9).sin() * (drop * 2.5).min(1.0);
            let wave = Vec3::Y.cross(radial) * (0.018 * smooth(0.6, 1.4, drop) * (k * 5.0 + f.theta * 3.0).sin());
            dense.push((from - Vec3::Y * (drop * k) + radial * spread + wave, radial));
        }
    }
    // Bend the end, keep out of the body, and take out the kinks that leaves.
    let whole = path_length(&dense).max(1e-4);
    let mut gone = 0.0;
    let mut before = dense[0].0;
    for (at, out) in dense.iter_mut() {
        gone += at.distance(before);
        before = *at;
        let t = ((gone / whole - 0.62) / 0.38).max(0.0).powi(2);
        *at -= flat(*out) * (f.curl * 0.12 * whole.min(1.0) * t);
        at.y += f.curl.abs() * 0.05 * whole.min(1.0) * t * t;
    }
    for pass in 0..3 {
        for (at, out) in dense.iter_mut().skip(1) {
            *at = head.clear(*at, f.lift.min(0.035), f.toward);
            if at.y < -0.5 {
                *out = flat(head.out(*at)).lerp(*out, 0.5).normalize_or(*out);
            }
        }
        if pass < 2 {
            let old: Vec<Vec3> = dense.iter().map(|p| p.0).collect();
            for i in 1..dense.len() - 1 {
                dense[i].0 = old[i] * 0.5 + (old[i - 1] + old[i + 1]) * 0.25;
            }
        }
    }
    dense
}

/// Where `p` is along a chain, in joints.
fn place(joints: &[Vec3], p: Vec3) -> f32 {
    let mut best = (f32::MAX, 0.0);
    for (i, w) in joints.windows(2).enumerate() {
        let ab = w[1] - w[0];
        let t = ((p - w[0]).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0);
        // The sheet is wide and the chain thin: height says more than sideways distance.
        let d = (p - (w[0] + ab * t)) * vec3(0.3, 1.0, 0.3);
        if d.length_squared() < best.0 {
            best = (d.length_squared(), i as f32 + t);
        }
    }
    best.1
}

/// Neighbouring chains of one curtain share the vertices between them.
fn between(chains: &[(usize, Vec<Vec3>)], u: f32, at: Vec3) -> [Option<Follow>; 2] {
    if chains.is_empty() {
        return [None; 2];
    }
    let n = chains.len();
    let x = (u * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
    let i = x.floor() as usize;
    let mix = x - i as f32;
    let tie = |i: usize, weight: f32| {
        let (chain, joints) = &chains[i];
        let s = place(joints, at);
        (weight > 0.01 && s > 1e-3).then_some(Follow { chain: *chain, at: s, weight })
    };
    [tie(i, 1.0 - mix), if i + 1 < n { tie(i + 1, mix) } else { None }]
}

impl Hair<'_> {
    fn lift(&self) -> f32 {
        0.045 + 0.04 * self.spec.num("volume")
    }

    fn chain(&mut self, name: String, joints: Vec<Vec3>, section: &str, radius: f32) -> (usize, Vec<Vec3>) {
        let stiffness = self.spec.num(&format!("{section}.stiffness"));
        let drag = self.spec.num(&format!("{section}.drag"));
        self.chains.push(Chain { name, joints: joints.clone(), stiffness, drag, radius });
        (self.chains.len() - 1, joints)
    }

    /// Chains down the part of a curtain that hangs below `top`.
    fn curtain(&mut self, section: &'static str, name: &str, count: usize, top: f32, column: impl Fn(f32) -> Path) -> Vec<(usize, Vec<Vec3>)> {
        let mut out = Vec::new();
        for k in 0..count {
            let line = column((k as f32 + 0.5) / count as f32);
            let Some(first) = line.iter().position(|p| p.0.y < top) else { continue };
            let hanging = &line[first.saturating_sub(1)..];
            let length = path_length(hanging);
            if length < 0.2 {
                continue;
            }
            let joints = ((length / 0.35).ceil() as usize + 1).clamp(3, 7);
            let lengths: Vec<f32> = std::iter::once(0.0)
                .chain(hanging.windows(2).scan(0.0, |sum, w| {
                    *sum += w[0].0.distance(w[1].0);
                    Some(*sum)
                }))
                .collect();
            let points = (0..joints).map(|j| along(hanging, &lengths, j as f32 / (joints - 1) as f32).0).collect();
            out.push(self.chain(format!("{name}_{k}"), points, section, 0.05));
        }
        out
    }

    pub fn cap(&mut self) {
        const COLUMNS: usize = 49;
        const ROWS: usize = 13;
        let mut section = Section { name: "cap", ..Default::default() };
        let mut vertices = Vec::new();
        for c in 0..COLUMNS {
            let theta = TAU * (c % (COLUMNS - 1)) as f32 / (COLUMNS - 1) as f32;
            let from = self.head.phi_at(theta, hairline(theta) - 0.012);
            for r in 0..ROWS {
                let k = r as f32 / (ROWS - 1) as f32;
                let off = lerp(0.007, 0.024, smooth(0.0, 0.3, k));
                vertices.push(Vertex::still(self.head.above(theta, lerp(from, FRAC_PI_2, k), off).0));
            }
        }
        let mut faces = Vec::new();
        for c in 0..COLUMNS - 1 {
            for r in 0..ROWS - 1 {
                let i = |c: usize, r: usize| c * ROWS + r;
                faces.push([i(c, r), i(c + 1, r), i(c + 1, r + 1)]);
                faces.push([i(c, r), i(c + 1, r + 1), i(c, r + 1)]);
            }
        }
        add(&mut section.lit, &vertices, &faces, 0.5);
        self.sections.push(section);
    }

    pub fn bangs(&mut self) {
        let s = self.spec;
        let style = s.text("bangs.style");
        if style == "none" {
            return;
        }
        let (length, volume, curl, part) = (s.num("bangs.length"), s.num("bangs.volume"), s.num("bangs.curl"), s.num("bangs.part"));
        let clumps = s.whole("bangs.clumps");
        let tip = Tip::of(s.text("bangs.tip"));
        let end = 0.5 - length;
        let lift = self.lift() + 0.012;
        let notch = match tip {
            Tip::Pointed => 0.085,
            Tip::Round => 0.055,
            Tip::Blunt => 0.035,
        };
        let shape = |clumps: usize, notch: f32| Sheet { clumps, tip, notch, relief: 0.022, depth: 0.012 + 0.045 * volume, ring: false, soft: 0.55, under: false, toward: Vec3::Z };
        let fall = |root: f32, theta: f32, end_y: f32, lift: f32| Fall {
            root_theta: root,
            theta,
            root_phi: 1.2,
            end_y,
            leave_y: -0.42,
            lift,
            curl: curl * 0.5,
            flare: 0.0,
            swell: 0.0,
            toward: Vec3::Z,
        };
        let head = &self.head;
        let mut section = Section { name: "bangs", ..Default::default() };
        let still = |_: f32, _: Vec3, _: f32| [None; 2];
        match style {
            "parted" => {
                let split = part * 0.55;
                for away in [-1.0f32, 1.0] {
                    let column = |u: f32, cut: f32| {
                        // `u` runs with the angle, so on the right side it starts at the temple.
                        let from = if away > 0.0 { u } else { 1.0 - u };
                        let theta = lerp(split + away * 0.03, away * 1.12, from.powf(0.85));
                        // Short at the parting, long toward the temple.
                        let high = 0.5 - length * 0.72;
                        let y = lerp(high, end - 0.03, smooth(0.05, 0.85, from));
                        path(head, &fall(split + away * 0.02, theta, y + cut, lift + 0.012 * (1.0 - from)))
                    };
                    sheet(&mut section, head, &shape(clumps.div_ceil(2).max(1), notch), 14, column, still);
                }
            }
            "swept" => {
                let toward = if part >= 0.0 { 1.0 } else { -1.0 };
                let column = |u: f32, cut: f32| {
                    let from = if toward > 0.0 { u } else { 1.0 - u };
                    let theta = toward * lerp(-0.85, 1.15, from);
                    let root = -toward * (0.7 + 0.25 * part.abs()) + theta * 0.1;
                    let y = lerp(0.5 - length * 0.55, end - 0.05, smooth(0.0, 1.0, from));
                    path(head, &fall(root, theta, y + cut, lift + 0.006 + 0.014 * (1.0 - from)))
                };
                sheet(&mut section, head, &shape(clumps, notch * 1.15), 14, column, still);
                // A short layer beneath, so no skin shows at the roots of the sweep.
                let under = |u: f32, cut: f32| {
                    let theta = lerp(-1.05, 1.05, u);
                    path(head, &fall(theta * 0.5, theta, (0.5 - length * 0.5).max(0.16) + cut, lift - 0.014))
                };
                sheet(&mut section, head, &Sheet { depth: 0.012, relief: 0.012, ..shape(5, 0.05) }, 10, under, still);
            }
            _ => {
                let column = |u: f32, cut: f32| {
                    let theta = lerp(-1.08, 1.08, u);
                    // Longer at the corners, round the eyes.
                    let corner = (2.0 * u - 1.0).abs().powi(4);
                    path(head, &fall(theta * 0.45, theta, end - 0.06 * corner + cut, lift))
                };
                sheet(&mut section, head, &shape(clumps, notch), 14, column, still);
            }
        }
        self.sections.push(section);
    }

    pub fn sides(&mut self) {
        let s = self.spec;
        let length = s.num("sides.length");
        if length < 0.2 {
            return;
        }
        let (volume, curl, clumps) = (s.num("sides.volume"), s.num("sides.curl"), s.whole("sides.clumps"));
        let tip = Tip::of(s.text("sides.tip"));
        let end = 0.5 - length;
        let lift = self.lift() + 0.008;
        let notch = match tip {
            Tip::Pointed => 0.07 + 0.08 * smooth(0.7, 1.6, length),
            Tip::Round => 0.05,
            Tip::Blunt => 0.03,
        };
        let mut section = Section { name: "sides", ..Default::default() };
        for side in [1.0f32, -1.0] {
            let name = if side > 0.0 { "side_left" } else { "side_right" };
            let make = |head: &Head, u: f32, cut: f32| {
                // `u` runs with the angle.
                let from = if side > 0.0 { u } else { 1.0 - u };
                let theta = side * lerp(0.99, 1.42, from);
                path(
                    head,
                    &Fall {
                        root_theta: theta * 0.8,
                        theta,
                        root_phi: 1.15,
                        end_y: (end + 0.07 * from * smooth(0.6, 1.2, length) + cut).min(0.2),
                        leave_y: -0.02,
                        lift: lift - 0.006 * from,
                        curl,
                        flare: 0.15,
                        swell: 0.2,
                        toward: Vec3::Z,
                    },
                )
            };
            let chains = {
                let head = self.head;
                self.curtain("sides", name, 1, -0.12, |u| make(&head, u, 0.0))
            };
            let head = &self.head;
            let form = Sheet { clumps, tip, notch, relief: 0.016, depth: 0.012 + 0.05 * volume, ring: false, soft: 0.5, under: false, toward: Vec3::Z };
            let rows = (10.0 + length * 7.0).clamp(12.0, 26.0) as usize;
            sheet(&mut section, head, &form, rows, |u, cut| make(head, u, cut), |u, at, _| between(&chains, u, at));
        }
        self.sections.push(section);
    }

    pub fn back(&mut self) {
        if self.spec.text("back.style") == "gathered" {
            return self.gathered();
        }
        let s = self.spec;
        let (length, volume, curl, flare) = (s.num("back.length"), s.num("back.volume"), s.num("back.curl"), s.num("back.flare"));
        let clumps = s.whole("back.clumps");
        let tip = Tip::of(s.text("back.tip"));
        let lift = self.lift();
        let notch = match tip {
            Tip::Pointed => 0.07 + 0.11 * smooth(0.7, 1.7, length),
            Tip::Round => 0.05 + 0.04 * smooth(0.7, 1.7, length),
            Tip::Blunt => 0.035,
        };
        // Short hair follows the head down; longer hair leaves it at its widest.
        let short = 1.0 - smooth(0.75, 1.0, length);
        let leave_y = lerp(-0.02, -0.32, short);
        let rows = (11.0 + length * 7.0).clamp(14.0, 28.0) as usize;
        let make = |head: &Head, layer: usize, u: f32, cut: f32| {
            let edge: f32 = 1.30 + 0.14 * layer as f32;
            let theta = lerp(edge, TAU - edge, u);
            let root = lerp(theta, PI, 0.25) + (1.0 - edge) * (1.0 - 2.0 * u);
            // Short hair stops at the hairline over the ears.
            let floor = if length < 0.85 { hairline(theta) - 0.07 } else { -9.0 };
            let end = (0.5 - length - 0.045 * layer as f32).max(floor - 0.03 * layer as f32);
            path(
                head,
                &Fall {
                    root_theta: root,
                    theta,
                    root_phi: 1.3,
                    end_y: end + cut,
                    leave_y,
                    lift: if layer == 0 { lift } else { lift - 0.03 },
                    curl: if layer == 0 { curl } else { curl * 0.7 },
                    flare,
                    swell: volume,
                    toward: -Vec3::Z,
                },
            )
        };
        let hanging = (clumps / 2).clamp(3, 7);
        let chains = {
            let head = self.head;
            self.curtain("back", "back", hanging, -0.2, |u| make(&head, 0, u, 0.0))
        };
        let mut section = Section { name: "back", ..Default::default() };
        let head = &self.head;
        for (layer, count) in [(0usize, clumps), (1, (clumps * 3 / 4).max(3))] {
            let form = Sheet {
                clumps: count,
                tip,
                notch,
                relief: if layer == 0 { 0.02 + 0.018 * volume } else { 0.0 },
                depth: if layer == 0 { 0.015 + 0.05 * volume } else { 0.012 },
                ring: false,
                soft: 0.55,
                under: layer == 1,
                toward: -Vec3::Z,
            };
            sheet(&mut section, head, &form, rows, |u, cut| make(head, layer, u, cut), |u, at, _| between(&chains, u, at));
        }
        self.sections.push(section);
    }

    /// The elevation and angle of the tie on side `side` (+1 left, -1 right).
    fn tie_at(&self, side: f32) -> (f32, f32) {
        let angle = self.spec.num("tails.angle").to_radians();
        (PI - side * angle, lerp(-0.25, 1.15, self.spec.num("tails.height")))
    }

    fn ties(&self) -> Vec<f32> {
        match self.spec.whole("tails.count") {
            0 => vec![],
            1 => vec![1.0],
            _ => vec![1.0, -1.0],
        }
    }

    /// Hair combed from the whole hairline up into the ties.
    fn gathered(&mut self) {
        let s = self.spec;
        let (volume, clumps) = (s.num("back.volume"), s.whole("back.clumps"));
        let lift = self.lift();
        let ties = self.ties();
        let mut section = Section { name: "back", ..Default::default() };
        for &side in &ties {
            let (tie_theta, tie_phi) = self.tie_at(side);
            let tie = direction(tie_theta, tie_phi);
            let (from, to) = match (ties.len(), side > 0.0) {
                // One tie takes the whole head; the seam lies opposite it, on the forehead.
                (1, _) => (tie_theta + PI, tie_theta - PI),
                (_, true) => (0.0, PI),
                _ => (PI, TAU),
            };
            let head = &self.head;
            let column = |u: f32, cut: f32| -> Path {
                let theta = lerp(from, to, u);
                let low = direction(theta, head.phi_at(theta, hairline(theta) - 0.025 + cut));
                let arc = tie.angle_between(low);
                let axis = tie.cross(low).normalize_or(Vec3::X);
                (0..=18)
                    .map(|i| {
                        let k = i as f32 / 18.0;
                        let dir = glam::Quat::from_axis_angle(axis, arc * k) * tie;
                        let off = lerp(lift, lift * 0.5, k) + 0.035 * volume * (k * PI).sin();
                        head.above(dir.x.atan2(dir.z), dir.y.clamp(-1.0, 1.0).asin(), off)
                    })
                    .collect()
            };
            let count = if ties.len() == 1 { clumps.max(5) } else { (clumps / 2 + 1).max(4) };
            let form = Sheet { clumps: count, tip: Tip::Pointed, notch: 0.035, relief: 0.022 + 0.012 * volume, depth: 0.012, ring: ties.len() == 1, soft: 0.4, under: false, toward: -Vec3::Z };
            sheet(&mut section, head, &form, 14, column, |_, _, _| [None; 2]);
        }
        self.sections.push(section);
    }

    pub fn tails(&mut self) {
        let ties = self.ties();
        if ties.is_empty() {
            return;
        }
        let braid = self.spec.switch("tails.braid");
        let (length, volume) = (self.spec.num("tails.length"), self.spec.num("tails.volume"));
        let thick = if braid { 0.065 + 0.06 * volume } else { 0.085 + 0.11 * volume };
        let mut tails = Section { name: "tails", free: true, ..Default::default() };
        let mut bands = Section { name: "tie", free: true, ..Default::default() };
        let radius = move |s: f32| {
            if braid {
                thick
            } else {
                thick * spline(&[(0.0, 0.42), (0.12, 0.85), (0.35, 1.1), (0.7, 0.9), (1.0, 0.35)], s)
            }
        };
        for (number, &side) in ties.iter().enumerate() {
            let (theta, phi) = self.tie_at(side);
            let (at, normal) = self.head.above(theta, phi, 0.045);
            let away = flat(normal);
            // A pair parts to the sides, a single tail keeps to its own side of the shoulders.
            let toward = if ties.len() == 2 { vec3(side, 0.0, -0.45).normalize() } else { away.lerp(-Vec3::Z, 0.5).normalize_or(-Vec3::Z) };
            let mut dir = (normal * 0.45 + Vec3::Y * if braid { 0.0 } else { 0.15 }).normalize();
            let step = 0.035;
            let count = (length / step).ceil() as usize;
            let mut line: Path = vec![(at, normal)];
            let mut p = at;
            for i in 1..=count {
                let k = i as f32 / count as f32;
                dir = (dir + (-Vec3::Y + away * 0.05) * if braid { 0.5 } else { 0.5 }).normalize();
                p += dir * (length / count as f32);
                p = self.head.clear(p, radius(k) * 1.05 + 0.012, toward);
                let out = self.head.out(p);
                line.push((p, flat(out).lerp(normal, 1.0 - smooth(0.0, 0.25, k)).normalize_or(away)));
            }
            for _ in 0..2 {
                let old: Vec<Vec3> = line.iter().map(|p| p.0).collect();
                for i in 1..line.len() - 1 {
                    line[i].0 = old[i] * 0.5 + (old[i - 1] + old[i + 1]) * 0.25;
                }
            }
            for i in 1..line.len() {
                let k = i as f32 / (line.len() - 1) as f32;
                line[i].0 = self.head.clear(line[i].0, radius(k) * 1.05 + 0.012, toward);
            }
            let joints = ((length / 0.38).ceil() as usize + 1).clamp(3, 8);
            let lengths: Vec<f32> = std::iter::once(0.0)
                .chain(line.windows(2).scan(0.0, |sum, w| {
                    *sum += w[0].0.distance(w[1].0);
                    Some(*sum)
                }))
                .collect();
            let points = (0..joints).map(|j| along(&line, &lengths, j as f32 / (joints - 1) as f32).0).collect();
            let name = match (ties.len(), side > 0.0) {
                (1, _) => "tail",
                (_, true) => "tail_left",
                _ => "tail_right",
            };
            let chain = self.chain(name.into(), points, "tails", thick).0;
            let follow = |s: f32| [(s > 1e-3).then(|| Follow { chain, at: s.min(1.0) * (joints - 1) as f32, weight: 1.0 }), None];
            let sample = |s: f32| along(&line, &lengths, s);
            let tangent = |s: f32| (sample((s + 0.03).min(1.0)).0 - sample((s - 0.03).max(0.0)).0).normalize_or(-Vec3::Y);
            if braid {
                self.braid(&mut tails, &mut bands, &sample, &tangent, &follow, length, thick, number, toward);
            } else {
                self.bundle(&mut tails, &sample, &tangent, &follow, &radius, length, number, toward);
            }
            let width = if braid { thick * 0.75 } else { radius(0.03) };
            torus(&mut bands, sample(0.025).0, tangent(0.025), width, 0.028, follow(0.025));
        }
        self.sections.push(tails);
        self.sections.push(bands);
    }

    /// A tail: locks round a core, each its own length.
    #[allow(clippy::too_many_arguments)]
    fn bundle(
        &self,
        out: &mut Section,
        sample: &dyn Fn(f32) -> (Vec3, Vec3),
        tangent: &dyn Fn(f32) -> Vec3,
        follow: &dyn Fn(f32) -> [Option<Follow>; 2],
        radius: &dyn Fn(f32) -> f32,
        length: f32,
        number: usize,
        toward: Vec3,
    ) {
        let s = self.spec;
        let (clumps, curl, tip) = (s.whole("tails.clumps"), s.num("tails.curl"), Tip::of(s.text("tails.tip")));
        let rows = ((length / 0.05).ceil() as usize + 4).min(48);
        // The frame is carried along the tail so the locks do not spin about it.
        let start = tangent(0.0);
        for i in 0..=clumps {
            let core = i == clumps;
            let seed = i + number * 17;
            let reach = if core { 0.86 } else if i == 0 { 1.0 } else { 0.72 + 0.26 * vary(seed, 3.0).abs() };
            let angle = TAU * i as f32 / clumps as f32 + 0.35 * vary(seed, 4.0) + number as f32;
            let mut a = start.any_orthonormal_vector();
            let mut previous = start;
            let nodes: Vec<Node> = (0..=rows)
                .map(|r| {
                    let k = r as f32 / rows as f32;
                    let at = k * reach;
                    let (centre, _) = sample(at);
                    let t = tangent(at);
                    a = glam::Quat::from_rotation_arc(previous, t) * a;
                    previous = t;
                    let turn = angle + curl.max(0.0) * 1.6 * k * k;
                    let side = a * turn.cos() + t.cross(a) * turn.sin();
                    let thick = radius(at);
                    let w = taper(k, tip);
                    let mut p = centre;
                    if !core {
                        p += side * (thick * 0.5 * (1.0 - 0.4 * smooth(0.6, 1.0, k)) + (-curl).max(0.0) * 0.16 * k.powi(3));
                        p.y += (-curl).max(0.0) * 0.08 * k.powi(4);
                    }
                    let wide = if core { 1.35 } else { 3.6 / clumps as f32 + 0.55 };
                    let node_thick = thick * if core { 0.8 } else { 0.62 } * w;
                    let reach = (thick * wide * w * 0.5).max(node_thick);
                    let p = if r > 1 { self.head.clear(p, reach + 0.016, toward) } else { p };
                    Node { at: p, out: side, width: thick * wide * w, thickness: node_thick, follow: follow(at) }
                })
                .collect();
            lock(out, &nodes, 0.2);
        }
    }

    /// Three-strand plait: pointed bulbs crossing from side to side.
    #[allow(clippy::too_many_arguments)]
    fn braid(
        &self,
        out: &mut Section,
        bands: &mut Section,
        sample: &dyn Fn(f32) -> (Vec3, Vec3),
        tangent: &dyn Fn(f32) -> Vec3,
        follow: &dyn Fn(f32) -> [Option<Follow>; 2],
        length: f32,
        thick: f32,
        number: usize,
        toward: Vec3,
    ) {
        let tuft = (length * 0.16).clamp(0.14, 0.4);
        let end = 1.0 - tuft / length;
        let spacing = thick * 1.0;
        let count = ((end * length / spacing).floor() as usize).clamp(3, 60);
        let across = |s: f32| tangent(s).cross(sample(s).1).normalize_or(Vec3::X);
        for i in 0..count {
            let side = if i % 2 == 0 { 1.0 } else { -1.0 };
            let from = i as f32 / count as f32 * end;
            let to = ((i as f32 + 2.2) / count as f32 * end).min(end);
            // Thinner toward the end.
            let size = thick * (1.0 - 0.3 * from);
            let nodes: Vec<Node> = (0..=6)
                .map(|r| {
                    let k = r as f32 / 6.0;
                    let s = lerp(from, to, k);
                    let swell = (PI * lerp(0.1, 0.94, k)).sin().powf(0.7);
                    let (centre, way) = sample(s);
                    let at = centre + across(s) * (side * size * lerp(0.62, -0.18, k)) + way * (size * 0.35 * (k * PI).sin() - size * 0.15);
                    let at = self.head.clear(at, size * 0.2, toward);
                    Node { at, out: way, width: size * 1.35 * swell, thickness: size * 0.85 * swell, follow: follow(s) }
                })
                .collect();
            lock(out, &nodes, 0.1);
        }
        // A core, so that no gap opens between the bulbs.
        let core: Vec<Node> = (0..=20)
            .map(|r| {
                let s = r as f32 / 20.0 * end;
                let (centre, way) = sample(s);
                let w = thick * (1.0 - 0.35 * s);
                Node { at: centre - way * (w * 0.2), out: way, width: w, thickness: w * 0.4, follow: follow(s) }
            })
            .collect();
        lock(out, &core, 0.1);
        let small = thick * 0.5 * (1.0 - 0.3 * end) + 0.015;
        torus(bands, sample(end).0, tangent(end), small, 0.024, follow(end));
        let tip = Tip::of(self.spec.text("tails.tip"));
        let strands = self.spec.whole("tails.clumps");
        for i in 0..strands {
            let angle = TAU * i as f32 / strands as f32 + number as f32;
            let t = tangent(end);
            let a = t.any_orthonormal_vector();
            let side = a * angle.cos() + t.cross(a) * angle.sin();
            let reach = 0.75 + 0.25 * vary(i, 8.0).abs();
            let nodes: Vec<Node> = (0..=7)
                .map(|r| {
                    let k = r as f32 / 7.0;
                    let s = lerp(end - 0.01, end + (1.0 - end) * reach, k);
                    let p = sample(s).0 + side * (thick * 0.55 * smooth(0.0, 1.0, k));
                    let w = taper(k, tip);
                    let p = self.head.clear(p, thick * 0.25 * w + 0.008, toward);
                    Node { at: p, out: side, width: thick * 0.95 * w, thickness: thick * 0.4 * w, follow: follow(s) }
                })
                .collect();
            lock(out, &nodes, 0.2);
        }
    }

    pub fn spikes(&mut self) {
        let s = self.spec;
        let count = s.whole("spikes.count");
        if count == 0 {
            return;
        }
        let (length, droop) = (s.num("spikes.length"), s.num("spikes.droop"));
        let lift = self.lift();
        // Places spread over the crown, sides and back, leaving the face.
        let golden = PI * (3.0 - 5.0f32.sqrt());
        let candidates: Vec<(f32, f32, Vec3)> = (0..500)
            .filter_map(|i| {
                let y = 1.0 - (i as f32 + 0.5) / 500.0 * 1.5;
                let theta = (i as f32 * golden + PI).rem_euclid(TAU) - PI;
                let phi = y.clamp(-1.0, 1.0).asin();
                let on = self.head.skin(theta, phi);
                let face = theta.abs() < 1.25 && on.y < 0.37;
                (on.y > hairline(theta) + 0.08 && !face).then_some((theta, phi, on))
            })
            .collect();
        let mut chosen: Vec<usize> = Vec::new();
        let mut nearest = vec![f32::MAX; candidates.len()];
        let mut next = 0;
        while chosen.len() < count.min(candidates.len()) {
            chosen.push(next);
            for (d, c) in nearest.iter_mut().zip(&candidates) {
                *d = d.min(c.2.distance(candidates[next].2));
            }
            next = (0..candidates.len()).max_by(|&a, &b| nearest[a].total_cmp(&nearest[b])).unwrap();
        }
        let mut section = Section { name: "spikes", ..Default::default() };
        for (number, &i) in chosen.iter().enumerate() {
            let (theta, phi, _) = candidates[i];
            let (root, normal) = self.head.above(theta, phi, 0.012);
            let flow = vec3(normal.x * 0.5, -0.45, -1.0);
            let flow = (flow - normal * flow.dot(normal)).normalize_or(-Vec3::Y);
            let size = length * (0.75 + 0.5 * vary(number, 21.0).abs());
            let dir = normal.lerp(flow, 0.25 + 0.65 * droop).normalize_or(normal);
            let bend = root + (normal * 0.75 + dir * 0.25).normalize() * (size * 0.55);
            let end = root + dir * size + normal * (size * 0.12) - Vec3::Y * (size * 0.3 * droop);
            let side = vec3(vary(number, 22.0), 0.0, vary(number, 23.0)) * (size * 0.18);
            let nodes: Vec<Node> = (0..=7)
                .map(|r| {
                    let k = r as f32 / 7.0;
                    let at = root.lerp(bend, k).lerp(bend.lerp(end + side, k), k);
                    let w = (1.0 - k).powf(0.85);
                    let wide = (size * 0.42).min(0.17);
                    let at = if r > 0 { self.head.clear(at + normal * (lift * 0.5 * k), 0.03, -Vec3::Z) } else { at };
                    Node { at, out: normal, width: wide * w, thickness: wide * 0.42 * w, follow: [None; 2] }
                })
                .collect();
            lock(&mut section, &nodes, 0.15);
        }
        self.sections.push(section);
    }

    pub fn ahoge(&mut self) {
        let length = self.spec.num("ahoge.length");
        if length <= 0.0 {
            return;
        }
        let curl = self.spec.num("ahoge.curl");
        let root = self.head.above(0.0, 1.38, 0.02).0;
        let forward = if curl >= 0.0 { 1.0 } else { -1.0 };
        let p = [
            root,
            root + vec3(0.0, length * 0.75, -0.1 * length * forward),
            root + vec3(0.0, length * 0.95, forward * length * (0.2 + 0.45 * curl.abs())),
            root + vec3(length * 0.15, length * (0.85 - 0.45 * curl.abs()), forward * length * (0.35 + 0.55 * curl.abs())),
        ];
        let at = |k: f32| {
            let u = 1.0 - k;
            p[0] * (u * u * u) + p[1] * (3.0 * u * u * k) + p[2] * (3.0 * u * k * k) + p[3] * (k * k * k)
        };
        let joints = 3;
        let chain = {
            let points = (0..joints).map(|j| at(j as f32 / (joints - 1) as f32)).collect();
            self.chains.push(Chain { name: "ahoge".into(), joints: points, stiffness: 2.5, drag: 0.3, radius: 0.02 });
            self.chains.len() - 1
        };
        let mut section = Section { name: "ahoge", free: true, ..Default::default() };
        let nodes: Vec<Node> = (0..=10)
            .map(|r| {
                let k = r as f32 / 10.0;
                let w = taper(k, Tip::Pointed);
                // Flat side forward and out, so it shows from the front and from the side.
                let follow = [(k > 0.0).then_some(Follow { chain, at: k * (joints - 1) as f32, weight: 1.0 }), None];
                Node { at: at(k), out: vec3(0.75, 0.0, 0.66), width: 0.075 * w, thickness: 0.032 * w, follow }
            })
            .collect();
        lock(&mut section, &nodes, 0.0);
        self.sections.push(section);
    }
}

/// A band round `centre`, its axis along `axis`.
fn torus(out: &mut Section, centre: Vec3, axis: Vec3, major: f32, minor: f32, follow: [Option<Follow>; 2]) {
    const AROUND: usize = 14;
    const TUBE: usize = 6;
    let a = axis.any_orthonormal_vector();
    let b = axis.cross(a);
    let mut vertices = Vec::new();
    for i in 0..AROUND {
        let angle = TAU * i as f32 / AROUND as f32;
        let radial = a * angle.cos() + b * angle.sin();
        for j in 0..TUBE {
            let t = TAU * j as f32 / TUBE as f32;
            vertices.push(Vertex { at: centre + radial * (major + minor * t.cos()) + axis * (minor * 1.3 * t.sin()), follow });
        }
    }
    let mut faces = Vec::new();
    for i in 0..AROUND {
        for j in 0..TUBE {
            let at = |i: usize, j: usize| (i % AROUND) * TUBE + j % TUBE;
            faces.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            faces.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    add(&mut out.lit, &vertices, &faces, 0.0);
}
