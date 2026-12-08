//! The figure as volume points: cross-sections with four radii set along the bones, smooth
//! between points and across joints. `body.toml` holds the points, `presets.toml` body types
//! made of them, and the mannequin here is lofted from them alone: no mesh of any character.
//!
//! Coordinates are the VRM 0.x file's: metres, facing -Z, the character's left toward -X.

use glam::{Vec3, vec3};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// One cross-section on a bone. Radii are millimetres on a 1.6 m figure: front, back, inner,
/// outer. On the trunk `outer` is the half width. A foot's are top, sole, inner, outer.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub name: String,
    /// The volume (bone segment) it is on.
    pub on: String,
    /// What presets scale together.
    pub group: String,
    /// Along that bone, 0 its start and 1 its end; may be outside at the end of a chain.
    pub at: f32,
    pub radii: [f32; 4],
    /// The inner or outer side can sit at its own height, as ankle bones do.
    pub inner_at: Option<f32>,
    pub outer_at: Option<f32>,
    /// Feet: how far the inner sole is lifted off the floor, millimetres.
    #[serde(default)]
    pub arch: f32,
}

/// A point's values as a character or preset gives them.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct PointSet {
    pub front: Option<f32>,
    pub back: Option<f32>,
    pub inner: Option<f32>,
    pub outer: Option<f32>,
    pub at: Option<f32>,
    pub arch: Option<f32>,
    /// With `at` and all four radii: adds a point of a new name on this volume.
    pub on: Option<String>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(untagged)]
enum Scale {
    All(f32),
    Four([f32; 4]),
}

impl Default for Scale {
    fn default() -> Self {
        Scale::All(1.0)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// Metres, and how many head heights that is.
    pub height: f32,
    pub heads: f32,
    /// Times the standard shoulder and hip joint spacing and leg length.
    #[serde(default = "one")]
    shoulders: f32,
    #[serde(default = "one")]
    hips: f32,
    #[serde(default = "one")]
    legs: f32,
    /// Metres the hands hang further out, to clear a wider figure.
    #[serde(default)]
    arms_out: f32,
    /// Times the standard chest volume [out, up, front]; zeros for none.
    #[serde(default = "ones")]
    pub chest: [f32; 3],
    /// Squareness of the cross-sections: 2 an ellipse, higher harder.
    #[serde(default = "round")]
    pub exponent: f32,
    pub material: Option<String>,
    /// Gaps and balls at the joints.
    #[serde(default)]
    ball_joints: bool,
    #[serde(default)]
    scale: BTreeMap<String, Scale>,
    #[serde(default)]
    point: BTreeMap<String, PointSet>,
}

fn one() -> f32 {
    1.0
}

fn ones() -> [f32; 3] {
    [1.0; 3]
}

fn round() -> f32 {
    2.2
}

#[derive(Deserialize)]
struct Points {
    point: Vec<Point>,
}

#[derive(Deserialize)]
struct Presets {
    preset: Vec<Named>,
}

#[derive(Deserialize)]
struct Named {
    name: String,
    #[serde(flatten)]
    rest: toml::Table,
}

pub fn points() -> &'static [Point] {
    static ALL: LazyLock<Vec<Point>> = LazyLock::new(|| toml::from_str::<Points>(include_str!("../body.toml")).expect("body.toml").point);
    &ALL
}

pub fn presets() -> &'static [(String, Preset)] {
    static ALL: LazyLock<Vec<(String, Preset)>> = LazyLock::new(|| {
        let file: Presets = toml::from_str(include_str!("../presets.toml")).expect("presets.toml");
        file.preset.into_iter().map(|n| (n.name.clone(), n.rest.try_into().unwrap_or_else(|e| panic!("preset {}: {e}", n.name)))).collect()
    });
    &ALL
}

pub fn preset(name: &str) -> Option<&'static Preset> {
    presets().iter().find(|p| p.0 == name).map(|p| &p.1)
}

/// The preset every ratio is measured against: the points as written.
pub fn standard() -> &'static Preset {
    preset("standard").expect("a standard preset")
}

