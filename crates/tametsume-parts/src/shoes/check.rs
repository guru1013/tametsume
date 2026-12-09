//! The judgement of a pair of shoes: it works on the finished pieces, not on how they were made.

use super::rig::{Pose, Rig, Weights};
use crate::{Issue, Piece, Wearer};
use glam::{Vec3, vec3};
use serde_json::{Value, json};
use std::collections::HashMap;
use tametsume_character::mesh::{Image, Material, Mesh as Surface, Model, Part as Kind, Primitive};
use tametsume_character::render::{Renderer, View};

/// Every code this harness can report, for the guide and its test.
pub const CODES: [&str; 13] = ["foot_through", "ankle_cut", "toes_cut", "sole_floor", "not_mirrored", "too_small", "too_large", "unreadable", "steep_foot", "toe_split", "heel_post", "heel_hollow", "flat_instep"];

/// One side's mesh in the left foot's frame.
pub struct Side {
    pub name: String,
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub weights: Vec<Weights>,
    /// Soles are not asked to keep out of the way of the foot.
    pub is_sole: bool,
}

fn is_sole(name: &str) -> bool {
    ["sole", "outsole", "heel", "teeth"].iter().any(|s| name.ends_with(s))
}

/// The pieces of one side, mirrored to the left if they are the right's.
pub fn sides(pieces: &[Piece], right: bool) -> Vec<Side> {
    let prefix = if right { "right_" } else { "left_" };
    pieces
        .iter()
        .filter(|p| p.name.starts_with(prefix))
        .map(|p| {
            let flip = |v: Vec3| if right { vec3(-v.x, v.y, v.z) } else { v };
            let n = p.positions.len();
            let bone = |b: u8| if right { b - 4 } else { b };
            Side {
                name: p.name.clone(),
                positions: p.positions.iter().map(|&v| flip(v)).collect(),
                indices: if right { p.indices.chunks(3).flat_map(|t| [t[0], t[2], t[1]]).collect() } else { p.indices.clone() },
                weights: (0..n).map(|i| p.weights.get(i).map_or([(bone(p.bone as u8), 1.0), (0, 0.0), (0, 0.0), (0, 0.0)], |w| w.map(|(b, x)| (if x > 0.0 { bone(b) } else { 0 }, x)))).collect(),
                is_sole: is_sole(&p.name),
            }
        })
        .collect()
}

fn issue(level: &'static str, code: &'static str, message: String) -> Issue {
    Issue { level, code, message }
}

// ---- rays against the shoe, on a grid ------------------------------------------------------

struct Triangles {
    a: Vec<[Vec3; 3]>,
    grid: HashMap<(i32, i32, i32), Vec<u32>>,
}

const CELL: f32 = 0.012;

fn cell(p: Vec3) -> (i32, i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32, (p.z / CELL).floor() as i32)
}

impl Triangles {
    fn new(a: Vec<[Vec3; 3]>) -> Triangles {
        let mut grid: HashMap<(i32, i32, i32), Vec<u32>> = HashMap::new();
        for (i, t) in a.iter().enumerate() {
            let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let (l, h) = (cell(low), cell(high));
            for x in l.0..=h.0 {
                for y in l.1..=h.1 {
                    for z in l.2..=h.2 {
                        grid.entry((x, y, z)).or_default().push(i as u32);
                    }
                }
            }
        }
        Triangles { a, grid }
    }

    /// The nearest triangle along the ray that faces `facing` (dot above 0.3), and how far.
    fn hit(&self, from: Vec3, way: Vec3, far: f32, facing: Vec3) -> Option<f32> {
        let mut best: Option<f32> = None;
        let mut seen: Vec<u32> = Vec::new();
        let steps = (far / (CELL * 0.5)).ceil() as usize;
        for s in 0..=steps {
            let p = from + way * (s as f32 * CELL * 0.5).min(far);
            let Some(list) = self.grid.get(&cell(p)) else { continue };
            for &i in list {
                if seen.contains(&i) {
                    continue;
                }
                seen.push(i);
                let [a, b, c] = self.a[i as usize];
                let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
                if normal.dot(facing) < 0.3 {
                    continue;
                }
                // Moller-Trumbore.
                let (e1, e2) = (b - a, c - a);
                let q = way.cross(e2);
                let det = e1.dot(q);
                if det.abs() < 1e-12 {
                    continue;
                }
                let inv = 1.0 / det;
                let t = from - a;
                let u = t.dot(q) * inv;
                if !(0.0..=1.0).contains(&u) {
                    continue;
                }
                let r = t.cross(e1);
                let v = way.dot(r) * inv;
                if v < 0.0 || u + v > 1.0 {
                    continue;
                }
                let dist = e2.dot(r) * inv;
                if dist >= 0.0 && dist <= far && best.is_none_or(|b| dist < b) {
                    best = Some(dist);
                }
            }
        }
        best
    }
}

