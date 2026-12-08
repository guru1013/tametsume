//! The `shoes` harness. Owned by one agent; see CONTRACT.md.

use crate::{Part, Wearer};

pub const GUIDE: &str = "`shoes`: not written yet.\n";

pub fn build(_spec: &toml::Table, _wearer: &Wearer) -> Result<Part, String> {
    Err("the `shoes` harness is not written yet".into())
}
