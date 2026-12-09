//! The last: the solid a closed shoe's upper is the skin of, and the surface sampled from it
//! by how far from the toe (`u`, metres) and how far round (`phi`, degrees; 90 is on top of
//! the foot and the front of the shin, 0 the inner side, 180 the outer).

use super::design::Design;
use super::mesh::{exit, gradient, lerp, smooth};
use super::rig::Rig;
use crate::Wearer;
use glam::{Vec3, vec3};
use std::sync::Arc;
use tametsume_character::cage::Skin;
use tametsume_character::figure::Mannequin;

pub struct Last {
    pub rig: Rig,
    /// The left leg and foot of the wearer: the cage's, or on a body without one the
    /// mannequin's.
    pub skin: Mannequin,
    cage: Option<Arc<Skin>>,
    /// How far the skin reaches forward (negative) and back.
    pub toe: f32,
    pub back: f32,
    /// The front and back ends of the last.
    pub front: f32,
    pub rear: f32,
    /// Top of the shaft, or 0 for a low shoe.
    pub top: f32,
    d: Design,
    /// How far back the skin reaches along the middle of the leg, every 2 mm of height.
    skin_back: Vec<f32>,
    /// A body with gaps at its joints (a robot's) has them filled for the shoe.
    gappy: bool,
    /// On a cage: the leg's reach from the bone every 2 mm of height (front, back, inner, outer).
    shaft: Vec<[f32; 4]>,
    /// On a cage: the foot's radii (`foot`) every millimetre from the toe back.
    foot_rows: Vec<[f32; 4]>,
}

/// Where the sections stop lying across the foot and start turning up the leg.
const FAN: f32 = 0.115;

impl Last {
    pub fn new(wearer: &Wearer, design: &Design) -> Last {
        let rig = Rig::new(wearer);
        let skin = Mannequin::leg(wearer.preset, &wearer.points);
        let k = rig.scale;
        let mut last = Last { rig, skin, cage: wearer.cage.clone(), toe: 0.0, back: 0.0, front: 0.0, rear: 0.0, top: 0.0, d: design.clone(), skin_back: Vec::new(), gappy: false, shaft: Vec::new(), foot_rows: Vec::new() };
        let reach = |z: f32, way: f32, heights: [f32; 3]| {
            let field = |p: Vec3| last.leg(p);
            let mut best = 0.0f32;
            for y in heights {
                for dx in [-0.018, 0.0, 0.018] {
                    let from = vec3(last.rig.ankle.x + dx * k, y * k, z);
                    if field(from) < 0.0 {
                        best = best.max(exit(&field, from, vec3(0.0, 0.0, way), 0.2));
                    }
                }
            }
            z + way * best
        };
        let toe = reach(-0.14 * k, -1.0, [0.006, 0.011, 0.018]);
        let back = reach(0.0, 1.0, [0.018, 0.03, 0.045]);
        last.top = if design.shaft > 0.0 { last.rig.ankle.y + design.shaft * (last.rig.knee.y - last.rig.ankle.y) } else { 0.0 };
        last.front = toe - design.toe_room * k / 1000.0 * 0.8 - 0.002;
        last.rear = back + (design.width * 0.6).min(8.0) * k / 1000.0 + 0.005 * k;
        (last.toe, last.back) = (toe, back);
        last.gappy = last.cage.is_none() && last.find_gaps();
        if last.cage.is_some() {
            // The cage's leg measured level from the bone every 2 mm up: front, back, inner, outer.
            let (knee, ankle) = (last.rig.knee, last.rig.ankle);
            let up_to = last.top.max(knee.y) + 0.08;
            let field = |p: Vec3| last.leg(p);
            let rows: Vec<[f32; 4]> = (0..=(up_to / 0.002) as usize)
                .map(|i| {
                    let y = (i as f32 * 0.002).max(ankle.y);
                    let t = ((knee.y - y) / (knee.y - ankle.y)).clamp(-0.6, 1.0);
                    let c = knee + (ankle - knee) * t;
                    let at = vec3(c.x, y, c.z);
                    if field(at) < 0.0 { [-Vec3::Z, Vec3::Z, Vec3::X, -Vec3::X].map(|w| exit(&field, at, w, 0.15)) } else { [0.03 * k; 4] }
                })
                .collect();
            last.shaft = rows;
            last.foot_rows = (0..=((back - toe) / 0.001) as usize + 1).map(|i| last.cage_foot(toe + i as f32 * 0.001)).collect();
        }
        last.skin_back = (0..=120)
            .map(|i| {
                let y = i as f32 * 0.002;
                let from = vec3(last.rig.ankle.x, y, last.rig.ankle.z);
                if last.skin_distance(from) < 0.0 { from.z + exit(&|p: Vec3| last.skin_distance(p), from, Vec3::Z, 0.2) } else { f32::NAN }
            })
            .collect();
        last
    }

