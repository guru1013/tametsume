use super::*;
use glam::{Vec3, vec3};

pub fn build_text(text: &str, wearer: &str) -> Result<Part, String> {
    let file: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    let spec = file.get("accessory").and_then(|v| v.as_table()).cloned().unwrap_or_default();
    let mut part = build(&spec, &Wearer::new(wearer)?)?;
    crate::output::check(&mut part);
    Ok(part)
}

/// Close views with the body, for looking at.
pub fn closeups(part: &Part, wearer: &Wearer, shots: &[(Vec3, f32, f32)], size: usize) -> tametsume_character::mesh::Image {
    use tametsume_character::mesh::{Image, Material, Mesh, Model, Part as Surface, Primitive};
    use tametsume_character::render::{Renderer, View};
    const SCALE: f32 = 2.5;
    let turn = |v: Vec3| glam::vec3(-v.x, v.y, -v.z);
    let mut model = Model { primitives: Vec::new(), expressions: Vec::new(), materials: Vec::new(), textures: Vec::new(), toony: 0.95, shift: -0.05, scale: 1.0 / SCALE };
    let mut add = |color: [u8; 3], mesh: Mesh| {
        let at = model.textures.len();
        model.textures.push(("lit", Image::new(4, 4, color)));
        model.textures.push(("shade", Image::new(4, 4, color.map(|v| (v as f32 * 0.68) as u8))));
        model.materials.push(Material { name: "part", lit: at, shade: at + 1, outline_color: color.map(|v| v / 4), outline_width: 0.004, double_sided: true, outline_mask: None, surface: Default::default() });
        model.primitives.push(Primitive { part: Surface::Outfit, group: "part", mesh, material: model.materials.len() - 1 });
    };
    let mut mesh = Mesh::default();
    for (positions, normals) in wearer.faces() {
        for k in 0..3 {
            let v = mesh.push(turn(positions[k]) * SCALE, glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(normals[k]);
            mesh.indices.push(v);
        }
    }
    add([214, 204, 196], mesh);
    for p in &part.pieces {
        let mut mesh = Mesh::default();
        for (&at, &n) in p.positions.iter().zip(&p.normals) {
            let v = mesh.push(turn(at) * SCALE, glam::Vec2::ZERO, 1.0);
            mesh.normals[v as usize] = turn(n);
        }
        mesh.indices = p.indices.clone();
        add(p.color, mesh);
    }
    let renderer = Renderer::new(&model);
    let mut sheet = Image::new(shots.len() * size, size, [196, 199, 210]);
    for (n, &(at, span, yaw)) in shots.iter().enumerate() {
        let view = View { target: turn(at) * SCALE, half: span * SCALE / 2.0, light: (-55.0, 25.0), ..View::face(yaw, size, size) };
        sheet.blit(&renderer.picture(&view), n * size, 0);
    }
    sheet
}

#[test]
#[ignore = "writes pictures to look at"]
fn pictures() {
    let dir = std::env::var("PART_DIR").unwrap();
    let preset = std::env::var("PRESET").unwrap_or("scholar".into());
    let body = std::env::var("BODY").unwrap_or("standard".into());
    let wearer = Wearer::new(&body).unwrap();
    let text = std::env::var("TEXT").unwrap_or(format!("[accessory]\npreset = \"{preset}\""));
    let part = build_text(&text, &body).unwrap();
    for i in &part.issues {
        println!("  {} {}: {}", i.level, i.code, i.message);
    }
    let h = wearer.height();
    let head = wearer.preset.height / wearer.preset.heads;
    let face = glam::vec3(0.0, h - head * 0.5, 0.0);
    let chest = glam::vec3(0.0, h - head * 1.9, 0.0);
    let waist = glam::vec3(0.0, h * 0.55, 0.0);
    let heads = closeups(&part, &wearer, &[(face, head * 1.7, 0.0), (face, head * 1.7, 35.0), (face, head * 1.7, 90.0), (face, head * 1.7, 180.0)], 360);
    std::fs::write(format!("{dir}/{preset}_head.png"), heads.png().unwrap()).unwrap();
    let torso = closeups(&part, &wearer, &[(chest, 0.7, 0.0), (chest, 0.7, 40.0), (chest, 0.7, 90.0), (chest, 0.7, 180.0)], 360);
    std::fs::write(format!("{dir}/{preset}_torso.png"), torso.png().unwrap()).unwrap();
    // The same camera at the size a game draws the character (56 px tall), blown up 4 times.
    let tile = 64;
    let mut game = tametsume_character::mesh::Image::new(tile * 4 * 5, tile * 4, [196, 199, 210]);
    for (n, yaw) in [0.0, 40.0, 90.0, 180.0, 215.0].into_iter().enumerate() {
        let small = closeups(&part, &wearer, &[(glam::vec3(0.0, h * 0.5, 0.0), h * tile as f32 / 56.0, yaw)], tile);
        for y in 0..tile * 4 {
            for x in 0..tile * 4 {
                game.put(n * tile * 4 + x, y, small.get(x / 4, y / 4));
            }
        }
    }
    std::fs::write(format!("{dir}/{preset}_game.png"), game.png().unwrap()).unwrap();
    let shoulder = glam::vec3(0.12 * h / 1.6, h - head * 1.65, 0.0);
    let near = closeups(&part, &wearer, &[(shoulder, 0.34, 0.0), (shoulder, 0.34, 40.0), (shoulder, 0.34, 90.0), (shoulder, 0.34, 180.0)], 360);
    std::fs::write(format!("{dir}/{preset}_shoulder.png"), near.png().unwrap()).unwrap();
    let low = closeups(&part, &wearer, &[(waist, 0.8, 0.0), (waist, 0.8, 50.0), (waist, 0.8, 90.0), (waist, 0.8, 180.0)], 360);
    std::fs::write(format!("{dir}/{preset}_waist.png"), low.png().unwrap()).unwrap();
}


// ---- Helpers -----------------------------------------------------------------------------------

fn codes(part: &Part) -> Vec<&'static str> {
    part.issues.iter().map(|i| i.code).collect()
}

fn items(body: &str, header: &str, list: &str) -> Part {
    build_text(&format!("[accessory]\n{header}\n{list}"), body).unwrap_or_else(|e| panic!("{e}"))
}

