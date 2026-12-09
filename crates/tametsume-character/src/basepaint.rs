//! The colours of a `[base]` avatar: textures repainted and MToon colours written for what the
//! file gives, and a report of what each repainted material came to in numbers, so a game with
//! a shader of its own can compare them instead of pictures.
//!
//! MToon (VRM 0.x) draws a lit texel as `_MainTex x _Color` and a shaded one as
//! `_ShadeTexture x _ShadeColor`. A `shade_color` in the file is the colour the texture's
//! median should take in shade, so what is written is a multiplier: that colour over the
//! median, channel by channel in linear light.

use crate::base::{
    Prim, image_of, indices, iris_painted, light, linear, main_texture, median, named, primitives, shifted, smooth, srgb, tinted, triples,
    worlds,
};
use crate::glb::Glb;
use crate::matching::decode_png;
use crate::mesh::Image;
use crate::registry::{Character, parse_color};
use glam::{Vec2, vec2};
use serde_json::{Value, json};
use std::collections::HashSet;

/// Colours for the avatar's own materials.
#[derive(Clone, Debug, Default)]
pub struct Paint {
    /// Bake `brows.color` and `eyes.lash.color` into their textures instead of the material
    /// colour, which many toon shaders ignore when a texture is present.
    pub bake: bool,
    pub materials: Vec<MaterialPaint>,
}

/// `[base.material."<name>"]`: every material whose name contains `name`.
#[derive(Clone, Debug)]
pub struct MaterialPaint {
    pub name: String,
    pub color: Option<[u8; 3]>,
    pub shade_color: Option<[u8; 3]>,
    /// `[base.material."<name>".trim]`: the texture's other colours (a collar, a turtleneck, a
    /// stripe), which `color` keeps as they are.
    pub trim: Option<Trim>,
}

/// A colour for the trims of a texture, and optionally which trim, by a colour near it.
#[derive(Clone, Copy, Debug)]
pub struct Trim {
    pub color: [u8; 3],
    pub like: Option<[u8; 3]>,
}

pub fn parse_materials(value: &toml::Value) -> Result<Vec<MaterialPaint>, String> {
    let table = value.as_table().ok_or("`[base.material.\"<name>\"]` takes one table per material, named by (part of) its name")?;
    table
        .iter()
        .map(|(name, v)| {
            let fields = v.as_table().ok_or_else(|| format!("`[base.material.\"{name}\"]` must be a table with `color` and/or `shade_color`"))?;
            if name.is_empty() {
                return Err("`[base.material.\"\"]`: give (part of) a material name".into());
            }
            let mut out = MaterialPaint { name: name.clone(), color: None, shade_color: None, trim: None };
            for (k, v) in fields {
                if k == "trim" {
                    let t = v.as_table().ok_or_else(|| format!("`[base.material.\"{name}\".trim]` must be a table with `color` and optionally `like`"))?;
                    let colour = |key: &str| -> Result<Option<[u8; 3]>, String> {
                        t.get(key)
                            .map(|v| v.as_str().and_then(parse_color).ok_or_else(|| format!("`base.material.\"{name}\".trim.{key}` must be a colour like \"#a1b2c3\"")))
                            .transpose()
                    };
                    if let Some(other) = t.keys().find(|k| *k != "color" && *k != "like") {
                        return Err(format!("`[base.material.\"{name}\".trim]` takes `color` and `like`, not `{other}`"));
                    }
                    let color = colour("color")?.ok_or_else(|| format!("`[base.material.\"{name}\".trim]` needs `color`"))?;
                    out.trim = Some(Trim { color, like: colour("like")? });
                    continue;
                }
                let c = v
                    .as_str()
                    .and_then(parse_color)
                    .ok_or_else(|| format!("`base.material.\"{name}\".{k}` must be a colour like \"#a1b2c3\""))?;
                match k.as_str() {
                    "color" => out.color = Some(c),
                    "shade_color" => out.shade_color = Some(c),
                    _ => return Err(format!("`[base.material.\"{name}\"]` takes `color`, `shade_color` and `[trim]`, not `{k}`")),
                }
            }
            Ok(out)
        })
        .collect()
}

/// What the colours came to: one entry per material touched, and warnings.
#[derive(Default)]
pub struct Painted {
    pub colours: Vec<Value>,
    pub legwear: Option<Value>,
    pub issues: Vec<Value>,
    /// What the face strokes came to (`[base]` lash, iris, highlight, brow, mouth and nose keys).
    pub face: Option<Value>,
}

pub fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn unit(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| v as f32 / 255.0)
}

fn byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Per-channel median of the texels that are more than half opaque, sRGB.
pub fn median_color(image: &Image) -> [u8; 3] {
    let opaque: Vec<&[u8]> = image.pixels.chunks(4).filter(|p| p[3] > 128).collect();
    std::array::from_fn(|i| {
        let mut v: Vec<u8> = opaque.iter().map(|p| p[i]).collect();
        v.sort_unstable();
        v.get(v.len() / 2).copied().unwrap_or(255)
    })
}

/// The multiplier that takes `lit` to `shade`, linear per channel, written as sRGB.
pub fn ratio(shade: [u8; 3], lit: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| byte(srgb(linear(shade[i] as f32 / 255.0) / linear(lit[i] as f32 / 255.0).max(0.003))))
}

/// `a x b`, both sRGB, multiplied in linear light.
fn times(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| byte(srgb(linear(a[i] as f32 / 255.0) * linear(b[i] as f32 / 255.0))))
}

/// Hue in degrees and saturation, of sRGB values 0..1.
fn hue(c: [f32; 3]) -> (f32, f32) {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0);
    }
    let h = if max == c[0] {
        60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, d / max.max(1e-6))
}

/// A shade multiplier whose hue is not the lit colour's turns the shaded part another colour
/// in a renderer that multiplies: a brown with a multiplier bluer than green goes mauve.
pub fn hue_shift(what: &str, multiplier: [u8; 3], lit: [u8; 3]) -> Option<Value> {
    let (m, l) = (unit(multiplier), unit(lit));
    let spread = m.iter().fold(0.0f32, |a, v| a.max(*v)) - m.iter().fold(1.0f32, |a, v| a.min(*v));
    let ((mh, _), (lh, ls)) = (hue(m), hue(l));
    if spread < 0.03 || ls < 0.08 {
        return None;
    }
    // The multiplier's own hue, not only what a linear multiply draws: a shader that raises
    // `_ShadeColor` to a power (as one consumer does) shows the multiplier's tint even when the
    // plain multiply comes out the colour asked for.
    let apart = (mh - lh).abs().min(360.0 - (mh - lh).abs());
    (apart > 15.0).then(|| {
        let message = format!(
            "{what}: the shade multiplier written, {} (shade over lit, per channel), has a hue {apart:.0} degrees from the lit colour {}; \
             a shader that multiplies turns the shaded part toward that hue. Pick the shade as a darker colour of the lit colour's \
             own hue (or warmer, for skin and brown hair)",
            hex(multiplier),
            hex(lit)
        );
        json!({ "level": "warning", "code": "shade_hue_shift", "message": message })
    })
}

