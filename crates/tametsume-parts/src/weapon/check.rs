//! What the weapon harness judges, each check on numbers a person can act on.

use super::solid::{Group, Solid};
use crate::Issue;
use glam::Vec3;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Everything a check looks at.
pub struct Subject<'a> {
    pub kind: &'static str,
    /// Solids in the grip's frame (`Main`, `Off`) or the wearer's (`Worn`).
    pub solids: &'a [Solid],
    pub hand: f32,
    pub height: f32,
    pub palm: Vec3,
    pub chest_y: f32,
    pub two_handed: bool,
    /// Pixels the wearer's height takes in the game.
    pub game_height: f32,
    /// Length of what the first hand closes round, and where along Z the weapon holds a hand.
    pub hold: f32,
    pub second: Option<f32>,
    pub second_span: Option<(f32, f32)>,
    pub second_apart: bool,
    pub mass: f32,
    pub behind: f32,
    pub pole: bool,
    pub gun: bool,
    pub frame: &'a Frame,
}

/// Where a weapon points and strikes, and its named places, in the grip frame.
#[derive(Clone, Debug)]
pub struct Frame {
    /// Grip toward the tip.
    pub point: Vec3,
    /// The side that strikes: a cutting edge, a hammer's face, the side a blade's edge is on.
    pub edge: Vec3,
    /// `point x edge`: the side the flat of the blade faces.
    pub flat: Vec3,
    /// The way a blow travels: the edge for cutters and hammers, the point for thrusts and guns.
    pub strike: Vec3,
    /// A hammer's back: the spike, beak or second face.
    pub back: Option<Vec3>,
    /// Blades: whether both sides are edges.
    pub double_edge: Option<bool>,
    pub sockets: BTreeMap<String, Vec3>,
}

/// `(low, high)` kilograms believable for a type.
pub fn mass_range(kind: &str) -> (f32, f32) {
    match kind {
        "katana" => (0.6, 1.9),
        "greatsword" => (1.8, 8.0),
        "sword" => (0.6, 2.2),
        "daggers" => (0.1, 0.9),
        "spear" => (0.9, 4.0),
        "scythe" => (1.4, 6.5),
        "warhammer" => (1.5, 10.0),
        "staff" => (0.4, 3.5),
        "pistol" => (0.35, 2.2),
        _ => (2.0, 8.0),
    }
}

fn cm(v: f32) -> String {
    format!("{:.1} cm", v * 100.0)
}

fn problem(level: &'static str, code: &'static str, message: String) -> Issue {
    Issue { level, code, message }
}

fn triangle(s: &Solid, i: usize) -> [Vec3; 3] {
    s.tris[i].map(|v| s.points[v as usize])
}

/// Distance from a point to a triangle.
fn near(p: Vec3, [a, b, c]: [Vec3; 3]) -> f32 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return ap.length();
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return bp.length();
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return (p - (a + ab * (d1 / (d1 - d3)))).length();
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return cp.length();
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return (p - (a + ac * (d2 / (d2 - d6)))).length();
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (p - (b + (c - b) * w)).length();
    }
    let n = ab.cross(ac).normalize_or(Vec3::Y);
    ap.dot(n).abs()
}

/// Whether the segment passes through the triangle.
fn crosses(from: Vec3, to: Vec3, [a, b, c]: [Vec3; 3]) -> bool {
    let d = to - from;
    let (e1, e2) = (b - a, c - a);
    let h = d.cross(e2);
    let det = e1.dot(h);
    if det.abs() < 1e-14 {
        return false;
    }
    let s = from - a;
    let u = s.dot(h) / det;
    let q = s.cross(e1);
    let v = d.dot(q) / det;
    let t = e2.dot(q) / det;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&t)
}

/// A point inside a closed solid, by counting the surface a ray from it passes through.
fn inside(s: &Solid, p: Vec3) -> bool {
    let far = p + Vec3::new(0.0013, 1.0, 0.0007) * 10.0;
    (0..s.tris.len()).filter(|&i| crosses(p, far, triangle(s, i))).count() % 2 == 1
}

fn boxed(s: &Solid, room: f32) -> (Vec3, Vec3) {
    let (l, h) = s.bounds();
    (l - Vec3::splat(room), h + Vec3::splat(room))
}

