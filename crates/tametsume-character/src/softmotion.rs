//! Soft regions in motion: the bust, the buttocks and the thighs lag behind the trunk and settle,
//! each as a damped spring driven by the acceleration of the part of the body it sits on.
//!
//! The trunk moves as a shear of the whole figure (the pelvis a little, the chest more). A region
//! is a smooth bump of displacement (a Gaussian) added on top, so its border never ends in an edge.
//! No gain is added: a region's travel is what its acceleration and spring give.

use crate::curve::smooth;
use crate::figure::Mannequin;
use glam::{Vec3, vec3};
use serde_json::{Value, json};

/// How soft the regions are and how fast their motion dies away.
#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// 0 stiff to 1 very soft: the lower the spring's frequency.
    pub softness: f32,
    /// Damping ratio: 1 settles without overshoot, 0 never stops.
    pub damping: f32,
}

impl Params {
    /// The setting a body type is shown with.
    pub fn for_preset(name: &str) -> Params {
        Params { softness: if name == "glamorous" { 0.7 } else { 0.5 }, damping: 0.3 }
    }
}

/// A soft region: where it sits (both sides), how big it is, and how fast its spring is.
#[derive(Clone, Debug)]
pub struct Region {
    pub name: &'static str,
    pub centres: [Vec3; 2],
    /// Its size in metres; travel is judged against it.
    pub radius: f32,
    /// Spring frequency in Hz at softness 0 and 1.
    pub hertz: (f32, f32),
    /// Driven by the pelvis (true) or by the chest.
    pub pelvis: bool,
}

/// The farthest a region may move from its rest, as a share of its size.
pub const TRAVEL: f32 = 0.5;
/// Share of the peak a region may still show this long after the driver has stopped.
pub const RINGING_AFTER: f32 = 0.5;
pub const RINGING_SHARE: f32 = 0.10;
/// Least volume ratio and most stretch the displacement may put on the surface.
pub const MIN_DET: f32 = 0.5;
pub const MAX_STRETCH: f32 = 0.5;

/// A displacement of the surface: the trunk sway and a bump of travel at each region.
#[derive(Clone, Debug, Default)]
pub struct Warp {
    /// Of the chest and of the pelvis.
    pub sway: [Vec3; 2],
    /// Centre, size and displacement.
    pub bumps: Vec<(Vec3, f32, Vec3)>,
    pub scale: f32,
}

impl Warp {
    pub fn shift(&self, p: Vec3) -> Vec3 {
        let s = self.scale;
        let pelvis = smooth(0.55 * s, 0.95 * s, p.y);
        let chest = smooth(0.95 * s, 1.4 * s, p.y);
        let mut d = self.sway[1] * pelvis + (self.sway[0] - self.sway[1]) * chest;
        for &(c, sigma, move_) in &self.bumps {
            d += move_ * (-(p - c).length_squared() / (2.0 * sigma * sigma)).exp();
        }
        d
    }

    /// Where on the rest figure the point `p` of the moved one comes from.
    pub fn apply(&self, p: Vec3) -> Vec3 {
        p - self.shift(p)
    }
}

/// The regions of a figure, found on its own surface.
pub fn regions(m: &Mannequin) -> Vec<Region> {
    let s = m.skeleton.height / 1.6;
    let j = &m.skeleton.joints;
    let both = |p: Vec3| [vec3(p.x.abs(), p.y, p.z), vec3(-p.x.abs(), p.y, p.z)];
    let chest = j["chest"].y;
    let bust = m.surface_extreme(0.06 * s, (chest - 0.02, chest + 0.16), true);
    let glute = m.surface_extreme(0.085 * s, (0.7 * s, 0.95 * s), false);
    let thigh = m.surface_extreme(0.09 * s, (0.5 * s, 0.75 * s), true);
    vec![
        Region { name: "bust", centres: both(bust), radius: 0.065 * s, hertz: (4.5, 2.5), pelvis: false },
        Region { name: "buttocks", centres: both(glute), radius: 0.10 * s, hertz: (3.6, 2.0), pelvis: true },
        Region { name: "thighs", centres: both(thigh), radius: 0.11 * s, hertz: (3.2, 1.8), pelvis: true },
    ]
}

/// What drives the body: the sway of the chest and of the pelvis, over time.
pub struct Driver {
    pub chest: Box<dyn Fn(f32) -> Vec3>,
    pub pelvis: Box<dyn Fn(f32) -> Vec3>,
    /// When it has stopped moving.
    pub stop: f32,
    pub duration: f32,
}

/// Second derivative of a position over time.
fn accel(f: &dyn Fn(f32) -> Vec3, t: f32) -> Vec3 {
    let h = 1.0 / 240.0;
    (f(t + h) - 2.0 * f(t) + f(t - h)) / (h * h)
}

