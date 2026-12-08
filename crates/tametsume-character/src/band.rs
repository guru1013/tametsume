//! What a band does to flesh, from simple physics rather than a drawn profile.
//!
//! The limb is cut into meridians. Along each, the band holds the skin at its depth, and the
//! tissue is incompressible: what it pushes out of one place flows along the limb and has to
//! come up somewhere. The unknown is that flow, so volume is kept by construction. It settles
//! where the energy is least:
//!
//! - stiffness: skin resists leaving its resting place (`K w²`),
//! - tension: it resists being stretched into a slope (`T w'²`),
//! - bending: it resists curvature (`B w''²`),
//! - flow: moving tissue far costs (`flux²`), so what is displaced stays near.
//!
//! Firmness is stiffness: firm flesh passes the volume further and rises less. The fabric on the
//! covered side is one piece with the band: next to it the knit is pulled almost as tight, and it
//! eases over a few centimetres to a light press. So flesh neither springs out into a rim below
//! the band nor stands up under the fabric. Nothing draws a lip, an overhang or a droop.

use glam::Vec3;
use std::f32::consts::TAU;

/// Metres of one cell along the limb.
const CELL: f32 = 0.001;
const MERIDIANS: usize = 48;
/// How deep the covering presses far from its band, as a part of the band's depth, and the
/// metres over which it eases to that.
const FABRIC_PRESS: f64 = 0.25;
const FABRIC_EASE: f64 = 0.018;

/// What the solve needs to know of a band. Lengths in metres.
pub struct Setting {
    /// Distance along the limb of the band's centre.
    pub centre: f32,
    pub width: f32,
    pub depth: f32,
    /// -1 bare skin toward the start of the bone, +1 toward its end.
    pub bare: f32,
    pub firmness: f32,
    /// How hard the covering holds, 1 not at all (a bare strap).
    pub fabric: f32,
    /// How much softer the soft side is than the side opposite.
    pub uneven: f32,
    /// Over 1 adds a round bulge beside the open edge; 1 leaves the solve as it is.
    pub exaggerate: f32,
}

/// The displacement out of the resting surface, by meridian and distance along the limb.
pub struct Solved {
    /// One row per meridian, one value per cell, metres.
    rows: Vec<Vec<f32>>,
    /// Net volume made or lost, as a part of the volume the band displaced.
    pub volume_error: f32,
    /// The volume under the band, cubic millimetres.
    pub displaced_mm3: f32,
    /// The highest swell, millimetres.
    pub peak_mm: f32,
}

/// Solve a banded symmetric positive system in place: `a[i][k]` is the entry `(i, i - k)`.
fn cholesky(a: &mut [[f64; 4]], b: &mut [f64]) {
    let n = b.len();
    for i in 0..n {
        for k in (1..=3.min(i)).rev() {
            let j = i - k;
            let mut v = a[i][k];
            for (m, &left) in a[i].iter().enumerate().take(3.min(i) + 1).skip(k + 1) {
                v -= left * a[j][m - k];
            }
            a[i][k] = v / a[j][0];
        }
        let mut d = a[i][0];
        for v in &a[i][1..=3.min(i)] {
            d -= v * v;
        }
        a[i][0] = d.max(1e-300).sqrt();
    }
    for i in 0..n {
        for m in 1..=3.min(i) {
            b[i] -= a[i][m] * b[i - m];
        }
        b[i] /= a[i][0];
    }
    for i in (0..n).rev() {
        for m in 1..=3.min(n - 1 - i) {
            b[i] -= a[i + m][m] * b[i + m];
        }
        b[i] /= a[i][0];
    }
}

