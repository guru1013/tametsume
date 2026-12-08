//! The angel ring: one highlight band that runs round the head at a steady height and is
//! broken into pieces where the locks part or step.

use super::geo::{Head, Section, Vertex, add, direction};
use glam::Vec3;

/// First hit of the ray from the middle of the head, outermost, with a triangle.
fn hit(origin: Vec3, dir: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-9 {
        return None;
    }
    let s = origin - t[0];
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    let d = e2.dot(q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && d > 0.0).then_some(d)
}

/// Height of the ring's middle at angle `theta` from the face: an arc that is highest in the
/// middle of the front and dips toward the sides, so it follows the dome of the head.
pub fn height(theta: f32) -> f32 {
    0.2 - 0.075 * theta.sin().powi(2) + 0.015 * theta.cos()
}

/// `reach` is the share of the ring that shows, 0 for none.
pub fn angel(head: &Head, sections: &mut Vec<Section>, reach: f32) {
    if reach <= 0.0 {
        return;
    }
    const COLUMNS: usize = 144;
    const ROWS: usize = 3;
    let half = 0.012 + 0.014 * reach;
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for s in sections.iter().filter(|s| s.name != "tie" && s.name != "ring") {
        for surface in [&s.lit, &s.shade] {
            for t in surface.indices.chunks_exact(3) {
                tris.push([0, 1, 2].map(|k| surface.positions[t[k] as usize]));
            }
        }
    }
    let hash = |n: usize| ((n as f32 * 12.9898 + 4.1).sin() * 43758.547).fract().abs();
    // Short curved pieces of different lengths, with gaps between, each narrowing to a point at
    // both ends. `width[c]` is the share of the full width at column c; 0 in the gaps.
    let mut width = vec![0.0f32; COLUMNS];
    let (mut c, mut n) = (0usize, 0usize);
    while c < COLUMNS {
        let len = 7 + (hash(n) * 12.0) as usize;
        let gap = 2 + (hash(n + 91) * 4.0 * (1.2 - reach)) as usize;
        for k in 0..len.min(COLUMNS - c) {
            let t = (k as f32 + 0.5) / len as f32;
            width[c + k] = (std::f32::consts::PI * t).sin().powf(0.6);
        }
        c += len + gap;
        n += 1;
    }
    // [column][row] -> point on the outermost hair, and its distance from the middle.
    let mut grid = vec![[None::<(Vec3, f32)>; ROWS]; COLUMNS];
    for (c, column) in grid.iter_mut().enumerate() {
        if width[c] < 0.05 {
            continue;
        }
        let theta = std::f32::consts::TAU * c as f32 / COLUMNS as f32;
        for (r, slot) in column.iter_mut().enumerate() {
            let y = height(theta) + half * width[c] * (r as f32 / (ROWS - 1) as f32 * 2.0 - 1.0);
            let dir = direction(theta, head.phi_at(theta, y));
            let far = tris.iter().filter_map(|t| hit(Vec3::ZERO, dir, t)).fold(0.0f32, f32::max);
            if far > 0.0 {
                *slot = Some((dir * (far + 0.004), far));
            }
        }
    }
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut shown = vec![false; COLUMNS];
    for c in 0..COLUMNS {
        let d = (c + 1) % COLUMNS;
        let ok = (0..ROWS).all(|r| match (grid[c][r], grid[d][r]) {
            (Some(a), Some(b)) => (a.1 - b.1).abs() < 0.035,
            _ => false,
        });
        if !ok {
            continue;
        }
        shown[c] = true;
        let base = vertices.len();
        for r in 0..ROWS {
            for column in [c, d] {
                vertices.push(Vertex { at: grid[column][r].unwrap().0, follow: [None; 2] });
            }
        }
        for r in 0..ROWS - 1 {
            let i = base + r * 2;
            triangles.push([i, i + 1, i + 3]);
            triangles.push([i, i + 3, i + 2]);
        }
    }
    // Face outward.
    for t in &mut triangles {
        let [a, b, c] = t.map(|k| vertices[k].at);
        if (b - a).cross(c - a).dot(a + b + c) < 0.0 {
            t.swap(1, 2);
        }
    }
    if triangles.is_empty() {
        return;
    }
    // A streak never runs into the ring: drop the streak faces where a piece of the ring lies.
    for s in sections.iter_mut() {
        let surface = &mut s.light;
        let mut kept = Vec::new();
        for t in surface.indices.chunks_exact(3) {
            let m = (surface.positions[t[0] as usize] + surface.positions[t[1] as usize] + surface.positions[t[2] as usize]) / 3.0;
            let theta = m.x.atan2(m.z).rem_euclid(std::f32::consts::TAU);
            let column = ((theta / std::f32::consts::TAU * COLUMNS as f32) as usize) % COLUMNS;
            let near = (column + COLUMNS - 1..=column + COLUMNS + 1).any(|k| shown[k % COLUMNS]);
            let elevation = m.y.atan2(m.x.hypot(m.z));
            let ring = head.phi_at(theta, height(theta));
            if near && (elevation - ring).abs() < 0.22 {
                continue;
            }
            kept.extend_from_slice(t);
        }
        surface.indices = kept;
    }
    let mut section = Section { name: "ring", ..Default::default() };
    add(&mut section.light, &vertices, &triangles, 0.5);
    sections.push(section);
}
