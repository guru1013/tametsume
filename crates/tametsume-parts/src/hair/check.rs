//! What can be measured on the finished hair. Every check reads the mesh and the mannequin
//! only, never the settings that made it.

use super::geo::{Head, direction, hairline};
use crate::{Issue, Part, Piece, Wearer};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, TAU};

/// The face the mannequin does not have, in head heights from the middle of the skull.
pub const EYE_X: f32 = 0.16;
pub const EYE_Y: f32 = -0.08;
pub const EYE_HALF: (f32, f32) = (0.085, 0.065);
/// Nose, mouth and the cheeks beside them: half width, bottom, top.
pub const MOUTH: (f32, f32, f32) = (0.17, -0.40, -0.17);

const EYE_LIMIT: f32 = 0.25;
/// With the eyes drawn over the fringe, the share of an eye that may lie behind it.
const EYE_OVER_LIMIT: f32 = 0.6;
const FACE_LIMIT: f32 = 0.08;
const SCALP_LIMIT: f32 = 0.004;
const SKIN_METRES: f32 = 0.003;
const GAP_LIMIT: f32 = 0.03;
pub const SHAPE_LEAST: usize = 8;
const SHELF_LIMIT: f32 = 0.05;
/// A fringe passes when it covers this share of what it was asked to.
const COVER_SHARE: f32 = 0.7;

type Triangle = [Vec3; 3];

/// Triangles in the head's frame, with the piece each came from.
pub struct Mesh {
    pub triangles: Vec<Triangle>,
    piece: Vec<usize>,
}

impl Mesh {
    pub fn new(head: &Head, pieces: &[Piece]) -> Mesh {
        let mut mesh = Mesh { triangles: Vec::new(), piece: Vec::new() };
        for (i, p) in pieces.iter().enumerate() {
            for t in p.indices.chunks_exact(3) {
                if t.iter().all(|&v| (v as usize) < p.positions.len()) {
                    mesh.triangles.push([0, 1, 2].map(|k| head.local(p.positions[t[k] as usize])));
                    mesh.piece.push(i);
                }
            }
        }
        mesh
    }
}

/// An orthographic depth picture: the nearest (largest) depth in each cell.
pub struct Raster {
    pub low: (f32, f32),
    pub cell: f32,
    pub width: usize,
    pub height: usize,
    pub depth: Vec<f32>,
}

impl Raster {
    pub fn new(low: (f32, f32), high: (f32, f32), cell: f32) -> Raster {
        let width = ((high.0 - low.0) / cell).ceil() as usize;
        let height = ((high.1 - low.1) / cell).ceil() as usize;
        Raster { low, cell, width, height, depth: vec![f32::NEG_INFINITY; width * height] }
    }

    fn centre(&self, x: usize, y: usize) -> (f32, f32) {
        (self.low.0 + (x as f32 + 0.5) * self.cell, self.low.1 + (y as f32 + 0.5) * self.cell)
    }

    /// `t` is (across, up, toward the eye).
    pub fn draw(&mut self, t: Triangle) {
        let area = (t[1].x - t[0].x) * (t[2].y - t[0].y) - (t[1].y - t[0].y) * (t[2].x - t[0].x);
        if area.abs() < 1e-12 {
            return;
        }
        let low = t[0].min(t[1]).min(t[2]);
        let high = t[0].max(t[1]).max(t[2]);
        let from = |v: f32, low: f32| ((v - low) / self.cell - 0.5).ceil().max(0.0) as usize;
        let to = |v: f32, low: f32, n: usize| (((v - low) / self.cell - 0.5).floor() + 1.0).clamp(0.0, n as f32) as usize;
        for y in from(low.y, self.low.1)..to(high.y, self.low.1, self.height) {
            for x in from(low.x, self.low.0)..to(high.x, self.low.0, self.width) {
                let (px, py) = self.centre(x, y);
                let side = |a: Vec3, b: Vec3| ((b.x - a.x) * (py - a.y) - (b.y - a.y) * (px - a.x)) / area;
                let w = [side(t[1], t[2]), side(t[2], t[0]), side(t[0], t[1])];
                if w.iter().all(|&w| w >= -1e-4) {
                    let z = w[0] * t[0].z + w[1] * t[1].z + w[2] * t[2].z;
                    let slot = &mut self.depth[y * self.width + x];
                    *slot = slot.max(z);
                }
            }
        }
    }
}

