//! Sliders named as VRoid Studio names them. What each one does is data in `sliders.toml`:
//! amounts added to drawing channels (the painted features) and local geometry deformations
//! around named anchors. Only a new channel, anchor or kind of operation needs code here.

use crate::curve::{lerp, smooth};
use crate::head::Head;
use crate::mesh::{Mesh, Part};
use crate::registry::Character;
use glam::{Mat3, Vec3, vec3};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::f32::consts::PI;
use std::sync::LazyLock;

/// What the painters and the layout read. The unit is in the comment.
pub const CHANNELS: &[&str] = &[
    "eye.x",              // head heights away from the nose
    "eye.y",              // head heights up
    "eye.w",              // fraction wider
    "eye.h",              // fraction taller
    "eye.tilt",           // degrees, outer corner up
    "lid.outer",          // half eye heights, up
    "lid.center",         // half eye heights, up
    "lid.inner",          // half eye heights, up
    "lid.straight_upper", // 1 = as straight as it gets
    "lid.straight_lower",
    "lid.jito",
    "lid.inner_curve",
    "lid.droop",
    "iris.w",             // fraction wider
    "iris.h",             // fraction taller
    "iris.x",             // eye widths toward the nose
    "iris.y",             // eye heights up
    "brow.x",             // head heights outward
    "brow.y",             // head heights up
    "brow.outer",         // head heights, outer end up
    "brow.tilt",          // degrees, outer end up
    "brow.length",        // fraction longer
    "brow.weight",        // fraction thicker
    "brow.arch",          // head heights
    "mouth.y",            // head heights up
    "mouth.width",        // fraction wider
    "mouth.corner",       // head heights, corners up
    "mouth.lip",          // fraction more lip colour
    "body.scale",         // fraction larger, in metres
    "hair.front",         // 1 = as full as that section gets, -1 as flat
    "hair.side",
    "hair.back",
    "hair.crown",
];

