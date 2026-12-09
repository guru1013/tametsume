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
/// The skin round a limb may not fall below this share of its rest distance from the limb's
/// bone, for all but the worst twentieth of the vertices near the joint. Two bones turned 180
/// degrees apart leave nothing (0); the cut that tests the shoulders reaches about 0.25.
pub const COLLAPSE_MIN: f32 = 0.20;
/// The skin round a limb is also judged ring by ring along its bone, this long, metres; a ring
/// counts with this many vertices, and its middle vertex is what it keeps.
pub const RING: f32 = 0.015;
pub const RING_VERTICES: usize = 8;
/// A part's vertex may lie this deep inside the body, metres, before it counts as clipping.
pub const CLASH_DEPTH: f32 = 0.01;
/// Parts are the meshes named for what they are: the head's own are not judged here.
pub const PART_KINDS: [&str; 5] = ["hair_", "clothing_", "shoes_", "accessory_", "weapon_"];
/// The right wrist the clip names and the one the file poses to must agree to this, metres.
pub const WRIST_TOLERANCE: f32 = 0.003;
/// The most a skin edge's fold angle may change from rest, in degrees, at a shoulder or a hip.
pub const CREASE_MAX: f32 = 110.0;
/// A crease is this many edges folded at once; fewer is a sliver, not a line.
pub const CREASE_EDGES: usize = 6;
/// Or folded edges this far apart, metres: a line on skin cut in large triangles, where a turned
/// sliver spans less than one triangle.
pub const CREASE_SPAN: f32 = 0.02;
/// The most the arms may drag the skin of the chest from where the trunk's own bones put it.
pub const TRUNK_DRAG_MAX: f32 = 0.03;
/// Crotch height over body height, the range an anime figure has; outside it is a warning.
/// The outline of the gap between the thighs may have this many corners (its top is one).
pub const GAP_CORNERS_MAX: usize = 1;
pub const CROTCH_RANGE: (f32, f32) = (0.48, 0.55);

fn error(code: &'static str, message: String) -> Issue {
    Issue { level: "error", code, message }
}

fn list(names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(6).map(String::as_str).collect();
    format!("{}{}", shown.join(", "), if names.len() > 6 { format!(" and {} more", names.len() - 6) } else { String::new() })
}

/// Height of the crotch: the lowest skin on the midline below the hips.
pub fn crotch_height(body: &LoadedMesh) -> f32 {
    body.positions.iter().filter(|p| p.x.abs() < 0.015 && p.y > 0.3 && p.y < 1.0).map(|p| p.y).fold(f32::MAX, f32::min)
}

/// Proportions of the file at rest: the standing height and where the crotch is.
pub fn rest_measures(l: &Loaded) -> Value {
    let Some(body) = l.mesh("body") else { return json!(null) };
    let height = l.meshes.iter().flat_map(|m| m.positions.iter().map(|p| p.y)).fold(f32::MIN, f32::max);
    let crotch = crotch_height(body);
    json!({ "height_m": height, "crotch_m": crotch, "crotch_over_height": crotch / height, "crotch_range": [CROTCH_RANGE.0, CROTCH_RANGE.1] })
}

