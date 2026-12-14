//! The body as a quad cage: a few hundred quads with named edge loops (`cage.toml`), smoothed by
//! Catmull-Clark subdivision into a surface with no seams by construction.
//!
//! Every control is a named loop or a named group (`waist.width`, `bust.projection`,
//! `crotch.y`) with one meaning, read back from the built surface in the same terms
//! (`measured`). The topology never changes: values move vertices only, so the surface depends
//! smoothly on them. The skeleton is the figure's (`figure::Skeleton`); hands and toes are the
//! figure's own small meshes, set on the cage's wrists and balls.
//!
//! Coordinates are the VRM 0.x file's: metres, facing -Z, the character's left toward -X.

use crate::figure::{self, Face, Mannequin, Skeleton};
use glam::{Vec3, vec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

// ---- Bones and weights ------------------------------------------------------------------------

/// The bones the cage is skinned to, in the order of a vertex's weights.
pub const BONES: [&str; 17] = [
    "hips", "spine", "chest", "neck", "head",
    "leftUpperLeg", "leftLowerLeg", "leftFoot", "leftUpperArm", "leftLowerArm", "leftHand",
    "rightUpperLeg", "rightLowerLeg", "rightFoot", "rightUpperArm", "rightLowerArm", "rightHand",
];
const NB: usize = BONES.len();
const HIPS: usize = 0;
const CHEST: usize = 2;
const NECK: usize = 3;
const HEAD: usize = 4;
const UPPER_LEG: usize = 5;
const LOWER_LEG: usize = 6;
const FOOT_BONE: usize = 7;
const UPPER_ARM: usize = 8;
const LOWER_ARM: usize = 9;
const HAND: usize = 10;

type Weights = [f32; NB];

fn only(bone: usize) -> Weights {
    let mut w = [0.0; NB];
    w[bone] = 1.0;
    w
}

fn mix(a: usize, b: usize, k: f32) -> Weights {
    let mut w = [0.0; NB];
    w[a] += 1.0 - k;
    w[b] += k;
    w
}

/// The same weights on the other side.
fn mirrored(w: &Weights) -> Weights {
    let mut out = *w;
    for i in 5..11 {
        out.swap(i, i + 6);
    }
    out
}

// ---- The written form -------------------------------------------------------------------------

/// A loop round the trunk: its height as a part of the figure's height, its full width and its
/// depth in front of and behind the midline, millimetres.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Ring {
    pub y: f32,
    pub width: f32,
    pub front: f32,
    pub back: f32,
}

/// A loop round a limb: where along its bone (0 the upper joint, 1 the lower) and its reach
/// from the bone to the front, back, inner and outer side, millimetres.
#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Limb {
    pub at: f32,
    pub front: f32,
    pub back: f32,
    pub inner: f32,
    pub outer: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Bust {
    /// Millimetres from the midline to each apex.
    pub spacing: f32,
    /// How far the apex stands in front of the `bust` loop, millimetres; the apex is at the
    /// height of the `bust` loop.
    pub projection: f32,
    /// Half width of the mound across, millimetres.
    pub size: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Crotch {
    /// The lowest point of the trunk between the legs, part of the height.
    pub y: f32,
    /// How far the front of the leg loop (the pubic mound) rises above it, millimetres.
    pub mound: f32,
    /// How far the back of the leg loop (the top of the buttock cleft) rises above it.
    pub cleft: f32,
    /// Front to back along the underside, millimetres.
    pub length: f32,
}

#[derive(Deserialize, Clone, Copy, Debug)]
#[serde(deny_unknown_fields)]
pub struct Foot {
    /// Millimetres the heel reaches behind the ankle joint.
    pub heel: f32,
    /// Height of the instep over the floor, and the width across the ball, millimetres.
    pub instep: f32,
    pub width: f32,
}

/// A body type as `cage.toml` writes it, after `base` is followed.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub name: String,
    #[serde(default)]
    pub base: Option<String>,
    // The skeleton, as presets.toml has it.
    pub height: f32,
    pub heads: f32,
    pub hip_joint: f32,
    pub knee_joint: f32,
    pub shoulders: f32,
    pub hips: f32,
    pub arm: f32,
    pub neck: f32,
    pub arms_out: f32,
    /// Hands and feet (toes) as times the standard's.
    pub hand_size: f32,
    pub foot_size: f32,
    /// Squareness of the trunk's loops: 2 an ellipse, higher harder.
    pub square: f32,
    pub trunk: BTreeMap<String, Ring>,
    pub leg: BTreeMap<String, Limb>,
    pub arm_loop: BTreeMap<String, Limb>,
    pub bust: Bust,
    pub crotch: Crotch,
    pub foot: Foot,
}

/// The trunk's loops from the bottom up. `upper_chest` is not written: it lies half way
/// between `chest` and `shoulder`.
pub const TRUNK: [&str; 10] = ["seat", "hip", "waist_low", "waist", "underbust", "bust", "chest", "shoulder", "neck_base", "neck"];
/// The leg's loops from the hip down: the first four on the thigh bone, the rest on the shin.
pub const LEG: [&str; 8] = ["thigh_top", "thigh", "thigh_low", "above_knee", "knee", "calf", "shin", "ankle"];
const ON_THIGH: usize = 3;
/// The arm's loops from the shoulder down: two on the upper arm, the rest on the forearm.
pub const ARM: [&str; 6] = ["upper_arm", "arm_low", "elbow", "forearm", "forearm_low", "wrist"];
const ON_UPPER_ARM: usize = 2;