fn set(point: &mut Point, to: &PointSet) {
    for (slot, value) in point.radii.iter_mut().zip([to.front, to.back, to.inner, to.outer]) {
        *slot = value.unwrap_or(*slot);
    }
    point.at = to.at.unwrap_or(point.at);
    point.arch = to.arch.unwrap_or(point.arch);
}

/// The points of a body type with a character's own settings over them.
pub fn resolve(preset: &Preset, own: &BTreeMap<String, PointSet>) -> Result<Vec<Point>, String> {
    let mut out: Vec<Point> = points().to_vec();
    for point in &mut out {
        let scale = match preset.scale.get(&point.group).copied().unwrap_or_default() {
            Scale::All(k) => [k; 4],
            Scale::Four(four) => four,
        };
        for (r, k) in point.radii.iter_mut().zip(scale) {
            *r *= k;
        }
    }
    for (name, to) in preset.point.iter().chain(own) {
        let sane = [to.front, to.back, to.inner, to.outer].iter().all(|v| v.is_none_or(|v| (2.0..=400.0).contains(&v)))
            && to.at.is_none_or(|v| (-3.0..=3.0).contains(&v))
            && to.arch.is_none_or(|v| (0.0..=40.0).contains(&v));
        if !sane {
            return Err(format!("point `{name}`: radii are 2..400 mm, at -3..3, arch 0..40"));
        }
        if let Some(point) = out.iter_mut().find(|p| &p.name == name) {
            if to.on.as_ref().is_some_and(|on| on != &point.on) {
                return Err(format!("point `{name}` is on `{}` and cannot be moved to another volume", point.on));
            }
            set(point, to);
            continue;
        }
        match (to.on.as_deref(), to.at, to.front, to.back, to.inner, to.outer) {
            (Some(on), Some(at), Some(f), Some(b), Some(i), Some(o)) if chain_of(on).is_some() => out.push(Point {
                name: name.clone(),
                on: on.to_string(),
                group: on.to_string(),
                at,
                radii: [f, b, i, o],
                inner_at: None,
                outer_at: None,
                arch: to.arch.unwrap_or(0.0),
            }),
            _ => {
                let names: Vec<&str> = points().iter().map(|p| p.name.as_str()).collect();
                return Err(format!("unknown point `{name}` (a new one needs on, at, front, back, inner, outer); points are {}", names.join(", ")));
            }
        }
    }
    Ok(out)
}

/// Bone segments that one smooth loft runs through.
pub const CHAINS: [(&str, &[&str]); 4] =
    [("trunk", &["pelvis", "waist", "ribcage", "neck"]), ("arm", &["upper_arm", "forearm", "hand"]), ("leg", &["thigh", "calf"]), ("foot", &["foot"])];

pub fn chain_of(volume: &str) -> Option<usize> {
    CHAINS.iter().position(|c| c.1.contains(&volume))
}

/// A smooth curve through points, flat at its ends, that never overshoots them (Steffen's).
#[derive(Clone, Debug, Default)]
pub struct Curve(Vec<(f32, f32)>);

impl Curve {
    pub fn new(mut points: Vec<(f32, f32)>) -> Curve {
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        points.dedup_by(|a, b| a.0 - b.0 < 1e-5);
        Curve(points)
    }

    pub fn at(&self, s: f32) -> f32 {
        let p = &self.0;
        let Some(&(first, low)) = p.first() else { return 0.0 };
        let (last, high) = p[p.len() - 1];
        if s <= first {
            return low;
        }
        if s >= last {
            return high;
        }
        let i = p.partition_point(|q| q.0 <= s) - 1;
        let slope = |i: usize| {
            if i == 0 || i + 1 == p.len() {
                return 0.0;
            }
            let (h0, h1) = (p[i].0 - p[i - 1].0, p[i + 1].0 - p[i].0);
            let (d0, d1) = ((p[i].1 - p[i - 1].1) / h0, (p[i + 1].1 - p[i].1) / h1);
            if d0 * d1 <= 0.0 {
                return 0.0;
            }
            let mean = (d0 * h1 + d1 * h0) / (h0 + h1);
            d0.signum() * 2.0 * d0.abs().min(d1.abs()).min(0.5 * mean.abs())
        };
        let h = p[i + 1].0 - p[i].0;
        let t = (s - p[i].0) / h;
        let (t2, t3) = (t * t, t * t * t);
        p[i].1 * (2.0 * t3 - 3.0 * t2 + 1.0) + slope(i) * h * (t3 - 2.0 * t2 + t) + p[i + 1].1 * (3.0 * t2 - 2.0 * t3) + slope(i + 1) * h * (t3 - t2)
    }

