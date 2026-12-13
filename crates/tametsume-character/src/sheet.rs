//! The review sheet: the face from four sides, under five lights, and small and large.

use crate::head::{Head, Layout};
use crate::mesh::{Image, Model, Part, Primitive};
use crate::registry::Character;
use crate::render::{Renderer, View};
use crate::curve::smooth;
use glam::vec3;

/// 5x7 capitals and digits, one row per byte, five bits each.
const FONT: &[(char, [u8; 7])] = &[
    ('0', [14, 17, 19, 21, 25, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]),
    ('2', [14, 17, 1, 2, 4, 8, 31]),
    ('3', [30, 1, 1, 14, 1, 1, 30]),
    ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]),
    ('6', [6, 8, 16, 30, 17, 17, 14]),
    ('7', [31, 1, 2, 4, 8, 8, 8]),
    ('8', [14, 17, 17, 14, 17, 17, 14]),
    ('9', [14, 17, 17, 15, 1, 2, 12]),
    ('A', [14, 17, 17, 31, 17, 17, 17]),
    ('B', [30, 17, 17, 30, 17, 17, 30]),
    ('C', [14, 17, 16, 16, 16, 17, 14]),
    ('D', [30, 17, 17, 17, 17, 17, 30]),
    ('E', [31, 16, 16, 30, 16, 16, 31]),
    ('F', [31, 16, 16, 30, 16, 16, 16]),
    ('G', [14, 17, 16, 23, 17, 17, 15]),
    ('H', [17, 17, 17, 31, 17, 17, 17]),
    ('I', [14, 4, 4, 4, 4, 4, 14]),
    ('K', [17, 18, 20, 24, 20, 18, 17]),
    ('L', [16, 16, 16, 16, 16, 16, 31]),
    ('M', [17, 27, 21, 21, 17, 17, 17]),
    ('N', [17, 25, 21, 19, 17, 17, 17]),
    ('O', [14, 17, 17, 17, 17, 17, 14]),
    ('P', [30, 17, 17, 30, 16, 16, 16]),
    ('R', [30, 17, 17, 30, 20, 18, 17]),
    ('S', [15, 16, 16, 14, 1, 1, 30]),
    ('T', [31, 4, 4, 4, 4, 4, 4]),
    ('U', [17, 17, 17, 17, 17, 17, 14]),
    ('V', [17, 17, 17, 17, 17, 10, 4]),
    ('W', [17, 17, 17, 21, 21, 21, 10]),
    ('Y', [17, 17, 10, 4, 4, 4, 4]),
    ('J', [7, 2, 2, 2, 2, 18, 12]),
    ('Q', [14, 17, 17, 17, 21, 18, 13]),
    ('X', [17, 17, 10, 4, 10, 17, 17]),
    ('Z', [31, 1, 2, 4, 8, 16, 31]),
    ('-', [0, 0, 0, 31, 0, 0, 0]),
    ('.', [0, 0, 0, 0, 0, 12, 12]),
    (' ', [0; 7]),
];

pub fn label(image: &mut Image, x: usize, y: usize, text: &str) {
    for (i, ch) in text.chars().enumerate() {
        let Some((_, rows)) = FONT.iter().find(|(c, _)| *c == ch) else { continue };
        for (row, bits) in rows.iter().enumerate() {
            for column in 0..5 {
                if bits & (16 >> column) != 0 {
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (px, py) = (x + i * 12 + column * 2 + dx, y + row * 2 + dy);
                        if px < image.width && py < image.height {
                            image.put(px, py, [40, 44, 60]);
                        }
                    }
                }
            }
        }
    }
}

/// The lights of the middle row: around and above the camera, the camera's turn, and the label.
/// The checks look at the face under these same lights.
pub const LIGHTS: [((f32, f32), f32, &str); 5] = [
    ((-90.0, 10.0), 20.0, "LIGHT LEFT"),
    ((-45.0, 20.0), 20.0, "LIGHT 45 LEFT"),
    ((0.0, 10.0), 20.0, "LIGHT FRONT"),
    ((55.0, 20.0), -30.0, "LIGHT RIGHT"),
    ((0.0, 70.0), 20.0, "LIGHT TOP"),
];

/// The game-distance thumbnails: height of the face picture in pixels, turned 25 degrees and
/// seen from 15 degrees above.
pub const DISTANT: [usize; 3] = [150, 80, 44];

