//! Things a character wears or carries, each from a text file: build it on a mannequin, judge
//! it, draw it, and write it as a skinned glTF. One module per kind; see CONTRACT.md.
//!
//! Coordinates everywhere: metres, +Y up, facing -Z, the character's left toward -X.

pub mod accessory;
pub mod assemble;
pub mod clothing;
pub mod hair;
pub mod mcp;
pub mod output;
pub mod shoes;
pub mod weapon;

use glam::Vec3;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tametsume_character::figure::{self, Mannequin};

pub const KINDS: [&str; 5] = ["hair", "clothing", "shoes", "accessory", "weapon"];

/// The figure a part is made for: one of the body presets, as a mannequin.
pub struct Wearer {
    pub preset: &'static figure::Preset,
    pub points: Vec<figure::Point>,
    pub body: Mannequin,
}

impl Wearer {
    pub fn new(preset: &str) -> Result<Wearer, String> {
        let preset = figure::preset(preset).ok_or_else(|| {
            let known: Vec<&str> = figure::presets().iter().map(|p| p.0.as_str()).collect();
            format!("no body preset `{preset}`; one of {}", known.join(", "))
        })?;
        let points = figure::resolve(preset, &BTreeMap::new())?;
        Ok(Wearer { preset, body: Mannequin::new(preset, &points), points })
    }

    /// Distance to the skin, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        self.body.distance(p)
    }

    /// The way out of the skin at `p`.
    pub fn normal(&self, p: Vec3) -> Vec3 {
        let step = 0.002;
        Vec3::from_array(std::array::from_fn(|k| {
            let mut d = Vec3::ZERO;
            d[k] = step;
            self.distance(p + d) - self.distance(p - d)
        }))
        .normalize_or(Vec3::Y)
    }

    /// A humanoid bone's joint, by its VRM name (`head`, `leftUpperArm`, `rightFoot`, ...).
    pub fn joint(&self, bone: &str) -> Option<Vec3> {
        let (side, name) = match (bone.strip_prefix("left"), bone.strip_prefix("right")) {
            (Some(n), _) => (1.0, n),
            (_, Some(n)) => (-1.0, n),
            _ => (1.0, bone),
        };
        self.body.skeleton.joints.get(name).map(|&p| Vec3::new(p.x * side, p.y, p.z))
    }

    pub fn height(&self) -> f32 {
        self.body.skeleton.height
    }
}

/// The bones a part can be skinned to: name and parent, parents first.
pub const BONES: [(&str, &str); 19] = [
    ("hips", ""), ("spine", "hips"), ("chest", "spine"), ("neck", "chest"), ("head", "neck"),
    ("leftUpperArm", "chest"), ("leftLowerArm", "leftUpperArm"), ("leftHand", "leftLowerArm"),
    ("rightUpperArm", "chest"), ("rightLowerArm", "rightUpperArm"), ("rightHand", "rightLowerArm"),
    ("leftUpperLeg", "hips"), ("leftLowerLeg", "leftUpperLeg"), ("leftFoot", "leftLowerLeg"), ("leftToes", "leftFoot"),
    ("rightUpperLeg", "hips"), ("rightLowerLeg", "rightUpperLeg"), ("rightFoot", "rightLowerLeg"), ("rightToes", "rightFoot"),
];

/// One mesh of one colour.
#[derive(Default, Clone)]
pub struct Piece {
    pub name: String,
    pub color: [u8; 3],
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    /// Per vertex up to four (index into `BONES`, weight) summing to 1. Empty: the whole
    /// piece rides `bone`.
    pub weights: Vec<[(u8, f32); 4]>,
    pub bone: usize,
    /// The colour of the shadowed side. `None`: the colour at 0.68.
    pub shade: Option<[u8; 3]>,
}

impl Piece {
    /// The shadowed side's colour, which every sheet and file draws the piece with.
    pub fn shade_color(&self) -> [u8; 3] {
        self.shade.unwrap_or(self.color.map(|v| (v as f32 * 0.68) as u8))
    }
}

#[derive(serde::Serialize, Clone)]
pub struct Issue {
    /// `error` fails the build; `warning` does not.
    pub level: &'static str,
    pub code: &'static str,
    pub message: String,
}

