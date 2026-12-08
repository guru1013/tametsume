//! Judging the written model: what is in the file, then what happens to it when the motion
//! tool's clips pose it. Every check reads the VRM file as written, and every one has a test
//! that feeds it a model broken in the way it looks for.

use super::body::{self, COUNT, NAMES, PARENTS};
use super::pose::{Clip, Pose, forward, skin_mesh};
use super::vrm::{Loaded, LoadedMesh, humanoid_name};
use crate::Issue;
use glam::Vec3;
use serde_json::{Value, json};

/// Largest a body edge may grow once posed, and smallest it may shrink, against its rest length.
pub const STRETCH_MAX: f32 = 4.0;
pub const SQUEEZE_MIN: f32 = 0.02;
/// A joint's skin may not fall below this share of its rest distance from the joint, for all but
/// the worst twentieth of the vertices near it.
pub const COLLAPSE_MIN: f32 = 0.30;
/// The right wrist the clip names and the one the file poses to must agree to this, metres.
pub const WRIST_TOLERANCE: f32 = 0.003;

fn error(code: &'static str, message: String) -> Issue {
    Issue { level: "error", code, message }
}

fn list(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(6).map(String::as_str).collect();
    format!("{}{}", shown.join(", "), if names.len() > 6 { format!(" and {} more", names.len() - 6) } else { String::new() })
}

/// All 52 bones are there with the right parents, and the VRM humanoid names them.
pub fn bones(l: &Loaded) -> Vec<Issue> {
    let mut issues = Vec::new();
    if !l.is_vrm0 {
        issues.push(error("missing_bone", "the file is not a VRM 0.x model (no `VRM` extension with a spec version)".into()));
    }
    let missing: Vec<String> = (0..COUNT).filter(|&i| l.bone_node[i].is_none()).map(|i| NAMES[i].to_string()).collect();
    if !missing.is_empty() {
        issues.push(error("missing_bone", format!("the skeleton lacks {}; the motion tool refuses a model without its body bones", list(&missing))));
    }
    let wrong: Vec<String> = (0..COUNT)
        .filter(|&i| {
            let Some(node) = l.bone_node[i] else { return false };
            let parent = l.nodes[node].parent.map(|p| l.nodes[p].name.as_str());
            PARENTS[i] >= 0 && parent != Some(NAMES[PARENTS[i] as usize])
        })
        .map(|i| NAMES[i].to_string())
        .collect();
    if !wrong.is_empty() {
        issues.push(error("missing_bone", format!("bones with the wrong parent: {}", list(&wrong))));
    }
    let unnamed: Vec<String> = (0..COUNT)
        .filter(|&i| l.bone_node[i].is_some_and(|n| !l.humanoid.iter().any(|(name, node)| *name == humanoid_name(NAMES[i]) && *node == n)))
        .map(|i| humanoid_name(NAMES[i]))
        .collect();
    if !unnamed.is_empty() {
        issues.push(error("missing_bone", format!("the VRM humanoid does not name {}", list(&unnamed))));
    }
    issues
}

