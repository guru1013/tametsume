//! Settling a part: the file says what the part should be, and the values its checks object to
//! are moved, as little as will do, until they stop objecting. The file is a statement of
//! intent; the tool finds the numbers.
//!
//! Each round looks at the warnings and errors, takes the values their messages name, and builds
//! copies with each moved a step either way inside its range, in parallel. The copy that leaves
//! the least (an error counts ten warnings; a step from what was written costs a little) is kept,
//! and the next round starts from it. It stops when no copy is better, or after `rounds`.

use serde_json::{Value, json};

use crate::{Issue, Part, Wearer};

/// A value the settler may move: its key (`section.name`), range, and whether it is whole.
#[derive(Clone, Copy, Debug)]
pub struct Knob {
    pub key: &'static str,
    pub lo: f32,
    pub hi: f32,
    pub whole: bool,
}

/// Steps tried either way, as parts of the knob's range.
const STEPS: [f32; 2] = [0.08, 0.2];
/// What a warning costs; an error costs ten.
const WARNING: f32 = 1.0;
const ERROR: f32 = 10.0;
/// What moving a value its whole range away from what was written costs.
const DRIFT: f32 = 0.5;

/// One value the settler wrote.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Moved {
    pub key: String,
    pub written: Option<f64>,
    pub settled: f64,
}

fn cost(issues: &[Issue]) -> f32 {
    issues.iter().map(|i| match i.level {
        "error" => ERROR,
        "warning" => WARNING,
        _ => 0.0,
    }).sum()
}

fn get(spec: &toml::Table, key: &str) -> Option<f64> {
    let mut t = spec;
    let mut parts = key.split('.').peekable();
    while let Some(p) = parts.next() {
        let v = t.get(p)?;
        if parts.peek().is_none() {
            return v.as_float().or(v.as_integer().map(|i| i as f64));
        }
        t = v.as_table()?;
    }
    None
}

fn set(spec: &mut toml::Table, key: &str, value: f64, whole: bool) {
    let mut t = spec;
    let parts: Vec<&str> = key.split('.').collect();
    for p in &parts[..parts.len() - 1] {
        t = t.entry(p.to_string()).or_insert_with(|| toml::Value::Table(toml::Table::new())).as_table_mut().expect("a table");
    }
    let v = if whole { toml::Value::Integer(value.round() as i64) } else { toml::Value::Float((value * 1000.0).round() / 1000.0) };
    t.insert(parts[parts.len() - 1].to_string(), v);
}

/// The knobs a message names, longest first so `bangs.length` is not taken for `length`.
fn named<'a>(message: &str, knobs: &'a [Knob]) -> Vec<&'a Knob> {
    let mut out: Vec<&Knob> = knobs.iter().filter(|k| k.key.contains('.') && message.contains(k.key)).collect();
    out.dedup_by_key(|k| k.key);
    out
}

