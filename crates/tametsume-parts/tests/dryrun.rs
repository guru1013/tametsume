//! Dry run of the assembly checks: build one good character with a katana and an accessory kit,
//! seed defects people have seen in finished models into copies of the written file, and see
//! which ones `assemble`'s checks (at rest and posed by an arms-down clip) report.
//!
//! Slow (two builds, about a minute and a half), so it is ignored by default:
//! `cargo test --release -p tametsume-parts --test dryrun -- --ignored --nocapture`.
//! Writes `dryrun.json` and, per defect, `<defect>.png` (good above, seeded below, at the
//! frame and place the defect is in) into `$DRYRUN_OUT`, or the system temp folder. It fails
//! while a defect someone has seen goes unreported; the sleeve left behind is a known gap.

use glam::{Quat, Vec3, vec3};
use std::path::{Path, PathBuf};
use tametsume_parts::assemble::body::{COUNT, NAMES};
use tametsume_parts::assemble::pose::{self, Clip};
use tametsume_parts::assemble::vrm::{self, Loaded};
use tametsume_parts::assemble::{Rig, build_rig, check, parse_spec};
use tametsume_character::mesh::Image;

fn crates() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// The kit every defect is seeded into: a generated head on the standard body, a katana in
/// the right hand, the everyday accessories.
fn kit(frame_arrows: bool, out: &Path) -> (Rig, Loaded) {
    let c = crates();
    let katana = std::fs::read_to_string(c.join("tametsume-parts/examples/weapon/katana.toml")).unwrap();
    // The flag lives in [weapon], the example's last table: off by default, the seeded kit
    // turns it on.
    assert_eq!(katana.lines().rev().find(|l| l.starts_with('[')), Some("[weapon]"));
    let katana = format!("{}\nshow_frame = {frame_arrows}\n", katana.trim_end());
    let weapon = out.join(if frame_arrows { "katana_arrows.toml" } else { "katana.toml" });
    std::fs::write(&weapon, katana).unwrap();
    let path = |p: &Path| p.display().to_string().replace('\\', "/");
    let text = format!(
        "name = \"dry_kit\"\nhead = \"{}\"\nbody = \"standard\"\nparts = [\"{}\", \"{}\"]\n",
        path(&c.join("tametsume-character/characters/kaede.toml")),
        path(&weapon),
        path(&c.join("tametsume-parts/examples/accessory/everyday.toml")),
    );
    let spec = parse_spec(&text, out).unwrap();
    let rig = build_rig(&spec).unwrap();
    let file = out.join(if frame_arrows { "dry_kit_arrows.vrm" } else { "dry_kit.vrm" });
    std::fs::write(&file, vrm::write(&rig).unwrap()).unwrap();
    let loaded = vrm::read(&file).unwrap();
    (rig, loaded)
}

