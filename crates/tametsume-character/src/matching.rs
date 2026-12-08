//! Matching a character to a drawing the user brings.
//!
//! A reference file names the picture, the view and where the landmarks are in pixels; whoever
//! writes it (an agent that can see the picture) marks them, and `marks` draws them back for
//! checking. The same landmarks are known exactly on the 3D model, so nothing is detected: the
//! camera is solved from the marks, and what is left over is the difference, region by region.
//! There is deliberately no single score.

use crate::check::Change;
use crate::metrics::{self, Metric, Shot};
use crate::head::{self, Head};
use crate::mesh::{Image, Part};
use crate::paint::{Eye, brow_line, mouth_half};
use crate::registry::{Character, Kind, find, parse_color};
use crate::sliders::Warp;
use crate::render::{Renderer, View, camera};
use crate::{base, hair, model, nose, sheet};
use glam::{Vec2, Vec3, vec2, vec3};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Every landmark a reference file may mark: name, region, weight in the camera solve, meaning.
/// `l` and `r` are the left and right of the picture. In a side view only one eye shows, and
/// its names have no `_l` or `_r`.
pub const LANDMARKS: &[(&str, &str, f32, &str)] = &[
    ("chin", "outline", 2.0, "lowest point of the chin"),
    ("face_l", "outline", 0.6, "edge of the face at eye height, picture left (not the hair)"),
    ("face_r", "outline", 0.6, "edge of the face at eye height, picture right"),
    ("jaw_l", "outline", 0.8, "edge of the face at mouth height, picture left"),
    ("jaw_r", "outline", 0.8, "edge of the face at mouth height, picture right"),
    ("eye_l_outer", "eyes", 1.0, "outer corner of the picture-left eye"),
    ("eye_l_inner", "eyes", 1.0, "inner corner of the picture-left eye"),
    ("eye_l_top", "eyes", 1.0, "top of the upper lash of the picture-left eye"),
    ("eye_l_bottom", "eyes", 1.0, "lower edge of the picture-left eye"),
    ("eye_r_outer", "eyes", 1.0, "outer corner of the picture-right eye"),
    ("eye_r_inner", "eyes", 1.0, "inner corner of the picture-right eye"),
    ("eye_r_top", "eyes", 1.0, "top of the upper lash of the picture-right eye"),
    ("eye_r_bottom", "eyes", 1.0, "lower edge of the picture-right eye"),
    ("iris_l", "eyes", 0.5, "centre of the picture-left iris"),
    ("iris_r", "eyes", 0.5, "centre of the picture-right iris"),
    ("eye_outer", "eyes", 1.0, "side view: outer corner of the eye"),
    ("eye_inner", "eyes", 1.0, "side view: front corner of the eye, nearest the nose"),
    ("eye_top", "eyes", 1.0, "side view: top of the upper lash"),
    ("eye_bottom", "eyes", 1.0, "side view: lower edge of the eye"),
    ("iris", "eyes", 0.5, "side view: centre of the iris"),
    ("far_eye", "eyes", 0.0, "both eyes show (white or iris; a lone lash tip does not count): label the picture `quarter`, not `side`. In a side file this mark says the view is not a profile"),
    ("brow_l_inner", "brows", 0.4, "inner end of the picture-left brow"),
    ("brow_l_outer", "brows", 0.4, "outer end of the picture-left brow"),
    ("brow_r_inner", "brows", 0.4, "inner end of the picture-right brow"),
    ("brow_r_outer", "brows", 0.4, "outer end of the picture-right brow"),
    ("brow_inner", "brows", 0.4, "side view: front end of the brow"),
    ("brow_outer", "brows", 0.4, "side view: rear end of the brow"),
    ("nose", "nose_mouth", 1.5, "tip of the nose (does not steer the camera, so that its depth can be read)"),
    ("nose_root", "nose_mouth", 0.0, "midline between the eyes where the nose bridge starts; in a side view, on the profile"),
    ("mouth", "nose_mouth", 1.2, "middle of the mouth line"),
    ("mouth_l", "nose_mouth", 0.5, "picture-left corner of the mouth"),
    ("mouth_r", "nose_mouth", 0.5, "picture-right corner of the mouth"),
    ("hair_top", "hair", 0.0, "highest point of the hair"),
    ("hair_l", "hair", 0.0, "leftmost point of the hair in the picture, above the chin"),
    ("hair_r", "hair", 0.0, "rightmost point of the hair in the picture, above the chin"),
    ("hair_bottom", "hair", 0.0, "lowest tip of the hair"),
];

/// Polylines a reference file may trace.
pub const LINES: &[(&str, &str)] = &[
    ("outline", "front or quarter: the jaw line, from beside one eye down through the chin and up to the other"),
    ("profile", "side: the front edge of the face from the forehead down over nose and lips to the chin"),
    ("bridge", "the drawn line of the nose bridge, from between the eyes to the tip"),
    ("nose_shadow", "the outline of the shadow wedge beside the nose, if one is drawn"),
];

const REGIONS: [&str; 5] = ["outline", "eyes", "brows", "nose_mouth", "hair"];

/// Parameters `fit` may move. Everything else (hair cut, pupil shape, colours it cannot
/// sample) is the caller's choice.
const FITTED: &[&str] = &[
    "nose.ridge",
    "face.profile_depth",
    "face.width",
    "face.jaw_width",
    "face.chin_length",
    "face.chin_point",
    "eyes.line",
    "eyes.width",
    "eyes.aspect",
    "eyes.spacing",
    "eyes.tilt_deg",
    "eyes.iris.size",
    "brows.height",
    "brows.spacing",
    "brows.angle_deg",
    "brows.length",
    "nose.height",
    "mouth.height",
    "mouth.width",
    "mouth.corner",
    "hair.volume",
    "hair.back.length",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kindview {
    Front,
    Quarter,
    Side,
}

#[derive(Clone)]
pub struct Reference {
    pub name: String,
    pub image: PathBuf,
    pub view: Kindview,
    /// +1 when the nose points to the left of the picture (the character's left side shows).
    pub facing: f32,
    pub points: BTreeMap<&'static str, Vec2>,
    pub lines: BTreeMap<&'static str, Vec<Vec2>>,
    /// Landmarks the picture does not show: `name = "hidden"`.
    pub hidden: Vec<&'static str>,
    /// Why a side picture cannot support profile measures, when it cannot.
    pub no_profile: Option<String>,
    pub warnings: Vec<String>,
}

fn pair(value: &toml::Value) -> Option<Vec2> {
    let a = value.as_array().filter(|a| a.len() == 2)?;
    let n = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)).map(|v| v as f32);
    let p = vec2(n(&a[0])?, n(&a[1])?);
    (p.is_finite() && p.abs().max_element() < 20000.0).then_some(p)
}

impl Reference {
    pub fn parse(text: &str, directory: &Path, name: &str) -> Result<Reference, String> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
        if let Some(key) = table.keys().find(|k| !["image", "view", "facing", "points", "lines"].contains(&k.as_str())) {
            return Err(format!("unknown key `{key}`; a reference has image, view, facing, [points] and [lines]"));
        }
        let word = |key: &str| table.get(key).and_then(|v| v.as_str());
        let image = directory.join(word("image").ok_or("a reference needs `image = \"picture.png\"`")?);
        let view = match word("view") {
            Some("front") => Kindview::Front,
            Some("quarter") => Kindview::Quarter,
            Some("side") => Kindview::Side,
            _ => return Err("`view` must be front, quarter or side".into()),
        };
        let facing = match (word("facing"), view) {
            (Some("left"), _) => 1.0,
            (Some("right"), _) => -1.0,
            (None, Kindview::Front) => 1.0,
            _ => return Err("`facing` must be left or right: where the nose points in the picture".into()),
        };
        let mut points = BTreeMap::new();
        let mut hidden = Vec::new();
        for (key, value) in table.get("points").and_then(|v| v.as_table()).ok_or("a reference needs [points]")? {
            let Some((known, ..)) = LANDMARKS.iter().find(|l| l.0 == key) else {
                let names: Vec<&str> = LANDMARKS.iter().map(|l| l.0).collect();
                return Err(format!("unknown landmark `{key}`; known: {}", names.join(", ")));
            };
            let two_sided = ["_l", "_r"].iter().any(|s| known.ends_with(s) || known.contains(&format!("{s}_")));
            let one_sided = ["eye_outer", "eye_inner", "eye_top", "eye_bottom", "iris", "brow_inner", "brow_outer", "far_eye"].contains(known);
            if view == Kindview::Side && two_sided && !known.starts_with("hair") {
                return Err(format!("`{key}` is for front and quarter views; in a side view use the names without _l or _r"));
            }
            if view != Kindview::Side && one_sided {
                return Err(format!("`{key}` is for side views; here use the `_l` or `_r` names"));
            }
            if value.as_str() == Some("hidden") {
                hidden.push(*known);
                continue;
            }
            points.insert(*known, pair(value).ok_or_else(|| format!("`{key}` must be [x, y] in pixels, or \"hidden\""))?);
        }
        let mut lines = BTreeMap::new();
        for (key, value) in table.get("lines").and_then(|v| v.as_table()).into_iter().flatten() {
            let Some((known, _)) = LINES.iter().find(|l| l.0 == key) else {
                return Err(format!("unknown line `{key}`; known: outline, profile, bridge, nose_shadow"));
            };
            let list: Option<Vec<Vec2>> = value.as_array().and_then(|a| a.iter().map(pair).collect());
            let list = list.filter(|l| (2..=200).contains(&l.len()));
            lines.insert(*known, list.ok_or_else(|| format!("`{key}` must be [[x, y], ...] with 2 to 200 points"))?);
        }
        let reference = Reference { name: name.to_string(), image, view, facing, points, lines, hidden, no_profile: None, warnings: Vec::new() };
        if !reference.points.contains_key("chin") || reference.eye_centre().is_none() || reference.points.len() < 5 {
            return Err("mark at least `chin`, one eye (its corners, top and bottom) and five points in all".into());
        }
        if reference.span() < 8.0 {
            return Err("the eye and the chin are almost on the same pixel".into());
        }
        Ok(reference)
    }

    pub fn load(path: &Path) -> Result<Reference, String> {
        let fail = |e: String| format!("{}: {e}", path.display());
        let text = std::fs::read_to_string(path).map_err(|e| fail(e.to_string()))?;
        let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("reference");
        let name = name.strip_suffix(".ref").unwrap_or(name);
        Reference::parse(&text, path.parent().unwrap_or(Path::new(".")), name).map_err(fail)
    }

    pub(crate) fn eye_centre(&self) -> Option<Vec2> {
        eye_centre(|name| self.points.get(name).copied())
    }

    /// Look at the picture before believing a side view: unless it shows a true profile, the
    /// nose and the profile line are taken out, and everything that needs them is skipped.
    pub fn judge(&mut self, art: &Image) {
        if self.view != Kindview::Side {
            return;
        }
        match profile_evidence(self, art) {
            Ok(warning) => self.warnings.extend(warning),
            Err(why) => {
                self.points.remove("nose");
                self.points.remove("nose_root");
                self.lines.remove("profile");
                self.lines.remove("bridge");
                self.no_profile = Some(format!("cannot be judged from this art: {why}"));
            }
        }
    }

    /// The unit `E`: eye centre to chin, in pixels.
    pub fn span(&self) -> f32 {
        self.eye_centre().map_or(0.0, |e| e.distance(self.points["chin"]))
    }
}

