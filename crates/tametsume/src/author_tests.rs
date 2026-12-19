//! Tests for authoring and solving: the grip, arm continuity, knees, body-relative hands, leads
//! and weapon arcs.

use crate::pose::{Pose, model};
use crate::skeleton::Skeleton;
use crate::spec::MotionSpec;

fn spec(text: &str) -> MotionSpec {
    toml::from_str(text).unwrap()
}

fn solve_one(pose: Pose) -> crate::solve::Solved {
    crate::solve::solve(&Skeleton::default(), &[pose], &crate::spec::Weapon::default(), None, &[], None).remove(0)
}

#[test]
fn grip_sets_the_angle_the_blade_leaves_the_fist() {
    let text = std::fs::read_to_string(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../motions/katana/slash_a.toml")).unwrap();
    let median = |grip: Option<f32>| {
        let mut spec: MotionSpec = toml::from_str(&text).unwrap();
        for pose in spec.poses.values_mut() {
            pose.grip = pose.grip.or(grip);
        }
        let clip = crate::compile::compile(&spec, &Skeleton::default(), None).unwrap();
        let mut angles: Vec<f32> = clip.frames.iter().filter_map(crate::measure::grip).map(|g| g.0).collect();
        angles.sort_by(f32::total_cmp);
        angles[angles.len() / 2]
    };
    let (closed, open) = (median(Some(55.0)), median(Some(105.0)));
    assert!(open > closed + 15.0, "grip = 55 holds {closed}, grip = 105 {open}");
}

#[test]
fn an_elbow_turning_past_the_back_does_not_jump_round() {
    // A hand carried in a circle in front of the chest, with an elbow hint that turns with it all
    // the way round: the elbow follows through every direction, so nowhere may it jump.
    let poses: Vec<Pose> = (0..=72)
        .map(|i| {
            let a = (i as f32 * 5.0).to_radians();
            let mut pose = Pose::default();
            pose.right_hand = model([0.1 + 0.12 * a.cos(), 1.15 + 0.12 * a.sin(), 0.38]);
            pose.right_elbow = model([a.cos(), a.sin(), -0.3]).normalize();
            pose.blade = model([0.0, 1.0, 0.3]).normalize();
            pose
        })
        .collect();
    let solved = crate::solve::solve(&Skeleton::default(), &poses, &crate::spec::Weapon::default(), None, &[], None);
    let elbow = |s: &crate::solve::Solved| s.position[crate::skeleton::Bone::RLowerArm as usize];
    let worst = solved.windows(2).map(|w| elbow(&w[0]).distance(elbow(&w[1]))).fold(0.0, f32::max);
    assert!(worst < 0.06, "the elbow jumps {worst} m in one frame");
}

#[test]
fn a_knee_hint_aims_the_knee() {
    let mut pose = Pose::default();
    pose.hips = model([0.0, -0.3, 0.2]);
    pose.feet = [model([-0.15, 0.101, 0.6]), model([0.15, 0.101, -0.35])];
    let knee = |pose: Pose| {
        let s = solve_one(pose);
        let at = |b: crate::skeleton::Bone| s.position[b as usize];
        use crate::skeleton::Bone::*;
        (at(RLowerLeg) - (at(RUpperLeg) + at(RFoot)) * 0.5).normalize()
    };
    let free = knee(pose);
    let wanted = model([-0.6, -0.2, 0.75]).normalize();
    pose.knees[1] = wanted;
    let aimed = knee(pose);
    assert!(aimed.angle_between(wanted) < free.angle_between(wanted) - 0.3, "free {free}, aimed {aimed}");
    assert!(aimed.angle_between(wanted).to_degrees() < 30.0, "{aimed}");
}

const TWO_KEYS: &str = r#"
name = "t"
[poses.a]
right_hand = [0.3, 1.1, 0.35]
blade = [0.0, 0.3, 1.0]
right_elbow = [0.8, -0.6, -0.2]
arms = "chest"
[poses.b]
from = "a"
hips = [0.0, -0.3, 0.0]
hips_turn = [60, 0, 0]
chest_turn = [30, 0, 0]
[[keys]]
t = 0.0
pose = "a"
[[keys]]
t = 0.5
pose = "b"
"#;

#[test]
fn hands_written_from_the_chest_go_where_the_trunk_takes_them() {
    let s = spec(TWO_KEYS);
    let (a, b) = (crate::pose::resolve(&s, "a").unwrap(), crate::pose::resolve(&s, "b").unwrap());
    // Seen from the chest, both are the same hand; over the floor, turned and lowered.
    assert!(crate::pose::to_chest(&a, a.right_hand).distance(crate::pose::to_chest(&b, b.right_hand)) < 1e-4);
    assert!(b.right_hand.y < a.right_hand.y - 0.2, "{} {}", a.right_hand, b.right_hand);
    // Turned 90 degrees right, "in front of the chest" is to the character's right.
    assert!(b.right_hand.x > 0.3, "{}", b.right_hand);
    assert!(b.blade.x > 0.8, "{}", b.blade);
    // Without it the hand stays where it was over the floor.
    let floor = spec(&TWO_KEYS.replace("arms = \"chest\"\n", ""));
    assert_eq!(crate::pose::resolve(&floor, "b").unwrap().right_hand, model([0.3, 1.1, 0.35]));
}

#[test]
fn the_report_gives_each_keys_chest_yaw_and_hands_from_the_chest() {
    let s = spec(TWO_KEYS);
    let clip = crate::compile::compile(&s, &Skeleton::default(), None).unwrap();
    let keys = crate::compile::key_report(&clip);
    let yaw = keys[1]["chest_yaw_deg"].as_f64().unwrap();
    assert!((yaw - 90.0).abs() < 3.0, "{yaw}");
    let hand = &keys[1]["right_hand_from_chest"];
    assert!((hand[0].as_f64().unwrap() - 0.3).abs() < 0.04 && (hand[2].as_f64().unwrap() - 0.35).abs() < 0.04, "{hand}");
}

#[test]
fn keys_a_frame_apart_are_played_as_written() {
    // A copy of capture keys every frame; the leads must not shift what it already holds.
    let mut text = String::from("name = \"dense\"\n");
    let mut keys = String::new();
    for f in 0..=20 {
        let yaw = 3.0 * f as f32;
        text += &format!("[poses.f{f}]\nhips_turn = [{yaw}, 0, 0]\nchest_turn = [{}, 0, 0]\n", yaw * 0.8);
        keys += &format!("[[keys]]\nt = {}\npose = \"f{f}\"\nease = \"linear\"\n", f as f32 / 60.0);
    }
    let s = spec(&(text + &keys));
    let clip = crate::compile::compile(&s, &Skeleton::default(), None).unwrap();
    for (f, pose) in clip.poses.iter().enumerate().skip(1).take(18) {
        assert!((pose.chest_turn.x - 2.4 * f as f32).abs() < 0.3, "frame {f}: {}", pose.chest_turn.x);
        assert!((pose.hips_turn.x - 3.0 * f as f32).abs() < 0.3, "frame {f}: {}", pose.hips_turn.x);
    }
}

#[test]
fn leads_can_be_turned_off() {
    let text = TWO_KEYS.replace("name = \"t\"", "name = \"t\"\n[feel]\nleads = false");
    let s = spec(&text);
    let keys = crate::timeline::keys(&s).unwrap();
    let at = crate::timeline::sample(&keys, &s, 0.25, None);
    // Without leads the hips are where the eased keys put them, no further.
    let on = spec(TWO_KEYS);
    let led = crate::timeline::sample(&crate::timeline::keys(&on).unwrap(), &on, 0.25, None);
    assert!((at.hips_turn.x - 30.0).abs() < 0.5, "{}", at.hips_turn.x);
    assert!(led.hips_turn.x > at.hips_turn.x + 3.0, "{} {}", led.hips_turn.x, at.hips_turn.x);
}

const SWING: &str = r#"
name = "swing"
[poses.a]
right_hand = [0.45, 1.1, 0.1]
blade = [1.0, 0.0, -0.2]
[poses.b]
right_hand = [-0.3, 1.1, 0.1]
blade = [-1.0, 0.0, -0.1]
[[keys]]
t = 0.0
pose = "a"
[[keys]]
t = 0.4
pose = "b"
"#;

fn middle(text: &str) -> Pose {
    let s = spec(text);
    crate::timeline::sample(&crate::timeline::keys(&s).unwrap(), &s, 0.2, None)
}

#[test]
fn arc_chooses_the_way_round_and_via_widens_the_swing() {
    // Right to left with the blade nearly reversed: the short way here passes behind.
    let short = middle(SWING);
    assert!(short.blade.z > 0.8, "{}", short.blade);
    // In front of the body instead, which here is the long way round.
    let front = middle(&SWING.replace("pose = \"b\"\n", "pose = \"b\"\narc = \"front\"\n"));
    assert!(-front.blade.z > 0.8, "{}", front.blade);
    let long = middle(&SWING.replace("pose = \"b\"\n", "pose = \"b\"\narc = \"long\"\n"));
    assert!(long.blade.distance(front.blade) < 0.05, "{} {}", long.blade, front.blade);
    let back = middle(&SWING.replace("pose = \"b\"\n", "pose = \"b\"\narc = \"back\"\n"));
    assert!(back.blade.distance(short.blade) < 0.05, "{}", back.blade);
    // Half way there, the hand is on the point written.
    let via = middle(&SWING.replace("pose = \"b\"\n", "pose = \"b\"\nvia = [0.1, 1.1, 0.6]\n"));
    assert!(via.right_hand.distance(model([0.1, 1.1, 0.6])) < 0.02, "{}", via.right_hand);
}

#[test]
fn each_blow_comes_with_questions_to_answer_by_eye() {
    let dir = std::env::temp_dir().join(format!("tametsume-review-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("swing.toml");
    std::fs::write(&file, SWING.replace("t = 0.4\npose = \"b\"\n", "t = 0.4\npose = \"b\"\nhit = true\n")).unwrap();
    let built = crate::build_with(&file, &dir, &Skeleton::default(), &[], true).unwrap();
    let review = &built.report["review"];
    assert!(std::path::Path::new(review["image"].as_str().unwrap()).exists());
    let blow = &review["blows"][0];
    assert_eq!(blow["hit"], 1);
    assert_eq!(blow["ask"].as_array().map(|a| a.len()), Some(4));
    // Each question that has a number to set beside it carries it.
    assert!(blow["ask"][1]["measured"]["lean_deg"].as_array().is_some_and(|a| a.len() == 2));
    // The brief an agent reads each round points at the picture and keeps the questions.
    let brief = crate::brief(&built.report, &dir.join("swing.report.json"));
    assert_eq!(brief["files"]["review"], review["image"]);
    assert_eq!(brief["review"]["blows"][0]["ask"].as_array().map(|a| a.len()), Some(4));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_check_build_writes_only_the_clip() {
    let dir = std::env::temp_dir().join(format!("tametsume-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("swing.toml");
    std::fs::write(&file, SWING).unwrap();
    let built = crate::build_with(&file, &dir, &Skeleton::default(), &[], false).unwrap();
    assert!(dir.join("swing.clip.json").exists());
    assert!(!dir.join("swing.sheet.png").exists() && !dir.join("swing.vrma").exists());
    assert!(built.report["keys"].as_array().is_some_and(|k| k.len() == 2));
    let _ = std::fs::remove_dir_all(&dir);
}