/// Shift the texture's main colour to `target` and leave colours far from it alone: a white
/// sole on a navy shoe, a red ribbon on a white shirt. Folds, darker and lighter versions of
/// the main colour, move with it. A colour is far when its hue differs (the channels' ratios to
/// the main colour spread apart) or its lightness does by much more than a fold makes: a white
/// shirt showing in the neck of a navy vest stays white.
pub fn cloth_shifted(image: &Image, target: [u8; 3]) -> Image {
    cloth_and_trim(image, Some(target), None)
}

/// How much each texel is the cloth's main colour (1) rather than a trim of another (0): painted
/// folds run to about a quarter and four times the lightness of the cloth, and keep its hue.
fn cloth_weights(image: &Image) -> (Vec<f32>, [f32; 3]) {
    let usual = median_color(image).map(|v| linear(v as f32 / 255.0).max(0.004));
    let usual_luma = 0.2126 * usual[0] + 0.7152 * usual[1] + 0.0722 * usual[2];
    let weights = image
        .pixels
        .chunks(4)
        .map(|p| {
            let c: [f32; 3] = std::array::from_fn(|i| linear(p[i] as f32 / 255.0));
            let logs: [f32; 3] = std::array::from_fn(|i| (c[i].max(0.004) / usual[i]).ln());
            let spread = logs.iter().fold(f32::MIN, |a, v| a.max(*v)) - logs.iter().fold(f32::MAX, |a, v| a.min(*v));
            let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
            let apart = (luma.max(0.002) / usual_luma).ln().abs() * 0.4;
            1.0 - smooth(0.5, 0.9, spread.max(apart))
        })
        .collect();
    (weights, usual)
}

/// The cloth's main colour moved to `main` and its trims to `trim`, each keeping its painting.
/// A trim with `like` is only the texels near that colour; other trims stay.
pub fn cloth_and_trim(image: &Image, main: Option<[u8; 3]>, trim: Option<Trim>) -> Image {
    let (weights, usual) = cloth_weights(image);
    let lin = |p: &[u8]| -> [f32; 3] { std::array::from_fn(|i| linear(p[i] as f32 / 255.0)) };
    // How near a texel is to the trim asked for, in the same log measure.
    let near = |c: [f32; 3]| -> f32 {
        let Some(like) = trim.and_then(|t| t.like) else { return 1.0 };
        let like = like.map(|v| linear(v as f32 / 255.0).max(0.004));
        let d = (0..3).map(|i| (c[i].max(0.004) / like[i]).ln().abs()).fold(0.0f32, f32::max);
        1.0 - smooth(0.4, 0.8, d)
    };
    // The trim's own usual colour: the median of the texels that are trim.
    let trim_gain = trim.map(|t| {
        let mut picked = Image::new(1, 1, [0; 3]);
        let mut list: Vec<[u8; 3]> = Vec::new();
        for (p, w) in image.pixels.chunks(4).zip(&weights) {
            if p[3] > 128 && (1.0 - w) * near(lin(p)) > 0.5 {
                list.push([p[0], p[1], p[2]]);
            }
        }
        if !list.is_empty() {
            picked = Image::new(list.len(), 1, [0; 3]);
            for (k, c) in list.iter().enumerate() {
                picked.put(k, 0, *c);
            }
        }
        let own = median_color(&picked).map(|v| linear(v as f32 / 255.0).max(0.004));
        std::array::from_fn::<f32, 3, _>(|i| linear(t.color[i] as f32 / 255.0) / own[i])
    });
    let main_gain = main.map(|m| std::array::from_fn::<f32, 3, _>(|i| linear(m[i] as f32 / 255.0) / usual[i]));
    let mut out = image.clone();
    for (p, w) in out.pixels.chunks_mut(4).zip(&weights) {
        let c = lin(p);
        let t = (1.0 - w) * near(c);
        for i in 0..3 {
            let mut k = 1.0;
            if let Some(g) = main_gain {
                k += (g[i] - 1.0) * w;
            }
            if let Some(g) = trim_gain {
                k += (g[i] - 1.0) * t;
            }
            p[i] = byte(srgb(c[i] * k));
        }
    }
    out
}

/// Texel centres a UV triangle covers, with their barycentric weights.
pub(crate) fn raster_uv(uv: [Vec2; 3], width: usize, height: usize, mut visit: impl FnMut(usize, [f32; 3])) {
    let p = uv.map(|u| vec2(u.x * width as f32, u.y * height as f32));
    let area = (p[1] - p[0]).perp_dot(p[2] - p[0]);
    if area.abs() < 1e-9 {
        return;
    }
    let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
    let (x0, x1) = ((lo.x.floor().max(0.0)) as usize, (hi.x.ceil() as usize).min(width));
    let (y0, y1) = ((lo.y.floor().max(0.0)) as usize, (hi.y.ceil() as usize).min(height));
    for y in y0..y1 {
        for x in x0..x1 {
            let q = vec2(x as f32 + 0.5, y as f32 + 0.5);
            let b1 = (q - p[0]).perp_dot(p[2] - p[0]) / area;
            let b2 = (p[1] - p[0]).perp_dot(q - p[0]) / area;
            let b0 = 1.0 - b1 - b2;
            if b0 >= -1e-4 && b1 >= -1e-4 && b2 >= -1e-4 {
                visit(y * width + x, [b0, b1, b2]);
            }
        }
    }
}

/// Fill texels nothing mapped onto from their neighbours, `steps` texels deep, so a repaint
/// does not stop short of a UV island's edge.
fn spread(values: &mut [Option<f32>], width: usize, height: usize, steps: usize) {
    for _ in 0..steps {
        let before = values.to_vec();
        for y in 0..height {
            for x in 0..width {
                if before[y * width + x].is_some() {
                    continue;
                }
                let (mut sum, mut n) = (0.0, 0);
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as usize) < width && (ny as usize) < height
                        && let Some(v) = before[ny as usize * width + nx as usize]
                    {
                        sum += v;
                        n += 1;
                    }
                }
                if n > 0 {
                    values[y * width + x] = Some(sum / n as f32);
                }
            }
        }
    }
}

fn uvs(glb: &Glb, prim: &Prim) -> Vec<Vec2> {
    glb.numbers(prim.uv).chunks(2).map(|c| vec2(c[0], c[1])).collect()
}