fn merge(into: &mut toml::Table, from: &toml::Table) {
    for (k, v) in from {
        match (into.get_mut(k), v) {
            (Some(toml::Value::Table(a)), toml::Value::Table(b)) => merge(a, b),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

fn spec_of(name: &str, tables: &[toml::Table], depth: usize) -> Result<toml::Table, String> {
    let own = tables.iter().find(|t| t.get("name").and_then(|n| n.as_str()) == Some(name)).ok_or_else(|| format!("no cage preset `{name}`"))?;
    let mut out = match own.get("base").and_then(|b| b.as_str()) {
        Some(base) if depth < 8 => spec_of(base, tables, depth + 1)?,
        Some(_) => return Err(format!("cage preset `{name}`: `base` goes round in a circle")),
        None => toml::Table::new(),
    };
    merge(&mut out, own);
    Ok(out)
}

/// Read a cage file: every preset with its `base` followed, checked for the loops it needs.
pub fn parse(text: &str) -> Result<Vec<Spec>, String> {
    let file: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
    let tables: Vec<toml::Table> = file.get("preset").and_then(|p| p.as_array()).ok_or("no [[preset]]")?.iter().filter_map(|v| v.as_table().cloned()).collect();
    let mut out = Vec::new();
    for t in &tables {
        let name = t.get("name").and_then(|n| n.as_str()).ok_or("a preset without a name")?;
        let spec: Spec = toml::Value::Table(spec_of(name, &tables, 0)?).try_into().map_err(|e| format!("cage preset `{name}`: {e}"))?;
        for (list, have, what) in [(&TRUNK[..], spec.trunk.keys().collect::<Vec<_>>(), "trunk"), (&LEG[..], spec.leg.keys().collect(), "leg"), (&ARM[..], spec.arm_loop.keys().collect(), "arm_loop")] {
            for n in &have {
                if !list.contains(&n.as_str()) {
                    return Err(format!("cage preset `{name}`: unknown {what} loop `{n}`; the loops are {}", list.join(", ")));
                }
            }
            for n in list {
                if !have.iter().any(|h| h == n) {
                    return Err(format!("cage preset `{name}`: {what} loop `{n}` is missing"));
                }
            }
        }
        let ys: Vec<f32> = TRUNK.iter().map(|n| spec.trunk[*n].y).collect();
        if ys.windows(2).any(|w| w[1] <= w[0]) || spec.crotch.y >= ys[0] {
            return Err(format!("cage preset `{name}`: the trunk loops must rise from crotch.y through {}", TRUNK.join(", ")));
        }
        out.push(spec);
    }
    Ok(out)
}

pub fn specs() -> &'static [Spec] {
    static ALL: LazyLock<Vec<Spec>> = LazyLock::new(|| parse(include_str!("../cage.toml")).unwrap_or_else(|e| panic!("cage.toml: {e}")));
    &ALL
}

static MADE: std::sync::Mutex<Vec<&'static Spec>> = std::sync::Mutex::new(Vec::new());

pub fn spec(name: &str) -> Option<&'static Spec> {
    specs().iter().find(|s| s.name == name).or_else(|| MADE.lock().ok()?.iter().find(|s| s.name == name).copied())
}

/// What a body says it is, on top of a preset: `legs`, the crotch's height as a part of the
/// whole (anime women are drawn about 0.47 to 0.55; fashion art to 0.57).
#[derive(Clone, Copy, Debug, Default)]
pub struct Intent {
    pub legs: Option<f32>,
}

pub const LEGS: (f32, f32) = (0.42, 0.6);

/// A body made from preset `base` to what `intent` says, kept for the rest of the run under the
/// name returned, which every lookup by name (`spec`, `figure::preset`) then finds. The legs
/// change length below the crotch and the trunk takes up the difference between the crotch and
/// the neck: the neck, the head and the height stay where the preset puts them.
pub fn derive(base: &str, intent: Intent) -> Result<String, String> {
    let from = spec(base).ok_or_else(|| format!("no body preset `{base}`"))?;
    let figure = figure::preset(base).ok_or_else(|| format!("no figure preset `{base}`"))?;
    let Some(legs) = intent.legs else { return Ok(base.to_string()) };
    if !(LEGS.0..=LEGS.1).contains(&legs) {
        return Err(format!("`legs = {legs}`: the crotch's height as a part of the whole, {} to {}", LEGS.0, LEGS.1));
    }
    let name = format!("{base}_legs{:03}", (legs * 1000.0).round() as i32);
    if spec(&name).is_some() {
        return Ok(name);
    }
    let c0 = from.crotch.y;
    let top = from.trunk["neck"].y;
    let map = |y: f32| if y <= c0 { y * legs / c0 } else if y < top { legs + (y - c0) * (top - legs) / (top - c0) } else { y };
    let mut s = from.clone();
    s.name = name.clone();
    s.base = Some(base.to_string());
    s.crotch.y = map(c0);
    for r in s.trunk.values_mut() {
        r.y = map(r.y);
    }
    s.hip_joint = map(from.hip_joint);
    s.knee_joint = map(from.knee_joint);
    // The figure's legs are set by its hip joint; the height its crotch lands at is found by
    // building it, so the joint is searched until the crotch is where `legs` says.
    let mut f = figure.clone();
    let knee_share = figure.knee_joint / figure.hip_joint;
    let crotch = |hip: f32| {
        let mut g = figure.clone();
        g.hip_joint = hip;
        g.knee_joint = hip * knee_share;
        figure::Mannequin::new(&g, figure::points()).crotch_ratio()
    };
    let (mut lo, mut hi) = (0.40f32, 0.75f32);
    for _ in 0..18 {
        let mid = 0.5 * (lo + hi);
        if crotch(mid) < legs { lo = mid } else { hi = mid }
    }
    f.hip_joint = 0.5 * (lo + hi);
    f.knee_joint = f.hip_joint * knee_share;
    let got = crotch(f.hip_joint);
    if (got - legs).abs() > 0.01 {
        return Err(format!("`legs = {legs}`: the {base} figure's crotch reaches only {got:.3} at its limits"));
    }
    figure::register(&name, f);
    MADE.lock().unwrap_or_else(|e| e.into_inner()).push(Box::leak(Box::new(s)));
    Ok(name)
}

impl Spec {
    /// The figure preset that carries the skeleton and the small hands and toes.
    pub fn figure_preset(&self) -> figure::Preset {
        let text = format!(
            "height = {}\nheads = {}\nhip_joint = {}\nknee_joint = {}\nshoulders = {}\nhips = {}\narm = {}\nneck = {}\narms_out = {}\nscale = {{ hand = {}, foot = {} }}\n",
            self.height, self.heads, self.hip_joint, self.knee_joint, self.shoulders, self.hips, self.arm, self.neck, self.arms_out, self.hand_size, self.foot_size
        );
        figure::preset_from(&text).expect("a cage preset makes a figure preset")
    }
}

// ---- The cage ---------------------------------------------------------------------------------

/// A closed quad mesh with a weight per bone at every vertex.
#[derive(Clone)]
pub struct Cage {
    pub positions: Vec<Vec3>,
    pub weights: Vec<Weights>,
    pub faces: Vec<[u32; 4]>,
}

impl Cage {
    fn add(&mut self, p: Vec3, w: Weights) -> u32 {
        self.positions.push(p);
        self.weights.push(w);
        self.positions.len() as u32 - 1
    }

    /// Quads between two closed rings of the same length.
    fn band(&mut self, a: &[u32], b: &[u32]) {
        let n = a.len();
        for i in 0..n {
            let j = (i + 1) % n;
            self.faces.push([a[i], a[j], b[j], b[i]]);
        }
    }

    /// Close a ring of 4k vertices with a k by k grid, its inside pushed `dome` along `out`.
    fn cap(&mut self, ring: &[u32], out: Vec3, dome: f32, place: impl Fn(Vec3) -> Vec3) {
        let k = ring.len() / 4;
        let boundary = |i: usize, j: usize| -> u32 {
            match (i, j) {
                (i, 0) => ring[i],
                (i, j) if i == k => ring[k + j],
                (i, j) if j == k => ring[3 * k - i],
                (_, j) => ring[(4 * k - j) % (4 * k)],
            }
        };
        let mut grid = vec![vec![0u32; k + 1]; k + 1];
        for (i, row) in grid.iter_mut().enumerate() {
            for (j, slot) in row.iter_mut().enumerate() {
                if i == 0 || j == 0 || i == k || j == k {
                    *slot = boundary(i, j);
                }
            }
        }
        for i in 1..k {
            for j in 1..k {
                let (u, v) = (i as f32 / k as f32, j as f32 / k as f32);
                let p = |a: u32| self.positions[a as usize];
                let coons = p(boundary(0, j)) * (1.0 - u) + p(boundary(k, j)) * u + p(boundary(i, 0)) * (1.0 - v) + p(boundary(i, k)) * v
                    - (p(boundary(0, 0)) * (1.0 - u) * (1.0 - v) + p(boundary(k, 0)) * u * (1.0 - v) + p(boundary(0, k)) * (1.0 - u) * v + p(boundary(k, k)) * u * v);
                let bump = (u * (1.0 - u) * v * (1.0 - v) * 16.0).sqrt();
                let w = ring.iter().fold([0.0; NB], |mut acc, &r| {
                    for (a, b) in acc.iter_mut().zip(&self.weights[r as usize]) {
                        *a += b / ring.len() as f32;
                    }
                    acc
                });
                grid[i][j] = self.add(place(coons + out * dome * bump), w);
            }
        }
        for i in 0..k {
            for j in 0..k {
                self.faces.push([grid[i][j], grid[i + 1][j], grid[i + 1][j + 1], grid[i][j + 1]]);
            }
        }
    }

    /// Drop vertices no face uses.
    fn compact(&mut self) {
        let mut used = vec![u32::MAX; self.positions.len()];
        let (mut positions, mut weights) = (Vec::new(), Vec::new());
        for f in &mut self.faces {
            for v in f.iter_mut() {
                if used[*v as usize] == u32::MAX {
                    used[*v as usize] = positions.len() as u32;
                    positions.push(self.positions[*v as usize]);
                    weights.push(self.weights[*v as usize]);
                }
                *v = used[*v as usize];
            }
        }
        self.positions = positions;
        self.weights = weights;
    }

    /// Turn every face the same way round, outward.
    fn orient(&mut self) {
        let mut by_edge: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
        for (i, f) in self.faces.iter().enumerate() {
            for c in 0..4 {
                let (a, b) = (f[c], f[(c + 1) % 4]);
                by_edge.entry((a.min(b), a.max(b))).or_default().push(i);
            }
        }
        let mut done = vec![false; self.faces.len()];
        for start in 0..self.faces.len() {
            if done[start] {
                continue;
            }
            done[start] = true;
            let mut stack = vec![start];
            while let Some(i) = stack.pop() {
                let f = self.faces[i];
                for c in 0..4 {
                    let (a, b) = (f[c], f[(c + 1) % 4]);
                    for &n in &by_edge[&(a.min(b), a.max(b))] {
                        if n == i || done[n] {
                            continue;
                        }
                        // A neighbour turned the same way runs the shared edge the other way.
                        let g = self.faces[n];
                        let same = (0..4).any(|d| g[d] == a && g[(d + 1) % 4] == b);
                        if same {
                            self.faces[n].reverse();
                        }
                        done[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        let volume: f32 = self
            .faces
            .iter()
            .map(|f| {
                let p = f.map(|v| self.positions[v as usize]);
                p[0].dot(p[1].cross(p[2])) + p[0].dot(p[2].cross(p[3]))
            })
            .sum();
        if volume < 0.0 {
            for f in &mut self.faces {
                f.reverse();
            }
        }
    }

    /// Edges with other than two faces: none on a closed surface.
    pub fn open_edges(&self) -> usize {
        let mut count: HashMap<(u32, u32), usize> = HashMap::new();
        for f in &self.faces {
            for c in 0..4 {
                let (a, b) = (f[c], f[(c + 1) % 4]);
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        count.values().filter(|&&n| n != 2).count()
    }
}

// ---- Catmull-Clark ----------------------------------------------------------------------------

/// One level of Catmull-Clark subdivision; the weights follow the same stencils.
pub fn subdivide(cage: &Cage) -> Cage {
    let n = cage.positions.len();
    let mut edges: HashMap<(u32, u32), usize> = HashMap::new();
    let mut edge_ends: Vec<(u32, u32)> = Vec::new();
    let mut edge_faces: Vec<Vec<usize>> = Vec::new();
    for (i, f) in cage.faces.iter().enumerate() {
        for c in 0..4 {
            let (a, b) = (f[c], f[(c + 1) % 4]);
            let key = (a.min(b), a.max(b));
            let e = *edges.entry(key).or_insert_with(|| {
                edge_ends.push(key);
                edge_faces.push(Vec::new());
                edge_ends.len() - 1
            });
            edge_faces[e].push(i);
        }
    }
    let face_p: Vec<Vec3> = cage.faces.iter().map(|f| f.iter().map(|&v| cage.positions[v as usize]).sum::<Vec3>() / 4.0).collect();
    let face_w: Vec<Weights> = cage.faces.iter().map(|f| avg(f.iter().map(|&v| &cage.weights[v as usize]))).collect();
    let mut out = Cage { positions: Vec::with_capacity(n + edge_ends.len() + face_p.len()), weights: Vec::new(), faces: Vec::new() };
    // Vertex points.
    let mut around_f: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, f) in cage.faces.iter().enumerate() {
        for &v in f {
            around_f[v as usize].push(i);
        }
    }
    let mut around_e: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (e, &(a, b)) in edge_ends.iter().enumerate() {
        around_e[a as usize].push(e);
        around_e[b as usize].push(e);
    }
    for v in 0..n {
        let k = around_f[v].len() as f32;
        let f = around_f[v].iter().map(|&i| face_p[i]).sum::<Vec3>() / k;
        let r = around_e[v].iter().map(|&e| (cage.positions[edge_ends[e].0 as usize] + cage.positions[edge_ends[e].1 as usize]) / 2.0).sum::<Vec3>() / around_e[v].len() as f32;
        out.positions.push((f + r * 2.0 + cage.positions[v] * (k - 3.0)) / k);
        let fw = avg(around_f[v].iter().map(|&i| &face_w[i]));
        let rw = avg(around_e[v].iter().flat_map(|&e| [&cage.weights[edge_ends[e].0 as usize], &cage.weights[edge_ends[e].1 as usize]]));
        out.weights.push(std::array::from_fn(|b| (fw[b] + 2.0 * rw[b] + (k - 3.0) * cage.weights[v][b]) / k));
    }
    // Edge points.
    for (e, &(a, b)) in edge_ends.iter().enumerate() {
        let fs = &edge_faces[e];
        let p = (cage.positions[a as usize] + cage.positions[b as usize] + fs.iter().map(|&i| face_p[i]).sum::<Vec3>()) / (2.0 + fs.len() as f32);
        out.positions.push(p);
        let w = avg([&cage.weights[a as usize], &cage.weights[b as usize]].into_iter().chain(fs.iter().map(|&i| &face_w[i])));
        out.weights.push(w);
    }
    let face0 = (n + edge_ends.len()) as u32;
    for (i, p) in face_p.iter().enumerate() {
        out.positions.push(*p);
        out.weights.push(face_w[i]);
    }
    for (i, f) in cage.faces.iter().enumerate() {
        let edge = |c: usize| {
            let (a, b) = (f[c % 4], f[(c + 1) % 4]);
            n as u32 + edges[&(a.min(b), a.max(b))] as u32
        };
        for c in 0..4 {
            out.faces.push([f[c], edge(c), face0 + i as u32, edge(c + 3)]);
        }
    }
    out
}

fn avg<'a>(list: impl Iterator<Item = &'a Weights>) -> Weights {
    let mut out = [0.0; NB];
    let mut count = 0.0f32;
    for w in list {
        for (a, b) in out.iter_mut().zip(w) {
            *a += b;
        }
        count += 1.0;
    }
    out.map(|v| v / count.max(1.0))
}

/// Where each vertex goes on the limit surface.
pub fn limit(cage: &Cage) -> Vec<Vec3> {
    let n = cage.positions.len();
    let (mut edge, mut diagonal, mut valence) = (vec![Vec3::ZERO; n], vec![Vec3::ZERO; n], vec![0.0f32; n]);
    for f in &cage.faces {
        for c in 0..4 {
            let v = f[c] as usize;
            edge[v] += cage.positions[f[(c + 1) % 4] as usize];
            diagonal[v] += cage.positions[f[(c + 2) % 4] as usize];
            valence[v] += 1.0;
        }
    }
    (0..n).map(|v| {
        let k = valence[v];
        (cage.positions[v] * k * k + edge[v] * 4.0 + diagonal[v]) / (k * (k + 5.0))
    }).collect()
}

/// Move the cage so that its limit surface passes through `targets` at its vertices.
fn fit(cage: &mut Cage, targets: &[Vec3], free: &[u32], rounds: usize) {
    for _ in 0..rounds {
        let now = limit(cage);
        for (i, (p, (t, l))) in cage.positions.iter_mut().zip(targets.iter().zip(&now)).enumerate() {
            if !free.contains(&(i as u32)) {
                *p += *t - *l;
            }
        }
    }
}

/// The smooth surface: `levels` subdivisions, moved onto the limit, with normals and the cage
/// weights carried through.
pub struct Smooth {
    pub mesh: Cage,
    pub normals: Vec<Vec3>,
}

pub fn smooth(cage: &Cage, levels: usize) -> Smooth {
    let mut mesh = cage.clone();
    for _ in 0..levels {
        mesh = subdivide(&mesh);
    }
    mesh.positions = limit(&mesh);
    let mut normals = vec![Vec3::ZERO; mesh.positions.len()];
    for f in &mesh.faces {
        let p = f.map(|v| mesh.positions[v as usize]);
        let n = (p[2] - p[0]).cross(p[3] - p[1]);
        for &v in f {
            normals[v as usize] += n;
        }
    }
    let normals = normals.into_iter().map(|n| n.normalize_or(Vec3::Y)).collect();
    Smooth { mesh, normals }
}

impl Smooth {
    /// Triangles with their corner normals, each quad split along its shorter diagonal.
    pub fn triangles(&self) -> Vec<Face> {
        let p = |v: u32| self.mesh.positions[v as usize];
        let n = |v: u32| self.normals[v as usize];
        self.corners().into_iter().map(|t| (t.map(p), t.map(n))).collect()
    }

    /// The vertices of `triangles`, in the same order.
    pub fn corners(&self) -> Vec<[u32; 3]> {
        let p = |v: u32| self.mesh.positions[v as usize];
        let mut out = Vec::with_capacity(self.mesh.faces.len() * 2);
        for f in &self.mesh.faces {
            let [a, b, c, d] = *f;
            let tris = if p(a).distance(p(c)) <= p(b).distance(p(d)) { [[a, b, c], [a, c, d]] } else { [[a, b, d], [b, c, d]] };
            out.extend(tris);
        }
        out
    }
}

// ---- Building the cage from a spec ------------------------------------------------------------

/// Metres from under the ankle to the ball of the foot on a 1.6 m figure (figure.rs).
const FOOT: f32 = 0.093;

/// Columns round the trunk: front middle 0, the left side 4, back 8, right 12.
const AROUND: usize = 16;

/// A superellipse loop of the trunk at column `k`, before the bust.
fn trunk_point(r: &Ring, k: usize, height: f32, square: f32) -> Vec3 {
    let t = std::f32::consts::PI * k as f32 / (AROUND / 2) as f32;
    let (s, c) = t.sin_cos();
    let bend = |v: f32| v.signum() * v.abs().powf(2.0 / square);
    let depth = if c >= 0.0 { r.front } else { r.back };
    vec3(-r.width / 2000.0 * bend(s), r.y * height, -depth / 1000.0 * bend(c))
}

/// How much of `bust.projection` each trunk loop carries: none at the fold under the bust, all
/// at the `bust` loop (the apex), a slope above it into the chest.
fn bust_share(ring: &str) -> f32 {
    match ring {
        "underbust" => 0.15,
        "bust_low" => 0.72,
        "bust" => 1.0,
        "chest" => 0.96,
        "upper_chest" => 0.45,
        _ => 0.0,
    }
}

/// How far the bust moves a point of a loop forward, given that loop's share.
fn bust_lift(b: &Bust, p: Vec3, share: f32) -> f32 {
    if p.z > 0.0 || b.projection <= 0.0 || share <= 0.0 {
        return 0.0;
    }
    // Full over the apex, a valley toward the midline (two mounds, not a shelf across the chest),
    // falling away outside.
    let (x, spacing) = (p.x.abs(), b.spacing / 1000.0);
    let across = if x < spacing {
        let t = 1.0 - x / spacing;
        // On the midline every loop carries 0.3 to 0.5 of the projection, so the valley runs
        // down between the two sides without a fold of its own under the cleavage: the fold is
        // under each side only.
        let middle = share.min(0.5).max(0.3) / share;
        1.0 - (1.0 - middle) * t * t
    } else {
        let dx = (x - spacing) / (b.size / 1000.0);
        (-(dx * dx)).exp()
    };
    b.projection / 1000.0 * share * across
}

/// A limb loop's point at angle `phi` (radians, 0 front, 90 degrees outer).
fn limb_point(centre: Vec3, front: Vec3, outer: Vec3, l: &Limb, phi: f32) -> Vec3 {
    let (s, c) = phi.sin_cos();
    let r = figure::reach([l.front, l.back, l.inner, l.outer].map(|v| v / 1000.0), c, s, 2.2);
    centre + (front * c + outer * s) * r
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn ellipsoid(p: Vec3, centre: Vec3, radii: Vec3) -> f32 {
    let q = (p - centre) / radii;
    let l = q.length();
    if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (q / radii).length() }
}

/// The figure's head: skull and jaw, as figure.rs makes it.
fn head_field(height: f32, head: f32, p: Vec3) -> f32 {
    let centre = vec3(0.0, height - head * 0.5, -0.004);
    let skull = ellipsoid(p, centre, vec3(head * 0.355, head * 0.5, head * 0.42));
    let jaw = ellipsoid(p, centre + vec3(0.0, -head * 0.2, -head * 0.07), vec3(head * 0.25, head * 0.27, head * 0.30));
    smin(skull, jaw, 0.03)
}

/// How far from `from` along `dir` the field turns positive; `from` must be inside.
fn exit(field: impl Fn(Vec3) -> f32, from: Vec3, dir: Vec3, most: f32) -> f32 {
    let (mut inside, mut a) = (0.0f32, 0.0f32);
    while a < most {
        let d = field(from + dir * a);
        if d > 0.0 {
            let mut outside = a;
            for _ in 0..24 {
                let m = (inside + outside) / 2.0;
                if field(from + dir * m) > 0.0 { outside = m } else { inside = m }
            }
            return (inside + outside) / 2.0;
        }
        inside = a;
        a += (-d * 0.7).max(0.0005);
    }
    most
}

/// The trunk heights of a spec in metres, with `upper_chest` between `chest` and `shoulder`.
struct Built {
    cage: Cage,
    /// The same cage without arms (the armholes closed), for the checks that leave them off.
    bare: Cage,
    /// Vertices of the full cage left free when it is fitted: the armhole's ring, so the arm's
    /// join to the chest is the subdivision's own curve rather than one pulled through points.
    free: Vec<u32>,
}

/// The skeleton of a spec.
pub fn skeleton(spec: &Spec) -> Skeleton {
    Skeleton::new(&spec.figure_preset())
}

fn build(spec: &Spec) -> Built {
    let sk = skeleton(spec);
    let j = &sk.joints;
    let h = spec.height;
    let head = h / spec.heads;
    let sc = h / 1.6;
    let mut cage = Cage { positions: Vec::new(), weights: Vec::new(), faces: Vec::new() };

    // Trunk weights by height: each bone's share peaks at the middle of its segment.
    let centres = [
        (HIPS, (j["hips"].y + j["spine"].y) / 2.0),
        (1, (j["spine"].y + j["chest"].y) / 2.0),
        (CHEST, (j["chest"].y + j["neck"].y) / 2.0),
        (NECK, (j["neck"].y + j["head"].y) / 2.0),
        (HEAD, j["head"].y + 0.08 * sc),
    ];
    let trunk_w = |y: f32| -> Weights {
        if y <= centres[0].1 {
            return only(HIPS);
        }
        for w in centres.windows(2) {
            if y <= w[1].1 {
                return mix(w[0].0, w[1].0, (y - w[0].1) / (w[1].1 - w[0].1));
            }
        }
        only(HEAD)
    };

    // ---- Trunk rings: 0 the leg loop, 1.. the written loops with upper_chest added.
    let mut rings: Vec<Ring> = TRUNK.iter().map(|n| spec.trunk[*n]).collect();
    let mut ring_names: Vec<&str> = TRUNK.to_vec();
    let (chest, shoulder) = (spec.trunk["chest"], spec.trunk["shoulder"]);
    let upper = Ring { y: (chest.y + shoulder.y) / 2.0, width: (chest.width + shoulder.width) / 2.0, front: (chest.front + shoulder.front) / 2.0, back: (chest.back + shoulder.back) / 2.0 };
    rings.insert(7, upper);
    ring_names.insert(7, "upper_chest");
    // The bust's lower pole, part way from the fold to the apex.
    let (under, bust) = (spec.trunk["underbust"], spec.trunk["bust"]);
    let k = 0.45;
    let low = Ring { y: under.y + (bust.y - under.y) * k, width: under.width + (bust.width - under.width) * k, front: under.front + (bust.front - under.front) * k, back: under.back + (bust.back - under.back) * k };
    rings.insert(5, low);
    ring_names.insert(5, "bust_low");
    // Ring numbers (with the leg loop as 0): the armhole spans A..A+2.
    let a = ring_names.iter().position(|n| *n == "chest").expect("a chest loop") + 1;
    let point_at = |r: &Ring, name: &str, k: usize| {
        let mut p = trunk_point(r, k, h, spec.square);
        p.z -= bust_lift(&spec.bust, p, bust_share(name));
        p
    };
    let mut grid: Vec<Vec<u32>> = Vec::new();

    // The leg loop: columns 0..=8 of the left side, mirrored, rising from the crotch to the hip.
    let crotch_y = spec.crotch.y * h;
    let seat = &rings[0];
    let thigh_axis = (j["LowerLeg"] - j["UpperLeg"]).normalize();
    let (leg_front, leg_outer) = figure::frame(thigh_axis, -Vec3::X);
    let leg_phi = |jj: usize| (330.0 + 30.0 * jj as f32).to_radians();
    let leg_ring = |name: &str| -> (Vec3, Limb) {
        let l = spec.leg[name];
        let i = LEG.iter().position(|n| *n == name).expect("a leg loop");
        let (from, to) = if i <= ON_THIGH { (j["UpperLeg"], j["LowerLeg"]) } else { (j["LowerLeg"], j["Foot"]) };
        (from.lerp(to, l.at), l)
    };
    // The leg loop crosses the side half way from the crotch to the seat loop.
    let side_rise = ((spec.trunk["seat"].y * h - crotch_y) * 0.55).max(0.02);
    let rise = |k: usize| -> f32 {
        let (m, c) = (spec.crotch.mound / 1000.0, spec.crotch.cleft / 1000.0);
        let ease = |t: f32| (1.0 - (std::f32::consts::PI * t).cos()) / 2.0;
        if k <= 4 { m + (side_rise - m) * ease(k as f32 / 4.0) } else { side_rise + (c - side_rise) * ease((k - 4) as f32 / 4.0) }
    };
    let (top_centre, top) = leg_ring("thigh_top");
    let mut row = vec![0u32; AROUND];
    for k in 0..=8 {
        let y = crotch_y + rise(k);
        let s = point_at(seat, "seat", k);
        let l = limb_point(top_centre, leg_front, leg_outer, &top, leg_phi(k));
        let mut p = s.lerp(l, 0.45);
        p.y = y;
        if k == 0 || k == 8 {
            p.x = 0.0;
        }
        let w = if k == 0 || k == 8 { let mut w = mix(HIPS, UPPER_LEG, 0.3); w[UPPER_LEG + 6] = 0.15; w[UPPER_LEG] = 0.15; w } else { mix(HIPS, UPPER_LEG, 0.45) };
        row[k] = cage.add(p, w);
        if k != 0 && k != 8 {
            row[AROUND - k] = cage.add(vec3(-p.x, p.y, p.z), mirrored(&w));
        }
    }
    grid.push(row);
    // The crotch: three vertices on the midline, front to back.
    let length = spec.crotch.length / 1000.0;
    let mut crotch_w = mix(HIPS, UPPER_LEG, 0.5);
    crotch_w[UPPER_LEG] = 0.25;
    crotch_w[UPPER_LEG + 6] = 0.25;
    let crotch: Vec<u32> = [(-0.5f32, 0.3 * spec.crotch.mound), (0.0, 0.0), (0.5, 0.3 * spec.crotch.cleft)]
        .iter()
        .map(|&(t, up)| cage.add(vec3(0.0, crotch_y + up / 1000.0, t * length), crotch_w))
        .collect();

    for (r, ring) in rings.iter().enumerate() {
        let mut row = vec![0u32; AROUND];
        for k in 0..=8 {
            let p = point_at(ring, ring_names[r], k);
            let w = trunk_w(p.y);
            row[k] = cage.add(p, w);
            if k != 0 && k != 8 {
                row[AROUND - k] = cage.add(vec3(-p.x, p.y, p.z), mirrored(&w));
            }
        }
        // The armhole's vertices carry some of the arm.
        if (a..=a + 2).contains(&(r + 1)) {
            for (k, side) in [(3usize, 0usize), (4, 0), (5, 0), (13, 6), (12, 6), (11, 6)] {
                let w = &mut cage.weights[row[k] as usize];
                let share = if r + 1 == a { 0.35 } else { 0.5 };
                for b in w.iter_mut() {
                    *b *= 1.0 - share;
                }
                w[UPPER_ARM + side] += share;
            }
        }
        grid.push(row);
    }
    let rows = grid.len();
    let mut bare = cage.clone();
    for (c, target) in [(&mut cage, true), (&mut bare, false)] {
        for r in 0..rows - 1 {
            for k in 0..AROUND {
                let hole = (r == a || r == a + 1) && [3, 4, 11, 12].contains(&k);
                if hole && target {
                    continue;
                }
                let k1 = (k + 1) % AROUND;
                c.faces.push([grid[r][k], grid[r][k1], grid[r + 1][k1], grid[r + 1][k]]);
            }
        }
    }

    // ---- Legs.
    let mut leg_rings: Vec<Vec<u32>> = Vec::new();
    let hip_loop: Vec<u32> = (0..=8).map(|k| grid[0][k]).chain([crotch[2], crotch[1], crotch[0]]).collect();
    let mut leg_targets: Vec<(Vec3, Weights)> = Vec::new();
    let mut left_rings: Vec<Vec<(Vec3, Weights)>> = Vec::new();
    for (i, name) in LEG.iter().enumerate() {
        let (centre, l) = leg_ring(name);
        let (from, to) = if i <= ON_THIGH { (j["UpperLeg"], j["LowerLeg"]) } else { (j["LowerLeg"], j["Foot"]) };
        let (front, outer) = figure::frame((to - from).normalize(), -Vec3::X);
        let w = match *name {
            "thigh_top" => mix(HIPS, UPPER_LEG, 0.8),
            "above_knee" => mix(UPPER_LEG, LOWER_LEG, 0.2),
            "knee" => mix(UPPER_LEG, LOWER_LEG, 0.5),
            "calf" => mix(UPPER_LEG, LOWER_LEG, 0.85),
            "ankle" => mix(LOWER_LEG, FOOT_BONE, 0.3),
            n if i <= ON_THIGH && n != "knee" => only(UPPER_LEG),
            _ => only(LOWER_LEG),
        };
        left_rings.push((0..12).map(|jj| {
            let mut p = limb_point(centre, front, outer, &l, leg_phi(jj));
            // Never past the midline: the thighs may touch, never cross.
            p.x = p.x.min(-0.002);
            (p, w)
        }).collect());
    }
    // The foot: rings turning from across the leg to across the foot, then a cap at the ball.
    let ankle = j["Foot"];
    let lf = FOOT * sc;
    let ankle_l = spec.leg["ankle"];
    let f = spec.foot;
    // (centre height m, forward as part of the foot, turn degrees, [top, sole, inner, outer] mm):
    // from across the ankle, down over the heel, to across the foot at the ball. The instep's
    // top stands `foot.instep` over the floor half way along.
    let ins = f.instep / 1000.0;
    // The second ring's front lies half way between the ankle's front and the instep in height,
    // so the top of the foot falls from the shin to the toes without a step.
    let ankle_top = 0.62 * ankle.y + ankle_l.front / 1000.0 * 28f32.to_radians().sin();
    let instep_front = (((ankle_top + ins) / 2.0 - 0.36 * ankle.y) / 55f32.to_radians().sin() * 1000.0).clamp(f.instep * 0.3, f.instep * 0.62);
    let foot_rings: [(f32, f32, f32, [f32; 4]); 4] = [
        // The heel bone stands out behind the Achilles: the second loop's back is the heel's
        // rounded back, the first's the rise from it into the hollow above.
        (0.62 * ankle.y, 0.0, 28.0, [ankle_l.front * 1.0, f.heel * 1.2, ankle_l.inner * 1.05, ankle_l.outer * 1.08]),
        (0.36 * ankle.y, 0.09, 55.0, [instep_front, f.heel * 1.05, f.width * 0.34, f.width * 0.38]),
        (0.5 * ins, 0.5, 84.0, [f.instep * 0.5, f.instep * 0.5, f.width * 0.45, f.width * 0.47]),
        (0.32 * ins, 0.92, 90.0, [f.instep * 0.34, f.instep * 0.32, f.width * 0.52, f.width * 0.47]),
    ];
    for (n, &(up, ahead, turn, r)) in foot_rings.iter().enumerate() {
        let centre = vec3(ankle.x, up, ankle.z - ahead * lf);
        let a = turn.to_radians();
        let front = vec3(0.0, a.sin(), -a.cos());
        let w = if n == 0 { mix(LOWER_LEG, FOOT_BONE, 0.7) } else { only(FOOT_BONE) };
        let l = Limb { at: 0.0, front: r[0], back: r[1], inner: r[2], outer: r[3] };
        left_rings.push((0..12).map(|jj| {
            let mut p = limb_point(centre, front, -Vec3::X, &l, leg_phi(jj));
            // Down to the floor softly: a hard clamp would leave a tight edge round the sole.
            let k = 0.005 * sc;
            p.y = 0.002 + k * (1.0 + ((p.y - 0.002) / k).exp()).ln();
            (p, w)
        }).collect());
    }
    let _ = &mut leg_targets;
    for side in [false, true] {
        let mut previous: Vec<u32> = if side {
            // The right leg's loop: the mirrored columns, the crotch shared.
            (0..=8).map(|k| grid[0][(AROUND - k) % AROUND]).chain([crotch[2], crotch[1], crotch[0]]).collect()
        } else {
            hip_loop.clone()
        };
        for ring in &left_rings {
            let ids: Vec<u32> = ring.iter().map(|(p, w)| if side { cage.add(vec3(-p.x, p.y, p.z), mirrored(w)) } else { cage.add(*p, *w) }).collect();
            cage.band(&previous, &ids);
            previous = ids;
        }
        let ball = vec3(if side { -ankle.x } else { ankle.x }, 0.03 * sc, ankle.z - 1.04 * lf);
        let _ = ball;
        cage.cap(&previous, -Vec3::Z, 0.02 * sc, |p| p);
        leg_rings.push(previous);
    }
    // The bare cage shares the trunk; copy the legs over so it is closed too.
    let legs_from = bare.positions.len();
    let _ = legs_from;

    // ---- Arms.
    let (ua, la, hand, tip) = (j["UpperArm"], j["LowerArm"], j["Hand"], j["MiddleProximal"]);
    let armpit_y = chest.y * h;
    let arm_loop = |name: &str| -> (Vec3, Vec3, Vec3, Limb, Weights) {
        let l = spec.arm_loop[name];
        let i = ARM.iter().position(|n| *n == name).expect("an arm loop");
        let (from, to) = if i < ON_UPPER_ARM { (ua, la) } else { (la, hand) };
        let (front, outer) = figure::frame((to - from).normalize(), -Vec3::X);
        let w = match name {
            "upper_arm" => mix(CHEST, UPPER_ARM, 0.85),
            "arm_low" => only(UPPER_ARM),
            "elbow" => mix(UPPER_ARM, LOWER_ARM, 0.5),
            "forearm" => mix(UPPER_ARM, LOWER_ARM, 0.85),
            "wrist" => mix(LOWER_ARM, HAND, 0.4),
            _ => only(LOWER_ARM),
        };
        (from.lerp(to, l.at), front, outer, l, w)
    };
    let mut arm_rings: Vec<Vec<(Vec3, Weights)>> = Vec::new();
    for name in ARM {
        let (centre, front, mut outer, l, w) = arm_loop(name);
        let axis = front.cross(outer).normalize();
        if name == "upper_arm" {
            // Tip the loop so that its inner side passes under the armpit.
            let limit = armpit_y - 0.03 * sc;
            let inner_y = |beta: f32| limb_point(centre, front, outer * beta.cos() + axis * beta.sin(), &l, 1.5 * std::f32::consts::PI).y;
            let (mut lo, mut hi) = (0.0f32, 1.3f32);
            if inner_y(0.0) > limit {
                let sign = if inner_y(0.1) < inner_y(0.0) { 1.0 } else { -1.0 };
                for _ in 0..30 {
                    let m = (lo + hi) / 2.0;
                    if inner_y(m * sign) > limit { lo = m } else { hi = m }
                }
                let beta = hi * sign;
                outer = outer * beta.cos() + axis * beta.sin();
            }
        }
        let mut ring: Vec<(Vec3, Weights)> = (0..8).map(|jj| (limb_point(centre, front, outer, &l, jj as f32 * std::f32::consts::FRAC_PI_4), w)).collect();
        if name == "upper_arm" {
            // The arm's inner side stands clear of the trunk's side below the armpit, so the two
            // part in a rounded hollow instead of leaving the armpit as one folded sheet.
            let side_at = |y: f32| {
                let r = rings.windows(2).find(|p| p[0].y * h <= y && y <= p[1].y * h).map_or(rings[rings.len() - 1], |p| {
                    let t = (y - p[0].y * h) / ((p[1].y - p[0].y) * h);
                    Ring { y: y / h, width: p[0].width + (p[1].width - p[0].width) * t, front: 0.0, back: 0.0 }
                });
                r.width / 2000.0
            };
            let gap = 0.02 * sc;
            let short = ring.iter().map(|(p, _)| side_at(p.y) + gap - (-p.x)).fold(0.0f32, f32::max);
            // The inner side moves the whole way, the outer (deltoid) side not at all.
            for (jj, (p, _)) in ring.iter_mut().enumerate() {
                let phi = jj as f32 * std::f32::consts::FRAC_PI_4;
                p.x -= short * (0.5 - 0.5 * phi.sin());
            }
        }
        arm_rings.push(ring);
    }
    // The arm ends at the wrist in a low dome; the hand (`hand_of`) is a piece of its own that
    // runs up over the forearm and covers it.
    let along = (tip - hand).normalize();
    let end_dome = 0.008 * sc;
    // The armhole's corners are drawn most of the way to the arm's own loop round the bone, so
    // the chest and the back run into the arm as one rounded cap. Left where the trunk puts
    // them, the surface sags in from the shoulder's top to the armpit, and the light draws a
    // shadow stroke down the back of the shoulder (`shoulder_strokes`). The sides go nearly all
    // the way, the upper corners most of it and the armpit's corners half, which keeps the
    // armpit's hollow. A raised deltoid loop between them was tried and made the strokes worse.
    let mut moved_armhole = Vec::new();
    let pulls = [(a + 1, 3usize, 0usize, 0.95f32), (a + 1, 5, 4, 0.95), (a + 2, 3, 1, 0.9), (a + 2, 5, 3, 0.9), (a, 3, 7, 0.5), (a, 5, 5, 0.5)];
    for (row, k, jj, f) in pulls {
        let id = grid[row][k];
        let was = cage.positions[id as usize];
        let to = arm_rings[0][jj].0;
        let now = was.lerp(vec3(to.x, was.y, to.z), f);
        cage.positions[id as usize] = now;
        let other = grid[row][AROUND - k];
        moved_armhole.push((id, was));
        moved_armhole.push((other, cage.positions[other as usize]));
        cage.positions[other as usize] = vec3(-now.x, now.y, now.z);
    }
    for side in [false, true] {
        let (k3, k4, k5) = if side { (13, 12, 11) } else { (3, 4, 5) };
        let mut previous: Vec<u32> = vec![grid[a + 1][k3], grid[a + 2][k3], grid[a + 2][k4], grid[a + 2][k5], grid[a + 1][k5], grid[a][k5], grid[a][k4], grid[a][k3]];
        for ring in &arm_rings {
            let ids: Vec<u32> = ring.iter().map(|(p, w)| if side { cage.add(vec3(-p.x, p.y, p.z), mirrored(w)) } else { cage.add(*p, *w) }).collect();
            cage.band(&previous, &ids);
            previous = ids;
        }
        let out = if side { vec3(-along.x, along.y, along.z) } else { along };
        cage.cap(&previous, out, end_dome, |p| p);
    }

    // ---- Neck into the head: four latitudes round the head's middle, and a cap on the crown.
    let centre = vec3(0.0, h - head * 0.5, -0.004);
    let field = |p: Vec3| head_field(h, head, p);
    let mut previous = grid[rows - 1].clone();
    let mut heads_rings = Vec::new();
    let head_point = |lat: f32, k: usize| {
        let (lat, t) = (lat.to_radians(), std::f32::consts::PI * k as f32 / 8.0);
        let d = vec3(-t.sin() * lat.cos(), lat.sin(), -t.cos() * lat.cos()).normalize();
        centre + d * exit(field, centre, d, 0.4)
    };
    // The throat: the neck carried straight up under the jaw before the head's underside turns
    // out to the chin, so the neck stands apart from the head below the jaw line instead of
    // running in one web from the collar to the chin.
    let neck_top = spec.trunk["neck"];
    let mut throat = vec![0u32; AROUND];
    for k in 0..=8 {
        let a = trunk_point(&neck_top, k, h, spec.square);
        let b = head_point(-48.0, k);
        // In front the column rises nearly to the chin's height; behind, it meets the skull.
        let front = (std::f32::consts::PI * k as f32 / 8.0).cos().max(0.0);
        let back = a.lerp(b, 0.5);
        let under = vec3(a.x, a.y + (b.y - a.y) * 0.8, a.z);
        let p = back.lerp(under, front * front);
        let w = mix(NECK, HEAD, 0.5);
        throat[k] = cage.add(p, w);
        if k != 0 && k != 8 {
            throat[AROUND - k] = cage.add(vec3(-p.x, p.y, p.z), w);
        }
    }
    cage.band(&previous, &throat);
    previous = throat;
    for lat in [-48.0f32, -14.0, 22.0, 56.0] {
        let mut row = vec![0u32; AROUND];
        for k in 0..=8 {
            let p = head_point(lat, k);
            row[k] = cage.add(p, only(HEAD));
            if k != 0 && k != 8 {
                row[AROUND - k] = cage.add(vec3(-p.x, p.y, p.z), only(HEAD));
            }
        }
        heads_rings.push(row.clone());
        cage.band(&previous, &row);
        previous = row;
    }
    let crown = previous.clone();
    cage.cap(&crown, Vec3::Y, 0.0, |p| {
        let d = (p - centre).normalize();
        centre + d * exit(field, centre, d, 0.4)
    });

    // The bare cage: the trunk without holes, the head and the legs as above, no arms.
    let mut bare_full = cage.clone();
    for (id, was) in moved_armhole {
        bare_full.positions[id as usize] = was;
    }
    bare_full.faces.retain(|f| {
        // Drop arm faces: any vertex whose weight is mostly an arm bone below the armhole.
        !f.iter().all(|&v| {
            let w = &cage.weights[v as usize];
            w[UPPER_ARM] + w[LOWER_ARM] + w[HAND] + w[UPPER_ARM + 6] + w[LOWER_ARM + 6] + w[HAND + 6] > 0.6
        })
    });
    let _ = bare;
    // Close the armholes: the four faces the full cage leaves out.
    for r in [a, a + 1] {
        for k in [3usize, 4, 11, 12] {
            let k1 = (k + 1) % AROUND;
            bare_full.faces.push([grid[r][k], grid[r][k1], grid[r + 1][k1], grid[r + 1][k]]);
        }
    }
    // Arm faces next to the armhole carry less than 0.6 of the arm on their loop side; remove
    // every face that touches an arm-only vertex.
    let arm_only: Vec<bool> = cage.weights.iter().map(|w| w[UPPER_ARM] + w[LOWER_ARM] + w[HAND] > 0.8 || w[UPPER_ARM + 6] + w[LOWER_ARM + 6] + w[HAND + 6] > 0.8).collect();
    bare_full.faces.retain(|f| !f.iter().any(|&v| arm_only[v as usize]));
    let _ = heads_rings;
    let free_at: Vec<Vec3> = (a..=a + 2).flat_map(|r| [3usize, 4, 5, 11, 12, 13].map(|k| cage.positions[grid[r][k] as usize])).collect();
    cage.compact();
    cage.orient();
    bare_full.compact();
    bare_full.orient();
    let free: Vec<u32> = (0..cage.positions.len() as u32).filter(|&i| free_at.contains(&cage.positions[i as usize])).collect();
    Built { cage, bare: bare_full, free }
}

/// A body type's cage fitted so its limit surface passes through the written loops, and the
/// same without arms.
pub struct Body {
    pub spec: Spec,
    pub cage: Cage,
    pub bare: Cage,
    pub skeleton: Skeleton,
    pub head: f32,
}

pub fn body(spec: &Spec) -> Body {
    let Built { mut cage, mut bare, free } = build(spec);
    // Cages are fitted against where they were placed: the loops are where the surface goes.
    // The arm faces in the bare cage were dropped and its armhole closed from the same points,
    // so both fit to their own vertices.
    let targets = cage.positions.clone();
    fit(&mut cage, &targets, &free, 12);
    let targets = bare.positions.clone();
    fit(&mut bare, &targets, &[], 12);
    let skeleton = skeleton(spec);
    Body { head: spec.height / spec.heads, spec: spec.clone(), cage, bare, skeleton }
}

// ---- A mesh as a distance field ---------------------------------------------------------------

/// A closed triangle mesh answering "how far, and inside or out" for the outline checks.
pub struct MeshField {
    tris: Vec<[Vec3; 3]>,
    low: Vec3,
    cell: f32,
    dims: [usize; 3],
    cells: Vec<Vec<u32>>,
    /// Per cell, how many rings of cells round it hold no triangle (Chebyshev, capped at
    /// `EMPTY_CAP`): `nearest` starts its search there.
    empty: Vec<u8>,
    column: f32,
    columns: [usize; 2],
    stacks: Vec<Vec<u32>>,
    /// Per cell: the distance from its middle to the middle of the nearest cell holding a
    /// triangle, in metres (a Euclidean distance transform): within half a cell's diagonal
    /// of the true distance, however far out.
    edt: Vec<f32>,
}

/// Past this many empty rings a cell says only "this many or more".
const EMPTY_CAP: u8 = 64;

/// The Chebyshev distance, in cells, from every cell to the nearest one holding a triangle,
/// capped: one pass along each axis of `min over k of max(d(k), |i - k|)`.
fn empty_rings(cells: &[Vec<u32>], dims: [usize; 3]) -> Vec<u8> {
    let cap = EMPTY_CAP as usize;
    let mut d: Vec<u8> = cells.iter().map(|c| if c.is_empty() { EMPTY_CAP } else { 0 }).collect();
    let index = |x: usize, y: usize, z: usize| (z * dims[1] + y) * dims[0] + x;
    for axis in 0..3 {
        let n = dims[axis];
        let mut line = vec![0u8; n];
        let mut out = vec![0u8; n];
        let (a, b) = match axis {
            0 => (1, 2),
            1 => (0, 2),
            _ => (0, 1),
        };
        for j in 0..dims[b] {
            for i in 0..dims[a] {
                let at = |k: usize| {
                    let mut c = [0usize; 3];
                    c[axis] = k;
                    c[a] = i;
                    c[b] = j;
                    index(c[0], c[1], c[2])
                };
                for k in 0..n {
                    line[k] = d[at(k)];
                }
                for k in 0..n {
                    let mut best = line[k] as usize;
                    for off in 1..best.min(cap) {
                        let here = [k.checked_sub(off), Some(k + off).filter(|&q| q < n)];
                        for q in here.into_iter().flatten() {
                            best = best.min((line[q] as usize).max(off));
                        }
                        if best <= off {
                            break;
                        }
                    }
                    out[k] = best.min(cap) as u8;
                }
                for k in 0..n {
                    d[at(k)] = out[k];
                }
            }
        }
    }
    d
}

fn closest(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    // Ericson, Real-Time Collision Detection 5.1.5.
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

impl MeshField {
    pub fn new(tris: Vec<[Vec3; 3]>) -> MeshField {
        let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
        for t in &tris {
            for p in t {
                low = low.min(*p);
                high = high.max(*p);
            }
        }
        let cell = 0.006;
        low -= Vec3::splat(cell * 2.0);
        high += Vec3::splat(cell * 2.0);
        let dims = ((high - low) / cell).ceil().as_uvec3().to_array().map(|v| v as usize + 1);
        let mut cells = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        let column = 0.004;
        let columns = [((high.x - low.x) / column).ceil() as usize + 1, ((high.z - low.z) / column).ceil() as usize + 1];
        let mut stacks = vec![Vec::new(); columns[0] * columns[1]];
        for (i, t) in tris.iter().enumerate() {
            let (a, b) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let (ca, cb) = (((a - low) / cell).as_uvec3(), ((b - low) / cell).as_uvec3());
            for z in ca.z..=cb.z {
                for y in ca.y..=cb.y {
                    for x in ca.x..=cb.x {
                        cells[(z as usize * dims[1] + y as usize) * dims[0] + x as usize].push(i as u32);
                    }
                }
            }
            let (xa, xb) = (((a.x - low.x) / column) as usize, ((b.x - low.x) / column) as usize);
            let (za, zb) = (((a.z - low.z) / column) as usize, ((b.z - low.z) / column) as usize);
            for z in za..=zb {
                for x in xa..=xb {
                    stacks[z * columns[0] + x].push(i as u32);
                }
            }
        }
        let empty = empty_rings(&cells, dims);
        let edt = euclidean(&cells, dims).into_iter().map(|d| d.sqrt() * cell).collect();
        MeshField { tris, low, cell, dims, cells, empty, column, columns, stacks, edt }
    }

    fn cell_of(&self, p: Vec3) -> Option<usize> {
        let c = ((p - self.low) / self.cell).floor();
        if c.x < 0.0 || c.y < 0.0 || c.z < 0.0 {
            return None;
        }
        let (x, y, z) = (c.x as usize, c.y as usize, c.z as usize);
        (x < self.dims[0] && y < self.dims[1] && z < self.dims[2]).then(|| (z * self.dims[1] + y) * self.dims[0] + x)
    }

    /// A lower bound of the distance to the mesh, in steps of a cell (0 near it).
    pub fn lower_bound(&self, p: Vec3) -> f32 {
        let outside = (self.low - p).max(p - (self.low + Vec3::new(self.dims[0] as f32, self.dims[1] as f32, self.dims[2] as f32) * self.cell)).max(Vec3::ZERO).length();
        match self.cell_of(p) {
            Some(i) => (self.empty[i] as f32 - 1.0).max(0.0) * self.cell,
            None => outside,
        }
    }

    /// A smooth estimate of the distance to the mesh far from it (within about a cell and a
    /// half), unsigned: the empty-cell radius blended between cell centres.
    pub fn far(&self, p: Vec3) -> f32 {
        // Blended between the middles of the eight cells round `p`; outside the grid, the
        // nearest cell's value and the way out to it.
        let g = (p - self.low) / self.cell - Vec3::splat(0.5);
        let top = Vec3::new(self.dims[0] as f32 - 1.0, self.dims[1] as f32 - 1.0, self.dims[2] as f32 - 1.0);
        let inside = g.clamp(Vec3::ZERO, top);
        let out = (g - inside).length() * self.cell;
        let base = inside.floor().min(top - Vec3::ONE).max(Vec3::ZERO);
        let t = inside - base;
        let mut sum = 0.0;
        for k in 0..8 {
            let o = [(k & 1) as usize, ((k >> 1) & 1) as usize, ((k >> 2) & 1) as usize];
            let w = (if o[0] > 0 { t.x } else { 1.0 - t.x }) * (if o[1] > 0 { t.y } else { 1.0 - t.y }) * (if o[2] > 0 { t.z } else { 1.0 - t.z });
            let (x, y, z) = ((base.x as usize + o[0]).min(self.dims[0] - 1), (base.y as usize + o[1]).min(self.dims[1] - 1), (base.z as usize + o[2]).min(self.dims[2] - 1));
            sum += w * self.edt[(z * self.dims[1] + y) * self.dims[0] + x];
        }
        sum + out
    }

    /// Inside: an odd number of crossings straight up.
    pub fn inside(&self, p: Vec3) -> bool {
        // Off any exact line the mesh may have vertices on.
        let (x, z) = (p.x + 1.37e-6, p.z + 2.71e-6);
        let (cx, cz) = ((x - self.low.x) / self.column, (z - self.low.z) / self.column);
        if cx < 0.0 || cz < 0.0 || cx as usize >= self.columns[0] || cz as usize >= self.columns[1] {
            return false;
        }
        // Counted both up and down the column. Where the skin folds into itself (a bust over a
        // belly, a thigh into the other) one way passes the fold and its count is off by one;
        // the two then disagree, and the way with fewer crossings is believed.
        let (mut above, mut below) = (0, 0);
        for &i in &self.stacks[cz as usize * self.columns[0] + cx as usize] {
            let [a, b, c] = self.tris[i as usize];
            let det = (b.x - a.x) * (c.z - a.z) - (c.x - a.x) * (b.z - a.z);
            if det.abs() < 1e-14 {
                continue;
            }
            let u = ((x - a.x) * (c.z - a.z) - (c.x - a.x) * (z - a.z)) / det;
            let v = ((b.x - a.x) * (z - a.z) - (x - a.x) * (b.z - a.z)) / det;
            if u < 0.0 || v < 0.0 || u + v > 1.0 {
                continue;
            }
            let y = a.y + u * (b.y - a.y) + v * (c.y - a.y);
            if y > p.y {
                above += 1;
            } else {
                below += 1;
            }
        }
        if above % 2 == below % 2 { above % 2 == 1 } else if above <= below { above % 2 == 1 } else { below % 2 == 1 }
    }

    /// Signed distance, negative inside, searched out to `reach` metres; `None` past that.
    pub fn distance_within(&self, p: Vec3, reach: f32) -> Option<f32> {
        self.nearest(p, reach).map(|(_, d)| if self.inside(p) { -d } else { d })
    }

    /// The triangle nearest `p` within `reach` metres and its (unsigned) distance.
    pub fn nearest(&self, p: Vec3, reach: f32) -> Option<(usize, f32)> {
        let c = ((p - self.low) / self.cell).floor();
        let (cx, cy, cz) = (c.x as i64, c.y as i64, c.z as i64);
        let mut best = f32::MAX;
        let mut which = 0usize;
        let rings = (reach / self.cell).ceil() as i64 + 1;
        // Rings with no triangle in them change nothing: start at the first that may have one.
        // Off the grid, every cell is at least as far as from the nearest cell on it.
        let on = [cx, cy, cz].map(|v| v.max(0)).map(|v| v);
        let on = [0, 1, 2].map(|k| on[k].min(self.dims[k] as i64 - 1));
        let off = (cx - on[0]).abs().max((cy - on[1]).abs()).max((cz - on[2]).abs());
        let first = off.max(self.empty[(on[2] as usize * self.dims[1] + on[1] as usize) * self.dims[0] + on[0] as usize] as i64);
        if first > rings {
            return None;
        }
        for r in first..=rings {
            for dz in -r..=r {
                for dy in -r..=r {
                    // Only the shell of the ring: inside a face of the cube just its two ends,
                    // in the same order the whole row would give them.
                    let face = dz.abs() == r || dy.abs() == r;
                    let step = if face || r == 0 { 1 } else { 2 * r as usize };
                    for dx in (-r..=r).step_by(step) {
                        let (x, y, z) = (cx + dx, cy + dy, cz + dz);
                        if x < 0 || y < 0 || z < 0 || x as usize >= self.dims[0] || y as usize >= self.dims[1] || z as usize >= self.dims[2] {
                            continue;
                        }
                        let list = &self.cells[(z as usize * self.dims[1] + y as usize) * self.dims[0] + x as usize];
                        if list.is_empty() {
                            continue;
                        }
                        // A cell whose box is further than the nearest found holds nothing nearer.
                        if best < f32::MAX {
                            let corner = self.low + Vec3::new(x as f32, y as f32, z as f32) * self.cell;
                            let gap = (corner - p).max(p - corner - Vec3::splat(self.cell)).max(Vec3::ZERO);
                            if gap.length_squared() >= best {
                                continue;
                            }
                        }
                        for &i in list {
                            let d = closest(p, self.tris[i as usize]).distance_squared(p);
                            if d < best {
                                best = d;
                                which = i as usize;
                            }
                        }
                    }
                }
            }
            // Every cell not yet searched is at least `r` cells away.
            if best < f32::MAX && best.sqrt() <= r as f32 * self.cell {
                return Some((which, best.sqrt().max(1e-7)));
            }
        }
        None
    }

    /// The point of the mesh nearest `p`, if any is within `reach`, and how far it is.
    pub fn closest_point(&self, p: Vec3, reach: f32) -> Option<(Vec3, f32)> {
        self.nearest(p, reach).map(|(t, d)| (closest(p, self.tris[t]), d))
    }

    pub fn triangles(&self) -> &[[Vec3; 3]] {
        &self.tris
    }

    /// Signed distance, negative inside; past one cell away it says only "a cell or more".
    pub fn distance(&self, p: Vec3) -> f32 {
        let c = ((p - self.low) / self.cell).floor();
        let mut best = f32::MAX;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y, z) = (c.x as i64 + dx, c.y as i64 + dy, c.z as i64 + dz);
                    if x < 0 || y < 0 || z < 0 || x as usize >= self.dims[0] || y as usize >= self.dims[1] || z as usize >= self.dims[2] {
                        continue;
                    }
                    for &i in &self.cells[(z as usize * self.dims[1] + y as usize) * self.dims[0] + x as usize] {
                        best = best.min(closest(p, self.tris[i as usize]).distance_squared(p));
                    }
                }
            }
        }
        let d = if best == f32::MAX { self.cell * 1.5 } else { best.sqrt().min(self.cell * 1.5) };
        if self.inside(p) { -d.max(1e-7) } else { d.max(1e-7) }
    }
}


/// Squared distances, in cells, from each cell to the nearest cell holding a triangle
/// (Felzenszwalb and Huttenlocher's transform, one axis at a time).
fn euclidean(cells: &[Vec<u32>], dims: [usize; 3]) -> Vec<f32> {
    const FAR: f32 = 1e12;
    let [nx, ny, nz] = dims;
    let mut d: Vec<f32> = cells.iter().map(|c| if c.is_empty() { FAR } else { 0.0 }).collect();
    let line = |f: &[f32], out: &mut [f32], v: &mut Vec<usize>, z: &mut Vec<f32>| {
        let n = f.len();
        v.clear();
        z.clear();
        for q in 0..n {
            if f[q] >= FAR {
                continue;
            }
            loop {
                let Some(&p) = v.last() else { break };
                let s = ((f[q] + (q * q) as f32) - (f[p] + (p * p) as f32)) / (2.0 * (q as f32 - p as f32));
                if s <= *z.last().unwrap() {
                    v.pop();
                    z.pop();
                } else {
                    z.push(s);
                    break;
                }
            }
            if v.is_empty() {
                z.push(f32::MIN);
            }
            v.push(q);
        }
        if v.is_empty() {
            out.fill(FAR);
            return;
        }
        // z[i] is where parabola v[i] starts to be the lowest.
        let mut k = 0;
        for q in 0..n {
            while k + 1 < v.len() && z[k + 1] < q as f32 {
                k += 1;
            }
            let p = v[k];
            out[q] = f[p] + ((q as f32 - p as f32) * (q as f32 - p as f32));
        }
    };
    let (mut v, mut zs) = (Vec::new(), Vec::new());
    let longest = nx.max(ny).max(nz);
    let (mut f, mut out) = (vec![0.0; longest], vec![0.0; longest]);
    let at = |x: usize, y: usize, z: usize| (z * ny + y) * nx + x;
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                f[x] = d[at(x, y, z)];
            }
            line(&f[..nx], &mut out[..nx], &mut v, &mut zs);
            for x in 0..nx {
                d[at(x, y, z)] = out[x];
            }
        }
    }
    for z in 0..nz {
        for x in 0..nx {
            for y in 0..ny {
                f[y] = d[at(x, y, z)];
            }
            line(&f[..ny], &mut out[..ny], &mut v, &mut zs);
            for y in 0..ny {
                d[at(x, y, z)] = out[y];
            }
        }
    }
    for y in 0..ny {
        for x in 0..nx {
            for z in 0..nz {
                f[z] = d[at(x, y, z)];
            }
            line(&f[..nz], &mut out[..nz], &mut v, &mut zs);
            for z in 0..nz {
                d[at(x, y, z)] = out[z];
            }
        }
    }
    d
}

