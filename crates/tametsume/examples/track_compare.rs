//! `cargo run --release --example track_compare -- <motion.toml> <out dir> <track>...`
//!
//! Compiles one motion at each `[feel] track` value given and writes, for each, the game-camera
//! picture of every frame (`<track>/NNNN.png`) and the angles that show lag and overshoot
//! (`<track>.csv`: per frame, the chest's turn against the pelvis, the head's against the chest,
//! both elbows' and knees' bend, in degrees, and the pelvis's height in metres).

use glam::{Quat, Vec3};
use std::path::Path;
use tametsume::preview::{GAME, render};
use tametsume::skeleton::{Bone, Skeleton};

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [motion, out, tracks @ ..] = &args[..] else {
        return Err("usage: track_compare <motion.toml> <out dir> <track>...".into());
    };
    let skeleton = Skeleton::default();
    for track in tracks {
        let value: f32 = track.parse().map_err(|e| format!("{track}: {e}"))?;
        let clip = tametsume::load(Path::new(motion), &skeleton, &[("track".into(), value)])?.clip;
        let dir = Path::new(out).join(track);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut csv = String::from("frame,t,chest_twist,chest_bend,head_turn,right_elbow,left_elbow,hips_y,right_knee,left_knee,hit\n");
        let hits: Vec<usize> = clip.hits.iter().map(|t| (t * 60.0).round() as usize).collect();
        for (i, f) in clip.frames.iter().enumerate() {
            render(&clip, i, GAME, 240, 240).save(&dir.join(format!("{i:04}.png")))?;
            let local = |b: Bone, of: Bone| f.rotation[of as usize].inverse() * f.rotation[b as usize];
            let twist = |q: Quat, axis: Vec3| {
                let p = axis * Vec3::new(q.x, q.y, q.z).dot(axis);
                let t = Quat::from_xyzw(p.x, p.y, p.z, q.w).normalize();
                let (a, angle) = t.to_axis_angle();
                let angle = if angle > std::f32::consts::PI { angle - std::f32::consts::TAU } else { angle };
                angle.to_degrees() * a.dot(axis).signum()
            };
            let chest = local(Bone::UpperChest, Bone::Hips);
            let bend = (chest * Vec3::Y).angle_between(Vec3::Y).to_degrees();
            let head = local(Bone::Head, Bone::UpperChest);
            let elbow = |up: Bone, low: Bone, hand: Bone| {
                let p = &f.position;
                (p[low as usize] - p[up as usize]).angle_between(p[hand as usize] - p[low as usize]).to_degrees()
            };
            csv += &format!(
                "{i},{:.4},{:.3},{:.3},{:.3},{:.3},{:.3},{:.4},{:.3},{:.3},{}\n",
                i as f32 / 60.0,
                twist(chest, Vec3::Y),
                bend,
                twist(head, Vec3::Y),
                elbow(Bone::RUpperArm, Bone::RLowerArm, Bone::RHand),
                elbow(Bone::LUpperArm, Bone::LLowerArm, Bone::LHand),
                f.position[Bone::Hips as usize].y,
                elbow(Bone::RUpperLeg, Bone::RLowerLeg, Bone::RFoot),
                elbow(Bone::LUpperLeg, Bone::LLowerLeg, Bone::LFoot),
                hits.contains(&i) as u8,
            );
        }
        std::fs::write(Path::new(out).join(format!("{track}.csv")), csv).map_err(|e| e.to_string())?;
    }
    Ok(())
}
