//! The `weapon` harness: swords, polearms, hammers, staves and guns from a small data file,
//! built in the grip's frame at the right hand, judged, and described for the motion tool.
//!
//! Frame: the grip is the origin, the blade or barrel runs along -Z, the edge faces -Y and the
//! flats face ±X. The weapon is moved to the wearer's right palm; a second dagger to the left.

mod check;
mod shapes;
mod solid;
mod spec;

use crate::{BONES, Part, Piece, Wearer};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use solid::{Group, Solid};
use spec::Spec;

pub const GUIDE: &str = "\
`weapon`: a sword, spear, hammer, staff or gun built in the grip's frame (the right palm is the
origin, the blade or barrel runs along -Z, the edge faces down) and described for the motion tool.

    [weapon]
    type = \"katana\"      # katana greatsword sword daggers spear scythe warhammer staff pistol rifle
    anime = 1.0           # 0 real proportions .. 2: widens and thickens for the eye (mass ignores it)
    game_height = 150     # pixels the character is tall in the game, for `thin_part`
    two_handed = true     # a second hand on the grip at `gap`; not for daggers
    [weapon.blade]        # length width thickness curve taper profile edges tip tip_length fuller
    [weapon.guard]        # style span thickness            (none disc square cross wing crescent)
    [weapon.grip]         # length radius wrap wraps gap lean  (wrap: bands diamonds none)
    [weapon.pommel]       # style size                      (cap none ball gem ring spike)
    [weapon.haft]         # length butt radius wraps gap lean cap     (spear, scythe, staff, warhammer)
    [weapon.hammer]       # style width face back top_spike fill   (style: block mallet drum; back: beak flat spike)
    [weapon.head]         # style size prongs rings fill    (orb crystal crescent ring)
    [weapon.gun]          # barrel bore body_length body_height body_width grip_height grip_angle
                          # stock foregrip magazine scope gap fill
    [weapon.scabbard]     # show
    [weapon.ornament]     # tassel cord gems
    [weapon.colors]       # blade edge metal grip wrap haft head accent gem scabbard, as \"#rrggbb\"

Only the tables a type has can be set; a key out of range or a table the type lacks is an error
that says what is allowed. Lengths are metres. `gap` is how far below the first hand the second
holds (negative: ahead of it, as on a spear or a long gun).

The report's metrics give `mass_kg` (computed from volume and material density at real
proportions), `balance_m` (grip to centre of mass toward the tip) and the sizes. `<name>.part.json`
holds `motion.weapon_toml`, a ready `[weapon]` block for the motion tool, `motion.weapon_toml_basic`
for a motion tool that predates `mass` and `head`, the second hand, the muzzle and the colours
with their shade tones.

Issues (errors fail the build):
- `open_mesh`: a part is not a closed solid. A bug in the harness, not in the file.
- `floating`: a part is more than 1.5 mm from the rest. Move it onto the grip.
- `handle_short`: the grip is shorter than one hand, or two when `two_handed`, or the hand
  has no haft behind it. Lengthen `grip.length`, `haft.butt` or `gun.grip_height`.
- `second_hand_off`: the second hand's place (`gap`) is off the handle or on the first hand.
- `implausible_mass`: lighter or heavier than a real one of its type. Thin it, shorten it or lower `fill`.
- `face_off_swing`: a warhammer's striking face (the axis of its head) is more than 30 degrees
  from the swing, which is across the haft along the edge (-Y). Turn the head across the haft.
- `floor_contact`: too long to carry at the side (point 30 degrees down), or a pole too long to
  carry upright at the chest, or a scabbard that drags.
- `thin_part` (warning): a visible part under one pixel wide or a third of a pixel thick at
  `game_height`. Thicken it or raise `anime`. Inlays and wraps on a bigger surface are exempt.
";

/// Hand width, from the wearer's height.
fn hand_width(wearer: &Wearer) -> f32 {
    0.047 * wearer.height()
}

/// Where the right palm is.
fn palm(wearer: &Wearer, side: &str) -> Vec3 {
    let wrist = wearer.joint(&format!("{side}Hand")).unwrap_or_default();
    let knuckle = wearer.joint(&format!("{side}MiddleProximal")).unwrap_or(wrist - Vec3::Y * 0.09);
    wrist.lerp(knuckle, 0.8)
}

