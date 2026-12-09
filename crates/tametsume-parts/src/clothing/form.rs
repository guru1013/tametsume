//! What the garments are fitted to: the wearer's skin as separate distance fields (trunk with
//! legs, one arm, one leg), the places on it, and the skin weights a posed figure moves by.

use crate::Wearer;
use glam::{Vec3, vec3};
use tametsume_character::figure::Loft;

pub const HIPS: u8 = 0;
pub const SPINE: u8 = 1;
pub const CHEST: u8 = 2;
pub const NECK: u8 = 3;
pub const HEAD: u8 = 4;
/// Left bones of the arm and leg; the right ones follow at a fixed distance.
pub const UPPER_ARM: u8 = 5;
pub const LOWER_ARM: u8 = 6;
pub const HAND: u8 = 7;
pub const UPPER_LEG: u8 = 11;
pub const LOWER_LEG: u8 = 12;
pub const FOOT: u8 = 13;
pub const TOES: u8 = 14;

pub fn mirrored_bone(b: u8) -> u8 {
    match b {
        5..=7 => b + 3,
        8..=10 => b - 3,
        11..=14 => b + 4,
        15..=18 => b - 4,
        _ => b,
    }
}

pub type Weights = [(u8, f32); 4];

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k * 0.25
}

fn ellipsoid(p: Vec3, centre: Vec3, radii: Vec3) -> f32 {
    let q = (p - centre) / radii;
    let l = q.length();
    if l < 1e-6 { -radii.min_element() } else { l * (l - 1.0) / (q / radii).length() }
}

