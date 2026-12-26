//! Commit finished output beside its destination. Never truncate a source file.
use std::{fs, io::Write, path::Path};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;

/// Reject input aliases and return whether the destination already exists.
pub fn check_sources(
    path: &Path,
    sources: impl IntoIterator<Item = impl AsRef<Path>>,
) -> Result<bool> {
    let exists = path.try_exists()?;
    if exists {
        for src in sources {
            ensure!(
                !same_file::is_same_file(&src, path)?,
                "Output aliases input {}",
                src.as_ref().display()
            );
        }
    }
    Ok(exists)
}
pub fn write(
    path: &Path,
    bytes: &[u8],
    sources: &[impl AsRef<Path>],
    overwrite: bool,
) -> Result<()> {
    let tmp = stage(path, bytes, sources, overwrite)?;
    commit(tmp, path, overwrite)
}

pub fn stage(
    path: &Path,
    bytes: &[u8],
    sources: &[impl AsRef<Path>],
    overwrite: bool,
) -> Result<NamedTempFile> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    ensure!(
        !path.is_symlink(),
        "Refusing to replace symlink {}",
        path.display()
    );
    let existing = check_sources(path, sources)?;
    if existing {
        ensure!(
            overwrite,
            "{} exists. Use --force to replace it",
            path.display()
        );
        ensure!(
            path.is_file(),
            "Expected a regular file at {}",
            path.display()
        );
    }
    fs::create_dir_all(parent).with_context(|| format!("Creating {}", parent.display()))?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(bytes)?;
    if existing {
        tmp.as_file()
            .set_permissions(fs::metadata(path)?.permissions())?;
    }
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

pub fn commit(tmp: NamedTempFile, path: &Path, overwrite: bool) -> Result<()> {
    if overwrite {
        tmp.persist(path)
    } else {
        tmp.persist_noclobber(path)
    }
    .with_context(|| format!("Writing {}", path.display()))?;
    Ok(())
}
