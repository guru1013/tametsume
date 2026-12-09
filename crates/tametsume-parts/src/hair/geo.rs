//! The head the hair grows on, and the two shapes everything is made of: a closed sheet of
//! hair with its lower edge cut into locks, and a single closed lock.
//!
//! Geometry here is in the head's own frame: origin at the middle of the skull, +Z to the face,
//! +X to the character's left, one unit a head height (crown 0.5, chin -0.5). That frame is
//! the world's turned half round, so triangle windings carry over.

use crate::Wearer;
use glam::{Vec3, vec3};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tametsume_character::curve::{lerp, smooth, spline};

#[derive(Clone, Copy)]
pub struct Head<'a> {
    pub wearer: &'a Wearer,
    /// Head height in metres.
    pub size: f32,
    /// The middle of the skull in the world.
    pub centre: Vec3,
    /// How far anime hair stands off the skull at the crown and above the ears, head heights.
    pub puff: f32,
    /// How much further it rises over the top of the head, head heights.
    pub crown: f32,
}

impl<'a> Head<'a> {
    pub fn new(wearer: &'a Wearer) -> Head<'a> {
        let size = wearer.preset.height / wearer.preset.heads;
        // The mannequin's skull is an ellipsoid round this point.
        Head { wearer, size, centre: vec3(0.0, wearer.height() - size * 0.5, -0.004), puff: 0.0, crown: 0.0 }
    }

    pub fn world(&self, p: Vec3) -> Vec3 {
        self.centre + vec3(-p.x, p.y, -p.z) * self.size
    }

    pub fn local(&self, p: Vec3) -> Vec3 {
        let q = (p - self.centre) / self.size;
        vec3(-q.x, q.y, -q.z)
    }

    /// Distance to the skin in head units, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        self.wearer.distance(self.world(p)) / self.size
    }

    pub fn out(&self, p: Vec3) -> Vec3 {
        let n = self.wearer.normal(self.world(p));
        vec3(-n.x, n.y, -n.z)
    }

    /// The skin along the ray from the middle of the head at `theta` round from the face
    /// toward the character's left and `phi` up.
    pub fn skin(&self, theta: f32, phi: f32) -> Vec3 {
        let dir = direction(theta, phi);
        // Outside in, so that the neck and trunk below do not matter.
        let (mut inside, mut outside) = (0.0f32, 0.75);
        for _ in 0..20 {
            let mid = (inside + outside) / 2.0;
            if self.distance(dir * mid) < 0.0 { inside = mid } else { outside = mid }
        }
        dir * inside
    }

    /// The elevation at which the skin at `theta` has height `y`.
    pub fn phi_at(&self, theta: f32, y: f32) -> f32 {
        let (mut low, mut high) = (-1.1f32, FRAC_PI_2);
        for _ in 0..16 {
            let mid = (low + high) / 2.0;
            if self.skin(theta, mid).y < y { low = mid } else { high = mid }
        }
        (low + high) / 2.0
    }

    /// How much further out than the skin the body of the hair stands: nothing at the
    /// hairline and on the forehead, most over the ears and round the back, and a rise at the
    /// crown.
    pub fn stand(&self, theta: f32, y: f32) -> f32 {
        let hl = hairline(theta);
        let base = smooth(hl, hl + 0.3, y);
        let front = smooth(0.2, 1.2, theta.sin().abs().max(theta.cos().min(0.0).abs()));
        let crown = smooth(0.15, 0.45, y);
        self.puff * base * (0.3 + 0.7 * front) * (0.85 + 0.3 * crown)
    }

    /// How much further the cap rises over the top of the head, head heights: nothing below the
    /// temples, `crown` on top. The locks keep their roots under it, so nothing that hangs from
    /// the head moves: the crown is a fuller mass they come out from under.
    pub fn rise(&self, theta: f32, y: f32) -> f32 {
        let hl = hairline(theta);
        self.crown * smooth(hl, hl + 0.3, y) * smooth(0.2, 0.48, y)
    }