/// The four largest of a list of bone weights, summing to 1.
pub fn pack(list: &[(u8, f32)]) -> Weights {
    let mut sum = [0.0f32; 19];
    for &(b, w) in list {
        sum[b as usize] += w.max(0.0);
    }
    let mut all: Vec<(u8, f32)> = sum.iter().enumerate().filter(|(_, w)| **w > 1e-4).map(|(b, &w)| (b as u8, w)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.truncate(4);
    let total: f32 = all.iter().map(|x| x.1).sum();
    let mut out = [(0u8, 0.0f32); 4];
    for (slot, (b, w)) in out.iter_mut().zip(all) {
        *slot = (b, w / total);
    }
    if total <= 0.0 {
        out[0] = (HIPS, 1.0);
    }
    out
}

/// How far the cage's own triangles are searched before a rough distance is taken.
const REACH: f32 = 0.045;

/// A field read off a mesh, sampled on a grid the first time a block of it is asked for and
/// blended between the samples after: the garments ask for the same skin over and over.
struct Sampled {
    exact: Box<dyn Fn(Vec3) -> f32 + Send + Sync>,
    low: Vec3,
    /// Blocks along each axis.
    blocks: [usize; 3],
    cells: Vec<std::sync::OnceLock<Box<[f32]>>>,
}

/// Grid step, metres, and nodes along a block's edge.
const STEP: f32 = 0.0035;
const B: usize = 8;

impl Sampled {
    fn new(low: Vec3, high: Vec3, exact: impl Fn(Vec3) -> f32 + Send + Sync + 'static) -> Sampled {
        let span = B as f32 * STEP;
        let blocks = ((high - low) / span).ceil().as_uvec3().to_array().map(|v| v as usize + 1);
        let cells = (0..blocks[0] * blocks[1] * blocks[2]).map(|_| std::sync::OnceLock::new()).collect();
        Sampled { exact: Box::new(exact), low, blocks, cells }
    }

    /// Fill, on every core, the blocks whose middle `near` says is close to the skin: those are
    /// the slow ones (every sample a search of the mesh), and the garments ask for most of them.
    fn fill_near(&self, near: impl Fn(Vec3) -> bool + Sync) {
        let span = B as f32 * STEP;
        let wanted: Vec<usize> = (0..self.cells.len())
            .filter(|&i| {
                let b = [i % self.blocks[0], i / self.blocks[0] % self.blocks[1], i / (self.blocks[0] * self.blocks[1])];
                near(self.low + (Vec3::new(b[0] as f32, b[1] as f32, b[2] as f32) + Vec3::splat(0.5)) * span)
            })
            .collect();
        if std::env::var_os("TAMETSUME_TIMING").is_some() {
            eprintln!("clothing: sampling {} of {} blocks of the skin", wanted.len(), self.cells.len());
        }
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map_or(4, |n| n.get());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| loop {
                    let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&i) = wanted.get(k) else { break };
                    let b = [i % self.blocks[0], i / self.blocks[0] % self.blocks[1], i / (self.blocks[0] * self.blocks[1])];
                    self.node([b[0] as i64 * B as i64, b[1] as i64 * B as i64, b[2] as i64 * B as i64]);
                });
            }
        });
    }

    /// The sample at a grid node, if the node is in the grid.
    fn node(&self, n: [i64; 3]) -> Option<f32> {
        if n.iter().any(|&v| v < 0) {
            return None;
        }
        let b = n.map(|v| v as usize / B);
        if (0..3).any(|k| b[k] >= self.blocks[k]) {
            return None;
        }
        let block = self.cells[(b[2] * self.blocks[1] + b[1]) * self.blocks[0] + b[0]].get_or_init(|| {
            let origin = self.low + Vec3::new(b[0] as f32, b[1] as f32, b[2] as f32) * (B as f32 * STEP);
            (0..B * B * B).map(|i| (self.exact)(origin + Vec3::new((i % B) as f32, (i / B % B) as f32, (i / (B * B)) as f32) * STEP)).collect()
        });
        let r = n.map(|v| v as usize % B);
        Some(block[(r[2] * B + r[1]) * B + r[0]])
    }

    fn at(&self, p: Vec3) -> f32 {
        let g = (p - self.low) / STEP;
        let base = g.floor();
        let t = g - base;
        let b = [base.x as i64, base.y as i64, base.z as i64];
        let mut sum = 0.0;
        for k in 0..8 {
            let o = [(k & 1) as i64, (k >> 1 & 1) as i64, (k >> 2 & 1) as i64];
            let Some(v) = self.node([b[0] + o[0], b[1] + o[1], b[2] + o[2]]) else { return (self.exact)(p) };
            let w = (if o[0] == 1 { t.x } else { 1.0 - t.x }) * (if o[1] == 1 { t.y } else { 1.0 - t.y }) * (if o[2] == 1 { t.z } else { 1.0 - t.z });
            sum += w * v;
        }
        sum
    }
}

/// The cage's skin as the garments read it.
struct CageFields {
    skin: std::sync::Arc<tametsume_character::cage::Skin>,
    /// Trunk, legs, head and toes: the skin without the arms (`Skin::trunk_skin_distance`).
    body: Sampled,
    /// The left arm and hand.
    arm: Sampled,
}

/// The sampled fields of a cage, made once per cage: every outfit on it shares the samples.
fn cage_fields(skin: std::sync::Arc<tametsume_character::cage::Skin>, h: f32) -> std::sync::Arc<CageFields> {
    use std::sync::{Arc, Mutex, OnceLock};
    static MADE: OnceLock<Mutex<Vec<(usize, Arc<CageFields>)>>> = OnceLock::new();
    let key = Arc::as_ptr(&skin) as usize;
    let mut all = MADE.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, f)) = all.iter().find(|(k, _)| *k == key) {
        return f.clone();
    }
    let margin = Vec3::splat(0.2);
    let s = h / 1.6;
    let (low, high) = (vec3(-0.6 * s, 0.0, -0.4 * s) - margin, vec3(0.6 * s, h, 0.4 * s) + margin);
    let arm_skin = skin.clone();
    let near_skin = skin.clone();
    let made = Arc::new(CageFields {
        skin: skin.clone(),
        body: Sampled::new(low, high, move |p| skin.trunk_skin_distance(p, REACH)),
        arm: Sampled::new(low, vec3(0.0, high.y, high.z) + Vec3::X * 0.02, move |p| arm_skin.left_arm_distance(p, REACH)),
    });
    // A block's corners are within half its diagonal of its middle.
    let reach = REACH + (B as f32 * STEP) * 0.87 + 0.01;
    made.body.fill_near(|c| near_skin.bare_toes_lower_bound(c) < reach);
    made.arm.fill_near(|c| near_skin.left_arm_lower_bound(c) < reach);
    // The skins live for the whole run (they are made once each), so the key stays theirs.
    all.push((key, made.clone()));
    made
}

