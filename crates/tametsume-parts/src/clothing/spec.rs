//! The data file: garments by name and a few settings each, every one ranged and documented.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Shirt,
    Jacket,
    Coat,
    Trousers,
    Shorts,
    Skirt,
    Bodysuit,
    Stockings,
    Gloves,
}

pub const KINDS: [(&str, Kind); 9] = [
    ("shirt", Kind::Shirt),
    ("jacket", Kind::Jacket),
    ("coat", Kind::Coat),
    ("trousers", Kind::Trousers),
    ("shorts", Kind::Shorts),
    ("skirt", Kind::Skirt),
    ("bodysuit", Kind::Bodysuit),
    ("stockings", Kind::Stockings),
    ("gloves", Kind::Gloves),
];

impl Kind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|k| k.1 == self).map_or("", |k| k.0)
    }

    /// The numbers this kind has.
    fn numbers(self) -> &'static [&'static str] {
        match self {
            Kind::Shirt | Kind::Jacket | Kind::Coat => &["looseness", "length", "sleeve", "flare", "open", "folds"],
            Kind::Trousers | Kind::Shorts => &["looseness", "length", "flare", "folds", "rise"],
            Kind::Skirt => &["looseness", "length", "flare", "pleats", "folds", "rise"],
            Kind::Bodysuit => &["length", "sleeve", "folds"],
            Kind::Stockings => &["top"],
            Kind::Gloves => &["length", "folds"],
        }
    }

    fn collars(self) -> &'static [&'static str] {
        match self {
            Kind::Shirt => &["none", "crew", "stand", "fold"],
            Kind::Jacket | Kind::Coat => &["none", "crew", "stand", "fold", "lapel"],
            Kind::Bodysuit => &["none", "crew", "stand"],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Collar {
    None,
    /// A trimmed round neck.
    Crew,
    Stand,
    Fold,
    Lapel,
}

#[derive(Clone, Debug)]
pub struct Garment {
    pub kind: Kind,
    pub color: [u8; 3],
    pub shade: [u8; 3],
    pub trim: [u8; 3],
    pub looseness: f32,
    pub length: f32,
    pub sleeve: f32,
    pub flare: f32,
    pub collar: Collar,
    pub open: f32,
    pub folds: f32,
    pub pleats: u32,
    pub rise: f32,
    pub top: f32,
    /// Which cloth it is cut from (`cloth.rs`): how heavy, how it folds, how far it gives.
    pub fabric: &'static str,
}

/// A number's name, its range for a kind, and what it means.
pub struct Number {
    pub low: f32,
    pub high: f32,
    pub text: &'static str,
}

pub fn number(kind: Kind, name: &str) -> Option<Number> {
    let (low, high, text) = match (name, kind) {
        ("looseness", _) => (0.0, 1.0, "0 close to the body, 1 hanging free from its widest places"),
        ("length", Kind::Shirt | Kind::Jacket) => (-0.3, 0.3, "the hem, as a share of the leg below the hip joint (negative above it): 0 at the hip"),
        ("length", Kind::Coat) => (0.3, 0.95, "where the tails end: 0 hip joint, 0.5 knee, 1 ankle"),
        ("length", Kind::Trousers) => (0.5, 1.0, "where the legs end: 0.5 knee, 1 ankle"),
        ("length", Kind::Shorts) => (0.08, 0.5, "where the legs end: 0.5 knee"),
        ("length", Kind::Skirt) => (0.12, 0.95, "where the hem falls: 0 hip joint, 0.5 knee, 1 ankle"),
        ("length", Kind::Bodysuit) => (0.0, 1.0, "how far down the legs it goes, 0 none"),
        ("length", Kind::Gloves) => (0.0, 0.85, "how far up the arm: 0 the wrist, 0.5 near the elbow"),
        ("sleeve", _) => (0.0, 1.0, "0 none, 0.5 to the elbow, 1 to the wrist"),
        ("flare", Kind::Shirt | Kind::Jacket | Kind::Coat) => (0.0, 1.0, "how wide the cuff opens, 0 fitted"),
        ("flare", Kind::Trousers | Kind::Shorts) => (0.0, 1.0, "how wide the hem opens, 0 straight"),
        ("flare", Kind::Skirt) => (0.0, 1.0, "how fast it widens going down"),
        ("open", _) => (0.0, 1.0, "how far the front hangs open, 0 closed"),
        ("folds", _) => (0.0, 1.5, "size of the drawn creases, 0 none"),
        ("pleats", _) => (0.0, 36.0, "pleats round the skirt, a whole number, 0 for none"),
        ("rise", _) => (0.0, 1.0, "waist height: 0 on the hips, 1 at the narrowest of the waist"),
        ("top", _) => (0.12, 0.8, "where the upper edge is: 0 hip joint, 0.5 knee, 1 ankle"),
        _ => return None,
    };
    Some(Number { low, high, text })
}

fn base(kind: Kind) -> Garment {
    let mut g = Garment {
        kind,
        color: [236, 236, 240],
        shade: [0; 3],
        trim: [60, 70, 110],
        looseness: 0.25,
        length: 0.0,
        sleeve: 1.0,
        flare: 0.0,
        collar: Collar::None,
        open: 0.0,
        folds: 1.0,
        pleats: 0,
        rise: 0.5,
        top: 0.25,
        fabric: match kind {
            Kind::Coat | Kind::Jacket | Kind::Skirt => "wool",
            Kind::Trousers => "denim",
            Kind::Bodysuit | Kind::Stockings => "silk",
            Kind::Gloves => "leather",
            _ => "cotton",
        },
    };
    match kind {
        Kind::Shirt => {
            g.length = -0.05;
            g.collar = Collar::Fold;
        }
        Kind::Jacket => {
            g.length = 0.06;
            g.looseness = 0.35;
            g.collar = Collar::Lapel;
            g.color = [40, 48, 86];
            g.trim = [200, 170, 90];
        }
        Kind::Coat => {
            g.length = 0.72;
            g.looseness = 0.4;
            g.flare = 0.3;
            g.open = 0.25;
            g.collar = Collar::Lapel;
            g.color = [70, 52, 48];
            g.trim = [30, 24, 22];
        }
        Kind::Trousers => {
            g.length = 0.97;
            g.color = [58, 64, 90];
            g.rise = 0.45;
        }
        Kind::Shorts => {
            g.length = 0.3;
            g.color = [120, 110, 84];
            g.rise = 0.4;
        }
        Kind::Skirt => {
            g.length = 0.38;
            g.flare = 0.4;
            g.pleats = 20;
            g.looseness = 0.2;
            g.color = [48, 60, 110];
        }
        Kind::Bodysuit => {
            g.length = 1.0;
            g.color = [40, 44, 70];
            g.collar = Collar::Stand;
            g.folds = 0.8;
        }
        Kind::Stockings => {
            g.color = [30, 30, 38];
            g.top = 0.28;
        }
        Kind::Gloves => {
            g.length = 0.12;
            g.color = [40, 36, 40];
            g.folds = 1.0;
        }
    }
    g
}

pub fn color(text: &str) -> Result<[u8; 3], String> {
    let hex = text.strip_prefix('#').unwrap_or("");
    let digits: Vec<u8> = hex.chars().filter_map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    if digits.len() != hex.len() {
        return Err(format!("`{text}` is not a colour; write it as #rrggbb"));
    }
    match digits.len() {
        6 => Ok([0, 1, 2].map(|i| digits[2 * i] * 16 + digits[2 * i + 1])),
        3 => Ok([0, 1, 2].map(|i| digits[i] * 17)),
        _ => Err(format!("`{text}` is not a colour; write it as #rrggbb")),
    }
}

/// The tone a colour takes in shade: darker and cooler, as drawn.
pub fn shade_of(c: [u8; 3]) -> [u8; 3] {
    [c[0] as f32 * 0.66, c[1] as f32 * 0.70 + 3.0, c[2] as f32 * 0.82 + 8.0].map(|v| v.clamp(0.0, 255.0) as u8)
}

pub fn parse_garment(table: &toml::Table) -> Result<Garment, String> {
    let name = table.get("type").and_then(|v| v.as_str()).ok_or_else(|| {
        format!("a garment needs `type`, one of {}", KINDS.map(|k| k.0).join(", "))
    })?;
    let kind = KINDS.iter().find(|k| k.0 == name).map(|k| k.1).ok_or_else(|| format!("no garment `{name}`; one of {}", KINDS.map(|k| k.0).join(", ")))?;
    let mut g = base(kind);
    let mut shade = None;
    for (key, value) in table {
        let key = key.as_str();
        match key {
            "type" => {}
            "color" | "shade" | "trim" => {
                let text = value.as_str().ok_or_else(|| format!("{name}: `{key}` is a colour such as \"#cc3355\""))?;
                let c = color(text).map_err(|e| format!("{name}: {e}"))?;
                match key {
                    "color" => g.color = c,
                    "trim" => g.trim = c,
                    _ => shade = Some(c),
                }
            }
            "fabric" => {
                let text = value.as_str().unwrap_or("");
                g.fabric = super::cloth::FABRICS.iter().find(|f| f.name == text).map(|f| f.name).ok_or_else(|| {
                    format!("{name}: fabric `{text}`; one of {}", super::cloth::FABRICS.map(|f| f.name).join(", "))
                })?;
            }
            "collar" => {
                let text = value.as_str().unwrap_or("");
                if !kind.collars().contains(&text) {
                    let allowed = kind.collars();
                    return Err(if allowed.is_empty() {
                        format!("a {name} has no collar")
                    } else {
                        format!("{name}: collar `{text}`; one of {}", allowed.join(", "))
                    });
                }
                g.collar = match text {
                    "none" => Collar::None,
                    "crew" => Collar::Crew,
                    "stand" => Collar::Stand,
                    "fold" => Collar::Fold,
                    _ => Collar::Lapel,
                };
            }
            _ => {
                if !kind.numbers().contains(&key) {
                    let mut known: Vec<&str> = vec!["type", "color", "shade", "trim", "fabric"];
                    if !kind.collars().is_empty() {
                        known.push("collar");
                    }
                    known.extend(kind.numbers());
                    return Err(format!("{name}: no setting `{key}`; its settings are {}", known.join(", ")));
                }
                let info = number(kind, key).ok_or_else(|| format!("{name}: no setting `{key}`"))?;
                let v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64)).ok_or_else(|| format!("{name}: `{key}` is a number"))? as f32;
                if !(info.low..=info.high).contains(&v) || (key == "pleats" && v.fract() != 0.0) {
                    return Err(format!("{name}: `{key}` = {v} is out of range; {} to {}: {}", info.low, info.high, info.text));
                }
                match key {
                    "looseness" => g.looseness = v,
                    "length" => g.length = v,
                    "sleeve" => g.sleeve = v,
                    "flare" => g.flare = v,
                    "open" => g.open = v,
                    "folds" => g.folds = v,
                    "pleats" => g.pleats = v as u32,
                    "rise" => g.rise = v,
                    _ => g.top = v,
                }
            }
        }
    }
    g.shade = shade.unwrap_or_else(|| shade_of(g.color));
    Ok(g)
}