/// The share of each face window hidden from the front: left eye, right eye, nose and mouth.
fn face_cover(head: &Head, mesh: &Mesh) -> [f32; 3] {
    let mut hair = Raster::new((-0.4, -0.5), (0.4, 0.1), 0.008);
    mesh.triangles.iter().for_each(|&t| hair.draw(t));
    let mut hidden = [0usize; 3];
    let mut all = [0usize; 3];
    for y in 0..hair.height {
        for x in 0..hair.width {
            let (px, py) = hair.centre(x, y);
            let eye = (px.abs() - EYE_X).abs() <= EYE_HALF.0 && (py - EYE_Y).abs() <= EYE_HALF.1;
            let window = if eye { if px > 0.0 { 0 } else { 1 } } else if px.abs() <= MOUTH.0 && (MOUTH.1..=MOUTH.2).contains(&py) { 2 } else { continue };
            all[window] += 1;
            let z = hair.depth[y * hair.width + x];
            if z == f32::NEG_INFINITY {
                continue;
            }
            // In front of the skin, or sunk no deeper than a lash.
            let (mut inside, mut outside) = (0.0f32, 0.75);
            for _ in 0..16 {
                let mid = (inside + outside) / 2.0;
                if head.distance(vec3(px, py, mid)) < 0.0 { inside = mid } else { outside = mid }
            }
            if z > inside - 0.02 {
                hidden[window] += 1;
            }
        }
    }
    std::array::from_fn(|i| hidden[i] as f32 / all[i].max(1) as f32)
}

/// How deep in metres hair goes into the head and into the body below it, and where.
fn penetration(head: &Head, pieces: &[Piece]) -> [(f32, Vec3, usize); 2] {
    let neck = head.centre.y - head.size * 0.5;
    let mut worst = [(0.0f32, Vec3::ZERO, 0usize); 2];
    let mut seen: HashMap<[i32; 3], f32> = HashMap::new();
    for (i, p) in pieces.iter().enumerate() {
        for t in p.indices.chunks_exact(3) {
            if t.iter().any(|&v| v as usize >= p.positions.len()) {
                continue;
            }
            let [a, b, c] = [0, 1, 2].map(|k| p.positions[t[k] as usize]);
            for q in [a, b, c, (a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0, (a + b + c) / 3.0] {
                let d = *seen.entry(q.to_array().map(|v| (v * 1e4).round() as i32)).or_insert_with(|| head.wearer.distance(q));
                let slot = &mut worst[usize::from(q.y < neck)];
                if -d > slot.0 {
                    *slot = (-d, q, i);
                }
            }
        }
    }
    worst
}

fn ray_hits(origin: Vec3, dir: Vec3, reach: f32, t: &Triangle) -> bool {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return false;
    }
    let s = origin - t[0];
    let u = s.dot(p) / det;
    let q = s.cross(e1);
    let v = dir.dot(q) / det;
    let d = e2.dot(q) / det;
    u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 && d >= 0.0 && d <= reach
}

/// The share of the scalp with no hair over it, and one bare place.
fn bare_scalp(head: &Head, mesh: &Mesh) -> (f32, Option<Vec3>) {
    const REACH: f32 = 0.35;
    let bounds: Vec<(Vec3, f32)> = mesh
        .triangles
        .iter()
        .map(|t| {
            let c = (t[0] + t[1] + t[2]) / 3.0;
            (c, t.iter().map(|p| p.distance(c)).fold(0.0, f32::max))
        })
        .collect();
    let (mut bare, mut all, mut first) = (0.0f32, 0.0f32, None);
    for i in 0..72 {
        let theta = TAU * (i as f32 + 0.37) / 72.0;
        let from = head.phi_at(theta, hairline(theta) + 0.035);
        let rows = ((FRAC_PI_2 - from) / 0.07).ceil().max(1.0) as usize;
        for r in 0..rows {
            let phi = from + (FRAC_PI_2 - from) * (r as f32 + 0.5) / rows as f32;
            let on = head.skin(theta, phi);
            let out = head.out(on);
            // The area this sample stands for.
            let weight = phi.cos() * (FRAC_PI_2 - from) / rows as f32;
            all += weight;
            let origin = on - out * 0.004;
            let covered = mesh.triangles.iter().zip(&bounds).any(|(t, (c, radius))| {
                let along = (*c - origin).dot(out).clamp(0.0, REACH);
                (*c - origin - out * along).length_squared() <= radius * radius && ray_hits(origin, out, REACH, t)
            });
            if !covered {
                bare += weight;
                first = first.or(Some(direction(theta, phi)));
            }
        }
    }
    (bare / all, first)
}

fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let ab = b - a;
    p.distance(a + ab * ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0))
}

fn triangle_distance(p: Vec3, t: &Triangle) -> f32 {
    let n = (t[1] - t[0]).cross(t[2] - t[0]);
    if n.length_squared() > 1e-12 {
        let n = n.normalize();
        let q = p - n * (p - t[0]).dot(n);
        if (0..3).all(|i| (t[(i + 1) % 3] - t[i]).cross(q - t[i]).dot(n) >= 0.0) {
            return (p - q).length();
        }
    }
    (0..3).map(|i| segment_distance(p, t[i], t[(i + 1) % 3])).fold(f32::MAX, f32::min)
}

