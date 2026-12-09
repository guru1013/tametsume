use super::spec::{KEYS, Rule, TYPES};
use super::*;
use crate::Wearer;

fn table(text: &str) -> toml::Table {
    text.parse::<toml::Table>().unwrap()
}

fn wearer() -> Wearer {
    Wearer::new("standard").unwrap()
}

/// A type with a few lines of its own settings.
fn weapon(kind: &str, extra: &str) -> toml::Table {
    table(&format!("type = \"{kind}\"\n{extra}"))
}

fn codes(kind: &str, extra: &str) -> Vec<&'static str> {
    let w = wearer();
    assemble(&weapon(kind, extra), &w).unwrap().issues(&w).0.iter().map(|i| i.code).collect()
}

#[test]
fn every_type_is_a_clean_closed_believable_weapon() {
    let w = wearer();
    for kind in TYPES {
        let a = assemble(&weapon(kind, ""), &w).unwrap();
        let (issues, metrics) = a.issues(&w);
        assert!(issues.is_empty(), "{kind}: {:?}", issues.iter().map(|i| (i.code, i.message.clone())).collect::<Vec<_>>());
        for s in &a.solids {
            assert_eq!(s.open_edges(), 0, "{kind}/{} is open", s.label);
            assert!(s.volume().0 > 0.0, "{kind}/{} has no volume", s.label);
        }
        let (low, high) = check::mass_range(kind);
        let kg = metrics["mass_kg"].as_f64().unwrap() as f32;
        assert!(kg > low && kg < high, "{kind} {kg} kg");
        assert!(a.length > 0.15 && a.handle > 0.04, "{kind}");
    }
}

#[test]
fn the_weights_are_what_a_real_one_weighs() {
    let w = wearer();
    // Real-world ranges, narrower than the check's, for a plain example of each.
    let believable = [
        ("katana", 0.9, 1.5),
        ("greatsword", 2.5, 5.0),
        ("sword", 0.9, 1.7),
        ("daggers", 0.2, 0.6),
        ("spear", 1.2, 3.0),
        ("scythe", 2.0, 4.5),
        ("warhammer", 2.0, 6.0),
        ("staff", 0.8, 2.5),
        ("pistol", 0.6, 1.4),
        ("rifle", 2.5, 5.0),
    ];
    for (kind, low, high) in believable {
        let kg = assemble(&weapon(kind, ""), &w).unwrap().kg;
        assert!(kg >= low && kg <= high, "{kind}: {kg:.2} kg is not in {low} to {high}");
    }
}

#[test]
fn anime_widens_the_picture_but_not_the_weight() {
    let w = wearer();
    let plain = assemble(&weapon("katana", "anime = 0.0"), &w).unwrap();
    let bold = assemble(&weapon("katana", "anime = 2.0"), &w).unwrap();
    assert!((plain.kg - bold.kg).abs() < 1e-4);
    assert!(bold.drawn_kg > plain.drawn_kg * 1.5);
    assert!((plain.drawn_kg - plain.kg).abs() < 1e-4, "real proportions are as drawn");
}

#[test]
fn a_heavy_blade_weighs_more() {
    let w = wearer();
    let thin = assemble(&weapon("sword", ""), &w).unwrap().kg;
    let thick = assemble(&weapon("sword", "[blade]\nthickness = 0.01"), &w).unwrap().kg;
    assert!(thick > thin * 1.4);
}

#[test]
fn the_balance_point_follows_the_weight() {
    let w = wearer();
    let hammer = assemble(&weapon("warhammer", ""), &w).unwrap();
    let staff = assemble(&weapon("staff", "[head]\nsize = 0.02"), &w).unwrap();
    // A hammer's head is forward of the grip; a light staff balances near the middle.
    assert!(-hammer.centre.z > 0.4 && -hammer.centre.z < hammer.length);
    assert!(-staff.centre.z < -hammer.centre.z);
    let sword = assemble(&weapon("sword", ""), &w).unwrap();
    assert!(-sword.centre.z > 0.03 && -sword.centre.z < 0.25, "{}", -sword.centre.z);
}