/// Root (0) to tip (1) of the hair at each texel of image `image`, from the strands that use it.
fn tipness(glb: &Glb, image: usize, width: usize, height: usize) -> Vec<f32> {
    let prims = primitives(glb);
    let mut sum = vec![0.0f32; width * height];
    let mut count = vec![0u32; width * height];
    for strand in crate::strands::strands(glb) {
        let Some(prim) = prims.iter().find(|p| p.mesh == strand.mesh && p.number == strand.primitive) else { continue };
        if main_texture(glb, prim.material).map(|t| image_of(glb, t)) != Some(image) {
            continue;
        }
        let (uv, corners) = (uvs(glb, prim), indices(glb, prim.indices));
        for &t in &strand.triangles {
            let v = [corners[t * 3], corners[t * 3 + 1], corners[t * 3 + 2]];
            let along = v.map(|i| strand.along.get(&i).copied().unwrap_or(0.0));
            raster_uv(v.map(|i| uv[i]), width, height, |at, b| {
                sum[at] += along[0] * b[0] + along[1] * b[1] + along[2] * b[2];
                count[at] += 1;
            });
        }
    }
    let mut values: Vec<Option<f32>> = sum.iter().zip(&count).map(|(s, n)| (*n > 0).then(|| s / *n as f32)).collect();
    spread(&mut values, width, height, 4);
    values.into_iter().map(|v| v.unwrap_or(0.0)).collect()
}

/// Hair repainted from `base` (or its own colour) at the root to `tip` at the tips, keeping
/// the painted light and dark as `tinted` does.
fn graded(image: &Image, base: Option<[u8; 3]>, tip: [u8; 3], along: &[f32]) -> Image {
    let typical = median(image.pixels.chunks(4).step_by(7).filter(|p| p[3] > 128).map(light).collect());
    let mut out = image.clone();
    for (i, p) in out.pixels.chunks_mut(4).enumerate() {
        let k = (light(p) / typical).powf(0.45).clamp(0.55, 1.35);
        let w = smooth(0.35, 1.0, along[i]);
        for c in 0..3 {
            let root = base.map_or(p[c] as f32, |b| (b[c] as f32 * k).min(255.0));
            let tipped = (tip[c] as f32 * k).min(255.0);
            p[c] = (root + (tipped - root) * w) as u8;
        }
    }
    out
}

fn texture_property(glb: &Glb, material: usize, key: &str) -> Option<usize> {
    glb.json["extensions"]["VRM"]["materialProperties"][material]["textureProperties"][key].as_u64().map(|t| t as usize)
}

/// The image the shade is drawn from: `_ShadeTexture`, or the main texture.
fn shade_image(glb: &Glb, material: usize) -> Option<usize> {
    texture_property(glb, material, "_ShadeTexture").or_else(|| main_texture(glb, material)).map(|t| image_of(glb, t))
}

fn vector(glb: &Glb, material: usize, key: &str) -> [u8; 3] {
    let v = &glb.json["extensions"]["VRM"]["materialProperties"][material]["vectorProperties"][key];
    std::array::from_fn(|i| byte(v[i].as_f64().unwrap_or(1.0) as f32))
}

fn set_vector(glb: &mut Glb, material: usize, key: &str, c: [u8; 3]) {
    let a = unit(c);
    glb.json["extensions"]["VRM"]["materialProperties"][material]["vectorProperties"][key] = json!([a[0], a[1], a[2], 1.0]);
    if key == "_Color" {
        glb.json["materials"][material]["pbrMetallicRoughness"]["baseColorFactor"] = json!([linear(a[0]), linear(a[1]), linear(a[2]), 1.0]);
    }
}

/// Is the image drawn by any material but those `mine` accepts?
fn shared(glb: &Glb, image: usize, mine: impl Fn(&str) -> bool) -> bool {
    glb.list("materials").iter().enumerate().any(|(m, value)| {
        let name = value["name"].as_str().unwrap_or("");
        let uses = main_texture(glb, m).map(|t| image_of(glb, t)) == Some(image)
            || ["_MainTex", "_ShadeTexture"].iter().any(|k| texture_property(glb, m, k).map(|t| image_of(glb, t)) == Some(image));
        uses && !mine(name)
    })
}

type Repaint = Box<dyn Fn(&Image) -> Image>;

/// What one material is asked for.
#[derive(Default)]
struct Plan {
    repaint: Option<Repaint>,
    /// `_Color` and `_ShadeColor` written as they are.
    factors: Option<([u8; 3], [u8; 3])>,
    /// The colour the shade texture's median should take in shade.
    shade: Option<[u8; 3]>,
    /// The key the shade came from, for messages.
    shade_key: String,
    baked: bool,
}

fn line_part(name: &str) -> bool {
    name.contains("FaceBrow") || name.contains("FaceEyeline") || name.contains("FaceEyelash")
}