fn root(of: &mut [usize], mut i: usize) -> usize {
    while of[i] != i {
        of[i] = of[of[i]];
        i = of[i];
    }
    i
}

/// Clumps not joined to the head, directly or through other clumps: how many, and where one
/// is.
fn detached(head: &Head, mesh: &Mesh) -> (usize, usize, Option<Vec3>) {
    // How near two clumps must come to count as joined, and a clump to the scalp.
    const JOIN: f32 = 0.028;
    const ROOT: f32 = 0.065;
    let mut ids: HashMap<[i32; 3], usize> = HashMap::new();
    let mut of: Vec<usize> = Vec::new();
    let corners: Vec<[usize; 3]> = mesh
        .triangles
        .iter()
        .map(|t| {
            t.map(|p| {
                *ids.entry(p.to_array().map(|v| (v * 2e3).round() as i32)).or_insert_with(|| {
                    of.push(of.len());
                    of.len() - 1
                })
            })
        })
        .collect();
    let join = |of: &mut Vec<usize>, a: usize, b: usize| {
        let (a, b) = (root(of, a), root(of, b));
        if a != b {
            of[a] = b;
        }
    };
    for c in &corners {
        join(&mut of, c[0], c[1]);
        join(&mut of, c[0], c[2]);
    }
    let clumps: Vec<usize> = {
        let mut all: Vec<usize> = corners.iter().map(|c| root(&mut of, c[0])).collect();
        all.sort();
        all.dedup();
        all
    };
    const CELL: f32 = 0.08;
    let cell = |p: Vec3| p.to_array().map(|v| (v / CELL).floor() as i32);
    let mut grid: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, t) in mesh.triangles.iter().enumerate() {
        let (low, high) = (cell(t[0].min(t[1]).min(t[2]) - JOIN), cell(t[0].max(t[1]).max(t[2]) + JOIN));
        for x in low[0]..=high[0] {
            for y in low[1]..=high[1] {
                for z in low[2]..=high[2] {
                    grid.entry([x, y, z]).or_default().push(i);
                }
            }
        }
    }
    for (t, c) in mesh.triangles.iter().zip(&corners) {
        let mine = root(&mut of, c[0]);
        let [a, b, d] = *t;
        for q in [a, b, d, (a + b) / 2.0, (b + d) / 2.0, (d + a) / 2.0, (a + b + d) / 3.0] {
            for &other in grid.get(&cell(q)).into_iter().flatten() {
                let theirs = root(&mut of, corners[other][0]);
                let now = root(&mut of, mine);
                if theirs != now && triangle_distance(q, &mesh.triangles[other]) <= JOIN {
                    join(&mut of, now, theirs);
                }
            }
        }
    }
    let mut held: Vec<bool> = vec![false; of.len()];
    for (t, c) in mesh.triangles.iter().zip(&corners) {
        let group = root(&mut of, c[0]);
        if held[group] {
            continue;
        }
        for &p in t {
            let theta = p.x.atan2(p.z);
            if p.y > hairline(theta) - 0.05 && head.distance(p) <= ROOT {
                held[group] = true;
            }
        }
    }
    let loose: Vec<usize> = clumps.iter().copied().filter(|&c| !held[root(&mut of, c)]).collect();
    let place = loose.first().and_then(|&l| corners.iter().position(|c| root(&mut of, c[0]) == root(&mut of, l))).map(|i| mesh.triangles[i][0]);
    (loose.len(), clumps.len(), place)
}

/// The share of slits in the hanging back hair, seen from behind.
fn back_gap(mesh: &Mesh, pieces: &[Piece]) -> f32 {
    let (mut all, mut back) = (Raster::new((-1.2, -3.2), (1.2, 0.1), 0.02), Raster::new((-1.2, -3.2), (1.2, 0.1), 0.02));
    let mut bottom = f32::MAX;
    for (t, &i) in mesh.triangles.iter().zip(&mesh.piece) {
        let seen = t.map(|p| vec3(-p.x, p.y, -p.z));
        all.draw(seen);
        if matches!(pieces[i].name.as_str(), "back" | "back_shade" | "back_inner_shade") {
            back.draw(seen);
            bottom = t.iter().map(|p| p.y).fold(bottom, f32::min);
        }
    }
    let (mut holes, mut span) = (0usize, 0usize);
    for y in 0..back.height {
        // Between the nape and the lock ends.
        let at = back.centre(0, y).1;
        if at > -0.2 || at < bottom + 0.3 {
            continue;
        }
        let covered = |r: &Raster, x: usize| r.depth[y * r.width + x] != f32::NEG_INFINITY;
        let (Some(first), Some(last)) = ((0..back.width).find(|&x| covered(&back, x)), (0..back.width).rfind(|&x| covered(&back, x))) else { continue };
        span += last - first + 1;
        holes += (first..=last).filter(|&x| !covered(&all, x)).count();
    }
    holes as f32 / span.max(1) as f32
}


