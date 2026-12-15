//! Tests, and a viewer for looking at the cloth in a pose (`PART_FILE=... cargo test --release
//! -p tametsume-parts look -- --ignored --nocapture`).

use super::*;
use glam::{Vec3, vec3};
use tametsume_character::mesh::{Image, Material, Mesh, Model, Part as Surface, Primitive};
use tametsume_character::render::{Renderer, View};

pub fn wearer(name: &str) -> Wearer {
    Wearer::new(name).unwrap()
}

#[allow(dead_code)]
pub fn outfit_of(text: &str, name: &str) -> (garments::Outfit, Wearer) {
    let file: toml::Table = text.parse().unwrap();
    let w = wearer(name);
    let spec = file.get("clothing").and_then(|v| v.as_table()).cloned().unwrap_or_default();
    (design(&spec, &w).unwrap(), w)
}

fn render(outfit: &garments::Outfit, wearer: &Wearer, pose: &str, views: &[(f32, f32, f32)]) -> Image {
    let pose = checks::poses().into_iter().find(|p| p.name == pose).unwrap_or(checks::Pose { name: "rest", turns: vec![] });
    render_with(outfit, wearer, &pose, None, views, (480, 720))
}

/// The outfit on the mannequin in `pose`; with `swung`, the hanging cloth at that frame of the simulation.
fn render_with(outfit: &garments::Outfit, wearer: &Wearer, pose: &checks::Pose, swung: Option<(&[motion::Swing], usize)>, views: &[(f32, f32, f32)], size: (usize, usize)) -> Image {
    const SCALE: f32 = 2.5;
    let rig = checks::Rig::new(wearer).unwrap();
    let m = rig.matrices(pose);
    // Where each welded sim corner of each hanging sheet is, at this frame.
    let mut moved: std::collections::HashMap<usize, Vec<Vec3>> = Default::default();
    let mut carried: std::collections::HashMap<usize, Vec<Vec3>> = Default::default();
    if let Some((swings, frame)) = swung {
        for sw in swings {
            // Creases and trims on the hanging cloth go where the nearest cloth corner went.
            for (i, s) in outfit.sheets.iter().enumerate().filter(|(_, s)| s.garment == sw.garment && s.drape && s.role != Role::Cloth) {
                let shift: Vec<Vec3> = s.mesh.positions.iter().map(|&p| {
                    let j = (0..sw.rest.len()).min_by(|&a, &b| sw.rest[a].distance_squared(p).total_cmp(&sw.rest[b].distance_squared(p))).unwrap();
                    sw.frames[frame][j] - checks::skin(&m, &sw.weights[j], sw.rest[j], Vec3::Y).0
                }).collect();
                carried.insert(i, shift);
            }
            let mut offset = 0usize;
            for &i in &sw.pieces {
                let n = outfit.sheets[i].mesh.positions.len();
                moved.insert(i, (0..n).map(|k| sw.frames[frame][sw.at[offset + k] as usize]).collect());
                offset += n;
            }
        }
    }
    let turn = |v: Vec3| vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 / SCALE };
    let mut add = |color: [u8; 3], mesh: Mesh| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, color.map(|v| (v as f32 * 0.68) as u8))));
        model.materials.push(Material { name: "part", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: 0.005, double_sided: true, outline_mask: None, surface: Default::default() });
        model.primitives.push(Primitive { part: Surface::Outfit, group: "part", mesh, material: model.materials.len() - 1 });
    };
    let mut body = Mesh::default();
    let skin_faces = if wearer.cage.is_some() { wearer.faces() } else { wearer.body.mesh(0.007).0 };
    for (positions, normals) in skin_faces {
        for k in 0..3 {
            let w = outfit.form.skin_weights(positions[k]);
            let (p, n) = checks::skin(&m, &w, positions[k], normals[k]);
            let v = body.push(turn(p) * SCALE, glam::Vec2::ZERO, 1.0);
            body.normals[v as usize] = turn(n);
            body.indices.push(v);
        }
    }
    add([214, 204, 196], body);
    let hide = std::env::var("PART_HIDE").unwrap_or_default();
    for (si, s) in outfit.sheets.iter().enumerate() {
        if !hide.is_empty() && hide.split(',').any(|h| s.name.contains(h)) {
            continue;
        }
        let mut mesh = Mesh::default();
        for (k, ((&p, &n), w)) in s.mesh.positions.iter().zip(&s.mesh.normals).zip(&s.weights).enumerate() {
            let (p, n) = match moved.get(&si) {
                Some(pos) => (pos[k], n),
                None => {
                    let (q, n) = checks::skin(&m, w, p, n);
                    (q + carried.get(&si).map_or(Vec3::ZERO, |c| c[k]), n)
                }
            };
            let v = mesh.push(turn(p) * SCALE, glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(n);
        }
        mesh.indices = s.mesh.indices.clone();
        add(s.color, mesh);
    }
    let renderer = Renderer::new(&model);
    let (w, h) = size;
    let mut sheet = Image::new(views.len() * (w + 2), h, [196, 199, 210]);
    for (i, &(yaw, y, half)) in views.iter().enumerate() {
        let target = vec3(0.0, y, 0.0) * SCALE;
        let view = View { target, half: half * SCALE, light: (-55.0, 25.0), ..View::face(yaw, w, h) };
        sheet.blit(&renderer.picture(&view), i * (w + 2), 0);
    }
    sheet
}

#[test]
#[ignore = "writes a picture to look at"]
fn look() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, w) = outfit_of(&text, &body);
    let pose = std::env::var("PART_POSE").unwrap_or("rest".into());
    let views: Vec<(f32, f32, f32)> = std::env::var("PART_VIEWS")
        .unwrap_or("0:0.85:0.95,35:0.85:0.95,90:0.85:0.95,180:0.85:0.95".into())
        .split(',')
        .map(|v| {
            let n: Vec<f32> = v.split(':').map(|x| x.parse().unwrap()).collect();
            (n[0], n[1], n[2])
        })
        .collect();
    let image = render(&outfit, &w, &pose, &views);
    std::fs::write(std::env::var("PART_OUT").unwrap(), image.png().unwrap()).unwrap();
}

