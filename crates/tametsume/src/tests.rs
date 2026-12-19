use crate::check::check;
use crate::compile::join;
use crate::load;
use crate::skeleton::{finger, Bone, Skeleton};
use std::path::PathBuf;

const MOTIONS: [&str; 3] = ["slash_a", "slash_b", "finisher"];

fn path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/katana/{name}.toml"))
}

fn set(name: &str, value: f32) -> [(String, f32); 1] {
    [(name.to_string(), value)]
}

#[test]
fn shipped_motions_have_no_errors_and_hit_on_time_at_any_weight() {
    for name in MOTIONS {
        for weight in [0.0, 0.5, 1.0] {
            let loaded = load(&path(name), &Skeleton::default(), &set("weight", weight)).unwrap();
            let report = check(&loaded.clip, loaded.previous.as_ref());
            let bad: Vec<_> = report
                .issues
                .iter()
                .filter(|i| {
                    i.level == "error" || ["weak_impact", "seam_gap", "blink_swing"].contains(&i.code)
                })
                .map(|i| &i.message)
                .collect();
            assert!(bad.is_empty(), "{name} at weight {weight}: {bad:?}");
        }
    }
}

#[test]
fn combo_attacks_start_where_the_previous_one_cancels() {
    let clips: Vec<_> = MOTIONS
        .iter()
        .map(|n| load(&path(n), &Skeleton::default(), &[]).unwrap())
        .collect();
    for pair in &clips[1..] {
        let report = check(&pair.clip, pair.previous.as_ref());
        assert!(report.seam_cm.unwrap() < 0.1, "{}: {:?}", report.name, report.seam_cm);
    }
    let clips: Vec<_> = clips.into_iter().map(|l| l.clip).collect();
    let expected = clips[0].cancel_frame().unwrap()
        + clips[1].cancel_frame().unwrap()
        + clips[2].frames.len();
    assert_eq!(join(&clips).frames.len(), expected);
}

#[test]
fn no_blade_direction_can_break_a_wrist_or_forearm() {
    let skeleton = Skeleton::default();
    let weapon = crate::spec::Weapon::default();
    let mut gave_way = 0;
    for yaw in (0..360).step_by(30) {
        for pitch in [-60.0f32, 0.0, 60.0] {
            let mut pose = crate::pose::Pose::default();
            let (yaw, pitch) = ((yaw as f32).to_radians(), pitch.to_radians());
            pose.blade = glam::Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
            let solved = crate::solve::solve(&skeleton, &[pose], &weapon, None, &[], None).remove(0);
            gave_way += (solved.gave[1] > 1.0) as usize;
            let frames = [solved.rotation; 3];
            let broken: Vec<_> = crate::limits::scan(frames.iter().map(|f| &f[..]))
                .into_iter()
                .filter(|v| v.joint.starts_with("right wrist") || v.joint == "right forearm roll")
                .map(|v| (v.joint, v.angle))
                .collect();
            assert!(broken.is_empty(), "blade {yaw} {pitch}: {broken:?}");
        }
    }
    assert!(gave_way > 0, "some of these cannot be held as authored");
}

#[test]
fn the_wrist_turns_over_so_the_edge_leads_a_cut() {
    for name in ["slash_a", "finisher"] {
        let clip = load(&path(name), &Skeleton::default(), &[]).unwrap().clip;
        let (off, _) = crate::check::edge_off(&clip.frames, clip.hits[0]).unwrap();
        assert!(off < 40.0, "{name}: edge {off:.0} degrees off");
    }
}

#[test]
fn both_hands_stay_on_the_haft() {
    for name in MOTIONS {
        let clip = load(&path(name), &Skeleton::default(), &[]).unwrap().clip;
        let worst = clip.frames.iter().map(|f| f.haft_gap).fold(0.0, f32::max);
        assert!(worst < 0.03, "{name}: left palm {:.1} cm off the haft", worst * 100.0);
    }
}

#[test]
fn a_smaller_hand_holds_the_weapon_closer_to_its_wrist() {
    let reach = |size: f32| {
        let mut skeleton = Skeleton::default();
        for side in 0..2 {
            let hand = if side == 0 { Bone::LHand } else { Bone::RHand } as usize;
            let wrist = skeleton.rest[hand];
            for digit in 0..5 {
                for joint in 0..3 {
                    let p = &mut skeleton.rest[finger(side, digit, joint)];
                    *p = wrist + (*p - wrist) * size;
                }
            }
        }
        let clip = load(&path("slash_a"), &skeleton, &[]).unwrap().clip;
        clip.frames[0].grip.distance(clip.frames[0].position[Bone::RHand as usize])
    };
    assert!((reach(0.75) / reach(1.0) - 0.75).abs() < 0.01);
}

#[test]
fn a_joint_that_jumps_in_one_frame_is_reported() {
    use glam::{Quat, Vec3};
    let rest = vec![Quat::IDENTITY; crate::skeleton::BODY];
    let turned = |degrees: f32| {
        let mut f = rest.clone();
        f[Bone::LLowerArm as usize] = Quat::from_axis_angle(Vec3::Y, degrees.to_radians());
        f[Bone::LHand as usize] = f[Bone::LLowerArm as usize];
        f
    };
    let jump = |degrees| {
        let frames = [rest.clone(), turned(degrees)];
        crate::limits::snaps(frames.iter().map(Vec::as_slice))
    };
    assert!(jump(40.0).is_empty());
    let found = jump(60.0);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].joint, "left elbow speed");
}

#[test]
fn a_hand_that_crosses_the_body_in_one_frame_is_reported() {
    let mut clip = load(&path("slash_a"), &Skeleton::default(), &[]).unwrap().clip;
    let jumps = |c: &crate::compile::Clip| check(c, None).issues.iter().filter(|i| i.code == "hand_jump").count();
    assert_eq!(jumps(&clip), 0);
    clip.frames[10].position[Bone::RHand as usize].x += 0.6;
    assert_eq!(jumps(&clip), 1);
}

#[test]
fn weight_slows_the_blade() {
    let speed = |weight| {
        let loaded = load(&path("slash_a"), &Skeleton::default(), &set("weight", weight)).unwrap();
        check(&loaded.clip, None).peak_tip_speed_mps
    };
    assert!(speed(1.0) < speed(0.0) * 0.85);
}

#[test]
fn stepping_holds_drawings_but_not_the_strike_and_punch_keeps_the_hit_pose() {
    let clip = |s: &[(String, f32)]| load(&path("slash_a"), &Skeleton::default(), s).unwrap().clip;
    let (plain, stepped) = (clip(&[]), clip(&set("step_fps", 12.0)));
    let held = |c: &crate::compile::Clip, from: usize, to: usize| {
        (from + 1..to).filter(|&i| c.poses[i].right_hand == c.poses[i - 1].right_hand).count()
    };
    // Zanshin (0.39-0.62 s) is held on fives; the strike (0.24-0.31 s) moves every frame.
    assert!(held(&stepped, 24, 36) >= 8, "{}", held(&stepped, 24, 36));
    let hit = (plain.hits[0] * 60.0).round() as usize;
    assert_eq!(held(&stepped, 15, hit), 0);
    assert_eq!(plain.poses[hit].right_hand, stepped.poses[hit].right_hand);

    let punched = clip(&set("punch", 0.3));
    let report = check(&punched, None);
    assert!(report.issues.iter().all(|i| i.level != "error"));
    assert!(report.peak_tip_speed_mps > check(&plain, None).peak_tip_speed_mps);
}

#[test]
fn one_motion_file_fits_a_smaller_body_and_spin_turns_everything() {
    let mut small = Skeleton::default();
    for p in &mut small.rest {
        *p *= 0.8;
    }
    let loaded = load(&path("slash_a"), &small, &[]).unwrap();
    let report = check(&loaded.clip, None);
    assert!(report.max_overreach_cm < 2.0, "{}", report.max_overreach_cm);
    assert!(report.foot_slide_cm < 4.0);

    let spec: crate::spec::MotionSpec = toml::from_str(
        "name='s'
[poses.a]
[poses.b]
spin=180.0
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.5
pose='b'",
    )
    .unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let (first, last) = (&clip.frames[0], clip.frames.last().unwrap());
    let hand = crate::skeleton::Bone::RHand as usize;
    assert!(first.position[hand].x > 0.1 && last.position[hand].x < -0.1);
}

#[test]
fn hands_close_around_the_grip_and_take_the_named_shape() {
    use crate::skeleton::{Bone, finger};
    let spec: crate::spec::MotionSpec = toml::from_str(
        r#"
        name = "hands"
        keys = [{ t = 0.0, pose = "a" }, { t = 0.5, pose = "b" }]
        [poses.a]
        left_fingers = "open"
        [poses.b]
        left_fingers = "seal"
        left_hand = [-0.15, 1.7, 0.2]
        "#,
    )
    .unwrap();
    let skeleton = crate::skeleton::Skeleton::default();
    let clip = crate::compile::compile(&spec, &skeleton, None).unwrap();
    // Distance from the wrist to a finger's last joint: short when the finger is curled.
    let reach = |frame: usize, side: usize, digit: usize| {
        let f = &clip.frames[frame];
        let hand = [Bone::LHand, Bone::RHand][side] as usize;
        f.position[finger(side, digit, 2)].distance(f.position[hand])
    };
    let last = clip.frames.len() - 1;
    assert!(reach(0, 0, 1) > 0.11 && reach(0, 0, 3) > 0.11, "open hand");
    assert!(reach(last, 0, 1) > 0.11 && reach(last, 0, 3) < 0.08, "seal: index out, ring in");
    assert!(reach(last, 1, 2) < 0.08, "the weapon hand grips by default");
    // The raised arm lifts its collarbone.
    let shoulder = |frame: usize| clip.frames[frame].position[Bone::LUpperArm as usize].y;
    assert!(shoulder(last) > shoulder(0) + 0.015);
}

#[test]
fn a_skeleton_without_fingers_gets_them_sized_to_its_arm() {
    use crate::skeleton::{BODY, NAMES, Skeleton, finger};
    let full = Skeleton::default();
    let body: std::collections::HashMap<&str, [f32; 3]> =
        (0..BODY).map(|i| (NAMES[i], (full.rest[i] * 0.8).to_array())).collect();
    let small = Skeleton::load(&serde_json::to_string(&body).unwrap()).unwrap();
    let tip = finger(1, 2, 2);
    assert!((small.rest[tip] - full.rest[tip] * 0.8).length() < 0.002);
}

#[test]
fn a_hand_that_snaps_round_between_frames_is_caught() {
    use crate::skeleton::{BODY, Bone};
    use glam::Quat;
    let rest = [Quat::IDENTITY; BODY];
    let turned = |degrees: f32| {
        let mut r = rest;
        r[Bone::RHand as usize] = Quat::from_rotation_x(degrees.to_radians());
        r
    };
    let gentle = [turned(0.0), turned(20.0), turned(40.0)];
    assert!(crate::limits::snaps(gentle.iter().map(|f| &f[..])).is_empty());
    let sudden = [turned(0.0), turned(60.0), turned(60.0)];
    let found = crate::limits::snaps(sudden.iter().map(|f| &f[..]));
    assert_eq!((found[0].joint.as_str(), found[0].frame), ("right wrist speed", 1));
}

#[test]
fn a_chicken_wing_is_caught_but_a_raised_hand_is_not() {
    use crate::limits::winged;
    use glam::Vec3;
    let high = Vec3::new(0.7, 0.7, 0.0).normalize();
    assert!(winged(high, Vec3::new(0.0, -1.0, 0.0)) > 20.0, "elbow up, hand hanging");
    assert_eq!(winged(high, Vec3::new(0.0, 1.0, 0.0)), 0.0, "sword held overhead");
    assert_eq!(winged(Vec3::new(0.5, -0.8, 0.0).normalize(), Vec3::new(0.0, -1.0, 0.0)), 0.0);
}

#[test]
fn joint_limits_pass_the_rest_pose_and_catch_a_wrung_wrist() {
    use crate::skeleton::{BODY, Bone};
    use glam::Quat;
    let rest = [Quat::IDENTITY; BODY];
    assert!(crate::limits::scan([&rest[..]; 5].into_iter()).is_empty());
    // Elbow bent forward, then the hand turned almost all the way round the forearm.
    let mut wrung = rest;
    let fold = Quat::from_rotation_y(90f32.to_radians());
    wrung[Bone::RLowerArm as usize] = fold;
    wrung[Bone::RHand as usize] = fold;
    assert!(crate::limits::scan([&wrung[..]; 5].into_iter()).is_empty());
    wrung[Bone::RHand as usize] = fold * Quat::from_rotation_x(170f32.to_radians());
    let found = crate::limits::scan([&wrung[..]; 5].into_iter());
    assert!(found.iter().any(|v| v.joint == "right forearm roll"));
}

#[test]
fn an_arm_through_the_head_or_trunk_is_reported() {
    let held = |hand: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&format!(
            "name='s'
[poses.a]
left_hand={hand}
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.2
pose='a'"
        ))
        .unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).issues.into_iter().filter(|i| i.code == "arm_in_body").map(|i| i.message).collect::<Vec<_>>()
    };
    let head = held("[0.0, 1.45, 0.0]");
    assert!(head.iter().any(|m| m.contains("left arm passes into the head")), "{head:?}");
    let trunk = held("[0.0, 1.1, 0.0]");
    assert!(trunk.iter().any(|m| m.contains("left arm passes into the trunk")), "{trunk:?}");
    assert!(held("[-0.3, 1.0, 0.3]").is_empty());
}

#[test]
fn a_raised_heel_leaves_the_toes_on_the_floor() {
    let spec: crate::spec::MotionSpec = toml::from_str(
        "name='s'
[poses.a]
right_foot_turn=[0.0, 40.0]
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.2
pose='a'",
    )
    .unwrap();
    let skeleton = Skeleton::default();
    let clip = crate::compile::compile(&spec, &skeleton, None).unwrap();
    let (toe, foot) = (Bone::RToe as usize, Bone::RFoot as usize);
    let at = &clip.frames[0].position;
    assert!((at[toe].y - skeleton.rest[toe].y).abs() < 0.005, "{}", at[toe].y);
    assert!(at[foot].y > skeleton.rest[foot].y + 0.04, "{}", at[foot].y);
}

#[test]
fn the_report_says_how_far_the_body_turns_into_a_hit() {
    let turn = |chest: f32| {
        let spec: crate::spec::MotionSpec = toml::from_str(&format!(
            "name='s'
[poses.a]
[poses.b]
chest_turn=[{chest}, 0.0, 0.0]
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.15
pose='b'
hit=true"
        ))
        .unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).swing_turn_deg.unwrap()[0]
    };
    assert!(turn(80.0) > turn(10.0) + 50.0, "{} {}", turn(80.0), turn(10.0));
}

#[test]
fn the_blade_has_arrived_on_the_frame_that_hits() {
    // The hit falls between two frames on purpose.
    let spec: crate::spec::MotionSpec = toml::from_str(
        "name='s'
[poses.up]
right_hand=[0.1, 1.45, 0.15]
blade=[0.0, 0.5, -0.85]
[poses.cut]
right_hand=[0.05, 1.05, 0.45]
blade=[0.0, 0.1, 1.0]
[[keys]]
t=0.0
pose='up'
[[keys]]
t=0.208
pose='cut'
ease='in'
hit=true
[[keys]]
t=0.4
pose='cut'",
    )
    .unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let at = &clip.poses[(clip.hits[0] * 60.0).round() as usize];
    let off = at.blade.angle_between(glam::Vec3::new(0.0, 0.1, -1.0).normalize()).to_degrees();
    assert!(off < 3.0, "{off} {}", at.blade);
}

#[test]
fn forearms_through_each_other_are_reported() {
    let skeleton = Skeleton::default();
    // An X in front of the chest, the right forearm `apart` metres in front of the left.
    let crossed = |apart: f32| {
        let mut at = skeleton.rest.to_vec();
        for (bone, x, y, z) in [
            (Bone::LLowerArm, -0.15, 1.0, -0.25),
            (Bone::LHand, 0.05, 1.2, -0.25),
            (Bone::RLowerArm, 0.15, 1.0, -0.25 - apart),
            (Bone::RHand, -0.05, 1.2, -0.25 - apart),
        ] {
            at[bone as usize] = glam::Vec3::new(x, y, z);
        }
        let still = [glam::Quat::IDENTITY; crate::skeleton::COUNT];
        let frames = [(&at[..], &still[..]); 3];
        crate::limits::buried(&skeleton, frames.into_iter()).iter().any(|v| v.joint == "forearms cross")
    };
    assert!(crossed(0.0));
    assert!(!crossed(0.07));
}

#[test]
fn the_lower_back_can_bend_against_the_chest() {
    let spec: crate::spec::MotionSpec = toml::from_str(
        "name='s'
[poses.a]
waist_turn=[0.0, 60.0, 0.0]
chest_turn=[0.0, -20.0, 0.0]
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.2
pose='a'",
    )
    .unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    // Forward is -Z: the lower back leans into it while the upper chest leans away.
    let lean = |b: Bone| -(clip.frames[0].rotation[b as usize] * glam::Vec3::Y).z;
    assert!(lean(Bone::Spine) > 0.2 && lean(Bone::UpperChest) < -0.2, "{} {}", lean(Bone::Spine), lean(Bone::UpperChest));
}

#[test]
fn a_foot_rolls_over_its_ball_and_lifts_the_heel_when_the_leg_runs_out() {
    let skeleton = Skeleton::default();
    let stand = |extra: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&format!(
            "name='s'
[poses.a]
{extra}
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.2
pose='a'"
        ))
        .unwrap();
        crate::compile::compile(&spec, &skeleton, None).unwrap().frames.remove(0)
    };
    let (toe, foot) = (Bone::RToe as usize, Bone::RFoot as usize);
    let (flat, raised) = (stand(""), stand("right_foot_turn=[0.0, 40.0]"));
    // The ball stays where it was; the ankle goes up and forward (-Z) over it.
    assert!(flat.position[toe].distance(raised.position[toe]) < 0.005);
    assert!(raised.position[foot].y > flat.position[foot].y + 0.04);
    assert!(raised.position[foot].z < flat.position[foot].z - 0.04);

    // A back foot out of reach of a flat sole comes onto its ball instead of floating.
    let lunge = stand("hips=[0.0, -0.1, 0.25]
right_foot=[0.1, 0.101, -0.28]");
    assert!(lunge.position[foot].y > skeleton.rest[foot].y + 0.03, "{}", lunge.position[foot].y);
    assert!((lunge.position[toe].y - skeleton.rest[toe].y).abs() < 0.01, "{}", lunge.position[toe].y);
}

#[test]
fn the_report_says_which_foot_carries_the_hit() {
    let over = |hips: f32| {
        let spec: crate::spec::MotionSpec = toml::from_str(&format!(
            "name='s'
[poses.a]
hips=[{hips}, -0.1, 0.0]
left_foot=[-0.25, 0.101, 0.0]
right_foot=[0.25, 0.101, 0.0]
[[keys]]
t=0.0
pose='a'
[[keys]]
t=0.2
pose='a'
hit=true"
        ))
        .unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).weight_on_left_at_hit[0]
    };
    assert!(over(-0.18) > 70, "{}", over(-0.18));
    assert!(over(0.18) < 30, "{}", over(0.18));
}

#[test]
fn every_whole_motion_file_in_the_documents_compiles() {
    let mut seen = 0;
    for document in [include_str!("../../../README.md"), include_str!("../../../docs/motion-file.md")] {
        let document = document.replace('\r', "");
        for block in document.split("```toml\n").skip(1) {
            let motion = block.split("```").next().unwrap();
            // Fragments that only show a field have no name.
            if !motion.starts_with("name = ") && !motion.contains("
name = ") {
                continue;
            }
            let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
            crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
            seen += 1;
        }
    }
    assert_eq!(seen, 2);
}

#[test]
fn a_warning_names_the_poses_and_the_foot_to_edit() {
    let motion = r#"
name = "drag"
[poses.here]
left_foot = [-0.1, 0.04, 0.0]
[poses.there]
from = "here"
left_foot = [-0.1, 0.04, 0.35]
[[keys]]
t = 0.0
pose = "here"
[[keys]]
t = 0.4
pose = "there"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let report = check(&clip, None);
    let slide = report.issues.iter().find(|i| i.code == "foot_slide").unwrap();
    assert!(slide.message.starts_with("the left foot"), "{}", slide.message);
    assert!(slide.message.ends_with("(between poses `here` and `there`)"), "{}", slide.message);
}

