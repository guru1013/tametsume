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

/// A muscle or a fold of fat on the mannequin: a smooth swell of the surface, with no edge.
/// An avatar has its own mesh and does not take these.
#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Form {
    /// What it is, for whoever reads the file.
    pub name: String,
    /// The volume it is on and how far along that bone.
    on: String,
    at: f32,
    /// Which way round the section: [toward the front, toward the outer side].
    toward: [f32; 2],
    /// Millimetres on a 1.6 m figure it reaches: [along the bone, round it, into it].
    size: [f32; 3],
    /// How far it stands out of the surface, millimetres.
    out: f32,
    /// Its reach back along the bone as a part of its reach on, for a sharper edge there.
    #[serde(default = "one")]
    under: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    /// Metres, and how many head heights that is.
    pub height: f32,
    pub heads: f32,
    /// Times the standard shoulder joint spacing (0.135 of the height) and hip joint spacing.
    #[serde(default = "one")]
    shoulders: f32,
    #[serde(default = "one")]
    hips: f32,
    /// Heights of the hip and knee joints as parts of the height.
    #[serde(default = "hip_joint")]
    pub hip_joint: f32,
    #[serde(default = "knee_joint")]
    pub knee_joint: f32,
    /// Times the standard arm length (0.36 of the height from shoulder to fingertip).
    #[serde(default = "one")]
    arm: f32,
    /// Times the standard neck length, taken out of the trunk.
    #[serde(default = "one")]
    neck: f32,
    #[serde(default)]
    form: Vec<Form>,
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

fn hip_joint() -> f32 {
    0.55
}

fn knee_joint() -> f32 {
    0.32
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
    /// Swells every body type has, such as the buttocks behind each thigh root.
    #[serde(default)]
    form: Vec<Form>,
}

/// Swells of the mannequin that every body type has.
pub fn base_forms() -> &'static [Form] {
    static ALL: LazyLock<Vec<Form>> = LazyLock::new(|| toml::from_str::<Points>(include_str!("../body.toml")).expect("body.toml").form);
    &ALL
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

/// A preset written out, for trying one that is not in the file.
pub fn preset_from(text: &str) -> Result<Preset, String> {
    toml::from_str(text).map_err(|e| e.to_string())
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

/// Metres from under the ankle to the ball of the foot, on a 1.6 m figure.
const FOOT: f32 = 0.093;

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
        let neck = 1.325 * k - (height - head * 0.9 - 1.325 * k) * (preset.neck - 1.0);
        let hip = preset.hip_joint * height;
        // The trunk takes what the legs leave.
        let trunk = |y: f32| hip + (y - 0.83) / (1.325 - 0.83) * (neck - hip);
        let shoulder = 0.0675 * height * preset.shoulders;
        // Arms are short in drawn figures: 0.36 of the height to the fingertip.
        let a = 0.84 * preset.arm;
        let (leg_x, knee_x, ankle_x) = (0.080 * wide * preset.hips, 0.074 * wide * preset.hips, 0.070 * wide * preset.hips);
        let at = |x: f32, y: f32, z: f32| vec3(-x, y, z);
        let shoulder_y = neck - 0.040 * k;
        let mut joints = BTreeMap::new();
        joints.insert("hips", at(0.0, trunk(0.885), 0.0));
        joints.insert("spine", at(0.0, trunk(0.97), 0.0));
        joints.insert("chest", at(0.0, trunk(1.13), 0.0));
        joints.insert("neck", at(0.0, neck, 0.0));
        joints.insert("head", at(0.0, height - head * 0.9, 0.0));
        joints.insert("UpperArm", at(shoulder, shoulder_y, 0.0));
        let out = preset.arms_out;
        joints.insert("LowerArm", at(shoulder + 0.040 * k * a + 0.6 * out, shoulder_y - 0.262 * k * a, 0.0));
        joints.insert("Hand", at(shoulder + 0.072 * k * a + out, shoulder_y - 0.492 * k * a, -0.01));
        joints.insert("MiddleProximal", at(shoulder + 0.083 * k * a + 1.15 * out, shoulder_y - 0.572 * k * a, -0.012));
        joints.insert("UpperLeg", at(leg_x, hip, 0.0));
        joints.insert("LowerLeg", at(knee_x, preset.knee_joint * height, 0.0));
        joints.insert("Foot", at(ankle_x, 0.055 * height, 0.0));
        joints.insert("Toes", at(ankle_x, 0.02, -FOOT * wide));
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
                b = vec3(a.x, 0.0, a.z - FOOT * scale);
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
            // The trunk's underside is flat between the legs.
            let flat = match (self.chain, i) {
                (1, 0) => 1.1,
                (0, 0) => 0.5,
                _ => 0.55,
            };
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

/// A form placed on the left side of a mannequin.
struct Placed {
    centre: Vec3,
    axes: [Vec3; 3],
    radii: Vec3,
    out: f32,
    under: f32,
}

impl Placed {
    fn new(form: &Form, lofts: &[Loft; 4], scale: f32) -> Option<Placed> {
        let chain = chain_of(&form.on)?;
        let loft = &lofts[chain];
        let &(_, a, b, start) = loft.segments.iter().find(|s| s.0 == form.on)?;
        let s = start + form.at * a.distance(b);
        let (centre, front, mut outer) = loft.section(s);
        // Forms are placed on the left (x < 0); the trunk's frame faces the other way.
        if chain == 0 {
            outer = -outer;
        }
        let toward = (front * form.toward[0] + outer * form.toward[1]).normalize_or(front);
        let r = reach(loft.profile.at(s), toward.dot(front), toward.dot(outer), loft.exponent);
        let axis = (b - a).normalize_or(Vec3::Y);
        let radii = Vec3::from(form.size) / 1000.0 * scale;
        let axes = [axis, axis.cross(toward).normalize_or(Vec3::X), toward];
        Some(Placed { centre: centre + toward * r, axes, radii, out: form.out / 1000.0 * scale, under: form.under })
    }

    /// How far the surface is moved out at `p`: all of `out` at the middle, nothing at the
    /// edge, smooth between.
    fn swell(&self, p: Vec3) -> f32 {
        let v = p - self.centre;
        let mut q = vec3(v.dot(self.axes[0]), v.dot(self.axes[1]), v.dot(self.axes[2])) / self.radii;
        if q.x < 0.0 {
            q.x /= self.under;
        }
        let w = (1.0 - q.length_squared()).max(0.0);
        self.out * w * w * (3.0 - 2.0 * w)
    }
}

/// A rod from `a` to `b` with round ends of radii `r` and `s`.
fn rod(p: Vec3, a: Vec3, b: Vec3, r: f32, s: f32) -> f32 {
    let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
    (p - a.lerp(b, t)).length() - (r + (s - r) * t)
}

/// A hand hanging with the palm to the thigh: palm, four fingers apart, and a thumb in front.
struct Hand {
    wrist: Vec3,
    /// Along the hand, toward the front (the thumb) and out from the body.
    axes: [Vec3; 3],
    /// Half the palm's width and thickness, and the figure's scale.
    wide: f32,
    thick: f32,
    scale: f32,
}

impl Hand {
    fn distance(&self, p: Vec3) -> f32 {
        let v = p - self.wrist;
        let q = vec3(v.dot(self.axes[0]), v.dot(self.axes[1]), v.dot(self.axes[2]));
        let (s, w, t) = (self.scale, self.wide, self.thick);
        // A rounded slab, narrower at the wrist.
        let width = w * (0.78 + 0.22 * (q.x / (0.06 * s)).clamp(0.0, 1.0));
        let half = vec3(0.045 * s, width, t);
        let round = t * 0.9;
        let d = (q - vec3(0.038 * s, 0.0, 0.0)).abs() - (half - Vec3::splat(round));
        let palm = d.max(Vec3::ZERO).length() + d.max_element().min(0.0) - round;
        let mut fingers = f32::MAX;
        for (place, length) in [(0.76, 0.060), (0.26, 0.068), (-0.25, 0.065), (-0.74, 0.050)] {
            let root = vec3(0.072 * s, place * w, 0.0);
            let tip = root + vec3(length * s, place * 0.10 * w, -0.010 * s);
            fingers = fingers.min(rod(q, root, tip, w * 0.232, w * 0.185));
        }
        let thumb = rod(q, vec3(0.020 * s, w * 0.68, -0.002 * s), vec3(0.076 * s, w * 1.50, -0.012 * s), t * 0.82, w * 0.205);
        smin(palm, fingers.min(thumb), 0.005 * s)
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let room = Vec3::splat(0.07 * self.scale);
        let tip = self.wrist + self.axes[0] * 0.15 * self.scale;
        (self.wrist.min(tip) - room, self.wrist.max(tip) + room)
    }
}

/// The toes of a left foot, from the ball forward, resting on the floor.
struct Toes {
    /// The middle of the ball, on the floor.
    ball: Vec3,
    /// Times the standard foot's width.
    scale: f32,
}

impl Toes {
    fn distance(&self, p: Vec3) -> f32 {
        let q = (p - self.ball) / vec3(self.scale, self.scale, self.scale * FOOT / 0.11);
        let mut d = f32::MAX;
        // (toward the middle line, radius, how far past the ball)
        for (x, r, length) in [(0.028, 0.0148, 0.050), (0.0055, 0.0100, 0.048), (-0.0125, 0.0094, 0.041), (-0.0285, 0.0089, 0.034), (-0.0430, 0.0083, 0.026)] {
            d = d.min(rod(q, vec3(x * 0.92, r + 0.002, 0.016), vec3(x, r, -length), r + 0.001, r));
        }
        (d * self.scale).max(-p.y)
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let k = self.scale;
        (self.ball + vec3(-0.07, -0.006, -0.07) * k, self.ball + vec3(0.07, 0.045, 0.04) * k)
    }
}

/// How far the trunk and a thigh melt into each other. A smooth union swells by a quarter of
/// this where the two surfaces lie together, which shows as a lump on the hip if it is wide.
const HIP_BLEND: f32 = 0.016;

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
    forms: Vec<Placed>,
    hand: Hand,
    ball_joints: bool,
    /// All of it (0), the left leg and foot (1), or the foot (2).
    part: u8,
    /// The surface displaced, for soft regions in motion.
    pub warp: Option<crate::softmotion::Warp>,
}