/// Repaint textures and material colours for whatever colours the file gives.
pub fn recolour(glb: &mut Glb, c: &Character) -> Result<Painted, String> {
    let prims = primitives(glb);
    let names: Vec<String> = glb.list("materials").iter().map(|m| m["name"].as_str().unwrap_or("").to_string()).collect();
    for m in &c.paint.materials {
        if !names.iter().any(|n| n.contains(&m.name)) {
            return Err(format!("`[base.material.\"{}\"]` names no material of the avatar; it has: {}", m.name, names.join(", ")));
        }
    }
    let given = |key: &str| c.given.contains(&key).then(|| c.color(key));
    let tip = given("hair.tip_color");
    let mut out = Painted::default();
    let mut done = HashSet::new();
    let mut seen = HashSet::new();
    let mut touched = Vec::new();
    for prim in &prims {
        let m = prim.material;
        if !seen.insert(m) {
            continue;
        }
        // The most specific `[base.material]` entry that names this material.
        let own = c.paint.materials.iter().filter(|p| prim.name.contains(&p.name)).max_by_key(|p| p.name.len());
        let mut plan = Plan::default();
        if line_part(&prim.name) {
            let key = if prim.name.contains("FaceBrow") { "brows.color" } else { "eyes.lash.color" };
            if let Some(color) = own.and_then(|o| o.color).or_else(|| given(key)) {
                let image = main_texture(glb, m).map(|t| image_of(glb, t));
                match image {
                    Some(image) if c.paint.bake && !shared(glb, image, line_part) => {
                        plan.repaint = Some(Box::new(move |i: &Image| tinted(i, color)));
                        plan.factors = Some(([255; 3], [255; 3]));
                        plan.baked = true;
                    }
                    _ => {
                        if c.paint.bake {
                            let message = format!(
                                "`{}`: its texture is shared with other materials, so `{key}` is written as the material colour only",
                                prim.name
                            );
                            out.issues.push(json!({ "level": "warning", "code": "bake_shared", "message": message }));
                        }
                        plan.factors = Some((color, color));
                    }
                }
            }
        } else if prim.name.contains("EyeIris") {
            let (top, bottom) = (given("eyes.iris.top_color"), given("eyes.iris.bottom_color"));
            if top.is_some() || bottom.is_some() {
                let top = top.unwrap_or_else(|| c.color("eyes.iris.top_color"));
                let bottom = bottom.unwrap_or_else(|| c.color("eyes.iris.bottom_color"));
                plan.repaint = Some(Box::new(move |i: &Image| iris_painted(i, top, bottom)));
                plan.factors = Some(([255; 3], [255; 3]));
            }
        } else if prim.hair() {
            let color = given("hair.color");
            let image = main_texture(glb, m).map(|t| image_of(glb, t));
            match (tip, image) {
                (Some(tip), Some(image)) => {
                    let along = {
                        let picture = decode_png(glb.image(image))?;
                        tipness(glb, image, picture.width, picture.height)
                    };
                    plan.repaint = Some(Box::new(move |i: &Image| graded(i, color, tip, &along)));
                }
                _ => plan.repaint = color.map(|color| Box::new(move |i: &Image| tinted(i, color)) as Repaint),
            }
            if plan.repaint.is_some() {
                // The texture carries the colour; the material must not tint it again.
                let shade = match (given("hair.shade_color"), color) {
                    (Some(shade), Some(color)) => ratio(shade, color),
                    _ => [214, 208, 232],
                };
                plan.factors = Some(([255; 3], shade));
                if let (Some(shade), Some(color)) = (given("hair.shade_color"), color) {
                    out.issues.extend(hue_shift("hair.shade_color", ratio(shade, color), color));
                }
            }
        } else if prim.name.contains("_SKIN") {
            plan.repaint = given("skin.color").map(|color| Box::new(move |i: &Image| shifted(i, color)) as Repaint);
        } else if prim.name.contains("Tops") {
            plan.repaint = given("outfit.color").map(|color| Box::new(move |i: &Image| shifted(i, color)) as Repaint);
            if let Some(shade) = given("outfit.shade_color") {
                plan.shade = Some(shade);
                plan.shade_key = "outfit.shade_color".into();
            }
        }
        if let Some(own) = own
            && !line_part(&prim.name)
        {
            if own.color.is_some() || own.trim.is_some() {
                let (color, trim) = (own.color, own.trim);
                plan.repaint = Some(Box::new(move |i: &Image| cloth_and_trim(i, color, trim)));
            }
            if let Some(shade) = own.shade_color {
                plan.shade = Some(shade);
                plan.shade_key = format!("base.material.\"{}\".shade_color", own.name);
            }
        }
        if plan.repaint.is_none() && plan.factors.is_none() && plan.shade.is_none() {
            continue;
        }
        if let Some(repaint) = &plan.repaint
            && let Some(texture) = main_texture(glb, m)
        {
            let source = image_of(glb, texture);
            if done.insert(source) {
                let painted = repaint(&decode_png(glb.image(source))?);
                glb.set_image(source, painted.png()?);
            }
            // A shade texture of its own moves with it.
            if let Some(shade) = shade_image(glb, m)
                && shade != source
                && done.insert(shade)
            {
                let painted = repaint(&decode_png(glb.image(shade))?);
                glb.set_image(shade, painted.png()?);
            }
        }
        if let Some((color, shade)) = plan.factors {
            set_vector(glb, m, "_Color", color);
            set_vector(glb, m, "_ShadeColor", shade);
        }
        if let Some(target) = plan.shade
            && let Some(main) = main_texture(glb, m)
        {
            // VRoid draws its shade from a texture of its own, often bluer than the lit one, but
            // a toon shader may read only the main texture times `_ShadeColor`. Shading from the
            // main texture makes both come out the colour asked for.
            if texture_property(glb, m, "_ShadeTexture").is_some_and(|t| image_of(glb, t) != image_of(glb, main)) {
                glb.json["extensions"]["VRM"]["materialProperties"][m]["textureProperties"]["_ShadeTexture"] = main.into();
            }
            let image = image_of(glb, main);
            let median = median_color(&decode_png(glb.image(image))?);
            let multiplier = ratio(target, median);
            set_vector(glb, m, "_ShadeColor", multiplier);
            out.issues.extend(hue_shift(&plan.shade_key, multiplier, median));
        }
        touched.push((m, plan.baked));
    }
    if given("outfit.legwear.color").is_some() || c.given.contains(&"outfit.legwear.shade_color") {
        out.legwear = Some(legwear(glb, c)?);
    }
    for (m, baked) in touched {
        out.colours.push(entry(glb, m, baked)?);
    }
    Ok(out)
}

/// One material's colours in numbers.
fn entry(glb: &Glb, m: usize, baked: bool) -> Result<Value, String> {
    let name = glb.json["materials"][m]["name"].as_str().unwrap_or("").to_string();
    let (color, shade) = (vector(glb, m, "_Color"), vector(glb, m, "_ShadeColor"));
    let lit = main_texture(glb, m).map(|t| decode_png(glb.image(image_of(glb, t)))).transpose()?.map(|i| median_color(&i));
    let dark = shade_image(glb, m).map(|i| decode_png(glb.image(i))).transpose()?.map(|i| median_color(&i));
    let multiplier: Vec<f64> = unit(shade).iter().map(|v| (*v as f64 * 1000.0).round() / 1000.0).collect();
    Ok(json!({
        "material": name,
        "texture_median": lit.map(hex),
        "_Color": hex(color),
        "median_lit": lit.map(|l| hex(times(l, color))),
        "_ShadeColor": hex(shade),
        "shade_multiplier": multiplier,
        "median_shade": dark.map(|d| hex(times(d, shade))),
        "baked": baked,
    }))
}

