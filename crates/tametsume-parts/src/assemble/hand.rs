//! The assembled body's hands: the character crate's hand (`tametsume_character::hand`) set on
//! the T-pose wrists, meshed finely, thinned and skinned to the forearm, hand and finger bones.
//! The body's arm ends [`BODY_CUT`] before the wrist, inside the hand's own forearm.

use super::body::{self, COUNT, finger, top_four};
use glam::{Vec3, vec3};
use tametsume_character::curve::smooth;
use tametsume_character::figure::Loft;
use tametsume_character::hand::{self, Hand};

/// Metres before the wrist joint, on a standard hand, where the body's arm ends.
pub const BODY_CUT: f32 = 0.015;
/// Grid step and shortest edge of the hand's mesh, metres on a standard hand.
const STEP: f32 = 0.0014;
const EDGE: f32 = 0.0036;

/// The left hand on the T-pose skeleton `j`, on the forearm `arm` (the figure's arm loft).
pub fn left_hand<'a>(j: &[Vec3; COUNT], arm: &'a Loft) -> Hand<'a> {
    let joints: [[Vec3; 3]; 5] = std::array::from_fn(|d| std::array::from_fn(|k| j[finger(0, d, k)]));
    // A little outside the arm's own skin, as on the cage body: lying exactly on it the two
    // surfaces fight for the same pixels and the arm shows through in specks.
    Hand::new(j[body::L_HAND], joints, Vec3::Y, move |p| arm.distance(p) - 0.0004)
}

/// The bone of the left side a hand bone is.
fn bone(b: usize) -> usize {
    match b {
        hand::FOREARM => body::L_LOWER_ARM,
        hand::HAND => body::L_HAND,
        b => body::BODY + (b - 2),
    }
}

/// How far out from the middle (|x|) the body's arms are cut, on the T-pose skeleton `j`.
pub fn arm_cut(j: &[Vec3; COUNT]) -> f32 {
    let size = j[body::L_HAND].distance(j[finger(0, 2, 0)]) / hand::PALM;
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

/// Both hands' surface.
pub struct Hands {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub weights: Vec<[(u8, f32); 4]>,
    /// Outline width multiplier: none on the end hidden in the forearm.
    pub outline: Vec<f32>,
}

/// Both hands: positions, normals, triangles and weights, the right the left mirrored.
pub fn hands(j: &[Vec3; COUNT], arm: &Loft) -> Hands {
    let hand = left_hand(j, arm);
    let made = hand.skin(STEP, EDGE);
    let soup = body::Soup { p: made.positions, t: made.triangles };
    // The end that starts inside the forearm keeps the forearm's normals and draws no outline,
    // or its rim would show as a line round the arm.
    let start = hand.start();
    // The normals ease in over the first centimetre or so: a step drew a ring round the
    // forearm where the hand's own normals began. (An eased outline pokes through the arm.)
    let mm = hand.mm();
    let normals: Vec<Vec3> = soup
        .p
        .iter()
        .zip(&made.normals)
        .map(|(&p, &n)| {
            let own = smooth(start + 5.0 * mm, start + 14.0 * mm, hand.local(p).x);
            forearm_normal(arm, p).lerp(n, own).normalize_or(n)
        })
        .collect();
    let outline: Vec<f32> = soup.p.iter().map(|&p| if hand.local(p).x < start + 0.0008 { 0.0 } else { 1.0 }).collect();
    let weights: Vec<[(u8, f32); 4]> = made
        .weights
        .iter()
        .map(|w| {
            let mut dense = [0.0f32; COUNT];
            for (b, w) in w.iter().enumerate() {
                dense[bone(b)] += w;
            }
            top_four(&dense)
        })
        .collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use tametsume_character::figure;

    #[test]
    fn the_hands_are_closed_surfaces_skinned_to_their_own_side() {
        let preset = figure::preset("standard").unwrap();
        let points = figure::resolve(preset, &Default::default()).unwrap();
        let (m, _, j) = body::t_pose(preset, &points);
        let made = hands(&j, &m.lofts[1]);
        assert_eq!(body::open_edges(&made.positions, &made.indices), 0);
        for (p, w) in made.positions.iter().zip(&made.weights) {
            assert!((w.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-3);
            let left = p.x < 0.0;
            for &(b, x) in w.iter().filter(|x| x.1 > 0.0) {
                let b = b as usize;
                let on_left = [body::L_LOWER_ARM, body::L_HAND].contains(&b) || (body::BODY..body::BODY + 15).contains(&b);
                assert_eq!(on_left, left, "bone {b} ({x}) at {p}");
            }
        }
        // About a thousand to two thousand triangles a hand.
        let per_hand = made.indices.len() / 3 / 2;
        assert!((1000..4000).contains(&per_hand), "{per_hand}");
    }
}
