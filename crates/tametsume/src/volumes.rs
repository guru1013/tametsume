//! How thick and heavy a body is, from the `<name>.body.json` a character tool writes beside the
//! model: volumes on the bones, each with a shape and a mass. Without one the checks use a
//! slim figure's radii and the physics a body weight.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize)]
pub struct Volumes {
    pub mass_kg: f32,
    /// What one hand has to carry of its own arm: hand, forearm and half the upper arm.
    pub arm_kg: f32,
    /// Radii in metres.
    pub head: f32,
    pub trunk: f32,
    pub thigh: f32,
    pub shin: f32,
}

#[derive(Deserialize)]
struct File {
    format: String,
    total_mass_kg: f32,
    volumes: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    mass_kg: f32,
    shape: Shape,
}

#[derive(Deserialize)]
struct Shape {
    radius: Option<f32>,
    radii: Option<[f32; 3]>,
}

impl Volumes {
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: File = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if file.format != "tametsume-body-1" {
            return Err(format!("unknown body format `{}`", file.format));
        }
        // Both sides, and for the trunk several parts, averaged.
        let mean = |names: &[&str], of: &dyn Fn(&Entry) -> Option<f32>| {
            let found: Vec<f32> =
                file.volumes.iter().filter(|v| names.contains(&v.name.as_str())).filter_map(of).collect();
            if found.is_empty() {
                return Err(format!("the body file has no `{}`", names[0]));
            }
            Ok(found.iter().sum::<f32>() / found.len() as f32)
        };
        // A round part is as thick as it is wide and deep.
        let radius = |v: &Entry| v.shape.radius.or(v.shape.radii.map(|r| (r[0] + r[2]) * 0.5));
        let mass = |v: &Entry| Some(v.mass_kg);
        Ok(Self {
            mass_kg: file.total_mass_kg,
            arm_kg: mean(&["hand"], &mass)? + mean(&["forearm"], &mass)? + mean(&["upper_arm"], &mass)? * 0.5,
            head: mean(&["head"], &radius)?,
            trunk: mean(&["waist", "ribcage"], &radius)?,
            thigh: mean(&["thigh"], &radius)?,
            shin: mean(&["calf"], &radius)?,
        })
    }
}