/// Which part of the picture or model a slider is allowed to change.
pub const REGIONS: &[&str] = &["head", "face", "eyes", "brows", "nose", "mouth", "ears", "jaw", "forehead", "neck", "size", "hair"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deform {
    pub at: String,
    r: Option<[f32; 3]>,
    #[serde(default, rename = "move")]
    by: [f32; 3],
    #[serde(default)]
    scale: [f32; 3],
    #[serde(default)]
    turn: [f32; 3],
    #[serde(default = "everywhere")]
    pub on: Vec<String>,
}

fn everywhere() -> Vec<String> {
    ["face", "ear", "hair"].map(String::from).to_vec()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slider {
    pub id: String,
    pub minus: Option<String>,
    pub group: String,
    pub en: String,
    pub ko: String,
    #[serde(default, rename = "where")]
    pub region: String,
    #[serde(default)]
    pub set: BTreeMap<String, f32>,
    #[serde(default)]
    pub deform: Vec<Deform>,
    /// Why it does nothing yet.
    pub todo: Option<String>,
}

impl Slider {
    /// Whether it does anything to a character that corrects a finished VRM: only geometry
    /// of the face and hair can be moved there.
    pub fn works_on_base(&self) -> bool {
        self.deform.iter().any(|d| d.on.iter().any(|p| p == "face" || p == "hair"))
            || self.set.keys().any(|channel| channel.starts_with("hair."))
    }
}

#[derive(Deserialize)]
struct File {
    slider: Vec<Slider>,
}

pub fn catalogue() -> &'static [Slider] {
    static CATALOGUE: LazyLock<Vec<Slider>> =
        LazyLock::new(|| toml::from_str::<File>(include_str!("../sliders.toml")).expect("sliders.toml").slider);
    &CATALOGUE
}

/// The slider a name stands for, and the sign that name gives its value.
pub fn find(name: &str) -> Option<(usize, f32)> {
    catalogue().iter().enumerate().find_map(|(i, s)| {
        if s.id == name {
            Some((i, 1.0))
        } else {
            (s.minus.as_deref() == Some(name)).then_some((i, -1.0))
        }
    })
}

/// Read a `[sliders]` table into `(slider, value)`.
pub fn parse(table: &toml::Value) -> Result<Vec<(usize, f32)>, String> {
    let table = table.as_table().ok_or("`sliders` must be a table of name = value")?;
    let mut out: BTreeMap<usize, f32> = BTreeMap::new();
    for (name, value) in table {
        let (index, sign) = find(name).ok_or_else(|| format!("unknown slider `{name}`; `tametsume-character params` lists them"))?;
        let value = value
            .as_float()
            .or_else(|| value.as_integer().map(|i| i as f64))
            .ok_or_else(|| format!("slider `{name}` must be a number"))? as f32;
        if !(-1.0..=1.0).contains(&value) {
            return Err(format!("slider `{name}` = {value} is out of range -1..1"));
        }
        if out.insert(index, value * sign).is_some() {
            return Err(format!("slider `{name}` is the other direction of one already set"));
        }
    }
    Ok(out.into_iter().collect())
}

/// A named point on a character, and whether it exists once on each side.
pub(crate) fn anchor(head: &Head, name: &str) -> Option<(Vec3, bool)> {
    let layout = head.layout();
    // The skin at `x` and height `y`.
    let skin = |x: f32, y: f32| {
        let h = head.ring_of(y);
        let (mut low, mut high) = (0.0f32, PI / 2.0);
        for _ in 0..20 {
            let mid = (low + high) / 2.0;
            if head.surface(mid, h).x < x { low = mid } else { high = mid }
        }
        vec3(x, y, head.surface(low, h).z)
    };
    let nose = head.y(0.268);
    let (ear_top, ear_bottom) = (layout.rest_eye.1 + layout.rest_eye.3 * 0.62, layout.nose_y - 0.004);
    let ear_y = (ear_top + ear_bottom) / 2.0;
    let ear_x = head.base(PI / 2.0 + 0.1, head.ring_of(ear_y)).x;
    let one = |p: Vec3| Some((p, false));
    let two = |p: Vec3| Some((p, true));
    match name {
        "neck" => one(vec3(0.0, 0.0, -0.07)),
        "skull" => one(vec3(0.0, 0.5, -0.05)),
        "brow" => two(skin(layout.rest_eye.0, layout.brow_y)),
        "nose_root" => one(skin(0.0, layout.rest_eye.1)),
        "nose_bridge" => one(skin(0.0, lerp(nose, layout.rest_eye.1, 0.45))),
        "nose_tip" => one(skin(0.0, nose)),
        "nose_base" => one(skin(0.0, nose - 0.028)),
        "nostril" => two(skin(0.032, nose - 0.012)),
        "mouth" => one(skin(0.0, layout.mouth_y)),
        "jaw" => two(skin(head.width(0.11) * 0.92, head.y(0.11))),
        "chin" => one(skin(0.0, head.y(0.012))),
        "cheek" => two(skin(0.19, head.y(0.21))),
        "forehead" => one(skin(0.0, head.y(0.64))),
        "sinciput" => one(vec3(0.0, head.y(0.88), 0.18)),
        "ear" => two(vec3(ear_x + 0.02, ear_y, -0.09)),
        "ear_tip" => two(vec3(ear_x + 0.04, ear_top, -0.11)),
        "ear_root" => two(vec3(ear_x, ear_y, -0.03)),
        "neck_base" => one(vec3(0.0, -0.40, -0.10)),
        "shoulder" => two(vec3(0.55, -0.55, -0.13)),
        _ => None,
    }
}

pub const ANCHORS: &[&str] = &[
    "neck", "skull", "brow", "nose_root", "nose_bridge", "nose_tip", "nose_base", "nostril", "mouth", "jaw", "chin", "cheek",
    "forehead", "sinciput", "ear", "ear_tip", "ear_root", "neck_base", "shoulder",
];

fn part_name(part: Part) -> &'static str {
    match part {
        Part::Face => "face",
        Part::Neck => "neck",
        Part::Ear => "ear",
        Part::Hair => "hair",
        Part::Outfit => "outfit",
    }
}

