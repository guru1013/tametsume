//! Whether the game's camera saw the character. A record whose every joint and hit is right can
//! still be a picture of an empty field: the camera was not updated, the body was moved off for
//! a test, a prop stayed where the body was. This projects the body into the camera the game
//! recorded, tick by tick, and says where it left the view, where the camera cut and where the
//! body jumped, and whether the named props went with it.

use crate::check::Issue;
use crate::compile::FPS;
use crate::skeleton::BODY;
use crate::solve::Solved;
use glam::Vec3;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Under this share of the body's joints in view for `LOST_TICKS` ticks: the camera lost her.
pub const IN_VIEW: f32 = 0.5;
pub const LOST_TICKS: usize = 3;
/// A camera that moves this far (m) or turns this much (degrees) in one tick has cut.
pub const CUT_M: f32 = 0.5;
pub const CUT_DEG: f32 = 30.0;
/// A pelvis that moves this far in one tick (m) was put somewhere, not moved.
pub const JUMP_M: f32 = 1.0;
/// A named thing that the body's jump leaves this far from where it was against the pelvis (m).
pub const LEFT_M: f32 = 0.3;

#[derive(Deserialize, Clone, Debug, Default)]
pub struct Camera {
    /// Where it is, the way it looks and its up, in the world (the floor at y = 0).
    pub at: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
    /// Vertical field of view, degrees; for an orthographic camera, `size` instead (m, tall).
    #[serde(default)]
    pub fov: f32,
    #[serde(default)]
    pub size: f32,
    /// Width over height of the picture.
    #[serde(default = "wide")]
    pub aspect: f32,
    #[serde(default)]
    pub name: String,
}

fn wide() -> f32 {
    16.0 / 9.0
}

impl Camera {
    /// The point on the picture, -1..1 each way, and whether it is in front.
    pub fn project(&self, p: Vec3) -> Option<(f32, f32)> {
        let f = Vec3::from(self.forward).normalize_or_zero();
        let up = Vec3::from(self.up);
        let r = f.cross(up).normalize_or_zero();
        let u = r.cross(f);
        let d = p - Vec3::from(self.at);
        let depth = d.dot(f);
        if depth <= 0.01 {
            return None;
        }
        let half_h = if self.size > 0.0 { self.size / 2.0 } else { depth * (self.fov.max(1.0).to_radians() / 2.0).tan() };
        Some((d.dot(r) / (half_h * self.aspect.max(0.1)), d.dot(u) / half_h))
    }
}

fn runs(ticks: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &t in ticks {
        match out.last_mut() {
            Some(r) if r.1 + 1 == t => r.1 = t,
            _ => out.push((t, t)),
        }
    }
    out
}

