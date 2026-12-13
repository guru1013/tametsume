use super::*;
use crate::Issue;
use tametsume_character::figure;

const PRESETS: [&str; 8] = ["sneaker", "loafer", "knee_boot", "armoured_boot", "heels", "sandals", "geta", "tabi"];

fn spec(preset: &str, extra: &str) -> toml::Table {
    format!("preset = \"{preset}\"\n{extra}").parse().unwrap()
}

fn made(preset: &str, body: &str) -> (Part, Wearer) {
    let wearer = Wearer::new(body).unwrap();
    (build(&spec(preset, ""), &wearer).unwrap(), wearer)
}

fn codes(issues: &[Issue]) -> Vec<&'static str> {
    issues.iter().map(|i| i.code).collect()
}

fn on_every_body(preset: &str) {
    for (body, _) in figure::presets() {
        let (part, wearer) = made(preset, body);
        let errors: Vec<String> = part.issues.iter().filter(|i| i.level == "error").map(|i| format!("{}: {}", i.code, i.message)).collect();
        assert!(errors.is_empty(), "{preset} on {body}: {errors:?}");
        let _ = wearer;
    }
}

#[test]
fn sneaker_fits_every_body() {
    on_every_body("sneaker");
}
#[test]
fn loafer_fits_every_body() {
    on_every_body("loafer");
}
#[test]
fn knee_boot_fits_every_body() {
    on_every_body("knee_boot");
}
#[test]
fn armoured_boot_fits_every_body() {
    on_every_body("armoured_boot");
}
#[test]
fn heels_fit_every_body() {
    on_every_body("heels");
}
#[test]
fn sandals_fit_every_body() {
    on_every_body("sandals");
}
#[test]
fn geta_fit_every_body() {
    on_every_body("geta");
}
#[test]
fn tabi_fit_every_body() {
    on_every_body("tabi");
}

#[test]
fn the_list_of_presets_is_the_list_tested() {
    assert_eq!(design::presets().len(), PRESETS.len());
    for p in PRESETS {
        assert!(design::presets().contains(&p), "{p}");
    }
}

/// A change to every vertex of one side, mirrored for the other so the pair stays a pair.
fn reshape(part: &mut Part, left: impl Fn(&str, Vec3, &mut [(u8, f32); 4]) -> Vec3) {
    for p in &mut part.pieces {
        let right = p.name.starts_with("right_");
        for i in 0..p.positions.len() {
            let mirror = |v: Vec3| if right { vec3(-v.x, v.y, v.z) } else { v };
            let name = p.name.replacen("right_", "left_", 1);
            let mut w = p.weights[i].map(|(b, x)| (if right && x > 0.0 { b - 4 } else { b }, x));
            let moved = left(&name, mirror(p.positions[i]), &mut w);
            p.positions[i] = mirror(moved);
            p.weights[i] = w.map(|(b, x)| (if right && x > 0.0 { b + 4 } else { b }, x));
        }
    }
}

fn judged(part: &Part, wearer: &Wearer) -> Vec<&'static str> {
    codes(&rejudge(&part.pieces, &part.meta, wearer))
}

#[test]
fn a_shoe_inside_the_foot_is_caught() {
    let (mut part, wearer) = made("sneaker", "standard");
    let ankle = wearer.joint("leftFoot").unwrap();
    reshape(&mut part, |_, p, _| vec3(ankle.x + (p.x - ankle.x) * 0.8, p.y, p.z * 0.9));
    assert!(judged(&part, &wearer).contains(&"foot_through"));
}

#[test]
fn a_shaft_that_rides_the_foot_cuts_the_calf() {
    let (mut part, wearer) = made("knee_boot", "standard");
    assert!(!judged(&part, &wearer).contains(&"ankle_cut"));
    let rig = Rig::new(&wearer);
    // The same boot with every vertex of the shaft weighted to the foot.
    reshape(&mut part, |_, p, w| {
        if p.y > rig.ankle.y + 0.03 {
            *w = rig::weights(0.0, 0.0);
        }
        p
    });
    assert!(judged(&part, &wearer).contains(&"ankle_cut"));
}