pub fn distant_view(size: usize) -> View {
    View { pitch: 15.0, half: 0.80, ..View::face(25.0, size, size * 5 / 4) }
}

const WIDTH: usize = 1920;
const TOP: usize = 620;
const MIDDLE: usize = 440;
const BOTTOM: usize = 440;
/// Two rows of expressions: from the front and turned 30 degrees.
const EXPRESSION: usize = 300;

/// The expressions on the sheet, with their labels. `None` is the resting face.
pub const EXPRESSIONS: [(Option<&str>, &str); 7] = [
    (None, "NEUTRAL"),
    (Some("happy"), "HAPPY"),
    (Some("angry"), "ANGRY"),
    (Some("sad"), "SAD"),
    (Some("surprised"), "SURPRISED"),
    (Some("aa"), "AA"),
    (Some("blink"), "BLINK"),
];

/// A copy of `model` wearing expression `name` in full; the copy has no morph targets.
pub fn wearing(model: &Model, name: &str) -> Option<Model> {
    Some(worn(model, model.expressions.iter().find(|e| e.name == name)?))
}

/// A copy of `model` wearing `e` in full.
pub fn worn(model: &Model, e: &crate::expressions::Expression) -> Model {
    worn_at(model, e, 1.0)
}

/// The same at part weight, as a player blends it in.
pub fn worn_at(model: &Model, e: &crate::expressions::Expression, weight: f32) -> Model {
    worn_mix(model, &[(e, weight)])
}

/// Several expressions at once, each at its weight, added as a game adds morph targets.
pub fn worn_mix(model: &Model, mix: &[(&crate::expressions::Expression, f32)]) -> Model {
    let mut primitives: Vec<Primitive> = model
        .primitives
        .iter()
        .map(|p| Primitive { part: p.part, group: p.group, mesh: p.mesh.clone(), material: p.material })
        .collect();
    for (e, weight) in mix {
        for (index, offsets) in &e.targets {
            for (p, d) in primitives[*index].mesh.positions.iter_mut().zip(offsets) {
                *p += *d * *weight;
            }
        }
    }
    Model {
        primitives,
        expressions: Vec::new(),
        materials: model.materials.clone(),
        textures: model.textures.clone(),
        toony: model.toony,
        shift: model.shift,
        scale: model.scale,
    }
}

/// The face from the brows to the chin, for an expression cell.
pub fn expression_view(c: &Character, yaw: f32, width: usize, height: usize) -> View {
    let layout = Head::new(c).layout();
    let middle = (layout.brow_y + 0.04 + layout.chin_y - 0.03) / 2.0;
    View { target: vec3(0.0, middle, 0.0), half: 0.36, ..View::face(yaw, width, height) }
}

/// The face seen through the hair: where a lock hangs in front of the face (the front of the
/// head below the brows), the face shows through it at 70%, its outline included, so a profile
/// behind a side lock can be judged. The skull behind stays covered.
pub fn through_hair(renderer: &Renderer, view: &View, layout: &Layout) -> Image {
    let big = View { width: view.width * 3, height: view.height * 3, ..*view };
    let all = renderer.draw(&big, |_| true, true);
    let face = renderer.draw(&big, |p| p.part != Part::Hair, true);
    let mut out = Image::new(view.width, view.height, [0; 3]);
    for y in 0..view.height {
        for x in 0..view.width {
            let mut sum = [0.0f32; 3];
            for (dx, dy) in (0..9).map(|k| (k % 3, k / 3)) {
                let (bx, by) = (x * 3 + dx, y * 3 + dy);
                let i = by * big.width + bx;
                let (a, f) = (all.image.get(bx, by), face.image.get(bx, by));
                let under = &face.pixels[i];
                // Faded out toward the skull and the brows, so no hard window shows.
                let show = if all.pixels[i].part == Some(Part::Hair) && under.part == Some(Part::Face) {
                    0.7 * smooth(0.0, 0.12, under.at.z) * smooth(layout.brow_y, layout.brow_y - 0.08, under.at.y)
                } else {
                    0.0
                };
                for k in 0..3 {
                    sum[k] += (1.0 - show) * a[k] as f32 + show * f[k] as f32;
                }
            }
            out.put(x, y, sum.map(|v| (v / 9.0 + 0.5) as u8));
        }
    }
    out
}