/// `events(tick)` are the game's events; `offscreen` marks a tick she leaves the view on purpose,
/// `detach:<name>` a named thing that stays in the world on purpose from then on.
pub fn judge(cameras: &[Camera], frames: &[Solved], nodes: &BTreeMap<String, Vec<[f32; 10]>>, events: &dyn Fn(usize) -> Vec<String>, issues: &mut Vec<Issue>) -> Value {
    let ticks = cameras.len().min(frames.len());
    let mut share = Vec::with_capacity(ticks);
    let mut area = Vec::with_capacity(ticks);
    for t in 0..ticks {
        let shown: Vec<(f32, f32)> = frames[t].position[..BODY].iter().filter_map(|p| cameras[t].project(*p)).filter(|(x, y)| x.abs() <= 1.0 && y.abs() <= 1.0).collect();
        share.push(shown.len() as f32 / BODY as f32);
        let (lo, hi) = shown.iter().fold(((1.0f32, 1.0f32), (-1.0f32, -1.0f32)), |(lo, hi), p| ((lo.0.min(p.0), lo.1.min(p.1)), (hi.0.max(p.0), hi.1.max(p.1))));
        area.push(if shown.len() >= 2 { ((hi.0 - lo.0).max(0.0) * (hi.1 - lo.1).max(0.0)) / 4.0 } else { 0.0 });
    }
    let meant = |t: usize| events(t).iter().any(|e| e == "offscreen");
    let lost: Vec<usize> = (0..ticks).filter(|&t| share[t] < IN_VIEW && !meant(t)).collect();
    let intended: Vec<usize> = (0..ticks).filter(|&t| share[t] < IN_VIEW && meant(t)).collect();
    for r in runs(&lost).iter().filter(|r| r.1 - r.0 + 1 >= LOST_TICKS) {
        issues.push(Issue {
            level: "warning",
            code: "off_camera",
            t: r.0 as f32 / FPS as f32,
            message: format!(
                "from tick {} to {} the camera `{}` sees {:.0}% of her joints at most: the picture is of where she is not. If the camera was not moved after her, update it; if she leaves the view on purpose, send `offscreen` for those ticks",
                r.0, r.1, cameras[r.0].name, (r.0..=r.1).map(|t| share[t]).fold(0.0f32, f32::max) * 100.0
            ),
        });
    }
    let cuts: Vec<Value> = (1..ticks)
        .filter_map(|t| {
            let (a, b) = (&cameras[t - 1], &cameras[t]);
            let moved = Vec3::from(a.at).distance(Vec3::from(b.at));
            let turned = Vec3::from(a.forward).normalize_or_zero().angle_between(Vec3::from(b.forward).normalize_or_zero()).to_degrees();
            (moved > CUT_M || turned > CUT_DEG || a.name != b.name).then(|| json!({ "tick": t, "from": a.name, "to": b.name, "moved_m": (moved * 100.0).round() / 100.0, "turned_deg": turned.round() }))
        })
        .collect();
    // The body put somewhere in one tick, and the named things that did not come along.
    let pelvis = |t: usize| frames[t].position[crate::skeleton::Bone::Hips as usize];
    let mut jumps = Vec::new();
    let mut detached: Vec<String> = Vec::new();
    for t in 1..frames.len() {
        for e in events(t) {
            if let Some(name) = e.strip_prefix("detach:") {
                detached.push(name.to_string());
            }
        }
        let jump = pelvis(t).distance(pelvis(t - 1));
        if jump <= JUMP_M {
            continue;
        }
        let mut behind = Vec::new();
        for (name, rows) in nodes {
            let (Some(a), Some(b)) = (rows.get(t - 1), rows.get(t)) else { continue };
            if a[9] < 0.5 || b[9] < 0.5 || detached.contains(name) {
                continue;
            }
            let before = Vec3::new(a[0], a[1], a[2]) - pelvis(t - 1);
            let after = Vec3::new(b[0], b[1], b[2]) - pelvis(t);
            let off = before.distance(after);
            if off > LEFT_M {
                behind.push(format!("`{name}` {off:.2} m"));
            }
        }
        if !behind.is_empty() {
            issues.push(Issue {
                level: "warning",
                code: "prop_left_behind",
                t: t as f32 / FPS as f32,
                message: format!(
                    "at tick {t} the body is put {jump:.1} m away in one tick, and {} stay where they were in the world: they do not follow her (a top-level node the move skipped). Move them with her, or send `detach:<name>` if they stay on purpose",
                    behind.join(", ")
                ),
            });
        }
        jumps.push(json!({ "tick": t, "m": (jump * 100.0).round() / 100.0, "left_behind": behind }));
    }
    let worst = (0..ticks).min_by(|a, b| share[*a].total_cmp(&share[*b]));
    json!({
        "ticks": ticks,
        "least_in_view": worst.map(|t| json!({ "tick": t, "share": (share[t] * 100.0).round() / 100.0 })),
        "smallest_area": (0..ticks).filter(|t| share[*t] >= IN_VIEW).min_by(|a, b| area[*a].total_cmp(&area[*b])).map(|t| json!({ "tick": t, "share_of_picture": (area[t] * 1000.0).round() / 1000.0 })),
        "lost_ticks": lost.len(),
        "offscreen_meant_ticks": intended.len(),
        "cuts": cuts,
        "body_jumps": jumps,
        "in_view": share.iter().map(|s| (s * 100.0).round() / 100.0).collect::<Vec<_>>(),
    })
}