#[test]
fn a_one_frame_jump_among_still_frames_is_a_pop_and_a_fast_swing_is_not() {
    use glam::Quat;
    let at = |degrees: f32| {
        let mut frame = vec![Quat::IDENTITY; crate::skeleton::BODY];
        frame[Bone::RLowerArm as usize] = Quat::from_rotation_y(degrees.to_radians());
        frame
    };
    let popped = [0.0, 0.5, 1.0, 6.5, 7.0, 7.5].map(at);
    let found = crate::limits::pops(popped.iter().map(Vec::as_slice));
    let elbow = found.iter().find(|v| v.joint == "right elbow").unwrap();
    assert_eq!(elbow.frame, 3);
    let swung = [0.0, 8.0, 20.0, 36.0, 48.0, 56.0].map(at);
    assert!(crate::limits::pops(swung.iter().map(Vec::as_slice)).is_empty());
}

#[test]
fn a_hammer_resting_under_the_floor_is_reported() {
    let motion = r#"
name = "sunk"
[weapon]
kind = "hammer"
length = 1.2
[poses.rest]
right_hand = [0.2, 0.8, 0.3]
blade = [0.0, -1.0, 0.1]
[[keys]]
t = 0.0
pose = "rest"
[[keys]]
t = 0.3
pose = "rest"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let report = check(&clip, None);
    assert!(report.issues.iter().any(|i| i.code == "weapon_in_floor"));
}