pub struct Form {
    /// The wearer's skin, when it is a cage: then every field below is read off it, and the
    /// lofts are not used.
    cage: Option<std::sync::Arc<CageFields>>,
    trunk: Loft,
    arm: Loft,
    leg: Loft,
    foot: Loft,
    chest: Option<(Vec3, Vec3)>,
    /// How softly the parts of the body run into each other.
    join: f32,
    /// Shoulder, elbow, wrist and knuckles of the left arm.
    pub arm_line: [Vec3; 4],
    /// Hip, knee, ankle and toes of the left leg.
    pub leg_line: [Vec3; 4],
    pub hips: Vec3,
    pub spine: Vec3,
    pub chest_joint: Vec3,
    pub neck: Vec3,
    pub head: Vec3,
    pub crotch: f32,
    pub height: f32,
}

/// Distance along a polyline of the point of it nearest `p`; open past both ends.
pub fn along(line: &[Vec3], p: Vec3) -> f32 {
    let (mut best, mut at, mut start) = (f32::MAX, 0.0, 0.0);
    for (i, pair) in line.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        let axis = (b - a) / length;
        let mut t = (p - a).dot(axis);
        let d = (p - a - axis * t.clamp(0.0, length)).length();
        if d < best {
            if i > 0 {
                t = t.max(0.0);
            }
            if i + 2 < line.len() {
                t = t.min(length);
            }
            (best, at) = (d, start + t);
        }
        start += length;
    }
    at
}

/// How far `p` is from a polyline, the ends included.
pub fn line_distance(line: &[Vec3], p: Vec3) -> f32 {
    line.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-9)).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t)
        })
        .fold(f32::MAX, f32::min)
}

/// The point and direction of a polyline `s` metres along it.
pub fn on_line(line: &[Vec3], s: f32) -> (Vec3, Vec3) {
    let mut start = 0.0;
    for (i, pair) in line.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        let axis = (b - a) / length;
        if s <= start + length || i + 2 == line.len() {
            return (a + axis * (s - start), axis);
        }
        start += length;
    }
    (line[0], Vec3::NEG_Y)
}

pub fn left(p: Vec3) -> Vec3 {
    vec3(-p.x.abs(), p.y, p.z)
}

impl Form {
    /// Whether the body is a subdivision cage rather than the mannequin's lofts.
    pub fn on_cage(&self) -> bool {
        self.cage.is_some()
    }

