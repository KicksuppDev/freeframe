// SPDX-License-Identifier: GPL-3.0-or-later
use super::{Shared, Target};
use anyhow::{bail, Result};
use std::sync::Arc;

pub fn list_windows() -> Result<Vec<Target>> {
    bail!("window capture isn't supported on this system yet")
}
pub fn active_window() -> Result<Target> {
    bail!("window capture isn't supported on this system yet")
}
pub fn start(_t: &Target, _s: Arc<Shared>) -> Result<()> {
    bail!("window capture isn't supported on this system yet")
}
pub fn window_info(_id: u64) -> Result<Target> {
    bail!("window capture isn't supported on this system yet")
}
