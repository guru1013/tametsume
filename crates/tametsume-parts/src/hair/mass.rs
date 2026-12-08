//! Whether the hanging hair reads as a mass: how thick it is, at rest and while it swings, and
//! whether the locks' ends fan out into one flat plane.
//!
//! Both are measured in the head's own frame (`geo::Head::local`: one unit a head height), so a
//! head turn by itself changes nothing; only what the hair does relative to the head counts.

use super::geo::Head;
use super::sim::{Poses, Rig, Run, deform};
use crate::{Part, Wearer};
use glam::{Vec3, vec3};

/// Heights (head units, crown 0.5, chin -0.5) and angles round from the face at which the
/// depth of the hair is sounded. The face side is left out: the fringe is not hanging hair.
const HEIGHTS: [f32; 8] = [-0.2, -0.35, -0.5, -0.65, -0.8, -0.95, -1.1, -1.25];
const ANGLES: usize = 18;
/// How far out from the head's axis hair counts as part of its mass, head heights: the skull is
/// about 0.4 to the back, and hair standing well off it is inside; a lock flung away is not.
const REACH: f32 = 0.9;

/// Pieces of the hair that hangs round the head: the back and sides. Tails swing away from the
/// head by design, and the fringe, ties and the stray lock are not hanging hair.
fn hanging(name: &str) -> bool {
    ["back", "sides", "cap"].iter().any(|s| name.starts_with(s))
}

/// The rays: from the head's vertical axis outward, level, at each height and angle.
fn rays() -> Vec<(Vec3, Vec3)> {
    let mut out = Vec::new();
    for &y in &HEIGHTS {
        for a in 0..ANGLES {
            // From 60 degrees off the face, round the back, to 60 degrees off it on the other side.
            let theta = (60.0 + 240.0 * a as f32 / (ANGLES - 1) as f32).to_radians();
            out.push((vec3(0.0, y, 0.0), vec3(theta.sin(), 0.0, theta.cos())));
        }
    }
    out
}

/// Distances along a ray at which it passes through a triangle.
fn hits(origin: Vec3, dir: Vec3, tris: &[[Vec3; 3]], out: &mut Vec<f32>) {
    out.clear();
    for t in tris {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        let p = dir.cross(e2);
        let det = e1.dot(p);
        if det.abs() < 1e-9 {
            continue;
        }
        let inv = 1.0 / det;
        let s = origin - t[0];
        let u = s.dot(p) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = dir.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let d = e2.dot(q) * inv;
        if d > 0.0 && d < REACH {
            out.push(d);
        }
    }
}

/// The depth of hair on each ray: from where it first enters the hair to where it last leaves,
/// within `REACH` of the axis, head units; 0 where the ray meets no hair there.
fn depths(part: &Part, head: &Head, to_local: impl Fn(Vec3) -> Vec3) -> Vec<f32> {
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for piece in part.pieces.iter().filter(|p| hanging(&p.name)) {
        let local: Vec<Vec3> = piece.positions.iter().map(|&p| head.local(to_local(p))).collect();
        for t in piece.indices.chunks_exact(3) {
            tris.push([local[t[0] as usize], local[t[1] as usize], local[t[2] as usize]]);
        }
    }
    let mut found = Vec::new();
    rays()
        .iter()
        .map(|&(o, d)| {
            hits(o, d, &tris, &mut found);
            if found.len() < 2 {
                return 0.0;
            }
            let (near, far) = found.iter().fold((f32::MAX, 0.0f32), |(n, f), &x| (n.min(x), f.max(x)));
            far - near
        })
        .collect()
}

/// The hair's thickness as a mass: the mean depth (head units) of hair on the rays that meet
/// hair at rest, at rest and in the frame of the run where it is least. `None` with no hair to
/// sound (a shaved head, a fringe alone).
pub fn volume(part: &Part, rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> Option<(f32, f32)> {
    let head = Head::new(wearer);
    let rest = depths(part, &head, |p| p);
    let used: Vec<usize> = (0..rest.len()).filter(|&i| rest[i] > 0.0).collect();
    if used.len() < 8 {
        return None;
    }
    let mean = |d: &[f32]| used.iter().map(|&i| d[i]).sum::<f32>() / used.len() as f32;
    let at_rest = mean(&rest);
    let mut least = at_rest;
    for f in (0..run.frames.len()).step_by(6) {
        let posed = deform(part, rig, &poses[f], &run.frames[f]);
        let hp = poses[f]["head"];
        least = least.min(mean(&depths(&posed, &head, |p| hp.unapply(p))));
    }
    Some((at_rest, least))
}

/// How flat the ends of the hanging locks (back and sides) lie, seen from above in the head's
/// frame: the narrow spread of their tips against the wide one, in the frame where it is least.
/// At rest the tips stand round the back in a U; a fan lines them up in one plane. `None` with
/// fewer than five hanging locks.
pub fn fan(rig: &Rig, poses: &[Poses], run: &Run, head: &Head) -> Option<f32> {
    let members: Vec<usize> = (0..rig.chains.len())
        .filter(|&k| matches!(rig.chains[k].group.as_str(), "back" | "sides") && rig.chains[k].joints.windows(2).map(|w| w[0].distance(w[1])).sum::<f32>() > 0.12)
        .collect();
    if members.len() < 5 {
        return None;
    }
    let mut least = f32::MAX;
    for (f, frame) in run.frames.iter().enumerate() {
        let hp = poses[f]["head"];
        let tips: Vec<(f32, f32)> = members
            .iter()
            .map(|&k| {
                let p = head.local(hp.unapply(*frame[k].last().unwrap()));
                (p.x, p.z)
            })
            .collect();
        least = least.min(flatness(&tips));
    }
    Some(least)
}

/// The narrow spread of points in the plane against the wide one: the square root of the
/// smaller eigenvalue of their covariance over the larger. 0 on a line, 1 on a ring.
pub fn flatness(points: &[(f32, f32)]) -> f32 {
    let n = points.len() as f32;
    let (mx, mz) = points.iter().fold((0.0, 0.0), |(x, z), p| (x + p.0 / n, z + p.1 / n));
    let (mut xx, mut zz, mut xz) = (0.0f32, 0.0f32, 0.0f32);
    for &(x, z) in points {
        let (dx, dz) = (x - mx, z - mz);
        xx += dx * dx;
        zz += dz * dz;
        xz += dx * dz;
    }
    let tr = xx + zz;
    let disc = ((xx - zz).powi(2) + 4.0 * xz * xz).sqrt();
    let (big, small) = ((tr + disc) / 2.0, ((tr - disc) / 2.0).max(0.0));
    if big <= 1e-12 { 1.0 } else { (small / big).sqrt() }
}