    /// A point `lift` off the skin, and further where the hair stands off the head.
    pub fn above(&self, theta: f32, phi: f32, lift: f32) -> (Vec3, Vec3) {
        let on = self.skin(theta, phi);
        let out = self.out(on);
        (on + out * (lift + self.stand(theta, on.y)), out)
    }

    /// Move `p` until it is `room` outside the body. Round the head it goes straight out;
    /// below the jaw it goes `toward`, so long hair slides behind or before the shoulders
    /// instead of riding up over them.
    pub fn clear(&self, mut p: Vec3, room: f32, toward: Vec3) -> Vec3 {
        // The mannequin's distance falls short of the true one far from the skin, by about half
        // at a fifth of a head: asking for more would hold thick locks away from the head.
        let room = room.min(0.05);
        for i in 0..160 {
            let short = room - self.distance(p);
            if short <= 0.0 {
                break;
            }
            let out = self.out(p);
            let low = smooth(-0.5, -0.72, p.y);
            // If sliding along `toward` does not get out, go straight out.
            let way = if i < 60 { out.lerp(toward, low * 0.85).normalize_or(out) } else { out };
            p += way * short.clamp(0.004, 0.025);
        }
        p
    }
}

pub fn direction(theta: f32, phi: f32) -> Vec3 {
    vec3(phi.cos() * theta.sin(), phi.sin(), phi.cos() * theta.cos())
}

/// Where hair starts, as a height, by angle from the face.
pub fn hairline(theta: f32) -> f32 {
    let t = (theta + PI).rem_euclid(TAU) - PI;
    spline(&[(0.0, 0.30), (0.5, 0.25), (0.9, 0.08), (1.15, -0.04), (1.38, -0.10), (1.6, -0.02), (1.95, -0.14), (2.4, -0.25), (PI, -0.28)], t.abs())
}

/// A cheap deterministic variation in -1..1, so locks are not stamped copies.
pub fn vary(index: usize, salt: f32) -> f32 {
    ((index as f32 * 12.9898 + salt * 78.233).sin() * 43758.547).fract()
}

/// How a vertex follows a spring chain: chain number, place along it in joints, how much.
#[derive(Clone, Copy)]
pub struct Follow {
    pub chain: usize,
    pub at: f32,
    pub weight: f32,
}

/// One surface of one tone.
#[derive(Default)]
pub struct Surface {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub follow: Vec<[Option<Follow>; 2]>,
}

/// A section of the hair: its lit faces and its faces in the shade tone.
#[derive(Default)]
pub struct Section {
    pub name: &'static str,
    /// Hair that hangs free, as tails do, rather than lying on the body.
    pub free: bool,
    pub lit: Surface,
    pub shade: Surface,
    /// A lighter band along the crest of each lock.
    pub light: Surface,
    /// The inner hair showing between the locks of a layered back: a step darker than the
    /// locks' own shadow, lighter than the undersides.
    pub inner: Surface,
}

#[derive(Clone, Copy)]
pub struct Vertex {
    pub at: Vec3,
    pub follow: [Option<Follow>; 2],
}

impl Vertex {
    pub fn still(at: Vec3) -> Vertex {
        Vertex { at, follow: [None; 2] }
    }
}

fn key(p: Vec3) -> [i32; 3] {
    p.to_array().map(|v| (v * 2e4).round() as i32)
}

