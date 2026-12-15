//! Which way the weapon leaves the fist. A closed hand holds a haft across the palm: the end
//! toward the thumb comes out between thumb and forefinger, the other end out under the little
//! finger. An ordinary grip has the blade on the thumb side and the butt on the little-finger
//! side; a reversed grip (sakate, `[weapon] reversed = true`) the other way round. A weapon whose
//! short end, the handle, leaves on the side its grip does not allow is held in a way no hand
//! can hold it, whatever the arm does: `grip_inverted`.

use crate::check::Issue;
use crate::compile::{Clip, FPS};
use crate::skeleton::{Bone, Skeleton, finger};
use crate::solve::Solved;
use crate::spec::Kind;
use glam::Vec3;

/// Past this share of the thumb axis the end has clearly left by that side: about 30 degrees
/// off the palm's middle plane. An ordinary grip puts the butt at -0.8 to -1 (measured below).
pub const SIDE: f32 = 0.5;

/// Degrees within which the handle continues the forearm out past the knuckles: the butt
/// sticking out ahead of the arm. An ordinary grip puts it 50 or more off that line, since
/// the blade is never more than 130 off the forearm (`grip_off`).
pub const AHEAD_DEG: f32 = 35.0;

/// The thumb side of each hand, `side` 0 left, in the hand's own (T-pose) frame: from the
/// wrist toward the thumb's root, square to the line of the fingers.
pub fn thumb_axis(skeleton: &Skeleton, side: usize) -> Vec3 {
    let hand = if side == 0 { Bone::LHand } else { Bone::RHand } as usize;
    let along = skeleton.rest[finger(side, 2, 0)] - skeleton.rest[hand];
    let thumb = skeleton.rest[finger(side, 0, 0)] - skeleton.rest[hand];
    let along = along.normalize_or(Vec3::X);
    (thumb - along * thumb.dot(along)).normalize_or(Vec3::NEG_Z)
}

/// How one hand holds its weapon on one frame.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    /// The butt's direction on the thumb axis, -1 (little-finger side) to 1 (thumb side).
    pub butt_thumb: f32,
    /// Degrees between the butt's direction and the forearm continued past the wrist.
    pub butt_ahead_deg: f32,
}

/// Each hand that holds a blade on this frame, right first: which side the butt leaves. The
/// butt is the shorter end; on a sword it is always the handle.
pub fn sides(f: &Solved, skeleton: &Skeleton) -> Vec<(usize, Side)> {
    if !matches!(f.kind, Kind::Sword | Kind::Dual) {
        return Vec::new();
    }
    let length = f.tip.distance(f.grip);
    let handle = f.pommel.distance(f.grip);
    let toward_tip = (f.tip - f.grip).normalize_or_zero();
    // The butt points away from the tip unless the "handle" is the longer end.
    let butt_of = |tip_dir: Vec3| if handle > length { tip_dir } else { -tip_dir };
    let mut out = Vec::new();
    let mut add = |side: usize, butt: Vec3| {
        let [lower, hand] = if side == 0 { [Bone::LLowerArm, Bone::LHand] } else { [Bone::RLowerArm, Bone::RHand] };
        let forearm = (f.position[hand as usize] - f.position[lower as usize]).normalize_or_zero();
        let thumb = f.rotation[hand as usize] * thumb_axis(skeleton, side);
        out.push((side, Side { butt_thumb: butt.dot(thumb), butt_ahead_deg: butt.angle_between(forearm).to_degrees() }));
    };
    add(1, butt_of(toward_tip));
    if let Some([grip, tip]) = f.off {
        add(0, butt_of((tip - grip).normalize_or_zero()));
    }
    out
}

/// What is wrong with one hand's hold on one frame, if anything.
fn fault(s: &Side, reversed: bool) -> Option<&'static str> {
    if reversed {
        // Reversed, the butt belongs on the thumb side.
        (s.butt_thumb < -SIDE).then_some("little")
    } else if s.butt_thumb > SIDE {
        Some("thumb")
    } else if s.butt_ahead_deg < AHEAD_DEG {
        Some("ahead")
    } else {
        None
    }
}

