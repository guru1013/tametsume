use super::*;
use crate::{Issue, Piece};
use glam::{vec2, vec3, Vec3};
use tametsume_character::mesh::{Image, Material, Mesh, Model, Part as Surface, Primitive};
use tametsume_character::render::{Renderer, View};

fn table(text: &str) -> toml::Table {
    text.parse().unwrap()
}

fn built(text: &str, body: &str) -> Part {
    build(&table(text), &Wearer::new(body).unwrap()).unwrap_or_else(|e| panic!("{e}"))
}

fn preset(name: &str) -> String {
    format!("preset = \"{name}\"\n")
}

fn codes(part: &Part) -> Vec<&'static str> {
    part.issues.iter().map(|i: &Issue| i.code).collect()
}

fn names() -> Vec<&'static str> {
    spec::preset_names()
}

// ---- the data file ----------------------------------------------------------------------------

#[test]
fn the_data_file_says_what_is_allowed() {
    let wearer = Wearer::new("standard").unwrap();
    let err = |text: &str| build(&table(text), &wearer).err().unwrap_or_else(|| panic!("`{text}` should be refused"));
    assert!(err("preset = \"bobb\"").contains("one of bob"));
    assert!(err("colour = \"#ffffff\"").contains("unknown key"));
    assert!(err("[bangs]\nlenght = 0.4").contains("allowed here: bangs.style, bangs.length"));
    assert!(err("[bangs]\nlength = 4.0").contains("from 0.15 to 1.2"));
    assert!(err("[bangs]\nstyle = \"fringe\"").contains("one of none, blunt, parted, swept"));
    assert!(err("[bangs]\nclumps = 2.5").contains("whole number"));
    assert!(err("color = \"red\"").contains("colour like"));
    assert!(err("[fringe]\nlength = 1").contains("unknown table"));
    assert!(err("[back]\nstyle = \"gathered\"").contains("tails.count"));
    assert!(err("[tails]\ncount = 2\nangle = 10").contains("angle of 40"));
}

#[test]
fn the_guide_names_every_value_and_every_issue() {
    for def in spec::DEFS {
        let (section, name) = def.key.split_once('.').unwrap_or(("", def.key));
        assert!(GUIDE.contains(name), "{} is not in the guide", def.key);
        assert!(section.is_empty() || GUIDE.contains(&format!("[hair.{section}]")), "{section} is not in the guide");
        assert!(!def.doc.is_empty());
    }
    for name in names() {
        assert!(GUIDE.contains(name), "preset {name} is not in the guide");
    }
    let source = include_str!("check.rs");
    for code in source.split("fail(\"").skip(1).map(|c| c.split_once('"').unwrap().0).chain(source.split(", \"").filter_map(|c| c.split_once('"').map(|c| c.0)).filter(|c| ["in_head", "in_body"].contains(c))) {
        if code == "error" || code == "warning" {
            continue;
        }
        assert!(GUIDE.contains(code), "issue {code} is not in the guide");
    }
}

// ---- presets and examples ---------------------------------------------------------------------

#[test]
fn every_preset_passes_every_check_on_the_standard_body() {
    for name in names() {
        let part = built(&preset(name), "standard");
        assert!(part.issues.is_empty(), "{name}: {:?}", part.issues.iter().map(|i| format!("{}: {}", i.code, i.message)).collect::<Vec<_>>());
        assert!(part.metrics["triangles"].as_u64().unwrap() < 20000, "{name}");
    }
}

#[test]
fn the_shipped_examples_build_through_the_public_entry() {
    let out = std::env::temp_dir().join("tametsume-hair-examples");
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/hair")).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let built = crate::build_text(&text, &out).unwrap();
        assert!(built.ok && built.report["issues"].as_array().unwrap().is_empty(), "{}", built.report);
    }
    let meta: Value = serde_json::from_slice(&std::fs::read(out.join("twin_tails.part.json")).unwrap()).unwrap();
    assert_eq!(meta["springs"]["chains"].as_array().unwrap().len(), 5);
    assert!(std::fs::metadata(out.join("twin_tails.glb")).unwrap().len() > 100_000);
}

#[test]
fn presets_fit_the_other_bodies_too() {
    for body in tametsume_character::figure::presets().iter().map(|p| p.0.clone()).collect::<Vec<_>>() {
        for name in ["long_straight", "twin_tails", "braid"] {
            let part = built(&preset(name), &body);
            assert!(part.issues.is_empty(), "{name} on {body}: {:?}", part.issues.iter().map(|i| format!("{}: {}", i.code, i.message)).collect::<Vec<_>>());
        }
    }
}