#[test]
fn a_loop_closes_without_a_seam_and_must_end_where_it_starts() {
    let motion = |last: &str| format!(r#"
name = "idle"
loop = true
[poses.stand]
right_hand = [0.24, 0.84, 0.06]
[poses.shift]
from = "stand"
hips = [-0.04, -0.03, 0.0]
head_turn = [10, 0, 0]
[[keys]]
t = 0.0
pose = "stand"
[[keys]]
t = 1.0
pose = "shift"
[[keys]]
t = 2.0
pose = "{last}"
"#);
    let spec: crate::spec::MotionSpec = toml::from_str(&motion("stand")).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    assert_eq!(clip.frames.len(), 121);
    let (first, last) = (&clip.frames[0], &clip.frames[120]);
    for bone in 0..first.rotation.len() {
        assert!(first.rotation[bone].angle_between(last.rotation[bone]).to_degrees() < 0.5, "bone {bone}");
    }
    assert!(!check(&clip, None).issues.iter().any(|i| i.code == "loop_seam" || i.code == "limb_pop"));
    let open: crate::spec::MotionSpec = toml::from_str(&motion("shift")).unwrap();
    assert!(crate::compile::compile(&open, &Skeleton::default(), None).is_err());
}

#[test]
fn an_arm_rolling_over_is_a_pop_but_a_hand_going_somewhere_is_not() {
    use glam::{Quat, Vec3};
    // The whole right arm turned together, between frames that hold still.
    let jumped = |axis: Vec3| {
        let frames = [0.0f32, 0.0, 0.0, 8.0, 8.0, 8.0].map(|degrees| {
            let mut frame = vec![Quat::IDENTITY; crate::skeleton::BODY];
            for bone in [Bone::RUpperArm, Bone::RLowerArm, Bone::RHand] {
                frame[bone as usize] = Quat::from_axis_angle(axis, degrees.to_radians());
            }
            frame
        });
        crate::limits::pops(frames.iter().map(Vec::as_slice)).iter().any(|v| v.joint == "right shoulder")
    };
    // About its own length the hand stays put; swung, it travels.
    assert!(jumped(Vec3::X));
    assert!(!jumped(Vec3::Y));
}

#[test]
fn a_pop_just_after_a_cancel_is_blamed_on_the_motion_cancelled_out_of() {
    let dir = std::env::temp_dir().join(format!("tametsume-takeover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in MOTIONS {
        let text = std::fs::read_to_string(path(name)).unwrap().replace("\r\n", "\n");
        // Without this hint the finisher takes the left arm over in a place it leaves at once.
        let text = text.replace("left_elbow = [-0.5, -0.8, -0.3]", "");
        // It also needs the arm thrown up fast and past vertical, as slash_b's follow-through once was.
        // slash_b's hit and follow-through as they stood when this was found: higher and nearer the body.
        let text = text
            .replace("hips = [0.0, -0.27, 0.27]\nhips_turn = [6, 13, 0]\nchest_turn = [2, 12, 0]", "hips = [0.0, -0.20, 0.20]\nhips_turn = [6, 8, 0]\nchest_turn = [2, 8, 0]")
            .replace("left_foot = [-0.18, 0.101, 0.62]", "left_foot = [-0.17, 0.101, 0.5]")
            .replace("right_hand = [0.03, 1.02, 0.47]", "right_hand = [0.03, 1.10, 0.38]")
            .replace("blade = [-0.74, 0.5, 0.46]", "blade = [-0.2, 0.5, 0.85]")
            .replace("hips = [0.05, -0.22, 0.29]", "hips = [0.05, -0.16, 0.22]")
            .replace("right_hand = [0.26, 1.28, 0.25]", "right_hand = [0.26, 1.34, 0.18]")
            .replace("hips = [0.05, -0.23, 0.27]\nright_hand = [0.25, 1.25, 0.24]", "hips = [0.05, -0.19, 0.22]")
            .replace("blade = [0.19, 0.85, 0.46]", "blade = [0.3, 0.85, 0.4]");
        let text = text.replace("blade = [0.3, 0.85, 0.4]", "blade = [0.4, 0.8, 0.2]").replace("pose = \"follow\"\nease = \"linear\"", "pose = \"follow\"\nease = \"snap\"\nfollow = 0.12");
        std::fs::write(dir.join(format!("{name}.toml")), text).unwrap();
    }
    let loaded = load(&dir.join("finisher.toml"), &Skeleton::default(), &[]).unwrap();
    let report = check(&loaded.clip, loaded.previous.as_ref());
    std::fs::remove_dir_all(&dir).ok();
    let early = report.issues.iter().find(|i| i.code == "limb_pop" && i.message.contains("`cancel`"));
    assert!(early.is_some(), "{:?}", report.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
}

/// A binary glTF whose nodes sit at the built-in joints, named as a VRM file might name them:
/// anything at all, with the humanoid map saying which is which.
fn vrm_file(vrm1: bool, left_out: &[&str]) -> std::path::PathBuf {
    let body = Skeleton::default();
    let turn = if vrm1 { [-1.0, 1.0, -1.0] } else { [1.0, 1.0, 1.0] };
    let mut nodes = Vec::new();
    let mut bones = Vec::new();
    for (i, name) in crate::skeleton::NAMES.iter().enumerate() {
        let p = body.rest[i];
        let at = [p.x * turn[0], p.y, p.z * turn[2]];
        nodes.push(serde_json::json!({ "name": format!("node{i}"), "translation": at }));
        let bone = crate::skeleton::vrm_name(name, vrm1);
        if !left_out.contains(&bone.as_str()) {
            bones.push((bone, i));
        }
    }
    let extensions = if vrm1 {
        let map: serde_json::Map<_, _> =
            bones.into_iter().map(|(b, i)| (b, serde_json::json!({ "node": i }))).collect();
        serde_json::json!({ "VRMC_vrm": { "humanoid": { "humanBones": map } } })
    } else {
        let list: Vec<_> = bones.into_iter().map(|(b, i)| serde_json::json!({ "bone": b, "node": i })).collect();
        serde_json::json!({ "VRM": { "humanoid": { "humanBones": list } } })
    };
    let mut json = serde_json::to_vec(&serde_json::json!({ "nodes": nodes, "extensions": extensions })).unwrap();
    json.resize(json.len().next_multiple_of(4), b' ');
    let mut bytes = b"glTF".to_vec();
    for word in [2, 20 + json.len() as u32, json.len() as u32, 0x4E4F_534A] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(json);
    let path = std::env::temp_dir()
        .join(format!("tametsume-{}-{vrm1}-{}.vrm", std::process::id(), left_out.len()));
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn either_vrm_version_gives_the_same_skeleton_facing_the_same_way() {
    let body = Skeleton::default();
    for vrm1 in [false, true] {
        let path = vrm_file(vrm1, &[]);
        let read = Skeleton::open(&path).unwrap();
        std::fs::remove_file(&path).ok();
        for (i, (a, b)) in read.rest.iter().zip(body.rest).enumerate() {
            assert!(a.distance(b) < 1e-5, "vrm1 {vrm1}, {}: {a} not {b}", crate::skeleton::NAMES[i]);
        }
    }
    // A model may leave out the optional bones.
    let path = vrm_file(true, &["upperChest", "leftShoulder", "rightShoulder", "leftToes", "rightToes"]);
    let read = Skeleton::open(&path).unwrap();
    std::fs::remove_file(&path).ok();
    let toe = read.rest[Bone::LToe as usize];
    assert!(toe.z < read.rest[Bone::LFoot as usize].z && toe.y < 0.06, "{toe}");
}

#[test]
fn a_skeleton_facing_backwards_is_refused() {
    let body = Skeleton::default();
    let turned: std::collections::HashMap<_, _> = crate::skeleton::NAMES
        .iter()
        .zip(body.rest)
        .map(|(n, p)| (*n, [-p.x, p.y, -p.z]))
        .collect();
    let error = Skeleton::load(&serde_json::to_string(&turned).unwrap()).err().unwrap();
    assert!(error.contains("+Z"), "{error}");
}

#[test]
fn the_vrma_puts_the_wrist_where_the_clip_does() {
    let skeleton = Skeleton::default();
    let clip = crate::load(&path("slash_a"), &skeleton, &[]).unwrap().clip;
    let bytes = crate::vrma::export(&clip, &skeleton);
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    assert_eq!(word(8), bytes.len());
    let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + word(12)]).unwrap();
    let bin = &bytes[28 + word(12)..];
    assert_eq!(json["buffers"][0]["byteLength"], bin.len());
    // The values of the channel moving `path` of `node`, at `frame`.
    let value = |node: usize, path: &str, frame: usize, width: usize| -> Vec<f32> {
        let animation = &json["animations"][0];
        let channel = animation["channels"].as_array().unwrap().iter()
            .find(|c| c["target"]["node"] == node && c["target"]["path"] == path)
            .unwrap();
        let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
        let accessor = &json["accessors"][sampler["output"].as_u64().unwrap() as usize];
        let view = &json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize + frame * width * 4;
        (0..width).map(|k| f32::from_le_bytes(bin[at + k * 4..at + k * 4 + 4].try_into().unwrap())).collect()
    };
    let hand = json["extensions"]["VRMC_vrm_animation"]["humanoid"]["humanBones"]["rightHand"]["node"]
        .as_u64()
        .unwrap() as usize;
    let mut chain = vec![hand];
    while crate::skeleton::PARENTS[*chain.last().unwrap()] >= 0 {
        chain.push(crate::skeleton::PARENTS[*chain.last().unwrap()] as usize);
    }
    for frame in [0, clip.frames.len() / 2, clip.frames.len() - 1] {
        let (mut position, mut rotation) = (glam::Vec3::ZERO, glam::Quat::IDENTITY);
        for &node in chain.iter().rev() {
            let local = if node == 0 {
                glam::Vec3::from_slice(&value(0, "translation", frame, 3))
            } else {
                let t = &json["nodes"][node]["translation"];
                glam::Vec3::new(t[0].as_f64().unwrap() as f32, t[1].as_f64().unwrap() as f32, t[2].as_f64().unwrap() as f32)
            };
            position += rotation * local;
            rotation *= glam::Quat::from_slice(&value(node, "rotation", frame, 4));
        }
        let want = clip.frames[frame].position[Bone::RHand as usize];
        let want = glam::Vec3::new(-want.x, want.y, -want.z);
        assert!(position.distance(want) < 1e-3, "frame {frame}: {position} not {want}");
    }
}

#[test]
fn the_face_holds_then_changes_just_before_its_key() {
    let key = |t: f32, set: &[(&str, f32)]| crate::spec::FaceKey {
        t,
        over: 0.1,
        set: set.iter().map(|(n, w)| (n.to_string(), *w)).collect(),
    };
    let keys = [key(0.5, &[("angry", 1.0)]), key(1.0, &[("aa", 0.5)])];
    let track = crate::face::track(&keys, 0.0, 91, Default::default(), false).unwrap();
    let at = |frame| crate::face::at(&track, frame);
    assert_eq!(at(23)["angry"], 0.0);
    assert_eq!(at(30)["angry"], 1.0);
    assert_eq!(at(53)["angry"], 1.0);
    // What a key does not name is off.
    assert_eq!((at(60)["angry"], at(60)["aa"]), (0.0, 0.5));
    // A loop begins on the face it ends with.
    let looped = crate::face::track(&keys, 0.0, 91, Default::default(), true).unwrap();
    assert_eq!(crate::face::at(&looped, 0), crate::face::at(&looped, 90));
    let error = crate::face::track(&[key(0.0, &[("angy", 1.0)])], 0.0, 2, Default::default(), false);
    assert!(error.unwrap_err().contains("angy"));
}


#[test]
fn what_comes_later_does_not_move_the_first_frame() {
    let skeleton = Skeleton::default();
    let idle = "hips = [0.0, -0.06, 0.0]\nright_hand = [0.5, 0.95, -0.05]\nleft_hand = [-0.5, 0.95, -0.05]\n\
                right_elbow = [0.8, -0.4, 0.4]\nleft_elbow = [-0.8, -0.4, 0.4]\nblade = [0.0, -1.0, -0.2]";
    let motion = |hands: &str| {
        let text = format!(
            "name = \"t\"\n[poses.idle]\n{idle}\n[poses.next]\nfrom = \"idle\"\n{hands}\n\
             [[keys]]\nt = 0.0\npose = \"idle\"\n[[keys]]\nt = 0.25\npose = \"next\"\n"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        crate::compile::compile(&spec, &skeleton, None).unwrap().frames[0].rotation
    };
    let up = motion("right_hand = [0.2, 1.7, -0.3]\nleft_hand = [-0.2, 1.7, -0.3]");
    let across = motion("right_hand = [-0.3, 1.1, -0.35]\nleft_hand = [0.3, 1.1, -0.35]");
    for (bone, (a, b)) in up.iter().zip(&across).enumerate() {
        assert!(a.dot(*b).abs() > 0.99999, "{}", crate::skeleton::NAMES[bone]);
    }
}

#[test]
fn strength_carries_the_weapon_as_written_and_a_load_too_heavy_falls_short() {
    let build = |physics: Option<(f32, f32)>| {
        let text = std::fs::read_to_string(path("slash_a")).unwrap();
        let mut spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        if let Some((strength, mass)) = physics {
            spec.weapon.mass = mass;
            spec.physics = Some(toml::from_str(&format!("strength = {strength:.1}")).unwrap());
        }
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    };
    let heavy = |clip: &crate::compile::Clip| {
        check(clip, None).issues.iter().any(|i| i.code == "too_heavy")
    };
    let (drawn, strong, weak) = (build(None), build(Some((1.0, 1.1))), build(Some((0.5, 8.0))));
    assert!(drawn.load.is_none() && !heavy(&drawn));
    let short = |clip: &crate::compile::Clip| clip.load.as_ref().unwrap().hand_short_cm;
    assert!(!heavy(&strong), "{} cm short", short(&strong));
    assert!(heavy(&weak) && short(&weak) > short(&strong) + 10.0, "{} cm short", short(&weak));
    // A load too heavy slows the blade against the swing as drawn. Its peak can come late, where the
    // arm that fell short catches up, so it is not always under a strong body's peak too.
    let (weak_mps, drawn_mps) = (check(&weak, None).peak_tip_speed_mps, check(&drawn, None).peak_tip_speed_mps);
    assert!(weak_mps < drawn_mps * 0.95, "weak {weak_mps} drawn {drawn_mps}");
    // A strong body misses by too little to see: the simulation stands, uncorrected.
    assert!(!strong.load.as_ref().unwrap().corrected);
    // Where it misses visibly but not far (5 to 10 cm at the hit), the anime correction puts the
    // hit on the drawn pose, and the weight still shows on the way there.
    let strong = build(Some((0.75, 1.1)));
    assert!(strong.load.as_ref().unwrap().corrected);
    let hit = (drawn.hits[0] * crate::compile::FPS as f32).round() as usize;
    let off = |clip: &crate::compile::Clip, i: usize| clip.poses[i].right_hand.distance(drawn.poses[i].right_hand);
    assert!(off(&strong, hit) < 0.02, "{} m at the hit", off(&strong, hit));
    assert!((0..strong.poses.len()).any(|i| off(&strong, i) > 0.02));
}

#[test]
fn off_the_ground_the_floor_is_not_there() {
    let codes = |air: bool| {
        let text = format!(
            "name = \"dive\"
[weapon]
length = 1.5
[poses.dive]
air = {air}
right_hand = [0.2, 0.8, 0.3]
blade = [0.0, -1.0, 0.3]
[[keys]]
t = 0.0
pose = \"dive\"
[[keys]]
t = 0.5
pose = \"dive\"
"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).issues.iter().map(|i| i.code).collect::<Vec<_>>()
    };
    assert!(codes(false).contains(&"weapon_in_floor"));
    assert!(!codes(true).contains(&"weapon_in_floor"));
}

#[test]
fn a_body_file_sets_how_thick_and_heavy_the_character_is() {
    let part = |name: &str, mass: f32, radius: f32| {
        format!(r#"{{"name":"{name}","mass_kg":{mass},"shape":{{"radius":{radius}}}}}"#)
    };
    let file = |thigh: f32| {
        let parts = [
            part("hand", 1.0, 0.03), part("forearm", 3.0, 0.04), part("upper_arm", 4.0, 0.05),
            part("head", 4.0, 0.1), part("waist", 9.0, 0.12), part("ribcage", 9.0, 0.12),
            part("thigh", 6.0, thigh), part("calf", 3.0, 0.045),
        ];
        format!(r#"{{"format":"tametsume-body-1","total_mass_kg":90,"volumes":[{}]}}"#, parts.join(","))
    };
    let heavy = crate::volumes::Volumes::parse(&file(0.065)).unwrap();
    assert!((heavy.arm_kg - 6.0).abs() < 1e-3 && (heavy.mass_kg - 90.0).abs() < 1e-3);
    let build = |volumes| {
        let mut skeleton = Skeleton::default();
        skeleton.volumes = volumes;
        let text = std::fs::read_to_string(path("slash_a")).unwrap();
        let mut spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        spec.physics = Some(toml::from_str("strength = 0.6\nsnap = 0.0").unwrap());
        crate::compile::compile(&spec, &skeleton, None).unwrap()
    };
    let (usual, big) = (build(None), build(Some(heavy)));
    let arm = |clip: &crate::compile::Clip| clip.load.as_ref().unwrap().arm;
    assert!(arm(&big) > arm(&usual) * 1.1, "{} and {}", arm(&big), arm(&usual));
    // Thicker thighs leave the blade less room.
    let fat = crate::volumes::Volumes::parse(&file(0.3)).unwrap();
    let room = |clip: &crate::compile::Clip| check(clip, None).blade_clearance_cm;
    assert!(room(&build(Some(fat))) < room(&usual) - 1.0);
}

#[test]
fn the_handle_end_and_a_free_hand_are_kept_clear() {
    let codes = |right: &str, blade: &str, left: &str| {
        let text = format!(
            "name = \"hold\"
[weapon]
length = 0.9
handle = 0.28
[poses.hold]
right_hand = {right}
blade = {blade}
left_hand = {left}
[[keys]]
t = 0.0
pose = \"hold\"
[[keys]]
t = 0.5
pose = \"hold\"
"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).issues.iter().map(|i| i.code).collect::<Vec<_>>()
    };
    let aside = "[-0.45, 0.9, 0.0]";
    assert!(codes("[0.0, 1.05, 0.2]", "[0.0, 0.0, 1.0]", aside).contains(&"handle_in_body"));
    assert!(!codes("[0.2, 1.05, 0.45]", "[0.0, 0.0, 1.0]", aside).contains(&"handle_in_body"));
    assert!(codes("[0.2, 1.1, 0.35]", "[-1.0, 0.0, 0.0]", "[-0.2, 1.1, 0.35]").contains(&"blade_through_hand"));
    assert!(!codes("[0.2, 1.1, 0.35]", "[-1.0, 0.0, 0.0]", aside).contains(&"blade_through_hand"));
}

#[test]
fn an_empty_hand_carries_no_weapon_and_follows_the_forearm() {
    let text = |extra: &str| {
        format!(
            "name = \"swat\"
[weapon]
kind = \"empty\"
[poses.a]
right_hand = [0.35, 1.1, 0.1]
blade = [0.0, 1.0, 0.0]
[poses.b]
right_hand = [0.0, 1.15, 0.4]
blade = [0.0, -1.0, 0.0]
{extra}
[[keys]]
t = 0.0
pose = \"a\"
[[keys]]
t = 0.25
pose = \"b\"
ease = \"in\"
hit = true
"
        )
    };
    let compile = |extra: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&text(extra)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None)
    };
    let clip = compile("").unwrap();
    // `blade` points opposite ways and changes nothing: the wrist stays straight.
    let report = check(&clip, None);
    assert!(report.max_wrist_bend_deg < 5.0);
    assert!(!report.issues.iter().any(|i| ["blade_adjusted", "blade_off", "flat_cut"].contains(&i.code)));
    assert!(clip.frames.iter().all(|f| f.grip.distance(f.tip) < 0.1));
    assert!(compile("two_handed = true").is_err());
}

#[test]
fn a_parry_is_not_asked_to_wind_up() {
    let codes = |windup: bool| {
        let text = format!(
            "name = \"parry\"
windup = {windup}
[poses.guard]
right_hand = [0.2, 1.0, 0.25]
blade = [0.0, 1.0, 0.2]
[poses.knock]
from = \"guard\"
right_hand = [-0.05, 1.1, 0.35]
blade = [-0.8, 0.6, 0.3]
[[keys]]
t = 0.0
pose = \"guard\"
[[keys]]
t = 0.07
pose = \"knock\"
hit = true
[[keys]]
t = 0.4
pose = \"guard\"
"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let report = check(&clip, None);
        (report.issues.iter().map(|i| i.code).collect::<Vec<_>>(), report.early_travel_cm)
    };
    let (attack, none) = codes(true);
    assert!(attack.contains(&"stiff_hit") && none.is_none());
    let (parry, travel) = codes(false);
    assert!(!parry.contains(&"stiff_hit") && !parry.contains(&"small_silhouette"));
    assert!(travel.unwrap() > 10.0);
}

#[test]
fn a_motion_is_told_when_it_does_not_end_where_the_next_one_starts() {
    let dir = std::env::temp_dir().join(format!("tametsume-then-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for name in MOTIONS {
        std::fs::write(dir.join(format!("{name}.toml")), std::fs::read_to_string(path(name)).unwrap()).unwrap();
    }
    let gap = |then: &str| {
        let text = std::fs::read_to_string(path("slash_a")).unwrap();
        std::fs::write(dir.join("ending.toml"), format!("then = \"{then}\"\n{text}")).unwrap();
        // slash_b follows slash_a, so the two files name each other.
        let loaded = load(&dir.join("ending.toml"), &Skeleton::default(), &[]).unwrap();
        crate::check::handover(&loaded.clip, loaded.next.as_ref().unwrap()).map(|i| i.message)
    };
    // slash_a ends on the pose it starts from; slash_b starts from slash_a's cancel pose.
    let (home, combo) = (gap("slash_a.toml"), gap("slash_b.toml"));
    std::fs::remove_dir_all(&dir).ok();
    assert_eq!(home, None, "{combo:?}");
    assert!(combo.as_deref().is_some_and(|m| m.contains("katana_slash_b")), "{combo:?}");
}

#[test]
fn a_weapon_file_says_which_way_the_edge_faces() {
    let text = std::fs::read_to_string(path("slash_a")).unwrap();
    let skeleton = Skeleton::default();
    let dir = std::env::temp_dir().join(format!("tametsume-edge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let off = |edge: &str| {
        let text = text.replacen("[weapon]", &format!("[weapon]\nedge = {edge}"), 1);
        std::fs::write(dir.join("edge.toml"), text).unwrap();
        let clip = load(&dir.join("edge.toml"), &skeleton, &[]).map(|l| l.clip);
        clip.map(|c| crate::check::edge_off(&c.frames, c.hits[0]).unwrap().0)
    };
    let (usual, written, reversed, along) = (off("[0.0, -1.0, 0.0]"), off("[0, -1, 0.2]"), off("[0.0, 1.0, 0.0]"), off("[0, 0, 1]"));
    std::fs::remove_dir_all(&dir).ok();
    // The default is the knuckle side, as before; the back of the blade leading is a slap.
    assert!(usual.as_ref().unwrap() < &35.0, "{usual:?}");
    assert!((written.unwrap() - usual.unwrap()).abs() < 1.0);
    assert!(reversed.unwrap() > 145.0);
    assert!(along.is_err());
}

#[test]
fn a_blow_thrown_by_the_trunk_alone_gets_values_to_write() {
    // The hand barely moves against the chest; the whole turn of the body carries it.
    let motion = |hand: &str| {
        format!(
            "name='cut'
[poses.idle]
right_hand=[0.25, 0.95, 0.2]
blade=[0.3, 0.3, 0.9]
[poses.windup]
right_hand={hand}
right_elbow=[0.8, -0.6, -0.1]
blade=[0.5, 0.0, 0.85]
chest_turn=[-50.0, 0.0, 0.0]
hips_turn=[-40.0, 0.0, 0.0]
hips=[0.0, -0.08, 0.0]
[poses.impact]
right_hand=[0.0, 1.05, 0.5]
right_elbow=[0.6, -0.8, 0.0]
blade=[-0.3, 0.0, 0.95]
chest_turn=[30.0, 0.0, 0.0]
hips_turn=[25.0, 0.0, 0.0]
hips=[0.0, -0.12, 0.05]
[poses.follow]
from='impact'
right_hand=[-0.3, 1.0, 0.35]
blade=[-0.8, -0.1, 0.5]
chest_turn=[45.0, 0.0, 0.0]
hips_turn=[35.0, 0.0, 0.0]
[[keys]]
t=0.0
pose='idle'
[[keys]]
t=0.2
pose='windup'
ease='out'
[[keys]]
t=0.4
pose='impact'
ease='in'
hit=true
[[keys]]
t=0.55
pose='follow'
[[keys]]
t=1.0
pose='idle'
ease='out'"
        )
    };
    let advice = |text: &str| {
        let table: toml::Table = toml::from_str(text).unwrap();
        let spec: crate::spec::MotionSpec = table.clone().try_into().unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let share = crate::check::chain(&clip)[0].trunk_share;
        (share, crate::advise::advise(&table, &Skeleton::default(), None, &clip))
    };
    let (share, hints) = advice(&motion("[0.1, 1.1, 0.4]"));
    assert!(share > crate::advise::ADVISE[1], "the trunk carries {share}");
    let hint = hints.iter().find(|i| i.code == "whole_body").expect("advice for the trunk-only blow");
    // The pose to change is named, with values in the file's own terms.
    assert!(hint.message.contains("`windup`"), "{}", hint.message);
    assert!(hint.message.contains("->") || hint.message.contains("hand path"), "{}", hint.message);
}

/// A level cut from right to left, the chest turning `chest` degrees into it (negative: right
/// to left, with the blow) and the hips `hips`.
fn level_cut(chest: f32, hips: f32, chain: f32) -> crate::compile::Clip {
    let spec: crate::spec::MotionSpec = toml::from_str(&format!(
        "name='cut'
[feel]
chain={chain}
[poses.back]
right_hand=[0.3, 1.1, 0.3]
right_elbow=[0.8, -0.6, -0.1]
blade=[0.5, 0.0, 0.85]
chest_turn=[{c0}, 0.0, 0.0]
hips_turn=[{h0}, 0.0, 0.0]
hips=[0.0, -0.1, 0.0]
[poses.through]
right_hand=[-0.1, 1.05, 0.45]
right_elbow=[0.6, -0.8, 0.0]
blade=[-0.3, 0.0, 0.95]
chest_turn=[{c1}, 0.0, 0.0]
hips_turn=[{h1}, 0.0, 0.0]
hips=[0.0, -0.12, 0.05]
[poses.past]
from='through'
right_hand=[-0.3, 1.0, 0.35]
blade=[-0.8, -0.1, 0.5]
chest_turn=[{c2}, 0.0, 0.0]
hips_turn=[{h2}, 0.0, 0.0]
[[keys]]
t=0.0
pose='back'
[[keys]]
t=0.12
pose='back'
[[keys]]
t=0.3
pose='through'
ease='in'
hit=true
[[keys]]
t=0.42
pose='past'
ease='snap'
[[keys]]
t=0.8
pose='past'",
        c0 = -chest / 2.0,
        c1 = chest / 2.0,
        c2 = chest * 0.7,
        h0 = -hips / 2.0,
        h1 = hips / 2.0,
        h2 = hips * 0.7,
    ))
    .unwrap();
    crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
}

#[test]
fn the_hips_lead_the_blow_and_brake_into_the_hit_frame_as_written() {
    // Degrees per second the hips turn at each frame.
    let speeds = |clip: &crate::compile::Clip| -> Vec<f32> {
        clip.poses.windows(2).map(|w| (w[1].hips_turn.x - w[0].hips_turn.x).abs() * 60.0).collect()
    };
    let (chained, plain) = (level_cut(-50.0, -60.0, 1.0), level_cut(-50.0, -60.0, 0.0));
    let hit = (chained.hits[0] * 60.0).round() as usize;
    // On the hit frame the hips are where they were written, which the plain lead missed.
    assert!((chained.poses[hit].hips_turn.x - -30.0).abs() < 0.5, "{}", chained.poses[hit].hips_turn.x);
    assert!((plain.poses[hit].hips_turn.x - -30.0).abs() > 2.0);
    // They peak earlier, and are braking by the hit instead of arriving at full speed.
    let peak = |s: &[f32]| (0..hit).max_by(|&a, &b| s[a].total_cmp(&s[b])).unwrap();
    let (a, b) = (speeds(&chained), speeds(&plain));
    assert!(peak(&a) < peak(&b), "{} {}", peak(&a), peak(&b));
    assert!(a[hit - 1] < a[peak(&a)] * 0.75, "{} {}", a[hit - 1], a[peak(&a)]);
    // The report sees the order: hips first, chest no later than the weapon.
    let c = &check(&chained, None).chain[0];
    assert!(c.peak_ms[0] < c.peak_ms[4] && c.peak_ms[1] <= c.peak_ms[4] + 17, "{:?}", c.peak_ms);
    assert!(c.trunk_share > 0.1, "{}", c.trunk_share);
}

#[test]
fn a_trunk_turning_against_the_blow_is_a_fault_and_none_at_all_is_arms_only() {
    let codes = |chest: f32, hips: f32| {
        let report = check(&level_cut(chest, hips, 1.0), None);
        (report.chain[0].trunk_share, report.issues.iter().map(|i| i.code).collect::<Vec<_>>())
    };
    let (with, good) = codes(-50.0, -60.0);
    let (against, bad) = codes(60.0, 70.0);
    let (_, still) = codes(0.0, 0.0);
    assert!(with > 0.1 && against < -0.1, "{with} {against}");
    assert!(!good.contains(&"trunk_against") && !good.contains(&"arms_only"), "{good:?}");
    assert!(bad.contains(&"trunk_against"), "{bad:?}");
    assert!(still.contains(&"arms_only"), "{still:?}");
}

#[test]
fn a_chain_running_backwards_and_an_edge_aimed_by_the_wrist_are_named() {
    use crate::check::{Chain, chain_issues};
    let sound = Chain {
        t: 0.3,
        fastest_ms: 0,
        peak_ms: [-83, -50, 0, 0, 17],
        peak_deg_s: [400.0, 600.0, 900.0, 1000.0, 1500.0],
        in_order: 4,
        trunk_share: 0.35,
        elbow_deg: 120.0,
        wrist_off_deg: 30.0,
        front_weight_pct: [40, 65],
        edge_deg: Some([10.0, 25.0]),
    };
    assert!(chain_issues(&sound).is_empty());
    let codes = |c: Chain| chain_issues(&c).into_iter().map(|i| i.1).collect::<Vec<_>>();
    assert_eq!(codes(Chain { peak_ms: [0, 67, 0, 0, -17], ..sound.clone() }), ["chain_reversed"]);
    assert_eq!(codes(Chain { wrist_off_deg: 65.0, edge_deg: Some([20.0, 80.0]), ..sound.clone() }), ["wrist_edge"]);
    // Bent, but the edge would lead anyway: the arm did it.
    assert!(codes(Chain { wrist_off_deg: 65.0, ..sound.clone() }).is_empty());
}

#[test]
fn a_gun_is_told_when_its_barrel_misses_where_the_shot_goes() {
    let skeleton = Skeleton::default();
    let dir = std::env::temp_dir().join(format!("tametsume-muzzle-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |fires: &str| {
        let text = format!(
            "name='shot'
[weapon]
kind='pistol'
length=0.18
handle=0.07
fires={fires}
[poses.aim]
right_hand=[0.1, 1.25, 0.5]
right_elbow=[0.7, -0.7, 0.0]
blade=[0.0, 0.0, 1.0]
[[keys]]
t=0.0
pose='aim'
[[keys]]
t=0.15
pose='aim'
hit=true
[[keys]]
t=0.4
pose='aim'
"
        );
        std::fs::write(dir.join("shot.toml"), text).unwrap();
        let clip = load(&dir.join("shot.toml"), &skeleton, &[]).unwrap().clip;
        crate::check::check(&clip, None)
    };
    let (ahead, upward) = (run("[0.0, 0.0, 1.0]"), run("[0.0, 0.5, 1.0]"));
    std::fs::remove_dir_all(&dir).ok();
    // The barrel is reported along the authored aim, pointing ahead of the body.
    let shot = &ahead.shots[0];
    assert!(shot.barrel[2] > 0.98 && shot.muzzle[2] > 0.3, "{:?} {:?}", shot.barrel, shot.muzzle);
    assert!(!ahead.issues.iter().any(|i| i.code == "muzzle_off"));
    // A game that fires upward sees the bullet leave a level barrel at an angle.
    assert!(upward.issues.iter().any(|i| i.code == "muzzle_off" && i.message.contains("below")));
}

#[test]
fn what_a_hammer_strikes_stops_it_not_the_wrists() {
    // A slam that stops dead on the floor, with and without its hit: landing on something
    // takes the weapon's momentum, so the wrists are not charged with braking it in the air.
    let motion = |hit: bool| {
        format!(
            "name='slam'
[weapon]
kind='hammer'
length=1.0
mass=6.0
[physics]
strength=3.0
[poses.up]
right_hand=[0.1, 1.5, 0.2]
right_elbow=[0.8, -0.3, 0.3]
blade=[0.2, 0.95, 0.1]
two_handed=true
[poses.down]
from='up'
hips=[0.0, -0.2, 0.15]
right_hand=[0.05, 0.75, 0.5]
right_elbow=[0.6, -0.8, 0.0]
blade=[0.05, -0.5, 0.85]
[[keys]]
t=0.0
pose='up'
[[keys]]
t=0.3
pose='up'
[[keys]]
t=0.42
pose='down'
ease='in'
hit={hit}
[[keys]]
t=0.8
pose='down'
"
        )
    };
    let wrist = |hit: bool| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(hit)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap().load.unwrap().wrist
    };
    let (landed, missed) = (wrist(true), wrist(false));
    assert!(landed < missed * 0.7, "{landed} vs {missed}");
}

#[test]
fn a_flip_turns_the_whole_body_head_over_heels_about_the_pelvis() {
    let motion = r#"
name = "backflip"
[weapon]
kind = "empty"
[poses.stand]
[poses.tuck]
air = true
flip = -180
hips = [0.0, 0.0, 0.0]
left_foot = [-0.1, 0.55, 0.2]
right_foot = [0.1, 0.55, 0.2]
[poses.round]
from = "tuck"
flip = -360
[poses.land]
flip = -360
[[keys]]
t = 0.0
pose = "stand"
[[keys]]
t = 0.3
pose = "tuck"
[[keys]]
t = 0.55
pose = "round"
[[keys]]
t = 0.7
pose = "land"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let at = |t: f32| &clip.frames[(t * 60.0).round() as usize];
    let (hips, head) = (Bone::Hips as usize, Bone::Head as usize);
    // Upside down halfway, the pelvis where it was, and the head behind it on the way over.
    let top = at(0.3);
    assert!(top.position[head].y < top.position[hips].y - 0.3, "{:?}", top.position[head]);
    assert!((top.position[hips].y - clip.frames[0].position[hips].y).abs() < 0.05);
    let rising = at(0.15);
    assert!(rising.position[head].z > rising.position[hips].z + 0.1, "a back flip goes back (+Z): {:?}", rising.position[head]);
    // A whole turn later it stands as it began.
    let (first, last) = (&clip.frames[0], clip.frames.last().unwrap());
    assert!(first.position[head].distance(last.position[head]) < 0.03);
}

#[test]
fn each_hit_reports_how_hard_it_lands() {
    let report = |name: &str| {
        let path = format!("{}/../../motions/{name}.toml", env!("CARGO_MANIFEST_DIR"));
        let clip = load(std::path::Path::new(&path), &Skeleton::default(), &[]).unwrap().clip;
        check(&clip, None)
    };
    let (cut, smash) = (report("katana/slash_a"), report("hammer/smash"));
    assert_eq!(cut.impact.len(), 1);
    let (c, s) = (&cut.impact[0], &smash.impact[0]);
    assert!(c.speed_mps > 5.0 && (c.momentum - 1.1 * c.speed_mps).abs() < 0.2, "{} {}", c.speed_mps, c.momentum);
    // Six times the mass: the hammer lands harder even if it moves no faster.
    assert!(s.momentum > c.momentum * 2.0, "{} vs {}", s.momentum, c.momentum);
}

#[test]
fn a_shot_aimed_down_is_measured_along_its_aim_unless_the_game_fires_ahead() {
    let motion = |fires: &str| {
        format!(
            "name='down'
[weapon]
kind='pistol'
length=0.18
{fires}
[poses.aim]
right_hand=[0.15, 1.2, 0.45]
right_elbow=[0.7, -0.7, 0.0]
blade=[0.0, -0.64, 0.77]
[[keys]]
t=0.0
pose='aim'
[[keys]]
t=0.15
pose='aim'
hit=true
[[keys]]
t=0.4
pose='aim'
"
        )
    };
    let report = |fires: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(fires)).unwrap();
        check(&crate::compile::compile(&spec, &Skeleton::default(), None).unwrap(), None)
    };
    let along = report("");
    assert!(!along.issues.iter().any(|i| i.code == "muzzle_off"), "{:?}", along.shots[0].off_deg);
    let ahead = report("fires=[0.0, 0.0, 1.0]");
    assert!(ahead.issues.iter().any(|i| i.code == "muzzle_off"));
}

#[test]
fn a_hold_stays_exactly_on_its_pose_and_a_release_is_exported() {
    let motion = r#"
name = "throw"
[weapon]
kind = "empty"
[feel]
drift = 0.3
[poses.ready]
right_hand = [0.25, 1.1, -0.2]
[poses.aim]
right_hand = [0.2, 1.5, -0.1]
right_elbow = [0.8, 0.2, -0.4]
[poses.throw]
right_hand = [0.15, 1.2, 0.55]
[[keys]]
t = 0.0
pose = "ready"
[[keys]]
t = 0.2
pose = "aim"
hold = 0.1
[[keys]]
t = 0.42
pose = "throw"
ease = "in"
release = true
[[keys]]
t = 0.8
pose = "ready"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    assert_eq!(spec.keys.len(), 5);
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let hand = |t: f32| clip.frames[(t * 60.0).round() as usize].position[Bone::RHand as usize];
    // Held for the whole hold despite drift; only the trunk's lead into the next move stirs it.
    assert!(hand(0.2).distance(hand(0.3)) < 0.005, "{}", hand(0.2).distance(hand(0.3)));
    let json = crate::compile::export(&clip, &Skeleton::default());
    let events = json["events"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["kind"], "release");
    assert!((events[0]["t"].as_f64().unwrap() - 0.4167).abs() < 0.01);
    // Thrown forward: the hands are moving toward +forward when they let go.
    assert!(events[0]["hands_velocity"][2].as_f64().unwrap() > 0.5, "{}", events[0]["hands_velocity"]);
    assert!(toml::from_str::<crate::spec::MotionSpec>(&motion.replace("hold = 0.1", "hold = -0.1")).is_err());
}

#[test]
fn a_slow_turn_moves_the_arms_and_legs_without_stairs() {
    // The elbow is searched in 5 degree steps and a short back leg lifted its heel in 2 degree
    // ones; both showed as a joint ticking over now and then in a slow move (`limb_pop`).
    let sword = "name = \"v\"\n[poses.a]\nright_hand = [0.15, 0.95, 0.35]\nright_elbow = [0.8, -0.6, 0.0]\nblade = [0.45, -0.9, 0.0]\n\
        [poses.b]\nfrom = \"a\"\nblade = [-0.45, -0.9, 0.0]\n[[keys]]\nt = 0\npose = \"a\"\n[[keys]]\nt = 0.5\npose = \"b\"\nease = \"smooth\"\n";
    // A bare hand hangs off its forearm, so it has to turn with the smoothed elbow.
    let bare = "name = \"v\"
[weapon]
kind = \"empty\"
[poses.a]
right_hand = [0.22, 0.82, -0.22]
left_hand = [-0.22, 0.82, -0.22]
        right_elbow = [0.3, 0.2, -0.9]
left_elbow = [-0.3, 0.2, -0.9]
[poses.b]
right_hand = [0.22, 0.82, 0.04]
left_hand = [-0.22, 0.82, 0.04]
        right_elbow = [0.5, -0.8, -0.3]
left_elbow = [-0.5, -0.8, -0.3]
[[keys]]
t = 0
pose = \"a\"
[[keys]]
t = 0.6
pose = \"b\"
ease = \"smooth\"
";
    // A jump's landing, where the bare hands settle while the elbows creep round.
    let jump = include_str!("../../../motions/anime/air/jump.toml");
    for motion in [sword, bare, jump] {
        let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let report = crate::check::check(&clip, None);
        let pops: Vec<_> = report.issues.iter().filter(|i| i.code == "limb_pop").map(|i| i.message.clone()).collect();
        assert!(pops.is_empty(), "{pops:?}");
    }
}


#[test]
fn nothing_starts_moving_before_a_hold_ends() {
    // The pelvis runs ahead of the keys; inside a long still hold it used to set off for the dash
    // early and jump 0.3 m in two frames.
    let motion = r#"
name = "dash"
[weapon]
kind = "empty"
[poses.ready]
hips = [0.0, -0.12, 0.0]
[poses.dash]
from = "ready"
hips = [0.0, -0.18, 0.7]
[[keys]]
t = 0.0
pose = "ready"
[[keys]]
t = 0.3
pose = "ready"
hold = 0.7
[[keys]]
t = 1.1
pose = "dash"
ease = "snap"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let hips = |t: f32| clip.frames[(t * 60.0).round() as usize].position[Bone::Hips as usize];
    assert!(hips(0.35).distance(hips(1.0)) < 0.01, "{}", hips(0.35).distance(hips(1.0)));
    let report = crate::check::check(&clip, None);
    // The dash itself may be as violent as written, but not before its time.
    let early: Vec<_> = report.issues.iter().filter(|i| i.code == "limb_snap" && i.t < 0.99).map(|i| (i.t, i.message.clone())).collect();
    assert!(early.is_empty(), "{early:?}");
}

#[test]
fn a_somersault_keeps_turning_through_its_keys() {
    let motion = r#"
name = "stall"
[weapon]
kind = "empty"
[poses.a]
air = true
[poses.b]
from = "a"
flip = 120
[poses.c]
from = "a"
flip = 240
[poses.d]
from = "a"
flip = 360
[[keys]]
t = 0
pose = "a"
[[keys]]
t = 0.15
pose = "b"
[[keys]]
t = 0.30
pose = "c"
[[keys]]
t = 0.45
pose = "d"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let keys = crate::timeline::keys(&spec).unwrap();
    let flip = |t: f32| crate::timeline::sample(&keys, &spec, t, None).flip;
    // Degrees a second, through a key and between two.
    let rate = |t: f32| (flip(t + 0.005) - flip(t - 0.005)) / 0.01;
    let (at_key, between) = (rate(0.15), rate(0.225));
    assert!(at_key > between * 0.7, "slows to {at_key} at the key from {between}");
    // It still starts and ends at rest, and lands exactly on the keys.
    assert!(rate(0.005) < between * 0.3 && (flip(0.30) - 240.0).abs() < 0.01);
}

#[test]
fn a_spin_turns_where_the_body_stands_and_a_dragged_foot_is_reported() {
    let spin = |hips: &str| format!(
        "name = \"s\"\n[weapon]\nkind = \"empty\"\n[poses.a]\nhips = {hips}\nleft_foot = [-0.14, 0.101, 0.24]\nright_foot = [0.18, 0.4, -0.2]\n\
         [poses.b]\nfrom = \"a\"\nspin = 90\n[[keys]]\nt = 0.0\npose = \"a\"\n[[keys]]\nt = 0.6\npose = \"b\"\n");
    let spec: crate::spec::MotionSpec = toml::from_str(&spin("[1.0, 0.0, 0.0]")).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let hips = |i: usize| clip.frames[i].position[Bone::Hips as usize] * glam::Vec3::new(1.0, 0.0, 1.0);
    assert!(hips(0).distance(hips(clip.frames.len() - 1)) < 0.02);
    // The planted left foot is carried round the pelvis: that is a slide, though the toes sit a
    // few millimetres up on this leg.
    let spec: crate::spec::MotionSpec = toml::from_str(&spin("[0.0, 0.0, 0.0]")).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let report = crate::check::check(&clip, None);
    assert!(report.foot_slide_cm > 20.0);
    // The worst single frame is said apart from the total: the left foot, a share of it, inside
    // the turn.
    let worst = report.foot_slide_worst.expect("the worst frame of the slide");
    assert_eq!(worst.foot, "left");
    assert!(worst.cm > 0.5 && worst.cm < report.foot_slide_cm / 3.0, "{} of {}", worst.cm, report.foot_slide_cm);
    assert!(worst.t > 0.0 && worst.t <= 0.6, "{}", worst.t);
}

#[test]
fn a_somersault_left_out_of_the_landing_is_said_to_unwind() {
    let motion = |landing: &str| format!(
        "name = \"f\"\n[weapon]\nkind = \"empty\"\n[poses.up]\nair = true\n[poses.over]\nfrom = \"up\"\nflip = 360\n\
         [poses.land]\n{landing}\n[[keys]]\nt = 0\npose = \"up\"\n[[keys]]\nt = 0.4\npose = \"over\"\nease = \"linear\"\n[[keys]]\nt = 0.7\npose = \"land\"\n");
    let codes = |landing: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(landing)).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        crate::check::check(&clip, None).issues.into_iter().map(|i| i.code).collect::<Vec<_>>()
    };
    assert!(codes("hips = [0.0, -0.1, 0.0]").iter().any(|c| *c == "turn_unwinds"));
    assert!(!codes("flip = 360").iter().any(|c| *c == "turn_unwinds"));
}

#[test]
fn anime_spacing_lingers_on_the_poses_and_hands_the_crossing_to_the_game() {
    let motion = |tsume: f32| format!(
        "name = \"cut\"\n[feel]\ntsume = {tsume}\n[poses.up]\nright_hand = [0.25, 1.5, 0.1]\nright_elbow = [0.9, 0.1, 0.2]\nblade = [0.1, 0.9, -0.3]\n\
         [poses.down]\nright_hand = [0.05, 0.9, 0.5]\nright_elbow = [0.5, -0.85, 0.0]\nblade = [0.0, 0.2, 1.0]\n\
         [[keys]]\nt = 0\npose = \"up\"\n[[keys]]\nt = 0.4\npose = \"down\"\nhit = true\n[[keys]]\nt = 0.8\npose = \"up\"\n");
    let clip = |tsume: f32| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(tsume)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    };
    let (even, drawn) = (clip(0.0), clip(1.0));
    let hand = |c: &crate::compile::Clip, t: f32| c.frames[(t * 60.0).round() as usize].position[Bone::RHand as usize];
    // A quarter of the way into the cut, the drawn one has barely left the raised pose.
    let start = hand(&even, 0.0);
    assert!(hand(&drawn, 0.1).distance(start) < hand(&even, 0.1).distance(start) * 0.6);
    // Same keys, same hit.
    assert!(hand(&drawn, 0.4).distance(hand(&even, 0.4)) < 0.01);
    let json = crate::compile::export(&drawn, &Skeleton::default());
    let smears = json["smears"].as_array().unwrap();
    assert!(!smears.is_empty());
    // The tip sweeps from the grip; the blade lands the hit, so its crossing into it is the blow.
    let tip: Vec<_> = smears.iter().filter(|s| s["part"] == "weapon_tip").collect();
    assert!(tip.iter().all(|s| s["base_from"].is_array() && s["base_to"].is_array()));
    assert!(tip.iter().any(|s| s["blow"] == true));
    assert!(smears.iter().filter(|s| s["blow"] == true).all(|s| s["part"] == "weapon_tip"));
    let report = crate::check::check(&drawn, None);
    assert!(report.issues.iter().all(|i| !matches!(i.code.as_ref(), "blink_swing" | "hand_jump") || i.level == "hint"));
}

#[test]
fn the_clip_says_how_the_weapon_sits_in_the_hand_so_an_importer_can_mount_its_edge() {
    use glam::Vec3;
    let motion = "name = \"cut\"
[weapon]
lean = 15
[poses.up]
right_hand = [0.25, 1.5, 0.1]
right_elbow = [0.9, 0.1, 0.2]
blade = [0.1, 0.9, -0.3]
        [poses.down]
right_hand = [0.05, 0.9, 0.5]
right_elbow = [0.5, -0.85, 0.0]
blade = [0.0, 0.2, 1.0]
        [[keys]]
t = 0
pose = \"up\"
[[keys]]
t = 0.4
pose = \"down\"
hit = true
";
    let spec: crate::spec::MotionSpec = toml::from_str(motion).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let json = crate::compile::export(&clip, &Skeleton::default());
    let v = |a: &serde_json::Value| Vec3::new(a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32, a[2].as_f64().unwrap() as f32);
    let (point, edge) = (v(&json["grip"]["point"]), v(&json["grip"]["edge"]));
    // Fixed in the hand: in every frame the hand's turn carries them onto the blade and edge.
    assert!(point.dot(edge).abs() < 0.01, "{point} {edge}");
    for (i, f) in clip.frames.iter().enumerate() {
        let hand = f.rotation[Bone::RHand as usize];
        assert!((hand * point).angle_between(f.tip - f.grip).to_degrees() < 1.0, "frame {i}");
        assert!((hand * edge).angle_between(f.edge).to_degrees() < 1.0, "frame {i}");
        assert!(v(&json["edge"][i]).angle_between(f.edge).to_degrees() < 1.0, "frame {i}");
    }
    // The knuckle side, which faces along the hand's own +X (the fingers' rest direction).
    assert!(edge.x > 0.9, "{edge}");
    // Nothing held, nothing to mount.
    let bare = motion.replace("lean = 15", "kind = \"empty\"");
    let spec: crate::spec::MotionSpec = toml::from_str(&bare).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    assert!(crate::compile::export(&clip, &Skeleton::default())["grip"].is_null());
}

#[test]
fn a_floating_body_trails_its_legs_and_turns_back_against_a_blow() {
    let motion = |float: &str| format!(
        "name = \"f\"\n[weapon]\nkind = \"empty\"\n{float}\n[poses.a]\nchest_turn = [-30, 0, 0]\n\
         [poses.b]\nhips = [0.0, 0.0, 0.4]\nchest_turn = [40, 0, 0]\nright_hand = [0.1, 1.3, 0.6]\n\
         [[keys]]\nt = 0\npose = \"a\"\n[[keys]]\nt = 0.5\npose = \"b\"\nhit = true\n[[keys]]\nt = 1.0\npose = \"b\"\n");
    let clip = |float: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(float)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    };
    let (floating, standing) = (clip("[float]"), clip(""));
    let at = |c: &crate::compile::Clip, t: f32, b: Bone| c.frames[(t * 60.0).round() as usize].position[b as usize];
    // Off the floor, legs hanging: the feet are well above it.
    assert!(at(&floating, 0.0, Bone::LFoot).y > at(&standing, 0.0, Bone::LFoot).y + 0.1);
    // The feet go where the pelvis goes, a moment later.
    let travel = |t: f32, b: Bone| at(&floating, t, b).z - at(&floating, 0.0, b).z;
    assert!(travel(1.0, Bone::LFoot).abs() > 0.3, "{}", travel(1.0, Bone::LFoot));
    assert!(travel(0.25, Bone::LFoot).abs() < travel(0.25, Bone::Hips).abs());
    // Turning the chest one way turns the hips the other: no ground to push from.
    let facing = |c: &crate::compile::Clip, t: f32, b: Bone| (c.frames[(t * 60.0).round() as usize].rotation[b as usize] * glam::Vec3::NEG_Z).x;
    let chest = facing(&standing, 0.5, Bone::UpperChest) - facing(&standing, 0.0, Bone::UpperChest);
    let hips_back = facing(&floating, 0.5, Bone::Hips) - facing(&standing, 0.5, Bone::Hips);
    assert!(chest.abs() > 0.3 && hips_back * chest < 0.0 && hips_back.abs() > 0.1, "chest {chest} hips {hips_back}");
    let report = crate::check::check(&floating, None);
    assert!(report.issues.iter().all(|i| !matches!(i.code.as_ref(), "foot_slide" | "stiff_hit" | "trunk_against")), "{:?}",
        report.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

#[test]
fn anime_staging_asks_for_a_held_gather_and_a_leaning_trunk() {
    let motion = |gather: &str, hold: &str, lean: f32| format!(
        "name = \"s\"\n[feel]\ntsume = 1\n[poses.stance]\nright_hand = [0.2, 1.0, 0.2]\nright_elbow = [0.8, -0.6, 0.0]\nblade = [0.1, 0.5, 1.0]\n\
         [poses.gather]\nfrom = \"stance\"\n{gather}\nhips_turn = [0, {lean}, 0]\n\
         [poses.deep]\nfrom = \"gather\"\nright_hand = [0.2, 1.2, -0.25]\n\
         [poses.hit]\nfrom = \"stance\"\nhips = [0.0, -0.15, 0.25]\nhips_turn = [0, {lean}, 0]\nright_hand = [0.1, 1.0, 0.65]\nblade = [0.0, 0.1, 1.0]\nleft_foot = [-0.12, 0.101, 0.4]\nright_foot = [0.14, 0.101, -0.3]\n\
         [[keys]]\nt = 0\npose = \"stance\"\n{hold}\n[[keys]]\nt = 0.6\npose = \"hit\"\nease = \"in\"\nhit = true\n[[keys]]\nt = 1.0\npose = \"hit\"\n");
    let codes = |m: String| {
        let spec: crate::spec::MotionSpec = toml::from_str(&m).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        crate::check::check(&clip, None).issues.into_iter().map(|i| i.code).collect::<Vec<_>>()
    };
    // A key under anime spacing lingers by itself; creeping on into a deeper pose never stops.
    let (stop, creep) = (
        "[[keys]]\nt = 0.3\npose = \"gather\"\nease = \"out\"",
        "[[keys]]\nt = 0.2\npose = \"gather\"\nease = \"linear\"\n[[keys]]\nt = 0.45\npose = \"deep\"\nease = \"linear\"",
    );
    let tight = "right_hand = [0.15, 1.15, -0.1]\nhips = [0.0, -0.15, -0.05]\nblade = [0.2, 0.6, -0.8]";
    let has = |c: &[_], code: &str| c.iter().any(|x| *x == code);
    // Gathered, held, leaning: neither.
    let good = codes(motion(tight, stop, 35.0));
    assert!(!has(&good, "no_tame") && !has(&good, "upright_trunk"), "{good:?}");
    // Straight through with no hold.
    assert!(has(&codes(motion(tight, creep, 35.0)), "no_tame"));
    // Bolt upright throughout.
    assert!(has(&codes(motion(tight, stop, 0.0)), "upright_trunk"));
    // Tilted from the hips but straight: a post. Curled over in the gather: a spine.
    let post = codes(motion(tight, stop, 35.0));
    assert!(has(&post, "stiff_spine"), "{post:?}");
    let curled = codes(motion(&format!("{tight}
chest_turn = [0, 40, -10]"), stop, 35.0));
    assert!(!has(&curled, "stiff_spine"), "{curled:?}");
}

#[test]
fn a_pointed_foot_in_the_air_stays_pointed_as_the_leg_swings() {
    // Off the floor the foot's pitch is from the shin: a leg swung far back keeps the same ankle.
    let motion = |foot: &str| format!(
        "name = \"k\"\n[weapon]\nkind = \"empty\"\n[poses.a]\nair = true\nright_foot = {foot}\nright_foot_turn = [0, 40]\n[[keys]]\nt = 0\npose = \"a\"\n[[keys]]\nt = 0.3\npose = \"a\"\n");
    let ankle = |foot: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(foot)).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let f = &clip.frames[0];
        let report = crate::check::check(&clip, None);
        assert!(!report.issues.iter().any(|i| i.code == "joint_limit" && i.message.contains("ankle")), "{foot}");
        (f.rotation[Bone::RLowerLeg as usize].inverse() * f.rotation[Bone::RFoot as usize]).to_euler(glam::EulerRot::XYZ).0.to_degrees()
    };
    let (hanging, swung) = (ankle("[0.1, 0.35, 0.0]"), ankle("[0.1, 0.5, -0.45]"));
    assert!((hanging - swung).abs() < 5.0, "{hanging} vs {swung}");
}

#[test]
fn a_kick_is_timed_on_the_foot_that_lands_it() {
    // The fists flick out early while the foot arrives at the hit: timed on the hand, the blow
    // looks badly placed; timed on the foot, it lands on time.
    let motion = |strike: &str| format!(
        "name = \"k\"\n[weapon]\nkind = \"empty\"\n\
         [poses.chamber]\nright_hand = [0.15, 1.2, 0.1]\nright_foot = [0.15, 0.5, 0.1]\nright_foot_turn = [0, 30]\n\
         [poses.flick]\nfrom = \"chamber\"\nright_hand = [0.3, 1.25, 0.35]\n\
         [poses.kick]\nfrom = \"flick\"\nright_hand = [0.2, 1.15, 0.05]\nright_foot = [0.15, 0.7, 0.55]\n\
         [[keys]]\nt = 0\npose = \"chamber\"\n[[keys]]\nt = 0.12\npose = \"flick\"\nease = \"snap\"\n\
         [[keys]]\nt = 0.4\npose = \"kick\"\nease = \"in\"\nhit = true\n{strike}\n[[keys]]\nt = 0.7\npose = \"kick\"\n");
    let run = |m: String| {
        let spec: crate::spec::MotionSpec = toml::from_str(&m).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        crate::check::check(&clip, None)
    };
    let by_hand = run(motion(""));
    assert!(by_hand.issues.iter().any(|i| i.code == "weak_impact"), "the hand is fastest early: {:?}", by_hand.issues.iter().map(|i| i.code).collect::<Vec<_>>());
    let by_foot = run(motion("strike = \"right_foot\""));
    assert!(!by_foot.issues.iter().any(|i| i.code == "weak_impact"), "{:?}", by_foot.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    assert!(by_foot.chain.is_empty(), "the arm chain is not judged on a kick");
}

#[test]
fn a_held_key_does_not_wobble_with_follow_through() {
    // Follow-through on a key that is then held would creep through the hold.
    let spec: crate::spec::MotionSpec = toml::from_str(
        "name = \"h\"\n[poses.a]\nright_hand = [0.2, 1.0, 0.3]\n[poses.b]\nright_hand = [0.3, 1.4, -0.1]\nchest_turn = [0, 30, 0]\n\
         [[keys]]\nt = 0\npose = \"a\"\n[[keys]]\nt = 0.2\npose = \"b\"\nease = \"snap\"\nfollow = 1.0\nhold = 0.3\n\
         [[keys]]\nt = 0.8\npose = \"a\"\n").unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let hand = |f: usize| clip.frames[f].position[Bone::RHand as usize];
    // Well inside the hold (0.2 .. 0.5 s at 60 fps): leave a few frames for the chain to settle.
    let (from, to) = (20, 29);
    let worst = (from..to).map(|f| hand(f).distance(hand(f + 1))).fold(0.0, f32::max);
    assert!(worst < 0.003, "the hand moves {worst} m a frame inside the hold");
}

#[test]
fn a_foot_planted_through_a_spin_stays_on_its_spot() {
    // Written in the turned frame, the same spot on the floor is a different local position at
    // each key; between them the foot must not cut the chord of its arc or lift.
    let spec: crate::spec::MotionSpec = toml::from_str(
        "name = \"p\"\n[weapon]\nkind = \"empty\"\n\
         [poses.a]\nleft_foot = [-0.15, 0.101, 0.1]\nright_foot = [0.15, 0.35, -0.1]\n\
         [poses.b]\nfrom = \"a\"\nspin = 90\nleft_foot = [-0.1, 0.101, -0.15]\n\
         [[keys]]\nt = 0\npose = \"a\"\n[[keys]]\nt = 0.5\npose = \"b\"\nease = \"linear\"\n[[keys]]\nt = 0.7\npose = \"b\"\n").unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let foot = |f: usize| clip.frames[f].position[Bone::LFoot as usize];
    let start = foot(0);
    let worst = (0..clip.frames.len()).map(|f| foot(f).distance(start)).fold(0.0, f32::max);
    assert!(worst < 0.02, "the planted foot wanders {worst} m while the body turns over it");
}

#[test]
fn a_kick_with_a_sword_in_hand_is_not_judged_as_a_cut() {
    // The study kick, with the sword held back so that its edge trails: judged as a sword blow
    // it slaps, but the foot lands this one and the edge is moot.
    let text = include_str!("../../../motions/anime/study/kick.toml")
        .replace("blade = [0.3, 0.4, -0.85]", "blade = [0.15, 0.1, -1.0]");
    let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let (off, _) = crate::check::edge_off(&clip.frames, clip.hits[0]).unwrap();
    assert!(off > 35.0, "the edge trails the sword's travel by {off} degrees");
    let codes: Vec<_> = check(&clip, None).issues.into_iter().map(|i| i.code).collect();
    assert!(!codes.contains(&"flat_cut"), "{codes:?}");
}

#[test]
fn staging_reports_the_line_of_action_the_shoulder_line_and_the_hip_drop() {
    let motion = |hit: &str| format!(
        "name = \"s\"\n[feel]\ntsume = 1\n[poses.stance]\nright_hand = [0.2, 1.0, 0.2]\nright_elbow = [0.8, -0.6, 0.0]\nblade = [0.1, 0.5, 1.0]\n\
         [poses.gather]\nfrom = \"stance\"\nhips = [0.0, -0.1, -0.05]\nchest_turn = [30, 0, 0]\nright_hand = [0.2, 1.2, -0.2]\nblade = [0.2, 0.6, -0.8]\n\
         [poses.hit]\nfrom = \"stance\"\n{hit}\nright_hand = [0.1, 1.0, 0.6]\nblade = [0.0, 0.1, 1.0]\n\
         [[keys]]\nt = 0\npose = \"stance\"\n[[keys]]\nt = 0.25\npose = \"gather\"\nease = \"out\"\nhold = 0.1\n\
         [[keys]]\nt = 0.5\npose = \"hit\"\nease = \"in\"\nhit = true\n[[keys]]\nt = 0.8\npose = \"hit\"\n");
    let staging = |hit: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(hit)).unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        check(&clip, None).staging.remove(0)
    };
    // Standing up: little drop. A lunge pitched along its back leg: the pelvis well down and
    // nearly one line from the head to the back heel.
    let stand = staging("hips = [0.0, 0.0, 0.0]");
    let lunge = staging(
        "hips = [0.0, -0.3, 0.3]\nhips_turn = [0, 35, 0]\nchest_turn = [0, 10, 0]\nleft_foot = [-0.14, 0.101, 0.75]\nright_foot = [0.14, 0.101, -0.3]",
    );
    assert!(stand.hip_drop[1] < 0.05 && lunge.hip_drop[1] > 0.3, "{:?} {:?}", stand.hip_drop, lunge.hip_drop);
    assert!(lunge.line_deg[1] < 25.0, "{:?}", lunge.line_deg);
    // The gather turns the chest 30 degrees right of the pelvis: a positive twist.
    assert!(stand.contrapposto_deg[0][0] > 15.0, "{:?}", stand.contrapposto_deg);
    // Rolling the chest one way and the pelvis the other tilts the two lines apart.
    let level = stand.contrapposto_deg[1][1];
    let tilted = staging("hips_turn = [0, 0, 10]\nchest_turn = [0, 0, -25]").contrapposto_deg[1][1];
    assert!(level < 5.0 && tilted > 20.0, "level {level}, tilted {tilted}");
}

/// A built-in mocap clip read back on the built-in body.
fn reference(name: &str) -> crate::compile::Clip {
    let text = crate::measure::read(name).unwrap();
    crate::measure::import(&text, &Skeleton::default(), None).unwrap()
}

fn study(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/anime/study/{name}.toml"))
}

fn codes(clip: &crate::compile::Clip) -> Vec<&'static str> {
    check(clip, None).issues.iter().map(|i| i.code).collect()
}

/// Every motion file shipped with the tool.
fn shipped() -> Vec<PathBuf> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions");
    let mut out = Vec::new();
    for dir in ["anime/attack", "anime/air", "anime/float", "anime/move", "anime/study", "katana", "hammer"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "toml") {
                out.push(path);
            }
        }
    }
    out
}

