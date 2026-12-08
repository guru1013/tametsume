//! Hair as anime draws it: a close cap over the scalp, and over it a few layered clump
//! volumes. A volume is a closed shell lofted from curves that ride over the skull and then
//! fall; its lower edge is cut into pointed tips, so there are no gaps between locks to show
//! slivers of skin.

use crate::bust::shoulder_section;
use crate::curve::{catmull, lerp, smooth, spline};
use crate::head::Head;
use crate::mesh::Mesh;
use crate::registry::{Character, Strand};
use glam::{Vec3, vec2, vec3};
use std::f32::consts::{PI, TAU};

/// Hair texture rows run between these heights.
pub const TOP: f32 = 1.3;
pub const BOTTOM: f32 = -1.5;

/// Outline width over the hair by height: fine on the crown, where many locks meet. The
/// exported mask texture and the preview use this same function.
pub fn outline_at(y: f32) -> f32 {
    lerp(1.0, 0.3, smooth(0.72, 0.95, y))
}

pub struct Group {
    pub name: &'static str,
    pub mesh: Mesh,
}

/// A point of a lock's centre line.
struct Node {
    at: Vec3,
    out: Vec3,
    width: f32,
    thickness: f32,
}

struct Lock {
    /// Angle around the head at the root and at the tip; 0 is the front.
    root: f32,
    tip: f32,
    /// How quickly it turns from `root` to `tip`: below 1 turns early.
    turn: f32,
    root_ring: f32,
    end_y: f32,
    curl: f32,
    /// Distance off the skull.
    lift: f32,
    /// Below this ring the lock stops following the skull and falls.
    hang: f32,
    /// How far the end comes forward as it falls, as hair does behind an ear.
    forward: f32,
}

fn centre() -> Vec3 {
    vec3(0.0, 0.55, -0.05)
}

/// A cheap deterministic variation in -1..1, so locks are not stamped copies.
fn vary(index: usize, salt: f32) -> f32 {
    ((index as f32 * 12.9898 + salt * 78.233).sin() * 43758.547).fract()
}

/// Keep a point outside the shoulders, so long hair rests on them.
fn over_shoulders(p: Vec3) -> Vec3 {
    if p.y > -0.28 {
        return p;
    }
    let (a, b, z) = shoulder_section(p.y);
    let (x, d) = (p.x / (a + 0.035), (p.z - z) / (b + 0.035));
    let r = (x.powf(2.0) + d * d).sqrt();
    if r >= 1.0 {
        return p;
    }
    vec3(p.x / r.max(0.2), p.y, z + (p.z - z) / r.max(0.2))
}

