use std::{
    env, fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use regex::Regex;
use uuid::Uuid;

use crate::config::Bump;

pub fn prepare(info: &Path, mode: &str) -> Result<()> {
    ensure!(mode != "CANCEL", "Cancelled");
    prepare_info(
        info,
        match mode {
            "ver_maj" => Bump::Major,
            "ver_min" => Bump::Minor,
            "ver_fix" => Bump::Fix,
            "ver_none" => Bump::None,
            _ => Bump::Dev,
        },
    )
}

pub fn prepare_info(info: &Path, bump: Bump) -> Result<()> {
    let text = prepared_info(info, bump)?;
    crate::output::write(info, text.as_bytes(), &[] as &[&Path], true)
}

/// Render the same metadata for a standalone prepare or an in-memory build.
pub fn prepared_info(info: &Path, bump: Bump) -> Result<String> {
    let mut text =
        fs::read_to_string(info).with_context(|| format!("Reading {}", info.display()))?;
    let index = match bump {
        Bump::Major => Some(0),
        Bump::Minor => Some(1),
        Bump::Fix => Some(2),
        Bump::Dev => Some(3),
        Bump::None => None,
    };
    if let Some(idx) = index {
        let re = Regex::new(r#"(?m)^[ \t\u{feff}]*BuildVersion\s*=\s*"([0-9]+(?:\.[0-9]+){3})""#)?;
        let old = re
            .captures(&text)
            .and_then(|c| c.get(1))
            .context("Expected BuildVersion with four numeric components")?;
        let mut parts = old
            .as_str()
            .split('.')
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()?;
        parts[idx] = parts[idx].checked_add(1).context("Version overflow")?;
        parts[idx + 1..].fill(0);
        let version = format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], parts[3]);
        println!("updating buildversion to {version}");
        text.replace_range(old.range(), &version);
    } else {
        println!("not updating buildversion");
    }
    let id = Regex::new(r#"(?m)^[ \t\u{feff}]*Id\s*=\s*"(<guid>)""#)?;
    if let Some(marker) = id.captures(&text).and_then(|c| c.get(1)) {
        println!("generating guid for plugin");
        text.replace_range(marker.range(), &Uuid::new_v4().to_string());
    }
    Ok(text.replace("\r\n", "\n").replace('\n', "\r\n"))
}

pub fn documents() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("QSYS_DOCUMENTS") {
        return Ok(dir.into());
    }
    #[cfg(windows)]
    {
        let output=std::process::Command::new("powershell.exe").args(["-NoProfile","-Command","[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Environment]::GetFolderPath('MyDocuments')"]).output()?;
        let dir = std::str::from_utf8(&output.stdout)?.trim();
        ensure!(
            output.status.success() && !dir.is_empty(),
            "Could not find Documents"
        );
        Ok(dir.into())
    }
    #[cfg(not(windows))]
    {
        Ok(
            PathBuf::from(env::var_os("HOME").context("Set HOME or QSYS_DOCUMENTS")?)
                .join("Documents"),
        )
    }
}
pub fn copy_plugin(workspace: &Path, name: &str, documents: &Path) -> Result<PathBuf> {
    let src = workspace.join(format!("{name}.qplug"));
    deploy(&src, name, documents, true)
}
pub fn deploy(src: &Path, name: &str, documents: &Path, force: bool) -> Result<PathBuf> {
    let dst = destination(name, documents)?;
    crate::output::write(&dst, &fs::read(src)?, &[src], force)?;
    Ok(dst)
}

pub fn destination(name: &str, documents: &Path) -> Result<PathBuf> {
    let mut components = Path::new(name).components();
    ensure!(
        matches!(components.next(), Some(Component::Normal(_)))
            && components.next().is_none()
            && !name.contains(['/', '\\']),
        "Expected a plugin basename"
    );
    Ok(documents
        .join("QSC/Q-Sys Designer/Plugins")
        .join(name)
        .join(format!("{name}.qplug")))
}
