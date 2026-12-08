//! The face over time: `[[face]]` keys, apart from the body's, because an expression lands on
//! its own beat. A key names the whole face from its time on; whatever it does not name is off.
//! The face holds, then changes quickly just before the next key, as drawn animation does.

use crate::compile::FPS;
use crate::spec::FaceKey;
use std::collections::BTreeMap;

/// The VRM 1.0 expression presets. Any other name must look like a blend shape of the
/// model's own (VRoid's are `Fcl_*`), so that a misspelt preset is not passed on silently.
pub const PRESETS: [&str; 18] = [
    "happy", "angry", "sad", "relaxed", "surprised", "neutral", "aa", "ih", "ou", "ee", "oh",
    "blink", "blinkLeft", "blinkRight", "lookUp", "lookDown", "lookLeft", "lookRight",
];

/// Weights per expression, one per frame.
pub type Track = Vec<(String, Vec<f32>)>;

type Face = BTreeMap<String, f32>;

/// `start` is the time of the first body key; `initial` is the face the motion takes over.
pub fn track(keys: &[FaceKey], start: f32, frames: usize, initial: Face, looping: bool) -> Result<Track, String> {
    if keys.is_empty() {
        return Ok(Vec::new());
    }
    for key in keys {
        for (name, weight) in &key.set {
            if !PRESETS.contains(&name.as_str()) && !name.contains('_') {
                return Err(format!(
                    "[[face]] at t = {}: unknown expression `{name}`; use one of {} or a blend shape name such as `Fcl_MTH_A`",
                    key.t,
                    PRESETS.join(" ")
                ));
            }
            if !(0.0..=1.0).contains(weight) {
                return Err(format!("[[face]] at t = {}: `{name}` = {weight} is outside 0..1", key.t));
            }
        }
        if key.over < 0.0 {
            return Err(format!("[[face]] at t = {}: `over` cannot be negative", key.t));
        }
    }
    if keys.windows(2).any(|w| w[1].t <= w[0].t) {
        return Err("[[face]] keys must be in time order".into());
    }
    // A loop comes round to the face it ends on.
    let initial = if looping { keys[keys.len() - 1].set.clone() } else { initial };

    let mut names: Vec<&String> = keys.iter().flat_map(|k| k.set.keys()).chain(initial.keys()).collect();
    names.sort();
    names.dedup();
    let last = (frames - 1) as f32 / FPS as f32;
    Ok(names
        .into_iter()
        .map(|name| {
            let weights = (0..frames)
                .map(|i| {
                    let mut t = start + i as f32 / FPS as f32;
                    // The last frame of a loop is its first again.
                    if looping && i + 1 == frames {
                        t -= last;
                    }
                    let mut value = initial.get(name).copied().unwrap_or(0.0);
                    for key in keys {
                        let target = key.set.get(name).copied().unwrap_or(0.0);
                        let x = if key.over > 0.0 {
                            ((t - (key.t - key.over)) / key.over).clamp(0.0, 1.0)
                        } else {
                            f32::from(t >= key.t - 1e-4)
                        };
                        value += (target - value) * x * x * (3.0 - 2.0 * x);
                    }
                    value
                })
                .collect();
            (name.clone(), weights)
        })
        .collect())
}

/// The face at `frame`, for the motion that takes over there.
pub fn at(track: &Track, frame: usize) -> Face {
    track.iter().map(|(name, w)| (name.clone(), w[frame])).collect()
}
