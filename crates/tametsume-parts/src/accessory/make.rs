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
    /// Lines that should follow the skin all the way along (straps), closely sampled.
    pub paths: Vec<Vec<Vec3>>,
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
        self.pieces.push(Piece { name: name.into(), color, positions: solid.positions, normals, indices: solid.indices, weights: Vec::new(), bone, shade: None });
        self.pieces.len() - 1
    }

    fn shift(&mut self, by: Vec3) {
        for p in &mut self.pieces {
            p.positions.iter_mut().for_each(|v| *v += by);
        }
        self.contacts.iter_mut().for_each(|v| *v += by);
        self.paths.iter_mut().for_each(|p| p.iter_mut().for_each(|v| *v += by));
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
fn clear(body: &Body, start: Vec3, toward: Vec3, gap: f32, limit: f32) -> Vec3 {
    let mut p = start;
    let mut walked = 0.0;
    while walked < limit && body.skin(p) < gap {
        p += toward * 0.001;
        walked += 0.001;
    }
    if body.skin(p) < gap * 0.9 {
        // The ray ran on through a neighbour (an arm against the waist, the shoulder under a
        // scarf): go round it instead.
        return escape(body, start, gap);
    }
    p
}

/// Where something that is still inside the body after `clear` (the side of a band round a
/// limb that hangs against the trunk) comes out: uphill on the skin's distance, a couple of
/// millimetres at a time, to the nearest way out.
fn escape(body: &Body, mut p: Vec3, gap: f32) -> Vec3 {
    let h = 0.002;
    for _ in 0..80 {
        if body.skin(p) >= gap {
            break;
        }
        let grad = Vec3::from_array(std::array::from_fn(|k| {
            let mut e = Vec3::ZERO;
            e[k] = h;
            body.skin(p + e) - body.skin(p - e)
        }));
        let Some(dir) = grad.try_normalize() else { break };
        p += dir * 0.001;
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
    // The strap runs level round the head just above the ears, and crosses the forehead
    // diagonally to the top corner of the patch. Heights are in head heights over the chin.
    let top = (EYE_Y - 0.004) + 0.8 * 0.108 * item.size;
    let keys: [(f32, f32); 11] = [(55.0, EYE_Y), (72.0, 0.47), (95.0, 0.55), (135.0, 0.57), (180.0, 0.57), (225.0, 0.57), (265.0, 0.58), (305.0, 0.62), (335.0, 0.585), (352.0, (0.585 + top) / 2.0), (368.0, top)];
    let height_at = |deg: f32| -> f32 {
        let k = keys.windows(2).find(|w| deg <= w[1].0).unwrap_or(&keys[9..11]);
        k[0].1 + (k[1].1 - k[0].1) * smooth(k[0].0, k[1].0, deg)
    };
    const STEPS: usize = 72;
    let path: Vec<Vec3> = (0..=STEPS)
        .map(|i| {
            let deg = 55.0 + (368.0 - 55.0) * i as f32 / STEPS as f32;
            let phi = side * deg.to_radians();
            let from = vec3(body.skull.x, body.chin + height_at(deg) * h, body.skull.z);
            let surface = body.cast(from, vec3(phi.sin(), 0.0, -phi.cos()));
            let out = body.wearer.normal(surface);
            clear(body, surface + out * 0.0032, out, 0.0026, 0.01)
        })
        .collect();
    made.contacts.extend(path.iter().step_by(4).copied());
    made.paths.push(path.clone());
    let sides: Vec<Vec3> = path
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let along = path[(i + 1).min(STEPS)] - path[i.saturating_sub(1)];
            body.wearer.normal(p).cross(along).normalize_or(Vec3::Y)
        })
        .collect();
    made.piece("strap", item.accent, shape::strip(&path, &sides, &vec![0.045 * h * item.size; path.len()], 0.003), HEAD);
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
    // The cup opens toward the front; the tip leans a little that way.
    let forward = (-Vec3::Z - a * a.dot(-Vec3::Z)).normalize();
    let r = a.cross(forward).normalize();
    let profile = |t: f32| -> f32 {
        let t = t.max(0.0);
        if rabbit {
            width * (1.0 - t.powi(4)).max(0.0).sqrt() * (0.7 + 0.3 * smooth(0.0, 0.5, t)) + 0.003
        } else {
            width * (1.0 - t).powf(0.85) + 0.005
        }
    };
    // How far the back of the shell bulges behind the plane of its rim.
    let bulge = |t: f32| {
        let t = t.max(0.0);
        let deep = if rabbit { 0.55 * width * (1.0 - t * t).max(0.0).sqrt() } else { 0.6 * width * (1.0 - t).powf(0.55) };
        deep.max(0.004 + 0.3 * profile(t))
    };
    let wall = 0.0035 * item.size;
    let curl = if rabbit { 0.05 } else { 0.10 };
    // A point of the shell: along it `t`, round the cup `psi` from one rim over the back to the other.
    let surface = |t: f32, psi: f32, thick: f32| -> Vec3 {
        let (w, d) = (profile(t), bulge(t));
        let (w, d) = if thick > 0.0 { ((w - wall.min(0.4 * w)).max(0.0), (d - wall).max(0.45 * d)) } else { (w, d) };
        spot.at + a * (t * length) + forward * (curl * length * t.max(0.0) * t.max(0.0)) + r * (w * psi.sin()) - forward * (d * psi.cos())
    };
    let root = -(spot.lift + 0.016) / length;
    let rows: Vec<f32> = std::iter::once(root).chain((0..=14).map(|i| i as f32 / 14.0)).collect();
    let columns: Vec<f32> = (0..11).map(|c| (c as f32 / 5.0 - 1.0) * PI / 2.0).collect();
    let sheet = |thick: f32, ts: &[f32], cs: &[f32], push: f32| -> Vec<Vec<Vec3>> { ts.iter().map(|&t| cs.iter().map(|&c| surface(t, c, thick) + forward * push).collect()).collect() };
    // Outer face of the shell and its inner (the cup), a wall apart.
    made.piece("shell", item.color, shape::slab(&sheet(1.0, &rows, &columns, 0.0), &sheet(0.0, &rows, &columns, 0.0), false), HEAD);
    // The inner colour lies in the cup, thin, on the inside wall.
    let ts: Vec<f32> = (0..=9).map(|i| 0.07 + 0.70 * i as f32 / 9.0).collect();
    let cs: Vec<f32> = (0..7).map(|c| (c as f32 / 3.0 - 1.0) * 0.62 * PI / 2.0).collect();
    made.piece("inner", item.accent, shape::slab(&sheet(1.0, &ts, &cs, 0.0005), &sheet(1.0, &ts, &cs, 0.0017), false), HEAD);
    // A rounded base that sits into the head and takes the ear into it.
    let heart = spot.at + a * (0.004 * item.size) - forward * (0.85 * bulge(0.0)) - spot.out * (0.85 * spot.lift);
    made.piece("base", item.color, shape::lump(heart, Mat3::from_cols(r, a, forward), vec3(width * 0.85, width * 0.42, bulge(0.0) * 0.65 + wall), 0.7, 14), HEAD);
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
    let ends: [(f32, f32); 2] = if back { [(148.0, 0.36), (-156.0, 0.28)] } else { [(-34.0, 0.31), (-10.0, 0.23)] };
    for (number, (degrees, length)) in ends.into_iter().enumerate() {
        let a = degrees.to_radians();
        let (skin, out) = body.around(ring, a, -0.5 * r * a.cos());
        let width = 0.062 * item.size * body.k;
        let start = skin + out * (r * (1.5 + 0.35 * number as f32));
        let drift = vec3(if number == 0 { -0.12 } else { 0.07 }, 0.0, 0.0);
        let clearance = 0.008 + 0.009 * number as f32;
        let mut path = hang(body, start, away, drift, length * item.length * body.k, clearance);
        let n = path.len();
        // Narrower toward the end, and turned a little more along the way, as cloth hangs.
        let widths: Vec<f32> = (0..n).map(|i| width * (0.94 - 0.30 * (i as f32 / (n - 1) as f32))).collect();
        let twist_total = [0.35f32, -0.3][number];
        let twists: Vec<f32> = (0..n).map(|i| twist_total * smooth(0.05, 1.0, i as f32 / (n - 1) as f32)).collect();
        let sides = |path: &[Vec3]| -> Vec<Vec3> {
            (0..n)
                .map(|i| {
                    let along = (path[(i + 1).min(n - 1)] - path[i.saturating_sub(1)]).normalize_or(-Vec3::Y);
                    let flat = (Vec3::X - along * along.dot(Vec3::X)).normalize_or(Vec3::X);
                    glam::Quat::from_axis_angle(along, twists[i]) * flat
                })
                .collect()
        };
        // Cloth is wide: keep its edges out of the body too, turned as they are.
        let turned = sides(&path);
        for (i, p) in path.iter_mut().enumerate() {
            for edge in [-0.5, -0.25, 0.25, 0.5f32] {
                let side = turned[i] * (edge * widths[i]);
                *p = clear(body, *p + side, away, clearance * 0.6, 0.15) - side;
            }
        }
        let side = sides(&path);
        let cloth = made.piece(&format!("end{number}"), item.color, shape::strip(&path, &side, &widths, 0.008), ring.bone);
        // A stripe near the end: a band a little wider and thicker than the cloth, not a block.
        let along_path = |u: f32| -> (Vec3, Vec3, f32) {
            let f = u * (n - 1) as f32;
            let (i, t) = (f.floor() as usize, f.fract());
            let j = (i + 1).min(n - 1);
            (path[i].lerp(path[j], t), side[i].lerp(side[j], t), widths[i] + (widths[j] - widths[i]) * t)
        };
        let marks: Vec<(Vec3, Vec3, f32)> = [0.80, 0.835, 0.87, 0.905].iter().map(|&u| along_path(u)).collect();
        let band = shape::strip(&marks.iter().map(|m| m.0).collect::<Vec<_>>(), &marks.iter().map(|m| m.1).collect::<Vec<_>>(), &marks.iter().map(|m| m.2 * 1.03).collect::<Vec<_>>(), 0.0115);
        let band = made.piece(&format!("band{number}"), item.accent, band, ring.bone);
        for piece in [cloth, band] {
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
    let size = item.size;
    // The cap of the shoulder: out and up from the joint.
    let axis = vec3(side * 0.84, 0.54, 0.0).normalize();
    let across = Vec3::Z;
    // Down the outside of the arm; the way to the neck is its opposite.
    let third = axis.cross(across).normalize() * side;
    let widest = 72f32.to_radians() * size.sqrt();
    const AROUND: usize = 22;
    const ROWS: usize = 7;
    const CROWN: f32 = 0.6;
    let mut inner = Vec::new();
    let mut outer = Vec::new();
    let mut rim = Vec::new();
    for r in 0..ROWS {
        let q = r as f32 / (ROWS - 1) as f32;
        let row: Vec<(Vec3, Vec3)> = (0..AROUND)
            .map(|i| {
                let (s, c) = (i as f32 / AROUND as f32 * TAU).sin_cos();
                // Reaches furthest down the outside of the arm, and over the collarbone in
                // front of the neck, least straight up toward the neck.
                let reach = 0.82 + 0.15 * s + 0.66 * (-s).max(0.0).powf(1.2) + 0.1 * (-c).max(0.0) * (-s).max(0.0);
                let phi = widest * reach * q;
                let d = axis * phi.cos() + (across * c + third * s) * phi.sin();
                let skin = Body::exit(|p| body.skin(p), shoulder, d);
                // A dome: stands well off the cap in the middle and comes down to the skin at the edge.
                let stand = (0.003 + 0.0085 * (1.0 - q * q)) * size;
                let at = clear(body, shoulder + d * (skin + stand), d, 0.003, 0.025);
                (at, at + d * (0.0045 * size))
            })
            .collect();
        if r == ROWS - 1 {
            made.contacts.extend(row.iter().step_by(3).map(|p| p.0));
            rim = row.iter().map(|p| p.0.lerp(p.1, 0.35)).collect();
        }
        inner.push(row.iter().map(|p| p.0).collect::<Vec<_>>());
        outer.push(row.iter().map(|p| p.1).collect::<Vec<_>>());
    }
    // The edge toward the neck rests on the chest bone, so a raised arm does not push it in.
    // How much the back of the cap and the crown ride the chest depends on how the shoulder
    // moves, so both are fitted to this body: the fewest changes from the usual weights that
    // pass the pose check with room to spare.
    let arm_way = (elbow - shoulder).normalize_or(-Vec3::Y);
    let chest_share = |p: Vec3, behind: f32, crown_share: f32, neck_share: f32| -> f32 {
        let v = (p - shoulder).normalize_or(axis);
        let toward_neck = (-v.dot(third)).max(0.0);
        let angle = v.dot(axis).clamp(-1.0, 1.0).acos();
        let neck = neck_share * smooth(0.1, 0.55, toward_neck * angle / (widest * 0.55));
        // The crown of the dome is held by the chest bone as well, so it does not dive into the neck.
        let crown = crown_share * (1.0 - smooth(0.0, 0.6, angle / widest));
        // The back of the cap, which the raised arm lifts into the shoulder blade; not down the
        // outside of the arm, where the lames lie and ride the arm alone.
        let back = behind * smooth(0.01, 0.05, -(p.z - shoulder.z)) * (1.0 - smooth(0.2, 0.6, v.dot(arm_way)));
        neck.max(crown).max(back).min(1.0)
    };
    let rows = |positions: &[Vec3], behind: f32, crown: f32, neck: f32| -> Vec<[(u8, f32); 4]> {
        positions.iter().map(|&p| {
            let w = chest_share(p, behind, crown, neck);
            [(bone as u8, 1.0 - w), (CHEST as u8, w), (0, 0.0), (0, 0.0)]
        }).collect()
    };
    let dome_shape = shape::slab(&inner, &outer, true);
    let rim_shape = shape::tube(&rim, &[0.003 * size; AROUND], 6, true);
    // The rim is the dome's own edge: every ring of the tube moves as the dome's nearest vertex.
    let nearest: Vec<usize> = rim_shape.positions.iter().map(|p| {
        (0..dome_shape.positions.len()).min_by(|&a, &b| dome_shape.positions[a].distance(*p).total_cmp(&dome_shape.positions[b].distance(*p))).unwrap_or(0)
    }).collect();
    let both = |b: f32, c: f32, n: f32| -> (Vec<[(u8, f32); 4]>, Vec<[(u8, f32); 4]>) {
        let dome = rows(&dome_shape.positions, b, c, n);
        let rim = nearest.iter().map(|&k| dome[k]).collect();
        (dome, rim)
    };
    let all_positions: Vec<Vec3> = dome_shape.positions.iter().chain(&rim_shape.positions).copied().collect();
    let mut tries: Vec<(f32, f32, f32, f32)> = Vec::new();
    for b in [0.0, 0.3, 0.6, 1.0] {
        for c in [CROWN, 0.3, 0.0, 0.8, 1.0] {
            for n in [1.0, 0.6, 0.3, 0.0] {
                tries.push((b + (CROWN - c).abs() / CROWN + (1.0 - n), b, c, n));
            }
        }
    }
    tries.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The few smallest changes first; past them the fit vertex by vertex below does better.
    tries.truncate(16);
    let (mut behind, mut crown, mut neck) = (0.0f32, CROWN, 1.0f32);
    let mut best = f32::MAX;
    for &(_, b, c, n) in &tries {
        let (d, r) = both(b, c, n);
        let w: Vec<_> = d.into_iter().chain(r).collect();
        let e = super::check::worst_excess(body, &all_positions, &w);
        if e + 0.05 < best {
            (best, behind, crown, neck) = (e, b, c, n);
        }
        // Well inside what the pose check allows (10 mm).
        if e <= 8.0 {
            break;
        }
    }
    let (mut dome_w, mut rim_w) = both(behind, crown, neck);
    if best > 8.0 && item.offset == [0.0; 3] {
        // No one rule for the whole cap passes on this body: each vertex then takes the share of
        // chest that keeps it out of the body in every pose, nearest the rule's own, and the
        // shares are smoothed over a finger's width so the cap bends rather than tears.
        // The rim is fitted with the dome: it lies on the dome's edge, nearest the skin.
        // Fitted first from the usual rule, so what needs no change keeps it (the neck edge on
        // the chest bone); from the best of the tries only if that does not pass.
        let positions = &all_positions;
        let n = positions.len();
        let row = |c: f32| -> [(u8, f32); 4] { [(bone as u8, 1.0 - c), (CHEST as u8, c), (0, 0.0), (0, 0.0)] };
        const SHARES: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
        let table: Vec<Vec<f32>> = SHARES.iter().map(|&c| super::check::vertex_excess(body, positions, &vec![row(c); n])).collect();
        let fit = |start: Vec<[(u8, f32); 4]>| -> (f32, Vec<[(u8, f32); 4]>) {
            let base: Vec<f32> = start.iter().map(|w| w[1].1).collect();
            let base_excess = super::check::vertex_excess(body, positions, &start);
            let raw: Vec<f32> = (0..n)
                .map(|v| {
                    if base_excess[v] <= 6.0 {
                        return base[v];
                    }
                    let cost = |s: usize| table[s][v].max(0.0) + 4.0 * (SHARES[s] - base[v]).abs();
                    SHARES[(0..SHARES.len()).min_by(|&a, &b| cost(a).total_cmp(&cost(b))).unwrap_or(0)]
                })
                .collect();
            let reach = 0.012 * body.k;
            // Only what changed is smoothed, into what it meets: the rest keeps the rule's shares.
            let smooth: Vec<f32> = (0..n)
                .map(|v| {
                    if raw[v] == base[v] {
                        return base[v];
                    }
                    let (mut sum, mut total) = (0.0, 0.0);
                    for u in 0..n {
                        let d = positions[u].distance(positions[v]);
                        if d < reach {
                            let w = 1.0 - d / reach;
                            sum += raw[u] * w;
                            total += w;
                        }
                    }
                    sum / total
                })
                .collect();
            let smooth_w: Vec<_> = smooth.iter().map(|&c| row(c)).collect();
            let smooth_excess = super::check::vertex_excess(body, positions, &smooth_w);
            // Where smoothing lets a vertex back in, it keeps its own share.
            let fitted: Vec<_> = (0..n).map(|v| if smooth_excess[v] > 8.0 { row(raw[v]) } else { smooth_w[v] }).collect();
            (super::check::worst_excess(body, positions, &fitted), fitted)
        };
        let usual = both(0.0, CROWN, 1.0);
        let mut found = fit(usual.0.into_iter().chain(usual.1).collect());
        if found.0 > 8.0 {
            let other = fit(dome_w.iter().chain(&rim_w).copied().collect());
            if other.0 < found.0 {
                found = other;
            }
        }
        if found.0 < best {
            let dome_n = dome_w.len();
            (dome_w, rim_w) = (found.1[..dome_n].to_vec(), found.1[dome_n..].to_vec());
        }
    }
    let dome = made.piece("dome", item.color, dome_shape, bone);
    made.pieces[dome].weights = dome_w;
    let rim = made.piece("rim", item.accent, rim_shape, bone);
    made.pieces[rim].weights = rim_w;
    // Three lames below, each overlapping the one above, round the outside of the arm only.
    let down = (elbow - shoulder).normalize();
    let shade = |k: usize| item.color.map(|v| (v as f32 * (0.92 - 0.06 * k as f32)) as u8);
    // One lame, `k` down the arm from `first`: inside and outside rows.
    type Rows = (Vec<Vec<Vec3>>, Vec<Vec<Vec3>>);
    let lame = |k: usize, first: f32| -> Rows {
        let centre = shoulder + down * (first + 0.030 * k as f32 * body.k);
        let ring = Ring { centre, axis: -down, front: -Vec3::Z, bone, loft: 1, slope: false };
        let reach = [58.0f32, 50.0, 42.0][k];
        let height = 0.040 * size * body.k;
        let stand = [0.010, 0.0065, 0.0035][k] * size;
        const COLUMNS: usize = 11;
        let mut inner = Vec::new();
        let mut outer = Vec::new();
        for r in 0..4 {
            let row: Vec<(Vec3, Vec3)> = (0..COLUMNS)
                .map(|i| {
                    let u = i as f32 / (COLUMNS - 1) as f32 - 0.5;
                    let angle = side * (90.0 + u * 2.0 * reach).to_radians();
                    // The lower edge dips in the middle and the ends are shorter, like a scale.
                    let dip = 0.012 * size * body.k * (1.0 - (2.0 * u).powi(2));
                    let top = height * 0.5;
                    let bottom = -height * 0.5 - dip;
                    let along = top + (bottom - top) * (r as f32 / 3.0);
                    let (skin, out) = body.around(&ring, angle, along);
                    // The lower edge lifts away a little, as plates hang.
                    let at = clear(body, skin + out * (stand + 0.002 * (r as f32 / 3.0)), out, 0.002, 0.02);
                    (at, at + out * (0.0028 * size))
                })
                .collect();
            inner.push(row.iter().map(|p| p.0).collect::<Vec<_>>());
            outer.push(row.iter().map(|p| p.1).collect::<Vec<_>>());
        }
        (inner, outer)
    };
    // An arm held out from the side lifts the outside of the arm toward the joint's height: the
    // lames start lower down it there, so the first still hangs below the top of the shoulder.
    let mut first = 0.040 * body.k;
    let mut top = lame(0, first);
    for _ in 0..10 {
        let high = top.1.iter().flatten().map(|p| p.y).fold(f32::MIN, f32::max);
        if high < shoulder.y - 0.008 * body.k {
            break;
        }
        first += 0.004 * body.k;
        top = lame(0, first);
    }
    for k in 0..3usize {
        let (inner, outer) = if k == 0 { top.clone() } else { lame(k, first) };
        made.piece(&format!("lame{k}"), shade(k), shape::slab(&inner, &outer, false), bone);
    }
    made.at = shoulder + axis * Body::exit(|p| body.skin(p), shoulder, axis);
    made.bone = bone;
}

fn cape_clasp(body: &Body, item: &Item, made: &mut Made) {
    let radius = 0.025 * item.size * body.k;
    // The discs, the jewels and where the chain ends, with each disc moved `inward` toward the
    // middle of the chest from the collarbone.
    let build = |inward: f32| -> (Solid, Solid, Vec<Vec3>, Vec<Vec3>) {
        let mut discs = Solid::default();
        let mut jewels = Solid::default();
        let (mut ends, mut contacts) = (Vec::new(), Vec::new());
        for side in [-1.0, 1.0f32] {
            let mut spot = body.spot("collar", side).expect("collar");
            if inward > 0.0 {
                spot.at = body.cast(vec3(spot.at.x - side * inward, spot.at.y, 0.0), -Vec3::Z);
                spot.out = body.wearer.normal(spot.at);
                spot.up = (Vec3::Y - spot.out * spot.out.y).normalize_or(-Vec3::Z);
            }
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
            contacts.push(centre - n * 0.006);
            ends.push(centre);
        }
        (discs, jewels, ends, contacts)
    };
    // The chest bone does not follow the arms, and on a narrow chest the pectoral the arm draws
    // forward reaches under the collarbone: there the discs move in toward the breastbone, a
    // few millimetres at a time, until no pose takes the skin over them. An author's offset is
    // left as written, for the check to judge.
    let mut made_at = build(0.0);
    if item.offset == [0.0; 3] {
        let excess = |b: &(Solid, Solid, Vec<Vec3>, Vec<Vec3>)| {
            let positions: Vec<Vec3> = b.0.positions.iter().chain(&b.1.positions).copied().collect();
            super::check::worst_excess(body, &positions, &vec![[(CHEST as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]; positions.len()])
        };
        let mut best = excess(&made_at);
        for step in 1..=6 {
            if best <= 6.0 {
                break;
            }
            let next = build(0.004 * step as f32 * body.k);
            let e = excess(&next);
            if e < best {
                (best, made_at) = (e, next);
            }
        }
    }
    let (mut discs, jewels, ends, contacts) = made_at;
    made.contacts.extend(contacts);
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
        let ring = Ring { centre: from, axis: normal, front: -Vec3::Z, bone: CHEST, loft: 0, slope: false };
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