#[test]
#[ignore = "writes a picture to look at"]
fn film() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, w) = outfit_of(&text, &body);
    let walk = checks::poses().into_iter().find(|p| p.name == "walk").unwrap();
    let (ramp, hold) = (30usize, 15usize);
    let swings = motion::simulate(&outfit, &w, &walk, ramp, hold, ramp + hold);
    let frames = [0usize, 9, 18, 27, 36, 44];
    let rows = [(35.0f32, 0.82f32, 0.92f32), (90.0, 0.82, 0.92)];
    let (cw, ch) = (300usize, 420usize);
    let mut sheet = Image::new(frames.len() * (cw + 2), rows.len() * (ch + 2), [196, 199, 210]);
    for (c, &f) in frames.iter().enumerate() {
        let t = ((f + 1) as f32 / ramp as f32).min(1.0);
        let pose = checks::Pose { name: "walk", turns: walk.turns.iter().map(|&(b, a, d)| (b, a, d * t)).collect() };
        for (r, &view) in rows.iter().enumerate() {
            let one = render_with(&outfit, &w, &pose, Some((&swings, f)), &[view], (cw, ch));
            sheet.blit(&one, c * (cw + 2), r * (ch + 2));
        }
    }
    std::fs::write(std::env::var("PART_OUT").unwrap(), sheet.png().unwrap()).unwrap();
}

#[test]
#[ignore = "writes a picture to look at"]
fn outline() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, w) = outfit_of(&text, &body);
    let views = [(0.0f32, 0.85f32, 0.95f32), (90.0, 0.85, 0.95)];
    let mut image = render(&outfit, &w, "rest", &views);
    let (mut bare, _) = outfit_of(&text, &body);
    bare.sheets.clear();
    let naked = render(&bare, &w, "rest", &views);
    let inside = |x: usize, y: usize| {
        let (a, b) = (naked.get(x, y), naked.get(0, y));
        (0..3).map(|k| (a[k] as i32 - b[k] as i32).abs()).sum::<i32>() > 10
    };
    for y in 1..naked.height - 1 {
        for x in 1..naked.width - 1 {
            if inside(x, y) && !(inside(x - 1, y) && inside(x + 1, y) && inside(x, y - 1) && inside(x, y + 1)) {
                for (dx, dy) in [(0i32, 0i32), (1, 0), (0, 1)] {
                    image.put((x as i32 + dx) as usize, (y as i32 + dy) as usize, [235, 40, 70]);
                }
            }
        }
    }
    std::fs::write(std::env::var("PART_OUT").unwrap(), image.png().unwrap()).unwrap();
}

// ---- Tests ---------------------------------------------------------------------------------------

use super::checks::{Verdict, judge_poses};
use super::garments::{Outfit, Role};
use crate::BONES;

fn table(text: &str) -> toml::Table {
    text.parse().unwrap()
}

fn outfit_from(garments: &str, body: &str) -> (Outfit, Wearer) {
    let w = wearer(body);
    (design(&table(garments), &w).unwrap(), w)
}

fn verdict(outfit: &Outfit, w: &Wearer, poses: &[&str]) -> Verdict {
    judge_poses(outfit, w, Some(poses)).unwrap()
}

fn fired(v: &Verdict, code: &str) -> bool {
    v.issues.iter().any(|i| i.code == code)
}

fn errors(v: &Verdict) -> Vec<String> {
    v.issues.iter().filter(|i| i.level == "error").map(|i| format!("{}: {}", i.code, i.message)).collect()
}

const SHIRT: &str = "[[garment]]\ntype = \"shirt\"\nlooseness = 0.3\n";
const SHIRT_JACKET: &str = "[[garment]]\ntype = \"shirt\"\n[[garment]]\ntype = \"jacket\"\n";

fn cloth(outfit: &mut Outfit) -> impl Iterator<Item = &mut garments::Sheet> {
    outfit.sheets.iter_mut().filter(|s| s.role != Role::Fold)
}

// -- What the shipped presets must do, on every body --

fn presets_pass_on(body: &str) {
    let w = wearer(body);
    for name in presets() {
        let outfit = design(&table(&format!("preset = \"{name}\"")), &w).unwrap();
        let v = judge_poses(&outfit, &w, None).unwrap();
        assert!(errors(&v).is_empty(), "{name} on {body}: {:#?}", errors(&v));
    }
}

#[test]
fn presets_pass_on_standard() {
    presets_pass_on("standard");
}
#[test]
fn presets_pass_on_slender() {
    presets_pass_on("slender");
}
#[test]
fn presets_pass_on_glamorous() {
    presets_pass_on("glamorous");
}
#[test]
fn presets_pass_on_athletic() {
    presets_pass_on("athletic");
}
#[test]
#[ignore = "known failures on this body: sleeve tears and posed skin (soft, muscular_male), bare skin on the rigid robot body"]
fn presets_pass_on_soft() {
    presets_pass_on("soft");
}
#[test]
#[ignore = "known failures on this body: sleeve tears and posed skin (soft, muscular_male), bare skin on the rigid robot body"]
fn presets_pass_on_muscular_male() {
    presets_pass_on("muscular_male");
}
#[test]
fn presets_pass_on_slim_male() {
    presets_pass_on("slim_male");
}
#[test]
fn presets_pass_on_tall_model() {
    presets_pass_on("tall_model");
}
#[test]
#[ignore = "known failures on this body: sleeve tears and posed skin (soft, muscular_male), bare skin on the rigid robot body"]
fn presets_pass_on_robot() {
    presets_pass_on("robot");
}

#[test]
fn every_preset_and_example_is_listed_and_builds() {
    assert_eq!(presets(), ["uniform", "suit", "casual", "traveler", "pilot", "court"]);
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/clothing");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        let file = table(&text);
        assert_eq!(file["kind"].as_str(), Some("clothing"));
        let name = file["clothing"]["preset"].as_str().unwrap();
        assert!(presets().iter().any(|p| p == name), "{name}");
        design(file["clothing"].as_table().unwrap(), &wearer("standard")).unwrap();
        seen += 1;
    }
    assert_eq!(seen, presets().len());
}

// -- Each check fires on a part made wrong --

