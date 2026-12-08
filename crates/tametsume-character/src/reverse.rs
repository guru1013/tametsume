//! `reverse`: read a finished VRM back into what this tool can edit.
//!
//! What the file states is copied out exactly: licence, humanoid skeleton (as the motion tool's
//! `.skel.json`), expressions, spring bones, materials and body volumes. Then a character file is
//! estimated that rebuilds the avatar on a base VRM with the existing forward path, and the
//! rebuild is compared with the input: renders from three sides, face landmarks in millimetres and
//! bone lengths. What the sliders cannot express is listed, not hidden.
//!
//! The face fit uses the landmarks `base` finds on any VRoid face by its materials and textures,
//! never vertex numbers, so a file from another VRoid version fits the same way.

use crate::base::{self, Files};
use crate::glb::Glb;
use crate::matching::{Kindview, decode_png};
use crate::mesh::{Image, Model};
use crate::registry::Character;
use crate::render::{Renderer, View};
use glam::{Mat4, Quat, Vec2, Vec3, vec2, vec3};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

fn round(v: f32) -> f64 {
    crate::thousandths(v)
}

fn mm(v: f32) -> f64 {
    (v as f64 * 10_000.0).round() / 10.0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    Zero,
    One,
}

impl Version {
    pub(crate) fn of(glb: &Glb) -> Option<Version> {
        if glb.json["extensions"]["VRM"].is_object() {
            Some(Version::Zero)
        } else if glb.json["extensions"]["VRMC_vrm"].is_object() {
            Some(Version::One)
        } else {
            None
        }
    }
    fn name(self) -> &'static str {
        match self {
            Version::Zero => "0.x",
            Version::One => "1.0",
        }
    }
}

/// Open a file and make sure it is a VRM at all.
pub fn open(path: &Path) -> Result<(Glb, Version), String> {
    let glb = Glb::read(path)?;
    let version = Version::of(&glb).ok_or_else(|| {
        format!("{}: not a VRM: the file has neither the VRM 0.x `VRM` nor the VRM 1.0 `VRMC_vrm` extension", path.display())
    })?;
    Ok((glb, version))
}

// ---- Licence ---------------------------------------------------------------------------------

/// The meta as written, and why it forbids changes when it does.
pub fn licence(glb: &Glb, version: Version) -> (Value, Option<String>) {
    match version {
        Version::Zero => {
            let meta = &glb.json["extensions"]["VRM"]["meta"];
            let mut out = Map::new();
            for key in [
                "title", "version", "author", "contactInformation", "reference", "allowedUserName", "violentUssageName",
                "sexualUssageName", "commercialUssageName", "otherPermissionUrl", "licenseName", "otherLicenseUrl",
            ] {
                out.insert(key.into(), meta[key].clone());
            }
            let name = meta["licenseName"].as_str().unwrap_or("");
            let urls = format!("{} {}", meta["otherLicenseUrl"].as_str().unwrap_or(""), meta["otherPermissionUrl"].as_str().unwrap_or(""));
            let refused = if name.contains("_ND") {
                Some(format!("the licence `{name}` allows no derivatives"))
            } else if ["modification=disallow", "modification=prohibit", "modification=not_allow", "modification=deny"]
                .iter()
                .any(|k| urls.contains(k))
            {
                Some("the licence URL says `modification` is not allowed".to_string())
            } else {
                None
            };
            (Value::Object(out), refused)
        }
        Version::One => {
            let mut meta = glb.json["extensions"]["VRMC_vrm"]["meta"].clone();
            if let Some(m) = meta.as_object_mut() {
                m.remove("thumbnailImage");
            }
            let refused = (meta["modification"].as_str() == Some("prohibited"))
                .then(|| "the VRM 1.0 meta says `modification: \"prohibited\"`".to_string());
            (meta, refused)
        }
    }
}

/// Whether the licence lets parts of the file be changed and passed on in a derived avatar.
/// `Err` says why not. A licence that cannot be read as allowing it does not.
pub fn derivatives(glb: &Glb, version: Version) -> Result<(), String> {
    if let (_, Some(why)) = licence(glb, version) {
        return Err(why);
    }
    match version {
        Version::Zero => {
            let meta = &glb.json["extensions"]["VRM"]["meta"];
            let name = meta["licenseName"].as_str().unwrap_or("");
            match name {
                "CC0" | "CC_BY" | "CC_BY_SA" | "CC_BY_NC" | "CC_BY_NC_SA" => Ok(()),
                "Redistribution_Prohibited" => Err("the licence `Redistribution_Prohibited` forbids passing it on".into()),
                _ => {
                    let urls = format!("{} {}", meta["otherLicenseUrl"].as_str().unwrap_or(""), meta["otherPermissionUrl"].as_str().unwrap_or(""));
                    if urls.contains("modification=allow") && urls.contains("redistribution=allow") {
                        Ok(())
                    } else {
                        Err(format!("the licence `{name}` does not say that modified copies may be passed on"))
                    }
                }
            }
        }
        Version::One => match glb.json["extensions"]["VRMC_vrm"]["meta"]["modification"].as_str() {
            Some("allowModificationRedistribution") => Ok(()),
            other => Err(format!("the VRM 1.0 meta says `modification: {:?}`, not `allowModificationRedistribution`", other.unwrap_or("prohibited"))),
        },
    }
}

// ---- Nodes -----------------------------------------------------------------------------------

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

fn floats<const N: usize>(v: &Value, or: [f32; N]) -> [f32; N] {
    let mut out = or;
    if let Some(list) = v.as_array().filter(|l| l.len() == N) {
        for (slot, x) in out.iter_mut().zip(list) {
            *slot = x.as_f64().unwrap_or(0.0) as f32;
        }
    }
    out
}

fn local(node: &Value) -> Mat4 {
    if node["matrix"].is_array() {
        return Mat4::from_cols_array(&floats(&node["matrix"], Mat4::IDENTITY.to_cols_array()));
    }
    let t = Vec3::from(floats(&node["translation"], [0.0; 3]));
    let r = Quat::from_array(floats(&node["rotation"], [0.0, 0.0, 0.0, 1.0])).normalize();
    let s = Vec3::from(floats(&node["scale"], [1.0; 3]));
    Mat4::from_scale_rotation_translation(s, r, t)
}

/// Every node's place in the file, with whatever rotations and scales it has.
pub(crate) fn worlds(glb: &Glb) -> Vec<Mat4> {
    let parents = parents(glb);
    let nodes = glb.list("nodes");
    (0..nodes.len())
        .map(|mut i| {
            let mut m = local(&nodes[i]);
            let mut guard = 0;
            while let Some(p) = parents[i] {
                m = local(&nodes[p]) * m;
                i = p;
                guard += 1;
                if guard > nodes.len() {
                    break;
                }
            }
            m
        })
        .collect()
}

fn node_name(glb: &Glb, node: usize) -> String {
    glb.json["nodes"][node]["name"].as_str().unwrap_or("").to_string()
}

// ---- Skeleton --------------------------------------------------------------------------------

/// The motion tool's joint, the VRM 0.x bone, the VRM 1.0 bone, and the joint it hangs from.
const JOINTS: &[(&str, &str, &str, &str)] = &[
    ("J_Bip_C_Hips", "hips", "hips", ""),
    ("J_Bip_C_Spine", "spine", "spine", "J_Bip_C_Hips"),
    ("J_Bip_C_Chest", "chest", "chest", "J_Bip_C_Spine"),
    ("J_Bip_C_UpperChest", "upperChest", "upperChest", "J_Bip_C_Chest"),
    ("J_Bip_C_Neck", "neck", "neck", "J_Bip_C_UpperChest"),
    ("J_Bip_C_Head", "head", "head", "J_Bip_C_Neck"),
    ("J_Bip_L_Shoulder", "leftShoulder", "leftShoulder", "J_Bip_C_UpperChest"),
    ("J_Bip_L_UpperArm", "leftUpperArm", "leftUpperArm", "J_Bip_L_Shoulder"),
    ("J_Bip_L_LowerArm", "leftLowerArm", "leftLowerArm", "J_Bip_L_UpperArm"),
    ("J_Bip_L_Hand", "leftHand", "leftHand", "J_Bip_L_LowerArm"),
    ("J_Bip_R_Shoulder", "rightShoulder", "rightShoulder", "J_Bip_C_UpperChest"),
    ("J_Bip_R_UpperArm", "rightUpperArm", "rightUpperArm", "J_Bip_R_Shoulder"),
    ("J_Bip_R_LowerArm", "rightLowerArm", "rightLowerArm", "J_Bip_R_UpperArm"),
    ("J_Bip_R_Hand", "rightHand", "rightHand", "J_Bip_R_LowerArm"),
    ("J_Bip_L_UpperLeg", "leftUpperLeg", "leftUpperLeg", "J_Bip_C_Hips"),
    ("J_Bip_L_LowerLeg", "leftLowerLeg", "leftLowerLeg", "J_Bip_L_UpperLeg"),
    ("J_Bip_L_Foot", "leftFoot", "leftFoot", "J_Bip_L_LowerLeg"),
    ("J_Bip_L_ToeBase", "leftToes", "leftToes", "J_Bip_L_Foot"),
    ("J_Bip_R_UpperLeg", "rightUpperLeg", "rightUpperLeg", "J_Bip_C_Hips"),
    ("J_Bip_R_LowerLeg", "rightLowerLeg", "rightLowerLeg", "J_Bip_R_UpperLeg"),
    ("J_Bip_R_Foot", "rightFoot", "rightFoot", "J_Bip_R_LowerLeg"),
    ("J_Bip_R_ToeBase", "rightToes", "rightToes", "J_Bip_R_Foot"),
];

/// Joints the motion tool cannot do without.
const REQUIRED: &[&str] = &[
    "hips", "spine", "neck", "head", "leftUpperArm", "leftLowerArm", "leftHand", "rightUpperArm", "rightLowerArm", "rightHand",
    "leftUpperLeg", "leftLowerLeg", "leftFoot", "rightUpperLeg", "rightLowerLeg", "rightFoot",
];

/// Finger joints: the motion tool's number, and the VRM 0.x and 1.0 names of that joint.
fn fingers() -> Vec<(String, String, String, String)> {
    let mut out = Vec::new();
    for (side, long) in [("L", "left"), ("R", "right")] {
        for finger in ["Thumb", "Index", "Middle", "Ring", "Little"] {
            let zero = ["Proximal", "Intermediate", "Distal"];
            let one = if finger == "Thumb" { ["Metacarpal", "Proximal", "Distal"] } else { zero };
            for k in 0..3 {
                let joint = format!("J_Bip_{side}_{finger}{}", k + 1);
                let parent = if k == 0 { format!("J_Bip_{side}_Hand") } else { format!("J_Bip_{side}_{finger}{k}") };
                out.push((joint, format!("{long}{finger}{}", zero[k]), format!("{long}{finger}{}", one[k]), parent));
            }
        }
    }
    out
}

