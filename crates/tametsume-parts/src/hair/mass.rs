//! Whether the hanging hair reads as a mass: how thick it is round the head and behind it, at
//! rest and while it swings, and whether the locks open out into a fan.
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

/// Where a ray passes through the triangles: distance along it, triangle, and the point's
/// barycentric coordinates in it.
fn crossings(origin: Vec3, dir: Vec3, tris: &[[Vec3; 3]]) -> Vec<(f32, usize, f32, f32)> {
    let mut out = Vec::new();
    for (k, t) in tris.iter().enumerate() {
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
            out.push((d, k, u, v));
        }
    }
    out
}

/// Distances along a ray at which it passes through a triangle.
fn hits(origin: Vec3, dir: Vec3, tris: &[[Vec3; 3]], out: &mut Vec<f32>) {
    out.clear();
    out.extend(crossings(origin, dir, tris).into_iter().map(|c| c.0));
}

/// The depth of hair on each ray: from where it first enters the hair to where it last leaves,
/// within `REACH` of the axis, head units; 0 where the ray meets no hair there.
fn depths(part: &Part, head: &Head, to_local: impl Fn(Vec3) -> Vec3) -> Vec<f32> {
    let tris = hanging_tris(part, head, to_local);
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

/// The triangles of the hanging hair in the head's frame.
fn hanging_tris(part: &Part, head: &Head, to_local: impl Fn(Vec3) -> Vec3) -> Vec<[Vec3; 3]> {
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    for piece in part.pieces.iter().filter(|p| hanging(&p.name)) {
        let local: Vec<Vec3> = piece.positions.iter().map(|&p| head.local(to_local(p))).collect();
        for t in piece.indices.chunks_exact(3) {
            tris.push([local[t[0] as usize], local[t[1] as usize], local[t[2] as usize]]);
        }
    }
    tris
}

/// Rays straight behind the head (within 50 degrees of the back), below the ears.
fn back_rays() -> Vec<(Vec3, Vec3)> {
    rays().into_iter().filter(|(_, d)| d.z < -(50.0f32.to_radians().cos())).collect()
}

/// How deep the hair stands behind the head from the chin down, from its inner surface to its
/// outer one (head heights): on the rays within 50 degrees of straight back that meet hair at
/// rest, the mean distance from where each first enters the hair to where it last leaves it.
/// In a swing those same two points of the hair are followed wherever the hair goes, so a mass
/// that sways aside keeps its depth and one whose layers fall onto each other loses it. One
/// layer of locks side by side is about one lock thick (0.07); a mass of layers stands deeper.
/// At rest and in the frame where it is least; `None` where no hair hangs behind the head below
/// the chin (short hair, hair combed up into tails).
pub fn back_depth(part: &Part, rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> Option<(f32, f32)> {
    let frames = (0..run.frames.len()).step_by(6).map(|f| deform(part, rig, &poses[f], &run.frames[f]));
    depth_through(part, &Head::new(wearer), frames)
}

/// `back_depth` over the given posed copies of `part`.
pub fn depth_through(part: &Part, head: &Head, frames: impl Iterator<Item = Part>) -> Option<(f32, f32)> {
    let tris = hanging_tris(part, head, |p| p);
    // The inner and outer surface points of each ray: (triangle, u, v) twice.
    let mut ends = Vec::new();
    for (o, d) in back_rays().into_iter().filter(|(o, _)| o.y <= -0.5) {
        let found = crossings(o, d, &tris);
        if found.len() < 2 {
            continue;
        }
        let near = found.iter().copied().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let far = found.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        ends.push(((near.1, near.2, near.3), (far.1, far.2, far.3)));
    }
    if ends.len() < 6 {
        return None;
    }
    let at = |tris: &[[Vec3; 3]], (k, u, v): (usize, f32, f32)| tris[k][0] * (1.0 - u - v) + tris[k][1] * u + tris[k][2] * v;
    let mean = |tris: &[[Vec3; 3]]| ends.iter().map(|&(a, b)| at(tris, a).distance(at(tris, b))).sum::<f32>() / ends.len() as f32;
    let at_rest = mean(&tris);
    let least = frames.map(|posed| mean(&hanging_tris(&posed, head, |p| p))).fold(at_rest, f32::min);
    Some((at_rest, least))
}

/// How far the hanging locks open out like a folding fan in the frame where it is most: the
/// edges of the back and side locks' triangles below the chin, each against its rest length,
/// and the 95th percentile of that stretch. A lock carried whole by its chain keeps its width
/// (1.0); a lock whose two edges follow chains that drift apart opens into a wide blade.
pub fn opening(part: &Part, rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> Option<f32> {
    let head = Head::new(wearer);
    let mut edges: Vec<(usize, u32, u32, f32)> = Vec::new();
    for (n, piece) in part.pieces.iter().enumerate().filter(|(_, p)| p.name.starts_with("back") || p.name.starts_with("sides")) {
        for t in piece.indices.chunks_exact(3) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (pa, pb) = (piece.positions[a as usize], piece.positions[b as usize]);
                let rest = pa.distance(pb);
                if head.local(pa).y < -0.6 && head.local(pb).y < -0.6 && rest > 1e-3 {
                    edges.push((n, a, b, rest));
                }
            }
        }
    }
    if edges.len() < 40 {
        return None;
    }
    let mut most = 0.0f32;
    for f in (0..run.frames.len()).step_by(3) {
        let posed = deform(part, rig, &poses[f], &run.frames[f]);
        let mut ratios: Vec<f32> = edges.iter().map(|&(n, a, b, rest)| posed.pieces[n].positions[a as usize].distance(posed.pieces[n].positions[b as usize]) / rest).collect();
        ratios.sort_by(f32::total_cmp);
        most = most.max(ratios[ratios.len() * 95 / 100]);
    }
    Some(most)
}

/// The heights (head units, crown 0.5, chin -0.5) at which the outline of the hair is set
/// against the skull's: the temples, the middle of the ear, and the swell of the back of the
/// head.
pub const LEVELS: [(&str, f32); 3] = [("temple", 0.15), ("ear", -0.05), ("occiput", 0.08)];
/// How far above and below a level (head units) a vertex of the hair counts as on it.
const BAND: f32 = 0.03;

/// Pieces whose outline is the hair's own mass: not tails, ties or the stray lock, which stand
/// off the head by design and would hide a mass that hugs it.
fn massed(name: &str) -> bool {
    !["tail", "tie", "ahoge", "bun"].iter().any(|s| name.starts_with(s))
}

/// The skull's extent at height `y`, head units: (least x, most x, least z, most z).
fn skull_at(head: &Head, y: f32) -> [f32; 4] {
    let mut e = [f32::MAX, f32::MIN, f32::MAX, f32::MIN];
    for a in 0..72 {
        let theta = a as f32 / 72.0 * std::f32::consts::TAU;
        let p = head.skin(theta, head.phi_at(theta, y));
        e = [e[0].min(p.x), e[1].max(p.x), e[2].min(p.z), e[3].max(p.z)];
    }
    e
}

/// The skull as the outline and standoff read it: its extent at each of `LEVELS` and the top
/// of the head. It is the body's own, the same in every frame, so it is measured once.
pub struct Skull {
    levels: [[f32; 4]; 3],
    top: f32,
}

impl Skull {
    pub fn of(head: &Head) -> Skull {
        Skull {
            levels: LEVELS.map(|(_, y)| skull_at(head, y)),
            top: (0..36).map(|a| head.skin(a as f32 / 36.0 * std::f32::consts::TAU, 1.5).y).fold(f32::MIN, f32::max),
        }
    }
}

/// The outline of the hair over the skull's at each of `LEVELS`: [width seen from the front or
/// back (x), depth seen from the side (z)] per level, each the extent of hair and skull together
/// over the skull's alone. Hair that hugs the skull is about 1.05; anime hair standing off the
/// head 1.2 and more. `None` for a level the hair does not reach.
pub fn outline(part: &Part, head: &Head, skull: &Skull, to_local: impl Fn(Vec3) -> Vec3) -> [[Option<f32>; 2]; 3] {
    let mut out = [[None; 2]; 3];
    for (l, &(_, y)) in LEVELS.iter().enumerate() {
        let skull = skull.levels[l];
        let mut e = skull;
        let mut found = 0;
        for piece in part.pieces.iter().filter(|p| massed(&p.name)) {
            for &p in &piece.positions {
                let q = head.local(to_local(p));
                if (q.y - y).abs() < BAND && q.length() < 1.2 {
                    e = [e[0].min(q.x), e[1].max(q.x), e[2].min(q.z), e[3].max(q.z)];
                    found += 1;
                }
            }
        }
        if found >= 8 {
            out[l] = [Some((e[1] - e[0]) / (skull[1] - skull[0])), Some((e[3] - e[2]) / (skull[3] - skull[2]))];
        }
    }
    out
}

/// The hair's outline against the skull's, at rest and in the frame of the run where it is
/// least: per level of `LEVELS` the width and depth ratios (`outline`), and how far the hair
/// rises over the crown, stands behind the back of the head and beside it at the ears
/// (`standoff`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Silhouette {
    pub ratio: [[(f32, f32); 2]; 3],
    pub standoff: [(f32, f32); 3],
}