/// A body whose legs start too low or too high for the style: advice, not a failure.
pub fn proportions(l: &Loaded) -> Vec<Issue> {
    let m = rest_measures(l);
    let Some(ratio) = m["crotch_over_height"].as_f64().map(|r| r as f32) else { return Vec::new() };
    if ratio < CROTCH_RANGE.0 || ratio > CROTCH_RANGE.1 {
        let side = if ratio < CROTCH_RANGE.0 { "low: the legs look short" } else { "high: the legs look long" };
        return vec![Issue { level: "warning", code: "crotch_height", message: format!("the crotch is at {ratio:.2} of the height, {side}; anime figures keep it between {:.2} and {:.2}", CROTCH_RANGE.0, CROTCH_RANGE.1) }];
    }
    Vec::new()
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

/// How far, metres, a loose piece of the body (a finger, a hand, the toes) may sit from the
/// nearest hand, finger, foot or toe joint, or any piece from the bone that carries most of it.
pub const LOOSE_REACH: f32 = 0.08;
/// The mean, metres, over a piece's vertices.
pub const LOOSE_BONE: f32 = 0.10;

/// Distance from `p` to a bone: to the segments to its children, or its joint if it has none.
fn bone_distance(rest: &[Vec3; COUNT], bone: usize, p: Vec3) -> f32 {
    (0..COUNT).filter(|&c| PARENTS[c] == bone as i32).map(|c| segment_distance(p, rest[bone], rest[c])).fold(rest[bone].distance(p), f32::min)
}

/// The body is one surface, and the pieces apart from it are fingers, hands and toes at their
/// joints, or (a robot's plates) pieces round the bone that carries them. A hand made on a hanging arm and left there when the arm is raised to the
/// T-pose is such a piece far from any hand.
pub fn loose_skin(l: &Loaded) -> Vec<Issue> {
    let (Some(mesh), Some(rest)) = (l.mesh("body"), l.rest()) else { return Vec::new() };
    let n = mesh.positions.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn root(parent: &mut [usize], mut v: usize) -> usize {
        while parent[v] != v {
            parent[v] = parent[parent[v]];
            v = parent[v];
        }
        v
    }
    let mut join = |parent: &mut Vec<usize>, a: usize, b: usize| {
        let (ra, rb) = (root(parent, a), root(parent, b));
        if ra != rb {
            parent[ra] = rb;
        }
    };
    for t in mesh.indices.chunks(3) {
        join(&mut parent, t[0] as usize, t[1] as usize);
        join(&mut parent, t[1] as usize, t[2] as usize);
    }
    // Corners split for their normals are one place.
    let mut first: std::collections::HashMap<[i32; 3], usize> = std::collections::HashMap::new();
    for (i, p) in mesh.positions.iter().enumerate() {
        let key = [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i32);
        if let Some(&j) = first.get(&key) {
            join(&mut parent, i, j);
        } else {
            first.insert(key, i);
        }
    }
    // For each piece: the sum of its vertices, their count, and the sum of each one's distance
    // from the bone that carries most of it.
    let mut pieces: std::collections::HashMap<usize, (Vec3, usize, f32)> = std::collections::HashMap::new();
    for i in 0..n {
        let r = root(&mut parent, i);
        let p = mesh.positions[i];
        let off = if mesh.skinned {
            let k = (0..4).max_by(|&a, &b| mesh.weights[i][a].total_cmp(&mesh.weights[i][b])).unwrap_or(0);
            if mesh.joints[i][k] < COUNT { bone_distance(&rest, mesh.joints[i][k], p) } else { f32::MAX }
        } else {
            f32::MAX
        };
        let e = pieces.entry(r).or_insert((Vec3::ZERO, 0, 0.0));
        e.0 += p;
        e.1 += 1;
        e.2 += off.min(10.0);
    }
    let largest = pieces.values().map(|p| p.1).max().unwrap_or(0);
    let ends: Vec<Vec3> = (0..COUNT)
        .filter(|&b| b >= body::BODY || [body::L_HAND, body::R_HAND, body::L_FOOT, body::R_FOOT, body::L_TOE, body::R_TOE].contains(&b))
        .map(|b| rest[b])
        .collect();
    let mut stray: Vec<(Vec3, f32, usize)> = pieces
        .values()
        .filter(|p| p.1 < largest)
        .filter(|p| p.2 / p.1 as f32 > LOOSE_BONE)
        .map(|p| {
            let centre = p.0 / p.1 as f32;
            (centre, ends.iter().map(|e| e.distance(centre)).fold(f32::MAX, f32::min), p.1)
        })
        .filter(|s| s.1 > LOOSE_REACH)
        .collect();
    if stray.is_empty() {
        return Vec::new();
    }
    stray.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (c, d, count) = stray[0];
    vec![error("loose_skin", format!(
        "{} piece(s) of the body lie apart from it and from every hand, finger and toe; the worst, {count} vertices round ({:.2}, {:.2}, {:.2}), is {:.0} mm from the nearest. A hand or foot made before the limb was moved was left where it was",
        stray.len(), c.x, c.y, c.z, d * 1000.0
    ))]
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

/// The body's triangles hung on a grid over the ground plane, so a vertical ray meets only the
/// few above or below it, and its vertices on a grid for the nearest.
struct BodyGrid {
    cell: f32,
    tris: Vec<[Vec3; 3]>,
    columns: std::collections::HashMap<(i32, i32), Vec<u32>>,
    points: Vec<Vec3>,
    nearby: std::collections::HashMap<(i32, i32, i32), Vec<u32>>,
}

impl BodyGrid {
    fn new(positions: &[Vec3], indices: &[u32]) -> BodyGrid {
        let cell = 0.03;
        let tris: Vec<[Vec3; 3]> = indices.chunks(3).map(|t| [positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]]).collect();
        let at = |v: f32| (v / cell).floor() as i32;
        let mut columns: std::collections::HashMap<(i32, i32), Vec<u32>> = std::collections::HashMap::new();
        for (n, t) in tris.iter().enumerate() {
            // The test ray leans a little: pad the triangle's footprint by the lean over 2.5 m.
            let (low, high) = (t[0].min(t[1]).min(t[2]) - Vec3::splat(0.035), t[0].max(t[1]).max(t[2]) + Vec3::splat(0.035));
            for x in at(low.x)..=at(high.x) {
                for z in at(low.z)..=at(high.z) {
                    columns.entry((x, z)).or_default().push(n as u32);
                }
            }
        }
        let mut nearby: std::collections::HashMap<(i32, i32, i32), Vec<u32>> = std::collections::HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            nearby.entry((at(p.x), at(p.y), at(p.z))).or_default().push(i as u32);
        }
        BodyGrid { cell, tris, columns, points: positions.to_vec(), nearby }
    }

    fn inside(&self, p: Vec3) -> bool {
        let key = ((p.x / self.cell).floor() as i32, (p.z / self.cell).floor() as i32);
        let Some(list) = self.columns.get(&key) else { return false };
        let tris: Vec<[Vec3; 3]> = list.iter().map(|&n| self.tris[n as usize]).collect();
        inside(p, &tris)
    }

    /// Distance to the nearest body vertex: how deep a point inside is, to within a vertex spacing.
    fn depth(&self, p: Vec3) -> f32 {
        let at = |v: f32| (v / self.cell).floor() as i32;
        let mut best = f32::MAX;
        for ring in 1..=4 {
            for x in at(p.x) - ring..=at(p.x) + ring {
                for y in at(p.y) - ring..=at(p.y) + ring {
                    for z in at(p.z) - ring..=at(p.z) + ring {
                        for &i in self.nearby.get(&(x, y, z)).into_iter().flatten() {
                            best = best.min(self.points[i as usize].distance(p));
                        }
                    }
                }
            }
            if best <= ring as f32 * self.cell {
                return best;
            }
        }
        best
    }
}

