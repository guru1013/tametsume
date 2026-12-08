//! The geometry of each type of accessory, fitted to the wearer.

use super::anchor::{Body, CHEST, EYE_X, EYE_Y, HEAD, Ring, SPINE, Spot};
use super::shape::{self, Solid};
use crate::Piece;
use glam::{Mat3, Vec3, vec3};
use std::f32::consts::{PI, TAU};

/// One accessory as asked for, one side of it if it is a pair.
#[derive(Clone)]
pub struct Item {
    pub id: String,
    pub kind: &'static str,
    pub anchor: &'static str,
    /// -1 the character's left, 1 the right, 0 neither.
    pub side: f32,
    pub size: f32,
    pub length: f32,
    /// Millimetres: out, up, front.
    pub offset: [f32; 3],
    pub color: [u8; 3],
    pub accent: [u8; 3],
    pub style: &'static str,
    pub pouches: usize,
    pub allow_cover: bool,
}

/// A hanging part, for spring bones.
pub struct Chain {
    pub piece: usize,
    pub parent: usize,
    /// Rest places from the fixed end to the free end.
    pub joints: Vec<Vec3>,
    pub radius: f32,
    pub stiffness: f32,
    pub gravity: f32,
    pub drag: f32,
}

#[derive(Default)]
pub struct Made {
    pub pieces: Vec<Piece>,
    /// Places that should rest on the skin (or on the hair over it).
    pub contacts: Vec<Vec3>,
    /// Balls inside which the item is meant to sink into the body.
    pub roots: Vec<(Vec3, f32)>,
    pub lift: f32,
    /// Pieces of cloth or strap, which give way where the body presses them.
    pub soft: Vec<usize>,
    pub chains: Vec<Chain>,
    pub at: Vec3,
    pub bone: usize,
}

impl Made {
    fn piece(&mut self, name: &str, color: [u8; 3], solid: Solid, bone: usize) -> usize {
        let normals = solid.normals();
        self.pieces.push(Piece { name: name.into(), color, positions: solid.positions, normals, indices: solid.indices, weights: Vec::new(), bone });
        self.pieces.len() - 1
    }

    fn shift(&mut self, by: Vec3) {
        for p in &mut self.pieces {
            p.positions.iter_mut().for_each(|v| *v += by);
        }
        self.contacts.iter_mut().for_each(|v| *v += by);
        self.chains.iter_mut().for_each(|c| c.joints.iter_mut().for_each(|v| *v += by));
    }
}

pub fn make(body: &Body, item: &Item) -> Made {
    let mut made = Made::default();
    let side = item.side;
    let [out, up, front] = item.offset.map(|v| v / 1000.0);
    // Out is away from the midline; for a middle item, toward the character's left.
    let mut shift = vec3(if side == 0.0 { -out } else { side * out }, up, -front);
    match item.kind {
        "glasses" => glasses(body, item, &mut made),
        "eyepatch" => eyepatch(body, item, &mut made),
        "ribbon" => ribbon(body, item, &mut made),
        "animal_ears" => animal_ears(body, item, &mut made),
        "horns" => horns(body, item, &mut made),
        "earrings" => earrings(body, item, &mut made),
        "choker" | "belt" | "bracelet" | "scarf" => {
            // Moving a ring up or down fits it to the body again at the new height.
            let mut ring = body.ring(item.anchor, side).expect("ring anchor");
            ring.centre += ring.axis * up;
            shift.y = 0.0;
            match item.kind {
                "choker" => choker(body, item, &ring, &mut made),
                "belt" => belt(body, item, &ring, &mut made),
                "bracelet" => bracelet(body, item, &ring, &mut made),
                _ => scarf(body, item, &ring, &mut made),
            }
        }
        "shoulder_armour" => shoulder_armour(body, item, &mut made),
        "cape_clasp" => cape_clasp(body, item, &mut made),
        "scabbard" => scabbard(body, item, &mut made),
        other => unreachable!("{other}"),
    }
    made.shift(shift);
    made
}

fn spot(body: &Body, item: &Item) -> Spot {
    body.spot(item.anchor, item.side).expect("point anchor")
}

/// Walk out along `toward` until the whole body, blends and all, is `gap` away.
fn clear(body: &Body, mut p: Vec3, toward: Vec3, gap: f32, limit: f32) -> Vec3 {
    let mut walked = 0.0;
    while walked < limit && body.skin(p) < gap {
        p += toward * 0.001;
        walked += 0.001;
    }
    p
}

