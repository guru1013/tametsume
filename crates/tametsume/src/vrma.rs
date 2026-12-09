//! The clip as a VRM Animation (`.vrma`, `VRMC_vrm_animation` 1.0), which VRM 1.0 players
//! retarget onto any humanoid. A binary glTF: the T-pose as a node tree, one rotation
//! channel per bone and one translation channel for the hips. VRM 1.0 faces +Z, so
//! everything is turned half round. An expression is a node of its own whose x translation is
//! the weight. Hit times and the weapon stay in `clip.json`.

use crate::compile::{Clip, FPS};
use crate::face::PRESETS;
use crate::skeleton::{helper_turns, vrm_name, Bone, Skeleton, COUNT, HELPERS, NAMES, PARENTS};
use glam::{Quat, Vec3};
use serde_json::{json, Map, Value};

fn turn(v: Vec3) -> Vec3 {
    Vec3::new(-v.x, v.y, -v.z)
}

fn turn_rotation(q: Quat) -> Quat {
    Quat::from_xyzw(-q.x, q.y, -q.z, q.w)
}

/// Append one accessor's floats to the binary chunk and describe it.
fn push(bin: &mut Vec<u8>, views: &mut Vec<Value>, accessors: &mut Vec<Value>, kind: &str, count: usize, data: &[f32]) -> usize {
    let offset = bin.len();
    for v in data {
        bin.extend(v.to_le_bytes());
    }
    views.push(json!({ "buffer": 0, "byteOffset": offset, "byteLength": data.len() * 4 }));
    accessors.push(json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": count, "type": kind }));
    accessors.len() - 1
}

pub fn export(clip: &Clip, skeleton: &Skeleton) -> Vec<u8> {
    let mut nodes = Vec::new();
    let mut bones = Map::new();
    for (i, joint) in NAMES.iter().enumerate() {
        let name = vrm_name(joint, true);
        bones.insert(name.clone(), json!({ "node": i }));
        // `leftHand` names the node `LeftHand`, as Godot's humanoid profile does.
        let node_name = name[..1].to_ascii_uppercase() + &name[1..];
        let place = if PARENTS[i] < 0 { skeleton.rest[i] } else { skeleton.offset(i) };
        let mut node = json!({ "name": node_name, "translation": turn(place).to_array() });
        let children: Vec<usize> = (0..COUNT).filter(|&c| PARENTS[c] == i as i32).collect();
        if !children.is_empty() {
            node["children"] = json!(children);
        }
        nodes.push(node);
    }

    let (mut bin, mut views, mut accessors) = (Vec::new(), Vec::new(), Vec::new());
    let frames = clip.frames.len();
    let times: Vec<f32> = (0..frames).map(|i| i as f32 / FPS as f32).collect();
    let time = push(&mut bin, &mut views, &mut accessors, "SCALAR", frames, &times);
    accessors[time]["min"] = json!([0.0]);
    accessors[time]["max"] = json!([times[frames - 1]]);

    let interpolation = if clip.stepped { "STEP" } else { "LINEAR" };
    let (mut samplers, mut channels) = (Vec::new(), Vec::new());
    let mut channel = |output: usize, node: usize, path: &str| {
        samplers.push(json!({ "input": time, "output": output, "interpolation": interpolation }));
        channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": node, "path": path } }));
    };
    for i in 0..COUNT {
        let mut values = Vec::with_capacity(frames * 4);
        let mut last = Quat::IDENTITY;
        for f in &clip.frames {
            let above = if PARENTS[i] < 0 { Quat::IDENTITY } else { f.rotation[PARENTS[i] as usize] };
            let mut q = turn_rotation((above.inverse() * f.rotation[i]).normalize());
            // Keep to one side of the double cover, for players that interpolate component-wise.
            if q.dot(last) < 0.0 {
                q = -q;
            }
            last = q;
            values.extend(q.to_array());
        }
        let output = push(&mut bin, &mut views, &mut accessors, "VEC4", frames, &values);
        channel(output, i, "rotation");
    }
    let hips = Bone::Hips as usize;
    // The hip helpers: nodes under the thighs, at their joints, not humanoid bones, with a track
    // turning them half way back to the hips. A player that only retargets humanoid bones skips
    // them; one that plays nodes by name drives them.
    for (k, (name, thigh)) in HELPERS.iter().enumerate() {
        let (node, thigh) = (nodes.len(), *thigh as usize);
        nodes.push(json!({ "name": name, "translation": [0.0, 0.0, 0.0] }));
        let children = nodes[thigh].as_object_mut().expect("a node").entry("children").or_insert(json!([]));
        children.as_array_mut().expect("children").push(json!(node));
        let mut values = Vec::with_capacity(frames * 4);
        let mut last = Quat::IDENTITY;
        for f in &clip.frames {
            let mut q = turn_rotation((f.rotation[thigh].inverse() * helper_turns(&f.rotation)[k]).normalize());
            if q.dot(last) < 0.0 {
                q = -q;
            }
            last = q;
            values.extend(q.to_array());
        }
        let output = push(&mut bin, &mut views, &mut accessors, "VEC4", frames, &values);
        channel(output, node, "rotation");
    }
    let values: Vec<f32> = clip.frames.iter().flat_map(|f| turn(f.position[hips]).to_array()).collect();
    let output = push(&mut bin, &mut views, &mut accessors, "VEC3", frames, &values);
    channel(output, hips, "translation");

    let (mut presets, mut custom) = (Map::new(), Map::new());
    let mut roots = vec![hips];
    for (name, weights) in &clip.face {
        let node = nodes.len();
        nodes.push(json!({ "name": name }));
        roots.push(node);
        let kind = if PRESETS.contains(&name.as_str()) { &mut presets } else { &mut custom };
        kind.insert(name.clone(), json!({ "node": node }));
        let values: Vec<f32> = weights.iter().flat_map(|&w| [w, 0.0, 0.0]).collect();
        let output = push(&mut bin, &mut views, &mut accessors, "VEC3", frames, &values);
        channel(output, node, "translation");
    }
    let mut extension = json!({ "specVersion": "1.0", "humanoid": { "humanBones": bones } });
    if !clip.face.is_empty() {
        extension["expressions"] = json!({ "preset": presets, "custom": custom });
    }

    let gltf = json!({
        "asset": { "version": "2.0", "generator": "tametsume" },
        "extensionsUsed": ["VRMC_vrm_animation"],
        "extensions": { "VRMC_vrm_animation": extension },
        "scene": 0,
        "scenes": [{ "nodes": roots }],
        "nodes": nodes,
        "animations": [{ "name": clip.name, "samplers": samplers, "channels": channels }],
        "buffers": [{ "byteLength": bin.len() }],
        "bufferViews": views,
        "accessors": accessors,
    });
    let mut text = gltf.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');

    let mut out = b"glTF".to_vec();
    for word in [2, 12 + 8 + text.len() + 8 + bin.len(), text.len(), 0x4E4F_534A] {
        out.extend((word as u32).to_le_bytes());
    }
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(0x004E_4942u32.to_le_bytes());
    out.extend(bin);
    out
}
