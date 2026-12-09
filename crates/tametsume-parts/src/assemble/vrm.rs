//! The model as a VRM 0.x file (binary glTF with the `VRM` extension and MToon materials),
//! and the same file read back, so every check looks at what was written and not at what the
//! program meant to write.

use super::body::{COUNT, NAMES, PARENTS};
use super::Rig;
use glam::{Vec2, Vec3};
use serde_json::{Value, json};
use std::path::Path;
use tametsume_character::glb::Glb;
use tametsume_character::mesh::Image;

const FLOAT: u32 = 5126;
const UNSIGNED_BYTE: u32 = 5121;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// The VRM 0 humanoid name of a `J_Bip_*` bone.
pub fn humanoid_name(joint: &str) -> String {
    let rest = &joint["J_Bip_".len()..];
    let (side, part) = rest.split_once('_').unwrap_or(("C", rest));
    let side = match side {
        "L" => "left",
        "R" => "right",
        _ => "",
    };
    let (part, number) = match part.chars().last() {
        Some(c @ '1'..='3') => (&part[..part.len() - 1], Some(c)),
        _ => (part, None),
    };
    let part = if part == "ToeBase" { "Toes" } else { part };
    let segment = number.map_or("", |n| match n {
        '1' => "Proximal",
        '2' => "Intermediate",
        _ => "Distal",
    });
    let name = format!("{side}{part}{segment}");
    let mut chars = name.chars();
    chars.next().map_or(String::new(), |c| c.to_ascii_lowercase().to_string() + chars.as_str())
}

#[derive(Default)]
struct Binary {
    bytes: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}

impl Binary {
    fn view(&mut self, data: &[u8], target: Option<u32>) -> usize {
        while !self.bytes.len().is_multiple_of(4) {
            self.bytes.push(0);
        }
        let mut view = json!({ "buffer": 0, "byteOffset": self.bytes.len(), "byteLength": data.len() });
        if let Some(target) = target {
            view["target"] = target.into();
        }
        self.bytes.extend_from_slice(data);
        self.views.push(view);
        self.views.len() - 1
    }

    fn accessor(&mut self, data: &[u8], target: u32, kind: u32, shape: &str, count: usize, range: Option<(Vec<f32>, Vec<f32>)>) -> usize {
        let view = self.view(data, Some(target));
        let mut a = json!({ "bufferView": view, "componentType": kind, "count": count, "type": shape });
        if let Some((low, high)) = range {
            a["min"] = json!(low);
            a["max"] = json!(high);
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }

    fn vec3(&mut self, data: &[Vec3]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_array()).flat_map(|f| f.to_le_bytes()).collect();
        let (low, high) = data.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        let range = (!data.is_empty()).then(|| (low.to_array().to_vec(), high.to_array().to_vec()));
        self.accessor(&bytes, ARRAY_BUFFER, FLOAT, "VEC3", data.len(), range)
    }
}