/// How far the nose must stand out of the outline above and below it, as a share of E.
const BUMP: f32 = 0.03;

/// Whether a side picture really is a profile: no far eye, and a nose that stands out against
/// the background with the outline falling back above and below it. This is a test of what the
/// marks claim, not a landmark detector.
fn profile_evidence(reference: &Reference, art: &Image) -> Result<Option<String>, String> {
    if reference.points.contains_key("far_eye") {
        return Err("both eyes show, so this is not a side view: label it `view = \"quarter\"`".into());
    }
    let e = reference.span();
    let (chin, eye) = (reference.points["chin"], reference.eye_centre().unwrap_or(Vec2::ZERO));
    // Forward in the picture: where the nose points.
    let forward = -reference.facing;
    // The front edge of the face by picture row. Hair often hangs past the nose bridge, so
    // the edge is that of the skin, flooded from the cheek, not of the whole silhouette.
    let background = foreground(art).ok();
    let (width, height) = (art.width, art.height);
    let seed = eye.lerp(chin, 0.5);
    let inside = |x: f32, y: f32| x >= 0.0 && y >= 0.0 && (x as usize) < width && (y as usize) < height;
    if !inside(seed.x, seed.y) {
        return Err("the eye and chin marks are outside the picture".into());
    }
    let skin = art.get(seed.x as usize, seed.y as usize);
    let mut front: Vec<Option<f32>> = vec![None; height];
    let mut seen = vec![false; width * height];
    let mut stack = vec![(seed.x as usize, seed.y as usize)];
    while let Some((x, y)) = stack.pop() {
        let i = y * width + x;
        if seen[i] || distance(art.get(x, y), skin) >= 18 || seed.distance(vec2(x as f32, y as f32)) > 1.3 * e {
            continue;
        }
        seen[i] = true;
        let u = x as f32 * forward;
        front[y] = Some(front[y].map_or(u, |f: f32| f.max(u)));
        let near = [(x > 0).then(|| (x - 1, y)), (x + 1 < width).then(|| (x + 1, y)), (y > 0).then(|| (x, y - 1)), (y + 1 < height).then(|| (x, y + 1))];
        stack.extend(near.into_iter().flatten());
    }
    let edge = |y: f32| (y >= 0.0 && (y as usize) < height).then(|| front[y as usize]).flatten();
    // Rows from a little above the eye to the chin.
    let top = eye.y - 0.1 * e;
    let rows: Vec<(f32, Option<f32>)> = (0..)
        .map(|i| top + i as f32)
        .take_while(|y| *y <= chin.y)
        .map(|y| (y, edge(y)))
        .collect();
    let lowest = |from: f32, to: f32| rows.iter().filter(|r| r.0 >= from && r.0 <= to).filter_map(|r| r.1).fold(f32::MAX, f32::min);
    let highest = |from: f32, to: f32| rows.iter().filter(|r| r.0 >= from && r.0 <= to).filter_map(|r| r.1).fold(f32::MIN, f32::max);
    let mut best: Option<(f32, f32, f32)> = None;
    for &(y, u) in &rows {
        let Some(u) = u else { continue };
        if y < eye.y + 0.2 * e || y > eye.y + 0.75 * e || u < highest(y - 0.07 * e, y + 0.07 * e) {
            continue;
        }
        let bump = (u - lowest(y - 0.3 * e, y)).min(u - lowest(y, y + 0.2 * e));
        if bump >= BUMP * e && best.is_none_or(|b| bump > b.0) {
            best = Some((bump, u * forward, y));
        }
    }
    let Some((_, x, y)) = best else {
        return Err("the outline in front of the face has no nose standing out with the line falling back above and below it".into());
    };
    // And it must stand against the background, not lie inside the far cheek or the hair.
    if let Some(mask) = &background {
        let open = (1..=(0.1 * e) as usize).any(|step| {
            let at = x + forward * step as f32;
            inside(at, y) && !mask[y as usize * width + at as usize]
        });
        if !open {
            return Err("the nose does not stand out against the background".into());
        }
    }
    Ok(reference.points.get("nose").filter(|n| n.distance(vec2(x, y)) > 0.12 * e).map(|n| {
        format!("`nose` = [{:.0}, {:.0}] is away from the bump the picture shows near [{x:.0}, {y:.0}]; check the mark", n.x, n.y)
    }))
}

/// The mean of whatever eye corners and lids are there.
fn eye_centre(get: impl Fn(&str) -> Option<Vec2>) -> Option<Vec2> {
    let names = ["eye_l_outer", "eye_l_inner", "eye_r_outer", "eye_r_inner", "eye_outer", "eye_inner"];
    let found: Vec<Vec2> = names.iter().filter_map(|n| get(n)).collect();
    let lids = ["eye_l_top", "eye_l_bottom", "eye_r_top", "eye_r_bottom", "eye_top", "eye_bottom"];
    let lids: Vec<Vec2> = lids.iter().filter_map(|n| get(n)).collect();
    let all = if lids.is_empty() { &found } else { &lids };
    (!all.is_empty()).then(|| all.iter().sum::<Vec2>() / all.len() as f32)
}

/// Where the landmarks are on the model, before any camera.
pub struct Anchors {
    pub(crate) points: Vec<(&'static str, Vec3)>,
    /// Cross-sections of the head from chin to forehead, for outlines.
    pub(crate) rings: Vec<Vec<Vec3>>,
    pub(crate) ring_h: Vec<f32>,
    pub(crate) eye_y: f32,
    pub(crate) mouth_y: f32,
    pub(crate) hair: Vec<Vec3>,
}

impl Anchors {
    pub(crate) fn point(&self, name: &str) -> Option<Vec3> {
        self.points.iter().find(|p| p.0 == name).map(|p| p.1)
    }
}

/// The point of the face that the painted texture puts at `(x, y)`.
fn on_face(head: &Head, p: Vec2) -> Vec3 {
    let h = head.ring_of(p.y);
    let (mut low, mut high) = (0.0f32, std::f32::consts::FRAC_PI_2);
    for _ in 0..18 {
        let mid = (low + high) / 2.0;
        if head.surface(mid, h).x < p.x.abs() { low = mid } else { high = mid }
    }
    let at = head.surface(low, h);
    vec3(p.x, p.y, at.z)
}

pub fn anchors(c: &Character, view: Kindview, facing: f32) -> Anchors {
    if c.base.is_some() {
        return base::anchors(c, view, facing);
    }
    let head = Head::new(c);
    let layout = head.layout();
    let mut points = Vec::new();
    let eye_names: [[&'static str; 5]; 3] = [
        ["eye_l_outer", "eye_l_inner", "eye_l_top", "eye_l_bottom", "iris_l"],
        ["eye_r_outer", "eye_r_inner", "eye_r_top", "eye_r_bottom", "iris_r"],
        ["eye_outer", "eye_inner", "eye_top", "eye_bottom", "iris"],
    ];
    let brow_names = [["brow_l_inner", "brow_l_outer"], ["brow_r_inner", "brow_r_outer"], ["brow_inner", "brow_outer"]];
    // The picture's left shows the character's right.
    let sides: &[(usize, f32)] = if view == Kindview::Side { &[(2, 0.0)] } else { &[(0, -1.0), (1, 1.0)] };
    for &(slot, side) in sides {
        let side = if side == 0.0 { facing } else { side };
        let eye = Eye::new(c, &layout, side);
        let most = |key: fn(Vec2, f32) -> f32| {
            eye.opening.iter().copied().max_by(|a, b| key(*a, side).total_cmp(&key(*b, side))).unwrap_or(eye.centre)
        };
        let top = most(|p, _| p.y) + vec2(0.0, eye.lash_width(c) * 0.9);
        let values = [most(|p, s| p.x * s), most(|p, s| -p.x * s), top, most(|p, _| -p.y), eye.iris_centre];
        for (name, value) in eye_names[slot].into_iter().zip(values) {
            points.push((name, on_face(&head, value)));
        }
        let brow = brow_line(c, &layout, side);
        points.push((brow_names[slot][0], on_face(&head, brow[0])));
        points.push((brow_names[slot][1], on_face(&head, brow[brow.len() - 1])));
    }
    let furthest = |from: f32, to: f32| {
        (0..=40)
            .map(|i| head.surface(0.0, head.ring_of(from + (to - from) * i as f32 / 40.0)))
            .max_by(|a, b| a.z.total_cmp(&b.z))
            .unwrap_or(Vec3::ZERO)
    };
    points.push(("nose", furthest(layout.mouth_y + 0.04, layout.eye_y - 0.05)));
    let half = mouth_half(c);
    let corner = c.num("mouth.corner") * 0.015 + c.channel("mouth.corner");
    points.push(("mouth", on_face(&head, vec2(0.0, layout.mouth_y))));
    points.push(("nose_root", head.surface(0.0, head.ring_of(layout.eye_y))));
    points.push(("mouth_l", on_face(&head, vec2(-half, layout.mouth_y + corner))));
    points.push(("mouth_r", on_face(&head, vec2(half, layout.mouth_y + corner))));
    points.push(("chin", vec3(0.0, layout.chin_y, head.surface(0.0, 0.012).z)));

    let ring_h: Vec<f32> = (0..44).map(|i| 0.004 + 0.74 * (i as f32 / 43.0).powf(1.4)).collect();
    let rings: Vec<Vec<Vec3>> = ring_h
        .iter()
        .map(|&h| (0..=96).map(|k| head.surface((k as f32 / 48.0 - 1.0) * std::f32::consts::PI, h)).collect())
        .collect();
    let hair: Vec<Vec3> = hair::build(c, &head).into_iter().flat_map(|g| g.mesh.positions).collect();
    // Everything above is on the head as written; the sliders move it.
    let warp = Warp::new(c);
    for point in &mut points {
        point.1 = warp.point(Part::Face, point.1);
    }
    let rings = rings.into_iter().map(|r: Vec<Vec3>| r.into_iter().map(|p| warp.point(Part::Face, p)).collect()).collect();
    let hair = hair.into_iter().map(|p| warp.point(Part::Hair, p)).collect();
    Anchors { points, rings, ring_h, eye_y: layout.eye_y, mouth_y: layout.mouth_y, hair }
}

/// Turn, tilt, and the similarity from the camera plane to the picture.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    /// A complex number: size in pixels per head height, turned by the head's roll.
    pub turn: Vec2,
    pub offset: Vec2,
}

const PIVOT: Vec3 = vec3(0.0, 0.41, 0.0);
/// The renderer's camera distance.
const DISTANCE: f32 = 8.0;

fn times(a: Vec2, b: Vec2) -> Vec2 {
    vec2(a.x * b.x - a.y * b.y, a.x * b.y + a.y * b.x)
}

fn flat(rotation: glam::Mat3, p: Vec3) -> Vec2 {
    let q = rotation * (p - PIVOT);
    let k = DISTANCE / (DISTANCE - q.z);
    vec2(q.x * k, -q.y * k)
}

impl Camera {
    pub fn project(&self, p: Vec3) -> Vec2 {
        times(self.turn, flat(camera(self.yaw, self.pitch), p)) + self.offset
    }