/// The skin of the left leg and foot as little faces.
pub struct Skin {
    pub centres: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub faces: Vec<[Vec3; 3]>,
}

impl Skin {
    pub fn new(wearer: &Wearer, rig: &Rig, up_to: f32) -> Skin {
        let faces = match &wearer.cage {
            Some(skin) => skin.left_leg.clone(),
            None => tametsume_character::figure::Mannequin::leg(wearer.preset, &wearer.points).mesh(0.0065).0,
        };
        let mut out = Skin { centres: Vec::new(), normals: Vec::new(), faces: Vec::new() };
        for (p, n) in faces {
            let c = (p[0] + p[1] + p[2]) / 3.0;
            if c.y < up_to + 0.03 && c.y > -0.001 && c.z > rig.ball.z - 0.2 {
                out.centres.push(c);
                out.normals.push((n[0] + n[1] + n[2]).normalize_or(Vec3::Y));
                out.faces.push(p);
            }
        }
        out
    }
}

fn move_normal(m: glam::Mat3, n: Vec3) -> Vec3 {
    (m.inverse().transpose() * n).normalize_or(n)
}

/// How far a pose cuts the skin through the shoe: the deepest and the number of places.
fn cuts(skin: &Skin, shoe: &[Side], rig: &Rig, pose: Pose, toes_only: bool, split: Option<Split>) -> (f32, usize, Vec3) {
    let mut tris = Vec::new();
    for s in shoe.iter().filter(|s| !s.is_sole) {
        let posed: Vec<Vec3> = s.positions.iter().zip(&s.weights).map(|(&p, w)| rig.posed(p, w, pose)).collect();
        for t in s.indices.chunks(3) {
            tris.push([posed[t[0] as usize], posed[t[1] as usize], posed[t[2] as usize]]);
        }
    }
    let tris = Triangles::new(tris);
    let (mut deepest, mut count, mut at) = (0.0f32, 0usize, Vec3::ZERO);
    for (c, n) in skin.centres.iter().zip(&skin.normals) {
        if in_notch(split, *c) {
            continue;
        }
        let w = rig.skin(*c);
        if toes_only && w[2].1 < 0.02 {
            continue;
        }
        let (m, t) = rig.movement(&w, pose);
        let (p, n) = (m * *c + t, move_normal(m, *n));
        if tris.hit(p + n * 0.0004, n, 0.05, n).is_some() {
            continue;
        }
        if let Some(d) = tris.hit(p - n * 0.0004, -n, 0.014, n) {
            if d > 0.0025 {
                count += 1;
                if d > deepest {
                    deepest = d;
                    at = p;
                }
            }
        }
    }
    (deepest, count, at)
}

struct Shape {
    /// How far the back of the shoe retreats above its bulge, at the Achilles.
    hollow: f32,
    standoff: f32,
    slotted: bool,
    corner: f32,
    /// Where the bulge is, above the sole's bottom.
    bulge_y: f32,
    /// The height of the top at the middle of the foot over the foot's length.
    instep_ratio: f32,
    /// How far the top line at the middle of the foot rises over the straight line between
    /// the ball and the front of the ankle.
    dome: f32,
    /// Whether the shoe covers the top of the foot at the middle (a pump or loafer opens it).
    covered: bool,
    skin_ratio: f32,
    /// How far in front of the ankle the top line is highest.
    peak_ahead: f32,
}

