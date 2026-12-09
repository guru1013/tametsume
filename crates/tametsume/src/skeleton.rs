//! A humanoid in its T-pose: feet at y = 0, facing -Z, right hand toward +X. Joints carry
//! VRoid's `J_Bip_*` names; a VRM file maps its own bones onto them.

use glam::{Mat4, Quat, Vec3};
use serde_json::Value;

macro_rules! bones {
    ($($id:ident = $name:literal, $parent:expr, $pos:expr;)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[derive(Clone, Copy)]
        pub enum Bone { $($id),* }
        pub const NAMES: &[&str] = &[$($name),*];
        pub const PARENTS: &[i32] = &[$($parent),*];
        const REST: &[[f32; 3]] = &[$($pos),*];
    };
}

// Parents always come before children.
bones! {
    Hips = "J_Bip_C_Hips", -1, [0.00, 0.91, 0.00];
    Spine = "J_Bip_C_Spine", 0, [0.00, 0.96, -0.02];
    Chest = "J_Bip_C_Chest", 1, [0.00, 1.07, -0.02];
    UpperChest = "J_Bip_C_UpperChest", 2, [0.00, 1.18, 0.00];
    Neck = "J_Bip_C_Neck", 3, [0.00, 1.31, 0.03];
    Head = "J_Bip_C_Head", 4, [0.00, 1.39, 0.03];
    LShoulder = "J_Bip_L_Shoulder", 3, [-0.02, 1.29, 0.03];
    LUpperArm = "J_Bip_L_UpperArm", 6, [-0.11, 1.27, 0.03];
    LLowerArm = "J_Bip_L_LowerArm", 7, [-0.33, 1.27, 0.03];
    LHand = "J_Bip_L_Hand", 8, [-0.54, 1.27, 0.03];
    RShoulder = "J_Bip_R_Shoulder", 3, [0.02, 1.29, 0.03];
    RUpperArm = "J_Bip_R_UpperArm", 10, [0.11, 1.27, 0.03];
    RLowerArm = "J_Bip_R_LowerArm", 11, [0.33, 1.27, 0.03];
    RHand = "J_Bip_R_Hand", 12, [0.54, 1.27, 0.03];
    LUpperLeg = "J_Bip_L_UpperLeg", 0, [-0.08, 0.87, 0.00];
    LLowerLeg = "J_Bip_L_LowerLeg", 14, [-0.08, 0.52, 0.01];
    LFoot = "J_Bip_L_Foot", 15, [-0.08, 0.10, 0.03];
    LToe = "J_Bip_L_ToeBase", 16, [-0.08, 0.04, -0.08];
    RUpperLeg = "J_Bip_R_UpperLeg", 0, [0.08, 0.87, 0.00];
    RLowerLeg = "J_Bip_R_LowerLeg", 18, [0.08, 0.52, 0.01];
    RFoot = "J_Bip_R_Foot", 19, [0.08, 0.10, 0.03];
    RToe = "J_Bip_R_ToeBase", 20, [0.08, 0.04, -0.08];
    // Fingers: left hand then right, five fingers of three joints each.
    LThumb1 = "J_Bip_L_Thumb1", 9, [-0.548, 1.260, 0.015];
    LThumb2 = "J_Bip_L_Thumb2", 22, [-0.580, 1.257, -0.013];
    LThumb3 = "J_Bip_L_Thumb3", 23, [-0.602, 1.257, -0.030];
    LIndex1 = "J_Bip_L_Index1", 9, [-0.605, 1.270, 0.010];
    LIndex2 = "J_Bip_L_Index2", 25, [-0.637, 1.270, 0.010];
    LIndex3 = "J_Bip_L_Index3", 26, [-0.658, 1.270, 0.010];
    LMiddle1 = "J_Bip_L_Middle1", 9, [-0.607, 1.270, 0.028];
    LMiddle2 = "J_Bip_L_Middle2", 28, [-0.642, 1.270, 0.028];
    LMiddle3 = "J_Bip_L_Middle3", 29, [-0.664, 1.270, 0.028];
    LRing1 = "J_Bip_L_Ring1", 9, [-0.605, 1.270, 0.045];
    LRing2 = "J_Bip_L_Ring2", 31, [-0.637, 1.270, 0.045];
    LRing3 = "J_Bip_L_Ring3", 32, [-0.658, 1.270, 0.045];
    LLittle1 = "J_Bip_L_Little1", 9, [-0.601, 1.270, 0.060];
    LLittle2 = "J_Bip_L_Little2", 34, [-0.628, 1.270, 0.060];
    LLittle3 = "J_Bip_L_Little3", 35, [-0.645, 1.270, 0.060];
    RThumb1 = "J_Bip_R_Thumb1", 13, [0.548, 1.260, 0.015];
    RThumb2 = "J_Bip_R_Thumb2", 37, [0.580, 1.257, -0.013];
    RThumb3 = "J_Bip_R_Thumb3", 38, [0.602, 1.257, -0.030];
    RIndex1 = "J_Bip_R_Index1", 13, [0.605, 1.270, 0.010];
    RIndex2 = "J_Bip_R_Index2", 40, [0.637, 1.270, 0.010];
    RIndex3 = "J_Bip_R_Index3", 41, [0.658, 1.270, 0.010];
    RMiddle1 = "J_Bip_R_Middle1", 13, [0.607, 1.270, 0.028];
    RMiddle2 = "J_Bip_R_Middle2", 43, [0.642, 1.270, 0.028];
    RMiddle3 = "J_Bip_R_Middle3", 44, [0.664, 1.270, 0.028];
    RRing1 = "J_Bip_R_Ring1", 13, [0.605, 1.270, 0.045];
    RRing2 = "J_Bip_R_Ring2", 46, [0.637, 1.270, 0.045];
    RRing3 = "J_Bip_R_Ring3", 47, [0.658, 1.270, 0.045];
    RLittle1 = "J_Bip_R_Little1", 13, [0.601, 1.270, 0.060];
    RLittle2 = "J_Bip_R_Little2", 49, [0.628, 1.270, 0.060];
    RLittle3 = "J_Bip_R_Little3", 50, [0.645, 1.270, 0.060];
}