// ---- The figure's checks, on any field --------------------------------------------------------

/// The outline checks and proportions of figure.rs, read off any surface given as a field
/// (part 3 there: no arms). Checked against the figure's own on its field (tests).
pub struct Probe<'a> {
    pub field: &'a (dyn Fn(Vec3) -> f32 + Sync),
    pub joints: BTreeMap<&'static str, Vec3>,
    pub height: f32,
    pub head: f32,
    /// The toes' size, times the standard foot's width (figure.rs `Toes::scale`).
    pub toes: f32,
    outlines: std::sync::OnceLock<Vec<(&'static str, f32, Vec<f32>)>>,
    crotch: std::sync::OnceLock<f32>,
}

const ROW: f32 = 0.004;

impl<'a> Probe<'a> {
    pub fn new(field: &'a (dyn Fn(Vec3) -> f32 + Sync), m: &Mannequin, head: f32) -> Probe<'a> {
        let foot = &m.lofts[3];
        let (_, a, b, start) = foot.segments[0];
        let r = foot.profile.at(start + 1.02 * a.distance(b));
        Probe { field, joints: m.skeleton.joints.clone(), height: m.skeleton.height, head, toes: (r[2] + r[3]) / 2.0 / 0.0455, outlines: Default::default(), crotch: Default::default() }
    }

    fn f(&self, p: Vec3) -> f32 {
        (self.field)(p)
    }

    pub fn outlines(&self) -> &Vec<(&'static str, f32, Vec<f32>)> {
        self.outlines.get_or_init(|| {
            let j = &self.joints;
            let (ankle, shoulder) = (j["Foot"].y, j["UpperArm"].y);
            let line = |from: Vec3, direction: Vec3, beyond: f32| {
                let (mut a, mut last) = (0.34, 0.34);
                let floor = beyond.max(-0.02);
                loop {
                    let d = self.f(from + direction * a);
                    if d < 0.0 {
                        let (mut inside, mut outside) = (a, last);
                        for _ in 0..9 {
                            let middle = (inside + outside) / 2.0;
                            if self.f(from + direction * middle) < 0.0 { inside = middle } else { outside = middle }
                        }
                        return Some(inside);
                    }
                    if a <= floor {
                        return None;
                    }
                    last = a;
                    a = (a - (d * 0.5).clamp(0.002, 0.02)).max(floor);
                }
            };
            let reach = |y: f32, direction: Vec3, across: Vec3| {
                let at = |offset: f32| vec3(0.0, y, 0.0) + across * offset;
                let (mut best, mut offset) = (f32::MIN, 0.0);
                for i in -24..=24 {
                    if let Some(a) = line(at(i as f32 * 0.008), direction, best)
                        && a > best
                    {
                        (best, offset) = (a, i as f32 * 0.008);
                    }
                }
                for step in [0.002, 0.0005] {
                    let centre = offset;
                    for i in -4..=4 {
                        if let Some(a) = line(at(centre + i as f32 * step), direction, best - 0.001)
                            && a > best
                        {
                            (best, offset) = (a, centre + i as f32 * step);
                        }
                    }
                }
                best
            };
            let inner = |y: f32| {
                let mut nearest = 0.2f32;
                for i in -40..=40 {
                    let at = |a: f32| vec3(-a, y, i as f32 * 0.002);
                    let (mut a, mut last) = (0.0, 0.0);
                    loop {
                        let d = self.f(at(a));
                        if d < 0.0 {
                            let (mut outside, mut inside) = (last, a);
                            for _ in 0..8 {
                                let middle = (inside + outside) / 2.0;
                                if self.f(at(middle)) < 0.0 { inside = middle } else { outside = middle }
                            }
                            nearest = nearest.min(inside);
                            break;
                        }
                        if a >= nearest {
                            break;
                        }
                        last = a;
                        a = (a + (d * 0.5).clamp(0.002, 0.02)).min(nearest);
                    }
                }
                nearest
            };
            let rows = |from: f32, to: f32, read: &(dyn Fn(f32) -> f32 + Sync)| -> Vec<f32> {
                let n = ((to - from) / ROW) as usize + 1;
                let mut out = vec![0.0; n];
                let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
                std::thread::scope(|s| {
                    for (c, chunk) in out.chunks_mut(n.div_ceil(workers).max(1)).enumerate() {
                        let first = c * n.div_ceil(workers).max(1);
                        s.spawn(move || {
                            for (i, v) in chunk.iter_mut().enumerate() {
                                *v = read(from + (first + i) as f32 * ROW);
                            }
                        });
                    }
                });
                out
            };
            let low = ankle + 0.05;
            vec![
                ("side", low, rows(low, shoulder - 0.06, &|y| reach(y, -Vec3::X, Vec3::Z))),
                ("inner_leg", low, rows(low, self.crotch_ratio() * self.height - 0.03, &inner)),
                ("back", low, rows(low, shoulder, &|y| reach(y, Vec3::Z, Vec3::X))),
                ("front", low, rows(low, shoulder, &|y| reach(y, -Vec3::Z, Vec3::X))),
            ]
        })
    }

    pub fn crotch_ratio(&self) -> f32 {
        *self.crotch.get_or_init(|| {
            let seen = |y: f32| (-15..=15).map(|i| self.f(vec3(0.0, y, i as f32 * 0.01))).fold(f32::MAX, f32::min);
            let top = self.joints["UpperLeg"].y + 0.05;
            let (mut low, mut y) = (0.25f32, 0.25f32);
            while y < top && seen(y) >= 0.0 {
                low = y;
                y += 0.002;
            }
            for _ in 0..8 {
                let middle = (low + y) / 2.0;
                if seen(middle) >= 0.0 { low = middle } else { y = middle }
            }
            y / self.height
        })
    }

    fn ball_line(&self) -> f32 {
        self.joints["Foot"].z - 1.07 * FOOT * self.height / 1.6
    }

    pub fn proportions(&self) -> Vec<(&'static str, f32)> {
        let j = &self.joints;
        let h = self.height;
        let head = self.head;
        let scale = h / 1.6;
        let tip = 0.147 * (h / 1.6 * 1.05);
        let arm = j["UpperArm"].distance(j["LowerArm"]) + j["LowerArm"].distance(j["Hand"]) + tip;
        let (hip, knee, ankle) = (j["UpperLeg"].y, j["LowerLeg"].y, j["Foot"].y);
        let outlines = self.outlines();
        let side = outlines.iter().find(|o| o.0 == "side").expect("a side outline");
        let band = |from: f32, to: f32, pick: fn(f32, f32) -> f32, start: f32| {
            side.2.iter().enumerate().filter(|(i, _)| (from..=to).contains(&(side.1 + *i as f32 * ROW))).fold(start, |a, (_, v)| pick(a, *v))
        };
        let hips = 2.0 * band(0.45 * h, 0.62 * h, f32::max, 0.0);
        let waist = 2.0 * band(hip + 0.05 * h, j["chest"].y, f32::min, f32::MAX);
        let waist_y = side.2.iter().enumerate()
            .map(|(i, v)| (side.1 + i as f32 * ROW, *v))
            .filter(|(y, _)| (hip + 0.05 * h..=j["chest"].y).contains(y))
            .fold((0.0f32, f32::MAX), |a, b| if b.1 < a.1 { b } else { a }).0;
        let crotch = self.crotch_ratio();
        let shoulder_y = j["UpperArm"].y / h;
        let heel = j["Foot"].z + 0.34 * FOOT * scale;
        let foot = heel - (self.ball_line() - 0.065 * self.toes);
        let top_at = |z: f32| {
            let mut y = 0.16 * scale;
            while y > 0.0 && self.f(vec3(j["Foot"].x, y, z)) >= 0.0 {
                y -= 0.001;
            }
            y
        };
        let instep = (0..8).map(|i| top_at(j["Foot"].z - (0.04 + 0.008 * i as f32) * scale)).fold(0.0f32, f32::max);
        let inner = outlines.iter().find(|o| o.0 == "inner_leg").expect("an inner outline");
        let width = |y: f32| {
            let i = (((y - inner.1) / ROW).round() as usize).min(inner.2.len() - 1);
            let o = (((y - side.1) / ROW).round() as usize).min(side.2.len() - 1);
            side.2[o] - inner.2[i]
        };
        let calf_w = (0..20).map(|i| width(ankle + 0.12 * scale + i as f32 * ROW)).fold(0.0f32, f32::max);
        let ankle_w = (0..12).map(|i| width(ankle + 0.02 * scale + i as f32 * ROW)).fold(f32::MAX, f32::min);
        vec![
            ("instep", instep / foot),
            ("ankle_calf", ankle_w / calf_w),
            ("heads", h / head),
            ("crotch", crotch),
            ("hip", hip / h),
            ("knee", knee / h),
            ("shoulder", 2.0 * j["UpperArm"].x.abs() / h),
            ("hip_width", hips / h),
            ("waist_hip", waist / hips),
            ("thigh_shin", (hip - knee) / (knee - ankle)),
            ("arm", arm / h),
            ("neck", (h - head - j["UpperArm"].y) / h),
            ("shoulder_height", shoulder_y),
            ("waist_height", waist_y / h),
            ("shoulder_waist", shoulder_y - waist_y / h),
            ("waist_crotch", waist_y / h - crotch),
            ("torso_leg", (shoulder_y - crotch) / crotch),
            ("hand_head", tip / head),
            ("foot_head", foot / head),
        ]
    }

    fn place(&self, y: f32) -> &'static str {
        let j = &self.joints;
        let (knee, hip, chest) = (j["LowerLeg"].y, j["UpperLeg"].y, j["chest"].y);
        match y {
            y if y < knee - 0.22 => "ankle",
            y if y < knee - 0.05 => "calf",
            y if y < knee + 0.06 => "knee",
            y if y < hip - 0.10 => "thigh",
            y if y < hip + 0.05 => "buttock and hip",
            y if y < chest => "waist",
            y if y < chest + 0.13 => "chest and ribs",
            _ => "shoulder",
        }
    }