    pub fn scale(&self) -> f32 {
        self.turn.length()
    }

    pub fn roll_deg(&self) -> f32 {
        self.turn.y.atan2(self.turn.x).to_degrees()
    }
}

/// Everything on the model, projected.
pub struct Projected {
    pub camera: Camera,
    pub points: BTreeMap<&'static str, Vec2>,
    /// The face's edge, picture left from forehead to chin and then right from chin up.
    pub contour: Vec<Vec2>,
}

/// Distance from `p` to a polyline.
fn to_line(p: Vec2, line: &[Vec2]) -> f32 {
    line.windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let t = ((p - w[0]).dot(d) / d.length_squared().max(1e-9)).clamp(0.0, 1.0);
            p.distance(w[0] + d * t)
        })
        .fold(f32::MAX, f32::min)
}

/// Project with a given turn and tilt, fitting size, roll and position to the marks.
fn place(anchors: &Anchors, reference: &Reference, yaw: f32, pitch: f32) -> Projected {
    let rotation = camera(yaw, pitch);
    let plane: BTreeMap<&str, Vec2> = anchors.points.iter().map(|(n, p)| (*n, flat(rotation, *p))).collect();
    // The two edges of every cross-section, in the unrolled camera plane.
    let edges: Vec<(Vec2, Vec2)> = anchors
        .rings
        .iter()
        .map(|ring| {
            ring.iter().map(|p| flat(rotation, *p)).fold((vec2(f32::MAX, 0.0), vec2(f32::MIN, 0.0)), |(low, high), p| {
                (if p.x < low.x { p } else { low }, if p.x > high.x { p } else { high })
            })
        })
        .collect();
    // The edge of the face at a height on the head.
    let edge_at = |y: f32, left: bool| {
        let h = anchors.ring_h.iter().zip(&anchors.rings).position(|(_, r)| r[0].y >= y).unwrap_or(anchors.ring_h.len() - 1);
        let h = h.max(1);
        let (a, b) = (anchors.rings[h - 1][0].y, anchors.rings[h][0].y);
        let t = ((y - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
        let pick = |i: usize| if left { edges[i].0 } else { edges[i].1 };
        pick(h - 1).lerp(pick(h), t)
    };
    let mut plane = plane;
    plane.insert("face_l", edge_at(anchors.eye_y, true));
    plane.insert("face_r", edge_at(anchors.eye_y, false));
    plane.insert("jaw_l", edge_at(anchors.mouth_y, true));
    plane.insert("jaw_r", edge_at(anchors.mouth_y, false));

    // Least squares similarity from the camera plane to the picture.
    let pairs: Vec<(Vec2, Vec2, f32)> = LANDMARKS
        .iter()
        .filter(|l| l.2 > 0.0 && l.0 != "nose")
        .filter_map(|l| Some((*plane.get(l.0)?, *reference.points.get(l.0)?, l.2)))
        .collect();
    let total: f32 = pairs.iter().map(|p| p.2).sum::<f32>().max(1e-6);
    let from = pairs.iter().map(|p| p.0 * p.2).sum::<Vec2>() / total;
    let to = pairs.iter().map(|p| p.1 * p.2).sum::<Vec2>() / total;
    let (mut sum, mut square) = (Vec2::ZERO, 0.0);
    for (p, q, w) in &pairs {
        let (p, q) = (*p - from, *q - to);
        sum += times(vec2(p.x, -p.y), q) * *w;
        square += p.length_squared() * w;
    }
    let angle = sum.y.atan2(sum.x).clamp(-0.45, 0.45);
    let unit = Vec2::from_angle(angle);
    let turn = unit * (sum.dot(unit) / square.max(1e-9)).max(1.0);
    let offset = to - times(turn, from);
    let put = |p: Vec2| times(turn, p) + offset;

    let points = plane.iter().map(|(n, p)| (*LANDMARKS.iter().find(|l| l.0 == *n).map(|l| &l.0).expect("known"), put(*p))).collect();
    let mut contour: Vec<Vec2> = edges.iter().rev().map(|e| put(e.0)).collect();
    contour.extend(edges.iter().map(|e| put(e.1)));
    let mut out = Projected { camera: Camera { yaw, pitch, turn, offset }, points, contour };
    if !anchors.hair.is_empty() {
        let chin = out.points["chin"];
        let up = (to - chin).normalize_or(-Vec2::Y);
        let right = vec2(-up.y, up.x);
        let mut best: [Option<(f32, Vec2)>; 4] = [None; 4];
        for p in &anchors.hair {
            let q = put(flat(rotation, *p));
            let above = (q - chin).dot(up);
            let across = (q - chin).dot(right);
            let keys = [Some(above), (above > 0.0).then_some(-across), (above > 0.0).then_some(across), Some(-above)];
            for (slot, key) in best.iter_mut().zip(keys) {
                if let Some(key) = key
                    && slot.is_none_or(|(k, _)| key > k)
                {
                    *slot = Some((key, q));
                }
            }
        }
        for (name, found) in ["hair_top", "hair_l", "hair_r", "hair_bottom"].into_iter().zip(best) {
            if let Some((_, q)) = found {
                out.points.insert(name, q);
            }
        }
    }
    out
}

/// The traced line of a reference and the part of the model's contour it should lie on.
fn traced(reference: &Reference) -> Option<&[Vec2]> {
    let name = if reference.view == Kindview::Side { "profile" } else { "outline" };
    reference.lines.get(name).map(Vec::as_slice)
}

/// How badly a placement fits the marks that steer the camera, in units of E squared.
fn misfit(placed: &Projected, reference: &Reference, with_nose: bool) -> f32 {
    let e = reference.span();
    let mut sum = 0.0;
    for (name, _, weight, _) in LANDMARKS {
        if *name == "nose" && !with_nose {
            continue;
        }
        if let (Some(a), Some(b)) = (placed.points.get(name), reference.points.get(name)) {
            // Hair does not steer the camera but does count when fitting parameters.
            let weight = if name.starts_with("hair") { 0.15 } else { *weight };
            sum += weight * a.distance_squared(*b) / (e * e);
        }
    }
    if let Some(line) = traced(reference) {
        let each: f32 = line.iter().map(|p| to_line(*p, &placed.contour).powi(2)).sum();
        sum += 5.0 * each / line.len() as f32 / (e * e);
    }
    // A drawing cannot pin the tilt down well; do not let it explain proportions away.
    sum + 0.02 * (placed.camera.pitch / 15.0).powi(2)
}

/// Find the turn and tilt of the camera.
pub fn solve(anchors: &Anchors, reference: &Reference) -> Projected {
    let f = reference.facing;
    let (start, low, high) = match reference.view {
        Kindview::Front => (0.0, -18.0, 18.0),
        Kindview::Quarter if f > 0.0 => (40.0, 15.0, 70.0),
        Kindview::Quarter => (-40.0, -70.0, -15.0),
        Kindview::Side if reference.no_profile.is_some() && f > 0.0 => (65.0, 40.0, 80.0),
        Kindview::Side if reference.no_profile.is_some() => (-65.0, -80.0, -40.0),
        Kindview::Side if f > 0.0 => (90.0, 75.0, 100.0),
        Kindview::Side => (-90.0, -100.0, -75.0),
    };
    // The camera is steered by the face; leaving the hair out makes this search quick.
    let bare = Anchors { hair: Vec::new(), points: anchors.points.clone(), rings: anchors.rings.clone(), ring_h: anchors.ring_h.clone(), ..*anchors };
    let score = |yaw: f32, pitch: f32| misfit(&place(&bare, reference, yaw, pitch), reference, false);
    let (mut yaw, mut pitch) = (start, 0.0f32);
    let mut best = score(yaw, pitch);
    let mut step = 12.0f32;
    while step > 0.7 {
        let mut moved = false;
        for (dy, dp) in [(step, 0.0), (-step, 0.0), (0.0, step), (0.0, -step)] {
            let (y, p) = ((yaw + dy).clamp(low, high), (pitch + dp).clamp(-15.0, 15.0));
            let s = score(y, p);
            if s < best - 1e-7 {
                (yaw, pitch, best, moved) = (y, p, s, true);
            }
        }
        if !moved {
            step /= 2.0;
        }
    }
    place(anchors, reference, yaw, pitch)
}

// ---- Measures -------------------------------------------------------------------------------

/// A shape measured the same way on the marks and on the projected model.
struct Measure {
    name: &'static str,
    param: &'static str,
    value: f32,
}

fn measures(points: &BTreeMap<&'static str, Vec2>) -> Vec<Measure> {
    let get = |n: &str| points.get(n).copied();
    let mut out = Vec::new();
    let (Some(chin), Some(eye)) = (get("chin"), eye_centre(get)) else { return out };
    let e = eye.distance(chin).max(1.0);
    // Measure along the head's own axes, so roll does not count.
    let up = (eye - chin) / e;
    let right = vec2(-up.y, up.x);
    let across = |a: Vec2, b: Vec2| (b - a).dot(right) / e;
    let below = |p: Vec2| (eye - p).dot(up) / e;
    let mut add = |name, param, value: Option<f32>| {
        if let Some(value) = value.filter(|v| v.is_finite()) {
            out.push(Measure { name, param, value });
        }
    };
    let both = |f: &dyn Fn(&str) -> Option<f32>| {
        let found: Vec<f32> = ["eye_l_", "eye_r_", "eye_"].iter().filter_map(|side| f(side)).collect();
        (!found.is_empty()).then(|| found.iter().sum::<f32>() / found.len() as f32)
    };
    let part = |side: &str, name: &str| get(&format!("{side}{name}"));
    let width = both(&|s| Some(part(s, "outer")?.distance(part(s, "inner")?) / e));
    let height = both(&|s| Some((part(s, "bottom")? - part(s, "top")?).dot(-up).abs() / e));
    let tilt = both(&|s| {
        let d = part(s, "outer")? - part(s, "inner")?;
        Some(d.dot(up).atan2(d.dot(right).abs()).to_degrees())
    });
    let span = |a: &str, b: &str| Some(across(get(a)?, get(b)?).abs());
    let face = span("face_l", "face_r");
    add("face_width_at_eyes", "face.width", face);
    add("jaw_width_over_face", "face.jaw_width", span("jaw_l", "jaw_r").zip(face).map(|(j, f)| j / f));
    add("eye_width", "eyes.width", width);
    add("eye_height_over_width", "eyes.aspect", height.zip(width).map(|(h, w)| h / w));
    add("eye_gap_over_width", "eyes.spacing", span("eye_l_inner", "eye_r_inner").zip(width).map(|(g, w)| g / w));
    add("eye_tilt_deg", "eyes.tilt_deg", tilt);
    add("nose_below_eyes", "eyes.line", get("nose").map(below));
    add("mouth_below_eyes", "mouth.height", get("mouth").map(below));
    add("mouth_width", "mouth.width", span("mouth_l", "mouth_r"));
    let brows: Vec<(Vec2, Vec2)> = ["brow_l_", "brow_r_", "brow_"]
        .iter()
        .filter_map(|s| Some((get(&format!("{s}inner"))?, get(&format!("{s}outer"))?)))
        .collect();
    let mean = |f: &dyn Fn(&(Vec2, Vec2)) -> f32| (!brows.is_empty()).then(|| brows.iter().map(f).sum::<f32>() / brows.len() as f32);
    add("brow_above_eyes", "brows.height", mean(&|(a, b)| -below((*a + *b) / 2.0)));
    add("brow_angle_deg", "brows.angle_deg", mean(&|(a, b)| (*b - *a).dot(up).atan2((*b - *a).dot(right).abs()).to_degrees()));
    add("hair_above_eyes", "hair.volume", get("hair_top").map(|p| -below(p)));
    add("hair_width", "hair.volume", span("hair_l", "hair_r"));
    add("hair_bottom_below_eyes", "hair.back.length", get("hair_bottom").map(below));
    out
}

/// The parameter of a base character that does what `param` does for a generated one.
fn on_base(param: &str) -> Option<&'static str> {
    Some(match param {
        "face.jaw_width" => "base.jaw_width",
        "eyes.width" => "base.eye_size",
        "eyes.aspect" => "base.eye_open",
        "eyes.spacing" => "base.eye_spacing",
        "eyes.line" => "base.eye_height",
        "face.chin_length" => "base.chin_length",
        "hair.volume" => "base.hair_volume",
        "hair.back.length" => "base.hair_length",
        "nose.height" => "base.nose_depth",
        _ => return None,
    })
}

fn fitted_keys(c: &Character) -> Vec<&'static str> {
    if c.base.is_some() {
        return base::FITTED.to_vec();
    }
    FITTED.iter().copied().filter(|key| !head::fixed(c, key)).collect()
}