fn linear(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

fn srgb_byte(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// The median of each channel over the opaque texels.
fn median(image: &Image) -> [u8; 3] {
    std::array::from_fn(|c| {
        let mut list: Vec<u8> = image.pixels.chunks(4).filter(|p| p[3] > 128).map(|p| p[c]).collect();
        if list.is_empty() {
            return 255;
        }
        list.sort_unstable();
        list[list.len() / 2]
    })
}

/// A material's name as VRoid writes it, `<Part>_<nn>_<ROLE>`, so that a consumer that dresses
/// VRoid models by name (`_SKIN`, `Face_`, `HAIR`, `_CLOTH`) lights each the way it is meant;
/// and its role in one word.
fn vroid_name(material: &str, index: usize, surface: Option<&str>) -> (String, &'static str) {
    let (stem, role) = match material {
        "face" => ("Face".to_string(), "SKIN"),
        "skin" => ("Body".to_string(), "SKIN"),
        "hair" => ("Hair".to_string(), "HAIR"),
        "outfit" => ("Tops".to_string(), "CLOTH"),
        "mouth" => ("FaceMouth".to_string(), "FACE"),
        _ => {
            // A part's surface is `<kind>_<name>_<piece>`.
            let surface = surface.unwrap_or(material);
            let role = if surface.starts_with("hair_") { "HAIR" } else { "CLOTH" };
            let mut stem: String = surface.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            if let Some(first) = stem.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            (stem, role)
        }
    };
    (format!("{stem}_{index:02}_{role}"), role)
}

/// The VRM preset an expression name maps to; custom ones keep their own name.
fn preset_of(name: &str) -> &'static str {
    match name {
        "happy" => "joy",
        "angry" => "angry",
        "sad" => "sorrow",
        "relaxed" => "fun",
        "aa" => "a",
        "ih" => "i",
        "ou" => "u",
        "ee" => "e",
        "oh" => "o",
        "blink" => "blink",
        "blinkLeft" => "blink_l",
        "blinkRight" => "blink_r",
        _ => "unknown",
    }
}

pub fn write(rig: &Rig) -> Result<Vec<u8>, String> {
    let mut bin = Binary::default();
    // Nodes: the root, the bones (the 52, then the hip helpers), then one node per mesh.
    let mut nodes: Vec<Value> = vec![json!({ "name": rig.name, "children": [] })];
    let mut children: Vec<Vec<usize>> = vec![Vec::new()];
    for (i, name) in NAMES.iter().enumerate() {
        let parent = PARENTS[i];
        let from = if parent < 0 { Vec3::ZERO } else { rig.joints[parent as usize] };
        let mut node = json!({ "name": name, "translation": (rig.joints[i] - from).to_array() });
        // A hip helper turns half as far as its thigh: a VRM 1.0 rotation constraint says so to
        // a runtime that reads it. Clips carry the same turn as a track.
        if let Some(&(_, thigh)) = super::body::HELPERS.iter().find(|h| h.0 == i) {
            node["extensions"] = json!({ "VRMC_node_constraint": { "specVersion": "1.0", "constraint": { "rotation": { "source": 1 + thigh, "weight": 0.5 } } } });
        }
        nodes.push(node);
        children.push(Vec::new());
        children[if parent < 0 { 0 } else { 1 + parent as usize }].push(1 + i);
    }
    let inverse: Vec<u8> = rig
        .joints
        .iter()
        .flat_map(|p| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -p.x, -p.y, -p.z, 1.0f32])
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let bind = bin.accessor(&inverse, ARRAY_BUFFER, FLOAT, "MAT4", COUNT, None);
    // The skin's joint bytes are not vertex data.
    let bind_view = bin.accessors[bind]["bufferView"].as_u64().unwrap() as usize;
    bin.views[bind_view].as_object_mut().unwrap().remove("target");

    let mut meshes = Vec::new();
    let mut groups: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
    for surface in rig.surfaces.iter().filter(|s| !s.indices.is_empty()) {
        let n = surface.positions.len();
        let uv: Vec<u8> = surface.uvs.iter().flat_map(|v: &Vec2| v.to_array()).flat_map(|f| f.to_le_bytes()).collect();
        let joints: Vec<u8> = surface
            .joints
            .iter()
            .zip(&surface.weights)
            .flat_map(|(j, w)| (0..4).map(|k| if w[k] > 0.0 { j[k] } else { 0 }))
            .collect();
        let weights: Vec<u8> = surface.weights.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let indices: Vec<u8> = surface.indices.iter().flat_map(|i| i.to_le_bytes()).collect();
        let attributes = json!({
            "POSITION": bin.vec3(&surface.positions),
            "NORMAL": bin.vec3(&surface.normals),
            "TEXCOORD_0": bin.accessor(&uv, ARRAY_BUFFER, FLOAT, "VEC2", n, None),
            "JOINTS_0": bin.accessor(&joints, ARRAY_BUFFER, UNSIGNED_BYTE, "VEC4", n, None),
            "WEIGHTS_0": bin.accessor(&weights, ARRAY_BUFFER, FLOAT, "VEC4", n, None),
        });
        let mut primitive = json!({
            "attributes": attributes,
            "indices": bin.accessor(&indices, ELEMENT_ARRAY_BUFFER, UNSIGNED_INT, "SCALAR", surface.indices.len(), None),
            "material": surface.material,
        });
        let mut mesh = json!({ "name": surface.name });
        if !surface.morphs.is_empty() {
            let targets: Vec<Value> = surface.morphs.iter().map(|(_, d)| json!({ "POSITION": bin.vec3(d) })).collect();
            primitive["targets"] = targets.into();
            mesh["weights"] = json!(vec![0.0; surface.morphs.len()]);
            mesh["extras"] = json!({ "targetNames": surface.morphs.iter().map(|m| m.0.clone()).collect::<Vec<_>>() });
        }
        mesh["primitives"] = json!([primitive]);
        for (k, (name, _)) in surface.morphs.iter().enumerate() {
            groups.entry(name.clone()).or_default().push(json!({ "mesh": meshes.len(), "index": k, "weight": 100 }));
        }
        let node = nodes.len();
        nodes.push(json!({ "name": surface.name, "mesh": meshes.len(), "skin": 0 }));
        children.push(Vec::new());
        children[0].push(node);
        meshes.push(mesh);
    }
    for (node, below) in nodes.iter_mut().zip(children) {
        if !below.is_empty() {
            node["children"] = json!(below);
        }
    }

    // Each material's designed shade as a `_ShadeColor`, for a toon shader that reads only the
    // main texture: the shade texture's median over the lit one's. The shade texture is divided
    // by it, so that MToon (shade texture times `_ShadeColor`) still draws the painted shade.
    let mut images_out: Vec<Image> = rig.textures.iter().map(|t| t.1.clone()).collect();
    let mut multipliers = vec![[1.0f32; 3]; rig.materials.len()];
    // A shade texture two materials share is divided once, by the first one's.
    let mut divided: std::collections::HashMap<usize, [f32; 3]> = Default::default();
    for (i, m) in rig.materials.iter().enumerate() {
        let (Some(lit), Some(shade)) = (rig.textures.get(m.lit), rig.textures.get(m.shade)) else { continue };
        if m.shade == m.lit {
            continue;
        }
        if let Some(k) = divided.get(&m.shade) {
            multipliers[i] = *k;
            continue;
        }
        let (l, s) = (linear(median(&lit.1)), linear(median(&shade.1)));
        let k: [f32; 3] = std::array::from_fn(|c| (s[c] / l[c].max(0.002)).clamp(0.05, 1.0));
        multipliers[i] = k;
        divided.insert(m.shade, k);
        {
            let out = &mut images_out[m.shade];
            for p in out.pixels.chunks_mut(4) {
                for c in 0..3 {
                    p[c] = srgb_byte(linear([p[c]; 3])[0] / k[c]);
                }
            }
        }
    }
    let mut images = Vec::new();
    let mut textures = Vec::new();
    for ((label, _), image) in rig.textures.iter().zip(&images_out) {
        let view = bin.view(&image.png()?, None);
        images.push(json!({ "name": label, "bufferView": view, "mimeType": "image/png" }));
        textures.push(json!({ "source": images.len() - 1, "sampler": usize::from(!label.starts_with("hair")) }));
    }
    let mut materials = Vec::new();
    let mut properties = Vec::new();
    for (i, m) in rig.materials.iter().enumerate() {
        let surface = rig.surfaces.iter().find(|s| s.material == i).map(|s| s.name.as_str());
        let (name, role) = vroid_name(m.name, i, surface);
        let k = multipliers[i];
        // Written as the `[base]` route writes it (the multiplier's sRGB value), as VRoid does.
        let shade = |c: usize| srgb_byte(k[c]) as f32 / 255.0;
        materials.push(json!({
            "name": name,
            "extras": { "role": role },
            "pbrMetallicRoughness": { "baseColorTexture": { "index": m.lit }, "metallicFactor": 0.0, "roughnessFactor": 1.0 },
            "doubleSided": m.double_sided,
            "extensions": { "KHR_materials_unlit": {} },
        }));
        let outline = m.outline_width > 0.0;
        let colour = linear(m.outline_color);
        properties.push(json!({
            "name": name,
            "renderQueue": 2000,
            "shader": "VRM/MToon",
            "floatProperties": {
                "_Cutoff": 0.5, "_BumpScale": 1.0, "_ReceiveShadowRate": 1.0, "_ShadeShift": rig.shift,
                "_ShadeToony": rig.toony, "_LightColorAttenuation": 0.0, "_IndirectLightIntensity": 0.1,
                // MToon 0 measures world-space outlines in centimetres.
                "_OutlineWidth": m.outline_width * 100.0, "_OutlineScaledMaxDistance": 1.0,
                "_OutlineLightingMix": 0.0, "_OutlineWidthMode": if outline { 1 } else { 0 }, "_OutlineColorMode": 0,
                "_CullMode": if m.double_sided { 0 } else { 2 }, "_OutlineCullMode": 1, "_BlendMode": 0,
                "_DebugMode": 0, "_SrcBlend": 1, "_DstBlend": 0, "_ZWrite": 1,
            },
            "vectorProperties": {
                "_Color": [1.0, 1.0, 1.0, 1.0], "_ShadeColor": [shade(0), shade(1), shade(2), 1.0],
                "_OutlineColor": [colour[0], colour[1], colour[2], 1.0],
                "_MainTex": [0.0, 0.0, 1.0, 1.0], "_ShadeTexture": [0.0, 0.0, 1.0, 1.0],
            },
            "textureProperties": { "_MainTex": m.lit, "_ShadeTexture": m.shade },
            "keywordMap": { "_ALPHATEST_ON": false, "_ALPHABLEND_ON": false, "MTOON_OUTLINE_WIDTH_WORLD": outline, "MTOON_OUTLINE_COLOR_FIXED": outline },
            "tagMap": { "RenderType": "Opaque" },
        }));
    }

    let human_bones: Vec<Value> = NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| !super::body::is_helper(*i))
        .map(|(i, name)| json!({ "bone": humanoid_name(name), "node": 1 + i, "useDefaultValues": true }))
        .collect();
    let mut shapes = vec![json!({ "name": "Neutral", "presetName": "neutral", "binds": [], "materialValues": [] })];
    for (name, binds) in &groups {
        let preset = preset_of(name);
        let mut title = name.clone();
        if let Some(first) = title.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        shapes.push(json!({ "name": title, "presetName": preset, "binds": binds, "isBinary": false, "materialValues": [] }));
    }
    let head_node = 1 + super::body::HEAD;
    let document = json!({
        "asset": { "version": "2.0", "generator": "tametsume-parts assemble" },
        "extensionsUsed": ["KHR_materials_unlit", "VRM", "VRMC_node_constraint"],
        "extensions": { "VRM": {
            "exporterVersion": "tametsume-parts",
            "specVersion": "0.0",
            "meta": {
                "title": rig.name, "version": "1", "author": "unspecified", "contactInformation": "", "reference": "",
                "allowedUserName": "OnlyAuthor", "violentUssageName": "Disallow", "sexualUssageName": "Disallow",
                "commercialUssageName": "Disallow", "otherPermissionUrl": "", "licenseName": "Redistribution_Prohibited",
                "otherLicenseUrl": "",
            },
            "humanoid": {
                "humanBones": human_bones, "armStretch": 0.05, "legStretch": 0.05, "upperArmTwist": 0.5,
                "lowerArmTwist": 0.5, "upperLegTwist": 0.5, "lowerLegTwist": 0.5, "feetSpacing": 0.0, "hasTranslationDoF": false,
            },
            "firstPerson": { "firstPersonBone": head_node, "firstPersonBoneOffset": { "x": 0.0, "y": 0.06, "z": 0.0 }, "meshAnnotations": [], "lookAtTypeName": "Bone" },
            "blendShapeMaster": { "blendShapeGroups": shapes },
            "secondaryAnimation": { "boneGroups": [], "colliderGroups": [] },
            "materialProperties": properties,
        } },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": nodes,
        "skins": [{ "joints": (1..=COUNT).collect::<Vec<_>>(), "inverseBindMatrices": bind, "skeleton": 1 }],
        "meshes": meshes,
        "materials": materials,
        "textures": textures,
        "images": images,
        "samplers": [
            { "magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 33071 },
            { "magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071 },
        ],
        "accessors": bin.accessors,
        "bufferViews": bin.views,
        "buffers": [{ "byteLength": bin.bytes.len().next_multiple_of(4) }],
    });
    while !bin.bytes.len().is_multiple_of(4) {
        bin.bytes.push(0);
    }
    let mut text = serde_json::to_vec(&document).map_err(|e| e.to_string())?;
    while !text.len().is_multiple_of(4) {
        text.push(b' ');
    }
    let total = 12 + 8 + text.len() + 8 + bin.bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&text);
    out.extend((bin.bytes.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin.bytes);
    Ok(out)
}

// ---- Reading it back ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    /// Position at rest, from the translations down the tree.
    pub world: Vec3,
}

