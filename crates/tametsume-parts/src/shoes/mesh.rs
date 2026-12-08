//! Small mesh tools: grids, raised patches, tubes, cutting a mesh along a field.

use glam::{Vec3, vec3};
use std::collections::{BTreeMap, HashMap};

#[derive(Default, Clone)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn push(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.positions.push(p);
        self.normals.push(n);
        self.positions.len() as u32 - 1
    }

    /// A triangle, wound to face the way its corners' normals do. Slivers are dropped.
    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        let p = |i: u32| self.positions[i as usize];
        let face = (p(b) - p(a)).cross(p(c) - p(a));
        if face.length_squared() < 1e-16 {
            return;
        }
        let n = self.normals[a as usize] + self.normals[b as usize] + self.normals[c as usize];
        if face.dot(n) >= 0.0 {
            self.indices.extend([a, b, c]);
        } else {
            self.indices.extend([a, c, b]);
        }
    }

    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    pub fn append(&mut self, other: &Mesh) {
        let first = self.positions.len() as u32;
        self.positions.extend(&other.positions);
        self.normals.extend(&other.normals);
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }

    /// A grid of `rows` by `cols` surface samples; `closed` joins the last column to the first.
    pub fn grid(rows: usize, cols: usize, closed: bool, mut at: impl FnMut(usize, usize) -> (Vec3, Vec3)) -> Mesh {
        let mut m = Mesh::default();
        for r in 0..rows {
            for c in 0..cols {
                let (p, n) = at(r, c);
                m.push(p, n);
            }
        }
        for r in 0..rows - 1 {
            for c in 0..if closed { cols } else { cols - 1 } {
                let id = |r: usize, c: usize| (r * cols + c % cols) as u32;
                m.quad(id(r, c), id(r, c + 1), id(r + 1, c + 1), id(r + 1, c));
            }
        }
        m
    }

    /// A plate lying on a surface: `at(s, t)` for s, t in 0..1 gives a point and the way out.
    /// The plate's face is `thick` above it, with walls down to the surface.
    pub fn plate(rows: usize, cols: usize, thick: f32, at: impl Fn(f32, f32) -> (Vec3, Vec3)) -> Mesh {
        let samples: Vec<(Vec3, Vec3)> =
            (0..rows * cols).map(|i| at((i / cols) as f32 / (rows - 1) as f32, (i % cols) as f32 / (cols - 1) as f32)).collect();
        let mut m = Mesh::grid(rows, cols, false, |r, c| {
            let (p, n) = samples[r * cols + c];
            (p + n * thick, n)
        });
        // The walls, round the edge of the grid.
        let edge: Vec<(usize, usize)> = (0..cols)
            .map(|c| (0, c))
            .chain((1..rows).map(|r| (r, cols - 1)))
            .chain((0..cols - 1).rev().map(|c| (rows - 1, c)))
            .chain((1..rows - 1).rev().map(|r| (r, 0)))
            .collect();
        let centre = samples.iter().map(|s| s.0).sum::<Vec3>() / samples.len() as f32;
        for k in 0..edge.len() {
            let a = samples[edge[k].0 * cols + edge[k].1];
            let b = samples[edge[(k + 1) % edge.len()].0 * cols + edge[(k + 1) % edge.len()].1];
            let side = |p: (Vec3, Vec3)| {
                let away = p.0 - centre;
                (away - p.1 * away.dot(p.1)).normalize_or(p.1)
            };
            let (na, nb) = (side(a), side(b));
            let i = m.push(a.0 + a.1 * thick, na);
            let j = m.push(b.0 + b.1 * thick, nb);
            let k2 = m.push(b.0, nb);
            let l = m.push(a.0, na);
            m.quad(i, j, k2, l);
        }
        m
    }

    /// A round cord along `path`.
    pub fn tube(path: &[Vec3], radius: f32, closed: bool) -> Mesh {
        const SIDES: usize = 6;
        let n = path.len();
        let tangent = |i: usize| {
            let (a, b) = if closed { (path[(i + n - 1) % n], path[(i + 1) % n]) } else { (path[i.saturating_sub(1)], path[(i + 1).min(n - 1)]) };
            (b - a).normalize_or(Vec3::Y)
        };
        let mut side = tangent(0).any_orthonormal_vector();
        let frames: Vec<(Vec3, Vec3)> = (0..n)
            .map(|i| {
                let t = tangent(i);
                side = (side - t * side.dot(t)).normalize_or(t.any_orthonormal_vector());
                (side, t.cross(side))
            })
            .collect();
        let rows = if closed { n + 1 } else { n };
        let mut m = Mesh::grid(rows, SIDES, true, |r, c| {
            let a = c as f32 / SIDES as f32 * std::f32::consts::TAU;
            let (u, v) = frames[r % n];
            let out = u * a.cos() + v * a.sin();
            (path[r % n] + out * radius, out)
        });
        if !closed {
            for (end, along) in [(0, -tangent(0)), (n - 1, tangent(n - 1))] {
                let centre = m.push(path[end] + along * radius * 0.5, along);
                for c in 0..SIDES {
                    m.tri(centre, (end * SIDES + c) as u32, (end * SIDES + (c + 1) % SIDES) as u32);
                }
            }
        }
        m
    }

    /// Cut along `field` = 0 into the part where it is not above zero and the part where it is.
    pub fn split(&self, field: impl Fn(Vec3) -> f32) -> (Mesh, Mesh) {
        let values: Vec<f32> = self.positions.iter().map(|&p| field(p)).collect();
        let mut out = [Mesh::default(), Mesh::default()];
        for t in self.indices.chunks(3) {
            for (side, mesh) in out.iter_mut().enumerate() {
                let sign = if side == 0 { 1.0 } else { -1.0 };
                let mut polygon = Vec::with_capacity(4);
                for k in 0..3 {
                    let (i, j) = (t[k] as usize, t[(k + 1) % 3] as usize);
                    let (a, b) = (values[i] * sign, values[j] * sign);
                    let inside = |v: f32| if side == 0 { v <= 0.0 } else { v < 0.0 };
                    if inside(a) {
                        polygon.push((self.positions[i], self.normals[i]));
                    }
                    if inside(a) != inside(b) {
                        // Worked out from the lower index, so both faces of an edge agree to the bit.
                        let (lo, hi) = if i < j { (i, j) } else { (j, i) };
                        let f = (values[lo] / (values[lo] - values[hi])).clamp(0.0, 1.0);
                        polygon.push((self.positions[lo].lerp(self.positions[hi], f), self.normals[lo].lerp(self.normals[hi], f).normalize_or(Vec3::Y)));
                    }
                }
                let ids: Vec<u32> = polygon.iter().map(|&(p, n)| mesh.push(p, n)).collect();
                for k in 1..ids.len().saturating_sub(1) {
                    mesh.tri(ids[0], ids[k], ids[k + 1]);
                }
            }
        }
        let [low, high] = out;
        (low, high)
    }

    /// The open edges, chained into lines of places and normals, and whether each is a loop.
    pub fn boundary(&self) -> Vec<(Vec<(Vec3, Vec3)>, bool)> {
        let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v * 1e4).round() as i64);
        let mut at: HashMap<[i64; 3], (Vec3, Vec3)> = HashMap::new();
        let mut edges: BTreeMap<([i64; 3], [i64; 3]), i32> = BTreeMap::new();
        for t in self.indices.chunks(3) {
            for k in 0..3 {
                let (i, j) = (t[k] as usize, t[(k + 1) % 3] as usize);
                let (a, b) = (key(self.positions[i]), key(self.positions[j]));
                if a == b {
                    continue;
                }
                at.insert(a, (self.positions[i], self.normals[i]));
                at.insert(b, (self.positions[j], self.normals[j]));
                *edges.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        let mut next: BTreeMap<[i64; 3], Vec<[i64; 3]>> = BTreeMap::new();
        for (&(a, b), _) in edges.iter().filter(|e| *e.1 == 1) {
            next.entry(a).or_default().push(b);
            next.entry(b).or_default().push(a);
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut loops = Vec::new();
        let place = |k: &[i64; 3]| at[k].0;
        for &start in next.keys() {
            if seen.contains(&start) {
                continue;
            }
            // Walk on, and at a place where several edges meet keep going straight.
            let mut here = start;
            let mut chain = Vec::new();
            let mut before: Option<[i64; 3]> = None;
            loop {
                seen.insert(here);
                chain.push(at[&here]);
                let ahead = before.map_or(Vec3::ZERO, |b| (place(&here) - place(&b)).normalize_or_zero());
                let pick = next[&here]
                    .iter()
                    .filter(|n| !seen.contains(*n))
                    .max_by(|a, b| (place(a) - place(&here)).normalize_or_zero().dot(ahead).total_cmp(&(place(b) - place(&here)).normalize_or_zero().dot(ahead)));
                match pick {
                    Some(&n) => {
                        before = Some(here);
                        here = n;
                    }
                    None => break,
                }
            }
            if chain.len() > 8 {
                let closed = next[&here].contains(&start);
                loops.push((chain, closed));
            }
        }
        loops
    }
}

/// Points of a loop or line, evenly smoothed and at least `step` apart.
pub fn tidy(points: &[Vec3], step: f32, closed: bool) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for &p in points {
        if out.last().is_none_or(|q| q.distance(p) >= step) {
            out.push(p);
        }
    }
    let n = out.len();
    for _ in 0..1 {
        let old = out.clone();
        for i in 0..n {
            if closed || (i > 0 && i + 1 < n) {
                out[i] = old[(i + n - 1) % n] * 0.25 + old[i] * 0.5 + old[(i + 1) % n] * 0.25;
            }
        }
    }
    out
}

pub fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The way a field grows at `p`.
pub fn gradient(field: &impl Fn(Vec3) -> f32, p: Vec3) -> Vec3 {
    let h = 0.0012;
    let d = |v: Vec3| field(p + v) - field(p - v);
    vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y)
}

/// Where a field that is negative at `from` first turns positive going along `way`, up to `far`.
pub fn exit(field: &impl Fn(Vec3) -> f32, from: Vec3, way: Vec3, far: f32) -> f32 {
    let (mut low, mut step) = (0.0, 0.004f32);
    while low < far {
        let high = (low + step).min(far);
        if field(from + way * high) > 0.0 {
            let (mut a, mut b) = (low, high);
            for _ in 0..18 {
                let m = (a + b) / 2.0;
                if field(from + way * m) > 0.0 { b = m } else { a = m }
            }
            return (a + b) / 2.0;
        }
        low = high;
        step = 0.004;
    }
    far
}