fn path(head: &Head, lock: &Lock, rows: Option<usize>) -> Vec<(Vec3, Vec3)> {
    let end_ring = head.ring_of(lock.end_y.max(0.0));
    let follow_to = end_ring.max(lock.hang);
    let angle = |s: f32| lerp(lock.root, lock.tip, s.clamp(0.0, 1.0).powf(lock.turn));
    let mut dense: Vec<(Vec3, Vec3)> = Vec::new();
    // Over the skull.
    let total = (head.y(lock.root_ring) - lock.end_y).max(0.05);
    const STEPS: usize = 40;
    for i in 0..=STEPS {
        let k = i as f32 / STEPS as f32;
        // Rings are spaced by dome angle, so the crown is not skipped over.
        let from = ((lock.root_ring - 0.5) / 0.5).clamp(-1.0, 1.0).asin();
        let to = ((follow_to - 0.5) / 0.5).clamp(-1.0, 1.0).asin();
        let ring = 0.5 + 0.5 * lerp(from, to, k).sin();
        let progress = ((head.y(lock.root_ring) - head.y(ring)) / total).clamp(0.0, 1.0);
        let theta = angle((progress + k * 0.35) / 1.35);
        let out = head.outward(theta, ring);
        // Always above the cap, so the two do not cut through each other on the crown.
        let lift = lerp(lock.lift * 0.92, lock.lift, smooth(0.0, 0.25, k));
        dense.push((head.base(theta, ring) + out * lift, out));
    }
    // Then straight down.
    if lock.end_y < head.y(follow_to) - 1e-3 {
        let (from, out) = *dense.last().expect("path");
        let radial = vec3(out.x, 0.0, out.z).normalize_or(Vec3::Z);
        let drop = from.y - lock.end_y;
        for i in 1..=STEPS {
            let k = i as f32 / STEPS as f32;
            let mut p = from - Vec3::Y * (drop * k);
            // Hair narrows toward the nape, then spreads again below.
            // Curled-in hair swells before it turns under.
            p += radial * (0.11 * lock.curl.max(0.0) * (k * PI * 0.9).sin() * smooth(0.0, 0.45, drop));
            // Cut hair stands away from the face as it falls.
            p += radial * (0.115 * smooth(0.1, 0.55, drop) * k * (1.5 - 0.6 * k) * (1.0 - radial.z.max(0.0) * 0.4));
            let long = smooth(0.45, 1.2, drop);
            let side_ways = Vec3::Y.cross(radial);
            p += radial * (0.09 * long * k * k);
            // And falls back off the face.
            p.z -= 0.07 * long * (k * 2.0).min(1.0) * smooth(-0.1, 0.2, radial.z);
            p += side_ways * (0.028 * long * (k * 5.5 + lock.root * 3.0).sin());
            p.z += lock.forward * smooth(0.0, 0.8, k);
            dense.push((p, radial));
        }
    }
    // Resample evenly by length and bend the end.
    let mut length = vec![0.0f32];
    for w in dense.windows(2) {
        length.push(length.last().unwrap() + (w[1].0 - w[0].0).length());
    }
    let whole = length.last().copied().unwrap().max(1e-4);
    let count = rows.unwrap_or((7.0 + whole * 10.0).round().min(24.0) as usize);
    let mut points: Vec<(Vec3, Vec3)> = (0..=count)
        .map(|i| {
            let s = i as f32 / count as f32;
            let want = s * whole;
            let j = length.partition_point(|l| *l <= want).clamp(1, dense.len() - 1);
            let t = ((want - length[j - 1]) / (length[j] - length[j - 1]).max(1e-6)).clamp(0.0, 1.0);
            let mut at = dense[j - 1].0.lerp(dense[j].0, t);
            let out = dense[j - 1].1.lerp(dense[j].1, t).normalize_or(Vec3::Z);
            let bend = ((s - 0.5) / 0.5).max(0.0).powi(2);
            let radial = vec3(out.x, 0.0, out.z).normalize_or(Vec3::Z);
            at -= radial * (lock.curl * (0.07 + 0.10 * smooth(0.5, 1.0, total)) * bend);
            // And hook at the very end.
            let hook = ((s - 0.8) / 0.2).max(0.0).powi(2);
            at -= radial * (lock.curl * 0.065 * hook);
            at.y += lock.curl.abs() * 0.045 * hook;
            if lock.curl < 0.0 {
                at.y += -lock.curl * 0.04 * bend;
            }
            // Never into the head.
            if at.y > 0.02 && at.y < 0.9 {
                let theta = at.x.atan2(at.z - centre().z);
                let skin = head.base(theta, head.ring_of(at.y));
                let flat = |p: Vec3| vec2(p.x, p.z - centre().z);
                let least = flat(skin).length() + 0.012;
                if flat(at).length() < least {
                    let push = flat(at).normalize_or(glam::Vec2::Y) * least;
                    at = vec3(push.x, at.y, push.y + centre().z);
                }
            }
            (over_shoulders(at), out)
        })
        .collect();
    // Keeping clear of the head can leave kinks; relax them.
    for _ in 0..3 {
        let before: Vec<Vec3> = points.iter().map(|p| p.0).collect();
        for i in 1..count {
            points[i].0 = before[i] * 0.5 + (before[i - 1] + before[i + 1]) * 0.25;
        }
    }
    points
}

