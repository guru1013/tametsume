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

    /// An accessor that is not vertex data (animation keys): its view has no target.
    fn data(&mut self, data: &[u8], shape: &str, count: usize, range: Option<(Vec<f32>, Vec<f32>)>) -> usize {
        let a = self.accessor(data, ARRAY_BUFFER, FLOAT, shape, count, range);
        let view = self.accessors[a]["bufferView"].as_u64().unwrap() as usize;
        self.views[view].as_object_mut().unwrap().remove("target");
        a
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
    encode(rig, None)
}

/// The native file: the same model with the helper bones (`body::HELPERS`) and their share of
/// the skin, and each clip baked as a glTF animation of every bone, helpers included, so a game
/// plays it back with no solving of its own. A VRM `.vrma` can carry only the humanoid bones.
pub fn write_native(rig: &Rig, clips: &[super::pose::Clip]) -> Result<Vec<u8>, String> {
    encode(rig, Some(clips))
}

fn encode(rig: &Rig, native: Option<&[super::pose::Clip]>) -> Result<Vec<u8>, String> {
    use super::body::{HELPERS, helper_turn, helper_weights};
    let mut bin = Binary::default();
    // Nodes: the root, the 52 bones, then one node per mesh.
    let mut nodes: Vec<Value> = vec![json!({ "name": rig.name, "children": [] })];
    let mut children: Vec<Vec<usize>> = vec![Vec::new()];
    for (i, name) in NAMES.iter().enumerate() {
        let parent = PARENTS[i];
        let from = if parent < 0 { Vec3::ZERO } else { rig.joints[parent as usize] };
        nodes.push(json!({ "name": name, "translation": (rig.joints[i] - from).to_array() }));
        children.push(Vec::new());
        children[if parent < 0 { 0 } else { 1 + parent as usize }].push(1 + i);
    }
    // Bones of the model's own (a scabbard's), each with an end node for its spring's direction.
    let mut skin_joints: Vec<usize> = (1..=COUNT).collect();
    // A joint down a chain is the child of the one before it; only a chain's last joint gets an
    // end node, so a spring bone's descendants are the chain itself.
    let mut extra_node = Vec::new();
    for (k, e) in rig.extra.iter().enumerate() {
        let node = nodes.len();
        let (above, from) = match e.after {
            Some(j) => (extra_node[j], rig.extra[j].at),
            None => (1 + e.parent, rig.joints[e.parent]),
        };
        nodes.push(json!({ "name": e.name, "translation": (e.at - from).to_array() }));
        if !e.hang.is_null() {
            nodes[node]["extras"] = json!({ "hang": e.hang });
        }
        children.push(Vec::new());
        children[above].push(node);
        if !rig.extra.iter().any(|o| o.after == Some(k)) {
            nodes.push(json!({ "name": format!("{}_end", e.name), "translation": (e.end - e.at).to_array() }));
            children.push(Vec::new());
            children[node].push(node + 1);
        }
        extra_node.push(node);
        skin_joints.push(node);
    }
    // The native file's helper bones, after the model's own.
    let first_helper = skin_joints.len();
    let helpers: &[super::body::Helper] = if native.is_some() { &HELPERS } else { &[] };
    for h in helpers {
        let node = nodes.len();
        nodes.push(json!({ "name": h.name, "translation": (rig.joints[h.joint] - rig.joints[h.parent]).to_array() }));
        children.push(Vec::new());
        children[1 + h.parent].push(node);
        skin_joints.push(node);
    }
    let inverse: Vec<u8> = rig
        .joints
        .iter()
        .chain(rig.extra.iter().map(|e| &e.at))
        .chain(helpers.iter().map(|h| &rig.joints[h.joint]))
        .flat_map(|p| [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -p.x, -p.y, -p.z, 1.0f32])
        .flat_map(|f| f.to_le_bytes())
        .collect();
    let bind = bin.accessor(&inverse, ARRAY_BUFFER, FLOAT, "MAT4", skin_joints.len(), None);
    // The skin's joint bytes are not vertex data.
    let bind_view = bin.accessors[bind]["bufferView"].as_u64().unwrap() as usize;
    bin.views[bind_view].as_object_mut().unwrap().remove("target");

    let mut meshes = Vec::new();
    let mut groups: std::collections::BTreeMap<String, Vec<Value>> = Default::default();
    for surface in rig.surfaces.iter().filter(|s| !s.indices.is_empty()) {
        let n = surface.positions.len();
        let uv: Vec<u8> = surface.uvs.iter().flat_map(|v: &Vec2| v.to_array()).flat_map(|f| f.to_le_bytes()).collect();
        let skin: Vec<([u8; 4], [f32; 4])> = surface
            .joints
            .iter()
            .zip(&surface.weights)
            .zip(&surface.positions)
            .map(|((&j, &w), &p)| if helpers.is_empty() { (j, w) } else { helper_weights(&rig.joints, p, j, w, first_helper) })
            .collect();
        let joints: Vec<u8> = skin.iter().flat_map(|(j, w)| (0..4).map(|k| if w[k] > 0.0 { j[k] } else { 0 })).collect();
        let weights: Vec<u8> = skin.iter().flat_map(|(_, w)| *w).flat_map(|f| f.to_le_bytes()).collect();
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
    // Each clip as an animation: every humanoid bone's turn (glTF keeps it relative to the parent;
    // the clip has it in the world), the hips' place, and the helpers' turns baked frame by frame.
    let mut animations = Vec::new();
    for clip in native.unwrap_or(&[]) {
        let n = clip.rotations.len();
        let times: Vec<f32> = (0..n).map(|f| f as f32 / clip.fps).collect();
        let input = bin.data(&times.iter().flat_map(|t| t.to_le_bytes()).collect::<Vec<u8>>(), "SCALAR", n, Some((vec![0.0], vec![times[n - 1]])));
        let (mut samplers, mut channels) = (Vec::new(), Vec::new());
        let mut track = |bin: &mut Binary, node: usize, path: &str, values: Vec<f32>, shape: &str| {
            let output = bin.data(&values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>(), shape, n, None);
            channels.push(json!({ "sampler": samplers.len(), "target": { "node": node, "path": path } }));
            samplers.push(json!({ "input": input, "output": output, "interpolation": "LINEAR" }));
        };
        for i in 0..COUNT {
            let local = |r: &[glam::Quat; COUNT]| if PARENTS[i] < 0 { r[i] } else { (r[PARENTS[i] as usize].inverse() * r[i]).normalize() };
            track(&mut bin, 1 + i, "rotation", clip.rotations.iter().flat_map(|r| local(r).to_array()).collect(), "VEC4");
        }
        track(&mut bin, 1, "translation", clip.hips.iter().flat_map(|h| (rig.joints[0] + *h * rig.joints[0].y).to_array()).collect(), "VEC3");
        // Bones the clip draws longer or shorter (squash and stretch): the offset from the parent
        // scaled frame by frame, as the clip's players do.
        let stretched = |i: usize| clip.lengths.iter().any(|l| (l[i] - 1.0).abs() > 1e-4);
        for i in (0..COUNT).filter(|&i| PARENTS[i] >= 0 && stretched(i)) {
            let offset = rig.joints[i] - rig.joints[PARENTS[i] as usize];
            track(&mut bin, 1 + i, "translation", clip.lengths.iter().flat_map(|l| (offset * l[i]).to_array()).collect(), "VEC3");
        }
        for (k, h) in helpers.iter().enumerate() {
            let values = clip.rotations.iter().flat_map(|r| (r[h.parent].inverse() * helper_turn(h, &rig.joints, r)).normalize().to_array()).collect();
            track(&mut bin, skin_joints[first_helper + k], "rotation", values, "VEC4");
            // A helper at a stretched bone's joint moves with it.
            if h.joint != h.parent && PARENTS[h.joint] == h.parent as i32 && stretched(h.joint) {
                let offset = rig.joints[h.joint] - rig.joints[h.parent];
                track(&mut bin, skin_joints[first_helper + k], "translation", clip.lengths.iter().flat_map(|l| (offset * l[h.joint]).to_array()).collect(), "VEC3");
            }
        }
        animations.push(json!({ "name": clip.name, "samplers": samplers, "channels": channels }));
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
            "extras": if m.surface.over_hair > 0.0 { json!({ "role": role, "over_hair": m.surface.over_hair, "render_queue": m.surface.queue }) } else { json!({ "role": role }) },
            "pbrMetallicRoughness": { "baseColorTexture": { "index": m.lit }, "metallicFactor": 0.0, "roughnessFactor": 1.0 },
            "doubleSided": m.double_sided,
            "extensions": { "KHR_materials_unlit": {} },
        }));
        let outline = m.outline_width > 0.0;
        let colour = linear(m.outline_color);
        properties.push(json!({
            "name": name,
            "renderQueue": m.surface.queue,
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
    // Spring bones: the swinging bones, kept off the legs by spheres on them.
    // The legs' spheres keep a scabbard off them, the head's, trunk's and arms' the hair out.
    let mut collider_groups: Vec<Value> = Vec::new();
    let mut group_of_body: Vec<bool> = Vec::new();
    for (c, off_body) in rig.colliders.iter().map(|c| (c, false)).chain(rig.body_colliders.iter().map(|c| (c, true))) {
        let sphere = json!({ "offset": { "x": c.offset.x, "y": c.offset.y, "z": c.offset.z }, "radius": c.radius });
        match collider_groups.iter_mut().zip(&group_of_body).find(|(g, b)| g["node"] == json!(1 + c.bone) && **b == off_body) {
            Some((g, _)) => g["colliders"].as_array_mut().expect("colliders").push(sphere),
            None => {
                collider_groups.push(json!({ "node": 1 + c.bone, "colliders": [sphere] }));
                group_of_body.push(off_body);
            }
        }
    }
    let bone_groups: Vec<Value> = rig
        .extra
        .iter()
        .enumerate()
        .filter(|(_, e)| e.after.is_none())
        .map(|(k, e)| json!({
            "comment": e.name, "stiffiness": e.spring.stiffness, "gravityPower": e.spring.gravity,
            "gravityDir": { "x": 0.0, "y": -1.0, "z": 0.0 }, "dragForce": e.spring.drag, "center": -1,
            "hitRadius": e.spring.radius, "bones": [skin_joints[COUNT + k]],
            "colliderGroups": (0..collider_groups.len()).filter(|&g| group_of_body[g] == e.off_body).collect::<Vec<_>>(),
        }))
        .collect();
    let document = json!({
        "asset": { "version": "2.0", "generator": "tametsume-parts assemble" },
        "extensionsUsed": ["KHR_materials_unlit", "VRM"],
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
            "secondaryAnimation": { "boneGroups": bone_groups, "colliderGroups": collider_groups },
            "materialProperties": properties,
        } },
        "scene": 0,
        "scenes": [{ "nodes": [0] }],
        "nodes": nodes,
        "skins": [{ "joints": skin_joints, "inverseBindMatrices": bind, "skeleton": 1 }],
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
    let mut document = document;
    if !animations.is_empty() {
        document["animations"] = json!(animations);
    }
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
    /// The swinging bone (index of `Loaded::swinging`) that carries the whole mesh, if one does.
    /// Its `joints` name that bone's parent, so a pose without the swing holds it rigidly there.
    pub swing: Option<usize>,
    /// Per vertex, the swinging bones it follows and how much (a hair lock down its chain); empty
    /// when none does or one carries the whole mesh (`swing`).
    pub follows: Vec<Vec<(usize, f32)>>,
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
    /// Spring bones hanging from the motion tool's bones.
    pub swinging: Vec<super::swing::Swinging>,
}

impl Loaded {
    /// Every bone's rest position, when all are there.
    pub fn rest(&self) -> Option<[Vec3; COUNT]> {
        let mut out = [Vec3::ZERO; COUNT];
        for (slot, node) in out.iter_mut().zip(&self.bone_node) {
            *slot = self.nodes[(*node)?].world;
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

    // Bones as `NAMES` indices, and the native file's helper bones after them.
    let bone_of = |n: usize| {
        let name = &nodes.get(n)?.name;
        NAMES.iter().position(|b| b == name).or_else(|| super::body::HELPERS.iter().position(|h| h.name == name).map(|k| COUNT + k))
    };
    // Spring bones on a motion bone: where they hang, how they spring and what they meet.
    let number = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
    let colliders: Vec<Vec<super::swing::Collider>> = vrm["secondaryAnimation"]["colliderGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| {
            let bone = g["node"].as_u64().and_then(|n| bone_of(n as usize));
            g["colliders"].as_array().into_iter().flatten().filter_map(|c| Some(super::swing::Collider {
                bone: bone?,
                offset: Vec3::new(number(&c["offset"]["x"]), number(&c["offset"]["y"]), number(&c["offset"]["z"])),
                radius: number(&c["radius"]),
            })).collect()
        })
        .collect();
    let mut swinging = Vec::new();
    let mut swing_node: Vec<usize> = Vec::new();
    for g in vrm["secondaryAnimation"]["boneGroups"].as_array().into_iter().flatten() {
        for root in g["bones"].as_array().into_iter().flatten().filter_map(|b| b.as_u64().map(|b| b as usize)) {
            let Some(parent) = nodes.get(root).and_then(|node| node.parent).and_then(bone_of) else { continue };
            // Down the chain: each joint with a child swings toward it, the one before carrying it.
            let (mut n, mut after) = (root, None);
            loop {
                let Some(child) = raw[n]["children"].as_array().and_then(|c| c.first()).and_then(|c| c.as_u64()).map(|c| c as usize) else { break };
                let Some(end) = nodes.get(child) else { break };
                swinging.push(super::swing::Swinging {
                    name: nodes[n].name.clone(),
                    parent,
                    at: nodes[n].world,
                    end: end.world,
                    spring: super::swing::Spring { stiffness: number(&g["stiffiness"]), gravity: number(&g["gravityPower"]), drag: number(&g["dragForce"]), radius: number(&g["hitRadius"]) },
                    colliders: g["colliderGroups"].as_array().into_iter().flatten().filter_map(|i| colliders.get(i.as_u64()? as usize)).flatten().copied().collect(),
                    after,
                    hang: raw[n]["extras"]["hang"].clone(),
                });
                swing_node.push(n);
                after = Some(swinging.len() - 1);
                n = child;
            }
        }
    }
    // A swinging bone's vertices ride its parent when a pose does not swing them; a joint that is
    // none of the motion tool's bones (a VRoid bust or hair bone, say) rides the nearest one above.
    let carried = |n: usize| {
        let mut at = Some(n);
        let mut guard = 0;
        while let Some(k) = at {
            if let Some(b) = bone_of(k) {
                return b;
            }
            if let Some(s) = swing_node.iter().position(|&s| s == k) {
                return swinging[s].parent;
            }
            at = nodes.get(k).and_then(|node| node.parent);
            guard += 1;
            if guard > nodes.len() {
                break;
            }
        }
        usize::MAX
    };
    let skins = list("skins");
    let meshes_json = list("meshes");
    let mut meshes = Vec::new();
    for node in &raw {
        let Some(m) = node["mesh"].as_u64() else { continue };
        let mesh = &meshes_json[m as usize];
        // The skin's joints, in the order this node's vertices index them.
        let skin = node["skin"].as_u64().and_then(|k| skins.get(k as usize));
        let skin_joints: Vec<usize> = skin.and_then(|s| s["joints"].as_array()).into_iter().flatten().filter_map(|j| j.as_u64().map(|j| j as usize)).collect();
        let to_bone: Vec<usize> = skin_joints.iter().map(|&n| carried(n)).collect();
        let to_swing: Vec<Option<usize>> = skin_joints.iter().map(|&n| swing_node.iter().position(|&s| s == n)).collect();
        let primitives = mesh["primitives"].as_array().cloned().unwrap_or_default();
        let node_name = node["name"].as_str().unwrap_or("").to_string();
        for primitive in &primitives {
            let attribute = |name: &str| primitive["attributes"][name].as_u64().map(|a| glb.numbers(a as usize));
            let positions: Vec<Vec3> = attribute("POSITION").ok_or("a mesh has no positions")?.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect();
            let normals: Vec<Vec3> = attribute("NORMAL").map_or_else(|| vec![Vec3::Y; positions.len()], |v| v.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect());
            let uvs: Vec<Vec2> = attribute("TEXCOORD_0").map_or_else(|| vec![Vec2::ZERO; positions.len()], |v| v.chunks(2).map(|c| Vec2::new(c[0], c[1])).collect());
            let skinned = skin.is_some() && attribute("JOINTS_0").is_some() && attribute("WEIGHTS_0").is_some();
            let joints: Vec<[usize; 4]> = attribute("JOINTS_0")
                .map(|v| v.chunks(4).map(|c| std::array::from_fn(|k| to_bone.get(c[k] as usize).copied().unwrap_or(usize::MAX))).collect())
                .unwrap_or_default();
            let weights: Vec<[f32; 4]> = attribute("WEIGHTS_0").map(|v| v.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect()).unwrap_or_default();
            // Each vertex's share in the swinging bones, when the mesh is not carried by one alone.
            let follows: Vec<Vec<(usize, f32)>> = attribute("JOINTS_0")
                .map(|v| v.chunks(4).zip(&weights).map(|(c, w)| (0..4).filter(|&k| w[k] > 0.0).filter_map(|k| Some((to_swing.get(c[k] as usize).copied().flatten()?, w[k]))).collect()).collect())
                .unwrap_or_default();
            let firsts: Vec<Option<usize>> = attribute("JOINTS_0")
                .map(|v| v.chunks(4).zip(&weights).map(|(c, w)| if w[0] > 0.999 { to_swing.get(c[0] as usize).copied().flatten() } else { None }).collect())
                .unwrap_or_default();
            let indices: Vec<u32> = primitive["indices"].as_u64().map(|a| glb.numbers(a as usize).into_iter().map(|v| v as u32).collect()).unwrap_or_else(|| (0..positions.len() as u32).collect());
            let material = primitive["material"].as_u64().unwrap_or(0) as usize;
            let mut loaded = LoadedMesh { name: node_name.clone(), positions, normals, uvs, indices, joints, weights, material, skinned, swing: None, follows };
            let mut firsts = firsts;
            if primitives.len() > 1 {
                // Primitives of one mesh share its vertex list (VRoid's merged body: skin, tops,
                // bottoms, shoes): each becomes a mesh of its own, keeping only its vertices, and is
                // named after its material.
                let material_name = glb.json["materials"][material]["name"].as_str().unwrap_or("").to_string();
                loaded.name = format!("{node_name}/{material_name}");
                firsts = compact(&mut loaded, &firsts);
            }
            loaded.swing = firsts.first().copied().flatten().filter(|k| skinned && firsts.iter().all(|f| *f == Some(*k)));
            if loaded.swing.is_some() || loaded.follows.iter().all(Vec::is_empty) {
                loaded.follows.clear();
            }
            meshes.push(loaded);
        }
    }
    Ok(Loaded { nodes, humanoid, bone_node, meshes, is_vrm0: vrm["specVersion"].is_string() && glb.json["extensions"]["VRMC_vrm"].is_null(), swinging })
}

/// Keep only the vertices `mesh.indices` uses, numbered anew; `firsts` follows them.
fn compact(mesh: &mut LoadedMesh, firsts: &[Option<usize>]) -> Vec<Option<usize>> {
    let mut map = vec![u32::MAX; mesh.positions.len()];
    let mut order = Vec::new();
    for i in mesh.indices.iter_mut() {
        let k = *i as usize;
        if k >= map.len() {
            continue;
        }
        if map[k] == u32::MAX {
            map[k] = order.len() as u32;
            order.push(k);
        }
        *i = map[k];
    }
    fn pick<T: Copy>(v: &[T], order: &[usize]) -> Vec<T> {
        order.iter().filter_map(|&k| v.get(k).copied()).collect()
    }
    mesh.positions = pick(&mesh.positions, &order);
    mesh.normals = pick(&mesh.normals, &order);
    mesh.uvs = pick(&mesh.uvs, &order);
    if !mesh.joints.is_empty() {
        mesh.joints = pick(&mesh.joints, &order);
        mesh.weights = pick(&mesh.weights, &order);
    }
    if !mesh.follows.is_empty() {
        mesh.follows = order.iter().map(|&k| mesh.follows.get(k).cloned().unwrap_or_default()).collect();
    }
    if firsts.is_empty() { Vec::new() } else { order.iter().map(|&k| firsts.get(k).copied().flatten()).collect() }
}