/// Stockings painted into the body skin: texels on the legs clearly darker than the skin are
/// repainted to `outfit.legwear.color`; skin, and anything above the band, is left as it is.
/// So that the skin's warm `_ShadeColor` does not turn them brown, they are also written into a
/// shade texture of the skin's own, as the colour that comes out right after the multiply.
fn legwear(glb: &mut Glb, c: &Character) -> Result<Value, String> {
    let given = |key: &str| c.given.contains(&key).then(|| c.color(key));
    let prims: Vec<Prim> = primitives(glb).into_iter().filter(|p| p.name.contains("_SKIN") && !p.face_skin()).collect();
    let Some(first) = prims.first() else { return Err("`[outfit.legwear]`: the avatar has no body skin material".into()) };
    let material = first.material;
    let texture = main_texture(glb, material).ok_or("`[outfit.legwear]`: the body skin has no texture")?;
    let source = image_of(glb, texture);
    let mut image = decode_png(glb.image(source))?;
    let (width, height) = (image.width, image.height);

    // The band, from the floor (the lowest skin) and the hip joints.
    let points: Vec<Vec<glam::Vec3>> = prims.iter().map(|p| triples(&glb.numbers(p.position))).collect();
    let floor = points.iter().flatten().map(|p| p.y).fold(f32::MAX, f32::min);
    let top = points.iter().flatten().map(|p| p.y).fold(f32::MIN, f32::max);
    let world = worlds(glb);
    let hips = ["J_Bip_L_UpperLeg", "J_Bip_R_UpperLeg"].iter().filter_map(|n| named(glb, n)).map(|i| world[i].y).fold(f32::MIN, f32::max);
    let hips = if hips > floor { hips } else { floor + 0.47 * (top - floor) };
    let band = (floor + c.num("outfit.legwear.bottom") * (hips - floor), floor + c.num("outfit.legwear.top") * (hips - floor));

    let mut inside: Vec<Option<f32>> = vec![None; width * height];
    let mut covered = vec![false; width * height];
    for (prim, points) in prims.iter().zip(&points) {
        if main_texture(glb, prim.material).map(|t| image_of(glb, t)) != Some(source) {
            continue;
        }
        let (uv, corners) = (uvs(glb, prim), indices(glb, prim.indices));
        for t in corners.chunks(3) {
            let ys = [points[t[0]].y, points[t[1]].y, points[t[2]].y];
            raster_uv([uv[t[0]], uv[t[1]], uv[t[2]]], width, height, |at, b| {
                let y = ys[0] * b[0] + ys[1] * b[1] + ys[2] * b[2];
                covered[at] = true;
                let within = y >= band.0 && y <= band.1;
                inside[at] = Some(inside[at].unwrap_or(0.0).max(if within { 1.0 } else { 0.0 }));
            });
        }
    }
    // Into the island's padding too, deep enough that mipmaps do not bleed the old colour
    // into the seams; only texels dark like the stockings are painted there.
    spread(&mut inside, width, height, 12);
    let lightness: Vec<f32> = image.pixels.chunks(4).map(light).collect();
    let luma = |i: usize| lightness[i];
    let mut lumas: Vec<f32> = (0..width * height).filter(|&i| covered[i]).map(luma).collect();
    lumas.sort_by(f32::total_cmp);
    let skin = lumas.get(lumas.len() * 8 / 10).copied().unwrap_or(200.0);
    // How much of each texel is stocking: fully at 0.55 of the skin's lightness, none at 0.8.
    let weight: Vec<f32> = (0..width * height)
        .map(|i| if inside[i].unwrap_or(0.0) > 0.5 { 1.0 - smooth(0.55 * skin, 0.8 * skin, luma(i)) } else { 0.0 })
        .collect();
    let chosen: Vec<usize> = (0..width * height).filter(|&i| weight[i] > 0.5).collect();
    // A few dark texels (a seam, a painted shadow) are no stocking.
    if chosen.len() * 200 < covered.iter().filter(|c| **c).count() {
        return Err(format!(
            "`[outfit.legwear]`: nothing on the legs between {:.2} and {:.2} m is darker than the skin; is the legwear painted into the body skin?",
            band.0, band.1
        ));
    }
    let before = {
        let mut sample = Image::new(chosen.len(), 1, [0; 3]);
        for (k, &i) in chosen.iter().enumerate() {
            sample.pixels[k * 4..k * 4 + 4].copy_from_slice(&image.pixels[i * 4..i * 4 + 4]);
        }
        median_color(&sample)
    };
    let typical = median(chosen.iter().map(|&i| luma(i)).collect());
    let lit = given("outfit.legwear.color").unwrap_or(before);
    // Shade: the given colour, or the lit one darkened as the skin's shade darkens, with no hue.
    let skin_shade = vector(glb, material, "_ShadeColor");
    let shade = given("outfit.legwear.shade_color").unwrap_or_else(|| {
        let s = unit(skin_shade).map(linear);
        let grey = 0.2126 * s[0] + 0.7152 * s[1] + 0.0722 * s[2];
        lit.map(|v| byte(srgb(linear(v as f32 / 255.0) * grey)))
    });
    // What the shade texture must hold so that it comes out as `shade` after the multiply.
    let held: [f32; 3] = std::array::from_fn(|i| linear(shade[i] as f32 / 255.0) / linear(skin_shade[i] as f32 / 255.0).max(0.003));
    let old_shade_image = shade_image(glb, material).unwrap_or(source);
    let mut shade_picture = decode_png(glb.image(old_shade_image))?;
    let same_size = shade_picture.width == width && shade_picture.height == height;
    for i in 0..width * height {
        let w = weight[i];
        if w <= 0.0 {
            continue;
        }
        // The painted folds carried over, softened so that the faint noise of a near-black
        // stocking is not blown up into a pattern on a lighter one.
        let k = ((luma(i) + 24.0) / (typical + 24.0)).powf(0.8).clamp(0.5, 1.5);
        for ch in 0..3 {
            let old = image.pixels[i * 4 + ch] as f32;
            let new = (lit[ch] as f32 * k).min(255.0);
            image.pixels[i * 4 + ch] = (old + (new - old) * w + 0.5) as u8;
            if same_size {
                let old = shade_picture.pixels[i * 4 + ch] as f32;
                let new = (srgb(held[ch].min(1.0)) * 255.0 * k).min(255.0);
                shade_picture.pixels[i * 4 + ch] = (old + (new - old) * w + 0.5) as u8;
            }
        }
    }
    glb.set_image(source, image.png()?);
    let multiplied = times(lit, skin_shade);
    if c.choice("outfit.legwear.shade_in") == "material" {
        let (name, moved) = legwear_material(glb, &prims, source, &weight, width, height, ratio(shade, lit))?;
        return Ok(json!({
            "material": glb.json["materials"][material]["name"],
            "band_m": [(band.0 as f64 * 1000.0).round() / 1000.0, (band.1 as f64 * 1000.0).round() / 1000.0],
            "texels": chosen.len(),
            "median_before": hex(before),
            "median_lit": hex(lit),
            "median_shade": hex(shade),
            "shade": "the stockings are a material of their own, shaded from the main texture by its `_ShadeColor`",
            "legwear_material": name,
            "triangles_moved": moved,
        }));
    }
    // A shade texture of the skin's own, so the face and the rest of the skin keep theirs.
    let mut note = "written into a shade texture of the body skin's own (`_ShadeTexture`)";
    if same_size {
        let view = glb.add_view(shade_picture.png()?, None);
        let new_image = glb.push("images", json!({ "name": "legwear_shade", "bufferView": view, "mimeType": "image/png" }));
        let mut tex = glb.json["textures"][texture].clone();
        tex["source"] = new_image.into();
        let new_texture = glb.push("textures", tex);
        for prim in &prims {
            glb.json["extensions"]["VRM"]["materialProperties"][prim.material]["textureProperties"]["_ShadeTexture"] = new_texture.into();
        }
    } else {
        note = "not written: the body skin's shade texture is another size than its main texture";
    }
    Ok(json!({
        "material": glb.json["materials"][material]["name"],
        "band_m": [(band.0 as f64 * 1000.0).round() / 1000.0, (band.1 as f64 * 1000.0).round() / 1000.0],
        "texels": chosen.len(),
        "median_before": hex(before),
        "median_lit": hex(lit),
        "median_shade": hex(shade),
        "shade": note,
        "shade_if_only_the_main_texture_is_read": hex(multiplied),
    }))
}