// ---- every check fires on a broken part -------------------------------------------------------

fn recheck(part: &mut Part, body: &str) {
    part.issues.clear();
    check::run(part, &Wearer::new(body).unwrap(), 20000);
}

fn fires(part: &Part, code: &str) {
    assert!(part.issues.iter().any(|i| i.code == code), "`{code}` did not fire: {:?}", codes(part));
}


fn the(part: &Part, name: &str) -> usize {
    part.pieces.iter().position(|p| p.name == name).unwrap_or_else(|| panic!("no piece {name}"))
}

#[test]
fn eyes_covered_fires_on_long_bangs_and_not_on_hair_behind_the_face() {
    let part = built("[bangs]\nlength = 0.8\nstyle = \"blunt\"", "standard");
    fires(&part, "eyes_covered");
    // The same hair with the fringe at the brow leaves the eyes clear although all the rest is behind them.
    let part = built("preset = \"bob\"", "standard");
    assert!(part.issues.is_empty(), "{:?}", codes(&part));
    assert!(part.metrics["eye_hidden"][0].as_f64().unwrap() < 0.05);
}

#[test]
fn eyes_covered_sees_one_eye_alone() {
    let part = built("[bangs]\nstyle = \"swept\"\nlength = 0.7\npart = 1.0\nclumps = 3", "standard");
    fires(&part, "eyes_covered");
    let [left, right] = [0, 1].map(|i| part.metrics["eye_hidden"][i].as_f64().unwrap());
    assert!(left.max(right) > 0.25 && (left - right).abs() > 0.1, "{left} {right}");
}

#[test]
fn face_covered_fires_on_hair_down_to_the_mouth() {
    let part = built("[bangs]\nlength = 1.15\nstyle = \"blunt\"\nclumps = 3", "standard");
    fires(&part, "face_covered");
}

#[test]
fn in_head_fires_when_the_cap_is_pushed_into_the_skull() {
    let wearer = Wearer::new("standard").unwrap();
    let mut part = built(&preset("bob"), "standard");
    let head = geo::Head::new(&wearer);
    let at = the(&part, "cap");
    for p in &mut part.pieces[at].positions {
        *p = head.centre + (*p - head.centre) * 0.8;
    }
    recheck(&mut part, "standard");
    fires(&part, "in_head");
    assert!(part.metrics["into_head_mm"].as_f64().unwrap() > 10.0);
}

#[test]
fn in_body_fires_when_long_hair_is_pulled_through_the_shoulders() {
    let mut part = built(&preset("long_straight"), "standard");
    let neck = Wearer::new("standard").unwrap().joint("neck").unwrap().y;
    for p in part.pieces.iter_mut() {
        for v in &mut p.positions {
            if v.y < neck - 0.02 {
                v.z *= 0.1;
                v.x *= 0.55;
            }
        }
    }
    recheck(&mut part, "standard");
    fires(&part, "in_body");
    assert!(part.metrics["into_body_mm"].as_f64().unwrap() > 10.0);
}

#[test]
fn scalp_shows_fires_when_the_cap_and_the_crown_roots_are_gone() {
    let mut part = built(&preset("bob"), "standard");
    part.pieces.retain(|p| p.name.starts_with("side"));
    recheck(&mut part, "standard");
    fires(&part, "scalp_shows");
    assert!(part.metrics["scalp_bare"].as_f64().unwrap() > 0.3);
    // One hole the size of a hand in an otherwise whole cap is found too.
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let mut part = built(&preset("bob"), "standard");
    for p in part.pieces.iter_mut().filter(|p| !p.name.starts_with("side")) {
        let keep: Vec<u32> = p
            .indices
            .chunks(3)
            .filter(|t| {
                let c = (p.positions[t[0] as usize] + p.positions[t[1] as usize] + p.positions[t[2] as usize]) / 3.0;
                !(head.local(c).y > 0.4 && head.local(c).x.abs() < 0.2)
            })
            .flatten()
            .copied()
            .collect();
        p.indices = keep;
    }
    recheck(&mut part, "standard");
    fires(&part, "scalp_shows");
}