#[test]
fn length_and_handle_are_measured_from_the_grip() {
    let w = wearer();
    let a = assemble(&weapon("katana", ""), &w).unwrap();
    let blade = 0.72;
    // Blade, guard and the grip's front: grip to tip a little over the blade, the butt behind.
    assert!(a.length > blade + 0.05 && a.length < blade + 0.12, "{}", a.length);
    assert!(a.handle > 0.2 && a.handle < 0.3, "{}", a.handle);
    let longer = assemble(&weapon("katana", "[blade]\nlength = 0.9"), &w).unwrap();
    assert!((longer.length - a.length - 0.18).abs() < 0.01);
    let spear = assemble(&weapon("spear", ""), &w).unwrap();
    assert!(spear.handle > 0.6 && spear.length > 1.2);
}

#[test]
fn the_motion_block_names_what_the_motion_tool_reads() {
    let w = wearer();
    let part = build(&weapon("katana", ""), &w).unwrap();
    let block = part.meta["motion"]["weapon_toml"].as_str().unwrap();
    let parsed: toml::Table = block.parse().unwrap();
    let motion = parsed["weapon"].as_table().unwrap();
    assert_eq!(motion["kind"].as_str(), Some("sword"));
    for key in ["length", "handle", "gap", "lean", "mass"] {
        assert!(motion.contains_key(key), "{key}");
    }
    assert!((motion["length"].as_float().unwrap() - part.meta["length"].as_f64().unwrap()).abs() < 1e-3);
    assert!(motion.contains_key("edge"));
    let current: toml::Table = part.meta["motion"]["weapon_toml_current"].as_str().unwrap().parse().unwrap();
    assert!(current["weapon"].as_table().unwrap().contains_key("mass") && !current["weapon"].as_table().unwrap().contains_key("edge"));
    let basic: toml::Table = part.meta["motion"]["weapon_toml_basic"].as_str().unwrap().parse().unwrap();
    assert!(!basic["weapon"].as_table().unwrap().contains_key("mass"));
    let hammer = build(&weapon("warhammer", ""), &w).unwrap();
    let hammer: toml::Table = hammer.meta["motion"]["weapon_toml"].as_str().unwrap().parse().unwrap();
    assert_eq!(hammer["weapon"]["kind"].as_str(), Some("hammer"));
    assert!(hammer["weapon"].as_table().unwrap().contains_key("head"));
    let gun = build(&weapon("rifle", ""), &w).unwrap();
    assert!(gun.meta["muzzle"].is_array());
    assert!(gun.meta["muzzle"][2].as_f64().unwrap() < -0.4);
    assert!(build(&weapon("katana", ""), &w).unwrap().meta["muzzle"].is_null());
    // A dagger pair is the motion tool's `dual`, one blade's mass each.
    let pair = build(&weapon("daggers", ""), &w).unwrap();
    assert_eq!(pair.meta["motion"]["kind"], "dual");
    assert!(pair.pieces.iter().any(|p| p.bone == 7) && pair.pieces.iter().any(|p| p.bone == 10));
}

#[test]
fn colours_come_with_shade_tones() {
    let part = build(&weapon("katana", "[colors]\nblade = \"#ff0000\""), &wearer()).unwrap();
    let blade = &part.meta["colors"]["blade"];
    assert_eq!(blade["lit"], "#ff0000");
    let shade = blade["shade"].as_str().unwrap();
    assert_ne!(shade, "#ff0000");
    assert!(u8::from_str_radix(&shade[1..3], 16).unwrap() < 255);
}

// ---- Checks that fire ---------------------------------------------------------------------

#[test]
fn a_grip_too_short_for_a_hand_is_found() {
    assert!(codes("sword", "[grip]\nlength = 0.05").contains(&"handle_short"));
    assert!(!codes("sword", "[grip]\nlength = 0.09").contains(&"handle_short"));
    assert!(codes("pistol", "[gun]\ngrip_height = 0.05").contains(&"handle_short"));
    assert!(codes("spear", "[haft]\nbutt = 0.02").contains(&"handle_short"));
}

