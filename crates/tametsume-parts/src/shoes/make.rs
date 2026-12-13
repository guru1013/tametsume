//! Building one shoe, for the left foot, in the bind pose: upper, sole, heel and trim.

use super::design::{Design, Heel, Upper};
use super::last::Last;
use super::mesh::{Mesh, exit, lerp, smooth, tidy};
use super::rig::{Pose, Rig, Weights, weights};
use glam::{Vec3, vec3};

pub enum Skin {
    /// By the shoe rule at each vertex.
    Flex,
    /// Worked out with the mesh.
    Given(Vec<Weights>),
}

pub struct Item {
    pub name: &'static str,
    pub color: [u8; 3],
    pub mesh: Mesh,
    pub skin: Skin,
}

pub struct Shoe {
    pub items: Vec<Item>,
    pub pose: Pose,
    pub last: Last,
}

/// Rows of a mesh computed over threads.
fn samples(count: usize, f: impl Fn(usize) -> (Vec3, Vec3) + Sync) -> Vec<(Vec3, Vec3)> {
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let each = count.div_ceil(workers).max(1);
    let mut out = vec![(Vec3::ZERO, Vec3::Y); count];
    std::thread::scope(|scope| {
        for (n, chunk) in out.chunks_mut(each).enumerate() {
            let f = &f;
            scope.spawn(move || {
                for (i, slot) in chunk.iter_mut().enumerate() {
                    *slot = f(n * each + i);
                }
            });
        }
    });
    out
}

fn shade(c: [u8; 3], k: f32) -> [u8; 3] {
    c.map(|v| (v as f32 * k).min(255.0) as u8)
}

/// How a tabi's toe is split: not at all, closed (a hole with the tip joined across the
/// front, kept so a test can show the check sees it) or open at the tip, as it should be.
#[derive(Clone, Copy, PartialEq)]
pub enum Notch {
    Whole,
    Closed,
    Open,
}

pub fn make_with(wearer: &crate::Wearer, d: &Design, notch: Notch) -> Shoe {
    let last = Last::new(wearer, d);
    let rig = last.rig;
    let k = rig.scale;
    let mm = |v: f32| v * k / 1000.0;
    let pose = rig.stance(mm(d.sole), mm(d.heel));
    let mut items: Vec<Item> = Vec::new();
    let mut add = |name: &'static str, color: [u8; 3], mesh: Mesh, skin: Skin| {
        if !mesh.indices.is_empty() {
            items.push(Item { name, color, mesh, skin });
        }
    };

    let closed = matches!(d.upper, Upper::Closed | Upper::Tabi);
    if closed {
        let (upper, trim) = upper(&last, d, notch);
        let body = if d.plates { d.sole_color } else { d.color };
        let (cap_toe, rest) = if d.toe_cap || d.plates {
            let z = rig.ball.z - mm(if d.plates { 4.0 } else { 7.0 });
            upper.split(|p| p.z - z)
        } else {
            (Mesh::default(), upper)
        };
        let (cap_heel, rest) = if d.heel_cap {
            let (z, y) = (mm(8.0), mm(64.0));
            rest.split(|p| (z + (p.y * 0.45) - p.z).max(p.y - y))
        } else {
            (Mesh::default(), rest)
        };
        add("upper", body, rest, Skin::Flex);
        let toe_color = if d.plates { d.color } else { d.sole_color };
        add("toe_cap", toe_color, cap_toe, Skin::Flex);
        add("heel_cap", d.accent, cap_heel, Skin::Flex);
        for (name, color, mesh) in trim {
            add(name, color, mesh, Skin::Flex);
        }
        if d.upper == Upper::Tabi && notch == Notch::Whole {
            add("seam", d.sole_color, tabi_seam(&last), Skin::Flex);
        }
        for (name, color, mesh) in decorations(&last, d) {
            add(name, color, mesh, Skin::Flex);
        }
    } else if d.upper == Upper::Sandal {
        for (name, color, mesh) in sandal_straps(&last, d) {
            add(name, color, mesh, Skin::Flex);
        }
    } else {
        for (name, color, mesh) in geta_thong(&last, d) {
            add(name, color, mesh, Skin::Flex);
        }
    }
    for (name, color, mesh, skin) in sole(&last, d, pose) {
        add(name, color, mesh, skin);
    }
    fit_heel_post(&mut items, &rig, pose);
    Shoe { items, pose, last }
}

