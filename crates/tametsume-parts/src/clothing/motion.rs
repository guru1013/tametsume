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
pub fn simulate(outfit: &Outfit, wearer: &Wearer, pose: &Pose, ramp: usize, hold: usize, kept: usize) -> Vec<Swing> {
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
            for (i, &h) in held.iter().enumerate() {
                if pleated && !h {
                    cloth.anchor[i] = Some((skin(&m, &weights[i], rest[i], Vec3::Y).0, super::garments::PLEAT_MEMORY));
                }
                if h {
                    let to = skin(&m, &weights[i], rest[i], Vec3::Y).0;
                    cloth.anchor[i] = Some((to, 0.0));
                    cloth.pos[i] = to;
                }
            }
            let body = posed_body(outfit, &m);
            for _ in 0..2 {
                cloth.step(1.0 / 120.0, 6, Vec3::new(0.0, -9.81, 0.0), &body, 0.012);
            }
            peak = peak.max(cloth.energy());
            if f % (total / kept.max(1)).max(1) == 0 || f + 1 == total {
                frames.push(cloth.pos.clone());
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