fn safe_of(param: &str) -> (f32, f32) {
    match find(param).map(|p| &p.kind) {
        Some(Kind::Number { safe, .. }) => *safe,
        _ => (0.0, 0.0),
    }
}

impl metrics::Params for Character {
    fn number(&self, key: &str) -> f32 {
        self.num(key)
    }
    fn nudged(&self, key: &str, by: f32) -> f32 {
        let (low, high) = safe_of(key);
        let now = self.num(key);
        (now + by).clamp(low.min(now), high.max(now))
    }
    fn colour(&self, key: &str) -> [u8; 3] {
        self.color(key)
    }
}

fn region_of(measure: &str) -> &'static str {
    match measure.split('_').next() {
        Some("face" | "jaw") => "face_outline",
        Some("eye") => "eyes",
        Some("nose") => "nose",
        Some("mouth") => "mouth",
        Some("brow") => "brows",
        _ => "hair_side_back",
    }
}

/// The shape measures taken from the marks, each with the value of its parameter that would
/// close the gap.
fn from_marks(c: &Character, reference: &Reference, placed: &Projected) -> Vec<Metric> {
    let art = measures(&reference.points);
    let ours = measures(&placed.points);
    art.iter()
        .filter_map(|a| {
            let m = ours.iter().find(|m| m.name == a.name)?;
            let tolerance = if a.name.ends_with("_deg") {
                3.0
            } else if a.name.starts_with("hair_") {
                (a.value.abs() * 0.045).max(0.05)
            } else {
                (a.value.abs() * 0.07).max(0.035)
            };
            let gap = a.value - m.value;
            let mut metric =
                metrics::judged(region_of(a.name), a.name, "geometry", (a.value, m.value), -gap, tolerance, "medium");
            if metric.status != "ok" {
                let param = if c.base.is_some() { on_base(a.param) } else { Some(a.param) };
                let Some(param) = param else {
                    metric.note = Some("the base model has no control for this".into());
                    return Some(metric);
                };
                // Try the parameter a little and see how far the measure moves.
                let (low, high) = safe_of(param);
                let now = c.num(param);
                let step = (high - low) * 0.1;
                let step = if now + step > high { -step } else { step };
                let moved = anchors(&c.with(param, now + step), reference.view, reference.facing);
                let after = place(&moved, reference, placed.camera.yaw, placed.camera.pitch);
                let after = measures(&after.points).into_iter().find(|m| m.name == a.name)?.value;
                let slope = (after - m.value) / step;
                let value = (now + gap / slope).clamp(low.min(now), high.max(now));
                if slope.abs() > 1e-4 && (value - now).abs() > 0.005 {
                    metric.change = vec![json!({ "param": param, "now": metrics::round(now), "try": metrics::round(value) })];
                } else {
                    metric.note = Some(format!("`{param}` cannot close this gap within its safe range"));
                }
            }
            Some(metric)
        })
        .collect()
}

#[derive(Serialize, Clone)]
pub struct Region {
    pub region: &'static str,
    /// Root mean square distance between mark and model, in percent of E (eye to chin).
    pub error: Option<f64>,
    /// `close` under 4, `near` under 9, `far` above, `not marked`.
    pub verdict: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worst: Option<Value>,
}

fn regions(reference: &Reference, placed: &Projected) -> Vec<Region> {
    let e = reference.span();
    REGIONS
        .iter()
        .map(|&region| {
            let mut squares = Vec::new();
            let mut worst: Option<(f32, Value)> = None;
            for (name, of, ..) in LANDMARKS {
                if *of != region {
                    continue;
                }
                let (Some(model), Some(art)) = (placed.points.get(name), reference.points.get(name)) else { continue };
                let d = model.distance(*art) / e;
                squares.push(d * d);
                if worst.as_ref().is_none_or(|w| d > w.0) {
                    let off = *art - *model;
                    let value = json!({ "point": name, "art": [art.x.round(), art.y.round()],
                        "model": [model.x.round(), model.y.round()],
                        "model_should_move_px": [off.x.round(), off.y.round()] });
                    worst = Some((d, value));
                }
            }
            if region == "outline"
                && let Some(line) = traced(reference)
            {
                squares.extend(line.iter().map(|p| (to_line(*p, &placed.contour) / e).powi(2)));
            }
            let error = (!squares.is_empty()).then(|| (squares.iter().sum::<f32>() / squares.len() as f32).sqrt() * 100.0);
            let verdict = match error {
                None => "not marked",
                Some(e) if e < 4.0 => "close",
                Some(e) if e < 9.0 => "near",
                Some(_) => "far",
            };
            let error = error.map(|e| (e as f64 * 10.0).round() / 10.0);
            Region { region, error, verdict, worst: worst.map(|w| w.1) }
        })
        .collect()
}

