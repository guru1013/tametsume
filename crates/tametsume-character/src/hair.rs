//! Hair as anime draws it: a close cap over the scalp and swept locks, each a flat pointed
//! ribbon along a curve that rides over the skull and then falls.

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
    width: f32,
    thickness: f32,
    taper: f32,
    curl: f32,
    /// Distance off the skull.
    lift: f32,
    /// Below this ring the lock stops following the skull and falls.
    hang: f32,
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

fn path(head: &Head, lock: &Lock) -> Vec<(Vec3, Vec3)> {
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
        let lift = lerp(lock.lift * 0.76, lock.lift, smooth(0.0, 0.25, k));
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
            p += radial * (0.085 * lock.curl.max(0.0) * (k * PI * 0.9).sin() * smooth(0.0, 0.45, drop));
            // Cut hair stands away from the face as it falls.
            p += radial * (0.075 * smooth(0.1, 0.55, drop) * k * (1.6 - k) * (1.0 - radial.z.max(0.0) * 0.4));
            let long = smooth(0.45, 1.2, drop);
            let side_ways = Vec3::Y.cross(radial);
            p += radial * (0.09 * long * k * k);
            // And falls back off the face.
            p.z -= 0.07 * long * (k * 2.0).min(1.0) * smooth(-0.1, 0.2, radial.z);
            p += side_ways * (0.028 * long * (k * 5.5 + lock.root * 3.0).sin());
            dense.push((p, radial));
        }
    }
    // Resample evenly by length and bend the end.
    let mut length = vec![0.0f32];
    for w in dense.windows(2) {
        length.push(length.last().unwrap() + (w[1].0 - w[0].0).length());
    }
    let whole = length.last().copied().unwrap().max(1e-4);
    let count = (7.0 + whole * 10.0).round().min(24.0) as usize;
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

