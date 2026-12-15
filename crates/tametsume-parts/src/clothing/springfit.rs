//! Spring-bone settings for the swinging parts of a garment, fitted to the cloth simulation.
//!
//! A skirt panel or coat tail hangs from the waist. The cloth of `cloth.rs` is run under a
//! stride; the corner at the top of each chain and the corner at its tip are followed, and the
//! VRM 0.x spring bone (the Verlet step of the VRM specification: inertia scaled by 1 - drag,
//! a stiffness force along the rest direction, a gravity force, the length kept) is run beside
//! it. The stiffness, drag and gravity that leave the smallest distance between the two tips
//! are written. The group takes the median of its chains, and says how close that came to the
//! simulation and how close the fixed defaults would have.

use super::garments::Outfit;
use super::motion::{Swing, bone, simulate};
use crate::Wearer;
use super::checks::poses;
use glam::{Mat3, Mat4, Quat, Vec3};
use serde_json::{Value, json};

const DT: f32 = 1.0 / 60.0;
/// Links per chain that are fitted and written: three joints below the one the waist carries.
pub const LINKS: usize = 3;
/// What a chain gets without a fit.
pub const DEFAULT: [f32; 3] = [0.4, 0.4, 0.15];

fn round(v: f32) -> f32 {
    (v * 1e4).round() / 1e4
}

struct Track {
    /// Where the chain's first joint is at each frame (carried by the cloth), then each next joint.
    joints: Vec<Vec<Vec3>>,
    hips: Vec<Mat4>,
    /// The sphere colliders at each frame, and how far the hem keeps from them.
    spheres: Vec<Vec<(Vec3, f32)>>,
    /// The rest direction of each link in the hips' frame, and its length.
    axes: Vec<Vec3>,
    lengths: Vec<f32>,
}

fn nearest(points: &[Vec3], p: Vec3) -> usize {
    (0..points.len()).min_by(|&a, &b| points[a].distance_squared(p).total_cmp(&points[b].distance_squared(p))).unwrap_or(0)
}

/// The chain run as VRM 0.x spring bones beside the simulated cloth: millimetres RMS over every
/// joint after the first. Each link's stiffness pulls it back to its rest direction in the frame
/// of the link above it, which turns as that one turns.
fn error(t: &Track, [stiffness, drag, gravity]: [f32; 3]) -> f32 {
    let n = t.axes.len();
    let mut cur: Vec<Vec3> = (1..=n).map(|j| t.joints[j][0]).collect();
    let mut prev = cur.clone();
    let mut sum = 0.0;
    for k in 0..t.hips.len() {
        let mut frame = Quat::from_mat3(&Mat3::from_mat4(t.hips[k]));
        let mut head = t.joints[0][k];
        for j in 0..n {
            let next = cur[j] + (cur[j] - prev[j]) * (1.0 - drag) + frame * t.axes[j] * (stiffness * DT) + Vec3::NEG_Y * (gravity * DT);
            let mut next = head + (next - head).normalize_or(Vec3::NEG_Y) * t.lengths[j];
            for &(c, r) in &t.spheres[k] {
                let d = next - c;
                if d.length() < r {
                    next = c + d.normalize_or(Vec3::Z) * r;
                }
            }
            prev[j] = cur[j];
            cur[j] = next;
            let now = (next - head).normalize_or(Vec3::NEG_Y);
            frame = Quat::from_rotation_arc(frame * t.axes[j], now) * frame;
            head = next;
            sum += (cur[j] - t.joints[j + 1][k]).length_squared();
        }
    }
    (sum / (t.hips.len() * n) as f32).sqrt() * 1000.0
}