/// Whether two solids touch, overlap or lie within `room` of each other.
pub fn touching(a: &Solid, b: &Solid, room: f32) -> bool {
    let (la, ha) = boxed(a, room);
    let (lb, hb) = boxed(b, 0.0);
    if la.cmpgt(hb).any() || lb.cmpgt(ha).any() || a.tris.is_empty() || b.tris.is_empty() {
        return false;
    }
    for (x, y) in [(a, b), (b, a)] {
        let triangles: Vec<[Vec3; 3]> = (0..y.tris.len()).map(|i| triangle(y, i)).filter(|t| {
            let (l, h) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
            let (xl, xh) = boxed(x, 0.0);
            !(l.cmpgt(xh + Vec3::splat(room)).any() || xl.cmpgt(h + Vec3::splat(room)).any())
        }).collect();
        for &p in &x.points {
            if triangles.iter().any(|&t| near(p, t) <= room) {
                return true;
            }
        }
        for t in &x.tris {
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let (p, q) = (x.points[t[i] as usize], x.points[t[j] as usize]);
                if triangles.iter().any(|&tri| crosses(p, q, tri)) {
                    return true;
                }
            }
        }
    }
    a.points.first().is_some_and(|&p| inside(b, p)) || b.points.first().is_some_and(|&p| inside(a, p))
}

/// The solids of one group and unit that are not joined to the group's first solid.
pub fn adrift(solids: &[Solid]) -> Vec<&'static str> {
    let mut lost = Vec::new();
    let mut seen: Vec<(Group, u8)> = Vec::new();
    for s in solids {
        let key = (s.group, s.unit);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let own: Vec<&Solid> = solids.iter().filter(|o| (o.group, o.unit) == key).collect();
        let mut joined = vec![false; own.len()];
        joined[0] = true;
        let mut grew = true;
        while grew {
            grew = false;
            for i in 0..own.len() {
                if joined[i] {
                    continue;
                }
                if (0..own.len()).any(|j| joined[j] && touching(own[i], own[j], 0.0015)) {
                    joined[i] = true;
                    grew = true;
                }
            }
        }
        lost.extend(own.iter().zip(&joined).filter(|(_, j)| !**j).map(|(s, _)| s.label));
    }
    lost
}