/// The lower edge of the hair as it crosses the forehead and, seen from behind, the hem: for
/// each column the height where the hair stops. Columns are `(x, height)`.
fn hem(columns: impl Iterator<Item = (f32, f32)>) -> Vec<(f32, f32)> {
    columns.collect()
}

/// Teeth in a lower edge: how many, how even in spacing and in depth.
pub struct Teeth {
    pub count: usize,
    pub spacing_cv: f32,
    pub depth_cv: f32,
}

pub fn teeth(profile: &[(f32, f32)], least: f32) -> Teeth {
    // A zigzag: a turn counts once the line has moved `least` away from its last extreme.
    let mut lows: Vec<(f32, f32)> = Vec::new();
    let mut highs: Vec<f32> = Vec::new();
    let Some(&(x0, h0)) = profile.first() else { return Teeth { count: 0, spacing_cv: 1.0, depth_cv: 1.0 } };
    let (mut at, mut value, mut going_down) = ((x0, h0), h0, true);
    let mut last_high = h0;
    for &(x, h) in &profile[1..] {
        if going_down {
            if h < value {
                (at, value) = ((x, h), h);
            } else if h > value + least {
                lows.push((at.0, last_high - value));
                (at, value, going_down) = ((x, h), h, false);
            }
        } else if h > value {
            (at, value) = ((x, h), h);
        } else if h < value - least {
            last_high = value;
            highs.push(value);
            (at, value, going_down) = ((x, h), h, true);
        }
    }
    // The ends are not teeth, and a first low has no high before it.
    lows.retain(|l| l.1 >= least);
    let _ = highs;
    let cv = |v: &[f32]| {
        if v.len() < 2 {
            return 1.0;
        }
        let mean = v.iter().sum::<f32>() / v.len() as f32;
        (v.iter().map(|a| (a - mean).powi(2)).sum::<f32>() / v.len() as f32).sqrt() / mean.max(1e-6)
    };
    let gaps: Vec<f32> = lows.windows(2).map(|w| w[1].0 - w[0].0).collect();
    let depths: Vec<f32> = lows.iter().map(|l| l.1).collect();
    Teeth { count: lows.len(), spacing_cv: cv(&gaps), depth_cv: cv(&depths) }
}

/// Many small teeth of one size, whatever they are called.
pub fn sawtooth(t: &Teeth) -> bool {
    t.count >= 3 && t.spacing_cv < 0.35 && t.depth_cv < 0.5
}

/// Sharp inverted V points along a lower edge: tips that stand at least 0.03 below both
/// neighbouring peaks and whose sides meet in under 80 degrees. Returns how many there are.
pub fn sharp_tips(profile: &[(f32, f32)]) -> usize {
    const WINDOW: usize = 16;
    const STEP: f32 = 0.008;
    let h: Vec<f32> = profile.iter().map(|p| p.1).collect();
    let mut count = 0;
    let mut last = None::<usize>;
    for i in 0..h.len() {
        let (a, b) = (i.saturating_sub(WINDOW), (i + WINDOW).min(h.len() - 1));
        // The first and last samples are where the profile is cut off at the side of the
        // face, not a tip beside this one: a point there one pixel lower does not hide it.
        let edge = |j: usize| j < 2 || j + 2 >= h.len();
        if (a..=b).any(|j| h[j] < h[i] && !edge(j)) || edge(i) {
            continue;
        }
        // Several equal minima in a row are one tip.
        if last.is_some_and(|l| i - l < 4) {
            last = Some(i);
            continue;
        }
        last = Some(i);
        let left = h[a..=i].iter().cloned().fold(f32::MIN, f32::max);
        let right = h[i..=b].iter().cloned().fold(f32::MIN, f32::max);
        let depth = left.min(right) - h[i];
        if depth < 0.03 {
            continue;
        }
        let half = h[i] + depth / 2.0;
        let l = (a..i).rev().find(|&j| h[j] >= half).map_or(WINDOW, |j| i - j);
        let r = (i..=b).find(|&j| h[j] >= half).map_or(WINDOW, |j| j - i);
        let width = (l + r) as f32 * STEP;
        if 2.0 * (width / depth).atan() < 80f32.to_radians() {
            count += 1;
        }
    }
    count
}

