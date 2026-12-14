//! Hanging cloth in motion: the cloth of `cloth.rs` run under a stride, to see whether it can
//! follow the body (a skirt too narrow to walk in must stretch, and says so), stays stable, and
//! moves at all. The top of each hanging garment is carried by the skinning; the rest is free
//! and meets the posed body. The body is the rest-pose distance field with each limb carried by
//! its bone (a leg by the thigh above the knee and by the shin below it).

use super::checks::{Pose, Rig, skin};
use super::cloth::Cloth;
use super::garments::{Outfit, Role, weld_pieces};
use crate::{BONES, Wearer};
use glam::{Mat4, Vec3};

#[allow(dead_code)] // `pieces` is for drawing
pub struct Swing {
    pub garment: usize,
    /// Edges stretched past the fabric's limit at the end of the stride, and the worst strain.
    pub overstretched: usize,
    pub worst_strain: f32,
    pub peak_energy: f32,
    /// How far the free corners travelled, the most, in metres.
    pub travelled: f32,
    pub finite: bool,
    /// Frames kept for a filmstrip: corners of each welded piece, per frame.
    pub frames: Vec<Vec<Vec3>>,
    /// The rest corners and the hips matrix at each kept frame.
    pub rest: Vec<Vec3>,
    pub hips: Vec<Mat4>,
    /// The skin weights of each welded corner.
    pub weights: Vec<[(u8, f32); 4]>,
    /// Every bone's matrix at each kept frame.
    pub bones: Vec<Vec<Mat4>>,
    /// Which welded corner each piece corner is (for drawing).
    pub at: Vec<u32>,
    pub pieces: Vec<usize>,
}

pub fn bone(name: &str) -> usize {
    BONES.iter().position(|b| b.0 == name).unwrap_or(0)
}

/// The signed distance to the body in the pose `m`.
pub fn posed_body<'a>(outfit: &'a Outfit, m: &'a [Mat4]) -> impl Fn(Vec3) -> f32 + 'a {
    let form = &outfit.form;
    let (hips, ul, ll, ur, lr) = (bone("hips"), bone("leftUpperLeg"), bone("leftLowerLeg"), bone("rightUpperLeg"), bone("rightLowerLeg"));
    let inv: Vec<Mat4> = [hips, ul, ll, ur, lr].iter().map(|&b| m[b].inverse()).collect();
    let knee = form.leg_line[1].y;
    move |p: Vec3| {
        let trunk = form.trunk(inv[0].transform_point3(p));
        let leg = |u: &Mat4, l: &Mat4| {
            let (qu, ql) = (u.transform_point3(p), l.transform_point3(p));
            form.leg(qu).max(knee - qu.y).min(form.leg(ql).max(ql.y - knee))
        };
        trunk.min(leg(&inv[1], &inv[2])).min(leg(&inv[3], &inv[4]))
    }
}

/// A stride, eased in over `ramp` frames and held for `hold`; `kept` frames are saved.
/// How far the wall stands inside the outer cloth's surface, in metres (negative: under it). Any
/// nearer and the skirt shows through the jacket as patches; any deeper and a thigh pushing the skirt
/// out is squeezed against it.
const WALL: f32 = -0.002;

/// Where a skirt corner sits against the cloth over it: the triangle nearest to it, where in that
/// triangle, and how far off along the cloth's normal.
#[derive(Clone)]
struct Lining {
    sheet: usize,
    corners: [usize; 3],
    bary: [f32; 3],
    /// How far inside the cloth's surface the corner lay at rest.
    off: f32,
}