/// Parts against the body, posed by the clip: for each part the most vertices found inside the
/// body deeper than `CLASH_DEPTH`, and how deep.
pub fn clash(l: &Loaded, rest: &[Vec3; COUNT], clip: &Clip) -> (Vec<Issue>, Value) {
    let parts: Vec<&LoadedMesh> = l.meshes.iter().filter(|m| PART_KINDS.iter().any(|k| m.name.starts_with(k))).collect();
    let Some(body) = l.mesh("body") else { return (Vec::new(), json!(null)) };
    if parts.is_empty() {
        return (Vec::new(), json!([]));
    }
    // (inside, depth, frame) at the worst frame of each part.
    let mut worst = vec![(0usize, 0.0f32, 0usize); parts.len()];
    let frames = clip.rotations.len();
    for frame in (0..frames).step_by(4).chain([frames - 1]) {
        let pose = forward(rest, clip, frame);
        let (placed, _) = skin_mesh(rest, &pose, body);
        let grid = BodyGrid::new(&placed, &body.indices);
        for (slot, part) in worst.iter_mut().zip(&parts) {
            let (at, _) = skin_mesh(rest, &pose, part);
            let (mut count, mut deepest) = (0usize, 0.0f32);
            for p in at {
                if grid.inside(p) {
                    let depth = grid.depth(p);
                    if depth > CLASH_DEPTH {
                        count += 1;
                        deepest = deepest.max(depth);
                    }
                }
            }
            if count > slot.0 || (count == slot.0 && deepest > slot.1) {
                *slot = (count, deepest, frame);
            }
        }
    }
    let mut issues = Vec::new();
    let mut table = Vec::new();
    for (part, &(count, deepest, frame)) in parts.iter().zip(&worst) {
        let share = count as f32 / part.positions.len().max(1) as f32;
        table.push(json!({ "part": part.name, "vertices_inside": count, "deepest_mm": deepest * 1000.0, "frame": frame }));
        if count >= 3 && share >= 0.01 {
            // Hair rests on the shoulders and is the head tool's to settle: advice only.
            let level = if part.name.starts_with("hair_") { "warning" } else { "error" };
            issues.push(Issue { level, code: "part_clash", message: format!("`{}` in `{}` frame {frame}: {count} of {} vertices are inside the body, up to {:.0} mm deep; the part goes through the skin it should lie over", part.name, clip.name, part.positions.len(), deepest * 1000.0) });
        }
    }
    (issues, json!(table))
}

/// Clothing and shoes, the parts that cover skin.
pub const COVER_KINDS: [&str; 2] = ["clothing_", "shoes_"];
/// Skin this far out of the cloth over it shows; closer is drawn under the cloth's outline.
pub const SHOW_DEPTH: f32 = 0.0005;
/// How far under the skin, and over it, cloth is looked for.
pub const SHOW_REACH: (f32, f32) = (0.03, 0.02);
/// A patch of skin this many body vertices large is seen at the game camera.
pub const SHOW_COUNT: usize = 4;
/// Vertices out this near each other at rest are one patch, metres: neighbours on the skin.
pub const SHOW_PATCH: f32 = 0.025;
/// Cloth counts as fitted over a piece of skin when it lay this near it at rest, metres: a
/// sleeve swung through the neck is the motion's, not the fit's.
pub const SHOW_FITTED: f32 = 0.06;
/// Skin out of its cloth is still hidden by any other part this far over it, metres: a skirt
/// over a stocking, the hair over the neck.
pub const SHOW_HIDDEN: f32 = 0.08;

/// Triangles in cells, for short rays.
pub struct ClothGrid {
    cell: f32,
    tris: Vec<[Vec3; 3]>,
    cells: std::collections::HashMap<(i32, i32, i32), Vec<u32>>,
}

