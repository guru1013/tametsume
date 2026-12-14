//! A character made by correcting a finished VRM instead of generating one.
//!
//! `[base] model = "x.vrm"` names the avatar. Its own meshes, textures, skeleton, expressions
//! and licence are kept; `[base]` shape values move the face with smooth deformers (the same
//! ones on every expression), hair may come from a second file, and colours given in the file
//! repaint the textures. The result is written back as a VRM.
//!
//! Only VRM 0.x as VRoid Studio writes it is handled: materials are told apart by the VRoid
//! names (`_SKIN`, `EyeIris`, `HAIR` and so on) and bones are unrotated at rest.

use crate::glb::Glb;
use crate::matching::{Anchors, Kindview, decode_png};
use crate::mesh::{Alpha, Image, Material, Mesh, Model, Part, Primitive, Surface};
use crate::registry::Character;
use crate::curve::lerp;
use crate::hair::Sections;
use crate::sliders::Warp;
use std::cell::OnceCell;
use glam::{Vec2, Vec3, Vec4, vec2, vec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// The files a character is built on.
#[derive(Clone, Default, Debug)]
pub struct Files {
    pub model: PathBuf,
    /// Take the hair from this file instead.
    pub hair: Option<PathBuf>,
    /// Hair strands to leave out, numbered as `hair_strands` in the report and on the sheet.
    pub drop_hair: Vec<usize>,
    /// Height of the mouth in metres, as the file has it, for a face whose mouth is not painted
    /// so that it can be found.
    pub mouth_y: Option<f32>,
}

pub use crate::basepaint::{MaterialPaint, Paint, parse_materials};

/// Parameters `fit` may move on a base character. Nose depth is set from the nose estimate.
pub const FITTED: &[&str] = &[
    "base.eye_size",
    "base.eye_open",
    "base.eye_spacing",
    "base.eye_height",
    "base.chin_length",
    "base.jaw_width",
    "base.hair_volume",
    "base.hair_length",
];

pub(crate) fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

pub(crate) fn indices_of(v: &Value) -> Vec<usize> {
    v.as_array().into_iter().flatten().map(int).collect()
}

pub(crate) fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---- The skeleton ----------------------------------------------------------------------------

pub(crate) fn parents(glb: &Glb) -> Vec<Option<usize>> {
    let mut out = vec![None; glb.list("nodes").len()];
    for (i, node) in glb.list("nodes").iter().enumerate() {
        for child in indices_of(&node["children"]) {
            out[child] = Some(i);
        }
    }
    out
}

fn translation(node: &Value) -> Vec3 {
    let t = &node["translation"];
    vec3(t[0].as_f64().unwrap_or(0.0) as f32, t[1].as_f64().unwrap_or(0.0) as f32, t[2].as_f64().unwrap_or(0.0) as f32)
}

/// World positions of all nodes; VRoid skeletons have no rotation or scale at rest.
pub(crate) fn worlds(glb: &Glb) -> Vec<Vec3> {
    let parents = parents(glb);
    (0..parents.len())
        .map(|mut i| {
            let mut sum = Vec3::ZERO;
            loop {
                sum += translation(&glb.json["nodes"][i]);
                match parents[i] {
                    Some(p) => i = p,
                    None => return sum,
                }
            }
        })
        .collect()
}

pub(crate) fn named(glb: &Glb, name: &str) -> Option<usize> {
    glb.list("nodes").iter().position(|n| n["name"] == name)
}

/// Move bones to new world positions, and the skins' bind matrices with them, so the mesh
/// stays exactly where it is in the rest pose.
fn move_bones(glb: &mut Glb, moved: &BTreeMap<usize, Vec3>) {
    let before = worlds(glb);
    let parents = parents(glb);
    let after = |i: usize| *moved.get(&i).unwrap_or(&before[i]);
    let touched: Vec<usize> =
        (0..before.len()).filter(|&i| moved.contains_key(&i) || parents[i].is_some_and(|p| moved.contains_key(&p))).collect();
    for i in touched {
        let local = after(i) - parents[i].map_or(Vec3::ZERO, after);
        glb.json["nodes"][i]["translation"] = json!(local.to_array());
    }
    let skins: Vec<(Vec<usize>, usize)> =
        glb.list("skins").iter().map(|s| (indices_of(&s["joints"]), int(&s["inverseBindMatrices"]))).collect();
    let mut done = HashSet::new();
    for (joints, accessor) in skins {
        if !done.insert(accessor) {
            continue;
        }
        let mut matrices = glb.numbers(accessor);
        for (k, joint) in joints.iter().enumerate() {
            if let Some(to) = moved.get(joint) {
                let delta = *to - before[*joint];
                for axis in 0..3 {
                    matrices[k * 16 + 12 + axis] -= delta[axis];
                }
            }
        }
        glb.set_floats(accessor, &matrices);
    }
}

// ---- Primitives ------------------------------------------------------------------------------

#[derive(Clone)]
pub(crate) struct Prim {
    pub(crate) mesh: usize,
    /// Its place among the primitives of its mesh.
    pub(crate) number: usize,
    pub(crate) material: usize,
    pub(crate) name: String,
    pub(crate) position: usize,
    pub(crate) normal: usize,
    pub(crate) uv: usize,
    pub(crate) indices: usize,
    pub(crate) targets: Vec<usize>,
}

impl Prim {
    pub(crate) fn hair(&self) -> bool {
        self.name.contains("HAIR")
    }
    pub(crate) fn face_skin(&self) -> bool {
        self.name.contains("_Face_00_SKIN")
    }
}

pub(crate) fn primitives(glb: &Glb) -> Vec<Prim> {
    let mut out = Vec::new();
    for (mesh, m) in glb.list("meshes").iter().enumerate() {
        for (number, p) in m["primitives"].as_array().into_iter().flatten().enumerate() {
            let material = int(&p["material"]);
            out.push(Prim {
                mesh,
                number,
                material,
                name: glb.json["materials"][material]["name"].as_str().unwrap_or("").to_string(),
                position: int(&p["attributes"]["POSITION"]),
                normal: int(&p["attributes"]["NORMAL"]),
                uv: int(&p["attributes"]["TEXCOORD_0"]),
                indices: int(&p["indices"]),
                targets: p["targets"].as_array().into_iter().flatten().filter_map(|t| t["POSITION"].as_u64()).map(|i| i as usize).collect(),
            });
        }
    }
    out
}

pub(crate) fn triples(flat: &[f32]) -> Vec<Vec3> {
    flat.chunks(3).map(|c| vec3(c[0], c[1], c[2])).collect()
}

pub(crate) fn indices(glb: &Glb, accessor: usize) -> Vec<usize> {
    glb.numbers(accessor).iter().map(|v| *v as usize).collect()
}

// ---- Hair from another file ------------------------------------------------------------------

fn licence(glb: &Glb) -> Vec<Value> {
    let meta = &glb.json["extensions"]["VRM"]["meta"];
    ["licenseName", "allowedUserName", "violentUssageName", "sexualUssageName", "commercialUssageName"]
        .iter()
        .map(|k| meta[*k].clone())
        .collect()
}

fn copy_accessor(to: &mut Glb, from: &Glb, accessor: usize, done: &mut HashMap<usize, usize>) -> usize {
    if let Some(i) = done.get(&accessor) {
        return *i;
    }
    let mut a = from.json["accessors"][accessor].clone();
    let view = int(&a["bufferView"]);
    let new_view = to.add_view(from.views[view].clone(), Some(&from.json["bufferViews"][view]));
    a["bufferView"] = new_view.into();
    let i = to.push("accessors", a);
    done.insert(accessor, i);
    i
}

fn copy_texture(to: &mut Glb, from: &Glb, texture: usize, done: &mut HashMap<usize, usize>) -> usize {
    if let Some(i) = done.get(&texture) {
        return *i;
    }
    let mut t = from.json["textures"][texture].clone();
    let mut image = from.json["images"][int(&t["source"])].clone();
    image["bufferView"] = to.add_view(from.image(int(&t["source"])).to_vec(), None).into();
    t["source"] = to.push("images", image).into();
    if let Some(s) = t["sampler"].as_u64() {
        t["sampler"] = to.push("samplers", from.json["samplers"][s as usize].clone()).into();
    }
    let i = to.push("textures", t);
    done.insert(texture, i);
    i
}

/// Every `{ "index": n }` under a `...Texture` key of a glTF material.
fn remap_textures(to: &mut Glb, from: &Glb, value: &mut Value, done: &mut HashMap<usize, usize>) {
    let Some(map) = value.as_object_mut() else { return };
    for (key, v) in map.iter_mut() {
        if key.ends_with("Texture")
            && let Some(i) = v["index"].as_u64()
        {
            v["index"] = copy_texture(to, from, i as usize, done).into();
        } else {
            remap_textures(to, from, v, done);
        }
    }
}

fn copy_material(to: &mut Glb, from: &Glb, material: usize, textures: &mut HashMap<usize, usize>) -> usize {
    let mut m = from.json["materials"][material].clone();
    remap_textures(to, from, &mut m, textures);
    let mut props = from.json["extensions"]["VRM"]["materialProperties"][material].clone();
    if let Some(map) = props["textureProperties"].as_object_mut() {
        for v in map.values_mut() {
            *v = copy_texture(to, from, int(v), textures).into();
        }
    }
    let i = to.push("materials", m);
    to.json["extensions"]["VRM"]["materialProperties"].as_array_mut().expect("VRM materials").push(props);
    i
}

/// Copy `node` and what hangs below it, keeping already known nodes.
fn copy_node(to: &mut Glb, from: &Glb, node: usize, map: &mut HashMap<usize, usize>) -> usize {
    let mut n = from.json["nodes"][node].clone();
    let children = indices_of(&n["children"]);
    n.as_object_mut().expect("node").remove("children");
    let i = to.push("nodes", n);
    map.insert(node, i);
    for child in children {
        if map.contains_key(&child) {
            continue;
        }
        let c = copy_node(to, from, child, map);
        add_child(to, i, c);
    }
    i
}

fn add_child(glb: &mut Glb, parent: usize, child: usize) {
    let list = &mut glb.json["nodes"][parent]["children"];
    if !list.is_array() {
        *list = json!([]);
    }
    list.as_array_mut().expect("children").push(child.into());
}

/// A mesh whose hair was all it had must go: glTF does not allow one without primitives.
pub(crate) fn remove_empty_meshes(glb: &mut Glb) {
    let keep: Vec<bool> = glb.list("meshes").iter().map(|m| m["primitives"].as_array().is_some_and(|p| !p.is_empty())).collect();
    let new: Vec<usize> = keep.iter().scan(0, |n, k| {
        let at = *n;
        *n += usize::from(*k);
        Some(at)
    })
    .collect();
    for node in glb.json["nodes"].as_array_mut().into_iter().flatten() {
        let Some(mesh) = node["mesh"].as_u64().map(|m| m as usize) else { continue };
        let map = node.as_object_mut().expect("node");
        if keep[mesh] {
            map.insert("mesh".into(), new[mesh].into());
        } else {
            map.remove("mesh");
            map.remove("skin");
        }
    }
    let mut i = 0;
    glb.json["meshes"].as_array_mut().expect("meshes").retain(|_| {
        i += 1;
        keep[i - 1]
    });
}

/// Take the hair of `from` (mesh, materials, textures, bones and springs) into `to`, whose own
/// hair is removed.
fn graft(to: &mut Glb, from: &Glb) -> Result<(), String> {
    if licence(to) != licence(from) {
        return Err("the two files carry different licence terms; the result could not state one honestly".into());
    }
    let source = primitives(from);
    let mesh = source.iter().find(|p| p.hair()).map(|p| p.mesh).ok_or("the hair file has no hair material")?;
    if source.iter().any(|p| p.mesh == mesh && !p.hair()) {
        return Err("the hair file does not keep its hair in a mesh of its own".into());
    }
    // Remove the base's own hair primitives, wherever they sit.
    let hairy: Vec<usize> = primitives(to).iter().filter(|p| p.hair()).map(|p| p.material).collect();
    for m in to.json["meshes"].as_array_mut().into_iter().flatten() {
        if let Some(list) = m["primitives"].as_array_mut() {
            list.retain(|p| !hairy.contains(&int(&p["material"])));
        }
    }

    let (from_parents, from_worlds) = (parents(from), worlds(from));
    let head = |g: &Glb| named(g, "J_Bip_C_Head").ok_or("no J_Bip_C_Head bone: not a VRoid file");
    let shift = worlds(to)[head(to)?] - from_worlds[head(from)?];
    let holder = from.list("nodes").iter().position(|n| n["mesh"].as_u64() == Some(mesh as u64)).ok_or("hair mesh without a node")?;
    let skin = int(&from.json["nodes"][holder]["skin"]);
    let joints = indices_of(&from.json["skins"][skin]["joints"]);

    // Bones both files have, by name.
    let mut map: HashMap<usize, usize> = HashMap::new();
    for &j in &joints {
        let name = from.json["nodes"][j]["name"].as_str().unwrap_or("");
        if !name.starts_with("HairJoint")
            && let Some(i) = named(to, name)
        {
            map.insert(j, i);
        }
    }
    let base_worlds = worlds(to);
    for &j in &joints {
        if map.contains_key(&j) {
            continue;
        }
        // The top of this chain, and the bone it hangs from.
        let mut top = j;
        while let Some(p) = from_parents[top] {
            if map.contains_key(&p) {
                break;
            }
            top = p;
        }
        let parent = from_parents[top].ok_or("a hair bone hangs from nothing the base has")?;
        let anchor = map[&parent];
        let new = copy_node(to, from, top, &mut map);
        let local = from_worlds[top] + shift - base_worlds[anchor];
        to.json["nodes"][new]["translation"] = json!(local.to_array());
        add_child(to, anchor, new);
    }

    let new_joints: Vec<usize> = joints.iter().map(|j| map[j]).collect();
    let world = worlds(to);
    let matrices: Vec<u8> = new_joints
        .iter()
        .flat_map(|&j| {
            let mut m = glam::Mat4::from_translation(-world[j]).to_cols_array();
            m[15] = 1.0;
            m
        })
        .flat_map(f32::to_le_bytes)
        .collect();
    let view = to.add_view(matrices, None);
    let accessor = to.push("accessors", json!({ "bufferView": view, "componentType": 5126, "count": new_joints.len(), "type": "MAT4" }));
    let new_skin = to.push("skins", json!({ "joints": new_joints, "inverseBindMatrices": accessor }));

    let (mut accessors, mut textures, mut materials) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut mesh_value = from.json["meshes"][mesh].clone();
    let mut kept = Vec::new();
    for p in mesh_value["primitives"].as_array().into_iter().flatten() {
        let mut p = p.clone();
        for (_, a) in p["attributes"].as_object_mut().expect("attributes").iter_mut() {
            *a = copy_accessor(to, from, int(a), &mut accessors).into();
        }
        p["indices"] = copy_accessor(to, from, int(&p["indices"]), &mut accessors).into();
        let material = int(&p["material"]);
        let new = *materials.entry(material).or_insert_with(|| copy_material(to, from, material, &mut textures));
        p["material"] = new.into();
        kept.push(p);
    }
    mesh_value["primitives"] = kept.into();
    let new_mesh = to.push("meshes", mesh_value);
    let mut node = from.json["nodes"][holder].clone();
    node["mesh"] = new_mesh.into();
    node["skin"] = new_skin.into();
    node.as_object_mut().expect("node").remove("children");
    let node = to.push("nodes", node);
    to.json["scenes"][0]["nodes"].as_array_mut().expect("scene").push(node.into());

    // Positions shift with the head; each accessor once.
    let moved: HashSet<usize> = primitives(to).iter().filter(|p| p.mesh == new_mesh).map(|p| p.position).collect();
    for accessor in moved {
        let values: Vec<f32> = triples(&to.numbers(accessor)).iter().flat_map(|p| (*p + shift).to_array()).collect();
        to.set_floats(accessor, &values);
    }

    // Springs that swing copied hair bones, with the colliders they use.
    let groups = from.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"].clone();
    let colliders = from.json["extensions"]["VRM"]["secondaryAnimation"]["colliderGroups"].clone();
    let mut collider_map: HashMap<usize, usize> = HashMap::new();
    for group in groups.as_array().into_iter().flatten() {
        let bones = indices_of(&group["bones"]);
        let ours = !bones.is_empty()
            && bones.iter().all(|b| from.json["nodes"][*b]["name"].as_str().is_some_and(|n| n.starts_with("HairJoint")) && map.contains_key(b));
        if !ours {
            continue;
        }
        let mut group = group.clone();
        group["bones"] = bones.iter().map(|b| map[b]).collect::<Vec<_>>().into();
        let mut used = Vec::new();
        for c in indices_of(&group["colliderGroups"]) {
            if let Some(i) = collider_map.get(&c) {
                used.push(*i);
                continue;
            }
            let mut value = colliders[c].clone();
            let name = from.json["nodes"][int(&value["node"])]["name"].as_str().unwrap_or("");
            let Some(at) = named(to, name) else { continue };
            value["node"] = at.into();
            let list = to.json["extensions"]["VRM"]["secondaryAnimation"]["colliderGroups"].as_array_mut().expect("colliders");
            list.push(value);
            collider_map.insert(c, list.len() - 1);
            used.push(list.len() - 1);
        }
        group["colliderGroups"] = used.into();
        to.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"].as_array_mut().expect("springs").push(group);
    }
    remove_empty_meshes(to);
    Ok(())
}

// ---- What is where on the face ---------------------------------------------------------------

/// A point on a triangle of the undeformed face, so it can follow any deformation.
#[derive(Clone, Copy)]
struct Spot {
    vertices: [usize; 3],
    weights: [f32; 3],
}

/// Metres in the file to head heights here (chin at y = 0, face +Z, character's left +X).
#[derive(Clone, Copy)]
struct Frame {
    chin_y: f32,
    z: f32,
    height: f32,
}

impl Frame {
    /// VRM 0 avatars face -Z; ours face +Z, so turn half way round.
    fn to(self, p: Vec3) -> Vec3 {
        (vec3(-p.x, p.y, -p.z) - vec3(0.0, self.chin_y, self.z)) / self.height
    }
    fn from(self, p: Vec3) -> Vec3 {
        let q = p * self.height + vec3(0.0, self.chin_y, self.z);
        vec3(-q.x, q.y, -q.z)
    }
    fn direction(self, n: Vec3) -> Vec3 {
        vec3(-n.x, n.y, -n.z)
    }
}

/// Sizes the deformers are shaped by, in head heights.
#[derive(Clone, Copy, Debug)]
struct Sizes {
    eye_x: f32,
    eye_y: f32,
    eye_z: f32,
    /// Half width and half height of an eye.
    a: f32,
    b: f32,
    mouth_y: f32,
    nose: Vec3,
}

pub struct Source {
    glb: Glb,
    frame: Frame,
    sizes: Sizes,
    /// Undeformed face vertices, shared by every face primitive.
    face: Vec<Vec3>,
    seam: Vec<f32>,
    skin_triangles: Vec<[usize; 3]>,
    spots: BTreeMap<&'static str, Spot>,
    hair: Vec<Vec3>,
    /// How the mouth was found: `painted`, `FaceMouth` or `mouth_y`.
    pub mouth_from: &'static str,
    /// The number each strand of the hair had before `drop_hair` left some out.
    pub strand_numbers: Vec<usize>,
}

fn at(spot: &Spot, positions: &[Vec3]) -> Vec3 {
    (0..3).map(|k| positions[spot.vertices[k]] * spot.weights[k]).sum()
}

/// Points spread over a primitive where its texture is more than half opaque.
fn visible(glb: &Glb, prim: &Prim, positions: &[Vec3], steps: usize) -> Vec<(Spot, Vec3, [u8; 3])> {
    let uvs: Vec<Vec2> = glb.numbers(prim.uv).chunks(2).map(|c| vec2(c[0], c[1])).collect();
    let texture = glb.json["materials"][prim.material]["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64();
    let image = texture.and_then(|t| decode_png(glb.image(int(&glb.json["textures"][t as usize]["source"]))).ok());
    let mut out = Vec::new();
    for t in indices(glb, prim.indices).chunks(3) {
        for i in 0..=steps {
            for j in 0..=steps - i {
                let w = [i as f32 / steps as f32, j as f32 / steps as f32, (steps - i - j) as f32 / steps as f32];
                let uv: Vec2 = (0..3).map(|k| uvs[t[k]] * w[k]).sum();
                let mut color = [255; 3];
                if let Some(image) = &image {
                    let x = ((uv.x.rem_euclid(1.0) * image.width as f32) as usize).min(image.width - 1);
                    let y = ((uv.y.clamp(0.0, 1.0) * image.height as f32) as usize).min(image.height - 1);
                    if image.pixels[(y * image.width + x) * 4 + 3] < 128 {
                        continue;
                    }
                    color = image.get(x, y);
                }
                let spot = Spot { vertices: [t[0], t[1], t[2]], weights: w };
                out.push((spot, at(&spot, positions), color));
            }
        }
    }
    out
}

fn best(list: &[(Spot, Vec3, [u8; 3])], key: impl Fn(Vec3) -> f32) -> Option<(Spot, Vec3)> {
    list.iter().map(|s| (s.0, s.1)).max_by(|a, b| key(a.1).total_cmp(&key(b.1)))
}

impl Source {
    fn open(files: &Files) -> Result<Source, String> {
        let mut glb = Glb::read(&files.model)?;
        if !glb.json["extensions"]["VRM"].is_object() {
            return Err(format!("{}: only VRM 0.x is handled", files.model.display()));
        }
        if let Some(hair) = &files.hair {
            graft(&mut glb, &Glb::read(hair)?)?;
        }
        // Strands keep the numbers they had before any were dropped.
        let total = crate::strands::strands(&glb).len();
        let strand_numbers = (0..total).filter(|k| !files.drop_hair.contains(k)).collect();
        if !files.drop_hair.is_empty() {
            // Strands as the report numbers them: locks of a merged VRoid hair mesh by the
            // bone chain they swing on, or by the pieces they are made of.
            crate::strands::drop(&mut glb, &files.drop_hair)?;
        }

        let prims = primitives(&glb);
        let find = |what: &str| {
            prims.iter().find(|p| p.name.contains(what)).ok_or_else(|| format!("no `{what}` material: not a VRoid face"))
        };
        let skin = find("_Face_00_SKIN")?.clone();
        let metres = triples(&glb.numbers(skin.position));
        // The ears are the second skin primitive; the first is the face itself.
        let skin_triangles: Vec<[usize; 3]> = indices(&glb, skin.indices).chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
        let used: HashSet<usize> = skin_triangles.iter().flatten().copied().collect();
        let turned: Vec<Vec3> = metres.iter().map(|p| vec3(-p.x, p.y, -p.z)).collect();
        // The chin: the point of the midline furthest down and forward.
        let raw = visible(&glb, &skin, &turned, 8);
        let middle: Vec<_> = raw.iter().filter(|s| s.1.x.abs() < 0.0015).cloned().collect();
        let chin = best(&middle, |p| 0.75 * p.z - p.y).ok_or("no chin")?;
        let top = used.iter().map(|&i| turned[i].y).fold(f32::MIN, f32::max);
        let height = top - chin.1.y;
        let frame = Frame { chin_y: chin.1.y, z: chin.1.z - 0.30 * height, height };
        let face: Vec<Vec3> = metres.iter().map(|p| frame.to(*p)).collect();

        let mut spots = BTreeMap::new();
        spots.insert("chin", chin.0);
        let names: [[&'static str; 7]; 2] = [
            ["eye_l_outer", "eye_l_inner", "eye_l_top", "eye_l_bottom", "iris_l", "brow_l_inner", "brow_l_outer"],
            ["eye_r_outer", "eye_r_inner", "eye_r_top", "eye_r_bottom", "iris_r", "brow_r_inner", "brow_r_outer"],
        ];
        let (white, line, brow, iris) = (find("EyeWhite")?, find("FaceEyeline")?, find("FaceBrow")?, find("EyeIris")?);
        let (white, line) = (visible(&glb, white, &face, 6), visible(&glb, line, &face, 6));
        let (brow, iris) = (visible(&glb, brow, &face, 6), visible(&glb, iris, &face, 6));
        let missing = "an eye part is invisible in its texture";
        // `_l` and `_r` are the left and right of the picture: the character's right and left.
        for (slot, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let of = |list: &[(Spot, Vec3, [u8; 3])]| list.iter().filter(|s| s.1.x * side > 0.0).cloned().collect::<Vec<_>>();
            let (white, line, brow, iris) = (of(&white), of(&line), of(&brow), of(&iris));
            let all: Vec<_> = white.iter().chain(&line).cloned().collect();
            let outer = best(&all, |p| p.x * side - 0.25 * p.y).ok_or(missing)?;
            let inner = best(&white, |p| -p.x * side).ok_or(missing)?;
            let centre = (outer.1 + inner.1) / 2.0;
            let top = best(&line, |p| p.y - 0.5 * (p.x - centre.x).abs()).ok_or(missing)?;
            let bottom = best(&white, |p| -p.y - 0.3 * (p.x - centre.x).abs()).ok_or(missing)?;
            let mean = iris.iter().map(|s| s.1).sum::<Vec3>() / iris.len().max(1) as f32;
            let pupil = best(&iris, |p| -p.truncate().distance(mean.truncate())).ok_or(missing)?;
            let brow_in = best(&brow, |p| -p.x * side).ok_or(missing)?;
            let brow_out = best(&brow, |p| p.x * side).ok_or(missing)?;
            for (name, found) in names[slot].into_iter().zip([outer, inner, top, bottom, pupil, brow_in, brow_out]) {
                spots.insert(name, found.0);
            }
        }
        let point = |n: &str| at(&spots[n], &face);
        let eye_y = ["eye_l_top", "eye_l_bottom", "eye_r_top", "eye_r_bottom"].iter().map(|n| point(n).y).sum::<f32>() / 4.0;
        let (outer, inner) = (point("eye_r_outer"), point("eye_r_inner"));
        let b = (point("eye_r_top").y - point("eye_r_bottom").y) / 2.0;
        let eye_z = point("iris_r").z;

        // The mouth is painted: skin that is clearly darker or redder than the skin around it.
        let dense = visible(&glb, &skin, &face, 16);
        let front: Vec<_> = dense
            .iter()
            .filter(|s| s.1.x.abs() < 0.16 && s.1.y > 0.07 && s.1.y < eye_y - 0.17 && s.1.z > eye_z - 0.05)
            .cloned()
            .collect();
        let redness = |c: [u8; 3]| c[0] as i32 - c[1] as i32;
        let middle_of = |mut v: Vec<f32>| {
            v.sort_by(f32::total_cmp);
            v.get(v.len() / 2).copied().unwrap_or(0.0)
        };
        let usual = middle_of(front.iter().map(|s| redness(s.2) as f32).collect()) as i32;
        let red: Vec<_> = front.iter().filter(|s| redness(s.2) > usual + 45).cloned().collect();
        // A mouth painted as a thin grey-brown line is no redder than the skin, only darker.
        let bright = middle_of(front.iter().map(|s| light(&s.2)).collect());
        let dark: Vec<_> = front.iter().filter(|s| s.1.x.abs() < 0.09 && light(&s.2) < bright - 40.0).cloned().collect();
        let central = |list: &[(Spot, Vec3, [u8; 3])]| list.iter().filter(|s| s.1.x.abs() < 0.03).cloned().collect::<Vec<_>>();
        let (red_middle, dark_middle) = (central(&red), central(&dark));
        // The faces of the parts that are no skin: the inside of the mouth.
        let inside: Vec<Vec3> = prims
            .iter()
            .filter(|p| p.name.contains("FaceMouth"))
            .flat_map(|p| {
                let own = if p.position == skin.position { face.clone() } else { triples(&glb.numbers(p.position)).iter().map(|q| frame.to(*q)).collect() };
                indices(&glb, p.indices).into_iter().map(move |i| own[i])
            })
            .collect();
        let mean_y = |list: &[(Spot, Vec3, [u8; 3])]| list.iter().map(|s| s.1.y).sum::<f32>() / list.len() as f32;
        let (mouth_y, lips, mouth_from) = if let Some(y) = files.mouth_y {
            let y = frame.to(vec3(0.0, y, 0.0)).y;
            let near: Vec<_> = red.iter().chain(&dark).filter(|s| (s.1.y - y).abs() < 0.02).cloned().collect();
            (y, near, "mouth_y")
        } else if !red_middle.is_empty() {
            (mean_y(&red_middle), red, "painted")
        } else if !dark_middle.is_empty() {
            // The darkest of the line, and what lies with it.
            let darkest = dark_middle.iter().map(|s| (light(&s.2), s.1.y)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |d| d.1);
            let line: Vec<_> = dark_middle.iter().filter(|s| (s.1.y - darkest).abs() < 0.02).cloned().collect();
            (mean_y(&line), dark, "painted")
        } else if !inside.is_empty() {
            (inside.iter().map(|p| p.y).sum::<f32>() / inside.len() as f32, Vec::new(), "FaceMouth")
        } else {
            return Err("cannot find the painted mouth: nothing on the lower face is redder or darker than the skin, and there \
                is no FaceMouth material. Give its height in metres as the file has it: `[base] mouth_y = 1.38`"
                .into());
        };
        let on_midline: Vec<_> = dense.iter().filter(|s| s.1.x.abs() < 0.006).cloned().collect();
        let nearest = |list: &[(Spot, Vec3, [u8; 3])], y: f32| best(list, |p| p.z - 40.0 * (p.y - y).abs()).ok_or("no midline");
        spots.insert("mouth", nearest(&on_midline, mouth_y)?.0);
        let level: Vec<_> = lips.iter().filter(|s| (s.1.y - mouth_y).abs() < 0.02).cloned().collect();
        if level.len() >= 2 {
            spots.insert("mouth_l", best(&level, |p| -p.x).ok_or("no mouth corner")?.0);
            spots.insert("mouth_r", best(&level, |p| p.x).ok_or("no mouth corner")?.0);
        } else {
            // No painted corners: as wide as the inside of the mouth, or a usual anime mouth.
            let half = inside.iter().map(|p| p.x.abs()).fold(0.0f32, f32::max).max(0.03);
            let close: Vec<_> = dense.iter().filter(|s| (s.1.y - mouth_y).abs() < 0.03 && s.1.z > eye_z - 0.1).cloned().collect();
            for (name, side) in [("mouth_l", -1.0f32), ("mouth_r", 1.0)] {
                let corner = best(&close, |p| -vec2(p.x - side * half, p.y - mouth_y).length()).ok_or("no mouth corner")?;
                spots.insert(name, corner.0);
            }
        }
        let band: Vec<_> =
            on_midline.iter().filter(|s| s.1.y > mouth_y + 0.05 && s.1.y < eye_y - 0.08).cloned().collect();
        // The tip stands furthest out of the line from lip to bridge.
        let tip = best(&band, |p| p.z + 0.15 * p.y).ok_or("no nose")?;
        spots.insert("nose", tip.0);
        spots.insert("nose_root", nearest(&on_midline, eye_y)?.0);

        // Where the face meets the neck: open edges low and behind the chin.
        let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v * 1e4).round() as i64);
        let mut edges: HashMap<([i64; 3], [i64; 3]), (usize, Vec3)> = HashMap::new();
        for t in &skin_triangles {
            for k in 0..3 {
                let (p, q) = (face[t[k]], face[t[(k + 1) % 3]]);
                let (a, b) = (key(p), key(q));
                edges.entry((a.min(b), a.max(b))).or_insert((0, (p + q) / 2.0)).0 += 1;
            }
        }
        let rim: Vec<Vec3> = edges.values().filter(|e| e.0 == 1 && e.1.y < mouth_y + 0.05 && e.1.z < 0.15).map(|e| e.1).collect();
        let seam = face.iter().map(|p| smooth(0.0, 0.12, rim.iter().fold(f32::MAX, |d, q| d.min(p.distance(*q))))).collect();

        let hair = prims
            .iter()
            .filter(|p| p.hair())
            .flat_map(|p| {
                let positions = triples(&glb.numbers(p.position));
                let used: HashSet<usize> = indices(&glb, p.indices).into_iter().collect();
                used.into_iter().map(|i| frame.to(positions[i])).collect::<Vec<_>>()
            })
            .collect();
        let sizes = Sizes {
            eye_x: (outer.x + inner.x) / 2.0,
            eye_y,
            eye_z,
            a: (outer.x - inner.x) / 2.0,
            b,
            mouth_y,
            nose: tip.1,
        };
        Ok(Source { glb, frame, sizes, face, seam, skin_triangles, spots, hair, mouth_from, strand_numbers })
    }

    /// Where a point of the face goes. `seam` is 0 where the face joins the neck.
    /// The slider anchors on this avatar.
    fn warp(&self, c: &Character) -> Warp {
        let z = self.sizes;
        let front = z.eye_z + 0.02;
        let nose = z.nose;
        Warp::with_anchors(c, |name| {
            let one = |p: Vec3| Some((p, false));
            let two = |p: Vec3| Some((p, true));
            match name {
                "neck" => one(vec3(0.0, 0.0, 0.0)),
                "skull" => one(vec3(0.0, 0.5, 0.0)),
                "brow" => two(vec3(z.eye_x, z.eye_y + 2.0 * z.b, front)),
                "nose_root" => one(vec3(0.0, z.eye_y, front)),
                "nose_bridge" => one(vec3(0.0, lerp(nose.y, z.eye_y, 0.45), lerp(nose.z, front, 0.45))),
                "nose_tip" => one(nose),
                "nose_base" => one(nose - vec3(0.0, 0.028, 0.03)),
                "nostril" => two(nose + vec3(0.032, -0.012, -0.03)),
                "mouth" => one(vec3(0.0, z.mouth_y, nose.z - 0.07)),
                "jaw" => two(vec3(0.22, 0.11, nose.z - 0.2)),
                "chin" => one(vec3(0.0, 0.012, nose.z - 0.1)),
                "cheek" => two(vec3(0.19, 0.21, nose.z - 0.12)),
                "forehead" => one(vec3(0.0, 0.64, front)),
                "sinciput" => one(vec3(0.0, 0.88, 0.18)),
                _ => None,
            }
        })
    }

    fn face_point(&self, s: &Shape, p: Vec3, seam: f32) -> Vec3 {
        let z = self.sizes;
        let mut out = p;
        // Only the front of the face; the back of the mesh stays.
        let front = smooth(z.eye_z - 0.22, z.eye_z - 0.08, p.z);
        for side in [-1.0f32, 1.0] {
            let centre = vec2(side * z.eye_x, z.eye_y);
            let d = p.truncate() - centre;
            let r = vec2(d.x / (1.2 * z.a), d.y / (1.5 * z.b)).length();
            let w = (1.0 - smooth(1.0, 1.9, r)) * front;
            out.x += d.x * 0.18 * s.eye_size * w;
            out.y += d.y * (0.18 * s.eye_size + 0.24 * s.eye_open) * w;
        }
        // Eyes and brows together.
        let around = (1.0 - smooth(2.2 * z.b, 5.0 * z.b, (p.y - z.eye_y - 0.5 * z.b).abs()))
            * (1.0 - smooth(z.eye_x + 1.3 * z.a, z.eye_x + 2.8 * z.a, p.x.abs()))
            * front;
        out.x += p.x.signum() * smooth(0.0, 0.7 * z.eye_x, p.x.abs()) * 0.028 * s.eye_spacing * around;
        out.y += 0.032 * s.eye_height * around;
        let jaw = (1.0 - smooth(z.mouth_y, z.eye_y, p.y)) * seam;
        out.x *= 1.0 + 0.17 * s.jaw_width * jaw;
        out.y -= 0.07 * s.chin_length * (1.0 - smooth(0.0, z.mouth_y * 1.15, p.y)) * seam;
        let near = vec2(p.x / 0.055, (p.y - z.nose.y) / 0.07).length_squared();
        if p.z > z.nose.z - 0.12 {
            out.z += 0.045 * s.nose_depth * (-near).exp();
        }
        // Held at the seam, which the avatar's neck does not follow.
        out + (s.warp.get_or_init(|| self.warp(&s.sliders)).point_of("face", p) - p) * seam
    }

    fn hair_point(&self, s: &Shape, p: Vec3) -> Vec3 {
        let centre = vec3(0.0, self.sizes.eye_y + 0.14, 0.0);
        let mut out = centre + (p - centre) * s.hair_volume;
        let pivot = self.sizes.eye_y + 0.10;
        if out.y < pivot {
            out.y = pivot + (out.y - pivot) * s.hair_length;
        }
        out += s.warp.get_or_init(|| self.warp(&s.sliders)).point_of("hair", p) - p;
        // An avatar's hair has no groups here and its skull is taken to be a usual one.
        out + Sections::of(&s.sliders).apply(p, "", 0.34, 0.07) - p
    }

    /// Every face and hair vertex as this character shapes them.
    #[cfg(test)]
    pub(crate) fn shape_points(&self, c: &Character) -> Vec<Vec3> {
        let shape = Shape::new(c);
        let hair = self.hair.iter().map(|p| self.hair_point(&shape, *p));
        self.deformed_face(&shape).into_iter().chain(hair).collect()
    }

    fn deformed_face(&self, s: &Shape) -> Vec<Vec3> {
        self.face.iter().zip(&self.seam).map(|(p, w)| self.face_point(s, *p, *w)).collect()
    }

    /// Where the mouth was taken to be, and from what.
    pub fn mouth(&self) -> Value {
        let y = self.frame.from(vec3(0.0, self.sizes.mouth_y, 0.0)).y;
        json!({ "found_by": self.mouth_from, "y_m": (y as f64 * 10_000.0).round() / 10_000.0 })
    }

    /// Where a found spot of the face (`mouth_l`, `mouth_r`, `nose`, ...) lies in the face skin's
    /// texture, in uv.
    pub(crate) fn skin_uv(&self, name: &str) -> Option<Vec2> {
        let spot = self.spots.get(name)?;
        let skin = primitives(&self.glb).into_iter().find(|p| p.name.contains("_Face_00_SKIN"))?;
        let uvs: Vec<Vec2> = self.glb.numbers(skin.uv).chunks(2).map(|c| vec2(c[0], c[1])).collect();
        Some((0..3).map(|k| uvs[spot.vertices[k]] * spot.weights[k]).sum())
    }

    /// Eye centre to chin, in head heights.
    pub fn span(&self, c: &Character) -> (f32, f32) {
        let face = self.deformed_face(&Shape::new(c));
        let eye = ["eye_l_top", "eye_l_bottom", "eye_r_top", "eye_r_bottom"].iter().map(|n| at(&self.spots[n], &face).y).sum::<f32>() / 4.0;
        (at(&self.spots["chin"], &face).y, eye)
    }
}

/// Sliders that move nothing on a finished avatar: painted features, ears and the body are
/// the avatar's own.
pub fn ignored_sliders(c: &Character) -> Vec<Value> {
    let expressions = (!c.expressions.is_empty()).then(|| {
        let message = "[expressions] changes nothing here: a [base] avatar keeps the expressions of its own file";
        json!({ "level": "warning", "code": "expressions_ignored", "message": message })
    });
    c.sliders
        .iter()
        .filter_map(|&(index, value)| {
            let slider = &crate::sliders::catalogue()[index];
            let why = match &slider.todo {
                Some(why) => why.as_str(),
                None if !slider.works_on_base() => "it changes drawn features or parts that are the avatar's own",
                None => return None,
            };
            (value != 0.0).then(|| {
                let message = format!("slider `{}` = {value} changes nothing here: {why}", slider.id);
                json!({ "level": "warning", "code": "slider_ignored", "message": message })
            })
        })
        .chain(expressions)
        .collect()
}

struct Shape {
    eye_size: f32,
    eye_open: f32,
    eye_spacing: f32,
    eye_height: f32,
    chin_length: f32,
    jaw_width: f32,
    nose_depth: f32,
    hair_length: f32,
    hair_volume: f32,
    /// For the slider deformations, which need the avatar's anchors.
    sliders: Character,
    warp: OnceCell<Warp>,
}

impl Shape {
    fn new(c: &Character) -> Shape {
        Shape {
            eye_size: c.num("base.eye_size"),
            eye_open: c.num("base.eye_open"),
            eye_spacing: c.num("base.eye_spacing"),
            eye_height: c.num("base.eye_height"),
            chin_length: c.num("base.chin_length"),
            jaw_width: c.num("base.jaw_width"),
            nose_depth: c.num("base.nose_depth"),
            sliders: c.clone(),
            warp: OnceCell::new(),
            hair_length: c.num("base.hair_length"),
            hair_volume: c.num("base.hair_volume"),
        }
    }
}

/// The opened and grafted files of a character, read once per set of files.
pub fn source(c: &Character) -> Result<Arc<Source>, String> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Source>>>> = OnceLock::new();
    let files = c.base.as_ref().ok_or("this character has no `[base] model`")?;
    let stamp = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().ok()));
    let key = format!("{files:?} {:?} {:?}", stamp(&files.model), files.hair.as_deref().and_then(stamp));
    let mut cache = CACHE.get_or_init(Default::default).lock().map_err(|e| e.to_string())?;
    if let Some(found) = cache.get(&key) {
        return Ok(found.clone());
    }
    let opened = Arc::new(Source::open(files)?);
    cache.insert(key, opened.clone());
    Ok(opened)
}