#[derive(Clone, Default)]
pub struct LoadedMesh {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub indices: Vec<u32>,
    /// Bones as indices of `NAMES` (`usize::MAX` for a joint that is not one of them).
    pub joints: Vec<[usize; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub material: usize,
    pub skinned: bool,
}

#[derive(Clone)]
pub struct Loaded {
    pub nodes: Vec<Node>,
    /// `(VRM bone name, node)`.
    pub humanoid: Vec<(String, usize)>,
    /// The node of each bone, when the file has it.
    pub bone_node: Vec<Option<usize>>,
    pub meshes: Vec<LoadedMesh>,
    pub is_vrm0: bool,
}

impl Loaded {
    /// Every bone's rest position, when all are there. A file without the hip helpers (from
    /// another tool, or written before them) has them at its thighs, where nothing is weighted.
    pub fn rest(&self) -> Option<[Vec3; COUNT]> {
        let mut out = [Vec3::ZERO; COUNT];
        for (i, (slot, node)) in out.iter_mut().zip(&self.bone_node).enumerate() {
            match node {
                Some(n) => *slot = self.nodes[*n].world,
                None if super::body::is_helper(i) => {}
                None => return None,
            }
        }
        for (helper, thigh) in super::body::HELPERS {
            if self.bone_node[helper].is_none() {
                out[helper] = out[thigh];
            }
        }
        Some(out)
    }