/// A band round a ring: `gap` off the skin, `thick` through, `width` along the axis.
fn band(body: &Body, ring: &Ring, width: f32, gap: f32, thick: f32) -> (Solid, Vec<Vec3>) {
    const AROUND: usize = 40;
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    for r in 0..3 {
        let along = width * (r as f32 / 2.0 - 0.5);
        let pairs: Vec<(Vec3, Vec3)> = (0..AROUND)
            .map(|i| {
                let (skin, out) = body.around(ring, i as f32 / AROUND as f32 * TAU, along);
                let at = clear(body, skin + out * gap, out, gap * 0.7, 0.02);
                (at, at + out * thick)
            })
            .collect();
        inner.push(pairs.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(pairs.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    let contacts = inner[1].iter().copied().collect();
    (shape::slab(&inner, &outer, true), contacts)
}

/// A point on the outside of a ring, and axes (along the ring, up, out) for what sits there.
fn on_ring(body: &Body, ring: &Ring, angle: f32, along: f32, off: f32) -> (Vec3, Mat3) {
    let (skin, out) = body.around(ring, angle, along);
    let side = ring.axis.cross(out).normalize_or(Vec3::X);
    (clear(body, skin + out * 0.002, out, 0.0014, 0.02) + out * off, Mat3::from_cols(side, ring.axis, out))
}

/// Something hanging under its own weight: down from `start`, kept `clearance` off the skin by
/// moving along `away`, drifting by `drift` per metre fallen.
fn hang(body: &Body, start: Vec3, away: Vec3, drift: Vec3, length: f32, clearance: f32) -> Vec<Vec3> {
    const STEPS: usize = 12;
    let step = length / STEPS as f32;
    let mut path = vec![clear(body, start, away, clearance, 0.15)];
    for _ in 0..STEPS {
        let last = *path.last().unwrap();
        let next = clear(body, last + (-Vec3::Y + drift).normalize() * step, away, clearance, 0.15);
        path.push(next);
    }
    path
}

fn joints(path: &[Vec3], count: usize) -> Vec<Vec3> {
    (0..count).map(|i| path[i * (path.len() - 1) / (count - 1)]).collect()
}

fn smooth(a: f32, b: f32, v: f32) -> f32 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn glasses(body: &Body, item: &Item, made: &mut Made) {
    let h = body.head;
    let (half, power) = match item.style {
        "round" => ([0.132, 0.120], 2.0),
        "square" => ([0.146, 0.096], 4.5),
        _ => ([0.148, 0.100], 2.4),
    };
    let half = half.map(|v: f32| v * h * item.size);
    let wire = 0.0125 * h * item.size;
    let mut frame = Solid::default();
    let mut inner_ends = Vec::new();
    for side in [-1.0, 1.0f32] {
        let centre = vec3(side * EYE_X * h, body.chin + (EYE_Y - 0.004) * h, 0.0);
        let place = |a: f32| {
            let (s, c) = a.sin_cos();
            let bend = |v: f32| v.signum() * v.abs().powf(2.0 / power);
            let (x, y) = (centre.x + side * bend(c) * half[0], centre.y + bend(s) * half[1]);
            vec3(x, y, body.face(x, y).z - 0.05 * h)
        };
        let rim: Vec<Vec3> = (0..24).map(|i| place(i as f32 / 24.0 * TAU)).collect();
        frame.append(&shape::tube(&rim, &[wire; 24], 6, true));
        let inner = place(PI - 0.35);
        inner_ends.push(inner);
        // A nose pad.
        let pad = body.face(side * 0.045 * h, centre.y - 0.03 * h);
        frame.append(&shape::tube(&[inner, pad], &[wire * 0.7; 2], 5, false));
        frame.append(&shape::lump(pad + vec3(0.0, 0.0, -0.006 * h), Mat3::IDENTITY, Vec3::splat(wire), 1.0, 6));
        made.contacts.push(pad);
        // The temple: from the rim's outer corner back over the ear and down behind it.
        let from = place(0.25);
        let ear = vec3(0.0, body.chin + EYE_Y * h, 0.03 * h);
        let beside = |y: f32, z: f32| body.cast(vec3(0.0, y, z), Vec3::X * side).x.abs() + 0.014 * h;
        let mut path = Vec::new();
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            let (y, z) = (from.y + (ear.y - from.y) * t, from.z + (ear.z - from.z) * t);
            let x = if i == 0 { from.x.abs() } else { beside(y, z).max(from.x.abs()) };
            path.push(vec3(side * x, y, z));
        }
        made.contacts.push(vec3(side * (beside(ear.y, ear.z) - 0.014 * h), ear.y, ear.z));
        let behind = vec3(0.0, ear.y - 0.07 * h, ear.z + 0.07 * h);
        path.push(vec3(side * beside(behind.y, behind.z), behind.y, behind.z));
        frame.append(&shape::tube(&path, &vec![wire * 0.85; path.len()], 6, false));
    }
    let [a, b] = [inner_ends[0], inner_ends[1]];
    let over = (a + b) / 2.0 + vec3(0.0, 0.035 * h, -0.012 * h);
    let bridge = shape::bend(a, over, b, 8);
    frame.append(&shape::tube(&bridge, &[wire * 0.85; 9], 6, false));
    made.at = body.at_face(0.0, EYE_Y);
    made.bone = HEAD;
    made.piece("frame", item.color, frame, HEAD);
}

fn eyepatch(body: &Body, item: &Item, made: &mut Made) {
    let h = body.head;
    let side = item.side;
    let centre = (side * EYE_X * h, body.chin + (EYE_Y - 0.004) * h);
    let half = [0.135 * h * item.size, 0.108 * h * item.size];
    const AROUND: usize = 24;
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    for r in 0..5 {
        let rho = (r as f32 / 4.0).max(0.001);
        let ring: Vec<(Vec3, Vec3)> = (0..AROUND)
            .map(|i| {
                let (s, c) = (i as f32 / AROUND as f32 * TAU).sin_cos();
                let bend = |v: f32| v.signum() * v.abs().powf(0.75);
                let at = body.face(centre.0 + bend(c) * half[0] * rho, centre.1 + bend(s) * half[1] * rho);
                let under = clear(body, at - Vec3::Z * 0.003, -Vec3::Z, 0.0022, 0.02);
                (under, under - Vec3::Z * (0.004 + 0.008 * (1.0 - rho * rho)))
            })
            .collect();
        if r <= 2 {
            made.contacts.extend(ring.iter().step_by(3).map(|p| p.0));
        }
        inner.push(ring.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(ring.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    made.piece("patch", item.color, shape::slab(&inner, &outer, true), HEAD);
    // The strap: a great circle of the head through the patch and over the other brow.
    let a = (body.face(centre.0, centre.1) - body.skull).normalize();
    let b = (body.face(-side * 0.2 * h, body.chin + 0.69 * h) - body.skull).normalize();
    let axis = a.cross(b).normalize();
    let start = 0.55 * half[0] / (body.face(centre.0, centre.1) - body.skull).length();
    const STEPS: usize = 40;
    let path: Vec<Vec3> = (0..=STEPS)
        .map(|i| {
            let angle = start + (TAU - 2.0 * start) * i as f32 / STEPS as f32;
            let toward = glam::Quat::from_axis_angle(axis, angle) * a;
            // Close on the face, over the hair at the sides and back.
            let gap = 0.0035 + body.hair * smooth(-0.55, 0.1, toward.z);
            clear(body, body.cast(body.skull, toward) + toward * gap, toward, 0.0028, 0.02)
        })
        .collect();
    made.contacts.extend(path.iter().step_by(4).copied());
    let strap = shape::strip(&path, &vec![axis; path.len()], &vec![0.045 * h * item.size; path.len()], 0.003);
    made.piece("strap", item.accent, strap, HEAD);
    made.lift = body.hair;
    made.at = body.face(centre.0, centre.1);
    made.bone = HEAD;
}

fn ribbon(body: &Body, item: &Item, made: &mut Made) {
    let spot = spot(body, item);
    // A bow on the head turns its face toward the front so it reads from there.
    let n = if matches!(item.anchor, "head_side" | "head_top") { (spot.out - Vec3::Z * 0.6).normalize() } else { spot.out };
    // The bow stays level as far as the surface allows.
    let flat = vec3(-n.z, 0.0, n.x);
    let r = if flat.length() > 0.35 { flat.normalize() } else { Vec3::X };
    let u = {
        let u = n.cross(r).normalize();
        if u.dot(spot.up) < 0.0 { -u } else { u }
    };
    let s = 0.085 * item.size * body.k;
    let knot = spot.at + n * 0.012 * item.size;
    made.piece("knot", item.accent, shape::lump(knot, Mat3::from_cols(r, u, r.cross(u)), vec3(0.19 * s, 0.25 * s, 0.16 * s), 0.8, 16), spot.bone);
    let mut loops = Solid::default();
    for side in [-1.0, 1.0f32] {
        let mut inner = Vec::new();
        let mut outer = Vec::new();
        for i in 0..=12 {
            let a = i as f32 / 12.0;
            let round = (1.0 - 0.85 * ((a - 0.72).max(0.0) / 0.28).powi(2)).max(0.05).sqrt();
            let w = s * (0.09 + 0.36 * (a * PI * 0.6).sin()) * round;
            let middle = knot + r * (side * s * a) + u * (0.22 * s * a) + n * (0.16 * s * (a * PI).sin());
            let row: Vec<Vec3> = (0..5).map(|c| {
                let b = c as f32 / 2.0 - 1.0;
                middle + u * (b * w) - n * (0.10 * s * (1.0 - b * b) * (a * PI).sin())
            }).collect();
            inner.push(row.iter().map(|p| *p - n * 0.0035).collect::<Vec<_>>());
            outer.push(row.iter().map(|p| *p + n * 0.0035).collect::<Vec<_>>());
        }
        loops.append(&shape::slab(&inner, &outer, false));
    }
    made.piece("loops", item.color, loops, spot.bone);
    // A clip down to the skin, hidden by hair where there is any.
    let foot = spot.at - n * spot.lift;
    made.piece("clip", item.accent, shape::tube(&[knot, foot - n * 0.002], &[0.006; 2], 8, false), spot.bone);
    made.contacts.push(foot);
    made.roots.push((foot, 0.02));
    for (tail, side) in [-1.0, 1.0f32].into_iter().enumerate() {
        let start = knot + r * (side * 0.12 * s) - u * (0.15 * s) + n * (0.003 * tail as f32);
        // The tails fall along the head, a little back of where the bow faces.
        let level = vec3(spot.out.x, 0.0, spot.out.z).normalize_or(Vec3::Z);
        let length = 0.7 * s * item.length;
        let path = hang(body, start, level, r * (side * 0.2) + Vec3::Z * 0.25 + level * 0.1, length, 0.006 + spot.lift * 0.5);
        let widths: Vec<f32> = (0..path.len()).map(|i| s * (0.17 + 0.17 * i as f32 / (path.len() - 1) as f32)).collect();
        let solid = shape::strip(&path, &vec![r; path.len()], &widths, 0.006);
        let piece = made.piece(&format!("tail{tail}"), item.color, solid, spot.bone);
        made.chains.push(Chain { piece, parent: spot.bone, joints: joints(&path, 4), radius: 0.01, stiffness: 0.9, gravity: 0.25, drag: 0.4 });
    }
    made.lift = spot.lift;
    made.at = spot.at;
    made.bone = spot.bone;
}

fn animal_ears(body: &Body, item: &Item, made: &mut Made) {
    let spot = spot(body, item);
    let h = body.head;
    let (length, width) = match item.style {
        "fox" => (0.44, 0.155),
        "rabbit" => (0.90, 0.095),
        _ => (0.32, 0.165),
    };
    let rabbit = item.style == "rabbit";
    let (length, width) = (length * h * item.size * item.length, width * h * item.size);
    let a = (spot.out + Vec3::Y * if rabbit { 2.0 } else { 0.8 }).normalize();
    let forward = (-Vec3::Z - a * a.dot(-Vec3::Z)).normalize();
    let r = a.cross(forward).normalize();
    let depth = width * 0.55;
    let profile = |t: f32| -> f32 {
        let t = t.max(0.0);
        if rabbit {
            width * (1.0 - t.powi(4)).max(0.0).sqrt() * (0.7 + 0.3 * smooth(0.0, 0.5, t)) + 0.003
        } else {
            width * (1.0 - t).powf(0.85) + 0.005
        }
    };
    let root = -(spot.lift + 0.014) / length;
    let point = |t: f32, c: f32, bow: f32| spot.at + a * (t * length) + r * (c * profile(t)) + forward * (-depth * bow * (1.0 - c * c));
    let rows: Vec<f32> = std::iter::once(root).chain((0..=12).map(|i| i as f32 / 12.0)).collect();
    let columns: Vec<f32> = (0..9).map(|c| c as f32 / 4.0 - 1.0).collect();
    let sheet = |bow: f32, push: f32, ts: &[f32], cs: &[f32]| -> Vec<Vec<Vec3>> { ts.iter().map(|&t| cs.iter().map(|&c| point(t, c, bow) + forward * push).collect()).collect() };
    made.piece("shell", item.color, shape::slab(&sheet(1.0, -0.002, &rows, &columns), &sheet(0.35, 0.004, &rows, &columns), false), HEAD);
    let ts: Vec<f32> = (0..=8).map(|i| 0.06 + 0.72 * i as f32 / 8.0).collect();
    let cs: Vec<f32> = (0..7).map(|c| (c as f32 / 3.0 - 1.0) * 0.64).collect();
    made.piece("inner", item.accent, shape::slab(&sheet(0.35, 0.0035, &ts, &cs), &sheet(0.35, 0.0065, &ts, &cs), false), HEAD);
    let foot = spot.at - spot.out * spot.lift;
    made.contacts.push(foot);
    made.roots.push((foot, width * 1.5 + 0.012));
    made.lift = spot.lift;
    made.at = spot.at;
    made.bone = HEAD;
}

fn horns(body: &Body, item: &Item, made: &mut Made) {
    let spot = spot(body, item);
    let h = body.head;
    let side = item.side;
    let length = 0.36 * h * item.size * item.length;
    let thick = 0.062 * h * item.size;
    let base = spot.at;
    let foot = base - spot.out * spot.lift;
    let curve: Vec<Vec3> = match item.style {
        "straight" => {
            let toward = (spot.out + vec3(side * 0.1, 0.55, -0.1)).normalize();
            (0..=16).map(|i| base + toward * (length * i as f32 / 16.0)).collect()
        }
        "ram" => {
            let radius = 0.21 * h * item.size;
            (0..=32)
                .map(|i| {
                    let t = i as f32 / 32.0;
                    let (s, c) = (t * 1.55 * PI * item.length.min(1.2)).sin_cos();
                    let r = radius * (1.0 - 0.3 * t);
                    let outward = side * 0.32 * h * (1.0 - (1.0 - t) * (1.0 - t));
                    base + vec3(outward, r * c - radius, r * s)
                })
                .collect()
        }
        _ => {
            let control = base + (spot.out + vec3(side * 0.35, 0.0, -0.15)).normalize() * (length * 0.65);
            let end = control + vec3(side * 0.05, 1.0, 0.35).normalize() * (length * 0.55);
            shape::bend(base, control, end, 16)
        }
    };
    let path: Vec<Vec3> = std::iter::once(foot - spot.out * 0.012).chain(curve).collect();
    let n = path.len();
    let radius: Vec<f32> = (0..n).map(|i| {
        let t = i.saturating_sub(1) as f32 / (n - 2) as f32;
        thick * (1.0 - t).powf(0.8) + 0.007 * h
    }).collect();
    let cut = n * 2 / 3;
    made.piece("horn", item.color, shape::tube(&path[..=cut], &radius[..=cut], 14, false), HEAD);
    made.piece("tip", item.accent, shape::tube(&path[cut..], &radius[cut..], 14, false), HEAD);
    made.contacts.push(foot);
    made.roots.push((foot, thick * 1.7 + 0.012));
    made.lift = spot.lift;
    made.at = base;
    made.bone = HEAD;
}

fn earrings(body: &Body, item: &Item, made: &mut Made) {
    let spot = spot(body, item);
    let h = body.head;
    let stud_r = 0.028 * h * item.size;
    let stud = spot.at + spot.out * (stud_r * 0.7);
    made.piece("stud", item.color, shape::lump(stud, Mat3::IDENTITY, Vec3::splat(stud_r), 1.0, 12), HEAD);
    made.contacts.push(spot.at);
    made.roots.push((spot.at, stud_r * 1.2));
    let level = vec3(spot.out.x, 0.0, spot.out.z).normalize();
    let (solid, bottom) = if item.style == "hoop" {
        let radius = 0.095 * h * item.size * item.length;
        let wire = 0.019 * h * item.size;
        let across = (level + vec3(0.0, 0.0, -1.0)).normalize();
        let centre = stud - Vec3::Y * radius + level * (radius * 0.55);
        let ring: Vec<Vec3> = (0..32).map(|i| {
            let (s, c) = (i as f32 / 32.0 * TAU).sin_cos();
            centre + (Vec3::Y * c + across * s) * radius
        }).collect();
        let mut solid = shape::tube(&ring, &[wire; 32], 8, true);
        solid.append(&shape::tube(&[stud, centre + Vec3::Y * radius], &[wire * 0.8; 2], 6, false));
        (solid, centre - Vec3::Y * radius)
    } else {
        let drop = 0.07 * h * item.length;
        let half = vec3(0.052, 0.088, 0.052) * h * item.size;
        let top = stud + level * (stud_r * 0.8) - Vec3::Y * drop;
        let gem = top - Vec3::Y * (half.y * 0.85);
        let mut solid = shape::tube(&[stud, top], &[0.011 * h * item.size; 2], 6, false);
        solid.append(&shape::lump(gem, Mat3::IDENTITY, half, 1.25, 16));
        (solid, gem - Vec3::Y * half.y)
    };
    let piece = made.piece("drop", item.accent, solid, HEAD);
    made.chains.push(Chain { piece, parent: HEAD, joints: vec![stud, stud.lerp(bottom, 0.5), bottom], radius: 0.012 * item.size, stiffness: 0.4, gravity: 0.8, drag: 0.35 });
    made.at = spot.at;
    made.bone = HEAD;
}

fn choker(body: &Body, item: &Item, ring: &Ring, made: &mut Made) {
    let width = 0.019 * item.size * body.k;
    let (solid, contacts) = band(body, ring, width, 0.0015, 0.004);
    made.piece("band", item.color, solid, ring.bone);
    made.contacts = contacts;
    let (at, axes) = on_ring(body, ring, 0.0, -width * 0.65, 0.005);
    made.piece("pendant", item.accent, shape::lump(at, axes, vec3(0.011, 0.014, 0.006) * item.size, 1.0, 14), ring.bone);
    made.at = ring.centre;
    made.bone = ring.bone;
}

fn bracelet(body: &Body, item: &Item, ring: &Ring, made: &mut Made) {
    let width = 0.03 * item.size * body.k;
    let thick = 0.008 * item.size;
    let (solid, contacts) = band(body, ring, width, 0.0015, thick);
    made.piece("band", item.color, solid, ring.bone);
    made.contacts = contacts;
    let outer = if item.side < 0.0 { -PI / 2.0 } else { PI / 2.0 };
    let (at, axes) = on_ring(body, ring, outer, 0.0, thick);
    made.piece("gem", item.accent, shape::lump(at, axes, vec3(0.011, 0.012, 0.006) * item.size, 1.0, 14), ring.bone);
    made.at = ring.centre;
    made.bone = ring.bone;
}

fn belt(body: &Body, item: &Item, ring: &Ring, made: &mut Made) {
    let width = 0.048 * item.size * body.k;
    let (solid, contacts) = band(body, ring, width, 0.002, 0.007);
    made.piece("band", item.color, solid, ring.bone);
    made.contacts = contacts;
    let (at, axes) = on_ring(body, ring, 0.0, 0.0, 0.011);
    made.piece("buckle", item.accent, shape::lump(at, axes, vec3(0.034, 0.030, 0.006) * item.size, 0.35, 16), ring.bone);
    let half = vec3(0.036, 0.047, 0.021) * item.size * body.k;
    for (number, degrees) in [128.0f32, -128.0, 162.0, -162.0].into_iter().take(item.pouches).enumerate() {
        let angle = degrees.to_radians();
        let out = vec3(angle.sin(), 0.0, -angle.cos());
        let side = Vec3::Y.cross(out);
        let middle = ring.centre - Vec3::Y * (half.y * 0.55);
        // Rest on whatever sticks out furthest behind the pouch.
        let mut furthest = (0.0f32, middle);
        for u in [-1.0, -0.5, 0.0, 0.5, 1.0f32] {
            for v in [-1.0, -0.5, 0.0, 0.5, 1.0f32] {
                let from = middle + side * (u * half.x) + Vec3::Y * (v * half.y);
                let d = Body::exit(|p| body.wearer.distance(p), from, out);
                if d > furthest.0 {
                    furthest = (d, from + out * d);
                }
            }
        }
        let centre = middle + out * (furthest.0 + half.z + 0.002);
        let axes = Mat3::from_cols(side, Vec3::Y, out);
        made.piece(&format!("pouch{number}"), item.color.map(|v| (v as f32 * 0.82) as u8), shape::lump(centre, axes, half, 0.3, 16), ring.bone);
        let flap = centre + Vec3::Y * (half.y * 0.56) + out * 0.002;
        made.piece(&format!("flap{number}"), item.color, shape::lump(flap, axes, half * vec3(1.07, 0.48, 1.1), 0.3, 16), ring.bone);
        made.piece(&format!("stud{number}"), item.accent, shape::lump(flap + out * (half.z * 1.12) - Vec3::Y * (half.y * 0.2), axes, vec3(0.008, 0.008, 0.005) * item.size, 1.0, 8), ring.bone);
        made.contacts.push(furthest.1 + out * 0.002);
    }
    made.at = ring.centre;
    made.bone = ring.bone;
}

fn scarf(body: &Body, item: &Item, ring: &Ring, made: &mut Made) {
    let r = 0.019 * item.size * body.k;
    const AROUND: usize = 36;
    let coil = |radius: f32, lift: f32, wave: f32, phase: f32| -> Vec<Vec3> {
        (0..AROUND)
            .map(|i| {
                let a = i as f32 / AROUND as f32 * TAU;
                let along = -0.5 * r * a.cos() + lift + wave * (2.0 * a + phase).sin();
                let (skin, out) = body.around(ring, a, along);
                clear(body, skin + out * (radius * 0.9), out, radius * 0.95, 0.07)
            })
            .collect()
    };
    let low = coil(r, 0.0, 0.2 * r, 0.0);
    let high = coil(r * 0.72, r * 0.85, 0.28 * r, 2.0);
    let mut wrap = shape::tube(&low, &[r; AROUND], 8, true);
    wrap.append(&shape::tube(&high, &[r * 0.72; AROUND], 8, true));
    made.piece("wrap", item.color, wrap, ring.bone);
    for i in (0..AROUND).step_by(2) {
        // The side of the coil that faces the skin.
        made.contacts.push(low[i] - body.wearer.normal(low[i]) * r);
    }
    let back = item.style == "back";
    let away = if back { Vec3::Z } else { -Vec3::Z };
    let ends: [(f32, f32); 2] = if back { [(150.0, 0.36), (-160.0, 0.28)] } else { [(-34.0, 0.31), (-10.0, 0.23)] };
    for (number, (degrees, length)) in ends.into_iter().enumerate() {
        let a = degrees.to_radians();
        let (skin, out) = body.around(ring, a, -0.5 * r * a.cos());
        let width = 0.062 * item.size * body.k;
        let start = skin + out * (r * (1.5 + 0.35 * number as f32));
        let drift = vec3(if number == 0 { -0.12 } else { 0.07 }, 0.0, 0.0);
        let clearance = 0.008 + 0.009 * number as f32;
        let mut path = hang(body, start, away, drift, length * item.length * body.k, clearance);
        // Cloth is wide: keep its edges out of the body too.
        for p in &mut path {
            for edge in [-0.5, -0.25, 0.25, 0.5f32] {
                let side = Vec3::X * (edge * width);
                *p = clear(body, *p + side, away, clearance * 0.6, 0.15) - side;
            }
        }
        let n = path.len();
        let widths: Vec<f32> = (0..n).map(|i| width * (0.7 + 0.3 * smooth(0.0, 0.5, i as f32 / (n - 1) as f32))).collect();
        let cut = n - 4;
        let side = vec![Vec3::X; n];
        let cloth = made.piece(&format!("end{number}"), item.color, shape::strip(&path[..=cut], &side[..=cut], &widths[..=cut], 0.008), ring.bone);
        let fringe = made.piece(&format!("fringe{number}"), item.accent, shape::strip(&path[cut..], &side[cut..], &widths[cut..], 0.0085), ring.bone);
        for piece in [cloth, fringe] {
            made.chains.push(Chain { piece, parent: ring.bone, joints: joints(&path, 5), radius: 0.016, stiffness: 0.6, gravity: 0.4, drag: 0.45 });
        }
    }
    made.soft = (0..made.pieces.len()).collect();
    made.at = ring.centre;
    made.bone = ring.bone;
}

fn shoulder_armour(body: &Body, item: &Item, made: &mut Made) {
    let side = item.side;
    let bone = spot(body, item).bone;
    let name = |n: &str| format!("{}{n}", if side < 0.0 { "left" } else { "right" });
    let shoulder = body.joint(&name("UpperArm"));
    let elbow = body.joint(&name("LowerArm"));
    let axis = vec3(side * 0.84, 0.54, 0.0).normalize();
    let across = Vec3::Z;
    let third = axis.cross(across).normalize() * side;
    let widest = 66f32.to_radians() * item.size.sqrt();
    let arm = |toward: Vec3| Body::exit(|p| body.loft(1, p), shoulder, toward);
    let base = arm(axis);
    const AROUND: usize = 24;
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    let mut rim = Vec::new();
    for r in 0..8 {
        let row: Vec<(Vec3, Vec3)> = (0..AROUND)
            .map(|i| {
                let (s, c) = (i as f32 / AROUND as f32 * TAU).sin_cos();
                // Reaches further down the outside of the arm than up toward the neck.
                let phi = widest * (0.52 + 0.48 * s) * (r as f32 / 7.0).max(0.001);
                let d = axis * phi.cos() + (across * c + third * s) * phi.sin();
                let radius = (arm(d) + 0.0015).max(base * 0.93) + 0.002 * item.size * (phi / widest).powi(2);
                let at = clear(body, shoulder + d * radius, d, 0.003, 0.025);
                (at, at + d * (0.005 * item.size))
            })
            .collect();
        if r <= 3 {
            made.contacts.extend(row.iter().step_by(4).map(|p| p.0));
        }
        if r == 7 {
            rim = row.iter().map(|p| p.0.lerp(p.1, 0.3)).collect();
        }
        inner.push(row.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(row.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    made.piece("dome", item.color, shape::slab(&inner, &outer, true), bone);
    made.piece("rim", item.accent, shape::tube(&rim, &[0.003 * item.size; AROUND], 6, true), bone);
    // One plate below, round the outside of the arm only.
    let ring = Ring { centre: shoulder.lerp(elbow, 0.17), axis: (shoulder - elbow).normalize(), front: -Vec3::Z, bone, loft: 1 };
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    for r in 0..5 {
        let along = 0.052 * item.size * body.k * (r as f32 / 4.0 - 0.5);
        let flare = 0.009 + 0.008 * (1.0 - r as f32 / 4.0);
        let row: Vec<(Vec3, Vec3)> = (0..=18)
            .map(|i| {
                let angle = side * (90.0 + (i as f32 / 18.0 - 0.5) * 190.0).to_radians();
                let (skin, out) = body.around(&ring, angle, along);
                let at = skin + out * flare;
                (at, at + out * (0.006 * item.size))
            })
            .collect();
        inner.push(row.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(row.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    made.piece("plate", item.color.map(|v| (v as f32 * 0.85) as u8), shape::slab(&inner, &outer, false), bone);
    made.at = shoulder + axis * base;
    made.bone = bone;
}

fn cape_clasp(body: &Body, item: &Item, made: &mut Made) {
    let radius = 0.025 * item.size * body.k;
    let mut discs = Solid::default();
    let mut jewels = Solid::default();
    let mut ends = Vec::new();
    for side in [-1.0, 1.0f32] {
        let spot = body.spot("collar", side).expect("collar");
        let n = spot.out;
        let u = spot.up;
        let r = u.cross(n).normalize();
        // Stand on the highest skin under the disc.
        let mut rise = 0.0f32;
        for (a, b) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (0.7, 0.7), (-0.7, 0.7), (0.7, -0.7), (-0.7, -0.7)] {
            let p = spot.at + (r * a + u * b) * radius;
            let mut k = rise;
            while k < 0.03 && body.skin(p + n * k) < 0.001 {
                k += 0.001;
            }
            rise = rise.max(k);
        }
        let centre = spot.at + n * (rise + 0.005);
        let axes = Mat3::from_cols(r, u, n);
        discs.append(&shape::lump(centre, axes, vec3(radius, radius, 0.006), 0.85, 16));
        jewels.append(&shape::lump(centre + n * 0.007, axes, vec3(radius * 0.52, radius * 0.52, 0.006), 1.0, 12));
        made.contacts.push(centre - n * 0.006);
        ends.push(centre);
    }
    let middle = (ends[0] + ends[1]) / 2.0 - Vec3::Y * (0.06 * item.length * body.k);
    let chain: Vec<Vec3> = shape::bend(ends[0], middle, ends[1], 12).into_iter().map(|p| clear(body, p, -Vec3::Z, 0.007, 0.1)).collect();
    discs.append(&shape::tube(&chain, &vec![0.0055 * item.size; chain.len()], 6, false));
    made.piece("clasp", item.color, discs, CHEST);
    made.piece("jewel", item.accent, jewels, CHEST);
    made.at = (ends[0] + ends[1]) / 2.0;
    made.bone = CHEST;
}

fn scabbard(body: &Body, item: &Item, made: &mut Made) {
    let k = body.k;
    let (chest, spine) = (body.joint("chest").y, body.joint("spine").y);
    // Mirrored for `side = "left"`: the hilt over that shoulder.
    let hand = if item.side < 0.0 { -1.0 } else { 1.0 };
    let along = vec3(0.62 * hand, 0.78, 0.0).normalize();
    let heart = vec3(-0.015 * hand * k, chest + 0.07 * k, 0.0);
    let across = along.cross(Vec3::Z).normalize();
    let length = 0.47 * item.length * k;
    let half = vec3(0.030 * item.size * k, length / 2.0, 0.015 * item.size);
    let middle = heart;
    let mut furthest = (0.0f32, middle);
    for i in 0..=20 {
        for u in [-1.0, 0.0, 1.0f32] {
            let p = middle + along * (length * (i as f32 / 20.0 - 0.5)) + across * (u * half.x);
            if let Some(z) = body.rear(p.x, p.y) {
                if z > furthest.0 {
                    furthest = (z, vec3(p.x, p.y, z));
                }
            }
        }
    }
    let centre = middle + Vec3::Z * (furthest.0 + half.z + 0.004);
    let axes = Mat3::from_cols(across, along, across.cross(along));
    made.piece("sheath", item.color, shape::lump(centre, axes, half, 0.28, 16), CHEST);
    let mut metal = shape::lump(centre + along * (half.y - 0.02), axes, vec3(half.x * 1.14, 0.017, half.z * 1.28), 0.3, 12);
    metal.append(&shape::lump(centre - along * (half.y - 0.032), axes, vec3(half.x * 1.1, 0.036, half.z * 1.2), 0.3, 12));
    let guard = centre + along * (half.y + 0.012);
    metal.append(&shape::lump(guard, axes, vec3(half.x * 1.9, 0.010, half.z * 1.7), 0.5, 12));
    let end = guard + along * (0.15 * item.size);
    metal.append(&shape::lump(end + along * 0.012, axes, Vec3::splat(0.019 * item.size), 1.0, 10));
    made.piece("fittings", item.accent, metal, CHEST);
    made.piece("grip", item.color.map(|v| (v as f32 * 0.55) as u8), shape::tube(&[guard, end], &[0.014 * item.size; 2], 12, false), CHEST);
    made.contacts.push(furthest.1 + Vec3::Z * 0.004);
    // The strap: round the trunk from over the shoulder to under the other arm.
    let diagonal = along;
    let normal = diagonal.cross(Vec3::Z).normalize();
    let origin = heart;
    const AROUND: usize = 44;
    let width = 0.028 * item.size * k;
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    for r in 0..3 {
        let from = origin + normal * (width * (r as f32 / 2.0 - 0.5));
        let ring = Ring { centre: from, axis: normal, front: -Vec3::Z, bone: CHEST, loft: 0 };
        let row: Vec<(Vec3, Vec3)> = (0..AROUND)
            .map(|i| {
                let (s, c) = (i as f32 / AROUND as f32 * TAU).sin_cos();
                let d = diagonal * c + Vec3::Z * s;
                let t = Body::exit(|p| body.trunk(p), ring.centre, d);
                let at = clear(body, ring.centre + d * (t + 0.002), d, 0.0022, 0.03);
                (at, at + d * 0.005)
            })
            .collect();
        inner.push(row.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(row.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    made.contacts.extend(inner[1].iter().step_by(3).copied());
    let strap = made.piece("strap", item.color.map(|v| (v as f32 * 0.7) as u8), shape::slab(&inner, &outer, true), CHEST);
    let weights = made.pieces[strap]
        .positions
        .iter()
        .map(|p| {
            let w = smooth(spine, chest, p.y);
            [(CHEST as u8, w), (SPINE as u8, 1.0 - w), (0, 0.0), (0, 0.0)]
        })
        .collect();
    made.pieces[strap].weights = weights;
    made.soft = vec![strap];
    made.at = centre;
    made.bone = CHEST;
}
