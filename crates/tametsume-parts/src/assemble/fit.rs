//! Clothes against the body and against each other, posed frame by frame (`fit`).
//!
//! A garment is judged against what it was made to cover. At rest, each vertex of an inner layer
//! (the skin, or a garment worn under another) casts a ray along its own normal; where the ray
//! meets the outer garment within a few centimetres, that vertex is covered by it. Posed, the
//! same ray is cast again: an outer surface now found behind the inner one is the inner layer
//! showing through (`cloth_through`), and the distance in front is the room left. Open hems
//! and sleeves never cover anything their edge does not reach, so a cuff is not read as a hole.
//!
//! Hands are judged apart, against every garment they were not already inside at rest: a hand
//! vertex under a garment's surface away from its hems, or a hand edge crossing one of its
//! triangles, is a hand in the cloth (`hand_in_cloth`), reported finger by finger.

use super::body::{self, COUNT};
use super::pose::{Clip, forward, posed_meshes};
use super::vrm::{Loaded, LoadedMesh};
use crate::Issue;
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// How far behind an inner vertex, and in front of it, a ray looks for the garment over it.
pub const BEHIND: f32 = 0.03;
pub const AHEAD: f32 = 0.05;
/// Depths under this are the meshes touching, not one through the other.
pub const TOUCH: f32 = 0.001;
/// A layer showing through: this deep, on at least `THROUGH_VERTICES` vertices of one frame.
pub const THROUGH_DEPTH: f32 = 0.0015;
pub const THROUGH_VERTICES: usize = 2;
/// The garment found behind a vertex must be this near, at rest, to the part that covered it.
pub const SAME_PLACE: f32 = 0.04;
/// A hand in the cloth: this deep under a garment's surface, on at least `HAND_VERTICES`
/// vertices, or `HAND_EDGES` hand edges through its triangles.
pub const HAND_DEPTH: f32 = 0.002;
pub const HAND_VERTICES: usize = 3;
pub const HAND_EDGES: usize = 2;
/// How near a garment a hand vertex must come to be measured at all.
pub const HAND_NEAR: f32 = 0.03;

/// What a fit file says: the layers from the skin outward, and contacts that are meant.
#[derive(Debug, Clone, Default)]
pub struct FitSpec {
    /// Pieces of mesh names, innermost first. Unnamed garments are ranked by their names.
    pub layers: Vec<String>,
    pub allow: Vec<Allow>,
}

/// A contact that is meant: a hand into a pocket, a strap over a hood.
#[derive(Debug, Clone)]
pub struct Allow {
    /// A piece of the garment's mesh name.
    pub part: String,
    /// `left_hand`, `right_hand`, `hands`, or a piece of the inner layer's name.
    pub with: String,
    pub clip: Option<String>,
    pub frames: Option<(usize, usize)>,
    pub why: String,
}

impl FitSpec {
    pub fn parse(text: &str) -> Result<FitSpec, String> {
        let v: toml::Value = toml::from_str(text).map_err(|e| format!("fit file: {e}"))?;
        let layers = v.get("layers").and_then(|l| l.as_array()).map_or(Vec::new(), |a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect());
        let mut allow = Vec::new();
        for a in v.get("allow").and_then(|a| a.as_array()).into_iter().flatten() {
            let text = |k: &str| a.get(k).and_then(|x| x.as_str()).map(str::to_string);
            let frames = a.get("frames").and_then(|f| f.as_array()).and_then(|f| Some((f.first()?.as_integer()? as usize, f.get(1)?.as_integer()? as usize)));
            allow.push(Allow {
                part: text("part").ok_or("fit file: an [[allow]] without `part`")?,
                with: text("with").ok_or("fit file: an [[allow]] without `with`")?,
                clip: text("clip"),
                frames,
                why: text("why").unwrap_or_default(),
            });
        }
        Ok(FitSpec { layers, allow })
    }

    fn allowed(&self, part: &str, with: &str, clip: &str, frame: usize) -> Option<&Allow> {
        self.allow.iter().find(|a| {
            part.to_lowercase().contains(&a.part.to_lowercase())
                && (a.with == with || (a.with == "hands" && with.ends_with("_hand")) || with.to_lowercase().contains(&a.with.to_lowercase()))
                && a.clip.as_ref().is_none_or(|c| c == clip)
                && a.frames.is_none_or(|(lo, hi)| (lo..=hi).contains(&frame))
        })
    }
}

/// What a mesh is to the fit: skin, a garment ranked from the inside out, or neither.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Role {
    Skin,
    Cloth(i32),
    Other,
}

/// Name pieces of garments, innermost first. A name matching none is an ordinary top.
const RANKS: [(&[&str], i32); 6] = [
    (&["under", "inner", "bra", "panties", "lingerie"], 0),
    (&["sock", "tights", "stocking", "legging"], 1),
    (&["bottom", "pants", "trouser", "shorts", "skirt", "jean", "denim"], 2),
    (&["top", "shirt", "blouse", "onepiece", "dress", "sweater", "tank"], 3),
    (&["outer", "jacket", "coat", "hood", "cardigan", "vest", "cape", "parka", "cloak"], 4),
    (&["strap", "belt", "harness", "webbing"], 5),
];

