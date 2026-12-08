//! Closed triangle meshes from a few primitives. Every primitive is a solid wound outward, which
//! the shading, the outlines and the inside tests all rely on.

use glam::{Mat3, Vec3, vec3};
use std::f32::consts::{PI, TAU};

#[derive(Default, Clone)]
pub struct Solid {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
}

impl Solid {
    fn rows(&mut self, rows: &[Vec<Vec3>], wrap: bool, flip: bool) {
        let first = self.positions.len() as u32;
        let columns = rows[0].len();
        for row in rows {
            self.positions.extend(row);
        }
        let at = |r: usize, c: usize| first + (r * columns + c % columns) as u32;
        let across = if wrap { columns } else { columns - 1 };
        for r in 0..rows.len() - 1 {
            for c in 0..across {
                let q = [at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c)];
                for mut t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    if flip {
                        t.swap(1, 2);
                    }
                    let [a, b, d] = t.map(|i| self.positions[i as usize]);
                    if (b - a).cross(d - a).length_squared() > 1e-18 {
                        self.indices.extend(t);
                    }
                }
            }
        }
    }

    /// Six times the volume inside; negative when the faces point inward.
    pub fn volume(&self) -> f32 {
        let origin = self.positions.first().copied().unwrap_or(Vec3::ZERO);
        self.indices.chunks(3).map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize] - origin);
            a.dot(b.cross(c))
        }).sum()
    }

    fn outward(mut self) -> Solid {
        if self.volume() < 0.0 {
            for t in self.indices.chunks_mut(3) {
                t.swap(1, 2);
            }
        }
        self
    }

    pub fn append(&mut self, other: &Solid) {
        let first = self.positions.len() as u32;
        self.positions.extend(&other.positions);
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }

    /// Area-weighted normals of the vertices as they are indexed: separate faces keep a hard edge.
    pub fn normals(&self) -> Vec<Vec3> {
        let mut sum = vec![Vec3::ZERO; self.positions.len()];
        for t in self.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize]);
            let n = (b - a).cross(c - a);
            for &i in t {
                sum[i as usize] += n;
            }
        }
        sum.into_iter().map(|n| n.normalize_or(Vec3::Y)).collect()
    }
}

/// A sheet with thickness: `inner[r][c]` and `outer[r][c]` face each other. With `wrap` the
/// columns go all the way round (a band).
pub fn slab(inner: &[Vec<Vec3>], outer: &[Vec<Vec3>], wrap: bool) -> Solid {
    let mut s = Solid::default();
    s.rows(outer, wrap, false);
    s.rows(inner, wrap, true);
    let rows = inner.len();
    let columns = inner[0].len();
    let row = |r: usize| -> Vec<Vec<Vec3>> {
        let mut pair = vec![inner[r].clone(), outer[r].clone()];
        if wrap {
            for p in &mut pair {
                p.push(p[0]);
            }
        }
        pair
    };
    s.rows(&row(0), false, false);
    s.rows(&row(rows - 1), false, true);
    if !wrap {
        let column = |c: usize| vec![inner.iter().map(|r| r[c]).collect::<Vec<_>>(), outer.iter().map(|r| r[c]).collect()];
        s.rows(&column(0), false, true);
        s.rows(&column(columns - 1), false, false);
    }
    s.outward()
}

/// A flat strip along `path`, `width` across `side[i]` and `thick` through.
pub fn strip(path: &[Vec3], side: &[Vec3], width: &[f32], thick: f32) -> Solid {
    let n = path.len();
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    for i in 0..n {
        let along = (path[(i + 1).min(n - 1)] - path[i.saturating_sub(1)]).normalize_or(-Vec3::Y);
        let across = (side[i] - along * side[i].dot(along)).normalize_or(Vec3::X);
        let out = along.cross(across).normalize_or(Vec3::Z) * thick / 2.0;
        let at: Vec<Vec3> = [-0.5, -0.17, 0.17, 0.5].iter().map(|k| path[i] + across * (k * width[i])).collect();
        inner.push(at.iter().map(|&p| p - out).collect());
        outer.push(at.iter().map(|&p| p + out).collect());
    }
    slab(&inner, &outer, false)
}

