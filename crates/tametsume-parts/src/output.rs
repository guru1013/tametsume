//! What every kind shares: mesh sanity checks, the review sheet and the glTF file.

use crate::{BONES, Issue, Part, Wearer};
use glam::{Vec3, vec3};
use serde_json::json;
use tametsume_character::mesh::{Image, Material, Mesh, Model, Part as Surface, Primitive};
use tametsume_character::render::{Renderer, View};

/// Faults that make any mesh unusable.
pub fn check(part: &mut Part) {
    let mut fail = |code, message: String| part.issues.push(Issue { level: "error", code, message });
    if part.pieces.iter().all(|p| p.indices.is_empty()) {
        fail("empty", "nothing was built".into());
    }
    for p in &part.pieces {
        let n = p.positions.len();
        if p.normals.len() != n || (!p.weights.is_empty() && p.weights.len() != n) || p.bone >= BONES.len() {
            fail("bad_mesh", format!("`{}`: vertex lists differ in length, or no such bone", p.name));
        }
        if p.indices.len() % 3 != 0 || p.indices.iter().any(|&i| i as usize >= n) {
            fail("bad_mesh", format!("`{}`: bad indices", p.name));
        }
        if p.positions.iter().chain(&p.normals).any(|v| !v.is_finite()) {
            fail("bad_mesh", format!("`{}`: a vertex is not a number", p.name));
        }
        let bad = |w: &[(u8, f32); 4]| {
            w.iter().any(|&(b, v)| b as usize >= BONES.len() || !(v >= 0.0)) || (w.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() > 0.01
        };
        if p.weights.iter().any(bad) {
            fail("bad_weights", format!("`{}`: skin weights must name real bones and sum to 1", p.name));
        }
    }
}

const SCALE: f32 = 2.5;
const BODY: [u8; 3] = [214, 204, 196];

pub(crate) fn model(part: &Part, wearer: &Wearer, body: bool) -> Model {
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 / SCALE };
    // The renderer's models face +Z.
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    // An inner layer (`*_shade`) draws no outline of its own: the outer layer's outline already
    // draws the edge, and the inner one's hull shows under a hem that swings up as a black wedge.
    let mut add = |color: [u8; 3], shade: [u8; 3], outlined: bool, mesh: Mesh| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, shade)));
        model.materials.push(Material { name: "part", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: if outlined { 0.005 } else { 0.0 }, double_sided: true, outline_mask: None, surface: Default::default() });
        model.primitives.push(Primitive { part: Surface::Outfit, group: "part", mesh, material: model.materials.len() - 1 });
    };
    if body {
        let mut mesh = Mesh::default();
        for (positions, normals) in wearer.body.mesh(0.006).0 {
            for k in 0..3 {
                let v = mesh.push(turn(positions[k]) * SCALE, glam::Vec2::ZERO, 1.0);
                mesh.normals[v as usize] = turn(normals[k]);
                mesh.indices.push(v);
            }
        }
        add(BODY, BODY.map(|v| (v as f32 * 0.68) as u8), true, mesh);
    }
    for p in &part.pieces {
        let mut mesh = Mesh::default();
        for (&at, &n) in p.positions.iter().zip(&p.normals) {
            let v = mesh.push(turn(at) * SCALE, glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(n);
        }
        mesh.indices = p.indices.clone();
        add(p.color, p.shade_color(), !p.name.ends_with("_shade"), mesh);
    }
    model
}

fn look(low: Vec3, high: Vec3, yaw: f32, width: usize, height: usize) -> View {
    let (a, b) = (vec3(-low.x, low.y, -low.z) * SCALE, vec3(-high.x, high.y, -high.z) * SCALE);
    let (centre, size) = ((a + b) / 2.0, (a - b).abs());
    let (sin, cos) = yaw.to_radians().sin_cos();
    let across = size.x * cos.abs() + size.z * sin.abs();
    let half = (size.y / 2.0).max(across / 2.0 * height as f32 / width as f32) * 1.08;
    View { target: centre, half, light: (-55.0, 25.0), ..View::face(yaw, width, height) }
}

