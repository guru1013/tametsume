//! The `accessory` harness: glasses, ribbons, ears, horns, chokers, scarves, belts, armour,
//! bracelets, clasps, earrings, eye patches and scabbards, each placed on a named anchor of the
//! wearer's surface, and judged on a mannequin. See CONTRACT.md.

mod anchor;
mod check;
mod make;
mod shape;
#[cfg(test)]
mod tests;

use crate::{BONES, Issue, Part, Wearer};
use anchor::Body;
use glam::Vec3;
use make::{Item, Made};
use serde_json::{Value, json};

const PRESETS: &str = include_str!("../accessory.toml");

/// What each type may be hung on, which side it takes, and what it can be told.
struct Kind {
    name: &'static str,
    about: &'static str,
    anchors: &'static [&'static str],
    sides: &'static [&'static str],
    styles: &'static [&'static str],
    length: bool,
    color: &'static str,
    accent: &'static str,
}

const KINDS: [Kind; 13] = [
    Kind { name: "glasses", about: "two rims, a bridge, nose pads and temples over the ears", anchors: &["eyes"], sides: &["middle"], styles: &["oval", "round", "square"], length: false, color: "#2b2b33", accent: "#2b2b33" },
    Kind { name: "eyepatch", about: "a patch over one eye and a strap that runs level round the head above the ears", anchors: &["eyes"], sides: &["right", "left"], styles: &[], length: false, color: "#1d1d24", accent: "#3a3a46" },
    Kind { name: "ribbon", about: "a bow with two hanging tails (spring bones), clipped on", anchors: &["head_side", "head_top", "head_back", "chest"], sides: &["left", "right", "both", "middle"], styles: &[], length: true, color: "#d4375a", accent: "#a52544" },
    Kind { name: "animal_ears", about: "a pair of upright cupped ears with a wall, a rounded base and an inner colour", anchors: &["head_side"], sides: &["both", "left", "right"], styles: &["cat", "fox", "rabbit"], length: true, color: "#c98f55", accent: "#f2b6b6" },
    Kind { name: "horns", about: "a pair of horns with a coloured tip", anchors: &["forehead", "head_side"], sides: &["both", "left", "right"], styles: &["curved", "straight", "ram"], length: true, color: "#e8e0cf", accent: "#7a5a3a" },
    Kind { name: "choker", about: "a band round the neck with a pendant", anchors: &["neck"], sides: &["middle"], styles: &[], length: false, color: "#1f1f26", accent: "#e0b84a" },
    Kind { name: "scarf", about: "two coils round the neck and two tapering, slightly twisted hanging ends with a stripe band (spring bones); style front or back", anchors: &["neck_base"], sides: &["middle"], styles: &["front", "back"], length: true, color: "#b83b3b", accent: "#f0e6d0" },
    Kind { name: "belt", about: "a belt with a buckle and up to four pouches", anchors: &["hips", "waist"], sides: &["middle"], styles: &[], length: false, color: "#6b4a2f", accent: "#d8b45a" },
    Kind { name: "shoulder_armour", about: "a domed pauldron over the shoulder cap and collarbone with three overlapping lames below, riding the upper arm", anchors: &["shoulder"], sides: &["both", "left", "right"], styles: &[], length: false, color: "#8e97a6", accent: "#d8b45a" },
    Kind { name: "bracelet", about: "a band with a stone", anchors: &["wrist", "upper_arm", "thigh"], sides: &["left", "right", "both"], styles: &[], length: false, color: "#d8b45a", accent: "#3fa9d8" },
    Kind { name: "cape_clasp", about: "two discs on the collarbones joined by a chain", anchors: &["collar"], sides: &["both"], styles: &[], length: true, color: "#d8b45a", accent: "#c4243a" },
    Kind { name: "earrings", about: "a stud and a drop (spring bone); style drop or hoop", anchors: &["ear"], sides: &["both", "left", "right"], styles: &["drop", "hoop"], length: true, color: "#d8b45a", accent: "#4aa3d8" },
    Kind { name: "scabbard", about: "a sheath slung across the back with its hilt over one shoulder", anchors: &["back"], sides: &["right", "left"], styles: &[], length: true, color: "#3a2a22", accent: "#c8a24a" },
];

