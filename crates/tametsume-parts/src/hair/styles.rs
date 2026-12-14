//! The sections of a head of hair: cap, fringe, side locks, back, tails and plaits, spikes
//! and the one stray lock.

use super::geo::{
    Follow, Head, Node, Path, Section, Sheet, Tip, Vertex, add, along, cone, direction, hairline, lock, lock_split, mass, path_length, resample, sheet, taper, vary,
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
    pub gravity: f32,
    /// Widest swing from the rest direction, degrees.
    pub angle: f32,
    /// Share of the head's acceleration that reaches the chain.
    pub inertia: f32,
    /// How much softer the tip joint is than the root joint, 0 to 1.
    pub falloff: f32,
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
    /// How far from the body the centre line must stay.
    room: f32,
    /// How far toward `toward` it leans as it falls, to get past the shoulders.
    lean: f32,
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
        let puffed = head.stand(f.theta, from.y);
        let steps = ((drop / 0.045).ceil() as usize).clamp(4, 40);
        for i in 1..=steps {
            let k = i as f32 / steps as f32;
            let long = smooth(0.1, 0.9, drop);
            let spread = f.flare * 0.24 * long * k * k + f.swell * 0.08 * (k * PI * 0.9).sin() * (drop * 2.5).min(1.0);
            let wave = Vec3::Y.cross(radial) * (0.018 * smooth(0.6, 1.4, drop) * (k * 5.0 + f.theta * 3.0).sin());
            let lean = f.toward * (f.lean * f.theta.sin().powi(2) * smooth(0.0, 0.9, drop * k));
            let draw_in = radial * (puffed * smooth(0.0, 0.7, drop * k) * 0.85);
            dense.push((from - Vec3::Y * (drop * k) + radial * spread + wave - draw_in + lean, radial));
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
    // The way each point faces is its own radial way and the body's, once: blended again on
    // every pass it would end up facing wherever the shoulder does, and a wide lock would lie
    // flat across the back instead of round it.
    let radial: Vec<Vec3> = dense.iter().map(|p| p.1).collect();
    for pass in 0..3 {
        for ((at, out), own) in dense.iter_mut().zip(&radial).skip(1) {
            *at = head.clear(*at, f.room, f.toward);
            if at.y < -0.5 {
                *out = flat(head.out(*at)).lerp(*own, 0.7).normalize_or(*own);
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

/// How much further off the scalp (head heights) the back's over layer of locks grows than the
/// large locks.
const OVER_LIFT: f32 = 0.07;
/// How many narrow pieces of the outer layer lie on each large lock of long hair.
const DEEP_PIECES: usize = 2;
/// The width of the back's large locks against their share of the round: under 1 with an over
/// layer, so their points stand apart in the hem and the over layer covers the seams above.
const UNDER_WIDTH: f32 = 0.8;
/// Back hair at least this long (head heights below the crown) gets the deep layers.
const DEEP_LAYERS: f32 = 1.6;
/// Volume masses round the back (`back.style = "masses"`).
const MASSES: usize = 4;
/// How much shorter (head heights) a mass is than the tips under it.
const MASS_SHORT: f32 = 0.45;
/// Pointed tips coming out from under each mass.
const MASS_TIPS: usize = 2;
/// How far a mass's chain softens toward its end beyond `back.falloff`, toward fully soft.
const TIP_FALLOFF: f32 = 0.5;
/// Locks fanning out of the whorl over the masses' roots.
const CROWN_LOCKS: usize = 4;
/// How far below the crown (head heights) the crown locks reach, about the chin.
const CROWN_REACH: f32 = 0.95;
/// The whorl's height on the back of the head (elevation, radians).
const WHORL_PHI: f32 = 1.36;
/// Where the masses' roots sit (elevation, radians): on the back of the head below the whorl.
const MASS_ROOT_PHI: f32 = 1.2;
/// The large locks' width under deep layers: as wide as without layers, so that between them
/// the inner hair shows as a slit, not a field.
const DEEP_UNDER_WIDTH: f32 = 0.95;

/// A lock is split into thin chains side by side only if this much of it (head heights) hangs.
const SPLIT_HANGING: f32 = 0.9;

impl Hair<'_> {
    fn lift(&self) -> f32 {
        0.035 + 0.02 * self.spec.num("volume")
    }

    fn chain(&mut self, name: String, joints: Vec<Vec3>, section: &str, radius: f32) -> (usize, Vec<Vec3>) {
        // Every chain of a section carries the section's own values: neighbours that differ drift apart.
        let stiffness = self.spec.num(&format!("{section}.stiffness"));
        let drag = self.spec.num(&format!("{section}.drag"));
        let gravity = self.spec.num(&format!("{section}.gravity"));
        let angle = self.spec.num(&format!("{section}.swing"));
        let inertia = self.spec.num(&format!("{section}.inertia"));
        let falloff = self.spec.num(&format!("{section}.falloff"));
        self.chains.push(Chain { name, joints: joints.clone(), stiffness, drag, gravity, angle, inertia, falloff, radius });
        (self.chains.len() - 1, joints)
    }

    /// A chain of 3 to `most` joints down the part of a lock that hangs below `top`, with the
    /// first joint on the head side of it (exactly `fixed` joints if given, so that the chains
    /// side by side in one lock have their joints at the same rows). `None` for a lock too short
    /// to swing.
    fn lock_chain(&mut self, section: &'static str, line: &[Vec3], top: f32, least: f32, most: usize, fixed: Option<usize>) -> Option<(usize, Vec<Vec3>)> {
        let first = line.iter().position(|p| p.y < top)?;
        let hanging = &line[first.saturating_sub(1)..];
        let lengths: Vec<f32> = std::iter::once(0.0)
            .chain(hanging.windows(2).scan(0.0, |sum, w| {
                *sum += w[0].distance(w[1]);
                Some(*sum)
            }))
            .collect();
        let length = *lengths.last()?;
        if length < least {
            return None;
        }
        let joints = fixed.unwrap_or(((length / 0.3).ceil() as usize + 1).clamp(3, most));
        let path: Vec<(Vec3, Vec3)> = hanging.iter().map(|&p| (p, Vec3::Z)).collect();
        let points = (0..joints).map(|j| along(&path, &lengths, j as f32 / (joints - 1) as f32).0).collect();
        let n = self.chains.iter().filter(|c| c.name.starts_with(section)).count();
        let radius = match section {
            "back" => 0.08,
            "sides" => 0.06,
            "bangs" => 0.03,
            _ => 0.1,
        };
        Some(self.chain(format!("{section}_{n}"), points, section, radius))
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
                let phi = lerp(from, FRAC_PI_2, k);
                let y = self.head.skin(theta, phi).y;
                vertices.push(Vertex::still(self.head.above(theta, phi, off + self.head.rise(theta, y)).0));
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

    /// One tapered lock along a falling path; its width and thickness are at their fullest.
    /// A lock that hangs gets `strands` thin chains side by side (back and sides: the lock's
    /// vertices blend between the two nearest across its width), so that its tip can fan out.
    #[allow(clippy::too_many_arguments)]
    fn strand(
        &mut self,
        out: &mut Section,
        fall: &Fall,
        rows: usize,
        width: f32,
        thick: f32,
        tip: Tip,
        round: bool,
        own: Option<(&'static str, f32, f32)>,
    ) -> Vec<(usize, Vec<Vec3>)> {
        let line = resample(&path(&self.head, fall), rows);
        // Only a lock that hangs well past the shoulders is split: a short one would get chains a
        // few centimetres long beside the neck, which the neck pushes about.
        let hanging: f32 = own.map_or(0.0, |(_, top, _)| line.windows(2).filter(|w| w[1].0.y < top).map(|w| w[0].0.distance(w[1].0)).sum());
        let strands = match own {
            Some((section @ ("back" | "sides"), ..)) if hanging > SPLIT_HANGING => self.spec.whole(&format!("{section}.strands")).max(1) as usize,
            _ => 1,
        };
        // Its own chains of spring joints, if it hangs: the vertices of the lock follow them alone.
        let mut chains: Vec<(usize, Vec<Vec3>)> = Vec::new();
        let mut froms: Vec<f32> = Vec::new();
        if let Some((section, top, least)) = own {
            // The way across the lock at each row, as `ring_lock` takes it.
            let across: Vec<Vec3> = (0..line.len())
                .map(|i| {
                    let along = (line[(i + 1).min(line.len() - 1)].0 - line[i.saturating_sub(1)].0).normalize_or(-Vec3::Y);
                    let way = (line[i].1 - along * line[i].1.dot(along)).normalize_or(Vec3::Z);
                    way.cross(along).normalize_or(Vec3::X)
                })
                .collect();
            // Every chain of the lock gets the centre line's joint count.
            let centre: Vec<Vec3> = line.iter().map(|p| p.0).collect();
            let count = {
                let first = centre.iter().position(|p| p.y < top).unwrap_or(0).saturating_sub(1);
                let length: f32 = centre[first..].windows(2).map(|w| w[0].distance(w[1])).sum();
                ((length / 0.3).ceil() as usize + 1).clamp(3, 5)
            };
            for k in 0..strands {
                // The chains stand inside the lock's middle three fifths, so its edges are carried.
                let from = if strands == 1 { 0.0 } else { ((k as f32 + 0.5) / strands as f32 - 0.5) * width * 0.6 };
                let points: Vec<Vec3> = line.iter().zip(&across).map(|(p, a)| p.0 + *a * from).collect();
                if let Some(c) = self.lock_chain(section, &points, top, least, 5, (strands > 1).then_some(count)) {
                    chains.push(c);
                    froms.push(from);
                }
            }
        }
        let split = strands > 1 && chains.len() > 1;
        let across_at = |r: usize| {
            let along = (line[(r + 1).min(line.len() - 1)].0 - line[r.saturating_sub(1)].0).normalize_or(-Vec3::Y);
            let way = (line[r].1 - along * line[r].1.dot(along)).normalize_or(Vec3::Z);
            way.cross(along).normalize_or(Vec3::X)
        };
        let bind = |at: Vec3| match chains.first() {
            Some((index, joints)) if !split => {
                let s = place(joints, at);
                [(s > 1e-3).then_some(Follow { chain: *index, at: s, weight: 1.0 }), None]
            }
            _ => [None; 2],
        };
        let mut splits: Vec<Vec<Follow>> = Vec::new();
        let nodes: Vec<Node> = line
            .iter()
            .enumerate()
            .map(|(r, &(at, way))| {
                let k = r as f32 / rows as f32;
                let root = lerp(0.35, 1.0, smooth(0.0, 0.25, k));
                let end = match tip {
                    Tip::Pointed | Tip::Sharp => (1.0 - smooth(0.5, 1.0, k)).max(0.0).powf(0.9),
                    Tip::Soft => (1.0 - smooth(0.4, 1.0, k)).max(0.0).powf(0.5),
                    Tip::Round => (1.0 - smooth(0.7, 1.0, k).powi(2)).max(0.0).sqrt(),
                    Tip::Blunt => if r == rows { 0.0 } else { 1.0 - 0.35 * smooth(0.8, 0.98, k) },
                };
                let f = root * end;
                let (w, t) = (width * f, thick * (0.25 + 0.75 * f));
                if split {
                    let across = across_at(r);
                    splits.push(
                        chains
                            .iter()
                            .enumerate()
                            .map(|(i, (index, joints))| {
                                let from = froms[i];
                                Follow { chain: *index, at: place(joints, at + across * from), weight: 1.0 }
                            })
                            .collect(),
                    );
                }
                let follow = match splits.last() {
                    Some(row) if split => {
                        let m = (row.len() - 1) as f32 / 2.0;
                        let (i, mix) = (m.floor() as usize, m - m.floor());
                        [Some(Follow { weight: 1.0 - mix, ..row[i] }), (mix > 0.0).then(|| Follow { weight: mix, ..row[i + 1] })]
                    }
                    _ => bind(at),
                };
                Node { at, out: way, width: w, thickness: if round { w * 0.5 } else { t }, follow }
            })
            .collect();
        if round {
            cone(out, &nodes, 0.2)
        } else if split {
            lock_split(out, &nodes, &splits, 0.35)
        } else {
            lock(out, &nodes, 0.35)
        }
        chains
    }

    /// One volume mass of the back, bound to `chain`: a thick lens across, full from the root and
    /// tapering to its end.
    fn mass_lock(&self, out: &mut Section, fall: &Fall, rows: usize, width: f32, thick: f32, chain: &(usize, Vec<Vec3>)) {
        let line = resample(&path(&self.head, fall), rows);
        let nodes: Vec<Node> = line
            .iter()
            .enumerate()
            .map(|(r, &(at, way))| {
                let k = r as f32 / rows as f32;
                // Joined round the scalp, fullest a third of the way down, then a long taper.
                let f = lerp(0.75, 1.0, smooth(0.0, 0.3, k)) * (1.0 - smooth(0.3, 0.97, k)).max(0.0).powf(0.8);
                let s = place(&chain.1, at);
                let follow = [(s > 1e-3).then_some(Follow { chain: chain.0, at: s, weight: 1.0 }), None];
                Node { at, out: way, width: width * f.max(0.02), thickness: thick * (0.2 + 0.8 * f), follow }
            })
            .collect();
        mass(out, &nodes, 0.35);
    }

    /// The fringe: a few tapered locks, each its own length, width and point, over one another.
    pub fn bangs(&mut self) {
        let s = self.spec;
        let style = s.text("bangs.style");
        if style == "none" {
            return;
        }
        let (length, volume, curl, part) = (s.num("bangs.length"), s.num("bangs.volume"), s.num("bangs.curl"), s.num("bangs.part"));
        let clumps = s.whole("bangs.clumps");
        let tip = match Tip::of(s.text("bangs.tip")) {
            Tip::Pointed => Tip::Soft,
            t => t,
        };
        let end = 0.5 - length;
        let lift = self.lift() + 0.012;
        let thick = 0.03 + 0.04 * volume;
        let mut section = Section { name: "bangs", ..Default::default() };
        // (angle at the tip, how far down it reaches relative to the fringe, width).
        let mut locks: Vec<(f32, f32, f32, f32)> = Vec::new();
        let spacing = 2.1 / clumps as f32;
        for i in 0..clumps {
            let u = (i as f32 + 0.5) / clumps as f32;
            let jitter = vary(i, 31.0) * spacing * 0.8;
            let wide = 1.0 + 0.5 * vary(i, 32.0).abs() + 0.25 * (i % 3) as f32;
            let theta = lerp(-1.05, 1.05, u) + jitter;
            // Long and short locks alternate, the middle ones longest, so tips stand at different heights.
            let reach = [0.92, 1.18, 0.86, 1.12, 0.97, 0.9, 1.06][(i * 3 + clumps) % 7] + 0.12 * vary(i, 33.0);
            let (tip_theta, reach) = match style {
                "parted" => {
                    let away = if theta > part * 0.55 { 1.0 } else { -1.0 };
                    let from_part = ((theta - part * 0.55).abs() / 1.1).min(1.0);
                    (theta + away * 0.07, reach * (0.8 + 0.3 * from_part))
                }
                "swept" => {
                    let toward = if part >= 0.0 { 1.0 } else { -1.0 };
                    (theta + toward * 0.3, reach * (0.85 + 0.35 * (0.5 + 0.5 * toward * u * 2.0 - 0.5 * toward)))
                }
                _ => (theta * 0.95, reach * (1.0 - 0.18 * (2.0 * u - 1.0).abs().powi(2))),
            };
            let width = 0.36 * spacing * 2.1 * wide;
            locks.push((tip_theta, reach, width, theta));
        }
        for (i, &(tip_theta, reach, width, theta)) in locks.iter().enumerate() {
            let low = 0.5 - (0.5 - end) * reach;
            let fall = Fall {
                root_theta: theta * 0.5,
                theta: tip_theta,
                root_phi: 1.2,
                end_y: low,
                leave_y: -0.42,
                lift: lift + 0.014 * (i % 2) as f32 + 0.01 * vary(i, 34.0).abs(),
                curl: (curl * 0.5 + 0.18) * if i % 2 == 0 { 1.0 } else { -0.7 },
                flare: 0.0,
                swell: 0.0,
                toward: Vec3::Z,
                room: 0.03,
                lean: 0.0,
            };
            self.strand(&mut section, &fall, 14, width, thick, tip, false, Some(("bangs", 0.24, 0.1)));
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
        let thick = 0.03 + 0.04 * volume;
        let mut section = Section { name: "sides", ..Default::default() };
        let rows = (10.0 + length * 7.0).clamp(12.0, 26.0) as usize;
        for side in [1.0f32, -1.0] {
                        let make = |from: f32, cut: f32| Fall {
                root_theta: side * lerp(0.9, 1.1, from),
                theta: side * lerp(0.99, 1.42, from),
                root_phi: 1.15,
                end_y: (end + 0.07 * from * smooth(0.6, 1.2, length) + cut).min(0.2),
                leave_y: -0.02,
                lift: lift - 0.006 * from,
                curl,
                flare: 0.03,
                swell: 0.08,
                toward: Vec3::Z,
                room: 0.4 * thick + 0.012,
                lean: 0.3,
            };
            let spacing = 0.43 / clumps as f32;
            for i in 0..clumps {
                let from = (i as f32 + 0.5) / clumps as f32;
                let cut = 0.05 * vary(i + (side > 0.0) as usize * 7, 41.0) - 0.04 * from;
                let width = (spacing * 0.36 * 3.2).max(0.14);
                let fall = make(from, cut);
                self.strand(&mut section, &fall, rows, width, thick, tip, false, Some(("sides", -0.1, 0.2)));
            }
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
        // Short hair follows the head down; longer hair leaves it at its widest.
        let short = 1.0 - smooth(0.75, 1.0, length);
        let leave_y = lerp(-0.02, -0.32, short);
        let rows = (11.0 + length * 7.0).clamp(14.0, 28.0) as usize;
        let thick = 0.03 + 0.04 * volume;
        let edge: f32 = lerp(1.30, 1.5, smooth(0.8, 1.6, length));
        let make = |layer: usize, u: f32, cut: f32| {
            let theta = lerp(edge, TAU - edge, u);
            let root = lerp(theta, PI, 0.25) + (1.0 - edge) * (1.0 - 2.0 * u);
            // Short hair stops at the hairline over the ears.
            let floor = if length < 0.85 { hairline(theta) - 0.07 } else { -9.0 };
            let end = (0.5 - length - 0.12 * layer as f32 * 0.0).max(floor);
            Fall {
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
                room: if layer == 0 { 0.4 * thick + 0.012 } else { 0.03 },
                lean: 0.4,
            }
        };
        let mut section = Section { name: "back", ..Default::default() };
        let mut chains = Vec::new();
        // The large locks. Every other one stands further out, overlapping its neighbours.
        let spacing = (TAU - 2.0 * edge) / clumps as f32;
        let layered = s.whole("back.layers") >= 2 && length >= 0.85;
        // Long layered hair (past the shoulder blades) is drawn as anime long hair from behind: an
        // outer layer of narrow pieces lying on the large locks and ending above them, the tips
        // at uneven heights, and the darker inner hair showing between the locks.
        let deep = layered && length >= DEEP_LAYERS;
        if s.text("back.style") == "masses" {
            // A few volume masses carry the root and the middle, each one lump on one chain; the
            // tips are narrow pointed pieces coming out from under each mass at uneven lengths,
            // riding its chain, which softens toward its end so they flick a beat after the mass.
            let spacing = (TAU - 2.0 * edge) / MASSES as f32;
            for i in 0..MASSES {
                let u = (i as f32 + 0.5) / MASSES as f32;
                let cut = 0.1 * vary(i, 61.0) + if i % 2 == 1 { 0.14 } else { 0.0 };
                let width = spacing * 0.9 * (0.95 + 0.1 * vary(i, 62.0).abs());
                let fat = width * 0.28;
                let full = make(0, u, cut);
                let points: Vec<Vec3> = resample(&path(&self.head, &full), rows).iter().map(|p| p.0).collect();
                let Some(chain) = self.lock_chain("back", &points, -0.15, 0.2, 6, None) else { continue };
                let c = &mut self.chains[chain.0];
                c.falloff = lerp(c.falloff, 1.0, TIP_FALLOFF);
                let out = 0.045 * (i % 2) as f32;
                let mut body = make(0, u, cut + MASS_SHORT);
                // The masses start under the crown locks, not over the crown.
                body.root_phi = MASS_ROOT_PHI;
                body.lift += 0.01 + out;
                body.room = 0.4 * fat + 0.012;
                self.mass_lock(&mut section, &body, rows, width, fat, &chain);
                for t in 0..MASS_TIPS {
                    let side = t as f32 - (MASS_TIPS - 1) as f32 / 2.0;
                    let v = (i as f32 + 0.5 + side * 0.34) / MASSES as f32;
                    let k = i * MASS_TIPS + t;
                    let mut end = make(0, v, cut - 0.05 + 0.22 * vary(k, 63.0).abs());
                    end.lift += out;
                    end.room = body.room;
                    let from = [section.lit.positions.len(), section.shade.positions.len(), section.light.positions.len()];
                    self.strand(&mut section, &end, rows * 2 / 3, width * 0.42, thick, Tip::Pointed, false, None);
                    let own = [chain.clone()];
                    for (surface, from) in [&mut section.lit, &mut section.shade, &mut section.light].into_iter().zip(from) {
                        for vtx in from..surface.positions.len() {
                            surface.follow[vtx] = between(&own, 0.5, surface.positions[vtx]);
                        }
                    }
                }
                chains.push(chain);
            }
            // The crown: a few broad locks fanning out from a whorl at the back of the crown and
            // lying over the masses' roots, so the top of the head is parted into separate locks
            // rather than one smooth dome.
            for j in 0..CROWN_LOCKS {
                let u = (j as f32 + 0.5) / CROWN_LOCKS as f32;
                let mut fall = make(0, u, length - CROWN_REACH - 0.18 * vary(j, 64.0).abs());
                fall.root_theta = PI + 0.12 * (u - 0.5);
                fall.root_phi = WHORL_PHI;
                fall.lift += OVER_LIFT + 0.01 * (j % 2) as f32;
                let width = (TAU - 2.0 * edge) / CROWN_LOCKS as f32 * (0.8 + 0.15 * vary(j, 65.0).abs());
                let from = [section.lit.positions.len(), section.shade.positions.len(), section.light.positions.len()];
                self.strand(&mut section, &fall, rows / 2, width, thick, Tip::Pointed, false, None);
                for (surface, from) in [&mut section.lit, &mut section.shade, &mut section.light].into_iter().zip(from) {
                    for vtx in from..surface.positions.len() {
                        surface.follow[vtx] = between(&chains, u, surface.positions[vtx]);
                    }
                }
            }
            let form = Sheet { clumps: MASSES * 2 + 1, tip: Tip::Round, notch: 0.09, relief: 0.0, depth: 0.012, ring: false, soft: 0.5, under: true, uneven: 1.0, toward: -Vec3::Z };
            let head = &self.head;
            sheet(&mut section, head, &form, rows / 2, |u, cut| path(head, &make(1, u, cut + 0.18)), |u, at, _| between(&chains, u, at));
            self.sections.push(section);
            return;
        }
        let under = if deep { DEEP_UNDER_WIDTH } else if layered { UNDER_WIDTH } else { 0.95 };
        for i in 0..clumps {
            let u = (i as f32 + 0.5) / clumps as f32;
            // Every other lock shorter; in deep layers a good deal shorter, and further out.
            let (spread, step, out) = if deep { (0.24, 0.2, 0.05) } else { (0.16, 0.14, 0.03) };
            let cut = spread * vary(i, 51.0) + if i % 2 == 1 { step } else { 0.0 };
            let mut fall = make(0, u, cut);
            fall.lift += out * (i % 2) as f32;
            let width = spacing * (0.46 + 0.4 * volume) * under * (0.92 + 0.16 * vary(i, 52.0).abs());
            // Under the outer layer a pointed lock keeps its width further down, so the inner
            // hair shows between the points as a hint, not a field.
            let tip = if deep && tip == Tip::Pointed { Tip::Soft } else { tip };
            chains.extend(self.strand(&mut section, &fall, rows, width, thick, tip, false, Some(("back", -0.15, 0.2))));
        }
        // The over layer: narrower pointed locks standing further off the scalp and the back and
        // ending at their own heights, so the back is a mass two layers deep with separate points
        // in the hem. They have no chains of their own: each follows the large locks it lies on,
        // so the mass sways as one. On shorter hair one lies over each seam between the large
        // locks; on long hair `DEEP_PIECES` narrow ones lie on each large lock, ending above it, so
        // the seams between the locks stay open onto the inner hair.
        if layered {
            let over: Vec<(f32, f32, f32, f32)> = if deep {
                (0..clumps * DEEP_PIECES)
                    .map(|k| {
                        let (j, piece) = (k / DEEP_PIECES, k % DEEP_PIECES);
                        let side = piece as f32 - (DEEP_PIECES - 1) as f32 / 2.0;
                        let u = (j as f32 + 0.5 + side * 0.44) / clumps as f32;
                        let cut = 0.3 + 0.24 * vary(k, 53.0).abs() + if k % 2 == 0 { 0.12 } else { 0.0 };
                        let width = spacing * (0.3 + 0.12 * volume) * (0.85 + 0.3 * vary(k, 54.0).abs());
                        (u, cut, OVER_LIFT + 0.03 + 0.012 * piece as f32, width)
                    })
                    .collect()
            } else {
                (0..clumps.saturating_sub(1))
                    .map(|j| {
                        let u = (j as f32 + 1.0) / clumps as f32;
                        let cut = 0.2 + 0.22 * vary(j, 53.0).abs() + if j % 2 == 0 { 0.12 } else { 0.0 };
                        let width = spacing * (0.5 + 0.2 * volume) * (0.9 + 0.2 * vary(j, 54.0).abs());
                        (u, cut, OVER_LIFT, width)
                    })
                    .collect()
            };
            for (u, cut, lift, width) in over {
                let mut fall = make(0, u, cut);
                fall.lift += lift;
                let from = [section.lit.positions.len(), section.shade.positions.len(), section.light.positions.len()];
                self.strand(&mut section, &fall, rows, width, thick, Tip::Pointed, false, None);
                for (surface, from) in [&mut section.lit, &mut section.shade, &mut section.light].into_iter().zip(from) {
                    for v in from..surface.positions.len() {
                        surface.follow[v] = between(&chains, u, surface.positions[v]);
                    }
                }
            }
        }
        // A shorter layer behind, so that no gap between the large locks shows the head; it
        // follows the nearest lock. In the hair colour; under deep layers it is the darker inner
        // hair showing between the locks, its hem in small scallops.
        let form = if deep {
            Sheet { clumps: clumps * 2 + 1, tip: Tip::Round, notch: 0.09, relief: 0.0, depth: 0.012, ring: false, soft: 0.5, under: true, uneven: 1.0, toward: -Vec3::Z }
        } else {
            Sheet { clumps: 3, tip: Tip::Round, notch: 0.05, relief: 0.0, depth: 0.012, ring: false, soft: 0.5, under: false, uneven: 0.0, toward: -Vec3::Z }
        };
        let head = &self.head;
        sheet(&mut section, head, &form, rows, |u, cut| path(head, &make(1, u, cut + 0.18)), |u, at, _| between(&chains, u, at));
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
            let form = Sheet { clumps: count, tip: Tip::Pointed, notch: 0.035, relief: 0.022 + 0.012 * volume, depth: 0.012, ring: ties.len() == 1, soft: 0.4, under: false, uneven: 0.0, toward: -Vec3::Z };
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
        // The default taper (0.65) ends at a third of the width; less fills the far half out
        // toward a brush, more draws it to a point.
        let taper = self.spec.num("tails.taper");
        let full = ((0.65 - taper) / 0.65).clamp(0.0, 1.0);
        let tip = if taper >= 0.65 { (1.0 - taper).max(0.08) } else { 0.35 + 0.5 * full };
        let radius = move |s: f32| {
            if braid {
                thick
            } else {
                thick * spline(&[(0.0, 0.42), (0.12, 0.85), (0.35, 1.1 + 0.1 * full), (0.7, 0.9 + 0.3 * full), (1.0, tip)], s)
            }
        };
        for (number, &side) in ties.iter().enumerate() {
            let (theta, phi) = self.tie_at(side);
            let (at, normal) = self.head.above(theta, phi, 0.045);
            let away = flat(normal);
            // A pair parts to the sides, a single tail keeps to its own side of the shoulders.
            let toward = if ties.len() == 2 { vec3(side * 0.25, 0.0, -1.0).normalize() } else { away.lerp(-Vec3::Z, 0.5).normalize_or(-Vec3::Z) };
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
            // Relax the line and clear the body again, so that it bends once, smoothly, over the shoulder.
            for _ in 0..4 {
                for _ in 0..3 {
                    let old: Vec<Vec3> = line.iter().map(|p| p.0).collect();
                    for i in 1..line.len() - 1 {
                        line[i].0 = old[i] * 0.4 + (old[i - 1] + old[i + 1]) * 0.3;
                    }
                }
                for i in 1..line.len() {
                    let k = i as f32 / (line.len() - 1) as f32;
                    line[i].0 = self.head.clear(line[i].0, radius(k) * 1.05 + 0.012, toward);
                }
            }
            let joints = ((length / if braid { 0.22 } else { 0.38 }).ceil() as usize + 1).clamp(3, 10);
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
        &mut self,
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
            let mut nodes: Vec<Node> = (0..=rows)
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
            // Each lock of the tail swings on its own chain; the core stays on the tail's.
            if !core {
                let points: Vec<Vec3> = nodes.iter().map(|n| n.at).collect();
                if let Some((index, joints)) = self.lock_chain("tails", &points, f32::MAX, 0.3, 7, None) {
                    for n in &mut nodes {
                        let s = place(&joints, n.at);
                        n.follow = [(s > 1e-3).then_some(Follow { chain: index, at: s, weight: 1.0 }), None];
                    }
                }
            }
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
            let nodes: Vec<Node> = (0..=8)
                .map(|r| {
                    let k = r as f32 / 8.0;
                    let at = root.lerp(bend, k).lerp(bend.lerp(end + side, k), k);
                    // A cone: as thick as it is wide, round to the point.
                    let w = (1.0 - k).powf(0.9) * (0.7 + 0.3 * smooth(0.0, 0.15, k));
                    let wide = (size * 0.5).min(0.2);
                    let at = if r > 0 { self.head.clear(at + normal * (lift * 0.5 * k), 0.03, -Vec3::Z) } else { at };
                    Node { at, out: normal, width: wide * w, thickness: wide * w * 0.5, follow: [None; 2] }
                })
                .collect();
            cone(&mut section, &nodes, 0.4);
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
            self.chains.push(Chain { name: "ahoge".into(), joints: points, stiffness: 2.5, drag: 0.3, gravity: 0.05, angle: 25.0, inertia: 0.4, falloff: 0.3, radius: 0.02 });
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