/// What a harness returns.
#[derive(Default)]
pub struct Part {
    pub pieces: Vec<Piece>,
    pub issues: Vec<Issue>,
    /// Numbers for the report.
    pub metrics: Value,
    /// Written as `<name>.part.json` for the other tools (masses, lengths, anchors, springs).
    pub meta: Value,
}

pub fn guide() -> String {
    let mut text = String::from(
        "A part file:\n\nkind = \"weapon\"   # hair, clothing, shoes, accessory or weapon\nname = \"example\"\n\
         wearer = \"standard\"   # a body preset\n\n[weapon]          # the table named as the kind\n\n",
    );
    for part in [hair::GUIDE, clothing::GUIDE, shoes::GUIDE, accessory::GUIDE, weapon::GUIDE] {
        text.push_str(part);
        text.push('\n');
    }
    text.push_str(assemble::GUIDE);
    text
}

/// A part file built on the body preset `wearer` whatever the file itself says: its kind,
/// name and the checked part. For putting parts on an assembled character.
pub fn make_part(text: &str, wearer: &str) -> Result<(String, String, Part), String> {
    let file: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let string = |key: &str| file.get(key).and_then(|v| v.as_str());
    let kind = string("kind").ok_or("give `kind`")?;
    let name = string("name").ok_or("give `name`")?;
    if let Some(key) = file.keys().find(|k| !["kind", "name", "wearer", kind].contains(&k.as_str())) {
        return Err(format!("unknown key `{key}`"));
    }
    let wearer = Wearer::new(wearer)?;
    let empty = toml::Table::new();
    let spec = file.get(kind).and_then(|v| v.as_table()).unwrap_or(&empty);
    let build = match kind {
        "hair" => hair::build,
        "clothing" => clothing::build,
        "shoes" => shoes::build,
        "accessory" => accessory::build,
        "weapon" => weapon::build,
        _ => return Err(format!("no kind `{kind}`; one of {}", KINDS.join(", "))),
    };
    let mut part = build(spec, &wearer)?;
    output::check(&mut part);
    Ok((kind.to_string(), name.to_string(), part))
}

pub struct Built {
    pub report: Value,
    pub sheet: PathBuf,
    pub ok: bool,
}

pub fn build_text(text: &str, out: &Path) -> Result<Built, String> {
    let file: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let string = |key: &str| file.get(key).and_then(|v| v.as_str());
    let kind = string("kind").ok_or("give `kind`")?;
    let name = string("name").ok_or("give `name`")?;
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name.contains("..") {
        return Err(format!("`name` = \"{name}\" cannot be used as a file name"));
    }
    if let Some(key) = file.keys().find(|k| !["kind", "name", "wearer", kind].contains(&k.as_str())) {
        return Err(format!("unknown key `{key}`"));
    }
    let wearer = Wearer::new(string("wearer").unwrap_or("standard"))?;
    let empty = toml::Table::new();
    let spec = file.get(kind).and_then(|v| v.as_table()).unwrap_or(&empty);
    let build = match kind {
        "hair" => hair::build,
        "clothing" => clothing::build,
        "shoes" => shoes::build,
        "accessory" => accessory::build,
        "weapon" => weapon::build,
        _ => return Err(format!("no kind `{kind}`; one of {}", KINDS.join(", "))),
    };
    let mut part = build(spec, &wearer)?;
    output::check(&mut part);

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let path = |suffix: &str| out.join(format!("{name}{suffix}"));
    let write = |p: &Path, b: &[u8]| std::fs::write(p, b).map_err(|e| format!("{}: {e}", p.display()));
    write(&path(".glb"), &output::glb(&part, &wearer)?)?;
    write(&path(".sheet.png"), &output::sheet(&part, &wearer).png()?)?;
    write(&path(".part.json"), part.meta.to_string().as_bytes())?;
    let ok = part.issues.iter().all(|i| i.level != "error");
    let report = json!({
        "name": name,
        "kind": kind,
        "ok": ok,
        "issues": part.issues,
        "metrics": part.metrics,
        "triangles": part.pieces.iter().map(|p| p.indices.len() / 3).sum::<usize>(),
        "model": path(".glb").display().to_string(),
        "sheet": path(".sheet.png").display().to_string(),
    });
    write(&path(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { report, sheet: path(".sheet.png"), ok })
}
