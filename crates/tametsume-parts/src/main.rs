//! `tametsume-parts <part.toml>... [--out dir]` | `mcp` | `guide`

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: tametsume-parts <part.toml>... [--out dir]\n       tametsume-parts mcp | guide";

fn run() -> Result<bool, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => return Err(USAGE.into()),
        Some("guide") => {
            print!("{}", tametsume_parts::guide());
            return Ok(true);
        }
        Some("mcp") => {
            tametsume_parts::mcp::serve(std::io::stdin().lock(), std::io::stdout()).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        _ => {}
    }
    let (mut out, mut files) = (PathBuf::from("out"), Vec::new());
    let mut rest = args.into_iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--out" => out = rest.next().ok_or(USAGE)?.into(),
            _ if arg.starts_with("--") => return Err(format!("unknown option `{arg}`\n{USAGE}")),
            _ => files.push(arg),
        }
    }
    let mut ok = !files.is_empty();
    for file in &files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
        let built = tametsume_parts::build_text(&text, &out).map_err(|e| format!("{file}: {e}"))?;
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
