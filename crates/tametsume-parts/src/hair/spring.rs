//! Spring-bone data in the forms engines read: capsule colliders on the body (spheres for VRM 0.x), VRM 0.x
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

/// A capsule on a bone, in the rest pose: the segment `a`-`b` and the radius round it.
#[derive(Clone, Copy, Debug)]
pub struct Capsule {
    pub bone: &'static str,
    pub a: Vec3,
    pub b: Vec3,
    pub r: f32,
}

/// How far a collider stands off the skin, so hair rests on it and not in it, metres.
pub const HAIR_OFFSET: f32 = 0.005;

/// From the hanging arm's axis to its inner skin, metres: a slender forearm's radius.
const ARM_INNER: f32 = 0.035;

/// How far from `from` (inside the body) along `dir` the skin is: marched out, then bisected.
fn reach(wearer: &Wearer, from: Vec3, dir: Vec3) -> f32 {
    if wearer.distance(from) >= 0.0 {
        return 0.0;
    }
    let mut at = 0.0;
    while at < 0.4 && wearer.distance(from + dir * (at + 0.004)) < 0.0 {
        at += 0.004;
    }
    let (mut lo, mut hi) = (at, at + 0.004);
    for _ in 0..10 {
        let mid = (lo + hi) / 2.0;
        if wearer.distance(from + dir * mid) < 0.0 { lo = mid } else { hi = mid }
    }
    lo
}

/// The capsules that follow the mannequin's own surface: measured from the body, not guessed.
/// A round part (head, neck, an arm) takes the distance from its axis to the skin all
/// round, halfway between its mean and its widest; the trunk is a stack of capsules across the body, each as deep as the body there
/// and as wide as the body is, the shoulders included. Every one stands `HAIR_OFFSET` off.
pub fn colliders(wearer: &Wearer, head: &Head) -> Vec<Capsule> {
    let joint = |n: &str| wearer.joint(n).unwrap_or(Vec3::ZERO);
    let round_part = |bone: &'static str, a: Vec3, b: Vec3, cap: f32| {
        let axis = (b - a).normalize_or(Vec3::Y);
        let u = axis.any_orthonormal_vector();
        let w = axis.cross(u);
        let (mut sum, mut most) = (0.0, 0.0f32);
        let mut n = 0;
        for t in [0.15, 0.5, 0.85] {
            let c = a.lerp(b, t);
            for k in 0..12 {
                let q = std::f32::consts::TAU * k as f32 / 12.0;
                let r = reach(wearer, c, u * q.cos() + w * q.sin());
                // A ray that runs on into the trunk is not this part's own skin.
                let r = r.min(cap);
                if r > 0.0 {
                    sum += r;
                    most = most.max(r);
                    n += 1;
                }
            }
        }
        Capsule { bone, a, b, r: (sum / n.max(1) as f32 + most) / 2.0 + HAIR_OFFSET }
    };
    let (neck, headj, chest) = (joint("neck"), joint("head"), joint("chest"));
    let mut out = vec![
        round_part("head", head.centre - Vec3::Y * head.size * 0.08, head.centre + Vec3::Y * head.size * 0.08, head.size),
        round_part("head", head.centre - Vec3::Y * head.size * 0.3, head.centre - Vec3::Y * head.size * 0.3, head.size),
        round_part("neck", neck, headj, 0.08),
    ];
    // The trunk, a slice at a time: deep from the back to the chest, wide to the shoulder.
    // No wider than the shoulder joint up top; lower down, no wider than where the hanging arm's
    // inner side is, so a body with hips wider than its shoulders gets its hips covered.
    let shoulder = joint("leftUpperArm").x.abs() + 0.01;
    let arm = [joint("leftUpperArm"), joint("leftLowerArm"), joint("leftHand")];
    let arm_inner = |y: f32| {
        let x = arm.windows(2).find(|s| y <= s[0].y && y >= s[1].y).map(|s| s[0].x.abs() + (s[1].x.abs() - s[0].x.abs()) * (s[0].y - y) / (s[0].y - s[1].y).max(1e-4));
        x.map_or(shoulder, |x| (x - ARM_INNER).max(shoulder))
    };
    for k in 0..11 {
        let y = neck.y - 0.02 - 0.04 * k as f32;
        // Front and back of the body here, at the middle and a little to each side (the chest
        // is two bumps): the slice takes the widest.
        let depth = |dir: Vec3| [0.0f32, -0.05, 0.05].iter().map(|&x| reach(wearer, Vec3::new(x, y, chest.z), dir)).fold(0.0, f32::max);
        let (front, back) = (depth(Vec3::Z), depth(Vec3::NEG_Z));
        if front + back <= 0.0 {
            continue;
        }
        let r = (front + back) / 2.0;
        let z = chest.z + (front - back) / 2.0;
        let across = Vec3::new(0.0, y, z);
        let wide = reach(wearer, across, Vec3::X).min(reach(wearer, across, Vec3::NEG_X)).min(arm_inner(y));
        let half = (wide - r).max(0.0);
        out.push(Capsule { bone: "chest", a: Vec3::new(-half, y, z), b: Vec3::new(half, y, z), r: r + HAIR_OFFSET });
    }
    for (bone, elbow) in [("leftUpperArm", "leftLowerArm"), ("rightUpperArm", "rightLowerArm")] {
        let (top, low) = (joint(bone), joint(elbow));
        out.push(round_part(bone, top, top.lerp(low, 0.8), 0.07));
    }
    // The forearms and hands: a blade swung past the head carries them through the hair.
    for (side, upper, lower, hand) in [("left", "leftLowerArm", "leftLowerArm", "leftHand"), ("right", "rightLowerArm", "rightLowerArm", "rightHand")] {
        let (elbow, wrist) = (joint(lower), joint(hand));
        let _ = (side, upper);
        out.push(round_part(lower, elbow, elbow.lerp(wrist, 0.9), 0.05));
    }
    out
}