#[test]
fn detached_fires_on_a_clump_floating_off_the_head() {
    let mut part = built(&preset("twin_tails"), "standard");
    let at = the(&part, "ahoge");
    for p in &mut part.pieces[at].positions {
        p.y += 0.08;
    }
    let shade = part.pieces.iter().position(|p| p.name == "ahoge_shade");
    if let Some(i) = shade {
        for p in &mut part.pieces[i].positions {
            p.y += 0.08;
        }
    }
    recheck(&mut part, "standard");
    fires(&part, "detached");
    assert!(part.metrics["clumps_detached"].as_u64().unwrap() >= 1);
}

#[test]
fn detached_does_not_fire_on_a_clump_joined_only_through_another() {
    // The tie holds the tail; the tail alone touches no scalp. Both are joined through each other.
    let part = built(&preset("ponytail"), "standard");
    assert_eq!(part.metrics["clumps_detached"], 0);
    assert!(part.metrics["clumps"].as_u64().unwrap() >= 2);
}

#[test]
fn back_gap_fires_on_a_slit_down_the_back() {
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let mut part = built(&preset("long_straight"), "standard");
    for p in part.pieces.iter_mut().filter(|p| p.name.starts_with("back")) {
        let keep: Vec<u32> = p
            .indices
            .chunks(3)
            .filter(|t| {
                let c = (p.positions[t[0] as usize] + p.positions[t[1] as usize] + p.positions[t[2] as usize]) / 3.0;
                !(head.local(c).x.abs() < 0.12 && head.local(c).y < -0.3 && head.local(c).y > -2.0)
            })
            .flatten()
            .copied()
            .collect();
        p.indices = keep;
    }
    recheck(&mut part, "standard");
    fires(&part, "back_gap");
}

#[test]
fn smooth_helmet_fires_on_hair_with_no_lock_shapes_and_not_on_a_bob() {
    let part = built("preset = \"bob\"\n[bangs]\nclumps = 3\ntip = \"blunt\"\ncurl = 0.0\n[sides]\nclumps = 1\ntip = \"blunt\"\ncurl = 0.0\n[back]\nclumps = 3\ntip = \"blunt\"\ncurl = 0.0", "standard");
    fires(&part, "smooth_helmet");
    assert!(part.issues.iter().any(|i| i.code == "smooth_helmet" && i.level == "warning"));
    // And a hand-made shell, a plain dome with a straight lower edge, in the mesh itself.
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for r in 0..=12 {
        for c in 0..=40 {
            let (theta, phi) = (std::f32::consts::TAU * c as f32 / 40.0, -0.1 + 1.67 * (1.0 - r as f32 / 12.0));
            let (at, _) = head.above(theta, phi, 0.04);
            positions.push(head.world(at));
        }
    }
    for r in 0..12u32 {
        for c in 0..40u32 {
            let i = r * 41 + c;
            indices.extend([i, i + 41, i + 42, i, i + 42, i + 1]);
        }
    }
    let normals = positions.iter().map(|p| (*p - head.centre).normalize()).collect();
    let mut dome = Part { pieces: vec![Piece { name: "cap".into(), color: [90, 90, 90], positions, normals, indices, weights: Vec::new(), bone: 4, shade: None }], ..Part::default() };
    check::run(&mut dome, &wearer, 20000);
    fires(&dome, "smooth_helmet");
    assert!(dome.metrics["outline_shapes"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).sum::<u64>() < 4);
    let bob = built(&preset("bob"), "standard");
    assert!(bob.metrics["outline_shapes"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).sum::<u64>() >= 8);
}

#[test]
fn too_many_triangles_fires_over_the_budget() {
    let part = built("preset = \"long_straight\"\ntriangle_budget = 2000", "standard");
    fires(&part, "too_many_triangles");
    let part = built("preset = \"long_straight\"\ntriangle_budget = 40000", "standard");
    assert!(part.issues.is_empty());
}

#[test]
fn rigid_hang_fires_when_the_springs_are_taken_away() {
    let mut part = built(&preset("long_straight"), "standard");
    part.meta["springs"]["vertices"] = serde_json::json!({});
    recheck(&mut part, "standard");
    fires(&part, "rigid_hang");
    assert_eq!(part.issues.iter().find(|i| i.code == "rigid_hang").unwrap().level, "warning");
    // Short hair has nothing to hang.
    assert!(built(&preset("short_male"), "standard").metrics["hanging_without_spring"] == 0);
}