fn loaded(c: &Character) -> Arc<Source> {
    source(c).expect("the base files were read when the character was loaded")
}

/// The landmarks and outlines of a base character, for `match`.
pub fn anchors(c: &Character, view: Kindview, facing: f32) -> Anchors {
    let s = loaded(c);
    let shape = Shape::new(c);
    let face = s.deformed_face(&shape);
    let mut points: Vec<(&'static str, Vec3)> = Vec::new();
    for (name, spot) in &s.spots {
        let p = at(spot, &face);
        if view == Kindview::Side {
            // One eye shows, under names without `_l` or `_r`.
            let own = if facing > 0.0 { "_r" } else { "_l" };
            let other = if facing > 0.0 { "_l" } else { "_r" };
            let two_sided = (name.starts_with("eye") || name.starts_with("iris") || name.starts_with("brow")) && name.contains(other);
            if two_sided {
                continue;
            }
            let plain = ["eye_outer", "eye_inner", "eye_top", "eye_bottom", "iris", "brow_inner", "brow_outer"]
                .into_iter()
                .find(|plain| {
                    let (head, tail) = plain.split_once('_').map_or((*plain, String::new()), |(h, t)| (h, format!("_{t}")));
                    *name == format!("{head}{own}{tail}")
                });
            points.push((plain.unwrap_or(name), p));
        } else {
            points.push((name, p));
        }
    }
    let eye_y = ["eye_l_top", "eye_l_bottom", "eye_r_top", "eye_r_bottom"].iter().map(|n| at(&s.spots[n], &face).y).sum::<f32>() / 4.0;
    let mouth_y = at(&s.spots["mouth"], &face).y;
    let chin_y = at(&s.spots["chin"], &face).y;

    // Cross-sections of the face from the chin to the forehead.
    let ring_h: Vec<f32> = (0..44).map(|i| 0.004 + 0.74 * (i as f32 / 43.0).powf(1.4)).collect();
    let mut rings: Vec<Vec<Vec3>> = Vec::new();
    for h in &ring_h {
        let y = chin_y + h;
        let mut ring = Vec::new();
        for t in &s.skin_triangles {
            for k in 0..3 {
                let (a, b) = (face[t[k]], face[t[(k + 1) % 3]]);
                if (a.y - y) * (b.y - y) <= 0.0 && (b.y - a.y).abs() > 1e-6 {
                    let p = a.lerp(b, (y - a.y) / (b.y - a.y));
                    ring.push(vec3(p.x, y, p.z));
                }
            }
        }
        if ring.is_empty() {
            ring.push(rings.last().map_or(vec3(0.0, y, 0.3), |r| vec3(r[0].x, y, r[0].z)));
        }
        rings.push(ring);
    }
    let hair = s.hair.iter().map(|p| s.hair_point(&shape, *p)).collect();
    Anchors { points, rings, ring_h, eye_y, mouth_y, hair }
}

// ---- Colour ----------------------------------------------------------------------------------

pub(crate) fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

pub(crate) fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

pub(crate) fn light(p: &[u8]) -> f32 {
    0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
}

pub(crate) fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(128.0).max(1.0)
}

