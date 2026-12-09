//! The hands of the assembled body: palm, pads, five fingers and the wrist as one closed surface
//! for each hand, made on the T-pose skeleton and skinned to the forearm, hand and finger bones.
//!
//! A distance field in the left hand's own frame, meshed finely:
//! - the palm a wedge, thickest at the heel and on the thumb's side, thinner toward the knuckles
//!   and the little finger's edge (the blade), domed across the back; its knuckle line is an arch
//!   with the middle finger furthest out, and the palm's side runs on past the knuckles to the
//!   finger creases;
//! - the thenar, round the thumb's first bone, and the hypothenar along the blade: the two pads of
//!   the palm, and small knuckle heads on the back;
//! - four fingers of three tapering segments a little flatter than round, and a thumb whose nail
//!   is turned out of the palm's plane toward the front;
//! - for a short way above the wrist the forearm's own surface, so the hand grows out of it. The
//!   body's arm is cut inside that stretch ([`BODY_CUT`]), where both are on the forearm alone.
//!
//! The wrist hands the skin from forearm to hand over a band a third of the palm's length wide,
//! so a bent wrist arcs rather than folds; at the knuckles the band is slanted, the back staying
//! with the hand (the knuckles stand out in a fist) and the palm's side moving with the finger.

use super::body::{self, COUNT, finger, top_four};
use glam::{Vec3, vec3};
use tametsume_character::curve::smooth;
use tametsume_character::figure::{self, Loft};

/// Metres before the wrist joint, on a standard hand, where the body's arm ends.
pub const BODY_CUT: f32 = 0.015;
/// Metres before the wrist joint where the hand's surface begins, inside the forearm.
const START: f32 = 0.036;
/// Grid step and shortest edge of the hand's mesh, metres on a standard hand.
const STEP: f32 = 0.0014;
const EDGE: f32 = 0.0036;

/// Radii, millimetres on a standard hand, at the knuckle, the middle and last joints and the
/// tip: thumb (its root, knuckle, joint, tip), index, middle, ring, little.
const RADII: [[f32; 4]; 5] = [
    [9.5, 8.0, 7.0, 6.0],
    [6.0, 5.5, 5.0, 4.5],
    [6.2, 5.7, 5.1, 4.6],
    [5.8, 5.3, 4.8, 4.3],
    [5.1, 4.6, 4.2, 3.8],
];
/// Thickness of a finger over its width.
const FLAT: f32 = 0.86;

fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

fn ellipsoid(q: Vec3, centre: Vec3, axes: [Vec3; 3], radii: Vec3) -> f32 {
    let v = q - centre;
    let p = vec3(v.dot(axes[0]), v.dot(axes[1]), v.dot(axes[2])) / radii;
    let l = p.length();
    if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (p / radii).length() }
}