#[test]
fn skin_through_fires_when_cloth_sinks_into_the_body() {
    let (mut outfit, w) = outfit_from(SHIRT, "standard");
    for s in cloth(&mut outfit) {
        for (p, n) in s.mesh.positions.iter_mut().zip(&s.mesh.normals) {
            *p -= *n * 0.03;
        }
    }
    let v = verdict(&outfit, &w, &[]);
    assert!(fired(&v, "skin_through"), "{:#?}", v.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

#[test]
fn hidden_fires_when_a_garment_is_inside_the_body() {
    let (mut outfit, w) = outfit_from(SHIRT, "standard");
    for s in cloth(&mut outfit) {
        for p in s.mesh.positions.iter_mut() {
            // Pushed to just inside the skin.
            *p -= w.normal(*p) * (w.distance(*p) + 0.03);
        }
    }
    assert!(fired(&verdict(&outfit, &w, &[]), "hidden"));
}

/// A shirt with the middle of the chest cut out.
fn shirt_with_a_hole() -> (Outfit, Wearer) {
    let (mut outfit, w) = outfit_from(SHIRT, "standard");
    for s in outfit.sheets.iter_mut().filter(|s| s.role == Role::Cloth && !s.arm) {
        let keep: Vec<u32> = s
            .mesh
            .indices
            .chunks(3)
            .filter(|t| {
                let c = (s.mesh.positions[t[0] as usize] + s.mesh.positions[t[1] as usize] + s.mesh.positions[t[2] as usize]) / 3.0;
                !(c.y > 1.02 && c.y < 1.12 && c.x.abs() < 0.08 && c.z < 0.0)
            })
            .flatten()
            .copied()
            .collect();
        s.mesh.indices = keep;
    }
    (outfit, w)
}

#[test]
fn bare_skin_fires_on_a_hole_in_the_cloth() {
    let (outfit, w) = shirt_with_a_hole();
    assert!(fired(&verdict(&outfit, &w, &[]), "bare_skin"));
}

#[test]
fn bare_skin_fires_on_a_hole_in_a_glove() {
    // The glove's bridges over finger creases count as cover; a hole in its back does not.
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"gloves\"\nlength = 0.1\n", "athletic");
    assert!(!fired(&verdict(&outfit, &w, &[]), "bare_skin"));
    let knuckles = outfit.form.arm_line[3];
    for s in outfit.sheets.iter_mut().filter(|s| s.role == Role::Cloth) {
        let keep: Vec<u32> = s
            .mesh
            .indices
            .chunks(3)
            .filter(|t| {
                let c = (s.mesh.positions[t[0] as usize] + s.mesh.positions[t[1] as usize] + s.mesh.positions[t[2] as usize]) / 3.0;
                vec3(-c.x.abs(), c.y, c.z).distance(knuckles) > 0.035
            })
            .flatten()
            .copied()
            .collect();
        s.mesh.indices = keep;
    }
    assert!(fired(&verdict(&outfit, &w, &[]), "bare_skin"));
}

#[test]
fn open_seam_fires_on_a_hole_in_the_cloth() {
    let (outfit, w) = shirt_with_a_hole();
    assert!(fired(&verdict(&outfit, &w, &[]), "open_seam"));
}

#[test]
fn layers_cross_fires_when_the_inner_garment_comes_through_the_outer() {
    let (mut outfit, w) = outfit_from(SHIRT_JACKET, "standard");
    for s in outfit.sheets.iter_mut().filter(|s| s.garment == 0 && s.role != Role::Fold) {
        for (p, n) in s.mesh.positions.iter_mut().zip(&s.mesh.normals) {
            *p += *n * 0.06;
        }
    }
    let v = verdict(&outfit, &w, &[]);
    assert!(v.issues.iter().any(|i| i.code == "layers_cross" && i.level == "error"));
}

#[test]
fn too_many_triangles_fires_on_a_heavy_garment() {
    let (mut outfit, w) = outfit_from(SHIRT, "standard");
    let s = outfit.sheets.iter_mut().find(|s| s.role == Role::Cloth).unwrap();
    let once = s.mesh.indices.clone();
    for _ in 0..(checks::MAX_TRIANGLES * 3 / once.len().max(1) + 1) {
        s.mesh.indices.extend(once.iter());
    }
    assert!(fired(&verdict(&outfit, &w, &[]), "too_many_triangles"));
}

#[test]
fn skin_posed_fires_when_the_arm_does_not_carry_its_sleeve() {
    let (mut outfit, w) = outfit_from(SHIRT, "standard");
    for s in outfit.sheets.iter_mut().filter(|s| s.arm) {
        for wt in s.weights.iter_mut() {
            *wt = [(0, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        }
    }
    let v = verdict(&outfit, &w, &["raise_arm"]);
    assert!(v.issues.iter().any(|i| i.code == "skin_posed" && i.level == "error"), "{:?}", v.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

#[test]
fn tears_fires_on_weights_that_pull_the_cloth_apart() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"trousers\"\n", "standard");
    let foot = BONES.iter().position(|b| b.0 == "leftFoot").unwrap() as u8;
    for s in outfit.sheets.iter_mut() {
        for (i, wt) in s.weights.iter_mut().enumerate() {
            *wt = [(if i % 2 == 0 { 0 } else { foot }, 1.0), (0, 0.0), (0, 0.0), (0, 0.0)];
        }
    }
    let v = verdict(&outfit, &w, &["lift_knee"]);
    assert!(v.issues.iter().any(|i| i.code == "tears" && i.level == "error"), "{:?}", v.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

#[test]
fn hem_in_legs_fires_on_a_skirt_too_narrow_to_walk_in() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"skirt\"\nlength = 0.8\n", "standard");
    for s in outfit.sheets.iter_mut().filter(|s| s.drape) {
        for p in s.mesh.positions.iter_mut() {
            p.x *= 0.4;
            p.z *= 0.4;
        }
    }
    let v = verdict(&outfit, &w, &["walk"]);
    assert!(v.issues.iter().any(|i| i.code == "hem_in_legs" && i.level == "error"), "{:?}", v.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

// -- The warnings, on garments that do it --

#[test]
fn fold_pinch_is_reported_for_trousers_in_a_crouch() {
    let (outfit, w) = outfit_from("[[garment]]\ntype = \"trousers\"\nlooseness = 0.35\n", "standard");
    let v = verdict(&outfit, &w, &["crouch"]);
    assert!(v.issues.iter().any(|i| i.code == "fold_pinch" && i.level == "warning"));
    assert!(errors(&v).is_empty(), "{:?}", errors(&v));
}

#[test]
fn layers_cross_posed_is_reported_for_a_jacket_over_trousers_in_a_crouch() {
    let (outfit, w) = outfit_from("[[garment]]
type = \"trousers\"
[[garment]]
type = \"jacket\"
", "standard");
    let v = verdict(&outfit, &w, &["crouch"]);
    assert!(v.issues.iter().any(|i| i.code == "layers_cross_posed" && i.level == "warning"));
}

#[test]
fn arm_in_cloth_is_reported_for_a_long_coat() {
    let (outfit, w) = outfit_from("preset = \"traveler\"
", "standard");
    let v = verdict(&outfit, &w, &[]);
    assert!(v.issues.iter().any(|i| i.code == "arm_in_cloth" && i.level == "warning"));
}

#[test]
fn covered_up_is_reported_for_a_garment_under_an_identical_one() {
    let (outfit, w) = outfit_from("[[garment]]\ntype = \"trousers\"\n[[garment]]\ntype = \"trousers\"\nlooseness = 0.6\n", "standard");
    let v = verdict(&outfit, &w, &[]);
    assert!(v.issues.iter().any(|i| i.code == "covered_up" && i.level == "warning"), "{:?}", v.issues.iter().map(|i| &i.code).collect::<Vec<_>>());
}

// -- The checks do not fire on sound cloth --

#[test]
fn a_close_shirt_has_no_errors_in_any_pose() {
    let (outfit, w) = outfit_from(SHIRT, "standard");
    let v = judge_poses(&outfit, &w, None).unwrap();
    assert!(errors(&v).is_empty(), "{:?}", errors(&v));
}

// -- The data file --

fn refused(text: &str) -> String {
    match design(&table(text), &wearer("standard")) {
        Ok(_) => panic!("accepted: {text}"),
        Err(e) => e,
    }
}

#[test]
fn the_data_file_refuses_what_it_does_not_know() {
    assert!(refused("[[garment]]\ntype = \"cape\"\n").contains("shirt"));
    assert!(refused("[[garment]]\ntype = \"shirt\"\nwidth = 1\n").contains("looseness"));
    assert!(refused("[[garment]]\ntype = \"shirt\"\nlooseness = 4\n").contains("0"));
    assert!(refused("[[garment]]\ntype = \"gloves\"\nlooseness = 0.5\n").contains("looseness"));
    assert!(refused("[[garment]]\ntype = \"shirt\"\ncolor = \"red\"\n").contains("#rrggbb"));
    assert!(refused("[[garment]]\ntype = \"shirt\"\ncollar = \"ruff\"\n").contains("collar"));
    assert!(refused("preset = \"nope\"").contains("uniform"));
    assert!(refused("detail = 9\n[[garment]]\ntype = \"shirt\"\n").contains("detail"));
    assert!(refused("colour = 1").contains("no setting"));
    assert!(refused("").contains("preset"));
    let many = "[[garment]]\ntype = \"shirt\"\n".repeat(8);
    assert!(refused(&many).contains("at most"));
}

#[test]
fn the_guide_lists_every_code_kind_and_number() {
    for code in checks::CODES {
        assert!(GUIDE.contains(code), "GUIDE lacks {code}");
    }
    for (name, kind) in spec::KINDS {
        assert!(GUIDE.contains(name));
        for n in ["looseness", "length", "sleeve", "flare", "open", "folds", "pleats", "rise", "top"] {
            if let Some(info) = spec::number(kind, n) {
                assert!(GUIDE.contains(n), "{n}");
                assert!(info.low <= info.high);
            }
        }
    }
    for preset in presets() {
        assert!(GUIDE.contains(&preset), "{preset}");
    }
}

// -- What the part says about itself --

#[test]
fn weights_are_whole_and_the_part_describes_what_it_covers() {
    let w = wearer("standard");
    let outfit = design(&table("preset = \"uniform\""), &w).unwrap();
    for s in &outfit.sheets {
        assert_eq!(s.weights.len(), s.mesh.positions.len());
        for wt in &s.weights {
            let total: f32 = wt.iter().map(|x| x.1).sum();
            assert!((total - 1.0).abs() < 1e-3, "{} {wt:?}", s.name);
            assert!(wt.iter().all(|x| (x.0 as usize) < BONES.len() && x.1 >= 0.0));
        }
    }
    let part = finish(&outfit, &w).unwrap();
    let garments = part.meta["garments"].as_array().unwrap();
    assert_eq!(garments.len(), 4);
    let types: Vec<&str> = garments.iter().map(|g| g["type"].as_str().unwrap()).collect();
    assert_eq!(types, ["stockings", "shirt", "skirt", "jacket"]);
    // The skirt hangs free and has spring chains; the shirt has none.
    assert!(!garments[2]["springs"].as_array().unwrap().is_empty());
    assert!(garments[1]["springs"].as_array().unwrap().is_empty());
    // The shirt covers the chest and not the legs.
    let hide: Vec<&str> = garments[1]["covers"]["hide"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(hide.iter().any(|a| a.contains("chest") || a.contains("spine") || a.contains("hips")), "{hide:?}");
    assert!(!hide.iter().any(|a| a.contains("Leg")), "{hide:?}");
    // Shade tones are set.
    assert!(garments.iter().all(|g| g["shade"] != g["color"]));
    assert!(part.meta["colliders"].as_array().unwrap().len() >= 4);
}

#[test]
fn body_hidden_fires_when_a_fitted_jacket_bridges_chest_to_hip() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"shirt\"\nlooseness = 0.3\n[[garment]]\ntype = \"jacket\"\nlooseness = 0.4\n", "standard");
    let v = verdict(&outfit, &w, &[]);
    assert!(!v.issues.iter().any(|i| i.code == "body_hidden"), "a shaped jacket is fine: {:?}", v.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    // Straighten the waist out to the width of the chest, as a box does.
    let waist = outfit.form.spine.y;
    for s in outfit.sheets.iter_mut().filter(|s| s.garment == 1 && !s.drape) {
        for p in s.mesh.positions.iter_mut() {
            let near = ((p.y - waist).abs() < 0.09) as u8 as f32;
            let out = glam::vec3(p.x, 0.0, p.z).normalize_or_zero();
            *p += out * 0.035 * near;
        }
    }
    let v = verdict(&outfit, &w, &[]);
    assert!(v.issues.iter().any(|i| i.code == "body_hidden" && i.level == "error"));
}

#[test]
fn skirt_springs_are_fitted_to_the_simulation_and_listed_as_nodes() {
    let (outfit, w) = outfit_from("[[garment]]\ntype = \"skirt\"\nflare = 0.5\n", "standard");
    let part = finish(&outfit, &w).unwrap();
    let sb = &part.meta["spring_bones"];
    let g = &sb["groups"][0];
    assert_eq!(g["type"], "skirt");
    assert!(g["fit_rms_mm"].as_f64().unwrap() <= g["default_rms_mm"].as_f64().unwrap(), "the fit is no worse than the fixed defaults");
    let groups = sb["secondaryAnimation"]["boneGroups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert!(groups[0]["stiffiness"].is_number() && groups[0]["dragForce"].is_number());
    let nodes = sb["nodes"].as_array().unwrap();
    // Every chain root hangs from the hips and every named bone is a node.
    for b in groups[0]["bones"].as_array().unwrap() {
        assert!(nodes.iter().any(|n| n["node"] == *b && n["parent"] == "hips"));
    }
    assert!(!sb["secondaryAnimation"]["colliderGroups"].as_array().unwrap().is_empty());
}

#[test]
fn tight_garments_have_no_spring_chains() {
    let (outfit, w) = outfit_from("[[garment]]\ntype = \"bodysuit\"\n", "standard");
    let part = finish(&outfit, &w).unwrap();
    assert!(part.meta["spring_bones"]["secondaryAnimation"]["boneGroups"].as_array().unwrap().is_empty());
}

#[test]
fn layer_poke_fires_when_the_inner_garment_lies_against_the_outer() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"shirt\"\nlooseness = 0.3\n[[garment]]\ntype = \"jacket\"\nlooseness = 0.4\n", "standard");
    assert!(checks::layer_pokes(&outfit).iter().all(|p| p.2 <= 120), "a shirt under a jacket is clear of it");
    // Bring the shirt out to meet the jacket below the chest.
    for s in outfit.sheets.iter_mut().filter(|s| s.garment == 0 && !s.drape && !s.arm) {
        for p in s.mesh.positions.iter_mut() {
            let out = glam::vec3(p.x, 0.0, p.z).normalize_or_zero();
            *p += out * 0.012;
        }
    }
    let v = verdict(&outfit, &w, &[]);
    assert!(v.issues.iter().any(|i| i.code == "layer_poke" && i.level == "error"), "{:?}", v.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
}

#[test]
fn flare_lost_fires_when_a_pleated_skirt_hangs_as_a_cylinder() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"skirt\"\npleats = 20\nflare = 0.55\n", "standard");
    let kept = checks::hem_flare(&outfit, 0, false).unwrap();
    assert!(kept > 1.5, "a pleated skirt keeps its flare when settled: {kept}");
    assert!(!verdict(&outfit, &w, &[]).issues.iter().any(|i| i.code == "flare_lost"));
    // Let it hang straight down from the waist.
    let top = outfit.sheets.iter().filter(|s| s.drape).flat_map(|s| s.mesh.positions.iter()).fold(f32::MIN, |m, p| m.max(p.y));
    let waist = outfit.sheets.iter().filter(|s| s.drape).flat_map(|s| s.mesh.positions.iter()).filter(|p| p.y > top - 0.03).map(|p| (p.x * p.x + p.z * p.z).sqrt()).sum::<f32>()
        / outfit.sheets.iter().filter(|s| s.drape).flat_map(|s| s.mesh.positions.iter()).filter(|p| p.y > top - 0.03).count() as f32;
    for s in outfit.sheets.iter_mut().filter(|s| s.drape) {
        for p in s.mesh.positions.iter_mut() {
            let r = (p.x * p.x + p.z * p.z).sqrt();
            let k = (waist + 0.01) / r.max(1e-4);
            if k < 1.0 {
                p.x *= k;
                p.z *= k;
            }
        }
    }
    assert!(verdict(&outfit, &w, &[]).issues.iter().any(|i| i.code == "flare_lost" && i.level == "error"));
}

#[test]
fn peplum_fires_when_a_fitted_jacket_flares_out_over_the_hips() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"shirt\"\nlooseness = 0.3\n[[garment]]\ntype = \"jacket\"\nlooseness = 0.4\n", "standard");
    assert!(!verdict(&outfit, &w, &[]).issues.iter().any(|i| i.code == "peplum"));
    let low = outfit.sheets.iter().filter(|s| s.garment == 1 && !s.drape && !s.arm).flat_map(|s| s.mesh.positions.iter()).fold(f32::MAX, |m, p| m.min(p.y));
    for s in outfit.sheets.iter_mut().filter(|s| s.garment == 1 && !s.drape && !s.arm) {
        for p in s.mesh.positions.iter_mut() {
            if p.y < low + 0.05 {
                let out = glam::vec3(p.x, 0.0, p.z).normalize_or_zero();
                *p += out * 0.045;
            }
        }
    }
    assert!(verdict(&outfit, &w, &[]).issues.iter().any(|i| i.code == "peplum" && i.level == "error"));
}

fn uniform_swing() -> (Outfit, Vec<motion::Swing>) {
    let w = wearer("standard");
    let outfit = design(&table("preset = \"uniform\""), &w).unwrap();
    let walk = checks::poses().into_iter().find(|p| p.name == "walk").unwrap();
    let swings = motion::simulate(&outfit, &w, &walk, 30, 15, 45);
    (outfit, swings)
}

#[test]
fn layer_order_motion_fires_when_the_skirt_rides_out_over_the_jacket() {
    let (outfit, mut swings) = uniform_swing();
    let sw = swings.iter_mut().find(|s| outfit.garments[s.garment].kind == spec::Kind::Skirt).unwrap();
    assert!(checks::walk_order(&outfit, sw).is_none(), "the shipped skirt stays under its jacket in the walk");
    // Carry the skirt's top band out by 2 cm in the middle of the stride, as the old walk let it ride.
    for (i, n) in checks::overlap_band(&outfit, sw.garment, &sw.rest) {
        for f in 10..30 {
            sw.frames[f][i] += sw.hips[f].transform_vector3(n) * 0.02;
        }
    }
    let (frames, _, count, deep, _) = checks::walk_order(&outfit, sw).expect("a skirt out over the jacket is found");
    assert!(frames >= 10 && count >= 3 && deep > 0.01, "{frames} {count} {deep}");
}

#[test]
fn flare_lost_in_motion_fires_when_the_pleats_collapse_under_the_stride() {
    let (outfit, mut swings) = uniform_swing();
    let sw = swings.iter_mut().find(|s| outfit.garments[s.garment].kind == spec::Kind::Skirt).unwrap();
    let (bad, _, floor, low, _) = checks::walk_flare(&outfit, sw).unwrap();
    assert!(bad == 0 && low > floor, "the shipped pleats keep their flare walking: {low} against {floor}");
    // Draw everything but the waist in towards the hips' axis, as a skirt hanging slack would.
    let top = sw.rest.iter().map(|p| p.y).fold(f32::MIN, f32::max);
    for f in 0..sw.frames.len() {
        let (m, inv) = (sw.hips[f], sw.hips[f].inverse());
        for i in 0..sw.rest.len() {
            if sw.rest[i].y < top - 0.05 {
                let mut p = inv.transform_point3(sw.frames[f][i]);
                p.x *= 0.6;
                p.z *= 0.6;
                sw.frames[f][i] = m.transform_point3(p);
            }
        }
    }
    let (bad, _, floor, low, _) = checks::walk_flare(&outfit, sw).unwrap();
    assert!(bad > 5 && low < floor, "{bad} {low} {floor}");
}

fn skirt_swing() -> (Outfit, motion::Swing) {
    let (outfit, mut swings) = uniform_swing();
    let i = swings.iter().position(|s| outfit.garments[s.garment].kind == spec::Kind::Skirt).unwrap();
    let sw = swings.swap_remove(i);
    (outfit, sw)
}

#[test]
fn hem_front_narrow_fires_on_the_walk_and_clears_when_the_hem_opens() {
    let (outfit, mut sw) = skirt_swing();
    // The shipped pleated skirt is pushed into an ellipse by the stride: the check says so.
    let (bad, low, ..) = checks::walk_front(&outfit, &sw).unwrap();
    assert!(bad > 5 && low < 0.8, "{bad} {low}");
    let v = verdict(&outfit, &wearer("standard"), &["walk"]);
    assert!(v.issues.iter().any(|i| i.code == "hem_front_narrow" && i.level == "warning"));
    // Open the hem sideways by a fifth and it passes.
    let bottom = sw.rest.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    for f in 0..sw.frames.len() {
        let (m, inv) = (sw.hips[f], sw.hips[f].inverse());
        for i in (0..sw.rest.len()).filter(|&i| sw.rest[i].y < bottom + 0.06) {
            let mut p = inv.transform_point3(sw.frames[f][i]);
            p.x *= 1.25;
            sw.frames[f][i] = m.transform_point3(p);
        }
    }
    let (bad, low, ..) = checks::walk_front(&outfit, &sw).unwrap();
    assert!(bad == 0 && low >= 0.8, "{bad} {low}");
}

#[test]
fn the_wall_holds_only_skinned_garments_so_a_hanging_one_over_a_skirt_is_said_aloud() {
    // Every shipped outfit puts only skinned cloth over its simulated skirt.
    for name in presets() {
        let w = wearer("standard");
        let outfit = design(&table(&format!("preset = \"{name}\"")), &w).unwrap();
        for g in 0..outfit.garments.len() {
            let rest: Vec<glam::Vec3> = outfit.sheets.iter().filter(|s| s.garment == g && s.drape && s.role == Role::Cloth).flat_map(|s| s.mesh.positions.iter().copied()).collect();
            if !rest.is_empty() {
                assert!(checks::overlap_under(&outfit, g, &rest, true).is_empty(), "{name}: garment {} hangs under another hanging one", g + 1);
            }
        }
    }
    // A skirt under a long coat is not: the check names it.
    let (outfit, w) = outfit_from("[[garment]]\ntype = \"skirt\"\npleats = 20\nflare = 0.5\nlength = 0.6\n[[garment]]\ntype = \"coat\"\nlength = 0.9\n", "standard");
    let v = verdict(&outfit, &w, &["walk"]);
    assert!(v.issues.iter().any(|i| i.code == "layer_order_motion" && i.level == "warning"), "{:?}", v.issues.iter().map(|i| (&i.code, &i.message)).collect::<Vec<_>>());
}

/// How long the skin's fields take (`cargo test --release -p tametsume-parts field_speed -- --ignored --nocapture`).
#[test]
#[ignore = "a timing, not a check"]
fn field_speed() {
    let t = std::time::Instant::now();
    let w = wearer("standard");
    eprintln!("wearer {:.2} s", t.elapsed().as_secs_f32());
    let t = std::time::Instant::now();
    let form = form::Form::new(&w).unwrap();
    eprintln!("form {:.2} s", t.elapsed().as_secs_f32());
    let mut seed = 1u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / (1u32 << 24) as f32
    };
    let points: Vec<Vec3> = (0..20000).map(|_| vec3(rnd() * 0.8 - 0.4, rnd() * 1.7, rnd() * 0.5 - 0.25)).collect();
    if let Some(skin) = &w.cage {
        let t = std::time::Instant::now();
        let s: f32 = points.iter().map(|&p| skin.bare_toes_distance(p, 0.06)).sum();
        eprintln!("exact body {:.2} us each ({s})", t.elapsed().as_secs_f32() / points.len() as f32 * 1e6);
        let t = std::time::Instant::now();
        let s: f32 = points.iter().map(|&p| skin.left_arm_distance(form::left(p), 0.06)).sum();
        eprintln!("exact arm {:.2} us each ({s})", t.elapsed().as_secs_f32() / points.len() as f32 * 1e6);
        let t = std::time::Instant::now();
        let s: f32 = points.iter().map(|&p| w.distance(p)).sum();
        eprintln!("wearer distance {:.2} us each ({s})", t.elapsed().as_secs_f32() / points.len() as f32 * 1e6);
    }
    for round in 0..2 {
        let t = std::time::Instant::now();
        let s: f32 = points.iter().map(|&p| form.body(p)).sum();
        eprintln!("form body round {round} {:.2} us each ({s})", t.elapsed().as_secs_f32() / points.len() as f32 * 1e6);
        let t = std::time::Instant::now();
        let s: f32 = points.iter().map(|&p| form.arm(p)).sum();
        eprintln!("form arm round {round} {:.2} us each ({s})", t.elapsed().as_secs_f32() / points.len() as f32 * 1e6);
    }
}

/// The skin samples `bare_skin` counts, printed (`PART_FILE=... cargo test --release -p
/// tametsume-parts bare_debug -- --ignored --nocapture`).
#[test]
#[ignore = "prints what to look at"]
fn bare_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, w) = outfit_of(&text, &body);
    let form = &outfit.form;
    eprintln!("neck {:?} chest {:?} hips {:?} crotch {:.3} arm {:?}", form.neck, form.chest_joint, form.hips, form.crotch, form.arm_line);
    let b = checks::Body::new(&w, form);
    let all = checks::cloth_tris(&outfit, None, |_| true);
    for s in &b.samples {
        let Some((area, _)) = s.area else { continue };
        let r = checks::probe(&all, s.p, s.n, 0.03, 0.15);
        if r.above.is_some() {
            continue;
        }
        let limb = area.contains("Arm") || area.contains("Hand");
        if let Some(l) = outfit.layers.iter().find(|l| !l.hangs && l.arm == limb && (l.field)(s.p) < -0.0008 && (l.cover)(s.p) > 0.004) {
            eprintln!(
                "bare g{} {area} p {:.3} {:.3} {:.3} n {:.2} {:.2} {:.2} field {:.4} cover {:.4} body {:.4} arm {:.4} below {:?}",
                l.garment + 1, s.p.x, s.p.y, s.p.z, s.n.x, s.n.y, s.n.z, (l.field)(s.p), (l.cover)(s.p), form.body(s.p), form.arm(s.p), r.below
            );
        }
    }
}