pub fn role(name: &str, spec: &FitSpec) -> Role {
    let low = name.to_lowercase();
    if let Some(k) = spec.layers.iter().position(|l| low.contains(&l.to_lowercase())) {
        return if k == 0 { Role::Skin } else { Role::Cloth(100 + k as i32) };
    }
    if low == "body" || (low.contains("body") && low.contains("skin")) {
        return Role::Skin;
    }
    let cloth = low.starts_with("clothing_") || low.contains("_cloth") || low.contains("cloth_");
    if !cloth || low.contains("shoe") || low.contains("boot") {
        return Role::Other;
    }
    let rank = RANKS.iter().find(|(words, _)| words.iter().any(|w| low.contains(w))).map_or(3, |r| r.1);
    Role::Cloth(rank)
}

/// A posed surface's triangles hung on a grid, for rays and nearest points.
struct TriGrid {
    cell: f32,
    tris: Vec<[Vec3; 3]>,
    normals: Vec<Vec3>,
    /// Per triangle, whether each edge (0-1, 1-2, 2-0) is an open edge of the mesh: a hem.
    open: Vec<[bool; 3]>,
    cells: HashMap<(i32, i32, i32), Vec<u32>>,
}

/// Open edges of a mesh, per triangle.
fn open_edges(indices: &[u32]) -> Vec<[bool; 3]> {
    let mut count: HashMap<(u32, u32), u32> = HashMap::new();
    for t in indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    indices.chunks(3).map(|t| std::array::from_fn(|k| { let (a, b) = (t[k], t[(k + 1) % 3]); count[&(a.min(b), a.max(b))] == 1 })).collect()
}