#[test]
fn bad_spring_fires_on_a_chain_inside_the_body_and_on_bindings_to_nothing() {
    let wearer = Wearer::new("standard").unwrap();
    let mut part = built(&preset("ponytail"), "standard");
    let inside = wearer.joint("chest").unwrap().to_array();
    part.meta["springs"]["chains"][0]["joints"][1] = serde_json::json!(inside);
    recheck(&mut part, "standard");
    fires(&part, "bad_spring");
    let mut part = built(&preset("ponytail"), "standard");
    let name = part.meta["springs"]["vertices"].as_object().unwrap().keys().next().unwrap().clone();
    part.meta["springs"]["vertices"][&name][0][1] = serde_json::json!(99);
    recheck(&mut part, "standard");
    fires(&part, "bad_spring");
    let mut part = built(&preset("ponytail"), "standard");
    part.meta["springs"]["vertices"] = serde_json::json!({});
    recheck(&mut part, "standard");
    assert!(part.issues.iter().any(|i| i.code == "bad_spring" && i.message.contains("moves no vertex")));
}

// ---- the hair as a whole ----------------------------------------------------------------------

#[test]
fn every_triangle_faces_out_and_every_weight_adds_up() {
    for name in names() {
        let part = built(&preset(name), "standard");
        let (mut wrong, mut all) = (0, 0);
        for p in &part.pieces {
            for t in p.indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|k| p.positions[t[k] as usize]);
                let n = (b - a).cross(c - a);
                let given = p.normals[t[0] as usize] + p.normals[t[1] as usize] + p.normals[t[2] as usize];
                all += 1;
                wrong += usize::from(n.dot(given) < 0.0);
            }
            for w in &p.weights {
                assert!((w.iter().map(|x| x.1).sum::<f32>() - 1.0).abs() < 1e-3, "{name}");
            }
        }
        // Inner faces of a shell face the head by design; the rest face out.
        assert!(wrong * 20 < all, "{name}: {wrong} of {all} triangles face against their normals");
    }
}

#[test]
fn long_hair_is_skinned_down_the_body_and_tails_swing_clear() {
    let wearer = Wearer::new("standard").unwrap();
    let neck = wearer.joint("neck").unwrap().y;
    let weight_of = |part: &Part, bone: &str| -> f32 {
        let b = BONES.iter().position(|x| x.0 == bone).unwrap() as u8;
        part.pieces.iter().flat_map(|p| p.weights.iter().zip(&p.positions).filter(|(_, v)| v.y < neck - 0.1)).map(|(w, _)| w.iter().filter(|x| x.0 == b).map(|x| x.1).sum::<f32>()).sum()
    };
    let weight_of_band = |part: &Part, bone: &str| -> f32 {
        let b = BONES.iter().position(|x| x.0 == bone).unwrap() as u8;
        part.pieces.iter().flat_map(|p| p.weights.iter().zip(&p.positions).filter(|(_, v)| v.y < neck + 0.04)).map(|(w, _)| w.iter().filter(|x| x.0 == b).map(|x| x.1).sum::<f32>()).sum()
    };
    let long = built(&preset("long_straight"), "standard");
    assert!(weight_of(&long, "chest") > 50.0 && weight_of_band(&long, "neck") > 5.0);
    for p in &long.pieces {
        for (w, v) in p.weights.iter().zip(&p.positions) {
            if v.y > neck + 0.05 {
                assert!(w[0] == (4, 1.0), "hair over the neck rides the head");
            }
        }
    }
    let twin = built(&preset("twin_tails"), "standard");
    let tails = twin.pieces.iter().find(|p| p.name == "tails").unwrap();
    let on_chest: f32 = tails.weights.iter().zip(&tails.positions).filter(|(_, v)| v.y < neck - 0.1 && wearer.distance(**v) > 0.06).map(|(w, _)| w.iter().filter(|x| x.0 == 2).map(|x| x.1).sum::<f32>()).sum();
    assert!(on_chest < 1.0, "a tail hanging free should not follow the chest: {on_chest}");
}

