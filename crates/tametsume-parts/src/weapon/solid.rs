//! Closed solids and the few ways of making them. Everything is built by lofting rings, so a
//! solid is watertight by construction; `check` verifies it anyway.

use glam::{Vec2, Vec3, vec2, vec3};
use std::collections::HashMap;

/// What a solid belongs to: the weapon, the second weapon of a pair, or something worn.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Group {
    #[default]
    Main,
    Off,
    Worn,
}

#[derive(Clone, Default)]
pub struct Solid {
    /// Solids of one label are one thing to the eye (a blade and its edge bevel).
    pub label: &'static str,
    /// Colour key.
    pub color: &'static str,
    /// kg/m3, already lowered for hollow parts.
    pub density: f32,
    pub group: Group,
    /// Which of several of a group (the left and right scabbard).
    pub unit: u8,
    /// Lies on a bigger surface, so nothing is lost when it is too small to see.
    pub detail: bool,
    /// Hangs loose: not part of the weapon's reach.
    pub soft: bool,
    /// Area of faces pressed against another solid of the same label.
    pub hidden: f32,
    /// Points per ring when lofted, so the loft's axis can be read back from the points.
    pub ring: usize,
    pub points: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
}

impl Solid {
    pub fn is(mut self, label: &'static str, color: &'static str, density: f32) -> Solid {
        (self.label, self.color, self.density) = (label, color, density);
        self
    }

    pub fn detail(mut self) -> Solid {
        self.detail = true;
        self
    }

    pub fn soft(mut self) -> Solid {
        self.soft = true;
        self
    }

    fn corners(&self, t: &[u32; 3]) -> [Vec3; 3] {
        t.map(|i| self.points[i as usize])
    }

    /// Signed volume and the volume's centre.
    pub fn volume(&self) -> (f32, Vec3) {
        let base = self.points.first().copied().unwrap_or_default();
        let (mut six, mut moment) = (0.0f64, glam::DVec3::ZERO);
        for t in &self.tris {
            let [a, b, c] = self.corners(t).map(|p| (p - base).as_dvec3());
            let v = a.dot(b.cross(c));
            six += v;
            moment += (a + b + c) * v;
        }
        if six.abs() < 1e-15 {
            return (0.0, base);
        }
        ((six / 6.0) as f32, base + (moment / (4.0 * six)).as_vec3())
    }

    /// Direction from the first ring of a loft to the last, if it is one.
    pub fn axis(&self) -> Option<Vec3> {
        let n = self.ring;
        let rings = self.points.len().saturating_sub(2) / n.max(1);
        if n == 0 || rings < 2 {
            return None;
        }
        let centre = |r: usize| self.points[r * n..(r + 1) * n].iter().copied().sum::<Vec3>() / n as f32;
        (centre(rings - 1) - centre(0)).try_normalize()
    }

    pub fn area(&self) -> f32 {
        self.tris.iter().map(|t| self.corners(t)).map(|[a, b, c]| (b - a).cross(c - a).length() / 2.0).sum()
    }

