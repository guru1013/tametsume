//! The body of a full avatar, built the way a figure is drawn: skeleton, volumes on the bones,
//! surface. The mesh, its UVs and weights stay the avatar's own; volumes drive smooth fields
//! over it, so that:
//!
//! 1. every displacement is a function of the rest position alone, C1 and zero outside its
//!    volume (sided volumes fade out before the midline);
//! 2. so vertices in one place move alike, whichever mesh, material or UV island they are in,
//!    and a garment goes with the skin under it;
//! 3. refinement splits edges, not triangles, so no T-junctions appear;
//! 4. normals are turned by as much as the surface around them turned, keeping the file's own.
//!
//! All coordinates are the VRM 0.x file's: metres, facing -Z, the character's left toward -X.

use crate::curve::smooth;
use crate::glb::Glb;
use glam::{Mat3, Quat, Vec2, Vec3, vec2, vec3};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

// ---- The catalogue and a character's settings -------------------------------------------------

#[derive(Deserialize, Clone, Copy)]
pub struct Material {
    stiffness: f32,
    damping: f32,
    travel: f32,
    press: f32,
}

#[derive(Deserialize)]
pub struct Volume {
    pub name: String,
    #[serde(default)]
    pub region: bool,
    #[serde(default)]
    sided: bool,
    shape: String,
    #[serde(default)]
    bone: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    offset: [f32; 3],
    #[serde(default)]
    radii: [f32; 3],
    radius: Option<f32>,
    soft_at: Option<[f32; 4]>,
    spring_bones: Option<String>,
    of: Option<String>,
    #[serde(default)]
    density: f32,
}

#[derive(Deserialize)]
struct Catalogue {
    materials: BTreeMap<String, Material>,
    volume: Vec<Volume>,
}

fn catalogue() -> &'static Catalogue {
    static ALL: LazyLock<Catalogue> = LazyLock::new(|| toml::from_str(include_str!("../body.toml")).expect("body.toml"));
    &ALL
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Region {
    /// -1 thinner .. +1 fuller.
    #[serde(default)]
    volume: f32,
    /// 0 (default): no spring. Up to 1.
    #[serde(default)]
    softness: f32,
    material: Option<String>,
    /// Times the region's triangles are split, 0..3.
    detail: Option<u32>,
    stiffness: Option<f32>,
    damping: Option<f32>,
    travel: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Band {
    region: String,
    /// Along the bone, 0 at its start.
    at: f32,
    width_mm: f32,
    depth_mm: f32,
    #[serde(default = "one")]
    bulge: f32,
}

fn one() -> f32 {
    1.0
}

/// A character's `[body]` table.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Body {
    material: Option<String>,
    #[serde(default)]
    region: BTreeMap<String, Region>,
    #[serde(default)]
    band: Vec<Band>,
    /// A `.clip.json` of the motion tool to bend the joints with, besides the built-in poses.
    pub test_clip: Option<String>,
}

fn volume_named(name: &str) -> Option<&'static Volume> {
    catalogue().volume.iter().find(|v| v.name == name)
}

pub fn parse(table: &toml::Value) -> Result<Body, String> {
    let body: Body = table.clone().try_into().map_err(|e| format!("[body]: {e}"))?;
    let material = |name: &Option<String>| match name {
        Some(n) if !catalogue().materials.contains_key(n) => Err(format!("[body]: unknown material `{n}`; use soft, firm or rigid")),
        _ => Ok(()),
    };
    material(&body.material)?;
    let regions: Vec<&str> = catalogue().volume.iter().filter(|v| v.region).map(|v| v.name.as_str()).collect();
    for (name, r) in &body.region {
        if !regions.contains(&name.as_str()) {
            return Err(format!("[body]: unknown region `{name}`; regions are {}", regions.join(", ")));
        }
        material(&r.material)?;
        if !(-1.0..=1.0).contains(&r.volume) || !(0.0..=1.0).contains(&r.softness) || r.detail.is_some_and(|d| d > 3) {
            return Err(format!("[body.region.{name}]: volume is -1..1, softness 0..1, detail 0..3"));
        }
        if r.travel.is_some_and(|t| !(0.0..=0.8).contains(&t)) || r.stiffness.is_some_and(|v| !(0.0..=4.0).contains(&v)) || r.damping.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
            return Err(format!("[body.region.{name}]: stiffness is 0..4, damping 0..1, travel 0..0.8"));
        }
    }
    for band in &body.band {
        if volume_named(&band.region).is_none_or(|v| v.shape != "capsule") {
            return Err(format!("[[body.band]]: `{}` is not a limb or trunk segment", band.region));
        }
        if !(0.0..=1.0).contains(&band.at) || !(3.0..=200.0).contains(&band.width_mm) || !(0.0..=25.0).contains(&band.depth_mm) || !(0.0..=2.0).contains(&band.bulge) {
            return Err("[[body.band]]: at is 0..1, width_mm 3..200, depth_mm 0..25, bulge 0..2".into());
        }
    }
    Ok(body)
}

impl Body {
    fn material_of(&self, region: &str) -> Material {
        let named = self.region.get(region).and_then(|r| r.material.as_ref()).or(self.material.as_ref());
        catalogue().materials[named.map_or("soft", String::as_str)]
    }

    fn rigid(&self, region: &str) -> bool {
        let named = self.region.get(region).and_then(|r| r.material.as_ref()).or(self.material.as_ref());
        named.is_some_and(|n| n == "rigid")
    }
}

// ---- The skeleton and the surface -------------------------------------------------------------

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

pub struct Rig {
    pub worlds: Vec<Vec3>,
    pub parents: Vec<Option<usize>>,
    /// Humanoid bone name to node.
    pub bones: HashMap<String, usize>,
}