impl ClothGrid {
    pub fn new(tris: Vec<[Vec3; 3]>) -> ClothGrid {
        let cell = 0.02;
        let at = |v: f32| (v / cell).floor() as i32;
        let mut cells: std::collections::HashMap<(i32, i32, i32), Vec<u32>> = std::collections::HashMap::new();
        for (n, t) in tris.iter().enumerate() {
            let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            for x in at(low.x)..=at(high.x) {
                for y in at(low.y)..=at(high.y) {
                    for z in at(low.z)..=at(high.z) {
                        cells.entry((x, y, z)).or_default().push(n as u32);
                    }
                }
            }
        }
        ClothGrid { cell, tris, cells }
    }

    /// Where the line `p + n t`, `t` in `[low, high]`, meets a triangle: each `t`.
    pub fn hits(&self, p: Vec3, n: Vec3, low: f32, high: f32) -> Vec<f32> {
        self.hit_triangles(p, n, low, high).into_iter().map(|h| h.0).collect()
    }

    /// As `hits`, with the triangle met.
    pub fn hit_triangles(&self, p: Vec3, n: Vec3, low: f32, high: f32) -> Vec<(f32, usize)> {
        let at = |v: f32| (v / self.cell).floor() as i32;
        let (a, b) = (p + n * low, p + n * high);
        let (lo, hi) = (a.min(b), a.max(b));
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for x in at(lo.x)..=at(hi.x) {
            for y in at(lo.y)..=at(hi.y) {
                for z in at(lo.z)..=at(hi.z) {
                    for &i in self.cells.get(&(x, y, z)).into_iter().flatten() {
                        if !seen.insert(i) {
                            continue;
                        }
                        let [t0, t1, t2] = self.tris[i as usize];
                        let (e1, e2) = (t1 - t0, t2 - t0);
                        let q = n.cross(e2);
                        let det = e1.dot(q);
                        if det.abs() < 1e-12 {
                            continue;
                        }
                        let s = p - t0;
                        let u = s.dot(q) / det;
                        let r = s.cross(e1);
                        let v = n.dot(r) / det;
                        if u < 0.0 || v < 0.0 || u + v > 1.0 {
                            continue;
                        }
                        let t = e2.dot(r) / det;
                        if (low..=high).contains(&t) {
                            out.push((t, i as usize));
                        }
                    }
                }
            }
        }
        out
    }
}

/// Skin that lies outside the clothing over it: cloth under the skin along its normal and none
/// over it. Each such body vertex, posed, and how far out of the cloth it is.
pub fn skin_out(l: &Loaded, rest: &[Vec3; COUNT], pose: &Pose) -> Vec<(usize, Vec3, f32)> {
    let Some(body) = l.mesh("body") else { return Vec::new() };
    let (mut tris, mut fitted) = (Vec::new(), Vec::new());
    for m in l.meshes.iter().filter(|m| COVER_KINDS.iter().any(|k| m.name.starts_with(k))) {
        let (at, _) = skin_mesh(rest, pose, m);
        tris.extend(m.indices.chunks(3).map(|t| [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]]));
        fitted.extend(m.indices.chunks(3).map(|t| (m.positions[t[0] as usize] + m.positions[t[1] as usize] + m.positions[t[2] as usize]) / 3.0));
    }
    if tris.is_empty() {
        return Vec::new();
    }
    let grid = ClothGrid::new(tris);
    let (placed, normals) = skin_mesh(rest, pose, body);
    // Skin the body itself covers (a toe piece where it overlaps the foot, the neck's top inside
    // the head) is not seen.
    let mut own: Vec<[Vec3; 3]> = body.indices.chunks(3).map(|t| [placed[t[0] as usize], placed[t[1] as usize], placed[t[2] as usize]]).collect();
    if let Some(head) = l.mesh("head") {
        let (at, _) = skin_mesh(rest, pose, head);
        own.extend(head.indices.chunks(3).map(|t| [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]]));
    }
    let own = ClothGrid::new(own);
    // Nor is skin under another part further out: a skirt, the hair. A weapon moves past.
    let mut over = Vec::new();
    for m in l.meshes.iter().filter(|m| m.name != "body" && !m.name.starts_with("weapon_")) {
        let (at, _) = skin_mesh(rest, pose, m);
        over.extend(m.indices.chunks(3).map(|t| [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]]));
    }
    let over = ClothGrid::new(over);
    let mut out = Vec::new();
    for (i, (&p, &n)) in placed.iter().zip(&normals).enumerate() {
        let n = n.normalize_or(Vec3::ZERO);
        if n == Vec3::ZERO {
            continue;
        }
        let hits = grid.hit_triangles(p, n, -SHOW_REACH.0, SHOW_REACH.1);
        if hits.iter().any(|h| h.0 > -SHOW_DEPTH) {
            continue;
        }
        let Some(depth) = hits.iter().filter(|h| fitted[h.1].distance(body.positions[i]) < SHOW_FITTED).map(|h| -h.0).reduce(f32::min) else { continue };
        if !own.hits(p, n, 0.001, SHOW_REACH.1).is_empty() || !over.hits(p, n, SHOW_DEPTH, SHOW_HIDDEN).is_empty() {
            continue;
        }
        out.push((i, p, depth));
    }
    out
}

