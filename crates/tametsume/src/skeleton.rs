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
}

pub const COUNT: usize = 22;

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
        for (i, name) in NAMES.iter().enumerate() {
            let p = map.get(*name).ok_or(format!("skeleton is missing bone `{name}`"))?;
            skeleton.rest[i] = Vec3::from_array(*p);
        }
        Ok(skeleton)
    }

    pub fn offset(&self, bone: usize) -> Vec3 {
        self.rest[bone] - self.rest[PARENTS[bone] as usize]
    }
}
