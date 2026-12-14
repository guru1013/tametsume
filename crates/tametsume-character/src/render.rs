//! A CPU rasteriser that shades as MToon does: depth buffer, a hard two-tone step between the
//! lit and shade textures, and inverted-hull outlines along the exported normals.

use crate::head::Head;
use crate::mesh::{Alpha, Image, Model, Part, Primitive};
use glam::{Mat3, Vec2, Vec3, Vec4, Vec4Swizzles, vec2, vec3};

#[derive(Clone, Copy)]
pub struct View {
    /// Degrees the camera turns toward the character's left; 0 faces them.
    pub yaw: f32,
    /// Degrees the camera looks down from.
    pub pitch: f32,
    pub target: Vec3,
    /// Half the height shown at the target, in head heights.
    pub half: f32,
    pub width: usize,
    pub height: usize,
    /// Direction the light comes from, as degrees around and above, relative to the camera.
    pub light: (f32, f32),
}

impl View {
    pub fn face(yaw: f32, width: usize, height: usize) -> View {
        View { yaw, pitch: 0.0, target: vec3(0.0, 0.41, 0.0), half: 0.76, width, height, light: (-28.0, 30.0) }
    }

    /// A square view that puts the chin on pixel `chin` and makes the height from eye to chin
    /// `span` pixels, so a render lies over a drawing.
    pub fn framed(head: &Head, yaw: f32, pitch: f32, size: usize, chin: (f32, f32), span: f32) -> View {
        let layout = head.layout();
        let point = head.posed(vec3(0.0, layout.chin_y, head.surface(0.0, 0.012).z));
        View::framed_at(point, layout.eye_y - layout.chin_y, yaw, pitch, size, chin, span)
    }

    /// The same for any model: where its chin is, and how far the eyes are above it.
    pub fn framed_at(point: Vec3, eye_to_chin: f32, yaw: f32, pitch: f32, size: usize, chin: (f32, f32), span: f32) -> View {
        let scale = span / eye_to_chin;
        let offset = vec3((chin.0 - size as f32 / 2.0) / scale, (size as f32 / 2.0 - chin.1) / scale, 0.0);
        let target = point - camera(yaw, pitch).transpose() * offset;
        View { yaw, pitch, target, half: size as f32 / 2.0 / scale, width: size, height: size, light: (-28.0, 30.0) }
    }
}

/// What a pixel shows, for the checks.
#[derive(Clone, Copy)]
pub struct Pixel {
    pub part: Option<Part>,
    pub group: &'static str,
    /// Texture coordinate, and model position.
    pub uv: Vec2,
    pub at: Vec3,
    /// 0 fully shaded to 1 fully lit.
    pub lit: f32,
}

pub struct Frame {
    pub image: Image,
    pub pixels: Vec<Pixel>,
}

/// Distance of the camera, in head heights: a long lens, as character viewers use.
const DISTANCE: f32 = 8.0;

fn to_linear(v: u8) -> f32 {
    let c = v as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u8
}

struct Texture {
    width: usize,
    height: usize,
    linear: Vec<Vec4>,
}

impl Texture {
    fn new(image: &Image) -> Self {
        let linear = image
            .pixels
            .chunks(4)
            .map(|p| Vec4::new(to_linear(p[0]), to_linear(p[1]), to_linear(p[2]), p[3] as f32 / 255.0))
            .collect();
        Texture { width: image.width, height: image.height, linear }
    }

    /// Bilinear; wraps around in u, clamps in v.
    fn sample(&self, uv: Vec2) -> Vec4 {
        let x = uv.x.rem_euclid(1.0) * self.width as f32 - 0.5;
        let y = (uv.y.clamp(0.0, 1.0) * self.height as f32 - 0.5).max(0.0);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let column = |i: isize| i.rem_euclid(self.width as isize) as usize;
        let (x0, x1) = (column(x.floor() as isize), column(x.floor() as isize + 1));
        let (y0, y1) = ((y as usize).min(self.height - 1), (y as usize + 1).min(self.height - 1));
        let at = |x: usize, y: usize| self.linear[y * self.width + x];
        at(x0, y0).lerp(at(x1, y0), fx).lerp(at(x0, y1).lerp(at(x1, y1), fx), fy)
    }
}

