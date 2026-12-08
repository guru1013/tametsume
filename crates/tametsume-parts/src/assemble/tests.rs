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
    Spec { name: format!("test_{body}"), head: head_file(), body: body.into(), parts: Vec::new() }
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
    let mut clip = Clip { name: "test".into(), fps: 60.0, hits: vec![], hips: vec![Vec3::ZERO; rotations.len()], rotations, check: vec![] };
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
    assert_eq!(codes(&check::at_rest(&f.loaded)), Vec::<&str>::new());
    assert!(f.loaded.is_vrm0);
    assert!(f.loaded.bone_node.iter().all(Option::is_some));
    // The motion tool reads this file by the VRM bone map: every one of its 52 names is there.
    assert_eq!(f.loaded.humanoid.len(), COUNT);
}

#[test]
fn the_head_is_the_size_of_the_preset_and_sits_on_the_neck() {
    let f = fixture();
    let preset = figure::preset("standard").unwrap();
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
                    let issues = check::at_rest(&loaded);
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
    assert_eq!(codes(&found.issues), Vec::<&str>::new(), "{}", found.measures);
    // And the file poses to where the clip puts the wrist.
    assert!(found.measures["right_wrist_error_mm"].as_f64().unwrap() < 0.1);
}

#[test]
fn a_vertex_bound_to_the_wrong_bone_tears_the_skin_when_posed() {
    let l = &fixture().loaded;
    let clip = clip_of(l, &[&[], &[(body::HEAD, Quat::from_rotation_x(-1.2))]]);
    assert!(check::posed(l, &clip).issues.is_empty());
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
    assert!(check::posed(l, &clip).issues.is_empty());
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
    let issue = found.issues.iter().find(|i| i.code == "collapse").expect("collapse");
    assert!(issue.message.contains("left shoulder"), "{}", issue.message);
}

#[test]
fn a_clip_made_for_another_rest_pose_is_found() {
    let l = &fixture().loaded;
    let mut clip = clip_of(l, &[&[], &left_arm(Quat::from_rotation_z(1.0))[..]]);
    assert!(check::posed(l, &clip).issues.is_empty());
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
        Piece { name: name.into(), color: [200, 70, 70], positions, normals, indices, weights, bone }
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
    // MCP.
    let request = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "assemble", "arguments": { "toml": text, "out": dir.join("mcp").display().to_string() } } });
    let reply = crate::mcp::handle(&request.to_string()).unwrap();
    let content = reply["result"]["content"].as_array().unwrap();
    assert!(content[0]["text"].as_str().unwrap().contains("\"name\":\"whole\""), "{reply}");
    assert_eq!(content[1]["type"], "image");
    let listed = crate::mcp::handle(&serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }).to_string()).unwrap();
    assert!(listed["result"]["tools"].as_array().unwrap().iter().any(|t| t["name"] == "assemble"));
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