// ---- Pictures -------------------------------------------------------------------------------

/// Read a PNG as RGBA.
pub fn read_png(path: &Path) -> Result<Image, String> {
    let fail = |e: String| format!("{}: {e}", path.display());
    let bytes = std::fs::read(path).map_err(|e| fail(e.to_string()))?;
    decode_png(&bytes).map_err(fail)
}

pub(crate) fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let fail = |e: String| e;
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(|e| fail(format!("not a readable PNG ({e}); only PNG art is supported")))?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    if width * height > 40_000_000 {
        return Err(fail("the picture is larger than 40 megapixels".into()));
    }
    let mut buffer = vec![0; reader.output_buffer_size().ok_or_else(|| fail("too large".into()))?];
    let info = reader.next_frame(&mut buffer).map_err(|e| fail(e.to_string()))?;
    let channels = info.color_type.samples();
    let mut pixels = Vec::with_capacity(width * height * 4);
    for p in buffer[..info.buffer_size()].chunks(channels) {
        match channels {
            4 => pixels.extend_from_slice(p),
            3 => pixels.extend_from_slice(&[p[0], p[1], p[2], 255]),
            2 => pixels.extend_from_slice(&[p[0], p[0], p[0], p[1]]),
            _ => pixels.extend_from_slice(&[p[0], p[0], p[0], 255]),
        }
    }
    Ok(Image { width, height, pixels })
}

fn distance(a: [u8; 3], b: [u8; 3]) -> i32 {
    (0..3).map(|k| (a[k] as i32 - b[k] as i32).abs()).max().unwrap_or(0)
}

/// Which pixels of the art are the character: by alpha, or by flood filling a plain background
/// in from the edges. `Err` says why neither works.
pub fn foreground(art: &Image) -> Result<Vec<bool>, String> {
    let (w, h) = (art.width, art.height);
    let clear = art.pixels.chunks(4).filter(|p| p[3] < 128).count();
    if clear * 20 > w * h {
        let mut mask: Vec<bool> = art.pixels.chunks(4).map(|p| p[3] >= 128).collect();
        fill_holes(&mut mask, w);
        return Ok(mask);
    }
    // The top and the sides; the shoulders usually leave the bottom edge.
    let border: Vec<usize> = (0..w).chain((0..h * 2 / 3).flat_map(|y| [y * w, y * w + w - 1])).collect();
    let colour = |i: usize| art.get(i % w, i / w);
    let median = |k: usize| {
        let mut v: Vec<u8> = border.iter().map(|&i| colour(i)[k]).collect();
        v.sort_unstable();
        v[v.len() / 2]
    };
    let back = [median(0), median(1), median(2)];
    let plain = border.iter().filter(|&&i| distance(colour(i), back) < 22).count();
    if plain * 100 < border.len() * 85 {
        return Err("the background is not plain and the picture has no transparency; give a cut-out PNG".into());
    }
    let mut outside = vec![false; w * h];
    let mut stack: Vec<usize> = border.into_iter().filter(|&i| distance(colour(i), back) < 22).collect();
    for &i in &stack {
        outside[i] = true;
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        let near = [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)];
        for j in near.into_iter().flatten() {
            if !outside[j] && distance(colour(j), back) < 22 {
                outside[j] = true;
                stack.push(j);
            }
        }
    }
    let mut mask: Vec<bool> = outside.into_iter().map(|o| !o).collect();
    fill_holes(&mut mask, w);
    Ok(mask)
}

/// Count anything the outside cannot reach as part of the character.
fn fill_holes(mask: &mut [bool], width: usize) {
    let height = mask.len() / width;
    let mut outside = vec![false; mask.len()];
    let mut stack: Vec<usize> =
        (0..width).chain((0..height).flat_map(|y| [y * width, y * width + width - 1])).filter(|&i| !mask[i]).collect();
    for &i in &stack {
        outside[i] = true;
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % width, i / width);
        let near = [(x > 0).then(|| i - 1), (x + 1 < width).then(|| i + 1), (y > 0).then(|| i - width), (y + 1 < height).then(|| i + width)];
        for j in near.into_iter().flatten() {
            if !mask[j] && !outside[j] {
                outside[j] = true;
                stack.push(j);
            }
        }
    }
    for (m, o) in mask.iter_mut().zip(outside) {
        *m = !o;
    }
}

/// The model rendered through the solved camera, on the art's own pixel grid.
pub(crate) struct Overlay {
    pub(crate) picture: Image,
    pub(crate) mask: Vec<bool>,
}

pub(crate) fn render_over(c: &Character, camera: &Camera, width: usize, height: usize) -> Overlay {
    let built = model::build(c);
    let renderer = Renderer::new(&built);
    // A square large enough to cover the picture after rolling and shifting.
    let centre = camera.offset;
    let reach = [vec2(0.0, 0.0), vec2(width as f32, 0.0), vec2(0.0, height as f32), vec2(width as f32, height as f32)]
        .iter()
        .fold(0.0f32, |a, p| a.max(p.distance(centre)));
    let size = ((reach.min(camera.scale() * 1.4) * 2.0) as usize).clamp(64, 1600);
    let view = View {
        yaw: camera.yaw,
        pitch: camera.pitch,
        target: PIVOT,
        half: size as f32 / 2.0 / camera.scale(),
        width: size,
        height: size,
        light: (-28.0, 30.0),
    };
    let picture = renderer.picture(&view);
    let frame = renderer.draw(&view, |_| true, true);
    let unit = camera.turn / camera.scale();
    let mut out = Image::new(width, height, [226, 228, 234]);
    let mut mask = vec![false; width * height];
    for y in 0..height {
        for x in 0..width {
            let q = vec2(x as f32 + 0.5, y as f32 + 0.5) - camera.offset;
            let p = times(vec2(unit.x, -unit.y), q) + Vec2::splat(size as f32 / 2.0);
            if p.x < 0.0 || p.y < 0.0 || p.x >= size as f32 || p.y >= size as f32 {
                continue;
            }
            let (px, py) = (p.x as usize, p.y as usize);
            let found = &frame.pixels[py * size + px];
            let there = found.part.is_some() || found.group == "outline";
            if there {
                out.put(x, y, picture.get(px, py));
            }
            mask[y * width + x] = there;
        }
    }
    fill_holes(&mut mask, width);
    Overlay { picture: out, mask }
}

fn dot(image: &mut Image, at: Vec2, radius: i32, color: [u8; 3], cross: bool) {
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            let draw = if cross {
                dx.abs() == dy.abs()
            } else {
                let d = ((dx * dx + dy * dy) as f32).sqrt();
                d <= radius as f32 && d > radius as f32 - 1.8
            };
            let (x, y) = (at.x as i32 + dx, at.y as i32 + dy);
            if draw && x >= 0 && y >= 0 && (x as usize) < image.width && (y as usize) < image.height {
                image.put(x as usize, y as usize, color);
            }
        }
    }
}

fn polyline(image: &mut Image, line: &[Vec2], color: [u8; 3]) {
    for w in line.windows(2) {
        let steps = w[0].distance(w[1]).ceil().clamp(1.0, 4000.0) as usize;
        for i in 0..=steps {
            let p = w[0].lerp(w[1], i as f32 / steps as f32);
            if p.x >= 0.0 && p.y >= 0.0 && (p.x as usize) + 1 < image.width && (p.y as usize) + 1 < image.height {
                for (dx, dy) in [(0, 0), (1, 0), (0, 1)] {
                    image.put(p.x as usize + dx, p.y as usize + dy, color);
                }
            }
        }
    }
}

fn faded(art: &Image) -> Image {
    let mut out = art.clone();
    for p in out.pixels.chunks_mut(4) {
        let a = p[3] as f32 / 255.0;
        for k in 0..3 {
            let on_white = p[k] as f32 * a + 255.0 * (1.0 - a);
            p[k] = (on_white * 0.75 + 255.0 * 0.25) as u8;
        }
        p[3] = 255;
    }
    out
}

const ART_COLOR: [u8; 3] = [0, 150, 60];
const MODEL_COLOR: [u8; 3] = [220, 0, 170];

/// The art with the marks on it, numbered, for checking them.
pub fn marks(reference: &Reference) -> Result<(Image, Vec<String>), String> {
    let art = read_png(&reference.image)?;
    for (name, p) in &reference.points {
        if p.x < 0.0 || p.y < 0.0 || p.x >= art.width as f32 || p.y >= art.height as f32 {
            return Err(format!("`{name}` = [{}, {}] is outside the {}x{} picture", p.x, p.y, art.width, art.height));
        }
    }
    let mut image = faded(&art);
    let radius = (reference.span() * 0.025).clamp(3.0, 9.0) as i32;
    let mut legend = Vec::new();
    for (i, (name, p)) in reference.points.iter().enumerate() {
        dot(&mut image, *p, radius, ART_COLOR, false);
        dot(&mut image, *p, 1, [200, 0, 0], false);
        sheet::label(&mut image, (p.x as usize).saturating_add(radius as usize), (p.y as usize).saturating_sub(14), &i.to_string());
        legend.push(format!("{i} {name}"));
    }
    for line in reference.lines.values() {
        polyline(&mut image, line, [230, 120, 0]);
    }
    Ok((image, legend))
}

