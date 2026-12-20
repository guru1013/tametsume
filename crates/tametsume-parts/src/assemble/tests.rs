use super::*;
use crate::assemble::check;
use crate::assemble::pose::{Clip, forward, skin_mesh};
use body::{COUNT, NAMES};
use std::sync::OnceLock;

pub struct Fixture {
    pub loaded: vrm::Loaded,
}

fn head_file() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../tametsume-character/characters/kaede.toml")
}

fn spec(body: &str) -> Spec {
    Spec { name: format!("test_{body}"), head: head_file(), body: body.into(), parts: Vec::new(), height: None }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("tametsume-parts-assemble-tests").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The rig written to a file and read back, which is what every check looks at.
fn through_file(rig: &Rig, name: &str) -> vrm::Loaded {
    let path = scratch(name).join("model.vrm");
    std::fs::write(&path, vrm::write(rig).unwrap()).unwrap();
    vrm::read(&path).unwrap()
}

fn fixture() -> &'static Fixture {
    static CELL: OnceLock<Fixture> = OnceLock::new();
    CELL.get_or_init(|| {
        let rig = build_rig(&spec("standard")).unwrap();
        let loaded = through_file(&rig, "standard");
        Fixture { loaded }
    })
}

/// The issues that fail a build: advice such as the crotch's height does not.
fn errors(issues: &[crate::Issue]) -> Vec<String> {
    issues.iter().filter(|i| i.level == "error").map(|i| format!("{}: {}", i.code, i.message)).collect()
}

fn codes(issues: &[crate::Issue]) -> Vec<&'static str> {
    issues.iter().map(|i| i.code).collect()
}

/// A clip with the given turns (bone, global rotation) on every frame of `frames`, the wrist
/// the tool would report computed from the file itself.
fn clip_of(l: &vrm::Loaded, frames: &[&[(usize, Quat)]]) -> Clip {
    let rest = l.rest().unwrap();
    let rotations: Vec<[Quat; COUNT]> = frames
        .iter()
        .map(|turns| {
            let mut row = [Quat::IDENTITY; COUNT];
            for &(bone, q) in *turns {
                row[bone] = q;
            }
            row
        })
        .collect();
    let mut clip = Clip { name: "test".into(), fps: 60.0, hits: vec![], stops: vec![], pushes: vec![], shakes: vec![], hips: vec![Vec3::ZERO; rotations.len()], rotations, check: vec![], grip: None, edge: vec![], held: None, lengths: vec![] };
    clip.check = (0..clip.rotations.len())
        .map(|f| {
            let p = forward(&rest, &clip, f).position[body::R_HAND];
            [p.x, p.y, p.z, 0.0, 0.0, -1.0]
        })
        .collect();
    clip
}

/// Every bone of the left arm, turned together about its own axis.
fn left_arm(q: Quat) -> Vec<(usize, Quat)> {
    let mut turns = vec![(body::L_UPPER_ARM, q), (body::L_LOWER_ARM, q), (body::L_HAND, q)];
    turns.extend((0..15).map(|i| (body::BODY + i, q)));
    turns
}

// ---- What is in the file ---------------------------------------------------------------------

#[test]
fn the_written_file_passes_every_check_at_rest() {
    let f = fixture();
    assert_eq!(errors(&check::at_rest(&f.loaded)), Vec::<String>::new());
    assert!(f.loaded.is_vrm0);
    assert!(f.loaded.bone_node.iter().all(Option::is_some));
    // The motion tool reads this file by the VRM bone map: every one of its 52 names is there.
    assert_eq!(f.loaded.humanoid.len(), COUNT);
}

#[test]
fn the_head_is_the_size_of_the_preset_and_sits_on_the_neck() {
    let f = fixture();
    // The body written is the one parts are fitted on: on a cage, the cage's own preset.
    let preset = crate::Wearer::new("standard").unwrap().preset;
    let head = f.loaded.mesh("head").unwrap();
    let (low, high) = head.positions.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
    let head_m = preset.height / preset.heads;
    assert!((high - low - head_m).abs() < 0.004, "{} against {head_m}", high - low);
    assert!((low - (preset.height - head_m)).abs() < 0.002, "chin at {low}");
    // The body's own neck and the head's meet: the body reaches above the chin.
    let body = f.loaded.mesh("body").unwrap();
    assert!(body.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max) > low + 0.03);
}

#[test]
fn a_missing_bone_is_found_by_name() {
    let mut l = fixture().loaded.clone();
    l.bone_node[body::CHEST] = None;
    let issues = check::bones(&l);
    assert_eq!(codes(&issues), ["missing_bone"]);
    assert!(issues[0].message.contains("J_Bip_C_Chest"), "{}", issues[0].message);
    // Without it the motion tool says the same thing.
    assert!(l.rest().is_none());
}

#[test]
fn a_bone_under_the_wrong_parent_is_found() {
    let mut l = fixture().loaded.clone();
    let (chest, hips) = (l.bone_node[body::CHEST].unwrap(), l.bone_node[body::HIPS].unwrap());
    l.nodes[chest].parent = Some(hips);
    let issues = check::bones(&l);
    assert!(issues.iter().any(|i| i.message.contains("wrong parent") && i.message.contains("J_Bip_C_Chest")));
}

#[test]
fn a_bone_the_humanoid_does_not_name_is_found() {
    let mut l = fixture().loaded.clone();
    l.humanoid.retain(|(name, _)| name != "leftIndexDistal");
    assert!(check::bones(&l).iter().any(|i| i.message.contains("leftIndexDistal")));
    let mut l = fixture().loaded.clone();
    l.is_vrm0 = false;
    assert!(!check::bones(&l).is_empty());
}

#[test]
fn a_rest_pose_that_is_not_a_t_pose_is_found() {
    let l = &fixture().loaded;
    // Sides swapped: the right hand is toward -X.
    let mut swapped = l.clone();
    let (a, b) = (swapped.bone_node[body::L_HAND].unwrap(), swapped.bone_node[body::R_HAND].unwrap());
    let wa = swapped.nodes[a].world;
    swapped.nodes[a].world = swapped.nodes[b].world;
    swapped.nodes[b].world = wa;
    assert!(check::rest_pose(&swapped).iter().any(|i| i.message.contains("toward +X")));
    // An arm hanging down.
    let mut hanging = l.clone();
    let hand = hanging.bone_node[body::L_HAND].unwrap();
    hanging.nodes[hand].world.y -= 0.5;
    assert!(check::rest_pose(&hanging).iter().any(|i| i.message.contains("left arm is not held out level")));
    // A model that faces +Z.
    let mut backwards = l.clone();
    for bone in [body::L_TOE, body::R_TOE] {
        let n = backwards.bone_node[bone].unwrap();
        backwards.nodes[n].world.z += 0.4;
    }
    assert!(check::rest_pose(&backwards).iter().any(|i| i.message.contains("toes")));
    // Standing in the air.
    let mut floating = l.clone();
    for m in &mut floating.meshes {
        m.positions.iter_mut().for_each(|p| p.y += 0.2);
    }
    assert!(check::rest_pose(&floating).iter().any(|i| i.message.contains("feet must stand")));
}

// ---- Weights ----------------------------------------------------------------------------------

#[test]
fn every_vertex_of_every_mesh_is_skinned_with_weights_that_sum_to_one() {
    let f = fixture();
    assert!(check::weights(&f.loaded).is_empty());
    for mesh in &f.loaded.meshes {
        assert!(mesh.skinned, "{}", mesh.name);
        for w in &mesh.weights {
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-3);
        }
    }
    // Smooth: plenty of body vertices share two or more bones.
    let body = f.loaded.mesh("body").unwrap();
    let blended = body.weights.iter().filter(|w| w[0] < 0.95).count();
    assert!(blended * 5 > body.weights.len(), "{blended} of {}", body.weights.len());
}

#[test]
fn weights_do_not_leak_across_the_body() {
    let body = fixture().loaded.mesh("body").unwrap();
    let on = |v: usize, bones: std::ops::Range<usize>| (0..4).filter(|&k| bones.contains(&body.joints[v][k])).map(|k| body.weights[v][k]).sum::<f32>();
    for v in 0..body.positions.len() {
        let p = body.positions[v];
        // Out on an arm there is no leg, hip or spine in the skin.
        if p.x.abs() > 0.3 && p.y > 1.0 {
            assert!(on(v, body::HIPS..body::UPPER_CHEST) + on(v, body::L_UPPER_LEG..body::BODY) < 1e-3, "vertex {v} at {p:?}");
        }
        // Down a leg there is no arm.
        if p.y < 0.6 {
            assert!(on(v, body::L_SHOULDER..body::L_UPPER_LEG) < 1e-3, "vertex {v} at {p:?}");
        }
        // Fingers carry only the hand and their own joints.
        if p.x.abs() > 0.66 {
            assert!(on(v, 0..body::L_SHOULDER) + on(v, body::L_UPPER_LEG..body::BODY) < 1e-3);
        }
    }
}

#[test]
fn broken_weights_are_found() {
    let l = &fixture().loaded;
    let mut half = l.clone();
    half.meshes[0].weights[5] = [0.5, 0.0, 0.0, 0.0];
    let issues = check::weights(&half);
    assert_eq!(codes(&issues), ["bad_weights"]);
    assert!(issues[0].message.contains("vertex 5"));

    let mut negative = l.clone();
    negative.meshes[0].weights[7] = [1.5, -0.5, 0.0, 0.0];
    assert_eq!(codes(&check::weights(&negative)), ["bad_weights"]);

    let mut nowhere = l.clone();
    nowhere.meshes[0].joints[9] = [usize::MAX, 0, 0, 0];
    nowhere.meshes[0].weights[9] = [1.0, 0.0, 0.0, 0.0];
    assert_eq!(codes(&check::weights(&nowhere)), ["bad_weights"]);

    let mut loose = l.clone();
    loose.meshes[1].skinned = false;
    assert_eq!(codes(&check::weights(&loose)), ["unskinned"]);

    let mut outside = l.clone();
    outside.meshes[0].indices[0] = 1 << 28;
    assert_eq!(codes(&check::weights(&outside)), ["bad_weights"]);
}

// ---- The surface ------------------------------------------------------------------------------

#[test]
fn the_body_is_closed_and_a_missing_triangle_is_a_crack() {
    let l = &fixture().loaded;
    assert!(check::cracks(l).is_empty());
    let mut torn = l.clone();
    let body = torn.meshes.iter_mut().find(|m| m.name == "body").unwrap();
    body.indices.truncate(body.indices.len() - 3);
    let issues = check::cracks(&torn);
    assert_eq!(codes(&issues), ["cracks"]);
    assert!(issues[0].message.contains("3 open edges"), "{}", issues[0].message);
    // A vertex pulled away from its neighbours, with the triangles left as they were, is not
    // a crack in the index sense but a stretched edge: the posed check finds it below.
    let mut gone = l.clone();
    gone.meshes.retain(|m| m.name != "body");
    assert_eq!(codes(&check::cracks(&gone)), ["cracks"]);
}

#[test]
fn the_hands_are_on_the_raised_arms_and_a_hand_left_by_the_hip_is_caught() {
    let l = &fixture().loaded;
    assert!(check::loose_skin(l).is_empty(), "{:?}", check::loose_skin(l).iter().map(|i| &i.message).collect::<Vec<_>>());
    // Skin reaches the hand joints of the T-pose: the palm is there, not by the hip.
    let rest = l.rest().unwrap();
    let body = l.mesh("body").unwrap();
    for hand in [body::L_HAND, body::R_HAND] {
        let near = body.positions.iter().filter(|p| p.distance(rest[hand]) < 0.05).count();
        assert!(near > 50, "{near} body vertices within 5 cm of hand {hand}");
    }
    // A closed lump of skin by the right hip, apart from everything: a hand made on the hanging
    // arm and never raised with it.
    let mut stray = l.clone();
    let body = stray.meshes.iter_mut().find(|m| m.name == "body").unwrap();
    let base = body.positions.len() as u32;
    let at = vec3(0.2, 0.8, 0.0);
    for d in [vec3(0.02, 0.0, 0.0), vec3(-0.02, 0.0, 0.0), vec3(0.0, 0.03, 0.0), vec3(0.0, 0.0, 0.02)] {
        body.positions.push(at + d);
        body.normals.push(Vec3::Y);
        body.uvs.push(glam::Vec2::ZERO);
        body.joints.push([body::HIPS, 0, 0, 0]);
        body.weights.push([1.0, 0.0, 0.0, 0.0]);
    }
    body.indices.extend([0, 1, 2, 0, 3, 1, 1, 3, 2, 2, 3, 0].map(|i| base + i));
    let issues = check::loose_skin(&stray);
    assert_eq!(codes(&issues), ["loose_skin"]);
    assert!(issues[0].message.contains("round (0.20, 0.8"), "{}", issues[0].message);
}

/// Writes the hand close-ups of a body preset (HAND_BODY, standard) to HAND_OUT.
#[test]
#[ignore]
fn print_hand_closeups() {
    let name = std::env::var("HAND_BODY").unwrap_or("standard".into());
    let rig = build_rig(&spec(&name)).unwrap();
    let loaded = through_file(&rig, &name);
    let image = super::pose::hand_closeups(&rig, &loaded).unwrap();
    let out = std::env::var("HAND_OUT").unwrap_or("hands.png".into());
    std::fs::write(&out, image.png().unwrap()).unwrap();
}

#[test]
fn a_sphere_is_thinned_and_cut_and_stays_whole() {
    // A UV sphere as welded triangles.
    let (rows, columns) = (24usize, 32usize);
    let mut soup = body::Soup::default();
    soup.p.push(Vec3::new(0.0, 0.1, 0.0));
    for r in 1..rows {
        let a = std::f32::consts::PI * r as f32 / rows as f32;
        for c in 0..columns {
            let t = std::f32::consts::TAU * c as f32 / columns as f32;
            soup.p.push(Vec3::new(a.sin() * t.cos(), a.cos(), a.sin() * t.sin()) * 0.1);
        }
    }
    soup.p.push(Vec3::new(0.0, -0.1, 0.0));
    let south = (soup.p.len() - 1) as u32;
    let at = |r: usize, c: usize| (1 + (r - 1) * columns + c % columns) as u32;
    for r in 1..rows - 1 {
        for c in 0..columns {
            soup.t.push([at(r, c), at(r + 1, c), at(r, c + 1)]);
            soup.t.push([at(r, c + 1), at(r + 1, c), at(r + 1, c + 1)]);
        }
    }
    for c in 0..columns {
        soup.t.push([0, at(1, c), at(1, c + 1)]);
        soup.t.push([south, at(rows - 1, c + 1), at(rows - 1, c)]);
    }
    let flat = |s: &body::Soup| -> (Vec<Vec3>, Vec<u32>) { (s.p.clone(), s.t.iter().flatten().copied().collect()) };
    let before = soup.t.len();
    let (p, i) = flat(&soup);
    let open_before = body::open_edges(&p, &i);
    body::decimate(&mut soup, 0.03);
    let (p, i) = flat(&soup);
    assert!(soup.t.len() < before / 2, "{} of {before}", soup.t.len());
    // Thinning does not open anything that was not open.
    assert!(body::open_edges(&p, &i) <= open_before);
    let (cut, rim) = body::cut_above(&soup, 0.02);
    assert!(rim.len() >= 8);
    assert!(rim.iter().all(|&v| (cut.p[v as usize].y - 0.02).abs() < 1e-5));
    assert!(cut.p.iter().all(|p| p.y <= 0.02 + 1e-5));
}

#[test]
fn every_body_preset_builds_and_passes_at_rest() {
    let fixture_names: Vec<String> = figure::presets().iter().map(|p| p.0.clone()).collect();
    assert!(fixture_names.len() >= 9);
    let failures: Vec<String> = std::thread::scope(|scope| {
        let jobs: Vec<_> = fixture_names
            .iter()
            .map(|name| {
                scope.spawn(move || {
                    let rig = build_rig(&spec(name)).map_err(|e| format!("{name}: {e}"))?;
                    let loaded = through_file(&rig, name);
                    let issues: Vec<_> = check::at_rest(&loaded).into_iter().filter(|i| i.level == "error").collect();
                    if issues.is_empty() { Ok(()) } else { Err(format!("{name}: {}", issues.iter().map(|i| format!("{}: {}", i.code, i.message)).collect::<Vec<_>>().join("; "))) }
                })
            })
            .collect();
        jobs.into_iter().filter_map(|j| j.join().unwrap().err()).collect()
    });
    assert!(failures.is_empty(), "{failures:#?}");
}

// ---- The head and the neck --------------------------------------------------------------------

#[test]
fn a_head_that_floats_off_the_body_is_found() {
    let l = &fixture().loaded;
    assert!(check::neck_gap(l, None, "at rest").is_empty());
    let mut floating = l.clone();
    let head = floating.meshes.iter_mut().find(|m| m.name == "head").unwrap();
    head.positions.iter_mut().for_each(|p| p.y += 0.06);
    let issues = check::neck_gap(&floating, None, "at rest");
    assert_eq!(codes(&issues), ["neck_gap"]);
    assert!(issues[0].message.contains("outside the head"), "{}", issues[0].message);
}