/// `grip_inverted`: the handle leaves the fist where no grip of this kind lets it, for
/// `profile.grip_frames` frames in a row or at a hit.
pub fn grip_inverted(clip: &Clip) -> Option<Issue> {
    let frames = &clip.frames;
    let hits: Vec<usize> = clip.hits.iter().map(|t| (t * FPS as f32).round() as usize).collect();
    let mut bad: Vec<(usize, usize, Side, &'static str)> = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        for (side, s) in sides(f, &clip.skeleton) {
            if let Some(what) = fault(&s, f.reversed) {
                bad.push((i, side, s, what));
            }
        }
    }
    let mut at: Vec<usize> = bad.iter().map(|b| b.0).collect();
    at.dedup();
    let (mut longest, mut run) = (0, 0);
    for (k, &i) in at.iter().enumerate() {
        run = if k > 0 && at[k - 1] + 1 == i { run + 1 } else { 1 };
        longest = longest.max(run);
    }
    let at_hit = at.iter().find(|i| hits.contains(i)).copied();
    if longest < clip.profile.grip_frames && at_hit.is_none() {
        return None;
    }
    // The worst frame: the furthest onto the wrong side.
    let worst = |b: &&(usize, usize, Side, &str)| match b.3 {
        "ahead" => AHEAD_DEG - b.2.butt_ahead_deg,
        _ => b.2.butt_thumb.abs() * 90.0,
    };
    let (i, side, s, what) = *bad.iter().filter(|b| at_hit.is_none_or(|h| b.0 == h)).max_by(|a, b| worst(a).total_cmp(&worst(b)))?;
    let hand = if side == 0 { "left" } else { "right" };
    let swapped = frames[i].pommel.distance(frames[i].grip) > frames[i].tip.distance(frames[i].grip);
    let message = match what {
        "thumb" => format!(
            "the handle's butt leaves the {hand} fist on the thumb side on {} frames ({:.0} degrees past the palm's middle): a fist holds the butt under the little finger and the blade out by the thumb, so the weapon is held end for end. {}",
            at.len(),
            s.butt_thumb.clamp(-1.0, 1.0).asin().to_degrees(),
            if swapped {
                "`handle` is longer than `length`: if they were swapped to carry the blade trailing, put them back (`length` grip to tip, `handle` grip to butt) and set `[weapon] reversed = true`"
            } else {
                "Check `[weapon] tilt` (past 90 it turns the weapon end for end); for a blade meant to trail along the forearm set `[weapon] reversed = true`"
            }
        ),
        "little" => format!(
            "`reversed` is set, but the handle's butt leaves the {hand} fist on the little-finger side on {} frames: the weapon is held the ordinary way round. Take out `reversed`, or check `[weapon] tilt`",
            at.len()
        ),
        _ => format!(
            "the handle sticks out ahead of the {hand} fist along the forearm on {} frames ({:.0} degrees off the forearm's line): with the back of the hand up a fist cannot hold the butt there, it leaves under the little finger. Turn `blade` so the point leaves by the thumb, at least 50 degrees off the forearm, or move `right_elbow`; a blade meant to trail along the forearm is `[weapon] reversed = true`",
            at.len(),
            s.butt_ahead_deg
        ),
    };
    Some(Issue { level: "warning", code: "grip_inverted", t: i as f32 / FPS as f32, message })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn corpus() -> Vec<PathBuf> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions");
        let mut out = Vec::new();
        let mut dirs = vec![root.clone()];
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|e| e == "toml") {
                    out.push(path);
                }
            }
        }
        out.sort();
        out
    }

    fn reference(name: &str) -> Clip {
        crate::measure::import(&crate::measure::read(name).unwrap(), &Skeleton::default(), None).unwrap()
    }

    fn motion(rel: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions").join(rel)
    }

    fn codes(clip: &Clip) -> Vec<&'static str> {
        crate::check::check(clip, None).issues.iter().map(|i| i.code).collect()
    }

    fn compile(text: &str) -> Clip {
        let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    }

    /// The consumer's fake of a reversed carry: `reversed` left out, `length` and `handle`
    /// swapped, every `blade` turned round to say where the real blade goes.
    fn faked(text: &str) -> String {
        let mut t: toml::Table = text.parse().unwrap();
        let weapon = t.get_mut("weapon").unwrap().as_table_mut().unwrap();
        weapon.remove("reversed");
        weapon.insert("length".into(), 0.16.into());
        weapon.insert("handle".into(), 0.82.into());
        for (_, pose) in t.get_mut("poses").unwrap().as_table_mut().unwrap().iter_mut() {
            if let Some(b) = pose.get("blade").and_then(|b| b.as_array()).cloned() {
                let turned: Vec<toml::Value> = b.iter().map(|x| (-x.as_float().unwrap()).into()).collect();
                pose.as_table_mut().unwrap().insert("blade".into(), turned.into());
            }
        }
        toml::to_string(&t).unwrap()
    }

    #[test]
    fn every_shipped_clip_and_the_mocap_hold_the_butt_under_the_little_finger() {
        let mut clips: Vec<(String, Clip)> =
            ["ual:sword_a", "ual:sword_b", "ual:sword_c"].iter().map(|n| (n.to_string(), reference(n))).collect();
        for path in corpus() {
            let skeleton = crate::dryrun::made_for(&path).unwrap().unwrap_or_default();
            clips.push((path.display().to_string(), crate::load(&path, &skeleton, &[]).unwrap().clip));
        }
        let mut held = 0;
        for (name, clip) in &clips {
            assert!(!codes(clip).contains(&"grip_inverted"), "{name}");
            for f in &clip.frames {
                for (_, s) in sides(f, &clip.skeleton) {
                    held += 1;
                    // Measured: -0.83 to -0.73 on the mocap, -0.79 on every solved frame.
                    if f.reversed {
                        assert!(s.butt_thumb > SIDE, "{name}: {s:?}");
                    } else {
                        assert!(s.butt_thumb < -0.6 && s.butt_ahead_deg > 60.0, "{name}: {s:?}");
                    }
                }
            }
        }
        assert!(held > 1000);
    }

    #[test]
    fn a_reversed_grip_sends_the_blade_out_under_the_little_finger() {
        let clip = crate::load(&motion("anime/move/run_carry_reversed.toml"), &Skeleton::default(), &[]).unwrap().clip;
        assert!(!codes(&clip).contains(&"grip_inverted") && !codes(&clip).contains(&"grip_off"));
        let thumb = thumb_axis(&clip.skeleton, 1);
        for f in &clip.frames {
            assert!(f.reversed);
            let hand = f.rotation[Bone::RHand as usize];
            // The blade goes the little-finger way; the butt the thumb's.
            assert!((f.tip - f.grip).normalize().dot(hand * thumb) < -0.6);
            assert!((f.pommel - f.grip).normalize().dot(hand * thumb) > 0.6);
            // The grip is measured to the handle end, so a reversed fist reads in the usual band.
            let (angle, _) = crate::measure::grip(f).unwrap();
            assert!((angle - f.grip_deg).abs() < 1.0 && angle < 130.0, "{angle}");
        }
        // The edge still faces the way the knuckles do.
        let f = &clip.frames[0];
        let knuckles = f.rotation[Bone::RHand as usize] * glam::Vec3::X;
        assert!(f.edge.dot(knuckles) > 0.5, "{}", f.edge.dot(knuckles));
    }

    #[test]
    fn length_and_handle_swapped_to_fake_a_reversed_carry_is_caught() {
        let text = std::fs::read_to_string(motion("anime/move/run_carry_reversed.toml")).unwrap();
        let clip = compile(&faked(&text));
        let report = crate::check::check(&clip, None);
        let found = report.issues.iter().find(|i| i.code == "grip_inverted").expect("the swap is not caught");
        assert_eq!(found.level, "warning");
        assert!(found.message.contains("thumb side") && found.message.contains("reversed = true"), "{}", found.message);
        // The same weapon held ordinarily, then marked reversed in the clip file: the butt
        // leaves under the little finger, which a reversed grip does not allow.
        let carry = crate::load(&motion("anime/move/run_carry.toml"), &Skeleton::default(), &[]).unwrap().clip;
        assert!(!codes(&carry).contains(&"grip_inverted"));
        let mut file = crate::compile::export(&carry, &carry.skeleton);
        file["weapon"]["reversed"] = true.into();
        let wrong = crate::measure::import(&file.to_string(), &Skeleton::default(), None).unwrap();
        let found = crate::check::check(&wrong, None).issues.into_iter().find(|i| i.code == "grip_inverted").expect("not caught");
        assert!(found.message.contains("little-finger side"), "{}", found.message);
        // A clip whose butt continues the forearm out past the knuckles. Said by `check` alone:
        // a file that gives `grip` has its blade carried by the hand.
        let mut file = crate::compile::export(&carry, &carry.skeleton);
        file.as_object_mut().unwrap().remove("grip");
        let check = file["check"].as_array_mut().unwrap();
        for (row, f) in check.iter_mut().zip(&carry.frames) {
            let forearm = (f.position[Bone::RHand as usize] - f.position[Bone::RLowerArm as usize]).normalize();
            let r = row.as_array_mut().unwrap();
            for k in 0..3 {
                r[3 + k] = (-forearm[k]).into();
            }
        }
        let ahead = crate::measure::import(&file.to_string(), &Skeleton::default(), None).unwrap();
        let found = crate::check::check(&ahead, None).issues.into_iter().find(|i| i.code == "grip_inverted").expect("not caught");
        assert!(found.message.contains("ahead of the right fist"), "{}", found.message);
    }

    #[test]
    fn a_carry_may_write_grip_20_and_no_other_kind_may() {
        let text = std::fs::read_to_string(motion("anime/move/run_carry_20.toml")).unwrap();
        let clip = compile(&text);
        // The wrist runs out of ulnar bend first: at lean 15 the fist holds about 30.
        let grip = crate::check::check(&clip, None).grip.unwrap().blade_forearm_deg;
        assert!(grip[0] >= 27.0 && grip[2] <= 36.0, "{grip:?}");
        assert!(crate::check::check(&clip, None).issues.iter().all(|i| i.level == "hint"));
        let cut = text.replace("kind = \"carry\"", "kind = \"katana_cut\"");
        let spec: crate::spec::MotionSpec = toml::from_str(&cut).unwrap();
        let refused = crate::compile::compile(&spec, &Skeleton::default(), None).err().expect("grip 20 accepted outside a carry");
        assert!(refused.contains("between 30 and 150"), "{refused}");
    }

    #[test]
    fn a_carry_with_arm_and_blade_in_line_is_caught() {
        let path = motion("anime/move/run_carry.toml");
        let clip = crate::load(&path, &Skeleton::default(), &[]).unwrap().clip;
        assert_eq!(clip.profile.kind, "carry");
        assert_eq!(clip.profile.grip["guard"].angle, [15.0, 130.0]);
        assert!(!codes(&clip).contains(&"grip_off"));
        // In line, the way the dry run seeds it.
        let text = std::fs::read_to_string(&path).unwrap();
        let mut t: toml::Table = text.parse().unwrap();
        t["weapon"].as_table_mut().unwrap().insert("lean".into(), 70.0.into());
        let poses: Vec<String> = t["poses"].as_table().unwrap().keys().cloned().collect();
        let key_of = |pose: &str| t["keys"].as_array().unwrap().iter().find(|k| k["pose"].as_str() == Some(pose)).map(|k| k["t"].as_float().unwrap() as f32);
        let mut lines = Vec::new();
        for pose in &poses {
            let Some(at) = key_of(pose) else { continue };
            let f = &clip.frames[(at * FPS as f32).round() as usize];
            let forearm = (f.position[Bone::RHand as usize] - f.position[Bone::RLowerArm as usize]).normalize();
            lines.push((pose.clone(), [forearm.x as f64, forearm.y as f64, -forearm.z as f64]));
        }
        for (pose, b) in lines {
            t["poses"][&pose].as_table_mut().unwrap().insert("blade".into(), b.to_vec().into());
        }
        let in_line = compile(&toml::to_string(&t).unwrap());
        let report = crate::check::check(&in_line, None);
        assert!(report.grip.as_ref().unwrap().blade_forearm_deg[0] < 10.0);
        let found = report.issues.iter().find(|i| i.code == "grip_off").expect("in line not caught");
        assert!(found.message.starts_with("guard:"), "{}", found.message);
    }
}