/// Shrink by whole halves until no taller than `limit`.
fn shrink(mut image: Image, limit: usize) -> Image {
    while image.height > limit {
        image = image.half();
    }
    image
}

struct Pictures {
    render: Image,
    overlay: Image,
    side_by_side: Image,
    regions: Image,
    metrics: Vec<Metric>,
}

fn pictures(c: &Character, reference: &Reference, art: &Image, placed: &Projected) -> Pictures {
    let ours = render_over(c, &placed.camera, art.width, art.height);
    let side_view = reference.view == Kindview::Side;
    let fore = foreground(art);
    let line = traced(reference).unwrap_or(&[]);
    let on_art = Shot { image: &plain(art), mask: fore.as_ref().ok().map(Vec::as_slice), points: &reference.points, line };
    let on_model = Shot { image: &ours.picture, mask: Some(&ours.mask), points: &placed.points, line: &placed.contour };
    let mut found = from_marks(c, reference, placed);
    match &reference.no_profile {
        Some(why) => found.push(metrics::unmeasured("profile", "profile_line_distance_pct_e", "shape", why.clone())),
        None => found.push(metrics::contour(c, &on_art, &on_model, side_view)),
    }
    found.push(nose::metric(c, reference, placed));
    found.extend(metrics::from_pictures(c, &on_art, &on_model, side_view, fore.as_ref().err().map(String::as_str)));
    if c.base.is_some() {
        // Suggestions made in the generated model's terms mean nothing here; a colour can only
        // be corrected from one the file already gives.
        for m in &mut found {
            m.change.retain(|change| {
                let key = change["param"].as_str().unwrap_or("");
                key.starts_with("base.") || (change["try"].is_string() && c.given.contains(&key))
            });
        }
    }
    let crops = region_crops(reference, placed, on_art.image, &ours.picture);
    let mut overlay = faded(art);
    // The model's silhouette.
    for y in 1..art.height - 1 {
        for x in 1..art.width - 1 {
            let i = y * art.width + x;
            if ours.mask[i] && [i - 1, i + 1, i - art.width, i + art.width].iter().any(|&j| !ours.mask[j]) {
                overlay.put(x, y, [240, 140, 0]);
            }
        }
    }
    polyline(&mut overlay, &placed.contour, [0, 150, 220]);
    let radius = (reference.span() * 0.025).clamp(3.0, 9.0) as i32;
    for (name, p) in &reference.points {
        if let Some(m) = placed.points.get(name) {
            polyline(&mut overlay, &[*p, *m], [90, 90, 90]);
            dot(&mut overlay, *m, radius, MODEL_COLOR, true);
        }
        dot(&mut overlay, *p, radius, ART_COLOR, false);
    }
    if let Some(line) = traced(reference) {
        polyline(&mut overlay, line, ART_COLOR);
    }
    let mut blend = ours.picture.clone();
    let flat_art = faded(art);
    for (a, b) in blend.pixels.chunks_mut(4).zip(flat_art.pixels.chunks(4)) {
        for k in 0..3 {
            a[k] = ((a[k] as u16 + b[k] as u16) / 2) as u8;
        }
    }
    let render = ours.picture.clone();
    let tiles = [shrink(plain(art), 700), shrink(ours.picture, 700), shrink(blend, 700)];
    let (w, h) = (tiles[0].width, tiles[0].height);
    let mut side_by_side = Image::new(w * 3 + 8, h, [20, 20, 24]);
    for (i, (tile, name)) in tiles.iter().zip(["ART", "MODEL", "BLEND"]).enumerate() {
        side_by_side.blit(tile, i * (w + 4), 0);
        sheet::label(&mut side_by_side, i * (w + 4) + 8, 8, name);
    }
    Pictures { render, overlay, side_by_side, regions: crops, metrics: found }
}

/// The art on white where it is transparent.
fn plain(art: &Image) -> Image {
    let mut out = art.clone();
    for p in out.pixels.chunks_mut(4) {
        let a = p[3] as f32 / 255.0;
        for k in 0..3 {
            p[k] = (p[k] as f32 * a + 255.0 * (1.0 - a)) as u8;
        }
        p[3] = 255;
    }
    out
}

/// One row per region: the art, the model, and where they differ, cut to the region's marks.
fn region_crops(reference: &Reference, placed: &Projected, art: &Image, model: &Image) -> Image {
    const CELL: usize = 300;
    let groups: [(&str, &[&str]); 5] =
        [("EYES", &["eyes", "brows"]), ("NOSE MOUTH", &["nose_mouth"]), ("OUTLINE", &["outline"]), ("BANGS", &["eyes"]), ("HAIR", &["hair", "outline"])];
    let mut rows = Vec::new();
    for (title, regions) in groups {
        let mut points: Vec<Vec2> = LANDMARKS
            .iter()
            .filter(|l| regions.contains(&l.1))
            .flat_map(|l| [reference.points.get(l.0), placed.points.get(l.0)])
            .flatten()
            .copied()
            .collect();
        if title == "BANGS" {
            let e = reference.span();
            let lifted: Vec<Vec2> = points.iter().map(|p| *p - vec2(0.0, e * 0.8)).collect();
            points.extend(lifted);
        }
        if points.is_empty() {
            continue;
        }
        let low = points.iter().fold(Vec2::MAX, |a, p| a.min(*p));
        let high = points.iter().fold(Vec2::MIN, |a, p| a.max(*p));
        let side = (high - low).max_element().max(16.0) * 1.15;
        let origin = (low + high) / 2.0 - Vec2::splat(side / 2.0);
        let mut row = Image::new(CELL * 3 + 8, CELL, [20, 20, 24]);
        for y in 0..CELL {
            for x in 0..CELL {
                let p = origin + vec2(x as f32 + 0.5, y as f32 + 0.5) * (side / CELL as f32);
                let inside = p.x >= 0.0 && p.y >= 0.0 && (p.x as usize) < art.width && (p.y as usize) < art.height;
                let (a, b) = if inside {
                    (art.get(p.x as usize, p.y as usize), model.get(p.x as usize, p.y as usize))
                } else {
                    ([255; 3], [255; 3])
                };
                row.put(x, y, a);
                row.put(CELL + 4 + x, y, b);
                // Darker where they differ more.
                let d = (0..3).map(|k| (a[k] as i32 - b[k] as i32).unsigned_abs()).max().unwrap_or(0) as u8;
                row.put((CELL + 4) * 2 + x, y, [255, 255 - d, 255 - d]);
            }
        }
        sheet::label(&mut row, 6, 6, title);
        rows.push(row);
    }
    let mut out = Image::new(CELL * 3 + 8, (CELL + 4) * rows.len().max(1), [20, 20, 24]);
    for (i, row) in rows.iter().enumerate() {
        out.blit(row, 0, i * (CELL + 4));
    }
    out
}

/// The differences a viewer would notice first.
fn fix_first(views: &[(String, Vec<Metric>)]) -> Vec<Value> {
    let mut all: Vec<(&String, &Metric)> =
        views.iter().flat_map(|(name, list)| list.iter().map(move |m| (name, m))).filter(|x| x.1.visibility > 0.0).collect();
    // What can be acted on, and trusted, comes before what cannot.
    let rank = |m: &Metric| {
        let trust = match m.confidence {
            "high" => 1.0,
            "medium" => 0.8,
            _ => 0.4,
        };
        m.visibility * trust * if m.change.is_empty() { 0.6 } else { 1.0 }
    };
    all.sort_by(|a, b| rank(b.1).total_cmp(&rank(a.1)));
    all.into_iter()
        .take(8)
        .map(|(reference, m)| {
            json!({ "reference": reference, "region": m.region, "metric": m.name, "status": m.status,
                "art": m.art, "model": m.model, "change": m.change, "note": m.note })
        })
        .collect()
}

/// Which metrics got better or worse between two reports' `views`.
pub fn compare(before: &Value, after: &Value) -> Value {
    let table = |report: &Value| {
        let mut out: BTreeMap<String, f64> = BTreeMap::new();
        for view in report.as_array().into_iter().flatten() {
            for m in view["metrics"].as_array().into_iter().flatten() {
                if let Some(d) = m["difference"].as_f64() {
                    let key = format!("{} {} {}", view["reference"].as_str().unwrap_or(""), m["region"].as_str().unwrap_or(""), m["name"].as_str().unwrap_or(""));
                    out.insert(key, d.abs());
                }
            }
        }
        out
    };
    let (old, new) = (table(before), table(after));
    let (mut better, mut worse, mut same) = (Vec::new(), Vec::new(), 0);
    for (key, now) in &new {
        let Some(was) = old.get(key) else { continue };
        let change = json!({ "metric": key, "was": was, "now": now });
        // Differences under a twentieth are noise.
        if (now - was).abs() <= 0.05 * was.max(*now).max(0.2) {
            same += 1;
        } else if now < was {
            better.push(change);
        } else {
            worse.push(change);
        }
    }
    json!({ "better": better, "worse": worse, "unchanged": same })
}

// ---- Matching and fitting -------------------------------------------------------------------

/// Every metric for one reference.
pub fn evaluate(c: &Character, reference: &Reference, art: &Image) -> Vec<Metric> {
    let mut reference = reference.clone();
    reference.judge(art);
    let reference = &reference;
    let placed = solve(&anchors(c, reference.view, reference.facing), reference);
    pictures(c, reference, art, &placed).metrics
}

fn total(c: &Character, start: &Character, references: &[Reference]) -> f32 {
    let mut sum = 0.0;
    for reference in references {
        let placed = solve(&anchors(c, reference.view, reference.facing), reference);
        sum += misfit(&placed, reference, true);
    }
    // Stay near where the author put things unless the marks say otherwise.
    for key in fitted_keys(c) {
        let (low, high) = safe_of(key);
        sum += 0.02 * ((c.num(key) - start.num(key)) / (high - low).max(1e-3)).powi(2);
    }
    sum
}