impl Mannequin {
    /// The point of the surface furthest to the front (or back) at sideways position `x`
    /// within the heights `ys`.
    pub fn surface_extreme(&self, x: f32, ys: (f32, f32), front: bool) -> Vec3 {
        let sign = if front { -1.0 } else { 1.0 };
        let mut best = vec3(x, ys.0, 0.0);
        for i in 0..=40 {
            let y = ys.0 + (ys.1 - ys.0) * i as f32 / 40.0;
            let mut z: f32 = sign * 0.3;
            while self.field(vec3(x, y, z), 0) > 0.0 && z * sign > -0.1 {
                z -= sign * 0.001;
            }
            if best.z == 0.0 || z * sign > best.z * sign {
                best = vec3(x, y, z);
            }
        }
        best
    }

    pub fn new(preset: &Preset, points: &[Point]) -> Mannequin {
        let skeleton = Skeleton::new(preset);
        let lofts = std::array::from_fn(|i| Loft::new(i, &skeleton, points, preset.exponent));
        let forms = base_forms().iter().chain(&preset.form).filter_map(|f| Placed::new(f, &lofts, skeleton.height / 1.6)).collect();
        let hand = Mannequin::hand_of(&skeleton, &lofts);
        Mannequin { skeleton, lofts, chest: preset.chest, forms, hand, ball_joints: preset.ball_joints, part: 0, warp: None }
    }

    fn hand(&self) -> &Hand {
        &self.hand
    }

    fn hand_of(skeleton: &Skeleton, lofts: &[Loft; 4]) -> Hand {
        let (wrist, knuckle) = (skeleton.joints["Hand"], skeleton.joints["MiddleProximal"]);
        let along = (knuckle - wrist).normalize_or(-Vec3::Y);
        let (front, outer) = frame(along, -Vec3::X);
        // A relaxed arm turns the back of the hand a little forward, which shows its width.
        let (sin, cos) = 35f32.to_radians().sin_cos();
        let (front, outer) = (front * cos - outer * sin, outer * cos + front * sin);
        let (_, a, b, start) = lofts[1].segments[2];
        let r = lofts[1].profile.at(start + 0.45 * a.distance(b));
        Hand { wrist, axes: [along, front, outer], wide: (r[0] + r[1]) / 2.0 * 1.08, thick: (r[2] + r[3]) / 2.0 * 0.92, scale: skeleton.height / 1.6 * 1.05 }
    }

    /// Where the foot ends and the toes begin, toward the front.
    fn ball_line(&self) -> f32 {
        self.skeleton.joints["Foot"].z - 1.07 * FOOT * self.skeleton.height / 1.6
    }