struct Corner {
    screen: Vec2,
    /// One over depth.
    w: f32,
    uv: Vec2,
    normal: Vec3,
    at: Vec3,
}

/// Visit every covered pixel of a triangle with perspective-correct weights.
fn raster(corners: &[Corner; 3], width: usize, height: usize, mut visit: impl FnMut(usize, [f32; 3], f32)) {
    let p = [corners[0].screen, corners[1].screen, corners[2].screen];
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let low = p[0].min(p[1]).min(p[2]).max(Vec2::ZERO);
    let high = p[0].max(p[1]).max(p[2]).min(vec2(width as f32 - 1.0, height as f32 - 1.0));
    if low.x > high.x || low.y > high.y {
        return;
    }
    for y in low.y as usize..=high.y as usize {
        for x in low.x as usize..=high.x as usize {
            let s = vec2(x as f32 + 0.5, y as f32 + 0.5);
            let b = [
                (p[2] - p[1]).perp_dot(s - p[1]) / area,
                (p[0] - p[2]).perp_dot(s - p[2]) / area,
                (p[1] - p[0]).perp_dot(s - p[0]) / area,
            ];
            if b.iter().any(|b| *b < -1e-5) {
                continue;
            }
            let w = b[0] * corners[0].w + b[1] * corners[1].w + b[2] * corners[2].w;
            let weights = [b[0] * corners[0].w / w, b[1] * corners[1].w / w, b[2] * corners[2].w / w];
            visit(y * width + x, weights, w);
        }
    }
}

/// World to camera.
pub(crate) fn camera(yaw: f32, pitch: f32) -> Mat3 {
    Mat3::from_rotation_x(pitch.to_radians()) * Mat3::from_rotation_y(-yaw.to_radians())
}

pub struct Renderer<'a> {
    model: &'a Model,
    textures: Vec<Texture>,
}

impl<'a> Renderer<'a> {
    pub fn new(model: &'a Model) -> Self {
        Renderer { model, textures: model.textures.iter().map(|(_, i)| Texture::new(i)).collect() }
    }