/// Repaint to `target`, keeping the painted light and dark (softened) and the alpha.
pub(crate) fn tinted(image: &Image, target: [u8; 3]) -> Image {
    let typical = median(image.pixels.chunks(4).step_by(7).filter(|p| p[3] > 128).map(light).collect());
    let mut out = image.clone();
    for p in out.pixels.chunks_mut(4) {
        let k = (light(p) / typical).powf(0.45).clamp(0.55, 1.35);
        for i in 0..3 {
            p[i] = (target[i] as f32 * k).min(255.0) as u8;
        }
    }
    out
}

/// Shift the whole picture so that its usual colour becomes `target`.
pub(crate) fn shifted(image: &Image, target: [u8; 3]) -> Image {
    let usual: [f32; 3] =
        std::array::from_fn(|i| linear(median(image.pixels.chunks(4).step_by(7).filter(|p| p[3] > 128).map(|p| p[i] as f32).collect()) / 255.0));
    let gain: [f32; 3] = std::array::from_fn(|i| linear(target[i] as f32 / 255.0) / usual[i].max(0.003));
    let mut out = image.clone();
    for p in out.pixels.chunks_mut(4) {
        for i in 0..3 {
            p[i] = (srgb(linear(p[i] as f32 / 255.0) * gain[i]) * 255.0 + 0.5) as u8;
        }
    }
    out
}