/// Swing every chain by what the meta says, and see the hair stay in one piece.
fn swung(part: &Part, push: Vec3) -> Vec<Vec<Vec3>> {
    let springs = &part.meta["springs"];
    let chains = springs["chains"].as_array().unwrap();
    part.pieces
        .iter()
        .map(|p| {
            let mut out = p.positions.clone();
            for row in springs["vertices"][&p.name].as_array().into_iter().flatten() {
                let (v, c, at, weight) = (row[0].as_u64().unwrap() as usize, row[1].as_u64().unwrap() as usize, row[2].as_f64().unwrap() as f32, row[3].as_f64().unwrap() as f32);
                let joints = chains[c]["joints"].as_array().unwrap().len();
                // The chain swings like a pendulum: each joint moves in proportion to its place.
                out[v] += push * weight * (at / (joints - 1) as f32);
            }
            out
        })
        .collect()
}

#[test]
fn swinging_the_chains_moves_the_hanging_hair_without_tearing_it() {
    for name in ["long_straight", "twin_tails", "braid", "bob", "ponytail"] {
        let part = built(&preset(name), "standard");
        let moved = swung(&part, vec3(0.1, 0.0, 0.0));
        let (mut stretch, mut tips_moved, mut tips) = (0.0f32, 0, 0);
        for (p, new) in part.pieces.iter().zip(&moved) {
            for t in p.indices.chunks(3) {
                for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                    let (a, b) = (t[a] as usize, t[b] as usize);
                    let before = p.positions[a].distance(p.positions[b]);
                    let after = new[a].distance(new[b]);
                    stretch = stretch.max(after - before);
                }
            }
            for (v, n) in p.positions.iter().zip(new) {
                if v.y < 0.9 && p.name != "tie" {
                    tips += 1;
                    tips_moved += usize::from(v.distance(*n) > 0.02);
                }
            }
        }
        // Neighbouring vertices differ by a few percent of the push, never by a whole lock.
        assert!(stretch < 0.04, "{name}: an edge stretched by {stretch} m");
        assert!(tips == 0 || tips_moved * 10 >= tips * 8, "{name}: only {tips_moved} of {tips} low vertices follow a spring");
    }
}

#[test]
fn a_wrong_binding_would_tear_it() {
    let mut part = built(&preset("long_straight"), "standard");
    // Every other chain is told to belong to a different one.
    let chains = part.meta["springs"]["chains"].as_array().unwrap().len() as u64;
    let name = "back".to_string();
    for row in part.meta["springs"]["vertices"][&name].as_array_mut().unwrap().iter_mut().step_by(2) {
        row[1] = serde_json::json!((row[1].as_u64().unwrap() + 3) % chains);
        row[2] = serde_json::json!(0.0);
        row[3] = serde_json::json!(0.0);
    }
    let moved = swung(&part, vec3(0.1, 0.0, 0.0));
    let p = &part.pieces[the(&part, &name)];
    let mut worst = 0.0f32;
    for t in p.indices.chunks(3) {
        for (a, b) in [(0, 1), (1, 2)] {
            let (a, b) = (t[a] as usize, t[b] as usize);
            worst = worst.max(moved[the(&part, &name)][a].distance(moved[the(&part, &name)][b]) - p.positions[a].distance(p.positions[b]));
        }
    }
    assert!(worst > 0.04, "the tear test cannot tell: {worst}");
}

#[test]
fn the_spring_description_is_complete() {
    let part = built(&preset("twin_tails"), "standard");
    let springs = &part.meta["springs"];
    for chain in springs["chains"].as_array().unwrap() {
        assert!(chain["joints"].as_array().unwrap().len() >= 3);
        assert!(chain["stiffness"].as_f64().is_some() && chain["drag"].as_f64().is_some() && chain["hit_radius"].as_f64().unwrap() > 0.0);
        assert_eq!(chain["parent"], "head");
    }
    assert!(springs["colliders"].as_array().unwrap().len() >= 3);
    assert!(springs["how"].as_str().unwrap().contains("weight"));
    assert_eq!(part.meta["colors"]["shade"], "#b57a3c");
    // Stiffness and drag come from the data.
    let stiff = built("preset = \"long_straight\"\n[back]\nstiffness = 3.5\ndrag = 0.9", "standard");
    assert!(stiff.meta["springs"]["chains"].as_array().unwrap().iter().any(|c| (c["stiffness"].as_f64().unwrap() - 3.5).abs() < 1e-6 && (c["drag"].as_f64().unwrap() - 0.9).abs() < 1e-6));
}