    pub fn flaws(&self) -> Vec<figure::Flaw> {
        use figure::Flaw;
        let mut out = Vec::new();
        for (edge, low, values) in self.outlines() {
            let (edge, low) = (*edge, *low);
            for (row, kind, degrees) in figure::judge(values) {
                let height = low + row as f32 * ROW;
                let place = self.place(height);
                let chest = self.joints["chest"].y;
                let bust = edge == "front" && (chest - 0.04..chest + 0.17).contains(&height);
                let calf = edge == "back" && place == "calf";
                let buttock = edge == "back" && place == "buttock and hip" && height < self.joints["UpperLeg"].y;
                if kind == "corner" && (bust && degrees < 60.0 || (calf || buttock) && degrees < 30.0) {
                    continue;
                }
                out.push(Flaw { edge, place, height_m: (height * 1000.0).round() / 1000.0, kind, degrees: degrees.round() });
            }
            if edge == "side" {
                out.extend(self.hip_flaws(low, values));
            }
        }
        out.extend(self.crotch_flaws());
        out.extend(self.thigh_flaws());
        out.extend(self.wobble_flaws());
        out
    }

    pub fn smooth_spans(&self) -> Vec<(&'static str, f32, f32, usize)> {
        let j = &self.joints;
        let (chest, knee, hip) = (j["chest"].y, j["LowerLeg"].y, j["UpperLeg"].y);
        let waist = hip + 0.19 * self.height / 1.6;
        vec![("side", knee, waist, 9), ("front", chest - 0.06, chest + 0.2, 3), ("back", knee, waist, 8), ("front", knee, waist, 7)]
    }

    /// `(outline, from, sign changes, largest curvature)` of each smooth span.
    pub fn wobble(&self) -> Vec<(&'static str, f32, usize, f32)> {
        let outlines = self.outlines();
        self.smooth_spans()
            .into_iter()
            .filter_map(|(edge, from, to, _)| {
                let (_, low, values) = outlines.iter().find(|o| o.0 == edge)?;
                let (changes, spike) = figure::wobble(&figure::outline_curvature(*low, values, from, to));
                Some((edge, from, changes, spike))
            })
            .collect()
    }

    fn wobble_flaws(&self) -> Vec<figure::Flaw> {
        let mut out = Vec::new();
        for ((edge, from, changes, spike), (_, _, _, allowed)) in self.wobble().into_iter().zip(self.smooth_spans()) {
            if changes > allowed {
                out.push(figure::Flaw { edge, place: "outline_wobble", height_m: (from * 1000.0).round() / 1000.0, kind: "outline_wobble", degrees: changes as f32 });
            }
            if spike > 30.0 {
                out.push(figure::Flaw { edge, place: "outline_wobble", height_m: (from * 1000.0).round() / 1000.0, kind: "outline_spike", degrees: spike.round() });
            }
        }
        out
    }

    pub fn thigh_section(&self, t: f32) -> Vec<(f32, f32)> {
        let j = &self.joints;
        let (hip, knee) = (j["UpperLeg"], j["LowerLeg"]);
        let c = hip.lerp(knee, t);
        (0..36)
            .map(|k| {
                let a = (k as f32 * 10.0).to_radians();
                let d = vec3(a.sin(), 0.0, -a.cos());
                let (mut low, mut r) = (0.0f32, 0.0f32);
                while r < 0.16 && self.f(c + d * r) < 0.0 {
                    low = r;
                    r += 0.002;
                }
                for _ in 0..6 {
                    let m = (low + r) / 2.0;
                    if self.f(c + d * m) < 0.0 { low = m } else { r = m }
                }
                (d.x * r, d.z * r)
            })
            .collect()
    }

    /// `(edge, share bulging, share not hollow)` of the thigh's outer and inner edges.
    pub fn thigh_edges(&self) -> Vec<(&'static str, f32, f32, f32)> {
        let j = &self.joints;
        let (hip, knee) = (j["UpperLeg"].y, j["LowerLeg"].y);
        let mut out = Vec::new();
        for (edge, low, values) in self.outlines() {
            let (edge, low) = (*edge, *low);
            let sign = match edge {
                "side" => -1.0,
                "inner_leg" => 1.0,
                _ => continue,
            };
            let from = if edge == "side" { ((hip - 0.02 - low) / ROW) as usize } else { ((knee + 0.04 - low) / ROW) as usize };
            let to = ((knee + 0.04 - low) / ROW).max(0.0) as usize;
            let to = if edge == "side" { to } else { (values.len() - 1).min(((hip - 0.06 - low) / ROW) as usize) };
            let (a, b) = if edge == "side" { (to, from.min(values.len() - 1)) } else { (from, to) };
            if b <= a + 14 {
                continue;
            }
            let bend = |i: usize| sign * (values[i - 5] + values[i + 5] - 2.0 * values[i]);
            let rows = (b - a - 10) as f32;
            let convex = (a + 5..b - 5).filter(|&i| bend(i) > 0.0003).count() as f32 / rows;
            let not_hollow = (a + 5..b - 5).filter(|&i| bend(i) > -0.0002).count() as f32 / rows;
            out.push((edge, low + a as f32 * ROW, convex, not_hollow));
        }
        out
    }

    fn thigh_flaws(&self) -> Vec<figure::Flaw> {
        let j = &self.joints;
        let mut out = Vec::new();
        let (hip, knee) = (j["UpperLeg"].y, j["LowerLeg"].y);
        let mut flaw = |edge: &'static str, kind: &'static str, y: f32, value: f32| out.push(figure::Flaw { edge, place: "thigh", height_m: (y * 1000.0).round() / 1000.0, kind, degrees: value });
        for (edge, y, convex, not_hollow) in self.thigh_edges() {
            if convex < 0.2 || not_hollow < 0.6 {
                flaw(edge, "thigh edge straight", y, (convex * 100.0).round());
            }
        }
        for t in [0.3, 0.55, 0.8] {
            let section = self.thigh_section(t);
            let y = hip + (knee - hip) * t;
            let n = section.len();
            let turns: Vec<f32> = (0..n)
                .map(|i| {
                    let (p, q, r) = (section[(i + n - 1) % n], section[i], section[(i + 1) % n]);
                    let (u, v) = ((q.0 - p.0, q.1 - p.1), (r.0 - q.0, r.1 - q.1));
                    (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).to_degrees().abs()
                })
                .collect();
            if turns.iter().any(|d| *d > 28.0) {
                flaw("section", "thigh section corner", y, turns.iter().cloned().fold(0.0, f32::max).round());
            }
            if (0..n).any(|i| (0..4).all(|k| turns[(i + k) % n] < 2.5)) {
                flaw("section", "thigh section flat", y, 0.0);
            }
        }
        out
    }