/// Skin a centre line with a lens-shaped section.
fn sweep(mesh: &mut Mesh, nodes: &[Node], around: f32) {
    // (across, outward) of the section, running from one edge to the other and back inside.
    const SECTION: [(f32, f32); 8] =
        [(0.5, 0.0), (0.34, 0.62), (0.08, 1.0), (-0.2, 0.86), (-0.5, 0.0), (-0.2, -0.3), (0.2, -0.3), (0.5, 0.0)];
    let mut own = Mesh::default();
    for (i, node) in nodes.iter().enumerate() {
        let before = nodes[i.saturating_sub(1)].at;
        let after = nodes[(i + 1).min(nodes.len() - 1)].at;
        let along = (after - before).normalize_or(-Vec3::Y);
        let out = (node.out - along * node.out.dot(along)).normalize_or(Vec3::Z);
        let across = out.cross(along).normalize_or(Vec3::X);
        for (a, o) in SECTION {
            let p = node.at + across * (a * node.width) + out * (o * node.thickness);
            let mut theta = p.x.atan2(p.z - centre().z);
            // Stay on the same turn as the lock, so the texture does not smear round the back.
            theta += TAU * ((around - theta) / TAU).round();
            let v = ((TOP - p.y) / (TOP - BOTTOM)).clamp(0.0, 1.0);
            own.push(p, vec2(theta / TAU + 0.5, v), outline_at(p.y));
        }
    }
    own.grid(0, nodes.len(), SECTION.len());
    // Close a blunt end.
    let last = (nodes.len() - 1) * SECTION.len();
    if nodes[nodes.len() - 1].width > 0.004 {
        for k in 1..SECTION.len() - 2 {
            own.tri(last as u32, (last + k) as u32, (last + k + 1) as u32);
        }
    }
    own.smooth_normals();
    // Shade the whole head of hair as one rounded mass, with the locks only suggested.
    for (i, (n, p)) in own.normals.iter_mut().zip(&own.positions).enumerate() {
        // The side toward the head is in the hair's own shadow.
        if SECTION[i % SECTION.len()].1 < 0.0 {
            *n = vec3(n.x * 0.3, -0.95, n.z * 0.3).normalize();
            continue;
        }
        let mut mass = *p - centre();
        mass.y *= if p.y > 0.55 { 0.8 } else { 0.15 };
        let mass = mass.normalize_or(Vec3::Z);
        let amount = 0.7 * smooth(-0.4, 0.3, n.dot(mass));
        *n = n.lerp(mass, amount).normalize_or(mass);
    }
    mesh.append(&own);
}

struct Style {
    preset: &'static str,
    count: usize,
    length: f32,
    width: f32,
    thickness: f32,
    taper: f32,
    curl: f32,
    part: f32,
}

fn style(c: &Character, group: &str, face_w: f32) -> Style {
    let n = |name: &str| c.num(&format!("hair.{group}.{name}"));
    Style {
        preset: if group == "front" { c.choice("hair.front.preset") } else { "" },
        count: n("count") as usize,
        length: n("length"),
        width: n("width") * face_w,
        thickness: n("thickness"),
        taper: n("taper"),
        curl: n("curl"),
        part: if group == "front" { n("part") } else { 0.0 },
    }
}

/// One column of a volume: the curve it follows, and where it sits across the volume.
struct Volume<F: Fn(f32) -> Lock> {
    /// The curve at `u`, 0 to 1 across, running so that the angle round the head increases.
    column: F,
    /// Number of clumps, each ending in a tip.
    clumps: f32,
    /// How deep the notches between tips are, in head heights.
    notch: f32,
    /// How far the clumps swell out of the volume.
    relief: f32,
    /// Depth of the shell at its thickest.
    depth: f32,
}

/// Where `u` falls inside its clump: 0 at the notches, 1 at the tip.
fn tip_of(t: f32, clumps: f32) -> (f32, f32) {
    let x = t * clumps;
    let i = x.floor().min(clumps - 1.0);
    let f = x - i;
    // The tip sits off centre, differently in each clump.
    let at = 0.5 + 0.28 * vary(i as usize, 11.0);
    let spike = if f < at { f / at } else { (1.0 - f) / (1.0 - at) };
    (spike.clamp(0.0, 1.0), (f * PI).sin().max(0.0))
}

