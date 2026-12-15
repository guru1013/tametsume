//! Cloth surfaces: the zero set of a distance field as a mesh (surface nets), cut to clean
//! edges, and the narrow strips drawn on it.

use glam::{Vec3, vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// Negative inside.
pub type Field = Arc<dyn Fn(Vec3) -> f32 + Send + Sync>;

#[derive(Default, Clone)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn vertex(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.positions.push(p);
        self.normals.push(n);
        self.positions.len() as u32 - 1
    }

    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        let p = |i: u32| self.positions[i as usize];
        if (p(b) - p(a)).cross(p(c) - p(a)).length_squared() > 1e-16 {
            self.indices.extend([a, b, c]);
        }
    }

    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    /// The same mesh on the other side of the body.
    pub fn mirrored(&self) -> Mesh {
        let flip = |v: &Vec3| vec3(-v.x, v.y, v.z);
        let mut indices = self.indices.clone();
        for t in indices.chunks_mut(3) {
            t.swap(1, 2);
        }
        Mesh { positions: self.positions.iter().map(flip).collect(), normals: self.normals.iter().map(flip).collect(), indices }
    }

    /// Wind every triangle so its front faces the way its vertex normals point.
    pub fn orient(&mut self) {
        for t in self.indices.chunks_mut(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize]);
            let hint = t.iter().map(|&i| self.normals[i as usize]).sum::<Vec3>();
            if (b - a).cross(c - a).dot(hint) < 0.0 {
                t.swap(1, 2);
            }
        }
    }

    /// Merge vertices closer than `tol` and drop the triangles that collapse.
    pub fn weld(&mut self, tol: f32) {
        let map = weld_map(&self.positions, tol);
        for i in &mut self.indices {
            *i = map[*i as usize];
        }
        let mut kept = Vec::with_capacity(self.indices.len());
        for t in self.indices.chunks(3) {
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                kept.extend_from_slice(t);
            }
        }
        self.indices = kept;
        self.compact();
    }

    /// Drop vertices no triangle uses.
    pub fn compact(&mut self) {
        let mut map = vec![u32::MAX; self.positions.len()];
        let mut out = Mesh::default();
        for &i in &self.indices {
            if map[i as usize] == u32::MAX {
                map[i as usize] = out.vertex(self.positions[i as usize], self.normals[i as usize]);
            }
            out.indices.push(map[i as usize]);
        }
        *self = out;
    }
}

/// For each point, the first point of the cluster within `tol` of it that it belongs to.
pub fn weld_map(points: &[Vec3], tol: f32) -> Vec<u32> {
    let cell = |p: Vec3| [(p.x / tol).floor() as i32, (p.y / tol).floor() as i32, (p.z / tol).floor() as i32];
    let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    let mut map: Vec<u32> = (0..points.len() as u32).collect();
    for (i, &p) in points.iter().enumerate() {
        let c = cell(p);
        let mut found = None;
        'search: for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(list) = grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]) {
                        for &j in list {
                            if points[j as usize].distance(p) <= tol {
                                found = Some(map[j as usize]);
                                break 'search;
                            }
                        }
                    }
                }
            }
        }
        match found {
            Some(j) => map[i] = j,
            None => grid.entry(c).or_default().push(i as u32),
        }
    }
    map
}

pub fn gradient(f: &dyn Fn(Vec3) -> f32, p: Vec3) -> Vec3 {
    let h = 0.0015;
    let d = |v: Vec3| f(p + v) - f(p - v);
    vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)) / (2.0 * h)
}

/// Move `p` onto the surface `f = level`.
pub fn project(f: &dyn Fn(Vec3) -> f32, mut p: Vec3, level: f32) -> Vec3 {
    for _ in 0..4 {
        let g = gradient(f, p);
        let step = g * (f(p) - level) / g.length_squared().max(0.25);
        p -= step.clamp_length_max(0.02);
    }
    p
}

/// Node positions along one axis from `low` to `high`: `step` apart, but `fine` apart below
/// `fine_to` (a finer grid where the figure is thin, as at toes).
pub fn nodes(low: f32, high: f32, step: f32, fine: Option<(f32, f32)>) -> Vec<f32> {
    let window = fine.map(|(to, small)| (f32::MIN, to, small));
    nodes_with(low, high, step, &window.into_iter().collect::<Vec<_>>())
}

/// The same, finer inside any of the windows `(from, to, step)`.
pub fn nodes_with(low: f32, high: f32, step: f32, windows: &[(f32, f32, f32)]) -> Vec<f32> {
    let mut out = vec![low];
    let mut at = low;
    while at < high {
        let local = windows.iter().filter(|w| at >= w.0 && at < w.1).map(|w| w.2).fold(step, f32::min);
        at += local;
        out.push(at);
    }
    out
}

