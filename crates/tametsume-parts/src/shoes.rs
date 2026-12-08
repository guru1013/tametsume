//! The `shoes` harness: footwear from a small data file, fitted to the wearer's feet.
//!
//! The shoes are made in the bind pose of the skeleton, flat footed. A heel or a sole puts
//! the sole under the floor there; `meta.pose` says how to pitch the foot and lift the figure
//! so that it stands on the floor. See `GUIDE`.

mod check;
mod design;
mod last;
mod make;
mod mesh;
mod rig;

use crate::{BONES, Part, Piece, Wearer};
use glam::{Vec3, vec3};
use rig::{Pose, Rig};
use serde_json::{Value, json};

pub use check::CODES;

pub const GUIDE: &str = "`shoes`: footwear fitted to the wearer's feet, from numbers.\n\
\n\
```\n\
kind = \"shoes\"\n\
name = \"my_boots\"\n\
wearer = \"standard\"        # any body preset\n\
\n\
[shoes]\n\
preset = \"knee_boot\"       # sneaker loafer knee_boot armoured_boot heels sandals geta tabi\n\
heel = 50                   # then any value below replaces the preset's\n\
color = \"#3a2c33\"\n\
```\n\
\n\
Lengths are millimetres on a 1.6 m figure and grow with the wearer.\n\
\n\
Last: `upper` closed|sandal|geta|tabi. `toe_round` 0 (pointed) to 1 (round). `toe_room` 3..70\n\
(beyond the toes). `width` 1..30 (room beside the foot). `toe_depth` 2..30 (room over the toes).\n\
Sole: `sole` 3..90 (thickness under the ball, platform included). `heel` 3..130 (thickness under\n\
the heel; at most 85 over `sole`). `heel_shape` wedge|block|stiletto. `welt` 0..15 (sole beyond\n\
the upper). Opening of a low shoe: `collar` 55..110 (height at the back), `throat` 35..125 (how\n\
far forward the opening reaches). Shaft: `shaft` 0 or 0.15..0.95 (of the way from ankle to\n\
knee), `shaft_ease` 3..45, `flare` 0..40, `cuff` 0..70. Details: `laces` 0..8 (crossings),\n\
`straps` 0..4, `ankle_strap`, `buckles`, `toe_cap`, `heel_cap`, `plates` (armour). Colours\n\
`color`, `sole_color` and `accent`, as \"#rrggbb\".\n\
\n\
The bind pose is the skeleton's: a flat foot, so the sole of a shoe lies below the foot and a\n\
heel hangs behind it. To stand, the foot must be turned and the figure raised as `meta.pose`\n\
says: rotate `leftFoot` and `rightFoot` about +X by `foot_rotate_x_deg` (negative is toes\n\
down), `leftToes` and `rightToes` by `toes_rotate_x_deg` so the toes lie flat again, and move\n\
the hips up by `hips_up_m`. Every check of the sole is made in that stance. A geta is rigid:\n\
it does not bend at the ball. Shade tones of each colour are in `meta.materials`; the glTF\n\
carries only the colour.\n\
\n\
Pieces are named `left_*` and `right_*`; the right is the left mirrored, bones swapped.\n\
\n\
Issues: `foot_through` (the shoe lies inside the skin, or the skin cuts through it in the\n\
bind pose), `ankle_cut` (the skin cuts through the shaft or upper when the ankle bends 19\n\
degrees up or 31 down, each skinned by its own weights), `toes_cut` (the same at the ball),\n\
`sole_floor` (in the stance the sole sinks, floats, is not flat across the ball, or the heel\n\
does not stand), `not_mirrored`, `too_small` (cannot hold the foot), `too_large` (clown\n\
sized: over 1.34 times the foot's length, 1.5 its width, or standing off the skin 75 mm),\n\
`unreadable` (at game size almost nothing of the shoes differs from skin: colour or size),\n\
`steep_foot` (warning: pitched over 30 degrees), `toe_split` (a tabi's gap between the big\n\
toe and the rest is under 6 mm deep seen from above: it is drawn, not cut), `heel_post` (a\n\
heel post whose back face is not in line with the counter, or that leans forward over 8 mm),\n\
`heel_hollow` (seen from the side the back of the ankle must curve in over a rounded heel,\n\
not drop in a corner) and `flat_instep` (the instep at mid-foot is a quarter to a third of\n\
the foot's length high and its top line domes, not a flat ramp).\n\
\n\
What the checks cannot see: whether it reads well, hidden faces inside the shoe, and any\n\
wearer but the mannequin presets.\n";