const PAIRED: [&str; 8] = ["head_side", "forehead", "ear", "shoulder", "wrist", "upper_arm", "thigh", "collar"];

pub const GUIDE: &str = "`accessory`: things worn on named anchors of the body, each from a few values; checked for fit,
clashes, the face, movement and size. The mannequin has no face, so the face anchors come from an
anime head's proportions (eye line 0.40 of a head above the chin).

  [accessory]
  preset = \"scholar\"    # optional: a set of items to start from (see below)
  hair   = 12           # mm of hair over the skull: head-top anchors sit this far off the skin
  budget = 8000         # triangles for everything
  [[accessory.item]]
  type   = \"glasses\"    # the type; every type has a default anchor, side and colours
  name   = \"specs\"      # optional (defaults to the type); the same name in a file replaces a preset's item
  anchor = \"eyes\"       # where it goes (the table below)
  side   = \"both\"       # left, right, both or middle: a pair is built mirrored
  offset = [0, 0, 0]    # mm out (away from the midline), up, forward, from the anchor: -150..150
  size   = 1.0          # 0.5..2.0, about the whole item
  length = 1.0          # 0.4..2.5, of what hangs or sticks out (ribbon, ears, horns, scarf, clasp chain, earring, scabbard)
  style  = \"oval\"       # per type, below
  pouches = 2           # belt only, 0..4
  color  = \"#2b2b33\"    # main and accent, #rrggbb
  accent = \"#2b2b33\"
  allow_cover = false   # true when the item is meant to hide the face

Types, their anchors and styles (first is the default):
  glasses          two rims, a bridge, nose pads, temples over the ears
                   anchor eyes; side middle; styles oval, round, square
  eyepatch         a patch over one eye and a strap that runs level round the head above the ears
                   (it lies on the skull, not on the hair: the hair has to pass over it)
                   anchor eyes; side right, left; no style
  ribbon           a bow clipped on, with two hanging tails (spring bones)
                   anchors head_side, head_top, head_back, chest; side left, right, both, middle; length
  animal_ears      a pair of upright cupped ears: a shell with a wall, a rounded base that sits
                   into the head and an inner colour (accent) inside the cup
                   anchor head_side; side both, left, right; styles cat, fox, rabbit; length
  horns            a pair of horns with a coloured tip
                   anchors forehead, head_side; side both, left, right; styles curved, straight, ram; length
  choker           a band round the neck with a pendant
                   anchor neck; side middle
  scarf            two coils round the neck and two hanging ends that taper and turn a little,
                   each with a stripe band in the accent colour (spring bones)
                   anchor neck_base; side middle; styles front, back; length
  belt             a belt with a buckle and up to four pouches (`pouches`)
                   anchors hips, waist; side middle
  shoulder_armour  a domed pauldron over the shoulder cap reaching in over the collarbone, with three
                   overlapping lames below it over the deltoid. The neck edge and crown are skinned
                   to the chest bone, so a raised arm does not drive it into the neck; the lames
                   ride the upper arm
                   anchor shoulder; side both, left, right
  bracelet         a band with a stone
                   anchors wrist, upper_arm, thigh; side left, right, both
  cape_clasp       two discs on the collarbones joined by a chain
                   anchor collar; side both; length (the sag of the chain)
  earrings         a stud and a drop or hoop (spring bone)
                   anchor ear; side both, left, right; styles drop, hoop; length
  scabbard         a sheath and strap across the back, the hilt over one shoulder (side)
                   anchor back; side right, left; length