/// Edges of the mesh's own indices shared by more than two triangles.
pub fn pinched_edges(mesh: &Mesh) -> usize {
    let mut count: HashMap<(u32, u32), u8> = HashMap::new();
    for t in mesh.indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    count.values().filter(|&&n| n > 2).count()
}

/// The surface of `f` inside the box, on a grid with these nodes.
///
/// A grid cell the surface passes through twice (two sheets of cloth a cell apart, under an
/// arm) gets one corner for both, and the two sheets share an edge of four triangles there. Such
/// a grid is moved by a fraction of a step and the surface taken again, keeping the cleanest.
pub fn net(f: &Field, axes: [Vec<f32>; 3]) -> Mesh {
    let mut best = net_once(f, &axes);
    let mut pinched = pinched_edges(&best);
    for shift in [0.37f32, 0.71, 0.19] {
        if pinched == 0 {
            break;
        }
        let moved: [Vec<f32>; 3] = std::array::from_fn(|k| {
            let a = &axes[k];
            let step = if a.len() > 1 { a[1] - a[0] } else { 0.0 };
            a.iter().map(|x| x - step * shift).chain(std::iter::once(a[a.len() - 1] + step * (1.0 - shift))).collect()
        });
        let mesh = net_once(f, &moved);
        let n = pinched_edges(&mesh);
        if n < pinched {
            (best, pinched) = (mesh, n);
        }
    }
    best
}

fn net_once(f: &Field, axes: &[Vec<f32>; 3]) -> Mesh {
    let [ax, ay, az] = axes;
    let (nx, ny, nz) = (ax.len(), ay.len(), az.len());
    let at = |x: usize, y: usize, z: usize| vec3(ax[x], ay[y], az[z]);
    let mut field = vec![0.0f32; nx * ny * nz];
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let slab = nz.div_ceil(workers);
    std::thread::scope(|scope| {
        for (number, part) in field.chunks_mut(nx * ny * slab).enumerate() {
            scope.spawn(move || {
                for (i, value) in part.iter_mut().enumerate() {
                    let z = number * slab + i / (nx * ny);
                    let d = f(at(i % nx, i / nx % ny, z));
                    *value = if d == 0.0 { 1e-7 } else { d };
                }
            });
        }
    });
    let value = |x: usize, y: usize, z: usize| field[(z * ny + y) * nx + x];
    let mut mesh = Mesh::default();
    let mut cells: HashMap<(usize, usize, usize), u32> = HashMap::new();
    for z in 0..nz - 1 {
        for y in 0..ny - 1 {
            for x in 0..nx - 1 {
                let v: [f32; 8] = std::array::from_fn(|c| value(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2 & 1)));
                if v.iter().all(|&v| v < 0.0) || v.iter().all(|&v| v > 0.0) {
                    continue;
                }
                let (mut sum, mut n) = (Vec3::ZERO, 0.0);
                let place = |c: usize| at(x + (c & 1), y + (c >> 1 & 1), z + (c >> 2 & 1));
                for a in 0..8usize {
                    for bit in [1, 2, 4] {
                        let b = a | bit;
                        if a == b || (v[a] < 0.0) == (v[b] < 0.0) {
                            continue;
                        }
                        sum += place(a).lerp(place(b), v[a] / (v[a] - v[b]));
                        n += 1.0;
                    }
                }
                let size = (place(7) - place(0)).max_element();
                let mut p = sum / n;
                let from = p;
                for _ in 0..2 {
                    let g = gradient(&**f, p);
                    p -= (g * f(p) / g.length_squared().max(0.25)).clamp_length_max(size * 0.5);
                    p = from + (p - from).clamp_length_max(size * 0.6);
                }
                let normal = gradient(&**f, p).normalize_or(Vec3::Y);
                cells.insert((x, y, z), mesh.vertex(p, normal));
            }
        }
    }
    // A quad across every grid edge whose ends differ.
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let here = value(x, y, z) < 0.0;
                for axis in 0..3 {
                    let mut to = [x, y, z];
                    to[axis] += 1;
                    if to[0] >= nx || to[1] >= ny || to[2] >= nz || (value(to[0], to[1], to[2]) < 0.0) == here {
                        continue;
                    }
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    let c = [x, y, z];
                    if c[u] == 0 || c[v] == 0 {
                        continue;
                    }
                    let cell = |du: usize, dv: usize| {
                        let mut k = c;
                        k[u] -= du;
                        k[v] -= dv;
                        cells.get(&(k[0], k[1], k[2])).copied()
                    };
                    let (Some(a), Some(b), Some(c), Some(d)) = (cell(1, 1), cell(0, 1), cell(0, 0), cell(1, 0)) else { continue };
                    let mut q = if here { [a, b, c, d] } else { [a, d, c, b] };
                    // Split along the shorter diagonal.
                    let p = |i: u32| mesh.positions[i as usize];
                    if p(q[1]).distance_squared(p(q[3])) < p(q[0]).distance_squared(p(q[2])) {
                        q.rotate_left(1);
                    }
                    mesh.quad(q[0], q[1], q[2], q[3]);
                }
            }
        }
    }
    mesh.compact();
    mesh
}