    /// Whether the skin has a slot across the leg at the ankle: solid, then empty, then solid.
    fn find_gaps(&self) -> bool {
        let leg = &self.skin.lofts[2];
        let (_, knee, ankle, start) = *leg.segments.iter().find(|s| s.0 == "calf").expect("a calf");
        let t = 0.93;
        let radii = leg.profile.at(start + t * knee.distance(ankle));
        let r = radii.iter().sum::<f32>() / 4.0;
        for frac in [0.3, 0.5, 0.7, 0.9] {
            let from = self.rig.ankle + vec3(0.0, 0.0, 0.0);
            let mut was_solid = false;
            let mut was_open = false;
            for i in -20..=20 {
                let p = from + vec3(r * frac * 0.5, i as f32 * 0.0008, 0.0);
                let solid = self.skin.distance(p) < 0.0;
                if solid && was_open {
                    return true;
                }
                if !solid && was_solid {
                    was_open = true;
                }
                was_solid |= solid;
            }
        }
        false
    }

    /// The left leg and foot alone.
    fn leg(&self, p: Vec3) -> f32 {
        match &self.cage {
            Some(skin) => skin.left_leg_distance(p, 0.05),
            None => self.skin.distance(p),
        }
    }

    /// The skin's distance with any slot at the ankle filled.
    pub fn skin_distance(&self, p: Vec3) -> f32 {
        let d = self.leg(p);
        if self.gappy && (p.y - self.rig.ankle.y).abs() < 0.03 {
            let lift = 0.0085 * self.rig.scale;
            return d.min(self.leg(p + Vec3::Y * lift)).min(self.leg(p - Vec3::Y * lift));
        }
        d
    }

    /// The foot's own radii at `z`: top, sole, inner, outer. On a cage, measured across the
    /// foot from the middle of its height: the half widths and the height over the floor.
    pub fn foot(&self, z: f32) -> [f32; 4] {
        if !self.foot_rows.is_empty() {
            let at = ((z - self.toe) / 0.001).clamp(0.0, self.foot_rows.len() as f32 - 1.001);
            let (i, f) = (at as usize, at.fract());
            return std::array::from_fn(|c| self.foot_rows[i][c] + (self.foot_rows[i + 1][c] - self.foot_rows[i][c]) * f);
        }
        let profile = &self.skin.lofts[3].profile;
        let (low, high) = profile.range();
        profile.at((-z).clamp(low, high))
    }

    fn cage_foot(&self, z: f32) -> [f32; 4] {
        let k = self.rig.scale;
        let field = |p: Vec3| self.leg(p);
        // The foot's length: from the heel's back to the toe's tip, at the foot's own height.
        let z = z.clamp(self.toe + 0.004 * k, self.back - 0.004 * k);
        let low = 0.012 * k;
        // The middle of the foot across at this place: where a level ray finds skin both ways.
        let at = vec3(self.rig.ankle.x, low, z);
        if field(at) >= 0.0 {
            return [low, low, 0.004 * k, 0.004 * k];
        }
        let inner = exit(&field, at, Vec3::X, 0.12);
        let outer = exit(&field, at, -Vec3::X, 0.12);
        let sole = exit(&field, at, -Vec3::Y, 0.05);
        // The top of the foot, not the shin: no higher than the instep runs in front of the ankle.
        let up = exit(&field, at, Vec3::Y, 0.2).min(self.rig.ankle.y * 0.9 - low);
        [up, sole, inner, outer]
    }