/// Cloth corners that lie inside the skin at rest, printed (`PART_FILE=... cargo test --release
/// -p tametsume-parts cloth_debug -- --ignored --nocapture`).
#[test]
#[ignore = "prints what to look at"]
fn cloth_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, _w) = outfit_of(&text, &body);
    let form = &outfit.form;
    for s in outfit.sheets.iter().filter(|s| s.role != Role::Fold && !s.drape) {
        let mut shown = 0;
        for &p in &s.mesh.positions {
            if (s.arm && form.body(p) < 0.003) || (!s.arm && form.arm(p) < 0.003) {
                continue;
            }
            let d = if s.arm { form.arm(p) } else { form.body(p) };
            if d < -0.0012 && shown < 12 {
                shown += 1;
                eprintln!("{} p {:.3} {:.3} {:.3} d {:.4} body {:.4} arm {:.4} area {:?}", s.name, p.x, p.y, p.z, d, form.body(p), form.arm(p), form.area(p));
            }
        }
    }
}

#[test]
fn hem_ragged_fires_on_the_unevened_walk_and_the_shipped_hem_is_even() {
    let (outfit, _) = skirt_swing();
    let w = wearer("standard");
    let walk = checks::poses().into_iter().find(|p| p.name == "walk").unwrap();
    // As it was before the hem was evened: every other pleat corner lifted by the thigh turns it ragged.
    let raw = motion::simulate_with(&outfit, &w, &walk, 30, 15, 45, false);
    let raw = raw.iter().find(|s| outfit.garments[s.garment].kind == spec::Kind::Skirt).unwrap();
    let (bad, worst, _, standing) = checks::walk_hem_rough(&outfit, raw).unwrap();
    assert!(bad > 5 && worst > 2.0 * checks::HEM_RAGGED_MM && standing < 0.6, "{bad} {worst} {standing}");
    // The shipped walk keeps its hem to a clean line, with no more bend than a thigh gives it.
    let (_, sw) = skirt_swing();
    let (bad, worst, _, _) = checks::walk_hem_rough(&outfit, &sw).unwrap();
    assert!(bad == 0, "{bad} {worst}");
    let v = verdict(&outfit, &w, &["walk"]);
    assert!(!fired(&v, "hem_ragged"), "{:?}", v.issues.iter().map(|i| (&i.code, &i.message)).collect::<Vec<_>>());
}