impl Rig {
    pub fn new(glb: &Glb) -> Rig {
        let nodes = glb.list("nodes");
        let mut parents = vec![None; nodes.len()];
        for (i, node) in nodes.iter().enumerate() {
            for child in node["children"].as_array().into_iter().flatten() {
                parents[int(child)] = Some(i);
            }
        }
        let local = |i: usize| {
            let t = &nodes[i]["translation"];
            vec3(t[0].as_f64().unwrap_or(0.0) as f32, t[1].as_f64().unwrap_or(0.0) as f32, t[2].as_f64().unwrap_or(0.0) as f32)
        };
        let worlds = (0..nodes.len())
            .map(|mut i| {
                let mut sum = Vec3::ZERO;
                loop {
                    sum += local(i);
                    match parents[i] {
                        Some(p) => i = p,
                        None => return sum,
                    }
                }
            })
            .collect();
        let bones = glb.json["extensions"]["VRM"]["humanoid"]["humanBones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| Some((b["bone"].as_str()?.to_string(), int(&b["node"]))))
            .collect();
        Rig { worlds, parents, bones }
    }

    fn at(&self, bone: &str) -> Option<Vec3> {
        self.bones.get(bone).map(|&n| self.worlds[n])
    }
}

/// The vertices that primitives share, with everything a split vertex must inherit.
#[derive(Clone)]
pub struct Buffer {
    /// The accessor numbers it was read from: position, normal, uv, joints, weights.
    from: [usize; 5],
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    targets: Vec<(usize, Vec<Vec3>)>,
    /// Hair, face and eyes are not part of the body and are never moved.
    pub moves: Vec<bool>,
    /// Vertices were added or their weights changed, so new accessors are needed.
    rewrite: bool,
}

#[derive(Clone)]
pub struct Piece {
    mesh: usize,
    number: usize,
    pub material: String,
    pub buffer: usize,
    pub indices: Vec<u32>,
}

#[derive(Clone)]
pub struct Surface {
    pub buffers: Vec<Buffer>,
    pub pieces: Vec<Piece>,
}

fn body_material(name: &str) -> bool {
    !(name.contains("HAIR") || name.contains("_FACE") || name.contains("_EYE") || name.contains("Face_"))
}

impl Surface {
    pub fn read(glb: &Glb) -> Surface {
        let triples = |a: usize| glb.numbers(a).chunks(3).map(|c| vec3(c[0], c[1], c[2])).collect::<Vec<_>>();
        let mut buffers: Vec<Buffer> = Vec::new();
        let mut pieces = Vec::new();
        for (mesh, m) in glb.list("meshes").iter().enumerate() {
            for (number, p) in m["primitives"].as_array().into_iter().flatten().enumerate() {
                let a = &p["attributes"];
                let from = [int(&a["POSITION"]), int(&a["NORMAL"]), int(&a["TEXCOORD_0"]), int(&a["JOINTS_0"]), int(&a["WEIGHTS_0"])];
                let buffer = buffers.iter().position(|b| b.from == from).unwrap_or_else(|| {
                    let positions = triples(from[0]);
                    let n = positions.len();
                    let targets = p["targets"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .flat_map(|t| [t["POSITION"].as_u64(), t["NORMAL"].as_u64()])
                        .flatten()
                        .map(|t| (t as usize, triples(t as usize)))
                        .collect();
                    let scale = match glb.json["accessors"][from[4]]["componentType"].as_u64() {
                        Some(5121) => 1.0 / 255.0,
                        Some(5123) => 1.0 / 65535.0,
                        _ => 1.0,
                    };
                    buffers.push(Buffer {
                        from,
                        normals: triples(from[1]),
                        uvs: glb.numbers(from[2]).chunks(2).map(|c| vec2(c[0], c[1])).collect(),
                        joints: glb.numbers(from[3]).chunks(4).map(|c| [0, 1, 2, 3].map(|k| c[k] as u16)).collect(),
                        weights: glb.numbers(from[4]).chunks(4).map(|c| [0, 1, 2, 3].map(|k| c[k] * scale)).collect(),
                        positions,
                        targets,
                        moves: vec![false; n],
                        rewrite: false,
                    });
                    buffers.len() - 1
                });
                let material = glb.json["materials"][int(&p["material"])]["name"].as_str().unwrap_or("").to_string();
                let indices: Vec<u32> = glb.numbers(int(&p["indices"])).iter().map(|v| *v as u32).collect();
                if body_material(&material) {
                    for &i in &indices {
                        buffers[buffer].moves[i as usize] = true;
                    }
                }
                pieces.push(Piece { mesh, number, material, buffer, indices });
            }
        }
        Surface { buffers, pieces }
    }

    /// Triangles of the body (not hair, face or eyes) as `(piece, corners)`.
    pub fn triangles(&self) -> impl Iterator<Item = (usize, [u32; 3])> + '_ {
        self.pieces.iter().enumerate().filter(|(_, p)| body_material(&p.material)).flat_map(|(i, p)| p.indices.chunks(3).map(move |t| (i, [t[0], t[1], t[2]])))
    }

    pub fn corners(&self, piece: usize, t: [u32; 3]) -> [Vec3; 3] {
        t.map(|i| self.buffers[self.pieces[piece].buffer].positions[i as usize])
    }