    /// The last's section across the foot at `z`: inner and outer half widths, and its top.
    pub fn section(&self, z: f32) -> (f32, f32, f32) {
        let (k, d) = (self.rig.scale, &self.d);
        let ball = self.rig.ball.z;
        let (ease, depth) = (d.width * k / 1000.0, d.toe_depth * k / 1000.0);
        let here = self.foot(z);
        let at_ball = self.foot(ball);
        let tall = |r: [f32; 4]| r[0] + r[1];
        if z < ball {
            // The toe box: closing in plan and in height toward the front.
            let t = ((ball - z) / (ball - self.front)).clamp(0.0, 1.0);
            let p = lerp(1.5, 3.4, d.toe_round);
            let q = lerp(1.1, 2.4, d.toe_round);
            let plan = (1.0 - t.powf(p)).max(0.0).powf(1.0 / q);
            let up = (1.0 - t.powf(3.2)).max(0.0).powf(0.42);
            let tip = lerp(0.016 * k, 0.026 * k, d.toe_round) + depth;
            let height = lerp(tall(at_ball) + depth, tip, smooth(0.0, 1.0, t));
            ((at_ball[2] + ease) * plan, (at_ball[3] + ease) * plan, 0.006 + (height - 0.006) * up)
        } else {
            let mut height = tall(here) + depth + self.dome(z);
            // The heel's counter stands up to the collar and closes round behind.
            let heel = smooth(-0.045 * k, 0.0, z);
            height = lerp(height, height.max(d.collar * k / 1000.0), heel);
            let round = 0.032 * k;
            let t = ((z - (self.rear - round)) / round).clamp(0.0, 1.0);
            let plan = (1.0 - t.powf(2.4)).max(0.0).powf(0.5);
            // A shoe is waisted a little at the arch, not as much as a foot.
            ((here[2] + ease) * plan, (here[3] + ease) * plan, height)
        }
    }

    /// The tip moves toward the big toe as it gets pointed.
    pub fn axis(&self, z: f32) -> f32 {
        let t = ((self.rig.ball.z - z) / (self.rig.ball.z - self.front)).clamp(0.0, 1.0);
        self.rig.ankle.x + (1.0 - self.d.toe_round) * 0.012 * self.rig.scale * t * t
    }

    /// The back of the last at height `y` on the foot's own line: `rear_at` where the heel's
    /// section reaches it, else where the rounded section ends in front of it.
    pub fn back_at(&self, y: f32) -> f32 {
        let mut z = self.rear_at(y);
        let stop = z - 0.08 * self.rig.scale;
        while z > stop && self.foot_part(vec3(self.axis(z), y, z)) > 0.0 {
            z -= 0.0005;
        }
        z
    }

    fn foot_part(&self, p: Vec3) -> f32 {
        let z = p.z.clamp(self.front, self.rear);
        let (inner, outer, top) = self.section(z);
        let dx = p.x - self.axis(z);
        let middle = top * 0.4;
        let rx = (if dx > 0.0 { inner } else { outer }).max(1e-4);
        let (ry, n) = if p.y > middle { ((top - middle).max(1e-4), if self.d.flat_profile == 1 { 2.3 } else { 2.1 }) } else { (middle + 0.0022, 4.5) };
        let u = (dx.abs() / rx).powf(n) + ((p.y - middle).abs() / ry).powf(n);
        let d = (u.powf(1.0 / n) - 1.0) * rx.min(ry);
        d.max(self.front - p.z).max(p.z - self.rear_at(p.y))
    }

    /// How far back the last reaches at height `y` above the foot's sole: a rounded heel
    /// bulge low down, then the hollow behind the ankle where the Achilles tendon runs.
    pub fn rear_at(&self, y: f32) -> f32 {
        let k = self.rig.scale;
        if self.d.flat_profile == 1 {
            return self.rear;
        }
        // Behind the ankle the last follows the Achilles: the skin's own back, with a little
        // ease, so the hollow is as deep as the leg's. Below that it is the rounded heel.
        let at = (y / 0.002).clamp(0.0, 119.999);
        let (i, t) = (at as usize, at.fract());
        let (a, b) = (self.skin_back[i], self.skin_back[i + 1]);
        let skin = if a.is_nan() || b.is_nan() { return self.rear } else { a + (b - a) * t };
        let low = 0.003 * k * (1.0 - smooth(0.0, 0.034 * k, y));
        if self.d.flat_profile == 2 {
            // The first attempt: a straight back that leans in a little above the heel but
            // stands as far off the tendon as it did on the body it was drawn on (18 mm).
            let wall = self.rear - low - 0.013 * k * smooth(0.040 * k, 0.085 * k, y);
            return wall.max((skin + 0.018 * k).min(self.rear - low));
        }
        // The counter cups the heel: a rounded bulge a little behind the bone, at the height
        // where the heel bone is widest, then the shoe hugs the tendon.
        let cup = 0.005 * k * (-((y - 0.034 * k) / (0.028 * k)).powi(2)).exp();
        (skin + 0.0075 * k + cup).min(self.rear - low)
    }