/// A tapered rod from `a` to `b`, radii `ra` and `rb`, its section flattened along `up`.
fn rod(q: Vec3, a: Vec3, b: Vec3, ra: f32, rb: f32, up: Vec3) -> f32 {
    let ab = b - a;
    let t = ((q - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0);
    let v = q - a.lerp(b, t);
    let h = v.dot(up);
    let side = v - up * h;
    let r = ra + (rb - ra) * t;
    (side.length_squared() + (h / FLAT).powi(2)).sqrt() - r
}

/// Unsigned distance to the triangle `a b c`.
fn triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f32 {
    let (ba, pa, cb, pb, ac, pc) = (b - a, p - a, c - b, p - b, a - c, p - c);
    let n = ba.cross(ac);
    let side = |e: Vec3, q: Vec3| e.cross(n).dot(q).signum();
    let edge = |e: Vec3, q: Vec3| (e * (e.dot(q) / e.length_squared()).clamp(0.0, 1.0) - q).length_squared();
    let d2 = if side(ba, pa) + side(cb, pb) + side(ac, pc) < 2.0 {
        edge(ba, pa).min(edge(cb, pb)).min(edge(ac, pc))
    } else {
        n.dot(pa) * n.dot(pa) / n.length_squared()
    };
    d2.sqrt()
}

/// One digit in the hand's frame: its joints and tip, radii, and the way its back faces.
struct Digit {
    at: [Vec3; 4],
    r: [f32; 4],
    up: [Vec3; 3],
}

impl Digit {
    fn distance(&self, q: Vec3) -> f32 {
        let mut d = f32::MAX;
        for k in 0..3 {
            d = d.min(rod(q, self.at[k], self.at[k + 1], self.r[k], self.r[k + 1], self.up[k]));
        }
        d
    }

    fn axis(&self, k: usize) -> Vec3 {
        (self.at[k + 1] - self.at[k]).normalize()
    }
}

/// The left hand, in its own frame: x from the wrist toward the middle knuckle, y out of the
/// back of the hand, z toward the little finger. Metres.
pub struct Hand<'a> {
    wrist: Vec3,
    axes: [Vec3; 3],
    /// Millimetres of a standard hand, in metres of this one.
    mm: f32,
    digits: [Digit; 5],
    arm: &'a Loft,
}