/// One deformation, placed on a character and scaled by its slider.
struct Op {
    at: Vec3,
    r: Option<Vec3>,
    by: Vec3,
    scale: Vec3,
    /// Radians per axis.
    turn: Vec3,
    on: &'static [String],
}

/// Every geometry change a character's sliders ask for.
#[derive(Default)]
pub struct Warp {
    ops: Vec<Op>,
}

impl Warp {
    /// `place` gives each anchor on the model being deformed; unknown ones are skipped.
    pub fn with_anchors(c: &Character, place: impl Fn(&str) -> Option<(Vec3, bool)>) -> Warp {
        let mut ops = Vec::new();
        for &(index, value) in &c.sliders {
            for d in &catalogue()[index].deform {
                let Some((at, two)) = place(&d.at) else { continue };
                let sides: &[f32] = if two { &[1.0, -1.0] } else { &[1.0] };
                for &side in sides {
                    let mirror = vec3(side, 1.0, 1.0);
                    ops.push(Op {
                        at: at * mirror,
                        r: d.r.map(Vec3::from),
                        by: Vec3::from(d.by) * mirror * value,
                        scale: Vec3::from(d.scale) * value,
                        turn: Vec3::from(d.turn) * vec3(1.0, side, side) * value.to_radians(),
                        on: &d.on,
                    });
                }
            }
        }
        Warp { ops }
    }

    pub fn new(c: &Character) -> Warp {
        if c.sliders.is_empty() {
            return Warp::default();
        }
        let head = Head::new(c);
        Warp::with_anchors(c, |name| anchor(&head, name))
    }

    /// Where point `p` of the named part goes. Changes are measured from where it was, so
    /// sliders do not depend on each other's order.
    pub fn point_of(&self, part: &str, p: Vec3) -> Vec3 {
        let mut out = p;
        for op in &self.ops {
            if !op.on.iter().any(|on| on == part) {
                continue;
            }
            let d = p - op.at;
            let weight = op.r.map_or(1.0, |r| 1.0 - smooth(0.0, 1.0, (d / r).length()));
            if weight <= 0.0 {
                continue;
            }
            let turned = Mat3::from_rotation_z(op.turn.z) * Mat3::from_rotation_y(op.turn.y) * Mat3::from_rotation_x(op.turn.x) * d;
            out += (op.by + op.scale * d + (turned - d)) * weight;
        }
        out
    }

    pub fn point(&self, part: Part, p: Vec3) -> Vec3 {
        self.point_of(part_name(part), p)
    }

    pub fn mesh(&self, part: Part, mesh: &mut Mesh) {
        if self.ops.is_empty() {
            return;
        }
        for p in &mut mesh.positions {
            *p = self.point(part, *p);
        }
    }
}

/// The catalogue as a table for `params`, the guide and the MCP tool.
pub fn document() -> String {
    let all = catalogue();
    let working = all.iter().filter(|s| s.todo.is_none()).count();
    let mut out = format!(
        "## [sliders]\n\nNamed as VRoid Studio's (the Hair group is this tool's own), each -1..1 with 0 leaving the character as written. Either name of a pair may be \
         used; the second counts the other way. {working} of {} work on a generated character. \"base\" marks those that \
         also move a `[base]` avatar (geometry only).\n\n| slider (+1) | other way (-1) | group | meaning | 뜻 | base |\n|---|---|---|---|---|---|\n",
        all.len()
    );
    for s in all {
        let note = match &s.todo {
            Some(why) => format!("{} (**not implemented**: {why})", s.en),
            None => s.en.clone(),
        };
        out += &format!(
            "| `{}` | {} | {} | {note} | {} | {} |\n",
            s.id,
            s.minus.as_ref().map_or(String::new(), |m| format!("`{m}`")),
            s.group,
            s.ko,
            if s.todo.is_none() && s.works_on_base() { "yes" } else { "" }
        );
    }
    out
}
