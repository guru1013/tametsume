//! Changes to a `[base]` avatar's body after the face: bone lengths (`[proportions]`) and
//! clothes taken from another file (`[base] outfit`).
//!
//! Both work the same way. Every node gets a map from where it stands at rest to where it goes:
//! a new place for the joint, and a stretch along the bone it starts (or, for the head, a scale
//! of everything below it). Skinned vertices go where their joints' maps, blended by the file's
//! own weights, take them, so a limb stretches along its length and the joints stay joined.

use crate::base;
use crate::glb::Glb;
use crate::registry::Character;
use crate::reverse::{self, Version};
use glam::{Mat3, Mat4, Vec3, vec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const KEYS: &[&str] =
    &["proportions.leg", "proportions.torso", "proportions.arm", "proportions.shoulder", "proportions.hip", "proportions.head"];

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

/// Where a node's rest neighbourhood goes: `x` to `to + linear * (x - from)`.
#[derive(Clone, Copy)]
struct Map {
    from: Vec3,
    to: Vec3,
    linear: Mat3,
}

impl Map {
    fn at(&self, x: Vec3) -> Vec3 {
        self.to + self.linear * (x - self.from)
    }
}

fn stretch(axis: Vec3, k: f32) -> Mat3 {
    let a = axis.normalize_or_zero();
    Mat3::IDENTITY + Mat3::from_cols(a * a.x, a * a.y, a * a.z) * (k - 1.0)
}

fn parents(glb: &Glb) -> Vec<Option<usize>> {
    let mut out = vec![None; glb.list("nodes").len()];
    for (i, node) in glb.list("nodes").iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(slot) = out.get_mut(int(child)) {
                *slot = Some(i);
            }
        }
    }
    out
}

/// Nodes with every parent before its children.
fn order(parents: &[Option<usize>]) -> Vec<usize> {
    let depth = |mut i: usize| {
        let mut d = 0;
        while let Some(p) = parents[i] {
            i = p;
            d += 1;
            if d > parents.len() {
                break;
            }
        }
        d
    };
    let mut list: Vec<usize> = (0..parents.len()).collect();
    list.sort_by_key(|&i| depth(i));
    list
}

/// The bones that each control stretches: bone and the joint its length runs to.
const CHAINS: &[(&str, &str, &str)] = &[
    ("leg", "leftUpperLeg", "leftLowerLeg"),
    ("leg", "leftLowerLeg", "leftFoot"),
    ("leg", "rightUpperLeg", "rightLowerLeg"),
    ("leg", "rightLowerLeg", "rightFoot"),
    ("torso", "spine", "chest"),
    ("torso", "chest", "upperChest"),
    ("torso", "upperChest", "neck"),
    ("arm", "leftUpperArm", "leftLowerArm"),
    ("arm", "leftLowerArm", "leftHand"),
    ("arm", "rightUpperArm", "rightLowerArm"),
    ("arm", "rightLowerArm", "rightHand"),
    ("shoulder", "leftShoulder", "leftUpperArm"),
    ("shoulder", "rightShoulder", "rightUpperArm"),
];

pub struct Factors {
    pub leg: f32,
    pub torso: f32,
    pub arm: f32,
    pub shoulder: f32,
    pub hip: f32,
    pub head: f32,
}

impl Factors {
    pub fn of(c: &Character) -> Factors {
        Factors {
            leg: c.num("proportions.leg"),
            torso: c.num("proportions.torso"),
            arm: c.num("proportions.arm"),
            shoulder: c.num("proportions.shoulder"),
            hip: c.num("proportions.hip"),
            head: c.num("proportions.head"),
        }
    }
    fn get(&self, name: &str) -> f32 {
        match name {
            "leg" => self.leg,
            "torso" => self.torso,
            "arm" => self.arm,
            "shoulder" => self.shoulder,
            "hip" => self.hip,
            _ => self.head,
        }
    }
    fn plain(&self) -> bool {
        [self.leg, self.torso, self.arm, self.shoulder, self.hip, self.head].iter().all(|v| (v - 1.0).abs() < 1e-6)
    }
}