    fn toes(&self) -> Toes {
        let foot = &self.lofts[3];
        let (_, a, b, start) = foot.segments[0];
        let r = foot.profile.at(start + 1.02 * a.distance(b));
        let x = self.skeleton.joints["Foot"].x + (r[2] - r[3]) / 2.0;
        Toes { ball: vec3(x, 0.0, self.ball_line()), scale: (r[2] + r[3]) / 2.0 / 0.0455 }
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

    /// Distance to the head, trunk and limbs of `part`, with the swells on them; hands and toes
    /// are made apart.
    pub fn field(&self, p: Vec3, part: u8) -> f32 {
        let p = match &self.warp {
            Some(warp) if part == 0 => warp.apply(p),
            _ => p,
        };
        let q = if part == 1 || part == 2 { p } else { vec3(-(p.x * p.x + 2.5e-4).sqrt(), p.y, p.z) };
        let d = self.bare(p, part);
        // Swells move the surface wherever it is, so they never end in an edge on one volume.
        if d > 0.08 { d } else { self.forms.iter().fold(d, |d, f| d - f.swell(q)) }
    }

    fn bare(&self, p: Vec3, part: u8) -> f32 {
        let [trunk, arm, leg, foot] = &self.lofts;
        let k = if self.ball_joints { 0.004 } else { 1.0 };
        let blend = |wide: f32| wide.min(k);
        // The right side is the left one mirrored.
        let q = if part == 1 || part == 2 { p } else { vec3(-p.x.abs(), p.y, p.z) };
        let mut leg_d = leg.distance(q);
        let mut foot_d = foot.distance(q);
        leg_d = self.joint(leg_d, q, 2, "LowerLeg", 0.86);
        leg_d = self.joint(leg_d, q, 2, "Foot", 0.9);
        foot_d = foot_d.max(-q.y).max(self.ball_line() - q.z);
        if part == 2 {
            return foot_d;
        }
        let low = smin(leg_d, foot_d, blend(0.022));
        if part == 1 {
            return low;
        }
        // 3: everything but the arms.
        let j = &self.skeleton.joints;
        let scale = self.skeleton.height / 1.6;
        let mut body = trunk.distance(p);
        if self.chest.iter().all(|&c| c > 0.0) {
            let radii = vec3(0.058, 0.060, 0.050) * Vec3::from(self.chest) * scale;
            let y = j["chest"].y + 0.058 * scale;
            // A broad flat chest sits wider and further in.
            let out = 0.058 * scale * (0.5 + 0.5 * self.chest[0]);
            let front = scale * (0.040 + 0.020 * self.chest[2].min(1.4));
            body = smin(body, ellipsoid(vec3(-(p.x * p.x + 7.0e-4).sqrt(), q.y, q.z), vec3(-out, y, -front), radii), blend(0.12));
        }
                if self.ball_joints {
            body = body.max(0.007 - (p.y - j["spine"].y - 0.03).abs());
        }
        if part == 3 {
            let head = self.skeleton.head;
            let centre = vec3(0.0, self.skeleton.height - head * 0.5, -0.004);
            return smin(smin(body, ellipsoid(p, centre, vec3(head * 0.355, head * 0.5, head * 0.42)), blend(0.018)), low, blend(HIP_BLEND));
        }
        let hand = self.hand();
        let mut arm_d = arm.distance(q).max((q - hand.wrist).dot(hand.axes[0]) - 0.012);
        arm_d = self.joint(arm_d, q, 1, "UpperArm", 0.95);
        arm_d = self.joint(arm_d, q, 1, "LowerArm", 0.95);
        arm_d = self.joint(arm_d, q, 1, "Hand", 0.9);
        let head = self.skeleton.head;
        let centre = vec3(0.0, self.skeleton.height - head * 0.5, -0.004);
        let skull = ellipsoid(p, centre, vec3(head * 0.355, head * 0.5, head * 0.42));
        let jaw = ellipsoid(p, centre + vec3(0.0, -head * 0.2, -head * 0.07), vec3(head * 0.25, head * 0.27, head * 0.30));
        body = smin(body, smin(skull, jaw, 0.03), blend(0.018));
        // Each side joins the trunk smoothly but never the other side.
        // Wider at the top of the shoulder, or a notch is left between the slope and the arm.
        // Only there: far from the arm its distance is rough, and a wide blend would show it.
        let joint = j["UpperArm"];
        let near = 1.0 - crate::curve::smooth(0.06, 0.13, (q - joint).length());
        let shoulder = 0.018 + 0.032 * near * crate::curve::smooth(joint.y - 0.05, joint.y, p.y);
        smin(smin(body, low, blend(HIP_BLEND)), arm_d, blend(shoulder))
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        if self.part == 1 || self.part == 2 {
            let (hip, toe) = (self.skeleton.joints["UpperLeg"], self.skeleton.joints["Toes"]);
            let top = if self.part == 2 { 0.14 } else { hip.y + 0.08 };
            return (vec3(hip.x - 0.16, -0.01, toe.z - 0.14), vec3(hip.x + 0.16, top, 0.20));
        }
        let wide = self.skeleton.joints["Hand"].x.abs() + 0.12;
        (vec3(-wide, -0.01, -0.28), vec3(wide, self.skeleton.height + 0.02, 0.22))
    }

    /// The surface as triangles (positions and normals) on a grid of `step` metres, and the
    /// volume inside in cubic metres. Hands and toes are meshed apart, much finer.
    pub fn mesh(&self, step: f32) -> (Vec<Face>, f32) {
        let (mut faces, mut volume) = march(&|p| self.field(p, self.part), self.bounds(), step);
        let whole = self.part == 0;
        let fine = step.min(0.0018);
        let toes = self.toes();
        let mut pieces = vec![march(&|p| toes.distance(p), toes.bounds(), fine)];
        if whole {
            let hand = self.hand();
            pieces.push(march(&|p| hand.distance(p), hand.bounds(), fine));
        }
        for (mut piece, inside) in pieces {
            if whole {
                let mirror = |v: Vec3| vec3(-v.x, v.y, v.z);
                let other: Vec<Face> = piece.iter().map(|(p, n)| ([mirror(p[0]), mirror(p[2]), mirror(p[1])], [mirror(n[0]), mirror(n[2]), mirror(n[1])])).collect();
                piece.extend(other);
                volume += inside;
            }
            volume += inside;
            faces.extend(piece);
        }
        (faces, volume)
    }
}

/// Marching tetrahedra over the box `(low, high)`.
fn march(field_at: &(dyn Fn(Vec3) -> f32 + Sync), (low, high): (Vec3, Vec3), step: f32) -> (Vec<Face>, f32) {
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
                        let d = field_at(at(i % nx, i / nx % ny, z));
                        *value = if d == 0.0 { 1e-7 } else { d };
                    }
                });
            }
        });
        let inside = field.iter().filter(|&&d| d < 0.0).count() as f32 * step * step * step;
        let normal = |p: Vec3| {
            let h = 0.0015;
            let d = |v: Vec3| field_at(p + v) - field_at(p - v);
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

// ---- Judging the outline -----------------------------------------------------------------------

/// A place where an outline does something no drawn figure does.
#[derive(Debug)]
pub struct Flaw {
    /// Which outline: `side` (seen from the front), `inner_leg`, `back` or `front`.
    pub edge: &'static str,
    pub place: &'static str,
    pub height_m: f32,
    /// `corner` (turns too sharply) or `ripple` (turns one way and straight back).
    pub kind: &'static str,
    pub degrees: f32,
}

/// Millimetres between the heights an outline is read at.
const ROW: f32 = 0.004;

impl Mannequin {
    /// Head, trunk and legs as outlines `(edge, lowest height, extent per row)`; the arms are
    /// left off, as they hide the trunk.
    pub fn outlines(&self) -> Vec<(&'static str, f32, Vec<f32>)> {
        let j = &self.skeleton.joints;
        let (ankle, shoulder) = (j["Foot"].y, j["UpperArm"].y);
        // How far out the surface reaches along `direction` on one line, if past `beyond`.
        let line = |from: Vec3, direction: Vec3, beyond: f32| {
            let (mut a, mut last) = (0.34, 0.34);
            let floor = beyond.max(-0.02);
            loop {
                let d = self.field(from + direction * a, 3);
                if d < 0.0 {
                    let (mut inside, mut outside) = (a, last);
                    for _ in 0..9 {
                        let middle = (inside + outside) / 2.0;
                        if self.field(from + direction * middle, 3) < 0.0 { inside = middle } else { outside = middle }
                    }
                    return Some(inside);
                }
                // The floor itself is tried last, so nothing just past it is stepped over.
                if a <= floor {
                    return None;
                }
                last = a;
                a = (a - (d * 0.5).clamp(0.002, 0.02)).max(floor);
            }
        };
        // The furthest over lines offset along `across`, then closer about the best of them.
        let reach = |y: f32, direction: Vec3, across: Vec3| {
            let at = |offset: f32| vec3(0.0, y, 0.0) + across * offset;
            let (mut best, mut offset) = (f32::MIN, 0.0);
            for i in -24..=24 {
                if let Some(a) = line(at(i as f32 * 0.008), direction, best)
                    && a > best
                {
                    (best, offset) = (a, i as f32 * 0.008);
                }
            }
            for step in [0.002, 0.0005] {
                let centre = offset;
                for i in -4..=4 {
                    if let Some(a) = line(at(centre + i as f32 * step), direction, best - 0.001)
                        && a > best
                    {
                        (best, offset) = (a, centre + i as f32 * step);
                    }
                }
            }
            best
        };
        // The inner side of the left leg: how near the middle it comes.
        let inner = |y: f32| {
            let mut nearest = 0.2f32;
            for i in -40..=40 {
                let at = |a: f32| vec3(-a, y, i as f32 * 0.002);
                let (mut a, mut last) = (0.0, 0.0);
                loop {
                    let d = self.field(at(a), 3);
                    if d < 0.0 {
                        let (mut outside, mut inside) = (last, a);
                        for _ in 0..8 {
                            let middle = (inside + outside) / 2.0;
                            if self.field(at(middle), 3) < 0.0 { inside = middle } else { outside = middle }
                        }
                        nearest = nearest.min(inside);
                        break;
                    }
                    if a >= nearest {
                        break;
                    }
                    last = a;
                    a = (a + (d * 0.5).clamp(0.002, 0.02)).min(nearest);
                }
            }
            nearest
        };
        let rows = |from: f32, to: f32, read: &dyn Fn(f32) -> f32| (0..=((to - from) / ROW) as usize).map(|i| read(from + i as f32 * ROW)).collect();
        let low = ankle + 0.05;
        vec![
            ("side", low, rows(low, shoulder - 0.06, &|y| reach(y, -Vec3::X, Vec3::Z))),
            // Up to where the legs meet.
            ("inner_leg", low, rows(low, self.crotch_ratio() * self.skeleton.height - 0.03, &inner)),
            ("back", low, rows(low, shoulder, &|y| reach(y, Vec3::Z, Vec3::X))),
            ("front", low, rows(low, shoulder, &|y| reach(y, -Vec3::Z, Vec3::X))),
        ]
    }

    /// How high the crotch is as a part of the figure's height: where the trunk's underside
    /// meets the midline between the legs, seen from the front.
    pub fn crotch_ratio(&self) -> f32 {
        let seen = |y: f32| (-15..=15).map(|i| self.field(vec3(0.0, y, i as f32 * 0.01), 3)).fold(f32::MAX, f32::min);
        let top = self.skeleton.joints["UpperLeg"].y + 0.05;
        let (mut low, mut y) = (0.25f32, 0.25f32);
        while y < top && seen(y) >= 0.0 {
            low = y;
            y += 0.002;
        }
        for _ in 0..8 {
            let middle = (low + y) / 2.0;
            if seen(middle) >= 0.0 { low = middle } else { y = middle }
        }
        y / self.skeleton.height
    }

    /// What the built figure measures, as parts of its height unless it says otherwise (see
    /// `proportions.toml`): from its joints and its outlines, not from the preset's numbers.
    pub fn proportions(&self) -> Vec<(&'static str, f32)> {
        let j = &self.skeleton.joints;
        let h = self.skeleton.height;
        let head = self.skeleton.head;
        let scale = h / 1.6;
        let hand = self.hand();
        let tip = 0.147 * hand.scale;
        let arm = j["UpperArm"].distance(j["LowerArm"]) + j["LowerArm"].distance(j["Hand"]) + tip;
        let (hip, knee, ankle) = (j["UpperLeg"].y, j["LowerLeg"].y, j["Foot"].y);
        // Widths over the outline seen from the front: whole figure width is twice the half.
        let side = self.outlines().into_iter().find(|o| o.0 == "side").expect("a side outline");
        let band = |from: f32, to: f32, pick: fn(f32, f32) -> f32, start: f32| {
            side.2.iter().enumerate().filter(|(i, _)| (from..=to).contains(&(side.1 + *i as f32 * ROW))).fold(start, |a, (_, v)| pick(a, *v))
        };
        let hips = 2.0 * band(0.45 * h, 0.62 * h, f32::max, 0.0);
        let waist = 2.0 * band(hip + 0.05 * h, j["chest"].y, f32::min, f32::MAX);
        // Height of the narrowest place between the hips and the ribs.
        let waist_y = side.2.iter().enumerate()
            .map(|(i, v)| (side.1 + i as f32 * ROW, *v))
            .filter(|(y, _)| (hip + 0.05 * h..=j["chest"].y).contains(y))
            .fold((0.0f32, f32::MAX), |a, b| if b.1 < a.1 { b } else { a }).0;
        let crotch = self.crotch_ratio();
        let shoulder_y = j["UpperArm"].y / h;
        let toes = self.toes();
        let heel = j["Foot"].z + 0.34 * FOOT * scale;
        let foot = heel - (self.ball_line() - 0.065 * toes.scale);
        // The instep: the top of the foot just in front of the ankle, over the foot's length.
        let top_at = |z: f32| {
            let mut y = 0.16 * scale;
            while y > 0.0 && self.field(vec3(j["Foot"].x, y, z), 3) >= 0.0 {
                y -= 0.001;
            }
            y
        };
        let instep = (0..8).map(|i| top_at(j["Foot"].z - (0.04 + 0.008 * i as f32) * scale)).fold(0.0f32, f32::max);
        // Ankle width over calf width from the front: the outer edge less the inner edge.
        let inner = self.outlines().into_iter().find(|o| o.0 == "inner_leg").expect("an inner outline");
        let width = |y: f32| {
            let i = (((y - inner.1) / ROW).round() as usize).min(inner.2.len() - 1);
            let o = (((y - side.1) / ROW).round() as usize).min(side.2.len() - 1);
            side.2[o] - inner.2[i]
        };
        let calf_w = (0..20).map(|i| width(ankle + 0.12 * scale + i as f32 * ROW)).fold(0.0f32, f32::max);
        let ankle_w = (0..12).map(|i| width(ankle + 0.02 * scale + i as f32 * ROW)).fold(f32::MAX, f32::min);
        vec![
            ("instep", instep / foot),
            ("ankle_calf", ankle_w / calf_w),
            ("heads", h / head),
            ("crotch", self.crotch_ratio()),
            ("hip", hip / h),
            ("knee", knee / h),
            ("shoulder", 2.0 * j["UpperArm"].x.abs() / h),
            ("hip_width", hips / h),
            ("waist_hip", waist / hips),
            ("thigh_shin", (hip - knee) / (knee - ankle)),
            ("arm", arm / h),
            ("neck", (h - head - j["UpperArm"].y) / h),
            ("shoulder_height", shoulder_y),
            ("waist_height", waist_y / h),
            ("shoulder_waist", shoulder_y - waist_y / h),
            ("waist_crotch", waist_y / h - crotch),
            ("torso_leg", (shoulder_y - crotch) / crotch),
            ("hand_head", tip / head),
            ("foot_head", foot / head),
        ]
    }

    /// The outline of the shoulder as seen from the front or back, from the side of the upper
    /// arm over the shoulder to the neck: `(x, y, turn)` with the turn in degrees over a 24 mm
    /// stretch of outline. Found by rays from a point at the base of the neck.
    pub fn shoulder_outline(&self) -> Vec<(f32, f32, f32)> {
        let j = &self.skeleton.joints;
        let top = j["UpperArm"].y;
        // What is seen from the front: the nearest the figure comes to the viewer over all depths.
        let seen = |x: f32, y: f32| (-12..=12).map(|i| self.field(vec3(x, y, i as f32 * 0.01), 0)).fold(f32::MAX, f32::min);
        let centre = (-0.02, top - 0.035 * self.skeleton.height / 1.6);
        let mut points: Vec<(f32, f32)> = Vec::new();
        for i in 0..=100 {
            let angle = (0.0 + 75.0 * i as f32 / 100.0).to_radians();
            let direction = (-angle.cos(), angle.sin());
            let at = |a: f32| (centre.0 + direction.0 * a, centre.1 + direction.1 * a);
            let (mut a, mut last) = (0.0f32, 0.0f32);
            let found = loop {
                let (x, y) = at(a);
                let d = seen(x, y);
                if d < 0.0 {
                    last = a;
                    a += (d * -0.5).clamp(0.002, 0.01);
                } else {
                    let (mut inside, mut outside) = (last, a);
                    for _ in 0..8 {
                        let middle = (inside + outside) / 2.0;
                        let (x, y) = at(middle);
                        if seen(x, y) < 0.0 { inside = middle } else { outside = middle }
                    }
                    break Some(inside);
                }
                if a > 0.5 {
                    break None;
                }
            };
            if let Some(r) = found {
                points.push(at(r));
            }
        }
        let n = points.len();
        let mut arc = vec![0.0f32; n];
        for i in 1..n {
            arc[i] = arc[i - 1] + ((points[i].0 - points[i - 1].0).powi(2) + (points[i].1 - points[i - 1].1).powi(2)).sqrt();
        }
        let near = |s: f32| arc.iter().position(|&a| a >= s).unwrap_or(n - 1);
        let heading = |a: usize, b: usize| (points[b].1 - points[a].1).atan2(points[b].0 - points[a].0).to_degrees();
        (0..n)
            .filter(|&i| arc[i] > 0.012 && arc[i] < arc[n - 1] - 0.012)
            .map(|i| {
                let (a, b) = (near(arc[i] - 0.012), near(arc[i] + 0.012));
                let mut turn = heading(i, b) - heading(a, i);
                while turn > 180.0 {
                    turn -= 360.0;
                }
                while turn < -180.0 {
                    turn += 360.0;
                }
                (points[i].0, points[i].1, turn.abs())
            })
            .collect()
    }

    fn place(&self, y: f32) -> &'static str {
        let j = &self.skeleton.joints;
        let (knee, hip, chest) = (j["LowerLeg"].y, j["UpperLeg"].y, j["chest"].y);
        match y {
            y if y < knee - 0.22 => "ankle",
            y if y < knee - 0.05 => "calf",
            y if y < knee + 0.06 => "knee",
            y if y < hip - 0.10 => "thigh",
            y if y < hip + 0.05 => "buttock and hip",
            y if y < chest => "waist",
            y if y < chest + 0.13 => "chest and ribs",
            _ => "shoulder",
        }
    }

    /// Corners and ripples along the outlines.
    pub fn flaws(&self) -> Vec<Flaw> {
        let mut out = Vec::new();
        for (edge, low, values) in self.outlines() {
            for (row, kind, degrees) in judge(&values) {
                let height = low + row as f32 * ROW;
                let place = self.place(height);
                // Intended curves: the fold under the bust is sharp, and the bellies of the
                // bust, buttock and calf may be rounder than the rest of the figure.
                let chest = self.skeleton.joints["chest"].y;
                let bust = edge == "front" && (chest - 0.04..chest + 0.17).contains(&height);
                let calf = edge == "back" && place == "calf";
                let buttock = edge == "back" && place == "buttock and hip" && height < self.skeleton.joints["UpperLeg"].y;
                if kind == "corner" && (bust && degrees < 60.0 || (calf || buttock) && degrees < 30.0) {
                    continue;
                }
                out.push(Flaw { edge, place, height_m: (height * 1000.0).round() / 1000.0, kind, degrees: degrees.round() });
            }
            if edge == "side" {
                out.extend(self.hip_flaws(low, &values));
            }
        }
        out.extend(self.crotch_flaws());
        out.extend(self.thigh_flaws());
        out.extend(self.wobble_flaws());
        out
    }

    /// The spans the eye follows as one line: `(outline, from, to, most sign changes of curvature)`
    /// as heights. The front view goes waist, hip, outer thigh to the knee; the side and back
    /// views go under the bust over it, and from the waist over the buttock to the knee.
    pub fn smooth_spans(&self) -> Vec<(&'static str, f32, f32, usize)> {
        let j = &self.skeleton.joints;
        let (chest, knee, hip) = (j["chest"].y, j["LowerLeg"].y, j["UpperLeg"].y);
        let waist = hip + 0.19 * self.skeleton.height / 1.6;
        vec![("side", knee, waist, 9), ("front", chest - 0.06, chest + 0.2, 3), ("back", knee, waist, 8), ("front", knee, waist, 7)]
    }

    /// Curvature along an outline between two heights, in 1/m: the signed bend of the line of
    /// half widths, from points 12 mm apart.
    pub fn curvature(&self, low: f32, values: &[f32], from: f32, to: f32) -> Vec<f32> {
        outline_curvature(low, values, from, to)
    }

    /// `outline_wobble`: the curvature along a smooth span changes sign more often than the
    /// shape needs (a ripple), or spikes (a kink or a facet's edge).
    fn wobble_flaws(&self) -> Vec<Flaw> {
        let mut out = Vec::new();
        let outlines = self.outlines();
        for (edge, from, to, allowed) in self.smooth_spans() {
            let Some((_, low, values)) = outlines.iter().find(|o| o.0 == edge) else { continue };
            let k = self.curvature(*low, values, from, to);
            let (changes, spike) = wobble(&k);
            if changes > allowed {
                out.push(Flaw { edge, place: "outline_wobble", height_m: (from * 1000.0).round() / 1000.0, kind: "outline_wobble", degrees: changes as f32 });
            }
            if spike > 30.0 {
                out.push(Flaw { edge, place: "outline_wobble", height_m: (from * 1000.0).round() / 1000.0, kind: "outline_spike", degrees: spike.round() });
            }
        }
        out
    }

    /// The left thigh cut level at `t` of the way from hip to knee: the boundary every 10
    /// degrees, as `(x, z)` metres from the thigh's own axis; angle 0 is the front (-z).
    pub fn thigh_section(&self, t: f32) -> Vec<(f32, f32)> {
        let j = &self.skeleton.joints;
        let (hip, knee) = (j["UpperLeg"], j["LowerLeg"]);
        let c = hip.lerp(knee, t);
        (0..36)
            .map(|k| {
                let a = (k as f32 * 10.0).to_radians();
                let d = vec3(a.sin(), 0.0, -a.cos());
                let (mut low, mut r) = (0.0f32, 0.0f32);
                while r < 0.16 && self.field(c + d * r, 3) < 0.0 {
                    low = r;
                    r += 0.002;
                }
                for _ in 0..6 {
                    let m = (low + r) / 2.0;
                    if self.field(c + d * m, 3) < 0.0 { low = m } else { r = m }
                }
                (d.x * r, d.z * r)
            })
            .collect()
    }

    /// The thighs seen from the front and cut across: each edge bulges out over most of its
    /// length (no straight cone), and the sections are round (no flat face, no corner).
    fn thigh_flaws(&self) -> Vec<Flaw> {
        let j = &self.skeleton.joints;
        let mut out = Vec::new();
        let (hip, knee) = (j["UpperLeg"].y, j["LowerLeg"].y);
        let mut flaw = |edge: &'static str, kind: &'static str, y: f32, value: f32| out.push(Flaw { edge, place: "thigh", height_m: (y * 1000.0).round() / 1000.0, kind, degrees: value });
        for (edge, low, values) in self.outlines() {
            // The outer edge bulges out (width falls short of the chord); the inner edge bulges in.
            let sign = match edge {
                "side" => -1.0,
                "inner_leg" => 1.0,
                _ => continue,
            };
            let from = if edge == "side" { ((hip - 0.02 - low) / ROW) as usize } else { ((knee + 0.04 - low) / ROW) as usize };
            let to = ((knee + 0.04 - low) / ROW).max(0.0) as usize;
            let to = if edge == "side" { to } else { (values.len() - 1).min(((hip - 0.06 - low) / ROW) as usize) };
            let (a, b) = if edge == "side" { (to, from.min(values.len() - 1)) } else { (from, to) };
            if b <= a + 14 {
                continue;
            }
            let bend = |i: usize| sign * (values[i - 5] + values[i + 5] - 2.0 * values[i]);
            let rows = (b - a - 10) as f32;
            let convex = (a + 5..b - 5).filter(|&i| bend(i) > 0.0003).count() as f32 / rows;
            let not_hollow = (a + 5..b - 5).filter(|&i| bend(i) > -0.0002).count() as f32 / rows;
            // Bulging over a good part of its length and not dipping the other way over most of it.
            if convex < 0.2 || not_hollow < 0.6 {
                flaw(edge, "thigh edge straight", low + a as f32 * ROW, (convex * 100.0).round());
            }
        }
        for t in [0.3, 0.55, 0.8] {
            let section = self.thigh_section(t);
            let y = hip + (knee - hip) * t;
            let n = section.len();
            let turns: Vec<f32> = (0..n)
                .map(|i| {
                    let (p, q, r) = (section[(i + n - 1) % n], section[i], section[(i + 1) % n]);
                    let (u, v) = ((q.0 - p.0, q.1 - p.1), (r.0 - q.0, r.1 - q.1));
                    (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1).to_degrees().abs()
                })
                .collect();
            if turns.iter().any(|d| *d > 28.0) {
                flaw("section", "thigh section corner", y, turns.iter().cloned().fold(0.0, f32::max).round());
            }
            // A flat face: three steps in a row that hardly turn.
            if (0..n).any(|i| (0..4).all(|k| turns[(i + k) % n] < 2.5)) {
                flaw("section", "thigh section flat", y, 0.0);
            }
        }
        out
    }

    /// The width of the thighs' gap, in millimetres at each outline row from 0.1 m below the
    /// crotch up to it, from the front.
    pub fn crotch_gaps(&self) -> Vec<f32> {
        let top = self.crotch_ratio() * self.skeleton.height;
        let seen = |x: f32, y: f32| (-12..=12).map(|i| self.field(vec3(x, y, i as f32 * 0.01), 3)).fold(f32::MAX, f32::min);
        (0..26)
            .map(|i| {
                let y = top - 0.1 + i as f32 * ROW;
                (0..100).find(|k| seen(*k as f32 * 0.001, y) < 0.0).unwrap_or(100) as f32
            })
            .collect()
    }

    /// `flat_underside`: the area in mm^2 of surface between the thighs, from the closing point up
    /// 0.1 m, whose normal points down more than `limit` (as the y of a unit normal, -0.9 is flat
    /// and facing straight down), and the height of its middle. Seen from the front, on a 2 mm grid.
    pub fn flat_underside(&self, limit: f32) -> (f32, f32, f32) {
        flat_underside_of(&|p| self.field(p, 3), self.crotch_ratio() * self.skeleton.height, limit)
    }

    /// The crotch closes in an arch between the thighs: at most one corner (its top), and not
    /// a shelf, where the gap is wide right up to where it ends.
    fn crotch_flaws(&self) -> Vec<Flaw> {
        let gaps = self.crotch_gaps();
        let top = self.crotch_ratio() * self.skeleton.height;
        let mut out = Vec::new();
        let corners: Vec<_> = judge(&gaps).into_iter().filter(|f| f.1 == "corner").collect();
        if corners.len() > 1 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (top * 1000.0).round() / 1000.0, kind: "corners", degrees: corners.len() as f32 });
        }
        let (area, share, height) = self.flat_underside(-0.9);
        if area > 400.0 && share > 0.6 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (height * 1000.0).round() / 1000.0, kind: "flat_underside", degrees: area.round() });
        }
        let n = gaps.len();
        if gaps[n - 3] > 24.0 {
            out.push(Flaw { edge: "crotch", place: "crotch", height_m: (top * 1000.0).round() / 1000.0, kind: "shelf", degrees: gaps[n - 3] });
        }
        out
    }

    /// The hips seen from the front: wider than the waist by a hip's worth, widest near the
    /// trochanters, and bulging out (convex) from the waist into them.
    fn hip_flaws(&self, low: f32, side: &[f32]) -> Vec<Flaw> {
        let h = self.skeleton.height;
        let at = |y: f32| ((y - low) / ROW).round().max(0.0) as usize;
        let (hip_from, hip_to) = (at(0.40 * h), at(0.62 * h).min(side.len() - 1));
        let (waist_from, waist_to) = (hip_to, at(self.skeleton.joints["chest"].y).min(side.len() - 1));
        if waist_from >= waist_to {
            return Vec::new();
        }
        let hip = (hip_from..=hip_to).fold(hip_from, |a, i| if side[i] > side[a] + 0.0005 { i } else { a });
        let waist = (waist_from..=waist_to).fold(waist_from, |a, i| if side[i] < side[a] { i } else { a });
        let (y_hip, y_waist) = (low + hip as f32 * ROW, low + waist as f32 * ROW);
        let _ = y_waist;
        let mut out = Vec::new();
        let mut flaw = |kind: &'static str, value: f32| out.push(Flaw { edge: "hip", place: "buttock and hip", height_m: (y_hip * 1000.0).round() / 1000.0, kind, degrees: value });
        let flare = (side[hip] - side[waist]) / h;
        if flare < 0.015 {
            flaw("flat hip", (flare * 1000.0).round());
        }
        if !(0.44..=0.54).contains(&(y_hip / h)) {
            flaw("hip too high", (y_hip / h * 1000.0).round());
        }
        let middle = (hip + waist) / 2;
        if side[waist] < 0.74 * side[hip] && side[middle] < (side[hip] + side[waist]) / 2.0 - 0.005 {
            flaw("hip hollow", ((side[middle] - (side[hip] + side[waist]) / 2.0) * 1000.0).round());
        }
        out
    }
}

