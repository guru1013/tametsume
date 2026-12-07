//! Optional mass: the keyed poses become targets that a damped spring has to chase.
//! At weight 0 nothing here runs, so the authored anime timing is untouched.

use crate::pose::Pose;
use glam::Vec3;
use std::f32::consts::{PI, TAU};

const ZETA: f32 = 0.55;
const SUBSTEPS: u32 = 4;

#[derive(Clone, Copy)]
struct Spring {
    value: Vec3,
    velocity: Vec3,
}

impl Spring {
    fn new(value: Vec3) -> Self {
        Self { value, velocity: Vec3::ZERO }
    }

    fn step(&mut self, target: Vec3, hz: f32, dt: f32) -> Vec3 {
        let w = TAU * hz;
        self.velocity += ((target - self.value) * w * w - self.velocity * 2.0 * ZETA * w) * dt;
        self.value += self.velocity * dt;
        self.value
    }
}

fn channels(p: &mut Pose) -> [&mut Vec3; 9] {
    [
        &mut p.hips,
        &mut p.hips_turn,
        &mut p.chest_turn,
        &mut p.waist_turn,
        &mut p.right_hand,
        &mut p.left_hand,
        &mut p.blade,
        &mut p.left_blade,
        &mut p.head_turn,
    ]
}

/// Sample `at(time)` into frames, chasing it with springs when `weight` is above 0.
pub fn apply(at: impl Fn(f32) -> Pose, start: f32, count: usize, fps: u32, weight: f32) -> Vec<Pose> {
    let dt = 1.0 / fps as f32;
    if weight <= 0.0 {
        return (0..count).map(|i| at(start + i as f32 * dt)).collect();
    }
    let weight = weight.min(1.0);
    // Heavier means a lower natural frequency. Reading the target slightly ahead
    // cancels the spring's lag, so the hit still lands near its key.
    let hz = 14.0 - 10.0 * weight;
    let lead = ZETA / (PI * hz);

    let mut first = at(start);
    let mut springs = channels(&mut first).map(|c| Spring::new(*c));
    let h = dt / SUBSTEPS as f32;
    (0..count)
        .map(|i| {
            let t = start + i as f32 * dt;
            let mut pose = at(t);
            for sub in 0..SUBSTEPS {
                let mut target = at(t - dt + (sub + 1) as f32 * h + lead);
                for (spring, channel) in springs.iter_mut().zip(channels(&mut target)) {
                    if i > 0 {
                        spring.step(*channel, hz, h);
                    }
                }
            }
            for (spring, channel) in springs.iter().zip(channels(&mut pose)) {
                *channel = spring.value;
            }
            pose.blade = pose.blade.normalize_or(Vec3::NEG_Z);
            pose.left_blade = pose.left_blade.normalize_or(Vec3::NEG_Z);
            pose
        })
        .collect()
}
