//! The Model Context Protocol over stdio, so an agent can write a motion, have it judged and
//! look at it without a shell. One JSON-RPC message per line; `tametsume mcp` starts it.

use crate::preview::{self, Image};
use crate::skeleton::Skeleton;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;

const GUIDE: &str = include_str!("../../../AGENTS.md");
const FORMAT: &str = include_str!("../../../docs/motion-file.md");

pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = handle(&line) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

/// The reply to one message; notifications get none.
pub fn handle(line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not JSON" } }));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "tametsume", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Anime action motion from key poses written as TOML. Call `guide` first, then loop: \
                `compile`, read the issues, look at the images, edit. No issues means nothing is broken, \
                not that it looks good.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools() }),
        "tools/call" => {
            let args = &params["arguments"];
            let run = || match params["name"].as_str().unwrap_or("") {
                "guide" => Ok(vec![text(guide())]),
                "compile" => compile(args),
                "judge" => judge(args),
                other => Err(format!("no tool `{other}`")),
            };
            // A motion that trips a bug must not take the server down with it.
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                .unwrap_or_else(|_| Err("tametsume crashed on this input".into()));
            match outcome {
                Ok(content) => json!({ "content": content }),
                Err(message) => json!({ "content": [text(message)], "isError": true }),
            }
        }
        other => {
            return Some(json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32601, "message": format!("no method `{other}`") } }));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn tools() -> Value {
    json!([
        {
            "name": "guide",
            "description": "The motion file format, how to write an attack, and what to change for each issue code. Read before writing.",
            "inputSchema": { "type": "object", "properties": {} }
        },
        {
            "name": "compile",
            "description": "Compile a motion and judge it. Returns the report in brief (errors and warnings with what to change, hints by code) and a contact sheet; the clip and the whole report are written to `out`.",
            "inputSchema": { "type": "object", "properties": {
                "toml": { "type": "string", "description": "The motion file's text. Saved as <out>/<name>.toml, where a later motion's `after` can find it." },
                "path": { "type": "string", "description": "A motion file on disk, instead of `toml`." },
                "out": { "type": "string", "description": "Output directory, default `out`." },
                "skeleton": { "type": "string", "description": "The character: its .vrm or .glb file, or joint positions as JSON." },
                "set": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Overrides of `[feel]` values." },
                "moments": { "type": "array", "items": { "type": "number" }, "description": "Times in seconds to also show large, from two sides. Look at the hit." },
                "sheet": { "type": "boolean", "description": "Return the contact sheet image, default true." },
                "fix": { "type": "boolean", "description": "Write each fix the tool tested on a copy into the motion file and compile again, up to 4 times; `applied` lists what was written. With `toml`, the file is <out>/<name>.toml." },
                "full": { "type": "boolean", "description": "Return the whole report. Default false: errors and warnings in full, hints by code, a few numbers and the files; the whole report is always written to <out>/<name>.report.json." }
            } }
        },
        {
            "name": "judge",
            "description": "Judge a finished *.clip.json, ours or anyone's, a game's record of what it showed (godot/tametsume_record.gd), a built-in reference (`ual:sword_b`) or motion capture in BVH (read onto this skeleton and written to <out>/<name>.clip.json): joint limits and the full report, judged as `tametsume <file>` judges it; for a record also what was on screen at each issue, the soles and the hands on the prop, and its sheets in `out`. `assumed` lists what the file did not say.",
            "inputSchema": { "type": "object", "properties": {
                "path": { "type": "string" },
                "skeleton": { "type": "string", "description": "Whose body to try the arms on: its .vrm or .glb file, or joint positions as JSON. Default: the built-in one." },
                "kind": { "type": "string", "description": "Judge as this kind of motion instead of the clip's own (`katana_cut`, `kick`, ...)." },
                "profile": { "type": "string", "description": "A profile file laid over the kind." },
                "out": { "type": "string", "description": "Output directory, default `out`." }
            }, "required": ["path"] }
        }
    ])
}