/// A new iris colour, from `top` to `bottom`, with the dark pupil and rim kept.
pub(crate) fn iris_painted(image: &Image, top: [u8; 3], bottom: [u8; 3]) -> Image {
    let rows: Vec<usize> = (0..image.height).filter(|&y| (0..image.width).any(|x| image.pixels[(y * image.width + x) * 4 + 3] > 128)).collect();
    let (Some(&first), Some(&last)) = (rows.first(), rows.last()) else { return image.clone() };
    let mut lights: Vec<f32> = image.pixels.chunks(4).filter(|p| p[3] > 128).map(light).collect();
    lights.sort_by(f32::total_cmp);
    let typical = lights.get(lights.len() * 6 / 10).copied().unwrap_or(128.0).max(1.0);
    let mut out = image.clone();
    for y in 0..image.height {
        let v = smooth(0.15, 0.95, (y.saturating_sub(first)) as f32 / (last - first).max(1) as f32);
        for x in 0..image.width {
            let p = &mut out.pixels[(y * image.width + x) * 4..(y * image.width + x) * 4 + 4];
            let k = (light(p) / typical).clamp(0.25, 1.15);
            for i in 0..3 {
                p[i] = ((top[i] as f32 * (1.0 - v) + bottom[i] as f32 * v) * k).min(255.0) as u8;
            }
        }
    }
    out
}