fn shade_tone(c: [u8; 3]) -> [u8; 3] {
    [(c[0] as f32 * 0.6) as u8, (c[1] as f32 * 0.62) as u8, (c[2] as f32 * 0.72 + 10.0).min(255.0) as u8]
}

pub fn build(spec: &toml::Table, wearer: &Wearer) -> Result<Part, String> {
    build_with(spec, wearer, make::Notch::Open, 0)
}

/// `notch` picks the tabi's toe: the tests use the other shapes to see that they are caught.
fn build_with(spec: &toml::Table, wearer: &Wearer, notch: make::Notch, flat: u8) -> Result<Part, String> {
    let mut d = design::Design::new(spec)?;
    d.flat_profile = flat;
    let shoe = make::make_with(wearer, &d, notch);
    let rig = shoe.last.rig;
    let mut pieces: Vec<Piece> = Vec::new();
    for item in &shoe.items {
        let m = &item.mesh;
        let weights: Vec<[(u8, f32); 4]> = match &item.skin {
            make::Skin::Flex => m.positions.iter().map(|&p| rig.shoe(p)).collect(),
            make::Skin::Given(w) => w.clone(),
        };
        for right in [false, true] {
            let flip = |v: Vec3| if right { vec3(-v.x, v.y, v.z) } else { v };
            pieces.push(Piece {
                name: format!("{}_{}", if right { "right" } else { "left" }, item.name),
                color: item.color,
                positions: m.positions.iter().map(|&v| flip(v)).collect(),
                normals: m.normals.iter().map(|&v| flip(v)).collect(),
                indices: if right { m.indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect() } else { m.indices.clone() },
                weights: weights.iter().map(|w| w.map(|(b, x)| (if right && x > 0.0 { b + 4 } else { b }, x))).collect(),
                bone: if right { rig::FOOT as usize + 4 } else { rig::FOOT as usize },
                shade: None,
            });
        }
    }
    let top = pieces.iter().flat_map(|p| p.positions.iter().map(|v| v.y)).fold(0.0f32, f32::max);
    let skin = check::Skin::new(wearer, &rig, top);
    let split = (d.upper == design::Upper::Tabi).then(|| shoe.last.tabi_split());
    let found = check::judge(&pieces, wearer, shoe.pose, &skin, split);
    let mut materials = Vec::new();
    for p in &pieces {
        materials.push(json!({ "piece": p.name, "lit": hex(p.color), "shade": hex(shade_tone(p.color)) }));
    }
    let pose = shoe.pose;
    let k = rig.scale;
    let meta = json!({
        "kind": "shoes",
        "bones": { "left": ["leftLowerLeg", "leftFoot", "leftToes"], "right": ["rightLowerLeg", "rightFoot", "rightToes"] },
        "pose": {
            "foot_rotate_x_deg": r3(pose.foot.to_degrees()),
            "toes_rotate_x_deg": r3(pose.toes.to_degrees()),
            "hips_up_m": r3(pose.rise),
            "about": "Rotate each foot bone about its own joint around +X (the character's right) by foot_rotate_x_deg, each toes bone by toes_rotate_x_deg about its joint (the foot's rotation first), and raise the whole figure by hips_up_m. The soles then lie flat on the floor.",
        },
        "sole_forefoot_m": r3(d.sole * k / 1000.0),
        "sole_heel_m": r3(d.heel * k / 1000.0),
        "rigid_sole": d.upper == design::Upper::Geta,
        "materials": materials,
        "toe_split": split.map(|(x, half, back)| json!({ "x": r3(x), "half_width_m": r3(half), "back_z": r3(back) })),
        "units": "metres, bind pose of the skeleton",
    });
    let mut part = Part { pieces, issues: found.issues, metrics: found.metrics, meta };
    part.metrics["upper"] = json!(format!("{:?}", d.upper).to_lowercase());
    part.metrics["heel_m"] = json!(r3(d.heel * k / 1000.0));
    Ok(part)
}