/// A closed shell: an outer face with clump relief, an inner face in shadow, meeting at every
/// edge so that nothing can be seen through it.
fn volume<F: Fn(f32) -> Lock>(mesh: &mut Mesh, head: &Head, v: &Volume<F>) {
    const ROWS: usize = 14;
    // Five columns a clump are enough for a tip, its flanks and the notch.
    let columns = ((v.clumps * 5.0) as usize).clamp(6, 70) + 1;
    let (mut outer, mut inner) = (Mesh::default(), Mesh::default());
    let mut grid: Vec<Vec<(Vec3, Vec3, f32)>> = Vec::new();
    for c in 0..columns {
        let u = c as f32 / (columns - 1) as f32;
        let (spike, swell) = tip_of(u, v.clumps);
        let mut spec = (v.column)(u);
        let which = (u * v.clumps).floor() as usize;
        spec.end_y += v.notch * (1.0 - spike.powf(1.8)) - 0.45 * v.notch * vary(which, 12.0).abs();
        spec.curl *= 1.0 + 0.7 * vary(which, 13.0);
        let points = path(head, &spec, Some(ROWS));
        let edge = smooth(0.0, 0.07, u) * smooth(1.0, 0.93, u);
        grid.push(
            points
                .iter()
                .enumerate()
                .map(|(r, (at, out))| {
                    let s = r as f32 / ROWS as f32;
                    let ridge = v.relief * (swell.sqrt() - 0.55) * smooth(0.12, 0.45, s) * (1.0 - 0.5 * smooth(0.8, 1.0, s));
                    // Thin at the root, the tips and both sides.
                    let depth = v.depth * edge * smooth(0.0, 0.2, s) * smooth(1.0, 0.62, s) * (0.5 + 0.5 * spike);
                    (*at + *out * ridge * edge, *out, depth)
                })
                .collect(),
        );
    }
    // Rows go up and columns go right, seen from outside.
    for r in (0..=ROWS).rev() {
        for column in &grid {
            let (at, out, depth) = column[r];
            let theta = at.x.atan2(at.z - centre().z);
            let uv = |p: Vec3| vec2(theta / TAU + 0.5, ((TOP - p.y) / (TOP - BOTTOM)).clamp(0.0, 1.0));
            let s = r as f32 / ROWS as f32;
            let c = (outer.positions.len() % columns) as f32 / (columns - 1) as f32;
            let side = smooth(0.0, 0.12, c.min(1.0 - c)).max(smooth(0.45, 0.8, s));
            outer.push(at, uv(at), outline_at(at.y) * (0.3 + 0.7 * side));
            let under = at - out * depth;
            inner.push(under, uv(under), outline_at(at.y) * smooth(0.0, 0.01, depth) * 0.5);
        }
    }
    outer.grid(0, ROWS + 1, columns);
    // The inside is hardly seen: every other row will do.
    for r in (0..ROWS).step_by(2) {
        let next = (r + 2).min(ROWS);
        for c in 0..columns - 1 {
            let at = |r: usize, c: usize| (r * columns + c) as u32;
            inner.quad(at(r, c), at(next, c), at(next, c + 1), at(r, c + 1));
        }
    }
    // A column that wraps round the back must not smear the texture across the whole turn.
    unwrap(&mut outer, columns);
    unwrap(&mut inner, columns);
    outer.smooth_normals();
    shade_as_mass(&mut outer, 0.6);
    inner.smooth_normals();
    for n in &mut inner.normals {
        *n = vec3(n.x * 0.3, -0.95, n.z * 0.3).normalize_or(-Vec3::Y);
    }
    mesh.append(&outer);
    mesh.append(&inner);
}

/// Keep neighbouring texture coordinates on the same turn.
fn unwrap(mesh: &mut Mesh, columns: usize) {
    for i in 0..mesh.uvs.len() {
        let before = if i % columns > 0 { i - 1 } else if i >= columns { i - columns } else { continue };
        let reference = mesh.uvs[before].x;
        mesh.uvs[i].x += (reference - mesh.uvs[i].x).round();
    }
}

