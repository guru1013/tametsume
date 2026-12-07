//! VRoid (`J_Bip_*`) humanoid in its T-pose: feet at y = 0, facing -Z, right hand toward +X.

use glam::Vec3;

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

/// Index of a finger joint. `side` 0 is left; `finger` 0 is the thumb.
pub fn finger(side: usize, finger: usize, joint: usize) -> usize {
    BODY + side * 15 + finger * 3 + joint
}

#[derive(Clone)]
pub struct Skeleton {
    pub rest: [Vec3; COUNT],
}

impl Default for Skeleton {
    fn default() -> Self {
        let mut rest = [Vec3::ZERO; COUNT];
        for (out, p) in rest.iter_mut().zip(REST) {
            *out = Vec3::from_array(*p);
        }
        Self { rest }
    }
}

impl Skeleton {
    /// `{"J_Bip_C_Hips": [x, y, z], ...}` as written by `tools/extract_skeleton.py`.
    pub fn load(text: &str) -> Result<Self, String> {
        let map: std::collections::HashMap<String, [f32; 3]> =
            serde_json::from_str(text).map_err(|e| e.to_string())?;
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