fn bounds(points: impl Iterator<Item = Vec3>) -> (Vec3, Vec3) {
    points.fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)))
}

/// Four views on the mannequin, four close on the part alone, and one at game size.
pub fn sheet(part: &Part, wearer: &Wearer) -> Image {
    const W: usize = 360;
    const H: usize = 640;
    let mut sheet = Image::new(4 * (W + 2), 2 * (H + 2) + 170, [196, 199, 210]);
    let points = || part.pieces.iter().flat_map(|p| p.positions.iter().copied());
    if points().next().is_none() {
        return sheet;
    }
    let (low, high) = bounds(points());
    let tall = wearer.height();
    let whole = (low.min(vec3(-0.4, 0.0, -0.2)), high.max(vec3(0.4, tall, 0.2)));
    let worn = model(part, wearer, true);
    let alone = model(part, wearer, false);
    for (row, (model, (low, high))) in [(&worn, whole), (&alone, (low, high))].into_iter().enumerate() {
        let renderer = Renderer::new(model);
        for (column, yaw) in [0.0, 35.0, 90.0, 180.0].into_iter().enumerate() {
            sheet.blit(&renderer.picture(&look(low, high, yaw, W, H)), column * (W + 2), row * (H + 2));
        }
    }
    // The game's camera looks down on the character from far away; a weapon seen level can
    // lie along the line of sight. Level beside it for comparison, then a true side view.
    let mut above = look(whole.0, whole.1, 20.0, 90, 150);
    above.pitch = 35.0;
    let renderer = Renderer::new(&worn);
    sheet.blit(&renderer.picture(&above), 10, 2 * (H + 2) + 10);
    sheet.blit(&renderer.picture(&look(whole.0, whole.1, 20.0, 90, 150)), 110, 2 * (H + 2) + 10);
    sheet.blit(&renderer.picture(&look(whole.0, whole.1, 90.0, 90, 150)), 210, 2 * (H + 2) + 10);
    sheet
}