#[test]
fn a_neck_not_bound_to_the_head_comes_apart_when_the_spine_turns() {
    let l = &fixture().loaded;
    let rest = l.rest().unwrap();
    // The trunk leans forward 50 degrees: the head goes with it.
    let lean = Quat::from_rotation_x(-0.9);
    let turns: Vec<(usize, Quat)> = [body::SPINE, body::CHEST, body::UPPER_CHEST, body::NECK, body::HEAD, body::L_SHOULDER, body::R_SHOULDER].into_iter().map(|b| (b, lean)).collect();
    let clip = clip_of(l, &[&[], &turns[..]]);
    assert!(check::posed(l, &clip).issues.iter().all(|i| i.code != "neck_gap"));
    // Rebind the top of the neck to the hips, which stay.
    let mut broken = l.clone();
    let body = broken.meshes.iter_mut().find(|m| m.name == "body").unwrap();
    let top = body.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    for v in 0..body.positions.len() {
        if body.positions[v].y >= top - 0.004 {
            body.joints[v] = [body::HIPS, 0, 0, 0];
            body.weights[v] = [1.0, 0.0, 0.0, 0.0];
        }
    }
    let found = check::posed(&broken, &clip);
    assert!(found.issues.iter().any(|i| i.code == "neck_gap"), "{:?}", codes(&found.issues));
    let _ = rest;
}

// ---- Posed ------------------------------------------------------------------------------------

#[test]
fn an_ordinary_pose_passes_every_posed_check() {
    let l = &fixture().loaded;
    // The left arm lowered to the side by 80 degrees, a knee bent, the head turned.
    let down = Quat::from_rotation_z(1.4);
    let mut arm = left_arm(down);
    arm.push((body::L_LOWER_LEG, Quat::from_rotation_x(0.9)));
    arm.push((body::L_FOOT, Quat::from_rotation_x(0.9)));
    arm.push((body::HEAD, Quat::from_rotation_y(0.5)));
    let clip = clip_of(l, &[&[], &arm[..]]);
    let found = check::posed(l, &clip);
    assert_eq!(errors(&found.issues), Vec::<String>::new(), "{}", found.measures);
    // And the file poses to where the clip puts the wrist.
    assert!(found.measures["right_wrist_error_mm"].as_f64().unwrap() < 0.1);
}

#[test]
fn a_vertex_bound_to_the_wrong_bone_tears_the_skin_when_posed() {
    let l = &fixture().loaded;
    let clip = clip_of(l, &[&[], &[(body::HEAD, Quat::from_rotation_x(-1.2))]]);
    assert!(errors(&check::posed(l, &clip).issues).is_empty(), "{:?}", errors(&check::posed(l, &clip).issues));
    let mut torn = l.clone();
    let body = torn.meshes.iter_mut().find(|m| m.name == "body").unwrap();
    // A vertex of the left calf given to the head.
    let v = (0..body.positions.len()).filter(|&v| body.positions[v].y < 0.4 && body.positions[v].x < -0.05).min_by(|&a, &b| body.positions[a].y.total_cmp(&body.positions[b].y)).unwrap();
    body.joints[v] = [body::HEAD, 0, 0, 0];
    body.weights[v] = [1.0, 0.0, 0.0, 0.0];
    let found = check::posed(&torn, &clip);
    let issue = found.issues.iter().find(|i| i.code == "crack_posed").expect("a tear");
    assert!(issue.message.contains("grows"), "{}", issue.message);
}

#[test]
fn skin_folded_onto_itself_is_found() {
    let l = &fixture().loaded;
    let clip = clip_of(l, &[&[], &[(body::L_UPPER_ARM, Quat::from_rotation_z(0.7))]]);
    assert!(errors(&check::posed(l, &clip).issues).is_empty());
    let rest = l.rest().unwrap();
    let mut folded = l.clone();
    let body = folded.meshes.iter_mut().find(|m| m.name == "body").unwrap();
    // Two neighbours: one stays with the hips, the other rides the turning arm. Put the second
    // where the arm's turn carries it exactly onto the first.
    let (a, b) = (body.indices[0] as usize, body.indices[1] as usize);
    body.joints[a] = [body::HIPS, 0, 0, 0];
    body.weights[a] = [1.0, 0.0, 0.0, 0.0];
    body.joints[b] = [body::L_UPPER_ARM, 0, 0, 0];
    body.weights[b] = [1.0, 0.0, 0.0, 0.0];
    let q = Quat::from_rotation_z(0.7);
    let target = body.positions[a];
    body.positions[b] = rest[body::L_UPPER_ARM] + q.inverse() * (target - rest[body::L_UPPER_ARM]);
    let found = check::posed(&folded, &clip);
    assert!(found.issues.iter().any(|i| i.code == "crack_posed" && i.message.contains("shrinks")), "{:?}", found.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
}

#[test]
fn a_shoulder_twisted_far_beyond_what_its_weights_allow_collapses() {
    let l = &fixture().loaded;
    // Raising the arm well past level is something a shoulder does.
    let raise = left_arm(Quat::from_rotation_z(-1.3));
    let fine = check::posed(l, &clip_of(l, &[&[], &raise[..]]));
    assert!(fine.issues.iter().all(|i| i.code != "collapse"), "{}", fine.measures);
    // A turn of the upper arm about its own axis by a hair under half a turn, with no twist
    // bones to spread it, wrings the skin shut.
    let wrung = left_arm(Quat::from_rotation_x(3.0));
    let found = check::posed(l, &clip_of(l, &[&[], &wrung[..]]));
    let issue = found.issues.iter().find(|i| i.code == "collapse").unwrap_or_else(|| panic!("no collapse: {} {:?}", found.measures["skin_kept_near_joint"], found.measures["crease_deg"]));
    assert!(issue.message.contains("left shoulder"), "{}", issue.message);
}

#[test]
fn a_clip_made_for_another_rest_pose_is_found() {
    let l = &fixture().loaded;
    let mut clip = clip_of(l, &[&[], &left_arm(Quat::from_rotation_z(1.0))[..]]);
    assert!(errors(&check::posed(l, &clip).issues).is_empty());
    // The tool's wrist was 8 cm off: another skeleton.
    clip.check[1][1] += 0.08;
    let found = check::posed(l, &clip);
    assert!(found.issues.iter().any(|i| i.code == "fk_mismatch"), "{:?}", codes(&found.issues));
}

// ---- Parts and the whole ----------------------------------------------------------------------

/// A box and a ring made by hand, as a part would hand them over: built for the mannequin's
/// relaxed arms, one rigid on the head, one skinned to the left hand and forearm.
fn hand_made_part(wearer: &crate::Wearer) -> Part {
    let cube = |at: Vec3, size: Vec3, name: &str, bone: usize, weights: Vec<[(u8, f32); 4]>| {
        let positions: Vec<Vec3> = (0..8).map(|i| at + vec3((i & 1) as f32 - 0.5, (i >> 1 & 1) as f32 - 0.5, (i >> 2 & 1) as f32 - 0.5) * size).collect();
        let normals = positions.iter().map(|p| (*p - at).normalize()).collect();
        let indices = vec![0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
        Piece { name: name.into(), color: [200, 70, 70], positions, normals, indices, weights, bone, shade: None }
    };
    let head = cube(wearer.joint("head").unwrap() + vec3(0.0, 0.17, 0.0), Vec3::splat(0.08), "hat", 4, Vec::new());
    let hand = wearer.joint("leftHand").unwrap();
    let forearm = wearer.joint("leftLowerArm").unwrap();
    let hand_bone = BONES.iter().position(|b| b.0 == "leftHand").unwrap() as u8;
    let arm_bone = BONES.iter().position(|b| b.0 == "leftLowerArm").unwrap() as u8;
    // The cuff lies along the forearm: its lower vertices follow the elbow, the upper the wrist.
    let cuff = cube((hand + forearm) / 2.0, vec3(0.07, 0.12, 0.07), "cuff", hand_bone as usize, (0..8).map(|i| if i >> 1 & 1 == 1 { [(hand_bone, 0.7), (arm_bone, 0.3), (0, 0.0), (0, 0.0)] } else { [(arm_bone, 0.6), (hand_bone, 0.4), (0, 0.0), (0, 0.0)] }).collect());
    Part { pieces: vec![head, cuff], ..Part::default() }
}

#[test]
fn a_part_made_for_relaxed_arms_is_skinned_to_the_t_pose_skeleton() {
    let wearer = crate::Wearer::new("standard").unwrap();
    let part = hand_made_part(&wearer);
    let rig = build_rig_with(&spec("standard"), vec![("accessory".into(), "kit".into(), part)], 0.010).unwrap();
    let names: Vec<&str> = rig.surfaces.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"accessory_kit_hat") && names.contains(&"accessory_kit_cuff"), "{names:?}");
    let loaded = through_file(&rig, "part");
    assert!(check::weights(&loaded).is_empty());
    // The cuff, made at the hanging hand, now lies along the level arm at the T-pose wrist.
    let cuff = loaded.mesh("accessory_kit_cuff").unwrap();
    let centre = cuff.positions.iter().sum::<Vec3>() / cuff.positions.len() as f32;
    let (wrist, elbow) = (rig.joints[body::L_HAND], rig.joints[body::L_LOWER_ARM]);
    assert!(centre.distance((wrist + elbow) / 2.0) < 0.05, "cuff at {centre:?}, forearm between {wrist:?} and {elbow:?}");
    // The hat is where the head is.
    let hat = loaded.mesh("accessory_kit_hat").unwrap();
    assert!((hat.positions.iter().sum::<Vec3>() / 8.0).y > rig.joints[body::HEAD].y + 0.1);
    // Posed, the cuff goes with the arm: raise the left arm and it follows the wrist.
    let rest = loaded.rest().unwrap();
    let clip = clip_of(&loaded, &[&[], &left_arm(Quat::from_rotation_z(-1.2))[..]]);
    let pose = forward(&rest, &clip, 1);
    let (moved, _) = skin_mesh(&rest, &pose, cuff);
    let middle = moved.iter().sum::<Vec3>() / moved.len() as f32;
    assert!(middle.distance((pose.position[body::L_HAND] + pose.position[body::L_LOWER_ARM]) / 2.0) < 0.06, "{middle:?}");
    // The two parts and the body are all in the sheet's reach.
    assert!(pose::sheet(&rig, &loaded, &[clip]).is_ok());
}

#[test]
fn a_part_with_errors_stops_the_assembly_and_says_which() {
    let wearer = crate::Wearer::new("standard").unwrap();
    let mut part = hand_made_part(&wearer);
    part.pieces[0].indices[0] = 999;
    crate::output::check(&mut part);
    let error = build_rig_with(&spec("standard"), vec![("accessory".into(), "kit".into(), part)], 0.012).err().expect("an error");
    assert!(error.contains("kit") && error.contains("bad_mesh"), "{error}");
}

#[test]
fn the_assembly_file_is_read_strictly() {
    let base = Path::new("somewhere");
    let ok = parse_spec("name = \"a\"\nhead = \"h.toml\"\nbody = \"standard\"\nparts = [\"p.toml\"]", base).unwrap();
    assert_eq!(ok.parts, [base.join("p.toml")]);
    assert!(parse_spec("name = \"a\"\nbody = \"standard\"", base).unwrap_err().contains("head"));
    assert!(parse_spec("name = \"a\"\nhead = \"h\"\nbody = \"standard\"\nhair = 1", base).unwrap_err().contains("unknown key `hair`"));
    assert!(parse_spec("name = \"../a\"\nhead = \"h\"\nbody = \"standard\"", base).unwrap_err().contains("file name"));
    let error = build_rig(&Spec { body: "huge".into(), ..spec("standard") }).err().unwrap();
    assert!(error.contains("no body preset `huge`") && error.contains("standard"), "{error}");
    let error = build_rig(&Spec { parts: vec![PathBuf::from("nothing.toml")], ..spec("standard") }).err().unwrap();
    assert!(error.contains("nothing.toml"), "{error}");
    let error = build_rig(&Spec { head: PathBuf::from("nobody.toml"), ..spec("standard") }).err().unwrap();
    assert!(error.contains("nobody.toml"), "{error}");
}