pub struct Spec {
    pub garments: Vec<Garment>,
    pub detail: f32,
}

pub const MAX_GARMENTS: usize = 7;

pub fn presets() -> Result<Vec<(String, Vec<toml::Table>, Option<f64>)>, String> {
    let file: toml::Table = include_str!("../../clothing.toml").parse().map_err(|e: toml::de::Error| format!("clothing.toml: {e}"))?;
    let list = file.get("preset").and_then(|v| v.as_array()).ok_or("clothing.toml: no presets")?;
    list.iter()
        .map(|p| {
            let t = p.as_table().ok_or("clothing.toml: a preset is a table")?;
            let name = t.get("name").and_then(|v| v.as_str()).ok_or("clothing.toml: a preset needs a name")?.to_string();
            let g = t.get("garment").and_then(|v| v.as_array()).ok_or("clothing.toml: a preset needs garments")?;
            Ok((name, g.iter().filter_map(|g| g.as_table().cloned()).collect(), t.get("detail").and_then(|v| v.as_float())))
        })
        .collect()
}

pub fn parse(spec: &toml::Table) -> Result<Spec, String> {
    if let Some(key) = spec.keys().find(|k| !["preset", "detail", "garment"].contains(&k.as_str())) {
        return Err(format!("clothing: no setting `{key}`; there are `preset`, `detail` and `[[clothing.garment]]`"));
    }
    let mut tables: Vec<toml::Table> = Vec::new();
    let mut preset_detail = None;
    if let Some(v) = spec.get("preset") {
        let name = v.as_str().ok_or("`preset` is a name")?;
        let all = presets()?;
        let found = all.iter().find(|p| p.0 == name).ok_or_else(|| format!("no clothing preset `{name}`; one of {}", all.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(", ")))?;
        tables = found.1.clone();
        preset_detail = found.2;
    }
    if let Some(v) = spec.get("garment") {
        let list = v.as_array().ok_or("`garment` is a list: [[clothing.garment]]")?;
        for g in list {
            tables.push(g.as_table().ok_or("a garment is a table")?.clone());
        }
    }
    if tables.is_empty() {
        return Err(format!("clothing: give a `preset` or at least one [[clothing.garment]]; types are {}", KINDS.map(|k| k.0).join(", ")));
    }
    if tables.len() > MAX_GARMENTS {
        return Err(format!("clothing: at most {MAX_GARMENTS} garments, the first worn first"));
    }
    let detail = match spec.get("detail") {
        None => preset_detail.unwrap_or(1.0) as f32,
        Some(v) => {
            let d = v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).ok_or("`detail` is a number")? as f32;
            if !(0.6..=2.0).contains(&d) {
                return Err(format!("`detail` = {d} is out of range; 0.6 to 2: how fine the cloth is meshed, 1 for a game character"));
            }
            d
        }
    };
    let garments = tables.iter().map(parse_garment).collect::<Result<Vec<_>, _>>()?;
    Ok(Spec { garments, detail })
}

impl Garment {
    /// The cloth it is cut from. Pleats are pressed in, so a pleated skirt resists bending along them.
    pub fn cloth(&self) -> Option<super::cloth::Fabric> {
        let mut f = super::cloth::fabric(self.fabric)?;
        if self.kind == Kind::Skirt && self.pleats > 0 {
            f.bend *= 0.02;
        }
        Some(f)
    }
}
