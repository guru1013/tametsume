//! Binary glTF 2.0 with the VRM 1.0 toon material (`VRMC_materials_mtoon`) and an unlit
//! fallback. This is a head model, not a VRM avatar: it has no humanoid skeleton, so it
//! carries no `VRMC_vrm` extension.

use crate::mesh::Model;
use serde_json::{Value, json};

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
    let mut nodes = vec![json!({ "name": name, "translation": [0.0, CHIN_HEIGHT, 0.0], "children": [] })];
    for primitive in &model.primitives {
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
        meshes.push(json!({
            "name": label,
            "primitives": [{ "attributes": attributes, "indices": indices, "material": primitive.material }],
        }));
        nodes.push(json!({ "name": label, "mesh": meshes.len() - 1 }));
    }
    nodes[0]["children"] = json!((1..nodes.len()).collect::<Vec<_>>());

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
            json!({
                "name": m.name,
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
        "extensionsUsed": ["KHR_materials_unlit", "VRMC_materials_mtoon"],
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