    /// Split every edge that a wanting triangle has, in every triangle that has the edge, so
    /// no vertex ends up on another triangle's side.
    fn split(&mut self, wanted: impl Fn([Vec3; 3]) -> bool) {
        let mut marked: std::collections::HashSet<[[i64; 3]; 2]> = std::collections::HashSet::new();
        let edge = |a: Vec3, b: Vec3| {
            let (a, b) = (key(a), key(b));
            if a < b { [a, b] } else { [b, a] }
        };
        for (piece, t) in self.triangles() {
            let p = self.corners(piece, t);
            if wanted(p) {
                for k in 0..3 {
                    marked.insert(edge(p[k], p[(k + 1) % 3]));
                }
            }
        }
        let mut made: HashMap<(usize, u32, u32), u32> = HashMap::new();
        for piece in &mut self.pieces {
            if !body_material(&piece.material) {
                continue;
            }
            let number = piece.buffer;
            let b = &mut self.buffers[number];
            let mut out = Vec::with_capacity(piece.indices.len());
            for t in piece.indices.chunks(3) {
                let v = [t[0], t[1], t[2]];
                let mid: [Option<u32>; 3] = [0, 1, 2].map(|k| {
                    let (i, j) = (v[k], v[(k + 1) % 3]);
                    marked.contains(&edge(b.positions[i as usize], b.positions[j as usize])).then(|| {
                        *made.entry((number, i.min(j), i.max(j))).or_insert_with(|| halfway(b, i.min(j) as usize, i.max(j) as usize))
                    })
                });
                match mid {
                    [None, None, None] => out.extend(v),
                    [Some(a), Some(c), Some(d)] => out.extend([v[0], a, d, a, v[1], c, d, c, v[2], a, c, d]),
                    _ => {
                        // Turn the triangle so that edge 0 is split and, with two, edge 1 too.
                        let turn = (0..3).find(|&k| mid[k].is_some() && mid[(k + 2) % 3].is_none()).expect("a split edge");
                        let at = |k: usize| v[(k + turn) % 3];
                        let first = mid[turn].expect("split");
                        match mid[(turn + 1) % 3] {
                            None => out.extend([at(0), first, at(2), first, at(1), at(2)]),
                            Some(second) => out.extend([first, at(1), second, at(0), first, second, at(0), second, at(2)]),
                        }
                    }
                }
            }
            piece.indices = out;
        }
    }

    /// Write the surface back into the file. Buffers whose vertices or weights changed get
    /// new accessors; the others are written over in place.
    pub fn write(&self, glb: &mut Glb) {
        for (n, b) in self.buffers.iter().enumerate() {
            let flat = |v: &[Vec3]| -> Vec<f32> { v.iter().flat_map(|p| p.to_array()).collect() };
            if !b.rewrite {
                glb.set_floats(b.from[0], &flat(&b.positions));
                glb.set_floats(b.from[1], &flat(&b.normals));
                continue;
            }
            let position = floats(glb, &flat(&b.positions), "VEC3", true);
            let normal = floats(glb, &flat(&b.normals), "VEC3", false);
            let uv = floats(glb, &b.uvs.iter().flat_map(|p| p.to_array()).collect::<Vec<_>>(), "VEC2", false);
            let joints: Vec<u8> = b.joints.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            let view = glb.add_view(joints, None);
            let joints = glb.push("accessors", json!({ "bufferView": view, "componentType": 5123, "count": b.joints.len(), "type": "VEC4" }));
            let weights = floats(glb, &b.weights.iter().flatten().copied().collect::<Vec<_>>(), "VEC4", false);
            let targets: HashMap<usize, usize> = b.targets.iter().map(|(old, d)| (*old, floats(glb, &flat(d), "VEC3", true))).collect();
            for piece in self.pieces.iter().filter(|p| p.buffer == n) {
                let bytes: Vec<u8> = piece.indices.iter().flat_map(|v| v.to_le_bytes()).collect();
                let view = glb.add_view(bytes, None);
                let indices = glb.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": piece.indices.len(), "type": "SCALAR" }));
                let p = &mut glb.json["meshes"][piece.mesh]["primitives"][piece.number];
                p["indices"] = indices.into();
                for (name, accessor) in [("POSITION", position), ("NORMAL", normal), ("TEXCOORD_0", uv), ("JOINTS_0", joints), ("WEIGHTS_0", weights)] {
                    p["attributes"][name] = accessor.into();
                }
                for t in p.get_mut("targets").and_then(Value::as_array_mut).into_iter().flatten() {
                    for name in ["POSITION", "NORMAL"] {
                        if let Some(old) = t[name].as_u64() {
                            t[name] = targets[&(old as usize)].into();
                        }
                    }
                }
            }
        }
    }
}

fn floats(glb: &mut Glb, values: &[f32], kind: &str, bounds: bool) -> usize {
    let width = match kind {
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        _ => 1,
    };
    let view = glb.add_view(values.iter().flat_map(|v| v.to_le_bytes()).collect(), None);
    let mut accessor = json!({ "bufferView": view, "componentType": 5126, "count": values.len() / width, "type": kind });
    if bounds {
        let fold = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
            (0..width).map(|k| values.iter().skip(k).step_by(width).fold(start, |a, v| pick(a, *v))).collect()
        };
        accessor["min"] = json!(fold(f32::MAX, f32::min));
        accessor["max"] = json!(fold(f32::MIN, f32::max));
    }
    glb.push("accessors", accessor)
}

/// A new vertex in the middle of an edge, with the mean of everything its ends carry.
fn halfway(b: &mut Buffer, i: usize, j: usize) -> u32 {
    b.positions.push((b.positions[i] + b.positions[j]) / 2.0);
    b.normals.push((b.normals[i] + b.normals[j]).normalize_or(b.normals[i]));
    b.uvs.push((b.uvs[i] + b.uvs[j]) / 2.0);
    let mut mix: Vec<(u16, f32)> = Vec::new();
    for v in [i, j] {
        for k in 0..4 {
            let (joint, weight) = (b.joints[v][k], b.weights[v][k] / 2.0);
            match mix.iter_mut().find(|m| m.0 == joint) {
                Some(m) => m.1 += weight,
                None => mix.push((joint, weight)),
            }
        }
    }
    let (joints, weights) = four(mix);
    b.joints.push(joints);
    b.weights.push(weights);
    for (_, d) in &mut b.targets {
        let mean = (d[i] + d[j]) / 2.0;
        d.push(mean);
    }
    b.moves.push(b.moves[i] && b.moves[j]);
    b.rewrite = true;
    b.positions.len() as u32 - 1
}