/// The joints every skeleton file must provide; the fingers after them are optional.
pub const BODY: usize = 22;
pub const COUNT: usize = 52;

/// Bones the assembled character carries beside the humanoid ones, each turning half way from
/// the hips to a thigh: a raised knee keeps the groin round instead of flattening it into a
/// crease. Each hangs from its thigh, at the hip joint. Clips carry their tracks after the 52, so
/// a game drives them as any other bone; a player that ignores them leaves them with the thigh.
pub const HELPERS: [(&str, Bone); 2] = [("J_Sec_L_HipHelper", Bone::LUpperLeg), ("J_Sec_R_HipHelper", Bone::RUpperLeg)];

/// The hip helpers' world turns from the T-pose, given every bone's.
pub fn helper_turns(rotation: &[Quat; COUNT]) -> [Quat; 2] {
    HELPERS.map(|(_, thigh)| {
        let hips = rotation[Bone::Hips as usize];
        let mut to = rotation[thigh as usize];
        if hips.dot(to) < 0.0 {
            to = -to;
        }
        hips.slerp(to, 0.5).normalize()
    })
}

/// Index of a finger joint. `side` 0 is left; `finger` 0 is the thumb.
pub fn finger(side: usize, finger: usize, joint: usize) -> usize {
    BODY + side * 15 + finger * 3 + joint
}

#[derive(Clone)]
pub struct Skeleton {
    pub rest: [Vec3; COUNT],
    /// Thickness and mass, when the character came with a body file.
    pub volumes: Option<crate::volumes::Volumes>,
}

impl Default for Skeleton {
    fn default() -> Self {
        let mut rest = [Vec3::ZERO; COUNT];
        for (out, p) in rest.iter_mut().zip(REST) {
            *out = Vec3::from_array(*p);
        }
        Self { rest, volumes: None }
    }
}

