//! The Godot scripts are not loaded by any test here (no Godot on the build machine), so the one
//! fault that stops Godot 4 from parsing them at all is checked by reading them: a local variable
//! declared again inside a block where the outer one is still in scope.

use std::path::Path;

/// Every local declared twice in one function's scope, as "file:line name".
fn redeclared(file: &str, text: &str) -> Vec<String> {
    let mut found = vec![];
    // (indent the name lives at, name)
    let mut locals: Vec<(usize, String)> = vec![];
    for (n, line) in text.lines().enumerate() {
        let body = line.trim_start_matches('\t');
        let indent = line.len() - body.len();
        let body = body.trim();
        if body.is_empty() || body.starts_with('#') {
            continue;
        }
        if body.starts_with("func ") || body.starts_with("static func ") {
            locals.clear();
            if let (Some(a), Some(b)) = (body.find('('), body.rfind(')')) {
                for p in body[a + 1..b].split(',') {
                    let name: String = p.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if !name.is_empty() {
                        locals.push((indent + 1, name));
                    }
                }
            }
            continue;
        }
        if indent == 0 {
            locals.clear();
            continue;
        }
        locals.retain(|(at, _)| *at <= indent);
        let declared = |rest: &str| -> String { rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect() };
        let (name, at) = if let Some(rest) = body.strip_prefix("var ").or_else(|| body.strip_prefix("const ")) {
            (declared(rest), indent)
        } else if let Some(rest) = body.strip_prefix("for ") {
            (declared(rest), indent + 1)
        } else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        if locals.iter().any(|(_, m)| *m == name) {
            found.push(format!("{file}:{} {name}", n + 1));
        }
        locals.push((at, name));
    }
    found
}

#[test]
fn no_godot_script_declares_a_local_twice_in_one_scope() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../godot");
    let mut faults = vec![];
    let mut read = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "gd") {
            let text = std::fs::read_to_string(&path).unwrap();
            faults.extend(redeclared(&path.file_name().unwrap().to_string_lossy(), &text));
            read += 1;
        }
    }
    assert!(read >= 3, "found only {read} scripts in {}", dir.display());
    assert!(faults.is_empty(), "Godot 4 refuses to parse these: {faults:?}");
}

#[test]
fn the_check_finds_a_shadowed_local_and_passes_siblings() {
    let bad = "func f():\n\tvar row := []\n\tfor s in x:\n\t\tvar row := [1]\n";
    assert_eq!(redeclared("t.gd", bad), vec!["t.gd:4 row".to_string()]);
    let ok = "func f(a):\n\tif a:\n\t\tvar b := 1\n\telse:\n\t\tvar b := 2\n\tfor i in a:\n\t\tpass\n\tfor i in a:\n\t\tpass\n\tvar b := 3\n";
    assert!(redeclared("t.gd", ok).is_empty(), "{:?}", redeclared("t.gd", ok));
    let param = "func f(row: int):\n\tvar row := 1\n";
    assert_eq!(redeclared("t.gd", param).len(), 1);
}