/// One meridian: `radius` per cell, how much `soft`er than average it is (-1..1).
fn meridian(radius: &[f64], soft: f64, s: &Setting) -> Vec<f64> {
    let n = radius.len();
    let h = CELL as f64;
    let firm = s.firmness as f64;
    // How far the volume spreads, and the lengths of tension and bending.
    let (spread, tension, bend) = (0.010 + 0.025 * firm, 0.003 + 0.007 * firm, 0.002 + 0.002 * firm);
    let depth = s.depth as f64;
    // Distance past the open edge, positive on the bare side.
    let past = |i: f64| s.bare as f64 * ((i + 0.5) * h - s.centre as f64) - s.width as f64 / 2.0;
    let step = |from: f64, to: f64, x: f64| {
        let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // How near the band a covered cell is, 1 at its edge.
    let near = |i: f64| (-(-past(i) - s.width as f64).max(0.0) / FABRIC_EASE).exp();
    // How hard the covering holds a cell: hardest beside the band, fading toward the end of
    // the limb, past which it goes on holding.
    let covering = |i: f64| {
        if past(i) >= -(s.width as f64) {
            return 0.0;
        }
        let end = if s.bare < 0.0 { n as f64 - i } else { i } * h;
        (s.fabric as f64 - 1.0) * (1.0 + 4.0 * near(i)) * step(0.0, 0.12, end)
    };
    // Where the covering would take the skin.
    let squeeze = |i: f64| depth * (FABRIC_PRESS + (1.0 - FABRIC_PRESS) * near(i));
    let strap = |i: usize| (-(s.width as f64)..=0.0).contains(&past(i as f64));
    let stiff = 1.0 - s.uneven as f64 * soft;
    let mut w = vec![0.0f64; n];
    // The area of a ring is `R w + w²/2`; the square term is taken from the last round.
    for _ in 0..5 {
        let square: Vec<f64> = w.iter().map(|w| w * w / 2.0).collect();
        // The flow through the n - 1 faces between cells; none through the ends of the limb.
        let (mut a, mut b) = (vec![[0.0f64; 4]; n - 1], vec![0.0f64; n - 1]);
        // `w` of a cell as flows (index, factor) and a constant.
        let cell = |i: usize| -> ([(usize, f64); 2], f64) {
            let k = 1.0 / (h * radius[i]);
            let before = if i > 0 { (i - 1, k) } else { (0, 0.0) };
            let after = if i < n - 1 { (i, -k) } else { (0, 0.0) };
            ([before, after], -square[i] / radius[i])
        };
        // Add `weight * (sum of terms + constant)²`.
        let mut add = |terms: &[(usize, f64)], constant: f64, weight: f64| {
            for &(i, p) in terms {
                b[i] -= weight * p * constant;
                for &(j, q) in terms {
                    if j <= i && i - j <= 3 {
                        a[i][i - j] += weight * p * q;
                    }
                }
            }
        };
        // Combine the flows of neighbouring cells, adding like terms.
        let mix = |cells: &[(usize, f64)]| -> (Vec<(usize, f64)>, f64) {
            let mut terms: Vec<(usize, f64)> = Vec::new();
            let mut constant = 0.0;
            for &(i, factor) in cells {
                let (flows, c) = cell(i);
                constant += c * factor;
                for (j, p) in flows {
                    if p != 0.0 {
                        match terms.iter_mut().find(|t| t.0 == j) {
                            Some(t) => t.1 += p * factor,
                            None => terms.push((j, p * factor)),
                        }
                    }
                }
            }
            (terms, constant)
        };
        for i in 0..n {
            let (terms, c) = mix(&[(i, 1.0)]);
            add(&terms, c, h * stiff);
            add(&terms, c + squeeze(i as f64), h * stiff * covering(i as f64));
            if strap(i) {
                add(&terms, c + depth, h * 1e5);
            }
            if i + 1 < n {
                let (terms, c) = mix(&[(i, -1.0 / h), (i + 1, 1.0 / h)]);
                add(&terms, c, h * stiff * (1.0 + covering(i as f64 + 0.5)) * tension * tension);
            }
            if i > 0 && i + 1 < n {
                let k = 1.0 / (h * h);
                let (terms, c) = mix(&[(i - 1, k), (i, -2.0 * k), (i + 1, k)]);
                add(&terms, c, h * bend.powi(4));
            }
        }
        for (i, row) in a.iter_mut().enumerate() {
            let r = radius[i];
            row[0] += h / (r * r * spread * spread);
        }
        cholesky(&mut a, &mut b);
        for (i, w) in w.iter_mut().enumerate() {
            let (flows, c) = cell(i);
            *w = c + flows.iter().map(|&(j, p)| p * b[j]).sum::<f64>();
        }
    }
    w
}

/// What exaggeration adds on the bare side, in the same unit as the swell's height `top`: a
/// round bulge standing highest a little way from the edge and dying away beyond, so that the
/// limb further on keeps its shape. Nothing under the band or its covering.
fn bulge(top: f64, cell: usize, s: &Setting) -> f64 {
    let past = s.bare as f64 * ((cell as f64 + 0.5) * CELL as f64 - s.centre as f64) - s.width as f64 / 2.0;
    if past <= 0.0 {
        return 0.0;
    }
    let v = past / 0.018;
    let fade = ((past - 0.03) / 0.06).clamp(0.0, 1.0);
    top * v * (1.0 - v).exp() * (1.0 - fade * fade * (3.0 - 2.0 * fade))
}

/// Solve a band on a limb `length` long whose resting radius at a distance and angle is
/// `radius`; `soft` is the angle of its soft side.
pub fn solve(length: f32, radius: impl Fn(f32, f32) -> f32, soft: f32, setting: &Setting) -> Solved {
    let n = ((length / CELL).round() as usize).max(8);
    let mut rows = Vec::with_capacity(MERIDIANS);
    let (mut net, mut pushed, mut peak) = (0.0f64, 0.0f64, 0.0f64);
    for j in 0..MERIDIANS {
        let angle = j as f32 / MERIDIANS as f32 * TAU;
        let r: Vec<f64> = (0..n).map(|i| radius((i as f32 + 0.5) * CELL, angle).max(0.005) as f64).collect();
        let mut w = meridian(&r, (angle - soft).cos() as f64, setting);
        if setting.exaggerate != 1.0 {
            let top = w.iter().copied().fold(0.0, f64::max);
            for (i, w) in w.iter_mut().enumerate() {
                *w += (setting.exaggerate as f64 - 1.0) * bulge(top, i, setting);
            }
        }
        for (i, &w) in w.iter().enumerate() {
            let area = r[i] * w + w * w / 2.0;
            let volume = area * CELL as f64 * (TAU / MERIDIANS as f32) as f64;
            net += volume;
            pushed += (-volume).max(0.0);
            peak = peak.max(w);
        }
        rows.push(w.into_iter().map(|w| w as f32).collect());
    }
    Solved { rows, volume_error: (net.abs() / pushed.max(1e-12)) as f32, displaced_mm3: (pushed * 1e9) as f32, peak_mm: (peak * 1000.0) as f32 }
}

fn spline(p: [f32; 4], t: f32) -> f32 {
    let [a, b, c, d] = p;
    b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
}

impl Solved {
    /// The displacement at a distance along the limb and an angle about it, smooth in both.
    pub fn at(&self, along: f32, angle: f32) -> f32 {
        let n = self.rows[0].len();
        let x = (along / CELL - 0.5).clamp(0.0, (n - 1) as f32);
        let y = angle.rem_euclid(TAU) / TAU * MERIDIANS as f32;
        let (i, j) = (x.floor() as usize, y.floor() as usize);
        let ring: [f32; 4] = std::array::from_fn(|dj| {
            let row = &self.rows[(j + dj + MERIDIANS - 1) % MERIDIANS];
            spline(std::array::from_fn(|di| row[(i + di).saturating_sub(1).min(n - 1)]), x - i as f32)
        });
        spline(ring, y - j as f32)
    }
}

/// The angle about a bone of a position, from `front` toward `outer`.
pub fn angle(p: Vec3, on: Vec3, front: Vec3, outer: Vec3) -> f32 {
    let v = p - on;
    v.dot(outer).atan2(v.dot(front))
}