/// Humanoid bone name to node.
pub fn humanoid(glb: &Glb, version: Version) -> BTreeMap<String, usize> {
    match version {
        Version::Zero => glb.json["extensions"]["VRM"]["humanoid"]["humanBones"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|b| Some((b["bone"].as_str()?.to_string(), b["node"].as_u64()? as usize)))
            .collect(),
        Version::One => glb.json["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some((k.clone(), v["node"].as_u64()? as usize)))
            .collect(),
    }
}

pub struct Skeleton {
    /// Joint name to position in the motion tool's space: VRM 0.x's, facing -Z, metres.
    pub joints: BTreeMap<String, Vec3>,
    /// Bones the motion tool needs and the file lacks.
    pub missing: Vec<String>,
    /// Joints put in by rule, and how.
    pub filled: Vec<String>,
    /// Why the humanoid cannot be read as a body the motion tool can move: bones on nodes the
    /// file lacks or shares, limbs not hanging from their parents, mirrored or upside-down
    /// figures, sizes no person has.
    pub problems: Vec<String>,
}

/// Each bone the motion tool needs and the bone it must hang below.
const CHAIN: &[(&str, &str)] = &[
    ("spine", "hips"),
    ("neck", "spine"),
    ("head", "neck"),
    ("leftUpperArm", "spine"),
    ("leftLowerArm", "leftUpperArm"),
    ("leftHand", "leftLowerArm"),
    ("rightUpperArm", "spine"),
    ("rightLowerArm", "rightUpperArm"),
    ("rightHand", "rightLowerArm"),
    ("leftUpperLeg", "hips"),
    ("leftLowerLeg", "leftUpperLeg"),
    ("leftFoot", "leftLowerLeg"),
    ("rightUpperLeg", "hips"),
    ("rightLowerLeg", "rightUpperLeg"),
    ("rightFoot", "rightLowerLeg"),
];

/// What keeps the humanoid of `glb` from mapping onto a body; empty when it maps.
fn skeleton_problems(glb: &Glb, bones: &BTreeMap<String, usize>, place: &dyn Fn(&str) -> Option<Vec3>) -> Vec<String> {
    let nodes = glb.list("nodes").len();
    let mut out = Vec::new();
    for (bone, &node) in bones {
        if node >= nodes {
            out.push(format!("bone `{bone}` points at node {node}, but the file has {nodes} nodes"));
        }
    }
    let mut by_node: BTreeMap<usize, Vec<&str>> = BTreeMap::new();
    for (bone, &node) in bones {
        by_node.entry(node).or_default().push(bone);
    }
    for list in by_node.values().filter(|l| l.len() > 1) {
        out.push(format!("bones {} are all on one node", list.iter().map(|b| format!("`{b}`")).collect::<Vec<_>>().join(", ")));
    }
    if !out.is_empty() {
        return out;
    }
    let parents = parents(glb);
    let below = |mut node: usize, above: usize| {
        let mut guard = 0;
        while let Some(p) = parents[node] {
            if p == above {
                return true;
            }
            node = p;
            guard += 1;
            if guard > nodes {
                break;
            }
        }
        false
    };
    for (bone, parent) in CHAIN {
        let (Some(&a), Some(&b)) = (bones.get(*bone), bones.get(*parent)) else { continue };
        if !below(a, b) {
            out.push(format!("`{bone}` does not hang below `{parent}` in the node tree"));
        } else if let (Some(p), Some(q)) = (place(bone), place(parent))
            && p.distance(q) < 0.005
        {
            out.push(format!("`{bone}` sits on `{parent}`: a bone of no length"));
        }
    }
    let (Some(head), Some(hips), Some(lf), Some(rf), Some(lh), Some(rh)) =
        (place("head"), place("hips"), place("leftFoot"), place("rightFoot"), place("leftHand"), place("rightHand"))
    else {
        return out;
    };
    let feet = lf.y.min(rf.y);
    if !(head.y > hips.y && hips.y > feet) {
        out.push(format!("the figure is not upright: head {:.2} m, hips {:.2} m, feet {:.2} m high", head.y, hips.y, feet));
    }
    let tall = head.y - feet;
    if !(0.3..=3.5).contains(&tall.abs()) {
        out.push(format!("head to foot is {tall:.2} m, no body's size: the file's units are not metres, or a scale is left on a node"));
    }
    if lh.x > rh.x {
        out.push(format!("the left hand is on the figure's right (x {:.2} against {:.2}): left and right are swapped, or the file faces the other way from its VRM version", lh.x, rh.x));
    }
    out
}

pub fn skeleton(glb: &Glb, version: Version) -> Skeleton {
    let bones = humanoid(glb, version);
    let world = worlds(glb);
    // VRM 1.0 faces +Z; the motion tool works in VRM 0.x's facing.
    let turn = |p: Vec3| if version == Version::One { vec3(-p.x, p.y, -p.z) } else { p };
    let place = |bone: &str| bones.get(bone).and_then(|&n| world.get(n)).map(|m| turn(m.w_axis.truncate()));
    let mut joints = BTreeMap::new();
    let mut table: Vec<(String, String, String, String)> =
        JOINTS.iter().map(|(a, b, c, d)| (a.to_string(), b.to_string(), c.to_string(), d.to_string())).collect();
    table.extend(fingers());
    for (joint, zero, one, _) in &table {
        let name = if version == Version::Zero { zero } else { one };
        if let Some(p) = place(name) {
            joints.insert(joint.clone(), p);
        }
    }
    let missing: Vec<String> = REQUIRED.iter().filter(|b| bones.get(**b).is_none()).map(|b| b.to_string()).collect();
    let problems = skeleton_problems(glb, &bones, &place);
    let mut filled = Vec::new();
    if missing.is_empty() && problems.is_empty() {
        let get = |j: &BTreeMap<String, Vec3>, n: &str| j[n];
        if !joints.contains_key("J_Bip_C_Chest") {
            let p = get(&joints, "J_Bip_C_Spine").lerp(get(&joints, "J_Bip_C_Neck"), 0.33);
            joints.insert("J_Bip_C_Chest".into(), p);
            filled.push("chest: not in the file; a third of the way from spine to neck".into());
        }
        if !joints.contains_key("J_Bip_C_UpperChest") {
            let p = get(&joints, "J_Bip_C_Chest").lerp(get(&joints, "J_Bip_C_Neck"), 0.5);
            joints.insert("J_Bip_C_UpperChest".into(), p);
            filled.push("upperChest: not in the file; halfway from chest to neck".into());
        }
        for side in ["L", "R"] {
            let shoulder = format!("J_Bip_{side}_Shoulder");
            if !joints.contains_key(&shoulder) {
                let arm = get(&joints, &format!("J_Bip_{side}_UpperArm"));
                let neck = get(&joints, "J_Bip_C_Neck");
                joints.insert(shoulder.clone(), arm.lerp(vec3(neck.x, arm.y, arm.z), 0.85));
                filled.push(format!("{shoulder}: not in the file; just inside the upper arm"));
            }
            let toe = format!("J_Bip_{side}_ToeBase");
            if !joints.contains_key(&toe) {
                let foot = get(&joints, &format!("J_Bip_{side}_Foot"));
                joints.insert(toe.clone(), vec3(foot.x, foot.y * 0.35, foot.z - 0.11));
                filled.push(format!("{toe}: not in the file; under and in front of the ankle"));
            }
        }
    }
    Skeleton { joints, missing, filled, problems }
}

impl Skeleton {
    /// `{"J_Bip_C_Hips": [x, y, z], ...}`, as `tametsume --skeleton` reads it.
    pub fn file(&self) -> Value {
        let mut out = Map::new();
        for (name, p) in &self.joints {
            out.insert(name.clone(), json!(p.to_array().map(|v| (v as f64 * 100_000.0).round() / 100_000.0)));
        }
        Value::Object(out)
    }

    fn at(&self, name: &str) -> Vec3 {
        self.joints.get(name).copied().unwrap_or(Vec3::ZERO)
    }

    /// Length of every bone, by the joint it ends at.
    pub fn lengths(&self) -> BTreeMap<String, f32> {
        let mut table: Vec<(String, String)> = JOINTS.iter().map(|(a, _, _, d)| (a.to_string(), d.to_string())).collect();
        table.extend(fingers().into_iter().map(|(a, _, _, d)| (a, d)));
        table
            .into_iter()
            .filter(|(joint, parent)| !parent.is_empty() && self.joints.contains_key(joint) && self.joints.contains_key(parent))
            .map(|(joint, parent)| {
                let length = self.at(&joint).distance(self.at(&parent));
                (joint, length)
            })
            .collect()
    }
}

/// The highest and lowest points of every mesh, in the file's space.
fn mesh_extent(glb: &Glb) -> Option<(Vec3, Vec3)> {
    let world = worlds(glb);
    let mut low = Vec3::splat(f32::MAX);
    let mut high = Vec3::splat(f32::MIN);
    for (n, node) in glb.list("nodes").iter().enumerate() {
        let Some(mesh) = node["mesh"].as_u64() else { continue };
        // A skinned mesh is placed by its joints, which leave it where it is at rest.
        let m = if node["skin"].is_u64() { Mat4::IDENTITY } else { world[n] };
        for p in glb.json["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten() {
            let a = &glb.json["accessors"][int(&p["attributes"]["POSITION"])];
            let (lo, hi) = (floats(&a["min"], [f32::NAN; 3]), floats(&a["max"], [f32::NAN; 3]));
            if lo.iter().chain(&hi).any(|v| v.is_nan()) {
                continue;
            }
            for corner in [Vec3::from(lo), Vec3::from(hi)] {
                let q = m.transform_point3(corner);
                low = low.min(q);
                high = high.max(q);
            }
        }
    }
    (low.x <= high.x).then_some((low, high))
}

/// Height, head size and the main ratios. `head` is chin and crown heights when the face is
/// a VRoid one the tool can read, in metres.
fn proportions(s: &Skeleton, extent: Option<(Vec3, Vec3)>, head: Option<(f32, f32)>) -> Value {
    let at = |n: &str| s.at(n);
    let floor = extent.map_or(0.0, |e| e.0.y.min(0.0));
    let (top, head_height, how) = match head {
        Some((chin, crown)) => (crown, crown - chin, "face skin, chin to crown"),
        None => {
            let top = extent.map_or(at("J_Bip_C_Head").y + 0.15, |e| e.1.y);
            (top, (top - at("J_Bip_C_Neck").y) * 0.8, "estimated: top of the meshes to the neck joint, times 0.8")
        }
    };
    let height = top - floor;
    let leg = at("J_Bip_L_UpperLeg").distance(at("J_Bip_L_LowerLeg")) + at("J_Bip_L_LowerLeg").distance(at("J_Bip_L_Foot")) + at("J_Bip_L_Foot").y - floor;
    let torso = at("J_Bip_C_Neck").y - at("J_Bip_C_Hips").y;
    let arm = at("J_Bip_L_UpperArm").distance(at("J_Bip_L_LowerArm")) + at("J_Bip_L_LowerArm").distance(at("J_Bip_L_Hand"));
    json!({
        "height_m": round(height),
        "height_with_hair_m": extent.map(|e| round(e.1.y - floor)),
        "head_height_m": round(head_height),
        "head_measured_by": how,
        "heads_tall": round(height / head_height.max(1e-3)),
        "head_to_height": round(head_height / height.max(1e-3)),
        "leg_m": round(leg),
        "torso_m": round(torso),
        "leg_to_torso": round(leg / torso.max(1e-3)),
        "shoulder_width_m": round(at("J_Bip_L_UpperArm").distance(at("J_Bip_R_UpperArm"))),
        "hip_width_m": round(at("J_Bip_L_UpperLeg").distance(at("J_Bip_R_UpperLeg"))),
        "arm_m": round(arm),
    })
}

// ---- Expressions -----------------------------------------------------------------------------

/// The `[[face]]` name of a VRM 0.x preset.
fn face_name(preset: &str, name: &str) -> Option<&'static str> {
    Some(match preset {
        "a" => "aa",
        "i" => "ih",
        "u" => "ou",
        "e" => "ee",
        "o" => "oh",
        "blink" => "blink",
        "blink_l" => "blinkLeft",
        "blink_r" => "blinkRight",
        "joy" => "happy",
        "angry" => "angry",
        "sorrow" => "sad",
        "fun" => "relaxed",
        "lookup" => "lookUp",
        "lookdown" => "lookDown",
        "lookleft" => "lookLeft",
        "lookright" => "lookRight",
        "neutral" => "neutral",
        // VRM 0.x has no preset for it; VRoid writes it as `unknown`.
        _ if name.eq_ignore_ascii_case("surprised") => "surprised",
        _ => return None,
    })
}

