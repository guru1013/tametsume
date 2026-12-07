//! Hand shapes: a handful of numbers drive the fifteen finger joints of each hand.

use crate::skeleton::{Skeleton, finger};
use crate::spec::HandSpec;
use glam::{Quat, Vec3};

#[derive(Clone, Copy, Debug)]
pub struct Hand {
    /// How far each finger is closed, 0..1, thumb first.
    pub curl: [f32; 5],
    /// Fingers fanned apart (1) or pressed together (below 0).
    pub spread: f32,
    /// Bend the finger ends while the knuckles stay open: claws.
    pub hook: f32,
}

const fn shape(curl: [f32; 5], spread: f32, hook: f32) -> Hand {
    Hand { curl, spread, hook }
}

/// Every shape a motion file can name.
pub const SHAPES: &[(&str, Hand)] = &[
    ("relax", Hand::RELAX),
    ("grip", Hand::GRIP),
    ("trigger", Hand::TRIGGER),
    ("open", shape([0.0, 0.0, 0.0, 0.0, 0.0], 0.1, 0.0)),
    ("spread", shape([0.0, 0.0, 0.0, 0.0, 0.0], 1.0, 0.0)),
    ("blade", shape([0.5, 0.0, 0.0, 0.0, 0.0], -0.4, 0.0)),
    ("fist", shape([0.7, 1.0, 1.0, 1.0, 1.0], -0.2, 0.0)),
    ("claw", shape([0.3, 0.55, 0.55, 0.6, 0.65], 0.8, 1.0)),
    ("point", shape([0.75, 0.0, 1.0, 1.0, 1.0], 0.0, 0.0)),
    ("seal", shape([0.8, 0.0, 0.0, 1.0, 1.0], -0.4, 0.0)),
    ("victory", shape([0.8, 0.0, 0.0, 1.0, 1.0], 1.0, 0.0)),
    ("gun", shape([0.0, 0.0, 1.0, 1.0, 1.0], 0.0, 0.0)),
    ("thumbs_up", shape([0.0, 1.0, 1.0, 1.0, 1.0], -0.2, 0.0)),
];

impl Hand {
    pub const RELAX: Hand = shape([0.2, 0.18, 0.28, 0.36, 0.44], 0.0, 0.0);
    /// Around a handle.
    pub const GRIP: Hand = shape([0.55, 0.82, 0.88, 0.93, 0.95], -0.2, 0.0);
    /// Around a pistol grip with the index on the trigger.
    pub const TRIGGER: Hand = shape([0.4, 0.35, 0.9, 0.95, 0.95], -0.2, 0.0);

    pub fn parse(spec: &HandSpec) -> Result<Hand, String> {
        match spec {
            HandSpec::Name(name) => SHAPES.iter().find(|(n, _)| n == name).map(|s| s.1).ok_or_else(|| {
                let known: Vec<&str> = SHAPES.iter().map(|s| s.0).collect();
                format!("unknown hand shape `{name}` (known: {})", known.join(", "))
            }),
            HandSpec::Curl(curl) => Ok(shape(curl.map(|c| c.clamp(0.0, 1.0)), 0.0, 0.0)),
        }
    }

    pub fn lerp(&self, to: Hand, x: f32) -> Hand {
        let mix = |a: f32, b: f32| a + (b - a) * x;
        shape(
            std::array::from_fn(|i| mix(self.curl[i], to.curl[i])),
            mix(self.spread, to.spread),
            mix(self.hook, to.hook),
        )
    }

    /// Each joint's rotation relative to the hand, `[finger][joint]`. `side` 0 is left.
    pub fn rotations(&self, skeleton: &Skeleton, side: usize) -> [[Quat; 3]; 5] {
        let outward = if side == 0 { -1.0 } else { 1.0 };
        std::array::from_fn(|digit| {
            let curl = self.curl[digit];
            let (base, axis, angles) = if digit == 0 {
                // The thumb folds across the palm rather than straight down.
                let along = skeleton.offset(finger(side, 0, 1)).normalize();
                let axis = along.cross(Vec3::new(0.0, -0.6, 1.0)).normalize();
                (Quat::IDENTITY, axis, [35.0, 45.0, 60.0])
            } else {
                let fan = [1.0, 0.1, -0.7, -1.5][digit - 1] * self.spread * 11.0 * outward;
                let hook = self.hook.clamp(0.0, 1.0);
                (
                    Quat::from_rotation_y(fan.to_radians()),
                    Vec3::Z * -outward,
                    [80.0 * (1.0 - 0.85 * hook), 95.0, 70.0 * (1.0 + 0.2 * hook)],
                )
            };
            let mut total = base;
            angles.map(|a| {
                total *= Quat::from_axis_angle(axis, (a * curl).to_radians());
                total
            })
        })
    }
}