/// Move every skinned vertex (and morph target, and normal) of `glb` by its joints' maps.
/// `maps` is by node; nodes without one stay.
fn skin(glb: &mut Glb, maps: &HashMap<usize, Map>, only: Option<usize>) {
    let mut done = HashSet::new();
    let holders: Vec<(usize, Option<usize>, usize)> = glb
        .list("nodes")
        .iter()
        .enumerate()
        .filter(|(n, _)| only.is_none_or(|o| o == *n))
        .filter_map(|(n, node)| Some((node["mesh"].as_u64()? as usize, node["skin"].as_u64().map(|s| s as usize), n)))
        .collect();
    for (mesh, skin, holder) in holders {
        let joints: Vec<usize> = match skin {
            Some(s) => glb.json["skins"][s]["joints"].as_array().into_iter().flatten().map(int).collect(),
            None => Vec::new(),
        };
        let prims: Vec<Value> = glb.json["meshes"][mesh]["primitives"].as_array().cloned().unwrap_or_default();
        for p in prims {
            let a = &p["attributes"];
            let position = int(&a["POSITION"]);
            if !done.insert(position) {
                continue;
            }
            let count = glb.count(position);
            // Each vertex's blended map, as (offset, linear) so targets and normals follow.
            let blend: Vec<(Vec3, Mat3)> = if joints.is_empty() || a["JOINTS_0"].is_null() {
                let m = maps.get(&holder).copied();
                vec![m.map_or((Vec3::ZERO, Mat3::IDENTITY), |m| (m.to - m.linear * m.from, m.linear)); count]
            } else {
                let scale = match glb.json["accessors"][int(&a["WEIGHTS_0"])]["componentType"].as_u64() {
                    Some(5121) => 1.0 / 255.0,
                    Some(5123) => 1.0 / 65535.0,
                    _ => 1.0,
                };
                let (js, ws) = (glb.numbers(int(&a["JOINTS_0"])), glb.numbers(int(&a["WEIGHTS_0"])));
                (0..count)
                    .map(|v| {
                        let (mut offset, mut linear, mut total) = (Vec3::ZERO, Mat3::ZERO, 0.0);
                        for k in 0..4 {
                            let w = ws[v * 4 + k] * scale;
                            if w <= 0.0 {
                                continue;
                            }
                            let node = joints.get(js[v * 4 + k] as usize).copied();
                            let (o, l) = node.and_then(|n| maps.get(&n)).map_or((Vec3::ZERO, Mat3::IDENTITY), |m| (m.to - m.linear * m.from, m.linear));
                            offset += o * w;
                            linear += l * w;
                            total += w;
                        }
                        if total <= 0.0 { (Vec3::ZERO, Mat3::IDENTITY) } else { (offset / total, linear * (1.0 / total)) }
                    })
                    .collect()
            };
            let moved: Vec<f32> = glb.numbers(position).chunks(3).zip(&blend).flat_map(|(c, (o, l))| (*o + *l * vec3(c[0], c[1], c[2])).to_array()).collect();
            glb.set_floats(position, &moved);
            if let Some(normal) = a["NORMAL"].as_u64().map(|n| n as usize)
                && done.insert(normal)
            {
                let turned: Vec<f32> = glb
                    .numbers(normal)
                    .chunks(3)
                    .zip(&blend)
                    .flat_map(|(c, (_, l))| (l.inverse().transpose() * vec3(c[0], c[1], c[2])).normalize_or(vec3(c[0], c[1], c[2])).to_array())
                    .collect();
                glb.set_floats(normal, &turned);
            }
            for t in p["targets"].as_array().into_iter().flatten() {
                let Some(target) = t["POSITION"].as_u64().map(|n| n as usize) else { continue };
                if !done.insert(target) {
                    continue;
                }
                let deltas: Vec<f32> = glb.numbers(target).chunks(3).zip(&blend).flat_map(|(c, (_, l))| (*l * vec3(c[0], c[1], c[2])).to_array()).collect();
                glb.set_floats(target, &deltas);
            }
        }
    }
}

