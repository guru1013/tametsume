//! Tests of the `[base]` mode on the synthetic VRoid-like avatar of `vroid_fixture`.

use crate::basepaint::{images_of, median_color, shade_color_of};
use crate::glb::Glb;
use crate::mesh::Image;
use crate::vroid_fixture::{self, Mouth, Options};
use serde_json::Value;
use std::path::{Path, PathBuf};

fn scratch(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("tametsume-base-test-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// The fixture with `extra` in its file, built: the written VRM and the report.
fn built(name: &str, options: Options, extra: &str) -> (Glb, Value) {
    let directory = scratch(name);
    let toml = vroid_fixture::write(&directory, name, options, extra);
    let built = crate::build(&toml, &directory.join("out")).unwrap_or_else(|e| panic!("{e}"));
    let glb = Glb::read(&directory.join("out").join(format!("{name}.vrm"))).unwrap();
    std::fs::remove_dir_all(directory).ok();
    (glb, built.report)
}

fn loads(name: &str, options: Options, extra: &str) -> Result<crate::registry::Character, String> {
    let directory = scratch(name);
    let toml = vroid_fixture::write(&directory, name, options, extra);
    // The directory stays: the opened file is looked at again later.
    crate::load(&toml)
}

fn distance(a: [u8; 3], b: [u8; 3]) -> f32 {
    (0..3).map(|i| (a[i] as f32 - b[i] as f32).powi(2)).sum::<f32>().sqrt()
}

fn linear(v: u8) -> f32 {
    crate::base::linear(v as f32 / 255.0)
}

/// What MToon draws for a texel in shade: shade texture times `_ShadeColor`.
fn in_shade(texel: [u8; 3], multiplier: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (crate::base::srgb(linear(texel[i]) * linear(multiplier[i])) * 255.0 + 0.5) as u8)
}

fn issue_codes(report: &Value) -> Vec<String> {
    report["issues"].as_array().unwrap().iter().map(|i| i["code"].as_str().unwrap().to_string()).collect()
}

/// Texels of `image` at the fixture's body uv where `pick(is_leg, height, across)` holds.
fn body_texels(image: &Image, pick: impl Fn(bool, f32, f32) -> bool) -> Vec<[u8; 3]> {
    let mut out = Vec::new();
    for y in 0..image.height {
        for x in 0..image.width {
            let (u, v) = ((x as f32 + 0.5) / image.width as f32, (y as f32 + 0.5) / image.height as f32);
            if let Some((leg, h, across)) = vroid_fixture::body_texel(u, v)
                && pick(leg, h, across)
            {
                out.push(image.get(x, y));
            }
        }
    }
    out
}

fn middle(mut list: Vec<[u8; 3]>) -> [u8; 3] {
    let mut image = Image::new(list.len().max(1), 1, [0; 3]);
    for (k, c) in list.drain(..).enumerate() {
        image.put(k, 0, c);
    }
    median_color(&image)
}

#[test]
fn the_fixture_loads_and_an_empty_file_changes_no_colour() {
    let (glb, report) = built("plain", Options::default(), "");
    assert_eq!(report["mouth"]["found_by"], "painted", "{report}");
    assert!(report["colours"].as_array().unwrap().is_empty(), "{report}");
    let original = vroid_fixture::build(Options::default());
    for name in ["Tops", "Shoes", "Body_00_SKIN", "HAIR"] {
        assert_eq!(images_of(&glb, name).0.unwrap().pixels, images_of(&original, name).0.unwrap().pixels, "{name}");
        assert_eq!(shade_color_of(&glb, name), shade_color_of(&original, name), "{name}");
    }
}

/// B1: a clothing material's colour and shade colour, per material and for the top.
#[test]
fn clothing_takes_a_colour_and_a_shade_colour_per_material() {
    let extra = "[base.material.\"Tops\"]\nshade_color = \"#c8cad4\"\n\
                 [base.material.\"Shoes\"]\ncolor = \"#111111\"\nshade_color = \"#080808\"\n\
                 [base.material.\"Bottoms\"]\ncolor = \"#3a2a2a\"\n";
    let (glb, report) = built("cloth", Options::default(), extra);
    // The white top in shade is the grey asked for, not the avatar's lavender.
    let (top, _) = images_of(&glb, "Tops");
    let top = median_color(&top.unwrap());
    assert_eq!(top, vroid_fixture::TOP_WHITE, "the top's texture is left white");
    let shaded = in_shade(top, shade_color_of(&glb, "Tops"));
    assert!(distance(shaded, [0xc8, 0xca, 0xd4]) < 6.0, "top in shade {shaded:?}");
    let before = in_shade(top, shade_color_of(&vroid_fixture::build(Options::default()), "Tops"));
    assert!(before[2] as i32 - before[0] as i32 > 20, "the fixture's top shades lavender: {before:?}");
    // Navy shoes turn black; their white soles stay white.
    let shoes = images_of(&glb, "Shoes").0.unwrap();
    assert!(distance(median_color(&shoes), [0x11; 3]) < 4.0, "{:?}", median_color(&shoes));
    let sole = shoes.get(shoes.width / 2, shoes.height - 2);
    assert!(distance(sole, vroid_fixture::SOLE) < 3.0, "sole {sole:?}");
    assert!(distance(in_shade(median_color(&shoes), shade_color_of(&glb, "Shoes")), [8; 3]) < 4.0);
    // Bottoms.
    assert!(distance(median_color(&images_of(&glb, "Bottoms").0.unwrap()), [0x3a, 0x2a, 0x2a]) < 4.0);
    // A ribbon on the white top is no part of its main colour and is kept.
    let (glb2, _) = built("ribbon", Options::default(), "[base.material.\"Tops\"]\ncolor = \"#e8b8c8\"\n");
    let top2 = images_of(&glb2, "Tops").0.unwrap();
    assert!(distance(median_color(&top2), [0xe8, 0xb8, 0xc8]) < 4.0);
    assert!(distance(top2.get(top2.width / 2, 4), vroid_fixture::RIBBON) < 3.0, "ribbon {:?}", top2.get(top2.width / 2, 4));
    // Every repainted material is reported in numbers.
    let entry = report["colours"].as_array().unwrap().iter().find(|e| e["material"].as_str().unwrap().contains("Shoes")).unwrap();
    assert_eq!(entry["median_lit"], "#111111", "{entry}");
    assert!(entry["_ShadeColor"].is_string() && entry["median_shade"].is_string() && entry["shade_multiplier"].is_array());
}

#[test]
fn outfit_shade_colour_and_unknown_materials() {
    let (glb, _) = built("outfit", Options::default(), "[outfit]\nshade_color = \"#c8cad4\"\n");
    let top = median_color(&images_of(&glb, "Tops").0.unwrap());
    assert!(distance(in_shade(top, shade_color_of(&glb, "Tops")), [0xc8, 0xca, 0xd4]) < 6.0);
    let directory = scratch("unknown");
    let toml = vroid_fixture::write(&directory, "unknown", Options::default(), "[base.material.\"Gloves\"]\ncolor = \"#111111\"\n");
    let error = crate::build(&toml, &directory.join("out")).err().unwrap();
    assert!(error.contains("Gloves") && error.contains("Shoes_01_CLOTH"), "{error}");
    assert!(crate::registry::Character::parse("name = \"t\"\n[base]\nmodel = \"x\"\n[base.material.\"Tops\"]\ncolour = \"#111111\"\n").is_err());
    std::fs::remove_dir_all(directory).ok();
}

/// B2: stockings painted into the body skin take a colour; the skin keeps its own.
#[test]
fn stockings_in_the_skin_texture_are_repainted_and_the_skin_is_not() {
    let (glb, report) = built("legwear", Options::default(), "[outfit.legwear]\ncolor = \"#6e6e76\"\nshade_color = \"#505056\"\n");
    let (main, shade) = images_of(&glb, "Body_00_SKIN");
    let (main, shade) = (main.unwrap(), shade.unwrap());
    let stocking = |leg: bool, h: f32, across: f32| leg && h < vroid_fixture::STOCKING_TOP - 0.02 && (0.05..0.95).contains(&across);
    let lit = middle(body_texels(&main, stocking));
    assert!(distance(lit, [0x6e, 0x6e, 0x76]) < 10.0, "stockings {lit:?}");
    // Folds survive: the stocking is not one flat colour.
    let lights: Vec<u8> = body_texels(&main, stocking).iter().map(|c| c[1]).collect();
    assert!(lights.iter().max().unwrap() - lights.iter().min().unwrap() > 20, "folds lost");
    // Skin above the stocking, and a dark mark on the belly outside the band, are untouched.
    let skin = body_texels(&main, |leg, h, across| leg && h > vroid_fixture::STOCKING_TOP + 0.03 && (0.05..0.95).contains(&across));
    assert!(skin.iter().all(|c| *c == vroid_fixture::SKIN), "skin changed");
    let mark = body_texels(&main, |leg, h, across| !leg && (h - vroid_fixture::MARK_Y).abs() < 0.006 && (across - 0.5).abs() < 0.02);
    assert!(!mark.is_empty() && mark.iter().all(|c| *c == vroid_fixture::MARK), "the mark outside the band changed");
    // In shade the stockings are the grey asked for, not brown under the skin's rose shade.
    let dark = in_shade(middle(body_texels(&shade, stocking)), shade_color_of(&glb, "Body_00_SKIN"));
    assert!(distance(dark, [0x50, 0x50, 0x56]) < 12.0, "stockings in shade {dark:?}");
    // The face keeps its own shade texture.
    let face = images_of(&glb, "Face_00_SKIN");
    assert_eq!(face.0.unwrap().pixels, face.1.unwrap().pixels);
    let legwear = &report["legwear"];
    assert_eq!(legwear["median_lit"], "#6e6e76", "{legwear}");
    assert!(legwear["texels"].as_u64().unwrap() > 1000);
    // A band that holds no stocking says so.
    let directory = scratch("noband");
    let toml = vroid_fixture::write(&directory, "noband", Options::default(), "[outfit.legwear]\ncolor = \"#6e6e76\"\nbottom = 0.9\n");
    let error = match crate::build(&toml, &directory.join("out")) {
        Ok(b) => panic!("{}", b.report["legwear"]),
        Err(e) => e,
    };
    assert!(error.contains("darker than the skin"), "{error}");
    std::fs::remove_dir_all(directory).ok();
}

/// 1: a mouth painted as a thin grey line, or not at all, still loads.
#[test]
fn a_face_whose_mouth_is_a_thin_line_or_unpainted_loads() {
    let line = loads("line", Options { mouth: Mouth::Line, face_mouth: true }, "").unwrap();
    let mouth = crate::base::source(&line).unwrap().mouth();
    assert_eq!(mouth["found_by"], "painted", "{mouth}");
    assert!((mouth["y_m"].as_f64().unwrap() as f32 - vroid_fixture::MOUTH_Y).abs() < 0.003, "{mouth}");

    let unpainted = loads("bare", Options { mouth: Mouth::None, face_mouth: true }, "").unwrap();
    let mouth = crate::base::source(&unpainted).unwrap().mouth();
    assert_eq!(mouth["found_by"], "FaceMouth", "{mouth}");
    assert!((mouth["y_m"].as_f64().unwrap() as f32 - vroid_fixture::MOUTH_Y).abs() < 0.003, "{mouth}");

    let error = loads("nothing", Options { mouth: Mouth::None, face_mouth: false }, "").err().unwrap();
    assert!(error.contains("mouth_y"), "{error}");
    let given = loads("given", Options { mouth: Mouth::None, face_mouth: false }, "mouth_y = 1.38\n").unwrap();
    assert_eq!(crate::base::source(&given).unwrap().mouth()["found_by"], "mouth_y");
    let (_, report) = built("hinted", Options { mouth: Mouth::None, face_mouth: true }, "");
    assert!(issue_codes(&report).contains(&"mouth_not_painted".to_string()), "{report}");
}

/// 2: the merged hair splits into locks by the bone chain they swing on; one can be dropped.
#[test]
fn single_locks_of_a_merged_hair_mesh_can_be_dropped() {
    let (_, report) = built("locks", Options::default(), "");
    let strands = report["hair_strands"].as_array().unwrap();
    assert_eq!(strands.len(), 1 + vroid_fixture::LOCKS, "{report}");
    assert_eq!(strands[0]["bone"], Value::Null, "the cap hangs from the head alone");
    assert_eq!(strands[2]["bone"], "J_Sec_Hair1_02");

    let (glb, report) = built("dropped", Options::default(), "drop_hair = [2]\n");
    let left: Vec<(u64, Value)> =
        report["hair_strands"].as_array().unwrap().iter().map(|s| (s["n"].as_u64().unwrap(), s["bone"].clone())).collect();
    assert_eq!(left.len(), vroid_fixture::LOCKS, "{report}");
    assert!(!left.iter().any(|s| s.1 == "J_Sec_Hair1_02"), "{left:?}");
    // The others keep their numbers, so a second drop names the same locks.
    assert_eq!(left.last().unwrap().0, vroid_fixture::LOCKS as u64);
    let triangles: usize = crate::strands::strands(&glb).iter().map(|s| s.triangles.len()).sum();
    assert_eq!(triangles, 7 * 16 * 2 + 6 * 12, "only one lock went");
    let error = loads("toomany", Options::default(), "drop_hair = [8]\n").err().unwrap();
    assert!(error.contains("no strand 8") && error.contains("has 8"), "{error}");
}

/// The strands are numbered on the sheet, under the face.
#[test]
fn the_sheet_numbers_the_strands() {
    let directory = scratch("sheet");
    let toml = vroid_fixture::write(&directory, "sheet", Options::default(), "");
    let out = directory.join("out");
    crate::build_with(&toml, &out, true).unwrap();
    let sheet = crate::matching::decode_png(&std::fs::read(out.join("sheet.sheet.png")).unwrap()).unwrap();
    assert_eq!(sheet.height, 2 * 720 + 4);
    // The strand row is drawn in the strand colours.
    let coloured = (724..sheet.height).flat_map(|y| (0..sheet.width).map(move |x| (x, y))).filter(|&(x, y)| sheet.get(x, y) == [230, 80, 70]).count();
    assert!(coloured > 500, "{coloured}");
    // 3: the flat preview is written beside it.
    assert!(out.join("sheet.flat.png").exists());
    std::fs::remove_dir_all(directory).ok();
}

/// 4: a shade colour whose multiplier turns the hue warns, a well chosen one does not.
#[test]
fn a_hair_shade_that_would_turn_mauve_is_warned_about() {
    let (glb, report) = built("mauve", Options::default(), "[hair]\ncolor = \"#d09868\"\nshade_color = \"#a06e4e\"\n");
    assert!(issue_codes(&report).contains(&"shade_hue_shift".to_string()), "{report}");
    let entry = report["colours"].as_array().unwrap().iter().find(|e| e["material"].as_str().unwrap().contains("HAIR")).unwrap();
    let multiplier: Vec<f64> = entry["shade_multiplier"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    assert!(multiplier[2] > multiplier[1], "the multiplier keeps blue over green: {multiplier:?}");
    assert_eq!(entry["_ShadeColor"], crate::basepaint::hex(shade_color_of(&glb, "HAIR")));
    let (_, report) = built("warm", Options::default(), "[hair]\ncolor = \"#d09868\"\nshade_color = \"#a0663a\"\n");
    assert!(!issue_codes(&report).contains(&"shade_hue_shift".to_string()), "{report}");
    assert!(crate::guide::text().contains("multiplier"));
}

/// 5: brow and lash colours baked into their textures on request.
#[test]
fn brow_and_lash_colours_can_be_baked() {
    let (plain, _) = built("factor", Options::default(), "[brows]\ncolor = \"#201418\"\n");
    assert_eq!(median_color(&images_of(&plain, "FaceBrow").0.unwrap()), [150, 120, 90], "without bake only the factor");
    let (baked, report) = built("baked", Options::default(), "bake = true\n[brows]\ncolor = \"#201418\"\n[eyes.lash]\ncolor = \"#1c1214\"\n");
    assert!(distance(median_color(&images_of(&baked, "FaceBrow").0.unwrap()), [0x20, 0x14, 0x18]) < 4.0);
    assert!(distance(median_color(&images_of(&baked, "FaceEyeline").0.unwrap()), [0x1c, 0x12, 0x14]) < 4.0);
    assert_eq!(shade_color_of(&baked, "FaceBrow"), [255; 3]);
    let entry = report["colours"].as_array().unwrap().iter().find(|e| e["material"].as_str().unwrap().contains("FaceBrow")).unwrap();
    assert_eq!(entry["baked"], true);
}

/// 6: `tip_color` grades each lock from its root to its tip.
#[test]
fn tip_colour_grades_the_locks_toward_their_tips() {
    let (glb, _) = built("tips", Options::default(), "[hair]\ncolor = \"#d8d4e4\"\ntip_color = \"#d878b8\"\n");
    let hair = images_of(&glb, "HAIR").0.unwrap();
    // Locks run down v in the texture: root rows at the top, tips at the bottom.
    let row = |v: f32| middle((0..hair.width).filter(|x| (*x as f32 / hair.width as f32) > 0.35 && (*x as f32 / hair.width as f32) < 0.85).map(|x| hair.get(x, (v * hair.height as f32) as usize)).collect());
    let (root, tip) = (row(0.05), row(0.97));
    assert!(distance(root, [0xd8, 0xd4, 0xe4]) < 25.0, "root {root:?}");
    assert!(distance(tip, [0xd8, 0x78, 0xb8]) < 30.0, "tip {tip:?}");
    // The cap, which swings on no chain, keeps the root colour.
    let cap = hair.get((0.07 * hair.width as f32) as usize, (0.07 * hair.height as f32) as usize);
    assert!(distance(cap, [0xd8, 0xd4, 0xe4]) < 40.0, "cap {cap:?}");
}

/// A UV triangle covers its own texels with barycentric weights that put each back where it is;
/// a sign slip once rasterised the triangle mirrored across an edge, which left stockings
/// striped on a real avatar.
#[test]
fn a_uv_triangle_covers_its_own_texels() {
    let uv = [glam::vec2(0.0, 0.0), glam::vec2(1.0, 0.0), glam::vec2(0.0, 1.0)];
    let mut count = 0;
    crate::basepaint::raster_uv(uv, 20, 20, |at, b| {
        let (x, y) = ((at % 20) as f32 + 0.5, (at / 20) as f32 + 0.5);
        assert!(x + y <= 20.0 + 1e-3, "texel {x},{y} outside");
        let back = uv[0] * b[0] + uv[1] * b[1] + uv[2] * b[2];
        assert!((back * 20.0 - glam::vec2(x, y)).length() < 1e-3, "{back} for {x},{y}");
        count += 1;
    });
    assert!((190..=210).contains(&count), "{count} texels");
}

/// A dense leg mesh on a 2048 texture, as a VRoid body has: thin triangles of both windings,
/// diagonals both ways, corners off the texel grid. Every texel inside the island is reached
/// with no help from the spreading that follows, or the stockings come out striped.
#[test]
fn a_dense_uv_mesh_on_a_real_size_texture_is_covered_completely() {
    let size = 2048;
    let (columns, rows) = (97, 151);
    let (left, top, right, bottom) = (0.0012f32, 0.5861f32, 0.2443f32, 0.8297f32);
    let at = |c: usize, r: usize| {
        let wobble = if c > 0 && c < columns && r > 0 && r < rows { ((c * 7 + r * 13) % 11) as f32 / 11.0 - 0.5 } else { 0.0 };
        glam::vec2(
            left + (right - left) * (c as f32 + 0.3 * wobble) / columns as f32,
            top + (bottom - top) * (r as f32 - 0.3 * wobble) / rows as f32,
        )
    };
    let mut hit = vec![false; size * size];
    for r in 0..rows {
        for c in 0..columns {
            let (a, b, d, e) = (at(c, r), at(c + 1, r), at(c, r + 1), at(c + 1, r + 1));
            let triangles = if (c + r) % 2 == 0 { [[a, b, e], [a, e, d]] } else { [[a, d, b], [b, d, e]] };
            for t in triangles {
                crate::basepaint::raster_uv(t, size, size, |i, _| hit[i] = true);
            }
        }
    }
    let (x0, x1) = ((left * size as f32).ceil() as usize, (right * size as f32).floor() as usize);
    let (y0, y1) = ((top * size as f32).ceil() as usize, (bottom * size as f32).floor() as usize);
    let total = (x1 - x0) * (y1 - y0);
    let missed: Vec<(usize, usize)> = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| !hit[y * size + x]).collect();
    assert!(missed.is_empty(), "{} of {total} texels missed, first {:?}", missed.len(), &missed[..missed.len().min(5)]);
}

/// B2 for a shader that reads only the main texture: the stockings become a cloth material of
/// their own whose `_ShadeColor` turns their main texture into the shade asked for; the skin's
/// shade stays as it was.
#[test]
fn stockings_can_be_a_material_of_their_own() {
    let extra = "[outfit.legwear]\ncolor = \"#8a8c90\"\nshade_color = \"#6a6c70\"\nshade_in = \"material\"\n";
    let (glb, report) = built("legmat", Options::default(), extra);
    let names: Vec<String> = glb.list("materials").iter().map(|m| m["name"].as_str().unwrap_or("").to_string()).collect();
    let legwear = names.iter().find(|n| n.contains("_Legwear_CLOTH")).unwrap_or_else(|| panic!("{names:?}"));
    assert!(!legwear.contains("_SKIN"), "{legwear}");
    assert_eq!(report["legwear"]["legwear_material"].as_str(), Some(legwear.as_str()), "{}", report["legwear"]);
    assert!(report["legwear"]["triangles_moved"].as_u64().unwrap() > 0);
    let (lit, shade) = images_of(&glb, "_Legwear_CLOTH");
    let lit = lit.unwrap();
    assert_eq!(shade.unwrap().pixels, lit.pixels, "shaded from its main texture");
    let stocking = middle(body_texels(&lit, |leg, h, _| leg && h < vroid_fixture::STOCKING_TOP - 0.05));
    assert!(distance(stocking, [0x8a, 0x8c, 0x90]) < 8.0, "lit {stocking:?}");
    let shaded = in_shade(stocking, shade_color_of(&glb, "_Legwear_CLOTH"));
    assert!(distance(shaded, [0x6a, 0x6c, 0x70]) < 8.0, "in shade {shaded:?}");
    // The skin keeps its shade colour and has no stocking shade texture.
    let original = vroid_fixture::build(Options::default());
    assert_eq!(shade_color_of(&glb, "Body_00_SKIN"), shade_color_of(&original, "Body_00_SKIN"));
    assert!(!glb.list("images").iter().any(|i| i["name"] == "legwear_shade"));
}

/// A white shirt that shows inside a navy vest in one texture stays white when the vest is
/// recoloured, while the vest's folds move with it.
#[test]
fn a_light_trim_keeps_its_colour_when_a_dark_cloth_is_recoloured() {
    let mut image = Image::new(100, 10, [0x39, 0x3c, 0x54]);
    for x in 0..20 {
        for y in 0..10 {
            image.put(x, y, [0xf2, 0xf4, 0xfc]);
        }
    }
    for y in 0..10 {
        image.put(50, y, [0x1d, 0x1e, 0x2c]);
    }
    let out = crate::basepaint::cloth_shifted(&image, [0x3b, 0x33, 0x30]);
    assert!(distance(out.get(5, 5), [0xf2, 0xf4, 0xfc]) < 6.0, "shirt {:?}", out.get(5, 5));
    assert!(distance(out.get(80, 5), [0x3b, 0x33, 0x30]) < 3.0, "vest {:?}", out.get(80, 5));
    let fold = out.get(50, 5);
    assert!(fold[0] >= fold[2], "a fold of the vest turns brown too: {fold:?}");
}

/// A trim of another colour in the same texture (a turtleneck in the sweater's texture) takes
/// its own colour, chosen by a colour near it, while the main cloth and other trims keep theirs.
#[test]
fn a_trim_takes_its_own_colour_and_only_the_one_named() {
    use crate::basepaint::{Trim, cloth_and_trim};
    let mut image = Image::new(100, 10, [0xc8, 0xcc, 0xe8]);
    for y in 0..10 {
        for x in 0..15 {
            image.put(x, y, [0x1c, 0x22, 0x44]);
        }
        for x in 15..25 {
            image.put(x, y, [0x30, 0x38, 0x60]);
        }
        for x in 90..100 {
            image.put(x, y, [0xd0, 0x20, 0x20]);
        }
    }
    let trim = Trim { color: [0x14, 0x14, 0x16], like: Some([0x1c, 0x22, 0x44]) };
    let out = cloth_and_trim(&image, Some([0xf4, 0xf2, 0xee]), Some(trim));
    assert!(distance(out.get(5, 5), [0x14, 0x14, 0x16]) < 8.0, "neck {:?}", out.get(5, 5));
    // A fold of the neck keeps its own lighter tone.
    assert!(out.get(20, 5)[1] > out.get(5, 5)[1], "{:?}", out.get(20, 5));
    assert!(distance(out.get(60, 5), [0xf4, 0xf2, 0xee]) < 3.0, "sweater {:?}", out.get(60, 5));
    assert!(distance(out.get(95, 5), [0xd0, 0x20, 0x20]) < 6.0, "the red stripe is another trim {:?}", out.get(95, 5));
    // Without `like`, every trim moves; without a main colour, the main cloth stays.
    let all = cloth_and_trim(&image, None, Some(Trim { color: [0x14, 0x14, 0x16], like: None }));
    assert!(distance(all.get(60, 5), [0xc8, 0xcc, 0xe8]) < 3.0);
    assert!(distance(all.get(95, 5), [0xd0, 0x20, 0x20]) > 30.0);
    // Through the file.
    let character = loads("trim", Options::default(), "[base.material.\"Tops\".trim]
color = \"#141416\"
like = \"#1c2244\"
").unwrap();
    let paint = &character.paint.materials[0];
    assert_eq!(paint.trim.unwrap().like, Some([0x1c, 0x22, 0x44]));
    assert!(loads("bad_trim", Options::default(), "[base.material.\"Tops\".trim]
like = \"#1c2244\"
").is_err());
}

/// Every image of the written file, by index.
fn all_images(glb: &Glb) -> Vec<Vec<u8>> {
    (0..glb.list("images").len()).map(|i| glb.image(i).to_vec()).collect()
}

/// The images drawn by materials whose name contains any of `parts`.
fn images_drawn_by(glb: &Glb, parts: &[&str]) -> Vec<usize> {
    let mut out = Vec::new();
    for (m, value) in glb.list("materials").iter().enumerate() {
        let name = value["name"].as_str().unwrap_or("");
        if !parts.iter().any(|p| name.contains(p)) {
            continue;
        }
        if let Some(t) = crate::base::main_texture(glb, m) {
            out.push(crate::base::image_of(glb, t));
        }
        for t in glb.json["extensions"]["VRM"]["materialProperties"][m]["textureProperties"].as_object().into_iter().flat_map(|o| o.values()) {
            if let Some(t) = t.as_u64() {
                out.push(crate::base::image_of(glb, t as usize));
            }
        }
    }
    out
}

/// Each face key repaints only the texture of the part it names; every other image of the file
/// keeps its bytes, and the report says what was done.
#[test]
fn each_face_key_changes_its_own_texture_and_nothing_else() {
    let (plain, _) = built("face_plain", Options::default(), "");
    let before = all_images(&plain);
    let cases: [(&str, &[&str], &str); 5] = [
        ("lash_weight = 1.0
lash_flick = 1.0
", &["FaceEyeline", "FaceEyelash"], "lash"),
        ("iris_ring = 1.0
", &["EyeIris"], "iris_ring"),
        ("brow_thickness = 0.5
", &["FaceBrow"], "brow_thickness"),
        ("mouth_length = 0.5
mouth_thickness = 0.6
", &["_Face_00_SKIN"], "mouth"),
        ("[eyes.highlight]
scale = 1.4
", &["EyeHighlight"], "highlight"),
    ];
    for (k, (extra, parts, entry)) in cases.into_iter().enumerate() {
        let (glb, report) = built(&format!("face_{k}"), Options::default(), extra);
        let after = all_images(&glb);
        assert_eq!(after.len(), before.len());
        let allowed = images_drawn_by(&glb, parts);
        for (i, (a, b)) in after.iter().zip(&before).enumerate() {
            if !allowed.contains(&i) {
                assert!(a == b, "`{extra}` changed image {i}, which {parts:?} do not draw");
            }
        }
        if entry == "highlight" {
            // The fixture has no EyeHighlight: said so, nothing painted.
            assert!(issue_codes(&report).contains(&"face_part_missing".to_string()), "{report}");
            continue;
        }
        assert!(report["face_paint"][entry].is_object() || report["face_paint"][entry].is_number(), "{entry}: {report}");
        if matches!(entry, "iris_ring" | "brow_thickness" | "mouth") {
            assert!(allowed.iter().any(|&i| after[i] != before[i]), "`{extra}` changed nothing");
        }
    }
    // With no face key the report has no face paint.
    let (_, report) = built("face_none", Options::default(), "");
    assert!(report["face_paint"].is_null());
}

/// The report lists the materials, numbered, with where on the figure each sits.
#[test]
fn the_report_maps_each_material_to_where_it_sits() {
    let (_, report) = built("map", Options::default(), "");
    let list = report["materials"].as_array().unwrap();
    let find = |part: &str| list.iter().find(|m| m["material"].as_str().unwrap().contains(part)).unwrap_or_else(|| panic!("{part}: {report}"));
    let (shoes, tops) = (find("Shoes"), find("Tops"));
    assert!(shoes["height_to"].as_f64().unwrap() < tops["height_from"].as_f64().unwrap(), "{shoes} {tops}");
    assert!(list.iter().all(|m| !m["material"].as_str().unwrap().contains("_EYE")));
    assert_eq!(list[0]["number"], 1);
}

/// A material shaded from a bluer texture of its own is shaded from its main texture once a
/// shade colour is given, so that a shader reading only the main texture times `_ShadeColor`
/// shows the colour asked for, as MToon does.
#[test]
fn a_shade_colour_is_written_against_the_main_texture() {
    let mut glb = vroid_fixture::build(Options::default());
    let m = glb.list("materials").iter().position(|v| v["name"].as_str().is_some_and(|n| n.contains("Tops"))).unwrap();
    let main = crate::base::main_texture(&glb, m).unwrap();
    let blue = Image::new(16, 16, [0x9a, 0xa8, 0xf0]);
    let view = glb.add_view(blue.png().unwrap(), None);
    let image = glb.push("images", serde_json::json!({ "name": "blue_shade", "bufferView": view, "mimeType": "image/png" }));
    let mut texture = glb.json["textures"][main].clone();
    texture["source"] = image.into();
    let texture = glb.push("textures", texture);
    glb.json["extensions"]["VRM"]["materialProperties"][m]["textureProperties"]["_ShadeTexture"] = texture.into();
    let c = loads("shadetex", Options::default(), "[base.material.\"Tops\"]\nshade_color = \"#c8b8a8\"\n").unwrap();
    let painted = crate::basepaint::recolour(&mut glb, &c).unwrap();
    let (lit, shade) = images_of(&glb, "Tops");
    assert_eq!(shade.unwrap().pixels, lit.as_ref().unwrap().pixels, "shaded from the main texture");
    let shaded = in_shade(median_color(&lit.unwrap()), shade_color_of(&glb, "Tops"));
    assert!(distance(shaded, [0xc8, 0xb8, 0xa8]) < 6.0, "top in shade {shaded:?}");
    let codes: Vec<&str> = painted.issues.iter().filter_map(|i| i["code"].as_str()).collect();
    assert!(!codes.contains(&"shade_hue_shift"), "{codes:?}");
}

/// Writes before and after pictures into `TAMETSUME_FIXTURE_OUT`: the fixture as it is, and
/// with `TAMETSUME_FIXTURE_EXTRA`, each as the sheet, the `--flat` preview and a toon render
/// of the whole figure with its shaded side toward the camera.
#[test]
#[ignore]
fn fixture_pictures() {
    let Ok(out) = std::env::var("TAMETSUME_FIXTURE_OUT") else { return };
    let directory = PathBuf::from(out);
    let extra = std::env::var("TAMETSUME_FIXTURE_EXTRA").unwrap_or_default().replace("\\n", "\n");
    let mouth = match std::env::var("TAMETSUME_FIXTURE_MOUTH").as_deref() {
        Ok("line") => Mouth::Line,
        Ok("none") => Mouth::None,
        _ => Mouth::Red,
    };
    for (name, extra) in [("before", ""), ("after", extra.as_str())] {
        let toml = vroid_fixture::write(&directory.join("in"), name, Options { mouth, face_mouth: true }, extra);
        let built = crate::build_with(&toml, &directory, true).unwrap();
        std::fs::write(directory.join(format!("{name}.report.pretty.json")), serde_json::to_string_pretty(&built.report).unwrap()).unwrap();
        toon(&built.model, &directory.join(format!("{name}.toon.png")));
    }
}

/// Builds each `[base]` file named in `TAMETSUME_REAL` (separated by `;`) into
/// `TAMETSUME_REAL_OUT` and pictures it as a game draws it: from above at about 60 pixels tall
/// (shown also enlarged four times, pixel for pixel), and close up from the waist, shaded side
/// toward the camera. For checking a recolour on a real avatar, which no test may ship.
#[test]
#[ignore]
fn real_model_pictures() {
    let (Ok(files), Ok(out)) = (std::env::var("TAMETSUME_REAL"), std::env::var("TAMETSUME_REAL_OUT")) else { return };
    let directory = PathBuf::from(out);
    for file in files.split(';').filter(|f| !f.is_empty()) {
        let toml = PathBuf::from(file);
        let name = toml.file_stem().unwrap().to_string_lossy().into_owned();
        let built = crate::build_with(&toml, &directory, true).unwrap();
        std::fs::write(directory.join(format!("{name}.report.pretty.json")), serde_json::to_string_pretty(&built.report).unwrap()).unwrap();
        toon(&built.model, &directory.join(format!("{name}.toon.png")));
        game_and_close(&built.model, &directory.join(format!("{name}.game.png")));
    }
}

/// The game's camera, small and enlarged, beside a close-up of the upper body.
fn game_and_close(model: &crate::mesh::Model, path: &Path) {
    use crate::render::{Renderer, View};
    let (low, high) = model.primitives.iter().flat_map(|p| p.mesh.positions.iter().map(|q| q.y)).fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
    let tall = high - low;
    let renderer = Renderer::new(model);
    let light = (-60.0, 50.0);
    // From above and in front, as a top-down action game frames its characters.
    let (w, h) = (64, 80);
    let small = renderer.picture(&View { yaw: 25.0, pitch: 50.0, target: glam::vec3(0.0, low + tall * 0.5, 0.0), half: tall * 0.62, width: w, height: h, light });
    let scale = 4;
    let close = renderer.picture(&View { yaw: 30.0, pitch: 10.0, target: glam::vec3(0.0, low + tall * 0.72, 0.0), half: tall * 0.3, width: 640, height: h * scale, light });
    let mut image = Image::new(w + 8 + w * scale + 8 + 640, h * scale, [20, 20, 24]);
    image.blit(&small, 0, 0);
    for y in 0..h * scale {
        for x in 0..w * scale {
            image.put(w + 8 + x, y, small.get(x / scale, y / scale));
        }
    }
    image.blit(&close, w + 8 + w * scale + 8, 0);
    std::fs::write(path, image.png().unwrap()).unwrap();
}

/// The whole figure in the toon renderer, front and three-quarter, lit from one side so that
/// half of it is in shade.
fn toon(model: &crate::mesh::Model, path: &Path) {
    use crate::render::{Renderer, View};
    let (low, high) = model.primitives.iter().flat_map(|p| p.mesh.positions.iter().map(|q| q.y)).fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
    let renderer = Renderer::new(model);
    let mut image = Image::new(2 * 500 + 4, 1000, [20, 20, 24]);
    for (k, yaw) in [0.0f32, 30.0].into_iter().enumerate() {
        let view = View { target: glam::vec3(0.0, (low + high) / 2.0, 0.0), half: (high - low) / 2.0 * 1.04, light: (-75.0, 25.0), ..View::face(yaw, 500, 1000) };
        image.blit(&renderer.picture(&view), k * 504, 0);
    }
    std::fs::write(path, image.png().unwrap()).unwrap();
}

/// Builds each `[base]` file named in `TAMETSUME_REAL` (separated by `;`) into
/// `TAMETSUME_REAL_OUT` and pictures its face: a close-up from the front and from a little to
/// the side, and the game's camera from above with the figure about 70 pixels tall, beside it
/// four times enlarged. For checking face paint on a real avatar, which no test may ship.
#[test]
#[ignore]
fn real_face_pictures() {
    use crate::render::{Renderer, View};
    let (Ok(files), Ok(out)) = (std::env::var("TAMETSUME_REAL"), std::env::var("TAMETSUME_REAL_OUT")) else { return };
    let directory = PathBuf::from(out);
    for file in files.split(';').filter(|f| !f.is_empty()) {
        let toml = PathBuf::from(file);
        let name = toml.file_stem().unwrap().to_string_lossy().into_owned();
        let built = crate::build_with(&toml, &directory, false).unwrap();
        std::fs::write(directory.join(format!("{name}.report.pretty.json")), serde_json::to_string_pretty(&built.report).unwrap()).unwrap();
        let model = &built.model;
        let all = || model.primitives.iter().flat_map(|p| p.mesh.positions.iter());
        let (low, high) = all().fold((f32::MAX, f32::MIN), |(l, h), q| (l.min(q.y), h.max(q.y)));
        let tall = high - low;
        // The eyes: the lines over them are the face's only blended strokes high on the head.
        let face: Vec<glam::Vec3> = model
            .primitives
            .iter()
            .filter(|p| matches!(p.part, crate::mesh::Part::Face))
            .flat_map(|p| p.mesh.positions.iter().copied())
            .filter(|q| q.y > high - tall * 0.16)
            .collect();
        let (top, bottom) = face.iter().fold((f32::MIN, f32::MAX), |(t, b), q| (t.max(q.y), b.min(q.y)));
        let centre = glam::vec3(0.0, bottom + (top - bottom) * 0.42, 0.0);
        let renderer = Renderer::new(model);
        let light = (-40.0, 40.0);
        let size = 560;
        let mut image = Image::new(size * 2 + 8, size, [20, 20, 24]);
        for (k, yaw) in [0.0f32, 25.0].into_iter().enumerate() {
            let view = View { yaw, pitch: 0.0, target: centre, half: (top - bottom) * 0.42, width: size, height: size, light };
            image.blit(&renderer.picture(&view), k * (size + 8), 0);
        }
        std::fs::write(directory.join(format!("{name}.face.png")), image.png().unwrap()).unwrap();
        // The game's camera: the figure about 70 pixels tall.
        let (w, h) = (64, 84);
        let small = renderer.picture(&View { yaw: 20.0, pitch: 40.0, target: glam::vec3(0.0, low + tall * 0.5, 0.0), half: tall * 0.6, width: w, height: h, light });
        let scale = 4;
        let mut game = Image::new(w + 8 + w * scale, h * scale, [20, 20, 24]);
        game.blit(&small, 0, 0);
        for y in 0..h * scale {
            for x in 0..w * scale {
                game.put(w + 8 + x, y, small.get(x / scale, y / scale));
            }
        }
        std::fs::write(directory.join(format!("{name}.game.png")), game.png().unwrap()).unwrap();
    }
}