fn mirrored(solids: &[Solid], group: Group, unit: u8) -> Vec<Solid> {
    solids
        .iter()
        .filter(|s| s.group == Group::Main)
        .map(|s| {
            let mut copy = s.clone();
            copy.group = group;
            copy.unit = unit;
            copy.map(|p| vec3(-p.x, p.y, p.z));
            copy
        })
        .collect()
}

/// A scabbard on the hip, mouth forward, tip down and back. `side` is -1 for the left hip.
fn worn_scabbard(spec: &Spec, wearer: &Wearer, side: f32, unit: u8) -> Vec<Solid> {
    let mut solids = shapes::scabbard(spec);
    let edge_up = spec.kind == "katana";
    let hips = wearer.joint("hips").unwrap_or_default();
    // The longer the scabbard, the steeper it hangs.
    let long = spec.num("blade", "length");
    let drop = if spec.kind == "daggers" { 0.7 } else { 0.45 + 0.35 * ((long - 0.6) / 0.8).clamp(0.0, 1.0) };
    let down = vec3(side * 0.1, -drop, 0.86).normalize();
    // The blade's "up" (its spine) faces down for a katana, which is worn edge up.
    let spine = (if edge_up { -Vec3::Y } else { Vec3::Y }).reject_from_normalized(down).normalize();
    let across = down.cross(spine);
    let place = |mouth: Vec3, p: Vec3| mouth + down * -p.z + spine * p.y + across * p.x;
    let mut mouth = vec3(side * 0.16, hips.y + 0.04, -0.1);
    let hand = wearer.joint(if side < 0.0 { "leftHand" } else { "rightHand" }).unwrap_or_default();
    for _ in 0..30 {
        let clearance = solids
            .iter()
            .flat_map(|s| s.points.iter())
            .map(|&p| place(mouth, p))
            .filter(|p| p.distance(hand) > 0.12)
            .map(|p| wearer.distance(p))
            .fold(f32::MAX, f32::min);
        if clearance >= 0.004 {
            break;
        }
        mouth.x += side * (0.004 - clearance).max(0.002);
    }
    for s in &mut solids {
        s.unit = unit;
        s.map(|p| place(mouth, p));
    }
    solids
}

fn kind_of(kind: &str) -> &'static str {
    match kind {
        "katana" | "greatsword" | "sword" => "sword",
        "daggers" => "dual",
        "spear" | "staff" => "staff",
        "scythe" | "warhammer" => "hammer",
        _ => "pistol",
    }
}

fn pieces(solids: &[Solid], wearer: &Wearer, spec: &Spec) -> Vec<Piece> {
    let right = palm(wearer, "right");
    let left = palm(wearer, "left");
    let bone = |name: &str| BONES.iter().position(|b| b.0 == name).unwrap_or(0);
    let mut out: Vec<Piece> = Vec::new();
    for s in solids {
        let (shift, at) = match s.group {
            Group::Main => (right, bone("rightHand")),
            Group::Off => (left, bone("leftHand")),
            Group::Worn => (Vec3::ZERO, bone("hips")),
        };
        let (points, normals, indices) = s.shaded();
        let name = format!("{}_{}{}", s.label, s.color, if s.group == Group::Main { "" } else if s.group == Group::Off { "_left" } else if s.unit == 0 { "_worn" } else { "_worn2" });
        let color = spec.color(s.color);
        match out.iter_mut().find(|p| p.name == name) {
            Some(p) => {
                let first = p.positions.len() as u32;
                p.positions.extend(points.iter().map(|q| *q + shift));
                p.normals.extend(normals);
                p.indices.extend(indices.iter().map(|i| i + first));
            }
            None => out.push(Piece { name, color, positions: points.iter().map(|q| *q + shift).collect(), normals, indices, weights: Vec::new(), bone: at }),
        }
    }
    out
}

