//! A binary glTF opened for editing: the JSON as it is, and every buffer view as its own
//! bytes, so one can be replaced and the file written out again with nothing else lost.

use serde_json::{Value, json};
use std::path::Path;

#[derive(Clone)]
pub struct Glb {
    pub json: Value,
    pub views: Vec<Vec<u8>>,
}

fn int(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

/// Components per element.
fn width(kind: &str) -> usize {
    match kind {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        _ => 0,
    }
}

impl Glb {
    pub fn read(path: &Path) -> Result<Glb, String> {
        let fail = |e: &str| format!("{}: {e}", path.display());
        let bytes = std::fs::read(path).map_err(|e| fail(&e.to_string()))?;
        let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("four")) as usize);
        if bytes.get(..4) != Some(b"glTF") {
            return Err(fail("not a binary glTF (VRM) file"));
        }
        let length = word(12).ok_or_else(|| fail("cut short"))?;
        let text = bytes.get(20..20 + length).ok_or_else(|| fail("cut short"))?;
        let json: Value = serde_json::from_slice(text).map_err(|e| fail(&e.to_string()))?;
        let start = 20 + length + 8;
        let binary = bytes.get(start..).ok_or_else(|| fail("no binary chunk"))?;
        let views = json["bufferViews"]
            .as_array()
            .ok_or_else(|| fail("no buffer views"))?
            .iter()
            .map(|v| {
                let at = int(&v["byteOffset"]);
                binary.get(at..at + int(&v["byteLength"])).map(<[u8]>::to_vec).ok_or_else(|| fail("a view is outside the file"))
            })
            .collect::<Result<_, _>>()?;
        Ok(Glb { json, views })
    }

    pub fn list(&self, key: &str) -> &[Value] {
        self.json[key].as_array().map_or(&[], Vec::as_slice)
    }

    /// Append to a top-level array and return the new index.
    pub fn push(&mut self, key: &str, value: Value) -> usize {
        if !self.json[key].is_array() {
            self.json[key] = json!([]);
        }
        let list = self.json[key].as_array_mut().expect("array");
        list.push(value);
        list.len() - 1
    }

    pub fn add_view(&mut self, bytes: Vec<u8>, like: Option<&Value>) -> usize {
        let mut view = json!({ "buffer": 0 });
        if let Some(target) = like.and_then(|v| v.get("target")) {
            view["target"] = target.clone();
        }
        self.views.push(bytes);
        self.push("bufferViews", view)
    }

    /// Where element `i` of an accessor starts in its view, and the component type and count.
    fn layout(&self, accessor: usize) -> (usize, usize, usize, u64, usize) {
        let a = &self.json["accessors"][accessor];
        let view = int(&a["bufferView"]);
        let components = width(a["type"].as_str().unwrap_or(""));
        let kind = a["componentType"].as_u64().unwrap_or(0);
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let stride = self.json["bufferViews"][view]["byteStride"].as_u64().map_or(size * components, |s| s as usize);
        (view, int(&a["byteOffset"]), stride, kind, components)
    }

    pub fn count(&self, accessor: usize) -> usize {
        int(&self.json["accessors"][accessor]["count"])
    }

    /// Any accessor as numbers, flat.
    pub fn numbers(&self, accessor: usize) -> Vec<f32> {
        let (view, offset, stride, kind, components) = self.layout(accessor);
        let data = &self.views[view];
        let mut out = Vec::with_capacity(self.count(accessor) * components);
        for i in 0..self.count(accessor) {
            for k in 0..components {
                let at = offset + i * stride;
                let v = match kind {
                    5126 => f32::from_le_bytes(data[at + k * 4..at + k * 4 + 4].try_into().expect("float")),
                    5125 => u32::from_le_bytes(data[at + k * 4..at + k * 4 + 4].try_into().expect("uint")) as f32,
                    5123 => u16::from_le_bytes(data[at + k * 2..at + k * 2 + 2].try_into().expect("ushort")) as f32,
                    _ => data[at + k] as f32,
                };
                out.push(v);
            }
        }
        out
    }

    /// Write floats back over a float accessor of the same length, keeping its bounds right.
    pub fn set_floats(&mut self, accessor: usize, values: &[f32]) {
        let (view, offset, stride, kind, components) = self.layout(accessor);
        debug_assert_eq!(kind, 5126);
        debug_assert_eq!(values.len(), self.count(accessor) * components);
        for (i, element) in values.chunks(components).enumerate() {
            for (k, v) in element.iter().enumerate() {
                let at = offset + i * stride + k * 4;
                self.views[view][at..at + 4].copy_from_slice(&v.to_le_bytes());
            }
        }
        let a = &mut self.json["accessors"][accessor];
        if a.get("min").is_some() {
            let bound = |start: f32, pick: fn(f32, f32) -> f32| -> Vec<f32> {
                (0..components).map(|k| values.iter().skip(k).step_by(components).fold(start, |a, v| pick(a, *v))).collect()
            };
            a["min"] = json!(bound(f32::MAX, f32::min));
            a["max"] = json!(bound(f32::MIN, f32::max));
        }
    }

    pub fn image(&self, index: usize) -> &[u8] {
        &self.views[int(&self.json["images"][index]["bufferView"])]
    }

    pub fn set_image(&mut self, index: usize, png: Vec<u8>) {
        let view = int(&self.json["images"][index]["bufferView"]);
        self.views[view] = png;
        self.json["images"][index]["mimeType"] = "image/png".into();
    }

    pub fn write(&self) -> Result<Vec<u8>, String> {
        let mut json = self.json.clone();
        let mut binary = Vec::new();
        for (i, data) in self.views.iter().enumerate() {
            while !binary.len().is_multiple_of(4) {
                binary.push(0);
            }
            json["bufferViews"][i]["byteOffset"] = binary.len().into();
            json["bufferViews"][i]["byteLength"] = data.len().into();
            binary.extend_from_slice(data);
        }
        while !binary.len().is_multiple_of(4) {
            binary.push(0);
        }
        json["buffers"] = json!([{ "byteLength": binary.len() }]);
        let mut text = serde_json::to_vec(&json).map_err(|e| e.to_string())?;
        while !text.len().is_multiple_of(4) {
            text.push(b' ');
        }
        let total = 12 + 8 + text.len() + 8 + binary.len();
        let mut out = Vec::with_capacity(total);
        out.extend(b"glTF");
        out.extend(2u32.to_le_bytes());
        out.extend((total as u32).to_le_bytes());
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(b"JSON");
        out.extend(&text);
        out.extend((binary.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(&binary);
        Ok(out)
    }
}