pub fn silhouette(part: &Part, rig: &Rig, wearer: &Wearer, poses: &[Poses], run: &Run) -> Silhouette {
    let head = Head::new(wearer);
    let frames = (0..run.frames.len()).step_by(6).map(|f| (deform(part, rig, &poses[f], &run.frames[f]), poses[f]["head"]));
    silhouette_through(part, &head, frames)
}

/// `silhouette` over the given posed copies of `part` and the head's pose in each.
pub fn silhouette_through(part: &Part, head: &Head, frames: impl Iterator<Item = (Part, super::sim::Pose)>) -> Silhouette {
    let ratio_of = |o: [[Option<f32>; 2]; 3]| o.map(|l| l.map(|r| r.unwrap_or(1.0)));
    let skull = Skull::of(head);
    let (rest_ratio, rest_off) = (ratio_of(outline(part, head, &skull, |p| p)), standoff(part, head, &skull, |p| p));
    let mut out = Silhouette { ratio: rest_ratio.map(|l| l.map(|r| (r, r))), standoff: rest_off.map(|s| (s, s)) };
    for (posed, hp) in frames {
        let ratio = ratio_of(outline(&posed, head, &skull, |p| hp.unapply(p)));
        let off = standoff(&posed, head, &skull, |p| hp.unapply(p));
        for l in 0..3 {
            for k in 0..2 {
                out.ratio[l][k].1 = out.ratio[l][k].1.min(ratio[l][k]);
            }
            out.standoff[l].1 = out.standoff[l].1.min(off[l]);
        }
    }
    out
}