#[test]
fn colour_and_shade_tone_reach_the_pieces() {
    let part = built("preset = \"bob\"\ncolor = \"#102030\"\nshade = \"#405060\"\ntie_color = \"#ff0000\"", "standard");
    assert!(part.pieces.iter().any(|p| p.color == [0x10, 0x20, 0x30]));
    assert!(part.pieces.iter().any(|p| p.color == [0x40, 0x50, 0x60] && p.name.ends_with("_shade")));
    let tails = built(&preset("ponytail"), "standard");
    assert!(tails.pieces.iter().any(|p| p.name == "tie" && p.color == [0xe8, 0xc3, 0x4a]));
}

#[test]
fn the_sections_each_follow_their_own_values() {
    let tri = |t: &str| built(t, "standard").metrics["triangles"].as_u64().unwrap();
    // Clumps change the mesh of their section only.
    assert!(tri("preset = \"bob\"\n[back]\nclumps = 12") > tri("preset = \"bob\"\n[back]\nclumps = 5"));
    assert!(tri("preset = \"bob\"\n[bangs]\nclumps = 10") > tri("preset = \"bob\"\n[bangs]\nclumps = 3"));
    // Length moves the lowest point.
    let low = |t: &str| built(t, "standard").pieces.iter().flat_map(|p| p.positions.iter()).map(|p| p.y).fold(f32::MAX, f32::min);
    assert!(low("preset = \"bob\"\n[back]\nlength = 1.6") < low("preset = \"bob\"\n[back]\nlength = 1.0") - 0.05);
    // Volume stands the hair off the head.
    let wide = |t: &str| built(t, "standard").pieces.iter().flat_map(|p| p.positions.iter()).map(|p| p.x.abs()).fold(0.0, f32::max);
    assert!(wide("preset = \"bob\"\nvolume = 1.0\n[back]\nvolume = 1.0") > wide("preset = \"bob\"\nvolume = 0.0\n[back]\nvolume = 0.0") + 0.005);
    // Ahoge, spikes and tails appear only when asked for.
    assert!(built("preset = \"bob\"\n[ahoge]\nlength = 0.3", "standard").pieces.iter().any(|p| p.name == "ahoge"));
    assert!(!built(&preset("bob"), "standard").pieces.iter().any(|p| p.name == "ahoge"));
    assert!(built("preset = \"bob\"\n[spikes]\ncount = 8", "standard").pieces.iter().any(|p| p.name == "spikes"));
}

// ---- close-up pictures for looking at ---------------------------------------------------------

fn model(part: &Part, wearer: &Wearer) -> Model {
    const SCALE: f32 = 2.5;
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 / SCALE };
    let mut add = |color: [u8; 3], mesh: Mesh| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, color.map(|v| (v as f32 * 0.68) as u8))));
        model.materials.push(Material { name: "part", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: 0.005, double_sided: true, outline_mask: None, surface: Default::default() });
        model.primitives.push(Primitive { part: Surface::Outfit, group: "part", mesh, material: model.materials.len() - 1 });
    };
    let mut mesh = Mesh::default();
    for (positions, normals) in wearer.body.mesh(0.006).0 {
        for k in 0..3 {
            let v = mesh.push(turn(positions[k]) * SCALE, vec2(0.0, 0.0), 1.0);
            mesh.normals[v as usize] = turn(normals[k]);
            mesh.indices.push(v);
        }
    }
    add([214, 204, 196], mesh);
    for p in &part.pieces {
        let mut mesh = Mesh::default();
        for (&at, &n) in p.positions.iter().zip(&p.normals) {
            let v = mesh.push(turn(at) * SCALE, vec2(0.0, 0.0), 1.0);
            mesh.normals[v as usize] = turn(n);
        }
        mesh.indices = p.indices.clone();
        add(p.color, mesh);
    }
    model
}

/// The head and shoulders from the front, three-quarters, side and back, and the same at the
/// size a game shows them.
fn closeup(part: &Part, wearer: &Wearer, yaws: &[f32], size: usize) -> Image {
    const SCALE: f32 = 2.5;
    let m = model(part, wearer);
    let renderer = Renderer::new(&m);
    let head = Head::new(wearer);
    let low = part.pieces.iter().flat_map(|p| p.positions.iter()).map(|p| p.y).fold(f32::MAX, f32::min);
    let top = head.centre.y + head.size * 0.7;
    let middle = (top + low.min(head.centre.y - head.size * 0.8)) / 2.0;
    let wide = part.pieces.iter().flat_map(|p| p.positions.iter()).map(|p| p.x.abs().max((p.z - head.centre.z).abs())).fold(0.0, f32::max).max(head.size * 0.5);
    let half = ((top - low.min(head.centre.y - head.size * 0.8)) / 2.0).max(wide) * 1.08;
    let mut sheet = Image::new(yaws.len() * size, size, [196, 199, 210]);
    for (i, &yaw) in yaws.iter().enumerate() {
        let view = View { target: vec3(0.0, middle, head.centre.z) * vec3(-1.0, 1.0, -1.0) * SCALE, half: half * SCALE, ..View::face(yaw, size, size) };
        sheet.blit(&renderer.picture(&View { light: (-55.0, 25.0), ..view }), i * size, 0);
    }
    sheet
}