/// Put nodes at new world places (their rotations kept), and the bind matrices with them.
fn place_nodes(glb: &mut Glb, places: &[Vec3]) {
    let parents = parents(glb);
    let worlds = reverse::worlds(glb);
    let old: Vec<Vec3> = worlds.iter().map(|m| m.w_axis.truncate()).collect();
    for i in 0..places.len() {
        let local = match parents[i] {
            Some(p) => worlds[p].inverse().transform_vector3(places[i] - places[p]),
            None => places[i],
        };
        if (places[i] - old[i]).length() > 0.0 {
            glb.json["nodes"][i]["translation"] = json!(local.to_array());
        } else if let Some(p) = parents[i]
            && (places[p] - old[p]).length() > 0.0
        {
            glb.json["nodes"][i]["translation"] = json!(local.to_array());
        }
    }
    let skins: Vec<(Vec<usize>, usize)> = glb
        .list("skins")
        .iter()
        .filter_map(|s| Some((s["joints"].as_array()?.iter().map(int).collect(), s["inverseBindMatrices"].as_u64()? as usize)))
        .collect();
    let mut done = HashSet::new();
    for (joints, accessor) in skins {
        if !done.insert(accessor) {
            continue;
        }
        let mut matrices = glb.numbers(accessor);
        for (k, joint) in joints.iter().enumerate() {
            let d = places[*joint] - old[*joint];
            if d == Vec3::ZERO {
                continue;
            }
            let m = Mat4::from_cols_slice(&matrices[k * 16..k * 16 + 16]) * Mat4::from_translation(-d);
            matrices[k * 16..k * 16 + 16].copy_from_slice(&m.to_cols_array());
        }
        glb.set_floats(accessor, &matrices);
    }
}

/// Stretch the avatar's bones as `f` says and move its mesh with them, feet kept on the floor.
pub fn proportion(glb: &mut Glb, f: &Factors) -> Value {
    if f.plain() {
        return Value::Null;
    }
    let bones = reverse::humanoid(glb, Version::Zero);
    let parents = parents(glb);
    let old: Vec<Vec3> = reverse::worlds(glb).iter().map(|m| m.w_axis.truncate()).collect();
    let mut own = vec![Mat3::IDENTITY; old.len()];
    let mut uniform = vec![1.0f32; old.len()];
    let mut applied = Vec::new();
    for (control, bone, end) in CHAINS {
        let (Some(&b), Some(&e)) = (bones.get(*bone), bones.get(*end).or_else(|| if *end == "upperChest" { bones.get("neck") } else { None })) else { continue };
        own[b] = stretch(old[e] - old[b], f.get(control));
        applied.push(*bone);
    }
    if let Some(&hips) = bones.get("hips") {
        own[hips] = Mat3::from_diagonal(vec3(f.hip, 1.0, 1.0));
    }
    if let Some(&head) = bones.get("head") {
        uniform[head] = f.head;
    }
    let mut maps: HashMap<usize, Map> = HashMap::new();
    let mut scale = vec![1.0f32; old.len()];
    for i in order(&parents) {
        let (to, s) = match parents[i] {
            Some(p) => (maps[&p].at(old[i]), scale[p] * uniform[i]),
            None => (old[i], uniform[i]),
        };
        scale[i] = s;
        maps.insert(i, Map { from: old[i], to, linear: own[i] * s });
    }
    // Feet back on the floor.
    let feet: Vec<usize> = ["leftFoot", "rightFoot"].iter().filter_map(|b| bones.get(*b).copied()).collect();
    let lift = if feet.is_empty() { 0.0 } else { feet.iter().map(|&n| old[n].y - maps[&n].to.y).sum::<f32>() / feet.len() as f32 };
    for m in maps.values_mut() {
        m.to.y += lift;
    }
    skin(glb, &maps, None);
    let places: Vec<Vec3> = (0..old.len()).map(|i| maps[&i].to).collect();
    place_nodes(glb, &places);
    let at = |b: &str| bones.get(b).map(|&n| crate::thousandths(places[n].y));
    json!({ "bones_stretched": applied.len(), "lift_m": crate::thousandths(lift), "hips_height_m": at("hips"), "head_height_m": at("head") })
}

