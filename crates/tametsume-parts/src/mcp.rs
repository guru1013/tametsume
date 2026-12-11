//! The Model Context Protocol over stdio, one JSON-RPC message per line: `tametsume-parts mcp`.

use serde_json::{Value, json};
use std::io::{BufRead, Write};

pub fn serve(input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
    for line in input.lines() {
        if let Some(reply) = handle(&line?) {
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn text(body: impl Into<String>) -> Value {
    json!({ "type": "text", "text": body.into() })
}

/// The reply to one message; notifications and blank lines get none.
pub fn handle(line: &str) -> Option<Value> {
    if line.trim().is_empty() {
        return None;
    }
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "not JSON" } }));
    };
    let id = message.get("id")?.clone();
    let params = &message["params"];
    let result = match message["method"].as_str().unwrap_or("") {
        "initialize" => json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "tametsume-parts", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Call `guide`, then loop: `build`, read the issues, look at the sheet, edit. \
                No issues means nothing measurable is wrong, not that it looks good.",
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": [
            { "name": "guide", "description": "How to write a part file of each kind and what each issue means.", "inputSchema": { "type": "object", "properties": {} } },
            { "name": "build", "description": "Build and judge a part. Writes .glb, .sheet.png, .part.json and .report.json into `out`; returns the report and the sheet.",
              "inputSchema": { "type": "object", "required": ["toml"], "properties": {
                "toml": { "type": "string", "description": "The part file's text." },
                "out": { "type": "string", "description": "Output directory, default `out`." } } } },
            { "name": "assemble", "description": "Join a generated head, a body preset and optional part files into one VRM 0.x model on the motion tool's skeleton. Writes <name>.glb (the native file: helper bones beyond the humanoid ones, every clip baked in as an animation), <name>.vrm (the same model for VRM tools, no helpers), .report.json and .sheet.png into `out`. Give clips made by the motion tool on that .vrm (`--skeleton`) to pose, judge and draw it.",
              "inputSchema": { "type": "object", "required": ["toml"], "properties": {
                "toml": { "type": "string", "description": "The assembly file's text: name, head, body, parts." },
                "dir": { "type": "string", "description": "Where the file's relative names start, default the working directory." },
                "out": { "type": "string", "description": "Output directory, default `out`." },
                "clips": { "type": "array", "items": { "type": "string" }, "description": "Paths of *.clip.json files." } } } },
        ] }),
        "tools/call" => {
            let args = &params["arguments"];
            let run = || match params["name"].as_str().unwrap_or("") {
                "guide" => Ok(vec![text(crate::guide())]),
                "build" => build(args),
                "assemble" => assemble(args),
                other => Err(format!("no tool `{other}`")),
            };
            // A file that trips a bug must not take the server down with it.
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err("tametsume-parts crashed on this input".into()));
            match outcome {
                Ok(content) => json!({ "content": content }),
                Err(message) => json!({ "content": [text(message)], "isError": true }),
            }
        }
        other => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("no method `{other}`") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn build(args: &Value) -> Result<Vec<Value>, String> {
    let body = args["toml"].as_str().ok_or("give `toml`")?;
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let built = crate::build_text(body, &out)?;
    let png = std::fs::read(&built.sheet).map_err(|e| e.to_string())?;
    Ok(vec![text(built.report.to_string()), json!({ "type": "image", "mimeType": "image/png", "data": base64(&png) })])
}

fn assemble(args: &Value) -> Result<Vec<Value>, String> {
    let body = args["toml"].as_str().ok_or("give `toml`")?;
    let out = std::path::absolute(args["out"].as_str().unwrap_or("out")).map_err(|e| e.to_string())?;
    let dir = std::path::absolute(args["dir"].as_str().unwrap_or(".")).map_err(|e| e.to_string())?;
    let clips: Vec<std::path::PathBuf> = args["clips"].as_array().into_iter().flatten().filter_map(|c| c.as_str()).map(std::path::PathBuf::from).collect();
    let built = crate::assemble::assemble_text(body, &dir, &out, &clips)?;
    let png = std::fs::read(&built.sheet).map_err(|e| e.to_string())?;
    Ok(vec![text(built.report.to_string()), json!({ "type": "image", "mimeType": "image/png", "data": base64(&png) })])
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