#[test]
fn a_shaft_that_is_too_tight_cuts_the_calf_when_the_ankle_bends() {
    // Not weighted wrongly but made too snug: the skin and the shoe each follow their own
    // weights, and the difference is what the ankle's bend shows.
    let (mut part, wearer) = made("knee_boot", "standard");
    let ankle = wearer.joint("leftFoot").unwrap();
    reshape(&mut part, |_, p, _| {
        if p.y > ankle.y + 0.02 && p.y < ankle.y + 0.12 {
            let c = vec3(ankle.x, p.y, 0.0);
            let off = p - c;
            c + vec3(off.x * 0.7, 0.0, off.z * 0.7)
        } else {
            p
        }
    });
    let found = judged(&part, &wearer);
    assert!(found.contains(&"foot_through") || found.contains(&"ankle_cut"));
}

#[test]
fn a_forefoot_that_does_not_follow_the_toes_is_caught() {
    let (mut part, wearer) = made("sneaker", "standard");
    assert!(!judged(&part, &wearer).contains(&"toes_cut"));
    let rig = Rig::new(&wearer);
    reshape(&mut part, |_, p, w| {
        if p.z < rig.ball.z + 0.03 && p.y > 0.004 {
            *w = rig::weights(0.0, 0.0);
        }
        p
    });
    assert!(judged(&part, &wearer).contains(&"toes_cut"));
}

#[test]
fn a_sole_off_the_floor_is_caught() {
    let (part, wearer) = made("sneaker", "standard");
    let rig = Rig::new(&wearer);
    let ankle = wearer.joint("leftFoot").unwrap();
    let lowest = |p: &Part| {
        let pose = pose_of(&p.meta);
        p.pieces.iter().filter(|q| q.name.starts_with("left_")).flat_map(|q| q.positions.iter().zip(&q.weights)).map(|(v, w)| rig.posed(*v, w, pose).y).fold(f32::MAX, f32::min)
    };
    let again = |lift: f32, tilt: f32| {
        let mut p = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
        reshape(&mut p, |_, v, _| {
            let (dx, dy) = (v.x - ankle.x, v.y);
            vec3(ankle.x + dx * tilt.cos() - dy * tilt.sin(), dx * tilt.sin() + dy * tilt.cos() + lift, v.z)
        });
        p
    };
    let said = |p: &Part| -> Vec<String> { rejudge(&p.pieces, &p.meta, &wearer).into_iter().filter(|i| i.code == "sole_floor").map(|i| i.message).collect() };
    assert!(said(&part).is_empty());
    assert!(said(&again(0.012, 0.0)).iter().any(|m| m.contains("floats")));
    assert!(said(&again(-0.012, 0.0)).iter().any(|m| m.contains("sinks")));
    // Rolled on its edge, then lowered until the lowest point just touches.
    let rolled = again(0.0, 0.05);
    let rolled = again(-lowest(&rolled), 0.05);
    assert!(lowest(&rolled).abs() < 0.0005);
    assert!(said(&rolled).iter().any(|m| m.contains("not flat")), "{:?}", said(&rolled));
}

#[test]
fn a_heel_that_does_not_stand_is_caught() {
    let (mut part, wearer) = made("heels", "standard");
    // Cut the spike: its pieces are the `heel`.
    part.pieces.retain(|p| !p.name.ends_with("_heel"));
    let found = rejudge(&part.pieces, &part.meta, &wearer);
    assert!(found.iter().any(|i| i.code == "sole_floor"), "{:?}", codes(&found));
}

