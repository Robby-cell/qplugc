//! Packaging choices shared by the modern and compatibility CLIs.
use std::{fs, path::Path};

use anyhow::{Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use crate::{crypto::encrypt_pem, envelope, keys, output};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
pub enum Mode {
    #[value(alias = "CoreOnly")]
    #[serde(alias = "core-only")]
    CoreOnly,
    #[default]
    #[value(alias = "CoreAndEmulate")]
    #[serde(alias = "core-and-emulate")]
    CoreAndEmulate,
    #[value(alias = "CoreOnlyV3")]
    #[serde(alias = "core-only-v3")]
    CoreOnlyV3,
    #[value(alias = "CoreAndEmulateV3", alias = "v3", alias = "3")]
    #[serde(alias = "core-and-emulate-v3")]
    CoreAndEmulateV3,
    #[serde(alias = "legacy")]
    Legacy,
}
impl Mode {
    pub const ALL: [Self; 5] = [
        Self::CoreOnly,
        Self::CoreAndEmulate,
        Self::CoreOnlyV3,
        Self::CoreAndEmulateV3,
        Self::Legacy,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::CoreOnly => "CoreOnly",
            Self::CoreAndEmulate => "CoreAndEmulate",
            Self::CoreOnlyV3 => "CoreOnlyV3",
            Self::CoreAndEmulateV3 => "CoreAndEmulateV3",
            Self::Legacy => "Legacy",
        }
    }
    pub fn version(self) -> i32 {
        match self {
            Self::Legacy => 1,
            Self::CoreOnly | Self::CoreAndEmulate => 2,
            Self::CoreOnlyV3 | Self::CoreAndEmulateV3 => 3,
        }
    }
    pub fn extension(self) -> &'static str {
        if self == Self::Legacy {
            "qplugx"
        } else {
            "qplugx2"
        }
    }
    pub fn write(self, data: &[u8], input: &Path, dest: &Path, overwrite: bool) -> Result<()> {
        output::write(dest, &self.encrypt(data)?, &[input], overwrite)
    }

    pub fn encrypt(self, data: &[u8]) -> Result<Vec<u8>> {
        const MARKER: &[u8] = b"if Controls then";
        let (design, runtime) = match self {
            Self::Legacy => return envelope::write_v1(&encrypt_pem(data, keys::LEGACY)?),
            Self::CoreOnly => (keys::EMULATION, keys::CORE_ONLY),
            Self::CoreAndEmulate => (keys::EMULATION, keys::EMULATION),
            Self::CoreOnlyV3 => (keys::EMULATION_V3, keys::CORE_ONLY_V3),
            Self::CoreAndEmulateV3 => (keys::EMULATION_V3, keys::EMULATION_V3),
        };
        let boundary = data
            .windows(MARKER.len())
            .position(|s| s == MARKER)
            .context("Error: Your runtime code must begin with \"if Controls then\" verbatim.")?;
        let (head, body) = data.split_at(boundary);
        envelope::write_v2(
            self.name(),
            self.version(),
            &encrypt_pem(head, design)?,
            &encrypt_pem(body, runtime)?,
        )
    }
}

pub fn from_text_mode(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    for (i, &b) in raw.iter().enumerate() {
        if b == 26 {
            break;
        }
        if b != b'\r' || raw.get(i + 1) != Some(&b'\n') {
            out.push(b);
        }
    }
    out
}
pub fn read_text(path: &Path, skip_bom: bool) -> Result<Vec<u8>> {
    let raw = fs::read(path).with_context(|| format!("ERROR : Cannot read {}", path.display()))?;
    Ok(from_text_mode(if skip_bom {
        raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)
    } else {
        &raw
    }))
}
pub fn write_text(path: &Path, data: &[u8]) -> Result<()> {
    let mut out = Vec::new();
    for &b in data {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    Ok(fs::write(path, out)?)
}