#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    let dir = std::path::PathBuf::from(std::env::var("PART_PICTURES").unwrap());
    let only = std::env::var("PART_ONLY").ok();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let wearer = Wearer::new(&body).unwrap();
    for name in names() {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let part = built(&preset(name), &body);
        let rows = [closeup(&part, &wearer, &[0.0, 40.0, 90.0, 180.0], 480), closeup(&part, &wearer, &[0.0, 40.0, 90.0, 180.0], 120)];
        let mut sheet = Image::new(rows[0].width, rows[0].height + rows[1].height, [196, 199, 210]);
        sheet.blit(&rows[0], 0, 0);
        sheet.blit(&rows[1], 0, rows[0].height);
        std::fs::write(dir.join(format!("{name}.png")), sheet.png().unwrap()).unwrap();
        println!("{name}: {} triangles, {:?} {} stand_off {} shelf {} cover {} points {} bangs {} hem {}", part.metrics["triangles"], codes(&part), part.metrics["outline_shapes"], part.metrics["stand_off"], part.metrics["shoulder_shelf"], part.metrics["forehead_cover"], part.metrics["bangs_points"], part.metrics["bangs_teeth"], part.metrics["hem_teeth"]);
    }
}

#[test]
fn sawtooth_tells_pinking_shears_from_clumps() {
    // A fringe cut in eight equal teeth, as the first version made it.
    let equal: Vec<(f32, f32)> = (0..200).map(|i| (i as f32 * 0.004 - 0.4, 0.2 + 0.05 * (((i / 12) % 2) as f32 * 2.0 - 1.0).abs() * if (i % 24) < 12 { (i % 12) as f32 / 12.0 } else { 1.0 - (i % 12) as f32 / 12.0 })).collect();
    let teeth = check::teeth(&equal, 0.015);
    assert!(check::sawtooth(&teeth), "{} {} {}", teeth.count, teeth.spacing_cv, teeth.depth_cv);
    // Five locks of different widths and lengths.
    let mut clumps = Vec::new();
    for (i, (w, depth)) in [(80, 0.2f32), (15, 0.04), (50, 0.12), (25, 0.06), (100, 0.22)].iter().enumerate() {
        let _ = i;
        for k in 0..*w {
            clumps.push(0.3 - depth * (1.0 - (2.0 * k as f32 / *w as f32 - 1.0).abs()));
        }
    }
    let uneven: Vec<(f32, f32)> = clumps.iter().enumerate().map(|(i, h)| (i as f32 * 0.003 - 0.4, *h)).collect();
    assert!(!check::sawtooth(&check::teeth(&uneven, 0.015)));
}

#[test]
fn hugs_skull_fires_on_a_wig_and_the_presets_stand_off_the_head() {
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for r in 0..=12 {
        for c in 0..=40 {
            let (theta, phi) = (std::f32::consts::TAU * c as f32 / 40.0, -0.1 + 1.67 * (1.0 - r as f32 / 12.0));
            let on = head.skin(theta, phi);
            positions.push(head.world(on + head.out(on) * 0.02));
        }
    }
    for r in 0..12u32 {
        for c in 0..40u32 {
            let i = r * 41 + c;
            indices.extend([i, i + 41, i + 42, i, i + 42, i + 1]);
        }
    }
    let normals = positions.iter().map(|p| (*p - head.centre).normalize()).collect();
    let mut wig = Part { pieces: vec![Piece { name: "cap".into(), color: [90, 90, 90], positions, normals, indices, weights: Vec::new(), bone: 4, shade: None }], ..Part::default() };
    check::run(&mut wig, &wearer, 20000);
    fires(&wig, "hugs_skull");
    for name in names() {
        let part = built(&preset(name), "standard");
        let [wide, deep, rise] = [0, 1, 2].map(|i| part.metrics["stand_off"][i].as_f64().unwrap());
        assert!(wide >= 1.2 && deep >= 1.15 && rise >= 0.04, "{name}: {wide} {deep} {rise}");
    }
}