#[test]
fn assemble_writes_the_model_a_report_and_a_sheet_and_mcp_does_the_same() {
    let dir = scratch("whole");
    let text = format!("name = \"whole\"\nhead = \"{}\"\nbody = \"slender\"\n", head_file().display().to_string().replace('\\', "/"));
    // A clip made here: the arm swings up.
    let f = fixture();
    let clip = clip_of(&f.loaded, &[&[], &left_arm(Quat::from_rotation_z(-0.8))[..]]);
    let clip_file = dir.join("swing.clip.json");
    let json = serde_json::json!({
        "format": "tametsume-clip-1", "name": "swing", "fps": 60, "hits": [0.01], "bones": NAMES.to_vec(),
        "rotations": clip.rotations.iter().map(|f| f.iter().map(|q| [q.x, q.y, q.z, q.w]).collect::<Vec<_>>()).collect::<Vec<_>>(),
        "hips": [[0, 0, 0], [0, 0, 0]], "check": clip.check.iter().map(|c| c.to_vec()).collect::<Vec<_>>(),
    });
    std::fs::write(&clip_file, json.to_string()).unwrap();
    let built = assemble_text(&text, Path::new("."), &dir, std::slice::from_ref(&clip_file)).unwrap();
    // The check rig is another body's, so only the file-level things are asserted here.
    assert!(built.report["model"].as_str().unwrap().ends_with("whole.vrm"));
    for suffix in [".vrm", ".report.json", ".sheet.png"] {
        assert!(dir.join(format!("whole{suffix}")).metadata().unwrap().len() > 1000, "{suffix}");
    }
    assert_eq!(built.report["posed"][0]["clip"], "swing");
    // `--video`: the clip played on the character, where ffmpeg is installed.
    if std::process::Command::new("ffmpeg").arg("-version").output().is_ok() {
        let filmed = assemble_filmed(&text, Path::new("."), &dir, std::slice::from_ref(&clip_file), true).unwrap();
        let video = filmed.report["videos"][0].as_str().unwrap().to_string();
        assert!(video.ends_with("whole.swing.mp4") && Path::new(&video).metadata().unwrap().len() > 1000, "{video}");
        assert!(!dir.join("whole.swing-frames").exists());
    }
    // MCP.
    let request = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "assemble", "arguments": { "toml": text, "out": dir.join("mcp").display().to_string() } } });
    let reply = crate::mcp::handle(&request.to_string()).unwrap();
    let content = reply["result"]["content"].as_array().unwrap();
    assert!(content[0]["text"].as_str().unwrap().contains("\"name\":\"whole\""), "{reply}");
    assert_eq!(content[1]["type"], "image");
    let listed = crate::mcp::handle(&serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string()).unwrap();
    assert!(listed["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "assemble"));
}

/// A consumer that dresses VRoid models by material name (`_SKIN`, `Face_`, `HAIR`, `_CLOTH`)
/// and shades with the main texture times `_ShadeColor` sees each piece as it was designed;
/// MToon, shade texture times `_ShadeColor`, still draws the painted shade.
#[test]
fn the_vrm_materials_say_what_they_are_and_carry_their_shade() {
    let wearer = crate::Wearer::new("standard").unwrap();
    let rig = build_rig_with(&spec("standard"), vec![("accessory".into(), "kit".into(), hand_made_part(&wearer))], STEP).unwrap();
    let path = scratch("material_names").join("model.vrm");
    std::fs::write(&path, vrm::write(&rig).unwrap()).unwrap();
    let glb = tametsume_character::glb::Glb::read(&path).unwrap();
    let names: Vec<String> = glb.list("materials").iter().map(|m| m["name"].as_str().unwrap().to_string()).collect();
    let find = |pick: &dyn Fn(&str) -> bool| names.iter().position(|n| pick(n)).unwrap_or_else(|| panic!("{names:?}"));
    let face = find(&|n| n.starts_with("Face_") && n.ends_with("_SKIN"));
    find(&|n| n.starts_with("Body_") && n.ends_with("_SKIN"));
    let hair = find(&|n| n.contains("HAIR"));
    let part = find(&|n| n.starts_with("Accessory_kit") && n.ends_with("_CLOTH"));
    for (i, n) in names.iter().enumerate() {
        let roles = ["_SKIN", "_HAIR", "_CLOTH", "_FACE"].iter().filter(|r| n.ends_with(*r)).count();
        assert_eq!(roles, 1, "{n}");
        assert_eq!(glb.json["extensions"]["VRM"]["materialProperties"][i]["name"].as_str(), Some(n.as_str()));
        assert!(glb.json["materials"][i]["extras"]["role"].is_string(), "{n}");
    }
    let to_linear = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let image = |i: usize| {
        let at = glb.json["textures"][i]["source"].as_u64().unwrap() as usize;
        tametsume_character::matching::decode_png(glb.image(at)).unwrap()
    };
    let middle = |img: &Image| -> [f32; 3] {
        std::array::from_fn(|c| {
            let mut l: Vec<u8> = img.pixels.chunks(4).filter(|p| p[3] > 128).map(|p| p[c]).collect();
            l.sort_unstable();
            to_linear(l[l.len() / 2] as f32 / 255.0)
        })
    };
    for (i, what) in [(face, "face"), (hair, "hair"), (part, "part")] {
        let props = &glb.json["extensions"]["VRM"]["materialProperties"][i];
        let k: Vec<f32> = (0..3).map(|c| to_linear(props["vectorProperties"]["_ShadeColor"][c].as_f64().unwrap() as f32)).collect();
        assert!(k.iter().any(|v| *v < 0.95), "{what}: a white _ShadeColor {k:?}");
        let m = &rig.materials[i];
        let designed = middle(&rig.textures[m.shade].1);
        let lit = middle(&image(props["textureProperties"]["_MainTex"].as_u64().unwrap() as usize));
        let shade = middle(&image(props["textureProperties"]["_ShadeTexture"].as_u64().unwrap() as usize));
        for c in 0..3 {
            // Main texture only: the designed shade, as near as one colour per material can.
            assert!((lit[c] * k[c] - designed[c]).abs() < 0.03 + 0.1 * designed[c], "{what} main-only {c}: {} vs {}", lit[c] * k[c], designed[c]);
            // MToon: the painted shade texture back.
            assert!((shade[c] * k[c] - designed[c]).abs() < 0.01 + 0.03 * designed[c], "{what} MToon {c}: {} vs {}", shade[c] * k[c], designed[c]);
        }
    }
}

#[test]
fn the_vrm_names_follow_the_motion_tools() {
    // The tool maps `J_Bip_L_Thumb1` to `leftThumbProximal` for VRM 0 and `J_Bip_C_UpperChest`
    // to `upperChest`.
    assert_eq!(vrm::humanoid_name("J_Bip_L_Thumb1"), "leftThumbProximal");
    assert_eq!(vrm::humanoid_name("J_Bip_R_Thumb3"), "rightThumbDistal");
    assert_eq!(vrm::humanoid_name("J_Bip_C_UpperChest"), "upperChest");
    assert_eq!(vrm::humanoid_name("J_Bip_L_ToeBase"), "leftToes");
    assert_eq!(vrm::humanoid_name("J_Bip_R_Little2"), "rightLittleIntermediate");
}

/// Frames of a katana cut, as the motion tool wrote them: the 22 body bones' world rotations
/// (x, y, z, w) at the hit, mid follow-through (arm across the chest), and two where the legs are far apart.
const CUT: [(usize, [[f32; 4]; 22]); 4] = [
    (19, [
        [-0.1185, 0.2207, 0.0270, 0.9677],
        [-0.1600, 0.3084, 0.0559, 0.9360],
        [-0.1994, 0.3714, 0.0753, 0.9037],
        [-0.2378, 0.4139, 0.0865, 0.8744],
        [-0.1533, 0.2131, 0.0445, 0.9639],
        [-0.0600, 0.0000, 0.0000, 0.9982],
        [-0.2095, 0.2939, 0.1399, 0.9221],
        [-0.0916, -0.5043, 0.3837, 0.7681],
        [-0.2766, 0.5806, -0.6890, -0.3342],
        [-0.2587, 0.2049, -0.9183, -0.2188],
        [-0.2497, 0.4471, 0.0559, 0.8571],
        [-0.1792, 0.2884, -0.1871, 0.9218],
        [0.1830, 0.6989, -0.6292, 0.2866],
        [-0.0783, -0.2409, 0.8857, -0.3890],
        [0.5085, 0.1230, -0.0358, 0.8515],
        [-0.0952, 0.1100, 0.0400, 0.9885],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0305, -0.1025, 0.2183, 0.9700],
        [-0.5340, -0.1989, 0.1184, 0.8132],
        [-0.2337, -0.2511, -0.0626, 0.9372],
        [0.0000, -0.2588, 0.0000, 0.9659],
    ]),
    (31, [
        [-0.1184, 0.2207, 0.0270, 0.9677],
        [-0.1592, 0.3105, 0.0570, 0.9354],
        [-0.1971, 0.3941, 0.0855, 0.8936],
        [-0.2328, 0.4734, 0.1130, 0.8420],
        [-0.1656, 0.2731, 0.0608, 0.9457],
        [-0.0887, 0.0570, 0.0051, 0.9944],
        [-0.1934, 0.3843, 0.1729, 0.8860],
        [0.1734, 0.0626, 0.8637, 0.4691],
        [0.7722, -0.0601, 0.6093, 0.1699],
        [0.9154, 0.1439, 0.3737, -0.0405],
        [-0.2502, 0.5373, 0.0738, 0.8021],
        [-0.2522, 0.8148, 0.2855, 0.4371],
        [-0.4771, 0.7906, -0.3641, -0.1217],
        [0.6996, -0.4824, 0.4360, -0.2965],
        [0.5501, 0.1276, -0.0339, 0.8246],
        [-0.1298, 0.1073, 0.0533, 0.9843],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0376, -0.0963, 0.2418, 0.9648],
        [-0.5717, -0.2144, 0.1285, 0.7814],
        [-0.2337, -0.2511, -0.0626, 0.9372],
        [0.0000, -0.2588, 0.0000, 0.9659],
    ]),
    (34, [
        [-0.1182, 0.2194, 0.0268, 0.9681],
        [-0.1592, 0.3060, 0.0554, 0.9370],
        [-0.1973, 0.3869, 0.0827, 0.8970],
        [-0.2334, 0.4637, 0.1090, 0.8477],
        [-0.1649, 0.2656, 0.0585, 0.9481],
        [-0.0871, 0.0525, 0.0046, 0.9948],
        [-0.1947, 0.3733, 0.1695, 0.8911],
        [0.1802, 0.0741, 0.8794, 0.4344],
        [0.7758, -0.0205, 0.6130, 0.1484],
        [0.9120, 0.1957, 0.3564, -0.0536],
        [-0.2533, 0.5271, 0.0626, 0.8087],
        [-0.2599, 0.8119, 0.3183, 0.4147],
        [-0.5083, 0.7817, -0.3410, -0.1192],
        [0.7169, -0.4805, 0.3952, -0.3147],
        [0.5571, 0.1281, -0.0334, 0.8198],
        [-0.1355, 0.1064, 0.0555, 0.9835],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0387, -0.0955, 0.2462, 0.9637],
        [-0.5780, -0.2177, 0.1302, 0.7756],
        [-0.2337, -0.2511, -0.0626, 0.9372],
        [0.0000, -0.2588, 0.0000, 0.9659],
    ]),
    (36, [
        [-0.1036, 0.1459, 0.0154, 0.9837],
        [-0.1430, 0.2250, 0.0382, 0.9630],
        [-0.1834, 0.3098, 0.0644, 0.9307],
        [-0.2248, 0.4006, 0.0944, 0.8832],
        [-0.1589, 0.2302, 0.0504, 0.9587],
        [-0.0864, 0.0505, 0.0044, 0.9950],
        [-0.1913, 0.3113, 0.1547, 0.9179],
        [0.1251, 0.1176, 0.8418, 0.5117],
        [0.7517, -0.0148, 0.6202, 0.2238],
        [0.8739, 0.2086, 0.4388, -0.0158],
        [-0.2468, 0.4860, 0.0286, 0.8379],
        [-0.3045, 0.8489, 0.2563, 0.3478],
        [-0.4629, 0.8091, -0.3583, -0.0518],
        [0.6630, -0.4807, 0.4470, -0.3600],
        [0.5252, 0.1017, -0.0307, 0.8444],
        [-0.0903, 0.0892, 0.0325, 0.9914],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0000, 0.0698, 0.0000, 0.9976],
        [0.0828, -0.1104, 0.2264, 0.9642],
        [-0.5421, -0.2166, 0.1065, 0.8049],
        [-0.2337, -0.2511, -0.0626, 0.9372],
        [0.0000, -0.2588, 0.0000, 0.9659],
    ]),
];

/// Those frames as a clip: the cut at its hit, with the arm across the chest, and with the legs
/// far apart. Every body bone turned, no fingers or toes.
fn cut_clip() -> Clip {
    let rotations: Vec<[Quat; COUNT]> = CUT
        .iter()
        .map(|(_, q)| {
            let mut row = [Quat::IDENTITY; COUNT];
            for (k, r) in q.iter().enumerate() {
                row[k] = Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize();
            }
            row
        })
        .collect();
    Clip { name: "cut".into(), fps: 60.0, hits: vec![], stops: vec![], pushes: vec![], shakes: vec![], hips: vec![Vec3::ZERO; rotations.len()], rotations, check: vec![], grip: None, edge: vec![], held: None, lengths: vec![] }
}

fn body_mesh(l: &mut vrm::Loaded) -> &mut vrm::LoadedMesh {
    l.meshes.iter_mut().find(|m| m.name == "body").unwrap()
}

/// Give vertex `v` exactly these bones.
fn bind(mesh: &mut vrm::LoadedMesh, v: usize, to: &[(usize, f32)]) {
    let total: f32 = to.iter().map(|b| b.1).sum();
    mesh.joints[v] = [0; 4];
    mesh.weights[v] = [0.0; 4];
    for (k, &(bone, w)) in to.iter().take(4).enumerate() {
        mesh.joints[v][k] = bone;
        mesh.weights[v][k] = w / total;
    }
}

/// The weights of `v` without the shoulders, arms and hands.
fn trunk_part(mesh: &vrm::LoadedMesh, v: usize) -> Vec<(usize, f32)> {
    let kept: Vec<(usize, f32)> = (0..4).map(|k| (mesh.joints[v][k], mesh.weights[v][k])).filter(|&(b, w)| w > 0.0 && !(body::L_SHOULDER..body::L_UPPER_LEG).contains(&b)).collect();
    if kept.is_empty() { vec![(body::CHEST, 1.0)] } else { kept }
}

// ---- Shoulders, hips and the crotch, on the cut that showed them ------------------------------

#[test]
fn the_cut_that_wrung_the_old_shoulders_passes_on_these() {
    let l = &fixture().loaded;
    let found = check::posed(l, &cut_clip());
    assert_eq!(errors(&found.issues), Vec::<String>::new(), "{}", found.measures);
    // Numbers, so the margin is seen: what the arms drag of the chest, the worst fold and the
    // crotch's movement against the hips.
    assert!(found.measures["chest_drag_mm"]["mm"].as_f64().unwrap() < 30.0);
    assert!(found.measures["thigh_gap"]["corners"].as_u64().unwrap() <= 1, "{}", found.measures["thigh_gap"]);
    for region in found.measures["crease_deg"].as_array().unwrap().iter().take(4) {
        assert!(region["degrees"].as_f64().unwrap() < 100.0, "{region}");
    }
}

#[test]
fn arm_weights_that_reach_into_the_chest_drag_it_along() {
    let l = &fixture().loaded;
    let rest = l.rest().unwrap();
    let mut broken = l.clone();
    let reach = 0.9 * rest[body::L_UPPER_ARM].x.abs();
    let mesh = body_mesh(&mut broken);
    for v in 0..mesh.positions.len() {
        let p = mesh.positions[v];
        if p.x.abs() < reach && p.y > rest[body::CHEST].y - 0.05 && p.y < rest[body::L_UPPER_ARM].y + 0.06 && mesh.weights[v][0] > 0.0 && mesh.joints[v][0] < body::BODY {
            // Half of the skin goes with the arm on that side.
            let mut to = trunk_part(mesh, v);
            let share: f32 = to.iter().map(|b| b.1).sum();
            to.push((if p.x < 0.0 { body::L_UPPER_ARM } else { body::R_UPPER_ARM }, share));
            bind(mesh, v, &to);
        }
    }
    let found = check::posed(&broken, &cut_clip());
    let issue = found.issues.iter().find(|i| i.code == "collapse" && i.message.contains("drag")).unwrap_or_else(|| panic!("{}", found.measures["chest_drag_mm"]));
    assert!(issue.message.contains("chest"), "{}", issue.message);
}

#[test]
fn a_shoulder_that_changes_bone_at_a_line_folds_over() {
    // The arm takes over from the trunk at one line through the joint: the cut turns the two
    // halves 120 degrees apart and the skin along the line folds.
    let l = &fixture().loaded;
    let rest = l.rest().unwrap();
    let mut broken = l.clone();
    let mesh = body_mesh(&mut broken);
    for v in 0..mesh.positions.len() {
        let p = mesh.positions[v];
        let sh = rest[body::L_UPPER_ARM].x.abs();
        if p.x.abs() > sh - 0.2 && p.x.abs() < sh + 0.2 && p.y > rest[body::CHEST].y - 0.05 && p.y < rest[body::L_UPPER_ARM].y + 0.12 && mesh.joints[v][0] < body::BODY && mesh.weights[v][0] > 0.0 {
            let ramp = tametsume_character::curve::smooth(sh - 0.004, sh + 0.004, p.x.abs());
            let arm = if p.x < 0.0 { body::L_UPPER_ARM } else { body::R_UPPER_ARM };
            let mut to: Vec<(usize, f32)> = trunk_part(mesh, v).into_iter().map(|b| (b.0, b.1 * (1.0 - ramp))).collect();
            to.push((arm, ramp));
            bind(mesh, v, &to);
        }
    }
    let found = check::posed(&broken, &cut_clip());
    let issue = found.issues.iter().find(|i| i.code == "collapse" && i.message.contains("folds over")).unwrap_or_else(|| panic!("{}", found.measures["crease_deg"]));
    assert!(issue.message.contains("shoulder"), "{}", issue.message);
}

#[test]
fn thighs_that_take_the_skin_above_the_hip_fold_the_pelvis() {
    // The first weights: the leg's skin reached a hand above the joint, so a thigh swung
    // forward rolled the belly's skin up into a seam across the pelvis.
    let l = &fixture().loaded;
    let rest = l.rest().unwrap();
    let mut broken = l.clone();
    let mesh = body_mesh(&mut broken);
    let (joint, hips) = (rest[body::L_UPPER_LEG].y, rest[body::HIPS].y);
    for v in 0..mesh.positions.len() {
        let p = mesh.positions[v];
        if p.y > joint - 0.05 && p.y < joint + 0.2 && p.x.abs() > 0.03 && mesh.joints[v][0] < body::BODY && mesh.weights[v][0] > 0.0 {
            let share = tametsume_character::curve::smooth(hips + 0.08, hips + 0.02, p.y);
            let thigh = if p.x < 0.0 { body::L_UPPER_LEG } else { body::R_UPPER_LEG };
            let mut to: Vec<(usize, f32)> = (0..4).map(|k| (mesh.joints[v][k], mesh.weights[v][k])).filter(|&(b, w)| w > 0.0 && !(body::L_UPPER_LEG..body::BODY).contains(&b)).map(|b| (b.0, b.1 * (1.0 - share))).collect();
            if to.is_empty() {
                to.push((body::HIPS, 1.0 - share));
            }
            to.push((thigh, share));
            bind(mesh, v, &to);
        }
    }
    let found = check::posed(&broken, &cut_clip());
    let issue = found.issues.iter().find(|i| i.code == "collapse" && i.message.contains("hip")).unwrap_or_else(|| panic!("{}", found.measures["crease_deg"]));
    assert!(issue.message.contains("folds over"), "{}", issue.message);
}

#[test]
fn a_crotch_held_by_the_hips_makes_a_shelf_in_the_outline() {
    // The weights of the last round: the skin round the crotch point mostly the hips', falling
    // off over 16 cm. The thighs swing from under it and the gap between them gets a flat top
    // with a wall each side: three corners where a clean arch has one.
    let l = &fixture().loaded;
    let broken = crotch_shelf(l);
    let clip = cut_clip();
    let fine = check::posed(l, &clip);
    assert!(fine.issues.iter().all(|i| i.code != "crotch_contour"), "{}", fine.measures["thigh_gap"]);
    let found = check::posed(&broken, &clip);
    let issue = found.issues.iter().find(|i| i.code == "crotch_contour").unwrap_or_else(|| panic!("{}", found.measures["thigh_gap"]));
    assert!(issue.message.contains("corners") && issue.level == "error", "{}", issue.message);
}

/// Two frames of a deep lunge from a sword combo (its frames 5 and 15): one thigh near level,
/// the hips dropped. The hips' offset in units of their rest height, then the body's bones.
const LUNGE: [(usize, [f32; 3], [[f32; 4]; 22]); 2] = [
    (5, [0.1323, -0.3530, 0.1983], [
        [0.0793, -0.4571, -0.0572, 0.8840],
        [0.1219, -0.4975, -0.0935, 0.8537],
        [0.1897, -0.5557, -0.1487, 0.7957],
        [0.2830, -0.6215, -0.2166, 0.6977],
        [0.1751, -0.3574, -0.1249, 0.9089],
        [0.0437, -0.0452, -0.0164, 0.9979],
        [0.3458, -0.6087, -0.3180, 0.6393],
        [0.7622, -0.4696, -0.2783, 0.3478],
        [-0.1110, 0.8337, 0.4764, 0.2563],
        [-0.0103, 0.9952, 0.0792, 0.0571],
        [0.1943, -0.5896, -0.0910, 0.7787],
        [0.8052, 0.2172, 0.0939, 0.5437],
        [0.6539, 0.6946, 0.2989, 0.0254],
        [0.5862, 0.7915, -0.1450, -0.0943],
        [0.5554, -0.2044, -0.1988, 0.7812],
        [0.1047, -0.0887, -0.2741, 0.9518],
        [0.1284, 0.0692, -0.0090, 0.9893],
        [0.1284, 0.0692, -0.0090, 0.9893],
        [0.5336, -0.2972, 0.1935, 0.7678],
        [-0.3484, -0.3160, -0.1372, 0.8718],
        [-0.0820, -0.2996, -0.0258, 0.9502],
        [0.0000, -0.3007, 0.0000, 0.9537],
    ]),
    (15, [0.1237, -0.3804, 0.1481], [
        [0.0538, -0.4245, -0.0666, 0.9013],
        [0.0895, -0.4657, -0.1052, 0.8741],
        [0.1449, -0.5258, -0.1650, 0.8218],
        [0.2217, -0.5967, -0.2408, 0.7327],
        [0.1779, -0.3568, -0.1442, 0.9057],
        [0.1164, -0.0816, -0.0333, 0.9893],
        [0.2879, -0.5857, -0.3478, 0.6732],
        [0.7752, -0.3673, -0.3553, 0.3715],
        [-0.1378, 0.8210, 0.5361, 0.1403],
        [-0.0776, 0.9866, 0.1307, 0.0597],
        [0.1213, -0.5700, -0.1004, 0.8064],
        [0.7652, 0.1462, 0.1616, 0.6057],
        [0.6163, 0.6981, 0.3376, 0.1373],
        [0.6167, 0.7778, -0.0005, -0.1216],
        [0.6012, -0.2113, -0.1878, 0.7474],
        [0.0603, -0.0722, -0.2775, 0.9561],
        [0.1250, 0.0706, -0.0089, 0.9896],
        [0.1250, 0.0706, -0.0089, 0.9896],
        [0.5177, -0.2668, 0.2187, 0.7829],
        [-0.4068, -0.3153, -0.1119, 0.8500],
        [-0.0914, -0.2977, -0.0286, 0.9498],
        [0.0000, -0.2990, 0.0000, 0.9542],
    ]),
];

