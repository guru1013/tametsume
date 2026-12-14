//! VRM 1.0: binary glTF with the toon material (`VRMC_materials_mtoon`), an unlit fallback
//! and the expressions as morph targets. The model is a head and shoulders; VRM requires a
//! whole humanoid, so the other bones are there but carry nothing.

use crate::mesh::Model;
use serde_json::{Value, json};

/// `(bone, parent, position in metres)` of the humanoid, parents first. The character's left
/// is +x. Only `head` and `spine` carry meshes.
const BONES: &[(&str, &str, [f32; 3])] = &[
    ("hips", "", [0.0, 0.90, -0.02]),
    ("spine", "hips", [0.0, 1.05, -0.02]),
    ("head", "spine", [0.0, 1.37, -0.02]),
    ("leftUpperArm", "spine", [0.17, 1.25, -0.02]),
    ("leftLowerArm", "leftUpperArm", [0.42, 1.25, -0.02]),
    ("leftHand", "leftLowerArm", [0.66, 1.25, -0.02]),
    ("rightUpperArm", "spine", [-0.17, 1.25, -0.02]),
    ("rightLowerArm", "rightUpperArm", [-0.42, 1.25, -0.02]),
    ("rightHand", "rightLowerArm", [-0.66, 1.25, -0.02]),
    ("leftUpperLeg", "hips", [0.09, 0.86, -0.02]),
    ("leftLowerLeg", "leftUpperLeg", [0.09, 0.47, -0.02]),
    ("leftFoot", "leftLowerLeg", [0.09, 0.08, -0.02]),
    ("rightUpperLeg", "hips", [-0.09, 0.86, -0.02]),
    ("rightLowerLeg", "rightUpperLeg", [-0.09, 0.47, -0.02]),
    ("rightFoot", "rightLowerLeg", [-0.09, 0.08, -0.02]),
];

/// Expressions that are not feelings; the others hold back blinking or lip sync while worn.
const PLAIN: &[&str] = &["aa", "ih", "ou", "ee", "oh", "blink", "blinkLeft", "blinkRight"];

/// Height of the chin above the origin, in metres: about where it sits on a 1.58 m adult.
pub const CHIN_HEIGHT: f32 = 1.34;

const FLOAT: u32 = 5126;
const UNSIGNED_INT: u32 = 5125;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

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

    fn floats<const N: usize>(&mut self, data: &[[f32; N]], kind: &str, bounds: bool) -> usize {
        let bytes: Vec<u8> = data.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(ARRAY_BUFFER));
        let mut accessor = json!({ "bufferView": view, "componentType": FLOAT, "count": data.len(), "type": kind });
        if bounds {
            let fold = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..N).map(|k| data.iter().fold(start, |a, v| pick(a, v[k]))).collect()
            };
            accessor["min"] = json!(fold(f32::MAX, f32::min));
            accessor["max"] = json!(fold(f32::MIN, f32::max));
        }
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }

    fn indices(&mut self, data: &[u32]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let view = self.view(&bytes, Some(ELEMENT_ARRAY_BUFFER));
        self.accessors.push(json!({ "bufferView": view, "componentType": UNSIGNED_INT, "count": data.len(), "type": "SCALAR" }));
        self.accessors.len() - 1
    }
}

fn linear(color: [u8; 3]) -> [f32; 3] {
    color.map(|v| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    })
}