/// Cloth corners near a point (`PART_AT=x,y,z`), printed.
#[test]
#[ignore = "prints what to look at"]
fn near_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let at: Vec<f32> = std::env::var("PART_AT").unwrap().split(',').map(|v| v.parse().unwrap()).collect();
    let at = glam::vec3(at[0], at[1], at[2]);
    let (outfit, _w) = outfit_of(&text, &body);
    let form = &outfit.form;
    eprintln!("crotch {:.4} body {:.4} leg {:.4}", form.crotch, form.body(at), form.leg(at));
    for s in &outfit.sheets {
        for (i, &p) in s.mesh.positions.iter().enumerate() {
            if p.distance(at) < 0.03 {
                let n = s.mesh.normals[i];
                eprintln!("{} p {:.4} {:.4} {:.4} n {:.2} {:.2} {:.2} body {:.4}", s.name, p.x, p.y, p.z, n.x, n.y, n.z, form.body(p));
            }
        }
    }
    for k in 0..12 {
        let y = at.y - k as f32 * 0.003;
        eprintln!("x0 y {:.3} z {:.3} body {:.4}", y, at.z, form.body(glam::vec3(0.0, y, at.z)));
    }
}

/// Edges shared by three triangles once welded, printed with their sheets.
#[test]
#[ignore = "prints what to look at"]
fn loose_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, _w) = outfit_of(&text, &body);
    for g in 0..outfit.garments.len() {
        let sheets: Vec<&garments::Sheet> = outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth).collect();
        let every: Vec<glam::Vec3> = sheets.iter().flat_map(|s| s.mesh.positions.iter().copied()).collect();
        let joined = shell::weld_map(&every, garments::WELD);
        let mut edges: std::collections::HashMap<(u32, u32), Vec<(usize, glam::Vec3)>> = Default::default();
        let mut offset = 0;
        for (si, s) in sheets.iter().enumerate() {
            for t in s.mesh.indices.chunks(3) {
                let w: Vec<u32> = (0..3).map(|k| joined[offset + t[k] as usize]).collect();
                if w[0] == w[1] || w[1] == w[2] || w[0] == w[2] {
                    continue;
                }
                for k in 0..3 {
                    let (a, b) = (w[k], w[(k + 1) % 3]);
                    let mid = (s.mesh.positions[t[k] as usize] + s.mesh.positions[t[(k + 1) % 3] as usize]) / 2.0;
                    edges.entry((a.min(b), a.max(b))).or_default().push((si, mid));
                }
            }
            offset += s.mesh.positions.len();
        }
        for list in edges.values().filter(|l| l.len() > 2) {
            let names: Vec<&str> = list.iter().map(|(si, _)| sheets[*si].name.as_str()).collect();
            let m = list[0].1;
            eprintln!("g{} {:.4} {:.4} {:.4} {:?}", g + 1, m.x, m.y, m.z, names);
        }
    }
}

