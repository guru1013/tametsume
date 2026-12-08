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

/// `reach` is the share of the ring that shows, 0 for none.
pub fn angel(head: &Head, sections: &mut Vec<Section>, reach: f32) {
    if reach <= 0.0 {
        return;
    }
    const COLUMNS: usize = 120;
    const ROWS: usize = 3;
    let half = 0.008 + 0.012 * reach;
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for s in sections.iter().filter(|s| s.name != "tie" && s.name != "ring") {
        for surface in [&s.lit, &s.shade] {
            for t in surface.indices.chunks_exact(3) {
                tris.push([0, 1, 2].map(|k| surface.positions[t[k] as usize]));
            }
        }
    }
    // [column][row] -> distance from the middle, if any hair lies there.
    let mut grid = vec![[None::<(Vec3, f32)>; ROWS]; COLUMNS];
    for (c, column) in grid.iter_mut().enumerate() {
        let theta = std::f32::consts::TAU * c as f32 / COLUMNS as f32;
        let centre = 0.17 + 0.03 * theta.cos();
        for (r, slot) in column.iter_mut().enumerate() {
            let y = centre + half * (r as f32 / (ROWS - 1) as f32 * 2.0 - 1.0);
            let dir = direction(theta, head.phi_at(theta, y));
            let far = tris.iter().filter_map(|t| hit(Vec3::ZERO, dir, t)).fold(0.0f32, f32::max);
            if far > 0.0 {
                *slot = Some((dir * (far + 0.004), far));
            }
        }
    }
    let hash = |n: usize| ((n as f32 * 12.9898).sin() * 43758.547).fract().abs();
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for c in 0..COLUMNS {
        let d = (c + 1) % COLUMNS;
        // Pieces about a sixth of the way round, with gaps between them.
        if hash(c / 9) > 0.45 + 0.4 * reach {
            continue;
        }
        let ok = (0..ROWS).all(|r| match (grid[c][r], grid[d][r]) {
            (Some(a), Some(b)) => (a.1 - b.1).abs() < 0.035,
            _ => false,
        });
        if !ok {
            continue;
        }
        let base = vertices.len();
        for r in 0..ROWS {
            for column in [c, d] {
                vertices.push(Vertex { at: grid[column][r].unwrap().0, follow: [None; 2] });
            }
        }
        for r in 0..ROWS - 1 {
            let i = base + r * 2;
            // Counter-clockwise from outside: round the head toward +theta, up the rows.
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
    let mut section = Section { name: "ring", ..Default::default() };
    add(&mut section.light, &vertices, &triangles, 0.5);
    sections.push(section);
}