    pub fn crotch_gaps(&self) -> Vec<f32> {
        let top = self.crotch_ratio() * self.height;
        let seen = |x: f32, y: f32| (-12..=12).map(|i| self.f(vec3(x, y, i as f32 * 0.01))).fold(f32::MAX, f32::min);
        (0..26)
            .map(|i| {
                let y = top - 0.1 + i as f32 * ROW;
                (0..100).find(|k| seen(*k as f32 * 0.001, y) < 0.0).unwrap_or(100) as f32
            })
            .collect()
    }

    pub fn flat_underside(&self, limit: f32) -> (f32, f32, f32) {
        figure::flat_underside_of(&|p| self.f(p), self.crotch_ratio() * self.height, limit)
    }

    fn crotch_flaws(&self) -> Vec<figure::Flaw> {
        use figure::Flaw;
        let gaps = self.crotch_gaps();
        let top = self.crotch_ratio() * self.height;
        let mut out = Vec::new();
        let corners: Vec<_> = figure::judge(&gaps).into_iter().filter(|f| f.1 == "corner").collect();
        if corners.len() > 1 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (top * 1000.0).round() / 1000.0, kind: "corners", degrees: corners.len() as f32 });
        }
        let (area, share, height) = self.flat_underside(-0.9);
        if area > 400.0 && share > 0.6 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (height * 1000.0).round() / 1000.0, kind: "flat_underside", degrees: area.round() });
        }
        let n = gaps.len();
        if gaps[n - 3] > 24.0 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (top * 1000.0).round() / 1000.0, kind: "shelf", degrees: gaps[n - 3] });
        }
        out
    }

    fn hip_flaws(&self, low: f32, side: &[f32]) -> Vec<figure::Flaw> {
        let h = self.height;
        let at = |y: f32| ((y - low) / ROW).round().max(0.0) as usize;
        let (hip_from, hip_to) = (at(0.40 * h), at(0.62 * h).min(side.len() - 1));
        let (waist_from, waist_to) = (hip_to, at(self.joints["chest"].y).min(side.len() - 1));
        if waist_from >= waist_to {
            return Vec::new();
        }
        let hip = (hip_from..=hip_to).fold(hip_from, |a, i| if side[i] > side[a] + 0.0005 { i } else { a });
        let waist = (waist_from..=waist_to).fold(waist_from, |a, i| if side[i] < side[a] { i } else { a });
        let y_hip = low + hip as f32 * ROW;
        let mut out = Vec::new();
        let mut flaw = |kind: &'static str, value: f32| out.push(figure::Flaw { edge: "hip", place: "buttock and hip", height_m: (y_hip * 1000.0).round() / 1000.0, kind, degrees: value });
        let flare = (side[hip] - side[waist]) / h;
        if flare < 0.015 {
            flaw("flat hip", (flare * 1000.0).round());
        }
        if !(0.44..=0.54).contains(&(y_hip / h)) {
            flaw("hip too high", (y_hip / h * 1000.0).round());
        }
        let middle = (hip + waist) / 2;
        if side[waist] < 0.74 * side[hip] && side[middle] < (side[hip] + side[waist]) / 2.0 - 0.005 {
            flaw("hip hollow", ((side[middle] - (side[hip] + side[waist]) / 2.0) * 1000.0).round());
        }
        out
    }
}

// ---- Curvature continuity along the outline ---------------------------------------------------

/// `curvature_jump`: along the outline seen from `view` (a direction toward the viewer), the
/// largest turn of the shading normal between two faces that share an edge of the outline, in
/// degrees, with the 99th percentile and the number of outline edges. The shading normal of a
/// face is the mean of its corners' normals, which is what the renderer blends; a surface
/// smooth to the second order turns little from face to face, a crease or a facet turns at once.
/// Only the outline that shows counts: an edge where the faces turn from and away from the
/// viewer whose place on the picture (1.5 mm cells) borders the background. The picture is
/// drawn from `cover` as well (the hands and toes), so body edges hidden under them do not count.
pub fn curvature_jump(faces: &[Face], cover: &[Face], view: Vec3) -> (f32, f32, usize) {
    let mut jumps: Vec<f32> = outline_jumps(faces, cover, view).into_iter().map(|j| j.0).collect();
    if jumps.is_empty() {
        return (0.0, 0.0, 0);
    }
    jumps.sort_by(f32::total_cmp);
    let n = jumps.len();
    (jumps[n - 1], jumps[(n * 99 / 100).min(n - 1)], n)
}

/// The turn across every visible outline edge, with the edge's middle.
pub fn outline_jumps(faces: &[Face], cover: &[Face], view: Vec3) -> Vec<(f32, Vec3)> {
    let right = Vec3::Y.cross(view).normalize();
    let flat = |p: Vec3| (p.dot(right), p.y);
    let cell = 0.0015;
    let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
    for (p, _) in faces {
        for q in p {
            let (u, v) = flat(*q);
            lo = (lo.0.min(u), lo.1.min(v));
            hi = (hi.0.max(u), hi.1.max(v));
        }
    }
    let (w, h) = (((hi.0 - lo.0) / cell) as usize + 3, ((hi.1 - lo.1) / cell) as usize + 3);
    let mut mask = vec![false; w * h];
    let at = |u: f32, v: f32| (((u - lo.0) / cell) + 1.0, ((v - lo.1) / cell) + 1.0);
    for (p, _) in faces.iter().chain(cover) {
        let c = p.map(|q| { let (u, v) = flat(q); at(u, v) });
        let (x0, x1) = (c.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor() as usize, c.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil() as usize);
        let (y0, y1) = (c.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor() as usize, c.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil() as usize);
        let det = (c[1].0 - c[0].0) * (c[2].1 - c[0].1) - (c[2].0 - c[0].0) * (c[1].1 - c[0].1);
        if det.abs() < 1e-9 {
            continue;
        }
        for y in y0..=y1.min(h - 1) {
            for x in x0..=x1.min(w - 1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let a = ((c[1].0 - px) * (c[2].1 - py) - (c[2].0 - px) * (c[1].1 - py)) / det;
                let b = ((c[2].0 - px) * (c[0].1 - py) - (c[0].0 - px) * (c[2].1 - py)) / det;
                if a >= -0.02 && b >= -0.02 && a + b <= 1.02 {
                    mask[y * w + x] = true;
                }
            }
        }
    }
    let outline = |p: Vec3| {
        let (u, v) = flat(p);
        let (x, y) = at(u, v);
        let (x, y) = (x as i64, y as i64);
        (-2..=2).any(|dy| (-2..=2).any(|dx| {
            let (a, b) = (x + dx, y + dy);
            a < 0 || b < 0 || a as usize >= w || b as usize >= h || !mask[b as usize * w + a as usize]
        }))
    };
    let key = |p: Vec3| p.to_array().map(|v| (v * 2e5).round() as i64);
    let mut by_edge: HashMap<([i64; 3], [i64; 3]), (Vec3, Vec<usize>)> = HashMap::new();
    for (i, (p, _)) in faces.iter().enumerate() {
        for c in 0..3 {
            let (a, b) = (key(p[c]), key(p[(c + 1) % 3]));
            let middle = (p[c] + p[(c + 1) % 3]) / 2.0;
            by_edge.entry(if a < b { (a, b) } else { (b, a) }).or_insert((middle, Vec::new())).1.push(i);
        }
    }
    let facing = |i: usize| {
        let p = faces[i].0;
        (p[1] - p[0]).cross(p[2] - p[0]).dot(view)
    };
    let shading = |i: usize| (faces[i].1[0] + faces[i].1[1] + faces[i].1[2]).normalize_or(Vec3::Y);
    by_edge
        .values()
        .filter(|(m, f)| f.len() == 2 && facing(f[0]) * facing(f[1]) < 0.0 && outline(*m))
        .map(|(m, f)| (shading(f[0]).dot(shading(f[1])).clamp(-1.0, 1.0).acos().to_degrees(), *m))
        .collect()
}

/// How sharply the surface folds as the viewer sees it: the faces are drawn from `view` into a
/// 1 mm normal buffer, and at every covered cell the shading normal is compared with the cells
/// 2 mm away. Cells near the outline or a depth step (one surface in front of another) are left
/// out, and so are cells turned more than 66 degrees from the viewer (the edge-on side of the
/// trunk and the arm's inner side, whose meeting is an outline, not a fold), so only folds facing
/// the viewer count. Returns the largest turn in degrees per mm with
/// its place (screen-right, height), and the 99.9th percentile, over the box `low..high` (the
/// screen-right coordinate and the height, metres). A smooth anime surface turns slowly; a crease
/// or a cut-in fold under the bust turns at once.
pub fn fold_sharpness(faces: &[Face], view: Vec3, low: (f32, f32), high: (f32, f32)) -> (f32, (f32, f32), f32) {
    let right = Vec3::Y.cross(view).normalize();
    let cell = 0.001;
    let (w, h) = (((high.0 - low.0) / cell) as usize + 1, ((high.1 - low.1) / cell) as usize + 1);
    let mut depth = vec![f32::MAX; w * h];
    let mut normal = vec![Vec3::ZERO; w * h];
    let at = |p: Vec3| ((p.dot(right) - low.0) / cell, (p.y - low.1) / cell, -p.dot(view));
    for (p, n) in faces {
        let c = p.map(at);
        let (x0, x1) = (c.iter().map(|q| q.0).fold(f32::MAX, f32::min).floor().max(0.0) as usize, c.iter().map(|q| q.0).fold(f32::MIN, f32::max).ceil().max(0.0) as usize);
        let (y0, y1) = (c.iter().map(|q| q.1).fold(f32::MAX, f32::min).floor().max(0.0) as usize, c.iter().map(|q| q.1).fold(f32::MIN, f32::max).ceil().max(0.0) as usize);
        let det = (c[1].0 - c[0].0) * (c[2].1 - c[0].1) - (c[2].0 - c[0].0) * (c[1].1 - c[0].1);
        if det.abs() < 1e-9 || x0 >= w || y0 >= h {
            continue;
        }
        for y in y0..=y1.min(h - 1) {
            for x in x0..=x1.min(w - 1) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let a = ((c[1].0 - px) * (c[2].1 - py) - (c[2].0 - px) * (c[1].1 - py)) / det;
                let b = ((c[2].0 - px) * (c[0].1 - py) - (c[0].0 - px) * (c[2].1 - py)) / det;
                let g = 1.0 - a - b;
                if a < -1e-4 || b < -1e-4 || g < -1e-4 {
                    continue;
                }
                let z = a * c[0].2 + b * c[1].2 + g * c[2].2;
                let k = y * w + x;
                if z < depth[k] {
                    depth[k] = z;
                    normal[k] = (n[0] * a + n[1] * b + n[2] * g).normalize_or(Vec3::Y);
                }
            }
        }
    }
    // Cells whose 5x5 neighbourhood is all covered and has no depth step of over 4 mm.
    let inside = |x: usize, y: usize| {
        if x < 4 || y < 4 || x + 4 >= w || y + 4 >= h {
            return false;
        }
        let d = depth[y * w + x];
        (-4i64..=4).all(|dy| (-4i64..=4).all(|dx| {
            let e = depth[(y as i64 + dy) as usize * w + (x as i64 + dx) as usize];
            e < f32::MAX && (e - d).abs() < 0.004 + 0.0012 * (dx.abs() + dy.abs()) as f32
        }))
    };
    let mut turns = Vec::new();
    let (mut worst, mut place) = (0.0f32, (0.0, 0.0));
    for y in 0..h {
        for x in 0..w {
            if !inside(x, y) {
                continue;
            }
            let n = normal[y * w + x];
            if n.dot(view) < 0.4 {
                continue;
            }
            let t = [normal[y * w + x + 2], normal[(y + 2) * w + x]]
                .iter()
                .filter(|m| m.dot(view) >= 0.4)
                .map(|m| n.dot(*m).clamp(-1.0, 1.0).acos().to_degrees() / 2.0)
                .fold(0.0f32, f32::max);
            turns.push(t);
            if t > worst {
                worst = t;
                place = (low.0 + x as f32 * cell, low.1 + y as f32 * cell);
            }
        }
    }
    if turns.is_empty() {
        return (0.0, (0.0, 0.0), 0.0);
    }
    turns.sort_by(f32::total_cmp);
    let n = turns.len();
    (worst, place, turns[(n * 999 / 1000).min(n - 1)])
}

/// The chest box the fold check reads: from the waist to the shoulder loop, across the shoulders.
pub fn chest_box(spec_height: f32, waist: f32, shoulder: f32, half_width: f32) -> ((f32, f32), (f32, f32)) {
    ((-half_width, waist * spec_height), (half_width, shoulder * spec_height))
}

// ---- Reading the loops back -------------------------------------------------------------------

/// Every written control as the built surface measures it: trunk loops by rays from the midline
/// at their height, limb loops by rays from the bone, the bust apex in front of its loop.
pub fn measured(field: &(dyn Fn(Vec3) -> f32 + Sync), spec: &Spec, sk: &Skeleton) -> Value {
    let h = spec.height;
    let mm = |v: f32| (v * 10000.0).round() / 10.0;
    let mut trunk = serde_json::Map::new();
    for name in TRUNK {
        let r = spec.trunk[name];
        let y = r.y * h;
        let from = vec3(0.0, y, 0.0);
        let side = exit(field, from, -Vec3::X, 0.5);
        trunk.insert(name.into(), json!({
            "y": crate::thousandths(r.y),
            "width": [r.width, mm(2.0 * side)],
            "front": [r.front, mm(exit(field, from, -Vec3::Z, 0.5))],
            "back": [r.back, mm(exit(field, from, Vec3::Z, 0.5))],
        }));
    }
    let j = &sk.joints;
    let limb = |name: &str, l: &Limb, from: Vec3, to: Vec3| {
        let centre = from.lerp(to, l.at);
        let (front, outer) = figure::frame((to - from).normalize(), -Vec3::X);
        let out = |d: Vec3| mm(exit(field, centre, d, 0.3));
        json!({ "loop": name, "front": [l.front, out(front)], "back": [l.back, out(-front)], "inner": [l.inner, out(-outer)], "outer": [l.outer, out(outer)] })
    };
    let legs: Vec<Value> = LEG.iter().enumerate().map(|(i, n)| {
        let (a, b) = if i <= ON_THIGH { (j["UpperLeg"], j["LowerLeg"]) } else { (j["LowerLeg"], j["Foot"]) };
        limb(n, &spec.leg[*n], a, b)
    }).collect();
    let b = spec.bust;
    let apex = exit(field, vec3(-b.spacing / 1000.0, spec.trunk["bust"].y * h, 0.0), -Vec3::Z, 0.5);
    let plain = trunk_point(&spec.trunk["bust"], 0, h, spec.square);
    json!({
        "trunk": trunk,
        "leg": legs,
        "bust": { "projection": [b.projection, mm(apex - (-plain.z) * reach_at(&spec.trunk["bust"], b.spacing, spec.square))] },
        "units": "[written, measured] millimetres; trunk widths are full widths through the midline",
    })
}

/// How much of a trunk loop's front depth is left at `x` mm from the midline.
fn reach_at(r: &Ring, x: f32, square: f32) -> f32 {
    let s = (x / (r.width / 2.0)).clamp(0.0, 1.0);
    (1.0 - s.powf(square)).max(0.0).powf(1.0 / square)
}

// ---- What the motion tool reads ---------------------------------------------------------------