/// The point of a triangle nearest to `p` and its barycentric coordinates.
fn closest_on_triangle(p: Vec3, t: [Vec3; 3]) -> (Vec3, [f32; 3]) {
    let (ab, ac, ap) = (t[1] - t[0], t[2] - t[0], p - t[0]);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (t[0], [1.0, 0.0, 0.0]);
    }
    let bp = p - t[1];
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (t[1], [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (t[0] + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - t[2];
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (t[2], [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (t[0] + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (t[1] + (t[2] - t[1]) * w, [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (t[0] + ab * v + ac * w, [1.0 - v - w, v, w])
}

pub fn simulate(outfit: &Outfit, wearer: &Wearer, pose: &Pose, ramp: usize, hold: usize, kept: usize) -> Vec<Swing> {
    simulate_with(outfit, wearer, pose, ramp, hold, kept, true)
}

/// How far up from its lowest edge a skirt's hem is kept smooth, and how much it is evened at the edge.
const HEM_BAND: f32 = 0.05;
const HEM_PASSES: usize = 3;

/// The corners within `HEM_BAND` of the lowest edge, each with its neighbours in the same row (the
/// ones beside it along the hem, not above or below) and how fully it is evened.
fn hem_rows(rest: &[Vec3], indices: &[u32]) -> Vec<(usize, Vec<usize>, f32)> {
    let bottom = rest.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let mut near: Vec<Vec<usize>> = vec![Vec::new(); rest.len()];
    for t in indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
            if (rest[a].y - rest[b].y).abs() < 0.006 && !near[a].contains(&b) {
                near[a].push(b);
                near[b].push(a);
            }
        }
    }
    (0..rest.len())
        .filter(|&i| rest[i].y < bottom + HEM_BAND && !near[i].is_empty())
        .map(|i| {
            let t = ((bottom + HEM_BAND - rest[i].y) / HEM_BAND).clamp(0.0, 1.0);
            (i, near[i].clone(), t * t * (3.0 - 2.0 * t))
        })
        .collect()
}

/// The hem's outline is made even: each corner's height goes part of the way to the mean of its
/// neighbours along the hem. Pleats turned by a swinging thigh lift and drop alternate corners by
/// a few millimetres each, which reads as a ragged edge, not as cloth. A corner moves only
/// where it stays clear of the body.
fn even_hem(rows: &[(usize, Vec<usize>, f32)], pos: &mut [Vec3], held: &[bool], body: &dyn Fn(Vec3) -> f32) {
    for _ in 0..HEM_PASSES {
        let before: Vec<f32> = pos.iter().map(|p| p.y).collect();
        for (i, near, t) in rows {
            if held[*i] {
                continue;
            }
            let mean = near.iter().map(|&j| before[j]).sum::<f32>() / near.len() as f32;
            let to = Vec3::new(pos[*i].x, before[*i] + (mean - before[*i]) * 0.5 * t, pos[*i].z);
            if body(to) > 0.004 {
                pos[*i] = to;
            }
        }
    }
}

pub fn simulate_with(outfit: &Outfit, wearer: &Wearer, pose: &Pose, ramp: usize, hold: usize, kept: usize, even: bool) -> Vec<Swing> {
    let Ok(rig) = Rig::new(wearer) else { return Vec::new() };
    let mut out = Vec::new();
    for g in 0..outfit.garments.len() {
        let pieces: Vec<usize> = (0..outfit.sheets.len()).filter(|&i| outfit.sheets[i].garment == g && outfit.sheets[i].drape && outfit.sheets[i].role == Role::Cloth).collect();
        let Some(fab) = outfit.garments[g].cloth() else { continue };
        if pieces.is_empty() {
            continue;
        }
        let (rest, indices, at) = weld_pieces(&outfit.sheets, &pieces);
        let mut weights = vec![[(0u8, 1.0f32); 4]; rest.len()];
        let mut offset = 0usize;
        for &i in &pieces {
            for (k, w) in outfit.sheets[i].weights.iter().enumerate() {
                weights[at[offset + k] as usize] = *w;
            }
            offset += outfit.sheets[i].mesh.positions.len();
        }
        let top = rest.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let held: Vec<bool> = rest.iter().map(|p| p.y > top - 0.004).collect();
        // Where a garment is worn under another, its cloth under the outer hem follows the outer cloth
        // beside it, as a lining does: the two are skinned differently and would drift apart.
        let follow: Vec<Option<Lining>> = {
            let mut f: Vec<Option<Lining>> = vec![None; rest.len()];
            let band = super::checks::overlap_band(outfit, g, &rest);
            let edge = band.iter().map(|&(i, _)| rest[i].y).fold(f32::MAX, f32::min) + 0.012;
            for (i, _) in band.into_iter().filter(|&(i, _)| rest[i].y > edge) {
                let mut best = (f32::MAX, None);
                for (si, s) in outfit.sheets.iter().enumerate().filter(|(_, s)| s.garment > g && !s.drape && !s.arm && s.role == Role::Cloth) {
                    for t in s.mesh.indices.chunks(3) {
                        let c = [t[0] as usize, t[1] as usize, t[2] as usize];
                        let pts = [s.mesh.positions[c[0]], s.mesh.positions[c[1]], s.mesh.positions[c[2]]];
                        if pts.iter().all(|q| q.distance(rest[i]) > 0.08) {
                            continue;
                        }
                        let (near, bary) = closest_on_triangle(rest[i], pts);
                        let d = near.distance_squared(rest[i]);
                        if d < best.0 {
                            let n = (s.mesh.normals[c[0]] * bary[0] + s.mesh.normals[c[1]] * bary[1] + s.mesh.normals[c[2]] * bary[2]).normalize_or_zero();
                            best = (d, Some(Lining { sheet: si, corners: c, bary, off: (rest[i] - near).dot(n) }));
                        }
                    }
                }
                if best.0 < 0.03 * 0.03 {
                    f[i] = best.1;
                }
            }
            f
        };
        let hem = if even && outfit.garments[g].kind == super::spec::Kind::Skirt { hem_rows(&rest, &indices) } else { Vec::new() };
        let mut cloth = Cloth::new(&rest, &rest, &indices, fab);
        for (i, &h) in held.iter().enumerate() {
            if h {
                cloth.pin(i);
            }
        }
        let (mut peak, mut frames, mut hips, mut bones, total) = (0.0f32, Vec::new(), Vec::new(), Vec::new(), ramp + hold);
        let mut travelled = 0.0f32;
        for f in 0..total {
            let t = ((f + 1) as f32 / ramp as f32).min(1.0);
            let moved = Pose { name: pose.name, turns: pose.turns.iter().map(|&(b, a, d)| (b, a, d * t)).collect() };
            let m = rig.matrices(&moved);
            let pleated = outfit.garments[g].kind == super::spec::Kind::Skirt && outfit.garments[g].pleats > 0;
            // The outer garment is a wall: no corner of the cloth under its hem comes out past where it
            // lay against it at rest. The two are skinned differently, so the waist ring, which a hard pin
            // carries with the hips, is placed against the outer cloth too, where it lay at rest.
            let against: Vec<Option<(Vec3, Vec3, f32)>> = follow
                .iter()
                .map(|l| {
                    let l = l.as_ref()?;
                    let o = &outfit.sheets[l.sheet];
                    let (mut p, mut n) = (Vec3::ZERO, Vec3::ZERO);
                    for k in 0..3 {
                        let (q, nq) = skin(&m, &o.weights[l.corners[k]], o.mesh.positions[l.corners[k]], o.mesh.normals[l.corners[k]]);
                        p += q * l.bary[k];
                        n += nq * l.bary[k];
                    }
                    Some((p, n.normalize_or_zero(), l.off))
                })
                .collect();
            // Pressed pleats keep their shape near the waist; down the skirt they open round a
            // stepping leg, as a pleated skirt's hem does: the hold softens toward the hem.
            let (waist, low) = rest.iter().fold((f32::MIN, f32::MAX), |(t, b), p| (t.max(p.y), b.min(p.y)));
            for (i, &h) in held.iter().enumerate() {
                if pleated && !h {
                    let down = ((waist - rest[i].y) / (waist - low).max(1e-4)).clamp(0.0, 1.0);
                    let give = super::garments::PLEAT_MEMORY / (1.0 - down).max(PLEAT_HEM_HOLD);
                    cloth.anchor[i] = Some((skin(&m, &weights[i], rest[i], Vec3::Y).0, give));
                }
                if h {
                    let mut to = skin(&m, &weights[i], rest[i], Vec3::Y).0;
                    if let Some((p, n, off)) = against[i] {
                        to = p + n * off.min(WALL);
                    }
                    cloth.anchor[i] = Some((to, 0.0));
                    cloth.pos[i] = to;
                }
            }
            let body = posed_body(outfit, &m);
            let walls: Vec<(usize, Vec3, Vec3)> = against.iter().enumerate().filter_map(|(i, a)| a.map(|(p, n, _)| (i, p + n * WALL, n))).collect();
            for _ in 0..2 {
                cloth.step(1.0 / 120.0, 6, Vec3::new(0.0, -9.81, 0.0), &body, 0.012);
                for &(i, to, n) in &walls {
                    // The body comes first: the wall never presses cloth into it.
                    let out = (cloth.pos[i] - to).dot(n);
                    if !held[i] && out > 0.0 && body(cloth.pos[i] - n * out) > 0.004 {
                        cloth.pos[i] -= n * out;
                    }
                }
            }
            peak = peak.max(cloth.energy());
            if f % (total / kept.max(1)).max(1) == 0 || f + 1 == total {
                let mut shown = cloth.pos.clone();
                if !hem.is_empty() {
                    even_hem(&hem, &mut shown, &held, &body);
                }
                frames.push(shown);
                hips.push(m[bone("hips")]);
                bones.push(m.clone());
            }
        }
        let rest_end = {
            let m = rig.matrices(pose);
            (0..rest.len()).map(|i| skin(&m, &weights[i], rest[i], Vec3::Y).0).collect::<Vec<_>>()
        };
        for (i, p) in cloth.pos.iter().enumerate() {
            if !held[i] {
                travelled = travelled.max(p.distance(rest[i]).min(2.0));
            }
        }
        let _ = rest_end;
        let (over, worst) = cloth.overstretched(fab.limit);
        out.push(Swing { garment: g, overstretched: over, worst_strain: worst, peak_energy: peak, travelled, finite: cloth.pos.iter().all(|p| p.is_finite()), frames, rest, hips, weights, bones, at, pieces });
    }
    out
}

/// The pressed pleats' hold at the hem, as a share of the hold at the waist.
const PLEAT_HEM_HOLD: f32 = 0.05;