    pub fn new(wearer: &Wearer) -> Result<Form, String> {
        let joint = |name: &str| wearer.joint(name).ok_or_else(|| format!("no joint `{name}`"));
        let [trunk, arm, leg, foot] = wearer.body.lofts.clone();
        let scale = wearer.height() / 1.6;
        let c = wearer.preset.chest;
        let chest_joint = joint("chest")?;
        let chest = c.iter().all(|&c| c > 0.0).then(|| {
            let radii = vec3(0.058, 0.060, 0.050) * Vec3::from(c) * scale;
            let out = 0.058 * scale * (0.5 + 0.5 * c[0]);
            let front = scale * (0.040 + 0.020 * c[2].min(1.4));
            (vec3(-out, chest_joint.y + 0.058 * scale, -front), radii)
        });
        let rigid = wearer.preset.material.as_deref() == Some("rigid");
        let hips = joint("hips")?;
        let arm_line = [joint("leftUpperArm")?, joint("leftLowerArm")?, joint("leftHand")?, *wearer.body.skeleton.joints.get("MiddleProximal").ok_or("no knuckles")?];
        let leg_line = [joint("leftUpperLeg")?, joint("leftLowerLeg")?, joint("leftFoot")?, joint("leftToes")?];
        let mut crotch = hips.y;
        while crotch > leg_line[1].y && wearer.distance(vec3(0.0, crotch - 0.004, 0.0)) < 0.0 {
            crotch -= 0.004;
        }
        if wearer.cage.is_some() {
            // The cage's crotch is not lowest straight below the hips: take the lowest skin on
            // the middle line, front to back, to the millimetre.
            let first = crotch;
            for k in -9..=9 {
                let z = k as f32 * 0.005;
                let mut y = crotch + 0.03;
                if wearer.distance(vec3(0.0, y, z)) >= 0.0 {
                    continue;
                }
                while y > leg_line[1].y && wearer.distance(vec3(0.0, y - 0.001, z)) < 0.0 {
                    y -= 0.001;
                }
                // Not the fold under the buttocks, should it reach the middle line.
                if y > first - 0.015 {
                    crotch = crotch.min(y);
                }
            }
        }
        Ok(Form {
            cage: wearer.cage.clone().map(|skin| cage_fields(skin, wearer.height())),
            trunk,
            arm,
            leg,
            foot,
            chest,
            join: if rigid { 0.004 } else { 1.0 },
            arm_line,
            leg_line,
            hips,
            spine: joint("spine")?,
            chest_joint,
            neck: joint("neck")?,
            head: joint("head")?,
            crotch,
            height: wearer.height(),
        })
    }

    pub fn trunk(&self, p: Vec3) -> f32 {
        if self.cage.is_some() {
            // The body without the legs: cut just under the crotch, so the pelvis stays whole.
            return self.body(p).max(self.crotch - 0.02 - p.y);
        }
        // The lofts are only near enough close to the body; far from it they can dip towards
        // nothing. No part of the body is further from its bones than these.
        let d = self.trunk.distance(p).max(line_distance(&[vec3(0.0, self.hips.y - 0.1, 0.0), vec3(0.0, self.head.y + 0.2, 0.0)], p) - 0.28);
        match self.chest {
            Some((centre, radii)) => smin(d, ellipsoid(left(p), centre, radii), self.join.min(0.045)),
            None => d,
        }
    }

    /// The left leg and foot; the right ones through `left`.
    pub fn leg(&self, p: Vec3) -> f32 {
        let q = left(p);
        if let Some(cage) = &self.cage {
            // The left half of the armless body, from a little above the hip joint down.
            return cage.body.at(q).max(q.x).max(q.y - self.leg_line[0].y - 0.02);
        }
        smin(self.leg.distance(q).max(line_distance(&self.leg_line, q) - 0.2), self.foot.distance(q).max(-q.y).max(line_distance(&self.leg_line[2..], q) - 0.16), self.join.min(0.022))
    }

    /// The left arm and hand.
    pub fn arm(&self, p: Vec3) -> f32 {
        let q = left(p);
        if let Some(cage) = &self.cage {
            return cage.arm.at(q);
        }
        self.arm.distance(q).max(line_distance(&self.arm_line, q) - 0.14)
    }

    /// Trunk and both legs: what shirts, trousers and skirts go over.
    pub fn body(&self, p: Vec3) -> f32 {
        if let Some(cage) = &self.cage {
            return cage.body.at(p);
        }
        smin(self.trunk(p), self.leg(p), self.join.min(0.030))
    }