/// Take the clothes of `from` (every `CLOTH` material) into `to`, whose own are removed: meshes,
/// materials and weights, with the bones only `from` has (skirt and coat bones) and their
/// springs. Vertices are carried from `from`'s skeleton onto `to`'s.
pub fn dress(to: &mut Glb, from: &Glb) -> Result<Value, String> {
    if base::licence(to) != base::licence(from) {
        return Err("the two files carry different licence terms; the result could not state one honestly".into());
    }
    let version = reverse::Version::of(from).ok_or("the outfit file is not a VRM")?;
    reverse::derivatives(from, version)?;
    let cloth = |glb: &Glb, p: &Value| glb.json["materials"][int(&p["material"])]["name"].as_str().is_some_and(|n| n.contains("CLOTH"));
    // Holders of the clothes in `from`.
    let holders: Vec<usize> = from
        .list("nodes")
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n["skin"].is_u64()
                && n["mesh"].as_u64().is_some_and(|m| from.json["meshes"][m as usize]["primitives"].as_array().into_iter().flatten().any(|p| cloth(from, p)))
        })
        .map(|(i, _)| i)
        .collect();
    if holders.is_empty() {
        return Err("the outfit file has no CLOTH material".into());
    }
    // The base's own clothes go.
    let theirs: Vec<Value> = to.list("meshes").to_vec();
    for (m, mesh) in theirs.iter().enumerate() {
        let kept: Vec<Value> = mesh["primitives"].as_array().into_iter().flatten().filter(|p| !cloth(to, p)).cloned().collect();
        to.json["meshes"][m]["primitives"] = kept.into();
    }

    let lift = sole(to, from);
    let skin_carried = body_paint(to, from);
    let (from_parents, from_old) = (parents(from), reverse::worlds(from).iter().map(|m| m.w_axis.truncate()).collect::<Vec<_>>());
    let to_old: Vec<Vec3> = reverse::worlds(to).iter().map(|m| m.w_axis.truncate()).collect();
    let (fb, tb) = (reverse::humanoid(from, version), reverse::humanoid(to, Version::Zero));
    // `from` node to `to` node, by humanoid bone and then by name.
    let mut map: HashMap<usize, usize> = HashMap::new();
    for (bone, &n) in &fb {
        if let Some(&m) = tb.get(bone) {
            map.insert(n, m);
        }
    }
    let used: HashSet<usize> = holders
        .iter()
        .flat_map(|&h| from.json["skins"][int(&from.json["nodes"][h]["skin"])]["joints"].as_array().into_iter().flatten().map(int))
        .collect();
    // Other skeleton bones by name; clothing bones are always the outfit's own.
    for &j in &used {
        let name = from.json["nodes"][j]["name"].as_str().unwrap_or("");
        if !map.contains_key(&j)
            && name.starts_with("J_Bip")
            && let Some(i) = base::named(to, name)
        {
            map.insert(j, i);
        }
    }
    // The nodes above the hips (`Root` and the like) are the skeleton's too.
    let mut above = fb.get("hips").and_then(|&h| from_parents[h]);
    while let Some(a) = above {
        let name = from.json["nodes"][a]["name"].as_str().unwrap_or("\u{0}");
        let found = base::named(to, name).or_else(|| tb.get("hips").and_then(|&h| parents(to)[h]));
        if let Some(i) = found
            && !map.contains_key(&a)
        {
            map.insert(a, i);
        }
        above = from_parents[a];
    }
    // Each `from` joint's map onto `to`: humanoid bones stretch to `to`'s lengths.
    let mut maps: HashMap<usize, Map> = HashMap::new();
    let child_of: BTreeMap<&str, &str> = CHAINS.iter().map(|(_, b, e)| (*b, *e)).collect();
    for i in order(&from_parents) {
        let m = if let Some(&t) = map.get(&i) {
            let bone = fb.iter().find(|(_, n)| **n == i).map(|(b, _)| b.as_str());
            let linear = bone
                .and_then(|b| child_of.get(b))
                .and_then(|e| Some((fb.get(*e)?, tb.get(*e)?)))
                .map_or(Mat3::IDENTITY, |(&fe, &te)| {
                    let (a, b) = (from_old[fe] - from_old[i], to_old[te] - to_old[t]);
                    stretch(a, b.length() / a.length().max(1e-5))
                });
            Map { from: from_old[i], to: to_old[t], linear }
        } else {
            let to = from_parents[i].map_or(from_old[i], |p| maps[&p].at(from_old[i]));
            Map { from: from_old[i], to, linear: Mat3::IDENTITY }
        };
        maps.insert(i, m);
    }

    // Bones only `from` has: copied under the joint they hang from, at their carried places.
    let mut copied: HashMap<usize, usize> = map.clone();
    let mut new_bones = 0;
    for &j in &used {
        if copied.contains_key(&j) {
            continue;
        }
        let mut top = j;
        while let Some(p) = from_parents[top] {
            if copied.contains_key(&p) {
                break;
            }
            top = p;
        }
        let parent = from_parents[top].ok_or_else(|| {
            format!("the clothing bone `{}` hangs from nothing the base has", from.json["nodes"][top]["name"].as_str().unwrap_or("?"))
        })?;
        let before = copied.len();
        let anchor = copied[&parent];
        let node = base::copy_node(to, from, top, &mut copied);
        new_bones += copied.len() - before;
        base::add_child(to, anchor, node);
        // Every copied node's place from the carried positions.
        let copies: Vec<(usize, usize)> = copied.iter().filter(|(f, _)| !map.contains_key(f)).map(|(f, t)| (*f, *t)).collect();
        for (f, t) in copies {
            let p = from_parents[f].expect("copied below a parent");
            let parent_place = if map.contains_key(&p) { to_old[copied[&p]] } else { maps[&p].to };
            to.json["nodes"][t]["translation"] = json!((maps[&f].to - parent_place).to_array());
            to.json["nodes"][t].as_object_mut().expect("node").remove("rotation");
        }
    }

    let mut accessors = HashMap::new();
    let (mut textures, mut materials) = (HashMap::new(), HashMap::new());
    let mut primitives = 0;
    for &h in &holders {
        let skin_index = int(&from.json["nodes"][h]["skin"]);
        let joints: Vec<usize> = from.json["skins"][skin_index]["joints"].as_array().into_iter().flatten().map(int).collect();
        let new_joints: Vec<usize> = joints.iter().map(|j| copied[j]).collect();
        let world = reverse::worlds(to);
        let matrices: Vec<u8> = new_joints.iter().flat_map(|&j| world[j].inverse().to_cols_array()).flat_map(f32::to_le_bytes).collect();
        let view = to.add_view(matrices, None);
        let ibm = to.push("accessors", json!({ "bufferView": view, "componentType": 5126, "count": new_joints.len(), "type": "MAT4" }));
        let new_skin = to.push("skins", json!({ "joints": new_joints, "inverseBindMatrices": ibm }));
        let mut mesh = from.json["meshes"][int(&from.json["nodes"][h]["mesh"])].clone();
        let mut kept = Vec::new();
        for p in mesh["primitives"].as_array().into_iter().flatten().filter(|p| cloth(from, p)) {
            let mut p = p.clone();
            if let Some(map) = p.as_object_mut() {
                map.remove("targets");
            }
            for (_, a) in p["attributes"].as_object_mut().expect("attributes").iter_mut() {
                *a = base::copy_accessor(to, from, int(a), &mut accessors).into();
            }
            p["indices"] = base::copy_accessor(to, from, int(&p["indices"]), &mut accessors).into();
            let material = int(&p["material"]);
            p["material"] = (*materials.entry(material).or_insert_with(|| base::copy_material(to, from, material, &mut textures))).into();
            kept.push(p);
            primitives += 1;
        }
        mesh["primitives"] = kept.into();
        if let Some(m) = mesh.as_object_mut() {
            m.remove("extras");
            m.remove("weights");
        }
        let new_mesh = to.push("meshes", mesh);
        let mut node = from.json["nodes"][h].clone();
        node["mesh"] = new_mesh.into();
        node["skin"] = new_skin.into();
        if let Some(n) = node.as_object_mut() {
            n.remove("children");
        }
        let node = to.push("nodes", node);
        to.json["scenes"][0]["nodes"].as_array_mut().ok_or("no scene")?.push(node.into());
        // Carry the copied vertices from `from`'s skeleton onto `to`'s, by `from`'s joints.
        let by_new: HashMap<usize, Map> = joints.iter().map(|&j| (copied[&j], maps[&j])).collect();
        skin(to, &by_new, Some(node));
    }

    // Springs that swing copied bones, with the colliders they use, matched by name.
    let secondary = &from.json["extensions"]["VRM"]["secondaryAnimation"];
    let mut collider_map: HashMap<usize, usize> = HashMap::new();
    let mut springs = 0;
    for group in secondary["boneGroups"].as_array().into_iter().flatten() {
        let roots: Vec<usize> = group["bones"].as_array().into_iter().flatten().map(int).collect();
        if roots.is_empty() || !roots.iter().all(|b| copied.contains_key(b) && !map.contains_key(b)) {
            continue;
        }
        let mut group = group.clone();
        group["bones"] = roots.iter().map(|b| copied[b]).collect::<Vec<_>>().into();
        let mut list = Vec::new();
        for c in group["colliderGroups"].as_array().into_iter().flatten().map(int).collect::<Vec<_>>() {
            if let Some(i) = collider_map.get(&c) {
                list.push(*i);
                continue;
            }
            let mut value = secondary["colliderGroups"][c].clone();
            let Some(at) = base::named(to, from.json["nodes"][int(&value["node"])]["name"].as_str().unwrap_or("\u{0}")) else { continue };
            value["node"] = at.into();
            let groups = &mut to.json["extensions"]["VRM"]["secondaryAnimation"]["colliderGroups"];
            if !groups.is_array() {
                *groups = json!([]);
            }
            let groups = groups.as_array_mut().expect("array");
            groups.push(value);
            collider_map.insert(c, groups.len() - 1);
            list.push(groups.len() - 1);
        }
        group["colliderGroups"] = list.into();
        let groups = &mut to.json["extensions"]["VRM"]["secondaryAnimation"]["boneGroups"];
        if !groups.is_array() {
            *groups = json!([]);
        }
        groups.as_array_mut().expect("array").push(group);
        springs += 1;
    }
    let shod = from.list("materials").iter().any(|m| m["name"].as_str().is_some_and(|n| n.contains("Shoes") && n.contains("CLOTH")));
    let feet_hidden = if shod { hide_feet(to) } else { 0 };
    base::remove_empty_meshes(to);
    Ok(json!({
        "foot_triangles_hidden": feet_hidden,
        "primitives": primitives,
        "new_bones": new_bones,
        "spring_groups": springs,
        "sole_lift_m": crate::thousandths(lift),
        "body_paint_carried": skin_carried,
    }))
}