/// The anime shade of a colour: darker, cooler, a little more saturated.
fn shade(c: [u8; 3]) -> [u8; 3] {
    let f = |v: u8, cool: f32| ((v as f32 * 0.62) * (1.0 - cool) + 38.0 * cool).clamp(0.0, 255.0) as u8;
    [f(c[0], 0.12), f(c[1], 0.08), (((c[2] as f32 * 0.7) + 24.0).min(255.0)) as u8]
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The motion tool's `[weapon]` block, and the same for one that predates `mass` and `head`.
fn motion_block(spec: &Spec, length: f32, handle: f32, mass: f32, head: f32, second: Option<f32>) -> (String, String) {
    let kind = kind_of(spec.kind);
    let lean = if spec.has("grip") { spec.num("grip", "lean") } else if spec.has("haft") { spec.num("haft", "lean") } else { 0.0 };
    let mut basic = format!("[weapon]\nkind = \"{kind}\"\nlength = {length:.3}\nhandle = {handle:.3}\n");
    if let Some(gap) = second {
        basic += &format!("gap = {gap:.3}\n");
    }
    if lean.abs() > 0.01 && kind != "pistol" {
        basic += &format!("lean = {lean:.0}\n");
    }
    let mut full = basic.clone();
    if kind == "hammer" {
        full += &format!("head = {head:.3}\n");
    }
    full += &format!("mass = {mass:.2}\n");
    (full, basic)
}

/// A weapon built and measured, before it is judged.
pub struct Assembly {
    spec: Spec,
    solids: Vec<Solid>,
    hold: f32,
    behind: f32,
    second: Option<Vec3>,
    second_span: Option<(f32, f32)>,
    muzzle: Option<Vec3>,
    kg: f32,
    centre: Vec3,
    drawn_kg: f32,
    scabbard_kg: f32,
    length: f32,
    handle: f32,
    head: f32,
    /// Mass of each label, at real proportions.
    shares: Vec<(&'static str, f32)>,
}

pub fn assemble(table: &toml::Table, wearer: &Wearer) -> Result<Assembly, String> {
    let spec = spec::resolve(table)?;
    if spec.kind == "daggers" && spec.flag("", "two_handed") {
        return Err("daggers are one in each hand: `two_handed` must be false".into());
    }
    if spec.has("haft") && spec.num("haft", "length") - spec.num("haft", "butt") < 0.1 {
        return Err(format!(
            "`haft.length` ({}) needs to be at least 0.1 more than `haft.butt` ({}): the haft must reach ahead of the hand",
            spec.num("haft", "length"), spec.num("haft", "butt")));
    }
    let hand = hand_width(wearer);
    let made = shapes::make(&spec, hand);
    let real = shapes::make(&spec.real(), hand);

    // Mass and balance from the real-proportion weapon.
    let (mut kg, mut moment) = (0.0f32, Vec3::ZERO);
    let mut shares: Vec<(&'static str, f32)> = Vec::new();
    let mut share = |label: &'static str, mass: f32| match shares.iter_mut().find(|s| s.0 == label) {
        Some(s) => s.1 += mass,
        None => shares.push((label, mass)),
    };
    for s in real.solids.iter().filter(|s| s.density > 0.0) {
        let (volume, centre) = s.volume();
        let mass = volume.max(0.0) * s.density;
        kg += mass;
        moment += centre * mass;
        share(s.label, mass);
    }
    for (mass, centre) in &real.hidden_mass {
        kg += mass;
        moment += *centre * *mass;
        share("tang", *mass);
    }
    let centre = moment / kg.max(1e-6);
    let drawn_kg: f32 = made.solids.iter().map(|s| s.volume().0.max(0.0) * s.density).sum::<f32>() + made.hidden_mass.iter().map(|m| m.0).sum::<f32>();

    let reach = |solids: &[Solid]| {
        let z = solids.iter().filter(|s| !s.soft).flat_map(|s| s.points.iter()).map(|p| p.z);
        let (low, high) = z.fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        (-low, high)
    };
    let (length, handle) = reach(&made.solids);

    let mut solids = made.solids.clone();
    if spec.kind == "daggers" {
        solids.extend(mirrored(&made.solids, Group::Off, 0));
    }
    if spec.has("scabbard") && spec.flag("scabbard", "show") {
        let sides: &[f32] = if spec.kind == "daggers" { &[-1.0, 1.0] } else { &[-1.0] };
        for (unit, &side) in sides.iter().enumerate() {
            solids.extend(worn_scabbard(&spec, wearer, side, unit as u8));
        }
    }
    let scabbard_kg: f32 = solids.iter().filter(|s| s.group == Group::Worn && s.unit == 0).map(|s| s.volume().0.max(0.0) * s.density).sum();

    // The fat end, for the motion tool's body and floor checks.
    let near_end = |s: &&Solid| s.points.iter().any(|p| -p.z > length * 0.7);
    let head = made.solids.iter().filter(|s| !s.soft && s.group == Group::Main).filter(near_end).flat_map(|s| s.points.iter()).map(|p| p.x.abs().max(p.y.abs())).fold(0.0f32, f32::max).clamp(0.02, 0.25);
    let two_handed = spec.flag("", "two_handed");
    let second = made.second.filter(|_| two_handed);
    Ok(Assembly { spec, solids, hold: made.hold, behind: made.behind, second, second_span: made.second_span, muzzle: made.muzzle, kg, centre, drawn_kg, scabbard_kg, length, handle, head, shares })
}

impl Assembly {
    pub fn issues(&self, wearer: &Wearer) -> (Vec<crate::Issue>, Value) {
        let spec = &self.spec;
        let gun_pistol = spec.kind == "pistol" || (spec.kind == "rifle" && spec.num("gun", "foregrip") <= 0.0);
        let subject = check::Subject {
            kind: spec.kind,
            solids: &self.solids,
            hand: hand_width(wearer),
            height: wearer.height(),
            palm: palm(wearer, "right"),
            chest_y: wearer.joint("chest").map_or(1.1, |c| c.y),
            two_handed: spec.flag("", "two_handed"),
            gun: spec.has("gun"),
            game_height: spec.num("", "game_height"),
            hold: self.hold,
            second: self.second.map(|p| p.z),
            second_span: self.second_span,
            second_apart: !gun_pistol,
            mass: self.kg,
            behind: self.behind,
            pole: spec.has("haft") && spec.kind != "warhammer",
        };
        let (issues, mut metrics) = check::judge(&subject);
        metrics["length_m"] = json!(self.length);
        metrics["handle_m"] = json!(self.handle);
        metrics["balance_m"] = json!(-self.centre.z);
        metrics["mass_as_drawn_kg"] = json!(self.drawn_kg);
        metrics["scabbard_kg"] = json!(self.scabbard_kg);
        metrics["type"] = json!(spec.kind);
        metrics["mass_by_part_kg"] = json!(self.shares.iter().map(|s| (s.0.to_string(), json!((s.1 * 1000.0).round() / 1000.0))).collect::<serde_json::Map<_, _>>());
        (issues, metrics)
    }

    pub fn part(self, wearer: &Wearer) -> Part {
        let (issues, metrics) = self.issues(wearer);
        let spec = &self.spec;
        let right = palm(wearer, "right");
        let second = self.second;
        let (weapon_toml, weapon_toml_basic) = motion_block(spec, self.length, self.handle, self.kg, self.head, second.map(|p| p.z));
        let colors: serde_json::Map<String, Value> = spec::KEYS
            .iter()
            .filter(|k| k.0 == "colors")
            .map(|k| {
                let c = spec.color(k.1);
                (k.1.to_string(), json!({ "lit": hex(c), "shade": hex(shade(c)) }))
            })
            .collect();
        let world = |p: Vec3| (p + right).to_array();
        let lean = if spec.has("grip") { spec.num("grip", "lean") } else if spec.has("haft") { spec.num("haft", "lean") } else { 0.0 };
        let meta = json!({
            "part": "weapon",
            "type": spec.kind,
            "frame": "grip frame: origin at the right palm, blade or barrel along -Z, edge toward -Y, flats toward +-X, metres",
            "grip_in_world": right.to_array(),
            "bone": "rightHand",
            "length": self.length,
            "handle": self.handle,
            "total_length": self.length + self.handle,
            "mass_kg": self.kg,
            "mass_as_drawn_kg": self.drawn_kg,
            "balance_m": -self.centre.z,
            "centre_of_mass": self.centre.to_array(),
            "two_handed": spec.flag("", "two_handed"),
            "second_hand": second.map(|p| p.to_array()),
            "second_hand_gap": second.map(|p| p.z),
            "muzzle": self.muzzle.map(|p| p.to_array()),
            "muzzle_in_world": self.muzzle.map(world),
            "head_radius": self.head,
            "scabbard_kg": self.scabbard_kg,
            "off_hand": (spec.kind == "daggers").then(|| json!({ "bone": "leftHand", "mirrored": true })),
            "motion": {
                "kind": kind_of(spec.kind),
                "length": self.length, "handle": self.handle,
                "gap": second.map(|p| p.z),
                "lean": lean,
                "mass": self.kg,
                "head": self.head,
                "weapon_toml": weapon_toml,
                "weapon_toml_basic": weapon_toml_basic,
            },
            "colors": colors,
        });
        Part { pieces: pieces(&self.solids, wearer, spec), issues, metrics, meta }
    }
}

pub fn build(table: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    Ok(assemble(table, wearer)?.part(wearer))
}

#[cfg(test)]
mod tests;