    /// The rise of the instep over the straight ramp from the ball to the shin: a dome that
    /// climbs fast off the toe joints, is highest just in front of the ankle and gives way
    /// behind it.
    pub fn dome(&self, z: f32) -> f32 {
        let k = self.rig.scale;
        if self.d.flat_profile == 1 {
            return 0.0;
        }
        if self.d.flat_profile == 2 {
            let peak = -0.045 * k;
            let t = ((z - ball_z(self)) / (peak - ball_z(self))).clamp(0.0, 1.0);
            return 0.016 * k * (1.0 - (1.0 - t).powi(2)) * (1.0 - smooth(peak, 0.012 * k, z));
        }
        let ball = self.rig.ball.z;
        let peak = -0.055 * k;
        let t = ((z - ball) / (peak - ball)).clamp(0.0, 1.0);
        0.026 * k * (1.0 - (1.0 - t).powi(3)) * (1.0 - smooth(peak, 0.012 * k, z))
    }

    /// The leg's centre at height `y` and the shaft's radii there: front, back, inner, outer.
    pub fn shaft_section(&self, y: f32) -> (Vec3, [f32; 4]) {
        let (k, d) = (self.rig.scale, &self.d);
        let leg = &self.skin.lofts[2];
        let (_, knee, ankle, start) = *leg.segments.iter().find(|s| s.0 == "calf").expect("a calf");
        let t = ((knee.y - y) / (knee.y - ankle.y)).clamp(-0.1, 1.0);
        let centre = knee + (ankle - knee) * t;
        let here = if self.shaft.is_empty() {
            leg.profile.at(start + t * knee.distance(ankle))
        } else {
            let at = (y.max(0.0) / 0.002).min(self.shaft.len() as f32 - 1.001);
            let (i, f) = (at as usize, at.fract());
            std::array::from_fn(|c| self.shaft[i][c] + (self.shaft[i + 1][c] - self.shaft[i][c]) * f)
        };
        let flare = d.flare * k / 1000.0 * smooth(self.top - 0.12, self.top, y);
        let ease = d.shaft_ease * k / 1000.0;
        (vec3(centre.x, y, centre.z), here.map(|r| r + ease + flare))
    }

    fn shaft_part(&self, p: Vec3) -> f32 {
        let (centre, r) = self.shaft_section(p.y.min(self.top.max(self.rig.ankle.y) + 0.05));
        let (front, side) = (centre.z - p.z, p.x - centre.x);
        let a = if front >= 0.0 { r[0] } else { r[1] };
        let b = if side >= 0.0 { r[2] } else { r[3] };
        let u = (front / a).powi(2) + (side / b).powi(2);
        ((u.sqrt() - 1.0) * a.min(b)).max(self.rig.ankle.y - 0.012 - p.y)
    }

    /// Distance to the last, negative inside. It always holds the skin with room to spare.
    pub fn distance(&self, p: Vec3) -> f32 {
        let mut d = self.foot_part(p);
        if self.top > 0.0 {
            let s = self.shaft_part(p);
            let blend = 0.016;
            let h = (blend - (d - s).abs()).max(0.0) / blend;
            d = d.min(s) - h * h * blend * 0.25;
        }
        d.min(self.skin_distance(p) - self.gap())
    }

    pub fn gap(&self) -> f32 {
        0.0042 * self.rig.scale
    }

    /// The pivot the sections turn about, in front of and above the ankle.
    fn pivot(&self) -> (f32, f32) {
        (0.128 * self.rig.scale, -0.064 * self.rig.scale)
    }