    pub fn ends(&self) -> (f32, f32) {
        (self.0.first().map_or(0.0, |p| p.0), self.0.last().map_or(0.0, |p| p.0))
    }
}

/// The four radii and the arch along a chain, by distance in metres from its start.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    pub radii: [Curve; 4],
    pub arch: Curve,
}

impl Profile {
    /// From `(distance along the bone of each side, radii, arch)` in metres.
    pub fn new(samples: &[([f32; 4], [f32; 4], f32)]) -> Profile {
        let radii = std::array::from_fn(|k| Curve::new(samples.iter().map(|s| (s.0[k], s.1[k])).collect()));
        Profile { radii, arch: Curve::new(samples.iter().map(|s| (s.0[0], s.2)).collect()) }
    }

    pub fn at(&self, s: f32) -> [f32; 4] {
        std::array::from_fn(|k| self.radii[k].at(s))
    }

    pub fn range(&self) -> (f32, f32) {
        self.radii[0].ends()
    }
}

/// Where a point sits along a chain, side by side: front, back, inner, outer.
pub fn along(point: &Point, start: f32, length: f32) -> [f32; 4] {
    let at = |t: f32| start + t * length;
    [at(point.at), at(point.at), at(point.inner_at.unwrap_or(point.at)), at(point.outer_at.unwrap_or(point.at))]
}

/// The radius of a cross-section toward a direction with parts `front` and `outer`: quarter
/// superellipses, which meet smoothly.
pub fn reach(r: [f32; 4], front: f32, outer: f32, exponent: f32) -> f32 {
    let a = if front >= 0.0 { r[0] } else { r[1] };
    let b = if outer >= 0.0 { r[3] } else { r[2] };
    let length = (front * front + outer * outer).sqrt();
    if length < 1e-9 {
        return (a + b) / 2.0;
    }
    let (x, y) = ((front / length).abs() / a.max(1e-5), (outer / length).abs() / b.max(1e-5));
    if exponent == 2.0 {
        return 1.0 / (x * x + y * y).sqrt();
    }
    (x.powf(exponent) + y.powf(exponent)).powf(-1.0 / exponent)
}

/// The front and outer directions of a cross-section of a bone along `axis`.
pub fn frame(axis: Vec3, outer: Vec3) -> (Vec3, Vec3) {
    // A foot's bone runs forward: its "front" is the top.
    let toward = if axis.z.abs() > 0.8 { Vec3::Y } else { -Vec3::Z };
    let front = (toward - axis * axis.dot(toward)).normalize_or(Vec3::Y);
    let outer = (outer - axis * axis.dot(outer) - front * front.dot(outer)).normalize_or(front.cross(axis));
    (front, outer)
}

// ---- The mannequin ----------------------------------------------------------------------------

/// The joints of a standing figure of a body type, on the left side (x < 0).
pub struct Skeleton {
    pub joints: BTreeMap<&'static str, Vec3>,
    pub height: f32,
    head: f32,
}