/// Moves the body skin's triangles that are mostly stocking into a material of their own, named
/// as VRoid names cloth, whose `_ShadeColor` (over its main texture) is `multiplier`. Returns
/// its name and how many triangles moved.
#[allow(clippy::too_many_arguments)]
fn legwear_material(
    glb: &mut Glb,
    prims: &[Prim],
    source: usize,
    weight: &[f32],
    width: usize,
    height: usize,
    multiplier: [u8; 3],
) -> Result<(String, usize), String> {
    let skin = prims[0].material;
    let skin_name = glb.json["materials"][skin]["name"].as_str().unwrap_or("Body_SKIN").to_string();
    let name = if skin_name.contains("_SKIN") { skin_name.replacen("_SKIN", "_Legwear_CLOTH", 1) } else { format!("{skin_name}_Legwear_CLOTH") };
    let mut material = glb.json["materials"][skin].clone();
    material["name"] = name.clone().into();
    let mut properties = glb.json["extensions"]["VRM"]["materialProperties"][skin].clone();
    properties["name"] = name.clone().into();
    let new = glb.push("materials", material);
    // VRM 0.x keeps one property entry per material, in the same order.
    if let Some(list) = glb.json["extensions"]["VRM"]["materialProperties"].as_array_mut() {
        while list.len() < new {
            list.push(json!({}));
        }
        list.push(properties);
    }
    if let Some(main) = main_texture(glb, new) {
        glb.json["extensions"]["VRM"]["materialProperties"][new]["textureProperties"]["_ShadeTexture"] = main.into();
    }
    set_vector(glb, new, "_ShadeColor", multiplier);
    let mut moved = 0;
    for prim in prims {
        if main_texture(glb, prim.material).map(|t| image_of(glb, t)) != Some(source) {
            continue;
        }
        let (uv, corners) = (uvs(glb, prim), indices(glb, prim.indices));
        let (mut kept, mut legs) = (Vec::new(), Vec::new());
        for t in corners.chunks(3) {
            let (mut sum, mut count) = (0.0, 0usize);
            let corner = [uv[t[0]], uv[t[1]], uv[t[2]]];
            raster_uv(corner, width, height, |at, _| {
                sum += weight[at];
                count += 1;
            });
            if count == 0 {
                // Smaller than a texel: the texel under its centre.
                let centre = (corner[0] + corner[1] + corner[2]) / 3.0;
                let (x, y) = ((centre.x * width as f32) as usize, (centre.y * height as f32) as usize);
                sum = weight[y.min(height - 1) * width + x.min(width - 1)];
                count = 1;
            }
            let list = if sum / count as f32 >= 0.5 { &mut legs } else { &mut kept };
            list.extend(t.iter().map(|&i| i as u32));
        }
        if legs.is_empty() {
            continue;
        }
        moved += legs.len() / 3;
        let accessor = |glb: &mut Glb, list: &[u32]| {
            let bytes: Vec<u8> = list.iter().flat_map(|v| v.to_le_bytes()).collect();
            let view = glb.add_view(bytes, Some(&json!({ "target": 34963 })));
            glb.push("accessors", json!({ "bufferView": view, "componentType": 5125, "count": list.len(), "type": "SCALAR" }))
        };
        let mut piece = glb.json["meshes"][prim.mesh]["primitives"][prim.number].clone();
        piece["indices"] = accessor(glb, &legs).into();
        piece["material"] = new.into();
        if kept.is_empty() {
            glb.json["meshes"][prim.mesh]["primitives"][prim.number] = piece;
        } else {
            glb.json["meshes"][prim.mesh]["primitives"][prim.number]["indices"] = accessor(glb, &kept).into();
            if let Some(list) = glb.json["meshes"][prim.mesh]["primitives"].as_array_mut() {
                list.push(piece);
            }
        }
    }
    if moved == 0 {
        return Err("`outfit.legwear.shade_in = \"material\"`: no triangle of the body skin is mostly stocking".into());
    }
    Ok((name, moved))
}

/// Swatches of every material touched: the median lit and shade colours, as MToon draws them
/// without any light, labelled. For a consumer with another shader to compare against.
pub fn swatches(painted: &Painted, width: usize) -> Image {
    let rows: Vec<(String, Option<[u8; 3]>, Option<[u8; 3]>)> = painted
        .colours
        .iter()
        .chain(&painted.legwear)
        .map(|e| {
            let name = e["material"].as_str().unwrap_or("").to_uppercase();
            let short: String = name.split(" (").next().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ').collect();
            let colour = |key: &str| e[key].as_str().and_then(parse_color);
            let label = if e.get("band_m").is_some() { format!("{short} LEGWEAR") } else { short };
            (label, colour("median_lit"), colour("median_shade"))
        })
        .collect();
    let mut image = Image::new(width, 40 * rows.len().max(1) + 8, [236, 236, 240]);
    for (k, (label, lit, shade)) in rows.iter().enumerate() {
        let y = 8 + k * 40;
        for (x, colour) in [(8usize, lit), (80, shade)] {
            if let Some(colour) = colour {
                for dy in 0..32 {
                    for dx in 0..64 {
                        image.put(x + dx, y + dy, *colour);
                    }
                }
            }
        }
        crate::sheet::label(&mut image, 160, y + 9, label);
    }
    image
}

/// The model with every surface lit (`shift` > 0) or every surface in shade (`shift` < 0),
/// whatever the light: the textures times their colours and nothing else.
fn unlit(model: &crate::mesh::Model, shift: f32) -> crate::mesh::Model {
    let mut materials = model.materials.clone();
    for m in &mut materials {
        m.surface.toon = Some((1.0, shift));
        m.surface.glow = None;
    }
    crate::mesh::Model {
        primitives: model
            .primitives
            .iter()
            .map(|p| crate::mesh::Primitive { part: p.part, group: p.group, mesh: p.mesh.clone(), material: p.material })
            .collect(),
        expressions: Vec::new(),
        materials,
        textures: model.textures.clone(),
        toony: model.toony,
        shift: model.shift,
        scale: model.scale,
    }
}

/// `--flat`: the whole figure and the face from the front with no lighting, all lit and all
/// in shade, over swatches of the median colours of every material touched.
pub fn flat_picture(model: &crate::mesh::Model, painted: &Painted) -> Image {
    use crate::render::{Renderer, View};
    let (low, high) = model
        .primitives
        .iter()
        .flat_map(|p| p.mesh.positions.iter().map(|q| q.y))
        .fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
    let (cell_w, cell_h) = (450usize, 900usize);
    let body = View { target: glam::vec3(0.0, (low + high) / 2.0, 0.0), half: (high - low) / 2.0 * 1.04, ..View::face(0.0, cell_w, cell_h) };
    let face = View::face(0.0, cell_w, cell_h);
    let (lit, dark) = (unlit(model, 10.0), unlit(model, -10.0));
    let swatch = swatches(painted, 4 * cell_w + 12);
    let mut out = Image::new(4 * cell_w + 12, cell_h + swatch.height, [20, 20, 24]);
    for (k, (m, view, title)) in
        [(&lit, &body, "LIT"), (&dark, &body, "SHADE"), (&lit, &face, "LIT"), (&dark, &face, "SHADE")].into_iter().enumerate()
    {
        let mut picture = Renderer::new(m).picture(view);
        crate::sheet::label(&mut picture, 10, 10, title);
        out.blit(&picture, k * (cell_w + 4), 0);
    }
    out.blit(&swatch, 0, cell_h);
    out
}