/// Split the triangles that a thin sliver of the cut could pass through unseen: all three
/// corners on the kept side, but a middle that is not. Neighbours are split to match, so no
/// crack opens.
fn refine(mesh: &Mesh, f: &dyn Fn(Vec3) -> f32) -> Mesh {
    split(mesh, 3, &|p| (p[0] + p[1]) / 2.0, &|t, out| {
        let p = [t[0], t[1], t[2]].map(|i| out.positions[i as usize]);
        let size = (p[1] - p[0]).length().max((p[2] - p[1]).length()).max((p[0] - p[2]).length());
        let inside = [(p[0] + p[1] + p[2]) / 3.0, (p[0] + p[1]) / 2.0, (p[1] + p[2]) / 2.0, (p[2] + p[0]) / 2.0];
        let hit = size > 0.004 && p.iter().all(|&q| f(q) >= 0.0) && inside.iter().any(|&q| f(q) < 0.0);
        [hit; 3]
    })
}

/// Split every edge longer than `longest`, the new corner put on the surface of `f`: a walked-out
/// corner can stretch an edge across a curve, and anything cut along it then falls off the surface.
pub fn split_long(mesh: &Mesh, longest: f32, f: &dyn Fn(Vec3) -> f32) -> Mesh {
    split(mesh, 4, &|p| project(f, (p[0] + p[1]) / 2.0, 0.0), &|t, out| {
        std::array::from_fn(|k| out.positions[t[k] as usize].distance(out.positions[t[(k + 1) % 3] as usize]) > longest)
    })
}

/// Split the marked edges of each triangle at the point `mid` gives, matched across neighbours.
fn split(mesh: &Mesh, rounds: usize, middle: &dyn Fn([Vec3; 2]) -> Vec3, mark: &dyn Fn(&[u32], &Mesh) -> [bool; 3]) -> Mesh {
    let mut out = mesh.clone();
    for _ in 0..rounds {
        let mut marked: std::collections::HashSet<(u32, u32)> = std::collections::HashSet::new();
        for t in out.indices.chunks(3) {
            let m = mark(t, &out);
            for k in 0..3 {
                if m[k] {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    marked.insert((a.min(b), a.max(b)));
                }
            }
        }
        if marked.is_empty() {
            break;
        }
        let mut next = Mesh { positions: out.positions.clone(), normals: out.normals.clone(), indices: Vec::new() };
        let mut mids: HashMap<(u32, u32), u32> = HashMap::new();
        for t in out.indices.chunks(3) {
            let is = |k: usize| marked.contains(&(t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])));
            let flags = [is(0), is(1), is(2)];
            let mut mid = |k: usize| {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *mids.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (pa, pb) = (next.positions[a as usize], next.positions[b as usize]);
                    let n = (next.normals[a as usize] + next.normals[b as usize]).normalize_or(Vec3::Y);
                    next.vertex(middle([pa, pb]), n)
                })
            };
            match flags {
                [false, false, false] => next.indices.extend_from_slice(t),
                [true, true, true] => {
                    let (m0, m1, m2) = (mid(0), mid(1), mid(2));
                    next.indices.extend([t[0], m0, m2, m0, t[1], m1, m2, m1, t[2], m0, m1, m2]);
                }
                _ => {
                    let count = flags.iter().filter(|&&x| x).count();
                    if count == 1 {
                        let k = flags.iter().position(|&x| x).unwrap();
                        let m = mid(k);
                        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        next.indices.extend([a, m, c, m, b, c]);
                    } else {
                        // Two marked edges meet at one corner `s`; `a` and `b` are the others.
                        let k = flags.iter().position(|&x| !x).unwrap();
                        let (a, b, s) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        let (ma, mb) = (mid((k + 2) % 3), mid((k + 1) % 3));
                        next.indices.extend([s, ma, mb, ma, a, b, ma, b, mb]);
                    }
                }
            }
        }
        out = next;
    }
    out
}