/// The four heaviest influences, adding up to one.
fn four(mut mix: Vec<(u16, f32)>) -> ([u16; 4], [f32; 4]) {
    mix.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    mix.resize(4, (0, 0.0));
    let sum: f32 = mix.iter().map(|m| m.1).sum::<f32>().max(1e-6);
    let weights = [0, 1, 2, 3].map(|k| mix[k].1 / sum);
    ([0, 1, 2, 3].map(|k| if weights[k] > 0.0 { mix[k].0 } else { 0 }), weights)
}

fn key(p: Vec3) -> [i64; 3] {
    [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i64)
}

// ---- Volumes on this avatar -------------------------------------------------------------------

#[derive(Clone)]
pub enum Shape {
    /// `radius` is the mean of the two `ends`, which follow the skin's taper.
    Capsule { from: Vec3, to: Vec3, radius: f32, ends: [f32; 2] },
    Ellipsoid { centre: Vec3, radii: Vec3 },
}

#[derive(Clone)]
pub struct Placed {
    pub name: &'static str,
    /// +1 left, -1 right, 0 the middle.
    pub side: i32,
    /// The humanoid bone it rides on.
    pub bone: String,
    pub shape: Shape,
    /// Mean distance of the skin it was fitted to from its surface, millimetres.
    pub fit_mm: Option<f32>,
}

fn bone_name(v: &Volume, bone: &str, side: i32) -> String {
    if v.sided && bone.starts_with(char::is_uppercase) {
        format!("{}{bone}", if side > 0 { "left" } else { "right" })
    } else {
        bone.to_string()
    }
}

/// Along-axis parameter and distance from the axis.
fn axial(p: Vec3, from: Vec3, to: Vec3) -> (f32, f32, Vec3) {
    let along = to - from;
    let t = (p - from).dot(along) / along.length_squared().max(1e-9);
    let on = from + along * t;
    (t, (p - on).length(), on)
}

fn median(mut v: Vec<f32>) -> Option<f32> {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied()
}

/// Place the catalogue's volumes on an avatar, sized to its skin.
pub fn fit(rig: &Rig, surface: &Surface) -> Vec<Placed> {
    let points: Vec<Vec3> = surface.buffers.iter().flat_map(|b| b.positions.iter().zip(&b.moves).filter(|(_, m)| **m).map(|(p, _)| *p)).collect();
    // The skin is what is under the clothes; fall back to everything if the file hides it.
    let skin: Vec<Vec3> = surface
        .triangles()
        .filter(|(piece, _)| surface.pieces[*piece].material.contains("SKIN"))
        .flat_map(|(piece, t)| surface.corners(piece, t))
        .collect();
    let height = rig.at("head").map_or(1.6, |h| (h.y + 0.17).max(0.5));
    let k = height / 1.6;
    let mut out = Vec::new();
    for v in &catalogue().volume {
        if v.shape == "spring" {
            continue;
        }
        let sides: &[i32] = if v.sided { &[1, -1] } else { &[0] };
        for &side in sides {
            let bone = bone_name(v, &v.bone, side);
            let bone = if bone == "chest" && rig.at("upperChest").is_some() && v.name == "chest" { "upperChest".into() } else { bone };
            let Some(from) = rig.at(&bone) else { continue };
            let (shape, fit_mm) = if v.shape == "capsule" {
                let end = bone_name(v, &v.to, side);
                // A hand or foot without finger or toe bones points the usual way.
                let to = rig.at(&end).unwrap_or(from + vec3(if v.name == "hand" { -side as f32 * 0.07 } else { 0.0 }, 0.0, if v.name == "foot" { -0.11 } else { 0.0 }) * k);
                match v.radius {
                    Some(r) => (Shape::Capsule { from, to, radius: r * k, ends: [r * k; 2] }, None),
                    None => {
                        let near = |list: &[Vec3]| -> Vec<(f32, f32)> {
                            list.iter()
                                .filter_map(|&p| {
                                    let (t, rho, _) = axial(p, from, to);
                                    let beside = side == 0 || p.x * -(side as f32) > 0.0;
                                    ((0.15..0.85).contains(&t) && rho < 0.16 * k && beside).then_some((t, rho))
                                })
                                .collect()
                        };
                        let mut found = near(&skin);
                        if found.len() < 20 {
                            found = near(&points);
                        }
                        let half = |low: bool| median(found.iter().filter(|f| (f.0 < 0.5) == low).map(|f| f.1).collect());
                        let radius = median(found.iter().map(|f| f.1).collect()).unwrap_or(0.05 * k);
                        // The halves are centred on t = 0.325 and 0.675.
                        let (near_start, near_end) = (half(true).unwrap_or(radius), half(false).unwrap_or(radius));
                        let slope = (near_end - near_start) / 0.35;
                        let ends = [near_start - slope * 0.325, near_end + slope * 0.325].map(|r| r.clamp(0.4 * radius, 1.8 * radius));
                        let error = found.iter().map(|&(t, d)| (d - (ends[0] + (ends[1] - ends[0]) * t)).abs()).sum::<f32>() / found.len().max(1) as f32 * 1000.0;
                        (Shape::Capsule { from, to, radius: (ends[0] + ends[1]) / 2.0, ends }, Some(error))
                    }
                }
            } else {
                let [out_by, up, front] = v.offset;
                let centre = from + vec3(-(side as f32) * out_by, up, -front) * k;
                let radii = Vec3::from(v.radii) * k;
                // The side of the ellipsoid that faces out of the body.
                let face = vec3(-(side as f32) * 0.3, 0.0, -front.signum()).normalize_or(-Vec3::Z);
                let reach: Vec<f32> = points
                    .iter()
                    .filter_map(|&p| {
                        let d = (p - centre) / radii;
                        let l = d.length();
                        (l > 0.5 && l < 1.8 && d.normalize().dot(face) > 0.7).then_some(l)
                    })
                    .collect();
                let scale = if v.name == "head" { 1.0 } else { median(reach.clone()).unwrap_or(1.0).clamp(0.7, 1.5) };
                let radii = radii * scale;
                let mean = (radii.x + radii.y + radii.z) / 3.0;
                let error = reach.iter().map(|d| (d / scale - 1.0).abs()).sum::<f32>() / reach.len().max(1) as f32 * mean * 1000.0;
                (Shape::Ellipsoid { centre, radii }, (!reach.is_empty() && v.name != "head").then_some(error))
            };
            out.push(Placed { name: &v.name, side, bone, shape, fit_mm });
        }
    }
    out
}