#[test]
fn a_mocap_clip_read_back_measures_as_it_was_captured() {
    // What the clips' supplier measured on its own body for UAL Sword_Regular A, B and C: hips
    // below standing, chest yaw range, twist, blade span and peak tip speed.
    let measured = [
        ("ual:sword_a", 28.2, 225.0, 60.0, 164.0, 60.0),
        ("ual:sword_b", 38.5, 253.0, 76.0, 173.0, 83.0),
        ("ual:sword_c", 32.5, 542.0, 77.0, 156.0, 65.0),
    ];
    for (name, drop, chest, twist, span, tip) in measured {
        let m = crate::measure::measures(&reference(name));
        assert!((m.hips_below_standing_cm - drop).abs() < 1.0, "{name}: {}", m.hips_below_standing_cm);
        assert!((m.chest_yaw_range - chest).abs() <= 2.0, "{name}: {}", m.chest_yaw_range);
        assert!((m.twist_max - twist).abs() <= 2.0, "{name}: {}", m.twist_max);
        assert!((m.swings[0].span_deg - span).abs() <= 3.0, "{name}: {:?}", m.swings[0]);
        assert!((m.swings[0].peak_tip_mps - tip).abs() <= 3.0, "{name}: {:?}", m.swings[0]);
    }
}