const VRM1_FACES: &[&str] = &[
    "happy", "angry", "sad", "relaxed", "surprised", "aa", "ih", "ou", "ee", "oh", "blink", "blinkLeft", "blinkRight", "lookUp",
    "lookDown", "lookLeft", "lookRight", "neutral",
];

/// Morph target names of a mesh, wherever the exporter put them.
fn target_names(glb: &Glb, mesh: usize) -> Vec<String> {
    let m = &glb.json["meshes"][mesh];
    let list = m["extras"]["targetNames"].as_array().or_else(|| m["primitives"][0]["extras"]["targetNames"].as_array());
    list.into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

pub fn blend_shapes(glb: &Glb) -> Value {
    let mut out = Map::new();
    for (i, m) in glb.list("meshes").iter().enumerate() {
        let count = m["primitives"][0]["targets"].as_array().map_or(0, Vec::len);
        if count == 0 {
            continue;
        }
        let mut names = target_names(glb, i);
        if names.is_empty() {
            names = (0..count).map(|k| format!("#{k}")).collect();
        }
        out.insert(m["name"].as_str().map_or(format!("mesh {i}"), String::from), json!(names));
    }
    Value::Object(out)
}

pub fn expressions(glb: &Glb, version: Version) -> Vec<Value> {
    let bind = |mesh: usize, index: usize, weight: f64| {
        let names = target_names(glb, mesh);
        json!({
            "mesh": glb.json["meshes"][mesh]["name"].as_str().unwrap_or(""),
            "blend_shape": names.get(index).cloned().unwrap_or_else(|| format!("#{index}")),
            "weight": weight,
        })
    };
    match version {
        Version::Zero => glb.json["extensions"]["VRM"]["blendShapeMaster"]["blendShapeGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|g| {
                let name = g["name"].as_str().unwrap_or("");
                let preset = g["presetName"].as_str().unwrap_or("unknown");
                // VRM 0.x weights run to 100.
                let binds: Vec<Value> = g["binds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|b| bind(int(&b["mesh"]), int(&b["index"]), b["weight"].as_f64().unwrap_or(100.0) / 100.0))
                    .collect();
                json!({
                    "name": name,
                    "preset": preset,
                    "face_key": face_name(preset, name),
                    "binary": g["isBinary"].as_bool().unwrap_or(false),
                    "binds": binds,
                    "material_changes": g["materialValues"].as_array().map_or(0, Vec::len),
                })
            })
            .collect(),
        Version::One => {
            let e = &glb.json["extensions"]["VRMC_vrm"]["expressions"];
            let mut out = Vec::new();
            for (kind, table) in [("preset", &e["preset"]), ("custom", &e["custom"])] {
                for (name, x) in table.as_object().into_iter().flatten() {
                    let binds: Vec<Value> = x["morphTargetBinds"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|b| {
                            let mesh = glb.json["nodes"][int(&b["node"])]["mesh"].as_u64()? as usize;
                            Some(bind(mesh, int(&b["index"]), b["weight"].as_f64().unwrap_or(1.0)))
                        })
                        .collect();
                    let key = (kind == "preset").then(|| VRM1_FACES.iter().find(|f| f.eq_ignore_ascii_case(name)).copied()).flatten();
                    out.push(json!({
                        "name": name,
                        "preset": if kind == "preset" { name.as_str() } else { "custom" },
                        "face_key": key,
                        "binary": x["isBinary"].as_bool().unwrap_or(false),
                        "binds": binds,
                        "material_changes": x["materialColorBinds"].as_array().map_or(0, Vec::len),
                    }));
                }
            }
            out
        }
    }
}

// ---- Spring bones ----------------------------------------------------------------------------

/// Hair, clothing or body, by the names of the bones a group swings.
fn spring_part(names: &[String]) -> &'static str {
    let any = |k: &str| names.iter().any(|n| n.to_lowercase().contains(k));
    if any("hair") {
        "hair"
    } else if any("bust") || any("breast") {
        "body"
    } else if ["skirt", "coat", "tops", "bottoms", "cloth", "sleeve", "ribbon", "tie", "acce", "hood", "cape"].iter().any(|k| any(k)) {
        "clothing"
    } else {
        "other"
    }
}

fn xyz(v: &Value) -> [f64; 3] {
    [v["x"].as_f64().unwrap_or(0.0), v["y"].as_f64().unwrap_or(0.0), v["z"].as_f64().unwrap_or(0.0)]
}

/// Bones below `roots`, each chain counted once.
fn chain_length(glb: &Glb, root: usize) -> usize {
    let mut count = 0;
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        count += 1;
        stack.extend(glb.json["nodes"][n]["children"].as_array().into_iter().flatten().map(int));
        if count > 10_000 {
            break;
        }
    }
    count
}