fn one(item: &str) -> Part {
    items("standard", "", &format!("[[accessory.item]]\n{item}"))
}

fn refused(text: &str) -> String {
    match build_text(text, "standard") {
        Ok(_) => panic!("accepted: {text}"),
        Err(e) => e,
    }
}

fn tris(part: &Part) -> usize {
    part.pieces.iter().map(|p| p.indices.len() / 3).sum()
}

// ---- The file ----------------------------------------------------------------------------------

#[test]
fn a_file_with_a_mistake_says_what_is_allowed() {
    let item = |s: &str| format!("[accessory]\n[[accessory.item]]\n{s}");
    assert!(refused("[accessory]\nbogus = 1").contains("unknown key `bogus`"));
    assert!(refused("[accessory]").contains("no items"));
    assert!(refused("[accessory]\npreset = \"nope\"").contains("one of scholar"));
    assert!(refused(&item("size = 1")).contains("give `type`"));
    assert!(refused(&item("type = \"hat\"")).contains("one of glasses"));
    assert!(refused(&item("type = \"glasses\"\ncolour = \"#fff\"")).contains("`colour` is not allowed on a glasses"));
    assert!(refused(&item("type = \"glasses\"\nlength = 2")).contains("not allowed"));
    assert!(refused(&item("type = \"choker\"\npouches = 2")).contains("not allowed"));
    assert!(refused(&item("type = \"glasses\"\nanchor = \"waist\"")).contains("goes on eyes"));
    assert!(refused(&item("type = \"glasses\"\nside = \"left\"")).contains("use middle"));
    assert!(refused(&item("type = \"horns\"\nside = \"middle\"")).contains("use both, left, right"));
    assert!(refused(&item("type = \"scarf\"\nstyle = \"cape\"")).contains("front, back"));
    assert!(refused(&item("type = \"glasses\"\nsize = 3")).contains("0.5..2"));
    assert!(refused(&item("type = \"glasses\"\noffset = [0, 500, 0]")).contains("-150..150"));
    assert!(refused(&item("type = \"glasses\"\noffset = [0, 0]")).contains("[out, up, forward]"));
    assert!(refused(&item("type = \"glasses\"\ncolor = \"red\"")).contains("not a colour"));
    assert!(refused(&item("type = \"belt\"\npouches = 9")).contains("0..4"));
    assert!(refused(&item("type = \"glasses\"\nname = \"a b\"")).contains("letters, digits"));
    assert!(refused(&format!("{}\n[[accessory.item]]\ntype = \"glasses\"", item("type = \"glasses\""))).contains("two items are named"));
    assert!(refused("[accessory]\nhair = 90\n[[accessory.item]]\ntype = \"glasses\"").contains("0..60"));
}

#[test]
fn an_item_of_the_same_name_changes_a_presets_item_and_remove_drops_it() {
    let base = items("standard", "preset = \"knight\"", "");
    let changed = items("standard", "preset = \"knight\"", "[[accessory.item]]\ntype = \"belt\"\npouches = 0\n[[accessory.item]]\ntype = \"cape_clasp\"\nremove = true");
    let has = |p: &Part, n: &str| p.pieces.iter().any(|x| x.name.starts_with(n));
    assert!(has(&base, "belt_pouch0") && has(&base, "cape_clasp_clasp"));
    assert!(has(&changed, "belt_band") && !has(&changed, "belt_pouch0") && !has(&changed, "cape_clasp"));
}

#[test]
fn every_part_of_the_guide_is_written_down() {
    for kind in KINDS {
        assert!(GUIDE.contains(kind.name), "{}", kind.name);
        for a in kind.anchors {
            assert!(anchor::ANCHORS.iter().any(|x| x.0 == *a), "{a}");
        }
    }
    for (name, _) in anchor::ANCHORS {
        assert!(GUIDE.contains(name), "{name}");
    }
    for name in preset_names() {
        assert!(GUIDE.contains(&name), "{name}");
    }
    for code in ["buried", "floating", "detached", "clash", "covers_face", "patch_off", "pose_clip", "dangle_clip", "pose_clash", "too_small", "over_budget"] {
        assert!(GUIDE.contains(code), "{code}");
    }
    assert_eq!(KINDS.len(), 13);
    assert!(crate::guide().contains("anchors"));
}

// ---- Anchors follow the body -------------------------------------------------------------------

#[test]
fn anchors_lie_on_the_surface_of_every_body() {
    for (name, _) in tametsume_character::figure::presets() {
        let name = name.clone();
        let wearer = Wearer::new(&name).unwrap();
        let body = anchor::Body::new(&wearer, 0.0);
        for (anchor_name, _) in anchor::ANCHORS {
            for side in [-1.0, 1.0] {
                let Some(spot) = body.spot(anchor_name, side) else { continue };
                if anchor_name == "eyes" || anchor_name == "ear" || anchor_name == "collar" || anchor_name == "chest" || anchor_name == "back" || anchor_name == "shoulder" || anchor_name.starts_with("head") || anchor_name == "forehead" {
                    assert!(body.skin(spot.at).abs() < 0.004, "{name} {anchor_name} is {:.1} mm off the skin", body.skin(spot.at) * 1000.0);
                    assert!(spot.out.is_finite() && (spot.out.length() - 1.0).abs() < 1e-3);
                }
            }
        }
        let top = body.spot("head_top", 0.0).unwrap();
        assert!((top.at.y - wearer.height()).abs() < 0.01, "{name}: crown at {} for {}", top.at.y, wearer.height());
        for ring in ["neck", "neck_base", "waist", "hips", "wrist", "upper_arm", "thigh"] {
            let r = body.ring(ring, -1.0).unwrap();
            let (at, out) = body.around(&r, 0.0, 0.0);
            assert!(at.is_finite() && out.is_finite(), "{name} {ring}");
            assert!(at.distance(r.centre) > 0.01 && at.distance(r.centre) < 0.3, "{name} {ring}: radius {}", at.distance(r.centre));
        }
    }
}