/// Clearly different profiles to begin from. The local search stays near its start, so the
/// start has to be on the right side of the drawing's style.
const PROFILE_STARTS: &[(&str, &[(&str, f32)])] = &[
    ("as written", &[]),
    ("flat anime", &[("nose.height", -0.8), ("nose.ridge", -0.6), ("face.profile_depth", -0.8)]),
    ("middle", &[("nose.height", 0.0), ("nose.ridge", 0.0), ("face.profile_depth", 0.0)]),
    ("sculpted", &[("nose.height", 0.8), ("nose.ridge", 0.6), ("face.profile_depth", 0.8)]),
];

/// Whether a picture may be used to judge the profile.
fn judges_profile(r: &Reference) -> bool {
    r.view == Kindview::Side && r.no_profile.is_none() && (traced(r).is_some() || r.points.contains_key("nose"))
}

/// How far a character's profile is from the pictures that can judge it: the traced line, and
/// the depth of the nose, each as a share of E.
fn profile_error(c: &Character, references: &[Reference]) -> f32 {
    let mut each = Vec::new();
    for reference in references.iter().filter(|r| judges_profile(r)) {
        let placed = solve(&anchors(c, reference.view, reference.facing), reference);
        if let Some(line) = traced(reference) {
            let squares: f32 = line.iter().map(|p| to_line(*p, &placed.contour).powi(2)).sum();
            each.push((squares / line.len() as f32).sqrt() / reference.span());
        }
        let nose = nose::estimate(c, reference, &placed);
        if let Some((depth, _)) = nose.depth {
            each.push((depth - nose.model).abs());
        }
    }
    each.iter().sum::<f32>() / each.len().max(1) as f32
}

/// Where the search should begin, and what to say about it. Without a picture that can judge
/// the profile the character keeps its own, which is then a default and not a measurement.
pub fn profile_start(c: &Character, references: &[Reference]) -> (Character, Value) {
    if c.base.is_some() {
        let note = "the profile is the base model's own; only the nose depth can be changed";
        return (c.clone(), json!({ "measured": false, "note": note }));
    }
    let judges: Vec<&str> = references.iter().filter(|r| judges_profile(r)).map(|r| r.name.as_str()).collect();
    if judges.is_empty() {
        let note = "no picture here can judge a profile: it is the character's default, not a measurement";
        return (c.clone(), json!({ "measured": false, "note": note }));
    }
    let mut best: Option<(f32, &str, Character)> = None;
    let mut tried = Vec::new();
    for (name, values) in PROFILE_STARTS {
        let candidate = values.iter().fold(c.clone(), |c, (key, value)| c.with(key, *value));
        let error = profile_error(&candidate, references);
        tried.push(json!({ "start": name, "profile_error_pct_e": metrics::round(error * 100.0) }));
        if best.as_ref().is_none_or(|b| error < b.0 - 0.0005) {
            best = Some((error, name, candidate));
        }
    }
    let (_, chosen, start) = best.expect("starts");
    (start, json!({ "measured": true, "judged_by": judges, "tried": tried, "chosen": chosen }))
}

