//! Every parameter of `character.toml`, once. Parsing, range checks, error messages, the
//! parameter document and the MCP guide are all produced from this table.

use std::collections::BTreeMap;

pub enum Kind {
    /// `safe` is the reviewed range; outside it but inside `hard` is allowed and reported.
    Number { default: f32, safe: (f32, f32), hard: (f32, f32), whole: bool },
    /// `#rrggbb`.
    Color { default: &'static str },
    Choice { options: &'static [&'static str] },
}

pub struct Param {
    pub key: &'static str,
    pub kind: Kind,
    pub doc: &'static str,
}

/// A shape value: 0 is the style default, safe within -1..1, accepted within -1.5..1.5.
const fn shape(key: &'static str, doc: &'static str) -> Param {
    num(key, 0.0, (-1.0, 1.0), (-1.5, 1.5), doc)
}

const fn num(key: &'static str, default: f32, safe: (f32, f32), hard: (f32, f32), doc: &'static str) -> Param {
    Param { key, kind: Kind::Number { default, safe, hard, whole: false }, doc }
}

const fn whole(key: &'static str, default: f32, safe: (f32, f32), hard: (f32, f32), doc: &'static str) -> Param {
    Param { key, kind: Kind::Number { default, safe, hard, whole: true }, doc }
}

const fn color(key: &'static str, default: &'static str, doc: &'static str) -> Param {
    Param { key, kind: Kind::Color { default }, doc }
}

