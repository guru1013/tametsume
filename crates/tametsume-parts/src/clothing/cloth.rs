//! Cloth simulation: extended position-based dynamics.
//!
//! The method is XPBD: M. Macklin, M. Mueller, N. Chentanez, "XPBD: Position-Based Simulation of
//! Compliant Constrained Dynamics", Motion in Games 2016, on the position-based dynamics of
//! M. Mueller et al., "Position Based Dynamics", J. Visual Communication and Image
//! Representation 2007. Stretch is a distance constraint along every edge; bending is a distance
//! constraint between the two vertices opposite each shared edge (Mueller 2007, section 4.4,
//! the simple form). Each constraint has a compliance (the inverse of its stiffness) that does not
//! depend on the step or the iteration count. Bodies are signed-distance fields: a vertex inside
//! the margin is pushed out along the gradient and loses its sideways speed to friction.
//!
//! Units are metres, kilograms and seconds; +Y is up.

use super::shell::{Field, gradient};
use glam::Vec3;
use std::collections::HashMap;

/// A cloth as a physicist sees it.
#[derive(Clone, Copy, Debug)]
pub struct Fabric {
    pub name: &'static str,
    /// Mass per area, kg/m2.
    pub density: f32,
    /// Stretch compliance, m/N: how far it gives.
    pub stretch: f32,
    /// Bend compliance, 1/(N m): how it folds. Silk is large, leather small.
    pub bend: f32,
    /// Share of speed lost each second.
    pub damping: f32,
    /// Share of sideways speed lost at a body.
    pub friction: f32,
    /// Strain beyond which cloth cannot go; the stretch check uses it.
    pub limit: f32,
}

pub const FABRICS: [Fabric; 6] = [
    Fabric { name: "cotton", density: 0.17, stretch: 2e-5, bend: 4e-2, damping: 1.4, friction: 0.5, limit: 0.06 },
    Fabric { name: "wool", density: 0.30, stretch: 3e-5, bend: 2e-2, damping: 1.6, friction: 0.6, limit: 0.08 },
    Fabric { name: "denim", density: 0.34, stretch: 8e-6, bend: 1.5e-1, damping: 1.4, friction: 0.6, limit: 0.04 },
    Fabric { name: "silk", density: 0.08, stretch: 3e-5, bend: 5e-3, damping: 1.0, friction: 0.3, limit: 0.05 },
    Fabric { name: "leather", density: 0.9, stretch: 4e-6, bend: 3e-1, damping: 2.0, friction: 0.5, limit: 0.03 },
    Fabric { name: "armour", density: 0.6, stretch: 2e-6, bend: 8e-1, damping: 2.4, friction: 0.4, limit: 0.02 },
];

pub fn fabric(name: &str) -> Option<Fabric> {
    FABRICS.iter().copied().find(|f| f.name == name)
}

pub struct Cloth {
    pub pos: Vec<Vec3>,
    prev: Vec<Vec3>,
    vel: Vec<Vec3>,
    inv_mass: Vec<f32>,
    /// Each vertex held to a place, softly (compliance), or not at all.
    pub anchor: Vec<Option<(Vec3, f32)>>,
    edges: Vec<(u32, u32, f32)>,
    bends: Vec<(u32, u32, f32)>,
    pub fabric: Fabric,
}

