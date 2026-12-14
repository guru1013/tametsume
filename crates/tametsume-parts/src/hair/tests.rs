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

/// The issues of a part but two warnings the sway still shows: back hair that drapes over a shoulder
/// when the head turns is split by it (`hair_gap`), and two locks inside a thick bundle of a tail can
/// swap places in the slash (`locks_cross`).
fn issues_but_gap(part: &Part) -> Vec<String> {
    part.issues.iter().filter(|i| i.code != "hair_gap" && i.code != "locks_cross").map(|i| format!("{}: {}", i.code, i.message)).collect()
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
    let source = [include_str!("check.rs"), include_str!("sim.rs")].concat();
    let source = source.as_str();
    for code in source.split("fail(\"").skip(1).map(|c| c.split_once('"').unwrap().0).chain(source.split(", \"").filter_map(|c| c.split_once('"').map(|c| c.0)).filter(|c| ["in_head", "in_body"].contains(c))) {
        if code == "error" || code == "warning" {
            continue;
        }
        assert!(GUIDE.contains(code), "issue {code} is not in the guide");
    }
    for code in include_str!("sim.rs").split("code: \"").skip(1).map(|c| c.split_once('"').unwrap().0) {
        assert!(GUIDE.contains(code), "issue {code} is not in the guide");
    }
}

// ---- presets and examples ---------------------------------------------------------------------

#[test]
fn every_preset_passes_every_check_on_the_standard_body() {
    for name in names() {
        let part = built(&preset(name), "standard");
        assert!(issues_but_gap(&part).is_empty(), "{name}: {:?}", issues_but_gap(&part));
        assert!(part.metrics["triangles"].as_u64().unwrap() < 20000, "{name}");
    }
}

#[test]
fn the_shipped_examples_build_through_the_public_entry() {
    let out = std::env::temp_dir().join("tametsume-hair-examples");
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/examples/hair")).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let built = crate::build_text(&text, &out).unwrap();
        let issues = built.report["issues"].as_array().unwrap();
        assert!(built.ok && issues.iter().all(|i| (i["code"] == "hair_gap" || i["code"] == "locks_cross") && i["level"] == "warning"), "{}", built.report);
    }
    let meta: Value = serde_json::from_slice(&std::fs::read(out.join("twin_tails.part.json")).unwrap()).unwrap();
    assert!(meta["springs"]["chains"].as_array().unwrap().len() >= 12);
    assert!(meta["vrm0"]["secondaryAnimation"]["boneGroups"].as_array().unwrap().len() >= 3);
    assert!(std::fs::metadata(out.join("twin_tails.glb")).unwrap().len() > 100_000);
}

#[test]
fn presets_fit_the_other_bodies_too() {
    for body in tametsume_character::figure::presets().iter().map(|p| p.0.clone()).collect::<Vec<_>>() {
        for name in ["long_straight", "twin_tails", "braid"] {
            let part = built(&preset(name), &body);
            // Two locks can still swap places beside a wide body; that is a warning, the rest is not allowed.
            let issues: Vec<_> = part.issues.iter().filter(|i| i.code != "locks_cross" && i.code != "hair_gap").map(|i| format!("{}: {}", i.code, i.message)).collect();
            assert!(issues.is_empty(), "{name} on {body}: {issues:?}");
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
    assert!(issues_but_gap(&part).is_empty());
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
fn hair_on_spring_joints_rides_them_alone_and_tails_swing_clear() {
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
    // Below the neck, hair the spring joints carry in full follows them alone; what they carry
    // only in part, or not at all, rides the neck and chest for the rest.
    let rows = sim::bindings(&long);
    let (mut carried, mut held, mut left) = (0.0f32, 0.0f32, 0.0f32);
    for (p, rows) in long.pieces.iter().zip(&rows) {
        for ((w, v), r) in p.weights.iter().zip(&p.positions).zip(rows) {
            if v.y < neck + 0.04 {
                let on: f32 = r.iter().map(|x| x.2).sum();
                let body: f32 = w.iter().filter(|x| x.0 != 4).map(|x| x.1).sum();
                if on > 0.99 {
                    carried += body;
                } else {
                    held += body;
                    left += 1.0 - on;
                }
            }
        }
    }
    assert!(carried < 0.01, "{carried} of the body's weight on hair the joints carry");
    // Where they carry a part, the body has at most the rest.
    assert!(held <= left + 1e-3, "{held} {left}");
    assert!(weight_of(&long, "chest") < 0.01 && weight_of_band(&long, "neck") < 0.01);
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
        let moved = swung(&part, vec3(0.05, 0.0, 0.0));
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
        assert!(stretch < 0.03, "{name}: an edge stretched by {stretch} m");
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

type Triangles = Vec<([Vec3; 3], [Vec3; 3])>;

fn rest_body(wearer: &Wearer) -> Triangles {
    wearer.faces()
}

#[allow(dead_code)]
fn model(part: &Part, wearer: &Wearer) -> Model {
    model_of(part, &rest_body(wearer))
}

fn model_of(part: &Part, body: &Triangles) -> Model {
    const SCALE: f32 = 2.5;
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 / SCALE };
    // As `output::model`: an inner layer draws no outline of its own.
    let mut add = |color: [u8; 3], shade: [u8; 3], outlined: bool, mesh: Mesh| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, shade)));
        model.materials.push(Material { name: "part", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: if outlined { 0.005 } else { 0.0 }, double_sided: true, outline_mask: None, surface: Default::default() });
        model.primitives.push(Primitive { part: Surface::Outfit, group: "part", mesh, material: model.materials.len() - 1 });
    };
    let mut mesh = Mesh::default();
    for (positions, normals) in body.iter().cloned() {
        for k in 0..3 {
            let v = mesh.push(turn(positions[k]) * SCALE, vec2(0.0, 0.0), 1.0);
            mesh.normals[v as usize] = turn(normals[k]);
            mesh.indices.push(v);
        }
    }
    add([214, 204, 196], [214, 204, 196].map(|v| (v as f32 * 0.68) as u8), true, mesh);
    for p in &part.pieces {
        let mut mesh = Mesh::default();
        for (&at, &n) in p.positions.iter().zip(&p.normals) {
            let v = mesh.push(turn(at) * SCALE, vec2(0.0, 0.0), 1.0);
            mesh.normals[v as usize] = turn(n);
        }
        mesh.indices = p.indices.clone();
        add(p.color, p.shade_color(), !p.name.ends_with("_shade"), mesh);
    }
    model
}

/// The head and shoulders from the front, three-quarters, side and back, and the same at the
/// size a game shows them.
fn closeup(part: &Part, wearer: &Wearer, yaws: &[f32], size: usize) -> Image {
    closeup_with(part, wearer, &rest_body(wearer), yaws, size, false)
}

/// The same, with the body in the given triangles, and with `outline` the body's edge drawn in
/// red over the hair, so that hair that goes through it shows.
fn closeup_with(part: &Part, wearer: &Wearer, body: &Triangles, yaws: &[f32], size: usize, outline: bool) -> Image {
    const SCALE: f32 = 2.5;
    let m = model_of(part, body);
    let only_body = model_of(&Part::default(), body);
    let body_renderer = Renderer::new(&only_body);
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
        let mut tile = renderer.picture(&View { light: (-55.0, 25.0), ..view });
        if outline {
            let big = View { width: size * 3, height: size * 3, ..view };
            let mask: Vec<bool> = body_renderer.draw(&big, |_| true, false).pixels.iter().map(|p| p.part.is_some()).collect();
            let w = size * 3;
            for y in 1..size * 3 - 1 {
                for x in 1..w - 1 {
                    let edge = mask[y * w + x] && (!mask[y * w + x - 1] || !mask[y * w + x + 1] || !mask[(y - 1) * w + x] || !mask[(y + 1) * w + x]);
                    if edge {
                        tile.put(x / 3, y / 3, [235, 40, 40]);
                    }
                }
            }
        }
        sheet.blit(&tile, i * size, 0);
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
        println!("SWAY {name} {} {:?}", part.metrics["sway"], part.issues.iter().map(|i| format!("{}:{}", i.code, &i.message[..i.message.len().min(90)])).collect::<Vec<_>>());
        println!("{name}: {} triangles, {:?} {} stand_off {} shelf {} cover {} points {} bangs {} hem {}", part.metrics["triangles"], codes(&part), part.metrics["outline_shapes"], part.metrics["stand_off"], part.metrics["shoulder_shelf"], part.metrics["forehead_cover"], part.metrics["bangs_points"], part.metrics["bangs_teeth"], part.metrics["hem_teeth"]);
    }
}

