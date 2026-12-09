//! A hand: palm, pads, five fingers and the wrist as one closed surface, from a distance field in
//! the hand's own frame, for any body that sets it on a wrist (the assembled model's T-pose hand,
//! the cage body's hanging one). Its joints are the motion tool's finger table, so the skin
//! follows the bones the clips turn.
//!
//! What the field is made of:
//! - the palm a wedge, thickest at the heel and on the thumb's side, thinner toward the knuckles
//!   and the little finger's edge (the blade), domed across the back; its knuckle line is an arch
//!   with the middle finger furthest out, and the palm's side runs on past the knuckles to the
//!   finger creases;
//! - the thenar, round the thumb's first bone, and the hypothenar along the blade: the two pads of
//!   the palm, and small knuckle heads on the back;
//! - four fingers of three tapering segments a little flatter than round, and a thumb whose nail
//!   is turned out of the palm's plane toward the front;
//! - for a short way above the wrist the forearm's own surface (a field the body gives), so the
//!   hand grows out of it; the body's arm may end inside that stretch.
//!
//! [`Hand::weights`] hands the wrist's skin from forearm to hand over a band a third of the
//! palm's length wide, so a bent wrist arcs rather than folds; at the knuckles the band is
//! slanted, the back staying with the hand (the knuckles stand out in a fist) and the palm's side
//! moving with the finger.

use crate::curve::smooth;
use crate::figure::{self, Face};
use glam::{Quat, Vec3, vec3};
use std::collections::HashMap;

/// Metres before the wrist joint, on a standard hand, where the hand's surface begins, inside
/// the forearm.
pub const START: f32 = 0.036;
/// Metres from the wrist to the middle knuckle of the standard hand the numbers here are for.
pub const PALM: f32 = 0.067;

/// Where each finger joint sits from the left wrist of a T-pose (palm down, fingers toward -X,
/// thumb toward -Z) when the hand is [`PALM`] from wrist to middle knuckle: thumb, index, middle,
/// ring, little, three joints each. The motion tool's own table.
pub const FINGERS: [[f32; 3]; 15] = [
    [-0.008, -0.010, -0.015], [-0.040, -0.013, -0.043], [-0.062, -0.013, -0.060],
    [-0.065, 0.0, -0.020], [-0.097, 0.0, -0.020], [-0.118, 0.0, -0.020],
    [-0.067, 0.0, -0.002], [-0.102, 0.0, -0.002], [-0.124, 0.0, -0.002],
    [-0.065, 0.0, 0.015], [-0.097, 0.0, 0.015], [-0.118, 0.0, 0.015],
    [-0.061, 0.0, 0.030], [-0.088, 0.0, 0.030], [-0.105, 0.0, 0.030],
];

/// The anime hand's fingers against the motion tool's table: past the knuckles the four fingers
/// are this share as long, and the thumb past its root [`THUMB_LENGTH`] (an anime hand is
/// drawn with shorter, softer fingers than a real adult's; research_notes/character/benchmark.md).
pub const LENGTH: f32 = 0.88;
pub const THUMB_LENGTH: f32 = 0.92;
/// Degrees each finger (index to little) leans in toward the middle finger about its knuckle,
/// so the four lie together at rest rather than fanned; a gesture spreads them. A hand whose
/// fingers have bones takes only part of it ([`table`]): fingers meshed touching tear and
/// clump where they curl together.
const GATHER: [f32; 4] = [3.0, 0.0, -3.0, -6.0];

/// The motion tool's table ([`FINGERS`]) made an anime hand: the same knuckles, the fingers
/// shorter ([`LENGTH`]) and gathered in by `gather` of [`GATHER`]. Where the bones of a body's hand go.
pub fn table(gather: f32) -> [[f32; 3]; 15] {
    let mut out = FINGERS;
    for d in 0..5 {
        let root = Vec3::from(FINGERS[d * 3]);
        let share = if d == 0 { THUMB_LENGTH } else { LENGTH };
        let (sin, cos) = if d == 0 { (0.0, 1.0) } else { (GATHER[d - 1] * gather).to_radians().sin_cos() };
        for k in 1..3 {
            let v = (Vec3::from(FINGERS[d * 3 + k]) - root) * share;
            // The table runs toward -x: leaning toward +z (the little finger) turns -x into +z.
            let v = vec3(v.x * cos + v.z * sin, v.y, -v.x * sin + v.z * cos);
            out[d * 3 + k] = (root + v).to_array();
        }
    }
    out
}