/// The largest patch of the vertices out, joined where they lie within `SHOW_PATCH` at rest.
fn largest_patch(body: &LoadedMesh, out: &[(usize, Vec3, f32)]) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..out.len()).collect();
    fn root(parent: &mut [usize], mut v: usize) -> usize {
        while parent[v] != v {
            parent[v] = parent[parent[v]];
            v = parent[v];
        }
        v
    }
    for a in 0..out.len() {
        for b in a + 1..out.len() {
            if body.positions[out[a].0].distance(body.positions[out[b].0]) < SHOW_PATCH {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[ra] = rb;
            }
        }
    }
    let mut groups: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for k in 0..out.len() {
        groups.entry(root(&mut parent, k)).or_default().push(k);
    }
    groups.into_values().max_by_key(|g| g.len()).unwrap_or_default()
}

/// Skin through clothing in one pose, as an issue, and the measure: a patch of `SHOW_COUNT`
/// vertices or more is seen.
pub fn skin_showing(l: &Loaded, rest: &[Vec3; COUNT], pose: &Pose, what: &str) -> (Option<Issue>, Value) {
    let Some(body) = l.mesh("body") else { return (None, json!(null)) };
    let out = skin_out(l, rest, pose);
    let patch = largest_patch(body, &out);
    let deepest = patch.iter().map(|&k| out[k].2).fold(0.0f32, f32::max);
    let mut near = std::collections::BTreeMap::new();
    for o in &out {
        *near.entry(nearest_joint(rest, body.positions[o.0])).or_insert(0usize) += 1;
    }
    let measure = json!({ "vertices": out.len(), "patch": patch.len(), "deepest_mm": deepest * 1000.0, "near": near });
    if patch.len() < SHOW_COUNT {
        return (None, measure);
    }
    // Named where the skin is at rest, which is where the weights and the fit live.
    let worst = patch.iter().map(|&k| out[k]).max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
    let issue = error("skin_showing", format!("{what}: a patch of {} body vertices comes out through the clothing over it, up to {:.1} mm (deepest {}); the part does not cover the body it is put on there", patch.len(), deepest * 1000.0, near_bone(rest, body.positions[worst.0])));
    (Some(issue), measure)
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
    issues.extend(loose_skin(l));
    if issues.iter().all(|i| i.code != "missing_bone") {
        issues.extend(neck_gap(l, None, "at rest"));
        if let Some(rest) = l.rest() {
            issues.extend(skin_showing(l, &rest, &identity(&rest), "at rest").0);
        }
    }
    issues.extend(proportions(l));
    issues
}

// ---- Posed -------------------------------------------------------------------------------------

/// Places of the body where skin is most at risk, and how far from the joint to look.
pub const REGIONS: [(&str, usize, f32); 7] = [
    ("left shoulder", body::L_UPPER_ARM, 0.16),
    ("right shoulder", body::R_UPPER_ARM, 0.16),
    ("left hip", body::L_UPPER_LEG, 0.08),
    ("right hip", body::R_UPPER_LEG, 0.08),
    ("left knee", body::L_LOWER_LEG, 0.06),
    ("right knee", body::R_LOWER_LEG, 0.06),
    ("neck", body::NECK, 0.05),
];

/// How far above its joint a region's skin must lie for its folds to count.
const FOLD_FLOOR: [f32; 4] = [0.0, -0.12, -1.0, -1.0];

fn bone_region(bone: usize) -> usize {
    match bone {
        body::L_UPPER_ARM | body::R_UPPER_ARM => 0,
        body::L_UPPER_LEG | body::R_UPPER_LEG => 1,
        body::L_LOWER_LEG | body::R_LOWER_LEG => 2,
        _ => 3,
    }
}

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
    /// Per region, the most any edge's fold angle changed from rest, in degrees.
    pub crease: Vec<(f32, Vec3)>,
    /// How far the chest's front is dragged from where the trunk bones alone put it, in metres.
    pub drag: f32,
    /// How far the pelvis floor has moved against the hips, metres.
    pub crotch: f32,
    /// The gap between the thighs seen from the front, when the legs are apart.
    pub gap: Option<super::contour::Contour>,
}

pub struct Regions {
    /// For each region the body vertices near its joint at rest.
    pub near: Vec<Vec<usize>>,
    pub edges: Vec<(u32, u32, f32)>,
    /// Edges that join the two legs at the crotch: a web that has to stretch as they part.
    pub web: Vec<(u32, u32, f32)>,
    /// Per region, the edges both of whose ends are near its joint, with the two vertices
    /// opposite them and the fold angle at rest.
    pub folds: Vec<Vec<Fold>>,
    /// The chest's front, which the arms should not move.
    pub chest: Vec<usize>,
    /// The skin between the legs, up to a hand's breadth above the crotch.
    pub floor: Vec<usize>,
    /// Where the crotch is at rest.
    pub crotch_y: f32,
}