/// Curvature along an outline between two heights, in 1/m: the signed bend of the line of
/// half widths, from points 12 mm apart.
pub fn outline_curvature(low: f32, values: &[f32], from: f32, to: f32) -> Vec<f32> {
    let n = values.len();
    let smooth: Vec<f32> = (0..n).map(|i| (values[i.saturating_sub(1)] + 2.0 * values[i] + values[(i + 1).min(n - 1)]) / 4.0).collect();
    let (a, b) = (((from - low) / ROW).max(3.0) as usize, (((to - low) / ROW) as usize).min(n.saturating_sub(4)));
    (a..b)
        .map(|i| {
            let slope = (smooth[i + 3] - smooth[i - 3]) / (6.0 * ROW);
            let bend = (smooth[i + 3] + smooth[i - 3] - 2.0 * smooth[i]) / (9.0 * ROW * ROW);
            bend / (1.0 + slope * slope).powf(1.5)
        })
        .collect()
}

/// How often a curvature changes sign (runs of four rows, 16 mm, or more of one sign) and its
/// largest size: the measures of `outline_wobble`.
pub fn wobble(k: &[f32]) -> (usize, f32) {
    let sign = |v: f32| if v.abs() > 1.5 { v.signum() } else { 0.0 };
    let (mut changes, mut last, mut run) = (0usize, 0.0f32, 0usize);
    for (i, v) in k.iter().enumerate() {
        let s = sign(*v);
        run = if i > 0 && s == sign(k[i - 1]) { run + 1 } else { 1 };
        if s != 0.0 && run == 4 {
            if last != 0.0 && s != last {
                changes += 1;
            }
            last = s;
        }
    }
    (changes, k.iter().fold(0.0f32, |a, v| a.max(v.abs())))
}