#[test]
fn rings_and_shoulders_widen_with_the_body() {
    let width = |body: &str, kind: &str, anchor: &str| {
        let part = items(body, "", &format!("[[accessory.item]]\ntype = \"{kind}\"\nanchor = \"{anchor}\"\n{}", if kind == "belt" { "pouches = 0" } else { "" }));
        let band = part.pieces.iter().find(|p| p.name.ends_with("band")).unwrap();
        let (lo, hi) = band.positions.iter().fold((9.0f32, -9.0f32), |(l, h), v| (l.min(v.x), h.max(v.x)));
        hi - lo
    };
    assert!(width("soft", "belt", "waist") > width("slender", "belt", "waist") + 0.04);
    assert!(width("muscular_male", "choker", "neck") > width("slender", "choker", "neck") + 0.01);
    let shoulder = |body: &str| {
        let wearer = Wearer::new(body).unwrap();
        anchor::Body::new(&wearer, 0.0).spot("shoulder", 1.0).unwrap().at.x
    };
    assert!(shoulder("muscular_male") > shoulder("slender") + 0.03);
}

#[test]
fn the_hair_lifts_head_anchors_and_the_item_still_touches_the_skin() {
    let part = |hair: f32| items("standard", &format!("hair = {hair}"), "[[accessory.item]]\ntype = \"ribbon\"\nanchor = \"head_top\"\nside = \"middle\"");
    let knot_y = |p: &Part| {
        let x = p.pieces.iter().find(|x| x.name.ends_with("knot")).unwrap();
        x.positions.iter().map(|v| v.y).sum::<f32>() / x.positions.len() as f32
    };
    let (bald, thick) = (part(0.0), part(40.0));
    assert!((knot_y(&thick) - knot_y(&bald) - 0.04).abs() < 0.004, "{} {}", knot_y(&thick), knot_y(&bald));
    for p in [&bald, &thick] {
        assert!(!codes(p).contains(&"floating") && !codes(p).contains(&"detached"), "{:?}", p.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
        let clip = p.pieces.iter().find(|x| x.name.ends_with("clip")).unwrap();
        let low = clip.positions.iter().map(|v| v.y).fold(9.0, f32::min);
        assert!(low < 1.62 + 0.004, "clip ends at {low}, the skull top is {}", 1.62);
    }
    assert_eq!(items("standard", "hair = 25", "[[accessory.item]]\ntype = \"ribbon\"\nanchor = \"head_top\"\nside = \"middle\"").meta["hair_lift_mm"], 25.0);
}

#[test]
fn pairs_are_mirrors_of_each_other() {
    let part = one("type = \"horns\"\nstyle = \"ram\"\nside = \"both\"");
    let (l, r) = (part.pieces.iter().find(|p| p.name == "horns_left_horn").unwrap(), part.pieces.iter().find(|p| p.name == "horns_right_horn").unwrap());
    let extent = |p: &crate::Piece| p.positions.iter().fold((Vec3::MAX, Vec3::MIN, Vec3::ZERO), |(l, h, c), v| (l.min(*v), h.max(*v), c + *v / p.positions.len() as f32));
    let ((ll, lh, lc), (rl, rh, rc)) = (extent(l), extent(r));
    assert!((lc.x + rc.x).abs() < 1e-3 && (lc.y - rc.y).abs() < 1e-3 && (lc.z - rc.z).abs() < 1e-3);
    assert!((ll.x + rh.x).abs() < 1e-3 && (lh.x + rl.x).abs() < 1e-3 && (ll.y - rl.y).abs() < 1e-3 && (lh.z - rh.z).abs() < 1e-3);
    let part = one("type = \"earrings\"\nside = \"left\"");
    assert!(part.pieces.iter().all(|p| p.positions.iter().all(|v| v.x < 0.0)), "left is -X");
    assert!(part.pieces.iter().all(|p| p.name.starts_with("earrings_")));
}

// ---- What is written -----------------------------------------------------------------------------

#[test]
fn hanging_parts_are_springs_and_rigid_ones_are_not() {
    let part = items("standard", "", "[[accessory.item]]\ntype = \"glasses\"\n[[accessory.item]]\ntype = \"ribbon\"\n[[accessory.item]]\ntype = \"earrings\"\nside = \"left\"\n[[accessory.item]]\ntype = \"belt\"\n[[accessory.item]]\ntype = \"scarf\"");
    let springs = part.meta["springs"].as_array().unwrap();
    let of = |n: &str| springs.iter().filter(|s| s["item"] == n).count();
    assert_eq!((of("glasses"), of("belt")), (0, 0));
    assert_eq!((of("ribbon"), of("earrings"), of("scarf")), (2, 1, 4));
    for s in springs {
        let piece = part.pieces.iter().find(|p| p.name == s["piece"].as_str().unwrap()).unwrap();
        assert_eq!(s["along"].as_array().unwrap().len(), piece.positions.len());
        let joints = s["joints"].as_array().unwrap();
        assert!(joints.len() >= 3);
        // The chain hangs: its free end is below its fixed end.
        assert!(joints.last().unwrap()[1].as_f64() < joints[0][1].as_f64());
        let n = joints.len() as f64 - 1.0;
        assert!(s["along"].as_array().unwrap().iter().all(|a| (0.0..=n).contains(&a.as_f64().unwrap())));
        assert!(s["parent"].is_string() && s["stiffness"].is_number() && s["gravity"].is_number() && s["drag"].is_number());
    }
    for item in part.meta["items"].as_array().unwrap() {
        assert_eq!(item["rigid"].as_bool().unwrap(), item["spring_chains"] == 0);
    }
    assert!(part.meta["colliders"].as_array().unwrap().iter().any(|c| c["bone"] == "head"));
}

#[test]
fn every_anchor_is_in_the_meta() {
    let part = one("type = \"glasses\"");
    let anchors = part.meta["anchors"].as_object().unwrap();
    for (name, _) in anchor::ANCHORS {
        if PAIRED.contains(&name) {
            assert!(anchors.contains_key(&format!("{name}_left")) && anchors.contains_key(&format!("{name}_right")), "{name}");
        } else {
            assert!(anchors.contains_key(name), "{name}");
        }
    }
    assert_eq!(anchors["head_top"]["lift_mm"], 12.0);
    assert!(anchors["neck"]["ring"].as_bool().unwrap());
}

#[test]
fn it_builds_through_the_shared_pipeline_and_writes_a_skinned_glb() {
    let out = std::env::temp_dir().join(format!("accessory_test_{}", std::process::id()));
    let text = "kind = \"accessory\"\nname = \"t\"\nwearer = \"slender\"\n[accessory]\npreset = \"knight\"";
    let built = crate::build_text(text, &out).unwrap();
    assert!(built.ok, "{}", built.report);
    let glb = std::fs::read(out.join("t.glb")).unwrap();
    let json_len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let doc: serde_json::Value = serde_json::from_slice(&glb[20..20 + json_len]).unwrap();
    assert_eq!(doc["skins"][0]["joints"].as_array().unwrap().len(), 19);
    let part = items("slender", "preset = \"knight\"", "");
    assert_eq!(doc["meshes"].as_array().unwrap().len(), part.pieces.len());
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("t.part.json")).unwrap()).unwrap();
    assert!(meta["items"].as_array().unwrap().len() >= 5);
    assert!(std::fs::metadata(out.join("t.sheet.png")).unwrap().len() > 10_000);
    std::fs::remove_dir_all(out).ok();
}