/// A binary glTF with the humanoid bones and every piece skinned to them.
pub fn glb(part: &Part, wearer: &Wearer) -> Result<Vec<u8>, String> {
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut put = |bytes: Vec<u8>, kind: u32, shape: &str, count: usize, extra: Option<(Vec3, Vec3)>| {
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() }));
        bin.extend(bytes);
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut a = json!({ "bufferView": views.len() - 1, "componentType": kind, "type": shape, "count": count });
        if let Some((low, high)) = extra {
            a["min"] = json!(low.to_array());
            a["max"] = json!(high.to_array());
        }
        accessors.push(a);
        accessors.len() - 1
    };
    let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let places: Vec<Vec3> = BONES.iter().map(|b| wearer.joint(b.0).ok_or_else(|| format!("no joint for `{}`", b.0))).collect::<Result<_, _>>()?;
    let mut nodes: Vec<serde_json::Value> = BONES
        .iter()
        .enumerate()
        .map(|(i, &(name, parent))| {
            let from = BONES.iter().position(|b| b.0 == parent).map_or(Vec3::ZERO, |p| places[p]);
            let children: Vec<usize> = BONES.iter().enumerate().filter(|(_, b)| b.1 == name).map(|(k, _)| k).collect();
            let mut node = json!({ "name": name, "translation": (places[i] - from).to_array() });
            if !children.is_empty() {
                node["children"] = json!(children);
            }
            node
        })
        .collect();
    let inverse: Vec<f32> = places.iter().flat_map(|p| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -p.x, -p.y, -p.z, 1.0]).collect();
    let skin = put(floats(&inverse), 5126, "MAT4", BONES.len(), None);
    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut roots = vec![0usize];
    for p in part.pieces.iter().filter(|p| !p.indices.is_empty()) {
        let n = p.positions.len();
        let flat = |v: &[Vec3]| floats(&v.iter().flat_map(|a| a.to_array()).collect::<Vec<_>>());
        let position = put(flat(&p.positions), 5126, "VEC3", n, Some(bounds(p.positions.iter().copied())));
        let normal = put(flat(&p.normals), 5126, "VEC3", n, None);
        let weight = |i: usize| p.weights.get(i).copied().unwrap_or([(p.bone as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
        let joints = (0..n).flat_map(|i| weight(i).map(|(b, w)| if w > 0.0 { b } else { 0 })).collect::<Vec<u8>>();
        let joints = put(joints, 5121, "VEC4", n, None);
        let weights = put(floats(&(0..n).flat_map(|i| weight(i).map(|x| x.1)).collect::<Vec<_>>()), 5126, "VEC4", n, None);
        let indices = put(p.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), 5125, "SCALAR", p.indices.len(), None);
        let linear = |v: u8| (v as f32 / 255.0).powf(2.2);
        materials.push(json!({ "name": p.name, "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [linear(p.color[0]), linear(p.color[1]), linear(p.color[2]), 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.9 } }));
        meshes.push(json!({ "name": p.name, "primitives": [{ "attributes": { "POSITION": position, "NORMAL": normal, "JOINTS_0": joints, "WEIGHTS_0": weights }, "indices": indices, "material": materials.len() - 1 }] }));
        roots.push(nodes.len());
        nodes.push(json!({ "name": p.name, "mesh": meshes.len() - 1, "skin": 0 }));
    }
    let mut document = json!({
        "asset": { "version": "2.0", "generator": "tametsume-parts" },
        "scene": 0,
        "scenes": [{ "nodes": roots }],
        "nodes": nodes,
        "skins": [{ "joints": (0..BONES.len()).collect::<Vec<_>>(), "inverseBindMatrices": skin }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": views,
        "accessors": accessors,
    });
    if !meshes.is_empty() {
        document["meshes"] = json!(meshes);
        document["materials"] = json!(materials);
    }
    let mut text = document.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut file = Vec::new();
    let total = 12 + 8 + text.len() + 8 + bin.len();
    for word in [0x46546C67u32, 2, total as u32, text.len() as u32, 0x4E4F534A] {
        file.extend(word.to_le_bytes());
    }
    file.extend(text);
    file.extend((bin.len() as u32).to_le_bytes());
    file.extend(0x004E4942u32.to_le_bytes());
    file.extend(bin);
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Piece;

    fn box_on_the_head(wearer: &Wearer) -> Part {
        let at = wearer.joint("head").unwrap() + vec3(0.0, 0.22, 0.0);
        let positions: Vec<Vec3> = (0..8).map(|i| at + vec3((i & 1) as f32 - 0.5, (i >> 1 & 1) as f32 - 0.5, (i >> 2 & 1) as f32 - 0.5) * 0.1).collect();
        let normals = positions.iter().map(|p| (*p - at).normalize()).collect();
        let indices = vec![0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
        let piece = Piece { name: "box".into(), color: [200, 60, 60], positions, normals, indices, weights: Vec::new(), bone: 4, shade: None };
        Part { pieces: vec![piece], ..Part::default() }
    }

    #[test]
    fn a_part_is_checked_drawn_and_written() {
        let wearer = Wearer::new("standard").unwrap();
        let mut part = box_on_the_head(&wearer);
        check(&mut part);
        assert!(part.issues.is_empty());
        let file = glb(&part, &wearer).unwrap();
        assert_eq!(&file[..4], b"glTF");
        assert_eq!(u32::from_le_bytes(file[8..12].try_into().unwrap()) as usize, file.len());
        assert!(sheet(&part, &wearer).png().unwrap().len() > 10_000);
        part.pieces[0].indices[0] = 99;
        check(&mut part);
        assert!(part.issues.iter().any(|i| i.code == "bad_mesh"));
    }

    #[test]
    #[ignore = "writes a picture to look at"]
    fn picture() {
        let wearer = Wearer::new("standard").unwrap();
        std::fs::write(std::env::var("PART_SHEET").unwrap(), sheet(&box_on_the_head(&wearer), &wearer).png().unwrap()).unwrap();
    }
}