/// Arms level, facing -Z, standing on the floor, the right hand toward +X.
pub fn rest_pose(l: &Loaded) -> Vec<Issue> {
    let Some(r) = l.rest() else { return Vec::new() };
    let mut issues = Vec::new();
    let mut fail = |m: String| issues.push(error("rest_pose", m));
    if r[body::R_HAND].x <= r[body::L_HAND].x + 0.2 {
        fail("the right hand is not toward +X; the model faces the wrong way or its sides are swapped".into());
    }
    for (side, [upper, lower, hand]) in [("left", [body::L_UPPER_ARM, body::L_LOWER_ARM, body::L_HAND]), ("right", [body::R_UPPER_ARM, body::R_LOWER_ARM, body::R_HAND])] {
        let (a, b, c) = (r[upper], r[lower], r[hand]);
        if (c.y - a.y).abs() > 0.04 || (b.y - a.y).abs() > 0.04 || (c.z - a.z).abs() > 0.05 || (c.x - a.x).abs() < 0.3 {
            fail(format!("the {side} arm is not held out level (a T-pose): shoulder {a:.2}, hand {c:.2}"));
        }
    }
    for (side, foot, toe) in [("left", body::L_FOOT, body::L_TOE), ("right", body::R_FOOT, body::R_TOE)] {
        if r[toe].z >= r[foot].z - 0.03 {
            fail(format!("the {side} toes are not in front of the ankle toward -Z"));
        }
    }
    let up = [body::HIPS, body::SPINE, body::CHEST, body::UPPER_CHEST, body::NECK, body::HEAD];
    if up.windows(2).any(|w| r[w[1]].y <= r[w[0]].y) || r[body::L_LOWER_LEG].y >= r[body::HIPS].y || r[body::L_FOOT].y >= r[body::L_LOWER_LEG].y {
        fail("the trunk and legs are not in order from the floor up".into());
    }
    if (r[body::L_HAND].x + r[body::R_HAND].x).abs() > 0.02 || (r[body::L_FOOT].x + r[body::R_FOOT].x).abs() > 0.02 {
        fail("the two sides are not mirrored about x = 0".into());
    }
    let low = l.meshes.iter().filter(|m| m.name == "body").flat_map(|m| m.positions.iter().map(|p| p.y)).fold(f32::MAX, f32::min);
    if !(-0.01..=0.02).contains(&low) {
        fail(format!("the body's lowest point is at y = {low:.3}; feet must stand on y = 0"));
    }
    issues
}

/// Skin: every vertex has bones that exist and weights that sum to one.
pub fn weights(l: &Loaded) -> Vec<Issue> {
    let mut issues = Vec::new();
    for mesh in &l.meshes {
        let n = mesh.positions.len();
        if mesh.indices.len() % 3 != 0 || mesh.indices.iter().any(|&i| i as usize >= n) {
            issues.push(error("bad_weights", format!("`{}`: triangle indices fall outside the vertices", mesh.name)));
        }
        if !mesh.skinned {
            issues.push(error("unskinned", format!("`{}` has no bone weights, so it would stay behind when the character moves", mesh.name)));
            continue;
        }
        let bad: Vec<usize> = (0..n)
            .filter(|&i| {
                let (j, w) = (mesh.joints[i], mesh.weights[i]);
                let sum: f32 = w.iter().sum();
                (sum - 1.0).abs() > 0.002 || w.iter().any(|v| !(*v >= 0.0)) || (0..4).any(|k| w[k] > 0.0 && j[k] >= COUNT)
            })
            .collect();
        if !bad.is_empty() {
            let (i, sum) = (bad[0], mesh.weights[bad[0]].iter().sum::<f32>());
            issues.push(error("bad_weights", format!("`{}`: {} of {n} vertices have weights that are not one total on real bones; vertex {i} sums to {sum:.3}", mesh.name, bad.len())));
        }
    }
    issues
}

/// The body surface is closed: an open edge is a crack.
pub fn cracks(l: &Loaded) -> Vec<Issue> {
    let Some(mesh) = l.mesh("body") else {
        return vec![error("cracks", "the file has no `body` mesh".into())];
    };
    match body::open_edges(&mesh.positions, &mesh.indices) {
        0 => Vec::new(),
        n => vec![error("cracks", format!("the body surface has {n} open edges, which show as cracks; a vertex was moved from its neighbours or a triangle is missing"))],
    }
}