/// Keep the part of the mesh where `f >= 0`, with new vertices on the line `f = 0`.
pub fn clip(mesh: &Mesh, f: &dyn Fn(Vec3) -> f32) -> Mesh {
    let mesh = &refine(mesh, f);
    let values: Vec<f32> = mesh.positions.iter().map(|&p| {
        let v = f(p);
        // A vertex all but on the line is put on it, so no slivers are left.
        if v.abs() < 2e-4 { 0.0 } else { v }
    }).collect();
    let mut out = Mesh { positions: mesh.positions.clone(), normals: mesh.normals.clone(), indices: Vec::new() };
    let mut cuts: HashMap<(u32, u32), u32> = HashMap::new();
    for t in mesh.indices.chunks(3) {
        let mut polygon = Vec::with_capacity(4);
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let (va, vb) = (values[a as usize], values[b as usize]);
            if va >= 0.0 {
                polygon.push(a);
            }
            if (va > 0.0 && vb < 0.0) || (va < 0.0 && vb > 0.0) {
                let key = (a.min(b), a.max(b));
                let at = *cuts.entry(key).or_insert_with(|| {
                    let (i, j) = (key.0 as usize, key.1 as usize);
                    let s = values[i] / (values[i] - values[j]);
                    // Walk to the line itself, which need not be straight.
                    let (mut low, mut high) = (0.0f32, 1.0f32);
                    let mut s = s.clamp(0.0, 1.0);
                    for _ in 0..8 {
                        let v = f(out.positions[i].lerp(out.positions[j], s));
                        if (v >= 0.0) == (values[i] >= 0.0) {
                            low = s;
                        } else {
                            high = s;
                        }
                        s = (low + high) / 2.0;
                    }
                    let p = out.positions[i].lerp(out.positions[j], s);
                    let n = out.normals[i].lerp(out.normals[j], s).normalize_or(Vec3::Y);
                    out.vertex(p, n)
                });
                polygon.push(at);
            }
        }
        if polygon.len() > 2 && !polygon.iter().all(|&i| (i as usize) < values.len() && values[i as usize] == 0.0) {
            for k in 1..polygon.len() - 1 {
                out.tri(polygon[0], polygon[k], polygon[k + 1]);
            }
        }
    }
    out.compact();
    out
}

/// The edges that belong to one triangle only, as that triangle winds them.
pub fn boundary(mesh: &Mesh) -> Vec<(u32, u32)> {
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in mesh.indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let mut out = Vec::new();
    for t in mesh.indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if edges[&(a.min(b), a.max(b))] == 1 {
                out.push((a, b));
            }
        }
    }
    out
}

/// A strip `width` wide along the cut edge where `cut = 0`, lying `lift` above the cloth.
pub fn band(mesh: &Mesh, field: &Field, cut: &dyn Fn(Vec3) -> f32, width: f32, lift: f32) -> Mesh {
    let mut out = Mesh::default();
    let mut made: HashMap<u32, (u32, u32)> = HashMap::new();
    for (a, b) in boundary(mesh) {
        let mid = (mesh.positions[a as usize] + mesh.positions[b as usize]) / 2.0;
        if cut(mid).abs() > 0.003 {
            continue;
        }
        let mut pair = |i: u32| {
            *made.entry(i).or_insert_with(|| {
                let (p, n) = (mesh.positions[i as usize], mesh.normals[i as usize]);
                let g = gradient(cut, p);
                let inward = (g - n * n.dot(g)).normalize_or_zero();
                let far = project(&**field, p + inward * width, 0.0);
                let far_normal = gradient(&**field, far).normalize_or(n);
                (out.vertex(p + n * lift - inward * 0.001, n), out.vertex(far + far_normal * lift, far_normal))
            })
        };
        let ((p0, q0), (p1, q1)) = (pair(a), pair(b));
        out.quad(p1, p0, q0, q1);
    }
    out
}

/// A pointed strip through `path`, laid on the surface of `field`: one drawn fold.
pub fn stroke(out: &mut Mesh, field: &Field, path: &[Vec3], width: f32) {
    if path.len() < 2 {
        return;
    }
    const STEPS: usize = 10;
    let at = |t: f32| {
        let x = t * (path.len() - 1) as f32;
        let i = (x as usize).min(path.len() - 2);
        path[i].lerp(path[i + 1], x - i as f32)
    };
    let mut previous: Option<[u32; 2]> = None;
    for k in 0..=STEPS {
        let t = k as f32 / STEPS as f32;
        let p = project(&**field, at(t), 0.0);
        let n = gradient(&**field, p).normalize_or(Vec3::Y);
        let ahead = project(&**field, at((t + 0.05).min(1.0)), 0.0) - project(&**field, at((t - 0.05).max(0.0)), 0.0);
        let across = n.cross(ahead).normalize_or_zero();
        // Thick near the start, a long thin tail: how a drawn crease is shaped.
        let w = width * (t * 3.0).min(1.0) * (1.0 - t).powf(0.8) + 0.0002;
        let side = |s: f32| {
            let q = project(&**field, p + across * s * w / 2.0, 0.0);
            q + gradient(&**field, q).normalize_or(n) * 0.0016
        };
        let now = [out.vertex(side(-1.0), n), out.vertex(side(1.0), n)];
        if let Some(before) = previous {
            out.quad(before[0], before[1], now[1], now[0]);
        }
        previous = Some(now);
    }
}