/// The silhouette of a closed shoe from the side. None for sandals and geta.
fn profile(left: &[Side], rig: &Rig, skin: &Skin) -> Option<Shape> {
    let k = rig.scale;
    let skipped = ["strap", "buckle", "laces", "trim", "rim", "seam", "plate", "cuff", "thong"];
    let upper: Vec<&Side> = left.iter().filter(|s| !s.is_sole && !skipped.iter().any(|w| s.name.contains(w))).collect();
    if !upper.iter().any(|s| s.name.ends_with("_upper")) {
        return None;
    }
    // Heights are above the foot's own sole, which lies on y = 0 in the bind pose.
    let floor = 0.0f32;
    let toe = skin.faces.iter().flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MAX, f32::min);
    let back = skin.faces.iter().filter(|f| f[0].y < 0.07).flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MIN, f32::max);
    let length = back - toe;
    let tris = Triangles::new(
        upper.iter().flat_map(|s| s.indices.chunks(3).map(move |t| [t[0], t[1], t[2]].map(|i| s.positions[i as usize]))).collect(),
    );
    // Along the middle of the foot, from behind and from above.
    let mid = rig.ankle.x;
    let behind = |y: f32| tris.hit(vec3(mid, y, 0.4), -Vec3::Z, 0.8, Vec3::Z).map(|d| 0.4 - d);
    let above = |z: f32| tris.hit(vec3(mid, 0.3, z), -Vec3::Y, 0.6, Vec3::Y).map(|d| 0.3 - d);
    // The back: the rearmost point at each height, from the sole up to the top of the heel.
    let ceiling = upper.iter().flat_map(|s| s.positions.iter().map(|p| p.y)).fold(f32::MIN, f32::max).min(rig.ankle.y + 0.07 * k);
    let mut rows = Vec::new();
    let mut y = floor + 0.012 * k;
    while y < ceiling {
        if let Some(z) = behind(y) {
            // The edge of the collar ends the back: past a jump the ray is on something else.
            if rows.last().is_some_and(|r: &(f32, f32)| (r.1 - z).abs() > 0.012 * k) {
                break;
            }
            rows.push((y, z));
        }
        y += 0.003 * k;
    }
    if std::env::var("DBGROWS").is_ok() {
        let skinz: Vec<String> = rows.iter().map(|r| { let z = skin.faces.iter().filter(|f| (f[0].y - r.0).abs() < 0.002 && (f[0].x - mid).abs() < 0.02).flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MIN, f32::max); format!("{:.0}:{:.1}/{:.1}", r.0 * 1000.0, r.1 * 1000.0, z * 1000.0) }).collect();
        eprintln!("ROWS {}", skinz.join(" "));
    }
    let (bulge_y, bulge) = rows.iter().filter(|r| r.0 <= rig.ankle.y).cloned().fold((0.0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
    let hollow = rows.iter().filter(|r| r.0 > bulge_y).map(|r| bulge - r.1).fold(0.0f32, f32::max);
    // How far the shoe's back stands off the Achilles of the leg it holds, from the ankle up.
    let skin_tris = Triangles::new(skin.faces.clone());
    let seen: Vec<Option<f32>> = rows
        .iter()
        .filter(|r| r.0 >= 0.055 * k)
        .map(|r| skin_tris.hit(vec3(mid, r.0, 0.4), -Vec3::Z, 0.8, Vec3::Z).map(|d| r.1 - (0.4 - d)))
        .collect();
    let standoff = seen.iter().flatten().cloned().fold(f32::MIN, f32::max);
    // A body with a slot through its ankle (a robot's) has no Achilles to follow there.
    let slotted = seen.iter().any(|s| s.is_none());
    // A corner is a bend sharper than the profile of a leg and heel ever has: how far a row
    // departs from the line through its neighbours, over the rows below the top edge.
    let corner = if rows.len() > 6 {
        let n = rows.len() - 2;
        (1..n).map(|i| (rows[i - 1].1 - 2.0 * rows[i].1 + rows[i + 1].1).abs()).fold(0.0f32, f32::max)
    } else {
        0.0
    };
    // The top line along the foot.
    let top_at = |frac: f32| {
        let cap = rig.ankle.y + 0.04 * k;
        above(toe + frac * length).filter(|&h| h < cap).unwrap_or(f32::MIN)
    };
    let (t1, t2, t3) = (top_at(0.28), top_at(0.40), top_at(0.52));
    let mut peak = (f32::MIN, 0.0f32);
    for i in 0..=40 {
        let frac = 0.25 + 0.5 * i as f32 / 40.0;
        let h = top_at(frac);
        if h > peak.0 {
            peak = (h, frac);
        }
    }
    let skin_top = {
        let z = toe + 0.5 * length;
        let cap = rig.ankle.y + 0.04 * k;
        skin.faces.iter().filter(|f| (f[0].z - z).abs() < 0.003 && (f[0].x - mid).abs() < 0.02).flat_map(|f| f.iter().map(|p| p.y)).filter(|&y| y < cap).fold(f32::MIN, f32::max)
    };
    let ankle_frac = (rig.ankle.z - toe) / length;
    Some(Shape {
        hollow,
        standoff,
        slotted,
        corner,
        bulge_y: bulge_y - floor,
        instep_ratio: (top_at(0.5) - floor) / length,
        dome: if [t1, t2, t3].contains(&f32::MIN) || t3 - t1 < 0.004 * k { f32::NAN } else { (t2 - t1) / (t3 - t1) },
        // A shoe open over the instep (a pump) stops well below the skin's top there; a closed
        // one lies on it, if only just when its instep is flat.
        covered: top_at(0.5) > skin_top - 0.002 * k,
        skin_ratio: (skin_top - floor) / length,
        peak_ahead: (ankle_frac - peak.1) * length,
    })
}

/// The leg's own back line (the Achilles) and the foot's length, front to back, for drawing
/// the limits the profile checks hold the shoe to.
pub fn reference_lines(rig: &Rig, skin: &Skin) -> (Vec<(f32, f32)>, f32, f32) {
    let tris = Triangles::new(skin.faces.clone());
    let back: Vec<(f32, f32)> = (0..70)
        .filter_map(|i| {
            let y = 0.004 + i as f32 * 0.002;
            tris.hit(vec3(rig.ankle.x, y, 0.4), -Vec3::Z, 0.8, Vec3::Z).map(|d| (y, 0.4 - d))
        })
        .collect();
    let toe = skin.faces.iter().flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MAX, f32::min);
    let rear = skin.faces.iter().filter(|f| f[0].y < 0.07).flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MIN, f32::max);
    (back, toe, rear)
}