fn guide() -> String {
    // The working guide is written for a shell; say what stands in for it here.
    format!(
        "{FORMAT}\nOver MCP, where the guide below runs a command, call `compile` instead: it returns the \
         report and the sheet. Pass `moments` to see the hit large.\n\n{GUIDE}"
    )
}

fn text(body: impl Into<String>) -> Value {
    json!({ "type": "text", "text": body.into() })
}

fn picture(image: &Image) -> Result<Value, String> {
    Ok(json!({ "type": "image", "mimeType": "image/png", "data": base64(&image.png()?) }))
}

fn compile(args: &Value) -> Result<Vec<Value>, String> {
    // The caller may not share the server's directory, so the paths reported are whole.
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let skeleton = match args["skeleton"].as_str() {
        Some(path) => Skeleton::open(path.as_ref())?,
        None => Skeleton::default(),
    };
    let set: Vec<(String, f32)> = args["set"]
        .as_object()
        .map(|m| m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()? as f32))).collect())
        .unwrap_or_default();
    let path = match (args["toml"].as_str(), args["path"].as_str()) {
        (Some(body), None) => {
            let table: toml::Table = body.parse().map_err(|e: toml::de::Error| e.to_string())?;
            let name = table.get("name").and_then(|n| n.as_str()).ok_or("the motion needs a `name`")?;
            crate::safe_name(name)?;
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            let path = out.join(format!("{name}.toml"));
            std::fs::write(&path, body).map_err(|e| e.to_string())?;
            path
        }
        (None, Some(path)) => Path::new(path).to_path_buf(),
        _ => return Err("give either `toml` or `path`".into()),
    };
    let make = || crate::build(&path, &out, &skeleton, &set);
    let built = if args["fix"].as_bool().unwrap_or(false) {
        let (mut built, applied) = crate::fixing(&path, crate::FIX_ROUNDS, make)?;
        built.report["applied"] = json!(applied);
        built
    } else {
        make()?
    };
    let file = crate::save_report(&built.report, &out)?;
    let report = if args["full"].as_bool().unwrap_or(false) { built.report.clone() } else { crate::brief(&built.report, &file) };
    let mut content = vec![text(report.to_string())];
    if args["sheet"].as_bool().unwrap_or(true) {
        content.push(picture(&preview::sheet(&built.clip).half())?);
        // The picture the report's `review` questions are answered from.
        let moments = crate::review_moments(&built.report);
        if !built.clip.hits.is_empty() && !moments.is_empty() {
            content.push(text("review: each blow from the game camera and three-quarter, gathered pose above, hit below"));
            content.push(picture(&preview::review(&built.clip, &moments))?);
        }
    }
    let last = built.clip.frames.len() - 1;
    for seconds in args["moments"].as_array().into_iter().flatten().filter_map(Value::as_f64).take(8) {
        let frame = ((seconds * crate::compile::FPS as f64).round().max(0.0) as usize).min(last);
        content.push(text(format!("at {seconds} s: three-quarter view, side view")));
        content.push(picture(&preview::moment(&built.clip, frame))?);
    }
    Ok(content)
}

fn judge(args: &Value) -> Result<Vec<Value>, String> {
    let path = args["path"].as_str().ok_or("give `path`")?;
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let skeleton = match args["skeleton"].as_str() {
        Some(path) => Some(Skeleton::open(path.as_ref())?),
        None => None,
    };
    let harness = crate::Harness::new(args["kind"].as_str().map(String::from), args["profile"].as_str().map(Path::new))?;
    let (judged, _) = crate::judge_path(path, skeleton.as_ref(), None, &harness, &out)?;
    Ok(vec![text(judged.to_string())])
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_pads_like_the_standard() {
        for (plain, coded) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(super::base64(plain.as_bytes()), coded);
        }
    }
}
