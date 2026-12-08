//! The data of a shoe: named, ranged values, with presets from `shoes.toml`.

use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Upper {
    Closed,
    Sandal,
    Geta,
    Tabi,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Heel {
    Wedge,
    Block,
    Stiletto,
}

#[derive(Clone, Debug)]
pub struct Design {
    pub upper: Upper,
    pub toe_round: f32,
    pub toe_room: f32,
    pub width: f32,
    pub toe_depth: f32,
    pub sole: f32,
    pub heel: f32,
    pub heel_shape: Heel,
    pub welt: f32,
    pub collar: f32,
    pub throat: f32,
    pub shaft: f32,
    pub shaft_ease: f32,
    pub flare: f32,
    pub cuff: f32,
    pub laces: usize,
    pub straps: usize,
    pub ankle_strap: bool,
    pub buckles: bool,
    pub toe_cap: bool,
    pub heel_cap: bool,
    pub plates: bool,
    pub color: [u8; 3],
    pub sole_color: [u8; 3],
    pub accent: [u8; 3],
    /// Not a key of the file: the old boxy heel and flat ramp of an instep, which the tests
    /// build to see that the profile check catches them.
    /// 0 is the shape that ships, 1 the boxy one, 2 the milder shape of the first attempt.
    pub flat_profile: u8,
}

enum Kind {
    Number(f32, f32),
    Count(i64),
    Flag,
    Choice(&'static [&'static str]),
    Color,
}

const FIELDS: [(&str, Kind); 25] = [
    ("upper", Kind::Choice(&["closed", "sandal", "geta", "tabi"])),
    ("toe_round", Kind::Number(0.0, 1.0)),
    ("toe_room", Kind::Number(3.0, 70.0)),
    ("width", Kind::Number(1.0, 30.0)),
    ("toe_depth", Kind::Number(2.0, 30.0)),
    ("sole", Kind::Number(3.0, 90.0)),
    ("heel", Kind::Number(3.0, 130.0)),
    ("heel_shape", Kind::Choice(&["wedge", "block", "stiletto"])),
    ("welt", Kind::Number(0.0, 15.0)),
    ("collar", Kind::Number(55.0, 110.0)),
    ("throat", Kind::Number(35.0, 125.0)),
    ("shaft", Kind::Number(0.0, 0.95)),
    ("shaft_ease", Kind::Number(3.0, 45.0)),
    ("flare", Kind::Number(0.0, 40.0)),
    ("cuff", Kind::Number(0.0, 70.0)),
    ("laces", Kind::Count(8)),
    ("straps", Kind::Count(4)),
    ("ankle_strap", Kind::Flag),
    ("buckles", Kind::Flag),
    ("toe_cap", Kind::Flag),
    ("heel_cap", Kind::Flag),
    ("plates", Kind::Flag),
    ("color", Kind::Color),
    ("sole_color", Kind::Color),
    ("accent", Kind::Color),
];

pub fn field_names() -> impl Iterator<Item = &'static str> {
    FIELDS.iter().map(|f| f.0)
}

static FILE: LazyLock<toml::Table> = LazyLock::new(|| include_str!("../../shoes.toml").parse().expect("shoes.toml"));

pub fn presets() -> Vec<&'static str> {
    FILE["preset"].as_table().expect("presets").keys().map(String::as_str).collect()
}

fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0)))
}

fn valid(name: &str, kind: &Kind, value: &toml::Value) -> Result<(), String> {
    let number = || value.as_float().or_else(|| value.as_integer().map(|i| i as f64));
    let (ok, allowed) = match kind {
        Kind::Number(low, high) => (number().is_some_and(|v| v >= *low as f64 && v <= *high as f64), format!("a number {low}..{high}")),
        Kind::Count(high) => (value.as_integer().is_some_and(|v| (0..=*high).contains(&v)), format!("a whole number 0..{high}")),
        Kind::Flag => (value.is_bool(), "true or false".into()),
        Kind::Choice(of) => (value.as_str().is_some_and(|v| of.contains(&v)), format!("one of {}", of.join(", "))),
        Kind::Color => (value.as_str().and_then(color).is_some(), "a colour like \"#a0b0c0\"".into()),
    };
    if ok { Ok(()) } else { Err(format!("`{name}` = {value} is not allowed: give {allowed}")) }
}

