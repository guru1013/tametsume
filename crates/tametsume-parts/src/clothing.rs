//! The `clothing` harness. Owned by one agent; see CONTRACT.md.

use crate::{Part, Wearer};

pub const GUIDE: &str = "`clothing`: not written yet.\n";

pub fn build(_spec: &toml::Table, _wearer: &Wearer) -> Result<Part, String> {
    Err("the `clothing` harness is not written yet".into())
}