impl Skeleton {
    pub fn new(preset: &Preset) -> Skeleton {
        let height = preset.height;
        let head = height / preset.heads;
        // The standard figure is 1.6 m with a head of 0.222 m; below the head it is scaled.
        let k = (height - head) / 1.378;
        let wide = height / 1.6;
        let legs = preset.legs;
        let neck = 1.325 * k;
        let hip = 0.83 * k * legs;
        // The trunk takes what the legs leave.
        let trunk = |y: f32| hip + (y - 0.83) / (1.325 - 0.83) * (neck - hip);
        let shoulder = 0.148 * wide * preset.shoulders;
        let (leg_x, knee_x, ankle_x) = (0.088 * wide * preset.hips, 0.080 * wide * preset.hips, 0.074 * wide * preset.hips);
        let at = |x: f32, y: f32, z: f32| vec3(-x, y, z);
        let shoulder_y = neck - 0.052 * k;
        let mut joints = BTreeMap::new();
        joints.insert("hips", at(0.0, trunk(0.87), 0.0));
        joints.insert("spine", at(0.0, trunk(0.95), 0.0));
        joints.insert("chest", at(0.0, trunk(1.08), 0.0));
        joints.insert("neck", at(0.0, neck, 0.0));
        joints.insert("head", at(0.0, height - head * 0.9, 0.0));
        joints.insert("UpperArm", at(shoulder, shoulder_y, 0.0));
        let out = preset.arms_out;
        joints.insert("LowerArm", at(shoulder + 0.040 * k + 0.6 * out, shoulder_y - 0.262 * k, 0.0));
        joints.insert("Hand", at(shoulder + 0.072 * k + out, shoulder_y - 0.492 * k, -0.01));
        joints.insert("MiddleProximal", at(shoulder + 0.083 * k + 1.15 * out, shoulder_y - 0.572 * k, -0.012));
        joints.insert("UpperLeg", at(leg_x, hip, 0.0));
        joints.insert("LowerLeg", at(knee_x, 0.445 * k * legs, 0.0));
        joints.insert("Foot", at(ankle_x, 0.075 * wide, 0.0));
        joints.insert("Toes", at(ankle_x, 0.02, -0.11 * wide));
        Skeleton { joints, height, head }
    }
}

/// Which joints each volume runs between.
fn bones(volume: &str) -> (&'static str, &'static str) {
    match volume {
        "pelvis" => ("hips", "spine"),
        "waist" => ("spine", "chest"),
        "ribcage" => ("chest", "neck"),
        "neck" => ("neck", "head"),
        "upper_arm" => ("UpperArm", "LowerArm"),
        "forearm" => ("LowerArm", "Hand"),
        "hand" => ("Hand", "MiddleProximal"),
        "thigh" => ("UpperLeg", "LowerLeg"),
        "calf" => ("LowerLeg", "Foot"),
        _ => ("Foot", "Toes"),
    }
}

