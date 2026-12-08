//! The `accessory` harness. Owned by one agent; see CONTRACT.md.

use crate::{Part, Wearer};

pub const GUIDE: &str = "`accessory`: not written yet.\n";

pub fn build(_spec: &toml::Table, _wearer: &Wearer) -> Result<Part, String> {
    Err("the `accessory` harness is not written yet".into())
}
