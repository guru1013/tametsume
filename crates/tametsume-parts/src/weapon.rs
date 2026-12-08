//! The `weapon` harness. Owned by one agent; see CONTRACT.md.

use crate::{Part, Wearer};

pub const GUIDE: &str = "`weapon`: not written yet.\n";

pub fn build(_spec: &toml::Table, _wearer: &Wearer) -> Result<Part, String> {
    Err("the `weapon` harness is not written yet".into())
}