/// A chain of bones with its cross-sections.
#[derive(Clone)]
pub struct Loft {
    pub chain: usize,
    /// Each segment's volume, ends and distance of its start along the chain.
    pub segments: Vec<(&'static str, Vec3, Vec3, f32)>,
    pub profile: Profile,
    exponent: f32,
    low: Vec3,
    high: Vec3,
}

impl Loft {
    pub fn new(chain: usize, skeleton: &Skeleton, points: &[Point], exponent: f32) -> Loft {
        let scale = skeleton.height / 1.6;
        let mut segments = Vec::new();
        let mut start = 0.0;
        for &volume in CHAINS[chain].1 {
            let (a, b) = bones(volume);
            let (mut a, mut b) = (skeleton.joints[a], skeleton.joints[b]);
            if volume == "foot" {
                // Level, from under the ankle forward.
                a.y = 0.0;
                b = vec3(a.x, 0.0, a.z - 0.11 * scale);
            }
            segments.push((volume, a, b, start));
            start += a.distance(b);
        }
        let samples: Vec<([f32; 4], [f32; 4], f32)> = points
            .iter()
            .filter_map(|p| {
                let (_, a, b, start) = segments.iter().find(|s| s.0 == p.on)?;
                Some((along(p, *start, a.distance(*b)), p.radii.map(|r| r / 1000.0 * scale), p.arch / 1000.0 * scale))
            })
            .collect();
        let profile = Profile::new(&samples);
        let widest = samples.iter().flat_map(|s| s.1).fold(0.0f32, f32::max);
        let all: Vec<Vec3> = segments.iter().flat_map(|s| [s.1, s.2]).collect();
        let (low, high) = all.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)));
        // Points may lie past the ends of their bones.
        let room = Vec3::splat(widest + 0.2 * scale);
        Loft { chain, segments, profile, exponent, low: low - room, high: high + room }
    }

    /// Where along the chain the point `name`'s distance `s` lies, and the section's axes.
    pub fn section(&self, s: f32) -> (Vec3, Vec3, Vec3) {
        let (first, last) = (0, self.segments.len() - 1);
        let i = self.segments.iter().rposition(|g| g.3 <= s).unwrap_or(first).min(last);
        let (volume, a, b, start) = self.segments[i];
        let axis = (b - a).normalize_or(Vec3::Y);
        let (front, outer) = frame(axis, if self.chain == 0 { Vec3::X } else { -Vec3::X });
        let mut centre = a + axis * (s - start);
        if volume == "foot" {
            centre.y = self.profile.radii[1].at(s);
        }
        (centre, front, outer)
    }

    /// Distance to the surface, negative inside; near enough for meshing.
    pub fn distance(&self, p: Vec3) -> f32 {
        let beyond = (self.low - p).max(p - self.high).max(Vec3::ZERO).length();
        if beyond > 0.02 {
            return beyond;
        }
        let (low, high) = self.profile.range();
        let foot = self.chain == 3;
        let mut found = f32::MAX;
        for (i, &(_, a, b, start)) in self.segments.iter().enumerate() {
            let length = a.distance(b);
            let axis = (b - a) / length.max(1e-6);
            let (from, to) = (if i == 0 { low - start } else { 0.0 }, if i + 1 == self.segments.len() { high - start } else { length });
            let t = (p - a).dot(axis);
            let on = t.clamp(from, to.max(from));
            let over = t - on;
            let s = start + on;
            let (front, outer) = frame(axis, if self.chain == 0 { Vec3::X } else { -Vec3::X });
            let mut v = p - a - axis * t;
            if foot {
                v.y = p.y - self.profile.radii[1].at(s);
            }
            // The trunk is the same on both sides.
            let (cf, mut co) = (v.dot(front), v.dot(outer));
            if self.chain == 0 {
                co = co.abs();
            }
            // A flat sole.
            let exponent = if foot && cf < 0.0 { 5.0 } else { self.exponent };
            let r = reach(self.profile.at(s), cf, co, exponent);
            let rho = (cf * cf + co * co).sqrt();
            let end = (over < 0.0 && i == 0) || (over > 0.0 && i + 1 == self.segments.len());
            // Ends of a chain are domed and close on the axis from every side. At a joint a
            // segment barely reaches past its bone, or it would bulge where the next narrows.
            // The shoulder is round; other ends flatter.
            let flat = if self.chain == 1 && i == 0 { 0.95 } else { 0.55 };
            let dome = if end { flat * self.profile.at(s).iter().sum::<f32>() / 4.0 } else { 0.008 };
            let mut d = r * (((rho / r).powi(2) + (over / dome.max(1e-4)).powi(2)).sqrt() - 1.0);
            if foot {
                // The inner side of the sole is lifted: the arch.
                let width = self.profile.radii[2].at(s).max(1e-3);
                let lift = self.profile.arch.at(s) * crate::curve::smooth(-0.2 * width, 0.7 * width, -co);
                d = d.max(lift - p.y);
            }
            found = found.min(d);
        }
        found
    }
}

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn ellipsoid(p: Vec3, centre: Vec3, radii: Vec3) -> f32 {
    let q = (p - centre) / radii;
    let l = q.length();
    // Iq's bound.
    if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (q / radii).length() }
}

/// A triangle: positions and normals of its corners.
pub type Face = ([Vec3; 3], [Vec3; 3]);

/// A whole figure, or one leg of it, as a distance field.
pub struct Mannequin {
    pub skeleton: Skeleton,
    pub lofts: [Loft; 4],
    chest: [f32; 3],
    ball_joints: bool,
    /// All of it (0), the left leg and foot (1), or the foot (2).
    part: u8,
}

impl Mannequin {
    pub fn new(preset: &Preset, points: &[Point]) -> Mannequin {
        let skeleton = Skeleton::new(preset);
        let lofts = std::array::from_fn(|i| Loft::new(i, &skeleton, points, preset.exponent));
        Mannequin { skeleton, lofts, chest: preset.chest, ball_joints: preset.ball_joints, part: 0 }
    }

    /// The left leg and foot alone.
    pub fn leg(preset: &Preset, points: &[Point]) -> Mannequin {
        Mannequin { part: 1, ..Mannequin::new(preset, points) }
    }

    /// The left foot alone.
    pub fn foot(preset: &Preset, points: &[Point]) -> Mannequin {
        Mannequin { part: 2, ..Mannequin::new(preset, points) }
    }