fn profile(s: f32, taper: f32) -> f32 {
    // Narrow where they gather, so the crown has no ragged ends.
    let rise = 0.12 + 0.88 * smooth(0.0, 0.32, s);
    let start = 0.92 - 0.36 * taper;
    let tail = ((s - start) / (1.0 - start)).clamp(0.0, 1.0);
    // From about 0.8 the tip closes to a point.
    rise * (1.0 - (taper * 1.25).min(1.0) * tail.powf(1.25))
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

fn lock(mesh: &mut Mesh, head: &Head, spec: &Lock) {
    let points = path(head, spec);
    let count = points.len() - 1;
    let nodes: Vec<Node> = points
        .into_iter()
        .enumerate()
        .map(|(i, (at, out))| {
            let s = i as f32 / count as f32;
            let width = spec.width * profile(s, spec.taper);
            // Flat at the root, so no ridge pokes out of the crown.
            Node { at, out, width, thickness: spec.thickness * width * smooth(0.02, 0.3, s) }
        })
        .collect();
    sweep(mesh, &nodes, spec.tip);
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

fn front(head: &Head, s: &Style, lift: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let spread = 54f32.to_radians();
    let crown = 1.0 - s.length;
    for i in 0..s.count {
        let u = if s.count == 1 { 0.0 } else { i as f32 / (s.count - 1) as f32 * 2.0 - 1.0 };
        let theta = u * spread + vary(i, 1.0) * 0.035;
        let mut lock_spec = Lock {
            root: theta * 0.45,
            // Tips lean a little toward the middle, as combed hair does.
            tip: theta * 0.94 + vary(i, 7.0) * 0.05,
            turn: 0.9,
            root_ring: 0.95,
            end_y: crown + vary(i, 2.0) * 0.03 + if i % 2 == 0 { -0.012 } else { 0.016 } - 0.06 * u.powi(4),
            width: s.width * (1.0 + 0.18 * vary(i, 3.0)),
            thickness: s.thickness,
            taper: s.taper,
            curl: s.curl,
            // Alternate depth so neighbours overlap instead of fighting.
            lift: lift + if i % 2 == 0 { 0.007 } else { 0.0 } + 0.004 * (1.0 - u.abs()),
            hang: 0.18,
        };
        match s.preset {
            "parted" => {
                let part = s.part * 0.55;
                let away = if theta >= part { 1.0 } else { -1.0 };
                let distance = ((theta - part).abs() / spread).min(1.2);
                lock_spec.root = part + (theta - part) * 0.06;
                // Every tip ends beyond the outer corner of the eye.
                lock_spec.tip = away * (0.98 + 0.26 * distance) + vary(i, 7.0) * 0.05;
                // Out to the side early, over the forehead and past the eyes.
                lock_spec.turn = 0.62;
                // Short beside the parting, which leaves the forehead open, long at the temples.
                lock_spec.end_y = lerp(head.y(0.66), crown - 0.03, smooth(0.0, 1.0, distance)) + vary(i, 2.0) * 0.022;
                lock_spec.root_ring = 0.97;
            }
            "swept" => {
                let toward = if s.part > 0.0 { 1.0 } else { -1.0 };
                let along = (u * toward + 1.0) / 2.0;
                lock_spec.root = theta * 0.4 - toward * (0.35 + 0.2 * s.part.abs());
                lock_spec.tip = theta + toward * 0.24;
                lock_spec.turn = 1.35;
                lock_spec.end_y = lerp(head.y(0.64), crown - 0.1, along) + vary(i, 2.0) * 0.016;
                lock_spec.lift = lift + 0.012 * (1.0 - along) + 0.004 * (i % 2) as f32;
            }
            _ => {}
        }
        lock(&mut mesh, head, &lock_spec);
    }
    mesh
}

fn sides(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for (index, side) in [1.0f32, -1.0].into_iter().enumerate() {
        for i in 0..s.count {
            let u = if s.count == 1 { 0.5 } else { i as f32 / (s.count - 1) as f32 };
            // From just beside the fringe to just in front of the ear.
            let theta = side * lerp(lerp(73.0, 68.0, tuck), lerp(95.0, 76.0, tuck), u).to_radians();
            let seed = i * 2 + index;
            let spec = Lock {
                root: theta * 0.8,
                tip: theta + side * 0.03,
                turn: 1.0,
                root_ring: 0.94,
                end_y: 1.0 - s.length * (1.0 - 0.16 * u + 0.04 * vary(seed, 4.0)),
                width: s.width * (0.8 + 0.25 * u),
                thickness: s.thickness,
                taper: s.taper,
                curl: s.curl,
                lift: lift + 0.012 - 0.006 * u,
                hang: 0.44,
            };
            lock(&mut mesh, head, &spec);
        }
    }
    mesh
}

fn back(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    let mut mesh = Mesh::default();
    for i in 0..s.count {
        let u = if s.count == 1 { 0.5 } else { i as f32 / (s.count - 1) as f32 };
        let from = lerp(82.0, 112.0, tuck);
        let theta = lerp(from, 360.0 - from, u).to_radians();
        let layer = (i % 2) as f32;
        let spec = Lock {
            root: lerp(theta, PI, 0.25),
            tip: theta,
            turn: 1.0,
            root_ring: 0.955,
            end_y: 1.0 - s.length - 0.05 * layer + 0.03 * vary(i, 5.0) + 0.14 * vary(i, 8.0) * smooth(1.1, 1.8, s.length),
            width: s.width * (1.0 + 0.12 * vary(i, 6.0)),
            thickness: s.thickness,
            taper: s.taper,
            curl: s.curl,
            lift: lift + 0.022 * (1.0 - layer),
            hang: 0.46,
        };
        lock(&mut mesh, head, &spec);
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

/// The mass under the back locks, so long hair is solid rather than a row of ribbons.
fn curtain(head: &Head, s: &Style, lift: f32, tuck: f32) -> Mesh {
    const ROWS: usize = 14;
    const COLUMNS: usize = 33;
    let mut mesh = Mesh::default();
    let bottom = 1.0 - s.length + 0.2;
    for r in 0..ROWS {
        let k = r as f32 / (ROWS - 1) as f32;
        for c in 0..COLUMNS {
            let from = lerp(92.0, 117.0, tuck);
            let theta = lerp(from, 360.0 - from, c as f32 / (COLUMNS - 1) as f32).to_radians();
            let anchor = head.base(theta, 0.5);
            let radial = vec3(anchor.x, 0.0, anchor.z - centre().z).normalize_or(-Vec3::Z);
            // Rows run upward, so the winding faces out.
            let y = lerp(bottom.min(0.42), head.y(0.56), k);
            let drop = (head.y(0.5) - y).max(0.0);
            let mut p = anchor + radial * (lift * 0.8 - 0.05 * smooth(0.0, 0.5, drop) - s.curl * 0.05 * (1.0 - k).powi(2));
            p.y = y;
            if y > head.y(0.5) {
                let ring = head.ring_of(y);
                p = head.base(theta, ring) + head.outward(theta, ring) * lift * 0.7;
            }
            let p = over_shoulders(p);
            let v = ((TOP - p.y) / (TOP - BOTTOM)).clamp(0.0, 1.0);
            let wrapped = theta / TAU + 0.5;
            mesh.push(p, vec2(wrapped, v), outline_at(p.y));
        }
    }
    mesh.grid(0, ROWS, COLUMNS);
    mesh.smooth_normals();
    // Tipped downward, so it sits in shadow behind the locks.
    for n in &mut mesh.normals {
        *n = (*n - Vec3::Y * 0.9).normalize_or(-Vec3::Y);
    }
    mesh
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

pub fn build(c: &Character, head: &Head) -> Vec<Group> {
    let face_w = head.layout().face_w;
    let volume = c.num("hair.volume");
    let lift = 0.058 + 0.030 * volume;
    let mut groups = vec![Group { name: "cap", mesh: cap(head, lift) }];
    let behind = style(c, "back", face_w);
    let tuck = c.num("hair.side.tuck");
    let mut rear = back(head, &behind, lift + 0.008, tuck);
    if behind.count > 0 {
        rear.append(&curtain(head, &behind, lift, tuck));
    }
    groups.push(Group { name: "back", mesh: rear });
    groups.push(Group { name: "side", mesh: sides(head, &style(c, "side", face_w), lift, tuck) });
    groups.push(Group { name: "front", mesh: front(head, &style(c, "front", face_w), lift + 0.004) });
    let mut extra = Mesh::default();
    for strand in &c.strands {
        extra.append(&custom(strand));
    }
    groups.push(Group { name: "strand", mesh: extra });
    groups.retain(|g| !g.mesh.indices.is_empty());
    groups
}