    pub fn bounds(&self) -> (Vec3, Vec3) {
        self.points.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)))
    }

    /// Turn the faces outward.
    pub fn orient(&mut self) {
        if self.volume().0 < 0.0 {
            for t in &mut self.tris {
                t.swap(1, 2);
            }
        }
    }

    pub fn map(&mut self, f: impl Fn(Vec3) -> Vec3) {
        for p in &mut self.points {
            *p = f(*p);
        }
        self.orient();
    }

    /// Edges that are not shared by exactly two faces running opposite ways, after joining
    /// points at the same place. Zero for a closed surface.
    pub fn open_edges(&self) -> usize {
        let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
        let welded: Vec<u32> = self
            .points
            .iter()
            .map(|p| {
                let key = p.to_array().map(|v| (v as f64 * 1e6).round() as i64);
                let next = ids.len() as u32;
                *ids.entry(key).or_insert(next)
            })
            .collect();
        let mut edges: HashMap<(u32, u32), (u32, i32)> = HashMap::new();
        for t in &self.tris {
            let [a, b, c] = t.map(|i| welded[i as usize]);
            if a == b || b == c || c == a {
                continue;
            }
            for (from, to) in [(a, b), (b, c), (c, a)] {
                let e = edges.entry((from.min(to), from.max(to))).or_default();
                e.0 += 1;
                e.1 += if from < to { 1 } else { -1 };
            }
        }
        edges.values().filter(|e| **e != (2, 0)).count()
    }

    /// Points and normals with edges sharper than 38 degrees kept hard.
    pub fn shaded(&self) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
        let faces: Vec<Vec3> = self.tris.iter().map(|t| self.corners(t)).map(|[a, b, c]| (b - a).cross(c - a)).collect();
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); self.points.len()];
        for (f, t) in self.tris.iter().enumerate() {
            for &i in t {
                around[i as usize].push(f);
            }
        }
        let (mut points, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
        let mut made: HashMap<(u32, [i32; 3]), u32> = HashMap::new();
        for (f, t) in self.tris.iter().enumerate() {
            let own = faces[f].normalize_or(Vec3::Y);
            for &i in t {
                let sum: Vec3 = around[i as usize].iter().map(|&g| faces[g]).filter(|n| n.normalize_or(Vec3::Y).dot(own) > 0.79).sum();
                let n = sum.normalize_or(own);
                let key = (i, n.to_array().map(|v| (v * 500.0).round() as i32));
                let at = *made.entry(key).or_insert_with(|| {
                    points.push(self.points[i as usize]);
                    normals.push(n);
                    points.len() as u32 - 1
                });
                indices.push(at);
            }
        }
        (points, normals, indices)
    }
}

/// Rings of equally many points joined into a tube and closed at both ends, each end on its
/// own point if given, else flat.
pub fn loft(rings: &[Vec<Vec3>], start: Option<Vec3>, end: Option<Vec3>) -> Solid {
    let n = rings[0].len() as u32;
    let mut s = Solid { points: rings.iter().flatten().copied().collect(), ring: n as usize, ..Solid::default() };
    for i in 0..rings.len() as u32 - 1 {
        for j in 0..n {
            let (a, b) = (i * n + j, i * n + (j + 1) % n);
            let (c, d) = (b + n, a + n);
            s.tris.push([a, b, c]);
            s.tris.push([a, c, d]);
        }
    }
    let centre = |ring: &[Vec3]| ring.iter().copied().sum::<Vec3>() / ring.len() as f32;
    let first = s.points.len() as u32;
    s.points.push(start.unwrap_or_else(|| centre(&rings[0])));
    s.points.push(end.unwrap_or_else(|| centre(&rings[rings.len() - 1])));
    let last = (rings.len() as u32 - 1) * n;
    for j in 0..n {
        s.tris.push([first, (j + 1) % n, j]);
        s.tris.push([first + 1, last + j, last + (j + 1) % n]);
    }
    s.orient();
    s
}

/// A cross-section: `a` and `b` half sizes, `e` 2 for an ellipse and higher for squarer.
pub fn oval(a: f32, b: f32, e: f32, sides: usize) -> Vec<Vec2> {
    (0..sides)
        .map(|k| {
            let t = (k as f32 + 0.5) / sides as f32 * std::f32::consts::TAU;
            let (s, c) = t.sin_cos();
            let bend = |v: f32| v.signum() * v.abs().powf(2.0 / e);
            vec2(bend(c) * a, bend(s) * b)
        })
        .collect()
}

/// Sections carried along a path. A section's first number runs along `side x tangent`, the
/// second along `side`.
pub fn sweep(path: &[Vec3], side: Vec3, sections: &[Vec<Vec2>], start: Option<Vec3>, end: Option<Vec3>) -> Solid {
    let rings: Vec<Vec<Vec3>> = path
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let tangent = (path[(i + 1).min(path.len() - 1)] - path[i.saturating_sub(1)]).normalize_or(Vec3::NEG_Z);
            let side = (side - tangent * tangent.dot(side)).normalize_or(tangent.any_orthonormal_vector());
            let up = side.cross(tangent);
            sections[i].iter().map(|q| p + up * q.x + side * q.y).collect()
        })
        .collect();
    loft(&rings, start, end)
}