#[test]
fn a_grip_too_short_for_two_hands_is_found() {
    // A hand is 7.6 cm: 11 cm holds one but not two.
    assert!(codes("sword", "two_handed = true\n[grip]\nlength = 0.11").contains(&"handle_short"));
    assert!(!codes("sword", "[grip]\nlength = 0.11").contains(&"handle_short"));
    assert!(!codes("sword", "two_handed = true\n[grip]\nlength = 0.2").contains(&"handle_short"));
}

#[test]
fn a_second_hand_off_the_handle_is_found() {
    assert!(codes("katana", "[grip]\ngap = 0.4").contains(&"second_hand_off"));
    assert!(codes("katana", "[grip]\ngap = 0.03").contains(&"second_hand_off"));
    assert!(codes("katana", "[grip]\ngap = -0.2").contains(&"second_hand_off"));
    assert!(!codes("katana", "[grip]\ngap = 0.12").contains(&"second_hand_off"));
    assert!(codes("spear", "[haft]\nlength = 1.0\nbutt = 0.5\ngap = -0.9").contains(&"second_hand_off"));
    // A long gun's second hand belongs on its fore-end.
    assert!(codes("rifle", "[gun]\ngap = -0.8").contains(&"second_hand_off"));
    // One hand: nothing to place.
    assert!(!codes("sword", "[grip]\ngap = 0.7").contains(&"second_hand_off"));
}

#[test]
fn an_implausible_mass_is_found() {
    assert!(codes("katana", "[blade]\nthickness = 0.04\nwidth = 0.1").contains(&"implausible_mass"));
    assert!(codes("katana", "[blade]\nwidth = 0.01\nthickness = 0.002\nlength = 0.1\n[grip]\nlength = 0.1\ngap = 0.0\n[guard]\nstyle = \"none\"\n[pommel]\nstyle = \"none\"").contains(&"implausible_mass"));
    assert!(codes("greatsword", "[blade]\nlength = 0.2\nwidth = 0.03").contains(&"implausible_mass"));
    assert!(codes("warhammer", "[hammer]\nfill = 1.0\nwidth = 0.4").contains(&"implausible_mass"));
}