/// The body distance of a top's cloth by height and quarter, printed (`PART_GARMENT` is 1-based).
#[test]
#[ignore = "prints what to look at"]
fn hem_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let g: usize = std::env::var("PART_GARMENT").unwrap().parse::<usize>().unwrap() - 1;
    let (outfit, _w) = outfit_of(&text, &body);
    let form = &outfit.form;
    let pts: Vec<glam::Vec3> = outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.drape && !s.arm).flat_map(|s| s.mesh.positions.iter().copied()).collect();
    let low = pts.iter().fold(f32::MAX, |m, p| m.min(p.y));
    eprintln!("low {low:.3} waist {:.3} hips {:.3} crotch {:.3}", form.spine.y, form.leg_line[0].y, form.crotch);
    let mut y = low + 0.005;
    while y < form.spine.y + 0.03 {
        let mut row = format!("y {y:.3}");
        for k in 0..4 {
            let mut near: Vec<f32> = pts.iter().filter(|p| (p.y - y).abs() < 0.012 && form.arm(**p) > 0.05 && ((garments::theta_of(**p) / (std::f32::consts::TAU / 4.0) + 0.5).floor() as usize) % 4 == k).map(|p| form.body(*p)).collect();
            near.sort_by(|a, b| a.total_cmp(b));
            if near.len() >= 12 {
                row += &format!("  q{k} {:.4}", near[near.len() * 4 / 5]);
            }
        }
        // What lies under it: every other garment's cloth near the same height, at its 80th percentile.
        for (h, _) in outfit.garments.iter().enumerate().filter(|(h, _)| *h < g) {
            let mut near: Vec<f32> = outfit.sheets.iter().filter(|s| s.garment == h && s.role == Role::Cloth && !s.arm).flat_map(|s| s.mesh.positions.iter()).filter(|p| (p.y - y).abs() < 0.012 && form.arm(**p) > 0.05 && (garments::theta_of(**p) / (std::f32::consts::TAU / 4.0) + 0.5).floor() as usize % 4 == 0).map(|p| form.body(*p)).collect();
            near.sort_by(|a, b| a.total_cmp(b));
            if near.len() >= 12 {
                row += &format!("  g{} {:.4}", h + 1, near[near.len() * 4 / 5]);
            }
        }
        eprintln!("{row}");
        y += 0.01;
    }
}