/// Add triangles with smooth normals, leaned toward the normals of one rounded mass of hair
/// so that the toon step falls across the whole head rather than on every facet.
pub fn add(surface: &mut Surface, vertices: &[Vertex], triangles: &[[usize; 3]], soft: f32) {
    let flat = |t: &[usize; 3]| (vertices[t[1]].at - vertices[t[0]].at).cross(vertices[t[2]].at - vertices[t[0]].at);
    let kept: Vec<&[usize; 3]> = triangles.iter().filter(|t| flat(t).length_squared() > 1e-12).collect();
    let mut sums: HashMap<[i32; 3], Vec3> = HashMap::new();
    for t in &kept {
        let n = flat(t);
        for &i in t.iter() {
            *sums.entry(key(vertices[i].at)).or_default() += n;
        }
    }
    let mut placed = vec![u32::MAX; vertices.len()];
    for t in kept {
        for &i in t.iter() {
            if placed[i] == u32::MAX {
                let v = vertices[i];
                let n = sums[&key(v.at)].normalize_or(Vec3::Z);
                let mut mass = v.at;
                mass.y *= if v.at.y > 0.05 { 0.8 } else { 0.15 };
                let mass = mass.normalize_or(Vec3::Z);
                let amount = soft * smooth(-0.4, 0.3, n.dot(mass));
                placed[i] = surface.positions.len() as u32;
                surface.positions.push(v.at);
                surface.normals.push(n.lerp(mass, amount).normalize_or(mass));
                surface.follow.push(v.follow);
            }
            surface.indices.push(placed[i]);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tip {
    Pointed,
    /// Pointed, but with a rounded nose, as bangs end.
    Soft,
    Sharp,
    Round,
    Blunt,
}

impl Tip {
    pub fn of(name: &str) -> Tip {
        match name {
            "round" => Tip::Round,
            "blunt" => Tip::Blunt,
            "sharp" => Tip::Sharp,
            _ => Tip::Pointed,
        }
    }

    /// How far a lock reaches (1 its end, 0 the notch) at `f` across it, its point at `peak`.
    fn reach(self, f: f32, peak: f32) -> f32 {
        let spike = if f < peak { f / peak } else { (1.0 - f) / (1.0 - peak) }.clamp(0.0, 1.0);
        match self {
            Tip::Pointed | Tip::Sharp | Tip::Soft => spike.powf(1.3),
            Tip::Round => (f * PI).sin().max(0.0).powf(0.5),
            // Cut square, with a slit between locks.
            Tip::Blunt => smooth(0.0, 0.22, f.min(1.0 - f)),
        }
    }
}

/// The clump at `u`: its number, and where in it.
pub fn clump(u: f32, clumps: usize) -> (usize, f32) {
    let x = u * clumps as f32;
    let i = (x.floor() as usize).min(clumps - 1);
    (i, (x - i as f32).clamp(0.0, 1.0))
}

/// `clump` with locks of their own widths: lock `i` is `1 + 0.9 uneven vary(i)` wide against
/// the rest (at least a third of the mean).
fn uneven_clump(u: f32, clumps: usize, uneven: f32) -> (usize, f32) {
    let widths: Vec<f32> = (0..clumps).map(|i| (1.0 + 0.9 * uneven * vary(i, 14.0)).max(0.35)).collect();
    let total: f32 = widths.iter().sum();
    let mut start = 0.0;
    for (i, w) in widths.iter().enumerate() {
        let w = w / total;
        if u <= start + w || i == clumps - 1 {
            return (i, ((u - start) / w).clamp(0.0, 1.0));
        }
        start += w;
    }
    (clumps - 1, 1.0)
}

pub struct Sheet {
    pub clumps: usize,
    pub tip: Tip,
    /// Depth of the notches between locks, head heights.
    pub notch: f32,
    /// How far the locks swell out of the sheet.
    pub relief: f32,
    /// Depth of the shell at its thickest.
    pub depth: f32,
    /// The sheet closes on itself: no side edges.
    pub ring: bool,
    pub soft: f32,
    /// A layer under another: its outer face is the inner hair (`Section::inner`).
    pub under: bool,
    /// How uneven the hem is, 0 to 1: the locks' widths and the depth of the notches between
    /// them vary, so the scallops do not repeat.
    pub uneven: f32,
    /// Which way the shell slides to clear the shoulders.
    pub toward: Vec3,
}

/// One point of a centre line: where, and the way out from the head there.
pub type Path = Vec<(Vec3, Vec3)>;

fn length(path: &[(Vec3, Vec3)]) -> Vec<f32> {
    let mut out = vec![0.0f32];
    for w in path.windows(2) {
        out.push(out.last().unwrap() + w[0].0.distance(w[1].0));
    }
    out
}

/// The point `s` of the way along a path by length.
pub fn along(path: &[(Vec3, Vec3)], lengths: &[f32], s: f32) -> (Vec3, Vec3) {
    let want = s.clamp(0.0, 1.0) * lengths[lengths.len() - 1];
    let j = lengths.partition_point(|l| *l <= want).clamp(1, path.len() - 1);
    let t = ((want - lengths[j - 1]) / (lengths[j] - lengths[j - 1]).max(1e-6)).clamp(0.0, 1.0);
    (path[j - 1].0.lerp(path[j].0, t), path[j - 1].1.lerp(path[j].1, t).normalize_or(Vec3::Z))
}

pub fn resample(path: &[(Vec3, Vec3)], rows: usize) -> Path {
    let lengths = length(path);
    (0..=rows).map(|i| along(path, &lengths, i as f32 / rows as f32)).collect()
}

pub fn path_length(path: &[(Vec3, Vec3)]) -> f32 {
    *length(path).last().unwrap()
}

/// The columns of a sheet. `column(u, cut)` is the centre line at `u` across, 0 to 1, whose
/// end is `cut` head heights short of full length. `bind(u, s)` ties a point to springs.
#[allow(clippy::too_many_arguments)]
pub fn sheet(
    out: &mut Section,
    head: &Head,
    s: &Sheet,
    rows: usize,
    column: impl Fn(f32, f32) -> Path,
    bind: impl Fn(f32, Vec3, f32) -> [Option<Follow>; 2],
) {
    let across = (s.clumps * 4).clamp(12, 72) + 1;
    let mut outer = Vec::with_capacity(across * (rows + 1));
    let mut inner = Vec::with_capacity(across * (rows + 1));
    let mut outward = Vec::with_capacity(across * (rows + 1));
    let columns: Vec<(Path, f32, f32)> = (0..across)
        .map(|c| {
            let u = c as f32 / (across - 1) as f32;
            // Uneven: each lock of the hem gets its own width, notch depth and lean, all drawn
            // together, so the scallops do not repeat.
            let (mut which, mut f) = if s.uneven > 0.0 { uneven_clump(u, s.clumps, s.uneven) } else { clump(u, s.clumps) };
            if s.ring && which == s.clumps - 1 && f >= 1.0 {
                which = 0;
            }
            let peak = 0.5 + (0.26 + 0.16 * s.uneven) * vary(which, 11.0);
            if s.uneven > 0.0 {
                // The rounded end leans toward its peak.
                f = if f < peak { 0.5 * f / peak } else { 0.5 + 0.5 * (f - peak) / (1.0 - peak) };
            }
            let reach = s.tip.reach(f, peak);
            let uneven = if s.tip == Tip::Blunt { 0.12 } else { 0.5 };
            let notch = s.notch * (1.0 + s.uneven * 0.9 * vary(which, 13.0)).max(0.2);
            let cut = notch * (1.0 - reach) + uneven * notch * vary(which, 12.0).abs();
            // The lock a column belongs to swells in the middle and creases at its sides.
            let swell = (f * PI).sin().max(0.0).powf(0.5);
            (resample(&column(u, cut), rows), reach, swell)
        })
        .collect();
    for r in 0..=rows {
        for (c, (path, reach, swell)) in columns.iter().enumerate() {
            let u = c as f32 / (across - 1) as f32;
            let k = r as f32 / rows as f32;
            let edge = if s.ring { 1.0 } else { smooth(0.0, 0.08, u.min(1.0 - u)) };
            let (at, way) = path[r];
            let ridge = s.relief * (swell - 0.6) * smooth(0.08, 0.35, k) * (1.0 - 0.4 * smooth(0.85, 1.0, k)) * edge;
            let end = if s.tip == Tip::Blunt { smooth(1.0, 0.9, k) } else { smooth(1.0, 0.6, k) };
            let depth = s.depth * edge * smooth(0.0, 0.15, k) * end * (0.35 + 0.65 * reach);
            let at = at + way * ridge;
            let follow = bind(u, at, k);
            outer.push(Vertex { at, follow });
            let under = at - way * depth;
            let under = if depth > 1e-4 { head.clear(under, 0.02, s.toward) } else { at };
            inner.push(Vertex { at: under, follow });
            outward.push(way);
        }
    }
    let mut faces = Vec::new();
    for r in 0..rows {
        for c in 0..across - 1 {
            let i = |r: usize, c: usize| r * across + c;
            faces.push([i(r, c), i(r + 1, c), i(r + 1, c + 1)]);
            faces.push([i(r, c), i(r + 1, c + 1), i(r, c + 1)]);
        }
    }
    // Whichever way the columns were given, the outer face looks away from the head.
    let facing: f32 = faces
        .iter()
        .map(|t| (outer[t[1]].at - outer[t[0]].at).cross(outer[t[2]].at - outer[t[0]].at).dot(outward[t[0]]))
        .sum();
    let flip = |t: &[usize; 3]| [t[0], t[2], t[1]];
    let front: Vec<[usize; 3]> = if facing >= 0.0 { faces.clone() } else { faces.iter().map(flip).collect() };
    let back: Vec<[usize; 3]> = front.iter().map(flip).collect();
    add(if s.under { &mut out.inner } else { &mut out.lit }, &outer, &front, s.soft);
    add(&mut out.shade, &inner, &back, 0.0);
}

/// One node of a lock.
pub struct Node {
    pub at: Vec3,
    pub out: Vec3,
    pub width: f32,
    pub thickness: f32,
    pub follow: [Option<Follow>; 2],
}

/// A closed lock: a rounded outer side and a flat inner one.
pub fn lock(out: &mut Section, nodes: &[Node], soft: f32) {
    ring_lock(out, nodes, soft, &LOCK_RING, 4, None, GROOVE);
}

/// How far the outer side of a lock falls back toward its seams, against its width (at most
/// `GROOVE_MOST` head heights): the lock's middle stands proud and its flanks turn to the side,
/// so the shading itself draws it as a rounded body with a crease where it meets the next.
const GROOVE: f32 = 0.22;
const GROOVE_MOST: f32 = 0.05;

// (across, outward), counter-clockwise seen from the tip.
const LOCK_RING: [(f32, f32); 6] = [(0.5, 0.0), (0.27, 0.75), (-0.08, 1.0), (-0.34, 0.65), (-0.5, 0.0), (0.0, -0.4)];

/// A volume mass of hair, like a fox tail: a thick lens across, full on the outer side and
/// flatter against the head, ten sides, the inner four in the shade tone.
pub fn mass(out: &mut Section, nodes: &[Node], soft: f32) {
    ring_lock(out, nodes, soft, &MASS_RING, 6, None, GROOVE);
}

// (across, outward), counter-clockwise seen from the tip: a lens, fat outward.
const MASS_RING: [(f32, f32); 10] =
    [(0.5, 0.0), (0.42, 0.55), (0.24, 0.9), (0.0, 1.0), (-0.24, 0.9), (-0.42, 0.55), (-0.5, 0.0), (-0.3, -0.3), (0.0, -0.38), (0.3, -0.3)];

/// A lock whose vertices follow several thin chains side by side: `splits[row]` holds one
/// follow per chain, left to right across the lock, and each vertex takes the two nearest.
pub fn lock_split(out: &mut Section, nodes: &[Node], splits: &[Vec<Follow>], soft: f32) {
    ring_lock(out, nodes, soft, &LOCK_RING, 4, Some(splits), GROOVE);
}

/// A lock as thick as it is wide, like a cone: eight sides, the lower three in the shade tone.
pub fn cone(out: &mut Section, nodes: &[Node], soft: f32) {
    let ring: Vec<(f32, f32)> = (0..8).map(|k| {
        let a = std::f32::consts::TAU * k as f32 / 8.0;
        (0.5 * a.cos(), a.sin())
    }).collect();
    ring_lock(out, nodes, soft, &ring, 5, None, 0.0);
}

fn ring_lock(out: &mut Section, nodes: &[Node], soft: f32, ring: &[(f32, f32)], shade_from: usize, splits: Option<&[Vec<Follow>]>, groove: f32) {
    let sides = ring.len();
    let mut vertices = Vec::new();
    let mut across = Vec3::X;
    for (i, n) in nodes.iter().enumerate() {
        let along = (nodes[(i + 1).min(nodes.len() - 1)].at - nodes[i.saturating_sub(1)].at).normalize_or(-Vec3::Y);
        let way = (n.out - along * n.out.dot(along)).normalize_or(across.cross(along).normalize_or(Vec3::Z));
        across = way.cross(along).normalize_or(across);
        for &(a, o) in ring {
            let follow = match splits.and_then(|s| s.get(i)) {
                Some(row) if row.len() > 1 => {
                    // Across the lock, 0 to 1; the chains stand at the middles of their strips.
                    let t = (a + 0.5).clamp(0.0, 1.0) * row.len() as f32 - 0.5;
                    let left = (t.floor().max(0.0) as usize).min(row.len() - 2);
                    let mix = (t - left as f32).clamp(0.0, 1.0);
                    [Some(Follow { weight: 1.0 - mix, ..row[left] }), Some(Follow { weight: mix, ..row[left + 1] })]
                }
                _ => n.follow,
            };
            // The groove: the outer side falls back toward the seams on the mass that hangs below
            // the chin; round the head, where locks lie on the cap, it stays full.
            let fall = if o >= 0.0 { (a.abs() / 0.5).powi(2) * (groove * n.width).min(GROOVE_MOST) * smooth(-0.4, -0.65, n.at.y) } else { 0.0 };
            vertices.push(Vertex { at: n.at + across * (a * n.width) + way * (o * n.thickness - fall), follow });
        }
    }
    // Class of each face: 0 lit, 1 shade, 2 highlight band along the crest, 3 dark line along the flow.
    // The band and the line start and stop at a different place on each lock, so that they break
    // across the locks the way the shine on hair does.
    let rows = nodes.len() - 1;
    let seed = (nodes[0].at.x * 91.7 + nodes[0].at.z * 53.3 + nodes[0].at.y * 17.1).sin() * 43758.5;
    let h = |n: f32| ((seed * n).sin() * 0.5 + 0.5).fract();
    let band = (h(1.3) * 0.18 + 0.08, 0.3 + 0.4 * h(2.1));
    let line = (h(3.7) * 0.25 + 0.2, 0.35 + 0.35 * h(5.9));
    let in_band = |r: usize, (from, len): (f32, f32)| {
        let k = r as f32 / rows as f32;
        k >= from && k <= from + len
    };
    let flowing = false;
    let mut faces: Vec<([usize; 3], u8)> = Vec::new();
    for r in 0..rows {
        for k in 0..sides {
            let (a, b) = (r * sides + k, r * sides + (k + 1) % sides);
            let class = if k >= shade_from {
                1
            } else if flowing && k == 1 && in_band(r, band) {
                2
            } else if flowing && k == shade_from - 1 && in_band(r, line) {
                3
            } else {
                0
            };
            faces.push(([a, a + sides, b + sides], class));
            faces.push(([a, b + sides, b], class));
        }
    }
    let last = (nodes.len() - 1) * sides;
    for k in 1..sides - 1 {
        faces.push(([0, k, k + 1], 1));
        faces.push(([last, last + k + 1, last + k], 0));
    }
    let volume: f32 = faces.iter().map(|(t, _)| vertices[t[0]].at.dot(vertices[t[1]].at.cross(vertices[t[2]].at))).sum();
    if volume < 0.0 {
        for f in &mut faces {
            f.0.swap(1, 2);
        }
    }
    let pick = |classes: [u8; 2]| faces.iter().filter(|f| classes.contains(&f.1)).map(|f| f.0).collect::<Vec<_>>();
    add(&mut out.lit, &vertices, &pick([0, 0]), soft);
    add(&mut out.shade, &vertices, &pick([1, 3]), soft);
    add(&mut out.light, &vertices, &pick([2, 2]), soft);
    if shade_from < sides && rows >= 8 {
        // The shine: a ribbon on the crest that is narrow at both ends, starting and stopping
        // at a different place on each lock. And a fine dark line along the flow beside it.
        strip(&mut out.light, nodes, band, 0.045 + 0.03 * h(7.3), -0.08 + 0.18 * (h(4.1) - 0.5), 0.006);
        strip(&mut out.shade, nodes, line, 0.04, -0.34, 0.004);
    }
}

/// A thin ribbon laid on the surface of a lock along the rows `(from, length)` (fractions of
/// the lock), `across` its width from the middle, `half` as wide as the lock at fullest and
/// pointed at both ends.
fn strip(out: &mut Surface, nodes: &[Node], (from, length): (f32, f32), half: f32, across: f32, lift: f32) {
    let rows = nodes.len() - 1;
    let (first, last) = ((from * rows as f32) as usize, (((from + length) * rows as f32) as usize).min(rows));
    if last < first + 3 {
        return;
    }
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut side = Vec3::X;
    for r in first..=last {
        let n = &nodes[r];
        let i = r;
        let along = (nodes[(i + 1).min(rows)].at - nodes[i.saturating_sub(1)].at).normalize_or(-Vec3::Y);
        let way = (n.out - along * n.out.dot(along)).normalize_or(side.cross(along).normalize_or(Vec3::Z));
        side = way.cross(along).normalize_or(side);
        let t = (r - first) as f32 / (last - first) as f32;
        let w = half * n.width * (std::f32::consts::PI * t).sin().powf(0.7);
        // The crest of the lens ring lies at (-0.08, 1.0) of (width, thickness); the lower flank at (-0.34, 0.65).
        let o = if across < -0.2 { 0.68 } else { 1.0 };
        let mid = n.at + side * (across * n.width) + way * (o * n.thickness + lift);
        vertices.push(Vertex { at: mid - side * w, follow: n.follow });
        vertices.push(Vertex { at: mid + side * w, follow: n.follow });
    }
    for r in 0..last - first {
        let a = r * 2;
        let (p, q, u, v) = (a, a + 1, a + 2, a + 3);
        triangles.push([p, u, q]);
        triangles.push([q, u, v]);
    }
    // Face the way the lock faces.
    let out_dir = nodes[(first + last) / 2].out;
    for t in &mut triangles {
        let [a, b, c] = t.map(|k| vertices[k].at);
        if (b - a).cross(c - a).dot(out_dir) < 0.0 {
            t.swap(1, 2);
        }
    }
    add(out, &vertices, &triangles, 0.35);
}

/// The width of a lock along itself, 1 at its fullest.
pub fn taper(s: f32, tip: Tip) -> f32 {
    let root = lerp(0.55, 1.0, smooth(0.0, 0.25, s));
    root * match tip {
        Tip::Pointed | Tip::Sharp | Tip::Soft => (1.0 - smooth(0.35, 1.0, s).powf(1.4)).max(0.0),
        Tip::Round => (1.0 - smooth(0.6, 1.0, s).powi(3)).max(0.0).sqrt(),
        Tip::Blunt => 1.0 - 0.15 * smooth(0.5, 1.0, s),
    }
}
