//! Put the parts together.

use crate::mesh::{Material, Mesh, Model, Part, Primitive};
use crate::paint::{self, bytes, mix, rgb};
use crate::registry::Character;
use crate::sliders::Warp;
use crate::{bust, expressions, hair, head::Head};

/// The model with its expressions' morph targets, as it is exported. Working them out costs
/// far more than the model, so the many builds that only look at the resting face skip it.
pub fn build_expressive(c: &Character) -> Model {
    let mut model = build(c);
    if c.base.is_none() {
        model.expressions = expressions::build(c, &Head::new(c), &model.primitives);
    }
    model
}

pub fn build(c: &Character) -> Model {
    if c.base.is_some() {
        // The files were opened when the character was loaded.
        return crate::base::build(c).expect("a character's base files");
    }
    let head = Head::new(c);
    let layout = head.layout();
    let scale = c.num("style.head_height_m");
    let line = c.num("shading.outline_mm") / 1000.0 / scale;
    let groups = hair::build(c, &head);
    let fringe: Vec<&Mesh> =
        groups.iter().filter(|g| matches!(g.name, "front" | "side" | "strand")).map(|g| &g.mesh).collect();

    let darkened = |key: &str, toward: [f32; 3], t: f32| bytes(mix(rgb(c.color(key)), toward, t));
    let outfit = rgb(c.color("outfit.color"));
    let solid = |color: [f32; 3]| crate::mesh::Image::new(8, 8, bytes(color));

    let textures = vec![
        ("face", paint::face(c, &head, &fringe, false)),
        ("face_shade", paint::face(c, &head, &fringe, true)),
        ("hair", paint::hair(c, &head, false)),
        ("hair_shade", paint::hair(c, &head, true)),
        ("skin", paint::skin_sheet(c, &head, false)),
        ("skin_shade", paint::skin_sheet(c, &head, true)),
        ("outfit", solid(outfit)),
        ("outfit_shade", solid(mix(outfit, [0.05, 0.03, 0.12], 0.4))),
        ("face_outline", paint::face_outline(&head)),
        ("hair_outline", paint::hair_outline()),
        ("mouth", expressions::mouth_texture(c, false)),
        ("mouth_shade", expressions::mouth_texture(c, true)),
    ];
    let skin_line = darkened("skin.shade_color", [0.12, 0.03, 0.04], 0.80);
    let material = |name, lit, shade, outline_color, outline_width, double_sided, outline_mask| Material {
        name,
        lit,
        shade,
        outline_color,
        outline_width,
        double_sided,
        outline_mask,
        surface: Default::default(),
    };
    let materials = vec![
        material("face", 0, 1, skin_line, line, false, Some(8)),
        material("hair", 2, 3, darkened("hair.shade_color", [0.03, 0.01, 0.03], 0.72), line * 1.1, true, Some(9)),
        material("skin", 4, 5, skin_line, line * 0.9, false, None),
        material("outfit", 6, 7, bytes(mix(outfit, [0.0; 3], 0.65)), line, true, None),
        material("mouth", 10, 11, skin_line, 0.0, true, None),
    ];

    let warp = Warp::new(c);
    let primitive = |part, group, mut mesh: Mesh, material| {
        // The face was deformed as it was built.
        if part != Part::Face {
            warp.mesh(part, &mut mesh);
        }
        Primitive { part, group, mesh, material }
    };
    let mut primitives = vec![primitive(Part::Face, "head", head.mesh(), 0)];
    primitives.push(primitive(Part::Neck, "neck", bust::neck(c.num("face.neck_width")), 2));
    let mut ears = bust::ear(&head, &layout, 1.0);
    ears.append(&bust::ear(&head, &layout, -1.0));
    primitives.push(primitive(Part::Ear, "ears", ears, 2));
    primitives.push(primitive(Part::Outfit, "collar", bust::shoulders(c.num("face.neck_width")), 3));
    primitives.extend(groups.into_iter().map(|g| primitive(Part::Hair, g.name, g.mesh, 1)));
    let mouth = materials.len() - 1;
    primitives.push(primitive(Part::Face, "mouth", expressions::mouth_mesh(c, &head), mouth));

    let mut materials = materials;
    let over = c.num("eyes.over_hair");
    if over > 0.0 {
        // The eyes and brows again, a hair's breadth in front of the face, in a material drawn
        // over a fringe close in front: anime games draw them through the bangs.
        let eyes = [paint::Eye::new(c, &layout, 1.0), paint::Eye::new(c, &layout, -1.0)];
        let inside = |p: glam::Vec3| {
            p.z > 0.0 && eyes.iter().any(|e| {
                let d = glam::Vec2::new(p.x, p.y) - e.centre;
                d.x.abs() < 1.15 * e.width && d.y > -0.7 * e.height && d.y < 1.7 * e.height
            })
        };
        let face = &primitives[0].mesh;
        let mut mesh = Mesh::default();
        let mut remap = std::collections::HashMap::new();
        for t in face.indices.chunks(3) {
            if t.iter().all(|&i| inside(face.positions[i as usize])) {
                for &i in t {
                    let v = *remap.entry(i).or_insert_with(|| {
                        let k = i as usize;
                        let v = mesh.push(face.positions[k] + face.normals[k] * 0.0005, face.uvs[k], 0.0);
                        mesh.normals[v as usize] = face.normals[k];
                        v
                    });
                    mesh.indices.push(v);
                }
            }
        }
        if !mesh.indices.is_empty() {
            let mut m = materials[0];
            m.name = "eyes_over_hair";
            m.outline_width = 0.0;
            m.outline_mask = None;
            m.surface.queue = 2600;
            m.surface.over_hair = over;
            materials.push(m);
            primitives.push(Primitive { part: Part::Face, group: "eyes_over_hair", mesh, material: materials.len() - 1 });
        }
    }
    Model {
        primitives,
        expressions: Vec::new(),
        materials,
        textures,
        toony: c.num("shading.toony"),
        shift: c.num("shading.shift"),
        scale: scale * (1.0 + c.channel("body.scale")),
    }
}
