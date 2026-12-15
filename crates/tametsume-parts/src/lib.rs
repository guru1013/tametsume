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
pub mod settle;
pub mod shoes;
pub mod weapon;

use glam::Vec3;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use tametsume_character::figure::{self, Mannequin};

pub const KINDS: [&str; 5] = ["hair", "clothing", "shoes", "accessory", "weapon"];

/// The figure a part is made for: one of the body presets. Its skin is the quad cage of that
/// preset (`tametsume_character::cage`); a preset with no cage (the robot, whose rigid shells
/// and ball joints are no skin) or `TAMETSUME_BODY=legacy` keeps the volume-point mannequin.
pub struct Wearer {
    pub preset: &'static figure::Preset,
    pub points: Vec<figure::Point>,
    /// The mannequin on the wearer's skeleton: the skin itself without a cage; with one, only a
    /// far-field distance.
    pub body: Mannequin,
    pub cage: Option<std::sync::Arc<tametsume_character::cage::Skin>>,
    /// The cage as built, with its bones' weights: the body the assembler writes.
    pub made: Option<std::sync::Arc<tametsume_character::cage::Made>>,
}

/// Whether the old body (the volume-point mannequin) is asked for instead of the cage.
pub fn legacy_body() -> bool {
    std::env::var("TAMETSUME_BODY").ok().as_deref() == Some("legacy")
}