Anchors (computed from the wearer's surface, so they follow every body preset; metres in the
part.json `anchors`, left is -X):
  eyes         on the face at the eye line (pair; the mannequin has no face, see above)
  head_top     the crown, lifted by `hair`
  head_side    upper side of the skull, 38 degrees from the crown, lifted by `hair` (pair)
  forehead     high on the forehead, lifted by `hair` (pair)
  head_back    back of the skull, lifted by `hair`
  ear          the ear lobe on the side of the head (pair)
  collar       on the collarbones (pair)
  chest        middle of the upper chest
  back         between the shoulder blades
  shoulder     the shoulder cap (pair)
  neck         ring round the middle of the neck
  neck_base    ring round the foot of the neck, resting on the shoulders
  waist        ring round the narrow of the waist
  hips         ring low on the hips
  wrist        ring above the wrist (pair)
  upper_arm    ring round the upper arm (pair)
  thigh        ring round the thigh (pair)
Head anchors are lifted off the skull by `hair`, which the hair harness is meant to fill: ears,
horns and clips reach down to the skin so they stand on a bald mannequin too. A ring anchor is
fitted again after `offset` up, so a belt moved up still hugs the waist.

Hanging parts (ribbon tails, scarf ends, earring drops) are skinned to their parent bone in the
glTF (the shared writer has the humanoid bones only) and described in part.json `springs`:
rest joints from the fixed end to the free end, a radius, stiffness, gravity and drag, and for
every vertex of the piece its place `along` the chain (0 at the root, n-1 at the tip). `colliders`
give the body as spheres and capsules for the spring bones to rest on. Rigid items ride one bone.

Presets: scholar, beast, knight, ranger, pirate, oni

Issues (errors fail the build):
  buried          error   part of an item is inside the skin (not at its marked root); move it out
  floating        error   too many of the places that should rest on the skin are further off than 8 mm,
                          or a strap stands more than 7 mm off the skin anywhere along its length
  detached        error   a piece touches neither the rest of its item nor the body
  clash           error   two items pass through each other; move one or change its anchor
  covers_face     error   an item hides an eye, the nose or the mouth (from 0 or 20 degrees aside) unless allow_cover
  patch_off       error   an eye patch does not cover its eye
  pose_clip       error   with the head turned, nodded or tilted, or an arm raised, a rigid item goes into the body further than the skin under it does
  dangle_clip     warn    the same for a hanging part, which a spring collider has to push out
  pose_clash      warn    two items go through each other in one of those poses
  too_small       warn    at 140 px tall the best view of an item is under 6 px (error under 2.5 px)
  over_budget     error   more triangles than `budget`
";

/// A whole item as written: the file's table over the preset's, checked and given defaults.
struct Spec {
    name: String,
    kind: &'static Kind,
    anchor: &'static str,
    side: String,
    size: f32,
    length: f32,
    offset: [f32; 3],
    color: [u8; 3],
    accent: [u8; 3],
    style: &'static str,
    pouches: usize,
    allow_cover: bool,
}

fn color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    let digits: Vec<u8> = hex.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
    match digits.len() {
        6 => Some([0, 1, 2].map(|i| digits[2 * i] * 16 + digits[2 * i + 1])),
        3 => Some([0, 1, 2].map(|i| digits[i] * 17)),
        _ => None,
    }
}

fn number(table: &toml::Table, key: &str, low: f32, high: f32, who: &str) -> Result<Option<f32>, String> {
    let Some(value) = table.get(key) else { return Ok(None) };
    let v = value.as_float().or_else(|| value.as_integer().map(|i| i as f32 as f64)).ok_or_else(|| format!("{who}: `{key}` must be a number"))? as f32;
    if !(low..=high).contains(&v) || !v.is_finite() {
        return Err(format!("{who}: `{key}` = {v} is outside {low}..{high}"));
    }
    Ok(Some(v))
}

const ITEM_KEYS: [&str; 13] = ["type", "name", "anchor", "side", "offset", "size", "length", "style", "pouches", "color", "accent", "allow_cover", "remove"];