/// Everything `meta` carries about springs, besides the chains and the vertices that follow them.
pub fn describe(wearer: &Wearer, head: &Head, chains: &[Chain], groups: &BTreeMap<&'static str, [f32; 3]>) -> (Value, Value, Value) {
    let capsules = colliders(wearer, head);
    let scale = head.size / REFERENCE_HEAD;
    let rest = |bone: &str| wearer.joint(bone).unwrap_or(Vec3::ZERO);
    let collider_json: Vec<Value> = capsules
        .iter()
        .map(|c| json!({ "bone": c.bone, "offset": (c.a - rest(c.bone)).to_array().map(round), "tail": (c.b - rest(c.bone)).to_array().map(round), "radius": round(c.r) }))
        .collect();
    // VRM 0.x has spheres only: a capsule is a row of them, a radius apart.
    let balls: Vec<(&str, Vec3, f32)> = capsules
        .iter()
        .flat_map(|c| {
            let n = ((c.a.distance(c.b) / (c.r * 0.8)).ceil() as usize).max(1);
            (0..=n).map(move |i| (c.bone, c.a.lerp(c.b, i as f32 / n as f32), c.r)).collect::<Vec<_>>()
        })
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
            "colliderGroups": (0..balls.len()).collect::<Vec<_>>(),
        }));
        for c in members {
            let joints: Vec<Value> = (0..c.joints.len())
                .map(|j| json!({ "node": node(c, j), "hitRadius": round(c.radius * head.size), "stiffness": stiffness, "gravityPower": round(gravity * scale), "gravityDir": [0.0, -1.0, 0.0], "dragForce": drag }))
                .collect();
            vrm1_springs.push(json!({ "name": c.name, "joints": joints, "colliderGroups": [0] }));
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
            "colliderGroups": balls.iter().map(|&(bone, at, radius)| json!({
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
            "colliders": capsules.iter().map(|c| json!({ "node": c.bone, "shape": { "capsule": { "offset": (c.a - rest(c.bone)).to_array().map(round), "radius": round(c.r), "tail": (c.b - rest(c.bone)).to_array().map(round) } } })).collect::<Vec<_>>(),
            "colliderGroups": [{ "name": "body", "colliders": (0..capsules.len()).collect::<Vec<_>>() }],
            "springs": vrm1_springs,
        },
        "mapping": "From VRM 0.x: every boneGroup becomes one spring per chain. The listed root bone and all its descendants, root first, become `joints` and each joint takes the group's stiffiness as `stiffness`, gravityPower, gravityDir, dragForce and hitRadius. All colliderGroups of the group become the spring's `colliderGroups`; the 0.x spheres are a capsule written as a row of spheres; 1.0 carries the capsules themselves (`shape.capsule`: offset, tail, radius), one collider group `body` holding all of them. `center` is -1 in 0.x and is omitted in 1.0. The last joint of a 1.0 chain has no child, so the runtime gives it a short virtual tail. The 0.x gravityPower is already multiplied by `scale` (head height over 0.225 m): a small body and a tall one then sway alike.",
    });
    (json!(collider_json), vrm0, vrm1)
}