    fn toe_length(&self) -> f32 {
        self.pivot().1 - self.front
    }

    /// `u` where the section across the foot at `z` (forward of the pivot) lies.
    pub fn u_of_z(&self, z: f32) -> f32 {
        (z - self.front).clamp(0.0, self.toe_length())
    }

    /// `u` where the section at height `y` of the shaft lies.
    pub fn u_of_y(&self, y: f32) -> f32 {
        self.toe_length() + FAN + (y - self.pivot().0)
    }

    /// Where the rows of a shoe stop: past the fan for a low shoe, at the top of a shaft.
    pub fn u_end(&self) -> f32 {
        if self.top > 0.0 { self.u_of_y(self.top.max(self.pivot().0 + 0.01)) } else { self.toe_length() + FAN }
    }

    pub fn fan_start(&self) -> f32 {
        self.toe_length()
    }

    pub fn pivot_height(&self) -> f32 {
        self.pivot().0
    }

    /// The section's middle, its upward axis, and how far a ray may go along it.
    pub fn frame(&self, u: f32) -> (Vec3, Vec3, f32) {
        let (py, pz) = self.pivot();
        let first = self.toe_length();
        let heart = |z: f32| self.section(z).2 * 0.42;
        if u <= first {
            let z = self.front + u.max(0.0);
            return (vec3(self.axis(z), heart(z), z), Vec3::Y, 0.2);
        }
        let leg = |y: f32| self.shaft_section(y).0;
        if u <= first + FAN {
            let t = (u - first) / FAN;
            let angle = t * std::f32::consts::FRAC_PI_2;
            let down = vec3(0.0, -angle.cos(), angle.sin());
            let reach = lerp(py - heart(pz), leg(py).z - pz, t);
            let x = lerp(self.axis(pz), leg(py).x, t);
            return (vec3(x, py, pz) + down * reach, -down, reach * 0.97);
        }
        let y = py + (u - first - FAN);
        let c = leg(y);
        (c, -Vec3::Z, 0.2)
    }

    /// The point of the last's skin at `(u, phi)` and the way out there.
    pub fn at(&self, u: f32, phi: f32) -> (Vec3, Vec3) {
        let field = |p: Vec3| self.distance(p);
        let (centre, up, limit) = self.frame(u);
        let (sin, cos) = phi.to_radians().sin_cos();
        let way = Vec3::X * cos + up * sin;
        let far = if sin > 0.05 { (limit / sin).min(0.2) } else { 0.2 };
        let r = if field(centre) < 0.0 { exit(&field, centre, way, far) } else { 0.0 };
        let p = centre + way * r;
        // At the very tip the ring is a point and faces forward.
        let n = if r < 1e-4 { -Vec3::Z } else { gradient(&field, p) };
        (p, n)
    }

    /// The split of a tabi, in the bind pose: where it lies across, how wide it opens at the
    /// tip, and how far back it runs.
    pub fn tabi_split(&self) -> (f32, f32, f32) {
        let k = self.rig.scale;
        (self.rig.ankle.x + 0.011 * k, 0.0085 * k, self.toe + 0.032 * k)
    }

    /// A level ring round the shaft: `phi` 90 is the front of the shin, 0 the inner side.
    pub fn ring_at(&self, y: f32, phi: f32) -> (Vec3, Vec3) {
        let field = |p: Vec3| self.distance(p);
        let centre = self.shaft_section(y).0;
        let (sin, cos) = phi.to_radians().sin_cos();
        let way = vec3(cos, 0.0, -sin);
        let p = if field(centre) < 0.0 { centre + way * exit(&field, centre, way, 0.2) } else { centre };
        (p, gradient(&field, p))
    }

    /// The point on the skin of the wearer (grown by `gap`) from `centre` along `way`.
    pub fn on_skin(&self, centre: Vec3, way: Vec3, gap: f32) -> (Vec3, Vec3) {
        let field = |p: Vec3| self.skin_distance(p) - gap;
        let p = centre + way * if field(centre) < 0.0 { exit(&field, centre, way, 0.16) } else { 0.0 };
        (p, gradient(&field, p))
    }
}

fn ball_z(last: &Last) -> f32 {
    last.rig.ball.z
}