    /// Where a bent hip or knee folds the body onto itself, so that the skin of one part runs
    /// through the other whatever is worn: round the hip, and the back of the knee.
    pub fn in_fold(&self, p: Vec3) -> bool {
        let q = left(p);
        let (hip, knee) = (self.leg_line[0], self.leg_line[1]);
        (q.distance(hip) < 0.2 && p.y < hip.y + 0.05) || (q.distance(knee) < 0.14 && p.z > knee.z - 0.02)
    }

    /// Extra room where a joint bends, so that cloth fitted close does not sink into the skin
    /// when the weights blend two bones: knees, elbows, and the front of the hip.
    pub fn ease(&self, p: Vec3) -> f32 {
        let q = left(p);
        let bump = |line: &[Vec3], at: usize, radius: f32| {
            let s = along(line, q);
            let joint = line[..=at].windows(2).map(|w| w[0].distance(w[1])).sum::<f32>();
            smooth(radius, 0.0, (s - joint).abs())
        };
        let near = |c: Vec3, r: f32| smooth(r, 0.0, q.distance(c));
        let knee = bump(&self.leg_line, 1, 0.075) * smooth(0.04, 0.0, self.leg(p));
        let elbow = bump(&self.arm_line, 1, 0.065) * smooth(0.04, 0.0, self.arm(p));
        let hip = near(self.leg_line[0], 0.09);
        0.0024 * knee + 0.002 * elbow + 0.0015 * hip
    }

    // ---- Skin weights ------------------------------------------------------------------------

    fn spine_weights(&self, y: f32) -> [(u8, f32); 5] {
        let up = |at: f32, half: f32| smooth(at - half, at + half, y);
        let (a, b, c, d) = (up(self.spine.y, 0.05), up(self.chest_joint.y, 0.06), up(self.neck.y, 0.025), up(self.head.y, 0.03));
        [(HIPS, 1.0 - a), (SPINE, a * (1.0 - b)), (CHEST, b * (1.0 - c)), (NECK, c * (1.0 - d)), (HEAD, d)]
    }

    fn leg_weights(&self, q: Vec3) -> [(u8, f32); 4] {
        let s = along(&self.leg_line, q);
        let knee = self.leg_line[0].distance(self.leg_line[1]);
        let ankle = knee + self.leg_line[1].distance(self.leg_line[2]);
        let k = smooth(knee - 0.055, knee + 0.055, s);
        // The foot turns about the ankle: low and forward of it is foot, whatever the leg says.
        let f = smooth(ankle - 0.03, ankle + 0.025, s).max(smooth(self.leg_line[2].y + 0.01, self.leg_line[2].y - 0.04, q.y));
        let t = smooth(self.leg_line[3].z + 0.025, self.leg_line[3].z - 0.015, q.z);
        [(UPPER_LEG, (1.0 - k) * (1.0 - f)), (LOWER_LEG, k * (1.0 - f)), (FOOT, f * (1.0 - t)), (TOES, f * t)]
    }

    /// For anything on the trunk, hips or legs.
    pub fn body_weights(&self, p: Vec3) -> Weights {
        let side = |b: u8| if p.x < 0.0 { b } else { mirrored_bone(b) };
        let q = left(p);
        let hip = self.leg_line[0];
        // How much the thigh takes: none above the hip, none on the midline above the crotch.
        let down = smooth(hip.y + 0.05, hip.y - 0.10, p.y);
        let below = smooth(self.crotch + 0.01, self.crotch - 0.07, p.y);
        let centre = smooth(0.0, 0.07, p.x.abs());
        let leg = down * (centre + (1.0 - centre) * below);
        let mut out: Vec<(u8, f32)> = self.spine_weights(p.y).iter().map(|&(b, w)| (b, w * (1.0 - leg))).collect();
        out.extend(self.leg_weights(q).iter().map(|&(b, w)| (side(b), w * leg)));
        pack(&out)
    }