fn fit(t: &Track) -> ([f32; 3], f32) {
    let mut best = (DEFAULT, f32::MAX);
    for si in 0..32 {
        let stiffness = 0.05 * 1.3f32.powi(si);
        for di in 0..16 {
            let drag = 0.01 + di as f32 * 0.06;
            for gravity in [0.0, 0.05, 0.15, 0.3, 0.6] {
                let e = error(t, [stiffness, drag, gravity]);
                if e < best.1 {
                    best = ([stiffness, drag, gravity], e);
                }
            }
        }
    }
    best
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn tracks(sw: &Swing, chain: &Value, spheres: &[(String, Vec3, f32)], hit: f32) -> Option<Track> {
    let rest: Vec<Vec3> = chain["joints"].as_array()?.iter().map(|j| {
        let a = j.as_array().unwrap();
        Vec3::new(a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32, a[2].as_f64().unwrap() as f32)
    }).collect();
    let at: Vec<usize> = rest.iter().map(|&p| nearest(&sw.rest, p)).collect();
    let hips0 = Mat3::from_mat4(*sw.hips.first()?).inverse();
    let used = rest.len().min(LINKS + 1);
    Some(Track {
        joints: (0..used).map(|j| sw.frames.iter().map(|f| f[at[j]]).collect()).collect(),
        hips: sw.hips.clone(),
        spheres: sw.bones.iter().map(|m| spheres.iter().map(|(b, c, r)| (m[bone(b)].transform_point3(*c), r + hit)).collect()).collect(),
        axes: (0..used - 1).map(|j| (hips0 * (sw.rest[at[j + 1]] - sw.rest[at[j]])).normalize_or(Vec3::NEG_Y)).collect(),
        lengths: (0..used - 1).map(|j| (sw.rest[at[j + 1]] - sw.rest[at[j]]).length()).collect(),
    })
}

/// `meta.spring_bones`: VRM 0.x `secondaryAnimation` for the loose hems, fitted to the stride.
pub fn export(outfit: &Outfit, wearer: &Wearer, colliders: &[Value]) -> Value {
    let Some(walk) = poses().into_iter().find(|p| p.name == "walk") else { return Value::Null };
    let (ramp, hold) = (30, 15);
    let swings = simulate(outfit, wearer, &walk, ramp, hold, ramp + hold);
    let spheres: Vec<(String, Vec3, f32)> = colliders
        .iter()
        .flat_map(|c| {
            let bone = c["bone"].as_str().unwrap_or("hips").to_string();
            let (a, b) = (wearer.joint(&bone).unwrap_or_default(), wearer.joint(c["tail"].as_str().unwrap_or("")).unwrap_or_default());
            let radius = c["radius"].as_f64().unwrap_or(0.05) as f32;
            [0.25f32, 0.5, 0.75].map(|t| (bone.clone(), a.lerp(b, t), radius))
        })
        .collect();
    let mut groups = Vec::new();
    let mut nodes = Vec::new();
    let mut report = Vec::new();
    for sw in &swings {
        let chains = &outfit.springs[sw.garment];
        let found: Vec<(&Value, Track)> = chains.iter().filter_map(|c| tracks(sw, c, &spheres, c["hit_radius"].as_f64().unwrap_or(0.02) as f32).map(|t| (c, t))).collect();
        if found.is_empty() {
            continue;
        }
        let fits: Vec<([f32; 3], f32)> = found.iter().map(|(_, t)| fit(t)).collect();
        let chosen = [0, 1, 2].map(|k| median(fits.iter().map(|f| f.0[k]).collect()));
        let rms = |p: [f32; 3]| (found.iter().map(|(_, t)| error(t, p).powi(2)).sum::<f32>() / found.len() as f32).sqrt();
        let (fitted, default) = (rms(chosen), rms(DEFAULT));
        let rigid = rms([60.0, 0.5, 0.0]);
        let kind = outfit.garments[sw.garment].kind.name();
        let hit = found.iter().map(|(c, _)| c["hit_radius"].as_f64().unwrap_or(0.02) as f32).fold(0.0, f32::max);
        let mut roots = Vec::new();
        for (c, _) in &found {
            let name = c["name"].as_str().unwrap_or("chain");
            let joints = c["joints"].as_array().cloned().unwrap_or_default();
            for (j, p) in joints.iter().enumerate() {
                let node = format!("cloth_{name}_{j}");
                if j == 0 {
                    roots.push(node.clone());
                }
                nodes.push(json!({ "node": node, "parent": if j == 0 { "hips".to_string() } else { format!("cloth_{name}_{}", j - 1) }, "position": p }));
            }
        }
        groups.push(json!({
            "comment": format!("garment {} {kind}", sw.garment + 1),
            "stiffiness": round(chosen[0]),
            "gravityPower": round(chosen[2]),
            "gravityDir": { "x": 0.0, "y": -1.0, "z": 0.0 },
            "dragForce": round(chosen[1]),
            "center": -1,
            "hitRadius": round(hit),
            "bones": roots,
            "colliderGroups": (0..spheres.len()).collect::<Vec<_>>(),
        }));
        report.push(json!({
            "garment": sw.garment + 1,
            "type": kind,
            "chains": found.len(),
            "stiffness": round(chosen[0]), "drag": round(chosen[1]), "gravity": round(chosen[2]),
            "fit_rms_mm": round(fitted),
            "default_rms_mm": round(default),
            "rigid_rms_mm": round(rigid),
            "verdict": if fitted < rigid * 0.9 { "springs follow the simulated hem better than a rigid one" } else { "no better than a rigid hem: the simulated hem moves by contact and folding, which a fixed-length chain cannot do; treat these settings as plausible defaults, not as a fit" },
        }));
    }
    json!({
        "fitted_to": "a stride of the cloth simulation: the tip of each chain against the VRM 0.x Verlet step",
        "groups": report,
        "secondaryAnimation": {
            "boneGroups": groups,
            "colliderGroups": spheres.iter().map(|(b, at, radius)| {
                let at = *at - wearer.joint(b).unwrap_or_default();
                json!({
                    "node": b,
                    "colliders": [{ "offset": { "x": round(at.x), "y": round(at.y), "z": round(at.z) }, "radius": round(*radius) }],
                })
            }).collect::<Vec<_>>(),
        },
        "nodes": nodes,
        "how": "Each chain has its own joint nodes `cloth_<chain>_<n>`, joint 0 a child of the hips bone and each the child of the one before; positions are in the rest pose. Cloth vertices of the garment's hanging sheets follow the chain nearest in angle round the waist, by height down the hem (0 at the waist, 1 at the hem); the rest of a garment stays skinned to the humanoid bones, as the weights of the pieces say. `stiffiness` is the VRM 0.x spelling.",
    })
}