/// How far the hair stands off the skull, head units: above the crown, behind the swell of the
/// back of the head, and beside the skull at the ear (the mean of the two sides). The hair's
/// own outline less the skull's, seen from the front and the side.
pub fn standoff(part: &Part, head: &Head, skull: &Skull, to_local: impl Fn(Vec3) -> Vec3) -> [f32; 3] {
    let top = skull.top;
    let (_, ear) = LEVELS[1];
    let (_, back) = LEVELS[2];
    let (skull_ear, skull_back) = (skull.levels[1], skull.levels[2]);
    let (mut high, mut rear, mut left, mut right) = (top, skull_back[2], skull_ear[1], skull_ear[0]);
    for piece in part.pieces.iter().filter(|p| massed(&p.name)) {
        for &p in &piece.positions {
            let q = head.local(to_local(p));
            if q.length() > 1.2 {
                continue;
            }
            if q.x.abs() < 0.15 && q.z.abs() < 0.3 {
                high = high.max(q.y);
            }
            if (q.y - back).abs() < BAND && q.x.abs() < 0.15 {
                rear = rear.min(q.z);
            }
            if (q.y - ear).abs() < BAND {
                left = left.max(q.x);
                right = right.min(q.x);
            }
        }
    }
    [high - top, skull_back[2] - rear, ((left - skull_ear[1]) + (skull_ear[0] - right)) / 2.0]
}