#[test]
fn shoulder_shelf_fires_on_a_flat_ledge_and_not_on_the_presets() {
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let at = |x: f32, z: f32| head.world(vec3(x, -0.7, z));
    let positions = vec![at(0.4, -0.3), at(0.9, -0.3), at(0.9, 0.3), at(0.4, 0.3)];
    let normals = vec![Vec3::Y; 4];
    let mut ledge = Part { pieces: vec![Piece { name: "back".into(), color: [90, 90, 90], positions, normals, indices: vec![0, 1, 2, 0, 2, 3], weights: Vec::new(), bone: 4, shade: None }], ..Part::default() };
    check::run(&mut ledge, &wearer, 20000);
    fires(&ledge, "shoulder_shelf");
    for name in names() {
        let part = built(&preset(name), "standard");
        assert!(part.metrics["shoulder_shelf"].as_f64().unwrap() < 0.05, "{name}");
    }
}

#[test]
fn bangs_short_fires_when_the_forehead_is_bare() {
    let mut part = built(&preset("bob"), "standard");
    part.pieces.retain(|p| !p.name.starts_with("bangs"));
    part.meta["bangs_length"] = serde_json::json!(0.53);
    part.meta["bangs_cover"] = serde_json::json!(0.9);
    recheck(&mut part, "standard");
    fires(&part, "bangs_short");
    let whole = built(&preset("bob"), "standard");
    assert!(whole.metrics["forehead_cover"].as_f64().unwrap() > 0.4);
}

#[test]
fn sharp_tips_sees_inverted_vs_and_not_soft_ends() {
    // The old bob fringe: three narrow V points, 0.08 deep, on a level edge.
    let v: Vec<(f32, f32)> = (0..55).map(|i| {
        let x = i as f32 * 0.008 - 0.22;
        let local = ((x + 0.22) % 0.1) / 0.1;
        (x, 0.08 * (local * 2.0 - 1.0).abs())
    }).collect();
    assert!(check::sharp_tips(&v) >= 2, "{}", check::sharp_tips(&v));
    // Broad soft scallops of the same depth.
    let soft: Vec<(f32, f32)> = (0..55).map(|i| {
        let x = i as f32 * 0.008 - 0.22;
        (x, 0.04 * (x * 14.0).cos().abs().powf(0.5) * 0.5)
    }).collect();
    assert!(check::sharp_tips(&soft) < 2, "{}", check::sharp_tips(&soft));
    // The presets' fringes end softly; spiky's sharp ones are on purpose.
    let bob = built(&preset("bob"), "standard");
    assert!(bob.metrics["bangs_points"].as_u64().unwrap() < 2);
    let mut spiky = built(&preset("spiky"), "standard");
    assert!(spiky.issues.is_empty());
    spiky.meta["bangs_sharp"] = serde_json::json!(false);
    recheck(&mut spiky, "standard");
    fires(&spiky, "sawtooth");
}

#[test]
#[ignore = "debug"]
fn widths() {
    let name = std::env::var("PART_ONLY").unwrap();
    let wearer = Wearer::new("standard").unwrap();
    let head = geo::Head::new(&wearer);
    let part = built(&preset(&name), "standard");
    for y in [0.3f32, 0.2, 0.1, 0.0, -0.2, -0.4] {
        let sk = head.skin(std::f32::consts::FRAC_PI_2, head.phi_at(std::f32::consts::FRAC_PI_2, y)).x.abs();
        let mut line = format!("y {y:.1} skull {sk:.2}:");
        for pc in &part.pieces {
            let m = pc.positions.iter().map(|p| head.local(*p)).filter(|v| (v.y - y).abs() < 0.04).map(|v| v.x.abs()).fold(0.0f32, f32::max);
            line += &format!(" {}={m:.2}", pc.name);
        }
        println!("{line}");
    }
    let pc = part.pieces.iter().find(|p| p.name == "back").unwrap();
    for p in pc.positions.iter().map(|p| head.local(*p)).filter(|v| (v.y - 0.3).abs() < 0.04 && v.x.abs() > 0.5).take(6) { println!("V {p:?} dist {:.3} head.size {}", head.distance(head.world(p)), head.size); }
}