/// A round tube along a path, with a radius at each point.
pub fn tube(path: &[Vec3], radius: impl Fn(f32) -> f32, sides: usize) -> Solid {
    let along = (path[path.len() - 1] - path[0]).normalize_or(Vec3::Z);
    // Away from the path's own plane as far as can be guessed.
    let side = if along.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let sections: Vec<Vec<Vec2>> = (0..path.len())
        .map(|i| {
            let r = radius(i as f32 / (path.len() - 1) as f32);
            oval(r, r, 2.0, sides)
        })
        .collect();
    sweep(path, side, &sections, None, None)
}

/// A turned shape on the Z axis: `(z, half width x, half height y)` stations.
pub fn turned(stations: &[(f32, f32, f32)], exponent: f32, sides: usize) -> Solid {
    let rings: Vec<Vec<Vec3>> = stations.iter().map(|&(z, x, y)| oval(x, y, exponent, sides).iter().map(|q| vec3(q.x, q.y, z)).collect()).collect();
    loft(&rings, None, None)
}

pub fn ball(at: Vec3, radius: Vec3) -> Solid {
    let rings: Vec<Vec<Vec3>> = (1..10)
        .map(|i| {
            let (sin, cos) = (i as f32 / 10.0 * std::f32::consts::PI).sin_cos();
            oval(sin, sin, 2.0, 16).iter().map(|q| at + vec3(q.x, q.y, -cos) * radius).collect()
        })
        .collect();
    loft(&rings, Some(at - vec3(0.0, 0.0, radius.z)), Some(at + vec3(0.0, 0.0, radius.z)))
}

/// A cut stone: two pyramids base to base along `axis`.
pub fn gem(at: Vec3, axis: Vec3, long: f32, wide: f32, sides: usize) -> Solid {
    let axis = axis.normalize();
    let a = axis.any_orthonormal_vector();
    let b = axis.cross(a);
    let ring: Vec<Vec3> = (0..sides)
        .map(|k| {
            let (s, c) = (k as f32 / sides as f32 * std::f32::consts::TAU).sin_cos();
            at + (a * c + b * s) * wide
        })
        .collect();
    let lift: Vec<Vec3> = ring.iter().map(|p| *p + axis * long * 0.25).collect();
    loft(&[ring, lift], Some(at - axis * long), Some(at + axis * long))
}

/// A closed ring of round wire.
pub fn torus(at: Vec3, axis: Vec3, radius: f32, wire: f32) -> Solid {
    const AROUND: u32 = 28;
    const WIRE: u32 = 8;
    let axis = axis.normalize();
    let a = axis.any_orthonormal_vector();
    let b = axis.cross(a);
    let mut s = Solid::default();
    for i in 0..AROUND {
        let (si, ci) = (i as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
        let out = a * ci + b * si;
        for j in 0..WIRE {
            let (sj, cj) = (j as f32 / WIRE as f32 * std::f32::consts::TAU).sin_cos();
            s.points.push(at + out * (radius + wire * cj) + axis * wire * sj);
        }
    }
    for i in 0..AROUND {
        for j in 0..WIRE {
            let id = |i: u32, j: u32| (i % AROUND) * WIRE + j % WIRE;
            s.tris.push([id(i, j), id(i + 1, j), id(i + 1, j + 1)]);
            s.tris.push([id(i, j), id(i + 1, j + 1), id(i, j + 1)]);
        }
    }
    s.orient();
    s
}

/// A smooth path through three control points.
pub fn bezier(a: Vec3, b: Vec3, c: Vec3, steps: usize) -> Vec<Vec3> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            a.lerp(b, t).lerp(b.lerp(c, t), t)
        })
        .collect()
}