#[test]
fn a_blade_along_the_flank_under_the_arm_is_tucked_and_mocap_and_shipped_clips_are_not() {
    for name in ["ual:sword_a", "ual:sword_b", "ual:sword_c"] {
        assert_eq!(check(&reference(name), None).tucked_frames, 0, "{name}");
    }
    for path in shipped() {
        let clip = load(&path, &Skeleton::default(), &[]).unwrap().clip;
        assert!(!codes(&clip).contains(&"blade_tucked"), "{}", path.display());
    }
    // The coil a game owner rejected: the fist at the right hip, the sword pointing back past
    // the flank, under the arm, for a held moment. A sheath draw may say so.
    let motion = |ok: &str| {
        format!(
            "name = \"coil\"\n[poses.guard]\nright_hand = [0.25, 1.0, 0.35]\nblade = [0.0, 0.3, 1.0]\n\
             [poses.coil]\nright_hand = [0.2, 0.95, 0.15]\nright_elbow = [0.6, -0.8, 0.2]\nblade = [-0.15, 0.1, -1.0]\n\
             [[keys]]\nt = 0\npose = \"guard\"\n[[keys]]\nt = 0.2\npose = \"coil\"\nhold = 0.1\n{ok}\n[[keys]]\nt = 0.5\npose = \"guard\"\n"
        )
    };
    let clip = |ok: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(ok)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    };
    let report = check(&clip(""), None);
    let found = report.issues.iter().find(|i| i.code == "blade_tucked").expect("the tuck is not caught");
    assert!(found.message.contains("pocket"), "{}", found.message);
    assert!(!codes(&clip("tuck_ok = true")).contains(&"blade_tucked"));
}

#[test]
fn the_grip_band_holds_the_mocap_and_catches_a_blade_along_the_forearm() {
    let (mut angles, mut deviations) = (Vec::new(), Vec::new());
    for name in ["ual:sword_a", "ual:sword_b", "ual:sword_c"] {
        let clip = reference(name);
        assert!(!codes(&clip).contains(&"grip_off"), "{name}");
        for f in &clip.frames {
            let (angle, wrist) = crate::measure::grip(f).unwrap();
            angles.push(angle);
            deviations.push(wrist.y);
        }
    }
    // As the clips' supplier measured them: 45 / 78 / 107 and -48 / -13 / 18.
    let [a, d] = [&angles, &deviations].map(|v| crate::measure::percentiles(v));
    for (got, want) in a.iter().chain(&d).zip([45.0, 78.0, 107.0, -48.0, -13.0, 18.0]) {
        assert!((got - want).abs() <= 2.0, "{a:?} {d:?}");
    }
    // This tool's solver holds a katana 30 to 40 degrees off the forearm: the kendo guard and
    // impact (UEDA92: 30 to 50), inside the band, though the one-handed mocap holds it wider.
    let file = path("slash_b");
    let clip = load(&file, &Skeleton::default(), &[]).unwrap().clip;
    assert!(check(&clip, None).grip.unwrap().blade_forearm_deg[1] < 40.0);
    assert!(!codes(&clip).contains(&"grip_off"));
    // A motion held another way says so in its `[checks]`: here the impact as the one-handed
    // mocap holds it, and the solver's 30 degrees at the hit is out.
    let text = format!(
        "{}\n[checks.grip.impact]\nangle = [60, 90]\ndeviation = [-55, 0]\n",
        std::fs::read_to_string(&file).unwrap()
    );
    let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    assert_eq!(clip.profile.grip["impact"].angle, [60.0, 90.0]);
    assert_eq!(clip.profile.grip["guard"].angle, [10.0, 130.0]);
    let report = check(&clip, None);
    let found = report.issues.iter().find(|i| i.code == "grip_off").expect("not caught");
    assert!(found.message.starts_with("impact:"), "{}", found.message);
}

#[test]
fn a_cut_that_rises_steeply_through_the_hit_is_a_scoop_unless_it_says_so() {
    for name in ["ual:sword_a", "ual:sword_b", "ual:sword_c"] {
        let clip = reference(name);
        let rise = crate::measure::swings(&clip)[0].rise_deg;
        assert!(rise.abs() < 35.0, "{name}: {rise}");
        assert!(!codes(&clip).contains(&"swing_scoop"), "{name}");
    }
    let motion = |plane: &str| {
        format!(
            "name = \"scoop\"\n[poses.low]\nright_hand = [0.2, 0.8, 0.35]\nblade = [0.0, 0.2, 1.0]\n\
             [poses.up]\nright_hand = [0.2, 1.3, 0.35]\nright_elbow = [0.8, -0.4, -0.2]\nblade = [0.0, 0.6, 1.0]\n\
             [[keys]]\nt = 0\npose = \"low\"\n[[keys]]\nt = 0.15\npose = \"up\"\nease = \"in\"\nhit = true\n{plane}\n[[keys]]\nt = 0.4\npose = \"up\"\n"
        )
    };
    let clip = |plane: &str| {
        let spec: crate::spec::MotionSpec = toml::from_str(&motion(plane)).unwrap();
        crate::compile::compile(&spec, &Skeleton::default(), None).unwrap()
    };
    let scoop = clip("");
    assert!(crate::measure::swings(&scoop)[0].rise_deg > scoop.profile.scoop_deg, "{:?}", crate::measure::swings(&scoop));
    assert!(codes(&scoop).contains(&"swing_scoop"));
    assert!(!codes(&clip("plane = \"diagonal_up\"")).contains(&"swing_scoop"));
}

#[test]
fn a_swing_plane_is_fitted_to_the_tip_path() {
    // Points on an arc tipped 30 degrees from level: the fit finds that plane.
    let tilt = 30f32.to_radians();
    let normal = glam::Vec3::new(0.0, tilt.cos(), tilt.sin());
    let up = normal.cross(glam::Vec3::X);
    let points: Vec<glam::Vec3> = (0..8).map(|i| (glam::Vec3::X * (i as f32 * 0.3).cos() + up * (i as f32 * 0.3).sin()) * 1.2).collect();
    let found = crate::measure::plane_normal(&points);
    assert!(found.dot(normal).abs() > 0.999, "{found}");
}

#[test]
fn every_kind_resolves_and_says_what_each_value_rests_on() {
    for (kind, text) in crate::profile::KINDS {
        let profile = crate::profile::resolve(kind, &[]).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(profile.kind, *kind);
        // Whatever a kind's own file sets, its `[basis]` explains.
        let own: toml::Table = text.parse().unwrap();
        let basis = own.get("basis").and_then(|b| b.as_table()).cloned().unwrap_or_default();
        for key in own.keys().filter(|k| !["base", "basis"].contains(&k.as_str())) {
            assert!(basis.contains_key(key), "{kind}: `{key}` has no basis");
        }
        for code in &profile.off {
            assert!(!code.is_empty());
        }
    }
    let unknown = crate::profile::resolve("ballet_cut", &[]).unwrap_err();
    assert!(unknown.contains("katana_cut"), "{unknown}");
    // A misspelt value is refused, not ignored.
    let typo: toml::Table = "grip_bnd = [1, 2]".parse().unwrap();
    assert!(crate::profile::resolve("default", &[typo]).is_err());
}

#[test]
fn a_motion_layers_its_own_checks_over_its_kind() {
    let layer: toml::Table = "off = [\"foot_slide\"]\ntuck_cm = 20\n[joints]\n\"knee\" = [-8, 160]".parse().unwrap();
    let parry = crate::profile::resolve("parry", &[layer]).unwrap();
    // Codes add up from default through katana_cut and parry to the motion.
    assert!(!parry.judges("flat_cut") && !parry.judges("foot_slide") && parry.judges("grip_off"));
    assert_eq!(parry.tuck_cm, 20.0);
    assert_eq!(parry.hit_by_s, Some(0.17));
    // Tables merge: the motion's knee beside the default's wrist.
    assert!(parry.joints.contains_key("knee") && parry.joints.contains_key("wrist sideways"));
    let on: toml::Table = "on = [\"flat_cut\"]".parse().unwrap();
    assert!(crate::profile::resolve("parry", &[on]).unwrap().judges("flat_cut"));
}

#[test]
fn a_clip_file_keeps_the_harness_it_was_judged_by() {
    let clip = load(&study("parry"), &Skeleton::default(), &[]).unwrap().clip;
    assert_eq!(clip.profile.kind, "parry");
    let text = crate::compile::export(&clip, &Skeleton::default()).to_string();
    let back = crate::measure::import(&text, &Skeleton::default(), None).unwrap();
    assert_eq!(back.profile, clip.profile);
    // Judged again as a plain cut, the parry's flat beat is a flat cut, or a trailing edge.
    let mut again = crate::measure::import(&text, &Skeleton::default(), None).unwrap();
    crate::Harness { kind: Some("katana_cut".into()), ..Default::default() }.apply(&mut again).unwrap();
    assert_eq!(again.profile.kind, "katana_cut");
    let flat = |c: &[&str]| c.contains(&"flat_cut") || c.contains(&"edge_trails");
    assert!(flat(&codes(&again)) && !flat(&codes(&back)));
}

#[test]
fn a_parry_that_lands_late_has_met_nothing() {
    let text = std::fs::read_to_string(study("parry")).unwrap().replace("\r\n", "\n").replacen("t = 0.08\n", "t = 0.25\n", 1).replacen("t = 0.12\n", "t = 0.3\n", 1);
    let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
    let late = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    assert!(codes(&late).contains(&"late_hit"), "{:?}", late.hits);
    let clip = load(&study("parry"), &Skeleton::default(), &[]).unwrap().clip;
    assert!(!codes(&clip).contains(&"late_hit"));
}

/// Warnings and errors (not hints) on a motion, judged by its own kind.
fn warnings(path: &std::path::Path, skeleton: &Skeleton) -> Vec<&'static str> {
    let loaded = load(path, skeleton, &[]).unwrap();
    let mut report = check(&loaded.clip, loaded.previous.as_ref());
    report.issues.extend(loaded.next.and_then(|n| crate::check::handover(&loaded.clip, &n)));
    report.issues.retain(|i| loaded.clip.profile.judges(i.code));
    let mut found: Vec<&'static str> = report.issues.iter().filter(|i| i.level != "hint").map(|i| i.code).collect();
    found.sort();
    found.dedup();
    found
}

/// Shipped motions with warnings their kind should not forgive: each was looked at, judged a real
/// defect, and waits for its fix (the clip or the solver). Fixing one fails this test until its
/// line goes.
const DEFECTS: &[(&str, &[&str], &str)] = crate::dryrun::KNOWN_DEFECTS;