/// The torso rocks from side to side and stops.
pub fn shake(amplitude: f32) -> Driver {
    let (hertz, until) = (2.2, 1.1);
    let sway = move |t: f32, share: f32| {
        let on = if (0.0..until).contains(&t) { (std::f32::consts::PI * t / until).sin().powi(2) } else { 0.0 };
        vec3(amplitude * share * on * (std::f32::consts::TAU * hertz * t).sin(), 0.0, 0.0)
    };
    Driver { chest: Box::new(move |t| sway(t, 1.0)), pelvis: Box::new(move |t| sway(t, -0.3)), stop: until, duration: 2.0 }
}

/// The torso is pushed back over three frames and comes back to rest.
pub fn impact(push: f32) -> Driver {
    let (rise, back) = (0.1, 0.5);
    let at = move |t: f32, share: f32| {
        let x = if t <= 0.0 {
            0.0
        } else if t < rise {
            smooth(0.0, rise, t)
        } else {
            1.0 - smooth(rise, rise + back, t)
        };
        vec3(0.0, 0.0, push * share * x)
    };
    Driver { chest: Box::new(move |t| at(t, 1.0)), pelvis: Box::new(move |t| at(t, 0.35)), stop: rise + back, duration: 2.0 }
}

/// Each region's offset from where the body carries it, in steps of `dt`.
pub struct Trace {
    pub dt: f32,
    pub names: Vec<&'static str>,
    pub offsets: Vec<Vec<Vec3>>,
    pub limits: Vec<f32>,
}

/// Integrate every region's spring while the driver moves.
pub fn simulate(regions: &[Region], driver: &Driver, p: Params) -> Trace {
    let dt = 1.0 / 480.0;
    let steps = (driver.duration / dt).round() as usize + 1;
    let mut offsets = vec![Vec::with_capacity(steps); regions.len()];
    for (i, r) in regions.iter().enumerate() {
        let hertz = r.hertz.0 + (r.hertz.1 - r.hertz.0) * p.softness;
        let w = std::f32::consts::TAU * hertz;
        let (mut d, mut v) = (Vec3::ZERO, Vec3::ZERO);
        for k in 0..steps {
            let t = k as f32 * dt;
            offsets[i].push(d);
            let a = if r.pelvis { accel(&*driver.pelvis, t) } else { accel(&*driver.chest, t) };
            v += (-a - 2.0 * p.damping * w * v - w * w * d) * dt;
            d += v * dt;
        }
    }
    Trace { dt, names: regions.iter().map(|r| r.name).collect(), offsets, limits: regions.iter().map(|r| TRAVEL * r.radius).collect() }
}

/// The warp at time `t`.
pub fn warp_at(regions: &[Region], trace: &Trace, driver: &Driver, scale: f32, t: f32) -> Warp {
    let k = ((t / trace.dt).round() as usize).min(trace.offsets[0].len() - 1);
    let mut bumps = Vec::new();
    for (i, r) in regions.iter().enumerate() {
        for c in r.centres {
            bumps.push((c, r.radius, trace.offsets[i][k]));
        }
    }
    Warp { sway: [(driver.chest)(t), (driver.pelvis)(t)], bumps, scale }
}

/// Least volume ratio and most stretch of a warp over the places it moves.
pub fn tearing(warp: &Warp) -> (f32, f32) {
    let h = 0.002;
    let (mut least, mut most) = (f32::MAX, 0.0f32);
    for &(c, sigma, _) in &warp.bumps {
        let n = 7;
        for ix in 0..n {
            for iy in 0..n {
                for iz in 0..n {
                    let at = |i: usize| (i as f32 / (n - 1) as f32 * 2.0 - 1.0) * 1.6 * sigma;
                    let p = c + vec3(at(ix), at(iy), at(iz));
                    let column = |axis: Vec3| (warp.apply(p + axis * h) - warp.apply(p - axis * h)) / (2.0 * h);
                    let (a, b, d) = (column(Vec3::X), column(Vec3::Y), column(Vec3::Z));
                    least = least.min(glam::Mat3::from_cols(a, b, d).determinant());
                    most = most.max((a - Vec3::X).length_squared().max(0.0) + (b - Vec3::Y).length_squared() + (d - Vec3::Z).length_squared());
                }
            }
        }
    }
    (least, most.sqrt())
}

/// A finding about soft motion.
#[derive(Clone, Debug)]
pub struct Soft {
    pub kind: &'static str,
    pub region: &'static str,
    pub value: f32,
    pub message: String,
}