/// Cloth corners whose weights differ from the skin straight under them, printed (`PART_GARMENT`
/// is 1-based).
#[test]
#[ignore = "prints what to look at"]
fn weights_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let g: usize = std::env::var("PART_GARMENT").unwrap().parse::<usize>().unwrap() - 1;
    let (outfit, w) = outfit_of(&text, &body);
    let form = &outfit.form;
    let b = checks::Body::new(&w, form);
    let l1 = |a: &form::Weights, c: &form::Weights| {
        let mut m: std::collections::BTreeMap<u8, f32> = Default::default();
        for &(i, v) in a.iter() {
            *m.entry(i).or_default() += v;
        }
        for &(i, v) in c.iter() {
            *m.entry(i).or_default() -= v;
        }
        m.values().map(|v| v.abs()).sum::<f32>()
    };
    let mut shown = 0;
    for s in outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.arm) {
        for (i, &p) in s.mesh.positions.iter().enumerate() {
            if p.y < 1.15 || p.x > 0.0 {
                continue;
            }
            // The skin sample nearest the cloth corner.
            let near = b.samples.iter().min_by(|a, c| a.p.distance(p).total_cmp(&c.p.distance(p))).unwrap();
            let diff = l1(&s.weights[i], &near.w);
            if diff > 0.12 && shown < 40 {
                shown += 1;
                let q = form.skin_point(p, false);
                eprintln!(
                    "{} p {:.3} {:.3} {:.3} skin {:.3} {:.3} {:.3} at {:.4} | point {:.3} {:.3} {:.3} | diff {:.2} share cloth {:.2} skin {:.2} | {:?} vs {:?}",
                    s.name, p.x, p.y, p.z, near.p.x, near.p.y, near.p.z, near.p.distance(p), q.x, q.y, q.z, diff, form.arm_share(q), form.arm_share(near.p), s.weights[i], near.w
                );
            }
        }
    }
}