/// Shade the whole head of hair as one rounded mass, with the clumps only suggested.
fn shade_as_mass(mesh: &mut Mesh, most: f32) {
    for (n, p) in mesh.normals.iter_mut().zip(&mesh.positions) {
        let mut mass = *p - centre();
        mass.y *= if p.y > 0.55 { 0.8 } else { 0.15 };
        let mass = mass.normalize_or(Vec3::Z);
        let amount = most * smooth(-0.4, 0.3, n.dot(mass));
        *n = n.lerp(mass, amount).normalize_or(mass);
    }
}

fn front(head: &Head, s: &Style, lift: f32) -> Mesh {
    let mut mesh = Mesh::default();
    if s.count == 0 {
        return mesh;
    }
    let crown = 1.0 - s.length;
    let notch = 0.012 + 0.065 * s.taper;
    let depth = 0.014 + 0.08 * s.thickness;
    let base = |root: f32, tip: f32, turn: f32, end_y: f32, lift: f32| Lock {
        root,
        tip,
        turn,
        root_ring: 0.975,
        end_y,
        curl: s.curl,
        lift,
        hang: 0.18,
        forward: 0.0,
    };
    match s.preset {
        // Two curtains falling away from a parting, the forehead open between them.
        "parted" => {
            let part = s.part * 0.55;
            for away in [-1.0f32, 1.0] {
                let side = 1.30 + 0.05 * away * s.part;
                let column = |u: f32| {
                    // `u` runs with the angle, so on the character's right it starts at the temple.
                    let from_part = if away > 0.0 { u } else { 1.0 - u };
                    let tip = lerp(part + away * 0.04, away * side, from_part.powf(0.85));
                    // High over the eyes, long only at the outer edge, so a profile keeps its eye.
                    let high = lerp(head.y(0.76), crown + 0.12, smooth(0.0, 0.7, from_part));
                    let end = lerp(high, crown - 0.06, smooth(0.7, 0.95, from_part));
                    base(part + away * 0.02, tip, 0.62, end, lift + 0.012 + 0.012 * (1.0 - from_part))
                };
                let clumps = (s.count as f32 / 2.0).ceil().clamp(1.0, 4.0);
                volume(&mut mesh, head, &Volume { column, clumps, notch, relief: 0.026, depth });
            }
        }
        // One sheet from beside the crown across the forehead.
        "swept" => {
            let toward = if s.part >= 0.0 { 1.0 } else { -1.0 };
            let column = |u: f32| {
                let along = if toward > 0.0 { u } else { 1.0 - u };
                let tip = toward * lerp(-0.75, 1.25, along);
                let root = -toward * (0.75 + 0.2 * s.part.abs()) + tip * 0.1;
                let end = lerp(head.y(0.64), crown - 0.08, smooth(0.0, 1.0, along));
                base(root, tip, 1.0, end, lift + 0.016 * (1.0 - along) + 0.008)
            };
            let clumps = (s.count as f32 * 0.7).round().max(2.0);
            volume(&mut mesh, head, &Volume { column, clumps, notch, relief: 0.024, depth });
            // A short layer under the sweep, so no skin shows through its roots.
            let under = |u: f32| {
                let theta = lerp(-1.0, 1.0, u);
                base(theta * 0.5, theta, 0.9, head.y(0.66), lift - 0.004)
            };
            volume(&mut mesh, head, &Volume { column: under, clumps: 5.0, notch: 0.05, relief: 0.012, depth: 0.012 });
        }
        // A straight fringe: separate clumps over a shared root, so narrow ones leave gaps.
        _ => {
            let spread = 54f32.to_radians();
            let coverage = s.width * s.count as f32;
            if coverage > 1.2 {
                let column = |u: f32| {
                    let theta = lerp(-spread - 0.1, spread + 0.1, u);
                    base(theta * 0.45, theta, 0.9, crown + 0.03, lift)
                };
                volume(&mut mesh, head, &Volume { column, clumps: s.count as f32, notch, relief: 0.018, depth });
            }
            for i in 0..s.count {
                let u = if s.count == 1 { 0.0 } else { i as f32 / (s.count - 1) as f32 * 2.0 - 1.0 };
                let theta = u * spread + vary(i, 1.0) * 0.035;
                let end = crown + vary(i, 2.0) * 0.025 - 0.06 * u.powi(4);
                // Half the angle a clump of this width covers on the forehead.
                let half = s.width / 0.8;
                let column = |t: f32| {
                    let across = theta + (t - 0.5) * half;
                    let narrow = theta * 0.94 + (t - 0.5) * half * (1.0 - 0.85 * s.taper);
                    let ring = lift + 0.006 + 0.007 * (i % 2) as f32;
                    base(across * 0.45, narrow, 3.0, end + 0.07 * s.taper * (2.0 * t - 1.0).abs(), ring)
                };
                volume(&mut mesh, head, &Volume { column, clumps: 1.0, notch: 0.0, relief: 0.014, depth });
            }
        }
    }
    mesh
}