#[test]
fn every_motion_fit_for_its_kind_passes_and_the_known_bad_are_still_caught() {
    // The references: no warning under their kind.
    for name in ["ual:sword_a", "ual:sword_b", "ual:sword_c"] {
        let clip = reference(name);
        let found: Vec<_> = check(&clip, None).issues.into_iter().filter(|i| i.level != "hint").map(|i| (i.code, i.message)).collect();
        let listed = DEFECTS.iter().find(|d| d.0 == name).map_or(&[][..], |d| d.1);
        let codes: Vec<&str> = found.iter().map(|f| f.0).filter(|c| !listed.contains(c)).collect();
        assert!(codes.is_empty(), "{name}: {found:?}");
    }
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions");
    let mut wrong = Vec::new();
    for path in shipped() {
        let rel = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        let body = crate::dryrun::made_for(&path).unwrap().unwrap_or_default();
        let found = warnings(&path, &body);
        let mut listed: Vec<&str> = DEFECTS.iter().find(|d| d.0 == rel).map_or(vec![], |d| d.1.to_vec());
        listed.sort();
        if found != listed {
            wrong.push(format!("{rel}: found {found:?}, listed {listed:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}


#[test]
fn a_kind_can_make_a_hint_a_fault() {
    let cut = crate::profile::resolve("katana_cut", &[]).unwrap();
    assert_eq!(cut.level("hint", "swing_scoop"), "warning");
    assert_eq!(cut.level("hint", "no_tame"), "hint");
    // Built on a cut, a spin inherits it; a rising launcher does not judge the scoop at all.
    assert_eq!(crate::profile::resolve("spin", &[]).unwrap().level("hint", "swing_scoop"), "warning");
    assert!(!crate::profile::resolve("launcher_rise", &[]).unwrap().judges("swing_scoop"));
    assert_eq!(crate::profile::resolve("default", &[]).unwrap().level("hint", "swing_scoop"), "hint");
}

#[test]
fn a_wrist_cocked_toward_the_thumb_in_a_held_pose_is_out_but_not_in_the_swing() {
    let p = crate::profile::resolve("katana_cut", &[]).unwrap();
    // The dry run's crank at the wind-up: 38 to 40 toward the thumb.
    assert!(p.grip["windup"].outside(115.0, 39.0).0 > 0.0);
    // The mocap's furthest wind-up and the accepted overhead finisher.
    assert_eq!(p.grip["windup"].outside(105.0, 29.0).0, 0.0);
    assert_eq!(p.grip["windup"].outside(107.0, 31.0).0, 0.0);
    // Racing into the blow the wrist rolls through.
    assert_eq!(p.grip["swing"].outside(116.0, 45.0).0, 0.0);
    // Putting the blade away turns the hand over.
    assert_eq!(crate::profile::resolve("sheathe", &[]).unwrap().grip["guard"].outside(115.0, 40.0).0, 0.0);
}

#[test]
fn the_edge_is_judged_only_while_the_blade_cuts() {
    // A tsume cut: held, crossed in a few frames, carried on past the hit and settled slowly.
    let combo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/attack/combo_1.toml");
    let clip = load(&combo, &Skeleton::default(), &[]).unwrap().clip;
    let phase = crate::measure::phases(&clip);
    let edges = crate::check::edge_frames(&clip, &phase);
    let hit = (clip.hits[0] * crate::compile::FPS as f32).round() as usize;
    // The hit is a cutting frame; the wind-up and the slow return are not.
    assert!(edges.iter().any(|e| e.0 == hit), "{edges:?}");
    assert!(edges.iter().all(|e| (2..=4).contains(&e.2)), "{edges:?}");
    // The edge leads through the swing of an accepted cut: no two frames running past the
    // swing limit, and none turned past the flat.
    let swing: Vec<_> = edges.iter().filter(|e| e.2 == 2).collect();
    assert!(swing.iter().all(|e| e.1 < 90.0), "{edges:?}");
    assert!(swing.windows(2).all(|w| w[0].0 + 1 != w[1].0 || w[0].1.min(w[1].1) < clip.profile.edge["swing"]), "{edges:?}");
    let report = check(&clip, None);
    assert!(report.edge.is_some() && !report.issues.iter().any(|i| i.code == "edge_trails"));
    // A parry beats on the flat on purpose.
    assert!(!crate::profile::resolve("parry", &[]).unwrap().judges("edge_trails"));
}

#[test]
fn a_motion_is_compiled_for_the_weapon_the_character_really_holds() {
    // `--weapon` (and `--length`, `--handle`) put the real weapon's sizes over the motion's own
    // [weapon], so a long katana's handle is not mistaken for the default one: its butt would end
    // in the belly while every check thought it clear.
    let motion = "name = \"held\"
[weapon]
lean = 15
[poses.up]
right_hand = [0.25, 1.5, 0.1]
right_elbow = [0.9, 0.1, 0.2]
blade = [0.1, 0.9, -0.3]
[poses.down]
right_hand = [0.05, 0.9, 0.5]
right_elbow = [0.5, -0.85, 0.0]
blade = [0.0, 0.2, 1.0]
[[keys]]
t = 0
pose = \"up\"
[[keys]]
t = 0.4
pose = \"down\"
hit = true
";
    let dir = std::env::temp_dir().join(format!("tametsume-weapon-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("held.toml");
    std::fs::write(&path, motion).unwrap();
    let held = |set: &[(String, f32)]| {
        let clip = crate::load(&path, &Skeleton::default(), set).unwrap().clip;
        let json = crate::compile::export(&clip, &Skeleton::default());
        (json["weapon"]["length"].as_f64().unwrap(), json["weapon"]["handle"].as_f64().unwrap(), clip.tsume)
    };
    let own = held(&[]);
    let real = held(&[("weapon.length".into(), 1.0), ("weapon.handle".into(), 0.34), ("tsume".into(), 1.0)]);
    assert!((own.1 - 0.16).abs() < 0.01, "{own:?}");
    assert!((real.0 - 1.0).abs() < 0.01 && (real.1 - 0.34).abs() < 0.01, "{real:?}");
    // The feel still takes plain names.
    assert_eq!(real.2, 1.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stretch_draws_a_fast_limb_longer_but_is_judged_unstretched() {
    let plain = load(&path("slash_a"), &Skeleton::default(), &[]).unwrap();
    let long = load(&path("slash_a"), &Skeleton::default(), &[("stretch".into(), 0.4)]).unwrap();
    // What the checks read is the unstretched body.
    assert!(plain.clip.frames.iter().zip(&long.clip.frames).all(|(a, b)| a.tip == b.tip && a.position == b.position));
    let json = crate::compile::export(&long.clip, &Skeleton::default());
    let blade = json["blade_lengths"].as_array().expect("no blade_lengths");
    let most = blade.iter().filter_map(|v| v.as_f64()).fold(0.0, f64::max);
    assert!(most > 1.1 && most <= 1.4001, "blade drawn {most:.2} long");
    for &h in &long.clip.hits {
        let f = (h * crate::compile::FPS as f32).round() as usize;
        assert!((blade[f].as_f64().unwrap() - 1.0).abs() < 1e-3, "hit frame stretched");
    }
    assert!(crate::compile::export(&plain.clip, &Skeleton::default())["blade_lengths"].is_null());
}

#[test]
fn squash_draws_the_trunk_shorter_on_a_blow_and_springs_back() {
    let plain = load(&path("slash_a"), &Skeleton::default(), &[]).unwrap().clip;
    let clip = load(&path("slash_a"), &Skeleton::default(), &[("squash".into(), 0.2)]).unwrap().clip;
    assert!(plain.frames.iter().zip(&clip.frames).all(|(a, b)| a.position == b.position), "the checks must see the body as solved");
    let json = crate::compile::export(&clip, &Skeleton::default());
    let spine: Vec<f64> = json["lengths"]["J_Bip_C_Spine"].as_array().expect("no spine lengths").iter().filter_map(|v| v.as_f64()).collect();
    let hit = (clip.hits[0] * crate::compile::FPS as f32).round() as usize;
    assert!(spine[hit] < 0.92, "spine {:.2} at the hit", spine[hit]);
    assert!(spine[hit..].iter().any(|&k| k > 1.005), "no rebound after the hit");
    // The feet stay where they were.
    for foot in [crate::skeleton::Bone::LFoot, crate::skeleton::Bone::RFoot].map(|b| b as usize) {
        assert!(clip.drawn[hit].position[foot].distance(clip.frames[hit].position[foot]) < 1e-4);
    }
    // The knee kept the leg's lengths.
    use crate::skeleton::Bone::*;
    let (h, k, a) = (RUpperLeg as usize, RLowerLeg as usize, RFoot as usize);
    let len = |f: &crate::solve::Solved| (f.position[k].distance(f.position[h]), f.position[a].distance(f.position[k]));
    let (x, y) = (len(&clip.drawn[hit]), len(&clip.frames[hit]));
    assert!((x.0 - y.0).abs() < 1e-3 && (x.1 - y.1).abs() < 1e-3, "{x:?} {y:?}");
}

#[test]
fn bounce_swings_the_trunk_further_past_a_stop_but_keeps_the_hits() {
    let calm = load(&path("slash_a"), &Skeleton::default(), &[("track".into(), 1.0)]).unwrap().clip;
    let lively = load(&path("slash_a"), &Skeleton::default(), &[("track".into(), 1.0), ("track.bounce".into(), 1.0)]).unwrap().clip;
    let chest = crate::skeleton::Bone::UpperChest as usize;
    let most = calm.frames.iter().zip(&lively.frames).map(|(a, b)| a.rotation[chest].angle_between(b.rotation[chest]).to_degrees()).fold(0.0, f32::max);
    assert!(most > 2.0, "bounce changed the chest by only {most:.1} degrees");
    for &h in &lively.hits {
        let f = (h * crate::compile::FPS as f32).round() as usize;
        assert!(calm.frames[f].tip.distance(lively.frames[f].tip) < 0.01, "the blade moved at the hit");
    }
}

#[test]
fn arc_bends_the_spine_further_but_never_adds_a_warning() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/study/punch.toml");
    let plain = load(&file, &Skeleton::default(), &[("arc".into(), 0.0)]).unwrap();
    let bent = load(&file, &Skeleton::default(), &[("arc".into(), 1.0)]).unwrap();
    assert!(crate::serious(&bent).is_subset(&crate::serious(&plain)));
    use crate::skeleton::Bone::*;
    let bend = |f: &crate::solve::Solved| f.rotation[Hips as usize].angle_between(f.rotation[UpperChest as usize]).to_degrees();
    let most = |c: &crate::compile::Clip| c.frames.iter().map(bend).fold(0.0, f32::max);
    assert!(most(&bent.clip) > most(&plain.clip) + 1.5, "{} -> {}", most(&plain.clip), most(&bent.clip));
}

#[test]
fn a_blow_throws_the_ponytail() {
    let clip = load(&path("slash_a"), &Skeleton::default(), &[]).unwrap().clip;
    let calm = crate::compile::ponytail(&clip.frames);
    let most = calm.iter().zip(&clip.tail).map(|(a, b)| a[a.len() - 1].distance(b[b.len() - 1])).fold(0.0, f32::max);
    assert!(most > 0.03, "the tail's end moved only {:.1} cm", most * 100.0);
    let json = crate::compile::export(&clip, &Skeleton::default());
    let accents = json["accents"].as_array().unwrap();
    assert_eq!(accents.len(), clip.hits.len());
    for a in accents {
        assert!(a["shake"]["amplitude_m"].as_f64().unwrap() > 0.0);
        let v = a["secondary"]["velocity"].as_array().unwrap();
        assert!(v.iter().map(|c| c.as_f64().unwrap().powi(2)).sum::<f64>().sqrt() > 0.5, "no throw");
        // Each thing that hangs is thrown, the light hair harder than the heavy scabbard.
        let speed = |part: &str| a["secondary"]["parts"][part].as_array().unwrap().iter().map(|c| c.as_f64().unwrap().powi(2)).sum::<f64>().sqrt();
        assert!(speed("hair") > speed("scabbard") && speed("scabbard") > 0.1, "hair {} scabbard {}", speed("hair"), speed("scabbard"));
        assert!(speed("cloth") > 0.1);
    }
}

#[test]
fn the_drawn_arc_bends_the_spine_and_leaves_the_hands_and_weapon() {
    // A kick with the arms free, and a two-handed draw whose arms have no length to spare.
    for name in ["back_kick", "iai"] {
        drawn_arc_case(name);
    }
}

fn drawn_arc_case(name: &str) {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/anime/attack/{name}.toml"));
    let clip = load(&file, &Skeleton::default(), &[("stretch".into(), 0.0), ("squash".into(), 0.0)]).unwrap().clip;
    assert!(!clip.drawn.is_empty());
    use crate::skeleton::Bone::*;
    let mut bent = 0.0f32;
    for (a, b) in clip.frames.iter().zip(&clip.drawn) {
        for hand in [LHand, RHand].map(|h| h as usize) {
            assert!(a.position[hand].distance(b.position[hand]) < 1e-5 && a.rotation[hand].angle_between(b.rotation[hand]) < 2e-3, "{} {}", a.position[hand].distance(b.position[hand]), a.rotation[hand].angle_between(b.rotation[hand]));
        }
        assert!(a.tip.distance(b.tip) < 1e-5);
        let spine = |f: &crate::solve::Solved| f.rotation[Hips as usize].inverse() * f.rotation[UpperChest as usize];
        bent = bent.max(spine(a).angle_between(spine(b)).to_degrees());
    }
    assert!(bent > 8.0, "{name}: the drawn arc bent the spine only {bent:.1} degrees");
}

/// Where `bone` is at `frame` when a player poses the skeleton from the .vrma's nodes and
/// channels: translation channels where the file has them, the node's rest offset otherwise.
fn vrma_bone_at(bytes: &[u8], bone: usize, frame: usize) -> glam::Vec3 {
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&bytes[20..20 + word(12)]).unwrap();
    let bin = &bytes[28 + word(12)..];
    let value = |node: usize, path: &str, width: usize| -> Option<Vec<f32>> {
        let animation = &json["animations"][0];
        let channel = animation["channels"].as_array().unwrap().iter().find(|c| c["target"]["node"] == node && c["target"]["path"] == path)?;
        let sampler = &animation["samplers"][channel["sampler"].as_u64().unwrap() as usize];
        let accessor = &json["accessors"][sampler["output"].as_u64().unwrap() as usize];
        let view = &json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        let at = view["byteOffset"].as_u64().unwrap() as usize + frame * width * 4;
        Some((0..width).map(|k| f32::from_le_bytes(bin[at + k * 4..at + k * 4 + 4].try_into().unwrap())).collect())
    };
    let mut chain = vec![bone];
    while crate::skeleton::PARENTS[*chain.last().unwrap()] >= 0 {
        chain.push(crate::skeleton::PARENTS[*chain.last().unwrap()] as usize);
    }
    let (mut position, mut rotation) = (glam::Vec3::ZERO, glam::Quat::IDENTITY);
    for &node in chain.iter().rev() {
        let local = match value(node, "translation", 3) {
            Some(v) => glam::Vec3::from_slice(&v),
            None => {
                let t = &json["nodes"][node]["translation"];
                glam::Vec3::new(t[0].as_f64().unwrap() as f32, t[1].as_f64().unwrap() as f32, t[2].as_f64().unwrap() as f32)
            }
        };
        position += rotation * local;
        rotation *= glam::Quat::from_slice(&value(node, "rotation", 4).unwrap());
    }
    position
}

#[test]
fn the_vrma_plays_the_body_as_drawn_stretched_squashed_and_arced() {
    let skeleton = Skeleton::default();
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/attack/back_kick.toml");
    let clip = crate::load(&file, &skeleton, &[]).unwrap().clip;
    assert!(!clip.drawn.is_empty(), "the example draws nothing over the solved body");
    let bytes = crate::vrma::export(&clip, &skeleton);
    let mut differs = 0.0f32;
    for frame in (0..clip.frames.len()).step_by(3) {
        for bone in [Bone::Head, Bone::RHand, Bone::LHand, Bone::RLowerArm, Bone::LLowerLeg].map(|b| b as usize) {
            let got = vrma_bone_at(&bytes, bone, frame);
            let want = clip.shown()[frame].position[bone];
            let want = glam::Vec3::new(-want.x, want.y, -want.z);
            assert!(got.distance(want) < 2e-3, "frame {frame} bone {bone}: {got} not {want}");
            let solved = clip.frames[frame].position[bone];
            differs = differs.max(got.distance(glam::Vec3::new(-solved.x, solved.y, -solved.z)));
        }
    }
    assert!(differs > 0.01, "the file plays the solved body, not the drawn one");
}

#[test]
fn a_free_left_wrist_bends_as_written_and_reads_back_the_same() {
    let skeleton = Skeleton::default();
    let wrist = |set: &str| {
        let text = format!(
            "name = \"t\"\n[poses.idle]\nhips = [0.0, -0.06, 0.0]\nright_hand = [0.3, 1.0, -0.2]\n\
             left_hand = [-0.35, 1.1, -0.25]\nleft_elbow = [-0.8, -0.4, 0.2]\nblade = [0.2, 0.6, -0.8]\n{set}\n\
             [[keys]]\nt = 0.0\npose = \"idle\"\n[[keys]]\nt = 0.3\npose = \"idle\"\n"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        let f = &crate::compile::compile(&spec, &skeleton, None).unwrap().frames[5];
        let forearm = f.rotation[Bone::LLowerArm as usize] * glam::Vec3::NEG_X;
        (crate::limits::wrist(forearm, f.rotation[Bone::LHand as usize], -1.0), f.position[Bone::LHand as usize])
    };
    let (plain, at) = wrist("");
    assert!(plain[0].abs() < 1.0 && plain[1].abs() < 1.0, "{plain:?}");
    for want in [[40.0, 0.0], [-50.0, 0.0], [0.0, 25.0], [30.0, -20.0]] {
        let (got, moved) = wrist(&format!("left_wrist = [{}, {}]", want[0], want[1]));
        assert!((got[0] - want[0]).abs() < 2.0 && (got[1] - want[1]).abs() < 2.0, "{want:?} read back {got:?}");
        assert!(moved.distance(at) < 1e-3, "the wrist moved");
    }
}

#[test]
fn a_landing_shakes_the_camera_down_without_a_flash() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/air/jump.toml");
    let clip = load(&file, &Skeleton::default(), &[]).unwrap().clip;
    let json = crate::compile::export(&clip, &Skeleton::default());
    let landings: Vec<_> = json["accents"].as_array().unwrap().iter().filter(|a| a["kind"] == "landing").collect();
    assert_eq!(landings.len(), 1);
    let a = landings[0];
    let f = a["frame"].as_u64().unwrap() as usize;
    assert!(clip.frames[f - 1].air > 0.5 && clip.frames[f].air <= 0.5);
    assert_eq!(a["shake"]["direction"][1], -1.0);
    assert_eq!(a["flash"]["frames"], 0);
}

#[test]
fn a_contact_holds_its_spot_of_the_world_while_the_body_wheels_over_it() {
    let spec: crate::spec::MotionSpec = toml::from_str(include_str!("../../../motions/anime/air/cartwheel.toml")).unwrap();
    assert!(spec.contacts.len() >= 4, "the cartwheel is written with contacts");
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    for c in &spec.contacts {
        let bone = match c.part {
            crate::spec::Limb::LeftHand => Bone::LHand,
            crate::spec::Limb::RightHand => Bone::RHand,
            crate::spec::Limb::LeftFoot => Bone::LFoot,
            crate::spec::Limb::RightFoot => Bone::RFoot,
        };
        let at = crate::pose::model(c.at);
        let (a, b) = ((c.from * 60.0).round() as usize, ((c.to * 60.0).round() as usize).min(clip.frames.len() - 1));
        // A foot may roll onto its ball as the heel lifts and turn on it: then the ball holds
        // the spot, give or take the turn.
        let ball = match bone {
            Bone::LFoot => Some(Bone::LToe),
            Bone::RFoot => Some(Bone::RToe),
            _ => None,
        };
        let held = |i: usize| clip.frames[i].position[ball.unwrap_or(bone) as usize];
        for i in a..=b {
            let p = clip.frames[i].position[bone as usize];
            let flat = glam::Vec2::new(p.x - at.x, p.z - at.z).length();
            let rolled = held(i).distance(held(a));
            assert!(flat < 0.03 && (p.y - at.y).abs() < 0.03 || ball.is_some() && rolled < 0.05,
                "{:?} at frame {i} is {flat:.3} m off its spot, height {:.3}; its ball moved {rolled:.3}", c.part, p.y);
        }
    }
}

#[test]
fn a_warning_one_pose_change_cures_comes_with_that_change_tried_and_working() {
    // A thrust whose impact elbow is aimed out and up: the blade cannot be held as written.
    let text = include_str!("../../../motions/anime/study/thrust.toml");
    let mut table: toml::Table = text.parse().unwrap();
    table.remove("then");
    let poses = table["poses"].as_table_mut().unwrap();
    poses["impact"].as_table_mut().unwrap().insert("right_elbow".into(), toml::Value::try_from([1.0, 0.3, 0.0]).unwrap());
    let dir = std::env::temp_dir().join(format!("tametsume-repair-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("thrust.toml");
    let build = |table: &toml::Table| {
        std::fs::write(&file, toml::to_string(table).unwrap()).unwrap();
        crate::build_with(&file, &dir, &Skeleton::default(), &[], true).unwrap().report
    };
    let warned = |report: &serde_json::Value, code: &str| {
        report["issues"].as_array().unwrap().iter().filter(|i| i["code"] == code && i["level"] != "hint").count()
    };
    let report = build(&table);
    let tried = report["issues"].as_array().unwrap().iter().find(|i| i["code"] == "try").expect("a change to try").clone();
    let message = tried["message"].as_str().unwrap();
    // "clears `code` (...): write `field = [..]` in `[poses.name]` (now [..])"
    let code = message.split('`').nth(1).unwrap();
    let write = message.split("write `").nth(1).unwrap().split('`').next().unwrap();
    let pose = message.split("[poses.").nth(1).unwrap().split(']').next().unwrap();
    let (field, value) = write.split_once(" = ").unwrap();
    let value: toml::Value = toml::from_str::<toml::Table>(&format!("v = {value}")).unwrap()["v"].clone();
    assert!(warned(&report, code) > 0);
    table["poses"].as_table_mut().unwrap()[pose].as_table_mut().unwrap().insert(field.into(), value);
    let fixed = build(&table);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(warned(&fixed, code) < warned(&report, code), "{message}");
    let count = |r: &serde_json::Value| r["issues"].as_array().unwrap().iter().filter(|i| i["level"] != "hint").count();
    assert!(count(&fixed) < count(&report), "{message}");
}

#[test]
fn a_blow_aimed_with_at_lands_there_and_one_out_of_reach_is_left_as_written() {
    let text = include_str!("../../../motions/anime/study/kick.toml");
    let aimed = |at: &str| {
        let mut table: toml::Table = text.parse().unwrap();
        table.remove("then");
        for k in table["keys"].as_array_mut().unwrap() {
            let k = k.as_table_mut().unwrap();
            if k.get("hit").and_then(|h| h.as_bool()) == Some(true) && !at.is_empty() {
                k.insert("at".into(), toml::from_str::<toml::Table>(&format!("v = {at}")).unwrap()["v"].clone());
            }
        }
        let spec: crate::spec::MotionSpec = table.try_into().unwrap();
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let f = (clip.hits[0] * 60.0).round() as usize;
        let toe = clip.frames[f].position[Bone::RToe as usize];
        let codes: Vec<&str> = crate::check::check(&clip, None).issues.iter().filter(|i| i.level != "hint").map(|i| i.code).collect();
        (toe, codes)
    };
    // A low kick to the shin: the foot is brought down onto the spot.
    let (toe, codes) = aimed("[0.15, 0.55, 0.85]");
    assert!(toe.distance(crate::pose::model([0.15, 0.55, 0.85])) < 0.03, "{toe}");
    assert!(!codes.contains(&"missed_target") && !codes.contains(&"joint_limit"), "{codes:?}");
    // Head height from this stance is beyond the leg: the kick stays as written and says so.
    let (written, _) = aimed("");
    let (toe, codes) = aimed("[0.30, 1.45, 0.75]");
    assert!(toe.distance(written) < 1e-4);
    assert!(codes.contains(&"missed_target"), "{codes:?}");
}

#[test]
fn a_described_pose_turns_into_the_numbers_it_describes() {
    let text = r#"
name = "described"
[poses.base]
crouch = 0.3
face = 40
lean = [20, -6]
twist = -15
stance = { width = 0.4, depth = 0.6, front = "left" }
[poses.drive]
from = "base"
step = { foot = "left", forward = 0.3, side = 0.05 }
reach = [{ hand = "right", toward = "forward", extend = 1.0 }, { hand = "left", toward = "out_down", extend = 0.5 }]
[poses.written]
from = "drive"
right_hand = [0.2, 1.0, 0.3]
[[keys]]
t = 0.0
pose = "base"
[[keys]]
t = 0.5
pose = "drive"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let base = crate::pose::resolve(&spec, "base").unwrap();
    assert!((base.hips.y + 0.3 * 0.77).abs() < 1e-4);
    assert_eq!((base.hips_turn.x, base.hips_turn.y, base.hips_turn.z), (40.0, 10.0, -3.0));
    assert_eq!((base.chest_turn.x, base.chest_turn.y, base.chest_turn.z), (-15.0, 10.0, -3.0));
    // Left foot in front: forward is -Z in model space.
    assert!((base.feet[0] - glam::Vec3::new(-0.2, 0.101, -0.3)).length() < 1e-4);
    assert!((base.feet[1] - glam::Vec3::new(0.2, 0.101, 0.3)).length() < 1e-4);
    let drive = crate::pose::resolve(&spec, "drive").unwrap();
    // The step goes on from where `base` had the foot, `side` away from the middle.
    assert!((drive.feet[0] - glam::Vec3::new(-0.25, 0.101, -0.6)).length() < 1e-4);
    // A full reach puts the wrist an arm's length (a hair short) from the shoulder, ahead of it.
    let (chest, at) = crate::pose::chest_of(&drive);
    let shoulder = at + chest * glam::Vec3::new(0.11, 0.05, 0.03);
    assert!((drive.right_hand.distance(shoulder) - 0.43 * 0.98).abs() < 1e-3);
    assert!((drive.right_hand - shoulder).normalize().dot(glam::Vec3::NEG_Z) > 0.999);
    assert!(drive.left_hand.y < drive.right_hand.y && drive.left_hand.x < -0.2);
    // A hand written in a later pose wins over a reach it inherits.
    let written = crate::pose::resolve(&spec, "written").unwrap();
    assert_eq!(written.right_hand, crate::pose::model([0.2, 1.0, 0.3]));
    assert_eq!(written.left_hand, drive.left_hand);
}

#[test]
fn directions_by_name_and_a_target_the_pose_reaches_and_looks_at() {
    let text = r#"
name = "aimed"
target = [0.0, 1.0, 1.5]
[poses.base]
crouch = 0.2
right_elbow = "out_down"
left_knee = "forward_in"
reach = { hand = "right", toward = "target", extend = 0.9 }
look = "target"
[[keys]]
t = 0.0
pose = "base"
[[keys]]
t = 0.5
pose = "base"
hit = true
at = "target"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let p = crate::pose::resolve(&spec, "base").unwrap();
    let s = std::f32::consts::FRAC_1_SQRT_2;
    assert!((p.right_elbow - glam::Vec3::new(s, -s, 0.0)).length() < 1e-4, "{}", p.right_elbow);
    // The left knee's "in" is toward the body's middle: +X for the left side.
    assert!(p.knees[0].x > 0.5 && p.knees[0].z < -0.5, "{}", p.knees[0]);
    // The hand lies on the line from its shoulder to the target.
    let (chest, at) = crate::pose::chest_of(&p);
    let shoulder = at + chest * glam::Vec3::new(0.11, 0.05, 0.03);
    let target = crate::pose::model([0.0, 1.0, 1.5]);
    assert!((p.right_hand - shoulder).normalize().dot((target - shoulder).normalize()) > 0.999);
    // Looking ahead and down at a target below the eyes: yaw small, pitch down.
    assert!(p.head_turn.x.abs() < 6.0 && p.head_turn.y > 3.0, "{}", p.head_turn);
    // A blade cannot be pointed at the target from the hand; the hit's `at` lands it there.
    let bad = text.replace("look = \"target\"", "look = \"target\"\nblade = \"target\"");
    let spec: crate::spec::MotionSpec = toml::from_str(&bad).unwrap();
    assert!(crate::pose::resolve(&spec, "base").is_err());
    // Without a `target`, "target" says what is missing.
    let none = text.replace("target = [0.0, 1.0, 1.5]\n", "");
    let spec: crate::spec::MotionSpec = toml::from_str(&none).unwrap();
    assert!(crate::pose::resolve(&spec, "base").err().unwrap().contains("target"));
}

#[test]
fn a_blow_that_falls_short_of_its_target_comes_with_a_step_in_that_lands_it() {
    // A low kick aimed a little further than the leg reaches from where it stands.
    let text = include_str!("../../../motions/anime/study/kick.toml");
    let mut table: toml::Table = text.parse().unwrap();
    table.remove("then");
    for k in table["keys"].as_array_mut().unwrap() {
        let k = k.as_table_mut().unwrap();
        if k.get("hit").and_then(|h| h.as_bool()) == Some(true) {
            k.insert("at".into(), toml::Value::try_from([0.15, 0.55, 1.1]).unwrap());
        }
    }
    let dir = std::env::temp_dir().join(format!("tametsume-step-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("kick.toml");
    let build = |table: &toml::Table| {
        std::fs::write(&file, toml::to_string(table).unwrap()).unwrap();
        crate::build_with(&file, &dir, &Skeleton::default(), &[], true).unwrap().report
    };
    let warned = |report: &serde_json::Value| report["issues"].as_array().unwrap().iter().any(|i| i["code"] == "missed_target");
    let report = build(&table);
    assert!(warned(&report));
    let tried = report["issues"].as_array().unwrap().iter().find(|i| i["code"] == "try" && i["message"].as_str().unwrap().contains("missed_target")).expect("a step to try").clone();
    let message = tried["message"].as_str().unwrap();
    // "write `hips = [..]` and `left_foot = [..]` in `[poses.impact]`": the hips go toward the
    // spot and the standing foot steps with them.
    assert!(message.contains("write `hips = ") && message.contains("and `left_foot = "), "{message}");
    let pose = message.split("[poses.").nth(1).unwrap().split(']').next().unwrap();
    let entry = table["poses"].as_table_mut().unwrap()[pose].as_table_mut().unwrap();
    for part in message.split("write ").nth(1).unwrap().split(" in `").next().unwrap().split(" and ") {
        let (field, value) = part.trim_matches('`').split_once(" = ").unwrap();
        entry.insert(field.into(), toml::from_str::<toml::Table>(&format!("v = {value}")).unwrap()["v"].clone());
    }
    let fixed = build(&table);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!warned(&fixed), "{message}");
}

#[test]
fn an_empty_right_wrist_bends_as_written_and_reads_back_the_same() {
    let skeleton = Skeleton::default();
    let wrist = |set: &str| {
        let text = format!(
            "name = \"t\"\n[weapon]\nkind = \"empty\"\n[poses.idle]\nhips = [0.0, -0.06, 0.0]\nright_hand = [0.35, 1.1, 0.25]\n\
             right_elbow = [0.8, -0.4, -0.2]\nleft_hand = [-0.3, 0.9, 0.1]\n{set}\n\
             [[keys]]\nt = 0.0\npose = \"idle\"\n[[keys]]\nt = 0.3\npose = \"idle\"\n"
        );
        let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
        let f = &crate::compile::compile(&spec, &skeleton, None).unwrap().frames[5];
        let forearm = f.rotation[Bone::RLowerArm as usize] * glam::Vec3::X;
        (crate::limits::wrist(forearm, f.rotation[Bone::RHand as usize], 1.0), f.position[Bone::RHand as usize])
    };
    let (plain, at) = wrist("");
    assert!(plain[0].abs() < 1.0 && plain[1].abs() < 1.0, "{plain:?}");
    for want in [[40.0, 0.0], [-55.0, 0.0], [0.0, 25.0], [30.0, -20.0]] {
        let (got, moved) = wrist(&format!("right_wrist = [{}, {}]", want[0], want[1]));
        assert!((got[0] - want[0]).abs() < 2.0 && (got[1] - want[1]).abs() < 2.0, "{want:?} read back {got:?}");
        assert!(moved.distance(at) < 1e-3, "the wrist moved");
    }
}

#[test]
fn a_weapon_that_floats_by_the_hand_follows_it_and_leaves_the_hand_free() {
    let text = r#"
name = "book"
[weapon]
kind = "empty"
floats = { at = [0.15, 0.1, 0.2], lag = 0.1 }
[poses.a]
right_hand = [0.3, 1.0, 0.2]
right_fingers = "open"
right_wrist = [-50, 0]
[poses.b]
from = "a"
right_hand = [0.35, 1.3, 0.45]
[[keys]]
t = 0.0
pose = "a"
[[keys]]
t = 0.3
pose = "b"
[[keys]]
t = 0.9
pose = "b"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    let json = crate::compile::export(&clip, &Skeleton::default());
    let at = json["floats"]["at"].as_array().unwrap();
    assert_eq!(at.len(), clip.shown().len());
    let v = |i: usize| glam::Vec3::new(at[i][0].as_f64().unwrap() as f32, at[i][1].as_f64().unwrap() as f32, -at[i][2].as_f64().unwrap() as f32);
    let hand = |i: usize| clip.shown()[i].position[Bone::RHand as usize];
    // Settled, it hangs its offset from the wrist; while the hand rises it trails behind.
    let last = at.len() - 1;
    assert!((v(last).distance(hand(last)) - glam::Vec3::new(0.15, 0.1, 0.2).length()).abs() < 0.02, "{}", v(last).distance(hand(last)));
    assert!(v(10).y < hand(10).y + 0.1 - 0.01, "the book does not trail the rising hand");
    // A held weapon cannot float.
    let held = text.replace("kind = \"empty\"\n", "");
    let spec: crate::spec::MotionSpec = toml::from_str(&held).unwrap();
    assert!(crate::compile::compile(&spec, &Skeleton::default(), None).is_err());
}

#[test]
fn weight_shifted_onto_a_foot_moves_the_pelvis_over_it_and_leaves_the_feet() {
    let text = r#"
name = "shift"
[poses.even]
stance = { width = 0.36, depth = 0.2, front = "left" }
[poses.left]
from = "even"
weight_on = { foot = "left", share = 0.75 }
[[keys]]
t = 0.0
pose = "even"
[[keys]]
t = 1.0
pose = "left"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let even = crate::pose::resolve(&spec, "even").unwrap();
    let left = crate::pose::resolve(&spec, "left").unwrap();
    // The feet stay; the pelvis goes most of the way toward the left foot (half of k = 0.5).
    assert_eq!(left.feet, even.feet);
    let want = even.feet[0].x * 0.85 * 0.5;
    assert!((left.hips.x - want).abs() < 1e-4, "{} {}", left.hips.x, want);
    assert!(left.hips.x < -0.05);
    // The free (right) hip drops and the shoulders tilt back over the standing leg.
    assert!(left.hips_turn.z > 3.0 && left.chest_turn.z + left.hips_turn.z < -1.0, "{} {}", left.hips_turn, left.chest_turn);
    let bad = text.replace("share = 0.75", "share = 0.3");
    let spec: crate::spec::MotionSpec = toml::from_str(&bad).unwrap();
    assert!(crate::pose::resolve(&spec, "left").is_err());
}

#[test]
fn a_crouch_under_a_leaning_trunk_sits_back_over_the_feet() {
    use crate::pose::sit_back;
    // Upright, the knees over the toes balance it: no shift.
    assert_eq!(sit_back(0.3, 0.0), 0.0);
    // Pitched forward, the pelvis goes back, more the further the trunk leans.
    let (a, b) = (sit_back(0.3, 15.0), sit_back(0.3, 35.0));
    assert!(a > 0.03 && b > a + 0.04 && b < 0.2, "{a} {b}");
    let text = r#"
name = "sit"
[poses.a]
crouch = 0.3
lean = 40
[poses.b]
crouch = 0.3
lean = 40
hips = [0, -0.2, 0]
[[keys]]
t = 0.0
pose = "a"
[[keys]]
t = 1.0
pose = "b"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let sat = crate::pose::resolve(&spec, "a").unwrap();
    // Back is +z in model space; a pelvis written by hand is left where it is.
    assert!(sat.hips.z > 0.05, "{}", sat.hips);
    assert_eq!(crate::pose::resolve(&spec, "b").unwrap().hips.z, 0.0);
}

#[test]
fn legs_thrown_out_in_front_in_the_air_keep_their_knees_up() {
    // Written without knee hints: legs kicked out ahead in the air used to roll the thigh past
    // its range.
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/hammer/jump_smash.toml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("_knee = "));
    let spec: crate::spec::MotionSpec = toml::from_str(&text).unwrap();
    let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
    assert!(!codes(&clip).contains(&"joint_limit"), "{:?}", codes(&clip));
}

#[test]
fn a_hanging_arm_falls_plumb_from_its_shoulder_whatever_the_trunk_does() {
    let text = r#"
name = "hang"
[weapon]
kind = "empty"
[poses.a]
lean = 30
hang = ["left", "right"]
[poses.b]
from = "a"
left_hand = [-0.2, 1.0, 0.3]
[[keys]]
t = 0.0
pose = "a"
[[keys]]
t = 1.0
pose = "b"
"#;
    let spec: crate::spec::MotionSpec = toml::from_str(text).unwrap();
    let a = crate::pose::resolve(&spec, "a").unwrap();
    let (chest, at) = crate::pose::chest_of(&a);
    for (hand, out) in [(a.left_hand, -1.0), (a.right_hand, 1.0)] {
        let shoulder = at + chest * (glam::Vec3::new(0.11 * out, 0.05, 0.03));
        let d = hand - shoulder;
        // Below the shoulder in the world, under a 30 degree lean: only a few centimetres off plumb.
        assert!(d.y < -0.35 && (d.x * d.x + d.z * d.z).sqrt() < 0.08, "{d}");
    }
    // A hand written in a later pose wins over the hang it inherits.
    let b = crate::pose::resolve(&spec, "b").unwrap();
    assert!((b.left_hand.y - 1.0).abs() < 1e-4);
    // A weapon hand cannot hang.
    let held = text.replace("kind = \"empty\"", "kind = \"sword\"");
    let spec: crate::spec::MotionSpec = toml::from_str(&held).unwrap();
    assert!(crate::pose::resolve(&spec, "a").is_err());
}

/// The braced parry study, with `edit` made to its file first.
fn braced(edit: impl Fn(&mut toml::Table)) -> crate::check::Report {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/study/parry_rebound.toml");
    let mut table: toml::Table = std::fs::read_to_string(&path).unwrap().parse().unwrap();
    edit(&mut table);
    let clip = crate::load_table(&path, table, &Skeleton::default(), &[]).unwrap().clip;
    check(&clip, None)
}

fn warned(r: &crate::check::Report) -> Vec<String> {
    r.issues.iter().filter(|i| i.level != "hint").map(|i| format!("{} {}", i.code, i.message)).collect()
}

#[test]
fn a_parry_that_takes_the_blow_and_throws_it_back_is_judged_by_its_rebound() {
    // As written: three stretches measured, the rebound driven by the trunk, nothing warned.
    let good = braced(|_| {});
    assert!(warned(&good).is_empty(), "{:?}", warned(&good));
    let b = &good.brace[0];
    let stretches: Vec<_> = b.stretches.iter().map(|s| (s.from, s.to)).collect();
    assert_eq!(stretches, [("contact", "compress"), ("compress", "rebound"), ("rebound", "recover")]);
    // Pressed down and back, then driven up and forward.
    assert!(b.stretches[0].hips_cm[1] < -3.0 && b.stretches[0].hips_cm[2] < -3.0, "{:?}", b.stretches[0].hips_cm);
    assert!(b.stretches[1].hips_cm[1] > 5.0 && b.stretches[1].hips_cm[2] > 5.0, "{:?}", b.stretches[1].hips_cm);
    assert!(b.rebound_chain.as_ref().unwrap().trunk_share > 0.2);
    // The same rebound thrown with the arms alone: the trunk kept as it was pressed.
    let arms = braced(|t| {
        let poses = t["poses"].as_table_mut().unwrap();
        let compress = poses["compress"].as_table().unwrap().clone();
        let rebound = poses["rebound"].as_table_mut().unwrap();
        for k in ["hips", "hips_turn", "chest_turn", "head_turn"] {
            rebound.insert(k.into(), compress[k].clone());
        }
    });
    assert!(warned(&arms).iter().any(|w| w.starts_with("arms_only the rebound") || w.starts_with("trunk_against the rebound")), "{:?}", warned(&arms));
    // Met and then held: the rebound never comes.
    let held = braced(|t| {
        for k in t["keys"].as_array_mut().unwrap() {
            if k.get("pose").and_then(|p| p.as_str()) == Some("rebound") {
                k.as_table_mut().unwrap().insert("pose".into(), "compress".into());
            }
        }
    });
    assert!(warned(&held).iter().any(|w| w.contains("the rebound")), "{:?}", warned(&held));
}

// ---- What a report covers, and the clip played as the game plays it ------------------------------

fn anime_motion(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../motions/anime/{name}.toml"))
}

#[test]
fn a_report_says_what_it_switched_off_and_why_and_what_one_clip_cannot_show() {
    let skeleton = Skeleton::default();
    let parry = load(&anime_motion("study/parry"), &skeleton, &[]).unwrap().clip;
    let coverage = check(&parry, None).coverage;
    assert_eq!(coverage.kind, "parry");
    let flat = coverage.off.iter().find(|o| o.code == "flat_cut").unwrap_or_else(|| panic!("{coverage:?}"));
    assert_eq!(flat.by, "kind `parry`");
    assert!(flat.why.as_deref().is_some_and(|w| w.contains("parry")), "{flat:?}");
    assert!(coverage.unchecked.iter().any(|u| u.contains("tametsume play")));
    // The motion's own [checks] switch one more off, with its reason written beside it.
    let text = std::fs::read_to_string(anime_motion("study/parry")).unwrap() + "\n[checks]\noff = [\"foot_slide\"]\n[checks.basis]\noff = \"the guard steps back on purpose\"\n";
    // Beside a copy of the idle it names in `then`.
    let dir = std::env::temp_dir().join("tametsume-coverage-test");
    std::fs::create_dir_all(dir.join("study")).unwrap();
    std::fs::create_dir_all(dir.join("attack")).unwrap();
    std::fs::copy(anime_motion("attack/idle"), dir.join("attack/idle.toml")).unwrap();
    let file = dir.join("study/parry_off.toml");
    std::fs::write(&file, text).unwrap();
    let clip = load(&file, &skeleton, &[]).unwrap().clip;
    let coverage = check(&clip, None).coverage;
    let slide = coverage.off.iter().find(|o| o.code == "foot_slide").unwrap_or_else(|| panic!("{coverage:?}"));
    assert_eq!(slide.by, "the motion's [checks]");
    assert_eq!(slide.why.as_deref(), Some("the guard steps back on purpose"));
    // A loop says its ends are compared as the whole clip, not a part of it.
    let idle = load(&anime_motion("attack/idle"), &skeleton, &[]).unwrap().clip;
    assert!(check(&idle, None).coverage.partly.iter().any(|p| p.contains("loop")));
}

#[test]
fn a_loop_played_over_part_of_it_jumps_back_and_the_whole_loop_does_not() {
    let idle = load(&anime_motion("attack/idle"), &Skeleton::default(), &[]).unwrap().clip;
    let mut play = crate::play::Play::new();
    let (whole, issues) = crate::play::judge(&idle, &play).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(whole.wraps.len(), 2, "round twice after the first pass");
    // The game loops only 0.3 to 0.75 s of it, for 2.4 s: each jump back is a seam.
    play.looped = Some([0.3, 0.75]);
    play.seconds = Some(2.4);
    let (part, issues) = crate::play::judge(&idle, &play).unwrap();
    assert_eq!(part.ticks, 145);
    assert!(part.wraps.len() >= 4, "{:?}", part.wraps);
    assert!(part.wraps.iter().all(|w| w.from_frame >= 44 && w.to_frame <= 19), "{:?}", part.wraps);
    let seam = issues.iter().find(|i| i.code == "play_seam").unwrap_or_else(|| panic!("{issues:?}"));
    assert!(seam.message.contains("pelvis"), "{}", seam.message);
    assert_eq!(part.look.len(), 2);
    // A loop outside the clip is refused.
    play.looped = Some([0.3, 9.0]);
    assert!(crate::play::judge(&idle, &play).is_err());
}

#[test]
fn two_versions_of_a_clip_traced_on_one_clock_show_a_limb_going_back() {
    let fresh = || load(&path("slash_a"), &Skeleton::default(), &[]).unwrap().clip;
    let clip = fresh();
    let (same, issues) = crate::play::trace(&clip, &clip, 0.0);
    assert!(issues.is_empty() && same.parts.iter().all(|p| p.most_cm == 0.0), "{same:?}");
    // A stretch of frames played backwards, as a key lost on the way can make it.
    let mut lost = fresh();
    let n = lost.frames.len();
    let (a, b) = (n / 3, n / 3 + 12);
    lost.frames[a..b].reverse();
    lost.drawn.clear();
    let mut first = fresh();
    first.drawn.clear();
    let (traced, issues) = crate::play::trace(&first, &lost, 0.0);
    assert!(issues.iter().any(|i| i.code == "path_reversed" || i.code == "path_off"), "{issues:?} {traced:?}");
    let moved = traced.parts.iter().map(|p| p.most_cm).fold(0.0f32, f32::max);
    assert!(moved > 5.0, "{traced:?}");
}

#[test]
fn a_limb_that_flips_is_sent_to_its_own_hints_and_a_knee_is_tried_at_the_leg() {
    use crate::check::pop_remedy;
    let knee = pop_remedy("right knee", false);
    assert!(knee.contains("`right_knee`") && knee.contains("`right_foot`") && !knee.contains("turn `right_elbow`"), "{knee}");
    let arm = pop_remedy("left elbow", false);
    assert!(arm.contains("`left_elbow`") && arm.contains("`left_hand`") && !arm.contains("knee"), "{arm}");
    assert!(pop_remedy("right hip", true).contains("`right_knee` there"));
    assert!(pop_remedy("right shoulder", true).contains("`right_elbow` there"));
    // A knee warning: the tries go to the knee, foot and hips of that leg, never an elbow; the
    // one that clears it on the copy is the hint.
    let text = std::fs::read_to_string(path("slash_a")).unwrap();
    let table: toml::Table = text.parse().unwrap();
    let spec: crate::spec::MotionSpec = table.clone().try_into().unwrap();
    let middle = &spec.keys[spec.keys.len() / 2];
    let issue = crate::check::Issue { level: "warning", code: "limb_pop", t: middle.t, message: format!("the right knee jumps 22 degrees in one frame while moving 2 around it (3 such frames); the limb flipped to another solution: {knee}") };
    let tried = std::cell::RefCell::new(Vec::<String>::new());
    let base = table.clone();
    let judge = |copy: toml::Table, _: bool| -> Option<crate::repair::Judged> {
        let poses = |t: &toml::Table| t.get("poses").cloned();
        let mut changed: Vec<String> = Vec::new();
        if let (Some(toml::Value::Table(a)), Some(toml::Value::Table(b))) = (poses(&copy), poses(&base)) {
            for (name, p) in &a {
                for (k, v) in p.as_table().into_iter().flatten() {
                    if b.get(name).and_then(|q| q.get(k.as_str())) != Some(v) {
                        changed.push(k.clone());
                    }
                }
            }
        }
        tried.borrow_mut().extend(changed.iter().cloned());
        // Only aiming the right knee cures it.
        let cured = changed.iter().any(|c| c == "right_knee");
        Some([("limb_pop", if cured { 0 } else { 1 })].into())
    };
    let found = crate::repair::repair(&table, &[issue], 4, judge);
    assert!(found.iter().any(|(_, e)| e.section.starts_with("poses.") && e.set.iter().any(|(f, _)| f == "right_knee") && e.clears == "limb_pop"), "{found:?}");
    let hints: Vec<crate::check::Issue> = found.into_iter().map(|(i, _)| i).collect();
    let tried = tried.into_inner();
    assert!(!tried.iter().any(|f| f.contains("elbow")), "{tried:?}");
    assert!(tried.iter().any(|f| f == "right_knee"), "{tried:?}");
    let hint = hints.iter().find(|h| h.code == "try").unwrap_or_else(|| panic!("{tried:?}"));
    assert!(hint.message.contains("clears `limb_pop`") && hint.message.contains("`right_knee = "), "{}", hint.message);
}

#[test]
fn fix_writes_the_tested_fix_into_the_file_and_the_warning_goes() {
    // slash_b holds its blade where no arm can at the hit; the tool's tested fix turns it.
    let dir = std::env::temp_dir().join(format!("tametsume_fix_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let motions = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../motions/katana");
    for f in ["slash_a.toml", "slash_b.toml"] {
        std::fs::copy(motions.join(f), dir.join(f)).unwrap();
    }
    let path = dir.join("slash_b.toml");
    // The hit's and the follow's blades as they were before the tool's fix was written into the shipped file.
    let shipped = std::fs::read_to_string(&path).unwrap();
    assert!(shipped.contains("blade = [-0.74, 0.5, 0.46]") && shipped.contains("blade = [0.19, 0.85, 0.46]"));
    std::fs::write(&path, shipped.replace("blade = [-0.74, 0.5, 0.46]", "blade = [-0.2, 0.5, 0.85]").replace("blade = [0.19, 0.85, 0.46]", "blade = [0.3, 0.85, 0.4]")).unwrap();
    let before = std::fs::read_to_string(&path).unwrap();
    let skeleton = Skeleton::default();
    let warnings = |r: &serde_json::Value| r["issues"].as_array().unwrap().iter().filter(|i| i["level"] == "warning").count();
    let first = crate::build(&path, &dir, &skeleton, &[]).unwrap();
    let (last, applied) = crate::fixing(&path, crate::FIX_ROUNDS, || crate::build(&path, &dir, &skeleton, &[])).unwrap();
    assert!(!applied.is_empty(), "nothing applied: {}", first.report["fixes"]);
    assert!(warnings(&last.report) < warnings(&first.report), "{} -> {}", warnings(&first.report), warnings(&last.report));
    let after = std::fs::read_to_string(&path).unwrap();
    // Only the lines of the fixes changed.
    let changed = before.lines().zip(after.lines()).filter(|(a, b)| a != b).count() + before.lines().count().abs_diff(after.lines().count());
    assert!(changed <= applied.len() * 2, "{changed} lines changed for {applied:?}");
    let brief = crate::brief(&last.report, &dir.join("slash_b.report.json"));
    assert!(brief.to_string().len() * 2 < last.report.to_string().len());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every issue code the tool can raise is in the guide, with what to change: the guide is the one
/// place an agent learns what a code means.
#[test]
fn every_issue_code_is_in_the_guide() {
    let guide = include_str!("../../../AGENTS.md");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut missing = Vec::new();
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "rs") || path.file_name().is_some_and(|n| n.to_string_lossy().contains("tests")) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap();
        // `issue("warning", "code"` and `code: "code"`.
        let mut codes = Vec::new();
        for level in ["error", "warning", "hint"] {
            let lead = format!("issue(\"{level}\", \"");
            codes.extend(text.match_indices(&lead).filter_map(|(at, _)| text[at + lead.len()..].split('"').next().map(String::from)));
        }
        codes.extend(text.match_indices("code: \"").filter_map(|(at, _)| text[at + 7..].split('"').next().map(String::from)));
        for code in codes {
            let real = !code.is_empty() && code.chars().all(|c| c.is_ascii_lowercase() || c == '_') && code != "test";
            if real && !guide.contains(&format!("`{code}`")) {
                missing.push(format!("{code} ({})", path.file_name().unwrap().to_string_lossy()));
            }
        }
    }
    missing.sort();
    missing.dedup();
    assert!(missing.is_empty(), "issue codes the guide does not explain: {missing:?}");
}

/// A motion and the clip.json it writes are judged alike: the file keeps what the judge needs
/// (the kind and its profile, which part lands each blow, the frames in the air), and both reach
/// the verdict through `settle`. Checks the compiler alone can make (an aim, a blade it had to
/// turn) are left out.
#[test]
fn a_clip_json_is_judged_as_its_motion() {
    let skeleton = Skeleton::default();
    let compile_only = ["blade_adjusted", "left_hand_adjusted", "missed_target", "aim_strain"];
    for name in ["anime/attack/back_kick", "anime/study/kick", "anime/study/parry", "anime/air/cartwheel", "anime/study/punch"] {
        let path = PathBuf::from(format!("{}/../../motions/{name}.toml", env!("CARGO_MANIFEST_DIR")));
        let loaded = load(&path, &skeleton, &[]).unwrap();
        let verdict = |clip: &crate::compile::Clip| {
            let mut issues = check(clip, None).issues;
            crate::settle(clip, &mut issues);
            let mut codes: Vec<_> = issues.iter().filter(|i| i.level != "hint" && !compile_only.contains(&i.code)).map(|i| (i.level, i.code)).collect();
            codes.sort();
            codes.dedup();
            codes
        };
        let text = crate::compile::export(&loaded.clip, &skeleton).to_string();
        let read = crate::measure::import(&text, &skeleton, None).unwrap();
        assert_eq!(read.strikes, loaded.clip.strikes, "{name}: strikes");
        assert_eq!(verdict(&read), verdict(&loaded.clip), "{name}");
    }
}


/// A clip written back as keys (`tametsume keys`) and compiled again follows the clip: the
/// hands and feet stay within a few centimetres all through, with far fewer keys than frames.
#[test]
fn a_clip_written_as_keys_compiles_back_to_itself() {
    let skeleton = Skeleton::default();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/attack/idle.toml");
    let clip = crate::load(&root, &skeleton, &[]).unwrap().clip;
    let text = crate::keys::write(&clip, crate::keys::Spacing::Within(0.02), "idle", &Default::default()).unwrap();
    let keys = text.matches("[[keys]]").count();
    assert!(keys * 3 < clip.frames.len(), "{keys} keys for {} frames", clip.frames.len());
    let table: toml::Table = toml::from_str(&text).unwrap();
    let again = crate::load_table(&root, table, &skeleton, &[]).unwrap().clip;
    assert_eq!(again.frames.len(), clip.frames.len());
    let mut worst = 0.0f32;
    for (a, b) in clip.frames.iter().zip(&again.frames) {
        for part in [Bone::LHand, Bone::RHand, Bone::LFoot, Bone::RFoot, Bone::Hips] {
            worst = worst.max(a.position[part as usize].distance(b.position[part as usize]));
        }
    }
    assert!(worst < 0.04, "a part strays {:.1} cm from the clip", worst * 100.0);
}

/// A sword clip written as keys holds the sword again and fits another body: the draft says
/// what the weapon is, how each key holds it and how tall the body it was taken from stands, so
/// the hand on the haft turns as it did and the limbs land where they were on a smaller body.
#[test]
fn keys_carry_the_weapon_and_the_body_they_were_taken_from() {
    let small = Skeleton::default();
    let large = Skeleton::load(&std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/bodies/male.skel.json")).unwrap()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/katana/slash_a.toml");
    for skeleton in [&small, &large] {
        let clip = crate::load(&root, skeleton, &[]).unwrap().clip;
        let text = crate::keys::write(&clip, crate::keys::Spacing::Within(0.02), "katana_cut", &Default::default()).unwrap();
        assert!(text.contains("authored_hips") && text.contains("kind = \"sword\"") && text.contains("blade = "), "{text}");
        let table: toml::Table = toml::from_str(&text).unwrap();
        let again = crate::load_table(&root, table, skeleton, &[]).unwrap().clip;
        let n = clip.frames.len().min(again.frames.len());
        let (mut turn, mut off) = (0.0f32, 0.0f32);
        for (a, b) in clip.frames[..n].iter().zip(&again.frames[..n]) {
            let r = Bone::RHand as usize;
            turn += a.rotation[r].angle_between(b.rotation[r]).to_degrees() / n as f32;
            for part in [Bone::LHand, Bone::RHand, Bone::LFoot, Bone::RFoot] {
                off = off.max(a.position[part as usize].distance(b.position[part as usize]));
            }
        }
        assert!(turn < 10.0, "the sword hand turns {turn:.0} degrees off the clip on average");
        assert!(off < 0.06, "a hand or foot strays {:.1} cm", off * 100.0);
    }
}

/// A clip.json from a game's own exporter may write `check` once and leave it, and say nothing
/// of the mount but `grip`: the blade is then the one the hand carries, so a draft written from
/// it holds the sword as the game showed it.
#[test]
fn an_imported_blade_follows_the_hand_where_the_file_gives_the_grip() {
    let skeleton = Skeleton::default();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/katana/slash_a.toml");
    let clip = crate::load(&root, &skeleton, &[]).unwrap().clip;
    let mut json = crate::compile::export(&clip, &skeleton);
    let first = json["check"][0].clone();
    for c in json["check"].as_array_mut().unwrap() {
        *c = first.clone();
    }
    let weapon = json["weapon"].as_object_mut().unwrap();
    for field in ["tilt", "lean", "gap"] {
        weapon.remove(field);
    }
    let back = crate::measure::import(&json.to_string(), &skeleton, None).unwrap();
    let worst = clip.frames.iter().zip(&back.frames)
        .map(|(a, b)| (a.tip - a.grip).normalize().angle_between((b.tip - b.grip).normalize()).to_degrees())
        .fold(0.0f32, f32::max);
    assert!(worst < 3.0, "the blade read back is {worst:.0} degrees off the one the hand holds");
    for (what, i) in [("tilt", 0), ("lean", 1)] {
        assert!((back.mount[i] - clip.mount[i]).abs() < 1.0, "{what} {} read back as {}", clip.mount[i], back.mount[i]);
    }
}

/// A blow thrown with the free hand is timed and shared on that arm, not on the weapon the
/// body carries along: the straight punch's left fist runs off the chest, and the hips lead it.
#[test]
fn a_free_hand_blow_is_measured_on_its_own_arm() {
    let skeleton = Skeleton::default();
    let path = PathBuf::from(format!("{}/../../motions/anime/study/punch.toml", env!("CARGO_MANIFEST_DIR")));
    let clip = load(&path, &skeleton, &[]).unwrap().clip;
    let chain = crate::check::chain(&clip);
    let c = &chain[0];
    assert!(c.trunk_share > 0.1 && c.trunk_share < 1.0, "trunk share {}", c.trunk_share);
    assert!(c.peak_ms[0] < c.peak_ms[2], "hips {} before the arm {}", c.peak_ms[0], c.peak_ms[2]);
}

/// The blow `tametsume keys --strike` finds in a punch lands where the punch was written to
/// land, and the gathered pose it holds comes before it.
#[test]
fn keys_find_the_blow_where_it_lands() {
    let skeleton = Skeleton::default();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/study/punch.toml");
    let clip = crate::load(&path, &skeleton, &[]).unwrap().clip;
    let hit = clip.hits[0];
    let found = crate::keys::blows(&clip.frames, Bone::LHand, 1);
    let fps = crate::compile::FPS as f32;
    let [b] = found[..] else { panic!("{found:?}") };
    assert!((b.land as f32 / fps - hit).abs() < 0.07, "lands at {} s, written at {hit} s", b.land as f32 / fps);
    assert!(b.gather < b.land, "{b:?}");
    let draft = crate::keys::Draft { strike: Some("left_hand".into()), blows: 1, hold: 0.1, range: None };
    let text = crate::keys::write(&clip, crate::keys::Spacing::Within(0.03), "punch", &draft).unwrap();
    assert_eq!(text.matches("hit = true").count(), 1);
    assert_eq!(text.matches("hold = 0.100").count(), 1);
    let table: toml::Table = toml::from_str(&text).unwrap();
    crate::load_table(&path, table, &skeleton, &[]).unwrap();
}

/// The cartoon filter pushes every change of pose visibly further (the head swings at least
/// 5 cm off its plain path somewhere), leaves each hit where it was, and backs off where the
/// body cannot follow: no warning that the plain motion did not have is added at full strength.
#[test]
fn cartoon_pushes_the_motion_further_and_backs_off_where_the_body_cannot_follow() {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/anime/attack/combo_1.toml");
    let plain = load(&file, &Skeleton::default(), &set("cartoon", 0.0)).unwrap();
    let pushed = load(&file, &Skeleton::default(), &set("cartoon", 1.0)).unwrap();
    let head = crate::skeleton::Bone::Head as usize;
    let most = plain.clip.frames.iter().zip(&pushed.clip.frames).map(|(a, b)| a.position[head].distance(b.position[head])).fold(0.0, f32::max);
    assert!(most > 0.05, "the head moves {most} m off its plain path at most");
    for h in plain.clip.hits.iter().map(|t| (t * crate::compile::FPS as f32).round() as usize) {
        let (a, b) = (&plain.clip.frames[h], &pushed.clip.frames[h]);
        assert!(a.tip.distance(b.tip) < 0.02, "the tip at the hit moved {} m", a.tip.distance(b.tip));
    }
    let warned = |l: &crate::Loaded| -> std::collections::BTreeSet<String> {
        check(&l.clip, l.previous.as_ref()).issues.iter().filter(|i| i.level != "hint").map(|i| i.code.to_string()).collect()
    };
    let (before, after) = (warned(&plain), warned(&pushed));
    assert!(after.is_subset(&before), "new warnings {:?}", after.difference(&before).collect::<Vec<_>>());
}

/// A pose held still and then thrown somewhere creeps back against the throw as it is held
/// under `cartoon`, most just before it goes (溜め), while the plain hold stands still.
#[test]
fn cartoon_gathers_a_held_pose_back_against_the_burst_that_ends_it() {
    let motion = r#"
name = "held"
kind = "katana_cut"
[poses.guard]
right_hand = [0.25, 1.1, 0.25]
blade = "up"
[poses.thrust]
right_hand = [0.2, 0.95, 0.6]
blade = "forward"
[[keys]]
t = 0.0
pose = "guard"
[[keys]]
t = 0.4
pose = "guard"
[[keys]]
t = 0.45
pose = "thrust"
hit = true
[[keys]]
t = 0.75
pose = "thrust"
"#;
    let dir = std::env::temp_dir().join(format!("tametsume-held-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("held.toml");
    std::fs::write(&file, motion).unwrap();
    let hand = crate::skeleton::Bone::RHand as usize;
    let forward = |c: f32, f: usize| -load(&file, &Skeleton::default(), &set("cartoon", c)).unwrap().clip.frames[f].position[hand].z;
    let (plain, gathered) = ((forward(0.0, 8), forward(0.0, 22)), (forward(1.0, 8), forward(1.0, 22)));
    let _ = std::fs::remove_dir_all(&dir);
    // Early in the hold the two barely differ; just before the thrust the hand is drawn back.
    assert!((gathered.0 - plain.0).abs() < 0.02, "early in the hold {gathered:?} against {plain:?}");
    assert!(gathered.1 < plain.1 - 0.02, "the hold does not draw the hand back before the thrust: {gathered:?} against {plain:?}");
}

#[test]
fn a_hit_that_neither_leans_nor_sinks_reads_small_and_says_so() {
    // slash_a as it was before its hit was pushed: on the game's character it moved a few joints.
    let dir = std::env::temp_dir().join(format!("tametsume_small_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let motions = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../motions/katana");
    let shipped = std::fs::read_to_string(motions.join("slash_a.toml")).unwrap();
    let old = shipped
        .replace("hips = [-0.02, -0.24, 0.19]", "hips = [-0.02, -0.17, 0.14]")
        .replace("hips_turn = [-4, 14, 0]", "hips_turn = [-4, 10, 0]")
        .replace("chest_turn = [-14, 16, 0]", "chest_turn = [-14, 14, 0]")
        .replace("left_foot = [-0.17, 0.101, 0.50]", "left_foot = [-0.16, 0.101, 0.40]")
        .replace("right_hand = [0.02, 0.86, 0.57]", "right_hand = [0.02, 0.92, 0.52]");
    assert_ne!(old, shipped);
    let skeleton = Skeleton::default();
    let small = |text: &str, name: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let built = crate::build(&path, &dir, &skeleton, &[]).unwrap();
        built.report["issues"].as_array().unwrap().iter().any(|i| i["code"] == "small_hit")
    };
    assert!(small(&old, "old.toml"));
    assert!(!small(&shipped, "slash_a.toml"));
    // A sink tested on a copy is offered beside it.
    let path = dir.join("old.toml");
    std::fs::write(&path, &old).unwrap();
    let built = crate::build(&path, &dir, &skeleton, &[]).unwrap();
    let tried = built.report["issues"].as_array().unwrap().iter().any(|i| i["code"] == "try" && i["message"].as_str().unwrap().contains("clears `small_hit`") && i["message"].as_str().unwrap().contains("hips = "));
    assert!(tried, "{}", built.report["issues"]);
    let _ = std::fs::remove_dir_all(&dir);
}