#[test]
fn the_strap_is_skinned_to_two_bones_and_the_rest_ride_one() {
    let part = one("type = \"scabbard\"");
    let strap = part.pieces.iter().find(|p| p.name.ends_with("strap")).unwrap();
    assert_eq!(strap.weights.len(), strap.positions.len());
    assert!(strap.weights.iter().any(|w| w[0].1 > 0.1 && w[0].1 < 0.9), "a blend of chest and spine");
    for p in part.pieces.iter().filter(|p| !p.name.ends_with("strap")) {
        assert!(p.weights.is_empty() && p.bone == anchor::CHEST);
    }
}

// ---- The checks fire ---------------------------------------------------------------------------

#[test]
fn a_clean_item_raises_nothing() {
    for item in ["type = \"glasses\"", "type = \"eyepatch\"", "type = \"ribbon\"", "type = \"animal_ears\"\nstyle = \"cat\"", "type = \"animal_ears\"\nstyle = \"rabbit\"",
        "type = \"horns\"\nstyle = \"straight\"", "type = \"choker\"", "type = \"scarf\"", "type = \"belt\"\nanchor = \"waist\"", "type = \"bracelet\"\nanchor = \"thigh\"",
        "type = \"cape_clasp\"", "type = \"earrings\"\nstyle = \"hoop\"", "type = \"scabbard\"\nside = \"left\"", "type = \"ribbon\"\nanchor = \"chest\"\nside = \"middle\"", "type = \"bracelet\"\nanchor = \"upper_arm\"\nside = \"both\""] {
        let part = one(item);
        assert!(part.issues.is_empty(), "{item}: {:?}", part.issues.iter().map(|i| format!("{} {}", i.code, i.message)).collect::<Vec<_>>());
    }
}

fn fires(item: &str, code: &str) {
    let part = items("standard", "", item);
    assert!(codes(&part).contains(&code), "{item}: wanted {code}, got {:?}", part.issues.iter().map(|i| format!("{} {}", i.code, i.message)).collect::<Vec<_>>());
    let issue = part.issues.iter().find(|i| i.code == code).unwrap();
    assert!(issue.message.len() > 40, "a message says what to change");
}

#[test]
fn buried_fires_when_an_item_sinks_into_the_body() {
    fires("[[accessory.item]]\ntype = \"glasses\"\noffset = [0, 0, -40]", "buried");
    fires("[[accessory.item]]\ntype = \"belt\"\noffset = [0, 0, -40]", "buried");
    // Moved the other way a belt floats instead, and is not buried.
    let part = one("type = \"belt\"\noffset = [0, 0, 40]");
    assert!(codes(&part).contains(&"floating"));
    // A tiny nudge is neither.
    let part = one("type = \"belt\"\noffset = [0, 0, 3]");
    assert!(!codes(&part).contains(&"floating") && !codes(&part).contains(&"buried"));
}

#[test]
fn floating_fires_when_an_item_hangs_off_the_body() {
    fires("[[accessory.item]]\ntype = \"ribbon\"\nanchor = \"head_top\"\nside = \"middle\"\noffset = [0, 60, 0]", "floating");
    fires("[[accessory.item]]\ntype = \"glasses\"\noffset = [0, 0, 40]", "floating");
    fires("[[accessory.item]]\ntype = \"horns\"\noffset = [0, 50, 0]", "floating");
    fires("[[accessory.item]]\ntype = \"scabbard\"\noffset = [0, 0, 60]", "floating");
    fires("[[accessory.item]]\ntype = \"earrings\"\noffset = [40, 0, 0]", "floating");
}