fn parse_item(table: &toml::Table, position: usize) -> Result<Spec, String> {
    let kind_name = table.get("type").and_then(|v| v.as_str()).ok_or_else(|| format!("item {position}: give `type` (one of {})", KINDS.map(|k| k.name).join(", ")))?;
    let kind = KINDS.iter().find(|k| k.name == kind_name).ok_or_else(|| format!("item {position}: no type `{kind_name}`; one of {}", KINDS.map(|k| k.name).join(", ")))?;
    let name = table.get("name").map(|v| v.as_str().ok_or_else(|| format!("item {position}: `name` must be text"))).transpose()?.unwrap_or(kind.name).to_string();
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return Err(format!("item {position}: `name` = \"{name}\" may hold letters, digits, - and _ only"));
    }
    let who = format!("item `{name}`");
    for key in table.keys() {
        let extra = match key.as_str() {
            "style" => kind.styles.is_empty(),
            "length" => !kind.length,
            "pouches" => kind.name != "belt",
            other => !ITEM_KEYS.contains(&other),
        };
        if extra {
            let allowed: Vec<&str> = ITEM_KEYS.iter().copied().filter(|k| match *k {
                "style" => !kind.styles.is_empty(),
                "length" => kind.length,
                "pouches" => kind.name == "belt",
                _ => true,
            }).collect();
            return Err(format!("{who}: `{key}` is not allowed on a {}; the keys are {}", kind.name, allowed.join(", ")));
        }
    }
    let text = |key: &str| table.get(key).map(|v| v.as_str().ok_or_else(|| format!("{who}: `{key}` must be text"))).transpose();
    let anchor = match text("anchor")? {
        None => kind.anchors[0],
        Some(a) => *kind.anchors.iter().find(|k| **k == a).ok_or_else(|| format!("{who}: a {} goes on {} (not `{a}`)", kind.name, kind.anchors.join(", ")))?,
    };
    let paired = PAIRED.contains(&anchor);
    let allowed: Vec<&str> = if paired {
        kind.sides.iter().copied().filter(|s| *s != "middle").collect()
    } else if matches!(kind.name, "eyepatch" | "scabbard") {
        kind.sides.to_vec()
    } else {
        vec!["middle"]
    };
    let side = text("side")?.unwrap_or(allowed[0]);
    if !allowed.contains(&side) {
        return Err(format!("{who}: `side` = \"{side}\" does not fit a {} on `{anchor}`; use {}", kind.name, allowed.join(", ")));
    }
    let style = match text("style")? {
        None => kind.styles.first().copied().unwrap_or(""),
        Some(s) => *kind.styles.iter().find(|k| **k == s).ok_or_else(|| format!("{who}: style `{s}`; a {} has {}", kind.name, kind.styles.join(", ")))?,
    };
    let offset = match table.get("offset") {
        None => [0.0; 3],
        Some(v) => {
            let list = v.as_array().filter(|a| a.len() == 3).ok_or_else(|| format!("{who}: `offset` is [out, up, forward] in mm"))?;
            let mut o = [0.0; 3];
            for (slot, n) in o.iter_mut().zip(list) {
                *slot = n.as_float().or_else(|| n.as_integer().map(|i| i as f64)).filter(|v| (-150.0..=150.0).contains(v)).ok_or_else(|| format!("{who}: each `offset` number is -150..150 mm"))? as f32;
            }
            o
        }
    };
    let paint = |key: &str, default: &str| -> Result<[u8; 3], String> {
        let t = text(key)?.unwrap_or(default);
        color(t).ok_or_else(|| format!("{who}: `{key}` = \"{t}\" is not a colour like #c83c50"))
    };
    let pouches = number(table, "pouches", 0.0, 4.0, &who)?.map_or(2, |v| v.round() as usize);
    let allow = table.get("allow_cover").map(|v| v.as_bool().ok_or_else(|| format!("{who}: `allow_cover` is true or false"))).transpose()?.unwrap_or(false);
    Ok(Spec {
        name: name.clone(),
        kind,
        anchor,
        side: side.into(),
        size: number(table, "size", 0.5, 2.0, &who)?.unwrap_or(1.0),
        length: number(table, "length", 0.4, 2.5, &who)?.unwrap_or(1.0),
        offset,
        color: paint("color", kind.color)?,
        accent: paint("accent", kind.accent)?,
        style,
        pouches,
        allow_cover: allow,
    })
}

