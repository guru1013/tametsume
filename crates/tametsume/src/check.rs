//! Numbers that catch what a reviewer would otherwise have to spot by eye.

use crate::compile::{Clip, FPS};
use crate::skeleton::Bone;
use crate::solve::Solved;
use crate::spec::Kind;
use glam::Vec3;
use serde::Serialize;

#[derive(Serialize)]
pub struct Issue {
    pub level: &'static str,
    pub code: &'static str,
    pub t: f32,
    pub message: String,
}

#[derive(Serialize)]
pub struct Report {
    pub name: String,
    pub seconds: f32,
    pub hit_at: Vec<f32>,
    pub peak_tip_speed_mps: f32,
    pub peak_tip_speed_at: f32,
    /// Smallest gap between the blade and her own head, body or legs (cm).
    pub blade_clearance_cm: f32,
    pub foot_slide_cm: f32,
    pub max_overreach_cm: f32,
    pub max_wrist_bend_deg: f32,
    /// Largest joint jump from the previous attack's cancel frame to this one's start (cm).
    pub seam_cm: Option<f32>,
    pub issues: Vec<Issue>,
}

fn segment_distance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> f32 {
    // Sampled: plenty for a centimetre-level report on short segments.
    let mut best = f32::MAX;
    for i in 0..=24 {
        let a = p1.lerp(q1, i as f32 / 24.0);
        let d = q2 - p2;
        let t = if d.length_squared() > 1e-8 {
            ((a - p2).dot(d) / d.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };
        best = best.min(a.distance(p2 + d * t));
    }
    best
}

/// Largest distance any joint or the blade jumps between two frames.
fn jump(a: &Solved, b: &Solved) -> f32 {
    let joints = a.position.iter().zip(&b.position).map(|(a, b)| a.distance(*b));
    joints.fold(a.tip.distance(b.tip), f32::max)
}

pub fn check(clip: &Clip, previous: Option<&Clip>) -> Report {
    use Bone::*;
    let dt = 1.0 / FPS as f32;
    let frames = &clip.frames;
    let mut issues = Vec::new();
    let mut clearance = (f32::MAX, 0.0, "");
    let mut slide = 0.0;
    let mut over = (0.0f32, 0.0, 0, Vec3::ZERO);
    let mut wrist = (0.0f32, 0.0);
    let mut peak = (0.0f32, 0.0);

    for (i, f) in frames.iter().enumerate() {
        let t = i as f32 * dt;
        let p = |b: Bone| f.position[b as usize];
        let head = p(Head) + f.rotation[Head as usize] * Vec3::new(0.0, 0.08, 0.0);
        let body: [(&str, Vec3, Vec3, f32); 6] = [
            ("head", head, head, 0.095),
            ("torso", p(Hips), p(UpperChest), 0.115),
            ("left thigh", p(LUpperLeg), p(LLowerLeg), 0.065),
            ("right thigh", p(RUpperLeg), p(RLowerLeg), 0.065),
            ("left shin", p(LLowerLeg), p(LFoot), 0.045),
            ("right shin", p(RLowerLeg), p(RFoot), 0.045),
        ];
        // The blade starts just above the guard, so the fist itself is not counted.
        let mut parts = Vec::new();
        match f.kind {
            Kind::Pistol => {}
            // A hammer hurts only at its head, which is fat; a staff is long at both ends.
            Kind::Hammer => parts.push((f.grip.lerp(f.tip, 0.8), f.tip, 0.06)),
            Kind::Staff => {
                parts.push((f.grip.lerp(f.tip, 0.12), f.tip, 0.01));
                parts.push((f.pommel, f.grip.lerp(f.pommel, 0.3), 0.01));
            }
            Kind::Sword | Kind::Dual => parts.push((f.grip.lerp(f.tip, 0.12), f.tip, 0.0)),
        }
        if let Some([grip, tip]) = f.off {
            parts.push((grip.lerp(tip, 0.12), tip, 0.0));
        }
        for (what, a, b, radius) in body {
            for &(from, to, thick) in &parts {
                let gap = segment_distance(from, to, a, b) - radius - thick;
                if gap < clearance.0 {
                    clearance = (gap, t, what);
                }
            }
        }
        // Only at key poses: a limb straightening while it travels between them is normal.
        let on_key = clip.key_times.iter().any(|k| (k - t).abs() <= dt * 0.5);
        for (limb, &o) in f.overreach.iter().enumerate() {
            if on_key && o > over.0 {
                over = (o, t, limb, f.miss[limb]);
            }
        }
        if f.wrist_bend > wrist.0 {
            wrist = (f.wrist_bend, t);
        }
        if i > 0 {
            let last = &frames[i - 1];
            let mut speed = f.tip.distance(last.tip) / dt;
            if let (Some(a), Some(b)) = (last.off, f.off) {
                speed = speed.max(a[1].distance(b[1]) / dt);
            }
            if speed > peak.0 {
                peak = (speed, t);
            }
            for foot in [LFoot, RFoot] {
                let (a, b) = (last.position[foot as usize], p(foot));
                if a.y < clip.ankle + 0.007 && b.y < clip.ankle + 0.007 {
                    let moved = Vec3::new(b.x - a.x, 0.0, b.z - a.z).length();
                    if moved > 0.004 {
                        slide += moved;
                    }
                }
            }
        }
    }

    let mut issue = |level, code, t: f32, message: String| {
        issues.push(Issue { level, code, t: (t * 1000.0).round() / 1000.0, message });
    };
    if clearance.0 == f32::MAX {
        clearance.0 = 1.0;
    }
    if clearance.0 < 0.0 {
        issue("error", "blade_hits_body", clearance.1, format!(
            "blade passes {:.1} cm into the {}; move `right_hand` away or change `blade` near this time",
            -clearance.0 * 100.0, clearance.2));
    } else if clearance.0 < 0.03 {
        issue("warning", "blade_close", clearance.1,
            format!("blade passes {:.1} cm from the {}", clearance.0 * 100.0, clearance.2));
    }
    if over.0 > 0.02 {
        let limb = ["right_hand", "left_hand", "left_foot", "right_foot"][over.2];
        issue("warning", "out_of_reach", over.1,
            format!("`{limb}` is {:.0} cm beyond reach; move it by [{:.2}, {:.2}, {:.2}] or move the hips",
                over.0 * 100.0, over.3.x, over.3.y, over.3.z));
    }
    if wrist.0 > 75.0 {
        issue("warning", "wrist_bent", wrist.1, format!(
            "wrist bends {:.0} degrees; point `blade` more across the forearm or move `right_elbow`", wrist.0));
    }
    if slide > 0.04 {
        issue("warning", "foot_slide", 0.0,
            format!("planted feet slide {:.0} cm in total", slide * 100.0));
    }
    for &hit in &clip.hits {
        if (peak.1 - hit).abs() > 0.07 {
            issue("warning", "weak_impact", peak.1, format!(
                "the blade is fastest at {:.2} s but the hit key is at {hit:.2} s; ease into the hit with `in`", peak.1));
        }
    }

    let seam = previous.and_then(|p| Some(jump(&p.frames[p.cancel_frame()?], &frames[0]) * 100.0));
    if let Some(cm) = seam.filter(|&cm| cm > 3.0) {
        issue("warning", "seam_gap", 0.0,
            format!("jumps {cm:.0} cm when taking over from the previous attack"));
    }

    // An attack that stands like the idle pose reads as weightless however fast it is.
    if let Some(&hit) = clip.hits.first() {
        let at = &frames[((hit * FPS as f32).round() as usize).min(frames.len() - 1)];
        let spread = |f: &Solved| f.position[LFoot as usize].distance(f.position[RFoot as usize]);
        let drop = frames[0].position[Hips as usize].y - at.position[Hips as usize].y;
        if drop < 0.04 && spread(at) - spread(&frames[0]) < 0.08 && frames[0].kind != Kind::Pistol {
            issue("hint", "stiff_hit", hit,
                "the hit stands like the first pose; drop the hips, widen the stance or step into it".into());
        }
    }

    Report {
        name: clip.name.clone(),
        seconds: (frames.len() - 1) as f32 * dt,
        hit_at: clip.hits.clone(),
        peak_tip_speed_mps: peak.0,
        peak_tip_speed_at: peak.1,
        blade_clearance_cm: clearance.0 * 100.0,
        foot_slide_cm: slide * 100.0,
        max_overreach_cm: over.0 * 100.0,
        max_wrist_bend_deg: wrist.0,
        seam_cm: seam,
        issues,
    }
}