pub struct Fold {
    pub edge: (u32, u32),
    pub across: (u32, u32),
    pub rest: f32,
}

fn fold_angle(p: &[Vec3], f: &Fold) -> f32 {
    let (a, b) = (p[f.edge.0 as usize], p[f.edge.1 as usize]);
    let n1 = (b - a).cross(p[f.across.0 as usize] - a).normalize_or_zero();
    let n2 = (a - b).cross(p[f.across.1 as usize] - b).normalize_or_zero();
    n1.dot(n2).clamp(-1.0, 1.0).acos().to_degrees()
}

pub fn regions(body: &LoadedMesh, rest: &[Vec3; COUNT]) -> Regions {
    // Fingers are separate tubes and move without the body: only the body proper counts. A joint
    // sits inside a thick limb, so look from the nearest skin out a hand's width.
    let on_body = |i: usize| body.joints[i].iter().zip(&body.weights[i]).any(|(&b, &w)| w > 0.0 && b < body::BODY);
    let near: Vec<Vec<usize>> = REGIONS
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
    // Interior edges: those two triangles share.
    let mut shared: std::collections::HashMap<(u32, u32), Vec<(u32, u32)>> = std::collections::HashMap::new();
    for t in body.indices.chunks(3) {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            shared.entry((a.min(b), a.max(b))).or_default().push((a, c));
        }
    }
    // The seams that show are on top: above the arm's root and the leg's. Skin tucked into an
    // armpit or a groin folds as it should.
    let folds = near
        .iter()
        .zip(REGIONS)
        .map(|(set, (_, bone, _)): (&Vec<usize>, _)| {
            let floor = rest[bone].y + FOLD_FLOOR[bone_region(bone)];
            let member: std::collections::HashSet<usize> = set.iter().copied().filter(|&i| body.positions[i].y >= floor).collect();
            let mut out = Vec::new();
            for (&(a, b), faces) in &shared {
                let length = body.positions[a as usize].distance(body.positions[b as usize]);
                if faces.len() == 2 && member.contains(&(a as usize)) && member.contains(&(b as usize)) && length > 0.003 {
                    // Orient the pair as `fold_angle` expects: the first face runs a to b.
                    let first = if faces[0].0 == a { faces[0].1 } else { faces[1].1 };
                    let second = if faces[0].0 == a { faces[1].1 } else { faces[0].1 };
                    let mut f = Fold { edge: (a, b), across: (first, second), rest: 0.0 };
                    f.rest = fold_angle(&body.positions, &f);
                    // Slivers have no fold to speak of: both faces must be fair triangles.
                    let area = |c: u32| (body.positions[b as usize] - body.positions[a as usize]).cross(body.positions[c as usize] - body.positions[a as usize]).length() / 2.0;
                    if area(first) > 0.15 * length * length && area(second) > 0.15 * length * length {
                        out.push(f);
                    }
                }
            }
            out
        })
        .collect();
    let chest = (0..body.positions.len())
        .filter(|&i| {
            let p = body.positions[i];
            on_body(i) && p.x.abs() < 0.9 * rest[body::L_UPPER_ARM].x.abs() && p.y > rest[body::CHEST].y - 0.05 && p.y < rest[body::L_UPPER_ARM].y + 0.06
        })
        .collect();
    let crotch = body::crotch_floor(crotch_height(body), rest[body::L_UPPER_LEG].y);
    let floor = (0..body.positions.len()).filter(|&i| on_body(i) && body.positions[i].x.abs() < 0.02 && body.positions[i].y > crotch - 0.005 && body.positions[i].y < crotch + 0.04).collect();
    Regions { near, edges, web, folds, chest, floor, crotch_y: crotch }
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
            // Round the limb's own axis, so a twist that wrings the skin shut shows: the distance
            // of the skin from the bone from this joint to the next, rest against posed.
            let child = child_of(bone);
            let ratio = |i: usize| segment_distance(placed[i], pose.position[bone], pose.position[child]) / segment_distance(body.positions[i], rest[bone], rest[child]).max(1e-4);
            // Ring by ring along the bone: a wrung shoulder is one ring pinched thin, which a
            // count over the whole joint lets through when the skin round it is dense.
            let (a, b) = (rest[bone], rest[child]);
            let length = a.distance(b).max(1e-4);
            let mut rings: std::collections::BTreeMap<i32, Vec<f32>> = std::collections::BTreeMap::new();
            for &i in vertices {
                let along = (body.positions[i] - a).dot(b - a) / length;
                if (0.0..length).contains(&along) {
                    rings.entry((along / RING).floor() as i32).or_default().push(ratio(i));
                }
            }
            let pinched = rings
                .values_mut()
                .filter(|r| r.len() >= RING_VERTICES)
                .map(|r| {
                    r.sort_by(f32::total_cmp);
                    r[r.len() / 2]
                })
                .fold(f32::MAX, f32::min);
            let mut ratios: Vec<f32> = vertices.iter().map(|&i| ratio(i)).collect();
            ratios.sort_by(f32::total_cmp);
            ratios.get(ratios.len() / 20).copied().unwrap_or(1.0).min(pinched)
        })
        .collect();
    // A crease is a line of folded edges, not one sliver turned over: the sixth worst counts.
    let crease = r
        .folds
        .iter()
        .map(|set| {
            let mut changes: Vec<(f32, Vec3)> = set.iter().map(|f| ((fold_angle(&placed, f) - f.rest).abs(), (body.positions[f.edge.0 as usize] + body.positions[f.edge.1 as usize]) * 0.5)).collect();
            changes.sort_by(|a, b| b.0.total_cmp(&a.0));
            let counted = changes.get(CREASE_EDGES - 1).or(changes.last()).copied().unwrap_or((0.0, Vec3::ZERO));
            // The worst fold the edges share along a line at least `CREASE_SPAN` long: the
            // turn of the last edge needed to reach that length, worst first.
            let mut spanned = (0.0, Vec3::ZERO);
            let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
            for &(turn, at) in changes.iter().take(CREASE_EDGES) {
                (low, high) = (low.min(at), high.max(at));
                if (high - low).length() >= CREASE_SPAN {
                    spanned = (turn, changes[0].1);
                    break;
                }
            }
            if spanned.0 > counted.0 { spanned } else { counted }
        })
        .collect();
    // What the arms add to the chest: the skin as placed, against the same skin with the weights
    // of the shoulders, arms and hands taken out.
    let drag = r
        .chest
        .iter()
        .map(|&i| {
            let (mut joints, mut weights) = (body.joints[i], body.weights[i]);
            for k in 0..4 {
                if (body::L_SHOULDER..body::L_UPPER_LEG).contains(&joints[k]) {
                    weights[k] = 0.0;
                }
            }
            let total: f32 = weights.iter().sum();
            if total <= 1e-4 {
                return 0.0;
            }
            weights.iter_mut().for_each(|w| *w /= total);
            joints.iter_mut().zip(&weights).for_each(|(j, w)| *j = if *w > 0.0 { *j } else { 0 });
            placed[i].distance(super::pose::skin_vertex(rest, pose, joints, weights, body.positions[i], body.normals[i]).0)
        })
        .fold(0.0, f32::max);
    let hips = body::HIPS;
    let crotch = r.floor.iter().map(|&i| (pose.rotation[hips].inverse() * (placed[i] - pose.position[hips])).distance(body.positions[i] - rest[hips])).fold(0.0, f32::max);
    // The crotch where the pose has put it, not where it stood at rest.
    let crotch_now = if r.floor.is_empty() { r.crotch_y } else { r.floor.iter().map(|&i| placed[i].y).sum::<f32>() / r.floor.len() as f32 };
    let knees = [body::L_LOWER_LEG, body::R_LOWER_LEG].map(|k| glam::Vec2::new(pose.position[k].x, pose.position[k].y));
    let gap = super::contour::inner_thigh(&placed, &body.indices, crotch_now, knees);
    Frame { gap, crotch, web, stretch, squeeze, stretch_at, squeeze_at, kept, crease, drag }
}

