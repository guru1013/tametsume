//! The `[weapon]` table: every key with its range, the types in `weapon.toml`, and errors that
//! say what is allowed.

use std::collections::BTreeMap;
use std::sync::LazyLock;
use toml::{Table, Value};

pub enum Rule {
    Num(f32, f32, f32),
    Int(i64, i64, i64),
    Flag(bool),
    /// The first is the default.
    One(&'static [&'static str]),
    Color(&'static str),
}

use Rule::{Color, Flag, Int, Num, One};

/// `(table, key, rule)`; the empty table is `[weapon]` itself.
pub const KEYS: &[(&str, &str, Rule)] = &[
    ("", "anime", Num(0.0, 2.0, 1.0)),
    ("", "game_height", Num(60.0, 1000.0, 150.0)),
    ("", "two_handed", Flag(false)),
    ("", "show_frame", Flag(false)),
    ("blade", "length", Num(0.08, 2.0, 0.7)),
    ("blade", "width", Num(0.005, 0.3, 0.04)),
    ("blade", "thickness", Num(0.001, 0.04, 0.005)),
    ("blade", "curve", Num(-0.25, 0.4, 0.0)),
    ("blade", "taper", Num(0.0, 0.8, 0.25)),
    ("blade", "profile", One(&["straight", "leaf", "flare", "waist"])),
    ("blade", "edges", Int(1, 2, 2)),
    ("blade", "tip", One(&["point", "kissaki", "clip", "round", "flat"])),
    ("blade", "tip_length", Num(0.01, 0.5, 0.1)),
    ("blade", "fuller", Flag(false)),
    ("guard", "style", One(&["none", "disc", "square", "cross", "wing", "crescent"])),
    ("guard", "span", Num(0.03, 0.5, 0.12)),
    ("guard", "thickness", Num(0.003, 0.05, 0.012)),
    ("grip", "length", Num(0.03, 0.7, 0.11)),
    ("grip", "radius", Num(0.008, 0.03, 0.016)),
    ("grip", "wrap", One(&["bands", "diamonds", "none"])),
    ("grip", "wraps", Int(0, 24, 5)),
    ("grip", "gap", Num(-0.8, 0.8, 0.1)),
    ("grip", "lean", Num(-45.0, 45.0, 0.0)),
    ("pommel", "style", One(&["cap", "none", "ball", "gem", "ring", "spike"])),
    ("pommel", "size", Num(0.008, 0.08, 0.022)),
    ("haft", "length", Num(0.3, 3.0, 1.6)),
    ("haft", "butt", Num(0.02, 1.8, 0.6)),
    ("haft", "radius", Num(0.005, 0.04, 0.016)),
    ("haft", "wraps", Int(0, 12, 2)),
    ("haft", "gap", Num(-0.9, 0.9, -0.4)),
    ("haft", "lean", Num(-45.0, 45.0, 0.0)),
    ("haft", "cap", One(&["spike", "none", "cap", "ball"])),
    ("hammer", "style", One(&["block", "mallet", "drum"])),
    ("hammer", "width", Num(0.06, 0.8, 0.24)),
    ("hammer", "face", Num(0.03, 0.3, 0.11)),
    ("hammer", "back", One(&["beak", "flat", "spike"])),
    ("hammer", "top_spike", Num(0.0, 0.3, 0.04)),
    ("hammer", "fill", Num(0.05, 1.0, 0.35)),
    ("head", "style", One(&["orb", "crystal", "crescent", "ring"])),
    ("head", "size", Num(0.02, 0.2, 0.065)),
    ("head", "prongs", Int(0, 6, 3)),
    ("head", "rings", Int(0, 6, 0)),
    ("head", "fill", Num(0.05, 1.0, 0.25)),
    ("gun", "barrel", Num(0.02, 0.9, 0.05)),
    ("gun", "bore", Num(0.004, 0.025, 0.008)),
    ("gun", "body_length", Num(0.08, 0.5, 0.18)),
    ("gun", "body_height", Num(0.025, 0.12, 0.038)),
    ("gun", "body_width", Num(0.015, 0.08, 0.028)),
    ("gun", "grip_height", Num(0.03, 0.18, 0.11)),
    ("gun", "grip_angle", Num(0.0, 30.0, 15.0)),
    ("gun", "stock", Num(0.0, 0.45, 0.0)),
    ("gun", "foregrip", Num(0.0, 0.5, 0.0)),
    ("gun", "magazine", Num(0.0, 0.2, 0.0)),
    ("gun", "scope", Flag(false)),
    ("gun", "gap", Num(-0.8, 0.2, 0.0)),
    ("gun", "fill", Num(0.1, 1.0, 0.45)),
    ("scabbard", "show", Flag(false)),
    ("scabbard", "carry", One(&["auto", "belt", "cords"])),
    ("ornament", "tassel", Num(0.0, 0.6, 0.0)),
    ("ornament", "cord", Num(0.001, 0.02, 0.006)),
    ("ornament", "gems", Flag(false)),
    ("colors", "blade", Color("#aab4c8")),
    ("colors", "edge", Color("#eef3fb")),
    ("colors", "metal", Color("#c9a14a")),
    ("colors", "grip", Color("#2d2a3a")),
    ("colors", "wrap", Color("#d9cfb8")),
    ("colors", "haft", Color("#5a3a32")),
    ("colors", "head", Color("#7d8499")),
    ("colors", "accent", Color("#c03a4a")),
    ("colors", "gem", Color("#46c8e8")),
    ("colors", "scabbard", Color("#2a2233")),
];

pub const TYPES: [&str; 10] = ["katana", "greatsword", "sword", "daggers", "spear", "scythe", "warhammer", "staff", "pistol", "rifle"];