/// Which materials are what: each material the figure is drawn with (the face's strokes left
/// out), numbered, with its texture's median colour and where on the body it sits, as fractions
/// of the figure's height from the floor, and the figure drawn once per material with only that
/// material in colour. `model` must be `base::model` of `glb`, whose primitives it follows.
pub fn material_map(glb: &Glb, model: &crate::mesh::Model) -> Result<(Value, Image), String> {
    use crate::render::{Renderer, View};
    let prims = primitives(glb);
    let (low, high) = model
        .primitives
        .iter()
        .flat_map(|p| p.mesh.positions.iter().map(|q| q.y))
        .fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
    let tall = (high - low).max(1e-4);
    let mut names: Vec<String> = Vec::new();
    for p in &prims {
        let stroke = p.name.contains("_FACE") || p.name.contains("_EYE");
        if !stroke && !names.contains(&p.name) {
            names.push(p.name.clone());
        }
    }
    let mut list = Vec::new();
    for (number, name) in names.iter().enumerate() {
        let mine: Vec<usize> = prims.iter().enumerate().filter(|(_, p)| &p.name == name).map(|(i, _)| i).collect();
        let ys: Vec<f32> = mine.iter().filter_map(|&i| model.primitives.get(i)).flat_map(|p| p.mesh.positions.iter().map(|q| (q.y - low) / tall)).collect();
        let xs: Vec<f32> = mine.iter().filter_map(|&i| model.primitives.get(i)).flat_map(|p| p.mesh.positions.iter().map(|q| q.x)).collect();
        let (bottom, top) = ys.iter().fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(*y), h.max(*y)));
        let m = prims[mine[0]].material;
        let colour = main_texture(glb, m).map(|t| decode_png(glb.image(image_of(glb, t)))).transpose()?.map(|i| hex(median_color(&i)));
        let left = xs.iter().filter(|x| **x > 0.02).count();
        let right = xs.iter().filter(|x| **x < -0.02).count();
        let side = if left > 4 * right.max(1) { "left" } else if right > 4 * left.max(1) { "right" } else { "both sides" };
        let round = |v: f32| (v as f64 * 100.0).round() / 100.0;
        list.push(json!({
            "number": number + 1,
            "material": name,
            "texture_median": colour,
            "height_from": round(bottom.max(0.0)),
            "height_to": round(top.min(1.0)),
            "side": side,
            "triangles": mine.iter().filter_map(|&i| model.primitives.get(i)).map(|p| p.mesh.indices.len() / 3).sum::<usize>(),
        }));
    }
    // The pictures: every other material a flat pale grey.
    let (cell_w, cell_h, columns) = (240usize, 420usize, 6usize);
    let rows = names.len().div_ceil(columns).max(1);
    let mut out = Image::new(columns * cell_w, rows * (cell_h + 30), [236, 236, 240]);
    let body = View { target: glam::vec3(0.0, (low + high) / 2.0, 0.0), half: tall / 2.0 * 1.04, ..View::face(20.0, cell_w, cell_h) };
    for (k, name) in names.iter().enumerate() {
        let mut figure = unlit(model, 10.0);
        let grey = figure.textures.len();
        figure.textures.push(("grey", Image::new(4, 4, [205, 205, 210])));
        let mut flat = figure.materials[0];
        flat.lit = grey;
        flat.shade = grey;
        flat.surface = crate::mesh::Surface { toon: Some((1.0, 10.0)), ..Default::default() };
        flat.outline_width = 0.0;
        figure.materials.push(flat);
        let flat_slot = figure.materials.len() - 1;
        for (i, p) in figure.primitives.iter_mut().enumerate() {
            let other = prims.get(i).is_none_or(|q| &q.name != name);
            let stroke = prims.get(i).is_some_and(|q| q.name.contains("_FACE") || q.name.contains("_EYE"));
            if other && !stroke {
                p.material = flat_slot;
            }
        }
        let picture = Renderer::new(&figure).picture(&body);
        let (x, y) = ((k % columns) * cell_w, (k / columns) * (cell_h + 30));
        out.blit(&picture, x, y);
        let short: String = name.split(" (").next().unwrap_or("").to_uppercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
        let words: Vec<&str> = short.split_whitespace().collect();
        // The distinguishing end of the name fits the cell.
        let tail = words[words.len().saturating_sub(3)..].join(" ");
        crate::sheet::label(&mut out, x + 4, y + cell_h + 8, &format!("{} {tail}", k + 1));
    }
    Ok((Value::Array(list), out))
}

/// Apply `op` to the texture of the first material whose name contains `part`, and to a shade
/// texture of its own. `None` if there is no such material or texture; an issue if the texture
/// is shared with other materials, which are then left alone.
fn repaint_part(glb: &mut Glb, part: &str, key: &str, issues: &mut Vec<Value>, op: &dyn Fn(&Image) -> Image) -> Result<bool, String> {
    let Some(m) = glb.list("materials").iter().position(|v| v["name"].as_str().is_some_and(|n| n.contains(part))) else {
        return Ok(false);
    };
    let Some(texture) = main_texture(glb, m) else { return Ok(false) };
    let image = image_of(glb, texture);
    if shared(glb, image, |n| n.contains(part)) {
        let message = format!("`{key}`: the `{part}` texture is shared with other materials, so it was left as it is");
        issues.push(json!({ "level": "warning", "code": "face_paint_shared", "message": message }));
        return Ok(false);
    }
    let painted = op(&decode_png(glb.image(image))?);
    glb.set_image(image, painted.png()?);
    if let Some(shade) = shade_image(glb, m)
        && shade != image
    {
        let painted = op(&decode_png(glb.image(shade))?);
        glb.set_image(shade, painted.png()?);
    }
    Ok(true)
}

fn main_image_of(glb: &Glb, part: &str) -> Result<Option<Image>, String> {
    let Some(m) = glb.list("materials").iter().position(|v| v["name"].as_str().is_some_and(|n| n.contains(part))) else {
        return Ok(None);
    };
    main_texture(glb, m).map(|t| decode_png(glb.image(image_of(glb, t)))).transpose()
}

fn rounded(v: f32) -> f64 {
    (v as f64 * 10.0).round() / 10.0
}

