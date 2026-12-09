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
    show_frame = false    # also put the point (red), edge (green) and flat (blue) arrows into the
                          # part's model (never a character's); the sheet always draws them
    [weapon.blade]        # length width thickness curve taper profile edges tip tip_length fuller
    [weapon.guard]        # style span thickness            (none disc square cross wing crescent)
    [weapon.grip]         # length radius wrap wraps gap lean  (wrap: bands diamonds none)
    [weapon.pommel]       # style size                      (cap none ball gem ring spike)
    [weapon.haft]         # length butt radius wraps gap lean cap     (spear, scythe, staff, warhammer)
    [weapon.hammer]       # style width face back top_spike fill   (style: block mallet drum; back: beak flat spike)
    [weapon.head]         # style size prongs rings fill    (orb crystal crescent ring)
    [weapon.gun]          # barrel bore body_length body_height body_width grip_height grip_angle
                          # stock foregrip magazine scope gap fill
    [weapon.scabbard]     # show, carry (auto belt cords: a katana edge up through the belt, a
                          # tachi or sword edge down from two cords, nearer vertical)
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

Every part.json has `frame`: unit vectors `point` (grip to tip, what the motion file's `blade`
names), `edge` (the side that strikes: the cutting edge, a hammer's face normal, the knuckle side
of a gun), `flat` (= point x edge), `strike` (the way a blow travels: the edge for cutters and
hammers, the point for thrusts and guns, the spine-to-bevel side of a one-edged blade: a scythe's faces back along the haft), `back` (a hammer's spike or beak), `double_edge`, and
`sockets` named `tip butt guard head muzzle second_grip sheath_mouth mass_centre`, all in the grip
frame with the grip centre as origin.

Issues (errors fail the build):
- `frame_not_unit`, `frame_not_orthogonal`, `frame_left_handed`: the frame is not a unit,
  orthogonal, right-handed set of directions.