static PRESETS: LazyLock<BTreeMap<String, Table>> = LazyLock::new(|| {
    let file: Table = include_str!("../../weapon.toml").parse().expect("weapon.toml");
    file.into_iter().map(|(k, v)| (k, v.try_into().expect("weapon.toml"))).collect()
});

/// A resolved `[weapon]`: the type's values with the file's over them.
#[derive(Clone)]
pub struct Spec {
    pub kind: &'static str,
    tables: Vec<String>,
    values: BTreeMap<(String, String), Value>,
}

impl Spec {
    /// The same weapon at real proportions.
    pub fn real(&self) -> Spec {
        let mut spec = self.clone();
        spec.values.insert((String::new(), "anime".into()), Value::Float(0.0));
        spec
    }

    /// Whether the type has this table at all.
    pub fn has(&self, table: &str) -> bool {
        self.tables.iter().any(|t| t == table)
    }

    fn get(&self, table: &str, key: &str) -> &Value {
        self.values.get(&(table.into(), key.into())).unwrap_or_else(|| panic!("no key {table}.{key}"))
    }

    pub fn num(&self, table: &str, key: &str) -> f32 {
        let v = self.get(table, key);
        v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).unwrap_or(0.0) as f32
    }

    pub fn int(&self, table: &str, key: &str) -> usize {
        self.get(table, key).as_integer().unwrap_or(0) as usize
    }

    pub fn flag(&self, table: &str, key: &str) -> bool {
        self.get(table, key).as_bool().unwrap_or(false)
    }

    pub fn word(&self, table: &str, key: &str) -> &str {
        self.get(table, key).as_str().unwrap_or("")
    }

    pub fn color(&self, key: &str) -> [u8; 3] {
        color(self.word("colors", key)).unwrap_or([255, 0, 255])
    }

    fn set(&mut self, table: &str, key: &str, value: &Value) -> Result<(), String> {
        let name = if table.is_empty() { key.to_string() } else { format!("{table}.{key}") };
        let Some((_, _, rule)) = KEYS.iter().find(|k| k.0 == table && k.1 == key) else {
            let known: Vec<&str> = KEYS.iter().filter(|k| k.0 == table).map(|k| k.1).collect();
            let extra = if table.is_empty() { format!(", type, and the tables {}", self.tables.join(", ")) } else { String::new() };
            return Err(format!("unknown key `{name}`; allowed here: {}{extra}", known.join(", ")));
        };
        let number = value.as_float().or_else(|| value.as_integer().map(|i| i as f64));
        let value = match rule {
            Num(low, high, _) => match number {
                Some(n) if n as f32 >= *low && n as f32 <= *high => Value::Float(n),
                _ => return Err(format!("`{name}` = {value} must be a number from {low} to {high}")),
            },
            Int(low, high, _) => match value.as_integer() {
                Some(n) if n >= *low && n <= *high => value.clone(),
                _ => return Err(format!("`{name}` = {value} must be a whole number from {low} to {high}")),
            },
            Flag(_) if value.is_bool() => value.clone(),
            Flag(_) => return Err(format!("`{name}` = {value} must be true or false")),
            One(words) => match value.as_str() {
                Some(w) if words.contains(&w) => value.clone(),
                _ => return Err(format!("`{name}` = {value} must be one of {}", words.join(", "))),
            },
            Color(_) => match value.as_str().and_then(color) {
                Some(_) => value.clone(),
                None => return Err(format!("`{name}` = {value} must be a colour like \"#a0b4c8\"")),
            },
        };
        self.values.insert((table.into(), key.into()), value);
        Ok(())
    }

    fn apply(&mut self, source: &Table) -> Result<(), String> {
        for (key, value) in source {
            if key == "type" {
                continue;
            }
            if let Some(table) = value.as_table() {
                if !self.has(key) {
                    return Err(format!("a {} has no `{key}` table; it has {}", self.kind, self.tables.join(", ")));
                }
                for (inner, v) in table {
                    self.set(key, inner, v)?;
                }
            } else if self.has(key) || KEYS.iter().any(|k| k.0 == key) {
                return Err(format!("`{key}` must be a table: [weapon.{key}]"));
            } else {
                self.set("", key, value)?;
            }
        }
        Ok(())
    }
}

fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let at = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

pub fn resolve(own: &Table) -> Result<Spec, String> {
    let types = TYPES.join(", ");
    let name = own.get("type").and_then(Value::as_str).ok_or_else(|| format!("give `type` in [weapon]: one of {types}"))?;
    let kind = TYPES.iter().find(|t| **t == name).copied().ok_or_else(|| format!("no weapon type `{name}`; one of {types}"))?;
    let preset = PRESETS.get(kind).ok_or_else(|| format!("weapon.toml has no `{kind}`"))?;
    let mut tables: Vec<String> = preset.iter().filter(|(_, v)| v.is_table()).map(|(k, _)| k.clone()).collect();
    tables.push("colors".into());
    tables.dedup();
    let mut spec = Spec { kind, tables, values: BTreeMap::new() };
    for (table, key, rule) in KEYS {
        let value = match rule {
            Num(_, _, d) => Value::Float(*d as f64),
            Int(_, _, d) => Value::Integer(*d),
            Flag(d) => Value::Boolean(*d),
            One(words) => Value::String(words[0].into()),
            Color(d) => Value::String((*d).into()),
        };
        spec.values.insert(((*table).into(), (*key).into()), value);
    }
    spec.apply(preset).map_err(|e| format!("weapon.toml [{kind}]: {e}"))?;
    spec.apply(own)?;
    Ok(spec)
}