/// The cage of a preset, made once: making one takes a second or two.
fn cage_body(name: &str) -> Option<(&'static figure::Preset, std::sync::Arc<tametsume_character::cage::Skin>, std::sync::Arc<tametsume_character::cage::Made>)> {
    use std::sync::{Arc, Mutex, OnceLock};
    use tametsume_character::cage;
    type Made = (&'static figure::Preset, Arc<cage::Skin>, Arc<cage::Made>);
    static MADE: OnceLock<Mutex<BTreeMap<String, Made>>> = OnceLock::new();
    if legacy_body() {
        return None;
    }
    let spec = cage::spec(name)?;
    // Held while making, so tests asking at once for one preset make it once.
    let mut all = MADE.get_or_init(|| Mutex::new(BTreeMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = all.get(name) {
        return Some(m.clone());
    }
    let made = cage::make(spec, 3);
    let skin = Arc::new(cage::Skin::new(&made));
    let preset: &'static figure::Preset = Box::leak(Box::new(spec.figure_preset()));
    let made = Arc::new(made);
    all.insert(name.to_string(), (preset, skin.clone(), made.clone()));
    Some((preset, skin, made))
}

/// How far out the cage's own distance is searched; past that the mannequin's gives the size.
const NEAR: f32 = 0.06;

impl Wearer {
    pub fn new(preset: &str) -> Result<Wearer, String> {
        let name = preset;
        let preset = figure::preset(preset).ok_or_else(|| {
            let known: Vec<&str> = figure::presets().iter().map(|p| p.0.as_str()).collect();
            format!("no body preset `{preset}`; one of {}", known.join(", "))
        })?;
        if let Some((cage_preset, skin, made)) = cage_body(name) {
            let points = figure::resolve(cage_preset, &BTreeMap::new())?;
            return Ok(Wearer { preset: cage_preset, body: Mannequin::new(cage_preset, &points), points, cage: Some(skin), made: Some(made) });
        }
        let points = figure::resolve(preset, &BTreeMap::new())?;
        Ok(Wearer { preset, body: Mannequin::new(preset, &points), points, cage: None, made: None })
    }

    /// Distance to the skin, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        match &self.cage {
            Some(skin) => skin.distance_within(p, NEAR).unwrap_or_else(|| {
                let d = self.body.distance(p).abs().max(NEAR);
                if skin.inside(p) { -d } else { d }
            }),
            None => self.body.distance(p),
        }
    }

    /// On a cage, the distance to the skin without the arms (trunk, legs and head); `None` on
    /// the mannequin, whose parts are its lofts.
    pub fn bare_distance(&self, p: Vec3) -> Option<f32> {
        let skin = self.cage.as_ref()?;
        Some(skin.bare_within(p, NEAR).unwrap_or_else(|| {
            let d = self.body.distance(p).abs().max(NEAR);
            if skin.bare_inside(p) { -d } else { d }
        }))
    }

    /// The skin as triangles with corner normals, for drawing.
    pub fn faces(&self) -> Vec<figure::Face> {
        match &self.cage {
            Some(skin) => skin.drawn.clone(),
            None => self.body.mesh(0.006).0,
        }
    }

    /// On a cage, the arms and hands alone: inside the skin and outside the armless body.
    pub fn arm_distance(&self, p: Vec3) -> Option<f32> {
        Some(self.distance(p).max(-self.bare_distance(p)?))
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

/// Rounds of the settler: each builds every move of every value the warnings name, in parallel.
pub const SETTLE_ROUNDS: usize = 6;

pub struct Built {
    pub report: Value,
    pub sheet: PathBuf,
    pub ok: bool,
}

pub fn build_text(text: &str, out: &Path) -> Result<Built, String> {
    build_settled(text, out, false)
}

/// The values of a kind the settler may move, and how to read one the file leaves to its preset.
fn knobs(kind: &str) -> Option<(Vec<settle::Knob>, fn(&toml::Table, &str) -> Option<f64>)> {
    match kind {
        "hair" => Some((
            hair::spec::DEFS
                .iter()
                .filter_map(|d| match d.kind {
                    hair::spec::Kind::Number(lo, hi) => Some(settle::Knob { key: d.key, lo, hi, whole: false }),
                    hair::spec::Kind::Whole(lo, hi) => Some(settle::Knob { key: d.key, lo: lo as f32, hi: hi as f32, whole: true }),
                    _ => None,
                })
                .collect(),
            |t, key| {
                let s = hair::spec::Spec::parse(t).ok()?;
                let def = hair::spec::DEFS.iter().find(|d| d.key == key)?;
                Some(match def.kind {
                    hair::spec::Kind::Whole(..) => s.whole(key) as f64,
                    _ => s.num(key) as f64,
                })
            },
        )),
        _ => None,
    }
}

/// Builds a part file; with `settle`, the values its checks object to are first moved, as
/// little as will do, inside their ranges (`settle.rs`), and the report's `settled` says what
/// moved and what was left.
pub fn build_settled(text: &str, out: &Path, settle: bool) -> Result<Built, String> {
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
    let checked = |t: &toml::Table, w: &Wearer| -> Result<Part, String> {
        let mut p = build(t, w)?;
        output::check(&mut p);
        Ok(p)
    };
    let mut settled = Value::Null;
    let part = match (settle, knobs(kind)) {
        (true, Some((list, now))) => {
            let before = checked(spec, &wearer)?.issues;
            let (table, part, moved) = settle::settle(spec, &wearer, &list, now, checked, SETTLE_ROUNDS)?;
            settled = settle::account(&moved, &before, &part.issues);
            settled["write"] = toml::to_string(&toml::Table::from_iter([(kind.to_string(), toml::Value::Table(table))])).unwrap_or_default().into();
            part
        }
        (true, None) => {
            settled = json!({ "unsupported": format!("only hair settles yet; {kind} is built as written") });
            checked(spec, &wearer)?
        }
        _ => checked(spec, &wearer)?,
    };

    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let path = |suffix: &str| out.join(format!("{name}{suffix}"));
    let write = |p: &Path, b: &[u8]| std::fs::write(p, b).map_err(|e| format!("{}: {e}", p.display()));
    write(&path(".glb"), &output::glb(&part, &wearer)?)?;
    // The sheet is for checking: a weapon's frame arrows are drawn there, not built into the model.
    let marks = weapon::sheet_marks(&part, &wearer);
    let shown = Part { pieces: part.pieces.iter().cloned().chain(marks).collect(), ..Part::default() };
    write(&path(".sheet.png"), &output::sheet(&shown, &wearer).png()?)?;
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
    let mut report = report;
    if !settled.is_null() {
        report["settled"] = settled;
    }
    write(&path(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { report, sheet: path(".sheet.png"), ok })
}