/// A tube along `path` with a radius at each point; `closed` joins the ends into a ring,
/// otherwise they are capped.
pub fn tube(path: &[Vec3], radius: &[f32], sides: usize, closed: bool) -> Solid {
    let n = path.len();
    let tangent = |i: usize| {
        let (a, b) = if closed { (path[(i + n - 1) % n], path[(i + 1) % n]) } else { (path[i.saturating_sub(1)], path[(i + 1).min(n - 1)]) };
        (b - a).normalize_or(Vec3::Y)
    };
    let mut up = tangent(0).any_orthonormal_vector();
    let mut rings: Vec<Vec<Vec3>> = Vec::new();
    let mut ups = Vec::new();
    for i in 0..n {
        let t = tangent(i);
        up = (up - t * up.dot(t)).normalize_or(t.any_orthonormal_vector());
        ups.push(up);
    }
    if closed {
        // Spread the twist that is left after going round over the whole ring.
        let t = tangent(0);
        let end = (up - t * up.dot(t)).normalize_or(ups[0]);
        let twist = end.cross(ups[0]).dot(t).atan2(end.dot(ups[0]));
        for (i, u) in ups.iter_mut().enumerate() {
            *u = glam::Quat::from_axis_angle(tangent(i), twist * i as f32 / n as f32) * *u;
        }
    }
    for i in 0..n {
        let (t, u) = (tangent(i), ups[i]);
        let v = t.cross(u);
        rings.push((0..sides).map(|k| {
            let a = k as f32 / sides as f32 * TAU;
            path[i] + (u * a.cos() + v * a.sin()) * radius[i]
        }).collect());
    }
    let mut s = Solid::default();
    if closed {
        rings.push(rings[0].clone());
        s.rows(&rings, true, false);
    } else {
        s.rows(&rings, true, false);
        s.rows(&[vec![path[0]; sides], rings[0].clone()], true, false);
        s.rows(&[rings[n - 1].clone(), vec![path[n - 1]; sides]], true, false);
    }
    s.outward()
}

/// A superellipsoid: `power` 1 a ball, smaller squarer. `axes` are its own x, y, z.
pub fn lump(centre: Vec3, axes: Mat3, half: Vec3, power: f32, around: usize) -> Solid {
    let bend = |v: f32| v.signum() * v.abs().powf(power);
    let down = around / 2 + 1;
    let rows: Vec<Vec<Vec3>> = (0..down)
        .map(|r| {
            let v = r as f32 / (down - 1) as f32 * PI - PI / 2.0;
            let (sv, cv) = if r == 0 { (-1.0, 0.0) } else if r == down - 1 { (1.0, 0.0) } else { v.sin_cos() };
            (0..around)
                .map(|c| {
                    let (su, cu) = (c as f32 / around as f32 * TAU).sin_cos();
                    centre + axes * (vec3(bend(cv) * bend(cu), bend(sv), bend(cv) * bend(su)) * half)
                })
                .collect()
        })
        .collect();
    let mut s = Solid::default();
    s.rows(&rows, true, false);
    s.outward()
}

/// A quadratic curve from `a` to `b` pulled toward `c`.
pub fn bend(a: Vec3, c: Vec3, b: Vec3, steps: usize) -> Vec<Vec3> {
    (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            a.lerp(c, t).lerp(c.lerp(b, t), t)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every edge of a closed solid, by place, is walked once each way.
    pub fn closed(s: &Solid) -> bool {
        let key = |i: u32| s.positions[i as usize].to_array().map(|v| (v * 2e5).round() as i64);
        let mut edges = std::collections::HashMap::<([i64; 3], [i64; 3]), i32>::new();
        for t in s.indices.chunks(3) {
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                if a != b {
                    *edges.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                }
            }
        }
        edges.values().all(|&v| v == 0)
    }

    #[test]
    fn primitives_are_closed_and_wound_outward() {
        let ring: Vec<Vec3> = (0..20).map(|i| vec3((i as f32 / 20.0 * TAU).cos(), 0.0, (i as f32 / 20.0 * TAU).sin())).collect();
        let band = |k: f32, y: f32| ring.iter().map(|p| *p * k + Vec3::Y * y).collect::<Vec<_>>();
        let all = [
            lump(Vec3::ONE, Mat3::IDENTITY, vec3(0.1, 0.2, 0.3), 0.5, 12),
            tube(&ring, &[0.1; 20], 8, true),
            tube(&ring[..7], &[0.1; 7], 8, false),
            slab(&[band(1.0, 0.0), band(1.0, 0.2)], &[band(1.1, 0.0), band(1.1, 0.2)], true),
            strip(&ring[..6], &[Vec3::Y; 6], &[0.1; 6], 0.02),
        ];
        for (i, s) in all.iter().enumerate() {
            assert!(closed(s), "primitive {i} is open");
            assert!(s.volume() > 0.0, "primitive {i} is inside out");
        }
    }
}