/// Settles `spec` (the part's own table). `now` reads the value a knob has when the file does
/// not write it (the preset's or the default); `build` makes and checks a copy. Returns the
/// settled table, the part built from it, and what was moved.
pub fn settle(
    spec: &toml::Table,
    wearer: &Wearer,
    knobs: &[Knob],
    now: impl Fn(&toml::Table, &str) -> Option<f64> + Sync,
    build: impl Fn(&toml::Table, &Wearer) -> Result<Part, String> + Sync,
    rounds: usize,
) -> Result<(toml::Table, Part, Vec<Moved>), String> {
    let mut best_spec = spec.clone();
    let mut best = build(&best_spec, wearer)?;
    let drift = |s: &toml::Table| -> f32 {
        knobs.iter().filter_map(|k| {
            let was = get(spec, k.key).or_else(|| now(spec, k.key))?;
            let is = get(s, k.key)?;
            Some(DRIFT * ((is - was).abs() as f32) / (k.hi - k.lo))
        }).sum()
    };
    let mut score = cost(&best.issues);
    for _ in 0..rounds {
        if score == 0.0 {
            break;
        }
        let mut tries: Vec<toml::Table> = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        for issue in best.issues.iter().filter(|i| i.level != "hint") {
            for k in named(&issue.message, knobs) {
                if seen.contains(&k.key) {
                    continue;
                }
                seen.push(k.key);
                let Some(v) = get(&best_spec, k.key).or_else(|| now(&best_spec, k.key)) else { continue };
                for step in STEPS {
                    for sign in [-1.0f32, 1.0] {
                        let mut to = v as f32 + sign * step * (k.hi - k.lo);
                        to = to.clamp(k.lo, k.hi);
                        if k.whole {
                            to = to.round();
                        }
                        if (to as f64 - v).abs() < 1e-6 {
                            continue;
                        }
                        let mut t = best_spec.clone();
                        set(&mut t, k.key, to as f64, k.whole);
                        tries.push(t);
                    }
                }
            }
        }
        if tries.is_empty() {
            break;
        }
        let built: Vec<Option<(f32, Part)>> = std::thread::scope(|s| {
            let handles: Vec<_> = tries.iter().map(|t| s.spawn(|| build(t, wearer).ok().map(|p| (cost(&p.issues) + drift(t), p)))).collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        let here = score + drift(&best_spec);
        let Some((i, (s, part))) = built.into_iter().enumerate().filter_map(|(i, b)| b.map(|b| (i, b))).min_by(|a, b| a.1.0.total_cmp(&b.1.0)) else { break };
        if s >= here - 1e-4 {
            break;
        }
        best_spec = tries[i].clone();
        score = cost(&part.issues);
        best = part;
    }
    // Then back toward what was written, as far as the checks allow: a value moved a big step
    // may need only part of it.
    for _ in 0..rounds {
        let mut tries: Vec<toml::Table> = Vec::new();
        for k in knobs {
            let (Some(is), Some(was)) = (get(&best_spec, k.key), get(spec, k.key).or_else(|| now(spec, k.key))) else { continue };
            if (is - was).abs() < 1e-6 {
                continue;
            }
            for share in [0.75, 0.5, 0.25] {
                let to = is + (was - is) * share;
                let mut t = best_spec.clone();
                set(&mut t, k.key, to, k.whole);
                if get(&t, k.key) != Some(is) {
                    tries.push(t);
                }
            }
        }
        let built: Vec<Option<(f32, Part)>> = std::thread::scope(|s| {
            let handles: Vec<_> = tries.iter().map(|t| s.spawn(|| build(t, wearer).ok().map(|p| (cost(&p.issues), p)))).collect();
            handles.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        // The furthest step back that costs no more than now.
        let Some((i, part)) = built.into_iter().enumerate().filter_map(|(i, b)| b.filter(|b| b.0 <= score + 1e-4).map(|b| (i, b.1))).min_by(|a, b| drift(&tries[a.0]).total_cmp(&drift(&tries[b.0]))) else { break };
        if drift(&tries[i]) >= drift(&best_spec) - 1e-6 {
            break;
        }
        best_spec = tries[i].clone();
        score = cost(&part.issues);
        best = part;
    }
    let moved = knobs
        .iter()
        .filter_map(|k| {
            let settled = get(&best_spec, k.key)?;
            let written = get(spec, k.key);
            (written.is_none_or(|w| (w - settled).abs() > 1e-9) && (written.is_some() || now(spec, k.key).is_none_or(|n| (n - settled).abs() > 1e-9))).then(|| Moved { key: k.key.to_string(), written, settled })
        })
        .collect();
    Ok((best_spec, best, moved))
}

/// The report's account of a settling: what moved, and what is left.
pub fn account(moved: &[Moved], before: &[Issue], after: &[Issue]) -> Value {
    let codes = |v: &[Issue]| v.iter().filter(|i| i.level != "hint").map(|i| i.code).collect::<Vec<_>>();
    json!({ "moved": moved, "before": codes(before), "after": codes(after) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part whose only check objects to `bangs.length` past 0.45; `back.length` is named by no
    /// message and must stay where it was written.
    fn fake(t: &toml::Table, _: &Wearer) -> Result<Part, String> {
        let len = get(t, "bangs.length").unwrap_or(0.47);
        let mut p = Part::default();
        if len > 0.45 {
            p.issues.push(Issue { level: "error", code: "eyes_covered", message: format!("the fringe hides the eyes: shorten bangs.length ({len})") });
        }
        Ok(p)
    }

    #[test]
    fn the_settler_moves_only_what_a_check_names_and_no_further_than_it_must() {
        let spec: toml::Table = "[bangs]\nlength = 0.56\n[back]\nlength = 1.5\n".parse().unwrap();
        let knobs = [Knob { key: "bangs.length", lo: 0.15, hi: 1.2, whole: false }, Knob { key: "back.length", lo: 0.5, hi: 3.0, whole: false }];
        let wearer = Wearer::new("standard").unwrap();
        let (t, part, moved) = settle(&spec, &wearer, &knobs, |_, _| None, fake, 6).unwrap();
        assert!(part.issues.is_empty());
        let len = get(&t, "bangs.length").unwrap();
        // Cleared, and stepped back toward 0.56 as far as the check allows.
        assert!(len <= 0.45 && len > 0.38, "{len}");
        assert_eq!(get(&t, "back.length"), Some(1.5));
        assert_eq!(moved.len(), 1);
        assert_eq!((moved[0].key.as_str(), moved[0].written), ("bangs.length", Some(0.56)));
    }
}