    /// How much of the way a point moves with the arm: all of it along the limb, going over
    /// to the chest across the shoulder, and none far from the arm's axis.
    pub fn arm_share(&self, p: Vec3) -> f32 {
        let q = left(p);
        let s = along(&self.arm_line, q);
        // On the limb itself: the arm is the nearer of the two. Near the shoulder the chest
        // beside it goes over to the arm too, over a hand's width.
        let near = smooth(-0.012, 0.012, self.trunk(p).min(self.leg(p)) - self.arm(p));
        let shoulder = smooth(0.1, 0.04, self.arm(p)) * smooth(0.16, 0.05, s);
        smooth(-0.06, 0.12, s) * near.max(shoulder)
    }

    /// The shares of the upper arm, forearm and hand along the limb.
    fn arm_bones(&self, p: Vec3) -> [(u8, f32); 3] {
        let side = |b: u8| if p.x < 0.0 { b } else { mirrored_bone(b) };
        let s = along(&self.arm_line, left(p));
        let elbow = self.arm_line[0].distance(self.arm_line[1]);
        let wrist = elbow + self.arm_line[1].distance(self.arm_line[2]);
        let e = smooth(elbow - 0.045, elbow + 0.045, s);
        let h = smooth(wrist - 0.025, wrist + 0.02, s);
        [(side(UPPER_ARM), 1.0 - e), (side(LOWER_ARM), e * (1.0 - h)), (side(HAND), e * h)]
    }

    /// The skin's own weights: one smooth function of the place, so that anything fitted to
    /// the skin and given the skin's weights moves with it.
    pub fn skin_weights(&self, p: Vec3) -> Weights {
        let arm = self.arm_share(p);
        if arm <= 0.0 {
            return self.body_weights(p);
        }
        let mut out: Vec<(u8, f32)> = self.body_weights(p).iter().map(|&(b, w)| (b, w * (1.0 - arm))).collect();
        out.extend(self.arm_bones(p).iter().map(|&(b, w)| (b, w * arm)));
        pack(&out)
    }

    /// For cloth fitted to the skin: the weights of the skin beneath it, so the two move as one.
    pub fn fit_weights(&self, p: Vec3, arm: bool) -> Weights {
        self.skin_weights(self.skin_point(p, arm))
    }

    pub fn blend(&self, a: &Weights, b: &Weights, t: f32) -> Weights {
        let list: Vec<(u8, f32)> = a.iter().map(|&(i, w)| (i, w * (1.0 - t))).chain(b.iter().map(|&(i, w)| (i, w * t))).collect();
        pack(&list)
    }

    /// The point of the skin nearest `p`, on the arm or on the trunk and legs.
    pub fn skin_point(&self, p: Vec3, arm: bool) -> Vec3 {
        if let Some(cage) = &self.cage {
            // The cage's own surface: the nearest point of its mesh.
            let found = if arm {
                let q = left(p);
                cage.skin.closest_on_left_arm(q, 0.25).map(|c| if p.x > 0.0 { vec3(-c.x, c.y, c.z) } else { c })
            } else {
                cage.skin.closest_on_trunk_skin(p, 0.25)
            };
            if let Some(mut q) = found {
                if (q.x < 0.0) != (p.x < 0.0) {
                    q.x = p.x;
                }
                return q;
            }
        }
        let mut q = p;
        for _ in 0..4 {
            let f = |v: Vec3| if arm { self.arm(v) } else { self.body(v) };
            let h = 0.002;
            let g = vec3(f(q + Vec3::X * h) - f(q - Vec3::X * h), f(q + Vec3::Y * h) - f(q - Vec3::Y * h), f(q + Vec3::Z * h) - f(q - Vec3::Z * h)) / (2.0 * h);
            q -= g * f(q) / g.length_squared().max(0.25);
        }
        // The side of the body is the cloth's, whatever the projection did near the midline.
        if (q.x < 0.0) != (p.x < 0.0) {
            q.x = p.x;
        }
        q
    }