    pub fn draw(&self, view: &View, keep: impl Fn(&Primitive) -> bool, outlines: bool) -> Frame {
        let model = self.model;
        let (width, height) = (view.width, view.height);
        let camera = camera(view.yaw, view.pitch);
        let focal = height as f32 / 2.0 / view.half * DISTANCE;
        let project = |p: Vec3| {
            let q = camera * (p - view.target);
            let depth = (DISTANCE - q.z).max(0.1);
            (vec2(width as f32 / 2.0 + q.x * focal / depth, height as f32 / 2.0 - q.y * focal / depth), 1.0 / depth)
        };
        // The light turns with the camera, so each view shows the same lighting set-up.
        let (around, above) = (view.light.0.to_radians(), view.light.1.to_radians());
        let light = camera.transpose() * vec3(around.sin() * above.cos(), above.sin(), around.cos() * above.cos());

        let mut color: Vec<[u8; 3]> = (0..width * height)
            .map(|i| {
                let k = (i / width) as f32 / height as f32;
                [(206.0 - 22.0 * k) as u8, (210.0 - 24.0 * k) as u8, (220.0 - 22.0 * k) as u8]
            })
            .collect();
        let mut depth = vec![0.0f32; width * height];
        let empty = Pixel { part: None, group: "", uv: Vec2::ZERO, at: Vec3::ZERO, lit: 0.0 };
        let mut pixels = vec![empty; width * height];

        // See-through surfaces go last, so there is something behind them to mix with.
        let mut order: Vec<&Primitive> = model.primitives.iter().filter(|p| keep(p)).collect();
        order.sort_by_key(|p| {
            let surface = &model.materials[p.material].surface;
            (matches!(surface.alpha, Alpha::Blend), surface.queue)
        });
        for primitive in order {
            let material = &model.materials[primitive.material];
            let surface = material.surface;
            let (toony, shift) = surface.toon.unwrap_or((model.toony, model.shift));
            let mesh = &primitive.mesh;
            let (lit_map, shade_map) = (&self.textures[material.lit], &self.textures[material.shade]);
            let corner = |i: u32, offset: f32| {
                let i = i as usize;
                let at = mesh.positions[i] + mesh.normals[i] * offset * mesh.outline[i];
                let (screen, w) = project(at);
                Corner { screen, w, uv: mesh.uvs[i], normal: mesh.normals[i], at }
            };
            for t in mesh.indices.chunks(3) {
                let corners = [corner(t[0], 0.0), corner(t[1], 0.0), corner(t[2], 0.0)];
                // Screen y points down, so an outward face winds negative.
                let area = (corners[1].screen - corners[0].screen).perp_dot(corners[2].screen - corners[0].screen);
                let front = area < 0.0;
                if front || material.double_sided {
                    raster(&corners, width, height, |i, b, w| {
                        // Hair a little in front does not hide a surface drawn over it.
                        let through = surface.over_hair > 0.0 && pixels[i].part == Some(Part::Hair) && (1.0 / w - 1.0 / depth[i]) * model.scale < surface.over_hair;
                        if w <= depth[i] && !through {
                            return;
                        }
                        let uv = corners[0].uv * b[0] + corners[1].uv * b[1] + corners[2].uv * b[2];
                        let mut n = (corners[0].normal * b[0] + corners[1].normal * b[1] + corners[2].normal * b[2])
                            .normalize_or(Vec3::Z);
                        if !front {
                            n = -n;
                        }
                        let low = -1.0 + toony;
                        let high = (1.0 - toony).max(low + 1e-3);
                        let k = ((n.dot(light) + shift - low) / (high - low)).clamp(0.0, 1.0);
                        let lit = lit_map.sample(uv);
                        let alpha = match surface.alpha {
                            Alpha::Opaque => 1.0,
                            Alpha::Mask(cut) if lit.w < cut => return,
                            Alpha::Mask(_) => 1.0,
                            Alpha::Blend if lit.w < 0.004 => return,
                            Alpha::Blend => lit.w,
                        };
                        let mut c = (shade_map.sample(uv).xyz() * surface.shade_tint).lerp(lit.xyz() * surface.tint, k);
                        if let Some((map, factor)) = surface.glow {
                            c += self.textures[map].sample(uv).xyz() * factor;
                        }
                        if alpha < 1.0 {
                            let behind = vec3(to_linear(color[i][0]), to_linear(color[i][1]), to_linear(color[i][2]));
                            c = behind.lerp(c, alpha);
                        }
                        color[i] = [to_srgb(c.x), to_srgb(c.y), to_srgb(c.z)];
                        if alpha > 0.5 || !matches!(surface.alpha, Alpha::Blend) {
                            depth[i] = w;
                            let at = corners[0].at * b[0] + corners[1].at * b[1] + corners[2].at * b[2];
                            pixels[i] = Pixel { part: Some(primitive.part), group: primitive.group, uv, at, lit: k };
                        }
                    });
                }
                if outlines && material.outline_width > 0.0 {
                    let hull = [
                        corner(t[0], material.outline_width),
                        corner(t[1], material.outline_width),
                        corner(t[2], material.outline_width),
                    ];
                    let area = (hull[1].screen - hull[0].screen).perp_dot(hull[2].screen - hull[0].screen);
                    if area > 0.0 && t.iter().any(|&i| mesh.outline[i as usize] > 0.05) {
                        raster(&hull, width, height, |i, b, w| {
                            // No line round what the texture cuts away.
                            if let Alpha::Mask(cut) = surface.alpha {
                                let uv = hull[0].uv * b[0] + hull[1].uv * b[1] + hull[2].uv * b[2];
                                if lit_map.sample(uv).w < cut {
                                    return;
                                }
                            }
                            // Pushed slightly back, so a line never covers its own surface.
                            let w = w * (1.0 - 0.0006);
                            if w > depth[i] {
                                depth[i] = w;
                                color[i] = material.outline_color;
                                pixels[i] = Pixel { group: "outline", ..empty };
                            }
                        });
                    }
                }
            }
        }
        let mut image = Image::new(width, height, [0; 3]);
        for (i, c) in color.iter().enumerate() {
            image.put(i % width, i / width, *c);
        }
        Frame { image, pixels }
    }