/// The heel post stands under the back of the counter as the upper was built, not as the last
/// was planned: where the body's heel is rounder the counter sits further forward than the
/// last's own back, and a post placed from the last stands out behind it. Worn, a post that
/// stands out more than 4 mm behind the counter's back (over the heights the counter covers
/// above it) is moved in to 4 mm.
fn fit_heel_post(items: &mut [Item], rig: &Rig, pose: Pose) {
    let Some(h) = items.iter().position(|i| i.name == "heel") else { return };
    let Skin::Given(ws) = &items[h].skin else { return };
    let k = rig.scale;
    let posed: Vec<Vec3> = items[h].mesh.positions.iter().zip(ws).map(|(&p, w)| rig.posed(p, w, pose)).collect();
    let top = posed.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    let back = posed.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    let counter = items
        .iter()
        .filter(|i| matches!(i.skin, Skin::Flex))
        .flat_map(|i| i.mesh.positions.iter().map(|&p| rig.posed(p, &rig.shoe(p), pose)))
        .filter(|p| p.y > top - 0.010 * k && p.y < top + 0.038 * k)
        .map(|p| p.z)
        .fold(f32::MIN, f32::max);
    if counter == f32::MIN {
        return;
    }
    // Only as far as it must: the post moved further in meets the heel inside the shoe.
    let shift = ((counter + 0.004 * k) - back).min(0.0);
    if shift.abs() < 0.0005 {
        return;
    }
    // The post rides the foot alone: a shift along the floor worn is a turned shift at rest.
    let w = ws[0];
    let origin = rig.posed(Vec3::ZERO, &w, pose);
    let axes = [Vec3::X, Vec3::Y, Vec3::Z].map(|a| rig.posed(a, &w, pose) - origin);
    let rest = Vec3::new(axes[0].z, axes[1].z, axes[2].z) * shift;
    for p in &mut items[h].mesh.positions {
        *p += rest;
    }
}

// ---- the upper ---------------------------------------------------------------------------

fn rows_of(last: &Last) -> Vec<f32> {
    let first = last.fan_start();
    let mut u = Vec::new();
    let toe = 22;
    for i in 0..toe {
        u.push(first * (i as f32 / toe as f32).powf(1.5));
    }
    let fan = 48;
    for i in 0..fan {
        u.push(first + 0.115 * i as f32 / fan as f32);
    }
    let end = last.u_end();
    let mut at = first + 0.115;
    while at < end - 0.002 {
        u.push(at);
        at += 0.008;
    }
    u.push(end);
    u
}

const COLUMNS: usize = 72;