/// Search the continuous shape parameters, within their safe ranges, for the closest fit.
pub fn fit(start: &Character, references: &[Reference]) -> Character {
    let mut best = start.clone();
    let mut score = total(&best, start, references);
    for fraction in [0.2, 0.1, 0.05, 0.025] {
        for _ in 0..3 {
            let mut moved = false;
            for key in fitted_keys(start) {
                // The depth is read from the nose's offset from the midline, below, and the
                // rest of the profile is chosen among distinct starts, not nudged.
                if ["nose.height", "nose.ridge", "face.profile_depth"].contains(&key) {
                    continue;
                }
                let (low, high) = safe_of(key);
                for direction in [1.0, -1.0] {
                    let now = best.num(key);
                    // Stay within a quarter of the safe range of where the author put it.
                    let (from, reach) = (start.num(key), (high - low) * 0.25);
                    let value = (now + direction * fraction * (high - low))
                        .clamp((from - reach).max(low).min(from), (from + reach).min(high).max(from));
                    if (value - now).abs() < 1e-4 {
                        continue;
                    }
                    let candidate = best.with(key, (value * 1000.0).round() / 1000.0);
                    let s = total(&candidate, start, references);
                    if s < score - 2e-5 {
                        (best, score, moved) = (candidate, s, true);
                        break;
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }
    // One depth for all the views, and none at all where they disagree or cannot tell.
    if let Some((depth, _)) = nose::combine(&nose_estimates(&best, references)).depth
        && let Some((value, _)) = nose::height_for(&best, references[0].view, references[0].facing, depth)
    {
        best = best.with(nose::key(start), (value * 1000.0).round() / 1000.0);
    }
    best
}

fn nose_estimates(c: &Character, references: &[Reference]) -> Vec<nose::Estimate> {
    references
        .iter()
        .map(|r| nose::estimate(c, r, &solve(&anchors(c, r.view, r.facing), r)))
        .collect()
}

/// The character file with the changed values written into it.
fn rewrite(text: &str, numbers: &[Change], colours: &[(String, String)]) -> Result<String, String> {
    let mut table: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let mut set = |key: &str, value: toml::Value| {
        let mut parts: Vec<&str> = key.split('.').collect();
        let last = parts.pop().expect("key");
        let mut at = &mut table;
        for part in parts {
            let next = at.entry(part).or_insert_with(|| toml::Value::Table(Default::default()));
            let Some(next) = next.as_table_mut() else { return };
            at = next;
        }
        at.insert(last.to_string(), value);
    };
    for change in numbers {
        set(&change.param, toml::Value::Float((change.suggest as f64 * 1000.0).round() / 1000.0));
    }
    for (key, value) in colours {
        set(key, toml::Value::String(value.clone()));
    }
    toml::to_string(&table).map_err(|e| e.to_string())
}

pub struct Matched {
    pub report: Value,
    /// The side by side of each reference, with the character as given.
    pub side_by_side: Vec<Image>,
    /// The model alone through each solved camera, named by reference; fitted ones too.
    pub renders: Vec<(String, Image)>,
}

fn cannot_tell(references: &[Reference]) -> Vec<&'static str> {
    let mut out = vec![
        "absolute size: the camera's scale absorbs it",
        "the back of the head and hair, unless a picture shows them",
        "which hair cut, lock shapes and pupil shape to use: choose those yourself from the picture",
    ];
    if references.iter().all(|r| r.view == Kindview::Front) {
        out.push("depth (nose height, profile, jaw depth): a front view does not show it; add a side or quarter view");
    }
    if !references.iter().any(|r| r.view == Kindview::Side && r.no_profile.is_none()) {
        out.push("the profile line: add a side view with `profile` traced");
    }
    out
}

/// Measures the model has and the picture cannot give, with the hidden points behind each.
fn skipped(reference: &Reference, placed: &Projected) -> Vec<Value> {
    let had: Vec<&str> = measures(&reference.points).iter().map(|m| m.name).collect();
    let without = |name: &str| {
        let mut points = placed.points.clone();
        points.remove(name);
        measures(&points).iter().map(|m| m.name).collect::<Vec<_>>()
    };
    let mut gone: Vec<&str> = reference.hidden.clone();
    if reference.no_profile.is_some() {
        gone.extend(["nose", "nose_root"]);
    }
    measures(&placed.points)
        .iter()
        .filter(|m| !had.contains(&m.name))
        .map(|m| {
            let needs: Vec<&str> = gone.iter().copied().filter(|p| !without(p).contains(&m.name)).collect();
            let why = if needs.is_empty() { "not marked" } else { "not visible in this art" };
            json!({ "metric": m.name, "because": why, "needs": needs })
        })
        .collect()
}

fn view_report(reference: &Reference, placed: &Projected, metrics: &[Metric]) -> Value {
    json!({
        "not_a_profile": reference.no_profile,
        "warnings": reference.warnings,
        "hidden": reference.hidden,
        "skipped": skipped(reference, placed),
        "reference": reference.name,
        "camera": {
            "yaw_deg": placed.camera.yaw.round(),
            "pitch_deg": placed.camera.pitch.round(),
            "roll_deg": placed.camera.roll_deg().round(),
        },
        "regions": regions(reference, placed),
        "metrics": metrics,
    })
}

/// Compare the character at `path` with every reference; with `search`, also fit parameters.
/// Pictures, `<name>.match.json` and `<name>.fitted.toml` go into `out`.
pub fn run(path: &Path, references: &[PathBuf], out: &Path, search: bool) -> Result<Matched, String> {
    let character = crate::load(path)?;
    crate::safe_name(&character.name)?;
    if references.is_empty() || references.len() > 6 {
        return Err("give between one and six reference files".into());
    }
    let mut references: Vec<Reference> = references.iter().map(|p| Reference::load(p)).collect::<Result<_, _>>()?;
    let arts: Vec<Image> = references.iter().map(|r| read_png(&r.image)).collect::<Result<_, _>>()?;
    for (reference, art) in references.iter_mut().zip(&arts) {
        reference.judge(art);
    }
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let save = |file: PathBuf, bytes: &[u8]| {
        std::fs::write(&file, bytes).map_err(|e| format!("{}: {e}", file.display())).map(|()| file.display().to_string())
    };

    let report_path = out.join(format!("{}.match.json", character.name));
    let previous: Option<Value> = std::fs::read_to_string(&report_path).ok().and_then(|t| serde_json::from_str(&t).ok());

    let mut views = Vec::new();
    let mut listed = Vec::new();
    let mut sides = Vec::new();
    let mut renders = Vec::new();
    // Colours the pictures suggest, from the first picture that shows each.
    let mut new_colours: Vec<(String, String)> = Vec::new();
    for (reference, art) in references.iter().zip(&arts) {
        let placed = solve(&anchors(&character, reference.view, reference.facing), reference);
        let drawn = pictures(&character, reference, art, &placed);
        let mut report = view_report(reference, &placed, &drawn.metrics);
        for change in drawn.metrics.iter().filter(|m| m.kind == "colour").flat_map(|m| &m.change) {
            if let (Some(key), Some(value)) = (change["param"].as_str(), change["try"].as_str())
                && !new_colours.iter().any(|c| c.0 == key)
            {
                new_colours.push((key.into(), value.into()));
                // The hair's shadow follows its colour; the pictures do not measure it.
                if key == "hair.color"
                    && let Some(light) = parse_color(value)
                {
                    let (old, shade) = (character.color(key), character.color("hair.shade_color"));
                    let scaled = |k: usize| (light[k] as f32 * shade[k] as f32 / old[k].max(1) as f32).clamp(0.0, 255.0) as u8;
                    new_colours.push(("hair.shade_color".into(), metrics::hex([scaled(0), scaled(1), scaled(2)])));
                }
            }
        }
        let stem = format!("{}.{}", character.name, reference.name);
        report["overlay"] = save(out.join(format!("{stem}.overlay.png")), &drawn.overlay.png()?)?.into();
        report["side_by_side"] = save(out.join(format!("{stem}.side.png")), &drawn.side_by_side.png()?)?.into();
        report["region_differences"] = save(out.join(format!("{stem}.regions.png")), &drawn.regions.png()?)?.into();
        views.push(report);
        listed.push((reference.name.clone(), drawn.metrics));
        sides.push(drawn.side_by_side);
        renders.push((reference.name.clone(), drawn.render));
    }
    let mut report = json!({
        "name": character.name,
        "unit": "errors are percent of E, the height from eye centre to chin",
        "fix_first": fix_first(&listed),
        "views": views,
        "cannot_determine": cannot_tell(&references),
        "profile": if references.iter().any(judges_profile) {
            "a picture here can judge the profile; `--fit` chooses among distinct starts"
        } else {
            "no picture here can judge a profile: the character's profile is a default, not a measurement"
        },
        "nose_depth": nose::report(&character, &nose_estimates(&character, &references), (references[0].view, references[0].facing)),
    });
    if let Some(previous) = previous {
        report["since_last_run"] = compare(&previous["views"], &report["views"]);
    }

    if search {
        let (start, profile) = profile_start(&character, &references);
        let fitted = fit(&start, &references);
        let changes: Vec<Change> = fitted_keys(&character)
            .into_iter()
            .chain(character.base.is_some().then_some("base.nose_depth"))
            .filter(|k| (fitted.num(k) - character.num(k)).abs() > 0.004)
            .map(|k| Change { param: k.to_string(), now: character.num(k), suggest: fitted.num(k) })
            .collect();
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut strings = new_colours.clone();
        if let Some(files) = &character.base {
            // The fitted file lands elsewhere, so it names the base files in full.
            strings.push(("base.model".into(), files.model.display().to_string()));
            strings.extend(files.hair.iter().map(|h| ("base.hair".to_string(), h.display().to_string())));
        }
        let text = rewrite(&text, &changes, &strings)?;
        let mut result = Character::parse(&text)?;
        if let (Some(files), Some(from)) = (&mut result.base, &character.base) {
            *files = from.clone();
        }
        let toml_path = save(out.join(format!("{}.fitted.toml", character.name)), text.as_bytes())?;
        let mut after = Vec::new();
        for (reference, art) in references.iter().zip(&arts) {
            let placed = solve(&anchors(&result, reference.view, reference.facing), reference);
            let drawn = pictures(&result, reference, art, &placed);
            let stem = format!("{}.{}.fitted", character.name, reference.name);
            let side = save(out.join(format!("{stem}.side.png")), &drawn.side_by_side.png()?)?;
            let overlay = save(out.join(format!("{stem}.overlay.png")), &drawn.overlay.png()?)?;
            let mut entry = view_report(reference, &placed, &drawn.metrics);
            renders.push((format!("{}_fitted", reference.name), drawn.render));
            entry["overlay"] = overlay.into();
            entry["side_by_side"] = side.into();
            after.push(entry);
        }
        let effect = compare(&report["views"], &Value::Array(after.clone()));
        let colours: Vec<Value> = new_colours.iter().map(|(k, v)| json!({ "param": k, "try": v })).collect();
        report["fit"] = json!({
            "changes": changes,
            "colour_changes": colours,
            "file": toml_path,
            "effect": effect,
            "profile_start": profile,
            "after": after,
            "note": "a lower error means the landmarks lie closer, not that it looks more like the art: look at the pictures",
        });
    }
    save(report_path, report.to_string().as_bytes())?;
    Ok(Matched { report, side_by_side: sides, renders })
}

/// The part of the guide about matching, from the landmark tables.
pub fn document() -> String {
    let mut out = String::from(
        "## Matching a drawing\n\n\
         To make a character look like given art, write one reference file per picture, check the marks, then match.\n\n\
         ```toml\n# hero_front.ref.toml\nimage = \"hero_front.png\"   # PNG, path relative to this file\n\
         view = \"front\"             # front, quarter or side\n# facing = \"left\"          # quarter and side: where the nose points\n\n\
         [points]                   # pixels, from the top left\nchin = [512, 707]\neye_l_outer = [372, 448]\n# ...\n\n\
         [lines]\noutline = [[350, 470], [372, 560], [430, 650], [512, 707], [590, 650], [650, 560], [672, 470]]\n```\n\n\
         For the depth of the nose mark `nose`, `nose_root`, `mouth` and `chin` (and trace `bridge` and `nose_shadow` if drawn).\n\
         It is read from the tip's sideways offset from the midline, so it needs a turned or side view: `nose_depth` in the\n\
         report gives each view's value and error, says `cannot tell` near a front view, and does not average views that disagree.\n\n\
         1. `marks` (CLI: `tametsume-character marks hero_front.ref.toml marks.png`) draws your marks on the art. Look, correct, repeat.\n\
         2. `match` (CLI: `tametsume-character match hero.toml hero_front.ref.toml [more.ref.toml] [--fit] [--out dir]`) returns many\n\
         separate metrics per region (geometry, shape, colour, line, shading), each with art and model values, a status\n\
         (ok, off, far, cannot measure), a confidence and the parameter to change; `fix_first` lists what a viewer would\n\
         notice first. Hair colour and silhouette need a transparent or plain background. Run it again into the same\n\
         folder and `since_last_run` says what got better and worse. `--fit` also searches the continuous shape\n\
         parameters, writes `<name>.fitted.toml` and reports the `effect` metric by metric.\n\
         3. Look at the side-by-side. Choose the hair cut and other discrete things yourself; `fit` does not.\n\n\
         Labelling rules. When both eyes show, label the picture `quarter`, never `side`. When the outline in front of the\n\
         face has no nose standing out of it, leave `nose` and the `profile` line out (write `nose = \"hidden\"`).\n\n\
         A side picture counts as a profile only if no `far_eye` is marked and the nose stands out against the background\n\
         with the outline falling back above and below it; otherwise nose and profile measures say `cannot be judged from\n\
         this art`. Write `nose = \"hidden\"` for anything the picture does not show instead of guessing; what depends on it\n\
         is listed under `skipped`. `--fit` tries clearly different profiles from flat to sculpted before its local search\n\
         and reports which won in `fit.profile_start`; with no picture that can judge, the profile stays a default.\n\n\
         There is no single score. Mark errors matter: a mark off by 5% of E shows up as 5% of error.\n\n\
         | landmark | region | meaning |\n|---|---|---|\n",
    );
    for (name, region, _, doc) in LANDMARKS {
        out += &format!("| `{name}` | {region} | {doc} |\n");
    }
    for (name, doc) in LINES {
        out += &format!("| `[lines] {name}` | outline | {doc} |\n");
    }
    out + "\n"
}

/// For tests and tools: a reference whose marks are read off a character itself.
pub fn self_reference(c: &Character, image: &Path, view: Kindview, facing: f32, camera: Camera) -> Reference {
    let anchors = anchors(c, view, facing);
    let seed = Reference {
        name: "self".into(),
        image: image.to_path_buf(),
        view,
        facing,
        points: BTreeMap::new(),
        lines: BTreeMap::new(),
        hidden: Vec::new(),
        no_profile: None,
        warnings: Vec::new(),
    };
    let mut placed = place(&anchors, &seed, camera.yaw, camera.pitch);
    // `place` had no marks to fit, so apply the wanted similarity itself.
    let (have, offset) = (placed.camera.turn, placed.camera.offset);
    let back = |p: Vec2| times(vec2(have.x, -have.y), p - offset) / have.length_squared();
    for p in placed.points.values_mut().chain(placed.contour.iter_mut()) {
        *p = times(camera.turn, back(*p)) + camera.offset;
    }
    // The traced line: the face's edge below the eyes, or the profile in a side view.
    let half = placed.contour.len() / 2;
    let eye = eye_centre(|n| placed.points.get(n).copied()).unwrap_or(Vec2::ZERO);
    let mut lines = BTreeMap::new();
    if view == Kindview::Side {
        let edge = if facing > 0.0 { &placed.contour[..half] } else { &placed.contour[half..] };
        let chin = placed.points["chin"];
        lines.insert("profile", edge.iter().copied().filter(|p| p.y <= chin.y + 2.0).collect());
    } else {
        lines.insert("outline", placed.contour.iter().copied().filter(|p| p.y > eye.y).collect());
    }
    let mut points = placed.points;
    points.retain(|name, _| !name.starts_with("hair"));
    let mut reference = Reference { points, lines, ..seed };
    // Hair extremes need the chin and eyes to be known first.
    let again = solve(&anchors, &reference);
    for name in ["hair_top", "hair_l", "hair_r", "hair_bottom"] {
        if let Some(p) = again.points.get(name) {
            reference.points.insert(name, *p);
        }
    }
    reference
}