impl TriGrid {
    /// `outward`: per triangle, +1 where its winding faces away from the body, -1 where it faces in.
    fn new(positions: &[Vec3], outward: &[f32], indices: &[u32], open: &[[bool; 3]]) -> TriGrid {
        let cell = 0.02;
        let mut cells: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
        let mut tris = Vec::with_capacity(indices.len() / 3);
        let mut faces = Vec::with_capacity(indices.len() / 3);
        for (n, t) in indices.chunks(3).enumerate() {
            let p = [positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]];
            // Facing away from the body, whichever way it is wound or its normals say: a garment
            // drawn two-sided as two sheets has both facing out.
            let normal = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero() * outward.get(n).copied().unwrap_or(1.0);
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            let at = |v: f32| (v / cell).floor() as i32;
            for x in at(lo.x)..=at(hi.x) {
                for y in at(lo.y)..=at(hi.y) {
                    for z in at(lo.z)..=at(hi.z) {
                        cells.entry((x, y, z)).or_default().push(n as u32);
                    }
                }
            }
            tris.push(p);
            faces.push(normal);
        }
        TriGrid { cell, tris, normals: faces, open: open.to_vec(), cells }
    }

    fn key(&self, p: Vec3) -> (i32, i32, i32) {
        ((p.x / self.cell).floor() as i32, (p.y / self.cell).floor() as i32, (p.z / self.cell).floor() as i32)
    }

    /// Triangles in the cells a segment passes through.
    fn along(&self, a: Vec3, b: Vec3, out: &mut Vec<u32>) {
        out.clear();
        let steps = ((a.distance(b) / (self.cell * 0.5)).ceil() as usize).max(1);
        let mut seen: HashSet<(i32, i32, i32)> = HashSet::new();
        for s in 0..=steps {
            let k = self.key(a.lerp(b, s as f32 / steps as f32));
            if seen.insert(k) {
                if let Some(list) = self.cells.get(&k) {
                    out.extend(list);
                }
            }
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Where a ray from `p` along `d` meets the surface: the nearest hit behind `p` (within
    /// `back`, as a negative distance) and the nearest in front (within `ahead`).
    fn ray(&self, p: Vec3, d: Vec3, back: f32, ahead: f32, buffer: &mut Vec<u32>) -> (Option<f32>, Option<f32>) {
        let (b, f) = self.ray_at(p, d, back, ahead, buffer);
        (b.map(|b| b.0), f.map(|f| f.0))
    }

    /// As `ray`, with the triangle met.
    fn ray_at(&self, p: Vec3, d: Vec3, back: f32, ahead: f32, buffer: &mut Vec<u32>) -> (Option<(f32, u32)>, Option<(f32, u32)>) {
        self.along(p - d * back, p + d * ahead, buffer);
        let (mut behind, mut front): (Option<(f32, u32)>, Option<(f32, u32)>) = (None, None);
        for &n in buffer.iter() {
            if let Some(t) = cross(p, d, &self.tris[n as usize]) {
                if t >= -back && t < 0.0 && behind.is_none_or(|b| t > b.0) {
                    behind = Some((t, n));
                }
                if t >= 0.0 && t <= ahead && front.is_none_or(|f| t < f.0) {
                    front = Some((t, n));
                }
            }
        }
        (behind, front)
    }

    /// The nearest hit either way, signed.
    fn ray_any(&self, p: Vec3, d: Vec3, back: f32, ahead: f32, buffer: &mut Vec<u32>) -> Option<f32> {
        match self.ray(p, d, back, ahead, buffer) {
            (Some(b), Some(f)) => Some(if -b < f { b } else { f }),
            (b, f) => b.or(f),
        }
    }

    /// Whether the segment `a`–`b` passes through a triangle.
    fn crossed(&self, a: Vec3, b: Vec3, buffer: &mut Vec<u32>) -> bool {
        let length = a.distance(b);
        if length < 1e-6 {
            return false;
        }
        let d = (b - a) / length;
        self.along(a, b, buffer);
        buffer.iter().any(|&n| cross(a, d, &self.tris[n as usize]).is_some_and(|t| t > 0.0 && t < length))
    }

    /// The nearest point within `reach`: its distance signed by the triangle's outside (negative
    /// under the surface), and whether it lies on a hem.
    fn nearest(&self, p: Vec3, reach: f32) -> Option<(f32, bool)> {
        let (lo, hi) = (self.key(p - Vec3::splat(reach)), self.key(p + Vec3::splat(reach)));
        let mut best: Option<(f32, f32, bool)> = None;
        let mut seen: HashSet<u32> = HashSet::new();
        for x in lo.0..=hi.0 {
            for y in lo.1..=hi.1 {
                for z in lo.2..=hi.2 {
                    for &n in self.cells.get(&(x, y, z)).into_iter().flatten() {
                        if !seen.insert(n) {
                            continue;
                        }
                        let (q, region) = closest(p, &self.tris[n as usize]);
                        let distance = p.distance(q);
                        if distance <= reach && best.is_none_or(|b| distance < b.0) {
                            // Under the surface only straight under a triangle: a point
                            // nearest an edge or corner may lie past the garment's end (beyond a
                            // cuff, under a hem), where the sign says nothing.
                            let open = &self.open[n as usize];
                            let hem = match region {
                                Region::Inside => false,
                                Region::Edge(k) => open[k] || (p - q).dot(self.normals[n as usize]) < 0.0,
                                Region::Corner(k) => open[k] || open[(k + 2) % 3] || (p - q).dot(self.normals[n as usize]) < 0.0,
                            };
                            let side = (p - q).dot(self.normals[n as usize]).signum();
                            best = Some((distance, side * distance, hem));
                        }
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
}

/// Möller–Trumbore: where the line `p + t d` meets the triangle, any `t`.
fn cross(p: Vec3, d: Vec3, t: &[Vec3; 3]) -> Option<f32> {
    let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
    let h = d.cross(e2);
    let a = e1.dot(h);
    if a.abs() < 1e-12 {
        return None;
    }
    let f = 1.0 / a;
    let s = p - t[0];
    let u = f * s.dot(h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = f * d.dot(q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    Some(f * e2.dot(q))
}

enum Region {
    Inside,
    /// On edge k (from corner k to k+1).
    Edge(usize),
    Corner(usize),
}

/// The point of a triangle nearest `p`, and which part of it that is (Ericson, 5.1.5).
fn closest(p: Vec3, t: &[Vec3; 3]) -> (Vec3, Region) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, Region::Corner(0));
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, Region::Corner(1));
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (a + ab * (d1 / (d1 - d3)), Region::Edge(0));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, Region::Corner(2));
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (a + ac * (d2 / (d2 - d6)), Region::Edge(2));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return (b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6))), Region::Edge(1));
    }
    let denom = 1.0 / (va + vb + vc);
    (a + ab * (vb * denom) + ac * (vc * denom), Region::Inside)
}

/// The bone carrying most of a vertex.
fn main_bone(mesh: &LoadedMesh, i: usize) -> usize {
    let (j, w) = (mesh.joints.get(i), mesh.weights.get(i));
    match (j, w) {
        (Some(j), Some(w)) => (0..4).max_by(|&a, &b| w[a].total_cmp(&w[b])).map_or(usize::MAX, |k| j[k]),
        _ => usize::MAX,
    }
}

/// Which hand and which part of it a bone is: (0 left / 1 right, 0 palm, 1 thumb .. 5 little).
fn hand_part(bone: usize) -> Option<(usize, usize)> {
    match bone {
        body::L_HAND => Some((0, 0)),
        body::R_HAND => Some((1, 0)),
        b if (body::BODY..COUNT).contains(&b) => Some(((b - body::BODY) / 15, 1 + (b - body::BODY) % 15 / 3)),
        _ => None,
    }
}

const HANDS: [&str; 2] = ["left_hand", "right_hand"];
const DIGITS: [&str; 6] = ["palm", "thumb", "index", "middle", "ring", "little"];

/// One thing found wrong in one frame.
#[derive(Clone)]
struct Hit {
    frame: usize,
    count: usize,
    depth: f32,
    at: Vec3,
}

/// Runs of frames, each with its worst frame.
fn spans(hits: &[Hit]) -> Vec<(usize, usize, Hit)> {
    let mut out: Vec<(usize, usize, Hit)> = Vec::new();
    for h in hits {
        match out.last_mut() {
            Some(last) if last.1 + 1 == h.frame => {
                last.1 = h.frame;
                if h.depth > last.2.depth {
                    last.2 = h.clone();
                }
            }
            _ => out.push((h.frame, h.frame, h.clone())),
        }
    }
    out
}

/// Stretches of frames for a message: the first few, and how many more.
fn stretches(list: &[(usize, usize, Hit)]) -> String {
    let mut parts: Vec<String> = list.iter().take(4).map(|(a, b, _)| if a == b { format!("{a}") } else { format!("{a} to {b}") }).collect();
    if list.len() > 4 {
        parts.push(format!("{} more stretches", list.len() - 4));
    }
    parts.join(", ")
}

/// A finding to draw close up.
pub struct Shot {
    pub clip: usize,
    pub frame: usize,
    pub at: Vec3,
    pub title: String,
    /// The meshes concerned, drawn in strong colours.
    pub meshes: Vec<usize>,
}

pub struct Fit {
    pub issues: Vec<Issue>,
    pub measures: Value,
    pub shots: Vec<Shot>,
}

fn trunk(bone: usize) -> bool {
    [body::HIPS, body::SPINE, body::CHEST, body::UPPER_CHEST].contains(&bone)
}

/// Judge the fit of every garment against the skin and the garments under it, and the hands
/// against every garment, posed by each clip in turn.
pub fn judge(l: &Loaded, clips: &[Clip], spec: &FitSpec) -> Fit {
    let mut fit = Fit { issues: Vec::new(), measures: json!(null), shots: Vec::new() };
    let Some(rest) = l.rest() else { return fit };
    let roles: Vec<Role> = l.meshes.iter().map(|m| role(&m.name, spec)).collect();
    let rank = |k: usize| match roles[k] {
        Role::Skin => Some(-1),
        Role::Cloth(r) => Some(r),
        Role::Other => None,
    };
    let cloths: Vec<usize> = (0..l.meshes.len()).filter(|&k| matches!(roles[k], Role::Cloth(_))).collect();
    let skins: Vec<usize> = (0..l.meshes.len()).filter(|&k| roles[k] == Role::Skin).collect();
    if cloths.is_empty() || skins.is_empty() {
        fit.measures = json!({ "layers": [], "note": "no skin or no garment found by name; name them with a fit file's `layers`" });
        return fit;
    }
    let open: Vec<Vec<[bool; 3]>> = l.meshes.iter().map(|m| open_edges(&m.indices)).collect();
    let mut buffer = Vec::new();
    // Pairs (inner, outer) and the inner vertices the outer covers at rest, with their room.
    let mut pairs: Vec<(usize, usize, Vec<(usize, f32, u32)>)> = Vec::new();
    // Which way each garment triangle's winding faces: away from the nearest skin at rest is out.
    let skin_points: Vec<Vec3> = skins.iter().flat_map(|&s| l.meshes[s].positions.iter().copied()).collect();
    let skin_grid = super::check::BodyGrid::new(&skin_points, &[]);
    let outward: HashMap<usize, Vec<f32>> = cloths
        .iter()
        .map(|&c| {
            let m = &l.meshes[c];
            let signs = m.indices.chunks(3).map(|t| {
                let p = [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]];
                let centre = (p[0] + p[1] + p[2]) / 3.0;
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                if n.dot(centre - skin_grid.nearest(centre)) >= 0.0 { 1.0 } else { -1.0 }
            });
            (c, signs.collect())
        })
        .collect();
    // Each garment triangle's middle at rest.
    let centres: HashMap<usize, Vec<Vec3>> = cloths
        .iter()
        .map(|&c| {
            let m = &l.meshes[c];
            (c, m.indices.chunks(3).map(|t| (m.positions[t[0] as usize] + m.positions[t[1] as usize] + m.positions[t[2] as usize]) / 3.0).collect())
        })
        .collect();
    let rest_grids: HashMap<usize, TriGrid> = cloths.iter().map(|&c| (c, TriGrid::new(&l.meshes[c].positions, &outward[&c], &l.meshes[c].indices, &open[c]))).collect();
    let mut cover = |inner: usize, outer: usize| -> Vec<(usize, f32, u32)> {
        let m = &l.meshes[inner];
        (0..m.positions.len())
            .filter(|&i| hand_part(main_bone(m, i)).is_none())
            .filter_map(|i| {
                let (behind, front) = rest_grids[&outer].ray_at(m.positions[i], m.normals[i].normalize_or_zero(), BEHIND, AHEAD, &mut buffer);
                front.or(behind).map(|(t, n)| (i, t, n))
            })
            .collect()
    };
    for &outer in &cloths {
        for inner in (0..l.meshes.len()).filter(|&k| k != outer && rank(k).is_some_and(|r| r < rank(outer).unwrap())) {
            let covered = cover(inner, outer);
            // Worn the other way round at rest (a shirt tucked into the trousers): the names
            // rank them wrongly, and what is behind at rest is the order the model was made in.
            let behind = covered.iter().filter(|c| c.1 < -TOUCH).count();
            let (inner, outer, covered) = if roles[inner] != Role::Skin && covered.len() >= 8 && behind * 2 > covered.len() {
                (outer, inner, cover(outer, inner))
            } else {
                (inner, outer, covered)
            };
            if covered.len() >= 8 {
                pairs.push((inner, outer, covered));
            }
        }
    }
    // Hand vertices, and per garment those already in it at rest (a cuff round the wrist).
    let hand_vertices: Vec<(usize, usize, usize, usize)> = skins
        .iter()
        .flat_map(|&s| (0..l.meshes[s].positions.len()).filter_map(move |i| hand_part(main_bone(&l.meshes[s], i)).map(|(side, digit)| (s, i, side, digit))))
        .collect();
    // Hand edges: mesh, the two vertices, the hand, and the lesser digit of its ends (0 palm).
    let hand_edges: Vec<(usize, u32, u32, usize, usize)> = {
        let of: HashMap<(usize, usize), (usize, usize)> = hand_vertices.iter().map(|h| ((h.0, h.1), (h.2, h.3))).collect();
        let mut edges = HashSet::new();
        for &s in &skins {
            for t in l.meshes[s].indices.chunks(3) {
                for k in 0..3 {
                    let (a, b) = (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3]));
                    if let (Some(x), Some(y)) = (of.get(&(s, a as usize)), of.get(&(s, b as usize))) {
                        edges.insert((s, a, b, x.0, x.1.min(y.1)));
                    }
                }
            }
        }
        let mut e: Vec<_> = edges.into_iter().collect();
        e.sort_unstable();
        e
    };
    let inside_at_rest: HashMap<usize, HashSet<(usize, usize)>> = cloths
        .iter()
        .map(|&c| {
            let set = hand_vertices
                .iter()
                .filter(|&&(s, i, _, _)| {
                    let p = l.meshes[s].positions[i];
                    rest_grids[&c].nearest(p, 0.015).is_some() || rest_grids[&c].ray_any(p, l.meshes[s].normals[i].normalize_or_zero(), BEHIND, AHEAD, &mut buffer).is_some()
                })
                .map(|&(s, i, _, _)| (s, i))
                .collect();
            (c, set)
        })
        .collect();
    let mut clip_reports = Vec::new();
    for (ci, clip) in clips.iter().enumerate() {
        let track = super::swing::track(l, clip);
        let frames = clip.rotations.len();
        // Per pair: frames showing through, and the least room in each frame.
        let mut through: Vec<Vec<Hit>> = vec![Vec::new(); pairs.len()];
        let mut room: Vec<(f32, usize)> = vec![(f32::MAX, 0); pairs.len()];
        // Per hand and garment: frames in the cloth, and per digit the nearest signed distance.
        let mut in_cloth: HashMap<(usize, usize), Vec<Hit>> = HashMap::new();
        let mut digits: HashMap<(usize, usize), [(f32, usize); 6]> = HashMap::new();
        // Per garment, the trunk's section in the hips' frame: width and depth, least and most.
        let mut section: HashMap<usize, [(f32, usize, f32, usize); 2]> = HashMap::new();
        let mut depth_by_frame: Vec<Vec<f32>> = vec![vec![0.0; frames]; pairs.len()];
        for frame in 0..frames {
            let pose = forward(&rest, clip, frame);
            let posed = posed_meshes(l, &rest, &pose, &track, frame);
            let grids: HashMap<usize, TriGrid> = cloths.iter().map(|&c| (c, TriGrid::new(&posed[c].0, &outward[&c], &l.meshes[c].indices, &open[c]))).collect();
            for (k, (inner, outer, covered)) in pairs.iter().enumerate() {
                let (mut count, mut deepest, mut at) = (0usize, 0.0f32, Vec3::ZERO);
                for &(i, _, over) in covered {
                    let (p, n) = (posed[*inner].0[i], posed[*inner].1[i].normalize_or_zero());
                    // Through only where nothing of the garment is left in front (a lining or the
                    // inner sheet of a two-sided garment slipping under the skin is not seen), and
                    // through the part that covered it at rest: skin a hem has ridden up from is
                    // bare, not through.
                    match grids[outer].ray_at(p, n, BEHIND, AHEAD, &mut buffer) {
                        (_, Some((t, _))) => {
                            if t < room[k].0 {
                                room[k] = (t, frame);
                            }
                        }
                        // ...and the side of it that faced the skin: not the far wall of a sleeve.
                        (Some((t, met)), None) if centres[outer][met as usize].distance(centres[outer][over as usize]) < SAME_PLACE && grids[outer].normals[met as usize].dot(n) > 0.3 => {
                            if t < room[k].0 {
                                room[k] = (t, frame);
                            }
                            if t < -TOUCH {
                                count += 1;
                                if -t > deepest {
                                    deepest = -t;
                                    at = p;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                depth_by_frame[k][frame] = deepest;
                if count >= THROUGH_VERTICES && deepest >= THROUGH_DEPTH {
                    through[k].push(Hit { frame, count, depth: deepest, at });
                }
            }
            for &c in &cloths {
                let grid = &grids[&c];
                // Per hand: finger vertices under the surface, the deepest and where, finger
                // edges through it, and of the whole hand how many are under and how many looked at.
                // The palm is left out of the first two: a wrist slipping into a cuff is how
                // sleeves are worn. A hand swallowed whole is caught by the share.
                let mut per_side = [(0usize, 0.0f32, Vec3::ZERO, 0usize, 0usize, 0usize); 2];
                for &(s, i, side, digit) in &hand_vertices {
                    if inside_at_rest[&c].contains(&(s, i)) {
                        continue;
                    }
                    per_side[side].5 += 1;
                    let p = posed[s].0[i];
                    let Some((signed, hem)) = grid.nearest(p, HAND_NEAR) else { continue };
                    let slot = digits.entry((side, c)).or_insert([(f32::MAX, 0); 6]);
                    if signed < slot[digit].0 && !hem {
                        slot[digit] = (signed, frame);
                    }
                    if !hem && signed < -HAND_DEPTH {
                        per_side[side].4 += 1;
                        if digit > 0 {
                            per_side[side].0 += 1;
                            if -signed > per_side[side].1 {
                                per_side[side].1 = -signed;
                                per_side[side].2 = p;
                            }
                        }
                    }
                }
                for &(s, a, b, side, digit) in &hand_edges {
                    if digit == 0 || inside_at_rest[&c].contains(&(s, a as usize)) || inside_at_rest[&c].contains(&(s, b as usize)) {
                        continue;
                    }
                    let (pa, pb) = (posed[s].0[a as usize], posed[s].0[b as usize]);
                    if grid.crossed(pa, pb, &mut buffer) {
                        per_side[side].3 += 1;
                        if per_side[side].2 == Vec3::ZERO {
                            per_side[side].2 = (pa + pb) / 2.0;
                        }
                    }
                }
                for (side, &(count, deepest, at, edges, under, seen)) in per_side.iter().enumerate() {
                    let swallowed = seen > 0 && under * 2 > seen;
                    if count >= HAND_VERTICES || edges >= HAND_EDGES || swallowed {
                        in_cloth.entry((side, c)).or_default().push(Hit { frame, count: count.max(edges).max(under), depth: deepest, at });
                    }
                }
                // The section of the garment over the trunk, in the hips' own frame.
                let turn = pose.rotation[body::HIPS].inverse();
                let hips = pose.position[body::HIPS];
                let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
                for (i, p) in posed[c].0.iter().enumerate() {
                    if trunk(main_bone(&l.meshes[c], i)) {
                        let q = turn * (*p - hips);
                        lo = lo.min(q);
                        hi = hi.max(q);
                    }
                }
                if lo.x < hi.x {
                    let size = hi - lo;
                    let slot = section.entry(c).or_insert([(f32::MAX, 0, f32::MIN, 0); 2]);
                    for (d, v) in [size.x, size.z].into_iter().enumerate() {
                        if v < slot[d].0 {
                            slot[d].0 = v;
                            slot[d].1 = frame;
                        }
                        if v > slot[d].2 {
                            slot[d].2 = v;
                            slot[d].3 = frame;
                        }
                    }
                }
            }
        }
        let name = &clip.name;
        let mm = |v: f32| (v * 10000.0).round() / 10.0;
        let mut layer_rows = Vec::new();
        for (k, (inner, outer, covered)) in pairs.iter().enumerate() {
            let (iname, oname) = (&l.meshes[*inner].name, &l.meshes[*outer].name);
            let rest_room = covered.iter().map(|c| c.1).fold(f32::MAX, f32::min);
            let rest_through = covered.iter().filter(|c| c.1 < -TOUCH).count();
            let mut rows = Vec::new();
            let mut flagged: Vec<(usize, usize, Hit)> = Vec::new();
            for (from, to, worst) in spans(&through[k]) {
                let near = |f: Option<usize>| f.and_then(|f| depth_by_frame[k].get(f)).map(|d| mm(*d));
                let allowed = spec.allowed(oname, iname, name, worst.frame);
                rows.push(json!({
                    "from": from, "to": to, "frames": to - from + 1,
                    "worst_frame": worst.frame, "vertices": worst.count, "depth_mm": mm(worst.depth),
                    "at": [worst.at.x, worst.at.y, worst.at.z], "near_bone": joint_near(&pose_at(&rest, clip, worst.frame), worst.at),
                    "depth_mm_before_after": [near(worst.frame.checked_sub(1)), near(Some(worst.frame + 1))],
                    "allowed": allowed.map(|a| a.why.clone()),
                }));
                if allowed.is_none() {
                    flagged.push((from, to, worst));
                }
            }
            if let Some(worst) = flagged.iter().map(|f| &f.2).max_by(|a, b| a.depth.total_cmp(&b.depth)) {
                fit.issues.push(Issue { level: "warning", code: "cloth_through", message: format!("`{name}` frames {}: `{iname}` shows through `{oname}`, up to {:.1} mm on {} vertices at frame {} (near {}); give the outer garment room there, or pull the inner one in", stretches(&flagged), worst.depth * 1000.0, worst.count, worst.frame, joint_near(&pose_at(&rest, clip, worst.frame), worst.at)) });
                fit.shots.push(Shot { clip: ci, frame: worst.frame, at: worst.at, title: format!("{} THROUGH {} F{}", short(iname), short(oname), worst.frame), meshes: vec![*inner, *outer] });
            }
            layer_rows.push(json!({
                "inner": iname, "outer": oname, "covered_vertices": covered.len(),
                "rest_least_room_mm": mm(rest_room), "rest_through_vertices": rest_through,
                "least_room_mm": mm(room[k].0.min(AHEAD)), "least_room_frame": room[k].1,
                "through": rows,
            }));
        }
        let mut hand_rows = Vec::new();
        for &c in &cloths {
            for side in 0..2 {
                let Some(d) = digits.get(&(side, c)) else { continue };
                let hits = in_cloth.get(&(side, c)).cloned().unwrap_or_default();
                let mut rows = Vec::new();
                let cname = &l.meshes[c].name;
                let mut flagged: Vec<(usize, usize, Hit)> = Vec::new();
                for (from, to, worst) in spans(&hits) {
                    let allowed = spec.allowed(cname, HANDS[side], name, worst.frame);
                    rows.push(json!({ "from": from, "to": to, "frames": to - from + 1, "worst_frame": worst.frame, "depth_mm": mm(worst.depth), "count": worst.count, "at": [worst.at.x, worst.at.y, worst.at.z], "allowed": allowed.map(|a| a.why.clone()) }));
                    if allowed.is_none() {
                        flagged.push((from, to, worst));
                    }
                }
                if let Some(worst) = flagged.iter().map(|f| &f.2).max_by(|a, b| (a.count, a.depth).partial_cmp(&(b.count, b.depth)).unwrap_or(std::cmp::Ordering::Equal)) {
                    fit.issues.push(Issue { level: "warning", code: "hand_in_cloth", message: format!("`{name}` frames {}: the {} goes into `{cname}`, {} of its vertices under the surface or through it at frame {}, up to {:.1} mm deep; move the hand off the garment there, or, if it is meant (a pocket), say so with an [[allow]] in the fit file", stretches(&flagged), HANDS[side].replace('_', " "), worst.count, worst.frame, worst.depth * 1000.0) });
                    fit.shots.push(Shot { clip: ci, frame: worst.frame, at: worst.at, title: format!("{} IN {} F{}", if side == 0 { "L HAND" } else { "R HAND" }, short(cname), worst.frame), meshes: vec![c] });
                }
                let fingers: serde_json::Map<String, Value> = DIGITS.iter().zip(d).filter(|(_, v)| v.0 < f32::MAX).map(|(n, v)| (n.to_string(), json!({ "mm": mm(v.0), "frame": v.1 }))).collect();
                hand_rows.push(json!({ "hand": HANDS[side], "garment": cname, "nearest_signed": fingers, "in_cloth": rows }));
            }
        }
        let sections: Vec<Value> = cloths
            .iter()
            .filter_map(|c| {
                let s = section.get(c)?;
                let cm = |v: f32| (v * 1000.0).round() / 10.0;
                Some(json!({ "garment": l.meshes[*c].name, "width_cm": [cm(s[0].0), cm(s[0].2)], "width_frames": [s[0].1, s[0].3], "depth_cm": [cm(s[1].0), cm(s[1].2)], "depth_frames": [s[1].1, s[1].3] }))
            })
            .collect();
        clip_reports.push(json!({ "clip": name, "frames": frames, "layers": layer_rows, "hands": hand_rows, "trunk_section": sections }));
    }
    // The section at rest, for comparing with every pose.
    let rest_sections: Vec<Value> = cloths
        .iter()
        .filter_map(|&c| {
            let m = &l.meshes[c];
            let hips = rest[body::HIPS];
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            for (i, p) in m.positions.iter().enumerate() {
                if trunk(main_bone(m, i)) {
                    lo = lo.min(*p - hips);
                    hi = hi.max(*p - hips);
                }
            }
            (lo.x < hi.x).then(|| json!({ "garment": m.name, "width_cm": ((hi.x - lo.x) * 1000.0).round() / 10.0, "depth_cm": ((hi.z - lo.z) * 1000.0).round() / 10.0 }))
        })
        .collect();
    fit.measures = json!({
        "layers": l.meshes.iter().zip(&roles).filter(|(_, r)| **r != Role::Other).map(|(m, r)| json!({ "mesh": m.name, "role": match r { Role::Skin => "skin".to_string(), Role::Cloth(k) => format!("garment {k}"), Role::Other => String::new() } })).collect::<Vec<_>>(),
        "rest_trunk_section": rest_sections,
        "clips": clip_reports,
        "unchecked": "the room is measured along each inner vertex's normal, not as the shortest distance between surfaces; a hand that passes through a garment wholly inside one frame is not seen; what shows on screen (alpha cut-outs, hidden linings) is not judged",
    });
    // Worst first, a few of each kind.
    fit.shots.truncate(8);
    fit
}

fn pose_at(rest: &[Vec3; COUNT], clip: &Clip, frame: usize) -> super::pose::Pose {
    forward(rest, clip, frame)
}

/// The posed joint nearest `p`, for messages.
fn joint_near(pose: &super::pose::Pose, p: Vec3) -> String {
    let (i, d) = (0..COUNT).map(|i| (i, pose.position[i].distance(p))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
    format!("{:.0} cm from {}", d * 100.0, body::NAMES[i].trim_start_matches("J_Bip_"))
}

/// A mesh name short enough for a caption: its last part, upper case.
fn short(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    let words: Vec<&str> = last.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty() && !w.chars().all(|c| c.is_ascii_digit()) && w.len() > 2).collect();
    let pick = words.iter().find(|w| !["N00", "Instance", "CLOTH", "SKIN"].contains(w)).copied().unwrap_or(last);
    pick.to_uppercase().chars().take(10).collect()
}

/// The findings close up: each from the front, the side, behind and the other side, on the same
/// frame, the place marked. Garments drawn in flat colours, the ones concerned stronger.
pub fn sheet(l: &Loaded, clips: &[Clip], shots: &[Shot], spec: &FitSpec) -> Option<tametsume_character::mesh::Image> {
    use tametsume_character::mesh::{Image, Material, Mesh, Model, Part, Primitive, Surface as Look};
    use tametsume_character::render::Renderer;
    if shots.is_empty() {
        return None;
    }
    let rest = l.rest()?;
    let (w, h) = (240usize, 240usize);
    let mut image = Image::new(4 * (w + 2), shots.len() * (h + 40), [196, 199, 210]);
    for (row, shot) in shots.iter().enumerate() {
        let clip = &clips[shot.clip];
        let pose = forward(&rest, clip, shot.frame);
        let posed = posed_meshes(l, &rest, &pose, &super::swing::track(l, clip), shot.frame);
        let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 1.0, shift: 0.0, scale: 1.0 };
        for (k, ((positions, normals), mesh)) in posed.iter().zip(&l.meshes).enumerate() {
            let color = match (shot.meshes.iter().position(|&m| m == k), role(&mesh.name, spec)) {
                (Some(0), _) => [225, 60, 70],
                (Some(_), _) => [70, 120, 230],
                (None, Role::Skin) => [232, 205, 190],
                (None, Role::Cloth(_)) => [150, 150, 160],
                (None, Role::Other) => [120, 110, 100],
            };
            let at = model.textures.len();
            model.textures.push(("lit", Image::new(4, 4, color)));
            model.textures.push(("shade", Image::new(4, 4, color.map(|v| (v as f32 * 0.7) as u8))));
            model.materials.push(Material { name: "fit", lit: at, shade: at + 1, outline_color: [40, 40, 50], outline_width: 0.0, double_sided: true, outline_mask: None, surface: Look::default() });
            let mut m = Mesh::default();
            for (p, n) in positions.iter().zip(normals) {
                let v = m.push(super::pose::turned_point(*p), glam::Vec2::ZERO, 1.0);
                m.normals[v as usize] = vec3(-n.x, n.y, -n.z);
            }
            m.indices = mesh.indices.clone();
            model.primitives.push(Primitive { part: Part::Outfit, group: "mesh", mesh: m, material: k });
        }
        let renderer = Renderer::new(&model);
        let focus = (shot.at - Vec3::splat(0.16), shot.at + Vec3::splat(0.16));
        for (column, yaw) in [0.0f32, 90.0, 180.0, 270.0].into_iter().enumerate() {
            let view = super::pose::look(focus.0, focus.1, yaw, w, h);
            let mut picture = renderer.picture(&view);
            let c = super::pose::screen_point(&view, shot.at);
            for d in -9i32..=9 {
                for (x, y) in [(c.x as i32 + d, c.y as i32), (c.x as i32, c.y as i32 + d)] {
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && d.abs() > 3 {
                        picture.put(x as usize, y as usize, [250, 230, 40]);
                    }
                }
            }
            image.blit(&picture, column * (w + 2), row * (h + 40) + 38);
            let side = ["FRONT", "SIDE L", "BACK", "SIDE R"][column];
            if column == 0 {
                tametsume_character::sheet::label(&mut image, 4, row * (h + 40) + 4, &shot.title);
            }
            tametsume_character::sheet::label(&mut image, column * (w + 2) + 4, row * (h + 40) + 22, side);
        }
    }
    Some(image)
}