const fn choice(key: &'static str, options: &'static [&'static str], doc: &'static str) -> Param {
    Param { key, kind: Kind::Choice { options }, doc }
}

pub const PARAMS: &[Param] = &[
    choice("style.preset", &["standard"], "Base style. Adult proportions only."),
    choice("style.reference", &["female", "male"], "Which set of measured drawing proportions the report compares against."),
    num("style.head_height_m", 0.232, (0.215, 0.25), (0.20, 0.27), "Chin to top of skull, in metres."),

    choice(
        "face.template",
        &["auto", "female", "generated"],
        "Face surface: a modelled anime face (auto: for the female reference) or the generated one. The template \
         follows face width, jaw width, chin length, forehead and nose height; cheek, chin point, profile depth, nose \
         size and ridge shape only the generated face.",
    ),
    shape("face.width", "Slender to broad."),
    shape("face.cheek", "Hollow to full cheeks."),
    shape("face.jaw_width", "V-shaped to square jaw."),
    shape("face.chin_length", "Short to long chin."),
    shape("face.chin_point", "Round to pointed chin."),
    shape("face.forehead", "Low to high forehead."),
    shape("face.profile_depth", "Flat to sculpted profile (eye hollow, lips, bridge)."),
    shape("face.neck_width", "Slender to thick neck."),

    num("eyes.line", 0.385, (0.36, 0.46), (0.33, 0.49), "Eye centre height, chin to eye over head height."),
    num("eyes.width", 0.265, (0.21, 0.30), (0.16, 0.36), "Eye width over face width."),
    num("eyes.aspect", 0.68, (0.36, 0.85), (0.32, 1.15), "Open height over eye width. Low is narrow and sharp."),
    num("eyes.spacing", 1.12, (0.9, 1.5), (0.55, 1.8), "Gap between inner corners over eye width."),
    num("eyes.tilt_deg", 4.0, (-10.0, 15.0), (-18.0, 22.0), "Outer corner raised, degrees."),
    num("eyes.over_hair", 0.0, (0.0, 0.08), (0.0, 0.12), "Metres: the eyes and brows are drawn over a fringe that lies at most this far in front of them, as anime games draw them, so bangs may come down over the eyes; 0 off."),
    shape("eyes.upper_curve", "Flat to round upper lid. Flat also sharpens the outer corner."),
    shape("eyes.lower_curve", "Flat to round lower lid."),
    color("eyes.iris.top_color", "#1f2f6b", "Iris colour under the upper lid."),
    color("eyes.iris.bottom_color", "#5fb7e8", "Iris colour at the bottom."),
    num("eyes.iris.size", 0.96, (0.80, 1.08), (0.55, 1.20), "Iris size over eye opening. The upper lid cuts off its top."),
    num("eyes.iris.aspect", 0.78, (0.70, 0.92), (0.55, 1.1), "Iris width over iris height."),
    num("eyes.pupil.size", 0.42, (0.2, 0.6), (0.1, 0.75), "Pupil over iris."),
    choice("eyes.pupil.shape", &["oval", "round", "slit"], "Pupil shape."),
    num("eyes.highlight.size", 0.55, (0.2, 0.8), (0.0, 1.0), "Size of the main catch light."),
    num("eyes.highlight.scale", 1.0, (0.6, 1.8), (0.3, 2.5), "With `[base]`: the EyeHighlight texture repainted as one soft blob high on each iris, 1 about a third of the iris across, and a second below (`second`)."),
    num("eyes.highlight.second", 0.4, (0.0, 0.6), (0.0, 1.0), "With `[base]` and `scale`: the second catch light, low across the iris, this times the first; 0 none."),
    whole("eyes.highlight.count", 2.0, (1.0, 3.0), (0.0, 3.0), "Number of catch lights."),
    num("eyes.lash.thickness", 0.8, (0.2, 1.1), (0.0, 1.2), "Upper lash line weight."),
    num("eyes.lash.flick", 0.55, (0.0, 0.9), (0.0, 1.2), "Lash tail past the outer corner."),
    num("eyes.lash.lower", 0.4, (0.0, 0.9), (0.0, 1.2), "Lower lash line weight."),
    num("eyes.double_lid", 0.5, (0.0, 1.0), (0.0, 1.0), "Strength of the crease line above the eye."),
    color("eyes.lash.color", "#1a1116", "Lash line colour."),

    shape("brows.height", "Close to the eye to high."),
    shape("brows.spacing", "Near the centre to apart."),
    num("brows.angle_deg", 4.0, (-20.0, 20.0), (-28.0, 28.0), "Outer end raised (stern) or lowered (worried), degrees."),
    num("brows.arch", 0.4, (0.0, 1.0), (0.0, 1.4), "Straight to arched."),
    num("brows.thickness", 0.28, (0.15, 0.85), (0.05, 1.2), "Stroke weight."),
    shape("brows.length", "Short to long."),
    color("brows.color", "#4a3436", "Brow colour."),

    shape("base.eye_size", "With `[base]`: smaller to larger eyes."),
    shape("base.eye_open", "With `[base]`: narrower to taller eyes."),
    shape("base.eye_spacing", "With `[base]`: eyes closer to wider apart."),
    shape("base.eye_height", "With `[base]`: eyes and brows lower to higher."),
    shape("base.chin_length", "With `[base]`: shorter to longer chin."),
    shape("base.jaw_width", "With `[base]`: narrower to wider jaw."),
    shape("base.nose_depth", "With `[base]`: flatter to more prominent nose."),
    num("base.lash_weight", 0.0, (0.0, 1.0), (0.0, 1.6), "With `[base]`: the upper lid line grown upward in its texture, most in the middle of the eye; 1 about twice as thick there."),
    num("base.lash_flick", 0.0, (0.0, 1.0), (0.0, 1.6), "With `[base]`: a tapering stroke out and up from the lid line's outer end; 1 about a quarter of the eye's width."),
    num("base.iris_ring", 0.0, (0.0, 1.0), (0.0, 1.0), "With `[base]`: a dark band inside the iris outline; 1 takes it to about a sixth of its brightness."),
    num("base.brow_thickness", 1.0, (0.4, 1.2), (0.25, 1.6), "With `[base]`: brow strokes thinner or thicker across, keeping their length."),
    num("base.mouth_length", 1.0, (0.5, 1.2), (0.3, 1.5), "With `[base]`: the mouth line painted on the face skin, shorter or longer."),
    num("base.mouth_thickness", 1.0, (0.5, 1.2), (0.3, 1.5), "With `[base]`: the mouth line thinner or thicker."),
    num("base.nose_size", 1.0, (0.4, 1.2), (0.2, 1.5), "With `[base]`: the nose mark painted on the face skin, smaller or larger."),
    num("base.hair_length", 1.0, (0.55, 1.35), (0.3, 1.8), "With `[base]`: hair below the eyes, shorter to longer."),
    num("base.hair_volume", 1.0, (0.9, 1.15), (0.8, 1.35), "With `[base]`: hair closer to the head or fuller."),

    shape("nose.height", "Low to high nose tip in profile."),
    shape("nose.size", "Fine to broad."),
    shape("nose.ridge", "Soft to defined bridge."),

    num("mouth.height", 0.40, (0.35, 0.65), (0.25, 0.75), "Mouth position, 0 at the nose and 1 at the chin."),
    shape("mouth.width", "Small to wide."),
    shape("mouth.corner", "Turned down to turned up."),
    color("mouth.lip_color", "#d9777a", "Lip accent colour."),

    color("skin.color", "#fde6d6", "Skin in light."),
    color("skin.shade_color", "#db9c8e", "Skin in shadow."),
    num("skin.blush", 0.08, (0.0, 0.7), (0.0, 1.0), "Cheek colour."),

    color("hair.color", "#4a3550", "Hair in light."),
    color("hair.tip_color", "#4a3550", "Hair colour toward the tips; defaults to hair.color."),
    color("hair.shade_color", "#2c1d3a", "Hair in shadow."),
    color("hair.highlight_color", "#9a7fa8", "The ring of light across the hair."),
    num("hair.highlight", 0.7, (0.0, 1.0), (0.0, 1.0), "Strength of that ring."),
    shape("hair.volume", "Sleek to full."),

    choice("hair.front.preset", &["blunt", "parted", "swept"], "Fringe cut."),
    whole("hair.front.count", 8.0, (5.0, 13.0), (1.0, 24.0), "Number of fringe locks."),
    num("hair.front.length", 0.48, (0.2, 0.55), (0.05, 0.9), "Fringe tips, head heights below the crown. About 0.48 is the brow."),
    num("hair.front.width", 0.29, (0.14, 0.36), (0.05, 0.5), "Lock width over face width."),
    num("hair.front.thickness", 0.22, (0.1, 0.4), (0.02, 0.6), "Lock thickness over its width."),
    num("hair.front.taper", 0.8, (0.3, 1.0), (0.0, 1.0), "Blunt to pointed tips."),
    num("hair.front.curl", 0.2, (-1.0, 1.0), (-1.5, 1.5), "Tips bent out (negative) or in."),
    num("hair.front.part", 0.0, (-1.0, 1.0), (-1.0, 1.0), "Where the parting or sweep sits, -1 character's right to 1 left."),

    whole("hair.side.count", 3.0, (1.0, 4.0), (0.0, 8.0), "Locks in front of each ear."),
    num("hair.side.length", 0.9, (0.45, 1.4), (0.2, 2.2), "Tips, head heights below the crown. 1 is the chin."),
    num("hair.side.width", 0.24, (0.10, 0.32), (0.03, 0.45), "Lock width over face width."),
    num("hair.side.thickness", 0.3, (0.1, 0.5), (0.02, 0.7), "Lock thickness over its width."),
    num("hair.side.taper", 0.85, (0.3, 1.0), (0.0, 1.0), "Blunt to pointed tips."),
    num("hair.side.curl", 0.3, (-1.0, 1.0), (-1.5, 1.5), "Tips bent out (negative) or in."),
    num("hair.side.tuck", 0.0, (0.0, 1.0), (0.0, 1.0), "Hair tucked behind the ears: 0 covers them, 1 shows them."),

    whole("hair.back.count", 11.0, (7.0, 17.0), (0.0, 30.0), "Locks around the back."),
    num("hair.back.length", 1.0, (0.65, 1.8), (0.4, 2.6), "Tips, head heights below the crown. 1 is the chin."),
    num("hair.back.width", 0.42, (0.25, 0.55), (0.1, 0.8), "Lock width over face width."),
    num("hair.back.thickness", 0.18, (0.08, 0.35), (0.02, 0.6), "Lock thickness over its width."),
    num("hair.back.taper", 0.75, (0.3, 1.0), (0.0, 1.0), "Blunt to pointed tips."),
    num("hair.back.curl", 0.7, (-1.0, 1.0), (-1.5, 1.5), "Tips flipped out (negative) or tucked in."),

    color("outfit.color", "#39425e", "Colour of the collar shown under the neck. With `[base]`: the `Tops` texture is shifted to it."),
    color(
        "outfit.shade_color",
        "#2a3048",
        "With `[base]`: the `Tops` colour in shade. Written as the MToon `_ShadeColor`, a multiplier: this colour over the texture's median.",
    ),
    color("outfit.legwear.color", "#3c3c42", "With `[base]`: stockings painted into the body skin, repainted to this; skin is left alone."),
    color(
        "outfit.legwear.shade_color",
        "#2a2a30",
        "With `[base]`: the stockings in shade; where it is written, `outfit.legwear.shade_in` says.",
    ),
    choice(
        "outfit.legwear.shade_in",
        &["texture", "material"],
        "With `[base]`: `texture` writes the stockings' shade into a shade texture of the body skin's own (MToon reads it); `material` moves the stocking triangles into a material of their own, `<skin>_Legwear_CLOTH`, whose `_ShadeColor` makes their main texture the shade colour, for a shader that reads only the main texture.",
    ),
    num(
        "outfit.legwear.top",
        1.0,
        (0.2, 1.1),
        (0.0, 1.4),
        "With `[base]`: the highest a stocking texel is looked for, over the height of the hip joints above the floor.",
    ),
    num("outfit.legwear.bottom", 0.0, (0.0, 0.8), (0.0, 1.2), "With `[base]`: the lowest, in the same measure."),

    num("shading.toony", 0.94, (0.8, 1.0), (0.0, 1.0), "MToon shadingToonyFactor: soft to hard shadow edge."),
    num("shading.shift", 0.1, (-0.2, 0.3), (-0.6, 0.6), "MToon shadingShiftFactor: more or less of the surface lit."),
    num("shading.outline_mm", 2.0, (1.0, 2.6), (0.0, 3.0), "Outline width in millimetres."),
    num("shading.nose_shadow", 0.0, (0.0, 1.0), (0.0, 1.0), "Painted shadow down one side of the nose; strong in male and dramatic faces."),
    num("shading.brow_shadow", 0.35, (0.0, 1.0), (0.0, 1.0), "Painted shadow under the inner brows."),
    num("shading.face_smoothing", 1.0, (0.8, 1.0), (0.0, 1.0), "How far face normals are replaced by a smooth proxy. 0 shades the raw mesh."),
];

#[derive(Clone, Debug)]
pub enum Value {
    Number(f32),
    Color([u8; 3]),
    Choice(&'static str),
}

/// One hand-placed lock: control points `[x, y, z, width, thickness]` in head heights, with
/// y from the chin, z toward the face and x toward the character's left.
#[derive(Clone, Debug)]
pub struct Strand {
    pub points: Vec<[f32; 5]>,
}

#[derive(Clone, Debug)]
pub struct Character {
    /// Set when the character corrects a finished VRM instead of being generated.
    pub base: Option<crate::base::Files>,
    pub name: String,
    values: BTreeMap<&'static str, Value>,
    /// Keys the file set itself.
    pub given: Vec<&'static str>,
    pub strands: Vec<Strand>,
    /// The `[body]` table; only a `[base]` avatar has a body to shape.
    pub body: Option<crate::body::Body>,
    /// The `[expressions]` table: part values by expression name.
    pub expressions: BTreeMap<String, crate::expressions::Parts>,
    /// `(slider, value)` from the `[sliders]` table.
    pub sliders: Vec<(usize, f32)>,
    /// Colours for a `[base]` avatar's own materials, and how they are written.
    pub paint: crate::base::Paint,
}

/// A value that is allowed but outside the reviewed range.
pub struct Unsafe {
    pub key: &'static str,
    pub value: f32,
    pub safe: (f32, f32),
}

pub fn find(key: &str) -> Option<&'static Param> {
    PARAMS.iter().find(|p| p.key == key)
}

pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |i| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

impl Character {
    pub fn num(&self, key: &str) -> f32 {
        match self.values[key] {
            Value::Number(v) => v,
            _ => panic!("`{key}` is not a number"),
        }
    }

    /// What the sliders add to a drawing channel.
    pub fn channel(&self, name: &str) -> f32 {
        self.sliders.iter().map(|&(i, v)| v * crate::sliders::catalogue()[i].set.get(name).copied().unwrap_or(0.0)).sum()
    }

    pub fn color(&self, key: &str) -> [u8; 3] {
        match self.values[key] {
            Value::Color(v) => v,
            _ => panic!("`{key}` is not a colour"),
        }
    }

    pub fn choice(&self, key: &str) -> &'static str {
        match self.values[key] {
            Value::Choice(v) => v,
            _ => panic!("`{key}` is not a choice"),
        }
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        let values = PARAMS
            .iter()
            .map(|p| {
                let value = match p.kind {
                    Kind::Number { default, .. } => Value::Number(default),
                    Kind::Color { default } => Value::Color(parse_color(default).expect("registry colour")),
                    Kind::Choice { options } => Value::Choice(options[0]),
                };
                (p.key, value)
            })
            .collect();
        let mut character = Character { base: None, name: String::new(), values, given: Vec::new(), strands: Vec::new(), sliders: Vec::new(), expressions: BTreeMap::new(), body: None, paint: Default::default() };
        character.read("", &table)?;
        if character.base.as_ref().is_some_and(|b| b.model.as_os_str().is_empty()) {
            return Err("`[base]` needs `model = \"file.vrm\"`".into());
        }
        if character.name.is_empty() {
            return Err("the file needs a `name`".into());
        }
        if !character.given.contains(&"hair.tip_color") {
            let base = character.values["hair.color"].clone();
            character.values.insert("hair.tip_color", base);
        }
        Ok(character)
    }

    fn read(&mut self, prefix: &str, table: &toml::Table) -> Result<(), String> {
        for (name, value) in table {
            let key = if prefix.is_empty() { name.clone() } else { format!("{prefix}.{name}") };
            if key == "name" {
                self.name = value.as_str().ok_or("`name` must be a string")?.to_string();
            } else if key == "base.model" || key == "base.hair" {
                let path = value.as_str().ok_or_else(|| format!("`{key}` must be a file path"))?;
                let files = self.base.get_or_insert_with(Default::default);
                if key == "base.model" {
                    files.model = path.into();
                } else {
                    files.hair = Some(path.into());
                }
            } else if key == "base.drop_hair" {
                let list = value.as_array().and_then(|a| a.iter().map(|v| v.as_integer().and_then(|i| usize::try_from(i).ok())).collect());
                self.base.get_or_insert_with(Default::default).drop_hair =
                    list.ok_or("`base.drop_hair` must be a list of strand numbers")?;
            } else if key == "base.mouth_y" {
                let y = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).filter(|y| y.is_finite());
                self.base.get_or_insert_with(Default::default).mouth_y =
                    Some(y.ok_or("`base.mouth_y` must be a height in metres, as the file has it")? as f32);
            } else if key == "base.bake" {
                self.paint.bake = value.as_bool().ok_or("`base.bake` must be true or false")?;
            } else if key == "base.material" {
                self.paint.materials = crate::base::parse_materials(value)?;
            } else if key == "body" {
                self.body = Some(crate::body::parse(value)?);
            } else if key == "expressions" {
                self.expressions = crate::expressions::parse(value)?;
            } else if key == "sliders" {
                self.sliders = crate::sliders::parse(value)?;
            } else if key == "hair.strand" {
                self.strands = strands(value)?;
            } else if let Some(param) = find(&key) {
                let value = check(param, value)?;
                self.values.insert(param.key, value);
                self.given.push(param.key);
            } else if let Some(inner) = value.as_table() {
                if !PARAMS.iter().any(|p| p.key.starts_with(&format!("{key}."))) {
                    return Err(format!("unknown table `[{key}]`; did you mean `{}`?", nearest(&key)));
                }
                self.read(&key, inner)?;
            } else {
                return Err(format!("unknown parameter `{key}`; did you mean `{}`?", nearest(&key)));
            }
        }
        Ok(())
    }

    /// A copy with one number changed, kept within the accepted limits.
    pub fn with(&self, key: &str, value: f32) -> Character {
        let mut out = self.clone();
        if let Some(Param { key, kind: Kind::Number { hard, whole, .. }, .. }) = find(key) {
            let value = value.clamp(hard.0, hard.1);
            out.values.insert(key, Value::Number(if *whole { value.round() } else { value }));
        }
        out
    }

    /// Every parameter with the value in effect, defaults included.
    pub fn resolved(&self) -> serde_json::Map<String, serde_json::Value> {
        self.values
            .iter()
            .map(|(key, value)| {
                let value = match value {
                    Value::Number(v) => ((*v as f64 * 100_000.0).round() / 100_000.0).into(),
                    Value::Color([r, g, b]) => format!("#{r:02x}{g:02x}{b:02x}").into(),
                    Value::Choice(c) => (*c).into(),
                };
                (key.to_string(), value)
            })
            .chain(self.sliders.iter().map(|&(i, v)| {
                let value = ((v as f64 * 100_000.0).round() / 100_000.0).into();
                (format!("sliders.{}", crate::sliders::catalogue()[i].id), value)
            }))
            .collect()
    }

    pub fn beyond_safe(&self) -> Vec<Unsafe> {
        PARAMS
            .iter()
            .filter_map(|p| match p.kind {
                Kind::Number { safe, .. } => {
                    let value = self.num(p.key);
                    (value < safe.0 - 1e-5 || value > safe.1 + 1e-5).then_some(Unsafe { key: p.key, value, safe })
                }
                _ => None,
            })
            .collect()
    }
}