/// The forehead edge of the bangs seen from the front.
pub fn bangs_hem(head: &Head, mesh: &Mesh) -> Vec<(f32, f32)> {
    let mut hair = Raster::new((-0.4, -0.5), (0.4, 0.5), 0.008);
    mesh.triangles.iter().for_each(|&t| hair.draw(t));
    let hidden = |x: usize, y: usize| {
        let z = hair.depth[y * hair.width + x];
        if z == f32::NEG_INFINITY {
            return true;
        }
        let (px, py) = hair.centre(x, y);
        let (mut inside, mut outside) = (0.0f32, 0.75);
        for _ in 0..14 {
            let mid = (inside + outside) / 2.0;
            if head.distance(vec3(px, py, mid)) < 0.0 { inside = mid } else { outside = mid }
        }
        z <= inside - 0.02
    };
    let top = ((0.36 + 0.5) / 0.008) as usize;
    let low = ((-0.12 + 0.5) / 0.008) as usize;
    hem((0..hair.width).filter_map(|x| {
        let px = hair.centre(x, 0).0;
        if px.abs() > 0.26 {
            return None;
        }
        // Up from the brow to the first hair in front of the skin.
        let y = (low..top).find(|&y| !hidden(x, y))?;
        Some((px, hair.centre(x, y).1))
    }))
}

/// The hem of the hanging back hair seen from behind.
fn back_hem(mesh: &Mesh, pieces: &[Piece]) -> Vec<(f32, f32)> {
    let mut back = Raster::new((-1.2, -3.2), (1.2, 0.5), 0.01);
    let mut bottom = f32::MAX;
    for (t, &i) in mesh.triangles.iter().zip(&mesh.piece) {
        if matches!(pieces[i].name.as_str(), "back" | "back_shade" | "back_inner_shade") {
            back.draw(t.map(|p| vec3(-p.x, p.y, -p.z)));
            bottom = t.iter().map(|p| p.y).fold(bottom, f32::min);
        }
    }
    if bottom > -0.75 {
        return Vec::new();
    }
    (0..back.width)
        .filter_map(|x| {
            let lowest = (0..back.height).find(|&y| back.depth[y * back.width + x] != f32::NEG_INFINITY)?;
            Some((back.centre(x, 0).0, back.centre(0, lowest).1))
        })
        .collect()
}

/// Grow (`grow`) or shrink a mask by a disc of two pixels.
fn spread(mask: &[bool], width: usize, grow: bool) -> Vec<bool> {
    let height = mask.len() / width;
    (0..mask.len())
        .map(|i| {
            let (x, y) = ((i % width) as isize, (i / width) as isize);
            let mut near = (-2isize..=2).flat_map(|dy| (-2isize..=2).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx * dx + dy * dy <= 2);
            let at = |(dx, dy): (isize, isize)| {
                let (x, y) = (x + dx, y + dy);
                x >= 0 && y >= 0 && x < width as isize && y < height as isize && mask[y as usize * width + x as usize]
            };
            if grow { near.any(at) } else { near.all(at) }
        })
        .collect()
}

/// Pieces of at least `least` pixels, corners counting as joined.
fn blobs(mask: &[bool], width: usize, least: usize) -> usize {
    let height = mask.len() / width;
    let mut seen = vec![false; mask.len()];
    let mut count = 0;
    for start in 0..mask.len() {
        if !mask[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut queue = vec![start];
        let mut size = 0;
        while let Some(i) = queue.pop() {
            size += 1;
            let (x, y) = ((i % width) as isize, (i / width) as isize);
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (x, y) = (x + dx, y + dy);
                if x < 0 || y < 0 || x >= width as isize || y >= height as isize {
                    continue;
                }
                let j = y as usize * width + x as usize;
                if mask[j] && !seen[j] {
                    seen[j] = true;
                    queue.push(j);
                }
            }
        }
        count += usize::from(size >= least);
    }
    count
}

