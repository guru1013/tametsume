//! Triangle meshes and the model they add up to. Geometry is built in head heights
//! (chin at y = 0, face toward +Z, character's left toward +X) and scaled on export.

use glam::{Vec2, Vec3};
use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    /// Shading normals; deliberately not the geometric ones on the face and hair.
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    /// Outline width multiplier per vertex.
    pub outline: Vec<f32>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn push(&mut self, position: Vec3, uv: Vec2, outline: f32) -> u32 {
        self.positions.push(position);
        self.uvs.push(uv);
        self.outline.push(outline);
        self.normals.push(Vec3::Z);
        self.positions.len() as u32 - 1
    }

    /// A triangle, counter-clockwise seen from outside. Collapsed ones are dropped.
    pub fn tri(&mut self, a: u32, b: u32, c: u32) {
        let p = |i: u32| self.positions[i as usize];
        if (p(b) - p(a)).cross(p(c) - p(a)).length_squared() > 1e-14 {
            self.indices.extend([a, b, c]);
        }
    }

    pub fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    /// Join rows of `columns` vertices starting at `first`. Rows go up, columns go right as
    /// seen from outside.
    pub fn grid(&mut self, first: u32, rows: usize, columns: usize) {
        for r in 0..rows - 1 {
            for c in 0..columns - 1 {
                let at = |r: usize, c: usize| first + (r * columns + c) as u32;
                self.quad(at(r, c), at(r, c + 1), at(r + 1, c + 1), at(r + 1, c));
            }
        }
    }

    /// Area-weighted normals, shared by vertices at the same place so seams do not show.
    pub fn smooth_normals(&mut self) {
        let key = |p: Vec3| [p.x, p.y, p.z].map(|v| (v * 1e5).round() as i64);
        let mut sums: HashMap<[i64; 3], Vec3> = HashMap::new();
        for t in self.indices.chunks(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| self.positions[i as usize]);
            let normal = (b - a).cross(c - a);
            for p in [a, b, c] {
                *sums.entry(key(p)).or_default() += normal;
            }
        }
        for (normal, p) in self.normals.iter_mut().zip(&self.positions) {
            *normal = sums.get(&key(*p)).copied().unwrap_or(Vec3::Z).normalize_or(Vec3::Z);
        }
    }

    pub fn append(&mut self, other: &Mesh) {
        let first = self.positions.len() as u32;
        self.positions.extend(&other.positions);
        self.normals.extend(&other.normals);
        self.uvs.extend(&other.uvs);
        self.outline.extend(&other.outline);
        self.indices.extend(other.indices.iter().map(|i| i + first));
    }

    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }
}

/// An sRGB picture, RGBA8.
#[derive(Clone)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

impl Image {
    pub fn new(width: usize, height: usize, color: [u8; 3]) -> Self {
        let pixels = [color[0], color[1], color[2], 255].repeat(width * height);
        Image { width, height, pixels }
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }

    pub fn put(&mut self, x: usize, y: usize, color: [u8; 3]) {
        let i = (y * self.width + x) * 4;
        self.pixels[i..i + 3].copy_from_slice(&color);
    }

    pub fn blit(&mut self, other: &Image, x: usize, y: usize) {
        for row in 0..other.height.min(self.height.saturating_sub(y)) {
            for column in 0..other.width.min(self.width.saturating_sub(x)) {
                self.put(x + column, y + row, other.get(column, row));
            }
        }
    }

    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&self.pixels).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    /// Half the size, averaged.
    pub fn half(&self) -> Image {
        let mut out = Image::new(self.width / 2, self.height / 2, [0; 3]);
        for y in 0..out.height {
            for x in 0..out.width {
                let mut sum = [0u32; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let c = self.get(x * 2 + dx, y * 2 + dy);
                    for k in 0..3 {
                        sum[k] += c[k] as u32;
                    }
                }
                out.put(x, y, sum.map(|s| ((s + 2) / 4) as u8));
            }
        }
        out
    }
}

/// What a surface is, so checks can ask what a pixel shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Face,
    Neck,
    Ear,
    Hair,
    Outfit,
}

#[derive(Clone, Copy, Default)]
pub enum Alpha {
    #[default]
    Opaque,
    /// Nothing is drawn where the lit texture's alpha is under this.
    Mask(f32),
    /// Mixed over what is behind by the lit texture's alpha.
    Blend,
}

/// What a surface needs beyond two textures; the generated model uses none of it.
#[derive(Clone, Copy)]
pub struct Surface {
    /// Linear factors on the lit and shade textures.
    pub tint: Vec3,
    pub shade_tint: Vec3,
    pub alpha: Alpha,
    /// Draw order, low first.
    pub queue: i32,
    /// Shading `(toony, shift)` of this surface, instead of the model's.
    pub toon: Option<(f32, f32)>,
    /// A texture and linear factor added on top.
    pub glow: Option<(usize, Vec3)>,
    /// Drawn over hair that lies at most this many metres (`Model::scale` units) in front of it (eyes and brows seen
    /// through a fringe, as anime games draw them); 0 for none.
    pub over_hair: f32,
}

impl Default for Surface {
    fn default() -> Self {
        Surface { tint: Vec3::ONE, shade_tint: Vec3::ONE, alpha: Alpha::Opaque, queue: 2000, toon: None, glow: None, over_hair: 0.0 }
    }
}

#[derive(Clone, Copy)]
pub struct Material {
    pub name: &'static str,
    /// Texture indices into `Model::textures`.
    pub lit: usize,
    pub shade: usize,
    pub outline_color: [u8; 3],
    /// Head heights.
    pub outline_width: f32,
    pub double_sided: bool,
    /// Width-multiplier texture for the outline (green channel), if any.
    pub outline_mask: Option<usize>,
    pub surface: Surface,
}

pub struct Primitive {
    pub part: Part,
    /// Which piece of that part, such as `front` hair.
    pub group: &'static str,
    pub mesh: Mesh,
    pub material: usize,
}

pub struct Model {
    pub primitives: Vec<Primitive>,
    /// Morph targets by name. A `[base]` avatar keeps its own in the file instead.
    pub expressions: Vec<crate::expressions::Expression>,
    pub materials: Vec<Material>,
    pub textures: Vec<(&'static str, Image)>,
    pub toony: f32,
    pub shift: f32,
    /// Metres per unit.
    pub scale: f32,
}

impl Model {
    pub fn triangles(&self) -> usize {
        self.primitives.iter().map(|p| p.mesh.triangles()).sum()
    }

    /// Add `weight` of a named expression to the vertices; false if there is none of that name.
    pub fn express(&mut self, name: &str, weight: f32) -> bool {
        let Some(e) = self.expressions.iter().find(|e| e.name == name) else { return false };
        for (primitive, offsets) in &e.targets {
            for (p, d) in self.primitives[*primitive].mesh.positions.iter_mut().zip(offsets) {
                *p += *d * weight;
            }
        }
        true
    }
}