/// The finger joints of a hand at `wrist` whose middle knuckle is `palm` metres along `along`,
/// the back facing `back` and the little finger toward `little`: the motion tool's table, the
/// four fingers bent toward the palm by `curl` of a fist (0 straight, 0.2 a hand at rest).
pub fn joints(wrist: Vec3, along: Vec3, back: Vec3, little: Vec3, palm: f32, curl: f32) -> [[Vec3; 3]; 5] {
    let size = palm / PALM;
    let table = table(0.2);
    let local: [[Vec3; 3]; 5] = std::array::from_fn(|d| {
        let mut j: [Vec3; 3] = std::array::from_fn(|k| {
            let o = table[d * 3 + k];
            vec3(-o[0], o[1], o[2]) * size
        });
        if d == 0 {
            // The thumb at rest lies in front of the index finger rather than out to the side:
            // turned in toward the fingers and down toward the palm about its root, the last
            // bone a little bent.
            let turn = |p: Vec3, pivot: Vec3, across: f32, down: f32| {
                let v = p - pivot;
                let (s, c) = across.to_radians().sin_cos();
                let v = vec3(v.x * c - v.z * s, v.y, v.x * s + v.z * c);
                let (s, c) = down.to_radians().sin_cos();
                pivot + vec3(v.x * c + v.y * s, -v.x * s + v.y * c, v.z)
            };
            let root = j[0];
            j[1] = turn(j[1], root, 110.0 * curl, 90.0 * curl);
            j[2] = turn(j[2], root, 110.0 * curl, 90.0 * curl);
            j[2] = turn(j[2], j[1], 0.0, 75.0 * curl);
        } else {
            // Curled, the fingers lean in further together, as they do toward a fist.
            let (sin, cos) = ([1.0f32, 0.1, -0.7, -1.5][d - 1] * 6.0 * curl).to_radians().sin_cos();
            let pivot = j[0];
            for p in j.iter_mut().skip(1) {
                let v = *p - pivot;
                *p = pivot + vec3(v.x * cos - v.z * sin, v.y, v.x * sin + v.z * cos);
            }
            // Each joint turns what lies past it toward the palm, as the motion tool's curl does.
            for (k, degrees) in [(0usize, 80.0f32), (1, 95.0)] {
                let (sin, cos) = (degrees * curl).to_radians().sin_cos();
                let pivot = j[k];
                for p in j.iter_mut().skip(k + 1) {
                    let v = *p - pivot;
                    *p = pivot + vec3(v.x * cos + v.y * sin, -v.x * sin + v.y * cos, v.z);
                }
            }
        }
        j
    });
    local.map(|j| j.map(|q| wrist + along * q.x + back * q.y + little * q.z))
}

/// Which way a digit's last bone runs from its last joint `c`: on from the bone before it
/// (`b` to `c`), bent on by most of the bend between the two bones before (the last joint of a
/// finger follows the middle one).
fn last(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (before, then) = ((b - a).normalize(), (c - b).normalize());
    Quat::IDENTITY.slerp(Quat::from_rotation_arc(before, then), 0.7) * then
}

/// Rounds of easing the weights along the meshed surface ([`Hand::skin`]).
const SMOOTHING: usize = 6;

/// Bones of [`Hand::weights`]: the forearm, the hand, then each digit's three joints.
pub const FOREARM: usize = 0;
pub const HAND: usize = 1;
pub fn digit_bone(digit: usize, joint: usize) -> usize {
    2 + digit * 3 + joint
}
pub const BONES: usize = 17;

/// Radii, millimetres on a standard hand, at the knuckle, the middle and last joints and the
/// tip: thumb (its root, knuckle, joint, tip), index, middle, ring, little.
/// Anime fingers: a little thicker than a real hand's and tapering less, so the tips end soft
/// and round rather than pointed.
const RADII: [[f32; 4]; 5] = [
    [9.8, 8.6, 7.9, 7.1],
    [7.7, 7.2, 6.7, 6.2],
    [7.9, 7.4, 6.8, 6.3],
    [7.4, 6.9, 6.4, 5.9],
    [6.6, 6.1, 5.7, 5.3],
];
/// Thickness of a finger over its width.
const FLAT: f32 = 0.9;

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

