//! `tametsume-parts <part.toml>... [--out dir]` | `mcp` | `guide`

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: tametsume-parts <part.toml>... [--out dir] [--settle]\n       tametsume-parts assemble <character.toml>... [--out dir] [--clip file.clip.json]... [--video]\n       tametsume-parts assemble --check model.vrm [--clip file.clip.json]... [--fit fit.toml] [--out dir]\n       tametsume-parts mcp | guide";

/// Head, body and parts into one VRM, and posed by any clips given.
fn assemble(args: &[String]) -> Result<bool, String> {
    let (mut out, mut files, mut clips) = (PathBuf::from("out"), Vec::new(), Vec::new());
    let mut checking = None;
    let mut video = false;
    let mut fit_file = None;
    let mut out_given = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--check" => checking = Some(rest.next().ok_or(USAGE)?.clone()),
            "--out" => {
                out = rest.next().ok_or(USAGE)?.into();
                out_given = true;
            }
            "--fit" => fit_file = Some(rest.next().ok_or(USAGE)?.clone()),
            "--clip" => clips.push(PathBuf::from(rest.next().ok_or(USAGE)?)),
            "--video" => video = true,
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    if let Some(model) = checking {
        let spec = match &fit_file {
            Some(f) => tametsume_parts::assemble::fit::FitSpec::parse(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)?,
            None => Default::default(),
        };
        let report = tametsume_parts::assemble::check_model_fit(std::path::Path::new(&model), &clips, &spec, out_given.then_some(out.as_path()))?;
        println!("{report}");
        return Ok(report["ok"] == true);
    }
    let mut ok = !files.is_empty();
    for file in &files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let base = std::path::Path::new(file).parent().unwrap_or(std::path::Path::new("."));
        let built = tametsume_parts::assemble::assemble_filmed(&text, base, &out, &clips, video).map_err(|e| format!("{file}: {e}"))?;
        ok &= built.ok;
        println!("{}", built.report);
    }
    Ok(ok)
}

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => return Err(USAGE.into()),
        Some("guide") => {
            print!("{}", tametsume_parts::guide());
            return Ok(true);
        }
        Some("assemble") => return assemble(&args[1..]),
        Some("mcp") => {
            tametsume_parts::mcp::serve(std::io::stdin().lock(), std::io::stdout()).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        _ => {}
    }
    let (mut out, mut files) = (PathBuf::from("out"), Vec::new());
    let mut settle = false;
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            "--settle" => settle = true,
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    let mut ok = !files.is_empty();
    for file in &files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let built = tametsume_parts::build_settled(&text, &out, settle).map_err(|e| format!("{file}: {e}"))?;
        ok &= built.ok;
        println!("{}", built.report);
    }
    Ok(ok)
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}