pub fn springs(glb: &Glb, version: Version) -> Value {
    match version {
        Version::Zero => {
            let s = &glb.json["extensions"]["VRM"]["secondaryAnimation"];
            let colliders: Vec<Value> = s["colliderGroups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    let spheres: Vec<Value> = g["colliders"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|c| json!({ "shape": "sphere", "offset": xyz(&c["offset"]), "radius": c["radius"] }))
                        .collect();
                    json!({ "node": node_name(glb, int(&g["node"])), "colliders": spheres })
                })
                .collect();
            let groups: Vec<Value> = s["boneGroups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    let roots: Vec<usize> = g["bones"].as_array().into_iter().flatten().map(int).collect();
                    let names: Vec<String> = roots.iter().map(|&n| node_name(glb, n)).collect();
                    let used: Vec<usize> = g["colliderGroups"].as_array().into_iter().flatten().map(int).collect();
                    let name = g["comment"].as_str().filter(|c| !c.is_empty()).map(String::from).or_else(|| names.first().cloned());
                    json!({
                        "name": name,
                        "part": spring_part(&names),
                        "stiffness": g["stiffiness"],
                        "gravity_power": g["gravityPower"],
                        "gravity_dir": xyz(&g["gravityDir"]),
                        "drag_force": g["dragForce"],
                        "hit_radius": g["hitRadius"],
                        "center": g["center"].as_i64().filter(|&c| c >= 0).map(|c| node_name(glb, c as usize)),
                        "roots": names,
                        "joints": roots.iter().map(|&r| chain_length(glb, r)).sum::<usize>(),
                        "collider_groups": used.iter().filter_map(|&i| colliders.get(i).cloned()).collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({ "format": "VRM 0.x secondaryAnimation", "groups": groups, "collider_groups": colliders.len() })
        }
        Version::One => {
            let s = &glb.json["extensions"]["VRMC_springBone"];
            let colliders: Vec<Value> = s["colliders"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let shape = &c["shape"];
                    let mut out = json!({ "node": node_name(glb, int(&c["node"])) });
                    if shape["sphere"].is_object() {
                        out["shape"] = "sphere".into();
                        out["offset"] = shape["sphere"]["offset"].clone();
                        out["radius"] = shape["sphere"]["radius"].clone();
                    } else if shape["capsule"].is_object() {
                        out["shape"] = "capsule".into();
                        out["offset"] = shape["capsule"]["offset"].clone();
                        out["tail"] = shape["capsule"]["tail"].clone();
                        out["radius"] = shape["capsule"]["radius"].clone();
                    }
                    out
                })
                .collect();
            let collider_groups: Vec<Value> = s["colliderGroups"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| {
                    let list: Vec<Value> = g["colliders"].as_array().into_iter().flatten().filter_map(|i| colliders.get(int(i)).cloned()).collect();
                    json!({ "name": g["name"], "colliders": list })
                })
                .collect();
            let groups: Vec<Value> = s["springs"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|spring| {
                    let joints: Vec<&Value> = spring["joints"].as_array().into_iter().flatten().collect();
                    let names: Vec<String> = joints.iter().map(|j| node_name(glb, int(&j["node"]))).collect();
                    // VRM 1.0 sets the values per joint; the first joint's stand for the chain.
                    let first = joints.first().copied().cloned().unwrap_or(Value::Null);
                    let used: Vec<usize> = spring["colliderGroups"].as_array().into_iter().flatten().map(int).collect();
                    json!({
                        "name": spring["name"],
                        "part": spring_part(&names),
                        "stiffness": first["stiffness"],
                        "gravity_power": first["gravityPower"],
                        "gravity_dir": first["gravityDir"],
                        "drag_force": first["dragForce"],
                        "hit_radius": first["hitRadius"],
                        "center": spring["center"].as_u64().map(|c| node_name(glb, c as usize)),
                        "roots": names.first().cloned().into_iter().collect::<Vec<_>>(),
                        "joints": names.len(),
                        "collider_groups": used.iter().filter_map(|&i| collider_groups.get(i).cloned()).collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({ "format": "VRMC_springBone", "groups": groups, "collider_groups": collider_groups.len() })
        }
    }
}

// ---- Materials -------------------------------------------------------------------------------

/// The part a material dresses, by the names VRoid gives them (as `base` reads them).
pub fn part_of(name: &str) -> &'static str {
    if name.contains("HAIR") {
        "hair"
    } else if name.contains("_SKIN") {
        "skin"
    } else if name.contains("_EYE") || name.contains("Eye") && !name.contains("Eyeline") && !name.contains("Eyelash") {
        "eyes"
    } else if name.contains("_FACE") {
        "face"
    } else if name.contains("CLOTH") {
        "clothes"
    } else {
        "other"
    }
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
}

/// Multiply two sRGB colours as light does, in linear terms.
fn times(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (srgb(linear(a[i] as f32 / 255.0) * linear(b[i] as f32 / 255.0)) * 255.0 + 0.5) as u8)
}

/// One material as read: sRGB colours as the MToon shader takes them.
#[derive(Clone)]
pub struct Mat {
    pub name: String,
    pub part: &'static str,
    pub color: [u8; 3],
    pub shade: [u8; 3],
    pub texture: Option<usize>,
    pub shade_texture: Option<usize>,
    pub outline_mode: String,
    pub outline_mm: Option<f32>,
}

pub fn materials(glb: &Glb, version: Version) -> Vec<Mat> {
    let rgb = |v: &Value, or: f32| -> [f32; 3] { std::array::from_fn(|i| v[i].as_f64().map_or(or, |x| x as f32)) };
    glb.list("materials")
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m["name"].as_str().unwrap_or("").to_string();
            let main = m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64().map(|t| t as usize);
            match version {
                Version::Zero => {
                    let p = &glb.json["extensions"]["VRM"]["materialProperties"][i];
                    let v = &p["vectorProperties"];
                    let f = |k: &str| p["floatProperties"][k].as_f64().map(|x| x as f32);
                    let t = |k: &str| p["textureProperties"][k].as_u64().map(|x| x as usize);
                    let mode = f("_OutlineWidthMode").unwrap_or(0.0) as i32;
                    Mat {
                        part: part_of(&name),
                        color: bytes(rgb(&v["_Color"], 1.0)),
                        shade: bytes(rgb(&v["_ShadeColor"], 1.0)),
                        texture: t("_MainTex").or(main),
                        shade_texture: t("_ShadeTexture").or(t("_MainTex")).or(main),
                        outline_mode: ["none", "world", "screen"].get(mode as usize).unwrap_or(&"none").to_string(),
                        // World widths are in centimetres.
                        outline_mm: (mode == 1).then(|| f("_OutlineWidth").unwrap_or(0.0) * 10.0),
                        name,
                    }
                }
                Version::One => {
                    let toon = &m["extensions"]["VRMC_materials_mtoon"];
                    let base = rgb(&m["pbrMetallicRoughness"]["baseColorFactor"], 1.0).map(srgb);
                    let shade = rgb(&toon["shadeColorFactor"], 1.0).map(srgb);
                    let mode = toon["outlineWidthMode"].as_str().unwrap_or("none");
                    let width = toon["outlineWidthFactor"].as_f64().unwrap_or(0.0) as f32;
                    Mat {
                        part: part_of(&name),
                        color: bytes(base),
                        shade: bytes(shade),
                        texture: main,
                        shade_texture: toon["shadeMultiplyTexture"]["index"].as_u64().map(|t| t as usize).or(main),
                        outline_mode: match mode {
                            "worldCoordinates" => "world",
                            "screenCoordinates" => "screen",
                            _ => "none",
                        }
                        .into(),
                        outline_mm: (mode == "worldCoordinates").then_some(width * 1000.0),
                        name,
                    }
                }
            }
        })
        .collect()
}

fn texture_image(glb: &Glb, texture: usize) -> Option<Image> {
    let source = glb.json["textures"][texture]["source"].as_u64()? as usize;
    glb.json["images"][source]["bufferView"].as_u64()?;
    decode_png(glb.image(source)).ok()
}

/// Per-channel median of the opaque pixels in rows `from..to` (fractions of the opaque rows).
fn median(image: &Image, rows: (f32, f32)) -> Option<[u8; 3]> {
    let opaque: Vec<usize> = (0..image.height).filter(|&y| (0..image.width).step_by(3).any(|x| image.pixels[(y * image.width + x) * 4 + 3] > 128)).collect();
    let (&first, &last) = (opaque.first()?, opaque.last()?);
    let span = (last - first) as f32;
    let (a, b) = (first + (rows.0 * span) as usize, first + (rows.1 * span) as usize);
    let mut channels: [Vec<u8>; 3] = Default::default();
    for y in a..=b.min(image.height - 1) {
        for x in (0..image.width).step_by(3) {
            let p = &image.pixels[(y * image.width + x) * 4..(y * image.width + x) * 4 + 4];
            if p[3] > 128 {
                for k in 0..3 {
                    channels[k].push(p[k]);
                }
            }
        }
    }
    if channels[0].is_empty() {
        return None;
    }
    Some(std::array::from_fn(|k| {
        let c = &mut channels[k];
        c.sort_unstable();
        c[c.len() / 2]
    }))
}

/// What colour a material shows, lit: its texture's usual colour times its colour factor.
struct Seen {
    lit: Option<[u8; 3]>,
    shade: Option<[u8; 3]>,
    top: Option<[u8; 3]>,
    bottom: Option<[u8; 3]>,
}

fn seen(glb: &Glb, m: &Mat) -> Seen {
    let image = m.texture.and_then(|t| texture_image(glb, t));
    let shade_image = if m.shade_texture == m.texture { None } else { m.shade_texture.and_then(|t| texture_image(glb, t)) };
    let of = |rows: (f32, f32)| image.as_ref().and_then(|i| median(i, rows)).map(|c| times(c, m.color));
    let lit = of((0.0, 1.0));
    let shade_base = shade_image.as_ref().and_then(|i| median(i, (0.0, 1.0))).or_else(|| image.as_ref().and_then(|i| median(i, (0.0, 1.0))));
    Seen {
        lit,
        shade: shade_base.map(|c| times(times(c, m.shade), m.color)),
        top: of((0.05, 0.35)),
        bottom: of((0.7, 0.95)),
    }
}

fn hex(c: [u8; 3]) -> String {
    crate::metrics::hex(c)
}

fn materials_report(glb: &Glb, list: &[Mat]) -> Vec<Value> {
    list.iter()
        .map(|m| {
            let s = seen(glb, m);
            json!({
                "name": m.name,
                "part": m.part,
                "base_color": hex(m.color),
                "shade_color": hex(m.shade),
                "outline": m.outline_mode,
                "outline_width_mm": m.outline_mm.map(|v| (v as f64 * 100.0).round() / 100.0),
                "texture_color": s.lit.map(hex),
            })
        })
        .collect()
}

// ---- Inventory -------------------------------------------------------------------------------

pub fn inventory(glb: &Glb, version: Version) -> Value {
    let triangles: usize = glb
        .list("meshes")
        .iter()
        .flat_map(|m| m["primitives"].as_array().into_iter().flatten())
        .map(|p| p["indices"].as_u64().map_or(0, |a| glb.count(a as usize) / 3))
        .sum();
    let names: Vec<Value> = expressions(glb, version).iter().map(|e| e["name"].clone()).collect();
    let springs = springs(glb, version);
    json!({
        "vrm": version.name(),
        "humanoid_bones": humanoid(glb, version).len(),
        "expressions": names,
        "morph_targets": glb.list("meshes").iter().map(|m| m["primitives"][0]["targets"].as_array().map_or(0, Vec::len)).max(),
        "spring_groups": springs["groups"].as_array().map_or(0, Vec::len),
        "meshes": glb.list("meshes").len(),
        "materials": glb.list("materials").len(),
        "textures": glb.list("textures").len(),
        "skins": glb.list("skins").len(),
        "triangles": triangles,
    })
}

// ---- The estimate ----------------------------------------------------------------------------

/// A character on `model` with nothing changed.
fn on(model: &Path, hair: Option<&Path>) -> Character {
    let mut c = Character::parse("name = \"reverse\"").expect("a plain character");
    c.base = Some(Files { model: model.to_path_buf(), hair: hair.map(Path::to_path_buf), drop_hair: Vec::new(), outfit: None });
    c
}

/// What a knob of the fit moves.
#[derive(Clone, Copy, Debug)]
enum Knob {
    Base(&'static str),
    Slider(usize),
}

impl Knob {
    fn name(self) -> String {
        match self {
            Knob::Base(k) => k.to_string(),
            Knob::Slider(i) => format!("sliders.{}", crate::sliders::catalogue()[i].id),
        }
    }
}

fn knobs() -> Vec<Knob> {
    let mut out: Vec<Knob> = ["base.eye_size", "base.eye_open", "base.eye_spacing", "base.eye_height", "base.chin_length", "base.jaw_width", "base.nose_depth"]
        .into_iter()
        .map(Knob::Base)
        .collect();
    for (i, s) in crate::sliders::catalogue().iter().enumerate() {
        // Only what moves the face: the fit measures the face.
        // The head's size is `proportions.head`, set from the skeleton.
        if s.todo.is_none() && s.id != "headScaleMag" && s.deform.iter().any(|d| d.on.iter().any(|p| p == "face")) {
            out.push(Knob::Slider(i));
        }
    }
    out
}

fn with_values(start: &Character, knobs: &[Knob], values: &[f32]) -> Character {
    let mut c = start.clone();
    for (k, &v) in knobs.iter().zip(values) {
        match *k {
            Knob::Base(key) => c = c.with(key, v),
            Knob::Slider(i) if v != 0.0 => c.sliders.push((i, v)),
            Knob::Slider(_) => {}
        }
    }
    c.sliders.sort_by_key(|s| s.0);
    c
}

/// A face measured in millimetres from its chin: landmarks, and the width and depth of the
/// face at heights above the chin.
struct Face {
    points: BTreeMap<&'static str, Vec3>,
    heights: Vec<f32>,
    widths: Vec<f32>,
    fronts: Vec<f32>,
}

/// `scale` is how much larger the head is drawn than the file has it (`proportions.head`).
fn face(c: &Character, scale: f32) -> Face {
    let height = base::source(c).map(|s| s.frame.height).unwrap_or(0.232) * 1000.0 * scale;
    let a = base::anchors(c, Kindview::Front, 0.0);
    let chin = a.point("chin").unwrap_or(Vec3::ZERO);
    let points = a.points.iter().map(|(n, p)| (*n, (*p - chin) * height)).collect();
    let widths = a.rings.iter().map(|r| r.iter().fold(0.0f32, |m, p| m.max(p.x.abs())) * height).collect();
    let fronts = a.rings.iter().map(|r| (r.iter().fold(f32::MIN, |m, p| m.max(p.z)) - chin.z) * height).collect();
    let heights = a.ring_h.iter().map(|h| h * height).collect();
    Face { points, heights, widths, fronts }
}

fn interpolate(xs: &[f32], ys: &[f32], x: f32) -> f32 {
    if xs.is_empty() {
        return 0.0;
    }
    if x <= xs[0] {
        return ys[0];
    }
    for k in 1..xs.len() {
        if x <= xs[k] {
            let t = (x - xs[k - 1]) / (xs[k] - xs[k - 1]).max(1e-6);
            return ys[k - 1] + (ys[k] - ys[k - 1]) * t;
        }
    }
    *ys.last().expect("not empty")
}

/// Millimetres between two faces, one entry per landmark coordinate and per outline height;
/// the target's ring heights are the ones compared.
fn residuals(target: &Face, model: &Face) -> Vec<f32> {
    let mut out = Vec::new();
    for (name, p) in &target.points {
        let q = model.points.get(name).copied().unwrap_or(*p);
        out.extend((q - *p).to_array());
    }
    let half = 0.5f32.sqrt();
    for (k, h) in target.heights.iter().enumerate() {
        out.push(half * (interpolate(&model.heights, &model.widths, *h) - target.widths[k]));
        out.push(half * (interpolate(&model.heights, &model.fronts, *h) - target.fronts[k]));
    }
    out
}

/// Keeps the sliders from trading against each other for a hair's breadth: mm² per unit².
const RESTRAINT: f32 = 3.0;

/// `a x = b` by elimination with pivoting; `a` is square.
fn solve(mut a: Vec<Vec<f32>>, mut b: Vec<f32>) -> Vec<f32> {
    let n = b.len();
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs())).unwrap_or(col);
        a.swap(col, pivot);
        b.swap(col, pivot);
        let d = a[col][col];
        if d.abs() < 1e-9 {
            continue;
        }
        for row in col + 1..n {
            let f = a[row][col] / d;
            for k in col..n {
                a[row][k] -= f * a[col][k];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let sum: f32 = (row + 1..n).map(|k| a[row][k] * x[k]).sum();
        x[row] = if a[row][row].abs() < 1e-9 { 0.0 } else { (b[row] - sum) / a[row][row] };
    }
    x
}

/// Regularised least squares over the knobs, within -1..1. The slider deformations are close to
/// linear in their values, so a few Gauss-Newton steps reach the one minimum, and a second fit
/// to the rebuilt face lands where the first did.
fn fit(start: &Character, target: &Face, scale: f32) -> (Vec<Knob>, Vec<f32>, f32, f32) {
    let knobs = knobs();
    let n = knobs.len();
    let residual = |v: &[f32]| residuals(target, &face(&with_values(start, &knobs, v), scale));
    let cost = |r: &[f32], v: &[f32]| r.iter().map(|x| x * x).sum::<f32>() + RESTRAINT * v.iter().map(|x| x * x).sum::<f32>();
    let mut values = vec![0.0f32; n];
    let mut r = residual(&values);
    let before = cost(&r, &values);
    let mut best = before;
    const H: f32 = 0.1;
    for _ in 0..5 {
        let columns: Vec<Vec<f32>> = (0..n)
            .map(|k| {
                let mut v = values.clone();
                let h = if v[k] + H > 1.0 { -H } else { H };
                v[k] += h;
                residual(&v).iter().zip(&r).map(|(a, b)| (a - b) / h).collect()
            })
            .collect();
        // Knobs held at a limit, and the step for the rest.
        let mut held = vec![false; n];
        let mut next = values.clone();
        for _ in 0..n {
            let free: Vec<usize> = (0..n).filter(|&k| !held[k]).collect();
            let a: Vec<Vec<f32>> = free
                .iter()
                .map(|&i| {
                    free.iter().map(|&j| columns[i].iter().zip(&columns[j]).map(|(x, y)| x * y).sum::<f32>() + if i == j { RESTRAINT } else { 0.0 }).collect()
                })
                .collect();
            let b: Vec<f32> = free
                .iter()
                .map(|&i| {
                    let held_pull: f32 = (0..n).filter(|&j| held[j]).map(|j| columns[i].iter().zip(&columns[j]).map(|(x, y)| x * y).sum::<f32>() * (next[j] - values[j])).sum();
                    -(columns[i].iter().zip(&r).map(|(x, y)| x * y).sum::<f32>() + RESTRAINT * values[i] + held_pull)
                })
                .collect();
            let step = solve(a, b);
            for (k, &i) in free.iter().enumerate() {
                next[i] = values[i] + step[k];
            }
            let over: Vec<usize> = free.iter().copied().filter(|&i| next[i].abs() > 1.0).collect();
            if over.is_empty() {
                break;
            }
            for i in over {
                held[i] = true;
                next[i] = next[i].clamp(-1.0, 1.0);
            }
        }
        // Take the step, or as much of it as lowers the misfit.
        let mut taken = false;
        for share in [1.0f32, 0.5, 0.25] {
            let trial: Vec<f32> = values.iter().zip(&next).map(|(a, b)| (a + (b - a) * share).clamp(-1.0, 1.0)).collect();
            let rt = residual(&trial);
            let c = cost(&rt, &trial);
            if c < best - 1e-3 {
                (values, r, best, taken) = (trial, rt, c, true);
                break;
            }
        }
        if !taken {
            break;
        }
    }
    (knobs, values, before, best)
}

/// Colours for the character file, from the input's materials, made to land on the base's.
fn colours(input: &Glb, iv: Version, base_glb: &Glb, hair_grafted: bool, dressed: bool) -> (Vec<(&'static str, String)>, Value) {
    let ours = materials(input, iv);
    let theirs = materials(base_glb, Version::Zero);
    let find = |list: &[Mat], pick: &dyn Fn(&str) -> bool| list.iter().position(|m| pick(&m.name));
    let mut out = Vec::new();
    let mut how = Map::new();
    let mut note = |key: &'static str, value: [u8; 3], from: &str, out: &mut Vec<(&'static str, String)>| {
        out.push((key, hex(value)));
        how.insert(key.into(), json!({ "value": hex(value), "from": from }));
    };
    if let Some(i) = find(&ours, &|n| n.contains("_Face_00_SKIN")).or_else(|| find(&ours, &|n| n.contains("_SKIN")))
        && let Some(c) = seen(input, &ours[i]).lit
    {
        note("skin.color", c, &ours[i].name, &mut out);
    }
    if !hair_grafted {
        // The hair with the most texture shows the colour; the back hair is often plainer.
        let hair: Vec<&Mat> = ours.iter().filter(|m| m.part == "hair").collect();
        if let Some(m) = hair.iter().find(|m| m.name.contains("Hair_00_HAIR")).or(hair.first()) {
            let s = seen(input, m);
            if let Some(c) = s.lit {
                note("hair.color", c, &m.name, &mut out);
            }
            if let Some(c) = s.shade {
                note("hair.shade_color", c, &m.name, &mut out);
            }
        }
    }
    let mut extra = Map::new();
    // The iris as three bands, each written so that the base's painted iris shows the input's
    // colour there; the two-stop colours are what the base path had before, kept for comparison.
    let iris_of = |glb: &Glb, m: &Mat| m.texture.and_then(|t| texture_image(glb, t)).and_then(|i| crate::iris::bands(&i).map(|b| (i, b.map(|c| times(c, m.color)))));
    if let (Some(i), Some(j)) = (find(&ours, &|n| n.contains("EyeIris")), find(&theirs, &|n| n.contains("EyeIris")))
        && let (Some((_, want)), Some((base_iris, _))) = (iris_of(input, &ours[i]), iris_of(base_glb, &theirs[j]))
        && let Some((written, shown)) = crate::iris::fit(&base_iris, want)
    {
        let s = seen(input, &ours[i]);
        let two_stop = match (s.top, s.bottom) {
            (Some(top), Some(bottom)) => crate::iris::bands(&base::iris_painted(&base_iris, top, bottom)),
            _ => None,
        };
        let mut bands = Map::new();
        for (k, (band, _)) in crate::iris::BANDS.iter().enumerate() {
            out.push((crate::iris::KEYS[k], hex(written[k])));
            bands.insert(band.to_string(), json!({
                "input": hex(want[k]),
                "written": hex(written[k]),
                "predicted": hex(shown[k]),
                "predicted_delta_e": round(crate::metrics::difference(shown[k], want[k])),
                "two_stop_delta_e": two_stop.map(|t| round(crate::metrics::difference(t[k], want[k]))),
            }));
        }
        extra.insert("eyes.iris".into(), json!({
            "from": ours[i].name,
            "method": "three bands of the iris texture (rim, mid, highlight), each moved to the input's colour on the base's own painting; colours are refined until the painted base shows them",
            "bands": bands,
        }));
    }
    // Brows and lines are set as a flat colour over the base's own texture.
    for (key, part) in [("brows.color", "FaceBrow"), ("eyes.lash.color", "FaceEyeline")] {
        let (Some(i), Some(j)) = (find(&ours, &|n| n.contains(part)), find(&theirs, &|n| n.contains(part))) else { continue };
        let (Some(want), Some(under)) = (seen(input, &ours[i]).lit, seen(base_glb, &Mat { color: [255; 3], ..theirs[j].clone() }).lit) else { continue };
        let c: [u8; 3] = std::array::from_fn(|k| {
            let v = linear(want[k] as f32 / 255.0) / linear(under[k] as f32 / 255.0).max(0.01);
            (srgb(v) * 255.0 + 0.5) as u8
        });
        note(key, c, &ours[i].name, &mut out);
    }
    if dressed {
        how.extend(extra);
        return (out, Value::Object(how));
    }
    if let Some(i) = find(&ours, &|n| n.contains("Tops") || n.contains("Onepice") || n.contains("Onepiece"))
        .or_else(|| find(&ours, &|n| n.contains("CLOTH")))
        && let Some(c) = seen(input, &ours[i]).lit
    {
        note("outfit.color", c, &ours[i].name, &mut out);
    }
    how.extend(extra);
    (out, Value::Object(how))
}

/// Everything the character file says.
struct Estimate {
    hair: bool,
    outfit: bool,
    knobs: Vec<Knob>,
    values: Vec<f32>,
    proportions: Vec<(&'static str, f32)>,
    colours: Vec<(&'static str, String)>,
}

fn three(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

/// The character file. Paths are whole, so it builds from anywhere. Without `proportions`
/// the body is left as the base has it.
fn character_text(name: &str, input: &Path, base_vrm: &Path, e: &Estimate, proportions: bool) -> String {
    let path = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).display().to_string().replace('\\', "/");
    let file = input.file_name().map_or(String::new(), |f| f.to_string_lossy().into_owned());
    let mut out = format!(
        "# Estimated by `tametsume-character reverse` from {file}: a rebuild on a base avatar, not a copy.\n\
         # The report beside this file says how close it came and what it could not express.\nname = \"{name}\"\n\n[base]\nmodel = \"{}\"\n",
        path(base_vrm)
    );
    if e.hair {
        out += &format!("hair = \"{}\"\n", path(input));
    }
    if e.outfit {
        out += &format!("outfit = \"{}\"\n", path(input));
    }
    for (k, v) in e.knobs.iter().zip(&e.values) {
        if let Knob::Base(key) = k
            && v.abs() > 1e-4
        {
            out += &format!("{} = {}\n", key.trim_start_matches("base."), three(*v));
        }
    }
    let mut tables: BTreeMap<&str, Vec<(&str, String)>> = BTreeMap::new();
    for (key, value) in &e.colours {
        let (table, name) = key.rsplit_once('.').expect("dotted");
        tables.entry(table).or_default().push((name, format!("\"{value}\"")));
    }
    if proportions {
        for (key, value) in &e.proportions {
            let (table, name) = key.rsplit_once('.').expect("dotted");
            tables.entry(table).or_default().push((name, three(*value).to_string()));
        }
    }
    for (table, entries) in tables {
        out += &format!("\n[{table}]\n");
        for (name, value) in entries {
            out += &format!("{name} = {value}\n");
        }
    }
    let sliders: Vec<String> = e
        .knobs
        .iter()
        .zip(&e.values)
        .filter_map(|(k, v)| match k {
            Knob::Slider(i) if v.abs() > 1e-4 => Some(format!("{} = {}\n", crate::sliders::catalogue()[*i].id, three(*v))),
            _ => None,
        })
        .collect();
    if !sliders.is_empty() {
        out += "\n[sliders]\n";
        out += &sliders.concat();
    }
    out
}

/// Bone-length ratios of the input to the base, as `[proportions]` values, kept inside their
/// limits. Each entry: key, the ratio measured, the value written.
fn fit_proportions(input: &Skeleton, base: &Skeleton, head: (f32, f32)) -> Vec<(&'static str, f32, f32)> {
    let length = |s: &Skeleton, chain: &[&str]| chain.windows(2).map(|w| s.at(w[0]).distance(s.at(w[1]))).sum::<f32>();
    let ratio = |chains: &[&[&str]]| {
        let (a, b): (f32, f32) = chains.iter().map(|c| (length(input, c), length(base, c))).fold((0.0, 0.0), |s, x| (s.0 + x.0, s.1 + x.1));
        a / b.max(1e-5)
    };
    let width = |s: &Skeleton| (s.at("J_Bip_L_UpperLeg").x - s.at("J_Bip_R_UpperLeg").x).abs();
    let measured = [
        ("proportions.leg", ratio(&[&["J_Bip_L_UpperLeg", "J_Bip_L_LowerLeg", "J_Bip_L_Foot"], &["J_Bip_R_UpperLeg", "J_Bip_R_LowerLeg", "J_Bip_R_Foot"]])),
        ("proportions.torso", ratio(&[&["J_Bip_C_Spine", "J_Bip_C_Chest", "J_Bip_C_UpperChest", "J_Bip_C_Neck"]])),
        ("proportions.arm", ratio(&[&["J_Bip_L_UpperArm", "J_Bip_L_LowerArm", "J_Bip_L_Hand"], &["J_Bip_R_UpperArm", "J_Bip_R_LowerArm", "J_Bip_R_Hand"]])),
        ("proportions.shoulder", ratio(&[&["J_Bip_L_Shoulder", "J_Bip_L_UpperArm"], &["J_Bip_R_Shoulder", "J_Bip_R_UpperArm"]])),
        ("proportions.hip", width(input) / width(base).max(1e-5)),
        ("proportions.head", head.0 / head.1.max(1e-5)),
    ];
    measured
        .into_iter()
        .map(|(key, v)| {
            let hard = match crate::registry::find(key).map(|p| &p.kind) {
                Some(crate::registry::Kind::Number { hard, .. }) => *hard,
                _ => (0.5, 2.0),
            };
            (key, v, three(v.clamp(hard.0, hard.1)))
        })
        .collect()
}

// ---- Round trip ------------------------------------------------------------------------------

/// One camera of the comparison: a yaw, and whether it frames the face or the whole figure.
#[derive(Clone, Copy)]
struct Shot {
    name: &'static str,
    yaw: f32,
    body: bool,
}

const SHOTS: &[Shot] = &[
    Shot { name: "face front", yaw: 0.0, body: false },
    Shot { name: "face 3/4", yaw: 35.0, body: false },
    Shot { name: "face side", yaw: 90.0, body: false },
    Shot { name: "body front", yaw: 0.0, body: true },
    Shot { name: "body 3/4", yaw: 35.0, body: true },
    Shot { name: "body side", yaw: 90.0, body: true },
];

const CELL: (usize, usize) = (300, 375);

/// A model and the frame it is drawn in.
struct Drawn {
    model: Model,
    frame: base::Frame,
}

/// The same metric camera for every model: faces on the chin, figures on the floor. Sizes
/// follow `reference`'s head and height so two models are drawn at one scale.
fn view(d: &Drawn, shot: Shot, head_m: f32, height_m: f32, size: (usize, usize)) -> View {
    let h = d.frame.height;
    let mut v = View::face(shot.yaw, size.0, size.1);
    if shot.body {
        v.target = d.frame.to(vec3(0.0, height_m * 0.5, 0.0));
        v.half = 0.56 * height_m / h;
    } else {
        v.target = vec3(0.0, 0.41 * head_m / h, 0.0);
        v.half = 0.76 * head_m / h;
    }
    v
}

fn mask(frame: &crate::render::Frame) -> Vec<bool> {
    frame.pixels.iter().map(|p| p.part.is_some() || p.group == "outline").collect()
}

/// Where a model point lands on the screen of `v`, as the renderer projects it.
fn project(v: &View, p: Vec3) -> Vec2 {
    // The renderer's camera distance, in head heights.
    const DISTANCE: f32 = 8.0;
    let q = crate::render::camera(v.yaw, v.pitch) * (p - v.target);
    let focal = v.height as f32 / 2.0 / v.half * DISTANCE;
    let depth = (DISTANCE - q.z).max(0.1);
    vec2(v.width as f32 / 2.0 + q.x * focal / depth, v.height as f32 / 2.0 - q.y * focal / depth)
}

struct Compared {
    views: Vec<Value>,
    sheet: Image,
}

/// Every shot of one model: the plain render with what each pixel shows, and the picture.
/// One model at a time, as a renderer holds all its textures unpacked.
type Shots = Vec<(View, Image, Vec<bool>, Image)>;

fn shots(d: &Drawn, head_m: f32, height_m: f32) -> Shots {
    let renderer = Renderer::new(&d.model);
    SHOTS
        .iter()
        .map(|&shot| {
            let v = view(d, shot, head_m, height_m, CELL);
            let frame = renderer.draw(&v, |_| true, true);
            let m = mask(&frame);
            (v, frame.image, m, renderer.picture(&v))
        })
        .collect()
}

fn compare_views(a: &Shots, b: &Shots, input_face: &Character, input_height: f32) -> Compared {
    let anchors = base::anchors(input_face, Kindview::Front, 0.0);
    let eye_y = anchors.eye_y;
    let chin = anchors.point("chin").unwrap_or(Vec3::ZERO);
    let gap = 6;
    let mut sheet = Image::new(SHOTS.len() * (CELL.0 + gap) - gap, 2 * CELL.1 + gap, [20, 20, 24]);
    let mut views = Vec::new();
    for (column, (&shot, ((va, ia, ma, pa), (_, ib, mb, pb)))) in SHOTS.iter().zip(a.iter().zip(b)).enumerate() {
        let (eye, chin_px) = (project(va, vec3(0.0, eye_y, chin.z)), project(va, chin));
        let frame = crate::metrics::Frame { eye, chin: chin_px, up: vec2(0.0, -1.0), e: eye.distance(chin_px).max(1.0) };
        let s = crate::metrics::silhouette(ma, mb, CELL.0, 0, CELL.1, &frame);
        let (mut colour, mut shared) = (0.0f32, 0usize);
        for i in 0..ma.len() {
            if ma[i] && mb[i] {
                let (x, y) = (i % CELL.0, i / CELL.0);
                colour += crate::metrics::difference(ia.get(x, y), ib.get(x, y));
                shared += 1;
            }
        }
        // Pixels per metre, to give edge distances in millimetres too.
        let per_metre = CELL.1 as f32 / (2.0 * va.half * input_height);
        let e_mm = frame.e / per_metre * 1000.0;
        views.push(json!({
            "view": shot.name,
            "overlap_percent": s.as_ref().map(|s| round(s.overlap)),
            "input_only_percent": s.as_ref().map(|s| round(s.art_only)),
            "rebuilt_only_percent": s.as_ref().map(|s| round(s.model_only)),
            "edge_mean_mm": s.as_ref().map(|s| mm(s.mean / 100.0 * e_mm / 1000.0)),
            "edge_worst_mm": s.as_ref().map(|s| mm(s.worst / 100.0 * e_mm / 1000.0)),
            "edge_worst_place": s.as_ref().filter(|_| !shot.body).map(|s| s.place.clone()),
            "colour_oklab": (shared > 0).then(|| round(colour / shared as f32)),
        }));
        sheet.blit(pa, column * (CELL.0 + gap), 0);
        sheet.blit(pb, column * (CELL.0 + gap), CELL.1 + gap);
    }
    Compared { views, sheet }
}

fn landmark_report(target: &Face, model: &Face) -> Value {
    let mut per = Map::new();
    let mut list = Vec::new();
    for (name, p) in &target.points {
        if let Some(q) = model.points.get(name) {
            let d = p.distance(*q);
            per.insert(name.to_string(), json!((d as f64 * 10.0).round() / 10.0));
            list.push((name.to_string(), d));
        }
    }
    let mean = list.iter().map(|l| l.1).sum::<f32>() / list.len().max(1) as f32;
    let worst = list.iter().cloned().max_by(|a, b| a.1.total_cmp(&b.1));
    let widths: Vec<f32> = target.heights.iter().enumerate().map(|(k, h)| (interpolate(&model.heights, &model.widths, *h) - target.widths[k]).abs()).collect();
    json!({
        "measured_from": "the chin, in millimetres",
        "mean_mm": (mean as f64 * 10.0).round() / 10.0,
        "worst": worst.map(|w| json!({ "landmark": w.0, "mm": (w.1 as f64 * 10.0).round() / 10.0 })),
        "face_half_width_mean_mm": (widths.iter().sum::<f32>() as f64 / widths.len().max(1) as f64 * 10.0).round() / 10.0,
        "face_half_width_worst_mm": (widths.iter().cloned().fold(0.0, f32::max) as f64 * 10.0).round() / 10.0,
        "each_mm": per,
    })
}

/// The iris bands of two files, side by side, with the colour error of each.
fn iris_report(input: &Glb, iv: Version, rebuilt: &Glb) -> Value {
    let bands = |glb: &Glb, v: Version| {
        let m = materials(glb, v).into_iter().find(|m| m.name.contains("EyeIris"))?;
        let image = m.texture.and_then(|t| texture_image(glb, t))?;
        Some((crate::iris::bands(&image)?.map(|c| times(c, m.color)), image))
    };
    let (Some((a, ia)), Some((b, ib))) = (bands(input, iv), bands(rebuilt, Version::Zero)) else {
        return json!({ "why": "one of the files has no VRoid iris texture to compare" });
    };
    let mut per = Map::new();
    let mut errors = Vec::new();
    for (k, (band, _)) in crate::iris::BANDS.iter().enumerate() {
        let e = crate::metrics::difference(a[k], b[k]);
        errors.push(e);
        per.insert(band.to_string(), json!({ "input": hex(a[k]), "rebuilt": hex(b[k]), "delta_e": round(e) }));
    }
    // Texel by texel where both files paint the iris on one layout.
    let texels = (ia.width == ib.width && ia.height == ib.height).then(|| {
        let (mut sum, mut n) = (0.0f32, 0usize);
        for i in (0..ia.width * ia.height).step_by(7) {
            let (p, q) = (&ia.pixels[i * 4..i * 4 + 4], &ib.pixels[i * 4..i * 4 + 4]);
            if p[3] > 128 && q[3] > 128 {
                sum += crate::metrics::difference([p[0], p[1], p[2]], [q[0], q[1], q[2]]);
                n += 1;
            }
        }
        round(sum / n.max(1) as f32)
    });
    json!({
        "measured_on": "the iris textures, in OKLab delta E (x100); bands are fractions of the iris's height: rim 0.05-0.35, mid 0.35-0.65, highlight 0.65-0.95",
        "bands": per,
        "worst_band_delta_e": round(errors.iter().cloned().fold(0.0, f32::max)),
        "texel_mean_delta_e": texels,
    })
}

/// The painted mouth line of a model, seen straight on from close: its length, and at the left
/// corner, the centre and the right corner its thickness, how much darker than the skin it is
/// and its colour.
pub(crate) struct MouthLine {
    pub(crate) length_mm: f32,
    pub(crate) parts: Vec<(&'static str, f32, f32, [u8; 3])>,
}

fn mouth_line(model: &Model, mouth: Vec3, head_mm: f32) -> Option<MouthLine> {
    const HALF: f32 = 0.06;
    let mut v = View::face(0.0, 480, 240);
    v.target = mouth;
    v.half = HALF;
    let picture = Renderer::new(model).picture(&v);
    let mm_per_px = 2.0 * HALF * head_mm / v.height as f32;
    let light = |x: usize, y: usize| {
        let p = picture.get(x, y);
        0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32
    };
    let mut all: Vec<f32> = (0..v.height).flat_map(|y| (0..v.width).map(move |x| (x, y))).map(|(x, y)| light(x, y)).collect();
    all.sort_by(f32::total_cmp);
    let skin = all[all.len() * 3 / 4];
    // Line pixels in the band round the mouth point; columns from the centre out to where the line stops.
    let (cx, cy) = (v.width / 2, v.height / 2);
    let rows = cy.saturating_sub(40)..(cy + 40).min(v.height);
    let column = |x: usize| rows.clone().filter(|&y| light(x, y) < skin - 20.0).collect::<Vec<_>>();
    let mut ends = [cx, cx];
    for (k, step) in [(0usize, -1isize), (1, 1)] {
        let mut x = cx as isize;
        let mut gap = 0;
        while x > 0 && (x as usize) < v.width - 1 && gap < 6 {
            x += step;
            if column(x as usize).is_empty() { gap += 1 } else { gap = 0; ends[k] = x as usize; }
        }
    }
    if ends[1] <= ends[0] + 4 {
        return None;
    }
    let width = (ends[1] - ends[0]) as f32;
    let span = |a: f32, b: f32| ((ends[0] as f32 + a * width) as usize)..((ends[0] as f32 + b * width) as usize).max((ends[0] as f32 + a * width) as usize + 1);
    let parts = [("left", span(0.0, 0.2)), ("centre", span(0.35, 0.65)), ("right", span(0.8, 1.0))]
        .into_iter()
        .map(|(name, xs)| {
            let (mut thick, mut dark, mut cols) = (0.0, 0.0, 0usize);
            let mut channels: [Vec<u8>; 3] = Default::default();
            for x in xs {
                let ys = column(x);
                if ys.is_empty() {
                    continue;
                }
                thick += ys.len() as f32;
                cols += 1;
                for &y in &ys {
                    dark += (skin - light(x, y)) / skin.max(1.0);
                    let p = picture.get(x, y);
                    for c in 0..3 {
                        channels[c].push(p[c]);
                    }
                }
            }
            let n = channels[0].len().max(1);
            let colour: [u8; 3] = std::array::from_fn(|c| {
                let list = &mut channels[c];
                list.sort_unstable();
                list.get(list.len() / 2).copied().unwrap_or(0)
            });
            (name, thick / cols.max(1) as f32 * mm_per_px, dark / n as f32, colour)
        })
        .collect();
    Some(MouthLine { length_mm: width * mm_per_px, parts })
}

/// The tint that brings the base's mouth line, as rendered, to the input's colour: the ratio of
/// the two lines' colours, averaged over the corners and centre. A tint only darkens, so a
/// channel the input shows lighter stays as the base paints it.
pub(crate) fn mouth_tint(input: &MouthLine, base: &MouthLine) -> ([u8; 3], bool) {
    let lin = |v: u8| linear(v as f32 / 255.0);
    let ratio: [f32; 3] = std::array::from_fn(|c| input.parts.iter().zip(&base.parts).map(|(a, b)| lin(a.3[c]) / lin(b.3[c]).max(0.005)).sum::<f32>() / input.parts.len().max(1) as f32);
    (ratio.map(|r| (srgb(r.min(1.0)) * 255.0 + 0.5) as u8), ratio.iter().any(|r| *r > 1.05))
}

pub(crate) fn mouth_report(a: Option<&MouthLine>, b: Option<&MouthLine>) -> Value {
    let (Some(a), Some(b)) = (a, b) else { return json!({ "why": "no painted mouth line was found in one of the faces" }) };
    let side = |m: &MouthLine| -> Value {
        json!({
            "length_mm": mm(m.length_mm / 1000.0),
            "parts": m.parts.iter().map(|(n, t, d, c)| json!({ "part": n, "thickness_mm": mm(t / 1000.0), "darkness": round(*d), "colour": hex(*c) })).collect::<Vec<_>>(),
        })
    };
    let parts: Vec<Value> = a
        .parts
        .iter()
        .zip(&b.parts)
        .map(|(p, q)| json!({ "part": p.0, "thickness_mm": mm((q.1 - p.1) / 1000.0), "darkness": round(q.2 - p.2), "colour_delta_e": round(crate::metrics::difference(p.3, q.3)) }))
        .collect();
    json!({
        "measured_on": "a close render of each face straight on, centred on its own mouth; darkness is the share of the skin's brightness the line takes away",
        "input": side(a),
        "rebuilt": side(b),
        "difference": { "length_mm": mm((b.length_mm - a.length_mm) / 1000.0), "parts": parts },
    })
}

fn bone_report(input: &Skeleton, rebuilt: &Skeleton) -> Value {
    let (a, b) = (input.lengths(), rebuilt.lengths());
    let mut rows = Vec::new();
    for (joint, la) in &a {
        if let Some(lb) = b.get(joint) {
            rows.push((joint.clone(), (lb - la) * 1000.0, (lb - la) / la.max(1e-4) * 100.0));
        }
    }
    let body: Vec<&(String, f32, f32)> = rows.iter().filter(|r| JOINTS.iter().any(|j| j.0 == r.0)).collect();
    let mean = body.iter().map(|r| r.1.abs()).sum::<f32>() / body.len().max(1) as f32;
    let worst = body.iter().max_by(|x, y| x.1.abs().total_cmp(&y.1.abs()));
    json!({
        "body_bones": body.len(),
        "mean_abs_mm": (mean as f64 * 10.0).round() / 10.0,
        "mean_abs_percent": round(body.iter().map(|r| r.2.abs()).sum::<f32>() / body.len().max(1) as f32),
        "worst": worst.map(|w| json!({ "bone": w.0, "mm": (w.1 as f64 * 10.0).round() / 10.0, "percent": round(w.2) })),
        "hips_height_mm": [mm(input.at("J_Bip_C_Hips").y), mm(rebuilt.at("J_Bip_C_Hips").y)],
        "head_height_mm": [mm(input.at("J_Bip_C_Head").y), mm(rebuilt.at("J_Bip_C_Head").y)],
    })
}

// ---- The command -----------------------------------------------------------------------------

pub struct Reversed {
    pub report: Value,
    /// Why no editable file was written, when the licence forbids one.
    pub refused: Option<String>,
    /// What was asked and could not be done (a skeleton that does not map, an estimate that
    /// could not be made). The report says the same under `failed`.
    pub failed: Vec<String>,
    pub written: Vec<PathBuf>,
}

fn write(path: &Path, bytes: &[u8], written: &mut Vec<PathBuf>) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    written.push(path.to_path_buf());
    Ok(())
}

fn file_name(input: &Path) -> Result<String, String> {
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let name: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    let name = if name.is_empty() { "model".to_string() } else { name };
    crate::safe_name(&name)?;
    Ok(name)
}

/// Read `input`, write what can be recovered into `out`, and with `base_vrm` estimate a
/// rebuild and score it.
pub fn run(input: &Path, out: &Path, base_vrm: Option<&Path>) -> Result<Reversed, String> {
    let start = std::time::Instant::now();
    let (glb, version) = open(input)?;
    let name = file_name(input)?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut written = Vec::new();
    let (licence, refused) = licence(&glb, version);
    let mut report = json!({
        "input": input.display().to_string(),
        "name": name,
        "vrm": version.name(),
        "licence": licence,
        "inventory": inventory(&glb, version),
    });
    let report_path = out.join("report.json");
    if let Some(why) = &refused {
        report["refused"] = format!("no editable file was written: {why}").into();
        write(&report_path, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?.as_bytes(), &mut written)?;
        return Ok(Reversed { report, refused, written, failed: Vec::new() });
    }

    // ---- Exact.
    let skeleton = skeleton(&glb, version);
    let input_character = on(input, None);
    let face_source = if version == Version::Zero { base::source(&input_character).map(|s| s.frame) } else { Err("the face reader handles VRM 0.x only".into()) };
    let extent = mesh_extent(&glb);
    let mut exact = json!({
        "expressions": expressions(&glb, version),
        "blend_shapes": blend_shapes(&glb),
        "springs": springs(&glb, version),
        "materials": materials_report(&glb, &materials(&glb, version)),
    });
    if !skeleton.problems.is_empty() {
        exact["skeleton"] = json!({
            "file": null,
            "code": "skeleton_unmappable",
            "problems": skeleton.problems,
            "message": "the humanoid cannot be read as a body; no .skel.json was written and nothing is estimated",
        });
    } else if skeleton.missing.is_empty() {
        let path = out.join(format!("{name}.skel.json"));
        write(&path, serde_json::to_string_pretty(&skeleton.file()).map_err(|e| e.to_string())?.as_bytes(), &mut written)?;
        exact["skeleton"] = json!({ "file": path.display().to_string(), "joints": skeleton.joints.len(), "filled": skeleton.filled });
        let head = face_source.as_ref().ok().map(|f| (f.chin_y, f.chin_y + f.height));
        exact["proportions"] = proportions(&skeleton, extent, head);
    } else {
        exact["skeleton"] = json!({
            "file": null,
            "code": "skeleton_incomplete",
            "missing": skeleton.missing,
            "message": "the humanoid lacks bones the motion tool needs; no .skel.json was written",
        });
    }
    if version == Version::Zero && skeleton.missing.is_empty() && skeleton.problems.is_empty() {
        let sidecar = std::panic::catch_unwind(|| crate::body::sidecar(&glb, &crate::body::Body::default()));
        match sidecar {
            Ok(v) if v["volumes"].as_array().is_some_and(|l| !l.is_empty()) => {
                let path = out.join(format!("{name}.body.json"));
                write(&path, v.to_string().as_bytes(), &mut written)?;
                exact["body_volumes"] = json!({ "file": path.display().to_string(), "volumes": v["volumes"].as_array().map_or(0, Vec::len), "total_mass_kg": v["total_mass_kg"] });
            }
            _ => exact["body_volumes"] = json!({ "file": null, "why": "the body volumes could not be fitted to this skin" }),
        }
    } else {
        exact["body_volumes"] = json!({ "file": null, "why": "body volumes are read from VRM 0.x avatars with a full humanoid only" });
    }
    report["exact"] = exact;

    // ---- Estimated.
    let mut not_recovered: Vec<Value> = Vec::new();
    // What the run could not do that was asked of it: the command fails on these.
    let mut failed: Vec<String> = Vec::new();
    if !skeleton.problems.is_empty() {
        failed.push(format!("the skeleton cannot be mapped: {}", skeleton.problems.join("; ")));
    } else if !skeleton.missing.is_empty() {
        failed.push(format!("the humanoid lacks {}; no .skel.json was written", skeleton.missing.join(", ")));
    }
    let why_not = match (base_vrm, &face_source) {
        (_, _) if !skeleton.problems.is_empty() => Some("the skeleton cannot be mapped, so no body could be rebuilt from it".to_string()),
        (None, _) => Some("no base avatar: give `--base <a VRoid VRM 0.x>` to estimate a character file".to_string()),
        (_, Err(e)) => Some(format!("the face cannot be read, so it cannot be fitted: {e}")),
        _ => None,
    };
    if let Some(why) = why_not {
        if base_vrm.is_some() && skeleton.problems.is_empty() {
            failed.push(format!("no character file was estimated: {why}"));
        }
        report["estimated"] = json!({ "toml": null, "why": why });
        report["failed"] = json!(failed);
        not_recovered.push(json!({ "what": "everything estimated", "why": why }));
        report["not_recovered"] = not_recovered.into();
        report["ms"] = (start.elapsed().as_millis() as u64).into();
        write(&report_path, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?.as_bytes(), &mut written)?;
        return Ok(Reversed { report, refused: None, written, failed });
    }
    let base_vrm = base_vrm.expect("checked");
    let input_frame = face_source.expect("checked");
    let (base_glb, base_version) = open(base_vrm)?;
    if base_version != Version::Zero {
        return Err(format!("{}: the base must be a VRM 0.x VRoid avatar", base_vrm.display()));
    }
    // The input's own hair and clothes, if the licences let the base take them.
    let with_hair = on(base_vrm, Some(input));
    let (hair, hair_note) = match base::source(&with_hair) {
        Ok(_) => (true, "the input's own hair (mesh, bones and springs), moved with the head".to_string()),
        Err(e) => (false, format!("not taken from the input: {e}")),
    };
    if !hair {
        not_recovered.push(json!({ "what": "hair shape", "why": hair_note.clone() + "; the base's own hair is kept, recoloured" }));
    }
    let outfit_check = if base::licence(&base_glb) != base::licence(&glb) {
        Err("the two files carry different licence terms; the result could not state one honestly".to_string())
    } else {
        derivatives(&glb, version)
    };
    let outfit = outfit_check.is_ok() && skeleton.missing.is_empty();
    let outfit_note = match &outfit_check {
        Ok(()) => "the input's own clothes (meshes, materials, weights and their spring bones), carried onto the fitted skeleton".to_string(),
        Err(e) => format!("not taken from the input: {e}"),
    };
    if !outfit {
        not_recovered.push(json!({ "what": "outfit, shoes and accessories", "why": outfit_note.clone() + "; the base's own are kept and only the colour of the top is repainted" }));
    }
    let start_character = if hair { with_hair } else { on(base_vrm, None) };
    let base_skeleton = self::skeleton(&base_glb, Version::Zero);
    let base_frame = base::source(&start_character)?.frame;
    let fitted_proportions = fit_proportions(&skeleton, &base_skeleton, (input_frame.height, base_frame.height));
    let head_scale = fitted_proportions.iter().find(|p| p.0 == "proportions.head").map_or(1.0, |p| p.2);
    let target = face(&input_character, 1.0);
    let (knobs, values, before, after) = fit(&start_character, &target, head_scale);
    let (mut colour_list, mut colour_report) = colours(&glb, version, &base_glb, hair, outfit);
    // The mouth line as each face renders it; the base's, tinted, should show the input's colour.
    let mouth_of = |c: &Character| base::anchors(c, Kindview::Front, 0.0).point("mouth");
    let input_mouth = {
        let model = base::model(&input_character, &glb)?;
        mouth_of(&input_character).and_then(|p| mouth_line(&model, p, input_frame.height * 1000.0))
    };
    let base_mouth = {
        let model = base::model(&start_character, &base::assemble(&start_character)?)?;
        mouth_of(&start_character).and_then(|p| mouth_line(&model, p, base_frame.height * 1000.0))
    };
    if let (Some(a), Some(b)) = (&input_mouth, &base_mouth) {
        let (tint, lighter) = mouth_tint(a, b);
        let changes = crate::metrics::difference(tint, [255; 3]) > 1.0;
        if changes {
            colour_list.push(("mouth.lip_color", hex(tint)));
        }
        colour_report["mouth.lip_color"] = json!({
            "value": changes.then(|| hex(tint)),
            "from": "the mouth line as rendered, input against the base, corners and centre",
            "why": match (changes, lighter) {
                (_, true) => Some("the input's line is lighter than the base's in some channel; a tint only darkens, so that channel stays"),
                (false, false) => Some("the base's painted mouth already shows the input's colour"),
                _ => None,
            },
        });
    }
    let estimate = Estimate {
        hair,
        outfit,
        knobs,
        values,
        proportions: fitted_proportions.iter().map(|p| (p.0, p.2)).collect(),
        colours: colour_list,
    };
    let rebuilt_name = format!("{name}_rebuilt");
    let toml_path = out.join(format!("{rebuilt_name}.toml"));
    write(&toml_path, character_text(&rebuilt_name, input, base_vrm, &estimate, true).as_bytes(), &mut written)?;
    let fitted: Map<String, Value> =
        estimate.knobs.iter().zip(&estimate.values).filter(|(_, v)| v.abs() > 1e-4).map(|(k, v)| (k.name(), json!(round(*v)))).collect();
    let at_limit: Vec<String> = estimate.knobs.iter().zip(&estimate.values).filter(|(_, v)| v.abs() >= 0.999).map(|(k, _)| k.name()).collect();
    report["estimated"] = json!({
        "toml": toml_path.display().to_string(),
        "base": base_vrm.display().to_string(),
        "hair": hair_note,
        "outfit": outfit_note,
        "proportions": fitted_proportions.iter().map(|p| json!({ "key": p.0, "measured": round(p.1), "written": p.2 })).collect::<Vec<_>>(),
        "fit": {
            "method": "regularised least squares (Gauss-Newton) over the base.* face values and the sliders that move a base face, -1..1, against face landmarks and the face outline from the chin up; the head scale comes from the skeleton",
            "misfit_mm2": [round(before), round(after)],
            "values": fitted,
            "at_limit": at_limit,
        },
        "colours": colour_report,
    });

    // ---- Round trip: the written file through `build`, read back from what it wrote.
    let built = crate::build(&toml_path, out)?;
    let built_vrm = PathBuf::from(built.report["model"].as_str().ok_or("build wrote no model")?);
    written.push(built_vrm.clone());
    let built_glb = Glb::read(&built_vrm)?;
    let built_character = on(&built_vrm, None);
    let built_frame = base::source(&built_character)?.frame;
    let height_m = extent.map_or(1.6, |e| e.1.y - e.0.y.min(0.0));
    let input_shots = shots(&Drawn { model: base::model(&input_character, &glb)?, frame: input_frame }, input_frame.height, height_m);
    let built_model = base::model(&built_character, &built_glb)?;
    let built_mouth = mouth_of(&built_character).and_then(|p| mouth_line(&built_model, p, built_frame.height * 1000.0));
    let after_shots = shots(&Drawn { model: built_model, frame: built_frame }, input_frame.height, height_m);
    let compared = compare_views(&input_shots, &after_shots, &input_character, input_frame.height);
    drop(after_shots);
    // The same file without `[proportions]`, to show what they bring.
    let plain = Character::parse(&character_text(&rebuilt_name, input, base_vrm, &estimate, false))?;
    let mut plain_glb = base::assemble(&plain)?;
    crate::refit::apply(&mut plain_glb, &plain)?;
    let plain_shots = shots(&Drawn { model: base::model(&plain, &plain_glb)?, frame: base_frame }, input_frame.height, height_m);
    let plain_views = compare_views(&input_shots, &plain_shots, &input_character, input_frame.height).views;
    drop((plain_shots, input_shots));
    let sheet_path = out.join("roundtrip.png");
    write(&sheet_path, &compared.sheet.png()?, &mut written)?;
    let rebuilt_face = face(&built_character, 1.0);
    let landmarks = landmark_report(&target, &rebuilt_face);
    let rebuilt_skeleton = self::skeleton(&built_glb, Version::Zero);
    let bones = bone_report(&skeleton, &rebuilt_skeleton);
    let body_overlap = |views: &[Value]| -> Vec<Value> { views.iter().filter(|v| v["view"].as_str().is_some_and(|n| n.starts_with("body"))).map(|v| v["overlap_percent"].clone()).collect() };
    report["roundtrip"] = json!({
        "built": built_vrm.display().to_string(),
        "sheet": sheet_path.display().to_string(),
        "sheet_layout": "top row the input, bottom row the rebuild; columns face front, 3/4, side, then the whole figure front, 3/4, side; one metric scale, faces aligned on the chin, figures on the floor",
        "views": compared.views,
        "landmarks": landmarks,
        "skeleton": bones,
        "proportions_effect": {
            "bone_mean_abs_mm": [bone_report(&skeleton, &base_skeleton)["mean_abs_mm"].clone(), bones["mean_abs_mm"].clone()],
            "body_overlap_percent": [body_overlap(&plain_views), body_overlap(&compared.views)],
            "order": "without [proportions], with them",
        },
        "rebuilt_proportions": proportions(&rebuilt_skeleton, mesh_extent(&built_glb), Some((built_frame.chin_y, built_frame.chin_y + built_frame.height))),
        "iris": iris_report(&glb, version, &built_glb),
        "mouth_line": mouth_report(input_mouth.as_ref(), built_mouth.as_ref()),
    });
    // Painted features measured, not only listed.
    let mouth = &report["roundtrip"]["mouth_line"]["difference"];
    let off: Vec<String> = mouth["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let (t, e) = (p["thickness_mm"].as_f64().unwrap_or(0.0), p["colour_delta_e"].as_f64().unwrap_or(0.0));
            (t.abs() > 0.3 || e > 3.0).then(|| format!("{} {t:+} mm thick, colour {e} delta E", p["part"].as_str().unwrap_or("?")))
        })
        .chain(mouth["length_mm"].as_f64().filter(|l| l.abs() > 1.0).map(|l| format!("length {l:+} mm")))
        .collect();
    if !off.is_empty() {
        not_recovered.push(json!({ "what": "mouth line", "why": format!("the base's painted mouth is drawn differently ({}); only its colour can be set", off.join("; ")) }));
    }
    let worst_iris = report["roundtrip"]["iris"]["worst_band_delta_e"].as_f64().unwrap_or(0.0);
    if worst_iris > 3.0 {
        not_recovered.push(json!({ "what": "iris colour", "why": format!("an iris band is still {worst_iris} delta E off: the base's iris painting cannot show the input's colour there") }));
    }

    // ---- What the file cannot say.
    let bone_mm = report["roundtrip"]["skeleton"]["mean_abs_mm"].as_f64().unwrap_or(0.0);
    if bone_mm > 1.0 {
        not_recovered.push(json!({
            "what": "body proportions",
            "why": format!("bone lengths still differ by {bone_mm} mm on average: [proportions] scales leg, torso, arm, collarbone, hip spacing and head, not the neck, hands, feet or each side apart"),
        }));
    }
    for p in fitted_proportions.iter().filter(|p| (p.1 - p.2).abs() > 0.002) {
        not_recovered.push(json!({ "what": p.0, "why": format!("measured {:.3}, beyond what the value accepts; written as {}", p.1, p.2) }));
    }
    for (name, d) in landmarks["each_mm"].as_object().into_iter().flatten() {
        if d.as_f64().unwrap_or(0.0) > 2.0 {
            not_recovered.push(json!({ "what": format!("face landmark `{name}`"), "why": format!("still {d} mm off after the fit: no face value or slider moves it there without moving others further") }));
        }
    }
    for what in [
        ("painted features", "eye, iris, brow, eyeline, mouth and cheek textures stay the base's; their colours are carried over (the iris band by band, the mouth line as a tint), not their drawing"),
        ("expressions", "the rebuilt file keeps the base's expressions and morph targets; the input's are listed under `exact`"),
        ("spring bones", "the base's own are kept, except those that come with grafted hair and clothes"),
        ("shading", "MToon shade, rim and outline settings are not written by the forward path; the input's are listed under `exact.materials`"),
        ("body volumes", "bust, waist and limb shape could be set with `[body]`, but the fit does not estimate them"),
    ] {
        not_recovered.push(json!({ "what": what.0, "why": what.1 }));
    }
    report["not_recovered"] = not_recovered.into();
    report["failed"] = json!(failed);
    report["ms"] = (start.elapsed().as_millis() as u64).into();
    write(&report_path, serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?.as_bytes(), &mut written)?;
    Ok(Reversed { report, refused: None, written, failed })
}