/// VRoid stands the whole skeleton on the shoes' soles. Lift `to` to stand on `from`'s, so the
/// carried shoes meet the floor; returns the lift in metres.
fn sole(to: &mut Glb, from: &Glb) -> f32 {
    let height = |glb: &Glb, version| {
        let bones = reverse::humanoid(glb, version);
        let worlds = reverse::worlds(glb);
        let feet: Vec<f32> = ["leftFoot", "rightFoot"].iter().filter_map(|b| bones.get(*b)).map(|&n| worlds[n].w_axis.y).collect();
        (!feet.is_empty()).then(|| feet.iter().sum::<f32>() / feet.len() as f32)
    };
    let (Some(a), Some(b)) = (height(from, Version::of(from).unwrap_or(Version::Zero)), height(to, Version::Zero)) else { return 0.0 };
    let lift = a - b;
    if lift.abs() < 1e-4 {
        return 0.0;
    }
    let old: Vec<Vec3> = reverse::worlds(to).iter().map(|m| m.w_axis.truncate()).collect();
    let maps: HashMap<usize, Map> = old.iter().enumerate().map(|(i, &p)| (i, Map { from: p, to: p + Vec3::Y * lift, linear: Mat3::IDENTITY })).collect();
    skin(to, &maps, None);
    let places: Vec<Vec3> = old.iter().map(|p| *p + Vec3::Y * lift).collect();
    place_nodes(to, &places);
    lift
}