fn lunge_clip() -> Clip {
    let mut clip = Clip { name: "lunge".into(), fps: 60.0, hits: vec![], stops: vec![], pushes: vec![], shakes: vec![], hips: vec![Vec3::ZERO], rotations: vec![[Quat::IDENTITY; COUNT]], check: vec![], grip: None, edge: vec![], held: None, lengths: vec![] };
    for (_, hips, q) in LUNGE {
        let mut row = [Quat::IDENTITY; COUNT];
        for (k, r) in q.iter().enumerate() {
            row[k] = Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize();
        }
        clip.rotations.push(row);
        clip.hips.push(Vec3::from(hips));
    }
    clip
}

/// The weights of `a_crotch_held_by_the_hips_makes_a_shelf_in_the_outline`.
fn crotch_shelf(l: &vrm::Loaded) -> vrm::Loaded {
    let crotch = check::crotch_height(l.mesh("body").unwrap());
    let mut broken = l.clone();
    let mesh = body_mesh(&mut broken);
    for v in 0..mesh.positions.len() {
        let p = mesh.positions[v];
        let own = 0.5 * tametsume_character::curve::smooth(0.30, 0.0, vec3(p.x, p.y - crotch, p.z * 0.5).length());
        if own > 0.0 && mesh.joints[v][0] < body::BODY && mesh.weights[v][0] > 0.0 {
            let mut to: Vec<(usize, f32)> = (0..4).map(|k| (mesh.joints[v][k], mesh.weights[v][k] * (1.0 - own))).filter(|b| b.1 > 0.0).collect();
            to.push((body::HIPS, own));
            bind(mesh, v, &to);
        }
    }
    broken
}

#[test]
fn a_deep_lunge_keeps_one_clean_crotch() {
    // Seen from the front, a level thigh's underside runs into the knee, which turns the gap's
    // outline down the shin: that corner is the knee's, not the crotch's. (The crotch held by
    // the hips, which does make corners, is `a_crotch_held_by_the_hips_makes_a_shelf_in_the_outline`.)
    let l = &fixture().loaded;
    let fine = check::posed(l, &lunge_clip());
    assert!(fine.issues.iter().all(|i| i.code != "crotch_contour"), "{}", fine.measures["thigh_gap"]);
}

#[test]
fn the_crotch_height_is_reported_and_judged_against_the_style() {
    let l = &fixture().loaded;
    let m = check::rest_measures(l);
    let ratio = m["crotch_over_height"].as_f64().unwrap();
    assert!((0.3..0.7).contains(&ratio) && m["height_m"].as_f64().unwrap() > 1.5, "{m}");
    // Raised to the style's range, there is nothing to say; too high, it is said.
    let moved = |by: f32| {
        let mut other = l.clone();
        let mesh = body_mesh(&mut other);
        for p in mesh.positions.iter_mut().filter(|p| p.x.abs() < 0.015 && p.y < 0.95) {
            p.y += by;
        }
        other
    };
    let height = m["height_m"].as_f64().unwrap() as f32;
    let target = 0.515 * height - m["crotch_m"].as_f64().unwrap() as f32;
    assert!(check::proportions(&moved(target)).is_empty());
    // The standard body reads 0.53: touching inner thighs lower down are not where its legs begin.
    assert!(check::proportions(l).is_empty(), "{m}");
    let low = check::proportions(&moved(target - 0.1));
    assert_eq!(codes(&low), ["crotch_height"]);
    assert_eq!(low[0].level, "warning");
    assert!(low[0].message.contains("low"));
    let high = check::proportions(&moved(target + 0.2));
    assert!(high[0].message.contains("high"), "{}", high[0].message);
}

// ---- Parts against the body -------------------------------------------------------------------

/// A box at the chest's centre, which is inside the body.
fn buried_part(wearer: &crate::Wearer) -> Part {
    let at = wearer.joint("chest").unwrap();
    let positions: Vec<Vec3> = (0..8).map(|i| at + vec3((i & 1) as f32 - 0.5, (i >> 1 & 1) as f32 - 0.5, (i >> 2 & 1) as f32 - 0.5) * 0.06).collect();
    let normals = positions.iter().map(|p| (*p - at).normalize()).collect();
    let indices = vec![0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
    let bone = BONES.iter().position(|b| b.0 == "chest").unwrap();
    Part { pieces: vec![Piece { name: "blob".into(), color: [90, 90, 200], positions, normals, indices, weights: Vec::new(), bone, shade: None }], ..Part::default() }
}

#[test]
fn a_part_that_goes_through_the_body_is_named_and_one_beside_it_is_not() {
    let wearer = crate::Wearer::new("standard").unwrap();
    let clip = cut_clip();
    // Clothing buried in the chest.
    let rig = build_rig_with(&spec("standard"), vec![("clothing".into(), "vest".into(), buried_part(&wearer))], 0.012).unwrap();
    let loaded = through_file(&rig, "clash");
    let found = check::posed(&loaded, &clip);
    let issue = found.issues.iter().find(|i| i.code == "part_clash" && i.message.contains("clothing_vest_blob")).unwrap_or_else(|| panic!("{}", found.measures["part_clash"]));
    assert_eq!(issue.level, "error");
    assert!(issue.message.contains("clothing_vest_blob") && issue.message.contains("8 of 8"), "{}", issue.message);
    let entry = found.measures["part_clash"].as_array().unwrap().iter().find(|p| p["part"] == "clothing_vest_blob").unwrap();
    assert!(entry["deepest_mm"].as_f64().unwrap() > 20.0, "{entry}");
    // The same buried box as hair is advice: the head tool's hair rests on the shoulders.
    let rig = build_rig_with(&spec("standard"), vec![("hair".into(), "blob".into(), buried_part(&wearer))], 0.012).unwrap();
    let hair = check::posed(&through_file(&rig, "clash_hair"), &clip);
    assert!(hair.issues.iter().any(|i| i.code == "part_clash" && i.level == "warning" && i.message.contains("hair_blob_blob")));
    // A hat and a cuff, where they belong: nothing.
    let rig = build_rig_with(&spec("standard"), vec![("accessory".into(), "kit".into(), hand_made_part(&wearer))], 0.012).unwrap();
    let fine = check::posed(&through_file(&rig, "clash_fine"), &clip);
    assert!(fine.issues.iter().all(|i| i.code != "part_clash" || i.message.contains("`hair_")), "{}", fine.measures["part_clash"]);
}

/// A band of the wearer's own skin round the chest, `off` out along its normals, on the chest
/// bone and weighted as clothing is: a close top, or with `off` negative, one fitted to a
/// smaller body than this.
fn chest_band(wearer: &crate::Wearer, off: f32) -> Part {
    let chest = wearer.joint("chest").unwrap();
    let (mut positions, mut normals, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for (corners, ns) in wearer.faces() {
        if corners.iter().any(|c| (c.y - chest.y).abs() > 0.05 || c.x.abs() > 0.07) {
            continue;
        }
        for k in 0..3 {
            indices.push(positions.len() as u32);
            positions.push(corners[k] + ns[k] * off);
            normals.push(ns[k]);
        }
    }
    let bone = BONES.iter().position(|b| b.0 == "chest").unwrap();
    let weigh = crate::clothing::skin_weigher(wearer).unwrap();
    let weights = positions.iter().map(|&p| weigh(p)).collect();
    Part { pieces: vec![Piece { name: "band".into(), color: [90, 90, 200], positions, normals, indices, weights, bone, shade: None }], ..Part::default() }
}

#[test]
fn skin_out_through_clothing_is_found_and_a_close_top_is_not() {
    let wearer = crate::Wearer::new("standard").unwrap();
    let rest = |off: f32, name: &str| {
        let rig = build_rig_with(&spec("standard"), vec![("clothing".into(), "top".into(), chest_band(&wearer, off))], 0.012).unwrap();
        let tuck = rig.notes["skin_under_clothing"].clone();
        (check::at_rest(&through_file(&rig, name)), tuck)
    };
    // Lying 4 mm over the skin it was fitted to, as clothing does: nothing.
    let (issues, tuck) = rest(0.004, "skin_close");
    assert!(issues.iter().all(|i| i.code != "skin_showing"), "{:?} {tuck}", errors(&issues));
    // Fitted 12 mm inside: the skin comes out, further than the tuck draws it in.
    let (issues, tuck) = rest(-0.012, "skin_out");
    let found = issues.iter().find(|i| i.code == "skin_showing").unwrap_or_else(|| panic!("{:?} {tuck}", errors(&issues)));
    assert_eq!(found.level, "error");
    assert!(tuck["too_far_to_tuck"].as_u64().unwrap() > 0, "{tuck}");
    // 2 mm inside, a seam: drawn under, and nothing shows.
    let (issues, tuck) = rest(-0.002, "skin_tucked");
    assert!(issues.iter().all(|i| i.code != "skin_showing"), "{:?} {tuck}", errors(&issues));
    assert!(tuck["vertices"].as_u64().unwrap() > 0 && tuck["most_mm"].as_f64().unwrap() <= 6.0, "{tuck}");
}

// ---- The sheet --------------------------------------------------------------------------------

#[test]
fn the_rest_views_are_framed_to_the_body_not_the_arm_span() {
    let l = &fixture().loaded;
    let rest = l.rest().unwrap();
    let (low, high) = pose::rest_frame(l.meshes.iter().flat_map(|m| m.positions.iter().copied()));
    let span = (rest[body::R_HAND].x - rest[body::L_HAND].x).abs();
    assert!(span > 1.0, "a T-pose is as wide as {span}");
    assert!(high.x - low.x < 0.8, "the frame is {} wide", high.x - low.x);
    // The picture is as tall as the figure needs, with a margin, whatever the arms do.
    let view = pose::look(low, high, 0.0, 230, 400);
    let figure = (high.y - low.y) * 2.5;
    assert!(view.half >= figure / 2.0 && view.half < figure / 2.0 * 1.12, "{} for a figure {figure} tall", view.half);
}

#[test]
#[ignore = "writes pictures to look at: ASSEMBLE_OUT=dir"]
fn picture() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let wearer = crate::Wearer::new("standard").unwrap();
    let part = hand_made_part(&wearer);
    let rig = build_rig_with(&spec("standard"), vec![("accessory".into(), "kit".into(), part)], STEP).unwrap();
    let path = out.join("with_part.vrm");
    std::fs::write(&path, vrm::write(&rig).unwrap()).unwrap();
    let loaded = vrm::read(&path).unwrap();
    let clip = clip_of(&loaded, &[&[], &left_arm(Quat::from_rotation_z(-1.0))[..]]);
    std::fs::write(out.join("with_part.sheet.png"), pose::sheet(&rig, &loaded, &[clip]).unwrap().png().unwrap()).unwrap();
}

#[test]
#[ignore = "writes pictures to look at: ASSEMBLE_OUT=dir ASSEMBLE_CLIP=file ASSEMBLE_BODY=preset ASSEMBLE_FRAMES=19,31"]
fn details() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let body = std::env::var("ASSEMBLE_BODY").unwrap_or("standard".into());
    let rig = build_rig(&spec(&body)).unwrap();
    let clip = Clip::parse(&std::fs::read_to_string(std::env::var("ASSEMBLE_CLIP").unwrap()).unwrap()).unwrap();
    // ASSEMBLE_NATIVE=1 draws the native file, with its helper bones.
    let loaded = if std::env::var("ASSEMBLE_NATIVE").is_ok() {
        let path = out.join(format!("details_{body}.glb"));
        std::fs::write(&path, crate::assemble::vrm::write_native(&rig, std::slice::from_ref(&clip)).unwrap()).unwrap();
        crate::assemble::vrm::read(&path).unwrap()
    } else {
        through_file(&rig, &format!("details_{body}"))
    };
    let rest = loaded.rest().unwrap();
    let frames: Vec<usize> = std::env::var("ASSEMBLE_FRAMES").unwrap().split(',').map(|f| f.parse().unwrap()).collect();
    for f in frames {
        let pose = forward(&rest, &clip, f);
        let (neck, hips) = (pose.position[body::NECK], pose.position[body::HIPS]);
        let upper = (vec3(-0.45, neck.y - 0.40, -0.4), vec3(0.45, neck.y + 0.12, 0.4));
        let lower = (vec3(-0.30, hips.y - 0.45, -0.4), vec3(0.30, hips.y + 0.10, 0.4));
        let around = |b: usize| (pose.position[b] - Vec3::splat(0.2), pose.position[b] + Vec3::splat(0.2));
        for (name, focus) in [("upper", upper), ("lower", lower), ("lshoulder", around(body::L_UPPER_ARM)), ("rshoulder", around(body::R_UPPER_ARM))] {
            for yaw in [0.0, 60.0] {
                let image = pose::detail(&rig, &loaded, &clip, f, focus, yaw, 460, 480).unwrap();
                std::fs::write(out.join(format!("{body}_f{f}_{name}_{yaw:.0}.png")), image.png().unwrap()).unwrap();
            }
        }
    }
}

/// Skin through clothing in a written model at rest, or in frame `PART_FRAME` of the clip
/// `PART_CLIP`, printed by where the skin is at rest.
#[test]
#[ignore = "prints what to look at"]
fn skin_out_debug() {
    let l = vrm::read(Path::new(&std::env::var("PART_VRM").unwrap())).unwrap();
    let rest = l.rest().unwrap();
    let pose = match std::env::var("PART_CLIP") {
        Ok(clip) => forward(&rest, &Clip::parse(&std::fs::read_to_string(clip).unwrap()).unwrap(), std::env::var("PART_FRAME").unwrap().parse().unwrap()),
        Err(_) => crate::assemble::pose::Pose { position: rest, rotation: [Quat::IDENTITY; COUNT] },
    };
    let body = l.mesh("body").unwrap();
    let out: Vec<(usize, Vec3, f32)> = check::skin_out(&l, &rest, &pose).into_iter().map(|(i, _, d)| (i, body.positions[i], d)).collect();
    let mut by: std::collections::BTreeMap<String, (usize, f32)> = Default::default();
    for &(_, p, d) in &out {
        let (i, _) = (0..COUNT).map(|i| (i, rest[i].distance(p))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let e = by.entry(NAMES[i].to_string()).or_default();
        e.0 += 1;
        e.1 = e.1.max(d * 1000.0);
    }
    eprintln!("total {}", out.len());
    for (k, v) in by {
        eprintln!("  {k} {} up to {:.1} mm", v.0, v.1);
    }
    // Which part lies under each, and how far.
    let (placed, normals) = skin_mesh(&rest, &pose, body);
    let grids: Vec<(String, check::ClothGrid)> = l
        .meshes
        .iter()
        .filter(|m| check::COVER_KINDS.iter().any(|k| m.name.starts_with(k)))
        .map(|m| {
            let (at, _) = skin_mesh(&rest, &pose, m);
            (m.name.clone(), check::ClothGrid::new(m.indices.chunks(3).map(|t| [at[t[0] as usize], at[t[1] as usize], at[t[2] as usize]]).collect()))
        })
        .collect();
    for &(i, p, d) in out.iter().filter(|o| o.2 > 0.004).take(40) {
        let n = normals[i].normalize_or(Vec3::ZERO);
        let under: Vec<String> = grids.iter().filter_map(|(name, g)| g.hits(placed[i], n, -check::SHOW_REACH.0, 0.0).first().map(|t| format!("{name} {:.0}", t * 1000.0))).collect();
        eprintln!("   {:.3} {:.3} {:.3} {:.1} n {:.2} {:.2} {:.2} under {under:?}", p.x, p.y, p.z, d * 1000.0, n.x, n.y, n.z);
    }
}

// ---- The hands, looked at -------------------------------------------------------------------

/// Finger turns of the right hand for a shape, as the motion tool makes them (`hand.rs`): curl of
/// each digit, thumb first, and fan. Global turns, carried by the hand's own `wrist`.
fn right_fingers(rest: &[Vec3; COUNT], wrist: Quat, curl: [f32; 5], spread: f32) -> Vec<(usize, Quat)> {
    let mut out = Vec::new();
    for digit in 0..5 {
        let (base, axis, angles) = if digit == 0 {
            let along = (rest[body::finger(1, 0, 1)] - rest[body::finger(1, 0, 0)]).normalize();
            (Quat::IDENTITY, along.cross(vec3(0.0, -0.6, 1.0)).normalize(), [35.0f32, 45.0, 60.0])
        } else {
            let fan = [1.0, 0.1, -0.7, -1.5][digit - 1] * spread * 11.0f32;
            (Quat::from_rotation_y(fan.to_radians()), Vec3::NEG_Z, [80.0, 95.0, 70.0])
        };
        let mut total = base;
        for (k, a) in angles.into_iter().enumerate() {
            total *= Quat::from_axis_angle(axis, (a * curl[digit]).to_radians());
            out.push((body::finger(1, digit, k), wrist * total));
        }
    }
    out
}

/// The right hand's poses: name, wrist turn against the forearm, forearm roll, curl, spread.
fn hand_poses() -> Vec<(&'static str, Quat, Quat, [f32; 5], f32)> {
    let d = |a: f32| a.to_radians();
    let relax = [0.2, 0.18, 0.28, 0.36, 0.44];
    vec![
        ("open", Quat::IDENTITY, Quat::IDENTITY, [0.0; 5], 0.1),
        ("relaxed", Quat::IDENTITY, Quat::IDENTITY, relax, 0.0),
        ("spread", Quat::IDENTITY, Quat::IDENTITY, [0.0; 5], 1.0),
        ("fist", Quat::IDENTITY, Quat::IDENTITY, [0.7, 1.0, 1.0, 1.0, 1.0], -0.2),
        ("grip", Quat::IDENTITY, Quat::IDENTITY, [0.55, 0.82, 0.88, 0.93, 0.95], -0.2),
        ("flex70", Quat::from_rotation_z(-d(70.0)), Quat::IDENTITY, relax, 0.0),
        ("extend70", Quat::from_rotation_z(d(70.0)), Quat::IDENTITY, relax, 0.0),
        ("thumbward40", Quat::from_rotation_y(d(40.0)), Quat::IDENTITY, relax, 0.0),
        ("littleward40", Quat::from_rotation_y(-d(40.0)), Quat::IDENTITY, relax, 0.0),
        ("pronate90", Quat::IDENTITY, Quat::from_rotation_x(d(90.0)), relax, 0.0),
        ("wristroll60", Quat::from_rotation_x(d(60.0)), Quat::IDENTITY, relax, 0.0),
    ]
}

/// A one-frame clip of the right hand in pose `i` of `hand_poses`, the arm level.
fn hand_clip(l: &vrm::Loaded, i: usize) -> Clip {
    let rest = l.rest().unwrap();
    let (name, wrist, roll, curl, spread) = hand_poses()[i];
    let hand = roll * wrist;
    let mut turns = vec![(body::R_LOWER_ARM, roll), (body::R_HAND, hand)];
    turns.extend(right_fingers(&rest, hand, curl, spread));
    let mut clip = clip_of(l, &[&turns[..]]);
    // The stick of the sheet lies across the palm, as a sword's grip does; only the grip has one.
    clip.check[0][3..6].copy_from_slice(&(hand * vec3(0.0, 0.26, -0.97).normalize()).to_array());
    if name != "grip" {
        clip.check.clear();
    }
    clip
}

#[test]
#[ignore = "writes pictures of the right hand on a clip: ASSEMBLE_OUT=dir ASSEMBLE_CLIP=file ASSEMBLE_PART=weapon.toml ASSEMBLE_FRAMES=a,b"]
fn hand_on_clip() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let clip = Clip::parse(&std::fs::read_to_string(std::env::var("ASSEMBLE_CLIP").unwrap()).unwrap()).unwrap();
    let mut s = spec("standard");
    s.parts = vec![PathBuf::from(std::env::var("ASSEMBLE_PART").unwrap())];
    let rig = build_rig_mounted(&s, Vec::new(), STEP, Some(&clip)).unwrap();
    let loaded = through_file(&rig, "hand_on_clip");
    let rest = loaded.rest().unwrap();
    let frames: Vec<usize> = std::env::var("ASSEMBLE_FRAMES").unwrap().split(',').map(|f| f.parse().unwrap()).collect();
    for f in frames {
        let pose = forward(&rest, &clip, f);
        let centre = pose.position[body::R_HAND] + pose.rotation[body::R_HAND] * vec3(0.05, 0.0, 0.0);
        let close = (centre - Vec3::splat(0.08), centre + Vec3::splat(0.08));
        let mut strip = Image::new(4 * 362, 360, [196, 199, 210]);
        for (k, view) in [(0.0, 0.0), (60.0, 20.0), (-60.0, 20.0), (180.0, 30.0)].into_iter().enumerate() {
            strip.blit(&pose::detail_from(&rig, &loaded, &clip, f, close, view, 360, 360).unwrap(), k * 362, 0);
        }
        std::fs::write(out.join(format!("clip_f{f}.png")), strip.png().unwrap()).unwrap();
        // The game's camera: high and far, the whole figure about 150 pixels tall.
        let all: Vec<Vec3> = loaded.meshes.iter().flat_map(|m| skin_mesh(&rest, &pose, m).0).collect();
        let (low, high) = all.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)));
        let game = pose::detail_from(&rig, &loaded, &clip, f, (low, high), (20.0, 35.0), 120, 180).unwrap();
        std::fs::write(out.join(format!("game_f{f}.png")), game.png().unwrap()).unwrap();
    }
}