/// From the T-pose to the arms hanging at the sides over 30 frames, then held: the pose a
/// sleeve or a shoulder piece most often fails in.
fn arms_down() -> Clip {
    let frames = 40;
    let mut rotations = Vec::new();
    for f in 0..frames {
        let k = (f as f32 / 29.0).min(1.0);
        let mut row = [Quat::IDENTITY; COUNT];
        for (i, name) in NAMES.iter().enumerate() {
            let arm = ["UpperArm", "LowerArm", "Hand", "Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|p| name.contains(p));
            if arm && name.contains("_L_") {
                row[i] = Quat::from_rotation_z((72.0 * k).to_radians());
            } else if arm && name.contains("_R_") {
                row[i] = Quat::from_rotation_z((-72.0 * k).to_radians());
            }
        }
        rotations.push(row);
    }
    Clip { name: "arms_down".into(), fps: 60.0, hits: vec![], stops: vec![], pushes: vec![], shakes: vec![], hips: vec![Vec3::ZERO; frames], rotations, check: vec![], grip: None, edge: vec![], held: None, lengths: vec![] }
}

/// Each issue as `level:code` and the mesh it names, if any, so a second clash on another
/// part counts as new.
fn codes(l: &Loaded, clip: &Clip) -> Vec<String> {
    let mut found: Vec<String> = check::at_rest(l)
        .into_iter()
        .chain(check::posed(l, clip).issues)
        .map(|i| {
            let mesh = i.message.split('`').nth(1).filter(|m| l.mesh(m).is_some()).unwrap_or("");
            format!("{}:{} {mesh}", i.level, i.code).trim_end().to_string()
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Good above, seeded below: the arms-down frame, looking at `focus` from the front and the side.
fn picture(good: (&Rig, &Loaded), seeded: (&Rig, &Loaded), clip: &Clip, focus: (Vec3, Vec3), file: &Path) {
    let frame = clip.rotations.len() - 1;
    let (w, h) = (360, 420);
    let mut sheet = Image::new(w * 2, h * 2 + 4, [255, 110, 110]);
    for (row, (r, l)) in [good, seeded].into_iter().enumerate() {
        for (col, yaw) in [0.0, 90.0].into_iter().enumerate() {
            sheet.blit(&pose::detail(r, l, clip, frame, focus, yaw, w, h).unwrap(), col * w, row * (h + 4));
        }
    }
    std::fs::write(file, sheet.png().unwrap()).unwrap();
}

/// Vertices of `mesh` whose rest position is near `bone`.
fn near(l: &Loaded, mesh: usize, bone: usize, radius: f32) -> Vec<usize> {
    let rest = l.rest().unwrap();
    let m = &l.meshes[mesh];
    (0..m.positions.len()).filter(|&i| m.positions[i].distance(rest[bone]) < radius).collect()
}

fn bone(name: &str) -> usize {
    NAMES.iter().position(|n| *n == name).unwrap()
}

struct Case {
    defect: &'static str,
    what: &'static str,
    /// Codes a check should give, if one exists.
    expect: &'static [&'static str],
    new: Vec<String>,
    caught: bool,
    image: String,
}

#[test]
#[ignore]
fn seeded_assembly_defects_are_reported() {
    let out = std::env::var("DRYRUN_OUT").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir().join("tametsume-parts-dryrun"));
    std::fs::create_dir_all(&out).unwrap();
    let clip = arms_down();
    let (rig, good) = kit(false, &out);
    let base = codes(&good, &clip);
    println!("meshes: {:?}", good.meshes.iter().map(|m| (m.name.as_str(), m.positions.len())).collect::<Vec<_>>());
    println!("good kit: {base:?}");
    for i in check::at_rest(&good).into_iter().chain(check::posed(&good, &clip).issues) {
        println!("  {} {}: {}", i.level, i.code, i.message);
    }
    let mesh = |l: &Loaded, prefix: &str| l.meshes.iter().position(|m| m.name.starts_with(prefix));
    let rest = good.rest().unwrap();
    let hips = rest[bone("J_Bip_C_Hips")];
    let chest = rest[bone("J_Bip_C_UpperChest")];
    let mut cases = Vec::new();
    let mut kept_out = false;
    let mut run = |defect: &'static str, what: &'static str, expect: &'static [&'static str], r: &Rig, l: &Loaded, focus: (Vec3, Vec3)| {
        let now = codes(l, &clip);
        let new: Vec<String> = now.into_iter().filter(|c| !base.contains(c)).collect();
        let caught = new.iter().any(|c| expect.iter().any(|e| c.contains(e)));
        let image = out.join(format!("{defect}.png"));
        picture((&rig, &good), (r, l), &clip, focus, &image);
        cases.push(Case { defect, what, expect, new, caught, image: image.display().to_string() });
    };

    // A scabbard (here the weapon's sheath, or the weapon itself if it has none) swung so its
    // end goes through the left thigh: "the scabbard pokes out".
    {
        let mut l = good.clone();
        let w = mesh(&l, "weapon_katana_scabbard_scabbard").expect("the katana has a scabbard");
        let thigh = rest[bone("J_Bip_L_UpperLeg")];
        let sheath = &l.meshes[w].positions;
        let top = sheath.iter().copied().fold(Vec3::splat(f32::MIN), Vec3::max);
        let bottom = sheath.iter().copied().fold(Vec3::splat(f32::MAX), Vec3::min);
        let centre = (top + bottom) * 0.5;
        let long = (top - bottom).abs();
        let axis = if long.x >= long.y && long.x >= long.z { Vec3::X } else if long.y >= long.z { Vec3::Y } else { Vec3::Z };
        // The whole scabbard swung about its middle so its lower end goes into the left thigh.
        let turn = Quat::from_rotation_arc(axis, vec3(0.3, -1.0, 0.1).normalize());
        let at = thigh + vec3(0.0, -0.05, 0.0);
        for m in l.meshes.iter_mut().filter(|m| m.name.contains("scabbard")) {
            for p in &mut m.positions {
                *p = at + turn * (*p - centre);
            }
            let hip = bone("J_Bip_C_Hips");
            for (j, wt) in m.joints.iter_mut().zip(m.weights.iter_mut()) {
                *j = [hip; 4];
                *wt = [1.0, 0.0, 0.0, 0.0];
            }
        }
        run("scabbard_through_thigh", "a sheathed sword hung at the hip that passes through the thigh", &["part_clash"], &rig, &l, (thigh - vec3(0.35, 0.5, 0.35), thigh + vec3(0.35, 0.35, 0.35)));
    }

    // Skin through cloth: an accessory lying on the body sinks 6 mm (just under the clash
    // depth) and 15 mm into it over a patch.
    let worn = good.meshes.iter().position(|m| m.name.ends_with("belt_band"));
    for (defect, depth) in [("skin_through_cloth_6mm", 0.006f32), ("skin_through_cloth_15mm", 0.015)] {
        let Some(a) = worn else { break };
        let mut l = good.clone();
        let body = l.mesh("body").unwrap().clone();
        let m = &mut l.meshes[a];
        let mut moved = 0;
        for (p, n) in m.positions.iter_mut().zip(&m.normals) {
            // The patch: the part's vertices nearest the body.
            let nearest = body.positions.iter().map(|b| b.distance(*p)).fold(f32::MAX, f32::min);
            if nearest < 0.03 {
                *p -= *n * (nearest + depth);
                moved += 1;
            }
        }
        let at = m.positions.iter().copied().fold(Vec3::ZERO, |s, p| s + p) / m.positions.len().max(1) as f32;
        println!("{defect}: {moved} vertices of `{}` moved in", m.name);
        run(defect, "cloth lying on the body sinks under the skin over a patch, so skin shows through", &["part_clash"], &rig, &l, (at - Vec3::splat(0.25), at + Vec3::splat(0.25)));
    }

    // A sleeve gone with the arms down: whatever the arm carries is bound to the chest instead,
    // so the arm leaves it behind when it drops.
    {
        let mut l = good.clone();
        let upper = [bone("J_Bip_L_UpperArm"), bone("J_Bip_R_UpperArm"), bone("J_Bip_L_LowerArm"), bone("J_Bip_R_LowerArm")];
        let chest_bone = bone("J_Bip_C_UpperChest");
        let mut moved = 0;
        for m in l.meshes.iter_mut().filter(|m| m.name != "body" && m.skinned) {
            for (j, w) in m.joints.iter_mut().zip(m.weights.iter_mut()) {
                let on_arm: f32 = (0..4).filter(|&k| upper.contains(&j[k])).map(|k| w[k]).sum();
                if on_arm > 0.5 {
                    *j = [chest_bone; 4];
                    *w = [1.0, 0.0, 0.0, 0.0];
                    moved += 1;
                }
            }
        }
        // With no clothing part in the kit, the body's own upper-arm skin stands in as a sleeve.
        if moved == 0 {
            let b = l.meshes.iter().position(|m| m.name == "body").unwrap();
            let sleeve = near(&l, b, bone("J_Bip_L_UpperArm"), 0.12);
            let m = &mut l.meshes[b];
            for &i in &sleeve {
                m.joints[i] = [chest_bone; 4];
                m.weights[i] = [1.0, 0.0, 0.0, 0.0];
            }
            moved = sleeve.len();
        }
        println!("sleeve: {moved} vertices rebound to the chest");
        let shoulder = rest[bone("J_Bip_L_UpperArm")];
        run("sleeve_left_behind", "the arms drop and what they wear (wrist bands; no clothing part exists yet) stays up where the T-pose had it", &["part_left_behind", "part_clash"], &rig, &l, (shoulder - vec3(0.6, 0.65, 0.3), shoulder + vec3(0.3, 0.2, 0.3)));
    }

    // The weapon's frame arrows (point, edge, flat) left on in the final model.
    {
        let (arrow_rig, arrows) = kit(true, &out);
        let hand = pose::forward(&rest, &clip, clip.rotations.len() - 1).position[bone("J_Bip_R_Hand")];
        let counts = |l: &Loaded| l.meshes.iter().filter(|m| m.name.starts_with("weapon_")).map(|m| m.positions.len()).sum::<usize>();
        println!("frame arrows: weapon vertices {} -> {}", counts(&good), counts(&arrows));
        // `show_frame = true` no longer reaches a character: the assembler leaves the arrows out.
        let prevented = counts(&good) == counts(&arrows) && arrows.meshes.iter().all(|m| !m.name.contains("_frame_"));
        // Arrows that reach a model by another way (written by hand, an older file) are named
        // as the part names them, and the check finds them by that.
        let mut l = good.clone();
        let mut r = copy_rig(&rig);
        let w = mesh(&l, "weapon_katana_guard").unwrap();
        let mut gizmo = l.meshes[w].clone();
        gizmo.name = "weapon_katana_frame_point".into();
        gizmo.positions.iter_mut().for_each(|p| *p += vec3(0.0, 0.0, -0.2));
        l.meshes.push(gizmo);
        r.surfaces.push(r.surfaces[w].clone());
        run("frame_arrows_in_render", "the weapon's red, green and blue frame arrows drawn in the final model", &["gizmo_in_model"], &r, &l, (hand - vec3(0.3, 0.3, 0.5), hand + vec3(0.3, 0.3, 0.5)));
        kept_out = prevented;
        let _ = arrow_rig;
    }

    // A second blade: the weapon's mesh written twice, the copy 4 cm off.
    {
        let mut l = good.clone();
        let mut r = copy_rig(&rig);
        let w = mesh(&l, "weapon_").unwrap();
        let m = &mut l.meshes[w];
        let n = m.positions.len() as u32;
        let copy: Vec<Vec3> = m.positions.iter().map(|p| *p + vec3(0.0, 0.04, 0.0)).collect();
        m.positions.extend(copy);
        m.normals.extend(m.normals.clone());
        m.uvs.extend(m.uvs.clone());
        m.joints.extend(m.joints.clone());
        m.weights.extend(m.weights.clone());
        let more: Vec<u32> = m.indices.iter().map(|i| i + n).collect();
        m.indices.extend(more);
        let s = &mut r.surfaces[w];
        s.outline.extend(s.outline.clone());
        let hand = pose::forward(&rest, &clip, clip.rotations.len() - 1).position[bone("J_Bip_R_Hand")];
        run("duplicate_blade", "the weapon written twice, a ghost blade 4 cm off the real one", &["doubled_mesh"], &r, &l, (hand - vec3(0.3, 0.3, 0.5), hand + vec3(0.3, 0.3, 0.9)));
    }
    let _ = (hips, chest);
    for c in cases.iter_mut().filter(|c| c.defect == "frame_arrows_in_render") {
        c.caught &= kept_out;
        c.new.insert(0, format!("show_frame kept out of the model: {kept_out}"));
    }

    let json: Vec<_> = cases
        .iter()
        .map(|c| serde_json::json!({ "defect": c.defect, "what": c.what, "expect": c.expect, "new": c.new, "caught": c.caught, "image": c.image }))
        .collect();
    std::fs::write(out.join("dryrun.json"), serde_json::to_string_pretty(&json).unwrap()).unwrap();
    for c in &cases {
        let said = if c.caught { "caught" } else if c.new.is_empty() { "MISSED" } else { "other" };
        println!("{:<26} {:<7} new {:?}  {}", c.defect, said, c.new, c.image);
    }
    // A defect someone has seen must be reported. Still a gap: a part that stays where the
    // T-pose put it when its bone moves away (a sleeve or a wrist band floating in the air).
    let must = ["scabbard_through_thigh", "skin_through_cloth_15mm", "frame_arrows_in_render", "duplicate_blade"];
    let missed: Vec<String> = cases.iter().filter(|c| must.contains(&c.defect) && !c.caught).map(|c| format!("{} (expected {:?}; see {})", c.defect, c.expect, c.image)).collect();
    assert!(missed.is_empty(), "seeded defects the assembly checks miss\n{}", missed.join("\n"));
}

/// The rig as built, for a seeded copy to be drawn with.
fn copy_rig(rig: &Rig) -> Rig {
    Rig {
        name: rig.name.clone(),
        joints: rig.joints,
        extra: rig.extra.clone(),
        colliders: rig.colliders.clone(),
        body_colliders: rig.body_colliders.clone(),
        surfaces: rig.surfaces.clone(),
        materials: rig.materials.clone(),
        textures: rig.textures.clone(),
        feelings: rig.feelings.clone(),
        toony: rig.toony,
        shift: rig.shift,
        height: rig.height,
        notes: rig.notes.clone(),
    }
}