/// The body's own feet were shaped for the base's shoes and poke through others. Inside
/// carried shoes they are not seen: drop the skin triangles that hang wholly from the feet.
fn hide_feet(glb: &mut Glb) -> usize {
    let bones = reverse::humanoid(glb, Version::Zero);
    let feet: HashSet<usize> = ["leftFoot", "rightFoot", "leftToes", "rightToes"].iter().filter_map(|b| bones.get(*b).copied()).collect();
    let Some(material) = glb.list("materials").iter().position(|m| m["name"].as_str().is_some_and(|n| n.contains("Body") && n.contains("SKIN"))) else { return 0 };
    let holders: Vec<(usize, usize)> = glb.list("nodes").iter().filter_map(|n| Some((n["mesh"].as_u64()? as usize, n["skin"].as_u64()? as usize))).collect();
    let mut hidden = 0;
    for (mesh, skin_index) in holders {
        let joints: Vec<usize> = glb.json["skins"][skin_index]["joints"].as_array().into_iter().flatten().map(int).collect();
        let primitives = glb.json["meshes"][mesh]["primitives"].as_array().cloned().unwrap_or_default();
        for (k, p) in primitives.iter().enumerate() {
            if p["material"].as_u64() != Some(material as u64) || !p["attributes"]["JOINTS_0"].is_u64() {
                continue;
            }
            let scale = match glb.json["accessors"][int(&p["attributes"]["WEIGHTS_0"])]["componentType"].as_u64() {
                Some(5121) => 1.0 / 255.0,
                Some(5123) => 1.0 / 65535.0,
                _ => 1.0,
            };
            let (js, ws) = (glb.numbers(int(&p["attributes"]["JOINTS_0"])), glb.numbers(int(&p["attributes"]["WEIGHTS_0"])));
            let on_foot = |v: usize| {
                let (mut foot, mut total) = (0.0, 0.0);
                for c in 0..4 {
                    let w = ws[v * 4 + c] * scale;
                    total += w;
                    if joints.get(js[v * 4 + c] as usize).is_some_and(|j| feet.contains(j)) {
                        foot += w;
                    }
                }
                total > 0.0 && foot / total >= 0.5
            };
            let indices = glb.numbers(int(&p["indices"]));
            let kept: Vec<u32> = indices.chunks(3).filter(|t| !t.iter().all(|&i| on_foot(i as usize))).flatten().map(|&i| i as u32).collect();
            if kept.len() == indices.len() {
                continue;
            }
            hidden += (indices.len() - kept.len()) / 3;
            let view = glb.add_view(kept.iter().flat_map(|i| i.to_le_bytes()).collect(), None);
            let accessor = glb.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": kept.len(), "type": "SCALAR" }));
            glb.json["meshes"][mesh]["primitives"][k]["indices"] = accessor.into();
        }
    }
    hidden
}