impl<'a> Hand<'a> {
    /// The left hand on the T-pose skeleton `j`, with the forearm `arm` (the figure's arm loft).
    pub fn new(j: &[Vec3; COUNT], arm: &'a Loft) -> Hand<'a> {
        let wrist = j[body::L_HAND];
        let size = wrist.distance(j[finger(0, 2, 0)]) / 0.067;
        let along = (j[finger(0, 2, 0)] - wrist).normalize();
        let back = (Vec3::Y - along * along.y).normalize();
        let axes = [along, back, along.cross(back).normalize() * if along.x < 0.0 { -1.0 } else { 1.0 }];
        let mm = 0.001 * size;
        let local = |p: Vec3| {
            let v = p - wrist;
            vec3(v.dot(axes[0]), v.dot(axes[1]), v.dot(axes[2]))
        };
        let digits = std::array::from_fn(|d| {
            let joint = |k: usize| local(j[finger(0, d, k)]);
            let (a, b, c) = (joint(0), joint(1), joint(2));
            let r = RADII[d].map(|v| v * mm);
            if d == 0 {
                // The thumb: from its root by the wrist, inside the ball of the thumb, to the tip.
                let tip = c + (c - b).normalize() * b.distance(c) * 0.7;
                let along = (c - b).normalize();
                // Away from the fingers in the palm's plane, then the nail turned half that way.
                let out = vec3(along.z, 0.0, -along.x).normalize();
                let out = if out.z > 0.0 { -out } else { out };
                let nail = (Vec3::Y * 0.64 + out * 0.77).normalize();
                let nail = (nail - along * nail.dot(along)).normalize();
                Digit { at: [a, b, c, tip], r, up: [Vec3::Y, nail, nail] }
            } else {
                let tip = c + (c - b).normalize() * b.distance(c) * 0.8;
                Digit { at: [a, b, c, tip], r, up: [Vec3::Y; 3] }
            }
        });
        Hand { wrist, axes, mm, digits, arm }
    }

    fn local(&self, p: Vec3) -> Vec3 {
        let v = p - self.wrist;
        vec3(v.dot(self.axes[0]), v.dot(self.axes[1]), v.dot(self.axes[2]))
    }

    fn world(&self, q: Vec3) -> Vec3 {
        self.wrist + self.axes[0] * q.x + self.axes[1] * q.y + self.axes[2] * q.z
    }

    /// The knuckle line: how far out the palm's back reaches at `z`.
    fn knuckle_x(&self, z: f32) -> f32 {
        let line: Vec<(f32, f32)> = (1..5).map(|d| (self.digits[d].at[0].z, self.digits[d].at[0].x)).collect();
        if z <= line[0].0 {
            return line[0].1;
        }
        for w in line.windows(2) {
            if z <= w[1].0 {
                return w[0].1 + (w[1].1 - w[0].1) * (z - w[0].0) / (w[1].0 - w[0].0);
            }
        }
        line[3].1
    }

    /// The palm alone: a wedge-shaped, domed slab from the heel to the knuckles.
    fn palm(&self, q: Vec3) -> f32 {
        let m = self.mm;
        let k = self.knuckle_x(q.z);
        let f = (q.x / k).clamp(0.0, 1.0);
        // Its middle drifts toward the little finger, as the knuckles lie; the heel is the wrist's.
        let centre = 5.0 * m * smooth(0.0, 0.6, f);
        let half = 31.0 * m * (0.76 + 0.24 * smooth(0.0, 0.32, f));
        let across = ((q.z - centre) / half).clamp(-1.0, 1.0);
        let thumb_side = smooth(0.0, -1.0, across);
        let blade = smooth(0.0, 1.0, across);
        // Half thicknesses: the back domed across, the palm's side thicker by the thumb.
        let back = m * (9.0 - 1.8 * f) * (1.0 + 0.10 * (1.0 - across * across)) * (1.0 - 0.14 * blade);
        let front = m * (10.5 - 3.0 * f) * (1.0 + 0.16 * thumb_side) * (1.0 - 0.12 * blade);
        let r = figure::reach([back, front, half, half], q.y, q.z - centre, 2.6);
        let section = (q.y * q.y + (q.z - centre).powi(2)).sqrt() - r;
        // The palm's side reaches on past the knuckles to the creases at the fingers' roots.
        let palm_side = smooth(0.0, -1.0, q.y / (7.0 * m));
        let end = q.x - (k + m * (1.5 + 5.5 * palm_side));
        let heel = -4.0 * m - q.x;
        smax(smax(section, end, 6.0 * m), heel, 3.0 * m)
    }

    /// The hand without the forearm: palm, pads, knuckles, fingers and thumb.
    fn bare(&self, q: Vec3) -> f32 {
        let m = self.mm;
        let thumb = &self.digits[0];
        let mut palm = self.palm(q);
        // The ball of the thumb: round its first bone, swelling toward the palm's middle.
        let (root, knuckle) = (thumb.at[0], thumb.at[1]);
        let along = (knuckle - root).normalize();
        let inward = (Vec3::Z - along * along.z).normalize();
        let down = along.cross(inward).normalize();
        let down = if down.y > 0.0 { -down } else { down };
        let ball = ellipsoid(q, root.lerp(knuckle, 0.42) + inward * 6.5 * m + down * 3.0 * m, [along, inward, down], vec3(19.0, 12.0, 9.5) * m);
        let base = rod(q, root, knuckle, thumb.r[0], thumb.r[1], Vec3::Y);
        palm = smin(palm, smin(ball, base, 4.0 * m), 9.0 * m);
        // The web between the thumb and the index: it runs from the thumb's knuckle to halfway
        // along the index's bone, so the thumb leaves the hand there and not at the wrist.
        let index = self.digits[1].at[0];
        let web = triangle(q, root.lerp(knuckle, 0.3) + Vec3::Z * 6.0 * m, knuckle + along * 2.0 * m, vec3(index.x * 0.52, -2.5 * m, index.z + 2.0 * m)) - 4.2 * m;
        palm = smin(palm, web, 5.0 * m);
        // The blade's pad, along the little finger's edge on the palm's side.
        let little = self.digits[4].at[0];
        let pad = ellipsoid(q, vec3(little.x * 0.5, -5.0 * m, little.z - 5.0 * m), [Vec3::X, Vec3::Y, Vec3::Z], vec3(24.0, 7.5, 9.0) * m);
        palm = smin(palm, pad, 6.0 * m);
        // Knuckle heads on the back.
        let mut heads = f32::MAX;
        for d in 1..5 {
            let at = self.digits[d].at[0];
            heads = heads.min(ellipsoid(q, at + vec3(-1.0, 5.6, 0.0) * m, [Vec3::X, Vec3::Y, Vec3::Z], vec3(5.0, 3.0, 4.8) * m * self.digits[d].r[0] / (6.0 * m)));
        }
        palm = smin(palm, heads, 2.5 * m);
        // Fingers each on their own, each melted into the palm; the thumb onto its ball.
        let mut fingers = f32::MAX;
        for d in 1..5 {
            let digit = &self.digits[d];
            let into = rod(q, digit.at[0] - digit.axis(0) * 8.0 * m, digit.at[0], digit.r[0], digit.r[0], Vec3::Y);
            fingers = fingers.min(digit.distance(q).min(into));
        }
        let free = {
            let mut d = f32::MAX;
            for k in 1..3 {
                d = d.min(rod(q, thumb.at[k], thumb.at[k + 1], thumb.r[k], thumb.r[k + 1], thumb.up[k]));
            }
            d
        };
        smin(smin(palm, free, 5.0 * m), fingers, 4.5 * m)
    }

    /// Distance to the hand's surface at a world point, negative inside.
    pub fn distance(&self, p: Vec3) -> f32 {
        let q = self.local(p);
        let m = self.mm;
        let start = -START * m * 1000.0;
        // Where it begins inside the forearm it is drawn in a little, below the body's coarser
        // skin, then runs on the forearm's own surface.
        let tuck = 0.0018 * smooth(start + 6.0 * m, start, q.x);
        let forearm = self.arm.distance(p).max(q.x - 3.0 * m) + tuck;
        let d = smin(forearm, self.bare(q), 8.0 * m);
        d.max(start - q.x)
    }

    fn bounds(&self) -> (Vec3, Vec3) {
        let m = self.mm;
        let tip = self.digits.iter().map(|d| d.at[3].x).fold(0.0, f32::max);
        let thumb = self.digits[0].at[3].z.min(-30.0 * m);
        let corners = [vec3(-(START * 1000.0 + 4.0) * m, -32.0 * m, thumb - 12.0 * m), vec3(tip + 9.0 * m, 26.0 * m, 48.0 * m)];
        let mut low = Vec3::MAX;
        let mut high = Vec3::MIN;
        for i in 0..8 {
            let c = vec3(corners[i & 1].x, corners[i >> 1 & 1].y, corners[i >> 2 & 1].z);
            let p = self.world(c);
            low = low.min(p);
            high = high.max(p);
        }
        (low, high)
    }

    /// The bones and weights of a point of the left hand's skin (left bones).
    pub fn weights(&self, p: Vec3) -> [(u8, f32); 4] {
        let q = self.local(p);
        let m = self.mm;
        let mut w = [0.0f32; COUNT];
        // Each digit's reach over the point on its own (`b0`), then, where several reach, shares by
        // nearness: the skin between two fingers is split between them. A digit that does not
        // reach a point takes no share of it, so nothing jumps where the nearest digit changes.
        let near: [f32; 5] = std::array::from_fn(|d| self.digits[d].distance(q));
        let closest = near.iter().copied().fold(f32::MAX, f32::min);
        let pull: [f32; 5] = near.map(|d| (-(d - closest) / (3.0 * m)).exp());
        // The palm's side moves with the finger from the crease, the back stays with the hand.
        let palm_side = smooth(0.2, -0.8, q.y / (6.0 * m));
        let mut parts = [(0.0f32, 0.0f32, 0.0f32); 5];
        for (d, digit) in self.digits.iter().enumerate() {
            let t = |k: usize| {
                let axis = if k == 0 { digit.axis(0) } else { (digit.axis(k - 1) + digit.axis(k)).normalize() };
                (q - digit.at[k]).dot(axis)
            };
            let (b0, b1, b2) = if d == 0 {
                // The thumb's first bone carries the ball of the thumb but not its root.
                let (root, knuckle) = (digit.at[0], digit.at[1]);
                let along = ((q - root).dot(knuckle - root) / root.distance_squared(knuckle)).clamp(-0.5, 1.5);
                let core = rod(q, root, knuckle, 0.0, 0.0, Vec3::Y);
                // Wide: the thumb's root turns far, and the skin over the palm takes up the stretch.
                let ball = smooth(40.0 * m, 6.0 * m, core) * smooth(-0.1, 0.6, along);
                let beyond = smooth(-16.0 * m, 2.0 * m, t(1));
                let b1 = smooth(-5.0 * m, 5.0 * m, t(1) - 2.0 * m * palm_side);
                let b2 = smooth(-4.0 * m, 4.0 * m, t(2) - 1.5 * m * palm_side);
                ((ball * 0.85).max(beyond * smooth(14.0 * m, 5.0 * m, near[0])), b1, b2)
            } else {
                let r = digit.r;
                let b0 = smooth(-0.8 * r[0], 0.8 * r[0], t(0) - 0.4 * r[0] - 4.0 * m * palm_side) * smooth(16.0 * m, 6.0 * m, near[d]);
                let b1 = smooth(-0.6 * r[1], 0.6 * r[1], t(1) - 0.5 * r[1] * palm_side);
                let b2 = smooth(-0.6 * r[2], 0.6 * r[2], t(2) - 0.5 * r[2] * palm_side);
                (b0, b1, b2)
            };
            parts[d] = (b0, b1, b2);
        }
        let reach = parts.iter().map(|p| p.0).fold(0.0, f32::max);
        let claim: f32 = (0..5).map(|d| parts[d].0 * pull[d]).sum();
        let mut fingers = 0.0;
        if claim > 1e-6 {
            for (d, &(b0, b1, b2)) in parts.iter().enumerate() {
                let own = reach * b0 * pull[d] / claim;
                w[finger(0, d, 0)] += own * (1.0 - b1);
                w[finger(0, d, 1)] += own * b1 * (1.0 - b2);
                w[finger(0, d, 2)] += own * b1 * b2;
                fingers += own;
            }
        }
        // The wrist: forearm to hand over a wide band, centred a little past the joint.
        let hand = smooth(-13.0 * m, 15.0 * m, q.x);
        for v in w.iter_mut() {
            *v *= hand;
        }
        w[body::L_HAND] = hand * (1.0 - fingers);
        w[body::L_LOWER_ARM] = 1.0 - hand;
        top_four(&w)
    }

    fn normal(&self, p: Vec3) -> Vec3 {
        let h = 0.0004;
        let d = |v: Vec3| self.distance(p + v) - self.distance(p - v);
        vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y)
    }
}