/// The face strokes the `[base]` keys ask for, painted into VRoid's face textures. `None` when
/// no key is given.
pub fn face_ink(glb: &mut Glb, c: &Character, s: &crate::base::Source, issues: &mut Vec<Value>) -> Result<Option<Value>, String> {
    use crate::faceink;
    let given = |k: &str| c.given.contains(&k);
    let keys = [
        "base.lash_weight",
        "base.lash_flick",
        "base.iris_ring",
        "eyes.highlight.scale",
        "eyes.highlight.second",
        "base.brow_thickness",
        "base.mouth_length",
        "base.mouth_thickness",
        "base.nose_size",
    ];
    if !keys.iter().any(|k| given(k)) {
        return Ok(None);
    }
    let mut out = serde_json::Map::new();
    let missing = |what: &str, key: &str, issues: &mut Vec<Value>| {
        let message = format!("`{key}`: the avatar has no `{what}` material with a texture, so nothing was painted");
        issues.push(json!({ "level": "warning", "code": "face_part_missing", "message": message }));
    };
    let (weight, flick) = (c.num("base.lash_weight"), c.num("base.lash_flick"));
    if given("base.lash_weight") || given("base.lash_flick") {
        let done = std::cell::RefCell::new(faceink::LashDone::default());
        let op = |i: &Image| {
            let (image, d) = faceink::lash(i, weight, flick);
            *done.borrow_mut() = d;
            image
        };
        if repaint_part(glb, "FaceEyeline", "base.lash_weight", issues, &op)? {
            if weight > 0.0 {
                repaint_part(glb, "FaceEyelash", "base.lash_weight", issues, &|i: &Image| faceink::lashes_darker(i, weight))?;
            }
            let d = done.into_inner();
            out.insert(
                "lash".into(),
                json!({ "rows_added_at_thickest": d.added.iter().map(|v| rounded(*v)).collect::<Vec<_>>(),
                    "flick_texels": d.flick.iter().map(|v| rounded(*v)).collect::<Vec<_>>() }),
            );
        } else {
            missing("FaceEyeline", "base.lash_weight", issues);
        }
    }
    if given("base.iris_ring") {
        let strength = c.num("base.iris_ring");
        if repaint_part(glb, "EyeIris", "base.iris_ring", issues, &|i: &Image| faceink::iris_ring(i, strength))? {
            out.insert("iris_ring".into(), json!(strength));
        } else {
            missing("EyeIris", "base.iris_ring", issues);
        }
    }
    if given("eyes.highlight.scale") || given("eyes.highlight.second") {
        let (scale, second) = (c.num("eyes.highlight.scale"), c.num("eyes.highlight.second"));
        // The irises, as fractions of their texture: the highlight is laid out over it.
        let irises: Vec<(Vec2, Vec2)> = main_image_of(glb, "EyeIris")?
            .map(|iris| {
                let size = vec2(iris.width as f32, iris.height as f32);
                faceink::irises(&iris).iter().map(|i| (i.centre / size, i.half / size)).collect()
            })
            .unwrap_or_default();
        if irises.is_empty() {
            let message = "`eyes.highlight.scale`: no iris was found in the EyeIris texture to place the catch lights on";
            issues.push(json!({ "level": "warning", "code": "face_part_missing", "message": message }));
        } else {
            let drawn = std::cell::Cell::new(0);
            let op = |i: &Image| {
                let size = vec2(i.width as f32, i.height as f32);
                let at: Vec<faceink::Iris> = irises.iter().map(|(c, h)| faceink::Iris { centre: *c * size, half: *h * size }).collect();
                let (image, n) = faceink::highlights(i, scale, second, &at);
                drawn.set(n);
                image
            };
            if repaint_part(glb, "EyeHighlight", "eyes.highlight.scale", issues, &op)? {
                out.insert("highlight".into(), json!({ "scale": scale, "second": second, "blobs": drawn.get() }));
            } else {
                missing("EyeHighlight", "eyes.highlight.scale", issues);
            }
        }
    }
    if given("base.brow_thickness") {
        let factor = c.num("base.brow_thickness");
        if repaint_part(glb, "FaceBrow", "base.brow_thickness", issues, &|i: &Image| faceink::squeeze_columns(i, factor))? {
            out.insert("brow_thickness".into(), json!(factor));
        } else {
            missing("FaceBrow", "base.brow_thickness", issues);
        }
    }
    let mouth_keys = given("base.mouth_length") || given("base.mouth_thickness");
    if mouth_keys || given("base.nose_size") {
        let corners = (s.skin_uv("mouth_l"), s.skin_uv("mouth_r"));
        let nose = s.skin_uv("nose");
        let Some(skin) = main_image_of(glb, "_Face_00_SKIN")? else {
            missing("_Face_00_SKIN", "base.mouth_length", issues);
            return Ok(Some(Value::Object(out)));
        };
        let size = vec2(skin.width as f32, skin.height as f32);
        let (Some(l), Some(r)) = corners else { return Ok(Some(Value::Object(out))) };
        let (l, r) = (l * size, r * size);
        let half_length = (l.distance(r) / 2.0).max(4.0);
        let mut steps: Vec<(Vec2, Vec2, f32, f32)> = Vec::new();
        if mouth_keys {
            if s.mouth_from == "painted" {
                let middle = (l + r) / 2.0;
                let half = vec2(half_length * 1.35 + 4.0, (half_length * 0.5).max(6.0));
                let centre = faceink::mark_centre(&skin, middle, half).map_or(middle, |m| vec2(middle.x, m.y));
                steps.push((centre, half, c.num("base.mouth_length"), c.num("base.mouth_thickness")));
                out.insert(
                    "mouth".into(),
                    json!({ "length": c.num("base.mouth_length"), "thickness": c.num("base.mouth_thickness"),
                        "centre_texel": [rounded(centre.x), rounded(centre.y)], "half_length_texels": rounded(half_length) }),
                );
            } else {
                let message = "`base.mouth_length` / `base.mouth_thickness`: no painted mouth line was found on the face texture, so there is none to change";
                issues.push(json!({ "level": "warning", "code": "face_part_missing", "message": message }));
            }
        }
        if given("base.nose_size")
            && let Some(nose) = nose
        {
            let tip = nose * size;
            let half = vec2(half_length * 0.45, half_length * 0.7).max(Vec2::splat(4.0));
            match faceink::mark_centre(&skin, tip, half) {
                Some(mark) => {
                    steps.push((mark, half, c.num("base.nose_size"), c.num("base.nose_size")));
                    out.insert("nose".into(), json!({ "size": c.num("base.nose_size"), "centre_texel": [rounded(mark.x), rounded(mark.y)] }));
                }
                None => {
                    let message = "`base.nose_size`: no painted nose mark was found on the face texture";
                    issues.push(json!({ "level": "warning", "code": "face_part_missing", "message": message }));
                }
            }
        }
        if !steps.is_empty() {
            let op = |i: &Image| {
                let mut image = i.clone();
                for (centre, half, along, across) in &steps {
                    // The skin and its shade texture may differ in size from the one measured.
                    let k = vec2(i.width as f32, i.height as f32) / size;
                    image = faceink::rescale_mark(&image, *centre * k, *half * k, *along, *across);
                }
                image
            };
            repaint_part(glb, "_Face_00_SKIN", "base.mouth_length", issues, &op)?;
        }
    }
    Ok(Some(Value::Object(out)))
}

/// The images a primitive draws from, for tests.
#[cfg(test)]
pub(crate) fn images_of(glb: &Glb, name: &str) -> (Option<Image>, Option<Image>) {
    let m = glb.list("materials").iter().position(|v| v["name"].as_str().is_some_and(|n| n.contains(name))).expect("material");
    let main = main_texture(glb, m).map(|t| decode_png(glb.image(image_of(glb, t))).unwrap());
    let shade = shade_image(glb, m).map(|i| decode_png(glb.image(i)).unwrap());
    (main, shade)
}

#[cfg(test)]
pub(crate) fn shade_color_of(glb: &Glb, name: &str) -> [u8; 3] {
    let m = glb.list("materials").iter().position(|v| v["name"].as_str().is_some_and(|n| n.contains(name))).expect("material");
    vector(glb, m, "_ShadeColor")
}