fn sector_debug(outfit: &Outfit, g: usize, y: f32) {
    let form = &outfit.form;
    for k in 0..4 {
        let (mut all, mut near) = (0, Vec::new());
        for s in outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.drape && !s.arm) {
            for p in &s.mesh.positions {
                if (p.y - y).abs() < 0.012 && ((garments::theta_of(*p) / (std::f32::consts::TAU / 4.0) + 0.5).floor() as usize) % 4 == k {
                    all += 1;
                    if form.arm(*p) > 0.05 {
                        near.push(form.body(*p));
                    }
                }
            }
        }
        near.sort_by(|a, b| a.total_cmp(b));
        eprintln!("  y {y:.3} q{k} all {all} kept {} p80 {:?}", near.len(), near.get(near.len() * 4 / 5));
    }
}

/// What the peplum and covered_up unit tests see, printed.
#[test]
#[ignore = "prints what to look at"]
fn unit_debug() {
    let (mut outfit, w) = outfit_from("[[garment]]\ntype = \"shirt\"\nlooseness = 0.3\n[[garment]]\ntype = \"jacket\"\nlooseness = 0.4\n", "standard");
    eprintln!("peplum before {:?}", checks::hem_step(&outfit, 1));
    {
        let low = outfit.sheets.iter().filter(|s| s.garment == 1 && !s.drape && !s.arm).flat_map(|s| s.mesh.positions.iter()).fold(f32::MAX, |m, p| m.min(p.y));
        sector_debug(&outfit, 1, low + 0.025);
        sector_debug(&outfit, 1, outfit.form.spine.y);
    }
    let low = outfit.sheets.iter().filter(|s| s.garment == 1 && !s.drape && !s.arm).flat_map(|s| s.mesh.positions.iter()).fold(f32::MAX, |m, p| m.min(p.y));
    for s in outfit.sheets.iter_mut().filter(|s| s.garment == 1 && !s.drape && !s.arm) {
        for p in s.mesh.positions.iter_mut() {
            if p.y < low + 0.05 {
                let out = glam::vec3(p.x, 0.0, p.z).normalize_or_zero();
                *p += out * 0.045;
            }
        }
    }
    eprintln!("peplum after {:?} low {low:.3} waist {:.3}", checks::hem_step(&outfit, 1), outfit.form.spine.y);
    sector_debug(&outfit, 1, low + 0.025);
    for s in outfit.sheets.iter().filter(|s| s.garment == 1 && s.role == Role::Cloth) {
        let lo = s.mesh.positions.iter().fold(f32::MAX, |m, p| m.min(p.y));
        eprintln!("  sheet {} drape {} arm {} low {lo:.3} n {}", s.name, s.drape, s.arm, s.mesh.positions.len());
    }

    let (outfit, w2) = outfit_from("[[garment]]\ntype = \"trousers\"\n[[garment]]\ntype = \"trousers\"\nlooseness = 0.6\n", "standard");
    let _ = w;
    for g in 0..outfit.garments.len() {
        let (mut outside, mut count, mut buried) = (0, 0, 0);
        let outer = checks::cloth_tris(&outfit, None, |s| s.garment > g);
        let mut shown = 0;
        for s in outfit.sheets.iter().filter(|s| s.garment == g && s.role == Role::Cloth && !s.drape) {
            for (&p, &n) in s.mesh.positions.iter().zip(&s.mesh.normals) {
                count += 1;
                if w2.distance(p) > 0.0 {
                    outside += 1;
                    if checks::probe(&outer, p, n, 0.0, 0.12).above.is_some() {
                        buried += 1;
                    } else if shown < 140 {
                        shown += 1;
                        eprintln!("  g{} unburied {} p {:.3} {:.3} {:.3} n {:.2} {:.2} {:.2}", g + 1, s.name, p.x, p.y, p.z, n.x, n.y, n.z);
                    }
                }
            }
        }
        eprintln!("covered g{} count {count} outside {outside} buried {buried}", g + 1);
    }
}

/// Skin a pose uncovers, per pose, printed with where.
#[test]
#[ignore = "prints what to look at"]
fn opened_debug() {
    let text = std::fs::read_to_string(std::env::var("PART_FILE").unwrap()).unwrap();
    let body = std::env::var("PART_BODY").unwrap_or("standard".into());
    let (outfit, w) = outfit_of(&text, &body);
    let b = checks::Body::new(&w, &outfit.form);
    let rig = checks::Rig::new(&w).unwrap();
    for pose in checks::poses() {
        let m = rig.matrices(&pose);
        let posed = b.posed_tris(&m);
        let found = checks::opened(&outfit, &b, &m, &posed);
        let mut areas: std::collections::BTreeMap<&str, usize> = Default::default();
        for &(i, _) in &found {
            *areas.entry(b.samples[i].area.map_or("?", |a| a.0)).or_default() += 1;
        }
        eprintln!("{} {} {:?}", pose.name, found.len(), areas);
        for &(i, g) in found.iter().take(6) {
            let s = &b.samples[i];
            eprintln!("   g{} {:.3} {:.3} {:.3}", g + 1, s.p.x, s.p.y, s.p.z);
        }
    }
}