/// The items of a preset by name.
fn preset_items(name: &str) -> Result<Vec<toml::Table>, String> {
    let file: toml::Table = PRESETS.parse().map_err(|e: toml::de::Error| format!("accessory.toml: {e}"))?;
    let presets = file.get("preset").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let found = presets.iter().filter_map(|p| p.as_table()).find(|p| p.get("name").and_then(|n| n.as_str()) == Some(name));
    match found {
        Some(p) => Ok(p.get("item").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|i| i.as_table().cloned()).collect()).unwrap_or_default()),
        None => Err(format!("no accessory preset `{name}`; one of {}", preset_names().join(", "))),
    }
}

pub fn preset_names() -> Vec<String> {
    let file: toml::Table = PRESETS.parse().unwrap_or_default();
    file.get("preset").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|p| p.get("name")?.as_str().map(String::from)).collect()
}

/// The preset's items with the file's over them, then the file's own.
fn gather(spec: &toml::Table) -> Result<Vec<Spec>, String> {
    for key in spec.keys() {
        if !["preset", "hair", "budget", "item"].contains(&key.as_str()) {
            return Err(format!("[accessory]: unknown key `{key}`; the keys are preset, hair, budget, item"));
        }
    }
    let mut tables: Vec<toml::Table> = match spec.get("preset") {
        None => Vec::new(),
        Some(v) => preset_items(v.as_str().ok_or("`preset` must be text")?)?,
    };
    let own: Vec<toml::Table> = match spec.get("item") {
        None => Vec::new(),
        Some(v) => v.as_array().ok_or("`item` is a list: [[accessory.item]]")?.iter().map(|i| i.as_table().cloned().ok_or("each `item` is a table")).collect::<Result<_, _>>()?,
    };
    let name_of = |t: &toml::Table| t.get("name").or_else(|| t.get("type")).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut from_preset = tables.len();
    for item in own {
        let name = name_of(&item);
        // Only a preset's items are changed by name; two of the file's own must differ.
        match tables[..from_preset.min(tables.len())].iter().position(|t| name_of(t) == name) {
            Some(at) if item.get("remove").and_then(|v| v.as_bool()) == Some(true) => {
                tables.remove(at);
                from_preset -= 1;
            }
            Some(at) => {
                let mut merged = tables[at].clone();
                for (k, v) in item {
                    merged.insert(k, v);
                }
                tables[at] = merged;
            }
            None => tables.push(item),
        }
    }
    let items: Vec<Spec> = tables.iter().enumerate().map(|(i, t)| parse_item(t, i + 1)).collect::<Result<_, _>>()?;
    for (i, a) in items.iter().enumerate() {
        if items[..i].iter().any(|b| b.name == a.name) {
            return Err(format!("two items are named `{}`; give each its own `name`", a.name));
        }
    }
    if items.is_empty() {
        return Err("no items: give `preset` or [[accessory.item]]".into());
    }
    Ok(items)
}

fn expand(spec: &Spec) -> Vec<Item> {
    let sides: Vec<(f32, &str)> = match spec.side.as_str() {
        "both" if spec.kind.name == "cape_clasp" => vec![(0.0, "")],
        "both" => vec![(-1.0, "_left"), (1.0, "_right")],
        "left" => vec![(-1.0, "")],
        "right" => vec![(1.0, "")],
        _ => vec![(0.0, "")],
    };
    sides
        .into_iter()
        .map(|(side, suffix)| Item {
            id: format!("{}{suffix}", spec.name),
            kind: spec.kind.name,
            anchor: spec.anchor,
            side,
            size: spec.size,
            length: spec.length,
            offset: spec.offset,
            color: spec.color,
            accent: spec.accent,
            style: spec.style,
            pouches: spec.pouches,
            allow_cover: spec.allow_cover,
        })
        .collect()
}