/// The hand's own frame: x from the wrist toward the middle knuckle, y out of the back of the
/// hand, z toward the little finger. Metres.
pub struct Hand<'a> {
    wrist: Vec3,
    axes: [Vec3; 3],
    /// Millimetres of a standard hand, in metres of this one.
    mm: f32,
    digits: [Digit; 5],
    /// The forearm's surface, uncut: where the hand starts it runs on this.
    forearm: Box<dyn Fn(Vec3) -> f32 + Sync + 'a>,
}

impl<'a> Hand<'a> {
    /// A hand at `wrist` whose middle knuckle is `palm` metres along `along`, its back facing
    /// `back` and its little finger toward `little`, the joints the motion tool's table. Either
    /// side: the frame says which. `forearm` is the arm's surface near the wrist.
    pub fn on_wrist(wrist: Vec3, along: Vec3, back: Vec3, little: Vec3, palm: f32, forearm: impl Fn(Vec3) -> f32 + Sync + 'a) -> Hand<'a> {
        Hand::new(wrist, joints(wrist, along, back, little, palm, 0.0), back, forearm)
    }

    /// A hand at `wrist` with these finger joints (thumb first, three each), the back of the
    /// hand facing `back`, on `forearm`.
    pub fn new(wrist: Vec3, joints: [[Vec3; 3]; 5], back: Vec3, forearm: impl Fn(Vec3) -> f32 + Sync + 'a) -> Hand<'a> {
        let knuckle = joints[2][0];
        let size = wrist.distance(knuckle) / PALM;
        let along = (knuckle - wrist).normalize();
        let back = (back - along * along.dot(back)).normalize();
        let little = joints[4][0] - joints[1][0];
        let side = along.cross(back).normalize();
        let axes = [along, back, if side.dot(little) < 0.0 { -side } else { side }];
        let mm = 0.001 * size;
        let local = |p: Vec3| {
            let v = p - wrist;
            vec3(v.dot(axes[0]), v.dot(axes[1]), v.dot(axes[2]))
        };
        let digits = std::array::from_fn(|d| {
            let joint = |k: usize| local(joints[d][k]);
            let (a, b, c) = (joint(0), joint(1), joint(2));
            let r = RADII[d].map(|v| v * mm);
            if d == 0 {
                // The thumb: from its root by the wrist, inside the ball of the thumb, to the tip.
                let tip = c + last(a, b, c) * b.distance(c) * 0.7;
                let along = (c - b).normalize();
                // Away from the fingers in the palm's plane, then the nail turned half that way.
                let out = vec3(along.z, 0.0, -along.x).normalize();
                let out = if out.z > 0.0 { -out } else { out };
                let nail = (Vec3::Y * 0.64 + out * 0.77).normalize();
                let nail = (nail - along * nail.dot(along)).normalize();
                Digit { at: [a, b, c, tip], r, up: [Vec3::Y, nail, nail] }
            } else {
                let tip = c + last(a, b, c) * b.distance(c) * 0.8;
                Digit { at: [a, b, c, tip], r, up: [Vec3::Y; 3] }
            }
        });
        Hand { wrist, axes, mm, digits, forearm: Box::new(forearm) }
    }

    /// Millimetres of the standard hand, in metres of this one.
    pub fn mm(&self) -> f32 {
        self.mm
    }

    /// A world point in the hand's frame.
    pub fn local(&self, p: Vec3) -> Vec3 {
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
        // Knuckle heads on the back: low and blended wide, a soft rise rather than four knobs
        // (an anime hand leaves the joints out; sharp ones inked as specks on the back).
        let mut heads = f32::MAX;
        for d in 1..5 {
            let at = self.digits[d].at[0];
            heads = heads.min(ellipsoid(q, at + vec3(-1.0, 5.0, 0.0) * m, [Vec3::X, Vec3::Y, Vec3::Z], vec3(5.5, 2.6, 4.8) * m * self.digits[d].r[0] / (6.0 * m)));
        }
        palm = smin(palm, heads, 5.0 * m);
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
        // Past the wrist the forearm is cut away; it is not asked there (it may be slow).
        let cut = q.x - 3.0 * m;
        let forearm = if cut > 12.0 * m { cut } else { (self.forearm)(p).max(cut) } + tuck;
        let d = smin(forearm, self.bare(q), 8.0 * m);
        d.max(start - q.x)
    }

    /// A box round the hand and its forearm's stretch.
    pub fn bounds(&self) -> (Vec3, Vec3) {
        let m = self.mm;
        let tip = self.digits.iter().map(|d| d.at[3].x).fold(0.0, f32::max);
        let thumb = self.digits[0].at[3].z.min(-30.0 * m);
        // Room for a thick forearm (a robot's) and fingers curled toward the palm.
        let low = self.digits.iter().flat_map(|d| d.at).map(|p| p.y).fold(-45.0 * m, f32::min) - 10.0 * m;
        let corners = [vec3(-(START * 1000.0 + 4.0) * m, low, (thumb - 12.0 * m).min(-45.0 * m)), vec3(tip + 9.0 * m, 45.0 * m, 58.0 * m)];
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

    /// How much each bone ([`FOREARM`], [`HAND`], [`digit_bone`]) carries a point of the skin;
    /// the shares sum to one.
    pub fn weights(&self, p: Vec3) -> [f32; BONES] {
        let q = self.local(p);
        let m = self.mm;
        let mut w = [0.0f32; BONES];
        // Each digit's reach over the point on its own (`b0`), then, where several reach, shares by
        // nearness: the skin between two fingers is split between them. A digit that does not
        // reach a point takes no share of it, so nothing jumps where the nearest digit changes.
        let near: [f32; 5] = std::array::from_fn(|d| self.digits[d].distance(q));
        let closest = near.iter().copied().fold(f32::MAX, f32::min);
        let pull: [f32; 5] = near.map(|d| (-(d - closest) / (4.5 * m)).exp());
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
                // Only on the thumb's half: the back of the hand's middle stays with the hand.
                let ball = smooth(40.0 * m, 6.0 * m, core) * smooth(-0.1, 0.6, along) * smooth(1.4, 0.95, along) * smooth(14.0 * m, -8.0 * m, q.z);
                let beyond = smooth(-16.0 * m, 2.0 * m, t(1));
                let b1 = smooth(-5.0 * m, 5.0 * m, t(1) - 2.0 * m * palm_side);
                let b2 = smooth(-4.0 * m, 4.0 * m, t(2) - 1.5 * m * palm_side);
                // The ball goes with the thumb's first bone only: past the knuckle's plane the
                // palm (the index's root) would otherwise follow the thumb's middle bone.
                let (ball, free) = (ball * 0.85, beyond * smooth(9.0 * m, 3.0 * m, near[0]));
                let b0 = ball.max(free);
                (b0, if b0 > 1e-6 { b1 * free / b0 } else { 0.0 }, b2)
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
                w[digit_bone(d, 0)] += own * (1.0 - b1);
                w[digit_bone(d, 1)] += own * b1 * (1.0 - b2);
                w[digit_bone(d, 2)] += own * b1 * b2;
                fingers += own;
            }
        }
        // The wrist: forearm to hand over a wide band, centred a little past the joint.
        let hand = smooth(-13.0 * m, 15.0 * m, q.x);
        for v in w.iter_mut() {
            *v *= hand;
        }
        w[HAND] = hand * (1.0 - fingers);
        w[FOREARM] = 1.0 - hand;
        w
    }

    pub fn normal(&self, p: Vec3) -> Vec3 {
        let h = 0.0004;
        let d = |v: Vec3| self.distance(p + v) - self.distance(p - v);
        vec3(d(Vec3::X * h), d(Vec3::Y * h), d(Vec3::Z * h)).normalize_or(Vec3::Y)
    }

    /// Where the hand's surface begins, in its frame's x: inside the forearm.
    pub fn start(&self) -> f32 {
        -START / 0.001 * self.mm
    }

    /// The surface as triangles on a grid of `step` metres of a standard hand (scaled with it).
    pub fn mesh(&self, step: f32) -> Vec<Face> {
        figure::march(&|p| self.distance(p), self.bounds(), step / 0.001 * self.mm).0
    }

    /// The surface meshed on a grid of `step` and thinned to edges of about `edge` (metres of a
    /// standard hand), with its normals and weights.
    pub fn skin(&self, step: f32, edge: f32) -> Skin {
        let mut soup = weld(&self.mesh(step));
        decimate(&mut soup, edge / 0.001 * self.mm);
        let mut weights: Vec<[f32; BONES]> = soup.p.iter().map(|&p| self.weights(p)).collect();
        // Weights eased along the surface: what the field gives can still change across a few
        // millimetres where several bones meet (the thumb's web), which tears a short edge when
        // the bones part. A few rounds of half toward the neighbours' mean spread it out.
        let mut around: Vec<Vec<u32>> = vec![Vec::new(); soup.p.len()];
        for t in &soup.t {
            for k in 0..3 {
                around[t[k] as usize].push(t[(k + 1) % 3]);
                around[t[(k + 1) % 3] as usize].push(t[k]);
            }
        }
        for _ in 0..SMOOTHING {
            let before = weights.clone();
            for (v, near) in around.iter().enumerate() {
                if near.is_empty() {
                    continue;
                }
                let mut mean = [0.0f32; BONES];
                for &n in near {
                    for (m, w) in mean.iter_mut().zip(&before[n as usize]) {
                        *m += w / near.len() as f32;
                    }
                }
                for (w, m) in weights[v].iter_mut().zip(mean) {
                    *w = 0.5 * *w + 0.5 * m;
                }
            }
        }
        Skin { normals: soup.p.iter().map(|&p| self.normal(p)).collect(), weights, positions: soup.p, triangles: soup.t }
    }
}

/// A meshed hand: indexed triangles, normals and [`Hand::weights`].
#[derive(Clone, Default)]
pub struct Skin {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
    pub weights: Vec<[f32; BONES]>,
}

impl Skin {
    /// The same hand on the other side of the middle line (x = 0), the right way out.
    pub fn mirrored(&self) -> Skin {
        let m = |v: &Vec3| vec3(-v.x, v.y, v.z);
        Skin {
            positions: self.positions.iter().map(m).collect(),
            normals: self.normals.iter().map(m).collect(),
            triangles: self.triangles.iter().map(|t| [t[0], t[2], t[1]]).collect(),
            weights: self.weights.clone(),
        }
    }