// ---- the checks ----------------------------------------------------------------------------

pub struct Findings {
    pub issues: Vec<Issue>,
    pub metrics: Value,
}

/// Judge the pieces of a pair. `pose` is what the shoes were made for.
/// Where a tabi's split lies in the bind pose: across, half width at the tip, and how far back.
pub type Split = (f32, f32, f32);

/// Inside the cut of a tabi's split, where the shoe is meant to be missing and the whole foot shows.
fn in_notch(split: Option<Split>, p: Vec3) -> bool {
    split.is_some_and(|(x, half, back)| (p.x - x).abs() < half + 0.004 && p.z < back + 0.003)
}

pub fn judge(pieces: &[Piece], wearer: &Wearer, pose: Pose, skin: &Skin, split: Option<Split>) -> Findings {
    let rig = Rig::new(wearer);
    let k = rig.scale;
    let mut issues = Vec::new();
    let mut metrics = json!({});
    let left = sides(pieces, false);
    let right = sides(pieces, true);

    // Left and right are one shoe and its mirror.
    let mut fault = None;
    if left.len() != right.len() {
        fault = Some(format!("{} pieces on the left and {} on the right", left.len(), right.len()));
    }
    let mut drift = 0.0f32;
    for (l, r) in left.iter().zip(&right) {
        if l.name.strip_prefix("left_") != r.name.strip_prefix("right_") || l.positions.len() != r.positions.len() || l.indices.len() != r.indices.len() {
            fault = Some(format!("`{}` and `{}` differ in make", l.name, r.name));
            break;
        }
        for i in 0..l.positions.len() {
            drift = drift.max(l.positions[i].distance(r.positions[i]));
            let (a, b) = (&l.weights[i], &r.weights[i]);
            if a.iter().zip(b).any(|(x, y)| x.0 != y.0 && x.1 > 0.0 || (x.1 - y.1).abs() > 0.01) {
                fault = Some(format!("`{}`: vertex {i} is skinned to other bones than its mirror", l.name));
            }
        }
    }
    if fault.is_none() && drift > 0.0003 {
        fault = Some(format!("`left` and `right` differ by {:.1} mm at the worst vertex", drift * 1000.0));
    }
    if let Some(f) = fault {
        issues.push(issue("error", "not_mirrored", format!("{f}. The right shoe must be the left one mirrored in x, with its triangles turned and its bones swapped sides")));
    }
    metrics["mirror_error_mm"] = json!(r3(drift * 1000.0));

    for (side, shoe) in [("left", &left), ("right", &right)] {
        // Anything of the shoe inside the skin.
        let mut worst = (0.0f32, String::new(), Vec3::ZERO);
        let mut inside = 0;
        for s in shoe.iter() {
            let (to_world, base) = if side == "right" { (vec3(-1.0, 1.0, 1.0), true) } else { (Vec3::ONE, false) };
            let _ = base;
            // Corners are allowed a little more, for the sag of a flat face between vertices.
            let mut test = |p: Vec3, slack: f32| {
                let q = p * to_world;
                let depth = -wearer.distance(q);
                if depth > 0.0015 + slack {
                    inside += 1;
                    if depth > worst.0 {
                        worst = (depth, s.name.clone(), q);
                    }
                }
            };
            for p in &s.positions {
                if !in_notch(split, *p) {
                    test(*p, 0.0);
                }
            }
            for t in s.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| s.positions[i as usize]);
                for (m, q) in [((a + b + c) / 3.0, (a + b + c) / 3.0), ((a + b) / 2.0, (a + b) / 2.0)] {
                    if !in_notch(split, q) {
                        test(m, 0.001);
                    }
                }
            }
        }
        if inside > 0 {
            issues.push(issue("error", "foot_through", format!(
                "{side}: {inside} places of the shoe lie inside the skin, the worst {:.1} mm deep in `{}` near ({:.3}, {:.3}, {:.3}). Enlarge `width` or `toe_depth`, or `shaft_ease`; a strap or plate must lie on the skin, not in it",
                worst.0 * 1000.0, worst.1, worst.2.x, worst.2.y, worst.2.z)));
        }
        metrics[format!("{side}_inside_count")] = json!(inside);
    }

    // Bending the ankle and the ball, shoe and skin each by their own weights.
    let (mut worst_ankle, mut worst_toes) = ((0.0f32, 0usize, Vec3::ZERO), (0.0f32, 0usize, Vec3::ZERO));
    let worn = Pose { rise: 0.0, ..pose };
    let tries = [
        (Pose { foot: 0.0, toes: 0.0, rise: 0.0 }, false),
        (Pose { foot: 0.33, toes: 0.0, rise: 0.0 }, false),
        (Pose { foot: -0.55, toes: 0.0, rise: 0.0 }, false),
        (worn, false),
        (Pose { foot: 0.0, toes: 0.6, rise: 0.0 }, true),
    ];
    for (p, toes) in tries {
        let r = cuts(skin, &left, &rig, p, toes, split);
        let slot = if toes { &mut worst_toes } else { &mut worst_ankle };
        if r.0 > slot.0 {
            *slot = r;
        }
    }
    if worst_ankle.0 > 0.0 {
        let static_cut = cuts(skin, &left, &rig, Pose::default(), false, split).1 > 0;
        let code = if static_cut { "foot_through" } else { "ankle_cut" };
        issues.push(issue("error", code, format!(
            "when the ankle bends (to 19 degrees up or 31 down) the skin cuts {:.1} mm through the shoe in {} places, near ({:.3}, {:.3}, {:.3}). A shaft that follows the foot must follow the shin above the ankle: give more `shaft_ease`, a lower `shaft`, or keep the shoe weighted as the leg is",
            worst_ankle.0 * 1000.0, worst_ankle.1, worst_ankle.2.x, worst_ankle.2.y, worst_ankle.2.z)));
    }
    if worst_toes.0 > 0.0 {
        issues.push(issue("error", "toes_cut", format!(
            "when the toes bend 34 degrees at the ball the foot cuts {:.1} mm through the shoe in {} places, near ({:.3}, {:.3}, {:.3}). Give the forefoot more `toe_depth` or `toe_room`, or soften the sole",
            worst_toes.0 * 1000.0, worst_toes.1, worst_toes.2.x, worst_toes.2.y, worst_toes.2.z)));
    }
    metrics["ankle_cut_mm"] = json!(r3(worst_ankle.0 * 1000.0));
    metrics["toes_cut_mm"] = json!(r3(worst_toes.0 * 1000.0));

    // Standing in the stance the shoes ask for.
    for (side, shoe) in [("left", &left), ("right", &right)] {
        let mut low = f32::MAX;
        let mut touch: Vec<Vec3> = Vec::new();
        for s in shoe.iter() {
            for (p, w) in s.positions.iter().zip(&s.weights) {
                let q = rig.posed(*p, w, pose);
                low = low.min(q.y);
                if q.y < 0.0015 {
                    touch.push(q);
                }
            }
        }
        let extent = |from: f32, to: f32| {
            let xs: Vec<f32> = touch.iter().filter(|p| p.z >= from && p.z <= to).map(|p| p.x).collect();
            if xs.is_empty() { 0.0 } else { xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min) }
        };
        let (fore, heel) = (extent(rig.ball.z - 0.04 * k, rig.ball.z + 0.02 * k), extent(0.0, 0.2));
        let shoe_width = {
            let xs: Vec<f32> = shoe.iter().flat_map(|s| s.positions.iter().map(|p| p.x)).collect();
            xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
        };
        metrics[format!("{side}_lowest_mm")] = json!(r3(low * 1000.0));
        metrics[format!("{side}_contact_mm")] = json!([r3(fore * 1000.0), r3(heel * 1000.0)]);
        let say = if low < -0.0015 {
            Some(format!("the sole sinks {:.1} mm below the floor", -low * 1000.0))
        } else if low > 0.0015 {
            Some(format!("the sole floats {:.1} mm above the floor", low * 1000.0))
        } else if fore < 0.5 * shoe_width * 0.55 {
            Some(format!("under the ball only {:.0} mm of sole touches the floor (the shoe is {:.0} mm wide): the sole is not flat across", fore * 1000.0, shoe_width * 1000.0))
        } else if heel < 0.007 * k {
            Some(format!("under the heel only {:.0} mm touches the floor: the heel does not stand", heel * 1000.0))
        } else {
            None
        };
        if let Some(say) = say {
            issues.push(issue("error", "sole_floor", format!(
                "{side}: {say}, with the foot pitched {:.1} degrees and the figure lifted {:.1} mm. Check `sole` against `heel`, and that `meta.pose` is applied",
                -pose.foot.to_degrees(), pose.rise * 1000.0)));
        }
    }

    // A heel post stands under the back of the heel, not under the arch.
    for s in left.iter().filter(|s| s.name.ends_with("_heel")) {
        let posed: Vec<Vec3> = s.positions.iter().zip(&s.weights).map(|(&p, w)| rig.posed(p, w, pose)).collect();
        let (top, bottom) = (posed.iter().map(|p| p.y).fold(f32::MIN, f32::max), posed.iter().map(|p| p.y).fold(f32::MAX, f32::min));
        let back = posed.iter().map(|p| p.z).fold(f32::MIN, f32::max);
        let mean = |keep: &dyn Fn(f32) -> bool| {
            let zs: Vec<f32> = posed.iter().filter(|p| keep(p.y)).map(|p| p.z).collect();
            zs.iter().sum::<f32>() / zs.len().max(1) as f32
        };
        let rake = mean(&|y| y > top - 0.004 * k) - mean(&|y| y < bottom + 0.004 * k);
        let counter = left
            .iter()
            .filter(|u| !u.is_sole)
            .flat_map(|u| u.positions.iter().zip(&u.weights).map(|(&p, w)| rig.posed(p, w, pose)))
            .filter(|p| p.y > top - 0.012 * k && p.y < top + 0.04 * k)
            .map(|p| p.z)
            .fold(f32::MIN, f32::max);
        metrics["heel_post_back_mm"] = json!(r3((back - counter) * 1000.0));
        metrics["heel_post_rake_mm"] = json!(r3(rake * 1000.0));
        if back < counter - 0.010 * k || back > counter + 0.006 * k {
            issues.push(issue("error", "heel_post", format!(
                "the heel post's back face lies {:.0} mm {} the back of the counter: it must stand under the back of the heel, in line with the counter (10 mm in at most, 6 mm out). Move the post back with the heel, not under the arch",
                (back - counter).abs() * 1000.0, if back < counter { "in front of" } else { "behind" })));
        } else if rake > 0.008 * k {
            issues.push(issue("error", "heel_post", format!(
                "the heel post leans forward {:.0} mm from top to bottom (8 mm at most): it must stand nearly upright under the back of the heel", rake * 1000.0)));
        }
    }

    // A tabi's split must be cut through the shoe, not drawn on it.
    if let Some((sx, half, back_z)) = split {
        let uppers: Vec<[Vec3; 3]> = left
            .iter()
            .filter(|s| !s.is_sole)
            .flat_map(|s| s.indices.chunks(3).map(move |t| [t[0], t[1], t[2]].map(|i| s.positions[i as usize])))
            .collect();
        let tris = Triangles::new(uppers);
        let toe = back_z - 0.032 * k;
        let height = |x: f32, z: f32| tris.hit(vec3(x, 0.3, z), -Vec3::Y, 0.4, Vec3::Y).map(|d| 0.3 - d);
        let front = tris.a.iter().flat_map(|t| t.iter().map(|p| p.z)).fold(f32::MAX, f32::min);
        let (mut least, mut judged, mut width) = (f32::MAX, 0, f32::MAX);
        for (n, ahead) in [0.008f32, 0.016].into_iter().enumerate() {
            let z = front + ahead * k;
            // Where the V should be at this depth, then the lobes just outside it.
            let open = half * ((back_z - z) / (back_z - front + 0.004 * k)).clamp(0.0, 1.0);
            let lobe = [-1.0f32, 1.0].iter().flat_map(|s| [0.004f32, 0.007].map(|o| s * (open + o * k))).filter_map(|o| height(sx + o, z)).fold(f32::MIN, f32::max);
            if lobe == f32::MIN {
                continue;
            }
            let mid = height(sx, z).unwrap_or(0.0);
            least = least.min(lobe - mid);
            judged += 1;
            if n == 0 {
                // How wide the way in is at the tip: the first material either side.
                let edge = |s: f32| (0..=24).map(|i| i as f32 * 0.001).find(|&o| height(sx + s * o, z).is_some()).unwrap_or(0.024);
                width = edge(-1.0) + edge(1.0);
            }
        }
        // Seen from the front, at the heights of the toe, the way in at the tip must run well
        // back: material across the tip in front of the cut closes it into a window.
        let mut shallow = f32::MAX;
        for y in [0.006f32, 0.012, 0.018] {
            let from = vec3(sx, y * k, toe - 0.05);
            if let Some(d) = tris.hit(from, Vec3::Z, 0.2, -Vec3::Z) {
                shallow = shallow.min(from.z + d);
            }
        }
        let closed = shallow < back_z - 0.010 * k;
        metrics["toe_split_depth_mm"] = json!(r3(if shallow == f32::MAX { 0.0 } else { (shallow - toe) * 1000.0 }));
        if closed {
            issues.push(issue("error", "toe_split", format!(
                "the toe is closed across the tip: material {:.0} mm from the tip stands in front of the cut, so the split is a window, like a hole in a sock. The gap must be open at the front edge and narrow back to the joint about 32 mm from the tip",
                (shallow - toe) * 1000.0)));
        }
        metrics["toe_split_tip_gap_mm"] = json!(r3(if width == f32::MAX { 0.0 } else { width * 1000.0 }));
        if judged > 0 && width < 0.005 * k {
            issues.push(issue("error", "toe_split", format!(
                "the gap at the tip of the toe is only {:.1} mm wide at the close-up size (5 mm needed): the big-toe lobe and the others must stand apart at the front edge",
                width * 1000.0)));
        }
        metrics["toe_split_dip_mm"] = json!(r3(if judged > 0 { least * 1000.0 } else { 0.0 }));
        if judged == 0 || least < 0.006 * k {
            issues.push(issue("error", "toe_split", format!(
                "the gap between the big toe and the others is only {:.1} mm deep from above at the close-up size (6 mm needed): a tabi's split must be cut through the shoe, not drawn on it. Keep the notch at the tip of the toe section",
                if judged > 0 { least * 1000.0 } else { 0.0 })));
        }
    }

    // The profile: the back of the ankle and the dome of the instep, seen from the side.
    let shape = profile(&left, &rig, skin);
    if let Some(sh) = &shape {
        metrics["standoff_mm"] = json!(r3(sh.standoff * 1000.0));
        metrics["corner_mm"] = json!(r3(sh.corner * 1000.0));
        metrics["hollow_mm"] = json!(r3(sh.hollow * 1000.0));
        metrics["bulge_height_mm"] = json!(r3(sh.bulge_y * 1000.0));
        metrics["instep_ratio"] = json!(r3(sh.instep_ratio));
        metrics["covered"] = json!(sh.covered);
        metrics["skin_ratio"] = json!(r3(sh.skin_ratio));
        metrics["dome_share"] = json!(r3(sh.dome));
        metrics["dome_peak_ahead_of_ankle_mm"] = json!(r3(sh.peak_ahead * 1000.0));
        if sh.hollow < 0.003 * k || sh.corner > 0.004 * k || sh.standoff > if sh.slotted { 0.024 } else { 0.013 } * k {
            issues.push(issue("error", "heel_hollow", format!(
                "seen from the side the back of the shoe retreats only {:.0} mm above the heel and has a bend of {:.1} mm between rows, standing {:.0} mm off the Achilles of the leg (at least 3 mm of hollow behind the ankle, at most 4 mm of bend and 13 mm of stand-off): the back is a wall that does not follow the leg into the heel. Give the heel a rounded bulge below the ankle and let the back curve in over it",
                sh.hollow * 1000.0, sh.corner * 1000.0, sh.standoff * 1000.0)));
        }
        // Real feet: the height of the instep at half the foot's length is about a quarter to
        // three tenths of its length (anthropometric surveys of adult feet, recalled from
        // memory, not re-read here); a shoe holds it with ease, a tabi hugs it.
        // The window is scaled to the foot the shoe holds: a shoe's instep stands 1.5 to 1.94
        // times the skin's own (1.34 for a tabi, which hugs it), the ratio the window had on
        // the body it was first drawn on (skin 0.216 of the length, 0.325 to 0.42 for shoes).
        let (least, most) = (if split.is_some() { 1.34 } else { 1.5 } * sh.skin_ratio, 1.94 * sh.skin_ratio);
        if sh.covered {
            let flat_top = sh.dome.is_finite() && sh.dome < 0.50;
            if sh.instep_ratio < least || sh.instep_ratio > most || flat_top {
                issues.push(issue("error", "flat_instep", format!(
                    "the instep is {:.2} of the foot's length high at the middle of the foot (between {least:.3} and {most:.3} wanted) and only {:.0} percent of the rise from the toe joints to the ankle is made by the middle of the way (a dome makes 50 or more, a ramp that steepens toward the ankle less): the top is a flat ramp. Raise `toe_depth` or lift the instep dome",
                    sh.instep_ratio, sh.dome * 100.0)));
            }
        }
    }

    // Size against the foot.
    let (foot_len, foot_wide) = {
        let toe = skin.faces.iter().flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MAX, f32::min);
        let back = skin.faces.iter().filter(|f| f[0].y < 0.07).flat_map(|f| f.iter().map(|p| p.z)).fold(f32::MIN, f32::max);
        let wide = {
            let xs: Vec<f32> = skin.faces.iter().filter(|f| f[0].y < 0.07 && f[0].z < 0.0).flat_map(|f| f.iter().map(|p| p.x)).collect();
            xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
        };
        (back - toe, wide)
    };
    // A shoe's own extent: what lies at foot height.
    let ground: Vec<Vec3> = left.iter().flat_map(|s| s.positions.iter().copied().filter(|p| p.y > -0.002 && p.y < 0.06)).collect();
    let (zs, xs): (Vec<f32>, Vec<f32>) = (ground.iter().map(|p| p.z).collect(), ground.iter().map(|p| p.x).collect());
    let span = |v: &[f32]| v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min);
    let (len, wide) = if ground.is_empty() { (0.0, 0.0) } else { (span(&zs), span(&xs)) };
    // How far the shoe stands off the skin anywhere it is meant to cover.
    let off = left
        .iter()
        .filter(|s| !s.is_sole && !s.name.contains("plate") && !s.name.contains("cuff") && !s.name.contains("laces") && !s.name.contains("buckles"))
        .flat_map(|s| s.positions.iter())
        .map(|p| skin.centres.iter().map(|c| c.distance_squared(*p)).fold(f32::MAX, f32::min).sqrt())
        .fold(0.0f32, f32::max);
    metrics["foot_length_mm"] = json!(r3(foot_len * 1000.0));
    metrics["shoe_length_mm"] = json!(r3(len * 1000.0));
    metrics["foot_width_mm"] = json!(r3(foot_wide * 1000.0));
    metrics["shoe_width_mm"] = json!(r3(wide * 1000.0));
    metrics["farthest_off_skin_mm"] = json!(r3(off * 1000.0));
    if len < foot_len + 0.002 * k || wide < foot_wide + 0.0005 {
        issues.push(issue("error", "too_small", format!(
            "the shoe is {:.0} mm long and {:.0} mm wide on a foot {:.0} by {:.0} mm: it cannot hold the foot. Raise `toe_room` or `width`",
            len * 1000.0, wide * 1000.0, foot_len * 1000.0, foot_wide * 1000.0)));
    }
    if len > foot_len * 1.34 || wide > foot_wide * 1.5 || off > 0.075 * k {
        issues.push(issue("error", "too_large", format!(
            "the shoe is {:.0} mm long, {:.0} mm wide, standing off the skin up to {:.0} mm, on a foot {:.0} by {:.0} mm: it looks clown-sized. Lower `toe_room`, `width`, `toe_depth` or `welt`",
            len * 1000.0, wide * 1000.0, off * 1000.0, foot_len * 1000.0, foot_wide * 1000.0)));
    }
    let degrees = -pose.foot.to_degrees();
    if degrees > 30.0 {
        issues.push(issue("warning", "steep_foot", format!("the foot must be pitched {degrees:.0} degrees toes-down: a motion tool must allow that much at the ankle, and the stance reads as tiptoe")));
    }
    metrics["pitch_deg"] = json!(r3(degrees));
    metrics["rise_mm"] = json!(r3(pose.rise * 1000.0));

    // At the size of the game.
    let (seen, total) = game_size(pieces, wearer, skin);
    metrics["game_size_pixels"] = json!(seen);
    if seen < 120 {
        issues.push(issue("error", "unreadable", format!(
            "at game size (a figure 150 pixels tall, seen from above) only {seen} pixels of the shoes differ from skin out of {total} that cover the feet. Give the shoes a colour that parts from the skin, or more sole and shaft"
        )));
    }
    Findings { issues, metrics }
}

