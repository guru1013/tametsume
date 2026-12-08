//! Ears, neck and the clothed shoulders under them.

use crate::curve::{lerp, spline};
use crate::head::{Head, Layout};
use crate::mesh::Mesh;
use glam::{Vec3, vec2, vec3};
use std::f32::consts::{PI, TAU};

/// Neck texture rows run between these heights.
pub const NECK_TOP: f32 = 0.22;
pub const NECK_BOTTOM: f32 = -0.40;

/// The cross-section of neck or shoulders at height `y`: half width, half depth, centre z.
fn neck_section(y: f32) -> (f32, f32, f32) {
    (
        spline(&[(-0.38, 0.215), (-0.27, 0.158), (-0.14, 0.132), (0.0, 0.136), (0.22, 0.145)], y),
        spline(&[(-0.38, 0.190), (-0.27, 0.152), (-0.14, 0.140), (0.22, 0.148)], y),
        spline(&[(-0.38, -0.125), (-0.14, -0.095), (0.0, -0.075), (0.22, -0.065)], y),
    )
}

pub fn shoulder_section(y: f32) -> (f32, f32, f32) {
    (
        spline(&[(-0.80, 0.70), (-0.68, 0.68), (-0.55, 0.61), (-0.46, 0.45), (-0.38, 0.26), (-0.31, 0.185), (-0.26, 0.17)], y),
        spline(&[(-0.80, 0.30), (-0.55, 0.29), (-0.40, 0.23), (-0.31, 0.185), (-0.26, 0.175)], y),
        spline(&[(-0.80, -0.13), (-0.40, -0.13), (-0.26, -0.105)], y),
    )
}

fn ring(mesh: &mut Mesh, columns: usize, mut point: impl FnMut(f32) -> (Vec3, glam::Vec2)) {
    for c in 0..columns {
        let theta = -PI + TAU * c as f32 / (columns - 1) as f32;
        let (p, uv) = point(theta);
        mesh.push(p, uv, 1.0);
    }
}

pub fn neck(width: f32) -> Mesh {
    const ROWS: usize = 22;
    const COLUMNS: usize = 37;
    let mut mesh = Mesh::default();
    for r in 0..ROWS {
        let y = lerp(-0.38, NECK_TOP, r as f32 / (ROWS - 1) as f32);
        let (a, b, z) = neck_section(y);
        let thick = 1.07 + 0.2 * width;
        let (a, b) = (a * thick, b * (1.0 + 0.1 * width));
        ring(&mut mesh, COLUMNS, |t| {
            let p = vec3(a * t.sin(), y, z + b * t.cos());
            (p, vec2(0.5 + 0.5 * (t + PI) / TAU, (NECK_TOP - y) / (NECK_TOP - NECK_BOTTOM)))
        });
    }
    mesh.grid(0, ROWS, COLUMNS);
    mesh.smooth_normals();
    // A flat front, as drawn necks have: one clean shadow edge at most.
    for n in &mut mesh.normals {
        *n = vec3(n.x, n.y * 0.4, n.z).normalize_or(Vec3::Z);
    }
    mesh
}

/// The shoulders where the neck is thicker than the collar was cut for.
fn around_neck(y: f32, thick: f32) -> (f32, f32, f32) {
    let (a, b, z) = shoulder_section(y);
    if y < -0.42 {
        return (a, b, z);
    }
    let (na, nb, nz) = neck_section(y);
    (a.max(na * thick + 0.02), b.max(nb * thick + 0.02 + (nz - z).abs()), z)
}

pub fn shoulders(neck: f32) -> Mesh {
    let thick = 1.07 + 0.2 * neck;
    const ROWS: usize = 26;
    const COLUMNS: usize = 49;
    let mut mesh = Mesh::default();
    for r in 0..ROWS {
        let k = r as f32 / (ROWS - 1) as f32;
        ring(&mut mesh, COLUMNS, |t| {
            // The neckline dips toward the front.
            let top = -0.265 - 0.035 * t.cos().max(0.0).powi(3);
            let y = lerp(-0.80, top, k);
            let (a, b, z) = around_neck(y, thick);
            // Squarer than an ellipse, so the shoulders have a shape.
            let squared = |v: f32| v.signum() * v.abs().powf(0.8);
            let lift = if k > 0.999 { 0.012 } else { 0.0 };
            let p = vec3((a + lift) * squared(t.sin()), y, z + (b + lift) * squared(t.cos()));
            (p, vec2((t + PI) / TAU, k))
        });
    }
    mesh.grid(0, ROWS, COLUMNS);
    mesh.smooth_normals();
    mesh.append(&stand_collar(neck));
    mesh
}