    pub fn faces(&self) -> Vec<Face> {
        self.triangles.iter().map(|t| (t.map(|i| self.positions[i as usize]), t.map(|i| self.normals[i as usize]))).collect()
    }
}

// ---- Meshing -----------------------------------------------------------------------------------

/// Indexed triangles with welded corners.
#[derive(Clone, Default)]
pub struct Soup {
    pub p: Vec<Vec3>,
    pub t: Vec<[u32; 3]>,
}

/// A corner's place, rounded to a hundredth of a millimetre, for welding.
pub fn key(p: Vec3) -> [i32; 3] {
    [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i32)
}

pub fn weld(faces: &[Face]) -> Soup {
    let mut at: HashMap<[i32; 3], u32> = HashMap::new();
    let mut soup = Soup::default();
    for (corners, _) in faces {
        let ids = corners.map(|c| {
            *at.entry(key(c)).or_insert_with(|| {
                soup.p.push(c);
                soup.p.len() as u32 - 1
            })
        });
        if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
            soup.t.push(ids);
        }
    }
    soup
}

fn normal_of(p: &[Vec3], t: [u32; 3]) -> Vec3 {
    let [a, b, c] = t.map(|i| p[i as usize]);
    (b - a).cross(c - a)
}

/// Collapse short edges of a closed surface, keeping it a closed surface and the shape.
pub fn decimate(s: &mut Soup, edge: f32) {
    let n = s.p.len();
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (i, t) in s.t.iter().enumerate() {
        for &v in t {
            around[v as usize].push(i as u32);
        }
    }
    let mut live_t = vec![true; s.t.len()];
    let mut live_v = vec![true; n];
    for _ in 0..20 {
        let mut edges: Vec<(f32, u32, u32)> = Vec::new();
        for (i, t) in s.t.iter().enumerate().filter(|(i, _)| live_t[*i]) {
            let _ = i;
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                let length = s.p[a as usize].distance(s.p[b as usize]);
                if a < b && length < edge {
                    edges.push((length, a, b));
                }
            }
        }
        edges.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut touched = vec![false; n];
        let mut done = 0;
        for (_, a, b) in edges {
            let (au, bu) = (a as usize, b as usize);
            if !live_v[au] || !live_v[bu] || touched[au] || touched[bu] {
                continue;
            }
            let ta: Vec<u32> = around[au].iter().copied().filter(|&t| live_t[t as usize]).collect();
            let tb: Vec<u32> = around[bu].iter().copied().filter(|&t| live_t[t as usize]).collect();
            let shared: Vec<u32> = ta.iter().copied().filter(|t| tb.contains(t)).collect();
            if shared.len() != 2 {
                continue;
            }
            let ring = |tris: &[u32], v: u32| -> Vec<u32> {
                let mut out: Vec<u32> = tris.iter().flat_map(|&t| s.t[t as usize]).filter(|&x| x != v).collect();
                out.sort_unstable();
                out.dedup();
                out
            };
            let (na, nb) = (ring(&ta, a), ring(&tb, b));
            // Only the two corners opposite the edge may be shared, or the surface pinches.
            if na.iter().filter(|x| nb.contains(x)).count() != 2 {
                continue;
            }
            let to = (s.p[au] + s.p[bu]) * 0.5;
            let mut fine = true;
            for &t in ta.iter().chain(&tb).filter(|t| !shared.contains(t)) {
                let old = s.t[t as usize];
                let new = old.map(|v| if v == a || v == b { u32::MAX } else { v });
                let place = |v: u32| if v == u32::MAX { to } else { s.p[v as usize] };
                let (before, after) = (normal_of(&s.p, old), {
                    let [x, y, z] = new.map(place);
                    (y - x).cross(z - x)
                });
                // A sliver's normal is noise; only real triangles may not fold over.
                if before.length_squared() > 1e-9 && before.normalize_or_zero().dot(after.normalize_or_zero()) < 0.1 {
                    fine = false;
                    break;
                }
            }
            if !fine {
                continue;
            }
            s.p[au] = to;
            for &t in &tb {
                if shared.contains(&t) {
                    live_t[t as usize] = false;
                } else {
                    for v in &mut s.t[t as usize] {
                        if *v == b {
                            *v = a;
                        }
                    }
                    around[au].push(t);
                }
            }
            live_v[bu] = false;
            touched[au] = true;
            touched[bu] = true;
            done += 1;
        }
        if done == 0 {
            break;
        }
    }
    let mut map = vec![u32::MAX; n];
    let mut out = Soup::default();
    for t in s.t.iter().enumerate().filter(|(i, _)| live_t[*i]).map(|(_, t)| *t) {
        let ids = t.map(|v| {
            if map[v as usize] == u32::MAX {
                map[v as usize] = out.p.len() as u32;
                out.p.push(s.p[v as usize]);
            }
            map[v as usize]
        });
        out.t.push(ids);
    }
    *s = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A standard left hand in a T-pose, on a round forearm.
    fn t_pose() -> Hand<'static> {
        let wrist = vec3(-0.53, 1.29, 0.0);
        Hand::on_wrist(wrist, -Vec3::X, Vec3::Y, Vec3::Z, PALM, move |p: Vec3| {
            let v = p - wrist;
            (v.y * v.y / 0.016f32.powi(2) + v.z * v.z / 0.024f32.powi(2)).sqrt() * 0.016 - 0.016
        })
    }

    #[test]
    fn the_palm_has_real_thickness_and_the_fingers_stand_apart() {
        let hand = t_pose();
        let table = table(0.2);
        let wrist = vec3(-0.53, 1.29, 0.0);
        let knuckle = wrist + Vec3::X * table[6][0];
        // Through the middle of the palm, back to front: a slab, not a paddle.
        let middle = wrist.lerp(knuckle, 0.5) + Vec3::Z * 0.004;
        let thick = (-40..40).map(|k| middle + Vec3::Y * k as f32 * 0.0005).filter(|&p| hand.distance(p) < 0.0).count() as f32 * 0.0005;
        assert!(thick > 0.24 * PALM && thick < 0.4 * PALM, "palm {thick} thick");
        // Between the middle and ring fingers' middle joints is air.
        let gap = wrist + (Vec3::from(table[7]) + Vec3::from(table[10])) * 0.5;
        assert!(hand.distance(gap) > 0.0);
        // The thumb stands off the palm: between its tip and the index finger's root is air.
        let tip = wrist + Vec3::from(table[2]);
        assert!(hand.distance(tip.lerp(wrist + Vec3::from(table[3]), 0.5)) > 0.0);
    }

    #[test]
    fn the_shares_sum_to_one_and_the_fingertips_go_with_their_last_bone() {
        let hand = t_pose();
        let table = table(0.2);
        let wrist = vec3(-0.53, 1.29, 0.0);
        for d in 0..5 {
            let joint = wrist + Vec3::from(table[d * 3 + 2]);
            let tip = joint + (Vec3::from(table[d * 3 + 2]) - Vec3::from(table[d * 3 + 1])) * 0.6;
            let w = hand.weights(tip);
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-4);
            assert!(w[digit_bone(d, 2)] > 0.95, "digit {d}: {w:?}");
        }
        // Up the forearm only the forearm; the middle of the palm only the hand.
        assert!(hand.weights(wrist + Vec3::X * 0.03)[FOREARM] > 0.999);
        assert!(hand.weights(wrist - Vec3::X * 0.035 + Vec3::Y * 0.008)[HAND] > 0.95);
    }
}