/// The bone a region's joint points at.
fn child_of(bone: usize) -> usize {
    match bone {
        body::L_UPPER_ARM => body::L_LOWER_ARM,
        body::R_UPPER_ARM => body::R_LOWER_ARM,
        body::L_UPPER_LEG => body::L_LOWER_LEG,
        body::R_UPPER_LEG => body::R_LOWER_LEG,
        body::L_LOWER_LEG => body::L_FOOT,
        body::R_LOWER_LEG => body::R_FOOT,
        _ => body::HEAD,
    }
}

fn segment_distance(p: Vec3, a: Vec3, b: Vec3) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-9)).clamp(0.0, 1.0);
    p.distance(a + along * t)
}

/// The bone whose joint is nearest `p`, and where `p` is, for messages.
/// The joint nearest a point, by name.
fn nearest_joint(rest: &[Vec3; COUNT], p: Vec3) -> &'static str {
    let i = (0..COUNT).min_by(|&a, &b| rest[a].distance(p).total_cmp(&rest[b].distance(p))).unwrap();
    NAMES[i].trim_start_matches("J_Bip_")
}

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
    let mut worst_crease = vec![(0.0f32, 0usize, Vec3::ZERO); REGIONS.len()];
    let mut worst_drag = (0.0f32, 0usize);
    let mut per_frame = Vec::new();
    let mut worst_crotch = (0.0f32, 0usize);
    // Corners in the thigh gap's outline, the sharpest turn, its frame and where.
    let mut worst_gap = (0usize, 0.0f32, 0usize, glam::Vec2::ZERO);
    let mut gap: Option<(usize, usize, f32, usize)> = None;
    for frame in 0..clip.rotations.len() {
        let pose = forward(&rest, clip, frame);
        let m = measure(body, &rest, &pose, &regions);
        web = web.max(m.web);
        for (slot, c) in worst_crease.iter_mut().zip(&m.crease) {
            if c.0 > slot.0 {
                *slot = (c.0, frame, c.1);
            }
        }
        per_frame.push(json!({ "f": frame, "crease": m.crease.iter().map(|c| c.0.round()).collect::<Vec<_>>(), "kept": m.kept.iter().map(|c| (c * 100.0).round() / 100.0).collect::<Vec<_>>(), "drag_mm": (m.drag * 1000.0).round(), "gap_corners": m.gap.as_ref().map(|g| g.corners) }));
        if let Some(g) = &m.gap {
            if (g.corners, g.turn) > (worst_gap.0, worst_gap.1) {
                worst_gap = (g.corners, g.turn, frame, g.at);
            }
        }
        if m.crotch > worst_crotch.0 {
            worst_crotch = (m.crotch, frame);
        }
        if m.drag > worst_drag.0 {
            worst_drag = (m.drag, frame);
        }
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
    // Shoulders and hips, the first four regions: knees and the neck fold by design.
    for (&(label, _, _), c) in REGIONS.iter().zip(&worst_crease).take(4) {
        if c.0 > CREASE_MAX {
            issues.push(error("collapse", format!("`{name}` frame {}: skin at the {label} folds over itself, an edge turning {:.0} degrees from its rest fold ({}); the weights hand the skin from one bone to another too abruptly", c.1, c.0, near_bone(&rest, c.2))));
        }
    }
    if worst_drag.0 > TRUNK_DRAG_MAX {
        issues.push(error("collapse", format!("`{name}` frame {}: the arms drag the skin of the chest {:.0} mm from where the trunk puts it; the arm weights reach too far in", worst_drag.1, worst_drag.0 * 1000.0)));
    }
    if worst_gap.0 > GAP_CORNERS_MAX {
        issues.push(error("crotch_contour", format!("`{name}` frame {}: the gap between the thighs seen from the front has {} corners (sharpest {:.0} degrees at x {:.2} m, y {:.2} m); the inner thighs should meet in one clean V or arch, not a step or a kink", worst_gap.2, worst_gap.0, worst_gap.1, worst_gap.3.x, worst_gap.3.y)));
    }
    if !clip.check.is_empty() && wrist.0 > WRIST_TOLERANCE {
        issues.push(error("fk_mismatch", format!("`{name}` frame {}: the right wrist is {:.1} mm from where the clip puts it; the file's rest pose is not the one the clip was made for", wrist.1, wrist.0 * 1000.0)));
    }
    if let Some((outside, of, far, frame)) = gap {
        issues.push(error("neck_gap", format!("`{name}` frame {frame}: {outside} of {of} vertices on top of the neck leave the head, up to {:.1} mm", far * 1000.0)));
    }
    let (clashes, clash_table) = clash(l, &rest, clip);
    issues.extend(clashes);
    // Skin through clothing as the clip poses it: the frame with the largest patch.
    let mut showing: (Option<Issue>, Value, u64) = (None, json!(null), 0);
    let frames = clip.rotations.len();
    for frame in (0..frames).step_by(4).chain([frames - 1]) {
        let (issue, measure) = skin_showing(l, &rest, &forward(&rest, clip, frame), &format!("`{name}` frame {frame}"));
        let patch = measure["patch"].as_u64().unwrap_or(0);
        if showing.1.is_null() || patch > showing.2 {
            let mut measure = measure;
            measure["frame"] = json!(frame);
            showing = (issue, measure, patch);
        }
    }
    issues.extend(showing.0);
    let measures = json!({
        "frames": clip.rotations.len(),
        "part_clash": clash_table,
        "skin_showing_posed": showing.1,
        "edge_stretch_max": { "ratio": worst_stretch.0, "frame": worst_stretch.1, "at": near_bone(&rest, stretch_at) },
        "edge_squeeze_min": { "ratio": worst_squeeze.0, "frame": worst_squeeze.1, "at": near_bone(&rest, squeeze_at) },
        "skin_kept_near_joint": REGIONS.iter().zip(&worst_kept).map(|(r, k)| json!({ "region": r.0, "share": k.0, "frame": k.1 })).collect::<Vec<_>>(),
        "crease_deg": REGIONS.iter().zip(&worst_crease).map(|(r, c)| json!({ "region": r.0, "degrees": c.0, "frame": c.1, "at": near_bone(&rest, c.2) })).collect::<Vec<_>>(),
        "chest_drag_mm": { "mm": worst_drag.0 * 1000.0, "frame": worst_drag.1 },
        "thigh_gap": { "corners": worst_gap.0, "sharpest_deg": worst_gap.1, "frame": worst_gap.2 },
        "crotch_shift_mm_reported": { "mm": worst_crotch.0 * 1000.0, "frame": worst_crotch.1 },
        "per_frame": per_frame,
        "crotch_web_stretch_max": web,
        "right_wrist_error_mm": wrist.0 * 1000.0,
    });
    Posed { issues, measures }
}