- `frame_off_geometry`: the frame disagrees with the shape (edge on the thick side of a blade or
  off a hammer's face, flat not across the thin way, point not butt-to-tip, point off the barrel).
- `socket_off_mesh`: a named socket is not on the weapon (3 mm; 25 mm for the second hand).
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

/// How a scabbard is worn: through the belt, edge up (a katana), or hung from two cords, edge
/// down and nearer vertical (a tachi, a sword).
fn carried_by_cords(spec: &Spec) -> bool {
    match spec.word("scabbard", "carry") {
        "cords" => true,
        "belt" => false,
        _ => !matches!(spec.kind, "katana" | "daggers"),
    }
}

/// A scabbard on the hip, mouth forward, tip down and back. `side` is -1 for the left hip.
/// Returns its solids, its mouth and the far end of its line (where it would swing from and to).
fn worn_scabbard(spec: &Spec, wearer: &Wearer, side: f32, unit: u8) -> (Vec<Solid>, Vec3, Vec3) {
    let mut solids = shapes::scabbard(spec);
    let cords = carried_by_cords(spec);
    let edge_up = !cords;
    let hips = wearer.joint("hips").unwrap_or_default();
    // Through the belt a katana's saya runs down and back at about 45 degrees, its mouth (the
    // tsuba, when sheathed) in front near the navel and the saya passing out past the hip; the
    // longer it is, the steeper. From cords it hangs nearly straight down at the hip's side.
    let long = spec.num("blade", "length");
    let degrees = if spec.kind == "daggers" { 35.0 } else if cords { 58.0 + 8.0 * ((long - 0.6) / 0.8).clamp(0.0, 1.0) } else { 42.0 + 8.0 * ((long - 0.6) / 0.8).clamp(0.0, 1.0) };
    let (sin, cos) = (degrees as f32).to_radians().sin_cos();
    let outward = if cords || spec.kind == "daggers" { 0.1 } else { 0.45 };
    let down = vec3(side * outward * cos, -sin, cos).normalize();
    // The blade's "up" (its spine) faces down for a katana, which is worn edge up.
    let spine = (if edge_up { -Vec3::Y } else { Vec3::Y }).reject_from_normalized(down).normalize();
    let across = down.cross(spine);
    let place = |mouth: Vec3, p: Vec3| mouth + down * -p.z + spine * p.y + across * p.x;
    // The belt mouth sits high at the front of the waist, inside the line of the hanging arm and
    // above the fold a raised thigh closes against the belly (lower, it sank 50 to 70 mm into the
    // thigh in tucked jumps; beside the hip, the arm went through it).
    let belt = !cords && spec.kind != "daggers";
    let mut mouth = if cords || spec.kind == "daggers" { vec3(side * 0.15, hips.y + 0.02, -0.06) } else { vec3(side * 0.12, hips.y + 0.17, -0.12) };
    let hand = wearer.joint(if side < 0.0 { "leftHand" } else { "rightHand" }).unwrap_or_default();
    for _ in 0..30 {
        let (clearance, worst) = solids
            .iter()
            .flat_map(|s| s.points.iter())
            .map(|&p| place(mouth, p))
            .filter(|p| p.distance(hand) > 0.12)
            .map(|p| (wearer.distance(p), p))
            .fold((f32::MAX, Vec3::ZERO), |a, b| if b.0 < a.0 { b } else { a });
        if clearance >= 0.012 {
            break;
        }
        // Out of the skin where it is nearest: off the belly forward, off the hip sideways. A
        // belt saya only ever moves forward: pushed out sideways its mouth ends beside the hip,
        // where the hanging arm passes through it.
        let away = wearer.normal(worst);
        let away = if belt { vec3(0.0, 0.0, -1.0) } else if away.x * side < 0.0 { vec3(0.0, 0.0, away.z.min(0.0)).normalize_or(vec3(side, 0.0, 0.0)) } else { away.with_y(0.0).normalize_or(vec3(side, 0.0, 0.0)) };
        mouth += away * (0.012 - clearance).max(0.002);
    }
    for s in &mut solids {
        s.unit = unit;
        s.map(|p| place(mouth, p));
    }
    let reach = solids.iter().flat_map(|s| s.points.iter()).map(|p| (*p - mouth).dot(down)).fold(0.0f32, f32::max);
    (solids, mouth, mouth + down * reach)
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
            None => out.push(Piece { name, color, positions: points.iter().map(|q| *q + shift).collect(), normals, indices, weights: Vec::new(), bone: at, shade: None }),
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
fn motion_block(spec: &Spec, length: f32, handle: f32, mass: f32, head: f32, second: Option<f32>, edge: Vec3) -> (String, String, String) {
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
    // What the motion tool reads today, and then the same with the edge, as [right, up, forward].
    let current = full.clone();
    full += &format!("edge = [{:.3}, {:.3}, {:.3}]\n", edge.x, edge.y, -edge.z);
    (full, current, basic)
}

/// A weapon built and measured, before it is judged.
pub struct Assembly {
    spec: Spec,
    solids: Vec<Solid>,
    /// Each worn scabbard's mouth and far end, in the wearer's space.
    hung: Vec<(Vec3, Vec3)>,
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
    frame: check::Frame,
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
    let reach_points: Vec<Vec3> = made.solids.iter().filter(|s| !s.soft).flat_map(|s| s.points.iter().copied()).collect();
    let tip = reach_points.iter().copied().min_by(|a, b| a.z.total_cmp(&b.z)).unwrap_or(Vec3::NEG_Z);
    let butt = reach_points.iter().copied().max_by(|a, b| a.z.total_cmp(&b.z)).unwrap_or(Vec3::Z);
    if spec.kind == "daggers" {
        solids.extend(mirrored(&made.solids, Group::Off, 0));
    }
    let mut mouth_in_grip = None;
    let mut hung = Vec::new();
    if spec.has("scabbard") && spec.flag("scabbard", "show") {
        let sides: &[f32] = if spec.kind == "daggers" { &[-1.0, 1.0] } else { &[-1.0] };
        for (unit, &side) in sides.iter().enumerate() {
            let (worn, mouth, end) = worn_scabbard(&spec, wearer, side, unit as u8);
            solids.extend(worn);
            if unit == 0 {
                mouth_in_grip = Some(mouth - palm(wearer, "right"));
            }
            hung.push((mouth, end));
        }
    }
    let scabbard_kg: f32 = solids.iter().filter(|s| s.group == Group::Worn && s.unit == 0).map(|s| s.volume().0.max(0.0) * s.density).sum();

    // The fat end, for the motion tool's body and floor checks.
    let near_end = |s: &&Solid| s.points.iter().any(|p| -p.z > length * 0.7);
    let head = made.solids.iter().filter(|s| !s.soft && s.group == Group::Main).filter(near_end).flat_map(|s| s.points.iter()).map(|p| p.x.abs().max(p.y.abs())).fold(0.0f32, f32::max).clamp(0.02, 0.25);
    let two_handed = spec.flag("", "two_handed");
    let second = made.second.filter(|_| two_handed);
    let point = Vec3::NEG_Z;
    let edge = Vec3::NEG_Y;
    let thrust = matches!(spec.kind, "spear" | "staff" | "pistol" | "rifle");
    let blade_type = spec.has("blade");
    let mut sockets: std::collections::BTreeMap<String, Vec3> = made.sockets.iter().map(|(k, v)| (k.to_string(), *v)).collect();
    sockets.insert("tip".into(), tip);
    sockets.insert("butt".into(), butt);
    sockets.insert("mass_centre".into(), centre);
    if let Some(m) = made.muzzle {
        sockets.insert("muzzle".into(), m);
    }
    if let Some(p) = second {
        sockets.insert("second_grip".into(), p);
    }
    if let Some(m) = mouth_in_grip {
        sockets.insert("sheath_mouth".into(), m);
    }
    let frame = check::Frame {
        point,
        edge,
        flat: point.cross(edge),
        strike: if thrust { point } else if spec.kind == "scythe" { -point } else { edge },
        back: (spec.kind == "warhammer").then_some(Vec3::Y),
        double_edge: blade_type.then(|| spec.int("blade", "edges") == 2),
        sockets,
    };
    Ok(Assembly { frame, spec, solids, hung, hold: made.hold, behind: made.behind, second, second_span: made.second_span, muzzle: made.muzzle, kg, centre, drawn_kg, scabbard_kg, length, handle, head, shares })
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
            frame: &self.frame,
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
        let (weapon_toml, weapon_toml_current, weapon_toml_basic) = motion_block(spec, self.length, self.handle, self.kg, self.head, second.map(|p| p.z), self.frame.edge);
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
            "frame_space": "grip frame: origin at the right palm, blade or barrel along -Z, edge toward -Y, flats toward +-X, metres",
            "frame": {
                "space": "grip frame, metres, grip centre at the origin",
                "point": self.frame.point.to_array(),
                "edge": self.frame.edge.to_array(),
                "flat": self.frame.flat.to_array(),
                "strike": self.frame.strike.to_array(),
                "back": self.frame.back.map(|b| b.to_array()),
                "double_edge": self.frame.double_edge,
                "handedness": "right: point x edge = flat",
                "sockets": self.frame.sockets.iter().map(|(k, v)| (k.clone(), json!(v.to_array()))).collect::<serde_json::Map<_, _>>(),
            },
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
            // Each scabbard rides the hips from its mouth (where the belt or cords hold it) to its
            // far end; an assembler gives it a bone there so it can swing.
            "scabbards": self.hung.iter().enumerate().map(|(unit, (mouth, end))| json!({
                "unit": unit, "mouth": mouth.to_array(), "end": end.to_array(),
                "carry": if carried_by_cords(spec) { "cords" } else { "belt" },
            })).collect::<Vec<_>>(),
            "off_hand": (spec.kind == "daggers").then(|| json!({ "bone": "leftHand", "mirrored": true, "frame": "the same axes, about the left palm" })),
            "frame_arrows": if spec.flag("", "show_frame") { json!(["frame_point", "frame_edge", "frame_flat"]) } else { json!([]) },
            "motion": {
                "kind": kind_of(spec.kind),
                "length": self.length, "handle": self.handle,
                "gap": second.map(|p| p.z),
                "lean": lean,
                "mass": self.kg,
                "head": self.head,
                "weapon_toml": weapon_toml,
                "weapon_toml_current": weapon_toml_current,
                "weapon_toml_basic": weapon_toml_basic,
            },
            "colors": colors,
        });
        let mut pieces = pieces(&self.solids, wearer, spec);
        if spec.flag("", "show_frame") {
            pieces.extend(frame_arrows([self.frame.point, self.frame.edge, self.frame.flat], right, wearer));
        }
        Part { pieces, issues, metrics, meta }
    }
}