/// How far out from the middle (|x|) the body's arms are cut, on the T-pose skeleton `j`.
pub fn arm_cut(j: &[Vec3; COUNT]) -> f32 {
    let size = j[body::L_HAND].distance(j[finger(0, 2, 0)]) / 0.067;
    j[body::L_HAND].x.abs() - BODY_CUT * size
}

/// The forearm's own outward direction at `p`, either side: the arm with no cut and no hand.
pub fn forearm_normal(arm: &Loft, p: Vec3) -> Vec3 {
    let q = vec3(-p.x.abs(), p.y, p.z);
    let h = 0.0008;
    let d = |v: Vec3| arm.distance(q + v) - arm.distance(q - v);
    let n = vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y);
    if p.x > 0.0 { vec3(-n.x, n.y, n.z) } else { n }
}

/// Both hands: positions, normals, triangles and weights, the right the left mirrored.
pub fn hands(j: &[Vec3; COUNT], arm: &Loft) -> Hands {
    let hand = Hand::new(j, arm);
    let (faces, _) = figure::march(&|p| hand.distance(p), hand.bounds(), STEP * hand.mm * 1000.0);
    let mut soup = body::weld(&faces);
    body::decimate(&mut soup, EDGE * hand.mm * 1000.0);
    // The end that starts inside the forearm keeps the forearm's normals and draws no outline,
    // or its rim would show as a line round the arm.
    let start = -START * hand.mm * 1000.0;
    let normals: Vec<Vec3> = soup.p.iter().map(|&p| if hand.local(p).x < start + 0.006 { forearm_normal(arm, p) } else { hand.normal(p) }).collect();
    let outline: Vec<f32> = soup.p.iter().map(|&p| if hand.local(p).x < start + 0.0008 { 0.0 } else { 1.0 }).collect();
    let weights: Vec<[(u8, f32); 4]> = soup.p.iter().map(|&p| hand.weights(p)).collect();
    let n = soup.p.len() as u32;
    let mut positions = soup.p.clone();
    let mut all_normals = normals.clone();
    let mut all_weights = weights.clone();
    let mut all_outline = outline.clone();
    all_outline.extend(outline);
    let mut indices: Vec<u32> = soup.t.iter().flatten().copied().collect();
    // The right hand: mirrored, its triangles turned back the right way out.
    let right = |b: u8| -> u8 {
        let b = b as usize;
        let r = match b {
            body::L_LOWER_ARM => body::R_LOWER_ARM,
            body::L_HAND => body::R_HAND,
            b if (body::BODY..body::BODY + 15).contains(&b) => b + 15,
            b => b,
        };
        r as u8
    };
    let mirror = |v: Vec3| vec3(-v.x, v.y, v.z);
    positions.extend(soup.p.iter().map(|&p| mirror(p)));
    all_normals.extend(normals.iter().map(|&v| mirror(v)));
    all_weights.extend(weights.iter().map(|w| w.map(|(b, x)| (right(b), x))));
    indices.extend(soup.t.iter().flat_map(|t| [t[0] + n, t[2] + n, t[1] + n]));
    Hands { positions, normals: all_normals, indices, weights: all_weights, outline: all_outline }
}