    /// For skirts and coat tails: the hips at the top, going over to the nearer thigh lower
    /// down, and to the shins below the knees.
    pub fn drape_weights(&self, p: Vec3, follow: f32) -> Weights {
        let hip = self.leg_line[0];
        let knee = self.leg_line[1].y;
        // Up at the waist it moves as the garments over and under it do.
        let own = smooth(hip.y + 0.03, hip.y - 0.12, p.y);
        if own <= 0.0 {
            return self.body_weights(p);
        }
        // The trunk lets go before the shins take over, so that no more than four bones ever
        // share a point (a dropped bone makes the cloth jump across the front).
        let a = follow * smooth(hip.y + 0.03, hip.y - 0.16, p.y);
        let leg = 1.0 - (1.0 - a) * (1.0 - smooth(knee + 0.2, knee + 0.12, p.y));
        let shin = smooth(knee + 0.1, knee - 0.3, p.y) * 0.85;
        let l = smooth(0.22, -0.22, p.x);
        let mut out: Vec<(u8, f32)> = self.spine_weights(p.y).iter().map(|&(b, w)| (b, w * (1.0 - leg))).collect();
        for (share, upper, lower) in [(l, UPPER_LEG, LOWER_LEG), (1.0 - l, mirrored_bone(UPPER_LEG), mirrored_bone(LOWER_LEG))] {
            out.push((upper, leg * share * (1.0 - shin)));
            out.push((lower, leg * share * shin));
        }
        let mixed: Vec<(u8, f32)> = out.iter().map(|&(b, w)| (b, w * own)).chain(self.body_weights(p).iter().map(|&(b, w)| (b, w * (1.0 - own)))).collect();
        pack(&mixed)
    }

    /// The name of the skin area a point of the skin is in, and how far along its bone.
    pub fn area(&self, p: Vec3) -> Option<(&'static str, f32)> {
        let q = left(p);
        let right = p.x > 0.0;
        let pick = |a: &'static str, b: &'static str| if right { b } else { a };
        if self.arm(p) < self.body(p) && self.arm(p) < 0.01 {
            let s = along(&self.arm_line, q);
            let (a, b) = (self.arm_line[0].distance(self.arm_line[1]), self.arm_line[1].distance(self.arm_line[2]));
            return Some(if s < a {
                (pick("leftUpperArm", "rightUpperArm"), s / a)
            } else if s < a + b {
                (pick("leftLowerArm", "rightLowerArm"), (s - a) / b)
            } else {
                (pick("leftHand", "rightHand"), (s - a - b) / self.arm_line[2].distance(self.arm_line[3]).max(0.01) / 2.0)
            });
        }
        if p.y > self.neck.y + 0.045 {
            return None;
        }
        if p.y < self.crotch {
            let knee = self.leg_line[1].y;
            let ankle = self.leg_line[2].y;
            return Some(if p.y > knee {
                (pick("leftUpperLeg", "rightUpperLeg"), (self.leg_line[0].y - p.y) / (self.leg_line[0].y - knee))
            } else if p.y > ankle {
                (pick("leftLowerLeg", "rightLowerLeg"), (knee - p.y) / (knee - ankle))
            } else {
                (pick("leftFoot", "rightFoot"), (ankle - p.y) / ankle)
            });
        }
        let between = |a: f32, b: f32| (p.y - a) / (b - a);
        Some(if p.y < self.spine.y {
            ("hips", between(self.crotch, self.spine.y))
        } else if p.y < self.chest_joint.y {
            ("spine", between(self.spine.y, self.chest_joint.y))
        } else if p.y < self.neck.y {
            ("chest", between(self.chest_joint.y, self.neck.y))
        } else {
            ("neck", between(self.neck.y, self.head.y))
        })
    }
}