#[test]
#[ignore = "writes pictures of the hands: ASSEMBLE_OUT=dir [ASSEMBLE_BODY=preset]"]
fn hand_pictures() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let body = std::env::var("ASSEMBLE_BODY").unwrap_or("standard".into());
    let rig = build_rig(&spec(&body)).unwrap();
    let loaded = through_file(&rig, &format!("hands_{body}"));
    let rest = loaded.rest().unwrap();
    // Back (from above), palm (from below), thumb side (from the front), blade (from behind), tip.
    let views = [(0.0, 89.0), (0.0, -89.0), (0.0, 0.0), (180.0, 0.0), (-90.0, 0.0)];
    let size = 220;
    let poses = hand_poses();
    let mut grid = Image::new(views.len() * (size + 2), poses.len() * (size + 2), [196, 199, 210]);
    for (row, (name, ..)) in poses.iter().enumerate() {
        let clip = hand_clip(&loaded, row);
        let pose = forward(&rest, &clip, 0);
        let centre = pose.position[body::R_HAND] + pose.rotation[body::R_HAND] * vec3(0.05, 0.0, 0.0);
        let focus = (centre - Vec3::splat(0.11), centre + Vec3::splat(0.11));
        for (column, view) in views.into_iter().enumerate() {
            let image = pose::detail_from(&rig, &loaded, &clip, 0, focus, view, size, size).unwrap();
            grid.blit(&image, column * (size + 2), row * (size + 2));
        }
        // Close: the back three-quarters from above, the thumb's side, the palm from below.
        let close = (centre - Vec3::splat(0.075), centre + Vec3::splat(0.075));
        let mut strip = Image::new(3 * 362, 360, [196, 199, 210]);
        for (k, view) in [(25.0, 35.0), (-20.0, -10.0), (30.0, -55.0)].into_iter().enumerate() {
            strip.blit(&pose::detail_from(&rig, &loaded, &clip, 0, close, view, 360, 360).unwrap(), k * 362, 0);
        }
        std::fs::write(out.join(format!("{body}_{name}.png")), strip.png().unwrap()).unwrap();
    }
    std::fs::write(out.join(format!("{body}_hands.png")), grid.png().unwrap()).unwrap();
    // The wrist's volume: the skin within 2 cm of the joint, its distance from the forearm and
    // hand bones (the two segments meeting at the wrist), posed against rest; the 5th percentile.
    let mesh = loaded.mesh("body").unwrap();
    let wrist = rest[body::R_HAND];
    let near: Vec<usize> = (0..mesh.positions.len()).filter(|&i| mesh.positions[i].distance(wrist) < 0.02 && mesh.positions[i].x > 0.0).collect();
    let bones = |p: Vec3, pose: &pose::Pose| {
        let seg = |a: Vec3, b: Vec3| {
            let t = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t)
        };
        seg(pose.position[body::R_LOWER_ARM], pose.position[body::R_HAND]).min(seg(pose.position[body::R_HAND], pose.position[body::finger(1, 2, 0)]))
    };
    let mut kept = String::new();
    for (row, (name, ..)) in poses.iter().enumerate() {
        let pose = forward(&rest, &hand_clip(&loaded, row), 0);
        let still = forward(&rest, &clip_of(&loaded, &[&[]]), 0);
        let (placed, _) = skin_mesh(&rest, &pose, mesh);
        let mut ratios: Vec<f32> = near.iter().map(|&i| bones(placed[i], &pose) / bones(mesh.positions[i], &still).max(1e-4)).collect();
        ratios.sort_by(f32::total_cmp);
        kept += &format!("{name}: wrist skin kept {:.2} (5th percentile), {:.2} least\n", ratios[ratios.len() / 20], ratios[0]);
    }
    std::fs::write(out.join(format!("{body}_wrist.txt")), kept).unwrap();
    let mut all = hand_clip(&loaded, 0);
    for i in 1..poses.len() {
        let c = hand_clip(&loaded, i);
        all.rotations.extend(c.rotations);
        all.hips.extend(c.hips);
        all.check.extend(c.check);
    }
    let judged = check::posed(&loaded, &all);
    let text = judged.issues.iter().map(|i| format!("{}: {}\n", i.code, i.message)).collect::<String>();
    std::fs::write(out.join(format!("{body}_issues.txt")), text + &serde_json::to_string_pretty(&judged.measures).unwrap()).unwrap();
}

// ---- The weapon in the hand -------------------------------------------------------------------

/// The long katana example, built for the standard body.
fn katana_part() -> (String, String, Part) {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon/long_katana.toml")).unwrap();
    crate::make_part(&text, "standard").unwrap()
}

/// A level cut: the right arm sweeps from the right across to the front-left, the blade held
/// forward from the fist at 15 degrees of lean, as the motion tool holds one, its edge on the
/// knuckle side, written into the clip the way the tool writes it.
fn level_cut(l: &vrm::Loaded) -> Clip {
    let point = vec3(15f32.to_radians().sin(), 0.0, -15f32.to_radians().cos());
    let edge = Quat::from_rotation_arc(Vec3::NEG_Z, point) * Vec3::X;
    let frames: Vec<Vec<(usize, Quat)>> = (0..13)
        .map(|i| {
            let q = Quat::from_rotation_y(0.9 - 0.15 * i as f32);
            let mut turns = vec![(body::R_UPPER_ARM, q), (body::R_LOWER_ARM, q), (body::R_HAND, q)];
            turns.extend((0..5).flat_map(|d| (0..3).map(move |j| (body::finger(1, d, j), q))));
            turns
        })
        .collect();
    let refs: Vec<&[(usize, Quat)]> = frames.iter().map(|f| &f[..]).collect();
    let mut clip = clip_of(l, &refs);
    for (f, c) in clip.check.iter_mut().enumerate() {
        let along = clip.rotations[f][body::R_HAND] * point;
        c[3..].copy_from_slice(&along.to_array());
    }
    clip.edge = clip.rotations.iter().map(|r| r[body::R_HAND] * edge).collect();
    clip.grip = Some((point, edge));
    clip.hits = vec![6.0 / 60.0];
    clip
}

#[test]
fn the_katana_is_mounted_with_its_edge_where_the_clip_turns_it() {
    // Mounted by the clip's own account of the grip, the drawn edge (the convex side of the
    // curve) faces where the motion tool's edge does in every frame, and leads the cut. The
    // mount once took the back of the hand for the knuckles: a quarter turn off, the flat led.
    let base = &fixture().loaded;
    let clip = level_cut(base);
    let rig = build_rig_mounted(&spec("standard"), vec![katana_part()], 0.012, Some(&clip)).unwrap();
    let loaded = through_file(&rig, "katana_mount");
    let (_, edge) = check::drawn_blade(&loaded).expect("a blade on the right hand");
    let (issues, m) = check::weapon_edge(&loaded, &clip);
    assert!(issues.is_empty(), "{:?} {m}", codes(&issues));
    // Measured on the skinned blade in every frame: its convex side and its edge band (the
    // side opposite the mune) both face the clip's edge.
    assert_eq!(m["frames_measured"].as_u64().unwrap() as usize, clip.rotations.len(), "{m}");
    assert!(m["edge_off_clip_max_deg"]["degrees"].as_f64().unwrap() < 5.0, "{m}");
    assert!(m["edge_band_off_clip_max_deg"]["degrees"].as_f64().unwrap() < 10.0, "{m}");
    let lead = m["hits"][0]["edge_to_travel_deg"].as_f64().unwrap();
    assert!(lead < 25.0, "the edge is {lead} degrees off the travel: {m}");
    // At rest the edge faces the knuckles, the hand's +X, nearly across the blade.
    assert!(edge.x > 0.9, "{edge}");
    // The stand-in bar is for models without a weapon: this one draws its own.
    assert!(pose::holds_weapon(&loaded) && !pose::holds_weapon(base));
    // And the check finds a weapon turned a quarter round in the hand.
    let mut turned = clip.clone();
    turned.edge = clip.rotations.iter().map(|r| r[body::R_HAND] * Vec3::Y).collect();
    let (issues, _) = check::weapon_edge(&loaded, &turned);
    assert_eq!(codes(&issues), ["edge_mount"]);
    // And one rolled half round, the mune leading.
    let mut rolled = clip.clone();
    rolled.edge = clip.edge.iter().map(|e| -*e).collect();
    let (issues, _) = check::weapon_edge(&loaded, &rolled);
    assert_eq!(codes(&issues), ["edge_mount"]);
}

#[test]
fn the_drawn_edge_of_a_curved_blade_is_its_convex_side() {
    let rig = build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap();
    let mut loaded = through_file(&rig, "katana_edge");
    let (tip, band) = check::drawn_blade(&loaded).unwrap();
    // Without the edge band, the curve alone says the same.
    loaded.meshes.retain(|m| !(m.name.contains("_blade_") && m.name.ends_with("_edge")));
    let (_, curve) = check::drawn_blade(&loaded).unwrap();
    assert!(band.angle_between(curve).to_degrees() < 10.0, "{band} {curve}");
    assert!(tip.distance(rig.joints[body::R_HAND]) > 0.9);
}

#[test]
fn a_character_never_carries_the_weapons_frame_arrows() {
    // `show_frame` puts the point, edge and flat arrows into the weapon part's own model; the
    // character built from it is drawn in the game, so they stay out of it.
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon/long_katana.toml")).unwrap();
    let shown = crate::make_part(&text.replacen("[weapon]", "[weapon]\nshow_frame = true", 1), "standard").unwrap();
    assert!(shown.2.pieces.iter().any(|p| p.name.starts_with("frame_")), "the part's own model has them");
    let count = |rig: &Rig| rig.surfaces.iter().filter(|s| s.name.starts_with("weapon_")).map(|s| s.positions.len()).sum::<usize>();
    let plain = build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap();
    let with = build_rig_with(&spec("standard"), vec![shown], 0.012).unwrap();
    assert_eq!(count(&with), count(&plain));
    assert!(with.surfaces.iter().all(|s| !s.name.contains("frame_")));
}

#[test]
fn a_piece_written_twice_beside_itself_is_found_and_repeats_are_not() {
    // A ghost blade 4 cm off the real one. Fingers side by side, the two faces of a sheet and
    // bands spaced along a scabbard are copies too, and are not reported.
    let rig = build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap();
    let mut loaded = through_file(&rig, "doubled");
    assert!(!codes(&check::at_rest(&loaded)).contains(&"doubled_mesh"), "{:?}", errors(&check::at_rest(&loaded)));
    let w = loaded.meshes.iter().position(|m| m.name.contains("_blade_blade")).unwrap();
    let m = &mut loaded.meshes[w];
    let n = m.positions.len() as u32;
    let copy: Vec<Vec3> = m.positions.iter().map(|p| *p + vec3(0.0, 0.04, 0.0)).collect();
    m.positions.extend(copy);
    m.normals.extend(m.normals.clone());
    m.uvs.extend(m.uvs.clone());
    m.joints.extend(m.joints.clone());
    m.weights.extend(m.weights.clone());
    let more: Vec<u32> = m.indices.iter().map(|i| i + n).collect();
    m.indices.extend(more);
    let issues = check::at_rest(&loaded);
    assert!(issues.iter().any(|i| i.code == "doubled_mesh" && i.message.contains("_blade_blade")), "{:?}", errors(&issues));
}