#[test]
fn a_back_of_volume_masses_passes_every_check_on_fewer_chains_and_triangles() {
    let layered = built(&preset("long_straight"), "standard");
    let part = built(&format!("{}[back]
style = \"masses\"
", preset("long_straight")), "standard");
    assert!(part.issues.is_empty(), "{:?}", part.issues.iter().map(|i| format!("{}: {}", i.code, i.message)).collect::<Vec<_>>());
    let chains = |p: &Part| p.meta["springs"]["chains"].as_array().unwrap().iter().filter(|c| c["name"].as_str().unwrap().starts_with("back")).count();
    assert_eq!(chains(&part), 4);
    assert!(chains(&layered) > 4);
    let triangles = |p: &Part| p.metrics["triangles"].as_f64().unwrap();
    assert!(triangles(&part) < 0.8 * triangles(&layered), "{} against {}", triangles(&part), triangles(&layered));
    // The inner hair between the masses is its own piece, lighter than the shade tone.
    let inner = part.pieces.iter().find(|p| p.name == "back_inner_shade").expect("inner hair");
    let shade = part.pieces.iter().find(|p| p.name == "back_shade").unwrap();
    assert!(inner.color.iter().map(|&c| c as u32).sum::<u32>() > shade.color.iter().map(|&c| c as u32).sum::<u32>());
}

/// Frames of the slash in which 20 or more vertices of the back hair are inside a forearm's skin.
fn back_hair_in_forearm(part: &Part, wearer: &Wearer, rig: &sim::Rig) -> usize {
    let poses = slash(wearer);
    let run = sim::simulate(rig, &poses, 60.0);
    (0..poses.len())
        .filter(|&f| {
            let posed = sim::deform(part, rig, &poses[f], &run.frames[f]);
            let arms: Vec<_> = sim::posed(rig, &poses[f]).into_iter().filter(|c| c.3.ends_with("LowerArm")).collect();
            let inside = |p: &Vec3| arms.iter().any(|&(a, b, r, _)| p.distance(sim::on_segment(a, b, *p)) < r - spring::HAIR_OFFSET);
            posed.pieces.iter().filter(|p| p.name.starts_with("back")).flat_map(|p| p.positions.iter()).filter(|p| inside(p)).count() >= 20
        })
        .count()
}

#[test]
fn hair_on_spring_joints_stays_with_them_when_the_chest_turns_against_the_head() {
    let (part, wearer, rig) = rig_of("long_straight", "standard");
    let now = back_hair_in_forearm(&part, &wearer, &rig);
    // What is left is the hand passing the back of the head, where the hair is held by the head.
    assert!(now <= 12, "{now} of the slash's frames have back hair in a forearm");
    // The same hair also skinned to the chest below the neck, as it was: the chest's turn
    // against the head carries the locks off the joints that the forearm is kept clear of.
    let neck = wearer.joint("neck").unwrap().y;
    let chest = crate::BONES.iter().position(|b| b.0 == "chest").unwrap() as u8;
    let head = crate::BONES.iter().position(|b| b.0 == "head").unwrap() as u8;
    let mut broken = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for piece in broken.pieces.iter_mut().filter(|p| p.name.starts_with("back")) {
        for (w, p) in piece.weights.iter_mut().zip(&piece.positions) {
            let low = ((neck + 0.045 - p.y) / 0.175).clamp(0.0, 1.0);
            *w = [(head, 1.0 - low), (chest, low), (0, 0.0), (0, 0.0)];
        }
    }
    let worse = back_hair_in_forearm(&broken, &wearer, &rig);
    assert!(worse >= now + 10, "skinned to the chest {worse} frames, now {now}");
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

// ---- springs, simulated -------------------------------------------------------------------------

fn rig_of(name: &str, body: &str) -> (Part, Wearer, sim::Rig) {
    let part = built(&preset(name), body);
    let wearer = Wearer::new(body).unwrap();
    let rig = sim::Rig::from_meta(&part.meta, &wearer).unwrap();
    (part, wearer, rig)
}

fn slash(wearer: &Wearer) -> Vec<sim::Poses> {
    let clip: Value = serde_json::from_str(include_str!("slash_a.clip.json")).unwrap();
    sim::clip_poses(wearer, &clip)
}

#[test]
fn every_lock_has_its_own_chain_of_three_to_five_joints() {
    for name in ["bob", "long_straight", "hime_cut", "short_male"] {
        let (part, _, rig) = rig_of(name, "standard");
        let lock_chains: Vec<_> = rig.chains.iter().filter(|c| c.group != "tails").collect();
        assert!(lock_chains.len() >= 6, "{name}: {}", lock_chains.len());
        assert!(lock_chains.iter().all(|c| (3..=5).contains(&c.joints.len())), "{name}");
        // Every hanging section moves vertices only through its own chains, and no two locks share one.
        let rows = part.meta["springs"]["vertices"].as_object().unwrap();
        for (piece, binds) in rows {
            let used: std::collections::BTreeSet<u64> = binds.as_array().unwrap().iter().map(|r| r[1].as_u64().unwrap()).collect();
            assert!(!used.is_empty(), "{piece}");
        }
    }
    let (_, _, rig) = rig_of("twin_tails", "standard");
    let tails = rig.chains.iter().filter(|c| c.group == "tails").count();
    assert!(tails >= 12, "{tails} tail chains");
    assert!(rig.chains.iter().filter(|c| c.group == "tails").any(|c| c.joints.len() >= 6));
}

#[test]
fn the_vrm_data_carries_every_chain_and_capsules_for_one_and_spheres_for_zero() {
    let (part, _, rig) = rig_of("twin_tails", "standard");
    let groups = part.meta["vrm0"]["secondaryAnimation"]["boneGroups"].as_array().unwrap();
    assert!(groups.len() >= 3);
    let roots: usize = groups.iter().map(|g| g["bones"].as_array().unwrap().len()).sum();
    assert_eq!(roots, rig.chains.len());
    for g in groups {
        for key in ["stiffiness", "gravityPower", "gravityDir", "dragForce", "hitRadius", "colliderGroups", "center"] {
            assert!(g.get(key).is_some(), "{key}");
        }
    }
    let colliders = part.meta["vrm0"]["secondaryAnimation"]["colliderGroups"].as_array().unwrap();
    for bone in ["head", "neck", "leftUpperArm", "rightUpperArm", "chest"] {
        assert!(colliders.iter().any(|c| c["node"] == bone), "{bone}");
    }
    assert!(colliders.iter().all(|c| c["colliders"][0]["radius"].as_f64().unwrap() > 0.0));
    let springs = part.meta["vrm1"]["VRMC_springBone"]["springs"].as_array().unwrap();
    assert_eq!(springs.len(), rig.chains.len());
    assert!(part.meta["vrm1"]["VRMC_springBone"]["colliders"].as_array().unwrap().iter().all(|c| c["shape"].get("capsule").is_some() || c["shape"].get("sphere").is_some()));
}

#[test]
fn the_presets_sway_in_a_head_turn_and_in_the_slash_without_trouble() {
    for name in names() {
        let (part, wearer, rig) = rig_of(name, "standard");
        for (what, poses) in [("head turn", sim::head_turn(&wearer, 70.0)), ("slash_a", slash(&wearer))] {
            let run = sim::simulate(&rig, &poses, 60.0);
            let mut sway = sim::measure(&rig, &wearer, &poses, &run);
            sway.scalp_bare = sim::scalp_bare(&part, &rig, &wearer, &poses, &run);
            sway.eye_frames = sim::eye_frames(&rig, &wearer, &poses, &run);
            // The same limits for the slash as for the turn.
            assert!(!sway.exploded, "{name} {what}: {sway:?}");
            assert!(sway.into_body_mm <= sim::BODY_LIMIT_MM, "{name} {what}: {sway:?}");
            assert!(sway.scalp_bare <= sim::SCALP_LIMIT, "{name} {what}: {sway:?}");
            assert!(sway.residual <= sim::RESIDUAL_LIMIT, "{name} {what}: {sway:?}");
            // Neighbouring locks stay together, but for the back hair that a shoulder splits.
            let allowed = if ["long_straight", "hime_cut"].contains(&name) { 4.0 } else if name == "twin_tails" { 2.0 } else { sim::GAP_LIMIT };
            assert!(sway.gap <= allowed, "{name} {what}: {sway:?}");
        }
        assert!(issues_but_gap(&part).is_empty(), "{name}: {:?}", issues_but_gap(&part));
    }
}

#[test]
fn sway_looks_alike_on_the_smallest_and_the_tallest_body() {
    let mut heights: Vec<(f32, String)> = tametsume_character::figure::presets().iter().map(|p| (Wearer::new(&p.0).unwrap().height(), p.0.clone())).collect();
    heights.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (small, tall) = (heights.first().unwrap().1.clone(), heights.last().unwrap().1.clone());
    for name in ["long_straight", "twin_tails"] {
        let motion = |body: &str| {
            let (_, wearer, rig) = rig_of(name, body);
            let poses = sim::head_turn(&wearer, 70.0);
            let run = sim::simulate(&rig, &poses, 60.0);
            sim::measure(&rig, &wearer, &poses, &run).motion
        };
        let (a, b) = (motion(&small), motion(&tall));
        assert!(a / b < 1.5 && b / a < 1.5, "{name}: {small} {a} against {tall} {b}");
    }
}

fn straight_chains(count: usize) -> sim::Rig {
    let chains = (0..count)
        .map(|k| sim::SpringChain { name: format!("c{k}"), group: "back".into(), joints: (0..4).map(|j| vec3(0.04 * k as f32, 1.5 - 0.08 * j as f32, 0.0)).collect(), stiffness: 1.0, drag: 0.4, gravity: 0.1, hit: 0.01, angle: 1.0, inertia: 1.0, falloff: 0.0 })
        .collect();
    sim::Rig { chains, colliders: vec![sim::Collider { bone: "head".into(), centre: vec3(0.0, 1.3, 0.0), tail: vec3(0.0, 1.3, 0.0), radius: 0.1 }], scale: 1.0, links: Vec::new() }
}

#[test]
fn hanging_is_the_mannequin_s_own_pose_and_the_default_is_the_t() {
    let wearer = Wearer::new("standard").unwrap();
    let hanging = sim::fk(&wearer, &sim::hanging(&wearer));
    for (bone, pose) in &hanging {
        assert!(pose.apply(pose.rest + Vec3::Y * 0.1).distance(pose.rest + Vec3::Y * 0.1) < 1e-4, "{bone}");
    }
    // The clip's rest holds the arms level: the elbow is at shoulder height, far from where it hangs.
    let t = sim::fk(&wearer, &sim::Locals::default());
    let elbow = wearer.joint("leftLowerArm").unwrap();
    let shoulder = wearer.joint("leftUpperArm").unwrap();
    assert!((t["leftUpperArm"].apply(elbow).y - shoulder.y).abs() < 0.01);
    assert!(t["leftUpperArm"].apply(elbow).distance(elbow) > 0.1);
}

fn still(frames: usize) -> Vec<sim::Poses> {
    let wearer = Wearer::new("standard").unwrap();
    (0..frames).map(|_| sim::fk(&wearer, &sim::hanging(&wearer))).collect()
}

fn run_of(rig: &sim::Rig, frames: Vec<Vec<Vec<Vec3>>>) -> sim::Run {
    let rigid = (0..frames.len()).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect();
    sim::Run { frames, rigid, dt: 1.0 / 60.0 }
}

#[test]
fn hair_in_body_fires_on_a_chain_through_a_collider() {
    let rig = straight_chains(1);
    let wearer = Wearer::new("standard").unwrap();
    let poses = still(3);
    let through: Vec<Vec<Vec3>> = vec![vec![vec3(0.0, 1.5, 0.0), vec3(0.0, 1.4, 0.0), vec3(0.0, 1.3, 0.0), vec3(0.0, 1.2, 0.0)]; 3];
    let sway = sim::measure(&rig, &wearer, &poses, &run_of(&rig, through.into_iter().map(|c| vec![c]).collect()));
    assert!(sway.into_body_mm > 50.0, "{sway:?}");
    assert!(sim::issues(&sway).iter().any(|i| i.code == "hair_in_body"));
    // And the same chain beside the collider is clean.
    let beside: Vec<Vec<Vec3>> = vec![vec![vec3(0.3, 1.5, 0.0), vec3(0.3, 1.4, 0.0), vec3(0.3, 1.3, 0.0), vec3(0.3, 1.2, 0.0)]; 3];
    let sway = sim::measure(&rig, &wearer, &poses, &run_of(&rig, beside.into_iter().map(|c| vec![c]).collect()));
    assert!(sway.into_body_mm < 1.0);
}

#[test]
fn locks_cross_fires_when_two_locks_swap_sides() {
    let rig = straight_chains(2);
    let rest: Vec<Vec<Vec3>> = rig.chains.iter().map(|c| c.joints.clone()).collect();
    // The second lock swings through the first, and stands on its other side.
    let moved: Vec<Vec<Vec3>> = vec![rest[0].clone(), rest[1].iter().map(|p| vec3(p.x - 0.08, p.y, p.z)).collect()];
    let mid: Vec<Vec<Vec3>> = vec![rest[0].clone(), rest[1].iter().map(|p| vec3(p.x - 0.045, p.y, p.z)).collect()];
    let frames: Vec<Vec<Vec<Vec3>>> = std::iter::once(rest.clone()).chain(std::iter::repeat_n(mid.clone(), 4)).chain(std::iter::repeat_n(moved.clone(), 12)).collect();
    let rigid_frames = frames.len();
    let run = run_of(&rig, frames);
    let sway = sim::measure(&rig, &Wearer::new("standard").unwrap(), &still(rigid_frames), &run);
    assert!(sway.crossings >= 1, "{sway:?}");
    assert!(sim::issues(&sway).iter().any(|i| i.code == "locks_cross"));
    // Locks that keep to their sides do not.
    let calm = run_of(&rig, vec![rest.clone(); 17]);
    assert_eq!(sim::measure(&rig, &Wearer::new("standard").unwrap(), &still(17), &calm).crossings, 0);
}

#[test]
fn spring_unstable_fires_when_the_springs_gain_energy() {
    let (_, wearer, mut rig) = rig_of("long_straight", "standard");
    let poses = sim::head_turn(&wearer, 70.0);
    // A drag below zero feeds energy in at every step.
    for c in &mut rig.chains {
        c.drag = -0.6;
    }
    let run = sim::simulate(&rig, &poses, 60.0);
    let sway = sim::measure(&rig, &wearer, &poses, &run);
    assert!(sim::issues(&sway).iter().any(|i| i.code == "spring_unstable"), "{sway:?}");
    // With its own settings it settles.
    let (_, _, rig) = rig_of("long_straight", "standard");
    let sway = sim::measure(&rig, &wearer, &poses, &sim::simulate(&rig, &poses, 60.0));
    assert!(sway.residual < 0.05 && !sway.exploded, "{sway:?}");
}

#[test]
fn hair_stiff_fires_on_hair_that_does_not_move() {
    let (_, wearer, mut rig) = rig_of("long_straight", "standard");
    let poses = sim::head_turn(&wearer, 70.0);
    // Locked to the head and free of the body.
    rig.colliders.clear();
    for c in &mut rig.chains {
        c.stiffness = 400.0;
        c.drag = 1.0;
        c.angle = 0.01;
    }
    let sway = sim::measure(&rig, &wearer, &poses, &sim::simulate(&rig, &poses, 60.0));
    assert!(sim::issues(&sway).iter().any(|i| i.code == "hair_stiff"), "{sway:?}");
    let (_, _, rig) = rig_of("long_straight", "standard");
    let sway = sim::measure(&rig, &wearer, &poses, &sim::simulate(&rig, &poses, 60.0));
    assert!(sway.motion > 0.1, "{sway:?}");
}

#[test]
fn the_body_colliders_hold_the_hair_out_in_the_simulation() {
    let (_, wearer, rig) = rig_of("long_straight", "standard");
    let poses = slash(&wearer);
    let mut open = sim::Rig { chains: Vec::new(), colliders: Vec::new(), scale: rig.scale, links: Vec::new() };
    for c in &rig.chains {
        open.chains.push(sim::SpringChain { name: c.name.clone(), group: c.group.clone(), joints: c.joints.clone(), stiffness: c.stiffness, drag: c.drag, gravity: c.gravity, hit: c.hit, angle: c.angle, inertia: c.inertia, falloff: c.falloff });
    }
    let run = sim::simulate(&open, &poses, 60.0);
    // Without colliders the hair goes into the body; measured against the real ones.
    let without = sim::measure(&rig, &wearer, &poses, &run);
    let with = sim::measure(&rig, &wearer, &poses, &sim::simulate(&rig, &poses, 60.0));
    assert!(without.into_body_mm > with.into_body_mm + 5.0, "{} against {}", without.into_body_mm, with.into_body_mm);
}

/// The body in a pose: each vertex rigid with the bone its place belongs to.
fn posed_body(wearer: &Wearer, rig: &sim::Rig, poses: &sim::Poses, travel: Vec3) -> Triangles {
    let bone_of = |p: Vec3| -> &'static str {
        let arms: Vec<_> = rig.colliders.iter().filter(|c| c.bone.contains("Arm")).collect();
        let near = |set: Vec<&sim::Collider>| -> Option<String> { set.into_iter().min_by(|a, b| (p.distance(sim::on_segment(a.centre, a.tail, p)) - a.radius).total_cmp(&(p.distance(sim::on_segment(b.centre, b.tail, p)) - b.radius))).map(|c| c.bone.clone()) };
        let name = if p.x.abs() > 0.17 && p.y > 0.6 {
            near(arms)
        } else if p.y > 1.0 {
            near(rig.colliders.iter().filter(|c| !c.bone.contains("Arm")).collect())
        } else {
            None
        };
        match name.as_deref() {
            Some("head") => "head",
            Some("neck") => "neck",
            Some("leftUpperArm") => "leftUpperArm",
            Some("rightUpperArm") => "rightUpperArm",
            Some("leftLowerArm") => "leftLowerArm",
            Some("rightLowerArm") => "rightLowerArm",
            Some(_) => "chest",
            None if p.y > 0.96 => "spine",
            None => "hips",
        }
    };
    rest_body(wearer)
        .into_iter()
        .map(|(pos, nor)| {
            let bone = bone_of((pos[0] + pos[1] + pos[2]) / 3.0);
            let pose = poses[bone];
            (pos.map(|v| pose.apply(v) - travel), nor.map(|n| pose.rot * n))
        })
        .collect()
}

#[test]
#[ignore = "writes pictures to look at"]
fn filmstrips() {
    let dir = std::path::PathBuf::from(std::env::var("PART_PICTURES").unwrap());
    let only: Vec<String> = std::env::var("PART_ONLY").map(|v| v.split(',').map(String::from).collect()).unwrap_or_else(|_| ["long_straight", "twin_tails", "ponytail", "bob"].map(String::from).to_vec());
    for name in only.iter().map(String::as_str) {
        let (part, wearer, rig) = rig_of(name, "standard");
        for (what, poses) in [("turn", sim::head_turn(&wearer, 70.0)), ("slash", slash(&wearer))] {
            if std::env::var("PART_WHAT").is_ok_and(|w| w != what) {
                continue;
            }
            let run = sim::simulate(&rig, &poses, 60.0);
            let frames: Vec<usize> = if what == "turn" { vec![0, 12, 24, 36, 48, 60, 80, 110] } else { (0..8).map(|k| k * 7).collect() };
            let size = 300;
            // Front, the side, and the back three-quarters where the hair crosses the shoulder.
            let views = [0.0f32, 90.0, 150.0];
            let mut strip = Image::new(frames.len() * size, size * views.len(), [196, 199, 210]);
            for (i, &f) in frames.iter().enumerate() {
                let mut posed = sim::deform(&part, &rig, &poses[f], &run.frames[f]);
                // Keep the head in the middle of the picture: take out how far the body has travelled.
                let travel = poses[f]["head"].origin - poses[f]["head"].rest;
                posed.pieces.iter_mut().flat_map(|p| p.positions.iter_mut()).for_each(|p| *p -= travel);
                let body = posed_body(&wearer, &rig, &poses[f], travel);
                for (row, yaw) in views.iter().enumerate() {
                    let tile = closeup_with(&posed, &wearer, &body, &[*yaw], size, true);
                    strip.blit(&tile, i * size, row * size);
                }
            }
            std::fs::write(dir.join(format!("sway_{name}_{what}.png")), strip.png().unwrap()).unwrap();
        }
    }
}

/// The frames of the sway at 30 a second (every second frame of the 60 a second run), one PNG
/// each, three views side by side: the front, the front three-quarters and the back
/// three-quarters. `PART_PICTURES` is the folder, `PART_ONLY` the presets.
#[test]
#[ignore = "writes pictures to look at"]
fn animation_frames() {
    let dir = std::path::PathBuf::from(std::env::var("PART_PICTURES").unwrap());
    let only: Vec<String> = std::env::var("PART_ONLY").map(|v| v.split(',').map(String::from).collect()).unwrap_or_else(|_| ["long_straight"].map(String::from).to_vec());
    for name in only.iter().map(String::as_str) {
        let (part, wearer, rig) = rig_of(name, "standard");
        for (what, poses) in [("turn", sim::head_turn(&wearer, 70.0)), ("slash", slash(&wearer))] {
            if std::env::var("PART_WHAT").is_ok_and(|w| w != what) {
                continue;
            }
            let run = sim::simulate(&rig, &poses, 60.0);
            let folder = dir.join(format!("{name}_{what}"));
            std::fs::create_dir_all(&folder).unwrap();
            let size = 300;
            let views = [0.0f32, 35.0, 150.0];
            for f in (0..poses.len()).step_by(2) {
                let mut posed = sim::deform(&part, &rig, &poses[f], &run.frames[f]);
                let travel = poses[f]["head"].origin - poses[f]["head"].rest;
                posed.pieces.iter_mut().flat_map(|p| p.positions.iter_mut()).for_each(|p| *p -= travel);
                let body = posed_body(&wearer, &rig, &poses[f], travel);
                let mut strip = Image::new(size * views.len(), size, [196, 199, 210]);
                for (i, yaw) in views.iter().enumerate() {
                    strip.blit(&closeup_with(&posed, &wearer, &body, &[*yaw], size, true), i * size, 0);
                }
                std::fs::write(folder.join(format!("f{:03}.png", f / 2)), strip.png().unwrap()).unwrap();
            }
        }
    }
}

#[test]
#[ignore = "prints the sway numbers of every preset"]
fn numbers() {
    for name in names() {
        if std::env::var("NUM_ONLY").is_ok_and(|only| only != name) {
            continue;
        }
        let part = built(&preset(name), "standard");
        println!("NUM {name} {}", part.metrics["sway"]);
        for i in part.issues.iter().filter(|i| i.code != "x") {
            println!("   {} {}", i.code, &i.message[..i.message.len().min(260)]);
        }
    }
}

// ---- the checks of the round: scalp, angle, inertia, bangs, gaps -------------------------------

#[test]
fn scalp_exposed_fires_when_the_root_weights_move_onto_the_chain() {
    let (mut part, wearer, rig) = rig_of("long_straight", "standard");
    let poses = slash(&wearer);
    let run = sim::simulate(&rig, &poses, 60.0);
    let held = sim::scalp_bare(&part, &rig, &wearer, &poses, &run);
    assert!(held <= sim::SCALP_LIMIT, "{held}");
    // The crown follows a swinging back chain instead of the head: the hood the slash used to flip forward.
    let chain = rig.chains.iter().position(|c| c.name == "back_0").unwrap();
    let rows: Vec<Value> = (0..part.pieces.iter().find(|p| p.name == "cap").unwrap().positions.len()).map(|v| serde_json::json!([v, chain, 2.0, 1.0])).collect();
    part.meta["springs"]["vertices"]["cap"] = Value::Array(rows);
    let lifted = sim::scalp_bare(&part, &rig, &wearer, &poses, &run);
    assert!(lifted > sim::SCALP_LIMIT, "{lifted}");
    let sway = sim::Sway { scalp_bare: lifted, ..Default::default() };
    assert!(sim::issues(&sway).iter().any(|i| i.code == "scalp_exposed" && i.level == "error"));
    assert!(!sim::issues(&sim::Sway { scalp_bare: held, ..Default::default() }).iter().any(|i| i.code == "scalp_exposed"));
}

#[test]
fn the_roots_and_the_scalp_are_rigid_with_the_head() {
    let (part, wearer, rig) = rig_of("long_straight", "standard");
    let poses = slash(&wearer);
    let run = sim::simulate(&rig, &poses, 60.0);
    // No vertex above a chain's first joint follows the chain, and the weight rises from nothing at it.
    for rows in part.meta["springs"]["vertices"].as_object().unwrap().values() {
        for r in rows.as_array().unwrap() {
            let (at, w) = (r[2].as_f64().unwrap() as f32, r[3].as_f64().unwrap() as f32);
            assert!(w <= sim::root_ramp(at) + 1e-3, "{at} {w}");
        }
    }
    for f in [0, 20, 40, 55] {
        for (k, c) in rig.chains.iter().enumerate() {
            assert!(run.frames[f][k][0].distance(poses[f]["head"].apply(c.joints[0])) < 1e-4);
        }
    }
}

#[test]
fn the_cone_holds_every_segment_near_its_rest_direction() {
    let (_, wearer, mut rig) = rig_of("long_straight", "standard");
    rig.colliders.clear();
    for poses in [sim::head_turn(&wearer, 70.0), slash(&wearer)] {
        let run = sim::simulate(&rig, &poses, 60.0);
        for (f, frame) in run.frames.iter().enumerate() {
            for (k, c) in rig.chains.iter().enumerate() {
                let h = poses[f]["head"];
                for i in 1..c.joints.len() {
                    let rest = (c.joints[i] - c.joints[i - 1]).normalize();
                    let now = (frame[k][i] - frame[k][i - 1]).normalize();
                    let turned = (h.rot * rest).angle_between(now);
                    assert!(turned <= c.angle + 0.02, "{} joint {i} frame {f}: {:.0} degrees against {:.0}", c.name, turned.to_degrees(), c.angle.to_degrees());
                }
            }
        }
    }
}

#[test]
fn inertia_lets_only_a_share_of_the_body_s_move_reach_the_hair() {
    let wearer = Wearer::new("standard").unwrap();
    // The whole body runs forward and stops.
    let poses: Vec<sim::Poses> = (0..60)
        .map(|f| {
            let t = (f as f32 / 20.0).min(1.0);
            let mut locals = sim::Locals::default();
            locals.hips = vec3(0.0, 0.0, -1.5 * t * t * (3.0 - 2.0 * t));
            sim::fk(&wearer, &locals)
        })
        .collect();
    let lag = |inertia: f32| {
        let mut rig = straight_chains(1);
        rig.colliders.clear();
        rig.chains[0].inertia = inertia;
        rig.chains[0].angle = 3.0;
        for p in &mut rig.chains[0].joints {
            p.y = p.y - 1.5 + 1.4175;
        }
        let run = sim::simulate(&rig, &poses, 60.0);
        (0..60).map(|f| run.frames[f][0][3].distance(run.rigid[f][0][3])).fold(0.0, f32::max)
    };
    let (whole, share, none) = (lag(1.0), lag(0.4), lag(0.0));
    assert!(none < share && share < whole, "{none} {share} {whole}");
    assert!(share < whole * 0.7, "{share} against {whole}");
}

fn eye_rig(frames_inside: usize) -> (sim::Rig, Wearer, Vec<sim::Poses>, sim::Run) {
    let wearer = Wearer::new("standard").unwrap();
    let head = Head::new(&wearer);
    let at = |x: f32, y: f32, z: f32| head.world(vec3(x, y, z));
    let mut rig = straight_chains(1);
    rig.colliders.clear();
    rig.chains[0].group = "bangs".into();
    // A lock down the forehead at rest, above the eyes.
    rig.chains[0].joints = vec![at(0.16, 0.3, 0.4), at(0.16, 0.18, 0.45), at(0.16, 0.06, 0.45)];
    let across = vec![at(0.16, 0.3, 0.4), at(0.16, -0.05, 0.47), at(0.16, -0.1, 0.47)];
    let frames: Vec<Vec<Vec<Vec3>>> = (0..10).map(|f| vec![if (3..3 + frames_inside).contains(&f) { across.clone() } else { rig.chains[0].joints.clone() }]).collect();
    let run = run_of(&rig, frames);
    let poses = still(10);
    (rig, wearer, poses, run)
}

#[test]
fn bangs_cover_eyes_fires_when_a_lock_lies_across_the_eyes_for_three_frames() {
    let (rig, wearer, poses, run) = eye_rig(4);
    let n = sim::eye_frames(&rig, &wearer, &poses, &run);
    assert_eq!(n, 4);
    let sway = sim::Sway { eye_frames: n, ..Default::default() };
    assert!(sim::issues(&sway).iter().any(|i| i.code == "bangs_cover_eyes" && i.level == "warning"));
    // Two frames are a flick, not a cover; and a fringe that lies there at rest is `eyes_covered`'s.
    let (rig, wearer, poses, run) = eye_rig(2);
    let n = sim::eye_frames(&rig, &wearer, &poses, &run);
    assert!(!sim::issues(&sim::Sway { eye_frames: n, ..Default::default() }).iter().any(|i| i.code == "bangs_cover_eyes"));
}

#[test]
fn hair_gap_fires_when_neighbouring_locks_drift_apart() {
    let mut rig = straight_chains(2);
    rig.colliders.clear();
    rig.tie_neighbours();
    assert!(!rig.links.is_empty());
    let wearer = Wearer::new("standard").unwrap();
    let rest: Vec<Vec<Vec3>> = rig.chains.iter().map(|c| c.joints.clone()).collect();
    let mut apart = rest.clone();
    apart[1].iter_mut().for_each(|p| p.x += 0.1);
    let sway = sim::measure(&rig, &wearer, &still(3), &run_of(&rig, vec![apart.clone(); 3]));
    assert!(sway.gap > sim::GAP_LIMIT, "{sway:?}");
    assert!(sim::issues(&sway).iter().any(|i| i.code == "hair_gap" && i.level == "warning"));
    let sway = sim::measure(&rig, &wearer, &still(3), &run_of(&rig, vec![rest; 3]));
    assert!(sway.gap <= 1.0 && !sim::issues(&sway).iter().any(|i| i.code == "hair_gap"), "{sway:?}");
}

#[test]
fn the_tie_between_neighbours_keeps_them_together_in_the_simulation() {
    let (_, wearer, rig) = rig_of("bob", "standard");
    let poses = slash(&wearer);
    let tied = sim::measure(&rig, &wearer, &poses, &sim::simulate(&rig, &poses, 60.0)).gap;
    let mut loose = sim::Rig { chains: Vec::new(), colliders: Vec::new(), scale: rig.scale, links: Vec::new() };
    for c in &rig.chains {
        loose.chains.push(sim::SpringChain { name: c.name.clone(), group: c.group.clone(), joints: c.joints.clone(), stiffness: c.stiffness, drag: c.drag, gravity: c.gravity, hit: c.hit, angle: c.angle, inertia: c.inertia, falloff: c.falloff });
    }
    for c in &rig.colliders {
        loose.colliders.push(sim::Collider { bone: c.bone.clone(), centre: c.centre, tail: c.tail, radius: c.radius });
    }
    loose.links = rig.links.clone();
    // Same run measured the same way, but simulated with the ties taken out.
    let mut untied = sim::Rig { links: Vec::new(), ..loose };
    let run = sim::simulate(&untied, &poses, 60.0);
    untied.links = rig.links.clone();
    let apart = sim::measure(&untied, &wearer, &poses, &run).gap;
    assert!(tied < apart, "{tied} against {apart}");
}

#[test]
fn the_capsules_follow_the_body_s_own_surface() {
    // Where hair of the back's thickest lock would rest on a capsule, the mesh's distance field
    // says how far inside the skin it is: never more than 10 mm, whichever the lock.
    let (_, wearer, rig) = rig_of("long_straight", "standard");
    for hit in [0.007f32, 0.018, 0.022] {
        let mut worst = 0.0f32;
        let mut y = 0.95;
        while y < 1.62 {
            let mut x = -0.35;
            while x < 0.35 {
                let mut z = -0.25;
                while z < 0.25 {
                    let p = vec3(x, y, z);
                    let reach = rig.colliders.iter().map(|c| p.distance(sim::on_segment(c.centre, c.tail, p)) - c.radius).fold(f32::MAX, f32::min);
                    if reach >= hit {
                        worst = worst.max(hit - wearer.distance(p));
                    }
                    z += 0.02;
                }
                x += 0.02;
            }
            y += 0.02;
        }
        assert!(worst < 0.010, "hit {hit}: {:.1} mm", worst * 1000.0);
    }
    // Capsules, not the old shrunken spheres: a stack across the trunk, the neck, the arms.
    assert!(rig.colliders.iter().filter(|c| c.bone == "chest").count() >= 8);
    assert!(rig.colliders.iter().any(|c| c.bone == "leftLowerArm") && rig.colliders.iter().any(|c| c.bone == "neck"));
    assert!(rig.colliders.iter().any(|c| c.centre.distance(c.tail) > 0.1));
}

/// How close to a capsule's skin (metres) a joint must be in both frames for a change of side
/// to count as going through it rather than round it far off.
const THROUGH_NEAR: f32 = 0.05;

/// Joints that are beside a capsule in one frame and beside it on the opposite side in the next:
/// they went through the body part, not round it. The count and the first one.
fn through(rig: &sim::Rig, poses: &[sim::Poses], run: &sim::Run) -> (usize, String) {
    let mut found = (0, String::new());
    for f in 1..run.frames.len() {
        let (now, was) = (sim::posed(rig, &poses[f]), sim::posed(rig, &poses[f - 1]));
        for (k, chain) in rig.chains.iter().enumerate() {
            for i in 1..chain.joints.len() {
                let (p, q) = (run.frames[f][k][i], run.frames[f - 1][k][i]);
                for (c, (&(a, b, r, bone), &(a0, b0, r0, _))) in now.iter().zip(&was).enumerate() {
                    let d = p - sim::on_segment(a, b, p);
                    let d0 = q - sim::on_segment(a0, b0, q);
                    if d.length() < r + THROUGH_NEAR && d0.length() < r0 + THROUGH_NEAR && d.dot(d0) < 0.0 {
                        if found.0 == 0 {
                            found.1 = format!("{} joint {i} frame {f} through the {bone} (capsule {c})", chain.name);
                        }
                        found.0 += 1;
                    }
                }
            }
        }
    }
    found
}

#[test]
#[ignore]
fn locks_through_the_arm_numbers() {
    // Not yet a check: a head turn and the slash still carry joints of long hair across the
    // upper arm and forearm in one frame (between 7 and 36 joint frames a run). Printed so a
    // fix can be measured; `through` below proves the measure.
    for name in ["long_straight", "hime_cut", "twin_tails"] {
        let (_, wearer, rig) = rig_of(name, "standard");
        for (what, poses) in [("turn", sim::head_turn(&wearer, 70.0)), ("slash", slash(&wearer))] {
            let (count, at) = through(&rig, &poses, &sim::simulate(&rig, &poses, 60.0));
            println!("THROUGH {name} {what} {count} {at}");
        }
    }
}

#[test]
fn through_finds_a_joint_carried_across_the_forearm_and_not_one_going_round_it() {
    // A joint beside the forearm that is beside it on the other side one frame later.
    let (_, _, rig) = rig_of("long_straight", "standard");
    let poses = still(3);
    let arm = sim::posed(&rig, &poses[0]).into_iter().find(|c| c.3 == "leftLowerArm").unwrap();
    // Across the forearm away from the trunk, so that the turn round it stays clear of the hips.
    let axis = (arm.1 - arm.0).normalize();
    let out = Vec3::NEG_X - axis * Vec3::NEG_X.dot(axis);
    let (mid, across) = ((arm.0 + arm.1) * 0.5, out.normalize() * (arm.2 + 0.01));
    let mut frames: Vec<Vec<Vec<Vec3>>> = (0..3).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect();
    *frames[1][0].last_mut().unwrap() = mid + across;
    *frames[2][0].last_mut().unwrap() = mid - across;
    assert!(through(&rig, &poses, &run_of(&rig, frames)).0 > 0);
    // Round it is not through it, and across it is: `through` counts a joint whose side of the
    // capsule turns more than a quarter turn between two frames. A turn of exactly a quarter is
    // the boundary, where rounding decides (on the cage the dot product came out -1e-12), so the
    // joint is taken either side of it: 80 degrees round, 100 degrees across.
    for (degrees, counted) in [(80.0f32, false), (100.0, true)] {
        let mut frames: Vec<Vec<Vec<Vec3>>> = (0..3).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect();
        let turned = glam::Quat::from_axis_angle(axis, degrees.to_radians()) * across;
        *frames[1][0].last_mut().unwrap() = mid + across;
        *frames[2][0].last_mut().unwrap() = mid + turned;
        let (count, at) = through(&rig, &poses, &run_of(&rig, frames));
        assert_eq!(count > 0, counted, "{degrees} degrees: {count} {at}");
    }
}

#[test]
fn hair_at_rest_sits_outside_the_body_and_stays_there() {
    for name in ["long_straight", "twin_tails", "ponytail", "hime_cut"] {
        let (_, wearer, rig) = rig_of(name, "standard");
        let still: Vec<sim::Poses> = (0..120).map(|_| sim::fk(&wearer, &sim::hanging(&wearer))).collect();
        let run = sim::simulate(&rig, &still, 60.0);
        let sway = sim::measure(&rig, &wearer, &still, &run);
        assert!(sway.into_body_mm <= 1.0, "{name}: {sway:?}");
        // And it settles where it was put, to a few millimetres of sag.
        for (k, c) in rig.chains.iter().enumerate() {
            for (i, p) in run.frames[119][k].iter().enumerate() {
                assert!(p.distance(c.joints[i]) < 0.045, "{name} {} joint {i}: {:.0} mm", c.name, p.distance(c.joints[i]) * 1000.0);
            }
        }
    }
}

// ---- one stiff plate -------------------------------------------------------------------------

#[test]
fn plate_motion_fires_when_a_group_moves_as_one_board_and_not_when_the_locks_fan() {
    let rig = straight_chains(8);
    let wearer = Wearer::new("standard").unwrap();
    let poses = still(4);
    let swung = |spread: f32| -> sim::Run {
        let frames = (0..4)
            .map(|f| {
                rig.chains
                    .iter()
                    .enumerate()
                    .map(|(k, c)| {
                        c.joints
                            .iter()
                            .enumerate()
                            .map(|(i, &p)| p + vec3(0.05 * f as f32 * (i as f32 / 3.0) * (1.0 + spread * (k as f32 - 3.5) / 3.5), 0.0, 0.0))
                            .collect()
                    })
                    .collect()
            })
            .collect();
        run_of(&rig, frames)
    };
    // Every chain carried the same way: a board.
    let board = sim::measure(&rig, &wearer, &poses, &swung(0.0));
    let (group, share) = board.plate.clone().expect("the group moved far enough to judge");
    assert!(group == "back" && share < 0.01, "{board:?}");
    let issue = sim::issues(&board).into_iter().find(|i| i.code == "plate_motion").expect("a board is reported");
    assert_eq!(issue.level, "warning");
    // The same swing with each chain going its own distance: the tips fan.
    let fan = sim::measure(&rig, &wearer, &poses, &swung(0.9));
    assert!(fan.plate.as_ref().unwrap().1 > sim::PLATE_LIMIT, "{fan:?}");
    assert!(!sim::issues(&fan).iter().any(|i| i.code == "plate_motion"));
    // Five chains are no group to judge, and a group that hardly moved is not either.
    assert!(sim::measure(&straight_chains(5), &wearer, &poses, &run_of(&straight_chains(5), swung(0.0).frames.iter().map(|f| f[..5].to_vec()).collect())).plate.is_none());
}

#[test]
fn split_back_locks_turn_lock_by_lock_instead_of_moving_as_a_board() {
    for name in ["long_straight", "hime_cut"] {
        let part = built(&format!("{}[back]\nstrands = 2", preset(name)), "standard");
        let rig = sim::Rig::from_meta(&part.meta, &Wearer::new("standard").unwrap()).unwrap();
        // Two chains side by side in each of the five large locks, each with the lock's own joint count.
        let back = rig.chains.iter().filter(|c| c.group == "back").count();
        assert!(back >= 10, "{name}: {back} back chains");
        for what in ["turn", "slash"] {
            let share = part.metrics["sway"][what]["plate_motion"].as_f64().expect("the group moved far enough to judge");
            assert!(share > f64::from(sim::PLATE_LIMIT) * 3.0, "{name} {what}: {share}");
        }
        assert!(part.issues.iter().all(|i| i.code != "plate_motion"));
    }
}

// ---- the hair as a mass ----------------------------------------------------------------------

#[test]
fn hair_fan_fires_when_the_locks_open_out_below_the_chin() {
    let (part, wearer, rig) = rig_of("long_straight", "standard");
    let head = geo::Head::new(&wearer);
    let poses = still(4);
    let resting = run_of(&rig, (0..4).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect());
    let rest = mass::opening(&part, &rig, &wearer, &poses, &resting).expect("long hair hangs below the chin");
    assert!((rest - 1.0).abs() < 1e-3, "{rest}");
    assert!(sim::issues(&sim::Sway { fan: Some(rest), ..Default::default() }).iter().all(|i| i.code != "hair_fan"));
    // Every hanging chain swung out sideways in proportion to where it hangs, more toward its
    // end: the locks open like a folding fan and the hair between them stretches into blades.
    let frames: Vec<Vec<Vec<Vec3>>> = (0..4)
        .map(|f| {
            rig.chains
                .iter()
                .map(|c| {
                    let n = c.joints.len().max(2) - 1;
                    c.joints
                        .iter()
                        .enumerate()
                        .map(|(i, &p)| {
                            if f < 2 || !matches!(c.group.as_str(), "back" | "sides") {
                                return p;
                            }
                            let l = head.local(p);
                            head.world(l + vec3(l.x * 6.0 * i as f32 / n as f32, 0.0, 0.0))
                        })
                        .collect()
                })
                .collect()
        })
        .collect();
    let fan = mass::opening(&part, &rig, &wearer, &poses, &run_of(&rig, frames)).unwrap();
    assert!(fan > sim::FAN_LIMIT, "{fan}");
    let issue = sim::issues(&sim::Sway { fan: Some(fan), ..Default::default() }).into_iter().find(|i| i.code == "hair_fan").expect("a fan is reported");
    assert_eq!(issue.level, "warning");
    // The shipped hair stays under the limit in both swings.
    for what in ["turn", "slash"] {
        let v = part.metrics["sway"][what]["hair_fan"].as_f64().unwrap();
        assert!(v < f64::from(sim::FAN_LIMIT), "{what}: {v}");
    }
}

#[test]
fn hair_depth_fires_on_one_sheet_of_locks_and_on_layers_that_fall_together() {
    let (part, wearer, rig) = rig_of("long_straight", "standard");
    let poses = still(8);
    let resting = run_of(&rig, (0..8).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect());
    let (rest, least) = mass::back_depth(&part, &rig, &wearer, &poses, &resting).expect("long hair hangs behind the head");
    // (The rest pose replayed through the skinning lands within a millimetre of the build.)
    assert!(rest > sim::DEPTH_LEAST && least > sim::DEPTH_MOVING && (least - rest).abs() < rest * 0.02, "{rest} {least}");
    assert!(sim::issues(&sim::Sway { depth: Some((rest, least)), ..Default::default() }).iter().all(|i| i.code != "hair_depth"));
    // The same hair with one layer of locks: a sheet.
    let sheet = built(&format!("{}[back]\nlayers = 1", preset("long_straight")), "standard");
    let one = sim::Rig::from_meta(&sheet.meta, &wearer).unwrap();
    let still_one = run_of(&one, (0..8).map(|_| one.chains.iter().map(|c| c.joints.clone()).collect()).collect());
    let (thin, _) = mass::back_depth(&sheet, &one, &wearer, &poses, &still_one).unwrap();
    assert!(thin < sim::DEPTH_LEAST, "{thin}");
    let issue = sim::issues(&sim::Sway { depth: Some((thin, thin)), ..Default::default() }).into_iter().find(|i| i.code == "hair_depth").expect("a sheet is reported");
    assert_eq!(issue.level, "warning");
    // The layered hair in a frame where its layers have fallen onto each other: every hanging
    // vertex brought halfway to one shell behind the head.
    let head = geo::Head::new(&wearer);
    let mut fallen = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for piece in fallen.pieces.iter_mut().filter(|p| p.name.starts_with("back") || p.name.starts_with("sides") || p.name.starts_with("cap")) {
        for p in piece.positions.iter_mut() {
            let l = head.local(*p);
            let r = vec3(l.x, 0.0, l.z).length().max(1e-4);
            let shell = vec3(l.x / r * 0.5, l.y, l.z / r * 0.5);
            *p = head.world(l.lerp(shell, 0.5));
        }
    }
    let (rest, least) = mass::depth_through(&part, &head, std::iter::once(fallen)).unwrap();
    assert!(least < sim::DEPTH_MOVING, "{rest} {least}");
    assert!(sim::issues(&sim::Sway { depth: Some((rest, least)), ..Default::default() }).iter().any(|i| i.code == "hair_depth"));
    // The shipped hair keeps its depth in both swings.
    for what in ["turn", "slash"] {
        let v = part.metrics["sway"][what]["hair_depth"].as_array().unwrap();
        assert!(v[0].as_f64().unwrap() >= f64::from(sim::DEPTH_LEAST) && v[1].as_f64().unwrap() >= f64::from(sim::DEPTH_MOVING), "{what}: {v:?}");
    }
}

#[test]
fn hair_volume_fires_on_flat_ribbons_and_on_hair_that_thins_in_a_swing() {
    let (part, wearer, rig) = rig_of("long_straight", "standard");
    let head = geo::Head::new(&wearer);
    let poses = still(4);
    let resting = run_of(&rig, (0..4).map(|_| rig.chains.iter().map(|c| c.joints.clone()).collect()).collect());
    let (rest, least) = mass::volume(&part, &rig, &wearer, &poses, &resting).expect("long hair to sound");
    assert!(rest > sim::VOLUME_LEAST * 2.0 && (least - rest).abs() < 1e-4, "{rest} {least}");
    assert!(sim::issues(&sim::Sway { volume: Some((rest, least)), ..Default::default() }).iter().all(|i| i.code != "hair_volume"));
    // The same hair pressed into one thin shell round the head: ribbons with no depth.
    let mut flat = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for piece in flat.pieces.iter_mut().filter(|p| p.name.starts_with("back") || p.name.starts_with("sides") || p.name.starts_with("cap")) {
        for p in piece.positions.iter_mut() {
            let l = head.local(*p);
            let r = vec3(l.x, 0.0, l.z).length().max(1e-4);
            *p = head.world(vec3(l.x / r * 0.55, l.y, l.z / r * 0.55));
        }
    }
    let (thin, _) = mass::volume(&flat, &rig, &wearer, &poses, &resting).expect("still hair to sound");
    assert!(thin < sim::VOLUME_LEAST * 0.5, "{thin}");
    let issue = sim::issues(&sim::Sway { volume: Some((thin, thin)), ..Default::default() }).into_iter().find(|i| i.code == "hair_volume").expect("ribbons are reported");
    assert_eq!(issue.level, "warning");
    // The real hair with every hanging chain flung far out to one side: the back of the head empties.
    // (Frames are sounded every sixth; the seventh is flung.)
    let poses = still(8);
    let flung = run_of(
        &rig,
        (0..8)
            .map(|f| rig.chains.iter().map(|c| c.joints.iter().enumerate().map(|(i, &p)| if f > 1 && i > 0 && c.group != "bangs" { p + vec3(0.5, 0.2, 0.0) } else { p }).collect()).collect())
            .collect(),
    );
    let (rest, least) = mass::volume(&part, &rig, &wearer, &poses, &flung).unwrap();
    assert!(least < rest * sim::VOLUME_KEPT, "{rest} {least}");
    assert!(sim::issues(&sim::Sway { volume: Some((rest, least)), ..Default::default() }).iter().any(|i| i.code == "hair_volume"));
    // The shipped presets keep their depth in both swings.
    for what in ["turn", "slash"] {
        let v = part.metrics["sway"][what]["hair_volume"].as_array().unwrap();
        assert!(v[1].as_f64().unwrap() > v[0].as_f64().unwrap() * f64::from(sim::VOLUME_KEPT), "{what}: {v:?}");
    }
}

#[test]
#[ignore = "prints the mass numbers of every preset"]
fn mass_numbers() {
    for name in names() {
        if std::env::var("NUM_ONLY").is_ok_and(|only| only != name) {
            continue;
        }
        let (part, wearer, rig) = rig_of(name, "standard");
        for (what, poses) in [("turn", sim::head_turn(&wearer, 70.0)), ("slash", slash(&wearer))] {
            let run = sim::simulate(&rig, &poses, 60.0);
            println!(
                "MASS {name} {what} back_depth {:?} opening {:?} volume {:?}",
                mass::back_depth(&part, &rig, &wearer, &poses, &run),
                mass::opening(&part, &rig, &wearer, &poses, &run),
                mass::volume(&part, &rig, &wearer, &poses, &run)
            );
        }
    }
}

#[test]
#[ignore = "prints the hair outline against the skull's"]
fn outline_numbers() {
    for name in ["bob", "braid", "hime_cut", "long_straight", "ponytail", "short_male", "spiky", "twin_tails"] {
        let (part, _, _) = rig_of(name, "standard");
        println!("SILHOUETTE {name:14} {}", part.metrics["sway"]["slash"]["hair_silhouette_ratio"]);
    }
}

#[test]
fn hair_silhouette_fires_on_hair_combed_flat_to_the_skull() {
    let issues_of = |part: &Part, head: &super::geo::Head| {
        let want = sim::CROWN_LEAST + sim::CROWN_PER_VOLUME * part.meta["volume"].as_f64().unwrap() as f32;
        let sil = super::mass::silhouette_through(part, head, std::iter::empty());
        sim::issues(&sim::Sway { silhouette: Some((sil, want)), ..Default::default() })
    };
    let (part, wearer, _) = rig_of("long_straight", "standard");
    let head = super::geo::Head::new(&wearer);
    assert!(!issues_of(&part, &head).iter().any(|i| i.code == "hair_silhouette"));
    // Every point of the hair drawn most of the way in to the skin: a cap that hugs the head.
    let mut flat = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for piece in &mut flat.pieces {
        for p in &mut piece.positions {
            let q = head.local(*p);
            let d = head.distance(q);
            if d > 0.0 && q.length() < 1.2 {
                *p = head.world(q - head.out(q) * d * 0.8);
            }
        }
    }
    let found = issues_of(&flat, &head);
    assert!(found.iter().any(|i| i.code == "hair_silhouette" && i.message.contains("crown")), "{:?}", found.iter().map(|i| &i.message).collect::<Vec<_>>());
    // The same hair pressed in from the sides only: the crown still rises, the ears are bare.
    let mut narrow = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for piece in &mut narrow.pieces {
        for p in &mut piece.positions {
            let q = head.local(*p);
            *p = head.world(vec3(q.x * 0.75, q.y, q.z));
        }
    }
    let found = issues_of(&narrow, &head);
    assert!(found.iter().any(|i| i.code == "hair_silhouette" && i.message.contains("ears")), "{:?}", found.iter().map(|i| &i.message).collect::<Vec<_>>());
    // Every preset stands off the head in the sway the build ran.
    for name in ["bob", "braid", "hime_cut", "long_straight", "ponytail", "short_male", "spiky", "twin_tails"] {
        let (part, _, _) = rig_of(name, "standard");
        assert!(!part.issues.iter().any(|i| i.code == "hair_silhouette"), "{name}: {:?}", part.metrics["sway"]["slash"]["hair_silhouette_ratio"]);
    }
}

#[test]
#[ignore = "prints the contrast inside the hair from behind"]
fn contrast_numbers() {
    for name in names() {
        let (part, wearer, _) = rig_of(name, "standard");
        println!("CONTRAST {name:14} {:?}", super::look::inner_contrast(&part, &wearer));
    }
}

#[test]
fn hair_inner_contrast_fires_on_one_flat_fill() {
    let (part, wearer, _) = rig_of("hime_cut", "standard");
    let shown = super::look::inner_contrast(&part, &wearer).unwrap();
    assert!(super::look::issue(&shown).is_none(), "{shown:?}");
    // Every piece, lit, shaded and highlight, in the one dark colour the preset used to have.
    let mut flat = Part { pieces: part.pieces.clone(), meta: part.meta.clone(), ..Part::default() };
    for p in &mut flat.pieces {
        p.color = [0x24, 0x1c, 0x2e];
        p.shade = Some(p.color);
    }
    let c = super::look::inner_contrast(&flat, &wearer).unwrap();
    assert!(super::look::issue(&c).is_some_and(|i| i.code == "hair_inner_contrast"), "{c:?}");
    assert!(c.locks[0].is_some_and(|l| l < super::look::LOCKS_LEAST) && c.width[0].is_some_and(|w| w >= super::look::MASS_WIDE), "{c:?}");
    // With the spread alone it would pass: a mass across the back that shows one lock fails.
    let one = super::look::Contrast { spread: [Some(60.0), Some(40.0)], locks: [Some(1), Some(1)], width: [Some(0.8), Some(0.8)] };
    assert!(super::look::issue(&one).is_some_and(|i| i.message.contains("lock")));
    // The lock count: three lit places with creases between them, and a flat row as one.
    assert_eq!(super::look::count_locks(&[60.0, 62.0, 40.0, 61.0, 63.0, 41.0, 64.0]), 3);
    assert_eq!(super::look::count_locks(&[50.0; 12]), 1);
    // Every preset has lit locks, shade and highlight apart.
    for name in names() {
        let (part, _, _) = rig_of(name, "standard");
        assert!(!part.issues.iter().any(|i| i.code == "hair_inner_contrast"), "{name}: {}", part.metrics["hair_inner_contrast"]);
    }
}

#[test]
fn a_tail_with_little_taper_stays_wide_down_to_its_end() {
    // Across the tail's lowest quarter, side to side and front to back.
    let width = |taper: f32| {
        let part = built(&format!("preset = \"ponytail\"\n[tails]\nlength = 3.0\ntaper = {taper}\n"), "standard");
        let tail: Vec<Vec3> = part.pieces.iter().filter(|p| p.name.contains("tail")).flat_map(|p| p.positions.iter().copied()).collect();
        assert!(!tail.is_empty(), "{:?}", part.pieces.iter().map(|p| &p.name).collect::<Vec<_>>());
        let (low, high) = tail.iter().fold((f32::MAX, f32::MIN), |(l, h), p| (l.min(p.y), h.max(p.y)));
        let band: Vec<&Vec3> = tail.iter().filter(|p| p.y < low + 0.25 * (high - low)).collect();
        let span = |f: fn(&Vec3) -> f32| band.iter().map(|p| f(p)).fold(f32::MIN, f32::max) - band.iter().map(|p| f(p)).fold(f32::MAX, f32::min);
        span(|p| p.x) + span(|p| p.z)
    };
    let (pointed, brush) = (width(0.65), width(0.1));
    assert!(brush > pointed * 1.25, "{brush} against {pointed}");
}