    /// Everything, drawn at three times the size and averaged down.
    pub fn picture(&self, view: &View) -> Image {
        let big = View { width: view.width * 3, height: view.height * 3, ..*view };
        let frame = self.draw(&big, |_| true, true);
        let mut out = Image::new(view.width, view.height, [0; 3]);
        for y in 0..view.height {
            for x in 0..view.width {
                let mut sum = [0u32; 3];
                for dy in 0..3 {
                    for dx in 0..3 {
                        let c = frame.image.get(x * 3 + dx, y * 3 + dy);
                        for k in 0..3 {
                            sum[k] += c[k] as u32;
                        }
                    }
                }
                out.put(x, y, sum.map(|s| ((s + 4) / 9) as u8));
            }
        }
        out
    }
}

#[cfg(test)]
mod over_hair_tests {
    use super::*;
    use crate::mesh::{Material, Mesh, Surface};

    fn square(z: f32, part: Part, material: usize) -> Primitive {
        let mut mesh = Mesh::default();
        for (x, y) in [(-0.2, -0.2), (0.2, -0.2), (0.2, 0.2), (-0.2, 0.2)] {
            let v = mesh.push(vec3(x, y, z), vec2(0.5, 0.5), 0.0);
            mesh.normals[v as usize] = Vec3::Z;
        }
        mesh.indices.extend([0, 2, 1, 0, 3, 2]);
        Primitive { part, group: "test", mesh, material }
    }

    fn colour(rgb: [u8; 3], over_hair: f32) -> (Image, Material) {
        let material = Material { name: "test", lit: 0, shade: 0, outline_color: [0; 3], outline_width: 0.0, double_sided: true, outline_mask: None, surface: Surface { over_hair, toon: Some((1.0, 1.0)), ..Surface::default() } };
        (Image::new(2, 2, rgb), material)
    }

    /// The centre pixel, with the face square at z 0 and the hair square `gap` metres in front.
    fn seen(over_hair: f32, gap: f32) -> [u8; 3] {
        let (face_tex, mut face) = colour([255, 0, 0], over_hair);
        let (hair_tex, mut hair) = colour([0, 0, 255], 0.0);
        face.lit = 0;
        face.shade = 0;
        hair.lit = 1;
        hair.shade = 1;
        let model = Model {
            primitives: vec![square(gap, Part::Hair, 1), square(0.0, Part::Face, 0)],
            expressions: Vec::new(),
            materials: vec![face, hair],
            textures: vec![("face", face_tex), ("hair", hair_tex)],
            toony: 1.0,
            shift: 0.0,
            scale: 1.0,
        };
        let view = View { yaw: 0.0, pitch: 0.0, target: Vec3::ZERO, half: 1.0, width: 32, height: 32, light: (0.0, 0.0) };
        Renderer::new(&model).draw(&view, |_| true, false).image.get(16, 16)
    }

    #[test]
    fn eyes_marked_over_hair_show_through_a_fringe_close_in_front_and_not_through_hair_further_off() {
        let red = |c: [u8; 3]| c[0] > 200 && c[2] < 50;
        // Not marked: the hair in front hides it.
        assert!(!red(seen(0.0, 0.03)));
        // Marked: a fringe 3 cm in front does not hide it, hair 20 cm in front still does.
        assert!(red(seen(0.05, 0.03)));
        assert!(!red(seen(0.05, 0.2)));
    }
}