/// VRoid paints socks and tights on the body's skin. When both bodies lay their skin out on one
/// texture map (their largest skin piece has the same triangles and texture coordinates), `to`'s
/// body takes `from`'s skin material so the legwear comes with the clothes.
fn body_paint(to: &mut Glb, from: &Glb) -> bool {
    // The skin material and the texture coordinates of its largest piece, corner by corner.
    let body = |glb: &Glb| -> Option<(usize, Vec<f32>)> {
        let material = glb.list("materials").iter().position(|m| m["name"].as_str().is_some_and(|n| n.contains("Body") && n.contains("SKIN")))?;
        let largest = glb
            .list("meshes")
            .iter()
            .flat_map(|mesh| mesh["primitives"].as_array().into_iter().flatten())
            .filter(|p| p["material"].as_u64() == Some(material as u64) && p["attributes"]["TEXCOORD_0"].is_u64())
            .max_by_key(|p| glb.json["accessors"][int(&p["indices"])]["count"].as_u64().unwrap_or(0))?;
        let uv = glb.numbers(int(&largest["attributes"]["TEXCOORD_0"]));
        let corners: Vec<f32> = glb.numbers(int(&largest["indices"])).iter().flat_map(|&i| [uv[i as usize * 2], uv[i as usize * 2 + 1]]).collect();
        Some((material, corners))
    };
    let (Some((theirs, a)), Some((ours, b))) = (body(from), body(to)) else { return false };
    if a.is_empty() || a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 1e-3) {
        return false;
    }
    // Copied, then moved into the old one's place, so the body keeps its material index.
    let copy = base::copy_material(to, from, theirs, &mut HashMap::new());
    for key in ["materials", "props"] {
        let list = if key == "materials" { &mut to.json["materials"] } else { &mut to.json["extensions"]["VRM"]["materialProperties"] };
        if let Some(items) = list.as_array_mut()
            && copy + 1 == items.len()
            && ours < copy
        {
            items.swap(ours, copy);
            items.truncate(copy);
        }
    }
    true
}

/// What the character asks of the body after the face: proportions, then clothes.
pub fn apply(glb: &mut Glb, c: &Character) -> Result<Value, String> {
    let proportions = proportion(glb, &Factors::of(c));
    let outfit = match c.base.as_ref().and_then(|b| b.outfit.as_ref()) {
        Some(path) => dress(glb, &Glb::read(path)?).map_err(|e| format!("`base.outfit`: {e}"))?,
        None => Value::Null,
    };
    Ok(json!({ "proportions": proportions, "outfit": outfit }))
}