/// How much of a volume's change a rest position gets: 1 in the middle, falling smoothly to 0.
fn weight(placed: &Placed, p: Vec3) -> f32 {
    // Sided volumes let go before the midline, so one side never pulls the other.
    let side = match placed.side {
        0 => 1.0,
        s => smooth(-0.004, 0.022, p.x * -(s as f32)),
    };
    side * match placed.shape {
        Shape::Capsule { from, to, radius, .. } => {
            let (t, rho, _) = axial(p, from, to);
            smooth(-0.08, 0.28, t) * (1.0 - smooth(0.72, 1.08, t)) * (1.0 - smooth(1.35 * radius, 2.0 * radius, rho))
        }
        Shape::Ellipsoid { centre, radii } => 1.0 - smooth(0.35, 1.6, ((p - centre) / radii).length()),
    }
}

/// Where the volume and band settings take a rest position.
fn moved(body: &Body, volumes: &[Placed], p: Vec3) -> Vec3 {
    let mut out = p;
    for placed in volumes {
        let setting = body.region.get(placed.name);
        let amount = setting.map_or(0.0, |r| r.volume);
        if amount != 0.0 {
            let w = weight(placed, p);
            if w > 0.0 {
                let mut d = match placed.shape {
                    Shape::Capsule { from, to, .. } => (p - axial(p, from, to).2) * (0.30 * amount * w),
                    Shape::Ellipsoid { centre, radii } => {
                        let mean = (radii.x + radii.y + radii.z) / 3.0;
                        (p - centre).normalize_or(-Vec3::Z) * (0.36 * mean * amount * w)
                    }
                };
                // Nothing is pushed across the middle.
                if d.x * p.x < 0.0 {
                    d.x *= smooth(0.0, 0.035, p.x.abs());
                }
                out += d;
            }
        }
        let Shape::Capsule { from, to, radius, .. } = placed.shape else { continue };
        for band in body.band.iter().filter(|b| b.region == placed.name) {
            let (t, rho, on) = axial(p, from, to);
            let beside = if placed.side == 0 { 1.0 } else { smooth(-0.004, 0.022, p.x * -(placed.side as f32)) };
            let reach = beside * (1.0 - smooth(1.5 * radius, 2.1 * radius, rho));
            let press = band.depth_mm / 1000.0 * body.material_of(&band.region).press;
            if reach <= 0.0 || press <= 0.0 || rho < 1e-4 {
                continue;
            }
            let s = (t - band.at) * (to - from).length();
            let half = band.width_mm / 2000.0;
            let spill = 1.2 * half;
            let bump = |x: f32| (1.0 - x * x).max(0.0).powi(2);
            // In under the band, out beside it; the two areas are equal at `bulge` 1.
            let dent = -press * bump(s / half);
            let swell = press * band.bulge * half / (2.0 * spill) * bump((s.abs() - half - spill) / spill);
            out += (p - on) / rho * ((dent + swell) * reach);
        }
    }
    out
}

// ---- Applying ---------------------------------------------------------------------------------

fn geometric(surface: &Surface) -> HashMap<[i64; 3], Vec3> {
    // Keyed by the rest position of each vertex, summed over every triangle that touches it.
    let mut sums: HashMap<[i64; 3], Vec3> = HashMap::new();
    for (piece, t) in surface.triangles() {
        let p = surface.corners(piece, t);
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        for q in p {
            *sums.entry(key(q)).or_default() += n;
        }
    }
    sums
}

/// Move the surface, turning each normal as the surface around it turns.
fn deform(surface: &mut Surface, to: impl Fn(Vec3) -> Vec3) {
    let before = geometric(surface);
    let old: Vec<Vec<Vec3>> = surface.buffers.iter().map(|b| b.positions.clone()).collect();
    for b in &mut surface.buffers {
        for (p, moves) in b.positions.iter_mut().zip(&b.moves) {
            if *moves {
                *p = to(*p);
            }
        }
    }
    let mut after: HashMap<[i64; 3], Vec3> = HashMap::new();
    for (piece, t) in surface.triangles() {
        let b = surface.pieces[piece].buffer;
        let p = surface.corners(piece, t);
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        for i in t {
            *after.entry(key(old[b][i as usize])).or_default() += n;
        }
    }
    for (b, old) in surface.buffers.iter_mut().zip(&old) {
        for ((n, p), moves) in b.normals.iter_mut().zip(old).zip(&b.moves) {
            if !moves {
                continue;
            }
            let (Some(g0), Some(g1)) = (before.get(&key(*p)), after.get(&key(*p))) else { continue };
            let (g0, g1) = (g0.normalize_or(Vec3::Z), g1.normalize_or(Vec3::Z));
            if g0.dot(g1) < 0.999_999 {
                *n = Quat::from_rotation_arc(g0, g1) * *n;
            }
        }
    }
}