impl Skeleton {
    /// A character file: `.vrm` / `.glb`, or the joint positions as JSON.
    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let loaded = if bytes.starts_with(b"glTF") {
            joints_of(&bytes).and_then(Self::from_joints)
        } else {
            std::str::from_utf8(&bytes).map_err(|e| e.to_string()).and_then(Self::load)
        };
        let mut loaded = loaded.map_err(|e| format!("{}: {e}", path.display()))?;
        // A character tool's body file sits beside the model, under the same name.
        let body = path.with_extension("body.json");
        if body.exists() {
            let fail = |e: String| format!("{}: {e}", body.display());
            let text = std::fs::read_to_string(&body).map_err(|e| fail(e.to_string()))?;
            loaded.volumes = Some(crate::volumes::Volumes::parse(&text).map_err(fail)?);
        }
        Ok(loaded)
    }

    /// `{"J_Bip_C_Hips": [x, y, z], ...}`.
    pub fn load(text: &str) -> Result<Self, String> {
        let map: Joints = serde_json::from_str(text).map_err(|e| e.to_string())?;
        // Joint positions written down by hand or by another tool must face the same way:
        // turned round, every pose still compiles and every one is wrong.
        let (left, right) = (map.get(NAMES[Bone::LHand as usize]), map.get(NAMES[Bone::RHand as usize]));
        if let (Some(l), Some(r)) = (left, right)
            && r[0] < l[0]
        {
            return Err("the skeleton faces +Z (its right hand is toward -X); turn it half round, \
                        negating x and z, or give the .vrm file itself"
                .into());
        }
        Self::from_joints(map)
    }

    fn from_joints(map: Joints) -> Result<Self, String> {
        let mut skeleton = Self::default();
        let reference = Self::default();
        for (i, name) in NAMES.iter().enumerate() {
            match map.get(*name) {
                Some(p) => skeleton.rest[i] = Vec3::from_array(*p),
                None if i < BODY => return Err(format!("skeleton is missing bone `{name}`")),
                // A missing finger is the built-in one, sized to this arm.
                None => {
                    let hand = if i < BODY + 15 { Bone::LHand } else { Bone::RHand } as usize;
                    let size = skeleton.offset(hand).length() / reference.offset(hand).length();
                    skeleton.rest[i] = skeleton.rest[hand] + (reference.rest[i] - reference.rest[hand]) * size;
                }
            }
        }
        Ok(skeleton)
    }

    pub fn offset(&self, bone: usize) -> Vec3 {
        self.rest[bone] - self.rest[PARENTS[bone] as usize]
    }
}

type Joints = std::collections::HashMap<String, [f32; 3]>;

/// The VRM humanoid name of a `J_Bip_*` joint. VRM 0 calls the three thumb joints
/// proximal, intermediate and distal; VRM 1 calls them metacarpal, proximal and distal.
pub(crate) fn vrm_name(joint: &str, vrm1: bool) -> String {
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
    let segment = number.map_or("", |n| match (part == "Thumb" && vrm1, n) {
        (true, '1') => "Metacarpal",
        (true, '2') | (false, '1') => "Proximal",
        (false, '2') => "Intermediate",
        _ => "Distal",
    });
    let name = format!("{side}{part}{segment}");
    // `hips`, `upperChest`: no side means the name starts small.
    let mut chars = name.chars();
    chars.next().map_or(String::new(), |c| c.to_ascii_lowercase().to_string() + chars.as_str())
}