impl Cloth {
    /// `rest` is where the pattern lies when flat and relaxed: it sets every rest length.
    /// `start` is where the cloth is put on the body.
    pub fn new(rest: &[Vec3], start: &[Vec3], indices: &[u32], fabric: Fabric) -> Cloth {
        let n = rest.len();
        let mut mass = vec![0.0f32; n];
        let mut edge_set: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
        for t in indices.chunks(3) {
            let area = (rest[t[1] as usize] - rest[t[0] as usize]).cross(rest[t[2] as usize] - rest[t[0] as usize]).length() / 2.0;
            for &v in t {
                mass[v as usize] += area * fabric.density / 3.0;
            }
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                edge_set.entry((a.min(b), a.max(b))).or_default().push(c);
            }
        }
        let mut edges = Vec::new();
        let mut bends = Vec::new();
        for (&(a, b), opposite) in &edge_set {
            edges.push((a, b, rest[a as usize].distance(rest[b as usize])));
            if let [c, d] = opposite[..] {
                if c != d {
                    bends.push((c, d, rest[c as usize].distance(rest[d as usize])));
                }
            }
        }
        // A fixed order, so that a run is the same every time.
        edges.sort_by_key(|e| (e.0, e.1));
        bends.sort_by_key(|e| (e.0, e.1));
        Cloth {
            pos: start.to_vec(),
            prev: start.to_vec(),
            vel: vec![Vec3::ZERO; n],
            inv_mass: mass.iter().map(|&m| if m > 1e-9 { 1.0 / m } else { 0.0 }).collect(),
            anchor: vec![None; n],
            edges,
            bends,
            fabric,
        }
    }

    pub fn pin(&mut self, i: usize) {
        self.anchor[i] = Some((self.pos[i], 0.0));
    }

    /// One step of `dt`, `iterations` times over the constraints. `body` gives the signed distance to
    /// everything the cloth must stay outside of; `margin` is the cloth's own thickness.
    pub fn step(&mut self, dt: f32, iterations: usize, gravity: Vec3, body: &dyn Fn(Vec3) -> f32, margin: f32) {
        let n = self.pos.len();
        for i in 0..n {
            self.prev[i] = self.pos[i];
            if self.inv_mass[i] > 0.0 && self.anchor[i].is_none_or(|a| a.1 > 0.0) {
                self.vel[i] += gravity * dt;
                self.vel[i] *= (1.0 - self.fabric.damping * dt).max(0.0);
                self.pos[i] += self.vel[i] * dt;
            }
        }
        let alpha_stretch = self.fabric.stretch / (dt * dt);
        let alpha_bend = self.fabric.bend / (dt * dt);
        let mut lambda_s = vec![0.0f32; self.edges.len()];
        let mut lambda_b = vec![0.0f32; self.bends.len()];
        let mut lambda_a = vec![0.0f32; n];
        for _ in 0..iterations {
            for (k, &(a, b, rest)) in self.edges.iter().enumerate() {
                solve(&mut self.pos, &self.inv_mass, &self.anchor, a as usize, b as usize, rest, alpha_stretch, &mut lambda_s[k]);
            }
            for (k, &(a, b, rest)) in self.bends.iter().enumerate() {
                solve(&mut self.pos, &self.inv_mass, &self.anchor, a as usize, b as usize, rest, alpha_bend, &mut lambda_b[k]);
            }
            for i in 0..n {
                if let Some((at, compliance)) = self.anchor[i] {
                    if compliance <= 0.0 {
                        self.pos[i] = at;
                    } else {
                        let alpha = compliance / (dt * dt);
                        let d = self.pos[i] - at;
                        let len = d.length();
                        if len > 1e-9 {
                            let dl = (-len - alpha * lambda_a[i]) / (self.inv_mass[i] + alpha);
                            lambda_a[i] += dl;
                            self.pos[i] += d / len * dl * self.inv_mass[i];
                        }
                    }
                }
            }
            for i in 0..n {
                let d = body(self.pos[i]);
                if d < margin {
                    let g = gradient(body, self.pos[i]).normalize_or(Vec3::Y);
                    self.pos[i] += g * (margin - d);
                }
            }
        }
        for i in 0..n {
            self.vel[i] = (self.pos[i] - self.prev[i]) / dt;
            let d = body(self.pos[i]);
            if d < margin + 0.003 {
                let g = gradient(body, self.pos[i]).normalize_or(Vec3::Y);
                let slide = self.vel[i] - g * self.vel[i].dot(g);
                self.vel[i] -= slide * self.fabric.friction.min(1.0) * 0.5;
            }
        }
    }

    /// Kinetic energy, J.
    pub fn energy(&self) -> f32 {
        self.vel.iter().zip(&self.inv_mass).map(|(v, &w)| if w > 0.0 { 0.5 * v.length_squared() / w } else { 0.0 }).sum()
    }

    /// Edges stretched past `limit`, and the largest strain.
    pub fn overstretched(&self, limit: f32) -> (usize, f32) {
        let mut count = 0;
        let mut worst = 0.0f32;
        for &(a, b, rest) in &self.edges {
            if rest > 1e-5 {
                let s = self.pos[a as usize].distance(self.pos[b as usize]) / rest - 1.0;
                // Under 5 mm longer is below what the eye or the mesh can tell.
                if s > limit && s * rest > 0.005 {
                    count += 1;
                }
                worst = worst.max(s);
            }
        }
        (count, worst)
    }
}

#[allow(clippy::too_many_arguments)]
fn solve(pos: &mut [Vec3], inv: &[f32], anchor: &[Option<(Vec3, f32)>], a: usize, b: usize, rest: f32, alpha: f32, lambda: &mut f32) {
    let (wa, wb) = (if anchor[a].is_some_and(|x| x.1 <= 0.0) { 0.0 } else { inv[a] }, if anchor[b].is_some_and(|x| x.1 <= 0.0) { 0.0 } else { inv[b] });
    let w = wa + wb;
    if w <= 0.0 {
        return;
    }
    let d = pos[a] - pos[b];
    let len = d.length();
    if len < 1e-9 {
        return;
    }
    let c = len - rest;
    let dl = (-c - alpha * *lambda) / (w + alpha);
    *lambda += dl;
    let n = d / len;
    pos[a] += n * dl * wa;
    pos[b] -= n * dl * wb;
}

/// Let the cloth settle under gravity until it stops moving or `steps` have passed.
pub fn settle(cloth: &mut Cloth, body: &Field, margin: f32, steps: usize) -> usize {
    let dt = 1.0 / 60.0;
    for k in 0..steps {
        cloth.step(dt, 8, Vec3::new(0.0, -9.81, 0.0), &**body, margin);
        if k > 20 && cloth.energy() < 1e-6 {
            return k;
        }
    }
    steps
}