fn upper(last: &Last, d: &Design, notch: Notch) -> (Mesh, Vec<(&'static str, [u8; 3], Mesh)>) {
    let k = last.rig.scale;
    let mm = |v: f32| v * k / 1000.0;
    let rows = rows_of(last);
    let grid = samples(rows.len() * COLUMNS, |i| last.at(rows[i / COLUMNS], (i % COLUMNS) as f32 * 360.0 / COLUMNS as f32));
    let mut mesh = Mesh::grid(rows.len(), COLUMNS, true, |r, c| grid[r * COLUMNS + c]);

    if d.upper == Upper::Tabi && notch != Notch::Whole {
        // The split between the big toe and the others: a V cut back from the tip, through
        // the whole toe, so that two lobes stand apart.
        let (split, half, back) = last.tabi_split();
        let tip = last.front - mm(4.0);
        // The closed shape keeps the underside whole, which joins the lobes across the tip.
        let base = if notch == Notch::Closed { mm(d.sole + 7.0) } else { f32::MIN };
        mesh = mesh
            .split(|p| {
                let across = ((p.x - split).abs() / half).min(1.0);
                (back - (back - tip) * across - p.z).min(p.y - base)
            })
            .0;
    }
    let mut trim = Vec::new();
    let open = if last.top > 0.0 {
        let top = last.top;
        mesh.split(|p| p.y - top).0
    } else {
        let ax = last.rig.ankle.x;
        let zt = -mm(d.throat);
        let (side, back) = (mm(d.collar - 14.0), mm(d.collar));
        let (cap, low) = (last.pivot_height() - 0.004, mm(16.0));
        let rear = last.rear;
        mesh.split(|p| {
            let h = if p.z >= 0.0 {
                lerp(side, back, smooth(0.0, rear, p.z))
            } else {
                lerp(side, low, smooth(-mm(45.0), zt + mm(10.0), p.z))
            };
            let edge = zt + ((p.x - ax) / mm(32.0)).powi(2) * mm(25.0);
            (p.y - h.min(cap)).min(p.z - edge)
        })
        .0
    };
    // A bead along every raw edge.
    let rim = if d.upper == Upper::Tabi { d.sole_color } else { d.accent };
    let mut bead = Mesh::default();
    for (ring, closed) in open.boundary() {
        let floor = open.positions.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let path: Vec<Vec3> = ring
            .iter()
            .map(|&(p, n)| {
                let mut q = p + n * mm(if d.upper == Upper::Tabi { 1.5 } else { 2.7 });
                if d.upper == Upper::Tabi {
                    // Along the underside the bead must not dip below the sole.
                    q.y = q.y.max(floor + mm(3.0));
                }
                q
            })
            .collect();
        let path = tidy(&path, mm(4.0), closed);
        if path.len() > 6 {
            bead.append(&Mesh::tube(&path, mm(if d.upper == Upper::Tabi { 1.4 } else { 2.5 }), closed));
        }
    }
    trim.push(("rim", rim, bead));
    (open, trim)
}

/// A level band round the shaft at height `y`, `half` either side, from `phi.0` to `phi.1`.
fn ring_band(last: &Last, y: f32, half: f32, phi: (f32, f32), thick: f32) -> Mesh {
    let cols = (((phi.1 - phi.0) / 6.0).ceil() as usize + 2).clamp(4, 64);
    Mesh::plate(4, cols, thick, |s, t| last.ring_at(y + (s - 0.5) * 2.0 * half, lerp(phi.0, phi.1, t)))
}

/// The line between the big toe and the others, drawn on the top of a tabi.
fn tabi_seam(last: &Last) -> Mesh {
    let k = last.rig.scale;
    let mm = |v: f32| v * k / 1000.0;
    let x = last.rig.ankle.x + mm(11.0);
    let field = |p: Vec3| last.distance(p);
    let path: Vec<Vec3> = (0..=16)
        .map(|i| {
            let z = lerp(last.toe + mm(1.0), last.rig.ball.z + mm(14.0), i as f32 / 16.0);
            let from = vec3(x, mm(4.0), z);
            let y = exit(&field, from, Vec3::Y, 0.08);
            vec3(x, mm(4.0) + y + mm(0.4), z)
        })
        .collect();
    Mesh::tube(&path, mm(1.0), false)
}

fn band(last: &Last, u: (f32, f32), phi: (f32, f32), thick: f32) -> Mesh {
    let rows = (((u.1 - u.0) / 0.0045).ceil() as usize + 2).clamp(3, 40);
    let cols = (((phi.1 - phi.0) / 6.0).ceil() as usize + 2).clamp(4, 64);
    Mesh::plate(rows, cols, thick, |s, t| last.at(lerp(u.0, u.1, s), lerp(phi.0, phi.1, t)))
}

/// A ring of rows and columns lying on the skin of the wearer: height `y` of the shin, or a
/// position along the foot.
fn skin_band(last: &Last, gap: f32, thick: f32, rows: usize, cols: usize, at: impl Fn(f32, f32) -> (Vec3, Vec3)) -> Mesh {
    Mesh::plate(rows, cols, thick, |s, t| {
        let (centre, way) = at(s, t);
        last.on_skin(centre, way, gap)
    })
}

fn buckle(centre: Vec3, normal: Vec3, along: Vec3, across: Vec3, half: (f32, f32), r: f32) -> Mesh {
    let path: Vec<Vec3> = (0..28)
        .map(|i| {
            let a = i as f32 / 28.0 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            centre + along * (half.0 * c.signum() * c.abs().powf(0.4)) + across * (half.1 * s.signum() * s.abs().powf(0.4))
        })
        .collect();
    let mut m = Mesh::tube(&path, r, true);
    m.append(&Mesh::tube(&[centre - across * half.1 * 0.95, centre + across * half.1 * 0.95], r * 0.8, false));
    m.append(&Mesh::tube(&[centre - along * half.0 * 0.2 + normal * r * 0.3, centre + along * half.0 * 1.1 + normal * r * 0.3], r * 0.7, false));
    m
}

/// Centre to centre, the least room between two straps round a shaft, mm on a 1.6 m figure:
/// the 16 mm band and a gap.
pub const STRAP_PITCH_MM: f32 = 24.0;

/// Laces, straps, buckles and plates on a closed shoe.
fn decorations(last: &Last, d: &Design) -> Vec<(&'static str, [u8; 3], Mesh)> {
    let (k, rig) = (last.rig.scale, last.rig);
    let mm = |v: f32| v * k / 1000.0;
    let mut out: Vec<(&'static str, [u8; 3], Mesh)> = Vec::new();
    let mut straps = Mesh::default();
    let mut buckles = Mesh::default();
    let strap = |m: &mut Mesh, b: &mut Mesh, u: (f32, f32), phi: (f32, f32), fix: Option<f32>| {
        let thick = mm(2.5);
        m.append(&band(last, u, phi, thick));
        if let (true, Some(angle)) = (d.buckles, fix) {
            let mid = (u.0 + u.1) / 2.0;
            let (p, n) = last.at(mid, angle);
            let (p2, _) = last.at(mid, angle + 4.0);
            let (p3, _) = last.at(mid + 0.003, angle);
            let along = (p2 - p).normalize_or(Vec3::X);
            let across = (p3 - p).normalize_or(Vec3::Y);
            b.append(&buckle(p + n * (thick + mm(1.0)), n, along, across, (mm(7.5), (u.1 - u.0) / 2.0 + mm(2.0)), mm(1.15)));
        }
    };
    if d.shaft > 0.0 {
        let (y0, y1) = (rig.ankle.y + mm(62.0), last.top - mm(30.0));
        // As many straps as the shaft has room for, a band and a gap apart: a short shaft asked
        // for two would lay them over each other.
        let room = if y1 > y0 { ((y1 - y0) / mm(STRAP_PITCH_MM)).floor() as usize + 1 } else { 1 };
        let count = d.straps.min(room);
        for i in 0..count {
            let y = if y1 <= y0 { (y0 + y1) / 2.0 } else { lerp(y0, y1, if count == 1 { 0.5 } else { i as f32 / (count - 1) as f32 }) };
            straps.append(&ring_band(last, y, mm(8.0), (0.0, 360.0), mm(2.5)));
            if d.buckles {
                let (p, n) = last.ring_at(y, 178.0);
                let (p2, _) = last.ring_at(y, 183.0);
                let (p3, _) = last.ring_at(y + 0.004, 178.0);
                buckles.append(&buckle(p + n * mm(3.5), n, (p2 - p).normalize_or(Vec3::Z), (p3 - p).normalize_or(Vec3::Y), (mm(7.5), mm(10.0)), mm(1.15)));
            }
        }
        if d.cuff > 0.0 {
            let (top, c) = (last.top, mm(d.cuff));
            out.push(("cuff", d.accent, ring_band(last, top - c / 2.0, c / 2.0, (0.0, 360.0), mm(3.4))));
        }
    } else if d.straps > 0 && d.upper == Upper::Closed {
        // A band over the instep, in front of the opening.
        let u = last.u_of_z(-mm(d.throat + 12.0));
        strap(&mut straps, &mut buckles, (u - mm(7.0), u + mm(7.0)), (6.0, 174.0), Some(150.0));
        if d.straps > 1 {
            let u = last.u_of_z(rig.ball.z + mm(6.0));
            strap(&mut straps, &mut buckles, (u - mm(7.0), u + mm(7.0)), (8.0, 172.0), None);
        }
    }
    if d.ankle_strap && d.shaft == 0.0 {
        let y = rig.ankle.y + mm(17.0);
        straps.append(&ankle_ring(last, y, mm(12.0), mm(1.8)));
        if d.buckles {
            let (centre, _) = last.shaft_section(y);
            let (p, n) = last.on_skin(centre, vec3(1.0, 0.0, 0.0) * -1.0, mm(1.8));
            buckles.append(&buckle(p + n * mm(3.5), n, Vec3::Z, Vec3::Y, (mm(7.0), mm(8.5)), mm(1.15)));
        }
    }
    if d.plates {
        out.extend(plates(last, d));
    }
    if d.laces > 0 && d.upper == Upper::Closed {
        out.extend(laces(last, d));
    }
    out.push(("straps", d.accent, straps));
    out.push(("buckles", shade([225, 205, 130], 1.0), buckles));
    out
}

fn ankle_ring(last: &Last, y: f32, width: f32, gap: f32) -> Mesh {
    skin_band(last, gap, gap + 0.0006, 4, 61, |s, t| {
        let yy = y + (s - 0.5) * width;
        let (centre, _) = last.shaft_section(yy);
        let a = t * std::f32::consts::TAU;
        (centre, vec3(a.cos(), 0.0, a.sin()))
    })
}

fn laces(last: &Last, d: &Design) -> Vec<(&'static str, [u8; 3], Mesh)> {
    let k = last.rig.scale;
    let mm = |v: f32| v * k / 1000.0;
    let u_a = last.u_of_z(-mm(104.0));
    let u_b = if d.shaft > 0.0 { last.u_end() - mm(24.0) } else { last.fan_start() + mm(36.0) };
    let mut tongue = Mesh::default();
    if d.shaft == 0.0 {
        let u0 = last.u_of_z(-mm(d.throat + 8.0));
        tongue = band(last, (u0, u_b + mm(10.0)), (64.0, 116.0), mm(1.3));
    }
    let mut cords = Mesh::default();
    let spread = 24.0;
    let lift = mm(4.7);
    let n = d.laces.max(1);
    let point = |u: f32, phi: f32| {
        let (p, nrm) = last.at(u, phi);
        p + nrm * lift
    };
    for i in 0..n {
        let (u0, u1) = (lerp(u_a, u_b, i as f32 / n as f32), lerp(u_a, u_b, (i as f32 + 1.0) / n as f32));
        for flip in [false, true] {
            let (p0, p1) = if flip { (90.0 + spread, 90.0 - spread) } else { (90.0 - spread, 90.0 + spread) };
            let path: Vec<Vec3> = (0..=8).map(|j| point(lerp(u0, u1, j as f32 / 8.0), lerp(p0, p1, j as f32 / 8.0))).collect();
            cords.append(&Mesh::tube(&path, mm(2.2), false));
        }
    }
    // A bow at the top: two loops and two tails, lying on the surface.
    for s in [-1.0f32, 1.0] {
        let loop_path: Vec<Vec3> = (0..18)
            .map(|i| {
                let a = i as f32 / 18.0 * std::f32::consts::TAU;
                let (u, phi) = (u_b - mm(5.0) + mm(5.5) * a.sin(), 90.0 + s * 12.0 * (1.0 - a.cos()));
                let (p, nrm) = last.at(u, phi);
                p + nrm * (mm(2.6) + mm(0.3) * (1.0 - a.cos()))
            })
            .collect();
        cords.append(&Mesh::tube(&loop_path, mm(1.6), true));
        // The tails lie down on the upper over the instep, toward the toe and out to the sides.
        let tail: Vec<Vec3> = [(0.0f32, 4.0f32), (-8.0, 16.0), (-17.0, 30.0), (-25.0, 44.0)]
            .iter()
            .map(|&(du, dphi)| {
                let (p, nrm) = last.at((u_b - mm(5.0) + mm(du)).max(u_a * 0.5), 90.0 + s * dphi);
                p + nrm * mm(2.8)
            })
            .collect();
        cords.append(&Mesh::tube(&tail, mm(1.8), false));
    }
    vec![("tongue", d.color, tongue), ("laces", d.sole_color, cords)]
}

fn plates(last: &Last, d: &Design) -> Vec<(&'static str, [u8; 3], Mesh)> {
    let k = last.rig.scale;
    let mm = |v: f32| v * k / 1000.0;
    let rig = last.rig;
    let mut lames = Mesh::default();
    for (i, over) in [22.0f32, 42.0].into_iter().enumerate() {
        let u = last.u_of_z(rig.ball.z + mm(over));
        lames.append(&band(last, (u - mm(14.0), u + mm(6.0)), (4.0, 176.0), mm(3.2 + 1.2 * i as f32)));
    }
    let mut heel = Mesh::default();
    heel.append(&ring_band(last, rig.ankle.y + mm(22.0), mm(14.0), (208.0, 332.0), mm(4.2)));
    let mut shin = Mesh::default();
    if d.shaft > 0.0 {
        let u0 = last.u_of_y(last.pivot_height().max(rig.ankle.y + mm(48.0)));
        let u1 = last.u_end() - mm(2.0);
        // A guard narrow at the foot, wide at the top and pointed above the knee.
        shin = Mesh::plate(20, 17, mm(6.0), |s, t| {
            let width = lerp(26.0, 64.0, smooth(0.0, 0.85, s));
            let peak = (1.0 - (t * 2.0 - 1.0).abs()) * mm(32.0) * smooth(0.84, 1.0, s);
            last.at(lerp(u0, u1, s) + peak, 90.0 + (t - 0.5) * 2.0 * width)
        });
    }
    let mut rings = Mesh::default();
    rings.append(&ring_band(last, last.top - mm(7.0), mm(7.0), (0.0, 360.0), mm(4.6)));
    rings.append(&ring_band(last, rig.ankle.y + mm(48.0), mm(5.0), (0.0, 360.0), mm(5.0)));
    vec![("lames", d.color, lames), ("heel_plate", d.color, heel), ("shin_plate", d.color, shin), ("trim", d.accent, rings)]
}

// ---- sandals and geta --------------------------------------------------------------------

fn sandal_straps(last: &Last, d: &Design) -> Vec<(&'static str, [u8; 3], Mesh)> {
    let (k, rig) = (last.rig.scale, last.rig);
    let mm = |v: f32| v * k / 1000.0;
    let ax = rig.ankle.x;
    let gap = mm(1.8);
    let mut straps = Mesh::default();
    let mut buckles = Mesh::default();
    // Across the foot: from the sole on one side to the sole on the other.
    let across = |z: f32, width: f32, y: f32| {
        skin_band(last, gap, gap + 0.0006, 4, 41, |s, t| {
            let a = lerp(-50.0, 230.0, t).to_radians();
            (vec3(ax, y, z + (s - 0.5) * width), vec3(a.cos(), a.sin(), 0.0))
        })
        .split(|p| mm(2.0) - p.y)
        .0
    };
    // A strap across the foot is two pixels wide at least where the game draws the figure 150
    // pixels tall, or the sandal reads as a bare foot on a narrow one.
    let read = mm(2.0 * 1600.0 / 150.0);
    let toe_z = rig.ball.z - mm(4.0);
    straps.append(&across(toe_z, read.max(mm(15.0)), mm(14.0)));
    if d.straps > 1 {
        let z = -mm(70.0);
        straps.append(&across(z, read.max(mm(14.0)), mm(24.0)));
        if d.buckles {
            let (p, n) = last.on_skin(vec3(ax, mm(24.0), z), vec3(-0.96, 0.28, 0.0), gap);
            // Lying flat on the skin where it slopes: the buckle's up is across the slope.
            let across = n.cross(Vec3::Z).normalize_or(Vec3::Y);
            buckles.append(&buckle(p + n * mm(3.4), n, Vec3::Z, across, (mm(7.0), mm(8.5)), mm(1.15)));
        }
    }
    if d.ankle_strap {
        let y = rig.ankle.y + mm(17.0);
        straps.append(&ankle_ring(last, y, read.max(mm(12.0)), gap));
        // Down the back of the heel.
        straps.append(&skin_band(last, gap, gap + 0.0006, 12, 4, |s, t| {
            let yy = lerp(y, mm(4.0), s);
            (vec3(ax + (t - 0.5) * mm(12.0), yy, 0.0), Vec3::Z)
        }));
        if d.buckles {
            let (centre, _) = last.shaft_section(y);
            let (p, n) = last.on_skin(centre, vec3(-1.0, 0.0, 0.0), gap);
            buckles.append(&buckle(p + n * mm(3.5), n, Vec3::Z, Vec3::Y, (mm(7.0), mm(8.5)), mm(1.15)));
        }
    }
    vec![("straps", d.accent, straps), ("buckles", [225, 205, 130], buckles)]
}

fn geta_thong(last: &Last, d: &Design) -> Vec<(&'static str, [u8; 3], Mesh)> {
    let (k, rig) = (last.rig.scale, last.rig);
    let mm = |v: f32| v * k / 1000.0;
    let ax = rig.ankle.x;
    let gap = mm(3.2);
    let post = rig.ball.z - mm(34.0);
    let side_z = rig.ball.z + mm(34.0);
    let mut cords = Mesh::default();
    for side in [0.0f32, 180.0] {
        let mut path: Vec<Vec3> = (0..=14)
            .map(|i| {
                let t = i as f32 / 14.0;
                let z = lerp(post, side_z, t);
                let phi = lerp(86.0, side, smooth(0.15, 0.95, t));
                let a = phi.to_radians();
                let (p, n) = last.on_skin(vec3(ax, mm(16.0), z), vec3(a.cos(), a.sin(), 0.0), gap);
                p + n * mm(3.5)
            })
            .collect();
        let end = *path.last().expect("a cord");
        path.push(vec3(end.x * 0.0 + end.x, mm(3.0), end.z));
        cords.append(&Mesh::tube(&tidy(&path, mm(3.0), false), mm(2.6), false));
    }
    vec![("thong", d.accent, cords)]
}

// ---- the sole ----------------------------------------------------------------------------

struct Row {
    z: f32,
    zw: f32,
    xi: f32,
    xo: f32,
    top: f32,
    bottom: f32,
    w: Weights,
}

/// The plan of the sole: rows from front to back with the x of the inner and outer edge.
fn footprint(last: &Last, d: &Design) -> Vec<(f32, f32, f32)> {
    let (k, rig) = (last.rig.scale, last.rig);
    let mm = |v: f32| v * k / 1000.0;
    let ax = rig.ankle.x;
    if d.upper == Upper::Geta {
        // A plank with round corners.
        let (z0, z1) = (last.toe - mm(14.0), last.back + mm(12.0));
        let ball = last.foot(rig.ball.z);
        let wide = (ball[2] + ball[3]).max(0.0);
        let half = wide + mm(14.0 + d.width);
        let round = mm(26.0);
        return (0..=60)
            .map(|i| {
                let z = lerp(z0, z1, i as f32 / 60.0);
                let edge = (z - z0).min(z1 - z).max(0.0) / round;
                let t = edge.min(1.0);
                let w = half * (1.0 - (1.0 - t).powf(3.5)).powf(1.0 / 3.5);
                (z, ax + w * 0.5, ax - w * 0.5)
            })
            .collect();
    }
    let field = |p: Vec3| last.distance(p);
    let mut raw: Vec<(f32, f32, f32)> = Vec::new();
    let steps = ((last.rear - last.front) / mm(2.0)) as usize;
    for i in 0..=steps {
        let z = last.front + (last.rear - last.front) * i as f32 / steps as f32;
        let at = vec3(last.axis(z), mm(6.0), z);
        if field(at) < 0.0 {
            raw.push((z, at.x + exit(&field, at, Vec3::X, 0.12), at.x - exit(&field, at, -Vec3::X, 0.12)));
        }
    }
    // Round both ends of the plan.
    let (z0, z1) = (raw[0].0, raw[raw.len() - 1].0);
    for r in &mut raw {
        let (near_front, near_back) = (r.0 - z0, z1 - r.0);
        let (near, cap) = if near_front < near_back { (near_front, mm(11.0)) } else { (near_back, mm(4.0)) };
        if near < cap {
            let f = (1.0 - (1.0 - near / cap).powi(2)).max(0.0).sqrt();
            let mid = (r.1 + r.2) / 2.0;
            *r = (r.0, mid + (r.1 - mid) * f, mid + (r.2 - mid) * f);
        }
    }
    raw
}

fn sole(last: &Last, d: &Design, pose: Pose) -> Vec<(&'static str, [u8; 3], Mesh, Skin)> {
    let (k, rig) = (last.rig.scale, last.rig);
    let mm = |v: f32| v * k / 1000.0;
    let plan = footprint(last, d);
    let welt = mm(d.welt + if d.upper == Upper::Geta { 5.0 } else { 0.0 }).max(mm(1.4));
    let (first, final_) = (plan[0].0 - welt, plan[plan.len() - 1].0 + welt);
    let rigid = d.upper == Upper::Geta;
    let weight = |foot: Vec3| if rigid { weights(0.0, 0.0) } else { rig.shoe(foot) };
    let shank = mm(d.sole);
    let block_z = last.rear - mm(46.0);
    let board = if rigid { mm((d.sole * 0.36).clamp(10.0, 24.0)) } else { 0.0 };
    let bottom_of = |top: f32, z: f32, after_step: bool| -> f32 {
        let free = match d.heel_shape {
            _ if rigid => top - board,
            Heel::Wedge => 0.0,
            Heel::Block => if after_step { 0.0 } else { (top - shank).max(0.0) },
            Heel::Stiletto => (top - shank).max(0.0),
        };
        let _ = z;
        free.min(top - 0.0025).max(0.0)
    };

    // Rows, closed at both ends by a round cap of the welt's size.
    let count = 72usize;
    let mut zs: Vec<f32> = (0..=count).map(|i| lerp(first, final_, (1.0 - (std::f32::consts::PI * i as f32 / count as f32).cos()) / 2.0)).collect();
    let stepped = d.heel_shape == Heel::Block && !rigid;
    if stepped {
        zs.push(block_z);
        zs.push(block_z);
        zs.sort_by(|a, b| a.total_cmp(b));
    }
    let edge_at = |z: f32| -> Option<(f32, f32)> {
        let mut best: Option<(f32, f32)> = None;
        for &(pz, xi, xo) in &plan {
            let dz = (z - pz).abs();
            if dz < welt {
                let r = (welt * welt - dz * dz).sqrt();
                best = Some(match best {
                    None => (xi + r, xo - r),
                    Some((a, b)) => (a.max(xi + r), b.min(xo - r)),
                });
            }
        }
        best
    };
    let mut rows: Vec<Row> = Vec::new();
    let mut seen_block = 0;
    for &z in &zs {
        let Some((xi, xo)) = edge_at(z) else { continue };
        let mid = (xi + xo) / 2.0;
        // Close the ends to a point.
        let end = ((z - first).min(final_ - z) / mm(0.9)).clamp(0.0, 1.0);
        let (xi, xo) = (mid + (xi - mid) * end, mid + (xo - mid) * end);
        let foot = vec3(mid, 0.0, z);
        let w = weight(foot);
        let q = rig.posed(foot, &w, pose);
        let top = q.y;
        let after = stepped && (z > block_z || (z == block_z && {
            seen_block += 1;
            seen_block == 2
        }));
        rows.push(Row { z, zw: q.z, xi, xo, top, bottom: bottom_of(top, z, after), w });
    }

    // Worn place and normal to bind ones.
    let mut mid_mesh = Mesh::default();
    let mut mid_w: Vec<Weights> = Vec::new();
    let mut out_mesh = Mesh::default();
    let mut out_w: Vec<Weights> = Vec::new();
    let unpose = |p: Vec3, n: Vec3, w: &Weights| -> (Vec3, Vec3) {
        let (m, _) = rig.movement(w, pose);
        (rig.unposed(p, w, pose), (m.inverse() * n).normalize_or(Vec3::Y))
    };
    // Runs of rows between steps.
    let mut runs: Vec<&[Row]> = Vec::new();
    let mut from = 0;
    for i in 1..rows.len() {
        if (rows[i].z - rows[i - 1].z).abs() < 1e-7 {
            runs.push(&rows[from..i]);
            from = i;
        }
    }
    runs.push(&rows[from..]);
    let band = |r: &Row| ((r.top - r.bottom) * 0.38).min(mm(7.5)).max(0.0);
    for run in &runs {
        let n = run.len();
        if n < 2 {
            continue;
        }
        // Outward direction of the outline at each row.
        let tangent = |i: usize, side: f32| {
            let (a, b) = (&run[i.saturating_sub(2)], &run[(i + 2).min(n - 1)]);
            let (ax_, bx) = if side > 0.0 { (a.xi, b.xi) } else { (a.xo, b.xo) };
            vec3(bx - ax_, 0.0, b.zw - a.zw).normalize_or(Vec3::Z)
        };
        let outward = |i: usize, side: f32| {
            let t = tangent(i, side);
            if side > 0.0 { vec3(t.z, 0.0, -t.x) } else { vec3(-t.z, 0.0, t.x) }
        };
        // Strips: (mesh to add to, point a, point b) for each row.
        type At<'a> = Box<dyn Fn(usize) -> (Vec3, Vec3) + 'a>;
        let strips: Vec<(bool, At, At)> = vec![
            // Top.
            (false, Box::new(|i| (vec3(run[i].xi, run[i].top, run[i].zw), Vec3::Y)), Box::new(|i| (vec3(run[i].xo, run[i].top, run[i].zw), Vec3::Y))),
            // Walls, upper half then lower.
            (false, Box::new(|i| (vec3(run[i].xi, run[i].top, run[i].zw), outward(i, 1.0))), Box::new(|i| (vec3(run[i].xi, run[i].bottom + band(&run[i]), run[i].zw), outward(i, 1.0)))),
            (false, Box::new(|i| (vec3(run[i].xo, run[i].top, run[i].zw), outward(i, -1.0))), Box::new(|i| (vec3(run[i].xo, run[i].bottom + band(&run[i]), run[i].zw), outward(i, -1.0)))),
            (true, Box::new(|i| (vec3(run[i].xi, run[i].bottom + band(&run[i]), run[i].zw), outward(i, 1.0))), Box::new(|i| (vec3(run[i].xi, run[i].bottom, run[i].zw), outward(i, 1.0)))),
            (true, Box::new(|i| (vec3(run[i].xo, run[i].bottom + band(&run[i]), run[i].zw), outward(i, -1.0))), Box::new(|i| (vec3(run[i].xo, run[i].bottom, run[i].zw), outward(i, -1.0)))),
            (true, Box::new(|i| (vec3(run[i].xi, run[i].bottom, run[i].zw), -Vec3::Y)), Box::new(|i| (vec3(run[i].xo, run[i].bottom, run[i].zw), -Vec3::Y))),
        ];
        for (low, a, b) in &strips {
            let (mesh, w) = if *low { (&mut out_mesh, &mut out_w) } else { (&mut mid_mesh, &mut mid_w) };
            let first = mesh.positions.len() as u32;
            for i in 0..n {
                for edge in [a(i), b(i)] {
                    let (p, nn) = unpose(edge.0, edge.1, &run[i].w);
                    mesh.push(p, nn);
                    w.push(run[i].w);
                }
            }
            for i in 0..n - 1 {
                let c = first + 2 * i as u32;
                mesh.quad(c, c + 1, c + 3, c + 2);
            }
        }
    }
    // The step's face, where a block heel begins.
    if stepped {
        for i in 1..rows.len() {
            if (rows[i].z - rows[i - 1].z).abs() < 1e-7 {
                let (a, b) = (&rows[i - 1], &rows[i]);
                let face = [vec3(a.xi, a.bottom, a.zw), vec3(a.xo, a.bottom, a.zw), vec3(b.xo, b.bottom, b.zw), vec3(b.xi, b.bottom, b.zw)];
                let first = out_mesh.positions.len() as u32;
                for (j, p) in face.iter().enumerate() {
                    let w = if j < 2 { a.w } else { b.w };
                    let (pp, nn) = unpose(*p, -Vec3::Z, &w);
                    out_mesh.push(pp, nn);
                    out_w.push(w);
                }
                out_mesh.quad(first, first + 1, first + 2, first + 3);
            }
        }
    }
    let mut result: Vec<(&'static str, [u8; 3], Mesh, Skin)> = Vec::new();
    result.push(("sole", d.sole_color, mid_mesh, Skin::Given(mid_w)));
    result.push(("outsole", shade(d.sole_color, 0.62), out_mesh, Skin::Given(out_w)));

    if d.heel_shape == Heel::Stiletto && !rigid {
        // A tapered spike under the back of the foot, standing straight on the floor.
        let w = weights(0.0, 0.0);
        let (r_top, r_tip) = (mm(14.5), mm(6.0));
        // The post stands under the back of the counter: its back face is the counter's.
        let rear_worn = [0.0f32, 0.01, 0.02, 0.03].iter().map(|&y| rig.posed(vec3(rig.ankle.x, y * k, last.back_at(y * k)), &w, pose).z).fold(f32::MIN, f32::max);
        let z_centre = rear_worn - r_top * 1.1;
        let z0 = last.rear - (rear_worn - z_centre);
        let mut at = rig.posed(vec3(rig.ankle.x, 0.0, z0), &w, pose);
        at.z = z_centre;
        let top = (at.y - shank).max(mm(8.0));
        let rings = 12;
        let sides = 14;
        let mut m = Mesh::default();
        let mut ws = Vec::new();
        let ring = |y: f32| -> f32 {
            let t = (1.0 - y / top).clamp(0.0, 1.0);
            lerp(r_tip, r_top, smooth(0.0, 1.0, t.powf(1.6)))
        };
        let point = |y: f32, a: f32, r: f32| vec3(at.x + a.cos() * r, y, at.z + a.sin() * r * 1.1);
        let first = m.positions.len() as u32;
        for i in 0..=rings {
            let y = top * (1.0 - i as f32 / rings as f32) + 0.0;
            let y = y.max(0.0);
            let r = ring(y);
            for j in 0..sides {
                let a = j as f32 / sides as f32 * std::f32::consts::TAU;
                let out = vec3(a.cos(), 0.0, a.sin());
                let (p, n) = unpose(point(y, a, r), out, &w);
                m.push(p, n);
                ws.push(w);
            }
        }
        for i in 0..rings {
            for j in 0..sides {
                let id = |i: u32, j: u32| first + i * sides as u32 + j % sides as u32;
                m.quad(id(i as u32, j as u32), id(i as u32, j as u32 + 1), id(i as u32 + 1, j as u32 + 1), id(i as u32 + 1, j as u32));
            }
        }
        let centre = m.positions.len() as u32;
        let (p, n) = unpose(vec3(at.x, 0.0, at.z), -Vec3::Y, &w);
        m.push(p, n);
        ws.push(w);
        let base = first + rings as u32 * sides as u32;
        // The tip's flat bottom: its rim gets its own downward normals.
        let rim: Vec<u32> = (0..sides)
            .map(|j| {
                let a = j as f32 / sides as f32 * std::f32::consts::TAU;
                let (p, n) = unpose(point(0.0, a, ring(0.0)), -Vec3::Y, &w);
                ws.push(w);
                m.push(p, n)
            })
            .collect();
        let _ = base;
        for j in 0..sides {
            m.tri(centre, rim[j], rim[(j + 1) % sides]);
        }
        result.push(("heel", d.color, m, Skin::Given(ws)));
    }
    if rigid {
        // Two teeth under the board.
        let ax = rig.ankle.x;
        let half = plan.iter().map(|p| (p.1 - p.2) / 2.0).fold(0.0f32, f32::max) - mm(4.0);
        let high = rows.iter().map(|r| r.bottom).fold(f32::MAX, f32::min).max(0.0);
        let _ = high;
        let board_bottom = d.sole * k / 1000.0 - board;
        let w = weights(0.0, 0.0);
        let mut m = Mesh::default();
        let mut ws = Vec::new();
        for z in [rig.ball.z + mm(4.0), mm(18.0)] {
            let (lo, hi) = (vec3(ax - half, 0.0, z - mm(10.0)), vec3(ax + half, board_bottom + mm(1.0), z + mm(10.0)));
            for (axis, sign) in [(0, 1.0f32), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)] {
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let corner = |a: f32, b: f32| {
                    let mut p = Vec3::ZERO;
                    p[axis] = if sign > 0.0 { hi[axis] } else { lo[axis] };
                    p[u] = lerp(lo[u], hi[u], a);
                    p[v] = lerp(lo[v], hi[v], b);
                    p
                };
                let first = m.positions.len() as u32;
                for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let (p, nn) = unpose(corner(a, b), n, &w);
                    m.push(p, nn);
                    ws.push(w);
                }
                m.quad(first, first + 1, first + 2, first + 3);
            }
        }
        result.push(("teeth", shade(d.sole_color, 0.78), m, Skin::Given(ws)));
    }
    result
}
