#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
mod agents;
mod shared;

use anyhow::{Context, Result, ensure};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

fn main() {
    shared::desktop::run();
}

fn profile_dir() -> Option<PathBuf> {
    std::env::var_os("RELAY_DATA_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}
fn data_dir() -> Option<PathBuf> {
    profile_dir().or_else(|| dirs::data_local_dir().map(|dir| dir.join("Relay")))
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<()> {
    let dir = path.parent().context("Missing parent folder")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file_mut().sync_all()?;
    if let Ok(meta) = path.metadata() {
        ensure!(!meta.permissions().readonly(), "This file is read-only.");
        tmp.as_file().set_permissions(meta.permissions())?;
    }
    tmp.persist(path)?;
    Ok(())
}

/// Shortens text to `n` characters, ending with an ellipsis when cut.
fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        s.chars().take(n.saturating_sub(1)).chain(['…']).collect()
    } else {
        s.into()
    }
}