fn r3(v: f32) -> f64 {
    (v as f64 * 1000.0).round() / 1000.0
}

const SKIN: [u8; 3] = [214, 204, 196];

/// How many pixels the shoes change when the pair is drawn small, and how many they cover.
fn game_size(pieces: &[Piece], wearer: &Wearer, skin: &Skin) -> (usize, usize) {
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 };
    let mut add = |color: [u8; 3], group: &'static str, positions: Vec<Vec3>, normals: Vec<Vec3>, indices: Vec<u32>| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, color.map(|v| (v as f32 * 0.68) as u8))));
        model.materials.push(Material { name: "shoe", lit: at, shade: at + 1, outline_color: color, outline_width: 0.0, double_sided: true, outline_mask: None, surface: Default::default() });
        let mut mesh = Surface::default();
        for (p, n) in positions.iter().zip(&normals) {
            let v = mesh.push(turn(*p), glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(*n);
        }
        mesh.indices = indices;
        model.primitives.push(Primitive { part: Kind::Outfit, group, mesh, material: model.materials.len() - 1 });
    };
    for flip in [1.0f32, -1.0] {
        let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
        for (f, n) in skin.faces.iter().zip(&skin.normals) {
            let first = positions.len() as u32;
            for p in f {
                positions.push(vec3(p.x * flip, p.y, p.z));
                normals.push(vec3(n.x * flip, n.y, n.z));
            }
            indices.extend(if flip > 0.0 { [first, first + 1, first + 2] } else { [first, first + 2, first + 1] });
        }
        add(SKIN, "skin", positions, normals, indices);
    }
    for p in pieces {
        add(p.color, "shoe", p.positions.clone(), p.normals.clone(), p.indices.clone());
    }
    let renderer = Renderer::new(&model);
    // 100 pixels for the figure's height.
    let ppm = 150.0 / wearer.height();
    let view = View { yaw: 20.0, pitch: 28.0, target: vec3(0.0, 0.07, 0.0), half: 50.0 / ppm, width: 120, height: 100, light: (-28.0, 30.0) };
    let frame = renderer.draw(&view, |_| true, false);
    let (mut differs, mut covers) = (0, 0);
    for (i, px) in frame.pixels.iter().enumerate() {
        if px.group != "shoe" {
            continue;
        }
        covers += 1;
        let c = frame.image.get(i % view.width, i / view.width);
        let far = |s: [u8; 3]| {
            let d: f32 = (0..3).map(|k| (c[k] as f32 - s[k] as f32).powi(2)).sum::<f32>().sqrt();
            d > 42.0
        };
        let shade = SKIN.map(|v| (v as f32 * 0.68) as u8);
        if far(SKIN) && far(shade) {
            differs += 1;
        }
    }
    (differs, covers)
}
