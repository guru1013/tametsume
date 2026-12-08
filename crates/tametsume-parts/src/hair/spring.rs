//! Spring-bone data in the forms engines read: sphere colliders on the body, VRM 0.x
//! `secondaryAnimation`, and the same thing as VRM 1.0 `VRMC_springBone`.

use super::geo::Head;
use super::styles::Chain;
use crate::Wearer;
use glam::Vec3;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The head height the spring settings are written for, in metres.
pub const REFERENCE_HEAD: f32 = 0.225;

fn round(v: f32) -> f32 {
    (v * 1e4).round() / 1e4
}

/// Which group of the data file a chain belongs to.
pub fn group(name: &str) -> &'static str {
    match name.split(['_']).next().unwrap_or("") {
        "bangs" => "bangs",
        "sides" => "sides",
        "back" => "back",
        "ahoge" => "ahoge",
        _ => "tails",
    }
}

/// Spheres on the body: (bone, centre, radius). Each is as large as fits inside the mannequin
/// there, and small enough that the hair at rest does not touch it.
pub fn colliders(wearer: &Wearer, head: &Head, chains: &[Chain]) -> Vec<(&'static str, Vec3, f32)> {
    let joint = |n: &str| wearer.joint(n).unwrap_or(Vec3::ZERO);
    let (neck, headj, chest) = (joint("neck"), joint("head"), joint("chest"));
    let spots = [
        ("head", head.centre),
        ("head", head.centre - Vec3::Y * head.size * 0.28),
        ("neck", (neck + headj) / 2.0),
        ("chest", neck.lerp(chest, 0.35)),
        ("chest", neck.lerp(chest, 0.9)),
        ("leftUpperArm", joint("leftUpperArm").lerp(neck, 0.3)),
        ("rightUpperArm", joint("rightUpperArm").lerp(neck, 0.3)),
    ];
    spots
        .into_iter()
        .map(|(bone, at)| {
            let fit = (-wearer.distance(at) + 0.012).clamp(0.02, 0.25);
            // Hair rests on the body: a sphere may not swallow a joint (and its hit radius) at rest.
            let free = chains.iter().flat_map(|c| c.joints.iter().map(move |&p| head.world(p).distance(at) - c.radius * head.size - 0.004)).fold(f32::MAX, f32::min);
            (bone, at, fit.min(free).max(0.02))
        })
        .collect()
}

/// Everything `meta` carries about springs, besides the chains and the vertices that follow them.
pub fn describe(wearer: &Wearer, head: &Head, chains: &[Chain], groups: &BTreeMap<&'static str, [f32; 3]>) -> (Value, Value, Value) {
    let spheres = colliders(wearer, head, chains);
    let scale = head.size / REFERENCE_HEAD;
    let rest = |bone: &str| wearer.joint(bone).unwrap_or(Vec3::ZERO);
    let collider_json: Vec<Value> = spheres
        .iter()
        .map(|&(bone, at, radius)| json!({ "bone": bone, "offset": (at - rest(bone)).to_array().map(round), "radius": round(radius) }))
        .collect();

    let node = |c: &Chain, j: usize| format!("hair_{}_{j}", c.name);
    let mut names: Vec<&'static str> = chains.iter().map(|c| group(&c.name)).collect();
    names.sort_unstable();
    names.dedup();

    // VRM 0.x: one bone group per group of the data file, the roots of its chains as bones.
    let mut bone_groups = Vec::new();
    let mut vrm1_springs = Vec::new();
    let mut joints_out = Vec::new();
    for name in &names {
        let members: Vec<&Chain> = chains.iter().filter(|c| group(&c.name) == *name).collect();
        let [stiffness, drag, gravity] = groups[name];
        let hit = members.iter().map(|c| c.radius * head.size).fold(0.0, f32::max);
        bone_groups.push(json!({
            "comment": format!("hair {name}"),
            "stiffiness": stiffness,
            "gravityPower": round(gravity * scale),
            "gravityDir": { "x": 0.0, "y": -1.0, "z": 0.0 },
            "dragForce": drag,
            "center": -1,
            "hitRadius": round(hit),
            "bones": members.iter().map(|c| node(c, 0)).collect::<Vec<_>>(),
            "colliderGroups": (0..spheres.len()).collect::<Vec<_>>(),
        }));
        for c in members {
            let joints: Vec<Value> = (0..c.joints.len())
                .map(|j| json!({ "node": node(c, j), "hitRadius": round(c.radius * head.size), "stiffness": stiffness, "gravityPower": round(gravity * scale), "gravityDir": [0.0, -1.0, 0.0], "dragForce": drag }))
                .collect();
            vrm1_springs.push(json!({ "name": c.name, "joints": joints, "colliderGroups": (0..spheres.len()).collect::<Vec<_>>() }));
            for (j, p) in c.joints.iter().enumerate() {
                let world = head.world(*p);
                let parent = if j == 0 { "head".to_string() } else { node(c, j - 1) };
                joints_out.push(json!({ "node": node(c, j), "parent": parent, "position": world.to_array().map(round) }));
            }
        }
    }
    let vrm0 = json!({
        "secondaryAnimation": {
            "boneGroups": bone_groups,
            "colliderGroups": spheres.iter().map(|&(bone, at, radius)| json!({
                "node": bone,
                "colliders": [{ "offset": { "x": round((at - rest(bone)).x), "y": round((at - rest(bone)).y), "z": round((at - rest(bone)).z) }, "radius": round(radius) }],
            })).collect::<Vec<_>>(),
        },
        "nodes": joints_out,
        "how": "The hair has its own joint nodes, `hair_<chain>_<n>`, each the child of the one before it; joint 0 is a child of the head bone. Positions are in the model's rest pose (T-pose), the way the glb is written. Add them as child nodes of `head` and list the roots (`bones`) in boneGroups; node names stand for node indices. `stiffiness` is the VRM 0.x spelling.",
        "scale": round(scale),
    });
    let vrm1 = json!({
        "VRMC_springBone": {
            "specVersion": "1.0",
            "colliders": spheres.iter().map(|&(bone, at, radius)| json!({ "node": bone, "shape": { "sphere": { "offset": (at - rest(bone)).to_array().map(round), "radius": round(radius) } } })).collect::<Vec<_>>(),
            "colliderGroups": [{ "name": "body", "colliders": (0..spheres.len()).collect::<Vec<_>>() }],
            "springs": vrm1_springs,
        },
        "mapping": "From VRM 0.x: every boneGroup becomes one spring per chain. The listed root bone and all its descendants, root first, become `joints` and each joint takes the group's stiffiness as `stiffness`, gravityPower, gravityDir, dragForce and hitRadius. All colliderGroups of the group become the spring's `colliderGroups`; each 0.x collider group (a bone and its spheres) becomes one `colliders` entry per sphere plus a 1.0 collider group. `center` is -1 in 0.x and is omitted in 1.0. The last joint of a 1.0 chain has no child, so the runtime gives it a short virtual tail. The 0.x gravityPower is already multiplied by `scale` (head height over 0.225 m): a small body and a tall one then sway alike.",
    });
    (json!(collider_json), vrm0, vrm1)
}