/// Both hands' surface.
pub struct Hands {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub weights: Vec<[(u8, f32); 4]>,
    /// Outline width multiplier: none on the end hidden in the forearm.
    pub outline: Vec<f32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standard() -> ([Vec3; COUNT], tametsume_character::figure::Mannequin) {
        let preset = figure::preset("standard").unwrap();
        let points = figure::resolve(preset, &Default::default()).unwrap();
        let (m, _, j) = body::t_pose(preset, &points);
        (j, m)
    }

    #[test]
    fn the_hand_is_one_closed_surface_with_a_palm_of_real_thickness() {
        let (j, m) = standard();
        let made = hands(&j, &m.lofts[1]);
        let (p, i, w) = (made.positions, made.indices, made.weights);
        assert_eq!(body::open_edges(&p, &i), 0);
        assert!(w.iter().all(|w| (w.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-3));
        let hand = Hand::new(&j, &m.lofts[1]);
        // Through the middle of the palm, back to front: a slab, not a paddle.
        let middle = j[body::L_HAND].lerp(j[finger(0, 2, 0)], 0.5) + Vec3::Z * 0.004;
        let thick = (-40..40).map(|k| middle + Vec3::Y * k as f32 * 0.0005).filter(|&p| hand.distance(p) < 0.0).count() as f32 * 0.0005;
        let palm = j[body::L_HAND].distance(j[finger(0, 2, 0)]);
        assert!(thick > 0.24 * palm && thick < 0.4 * palm, "palm {thick} thick on {palm}");
        // The fingers stand apart: between the middle and ring fingers' middle joints is air.
        let gap = j[finger(0, 2, 1)].lerp(j[finger(0, 3, 1)], 0.5);
        assert!(hand.distance(gap) > 0.0);
    }
}