pub(crate) fn image_of(glb: &Glb, texture: usize) -> usize {
    int(&glb.json["textures"][texture]["source"])
}

pub(crate) fn main_texture(glb: &Glb, material: usize) -> Option<usize> {
    glb.json["materials"][material]["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().map(|i| i as usize)
}

// ---- Assembling ------------------------------------------------------------------------------

/// The corrected VRM, ready to write.
pub fn assemble(c: &Character) -> Result<Glb, String> {
    Ok(assemble_painted(c)?.0)
}

/// The corrected VRM, with what its colours came to.
pub fn assemble_painted(c: &Character) -> Result<(Glb, crate::basepaint::Painted), String> {
    let s = source(c)?;
    let shape = Shape::new(c);
    let mut glb = s.glb.clone();
    let frame = s.frame;
    let prims = primitives(&glb);
    let face_position = prims.iter().find(|p| p.face_skin()).map(|p| p.position).ok_or("no face")?;

    // Face vertices and, in the same way, every expression.
    let face = s.deformed_face(&shape);
    let values: Vec<f32> = face.iter().flat_map(|p| frame.from(*p).to_array()).collect();
    let targets: HashSet<usize> = prims.iter().filter(|p| p.position == face_position).flat_map(|p| p.targets.clone()).collect();
    for target in targets {
        let deltas = triples(&glb.numbers(target));
        let moved: Vec<f32> = deltas
            .iter()
            .enumerate()
            .flat_map(|(i, d)| {
                if d.length_squared() == 0.0 {
                    return [0.0; 3];
                }
                let open = frame.to(frame.from(s.face[i]) + *d);
                let to = frame.from(s.face_point(&shape, open, s.seam[i]));
                (to - frame.from(face[i])).to_array()
            })
            .collect();
        glb.set_floats(target, &moved);
    }
    glb.set_floats(face_position, &values);

    // Hair, and its bones with it.
    let hair: HashSet<usize> = prims.iter().filter(|p| p.hair()).map(|p| p.position).collect();
    for accessor in hair {
        // The base's own back hair shares its buffer with the body: move only what is hair.
        let mine: HashSet<usize> =
            prims.iter().filter(|p| p.hair() && p.position == accessor).flat_map(|p| indices(&glb, p.indices)).collect();
        let mut points = triples(&glb.numbers(accessor));
        for i in mine {
            points[i] = frame.from(s.hair_point(&shape, frame.to(points[i])));
        }
        let values: Vec<f32> = points.iter().flat_map(|p| p.to_array()).collect();
        glb.set_floats(accessor, &values);
    }
    let world = worlds(&glb);
    let mut moved = BTreeMap::new();
    for (i, node) in glb.list("nodes").iter().enumerate() {
        let name = node["name"].as_str().unwrap_or("");
        if name.starts_with("HairJoint") {
            moved.insert(i, frame.from(s.hair_point(&shape, frame.to(world[i]))));
        } else if name.ends_with("FaceEye") && name.starts_with("J_Adj") {
            moved.insert(i, frame.from(s.face_point(&shape, frame.to(world[i]), 1.0)));
        }
    }
    move_bones(&mut glb, &moved);
    let mut painted = crate::basepaint::recolour(&mut glb, c)?;
    painted.face = crate::basepaint::face_ink(&mut glb, c, &s, &mut painted.issues)?;
    Ok((glb, painted))
}

/// The assembled VRM as something the toon renderer draws.
pub fn model(c: &Character, glb: &Glb) -> Result<Model, String> {
    let s = source(c)?;
    let frame = s.frame;
    let given = |key: &str| c.given.contains(&key);
    let mut textures: Vec<(&'static str, Image)> = Vec::new();
    let mut texture_slot: HashMap<usize, usize> = HashMap::new();
    let mut load = |textures: &mut Vec<(&'static str, Image)>, texture: Option<usize>| -> Result<usize, String> {
        let source = texture.map_or(usize::MAX, |t| image_of(glb, t));
        if let Some(i) = texture_slot.get(&source) {
            return Ok(*i);
        }
        let image = if source == usize::MAX { Image::new(4, 4, [255; 3]) } else { decode_png(glb.image(source))? };
        textures.push(("base", image));
        texture_slot.insert(source, textures.len() - 1);
        Ok(textures.len() - 1)
    };
    let mut materials = Vec::new();
    let mut material_slot: HashMap<usize, usize> = HashMap::new();
    let mut primitives_out = Vec::new();
    for prim in primitives(glb) {
        let props = &glb.json["extensions"]["VRM"]["materialProperties"][prim.material];
        let float = |key: &str, other: f32| props["floatProperties"][key].as_f64().map_or(other, |v| v as f32);
        let vector = |key: &str| -> Option<Vec4> {
            let v = props["vectorProperties"][key].as_array()?;
            let n = |i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32;
            Some(Vec4::new(n(0), n(1), n(2), n(3)))
        };
        let texture = |key: &str| props["textureProperties"][key].as_u64().map(|i| i as usize);
        let slot = match material_slot.get(&prim.material) {
            Some(i) => *i,
            None => {
                let lit = load(&mut textures, texture("_MainTex").or_else(|| main_texture(glb, prim.material)))?;
                let shade = load(&mut textures, texture("_ShadeTexture").or_else(|| main_texture(glb, prim.material)))?;
                // Eyes and brows drawn over a fringe: the material's `extras.over_hair`, metres.
                let mat_extras_over_hair = glb.json["materials"][prim.material]["extras"]["over_hair"].as_f64().unwrap_or(0.0) as f32;
                let color = |key: &str, other: Vec4| {
                    let v = vector(key).unwrap_or(other);
                    vec3(linear(v.x), linear(v.y), linear(v.z))
                };
                let alpha = match float("_BlendMode", 0.0) as i32 {
                    1 => Alpha::Mask(float("_Cutoff", 0.5)),
                    2 | 3 => Alpha::Blend,
                    _ => Alpha::Opaque,
                };
                // VRM 0 shading values in the terms of VRM 1, which the renderer speaks.
                let (toony0, shift0) = (float("_ShadeToony", 0.9), float("_ShadeShift", 0.0));
                let toony = toony0 + (1.0 - toony0) * (0.5 + 0.5 * shift0);
                let own = (toony, -shift0 - (1.0 - toony));
                // The file's own shading unless the character asks for another.
                let toon = if given("shading.toony") || given("shading.shift") {
                    (c.num("shading.toony"), c.num("shading.shift") + own.1.min(0.0) * 0.5)
                } else {
                    own
                };
                let eye_part = prim.name.contains("_EYE") || prim.name.contains("Face") && !prim.face_skin();
                let width_mode = float("_OutlineWidthMode", 0.0) as i32;
                let mut width = if width_mode == 1 { float("_OutlineWidth", 0.0) * 0.01 / frame.height } else { 0.0 };
                if given("shading.outline_mm") && !eye_part {
                    width = c.num("shading.outline_mm") / 1000.0 / frame.height;
                }
                let mut outline = vector("_OutlineColor").map_or([70, 25, 35], |v| [v.x, v.y, v.z].map(|x| (x * 255.0) as u8));
                if prim.hair() && given("hair.shade_color") {
                    outline = c.color("hair.shade_color").map(|v| (v as f32 * 0.45) as u8);
                }
                let emission = vector("_EmissionColor").filter(|v| v.x + v.y + v.z > 0.01);
                let glow = match (texture("_EmissionMap"), emission) {
                    (Some(map), Some(v)) => Some((load(&mut textures, Some(map))?, vec3(linear(v.x), linear(v.y), linear(v.z)))),
                    _ => None,
                };
                materials.push(Material {
                    name: "base",
                    lit,
                    shade,
                    outline_color: outline,
                    outline_width: width,
                    double_sided: float("_CullMode", 2.0) as i32 == 0 || prim.hair(),
                    outline_mask: None,
                    surface: Surface {
                        tint: color("_Color", Vec4::ONE),
                        shade_tint: color("_ShadeColor", Vec4::ONE) * color("_Color", Vec4::ONE),
                        alpha,
                        queue: props["renderQueue"].as_i64().unwrap_or(2000) as i32,
                        toon: Some(toon),
                        glow,
                        over_hair: mat_extras_over_hair,
                    },
                });
                material_slot.insert(prim.material, materials.len() - 1);
                materials.len() - 1
            }
        };
        let positions = triples(&glb.numbers(prim.position));
        let normals = triples(&glb.numbers(prim.normal));
        let uvs: Vec<Vec2> = glb.numbers(prim.uv).chunks(2).map(|c| vec2(c[0], c[1])).collect();
        let mask = texture("_OutlineWidthTexture").map(|t| decode_png(glb.image(image_of(glb, t)))).transpose()?;
        let mut mesh = Mesh::default();
        let mut remap: HashMap<usize, u32> = HashMap::new();
        for t in indices(glb, prim.indices).chunks(3) {
            for &i in t {
                let v = *remap.entry(i).or_insert_with(|| {
                    let width = mask.as_ref().map_or(1.0, |m| {
                        let x = ((uvs[i].x.rem_euclid(1.0) * m.width as f32) as usize).min(m.width - 1);
                        let y = ((uvs[i].y.clamp(0.0, 1.0) * m.height as f32) as usize).min(m.height - 1);
                        m.get(x, y)[1] as f32 / 255.0
                    });
                    let v = mesh.push(frame.to(positions[i]), uvs[i], width);
                    mesh.normals[v as usize] = frame.direction(normals[i]).normalize_or(Vec3::Z);
                    v
                });
                mesh.indices.push(v);
            }
        }
        let part = if prim.hair() {
            Part::Hair
        } else if prim.name.contains("CLOTH") {
            Part::Outfit
        } else if prim.name.contains("Body") {
            Part::Neck
        } else {
            Part::Face
        };
        primitives_out.push(Primitive { part, group: "base", mesh, material: slot });
    }
    Ok(Model { primitives: primitives_out, expressions: Vec::new(), materials, textures, toony: 0.9, shift: 0.0, scale: frame.height })
}

pub fn build(c: &Character) -> Result<Model, String> {
    model(c, &assemble(c)?)
}

/// What the written file still carries.
pub fn inventory(bytes: &Path) -> Result<Value, String> {
    let glb = Glb::read(bytes)?;
    let vrm = &glb.json["extensions"]["VRM"];
    let meta = &vrm["meta"];
    Ok(json!({
        "licence": { "licenseName": meta["licenseName"], "author": meta["author"], "title": meta["title"],
            "allowedUserName": meta["allowedUserName"], "commercialUssageName": meta["commercialUssageName"] },
        "humanoid_bones": vrm["humanoid"]["humanBones"].as_array().map_or(0, Vec::len),
        "expressions": vrm["blendShapeMaster"]["blendShapeGroups"].as_array().into_iter().flatten().map(|g| g["name"].clone()).collect::<Vec<_>>(),
        "morph_targets": primitives(&glb).iter().map(|p| p.targets.len()).max(),
        "spring_groups": vrm["secondaryAnimation"]["boneGroups"].as_array().map_or(0, Vec::len),
        "skins": glb.list("skins").len(),
        "triangles": primitives(&glb).iter().map(|p| glb.count(p.indices) / 3).sum::<usize>(),
    }))
}