#[test]
fn a_piece_that_touches_nothing_is_detached() {
    let wearer = Wearer::new(&std::env::var("BODY").unwrap_or("standard".into())).unwrap();
    let body = anchor::Body::new(&wearer, 0.012);
    let item = Item { id: "ring".into(), kind: "choker", anchor: "neck", side: 0.0, size: 1.0, length: 1.0, offset: [0.0; 3], color: [0; 3], accent: [0; 3], style: "", pouches: 0, allow_cover: false };
    let mut made = make::make(&body, &item);
    let mut issues = Vec::new();
    check::run(&body, std::slice::from_ref(&item), std::slice::from_ref(&made), 9000, &mut issues);
    assert!(!issues.iter().any(|i| i.code == "detached"), "{:?}", issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    // A bead floating a hand's width in front of the chest.
    let bead = shape::lump(vec3(0.0, 1.2, -0.25), glam::Mat3::IDENTITY, Vec3::splat(0.02), 1.0, 8);
    let normals = bead.normals();
    made.pieces.push(crate::Piece { name: "bead".into(), color: [9, 9, 9], positions: bead.positions, normals, indices: bead.indices, weights: Vec::new(), bone: 2, shade: None });
    check::run(&body, std::slice::from_ref(&item), std::slice::from_ref(&made), 9000, &mut issues);
    assert!(issues.iter().any(|i| i.code == "detached" && i.message.contains("`bead`")));
}

#[test]
fn clash_fires_when_two_items_pass_through_each_other() {
    fires("[[accessory.item]]\ntype = \"choker\"\n[[accessory.item]]\ntype = \"scarf\"", "clash");
    fires("[[accessory.item]]\ntype = \"bracelet\"\n[[accessory.item]]\nname = \"band2\"\ntype = \"bracelet\"\noffset = [0, 5, 0]", "clash");
    fires("[[accessory.item]]\ntype = \"belt\"\n[[accessory.item]]\nname = \"belt2\"\ntype = \"belt\"\noffset = [0, 10, 0]", "clash");
    // A small one lying wholly inside a big one: no surface crosses, yet they clash.
    fires("[[accessory.item]]\ntype = \"horns\"\nside = \"left\"\nsize = 2\n[[accessory.item]]\nname = \"inner\"\ntype = \"horns\"\nside = \"left\"\nsize = 1.9", "clash");
    // Apart, they are fine.
    let part = items("standard", "", "[[accessory.item]]\ntype = \"choker\"\n[[accessory.item]]\ntype = \"belt\"");
    assert!(!codes(&part).contains(&"clash"));
    // Touching only just is fine too.
    let part = items("standard", "", "[[accessory.item]]\ntype = \"bracelet\"\n[[accessory.item]]\nname = \"band2\"\ntype = \"bracelet\"\noffset = [0, 31, 0]");
    assert!(!codes(&part).contains(&"clash"), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
}

#[test]
fn covers_face_fires_for_what_hides_the_eyes_nose_or_mouth() {
    fires("[[accessory.item]]\ntype = \"glasses\"\nsize = 0.5", "covers_face");
    fires("[[accessory.item]]\ntype = \"glasses\"\noffset = [0, -22, 0]", "covers_face");
    fires("[[accessory.item]]\ntype = \"eyepatch\"\n[[accessory.item]]\nname = \"other\"\ntype = \"eyepatch\"\nside = \"left\"\nsize = 0.5", "patch_off");
    // A patch slid over the other eye, and one slid down over the nose and mouth.
    fires("[[accessory.item]]
type = \"eyepatch\"
offset = [-70, 0, 0]", "covers_face");
    let part = one("type = \"eyepatch\"
offset = [-38, -49, 0]");
    assert!(part.issues.iter().any(|i| i.code == "covers_face" && (i.message.contains("mouth") || i.message.contains("nose"))), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    let part = one("type = \"glasses\"\nsize = 0.5\nallow_cover = true");
    assert!(!codes(&part).contains(&"covers_face"));
    // A patch hides its own eye on purpose and nothing else.
    let part = one("type = \"eyepatch\"");
    assert!(!codes(&part).contains(&"covers_face") && !codes(&part).contains(&"patch_off"));
    let eye = &part.metrics["items"][0]["face_covered"];
    assert!(eye["right eye"].as_f64().unwrap() > 0.9 && eye.get("left eye").is_none(), "{eye}");
}

#[test]
fn patch_off_fires_when_the_patch_misses_its_eye() {
    fires("[[accessory.item]]\ntype = \"eyepatch\"\noffset = [0, 45, 0]", "patch_off");
    fires("[[accessory.item]]\ntype = \"eyepatch\"\noffset = [-60, 0, 0]", "patch_off");
    let part = one("type = \"eyepatch\"\nside = \"left\"");
    assert!(!codes(&part).contains(&"patch_off"));
}

#[test]
fn pose_clip_fires_when_a_turn_or_a_raised_arm_drives_an_item_into_the_body() {
    // A pauldron 40 mm too high and a little in dives into the neck when the arm goes up (it takes more than on the first mannequin: its shoulders slope less).
    let high = "[[accessory.item]]\ntype = \"shoulder_armour\"\noffset = [-10, 40, 0]";
    fires(high, "pose_clip");
    let right = one("type = \"shoulder_armour\"");
    assert!(!codes(&right).contains(&"pose_clip"));
    let clip = items("standard", "", high);
    let message = &clip.issues.iter().find(|i| i.code == "pose_clip").unwrap().message;
    assert!(message.contains("arms overhead") && message.contains("`dome`"), "{message}");
    assert_eq!(clip.issues.iter().filter(|i| i.code == "pose_clip").count(), 2);
    // A bracelet on the upper arm clips the chest when the arm comes forward? No: it rides the arm.
    let part = one("type = \"bracelet\"\nanchor = \"upper_arm\"\nside = \"both\"");
    assert!(!codes(&part).contains(&"pose_clip"));
    let worst = &part.metrics["items"][0]["pose_worst"];
    assert!(worst["excess_mm"].as_f64().unwrap() <= 8.0);
}

#[test]
fn dangle_clip_and_pose_clash_are_warnings() {
    // A big hoop swings into the raised arm (a ribbon tail hung beside the neck no longer reaches the shoulder on the new mannequin, whose neck is thicker).
    let part = items("standard", "", "[[accessory.item]]\ntype = \"earrings\"\nside = \"left\"\nstyle = \"hoop\"\nsize = 2");
    let found: Vec<_> = part.issues.iter().filter(|i| i.code == "dangle_clip").collect();
    assert!(!found.is_empty(), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    assert!(found.iter().all(|i| i.level == "warning"));
    // A big hoop earring and the pirate's scarf touch when the head tilts. (The pirate's own
    // hoop clears the scarf since the scarf sits at the foot of the neck on the cage body.)
    let part = items("standard", "", "[[accessory.item]]\ntype = \"earrings\"\nside = \"left\"\nstyle = \"hoop\"\nsize = 1.4\n[[accessory.item]]\ntype = \"scarf\"\nstyle = \"back\"\nlength = 0.85");
    assert!(part.issues.iter().all(|i| i.level != "error"), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    assert!(part.issues.iter().any(|i| i.code == "pose_clash" && i.level == "warning"), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
}

#[test]
fn too_small_fires_when_an_item_cannot_be_read_at_game_size() {
    let part = one("type = \"earrings\"\nsize = 0.5\nlength = 0.4");
    let small = part.issues.iter().find(|i| i.code == "too_small").unwrap_or_else(|| panic!("{:?}", part.metrics["items"]));
    assert!(small.message.contains("140 px"));
    let px = |item: &str| one(item).metrics["items"][0]["game_px"]["best"].as_f64().unwrap();
    assert!(px("type = \"earrings\"\nsize = 0.5\nlength = 0.4") < 6.0);
    assert!(px("type = \"earrings\"\nsize = 1.5") > px("type = \"earrings\""));
    assert!(px("type = \"belt\"") > 50.0);
    // Hidden behind the body counts for nothing: a bracelet turned to the far side is seen less.
    let both = one("type = \"bracelet\"\nside = \"both\"");
    assert!(!codes(&both).contains(&"too_small"));
}

#[test]
fn over_budget_fires_and_names_the_heaviest() {
    let part = items("standard", "budget = 1000", "[[accessory.item]]\ntype = \"belt\"\n[[accessory.item]]\ntype = \"glasses\"");
    let issue = part.issues.iter().find(|i| i.code == "over_budget").unwrap();
    assert!(issue.message.contains("`belt`") && issue.level == "error");
    assert_eq!(part.metrics["budget"], 1000);
    let part = items("standard", "budget = 5000", "[[accessory.item]]\ntype = \"belt\"\n[[accessory.item]]\ntype = \"glasses\"");
    assert!(!codes(&part).contains(&"over_budget"));
    assert_eq!(part.metrics["triangles"].as_u64().unwrap() as usize, tris(&part));
}

#[test]
fn the_geometry_checks_find_what_they_are_built_for() {
    let t = [vec3(0.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(0.0, 1.0, 0.0)];
    assert!(check::segment_through_for_test(vec3(0.2, 0.2, -0.5), vec3(0.2, 0.2, 0.5), &t).is_some());
    assert!(check::segment_through_for_test(vec3(0.8, 0.8, -0.5), vec3(0.8, 0.8, 0.5), &t).is_none());
    assert!(check::segment_through_for_test(vec3(0.2, 0.2, 0.1), vec3(0.2, 0.2, 0.5), &t).is_none());
    assert!(check::ray_hit_for_test(vec3(0.2, 0.2, -1.0), Vec3::Z, &t).is_some());
    assert!(check::ray_hit_for_test(vec3(0.2, 0.2, 1.0), Vec3::Z, &t).is_none());
}

#[test]
fn posing_moves_what_the_bones_move() {
    let wearer = Wearer::new("standard").unwrap();
    let body = anchor::Body::new(&wearer, 0.0);
    let poses = check::poses();
    let turn = poses.iter().find(|p| p.name == "head turned left").unwrap();
    let posed = check::Posed::new(&body, turn);
    let nose = vec3(0.0, body.chin + 0.28 * body.head, -0.1);
    let moved = posed.forward(anchor::HEAD, nose);
    assert!(moved.x.abs() > 0.05, "the head turned: {moved:?}");
    assert!((posed.forward(anchor::CHEST, nose) - nose).length() < 1e-5, "the chest stays");
    assert!((posed.back(anchor::HEAD, moved) - nose).length() < 1e-4);
    // A vertex shared half and half goes halfway.
    let mut piece = crate::Piece { positions: vec![nose], normals: vec![Vec3::Z], indices: vec![], weights: vec![[(anchor::HEAD as u8, 0.5), (anchor::CHEST as u8, 0.5), (0, 0.0), (0, 0.0)]], ..Default::default() };
    let half = posed.vertex(&piece, 0);
    assert!((half - (moved + nose) / 2.0).length() < 1e-5);
    piece.weights.clear();
    piece.bone = anchor::HEAD;
    assert!((posed.vertex(&piece, 0) - moved).length() < 1e-6);
}

#[test]
fn presets_and_examples_build_without_a_fault_on_several_bodies() {
    let bodies = ["standard", "slender", "muscular_male", "soft", "robot", "tall_model"];
    std::thread::scope(|scope| {
        let jobs: Vec<_> = bodies
            .iter()
            .map(|&body| {
                scope.spawn(move || {
                    for name in preset_names() {
                        let part = items(body, &format!("preset = \"{name}\""), "");
                        let bad: Vec<_> = part.issues.iter().filter(|i| i.level == "error").map(|i| format!("{} {}", i.code, i.message)).collect();
                        assert!(bad.is_empty(), "{name} on {body}: {bad:?}");
                        assert!(tris(&part) <= 8000);
                    }
                })
            })
            .collect();
        for job in jobs {
            job.join().unwrap();
        }
    });
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/accessory");
    let out = std::env::temp_dir().join(format!("accessory_examples_{}", std::process::id()));
    let mut count = 0;
    for file in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let built = crate::build_text(&text, &out).unwrap();
        assert!(built.ok, "{}", built.report);
        count += 1;
    }
    assert!(count >= 3);
    std::fs::remove_dir_all(out).ok();
}

// ---- Round two: the strap, the pauldron, the ears and the scarf ends ---------------------------

fn extent(part: &Part, piece: &str, axis: usize) -> (f32, f32) {
    let p = part.pieces.iter().find(|p| p.name.ends_with(piece)).unwrap_or_else(|| panic!("no piece {piece}"));
    p.positions.iter().fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v[axis]), hi.max(v[axis])))
}

/// The strap as the first version made it: a great circle of the head through the patch and over
/// the other brow, 3.5 mm off the skull and a hair's lift more at the sides and back.
fn old_strap(body: &anchor::Body, side: f32) -> Vec<Vec3> {
    let h = body.head;
    let centre = (side * anchor::EYE_X * h, body.chin + (anchor::EYE_Y - 0.004) * h);
    let a = (body.face(centre.0, centre.1) - body.skull).normalize();
    let b = (body.face(-side * 0.2 * h, body.chin + 0.69 * h) - body.skull).normalize();
    let axis = a.cross(b).normalize();
    (0..=40)
        .map(|i| {
            let angle = 0.2 + (std::f32::consts::TAU - 0.4) * i as f32 / 40.0;
            let toward = glam::Quat::from_axis_angle(axis, angle) * a;
            let lift = 0.012 * ((toward.z + 0.55) / 0.65).clamp(0.0, 1.0);
            body.cast(body.skull, toward) + toward * (0.0035 + lift)
        })
        .collect()
}

#[test]
fn a_strap_standing_off_the_head_is_floating() {
    let wearer = Wearer::new("standard").unwrap();
    let body = anchor::Body::new(&wearer, 0.012);
    // Today's strap lies close to the skull. The first version's stood off by the hair's lift,
    // up to 15 mm, and the check on single contact points let it through.
    let mut made = Made::default();
    made.paths.push(old_strap(&body, 1.0));
    let (gap, _) = check::path_gap(&body, &made);
    assert!(gap > check::STRAP_GAP, "the old strap stood {:.1} mm off", gap * 1000.0);
    // The same for any strap that is simply too far out.
    let mut far = Made::default();
    far.paths.push((0..20).map(|i| body.cast(body.skull, vec3((i as f32 * 0.3).sin(), 0.2, -(i as f32 * 0.3).cos())) * 1.0 + vec3(0.0, 0.0, 0.0) + vec3((i as f32 * 0.3).sin(), 0.0, -(i as f32 * 0.3).cos()) * 0.02).collect());
    assert!(check::path_gap(&body, &far).0 > check::STRAP_GAP);
    // It reaches the report as a floating error with the worst gap named.
    let part = one("type = \"eyepatch\"\noffset = [0, 0, 20]");
    let issue = part.issues.iter().find(|i| i.code == "floating").unwrap_or_else(|| panic!("{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>()));
    assert!(issue.message.contains("mm") && part.metrics["items"][0]["contacts_off"].as_u64().is_some());
}

#[test]
fn the_eye_patch_strap_hugs_the_head_level_above_the_ears() {
    for name in ["standard", "slender", "muscular_male", "soft", "robot", "tall_model", "glamorous"] {
        for side in ["left", "right"] {
            let part = items(name, "", &format!("[[accessory.item]]\ntype = \"eyepatch\"\nside = \"{side}\""));
            assert!(part.issues.is_empty(), "{name} {side}: {:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
            let gap = part.metrics["items"][0]["strap_gap_mm"].as_f64().unwrap();
            assert!(gap <= check::STRAP_GAP as f64 * 1000.0, "{name} {side}: {gap} mm");
            let wearer = Wearer::new(name).unwrap();
            let body = anchor::Body::new(&wearer, 0.012);
            let strap = part.pieces.iter().find(|p| p.name.ends_with("strap")).unwrap();
            // Round the back (behind the middle of the head) it keeps one height, within a thumb's width.
            let behind: Vec<f32> = strap.positions.iter().filter(|p| p.z > body.skull.z).map(|p| (p.y - body.chin) / body.head).collect();
            let (lo, hi) = behind.iter().fold((9.0f32, -9.0f32), |(l, h), &v| (l.min(v), h.max(v)));
            assert!(lo > 0.50 && hi < 0.66 && hi - lo < 0.12, "{name} {side}: {lo:.2}..{hi:.2} head heights over the chin");
            // Nowhere does it go up over the crown.
            let top = strap.positions.iter().map(|p| (p.y - body.chin) / body.head).fold(-9.0f32, f32::max);
            assert!(top < 0.68, "{name} {side}: reaches {top:.2}");
        }
    }
}

#[test]
fn the_pauldron_is_a_dome_over_the_shoulder_with_lames_below() {
    let part = one("type = \"shoulder_armour\"\nside = \"right\"");
    assert!(part.issues.is_empty(), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    let wearer = Wearer::new("standard").unwrap();
    let body = anchor::Body::new(&wearer, 0.012);
    let joint = body.joint("rightUpperArm");
    for name in ["dome", "rim", "lame0", "lame1", "lame2"] {
        assert!(part.pieces.iter().any(|p| p.name.ends_with(name)), "no {name}");
    }
    // The dome rises above the joint and reaches in over the collarbone.
    let (_, top) = extent(&part, "dome", 1);
    assert!(top > joint.y + 0.03, "the dome tops out {:.0} mm over the joint", (top - joint.y) * 1000.0);
    let (inward, _) = extent(&part, "dome", 0);
    assert!(inward < joint.x - 0.025, "it reaches {:.0} mm toward the neck", (joint.x - inward) * 1000.0);
    // Its neck edge is held by the chest bone and its middle by the arm.
    let dome = part.pieces.iter().find(|p| p.name.ends_with("dome")).unwrap();
    assert_eq!(dome.weights.len(), dome.positions.len());
    assert!(dome.weights.iter().any(|w| w[1].0 as usize == anchor::CHEST && w[1].1 > 0.9));
    assert!(dome.weights.iter().any(|w| w[0].1 > 0.9));
    // Three lames hang below it, each lower than the last, and each overlaps the one above.
    let ranges: Vec<(f32, f32)> = (0..3).map(|k| extent(&part, &format!("lame{k}"), 1)).collect();
    for k in 1..3 {
        assert!(ranges[k].1 < ranges[k - 1].1 && ranges[k].0 < ranges[k - 1].0, "lame {k} hangs lower");
        assert!(ranges[k].1 > ranges[k - 1].0, "lame {k} overlaps the one above");
    }
    assert!(ranges[0].1 < joint.y - 0.005, "the lames sit below the shoulder top");
    // And they cover the outside of the deltoid, not the whole arm: nothing on the inner side.
    for k in 0..3 {
        let lame = part.pieces.iter().find(|p| p.name.ends_with(&format!("lame{k}"))).unwrap();
        assert!(lame.weights.is_empty() && lame.bone == anchor::R_UPPER_ARM);
        assert!(lame.positions.iter().all(|p| p.x > joint.x - 0.012), "lame {k} wraps round the inner side");
    }
}

#[test]
fn a_pauldron_passes_the_pose_check_on_every_body_and_the_mirror_matches() {
    for name in ["standard", "slender", "muscular_male", "soft", "robot", "tall_model", "athletic", "glamorous", "slim_male"] {
        let part = items(name, "", "[[accessory.item]]\ntype = \"shoulder_armour\"\nside = \"both\"");
        assert!(part.issues.iter().all(|i| i.level != "error"), "{name}: {:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
        assert!(part.metrics["items"][0]["pose_worst"]["excess_mm"].as_f64().unwrap() <= 10.0, "{name}");
        assert!(tris(&part) < 2800, "{name}: {}", tris(&part));
    }
}

#[test]
fn animal_ears_are_cupped_shells_with_thickness_a_base_and_an_inner_colour() {
    for style in ["cat", "fox", "rabbit"] {
        let part = one(&format!("type = \"animal_ears\"\nstyle = \"{style}\"\nside = \"right\""));
        assert!(part.issues.is_empty(), "{style}: {:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
        for name in ["shell", "inner", "base"] {
            assert!(part.pieces.iter().any(|p| p.name.ends_with(name)), "{style}: no {name}");
        }
        // Seen from the side the shell is deep, not a card: it stands well out from front to back.
        let (back, front) = extent(&part, "shell", 2);
        let wide = extent(&part, "shell", 0);
        assert!(front - back > 0.012, "{style}: only {:.1} mm deep", (front - back) * 1000.0);
        assert!(wide.1 - wide.0 > 0.02, "{style}");
        // The cup has a wall: the shell is a closed solid whose volume is more than a skin of paper.
        let shell = part.pieces.iter().find(|p| p.name.ends_with("shell")).unwrap();
        let volume: f32 = shell.indices.chunks(3).map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| shell.positions[i as usize]);
            a.dot(b.cross(c)) / 6.0
        }).sum();
        assert!(volume > 0.4e-6, "{style}: shell volume {volume}");
        // The inner colour is in front of the back of the cup (inside it), and is not the shell's colour.
        let inner = part.pieces.iter().find(|p| p.name.ends_with("inner")).unwrap();
        assert_ne!(inner.color, shell.color);
        let inner_back = inner.positions.iter().map(|p| p.z).fold(f32::MIN, f32::max);
        assert!(inner_back < back + (front - back) * 0.9 + 0.1 && inner.positions.iter().all(|p| p.z < front + 0.003));
        // The base sits into the head: part of it is inside the skin.
        let wearer = Wearer::new("standard").unwrap();
        let body = anchor::Body::new(&wearer, 0.012);
        let base = part.pieces.iter().find(|p| p.name.ends_with("base")).unwrap();
        assert!(base.positions.iter().any(|&p| body.skin(p) < 0.0), "{style}: the base does not reach the head");
    }
}

#[test]
fn scarf_ends_taper_twist_and_carry_a_band_not_a_block() {
    let part = one("type = \"scarf\"\nstyle = \"back\"");
    assert!(part.issues.is_empty(), "{:?}", part.issues.iter().map(|i| &i.message).collect::<Vec<_>>());
    for n in 0..2 {
        let cloth = part.pieces.iter().find(|p| p.name.ends_with(&format!("end{n}"))).unwrap();
        let (low, high) = extent(&part, &format!("end{n}"), 1);
        let across = |lo: f32, hi: f32| -> f32 {
            let xs: Vec<f32> = cloth.positions.iter().filter(|p| p.y >= lo && p.y <= hi).map(|p| p.x).collect();
            xs.iter().cloned().fold(f32::MIN, f32::max) - xs.iter().cloned().fold(f32::MAX, f32::min)
        };
        let span = high - low;
        let near_neck = across(high - span * 0.25, high);
        let at_end = across(low, low + span * 0.2);
        assert!(at_end < near_neck * 0.9, "end {n} does not taper: {:.1} mm at the neck, {:.1} mm at the end", near_neck * 1000.0, at_end * 1000.0);
        // Twisted: the cloth is not one flat plane. Its depth grows toward the end.
        let depth = |lo: f32, hi: f32| -> f32 {
            let zs: Vec<f32> = cloth.positions.iter().filter(|p| p.y >= lo && p.y <= hi).map(|p| p.z).collect();
            zs.iter().cloned().fold(f32::MIN, f32::max) - zs.iter().cloned().fold(f32::MAX, f32::min)
        };
        assert!(depth(low, low + span * 0.3) > 0.006, "end {n} is flat");
        // The stripe is a band: short, a little wider and thicker than the cloth, and not at the very end.
        let (b_low, b_high) = extent(&part, &format!("band{n}"), 1);
        assert!(b_high - b_low < span * 0.22, "the stripe is {:.0}% of the tail", (b_high - b_low) / span * 100.0);
        assert!(b_low > low + span * 0.03, "the stripe runs off the end");
    }
    assert!(!part.pieces.iter().any(|p| p.name.contains("fringe")));
    // Both ends are springs, stripe included.
    assert!(part.meta["springs"].as_array().unwrap().len() >= 4);
}

#[test]
#[ignore]
fn probe() {
    let list = std::env::var("PROBE").unwrap();
    for item in list.split(';') {
        let part = items("standard", "", &format!("[[accessory.item]]\n{}", item.replace('|', "\n")));
        println!("{item}: {:?}", part.issues.iter().map(|i| format!("{} {}", i.code, i.message.chars().take(if std::env::var("SHORT").is_ok() { 60 } else { 150 }).collect::<String>())).collect::<Vec<_>>());
    }
}

#[test]
#[ignore]
fn print_neck_base() {
    for (name, _) in tametsume_character::figure::presets() {
        let wearer = Wearer::new(name).unwrap();
        let body = anchor::Body::new(&wearer, 0.012);
        let ring = body.ring("neck_base", -1.0).unwrap();
        let neck = body.joint("neck").y;
        let at: Vec<String> = [0.0f32, 45.0, 90.0, 135.0, 180.0].iter().map(|d| {
            let (p, _) = body.around(&ring, d.to_radians(), 0.0);
            format!("{d}:{:.0}/{:.0}", (p.y - neck) * 1000.0, p.x.abs().max(p.z.abs()) * 1000.0)
        }).collect();
        let part = items(name, "", "[[accessory.item]]\ntype = \"scarf\"");
        let wrap = part.pieces.iter().find(|p| p.name.ends_with("wrap")).unwrap();
        let top = wrap.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        println!("NECK {name}: chin-neck {:.0} ring {} wrap top under chin {:.0} {:?}", (body.chin - neck) * 1000.0, at.join(" "), (body.chin - top) * 1000.0, codes(&part));
    }
}

#[test]
#[ignore]
fn debug_pauldron() {
    let wearer = Wearer::new(&std::env::var("BODY").unwrap_or("standard".into())).unwrap();
    let body = anchor::Body::new(&wearer, 0.012);
    let item = Item { id: "p".into(), kind: "shoulder_armour", anchor: "shoulder", side: std::env::var("SIDE").map(|s| s.parse().unwrap()).unwrap_or(1.0), size: 1.0, length: 1.0, offset: [0.0; 3], color: [0; 3], accent: [0; 3], style: "", pouches: 0, allow_cover: false };
    let made = make::make(&body, &item);
    println!("shoulder {:?}", body.joint("rightUpperArm"));
    check::debug_pose(&body, &made, &std::env::var("POSE").unwrap_or("arms overhead".into()));
}