/// The cage as a skinned glTF the avatar code reads: a node per bone with the VRM humanoid
/// names, one mesh of the smooth surface with four weights a vertex.
pub fn glb(body: &Body, smooth: &Smooth, hand: &crate::hand::Skin) -> crate::glb::Glb {
    use crate::glb::Glb;
    let j = &body.skeleton.joints;
    let mirror = |p: Vec3| vec3(-p.x, p.y, p.z);
    // (humanoid name, parent, world place)
    let mut bones: Vec<(String, Option<usize>, Vec3)> = vec![
        ("hips".into(), None, j["hips"]),
        ("spine".into(), Some(0), j["spine"]),
        ("chest".into(), Some(1), j["chest"]),
        ("neck".into(), Some(2), j["neck"]),
        ("head".into(), Some(3), j["head"]),
    ];
    for (side, f) in [("left", 1.0f32), ("right", -1.0)] {
        let at = |name: &str| if f > 0.0 { j[name] } else { mirror(j[name]) };
        let n = bones.len();
        bones.push((format!("{side}UpperLeg"), Some(0), at("UpperLeg")));
        bones.push((format!("{side}LowerLeg"), Some(n), at("LowerLeg")));
        bones.push((format!("{side}Foot"), Some(n + 1), at("Foot")));
        bones.push((format!("{side}Toes"), Some(n + 2), at("Toes")));
        bones.push((format!("{side}UpperArm"), Some(2), at("UpperArm")));
        bones.push((format!("{side}LowerArm"), Some(n + 4), at("LowerArm")));
        bones.push((format!("{side}Hand"), Some(n + 5), at("Hand")));
        bones.push((format!("{side}MiddleProximal"), Some(n + 6), at("MiddleProximal")));
    }
    let mut nodes: Vec<Value> = bones
        .iter()
        .map(|(name, parent, at)| {
            let local = parent.map_or(*at, |p| *at - bones[p].2);
            json!({ "name": name, "translation": local.to_array() })
        })
        .collect();
    for (i, (_, parent, _)) in bones.iter().enumerate() {
        if let Some(p) = parent {
            let list = nodes[*p].as_object_mut().expect("node").entry("children").or_insert(json!([]));
            list.as_array_mut().expect("children").push(i.into());
        }
    }
    let joint_of: Vec<usize> = BONES.iter().map(|b| bones.iter().position(|x| x.0 == *b).expect("a bone")).collect();
    let mesh = &smooth.mesh;
    let (mut joints, mut weights) = (Vec::new(), Vec::new());
    // The hands after the cage: the forearm's share to the forearm, the rest (the fingers have
    // no bones here) to the hand.
    let right = hand.mirrored();
    let hand_weights = |side: usize, w: &[f32; crate::hand::BONES]| -> Weights {
        let mut out = [0.0; NB];
        out[LOWER_ARM + side * 6] = w[crate::hand::FOREARM];
        out[HAND + side * 6] = 1.0 - w[crate::hand::FOREARM];
        out
    };
    let all_weights: Vec<Weights> = mesh
        .weights
        .iter()
        .copied()
        .chain(hand.weights.iter().map(|w| hand_weights(0, w)))
        .chain(right.weights.iter().map(|w| hand_weights(1, w)))
        .collect();
    for w in &all_weights {
        let mut list: Vec<(usize, f32)> = w.iter().copied().enumerate().filter(|x| x.1 > 1e-4).collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1));
        list.truncate(4);
        let sum: f32 = list.iter().map(|x| x.1).sum::<f32>().max(1e-6);
        let mut jj = [0u16; 4];
        let mut ww = [0.0f32; 4];
        for (k, (b, v)) in list.iter().enumerate() {
            jj[k] = joint_of[*b] as u16;
            ww[k] = v / sum;
        }
        joints.push(jj);
        weights.push(ww);
    }
    let mut indices: Vec<u32> = mesh.faces.iter().flat_map(|f| [f[0], f[1], f[2], f[0], f[2], f[3]]).collect();
    let mut positions = mesh.positions.clone();
    let mut normals = smooth.normals.clone();
    for h in [hand, &right] {
        let base = positions.len() as u32;
        positions.extend(&h.positions);
        normals.extend(&h.normals);
        indices.extend(h.triangles.iter().flatten().map(|i| i + base));
    }
    let mut g = Glb { json: json!({ "asset": { "version": "2.0", "generator": "tametsume-character cage" }, "buffers": [{}] }), views: Vec::new() };
    let floats = |g: &mut Glb, values: Vec<f32>, kind: &str, count: usize| {
        let view = g.add_view(values.iter().flat_map(|v| v.to_le_bytes()).collect(), None);
        g.push("accessors", json!({ "bufferView": view, "componentType": 5126, "count": count, "type": kind }))
    };
    let n = positions.len();
    let position = floats(&mut g, positions.iter().flat_map(|p| p.to_array()).collect(), "VEC3", n);
    let normal = floats(&mut g, normals.iter().flat_map(|p| p.to_array()).collect(), "VEC3", n);
    let uv = floats(&mut g, vec![0.0; n * 2], "VEC2", n);
    let weight = floats(&mut g, weights.iter().flatten().copied().collect(), "VEC4", n);
    let view = g.add_view(joints.iter().flatten().flat_map(|v| v.to_le_bytes()).collect(), None);
    let joint = g.push("accessors", json!({ "bufferView": view, "componentType": 5123, "count": n, "type": "VEC4" }));
    let view = g.add_view(indices.iter().flat_map(|v| v.to_le_bytes()).collect(), None);
    let index = g.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": indices.len(), "type": "SCALAR" }));
    g.json["materials"] = json!([{ "name": "Body_SKIN" }]);
    g.json["meshes"] = json!([{ "name": "body", "primitives": [{ "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv, "JOINTS_0": joint, "WEIGHTS_0": weight }, "indices": index, "material": 0 }] }]);
    let skin_node = nodes.len();
    nodes.push(json!({ "name": "body", "mesh": 0, "skin": 0 }));
    g.json["nodes"] = nodes.into();
    g.json["skins"] = json!([{ "joints": (0..bones.len()).collect::<Vec<_>>() }]);
    g.json["scenes"] = json!([{ "nodes": [0, skin_node] }]);
    g.json["extensions"] = json!({ "VRM": { "humanoid": { "humanBones": bones.iter().enumerate().map(|(i, b)| json!({ "bone": b.0, "node": i })).collect::<Vec<_>>() } } });
    g
}

// ---- Seeding from the figure ------------------------------------------------------------------

/// A cage preset that measures as a figure preset does: its loops read off the figure's
/// surface. Printed as TOML, to start a preset from.
pub fn seed(name: &str) -> Result<String, String> {
    let preset = figure::preset(name).ok_or_else(|| format!("no figure preset `{name}`"))?;
    let points = figure::resolve(preset, &BTreeMap::new())?;
    let m = Mannequin::new(preset, &points);
    let j = &m.skeleton.joints;
    let h = m.skeleton.height;
    let sc = h / 1.6;
    let f3 = |p: Vec3| m.field(p, 3);
    let f0 = |p: Vec3| m.field(p, 0);
    let point_y = |n: &str| {
        let p = points.iter().find(|p| p.name == n).expect("a point");
        let (a, b) = match p.on.as_str() {
            "pelvis" => ("hips", "spine"),
            "waist" => ("spine", "chest"),
            "ribcage" => ("chest", "neck"),
            _ => ("neck", "head"),
        };
        j[a].y + p.at * (j[b].y - j[a].y)
    };
    // Where the arm comes free of the trunk: the highest row with outside between them.
    let ua = j["UpperArm"];
    let la = j["LowerArm"];
    let mut armpit = ua.y - 0.03;
    while armpit > la.y {
        let t = (ua.y - armpit) / (ua.y - la.y);
        let axis = ua.lerp(la, t);
        if (1..40).any(|i| f0(vec3(axis.x * (1.0 - i as f32 / 40.0), armpit, axis.z)) > 0.0) {
            break;
        }
        armpit -= 0.002;
    }
    let ring = |name: &str, y: f32, with_arms: bool| {
        let from = vec3(0.0, y, 0.0);
        let f: &dyn Fn(Vec3) -> f32 = if with_arms { &f0 } else { &f3 };
        let mm = |v: f32| (v * 1000.0).round();
        format!(
            "{name} = {{ y = {:.3}, width = {}, front = {}, back = {} }}\n",
            y / h,
            mm(2.0 * exit(f, from, -Vec3::X, 0.5)),
            mm(exit(f, from, -Vec3::Z, 0.5)),
            mm(exit(f, from, Vec3::Z, 0.5))
        )
    };
    let chest_y = j["chest"].y;
    let mut out = format!(
        "[[preset]]\nname = \"{name}\"\nheight = {}\nheads = {}\nhip_joint = {}\nknee_joint = {}\nshoulders = 1.0\nhips = 1.0\narm = 1.0\nneck = 1.0\narms_out = 0.03\nhand_size = 1.0\nfoot_size = 1.0\nsquare = {}\n\n[preset.trunk]\n",
        preset.height, preset.heads, preset.hip_joint, preset.knee_joint, preset.exponent
    );
    out += &ring("seat", point_y("buttock_apex"), false);
    out += &ring("hip", point_y("hip_widest"), false);
    out += &ring("waist_low", point_y("waistline"), false);
    out += &ring("waist", point_y("waist_narrow"), false);
    out += &ring("underbust", chest_y - 0.004 * sc, false);
    out += &ring("bust", chest_y + 0.058 * sc, false);
    out += &ring("chest", armpit, false);
    out += &ring("shoulder", ua.y + 0.02 * sc, true);
    out += &ring("neck_base", point_y("neck_base"), false);
    out += &ring("neck", point_y("neck_top") - 0.012 * sc, false);
    let limb = |name: &str, at: f32, from: Vec3, to: Vec3, arm: bool| {
        let centre = from.lerp(to, at);
        let (front, outer) = figure::frame((to - from).normalize(), -Vec3::X);
        let arm_only = |p: Vec3| m.lofts[1].distance(vec3(-p.x.abs(), p.y, p.z));
        let reach = |d: Vec3| {
            if arm {
                let (a, full) = (exit(arm_only, centre, d, 0.3), exit(f0, centre, d, 0.3));
                if full <= a * 1.25 + 0.004 { full } else { a }
            } else {
                // Not past the midline.
                let most = if d.x > 1e-3 { (-centre.x / d.x).max(0.0) } else { 0.3 };
                exit(f3, centre, d, most.min(0.3))
            }
        };
        let mm = |v: f32| (v * 1000.0).round();
        format!("{name} = {{ at = {at}, front = {}, back = {}, inner = {}, outer = {} }}\n", mm(reach(front)), mm(reach(-front)), mm(reach(-outer)), mm(reach(outer)))
    };
    out += "\n[preset.leg]\n";
    let (hip, knee, foot) = (j["UpperLeg"], j["LowerLeg"], j["Foot"]);
    for (n, at) in [("thigh_top", 0.14), ("thigh", 0.3), ("thigh_low", 0.55), ("above_knee", 0.82)] {
        out += &limb(n, at, hip, knee, false);
    }
    for (n, at) in [("knee", 0.0), ("calf", 0.3), ("shin", 0.62), ("ankle", 0.92)] {
        out += &limb(n, at, knee, foot, false);
    }
    out += "\n[preset.arm_loop]\n";
    let hand = j["Hand"];
    for (n, at) in [("upper_arm", 0.4), ("arm_low", 0.75)] {
        out += &limb(n, at, ua, la, true);
    }
    for (n, at) in [("elbow", 0.0), ("forearm", 0.22), ("forearm_low", 0.6), ("wrist", 0.97)] {
        out += &limb(n, at, la, hand, true);
    }
    let crotch = m.crotch_ratio();
    let apex_x = 0.058 * sc * (0.5 + 0.5 * preset.chest[0]);
    let apex_y = chest_y + 0.058 * sc;
    let apex = exit(f3, vec3(-apex_x, apex_y, 0.0), -Vec3::Z, 0.5);
    let bare = exit(f3, vec3(0.0, apex_y, 0.0), -Vec3::Z, 0.5);
    out += &format!(
        "\n[preset.bust]\nspacing = {}\nprojection = {}\nsize = {}\n\n[preset.crotch]\ny = {:.3}\nmound = 45\ncleft = 30\nlength = 95\n\n[preset.foot]\nheel = 42\ninstep = 58\nwidth = 88\n",
        (apex_x * 1000.0).round(),
        ((apex - bare).max(0.0) * 1000.0).round(),
        (60.0 * sc * (preset.chest[0] + preset.chest[1]) / 2.0).round(),
        crotch
    );
    Ok(out)
}

// ---- Sheets, checks and the comparison --------------------------------------------------------

use crate::mesh::Image;
use crate::render::Renderer;

/// The figure's hands and toes alone, from its own mesh: what two meshings at different steps
/// share at their end (they are meshed apart, at one fine step, after the body).
pub fn hands_and_toes(m: &Mannequin) -> Vec<Face> {
    let (a, _) = m.mesh(0.005);
    let (b, _) = m.mesh(0.0061);
    let same = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x.0 == y.0).count();
    a[a.len() - same..].to_vec()
}

/// Everything about one body type built as a cage.
pub struct Made {
    pub body: Body,
    pub full: Smooth,
    pub bare: Smooth,
    /// The surface to draw: the cage's, then both hands, then the figure's toes.
    pub drawn: Vec<Face>,
    pub mannequin: Mannequin,
    /// The left hand (`crate::hand`), set on the cage's wrist; the right is it mirrored.
    pub hand: crate::hand::Skin,
}

/// The left hand on a built cage (`skin`, its smooth surface as drawn), hanging at the side
/// with the palm to the thigh, the back of the hand turned a little forward and the fingers a
/// little curled, as a hand at rest. Over the last few centimetres of the forearm it lies just
/// outside the cage's own surface and takes the cage's normals there, so the two read as one
/// skin; the cage's arm ends in a dome inside it.
pub fn hand_of(skeleton: &Skeleton, skin: &[Face], size: f32) -> crate::hand::Skin {
    use crate::hand::{self, Hand};
    let j = &skeleton.joints;
    let (wrist, knuckle) = (j["Hand"], j["MiddleProximal"]);
    let along = (knuckle - wrist).normalize_or(-Vec3::Y);
    let (front, outer) = figure::frame(along, -Vec3::X);
    // As the figure's own hand: the back turned 35 degrees toward the front, the thumb in front.
    let (sin, cos) = 35f32.to_radians().sin_cos();
    let (front, outer) = (front * cos - outer * sin, outer * cos + front * sin);
    // The hand bent a little out from the wrist, so the palm and the curled fingers keep the
    // room a sleeve needs from the thigh (`hip_clearance`).
    let (s, c) = 12f32.to_radians().sin_cos();
    let out = (-Vec3::X - along * along.dot(-Vec3::X)).normalize_or(outer);
    let along = (along * c + out * s).normalize();
    let (front, outer) = (front - along * along.dot(front), outer - along * along.dot(outer));
    let (front, outer) = (front.normalize(), outer.normalize());
    let knuckle = wrist + along * wrist.distance(knuckle);
    // A little larger than the figure's wrist-to-knuckle: the anime hand reads at full size.
    let joints = hand::joints(wrist, along, outer, -front, wrist.distance(knuckle) * 1.08 * size, 0.2);
    // A piece of the skin, not closed: inside or out by the smooth normal at the nearest point.
    let field = MeshField::new(skin.iter().map(|f| f.0).collect());
    let nearest = |p: Vec3, reach: f32| {
        field.nearest(p, reach).map(|(t, d)| {
            let ([a, b, c], normals) = skin[t];
            let at = closest(p, [a, b, c]);
            let w = barycentric(at, a, b, c);
            let n = (normals[0] * w.x + normals[1] * w.y + normals[2] * w.z).normalize_or(Vec3::Y);
            (if (p - at).dot(n) < 0.0 { -d } else { d }, n)
        })
    };
    const OVER: f32 = 0.0004;
    let hand = Hand::new(wrist, joints, outer, |p: Vec3| nearest(p, 0.04).map_or(0.04, |x| x.0) - OVER);
    let mut made = hand.skin(0.0014, 0.0036);
    for (p, n) in made.positions.iter().zip(made.normals.iter_mut()) {
        // On the forearm: the cage's own smooth normal, which the hand's (one face's) would
        // break into facets.
        if let Some((d, cage)) = nearest(*p, 0.003) {
            let on = crate::curve::smooth(OVER + 0.0012, OVER + 0.0002, d.abs());
            *n = n.lerp(cage, on).normalize_or(*n);
        }
    }
    made
}

/// The weights of `p` (on the triangle) at its corners.
fn barycentric(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (v0, v1, v2) = (b - a, c - a, p - a);
    let (d00, d01, d11, d20, d21) = (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
    let den = (d00 * d11 - d01 * d01).max(1e-20);
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    vec3(1.0 - v - w, v, w)
}

pub fn make(spec: &Spec, levels: usize) -> Made {
    let fp = spec.figure_preset();
    let mannequin = Mannequin::new(&fp, &figure::resolve(&fp, &BTreeMap::new()).expect("cage skeleton"));
    let toes: Vec<Face> = hands_and_toes(&mannequin).into_iter().filter(|f| f.0[0].y < 0.3 * spec.height).collect();
    let body = body(spec);
    let full = smooth(&body.cage, levels);
    let bare = smooth(&body.bare, levels);
    let mut drawn = full.triangles();
    // Only the left forearm near the wrist: the hand needs no more of the cage.
    let wrist = body.skeleton.joints["Hand"];
    let fore = |v: u32| {
        let w = &full.mesh.weights[v as usize];
        w[LOWER_ARM] + w[HAND] > 0.5
    };
    let near: Vec<Face> = full
        .corners()
        .iter()
        .zip(&drawn)
        .filter(|(t, f)| f.0[0].x < 0.0 && f.0[0].distance(wrist) < 0.09 * spec.height / 1.6 && t.iter().all(|&v| fore(v)))
        .map(|(_, f)| *f)
        .collect();
    let hand = hand_of(&body.skeleton, &near, spec.hand_size);
    let mut hands = hand.faces();
    hands.extend(hand.mirrored().faces());
    // The hands are set on the wrists, the toes on the balls.
    drawn.extend(hands);
    drawn.extend(toes);
    Made { body, full, bare, drawn, mannequin, hand }
}

/// A built cage as the things worn on it read it: the skin with and without the arms, which
/// bones carry each place of it, and the left leg and foot alone.
pub struct Skin {
    full: MeshField,
    /// The hands and toes: closed pieces apart from the cage, which they overlap at the wrist and
    /// the ball, so they are a field of their own and the skin is the union.
    toes: MeshField,
    bare: MeshField,
    /// Per triangle of `full`: the share of it the left and the right arm carry.
    arm: Vec<[f32; 2]>,
    /// The triangles of `full` the left arm and hand carry more than half of.
    left_arm: MeshField,
    /// The triangles of `full` neither arm carries most of that stand off the armless body.
    shoulders: MeshField,
    /// The left leg and foot with its toes, as faces: what a shoe is made over.
    pub left_leg: Vec<Face>,
    /// The whole surface as drawn.
    pub drawn: Vec<Face>,
    /// Both hands, pieces of their own over the ends of the forearms.
    hands: MeshField,
    pub height: f32,
}

impl Skin {
    pub fn new(made: &Made) -> Skin {
        let corners = made.full.corners();
        let full = MeshField::new(made.full.triangles().iter().map(|t| t.0).collect());
        let w = &made.full.mesh.weights;
        let share = |t: &[u32; 3], first: usize| t.iter().map(|&v| w[v as usize][first] + w[v as usize][first + 1] + w[v as usize][first + 2]).sum::<f32>() / 3.0;
        let arm: Vec<[f32; 2]> = corners.iter().map(|t| [share(t, UPPER_ARM), share(t, UPPER_ARM + 6)]).collect();
        let bare_field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
        // The left arm with its hand: a piece of its own set on the wrist, the first of the two.
        let hand_faces = made.hand.triangles.len();
        let left_hand = &made.drawn[corners.len()..corners.len() + hand_faces];
        let left_arm = MeshField::new(
            made.full.triangles().iter().zip(&arm).filter(|(_, a)| a[0] > 0.5).map(|(f, _)| f.0).chain(left_hand.iter().map(|f| f.0)).collect(),
        );
        // The skin neither arm carries most of where it stands off the armless body: under the
        // arms and at the front and back of the shoulders.
        let middle = |t: &[Vec3; 3]| (t[0] + t[1] + t[2]) / 3.0;
        let shoulders = MeshField::new(made.full.triangles().iter().zip(&arm).filter(|(f, a)| a[0] < 0.5 && a[1] < 0.5 && bare_field.distance(middle(&f.0)) > 3e-4).map(|(f, _)| f.0).collect());
        let height = made.body.spec.height;
        // After the cage come both hands, then the toes.
        let toes = &made.drawn[corners.len() + made.hand.triangles.len() * 2..];
        let mut left_leg: Vec<Face> = corners.iter().zip(made.full.triangles()).filter(|(t, _)| share(t, UPPER_LEG) > 0.5).map(|(_, f)| f).collect();
        left_leg.extend(toes.iter().filter(|f| f.0[0].x < 0.0 && f.0[0].y < 0.3 * height).cloned());
        Skin {
            toes: MeshField::new(toes.iter().map(|f| f.0).collect()),
            bare: bare_field,
            full,
            arm,
            left_arm,
            shoulders,
            left_leg,
            drawn: made.drawn.clone(),
            hands: MeshField::new(made.drawn[corners.len()..corners.len() + hand_faces * 2].iter().map(|f| f.0).collect()),
            height,
        }
    }

    fn union(a: Option<f32>, b: Option<f32>) -> Option<f32> {
        match (a, b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, None) => a,
            (None, b) => b,
        }
    }

    /// Signed distance to the skin, negative inside, if the skin is within `reach`.
    pub fn distance_within(&self, p: Vec3, reach: f32) -> Option<f32> {
        Self::union(self.full.distance_within(p, reach), self.toes.distance_within(p, reach))
    }

    /// Whether `p` is inside the body.
    /// Inside a hand: the forearm's skin there is hidden by it.
    pub fn in_hand(&self, p: Vec3) -> bool {
        self.hands.inside(p)
    }

    pub fn inside(&self, p: Vec3) -> bool {
        self.full.inside(p) || self.toes.inside(p)
    }

    /// The left leg and foot alone, toes included: the armless body cut at the middle line.
    /// Signed; past `reach` only its sign is right.
    pub fn left_leg_distance(&self, p: Vec3, reach: f32) -> f32 {
        let d = Self::union(self.bare.distance_within(p, reach), self.toes.distance_within(p, reach))
            .unwrap_or_else(|| if self.bare.inside(p) || self.toes.inside(p) { -reach } else { reach });
        d.max(p.x)
    }

    /// The left arm and hand alone, signed: inside where the skin nearest is the arm's.
    /// Past `reach` of the arm, a rough positive distance.
    pub fn left_arm_distance(&self, p: Vec3, reach: f32) -> f32 {
        match self.left_arm.nearest(p, reach) {
            None => self.left_arm.far(p).max(reach),
            // Inside where the skin nearest is the arm's, and anywhere inside the skin but
            // outside the trunk's: under the arm, where the skin nearest may be the trunk's,
            // the sign would otherwise flip a few millimetres under the fold and raise a false
            // surface there. The sign changes only on the trunk's skin, which its cloth covers.
            Some((_, d)) => {
                // Inside the hand counts too: the hand is a piece of its own, not in `full`, and
                // read as outside it raised a second glove inside the first.
                let own = (self.hands.inside(p) && self.trunk_skin_distance(p, reach) > 0.0)
                    || (self.full.inside(p)
                        && (self.full.nearest(p, d + 1e-4).is_some_and(|(t, _)| self.arm[t][0] > 0.5) || self.trunk_skin_distance(p, reach) > 0.0));
                if own { -d } else { d }
            }
        }
    }

    /// A lower bound of the distance to the left arm's skin, in steps of a few millimetres.
    pub fn left_arm_lower_bound(&self, p: Vec3) -> f32 {
        self.left_arm.lower_bound(p)
    }

    /// A lower bound of the distance to the skin without the arms (toes included).
    pub fn bare_toes_lower_bound(&self, p: Vec3) -> f32 {
        self.bare.lower_bound(p).min(self.toes.lower_bound(p))
    }

    /// The body without the arms as what is worn over it sees it: the armless body with the
    /// toes, and the skin itself wherever neither arm carries most of it (the armpit and the
    /// front and back of the shoulder, which the armless body cuts through). Signed; past
    /// `reach` a rough distance.
    pub fn trunk_skin_distance(&self, p: Vec3, reach: f32) -> f32 {
        let bare = self.bare_toes_distance(p, reach);
        match self.shoulders.nearest(p, reach) {
            Some((_, d)) => {
                let inside = self.full.inside(p) && self.full.nearest(p, d + 1e-4).is_some_and(|(t, _)| self.arm[t][0] < 0.5 && self.arm[t][1] < 0.5);
                bare.min(if inside { -d } else { d })
            }
            None => bare,
        }
    }

    /// The point of the left arm's skin nearest `p` (on the left), within `reach`.
    pub fn closest_on_left_arm(&self, p: Vec3, reach: f32) -> Option<Vec3> {
        self.left_arm.closest_point(p, reach).map(|c| c.0)
    }

    /// The point nearest `p` of the skin `trunk_skin_distance` measures, within `reach`.
    pub fn closest_on_trunk_skin(&self, p: Vec3, reach: f32) -> Option<Vec3> {
        let found = [self.bare.closest_point(p, reach), self.toes.closest_point(p, reach), self.shoulders.closest_point(p, reach)];
        found.into_iter().flatten().min_by(|a, b| a.1.total_cmp(&b.1)).map(|c| c.0)
    }

    /// The body without the arms (trunk, legs, head and toes), signed; past `reach` a rough
    /// distance from the cells the skin is in.
    pub fn bare_toes_distance(&self, p: Vec3, reach: f32) -> f32 {
        Self::union(self.bare.distance_within(p, reach), self.toes.distance_within(p, reach)).unwrap_or_else(|| {
            let d = self.bare.far(p).min(self.toes.far(p)).max(reach);
            if self.bare.inside(p) || self.toes.inside(p) { -d } else { d }
        })
    }

    /// The same without the arms and hands: trunk, legs and head.
    pub fn bare_within(&self, p: Vec3, reach: f32) -> Option<f32> {
        self.bare.distance_within(p, reach)
    }

    pub fn bare_inside(&self, p: Vec3) -> bool {
        self.bare.inside(p)
    }

    /// How much of the skin nearest `p` the arm on `p`'s side carries, or None if no skin is
    /// within `reach`.
    pub fn arm_share(&self, p: Vec3, reach: f32) -> Option<f32> {
        let side = usize::from(p.x > 0.0);
        self.full.nearest(p, reach).map(|(t, _)| self.arm[t][side])
    }
}

/// The body type of the figure (volume points), as it is drawn now.
/// The body type of the figure (volume points), as it is drawn now, and how many of its faces
/// are the body (the rest are hands and toes).
pub fn current(name: &str, step: f32) -> (Mannequin, Vec<Face>, usize) {
    let preset = figure::preset(name).expect("a figure preset");
    let m = Mannequin::new(preset, &figure::resolve(preset, &BTreeMap::new()).expect("a preset"));
    let faces = m.mesh(step).0;
    let other = m.mesh(step * 1.2).0;
    let same = faces.iter().rev().zip(other.iter().rev()).take_while(|(x, y)| x.0 == y.0).count();
    let body = faces.len() - same;
    (m, faces, body)
}

fn picture(faces: &[Face], low: Vec3, high: Vec3, yaw: f32, w: usize, h: usize, text: &str) -> Image {
    let model = crate::bodysheet::mesh_model(faces);
    let mut p = Renderer::new(&model).picture(&crate::bodysheet::look(low, high, yaw, w, h));
    crate::sheet::label(&mut p, 10, 10, text);
    p
}

/// Front, three-quarter, side and back, whole, all to one scale.
pub fn whole(faces: &[Face], tallest: f32, title: &str) -> Image {
    const W: usize = 300;
    const H: usize = 820;
    let (low, high) = (vec3(-0.34, 0.0, -0.2), vec3(0.34, tallest + 0.03, 0.2));
    let views = [(0.0, "FRONT"), (40.0, "3/4"), (90.0, "SIDE"), (180.0, "BACK")];
    let cells: Vec<Image> = std::thread::scope(|s| {
        let running: Vec<_> = views.iter().map(|&(yaw, text)| s.spawn(move || picture(faces, low, high, yaw, W, H, &format!("{title} {text}")))).collect();
        running.into_iter().map(|r| r.join().expect("a view")).collect()
    });
    let mut sheet = Image::new(4 * (W + 2), H, [255; 3]);
    for (i, c) in cells.iter().enumerate() {
        sheet.blit(c, i * (W + 2), 0);
    }
    sheet
}

/// Hips, chest and crotch at 0, 40 and 90 degrees, as the figure's torso sheet frames them.
pub fn closeups(faces: &[Face], height: f32, title: &str) -> Image {
    const S: usize = 300;
    let k = height / 1.62;
    let rows = [(0.62, 1.12, "HIPS"), (1.0, 1.42, "CHEST"), (0.68, 0.98, "CROTCH")];
    let mut jobs = Vec::new();
    for (r, (low, high, text)) in rows.iter().enumerate() {
        for (c, yaw) in [0.0f32, 40.0, 90.0].into_iter().enumerate() {
            jobs.push((r, c, low * k, high * k, *text, yaw));
        }
    }
    let cells: Vec<(usize, usize, Image)> = std::thread::scope(|s| {
        let running: Vec<_> = jobs
            .iter()
            .map(|&(r, c, low, high, text, yaw)| {
                s.spawn(move || {
                    let (centre, half) = ((low + high) / 2.0, (high - low) / 2.0);
                    (r, c, picture(faces, vec3(-half, centre - half, -half), vec3(half, centre + half, half), yaw, S, S, &format!("{title} {text} {yaw:.0}")))
                })
            })
            .collect();
        running.into_iter().map(|r| r.join().expect("a view")).collect()
    });
    let mut sheet = Image::new(3 * (S + 2), 3 * (S + 2), [255; 3]);
    for (r, c, img) in cells {
        sheet.blit(&img, c * (S + 2), r * (S + 2));
    }
    sheet
}

fn stack(images: &[&Image], gap: usize, down: bool) -> Image {
    let (w, h) = if down {
        (images.iter().map(|i| i.width).max().unwrap_or(0), images.iter().map(|i| i.height + gap).sum::<usize>())
    } else {
        (images.iter().map(|i| i.width + gap).sum::<usize>(), images.iter().map(|i| i.height).max().unwrap_or(0))
    };
    let mut out = Image::new(w, h, [40, 36, 46]);
    let mut at = 0;
    for i in images {
        if down {
            out.blit(i, 0, at);
            at += i.height + gap;
        } else {
            out.blit(i, at, 0);
            at += i.width + gap;
        }
    }
    out
}

/// Shade islands in the front view at the sheet's game size (figure `front_islands`).
pub fn islands(faces: &[Face]) -> usize {
    let model = crate::bodysheet::mesh_model(faces);
    let p = Renderer::new(&model).picture(&crate::bodysheet::look(vec3(-0.34, 0.0, -0.2), vec3(0.34, 1.86, 0.2), 0.0, 300, 820));
    crate::bodysheet::shade_islands(&p).into_iter().filter(|i| i.1 < 740).count()
}

/// The checks of one surface: outline flaws, wobble, thigh edges, flat underside, shade islands,
/// curvature jumps and the proportions against their rows.
pub fn checks(name: &str, probe: &Probe, drawn: &[Face], body: &[Face]) -> Value {
    let flaws: Vec<Value> = probe.flaws().iter().map(|f| json!({ "outline": f.edge, "place": f.place, "height_m": crate::thousandths(f.height_m), "kind": f.kind, "degrees": f.degrees })).collect();
    let proportions = figure::check_proportions(name, &probe.proportions());
    let (flat, share, _) = probe.flat_underside(-0.9);
    let jump = |v: Vec3| {
        let (max, p99, n) = curvature_jump(body, drawn, v);
        json!({ "max_deg": crate::thousandths(max), "p99_deg": crate::thousandths(p99), "edges": n })
    };
    json!({
        "outline_flaws": flaws,
        "outline_wobble": probe.wobble().iter().map(|w| json!({ "outline": w.0, "from_m": crate::thousandths(w.1), "sign_changes": w.2, "peak_curvature": crate::thousandths(w.3) })).collect::<Vec<_>>(),
        "thigh_edge": probe.thigh_edges().iter().map(|t| json!({ "outline": t.0, "bulging": crate::thousandths(t.2), "not_hollow": crate::thousandths(t.3) })).collect::<Vec<_>>(),
        "flat_underside_mm2": flat.round(),
        "flat_underside_share": crate::thousandths(share),
        "shade_islands": islands(drawn),
        "curvature_jump": { "front": jump(-Vec3::Z), "side": jump(-Vec3::X) },
        "fold_deg_per_mm": folds(name, body),
        "proportions_failed": proportions.iter().filter(|f| f.gated && !f.ok()).map(|f| json!({ "measure": f.name, "value": crate::thousandths(f.value), "range": f.range })).collect::<Vec<_>>(),
        "proportions_warned": proportions.iter().filter(|f| !f.gated && !f.ok()).map(|f| json!({ "measure": f.name, "value": crate::thousandths(f.value), "range": f.range })).collect::<Vec<_>>(),
        "proportions": proportions.iter().map(|f| (f.name.to_string(), json!(crate::thousandths(f.value)))).collect::<serde_json::Map<_, _>>(),
    })
}

/// The steepest fold facing the viewer over the chest, armpits and shoulders (`fold_sharpness`)
/// from the front and from 40 degrees round, with where it is. Over `FOLD_LIMIT` is a crease.
pub fn folds(name: &str, body: &[Face]) -> Value {
    let Some(s) = spec(name) else { return Value::Null };
    let t = &s.trunk;
    let (low, high) = chest_box(s.height, t["waist"].y, t["shoulder"].y, t["shoulder"].width / 2000.0);
    let mut out = serde_json::Map::new();
    for (label, yaw) in [("front", 0.0f32), ("turned_40", 40.0)] {
        let r = yaw.to_radians();
        let (max, at, p999) = fold_sharpness(body, vec3(-r.sin(), 0.0, -r.cos()), low, high);
        out.insert(label.into(), json!({ "max": crate::thousandths(max), "at_m": [crate::thousandths(at.0), crate::thousandths(at.1)], "p999": crate::thousandths(p999), "crease": max > FOLD_LIMIT }));
    }
    Value::Object(out)
}

/// A fold turning faster than this (degrees of shading normal per millimetre on the picture) is
/// a crease: a radius under about 3 mm. The current figure body peaks at 24 (the man's armpit
/// seen from 40 degrees) and the women at 15; the cage of round 1 had 31 to 50 at the armpit.
pub const FOLD_LIMIT: f32 = 20.0;

/// The arm's inner side against the trunk below the armpit: the least room in millimetres
/// (negative where the arm sinks into the trunk).
pub fn arm_clearance(made: &Made) -> f32 {
    let field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
    let armpit = made.body.spec.trunk["chest"].y * made.body.spec.height;
    let mesh = &made.full.mesh;
    let mut least = f32::MAX;
    for (p, w) in mesh.positions.iter().zip(&mesh.weights) {
        let arm = w[UPPER_ARM] + w[LOWER_ARM] + w[HAND];
        if arm > 0.95 && p.y < armpit - 0.03 && p.x < 0.0 {
            least = least.min(field.distance(*p));
        }
    }
    least * 1000.0
}

/// The least room between the hanging arm (forearm and hand included) and the hips and thighs
/// beside it, millimetres, over the heights where a jacket's sleeve meets its hem: 0.80 to 0.95 m
/// on the 1.62 m figure, scaled with the height (and the band as written, whichever is wider).
/// Clothing stands off the skin by up to 22 mm there (a jacket over a shirt), so under
/// `HIP_CLEARANCE` a sleeve runs into its own hem. Also the height of the tightest place.
pub fn hip_clearance(made: &Made) -> (f32, f32) {
    let field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
    let k = made.body.spec.height / 1.62;
    let (low, high) = ((0.80 * k).min(0.80), (0.95 * k).max(0.95));
    let mesh = &made.full.mesh;
    let arm = mesh.positions.iter().zip(&mesh.weights).filter(|(_, w)| w[UPPER_ARM] + w[LOWER_ARM] + w[HAND] > 0.5).map(|(p, _)| *p);
    let hands = made.drawn[made.full.corners().len()..].iter().flat_map(|f| f.0).filter(|p| p.y > 0.3 * made.body.spec.height);
    let mut least = (f32::MAX, 0.0);
    for p in arm.chain(hands) {
        if p.x < 0.0 && (low..=high).contains(&p.y) {
            // Past 5 cm the room is plenty, and the search is slow.
            let d = field.distance_within(p, 0.05).unwrap_or(0.05);
            if d < least.0 {
                least = (d, p.y);
            }
        }
    }
    (least.0 * 1000.0, least.1)
}

/// Shadow strokes over the shoulders: in a close-up of the shoulders from the front and from
/// behind (the sheet's light), the shaded pixels that lie in a narrow run (under 24 px, about
/// 26 mm) with lit skin on both sides along the row. A rounded cap shades from the lit side
/// out to its outline; a groove where the arm meets the chest shades as a stroke with lit skin
/// beyond it. Front and back counts.
pub fn shoulder_strokes(made: &Made) -> [usize; 2] {
    let s = &made.body.spec;
    strokes_of(&made.drawn, s.height, made.body.skeleton.joints["UpperArm"].y, s.trunk["chest"].y * s.height)
}

/// `shoulder_strokes` of any surface: its height, the shoulder joints' and the armpit's.
pub fn strokes_of(faces: &[Face], height: f32, shoulder: f32, armpit: f32) -> [usize; 2] {
    let half = 0.13 * height / 1.62;
    let c = vec3(0.0, shoulder - 0.04, 0.0);
    let ua = vec3(0.0, shoulder, 0.0);
    [0.0f32, 180.0].map(|yaw| {
        let p = picture(faces, c - vec3(2.0 * half, half, 2.0 * half), c + vec3(2.0 * half, half, 2.0 * half), yaw, 480, 240, "");
        let lit = [214.0f32, 204.0, 196.0];
        let near = |px: [u8; 3], to: [f32; 3], by: f32| (0..3).map(|k| (px[k] as f32 - to[k]).powi(2)).sum::<f32>().sqrt() < by;
        let class = |x: usize, y: usize| {
            let px = p.get(x, y);
            if near(px, lit, 22.0) { 1 } else if near(px, lit.map(|v| v * 0.68), 22.0) { 2 } else { 0 }
        };
        // Rows from the armpit to the top of the shoulder (the picture is 2 * half tall).
        let row_of = |y: f32| ((c.y + half - y) / (2.0 * half) * 240.0).clamp(0.0, 239.0) as usize;
        let (top, bottom) = (row_of(ua.y + 0.05), row_of(armpit));
        let mut stroke = vec![false; 480 * 240];
        // Along rows, and down columns so that a stroke running across the shoulder (wide
        // along a row) is found too.
        for (across, len, other) in [(true, 480usize, top..bottom), (false, 240, 0..480)] {
            for j in other {
                let at = |i: usize| if across { (i, j) } else { (j, i) };
                let shaded = |i: usize| { let (x, y) = at(i); class(x, y) == 2 };
                let litp = |i: usize| { let (x, y) = at(i); class(x, y) == 1 };
                let mut i = 0;
                while i < len {
                    if !shaded(i) {
                        i += 1;
                        continue;
                    }
                    let start = i;
                    while i < len && shaded(i) {
                        i += 1;
                    }
                    let lit_before = (start.saturating_sub(4)..start).any(litp);
                    let lit_after = (i..(i + 4).min(len)).any(litp);
                    if i - start < 24 && lit_before && lit_after {
                        for m in start..i {
                            let (x, y) = at(m);
                            if (top..bottom).contains(&y) {
                                stroke[y * 480 + x] = true;
                            }
                        }
                    }
                }
            }
        }
        stroke.iter().filter(|s| **s).count()
    })
}

/// The room `hip_clearance` must leave, millimetres.
pub const HIP_CLEARANCE: f32 = 25.0;

/// The most `shoulder_strokes` pixels a view may hold. The armpit's own hollow leaves a few
/// tens; a groove round the armhole leaves 150 to 280 (the round-2 cage), and the body the
/// cage replaced reaches 130 on one preset.
pub const SHOULDER_STROKES: usize = 80;

/// The cage as the motion tool reads it, and the surface posed by its own skin weights.
pub fn skinning(made: &Made) -> (Value, Vec<Face>, f32) {
    use crate::body::{Pose, Rig, Surface, sidecar, skinned};
    let g = glb(&made.body, &made.full, &made.hand);
    let rig = Rig::new(&g);
    let surface = Surface::read(&g);
    let table = sidecar(&g, &crate::body::Body::default());
    let mut turns = crate::bodycheck::bend("knee");
    turns.extend(crate::bodycheck::bend("elbow"));
    turns.push(("leftUpperLeg", Vec3::X, 45.0));
    turns.push(("leftUpperArm", Vec3::Z, 40.0));
    let (posed, _) = skinned(&rig, &g, &surface, &Pose::bent(&rig, &turns));
    let b = &posed.buffers[0];
    let rest = &surface.buffers[0];
    let mut worst = 1.0f32;
    let mut faces = Vec::new();
    for t in posed.pieces[0].indices.chunks(3) {
        let t = [t[0] as usize, t[1] as usize, t[2] as usize];
        for c in 0..3 {
            let (a, z) = (t[c], t[(c + 1) % 3]);
            let before = rest.positions[a].distance(rest.positions[z]).max(1e-6);
            worst = worst.max(b.positions[a].distance(b.positions[z]) / before);
        }
        faces.push((t.map(|i| b.positions[i]), t.map(|i| b.normals[i])));
    }
    (table, faces, worst)
}

/// Every cage preset in `names`: sheets of the cage alone, the measured loops, the checks of
/// both surfaces, the posed skin and the body table; and blind pairs against the figure.
pub fn run(names: &[&str], out: &std::path::Path) -> Result<Value, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let save = |name: &str, image: &Image| -> Result<String, String> {
        let path = out.join(name);
        std::fs::write(&path, image.png()?).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path.display().to_string())
    };
    // A coin per preset from the clock, kept in a file apart from the sheets.
    let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64) | 1;
    let mut coin = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed & 1 == 1
    };
    let mut key = serde_json::Map::new();
    let mut report = serde_json::Map::new();
    let tallest = names.iter().filter_map(|n| spec(n)).map(|s| s.height).fold(0.0f32, f32::max).max(1.62);
    for (number, name) in names.iter().enumerate() {
        let spec = spec(name).ok_or_else(|| format!("no cage preset `{name}`"))?;
        let made = make(spec, 3);
        let bare_field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
        let f = |p: Vec3| bare_field.distance(p);
        let probe = Probe::new(&f, &made.mannequin, made.body.head);
        let cage_checks = checks(name, &probe, &made.drawn, &made.full.triangles());
        let (cur_m, cur_faces, cur_body) = current(name, 0.005);
        let head = figure::preset(name).map_or(0.2, |p| p.height / p.heads);
        let cf = |p: Vec3| cur_m.field(p, 3);
        let cur_probe = Probe::new(&cf, &cur_m, head);
        let current_checks = checks(name, &cur_probe, &cur_faces, &cur_faces[..cur_body]);
        let (table, posed, stretch) = skinning(&made);
        let fine_current = current(name, 0.003).1;
        let _ = &fine_current;
        let cage_whole = whole(&made.drawn, tallest, "");
        let current_whole = whole(&cur_faces, tallest, "");
        let cage_close = closeups(&made.drawn, spec.height, "");
        let current_close = closeups(&fine_current, spec.height, "");
        save(&format!("cage_{name}.png"), &stack(&[&whole(&made.drawn, tallest, &name.to_uppercase()), &closeups(&made.drawn, spec.height, "CAGE")], 4, true))?;
        let (pose_low, pose_high) = (vec3(-0.5, 0.0, -0.5), vec3(0.5, spec.height + 0.03, 0.5));
        let posed_sheet = stack(&[&picture(&posed, pose_low, pose_high, 0.0, 400, 820, "POSED FRONT"), &picture(&posed, pose_low, pose_high, 90.0, 400, 820, "POSED SIDE")], 2, false);
        save(&format!("cage_{name}_posed.png"), &posed_sheet)?;
        let cage_first = coin();
        let (top_w, bottom_w, left_c, right_c) = if cage_first { (&cage_whole, &current_whole, &cage_close, &current_close) } else { (&current_whole, &cage_whole, &current_close, &cage_close) };
        let mut top = top_w.clone();
        crate::sheet::label(&mut top, 10, 30, "BODY A");
        let mut bottom = bottom_w.clone();
        crate::sheet::label(&mut bottom, 10, 30, "BODY B");
        let mut left = left_c.clone();
        crate::sheet::label(&mut left, 10, 30, "BODY A");
        let mut right = right_c.clone();
        crate::sheet::label(&mut right, 10, 30, "BODY B");
        let pair = number + 1;
        save(&format!("blind_{pair}_whole.png"), &stack(&[&top, &bottom], 12, true))?;
        save(&format!("blind_{pair}_close.png"), &stack(&[&left, &right], 16, false))?;
        key.insert(format!("pair {pair}"), json!({ "preset": name, "A": if cage_first { "cage" } else { "current" }, "B": if cage_first { "current" } else { "cage" } }));
        report.insert(name.to_string(), json!({
            "cage": cage_checks,
            "current": current_checks,
            "cage_quads": made.body.cage.faces.len(),
            "cage_open_edges": made.body.cage.open_edges(),
            "arm_clearance_mm": crate::thousandths(arm_clearance(&made)),
            "hip_clearance_mm": crate::thousandths(hip_clearance(&made).0),
            "measured": measured(&f, spec, &made.body.skeleton),
            "posed_worst_stretch": crate::thousandths(stretch),
            "body_json": table,
        }));
        std::fs::write(out.join(format!("{name}.body.json")), report[*name]["body_json"].to_string()).map_err(|e| e.to_string())?;
    }
    std::fs::write(out.join("blind_key.json"), serde_json::to_string_pretty(&Value::Object(key)).expect("json")).map_err(|e| e.to_string())?;
    let report = Value::Object(report);
    std::fs::write(out.join("cage_report.json"), serde_json::to_string_pretty(&report).expect("json")).map_err(|e| e.to_string())?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `nearest` skips the empty rings round a point: it must find what searching every
    /// triangle finds, near the skin, far from it and off the grid.
    #[test]
    fn nearest_skipping_empty_rings_finds_what_a_full_search_finds() {
        // Two small boxes of triangles 30 cm apart, so most of the grid is empty.
        let mut tris = Vec::new();
        for centre in [vec3(0.0, 0.0, 0.0), vec3(0.3, 0.1, 0.05)] {
            for k in 0..40 {
                let a = centre + vec3((k % 5) as f32 * 0.004, (k / 5) as f32 * 0.003, 0.0);
                tris.push([a, a + vec3(0.004, 0.0, 0.001), a + vec3(0.0, 0.003, 0.002)]);
            }
        }
        let field = MeshField::new(tris.clone());
        let mut seed = 7u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let (mut near, mut far) = (0, 0);
        for _ in 0..4000 {
            let p = vec3(rand() * 0.6 - 0.15, rand() * 0.4 - 0.15, rand() * 0.3 - 0.12);
            let truth = tris.iter().map(|&t| closest(p, t).distance(p)).fold(f32::MAX, f32::min);
            match field.nearest(p, 0.06) {
                Some((_, d)) => {
                    near += 1;
                    assert!((d - truth).abs() < 1e-5, "{p}: {d} against {truth}");
                }
                None => {
                    far += 1;
                    assert!(truth > 0.06, "{p}: nothing found, but a triangle is {truth} away");
                }
            }
        }
        assert!(near > 100 && far > 1000, "{near} near, {far} far");
    }

    #[test]
    fn curvature_jump_finds_a_crease_and_passes_a_smooth_surface() {
        // Upright tubes seen from the front, 5 mm facets with smooth normals: one elliptic, one
        // of lens section (two arcs meeting in a sharp ridge down each side, on the outline).
        let tube = |lens: bool| -> Vec<Face> {
            let (w, d, n) = (0.1f32, 0.06f32, 128usize);
            // (position in the section, normal) for a front or back half at parameter u in -1..1.
            let half = |u: f32, back: bool| -> (glam::Vec2, glam::Vec2) {
                let sign = if back { 1.0 } else { -1.0 };
                if lens {
                    let x = w * u;
                    let z = sign * d * (1.0 - u * u);
                    let n = glam::vec2(sign * 2.0 * d * u / w, -sign).normalize() * -1.0;
                    (glam::vec2(x, z), n)
                } else {
                    let t = (u.clamp(-1.0, 1.0)).acos();
                    let (x, z) = (w * t.cos(), sign * d * t.sin());
                    (glam::vec2(x, z), glam::vec2(x / (w * w), z / (d * d)).normalize())
                }
            };
            let mut out = Vec::new();
            for back in [false, true] {
                for i in 0..n {
                    let (u0, u1) = (-1.0 + 2.0 * i as f32 / n as f32, -1.0 + 2.0 * (i + 1) as f32 / n as f32);
                    let (a, b) = (half(u0, back), half(u1, back));
                    for r in 0..40 {
                        let (y0, y1) = (r as f32 * 0.005, (r + 1) as f32 * 0.005);
                        let p = |s: (glam::Vec2, glam::Vec2), y: f32| (vec3(s.0.x, y, s.0.y), vec3(s.1.x, 0.0, s.1.y));
                        let c = if back { [p(a, y0), p(a, y1), p(b, y1), p(b, y0)] } else { [p(a, y0), p(b, y0), p(b, y1), p(a, y1)] };
                        out.push(([c[0].0, c[1].0, c[2].0], [c[0].1, c[1].1, c[2].1]));
                        out.push(([c[0].0, c[2].0, c[3].0], [c[0].1, c[2].1, c[3].1]));
                    }
                }
            }
            out
        };
        let (smooth_max, _, n) = curvature_jump(&tube(false), &[], -Vec3::Z);
        assert!(n > 50 && smooth_max < 20.0, "ellipse {smooth_max} over {n}");
        let (crease_max, _, _) = curvature_jump(&tube(true), &[], -Vec3::Z);
        assert!(crease_max > 60.0, "lens {crease_max}");
    }

    /// The probe that judges the cage is a port of the figure's own checks: on the figure's field
    /// it must give the figure's answers.
    #[test]
    fn probe_reproduces_the_figure_checks() {
        let (m, _, _) = current("standard", 0.005);
        let p = figure::preset("standard").expect("standard");
        let f = |q: Vec3| m.field(q, 3);
        let probe = Probe::new(&f, &m, p.height / p.heads);
        // The probe also measures the foot and ankle, which the figure does not.
        let theirs = m.proportions();
        let mine: Vec<_> = probe.proportions().into_iter().filter(|(a, _)| theirs.iter().any(|(b, _)| a == b)).collect();
        assert_eq!(mine.len(), theirs.len());
        for ((a, x), (b, y)) in mine.iter().zip(&theirs) {
            assert_eq!(a, b);
            assert!((x - y).abs() < 2e-3, "{a}: probe {x}, figure {y}");
        }
        let key = |f: &figure::Flaw| (f.edge, f.place, f.kind);
        let mut mine: Vec<_> = probe.flaws().iter().filter(|f| f.place != "outline_wobble" && f.edge != "crotch" && f.edge != "hip").map(key).collect();
        let mut theirs: Vec<_> = m.flaws().iter().filter(|f| f.place != "outline_wobble" && f.edge != "crotch" && f.edge != "hip").map(key).collect();
        mine.sort();
        theirs.sort();
        assert_eq!(mine, theirs);
    }

    /// Every cage preset is closed, passes the outline checks and the gated proportions, keeps
    /// the arms out of the trunk, and still skins and exports a body.json.
    #[test]
    fn cage_presets_are_closed_clean_and_skinnable() {
        for s in specs() {
            let made = make(s, 3);
            assert_eq!(made.body.cage.open_edges(), 0, "{}", s.name);
            let field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
            let f = |p: Vec3| field.distance(p);
            let probe = Probe::new(&f, &made.mannequin, made.body.head);
            let flaws = probe.flaws();
            assert!(flaws.is_empty(), "{}: {:?}", s.name, flaws.iter().map(|f| (f.place, f.kind, f.degrees)).collect::<Vec<_>>());
            let failed: Vec<_> = figure::check_proportions(&s.name, &probe.proportions()).into_iter().filter(|c| c.gated && !c.ok()).map(|c| (c.name, c.value)).collect();
            assert!(failed.is_empty(), "{}: {failed:?}", s.name);
            assert!(arm_clearance(&made) > 0.0, "{}: arm in the trunk", s.name);
            let (room, at) = hip_clearance(&made);
            assert!(room >= HIP_CLEARANCE, "{}: the hanging arm is {room:.1} mm from the hip at {at:.3} m (at least {HIP_CLEARANCE})", s.name);
            let strokes = shoulder_strokes(&made);
            assert!(strokes.iter().all(|&n| n <= SHOULDER_STROKES), "{}: shadow strokes over the shoulders {strokes:?} (front, back; at most {SHOULDER_STROKES} px)", s.name);
            let (low, high) = chest_box(s.height, s.trunk["waist"].y, s.trunk["shoulder"].y, s.trunk["shoulder"].width / 2000.0);
            let body = made.full.triangles();
            for yaw in [0.0f32, 40.0] {
                let r = yaw.to_radians();
                let (fold, at, _) = fold_sharpness(&body, vec3(-r.sin(), 0.0, -r.cos()), low, high);
                assert!(fold <= FOLD_LIMIT, "{}: a crease of {fold} deg/mm seen from {yaw} at {at:?}", s.name);
            }
            // Against the figure body: the crotch no flatter, the side outline no more broken
            // (the women's cage stays under 35 degrees, round 1's level).
            let (flat, _, _) = probe.flat_underside(-0.9);
            let (cm, cur, cur_body) = current(&s.name, 0.005);
            let p = figure::preset(&s.name).expect("figure preset");
            let cf = |q: Vec3| cm.field(q, 3);
            let (cur_flat, _, _) = Probe::new(&cf, &cm, p.height / p.heads).flat_underside(-0.9);
            assert!(flat <= cur_flat, "{}: flat underside {flat} mm2, the figure body {cur_flat}", s.name);
            let (side, _, _) = curvature_jump(&body, &made.drawn, -Vec3::X);
            let (cur_side, _, _) = curvature_jump(&cur[..cur_body], &cur, -Vec3::X);
            assert!(side <= cur_side.max(35.0), "{}: side outline turns {side} at once, the figure body {cur_side}", s.name);
            let (table, _, stretch) = skinning(&made);
            assert!(table["total_mass_kg"].as_f64().unwrap_or(0.0) > 20.0, "{}: {table}", s.name);
            assert!(stretch < 12.0, "{}: stretch {stretch}", s.name);
        }
    }

    /// Close-ups of the shoulders (front, 40 degrees, side, back) and of the left wrist (outer
    /// side, front, inner side, back) for every preset, into `out/cage/`.
    #[test]
    #[ignore]
    fn print_closeups() {
        let only = std::env::var("CAGE_PRESET").ok();
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/cage");
        std::fs::create_dir_all(&out).expect("out");
        for s in specs().iter().filter(|s| only.as_deref().is_none_or(|n| n == s.name)) {
            let made = make(s, 3);
            let (ua, hand) = (made.body.skeleton.joints["UpperArm"], made.body.skeleton.joints["Hand"]);
            let half = 0.13 * s.height / 1.62;
            let c = vec3(0.0, ua.y - 0.04, 0.0);
            let mut cells = Vec::new();
            for yaw in [0.0f32, 40.0, 90.0, 180.0] {
                cells.push(picture(&made.drawn, c - vec3(2.0 * half, half, 2.0 * half), c + vec3(2.0 * half, half, 2.0 * half), yaw, 480, 240, &format!("{} {yaw:.0}", s.name)));
            }
            let w = hand;
            let r = 0.06 * s.height / 1.62;
            for yaw in [-90.0f32, 0.0, 90.0, 180.0] {
                cells.push(picture(&made.drawn, w - Vec3::splat(r), w + Vec3::splat(r), yaw, 240, 240, &format!("WRIST {yaw:.0}")));
            }
            let top: Vec<&Image> = cells[..4].iter().collect();
            let bottom: Vec<&Image> = cells[4..].iter().collect();
            let sheet = stack(&[&stack(&top[..2], 2, false), &stack(&top[2..], 2, false), &stack(&bottom, 2, false)], 2, true);
            std::fs::write(out.join(format!("close_{}.png", s.name)), sheet.png().expect("png")).expect("write");
        }
    }

    /// The left hand of every preset (or CAGE_PRESET) close, from the outside, the front, the
    /// inside (the palm), the back and from below, with the whole figure, into CAGE_OUT
    /// (`out/cage/` by default) as `hands_<preset>.png`.
    #[test]
    #[ignore]
    fn print_hands() {
        let only = std::env::var("CAGE_PRESET").ok();
        let out = std::env::var("CAGE_OUT").map_or_else(|_| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/cage"), std::path::PathBuf::from);
        std::fs::create_dir_all(&out).expect("out");
        for s in specs().iter().filter(|s| only.as_deref().is_none_or(|n| n == s.name)) {
            let made = make(s, 3);
            let j = &made.body.skeleton.joints;
            let c = j["Hand"].lerp(j["MiddleProximal"], 0.85);
            let r = 0.085 * s.height / 1.62;
            let mut cells = Vec::new();
            for yaw in [-90.0f32, 0.0, 90.0, 180.0] {
                cells.push(picture(&made.drawn, c - Vec3::splat(r), c + Vec3::splat(r), yaw, 300, 300, &format!("HAND {yaw:.0}")));
            }
            let row: Vec<&Image> = cells.iter().collect();
            let hands = stack(&row, 4, false);
            let whole = whole(&made.drawn, s.height, &s.name.to_uppercase());
            std::fs::write(out.join(format!("hands_{}.png", s.name)), stack(&[&whole, &hands], 1, true).png().expect("png")).expect("write");
        }
    }

    #[test]
    #[ignore]
    fn print_hand_ratios() {
        use crate::hand::{FINGERS, PALM, table};
        // Each digit's length from its knuckle to the end of the tip, metres of a standard hand.
        let lengths = |t: &[[f32; 3]; 15], tips: [f32; 5]| -> [f32; 5] {
            std::array::from_fn(|d| {
                let [a, b, c] = [0, 1, 2].map(|k| Vec3::from(t[d * 3 + k]));
                let reach = if d == 0 { 0.7 } else { 0.8 };
                a.distance(b) + b.distance(c) + b.distance(c) * reach + tips[d] * 0.001
            })
        };
        let before = lengths(&FINGERS, [6.4, 5.3, 5.4, 5.0, 4.5]);
        let after = lengths(&table(0.35), [7.1, 6.2, 6.3, 5.9, 5.3]);
        for (name, l) in [("before", before), ("after", after)] {
            println!("{name}: middle/palm {:.2}  little/ring {:.2}  hand/palm {:.2}", l[2] / PALM, l[4] / l[3], (PALM + l[2]) / PALM);
        }
        // Chin to mid forehead taken as 0.72 of the head height (height / heads).
        for s in specs() {
            let sk = skeleton(s);
            let palm = sk.joints["Hand"].distance(sk.joints["MiddleProximal"]) * 1.08;
            let face = 0.72 * s.height / s.heads;
            let (b, a) = (palm * (PALM + before[2]) / PALM, palm * s.hand_size * (PALM + after[2]) / PALM);
            println!("cage {:14} hand {:.0} -> {:.0} mm, hand/(chin..mid-forehead) {:.2} -> {:.2}", s.name, b * 1000.0, a * 1000.0, b / face, a / face);
            if let Some(p) = figure::preset(&s.name) {
                let sk = figure::Skeleton::new(p);
                let palm = sk.joints["Hand"].distance(sk.joints["MiddleProximal"]);
                let face = 0.72 * p.height / p.heads;
                let size = p.hand_scale().powf(0.6);
                let (b, a) = (palm * (PALM + before[2]) / PALM, palm * size * (PALM + after[2]) / PALM);
                println!("assembled {:9} hand {:.0} -> {:.0} mm, hand/(chin..mid-forehead) {:.2} -> {:.2}", s.name, b * 1000.0, a * 1000.0, b / face, a / face);
            }
        }
    }

    /// The outline flaws of a preset (CAGE_PRESET) and its side outline over the chest, for
    /// smoothing the trunk loops.
    #[test]
    #[ignore]
    fn print_side_outline() {
        let name = std::env::var("CAGE_PRESET").unwrap_or_else(|_| "standard".into());
        let s = spec(&name).expect("preset");
        let made = make(s, 3);
        let bare_field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
        let f = |p: Vec3| bare_field.distance(p);
        let probe = Probe::new(&f, &made.mannequin, made.body.head);
        for fl in probe.flaws() {
            println!("flaw {} {} {} {}", fl.edge, fl.place, fl.kind, fl.height_m);
        }
        for o in probe.outlines() {
            if o.0 == "side" {
                let line: Vec<String> = o.2.iter().enumerate().map(|(i, v)| (o.1 + i as f32 * ROW, v)).filter(|(y, _)| (0.68 * s.height..0.84 * s.height).contains(y)).map(|(y, v)| format!("{y:.3}:{:.1}", v * 1000.0)).collect();
                println!("{}", line.join(" "));
            }
        }
    }

    #[test]
    #[ignore]
    fn print_hip_clearance() {
        let only = std::env::var("CAGE_PRESET").ok();
        for s in specs().iter().filter(|s| only.as_deref().is_none_or(|n| n == s.name)) {
            let made = make(s, 3);
            let (room, at) = hip_clearance(&made);
            let strokes = shoulder_strokes(&made);
            let current = if std::env::var("CAGE_CURRENT").is_ok() {
                let (m, faces, _) = current(&s.name, 0.004);
                let p = figure::preset(&s.name).expect("figure preset");
                format!("{:?}", strokes_of(&faces, p.height, m.skeleton.joints["UpperArm"].y, s.trunk["chest"].y * p.height))
            } else {
                String::new()
            };
            println!("{} arms_out {} hip clearance {room:.1} mm at {at:.3} m, armpit {:.1}, strokes {strokes:?} current {current}", s.name, s.arms_out, arm_clearance(&made));
        }
    }

    #[test]
    #[ignore]
    fn print_folds() {
        let only = std::env::var("CAGE_PRESET").ok();
        for s in specs().iter().filter(|s| only.as_deref().is_none_or(|n| n == s.name)) {
            let made = make(s, 3);
            let (t, w) = (&s.trunk, s.height);
            let (low, high) = chest_box(w, t["waist"].y, t["shoulder"].y, t["shoulder"].width / 2000.0);
            let (_, cur, cur_body) = current(&s.name, 0.005);
            for (what, faces) in [("cage", made.drawn.clone()), ("current", cur[..cur_body].to_vec())] {
                for (view, name) in [(-Vec3::Z, "front"), ((-Vec3::Z + -Vec3::X).normalize(), "40")] {
                    let (m, at, p) = fold_sharpness(&faces, view, low, high);
                    println!("{} {what} {name}: max {m:.2} at ({:.3}, {:.3}) p999 {p:.2}", s.name, at.0, at.1);
                }
            }
        }
    }

    /// Prints the curvature along the bust span of the side outline, for tuning.
    #[test]
    #[ignore]
    fn print_bust_curvature() {
        let name = std::env::var("CAGE_PRESET").unwrap_or_else(|_| "standard".into());
        let made = make(spec(&name).expect("preset"), 3);
        let field = MeshField::new(made.bare.triangles().iter().map(|t| t.0).collect());
        let f = |p: Vec3| field.distance(p);
        let probe = Probe::new(&f, &made.mannequin, made.body.head);
        let outlines = probe.outlines();
        for (edge, from, to, _) in probe.smooth_spans() {
            let (_, low, values) = outlines.iter().find(|o| o.0 == edge).expect("outline");
            let c = figure::outline_curvature(*low, values, from, to);
            let line: Vec<String> = c.iter().enumerate().filter(|(i, _)| i % 2 == 0).map(|(i, v)| format!("{:.3}:{v:.0}", from + i as f32 * ROW)).collect();
            println!("{edge} {}", line.join(" "));
        }
        println!("crotch gaps {:?} corners {:?}", probe.crotch_gaps(), figure::judge(&probe.crotch_gaps()));
        let body = made.full.triangles();
        let mut j = outline_jumps(&body, &made.drawn, -Vec3::X);
        j.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("side jumps {:?}", &j[..6.min(j.len())]);
        println!("flat underside {:?} flaws {:?}", probe.flat_underside(-0.9), probe.flaws().iter().map(|f| (f.place, f.kind, f.degrees)).collect::<Vec<_>>());
    }

    /// The fold check passes a broad round surface and fails a crease: a horizontal cylinder
    /// of 40 mm radius facing the viewer, and the same with a sharp fold (two flat halves
    /// meeting along a line, as the bust's fold and the armpit of round 1 were).
    #[test]
    fn fold_sharpness_finds_a_crease_and_passes_a_round_surface() {
        let strip = |crease: bool| -> Vec<Face> {
            let (r, n) = (0.04f32, 160usize);
            let at = |t: f32| -> (Vec3, Vec3) {
                // t in -1..1 across the strip, upward.
                if crease {
                    let a = 0.6f32 * t.signum();
                    let nrm = vec3(0.0, a.sin(), -a.cos());
                    let p = vec3(0.0, t * r, -0.03 + t.abs() * r * 0.7);
                    (p, nrm)
                } else {
                    let a = t * 0.9;
                    (vec3(0.0, r * a.sin(), -r * a.cos()), vec3(0.0, a.sin(), -a.cos()))
                }
            };
            let mut out = Vec::new();
            for i in 0..n {
                let (t0, t1) = (-1.0 + 2.0 * i as f32 / n as f32, -1.0 + 2.0 * (i + 1) as f32 / n as f32);
                let (a, b) = (at(t0), at(t1));
                for k in 0..60 {
                    let (x0, x1) = (-0.06 + k as f32 * 0.002, -0.06 + (k + 1) as f32 * 0.002);
                    let q = |s: (Vec3, Vec3), x: f32| (s.0 + Vec3::X * x, s.1);
                    let c = [q(a, x0), q(a, x1), q(b, x1), q(b, x0)];
                    out.push(([c[0].0, c[1].0, c[2].0], [c[0].1, c[1].1, c[2].1]));
                    out.push(([c[0].0, c[2].0, c[3].0], [c[0].1, c[2].1, c[3].1]));
                }
            }
            out
        };
        let (round, _, _) = fold_sharpness(&strip(false), -Vec3::Z, (-0.05, -0.03), (0.05, 0.03));
        assert!(round > 0.5 && round < FOLD_LIMIT, "round {round}");
        let (crease, _, _) = fold_sharpness(&strip(true), -Vec3::Z, (-0.05, -0.03), (0.05, 0.03));
        assert!(crease > FOLD_LIMIT, "crease {crease}");
    }

    #[test]
    #[ignore]
    fn print_seeds() {
        for name in ["standard", "slender", "glamorous", "athletic", "muscular_male"] {
            println!("{}", seed(name).unwrap());
        }
    }
}