fn r3(v: f32) -> f64 {
    (v as f64 * 10000.0).round() / 10000.0
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// The stance a part's `meta` asks for.
fn pose_of(meta: &Value) -> Pose {
    let number = |key: &str| meta["pose"][key].as_f64().unwrap_or(0.0) as f32;
    Pose { foot: number("foot_rotate_x_deg").to_radians(), toes: number("toes_rotate_x_deg").to_radians(), rise: number("hips_up_m") }
}

/// Judge pieces again, as the tests do after breaking them.
#[cfg(test)]
fn rejudge(pieces: &[Piece], meta: &Value, wearer: &Wearer) -> Vec<crate::Issue> {
    let rig = Rig::new(wearer);
    let top = pieces.iter().flat_map(|p| p.positions.iter().map(|v| v.y)).fold(0.0f32, f32::max);
    let split = meta["toe_split"]["x"].as_f64().map(|x| (x as f32, meta["toe_split"]["half_width_m"].as_f64().unwrap() as f32, meta["toe_split"]["back_z"].as_f64().unwrap() as f32));
    check::judge(pieces, wearer, pose_of(meta), &check::Skin::new(wearer, &rig, top), split).issues
}

/// A picture of the pair standing in its stance on a posed mannequin: front, three quarters,
/// side and back, then the same at the size of the game. For looking at heels and soles,
/// which the shared sheet shows in the flat-footed bind pose.
pub fn worn_sheet(part: &Part, wearer: &Wearer) -> Result<tametsume_character::mesh::Image, String> {
    worn_sheet_with(part, wearer, false)
}

/// The same, and with `reference` only the side and three-quarter close-ups, with the limits
/// the profile checks hold the shoe to drawn in: the leg's Achilles line (green) and the
/// most the back may stand off it (red), and at half the foot's length the instep height of a
/// bare adult foot (green tick) and the least a shoe is asked to have (red tick).
pub fn worn_sheet_with(part: &Part, wearer: &Wearer, reference: bool) -> Result<tametsume_character::mesh::Image, String> {
    use tametsume_character::mesh::{Image, Material, Mesh, Model, Part as Kind, Primitive};
    use tametsume_character::render::{Renderer, View};
    let rig = Rig::new(wearer);
    let pose = pose_of(&part.meta);
    let top = part.pieces.iter().flat_map(|p| p.positions.iter().map(|v| v.y)).fold(0.0f32, f32::max);
    let skin = check::Skin::new(wearer, &rig, top + 0.05);
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 };
    let mut add = |color: [u8; 3], positions: Vec<Vec3>, normals: Vec<Vec3>, indices: Vec<u32>, outline: f32| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, shade_tone(color))));
        model.materials.push(Material { name: "w", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: outline, double_sided: true, outline_mask: None, surface: Default::default() });
        let mut mesh = Mesh::default();
        for (p, n) in positions.iter().zip(&normals) {
            let v = mesh.push(turn(*p), glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(*n);
        }
        mesh.indices = indices;
        model.primitives.push(Primitive { part: Kind::Outfit, group: "w", mesh, material: model.materials.len() - 1 });
    };
    for right in [false, true] {
        let f = if right { -1.0 } else { 1.0 };
        let (mut ps, mut ns, mut is) = (Vec::new(), Vec::new(), Vec::new());
        for (face, n) in skin.faces.iter().zip(&skin.normals) {
            let first = ps.len() as u32;
            for p in face {
                let w = rig.skin(*p);
                let q = rig.posed(*p, &w, pose);
                ps.push(vec3(q.x * f, q.y, q.z));
                ns.push(vec3(n.x * f, n.y, n.z));
            }
            is.extend(if right { [first, first + 2, first + 1] } else { [first, first + 1, first + 2] });
        }
        add([214, 204, 196], ps, ns, is, 0.0015);
    }
    for p in &part.pieces {
        let right = p.name.starts_with("right_");
        let f = if right { -1.0 } else { 1.0 };
        let ps: Vec<Vec3> = p.positions.iter().enumerate().map(|(i, &v)| {
            let w: [(u8, f32); 4] = p.weights[i].map(|(b, x)| (if right && x > 0.0 { b - 4 } else { b }, x));
            let q = rig.posed(vec3(v.x * f, v.y, v.z), &w, pose);
            vec3(q.x * f, q.y, q.z)
        }).collect();
        add(p.color, ps, p.normals.clone(), p.indices.clone(), 0.0015);
    }
    if reference {
        let (back, toe, rear) = check::reference_lines(&rig, &skin);
        let length = rear - toe;
        let k = rig.scale;
        let mut ribbon = |points: &[(f32, f32)], color: [u8; 3]| {
            let (mut ps, mut ns, mut is) = (Vec::new(), Vec::new(), Vec::new());
            for side in [-0.075f32, 0.075] {
                for pair in points.windows(2) {
                    let ((y0, z0), (y1, z1)) = (pair[0], pair[1]);
                    let (dy, dz) = (y1 - y0, z1 - z0);
                    let len = (dy * dy + dz * dz).sqrt().max(1e-6);
                    let (ny, nz) = (-dz / len * 0.0011, dy / len * 0.0011);
                    let x = rig.ankle.x + side;
                    let first = ps.len() as u32;
                    for (y, z, s) in [(y0, z0, -1.0), (y0, z0, 1.0), (y1, z1, 1.0), (y1, z1, -1.0)] {
                        ps.push(vec3(x, y + ny * s, z + nz * s));
                        ns.push(Vec3::X);
                    }
                    is.extend([first, first + 1, first + 2, first, first + 2, first + 3]);
                }
            }
            add(color, ps, ns, is, 0.0);
        };
        let green = [30, 170, 60];
        let red = [220, 30, 40];
        ribbon(&back, green);
        let off: Vec<(f32, f32)> = back.iter().filter(|p| p.0 >= 0.055 * k).map(|p| (p.0, p.1 + 0.013 * k)).collect();
        ribbon(&off, red);
        let z = toe + 0.5 * length;
        ribbon(&[(0.0, z), (0.24 * length, z)], green);
        ribbon(&[(0.24 * length, z), (0.325 * length, z)], red);
        ribbon(&[(0.24 * length, z - 0.012), (0.24 * length, z + 0.012)], green);
        ribbon(&[(0.325 * length, z - 0.012), (0.325 * length, z + 0.012)], red);
    }
    let renderer = Renderer::new(&model);
    let (w, h) = (330usize, 330usize);
    if reference {
        let mut sheet = Image::new(2 * (w + 2), h + 2, [196, 199, 210]);
        for (i, (yaw, pitch)) in [(90.0f32, 0.0f32), (45.0, 10.0)].into_iter().enumerate() {
            let view = View { yaw, pitch, target: turn(vec3(-rig.ankle.x, 0.075 + pose.rise * 0.5, 0.0)), half: 0.14, width: w, height: h, light: (-55.0, 25.0) };
            sheet.blit(&renderer.picture(&view), i * (w + 2), 0);
        }
        return Ok(sheet);
    }
    let mut sheet = Image::new(4 * (w + 2), 2 * (h + 2) + 2, [196, 199, 210]);
    let target = vec3(0.0, 0.1 + pose.rise * 0.5, 0.0);
    for (i, yaw) in [0.0f32, 35.0, 90.0, 180.0].into_iter().enumerate() {
        let view = View { yaw, pitch: 8.0, target: turn(target), half: 0.2, width: w, height: h, light: (-55.0, 25.0) };
        sheet.blit(&renderer.picture(&view), i * (w + 2), 0);
        let near = View { yaw: [60.0f32, 120.0, 90.0, 20.0][i], pitch: [25.0f32, 10.0, 0.0, 30.0][i], target: turn(vec3(-rig.ankle.x, 0.06 + pose.rise * 0.5, -0.02)), half: if i == 3 { 0.4 } else { 0.1 }, width: w, height: h, light: (-55.0, 25.0) };
        sheet.blit(&renderer.picture(&near), i * (w + 2), h + 2);
    }
    let _ = BONES;
    Ok(sheet)
}

#[cfg(test)]
mod tests;