/// T-pose joint positions of a binary glTF, turned to face -Z.
fn joints_of(bytes: &[u8]) -> Result<Joints, String> {
    let word = |at: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let json = word(12)
        .and_then(|length| bytes.get(20..20 + length))
        .ok_or("not a binary glTF file")?;
    let gltf: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
    let nodes = gltf["nodes"].as_array().ok_or("the file has no nodes")?;

    let mut parent = vec![None; nodes.len()];
    for (i, node) in nodes.iter().enumerate() {
        for child in node["children"].as_array().into_iter().flatten() {
            if let Some(slot) = child.as_u64().and_then(|c| parent.get_mut(c as usize)) {
                *slot = Some(i);
            }
        }
    }
    let local = |node: &Value| {
        let list = |key: &str| -> Option<Vec<f32>> {
            node[key].as_array().map(|a| a.iter().filter_map(|v| v.as_f64()).map(|v| v as f32).collect())
        };
        if let Some(m) = list("matrix").filter(|m| m.len() == 16) {
            return Mat4::from_cols_slice(&m);
        }
        let vec3 = |key: &str, or: Vec3| list(key).filter(|v| v.len() == 3).map_or(or, |v| Vec3::new(v[0], v[1], v[2]));
        let turn = list("rotation")
            .filter(|v| v.len() == 4)
            .map_or(Quat::IDENTITY, |v| Quat::from_xyzw(v[0], v[1], v[2], v[3]));
        Mat4::from_scale_rotation_translation(vec3("scale", Vec3::ONE), turn, vec3("translation", Vec3::ZERO))
    };
    let position = |mut at: usize| {
        let mut m = local(&nodes[at]);
        // A file whose nodes are their own ancestors stops here instead of never.
        for _ in 0..nodes.len() {
            let Some(up) = parent[at] else { break };
            at = up;
            m = local(&nodes[at]) * m;
        }
        m.w_axis.truncate()
    };

    // The VRM bone map where there is one, else VRoid's node names.
    let vrm1 = &gltf["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"];
    let vrm0 = &gltf["extensions"]["VRM"]["humanoid"]["humanBones"];
    let node_of = |joint: &str| -> Option<usize> {
        let at = if let Some(bones) = vrm1.as_object() {
            bones.get(&vrm_name(joint, true))?["node"].as_u64()
        } else if let Some(bones) = vrm0.as_array() {
            let name = vrm_name(joint, false);
            bones.iter().find(|b| b["bone"] == name.as_str())?["node"].as_u64()
        } else {
            nodes.iter().position(|n| n["name"] == joint).map(|i| i as u64)
        };
        at.map(|i| i as usize).filter(|&i| i < nodes.len())
    };
    let mut joints: Vec<Option<Vec3>> = NAMES.iter().map(|n| node_of(n).map(&position)).collect();
    if joints.iter().all(Option::is_none) {
        return Err("no humanoid found: expected a VRM file or VRoid's `J_Bip_*` bones".into());
    }

    // VRM lets a model leave these out. Put them where they would be.
    use Bone::*;
    let between = |joints: &mut Vec<Option<Vec3>>, at: Bone, a: Bone, b: Bone, t: f32| {
        if let (None, Some(a), Some(b)) = (joints[at as usize], joints[a as usize], joints[b as usize]) {
            joints[at as usize] = Some(a.lerp(b, t));
        }
    };
    between(&mut joints, Chest, Spine, Neck, 0.35);
    between(&mut joints, UpperChest, Chest, Neck, 0.45);
    between(&mut joints, LShoulder, UpperChest, LUpperArm, 0.2);
    between(&mut joints, RShoulder, UpperChest, RUpperArm, 0.2);

    let (Some(left), Some(right)) = (joints[LHand as usize], joints[RHand as usize]) else {
        return Err("the humanoid has no hands".into());
    };
    // VRM 1 faces +Z and VRM 0 faces -Z; which hand is on which side says which this is.
    let turn = if right.x < left.x { Vec3::new(-1.0, 1.0, -1.0) } else { Vec3::ONE };
    let forward = Vec3::NEG_Z;
    for (toe, foot) in [(LToe, LFoot), (RToe, RFoot)] {
        if let (None, Some(f)) = (joints[toe as usize], joints[foot as usize]) {
            let ankle = (f * turn).y;
            joints[toe as usize] = Some((f * turn + forward * ankle + Vec3::NEG_Y * ankle * 0.6) * turn);
        }
    }
    Ok(NAMES
        .iter()
        .zip(joints)
        .filter_map(|(name, p)| Some((name.to_string(), (p? * turn).to_array())))
        .collect())
}