    /// Cut a gap across a limb at a joint and set a ball in it.
    fn joint(&self, d: f32, p: Vec3, loft: usize, name: &str, size: f32) -> f32 {
        if !self.ball_joints {
            return d;
        }
        let j = self.skeleton.joints[name];
        let segments = &self.lofts[loft].segments;
        let (_, a, b, start) = *segments.iter().find(|s| s.1.distance(j) < 1e-4).unwrap_or(&segments[segments.len() - 1]);
        let axis = (b - a).normalize_or(Vec3::Y);
        let s = start + (j - a).dot(axis);
        let r = self.lofts[loft].profile.at(s).iter().sum::<f32>() / 4.0;
        let near = (p - j).length() < r * 2.0;
        let cut = if near { d.max(0.008 - (p - j).dot(axis).abs()) } else { d };
        cut.min((p - j).length() - r * size)
    }

    pub fn distance(&self, p: Vec3) -> f32 {
        let [trunk, arm, leg, foot] = &self.lofts;
        let k = if self.ball_joints { 0.004 } else { 1.0 };
        let blend = |wide: f32| wide.min(k);
        // The right side is the left one mirrored.
        let q = if self.part > 0 { p } else { vec3(-p.x.abs(), p.y, p.z) };
        let mut leg_d = leg.distance(q);
        let mut foot_d = foot.distance(q);
        leg_d = self.joint(leg_d, q, 2, "LowerLeg", 0.86);
        leg_d = self.joint(leg_d, q, 2, "Foot", 0.9);
        foot_d = foot_d.max(-q.y);
        if self.part == 2 {
            return foot_d;
        }
        let low = smin(leg_d, foot_d, blend(0.022));
        if self.part == 1 {
            return low;
        }
        let j = &self.skeleton.joints;
        let scale = self.skeleton.height / 1.6;
        let mut body = trunk.distance(p);
        if self.chest.iter().all(|&c| c > 0.0) {
            let radii = vec3(0.058, 0.060, 0.050) * Vec3::from(self.chest) * scale;
            let y = j["chest"].y + 0.058 * scale;
            // A broad flat chest sits wider and further in.
            let out = 0.058 * scale * (0.5 + 0.5 * self.chest[0]);
            let front = scale * (0.040 + 0.020 * self.chest[2].min(1.4));
            body = smin(body, ellipsoid(q, vec3(-out, y, -front), radii), blend(0.045));
        }
        if self.ball_joints {
            body = body.max(0.007 - (p.y - j["spine"].y - 0.03).abs());
        }
        let mut arm_d = arm.distance(q);
        arm_d = self.joint(arm_d, q, 1, "UpperArm", 0.95);
        arm_d = self.joint(arm_d, q, 1, "LowerArm", 0.95);
        arm_d = self.joint(arm_d, q, 1, "Hand", 0.9);
        let head = self.skeleton.head;
        let centre = vec3(0.0, self.skeleton.height - head * 0.5, -0.004);
        let skull = ellipsoid(p, centre, vec3(head * 0.355, head * 0.5, head * 0.42));
        let jaw = ellipsoid(p, centre + vec3(0.0, -head * 0.2, -head * 0.07), vec3(head * 0.25, head * 0.27, head * 0.30));
        body = smin(body, smin(skull, jaw, 0.03), blend(0.018));
        // Each side joins the trunk smoothly but never the other side.
        smin(smin(body, low, blend(0.030)), arm_d, blend(0.018))
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        if self.part > 0 {
            let (hip, toe) = (self.skeleton.joints["UpperLeg"], self.skeleton.joints["Toes"]);
            let top = if self.part == 2 { 0.14 } else { hip.y + 0.08 };
            return (vec3(hip.x - 0.16, -0.01, toe.z - 0.14), vec3(hip.x + 0.16, top, 0.20));
        }
        let wide = self.skeleton.joints["Hand"].x.abs() + 0.12;
        (vec3(-wide, -0.01, -0.28), vec3(wide, self.skeleton.height + 0.02, 0.22))
    }