fn check(param: &Param, value: &toml::Value) -> Result<Value, String> {
    let key = param.key;
    match param.kind {
        Kind::Number { hard, whole, .. } => {
            let v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))
                .ok_or_else(|| format!("`{key}` must be a number ({})", param.doc))? as f32;
            if whole && v.fract() != 0.0 {
                return Err(format!("`{key}` must be a whole number, not {v}"));
            }
            if !v.is_finite() || v < hard.0 || v > hard.1 {
                return Err(format!("`{key}` = {v} is out of range {}..{} ({})", hard.0, hard.1, param.doc));
            }
            Ok(Value::Number(v))
        }
        Kind::Color { .. } => value
            .as_str()
            .and_then(parse_color)
            .map(Value::Color)
            .ok_or_else(|| format!("`{key}` must be a colour like \"#a1b2c3\"")),
        Kind::Choice { options } => value
            .as_str()
            .and_then(|s| options.iter().find(|o| **o == s))
            .map(|o| Value::Choice(o))
            .ok_or_else(|| format!("`{key}` must be one of: {}", options.join(", "))),
    }
}

fn strands(value: &toml::Value) -> Result<Vec<Strand>, String> {
    let bad = || "`[[hair.strand]]` needs `points = [[x, y, z, width, thickness], ...]` with 2 to 12 points".to_string();
    let list = value.as_array().ok_or_else(bad)?;
    if list.len() > 24 {
        return Err("at most 24 `[[hair.strand]]` entries".into());
    }
    list.iter()
        .map(|entry| {
            let table = entry.as_table().ok_or_else(bad)?;
            if table.keys().any(|k| k != "points") {
                return Err(bad());
            }
            let points = table.get("points").and_then(|p| p.as_array()).ok_or_else(bad)?;
            if !(2..=12).contains(&points.len()) {
                return Err(bad());
            }
            let points = points
                .iter()
                .map(|p| {
                    let p = p.as_array().filter(|p| p.len() == 5).ok_or_else(bad)?;
                    let mut out = [0.0; 5];
                    for (slot, v) in out.iter_mut().zip(p) {
                        *slot = v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).ok_or_else(bad)? as f32;
                        if !slot.is_finite() || slot.abs() > 4.0 {
                            return Err("a strand point is further than 4 head heights away".to_string());
                        }
                    }
                    Ok(out)
                })
                .collect::<Result<_, _>>()?;
            Ok(Strand { points })
        })
        .collect()
}