#[test]
fn the_worn_scabbard_and_the_held_grip_stay_out_of_the_body_with_the_arms_down() {
    // The scabbard was fitted to the mannequin with its hand hanging at the hip, which hid the
    // hip: its mouth band sank 15 mm into this body. And with straight fingers round it, the
    // grip in the hand was called a clash.
    let rig = build_rig_with(&spec("standard"), vec![crate::make_part(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon/katana.toml")).unwrap(), "standard").unwrap()], 0.012).unwrap();
    let loaded = through_file(&rig, "arms_down");
    let frames: Vec<Vec<(usize, Quat)>> = (0..30)
        .map(|f| {
            let k = (f as f32 / 29.0) * 72f32.to_radians();
            let mut t = left_arm(Quat::from_rotation_z(k));
            t.extend([body::R_UPPER_ARM, body::R_LOWER_ARM, body::R_HAND].map(|b| (b, Quat::from_rotation_z(-k))));
            t.extend((0..15).map(|i| (body::finger(1, i / 3, i % 3), Quat::from_rotation_z(-k))));
            t
        })
        .collect();
    let refs: Vec<&[(usize, Quat)]> = frames.iter().map(|f| &f[..]).collect();
    let clip = clip_of(&loaded, &refs);
    let (issues, table) = check::clash(&loaded, &loaded.rest().unwrap(), &clip);
    let weapon: Vec<_> = issues.iter().filter(|i| i.message.contains("`weapon_")).map(|i| &i.message).collect();
    assert!(weapon.is_empty(), "{weapon:?} {table}");
}

#[test]
fn a_clip_compiled_for_a_shorter_handle_is_told_to_use_the_weapon_she_holds() {
    // The long katana's handle is about 32 cm; a clip compiled with the motion tool's default
    // 16 cm leaves its pommel in her belly while its own checks see nothing.
    let rig = build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap();
    let block = rig.notes["weapon_toml"].as_str().expect("the weapon's block for the motion tool");
    let table: toml::Table = block.parse().unwrap();
    let handle = table["weapon"]["handle"].as_float().unwrap() as f32;
    let length = table["weapon"]["length"].as_float().unwrap() as f32;
    assert!(handle > 0.28 && length > 0.95, "{block}");
    let loaded = through_file(&rig, "weapon_size");
    let mut clip = level_cut(&loaded);
    clip.held = Some((0.82, 0.16));
    let (issues, m) = check::weapon_size(&loaded, &clip);
    assert_eq!(codes(&issues), ["weapon_size"], "{m}");
    clip.held = Some((length, handle));
    let (issues, m) = check::weapon_size(&loaded, &clip);
    assert!(issues.is_empty(), "the drawn weapon is the one the part says: {m}");
}

// ---- The scabbard -----------------------------------------------------------------------------

#[test]
fn the_saya_mouth_stays_out_of_the_fold_of_a_raised_thigh_and_inside_the_hanging_arm() {
    // In a tucked jump or a deep lunge the left thigh comes up to the belly. A mouth low at the
    // front of the waist sat in that fold, where no spring can move it (a spring turns about its
    // root): its bands went 50 to 70 mm into the thigh in the aerial, iai and launcher clips.
    // Pushed out beside the hip instead, the hanging arm went through it. High at the front of the
    // waist it clears both.
    for part in [katana_part(), crate::make_part(&std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon/katana.toml")).unwrap(), "standard").unwrap()] {
        let rig = build_rig_with(&spec("standard"), vec![part], 0.012).unwrap();
        let loaded = through_file(&rig, "tuck");
        let s = &loaded.swinging[0];
        let hip = loaded.rest().unwrap()[body::L_UPPER_LEG];
        assert!(s.at.y > hip.y + 0.15 && s.at.x > -0.15 && s.at.z < -0.1, "mouth {} hip joint {hip}", s.at);
        let tuck: Vec<Vec<(usize, Quat)>> = (0..30)
            .map(|i| {
                let k = (i as f32 / 20.0).min(1.0);
                vec![(body::L_UPPER_LEG, Quat::from_rotation_x(1.9 * k)), (body::L_LOWER_LEG, Quat::from_rotation_x(1.9 * k) * Quat::from_rotation_x(-2.2 * k))]
            })
            .collect();
        let refs: Vec<&[(usize, Quat)]> = tuck.iter().map(|f| &f[..]).collect();
        let (issues, table) = check::clash(&loaded, &loaded.rest().unwrap(), &clip_of(&loaded, &refs));
        assert!(!issues.iter().any(|i| i.message.contains("_worn")), "{table}");
    }
}

#[test]
fn skin_out_of_cloth_that_does_not_bend_with_it_is_found_in_motion() {
    // A close top bends with the skin under it: nothing, still or turning. The same top held by
    // the hips alone stays behind as the chest turns, and the chest comes out through it.
    let wearer = crate::Wearer::new("standard").unwrap();
    let rig = build_rig_with(&spec("standard"), vec![("clothing".into(), "top".into(), chest_band(&wearer, 0.004))], 0.012).unwrap();
    let good = through_file(&rig, "skin_posed");
    let turn = [(body::SPINE, Quat::from_rotation_y(0.35)), (body::CHEST, Quat::from_rotation_y(0.35)), (body::UPPER_CHEST, Quat::from_rotation_y(0.2))];
    let clip = clip_of(&good, &[&[], &turn[..]]);
    let fine = check::posed(&good, &clip);
    assert!(fine.issues.iter().all(|i| i.code != "skin_showing"), "{}", fine.measures["skin_showing_posed"]);
    let mut stiff = good.clone();
    let band = stiff.meshes.iter_mut().find(|m| m.name.starts_with("clothing_")).unwrap();
    for v in 0..band.positions.len() {
        band.joints[v] = [body::HIPS, 0, 0, 0];
        band.weights[v] = [1.0, 0.0, 0.0, 0.0];
    }
    let found = check::posed(&stiff, &clip);
    let issue = found.issues.iter().find(|i| i.code == "skin_showing").unwrap_or_else(|| panic!("{}", found.measures["skin_showing_posed"]));
    assert!(issue.level == "error" && issue.message.contains("frame 1"), "{}", issue.message);
}

#[test]
fn height_scales_the_figure_and_is_read_from_the_file() {
    let rig = build_rig(&Spec { height: Some(1.5), ..spec("standard") }).unwrap();
    let top = rig.surfaces.iter().filter(|s| s.name == "body" || s.name == "head").flat_map(|s| s.positions.iter().map(|p| p.y)).fold(f32::MIN, f32::max);
    assert!((top - 1.5).abs() < 0.03, "top of the head at {top}");
    assert!(check::at_rest(&through_file(&rig, "height")).iter().all(|i| i.level != "error"));
    let read = parse_spec("name = \"a\"\nhead = \"h.toml\"\nbody = \"standard\"\nheight = 1.62", Path::new(".")).unwrap();
    assert_eq!(read.height, Some(1.62));
    assert!(parse_spec("name = \"a\"\nhead = \"h.toml\"\nbody = \"standard\"\nheight = 3", Path::new(".")).is_err());
}

/// The left shoulder twisted about the upper arm by several amounts, drawn close, with what
/// `collapse` measures there.
#[test]
#[ignore = "writes pictures to look at: ASSEMBLE_OUT=dir"]
fn twist_pictures() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let rig = build_rig(&spec("standard")).unwrap();
    let l = through_file(&rig, "twist");
    let rest = l.rest().unwrap();
    for angle in [1.5f32, 2.5, 3.0, 3.14] {
        let twist = left_arm(Quat::from_rotation_x(angle));
        let clip = clip_of(&l, &[&[], &twist[..]]);
        let found = check::posed(&l, &clip);
        eprintln!("twist {angle}: kept {} crease {} issues {:?}", found.measures["skin_kept_near_joint"][0], found.measures["crease_deg"][0], errors(&found.issues));
        let pose = forward(&rest, &clip, 1);
        let c = pose.position[body::L_UPPER_ARM];
        for yaw in [0.0, 60.0] {
            let image = pose::detail(&rig, &l, &clip, 1, (c - Vec3::splat(0.17), c + Vec3::splat(0.17)), yaw, 460, 480).unwrap();
            std::fs::write(out.join(format!("twist_{angle:.2}_{yaw:.0}.png")), image.png().unwrap()).unwrap();
        }
    }
}

/// The shoulder handed from trunk to arm at one line, beside the body as built, in the cut's
/// frames: `ASSEMBLE_OUT=<dir>`.
#[test]
#[ignore]
fn fold_pictures() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let rig = build_rig(&spec("standard")).unwrap();
    let good = through_file(&rig, "fold_good");
    let rest = good.rest().unwrap();
    let mut broken = good.clone();
    let mesh = body_mesh(&mut broken);
    for v in 0..mesh.positions.len() {
        let p = mesh.positions[v];
        let sh = rest[body::L_UPPER_ARM].x.abs();
        if p.x.abs() > sh - 0.2 && p.x.abs() < sh + 0.2 && p.y > rest[body::CHEST].y - 0.05 && p.y < rest[body::L_UPPER_ARM].y + 0.12 && mesh.joints[v][0] < body::BODY && mesh.weights[v][0] > 0.0 {
            let ramp = tametsume_character::curve::smooth(sh - 0.004, sh + 0.004, p.x.abs());
            let arm = if p.x < 0.0 { body::L_UPPER_ARM } else { body::R_UPPER_ARM };
            let mut to: Vec<(usize, f32)> = trunk_part(mesh, v).into_iter().map(|b| (b.0, b.1 * (1.0 - ramp))).collect();
            to.push((arm, ramp));
            bind(mesh, v, &to);
        }
    }
    let clip = cut_clip();
    for (name, l) in [("good", &good), ("broken", &broken)] {
        let found = check::posed(l, &clip);
        eprintln!("{name}: crease {}", found.measures["crease_deg"][0]);
        for frame in 0..clip.rotations.len() {
            let pose = forward(&rest, &clip, frame);
            let c = pose.position[body::L_UPPER_ARM];
            for yaw in [0.0, 90.0] {
                let image = pose::detail(&rig, l, &clip, frame, (c - Vec3::splat(0.17), c + Vec3::splat(0.17)), yaw, 360, 380).unwrap();
                std::fs::write(out.join(format!("fold_{name}_{frame}_{yaw:.0}.png")), image.png().unwrap()).unwrap();
            }
        }
    }
}

/// A close look at one frame of a clip on a character file, round one joint, from four sides:
/// `PART_TOML`, `PART_CLIP`, `PART_FRAME`, `PART_JOINT` (an index into the skeleton) and
/// `ASSEMBLE_OUT`.
#[test]
#[ignore = "draws what to look at"]
fn posed_detail() {
    let var = |k: &str| std::env::var(k).unwrap();
    let path = PathBuf::from(var("PART_TOML"));
    let spec = parse_spec(&std::fs::read_to_string(&path).unwrap(), path.parent().unwrap()).unwrap();
    let rig = build_rig(&spec).unwrap();
    let l = through_file(&rig, "posed_detail");
    let clip = Clip::parse(&std::fs::read_to_string(var("PART_CLIP")).unwrap()).unwrap();
    let frame: usize = var("PART_FRAME").parse().unwrap();
    let joint: usize = var("PART_JOINT").parse().unwrap();
    let rest = l.rest().unwrap();
    let pose = forward(&rest, &clip, frame);
    let c = pose.position[joint];
    let out = PathBuf::from(var("ASSEMBLE_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    for yaw in [0.0f32, 90.0, 180.0, 270.0] {
        let image = pose::detail(&rig, &l, &clip, frame, (c - Vec3::splat(0.2), c + Vec3::splat(0.2)), yaw, 400, 400).unwrap();
        std::fs::write(out.join(format!("detail_{frame}_{joint}_{yaw:.0}.png")), image.png().unwrap()).unwrap();
    }
}

/// The gap between the thighs from the front, the body as built and with the crotch held by the
/// hips, in the cut and the lunge: `ASSEMBLE_OUT=<dir>`.
#[test]
#[ignore = "draws what to look at"]
fn crotch_pictures() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let rig = build_rig(&spec("standard")).unwrap();
    let good = through_file(&rig, "crotch_good");
    let rest = good.rest().unwrap();
    let shelf = crotch_shelf(&good);
    for (clip_name, clip) in [("cut", cut_clip()), ("lunge", lunge_clip())] {
        for (name, l) in [("good", &good), ("shelf", &shelf)] {
            for frame in 0..clip.rotations.len() {
                let pose = forward(&rest, &clip, frame);
                let c = pose.position[body::HIPS] - Vec3::Y * 0.25;
                let image = pose::detail(&rig, l, &clip, frame, (c - Vec3::splat(0.4), c + Vec3::splat(0.4)), 0.0, 360, 360).unwrap();
                std::fs::write(out.join(format!("{clip_name}_{name}_{frame}.png")), image.png().unwrap()).unwrap();
            }
        }
    }
}

#[test]
fn the_scabbard_swings_from_the_hip_and_out_of_the_way_of_a_back_kick() {
    // Once it rode the hips rigidly: a leg kicked back went through it, and a crouch raised it
    // behind like a pole. Now it hangs from a bone of its own, a VRM spring bone, kept off the legs.
    let rig = build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap();
    let loaded = through_file(&rig, "scabbard");
    assert_eq!(loaded.swinging.len(), 1);
    let s = &loaded.swinging[0];
    assert_eq!((s.name.as_str(), s.parent), ("J_Sec_L_Scabbard", body::HIPS));
    assert!(s.colliders.len() >= 6 && s.spring.stiffness > 0.0);
    // A katana through the belt: the mouth in front at the left of the waist, the saya down and
    // back at about 45 degrees past the left hip.
    let way = (s.end - s.at).normalize();
    assert!(s.at.x < -0.05 && s.at.x > -0.2 && s.at.z < -0.02, "{s:?}");
    assert!(way.y < -0.55 && way.y > -0.85 && way.z > 0.45 && way.x < 0.0, "{way} {s:?}");
    let worn: Vec<_> = loaded.meshes.iter().filter(|m| m.name.ends_with("_worn")).collect();
    assert!(!worn.is_empty() && worn.iter().all(|m| m.swing == Some(0)));
    assert!(check::weights(&loaded).is_empty());
    // The left leg kicked back and out across the saya, then the hips pitched forward into a crouch.
    let frames: Vec<Vec<(usize, Quat)>> = (0..40)
        .map(|i| {
            let k = (i as f32 / 20.0).min(1.0);
            let kick = Quat::from_rotation_x(-1.0 * k) * Quat::from_rotation_z(-0.7 * k);
            let mut turns = vec![(body::L_UPPER_LEG, kick), (body::L_LOWER_LEG, kick), (body::L_FOOT, kick), (body::L_TOE, kick)];
            if i >= 30 {
                turns = vec![(body::HIPS, Quat::from_rotation_x(-0.6))];
            }
            turns
        })
        .collect();
    let refs: Vec<&[(usize, Quat)]> = frames.iter().map(|f| &f[..]).collect();
    let clip = clip_of(&loaded, &refs);
    let swung = swing::track(&loaded, &clip);
    let rigid = vec![vec![Quat::IDENTITY; clip.rotations.len()]];
    let cm = |track: &[Vec<Quat>], key: &str| swing::measures(&loaded, &clip, track)[0][key]["cm"].as_f64().unwrap();
    assert!(cm(&rigid, "leg_clearance_cm") < -3.0, "the kick goes through a rigid scabbard: {}", swing::measures(&loaded, &clip, &rigid));
    assert!(cm(&swung, "leg_clearance_cm") > -1.0, "{}", swing::measures(&loaded, &clip, &swung));
    assert!(cm(&swung, "lowest_end_cm") > 0.0, "never under the floor: {}", swing::measures(&loaded, &clip, &swung));
    // Crouched, it hangs: its end is lower than if it had pitched up with the hips.
    let end_at = |track: &[Vec<Quat>], f: usize| {
        let rest = loaded.rest().unwrap();
        let pose = forward(&rest, &clip, f);
        let mut all: Vec<_> = loaded.meshes.iter().map(|m| skin_mesh(&rest, &pose, m)).collect();
        let turns: Vec<Quat> = track.iter().map(|t| t[f]).collect();
        swing::apply(&loaded, &rest, &pose, &turns, &mut all);
        let k = loaded.meshes.iter().position(|m| m.name == worn[0].name).unwrap();
        all[k].0.iter().map(|p| p.y).fold(f32::MAX, f32::min)
    };
    assert!(end_at(&swung, 39) < end_at(&rigid, 39) - 0.05, "{} {}", end_at(&swung, 39), end_at(&rigid, 39));
    // The sheet draws it swung, and the check reports it.
    let found = check::posed(&loaded, &clip);
    assert!(found.measures["swinging"][0]["swing_max_deg"]["degrees"].as_f64().unwrap() > 5.0, "{}", found.measures["swinging"]);
}


// ---- The native file ----------------------------------------------------------------------------

#[test]
fn the_native_file_keeps_the_shoulder_full_where_the_vrm_folds_it() {
    let rig = build_rig(&spec("standard")).unwrap();
    let vrm_loaded = through_file(&rig, "native_vrm");
    // The left arm raised well over the head.
    let up = Quat::from_rotation_z(-1.4);
    let mut turns = left_arm(up);
    turns.push((body::L_SHOULDER, Quat::from_rotation_z(-0.5)));
    let clip = clip_of(&vrm_loaded, &[&[], &turns[..]]);
    let path = scratch("native").join("model.glb");
    std::fs::write(&path, vrm::write_native(&rig, std::slice::from_ref(&clip)).unwrap()).unwrap();
    let native = vrm::read(&path).unwrap();
    // The file: helper bones and an animation of every bone; the VRM has neither.
    let glb = tametsume_character::glb::Glb::read(&path).unwrap();
    let names: Vec<&str> = glb.list("nodes").iter().filter_map(|n| n["name"].as_str()).collect();
    assert!(body::HELPERS.iter().all(|h| names.contains(&h.name)));
    assert!(glb.list("animations")[0]["channels"].as_array().unwrap().len() > COUNT);
    assert!(vrm_loaded.nodes.iter().all(|n| !n.name.starts_with("J_Adj")));
    // The skin round the arm's root, posed: how thick it stays across the arm.
    let rest = vrm_loaded.rest().unwrap();
    let pose = forward(&rest, &clip, 1);
    let thickness = |l: &vrm::Loaded| {
        let body = l.mesh("body").unwrap();
        let (joint, elbow) = (pose.position[body::L_UPPER_ARM], pose.position[body::L_LOWER_ARM]);
        let axis = (elbow - joint).normalize();
        let mut spread = (f32::MAX, f32::MIN);
        for i in 0..body.positions.len() {
            let along = (body.positions[i] - rest[body::L_UPPER_ARM]).dot(Vec3::X * rest[body::L_UPPER_ARM].x.signum());
            let r = body.positions[i] - rest[body::L_UPPER_ARM];
            if !(0.03..0.07).contains(&along) || r.y.abs() > 0.06 || r.z.abs() > 0.06 {
                continue;
            }
            let p = super::pose::skin_vertex(&rest, &pose, body.joints[i], body.weights[i], body.positions[i], body.normals[i]).0;
            let off = p - joint;
            let across = (off - axis * off.dot(axis)).dot(Vec3::X * rest[body::L_UPPER_ARM].x.signum());
            spread = (spread.0.min(across), spread.1.max(across));
        }
        spread.1 - spread.0
    };
    let (folded, full) = (thickness(&vrm_loaded), thickness(&native));
    eprintln!("arm root across: native {full:.3} m, vrm {folded:.3} m");
    assert!(full > folded * 1.05, "native {full:.3} m, vrm {folded:.3} m");
}

#[test]
#[ignore = "prints how far the clips roll each arm part: ASSEMBLE_CLIPS=dir"]
fn arm_rolls() {
    let rig = build_rig(&spec("standard")).unwrap();
    let rest = rig.joints;
    let roll = |q: Quat, axis: Vec3| {
        let along = Vec3::new(q.x, q.y, q.z).dot(axis);
        (2.0 * along.atan2(q.w)).to_degrees().abs().min(360.0 - (2.0 * along.atan2(q.w)).to_degrees().abs())
    };
    for entry in std::fs::read_dir(std::env::var("ASSEMBLE_CLIPS").unwrap()).unwrap() {
        let path = entry.unwrap().path();
        if !path.to_string_lossy().ends_with(".clip.json") {
            continue;
        }
        let Ok(clip) = Clip::parse(&std::fs::read_to_string(&path).unwrap()) else { continue };
        let mut most = [0.0f32; 4];
        for r in &clip.rotations {
            for (k, (s, u, l, h)) in [(body::L_SHOULDER, body::L_UPPER_ARM, body::L_LOWER_ARM, body::L_HAND), (body::R_SHOULDER, body::R_UPPER_ARM, body::R_LOWER_ARM, body::R_HAND)].into_iter().enumerate() {
                let up = (rest[l] - rest[u]).normalize();
                let fore = (rest[h] - rest[l]).normalize();
                most[k * 2] = most[k * 2].max(roll(r[s].inverse() * r[u], up));
                most[k * 2 + 1] = most[k * 2 + 1].max(roll(r[u].inverse() * r[h], fore));
            }
        }
        eprintln!("{:40} upper L {:5.0} fore L {:5.0} | upper R {:5.0} fore R {:5.0}", path.file_name().unwrap().to_string_lossy(), most[0], most[1], most[2], most[3]);
    }
}

/// A level left arm rolled about its length: the upper arm `upper` degrees, the forearm half way
/// to the hand and the hand `hand` degrees past the upper arm, as the motion tool shares a roll.
fn rolled_arm(l: &vrm::Loaded, upper: f32, hand: f32) -> Clip {
    let rest = l.rest().unwrap();
    let axis = (rest[body::L_LOWER_ARM] - rest[body::L_UPPER_ARM]).normalize();
    let q = |a: f32| Quat::from_axis_angle(axis, a.to_radians());
    let mut turns = vec![(body::L_UPPER_ARM, q(upper)), (body::L_LOWER_ARM, q(upper + hand * 0.5)), (body::L_HAND, q(upper + hand))];
    turns.extend((0..15).map(|i| (body::BODY + i, q(upper + hand))));
    clip_of(l, &[&[], &turns[..]])
}

/// The narrowest width, metres, of the posed left arm's skin across its length, over the
/// vertices whose rest place lies between `from` and `to` along the arm from the shoulder joint.
fn arm_width(l: &vrm::Loaded, clip: &Clip, from: f32, to: f32) -> f32 {
    let rest = l.rest().unwrap();
    let pose = forward(&rest, clip, 1);
    let body = l.mesh("body").unwrap();
    let axis = (rest[body::L_HAND] - rest[body::L_UPPER_ARM]).normalize();
    let mut extent = [(f32::MAX, f32::MIN); 12];
    for i in 0..body.positions.len() {
        let r = body.positions[i] - rest[body::L_UPPER_ARM];
        let along = r.dot(axis);
        if !(from..to).contains(&along) || (r - axis * along).length() > 0.07 {
            continue;
        }
        let p = super::pose::skin_vertex(&rest, &pose, body.joints[i], body.weights[i], body.positions[i], body.normals[i]).0;
        let off = p - pose.position[body::L_UPPER_ARM];
        for (k, e) in extent.iter_mut().enumerate() {
            let a = k as f32 * std::f32::consts::PI / 12.0;
            let d = Vec3::Y * a.cos() + Vec3::Z * a.sin();
            let v = off.dot(d);
            *e = (e.0.min(v), e.1.max(v));
        }
    }
    extent.iter().map(|e| e.1 - e.0).fold(f32::MAX, f32::min)
}

#[test]
fn the_native_file_rolls_the_arms_without_wringing_them() {
    let rig = build_rig(&spec("standard")).unwrap();
    let vrm_loaded = through_file(&rig, "roll_vrm");
    let clip = rolled_arm(&vrm_loaded, 90.0, 100.0);
    let path = scratch("roll").join("model.glb");
    std::fs::write(&path, vrm::write_native(&rig, std::slice::from_ref(&clip)).unwrap()).unwrap();
    let native = vrm::read(&path).unwrap();
    let rest = vrm_loaded.rest().unwrap();
    let (upper, fore) = (rest[body::L_UPPER_ARM].distance(rest[body::L_LOWER_ARM]), rest[body::L_LOWER_ARM].distance(rest[body::L_HAND]));
    // The arm's root, the elbow and the wrist each keep their rest width, nearer it than the VRM's.
    for (name, from, to) in [("root", 0.02, 0.06), ("elbow", upper - 0.02, upper + 0.02), ("forearm", upper + fore - 0.05, upper + fore - 0.01), ("wrist", upper + fore - 0.01, upper + fore + 0.015)] {
        let still = rolled_arm(&vrm_loaded, 0.0, 0.0);
        let at_rest = arm_width(&vrm_loaded, &still, from, to);
        let (wrung, kept) = (arm_width(&vrm_loaded, &clip, from, to), arm_width(&native, &clip, from, to));
        eprintln!("{name}: rest {at_rest:.3} m, vrm {wrung:.3} m, native {kept:.3} m");
        // Along the forearm, a blend between two thirds of the roll narrows it a little: the
        // cage's flatter forearm keeps 0.939 of its width at a 100 degree roll.
        let closer = (kept - at_rest).abs() <= (wrung - at_rest).abs() + 0.001;
        let least = if name == "forearm" { 0.93 } else { 0.94 };
        assert!(kept > at_rest * least && (name == "forearm" || closer), "{name}: rest {at_rest:.3} m, vrm {wrung:.3} m, native {kept:.3} m");
    }
}

#[test]
#[ignore = "writes pictures of the helpers at work, .vrm against .glb: ASSEMBLE_OUT=dir"]
fn helpers_look() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let rig = build_rig(&spec("standard")).unwrap();
    let vrm_loaded = through_file(&rig, "look_vrm");
    let rest = vrm_loaded.rest().unwrap();
    // Both arms reaching forward and up, as a two-handed overhead guard does, and rolled.
    let reach = |side: f32, lift: f32| {
        let s = if side > 0.0 { [body::L_SHOULDER, body::L_UPPER_ARM, body::L_LOWER_ARM, body::L_HAND] } else { [body::R_SHOULDER, body::R_UPPER_ARM, body::R_LOWER_ARM, body::R_HAND] };
        let arm = (rest[s[2]] - rest[s[1]]).normalize();
        let forward = Quat::from_rotation_arc(arm, vec3(0.0, lift.sin(), lift.cos()).normalize());
        let rolled = forward * Quat::from_axis_angle(arm, (side * 70.0f32).to_radians());
        let hand = forward * Quat::from_axis_angle(arm, (side * 150.0f32).to_radians());
        let mut t = vec![(s[0], Quat::from_axis_angle(Vec3::Y, side * 0.25)), (s[1], rolled), (s[2], forward * Quat::from_axis_angle(arm, (side * 110.0f32).to_radians())), (s[3], hand)];
        let first = body::BODY + if side > 0.0 { 0 } else { 15 };
        t.extend((first..first + 15).map(|i| (i, hand)));
        t
    };
    let mut turns = reach(1.0, 0.9);
    turns.extend(reach(-1.0, 0.9));
    let clips = [("rolled", rolled_arm(&vrm_loaded, 90.0, 120.0)), ("reach", clip_of(&vrm_loaded, &[&[], &turns[..]]))];
    for (name, clip) in &clips {
        let path = out.join(format!("{name}.glb"));
        std::fs::write(&path, vrm::write_native(&rig, std::slice::from_ref(clip)).unwrap()).unwrap();
        let native = vrm::read(&path).unwrap();
        let pose = forward(&rest, clip, 1);
        let neck = pose.position[body::NECK];
        let focus = if *name == "rolled" {
            let a = pose.position[body::L_UPPER_ARM];
            (a - vec3(0.05, 0.15, 0.2), a + vec3(0.5, 0.15, 0.2))
        } else {
            (vec3(-0.45, neck.y - 0.45, -0.4), vec3(0.45, neck.y + 0.35, 0.6))
        };
        for yaw in [0.0, 150.0, 210.0] {
            for (file, l) in [("vrm", &vrm_loaded), ("glb", &native)] {
                let image = pose::detail(&rig, l, clip, 1, focus, yaw, 460, 480).unwrap();
                std::fs::write(out.join(format!("{name}_{yaw:.0}_{file}.png")), image.png().unwrap()).unwrap();
            }
        }
    }
}

/// A knee raised in front to `deg`, the shin hanging from it: the pose that folds the groin of
/// a linear blend.
fn raised_knee(l: &vrm::Loaded, deg: f32) -> Clip {
    let thigh = Quat::from_rotation_x(deg.to_radians());
    let shin = Quat::from_rotation_x((deg - 90.0).max(0.0).to_radians());
    clip_of(l, &[&[], &[(body::L_UPPER_LEG, thigh), (body::L_LOWER_LEG, shin), (body::L_FOOT, shin), (body::L_TOE, shin)]])
}

/// How much of the skin round the left hip joint sinks toward it: the share of the vertices
/// within 12 cm of it at rest that come to lie under 70% of their rest distance from it.
fn hip_sunk(l: &vrm::Loaded, clip: &Clip) -> f32 {
    let rest = l.rest().unwrap();
    let pose = forward(&rest, clip, 1);
    let body = l.mesh("body").unwrap();
    let joint = rest[body::L_UPPER_LEG];
    let (mut near, mut sunk) = (0, 0);
    for i in 0..body.positions.len() {
        let d = body.positions[i].distance(joint);
        if !(0.03..0.12).contains(&d) {
            continue;
        }
        near += 1;
        let p = super::pose::skin_vertex(&rest, &pose, body.joints[i], body.weights[i], body.positions[i], body.normals[i]).0;
        if p.distance(pose.position[body::L_UPPER_LEG]) < d * 0.7 {
            sunk += 1;
        }
    }
    sunk as f32 / near.max(1) as f32
}

#[test]
fn the_native_file_keeps_the_groin_round_under_a_raised_knee() {
    let rig = build_rig(&spec("standard")).unwrap();
    let vrm_loaded = through_file(&rig, "hip_vrm");
    for deg in [80.0, 110.0] {
        let clip = raised_knee(&vrm_loaded, deg);
        let path = scratch("hip").join(format!("model{deg}.glb"));
        std::fs::write(&path, vrm::write_native(&rig, std::slice::from_ref(&clip)).unwrap()).unwrap();
        let native = vrm::read(&path).unwrap();
        let (before, after) = (hip_sunk(&vrm_loaded, &clip), hip_sunk(&native, &clip));
        let left_hip = |p: &check::Posed, key: &str, field: &str| p.measures[key].as_array().unwrap().iter().find(|r| r["region"] == "left hip").unwrap()[field].as_f64().unwrap();
        let (a, b) = (check::posed(&vrm_loaded, &clip), check::posed(&native, &clip));
        let (crease, kept) = ((left_hip(&a, "crease_deg", "degrees"), left_hip(&b, "crease_deg", "degrees")), (left_hip(&a, "skin_kept_near_joint", "share"), left_hip(&b, "skin_kept_near_joint", "share")));
        eprintln!("knee {deg}: sunk vrm {before:.3}, native {after:.3}; crease {crease:?}; kept {kept:?}");
        // Past a right angle the plain file folds the groin flat; the native keeps it.
        assert!(kept.1 >= kept.0 - 0.01 && after <= before, "knee {deg}: kept {kept:?}, sunk {before} -> {after}");
        if deg > 90.0 {
            assert!(crease.1 < crease.0 * 0.7 && after < before * 0.5, "knee {deg}: crease {crease:?}, sunk {before} -> {after}");
        } else {
            assert!(crease.1 < crease.0 + 10.0, "knee {deg}: crease {crease:?}");
        }
    }
    // Nothing far from the hips follows a hip helper.
    let path = scratch("hip").join("model80.glb");
    let native = vrm::read(&path).unwrap();
    let rest = native.rest().unwrap();
    let body = native.mesh("body").unwrap();
    let hip = |j: usize| j >= body::COUNT && j < body::COUNT + body::HELPERS.len() && body::HELPERS[j - body::COUNT].name.ends_with("_Hip");
    let on: Vec<usize> = (0..body.positions.len()).filter(|&i| (0..4).any(|k| body.weights[i][k] > 0.05 && hip(body.joints[i][k]))).collect();
    assert!(on.len() > 50, "{} vertices on the hip helpers", on.len());
    let far = on
        .iter()
        .map(|&i| i)
        .map(|i| body.positions[i].distance(rest[body::L_UPPER_LEG]).min(body.positions[i].distance(rest[body::R_UPPER_LEG])))
        .fold(0.0f32, f32::max);
    assert!(far <= body::HIP_REACH + 0.01, "skin {far} m from a hip joint follows a hip helper");
}

#[test]
#[ignore = "writes pictures of the hip helpers, .vrm against .glb: ASSEMBLE_OUT=dir"]
fn hip_look() {
    let out = PathBuf::from(std::env::var("ASSEMBLE_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let rig = build_rig(&spec("standard")).unwrap();
    let vrm_loaded = through_file(&rig, "hiplook_vrm");
    let rest = vrm_loaded.rest().unwrap();
    for deg in [80.0, 110.0] {
        let clip = raised_knee(&vrm_loaded, deg);
        let path = out.join(format!("knee{deg}.glb"));
        std::fs::write(&path, vrm::write_native(&rig, std::slice::from_ref(&clip)).unwrap()).unwrap();
        let native = vrm::read(&path).unwrap();
        let hip = rest[body::L_UPPER_LEG];
        let focus = (hip - vec3(0.2, 0.25, 0.3), hip + vec3(0.2, 0.2, 0.25));
        for yaw in [0.0, 60.0, 90.0] {
            for (file, l) in [("vrm", &vrm_loaded), ("glb", &native)] {
                let image = pose::detail(&rig, l, &clip, 1, focus, yaw, 460, 480).unwrap();
                std::fs::write(out.join(format!("knee{deg}_{yaw:.0}_{file}.png")), image.png().unwrap()).unwrap();
            }
        }
    }
}

// ---- How garments fit, posed ------------------------------------------------------------------

/// A shirt over the trunk: the body's own trunk skin pushed out along its normals by `room(p)`,
/// with the same weights, so it moves as the skin does.
fn shirt(l: &vrm::Loaded, room: impl Fn(Vec3) -> f32) -> vrm::LoadedMesh {
    let body = l.mesh("body").unwrap();
    let rest = l.rest().unwrap();
    let (low, high) = (rest[body::HIPS].y + 0.02, rest[body::NECK].y - 0.06);
    let trunk = [body::HIPS, body::SPINE, body::CHEST, body::UPPER_CHEST];
    let keep: Vec<bool> = (0..body.positions.len())
        .map(|i| {
            // Skin the trunk carries, no arm bone sharing it: a vertex the arm shares folds into the armpit's hollow,
            // and a sheet offset from it there folds over itself.
            let arm = [body::L_UPPER_ARM, body::L_LOWER_ARM, body::L_HAND, body::R_UPPER_ARM, body::R_LOWER_ARM, body::R_HAND];
            let alone = (0..4).all(|k| body.weights[i][k] < 0.01 || !arm.contains(&body.joints[i][k]));
            let main = (0..4).max_by(|&a, &b| body.weights[i][a].total_cmp(&body.weights[i][b])).unwrap();
            alone && trunk.contains(&body.joints[i][main]) && (low..high).contains(&body.positions[i].y)
        })
        .collect();
    let mut map = vec![u32::MAX; body.positions.len()];
    let mut mesh = vrm::LoadedMesh { name: "clothing_test_shirt".into(), skinned: true, ..Default::default() };
    for t in body.indices.chunks(3) {
        if t.iter().all(|&v| keep[v as usize]) {
            for &v in t {
                let v = v as usize;
                if map[v] == u32::MAX {
                    map[v] = mesh.positions.len() as u32;
                    let n = body.normals[v].normalize();
                    mesh.positions.push(body.positions[v] + n * room(body.positions[v]));
                    mesh.normals.push(n);
                    mesh.uvs.push(glam::Vec2::ZERO);
                    mesh.joints.push(body.joints[v]);
                    mesh.weights.push(body.weights[v]);
                }
                mesh.indices.push(map[v]);
            }
        }
    }
    mesh
}

/// A flat panel of cloth hung from the hips: `size` square, centred on `at`, facing along x.
fn panel(at: Vec3, size: f32) -> vrm::LoadedMesh {
    let mut mesh = vrm::LoadedMesh { name: "clothing_test_tabard".into(), skinned: true, ..Default::default() };
    let n = 12;
    for a in 0..=n {
        for b in 0..=n {
            let (u, v) = (a as f32 / n as f32 - 0.5, b as f32 / n as f32 - 0.5);
            mesh.positions.push(at + vec3(0.0, u * size, v * size));
            mesh.normals.push(Vec3::NEG_X);
            mesh.uvs.push(glam::Vec2::ZERO);
            mesh.joints.push([body::HIPS, 0, 0, 0]);
            mesh.weights.push([1.0, 0.0, 0.0, 0.0]);
        }
    }
    for a in 0..n as u32 {
        for b in 0..n as u32 {
            let k = a * (n as u32 + 1) + b;
            mesh.indices.extend([k, k + 1, k + n as u32 + 1, k + 1, k + n as u32 + 2, k + n as u32 + 1]);
        }
    }
    mesh
}

#[test]
fn a_shirt_that_leaves_room_fits_and_one_the_skin_shows_through_is_caught_where_it_does() {
    let base = &fixture().loaded;
    let rest = base.rest().unwrap();
    // The trunk turned and bent, the arm lowered: a shirt that moves as the skin does keeps its room.
    let mut turns = left_arm(Quat::from_rotation_z(1.4));
    turns.push((body::SPINE, Quat::from_rotation_y(0.4)));
    turns.push((body::CHEST, Quat::from_euler(glam::EulerRot::YXZ, 0.6, 0.3, 0.0)));
    let clip = clip_of(base, &[&[], &turns[..]]);
    let spec = fit::FitSpec::default();
    let mut fine = base.clone();
    fine.meshes.push(shirt(base, |_| 0.005));
    let found = fit::judge(&fine, std::slice::from_ref(&clip), &spec);
    assert!(found.issues.is_empty(), "{:?}", found.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    let layer = &found.measures["clips"][0]["layers"][0];
    assert_eq!(layer["outer"], "clothing_test_shirt");
    let room = layer["least_room_mm"].as_f64().unwrap();
    assert!((3.0..6.0).contains(&room), "{layer}");
    // The same shirt cut 4 mm under the skin over the front of the chest: the skin shows there.
    let chest = rest[body::UPPER_CHEST];
    let mut dented = base.clone();
    dented.meshes.push(shirt(base, |p| if p.z < chest.z && (p.y - chest.y).abs() < 0.06 && p.x.abs() < 0.08 { -0.004 } else { 0.005 }));
    let found = fit::judge(&dented, std::slice::from_ref(&clip), &spec);
    let issue = found.issues.iter().find(|i| i.code == "cloth_through").unwrap_or_else(|| panic!("{}", found.measures));
    assert!(issue.message.contains("`body` shows through `clothing_test_shirt`") && issue.message.contains("frames 0 to 1"), "{}", issue.message);
    let layer = &found.measures["clips"][0]["layers"][0];
    assert!(layer["rest_through_vertices"].as_u64().unwrap() >= 2, "{layer}");
    let worst = &layer["through"][0];
    assert!((3.0..5.0).contains(&worst["depth_mm"].as_f64().unwrap()), "{worst}");
    assert_eq!(found.shots.len(), 1);
    let picture = fit::sheet(&dented, std::slice::from_ref(&clip), &found.shots, &spec).unwrap();
    assert!(picture.width > 900 && picture.height > 250);
}

#[test]
fn a_shirt_tucked_into_trousers_is_judged_inside_them_whatever_the_names_say() {
    let base = &fixture().loaded;
    let clip = clip_of(base, &[&[], &[]]);
    // Named, a shirt goes over trousers; made, these trousers lie 6 mm over the shirt.
    let mut tucked = base.clone();
    tucked.meshes.push(shirt(base, |_| 0.004));
    let mut trousers = shirt(base, |_| 0.010);
    trousers.name = "clothing_test_trousers".into();
    tucked.meshes.push(trousers);
    let found = fit::judge(&tucked, std::slice::from_ref(&clip), &fit::FitSpec::default());
    assert!(!found.issues.iter().any(|i| i.code == "cloth_through"), "{:?}", found.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    let layers = found.measures["clips"][0]["layers"].as_array().unwrap();
    let pair = layers.iter().find(|l| l["outer"] != "clothing_test_shirt" || l["inner"] != "body").unwrap_or_else(|| panic!("{layers:?}"));
    assert_eq!((&pair["inner"], &pair["outer"]), (&"clothing_test_shirt".into(), &"clothing_test_trousers".into()), "{pair}");
}

#[test]
fn a_hand_that_goes_into_a_garment_is_caught_finger_by_finger_unless_it_is_allowed() {
    let base = &fixture().loaded;
    let rest = base.rest().unwrap();
    let down = left_arm(Quat::from_rotation_z(1.4));
    let clip = clip_of(base, &[&[], &down[..], &down[..]]);
    // A panel hung from the hips where the lowered hand comes to: through the fingers.
    let fingers = forward(&rest, &clip, 1).position[body::finger(0, 2, 1)];
    let mut l = base.clone();
    l.meshes.push(panel(fingers, 0.14));
    let spec = fit::FitSpec::default();
    let found = fit::judge(&l, std::slice::from_ref(&clip), &spec);
    let issue = found.issues.iter().find(|i| i.code == "hand_in_cloth").unwrap_or_else(|| panic!("{}", found.measures));
    assert!(issue.message.contains("left hand") && issue.message.contains("frames 1 to 2") && issue.message.contains("clothing_test_tabard"), "{}", issue.message);
    let hands = found.measures["clips"][0]["hands"].as_array().unwrap();
    let left = hands.iter().find(|h| h["hand"] == "left_hand").unwrap();
    assert!(left["nearest_signed"]["middle"]["mm"].as_f64().unwrap() < 0.0, "{left}");
    // The right hand, still out in the T-pose, is nowhere near it.
    assert!(hands.iter().all(|h| h["hand"] != "right_hand" || h["in_cloth"].as_array().unwrap().is_empty()));
    // Said to be meant (a hand in a pocket): reported, not warned.
    let spec = fit::FitSpec::parse("[[allow]]\npart = \"tabard\"\nwith = \"left_hand\"\nframes = [1, 2]\nwhy = \"hand in the pocket\"\n").unwrap();
    let found = fit::judge(&l, std::slice::from_ref(&clip), &spec);
    assert!(found.issues.iter().all(|i| i.code != "hand_in_cloth"), "{:?}", found.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    let left = found.measures["clips"][0]["hands"].as_array().unwrap().iter().find(|h| h["hand"] == "left_hand").unwrap().clone();
    assert_eq!(left["in_cloth"][0]["allowed"], "hand in the pocket");
}

#[test]
fn garments_are_ranked_by_name_and_by_a_fit_file() {
    let none = fit::FitSpec::default();
    assert_eq!(fit::role("Body/N00_000_00_Body_00_SKIN (Instance)", &none), fit::Role::Skin);
    assert_eq!(fit::role("body", &none), fit::Role::Skin);
    let rank = |n: &str, s: &fit::FitSpec| match fit::role(n, s) { fit::Role::Cloth(r) => r, other => panic!("{n}: {other:?}") };
    assert!(rank("Body/N00_001_02_Bottoms_01_CLOTH (Instance)", &none) < rank("Body/N00_007_01_Tops_01_CLOTH (Instance)", &none));
    assert!(rank("clothing_kit_shirt", &none) < rank("clothing_kit_hoodie", &none));
    assert_eq!(fit::role("Body/N00_006_01_Shoes_01_CLOTH (Instance)", &none), fit::Role::Other);
    assert_eq!(fit::role("Hair001 (merged).baked", &none), fit::Role::Other);
    // A fit file says otherwise: the shirt tucked into the trousers.
    let tucked = fit::FitSpec::parse("layers = [\"SKIN\", \"Tops\", \"Bottoms\"]\n").unwrap();
    assert!(rank("Body/N00_001_02_Bottoms_01_CLOTH (Instance)", &tucked) > rank("Body/N00_007_01_Tops_01_CLOTH (Instance)", &tucked));
}

/// A clip's `lengths` (anime squash and stretch) move the joints below the bone, as the game's
/// player moves them: read without them, a squashed trunk left the wrist 4 to 8 cm off the clip.
#[test]
fn clip_lengths_carry_the_joints_below() {
    let rest: [Vec3; COUNT] = std::array::from_fn(|i| Vec3::new(i as f32 * 0.01, 1.0 + i as f32 * 0.02, 0.0));
    let ident: Vec<[f32; 4]> = vec![[0.0, 0.0, 0.0, 1.0]; COUNT];
    let text = serde_json::json!({
        "format": "tametsume-clip-1", "name": "squash", "fps": 60.0,
        "bones": NAMES.to_vec(), "rotations": [ident, ident], "hips": [[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
        "lengths": { "J_Bip_C_Chest": [1.0, 0.5], "J_Bip_C_Hips": [2.0, 2.0] },
    })
    .to_string();
    let clip = Clip::parse(&text).unwrap();
    let chest = NAMES.iter().position(|n| *n == "J_Bip_C_Chest").unwrap();
    let hand = body::R_HAND;
    let (still, squashed) = (forward(&rest, &clip, 0), forward(&rest, &clip, 1));
    assert!(still.position[0].distance(rest[0]) < 1e-6, "the hips' length is not read");
    assert!(still.position[hand].distance(rest[hand]) < 1e-6);
    let short = (rest[chest] - rest[body::PARENTS[chest] as usize]) * 0.5;
    assert!((still.position[hand] - squashed.position[hand] - short).length() < 1e-5, "{:?}", still.position[hand] - squashed.position[hand]);
}

/// The hair part's spring chains come with it onto the dressed model: bones of its own under the
/// head, each joint the child of the one before, the locks weighted onto them, and in the checks
/// and the film they swing as the hair part's own simulation swings them. Without them the hair
/// rode the head rigidly, a ponytail sinking into the back whenever the head tipped.
#[test]
fn the_hair_swings_on_its_own_chains_and_settles_as_styled() {
    let mut with_hair = spec("standard");
    with_hair.parts = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/hair/ponytail.toml")];
    let rig = build_rig(&with_hair).unwrap();
    assert!(rig.extra.iter().filter(|e| e.after.is_some()).count() > 10, "{} extra bones", rig.extra.len());
    let loaded = through_file(&rig, "hair_chains");
    let chained = loaded.swinging.iter().filter(|s| s.in_chain()).count();
    assert!(chained > 10 && loaded.swinging.iter().any(|s| s.after.is_some()), "{chained}");
    let tails = loaded.meshes.iter().position(|m| m.name.ends_with("ponytail_tails")).expect("the ponytail's mesh");
    assert!(loaded.meshes[tails].follows.iter().filter(|f| !f.is_empty()).count() > 100);
    // The whole body turned a quarter round in 6 frames, then held still for a second.
    let turn = |f: usize| Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 * (f.min(6) as f32 / 6.0));
    let rows: Vec<Vec<(usize, Quat)>> = (0..66).map(|f| (0..COUNT).map(|b| (b, turn(f))).collect()).collect();
    let refs: Vec<&[(usize, Quat)]> = rows.iter().map(Vec::as_slice).collect();
    let clip = clip_of(&loaded, &refs);
    let rest = loaded.rest().unwrap();
    let track = swing::track(&loaded, &clip);
    let swung = |f: usize| pose::posed_meshes(&loaded, &rest, &forward(&rest, &clip, f), &track, f).swap_remove(tails).0;
    let apart = |a: &[Vec3], b: &[Vec3]| a.iter().zip(b).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
    let (just_turned, held, end) = (swung(7), swung(64), swung(65));
    // From frame 6 on the body stands still in one pose: the ponytail first lags it, then comes to rest.
    assert!(apart(&just_turned, &end) > 0.03, "the ponytail lags the turn: {}", apart(&just_turned, &end));
    assert!(apart(&held, &end) < 0.003, "and comes to rest: {}", apart(&held, &end));
    let rigid = skin_mesh(&rest, &forward(&rest, &clip, 65), &loaded.meshes[tails]).0;
    assert!(apart(&end, &rigid) < 0.15, "where it was styled, give or take the body pushing it out: {}", apart(&end, &rigid));
}

/// A coat's tails hang from the hips on the chains the clothing part gives them, swung off the
/// legs: they lag a turn and come to rest, where they rode the thighs rigidly before and
/// ballooned round a raised knee.
#[test]
fn a_coats_tails_hang_from_the_hips_and_swing() {
    let mut dressed = spec("standard");
    dressed.parts = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/clothing/traveler.toml")];
    let rig = build_rig(&dressed).unwrap();
    let hems = rig.extra.iter().filter(|e| e.name.starts_with("J_Sec_Cloth_") && e.parent == body::HIPS).count();
    assert!(hems >= 7 * 2, "{hems} hem bones");
    let loaded = through_file(&rig, "hem_chains");
    let tails = loaded.meshes.iter().position(|m| m.name.ends_with("coat_tails")).expect("the coat's tails");
    assert!(loaded.meshes[tails].follows.iter().filter(|f| !f.is_empty()).count() > 300);
    let turn = |f: usize| Quat::from_rotation_y(std::f32::consts::FRAC_PI_2 * (f.min(6) as f32 / 6.0));
    let rows: Vec<Vec<(usize, Quat)>> = (0..66).map(|f| (0..COUNT).map(|b| (b, turn(f))).collect()).collect();
    let refs: Vec<&[(usize, Quat)]> = rows.iter().map(Vec::as_slice).collect();
    let clip = clip_of(&loaded, &refs);
    let rest = loaded.rest().unwrap();
    let track = swing::track(&loaded, &clip);
    let swung = |f: usize| pose::posed_meshes(&loaded, &rest, &forward(&rest, &clip, f), &track, f).swap_remove(tails).0;
    let apart = |a: &[Vec3], b: &[Vec3]| a.iter().zip(b).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
    let (just_turned, held, end) = (swung(7), swung(64), swung(65));
    assert!(apart(&just_turned, &end) > 0.03, "the tails lag the turn: {}", apart(&just_turned, &end));
    assert!(apart(&held, &end) < 0.003, "and come to rest: {}", apart(&held, &end));
}

/// The film holds each hit for its stop, as the game does, and goes on from the hit frame.
#[test]
fn the_film_holds_each_hit_for_its_stop() {
    let mut clip = cut_clip();
    clip.rotations = vec![[Quat::IDENTITY; COUNT]; 10];
    clip.hits = vec![4.0 / 60.0];
    clip.stops = vec![3.0 / 60.0];
    assert_eq!(pose::shown_frames(&clip), vec![0, 1, 2, 3, 4, 4, 4, 4, 5, 6, 7, 8, 9]);
}

/// A hit's throw on the hair (clip.json `accents[].secondary`) moves the hanging hair of a body
/// that stands still, as the game's push does when the stop ends, and fades.
#[test]
fn a_hits_throw_moves_the_hair_of_a_still_body() {
    let mut with_hair = spec("standard");
    with_hair.parts = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/hair/ponytail.toml")];
    let loaded = through_file(&build_rig(&with_hair).unwrap(), "hair_push");
    let tails = loaded.meshes.iter().position(|m| m.name.ends_with("ponytail_tails")).expect("the ponytail's mesh");
    let rows: Vec<Vec<(usize, Quat)>> = (0..60).map(|_| Vec::new()).collect();
    let refs: Vec<&[(usize, Quat)]> = rows.iter().map(Vec::as_slice).collect();
    let still = clip_of(&loaded, &refs);
    let mut thrown = still.clone();
    thrown.pushes = vec![(10.0 / 60.0, vec![("hair".to_string(), Vec3::new(6.0, 1.0, 0.0))])];
    assert!(pose::push_on(&thrown, "hair", 10.0 / 60.0).x > 5.9 && pose::push_on(&thrown, "cloth", 0.2) == Vec3::ZERO);
    let rest = loaded.rest().unwrap();
    let at = |clip: &Clip, f: usize| pose::posed_meshes(&loaded, &rest, &forward(&rest, clip, f), &swing::track(&loaded, clip), f).swap_remove(tails).0;
    let apart = |a: &[Vec3], b: &[Vec3]| a.iter().zip(b).map(|(a, b)| a.distance(*b)).fold(0.0f32, f32::max);
    assert!(apart(&at(&still, 8), &at(&thrown, 8)) < 1e-5, "nothing before the hit");
    let moved = apart(&at(&still, 16), &at(&thrown, 16));
    assert!(moved > 0.02, "the throw moves the ponytail: {moved}");
    let late = apart(&at(&still, 59), &at(&thrown, 59));
    assert!(late < moved * 0.5, "and fades: {late} after {moved}");
}

/// The scabbard takes its hit's throw too (`accents[].secondary` "scabbard") as the stop ends.
#[test]
fn a_hits_throw_swings_the_scabbard_of_a_still_body() {
    let loaded = through_file(&build_rig_with(&spec("standard"), vec![katana_part()], 0.012).unwrap(), "scabbard_push");
    let rows: Vec<Vec<(usize, Quat)>> = (0..60).map(|_| Vec::new()).collect();
    let refs: Vec<&[(usize, Quat)]> = rows.iter().map(Vec::as_slice).collect();
    let still = clip_of(&loaded, &refs);
    let mut thrown = still.clone();
    thrown.pushes = vec![(10.0 / 60.0, vec![("scabbard".to_string(), Vec3::new(-3.0, 0.5, -2.0))])];
    let (a, b) = (swing::track(&loaded, &still), swing::track(&loaded, &thrown));
    let off = |f: usize| a[0][f].angle_between(b[0][f]).to_degrees();
    assert!(off(8) < 0.1, "nothing before the hit: {}", off(8));
    assert!(off(16) > 3.0, "the throw swings it: {}", off(16));
    assert!(off(59) < off(16) * 0.5, "and it settles back: {} after {}", off(59), off(16));
}

/// The film's game camera shakes as a game's would: from the hit, through its stop, and fades;
/// a later hit's shake starts after the earlier stop on the played clock.
#[test]
fn the_camera_shakes_from_each_hit_through_its_stop() {
    let mut clip = cut_clip();
    clip.shakes = vec![(0.5, 0.2, Vec3::X, 0.02, 0.1, 30.0), (1.0, 0.1, Vec3::Y, 0.01, 0.1, 30.0)];
    assert_eq!(pose::shake_at(&clip, 0.49), Vec3::ZERO);
    assert!((pose::shake_at(&clip, 0.5).x - 0.02).abs() < 1e-6);
    assert!(pose::shake_at(&clip, 1.1).length() < 0.001, "faded");
    assert!(pose::shake_at(&clip, 1.19).y.abs() < 0.001 && (pose::shake_at(&clip, 1.2).y - 0.01).abs() < 1e-4, "the second starts after the first stop");
}