fn refine(surface: &mut Surface, body: &Body, volumes: &[Placed]) {
    for level in 0..3 {
        // `(volume, longest edge wanted, only where)`: regions by their `detail`, bands by width.
        let mut want: Vec<(&Placed, Option<&Band>)> = Vec::new();
        for placed in volumes {
            if let Some(r) = body.region.get(placed.name) {
                let default = u32::from(r.volume != 0.0 || r.softness > 0.0);
                if r.detail.unwrap_or(default) > level && !body.rigid(placed.name) {
                    want.push((placed, None));
                }
            }
            for band in body.band.iter().filter(|b| b.region == placed.name && b.depth_mm > 0.0) {
                if body.material_of(&band.region).press > 0.0 {
                    want.push((placed, Some(band)));
                }
            }
        }
        if want.is_empty() {
            break;
        }
        let wanted = |p: [Vec3; 3]| {
            let centre = (p[0] + p[1] + p[2]) / 3.0;
            let longest = (0..3).map(|k| p[k].distance(p[(k + 1) % 3])).fold(0.0, f32::max);
            want.iter().any(|(placed, band)| match (band, &placed.shape) {
                (Some(band), Shape::Capsule { from, to, radius, .. }) => {
                    let (t, rho, _) = axial(centre, *from, *to);
                    let s = (t - band.at).abs() * (*to - *from).length();
                    let side = placed.side == 0 || centre.x * -(placed.side as f32) > -0.004;
                    side && rho < 2.0 * radius && s - longest / 2.0 < band.width_mm / 1000.0 * 1.8 && longest > band.width_mm / 3000.0
                }
                _ => weight(placed, centre) > 0.15 && longest > 0.006,
            })
        };
        surface.split(wanted);
    }
}

/// Where a new spring bone pivots and where its tail rests: the pivot near the bone and the
/// tail out at the soft spot, so that a lagging tail carries the flesh with it.
fn swing(placed: &Placed, soft_at: Option<[f32; 4]>) -> (Vec3, Vec3) {
    match placed.shape {
        Shape::Capsule { from, to, radius, .. } => {
            let [t, out, up, front] = soft_at.unwrap_or([0.5, 0.0, 0.0, -0.7]);
            let pivot = from.lerp(to, t);
            let outward = vec3(-(placed.side as f32) * out, up, -front).normalize_or(Vec3::Z);
            (pivot, outward * radius)
        }
        Shape::Ellipsoid { centre, radii } => {
            let face = vec3(0.0, 0.0, if placed.name == "hips" { radii.z } else { -radii.z });
            (centre - face, face * 2.0)
        }
    }
}

/// Spring bones: retune the avatar's own, add ones where there are none, remove them from
/// rigid parts. Returns what was done.
fn springs(glb: &mut Glb, rig: &Rig, surface: &mut Surface, body: &Body, volumes: &[Placed]) -> Vec<Value> {
    let mut done = Vec::new();
    let names: Vec<String> = glb.list("nodes").iter().map(|n| n["name"].as_str().unwrap_or("").to_string()).collect();
    for v in catalogue().volume.iter().filter(|v| v.region) {
        let setting = body.region.get(&v.name).cloned().unwrap_or_default();
        let rigid = body.rigid(&v.name);
        let material = body.material_of(&v.name);
        let asked = setting.softness > 0.0;
        if !asked && !rigid {
            continue;
        }
        let stiffness = setting.stiffness.unwrap_or(material.stiffness * (1.6 - setting.softness));
        let damping = setting.damping.unwrap_or(material.damping);
        let travel = setting.travel.unwrap_or(material.travel * setting.softness);
        // The avatar's own spring bones of this part.
        let own: Vec<usize> = match &v.spring_bones {
            Some(part) => (0..names.len()).filter(|&i| names[i].starts_with("J_Sec") && names[i].contains(part.as_str())).collect(),
            None => Vec::new(),
        };
        if !glb.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"].is_array() {
            glb.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"] = json!([]);
        }
        let groups = glb.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"].as_array_mut().expect("bone groups");
        if !own.is_empty() {
            let mut taken = Vec::new();
            for group in groups.iter_mut() {
                let list = group["bones"].as_array_mut();
                let Some(list) = list else { continue };
                list.retain(|b| {
                    let inside = own.contains(&int(b));
                    if inside {
                        taken.push(b.clone());
                    }
                    !inside
                });
            }
            let like = groups.iter().find(|g| g["bones"].as_array().is_some_and(Vec::is_empty)).cloned();
            groups.retain(|g| g["bones"].as_array().is_some_and(|b| !b.is_empty()));
            if rigid {
                if !taken.is_empty() {
                    done.push(json!({ "region": v.name, "action": "removed", "bones": taken.len() }));
                }
                continue;
            }
            if !taken.is_empty() {
                let mut group = like.unwrap_or_else(|| json!({ "gravityPower": 0, "gravityDir": { "x": 0, "y": -1, "z": 0 }, "center": -1, "hitRadius": 0.02, "colliderGroups": [] }));
                group["comment"] = v.name.clone().into();
                group["stiffiness"] = json!(stiffness);
                group["dragForce"] = json!(damping);
                group["bones"] = taken.clone().into();
                groups.push(group);
                done.push(json!({ "region": v.name, "action": "retuned", "bones": taken.len(), "stiffness": stiffness, "damping": damping }));
                continue;
            }
        }
        if rigid || v.shape == "spring" {
            continue;
        }
        // None of its own: a new bone at the soft spot, and the surface round it weighted to it.
        for placed in volumes.iter().filter(|p| p.name == v.name) {
            let Some(&parent) = rig.bones.get(&placed.bone) else { continue };
            let (centre, reach) = swing(placed, v.soft_at);
            let tag = ["R", "C", "L"][(placed.side + 1) as usize];
            let name = format!("J_Sec_{tag}_{}", v.name);
            let tail = glb.push("nodes", json!({ "name": format!("{name}_end"), "translation": reach.to_array() }));
            let local = centre - rig.worlds[parent];
            let node = glb.push("nodes", json!({ "name": name, "translation": local.to_array(), "children": [tail] }));
            let list = &mut glb.json["nodes"][parent]["children"];
            if !list.is_array() {
                *list = json!([]);
            }
            list.as_array_mut().expect("children").push(node.into());
            // Into every skin, so any mesh can follow it.
            let mut joint_of = Vec::new();
            let mut rewritten: HashMap<usize, usize> = HashMap::new();
            for s in 0..glb.list("skins").len() {
                let joints = glb.json["skins"][s]["joints"].as_array().map_or(0, Vec::len);
                let old = int(&glb.json["skins"][s]["inverseBindMatrices"]);
                let new = *rewritten.entry(old).or_insert_with(|| {
                    let mut matrices = glb.numbers(old);
                    matrices.extend([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -centre.x, -centre.y, -centre.z, 1.0]);
                    floats(glb, &matrices, "MAT4", false)
                });
                glb.json["skins"][s]["inverseBindMatrices"] = new.into();
                glb.json["skins"][s]["joints"].as_array_mut().expect("joints").push(node.into());
                joint_of.push(joints as u16);
            }
            // The mesh each buffer is drawn in tells which skin its joint numbers mean.
            let skin_of_mesh: HashMap<usize, usize> =
                glb.list("nodes").iter().filter_map(|n| Some((n["mesh"].as_u64()? as usize, n["skin"].as_u64()? as usize))).collect();
            let mut count = 0;
            for (b, buffer) in surface.buffers.iter_mut().enumerate() {
                let Some(piece) = surface.pieces.iter().find(|p| p.buffer == b) else { continue };
                let Some(&skin) = skin_of_mesh.get(&piece.mesh) else { continue };
                for i in 0..buffer.positions.len() {
                    let f = travel * weight(placed, buffer.positions[i]);
                    if !buffer.moves[i] || f < 0.01 {
                        continue;
                    }
                    let mut mix: Vec<(u16, f32)> = (0..4).map(|k| (buffer.joints[i][k], buffer.weights[i][k] * (1.0 - f))).collect();
                    mix.push((joint_of[skin], f));
                    (buffer.joints[i], buffer.weights[i]) = four(mix);
                    buffer.rewrite = true;
                    count += 1;
                }
            }
            let groups = glb.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"].as_array_mut().expect("bone groups");
            groups.push(json!({
                "comment": v.name, "stiffiness": stiffness, "gravityPower": 0, "gravityDir": { "x": 0, "y": -1, "z": 0 },
                "dragForce": damping, "center": -1, "hitRadius": 0.02, "bones": [node], "colliderGroups": [],
            }));
            done.push(json!({ "region": v.name, "action": "added", "bone": name, "vertices": count, "stiffness": stiffness, "damping": damping, "travel": travel }));
        }
    }
    done
}