/// Clumps in front of each ear.
fn sides(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for (index, side) in [1.0f32, -1.0].into_iter().enumerate() {
        for i in 0..s.count {
            let u = if s.count == 1 { 0.5 } else { i as f32 / (s.count - 1) as f32 };
            let theta = side * lerp(lerp(70.0, 75.0, tuck), lerp(88.0, 83.0, tuck), u).to_radians();
            let seed = i * 2 + index;
            let end = 1.0 - s.length * (1.0 - 0.14 * u + 0.04 * vary(seed, 4.0));
            let half = s.width / 0.7;
            let column = |t: f32| {
                let across = theta + (t - 0.5) * half;
                Lock {
                    root: across * 0.75,
                    tip: theta + side * 0.03 + (t - 0.5) * half * (1.0 - 0.9 * s.taper),
                    turn: 1.0,
                    root_ring: 0.975,
                    end_y: end + 0.12 * s.taper * (2.0 * t - 1.0).abs(),
                    curl: s.curl,
                    lift: lift + 0.016 - 0.006 * u,
                    hang: 0.44,
                    forward: 0.0,
                }
            };
            volume(&mut mesh, head, &Volume { column, clumps: 1.0, notch: 0.0, relief: 0.012, depth: 0.012 + 0.07 * s.thickness });
        }
    }
    mesh
}

/// Hair swept back over the temple to the top of a bare ear, with a sideburn in front of it.
fn temples(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    let mut mesh = Mesh::default();
    if tuck < 0.5 {
        return mesh;
    }
    for side in [1.0f32, -1.0] {
        let column = |u: f32| {
            let along = if side > 0.0 { u } else { 1.0 - u };
            let theta = side * lerp(66.0, 120.0, along).to_radians();
            // Low in front of the ear, high over it, low again behind.
            let end = spline(&[(0.0, 0.46), (0.22, 0.36), (0.4, 0.50), (0.75, 0.48), (1.0, 0.30)], along);
            Lock {
                root: theta * 0.55,
                tip: theta,
                turn: 0.7,
                root_ring: 0.975,
                end_y: end,
                curl: 0.1,
                lift: lift + 0.006,
                hang: 0.36,
                forward: 0.0,
            }
        };
        volume(&mut mesh, head, &Volume { column, clumps: 4.0, notch: 0.05 * s.taper, relief: 0.02, depth: 0.03 });
    }
    mesh
}