pub fn build(spec: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    let hair = number(spec, "hair", 0.0, 60.0, "[accessory]")?.unwrap_or(12.0) / 1000.0;
    let budget = number(spec, "budget", 300.0, 60000.0, "[accessory]")?.unwrap_or(8000.0) as usize;
    let specs = gather(spec)?;
    let body = Body::new(wearer, hair);
    let items: Vec<Item> = specs.iter().flat_map(expand).collect();
    let made: Vec<Made> = items.iter().map(|item| make::make(&body, item)).collect();

    let mut issues: Vec<Issue> = Vec::new();
    let report = check::run(&body, &items, &made, budget, &mut issues);

    let mut pieces = Vec::new();
    let mut owner = Vec::new();
    for (item, m) in items.iter().zip(&made) {
        for p in &m.pieces {
            let mut p = p.clone();
            p.name = format!("{}_{}", item.id, p.name);
            pieces.push(p);
            owner.push(item.id.clone());
        }
    }
    let metrics = json!({ "items": report, "triangles": pieces.iter().map(|p| p.indices.len() / 3).sum::<usize>(), "budget": budget, "hair_mm": hair * 1000.0 });
    let meta = meta(&body, &items, &made, &pieces, &owner);
    Ok(Part { pieces, issues, metrics, meta })
}

fn round(v: Vec3) -> Value {
    json!([(v.x * 1e4).round() / 1e4, (v.y * 1e4).round() / 1e4, (v.z * 1e4).round() / 1e4])
}

fn meta(body: &Body, items: &[Item], made: &[Made], pieces: &[crate::Piece], owner: &[String]) -> Value {
    let mut anchors = serde_json::Map::new();
    for (name, about) in anchor::ANCHORS {
        let sides: &[(f32, &str)] = if PAIRED.contains(&name) { &[(-1.0, "_left"), (1.0, "_right")] } else { &[(0.0, "")] };
        for &(side, suffix) in sides {
            let key = format!("{name}{suffix}");
            if let Some(s) = body.spot(name, side) {
                anchors.insert(key, json!({ "at": round(s.at), "out": round(s.out), "up": round(s.up), "bone": BONES[s.bone].0, "lift_mm": s.lift * 1000.0, "about": about }));
            } else if let Some(r) = body.ring(name, side) {
                anchors.insert(key, json!({ "centre": round(r.centre), "axis": round(r.axis), "bone": BONES[r.bone].0, "ring": true, "about": about }));
            }
        }
    }
    let mut springs = Vec::new();
    for (item, m) in items.iter().zip(made) {
        for c in &m.chains {
            let piece = &m.pieces[c.piece];
            let n = c.joints.len();
            let along: Vec<f32> = piece.positions.iter().map(|p| {
                // Where along the chain the vertex hangs: the nearest rest segment, by length.
                let mut best = (f32::MAX, 0.0);
                for k in 0..n - 1 {
                    let (a, b) = (c.joints[k], c.joints[k + 1]);
                    let t = ((*p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
                    let d = p.distance(a + (b - a) * t);
                    if d < best.0 {
                        best = (d, k as f32 + t);
                    }
                }
                (best.1 * 100.0).round() / 100.0
            }).collect();
            springs.push(json!({
                "item": item.id, "piece": format!("{}_{}", item.id, piece.name), "parent": BONES[c.parent].0,
                "joints": c.joints.iter().map(|j| round(*j)).collect::<Vec<_>>(),
                "radius": c.radius, "stiffness": c.stiffness, "gravity": c.gravity, "drag": c.drag, "along": along,
            }));
        }
    }
    let colliders = check::colliders(body);
    let list: Vec<Value> = items.iter().zip(made).map(|(item, m)| {
        let names: Vec<&str> = pieces.iter().zip(owner).filter(|(_, o)| **o == item.id).map(|(p, _)| p.name.as_str()).collect();
        json!({
            "id": item.id, "type": item.kind, "anchor": item.anchor, "side": item.side, "style": item.style,
            "bone": BONES[m.bone].0, "at": round(m.at), "offset_mm": item.offset, "size": item.size,
            "pieces": names, "spring_chains": m.chains.len(), "rigid": m.chains.is_empty(),
        })
    }).collect();
    let types: serde_json::Map<String, Value> = KINDS.iter().map(|k| (k.name.to_string(), json!(k.about))).collect();
    json!({ "kind": "accessory", "hair_lift_mm": body.hair * 1000.0, "types": types, "anchors": anchors, "items": list, "springs": springs, "colliders": colliders })
}