/// Corners and ripples of one outline, as `(row, kind, degrees)`.
pub fn judge(values: &[f32]) -> Vec<(usize, &'static str, f32)> {
    let n = values.len();
    if n < 16 {
        return Vec::new();
    }
    let smooth: Vec<f32> = (0..n).map(|i| (values[i.saturating_sub(1)] + 2.0 * values[i] + values[(i + 1).min(n - 1)]) / 4.0).collect();
    // The outline's heading at each row, over a chord of 16 mm.
    let heading: Vec<f32> = (0..n).map(|i| ((smooth[(i + 2).min(n - 1)] - smooth[i.saturating_sub(2)]) / (4.0 * ROW)).atan().to_degrees()).collect();
    let mut out: Vec<(usize, &'static str, f32)> = Vec::new();
    // A corner: the heading turns far within 24 mm.
    let turn = |i: usize| (heading[i + 3] - heading[i - 3]).abs();
    let mut i = 5;
    while i + 5 < n {
        if turn(i) > CORNER_DEG {
            let mut top = i;
            while i + 5 < n && turn(i) > CORNER_DEG {
                if turn(i) > turn(top) {
                    top = i;
                }
                i += 1;
            }
            out.push((top, "corner", turn(top)));
        }
        i += 1;
    }
    // A ripple: the heading swings one way and back within 56 mm.
    let mut turns = vec![2usize];
    let mut direction = 0.0f32;
    for i in 3..n - 2 {
        let last = *turns.last().expect("one");
        let change = heading[i] - heading[last];
        if direction == 0.0 {
            if change.abs() > 3.0 {
                direction = change.signum();
                turns.push(i);
            }
        } else if change * direction > 0.0 {
            *turns.last_mut().expect("one") = i;
        } else if change.abs() > 3.0 {
            direction = -direction;
            turns.push(i);
        }
    }
    for w in turns.windows(3) {
        let (first, second) = (heading[w[1]] - heading[w[0]], heading[w[2]] - heading[w[1]]);
        let size = first.abs().min(second.abs());
        if size > RIPPLE_DEG && (w[2] - w[0]) as f32 * ROW < 0.056 && !out.iter().any(|o| o.0.abs_diff(w[1]) < 8) {
            out.push((w[1], "ripple", size));
        }
    }
    out.sort_by_key(|o| o.0);
    out
}

/// The ranges a body type should measure within.
#[derive(Deserialize)]
pub struct Row {
    pub preset: String,
    /// The measures with a measured source; the others only warn.
    pub gate: Vec<String>,
    #[serde(flatten)]
    pub ranges: BTreeMap<String, [f32; 2]>,
}

#[derive(Deserialize)]
struct Rows {
    row: Vec<Row>,
}

pub fn rows() -> &'static [Row] {
    static ALL: LazyLock<Vec<Row>> = LazyLock::new(|| toml::from_str::<Rows>(include_str!("../proportions.toml")).expect("proportions.toml").row);
    &ALL
}