/// Everything behind the face: one volume round the head from ear to ear, and a shorter
/// layer over its crown.
fn back(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    let mut mesh = Mesh::default();
    if s.count == 0 {
        return mesh;
    }
    let end = 1.0 - s.length;
    let notch = 0.02 + 0.11 * s.taper * smooth(0.3, 1.0, s.length);
    for (layer, share, raise) in [(0, 1.0f32, 0.0f32), (1, 0.88, 0.014)] {
        let column = |u: f32| {
            // The front edge runs back from the temple, and further back round a bare ear.
            let edge = lerp(76.0, 104.0, tuck) + 12.0 * layer as f32;
            let theta = lerp(edge, 360.0 - edge, u).to_radians();
            let root = lerp(theta, PI, 0.25) + (lerp(58.0, 66.0, tuck).to_radians() - edge.to_radians()) * (1.0 - 2.0 * u);
            let length = s.length * share;
            Lock {
                root,
                tip: theta,
                turn: 0.5,
                root_ring: 0.99,
                end_y: (1.0 - length).max(end) + 0.03 * vary((u * 9.0) as usize, 5.0) * layer as f32,
                curl: s.curl * if layer == 0 { 1.0 } else { 0.4 },
                lift: lift + raise,
                hang: 0.46,
                forward: 0.09 * tuck * (1.0 - smooth(0.0, 0.22, u.min(1.0 - u))),
            }
        };
        let clumps = (s.count as f32 * if layer == 0 { 1.0 } else { 0.75 }).round().max(3.0);
        let relief = 0.03 * (s.width / 0.42).clamp(0.6, 1.5);
        volume(&mut mesh, head, &Volume { column, clumps, notch, relief, depth: 0.015 + 0.2 * s.thickness });
    }
    mesh
}

/// The ring at which hair starts, by angle from the front.
pub fn hairline(theta: f32) -> f32 {
    spline(
        &[(0.0, 0.80), (0.5, 0.75), (0.9, 0.57), (1.15, 0.45), (1.38, 0.38), (1.6, 0.48), (1.95, 0.34), (2.4, 0.23), (PI, 0.21)],
        theta.abs(),
    )
}

/// A shell over the scalp, so no skin shows between locks.
fn cap(head: &Head, lift: f32) -> Mesh {
    const ROWS: usize = 22;
    const COLUMNS: usize = 73;
    let mut mesh = Mesh::default();
    for r in 0..ROWS {
        let k = r as f32 / (ROWS - 1) as f32;
        for c in 0..COLUMNS {
            let theta = -PI + TAU * c as f32 / (COLUMNS - 1) as f32;
            // A ragged edge, so the hairline does not read as a cut-out.
            let jag = [0.016, 0.0, -0.016, 0.0][c % 4] * smooth(0.6, 1.0, theta.abs());
            let from = ((hairline(theta) + jag - 0.5) / 0.5).clamp(-1.0, 1.0).asin();
            let ring = 0.5 + 0.5 * lerp(from, PI / 2.0, k).sin();
            let off = lerp(0.006, lift * 0.86, smooth(0.0, 0.25, k));
            let p = head.base(theta, ring) + head.outward(theta, ring) * off;
            let v = ((TOP - p.y) / (TOP - BOTTOM)).clamp(0.0, 1.0);
            mesh.push(p, vec2(theta / TAU + 0.5, v), outline_at(p.y));
        }
    }
    mesh.grid(0, ROWS, COLUMNS);
    mesh.smooth_normals();
    mesh
}

fn custom(strand: &Strand) -> Mesh {
    let p: Vec<[f32; 5]> = strand.points.clone();
    let at = |i: i32| p[i.clamp(0, p.len() as i32 - 1) as usize];
    let mut nodes = Vec::new();
    const STEPS: usize = 8;
    for i in 0..p.len() - 1 {
        for s in 0..=STEPS {
            if s == STEPS && i + 2 < p.len() {
                continue;
            }
            let t = s as f32 / STEPS as f32;
            let value = |k: usize| {
                let i = i as i32;
                catmull(at(i - 1)[k], at(i)[k], at(i + 1)[k], at(i + 2)[k], t)
            };
            let position = vec3(value(0), value(1), value(2));
            let out = (position - centre()).normalize_or(Vec3::Z);
            nodes.push(Node { at: position, out, width: value(3).max(0.0), thickness: value(4).max(0.0) });
        }
    }
    let mut mesh = Mesh::default();
    let around = nodes[0].at.x.atan2(nodes[0].at.z - centre().z);
    sweep(&mut mesh, &nodes, around);
    mesh
}