/// Shape the avatar in `glb` as the character's `[body]` says and report how the surface fared.
pub fn apply(glb: &mut Glb, body: &Body) -> Value {
    let rig = Rig::new(glb);
    let mut surface = Surface::read(glb);
    let volumes = fit(&rig, &surface);
    let untouched = surface.clone();
    refine(&mut surface, body, &volumes);
    // The same refinement without the shaping, to measure the shaping alone.
    let split = surface.clone();
    deform(&mut surface, |p| moved(body, &volumes, p));
    let continuity = crate::bodycheck::continuity(&untouched, &split, &surface, &volumes);
    let clip = body.test_clip.as_deref().map(|path| crate::bodycheck::Clip::read(std::path::Path::new(path), &rig, glb));
    let (clip, clip_error) = match clip {
        Some(Ok(clip)) => (Some(clip), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    let posed = crate::bodycheck::posed(&rig, glb, &split, &surface, &volumes, clip.as_ref());
    let springs = springs(glb, &rig, &mut surface, body, &volumes);
    surface.write(glb);
    let fit: Vec<Value> = volumes
        .iter()
        .filter_map(|v| v.fit_mm.map(|mm| json!({ "volume": v.name, "side": v.side, "fit_mm": crate::thousandths(mm) })))
        .collect();
    json!({
        "triangles": [untouched.triangles().count(), surface.triangles().count()],
        "springs": springs,
        "volume_fit": fit,
        "continuity": continuity,
        "posed": posed,
        "test_clip_error": clip_error,
        "compression": "baked into the rest mesh; moving it at run time would need a morph target per band and something to drive it",
    })
}

/// The volumes as the motion tool reads them: bone, shape, size and mass. Positions are
/// metres from the bone's node.
pub fn sidecar(glb: &Glb, body: &Body) -> Value {
    let rig = Rig::new(glb);
    let surface = Surface::read(glb);
    let list: Vec<Value> = fit(&rig, &surface)
        .iter()
        .map(|v| {
            let meta = volume_named(v.name).expect("catalogue");
            let at = rig.at(&v.bone).unwrap_or(Vec3::ZERO);
            let round = |p: Vec3| p.to_array().map(crate::thousandths);
            let scale = 1.0 + 0.3 * body.region.get(v.name).map_or(0.0, |r| r.volume);
            let (shape, volume) = match v.shape {
                Shape::Capsule { from, to, radius, ends } => {
                    let radius = radius * scale;
                    let [a, b] = ends.map(|r| r * scale);
                    let length = from.distance(to);
                    let shape = json!({
                        "type": "capsule", "from": round(from - at), "to": round(to - at),
                        "radius": crate::thousandths(radius), "radius_from": crate::thousandths(a), "radius_to": crate::thousandths(b),
                    });
                    // A cut cone.
                    (shape, std::f32::consts::PI / 3.0 * (a * a + a * b + b * b) * length)
                }
                Shape::Ellipsoid { centre, radii } => {
                    let radii = radii * scale;
                    let shape = json!({ "type": "ellipsoid", "centre": round(centre - at), "radii": round(radii) });
                    (shape, 4.0 / 3.0 * std::f32::consts::PI * radii.x * radii.y * radii.z)
                }
            };
            let side = match v.side {
                1 => "left",
                -1 => "right",
                _ => "centre",
            };
            let mut out = json!({
                "name": v.name,
                "side": side,
                "bone": v.bone,
                "node": rig.bones.get(&v.bone).and_then(|&n| glb.json["nodes"][n]["name"].as_str()),
                "shape": shape,
                "density": meta.density,
                "material": body.region.get(v.name).and_then(|r| r.material.as_ref()).or(body.material.as_ref()),
                "mass_kg": crate::thousandths(volume * meta.density),
            });
            if let Some(of) = &meta.of {
                // Part of another volume: for collision, not to be added to the total.
                out["part_of"] = of.clone().into();
            }
            out
        })
        .collect();
    let total: f64 = list.iter().filter(|v| v.get("part_of").is_none()).filter_map(|v| v["mass_kg"].as_f64()).sum();
    json!({
        "format": "tametsume-body-1",
        "space": "VRM 0.x file: metres, facing -Z, offsets from the bone's node in the rest pose",
        "total_mass_kg": (total * 1000.0).round() / 1000.0,
        "volumes": list,
    })
}

/// The regions and materials, for `params` and the guide.
pub fn document() -> String {
    let c = catalogue();
    let mut out = String::from(
        "\n## [body]: regions of a full-body avatar\n\nOnly a `[base]` avatar has a body; a generated head and shoulders takes none of this. \
         `[body.region.<name>]` takes `volume` (-1..1), `softness` (0..1; 0, the default, adds no spring), `material`, `detail` (0..3 times split) \
         and `stiffness` / `damping` / `travel` to override the material. `[body] material` sets one for the whole figure. \
         `[[body.band]]` (`region`, `at` 0..1 along the bone, `width_mm`, `depth_mm`, `bulge`) presses a strap or stocking top into a limb.\n\n\
         | region | volume | spring |\n|---|---|---|\n",
    );
    for v in c.volume.iter().filter(|v| v.region) {
        let shape = if v.shape == "spring" { "" } else { "yes" };
        let spring = match &v.spring_bones {
            Some(part) => format!("the avatar's own `{part}` bones{}", if v.shape == "spring" { " only" } else { ", else a new one" }),
            None => "a new one".to_string(),
        };
        out += &format!("| `{}` | {shape} | {spring} |\n", v.name);
    }
    out += "\n| material | stiffness | damping | travel | gives under a band |\n|---|---|---|---|---|\n";
    for (name, m) in &c.materials {
        out += &format!("| `{name}` | {} | {} | {} | {} |\n", m.stiffness, m.damping, m.travel, m.press);
    }
    out
}

/// A test pose by node: turns against the parent, or world turns as a motion clip gives.
#[derive(Clone, Default)]
pub struct Pose {
    pub local: HashMap<usize, Mat3>,
    pub world: HashMap<usize, Mat3>,
}

impl Pose {
    /// From `(humanoid bone, axis, degrees)` turns against the parent.
    pub fn bent(rig: &Rig, turns: &[(&str, Vec3, f32)]) -> Pose {
        let mut pose = Pose::default();
        for (bone, axis, degrees) in turns {
            if let Some(&node) = rig.bones.get(*bone) {
                let turn = pose.local.entry(node).or_insert(Mat3::IDENTITY);
                *turn = Mat3::from_axis_angle(*axis, degrees.to_radians()) * *turn;
            }
        }
        pose
    }
}

/// Where every node goes in a pose: its place and its world turn.
pub fn placed_nodes(rig: &Rig, pose: &Pose) -> Vec<(Vec3, Mat3)> {
    fn place(i: usize, rig: &Rig, pose: &Pose, done: &mut Vec<Option<(Vec3, Mat3)>>) -> (Vec3, Mat3) {
        if let Some(found) = done[i] {
            return found;
        }
        let (at, turn) = match rig.parents[i] {
            Some(p) => {
                let (at, turn) = place(p, rig, pose, done);
                (at + turn * (rig.worlds[i] - rig.worlds[p]), turn)
            }
            None => (rig.worlds[i], Mat3::IDENTITY),
        };
        let own = pose.world.get(&i).copied().unwrap_or_else(|| turn * pose.local.get(&i).copied().unwrap_or(Mat3::IDENTITY));
        done[i] = Some((at, own));
        (at, own)
    }
    let mut done = vec![None; rig.worlds.len()];
    (0..rig.worlds.len()).map(|i| place(i, rig, pose, &mut done)).collect()
}

/// The surface bent into `pose` by the file's own skin weights, and where the nodes went.
pub fn skinned(rig: &Rig, glb: &Glb, surface: &Surface, pose: &Pose) -> (Surface, Vec<Vec3>) {
    let world = placed_nodes(rig, pose);
    let skin_of_mesh: HashMap<usize, usize> =
        glb.list("nodes").iter().filter_map(|n| Some((n["mesh"].as_u64()? as usize, n["skin"].as_u64()? as usize))).collect();
    let mut out = surface.clone();
    for (b, buffer) in out.buffers.iter_mut().enumerate() {
        let Some(piece) = surface.pieces.iter().find(|p| p.buffer == b) else { continue };
        let Some(&skin) = skin_of_mesh.get(&piece.mesh) else { continue };
        let joints: Vec<usize> = glb.json["skins"][skin]["joints"].as_array().into_iter().flatten().map(int).collect();
        for i in 0..buffer.positions.len() {
            let (mut p, mut normal) = (Vec3::ZERO, Vec3::ZERO);
            let rest = buffer.positions[i];
            for k in 0..4 {
                let w = buffer.weights[i][k];
                if w <= 0.0 {
                    continue;
                }
                let Some(&node) = joints.get(buffer.joints[i][k] as usize) else { continue };
                // Bones added after the rig was read ride with the surface unmoved.
                let Some(&(at, turn)) = world.get(node) else { continue };
                p += (at + turn * (rest - rig.worlds[node])) * w;
                normal += turn * buffer.normals[i] * w;
            }
            buffer.positions[i] = p;
            buffer.normals[i] = normal.normalize_or(buffer.normals[i]);
        }
    }
    (out, world.into_iter().map(|w| w.0).collect())
}
