//! The leg's three bones below the knee: where they are, how shoes and skin are weighted to
//! them, and how a pose moves a point.

use super::mesh::smooth;
use crate::Wearer;
use glam::{Mat3, Vec3, vec3};

/// Indices into `BONES` for the left side: lower leg, foot, toes. The right side is 4 more.
pub const LEG: u8 = 12;
pub const FOOT: u8 = 13;
pub const TOES: u8 = 14;

/// The left leg's joints.
#[derive(Clone, Copy)]
pub struct Rig {
    pub knee: Vec3,
    pub ankle: Vec3,
    pub ball: Vec3,
    /// Metres per metre of the standard 1.6 m figure.
    pub scale: f32,
}

/// Angles about +X in radians (positive raises the toes) and the lift of the whole figure.
#[derive(Clone, Copy, Default)]
pub struct Pose {
    pub foot: f32,
    pub toes: f32,
    pub rise: f32,
}

pub type Weights = [(u8, f32); 4];

pub fn weights(leg: f32, toes: f32) -> Weights {
    let leg = leg.clamp(0.0, 1.0);
    let toes = toes.clamp(0.0, 1.0 - leg);
    [(LEG, leg), (FOOT, 1.0 - leg - toes), (TOES, toes), (0, 0.0)]
}

impl Rig {
    pub fn new(wearer: &Wearer) -> Rig {
        let joint = |n: &str| wearer.joint(n).expect("a leg joint");
        Rig { knee: joint("leftLowerLeg"), ankle: joint("leftFoot"), ball: joint("leftToes"), scale: wearer.height() / 1.6 }
    }

    fn blend(&self, p: Vec3, ankle: (f32, f32), ball: f32) -> Weights {
        let k = self.scale;
        // Low on the instep the foot keeps the front; above the ankle everything is the shin's.
        let front = smooth(-0.085 * k, -0.045 * k, p.z);
        let high = smooth(self.ankle.y + 0.05 * k, self.ankle.y + 0.10 * k, p.y);
        let leg = smooth(self.ankle.y + ankle.0 * k, self.ankle.y + ankle.1 * k, p.y) * (front + (1.0 - front) * high);
        let toes = smooth(self.ball.z + ball * k, self.ball.z - ball * k, p.z);
        weights(leg, toes)
    }

    /// How a shoe is weighted at a bind place.
    pub fn shoe(&self, p: Vec3) -> Weights {
        self.blend(p, (-0.022, 0.034), 0.016)
    }

    /// How the skin is taken to be weighted, for the checks: a little tighter at both joints
    /// than the shoe, as a body is.
    pub fn skin(&self, p: Vec3) -> Weights {
        self.blend(p, (-0.026, 0.028), 0.016)
    }

    /// The blended movement of a left-side point: `q = m * p + t`.
    pub fn movement(&self, w: &Weights, pose: Pose) -> (Mat3, Vec3) {
        let up = vec3(0.0, pose.rise, 0.0);
        let foot = Mat3::from_rotation_x(pose.foot);
        let foot_t = self.ankle - foot * self.ankle + up;
        let toes = foot * Mat3::from_rotation_x(pose.toes);
        let at = foot * self.ball + foot_t;
        let toes_t = at - toes * self.ball;
        let mut m = Mat3::ZERO;
        let mut t = Vec3::ZERO;
        for &(bone, weight) in w {
            if weight <= 0.0 {
                continue;
            }
            let (r, s) = match (bone - LEG) % 4 {
                0 => (Mat3::IDENTITY, up),
                1 => (foot, foot_t),
                _ => (toes, toes_t),
            };
            m += r * weight;
            t += s * weight;
        }
        (m, t)
    }

    pub fn posed(&self, p: Vec3, w: &Weights, pose: Pose) -> Vec3 {
        let (m, t) = self.movement(w, pose);
        m * p + t
    }

    /// The bind place that the pose carries to `q`.
    pub fn unposed(&self, q: Vec3, w: &Weights, pose: Pose) -> Vec3 {
        let (m, t) = self.movement(w, pose);
        m.inverse() * (q - t)
    }

    /// Where the heel bears, behind the ankle.
    pub fn heel(&self) -> Vec3 {
        vec3(self.ankle.x, 0.0, 0.025 * self.scale)
    }

    /// The stance for a shoe `sole` thick under the ball and `heel` thick under the heel: the
    /// foot pitched toes-down, the toes flat again, and the figure lifted.
    pub fn stance(&self, sole: f32, heel: f32) -> Pose {
        let under_heel = |angle: f32| {
            let pose = self.stance_at(angle, sole);
            self.posed(self.heel(), &weights(0.0, 0.0), pose).y
        };
        let (mut a, mut b) = (0.0f32, 1.2f32);
        for _ in 0..30 {
            let m = (a + b) / 2.0;
            if under_heel(m) > heel { b = m } else { a = m }
        }
        self.stance_at(if heel - sole < 1e-5 { 0.0 } else { (a + b) / 2.0 }, sole)
    }

    fn stance_at(&self, pitch: f32, sole: f32) -> Pose {
        let pose = Pose { foot: -pitch, toes: pitch, rise: 0.0 };
        let moved = self.posed(self.ball, &weights(0.0, 1.0), pose);
        Pose { rise: sole - (moved.y - self.ball.y), ..pose }
    }
}