/// How much fuller (+) or flatter (-) each section of the hair is, from the `[sliders]`.
#[derive(Clone, Copy, Default)]
pub struct Sections {
    pub front: f32,
    pub side: f32,
    pub back: f32,
    pub crown: f32,
}

impl Sections {
    pub fn of(c: &Character) -> Sections {
        let n = |name| c.channel(name);
        Sections { front: n("hair.front"), side: n("hair.side"), back: n("hair.back"), crown: n("hair.crown") }
    }

    /// Move a hair vertex of `group` (empty for hair whose groups are unknown). `skin` is the
    /// head's horizontal radius under it and `lift` how far the cap stands off the scalp.
    /// Distances off the head are stretched rather than added to, so layers keep their order
    /// and flatter hair never goes into the head.
    pub fn apply(&self, p: Vec3, group: &str, skin: f32, lift: f32) -> Vec3 {
        let flat = vec2(p.x, p.z - centre().z);
        let radius = flat.length();
        if radius < 1e-4 {
            return p + Vec3::Y * self.crown_rise(p.y, lift);
        }
        let (across, ahead) = (flat.x.abs() / radius, flat.y / radius);
        let fringe = group == "front" || (group.is_empty() && ahead > 0.6 && p.y > 0.35);
        let mut out = p;
        if fringe {
            // Off the forehead, leaving the roots on the crown.
            let weight = smooth(1.05, 0.82, p.y);
            let reach = if self.front > 0.0 { 0.052 } else { 0.6 * lift };
            out += (p - centre()).normalize_or(Vec3::Z) * (self.front * reach * weight);
        } else if group != "strand" {
            let beside = match group {
                "side" => 1.0,
                _ => smooth(0.45, 0.95, across),
            };
            let behind = smooth(0.1, 0.75, -ahead);
            let gain = |v: f32| v * if v > 0.0 { 0.75 } else { 0.7 };
            let weight = smooth(0.98, 0.72, p.y);
            let off = (radius - skin).max(0.0);
            let more = off * (gain(self.side) * beside + gain(self.back) * behind).max(-0.85) * weight;
            let push = flat / radius * more;
            out += vec3(push.x, 0.0, push.y);
        }
        out.y += self.crown_rise(p.y, lift);
        out
    }

    fn crown_rise(&self, y: f32, lift: f32) -> f32 {
        let reach = if self.crown > 0.0 { 0.10 } else { 0.62 * lift };
        self.crown * reach * smooth(0.66, 1.02, y)
    }
}

pub fn build(c: &Character, head: &Head) -> Vec<Group> {
    let face_w = head.layout().face_w;
    let volume = c.num("hair.volume");
    let lift = 0.072 + 0.040 * volume;
    let mut groups = vec![Group { name: "cap", mesh: cap(head, lift) }];
    let tuck = c.num("hair.side.tuck");
    groups.push(Group { name: "back", mesh: back(head, &style(c, "back", face_w), lift, tuck) });
    let beside = style(c, "side", face_w);
    let mut side = sides(head, &beside, lift, tuck);
    if beside.count > 0 {
        side.append(&temples(head, &beside, lift, tuck));
    }
    groups.push(Group { name: "side", mesh: side });
    groups.push(Group { name: "front", mesh: front(head, &style(c, "front", face_w), lift + 0.004) });
    let mut extra = Mesh::default();
    for strand in &c.strands {
        extra.append(&custom(strand));
    }
    groups.push(Group { name: "strand", mesh: extra });
    let sections = Sections::of(c);
    for group in &mut groups {
        for p in &mut group.mesh.positions {
            // The head's radius under the vertex; below the chin and over the dome, that of
            // the nearest level where the head is wide.
            let theta = p.x.atan2(p.z - centre().z);
            let skin = head.base(theta, head.ring_of(p.y.clamp(0.08, 0.62)));
            let skin = vec2(skin.x, skin.z - centre().z).length();
            *p = sections.apply(*p, group.name, skin, lift);
        }
    }
    groups.retain(|g| !g.mesh.indices.is_empty());
    groups
}
