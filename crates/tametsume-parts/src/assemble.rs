//! One animatable character from its pieces: a generated head, a body preset and optional
//! part files, written as one VRM 0.x model on the motion tool's skeleton, and judged by
//! posing it with that tool's clips.
//!
//! The file is a small TOML:
//!
//! ```toml
//! name = "kaede_standard"
//! head = "kaede.toml"       # a generated head, as `tametsume-character` reads it
//! body = "standard"         # a body preset
//! parts = ["scarf.toml"]    # optional part files, built on that body
//! ```
//!
//! Coordinates are the motion tool's: metres, feet on y = 0, facing -Z, the character's right
//! hand toward +X, arms level (a T-pose).

pub mod body;
pub mod contour;
pub mod fit;
pub mod check;
pub mod hand;
pub mod pose;
pub mod swing;
pub mod vrm;

use crate::{BONES, Part, Piece};
use body::{COUNT, NAMES};
use glam::{Quat, Vec2, Vec3, vec2, vec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use tametsume_character::curve::smooth;
use tametsume_character::figure;
use tametsume_character::mesh::{Image, Material, Part as Kind, Surface as Look};

/// Grid step of the body mesh, metres.
const STEP: f32 = 0.008;
/// Longest edge the body mesh keeps, metres.
const EDGE: f32 = 0.012;
/// The body's neck at its top, as a multiple of the head's own neck there.
const NECK_ROOM: f32 = 1.04;
/// The share of the neck's tube over which the body's section bends into the head's neck.
const NECK_BLEND: f32 = 0.5;
/// Where the body's own surface ends and the neck's tube begins, as a share of the neck bone (raised
/// further where the trapezius still stands round it).
const NECK_CUT: f32 = 0.3;

pub const GUIDE: &str = "\
`assemble`: `tametsume-parts assemble <character.toml>... [--out dir] [--clip a.clip.json]... [--video]`

name  = \"kaede_standard\"
head  = \"kaede.toml\"      # a generated head (not a [base] avatar); relative to this file
body  = \"standard\"        # a body preset of tametsume-character
parts = [\"scarf.toml\"]    # optional part files; each is built on this body
height = 1.6               # optional, metres: the whole figure and what it wears scaled to it
                           # (weapons keep their size); the preset's own height if left out

`assemble --check model.vrm [--clip a.clip.json]... [--fit fit.toml] [--out dir]` judges a file
already written, any VRM 0.x (a VRoid export too: each material of a merged mesh is its own
mesh), and with --out draws what the fit check found into dir/<model>.fit.png. A fit file:

layers = [\"SKIN\", \"Tops\", \"Bottoms\"]   # skin first, then garments inside out (a tucked shirt)
[[allow]]                               # a contact that is meant: reported, not warned
part = \"Bottoms\"                       # a piece of the garment's name
with = \"left_hand\"                     # left_hand, right_hand, hands, or a piece of the inner layer's name
frames = [100, 140]                     # optional, and clip = \"name\"
why = \"hand in the back pocket\"

Writes <name>.glb, the native file: the model with helper bones beyond the humanoid ones (the
deltoids, which keep a raised shoulder full; the shoulder blades, which slide with the arm; and
roll bones along each arm, which spread a twist from shoulder to elbow and elbow to wrist instead
of wringing the skin at one joint; and the hips, which keep the groin round under a raised knee) and every
--clip baked as a glTF animation of every bone, helpers included, for a game to play back as it
is. <name>.vrm is the same model for VRM tools, without the helpers (a .vrma can move only
humanoid bones). Also <name>.report.json
and <name>.sheet.png, and with a weapon <name>.weapon.toml.
`tametsume <motion.toml> --skeleton <name>.vrm --weapon <name>.weapon.toml` then compiles motion for
her and the weapon she really holds;
give the resulting clip with --clip to pose the model by it, check it and draw it. A clip compiled
for another skeleton is off by centimetres (`fk_mismatch`): compile it with --skeleton first.
`--video` also plays each clip on the character, <name>.<clip>.mp4 (needs ffmpeg): three quarters
in front beside the game camera, every frame, each hit held for the clip's hit-stop as a game
shows it, the hair and hems thrown on as it ends (`accents[].secondary`),
the game camera shaken as the hits ask (`accents[].shake`).

Issues (error unless noted):
  missing_bone    a bone of the motion tool's skeleton is absent or has the wrong parent
  rest_pose       the rest pose is not a T-pose facing -Z on the floor
  bad_weights     a vertex has no skin, a bone that does not exist, a negative weight, or weights not summing to 1
  unskinned       a mesh has no bone weights
  cracks          the body surface has an open edge
  neck_gap        the top of the neck is not inside the head, at rest or posed
  crack_posed     an edge of the body is stretched or squeezed more than allowed once posed
  collapse        a joint's skin shrinks toward its centre once posed (shoulders, elbows, hips, knees, neck);
                  or folds over itself across one edge at a shoulder or hip; or the arms drag the chest's skin
  crotch_contour  seen from the front, the gap between the thighs has a step or a kink, not one clean arch or V
                  (a turn under a knee and 4 cm below the crotch, where a lunge's level thigh meets its
                  shin, is the knee's)
  doubled_mesh    a piece is written twice, the copy wound the same way and overlapping it: a ghost beside it
  part_clash      (warning for hair) a part's vertices are inside the posed body deeper than 10 mm; a held
                  weapon's vertices within the closing hand are its grip, not a clash
  cloth_through   (warning) the skin, or a garment worn under another, shows through the garment over it:
                  an inner vertex the outer one covered at rest has it behind and nothing of it in front;
                  a lining slipping under the skin or skin a hem rides up from is not this. Garments are
                  ranked by name, but two that lie the other way round at rest (a shirt tucked into the
                  trousers) keep the order they were made in. A garment close over another takes that
                  one's weights, so the two bend together
  hand_in_cloth   (warning) fingers under a garment's surface, finger edges through it, or most of the hand
                  under it, where the hand was not at rest; a wrist in its cuff is not this
  skin_showing    at rest or posed, skin comes out through the clothing or shoes fitted over it (cloth
                  that lay within 6 cm of it at rest under the skin along its normal, no part over it
                  within 8 cm) in a patch of 4 or more vertices
  crotch_height   (warning) the crotch is outside 0.48 to 0.55 of the height; the preset's legs set it
  fk_mismatch     posing the file does not put the right wrist where the clip says
  weapon_size     (warning) the clip was compiled for another weapon: its handle 5 cm or its blade 10 cm
                  off this model's; compile with --weapon <name>.weapon.toml
  edge_mount      in some frame the skinned blade's edge (its convex side, or its edge band opposite the
                  mune) faces more than 10 degrees from the edge the clip turns (clip.json `edge`), so
                  cuts would lead with the flat or the back; the mount follows clip.json `grip`
  part            a part built with errors

A weapon is mounted in the hand by the first clip's `grip`. A scabbard hangs from a bone of its
own (`J_Sec_L_Scabbard`, a VRM spring bone kept off the legs by colliders), pushed out until it
clears this body's hip; the sheets, the film
and the checks swing it the way a game would. The report's `swinging` gives each clip's widest
swing, its nearest pass to the legs and its lowest end; `weapon_edge` the drawn edge against
the clip's and against the tip's travel at each hit.

The hair's spring chains come with it: `J_Sec_Hair_<chain>_<n>`, each joint the child of the one
before and the first a child of the head, a VRM 0.x bone group per chain kept out of the head,
neck, trunk and arms by spheres where the hair part put its capsules, and the locks weighted onto
them as the hair part bound them. The chain root's node `extras.hang` keeps the hair part's own
settings (group, cone, inertia, falloff); the sheets, the film and the checks swing the chains by
the hair part's own simulation, so the hair is judged where it hangs, not rigid with the head.
A garment's hanging hem (coat tails, a skirt) hangs the same way from the hips on the chains the
clothing part gives it (`J_Sec_Cloth_<chain>_<n>`, its fitted spring values, the leg spheres):
each hem vertex below the chains' roots follows the two chains nearest in angle round the hips,
fully from the second joint down, rather than riding the thighs.
";

/// What an assembly file says.
#[derive(Debug, Clone)]
pub struct Spec {
    pub name: String,
    pub head: PathBuf,
    pub body: String,
    pub parts: Vec<PathBuf>,
    /// The figure's height, metres; `None` keeps the preset's.
    pub height: Option<f32>,
}

pub fn parse_spec(text: &str, base: &Path) -> Result<Spec, String> {
    let file: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    if let Some(key) = file.keys().find(|k| !["name", "head", "body", "parts", "height"].contains(&k.as_str())) {
        return Err(format!("unknown key `{key}`; the keys are name, head, body, parts, height"));
    }
    let height = match file.get("height") {
        None => None,
        Some(v) => {
            let h = v.as_float().or(v.as_integer().map(|i| i as f64)).ok_or("`height` is a number of metres")? as f32;
            if !(1.2..=2.2).contains(&h) {
                return Err(format!("`height` = {h} is outside 1.2 to 2.2 metres"));
            }
            Some(h)
        }
    };
    let string = |key: &str| file.get(key).and_then(|v| v.as_str()).ok_or(format!("give `{key}`"));
    let name = string("name")?.to_string();
    if name.is_empty() || name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) || name.contains("..") {
        return Err(format!("`name` = \"{name}\" cannot be used as a file name"));
    }
    let parts = match file.get("parts") {
        None => Vec::new(),
        Some(v) => v
            .as_array()
            .ok_or("`parts` is a list of part file names")?
            .iter()
            .map(|p| p.as_str().map(|s| base.join(s)).ok_or("`parts` is a list of part file names"))
            .collect::<Result<_, _>>()?,
    };
    // `body` names a preset, or says what the body is on top of one: `{ base = "standard", legs = 0.54 }`.
    let body = match file.get("body") {
        Some(toml::Value::String(s)) => s.clone(),
        Some(toml::Value::Table(t)) => {
            if let Some(key) = t.keys().find(|k| !["base", "legs"].contains(&k.as_str())) {
                return Err(format!("`body.{key}`: a body says `base` (a preset) and `legs` (the crotch's height as a part of the whole)"));
            }
            let base = t.get("base").and_then(|v| v.as_str()).unwrap_or("standard");
            let num = |k: &str| t.get(k).and_then(|v| v.as_float().or(v.as_integer().map(|i| i as f64))).map(|v| v as f32);
            tametsume_character::cage::derive(base, tametsume_character::cage::Intent { legs: num("legs") })?
        }
        _ => return Err("give `body`: a preset name, or { base = \"standard\", legs = 0.54 }".into()),
    };
    Ok(Spec { name, head: base.join(string("head")?), body, parts, height })
}

/// One mesh of the model with its skin.
#[derive(Clone, Default)]
pub struct Surface {
    pub name: String,
    pub material: usize,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    /// Outline width multiplier for drawing only.
    pub outline: Vec<f32>,
    pub indices: Vec<u32>,
    /// Bones (indices of `body::NAMES`) and weights, four a vertex, weights summing to one.
    pub joints: Vec<[u8; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Expression morph targets: name and the offset of each vertex.
    pub morphs: Vec<(String, Vec<Vec3>)>,
}

impl Surface {
    pub fn push(&mut self, p: Vec3, n: Vec3, uv: Vec2, skin: [(u8, f32); 4]) -> u32 {
        self.positions.push(p);
        self.normals.push(n);
        self.uvs.push(uv);
        self.outline.push(1.0);
        self.joints.push(skin.map(|s| s.0));
        self.weights.push(skin.map(|s| s.1));
        self.positions.len() as u32 - 1
    }
}

#[derive(Clone)]
pub struct Feeling {
    pub name: String,
    pub shuts_eyes: bool,
    pub opens_mouth: bool,
}

/// A bone beyond the motion tool's, which the clips do not turn: a scabbard's, hanging from
/// `parent` at `at` toward `end`. A game swings it as a VRM spring bone; the sheets swing it the
/// same way (`swing`). Its index in a surface's joints is `COUNT` plus its place in `Rig::extra`.
#[derive(Clone, Debug)]
pub struct Extra {
    pub name: String,
    pub parent: usize,
    pub at: Vec3,
    pub end: Vec3,
    pub spring: swing::Spring,
    /// The extra bone it hangs from, for a joint down a hair chain; `parent` is then the body
    /// bone the chain's root hangs from.
    pub after: Option<usize>,
    /// Kept off the head, neck, trunk and arms (hair) rather than the legs (a scabbard).
    pub off_body: bool,
    /// On a chain's root, how the part's own simulation swings the chain (its group, the cone,
    /// inertia and falloff, which VRM 0.x has no place for), written as the node's `extras`.
    pub hang: Value,
}

/// The finished model before it is written.
pub struct Rig {
    pub name: String,
    pub joints: [Vec3; COUNT],
    /// Bones of its own beyond the motion tool's, and the colliders that keep them off the legs.
    pub extra: Vec<Extra>,
    pub colliders: Vec<swing::Collider>,
    /// Spheres on the head, neck, trunk and arms that keep the hair's chains out of the body.
    pub body_colliders: Vec<swing::Collider>,
    pub surfaces: Vec<Surface>,
    pub materials: Vec<Material>,
    pub textures: Vec<(&'static str, Image)>,
    pub feelings: Vec<Feeling>,
    pub toony: f32,
    pub shift: f32,
    pub height: f32,
    /// What was built, for the report.
    pub notes: Value,
}

fn turn(v: Vec3) -> Vec3 {
    vec3(-v.x, v.y, -v.z)
}

/// The head's neck mesh as a lookup: position (head units) at a height and an angle.
struct NeckGrid {
    rows: Vec<(f32, Vec<Vec3>)>,
}

impl NeckGrid {
    const COLUMNS: usize = 37;

    fn new(mesh: &tametsume_character::mesh::Mesh) -> Result<NeckGrid, String> {
        if mesh.positions.is_empty() || mesh.positions.len() % Self::COLUMNS != 0 {
            return Err("the head's neck is not the ring grid this tool expects".into());
        }
        let rows = mesh
            .positions
            .chunks(Self::COLUMNS)
            .map(|r| (r.iter().map(|p| p.y).sum::<f32>() / Self::COLUMNS as f32, r.to_vec()))
            .collect();
        Ok(NeckGrid { rows })
    }

    /// Head-unit position of the neck's surface at height `y`, angle `t` (0 forward, growing
    /// toward the character's left).
    fn at(&self, y: f32, t: f32) -> Vec3 {
        let last = self.rows.len() - 1;
        let i = self.rows.partition_point(|r| r.0 <= y).clamp(1, last) - 1;
        let f = ((y - self.rows[i].0) / (self.rows[i + 1].0 - self.rows[i].0)).clamp(0.0, 1.0);
        let c = (t + std::f32::consts::PI) / std::f32::consts::TAU * (Self::COLUMNS - 1) as f32;
        let c = c.rem_euclid((Self::COLUMNS - 1) as f32);
        let (c0, g) = (c.floor() as usize, c - c.floor());
        let c1 = (c0 + 1) % (Self::COLUMNS - 1);
        let row = |r: usize| self.rows[r].1[c0].lerp(self.rows[r].1[c1], g);
        row(i).lerp(row(i + 1), f)
    }

    /// Where the ring of height `y` is centred in z.
    fn centre_z(&self, y: f32) -> f32 {
        let ring: Vec<Vec3> = (0..36).map(|c| self.at(y, -std::f32::consts::PI + std::f32::consts::TAU * c as f32 / 36.0)).collect();
        let (low, high) = ring.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.z), h.max(p.z)));
        (low + high) / 2.0
    }
}

fn dense(skin: &[(u8, f32); 4]) -> [f32; body::BODY] {
    let mut out = [0.0; body::BODY];
    for &(b, w) in skin {
        if (b as usize) < body::BODY {
            out[b as usize] += w;
        }
    }
    out
}

/// The body, neck and fingers as one surface, and the vertices of the neck's top ring.
fn body_surface(
    preset: &'static figure::Preset,
    points: &[figure::Point],
    joints_out: &mut [Vec3; COUNT],
    neck: &NeckGrid,
    placement: &Placement,
    step: f32,
    wearer: &crate::Wearer,
) -> Result<Surface, String> {
    let (m, _points, joints) = body::t_pose(preset, points);
    *joints_out = joints;
    let j = &joints;
    let cage = wearer.made.as_deref();
    let faces = match cage {
        Some(made) => cage_faces(made, wearer, &joints)?,
        None => m.mesh(step).0,
    };
    let mut soup = body::weld(&faces);
    if soup.t.is_empty() {
        return Err("the body preset produced no surface".into());
    }
    body::decimate(&mut soup, EDGE);
    let mut y_cut = j[body::NECK].y + NECK_CUT * (j[body::HEAD].y - j[body::NECK].y);
    // A broad shoulder or a short neck leaves the trapezius above that: cut where only the neck
    // is left, or the cut has a loop for each shoulder.
    // The probe stands past the neck itself, measured front to back where no trapezius reaches: a
    // fixed probe stood inside a thick neck and carried the cut up into the jaw the mannequin
    // blends onto its neck, whose swelling was then left under the skull as a ledge.
    // On a cage the probe stands where it always did: the cage's neck runs into its trapezius
    // without the mannequin's jaw blend, and a probe past its depth carried the cut up under the
    // skull, where a head tipped back folded the skin over.
    let skin_at = |p: Vec3| if cage.is_some() { wearer.distance(p) } else { m.distance(p) };
    let half_depth = |y: f32| {
        let mut d = 0.0;
        while d < 0.2 && skin_at(vec3(0.0, y, j[body::NECK].z + d)) < 0.0 {
            d += 0.002;
        }
        d
    };
    let probe = |y: f32| if cage.is_some() { 0.09 * placement.scale } else { (0.09 * placement.scale).max(half_depth(y) * 1.35) };
    while skin_at(vec3(probe(y_cut), y_cut, 0.0)) < 0.0 && y_cut < j[body::HEAD].y {
        y_cut += 0.004;
    }
    // A cut through the trapezius leaves a loop round each shoulder besides the neck's: raise it
    // until the neck's is the only opening. A cage is open at its wrists and ankles, where the
    // hands and toes are pieces of their own: it is not counted that way.
    let (soup, rim) = loop {
        let (cut, rim) = body::cut_above(&soup, y_cut);
        if cage.is_some() || body::soup_open_edges(&cut) <= rim.len() || y_cut >= j[body::HEAD].y {
            break (cut, rim);
        }
        y_cut += 0.004;
    };
    if rim.len() < 8 {
        return Err("the body has no single opening at the neck; this preset cannot take a head".into());
    }
    let mut weights = body::body_weights(&m, j, &soup);
    if cage.is_some() {
        for (w, &p) in weights.iter_mut().zip(&soup.p) {
            *w = finger_weights(p, *w, j);
        }
    }
    let mut s = Surface { name: "body".into(), material: placement.skin_material, ..Surface::default() };
    let normal = |p: Vec3| {
        let h = 0.0015;
        let d = |v: Vec3| m.distance(p + v) - m.distance(p - v);
        vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y)
    };
    // A cage's normals are its own faces': the mannequin is only near it.
    let mut faced = vec![Vec3::ZERO; soup.p.len()];
    if cage.is_some() {
        for t in &soup.t {
            let [a, b, c] = t.map(|v| soup.p[v as usize]);
            let n = (b - a).cross(c - a);
            for &v in t {
                faced[v as usize] += n;
            }
        }
    }
    // The arm's cut end lies inside the hand: its skin keeps the forearm's own normals and draws no
    // outline, or the line would show through the hand's forearm.
    let cut = hand::arm_cut(j);
    for ((&p, w), f) in soup.p.iter().zip(&weights).zip(&faced) {
        let end = p.x.abs() > cut - 0.006;
        let n = if cage.is_some() { f.normalize_or(Vec3::Y) } else if end { hand::forearm_normal(&m.lofts[1], p) } else { normal(p) };
        let v = s.push(p, n, vec2(0.75, 0.95), *w);
        if cage.is_none() && p.x.abs() > cut - 0.0008 {
            s.outline[v as usize] = 0.0;
        }
    }
    for t in &soup.t {
        s.indices.extend(t);
    }

    // The neck: rings from the body's opening up into the head, bending the body's section
    // into the head's own neck as they rise.
    let centre = rim.iter().map(|&i| soup.p[i as usize]).sum::<Vec3>() / rim.len() as f32;
    let angle = |p: Vec3| (-(p.x - centre.x)).atan2(-(p.z - centre.z));
    // Well up into the jaw and skull, where the head is wider than the neck all round.
    let y_top = placement.y_chin + 0.28 * placement.scale;
    let zc = placement.zc;
    let rings = 6;
    let mut previous: Vec<u32> = rim.clone();
    let first_tube = s.positions.len();
    // How far each column of the tube stands from its middle: it may not grow on the way up. The
    // head's neck flares where it meets the jaw, and a tube that followed it swelled into a collar
    // under the skull's back, a ledge seen from the side and behind.
    let mut reach: Vec<f32> = rim.iter().map(|&r| { let p = soup.p[r as usize]; vec2(p.x - centre.x, p.z - centre.z).length() }).collect();
    for k in 1..=rings {
        let u = k as f32 / rings as f32;
        let height = y_cut + (y_top - y_cut) * u;
        // Into the head's neck within the lower half: a slow start is a long flare.
        let blend = smooth(0.0, NECK_BLEND, u);
        let yh = placement.to_head_y(height);
        let mut ring = Vec::new();
        for &r in &rim {
            let base = soup.p[r as usize];
            let t = angle(base);
            let target = neck.at(yh, t);
            let (tx, tz) = (-target.x * placement.scale * placement.neck, -(target.z - zc) * placement.scale * placement.neck);
            let p = vec3(base.x + (tx - base.x) * blend, height, base.z + (tz - base.z) * blend);
            let middle = vec2(centre.x, centre.z).lerp(Vec2::ZERO, blend);
            let out = vec2(p.x, p.z) - middle;
            let column = ring.len();
            let kept = out.length().min(reach[column]);
            reach[column] = kept;
            let p = { let o = middle + out.normalize_or_zero() * kept; vec3(o.x, height, o.y) };
            let mut dense_w = dense(&weights[r as usize]);
            let trunk = body::trunk_weights(height, j);
            let mix = smooth(0.0, 0.6, u);
            for (b, d) in dense_w.iter_mut().enumerate() {
                *d = *d * (1.0 - mix) + if b < 6 { trunk[b] * mix } else { 0.0 };
            }
            let uv = vec2(0.5 + 0.5 * (t + std::f32::consts::PI) / std::f32::consts::TAU, ((bust_top() - yh) / (bust_top() - bust_bottom())).clamp(0.0, 1.0));
            ring.push(s.push(p, Vec3::Y, uv, body::top_four(&dense_w)));
        }
        for i in 0..rim.len() {
            let n = (i + 1) % rim.len();
            // The rim runs the way the body's own triangles do along their open edge.
            s.indices.extend([previous[n], previous[i], ring[i]]);
            s.indices.extend([previous[n], ring[i], ring[n]]);
        }
        previous = ring;
    }
    // Close the top, inside the head, so the body is one closed surface.
    let top_centre = previous.iter().map(|&i| s.positions[i as usize]).sum::<Vec3>() / previous.len() as f32;
    let cap = s.push(top_centre, Vec3::Y, vec2(0.75, 0.0), [(body::HEAD as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
    let up = |a: u32, b: u32, s: &Surface| (s.positions[a as usize] - top_centre).cross(s.positions[b as usize] - top_centre).y;
    let counter = up(previous[0], previous[1], &s) > 0.0;
    for i in 0..previous.len() {
        let n = (i + 1) % previous.len();
        if counter {
            s.indices.extend([cap, previous[i], previous[n]]);
        } else {
            s.indices.extend([cap, previous[n], previous[i]]);
        }
    }
    // Normals of the tube from its own faces.
    let mut sums = vec![Vec3::ZERO; s.positions.len()];
    for t in s.indices.chunks(3) {
        if t.iter().all(|&v| v as usize >= first_tube || rim.contains(&v)) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|v| s.positions[v as usize]);
            let n = (b - a).cross(c - a);
            for &v in t {
                sums[v as usize] += n;
            }
        }
    }
    for v in first_tube..s.positions.len() {
        s.normals[v] = sums[v].normalize_or(Vec3::Y);
    }

    // The hands, wrists and fingers.
    let hands = hand::hands(j, &m.lofts[1]);
    let base = s.positions.len() as u32;
    for (((p, n), w), o) in hands.positions.iter().zip(&hands.normals).zip(&hands.weights).zip(&hands.outline) {
        let v = s.push(*p, *n, vec2(0.75, 0.95), *w);
        s.outline[v as usize] = *o;
    }
    s.indices.extend(hands.indices.iter().map(|i| i + base));
    Ok(s)
}

/// A point and its weights.
type Sample = (Vec3, [(u8, f32); 4]);

/// The cage the parts were fitted on, lifted into the T-pose as clothing fitted on it is
/// (`clothing::skin_weigher`), so the body and its cloth go up as one. The faces.
fn cage_faces(made: &tametsume_character::cage::Made, wearer: &crate::Wearer, joints: &[Vec3; COUNT]) -> Result<Vec<tametsume_character::figure::Face>, String> {
    let mesh = &made.full.mesh;
    let weigh = crate::clothing::skin_weigher(wearer)?;
    let mut piece = Piece {
        name: "body".into(),
        color: [0; 3],
        positions: mesh.positions.clone(),
        normals: made.full.normals.clone(),
        indices: made.full.corners().into_iter().flatten().collect(),
        weights: mesh.positions.iter().map(|&p| weigh(p)).collect(),
        bone: 0,
        shade: None,
    };
    // The cage's hands are left out: welded and thinned with the body they lose their fingers.
    // The body gets the finer hands every body has (`hand::hands`), set on the same wrists.
    let hand_count = made.hand.triangles.len() * 2;
    // The toes, closed pieces of their own on the ball of each foot.
    let toes = &made.drawn[mesh.faces.len() * 2 + hand_count..];
    let toe_bone = |x: f32| BONES.iter().position(|b| b.0 == if x < 0.0 { "leftToes" } else { "rightToes" }).unwrap() as u8;
    for (corners, normals) in toes {
        for k in 0..3 {
            piece.indices.push(piece.positions.len() as u32);
            piece.positions.push(corners[k]);
            piece.normals.push(normals[k]);
            piece.weights.push([(toe_bone(corners[k].x), 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
        }
    }
    let (positions, normals, _) = to_t_pose(&piece, wearer, joints);
    Ok(piece.indices.chunks(3).map(|t| ([0, 1, 2].map(|k| positions[t[k] as usize]), [0, 1, 2].map(|k| normals[t[k] as usize]))).collect())
}

/// Cloth close over what it is worn on moves as that does: within 2.5 cm it takes the weights of
/// the nearest vertex under it, the skin's or a garment's worn beneath, going over to its own (a
/// hanging hem's) by 6 cm. Taken from the layer under it rather than the skin alone, a coat moves
/// with the shirt it lies on, and the two do not pass through each other where the skin under
/// them bends.
fn follow_skin(under: &[&Surface], positions: &[Vec3], skin: &mut [[(u8, f32); 4]]) {
    let samples: Vec<Sample> = under
        .iter()
        .flat_map(|s| s.positions.iter().zip(s.joints.iter().zip(&s.weights)).map(|(&p, (j, w))| (p, [0, 1, 2, 3].map(|k| (j[k], w[k])))))
        .collect();
    let near = nearest(positions, &samples);
    for ((w, &p), &i) in skin.iter_mut().zip(positions).zip(&near) {
        let (at, under) = samples[i];
        let own = smooth(0.025, 0.06, p.distance(at));
        // A garment under it may hang from its own chain joints, numbered past the body's.
        let mut row = [0.0f32; 256];
        for &(b, v) in &under {
            row[b as usize] += v * (1.0 - own);
        }
        for &(b, v) in w.iter() {
            row[b as usize] += v * own;
        }
        *w = body::top_four(&row);
    }
}

/// The weights of the sample nearest each point.
fn nearest(points: &[Vec3], samples: &[Sample]) -> Vec<usize> {
    let cell = 0.01;
    let key = |p: Vec3| ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32, (p.z / cell).floor() as i32);
    let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
    for (i, s) in samples.iter().enumerate() {
        grid.entry(key(s.0)).or_default().push(i as u32);
    }
    points
        .iter()
        .map(|&p| {
            let (x, y, z) = key(p);
            let mut best = (f32::MAX, 0u32);
            for ring in 1..10 {
                for a in x - ring..=x + ring {
                    for b in y - ring..=y + ring {
                        for c in z - ring..=z + ring {
                            for &i in grid.get(&(a, b, c)).into_iter().flatten() {
                                let d = samples[i as usize].0.distance_squared(p);
                                if d < best.0 {
                                    best = (d, i);
                                }
                            }
                        }
                    }
                }
                if best.0 < (ring as f32 * cell).powi(2) {
                    break;
                }
            }
            best.1 as usize
        })
        .collect()
}

/// Weights of a point of a hand to the finger bones: past the knuckles the hand's share goes
/// to the fingers whose bones it lies near, blended softly between neighbours and along each
/// finger, so a hand made in one piece (the cage's) bends with the skeleton's fingers without
/// tearing between them. Apart, so a better hand can bring its own.
pub fn finger_weights(p: Vec3, w: [(u8, f32); 4], j: &[Vec3; COUNT]) -> [(u8, f32); 4] {
    /// Over this distance, metres, the skin goes from one finger (or the palm) to the next.
    const SOFT: f32 = 0.009;
    let segment = |p: Vec3, a: Vec3, b: Vec3| {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
        (p.distance(a + ab * t), t)
    };
    let mut row = [0.0f32; COUNT];
    for &(b, v) in &w {
        row[b as usize] += v;
    }
    for side in 0..2 {
        let hand = body::L_HAND + side * 4;
        let h = row[hand];
        if h <= 0.0 {
            continue;
        }
        let wrist = j[hand];
        // The palm: from the wrist to each finger's root.
        let palm = (0..5).map(|d| segment(p, wrist, j[body::finger(side, d, 0)]).0).fold(f32::MAX, f32::min);
        // Per finger: how near, and the share of each of its three bones by how far along.
        let fingers: Vec<(f32, [f32; 3])> = (0..5)
            .map(|d| {
                let c = [0, 1, 2].map(|k| j[body::finger(side, d, k)]);
                let tip = c[2] + (c[2] - c[1]);
                let ends = [(c[0], c[1]), (c[1], c[2]), (c[2], tip)];
                let (k, (dist, t)) = ends.iter().map(|&(a, b)| segment(p, a, b)).enumerate().min_by(|x, y| x.1.0.total_cmp(&y.1.0)).unwrap();
                // Across a joint the two bones share the skin.
                let mut bones = [0.0f32; 3];
                let back = if k > 0 { 0.5 * smooth(0.25, 0.0, t) } else { 0.0 };
                let on = if k < 2 { 0.5 * smooth(0.75, 1.0, t) } else { 0.0 };
                bones[k] = 1.0 - back - on;
                if k > 0 {
                    bones[k - 1] += back;
                }
                if k < 2 {
                    bones[k + 1] += on;
                }
                (dist, bones)
            })
            .collect();
        let nearest = fingers.iter().map(|f| f.0).fold(palm, f32::min);
        let pull = |d: f32| (-(d - nearest) / SOFT).exp();
        let palm_pull = pull(palm);
        let total = palm_pull + fingers.iter().map(|f| pull(f.0)).sum::<f32>();
        row[hand] = row[hand] - h + h * palm_pull / total;
        for (d, (dist, bones)) in fingers.iter().enumerate() {
            let share = h * pull(*dist) / total;
            for (k, b) in bones.iter().enumerate() {
                row[body::finger(side, d, k)] += share * b;
            }
        }
    }
    body::top_four(&row)
}

fn bust_top() -> f32 {
    tametsume_character::bust::NECK_TOP
}

fn bust_bottom() -> f32 {
    tametsume_character::bust::NECK_BOTTOM
}

/// How the head's own units map onto the body.
struct Placement {
    scale: f32,
    /// Height of the bottom of the head mesh, metres, and in head units.
    y_chin: f32,
    low: f32,
    skin_material: usize,
    /// How much wider the neck is than the head's own.
    neck: f32,
    /// Head-unit z of the neck's centre at the chin: it is put at z = 0.
    zc: f32,
}

impl Placement {
    fn to_head_y(&self, y: f32) -> f32 {
        (y - self.y_chin) / self.scale + self.low
    }

    fn point(&self, p: Vec3) -> Vec3 {
        vec3(-p.x * self.scale, self.y_chin + (p.y - self.low) * self.scale, -(p.z - self.zc) * self.scale)
    }
}

/// Parts of the given files, built on `body`.
fn make_parts(spec: &Spec) -> Result<Vec<(String, String, Part)>, String> {
    let mut out = Vec::new();
    for file in &spec.parts {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        out.push(crate::make_part(&text, &spec.body).map_err(|e| format!("{}: {e}", file.display()))?);
    }
    Ok(out)
}

/// Bring a part made for the mannequin's relaxed arms to the T-pose: each vertex follows its
/// bones from where they stood to where they stand now.
fn to_t_pose(piece: &Piece, wearer: &crate::Wearer, joints: &[Vec3; COUNT]) -> (Vec<Vec3>, Vec<Vec3>, Vec<[(u8, f32); 4]>) {
    // For each of the 19 part bones: its old joint, new joint and the turn between.
    let slot: Vec<usize> = BONES.iter().map(|b| bone_index(b.0)).collect();
    let old: Vec<Vec3> = BONES.iter().map(|b| wearer.joint(b.0).unwrap_or(Vec3::ZERO)).collect();
    let new: Vec<Vec3> = slot.iter().map(|&s| joints[s]).collect();
    let towards = |from: Vec3, to: Vec3| Quat::from_rotation_arc((from).normalize_or(Vec3::Y), to.normalize_or(Vec3::Y));
    let mut turns = vec![Quat::IDENTITY; BONES.len()];
    let named = |n: &str| BONES.iter().position(|b| b.0 == n).unwrap();
    for side in ["left", "right"] {
        let (upper, lower, hand) = (named(&format!("{side}UpperArm")), named(&format!("{side}LowerArm")), named(&format!("{side}Hand")));
        let middle = wearer.joint(&format!("{side}MiddleProximal")).unwrap_or(old[hand] + (old[hand] - old[lower]) * 0.3);
        let t_middle = joints[body::finger(usize::from(side == "right"), 2, 0)];
        turns[upper] = towards(old[lower] - old[upper], new[lower] - new[upper]);
        turns[lower] = towards(old[hand] - old[lower], new[hand] - new[lower]);
        turns[hand] = towards(middle - old[hand], t_middle - new[hand]);
    }
    let weights: Vec<[(u8, f32); 4]> = (0..piece.positions.len())
        .map(|i| piece.weights.get(i).copied().unwrap_or([(piece.bone as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]))
        .collect();
    let (mut positions, mut normals, mut skin) = (Vec::new(), Vec::new(), Vec::new());
    for (i, w) in weights.iter().enumerate() {
        let (p, n) = (piece.positions[i], piece.normals[i]);
        let (mut at, mut direction) = (Vec3::ZERO, Vec3::ZERO);
        let mut mapped: Vec<(usize, f32)> = Vec::new();
        for &(b, weight) in w.iter().filter(|e| e.1 > 0.0) {
            let b = b as usize;
            at += (new[b] + turns[b] * (p - old[b])) * weight;
            direction += turns[b] * n * weight;
            let target = slot[b];
            if b == named("chest") {
                let up = smooth(joints[body::UPPER_CHEST].y - 0.04, joints[body::UPPER_CHEST].y + 0.04, p.y);
                mapped.push((target, weight * (1.0 - up)));
                mapped.push((body::UPPER_CHEST, weight * up));
            } else {
                mapped.push((target, weight));
            }
        }
        positions.push(at);
        normals.push(direction.normalize_or(Vec3::Y));
        let mut row = [0.0f32; COUNT];
        for (b, weight) in mapped {
            row[b] += weight;
        }
        let top = body::top_four(&row);
        skin.push(top);
    }
    (positions, normals, skin)
}

/// The skeleton bone a part bone name stands for.
pub fn bone_index(name: &str) -> usize {
    match name {
        "hips" => body::HIPS,
        "spine" => body::SPINE,
        "chest" => body::CHEST,
        "neck" => body::NECK,
        "head" => body::HEAD,
        "leftUpperArm" => body::L_UPPER_ARM,
        "leftLowerArm" => body::L_LOWER_ARM,
        "leftHand" => body::L_HAND,
        "rightUpperArm" => body::R_UPPER_ARM,
        "rightLowerArm" => body::R_LOWER_ARM,
        "rightHand" => body::R_HAND,
        "leftUpperLeg" => body::L_UPPER_LEG,
        "leftLowerLeg" => body::L_LOWER_LEG,
        "leftFoot" => body::L_FOOT,
        "leftToes" => body::L_TOE,
        "rightUpperLeg" => body::R_UPPER_LEG,
        "rightLowerLeg" => body::R_LOWER_LEG,
        "rightFoot" => body::R_FOOT,
        _ => body::R_TOE,
    }
}

/// Build the whole model.
pub fn build_rig(spec: &Spec) -> Result<Rig, String> {
    build_rig_with(spec, Vec::new(), STEP)
}

/// The same with parts given as built, and the body mesh's grid step.
pub fn build_rig_with(spec: &Spec, extra: Vec<(String, String, Part)>, step: f32) -> Result<Rig, String> {
    build_rig_mounted(spec, extra, step, None)
}

/// The weapon's mount in the hand, from the motion tool's own account of a clip: the blade
/// direction in the right hand's frame, averaged over the clip, and how far any frame is from it.
fn hand_mount(rest: &[Vec3; COUNT], clip: &pose::Clip) -> Option<(Vec3, f32)> {
    let mut sum = Vec3::ZERO;
    let mut locals = Vec::new();
    for frame in 0..clip.rotations.len().min(clip.check.len()) {
        let p = pose::forward(rest, clip, frame);
        let c = clip.check[frame];
        let along = Vec3::new(c[3], c[4], c[5]).normalize_or_zero();
        if along == Vec3::ZERO {
            continue;
        }
        let local = p.rotation[body::R_HAND].inverse() * along;
        sum += local;
        locals.push(local);
    }
    let mean = sum.normalize_or_zero();
    if locals.is_empty() || mean == Vec3::ZERO {
        return None;
    }
    let spread = locals.iter().map(|l| l.dot(mean).clamp(-1.0, 1.0).acos().to_degrees()).fold(0.0f32, f32::max);
    Some((mean, spread))
}

/// Where the weapon's point and edge face in the right hand's own frame, as the motion tool
/// holds it: the clip's `grip` when it says, else the blade as measured (`mean`) with the edge on
/// the knuckle side. A fist's knuckles face the way its fingers point at rest, the hand's +X in
/// the T-pose, not the back of the hand (+Y): taking the back of the hand turned the edge a
/// quarter turn off the way the motion swings it, so the flat led every cut.
pub fn mount_axes(clip: &pose::Clip, mean: Vec3) -> (Vec3, Vec3) {
    if let Some((point, edge)) = clip.grip {
        return (point, (edge - point * edge.dot(point)).normalize_or(Vec3::X));
    }
    // As the tool turns its default edge onto the blade: the arc from level (-Z) to the blade.
    (mean, Quat::from_rotation_arc(Vec3::NEG_Z, mean) * Vec3::X)
}

/// The same, with the weapon turned about the palm to lie as the clip holds it: its point along
/// the blade the motion tool writes, its edge toward the knuckles.
pub fn build_rig_mounted(spec: &Spec, extra: Vec<(String, String, Part)>, step: f32, mount: Option<&pose::Clip>) -> Result<Rig, String> {
    let preset = figure::preset(&spec.body).ok_or_else(|| {
        let known: Vec<&str> = figure::presets().iter().map(|p| p.0.as_str()).collect();
        format!("no body preset `{}`; one of {}", spec.body, known.join(", "))
    })?;
    let mut parts = make_parts(spec)?;
    parts.extend(extra);
    let wearer = crate::Wearer::new(&spec.body)?;
    // The body written is the one the parts were fitted on: the cage, with its own skeleton.
    let preset = if wearer.made.is_some() { wearer.preset } else { preset };
    let mut points = if wearer.made.is_some() { wearer.points.clone() } else { figure::resolve(preset, &BTreeMap::new())? };

    let character = tametsume_character::load(&spec.head)?;
    if character.base.is_some() {
        return Err(format!("{}: `head` must be a generated head; a `[base]` avatar brings its own body", spec.head.display()));
    }
    let head = tametsume_character::model::build_expressive(&character);
    let faces: Vec<usize> = head.primitives.iter().enumerate().filter(|(_, p)| p.part == Kind::Face && p.group == "head").map(|(i, _)| i).collect();
    let [face] = faces[..] else { return Err("the head model has no single face mesh".into()) };
    let neck_mesh = head.primitives.iter().find(|p| p.part == Kind::Neck).ok_or("the head model has no neck")?;
    let neck = NeckGrid::new(&neck_mesh.mesh)?;
    let (low, high) = head.primitives[face].mesh.positions.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
    let head_m = preset.height / preset.heads;
    let scale = head_m / (high - low);
    let y_chin = preset.height - head_m;
    let skin_material = head.primitives.iter().find(|p| p.group == "neck").map_or(2, |p| p.material);
    let mut placement = Placement { scale, y_chin, low, skin_material, neck: 1.0, zc: neck.centre_z(low) };

    // The neck's width is the head's: a body neck thicker than the head's own was once met by
    // widening the head's side, and the tube then stood out of the narrow nape of an anime head
    // behind the ears and flared down to the shoulders like a trumpet. The body's neck is drawn in
    // to the head's instead, its base by half as much, so it still spreads into the trapezius.
    let own = neck.at(placement.to_head_y(y_chin), std::f32::consts::FRAC_PI_2).x.abs() * scale;
    let body_half = points.iter().find(|p| p.name == "neck_top").map_or(0.04, |p| p.radii[3] / 1000.0 * preset.height / 1.6);
    let thin = (own * NECK_ROOM / body_half.max(1e-4)).clamp(0.8, 1.0);
    for p in points.iter_mut().filter(|p| p.group == "neck") {
        let k = if p.name == "neck_top" { thin } else { 1.0 - (1.0 - thin) * 0.5 };
        for r in &mut p.radii {
            *r *= k;
        }
    }
    placement.neck = 1.0;
    let mut joints = [Vec3::ZERO; COUNT];
    let body = body_surface(preset, &points, &mut joints, &neck, &placement, step, &wearer)?;

    let mut rig = Rig {
        name: spec.name.clone(),
        joints,
        surfaces: vec![body],
        materials: head
            .materials
            .iter()
            .map(|m| Material { outline_width: m.outline_width * scale, ..*m })
            .collect(),
        textures: head.textures.clone(),
        feelings: head.expressions.iter().map(|e| Feeling { name: e.name.clone(), shuts_eyes: e.shuts_eyes, opens_mouth: e.opens_mouth }).collect(),
        toony: head.toony,
        shift: head.shift,
        height: preset.height,
        notes: json!({}),
        extra: Vec::new(),
        colliders: Vec::new(),
        body_colliders: Vec::new(),
    };

    // The head's own meshes, on the Head bone.
    let own_hair = parts.iter().any(|p| p.0 == "hair");
    let mut surface_of: BTreeMap<usize, usize> = BTreeMap::new();
    for (index, primitive) in head.primitives.iter().enumerate() {
        let name = match (primitive.part, primitive.group) {
            (Kind::Face, "head") => "head".to_string(),
            (Kind::Face, g) => g.to_string(),
            (Kind::Ear, _) => "ears".to_string(),
            (Kind::Hair, g) if !own_hair => format!("hair_{g}"),
            _ => continue,
        };
        let mesh = &primitive.mesh;
        let mut s = Surface { name, material: primitive.material, ..Surface::default() };
        let skin = [(body::HEAD as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        for i in 0..mesh.positions.len() {
            let v = s.push(placement.point(mesh.positions[i]), turn(mesh.normals[i]).normalize_or(Vec3::Y), mesh.uvs[i], skin);
            s.outline[v as usize] = mesh.outline[i];
        }
        s.indices = mesh.indices.clone();
        surface_of.insert(index, rig.surfaces.len());
        rig.surfaces.push(s);
    }
    for expression in &head.expressions {
        for (index, offsets) in &expression.targets {
            if let Some(&at) = surface_of.get(index) {
                let moved = offsets.iter().map(|d| turn(*d) * scale).collect();
                rig.surfaces[at].morphs.push((expression.name.clone(), moved));
            }
        }
    }

    // Parts.
    let mut part_notes = Vec::new();
    let mut mount_notes: Vec<serde_json::Value> = Vec::new();
    let mut worn_stance = json!(null);
    for (kind, name, part) in &parts {
        let errors: Vec<String> = part.issues.iter().filter(|i| i.level == "error").map(|i| format!("{}: {}", i.code, i.message)).collect();
        if std::env::var("TAMETSUME_LENIENT").is_err() && !errors.is_empty() {
            return Err(format!("part `{name}` ({kind}) has errors: {}", errors.join("; ")));
        }
        // A scabbard gets a bone of its own at its mouth, so it can swing from the belt or cords.
        let mut hung: Vec<usize> = Vec::new();
        // Each worn unit's sideways push off the hip: the part was fitted to the mannequin, whose
        // hanging hand hides the hip from it, so its bands and mouth can sink into this body.
        let mut off_hip = [Vec3::ZERO; 2];
        if kind == "weapon" {
            let body = &rig.surfaces[0];
            let grid = check::BodyGrid::new(&body.positions, &body.indices);
            for (unit, end) in ["_worn", "_worn2"].into_iter().enumerate() {
                let points: Vec<Vec3> = part.pieces.iter().filter(|p| p.name.ends_with(end)).flat_map(|p| to_t_pose(p, &wearer, &rig.joints).0).collect();
                let Some(side) = points.first().map(|p| p.x.signum()) else { continue };
                for _ in 0..40 {
                    let (deepest, at) = points.iter().map(|&p| p + off_hip[unit]).filter(|&p| grid.inside(p)).map(|p| (grid.depth(p), p)).fold((0.0f32, Vec3::ZERO), |a, b| if b.0 > a.0 { b } else { a });
                    if deepest == 0.0 {
                        break;
                    }
                    // Off the belly forward, off the hip sideways: the way out nearest the skin.
                    let away = (grid.nearest(at) - at).with_y(0.0).normalize_or(vec3(side, 0.0, 0.0));
                    off_hip[unit] += away * (deepest + 0.004).min(0.02);
                }
            }
        }
        if kind == "weapon" {
            let shift = rig.joints[body::HIPS] - wearer.joint("hips").unwrap_or(rig.joints[body::HIPS]);
            let point = |v: &Value| -> Option<Vec3> { Some(Vec3::new(v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32) + shift) };
            for s in part.meta["scabbards"].as_array().into_iter().flatten() {
                let (Some(at), Some(end)) = (point(&s["mouth"]), point(&s["end"])) else { continue };
                let unit = s["unit"].as_u64().unwrap_or(0);
                let push = off_hip[(unit as usize).min(1)];
                let (at, end) = (at + push, end + push);
                let side = if at.x < 0.0 { "L" } else { "R" };
                let name = format!("J_Sec_{side}_Scabbard{}", if unit == 0 { String::new() } else { (unit + 1).to_string() });
                hung.push(rig.extra.len());
                rig.extra.push(Extra { name, parent: body::HIPS, at, end, spring: swing::Spring::carried(s["carry"].as_str().unwrap_or("belt")), after: None, off_body: false, hang: Value::Null });
            }
            if !hung.is_empty() && rig.colliders.is_empty() {
                rig.colliders = swing::leg_colliders(&rig.joints, &rig.surfaces[0]);
            }
        }
        // Hair chains become spring bones of the model's own, each joint the child of the one
        // before, and the vertices that follow a chain are weighted onto it: a game swings them,
        // and so do the sheets, the film and the checks here. Without them the hair rode the head
        // rigidly, a ponytail sinking into the back whenever the head tipped.
        let mut chain_bones: Vec<Vec<usize>> = Vec::new();
        if kind == "hair" {
            let shift = rig.joints[body::HEAD] - wearer.joint("head").unwrap_or(rig.joints[body::HEAD]);
            let point = |v: &Value| -> Option<Vec3> { Some(Vec3::new(v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32) + shift) };
            let springs = &part.meta["springs"];
            let scale = springs["scale"].as_f64().unwrap_or(1.0) as f32;
            for c in springs["chains"].as_array().into_iter().flatten() {
                let joints: Vec<Vec3> = c["joints"].as_array().into_iter().flatten().filter_map(point).collect();
                let number = |k: &str, or: f32| c[k].as_f64().map_or(or, |v| v as f32);
                let spring = swing::Spring { stiffness: number("stiffness", 1.0), gravity: number("gravity", 0.0) * scale, drag: number("drag", 0.4), radius: number("hit_radius", 0.01) };
                let name = c["name"].as_str().unwrap_or("chain");
                let mut bones = Vec::new();
                for (j, pair) in joints.windows(2).enumerate() {
                    bones.push(rig.extra.len());
                    let after = (j > 0).then(|| rig.extra.len() - 1);
                    let hang = if j == 0 {
                        let mut h = c.clone();
                        h["joints"] = Value::Null;
                        h["scale"] = json!(scale);
                        h
                    } else {
                        Value::Null
                    };
                    rig.extra.push(Extra { name: format!("J_Sec_Hair_{name}_{j}"), parent: body::HEAD, at: pair[0], end: pair[1], spring, after, off_body: true, hang });
                }
                chain_bones.push(bones);
            }
            if chain_bones.iter().any(|b| !b.is_empty()) {
                // Where the hair part had them against the hair, moved with the head as the
                // chains are, and hung from this body's bones from there.
                for c in springs["colliders"].as_array().into_iter().flatten() {
                    let name = c["bone"].as_str().unwrap_or("head");
                    let bone = bone_index(name);
                    let base = wearer.joint(name).unwrap_or(rig.joints[bone]) + shift - rig.joints[bone];
                    let v = |k: &str| Vec3::new(c[k][0].as_f64().unwrap_or(0.0) as f32, c[k][1].as_f64().unwrap_or(0.0) as f32, c[k][2].as_f64().unwrap_or(0.0) as f32);
                    let (a, b, r) = (base + v("offset"), base + v("tail"), c["radius"].as_f64().unwrap_or(0.05) as f32);
                    let n = ((a.distance(b) / (r * 0.8)).ceil() as usize).max(1);
                    for i in 0..=n {
                        rig.body_colliders.push(swing::Collider { bone, offset: a.lerp(b, i as f32 / n as f32), radius: r });
                    }
                }
            }
        }
        // A garment's hanging hem (coat tails, a skirt) on the chains the clothing part hangs it
        // from: bones of the model's own under the hips, swung off the legs, with the fitted
        // spring values of its garment. Without them the hem rode the thighs rigidly and ballooned
        // round a raised knee.
        // (garment number, angle round the hips, the joints' heights) per chain of `chain_bones`.
        let mut hems: Vec<(usize, f32, Vec<f32>)> = Vec::new();
        if kind == "clothing" {
            let hips = rig.joints[body::HIPS];
            let shift = hips - wearer.joint("hips").unwrap_or(hips);
            let point = |v: &Value| -> Option<Vec3> { Some(Vec3::new(v[0].as_f64()? as f32, v[1].as_f64()? as f32, v[2].as_f64()? as f32) + shift) };
            let fitted = |garment: usize| part.meta["spring_bones"]["groups"].as_array().into_iter().flatten().find(|g| g["garment"].as_u64() == Some(garment as u64)).cloned();
            for g in part.meta["garments"].as_array().into_iter().flatten() {
                let number = g["index"].as_u64().unwrap_or(0) as usize;
                let fit = fitted(number);
                for c in g["springs"].as_array().into_iter().flatten() {
                    let joints: Vec<Vec3> = c["joints"].as_array().into_iter().flatten().filter_map(point).collect();
                    if joints.len() < 2 {
                        continue;
                    }
                    let value = |k: &str, or: f32| fit.as_ref().and_then(|f| f[k].as_f64()).or_else(|| c[k].as_f64()).map_or(or, |v| v as f32);
                    let spring = swing::Spring { stiffness: value("stiffness", 0.6), gravity: value("gravity", 0.15), drag: value("drag", 0.4), radius: c["hit_radius"].as_f64().unwrap_or(0.022) as f32 };
                    let name = c["name"].as_str().unwrap_or("hem");
                    let mut bones = Vec::new();
                    for (j, pair) in joints.windows(2).enumerate() {
                        bones.push(rig.extra.len());
                        let after = (j > 0).then(|| rig.extra.len() - 1);
                        // Hung from the hips, as the hair hangs from the head: the part's own
                        // simulation runs it, the hem's neighbours tied as a lock's are.
                        let hang = if j == 0 {
                            json!({ "name": name, "group": format!("hem_{number}"), "stiffness": spring.stiffness, "drag": spring.drag, "gravity": spring.gravity, "hit_radius": spring.radius, "angle_limit_deg": 70.0, "inertia": 1.0, "falloff": 0.0, "scale": 1.0 })
                        } else {
                            Value::Null
                        };
                        rig.extra.push(Extra { name: format!("J_Sec_Cloth_{name}_{j}"), parent: body::HIPS, at: pair[0], end: pair[1], spring, after, off_body: false, hang });
                    }
                    let d = joints[0] - hips;
                    hems.push((number, d.x.atan2(-d.z), joints.iter().map(|p| p.y).collect()));
                    chain_bones.push(bones);
                }
            }
            if !hems.is_empty() && rig.colliders.is_empty() {
                rig.colliders = swing::leg_colliders(&rig.joints, &rig.surfaces[0]);
            }
        }
        // Each hair piece's vertices that follow a chain, by piece name: [vertex, chain, at, weight].
        let bound = |piece: &str| -> Vec<(usize, usize, f32, f32)> {
            part.meta["springs"]["vertices"][piece].as_array().into_iter().flatten().filter_map(|r| {
                Some((r[0].as_u64()? as usize, r[1].as_u64()? as usize, r[2].as_f64()? as f32, r[3].as_f64()? as f32))
            }).collect()
        };
        // A weapon's frame arrows (`show_frame`) are for its own sheet and model, never a character's.
        // Garments from the skin outward, so each is weighted after what it is worn over, ranked
        // as the fit check ranks them (trousers under a shirt worn loose, a coat over both).
        let garment_of = |piece: &str| -> i32 {
            match fit::role(&format!("{kind}_{name}_{piece}"), &fit::FitSpec::default()) {
                fit::Role::Cloth(rank) => rank,
                _ => i32::MAX,
            }
        };
        let mut pieces: Vec<_> = part.pieces.iter().filter(|p| !p.indices.is_empty() && !p.name.starts_with("frame_")).collect();
        if kind == "clothing" {
            pieces.sort_by_key(|p| garment_of(&p.name));
        }
        // This part's surfaces so far, by garment.
        let mut worn_under: Vec<(i32, usize)> = Vec::new();
        for piece in pieces {
            let (mut positions, mut normals, mut skin) = to_t_pose(piece, &wearer, &rig.joints);
            if kind == "clothing" && wearer.made.is_some() {
                let mine = garment_of(&piece.name);
                let under: Vec<&Surface> = std::iter::once(&rig.surfaces[0])
                    .chain(worn_under.iter().filter(|&&(g, _)| g < mine).map(|&(_, s)| &rig.surfaces[s]))
                    .collect();
                follow_skin(&under, &positions, &mut skin);
                for (w, &p) in skin.iter_mut().zip(&positions) {
                    *w = finger_weights(p, *w, &rig.joints);
                }
            }
            // A hem vertex below its chains' roots follows the two chains nearest in angle round
            // the hips, by height down them, fully from the second joint down.
            let garment: usize = piece.name.split('_').next().and_then(|n| n.parse().ok()).unwrap_or(0);
            let hem_rows = |positions: &[Vec3]| -> Vec<(usize, usize, f32, f32)> {
                let mine: Vec<usize> = (0..hems.len()).filter(|&k| hems[k].0 == garment).collect();
                if mine.len() < 2 {
                    return Vec::new();
                }
                let hips = rig.joints[body::HIPS];
                let mut rows = Vec::new();
                for (v, p) in positions.iter().enumerate() {
                    let (top, second) = (hems[mine[0]].2[0], hems[mine[0]].2[1]);
                    if p.y >= top {
                        continue;
                    }
                    let d = *p - hips;
                    let angle = d.x.atan2(-d.z);
                    let apart = |k: usize| {
                        let a = (angle - hems[k].1).rem_euclid(std::f32::consts::TAU);
                        a.min(std::f32::consts::TAU - a)
                    };
                    let mut near: Vec<(usize, f32)> = mine.iter().map(|&k| (k, apart(k))).collect();
                    near.sort_by(|a, b| a.1.total_cmp(&b.1));
                    let (a, b) = (near[0], near[1]);
                    let share_a = if a.1 + b.1 > 1e-6 { b.1 / (a.1 + b.1) } else { 1.0 };
                    let follow = smooth(top, second, p.y);
                    for (k, share) in [(a.0, share_a), (b.0, 1.0 - share_a)] {
                        let ys = &hems[k].2;
                        let seg = (0..ys.len() - 1).find(|&i| p.y >= ys[i + 1]).unwrap_or(ys.len() - 2);
                        let frac = ((ys[seg] - p.y) / (ys[seg] - ys[seg + 1]).max(1e-4)).clamp(0.0, 0.999);
                        rows.push((v, k, seg as f32 + frac, follow * share));
                    }
                }
                rows
            };
            let rows = match kind.as_str() {
                "hair" => bound(&piece.name),
                "clothing" => hem_rows(&positions),
                _ => Vec::new(),
            };
            if !chain_bones.is_empty() && !rows.is_empty() {
                // A vertex's shares in the joints it follows, the segment it lies along and, as
                // it nears the next one's start, that one too.
                let mut shares: BTreeMap<usize, Vec<(u8, f32)>> = BTreeMap::new();
                for (vertex, chain, at, weight) in rows {
                    let Some(bones) = chain_bones.get(chain).filter(|b| !b.is_empty()) else { continue };
                    let along = at.clamp(0.0, bones.len() as f32 - 1e-3);
                    let (k, f) = (along.floor() as usize, along.fract());
                    let next = bones.get(k + 1).copied();
                    let share = if next.is_some() { smooth(0.5, 1.0, f) * 0.5 } else { 0.0 };
                    let row = shares.entry(vertex).or_default();
                    row.push(((COUNT + bones[k]) as u8, weight.max(0.0) * (1.0 - share)));
                    if let Some(n) = next {
                        row.push(((COUNT + n) as u8, weight.max(0.0) * share));
                    }
                }
                for (vertex, mut row) in shares {
                    let Some(w) = skin.get_mut(vertex) else { continue };
                    let follow: f32 = row.iter().map(|e| e.1).sum();
                    if follow <= 1e-4 {
                        continue;
                    }
                    if follow > 1.0 {
                        row.iter_mut().for_each(|e| e.1 /= follow);
                    }
                    let keep = 1.0 - follow.min(1.0);
                    row.extend(w.iter().filter(|e| e.1 > 0.0).map(|&(b, x)| (b, x * keep)));
                    row.sort_by(|a, b| b.1.total_cmp(&a.1));
                    row.truncate(4);
                    let total: f32 = row.iter().map(|e| e.1).sum::<f32>().max(1e-6);
                    *w = std::array::from_fn(|i| row.get(i).map_or((0, 0.0), |&(b, x)| (b, x / total)));
                }
            }
            let worn = if piece.name.ends_with("_worn") { Some(0) } else if piece.name.ends_with("_worn2") { Some(1) } else { None };
            if let Some(u) = worn {
                positions.iter_mut().for_each(|p| *p += off_hip[u]);
            }
            if let Some(&extra) = worn.and_then(|u| hung.get(u)) {
                skin.iter_mut().for_each(|w| *w = [((COUNT + extra) as u8, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)]);
            }
            if kind == "weapon" && piece.bone == BONES.iter().position(|b| b.0 == "rightHand").unwrap_or(usize::MAX) {
                if let (Some(clip), Some(frame)) = (mount, part.meta.get("frame")) {
                    let direction = |key: &str| -> Option<Vec3> {
                        let a = frame.get(key)?.as_array()?;
                        Some(Vec3::new(a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32))
                    };
                    if let (Some(point), Some(edge), Some((mean, spread))) = (direction("point"), direction("edge"), hand_mount(&rig.joints, clip)) {
                        // Where the weapon's axes stand in the T-pose hand now, and where they should.
                        let hand = rig.joints[body::R_HAND];
                        let palm = wearer.joint("rightHand").unwrap_or(Vec3::ZERO);
                        let middle = wearer.joint("rightMiddleProximal").unwrap_or(palm + Vec3::new(0.0, -0.07, 0.0));
                        let t_middle = rig.joints[body::finger(1, 2, 0)];
                        let turn = Quat::from_rotation_arc((middle - palm).normalize_or(Vec3::NEG_Y), (t_middle - hand).normalize_or(Vec3::NEG_X));
                        let (now_point, now_edge) = (turn * point, turn * edge);
                        let (want, want_edge) = mount_axes(clip, mean);
                        let first = Quat::from_rotation_arc(now_point.normalize_or(Vec3::NEG_Z), want);
                        let rolled = (first * now_edge).normalize_or(Vec3::Y);
                        let roll = Quat::from_axis_angle(want, rolled.cross(want_edge).dot(want).atan2(rolled.dot(want_edge)));
                        let q = roll * first;
                        // About the palm's place in the T-pose hand.
                        let pivot = hand + turn * (palm.lerp(middle, 0.8) - palm);
                        for p in positions.iter_mut() {
                            *p = pivot + q * (*p - pivot);
                        }
                        for n in normals.iter_mut() {
                            *n = q * *n;
                        }
                        mount_notes.retain(|n| n["part"] != json!(name));
                        mount_notes.push(json!({ "part": name, "blade_spread_deg": spread, "blade_in_hand": want.to_array(), "edge_in_hand": want_edge.to_array(), "from_clip_grip": clip.grip.is_some() }));
                    }
                }
            }
            let at = rig.textures.len();
            rig.textures.push(("lit", Image::new(4, 4, piece.color)));
            rig.textures.push(("shade", Image::new(4, 4, piece.shade_color())));
            rig.materials.push(Material {
                name: "part",
                lit: at,
                shade: at + 1,
                outline_color: piece.color.map(|v| v / 4),
                outline_width: 0.0015,
                double_sided: true,
                outline_mask: None,
                surface: Look::default(),
            });
            let mut s = Surface { name: format!("{kind}_{name}_{}", piece.name), material: rig.materials.len() - 1, ..Surface::default() };
            for i in 0..positions.len() {
                s.push(positions[i], normals[i], Vec2::ZERO, skin[i]);
            }
            s.indices = piece.indices.clone();
            worn_under.push((garment_of(&piece.name), rig.surfaces.len()));
            rig.surfaces.push(s);
        }
        if let Some(stance) = part.meta.get("pose").filter(|_| kind == "shoes") {
            // How the figure stands in these shoes: the sheets draw it so.
            let number = |key: &str| stance.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0);
            worn_stance = json!({ "foot_deg": number("foot_rotate_x_deg"), "toes_deg": number("toes_rotate_x_deg"), "rise_m": number("hips_up_m") });
        }
        part_notes.push(json!({ "kind": kind, "name": name, "metrics": part.metrics }));
    }
    let tucked = tuck_under_cover(&mut rig);
    if let Some(h) = spec.height {
        rescale(&mut rig, h);
    }
    rig.notes = json!({
        "body_preset": spec.body,
        "skin_under_clothing": tucked,
        "head_scale": scale,
        "neck_widened_by": placement.neck,
        "parts": part_notes,
        "weapon_mount": mount_notes,
        "stance": worn_stance,
        "weapon_toml": parts.iter().find(|p| p.0 == "weapon").and_then(|p| p.2.meta["motion"]["weapon_toml"].as_str()),
        "swinging": rig.extra.iter().map(|e| json!({ "bone": e.name, "at": e.at.to_array(), "end": e.end.to_array(), "spring": e.spring.to_json() })).collect::<Vec<_>>(),
        "triangles": rig.surfaces.iter().map(|s| s.indices.len() / 3).sum::<usize>(),
    });
    let _ = NAMES;
    Ok(rig)
}

/// How far under the clothing over it the skin is kept, metres.
const TUCK: f32 = 0.003;
/// The most skin is drawn in: a safety net for small gaps, not a fit.
const TUCK_MAX: f32 = 0.006;

/// Parts are fitted to the body written here, but cloth lies over the skin within a few
/// millimetres and a seam may dip under it: there the skin is drawn back under the cloth, as
/// a game model's body is under its clothes. Only skin with cloth over it, or just under it,
/// moves, by at most `TUCK_MAX`. `TAMETSUME_COVER=none` leaves it as it is. What it did.
fn tuck_under_cover(rig: &mut Rig) -> Value {
    if std::env::var("TAMETSUME_COVER").ok().as_deref() == Some("none") {
        return json!({ "mode": "none" });
    }
    let mut tris = Vec::new();
    for s in rig.surfaces.iter().filter(|s| check::COVER_KINDS.iter().any(|k| s.name.starts_with(k))) {
        tris.extend(s.indices.chunks(3).map(|t| [s.positions[t[0] as usize], s.positions[t[1] as usize], s.positions[t[2] as usize]]));
    }
    if tris.is_empty() {
        return json!({ "mode": "tuck", "vertices": 0 });
    }
    let grid = check::ClothGrid::new(tris);
    let body = &mut rig.surfaces[0];
    let (mut moved, mut most, mut left) = (0usize, 0.0f32, 0usize);
    for (p, n) in body.positions.iter_mut().zip(&body.normals) {
        let n = n.normalize_or(Vec3::ZERO);
        if n == Vec3::ZERO {
            continue;
        }
        let hits = grid.hits(*p, n, -check::SHOW_REACH.0, check::SHOW_REACH.1);
        // The cloth just over the skin, or else the nearest under it (skin come through).
        // Not the far side of a thin limb: a finger's glove is over it as well as across it.
        let over = hits.iter().copied().filter(|&t| t > -check::SHOW_DEPTH).reduce(f32::min);
        let under = hits.iter().copied().filter(|&t| t <= -check::SHOW_DEPTH).reduce(f32::max);
        if let Some(cloth) = over.or(under) {
            let by = TUCK - cloth;
            if by > TUCK_MAX {
                left += 1;
            } else if by > 0.0 {
                *p -= n * by;
                moved += 1;
                most = most.max(by);
            }
        }
    }
    json!({ "mode": "tuck", "vertices": moved, "most_mm": most * 1000.0, "too_far_to_tuck": left })
}

/// The figure and what it wears scaled about the floor's centre to `height`. A weapon keeps
/// its size and only follows the bone that carries it.
fn rescale(rig: &mut Rig, height: f32) {
    let k = height / rig.height;
    let old = rig.joints;
    for j in rig.joints.iter_mut() {
        *j *= k;
    }
    for s in rig.surfaces.iter_mut() {
        if s.name.starts_with("weapon_") {
            for (p, b) in s.positions.iter_mut().zip(&s.joints) {
                let at = old[b[0] as usize];
                *p += at * (k - 1.0);
            }
        } else {
            for p in s.positions.iter_mut() {
                *p *= k;
            }
            for (_, offsets) in s.morphs.iter_mut() {
                for d in offsets.iter_mut() {
                    *d *= k;
                }
            }
        }
    }
    for m in rig.materials.iter_mut().filter(|m| m.name != "part") {
        m.outline_width *= k;
    }
    rig.height = height;
}

/// What `assemble` returns.
pub struct Built {
    pub report: Value,
    pub sheet: PathBuf,
    pub ok: bool,
}

/// Build from the text of an assembly file; `base` is where its relative names start.
/// Writes `<name>.glb` (native: helper bones, the clips baked in), `<name>.vrm`, `<name>.report.json`
/// and `<name>.sheet.png` into `out`. `clips` are `*.clip.json` files made by the motion tool on
/// the written model.
pub fn assemble_text(text: &str, base: &Path, out: &Path, clips: &[PathBuf]) -> Result<Built, String> {
    assemble_filmed(text, base, out, clips, false)
}

/// As `assemble_text`, and with `video` each clip played on the character as `<name>.<clip>.mp4`
/// beside the sheet (60 fps by the clip's own rate; needs `ffmpeg` on the path): the figure from
/// three quarters in front, followed at the hips, beside the game's high camera.
pub fn assemble_filmed(text: &str, base: &Path, out: &Path, clips: &[PathBuf], video: bool) -> Result<Built, String> {
    let start = std::time::Instant::now();
    let spec = parse_spec(text, base)?;
    let mut mount = None;
    if let Some(path) = clips.first() {
        mount = Some(pose::Clip::parse(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)?);
    }
    let rig = build_rig_mounted(&spec, Vec::new(), STEP, mount.as_ref())?;
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let file = |suffix: &str| out.join(format!("{}{suffix}", spec.name));
    let write = |p: &Path, b: &[u8]| std::fs::write(p, b).map_err(|e| format!("{}: {e}", p.display()));
    write(&file(".vrm"), &vrm::write(&rig)?)?;
    // The weapon she holds, as a `[weapon]` block for `tametsume --weapon`, so her motions are
    // compiled for its real length and handle.
    let weapon_toml = rig.notes["weapon_toml"].as_str().map(str::to_string);
    if let Some(block) = &weapon_toml {
        write(&file(".weapon.toml"), block.as_bytes())?;
    }
    let loaded = vrm::read(&file(".vrm"))?;
    let mut issues = check::at_rest(&loaded);
    let mut posed = Vec::new();
    let mut all_clips = Vec::new();
    for path in clips {
        let clip = pose::Clip::parse(&std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?)?;
        let found = check::posed(&loaded, &clip);
        posed.push(json!({ "clip": clip.name, "frames": clip.rotations.len(), "measures": found.measures }));
        issues.extend(found.issues);
        all_clips.push(clip);
    }
    // The native file: the model with its helper bones and every clip baked as an animation. The
    // pictures and the film are drawn from it; the checks judge the VRM, which a game may load too.
    write(&file(".glb"), &vrm::write_native(&rig, &all_clips)?)?;
    let native = vrm::read(&file(".glb"))?;
    // Every frame of every clip as pictures into that folder; with TAMETSUME_FILM_MARKS also
    // arrows for the way the blade's edge faces and the way it travels.
    if let Ok(dir) = std::env::var("TAMETSUME_FILM") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut n = 0;
        for clip in &all_clips {
            n += pose::film(&rig, &native, clip, &dir, n)?;
        }
    }
    let mut videos = Vec::new();
    if video {
        for clip in &all_clips {
            let path = file(&format!(".{}.mp4", clip.name));
            let frames = file(&format!(".{}-frames", clip.name));
            let _ = std::fs::remove_dir_all(&frames);
            std::fs::create_dir_all(&frames).map_err(|e| format!("{}: {e}", frames.display()))?;
            // Played as the game shows it: each hit held for its stop, the game camera shaken.
            pose::film_played(&rig, &native, clip, &frames)?;
            let made = std::process::Command::new("ffmpeg")
                .args(["-loglevel", "error", "-y", "-framerate", &format!("{}", clip.fps), "-i"])
                .arg(frames.join("%05d.png"))
                .args(["-c:v", "libx264", "-crf", "20", "-pix_fmt", "yuv420p"])
                .arg(&path)
                .status()
                .map_err(|e| format!("--video needs ffmpeg on the path: {e}"))?;
            let _ = std::fs::remove_dir_all(&frames);
            if !made.success() {
                return Err(format!("ffmpeg could not write {}", path.display()));
            }
            videos.push(path.display().to_string());
        }
    }
    let sheet = pose::sheet(&rig, &native, &all_clips)?;
    write(&file(".sheet.png"), &sheet.png()?)?;
    // Garments against the skin and each other, and the hands against them, frame by frame.
    let fit_spec = fit::FitSpec::default();
    let found = fit::judge(&native, &all_clips, &fit_spec);
    issues.extend(found.issues);
    let mut fit_sheet = None;
    if let Some(picture) = fit::sheet(&native, &all_clips, &found.shots, &fit_spec) {
        write(&file(".fit.png"), &picture.png()?)?;
        fit_sheet = Some(file(".fit.png").display().to_string());
    }
    let ok = issues.iter().all(|i| i.level != "error");
    let report = json!({
        "name": spec.name,
        "ok": ok,
        "issues": issues,
        "build": rig.notes,
        "rest": check::rest_measures(&loaded),
        "posed": posed,
        "fit": found.measures,
        "fit_sheet": fit_sheet,
        "model": file(".vrm").display().to_string(),
        "native": file(".glb").display().to_string(),
        "sheet": file(".sheet.png").display().to_string(),
        "videos": videos,
        "weapon": weapon_toml.is_some().then(|| file(".weapon.toml").display().to_string()),
        "ms": start.elapsed().as_millis() as u64,
    });
    write(&file(".report.json"), report.to_string().as_bytes())?;
    Ok(Built { report, sheet: file(".sheet.png"), ok })
}

/// Judge a model already written, any VRM 0.x with the motion tool's bones: at rest, and posed
/// by each clip. For a file from another tool, or one made before the weights changed.
pub fn check_model(path: &Path, clips: &[PathBuf]) -> Result<Value, String> {
    check_model_fit(path, clips, &fit::FitSpec::default(), None)
}

/// As `check_model`, the garments judged by `spec` (its layers and the contacts it allows), and
/// with `out` the close-ups of what was found written there as `<model>.fit.png`.
pub fn check_model_fit(path: &Path, clips: &[PathBuf], spec: &fit::FitSpec, out: Option<&Path>) -> Result<Value, String> {
    let loaded = vrm::read(path)?;
    let mut issues = check::at_rest(&loaded);
    let mut posed = Vec::new();
    let mut all = Vec::new();
    for file in clips {
        let clip = pose::Clip::parse(&std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?)?;
        let found = check::posed(&loaded, &clip);
        posed.push(json!({ "clip": clip.name, "frames": clip.rotations.len(), "measures": found.measures }));
        issues.extend(found.issues);
        all.push(clip);
    }
    let found = fit::judge(&loaded, &all, spec);
    issues.extend(found.issues);
    let mut fit_sheet = None;
    if let (Some(dir), Some(picture)) = (out, fit::sheet(&loaded, &all, &found.shots, spec)) {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("model");
        let file = dir.join(format!("{stem}.fit.png"));
        std::fs::write(&file, picture.png()?).map_err(|e| format!("{}: {e}", file.display()))?;
        fit_sheet = Some(file.display().to_string());
    }
    Ok(json!({ "model": path.display().to_string(), "ok": issues.iter().all(|i| i.level != "error"), "issues": issues, "rest": check::rest_measures(&loaded), "posed": posed, "fit": found.measures, "fit_sheet": fit_sheet }))
}

#[cfg(test)]
mod tests;