#[test]
fn shoes_that_are_not_mirrors_are_caught() {
    let (mut part, wearer) = made("sneaker", "standard");
    assert!(!judged(&part, &wearer).contains(&"not_mirrored"));
    let right = part.pieces.iter_mut().find(|p| p.name == "right_upper").unwrap();
    right.positions[100].z += 0.004;
    assert!(judged(&part, &wearer).contains(&"not_mirrored"));
    let (mut part, wearer) = made("sneaker", "standard");
    let right = part.pieces.iter_mut().find(|p| p.name == "right_upper").unwrap();
    right.weights[50] = [(rig::LEG, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
    assert!(judged(&part, &wearer).contains(&"not_mirrored"));
}

#[test]
fn a_shoe_too_small_or_too_large_is_caught() {
    let (part, wearer) = made("sneaker", "standard");
    let ankle = wearer.joint("leftFoot").unwrap();
    for (k, code) in [(0.8, "too_small"), (1.5, "too_large")] {
        let mut p = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
        reshape(&mut p, |_, v, _| vec3(ankle.x + (v.x - ankle.x) * k, v.y, v.z * k));
        assert!(judged(&p, &wearer).contains(&code), "{code}");
    }
}

#[test]
fn shoes_the_colour_of_skin_are_unreadable() {
    let (mut part, wearer) = made("sneaker", "standard");
    assert!(!judged(&part, &wearer).contains(&"unreadable"));
    for p in &mut part.pieces {
        p.color = [214, 204, 196];
    }
    assert!(judged(&part, &wearer).contains(&"unreadable"));
    // And one that is too small to see is, whatever its colour.
    let (mut part, wearer) = made("sandals", "standard");
    for p in &mut part.pieces {
        p.color = [214, 204, 196];
    }
    assert!(judged(&part, &wearer).contains(&"unreadable"));
}

#[test]
fn a_steep_heel_warns_and_a_flat_one_does_not() {
    let (heels, _) = made("heels", "standard");
    assert!(heels.issues.iter().any(|i| i.code == "steep_foot" && i.level == "warning"));
    assert!(heels.meta["pose"]["foot_rotate_x_deg"].as_f64().unwrap() < -30.0);
    let (flat, _) = made("sneaker", "standard");
    assert!(flat.issues.iter().all(|i| i.code != "steep_foot"));
}

#[test]
fn the_pose_puts_the_soles_on_the_floor() {
    for preset in PRESETS {
        let (part, wearer) = made(preset, "tall_model");
        let pose = pose_of(&part.meta);
        let rig = Rig::new(&wearer);
        let mut low = f32::MAX;
        for p in part.pieces.iter().filter(|p| p.name.starts_with("left_")) {
            for (v, w) in p.positions.iter().zip(&p.weights) {
                low = low.min(rig.posed(*v, w, pose).y);
            }
        }
        assert!(low.abs() < 0.0015, "{preset}: lowest point {low}");
        // The sole under the heel is the number meta gives.
        let heel = rig.posed(rig.heel(), &rig::weights(0.0, 0.0), pose).y;
        let said = part.meta["sole_heel_m"].as_f64().unwrap() as f32;
        assert!((heel - said).abs() < 0.003 || preset == "geta", "{preset}: {heel} against {said}");
    }
}

#[test]
fn the_right_shoe_is_the_left_one_mirrored() {
    let (part, _) = made("armoured_boot", "athletic");
    for l in part.pieces.iter().filter(|p| p.name.starts_with("left_")) {
        let r = part.pieces.iter().find(|p| p.name == l.name.replace("left_", "right_")).unwrap();
        assert_eq!(l.positions.len(), r.positions.len());
        for (a, b) in l.positions.iter().zip(&r.positions) {
            assert!((a.x + b.x).abs() < 1e-6 && a.y == b.y && a.z == b.z);
        }
        for (a, b) in l.weights.iter().zip(&r.weights) {
            for (x, y) in a.iter().zip(b) {
                assert!(x.1 == y.1 && (x.1 == 0.0 || y.0 == x.0 + 4));
            }
        }
    }
}

#[test]
fn skin_weights_bend_at_the_ball_and_hold_the_shin() {
    let (part, wearer) = made("knee_boot", "standard");
    let rig = Rig::new(&wearer);
    for p in part.pieces.iter().filter(|p| p.name == "left_upper") {
        for (v, w) in p.positions.iter().zip(&p.weights) {
            assert!((w.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-3);
            if v.z < rig.ball.z - 0.03 {
                assert!(w[2].0 == rig::TOES && w[2].1 > 0.95, "toes at {v:?}: {w:?}");
            }
            if v.y > rig.ankle.y + 0.12 {
                assert!(w[0].0 == rig::LEG && w[0].1 > 0.99, "shin at {v:?}: {w:?}");
            }
        }
    }
}

#[test]
fn bad_data_is_an_error_that_says_what_is_allowed() {
    let wearer = Wearer::new("standard").unwrap();
    for (text, say) in [
        ("preset = \"clogs\"", "one of"),
        ("heel = 300", "3..130"),
        ("sole = 30\nheel = 20", "under `sole`"),
        ("toe_round = 2", "0..1"),
        ("color = \"red\"", "colour like"),
        ("laces = 3.5", "whole number"),
        ("heel_shape = \"spike\"", "one of wedge"),
        ("shaft = 0.05", "0.15..0.95"),
        ("flarre = 3", "unknown key"),
        ("upper = \"geta\"\nsole = 40\nheel = 50", "geta"),
        ("preset = \"sandals\"\nlaces = 2", "open footwear"),
        ("sole = 10\nheel = 120", "at most 85"),
    ] {
        let table: toml::Table = text.parse().unwrap();
        let error = build(&table, &wearer).err().unwrap_or_else(|| panic!("`{text}` was accepted"));
        assert!(error.contains(say), "`{text}`: {error}");
    }
}

#[test]
fn the_guide_names_every_key_and_every_code() {
    for key in design::field_names() {
        assert!(GUIDE.contains(&format!("`{key}`")), "{key}");
    }
    for preset in design::presets() {
        assert!(GUIDE.contains(preset), "{preset}");
    }
    for code in CODES {
        assert!(GUIDE.contains(&format!("`{code}`")), "{code}");
    }
}

#[test]
fn a_part_file_builds_through_the_shared_front_door() {
    let out = std::env::temp_dir().join("tametsume_shoes_test");
    let text = "kind = \"shoes\"\nname = \"t\"\nwearer = \"slender\"\n[shoes]\npreset = \"loafer\"\nheel = 40\n";
    let built = crate::build_text(text, &out).unwrap();
    assert!(built.ok, "{}", built.report);
    assert!(std::fs::read(out.join("t.part.json")).unwrap().len() > 100);
}

/// Look at the pair worn: `OUT=dir P=heels,sneaker B=standard cargo test pictures -- --ignored`.
#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    let body = std::env::var("B").unwrap_or("standard".into());
    let wearer = Wearer::new(&body).unwrap();
    let out = std::env::var("OUT").unwrap();
    for name in std::env::var("P").unwrap().split(',') {
        let part = build_with(&spec(name, ""), &wearer, make::Notch::Open, std::env::var("FLAT").map_or(0, |v| v.parse().unwrap_or(1))).unwrap();
        for i in &part.issues {
            println!("{name}: {} {}", i.code, i.message);
        }
        println!("{name}: {}", part.metrics);
        std::fs::write(format!("{out}/{name}_{body}_worn.png"), worn_sheet(&part, &wearer).unwrap().png().unwrap()).unwrap();
        std::fs::write(format!("{out}/{name}_{body}_ref.png"), worn_sheet_with(&part, &wearer, true).unwrap().png().unwrap()).unwrap();
    }
}


/// Every preset on every body, issues printed: `cargo test sweep -- --ignored --nocapture`.
#[test]
#[ignore]
fn sweep() {
    let bodies: Vec<&str> = figure::presets().iter().map(|p| p.0.as_str()).collect();
    std::thread::scope(|s| {
        for body in bodies {
            s.spawn(move || {
                for preset in PRESETS.into_iter().filter(|p| std::env::var("P").map_or(true, |e| e.contains(p))) {
                    let (part, _) = made(preset, body);
                    for i in part.issues.iter().filter(|i| i.code != "steep_foot") {
                        println!("{preset} on {body}: {} {}", i.code, &i.message[..i.message.len().min(150)]);
                    }
                }
            });
        }
    });
}





#[test]
fn a_tabi_split_that_is_only_drawn_is_caught() {
    let wearer = Wearer::new("standard").unwrap();
    let (part, _) = made("tabi", "standard");
    assert!(!judged(&part, &wearer).contains(&"toe_split"), "{:?}", part.issues.iter().map(|i| i.message.clone()).collect::<Vec<_>>());
    assert!(part.meta["toe_split"]["x"].is_number());
    // The same shoe with a whole toe: the split would be a seam and a colour at most.
    let whole = build_with(&spec("tabi", ""), &wearer, make::Notch::Whole, 0).unwrap();
    assert!(codes(&whole.issues).contains(&"toe_split"), "{:?}", codes(&whole.issues));
}

#[test]
fn a_heel_post_under_the_arch_is_caught() {
    let (mut part, wearer) = made("heels", "standard");
    assert!(!judged(&part, &wearer).contains(&"heel_post"), "{:?}", part.issues.iter().map(|i| i.message.clone()).collect::<Vec<_>>());
    reshape(&mut part, |name, p, _| if name.ends_with("_heel") { vec3(p.x, p.y, p.z - 0.025) } else { p });
    assert!(judged(&part, &wearer).contains(&"heel_post"));
    let (mut part, wearer) = made("heels", "standard");
    // Raked: the foot of the post a long way ahead of its top.
    reshape(&mut part, |name, p, _| if name.ends_with("_heel") { vec3(p.x, p.y, p.z - (0.05 - p.y).max(0.0) * 0.8) } else { p });
    assert!(judged(&part, &wearer).contains(&"heel_post"));
}

#[test]
fn a_tabi_toe_closed_across_the_tip_is_caught() {
    let wearer = Wearer::new("standard").unwrap();
    let closed = build_with(&spec("tabi", ""), &wearer, make::Notch::Closed, 0).unwrap();
    let said: Vec<String> = closed.issues.iter().filter(|i| i.code == "toe_split").map(|i| i.message.clone()).collect();
    assert!(said.iter().any(|m| m.contains("closed across the tip")), "{said:?}");
    let (open, _) = made("tabi", "standard");
    assert!(!codes(&open.issues).contains(&"toe_split"));
}

#[test]
fn a_boxy_heel_and_a_flat_instep_are_caught() {
    let wearer = Wearer::new("standard").unwrap();
    let flat = |preset: &str| build_with(&spec(preset, ""), &wearer, make::Notch::Open, 1).unwrap();
    let first = |preset: &str| build_with(&spec(preset, ""), &wearer, make::Notch::Open, 2).unwrap();
    let said = |part: &Part, code: &str| part.issues.iter().any(|i| i.code == code);
    // The straight wall behind the ankle drops into the heel with a corner.
    assert!(said(&flat("sneaker"), "heel_hollow"));
    // The instep a ramp from toe to shin.
    for preset in ["sneaker", "knee_boot", "armoured_boot"] {
        assert!(said(&flat(preset), "flat_instep"), "{preset}");
    }
    // The milder shape of the first attempt, which the eye still reads as flat, fails too.
    for preset in ["sneaker", "knee_boot", "tabi"] {
        let part = first(preset);
        assert!(said(&part, "heel_hollow") || said(&part, "flat_instep"), "{preset}");
    }
    for preset in ["sneaker", "knee_boot", "armoured_boot"] {
        assert!(said(&first(preset), "flat_instep"), "{preset}");
    }
    for preset in ["sneaker", "knee_boot", "tabi"] {
        assert!(said(&first(preset), "heel_hollow"), "{preset}");
    }
    // And the shipped shapes pass.
    for preset in ["sneaker", "knee_boot", "heels", "tabi"] {
        let (part, _) = made(preset, "standard");
        assert!(!said(&part, "heel_hollow") && !said(&part, "flat_instep"), "{preset}");
    }
}

#[test]
#[ignore]
fn print_instep() {
    let wearer = Wearer::new("standard").unwrap();
    for preset in ["sneaker", "knee_boot", "armoured_boot", "tabi"] {
        for profile in [0, 1, 2] {
            let part = build_with(&spec(preset, ""), &wearer, make::Notch::Open, profile).unwrap();
            let m = &part.metrics;
            println!("INSTEP {preset} {profile}: instep {} skin {} dome {} hollow {} corner {} standoff {} covered {} {:?}", m["instep_ratio"], m["skin_ratio"], m["dome_share"], m["hollow_mm"], m["corner_mm"], m["standoff_mm"], m["covered"], codes(&part.issues));
        }
    }
}

#[test]
#[ignore]
fn print_heels() {
    for body in ["standard", "slender", "glamorous"] {
        let (part, _) = made("heels", body);
        println!("{body}: back {} rake {} {:?}", part.metrics["heel_post_back_mm"], part.metrics["heel_post_rake_mm"], codes(&part.issues));
    }
}

#[test]
#[ignore]
fn print_game_size() {
    let preset = std::env::var("SHOE_PRESET").unwrap_or("sandals".into());
    for (body, _) in figure::presets() {
        let (part, _) = made(&preset, body);
        println!("GAME {preset} {body}: {} {:?}", part.metrics["game_size_pixels"], codes(&part.issues));
    }
}

/// The last's measures of a body's foot and leg, for comparing two bodies (TAMETSUME_BODY).
#[test]
#[ignore]
fn print_last() {
    let bodies = std::env::var("SHOE_BODIES").unwrap_or("standard,slender,muscular_male".into());
    let preset = std::env::var("SHOE_PRESET").unwrap_or("loafer".into());
    for body in bodies.split(',') {
        let wearer = Wearer::new(body).unwrap();
        let d = design::Design::new(&spec(&preset, "")).unwrap();
        let last = last::Last::new(&wearer, &d);
        let mm = |v: f32| (v * 1000.0).round();
        println!("{body}: toe {} back {} front {} rear {} ankle {:?} ball {:?}", mm(last.toe), mm(last.back), mm(last.front), mm(last.rear), last.rig.ankle * 1000.0, last.rig.ball * 1000.0);
        let mut z = last.toe;
        while z < last.back {
            let f = last.foot(z);
            println!("  foot z {} : top {} sole {} inner {} outer {}", mm(z), mm(f[0]), mm(f[1]), mm(f[2]), mm(f[3]));
            z += 0.02;
        }
        for y in [0.01f32, 0.02, 0.03, 0.04, 0.05, 0.06, 0.07, 0.08, 0.1, 0.12, 0.16] {
            let (c, r) = last.shaft_section(y);
            println!("  y {} rear {} shaft c {:?} r {:?}", mm(y), mm(last.rear_at(y)), (c * 1000.0).round(), r.map(mm));
        }
        // Down the front of the ankle: the last against the skin, both signed (negative inside).
        for z in [-0.075f32, -0.063, -0.05, -0.035] {
            let line: Vec<String> = (0..12).map(|i| {
                let p = glam::vec3(last.rig.ankle.x, 0.05 + i as f32 * 0.005, z);
                format!("{}:{}/{}", mm(p.y), mm(last.distance(p)), mm(last.skin_distance(p)))
            }).collect();
            println!("  front z {}: {}", mm(z), line.join(" "));
        }
    }
}

#[test]
fn straps_round_a_short_shaft_never_lie_over_each_other() {
    // A knee boot cut short (shaft 0.2) asked for two straps once laid them 7 mm apart.
    let wearer = Wearer::new("standard").unwrap();
    for shaft in [0.15, 0.2, 0.3, 0.5, 0.9] {
        for straps in 1..=4 {
            let part = build(&spec("knee_boot", &format!("shaft = {shaft}\nstraps = {straps}")), &wearer).unwrap();
            let Some(piece) = part.pieces.iter().find(|p| p.name == "left_straps") else { continue };
            let mut ys: Vec<f32> = piece.positions.iter().map(|p| p.y).collect();
            ys.sort_by(f32::total_cmp);
            // Bands: runs of heights with no gap over 6.5 mm (a strap is four rows 5 mm apart, two
            // straps 8 mm apart edge to edge). Each is one 16 mm strap at most.
            let mut bands = vec![(ys[0], ys[0])];
            for &y in &ys[1..] {
                let last = bands.last_mut().unwrap();
                if y - last.1 > 0.0065 { bands.push((y, y)) } else { last.1 = y }
            }
            for b in &bands {
                assert!(b.1 - b.0 < 0.02, "shaft {shaft}, {straps} straps: a band {:.0} mm tall, two straps over each other: {bands:?}", (b.1 - b.0) * 1000.0);
            }
            assert!(bands.len() <= straps, "shaft {shaft}: {} bands for {straps} straps", bands.len());
        }
    }
}