pub fn render(c: &Character, model: &Model) -> Image {
    let head = Head::new(c);
    let layout = head.layout();
    let renderer = Renderer::new(model);
    let expressive = !model.expressions.is_empty();
    let rows = if expressive { 2 * EXPRESSION } else { 0 };
    let mut sheet = Image::new(WIDTH, TOP + MIDDLE + BOTTOM + rows, [255; 3]);
    let mut cells: Vec<(View, usize, usize, &str)> = Vec::new();
    let mut cell = |view: View, x: usize, y: usize, text: &'static str| cells.push((view, x, y, text));

    // The face from the front round to the side.
    for (i, (yaw, text)) in [(0.0, "FRONT"), (30.0, "30"), (45.0, "45"), (90.0, "SIDE 90")].into_iter().enumerate() {
        cell(View::face(yaw, 478, TOP - 2), i * 480, 0, text);
    }
    // The same face as the light moves.
    for (i, (light, yaw, text)) in LIGHTS.into_iter().enumerate() {
        let view = View { light, half: 0.60, ..View::face(yaw, 382, MIDDLE - 2) };
        cell(view, i * 384, TOP, text);
    }
    let y = TOP + MIDDLE;
    // From behind and from above and behind.
    let whole = View { target: vec3(0.0, 0.32, 0.0), half: 0.92, ..View::face(180.0, 382, BOTTOM - 2) };
    cell(View { light: (-40.0, 40.0), ..whole }, 0, y, "BACK");
    cell(View { yaw: -135.0, pitch: 12.0, ..whole }, 384, y, "BACK 45");
    // The eyes, close.
    let eyes = View {
        target: vec3(0.0, layout.eye_y + 0.015, 0.33),
        half: 0.17,
        ..View::face(0.0, 766, 218)
    };
    cell(eyes, 768, y, "EYES");
    cell(View { yaw: 40.0, ..eyes }, 768, y + 220, "EYES 40");
    std::thread::scope(|scope| {
        let (renderer, layout) = (&renderer, &layout);
        let drawn: Vec<_> = cells
            .iter()
            .map(|&(view, x, y, text)| {
                scope.spawn(move || {
                    // In profile a side lock can hide the line of nose, lips and chin.
                    let mut picture = if text == "SIDE 90" { through_hair(renderer, &view, layout) } else { renderer.picture(&view) };
                    label(&mut picture, 10, 10, text);
                    (picture, x, y)
                })
            })
            .collect();
        for handle in drawn {
            let (picture, x, y) = handle.join().expect("drawing a sheet cell");
            sheet.blit(&picture, x, y);
        }
    });
    // As small as a game shows it.
    let mut distant = Image::new(382, BOTTOM - 2, [196, 199, 210]);
    for (i, size) in DISTANT.into_iter().enumerate() {
        distant.blit(&renderer.picture(&distant_view(size)), [20, 200, 305][i], 90 + i * 40);
    }
    label(&mut distant, 10, 10, "GAME DISTANCE");
    sheet.blit(&distant, 1536, y);
    if expressive {
        let worn: Vec<(Option<Model>, &str)> =
            EXPRESSIONS.iter().map(|(name, text)| (name.and_then(|n| wearing(model, n)), *text)).collect();
        let width = WIDTH / EXPRESSIONS.len();
        std::thread::scope(|scope| {
            let mut drawn = Vec::new();
            for (i, (posed, text)) in worn.iter().enumerate() {
                for (row, yaw) in [0.0f32, 30.0].into_iter().enumerate() {
                    let view = expression_view(c, yaw, width - 2, EXPRESSION - 2);
                    let (x, y) = (i * width, TOP + MIDDLE + BOTTOM + row * EXPRESSION);
                    let renderer = &renderer;
                    drawn.push(scope.spawn(move || {
                        let mut picture = match posed {
                            Some(m) => Renderer::new(m).picture(&view),
                            None => renderer.picture(&view),
                        };
                        label(&mut picture, 10, 10, if row == 0 { text } else { "30" });
                        (picture, x, y)
                    }));
                }
            }
            for handle in drawn {
                let (picture, x, y) = handle.join().expect("drawing an expression cell");
                sheet.blit(&picture, x, y);
            }
        });
    }
    sheet
}