/// Travel past the limit, motion that goes on after the driver stops, and a surface that tears.
pub fn flaws(trace: &Trace, driver: &Driver, tear: (f32, f32)) -> Vec<Soft> {
    let mut out = Vec::new();
    let from = ((driver.stop + RINGING_AFTER) / trace.dt).round() as usize;
    for (i, name) in trace.names.iter().enumerate() {
        let peak = trace.offsets[i].iter().map(|d| d.length()).fold(0.0, f32::max);
        if peak > trace.limits[i] {
            out.push(Soft {
                kind: "soft_overshoot",
                region: name,
                value: peak / trace.limits[i],
                message: format!("travels {:.0} mm, {:.2} times the limit of {:.0} mm: stiffer spring, more damping, or a gentler driver", peak * 1000.0, peak / trace.limits[i], trace.limits[i] * 1000.0),
            });
        }
        let later = trace.offsets[i].iter().skip(from).map(|d| d.length()).fold(0.0, f32::max);
        if later > RINGING_SHARE * peak.max(1e-6) && from < trace.offsets[i].len() {
            out.push(Soft {
                kind: "soft_ringing",
                region: name,
                value: later / peak,
                message: format!("still {:.0}% of its peak {} s after the driver stopped: damp it more", later / peak * 100.0, RINGING_AFTER),
            });
        }
    }
    if tear.0 < MIN_DET || tear.1 > MAX_STRETCH {
        out.push(Soft {
            kind: "soft_tearing",
            region: "border",
            value: tear.1,
            message: format!("the surface is crushed or stretched at a region's border (volume ratio {:.2}, stretch {:.2}): move less or spread the region wider", tear.0, tear.1),
        });
    }
    out
}

/// Run a motion on a preset: the numbers and, in `frames`, one picture a frame.
pub fn run(preset: &str, motion: &str, frames: Option<&std::path::Path>) -> Result<Value, String> {
    use crate::bodysheet::{look, mesh_model};
    use crate::mesh::Image;
    use crate::render::Renderer;
    use std::collections::BTreeMap;
    let (_, found) = crate::figure::presets().iter().find(|p| p.0 == preset).ok_or(format!("no body type `{preset}`"))?;
    let points = crate::figure::resolve(found, &BTreeMap::new())?;
    let mut mannequin = Mannequin::new(found, &points);
    let driver = match motion {
        "shake" => shake(0.04),
        "impact" => impact(0.05),
        _ => return Err(format!("motion `{motion}`: shake or impact")),
    };
    let scale = mannequin.skeleton.height / 1.6;
    let params = Params::for_preset(preset);
    let list = regions(&mannequin);
    let trace = simulate(&list, &driver, params);
    let frames_count = (driver.duration * 30.0).round() as usize;
    let mut tear = (f32::MAX, 0.0f32);
    for f in 0..frames_count {
        let warp = warp_at(&list, &trace, &driver, scale, f as f32 / 30.0);
        let (least, most) = tearing(&warp);
        tear = (tear.0.min(least), tear.1.max(most));
        let Some(dir) = frames else { continue };
        mannequin.warp = Some(warp);
        let (triangles, _) = mannequin.mesh(0.005);
        let model = mesh_model(&triangles);
        let renderer = Renderer::new(&model);
        let (low, high) = (vec3(-0.3, 0.55 * scale, -0.2), vec3(0.3, 1.66 * scale, 0.2));
        let (w, h) = (360, 570);
        let mut both = Image::new(2 * w + 2, h, [255; 3]);
        for (i, yaw) in [0.0, 40.0].into_iter().enumerate() {
            both.blit(&renderer.picture(&look(low, high, yaw, w, h)), i * (w + 2), 0);
        }
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("{f:03}.png")), both.png()?).map_err(|e| e.to_string())?;
    }
    let found = flaws(&trace, &driver, tear);
    let regions_report: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let peak = trace.offsets[i].iter().map(|d| d.length()).fold(0.0, f32::max);
            let from = ((driver.stop + RINGING_AFTER) / trace.dt).round() as usize;
            let later = trace.offsets[i].iter().skip(from).map(|d| d.length()).fold(0.0, f32::max);
            json!({ "region": r.name, "peak_mm": crate::thousandths(peak * 1000.0), "limit_mm": crate::thousandths(trace.limits[i] * 1000.0),
                "peak_over_limit": crate::thousandths(peak / trace.limits[i]), "ringing_share": crate::thousandths(later / peak.max(1e-6)) })
        })
        .collect();
    Ok(json!({
        "preset": preset, "motion": motion, "softness": params.softness, "damping": params.damping, "frames": frames_count, "regions": regions_report,
        "tearing": { "min_volume_ratio": crate::thousandths(tear.0), "max_stretch": crate::thousandths(tear.1) },
        "flaws": found.iter().map(|f| json!({ "kind": f.kind, "region": f.region, "value": crate::thousandths(f.value), "message": f.message })).collect::<Vec<_>>(),
    }))
}