/// Size of what the eye sees of a label, in pixels: how wide it looks at its best, and how
/// thick at its thinnest.
pub fn thin_parts(solids: &[Solid], metre: f32) -> Vec<(&'static str, f32, f32)> {
    let mut labels: Vec<(Group, &'static str)> = Vec::new();
    for s in solids.iter().filter(|s| !s.detail) {
        if !labels.contains(&(s.group, s.label)) {
            labels.push((s.group, s.label));
        }
    }
    labels
        .into_iter()
        .map(|(group, label)| {
            let own: Vec<&Solid> = solids.iter().filter(|s| s.group == group && s.label == label && !s.detail).collect();
            let area = own.iter().map(|s| s.area() - s.hidden).sum::<f32>().max(1e-9);
            let volume: f32 = own.iter().map(|s| s.volume().0.abs()).sum();
            let (low, high) = own.iter().map(|s| s.bounds()).fold((Vec3::MAX, Vec3::MIN), |(l, h), b| (l.min(b.0), h.max(b.1)));
            let long = (high - low).max_element().max(1e-6);
            (label, area / (2.0 * long) / metre, 4.0 * volume / area / metre)
        })
        .collect()
}

/// Every judgement on a built weapon.
pub fn judge(s: &Subject) -> (Vec<Issue>, Value) {
    let mut found = Vec::new();
    for solid in s.solids {
        if solid.open_edges() > 0 || solid.volume().0 <= 0.0 {
            found.push(problem("error", "open_mesh", format!("`{}` is not a closed solid ({} open edges, volume {:.2e} m3): rebuild it or report it", solid.label, solid.open_edges(), solid.volume().0)));
        }
    }
    let lost = adrift(s.solids);
    if !lost.is_empty() {
        found.push(problem("error", "floating", format!("{} not joined to the rest of the weapon (more than 1.5 mm apart); move it onto the grip or lengthen what joins them", lost.join(", "))));
    }

    // Hands.
    let need = if s.two_handed && !s.gun { 2.0 * s.hand } else { s.hand };
    if s.hold + 0.0005 < need {
        found.push(problem("error", "handle_short", format!(
            "the grip is {} long and {} hand{} {} wide needs {}: lengthen `grip.length` (`haft`/`gun.grip_height`)",
            cm(s.hold), if need > s.hand { "two" } else { "a" }, if need > s.hand { "s" } else { "" }, cm(s.hand), cm(need))));
    } else if s.pole && (s.behind < s.hand / 2.0 + 0.01) {
        found.push(problem("error", "handle_short", format!("only {} of haft lies behind the hand, which is {} wide: raise `haft.butt`", cm(s.behind), cm(s.hand))));
    }
    if let (true, Some(gap), Some((low, high))) = (s.two_handed, s.second, s.second_span) {
        let half = s.hand / 2.0;
        if gap - half < low - 0.005 || gap + half > high + 0.005 {
            found.push(problem("error", "second_hand_off", format!(
                "the second hand at {} {} the first lies where there is no handle (it spans {} to {} from the first hand): change `gap` to between {} and {}",
                cm(gap.abs()), if gap < 0.0 { "ahead of" } else { "behind" }, cm(low), cm(high), cm(low + half), cm(high - half))));
        } else if s.second_apart && gap.abs() < s.hand * 0.9 {
            found.push(problem("error", "second_hand_off", format!("the second hand is only {} from the first, and hands are {} wide: they would overlap; use a `gap` of at least {}", cm(gap.abs()), cm(s.hand), cm(s.hand * 0.9))));
        }
    }

    // A hammer's striking face must point the way the head travels: across the haft, along
    // the edge (-Y), in the plane the weapon is mounted for.
    if s.kind == "warhammer" {
        if let Some(axis) = s.solids.iter().find(|o| o.label == "hammer" && o.group == Group::Main).and_then(|o| o.axis()) {
            let off = axis.dot(Vec3::Y).abs().clamp(0.0, 1.0).acos().to_degrees();
            if off > 30.0 {
                found.push(problem("error", "face_off_swing", format!(
                    "the hammer's striking face points {off:.0} degrees away from the swing (across the haft, along the edge, -Y): it would hit with its side; turn the head so its faces lie across the haft")));
            }
        }
    }

    found.extend(frame_issues(s));

    // Mass.
    let (low, high) = mass_range(s.kind);
    if s.mass < low || s.mass > high {
        found.push(problem("error", "implausible_mass", format!(
            "a {} of {:.2} kg is not believable (real ones weigh {low} to {high} kg): {}",
            s.kind, s.mass, if s.mass > high { "thin the blade or head, shorten it, or lower `fill`" } else { "thicken it or lengthen it" })));
    }

    // The floor, carrying it low at the side.
    let mut low_point = f32::MAX;
    if s.pole {
        // Upright, held at the chest, the butt hangs down.
        let end = s.solids.iter().filter(|o| o.group == Group::Main && !o.soft).flat_map(|o| o.points.iter()).map(|p| p.z).fold(f32::MIN, f32::max);
        low_point = s.chest_y - end;
    } else {
        let (sin, cos) = (0.5f32, 0.866_025_4_f32);
        for o in s.solids.iter().filter(|o| o.group == Group::Main && !o.soft) {
            for p in &o.points {
                low_point = low_point.min(s.palm.y + p.y * cos + p.z * sin);
            }
        }
    }
    if low_point < 0.02 {
        found.push(problem("error", "floor_contact", format!(
            "{} cannot be carried {}: its lowest point would be {} {} the floor; shorten it by {} or make the wearer taller",
            s.kind, if s.pole { "upright with the hand at the chest" } else { "at the side with the point 30 degrees down" },
            cm(low_point.abs()), if low_point < 0.0 { "below" } else { "above" }, cm(0.02 - low_point))));
    }
    let worn = s.solids.iter().filter(|o| o.group == Group::Worn).flat_map(|o| o.points.iter()).map(|p| p.y).fold(f32::MAX, f32::min);
    if worn < 0.02 {
        found.push(problem("error", "floor_contact", format!("the scabbard hangs to {} from the floor: shorten the blade by {} or do not wear it (`scabbard.show = false`)", cm(worn), cm(0.02 - worn))));
    }

    // What shrinks to nothing in the game.
    let metre = s.height * 1.08 / s.game_height;
    let thin = thin_parts(s.solids, metre);
    for &(label, width, thick) in &thin {
        if width < 1.0 || thick < 0.35 {
            found.push(problem("warning", "thin_part", format!(
                "`{label}` is {width:.1} px wide and {thick:.2} px thick at {} px tall: it vanishes in the game; thicken it, raise `anime`, or drop it",
                s.game_height)));
        }
    }
    let thinnest = thin.iter().map(|t| t.2).fold(f32::MAX, f32::min);
    let metrics = json!({
        "hand_width_m": s.hand,
        "grip_m": s.hold,
        "mass_kg": s.mass,
        "lowest_carried_m": low_point,
        "game_pixel_mm": metre * 1000.0,
        "thinnest_part_px": thinnest,
        "parts_px": thin.iter().map(|t| json!({ "label": t.0, "width": t.1, "thickness": t.2 })).collect::<Vec<_>>(),
    });
    (found, metrics)
}

fn near_mesh(p: Vec3, solids: &[&Solid], room: f32) -> bool {
    solids.iter().any(|o| {
        let (l, h) = o.bounds();
        if (l - Vec3::splat(room)).cmpgt(p).any() || p.cmpgt(h + Vec3::splat(room)).any() {
            return false;
        }
        (0..o.tris.len()).any(|i| near(p, triangle(o, i)) <= room) || inside(o, p)
    })
}

/// A weapon's frame: unit, orthogonal, right-handed, and true to the shape it describes.
fn frame_issues(s: &Subject) -> Vec<Issue> {
    let f = s.frame;
    let mut found = Vec::new();
    let mut vectors = vec![("point", f.point), ("edge", f.edge), ("flat", f.flat), ("strike", f.strike)];
    if let Some(b) = f.back {
        vectors.push(("back", b));
    }
    for (name, v) in &vectors {
        if !v.is_finite() || (v.length() - 1.0).abs() > 1e-3 {
            found.push(problem("error", "frame_not_unit", format!("`{name}` = {v:?} has length {:.3}, not 1", v.length())));
        }
    }
    if !found.is_empty() {
        return found;
    }
    for (a, b, x, y) in [("point", "edge", f.point, f.edge), ("point", "flat", f.point, f.flat), ("edge", "flat", f.edge, f.flat)] {
        if x.dot(y).abs() > 0.02 {
            found.push(problem("error", "frame_not_orthogonal", format!("`{a}` and `{b}` are {:.1} degrees apart, not 90", x.dot(y).clamp(-1.0, 1.0).acos().to_degrees())));
        }
    }
    if f.point.cross(f.edge).dot(f.flat) < 0.99 && found.is_empty() {
        found.push(problem("error", "frame_left_handed", "`flat` must be `point x edge` (the three form a right-handed frame); it points the other way".into()));
    }
    let one_edged_blade = f.double_edge == Some(false);
    if !one_edged_blade && f.strike.dot(f.edge) < 0.99 && f.strike.dot(f.point) < 0.99 {
        found.push(problem("error", "frame_off_geometry", "`strike` must be the edge or the point".into()));
    }
    let socket = |name: &str| f.sockets.get(name).copied();
    let main: Vec<&Solid> = s.solids.iter().filter(|o| o.group == Group::Main).collect();

    // The point runs from the butt to the tip.
    if let (Some(tip), Some(butt)) = (socket("tip"), socket("butt")) {
        if tip.normalize_or_zero().dot(f.point) < 0.9 || (tip - butt).dot(f.point) <= 0.0 {
            found.push(problem("error", "frame_off_geometry", format!(
                "`point` {:?} does not run from the butt to the tip: the tip lies {:.0} degrees off it",
                f.point.to_array(), tip.normalize_or_zero().dot(f.point).clamp(-1.0, 1.0).acos().to_degrees())));
        }
    }

    let blades: Vec<&Solid> = main.iter().copied().filter(|o| o.label == "blade").collect();
    if !blades.is_empty() {
        let (low, high) = blades.iter().map(|o| o.bounds()).fold((Vec3::MAX, Vec3::MIN), |(l, h), b| (l.min(b.0), h.max(b.1)));
        let size = high - low;
        let thin = if size.x <= size.y && size.x <= size.z { Vec3::X } else if size.y <= size.z { Vec3::Y } else { Vec3::Z };
        if f.flat.dot(thin).abs() < 0.9 {
            found.push(problem("error", "frame_off_geometry", format!("the blade is thinnest along {thin:?} but `flat` is {:?}: the flat must face across the blade's thin way", f.flat.to_array())));
        }
        let edges = blades.iter().filter(|o| o.color == "edge").count();
        if let Some(double) = f.double_edge {
            if double != (edges >= 2) {
                found.push(problem("error", "frame_off_geometry", format!("`double_edge` is {double} but the blade has {} edge bevel(s)", edges)));
            }
        }
        // A one-edged blade strikes from its spine toward its sharpened side, wherever that faces
        // (a scythe's looks back along the haft). The bevel strip sits on that side of the flat.
        if f.double_edge == Some(false) {
            let mean = |pick: &dyn Fn(&Solid) -> bool| {
                let pts: Vec<Vec3> = blades.iter().copied().filter(|o| pick(o)).flat_map(|o| o.points.iter().copied()).collect();
                pts.iter().sum::<Vec3>() / pts.len().max(1) as f32
            };
            let sharp = (mean(&|o| o.color == "edge") - mean(&|o| o.color != "edge")).normalize_or_zero();
            if sharp.dot(f.strike) < 0.9 {
                found.push(problem("error", "frame_off_geometry", format!(
                    "`strike` {:?} does not run from the blade's spine to its sharpened side, which faces {:?}",
                    f.strike.to_array(), sharp.to_array())));
            }
        }
        // A one-edged blade is thinnest on its edge side, half way along.
        if f.double_edge == Some(false) && s.kind != "scythe" {
            let mid = (low.z + high.z) / 2.0;
            let slab: Vec<Vec3> = blades.iter().flat_map(|o| o.points.iter().copied()).filter(|p| (p.z - mid).abs() < 0.01).collect();
            let across: Vec<f32> = slab.iter().map(|p| p.dot(f.edge)).collect();
            let (lo, hi) = across.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            let band = (hi - lo) * 0.12;
            let thickness = |near_edge: bool| {
                let part: Vec<f32> = slab.iter().zip(&across).filter(|(_, a)| if near_edge { **a >= hi - band } else { **a <= lo + band }).map(|(p, _)| p.dot(f.flat).abs()).collect();
                part.iter().sum::<f32>() / part.len().max(1) as f32
            };
            if hi > lo && thickness(true) >= thickness(false) {
                found.push(problem("error", "frame_off_geometry", "`edge` points to the thick (spine) side of the blade: it must face the thin, cutting side".into()));
            }
        }
    }

    if s.kind == "warhammer" {
        if let Some(head) = main.iter().find(|o| o.label == "hammer") {
            if let Some(axis) = head.axis() {
                let n = head.ring;
                let rings = (head.points.len() - 2) / n;
                let radius = |r: usize| {
                    let ring = &head.points[r * n..(r + 1) * n];
                    let c = ring.iter().copied().sum::<Vec3>() / n as f32;
                    ring.iter().map(|p| p.distance(c)).sum::<f32>() / n as f32
                };
                let (first, last) = (radius(0), radius(rings - 1));
                let toward_face = if first > last * 1.15 { -axis } else if last > first * 1.15 { axis } else { f.edge };
                if axis.dot(f.edge).abs() < 0.95 || f.edge.dot(toward_face) < 0.95 {
                    found.push(problem("error", "frame_off_geometry", format!("`edge` {:?} is not the hammer's face normal: the face is at {:?}", f.edge.to_array(), toward_face.to_array())));
                }
            }
        }
    }
    if s.gun {
        if let Some(barrel) = main.iter().find(|o| o.label == "barrel") {
            let axis = barrel.axis().unwrap_or(Vec3::Z);
            let end = barrel.points.iter().map(|p| p.z).fold(f32::MAX, f32::min);
            if axis.dot(f.point).abs() < 0.99 || socket("muzzle").is_none_or(|m| (m.z - end).abs() > 0.002) {
                found.push(problem("error", "frame_off_geometry", "`point` is not along the barrel, or `muzzle` is not at its end".into()));
            }
        }
    }

    // Named places lie on the mesh or inside it. A hand's place may be a hand's reach off.
    let worn: Vec<&Solid> = s.solids.iter().filter(|o| o.group == Group::Worn && o.unit == 0).collect();
    for (name, &p) in &f.sockets {
        let (set, room): (&[&Solid], f32) = match name.as_str() {
            "sheath_mouth" => (&worn, 0.003),
            "second_grip" => (&main, 0.025),
            "mass_centre" => {
                let (low, high) = main.iter().map(|o| o.bounds()).fold((Vec3::MAX, Vec3::MIN), |(l, h), b| (l.min(b.0), h.max(b.1)));
                if (low - Vec3::splat(0.02)).cmpgt(p).any() || p.cmpgt(high + Vec3::splat(0.02)).any() {
                    found.push(problem("error", "socket_off_mesh", format!("`mass_centre` {:?} is outside the weapon", p.to_array())));
                }
                continue;
            }
            _ => (&main, 0.003),
        };
        let p = if name == "sheath_mouth" { p + s.palm } else { p };
        if !near_mesh(p, set, room) {
            found.push(problem("error", "socket_off_mesh", format!("socket `{name}` at {:?} is not on the weapon (more than {:.0} mm from it)", (p - if name == "sheath_mouth" { s.palm } else { Vec3::ZERO }).to_array(), room * 1000.0)));
        }
    }
    found
}