fn stand_collar(neck_width: f32) -> Mesh {
    const ROWS: usize = 5;
    const COLUMNS: usize = 49;
    let mut mesh = Mesh::default();
    let thick = 1.07 + 0.2 * neck_width;
    for r in 0..ROWS {
        let k = r as f32 / (ROWS - 1) as f32;
        ring(&mut mesh, COLUMNS, |t| {
            // Open in a V at the front, higher behind.
            let gap = (-(t / 0.22).powi(2)).exp();
            let top = -0.17 + 0.03 * (-t.cos()).max(0.0) - 0.09 * gap;
            let y = lerp(-0.31, top, k);
            let (a, b, z) = neck_section(y);
            let out = 0.018 + 0.016 * k;
            let p = vec3((a * thick + out) * t.sin(), y, z + (b + out) * t.cos());
            (p, vec2((t + PI) / TAU, k))
        });
    }
    mesh.grid(0, ROWS, COLUMNS);
    mesh.smooth_normals();
    mesh
}

/// One ear, on the side given by `side` (+1 is the character's left).
pub fn ear(head: &Head, layout: &Layout, side: f32) -> Mesh {
    const AROUND: usize = 28;
    // Radius fraction and how far each ring stands off the head.
    const RINGS: [(f32, f32); 6] = [(0.0, 0.016), (0.34, 0.012), (0.62, 0.020), (0.80, 0.042), (0.94, 0.040), (1.0, 0.020)];
    let top = layout.rest_eye.1 + layout.rest_eye.3 * 0.62;
    let bottom = layout.nose_y - 0.004;
    let (centre_y, half_h) = ((top + bottom) / 2.0, (top - bottom) / 2.0);
    let centre_z = -0.085;
    let half_w = 0.062;
    // Height of the skull's side at the ear, so the ear sits on it.
    let skull_x = |y: f32, z: f32| {
        let h = head.ring_of(y);
        let mut best = (f32::MAX, 0.3);
        for i in 0..=30 {
            let theta = 1.1 + 1.1 * i as f32 / 30.0;
            let p = head.base(theta, h);
            if (p.z - z).abs() < best.0 {
                best = ((p.z - z).abs(), p.x);
            }
        }
        best.1
    };
    let mut mesh = Mesh::default();
    let point = |mesh: &mut Mesh, angle: f32, fraction: f32, lift: f32| {
        // Wide and round at the top, narrow lobe at the bottom, leaning back.
        let (s, c) = angle.sin_cos();
        let width = half_w * (0.82 + 0.18 * s);
        let y = centre_y + half_h * fraction * s;
        let z = centre_z - width * fraction * c - 0.20 * (y - centre_y);
        // The back edge stands further off the head than the front.
        let flare = 0.05 * (fraction * c).max(0.0);
        let x = skull_x(y, z) + lift - 0.014 + flare;
        let uv = vec2(0.25 + 0.23 * fraction * c, 0.5 - 0.46 * fraction * s);
        mesh.push(vec3(side * x, y, z), uv, 1.0)
    };
    for (fraction, lift) in RINGS {
        for i in 0..=AROUND {
            point(&mut mesh, TAU * i as f32 / AROUND as f32, fraction, lift);
        }
    }
    // The wall from the rim back into the head.
    for i in 0..=AROUND {
        point(&mut mesh, TAU * i as f32 / AROUND as f32, 0.84, -0.03);
    }
    let columns = AROUND + 1;
    for r in 0..RINGS.len() {
        for c in 0..AROUND {
            let at = |r: usize, c: usize| (r * columns + c) as u32;
            // Seen from the character's left the ring runs backward as the angle grows.
            if side > 0.0 {
                mesh.quad(at(r, c), at(r + 1, c), at(r + 1, c + 1), at(r, c + 1));
            } else {
                mesh.quad(at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c));
            }
        }
    }
    mesh.smooth_normals();
    mesh
}