fn nearest(key: &str) -> &'static str {
    let distance = |a: &str, b: &str| {
        let b: Vec<char> = b.chars().collect();
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, ca) in a.chars().enumerate() {
            let mut diagonal = row[0];
            row[0] = i + 1;
            for j in 0..b.len() {
                let next = (diagonal + usize::from(ca != b[j])).min(row[j] + 1).min(row[j + 1] + 1);
                diagonal = row[j + 1];
                row[j + 1] = next;
            }
        }
        row[b.len()]
    };
    PARAMS.iter().map(|p| p.key).min_by_key(|k| distance(key, k)).unwrap_or("name")
}

/// The parameter document, generated from the table above.
pub fn document() -> String {
    let mut out = String::from(
        "# character.toml parameters\n\n\
         Generated from the parameter registry (`tametsume-character params`). Do not edit by hand.\n\n\
         A file needs `name` and then only what differs from the defaults. A value outside `safe` is\n\
         accepted with a `beyond_safe` warning; outside `limits` it is an error. `left`/`right` below mean\n\
         the character's own.\n",
    );
    let mut group = "";
    for p in PARAMS {
        let (table, name) = p.key.rsplit_once('.').expect("grouped key");
        if table != group {
            group = table;
            out += &format!("\n## [{table}]\n\n| key | default | safe | limits | meaning |\n|---|---|---|---|---|\n");
        }
        let (default, safe, hard) = match p.kind {
            Kind::Number { default, safe, hard, .. } => {
                (default.to_string(), format!("{}..{}", safe.0, safe.1), format!("{}..{}", hard.0, hard.1))
            }
            Kind::Color { default } => (default.to_string(), "#rrggbb".into(), String::new()),
            Kind::Choice { options } => (options[0].to_string(), options.join(", "), String::new()),
        };
        out += &format!("| `{name}` | {default} | {safe} | {hard} | {} |\n", p.doc);
    }
    out += "\n";
    out += &crate::sliders::document();
    out += &crate::expressions::document();
    out += &crate::body::document();
    out += "\n## [base]: correcting a finished VRM\n\n\
        `model = \"avatar.vrm\"` (VRM 0.x from VRoid) switches to correcting that avatar; paths are\n\
        relative to the character file. `hair = \"other.vrm\"` takes the hair of another file with the\n\
        same licence terms, and `drop_hair = [0, 1]` leaves out the strands numbered on the sheet and in\n\
        the report's `hair_strands`. Only the `base.*` values change the shape then. Colours repaint the\n\
        avatar only when written: `hair.color`, `hair.tip_color`, `hair.shade_color`,\n\
        `eyes.iris.top_color`, `eyes.iris.bottom_color`, `skin.color`, `brows.color`, `eyes.lash.color`,\n\
        `outfit.color`, `outfit.shade_color`, `[outfit.legwear]`; `shading.*` likewise. A shade colour is\n\
        written as the MToon `_ShadeColor`, a multiplier: the shade colour over the lit one.\n\n\
        `[base.material.\"<name>\"]` takes `color` and `shade_color` for every material whose name\n\
        contains `<name>` (`Tops`, `Bottoms`, `Shoes`, ...). `bake = true` writes `brows.color` and\n\
        `eyes.lash.color` into their textures. `mouth_y = 1.38` gives the mouth's height in metres for\n\
        a face whose mouth cannot be found on the texture.\n";
    out += "\n## [[hair.strand]]\n\n\
        Extra hand-placed locks (an antenna lock, a long tress). `points` is 2 to 12 entries of\n\
        `[x, y, z, width, thickness]` in head heights: x toward the character's left, y up from the chin,\n\
        z toward the face. The crown is at y = 1.\n\n\
        ```toml\n[[hair.strand]]\npoints = [[0.0, 1.0, 0.05, 0.05, 0.012], [0.02, 1.17, 0.09, 0.03, 0.01], [0.09, 1.19, 0.13, 0.0, 0.0]]\n```\n";
    out
}