pub fn export(model: &Model, name: &str) -> Result<Vec<u8>, String> {
    let mut bin = Binary::default();
    let scale = model.scale;
    let mut meshes = Vec::new();
    let mut nodes = vec![json!({ "name": name, "children": [] })];
    let mut children: Vec<Vec<usize>> = vec![Vec::new()];
    let mut bones = serde_json::Map::new();
    let mut at: Vec<(&str, usize, [f32; 3])> = Vec::new();
    for &(bone, parent, place) in BONES {
        let (above, from) = at.iter().find(|b| b.0 == parent).map_or((0, [0.0; 3]), |b| (b.1, b.2));
        let index = nodes.len();
        nodes.push(json!({ "name": bone, "translation": [place[0] - from[0], place[1] - from[1], place[2] - from[2]] }));
        children.push(Vec::new());
        children[above].push(index);
        bones.insert(bone.to_string(), json!({ "node": index }));
        at.push((bone, index, place));
    }
    let bone = |name: &str| at.iter().find(|b| b.0 == name).map(|b| (b.1, b.2)).expect("bone");
    // The mesh node of each primitive.
    let mut mesh_nodes = Vec::new();
    for (number, primitive) in model.primitives.iter().enumerate() {
        let mesh = &primitive.mesh;
        let positions: Vec<[f32; 3]> = mesh.positions.iter().map(|p| (*p * scale).to_array()).collect();
        let normals: Vec<[f32; 3]> = mesh.normals.iter().map(|n| n.normalize_or(glam::Vec3::Z).to_array()).collect();
        let uvs: Vec<[f32; 2]> = mesh.uvs.iter().map(|u| u.to_array()).collect();
        let attributes = json!({
            "POSITION": bin.floats(&positions, "VEC3", true),
            "NORMAL": bin.floats(&normals, "VEC3", false),
            "TEXCOORD_0": bin.floats(&uvs, "VEC2", false),
        });
        let indices = bin.indices(&mesh.indices);
        let label = if primitive.group == "head" || primitive.group == "neck" {
            primitive.group.to_string()
        } else if primitive.part == crate::mesh::Part::Hair {
            format!("hair_{}", primitive.group)
        } else {
            primitive.group.to_string()
        };
        let mut part = json!({ "attributes": attributes, "indices": indices, "material": primitive.material });
        let mut names = Vec::new();
        let mut targets = Vec::new();
        for expression in &model.expressions {
            if let Some((_, offsets)) = expression.targets.iter().find(|t| t.0 == number) {
                let offsets: Vec<[f32; 3]> = offsets.iter().map(|d| (*d * scale).to_array()).collect();
                targets.push(json!({ "POSITION": bin.floats(&offsets, "VEC3", true) }));
                names.push(expression.name.clone());
            }
        }
        let mut mesh = json!({ "name": label });
        if !targets.is_empty() {
            part["targets"] = targets.into();
            mesh["weights"] = json!(vec![0.0; names.len()]);
            mesh["extras"] = json!({ "targetNames": names });
        }
        mesh["primitives"] = json!([part]);
        meshes.push(mesh);
        // Shoulders and neck stay with the body when the head turns.
        let on_body = matches!(primitive.part, crate::mesh::Part::Neck | crate::mesh::Part::Outfit);
        let (above, from) = bone(if on_body { "spine" } else { "head" });
        let offset = [-from[0], CHIN_HEIGHT - from[1], -from[2]];
        children[above].push(nodes.len());
        mesh_nodes.push((nodes.len(), names));
        nodes.push(json!({ "name": label, "mesh": meshes.len() - 1, "translation": offset }));
        children.push(Vec::new());
    }
    for (node, below) in nodes.iter_mut().zip(children) {
        if !below.is_empty() {
            node["children"] = json!(below);
        }
    }

    let (mut preset, mut custom) = (serde_json::Map::new(), serde_json::Map::new());
    for expression in &model.expressions {
        let binds: Vec<Value> = mesh_nodes
            .iter()
            .filter_map(|(node, names)| {
                let index = names.iter().position(|n| *n == expression.name)?;
                Some(json!({ "node": node, "index": index, "weight": 1.0 }))
            })
            .collect();
        let known = crate::expressions::PRESETS.contains(&expression.name.as_str());
        let feeling = !PLAIN.contains(&expression.name.as_str());
        let value = json!({
            "morphTargetBinds": binds,
            "isBinary": false,
            "overrideBlink": if feeling && expression.shuts_eyes { "block" } else { "none" },
            "overrideLookAt": "none",
            "overrideMouth": if feeling && expression.opens_mouth { "blend" } else { "none" },
        });
        if known { &mut preset } else { &mut custom }.insert(expression.name.clone(), value);
    }

    let mut images = Vec::new();
    let mut textures = Vec::new();
    for (label, image) in &model.textures {
        let view = bin.view(&image.png()?, None);
        images.push(json!({ "name": label, "bufferView": view, "mimeType": "image/png" }));
        // The hair wraps round the head; everything else must not bleed across edges.
        let sampler = usize::from(!label.starts_with("hair"));
        textures.push(json!({ "source": images.len() - 1, "sampler": sampler }));
    }

    let materials: Vec<Value> = model
        .materials
        .iter()
        .map(|m| {
            let mut mtoon = json!({
                "specVersion": "1.0",
                "shadeColorFactor": [1.0, 1.0, 1.0],
                "shadeMultiplyTexture": { "index": m.shade },
                "shadingShiftFactor": model.shift,
                "shadingToonyFactor": model.toony,
                "giEqualizationFactor": 0.9,
                "matcapFactor": [0.0, 0.0, 0.0],
                "outlineWidthMode": if m.outline_width > 0.0 { "worldCoordinates" } else { "none" },
                "outlineWidthFactor": m.outline_width * scale,
                "outlineColorFactor": linear(m.outline_color),
                "outlineLightingMixFactor": 0.0,
            });
            if let Some(mask) = m.outline_mask {
                mtoon["outlineWidthMultiplyTexture"] = json!({ "index": mask });
            }
            let mut extras = json!({});
            if m.surface.over_hair > 0.0 {
                // Metres: a game draws this surface over hair at most this far in front of it
                // (a render queue after the hair, and a depth test that lets it through).
                extras = json!({ "over_hair": m.surface.over_hair, "render_queue": m.surface.queue });
            }
            json!({
                "name": m.name,
                "extras": extras,
                "pbrMetallicRoughness": {
                    "baseColorTexture": { "index": m.lit },
                    "metallicFactor": 0.0,
                    "roughnessFactor": 1.0,
                },
                "doubleSided": m.double_sided,
                "extensions": { "KHR_materials_unlit": {}, "VRMC_materials_mtoon": mtoon },
            })
        })
        .collect();

    while !bin.bytes.len().is_multiple_of(4) {
        bin.bytes.push(0);
    }
    let document = json!({
        "asset": { "version": "2.0", "generator": "tametsume-character" },
        "extensionsUsed": ["KHR_materials_unlit", "VRMC_materials_mtoon", "VRMC_vrm"],
        "extensions": { "VRMC_vrm": {
            "specVersion": "1.0",
            // The most restrictive terms of the standard licence; the maker may widen them.
            "meta": { "name": name, "authors": ["unspecified"], "licenseUrl": "https://vrm.dev/licenses/1.0/" },
            "humanoid": { "humanBones": bones },
            "expressions": { "preset": preset, "custom": custom },
        } },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": nodes,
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
        "buffers": [{ "byteLength": bin.bytes.len() }],
    });
    let mut json = serde_json::to_vec(&document).map_err(|e| e.to_string())?;
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len() + 8 + bin.bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend(b"glTF");
    out.extend(2u32.to_le_bytes());
    out.extend((total as u32).to_le_bytes());
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&json);
    out.extend((bin.bytes.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin.bytes);
    Ok(out)
}