impl Design {
    pub fn new(spec: &toml::Table) -> Result<Design, String> {
        let preset = match spec.get("preset") {
            None => "sneaker",
            Some(v) => v.as_str().filter(|n| presets().contains(n)).ok_or_else(|| format!("`preset` = {v}: give one of {}", presets().join(", ")))?,
        };
        let mut all = FILE["base"].as_table().expect("base").clone();
        all.extend(FILE["preset"][preset].as_table().expect("preset").clone());
        for (key, value) in spec.iter().filter(|(k, _)| *k != "preset") {
            if !field_names().any(|n| n == key) {
                return Err(format!("unknown key `{key}` in [shoes]; keys are preset, {}", field_names().collect::<Vec<_>>().join(", ")));
            }
            all.insert(key.clone(), value.clone());
        }
        // A higher sole under the ball takes the heel with it unless the file says otherwise.
        if spec.contains_key("sole") && !spec.contains_key("heel") {
            let number = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).unwrap_or(0.0);
            let table = |key: &str| FILE["preset"][preset].get(key).or_else(|| FILE["base"].get(key)).map_or(0.0, number);
            let heel = number(&all["sole"]) + table("heel") - table("sole");
            all.insert("heel".into(), toml::Value::Float(heel));
        }
        for (name, kind) in &FIELDS {
            valid(name, kind, &all[*name])?;
        }
        let number = |k: &str| all[k].as_float().or_else(|| all[k].as_integer().map(|i| i as f64)).unwrap_or(0.0) as f32;
        let count = |k: &str| all[k].as_integer().unwrap_or(0) as usize;
        let flag = |k: &str| all[k].as_bool().unwrap_or(false);
        let tone = |k: &str| all[k].as_str().and_then(color).unwrap_or([0; 3]);
        let text = |k: &str| all[k].as_str().unwrap_or("");
        let d = Design {
            flat_profile: 0,
            upper: match text("upper") {
                "sandal" => Upper::Sandal,
                "geta" => Upper::Geta,
                "tabi" => Upper::Tabi,
                _ => Upper::Closed,
            },
            toe_round: number("toe_round"),
            toe_room: number("toe_room"),
            width: number("width"),
            toe_depth: number("toe_depth"),
            sole: number("sole"),
            heel: number("heel"),
            heel_shape: match text("heel_shape") {
                "block" => Heel::Block,
                "stiletto" => Heel::Stiletto,
                _ => Heel::Wedge,
            },
            welt: number("welt"),
            collar: number("collar"),
            throat: number("throat"),
            shaft: number("shaft"),
            shaft_ease: number("shaft_ease"),
            flare: number("flare"),
            cuff: number("cuff"),
            laces: count("laces"),
            straps: count("straps"),
            ankle_strap: flag("ankle_strap"),
            buckles: flag("buckles"),
            toe_cap: flag("toe_cap"),
            heel_cap: flag("heel_cap"),
            plates: flag("plates"),
            color: tone("color"),
            sole_color: tone("sole_color"),
            accent: tone("accent"),
        };
        if d.heel < d.sole {
            return Err(format!("`heel` ({}) is under `sole` ({}): a heel is measured from the floor, so give at least the sole", d.heel, d.sole));
        }
        if d.heel - d.sole > 85.0 {
            return Err(format!("`heel` may be at most 85 above `sole` ({}): a foot cannot be pitched further", d.sole));
        }
        if d.shaft > 0.0 && d.shaft < 0.15 {
            return Err("`shaft` is 0 (a low shoe) or 0.15..0.95 of the way from ankle to knee".into());
        }
        if d.upper == Upper::Geta && (d.heel != d.sole || d.sole < 25.0) {
            return Err("geta are level boards on teeth: give `heel` equal to `sole`, at least 25".into());
        }
        if matches!(d.upper, Upper::Geta | Upper::Sandal) && (d.shaft > 0.0 || d.laces > 0 || d.plates || d.toe_cap || d.heel_cap) {
            return Err("open footwear has no `shaft`, `laces`, `plates`, `toe_cap` or `heel_cap`".into());
        }
        Ok(d)
    }
}