    pub fn mesh(&self, name: &str) -> Option<&LoadedMesh> {
        self.meshes.iter().find(|m| m.name == name)
    }
}

pub fn read(path: &Path) -> Result<Loaded, String> {
    let glb = Glb::read(path)?;
    let list = |key: &str| glb.list(key).to_vec();
    let raw = list("nodes");
    let mut parent: Vec<Option<usize>> = vec![None; raw.len()];
    for (i, node) in raw.iter().enumerate() {
        for c in node["children"].as_array().into_iter().flatten().filter_map(|c| c.as_u64()) {
            if let Some(slot) = parent.get_mut(c as usize) {
                *slot = Some(i);
            }
        }
    }
    let translation = |node: &Value| {
        node["translation"].as_array().map_or(Vec3::ZERO, |t| {
            let f = |i: usize| t.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            Vec3::new(f(0), f(1), f(2))
        })
    };
    let nodes: Vec<Node> = (0..raw.len())
        .map(|i| {
            let (mut at, mut world, mut guard) = (i, translation(&raw[i]), 0);
            while let Some(up) = parent[at] {
                at = up;
                world += translation(&raw[at]);
                guard += 1;
                if guard > raw.len() {
                    break;
                }
            }
            Node { name: raw[i]["name"].as_str().unwrap_or("").to_string(), parent: parent[i], world }
        })
        .collect();
    let vrm = &glb.json["extensions"]["VRM"];
    let humanoid: Vec<(String, usize)> = vrm["humanoid"]["humanBones"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|b| Some((b["bone"].as_str()?.to_string(), b["node"].as_u64()? as usize)))
        .collect();
    let bone_node: Vec<Option<usize>> = NAMES.iter().map(|n| nodes.iter().position(|node| node.name == *n)).collect();

    // The skin's joints, in the order vertices index them.
    let skin_joints: Vec<usize> = glb.json["skins"][0]["joints"].as_array().into_iter().flatten().filter_map(|j| j.as_u64().map(|j| j as usize)).collect();
    let to_bone: Vec<usize> = skin_joints
        .iter()
        .map(|&n| nodes.get(n).and_then(|node| NAMES.iter().position(|name| *name == node.name)).unwrap_or(usize::MAX))
        .collect();
    let meshes_json = list("meshes");
    let mut meshes = Vec::new();
    for node in &raw {
        let Some(m) = node["mesh"].as_u64() else { continue };
        let mesh = &meshes_json[m as usize];
        let primitive = &mesh["primitives"][0];
        let attribute = |name: &str| primitive["attributes"][name].as_u64().map(|a| glb.numbers(a as usize));
        let positions: Vec<Vec3> = attribute("POSITION").ok_or("a mesh has no positions")?.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect();
        let normals: Vec<Vec3> = attribute("NORMAL").map_or_else(|| vec![Vec3::Y; positions.len()], |v| v.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect());
        let uvs: Vec<Vec2> = attribute("TEXCOORD_0").map_or_else(|| vec![Vec2::ZERO; positions.len()], |v| v.chunks(2).map(|c| Vec2::new(c[0], c[1])).collect());
        let skinned = node["skin"].as_u64().is_some() && attribute("JOINTS_0").is_some() && attribute("WEIGHTS_0").is_some();
        let joints: Vec<[usize; 4]> = attribute("JOINTS_0")
            .map(|v| v.chunks(4).map(|c| std::array::from_fn(|k| to_bone.get(c[k] as usize).copied().unwrap_or(usize::MAX))).collect())
            .unwrap_or_default();
        let weights: Vec<[f32; 4]> = attribute("WEIGHTS_0").map(|v| v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()).unwrap_or_default();
        let indices: Vec<u32> = primitive["indices"].as_u64().map(|a| glb.numbers(a as usize).into_iter().map(|v| v as u32).collect()).unwrap_or_default();
        meshes.push(LoadedMesh {
            name: node["name"].as_str().unwrap_or("").to_string(),
            positions,
            normals,
            uvs,
            indices,
            joints,
            weights,
            material: primitive["material"].as_u64().unwrap_or(0) as usize,
            skinned,
        });
    }
    Ok(Loaded { nodes, humanoid, bone_node, meshes, is_vrm0: vrm["specVersion"].is_string() && glb.json["extensions"]["VRMC_vrm"].is_null() })
}