/// Notches and points in the outline of the visible hair at game size (a head 28 pixels
/// tall), counted from the front, three-quarter, side and back.
fn shapes(head: &Head, mesh: &Mesh) -> [usize; 4] {
    [0.0f32, 40.0, 90.0, 180.0].map(|yaw| {
        let (sin, cos) = yaw.to_radians().sin_cos();
        // Turn the camera toward the character's left.
        let seen = |p: Vec3| vec3(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos);
        let toward = vec3(sin, 0.0, cos);
        let mut r = Raster::new((-1.3, -3.2), (1.3, 1.4), 1.0 / 28.0);
        mesh.triangles.iter().for_each(|t| r.draw(t.map(seen)));
        let mask: Vec<bool> = (0..r.depth.len())
            .map(|i| {
                let z = r.depth[i];
                if z == f32::NEG_INFINITY {
                    return false;
                }
                // Hidden if the head or body stands in front of it.
                let (x, y) = r.centre(i % r.width, i / r.width);
                let at = vec3(x * cos + z * sin, y, -x * sin + z * cos);
                let mut t = 0.012;
                while t < 1.2 {
                    let d = head.distance(at + toward * t);
                    if d < 0.0 {
                        return false;
                    }
                    t += d.max(0.025);
                }
                true
            })
            .collect();
        let closed = spread(&spread(&mask, r.width, true), r.width, false);
        let opened = spread(&spread(&mask, r.width, false), r.width, true);
        let notches: Vec<bool> = mask.iter().zip(&closed).map(|(&m, &c)| c && !m).collect();
        let points: Vec<bool> = mask.iter().zip(&opened).map(|(&m, &o)| m && !o).collect();
        blobs(&notches, r.width, 3) + blobs(&points, r.width, 3)
    })
}

/// Vertices hanging below the jaw that follow no spring, and all that hang there.
fn rigid(head: &Head, pieces: &[Piece], springs: &Value) -> (usize, usize) {
    let (mut still, mut all) = (0, 0);
    for p in pieces {
        let bound: std::collections::HashSet<u64> = springs["vertices"][&p.name].as_array().into_iter().flatten().filter_map(|r| r[0].as_u64()).collect();
        for (v, &at) in p.positions.iter().enumerate() {
            if head.local(at).y < -0.7 {
                all += 1;
                still += usize::from(!bound.contains(&(v as u64)));
            }
        }
    }
    (still, all)
}