    /// The surface as triangles (positions and normals), by marching tetrahedra on a grid of
    /// `step` metres, and the volume inside in cubic metres.
    pub fn mesh(&self, step: f32) -> (Vec<Face>, f32) {
        let (low, high) = self.bounds();
        let count = ((high - low) / step).ceil().as_uvec3() + glam::UVec3::ONE;
        let (nx, ny, nz) = (count.x as usize, count.y as usize, count.z as usize);
        let at = |x: usize, y: usize, z: usize| low + vec3(x as f32, y as f32, z as f32) * step;
        let mut field = vec![0.0f32; nx * ny * nz];
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|scope| {
            for (number, slab) in field.chunks_mut(nx * ny * nz.div_ceil(workers)).enumerate() {
                scope.spawn(move || {
                    for (i, value) in slab.iter_mut().enumerate() {
                        let z = number * nz.div_ceil(workers) + i / (nx * ny);
                        // A hair off zero, so no vertex lands exactly on a grid node.
                        let d = self.distance(at(i % nx, i / nx % ny, z));
                        *value = if d == 0.0 { 1e-7 } else { d };
                    }
                });
            }
        });
        let inside = field.iter().filter(|&&d| d < 0.0).count() as f32 * step * step * step;
        let normal = |p: Vec3| {
            let h = 0.0015;
            let d = |v: Vec3| self.distance(p + v) - self.distance(p - v);
            vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y)
        };
        // Six tetrahedra round the diagonal of each cell, corners numbered by bits.
        const TETRAHEDRA: [[usize; 4]; 6] = [[0, 1, 3, 7], [0, 3, 2, 7], [0, 2, 6, 7], [0, 6, 4, 7], [0, 4, 5, 7], [0, 5, 1, 7]];
        let mut found: Vec<[Vec3; 3]> = Vec::new();
        for z in 0..nz - 1 {
            for y in 0..ny - 1 {
                for x in 0..nx - 1 {
                    let corner = |c: usize| (x + (c & 1), y + (c >> 1 & 1), z + (c >> 2 & 1));
                    let value: [f32; 8] = std::array::from_fn(|c| {
                        let (x, y, z) = corner(c);
                        field[(z * ny + y) * nx + x]
                    });
                    if value.iter().all(|&v| v < 0.0) || value.iter().all(|&v| v > 0.0) {
                        continue;
                    }
                    let place = |c: usize| {
                        let (x, y, z) = corner(c);
                        at(x, y, z)
                    };
                    for tet in TETRAHEDRA {
                        let (inner, outer): (Vec<usize>, Vec<usize>) = tet.iter().partition(|&&c| value[c] < 0.0);
                        let cut = |a: usize, b: usize| place(a).lerp(place(b), value[a] / (value[a] - value[b]));
                        match (inner.len(), outer.len()) {
                            (1, 3) => found.push([cut(inner[0], outer[0]), cut(inner[0], outer[1]), cut(inner[0], outer[2])]),
                            (3, 1) => found.push([cut(inner[0], outer[0]), cut(inner[1], outer[0]), cut(inner[2], outer[0])]),
                            (2, 2) => {
                                let q = [cut(inner[0], outer[0]), cut(inner[0], outer[1]), cut(inner[1], outer[1]), cut(inner[1], outer[0])];
                                found.push([q[0], q[1], q[2]]);
                                found.push([q[0], q[2], q[3]]);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        let mut out = vec![([Vec3::ZERO; 3], [Vec3::ZERO; 3]); found.len()];
        std::thread::scope(|scope| {
            let each = found.len().div_ceil(workers).max(1);
            for (from, to) in found.chunks(each).zip(out.chunks_mut(each)) {
                scope.spawn(move || {
                    for (t, slot) in from.iter().zip(to) {
                        let mut p = *t;
                        let mut n = p.map(normal);
                        if (p[1] - p[0]).cross(p[2] - p[0]).dot(n[0] + n[1] + n[2]) < 0.0 {
                            p.swap(1, 2);
                            n.swap(1, 2);
                        }
                        *slot = (p, n);
                    }
                });
            }
        });
        (out, inside)
    }
}

/// The distance round a cross-section.
pub fn girth(r: [f32; 4], exponent: f32) -> f32 {
    let at = |i: usize| {
        let a = i as f32 / 180.0 * std::f32::consts::TAU;
        glam::vec2(a.cos(), a.sin()) * reach(r, a.cos(), a.sin(), exponent)
    };
    (0..180).map(|i| at(i).distance(at(i + 1))).sum()
}