/// One measure against its range.
#[derive(Debug)]
pub struct Finding {
    pub name: &'static str,
    pub value: f32,
    pub range: [f32; 2],
    /// A failure when out of range; otherwise a warning.
    pub gated: bool,
}

impl Finding {
    pub fn ok(&self) -> bool {
        (self.range[0]..=self.range[1]).contains(&self.value)
    }
}

/// Every measure of a figure against the row of `preset`; nothing if it has none.
pub fn check_proportions(preset: &str, measured: &[(&'static str, f32)]) -> Vec<Finding> {
    let Some(row) = rows().iter().find(|r| r.preset == preset) else { return Vec::new() };
    measured
        .iter()
        .filter_map(|&(name, value)| row.ranges.get(name).map(|&range| Finding { name, value, range, gated: row.gate.iter().any(|g| g == name) }))
        .collect()
}

/// A corner turns more than this within 24 mm: tighter than a circle of 43 mm radius.
const CORNER_DEG: f32 = 32.0;
/// A ripple swings at least this far each way.
const RIPPLE_DEG: f32 = 5.5;

/// The distance round a cross-section.
pub fn girth(r: [f32; 4], exponent: f32) -> f32 {
    let at = |i: usize| {
        let a = i as f32 / 180.0 * std::f32::consts::TAU;
        glam::vec2(a.cos(), a.sin()) * reach(r, a.cos(), a.sin(), exponent)
    };
    (0..180).map(|i| at(i).distance(at(i + 1))).sum()
}

/// The surface above the gap between the thighs, found up each vertical line (2 mm grid) from
/// 0.08 m under `top`: the area in mm^2 whose unit normal has y below `limit` (-0.9 is flat and
/// facing down), the share of the surface facing down at all (y below -0.3) that is that flat,
/// and the height of its middle. A shelf is mostly flat; an arch or a dome is not.
pub fn flat_underside_of(field: &dyn Fn(Vec3) -> f32, top: f32, limit: f32) -> (f32, f32, f32) {
    let (mut count, mut down, mut height) = (0usize, 0usize, 0.0f32);
    let step = 0.002;
    for ix in -30..=30 {
        for iz in -60..=60 {
            let (x, z) = (ix as f32 * step, iz as f32 * step);
            let mut y = top - 0.08;
            if field(vec3(x, y, z)) < 0.0 {
                continue;
            }
            while y < top + 0.08 && field(vec3(x, y, z)) > 0.0 {
                y += 0.002;
            }
            if y >= top + 0.08 {
                continue;
            }
            let p = vec3(x, y, z);
            let e = 0.001;
            let n = vec3(field(p + Vec3::X * e) - field(p - Vec3::X * e), field(p + Vec3::Y * e) - field(p - Vec3::Y * e), field(p + Vec3::Z * e) - field(p - Vec3::Z * e)).normalize_or(Vec3::Y);
            if n.y < -0.3 {
                down += 1;
            }
            if n.y < limit {
                count += 1;
                height += y;
            }
        }
    }
    (count as f32 * step * step * 1e6, if down > 0 { count as f32 / down as f32 } else { 0.0 }, if count > 0 { height / count as f32 } else { 0.0 })
}