/// Is `p` inside the closed mesh `tris`: an odd number of crossings of a ray going up.
fn inside(p: Vec3, tris: &[[Vec3; 3]]) -> bool {
    let d = Vec3::new(0.0123, 1.0, 0.0071).normalize();
    let mut crossings = 0;
    for t in tris {
        let (e1, e2) = (t[1] - t[0], t[2] - t[0]);
        let h = d.cross(e2);
        let a = e1.dot(h);
        if a.abs() < 1e-12 {
            continue;
        }
        let f = 1.0 / a;
        let s = p - t[0];
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = f * d.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if f * e2.dot(q) > 1e-6 {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}

/// The top ring of the neck at rest: the body's highest vertices.
fn neck_ring(body: &LoadedMesh) -> Vec<usize> {
    let top = body.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    (0..body.positions.len()).filter(|&i| body.positions[i].y >= top - 0.004).collect()
}

/// How many vertices of the neck's top ring lie outside the head, when posed by `pose`.
pub fn neck_outside(l: &Loaded, rest: &[Vec3; COUNT], pose: &Pose) -> Result<(usize, usize, f32), String> {
    let body = l.mesh("body").ok_or("no `body` mesh")?;
    let head = l.mesh("head").ok_or("no `head` mesh")?;
    let ring = neck_ring(body);
    let (placed, _) = skin_mesh(rest, pose, body);
    let (head_at, _) = skin_mesh(rest, pose, head);
    let tris: Vec<[Vec3; 3]> = head.indices.chunks(3).map(|t| [head_at[t[0] as usize], head_at[t[1] as usize], head_at[t[2] as usize]]).collect();
    let mut outside = 0;
    let mut worst = 0.0f32;
    for &i in &ring {
        if !inside(placed[i], &tris) {
            outside += 1;
            let near = head_at.iter().map(|h| h.distance(placed[i])).fold(f32::MAX, f32::min);
            worst = worst.max(near);
        }
    }
    Ok((outside, ring.len(), worst))
}

fn identity(rest: &[Vec3; COUNT]) -> Pose {
    Pose { position: *rest, rotation: [glam::Quat::IDENTITY; COUNT] }
}

/// The neck's top ring is inside the head: no gap between them.
pub fn neck_gap(l: &Loaded, pose: Option<(&[Vec3; COUNT], &Pose)>, what: &str) -> Vec<Issue> {
    let Some(rest) = l.rest() else { return Vec::new() };
    let rest_pose = identity(&rest);
    let (rest, pose) = pose.unwrap_or((&rest, &rest_pose));
    match neck_outside(l, rest, pose) {
        Err(e) => vec![error("neck_gap", e)],
        Ok((0, _, _)) => Vec::new(),
        Ok((n, of, gap)) => vec![error("neck_gap", format!("{what}: {n} of {of} vertices on top of the neck are outside the head, up to {:.1} mm away: the head floats off the body or the neck is not bound to the head", gap * 1000.0))],
    }
}

/// Everything about the file at rest.
pub fn at_rest(l: &Loaded) -> Vec<Issue> {
    let mut issues = bones(l);
    issues.extend(rest_pose(l));
    issues.extend(weights(l));
    issues.extend(cracks(l));
    if issues.iter().all(|i| i.code != "missing_bone") {
        issues.extend(neck_gap(l, None, "at rest"));
    }
    issues
}

// ---- Posed -------------------------------------------------------------------------------------

/// Places of the body where skin is most at risk, and how far from the joint to look.
pub const REGIONS: [(&str, usize, f32); 7] = [
    ("left shoulder", body::L_UPPER_ARM, 0.07),
    ("right shoulder", body::R_UPPER_ARM, 0.07),
    ("left hip", body::L_UPPER_LEG, 0.08),
    ("right hip", body::R_UPPER_LEG, 0.08),
    ("left knee", body::L_LOWER_LEG, 0.06),
    ("right knee", body::R_LOWER_LEG, 0.06),
    ("neck", body::NECK, 0.05),
];

pub struct Posed {
    pub issues: Vec<Issue>,
    pub measures: Value,
}

/// A frame's measures: most stretched and most squeezed edge, and the share of each region's
/// skin that remains near its joint (the lowest twentieth).
pub struct Frame {
    /// The most the crotch web is stretched; reported, not judged.
    pub web: f32,
    pub stretch: f32,
    pub squeeze: f32,
    /// Rest middle of the most stretched and the most squeezed edge.
    pub stretch_at: Vec3,
    pub squeeze_at: Vec3,
    pub kept: Vec<f32>,
}

pub struct Regions {
    /// For each region the body vertices near its joint at rest.
    pub near: Vec<Vec<usize>>,
    pub edges: Vec<(u32, u32, f32)>,
    /// Edges that join the two legs at the crotch: a web that has to stretch as they part.
    pub web: Vec<(u32, u32, f32)>,
}

pub fn regions(body: &LoadedMesh, rest: &[Vec3; COUNT]) -> Regions {
    // Fingers are separate tubes and move without the body: only the body proper counts. A joint
    // sits inside a thick limb, so look from the nearest skin out a hand's width.
    let on_body = |i: usize| body.joints[i].iter().zip(&body.weights[i]).any(|(&b, &w)| w > 0.0 && b < body::BODY);
    let near = REGIONS
        .iter()
        .map(|&(_, bone, radius)| {
            let closest = (0..body.positions.len()).filter(|&i| on_body(i)).map(|i| body.positions[i].distance(rest[bone])).fold(f32::MAX, f32::min);
            let reach = radius.max(closest + 0.05);
            (0..body.positions.len())
                .filter(|&i| {
                    let d = body.positions[i].distance(rest[bone]);
                    d < reach && d > 0.012 && on_body(i)
                })
                .collect()
        })
        .collect();
    let leg = |v: usize, first: usize| (0..4).filter(|&k| (first..first + 4).contains(&body.joints[v][k])).map(|k| body.weights[v][k]).sum::<f32>();
    let mut seen = std::collections::HashSet::new();
    let (mut edges, mut web) = (Vec::new(), Vec::new());
    for t in body.indices.chunks(3) {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            let key = (a.min(b), a.max(b));
            let length = body.positions[a as usize].distance(body.positions[b as usize]);
            if length > 0.003 && seen.insert(key) {
                let joins = [a, b].iter().all(|&v| leg(v as usize, body::L_UPPER_LEG) > 0.15 && leg(v as usize, body::R_UPPER_LEG) > 0.15);
                if joins {
                    web.push((key.0, key.1, length));
                } else {
                    edges.push((key.0, key.1, length));
                }
            }
        }
    }
    Regions { near, edges, web }
}

pub fn measure(body: &LoadedMesh, rest: &[Vec3; COUNT], pose: &Pose, r: &Regions) -> Frame {
    let (placed, _) = skin_mesh(rest, pose, body);
    let (mut stretch, mut squeeze) = (0.0f32, f32::MAX);
    let (mut stretch_at, mut squeeze_at) = (Vec3::ZERO, Vec3::ZERO);
    for &(a, b, length) in &r.edges {
        let ratio = placed[a as usize].distance(placed[b as usize]) / length;
        let middle = (body.positions[a as usize] + body.positions[b as usize]) * 0.5;
        if ratio > stretch {
            (stretch, stretch_at) = (ratio, middle);
        }
        if ratio < squeeze {
            (squeeze, squeeze_at) = (ratio, middle);
        }
    }
    let web = r.web.iter().map(|&(a, b, l)| placed[a as usize].distance(placed[b as usize]) / l).fold(0.0, f32::max);
    let kept = r
        .near
        .iter()
        .zip(REGIONS)
        .map(|(vertices, (_, bone, _))| {
            let mut ratios: Vec<f32> = vertices.iter().map(|&i| placed[i].distance(pose.position[bone]) / body.positions[i].distance(rest[bone])).collect();
            ratios.sort_by(f32::total_cmp);
            ratios.get(ratios.len() / 20).copied().unwrap_or(1.0)
        })
        .collect();
    Frame { web, stretch, squeeze, stretch_at, squeeze_at, kept }
}

/// The bone whose joint is nearest `p`, and where `p` is, for messages.
fn near_bone(rest: &[Vec3; COUNT], p: Vec3) -> String {
    let (i, d) = (0..COUNT).map(|i| (i, rest[i].distance(p))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    format!("{:.0} cm from {}, y = {:.2} m", d * 100.0, NAMES[i].trim_start_matches("J_Bip_"), p.y)
}

/// Pose the file by a clip and judge it.
pub fn posed(l: &Loaded, clip: &Clip) -> Posed {
    let Some(rest) = l.rest() else { return Posed { issues: Vec::new(), measures: json!(null) } };
    let Some(body) = l.mesh("body") else { return Posed { issues: Vec::new(), measures: json!(null) } };
    let regions = regions(body, &rest);
    let mut issues = Vec::new();
    let (mut worst_stretch, mut worst_squeeze) = ((0.0f32, 0usize), (f32::MAX, 0usize));
    let (mut stretch_at, mut squeeze_at) = (Vec3::ZERO, Vec3::ZERO);
    let mut worst_kept = vec![(f32::MAX, 0usize); REGIONS.len()];
    let mut wrist = (0.0f32, 0usize);
    let mut web = 0.0f32;
    let mut gap: Option<(usize, usize, f32, usize)> = None;
    for frame in 0..clip.rotations.len() {
        let pose = forward(&rest, clip, frame);
        let m = measure(body, &rest, &pose, &regions);
        web = web.max(m.web);
        if m.stretch > worst_stretch.0 {
            worst_stretch = (m.stretch, frame);
            stretch_at = m.stretch_at;
        }
        if m.squeeze < worst_squeeze.0 {
            worst_squeeze = (m.squeeze, frame);
            squeeze_at = m.squeeze_at;
        }
        for (slot, k) in worst_kept.iter_mut().zip(&m.kept) {
            if *k < slot.0 {
                *slot = (*k, frame);
            }
        }
        if let Some(c) = clip.check.get(frame) {
            let d = pose.position[body::R_HAND].distance(Vec3::new(c[0], c[1], c[2]));
            if d > wrist.0 {
                wrist = (d, frame);
            }
        }
        // The head is checked on a few frames; the test is the slowest here.
        if frame % 6 == 0 || frame + 1 == clip.rotations.len() {
            if let Ok((outside, of, far)) = neck_outside(l, &rest, &pose) {
                if outside > 0 && gap.is_none_or(|g| far > g.2) {
                    gap = Some((outside, of, far, frame));
                }
            }
        }
    }
    let name = &clip.name;
    if worst_stretch.0 > STRETCH_MAX {
        issues.push(error("crack_posed", format!("`{name}` frame {}: a body edge grows {:.1} times its length; skin tears where weights jump between bones (at {})", worst_stretch.1, worst_stretch.0, near_bone(&rest, stretch_at))));
    }
    if worst_squeeze.0 < SQUEEZE_MIN {
        issues.push(error("crack_posed", format!("`{name}` frame {}: a body edge shrinks to {:.2} of its length; skin folds flat (at {})", worst_squeeze.1, worst_squeeze.0, near_bone(&rest, squeeze_at))));
    }
    for (&(label, _, _), &(kept, frame)) in REGIONS.iter().zip(&worst_kept) {
        if kept < COLLAPSE_MIN {
            issues.push(error("collapse", format!("`{name}` frame {frame}: skin at the {label} falls to {kept:.2} of its distance from the joint; the weights blend bones that turn too far apart")));
        }
    }
    if !clip.check.is_empty() && wrist.0 > WRIST_TOLERANCE {
        issues.push(error("fk_mismatch", format!("`{name}` frame {}: the right wrist is {:.1} mm from where the clip puts it; the file's rest pose is not the one the clip was made for", wrist.1, wrist.0 * 1000.0)));
    }
    if let Some((outside, of, far, frame)) = gap {
        issues.push(error("neck_gap", format!("`{name}` frame {frame}: {outside} of {of} vertices on top of the neck leave the head, up to {:.1} mm", far * 1000.0)));
    }
    let measures = json!({
        "frames": clip.rotations.len(),
        "edge_stretch_max": { "ratio": worst_stretch.0, "frame": worst_stretch.1, "at": near_bone(&rest, stretch_at) },
        "edge_squeeze_min": { "ratio": worst_squeeze.0, "frame": worst_squeeze.1, "at": near_bone(&rest, squeeze_at) },
        "skin_kept_near_joint": REGIONS.iter().zip(&worst_kept).map(|(r, k)| json!({ "region": r.0, "share": k.0, "frame": k.1 })).collect::<Vec<_>>(),
        "crotch_web_stretch_max": web,
        "right_wrist_error_mm": wrist.0 * 1000.0,
    });
    Posed { issues, measures }
}