fn bad_springs(head: &Head, pieces: &[Piece], springs: &Value) -> Vec<String> {
    let mut faults = Vec::new();
    let chains = springs["chains"].as_array().cloned().unwrap_or_default();
    let mut used = vec![false; chains.len()];
    for (name, rows) in springs["vertices"].as_object().into_iter().flatten() {
        let count = pieces.iter().find(|p| &p.name == name).map_or(0, |p| p.positions.len());
        for row in rows.as_array().into_iter().flatten() {
            let (v, c, at) = (row[0].as_u64().unwrap_or(u64::MAX), row[1].as_u64().unwrap_or(u64::MAX), row[2].as_f64().unwrap_or(-1.0));
            let joints = chains.get(c as usize).and_then(|c| c["joints"].as_array()).map_or(0, Vec::len);
            if v >= count as u64 || joints == 0 || !(0.0..=(joints - 1) as f64 + 1e-3).contains(&at) {
                faults.push(format!("a vertex of `{name}` is bound to a vertex or joint that does not exist"));
                break;
            }
            used[c as usize] = true;
        }
    }
    for (i, chain) in chains.iter().enumerate() {
        let name = chain["name"].as_str().unwrap_or("?");
        let joints: Vec<Vec3> = chain["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|j| Vec3::from_array(std::array::from_fn(|k| j[k].as_f64().unwrap_or(f64::NAN) as f32)))
            .collect();
        if joints.len() < 2 {
            faults.push(format!("chain `{name}` has fewer than two joints"));
        } else if joints.iter().any(|&j| !(head.wearer.distance(j) > -SKIN_METRES)) {
            faults.push(format!("chain `{name}` has a joint inside the body"));
        } else if !used[i] {
            faults.push(format!("chain `{name}` moves no vertex"));
        }
    }
    faults
}

/// How far the hair stands off the skull: outline width over the skull's at three rows
/// above the ears, outline depth behind the head over the skull's, and the rise at the crown
/// (head heights). Measured from the mesh and the skin of the mannequin.
pub fn stand_off(head: &Head, mesh: &Mesh) -> (f32, f32, f32) {
    use std::f32::consts::FRAC_PI_2;
    let rows = [0.1f32, 0.2, 0.3];
    let (mut wide, mut deep) = (0.0, 0.0);
    for y in rows {
        let skull_x = [FRAC_PI_2, -FRAC_PI_2].iter().map(|&t| head.skin(t, head.phi_at(t, y)).x.abs()).fold(0.01f32, f32::max);
        let skull_z = head.skin(std::f32::consts::PI, head.phi_at(std::f32::consts::PI, y)).z.abs().max(0.01);
        let (mut hx, mut hz) = (0.0f32, 0.0f32);
        for v in mesh.triangles.iter().flatten().filter(|v| (v.y - y).abs() < 0.04) {
            hx = hx.max(v.x.abs());
            if v.z < 0.0 { hz = hz.max(-v.z) }
        }
        wide += hx / skull_x / rows.len() as f32;
        deep += hz / skull_z / rows.len() as f32;
    }
    let top = head.skin(0.0, FRAC_PI_2).y;
    let rise = mesh.triangles.iter().flatten().filter(|v| v.x.abs() < 0.15 && v.z.abs() < 0.2).map(|v| v.y).fold(top, f32::max) - top;
    (wide, deep, rise)
}

/// Area (head heights squared) of hair surface that faces nearly straight up at shoulder
/// height beside the neck in the back and side hair: a shelf, where hair should fall. Tails
/// that rest on the shoulders are not counted.
pub fn shelf(mesh: &Mesh, pieces: &[Piece]) -> f32 {
    mesh.triangles
        .iter()
        .zip(&mesh.piece)
        .filter(|(_, p)| pieces[**p].name.starts_with("back") || pieces[**p].name.starts_with("sides"))
        .map(|(t, _)| t)
        .filter(|t| t.iter().all(|v| v.y < -0.45 && v.y > -1.3 && v.x.abs() > 0.3))
        .map(|t| {
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            (n.length() / 2.0, n.normalize_or_zero().y.abs())
        })
        .filter(|&(_, up)| up > 0.8)
        .map(|(area, _)| area)
        .sum()
}

/// How much of the forehead the fringe reaches down to `target` (a height): the share of
/// columns whose lowest hair is at or below it, with some slack, and the number of columns.
pub fn forehead_cover(hem: &[(f32, f32)], target: f32) -> (f32, usize) {
    let inner: Vec<&(f32, f32)> = hem.iter().filter(|p| p.0.abs() < 0.22).collect();
    let covered = inner.iter().filter(|p| p.1 <= target + 0.13).count();
    // Columns with no hair in front of the skin at all count as bare.
    let width = (0.44 / 0.008) as usize;
    (covered as f32 / width as f32, inner.len().max(1))
}

pub fn run(part: &mut Part, wearer: &Wearer, budget: usize) {
    let over_eyes = part.meta["over_eyes"].as_bool().unwrap_or(false);
    let head = Head::new(wearer);
    let mesh = Mesh::new(&head, &part.pieces);
    let mut issues = Vec::new();
    let mut fail = |level, code, message: String| issues.push(Issue { level, code, message });
    let spot = |p: Vec3| format!("{:.2} head heights {}, {:.2} {}, {:.2} {}", p.y.abs(), if p.y > 0.0 { "above the middle of the head" } else { "below it" }, p.x.abs(), if p.x > 0.0 { "to the left" } else { "to the right" }, p.z.abs(), if p.z > 0.0 { "forward" } else { "back" });

    let triangles = mesh.triangles.len();
    if triangles > budget {
        fail("error", "too_many_triangles", format!("{triangles} triangles, over the budget of {budget}: use fewer clumps, spikes or shorter hair"));
    }
    let sunk = penetration(&head, &part.pieces);
    for (slot, code, what) in [(0, "in_head", "the head"), (1, "in_body", "the neck, shoulders or back")] {
        let (depth, at, piece) = sunk[slot];
        if depth > SKIN_METRES {
            fail("error", code, format!("`{}` goes {:.0} mm into {what} at {}: less curl or flare, shorter locks or more volume there", part.pieces[piece].name, depth * 1000.0, spot(head.local(at))));
        }
    }
    let cover = face_cover(&head, &mesh);
    for (side, share) in [("left", cover[0]), ("right", cover[1])] {
        if over_eyes {
            // The eyes are drawn over the fringe: only a curtain of hair keeps them from reading.
            if share > EYE_OVER_LIMIT {
                fail("warning", "eyes_covered", format!("{:.0}% of the {side} eye lies behind the fringe; drawn over it, the eye still reads only through a curtain of locks: shorten bangs.length or part them", share * 100.0));
            }
        } else if share > EYE_LIMIT {
            fail("error", "eyes_covered", format!("{:.0}% of the {side} eye is hidden from the front: shorten bangs.length (the eyes start 0.5 below the crown), part them, or move bangs.part away, or set bangs.over_eyes with `[eyes] over_hair` in the head so the eyes are drawn over the fringe", share * 100.0));
        }
    }
    if cover[2] > FACE_LIMIT {
        fail("error", "face_covered", format!("{:.0}% of the nose and mouth area is hidden: shorten the bangs or give the side locks less curl", cover[2] * 100.0));
    }
    let (bare, at) = bare_scalp(&head, &mesh);
    if bare > SCALP_LIMIT {
        let at = at.map_or(Vec3::ZERO, |d| d * 0.45);
        fail("error", "scalp_shows", format!("{:.1}% of the scalp is bare, first at {}", bare * 100.0, spot(at)));
    }
    let (loose, clumps, at) = detached(&head, &mesh);
    if loose > 0 {
        fail("error", "detached", format!("{loose} clump(s) hang in the air, one at {}", spot(at.unwrap_or(Vec3::ZERO))));
    }
    let gap = back_gap(&mesh, &part.pieces);
    if gap > GAP_LIMIT {
        fail("error", "back_gap", format!("slits take {:.0}% of the hanging back hair seen from behind: more back.volume or less flare", gap * 100.0));
    }
    let fringe = teeth(&bangs_hem(&head, &mesh), 0.015);
    if let Some(ask) = part.meta["bangs_length"].as_f64() {
        let (cover, columns) = forehead_cover(&bangs_hem(&head, &mesh), 0.5 - ask as f32);
        let asked = part.meta["bangs_cover"].as_f64().unwrap_or(0.5) as f32;
        if columns > 0 && cover < asked * COVER_SHARE {
            fail("warning", "bangs_short", format!("the fringe reaches down to bangs.length {ask:.2} over only {:.0}% of the forehead where bangs.cover asks {:.0}%, so it shows bare: raise bangs.length or bangs.volume, or use fewer, wider locks", cover * 100.0, asked * 100.0));
        }
    }
    let hemline = teeth(&back_hem(&mesh, &part.pieces), 0.03);
    let points = sharp_tips(&bangs_hem(&head, &mesh));
    if points >= 2 && part.meta["bangs_sharp"] != true {
        fail("error", "sawtooth", format!("the bangs end in {points} sharp inverted V points: round the tips (bangs.tip round or blunt), use wider locks that overlap, or let some locks end in a soft curve"));
    }
    for (what, t) in [("bangs", &fringe), ("back hem", &hemline)] {
        if sawtooth(t) {
            fail("error", "sawtooth", format!("the {what} end in {} small teeth of one size (spacing varies {:.0}%, depth {:.0}%): build them from 5 to 9 clumps of different lengths and widths, each its own point, or for the back from 3 to 6 large locks", t.count, t.spacing_cv * 100.0, t.depth_cv * 100.0));
        }
    }
    let outline = shapes(&head, &mesh);
    let total: usize = outline.iter().sum();
    if total < SHAPE_LEAST {
        fail("warning", "smooth_helmet", format!("only {total} lock shapes show in the outline at game size (front, 3/4, side, back: {outline:?}; want {SHAPE_LEAST}): use pointed tips, fewer deeper clumps, bangs, tails or spikes"));
    }
    let (wide, deep, rise) = stand_off(&head, &mesh);
    if wide < 1.2 || deep < 1.15 || rise < 0.04 {
        fail("warning", "hugs_skull", format!("the hair hugs the skull like a wig: outline {wide:.2}x the skull's width (want 1.2), {deep:.2}x its depth behind (want 1.15), crown rise {rise:.3} (want 0.04): raise volume"));
    }
    let ledge = shelf(&mesh, &part.pieces);
    if ledge > SHELF_LIMIT {
        fail("warning", "shoulder_shelf", format!("{ledge:.3} head heights squared of hair lies flat at shoulder height, like a shelf: less flare and swell on the long locks, or more length so they hang"));
    }
    let springs = part.meta["springs"].clone();
    let (still, hanging) = rigid(&head, &part.pieces, &springs);
    if hanging > 0 && still * 20 > hanging {
        fail("warning", "rigid_hang", format!("{still} of {hanging} vertices hanging below the jaw follow no spring"));
    }
    for fault in bad_springs(&head, &part.pieces, &springs) {
        fail("error", "bad_spring", fault);
    }

    let round = |v: f32| (v * 1000.0).round() / 1000.0;
    part.metrics = json!({
        "triangles": triangles,
        "into_head_mm": round(sunk[0].0 * 1000.0),
        "into_body_mm": round(sunk[1].0 * 1000.0),
        "eye_hidden": [round(cover[0]), round(cover[1])],
        "face_hidden": round(cover[2]),
        "scalp_bare": round(bare),
        "clumps": clumps,
        "clumps_detached": loose,
        "back_slits": round(gap),
        "outline_shapes": outline,
        "forehead_cover": part.meta["bangs_length"].as_f64().map_or(1.0, |a| round(forehead_cover(&bangs_hem(&head, &mesh), 0.5 - a as f32).0)),
        "shoulder_shelf": round(ledge),
        "stand_off": [round(wide), round(deep), round(rise)],
        "bangs_points": points,
        "bangs_teeth": [fringe.count, round(fringe.spacing_cv), round(fringe.depth_cv)],
        "hem_teeth": [hemline.count, round(hemline.spacing_cv), round(hemline.depth_cv)],
        "spring_chains": springs["chains"].as_array().map_or(0, Vec::len),
        "hanging_without_spring": still,
    });
    part.issues.extend(issues);
}