#[test]
fn a_weapon_too_long_to_carry_is_found() {
    assert!(codes("greatsword", "[blade]\nlength = 1.6").contains(&"floor_contact"));
    assert!(!codes("greatsword", "[blade]\nlength = 1.1").contains(&"floor_contact"));
    // A pole whose butt would dig in when it stands at the chest.
    assert!(codes("spear", "[haft]\nlength = 2.8\nbutt = 1.5\ngap = -0.45").contains(&"floor_contact"));
    // A scabbard that drags.
    let dragged = (0..30).any(|i| {
        let length = 1.0 + i as f32 * 0.02;
        let w = wearer();
        let issues = assemble(&weapon("greatsword", &format!("[blade]
length = {length}
[scabbard]
show = true")), &w).unwrap().issues(&w).0;
        issues.iter().any(|i| i.message.contains("scabbard hangs")) && !issues.iter().any(|i| i.message.contains("at the side"))
    });
    assert!(dragged, "some length drags the scabbard while the bare sword still carries");
    assert!(!codes("greatsword", "[scabbard]
show = true").contains(&"floor_contact"));
    // A taller wearer carries the same katana.
    let tall = Wearer::new("tall_model").unwrap();
    let a = assemble(&weapon("greatsword", "[blade]\nlength = 1.3"), &tall).unwrap();
    let short = assemble(&weapon("greatsword", "[blade]\nlength = 1.3"), &wearer()).unwrap();
    let low = |a: &Assembly, w: &Wearer| a.issues(w).1["lowest_carried_m"].as_f64().unwrap();
    assert!(low(&a, &tall) > low(&short, &wearer()));
}

#[test]
fn thin_parts_that_vanish_at_game_size_are_found() {
    let found = |extra: &str| {
        let w = wearer();
        assemble(&weapon("spear", extra), &w).unwrap().issues(&w).0.iter().any(|i| i.code == "thin_part")
    };
    assert!(found("anime = 0.0\n[ornament]\ntassel = 0.3\ncord = 0.001"));
    assert!(!found("[ornament]\ntassel = 0.3\ncord = 0.008"));
    // The same cord is visible when the character is drawn big.
    assert!(!found("game_height = 600\nanime = 0.0\n[ornament]\ntassel = 0.3\ncord = 0.003"));
    assert!(codes("katana", "anime = 0.0\n[blade]\nwidth = 0.012\nthickness = 0.0015").contains(&"thin_part"));
    // A real-proportion katana still reads at the default size.
    assert!(!codes("katana", "anime = 0.0").contains(&"thin_part"));
}

#[test]
fn a_blade_that_floats_off_the_grip_is_found() {
    let w = wearer();
    let mut a = assemble(&weapon("katana", ""), &w).unwrap();
    assert!(a.issues(&w).0.is_empty());
    for s in a.solids.iter_mut().filter(|s| s.label == "blade" && s.group == Group::Main) {
        s.map(|p| p + vec3(0.0, 0.0, -0.06));
    }
    let (issues, _) = a.issues(&w);
    let floating = issues.iter().find(|i| i.code == "floating").expect("a blade 6 cm out is floating");
    assert!(floating.message.contains("blade"));
    // 1 mm off still counts as joined.
    let mut a = assemble(&weapon("katana", ""), &w).unwrap();
    for s in a.solids.iter_mut().filter(|s| s.label == "pommel") {
        s.map(|p| p + vec3(0.0, 0.0, 0.0007));
    }
    assert!(!a.issues(&w).0.iter().any(|i| i.code == "floating"));
    // A head off the end of a haft.
    let mut staff = assemble(&weapon("staff", ""), &w).unwrap();
    for s in staff.solids.iter_mut().filter(|s| s.label == "orb" || s.label == "prong") {
        s.map(|p| p + vec3(0.0, 0.0, -0.05));
    }
    assert!(staff.issues(&w).0.iter().any(|i| i.code == "floating"));
}

#[test]
fn a_part_with_a_hole_is_found() {
    let w = wearer();
    let mut a = assemble(&weapon("sword", ""), &w).unwrap();
    let guard = a.solids.iter_mut().find(|s| s.label == "grip").unwrap();
    guard.tris.pop();
    let (issues, _) = a.issues(&w);
    assert!(issues.iter().any(|i| i.code == "open_mesh" && i.message.contains("grip")));
    // Faces turned inside out.
    let mut a = assemble(&weapon("sword", ""), &w).unwrap();
    for t in &mut a.solids[0].tris {
        t.swap(1, 2);
    }
    assert!(a.issues(&w).0.iter().any(|i| i.code == "open_mesh"));
}

// ---- The file -----------------------------------------------------------------------------

#[test]
fn bad_files_say_what_is_allowed() {
    let w = wearer();
    let err = |extra: &str, kind: &str| match build(&weapon(kind, extra), &w) {
        Ok(_) => panic!("accepted: {extra}"),
        Err(e) => e,
    };
    assert!(err("[blade]\nlenth = 1", "katana").contains("unknown key `blade.lenth`"));
    assert!(err("[blade]\nlenth = 1", "katana").contains("length"));
    assert!(err("[blade]\nlength = 9", "katana").contains("from 0.08 to 2"));
    assert!(err("[blade]\ntip = \"hook\"", "katana").contains("one of point, kissaki"));
    assert!(err("[gun]\nbarrel = 0.1", "katana").contains("no `gun` table"));
    assert!(err("[blade]\nlength = 1", "pistol").contains("no `blade` table"));
    assert!(err("[colors]\nblade = \"red\"", "katana").contains("#a0b4c8"));
    assert!(err("anime = 5", "katana").contains("0 to 2") || err("anime = 5", "katana").contains("0 and 2") || err("anime = 5", "katana").contains("from 0"));
    assert!(err("sheen = 1", "katana").contains("unknown key `sheen`"));
    assert!(err("blade = 3", "katana").contains("must be a table"));
    assert!(err("two_handed = true", "daggers").contains("one in each hand"));
    assert!(build(&table("anime = 1"), &w).is_err());
    assert!(build(&table("type = \"axe\""), &w).err().unwrap().contains("katana"));
    assert!(err("[grip]\nwraps = 2.5", "katana").contains("whole number"));
}

#[test]
fn every_key_is_in_the_guide() {
    for (table, key, _) in KEYS {
        assert!(GUIDE.contains(key), "{table}.{key} is not in the guide");
    }
    for kind in TYPES {
        assert!(GUIDE.contains(kind), "{kind}");
    }
    for code in ["face_off_swing", "open_mesh", "floating", "handle_short", "second_hand_off", "implausible_mass", "floor_contact", "thin_part", "frame_not_unit", "frame_not_orthogonal", "frame_left_handed", "frame_off_geometry", "socket_off_mesh"] {
        assert!(GUIDE.contains(code), "{code}");
    }
}

/// Every setting at both ends of its range, and every word, on every type: whatever the file
/// says, the solids stay closed and joined and the numbers stay numbers.
#[test]
fn no_setting_breaks_the_geometry() {
    let w = wearer();
    let mut built = 0;
    let mut broken: Vec<String> = Vec::new();
    for kind in TYPES {
        let base = assemble(&weapon(kind, ""), &w).unwrap();
        for (table, key, rule) in KEYS {
            if *table != "" && !base.spec.has(table) {
                continue;
            }
            let values: Vec<String> = match rule {
                Rule::Num(low, high, _) => vec![low.to_string(), high.to_string()],
                Rule::Int(low, high, _) => vec![low.to_string(), high.to_string()],
                Rule::Flag(_) => vec!["true".into(), "false".into()],
                Rule::One(words) => words.iter().map(|w| format!("\"{w}\"")).collect(),
                Rule::Color(_) => continue,
            };
            for value in values {
                let text = if table.is_empty() { format!("{key} = {value}") } else { format!("[{table}]\n{key} = {value}") };
                let text = if *key == "two_handed" && kind == "daggers" { continue } else { text };
                let a = match assemble(&weapon(kind, &text), &w) {
                    Ok(a) => a,
                    // The only refusal a valid value can meet is two settings that cannot go together.
                    Err(e) if e.contains("needs to be at least") => continue,
                    Err(e) => panic!("{kind} {text}: {e}"),
                };
                built += 1;
                for s in &a.solids {
                    assert_eq!(s.open_edges(), 0, "{kind} {text}: `{}` is open", s.label);
                    assert!(s.volume().0 > 0.0, "{kind} {text}: `{}` has no volume", s.label);
                    assert!(s.points.iter().all(|p| p.is_finite()), "{kind} {text}");
                }
                let (issues, _) = a.issues(&w);
                for bad in issues.iter().filter(|i| i.code == "open_mesh" || i.code == "floating") {
                    broken.push(format!("{kind} {}: {} {}", text.replace('\n', " "), bad.code, bad.message));
                }
                assert!(a.kg.is_finite() && a.kg > 0.0 && a.length > 0.0 && a.handle > 0.0, "{kind} {text}");
            }
        }
    }
    assert!(broken.is_empty(), "{} broken:
{}", broken.len(), broken.join("
"));
    assert!(built > 450, "{built}");
}

#[test]
fn every_shipped_example_builds_clean() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon");
    let mut count = 0;
    let mut kinds = std::collections::BTreeSet::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let file = table(&std::fs::read_to_string(&path).unwrap());
        let wearer = Wearer::new(file.get("wearer").and_then(|v| v.as_str()).unwrap_or("standard")).unwrap();
        let spec = file["weapon"].as_table().unwrap();
        let a = assemble(spec, &wearer).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let (issues, _) = a.issues(&wearer);
        assert!(issues.is_empty(), "{}: {:?}", path.display(), issues.iter().map(|i| (i.code, i.message.clone())).collect::<Vec<_>>());
        kinds.insert(a.spec.kind);
        count += 1;
    }
    assert!(count >= 18);
    assert_eq!(kinds.len(), TYPES.len(), "an example of every type");
    // One through the whole pipeline, picture and files included.
    let text = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/weapon/katana.toml")).unwrap();
    let built = crate::build_text(&text, &std::env::temp_dir().join("tametsume-weapon-examples")).unwrap();
    assert!(built.ok);
}

#[test]
fn the_sheet_and_the_model_are_written() {
    let text = "kind = \"weapon\"\nname = \"scythe_test\"\n[weapon]\ntype = \"scythe\"\n";
    let out = std::env::temp_dir().join("tametsume-weapon-sheet");
    let built = crate::build_text(text, &out).unwrap();
    assert!(built.ok);
    assert!(std::fs::metadata(&built.sheet).unwrap().len() > 20_000);
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("scythe_test.part.json")).unwrap()).unwrap();
    assert_eq!(meta["type"], "scythe");
    assert!(meta["motion"]["weapon_toml"].as_str().unwrap().contains("kind = \"hammer\""));
    let glb = std::fs::read(out.join("scythe_test.glb")).unwrap();
    assert_eq!(&glb[..4], b"glTF");
}

#[test]
fn a_weapon_stays_out_of_the_wearer() {
    // The scabbard lies against the hip and not through it.
    let w = wearer();
    let a = assemble(&weapon("katana", ""), &w).unwrap();
    let worst = a.solids.iter().filter(|s| s.group == Group::Worn).flat_map(|s| s.points.iter()).filter(|p| p.distance(w.joint("leftHand").unwrap()) > 0.12).map(|&p| w.distance(p)).fold(f32::MAX, f32::min);
    assert!(worst > -0.002, "{worst}");
}

#[test]
fn it_works_on_other_bodies() {
    for body in ["slender", "muscular_male", "tall_model", "robot"] {
        let w = Wearer::new(body).unwrap();
        for kind in TYPES {
            let a = assemble(&weapon(kind, ""), &w).unwrap();
            let (issues, _) = a.issues(&w);
            assert!(!issues.iter().any(|i| i.level == "error"), "{body} {kind}: {:?}", issues.iter().map(|i| (i.code, i.message.clone())).collect::<Vec<_>>());
        }
    }
}

/// The game-size picture of the shared sheet looks along the weapon; turn the weapon side-on
/// to see how it reads from the side at that size. `WEAPON_OUT` names a directory.
#[test]
#[ignore = "writes pictures to look at"]
fn side_on_at_game_size() {
    let out = std::path::PathBuf::from(std::env::var("WEAPON_OUT").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let w = wearer();
    for kind in TYPES {
        let mut part = build(&weapon(kind, ""), &w).unwrap();
        let pivot = palm(&w, "right");
        let turn = glam::Quat::from_rotation_y(-70.0f32.to_radians());
        for p in part.pieces.iter_mut().filter(|p| p.bone != 0) {
            for v in &mut p.positions {
                *v = pivot + turn * (*v - pivot);
            }
            for n in &mut p.normals {
                *n = turn * *n;
            }
        }
        std::fs::write(out.join(format!("{kind}.png")), crate::output::sheet(&part, &w).png().unwrap()).unwrap();
    }
}

#[test]
fn a_hammer_head_turned_off_the_swing_is_found() {
    let w = wearer();
    for style in ["block", "mallet", "drum"] {
        let a = assemble(&weapon("warhammer", &format!("[hammer]
style = \"{style}\"")), &w).unwrap();
        assert!(!a.issues(&w).0.iter().any(|i| i.code == "face_off_swing"), "{style}");
        let axis = a.solids.iter().find(|s| s.label == "hammer").unwrap().axis().unwrap();
        assert!(axis.dot(Vec3::Y).abs() > 0.99, "{style}: {axis}");
    }
    // The head standing up on the haft, its faces along it, or turned to hit with its flank.
    for turn in [glam::Quat::from_rotation_x(90f32.to_radians()), glam::Quat::from_rotation_z(90f32.to_radians()), glam::Quat::from_rotation_x(50f32.to_radians())] {
        let mut a = assemble(&weapon("warhammer", ""), &w).unwrap();
        for s in a.solids.iter_mut().filter(|s| s.label == "hammer") {
            let pivot = s.bounds();
            let centre = (pivot.0 + pivot.1) / 2.0;
            s.map(|p| centre + turn * (p - centre));
        }
        assert!(a.issues(&w).0.iter().any(|i| i.code == "face_off_swing"));
    }
    // Other weapons are not judged by it.
    assert!(!codes("scythe", "").contains(&"face_off_swing"));
}

#[test]
fn the_hammer_variants_are_hammers() {
    let w = wearer();
    let mallet = assemble(&weapon("warhammer", "[hammer]
style = \"mallet\"
width = 0.3
face = 0.2
top_spike = 0.0
fill = 0.12"), &w).unwrap();
    let pick = assemble(&weapon("warhammer", "[hammer]
back = \"spike\"
width = 0.36
face = 0.06
fill = 0.5"), &w).unwrap();
    assert!(mallet.kg > pick.kg);
    for a in [&mallet, &pick] {
        assert!(a.issues(&w).0.iter().all(|i| i.code != "open_mesh" && i.code != "floating"));
    }
}

fn frame_codes(a: &Assembly, w: &Wearer) -> Vec<&'static str> {
    a.issues(w).0.iter().map(|i| i.code).collect()
}

#[test]
fn every_type_has_a_right_handed_unit_frame_with_sockets() {
    let w = wearer();
    for kind in TYPES {
        let part = build(&weapon(kind, ""), &w).unwrap();
        let f = &part.meta["frame"];
        let v = |k: &str| {
            let a = f[k].as_array().unwrap_or_else(|| panic!("{kind}: no {k}"));
            Vec3::new(a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32, a[2].as_f64().unwrap() as f32)
        };
        let (p, e, fl) = (v("point"), v("edge"), v("flat"));
        for x in [p, e, fl] {
            assert!((x.length() - 1.0).abs() < 1e-3, "{kind}");
        }
        assert!(p.dot(e).abs() < 0.02 && p.dot(fl).abs() < 0.02 && e.dot(fl).abs() < 0.02, "{kind}");
        assert!(p.cross(e).dot(fl) > 0.99, "{kind}");
        for socket in ["tip", "butt", "guard", "head", "mass_centre"] {
            if socket == "guard" || socket == "head" {
                continue;
            }
            assert!(f["sockets"][socket].is_array(), "{kind}: {socket}");
        }
        // The arrows are for the check sheet, not the model a game draws.
        assert!(part.pieces.iter().all(|p| !p.name.starts_with("frame_")), "{kind}");
        assert!(crate::weapon::sheet_marks(&part, &w).iter().any(|p| p.name == "frame_point"), "{kind}");
    }
    let gun = build(&weapon("pistol", ""), &w).unwrap();
    assert!(gun.meta["frame"]["sockets"]["muzzle"].is_array());
    let katana = build(&weapon("katana", ""), &w).unwrap();
    assert!(katana.meta["frame"]["sockets"]["sheath_mouth"].is_array());
    assert_eq!(katana.meta["frame"]["double_edge"], false);
    assert_eq!(build(&weapon("greatsword", ""), &w).unwrap().meta["frame"]["double_edge"], true);
    let shown = build(&weapon("warhammer", "show_frame = true"), &w).unwrap();
    assert!(shown.pieces.iter().any(|p| p.name.starts_with("frame_")));
    assert!(crate::weapon::sheet_marks(&shown, &w).is_empty(), "not drawn twice");
}

#[test]
fn a_broken_frame_is_found() {
    let w = wearer();
    let mut a = assemble(&weapon("katana", ""), &w).unwrap();
    assert!(frame_codes(&a, &w).is_empty());
    let good = a.frame.clone();
    // The edge on the spine side.
    a.frame.edge = -good.edge;
    a.frame.flat = a.frame.point.cross(a.frame.edge);
    assert!(frame_codes(&a, &w).contains(&"frame_off_geometry"), "swapped edge");
    // The edge turned onto the flat.
    a.frame = good.clone();
    a.frame.edge = good.flat;
    a.frame.flat = a.frame.point.cross(a.frame.edge);
    assert!(frame_codes(&a, &w).contains(&"frame_off_geometry"), "edge on the flat");
    // The point flipped, flat left alone: the tip is not where the point goes.
    a.frame = good.clone();
    a.frame.point = -good.point;
    let c = frame_codes(&a, &w);
    assert!(c.contains(&"frame_off_geometry") || c.contains(&"frame_left_handed"), "flipped point {c:?}");
    // Not unit, not square, not right-handed.
    a.frame = good.clone();
    a.frame.edge *= 1.3;
    assert!(frame_codes(&a, &w).contains(&"frame_not_unit"));
    a.frame = good.clone();
    a.frame.edge = (good.edge + good.point * 0.4).normalize();
    assert!(frame_codes(&a, &w).contains(&"frame_not_orthogonal"));
    a.frame = good.clone();
    a.frame.flat = -good.flat;
    assert!(frame_codes(&a, &w).contains(&"frame_left_handed"));
    // A socket off the mesh.
    a.frame = good.clone();
    a.frame.sockets.insert("guard".into(), Vec3::new(0.0, 0.4, -0.3));
    assert!(frame_codes(&a, &w).contains(&"socket_off_mesh"));
    a.frame = good.clone();
    a.frame.sockets.insert("tip".into(), Vec3::new(0.0, 0.0, -2.0));
    assert!(frame_codes(&a, &w).contains(&"socket_off_mesh"));
    // A scythe cuts toward the grip with its inner edge: strike down the blade is wrong.
    let mut sc = assemble(&weapon("scythe", ""), &w).unwrap();
    assert!(frame_codes(&sc, &w).is_empty());
    assert!(sc.frame.strike.dot(Vec3::Z) > 0.99, "{}", sc.frame.strike);
    sc.frame.strike = Vec3::NEG_Y;
    assert!(frame_codes(&sc, &w).contains(&"frame_off_geometry"), "scythe strike along the edge axis");
    sc.frame.strike = Vec3::NEG_Z;
    assert!(frame_codes(&sc, &w).contains(&"frame_off_geometry"), "scythe strike toward the tip");
    // A katana's strike on the spine side fails too.
    let mut k = assemble(&weapon("katana", ""), &w).unwrap();
    k.frame.strike = Vec3::Y;
    assert!(frame_codes(&k, &w).contains(&"frame_off_geometry"), "katana strike on the spine");
    // A hammer whose edge points at its back, and a gun whose point is off the barrel.
    let mut h = assemble(&weapon("warhammer", ""), &w).unwrap();
    assert!(frame_codes(&h, &w).is_empty());
    h.frame.edge = -h.frame.edge;
    h.frame.flat = h.frame.point.cross(h.frame.edge);
    assert!(frame_codes(&h, &w).contains(&"frame_off_geometry"), "hammer edge swapped");
    let mut g = assemble(&weapon("rifle", ""), &w).unwrap();
    g.frame.point = Vec3::new(0.0, 0.3, -1.0).normalize();
    assert!(frame_codes(&g, &w).iter().any(|c| c.starts_with("frame_")), "gun point off the barrel");
}