/// The arrows a check sheet draws for a built weapon part: from its `frame`, at its grip. None
/// for another kind of part, or one that already carries them (`show_frame`).
pub fn sheet_marks(part: &Part, wearer: &Wearer) -> Vec<Piece> {
    let frame = &part.meta["frame"];
    let vector = |v: &Value| -> Option<Vec3> { Some(vec3(v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32)) };
    if part.meta["part"] != "weapon" || part.pieces.iter().any(|p| p.name.starts_with("frame_")) {
        return Vec::new();
    }
    match (vector(&frame["point"]), vector(&frame["edge"]), vector(&frame["flat"]), vector(&part.meta["grip_in_world"])) {
        (Some(point), Some(edge), Some(flat), Some(at)) => frame_arrows([point, edge, flat], at, wearer),
        _ => Vec::new(),
    }
}

/// Red, green and blue arrows at the grip for the point, the edge and the flat.
fn frame_arrows([point, edge, flat]: [Vec3; 3], at: Vec3, wearer: &Wearer) -> Vec<Piece> {
    let bone = BONES.iter().position(|b| b.0 == "rightHand").unwrap_or(0);
    let scale = wearer.height() / 1.62;
    let r = 0.0035 * scale;
    [("frame_point", point, [225, 55, 55]), ("frame_edge", edge, [50, 190, 90]), ("frame_flat", flat, [60, 110, 235])]
        .into_iter()
        .map(|(name, dir, color)| {
            let long = 0.14 * scale;
            let mut solid = solid::turned(&[(0.0, r, r), (long * 0.72, r, r), (long * 0.72, r * 2.6, r * 2.6), (long, 0.0004, 0.0004)], 2.0, 10);
            let turn = glam::Quat::from_rotation_arc(Vec3::Z, dir);
            solid.map(|p| turn * p);
            let (positions, normals, indices) = solid.shaded();
            Piece { name: name.into(), color, positions: positions.iter().map(|p| *p + at).collect(), normals, indices, weights: Vec::new(), bone, shade: None }
        })
        .collect()
}

pub fn build(table: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    Ok(assemble(table, wearer)?.part(wearer))
}

#[cfg(test)]
mod tests;
